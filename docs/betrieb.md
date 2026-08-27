# Betrieb

Wie das System im Haus läuft, aktualisiert und gesichert wird.

**Gebaut.** Paket, NixOS-Modul, Link-Regel und Sicherung liegen unter `nix/`.
Dieses Dokument ist beides: die Anleitung, wie man das Ganze einrichtet und
bedient, und die Begründung dafür — was hier an Einstellungen auftaucht, steht
unmittelbar neben dem Grund, aus dem es so gewählt ist. Der Einstieg für den
ersten Lauf steht in der README; hier geht es um den Dauerbetrieb.

Offen ist weiterhin, was am Ende unter "Bekannte Lücken" steht.

---

## Grundsätze

1. **Ein Ausfall muss ein Ärgernis sein, kein Notfall.** Wichtige Lichtkreise
   (Flur, Treppe) bleiben klassisch verdrahtet. Das Haus muss ohne die
   Steuerung bedienbar bleiben — auch weil niemand außer dem Entwickler sie
   reparieren kann.
2. **Der Rückweg kommt vor dem Vorwärtsweg.** Kein Update ohne getesteten
   Weg zurück.
3. **Die Nutzerkonfiguration ist unersetzlich.** Code lässt sich neu bauen,
   die eingepflegte Kanalbelegung des ganzen Hauses nicht.

---

## Betrieb als systemd-Dienst

Umgesetzt in `nix/modul.nix`. Was daraus entsteht — hier zum Nachlesen, ohne
Nix auswerten zu müssen:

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

Gegenüber dem ursprünglichen Entwurf geändert: `RestartSec` von 2 s auf 5 s
(bei endlosen Neustarts muss kein Rekord aufgestellt werden, und die Sicherung
vor dem Start soll nicht im Sekundentakt gerufen werden), dazu
`StartLimitIntervalSec`, `ExecStartPre` und `ReadWritePaths` für die
Sicherung.

### Begründungen

- **Capabilities statt root:** Der Dienst braucht genau zwei Rechte
  (Raw-Sockets, Interface-Zugriff). Alles andere bekommt er nicht.
- **`Restart=always`:** Ein abgestürzter Dienst lässt das ganze Haus dunkel.
  Er muss von selbst wiederkommen. `RestartSec` bewusst kurz.
- **`StateDirectory`:** legt `/var/lib/hausautomation` mit den richtigen Rechten
  an. Dort liegt die SQLite-Datei — **nicht** im Arbeitsverzeichnis des
  Entwicklers.
- **Echtzeit-Grenzen:** ohne `LimitRTPRIO` scheitert das Setzen der
  Echtzeit-Priorität mit "Operation not permitted".

### Worauf `Restart=always` sich verlassen kann

Damit ein Neustart überhaupt greift, muss der Prozess erst einmal **enden**.
Das ist nicht selbstverständlich, und beide Gegenbeispiele sind schon
aufgetreten: ein Webserver, der ohne Buszyklus weiterlief, und ein Buszyklus,
der ohne Webserver weiterlief. Beide sahen für systemd gesund aus.

Deshalb gilt jetzt: **endet eine der beiden Welten, endet der Prozess mit einem
Fehlercode.** Begründung und Umsetzung in `docs/architektur.md`, Abschnitt
"Die beiden Welten sterben gemeinsam".

Für die Unit heißt das: `Restart=always` tut, was es soll. Der Preis ist, dass
ein dauerhaft belegter Port zu einem Start-Absturz-Zyklus führt — sichtbar im
Journal, siehe nächster Punkt.

Ein **gestörter Bus** gehört ausdrücklich nicht mehr dazu. Er beendet den
Prozess nicht: der Takt läuft weiter, die Oberfläche bleibt erreichbar und
sagt, was los ist, und der Adapter holt sich den Bus selbst zurück. Siehe
`docs/architektur.md`, Abschnitt "Was bei einem Busausfall passiert". Ein
Neustart hätte hier auch nichts geholfen — er hätte nur zusätzlich die
Bedienung weggenommen und den Sollzustand verworfen.

### Was den Dienst beendet und was nicht

Dieselbe Regel gilt auch **beim Start**, und das ist nicht selbstverständlich.
Es läge nahe, beim Start strenger zu sein als im Betrieb: einen Ausfall
aushalten, aber auf einer vorhandenen Strecke bestehen und sonst enden. Nach
einem Stromausfall ist der Rechner jedoch schneller oben als die Klemmen — der
fehlende Bus beim Start ist der häufigere Fall —, und der Bediener stünde dann
vor einer toten Adresse ohne jeden Hinweis.

| Fall | Der Prozess … | Warum |
| --- | --- | --- |
| Adresse belegt | **endet** | Der Riegel gegen zwei Master an einem Strang. Wer zuerst da ist, hat die Adresse; der zweite darf den Bus nicht anfassen. |
| Datenbank nicht zu öffnen | **endet** | Ohne Konfiguration wäre die Oberfläche eine Attrappe, in der jede Seite scheitert. |
| Rahmenspeicher verbraucht | **endet** | Aus diesem Zustand führt kein Weg zurück (siehe unten). |
| TX/RX-Thread endet im Betrieb | **endet** | Mit dem TX/RX-Thread ist der Rahmenspeicher fort — derselbe Fall, nur später. |
| Schnittstelle fehlt | läuft weiter | Der USB-Adapter kommt nach dem Umstecken wieder. |
| Karte ausgeschaltet | läuft weiter | Ein `ip link set up` genügt, und der Dienst merkt es beim nächsten Versuch. |
| `CAP_NET_RAW` fehlt | läuft weiter | Kommt nicht von selbst zurück — aber die Meldung im Busband ist vor Ort mehr wert als eine im Journal. |
| Bus antwortet nicht | läuft weiter | Der Normalfall nach einem Stromausfall. |

Das Kriterium ist zweiteilig: **kommt es von selbst zurück**, und **ist die
Oberfläche ohne dieses Ding noch etwas wert?** Ein fehlender Bus kommt zurück,
und die Oberfläche ist ohne ihn genau das, was der Bediener dann braucht.

Kommt der Bus beim Start nicht, geschieht dies:

- Der Dienst läuft, die Oberfläche ist erreichbar.
- Das **Busband** steht mit dem Grund im Klartext — derselbe Anblick wie bei
  einer Störung im Betrieb.
- Die **Zuordnung kommt aus dem zuletzt gespeicherten Scan.** Das Haus steht
  also vollständig da, mit unbekannten Istwerten. Ohne das hätte die
  Oberfläche null Datenpunkte, und ein leeres Haus ist kaum besser als eine
  tote Adresse.
- Der Scan wird **nicht** gesichert und **nicht** abgeglichen. Beides bräuchte
  einen Bus, den niemand gesehen hat.
- Die Leiter aus dem Busausfall-Auftrag holt den Bus: 200 ms, dann wachsende
  Abstände bis 30 Sekunden.

Sobald der erste Scan gelingt, läuft alles wie nach einer Störung im Betrieb:
Abgleich gegen die Datenbank, neue Zuordnung, gemeldet statt stillschweigend
übernommen.

