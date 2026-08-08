# Betrieb

Wie das System im Haus laeuft, aktualisiert und gesichert wird.

**Gebaut.** Paket, NixOS-Modul, Link-Regel und Sicherung liegen unter `nix/`;
die Bedienung des Ganzen steht in der README unter "Betrieb im Haus". Dieses
Dokument bleibt die Begruendung — was hier steht, ist der Grund fuer das, was
dort als Einstellung auftaucht.

Offen ist weiterhin, was am Ende unter "Bekannte Luecken" steht.

---

## Grundsaetze

1. **Ein Ausfall muss ein Aergernis sein, kein Notfall.** Wichtige Lichtkreise
   (Flur, Treppe) bleiben klassisch verdrahtet. Das Haus muss ohne die
   Steuerung bedienbar bleiben — auch weil niemand ausser dem Entwickler sie
   reparieren kann.
2. **Der Rueckweg kommt vor dem Vorwaertsweg.** Kein Update ohne getesteten
   Weg zurueck.
3. **Die Nutzerkonfiguration ist unersetzlich.** Code laesst sich neu bauen,
   die eingepflegte Kanalbelegung des ganzen Hauses nicht.

---

## Betrieb als systemd-Dienst

Umgesetzt in `nix/modul.nix`. Was daraus entsteht — hier zum Nachlesen, ohne
Nix auswerten zu muessen:

```ini
[Unit]
Description=Hausautomatisierung
After=network.target
# Endlos neu starten, ohne Aufgabegrenze. Begruendung weiter unten.
StartLimitIntervalSec=0

[Service]
Type=simple
User=hausautomation
Group=hausautomation
ExecStartPre=<sicherungsskript> <datenbank> <ziel> 90 3 10
ExecStart=<store-pfad>/bin/hausautomation \
    --datenbank /var/lib/hausautomation/hausautomation.sqlite \
    --adresse 0.0.0.0:8080 --schnittstelle ethercat0
WorkingDirectory=/var/lib/hausautomation

# Raw-Socket-Zugriff fuer EtherCAT — statt den Dienst als root zu fahren
AmbientCapabilities=CAP_NET_RAW CAP_NET_ADMIN
CapabilityBoundingSet=CAP_NET_RAW CAP_NET_ADMIN
NoNewPrivileges=true

# Echtzeit-Prioritaet fuer den Buszyklus
LimitRTPRIO=99
LimitMEMLOCK=infinity

# Der Dienst kommt von selbst wieder hoch
Restart=always
RestartSec=5s

# Absicherung
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true
StateDirectory=hausautomation
StateDirectoryMode=0750
ReadWritePaths=/var/backup/hausautomation

[Install]
WantedBy=multi-user.target
```

Gegenueber dem urspruenglichen Entwurf geaendert: `RestartSec` von 2 s auf 5 s
(bei endlosen Neustarts muss kein Rekord aufgestellt werden, und die Sicherung
vor dem Start soll nicht im Sekundentakt gerufen werden), dazu
`StartLimitIntervalSec`, `ExecStartPre` und `ReadWritePaths` fuer die
Sicherung.

### Begruendungen

- **Capabilities statt root:** Der Dienst braucht genau zwei Rechte
  (Raw-Sockets, Interface-Zugriff). Alles andere bekommt er nicht.
- **`Restart=always`:** Ein abgestuerzter Dienst laesst das ganze Haus dunkel.
  Er muss von selbst wiederkommen. `RestartSec` bewusst kurz.
- **`StateDirectory`:** legt `/var/lib/hausautomation` mit den richtigen Rechten
  an. Dort liegt die SQLite-Datei — **nicht** im Arbeitsverzeichnis des
  Entwicklers.
- **Echtzeit-Grenzen:** ohne `LimitRTPRIO` scheitert das Setzen der
  Echtzeit-Prioritaet mit "Operation not permitted".

### Worauf `Restart=always` sich verlassen kann

Damit ein Neustart ueberhaupt greift, muss der Prozess erst einmal **enden**.
Das ist nicht selbstverstaendlich, und beide Gegenbeispiele sind schon
aufgetreten: ein Webserver, der ohne Buszyklus weiterlief, und ein Buszyklus,
der ohne Webserver weiterlief. Beide sahen fuer systemd gesund aus.

Deshalb gilt jetzt: **endet eine der beiden Welten, endet der Prozess mit einem
Fehlercode.** Begruendung und Umsetzung in `docs/architektur.md`, Abschnitt
"Die beiden Welten sterben gemeinsam".

Fuer die Unit heisst das: `Restart=always` tut, was es soll. Der Preis ist, dass
ein dauerhaft belegter Port zu einem Start-Absturz-Zyklus fuehrt — sichtbar im
Journal, siehe naechster Punkt.

Ein **gestoerter Bus** gehoert ausdruecklich nicht mehr dazu. Er beendet den
Prozess nicht: der Takt laeuft weiter, die Oberflaeche bleibt erreichbar und
sagt, was los ist, und der Adapter holt sich den Bus selbst zurueck. Siehe
`docs/architektur.md`, Abschnitt "Was bei einem Busausfall passiert". Ein
Neustart haette hier auch nichts geholfen — er haette nur zusaetzlich die
Bedienung weggenommen und den Sollzustand verworfen.

