//! EL2008 — 8 digitale Ausgaenge, 24 V, 0,5 A.
//!
//! Prozessabbild: 1 Byte Ausgang, kein Eingang. Kanal 1 liegt auf Bit 0,
//! Kanal 8 auf Bit 7.

use crate::beckhoff::{el_produkt_id, HERSTELLER, HERSTELLER_ID};
use crate::{Geraetekennung, Kanalbelegung, Klemmentreiber, Richtung};

pub struct El2008;

/// Die Ausfertigung, die in der Treiberliste steht.
pub const EL2008: El2008 = El2008;

const TYP: &str = "EL2008";
const PRODUKT_ID: u32 = el_produkt_id(2008);
const AUSGANGSBYTES: usize = 1;

/// Ausgeschrieben statt gerechnet: diese Tabelle laesst sich Zeile fuer Zeile
/// neben das Datenblatt legen. Das ist bei einer Hardware-Zuordnung mehr wert
/// als die vier gesparten Zeilen einer Schleife.
///
/// `rustfmt::skip`, weil rustfmt jede Zeile auf sechs aufbrechen wuerde — dann
/// waere es keine Tabelle mehr, sondern eine Wand.
#[rustfmt::skip]
const KANAELE: &[Kanalbelegung] = &[
    Kanalbelegung { nummer: 1, richtung: Richtung::Ausgang, byte: 0, bit: 0 },
    Kanalbelegung { nummer: 2, richtung: Richtung::Ausgang, byte: 0, bit: 1 },
    Kanalbelegung { nummer: 3, richtung: Richtung::Ausgang, byte: 0, bit: 2 },
    Kanalbelegung { nummer: 4, richtung: Richtung::Ausgang, byte: 0, bit: 3 },
    Kanalbelegung { nummer: 5, richtung: Richtung::Ausgang, byte: 0, bit: 4 },
    Kanalbelegung { nummer: 6, richtung: Richtung::Ausgang, byte: 0, bit: 5 },
    Kanalbelegung { nummer: 7, richtung: Richtung::Ausgang, byte: 0, bit: 6 },
    Kanalbelegung { nummer: 8, richtung: Richtung::Ausgang, byte: 0, bit: 7 },
];

impl Klemmentreiber for El2008 {
    fn hersteller(&self) -> &'static str {
        HERSTELLER
    }

    fn typ(&self) -> &'static str {
        TYP
    }

    /// Die Revision bleibt ausdruecklich unberuecksichtigt: eine neuere
    /// Ausfuehrung derselben Klemme hat dasselbe Prozessabbild, und eine
    /// Konfiguration darf nicht ungueltig werden, weil ein Ersatzteil aus
    /// einer juengeren Serie stammt.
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
        AUSGANGSBYTES
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn belegt_ein_ausgangsbyte_und_keinen_eingang() {
        assert_eq!(EL2008.eingangsbytes(), 0);
        assert_eq!(EL2008.ausgangsbytes(), 1);
        assert_eq!(EL2008.kanaele().len(), 8);
    }

    #[test]
    fn kanal_eins_liegt_auf_bit_null() {
        let kanal = EL2008.kanaele()[0];

        assert_eq!(kanal.nummer, 1);
        assert_eq!(kanal.richtung, Richtung::Ausgang);
        assert_eq!((kanal.byte, kanal.bit), (0, 0));
    }

    #[test]
    fn kanal_acht_liegt_auf_bit_sieben() {
        let kanal = EL2008.kanaele()[7];

        assert_eq!(kanal.nummer, 8);
        assert_eq!((kanal.byte, kanal.bit), (0, 7));
    }

    #[test]
    fn alle_kanaele_sind_ausgaenge() {
        assert!(EL2008
            .kanaele()
            .iter()
            .all(|kanal| kanal.richtung == Richtung::Ausgang));
    }

    #[test]
    fn erkennt_sich_an_der_produkt_id() {
        let passend = Geraetekennung {
            hersteller_id: HERSTELLER_ID,
            produkt_id: 0x07d8_3052,
            revision: 0,
        };
        assert!(EL2008.erkennt(passend));

        // Andere Revision, dieselbe Klemme.
        assert!(EL2008.erkennt(Geraetekennung {
            revision: 17,
            ..passend
        }));

        // Richtiger Hersteller, andere Klemme.
        assert!(!EL2008.erkennt(Geraetekennung {
            produkt_id: 0x0711_3052,
            ..passend
        }));

        // Dieselbe Produkt-Id bei einem anderen Hersteller.
        assert!(!EL2008.erkennt(Geraetekennung {
            hersteller_id: 0x0000_0021,
            ..passend
        }));
    }
}
