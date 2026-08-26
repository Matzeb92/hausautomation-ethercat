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
//! 3. Parameter — Abschaltgrenzen, Grenzwerte, Windautomatik — kommen als **Spalten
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
const MIGRATIONEN: &[&str] = &[
    MIGRATION_1,
    MIGRATION_2,
    MIGRATION_3,
    MIGRATION_4,
    MIGRATION_5,
    MIGRATION_6,
    MIGRATION_7,
    MIGRATION_8,
    MIGRATION_9,
    MIGRATION_10,
    MIGRATION_11,
    MIGRATION_12,
    MIGRATION_13,
    MIGRATION_14,
    MIGRATION_15,
    MIGRATION_16,
];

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

/// Verknuepfungen: der Lichtschalter an der Wand schaltet das Licht.
const MIGRATION_2: &str = r#"
-- Ein Eingang schaltet einen Ausgang. n:m — ein Schalter kann mehrere Lichter
-- schalten, ein Licht von mehreren Stellen schaltbar sein. Beides ergibt sich
-- aus den Zeilen, ohne Sonderfall.
--
-- # Warum auf `zuordnung` verwiesen wird und nicht auf `kanal`
--
-- Verknuepfbar ist nur, was der Nutzer **benannt** hat — aus demselben Grund
-- wie bei `geraet_datenpunkt`: eine Verknuepfung an einem unbenannten Kanal
-- haenge an einem Namen, der sich beim naechsten Benennen aendert.
--
-- Der Verweis auf die Zeile statt auf den Namen hat eine Folge, die im Alltag
-- zaehlt: **Umbenennen erhaelt die Verknuepfung.** `zuordnung_setzen` behaelt
-- die Zeile und tauscht nur den Namen, also zeigt die Verknuepfung danach auf
-- denselben Kanal unter neuem Namen. Wer beim Einmessen erst benennt und dann
-- umbenennt, verliert nichts.
--
-- # Warum hier eine CHECK-Liste steht und bei `geraet.art` keine
--
-- `geraet.art` ist offen, weil eine neue Geraeteart nichts als einen neuen Wert
-- braucht. Die Eingangsart dagegen ist eine **Regel, die der Buszyklus
-- auswertet**: eine dritte Art ist ohne Code in `ha_kern::verknuepfung` nicht
-- zu haben, und dann ist die Migration, die sie erlaubt, der kleinere Teil der
-- Arbeit. Die Liste faengt dafuer ab, dass ein von Hand geaenderter Wert
-- lautlos in einer Anlage landet, die ihn nicht kennt.
CREATE TABLE verknuepfung (
    id         INTEGER PRIMARY KEY,
    eingang_id INTEGER NOT NULL REFERENCES zuordnung(id) ON DELETE CASCADE,
    ausgang_id INTEGER NOT NULL REFERENCES zuordnung(id) ON DELETE CASCADE,
    art        TEXT    NOT NULL CHECK (art IN ('taster', 'schalter')),
    -- Dieselbe Strecke zweimal waere zweimal dasselbe Umschalten bei jedem
    -- Druck — die Lampe bliebe, wie sie war.
    UNIQUE (eingang_id, ausgang_id)
);

CREATE INDEX verknuepfung_nach_eingang ON verknuepfung (eingang_id);
CREATE INDEX verknuepfung_nach_ausgang ON verknuepfung (ausgang_id);
"#;

/// Laufzeitbegrenzung fuer Antriebe — der erste Geraeteparameter.
///
/// So, wie es der Kopf dieser Datei vorgesehen hat: eine Spalte in einer
/// spaeteren Migration, keine Schluessel-Wert-Tabelle auf Vorrat.
const MIGRATION_3: &str = r#"
-- Wie lange ein Antrieb laengstens am Stueck fahren darf, in Millisekunden.
--
-- # Wogegen das schuetzt — und wogegen nicht
--
-- Gegen einen **haengenden Fahrbefehl**: einen Fehler in dieser Software, eine
-- Bedienung, die den Halt nie schickt, einen Befehl, den niemand zuruecknimmt.
-- Dagegen laeuft der Antrieb sonst, bis jemand es bemerkt.
--
-- **Nicht** gegen einen klemmenden Behang und nicht gegen einen ueberlasteten
-- Motor. Dafuer hat der Rohrmotor seine eigene Endabschaltung und einen
-- Thermoschutz, und beide sitzen naeher am Geschehen als jede Steuerung.
--
-- Daraus folgt der Wert: er gehoert **ueber** die echte Fahrzeit von Endlage zu
-- Endlage, nicht darunter. Eine Grenze, die im Alltag mitten in der Fahrt
-- greift, macht das Geraet unbenutzbar, und der Nutzer schaltet sie weg.
-- Ermitteln laesst er sich durch Messen; siehe `docs/betrieb.md`.
--
-- Die Vorgabe von zwei Minuten ist bewusst grosszuegig: sie ist eine Grenze
-- gegen den Dauerlauf, keine Einstellung. Fuer die Geraetearten ohne Antrieb
-- steht sie da und wird nie gelesen — eine eigene Tabelle dafuer waere mehr
-- Schema, als der eine Wert wert ist.
ALTER TABLE geraet ADD COLUMN laufzeit_ms INTEGER NOT NULL DEFAULT 120000;
"#;