### Was den Dienst beendet und was nicht

Dieselbe Regel gilt seither auch **beim Start**. Frueher war das anders herum,
und der Startfall war der schlimmere: fiel der Bus im Betrieb aus, ueberlebte
der Prozess; fehlte er beim Start, starb er. Nach einem Stromausfall kommt aber
genau das vor — der Rechner ist schneller oben als die Klemmen —, und der
Bediener stand dann vor einer toten Adresse ohne jeden Hinweis.

| Fall | Der Prozess … | Warum |
| --- | --- | --- |
| Adresse belegt | **endet** | Der Riegel gegen zwei Master an einem Strang. Wer zuerst da ist, hat die Adresse; der zweite darf den Bus nicht anfassen. |
| Datenbank nicht zu oeffnen | **endet** | Ohne Konfiguration waere die Oberflaeche eine Attrappe, in der jede Seite scheitert. |
| Rahmenspeicher verbraucht | **endet** | Aus diesem Zustand fuehrt kein Weg zurueck (siehe unten). |
| Karte verschwindet im Betrieb | **endet** | Mit dem TX/RX-Thread ist der Rahmenspeicher fort — derselbe Fall, nur spaeter. |
| Schnittstelle fehlt | laeuft weiter | Der USB-Adapter kommt nach dem Umstecken wieder. |
| Karte ausgeschaltet | laeuft weiter | Ein `ip link set up` genuegt, und der Dienst merkt es beim naechsten Versuch. |
| `CAP_NET_RAW` fehlt | laeuft weiter | Kommt nicht von selbst zurueck — aber die Meldung im Busband ist vor Ort mehr wert als eine im Journal. |
| Bus antwortet nicht | laeuft weiter | Der Normalfall nach einem Stromausfall. |

Das Kriterium ist zweiteilig: **kommt es von selbst zurueck**, und **ist die
Oberflaeche ohne dieses Ding noch etwas wert?** Ein fehlender Bus kommt zurueck,
und die Oberflaeche ist ohne ihn genau das, was der Bediener dann braucht.

Kommt der Bus beim Start nicht, geschieht dies:

- Der Dienst laeuft, die Oberflaeche ist erreichbar.
- Das **Busband** steht mit dem Grund im Klartext — derselbe Anblick wie bei
  einer Stoerung im Betrieb.
- Die **Zuordnung kommt aus dem zuletzt gespeicherten Scan.** Das Haus steht
  also vollstaendig da, mit unbekannten Istwerten. Ohne das haette die
  Oberflaeche null Datenpunkte, und ein leeres Haus ist kaum besser als eine
  tote Adresse.
- Der Scan wird **nicht** gesichert und **nicht** abgeglichen. Beides braeuchte
  einen Bus, den niemand gesehen hat.
- Die Leiter aus dem Busausfall-Auftrag holt den Bus: 200 ms, dann wachsende
  Abstaende bis 30 Sekunden.

Sobald der erste Scan gelingt, laeuft alles wie nach einer Stoerung im Betrieb:
Abgleich gegen die Datenbank, neue Zuordnung, gemeldet statt stillschweigend
uebernommen.

**Ein Sollwert kann dabei aelter sein als der Bus.** Wer nach einem Stromausfall
vor dem Panel steht und das Licht einschaltet, erzeugt einen Sollwert, bevor der
Bus je geantwortet hat. Ist in der Zwischenzeit am Schaltschrank gearbeitet
worden, traefe er womoeglich einen anderen physischen Ausgang. Deshalb verwirft
die Sicherheitsschicht beim ersten gelungenen Scan jeden Sollwert, dessen Kanal
nicht mehr da ist oder in die andere Richtung zeigt — synchron zwischen Scan und
naechstem Takt, nicht erst, wenn die Bedien-Welt ihre neue Zuordnung geschickt
hat. Dazwischen laegen bis zu 250 ms, in denen der Zyklus weiterschreibt.

### Der verbrauchte Rahmenspeicher

Der eine Fall, in dem der Prozess trotz allem endet — und er ist nicht
theoretisch, der USB-Adapter hat sich im Betrieb schon einmal verabschiedet.

`ethercrab` teilt seinen Rahmenspeicher **einmal je Prozess** auf, und der
Startvorgang des TX/RX-Threads verschluckt die beiden Haelften, wenn das Oeffnen
des Sockets scheitert. Danach laesst sich der Adapter in diesem Prozess nicht
mehr herstellen, gleich wie oft man es versucht.

Der Adapter prueft deshalb **alles, was ohne den Bus zu beantworten ist, vor dem
Aufteilen**: Schnittstelle vorhanden, Karte eingeschaltet, `CAP_NET_RAW` da.
Damit bleibt beim **Oeffnen** als Restfall nur ein Rennen gegen einen im selben
Augenblick gezogenen Stecker.

