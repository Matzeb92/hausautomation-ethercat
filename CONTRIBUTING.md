# Mitmachen

Der wahrscheinlichste Beitrag von außen ist ein **Treiber für einen
Klemmentyp**, den das System noch nicht kennt. Damit fängt dieses Dokument an;
alles Weitere steht am Ende.

Vorher einmal [`docs/regeln.md`](docs/regeln.md) lesen — dort stehen die verbindlichen
Projektregeln, die Sicherheitsregeln und die Sprachkonventionen. Sie gelten
auch für Beiträge.

---

## Einen Klemmentreiber hinzufügen

Ein Klemmentreiber beschreibt genau eine Sache: **wo im Prozessabbild welcher
Kanal liegt.** Er kennt keine Lampe, keinen Raum und keine Sicherheitsregel.
Deshalb ist er eine neue Datei und ein Eintrag in einer Liste — und sonst
nichts. Kein Eingriff am Kern, keine Änderung an bestehenden Treibern.

Das Crate `ha-klemmen` hat **keine internen Abhängigkeiten**; es führt mit
`Richtung` sogar einen eigenen Typ, obwohl `ha-kern` mit `Leserichtung`
dasselbe ausdrückt. Das ist Absicht: an dieser Grenze hängt die Zusage, daß
Hardware-Details nicht in die Fachlogik sickern.

### 1. Was aus dem Datenblatt gebraucht wird

Vier Angaben, mehr nicht:

| Angabe | Wo sie im Datenblatt steht |
|---|---|
| **Produkt-Id** | Bei Beckhoff aus der Typnummer gerechnet, siehe unten. Bei anderen Herstellern aus der Gerätebeschreibung (ESI/XML), Feld `ProductCode`. |
| **Prozessabbildgröße** | Wie viele Byte die Klemme im Eingangs- und im Ausgangsabbild belegt. Bei Beckhoff steht das unter „Prozessabbild" oder in der PDO-Übersicht. |
| **Kanal → Byte/Bit** | Bei digitalen Klemmen: welcher Kanal auf welchem Bit liegt. Bei analogen: bei welchem Byte das Datenwort beginnt und ob ein Statuswort davorsteht. |
| **Skala** | Nur bei analogen Kanälen: wie aus dem Rohwert ein Wert in der Einheit der Klemme wird. |

Bei Beckhoff muß die Produkt-Id nicht nachgeschlagen werden — sie steckt in der
Typbezeichnung. Die oberen 16 Bit sind die Typnummer, die unteren 16 Bit die
Gerätefamilie:

```rust
el_produkt_id(2008)   // → 0x07d8_3052   EL-Klemme
ek_produkt_id(1100)   // → 0x044c_2c52   EK-Koppler
```

### 2. Die Datei anlegen

Unter `crates/ha-klemmen/src/<hersteller>/<typ>.rs`, klein geschrieben. Für
eine digitale Klemme sieht sie so aus — hier eine erfundene EL2004 mit vier
Ausgängen:

```rust
//! EL2004 — 4 digitale Ausgaenge, 24 V, 0,5 A.
//!
//! Prozessabbild: 1 Byte Ausgang, kein Eingang. Kanal 1 liegt auf Bit 0.

use crate::beckhoff::{el_produkt_id, HERSTELLER, HERSTELLER_ID};
use crate::{Geraetekennung, Kanalbelegung, Klemmentreiber, Richtung};

pub struct El2004;

/// Die Ausfertigung, die in der Treiberliste steht.
pub const EL2004: El2004 = El2004;

const TYP: &str = "EL2004";
const PRODUKT_ID: u32 = el_produkt_id(2004);
const AUSGANGSBYTES: usize = 1;

/// Ausgeschrieben statt gerechnet: diese Tabelle laesst sich Zeile fuer Zeile
/// neben das Datenblatt legen.
///
/// `rustfmt::skip`, weil rustfmt jede Zeile auf sechs aufbrechen wuerde — dann
/// waere es keine Tabelle mehr, sondern eine Wand.
#[rustfmt::skip]
const KANAELE: &[Kanalbelegung] = &[
    Kanalbelegung { nummer: 1, richtung: Richtung::Ausgang, byte: 0, bit: 0 },
    Kanalbelegung { nummer: 2, richtung: Richtung::Ausgang, byte: 0, bit: 1 },
    Kanalbelegung { nummer: 3, richtung: Richtung::Ausgang, byte: 0, bit: 2 },
    Kanalbelegung { nummer: 4, richtung: Richtung::Ausgang, byte: 0, bit: 3 },
];

impl Klemmentreiber for El2004 {
    fn hersteller(&self) -> &'static str { HERSTELLER }
    fn typ(&self) -> &'static str { TYP }

    /// Die Revision bleibt ausdruecklich unberuecksichtigt: eine neuere
    /// Ausfuehrung derselben Klemme hat dasselbe Prozessabbild, und eine
    /// Konfiguration darf nicht ungueltig werden, weil ein Ersatzteil aus
    /// einer juengeren Serie stammt.
    fn erkennt(&self, kennung: Geraetekennung) -> bool {
        kennung.hersteller_id == HERSTELLER_ID && kennung.produkt_id == PRODUKT_ID
    }

    fn kanaele(&self) -> &'static [Kanalbelegung] { KANAELE }
    fn eingangsbytes(&self) -> usize { 0 }
    fn ausgangsbytes(&self) -> usize { AUSGANGSBYTES }
}
```

