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

/// Wert eines Datenpunkts.
///
/// Phase 1 kennt nur digitale Werte. Analoge Werte kommen in Phase 5 als
/// weitere Variante dazu.
///
/// Bewusst **nicht** `non_exhaustive`: kommt `Analog` dazu, sollen alle
/// Stellen brechen, die den Wert auswerten — allen voran die
/// Sicherheitsschicht, die dann Grenzwerte erzwingen muss.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wert {
    Digital(bool),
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