**Der zweite Weg dorthin ist die Karte, die im Betrieb verschwindet.** Genau das
tat der USB-Adapter. Dann scheitert der Socket, die Aufgabe von `ethercrab`
kehrt mit einem Fehler zurueck, und der TX/RX-Thread endet — **und nimmt beide
Haelften des Rahmenspeichers mit**, denn herausgegeben werden sie nur bei einem
geordneten Ende, nicht auf dem Fehlerweg. Das `MainDevice` bleibt dabei stehen
und sieht unveraendert aus.

Ohne eine eigene Beobachtung waere das von aussen eine gewoehnliche
Busstoerung: die Leiter scannte alle 30 Sekunden weiter, jeder Versuch liefe in
die Zeitgrenze, und das Busband verspraeche eine Wiederherstellung, die nicht
mehr kommen kann — **auch dann nicht, wenn der Adapter wieder eingesteckt
wird**, denn der Rahmenspeicher bleibt vergeben. Der Adapter fuehrt deshalb ein
Lebenszeichen des TX/RX-Threads mit; faellt es, gilt die Verbindung beim
naechsten Versuch als verbraucht.

Bemerkt wird das **nicht im Takt**, sondern auf der zweiten Sprosse der Leiter:
der Takt laeuft in die Zeitgrenze, nach fuenf Fehlschlaegen gilt der Bus als
gestoert, der erste Wiederherstellungsversuch scheitert ebenfalls, und der
zweite fuehrt ueber den Scan in das Herstellen der Verbindung. Dort faellt es
auf. Das kostet gut eine halbe Sekunde und haelt dafuer die Stelle mit den
haertesten Zusagen frei von einer zusaetzlichen Abfrage.

Tritt er ein, endet der Prozess — und das ist keine Ausnahme von der Regel oben,
sondern ihre Folge: **Weiterlaufen lohnt sich nur, solange Wiederherstellung
moeglich ist.** Sonst liefe die Leiter ewig ins Leere, und ein aussichtsloser
Zustand saehe im Busband aus wie einer, der sich gleich erholt. Der Neustart ist
zudem billig geworden, seit der Dienst auch ohne Bus hochkommt: nach fuenf
Sekunden ist die Oberflaeche wieder da.

Vor dem Ende bekommt der Grund noch eine halbe Sekunde im Busband, damit ihn der
Bediener lesen kann, statt vor einer wortlos verschwindenden Seite zu stehen.

### Entschieden: endlos neu starten

`Restart=always`, `RestartSec=5s`, **`StartLimitIntervalSec=0`**. Letzteres
schaltet die Ratengrenze ab; ohne das greift die Voreinstellung von systemd
(fuenf Starts in zehn Sekunden) und der Dienst bliebe stehen, bis jemand
hinschaut.

Die Abwaegung war: Aufgeben heisst, das Haus bleibt dunkel, bis jemand
hinsieht. Endlos heisst, ein moeglicher Dauerzyklus aus Start und Absturz.

Ausschlaggebend ist, was ueberhaupt noch zu einem Zyklus fuehren kann. Der
haeufigste Grund war ein gestoerter Bus — und der beendet den Prozess seit dem
Busausfall-Auftrag nicht mehr. Was bleibt, sind Faelle wie eine fehlende
Netzwerkschnittstelle, und genau die kann **von selbst zurueckkommen**: der
USB-Adapter hat sich im Betrieb schon einmal verabschiedet und kam nach dem
Umstecken wieder. Endloses Weiterversuchen holt die Steuerung dann ohne Zutun
zurueck; ein aufgegebener Dienst braeuchte einen Menschen, der es merkt.

Der Preis ist begrenzt: ein Startversuch alle fuenf Sekunden kostet nichts, und
die Sicherung vor dem Start hat gegen die Schleife eine eigene Sperre (siehe
unten).

### Was noch zu entscheiden ist

- `systemd`-Watchdog (`WatchdogSec` plus Lebenszeichen aus dem Buszyklus):
  faengt den Fall ab, dass der Prozess laeuft, aber der Zyklus steht. Weniger
  dringend, seit die beiden Welten gemeinsam enden — aber nicht ueberfluessig:
  der Watchdog deckt zusaetzlich den Fall ab, dass der Zyklus **haengt**, statt
  zurueckzukehren. `GET /api/gesundheit` liefert die Zahlen dafuer.

---

## Netzwerkschnittstelle

Der EtherCAT-Master haengt an genau einer Netzwerkschnittstelle. Welche das
ist, muss ueber Jahre dieselbe Antwort haben — auch nach einem Umstecken oder
einem Tausch der Karte.

### Der Name haengt am USB-Port

Aus dem Betrieb: Derselbe USB-Adapter hiess `enp0s20f0u5`, nach dem Umstecken
in eine andere Buchse `enp0s20f0u2`. Die vorhersagbaren Namen des Kernels
kodieren den Pfad, ueber den das Geraet haengt — bei USB also die Portnummer.

Damit ist jede fest verdrahtete Schnittstelle in der Unit eine Zeitbombe: Ein
Umstecken, ein anderer Hub, ein Ersatzadapter — und der Dienst startet mit
einem Namen, den es nicht mehr gibt. Sichtbar wird das erst, wenn im Haus das
Licht nicht mehr schaltet.

