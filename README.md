# Hausautomatisierung

Selbst entwickeltes Hausautomatisierungs-System auf Basis von EtherCAT-Klemmen,
bedient als Webanwendung ueber ein Touch-Panel. Rust im Hintergrund, SQLite fuer
die Konfiguration, Betrieb als systemd-Dienst auf NixOS. Nur lokales Netz.

Die Regeln des Projekts stehen in `CLAUDE.md`, die Hintergruende in `docs/`.

## Stand

Phase 1. Buszyklus, EtherCAT-Adapter, Mock, Konfiguration in SQLite, REST und
WebSocket sowie die Weboberflaeche stehen. Bedient wird im Browser unter
`http://<adresse>:8080` — Bedienseite und Konfiguration. Ein Busausfall bringt
die Anlage nicht mehr um: der Takt laeuft weiter, und der Adapter holt sich den
Bus selbst zurueck.

Der Dauerbetrieb ist eingerichtet — Paket, NixOS-Modul, fester
Schnittstellenname und taegliche Sicherung; siehe "Betrieb im Haus".

Rollladen, Dimmen und die Diagnoseansicht kommen mit ihren Phasen. Siehe
`docs/phasen.md`.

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
cargo run -p ha-dienst -- --schnittstelle ethercat0   # auf echter Hardware
```

Laeuft der Dienst, gehoert vor einen Lauf an echter Hardware ein
`sudo systemctl stop hausautomation` — siehe "Dienst und Entwicklungslauf
gleichzeitig".

Weitere Startschalter: `--datenbank <pfad>` (Vorgabe `hausautomation.sqlite`)
und `--adresse <ip:port>` (Vorgabe `0.0.0.0:8080`).

Wie viel gemeldet wird, steuert `HA_LOG` (ersatzweise `RUST_LOG`), Vorgabe
`info,ethercrab=warn`. Für die Fehlersuche am Bus:
`HA_LOG=debug,ethercrab=trace cargo run -p ha-dienst -- --mock`. Näheres in
`docs/betrieb.md`, Abschnitt „Das Journal befragen".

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

## Betrieb im Haus

Der Betriebsstand ist ein gebautes Paket, kein Arbeitsverzeichnis. Das
NixOS-Modul im selben Repo bringt den Dienst mit: eigener Benutzer,
Capabilities statt root, Datenbank unter `/var/lib/hausautomation`, tägliche
Sicherung. Die Begründungen stehen in `docs/betrieb.md`.

Zum Einrichten gibt es zwei Wege — je nachdem, wie das Zielsystem gepflegt
wird. **Das Modul hängt an keiner Stelle an der Flake**: `nix/modul.nix` lässt
sich direkt importieren. Die Flake tut nur eins, sie setzt
`services.hausautomation.paket` vor. Ein klassisches System mit Kanälen und
`configuration.nix` muss also nicht umgestellt werden.

### Einrichten — klassisches System mit `configuration.nix`

In `/etc/nixos/configuration.nix`, `pkgs` steht dort schon im Funktionskopf:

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

Zwei Folgen, die man kennen muss:

- **nixpkgs kommt aus dem Kanal des Systems, nicht aus `flake.lock`.** Gebaut
  wird mit der Rust-Toolchain des Kanals; `flake.lock` gilt dann nur noch für
  `nix build` und `nix develop` im Arbeitsbaum. Ein `nix-channel --update` kann
  damit den Bau des Dienstes verändern.
- **Der Pfad im Import ist Teil der Systemkonfiguration.** Was dort liegt, geht
  beim nächsten `switch` live — auch Uncommittetes, denn `nix/paket.nix`
  filtert nach Pfaden, nicht nach Git. Für den Betrieb gehört deshalb ein
  eigener Auscheckstand an einen festen Ort (`/var/src/hausautomation`), nicht
  das Verzeichnis, in dem entwickelt wird.

`systemd.network.links` setzt den festen Kartennamen auch dann, wenn
`systemd-networkd` aus ist und die Adressen vom NetworkManager kommen:
`.link`-Dateien liest udev, unabhängig von networkd.

### Einrichten — Zielsystem mit Flake

Pinnt das ganze System über `flake.lock`, und das Paket kommt von selbst aus
derselben Flake. Preis: einmalige Umstellung, `nix.settings.experimental-features
= [ "nix-command" "flakes" ]`, Kanäle sind für das System danach wirkungslos,
und nixpkgs kann zweimal im Store liegen, wenn Projekt- und System-Input
auseinanderlaufen. Lohnt, wenn das System gepinnt sein soll — nicht allein, um
diesen Dienst zu aktivieren.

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

Weitere Stellschrauben: `adresse` (Vorgabe `0.0.0.0:8080`), `schnittstelle`
(Vorgabe `ethercat0`), `mock`, `datenbank` und alles unter `sicherung.`.

### Bauen, aktivieren, zurückrollen

```sh
# im Arbeitsbaum — muss grün sein, bevor etwas aufs Haus geht
cargo test
nix build .#hausautomation

# auf dem Zielsystem — klassisch
sudo nixos-rebuild switch

# auf dem Zielsystem — mit Flake
sudo nixos-rebuild switch --flake .#hausrechner

