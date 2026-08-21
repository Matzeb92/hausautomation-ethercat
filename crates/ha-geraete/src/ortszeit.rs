//! Kalendertage und der Weg zwischen Ortszeit und Unix-Zeit.
//!
//! # Warum die Ortszeit hereingereicht wird
//!
//! Ein Zeitplan um 20:00 meint 20 Uhr **hier**, und im Sommer ist das ein
//! anderer Augenblick als im Winter. Welcher, weiss allein die
//! Zeitzonendatenbank des Betriebssystems — sie kennt die Umstellungstermine
//! und wird gepflegt, auch wenn sich ein Gesetzgeber umentscheidet. Diese
//! Auskunft ist damit eine **Quelle wie der Bus**: sie steht hier als Port
//! ([`Ortszeit`]), und wer sie beantwortet, steht anderswo.
//!
//! Das hat denselben Grund wie das Trait `Quelle` in `ha-kern`: die Fachlogik
//! bleibt ohne Uhr und ohne Datenbank pruefbar. Die Umstellungsnaechte werden
//! deshalb hier gegen eine Attrappe geprueft und nicht gegen die Zeitzone des
//! Rechners, auf dem der Test zufaellig laeuft.
//!
//! # Was hier trotzdem selbst gerechnet wird
//!
//! Alles, was **ohne** Zeitzone stimmt: der Wochentag eines Kalendertags, der
//! Vortag, der Folgetag. Das ist reine Kalenderrechnung — sie kennt keine
//! Sommerzeit, weil ein Kalendertag keine hat.

use std::fmt;

/// Ein Tag im buergerlichen Kalender. Ohne Uhrzeit, ohne Zeitzone.
///
/// # Warum das kein Zeitpunkt ist
///
/// Weil ein Kalendertag keiner ist. „21. August" ist ein Zeitraum, dessen
/// Anfang und Ende von der Zeitzone abhaengen; erst
/// [`Ortszeit::zusammensetzen`] macht daraus einen Augenblick. Die Trennung
/// haelt die beiden Dinge auseinander, die sonst laufend verwechselt werden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Kalendertag {
    pub jahr: i32,
    pub monat: u8,
    pub tag: u8,
}

impl Kalendertag {
    /// Weist zurueck, was kein Tag ist — den 31. Februar etwa.
    pub fn neu(jahr: i32, monat: u8, tag: u8) -> Option<Self> {
        if !(1..=12).contains(&monat) || tag == 0 || tag > tage_im_monat(jahr, monat) {
            return None;
        }
        Some(Self { jahr, monat, tag })
    }

    /// Tage seit dem 1. Januar 1970, negativ davor.
    ///
    /// Nach dem Verfahren von Howard Hinnant: es kommt ohne Schleife und ohne
    /// Tabelle aus und gilt fuer jeden Tag des gregorianischen Kalenders. Der
    /// Umweg ueber diese Zahl ist der Grund, warum Vortag, Folgetag und
    /// Wochentag hier nur je eine Zeile sind.
    pub fn tageszahl(self) -> i64 {
        let jahr = i64::from(self.jahr) - i64::from(self.monat <= 2);
        let monat = i64::from(self.monat);
        let aera = jahr.div_euclid(400);
        let jahr_in_aera = jahr - aera * 400;
        let tag_im_jahr =
            (153 * (monat + if monat > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(self.tag) - 1;
        let tag_in_aera = jahr_in_aera * 365 + jahr_in_aera / 4 - jahr_in_aera / 100 + tag_im_jahr;
        aera * 146_097 + tag_in_aera - 719_468
    }

    /// Die Umkehrung von [`Kalendertag::tageszahl`].
    pub fn aus_tageszahl(tage: i64) -> Self {
        let tage = tage + 719_468;
        let aera = tage.div_euclid(146_097);
        let tag_in_aera = tage - aera * 146_097;
        let jahr_in_aera = (tag_in_aera - tag_in_aera / 1_460 + tag_in_aera / 36_524
            - tag_in_aera / 146_096)
            / 365;
        let jahr = jahr_in_aera + aera * 400;
        let tag_im_jahr =
            tag_in_aera - (365 * jahr_in_aera + jahr_in_aera / 4 - jahr_in_aera / 100);
        let monat_verschoben = (5 * tag_im_jahr + 2) / 153;
        let tag = tag_im_jahr - (153 * monat_verschoben + 2) / 5 + 1;
        let monat = monat_verschoben + if monat_verschoben < 10 { 3 } else { -9 };
        Self {
            jahr: (jahr + i64::from(monat <= 2)) as i32,
            monat: monat as u8,
            tag: tag as u8,
        }
    }

    pub fn vortag(self) -> Self {
        Self::aus_tageszahl(self.tageszahl() - 1)
    }

    pub fn folgetag(self) -> Self {
        Self::aus_tageszahl(self.tageszahl() + 1)
    }

    /// Der Wochentag. Der 1. Januar 1970 war ein Donnerstag.
    pub fn wochentag(self) -> Wochentag {
        Wochentag::aus_zahl((self.tageszahl() + 3).rem_euclid(7) as u8)
    }
}

impl fmt::Display for Kalendertag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.jahr, self.monat, self.tag)
    }
}