### Loesung: fester Name ueber die MAC-Adresse

Eine `systemd.link`-Regel vergibt anhand der MAC-Adresse einen eigenen Namen.
Die Unit spricht nur noch diesen an (`--schnittstelle ethercat0`, oben schon so
eingetragen).

```ini
# /etc/systemd/network/10-ethercat.link
[Match]
MACAddress=xx:xx:xx:xx:xx:xx

[Link]
Name=ethercat0
```

Auf NixOS nicht von Hand ablegen, sondern im Modul — gebaut, die MAC-Adresse
kommt aus `services.hausautomation.netzwerkkarte.mac`:

```nix
systemd.network.links."10-ethercat" = {
  matchConfig.MACAddress = "xx:xx:xx:xx:xx:xx";
  linkConfig.Name = "ethercat0";
};
```

Das greift **ohne** `systemd-networkd`: `.link`-Dateien liest udev, gleich ob
networkd laeuft. So steht es auch ausdruecklich in der nixpkgs-Quelle, und
darauf beruht, dass hier kein Netzwerk-Daemon eingeschaltet werden muss, den
sonst niemand braucht.

Begruendungen:

- **Praefix kleiner als 99.** Die Voreinstellung `99-default.link` benennt
  sonst zuerst um; die eigene Regel muss vorher greifen.
- **Eigener Name statt `ethX`.** Namen, die der Kernel selbst vergeben koennte,
  fuehren zu Kollisionen. `ethercat0` sagt ausserdem, wofuer die Karte da ist.
- **Der Bezug ist die Karte, nicht der Steckplatz.** Beim Tausch des Adapters
  wird eine Zeile geaendert — die MAC-Adresse — und sonst nichts.

### Die Karte muss eingeschaltet sein

Dritte Erkenntnis aus dem Betrieb, und sie folgt unmittelbar aus der zweiten:
**nach dem Umbenennen stand die Karte auf `state DOWN`.**

Der Zusammenhang ist tueckisch. Solange der NetworkManager die Karte verwaltete,
schaltete er sie nebenbei mit ein — niemand musste daran denken. Sobald sie ihm
entzogen wird, tut es niemand mehr. Eine ausgeschaltete Karte steht aber
weiterhin in `ip link show`, sie hat ihren Namen, der Raw-Socket laesst sich
oeffnen und binden. Nur verlaesst kein einziger Rahmen den Rechner. Der Fehler
aeussert sich weit spaeter als "kein Geraet antwortet" — man sucht ihn am Bus,
und er sitzt an der Karte.

Der Adapter prueft deshalb `/sys/class/net/<name>/flags` auf `IFF_UP` und sagt es
im Klartext, bevor er irgendetwas oeffnet. Ausdruecklich `IFF_UP` und **nicht**
den `operstate`: `ip link show` schreibt "state DOWN" auch fuer eine
eingeschaltete Karte ohne Traeger (`NO-CARRIER`, Kabel ab oder Koppler
stromlos). Der Fall darf das Oeffnen nicht aufhalten — aus ihm wird eine
gewoehnliche Busstoerung, aus der die Leiter zurueckfindet. Die Unterscheidung
steht in `docs/hardware.md`.

Eingeschaltet wird sie von einer eigenen Unit, die an das **Geraet** gebunden
ist:

```nix
systemd.services.hausautomation-schnittstelle = {
  bindsTo  = [ "sys-subsystem-net-devices-ethercat0.device" ];
  after    = [ "sys-subsystem-net-devices-ethercat0.device" ];
  wantedBy = [ "sys-subsystem-net-devices-ethercat0.device" ];
  serviceConfig = {
    Type = "oneshot";
    RemainAfterExit = true;
    ExecStart = [
      "-… sysctl -w net.ipv6.conf.ethercat0.disable_ipv6=1"
      "… ip link set dev ethercat0 up"
    ];
  };
};
networking.networkmanager.unmanaged = [ "interface-name:ethercat0" ];
```

Begruendungen:

- **Die Bindung an das Geraet ist der eigentliche Gewinn.** Die Unit laeuft
  jedes Mal, wenn die Karte auftaucht: nach dem Boot, nach dem Umstecken des
  USB-Adapters, nach dem Tausch. Ein einmaliges Einschalten haette der erste
  gezogene Stecker erledigt — und seit der Dienst ohne Bus hochkommt, startet er
  auch nicht mehr neu, um es nachzuholen.
- **Kein `systemd-networkd`.** `ActivationPolicy=always-up` waere die
  naheliegende Loesung, schaltet aber networkd auf dem ganzen Rechner scharf und
  legt sich mit dem NetworkManager an, von dem die uebrigen Adressen kommen.
- **Nicht in der `.link`-Datei.** Die kennt kein "einschalten": sie benennt,
  setzt MTU und MAC.
- **Erst IPv6 aus, dann einschalten.** Andersherum bildet der Kernel im
  Augenblick des Einschaltens eine Link-Local-Adresse und schickt Router
  Solicitations und MLD-Meldungen auf einen Bus, auf dem nur EtherCAT etwas zu
  suchen hat. Als Einstellung der Unit und nicht als `boot.kernel.sysctl`:
  letztere gaelte nur beim Systemstart und waere nach dem Umstecken fort.