**Zwei Konventionen, die keine Schönheitsfragen sind:**

- **Die Kanaltabelle wird ausgeschrieben, nicht in einer Schleife gerechnet.**
  Sie soll sich Zeile für Zeile neben das Datenblatt legen lassen. Das ist bei
  einer Hardware-Zuordnung mehr wert als die gesparten Zeilen — und genau
  deshalb steht `#[rustfmt::skip]` davor.
- **Die Revision geht nicht in `erkennt` ein.** Ein Ersatzteil aus einer
  jüngeren Serie darf eine bestehende Konfiguration nicht ungültig machen. Nur
  wenn eine Revision das Prozessabbild wirklich ändert, gehört sie geprüft —
  und dann besser als eigener Treiber.

### 3. Analoge Kanäle

Analoge Kanäle stehen in einer **zweiten Tabelle** (`analogkanaele`), nicht in
der ersten mit einem Zusatzfeld. Ein digitales Bit ist wirklich ein Bit und
kein Sonderfall von etwas Allgemeinerem; `analogkanaele` hat eine leere
Vorgabe, damit rein digitale Treiber davon nichts merken.

```rust
#[rustfmt::skip]
const ANALOG: &[Analogbelegung] = &[
    Analogbelegung {
        nummer: 1,
        richtung: Richtung::Eingang,
        byte: 2,                                    // Datenwort, klemmenlokal
        status: Some(Statusbelegung { byte: 0, ungueltig: 0x4043 }),
        skala: SKALA,
    },
    // …
];

/// Ein Digit ist 0,1 °C: tausendstel = roh * 100 / 1.
const SKALA: Skala = Skala {
    zaehler: 100,
    nenner: 1,
    roh_min: i16::MIN,
    roh_max: i16::MAX,
    einheit: "°C",
};
```

Drei Dinge, die dabei leicht schiefgehen:

- **Byte-Angaben sind klemmenlokal**, sie zählen ab dem ersten Byte *dieser*
  Klemme. Wo die Klemme im Gesamtabbild liegt, weiß allein der Adapter.
- **Ein Datenwort belegt zwei Byte, ein Statuswort noch einmal zwei.** Die
  Sammeltests rechnen das nach und schlagen zu, wenn sich etwas überlappt.
- **`roh_min`/`roh_max` ist der Bereich, den die Klemme physisch hergibt** — bei
  einem **Ausgang** das, was sie annimmt (die EL4004 nimmt `0..32767` fuer
  `0..10 V`), bei einem **Eingang** meist der volle `i16`: dort wird nichts
  hineingeschrieben, und was die Klemme bei Ueberbereich meldet, soll nicht
  durch ein Kappen zu einer plausiblen Zahl werden. Das ist **keine zweite
  Sicherheitsschicht** — Sicherheitsregel 5 bleibt in `ha-sicherheit`; hier
  wird nur verhindert, dass ein `i16` umlaeuft.
- **Das Statuswort wegzulassen, wo die Klemme eines führt, ist die
  gefährlichere Wahl.** Ein gebrochener PT1000 meldet Überbereich, und
  `3276,7 °C` sieht aus wie eine Messung. Ist eines der `ungueltig`-Bits
  gesetzt, meldet der Adapter den Kanal als **unbekannt** — und unbekannt ist
  nicht null.