fn tage_im_monat(jahr: i32, monat: u8) -> u8 {
    match monat {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if schaltjahr(jahr) => 29,
        2 => 28,
        _ => 0,
    }
}

fn schaltjahr(jahr: i32) -> bool {
    (jahr % 4 == 0 && jahr % 100 != 0) || jahr % 400 == 0
}

/// Ein Wochentag, Montag zuerst.
///
/// Bewusst **nicht** `non_exhaustive` — wie alles hier. Die Reihenfolge ist
/// die des Kalenders und zugleich die der Bits in [`Wochentage`]:
/// Montag ist Bit 0.
///
/// [`Wochentage`]: crate::zeitplan::Wochentage
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Wochentag {
    Montag,
    Dienstag,
    Mittwoch,
    Donnerstag,
    Freitag,
    Samstag,
    Sonntag,
}

impl Wochentag {
    pub const ALLE: [Wochentag; 7] = [
        Self::Montag,
        Self::Dienstag,
        Self::Mittwoch,
        Self::Donnerstag,
        Self::Freitag,
        Self::Samstag,
        Self::Sonntag,
    ];

    /// 0 ist Montag.
    pub fn aus_zahl(zahl: u8) -> Self {
        Self::ALLE[usize::from(zahl % 7)]
    }

    /// 0 ist Montag.
    pub fn zahl(self) -> u8 {
        Self::ALLE
            .iter()
            .position(|tag| *tag == self)
            .unwrap_or_default() as u8
    }
}

/// Ein Augenblick, wie ihn eine Uhr an der Wand zeigt.
///
/// Sekunden fehlen mit Absicht: ein Zeitplan wird auf die Minute eingestellt,
/// und was feiner ist, gibt es hier nicht zu entscheiden.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ortszeitpunkt {
    pub tag: Kalendertag,
    pub stunde: u8,
    pub minute: u8,
}

/// Die Auskunft ueber die Ortszeit — der Port zur Zeitzonendatenbank.
///
/// Zwei Fragen, mehr braucht ein Zeitplan nicht: *welchen Tag und welche
/// Uhrzeit zeigt die Uhr in diesem Augenblick*, und *welcher Augenblick ist
/// gemeint, wenn die Uhr diesen Tag und diese Uhrzeit zeigt*.
///
/// # Warum beide Richtungen fehlschlagen duerfen
///
/// Die Rueckrichtung hat zwei Naehte, an denen sie reisst, und beide sind
/// echte Tage im Kalender:
///
/// - **Im Fruehjahr** springt die Uhr von 2 auf 3. Ein Zeitplan um 02:30 meint
///   an diesem Tag einen Augenblick, den es nicht gibt.
/// - **Im Herbst** laeuft dieselbe Stunde zweimal. 02:30 gibt es doppelt.
///
/// Was daraus wird, entscheidet der Beantworter — nicht dieser Port. Er darf
/// dabei auch `None` sagen; ein Zeitplan, der an diesem einen Tag nicht
/// ausloest, ist besser als eine geratene Uhrzeit.
pub trait Ortszeit {
    fn zerlegen(&self, zeitpunkt: i64) -> Option<Ortszeitpunkt>;

