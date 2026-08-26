//! Der Datenpunkt: ein benannter Wert, der seine Quelle kennt.

use std::fmt;

/// Kennung eines Datenpunkts. Vergibt der Nutzer in der Oberflaeche.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DatenpunktId(String);

impl DatenpunktId {
    pub fn neu(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn text(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for DatenpunktId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Kennung einer Quelle: ein EtherCAT-Bus, der Mock, spaeter Modbus oder HTTP.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct QuellenId(String);

impl QuellenId {
    pub fn neu(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn text(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for QuellenId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Adresse eines Kanals innerhalb seiner Quelle.
///
/// Fuer den Kern eine undurchsichtige Zeichenkette: die Quelle vergibt sie beim
/// Scan, der Kern reicht sie unveraendert zurueck und deutet sie nie. Was
/// dahinter steckt — Subgeraet, Byte, Bit bei EtherCAT; etwas voellig anderes
/// bei Modbus oder HTTP — bleibt allein Sache der Quelle. Genau daran haengt,
/// dass ein neuer Klemmentyp den Kern nicht anfasst.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Kanaladresse(String);

impl Kanaladresse {
    pub fn neu(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn text(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Kanaladresse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Richtung eines Datenpunkts aus Sicht der Steuerung.
///
/// Bewusst **nicht** `non_exhaustive`: kaeme eine dritte Richtung dazu (etwa
/// ein rueckgelesener Ausgang mit echter Messung), muessen alle Stellen
/// brechen, die heute nur zwei Faelle kennen — allen voran der Zyklus, der
/// daraus ableitet, was er schreibt und was er liest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Leserichtung {
    /// Die Anlage liefert den Wert, die Steuerung liest ihn: Taster, Sensor.
    Eingang,
    /// Die Steuerung gibt den Wert vor, die Anlage folgt: Relais, Triac.
    Ausgang,
}

/// Ein analoger Wert in **Tausendsteln seiner Kanaleinheit**.
///
/// 21,5 °C sind `21_500`, 47,3 % sind `47_300`. Welche Einheit gemeint ist,
/// steht nicht hier: sie gehoert zum Kanal und reist als Text im
/// [`Kanalfund`](crate::quelle::Kanalfund) mit. Der Kern rechnet mit der Zahl
/// und deutet die Einheit nie — genauso wenig, wie er eine
/// [`Kanaladresse`] deutet.
///
/// # Warum eine Ganzzahl und kein `f64`
///
/// Drei Gruende, und der erste ist der harte:
///
/// - [`Wert`] leitet `Eq` ab, und daran haengt eine Kette: `Datenpunkt`,
///   `Kanalfund`, `Scanfund`, der Sollstand der Sicherheitsschicht. `f64`
///   nimmt sie allen. Flankenerkennung
///   ([`crate::verknuepfung`]) vergleicht Werte auf Gleichheit — mit
///   Gleitkomma waere das eine Falle.
/// - **NaN.** Die Sicherheitsschicht muss hart begrenzen, und `NaN.clamp(a, b)`
///   ist NaN, waehrend jeder Vergleich damit `false` ergibt. Die Grenze hoerte
///   genau dann auf zu greifen, wenn schon etwas schiefgegangen ist.
/// - Exakt vergleichbar, exakt in JSON, auf jeder Maschine dieselbe Zahl.
///
/// # Warum Tausendstel und kein Rohwert
///
/// Ein Rohwert ist die Klemme: `0..32767` heisst bei der EL4004 `0..10 V`, bei
/// der EL3204 heisst ein Digit `0,1 °C`. Zwei Bedeutungen desselben `i16` —
/// im Kern waere das Hardware, und Grundprinzip 3 sagt, dass sie hier nicht
/// hingehoert. Umgerechnet wird im Quellen-Adapter, an derselben Grenze, an
/// der heute aus einem Bit ein [`Wert::Digital`] wird.
///
/// Tausendstel sind feiner als jede Klemme, die hier vorkommt (EL3204: 0,1 °C;
/// EL4004: 12 Bit, also rund 0,024 %), es geht also keine Aufloesung verloren.
/// Der Bereich reicht bis ±2 147 483 Einheiten.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Tausendstel(i32);

impl Tausendstel {
    pub const NULL: Self = Self(0);

    pub const fn neu(tausendstel: i32) -> Self {
        Self(tausendstel)
    }

    /// Aus ganzen Einheiten: `21` wird zu 21,000.
    ///
    /// Saettigt statt umzulaufen. Ein umgelaufener Grenzwert waere aus einem
    /// grossen Wert ein kleiner geworden — die Art Fehler, die eine
    /// Sicherheitsregel gerade nicht machen darf.
    pub const fn aus_ganzen(einheiten: i32) -> Self {
        Self(einheiten.saturating_mul(1000))
    }

    pub const fn tausendstel(self) -> i32 {
        self.0
    }
}

/// Wert eines Datenpunkts.
///
/// Bewusst **nicht** `non_exhaustive`: eine dritte Art muss ueberall dort einen
/// Uebersetzungsfehler ausloesen, wo ueber einen Wert entschieden wird — allen
/// voran in der Sicherheitsschicht. Genau so ist [`Wert::Analog`] in Phase 5
/// hereingekommen, und jede Auswertestelle hat dabei einzeln entschieden,
/// statt von einem Sammelarm ueberdeckt zu werden.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wert {
    Digital(bool),
    /// Ein stufenloser Wert in Tausendsteln der Kanaleinheit.
    ///
    /// An einem **Ausgang** gilt er nie ungeprueft: die Sicherheitsschicht
    /// kappt ihn auf die eingetragenen Grenzen, und ohne eingetragene Grenzen
    /// nimmt ein Analogausgang gar keinen Wert an (Sicherheitsregel 5).
    Analog(Tausendstel),
}

/// Ein benannter Wert im Kern, zusammen mit seiner Herkunft.
///
/// Zusammengesetzte Sicht fuer Diagnose und Oberflaeche: Herkunft und Richtung
/// kommen aus der [`crate::zuordnung::Zuordnung`], der Wert aus dem
/// Zustandsabbild. Wird **ausserhalb** des Takts gebaut — sie allokiert.
///
/// `wert` ist `None`, solange die Quelle den Kanal noch nie gemeldet hat, also
/// vor dem ersten Buszyklus. Kein Wert ist nicht dasselbe wie `Digital(false)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Datenpunkt {
    pub id: DatenpunktId,
    pub wert: Option<Wert>,
    pub richtung: Leserichtung,
    pub quelle: QuellenId,
    pub adresse: Kanaladresse,
}