**Ein Sollwert kann dabei älter sein als der Bus.** Wer nach einem Stromausfall
vor dem Panel steht und das Licht einschaltet, erzeugt einen Sollwert, bevor der
Bus je geantwortet hat. Ist in der Zwischenzeit am Schaltschrank gearbeitet
worden, träfe er womöglich einen anderen physischen Ausgang. Deshalb verwirft
die Sicherheitsschicht beim ersten gelungenen Scan jeden Sollwert, dessen Kanal
nicht mehr da ist oder in die andere Richtung zeigt — synchron zwischen Scan und
nächstem Takt, nicht erst, wenn die Bedien-Welt ihre neue Zuordnung geschickt
hat. Dazwischen lägen bis zu 250 ms, in denen der Zyklus weiterschreibt.

### Der verbrauchte Rahmenspeicher

Der eine Fall, in dem der Prozess trotz allem endet — und er ist nicht
theoretisch, der USB-Adapter hat sich im Betrieb schon einmal verabschiedet.

`ethercrab` teilt seinen Rahmenspeicher **einmal je Prozess** auf, und der
Startvorgang des TX/RX-Threads verschluckt die beiden Hälften, wenn das Öffnen
des Sockets scheitert. Danach lässt sich der Adapter in diesem Prozess nicht
mehr herstellen, gleich wie oft man es versucht.

Der Adapter prüft deshalb **alles, was ohne den Bus zu beantworten ist, vor dem
Aufteilen**: Schnittstelle vorhanden, Karte eingeschaltet, `CAP_NET_RAW` da.
Damit bleibt beim **Öffnen** als Restfall nur ein Rennen gegen einen im selben
Augenblick gezogenen Stecker.

**Der zweite Weg dorthin ist der TX/RX-Thread, der im Betrieb endet.** Die
Aufgabe von `ethercrab` kehrt mit einem Fehler zurück, der Thread endet — **und
nimmt beide Hälften des Rahmenspeichers mit**, denn herausgegeben werden sie nur
bei einem geordneten Ende, nicht auf dem Fehlerweg. Das `MainDevice` bleibt
dabei stehen und sieht unverändert aus.

Ein im Betrieb gezogener USB-Adapter ist ein Weg dorthin, aber **nicht der
einzige, und die Meldung darf ihn nicht behaupten.** Genau das tat sie eine
Zeitlang: der Grund stand fest verdrahtet als „die Karte ist im Betrieb
verschwunden", während das Ergebnis der laufenden Aufgabe mit `let _ =`
weggeworfen wurde. Im Feld endete der Dienst dann mehrfach am Tag mit dieser
Meldung, und das Kernel-Log zeigte zu denselben Zeitpunkten *kein* Ereignis zur
Karte — kein USB-Abgang, kein Trägerwechsel. Die einzige belastbare Auskunft
fiel genau dort an, wo sie verworfen wurde. Sie wird jetzt festgehalten und
wörtlich mitgemeldet; die Meldung nennt die Tatsache und hängt den gemeldeten
Grund an.

Ohne eine eigene Beobachtung wäre das von außen eine gewöhnliche
Busstörung: die Leiter scannte alle 30 Sekunden weiter, jeder Versuch liefe in
die Zeitgrenze, und das Busband verspräche eine Wiederherstellung, die nicht
mehr kommen kann — **auch dann nicht, wenn der Adapter wieder eingesteckt
wird**, denn der Rahmenspeicher bleibt vergeben. Der Adapter führt deshalb ein
Lebenszeichen des TX/RX-Threads mit; fällt es, gilt die Verbindung beim
nächsten Versuch als verbraucht.

Bemerkt wird das **nicht im Takt**, sondern auf der zweiten Sprosse der Leiter:
der Takt läuft in die Zeitgrenze, nach fünf Fehlschlägen gilt der Bus als
gestört, der erste Wiederherstellungsversuch scheitert ebenfalls, und der
zweite führt über den Scan in das Herstellen der Verbindung. Dort fällt es
auf. Das kostet gut eine halbe Sekunde und hält dafür die Stelle mit den
härtesten Zusagen frei von einer zusätzlichen Abfrage.

Tritt er ein, endet der Prozess — und das ist keine Ausnahme von der Regel oben,
sondern ihre Folge: **Weiterlaufen lohnt sich nur, solange Wiederherstellung
möglich ist.** Sonst liefe die Leiter ewig ins Leere, und ein aussichtsloser
Zustand sähe im Busband aus wie einer, der sich gleich erholt. Der Neustart ist
zudem billig geworden, seit der Dienst auch ohne Bus hochkommt: nach fünf
Sekunden ist die Oberfläche wieder da.

Vor dem Ende bekommt der Grund noch eine halbe Sekunde im Busband, damit ihn der
Bediener lesen kann, statt vor einer wortlos verschwindenden Seite zu stehen.

### Entschieden: endlos neu starten

`Restart=always`, `RestartSec=5s`, **`StartLimitIntervalSec=0`**. Letzteres
schaltet die Ratengrenze ab; ohne das greift die Voreinstellung von systemd
(fünf Starts in zehn Sekunden) und der Dienst bliebe stehen, bis jemand
hinschaut.

Die Abwägung war: Aufgeben heißt, das Haus bleibt dunkel, bis jemand
hinsieht. Endlos heißt, ein möglicher Dauerzyklus aus Start und Absturz.

Ausschlaggebend ist, was überhaupt noch zu einem Zyklus führen kann. Der
häufigste Grund war ein gestörter Bus — und der beendet den Prozess seit dem
Busausfall-Auftrag nicht mehr. Was bleibt, sind Fälle wie eine fehlende
Netzwerkschnittstelle, und genau die kann **von selbst zurückkommen**: der
USB-Adapter hat sich im Betrieb schon einmal verabschiedet und kam nach dem
Umstecken wieder. Endloses Weiterversuchen holt die Steuerung dann ohne Zutun
zurück; ein aufgegebener Dienst bräuchte einen Menschen, der es merkt.

Der Preis ist begrenzt: ein Startversuch alle fünf Sekunden kostet nichts, und
die Sicherung vor dem Start hat gegen die Schleife eine eigene Sperre (siehe
unten).

### Was noch zu entscheiden ist

- `systemd`-Watchdog (`WatchdogSec` plus Lebenszeichen aus dem Buszyklus):
  fängt den Fall ab, dass der Prozess läuft, aber der Zyklus steht. Weniger
  dringend, seit die beiden Welten gemeinsam enden — aber nicht überflüssig:
  der Watchdog deckt zusätzlich den Fall ab, dass der Zyklus **hängt**, statt
  zurückzukehren. `GET /api/gesundheit` liefert die Zahlen dafür.

---

## Netzwerkschnittstelle

Der EtherCAT-Master hängt an genau einer Netzwerkschnittstelle. Welche das
ist, muss über Jahre dieselbe Antwort haben — auch nach einem Umstecken oder
einem Tausch der Karte.

### Der Name hängt am USB-Port

Aus dem Betrieb: Derselbe USB-Adapter hieß `enp0s20f0u5`, nach dem Umstecken
in eine andere Buchse `enp0s20f0u2`. Die vorhersagbaren Namen des Kernels
kodieren den Pfad, über den das Gerät hängt — bei USB also die Portnummer.

Damit ist jede fest verdrahtete Schnittstelle in der Unit eine Zeitbombe: Ein
Umstecken, ein anderer Hub, ein Ersatzadapter — und der Dienst startet mit
einem Namen, den es nicht mehr gibt. Sichtbar wird das erst, wenn im Haus das
Licht nicht mehr schaltet.

### Lösung: fester Name über die MAC-Adresse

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
networkd läuft. So steht es auch ausdrücklich in der nixpkgs-Quelle, und
darauf beruht, dass hier kein Netzwerk-Daemon eingeschaltet werden muss, den
sonst niemand braucht.

