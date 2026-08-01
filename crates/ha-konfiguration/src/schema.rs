//! Datenbankschema und Migrationen.
//!
//! Die Version steht in `PRAGMA user_version`. Migrationen laufen nur vorwaerts
//! und jede in **einer** Transaktion: entweder die Migration ist ganz gelaufen
//! oder gar nicht. Eine bestehende Konfiguration darf durch ein Update nie
//! verloren gehen.
//!
//! # Wie das spaetere Geraetearten aufnimmt
//!
//! Drei Dinge zusammen, damit ein Rollladen in Phase 2 keinen Schemabruch
//! bedeutet:
//!
//! 1. `geraet.art` ist offener Text **ohne** CHECK-Liste. Eine neue Art ist ein
//!    neuer Wert, kein `ALTER TABLE`. Geprueft wird sie beim Lesen im Rust-Typ
//!    `ha_geraete::Geraeteart`, der nicht `non_exhaustive` ist — eine neue
//!    Variante loest dort ueberall Uebersetzungsfehler aus.
//! 2. `geraet_datenpunkt` verbindet Geraet und Datenpunkt ueber eine **Rolle**,
//!    nicht ueber eine Spalte `geraet.kanal_id`. Genau daran wuerde ein naives
//!    Schema brechen: ein Licht hat einen Datenpunkt, ein Rollladen zwei
//!    (`auf`, `ab`), ein Tor einen Impulsausgang und spaeter Endlagen. Mit der
//!    Rollentabelle ist jeder dieser Faelle dieselbe Struktur.
//! 3. Parameter — Laufzeiten, Grenzwerte, Windautomatik — kommen als **Spalten
//!    in einer spaeteren Migration** (`ALTER TABLE geraet ADD COLUMN ...`).
//!    Bewusst keine Schluessel-Wert-Tabelle auf Vorrat: Phase 1 hat keine
//!    Parameter, und eine hinzugefuegte nullbare Spalte ist kein Schemabruch,
//!    sondern der Normalfall einer Migration.

use rusqlite::Connection;

use crate::KonfigFehler;

/// Alle Migrationen in ihrer Reihenfolge. Der Index plus eins ist die Version,
/// die sie herstellt.
///
/// **Eine gelaufene Migration wird nie geaendert.** Wer das Schema anpassen
/// will, haengt eine neue an — sonst haben bestehende Anlagen ein anderes
/// Schema als neue.
const MIGRATIONEN: &[&str] = &[MIGRATION_1];

/// Schemaversion, die dieser Programmstand herstellt.
pub const SCHEMA_VERSION: u32 = MIGRATIONEN.len() as u32;

const MIGRATION_1: &str = r#"
-- Eine Datenstrecke: ein EtherCAT-Strang, der Mock, spaeter Modbus oder HTTP.
-- Das Modell erlaubt mehrere; die Laufzeit bedient zunaechst einen.
CREATE TABLE bus (
    id               INTEGER PRIMARY KEY,
    quellen_id       TEXT    NOT NULL UNIQUE,
    name             TEXT    NOT NULL,
    art              TEXT    NOT NULL,
    schnittstelle    TEXT,
    -- Unix-Sekunden. Bewusst eine Zahl und kein formatiertes Datum: das
    -- Formatieren gehoert in die Oberflaeche, und eine Datumsbibliothek nur
    -- fuer diese eine Spalte waere nicht zu rechtfertigen.
    zuletzt_gescannt INTEGER
);

-- Physisch am Bus gefunden. Die Position zaehlt alle Geraete am Strang mit,
-- auch Koppler ohne Prozessdaten — so, wie der Nutzer sie im Schaltschrank
-- abzaehlt.
CREATE TABLE klemme (
    id         INTEGER PRIMARY KEY,
    bus_id     INTEGER NOT NULL REFERENCES bus(id) ON DELETE CASCADE,
    position   INTEGER NOT NULL,
    hersteller TEXT    NOT NULL,
    typ        TEXT    NOT NULL,
    revision   INTEGER NOT NULL,
    UNIQUE (bus_id, position),
    -- Ziel der zusammengesetzten Fremdschluessels in `kanal`.
    UNIQUE (id, bus_id)
);

