//! EL1008 — 8 digitale Eingaenge, 24 V.
//!
//! Prozessabbild: 1 Byte Eingang, kein Ausgang. Kanal 1 liegt auf Bit 0,
//! Kanal 8 auf Bit 7.
//!
//! Die kleine Schwester der EL1809: dieselbe Bitfolge, aber nur ein Byte und
//! damit kein Bytewechsel.

use crate::beckhoff::{el_produkt_id, HERSTELLER, HERSTELLER_ID};
use crate::{Geraetekennung, Kanalbelegung, Klemmentreiber, Richtung};

pub struct El1008;

/// Die Ausfertigung, die in der Treiberliste steht.
pub const EL1008: El1008 = El1008;

const TYP: &str = "EL1008";
const PRODUKT_ID: u32 = el_produkt_id(1008);
const EINGANGSBYTES: usize = 1;

/// Ausgeschrieben statt gerechnet: diese Tabelle laesst sich Zeile fuer Zeile
/// neben das Datenblatt legen.
///
/// `rustfmt::skip`, damit die Tabelle eine Tabelle bleibt.
#[rustfmt::skip]
const KANAELE: &[Kanalbelegung] = &[
    Kanalbelegung { nummer: 1, richtung: Richtung::Eingang, byte: 0, bit: 0 },
    Kanalbelegung { nummer: 2, richtung: Richtung::Eingang, byte: 0, bit: 1 },
    Kanalbelegung { nummer: 3, richtung: Richtung::Eingang, byte: 0, bit: 2 },
    Kanalbelegung { nummer: 4, richtung: Richtung::Eingang, byte: 0, bit: 3 },
    Kanalbelegung { nummer: 5, richtung: Richtung::Eingang, byte: 0, bit: 4 },
    Kanalbelegung { nummer: 6, richtung: Richtung::Eingang, byte: 0, bit: 5 },
    Kanalbelegung { nummer: 7, richtung: Richtung::Eingang, byte: 0, bit: 6 },
    Kanalbelegung { nummer: 8, richtung: Richtung::Eingang, byte: 0, bit: 7 },
];

impl Klemmentreiber for El1008 {
    fn hersteller(&self) -> &'static str {
        HERSTELLER
    }

    fn typ(&self) -> &'static str {
        TYP
    }

    /// Revision bleibt unberuecksichtigt — siehe EL2008.
    fn erkennt(&self, kennung: Geraetekennung) -> bool {
        kennung.hersteller_id == HERSTELLER_ID && kennung.produkt_id == PRODUKT_ID
    }

    fn kanaele(&self) -> &'static [Kanalbelegung] {
        KANAELE
    }

    fn eingangsbytes(&self) -> usize {
        EINGANGSBYTES
    }

    fn ausgangsbytes(&self) -> usize {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn belegt_ein_eingangsbyte_und_keinen_ausgang() {
        assert_eq!(EL1008.eingangsbytes(), 1);
        assert_eq!(EL1008.ausgangsbytes(), 0);
        assert_eq!(EL1008.kanaele().len(), 8);
    }

    #[test]
    fn kanal_eins_liegt_auf_bit_null() {
        let kanal = EL1008.kanaele()[0];

        assert_eq!(kanal.nummer, 1);
        assert_eq!(kanal.richtung, Richtung::Eingang);
        assert_eq!((kanal.byte, kanal.bit), (0, 0));
    }

    #[test]
    fn kanal_acht_liegt_auf_bit_sieben() {
        let kanal = EL1008.kanaele()[7];

        assert_eq!(kanal.nummer, 8);
        assert_eq!((kanal.byte, kanal.bit), (0, 7));
    }

    #[test]
    fn alle_kanaele_sind_eingaenge() {
        assert!(EL1008
            .kanaele()
            .iter()
            .all(|kanal| kanal.richtung == Richtung::Eingang));
    }

    /// Die Verwechslung, die im Schaltschrank teuer waere: EL1008 und EL2008
    /// haben dieselbe Kanalzahl und dieselbe Bitfolge, aber die eine liest und
    /// die andere schaltet. Ihre Produkt-Ids unterscheiden sich, und keiner der
    /// beiden Treiber darf sich fuer die andere Klemme zustaendig fuehlen.
    #[test]
    fn erkennt_sich_an_der_produkt_id() {
        assert!(EL1008.erkennt(Geraetekennung {
            hersteller_id: HERSTELLER_ID,
            produkt_id: 0x03f0_3052,
            revision: 0,
        }));
        assert!(!EL1008.erkennt(Geraetekennung {
            hersteller_id: HERSTELLER_ID,
            produkt_id: 0x07d8_3052,
            revision: 0,
        }));
        assert!(!EL1008.erkennt(Geraetekennung {
            hersteller_id: HERSTELLER_ID,
            produkt_id: 0x0711_3052,
            revision: 0,
        }));
    }
}