Ein vollständiges Beispiel mit beidem steht in
[`crates/ha-klemmen/src/beckhoff/el3204.rs`](crates/ha-klemmen/src/beckhoff/el3204.rs);
der Kopfkommentar dort erklärt das Prozessabbild Byte für Byte.

### 4. Eintragen

Zwei Zeilen, beide in bestehenden Dateien:

```rust
// crates/ha-klemmen/src/beckhoff/mod.rs
pub mod el2004;

// crates/ha-klemmen/src/lib.rs — in TREIBER
&beckhoff::el2004::EL2004,
```

Die Liste ist bewußt von Hand gepflegt. Eine Abhängigkeit wie `linkme` oder
`inventory`, die das über Linker-Abschnitte automatisiert, wäre für eine Zeile
Registrierung nicht zu rechtfertigen.

**Das war es.** Kein Eingriff am Kern, keine Änderung an `ha-quellen`, keine
Migration, keine Anpassung der Oberfläche. Der neue Typ erscheint beim nächsten
Scan mit seinen Kanälen und ist sofort einmeßbar.

### 5. Tests

**Vier Sammeltests prüfen den neuen Treiber automatisch mit**, ohne daß jemand
daran denken muß:

| Test | Was er zusagt |
|---|---|
| `kanaele_liegen_innerhalb_der_angemeldeten_bytes` | Kein Kanal liegt außerhalb dessen, was der Treiber als Prozessabbild anmeldet. |
| `keine_zwei_kanaele_auf_derselben_stelle` | Kein Bit und kein Byte doppelt belegt — auch nicht ein Datenwort über einem digitalen Bit derselben Klemme. |
| `kanalnummern_sind_lueckenlos_und_beginnen_bei_eins` | Die Nummern entsprechen dem Aufdruck auf der Klemme. |
| `treiber_ueberschneiden_sich_nicht` | Genau ein Treiber fühlt sich für ein Gerät zuständig; sonst entschiede die Reihenfolge in der Liste. |

Bei analogen Kanälen kommt `jede_skala_laesst_sich_rechnen` dazu.

**Eine Stelle muß von Hand ergänzt werden:** `treiber_ueberschneiden_sich_nicht`
holt sich eine Beispiel-Produkt-Id aus `beispiel_produkt_id` in
`crates/ha-klemmen/src/lib.rs`. Fehlt der neue Typ dort, schlägt der Test mit
`Treiber … im Test nicht eingetragen` fehl — mit Absicht, damit niemand einen
Treiber ungeprüft hinzufügt.

Dazu gehören in die eigene Datei ein paar Behauptungen über *diese* Klemme.
Was die bestehenden Treiber dort prüfen, ist ein guter Maßstab: die
Bytezahlen, die erste und die letzte Kanalbelegung, daß alle Kanäle die
erwartete Richtung haben, und daß `erkennt` bei anderer Revision noch zutrifft,
bei anderer Produkt-Id und anderem Hersteller aber nicht.

### 6. Ohne die Klemme in der Hand prüfen

Der Mock-Modus kennt eine frei zusammenstellbare Bestückung. Damit läßt sich
der neue Typ durch die ganze Kette treiben, ohne daß er je am Bus hing:

```rust
use ha_quellen::mock::{Bestueckung, Klemmenbestueckung};
use ha_kern::datenpunkt::Leserichtung;

let bestueckung = Bestueckung::leer()
    .mit(Klemmenbestueckung::koppler("EK1100"))
    .mit(Klemmenbestueckung::neu("EL2004", Leserichtung::Ausgang, 4));
```

Was der Mock **nicht** prüft, ist die Zuordnung selbst — er erfindet seine
eigenen Adressen und liest kein Prozessabbild. Ob Kanal 3 wirklich auf Bit 2
liegt, entscheidet sich am echten Strang. Das gehört in die Commit-Nachricht:
**gegen echte Hardware geprüft, oder nur aus dem Datenblatt abgeleitet.** Beides
ist willkommen; verschweigen ist es nicht.

### Ein neuer Hersteller

Dann kommt ein eigenes Modul dazu, mit eigener `HERSTELLER_ID` (bei Beckhoff
`0x0000_0002`) und, wenn der Hersteller die Typbezeichnung in die Produkt-Id
kodiert, einer eigenen Rechnung dafür. Vorbild ist
[`crates/ha-klemmen/src/beckhoff/mod.rs`](crates/ha-klemmen/src/beckhoff/mod.rs)
— das sind rund dreißig Zeilen.