Begründungen:

- **Präfix kleiner als 99.** Die Voreinstellung `99-default.link` benennt
  sonst zuerst um; die eigene Regel muss vorher greifen.
- **Eigener Name statt `ethX`.** Namen, die der Kernel selbst vergeben könnte,
  führen zu Kollisionen. `ethercat0` sagt außerdem, wofür die Karte da ist.
- **Der Bezug ist die Karte, nicht der Steckplatz.** Beim Tausch des Adapters
  wird eine Zeile geändert — die MAC-Adresse — und sonst nichts.

### Die Karte muss eingeschaltet sein

Dritte Erkenntnis aus dem Betrieb, und sie folgt unmittelbar aus der zweiten:
**nach dem Umbenennen stand die Karte auf `state DOWN`.**

Der Zusammenhang ist tückisch. Solange der NetworkManager die Karte verwaltete,
schaltete er sie nebenbei mit ein — niemand musste daran denken. Sobald sie ihm
entzogen wird, tut es niemand mehr. Eine ausgeschaltete Karte steht aber
weiterhin in `ip link show`, sie hat ihren Namen, der Raw-Socket lässt sich
öffnen und binden. Nur verlässt kein einziger Rahmen den Rechner. Der Fehler
äußert sich weit später als "kein Gerät antwortet" — man sucht ihn am Bus,
und er sitzt an der Karte.

Der Adapter prüft deshalb `/sys/class/net/<name>/flags` auf `IFF_UP` und sagt es
im Klartext, bevor er irgendetwas öffnet. Ausdrücklich `IFF_UP` und **nicht**
den `operstate`: `ip link show` schreibt "state DOWN" auch für eine
eingeschaltete Karte ohne Träger (`NO-CARRIER`, Kabel ab oder Koppler
stromlos). Der Fall darf das Öffnen nicht aufhalten — aus ihm wird eine
gewöhnliche Busstörung, aus der die Leiter zurückfindet. Die Unterscheidung
steht in `docs/hardware.md`.

Eingeschaltet wird sie von einer eigenen Unit, die an das **Gerät** gebunden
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

Begründungen:

- **Die Bindung an das Gerät ist der eigentliche Gewinn.** Die Unit läuft
  jedes Mal, wenn die Karte auftaucht: nach dem Boot, nach dem Umstecken des
  USB-Adapters, nach dem Tausch. Ein einmaliges Einschalten hätte der erste
  gezogene Stecker erledigt — und seit der Dienst ohne Bus hochkommt, startet er
  auch nicht mehr neu, um es nachzuholen.
- **Kein `systemd-networkd`.** `ActivationPolicy=always-up` wäre die
  naheliegende Lösung, schaltet aber networkd auf dem ganzen Rechner scharf und
  legt sich mit dem NetworkManager an, von dem die übrigen Adressen kommen.
- **Nicht in der `.link`-Datei.** Die kennt kein "einschalten": sie benennt,
  setzt MTU und MAC.
- **Erst IPv6 aus, dann einschalten.** Andersherum bildet der Kernel im
  Augenblick des Einschaltens eine Link-Local-Adresse und schickt Router
  Solicitations und MLD-Meldungen auf einen Bus, auf dem nur EtherCAT etwas zu
  suchen hat. Als Einstellung der Unit und nicht als `boot.kernel.sysctl`:
  letztere gälte nur beim Systemstart und wäre nach dem Umstecken fort.
- **Der Bindestrich vor `sysctl`.** Läuft der Kernel ohne IPv6, gibt es den
  Schalter nicht — ohne den Bindestrich scheiterte die Unit, und die Karte
  bliebe aus.
- **`unmanaged` für den NetworkManager.** Sonst holt er DHCP, setzt eine
  Adresse und schaltet die Karte bei Leerlauf wieder ab. Jeder IP-Rahmen auf dem
  Strang ist Störung.
- **Der Dienst schaltet sie nicht selbst ein**, obwohl er `CAP_NET_ADMIN`
  besitzt. Wer eine Netzwerkkarte einschaltet, ändert den Zustand des Systems;
  das ist Sache der Unit, nicht des Adapters.

Der Dienst hängt mit `wants` daran, nicht mit `requires`: die Karte soll
eingeschaltet sein, bevor der erste Scan läuft — fehlt sie ganz, startet er
trotzdem.

### Der USB-Adapter taugt nicht für den Dauerbetrieb

Zweite Erkenntnis aus dem Betrieb: Der verwendete USB-Adapter (RTL8153) ist
nach etwa zwölf Stunden Dauerbetrieb auf **USB-Ebene** ausgestiegen — Fehler
`-71`, das Gerät war nicht mehr enumerierbar. Kein Software-Problem, keine
EtherCAT-Sache: Erst das physische Umstecken hat den Adapter zurückgeholt.

Für die Entwicklung am Schreibtisch ist das hinnehmbar. Für ein System, das
über Jahre unbeaufsichtigt das Haus steuert, ist es das nicht — ein Ausfall,
der nur durch Hingehen und Anfassen behebbar ist, verletzt den ersten
Grundsatz.

Konsequenz: **Für den Dauerbetrieb eine eingebaute Netzwerkkarte einplanen**
(PCIe oder onboard), nicht USB. Die `systemd.link`-Regel bleibt davon
unberührt — nur die MAC-Adresse ändert sich.

---

## Ausliefern und Aktualisieren

> **Dieser Abschnitt beschreibt NixOS.** Von hier an bis „Regeln" stehen
> `nixos-rebuild`, Flakes und ein NixOS-Modul; so wird die Anlage des Autors
> betrieben, und dort sind die Zusagen geprüft.
>
> **Auf jeder anderen systemd-Distribution geht es genauso**, nur von Hand: die
> Unit steht vollständig und mit allen Begründungen oben unter „Betrieb als
> systemd-Dienst", das Sicherungsskript liegt als `nix/sicherung.sh` bei, und
> gebaut wird mit `cargo build --release`. Was NixOS beisteuert, ist das
> Zusammenstecken und das Zurückrollen — nicht der Dienst selbst. Wer Debian
> oder Arch fährt, liest hier die Absicht und legt Unit, Timer und Benutzer
> selbst an.

### Weg

Das Programm ist ein **Paket in der eigenen Flake** (`nix/paket.nix`), dazu ein
**NixOS-Modul** im selben Repo (`nix/modul.nix`), das die Unit oben
bereitstellt. Wie man das Modul einbindet, steht unten.

Damit ist ein Update:

```bash
# im Arbeitsbaum
git pull            # oder eigene Aenderungen
cargo test          # muss gruen sein
nix build .#hausautomation

# auf dem Zielsystem
sudo nixos-rebuild switch
```

Und ein Rückweg:

```bash
sudo nixos-rebuild switch --rollback
# oder im Bootmenue eine aeltere Generation waehlen
```

### Ein getrennter Auscheckstand für den Betrieb

`nix/paket.nix` filtert seine Quellen nach Pfaden, nicht nach Git. Was im
importierten Verzeichnis liegt, geht beim nächsten `switch` live — auch
Uncommittetes. Für den Betrieb gehört deshalb ein eigener Auscheckstand an
einen festen Ort (`/var/src/hausautomation`), getrennt von dem Verzeichnis, in
dem entwickelt wird.

Ausgerollt wird dann so:

```bash
git push                                                   # im Arbeitsbaum
sudo git -C /var/src/hausautomation fetch origin
sudo git -C /var/src/hausautomation reset --hard origin/master
sudo git -C /var/src/hausautomation log --oneline -1       # was liegt jetzt da?
sudo nixos-rebuild switch
```

`reset --hard` und nicht `pull`: der Auscheckstand ist ein Abbild, kein
Arbeitsplatz. Wer dort von Hand etwas ändert, will das beim nächsten Ausrollen
verlieren — sonst läuft im Haus etwas, das in keinem Commit steht.

### Das Modul einbinden

Zum Einrichten gibt es zwei Wege — je nachdem, wie das Zielsystem gepflegt
wird. **Das Modul hängt an keiner Stelle an der Flake**: `nix/modul.nix` läßt
sich direkt importieren. Die Flake tut nur eins, sie setzt
`services.hausautomation.paket` vor. Ein klassisches System mit Kanälen und
`configuration.nix` muß also nicht umgestellt werden.

#### Klassisches System mit `configuration.nix`

In `/etc/nixos/configuration.nix`; `pkgs` steht dort schon im Funktionskopf:

```nix
  imports =
    [ ./hardware-configuration.nix
      /var/src/hausautomation/nix/modul.nix
    ];

  services.hausautomation = {
    enable = true;

    # Was sonst die Flake vorsetzt.
    paket = pkgs.callPackage /var/src/hausautomation/nix/paket.nix { };

    # Gibt der Karte über ihre MAC-Adresse den festen Namen ethercat0 —
    # sonst hängt der Name an der USB-Portnummer. Ablesen: ip -o link show
    netzwerkkarte.mac = "02:00:00:00:00:01";
  };
```

Danach `sudo nixos-rebuild switch` wie gewohnt. Kein `nix flake`, keine
experimentellen Funktionen, Rückrollen weiter über die Generationen.

Zwei Folgen, die man kennen muß:

- **nixpkgs kommt aus dem Kanal des Systems, nicht aus `flake.lock`.** Gebaut
  wird mit der Rust-Toolchain des Kanals; `flake.lock` gilt dann nur noch für
  `nix build` und `nix develop` im Arbeitsbaum. Ein `nix-channel --update` kann
  damit den Bau des Dienstes verändern.
- **Der Pfad im Import ist Teil der Systemkonfiguration.** Was dort liegt, geht
  beim nächsten `switch` live — auch Uncommittetes, denn `nix/paket.nix`
  filtert nach Pfaden, nicht nach Git. Genau deshalb der eigene Auscheckstand
  aus dem Abschnitt oben.

`systemd.network.links` setzt den festen Kartennamen auch dann, wenn
`systemd-networkd` aus ist und die Adressen vom NetworkManager kommen:
`.link`-Dateien liest udev, unabhängig von networkd.

#### Zielsystem mit Flake

Pinnt das ganze System über `flake.lock`, und das Paket kommt von selbst aus
derselben Flake. Preis: einmalige Umstellung,
`nix.settings.experimental-features = [ "nix-command" "flakes" ]`, Kanäle sind
für das System danach wirkungslos, und nixpkgs kann zweimal im Store liegen,
wenn Projekt- und System-Input auseinanderlaufen. Lohnt, wenn das System
gepinnt sein soll — nicht allein, um diesen Dienst zu aktivieren.

In der `flake.nix` des Zielsystems:

```nix
{
  inputs.hausautomation.url = "github:…/hausautomation";   # oder path:/pfad/zum/repo

  outputs = { nixpkgs, hausautomation, ... }: {
    nixosConfigurations.hausrechner = nixpkgs.lib.nixosSystem {
      system = "x86_64-linux";
      modules = [
        ./configuration.nix
        hausautomation.nixosModules.default
        {
          services.hausautomation = {
            enable = true;
            # Gibt der Karte über ihre MAC-Adresse den festen Namen
            # ethercat0 — sonst hängt der Name an der USB-Portnummer.
            netzwerkkarte.mac = "02:00:00:00:00:01";
          };
        }
      ];
    };
  };
}
```

Aktiviert wird dann mit `sudo nixos-rebuild switch --flake .#hausrechner`.

Weitere Stellschrauben des Moduls: `adresse` (Vorgabe `0.0.0.0:8080`),
`schnittstelle` (Vorgabe `ethercat0`), `mock`, `datenbank` und alles unter
`sicherung.`.

### Nachsehen, was läuft

```bash
systemctl status hausautomation
journalctl -u hausautomation -f
curl localhost:8080/api/gesundheit      # Takte, verspätete Takte, längste Taktlücke
curl localhost:8080/api/bus             # dazu der Buszustand: gestört seit wann, Versuche, Grund
```

**Jeder Neustart legt kurz das Licht im ganzen Haus um** — Ausgänge starten aus
(Sicherheitsregel 4). Updates gehören in eine ruhige Tageszeit, nicht um 20 Uhr
an einem Winterabend.

### Wenn der Dienst nicht startet

```bash
systemctl status hausautomation
sudo systemctl start hausautomation
journalctl -u hausautomation -n 30 --no-pager
```

Die Meldung im Journal sagt, welcher der Fälle aus der Tabelle unter
"Betrieb als systemd-Dienst" vorliegt — belegte Adresse, fehlende Karte,
fehlende Rechte. Was welche Meldung bedeutet, steht dort.

### Die Oberfläche steckt im Binary

`web/oberflaeche/` wird beim Übersetzen eingebettet. Der Betriebsstand ist
damit **eine Datei**: kein Verzeichnis, das zur Laufzeit am richtigen Ort liegen
muss, und kein Weg, den ein Client zusammensetzen könnte. Ausgeliefert wird
ausschließlich, was in der Tabelle in `crates/ha-api/src/oberflaeche.rs` steht.

Der Inhaltstyp steht dort **nicht** je Eintrag, sondern wird aus der Endung
abgeleitet — was man beim Eintragen mitschreiben muss, ist beim nächsten Modul
falsch. Für eine Endung ohne Inhaltstyp scheitert schon der Übersetzungslauf.

Ein fehlender Eintrag ist kein kleiner Fehler: der Weg endet dann im
404-Zweig, und der antwortet mit `application/json`. Ein Modul, das so ankommt,
lehnt der Browser ab — die Seite bleibt leer, obwohl eine Antwort kam. Deshalb
holt sich `alle_module_der_oberflaeche_sind_abrufbar` seine Liste aus dem
Quellbaum statt aus einer zweiten Aufzählung im Test und prüft je Weg **auch
den Inhaltstyp**. Eine neue Datei unter `web/oberflaeche/`, die niemand
einträgt, macht damit den Paketbau rot.

### Der Entwicklungsstand liefert mehr aus als der Betriebsstand

Unter `/pruefung.html` liegt eine Seite, die `js/zustand.js` im Browser
durchrechnet — die fünf Zustände und die Regel, dass `null` nie als "aus"
erscheint. Sie läuft damit in genau der Umgebung wie die echte Oberfläche.

**Sie gehört nur zum Entwicklungsstand.** Ihr Eintrag in der
Auslieferungstabelle hängt an `debug_assertions`; im `--release`-Bauvorgang
fällt mit dem Eintrag auch das `include_str!` weg. Im Betriebsstand liegt sie
also nicht im Binary und antwortet dort nicht — im Haus soll keine Fläche
erreichbar sein, die niemand braucht.

Geprüft wird das in beide Richtungen: `cargo test` verlangt, dass die Seite da
ist, `cargo test --release`, dass sie fehlt.

