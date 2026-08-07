//! Befehlsqueue: der einzige Weg von der Bedien-Welt in die Echtzeit-Welt.
//!
//! Der Echtzeit-Thread holt Befehle ab, ohne zu warten. Bleibt die Queue leer,
//! laeuft der Zyklus weiter — er blockiert nie auf der Bedien-Welt.

use std::error::Error;
use std::fmt;
use std::sync::mpsc::{self, Receiver, Sender};

use crate::datenpunkt::{DatenpunktId, Wert};

/// Was ein Fahrbefehl von einem gegenlaeufigen Paar will.
///
/// Bewusst **nicht** `non_exhaustive`, aus demselben Grund wie [`Befehl`]: eine
/// vierte Moeglichkeit muss in der Sicherheitsschicht einen
/// Uebersetzungsfehler ausloesen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fahrt {
    Auf,
    Ab,
    /// Beide Ausgaenge aus. Das ist kein Zielzustand, sondern das Ende jeder
    /// Bewegung — die Taste losgelassen, der Finger vom Schieber.
    Halt,
}

impl Fahrt {
    /// Die Richtung, in die Strom fliessen soll. `None` heisst Halt.
    pub fn richtung(self) -> Option<Fahrtrichtung> {
        match self {
            Self::Auf => Some(Fahrtrichtung::Auf),
            Self::Ab => Some(Fahrtrichtung::Ab),
            Self::Halt => None,
        }
    }

    /// Deutet den Wortlaut, mit dem die Bedien-Welt eine Fahrt anfordert.
    ///
    /// Hier und nicht in `ha-api`, wie [`Eingangsart::aus_text`]: der Wortlaut
    /// gehoert zum Befehl, und wer eine vierte Moeglichkeit einfuehrt, soll sie
    /// an derselben Stelle benennen muessen, an der er sie erfindet.
    ///
    /// [`Eingangsart::aus_text`]: crate::verknuepfung::Eingangsart::aus_text
    pub fn aus_text(text: &str) -> Option<Self> {
        match text {
            "auf" => Some(Self::Auf),
            "ab" => Some(Self::Ab),
            "halt" => Some(Self::Halt),
            _ => None,
        }
    }
}

/// Eine der beiden Richtungen eines gegenlaeufigen Paares.
///
/// Getrennt von [`Fahrt`], weil hier genau die Faelle stehen, in denen wirklich
/// ein Ausgang bestromt wird. Ein Zustand „faehrt gerade nach Halt" laesst sich
/// damit gar nicht erst hinschreiben.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Fahrtrichtung {
    Auf,
    Ab,
}

/// Ein Befehl aus der Bedien-Welt.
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
    /// Bewegt ein gegenlaeufiges Paar — Rollladen, Markise, Tor.
    ///
    /// # Warum `datenpunkt` das Paar benennt und nicht die Richtung
    ///
    /// Ein Fahrbefehl wirkt auf **zwei** Ausgaenge, aber nie auf beide
    /// zugleich; welcher davon Strom bekommt, sagt `fahrt`. Der Datenpunkt
    /// benennt deshalb das Paar, nicht den Kanal: die Sicherheitsschicht
    /// schlaegt damit ihr Paar nach und nimmt jeden seiner beiden Datenpunkte
    /// als Kennung an. `Fahrt::Halt` braucht so keinen Sonderweg — es ist
    /// derselbe Befehl an dasselbe Paar.
    ///
    /// **Die Richtung hier festzulegen ist nicht dasselbe wie ein `Schalten`
    /// auf den Richtungsausgang.** Genau darin liegt die Verriegelung: den
    /// einzelnen Ausgang eines Paares kann niemand mehr schalten, weder vom
    /// Panel noch ueber eine Verknuepfung. Die Sicherheitsschicht weist das ab.
    Fahren {
        datenpunkt: DatenpunktId,
        fahrt: Fahrt,
    },
}

impl Befehl {
    /// Der Datenpunkt, auf den dieser Befehl wirkt.
    ///
    /// Jeder Befehl hat genau einen — auch der Fahrbefehl, der zwei Ausgaenge
    /// bewegt, gilt einem Geraet. Wer das aendert, merkt es hier.
    pub fn datenpunkt(&self) -> &DatenpunktId {
        match self {
            Self::Schalten { datenpunkt, .. }
            | Self::Umschalten { datenpunkt }
            | Self::Fahren { datenpunkt, .. } => datenpunkt,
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
