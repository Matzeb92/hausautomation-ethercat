//! EL3204 — 4 Kanaele Widerstandsmessung, PT100/PT1000 (RTD), 16 Bit.
//!
//! Prozessabbild: 16 Byte Eingang, kein Ausgang. Je Kanal **vier** Byte —
//! erst das Statuswort, dann das Datenwort:
//!
//! ```text
//! Byte  0  1 | 2  3 || 4  5 | 6  7 || 8  9 | 10 11 || 12 13 | 14 15
//!    Status  | Wert ||  Status | Wert || …
//!    Kanal 1        ||  Kanal 2      || Kanal 3     || Kanal 4
//! ```
//!
//! Damit ist diese Klemme der Grund, aus dem es neben der Bittabelle eine
//! zweite Tabelle gibt: ein Bit je Kanal trifft hier nicht mehr zu.
//!
//! # Das Statuswort
//!
//! Sechzehn Bit, von denen vier hier zaehlen:
//!
//! | Bit | Bedeutung |
//! |---|---|
//! | 0 | `Underrange` — Messbereich unterschritten, Kurzschluss |
//! | 1 | `Overrange` — Messbereich ueberschritten, Fuehler gebrochen |
//! | 6 | `Error` — Prozessdatum ungueltig (Drahtbruch, Ueber-, Unterbereich) |
//! | 14 | `TxPDO State` — 0 heisst gueltig, 1 heisst ungueltig |
//!
//! Bit 2 bis 5 sind die frei einstellbaren Grenzwertmelder `Limit 1` und
//! `Limit 2` der Klemme, Bit 15 ist `TxPDO Toggle`. Beides sagt nichts
//! darueber, ob der Messwert gilt, und geht deshalb nicht in die Maske ein.
//!
//! Ist eines der vier gesetzt, meldet der Adapter den Kanal als **unbekannt**.
//! Das ist keine Erfindung dieses Treibers, sondern die vorhandene Lesart:
//! `None` heisst unbekannt und ist nicht null. Ein gebrochener Fuehler meldet
//! Ueberbereich, und `3276,7 °C` durchzureichen hiesse, eine Zahl auszugeben,
//! die aussieht wie eine Messung.
//!
//! # PT100 oder PT1000 ist eine Einstellung der Klemme, kein Treiber
//!
//! Ab Werk misst die EL3204 PT100. Welcher Fuehlertyp gilt, steht in
//! `0x80n0:19` („RTD Element") und wird ueber CoE gesetzt — **dieses Projekt
//! schreibt keine CoE-Objekte.** Wer PT1000 anklemmt, muss die Klemme einmal
//! umstellen; siehe `docs/hardware.md`.
//!
//! Fuer den Treiber aendert das nichts: Prozessabbild und Aufloesung sind
//! dieselben, ein Digit ist in beiden Faellen 0,1 °C. Die Einstellung
//! entscheidet, **was** gemessen wird, nicht, wie es im Abbild liegt.

use crate::beckhoff::{el_produkt_id, HERSTELLER, HERSTELLER_ID};
use crate::{
    Analogbelegung, Geraetekennung, Kanalbelegung, Klemmentreiber, Richtung, Skala, Statusbelegung,
};

pub struct El3204;

/// Die Ausfertigung, die in der Treiberliste steht.
pub const EL3204: El3204 = El3204;

const TYP: &str = "EL3204";
const PRODUKT_ID: u32 = el_produkt_id(3204);
const EINGANGSBYTES: usize = 16;

/// `Underrange | Overrange | Error | TxPDO State`.
const UNGUELTIG: u16 = 0x4043;

/// Ein Digit ist 0,1 °C, ein Tausendstel-Grad ist also das Hundertfache.
///
/// Der Rohbereich ist der volle `i16`: anders als bei einem Ausgang wird hier
/// nichts hineingeschrieben, und was die Klemme bei Ueberbereich meldet, soll
/// nicht durch ein Kappen zu einer plausiblen Zahl werden. Ungueltig ist
/// ungueltig, und das sagt das Statuswort.
const SKALA: Skala = Skala {
    zaehler: 100,
    nenner: 1,
    roh_min: i16::MIN,
    roh_max: i16::MAX,
    einheit: "°C",
};

