# Hausautomatisierung

Selbst entwickeltes Hausautomatisierungs-System auf Basis von EtherCAT-Klemmen,
bedient als Webanwendung ueber ein Touch-Panel. Rust im Hintergrund, SQLite fuer
die Konfiguration, Betrieb als systemd-Dienst auf NixOS. Nur lokales Netz.

Die Regeln des Projekts stehen in `CLAUDE.md`, die Hintergruende in `docs/`.

## Stand

Phase 1. Buszyklus, EtherCAT-Adapter, Mock, Konfiguration in SQLite, REST und
WebSocket sowie die Weboberflaeche stehen. Bedient wird im Browser unter
`http://<adresse>:8080` — Bedienseite und Konfiguration. Rollladen, Dimmen und
die Diagnoseansicht kommen mit ihren Phasen. Siehe `docs/phasen.md`.

## Weboberflaeche

Die Oberflaeche liegt als Quelltext unter `web/oberflaeche/` und wird beim
Uebersetzen ins Binary eingebettet. **Kein Bauvorgang, kein node, kein
Paketverwalter** — reines HTML, CSS und ES-Module. `cargo build` bleibt der
einzige Bauvorgang im Projekt; nach einer Aenderung an der Oberflaeche uebersetzt
Cargo `ha-api` von selbst neu.

Die verbindlichen Gestaltungsvorgaben stehen in `docs/gestaltung.md`, die
Entwurfsbilder unter `web/entwurf/` (nicht ausgeliefert).

## Entwicklungsumgebung

```sh
nix develop
```

Liefert Rust-Toolchain (rustc, cargo, clippy, rustfmt, rust-analyzer) sowie
libpcap und libudev, die der EtherCAT-Master braucht.

## Startbefehle

```sh
cargo build                              # alles bauen
cargo test                               # alle Tests
cargo clippy --all-targets               # Lint
cargo fmt                                # formatieren

cargo run -p ha-dienst -- --mock         # im Mock-Modus starten
cargo run -p ha-dienst -- --schnittstelle eth0   # auf echter Hardware
```

Weitere Startschalter: `--datenbank <pfad>` (Vorgabe `hausautomation.sqlite`)
und `--adresse <ip:port>` (Vorgabe `0.0.0.0:8080`).

Ohne `--mock` erwartet der Dienst eine EtherCAT-Strecke. Der Zugriff auf rohe
Ethernet-Rahmen braucht erweiterte Rechte:

```sh
sudo setcap cap_net_raw,cap_net_admin=eip target/debug/hausautomation
```

## Schnittstelle

Solange das Frontend fehlt, wird ueber die API bedient. Ein frisch gescannter
Schaltschrank ist sofort einmessbar: unbenannte Kanaele heissen wie ihre
Adresse.

```sh
curl localhost:8080/api/bus            # Busse und Betriebszahlen des Zyklus
curl localhost:8080/api/bus/abgleich   # Konfiguration gegen gefundenen Bus
curl localhost:8080/api/klemmen        # gefundene Klemmen mit ihren Kanaelen
curl localhost:8080/api/datenpunkte    # alle Datenpunkte mit Wert

# Einmessen: einen noch unbenannten Ausgang schalten
curl -X POST localhost:8080/api/datenpunkte/mock.p2.k1/schalten \
     -H 'content-type: application/json' -d '{"wert":true}'

# Benennen — der Ausgang startet unter dem neuen Namen aus
curl -X PUT localhost:8080/api/kanaele/mock.p2.k1/zuordnung \
     -H 'content-type: application/json' \
     -d '{"datenpunkt":"licht.kueche","bezeichnung":"Deckenlicht Kueche"}'

# Raeume, Geraete, Sicherung
curl -X POST localhost:8080/api/raeume -H 'content-type: application/json' \
     -d '{"name":"Kueche"}'
curl -X POST localhost:8080/api/geraete -H 'content-type: application/json' \
     -d '{"name":"Deckenlicht","art":"licht","raum":1,
          "datenpunkte":{"schalten":"licht.kueche"}}'
curl localhost:8080/api/konfiguration > sicherung.json
curl -X PUT localhost:8080/api/konfiguration -H 'content-type: application/json' \
     --data-binary @sicherung.json

# Live-Zustand ohne Polling
#   ws://localhost:8080/ws  — beim Verbinden ein Vollbild, danach Aenderungen
```

`POST /api/bus/scan` scannt neu. **Waehrenddessen wird der Bus nicht bedient,
die Klemmen-Watchdogs schlagen zu und die Ausgaenge fallen ab** — das liegt in
der Natur eines erneuten Scans, siehe `docs/architektur.md`.

## Aufbau

```
crates/
  ha-kern            Datenpunkte, Zustandsabbild, Befehlsqueue, Trait Quelle
  ha-klemmen         Beschreibung je Klemmentyp (Kanaele, Bytes, Bits)
  ha-quellen         Adapter: EtherCAT, Mock
  ha-sicherheit      Verriegelung, Umschaltpause, Laufzeit, Grenzwerte
  ha-laufzeit        getakteter Buszyklus (Echtzeit-Welt)
  ha-geraete         Fachlogik: Lampe, Rollladen, Markise, Tor, Sensor
  ha-konfiguration   SQLite-Persistenz und Migrationen
  ha-api             REST und WebSocket
  ha-dienst          Binaerprogramm, verdrahtet die Schichten
web/                 Frontend (folgt) — eigener Build, Ausgabe nach web/dist
docs/                Architektur, Hardware, Oberflaeche, Phasenplan
```

Welches Crate von welchem abhaengen darf und warum, steht in
`docs/architektur.md` unter "Abhaengigkeitsregeln". Diese Richtung ist keine
Stilfrage: an ihr haengen die Sicherheitszusagen des Systems.

## Frontend

Das Frontend bekommt sein eigenes Verzeichnis `web/` neben `crates/` — eigener
Build, eigene Toolchain, eigener Lebenszyklus. `ha-api` liefert das gebaute
Ergebnis aus `web/dist` als statische Dateien aus; der Pfad steht zur Laufzeit
in der Konfiguration, damit `nix build` das Frontend spaeter als eigenen
Ausgabepfad einhaengen kann.
