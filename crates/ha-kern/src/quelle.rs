//! Das Trait, gegen das jeder Quellen-Adapter implementiert wird.
//!
//! Das Trait wohnt im Kern, die Implementierungen liegen in `ha-quellen`.
//! Dadurch zeigt die Abhaengigkeit von der Quelle zum Kern und nicht umgekehrt:
//! der Kern kennt EtherCAT nicht und muss fuer eine neue Quelle nicht angefasst
//! werden.

use std::error::Error;
use std::fmt;

use crate::datenpunkt::{Kanaladresse, Leserichtung, QuellenId, Wert};

/// Was der Scan ueber eine gefundene Klemme berichtet.
///
/// Reine Anzeigedaten fuer die Diagnoseansicht. Der Kern wertet nichts davon
/// aus — er weiss nicht, was ein "EL2008" ist, und soll es nicht wissen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Klemmenangabe {
    /// Stellung im Strang, wie sie der Nutzer im Schaltschrank abzaehlt.
    pub position: u16,
    pub hersteller: String,
    pub typ: String,
    pub revision: u32,
}

/// Ein beim Scan gefundener Kanal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kanalfund {
    pub adresse: Kanaladresse,
    pub richtung: Leserichtung,
    /// Klemme, an der der Kanal sitzt.
    pub klemme: Klemmenangabe,
    /// Nummer des Kanals innerhalb seiner Klemme, ab 1 — so, wie sie auf der
    /// Klemme aufgedruckt ist. Nur zur Anzeige; die Bitrechnung im Adapter
    /// bleibt davon unberuehrt.
    pub kanal: u16,
}

/// Betriebszustand einer Quelle. Fuer Diagnose und Oberflaeche.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Quellenzustand {
    /// Noch nicht gescannt — was am Bus haengt, ist unbekannt.
    Unbekannt,
    /// Gescannt und betriebsbereit.
    Bereit,
    Gestoert(QuellenFehler),
}

/// Eine Datenquelle, die im Takt der Echtzeit-Welt bedient wird.
pub trait Quelle: Send {
    /// Kennung dieser Quelle, wie sie in Datenpunkten auftaucht.
    fn kennung(&self) -> QuellenId;

    /// Betriebszustand. Wird aus der Bedien-Welt gerufen, nicht im Takt.
    fn zustand(&self) -> Quellenzustand;

    /// Sucht, was an dieser Quelle haengt.
    ///
    /// Laeuft **ausserhalb** des Takts — beim Start und wenn der Nutzer den
    /// Scan in der Oberflaeche anstoesst. Darf allokieren und dauern.
    fn scannen(&mut self) -> Result<Vec<Kanalfund>, QuellenFehler>;

    /// Legt einen Wert ins Ausgangsabbild der Quelle.
    ///
    /// Wird im Takt gerufen und wartet nicht auf den Bus: der Wert geht in das
    /// Abbild, uebertragen wird es beim naechsten [`Quelle::zyklus`].
    fn schreiben(&mut self, kanal: &Kanaladresse, wert: Wert) -> Result<(), QuellenFehler>;

    /// Liest einen Wert aus dem zuletzt eingelesenen Abbild.
    ///
    /// Wird im Takt gerufen und wartet nicht auf den Bus. `None` heisst: dieser
    /// Kanal ist der Quelle unbekannt oder hat noch nie einen Wert geliefert.
    fn lesen(&self, kanal: &Kanaladresse) -> Option<Wert>;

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
    /// Zu dieser Adresse gehoert an dieser Quelle kein Kanal. Kein Betriebs-,
    /// sondern ein Zuordnungsfehler: die Konfiguration passt nicht zu dem, was
    /// der Scan gefunden hat.
    UnbekannterKanal(Kanaladresse),
    /// Die angegebene Schnittstelle gibt es nicht. Der Text nennt die
    /// vorhandenen.
    SchnittstelleFehlt(String),
    /// Dem Prozess fehlen Rechte. Der Text sagt, welche und wie man sie gibt.
    ///
    /// Eigene Variante, weil fehlende Rechte sich auf der untersten Ebene als
    /// etwas voellig anderes aeussern — meist als "kein Interface gefunden".
    /// Diese Verwechslung kostet Stunden, und genau davor soll der Typ hier
    /// schuetzen.
    RechteFehlen(String),
}

impl fmt::Display for QuellenFehler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NichtVerbunden => write!(f, "Quelle ist nicht verbunden"),
            Self::Zyklus(grund) => write!(f, "Buszyklus fehlgeschlagen: {grund}"),
            Self::NichtUnterstuetzt(was) => write!(f, "nicht unterstuetzt: {was}"),
            Self::UnbekannterKanal(adresse) => write!(f, "unbekannter Kanal: {adresse}"),
            Self::SchnittstelleFehlt(text) => write!(f, "{text}"),
            Self::RechteFehlen(text) => write!(f, "{text}"),
        }
    }
}

impl Error for QuellenFehler {}
