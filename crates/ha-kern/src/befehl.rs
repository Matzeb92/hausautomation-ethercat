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
/// Phase 1 kennt das Schalten eines digitalen Ausgangs auf einen festen Wert
/// und das Umschalten. Fahrbefehle fuer Rollladen kommen in Phase 2 als weitere
/// Varianten dazu.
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
    /// Kehrt den Sollwert eines Ausgangs um.
    ///
    /// # Warum das eine eigene Variante ist und kein `Schalten` mit
    /// ausgerechnetem Wert
    ///
    /// Ein Wandschalter kennt keinen Zielzustand, er kennt nur „das Gegenteil
    /// von jetzt". Wer das Gegenteil beim **Erzeugen** des Befehls ausrechnet,
    /// rechnet gegen einen Sollzustand, der beim **Anwenden** schon ein anderer
    /// sein kann — dazwischen liegen die Befehlsqueue und alles, was sonst noch
    /// darin steht. Zwei Bedienstellen, die im selben Moment umschalten,
    /// heben sich dann gegenseitig auf, statt sich zu folgen.
    ///
    /// Als eigene Variante loest die Sicherheitsschicht das Umschalten in dem
    /// Augenblick auf, in dem sie es anwendet — in der Reihenfolge der Queue,
    /// dort wo der Sollzustand ohnehin liegt. Die Verknuepfungsauswertung muss
    /// den Sollzustand dafuer gar nicht sehen.
    Umschalten { datenpunkt: DatenpunktId },
}

impl Befehl {
    /// Der Datenpunkt, auf den dieser Befehl wirkt.
    ///
    /// Jeder Befehl hat genau einen — auch der Fahrbefehl ab Phase 2, der zwei
    /// Ausgaenge bewegt, gilt einem Geraet. Wer das aendert, merkt es hier.
    pub fn datenpunkt(&self) -> &DatenpunktId {
        match self {
            Self::Schalten { datenpunkt, .. } | Self::Umschalten { datenpunkt } => datenpunkt,
        }
    }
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
