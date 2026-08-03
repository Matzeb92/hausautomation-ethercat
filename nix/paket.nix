# Das Betriebsstand-Paket.
#
# Gebaut wird daraus **eine Datei**: die Weboberflaeche steckt eingebettet im
# Binary (siehe `crates/ha-api/src/oberflaeche.rs`). Kein Verzeichnis, das zur
# Laufzeit am richtigen Ort liegen muss, und nichts, was beim Ausrollen
# vergessen werden kann.
{ lib
, rustPlatform
}:

let
  # Die Version steht in der Werkbank und nur dort. Zwei Orte fuer dieselbe
  # Zahl gehen irgendwann auseinander, und dann stimmt die Angabe im Journal
  # nicht mehr mit dem ueberein, was laeuft.
  werkbank = lib.importTOML ../Cargo.toml;
in
rustPlatform.buildRustPackage {
  pname = "hausautomation";
  version = werkbank.workspace.package.version;

  # **Positivliste, keine Ausschlussliste.**
  #
  # Zwei Gruende, und beide sind praktisch:
  #
  # - `target/` ist Gigabyte gross und enthaelt Sperrdateien, die Nix beim
  #   Kopieren nicht einmal lesen darf. Ein Bau ueber den ungefilterten Baum
  #   scheitert daran.
  # - Was nicht aufgezaehlt ist, kann nicht versehentlich mitgehen: die
  #   Entwurfsbilder unter `web/entwurf/` nicht, die Entwicklungsdatenbank
  #   nicht. Dieselbe Haltung wie bei der Auslieferungstabelle der Oberflaeche.
  #
  # Eine neue Quelldatei ausserhalb dieser Pfade faellt sofort auf: sie fehlt
  # im Bau, statt still eine Abhaengigkeit auf den Arbeitsbaum zu hinterlassen.
  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../crates
      ../web/oberflaeche
    ];
  };

  # Aus dem eingecheckten Lock, nicht aus einer Pruefsumme, die bei jeder
  # Abhaengigkeitsaenderung neu geraten werden muss. `flake.lock` und
  # `Cargo.lock` zusammen machen den Stand reproduzierbar.
  cargoLock.lockFile = ../Cargo.lock;

  # **Der Betriebsstand darf die Pruefseite nicht enthalten.**
  #
  # Ein Nix-Bau ist ein Release-Bau, `debug_assertions` ist damit aus und der
  # `include_str!`-Eintrag der Pruefseite faellt weg. Das ist die Mechanik —
  # geprueft ist damit noch nichts. Deshalb laeuft hier der Test, der die
  # Zusage festhaelt (`die_pruefseite_fehlt_im_betriebsstand`): **der Paketbau
  # schlaegt fehl, wenn die Seite doch im Binary landet.**
  #
  # Bewusst nicht die ganze Testsuite: `langsamer_leser` misst Taktluecken
  # gegen eine Zeitschranke und wird auf einem ausgelasteten Bauknecht
  # irgendwann falsch rot. Ein Update, das aus dem falschen Grund nicht baut,
  # ist im Haus teurer als der entgangene Nachweis — die volle Suite laeuft
  # vorher im Arbeitsbaum (`cargo test`), so steht es in `docs/betrieb.md`.
  cargoTestFlags = [ "-p" "ha-api" "--test" "oberflaeche" ];

  meta = {
    description = "Hausautomatisierung auf Basis von EtherCAT-Klemmen";
    longDescription = ''
      Dauerhaft laufende Hausautomatisierung: getakteter EtherCAT-Buszyklus,
      Sicherheitsschicht, Konfiguration in SQLite, Bedienung als Webanwendung
      im lokalen Netz.
    '';
    license = lib.licenses.mit;
    mainProgram = "hausautomation";
    platforms = lib.platforms.linux;
  };
}
