//! Geraete-Treiber: eine Beschreibung je Klemmentyp.
//!
//! Pro Klemmentyp eine Datei mit der Antwort auf: wie viele Kanaele, welcher
//! Typ (digital oder analog, Ein- oder Ausgang), welche Bytes und Bits im
//! Prozessabbild. Ein neuer Klemmentyp — Beckhoff oder WAGO — bedeutet eine
//! neue Datei hier und keine Aenderung am Kern.
//!
//! # Warum dieses Crate `ha-kern` nicht kennt
//!
//! Laut Abhaengigkeitsregeln in `docs/architektur.md` hat `ha-klemmen` keine
//! internen Abhaengigkeiten. Es fuehrt deshalb mit [`Richtung`] einen eigenen
//! Typ, obwohl `ha-kern` mit `Leserichtung` dasselbe ausdrueckt. Die
//! Uebersetzung macht `ha-quellen`, das beide kennt.
//!
//! Das ist kein Formalismus: der Kern beschreibt, was ein Datenpunkt ist, und
//! dieses Crate beschreibt Bytes und Bits einer Klemme. Wuerden sich die
//! beiden einen Typ teilen, waere die Grenze, die Hardware-Details aus der
//! Fachlogik heraushaelt, an genau einer Stelle durchbrochen — und die naechste
//! Kleinigkeit ginge denselben Weg.
//!
//! # Einen Klemmentyp hinzufuegen
//!
//! Eine neue Datei unter dem Hersteller anlegen, [`Klemmentreiber`]
//! implementieren, und den Treiber in [`TREIBER`] eintragen. Sonst nichts —
//! kein Eingriff am Kern, keine Aenderung an bestehenden Treibern. Die
//! Sammeltests unten pruefen den neuen Treiber automatisch mit.

pub mod beckhoff;

/// Richtung eines Kanals aus Sicht der Steuerung.
///
/// Bewusst **nicht** `non_exhaustive`, wie das Gegenstueck im Kern: eine
/// dritte Richtung muss ueberall einen Uebersetzungsfehler ausloesen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Richtung {
    /// Die Klemme liefert den Wert: Taster, Sensor.
    Eingang,
    /// Die Steuerung gibt den Wert vor: Relais, Triac.
    Ausgang,
}

/// Identitaet, wie ein Geraet sie am Bus meldet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Geraetekennung {
    pub hersteller_id: u32,
    pub produkt_id: u32,
    pub revision: u32,
}

/// Wo ein Kanal im Prozessabbild seiner eigenen Klemme liegt.
///
/// Die Angaben sind **klemmenlokal**: `byte` zaehlt ab dem ersten Byte dieser
/// Klemme, nicht ab dem Anfang des Busabbilds. Wo die Klemme im Gesamtabbild
/// liegt, weiss allein der Adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kanalbelegung {
    /// Nummer wie auf der Klemme aufgedruckt, ab 1.
    pub nummer: u16,
    pub richtung: Richtung,
    /// Byte innerhalb des Prozessabbilds dieser Klemme, ab 0.
    pub byte: usize,
    /// Bit innerhalb des Bytes. 0 ist das niederwertigste.
    pub bit: u8,
}

/// Was ein Klemmentyp ueber sich weiss.
pub trait Klemmentreiber: Sync {
    fn hersteller(&self) -> &'static str;

    /// Typbezeichnung, wie sie auf der Klemme steht: `"EL2008"`.
    fn typ(&self) -> &'static str;

    /// Ob dieser Treiber fuer das gemeldete Geraet zustaendig ist.
    fn erkennt(&self, kennung: Geraetekennung) -> bool;

    /// Alle Kanaele der Klemme, aufsteigend nach Nummer.
    fn kanaele(&self) -> &'static [Kanalbelegung];

    /// Bytes, die die Klemme im Eingangsabbild belegt.
    fn eingangsbytes(&self) -> usize;

    /// Bytes, die die Klemme im Ausgangsabbild belegt.
    fn ausgangsbytes(&self) -> usize;
}

/// Alle bekannten Treiber.
///
/// Ein neuer Klemmentyp: neue Datei, eine Zeile hier. Bewusst eine von Hand
/// gepflegte Liste — eine Abhaengigkeit wie `linkme` oder `inventory`, die das
/// ueber Linker-Abschnitte automatisiert, waere fuer eine Zeile Registrierung
/// nicht zu rechtfertigen.
pub static TREIBER: &[&dyn Klemmentreiber] = &[
    &beckhoff::ek1100::EK1100,
    &beckhoff::el1008::EL1008,
    &beckhoff::el1809::EL1809,
    &beckhoff::el2008::EL2008,
    &beckhoff::el2622::EL2622,
    &beckhoff::el2809::EL2809,
    &beckhoff::el9110::EL9110,
];

