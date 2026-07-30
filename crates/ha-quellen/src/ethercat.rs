//! EtherCAT-Adapter.
//!
//! Noch ohne Anbindung: `ethercrab`, Bus-Scan und Prozessabbild kommen mit der
//! naechsten Aufgabe. Bis dahin meldet der Zyklus einen typisierten Fehler,
//! statt einen Betrieb vorzutaeuschen, den es nicht gibt.

use ha_kern::datenpunkt::QuellenId;
use ha_kern::quelle::{Quelle, QuellenFehler};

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

    fn zyklus(&mut self) -> Result<(), QuellenFehler> {
        Err(QuellenFehler::NichtUnterstuetzt(
            "EtherCAT-Anbindung ist noch nicht gebaut — bis dahin mit --mock starten",
        ))
    }
}
