//! Befehlsqueue: der einzige Weg von der Bedien-Welt in die Echtzeit-Welt.
//!
//! Der Echtzeit-Thread holt Befehle ab, ohne zu warten. Bleibt die Queue leer,
//! laeuft der Zyklus weiter — er blockiert nie auf der Bedien-Welt.

use std::error::Error;
use std::fmt;
use std::sync::mpsc::{self, Receiver, Sender};

use crate::datenpunkt::{DatenpunktId, Wert};

/// Ein Befehl aus der Bedien-Welt.
///
/// Phase 1 kennt nur das Schalten eines digitalen Ausgangs. Fahrbefehle fuer
/// Rollladen kommen in Phase 2 als weitere Varianten dazu.
///
/// Bewusst **nicht** `non_exhaustive`: eine neue Variante soll die
/// Sicherheitsschicht zum Uebersetzungsfehler bringen, damit niemand einen
/// neuen Befehlstyp einfuehrt, ohne dort zu entscheiden, was ihn begrenzt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Befehl {
    Schalten {
        datenpunkt: DatenpunktId,
        wert: Wert,
    },
}

/// Sendeseite der Queue. Klonbar — jede Bedienstelle bekommt eine Abschrift.
#[derive(Debug, Clone)]
pub struct Absender(Sender<Befehl>);

/// Empfangsseite der Queue. Genau eine, im Echtzeit-Thread.
#[derive(Debug)]
pub struct Empfaenger(Receiver<Befehl>);

pub fn befehlsqueue() -> (Absender, Empfaenger) {
    let (sender, receiver) = mpsc::channel();
    (Absender(sender), Empfaenger(receiver))
}

impl Absender {
    pub fn senden(&self, befehl: Befehl) -> Result<(), BefehlFehler> {
        self.0
            .send(befehl)
            .map_err(|_| BefehlFehler::EmpfaengerFort)
    }
}

impl Empfaenger {
    /// Holt den naechsten Befehl, ohne zu warten. `None` heisst: nichts da —
    /// egal ob die Queue leer ist oder kein Absender mehr lebt. Der Takt laeuft
    /// in beiden Faellen weiter.
    pub fn abholen(&self) -> Option<Befehl> {
        self.0.try_recv().ok()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BefehlFehler {
    /// Die Echtzeit-Welt nimmt keine Befehle mehr entgegen.
    EmpfaengerFort,
}

impl fmt::Display for BefehlFehler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmpfaengerFort => write!(f, "Echtzeit-Welt nimmt keine Befehle mehr entgegen"),
        }
    }
}

impl Error for BefehlFehler {}