- **Der Bindestrich vor `sysctl`.** Laeuft der Kernel ohne IPv6, gibt es den
  Schalter nicht — ohne den Bindestrich scheiterte die Unit, und die Karte
  bliebe aus.
- **`unmanaged` fuer den NetworkManager.** Sonst holt er DHCP, setzt eine
  Adresse und schaltet die Karte bei Leerlauf wieder ab. Jeder IP-Rahmen auf dem
  Strang ist Stoerung.
- **Der Dienst schaltet sie nicht selbst ein**, obwohl er `CAP_NET_ADMIN`
  besitzt. Wer eine Netzwerkkarte einschaltet, aendert den Zustand des Systems;
  das ist Sache der Unit, nicht des Adapters.

Der Dienst haengt mit `wants` daran, nicht mit `requires`: die Karte soll
eingeschaltet sein, bevor der erste Scan laeuft — fehlt sie ganz, startet er
trotzdem.

### Der USB-Adapter taugt nicht fuer den Dauerbetrieb

Zweite Erkenntnis aus dem Betrieb: Der verwendete USB-Adapter (RTL8153) ist
nach etwa zwoelf Stunden Dauerbetrieb auf **USB-Ebene** ausgestiegen — Fehler
`-71`, das Geraet war nicht mehr enumerierbar. Kein Software-Problem, keine
EtherCAT-Sache: Erst das physische Umstecken hat den Adapter zurueckgeholt.

Fuer die Entwicklung am Schreibtisch ist das hinnehmbar. Fuer ein System, das
ueber Jahre unbeaufsichtigt das Haus steuert, ist es das nicht — ein Ausfall,
der nur durch Hingehen und Anfassen behebbar ist, verletzt den ersten
Grundsatz.

Konsequenz: **Fuer den Dauerbetrieb eine eingebaute Netzwerkkarte einplanen**
(PCIe oder onboard), nicht USB. Die `systemd.link`-Regel bleibt davon
unberuehrt — nur die MAC-Adresse aendert sich.

---

## Ausliefern und Aktualisieren

### Weg

Das Programm ist ein **Paket in der eigenen Flake** (`nix/paket.nix`), dazu ein
**NixOS-Modul** im selben Repo (`nix/modul.nix`), das die Unit oben
bereitstellt. Wie man das Modul einbindet, steht in der README.

Damit ist ein Update:

```bash
# im Arbeitsbaum
git pull            # oder eigene Aenderungen
cargo test          # muss gruen sein
nix build .#hausautomation

# auf dem Zielsystem
sudo nixos-rebuild switch
```

Und ein Rueckweg:

```bash
sudo nixos-rebuild switch --rollback
# oder im Bootmenue eine aeltere Generation waehlen
```

### Die Oberflaeche steckt im Binary

`web/oberflaeche/` wird beim Uebersetzen eingebettet. Der Betriebsstand ist
damit **eine Datei**: kein Verzeichnis, das zur Laufzeit am richtigen Ort liegen
muss, und kein Weg, den ein Client zusammensetzen koennte. Ausgeliefert wird
ausschliesslich, was in der Tabelle in `crates/ha-api/src/oberflaeche.rs` steht.

### Der Entwicklungsstand liefert mehr aus als der Betriebsstand

Unter `/pruefung.html` liegt eine Seite, die `js/zustand.js` im Browser
durchrechnet — die fuenf Zustaende und die Regel, dass `null` nie als "aus"
erscheint. Sie laeuft damit in genau der Umgebung wie die echte Oberflaeche.

**Sie gehoert nur zum Entwicklungsstand.** Ihr Eintrag in der
Auslieferungstabelle haengt an `debug_assertions`; im `--release`-Bauvorgang
faellt mit dem Eintrag auch das `include_str!` weg. Im Betriebsstand liegt sie
also nicht im Binary und antwortet dort nicht — im Haus soll keine Flaeche
erreichbar sein, die niemand braucht.

Geprueft wird das in beide Richtungen: `cargo test` verlangt, dass die Seite da
ist, `cargo test --release`, dass sie fehlt.

**Und der Paketbau prueft es mit.** `nix/paket.nix` fuehrt in seiner Pruefphase
genau diese Tests aus — in Release, denn ein Nix-Bau ist einer. Das Paket baut
also nicht, wenn die Pruefseite im Betriebsstand landet; die Zusage haengt
nicht daran, dass jemand vorher an `cargo test --release` gedacht hat.

Bewusst laeuft dort **nicht** die ganze Testsuite: `langsamer_leser` misst
Taktluecken gegen eine Zeitschranke und wird auf einem ausgelasteten Rechner
irgendwann falsch rot. Ein Update, das aus dem falschen Grund nicht baut, ist
im Haus teurer als der entgangene Nachweis — die volle Suite laeuft vorher im
Arbeitsbaum.

### Regeln

- **Nie am laufenden System kompilieren.** Der Betriebsstand kommt aus einem
  gebauten Paket, nicht aus dem Arbeitsverzeichnis.
