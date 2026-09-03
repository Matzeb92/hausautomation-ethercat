//! EL3054 — 4 Kanaele Analogeingang 4–20 mA, 12 Bit, einseitig.
//!
//! Prozessabbild: 16 Byte Eingang, kein Ausgang. Je Kanal **vier** Byte — erst
//! das Statuswort, dann das Datenwort, wie bei der EL3204:
//!
//! ```text
//! Byte  0  1 | 2  3 || 4  5 | 6  7 || 8  9 | 10 11 || 12 13 | 14 15
//!    Status  | Wert ||  Status | Wert || …
//!    Kanal 1        ||  Kanal 2      || Kanal 3     || Kanal 4
//! ```
//!
//! # Woher die Belegung stammt
//!
//! **Aus der Familie abgeleitet, nicht am Datenblatt nachgesehen.** Die EL30xx
//! legen wie die EL32xx vor jedes Datenwort ein Statuswort. Faehrt die Klemme
//! ab Werk eine kompakte PDO-Auswahl — nur Datenwoerter, 8 statt 16 Byte —,
//! stimmt diese Tabelle nicht. Das faellt auf: der Adapter meldet dann eine
//! Abbildgroesse, die nicht zu den angemeldeten Bytes passt.
//!
//! **Vor dem ersten Einsatz am Bus gegen das Datenblatt halten.**
//!
//! # Warum die Einheit „%" heisst und nicht „mA"
//!
//! Weil `4 mA` beim Rohwert null liegt und [`Skala`] keinen Versatz kennt: sie
//! rechnet `roh * zaehler / nenner`, eine Gerade durch den Ursprung. Fuer
//! Milliampere braeuchte es ein `+ 4000`, und dieses Feld gibt es nicht.
//!
//! Ausgeschrieben wird deshalb der **Anteil am Messbereich**: `0` ist `4 mA`,
//! `32767` ist `20 mA`, dazwischen linear. Das ist keine Notloesung, sondern
//! dieselbe Groesse, die schon die EL4004 fuehrt — und was `100 %` physikalisch
//! bedeuten (50 m/s Wind, 1500 lx), traegt ohnehin der Nutzer bei der
//! Einrichtung ein und nicht dieser Treiber.
//!
//! Ein Versatzfeld in `Skala` waere die Alternative. Es beruehrte jeden
//! bestehenden Treiber und die Umrechnung in `ha-quellen` — fuer eine Angabe,
//! die an dieser Stelle niemand liest.
//!
//! # Der Unterbereich ist die Auskunft, fuer die es 4–20 mA gibt
//!
//! Ein Stromkreis, der bei `4 mA` beginnt, unterscheidet die gemessene Null von
//! der gerissenen Leitung: unter `4 mA` kann kein gueltiger Messwert liegen.
//! Der Rohbereich bleibt deshalb der volle `i16` — gekappt wuerde aus einem
//! gerissenen Draht eine glaubwuerdige Null, und genau das soll die Klemme
//! verhindern. Ungueltig ist ungueltig, und das sagt das Statuswort.

use crate::beckhoff::{el_produkt_id, HERSTELLER, HERSTELLER_ID};
use crate::{
    Analogbelegung, Geraetekennung, Kanalbelegung, Klemmentreiber, Richtung, Skala, Statusbelegung,
};

pub struct El3054;

/// Die Ausfertigung, die in der Treiberliste steht.
pub const EL3054: El3054 = El3054;

const TYP: &str = "EL3054";
const PRODUKT_ID: u32 = el_produkt_id(3054);
const EINGANGSBYTES: usize = 16;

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
];

impl Klemmentreiber for El3054 {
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
    fn belegt_sechzehn_eingangsbytes_und_keinen_ausgang() {
        assert_eq!(EL3054.eingangsbytes(), 16);
        assert_eq!(EL3054.ausgangsbytes(), 0);
        assert_eq!(EL3054.analogkanaele().len(), 4);
        assert!(EL3054.kanaele().is_empty());
    }

    /// Vier Byte je Kanal, Statuswort vor Datenwort.
    #[test]
    fn jeder_kanal_liegt_vier_byte_hinter_dem_vorigen() {
        for (index, kanal) in EL3054.analogkanaele().iter().enumerate() {
            let status = kanal.status.expect("die EL3054 fuehrt ein Statuswort");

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
        assert!(EL3054
            .analogkanaele()
            .iter()
            .all(|kanal| kanal.richtung == Richtung::Eingang));
    }

    /// Der volle Rohwert ist das obere Ende des Messbereichs, `20 mA`.
    #[test]
    fn der_volle_rohwert_ist_hundert_prozent() {
        let skala = EL3054.analogkanaele()[0].skala;
        let prozent = |roh: i64| roh * i64::from(skala.zaehler) / i64::from(skala.nenner);

        assert_eq!(prozent(32_767), 100_000);
        assert_eq!(prozent(0), 0);
        assert_eq!(prozent(16_383), 49_998);
        assert_eq!(skala.einheit, "%");
    }

    /// Die Auskunft, fuer die es 4–20 mA gibt: unter `4 mA` liegt kein
    /// gueltiger Messwert, und ein negativer Rohwert darf nicht auf null
    /// gekappt werden — sonst saehe ein gerissener Draht aus wie eine Messung.
    #[test]
    fn der_unterbereich_wird_nicht_weggekappt() {
        let skala = EL3054.analogkanaele()[0].skala;

        assert_eq!(skala.roh_min, i16::MIN);
        assert_eq!(skala.roh_max, i16::MAX);
    }

    #[test]
    fn die_ungueltig_maske_traegt_genau_die_vier_bits() {
        let status = EL3054.analogkanaele()[0]
            .status
            .expect("die EL3054 fuehrt ein Statuswort");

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
            produkt_id: 0x0bee_3052,
            revision: 0x0015_0000,
        };
        assert!(EL3054.erkennt(passend));

        // Andere Revision, dieselbe Klemme.
        assert!(EL3054.erkennt(Geraetekennung {
            revision: 0x0010_0000,
            ..passend
        }));

        // Dieselbe Klemme mit acht Kanaelen statt vier.
        assert!(!EL3054.erkennt(Geraetekennung {
            produkt_id: el_produkt_id(3058),
            ..passend
        }));

        // Vier Kanaele, aber die andere Richtung.
        assert!(!EL3054.erkennt(Geraetekennung {
            produkt_id: el_produkt_id(4004),
            ..passend
        }));

        // Dieselbe Produkt-Id bei einem anderen Hersteller.
        assert!(!EL3054.erkennt(Geraetekennung {
            hersteller_id: 0x0000_0021,
            ..passend
        }));
    }
}