/// Ausgeschrieben statt gerechnet, wie bei den digitalen Treibern. Hier sind
/// es zwei Zahlen je Zeile statt einer, und genau deshalb steht die Tabelle da:
/// Statusbyte und Datenbyte zu vertauschen waere im laufenden Betrieb eine
/// Temperatur, die aussieht, als komme sie vom Fuehler.
///
/// `rustfmt::skip`, damit die Tabelle eine Tabelle bleibt.
#[rustfmt::skip]
const KANAELE: &[Analogbelegung] = &[
    Analogbelegung { nummer: 1, richtung: Richtung::Eingang, byte: 2,  status: Some(Statusbelegung { byte: 0,  ungueltig: UNGUELTIG }), skala: SKALA },
    Analogbelegung { nummer: 2, richtung: Richtung::Eingang, byte: 6,  status: Some(Statusbelegung { byte: 4,  ungueltig: UNGUELTIG }), skala: SKALA },
    Analogbelegung { nummer: 3, richtung: Richtung::Eingang, byte: 10, status: Some(Statusbelegung { byte: 8,  ungueltig: UNGUELTIG }), skala: SKALA },
    Analogbelegung { nummer: 4, richtung: Richtung::Eingang, byte: 14, status: Some(Statusbelegung { byte: 12, ungueltig: UNGUELTIG }), skala: SKALA },
];

impl Klemmentreiber for El3204 {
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
    /// ihrem Messwert und nicht neben ihn. Als eigene Kanaele haette der Nutzer
    /// vier Temperaturen und zweiunddreissig namenlose Bits vor sich.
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
        assert_eq!(EL3204.eingangsbytes(), 16);
        assert_eq!(EL3204.ausgangsbytes(), 0);
        assert_eq!(EL3204.analogkanaele().len(), 4);
        assert!(EL3204.kanaele().is_empty());
    }

    /// Vier Byte je Kanal, Statuswort vor Datenwort. Die Zeile, die beim
    /// Abtippen am ehesten verrutscht.
    #[test]
    fn jeder_kanal_liegt_vier_byte_hinter_dem_vorigen() {
        for (index, kanal) in EL3204.analogkanaele().iter().enumerate() {
            let status = kanal.status.expect("die EL3204 fuehrt ein Statuswort");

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
        assert!(EL3204
            .analogkanaele()
            .iter()
            .all(|kanal| kanal.richtung == Richtung::Eingang));
    }

    /// Ein Digit ist 0,1 °C: 215 Digits sind 21,5 °C, also 21 500 Tausendstel.
    #[test]
    fn ein_digit_ist_ein_zehntelgrad() {
        let skala = EL3204.analogkanaele()[0].skala;

        assert_eq!(
            i64::from(215) * i64::from(skala.zaehler) / i64::from(skala.nenner),
            21_500
        );
        assert_eq!(skala.einheit, "°C");
    }

    /// Die vier Bits, bei denen der Messwert nicht gilt — und die zwei
    /// Gruppen, bei denen er gilt.
    #[test]
    fn die_ungueltig_maske_traegt_genau_die_vier_bits() {
        let status = EL3204.analogkanaele()[0]
            .status
            .expect("die EL3204 fuehrt ein Statuswort");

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
            produkt_id: 0x0c84_3052,
            revision: 0x0016_0000,
        };
        assert!(EL3204.erkennt(passend));

        // Andere Revision, dieselbe Klemme.
        assert!(EL3204.erkennt(Geraetekennung {
            revision: 0x0010_0000,
            ..passend
        }));

        // Die Analogausgangsklemme mit derselben Kanalzahl.
        assert!(!EL3204.erkennt(Geraetekennung {
            produkt_id: 0x0fa4_3052,
            ..passend
        }));

        // Dieselbe Produkt-Id bei einem anderen Hersteller.
        assert!(!EL3204.erkennt(Geraetekennung {
            hersteller_id: 0x0000_0021,
            ..passend
        }));
    }
}