/// Die echte Fahrzeit — Grundlage der Positionsschaetzung (Phase 2b).
const MIGRATION_4: &str = r#"
-- Wie lange der Antrieb von einer Endlage zur anderen braucht, in
-- Millisekunden.
--
-- # Warum das nicht dieselbe Zahl ist wie `laufzeit_ms`
--
-- `laufzeit_ms` ist eine **Grenze** und gehoert ueber die echte Fahrzeit;
-- greift sie im Alltag, ist der Antrieb unbenutzbar. `fahrzeit_ms` ist eine
-- **Messung** und muss genau stimmen: sie ist der Nenner der
-- Positionsschaetzung. Aus einer Zahl beide zu machen hiesse, entweder die
-- Grenze zu eng oder die Schaetzung falsch zu setzen.
--
-- Daraus folgt auch die Bedingung zwischen beiden: eine Fahrt in die Endlage
-- laeuft mit Zuschlag, damit der Rohrmotor sich an seiner eigenen
-- Endabschaltung stoppt und die Position sicher bekannt wird. Bleibt
-- `laufzeit_ms` unter `fahrzeit_ms` samt Zuschlag, schneidet die
-- Laufzeitbegrenzung jede Referenzfahrt ab, und die Position waere nie
-- wieder sicher. Geprueft wird das im Stimmigkeitstrichter.
--
-- # Warum NULL und kein Vorgabewert
--
-- Ein gerechneter Vorgabewert — etwa `laufzeit_ms / 1.1` — waere geraten. Er
-- erzeugte eine Position, die echt aussieht und falsch ist, und niemand
-- saehe ihr an, dass sie nie gemessen wurde. NULL heisst dagegen genau, was
-- der Fall ist: diese Fahrzeit hat noch niemand eingetragen. Der Antrieb
-- faehrt weiter wie bisher, seine Position bleibt unbekannt, und die
-- Oberflaeche sagt warum. Keine erfundenen Werte.
ALTER TABLE geraet ADD COLUMN fahrzeit_ms INTEGER;
"#;

/// Wandtaster auf Antrieben: dieser Taster faehrt auf, jener ab.
const MIGRATION_5: &str = r#"
-- Ein Eingang faehrt einen Antrieb in eine Richtung.
--
-- # Warum eine zweite Tabelle und keine Spalten in `verknuepfung`
--
-- Weil es nicht dieselbe Zeile ist. Die Spalten sind wirklich verschieden:
-- `art` (Taster/Schalter) ergibt fuer einen Antrieb keinen Sinn — ein
-- Wandtaster fuer Rollladen ist immer ein Taster, die Geste **ist** die
-- Tasterlogik —, und `richtung` ergibt fuer ein Licht keinen Sinn. Nullbare
-- Spalten samt CHECK, welche davon gerade gilt, waeren zwei Tabellen in einer.
--
-- Dazu kommt, was eine Migration an einer bestehenden Anlage anrichten darf:
-- `ausgang_id` nullbar zu machen hiesse in SQLite, die Tabelle neu zu bauen und
-- die Daten umzukopieren. `CREATE TABLE` kann nichts kaputtmachen.
--
-- Und die Regel „keine Verknuepfung auf einem Fahrausgang" bleibt fuer
-- `verknuepfung` woertlich wahr — keine Ausnahme, die dort hineingeschnitzt
-- werden muss.
--
-- # Warum auf `geraet` verwiesen wird und nicht auf zwei Kanaele
--
-- Ein Fahrausgang wird gefahren und nicht geschaltet. Verknuepft wird deshalb
-- Eingang auf **Geraet**, mit Richtung; was daraus entsteht, ist ein
-- Fahrbefehl. Welche zwei Kanaele das sind, weiss das Geraet ueber seine
-- Rollen, und dass sie zusammengehoeren, erzwingt die Sicherheitsschicht ueber
-- das Fahrpaar.
--
-- # Warum die Eindeutigkeit ohne die Richtung steht
--
-- Derselbe Taster faehrt denselben Antrieb in hoechstens **eine** Richtung.
-- Sonst erzeugte ein Druck zwei gegenlaeufige Fahrbefehle, und welcher gilt,
-- entschiede die Reihenfolge der Liste.
CREATE TABLE antriebsverknuepfung (
    id         INTEGER PRIMARY KEY,
    eingang_id INTEGER NOT NULL REFERENCES zuordnung(id) ON DELETE CASCADE,
    geraet_id  INTEGER NOT NULL REFERENCES geraet(id)    ON DELETE CASCADE,
    richtung   TEXT    NOT NULL CHECK (richtung IN ('auf', 'ab')),
    UNIQUE (eingang_id, geraet_id)
);

CREATE INDEX antriebsverknuepfung_nach_eingang ON antriebsverknuepfung (eingang_id);
CREATE INDEX antriebsverknuepfung_nach_geraet ON antriebsverknuepfung (geraet_id);
"#;

/// Die Position ueberlebt einen Neustart — bei Antrieben, die sich nicht von
/// Hand verstellen lassen.
const MIGRATION_6: &str = r#"
-- Ob sich dieses Geraet auch ohne die Steuerung bewegen laesst.
--
-- # Warum das der Nutzer sagen muss und nicht die Geraeteart
--
-- Weil es an der Installation haengt und nicht am Geraetetyp. Ein Rollladen mit
-- Handkurbel und einer ohne sind dieselbe Art; nur beim zweiten weiss die
-- Steuerung nach einem Neustart noch, wo der Behang steht, denn niemand kann
-- ihn zwischendurch bewegt haben, ohne ihn abzuklemmen.
--
-- # Warum die Vorgabe „ja" ist
--
-- Sie ist die sichere Seite: wer von Hand verstellen kann, hat nach einem
-- Neustart eine unbekannte Position — und das ist die Aussage, die stimmt,
-- solange niemand das Gegenteil versichert hat. Eine Vorgabe „nein" liesse jede
-- bestehende Anlage nach dem Update Positionen laden, die niemand zugesagt hat.
ALTER TABLE geraet ADD COLUMN von_hand_verstellbar INTEGER NOT NULL DEFAULT 1;