**Und der Paketbau prüft es mit.** `nix/paket.nix` führt in seiner Prüfphase
genau diese Tests aus — in Release, denn ein Nix-Bau ist einer. Das Paket baut
also nicht, wenn die Prüfseite im Betriebsstand landet; die Zusage hängt
nicht daran, dass jemand vorher an `cargo test --release` gedacht hat.

Bewusst läuft dort **nicht** die ganze Testsuite: `langsamer_leser` misst
Taktlücken gegen eine Zeitschranke und wird auf einem ausgelasteten Rechner
irgendwann falsch rot. Ein Update, das aus dem falschen Grund nicht baut, ist
im Haus teurer als der entgangene Nachweis — die volle Suite läuft vorher im
Arbeitsbaum.

### Regeln

- **Nie am laufenden System kompilieren.** Der Betriebsstand kommt aus einem
  gebauten Paket, nicht aus dem Arbeitsverzeichnis.
- **`flake.lock` gehört ins Repo.** Nur so ist ein Stand reproduzierbar.
- **Vor jedem Update die Datenbank sichern** (siehe unten). Automatisch, nicht
  aus Disziplin.
- **Updates bewusst terminieren.** Grund im nächsten Abschnitt.

---

## Was beim Neustart passiert

Sicherheitsregel 4 sagt: Ausgänge starten aus. Das ist richtig — und hat
Folgen, die man kennen muss:

- **Jedes Update legt kurz das Licht im ganzen Haus um.** Ein Neustart um
  20 Uhr an einem Winterabend ist eine schlechte Idee.
- **Positionen von Rollladen und Markisen gelten als unbekannt**, bis eine
  Referenzfahrt stattgefunden hat — außer bei Antrieben, die als *nicht von
  Hand verstellbar* eingetragen sind. Siehe „Antriebe ohne Handkurbel" unten.
- **Das Notlicht geht während des Neustarts an**, weil das Ruhestrom-Relais
  abfällt. Erwartetes Verhalten, aber es sieht nach Störung aus.

Konsequenz: Updates gehören in eine ruhige Tageszeit, nicht zwischen Tür und
Angel.

### Antriebe ohne Handkurbel

Hat ein Rollladen keine Handkurbel, lässt er sich nur über diese Anlage
bewegen — wer ihn von Hand verstellen wollte, müsste ihn abklemmen. Dann kann
sich zwischen zwei Läufen nichts an seiner Lage geändert haben, und die
Position beim Neustart zu vergessen wäre eine unnötige Referenzfahrt.

Dafür gibt es in der Gerätezeile der Konfiguration den Haken **„von Hand
verstellbar"**. Er ist **vorgewählt** — die Steuerung nimmt an, dass jemand
kurbeln kann, bis Sie das Gegenteil sagen. Nehmen Sie ihn weg, merkt sich die
Anlage die Position des Antriebs über einen Neustart hinweg.

Zwei Dinge, die dabei gelten:

- **Fuhr der Antrieb, als der Prozess endete, gilt die Position nicht.** Bei
  einem Stromausfall mitten in der Fahrt weiß niemand, wie weit der Behang noch
  gekommen ist; die Anlage sagt dann „unbekannt" wie bisher. Eine Fahrt in eine
  Endlage stellt sie wieder her.
- **Ohne gemessene Fahrdauer gibt es nichts zu merken.** Es gibt dann überhaupt
  keine Position — siehe „Die Fahrdauer eines Antriebs eintragen".

Setzen Sie den Haken später wieder, wird die gespeicherte Position verworfen.
Das ist Absicht: ab dann kann jemand gekurbelt haben, und ein alter Wert wäre
geraten.

---

## Die Abschaltgrenze eines Antriebs einstellen

Jeder Rollladen hat eine Höchstdauer je Fahrt (`geraet.abschaltgrenze_ms`, Vorgabe
zwei Minuten). Sie ist eine der drei Sicherheitsregeln für gegenläufige
Antriebe und wird in der Sicherheitsschicht erzwungen.

### Wogegen sie schützt — und wogegen nicht

Sie fängt einen **hängenden Fahrbefehl** ab: einen Fehler in dieser Software,
eine Bedienung, die den Halt nie schickt, einen Befehl, den niemand
zurücknimmt. Ohne sie liefe der Antrieb, bis jemand es bemerkt.

Sie schützt **nicht** vor einem klemmenden Behang und nicht vor einem
überlasteten Motor. Dafür hat der Rohrmotor seine eigene Endabschaltung und
einen Thermoschutz, und beide sitzen näher am Geschehen als jede Steuerung.
Wer die Abschaltgrenze knapp einstellt in der Hoffnung, damit den Antrieb zu schützen,
verwechselt die beiden.

### Wie der Wert ermittelt wird

1. Den Rollladen in eine Endlage fahren — ganz oben oder ganz unten.
2. In die andere Endlage fahren und die Zeit stoppen, vom Anfahren bis zum
   Stillstand. Das ist die **echte Fahrdauer**, typisch zwanzig bis dreißig
   Sekunden.
3. Einen Zuschlag aufschlagen: rund die Hälfte, mindestens zehn Sekunden. Ein
   Rohrmotor wird im Winter langsamer, ein Behang mit den Jahren schwergängig,
   und die Grenze darf im Alltag **nie** greifen.
4. Den Wert eintragen — 25 s gemessen, also etwa 40 s.

Eingetragen wird er in der Konfiguration unter **Lichter, Schalter, Geräte**,
im Feld „Abschaltgrenze" neben dem Gerätenamen, in Sekunden. Das geht
jederzeit und nicht nur beim Anlegen: welcher Wert richtig ist, weiß man erst,
wenn die Fahrdauer gemessen ist. Die neue Grenze gilt sofort — sie steht im
Fahrpaar, und das lädt die Sicherheitsschicht mit der Änderung neu.

Der Wert gehört also **über** die echte Fahrdauer, nicht darunter. Eine
Grenze, die mitten in der Fahrt greift, macht das Gerät unbenutzbar, und die
nächste Handlung des Nutzers ist, sie wegzudrehen. Eine Sicherheitsregel, die
sich wie ein Defekt anfühlt, wird umgangen.

Beide Fahrtrichtungen teilen sich einen Wert. Aufwärts dauert bei schwerem
Behang länger als abwärts; gemessen wird deshalb die **langsamere** Richtung.

---

## Die Fahrdauer eines Antriebs eintragen

Neben der Abschaltgrenze hat jeder Antrieb eine zweite Zeit:
`geraet.fahrdauer_ms`, die **gemessene** Dauer von Endlage zu Endlage. Sie ist
die Grundlage der Positionsschätzung.

Die beiden werden leicht verwechselt, bedeuten aber Gegensätzliches:

| | Abschaltgrenze | Fahrdauer |
|---|---|---|
| Was sie ist | eine **Grenze** | eine **Messung** |
| Wenn sie zu groß ist | der Antrieb läuft im Fehlerfall zu lange | die Position wandert zu langsam |
| Wenn sie zu klein ist | sie greift mitten in der Fahrt | die Position wandert zu schnell |
| Wenn sie fehlt | gibt es nicht — es gilt die Vorgabe | die Position bleibt **unbekannt** |

Aus einer Zahl beide zu machen ginge nicht: die Grenze soll über der echten
Fahrdauer liegen, die Messung soll sie genau treffen.

### Wie der Wert ermittelt wird

