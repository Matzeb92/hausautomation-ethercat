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

/// Wo ein **analoger** Kanal im Prozessabbild seiner Klemme liegt.
///
/// # Warum das eine zweite Tabelle ist und keine erweiterte erste
///
/// Weil ein digitaler Kanal wirklich ein Bit ist und nicht ein Sonderfall von
/// etwas Allgemeinerem. Haette [`Kanalbelegung`] ein Feld bekommen, das bei
/// jeder digitalen Klemme „ein Bit, wie immer" sagt, waeren sieben Treiber
/// umgeschrieben worden, um in jeder Zeile dasselbe zu wiederholen — und die
/// Tabellen, die sich neben das Datenblatt legen lassen sollen, waeren
/// breiter und nicht klarer geworden.
///
/// So bleibt jede der beiden Tabellen das, was sie beschreibt. Ein Treiber
/// fuehrt die eine, die andere oder beide; [`Klemmentreiber::analogkanaele`]
/// hat eine leere Vorgabe, damit eine rein digitale Klemme nichts davon
/// bemerkt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Analogbelegung {
    /// Nummer wie auf der Klemme aufgedruckt, ab 1 — dieselbe Zaehlung wie in
    /// [`Kanalbelegung`]. Eine Klemme mit beiden Arten zaehlt durch.
    pub nummer: u16,
    pub richtung: Richtung,
    /// Erstes Byte des Datenworts, klemmenlokal. Zwei Byte, `i16`, little
    /// endian — so liegt EtherCAT auf dem Draht.
    pub byte: usize,
    /// Wo das Statuswort steht. `None`, wenn die Klemme keines fuehrt.
    pub status: Option<Statusbelegung>,
    pub skala: Skala,
}

/// Das Statuswort eines Analogkanals.
///
/// Beckhoff legt vor jedes Datenwort ein Statuswort, in dem die Klemme sagt,
/// was sie von ihrer eigenen Messung haelt: Messbereich unter- oder
/// ueberschritten, Fuehler gebrochen, Daten ungueltig. Diese Auskunft
/// wegzuwerfen und die Zahl trotzdem durchzureichen, waere die gefaehrlichere
/// Wahl — ein gebrochener PT1000 meldet Ueberbereich, und `3276,7 °C` sieht aus
/// wie eine Messung.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Statusbelegung {
    /// Erstes Byte des Statusworts, klemmenlokal. Zwei Byte, little endian.
    pub byte: usize,
    /// Bits, bei denen der Messwert **nicht gilt**.
    ///
    /// Ist eines davon gesetzt, meldet der Adapter den Kanal als unbekannt —
    /// also `None`, und `None` ist nicht `0`.
    pub ungueltig: u16,
}

/// Wie aus dem Rohwert der Klemme ein Wert in ihrer Einheit wird.
///
/// `tausendstel = roh * zaehler / nenner`, gerechnet in `i64`.
///
/// Die EL3204 liefert ein Digit je 0,1 °C: `zaehler` 100, `nenner` 1. Die
/// EL4004 nimmt `0..32767` fuer `0..10 V`, in Prozent also `zaehler` 100 000,
/// `nenner` 32 767. Beides ganzzahlig — im Takt wird nicht mit Gleitkomma
/// gerechnet.
///
/// # „Prozent" heisst Anteil am Rohbereich, nicht Anteil am Strom
///
/// Die Rechnung ist eine **Gerade durch den Ursprung** — ein Feld fuer einen
/// Versatz gibt es nicht. Bei einer Klemme mit **Lebendnull** (4–20 mA, wo der
/// Messbereich erst bei 4 mA beginnt) heisst `0 %` deshalb `4 mA` und nicht
/// `0 mA`: ausgewiesen wird der Anteil am Rohbereich der Klemme, nicht der
/// Strom in der Schleife.
///
/// Wer beides verwechselt, liegt am unteren Ende um volle **20 Prozentpunkte**
/// daneben, denn `4 mA` sind ein Fuenftel von `20 mA`. `20 %` dieser Skala sind
/// `7,2 mA`; wer sie als „ein Fuenftel des Stroms" liest, kommt auf `4 mA` und
/// damit auf den unteren Anschlag — also auf `0 %`.
///
/// Betroffen sind [`beckhoff::el3054`] und [`beckhoff::el3058`]. Wo der Strom
/// selbst zaehlt, gehoert ein Versatzfeld hierher und keine Umrechnung im Kopf
/// des Lesers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Skala {
    pub zaehler: i32,
    pub nenner: i32,
    /// Was die Klemme annimmt (Ausgang) beziehungsweise liefern kann (Eingang).
    ///
    /// Der Adapter kappt hierauf, bevor er schreibt. Das ist **keine zweite
    /// Sicherheitsschicht**: dieser Bereich ist, was die Klemme physisch
    /// hergibt, und er ist nie weiter als der Bereich, den der Nutzer
    /// eingetragen hat, sondern immer enger oder gleich. Die Regel bleibt in
    /// `ha-sicherheit`; hier wird nur verhindert, dass ein `i16` umlaeuft.
    pub roh_min: i16,
    pub roh_max: i16,
    /// Einheit zur Anzeige: `"°C"`, `"%"`. Reine Beschriftung — gerechnet wird
    /// damit nirgends.
    pub einheit: &'static str,
}