-- Wo ein Antrieb zuletzt stand — und ob er dabei fuhr.
--
-- # Warum eine eigene Tabelle und keine Spalten in `geraet`
--
-- Weil das hier **keine Konfiguration** ist, sondern eine Beobachtung des
-- laufenden Betriebs. In `geraet` naehme `exportieren` sie mit, und ein Import
-- von gestern braechte die Rollladenstellung von gestern zurueck. Eine eigene
-- Tabelle, die der Export nicht anfasst, hat diesen Fall nicht; beim Import
-- raeumt sie das `DELETE FROM geraet` ueber den Fremdschluessel mit.
--
-- # Warum Promille und nicht Millisekunden
--
-- Weil die Zahl von der gemessenen Fahrzeit unabhaengig bleiben muss. Intern
-- rechnet die Schaetzung in Dauern — ein Takt sind 5 ms und wuerde in Promille
-- auf null runden. Gespeichert wird trotzdem Promille: wer nachmisst und
-- `fahrzeit_ms` korrigiert, hat danach immer noch einen Behang auf halber
-- Hoehe, und 500 bleibt 500. Eine gespeicherte Dauer waere nach der Korrektur
-- eine Zahl aus der alten Rechnung.
--
-- # Warum `fuhr` danebensteht
--
-- Die Handkurbel ist nicht der einzige Grund fuer Ungueltigkeit. Stirbt der
-- Prozess waehrend einer Fahrt, weiss niemand, wie weit der Behang noch gekommen
-- ist. Beim Start gilt die Position deshalb nur, wenn der Antrieb zuletzt
-- **stillstand**; fuhr er, bleibt sie unbekannt wie bisher.
CREATE TABLE antriebsposition (
    geraet_id INTEGER PRIMARY KEY REFERENCES geraet(id) ON DELETE CASCADE,
    -- Promille von der oberen Endlage. NULL heisst unbekannt — nicht null.
    position  INTEGER,
    fuhr      INTEGER NOT NULL CHECK (fuhr IN (0, 1))
);
"#;

/// Zwei Begriffe, die im Alltag verwechselt wurden, heissen jetzt verschieden.
///
/// Die Spalten aus MIGRATION_3 und MIGRATION_4 bleiben dort stehen, wie sie
/// waren — eine gelaufene Migration wird nie geaendert. Umbenannt wird hier.
const MIGRATION_7: &str = r#"
-- `laufzeit_ms` heisst `abschaltgrenze_ms`, `fahrzeit_ms` heisst `fahrdauer_ms`.
--
-- # Warum ueberhaupt umbenannt wird
--
-- Weil „Laufzeit" und „Fahrzeit" dasselbe zu bedeuten scheinen und
-- Gegensaetzliches bedeuten: die eine ist eine **Grenze**, die nie greifen
-- soll, die andere eine **Messung**, die genau stimmen muss. Wer sie
-- verwechselt, stellt entweder die Grenze so eng, dass sie mitten in der Fahrt
-- zuschlaegt, oder traegt sie als Fahrdauer ein und bekommt eine Position, die
-- echt aussieht und falsch ist. „Abschaltgrenze" und „Fahrdauer" lassen sich
-- nicht verwechseln.
--
-- Dazu kommt, dass „Laufzeit" im Code schon vergeben ist: das Crate
-- `ha-laufzeit` ist der Buszyklus, und die Tokio-Laufzeit traegt den Namen
-- ebenfalls. Beide behalten ihn; sie meinen die Laufzeit eines Programms und
-- nicht die eines Motors.
--
-- # Warum RENAME COLUMN und keine neue Spalte
--
-- Weil die Werte dieselben bleiben. Eine neue Spalte plus `UPDATE` plus
-- Loeschen der alten waere derselbe Vorgang in drei Schritten, und jeder
-- einzelne koennte an einer bestehenden Anlage etwas liegenlassen. RENAME
-- COLUMN gibt es in SQLite seit 3.25; die Werte werden dabei nicht angefasst.
ALTER TABLE geraet RENAME COLUMN laufzeit_ms TO abschaltgrenze_ms;
ALTER TABLE geraet RENAME COLUMN fahrzeit_ms TO fahrdauer_ms;
"#;

/// Woher die Fahrdauer stammt und seit wann.
const MIGRATION_8: &str = r#"
-- # Wozu das gut ist
--
-- Eine Fahrdauer ist eine Zahl, der man nicht ansieht, wie sie zustande kam.
-- Gemessen mit dem gefuehrten Ablauf ist sie auf eine halbe Sekunde genau; von
-- Hand eingetragen ist sie oft geschaetzt. Beide sehen in der Liste gleich aus,
-- und in einem Jahr weiss niemand mehr, welche von beiden dastand. Wer dann
-- einer schlechten Position nachgeht, faengt bei der Frage an, ob die Zahl
-- ueberhaupt je gemessen wurde.
--
-- # Warum NULL erlaubt bleibt
--
-- Zwei Faelle tragen sie. Erstens: es gibt keine Fahrdauer, dann gibt es auch
-- keine Herkunft. Zweitens: die Anlage stand schon, bevor es diese Spalten gab
-- — die Fahrdauer ist da, aber wie sie hineinkam, weiss niemand mehr. Eine
-- geratene Herkunft waere schlimmer als gar keine, denn sie beantwortete genau
-- die Frage falsch, fuer die die Spalte da ist. Die Oberflaeche sagt in dem
-- Fall „Herkunft unbekannt", und beim naechsten Messen oder Eintragen steht es
-- richtig da.
--
-- # Warum ein Datum als Text
--
-- `date('now','localtime')` liefert `JJJJ-MM-TT`, sortierbar und ohne
-- Zeitzonenfrage. Der Tag genuegt: es geht darum, ob ein Wert von neulich oder
-- von vor Jahren ist, nicht um die Uhrzeit. Und er wird beim Schreiben
-- gestempelt, nicht vom Browser mitgeschickt — die Uhr des Servers ist die
-- eine, auf die sich alle Bedienwege verlassen koennen.
ALTER TABLE geraet ADD COLUMN fahrdauer_herkunft TEXT
    CHECK (fahrdauer_herkunft IS NULL OR fahrdauer_herkunft IN ('gemessen', 'hand'));