# zurück
sudo nixos-rebuild switch --rollback     # oder im Bootmenü eine ältere Generation
```

**Jeder Neustart legt kurz das Licht im ganzen Haus um** — Ausgänge starten aus
(Sicherheitsregel 4). Updates gehören in eine ruhige Tageszeit, nicht um 20 Uhr
an einem Winterabend.

Nachsehen, was läuft:

```sh
systemctl status hausautomation
journalctl -u hausautomation -f
curl localhost:8080/api/gesundheit      # Takte, verspätete Takte, längste Taktlücke
curl localhost:8080/api/bus             # dazu der Buszustand: gestört seit wann, Versuche, Grund
```

### Dienst und Entwicklungslauf gleichzeitig — geht nicht

**Zwei EtherCAT-Master an einem Strang gehen nicht.** Solange Dienst und
Arbeitsbaum auf demselben Rechner liegen, gilt:

```sh
cargo run -p ha-dienst -- --mock          # der Normalfall, rührt den Bus nicht an

# nur wenn es wirklich die echte Anlage sein muss:
sudo systemctl stop hausautomation
cargo run -p ha-dienst -- --schnittstelle ethercat0
sudo systemctl start hausautomation
```

Dagegen steht ein Riegel, nicht nur diese Warnung: **der Dienst belegt seine
Adresse als Allererstes** — vor der Datenbank, vor dem Bus-Scan. Ein zweiter
Prozess auf demselben Port scheitert daran, bevor er den Strang durch INIT nach
OP fährt und dabei im ganzen Haus die Ausgänge umlegt. Er hinterlässt dann auch
keine angefangene Datenbank.

Der Riegel greift nur bei gleicher Adresse. Wer dem Entwicklungslauf mit
`--adresse` einen anderen Port gibt und dabei `--mock` vergisst, umgeht ihn —
dann hilft nur noch, es zu wissen.

### Sicherung

Täglich um 03:30 nach `/var/backup/hausautomation/`, dazu eine vor jedem Start
des Dienstes. 90 Tage Aufbewahrung, die letzten drei Stände bleiben immer.
Gesichert wird mit `sqlite3 .backup`, nicht mit `cp`: die Datenbank läuft im
WAL-Modus, und eine Dateikopie erwischt dort einen Stand zwischen zwei
Schreibvorgängen — sie sieht heil aus und ist es nicht.

**Wogegen das schützt:**

- **Fehlgriff in der Konfiguration.** Ein Raum gelöscht, eine Benennung
  überschrieben, eine Sicherung falsch eingespielt.
- **Misslungenes Update.** Eine Migration, die nicht tut, was sie soll.
- **Beschädigte Datenbank.** Stromausfall im falschen Moment, Dateisystemfehler.

**Wogegen es nicht schützt: Plattenschaden.** Die Sicherungen liegen auf
derselben Platte wie die Datenbank. Stirbt sie, ist beides fort. Ein zweites
Gerät ist damit **nicht** erledigt — bis es eingerichtet ist, holt man die
Sicherungen von Hand auf einen anderen Rechner:

```sh
rsync -av --rsync-path='sudo rsync' hausrechner:/var/backup/hausautomation/ ~/sicherungen/
```

### Wiederherstellen

Eine Sicherung, die nie zurückgespielt wurde, ist eine Vermutung. Der ganze
Weg, einmal ausgeführt:

```sh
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

Proben lässt sich das ohne Risiko fürs Haus:

```sh
cargo run -p ha-dienst -- --mock --datenbank /pfad/zur/sicherung.sqlite --adresse 127.0.0.1:8099
```

## Aufbau

```
crates/
  ha-kern            Datenpunkte, Zustandsabbild, Befehlsqueue, Trait Quelle
  ha-klemmen         Beschreibung je Klemmentyp (Kanaele, Bytes, Bits)
  ha-quellen         Adapter: EtherCAT, Mock
  ha-sicherheit      Verriegelung, Umschaltpause, Abschaltgrenze, Grenzwerte
  ha-laufzeit        getakteter Buszyklus (Echtzeit-Welt)
  ha-geraete         Fachlogik: Lampe, Rollladen, Markise, Tor, Sensor
  ha-konfiguration   SQLite-Persistenz und Migrationen
  ha-api             REST und WebSocket
  ha-dienst          Binaerprogramm, verdrahtet die Schichten
web/oberflaeche/     Weboberflaeche, wird ins Binary eingebettet
nix/                 Paket, NixOS-Modul und Sicherungsskript fuer den Betrieb
docs/                Architektur, Hardware, Oberflaeche, Betrieb, Phasenplan
```

Welches Crate von welchem abhaengen darf und warum, steht in
`docs/architektur.md` unter "Abhaengigkeitsregeln". Diese Richtung ist keine
Stilfrage: an ihr haengen die Sicherheitszusagen des Systems.

## Der Betriebsstand ist eine Datei

Die Oberflaeche steckt eingebettet im Binary; ausgeliefert wird ausschliesslich,
was in der Tabelle in `crates/ha-api/src/oberflaeche.rs` steht. Damit braucht
der Dienst kein Verzeichnis, das zur Laufzeit am richtigen Ort liegen muss, und
es gibt keinen Pfad, den ein Client zusammensetzen koennte.

Die Pruefseite unter `/pruefung.html` gehoert nur zum Entwicklungsstand: ihr
Eintrag haengt an `debug_assertions`, im Release faellt mit dem Eintrag auch das
`include_str!` weg. Der Nix-Paketbau fuehrt den Test mit, der das festhaelt —
**das Paket baut nicht, wenn die Seite im Betriebsstand landet.**