-- Ein einzelner Ein- oder Ausgang.
--
-- `bus_id` steht hier zusaetzlich zu `klemme_id`, damit die Eindeutigkeit der
-- Adresse **je Bus** ausgedrueckt werden kann. Die Kanaladresse ist fuer die
-- Datenbank eine undurchsichtige Zeichenkette; ob sie den Namen ihrer Quelle
-- enthaelt, weiss allein die Quelle, und darauf darf sich hier nichts
-- verlassen. Der zusammengesetzte Fremdschluessel verhindert, dass die
-- doppelte Angabe auseinanderlaufen kann.
CREATE TABLE kanal (
    id        INTEGER PRIMARY KEY,
    bus_id    INTEGER NOT NULL,
    klemme_id INTEGER NOT NULL,
    adresse   TEXT    NOT NULL,
    nummer    INTEGER NOT NULL,
    richtung  TEXT    NOT NULL CHECK (richtung IN ('eingang', 'ausgang')),
    UNIQUE (bus_id, adresse),
    UNIQUE (klemme_id, nummer),
    FOREIGN KEY (klemme_id, bus_id) REFERENCES klemme(id, bus_id) ON DELETE CASCADE
);

-- Das Verzeichnis, das der Buszyklus abfaehrt: hier trifft der vom Nutzer
-- vergebene Name auf die von der Quelle vergebene Adresse.
--
-- `kanal_id` ist eindeutig: ein Kanal traegt hoechstens einen Datenpunkt. Zwei
-- Namen fuer denselben Ausgang waeren zwei Sollwerte fuer dasselbe Relais —
-- spaetestens bei der Richtungsverriegelung eine Falle.
CREATE TABLE zuordnung (
    id          INTEGER PRIMARY KEY,
    datenpunkt  TEXT    NOT NULL UNIQUE,
    kanal_id    INTEGER NOT NULL UNIQUE REFERENCES kanal(id) ON DELETE CASCADE,
    bezeichnung TEXT
);

-- Gruppierung fuer die Anzeige, frei benennbar und sortierbar.
CREATE TABLE raum (
    id          INTEGER PRIMARY KEY,
    name        TEXT    NOT NULL UNIQUE,
    reihenfolge INTEGER NOT NULL
);

-- Fachliche Einheit. `art` ist bewusst offener Text ohne CHECK-Liste.
CREATE TABLE geraet (
    id          INTEGER PRIMARY KEY,
    name        TEXT    NOT NULL,
    art         TEXT    NOT NULL,
    raum_id     INTEGER REFERENCES raum(id) ON DELETE SET NULL,
    reihenfolge INTEGER NOT NULL,
    UNIQUE (raum_id, name)
);

-- Welcher Datenpunkt in welcher Rolle an welchem Geraet haengt.
CREATE TABLE geraet_datenpunkt (
    geraet_id    INTEGER NOT NULL REFERENCES geraet(id) ON DELETE CASCADE,
    rolle        TEXT    NOT NULL,
    zuordnung_id INTEGER NOT NULL REFERENCES zuordnung(id) ON DELETE CASCADE,
    PRIMARY KEY (geraet_id, rolle)
);

CREATE INDEX kanal_nach_klemme ON kanal (klemme_id);
CREATE INDEX geraet_nach_raum ON geraet (raum_id);
"#;

/// Bringt die Datenbank auf [`SCHEMA_VERSION`].
///
/// Eine Datenbank mit hoeherer Version wird **nicht** angefasst: sie stammt von
/// einem neueren Programmstand, und was der hineingeschrieben hat, koennte
/// dieser hier beim Schreiben beschaedigen. Lieber ein klarer Abbruch beim
/// Start als eine stillschweigend halb verstandene Konfiguration.
pub fn migrieren(verbindung: &mut Connection) -> Result<u32, KonfigFehler> {
    let vorhanden: u32 = verbindung.query_row("PRAGMA user_version", [], |zeile| zeile.get(0))?;

    if vorhanden > SCHEMA_VERSION {
        return Err(KonfigFehler::SchemaZuNeu {
            gefunden: vorhanden,
            unterstuetzt: SCHEMA_VERSION,
        });
    }

    for (index, sql) in MIGRATIONEN.iter().enumerate().skip(vorhanden as usize) {
        let ziel = index as u32 + 1;
        let transaktion = verbindung.transaction()?;
        transaktion.execute_batch(sql)?;
        transaktion.pragma_update(None, "user_version", ziel)?;
        transaktion.commit()?;
    }

    Ok(SCHEMA_VERSION)
}
