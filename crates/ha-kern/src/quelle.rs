//! Das Trait, gegen das jeder Quellen-Adapter implementiert wird.
//!
//! Das Trait wohnt im Kern, die Implementierungen liegen in `ha-quellen`.
//! Dadurch zeigt die Abhaengigkeit von der Quelle zum Kern und nicht umgekehrt:
//! der Kern kennt EtherCAT nicht und muss fuer eine neue Quelle nicht angefasst
//! werden.

use std::error::Error;
use std::fmt;

use crate::datenpunkt::QuellenId;

/// Eine Datenquelle, die im Takt der Echtzeit-Welt bedient wird.
pub trait Quelle: Send {
    /// Kennung dieser Quelle, wie sie in Datenpunkten auftaucht.
    fn kennung(&self) -> QuellenId;

    /// Ein Buszyklus: anstehende Ausgaenge schreiben, Eingaenge einlesen.
    ///
    /// Wird aus dem Echtzeit-Thread gerufen und darf **niemals** blockieren —
    /// kein Warten auf Netz, Datenbank oder Datei.
    fn zyklus(&mut self) -> Result<(), QuellenFehler>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuellenFehler {
    /// Die Quelle ist (noch) nicht betriebsbereit.
    NichtVerbunden,
    /// Der Zyklus ist fehlgeschlagen.
    Zyklus(String),
    /// Die Quelle kann diesen Betriebsfall nicht bedienen.
    NichtUnterstuetzt(&'static str),
}

impl fmt::Display for QuellenFehler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NichtVerbunden => write!(f, "Quelle ist nicht verbunden"),
            Self::Zyklus(grund) => write!(f, "Buszyklus fehlgeschlagen: {grund}"),
            Self::NichtUnterstuetzt(was) => write!(f, "nicht unterstuetzt: {was}"),
        }
    }
}

impl Error for QuellenFehler {}