- **`flake.lock` gehoert ins Repo.** Nur so ist ein Stand reproduzierbar.
- **Vor jedem Update die Datenbank sichern** (siehe unten). Automatisch, nicht
  aus Disziplin.
- **Updates bewusst terminieren.** Grund im naechsten Abschnitt.

---

## Was beim Neustart passiert

Sicherheitsregel 4 sagt: Ausgaenge starten aus. Das ist richtig — und hat
Folgen, die man kennen muss:

- **Jedes Update legt kurz das Licht im ganzen Haus um.** Ein Neustart um
  20 Uhr an einem Winterabend ist eine schlechte Idee.
- **Positionen von Rollladen und Markisen gelten als unbekannt**, bis eine
  Referenzfahrt stattgefunden hat.
- **Das Notlicht geht waehrend des Neustarts an**, weil das Ruhestrom-Relais
  abfaellt. Erwartetes Verhalten, aber es sieht nach Stoerung aus.

Konsequenz: Updates gehoeren in eine ruhige Tageszeit, nicht zwischen Tuer und
Angel.

---

## Die Laufzeitbegrenzung eines Antriebs einstellen

Jeder Rollladen hat eine Hoechstdauer je Fahrt (`geraet.laufzeit_ms`, Vorgabe
zwei Minuten). Sie ist eine der drei Sicherheitsregeln fuer gegenlaeufige
Antriebe und wird in der Sicherheitsschicht erzwungen.

### Wogegen sie schuetzt — und wogegen nicht

Sie faengt einen **haengenden Fahrbefehl** ab: einen Fehler in dieser Software,
eine Bedienung, die den Halt nie schickt, einen Befehl, den niemand
zuruecknimmt. Ohne sie liefe der Antrieb, bis jemand es bemerkt.

Sie schuetzt **nicht** vor einem klemmenden Behang und nicht vor einem
ueberlasteten Motor. Dafuer hat der Rohrmotor seine eigene Endabschaltung und
einen Thermoschutz, und beide sitzen naeher am Geschehen als jede Steuerung.
Wer die Laufzeit knapp einstellt in der Hoffnung, damit den Antrieb zu schuetzen,
verwechselt die beiden.

### Wie der Wert ermittelt wird

1. Den Rollladen in eine Endlage fahren — ganz oben oder ganz unten.
2. In die andere Endlage fahren und die Zeit stoppen, vom Anfahren bis zum
   Stillstand. Das ist die **echte Fahrzeit**, typisch zwanzig bis dreissig
   Sekunden.
3. Einen Zuschlag aufschlagen: rund die Haelfte, mindestens zehn Sekunden. Ein
   Rohrmotor wird im Winter langsamer, ein Behang mit den Jahren schwergaengig,
   und die Grenze darf im Alltag **nie** greifen.
4. Den Wert in Millisekunden eintragen — 25 s gemessen, also etwa `40000`.

Der Wert gehoert also **ueber** die echte Fahrzeit, nicht darunter. Eine
Grenze, die mitten in der Fahrt greift, macht das Geraet unbenutzbar, und die
naechste Handlung des Nutzers ist, sie wegzudrehen. Eine Sicherheitsregel, die
sich wie ein Defekt anfuehlt, wird umgangen.

Beide Fahrtrichtungen teilen sich einen Wert. Aufwaerts dauert bei schwerem
Behang laenger als abwaerts; gemessen wird deshalb die **langsamere** Richtung.

---

## Die Fahrzeit eines Antriebs eintragen

Neben der Laufzeitbegrenzung hat jeder Antrieb eine zweite Zeit:
`geraet.fahrzeit_ms`, die **gemessene** Dauer von Endlage zu Endlage. Sie ist
die Grundlage der Positionsschaetzung.

Die beiden werden leicht verwechselt, bedeuten aber Gegensaetzliches:

| | Laufzeitbegrenzung | Fahrzeit |
|---|---|---|
| Was sie ist | eine **Grenze** | eine **Messung** |
| Wenn sie zu gross ist | der Antrieb laeuft im Fehlerfall zu lange | die Position wandert zu langsam |
| Wenn sie zu klein ist | sie greift mitten in der Fahrt | die Position wandert zu schnell |
| Wenn sie fehlt | gibt es nicht — es gilt die Vorgabe | die Position bleibt **unbekannt** |

Aus einer Zahl beide zu machen ginge nicht: die Grenze soll ueber der echten
Fahrzeit liegen, die Messung soll sie genau treffen.

### Wie der Wert ermittelt wird

Dieselbe Messung wie oben, nur ohne Zuschlag:

1. Den Rollladen ganz nach oben fahren.
2. Ganz nach unten fahren und die Zeit stoppen, vom Anfahren bis zum
   Stillstand.
3. Den Wert in der Konfigurationsansicht beim Geraet eintragen, **in
   Sekunden**. Das Feld steht in der Geraeteliste neben dem Namen.

Beide Richtungen teilen sich auch hier einen Wert. Fuer die Schaetzung ist der
**Mittelwert** der beiden Richtungen der bessere; sie soll nicht in eine
Richtung sicher sein, sondern in beide gleich genau.