ALTER TABLE geraet ADD COLUMN fahrdauer_seit TEXT;
"#;

/// Gruppen: mehrere Geraete unter einem Namen, gemeinsam bedienbar.
const MIGRATION_9: &str = r#"
-- Ein Name, unter dem mehrere Geraete zugleich bedient werden.
--
-- # Warum der Name hier global eindeutig ist und bei `geraet` nur je Raum
--
-- Weil eine Gruppe in keinem Raum steht. „Deckenlicht" darf es in jedem Zimmer
-- geben, „Alle Rollladen Südseite" gibt es einmal — zwei Gruppen desselben
-- Namens waeren an der Bedienseite nicht auseinanderzuhalten, und dort steht
-- nichts daneben, was sie unterscheiden koennte.
CREATE TABLE gruppe (
    id          INTEGER PRIMARY KEY,
    name        TEXT    NOT NULL UNIQUE,
    reihenfolge INTEGER NOT NULL
);

-- Welches Geraet in welcher Gruppe ist. n:m — ein Geraet darf in mehreren
-- Gruppen sein, eine Gruppe haelt mehrere Geraete.
--
-- # Warum der Primaerschluessel beide Spalten nimmt
--
-- Damit „ein Geraet hoechstens einmal je Gruppe" nicht als Regel irgendwo
-- steht, sondern sich gar nicht hinschreiben laesst. Zweimal dasselbe Mitglied
-- waeren zwei gleiche Befehle in derselben Queue: der zweite taete nichts,
-- und niemand saehe der Zeile an, warum sie doppelt dasteht.
--
-- # Was das Loeschen mitnimmt
--
-- Ein geloeschtes Geraet faellt aus seinen Gruppen, eine geloeschte Gruppe
-- nimmt nur ihre Mitgliedschaften mit — nie ein Geraet. Eine Gruppe ist eine
-- Zusammenstellung und kein Besitz.
CREATE TABLE gruppe_geraet (
    gruppe_id INTEGER NOT NULL REFERENCES gruppe(id) ON DELETE CASCADE,
    geraet_id INTEGER NOT NULL REFERENCES geraet(id) ON DELETE CASCADE,
    PRIMARY KEY (gruppe_id, geraet_id)
);

CREATE INDEX gruppe_geraet_nach_geraet ON gruppe_geraet (geraet_id);
"#;

/// Szenen: ein benannter Satz von Zielzustaenden, per Knopf abrufbar.
const MIGRATION_10: &str = r#"
-- „Fernsehen", „Abend", „Kommen" — ein Name ueber einem Satz von Zielen.
--
-- Wie bei `gruppe` ist der Name global eindeutig: eine Szene steht in keinem
-- Raum, und zwei gleichnamige Knoepfe waeren am Panel nicht zu unterscheiden.
CREATE TABLE szene (
    id          INTEGER PRIMARY KEY,
    name        TEXT    NOT NULL UNIQUE,
    reihenfolge INTEGER NOT NULL
);

-- Ein Ziel je Geraet.
--
-- # Warum je Geraet und nicht je Datenpunkt
--
-- Weil der Nutzer in Geraeten denkt: „Rollladen Süd auf 80 %". Ein Antrieb hat
-- zwei Ausgaenge und trotzdem **ein** Ziel — dieselbe Ueberlegung, aus der
-- schon `Befehl::Fahren` das Paar benennt und nicht die Richtung. Je Datenpunkt
-- liesse sich ausserdem ein Ziel hinschreiben, das beide Richtungen zugleich
-- bestromt.
--
-- # Warum der Primaerschluessel beide Spalten nimmt
--
-- Ein Geraet hat hoechstens **ein** Ziel je Szene. Zwei waeren zwei Befehle in
-- derselben Queue, und welcher gilt, entschiede ihre Reihenfolge. Das darf nie
-- eine Frage der Reihenfolge sein.
--
-- # Warum `art` eine CHECK-Liste hat und `geraet.art` nicht
--
-- Dieselbe Unterscheidung wie bei `verknuepfung.art`: eine neue Geraeteart ist
-- nur ein neuer Wert, eine neue **Zielart** dagegen eine Regel, die jemand
-- ausfuehren muss. Ohne Code in `ha-geraete` gibt es sie nicht, und dann ist die
-- Migration, die sie erlaubt, der kleinere Teil der Arbeit. Die Liste faengt
-- dafuer ab, dass ein von Hand geaenderter Wert lautlos in einer Anlage landet,
-- die ihn nicht kennt.
--
-- Phase 5 bringt Analogwerte; sie werden hier eine dritte Art, keine neue
-- Spalte.
--
-- # Warum ein Zahlenfeld fuer beide Arten
--
-- `wert` traegt bei `schalten` 0 oder 1 und bei `position` Promille von der
-- oberen Endlage — dieselbe Einheit, in der `antriebsposition` rechnet und aus
-- demselben Grund: sie bleibt richtig, wenn jemand die Fahrdauer nachmisst.
-- Zwei nullbare Spalten samt CHECK, welche davon gerade gilt, waeren zwei
-- Tabellen in einer.
CREATE TABLE szene_schritt (
    szene_id  INTEGER NOT NULL REFERENCES szene(id)  ON DELETE CASCADE,
    geraet_id INTEGER NOT NULL REFERENCES geraet(id) ON DELETE CASCADE,
    art       TEXT    NOT NULL CHECK (art IN ('schalten', 'position')),
    wert      INTEGER NOT NULL,
    PRIMARY KEY (szene_id, geraet_id)
);

