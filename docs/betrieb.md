# Betrieb

Wie das System im Haus laeuft, aktualisiert und gesichert wird.

**Nichts davon ist gebaut.** Dieses Dokument haelt die Entscheidungen fest,
solange die Ueberlegungen frisch sind. Umgesetzt wird es als eigener Auftrag —
**vor** der ersten echten Inbetriebnahme, nicht danach. In Phase 1 laeuft das
Programm von Hand aus dem Terminal, und das ist voellig in Ordnung.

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

### Entwurf der Unit

```ini
[Unit]
Description=Hausautomatisierung
After=network.target

[Service]
Type=simple
User=hausautomation
Group=hausautomation
ExecStart=/run/current-system/sw/bin/hausautomation --schnittstelle ethercat0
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
RestartSec=2s

# Absicherung
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true
StateDirectory=hausautomation

[Install]
WantedBy=multi-user.target
```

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

### Was noch zu entscheiden ist

- Soll der Dienst bei wiederholtem Absturz aufgeben (`StartLimitBurst`) oder
  endlos neu starten? Aufgeben heisst: Haus bleibt dunkel, bis jemand
  hinschaut. Endlos heisst: moeglicher Dauerzyklus aus Start und Absturz.
  Beides hat unangenehme Seiten — bewusst entscheiden.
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

Auf NixOS nicht von Hand ablegen, sondern im Modul:

```nix
systemd.network.links."10-ethercat" = {
  matchConfig.MACAddress = "xx:xx:xx:xx:xx:xx";
  linkConfig.Name = "ethercat0";
};
```

Begruendungen:

- **Praefix kleiner als 99.** Die Voreinstellung `99-default.link` benennt
  sonst zuerst um; die eigene Regel muss vorher greifen.
- **Eigener Name statt `ethX`.** Namen, die der Kernel selbst vergeben koennte,
  fuehren zu Kollisionen. `ethercat0` sagt ausserdem, wofuer die Karte da ist.
- **Der Bezug ist die Karte, nicht der Steckplatz.** Beim Tausch des Adapters
  wird eine Zeile geaendert — die MAC-Adresse — und sonst nichts.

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

Das Programm wird ein **Paket in der eigenen Flake**, dazu ein
**NixOS-Modul** im selben Repo, das die Unit oben bereitstellt.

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

## Sicherung der Konfiguration

Die SQLite-Datei enthaelt die gesamte Einpflegearbeit: jeden benannten Kanal,
jede Raumzuordnung, jede Laufzeit. Sie ist der einzige Teil des Systems, der
sich nicht neu bauen laesst.

- **Taeglich automatisch** exportieren, versioniert (Datum im Dateinamen).
- **Auf ein zweites Geraet**, nicht nur auf dieselbe Platte. Ein Plattenfehler
  darf nicht beides treffen.
- **Vor jedem Update** zusaetzlich sichern.
- **Wiederherstellung proben.** Eine Sicherung, die nie zurueckgespielt wurde,
  ist keine Sicherung, sondern eine Vermutung.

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

---

## Wann das gebaut wird

Als eigener Auftrag, **bevor** das System zum ersten Mal wirklich das Haus
steuert. Nicht frueher (Phase 1 soll klein bleiben), nicht spaeter (dann laeuft
es bereits ungesichert).