### Was ohne sie passiert

Der Antrieb faehrt vollstaendig normal — auf, ab, Stop, Gedrueckthalten. Nur
seine **Position** gibt es nicht: die Kachel zeigt dauerhaft „unbekannt", und
eine Zwischenposition laesst sich nicht anfahren, weil es keine Richtung
dorthin gibt. Erreichbar sind dann nur die Endlagen.

Das ist Absicht und kein Mangel. Ein gerechneter Vorgabewert — etwa
Laufzeitbegrenzung geteilt durch 1,1 — waere geraten, und eine geratene
Fahrzeit erzeugt eine Position, die echt aussieht und falsch ist. Niemand
saehe ihr an, dass sie nie gemessen wurde. Deshalb: keine erfundenen Werte.

### Warum die Laufzeitbegrenzung darueber liegen muss

Eine Fahrt in die Endlage laeuft mit **Zuschlag** (zehn Prozent), damit der
Rohrmotor sich an seiner eigenen Endabschaltung stoppt. Danach ist die Position
nicht mehr geschaetzt, sondern bekannt — das ist die Selbstreferenzierung, und
weil Rollladen im Alltag regelmaessig ganz hochfahren, richtet sich das System
praktisch taeglich selbst.

Liegt die Laufzeitbegrenzung unter Fahrzeit plus Zuschlag, schneidet sie jede
Referenzfahrt ab. Die Position wuerde dann nie wieder sicher und driftete von
Fahrt zu Fahrt weiter — es saehe aus, als wuerde der Rollladen „ungenau".
Deshalb weist der Stimmigkeitstrichter diese Kombination ab, bevor sie
entsteht.

### Wann die Position verloren geht

- **Nach jedem Neustart** des Dienstes. Sicherheitsregel 4: niemand weiss, ob
  waehrend des Stillstands von Hand gekurbelt wurde.
- **Nach jeder Busstoerung.** Waehrend der Toleranz wurde bestromte Zeit
  gezaehlt, von der niemand weiss, ob die Klemmen sie ausgefuehrt haben.
- **Wenn die Fahrzeit geaendert wird.** Die alte Position stammt aus der alten
  Rechnung.

In allen drei Faellen stellt die naechste Fahrt in eine Endlage sie wieder her.

---

## Sicherung der Konfiguration

Die SQLite-Datei enthaelt die gesamte Einpflegearbeit: jeden benannten Kanal,
jede Raumzuordnung, jede Laufzeit. Sie ist der einzige Teil des Systems, der
sich nicht neu bauen laesst.

- **Taeglich automatisch** exportieren, versioniert (Datum im Dateinamen).
  → gebaut: Timer um 03:30 nach `/var/backup/hausautomation/`, 90 Tage
  Aufbewahrung, die letzten drei Staende bleiben immer stehen.
- **Auf ein zweites Geraet**, nicht nur auf dieselbe Platte. Ein Plattenfehler
  darf nicht beides treffen. → **offen.** Die Sicherungen liegen bisher auf
  derselben Platte wie die Datenbank; wogegen das schuetzt und wogegen nicht,
  steht in der README. Bis dahin von Hand abholen.
- **Vor jedem Update** zusaetzlich sichern. → gebaut als `ExecStartPre`.
- **Wiederherstellung proben.** Eine Sicherung, die nie zurueckgespielt wurde,
  ist keine Sicherung, sondern eine Vermutung. → Der Weg steht als
  Befehlsfolge in der README.

### Warum `sqlite3 .backup` und nicht `cp`

Die Datenbank laeuft im WAL-Modus, und der Dienst haelt sie offen. Beim
Nachmessen an einer frisch gestarteten Anlage: die Hauptdatei war 4 KB gross,
die 24 gefundenen Kanaele standen vollstaendig im WAL. Eine Dateikopie haette
also eine **leere** Datenbank gesichert, die sich anstandslos oeffnen laesst.

`.backup` benutzt die Sicherungs-Schnittstelle von SQLite und liefert einen in
sich stimmigen Stand, auch waehrend geschrieben wird.

### Warum die Sicherung vor dem Start eine Sperre hat

`Restart=always` ohne Aufgabegrenze und "Sicherung vor jedem Start" ergeben
zusammen eine Falle: bei einem Startproblem entstuende alle fuenf Sekunden eine
Sicherung. Die Platte liefe voll, und die Aufbewahrung von Monaten waere von
einer einzigen Nacht aufgefressen — ausgerechnet dann, wenn die alten Staende
gebraucht werden.

Deshalb sichert der Startpfad nur, wenn die juengste vorhandene Sicherung aelter
als zehn Minuten ist. Vor einem Update ist das immer der Fall.

---

## Erkennen, dass etwas nicht stimmt

Die Diagnoseansicht zeigt Zykluszeit, verspaetete Takte, Buszustand und
fehlende Klemmen. Das ist gut — aber **passive Anzeige reicht nicht**, weil
niemand regelmaessig hinschaut.

Stufenweise, von einfach nach aufwendig:

1. **Neustartzaehler und Laufzeit** im Panel sichtbar. Wer hinschaut, sieht
   sofort, ob der Dienst dauernd neu startet.
2. **systemd-Watchdog**: der Buszyklus gibt ein Lebenszeichen. Bleibt es aus,
   startet systemd den Dienst neu.
3. **Aktive Meldung im Haus**: ein Warnbanner im Panel, das nicht wegklickbar
   ist, solange die Stoerung anliegt. Optional eine Leuchte im Verteiler.

Stufe 3 gibt es fuer den Bus bereits: ein eigenes Band, das steht, solange die
Steuerung ihre Klemmen nicht erreicht, und das sagt, seit wann und woran es
liegt. Es ist kein wegklickbarer Hinweis, sondern ein Zustand der Seite.

Keine Cloud, keine Push-Dienste — das ist ein ausdrueckliches Nicht-Ziel.
Meldungen bleiben im lokalen Netz.

---

## Abhaengigkeiten aktualisieren

Zwei Fehler sind moeglich, und beide passieren haeufig:

- **Nie aktualisieren**, bis irgendwann nichts mehr baut und der Sprung riesig
  ist.
- **Ungeprueft aktualisieren**, mitten im Betrieb.

Regel dagegen: **fester Rhythmus, feste Reihenfolge.** Etwa vierteljaehrlich:

```bash
nix flake update
cargo build
cargo test
cargo run -p ha-dienst -- --mock     # laengere Zeit laufen lassen
```

Erst wenn das durch ist, kommt der Stand aufs Haus. `flake.lock` wird
mitcommittet, damit der geprueft Stand festgehalten ist.

Besonderes Augenmerk auf `ethercrab`: Die Bibliothek hat schon einmal ihre API
umbenannt (`Client`/`Slave` zu `MainDevice`/`SubDevice`). Ein Versionssprung
dort ist nie nur ein Zahlenwechsel.

---

## Zwei Umgebungen trennen

Entwicklungsstand und Betriebsstand duerfen nicht dasselbe sein.

- **Betrieb**: gebautes Paket, aus der Flake, per `nixos-rebuild switch`.
- **Entwicklung**: Arbeitsbaum, `cargo run`, moeglichst im Mock-Modus.

Solange beides auf demselben Mini-PC liegt, gilt mindestens: Der Dienst laeuft
nie gleichzeitig mit einem Entwicklungslauf — **zwei Master am selben Bus gehen
nicht**. Der Entwicklungslauf nutzt `--mock`, oder der Dienst wird vorher
gestoppt.

**Dagegen steht ein Riegel, keine blosse Warnung.** Das Programm belegt seine
Adresse als Allererstes — vor der Datenbank, vor der Quelle, vor dem Scan. Ein
zweiter Prozess auf demselben Port scheitert daran und endet, **bevor** er den
Strang durch INIT nach OP faehrt und dabei im ganzen Haus die Ausgaenge umlegt.

Frueher belegte erst der Webserver die Adresse, und das war zu spaet: der
Portkonflikt fiel auf, als der Schaden schon angerichtet war. Eine Warnung in
der Anleitung liest niemand im falschen Moment.

Der Riegel greift nur bei gleicher Adresse. Wer dem Entwicklungslauf mit
`--adresse` einen anderen Port gibt und `--mock` vergisst, umgeht ihn.

Spaeter waere ein zweiter Mini-PC als Bastelgeraet die saubere Loesung.

---

## Was der Mensch wissen muss

Ein selbstgebautes System ist kein Geraet, das man kauft und vergisst. Es
braucht dauerhaft ein wenig Aufmerksamkeit von genau einer Person.

Deshalb muss dokumentiert bleiben — und zwar so, dass man sich **nach einem
Jahr ohne Kontakt** wieder hineinfindet:

- **Im Repo**: `CLAUDE.md` und `docs/` — Architektur, Regeln, Begruendungen.
- **Ausserhalb des Repos**: die Anlagendokumentation. Welcher Kanal haengt an
  welcher Lampe, wo laeuft welches Kabel, Klemmenreihen im Verteiler, Fotos.
  Das gehoert nicht in Git, sondern dorthin, wo man es im Keller am Telefon
  nachschlagen kann.

---

## Bekannte Luecken

Siehe `docs/phasen.md`, Abschnitt "Bekannte Luecken".

Geschlossen: **Rahmenverlust** fuehrte zum Abbruch der Schleife und damit zum
Abfallen aller Relais. Der Bus wird jetzt toleriert, ueberwacht und
selbsttaetig zurueckgeholt.

Offen aus diesem Dokument:

- **Sicherung auf ein zweites Geraet.** Die taegliche Sicherung liegt auf
  derselben Platte wie die Datenbank. Gegen einen Plattenschaden hilft sie
  nicht.
- **systemd-Watchdog** fuer den Fall, dass der Zyklus haengt statt
  zurueckzukehren.
- **Eingebaute Netzwerkkarte statt USB-Adapter** fuer den Dauerbetrieb.
- **Neustartzaehler und Laufzeit im Panel** (Stufe 1 der Stoerungserkennung).