CREATE INDEX szene_schritt_nach_geraet ON szene_schritt (geraet_id);
"#;

/// Die PIN vor der Konfiguration.
const MIGRATION_11: &str = r#"
-- Der Zugriffsschutz: gesetzt oder nicht gesetzt.
--
-- # Warum hoechstens eine Zeile
--
-- Es gibt einen Zugang und keine Konten: geschuetzt wird ein Panel im eigenen
-- Haus gegen Verstellen, kein Mehrbenutzersystem. `CHECK (id = 1)` haelt das
-- fest, statt es zu verabreden.
--
-- # Warum die Zeile selbst der Schalter ist
--
-- Keine Spalte „Schutz an": sie koennte mit dem Hash auseinanderlaufen, und
-- dann waere nicht mehr zu sagen, welche der beiden Angaben gilt. Eine Zeile
-- heisst geschuetzt, keine Zeile heisst offen.
--
-- # Warum ein Hash und nicht die PIN
--
-- Die Datei laesst sich kopieren — als Sicherung, mit der Datensicherung des
-- Zielsystems, beim Umzug auf neue Hardware. Vier Ziffern im Klartext waeren
-- damit an jeder dieser Stellen auch die PIN, die ihr Besitzer vielleicht
-- anderswo verwendet. Gehasht wird mit Argon2id samt Salt; die Zeichenkette
-- steht im PHC-Format und traegt Salt und Parameter mit sich.
--
-- Der Zugang geht **nicht** in die Sicherung: er gehoert zum Geraet und nicht
-- zur Anlage. Wer eine Sicherung einspielt, tauscht seine Raeume aus, nicht
-- sein Schloss.
CREATE TABLE zugang (
    id        INTEGER PRIMARY KEY CHECK (id = 1),
    pin_hash  TEXT    NOT NULL,
    -- Unix-Sekunden, wie `bus.zuletzt_gescannt`.
    geaendert INTEGER
);
"#;

/// Was zur gespeicherten Position noch fehlte: die Richtung und wann.
const MIGRATION_12: &str = r#"
-- # Warum die Richtung dazugehoert
--
-- Weil ein Satz mit `fuhr = 1` seit dieser Aenderung nicht mehr verworfen,
-- sondern **mit Zuschlag** uebernommen wird — und ein Zuschlag braucht eine
-- Richtung. Wer abwaerts fuhr, steht hoechstens tiefer als aufgeschrieben; wer
-- aufwaerts fuhr, hoechstens hoeher. Ohne die Richtung liesse sich nur
-- symmetrisch zuschlagen, und das waere in einer der beiden Richtungen die
-- unsichere Annahme.
--
-- Die Werte sind `auf` und `ab`, wie `geraet_rolle.rolle`. NULL heisst: der
-- Antrieb stand, als der Satz geschrieben wurde. Damit sagt die Spalte
-- dasselbe wie `fuhr` und noch etwas mehr; `fuhr` bleibt trotzdem stehen, denn
-- eine gelaufene Migration wird nie geaendert, und eine bestehende Anlage hat
-- Saetze mit `fuhr` und ohne Richtung.
--
-- # Warum der Zeitstempel dazugehoert
--
-- Fuer die Anzeige, nicht fuer die Rechnung. Der Zuschlag ergibt sich aus dem
-- Schreibabstand und der Watchdog-Zeit, nicht aus dem Alter des Satzes: wie
-- lange der Rechner aus war, sagt nichts darueber, wie weit der Behang
-- gekommen ist — die Klemme hat ihn nach 100 ms abgeschaltet.
--
-- Wer aber in der Detailansicht liest, warum eine Position nicht gilt, will
-- den letzten gespeicherten Wert **datiert** sehen. „62 % von gestern abend"
-- ist eine Auskunft, „62 %" allein ist eine Zahl ohne Halt.
--
-- Unix-Sekunden, wie `bus.zuletzt_gescannt`. NULL bei Saetzen aus der Zeit vor
-- dieser Spalte — die Oberflaeche sagt dann „Zeitpunkt unbekannt" und raet
-- nicht.
ALTER TABLE antriebsposition ADD COLUMN richtung TEXT
    CHECK (richtung IS NULL OR richtung IN ('auf', 'ab'));
ALTER TABLE antriebsposition ADD COLUMN gespeichert_am INTEGER;
"#;

