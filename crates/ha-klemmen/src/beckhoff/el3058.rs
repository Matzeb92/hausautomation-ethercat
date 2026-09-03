//! EL3058 — 8 Kanaele Analogeingang 4–20 mA, 12 Bit, einseitig.
//!
//! Die EL3054 mit acht statt vier Kanaelen. Prozessabbild: 32 Byte Eingang,
//! kein Ausgang. Je Kanal **vier** Byte — erst das Statuswort, dann das
//! Datenwort:
//!
//! ```text
//! Byte  0  1 | 2  3 || 4  5 | 6  7 || … || 28 29 | 30 31
//!    Status  | Wert ||  Status | Wert || … ||  Status | Wert
//!    Kanal 1        ||  Kanal 2      || … ||  Kanal 8
//! ```
//!
//! # Woher die Belegung stammt
//!
//! **Aus der Familie abgeleitet, nicht am Datenblatt nachgesehen** — wie bei
//! der EL3054, wo die Ueberlegung ausgeschrieben steht. Faehrt die Klemme ab
//! Werk eine kompakte PDO-Auswahl (16 statt 32 Byte), stimmt diese Tabelle
//! nicht, und der Adapter meldet eine unpassende Abbildgroesse.
//!
//! **Vor dem ersten Einsatz am Bus gegen das Datenblatt halten.**
//!
//! # Einheit, Versatz und Unterbereich
//!
//! Wie bei der EL3054: `0` ist `4 mA`, `32767` ist `20 mA`, ausgewiesen wird
//! der Anteil am Messbereich in Prozent, weil [`Skala`] keinen Versatz kennt.
//! Der Rohbereich bleibt der volle `i16`, damit aus einer gerissenen Leitung
//! keine glaubwuerdige Null wird. Die ausfuehrliche Begruendung steht in
//! `el3054.rs` und wird hier nicht abgeschrieben.

use crate::beckhoff::{el_produkt_id, HERSTELLER, HERSTELLER_ID};
use crate::{
    Analogbelegung, Geraetekennung, Kanalbelegung, Klemmentreiber, Richtung, Skala, Statusbelegung,
};

pub struct El3058;

/// Die Ausfertigung, die in der Treiberliste steht.
pub const EL3058: El3058 = El3058;

const TYP: &str = "EL3058";
const PRODUKT_ID: u32 = el_produkt_id(3058);
const EINGANGSBYTES: usize = 32;

/// `Underrange | Overrange | Error | TxPDO State`.
const UNGUELTIG: u16 = 0x4043;

/// `0..32767` sind `4..20 mA`, als Anteil am Messbereich `0..100 %`, in
/// Tausendsteln also `0..100_000`.
const SKALA: Skala = Skala {
    zaehler: 100_000,
    nenner: 32_767,
    roh_min: i16::MIN,
    roh_max: i16::MAX,
    einheit: "%",
};

/// Ausgeschrieben statt gerechnet, wie bei der EL3204.
///
/// `rustfmt::skip`, damit die Tabelle eine Tabelle bleibt.
#[rustfmt::skip]
const KANAELE: &[Analogbelegung] = &[
    Analogbelegung { nummer: 1, richtung: Richtung::Eingang, byte: 2,  status: Some(Statusbelegung { byte: 0,  ungueltig: UNGUELTIG }), skala: SKALA },
    Analogbelegung { nummer: 2, richtung: Richtung::Eingang, byte: 6,  status: Some(Statusbelegung { byte: 4,  ungueltig: UNGUELTIG }), skala: SKALA },
    Analogbelegung { nummer: 3, richtung: Richtung::Eingang, byte: 10, status: Some(Statusbelegung { byte: 8,  ungueltig: UNGUELTIG }), skala: SKALA },
    Analogbelegung { nummer: 4, richtung: Richtung::Eingang, byte: 14, status: Some(Statusbelegung { byte: 12, ungueltig: UNGUELTIG }), skala: SKALA },
    Analogbelegung { nummer: 5, richtung: Richtung::Eingang, byte: 18, status: Some(Statusbelegung { byte: 16, ungueltig: UNGUELTIG }), skala: SKALA },
    Analogbelegung { nummer: 6, richtung: Richtung::Eingang, byte: 22, status: Some(Statusbelegung { byte: 20, ungueltig: UNGUELTIG }), skala: SKALA },
    Analogbelegung { nummer: 7, richtung: Richtung::Eingang, byte: 26, status: Some(Statusbelegung { byte: 24, ungueltig: UNGUELTIG }), skala: SKALA },
    Analogbelegung { nummer: 8, richtung: Richtung::Eingang, byte: 30, status: Some(Statusbelegung { byte: 28, ungueltig: UNGUELTIG }), skala: SKALA },
];

