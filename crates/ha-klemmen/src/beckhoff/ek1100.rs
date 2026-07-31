//! EK1100 — Buskoppler, Uebergang von Ethernet auf den E-Bus.
//!
//! Kein Kanal, kein Byte Prozessdaten. Trotzdem ein vollwertiger Treiber und
//! kein Sonderfall: der Koppler ist ein Geraet am Bus, belegt eine Position im
//! Strang und muss beim Scan mitgezaehlt werden. Wuerde er uebersprungen,
//! verschoeben sich die Positionen aller Klemmen dahinter — und damit ihre
//! Adressen, die in der Konfiguration stehen.
//!
//! Dass er null Byte belegt, ist deshalb kein Grund ihn wegzulassen, sondern
//! genau das, was der Treiber aussagt.

use crate::beckhoff::{ek_produkt_id, HERSTELLER, HERSTELLER_ID};
use crate::{Geraetekennung, Kanalbelegung, Klemmentreiber};

pub struct Ek1100;

/// Die Ausfertigung, die in der Treiberliste steht.
pub const EK1100: Ek1100 = Ek1100;

const TYP: &str = "EK1100";
const PRODUKT_ID: u32 = ek_produkt_id(1100);

/// Leer, und das ist die Aussage.
const KANAELE: &[Kanalbelegung] = &[];

impl Klemmentreiber for Ek1100 {
    fn hersteller(&self) -> &'static str {
        HERSTELLER
    }

    fn typ(&self) -> &'static str {
        TYP
    }

    fn erkennt(&self, kennung: Geraetekennung) -> bool {
        kennung.hersteller_id == HERSTELLER_ID && kennung.produkt_id == PRODUKT_ID
    }

    fn kanaele(&self) -> &'static [Kanalbelegung] {
        KANAELE
    }

    fn eingangsbytes(&self) -> usize {
        0
    }

    fn ausgangsbytes(&self) -> usize {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn belegt_keine_prozessdaten() {
        assert_eq!(EK1100.eingangsbytes(), 0);
        assert_eq!(EK1100.ausgangsbytes(), 0);
        assert!(EK1100.kanaele().is_empty());
    }

    #[test]
    fn ist_trotzdem_ein_bekanntes_geraet() {
        let kennung = Geraetekennung {
            hersteller_id: HERSTELLER_ID,
            produkt_id: 0x044c_2c52,
            revision: 0,
        };

        assert!(EK1100.erkennt(kennung));
        assert_eq!(
            crate::treiber_fuer(kennung).map(|t| t.typ()),
            Some("EK1100")
        );
    }
}
