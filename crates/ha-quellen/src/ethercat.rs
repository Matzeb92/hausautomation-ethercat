//! EtherCAT-Adapter.
//!
//! Noch ohne Anbindung: `ethercrab`, Bus-Scan und Prozessabbild kommen mit der
//! naechsten Aufgabe. Bis dahin meldet der Zyklus einen typisierten Fehler,
//! statt einen Betrieb vorzutaeuschen, den es nicht gibt.

use ha_kern::datenpunkt::{Kanaladresse, QuellenId, Wert};
use ha_kern::quelle::{Kanalfund, Quelle, QuellenFehler, Quellenzustand};

/// Einheitlicher Hinweis, solange die Anbindung fehlt.
const NOCH_NICHT: QuellenFehler = QuellenFehler::NichtUnterstuetzt(
    "EtherCAT-Anbindung ist noch nicht gebaut — bis dahin mit --mock starten",
);

#[derive(Debug)]
pub struct EtherCatQuelle {
    kennung: QuellenId,
    schnittstelle: String,
}

impl EtherCatQuelle {
    /// `schnittstelle` ist der Name des Netzwerk-Interfaces, z. B. `eth0`.
    pub fn neu(kennung: impl Into<String>, schnittstelle: impl Into<String>) -> Self {
        Self {
            kennung: QuellenId::neu(kennung),
            schnittstelle: schnittstelle.into(),
        }
    }

    pub fn schnittstelle(&self) -> &str {
        &self.schnittstelle
    }
}

impl Quelle for EtherCatQuelle {
    fn kennung(&self) -> QuellenId {
        self.kennung.clone()
    }

    fn zustand(&self) -> Quellenzustand {
        Quellenzustand::Gestoert(NOCH_NICHT)
    }

    fn scannen(&mut self) -> Result<Vec<Kanalfund>, QuellenFehler> {
        Err(NOCH_NICHT)
    }

    fn schreiben(&mut self, _kanal: &Kanaladresse, _wert: Wert) -> Result<(), QuellenFehler> {
        Err(NOCH_NICHT)
    }

    fn lesen(&self, _kanal: &Kanaladresse) -> Option<Wert> {
        None
    }

    fn zyklus(&mut self) -> Result<(), QuellenFehler> {
        Err(NOCH_NICHT)
    }
}