/// Sucht den Treiber zu einer gemeldeten Geraetekennung.
///
/// `None` heisst: unbekannter Typ. Das ist kein Fehler — der Adapter fuehrt
/// das Geraet dann ohne Kanaele weiter, damit die Positionen aller
/// nachfolgenden Klemmen stimmen.
pub fn treiber_fuer(kennung: Geraetekennung) -> Option<&'static dyn Klemmentreiber> {
    TREIBER
        .iter()
        .copied()
        .find(|treiber| treiber.erkennt(kennung))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sammeltests ueber alle registrierten Treiber. Ein neuer Treiber wird
    /// dadurch mitgeprueft, ohne dass jemand daran denken muss.
    mod alle_treiber {
        use super::*;

        #[test]
        fn kanaele_liegen_innerhalb_der_angemeldeten_bytes() {
            for treiber in TREIBER {
                for kanal in treiber.kanaele() {
                    let grenze = match kanal.richtung {
                        Richtung::Eingang => treiber.eingangsbytes(),
                        Richtung::Ausgang => treiber.ausgangsbytes(),
                    };
                    assert!(
                        kanal.byte < grenze,
                        "{} Kanal {}: Byte {} liegt ausserhalb der {} angemeldeten Bytes",
                        treiber.typ(),
                        kanal.nummer,
                        kanal.byte,
                        grenze
                    );
                    assert!(
                        kanal.bit < 8,
                        "{} Kanal {}: Bit {} gibt es nicht",
                        treiber.typ(),
                        kanal.nummer,
                        kanal.bit
                    );
                }
            }
        }

        #[test]
        fn keine_zwei_kanaele_auf_derselben_stelle() {
            for treiber in TREIBER {
                let mut belegt = Vec::new();
                for kanal in treiber.kanaele() {
                    let stelle = (kanal.richtung, kanal.byte, kanal.bit);
                    assert!(
                        !belegt.contains(&stelle),
                        "{}: Kanal {} liegt auf derselben Stelle wie ein anderer",
                        treiber.typ(),
                        kanal.nummer
                    );
                    belegt.push(stelle);
                }
            }
        }

        #[test]
        fn kanalnummern_sind_lueckenlos_und_beginnen_bei_eins() {
            for treiber in TREIBER {
                for (index, kanal) in treiber.kanaele().iter().enumerate() {
                    let erwartet = u16::try_from(index + 1).unwrap_or(u16::MAX);
                    assert_eq!(
                        kanal.nummer,
                        erwartet,
                        "{}: Kanalnummern muessen ab 1 lueckenlos aufsteigen",
                        treiber.typ()
                    );
                }
            }
        }

        /// Zwei Treiber duerfen sich nicht fuer dasselbe Geraet zustaendig
        /// fuehlen — sonst entscheidet die Reihenfolge in der Liste.
        #[test]
        fn treiber_ueberschneiden_sich_nicht() {
            for treiber in TREIBER {
                let kennung = Geraetekennung {
                    hersteller_id: beckhoff::HERSTELLER_ID,
                    produkt_id: beispiel_produkt_id(treiber.typ()),
                    revision: 0,
                };
                let zustaendig: Vec<&'static str> = TREIBER
                    .iter()
                    .filter(|anderer| anderer.erkennt(kennung))
                    .map(|anderer| anderer.typ())
                    .collect();
                assert_eq!(
                    zustaendig,
                    vec![treiber.typ()],
                    "genau ein Treiber muss zustaendig sein"
                );
            }
        }

        fn beispiel_produkt_id(typ: &str) -> u32 {
            match typ {
                "EK1100" => beckhoff::ek_produkt_id(1100),
                "EL1008" => beckhoff::el_produkt_id(1008),
                "EL1809" => beckhoff::el_produkt_id(1809),
                "EL2008" => beckhoff::el_produkt_id(2008),
                "EL2622" => beckhoff::el_produkt_id(2622),
                "EL2809" => beckhoff::el_produkt_id(2809),
                "EL9110" => beckhoff::el_produkt_id(9110),
                sonst => panic!("Treiber {sonst} im Test nicht eingetragen"),
            }
        }
    }

    #[test]
    fn unbekanntes_geraet_hat_keinen_treiber() {
        let fremd = Geraetekennung {
            hersteller_id: 0xdead_beef,
            produkt_id: 0x0000_0001,
            revision: 0,
        };

        assert!(treiber_fuer(fremd).is_none());
    }

    #[test]
    fn bekanntes_geraet_findet_seinen_treiber() {
        let el2008 = Geraetekennung {
            hersteller_id: beckhoff::HERSTELLER_ID,
            produkt_id: beckhoff::el_produkt_id(2008),
            revision: 0,
        };

        assert_eq!(treiber_fuer(el2008).map(|t| t.typ()), Some("EL2008"));
    }
}