/// Der Standort der Anlage — die Grundlage jeder Sonnenzeit.
const MIGRATION_13: &str = r#"
-- Wo die Anlage steht, in Dezimalgrad. Nord und Ost sind positiv.
--
-- # Warum hoechstens eine Zeile
--
-- Wie bei `zugang`, und aus demselben Grund: es gibt eine Anlage und nicht
-- mehrere. `CHECK (id = 1)` haelt das fest, statt es zu verabreden. Eine Zeile
-- heisst „der Standort ist eingerichtet", keine Zeile heisst „noch nicht" —
-- und ohne ihn gibt es keine Sonnenzeiten, sondern eine Meldung.
--
-- # Warum keine Vorgabe
--
-- Ein voreingestellter Standort waere geraten, und geraten sieht aus wie
-- gewusst: die Rollladen fuehren dann jeden Abend zur falschen Zeit, ohne dass
-- jemand einen Fehler saehe. Was der Nutzer ueber seine Installation weiss,
-- gehoert in die Oberflaeche.
--
-- # Warum REAL und nicht Millionstel Grad als Ganzzahl
--
-- Weil eine Koordinate eine Messgroesse ist und keine Stueckzahl. Gerechnet
-- wird ohnehin in Gleitkomma, und die vierte Nachkommastelle sind rund zehn
-- Meter — genauer braucht es die Sonne nicht.
--
-- # Warum die Grenzen im CHECK stehen
--
-- Damit kein von Hand bearbeiteter Datensatz eine Breite von 95° einbringt.
-- Die Rechnung liefert dafuer keinen Fehler, sondern eine Uhrzeit, und die
-- saehe echt aus.
CREATE TABLE standort (
    id     INTEGER PRIMARY KEY CHECK (id = 1),
    breite REAL    NOT NULL CHECK (breite BETWEEN -90 AND 90),
    laenge REAL    NOT NULL CHECK (laenge BETWEEN -180 AND 180),
    -- Unix-Sekunden, wie `bus.zuletzt_gescannt`.
    geaendert INTEGER
);
"#;

/// Zeitplaene: was die Anlage von selbst tut, und wann.
const MIGRATION_14: &str = r#"
-- Ein Zeitplan faehrt ein Geraet, eine Gruppe oder eine Szene zu einer Zeit.
--
-- # Warum drei Fremdschluessel und nicht eine Nummer mit einer Art daneben
--
-- Weil `adressat_art TEXT, adressat_id INTEGER` keinen Fremdschluessel
-- zuliesse: die Datenbank wuesste nicht, auf welche Tabelle die Nummer zeigt.
-- Ein geloeschtes Geraet liesse dann einen Zeitplan zurueck, der auf nichts
-- zeigt — und der faehrt entweder ins Leere oder, schlimmer, auf ein Geraet,
-- das spaeter dieselbe Nummer bekommt.
--
-- Mit drei nullbaren Spalten und einem CHECK, dass genau eine gesetzt ist, gibt
-- es echte Fremdschluessel. Ein geloeschtes Ziel nimmt seinen Zeitplan mit
-- (`ON DELETE CASCADE`) — er waere ohne sein Ziel keiner. Die Rueckfrage beim
-- Loeschen nennt das vorher; still verschwinden soll nichts.
--
-- # Warum die Handlung bei einer Szene fehlt
--
-- Weil eine Szene ihre Ziele selbst traegt. Der CHECK haelt fest, was sonst
-- eine Verabredung waere: Geraet und Gruppe **brauchen** eine Handlung, eine
-- Szene **darf keine** haben.
--
-- # Warum die Wochentage eine Zahl sind
--
-- Sieben Bits, Montag ist Bit 0. „Montag und Montag" hat keine Bedeutung, und
-- eine zweite Tabelle liesse es hinschreiben. `BETWEEN 1 AND 127` schliesst
-- die leere Auswahl aus: ein Zeitplan, der nie ausloest, saehe am Panel aus wie
-- ein kaputter.
--
-- # Warum `zuletzt_ausgeloest` den Zeitpunkt der Ausloesung traegt
--
-- Und nicht den des Ausfuehrens. Verglichen wird eine Ausloesung mit sich
-- selbst: hier steht 20:00 und nicht 20:03. Daran haengt „nie zweimal dieselbe
-- Ausloesung", und die Regel gilt damit auch in der Nacht, in der es 02:30
-- zweimal gibt. Eine nachgeholte Ausloesung traegt ihren eigentlichen
-- Zeitpunkt.
--
-- # Warum `ausgesetzt_bis` ein Zeitpunkt ist und kein Datum
--
-- Weil „heute" fuer einen Zeitplan nicht um Mitternacht endet. Ein Zeitplan um
-- 23:50, um 23:00 ausgesetzt, darf nicht zehn Minuten spaeter wieder greifen.
-- Hier steht die **uebernaechste** Ausloesung; damit faellt genau die naechste
-- aus, und die Grenze liegt zwischen zwei Ausloesungen statt an einer Uhrzeit.
--
-- Das Aussetzen steht in der Datenbank und nicht im Arbeitsspeicher: es soll
-- einen Neustart ueberleben. Wer samstags abends ausgesetzt hat und um 19 Uhr
-- ein Update einspielt, will nicht um 20 Uhr die Rollladen zufahren sehen.
--
-- # Warum es keine Reihenfolge gibt
--
-- Anders als bei Gruppen und Szenen. Sortiert wird nach der **naechsten
-- Ausloesung** — das ist die Ordnung, die den Bediener interessiert, und sie
-- veraltet nie. Eine von Hand gepflegte staende daneben und waere nach der
-- ersten Aenderung falsch.
CREATE TABLE zeitplan (
    id        INTEGER PRIMARY KEY,
    name      TEXT    NOT NULL UNIQUE,
    -- 1 heisst „gilt". 0 heisst abgeschaltet — eine Einstellung in der
    -- Konfiguration, etwas anderes als das Aussetzen darunter.
    aktiv     INTEGER NOT NULL DEFAULT 1 CHECK (aktiv IN (0, 1)),

    zeitart   TEXT    NOT NULL CHECK (zeitart IN ('uhr', 'astro')),
    stunde    INTEGER CHECK (stunde IS NULL OR stunde BETWEEN 0 AND 23),
    minute    INTEGER CHECK (minute IS NULL OR minute BETWEEN 0 AND 59),
    ereignis  TEXT    CHECK (ereignis IS NULL OR ereignis IN ('aufgang', 'untergang')),
    -- Hoechstens drei Stunden: ein groesserer Versatz haette keinen Bezug mehr
    -- zur Sonne und liesse sich als feste Uhrzeit ehrlicher hinschreiben.
    versatz_minuten INTEGER CHECK (versatz_minuten IS NULL
                                   OR versatz_minuten BETWEEN -180 AND 180),

    tage      INTEGER NOT NULL CHECK (tage BETWEEN 1 AND 127),

    geraet_id INTEGER REFERENCES geraet(id) ON DELETE CASCADE,
    gruppe_id INTEGER REFERENCES gruppe(id) ON DELETE CASCADE,
    szene_id  INTEGER REFERENCES szene(id)  ON DELETE CASCADE,

    handlung_art  TEXT CHECK (handlung_art IS NULL
                              OR handlung_art IN ('schalten', 'position', 'fahren')),
    handlung_wert INTEGER,

    -- Beide in Unix-Sekunden, wie `bus.zuletzt_gescannt`.
    zuletzt_ausgeloest INTEGER,
    ausgesetzt_bis     INTEGER,

    -- Die Regeln ueber mehrere Spalten stehen zum Schluss: SQLite laesst nach
    -- der ersten Tabellenregel keine Spalte mehr folgen.
    --
    -- Zur Zeitart gehoeren genau die Felder, die sie braucht — und keines der
    -- anderen. Sonst stuende in einem Astro-Zeitplan eine Uhrzeit, die niemand
    -- benutzt und die beim naechsten Lesen jemand fuer die Wahrheit haelt.
    CHECK ((zeitart = 'uhr'   AND stunde IS NOT NULL AND minute IS NOT NULL
                              AND ereignis IS NULL AND versatz_minuten IS NULL)
        OR (zeitart = 'astro' AND ereignis IS NOT NULL AND versatz_minuten IS NOT NULL
                              AND stunde IS NULL AND minute IS NULL)),
    -- Genau ein Ziel.
    CHECK ((geraet_id IS NOT NULL) + (gruppe_id IS NOT NULL) + (szene_id IS NOT NULL) = 1),
    -- Geraet und Gruppe brauchen eine Handlung, eine Szene darf keine haben.
    CHECK ((szene_id IS NOT NULL AND handlung_art IS NULL AND handlung_wert IS NULL)
        OR (szene_id IS NULL     AND handlung_art IS NOT NULL AND handlung_wert IS NOT NULL))
);

