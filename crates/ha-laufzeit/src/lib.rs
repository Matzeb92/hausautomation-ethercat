//! Echtzeit-Welt: der getaktete Buszyklus.
//!
//! Eigenes Crate, damit der Zyklus ohne Hardware und ohne `ha-dienst` testbar
//! ist — `ha-dienst` verdrahtet nur, hier liegt das Verhalten. Der Zyklus kennt
//! ausschliesslich `dyn Quelle` und nie einen konkreten Adapter; im Test tritt
//! eine beliebige Attrappe an die Stelle des Busses.
//!
//! Der Zyklus darf **niemals** blockieren: kein Warten auf HTTP, keine
//! Datenbank, keine Datei, kein Logging im Takt. Faellt er laenger als etwa
//! 100 ms aus, schalten die Klemmen per Watchdog im ganzen Haus ab.

use std::error::Error;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use ha_kern::befehl::Empfaenger;
use ha_kern::quelle::{Quelle, QuellenFehler};
use ha_kern::zustandsabbild::Zustandsabbild;
use ha_sicherheit::{Sicherheitsfehler, Sicherheitsschicht};

/// Ein Buszyklus mit allem, was er dafuer besitzt.
///
/// Der Zyklus haelt das Original des Zustandsabbilds. Nach aussen gibt er es
/// nur lesend heraus.
pub struct Zyklus {
    quelle: Box<dyn Quelle>,
    sicherheit: Sicherheitsschicht,
    abbild: Zustandsabbild,
    befehle: Empfaenger,
}

impl Zyklus {
    pub fn neu(
        quelle: Box<dyn Quelle>,
        sicherheit: Sicherheitsschicht,
        abbild: Zustandsabbild,
        befehle: Empfaenger,
    ) -> Self {
        Self {
            quelle,
            sicherheit,
            abbild,
            befehle,
        }
    }

    /// Ein einzelner Takt: alle wartenden Befehle durch die Sicherheitsschicht
    /// schicken, danach das Prozessabbild mit der Quelle tauschen.
    ///
    /// Blockiert nicht. Ist die Befehlsqueue leer, laeuft der Takt trotzdem.
    pub fn schritt(&mut self) -> Result<(), LaufzeitFehler> {
        while let Some(befehl) = self.befehle.abholen() {
            self.sicherheit.anwenden(&mut self.abbild, befehl)?;
        }
        self.quelle.zyklus()?;
        Ok(())
    }

    /// Laeuft im festen Takt, solange `weiterlaufen` gesetzt ist.
    ///
    /// Bricht beim ersten Fehler ab — der Aufrufer entscheidet, ob das Haus in
    /// den Watchdog laufen soll oder ob neu verbunden wird.
    pub fn laufen(
        &mut self,
        takt: Duration,
        weiterlaufen: &AtomicBool,
    ) -> Result<(), LaufzeitFehler> {
        while weiterlaufen.load(Ordering::Relaxed) {
            self.schritt()?;
            thread::sleep(takt);
        }
        Ok(())
    }

    /// Lesender Blick auf das Zustandsabbild.
    pub fn abbild(&self) -> &Zustandsabbild {
        &self.abbild
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaufzeitFehler {
    Quelle(QuellenFehler),
    Sicherheit(Sicherheitsfehler),
}

impl fmt::Display for LaufzeitFehler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Quelle(fehler) => write!(f, "{fehler}"),
            Self::Sicherheit(fehler) => write!(f, "{fehler}"),
        }
    }
}

impl Error for LaufzeitFehler {}

impl From<QuellenFehler> for LaufzeitFehler {
    fn from(fehler: QuellenFehler) -> Self {
        Self::Quelle(fehler)
    }
}

impl From<Sicherheitsfehler> for LaufzeitFehler {
    fn from(fehler: Sicherheitsfehler) -> Self {
        Self::Sicherheit(fehler)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use ha_kern::befehl::{befehlsqueue, Befehl};
    use ha_kern::datenpunkt::{DatenpunktId, QuellenId, Wert};
    use ha_kern::zustandsabbild::kern_starten;

    /// Attrappe an der Stelle des Busses — zeigt, dass der Zyklus ohne
    /// Hardware und ohne `ha-quellen` testbar ist.
    #[derive(Default)]
    struct ZaehlQuelle {
        zyklen: u64,
    }

    impl Quelle for ZaehlQuelle {
        fn kennung(&self) -> QuellenId {
            QuellenId::neu("test")
        }

        fn zyklus(&mut self) -> Result<(), QuellenFehler> {
            self.zyklen += 1;
            Ok(())
        }
    }

    fn zyklus_bauen() -> (Zyklus, ha_kern::befehl::Absender) {
        let (abbild, recht) = kern_starten();
        let (absender, empfaenger) = befehlsqueue();
        let zyklus = Zyklus::neu(
            Box::<ZaehlQuelle>::default(),
            Sicherheitsschicht::neu(recht),
            abbild,
            empfaenger,
        );
        (zyklus, absender)
    }

    #[test]
    fn befehl_landet_ueber_die_sicherheitsschicht_im_abbild() {
        let (mut zyklus, absender) = zyklus_bauen();
        let id = DatenpunktId::neu("licht.kueche");

        assert_eq!(
            absender.senden(Befehl::Schalten {
                datenpunkt: id.clone(),
                wert: Wert::Digital(true),
            }),
            Ok(())
        );

        assert_eq!(zyklus.schritt(), Ok(()));
        assert_eq!(zyklus.abbild().lesen(&id), Some(Wert::Digital(true)));
    }

    #[test]
    fn leerer_takt_laeuft_durch() {
        let (mut zyklus, _absender) = zyklus_bauen();

        assert_eq!(zyklus.schritt(), Ok(()));
        assert_eq!(zyklus.abbild().anzahl(), 0);
    }

    #[test]
    fn laufen_endet_wenn_das_signal_faellt() {
        let (mut zyklus, _absender) = zyklus_bauen();
        let weiterlaufen = AtomicBool::new(false);

        assert_eq!(
            zyklus.laufen(Duration::from_millis(5), &weiterlaufen),
            Ok(())
        );
    }
}
