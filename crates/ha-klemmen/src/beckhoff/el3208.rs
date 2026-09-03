//! EL3208 — 8 Kanaele Widerstandsmessung, PT100/PT1000 (RTD), 16 Bit.
//!
//! Die EL3204 mit acht statt vier Kanaelen. Prozessabbild: 32 Byte Eingang,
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
//! **Aus der Familie abgeleitet, nicht am Datenblatt nachgesehen.** Die EL32xx
//! legen vor jedes Datenwort ein Statuswort; die EL3204 ist im selben
//! Verzeichnis Zeile fuer Zeile belegt, und diese Klemme unterscheidet sich von
//! ihr allein in der Kanalzahl. Sollte die Klemme ab Werk eine kompakte
//! PDO-Auswahl fahren — nur Datenwoerter, 16 statt 32 Byte —, stimmt diese
//! Tabelle nicht, und zwar auffaellig: der Adapter meldet dann eine
//! Abbildgroesse, die nicht zu den angemeldeten Bytes passt.
//!
//! **Vor dem ersten Einsatz am Bus gegen das Datenblatt halten.**
//!
//! # Das Statuswort
//!
//! Wie bei der EL3204: Bit 0 `Underrange`, Bit 1 `Overrange`, Bit 6 `Error`,
//! Bit 14 `TxPDO State`. Bit 2 bis 5 sind die Grenzwertmelder `Limit 1` und
//! `Limit 2`, Bit 15 ist `TxPDO Toggle` — beides sagt nichts darueber, ob der
//! Messwert gilt.
//!
//! # PT100 oder PT1000 ist eine Einstellung der Klemme, kein Treiber
//!
//! Ab Werk misst sie PT100; der Fuehlertyp steht in `0x80n0:19` und wird ueber
//! CoE gesetzt — dieses Projekt schreibt keine CoE-Objekte. Siehe EL3204.

use crate::beckhoff::{el_produkt_id, HERSTELLER, HERSTELLER_ID};
use crate::{
    Analogbelegung, Geraetekennung, Kanalbelegung, Klemmentreiber, Richtung, Skala, Statusbelegung,
};

pub struct El3208;

/// Die Ausfertigung, die in der Treiberliste steht.
pub const EL3208: El3208 = El3208;

const TYP: &str = "EL3208";
const PRODUKT_ID: u32 = el_produkt_id(3208);
const EINGANGSBYTES: usize = 32;

/// `Underrange | Overrange | Error | TxPDO State`.
const UNGUELTIG: u16 = 0x4043;

/// Ein Digit ist 0,1 °C, ein Tausendstel-Grad ist also das Hundertfache.
///
/// Der Rohbereich ist der volle `i16`: hier wird nichts hineingeschrieben, und
/// was die Klemme bei Ueberbereich meldet, soll nicht durch ein Kappen zu einer
/// plausiblen Zahl werden. Ungueltig ist ungueltig, und das sagt das
/// Statuswort.
const SKALA: Skala = Skala {
    zaehler: 100,
    nenner: 1,
    roh_min: i16::MIN,
    roh_max: i16::MAX,
    einheit: "°C",
};

/// Ausgeschrieben statt gerechnet, wie bei der EL3204. Zwei Zahlen je Zeile,
/// und genau deshalb steht die Tabelle da: Statusbyte und Datenbyte zu
/// vertauschen waere im laufenden Betrieb eine Temperatur, die aussieht, als
/// komme sie vom Fuehler.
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

impl Klemmentreiber for El3208 {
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
        assert_eq!(EL3208.eingangsbytes(), 32);
        assert_eq!(EL3208.ausgangsbytes(), 0);
        assert_eq!(EL3208.analogkanaele().len(), 8);
        assert!(EL3208.kanaele().is_empty());
    }

    /// Vier Byte je Kanal, Statuswort vor Datenwort. Die Zeile, die beim
    /// Abtippen am ehesten verrutscht — und bei acht Kanaelen doppelt so oft.
    #[test]
    fn jeder_kanal_liegt_vier_byte_hinter_dem_vorigen() {
        for (index, kanal) in EL3208.analogkanaele().iter().enumerate() {
            let status = kanal.status.expect("die EL3208 fuehrt ein Statuswort");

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
        assert!(EL3208
            .analogkanaele()
            .iter()
            .all(|kanal| kanal.richtung == Richtung::Eingang));
    }

    /// Ein Digit ist 0,1 °C: 215 Digits sind 21,5 °C, also 21 500 Tausendstel.
    #[test]
    fn ein_digit_ist_ein_zehntelgrad() {
        let skala = EL3208.analogkanaele()[0].skala;

        assert_eq!(
            i64::from(215) * i64::from(skala.zaehler) / i64::from(skala.nenner),
            21_500
        );
        assert_eq!(skala.einheit, "°C");
    }

    /// Die vier Bits, bei denen der Messwert nicht gilt — und die zwei
    /// Gruppen, bei denen er gilt. Dieselbe Maske wie bei der EL3204.
    #[test]
    fn die_ungueltig_maske_traegt_genau_die_vier_bits() {
        let status = EL3208.analogkanaele()[0]
            .status
            .expect("die EL3208 fuehrt ein Statuswort");

        assert_eq!(status.ungueltig & (1 << 0), 1 << 0, "Underrange");
        assert_eq!(status.ungueltig & (1 << 1), 1 << 1, "Overrange");
        assert_eq!(status.ungueltig & (1 << 6), 1 << 6, "Error");
        assert_eq!(status.ungueltig & (1 << 14), 1 << 14, "TxPDO State");

        // Limit 1 und Limit 2 sind Grenzwertmelder der Klemme, kein Fehler.
        assert_eq!(status.ungueltig & 0b0011_1100, 0, "Limit 1 und Limit 2");
        // TxPDO Toggle wechselt bei jedem neuen Wert. Kein Fehler.
        assert_eq!(status.ungueltig & (1 << 15), 0, "TxPDO Toggle");
    }

    #[test]
    fn erkennt_sich_an_der_produkt_id() {
        let passend = Geraetekennung {
            hersteller_id: HERSTELLER_ID,
            produkt_id: 0x0c88_3052,
            revision: 0x0016_0000,
        };
        assert!(EL3208.erkennt(passend));

        // Andere Revision, dieselbe Klemme.
        assert!(EL3208.erkennt(Geraetekennung {
            revision: 0x0010_0000,
            ..passend
        }));

        // Dieselbe Klemme mit halb so vielen Kanaelen. Der Unterschied liegt
        // allein in der Typnummer — genau der Fall, in dem ein zu grosszuegiges
        // `erkennt` vier Kanaele erfaende, die es nicht gibt.
        assert!(!EL3208.erkennt(Geraetekennung {
            produkt_id: el_produkt_id(3204),
            ..passend
        }));

        // Die Analogausgangsklemme mit derselben Kanalzahl: gleiche Zahl,
        // andere Richtung.
        assert!(!EL3208.erkennt(Geraetekennung {
            produkt_id: el_produkt_id(4008),
            ..passend
        }));

        // Dieselbe Produkt-Id bei einem anderen Hersteller.
        assert!(!EL3208.erkennt(Geraetekennung {
            hersteller_id: 0x0000_0021,
            ..passend
        }));
    }
}
