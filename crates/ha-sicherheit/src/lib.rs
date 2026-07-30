//! Sicherheitsschicht — hier kommt nichts vorbei.
//!
//! Dieses Crate haelt als einziges das `Schreibrecht` aus `ha-kern` und ist
//! damit der einzige Weg, das Zustandsabbild zu veraendern. Jeder Befehl
//! durchlaeuft [`Sicherheitsschicht::anwenden`], gleich ob er vom Touch-Panel,
//! aus der Diagnose, aus einer Szene, einem Zeitplan oder der API stammt.

use std::error::Error;
use std::fmt;

use ha_kern::befehl::Befehl;
use ha_kern::zustandsabbild::{Schreibrecht, Zustandsabbild};

/// Traegerin des Schreibrechts.
#[derive(Debug)]
pub struct Sicherheitsschicht {
    recht: Schreibrecht,
}

impl Sicherheitsschicht {
    /// Nimmt das Schreibrecht per Wert entgegen. Danach besitzt es niemand
    /// sonst mehr — `Schreibrecht` ist nicht klonbar.
    pub fn neu(recht: Schreibrecht) -> Self {
        Self { recht }
    }

    /// Prueft einen Befehl und schreibt ihn ins Zustandsabbild.
    ///
    /// Phase 1 prueft noch nichts: es gibt ausschliesslich einzelne digitale
    /// Ausgaenge ohne Gegenlaeufigkeit. Ab Phase 2 werden hier erzwungen —
    /// und nirgendwo sonst:
    ///
    /// - Richtungsverriegelung gegenlaeufiger Ausgaenge
    /// - Umschaltpause von mindestens 500 ms vor Richtungswechsel
    /// - Laufzeitbegrenzung je Fahrbewegung
    /// - Grenzwerte bei Analogausgaengen (Phase 5)
    pub fn anwenden(
        &mut self,
        abbild: &mut Zustandsabbild,
        befehl: Befehl,
    ) -> Result<(), Sicherheitsfehler> {
        match befehl {
            Befehl::Schalten { datenpunkt, wert } => {
                abbild.schreiben(&mut self.recht, datenpunkt, wert);
                Ok(())
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sicherheitsfehler {
    /// Der Befehl wurde von einer Sicherheitsregel abgelehnt.
    Abgelehnt(&'static str),
}

impl fmt::Display for Sicherheitsfehler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Abgelehnt(grund) => write!(f, "Befehl abgelehnt: {grund}"),
        }
    }
}

impl Error for Sicherheitsfehler {}
