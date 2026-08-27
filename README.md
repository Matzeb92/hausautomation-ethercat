# Hausautomatisierung auf EtherCAT-Klemmen

Eine selbst gebaute Hausautomatisierung: Industrie-Klemmen von Beckhoff
schalten Licht und fahren Rollladen, ein Rust-Dienst hält den Bus im
Millisekundentakt, bedient wird alles im Browser auf einem Touch-Panel an der
Wand. Die ganze Anlage wird **in der Oberfläche eingerichtet** — Bus scannen,
Kanäle benennen, Räume und Geräte anlegen —, ohne eine Zeile Code und ohne
Handarbeit an Konfigurationsdateien. Es gibt keine Cloud, keinen Fernzugriff
und keine Fremdkonten: das System läuft im eigenen Netz, oder es läuft nicht.

**Ohne Hardware ausprobierbar.** Ein Mock-Modus bringt einen simulierten Bus
mit; die vollständige Oberfläche läuft damit auf jedem Rechner. Siehe
„[In fünf Minuten zum Laufen](#in-fünf-minuten-zum-laufen)".

---

## ⚠️ Bevor Sie etwas anschließen

- **230 V gehört in die Hand einer Elektrofachkraft.** Das Verdrahten von
  Verteilern, Leuchten und Antrieben ist eine Arbeit, für die es eine
  Ausbildung gibt. Diese Software ersetzt sie nicht und macht sie nicht
  einfacher.
- **Das System ist kein Ersatz für sicherheitsgerichtete Technik.** Keine
  Brandmeldung, keine Einbruchmeldung, kein Not-Aus, keine Funktion nach
  IEC 61508 oder EN ISO 13849. Es ist nicht dafür gebaut, nicht dafür geprüft
  und nicht dafür zugelassen.
- **Kein Fernzugriff vorgesehen.** Kein TLS, keine Anmeldung gegenüber dem
  Internet. Die PIN schützt die Konfiguration gegen Fehlgriffe im Haushalt,
  nicht gegen Angreifer. Wer das Gerät aus dem Internet erreichbar macht,
  handelt gegen die Bauart dieses Systems.

Ausführlich, mit dem, was die Software zusagt und was sie ausdrücklich nicht
ersetzt: **[SICHERHEIT.md](SICHERHEIT.md)**. Bitte vor dem ersten Einsatz an
echter Hardware lesen.

---

## So sieht es aus

Die Bedienseite — Szenen, Zentralschalter, Gruppen, dann die Räume, unten die
Zeitpläne. Alle Bilder stammen aus dem Mock-Modus mit der mitgelieferten
Beispielanlage; die Temperaturen stehen auf 0 °C, weil der simulierte Bus
seine analogen Eingänge auf null hält.

![Die Bedienseite](docs/bilder/bedienung.png)

Dieselbe Seite im hellen Thema — umgeschaltet wird oben rechts, die Wahl bleibt
erhalten.

![Die Bedienseite im hellen Thema](docs/bilder/bedienung-hell.png)

Das Einmessen: jeder gefundene Kanal lässt sich hier einzeln schalten — auch
bevor er einen Namen hat. Erst sehen, welche Lampe angeht, dann benennen.

![Klemmen und Kanäle](docs/bilder/einmessen.png)

Geräte anlegen: ein Name, eine Art, ein Raum, und die Datenpunkte, auf denen
das Gerät sitzt. Ein Antrieb bekommt hier auch seine Fahrdauer und seine
Abschaltgrenze.

![Lichter, Schalter, Geräte](docs/bilder/geraete.png)

Die Diagnoseansicht zeigt den Bus so, wie er wirklich ist: Takte, verspätete
Takte, längste Taktlücke, jedes Gerät an seiner Position, jeder Kanal mit
seinem Wert.

![Diagnose](docs/bilder/diagnose.png)

---

## Was man an Hardware braucht

**Für den Mock-Modus: nichts.** Ein Rechner mit Rust genügt, siehe unten.

Für eine echte Anlage:

| Teil | Was es sein muss |
|---|---|
| Rechner | Ein Mini-PC, der durchläuft. x86-64 oder aarch64, Linux. Lüfterlos ist angenehm, Pflicht ist es nicht. |
| Netzwerkport | **Ein zweiter, exklusiver Port für EtherCAT.** Kein Switch, kein Router in der Strecke — direkt vom Rechner auf den ersten Koppler. Der eingebaute Port bleibt fürs Heimnetz. |
| Koppler | Ein EK1100 je Verteiler. Er beginnt einen Klemmenstrang und speist ihn. |
| Klemmen | Digitale Ausgänge (EL2008) für Licht und Antriebe, digitale Eingänge (EL1809, EL1008) für Wandtaster, analoge Ausgänge (EL4004) fürs Dimmen, analoge Eingänge (EL3204) für Temperaturen. |
| Abzweige | EK1122, wenn es mehr als einen Verteiler gibt. |
| Endkappe | EL9011. Zwingend, sonst ist der E-Bus offen. |
| Panel | Irgendein Tablet oder Touch-Display mit einem Browser. Die Oberfläche ist eine gewöhnliche Webseite. |

Für Rollladen kommt zwischen Klemme und Motor ein **mechanisch verriegeltes
Koppelrelaispaar**. Warum das kein Sparpotenzial ist, steht in
[`docs/hardware.md`](docs/hardware.md) unter „Warum Rollladen über EL2008 statt
EL2722": die Richtungsverriegelung liegt damit doppelt vor, in der Software und
in der Hardware, und eine von beiden darf ausfallen.

Welche Klemmentypen das System heute kennt, steht in
[`crates/ha-klemmen/src/beckhoff/`](crates/ha-klemmen/src/beckhoff/) — eine
Datei je Typ. Ein fehlender Typ ist kein Hindernis, sondern eine kleine
Ergänzung: siehe [CONTRIBUTING.md](CONTRIBUTING.md).

---

## In fünf Minuten zum Laufen

Ohne Klemmen, ohne Schaltschrank, ohne besondere Rechte.

### 1. Holen und bauen

Mit Nix — das ist der Weg, den das Projekt selbst geht:

```sh
git clone <adresse-dieses-repos> hausautomation
cd hausautomation
nix develop          # Rust-Toolchain und die Systembibliotheken
cargo build
```

Ohne Nix genügt eine gewöhnliche Rust-Installation ab 1.75 (`rustup`) sowie
`pkg-config`, `libpcap` und `libudev` aus der Paketverwaltung der Distribution.
Es gibt **keinen zweiten Bauvorgang**: die Weboberfläche ist reines HTML, CSS
und ES-Module und wird beim Übersetzen ins Binary eingebettet. Kein node, kein
Bundler, kein Paketverwalter.

### 2. Starten

```sh
cargo run -p ha-dienst -- --mock
```

Dann im Browser auf **<http://localhost:8080>**. Der simulierte Bus bringt vier
Klemmen mit: 16 digitale Eingänge, 8 digitale Ausgänge, 4 analoge Ausgänge und
4 analoge Eingänge.

### 3. Die Beispielanlage einspielen

Frisch gestartet ist die Anlage leer — es gibt Kanäle, aber noch keine Räume
und Geräte. Damit man sofort sieht, worum es geht, liegt eine fertige
Beispielanlage bei: vier Räume, zehn Geräte, zwei Gruppen, zwei Szenen, zwei
Zeitpläne und drei Wandtaster.

```sh
curl -X PUT localhost:8080/api/konfiguration \
     -H 'content-type: application/json' \
     --data-binary @beispiel/beispielanlage.json
```

Die Seite neu laden — und die Oberfläche steht so da wie auf den Bildern oben.
Antippen schaltet, ein zweites Antippen schaltet zurück, der Rollladen fährt
in Echtzeit.

Zwei Dinge, die dabei auffallen und beide richtig sind:

- **Die Rollladen melden ihre Position als unbekannt.** Ein Antrieb ohne
  Rückmeldung weiß nach dem Start nicht, wo er steht. Einmal ganz auf oder ganz
  zu fahren stellt die Position wieder her — der Motor stoppt sich an seinem
  eigenen Endschalter. Das ist Sicherheitsregel 4 und kein Fehler.
- **Die Temperaturen stehen auf 0 °C.** Der Mock hält seine analogen Eingänge
  auf null; er simuliert keinen Fühler.

Zum Aufräumen genügt es, die Datei `hausautomation.sqlite` im
Arbeitsverzeichnis zu löschen.

### 4. Weiterspielen

```sh
cargo test                                  # die ganze Testsuite
cargo run -p ha-dienst -- --mock --adresse 127.0.0.1:8099 --datenbank /tmp/probe.sqlite
```

Im Entwicklungsstand liegt unter **<http://localhost:8080/pruefung.html>** eine
Seite, die die Zustandsableitung der Oberfläche im Browser durchrechnet. Im
Betriebsstand fehlt sie; der Paketbau prüft das nach.

---

## Auf eigener Anlage in Betrieb nehmen

Der Weg von der fertig verdrahteten Hardware zur bedienbaren Anlage. Er läuft
vollständig in der Oberfläche ab.

### Vorher: der Netzwerkport

EtherCAT braucht rohe Ethernet-Rahmen, und die braucht erweiterte Rechte:

```sh
sudo setcap cap_net_raw,cap_net_admin=eip target/debug/hausautomation
sudo ip link set dev <karte> up
```

**Fehlende Rechte äußern sich irreführend als „kein Interface gefunden".** Das
ist die häufigste Fehlerursache überhaupt. Die zweithäufigste ist eine Karte,
die niemand eingeschaltet hat — beide sind in
[`docs/hardware.md`](docs/hardware.md) beschrieben, samt der Frage, was
`state DOWN` in welchem Fall bedeutet.

Dann starten:

```sh
cargo run -p ha-dienst -- --schnittstelle <karte>
```

### 1. Scannen

Der Dienst scannt den Strang beim Start selbst. In der Konfigurationsansicht
unter **Klemmen und Kanäle** steht danach jedes gefundene Gerät an seiner
Position, mit Typ und Anzahl der Kanäle. Was dort fehlt, hängt nicht am Bus
oder hat keinen Treiber; passive Klemmen (Endkappe, Einspeisung ohne Diagnose)
erscheinen prinzipbedingt nicht und zählen bei der Position auch nicht mit.

### 2. Einmessen und benennen

Jeder Kanal trägt zunächst seine Adresse als Namen (`ethercat.p2.k1`). In
derselben Ansicht lässt sich **jeder Ausgang einzeln schalten, bevor er einen
Namen hat**. Genau dafür ist sie da: erst sehen, welche Lampe im Haus angeht,
dann den Kanal benennen — `licht.kueche.decke`, dazu eine Beschriftung im
Klartext.

Der Ausgang startet unter dem neuen Namen aus. Das ist Absicht.

### 3. Räume und Geräte

Unter **Räume** die Räume anlegen, unter **Lichter, Schalter, Geräte** die
Geräte: Name, Art, Raum, und die Datenpunkte, auf denen das Gerät sitzt. Ein
Licht braucht einen Ausgang, ein Rollladen zwei — auf und ab.

**Ein Rollladen entsteht genau hier.** Vorher waren es zwei gewöhnliche
Ausgänge, die sich einzeln schalten ließen; ab jetzt kennt die
Sicherheitsschicht sie als Fahrpaar und lässt sie nie gleichzeitig zu.

### 4. Die Antriebe einmessen

Zwei Zahlen je Antrieb, und sie tun Verschiedenes:

- **Abschaltgrenze** — nach welcher Zeit die Fahrt in jedem Fall endet. Eine
  Sicherheitsgrenze, kein Betriebswert; sie darf großzügig über der Fahrdauer
  liegen.
- **Fahrdauer** — wie lange der Behang von ganz oben nach ganz unten braucht.
  Daraus, und nur daraus, schätzt das System die Position.

Wie man beides ermittelt, ohne zu raten, steht in
[`docs/betrieb.md`](docs/betrieb.md) unter „Die Abschaltgrenze eines Antriebs
einstellen" und „Die Fahrdauer eines Antriebs eintragen".

Dort steht auch die Frage, die nur der Nutzer beantworten kann: **ist der
Behang von Hand verstellbar?** Die Vorgabe ist „ja", und dann gilt die Position
nach einem Neustart als unbekannt. Wer eine Handkurbel ausschließt, trägt das
bewusst ein — und bekommt die gespeicherte Position zurück.

### 5. Wandtaster

Unter **Verknüpfungen** wird ein Eingang auf einen Ausgang gelegt: der
Lichtschalter an der Wand schaltet das Licht, ohne dass jemand das Panel
anfasst. Das ist Handbedienung, keine Automatik — ausgewertet wird sie im
Buszyklus und nicht in der Bedien-Welt, damit sie auch dann noch funktioniert,
wenn der Webteil hängt.

Auf einem Antrieb wird stattdessen Eingang auf **Gerät mit Richtung** gelegt.
Antippen fährt bis zur Endlage, Gedrückthalten fährt, solange gehalten wird,
und während der Fahrt hält jede der beiden Tasten an.

### 6. Standort, Zeitpläne, Szenen

Der Standort steht in der Konfiguration unter **Zeitpläne** und ist ein
einziges Feld: was aus einer Kartenanwendung kommt, wird eingefügt — mit Punkt
oder Komma, mit Gradzeichen, in Grad und Minuten. Darunter steht die Probe:
Sonnenauf- und -untergang für heute, dazu die Ortszeit der Anlage. Zwei
vertauschte Zahlen ergeben dort zwei falsche Uhrzeiten, und die sieht man
sofort.

### 7. Sichern

Unter **Sicherung** lässt sich die gesamte Konfiguration als eine JSON-Datei
herunterladen und wieder einspielen. Die eingepflegte Arbeit ist der einzige
Teil des Systems, der sich nicht neu bauen lässt.

### 8. Als Dienst einrichten

Für den Dauerbetrieb gehört der Dienst unter systemd, mit eigenem Benutzer,
Capabilities statt root, fester Datenbank und täglicher Sicherung. Das Repo
bringt ein NixOS-Modul dafür mit (`nix/modul.nix`), das sich auch ohne Flake
einbinden lässt. Der ganze Weg — beide Einbindungsarten, der feste
Schnittstellenname über die MAC-Adresse, Ausrollen, Zurückrollen,
Wiederherstellen aus einer Sicherung — steht in
**[`docs/betrieb.md`](docs/betrieb.md)**.

Wer kein NixOS fährt, findet dort trotzdem die Unit mit allen Begründungen; sie
lässt sich von Hand nachbauen.

---

## Aufbau

```
crates/
  ha-kern            Datenpunkte, Zustandsabbild, Befehlsqueue, Trait Quelle
  ha-klemmen         Beschreibung je Klemmentyp (Kanaele, Bytes, Bits)
  ha-quellen         Adapter: EtherCAT, Mock
  ha-sicherheit      Verriegelung, Umschaltpause, Abschaltgrenze, Grenzwerte
  ha-laufzeit        getakteter Buszyklus (Echtzeit-Welt)
  ha-geraete         Fachlogik: Licht, Rollladen, Sensor, Gruppe, Szene, Zeitplan
  ha-konfiguration   SQLite-Persistenz und Migrationen
  ha-api             REST und WebSocket
  ha-dienst          Binaerprogramm, verdrahtet die Schichten
web/oberflaeche/     Weboberflaeche, wird ins Binary eingebettet
beispiel/            Beispielanlage zum Einspielen in den Mock
nix/                 Paket, NixOS-Modul und Sicherungsskript fuer den Betrieb
docs/                Architektur, Hardware, Oberflaeche, Betrieb, Phasenplan
```

Zwei Sätze, die alles andere erklären:

**Der Kern kennt keine Hardware.** Die Fachlogik arbeitet mit Datenpunkten, nie
mit Klemmen, Bytes oder Bits. Ein neuer Klemmentyp ist deshalb eine neue Datei
in `ha-klemmen` und sonst nichts.

**Sicherheit gehört nach unten.** Verriegelung, Umschaltpause, Abschaltgrenze
und Grenzwerte werden beim Schreiben ins Prozessabbild erzwungen — nicht in der
Oberfläche und nicht in der Automatik. Es gibt keinen Bedienpfad daran vorbei:
Panel, API, Szene, Zeitplan und Wandtaster gehen alle durch dieselbe Queue.

Welches Crate von welchem abhängen darf und warum, steht in
[`docs/architektur.md`](docs/architektur.md) unter „Abhängigkeitsregeln". Diese
Richtung ist keine Stilfrage: an ihr hängen die Sicherheitszusagen des Systems.

---

## Startbefehle

```sh
cargo build                              # alles bauen
cargo test                               # alle Tests
cargo clippy --all-targets               # Lint

cargo run -p ha-dienst -- --mock                       # simulierter Bus
cargo run -p ha-dienst -- --schnittstelle ethercat0    # echte Hardware
```

Weitere Startschalter: `--datenbank <pfad>` (Vorgabe `hausautomation.sqlite`)
und `--adresse <ip:port>` (Vorgabe `0.0.0.0:8080`).

Wie viel gemeldet wird, steuert `HA_LOG` (ersatzweise `RUST_LOG`), Vorgabe
`info,ethercrab=warn`. Für die Fehlersuche am Bus:
`HA_LOG=debug,ethercrab=trace cargo run -p ha-dienst -- --mock`.

**Zwei EtherCAT-Master an einem Strang gehen nicht.** Läuft der Dienst schon,
gehört vor einen Lauf an echter Hardware ein
`sudo systemctl stop hausautomation`. Dagegen steht auch ein Riegel: der Dienst
belegt seine Adresse als Allererstes, vor der Datenbank und vor dem Bus-Scan —
ein zweiter Prozess auf demselben Port scheitert daran, bevor er den Strang
anfassen kann.

---

## Die Schnittstelle

Alles, was die Oberfläche tut, geht über REST; der Live-Zustand kommt über
einen WebSocket. Damit ist alles auch von der Kommandozeile aus erreichbar.

```sh
curl localhost:8080/api/bus            # Busse und Betriebszahlen des Zyklus
curl localhost:8080/api/klemmen        # gefundene Klemmen mit ihren Kanaelen
curl localhost:8080/api/datenpunkte    # alle Datenpunkte mit Wert
curl localhost:8080/api/geraete        # Geraete mit Raum, Art und Zustand
curl localhost:8080/api/gesundheit     # Takte, verspaetete Takte, Taktluecke
curl localhost:8080/api/konfiguration  # die ganze Konfiguration als Sicherung

# Einen Kanal benennen
curl -X PUT localhost:8080/api/kanaele/mock.p2.k1/zuordnung \
     -H 'content-type: application/json' \
     -d '{"datenpunkt":"licht.kueche","bezeichnung":"Deckenlicht Küche"}'

# Ein Geraet schalten
curl -X POST localhost:8080/api/geraete/1/schalten \
     -H 'content-type: application/json' -d '{"an":true}'

# Live-Zustand ohne Polling
#   ws://localhost:8080/ws  — beim Verbinden ein Vollbild, danach Aenderungen
```

`POST /api/bus/scan` scannt neu. **Währenddessen wird der Bus nicht bedient,
die Klemmen-Watchdogs schlagen zu und die Ausgänge fallen ab** — das liegt in
der Natur eines erneuten Scans.

---

## Weiterlesen

| Datei | Worum es geht |
|---|---|
| [`docs/regeln.md`](docs/regeln.md) | **Das verbindlichste Dokument.** Ziele und Nicht-Ziele, die fünf unverhandelbaren Sicherheitsregeln, die Konventionen für Sprache und Code, und was niemals passieren darf. Steht über allen anderen. |
| [`docs/architektur.md`](docs/architektur.md) | Beginnt mit dem ganzen Weg eines Tastendrucks („Vom Finger bis zum Relais") und den Begriffen, mit denen alles Weitere arbeitet. Dann die Schichten und warum sie so geschnitten sind; die zwei Laufzeit-Welten; Verknüpfungen, Gruppen, Szenen, Zeitpläne, Fahrpaare; Datenmodell; was bei einem Busausfall passiert. Der längste und wichtigste Text. |
| [`docs/hardware.md`](docs/hardware.md) | Topologie, Netzwerkport, Rechte, Watchdog, Prozessabbild, welche Klemmen wofür — und die zwei Fehlerursachen, die Stunden kosten. |
| [`docs/betrieb.md`](docs/betrieb.md) | Der Dienst unter systemd, fester Kartenname, Ausrollen und Zurückrollen, Antriebe einmessen, Sicherung und Wiederherstellung, das Journal befragen. |
| [`docs/oberflaeche.md`](docs/oberflaeche.md) | Die drei Bereiche Bedienung, Konfiguration, Diagnose — was jeder zeigt und warum. |
| [`docs/gestaltung.md`](docs/gestaltung.md) | Farben, die fünf Zustände einer Kachel, Maße, Trefferflächen, Bedienregeln am Touch-Panel. Verbindlich für Änderungen an der Oberfläche. |
| [`docs/phasen.md`](docs/phasen.md) | Der Plan, in welcher Reihenfolge das System entstanden ist — historisch, keine Beschreibung des heutigen Standes. Am Ende die bekannten Lücken: was das System noch nicht einhält. |

## Stand

Die Phasen 1 bis 5 stehen: Bus-Scan und Einmessen, Licht, Verknüpfungen,
Rollladen mit Verriegelung und Positionsschätzung, Räume, Gruppen,
Zentralschalter, Szenen, Zugriffsschutz, Zeitpläne mit Astro, analoge Ein- und
Ausgänge samt Dimmen und Temperaturen. Der Dauerbetrieb ist eingerichtet.

Ausdrücklich noch nicht gebaut: **Wetter- und Windautomatik** (sie braucht eine
Datenquelle, die es noch nicht gibt), DALI, Historie und Diagramme, weitere
Quellen-Adapter wie Photovoltaik über Modbus TCP. Der Plan dazu steht in
[`docs/phasen.md`](docs/phasen.md).

## Mitmachen

Der wahrscheinlichste Beitrag von außen ist ein **Treiber für einen
Klemmentyp**, den das System noch nicht kennt. Das ist eine neue Datei und ein
Eintrag in einer Tabelle — kein Eingriff am Kern. Der Weg steht Schritt für
Schritt in [CONTRIBUTING.md](CONTRIBUTING.md).

## Lizenz

MIT — siehe [LICENSE](LICENSE). Ohne jede Gewährleistung; was das bei einem
System bedeutet, das Motoren schaltet, steht in [SICHERHEIT.md](SICHERHEIT.md).