**Mit dem geführten Ablauf**, und nicht von Hand: In der Detailansicht des
Antriebs — die Kachel antippen — steht oben rechts ein Zahnrad. Es führt durch
die Messung:

1. Der Antrieb fährt ganz nach unten. Sie sehen hin und drücken **„Steht
   unten"**, sobald sich nichts mehr bewegt. Diese erste Fahrt stellt nur die
   Ausgangslage her.
2. Er fährt ganz nach oben. Wieder **„Steht oben"** drücken. Das ist die
   eigentliche Messung.
3. Der Ablauf zeigt beide Zeiten und trägt die **größere** ein. Übernehmen.
4. Optional die **Kontrollfahrt auf 50 %**: steht der Behang danach auf halber
   Höhe, stimmt die Zahl.

Gemessen wird dabei die **bestromte Zeit aus dem Buszyklus**, nicht die Uhr
des Browsers — Umschaltpause, Befehlsweg und Netzlaufzeit fallen heraus. Der
verbleibende Fehler ist Ihre Reaktionszeit, rund eine halbe Sekunde auf zwanzig,
und er zeigt immer in dieselbe Richtung: gedrückt wird *nach* dem Stillstand.
Das ist die sichere Seite, denn eine zu kurze Fahrdauer meldete die Endlage zu
früh.

Beide Richtungen teilen sich einen Wert, und eingetragen wird der größere:
aufwärts läuft ein schwerer Behang langsamer als abwärts, und die längere Zeit
referenziert eher zu spät als zu früh.

> **Warum die Software den Stillstand nicht selbst erkennt.** Es gibt keinen
> Geber am Rollladen und keine Strommessung an der Klemme. Steht der Motor an
> seiner eigenen Endabschaltung, bleibt der Ausgang trotzdem bestromt — von
> außen sieht das genauso aus wie eine laufende Fahrt. Jede Heuristik darüber
> wäre geraten, und eine geratene Fahrdauer erzeugt Positionen, die echt
> aussehen und falsch sind. Deshalb misst nicht die Software, sondern Ihr Auge;
> der Ablauf ist nur dazu da, Ihren Tastendruck so eindeutig wie möglich zu
> machen.

### Nach dem Übernehmen ist die Position kurz unbekannt

Das ist Absicht. Die Schätzung rechnet in Zeit, und eine Zeit aus der alten
Rechnung zeigt mit der neuen Fahrdauer auf eine andere Stelle. Die
Kontrollfahrt stellt die Position wieder her: sie fährt zuerst noch einmal
gegen die obere Endlage — der Behang steht dabei schon oben und bewegt sich
nicht — und erst danach auf 50 %. Wer die Kontrollfahrt überspringt,
referenziert bei der nächsten gewöhnlichen Fahrt in eine Endlage.

Falls die **Abschaltgrenze** zuschlägt, bevor Sie eine Endlage melden
konnten, sagt der Ablauf das und nennt den geltenden Wert. Dann erst die
Begrenzung erhöhen, dann erneut messen.

### Woher der Wert kam, steht daneben

In der Geräteliste steht hinter der Fahrdauer, wie sie zustande kam:

| Was dasteht | Was es heißt |
|---|---|
| `12,5 s · gemessen am 14.08.` | mit dem geführten Ablauf gemessen, auf etwa eine halbe Sekunde genau |
| `12,5 s · von Hand eingetragen am 14.08.` | jemand hat sie getippt — oft geschätzt |
| `12,5 s · Herkunft unbekannt` | die Anlage ist älter als diese Angabe; wie der Wert hineinkam, weiß niemand mehr |

Ohne Jahreszahl heißt „dieses Jahr". Was älter ist, trägt es mit:
`gemessen am 14.08.2025`.

Der Grund für die Angabe ist der Abstand: eine Fahrdauer sieht in einem Jahr
genauso aus wie am ersten Tag, und wer dann einer schlechten Position
nachgeht, fängt bei der Frage an, ob je gemessen wurde. Nach einer
Kalibrierung wechselt es auf **gemessen**, nach einer Handeingabe zurück auf
**von Hand eingetragen** — auch dann, wenn vorher „gemessen" dastand. Wer die
Zahl anfasst, verantwortet sie.

Änderungen, die die Fahrdauer nicht berühren — ein neuer Name, ein anderer
Raum —, lassen Herkunft und Datum stehen. Sonst machte jedes Umbenennen aus
einer alten Messung eine frische.

Das Datum stempelt der Server, nicht der Browser. Eine eingespielte Sicherung
bringt ihr eigenes Datum mit: sie zurückzuspielen misst nichts nach.

### Was ohne sie passiert

Der Antrieb fährt vollständig normal — auf, ab, Stop, Gedrückthalten. Nur
seine **Position** gibt es nicht: die Kachel zeigt dauerhaft „unbekannt", und
eine Zwischenposition lässt sich nicht anfahren, weil es keine Richtung
dorthin gibt. Erreichbar sind dann nur die Endlagen.

Das ist Absicht und kein Mangel. Ein gerechneter Vorgabewert — etwa
Abschaltgrenze geteilt durch 1,1 — wäre geraten, und eine geratene
Fahrdauer erzeugt eine Position, die echt aussieht und falsch ist. Niemand
sähe ihr an, dass sie nie gemessen wurde. Deshalb: keine erfundenen Werte.

### Warum die Abschaltgrenze darüber liegen muss

Die Schätzung führt keinen Punkt mit, sondern einen **Bereich**: die früheste
und die späteste Lage, die mit allem vereinbar sind, was bisher bestromt wurde.
Nach dem Start ist das der ganze Weg. Jede Fahrt verschiebt beide Schranken um
dieselbe Zeit, und die Endlagen stauchen sie — wer abwärts fährt, kommt nicht
weiter als bis unten. Fallen die Schranken zusammen, ist die Position bekannt:
nicht weil jemand sie gemessen hätte, sondern weil kein anderer Stand mehr
übrig ist. Das ist die **Selbstreferenzierung**, und weil Rollladen im Alltag
regelmäßig ganz hochfahren, richtet sich das System praktisch täglich selbst.

Eine Fahrdauer in dieselbe Richtung genügt dafür — mit oder ohne Pausen
dazwischen. Ein stehender Behang bewegt sich nicht, also bleibt gültig, was er
schon gefahren ist; zwei Drücke von je sechs Sekunden legen denselben Weg
zurück wie einer von zwölf. Nur eine Fahrt in die **Gegenrichtung** macht den
Bereich wieder breit. Das ist wesentlich für die Bedienung im
Gedrückthalten: dort geht der Finger hoch, sobald sich nichts mehr bewegt —
also nach ungefähr einer Fahrdauer und nie darüber hinaus.

Eine Fahrt in die Endlage läuft zusätzlich mit **Zuschlag** (zehn Prozent),
damit der Rohrmotor sich sicher an seiner eigenen Endabschaltung stoppt, auch
wenn die eingetragene Fahrdauer etwas zu kurz geraten ist. Liegt die
Abschaltgrenze unter Fahrdauer plus Zuschlag, schneidet sie jede
Referenzfahrt ab. Die Position würde dann nie wieder sicher und driftete von
Fahrt zu Fahrt weiter — es sähe aus, als würde der Rollladen „ungenau".
Deshalb weist der Stimmigkeitstrichter diese Kombination ab, bevor sie
entsteht.

### Wann die Position verloren geht

- **Nach jedem Neustart** des Dienstes. Sicherheitsregel 4: niemand weiß, ob
  während des Stillstands von Hand gekurbelt wurde.