    fn zusammensetzen(&self, tag: Kalendertag, stunde: u8, minute: u8) -> Option<i64>;
}

#[cfg(test)]
pub(crate) mod pruefuhr {
    //! Eine Attrappe mit den Regeln Mitteleuropas: UTC+1, im Sommer UTC+2.
    //!
    //! Die Umstellung liegt am letzten Sonntag im Maerz und im Oktober,
    //! jeweils um 01:00 Weltzeit — so steht es in der Richtlinie, und so
    //! rechnet auch die Zeitzonendatenbank.
    //!
    //! # Wozu eine eigene Uhr im Test
    //!
    //! Damit die Umstellungsnaechte geprueft werden koennen, ohne dass der
    //! Rechner, auf dem der Test laeuft, in Mitteleuropa stehen muss. Die
    //! echte Auskunft kommt vom Betriebssystem; hier geht es um die Fachlogik
    //! darueber.

    use super::{Kalendertag, Ortszeit, Ortszeitpunkt};

    pub struct Mitteleuropa;

    impl Mitteleuropa {
        /// Der Augenblick der Umstellung, in Unix-Sekunden.
        fn umstellung(jahr: i32, monat: u8) -> i64 {
            // Rueckwaerts vom Monatsletzten zum Sonntag.
            let letzter = match monat {
                3 => Kalendertag::neu(jahr, 3, 31),
                _ => Kalendertag::neu(jahr, 10, 31),
            }
            .expect("Monatsletzter");
            let zurueck = i64::from(letzter.wochentag().zahl() + 1) % 7;
            let sonntag = Kalendertag::aus_tageszahl(letzter.tageszahl() - zurueck);
            sonntag.tageszahl() * 86_400 + 3_600
        }

        fn sommerzeit(zeitpunkt: i64) -> bool {
            let jahr = super::Kalendertag::aus_tageszahl(zeitpunkt.div_euclid(86_400)).jahr;
            zeitpunkt >= Self::umstellung(jahr, 3) && zeitpunkt < Self::umstellung(jahr, 10)
        }

        pub fn versatz(zeitpunkt: i64) -> i64 {
            if Self::sommerzeit(zeitpunkt) {
                7_200
            } else {
                3_600
            }
        }
    }

    impl Ortszeit for Mitteleuropa {
        fn zerlegen(&self, zeitpunkt: i64) -> Option<Ortszeitpunkt> {
            let ortszeit = zeitpunkt + Self::versatz(zeitpunkt);
            let am_tag = ortszeit.rem_euclid(86_400);
            Some(Ortszeitpunkt {
                tag: Kalendertag::aus_tageszahl(ortszeit.div_euclid(86_400)),
                stunde: (am_tag / 3_600) as u8,
                minute: ((am_tag % 3_600) / 60) as u8,
            })
        }

