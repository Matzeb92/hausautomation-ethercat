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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Datenpunkt {
    pub id: DatenpunktId,
    pub wert: Wert,
    pub quelle: QuellenId,
}
