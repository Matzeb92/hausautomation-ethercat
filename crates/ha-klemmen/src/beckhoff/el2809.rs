//! EL2809 — 16 digitale Ausgaenge, 24 V, 0,5 A.
//!
//! Prozessabbild: 2 Byte Ausgang, kein Eingang. Kanal 1 bis 8 liegen im ersten
//! Byte auf Bit 0 bis 7, Kanal 9 bis 16 im zweiten Byte, wieder ab Bit 0.
//!
//! Das Spiegelbild der EL1809: dieselbe Kanalzahl, dieselbe Bitfolge, aber die
//! eine liest und die andere schaltet — dieselbe Verwechslungsgefahr wie
//! zwischen EL1008 und EL2008, und derselbe Test dagegen.

use crate::beckhoff::{el_produkt_id, HERSTELLER, HERSTELLER_ID};
use crate::{Geraetekennung, Kanalbelegung, Klemmentreiber, Richtung};

pub struct El2809;

/// Die Ausfertigung, die in der Treiberliste steht.
pub const EL2809: El2809 = El2809;

const TYP: &str = "EL2809";
const PRODUKT_ID: u32 = el_produkt_id(2809);
const AUSGANGSBYTES: usize = 2;

/// Ausgeschrieben statt gerechnet. Der Sprung von Kanal 8 auf Kanal 9 ist der
/// Bytewechsel — die Stelle, an der eine Schleife sich vertut und eine
/// Tabelle es zeigt.
///
/// `rustfmt::skip`, damit die Tabelle eine Tabelle bleibt.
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
    Kanalbelegung { nummer: 9, richtung: Richtung::Ausgang, byte: 1, bit: 0 },
    Kanalbelegung { nummer: 10, richtung: Richtung::Ausgang, byte: 1, bit: 1 },
    Kanalbelegung { nummer: 11, richtung: Richtung::Ausgang, byte: 1, bit: 2 },
    Kanalbelegung { nummer: 12, richtung: Richtung::Ausgang, byte: 1, bit: 3 },
    Kanalbelegung { nummer: 13, richtung: Richtung::Ausgang, byte: 1, bit: 4 },
    Kanalbelegung { nummer: 14, richtung: Richtung::Ausgang, byte: 1, bit: 5 },
    Kanalbelegung { nummer: 15, richtung: Richtung::Ausgang, byte: 1, bit: 6 },
    Kanalbelegung { nummer: 16, richtung: Richtung::Ausgang, byte: 1, bit: 7 },
];

impl Klemmentreiber for El2809 {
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
    fn belegt_zwei_ausgangsbytes_und_keinen_eingang() {
        assert_eq!(EL2809.eingangsbytes(), 0);
        assert_eq!(EL2809.ausgangsbytes(), 2);
        assert_eq!(EL2809.kanaele().len(), 16);
    }

    #[test]
    fn kanal_eins_liegt_im_ersten_byte_auf_bit_null() {
        let kanal = EL2809.kanaele()[0];

        assert_eq!(kanal.nummer, 1);
        assert_eq!(kanal.richtung, Richtung::Ausgang);
        assert_eq!((kanal.byte, kanal.bit), (0, 0));
    }

    #[test]
    fn kanal_acht_ist_das_letzte_im_ersten_byte() {
        let kanal = EL2809.kanaele()[7];

        assert_eq!(kanal.nummer, 8);
        assert_eq!((kanal.byte, kanal.bit), (0, 7));
    }

    /// Der Bytewechsel: Kanal 9 faengt im zweiten Byte wieder bei Bit 0 an.
    #[test]
    fn kanal_neun_beginnt_das_zweite_byte() {
        let kanal = EL2809.kanaele()[8];

        assert_eq!(kanal.nummer, 9);
        assert_eq!((kanal.byte, kanal.bit), (1, 0));
    }

    #[test]
    fn kanal_sechzehn_liegt_im_zweiten_byte_auf_bit_sieben() {
        let kanal = EL2809.kanaele()[15];

        assert_eq!(kanal.nummer, 16);
        assert_eq!((kanal.byte, kanal.bit), (1, 7));
    }

    #[test]
    fn acht_kanaele_je_byte() {
        for byte in 0..AUSGANGSBYTES {
            let anzahl = EL2809
                .kanaele()
                .iter()
                .filter(|kanal| kanal.byte == byte)
                .count();
            assert_eq!(anzahl, 8, "Byte {byte} muss acht Kanaele fuehren");
        }
    }

    #[test]
    fn alle_kanaele_sind_ausgaenge() {
        assert!(EL2809
            .kanaele()
            .iter()
            .all(|kanal| kanal.richtung == Richtung::Ausgang));
    }

    /// Dieselbe Verwechslung wie EL1008 gegen EL2008, eine Baugroesse hoeher:
    /// EL1809 und EL2809 haben sechzehn Kanaele und dieselbe Bitfolge, aber
    /// die eine liest und die andere schaltet. Wuerde sich der falsche Treiber
    /// zustaendig fuehlen, wuerden Taster als Relais geschaltet.
    #[test]
    fn erkennt_sich_an_der_produkt_id() {
        let passend = Geraetekennung {
            hersteller_id: HERSTELLER_ID,
            produkt_id: 0x0af9_3052,
            revision: 0,
        };
        assert!(EL2809.erkennt(passend));

        // Andere Revision, dieselbe Klemme.
        assert!(EL2809.erkennt(Geraetekennung {
            revision: 0x0012_0000,
            ..passend
        }));

        // Die Eingangsklemme mit derselben Kanalzahl.
        assert!(!EL2809.erkennt(Geraetekennung {
            produkt_id: 0x0711_3052,
            ..passend
        }));

        // Die Ausgangsklemme mit halber Kanalzahl.
        assert!(!EL2809.erkennt(Geraetekennung {
            produkt_id: 0x07d8_3052,
            ..passend
        }));

        // Dieselbe Produkt-Id bei einem anderen Hersteller.
        assert!(!EL2809.erkennt(Geraetekennung {
            hersteller_id: 0x0000_0021,
            ..passend
        }));
    }
}
