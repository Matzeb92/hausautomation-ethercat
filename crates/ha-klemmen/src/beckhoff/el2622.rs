//! EL2622 — 2 Relaisausgaenge, Schliesser, 230 V AC / 30 V DC, 5 A.
//!
//! Prozessabbild: 1 Byte Ausgang, kein Eingang. Kanal 1 liegt auf Bit 0,
//! Kanal 2 auf Bit 1. Die uebrigen sechs Bit des Bytes gehoeren keinem Kanal
//! — die Klemme belegt trotzdem ein ganzes Byte, denn der Master richtet das
//! Prozessabbild jedes Teilnehmers an einer Bytegrenze aus.
//!
//! # EL2622 und EL2622-0010 sind fuer diesen Treiber dasselbe Geraet
//!
//! Die Ausfuehrung `-0010` schaltet im Nulldurchgang (fuer LED-Lasten, siehe
//! `docs/hardware.md`). Sie meldet dieselbe Produkt-Id `0x0a3e_3052` und
//! unterscheidet sich nur in der Revision: `0x0010_000a` statt `0x0010_0000`.
//! Da die Revision hier ohnehin unberuecksichtigt bleibt, deckt dieser Treiber
//! beide ab — und das ist richtig so, denn ihr Prozessabbild ist identisch.

use crate::beckhoff::{el_produkt_id, HERSTELLER, HERSTELLER_ID};
use crate::{Geraetekennung, Kanalbelegung, Klemmentreiber, Richtung};

pub struct El2622;

/// Die Ausfertigung, die in der Treiberliste steht.
pub const EL2622: El2622 = El2622;

const TYP: &str = "EL2622";
const PRODUKT_ID: u32 = el_produkt_id(2622);
const AUSGANGSBYTES: usize = 1;

/// Zwei Zeilen sind schnell gerechnet — sie stehen trotzdem da, damit diese
/// Datei sich neben dem Datenblatt genauso liest wie die der anderen Klemmen.
///
/// `rustfmt::skip`, damit die Tabelle eine Tabelle bleibt.
#[rustfmt::skip]
const KANAELE: &[Kanalbelegung] = &[
    Kanalbelegung { nummer: 1, richtung: Richtung::Ausgang, byte: 0, bit: 0 },
    Kanalbelegung { nummer: 2, richtung: Richtung::Ausgang, byte: 0, bit: 1 },
];

impl Klemmentreiber for El2622 {
    fn hersteller(&self) -> &'static str {
        HERSTELLER
    }

    fn typ(&self) -> &'static str {
        TYP
    }

    /// Revision bleibt unberuecksichtigt — siehe EL2008, und hier zusaetzlich
    /// deshalb, weil die Ausfuehrung `-0010` in der Revision steckt.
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
        assert_eq!(EL2622.eingangsbytes(), 0);
        assert_eq!(EL2622.ausgangsbytes(), 1);
        assert_eq!(EL2622.kanaele().len(), 2);
    }

    #[test]
    fn kanal_eins_liegt_auf_bit_null() {
        let kanal = EL2622.kanaele()[0];

        assert_eq!(kanal.nummer, 1);
        assert_eq!(kanal.richtung, Richtung::Ausgang);
        assert_eq!((kanal.byte, kanal.bit), (0, 0));
    }

    #[test]
    fn kanal_zwei_liegt_auf_bit_eins() {
        let kanal = EL2622.kanaele()[1];

        assert_eq!(kanal.nummer, 2);
        assert_eq!((kanal.byte, kanal.bit), (0, 1));
    }

    /// Die sechs oberen Bit gehoeren keinem Kanal. Das ist kein Versehen,
    /// sondern die Aussage: wer sie beschreibt, schaltet nichts.
    #[test]
    fn nur_die_unteren_zwei_bit_sind_belegt() {
        assert!(EL2622.kanaele().iter().all(|kanal| kanal.bit < 2));
    }

    #[test]
    fn alle_kanaele_sind_ausgaenge() {
        assert!(EL2622
            .kanaele()
            .iter()
            .all(|kanal| kanal.richtung == Richtung::Ausgang));
    }

    #[test]
    fn erkennt_sich_an_der_produkt_id() {
        let passend = Geraetekennung {
            hersteller_id: HERSTELLER_ID,
            produkt_id: 0x0a3e_3052,
            revision: 0x0010_0000,
        };
        assert!(EL2622.erkennt(passend));

        // Die Ausfuehrung -0010 mit Nulldurchgangsschalter: dieselbe
        // Produkt-Id, die Ausfuehrung steckt in der Revision.
        assert!(EL2622.erkennt(Geraetekennung {
            revision: 0x0010_000a,
            ..passend
        }));

        // Richtiger Hersteller, andere Klemme.
        assert!(!EL2622.erkennt(Geraetekennung {
            produkt_id: 0x07d8_3052,
            ..passend
        }));

        // Dieselbe Produkt-Id bei einem anderen Hersteller.
        assert!(!EL2622.erkennt(Geraetekennung {
            hersteller_id: 0x0000_0021,
            ..passend
        }));
    }
}
