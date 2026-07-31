//! EL1809 — 16 digitale Eingaenge, 24 V.
//!
//! Prozessabbild: 2 Byte Eingang, kein Ausgang. Kanal 1 bis 8 liegen im ersten
//! Byte auf Bit 0 bis 7, Kanal 9 bis 16 im zweiten Byte, wieder ab Bit 0.

use crate::beckhoff::{el_produkt_id, HERSTELLER, HERSTELLER_ID};
use crate::{Geraetekennung, Kanalbelegung, Klemmentreiber, Richtung};

pub struct El1809;

/// Die Ausfertigung, die in der Treiberliste steht.
pub const EL1809: El1809 = El1809;

const TYP: &str = "EL1809";
const PRODUKT_ID: u32 = el_produkt_id(1809);
const EINGANGSBYTES: usize = 2;

/// Ausgeschrieben statt gerechnet. Der Sprung von Kanal 8 auf Kanal 9 ist der
/// Bytewechsel — die Stelle, an der eine Schleife sich vertut und eine
/// Tabelle es zeigt.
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
    Kanalbelegung { nummer: 9, richtung: Richtung::Eingang, byte: 1, bit: 0 },
    Kanalbelegung { nummer: 10, richtung: Richtung::Eingang, byte: 1, bit: 1 },
    Kanalbelegung { nummer: 11, richtung: Richtung::Eingang, byte: 1, bit: 2 },
    Kanalbelegung { nummer: 12, richtung: Richtung::Eingang, byte: 1, bit: 3 },
    Kanalbelegung { nummer: 13, richtung: Richtung::Eingang, byte: 1, bit: 4 },
    Kanalbelegung { nummer: 14, richtung: Richtung::Eingang, byte: 1, bit: 5 },
    Kanalbelegung { nummer: 15, richtung: Richtung::Eingang, byte: 1, bit: 6 },
    Kanalbelegung { nummer: 16, richtung: Richtung::Eingang, byte: 1, bit: 7 },
];

impl Klemmentreiber for El1809 {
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
    fn belegt_zwei_eingangsbytes_und_keinen_ausgang() {
        assert_eq!(EL1809.eingangsbytes(), 2);
        assert_eq!(EL1809.ausgangsbytes(), 0);
        assert_eq!(EL1809.kanaele().len(), 16);
    }

    #[test]
    fn kanal_eins_liegt_im_ersten_byte_auf_bit_null() {
        let kanal = EL1809.kanaele()[0];

        assert_eq!(kanal.nummer, 1);
        assert_eq!(kanal.richtung, Richtung::Eingang);
        assert_eq!((kanal.byte, kanal.bit), (0, 0));
    }

    #[test]
    fn kanal_acht_ist_das_letzte_im_ersten_byte() {
        let kanal = EL1809.kanaele()[7];

        assert_eq!(kanal.nummer, 8);
        assert_eq!((kanal.byte, kanal.bit), (0, 7));
    }

    /// Der Bytewechsel: Kanal 9 faengt im zweiten Byte wieder bei Bit 0 an.
    #[test]
    fn kanal_neun_beginnt_das_zweite_byte() {
        let kanal = EL1809.kanaele()[8];

        assert_eq!(kanal.nummer, 9);
        assert_eq!((kanal.byte, kanal.bit), (1, 0));
    }

    #[test]
    fn kanal_sechzehn_liegt_im_zweiten_byte_auf_bit_sieben() {
        let kanal = EL1809.kanaele()[15];

        assert_eq!(kanal.nummer, 16);
        assert_eq!((kanal.byte, kanal.bit), (1, 7));
    }

    #[test]
    fn acht_kanaele_je_byte() {
        for byte in 0..EINGANGSBYTES {
            let anzahl = EL1809
                .kanaele()
                .iter()
                .filter(|kanal| kanal.byte == byte)
                .count();
            assert_eq!(anzahl, 8, "Byte {byte} muss acht Kanaele fuehren");
        }
    }

    #[test]
    fn erkennt_sich_an_der_produkt_id() {
        assert!(EL1809.erkennt(Geraetekennung {
            hersteller_id: HERSTELLER_ID,
            produkt_id: 0x0711_3052,
            revision: 0,
        }));
        assert!(!EL1809.erkennt(Geraetekennung {
            hersteller_id: HERSTELLER_ID,
            produkt_id: 0x07d8_3052,
            revision: 0,
        }));
    }
}