        fn zusammensetzen(&self, tag: Kalendertag, stunde: u8, minute: u8) -> Option<i64> {
            let ortszeit =
                tag.tageszahl() * 86_400 + i64::from(stunde) * 3_600 + i64::from(minute) * 60;
            // Wie mktime: erst mit dem Versatz raten, der vor Ort gilt, dann
            // mit dem, der zum Ergebnis gehoert. In einer Umstellungsnacht
            // faellt beides auseinander, und dann gilt der zweite — dieselbe
            // Wahl, die die C-Bibliothek trifft.
            let geschaetzt = ortszeit - Self::versatz(ortszeit);
            Some(ortszeit - Self::versatz(geschaetzt))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::pruefuhr::Mitteleuropa;
    use super::*;

    #[test]
    fn die_tageszahl_geht_hin_und_zurueck() {
        for tage in [-20_000i64, -1, 0, 1, 10_957, 20_686, 40_000] {
            let tag = Kalendertag::aus_tageszahl(tage);
            assert_eq!(tag.tageszahl(), tage, "{tag}");
        }
    }

    #[test]
    fn bekannte_tage_stehen_richtig() {
        assert_eq!(
            Kalendertag::aus_tageszahl(0),
            Kalendertag::neu(1970, 1, 1).expect("Tag")
        );
        assert_eq!(Kalendertag::neu(2026, 8, 21).expect("Tag").tageszahl(), 20_686);
        // Der 1. Januar 1970 war ein Donnerstag, der 21. August 2026 ein Freitag.
        assert_eq!(
            Kalendertag::neu(1970, 1, 1).expect("Tag").wochentag(),
            Wochentag::Donnerstag
        );
        assert_eq!(
            Kalendertag::neu(2026, 8, 21).expect("Tag").wochentag(),
            Wochentag::Freitag
        );
    }

    #[test]
    fn ueber_den_monatswechsel_und_den_schalttag() {
        let ende_februar = Kalendertag::neu(2024, 2, 28).expect("Tag");
        assert_eq!(ende_februar.folgetag(), Kalendertag::neu(2024, 2, 29).expect("Tag"));
        assert_eq!(
            ende_februar.folgetag().folgetag(),
            Kalendertag::neu(2024, 3, 1).expect("Tag")
        );
        // 2026 ist kein Schaltjahr.
        assert_eq!(
            Kalendertag::neu(2026, 3, 1).expect("Tag").vortag(),
            Kalendertag::neu(2026, 2, 28).expect("Tag")
        );
        assert!(Kalendertag::neu(2026, 2, 29).is_none());
        assert!(Kalendertag::neu(2026, 13, 1).is_none());
        assert!(Kalendertag::neu(2026, 4, 31).is_none());
    }

    #[test]
    fn die_pruefuhr_stellt_um_wie_mitteleuropa() {
        let uhr = Mitteleuropa;
        // 2026: Umstellung am 29. Maerz und am 25. Oktober.
        let winter = uhr
            .zusammensetzen(Kalendertag::neu(2026, 1, 15).expect("Tag"), 12, 0)
            .expect("Winter");
        let sommer = uhr
            .zusammensetzen(Kalendertag::neu(2026, 7, 15).expect("Tag"), 12, 0)
            .expect("Sommer");
        assert_eq!(uhr.zerlegen(winter).expect("zerlegen").stunde, 12);
        assert_eq!(uhr.zerlegen(sommer).expect("zerlegen").stunde, 12);
        // Zwoelf Uhr im Sommer ist eine Stunde frueher in Weltzeit als im
        // Winter — daran haengt der ganze Sinn der Uebung.
        assert_eq!(winter.rem_euclid(86_400), 11 * 3_600);
        assert_eq!(sommer.rem_euclid(86_400), 10 * 3_600);
    }

    #[test]
    fn in_der_umstellungsnacht_bleibt_es_bei_einem_zeitpunkt() {
        let uhr = Mitteleuropa;
        // Die Stunde 02:00–03:00 gibt es am 29. Maerz 2026 nicht. Was
        // herauskommt, ist ein einziger Zeitpunkt und keine Panik.
        let fruehjahr = uhr
            .zusammensetzen(Kalendertag::neu(2026, 3, 29).expect("Tag"), 2, 30)
            .expect("Fruehjahr");
        assert!(fruehjahr > 0);
        // Und am 25. Oktober gibt es sie zweimal; auch dann genau ein Ergebnis.
        let herbst = uhr
            .zusammensetzen(Kalendertag::neu(2026, 10, 25).expect("Tag"), 2, 30)
            .expect("Herbst");
        assert!(herbst > 0);
    }
}