Der Rest bleibt gleich: derselbe Trait, dieselbe Liste, dieselben Sammeltests.
Daß ein WAGO- oder Omron-Modul neben `beckhoff` möglich ist, ohne irgendwo
sonst eine Zeile zu ändern, ist der Zweck dieses Zuschnitts.

---

## Alles andere

### Vor jedem Commit

```sh
cargo build
cargo test
cargo clippy --all-targets
```

Alle drei müssen fehlerfrei durchlaufen.

**Kein `cargo fmt --all`.** Das Repo ist nicht durchgehend rustfmt-formatiert;
ein solcher Lauf verwandelt einen kleinen Beitrag in einen unlesbaren Diff.
Neuen Code am Stil der Nachbarschaft ausrichten, und nur ihn.

### Sprache

Alles auf Deutsch — Kommentare, Commit-Nachrichten, Oberflächentexte,
Fehlermeldungen. Bei Umlauten entscheidet, wer den Text wo liest:

- **Bezeichner tragen nie einen Umlaut**, in keiner Sprache: `hoehe`,
  `verzoegerung`, `groesse`. Gilt auch für Dateinamen, Datenpunktnamen und
  CSS-Klassen.
- **Rust und CSS: Kommentare ohne Umlaute und ohne ß.** Dort steht die Prosa
  dicht an den Bezeichnern, und zwei Schreibweisen desselben Begriffs im selben
  Blick sind genau das, was diese Regel verhindert.
- **JavaScript und HTML: richtiges Deutsch**, mit Umlauten und ß. Dort sind die
  Kommentare durchgehender Fließtext.
- **Was ein Mensch ohne den Code daneben liest, ist richtiges Deutsch:**
  Oberflächentexte, Fehlermeldungen — auch die aus der API, denn sie erscheinen
  in der Oberfläche —, Commit-Nachrichten, alles unter `docs/`.

Die vollständige Regel samt Begründung steht in [`docs/regeln.md`](docs/regeln.md) unter
„Konventionen".

### Commits

Eine Aufgabe, ein Commit. Die Nachricht sagt, **was sich fachlich ändert und
warum**, nicht welche Dateien angefaßt wurden — das steht schon im Diff. Der
Betreff ist ein ganzer Satz im Präsens, wie die bestehende Historie ihn führt.

### Vor einer größeren Änderung

Erst ein Issue mit dem Vorhaben, dann der Code. Das gilt besonders für alles,
was die Schichtgrenzen berührt: welches Crate von welchem abhängen darf, steht
in [`docs/architektur.md`](docs/architektur.md) unter „Abhängigkeitsregeln",
und an dieser Richtung hängen die Sicherheitszusagen des Systems.

### Was nicht aufgenommen wird

Aus [`docs/regeln.md`](docs/regeln.md), Abschnitt „Nicht-Ziele" — das ist keine
Geschmacksfrage, sondern der Zuschnitt des Projekts:

- **Cloud, Fernzugriff, Fremd-Ökosysteme, Sprachassistenten.** Das System
  spricht mit nichts außerhalb des eigenen Netzes.
- **Sicherheitsgerichtete Funktionen** — Brandmeldung, Alarm, Not-Aus. Siehe
  [SICHERHEIT.md](SICHERHEIT.md).
- **Multi-Haus-Betrieb.**
- **Ein Frontend-Bauvorgang.** Die Oberfläche ist reines HTML, CSS und
  ES-Module. `cargo build` bleibt der einzige Bauvorgang im Projekt.
- **Hardware-Details in der Fachlogik.** Klemmentyp, Byte und Bit enden in
  `ha-klemmen` und `ha-quellen`.
- **`#[non_exhaustive]` auf Typen, die die Sicherheitsschicht auswertet.** Eine
  neue Variante muß dort einen Übersetzungsfehler auslösen und keinen
  stillschweigenden Vorgabezweig.

Neue Abhängigkeiten sind sparsam zu halten und einzeln zu begründen.

### Eine Sicherheitslücke melden

Nicht als öffentliches Issue — der Weg steht in
[SICHERHEIT.md](SICHERHEIT.md) unter „Eine Schwachstelle melden".
