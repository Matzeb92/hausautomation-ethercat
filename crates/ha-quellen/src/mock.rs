//! Simulierter Bus fuer Entwicklung und Tests.
//!
//! Zweck: Frontend-Entwicklung ohne Schaltschrank und automatisierte Tests der
//! Fachlogik und der Sicherheitsregeln. Der Ausbau (frei definierbare
//! Klemmenbestueckung, ausloesbare Eingaenge, simulierte Fahrzeiten,
//! nachgestellte Fehlerfaelle) folgt mit dem Bus-Scan.

use ha_kern::datenpunkt::QuellenId;
use ha_kern::quelle::{Quelle, QuellenFehler};

#[derive(Debug)]
pub struct MockQuelle {
    kennung: QuellenId,
    zyklen: u64,
}

impl MockQuelle {
    pub fn neu(kennung: impl Into<String>) -> Self {
        Self {
            kennung: QuellenId::neu(kennung),
            zyklen: 0,
        }
    }

    /// Anzahl gelaufener Zyklen — fuer Tests und Diagnose.
    pub fn zyklen(&self) -> u64 {
        self.zyklen
    }
}

impl Default for MockQuelle {
    fn default() -> Self {
        Self::neu("mock")
    }
}

impl Quelle for MockQuelle {
    fn kennung(&self) -> QuellenId {
        self.kennung.clone()
    }

    fn zyklus(&mut self) -> Result<(), QuellenFehler> {
        self.zyklen = self.zyklen.saturating_add(1);
        Ok(())
    }
}
