# Hausautomatisierung

Selbst entwickeltes Hausautomatisierungs-System auf Basis von EtherCAT-Klemmen,
bedient als Webanwendung ueber ein Touch-Panel. Rust im Hintergrund, SQLite fuer
die Konfiguration, Betrieb als systemd-Dienst auf NixOS. Nur lokales Netz.

Die Regeln des Projekts stehen in `CLAUDE.md`, die Hintergruende in `docs/`.

## Stand

Phase 1, Projektgeruest. Die Schichten stehen und uebersetzen, Fachlogik,
Hardware-Anbindung und Oberflaeche sind noch nicht gebaut. Siehe
`docs/phasen.md`.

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

Ohne `--mock` erwartet der Dienst eine EtherCAT-Strecke. Der Zugriff auf rohe
Ethernet-Rahmen braucht erweiterte Rechte:

```sh
sudo setcap cap_net_raw,cap_net_admin=eip target/debug/hausautomation
```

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
