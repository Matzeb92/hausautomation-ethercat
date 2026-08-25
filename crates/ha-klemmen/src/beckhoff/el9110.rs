//! EL9110 — Einspeiseklemme 24 V mit Diagnose.
//!
//! Prozessabbild: 1 Byte Eingang, kein Ausgang. Darin ein einziges genutztes
//! Bit — `PowerOK` auf Byte 0, Bit 0. Es meldet, ob an den Powerkontakten
//! hinter dieser Klemme Spannung anliegt. Das Bit ist nur ein Bit breit, die
//! Klemme belegt trotzdem ein ganzes Byte: der Master richtet das
//! Prozessabbild jedes Teilnehmers an einer Bytegrenze aus.
//!
//! Die Klemme hat keinen aufgedruckten Kanal. Kanal 1 ist deshalb das
//! Diagnosebit — nicht ersatzweise, sondern weil genau das der Datenpunkt ist,
//! den sie liefert.
//!
//! # Warum es keine EL9100 gibt
//!
//! Die EL9100 ist dieselbe Einspeisung ohne Diagnose — und sie ist **passiv**:
//! keine Stromaufnahme aus dem E-Bus, keine Teilnahme am Datenaustausch, keine
//! Produkt-Id in der Geraetebeschreibung. Sie erscheint gar nicht erst am Bus
//! und zaehlt bei der Position **nicht** mit, anders als der EK1100. Ein
//! Treiber fuer sie waere kein leerer Treiber, sondern ein Treiber fuer ein
//! Geraet, das der Scan nie meldet.
//!
//! Dasselbe gilt fuer die uebrigen passiven Klemmen der Reihe — Endkappe
//! EL9011, Potenzialverteiler EL9184 bis EL9189, Einspeisung EL9190 —, siehe
//! `docs/hardware.md`, Abschnitt „Klemmen, die am Bus nicht erscheinen".

use crate::beckhoff::{el_produkt_id, HERSTELLER, HERSTELLER_ID};
use crate::{Geraetekennung, Kanalbelegung, Klemmentreiber, Richtung};

pub struct El9110;

/// Die Ausfertigung, die in der Treiberliste steht.
pub const EL9110: El9110 = El9110;

const TYP: &str = "EL9110";
const PRODUKT_ID: u32 = el_produkt_id(9110);
const EINGANGSBYTES: usize = 1;

/// Eine Zeile, und sie steht in derselben Form da wie die sechzehn der EL2809.
///
/// `rustfmt::skip`, damit die Tabelle eine Tabelle bleibt.
#[rustfmt::skip]
const KANAELE: &[Kanalbelegung] = &[
    // PowerOK: Spannung an den Powerkontakten liegt an.
    Kanalbelegung { nummer: 1, richtung: Richtung::Eingang, byte: 0, bit: 0 },
];

impl Klemmentreiber for El9110 {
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
        assert_eq!(EL9110.eingangsbytes(), 1);
        assert_eq!(EL9110.ausgangsbytes(), 0);
        assert_eq!(EL9110.kanaele().len(), 1);
    }

    /// Eine Einspeiseklemme mit Diagnose ist eine Eingangsklemme: sie liefert
    /// einen Wert, sie nimmt keinen entgegen. Waere das Bit ein Ausgang,
    /// wuerde die Sicherheitsschicht es zu schalten versuchen.
    #[test]
    fn das_diagnosebit_ist_ein_eingang() {
        let kanal = EL9110.kanaele()[0];

        assert_eq!(kanal.nummer, 1);
        assert_eq!(kanal.richtung, Richtung::Eingang);
        assert_eq!((kanal.byte, kanal.bit), (0, 0));
    }

    #[test]
    fn erkennt_sich_an_der_produkt_id() {
        let passend = Geraetekennung {
            hersteller_id: HERSTELLER_ID,
            produkt_id: 0x2396_3052,
            revision: 0x0010_0000,
        };
        assert!(EL9110.erkennt(passend));

        // Andere Revision, dieselbe Klemme.
        assert!(EL9110.erkennt(Geraetekennung {
            revision: 0x0012_0000,
            ..passend
        }));

        // Richtiger Hersteller, andere Klemme.
        assert!(!EL9110.erkennt(Geraetekennung {
            produkt_id: 0x07d8_3052,
            ..passend
        }));

        // Dieselbe Produkt-Id bei einem anderen Hersteller.
        assert!(!EL9110.erkennt(Geraetekennung {
            hersteller_id: 0x0000_0021,
            ..passend
        }));
    }

    /// Die passive Schwester hat keine Produkt-Id und erscheint nie am Bus.
    /// Sollte trotzdem einmal etwas mit der Typnummer 9100 auftauchen, ist es
    /// jedenfalls keine EL9110.
    #[test]
    fn die_el9100_ist_nicht_dieselbe_klemme() {
        assert!(!EL9110.erkennt(Geraetekennung {
            hersteller_id: HERSTELLER_ID,
            produkt_id: el_produkt_id(9100),
            revision: 0,
        }));
    }
}
