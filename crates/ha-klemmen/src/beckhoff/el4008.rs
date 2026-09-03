//! EL4008 — 8 Kanaele Analogausgang 0–10 V, 12 Bit.
//!
//! Die EL4004 mit acht statt vier Kanaelen. Prozessabbild: 16 Byte Ausgang,
//! kein Eingang. Je Kanal **zwei** Byte, ein `i16`, und sonst nichts:
//!
//! ```text
//! Byte  0  1 | 2  3 | 4  5 | 6  7 | 8  9 | 10 11 | 12 13 | 14 15
//!    Kanal 1 | Kan 2 | Kan 3 | Kan 4 | Kan 5 | Kan 6 | Kan 7 | Kan 8
//! ```
//!
//! # Diese Klemme fuehrt kein Statuswort
//!
//! Wie bei der EL4004: ein Ausgang hat nichts zu melden, was er nicht selbst
//! bekommen haette. Die RxPDOs tragen je genau einen Eintrag, `Analog output
//! INT (16 bit)` — kein Steuerwort, kein Statuswort.
//!
//! Damit ist diese Klemme die unter den vieren, deren Abbild am wenigsten zu
//! raten laesst: acht mal zwei Byte, lueckenlos, ohne Beiwerk. Woran sich bei
//! den Eingangsklemmen die Frage nach der PDO-Auswahl stellt, stellt sich hier
//! nicht.
//!
//! # Zwoelf Bit in einem sechzehn Bit breiten Wort
//!
//! Die Klemme nimmt `0..32767` fuer `0..10 V` entgegen und wandelt daraus mit
//! 12 Bit Aufloesung. Der Treiber rechnet ueber den vollen Wertebereich des
//! Worts: welche Stufen die Klemme daraus macht, ist ihre Sache. Siehe EL4004,
//! wo das ausgeschrieben steht.
//!
//! Negative Werte nimmt sie nicht; `roh_min` ist deshalb 0 und nicht
//! `i16::MIN`. Anders als bei einem Eingang wird hier **hineingeschrieben**,
//! und der Adapter kappt auf diesen Bereich, bevor er das tut.

use crate::beckhoff::{el_produkt_id, HERSTELLER, HERSTELLER_ID};
use crate::{Analogbelegung, Geraetekennung, Kanalbelegung, Klemmentreiber, Richtung, Skala};

pub struct El4008;

/// Die Ausfertigung, die in der Treiberliste steht.
pub const EL4008: El4008 = El4008;

const TYP: &str = "EL4008";
const PRODUKT_ID: u32 = el_produkt_id(4008);
const AUSGANGSBYTES: usize = 16;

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
    Analogbelegung { nummer: 1, richtung: Richtung::Ausgang, byte: 0,  status: None, skala: SKALA },
    Analogbelegung { nummer: 2, richtung: Richtung::Ausgang, byte: 2,  status: None, skala: SKALA },
    Analogbelegung { nummer: 3, richtung: Richtung::Ausgang, byte: 4,  status: None, skala: SKALA },
    Analogbelegung { nummer: 4, richtung: Richtung::Ausgang, byte: 6,  status: None, skala: SKALA },
    Analogbelegung { nummer: 5, richtung: Richtung::Ausgang, byte: 8,  status: None, skala: SKALA },
    Analogbelegung { nummer: 6, richtung: Richtung::Ausgang, byte: 10, status: None, skala: SKALA },
    Analogbelegung { nummer: 7, richtung: Richtung::Ausgang, byte: 12, status: None, skala: SKALA },
    Analogbelegung { nummer: 8, richtung: Richtung::Ausgang, byte: 14, status: None, skala: SKALA },
];

impl Klemmentreiber for El4008 {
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
    fn belegt_sechzehn_ausgangsbytes_und_keinen_eingang() {
        assert_eq!(EL4008.eingangsbytes(), 0);
        assert_eq!(EL4008.ausgangsbytes(), 16);
        assert_eq!(EL4008.analogkanaele().len(), 8);
        assert!(EL4008.kanaele().is_empty());
    }

    #[test]
    fn jeder_kanal_liegt_zwei_byte_hinter_dem_vorigen() {
        for (index, kanal) in EL4008.analogkanaele().iter().enumerate() {
            assert_eq!(
                kanal.byte,
                index * 2,
                "Datenwort von Kanal {}",
                kanal.nummer
            );
        }
    }

    /// Der Befund, der die Ausgangsklemmen von den Eingangsklemmen
    /// unterscheidet.
    #[test]
    fn kein_kanal_fuehrt_ein_statuswort() {
        assert!(EL4008
            .analogkanaele()
            .iter()
            .all(|kanal| kanal.status.is_none()));
    }

    #[test]
    fn alle_kanaele_sind_ausgaenge() {
        assert!(EL4008
            .analogkanaele()
            .iter()
            .all(|kanal| kanal.richtung == Richtung::Ausgang));
    }

    /// Der volle Rohwert sind 100 %, die Haelfte sind 50 %.
    #[test]
    fn der_volle_rohwert_ist_hundert_prozent() {
        let skala = EL4008.analogkanaele()[0].skala;
        let prozent = |roh: i64| roh * i64::from(skala.zaehler) / i64::from(skala.nenner);

        assert_eq!(prozent(32_767), 100_000);
        assert_eq!(prozent(0), 0);
        assert_eq!(prozent(16_383), 49_998);
        assert_eq!(skala.einheit, "%");
    }

    /// Die Klemme nimmt keine negative Spannung an. Der Unterschied zu den
    /// Eingangsklemmen, die den vollen `i16` behalten.
    #[test]
    fn der_rohbereich_beginnt_bei_null() {
        let skala = EL4008.analogkanaele()[0].skala;

        assert_eq!(skala.roh_min, 0);
        assert_eq!(skala.roh_max, 32_767);
    }

    #[test]
    fn erkennt_sich_an_der_produkt_id() {
        let passend = Geraetekennung {
            hersteller_id: HERSTELLER_ID,
            produkt_id: 0x0fa8_3052,
            revision: 0x0015_0000,
        };
        assert!(EL4008.erkennt(passend));

        // Andere Revision, dieselbe Klemme.
        assert!(EL4008.erkennt(Geraetekennung {
            revision: 0x0010_0000,
            ..passend
        }));

        // Dieselbe Klemme mit vier Kanaelen statt acht. Ein zu grosszuegiges
        // `erkennt` schriebe hier in vier Kanaele, die es nicht gibt.
        assert!(!EL4008.erkennt(Geraetekennung {
            produkt_id: el_produkt_id(4004),
            ..passend
        }));

        // Acht Kanaele, aber Eingaenge. Die gefaehrlichere Verwechslung von
        // beiden: hier wuerde in ein Eingangsabbild geschrieben.
        assert!(!EL4008.erkennt(Geraetekennung {
            produkt_id: el_produkt_id(3208),
            ..passend
        }));
        assert!(!EL4008.erkennt(Geraetekennung {
            produkt_id: el_produkt_id(3058),
            ..passend
        }));

        // Dieselbe Produkt-Id bei einem anderen Hersteller.
        assert!(!EL4008.erkennt(Geraetekennung {
            hersteller_id: 0x0000_0021,
            ..passend
        }));
    }
}
