//! EL4004 — 4 Kanaele Analogausgang 0–10 V, 12 Bit.
//!
//! Prozessabbild: 8 Byte Ausgang, kein Eingang. Je Kanal **zwei** Byte, ein
//! `i16`, und sonst nichts:
//!
//! ```text
//! Byte  0  1 | 2  3 | 4  5 | 6  7
//!    Kanal 1 | Kan 2 | Kan 3 | Kan 4
//! ```
//!
//! # Diese Klemme fuehrt kein Statuswort
//!
//! Nachgesehen, nicht angenommen: ihre RxPDOs `0x1600` bis `0x1603` tragen je
//! genau einen Eintrag, `Analog output INT (16 bit)`. Kein Steuerwort, kein
//! Statuswort. Das ist der Unterschied zur EL3204, die je Kanal vier Byte
//! belegt — ein Ausgang hat nichts zu melden, was er nicht selbst bekommen
//! haette.
//!
//! In neueren Revisionen heisst der Eintrag `0x7000:11` statt `0x7000:01`.
//! Fuer diesen Treiber ist das ohne Belang: gerechnet wird mit Bytes im
//! Prozessabbild und nicht mit CoE-Indizes, und die Byteanordnung ist
//! unveraendert.
//!
//! # Zwoelf Bit in einem sechzehn Bit breiten Wort
//!
//! Die Klemme nimmt `0..32767` fuer `0..10 V` entgegen und wandelt daraus mit
//! 12 Bit Aufloesung — rund 0,024 % je Schritt. Der Treiber rechnet trotzdem
//! ueber den vollen Wertebereich des Worts: welche Stufen die Klemme daraus
//! macht, ist ihre Sache. Wer hier auf 4096 Stufen rundete, wuerde eine
//! Genauigkeit vortaeuschen, die er kennt, und eine Klemme mit 16 Bit
//! braeuchte dann einen anderen Treiber fuer dasselbe Prozessabbild.
//!
//! Negative Werte nimmt sie nicht; `roh_min` ist deshalb 0 und nicht
//! `i16::MIN`.

use crate::beckhoff::{el_produkt_id, HERSTELLER, HERSTELLER_ID};
use crate::{Analogbelegung, Geraetekennung, Kanalbelegung, Klemmentreiber, Richtung, Skala};

pub struct El4004;

/// Die Ausfertigung, die in der Treiberliste steht.
pub const EL4004: El4004 = El4004;

const TYP: &str = "EL4004";
const PRODUKT_ID: u32 = el_produkt_id(4004);
const AUSGANGSBYTES: usize = 8;

/// `0..32767` sind `0..100 %`, in Tausendsteln also `0..100_000`.
const SKALA: Skala = Skala {
    zaehler: 100_000,
    nenner: 32_767,
    roh_min: 0,
    roh_max: 32_767,
    einheit: "%",
};

/// Ausgeschrieben statt gerechnet, wie bei den digitalen Treibern.
///
/// `rustfmt::skip`, damit die Tabelle eine Tabelle bleibt.
#[rustfmt::skip]
const KANAELE: &[Analogbelegung] = &[
    Analogbelegung { nummer: 1, richtung: Richtung::Ausgang, byte: 0, status: None, skala: SKALA },
    Analogbelegung { nummer: 2, richtung: Richtung::Ausgang, byte: 2, status: None, skala: SKALA },
    Analogbelegung { nummer: 3, richtung: Richtung::Ausgang, byte: 4, status: None, skala: SKALA },
    Analogbelegung { nummer: 4, richtung: Richtung::Ausgang, byte: 6, status: None, skala: SKALA },
];

impl Klemmentreiber for El4004 {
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
        &[]
    }

    fn analogkanaele(&self) -> &'static [Analogbelegung] {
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
    fn belegt_acht_ausgangsbytes_und_keinen_eingang() {
        assert_eq!(EL4004.eingangsbytes(), 0);
        assert_eq!(EL4004.ausgangsbytes(), 8);
        assert_eq!(EL4004.analogkanaele().len(), 4);
        assert!(EL4004.kanaele().is_empty());
    }

    #[test]
    fn jeder_kanal_liegt_zwei_byte_hinter_dem_vorigen() {
        for (index, kanal) in EL4004.analogkanaele().iter().enumerate() {
            assert_eq!(
                kanal.byte,
                index * 2,
                "Datenwort von Kanal {}",
                kanal.nummer
            );
        }
    }

    /// Der Befund, der diesen Treiber von der EL3204 unterscheidet.
    #[test]
    fn kein_kanal_fuehrt_ein_statuswort() {
        assert!(EL4004
            .analogkanaele()
            .iter()
            .all(|kanal| kanal.status.is_none()));
    }

    #[test]
    fn alle_kanaele_sind_ausgaenge() {
        assert!(EL4004
            .analogkanaele()
            .iter()
            .all(|kanal| kanal.richtung == Richtung::Ausgang));
    }

    /// Der volle Rohwert sind 100 %, die Haelfte sind 50 %.
    #[test]
    fn der_volle_rohwert_ist_hundert_prozent() {
        let skala = EL4004.analogkanaele()[0].skala;
        let prozent = |roh: i64| roh * i64::from(skala.zaehler) / i64::from(skala.nenner);

        assert_eq!(prozent(32_767), 100_000);
        assert_eq!(prozent(0), 0);
        assert_eq!(prozent(16_383), 49_998);
        assert_eq!(skala.einheit, "%");
    }

    /// Die Klemme nimmt keine negative Spannung an.
    #[test]
    fn der_rohbereich_beginnt_bei_null() {
        let skala = EL4004.analogkanaele()[0].skala;

        assert_eq!(skala.roh_min, 0);
        assert_eq!(skala.roh_max, 32_767);
    }

    #[test]
    fn erkennt_sich_an_der_produkt_id() {
        let passend = Geraetekennung {
            hersteller_id: HERSTELLER_ID,
            produkt_id: 0x0fa4_3052,
            revision: 0x0015_0000,
        };
        assert!(EL4004.erkennt(passend));

        // Andere Revision, dieselbe Klemme.
        assert!(EL4004.erkennt(Geraetekennung {
            revision: 0x0010_0000,
            ..passend
        }));

        // Die Analogeingangsklemme mit derselben Kanalzahl.
        assert!(!EL4004.erkennt(Geraetekennung {
            produkt_id: 0x0c84_3052,
            ..passend
        }));

        // Dieselbe Produkt-Id bei einem anderen Hersteller.
        assert!(!EL4004.erkennt(Geraetekennung {
            hersteller_id: 0x0000_0021,
            ..passend
        }));
    }
}