CREATE INDEX zeitplan_nach_geraet ON zeitplan (geraet_id);
CREATE INDEX zeitplan_nach_gruppe ON zeitplan (gruppe_id);
CREATE INDEX zeitplan_nach_szene  ON zeitplan (szene_id);
"#;

/// Analoge Kanaele und ihre Grenzwerte — Sicherheitsregel 5.
const MIGRATION_15: &str = r#"
-- `art` kommt aus dem Scan: der Treiber der Klemme weiss, ob ein Kanal ein Bit
-- fuehrt oder ein Wort. Die Vorgabe 'digital' ist fuer eine bestehende
-- Datenbank richtig — bis zu dieser Version gab es nichts anderes.
--
-- `einheit` ist reine Beschriftung: '°C', '%'. Sie steht hier und nicht nur im
-- Scanergebnis, damit die Konfiguration „20–80 %" schreiben kann, ohne vorher
-- den Bus anzufassen.
--
-- `grenze_min` und `grenze_max` sind **Tausendstel dieser Einheit**, also
-- 20000 fuer 20 %. Ganzzahlig aus demselben Grund, aus dem `ha_kern` es ist:
-- ein Grenzwert, der sich nicht exakt vergleichen laesst, ist keiner.
--
-- # Warum die Grenzen am Kanal stehen und nicht am Datenpunkt
--
-- Sie beschreiben, was am Draht haengt. Wer den Datenpunkt umbenennt, hat die
-- Verdrahtung nicht geaendert; die Grenzen bleiben, wo sie hingehoeren.
--
-- # Warum ALTER TABLE und kein Neubau
--
-- Weil ein Neubau hier die Konfiguration des Nutzers vernichtet haette.
-- `zuordnung.kanal_id` haengt mit ON DELETE CASCADE an dieser Tabelle, und
-- `foreign_keys` ist eingeschaltet: ein DROP TABLE kanal loescht jeden Namen,
-- den der Nutzer je vergeben hat. Dieselbe Ueberlegung steht schon bei
-- MIGRATION_5 — CREATE TABLE kann nichts kaputtmachen, ein Neubau schon.
--
-- Der Preis ist, dass die Regeln ueber mehrere Spalten als CHECK an der
-- zuletzt angelegten Spalte haengen statt in der Tabellendefinition zu stehen.
-- Sie gelten trotzdem fuer jede Zeile: SQLite wertet einen CHECK ueber die
-- ganze Zeile aus, gleich an welcher Spalte er notiert ist.
ALTER TABLE kanal ADD COLUMN art TEXT NOT NULL DEFAULT 'digital'
    CHECK (art IN ('digital', 'analog'));

-- Eine Einheit hat nur ein Analogkanal. An einem Bit stuende sie da, ohne etwas
-- zu bedeuten, und jemand hielte sie fuer die Wahrheit.
ALTER TABLE kanal ADD COLUMN einheit TEXT
    CHECK (einheit IS NULL OR art = 'analog');

ALTER TABLE kanal ADD COLUMN grenze_min INTEGER;