- **Nach jeder Busstörung.** Während der Toleranz wurde bestromte Zeit
  gezählt, von der niemand weiß, ob die Klemmen sie ausgeführt haben.
- **Wenn die Fahrdauer geändert wird.** Die alte Position stammt aus der alten
  Rechnung.

In allen drei Fällen stellt die nächste Fahrt in eine Endlage sie wieder her.

---

## Sicherung der Konfiguration

Die SQLite-Datei enthält die gesamte Einpflegearbeit: jeden benannten Kanal,
jede Raumzuordnung, jede Abschaltgrenze. Sie ist der einzige Teil des Systems, der
sich nicht neu bauen lässt.

- **Täglich automatisch** exportieren, versioniert (Datum im Dateinamen).
  → gebaut: Timer um 03:30 nach `/var/backup/hausautomation/`, 90 Tage
  Aufbewahrung, die letzten drei Stände bleiben immer stehen.
- **Auf ein zweites Gerät**, nicht nur auf dieselbe Platte. Ein Plattenfehler
  darf nicht beides treffen. → **offen.** Die Sicherungen liegen bisher auf
  derselben Platte wie die Datenbank; wogegen das schützt und wogegen nicht,
  steht gleich unten. Bis dahin von Hand abholen.
- **Vor jedem Update** zusätzlich sichern. → gebaut als `ExecStartPre`.
- **Wiederherstellung proben.** Eine Sicherung, die nie zurückgespielt wurde,
  ist keine Sicherung, sondern eine Vermutung. → Der Weg steht als
  Befehlsfolge unten unter „Wiederherstellen".

### Wogegen die Sicherung schützt — und wogegen nicht

**Sie schützt gegen:**

- **Fehlgriff in der Konfiguration.** Ein Raum gelöscht, eine Benennung
  überschrieben, eine Sicherung falsch eingespielt.
- **Mißlungenes Update.** Eine Migration, die nicht tut, was sie soll.
- **Beschädigte Datenbank.** Stromausfall im falschen Moment,
  Dateisystemfehler.

**Sie schützt nicht gegen Plattenschaden.** Die Sicherungen liegen auf
derselben Platte wie die Datenbank. Stirbt sie, ist beides fort. Ein zweites
Gerät ist damit **nicht** erledigt — bis es eingerichtet ist, holt man die
Sicherungen von Hand auf einen anderen Rechner:

```bash
rsync -av --rsync-path='sudo rsync' hausrechner:/var/backup/hausautomation/ ~/sicherungen/
```

### Wiederherstellen

Eine Sicherung, die nie zurückgespielt wurde, ist eine Vermutung. Der ganze
Weg, einmal ausgeführt:

```bash
# 1. Welche Stände gibt es?
sudo ls -lt /var/backup/hausautomation/

# 2. Dienst anhalten — die Datenbank darf beim Tausch niemandem gehören.
sudo systemctl stop hausautomation

# 3. Den gewünschten Stand einsetzen.
sudo cp /var/backup/hausautomation/hausautomation-2026-08-03T03-30-00.sqlite \
        /var/lib/hausautomation/hausautomation.sqlite

# 4. WAL und Shared Memory des alten Standes wegräumen.
#    Ohne diesen Schritt spielt SQLite ein fremdes Schreibprotokoll auf die
#    frisch eingesetzte Datei — und macht sie damit kaputt.
sudo rm -f /var/lib/hausautomation/hausautomation.sqlite-wal \
           /var/lib/hausautomation/hausautomation.sqlite-shm

# 5. Rechte zurechtrücken: die Kopie gehört sonst root und der Dienst kommt
#    nicht an seine eigene Datenbank.
sudo chown hausautomation:hausautomation /var/lib/hausautomation/hausautomation.sqlite
sudo chmod 0640 /var/lib/hausautomation/hausautomation.sqlite

# 6. Weiter.
sudo systemctl start hausautomation
journalctl -u hausautomation -n 20
```

Danach steht in der Oberfläche wieder der gesicherte Stand. **Die Ausgänge
starten aus** — auch die, die vor dem Anhalten an waren.

Proben läßt sich das ohne Risiko fürs Haus:

```bash
cargo run -p ha-dienst -- --mock --datenbank /pfad/zur/sicherung.sqlite --adresse 127.0.0.1:8099
```

### Warum `sqlite3 .backup` und nicht `cp`

Die Datenbank läuft im WAL-Modus, und der Dienst hält sie offen. Beim
Nachmessen an einer frisch gestarteten Anlage: die Hauptdatei war 4 KB groß,
die 24 gefundenen Kanäle standen vollständig im WAL. Eine Dateikopie hätte
also eine **leere** Datenbank gesichert, die sich anstandslos öffnen lässt.

`.backup` benutzt die Sicherungs-Schnittstelle von SQLite und liefert einen in
sich stimmigen Stand, auch während geschrieben wird.

### Warum die Sicherung vor dem Start eine Sperre hat

`Restart=always` ohne Aufgabegrenze und "Sicherung vor jedem Start" ergeben
zusammen eine Falle: bei einem Startproblem entstünde alle fünf Sekunden eine
Sicherung. Die Platte liefe voll, und die Aufbewahrung von Monaten wäre von
einer einzigen Nacht aufgefressen — ausgerechnet dann, wenn die alten Stände
gebraucht werden.

Deshalb sichert der Startpfad nur, wenn die jüngste vorhandene Sicherung älter
als zehn Minuten ist. Vor einem Update ist das immer der Fall.

---

## Vergessene PIN zurücksetzen

Steht eine PIN vor der Konfiguration und weiß sie niemand mehr, hilft ein Start
mit `--pin-loeschen`:

```bash
hausautomation --pin-loeschen --datenbank /var/lib/hausautomation/hausautomation.sqlite
```

Das Programm löscht die Zeile in `zugang`, sagt was es getan hat und **beendet
sich** — es wird dabei kein Bus geöffnet, kein Rahmen gelegt und keine Ansicht
bedient. Läuft der Dienst gerade, wirkt es erst nach seinem Neustart: er hält
den Stand „geschützt" im Arbeitsspeicher.

Der Weg verlangt Zugriff auf das Gerät selbst. Aus dem Netz führt keiner
dorthin, und das ist der Punkt: sonst wäre die PIN keine.

Beim Start sagt der Dienst in seiner ersten Zeilengruppe, ob eine PIN gesetzt
ist — `journalctl -u hausautomation | grep Zugriffsschutz` beantwortet die
Frage ohne Panel.

---

## Erkennen, dass etwas nicht stimmt

Die Diagnoseansicht zeigt Zykluszeit, verspätete Takte, Buszustand und
fehlende Klemmen. Das ist gut — aber **passive Anzeige reicht nicht**, weil
niemand regelmäßig hinschaut.

Stufenweise, von einfach nach aufwendig:

1. **Neustartzähler und Laufzeit** im Panel sichtbar. Wer hinschaut, sieht
   sofort, ob der Dienst dauernd neu startet.
2. **systemd-Watchdog**: der Buszyklus gibt ein Lebenszeichen. Bleibt es aus,
   startet systemd den Dienst neu.
3. **Aktive Meldung im Haus**: ein Warnbanner im Panel, das nicht wegklickbar
   ist, solange die Störung anliegt. Optional eine Leuchte im Verteiler.