/// Was ein Klemmentyp ueber sich weiss.
pub trait Klemmentreiber: Sync {
    fn hersteller(&self) -> &'static str;

    /// Typbezeichnung, wie sie auf der Klemme steht: `"EL2008"`.
    fn typ(&self) -> &'static str;

    /// Ob dieser Treiber fuer das gemeldete Geraet zustaendig ist.
    fn erkennt(&self, kennung: Geraetekennung) -> bool;

    /// Alle **digitalen** Kanaele der Klemme, aufsteigend nach Nummer.
    fn kanaele(&self) -> &'static [Kanalbelegung];

    /// Alle **analogen** Kanaele der Klemme, aufsteigend nach Nummer.
    ///
    /// Vorgabe: keine. Eine rein digitale Klemme schreibt dazu nichts hin —
    /// deshalb hat das Hinzukommen der Analogklemmen an keinem der digitalen
    /// Treiber eine Zeile gekostet.
    fn analogkanaele(&self) -> &'static [Analogbelegung] {
        &[]
    }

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
    &beckhoff::el3054::EL3054,
    &beckhoff::el3058::EL3058,
    &beckhoff::el3204::EL3204,
    &beckhoff::el3208::EL3208,
    &beckhoff::el4004::EL4004,
    &beckhoff::el4008::EL4008,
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
    /// dadurch mitgeprueft, ohne dass jemand daran denken muss — und seit es
    /// analoge Klemmen gibt, gilt das fuer **beide** Kanaltabellen.
    mod alle_treiber {
        use super::*;

        /// Jede Stelle, die ein Treiber im Prozessabbild beansprucht:
        /// Richtung, Byte, Bit — dazu die Kanalnummer, damit ein Fehlschlag
        /// sagen kann, wer sich ins Gehege kommt.
        ///
        /// Ein digitaler Kanal beansprucht ein Bit. Ein **analoger**
        /// beansprucht seine zwei Byte ganz, und wenn er ein Statuswort fuehrt,
        /// dessen zwei Byte dazu. So laesst sich mit derselben Rechnung
        /// pruefen, dass kein Datenwort ueber einem Bit liegt.
        fn belegte_stellen(treiber: &dyn Klemmentreiber) -> Vec<(Richtung, usize, u8, u16)> {
            let mut stellen = Vec::new();

            for kanal in treiber.kanaele() {
                stellen.push((kanal.richtung, kanal.byte, kanal.bit, kanal.nummer));
            }

            for kanal in treiber.analogkanaele() {
                let woerter = kanal
                    .status
                    .map(|status| vec![kanal.byte, status.byte])
                    .unwrap_or_else(|| vec![kanal.byte]);
                for wort in woerter {
                    for byte in [wort, wort + 1] {
                        for bit in 0..8 {
                            stellen.push((kanal.richtung, byte, bit, kanal.nummer));
                        }
                    }
                }
            }

            stellen
        }

        /// Alle Kanalnummern eines Treibers, digitale und analoge zusammen, in
        /// der Reihenfolge, in der sie in den Tabellen stehen.
        fn kanalnummern(treiber: &dyn Klemmentreiber) -> Vec<u16> {
            treiber
                .kanaele()
                .iter()
                .map(|kanal| kanal.nummer)
                .chain(treiber.analogkanaele().iter().map(|kanal| kanal.nummer))
                .collect()
        }

        #[test]
        fn kanaele_liegen_innerhalb_der_angemeldeten_bytes() {
            for treiber in TREIBER {
                for (richtung, byte, bit, nummer) in belegte_stellen(*treiber) {
                    let grenze = match richtung {
                        Richtung::Eingang => treiber.eingangsbytes(),
                        Richtung::Ausgang => treiber.ausgangsbytes(),
                    };
                    assert!(
                        byte < grenze,
                        "{} Kanal {}: Byte {} liegt ausserhalb der {} angemeldeten Bytes",
                        treiber.typ(),
                        nummer,
                        byte,
                        grenze
                    );
                    assert!(
                        bit < 8,
                        "{} Kanal {}: Bit {} gibt es nicht",
                        treiber.typ(),
                        nummer,
                        bit
                    );
                }
            }
        }

        /// Deckt seit den Analogklemmen einen Fall mit ab, den es vorher nicht
        /// gab: ein Datenwort, das ueber einem digitalen Bit derselben Klemme
        /// liegt, oder ein Statuswort ueber seinem eigenen Messwert.
        #[test]
        fn keine_zwei_kanaele_auf_derselben_stelle() {
            for treiber in TREIBER {
                let mut belegt = Vec::new();
                for (richtung, byte, bit, nummer) in belegte_stellen(*treiber) {
                    let stelle = (richtung, byte, bit);
                    assert!(
                        !belegt.contains(&stelle),
                        "{}: Kanal {} liegt auf derselben Stelle wie ein anderer",
                        treiber.typ(),
                        nummer
                    );
                    belegt.push(stelle);
                }
            }
        }

        #[test]
        fn kanalnummern_sind_lueckenlos_und_beginnen_bei_eins() {
            for treiber in TREIBER {
                for (index, nummer) in kanalnummern(*treiber).iter().enumerate() {
                    let erwartet = u16::try_from(index + 1).unwrap_or(u16::MAX);
                    assert_eq!(
                        *nummer,
                        erwartet,
                        "{}: Kanalnummern muessen ab 1 lueckenlos aufsteigen",
                        treiber.typ()
                    );
                }
            }
        }

        /// Eine Skala, mit der sich nicht rechnen laesst, faellt sonst erst am
        /// Bus auf — und dort als Division durch null im Takt.
        #[test]
        fn jede_skala_laesst_sich_rechnen() {
            for treiber in TREIBER {
                for kanal in treiber.analogkanaele() {
                    assert_ne!(
                        kanal.skala.nenner,
                        0,
                        "{} Kanal {}: Nenner null",
                        treiber.typ(),
                        kanal.nummer
                    );
                    assert!(
                        kanal.skala.roh_min <= kanal.skala.roh_max,
                        "{} Kanal {}: leerer Rohbereich",
                        treiber.typ(),
                        kanal.nummer
                    );
                    assert!(
                        !kanal.skala.einheit.is_empty(),
                        "{} Kanal {}: Einheit fehlt",
                        treiber.typ(),
                        kanal.nummer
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
                "EL3054" => beckhoff::el_produkt_id(3054),
                "EL3058" => beckhoff::el_produkt_id(3058),
                "EL3204" => beckhoff::el_produkt_id(3204),
                "EL3208" => beckhoff::el_produkt_id(3208),
                "EL4004" => beckhoff::el_produkt_id(4004),
                "EL4008" => beckhoff::el_produkt_id(4008),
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