-- Drei Regeln an einer Spalte, weil sie erst hier alle notierbar sind:
--
-- 1. Grenzen gibt es nur an einem Analogkanal.
-- 2. Grenzen gibt es ganz oder gar nicht. Eine halbe Grenze waere nach einer
--    Seite begrenzt und nach der anderen offen, ohne dass es jemand
--    hinschreiben musste.
-- 3. Ein leerer Bereich laesst sich nicht einhalten. `ha_kern::analog` verwirft
--    ihn ohnehin; hier entsteht er gar nicht erst.
ALTER TABLE kanal ADD COLUMN grenze_max INTEGER
    CHECK ((grenze_min IS NULL AND grenze_max IS NULL)
        OR (art = 'analog' AND grenze_min IS NOT NULL AND grenze_max IS NOT NULL
            AND grenze_min <= grenze_max));
"#;

/// Analoge Geraete: die Umrechnung eines Messwerts und der erinnerte Dimmwert.
const MIGRATION_16: &str = r#"
-- # Die Umrechnung eines Messwertgeraets
--
-- Ein Windgeber liefert 0–10 V und meint 0–30 m/s. Die vier Zahlen bilden den
-- **Rohbereich** auf den **Anzeigebereich** ab, beide in Tausendsteln ihrer
-- Einheit: links die der Kanaleinheit (bei 0–10 V also Prozent), rechts die
-- der Anzeigeeinheit, deren Namen `anzeige_einheit` traegt.
--
-- ## Warum am Geraet und nicht am Kanal
--
-- Anders als die Grenzwerte, die seit Schemaversion 15 an der Kanalzeile
-- stehen. Die beschreiben, was der Draht **aushaelt**, und werden in der
-- Sicherheitsschicht erzwungen; sie muessen deshalb in der Kanaleinheit
-- bleiben und duerfen von keiner Anzeigeangabe abhaengen. Die Umrechnung
-- beschreibt, was am Draht **haengt** — den Fuehler —, und der ist das Geraet.
-- Wer den Fuehler tauscht, aendert das Geraet, nicht die Verdrahtung.
--
-- ## Warum Herkunft und Datum dabeistehen
--
-- Aus demselben Grund wie bei der Fahrdauer (MIGRATION_8): wer 0–10 V auf
-- 0–30 m/s abbildet, hat die Zahlen entweder im Datenblatt gelesen oder
-- geschaetzt. In zwei Jahren steht die Frage im Raum, und ohne diese beiden
-- Spalten ist sie nicht zu beantworten.
ALTER TABLE geraet ADD COLUMN anzeige_einheit TEXT;
ALTER TABLE geraet ADD COLUMN roh_min INTEGER;
ALTER TABLE geraet ADD COLUMN roh_max INTEGER;
ALTER TABLE geraet ADD COLUMN anzeige_min INTEGER;

-- Vier Regeln an der letzten Spalte, weil sie erst hier alle notierbar sind.
-- SQLite wertet einen CHECK ueber die ganze Zeile aus, gleich an welcher
-- Spalte er notiert ist — dieselbe Ueberlegung wie bei den Grenzwerten.
--
-- 1. Ganz oder gar nicht. Eine halbe Umrechnung waere nach einer Seite offen,
--    ohne dass es jemand hingeschrieben haette.
-- 2. Der Rohbereich braucht Breite. `roh_min = roh_max` waere keine Abbildung,
--    sondern eine Division durch null; `ha_geraete::Messumrechnung` verwirft
--    das ohnehin, hier entsteht es gar nicht erst.
-- 3. Der **Anzeigebereich** darf fallend sein: 4–20 mA auf 100–0 % ist ein
--    gewoehnlicher Fuehler und keine Falscheingabe.
-- 4. Eine Einheit hat nur, wer eine Umrechnung hat. Sonst stuende sie da und
--    bedeutete nichts.
ALTER TABLE geraet ADD COLUMN anzeige_max INTEGER
    CHECK ((roh_min IS NULL AND roh_max IS NULL
            AND anzeige_min IS NULL AND anzeige_max IS NULL
            AND anzeige_einheit IS NULL)
        OR (roh_min IS NOT NULL AND roh_max IS NOT NULL
            AND anzeige_min IS NOT NULL AND anzeige_max IS NOT NULL
            AND roh_min <> roh_max));

ALTER TABLE geraet ADD COLUMN umrechnung_herkunft TEXT
    CHECK (umrechnung_herkunft IS NULL OR umrechnung_herkunft IN ('gemessen', 'hand'));
ALTER TABLE geraet ADD COLUMN umrechnung_seit TEXT;

-- # Der erinnerte Dimmwert
--
-- Was ein dimmbares Licht zuletzt geleuchtet hat, damit „an" nicht auf volle
-- Helligkeit springt.
--
-- ## Warum eine eigene Tabelle und keine Spalte in `geraet`
--
-- Genau wie bei `antriebsposition`, und aus demselben Grund: das hier ist
-- **keine Konfiguration**, sondern eine Beobachtung. Der Nutzer hat es nicht
-- eingerichtet, es ist heute abend so gekommen. Deshalb steht es in keiner
-- Sicherungsdatei — ein Import von gestern braechte sonst die Helligkeit von
-- gestern zurueck, so wie er die Rollladenstellung von gestern braechte.
--
-- Der Wert ist ein **Tausendstel der Kanaleinheit**, wie alles Analoge
-- unterhalb der Anzeige. Er ist **nie null**: aus ist kein erinnerter Stand,
-- sondern das Gegenteil davon.
CREATE TABLE dimmwert (
    geraet_id   INTEGER PRIMARY KEY REFERENCES geraet(id) ON DELETE CASCADE,
    tausendstel INTEGER NOT NULL CHECK (tausendstel > 0),
    -- Unixzeit in Sekunden, wie bei `antriebsposition`. Sie beantwortet die
    -- Frage, die als naechste kommt: wie alt ist diese Erinnerung.
    zeitpunkt   INTEGER NOT NULL
);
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