impl Klemmentreiber for El3058 {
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

    /// Keine digitalen Kanaele. Die Statusbits sind **keine**: sie gehoeren zu
    /// ihrem Messwert und nicht neben ihn.
    fn kanaele(&self) -> &'static [Kanalbelegung] {
        &[]
    }

    fn analogkanaele(&self) -> &'static [Analogbelegung] {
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
    fn belegt_zweiunddreissig_eingangsbytes_und_keinen_ausgang() {
        assert_eq!(EL3058.eingangsbytes(), 32);
        assert_eq!(EL3058.ausgangsbytes(), 0);
        assert_eq!(EL3058.analogkanaele().len(), 8);
        assert!(EL3058.kanaele().is_empty());
    }

    /// Vier Byte je Kanal, Statuswort vor Datenwort.
    #[test]
    fn jeder_kanal_liegt_vier_byte_hinter_dem_vorigen() {
        for (index, kanal) in EL3058.analogkanaele().iter().enumerate() {
            let status = kanal.status.expect("die EL3058 fuehrt ein Statuswort");

            assert_eq!(
                status.byte,
                index * 4,
                "Statuswort von Kanal {}",
                kanal.nummer
            );
            assert_eq!(
                kanal.byte,
                index * 4 + 2,
                "Datenwort von Kanal {}",
                kanal.nummer
            );
        }
    }

    #[test]
    fn alle_kanaele_sind_eingaenge() {
        assert!(EL3058
            .analogkanaele()
            .iter()
            .all(|kanal| kanal.richtung == Richtung::Eingang));
    }

    /// Der volle Rohwert ist das obere Ende des Messbereichs, `20 mA`.
    #[test]
    fn der_volle_rohwert_ist_hundert_prozent() {
        let skala = EL3058.analogkanaele()[0].skala;
        let prozent = |roh: i64| roh * i64::from(skala.zaehler) / i64::from(skala.nenner);

        assert_eq!(prozent(32_767), 100_000);
        assert_eq!(prozent(0), 0);
        assert_eq!(skala.einheit, "%");
    }

    /// Wie bei der EL3054: der Unterbereich bleibt stehen, damit aus einer
    /// gerissenen Leitung keine glaubwuerdige Null wird.
    #[test]
    fn der_unterbereich_wird_nicht_weggekappt() {
        let skala = EL3058.analogkanaele()[0].skala;

        assert_eq!(skala.roh_min, i16::MIN);
        assert_eq!(skala.roh_max, i16::MAX);
    }

    #[test]
    fn die_ungueltig_maske_traegt_genau_die_vier_bits() {
        let status = EL3058.analogkanaele()[0]
            .status
            .expect("die EL3058 fuehrt ein Statuswort");

        assert_eq!(status.ungueltig & (1 << 0), 1 << 0, "Underrange");
        assert_eq!(status.ungueltig & (1 << 1), 1 << 1, "Overrange");
        assert_eq!(status.ungueltig & (1 << 6), 1 << 6, "Error");
        assert_eq!(status.ungueltig & (1 << 14), 1 << 14, "TxPDO State");

        assert_eq!(status.ungueltig & 0b0011_1100, 0, "Limit 1 und Limit 2");
        assert_eq!(status.ungueltig & (1 << 15), 0, "TxPDO Toggle");
    }

    #[test]
    fn erkennt_sich_an_der_produkt_id() {
        let passend = Geraetekennung {
            hersteller_id: HERSTELLER_ID,
            produkt_id: 0x0bf2_3052,
            revision: 0x0015_0000,
        };
        assert!(EL3058.erkennt(passend));

        // Andere Revision, dieselbe Klemme.
        assert!(EL3058.erkennt(Geraetekennung {
            revision: 0x0010_0000,
            ..passend
        }));

        // Dieselbe Klemme mit vier Kanaelen statt acht.
        assert!(!EL3058.erkennt(Geraetekennung {
            produkt_id: el_produkt_id(3054),
            ..passend
        }));

        // Acht Kanaele, aber die andere Richtung — dasselbe Prozessabbild in
        // der Groesse, nur im Ausgangs- statt im Eingangsbild.
        assert!(!EL3058.erkennt(Geraetekennung {
            produkt_id: el_produkt_id(4008),
            ..passend
        }));

        // Acht Kanaele, dieselbe Richtung, anderer Messbereich.
        assert!(!EL3058.erkennt(Geraetekennung {
            produkt_id: el_produkt_id(3208),
            ..passend
        }));

        // Dieselbe Produkt-Id bei einem anderen Hersteller.
        assert!(!EL3058.erkennt(Geraetekennung {
            hersteller_id: 0x0000_0021,
            ..passend
        }));
    }
}