Stufe 3 gibt es für den Bus bereits: ein eigenes Band, das steht, solange die
Steuerung ihre Klemmen nicht erreicht, und das sagt, seit wann und woran es
liegt. Es ist kein wegklickbarer Hinweis, sondern ein Zustand der Seite.

Keine Cloud, keine Push-Dienste — das ist ein ausdrückliches Nicht-Ziel.
Meldungen bleiben im lokalen Netz.

---

## Das Journal befragen

Die Diagnoseansicht sagt, wie es der Anlage **jetzt** geht. Das Journal sagt,
wie es ihr **damals** ging — und das ist die Frage, die im Betrieb häufiger
gestellt wird: „warum war um kurz nach fünf das Licht aus?"

```
journalctl -u hausautomation -f              # mitlesen
journalctl -u hausautomation --since "-2d"   # die letzten zwei Tage
journalctl -u hausautomation -p warning      # nur Warnungen und Schlimmeres
```

Jede Zeile trägt eine Ebene und benannte Felder. Die vier Ebenen und wann
welche gilt, stehen in `docs/architektur.md`, Abschnitt „Logging".

### Wonach sich zu suchen lohnt

| Frage | Suche |
|---|---|
| Ist der Bus zwischendurch ausgefallen? | `grep "Bus gestört"` — die Rückkehr steht als „Bus wieder da" daneben |
| Hat die Sicherheitsschicht etwas abgewiesen? | `grep "Befehl abgelehnt"` — mit Grund und Datenpunkt |
| Ist ein Zeitplan gelaufen? | `grep Zeitplan` |
| Wurde der Bus neu gescannt? | `grep "Bus-Scan"` — die Erklärung für kurz abfallende Ausgänge |
| Steht die Konfiguration ohne PIN offen? | `grep Zugriffsschutz` |

### Die Stufe umstellen

Über `HA_LOG`, ersatzweise `RUST_LOG`; beide in der `RUST_LOG`-Schreibweise.
Die Vorgabe ist `info,ethercrab=warn`.

```
systemctl edit hausautomation
```

```ini
[Service]
Environment=HA_LOG=info,ethercrab=trace
```

Das Ziel heißt `hausautomation` für den Dienst selbst und `ha_api` für die
Bedien-Welt: `HA_LOG=warn,ha_api=debug` schweigt also überall außer dort.

Zwei Dinge sind bewusst so gebaut:

- **`ethercrab` steht per Vorgabe auf `warn`.** Der EtherCAT-Treiber meldet auf
  `debug` und `trace` je Rahmen — bei 5 ms Takt sind das zweihunderttausend
  Zeilen je Stunde. Bei der Fehlersuche am Bus ist das Gold wert, im
  Dauerbetrieb füllt es die Platte.
- **Ein Tippfehler lässt den Dienst nicht verstummen.** Steht in der Variablen
  etwas, das sich nicht lesen lässt, gilt die Vorgabe — nicht Stille. Eine
  Anlage, die nichts mehr meldet, weil in einer Unit-Datei „ifno" steht, wäre
  genau die Lage, in der jemand stundenlang nach einem Fehler sucht, der nur
  nicht protokolliert wird.

Unter systemd setzt der Dienst **keinen eigenen Zeitstempel**: journald stempelt
selbst, und zwei Uhrzeiten am Zeilenanfang sind keine Zusatzinformation. Am
Schreibtisch, ohne journald, steht der Stempel da.

---

## Abhängigkeiten aktualisieren

Zwei Fehler sind möglich, und beide passieren häufig:

- **Nie aktualisieren**, bis irgendwann nichts mehr baut und der Sprung riesig
  ist.
- **Ungeprüft aktualisieren**, mitten im Betrieb.

Regel dagegen: **fester Rhythmus, feste Reihenfolge.** Etwa vierteljährlich:

```bash
nix flake update
cargo build
cargo test
cargo run -p ha-dienst -- --mock     # laengere Zeit laufen lassen
```

Erst wenn das durch ist, kommt der Stand aufs Haus. `flake.lock` wird
mitcommittet, damit der geprüft Stand festgehalten ist.

Besonderes Augenmerk auf `ethercrab`: Die Bibliothek hat schon einmal ihre API
umbenannt (`Client`/`Slave` zu `MainDevice`/`SubDevice`). Ein Versionssprung
dort ist nie nur ein Zahlenwechsel.

---

## Zwei Umgebungen trennen

Entwicklungsstand und Betriebsstand dürfen nicht dasselbe sein.

- **Betrieb**: gebautes Paket, aus der Flake, per `nixos-rebuild switch`.
- **Entwicklung**: Arbeitsbaum, `cargo run`, möglichst im Mock-Modus.

Solange beides auf demselben Mini-PC liegt, gilt mindestens: Der Dienst läuft
nie gleichzeitig mit einem Entwicklungslauf — **zwei Master am selben Bus gehen
nicht**. Der Entwicklungslauf nutzt `--mock`, oder der Dienst wird vorher
gestoppt.

**Dagegen steht ein Riegel, keine bloße Warnung.** Das Programm belegt seine
Adresse als Allererstes — vor der Datenbank, vor der Quelle, vor dem Scan. Ein
zweiter Prozess auf demselben Port scheitert daran und endet, **bevor** er den
Strang durch INIT nach OP fährt und dabei im ganzen Haus die Ausgänge umlegt.

Die Reihenfolge ist dabei der ganze Punkt. Belegte erst der Webserver die
Adresse — die naheliegende Stelle, denn dort gehört der Port hin —, käme der
Riegel zu spät: der Portkonflikt fiele auf, wenn der Schaden schon angerichtet
ist. Und eine Warnung in der Anleitung liest niemand im falschen Moment.

Der Riegel greift nur bei gleicher Adresse. Wer dem Entwicklungslauf mit
`--adresse` einen anderen Port gibt und `--mock` vergisst, umgeht ihn.

Später wäre ein zweiter Mini-PC als Bastelgerät die saubere Lösung.

---

## Was der Mensch wissen muss

Ein selbstgebautes System ist kein Gerät, das man kauft und vergisst. Es
braucht dauerhaft ein wenig Aufmerksamkeit von genau einer Person.

Deshalb muss dokumentiert bleiben — und zwar so, dass man sich **nach einem
Jahr ohne Kontakt** wieder hineinfindet:

- **Im Repo**: `docs/regeln.md` und `docs/` — Architektur, Regeln, Begründungen.
- **Außerhalb des Repos**: die Anlagendokumentation. Welcher Kanal hängt an
  welcher Lampe, wo läuft welches Kabel, Klemmenreihen im Verteiler, Fotos.
  Das gehört nicht in Git, sondern dorthin, wo man es im Keller am Telefon
  nachschlagen kann.

---

## Bekannte Lücken

Siehe `docs/phasen.md`, Abschnitt "Bekannte Lücken".

Geschlossen: **Rahmenverlust** führte zum Abbruch der Schleife und damit zum
Abfallen aller Relais. Der Bus wird jetzt toleriert, überwacht und
selbsttätig zurückgeholt.

Offen aus diesem Dokument:

- **Sicherung auf ein zweites Gerät.** Die tägliche Sicherung liegt auf
  derselben Platte wie die Datenbank. Gegen einen Plattenschaden hilft sie
  nicht.
- **systemd-Watchdog** für den Fall, dass der Zyklus hängt statt
  zurückzukehren.
- **Eingebaute Netzwerkkarte statt USB-Adapter** für den Dauerbetrieb.
- **Neustartzähler und Laufzeit im Panel** (Stufe 1 der Störungserkennung).
