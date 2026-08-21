//! Sonnenauf- und -untergang aus Koordinaten und Tag.
//!
//! Gerechnet nach dem Verfahren des NOAA Solar Calculator: mittlere
//! Sonnenlaenge, Mittelpunktsgleichung, Zeitgleichung, Stundenwinkel. Das
//! Ergebnis ist unmittelbar ein **Unix-Zeitpunkt** — eine Zeitzone kommt darin
//! nicht vor und wird auch nicht gebraucht. Sie beantwortet allein zwei andere
//! Fragen: *welcher* Kalendertag gemeint ist (das steht im Anker, siehe
//! [`sonnenereignis`]) und wie das Ergebnis auf dem Panel aussieht.
//!
//! # Wie genau das ist
//!
//! Unter einer Minute bei unseren Breiten. Das reicht fuer einen Rollladen um
//! Laengen und ist zugleich die Grenze dessen, was das Verfahren verspricht:
//! es rechnet mit einer mittleren Refraktion von 34 Bogenminuten. Wie weit die
//! Sonne beim Aufgang wirklich gehoben erscheint, haengt an Luftdruck und
//! Temperatur und ist keine Frage der Rechnung, sondern des Wetters.
//!
//! Nicht beruecksichtigt ist die **Hoehe des Standorts**. Auf einem Berg geht
//! die Sonne frueher auf; bei 300 m sind das gut zwei Minuten. Eine
//! Hoehenangabe waere ein drittes Feld in der Einrichtung fuer eine
//! Verschiebung, die unter dem liegt, was ein Versatz in Minuten ohnehin
//! einstellt.
//!
//! # Warum keine Fremdbibliothek
//!
//! Weil das Verfahren abgeschlossen ist: achtzig Zeilen Formeln, die sich seit
//! Jahrzehnten nicht geaendert haben und die keine Zeitzonendatenbank, kein
//! Netz und keine Pflege brauchen. Eine Abhaengigkeit dafuer waere teurer als
//! die Rechnung.

use std::f64::consts::PI;

use crate::ortszeit::{Kalendertag, Ortszeit};

/// Welches der beiden taeglichen Ereignisse gemeint ist.
///
/// Bewusst **nicht** `non_exhaustive`: eine dritte Moeglichkeit — die
/// buergerliche Daemmerung etwa — muss ueberall dort einen Uebersetzungsfehler
/// ausloesen, wo heute zwei bedacht sind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Sonnenereignis {
    Aufgang,
    Untergang,
}

impl Sonnenereignis {
    /// Wie das Ereignis in der Spalte `zeitplan.ereignis` steht.
    pub fn als_text(self) -> &'static str {
        match self {
            Self::Aufgang => "aufgang",
            Self::Untergang => "untergang",
        }
    }

    pub fn aus_text(text: &str) -> Option<Self> {
        match text {
            "aufgang" => Some(Self::Aufgang),
            "untergang" => Some(Self::Untergang),
            _ => None,
        }
    }
}

/// Wo die Anlage steht, in Dezimalgrad.
///
/// Nord und Ost sind positiv — die Schreibweise, in der Koordinaten heute
/// ueberall stehen und aus der jede Kartenanwendung sie herausgibt.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ort {
    pub breite: f64,
    pub laenge: f64,
}

impl Ort {
    /// Weist zurueck, was kein Punkt auf der Erde ist.
    ///
    /// Nicht zurechtgebogen: eine Breite von 95° ist kein Tippfehler mit
    /// eindeutiger Absicht, sondern eine Angabe, deren Bedeutung niemand kennt.
    pub fn neu(breite: f64, laenge: f64) -> Option<Self> {
        let gueltig = breite.is_finite()
            && laenge.is_finite()
            && (-90.0..=90.0).contains(&breite)
            && (-180.0..=180.0).contains(&laenge);
        gueltig.then_some(Self { breite, laenge })
    }
}

/// Der Sonnenstand, bei dem der Rand der Sonne den Horizont beruehrt.
///
/// 90,833° statt 90°: ein halber Sonnendurchmesser (16') und die mittlere
/// Refraktion der Atmosphaere (34') zusammen. Ohne diese Korrektur ginge die
/// Sonne rechnerisch rund vier Minuten zu spaet auf und zu frueh unter.
const HORIZONT_GRAD: f64 = 90.833;

/// Wann die Sonne an diesem Tag auf- oder untergeht, in Unix-Sekunden.
///
/// # Warum der Anker der Ortsmittag ist und kein Datum
///
/// Ein Kalendertag ist ohne Zeitzone kein Zeitraum. Die Rechnung braucht
/// deshalb genau eine Angabe von aussen: den Augenblick, um den herum gesucht
/// werden soll — 12 Uhr **Ortszeit** des gemeinten Tages. Wer ihn liefert,
/// hat die Zeitzonenfrage schon beantwortet; hier drinnen kommt sie nicht mehr
/// vor. Und das Ergebnis ist von Bauart her das Ereignis **dieses** Tages und
/// nicht das eines benachbarten: gesucht wird der Zeitpunkt, der dem Anker am
/// naechsten liegt.
///
/// # Wann es kein Ergebnis gibt
///
/// `None` heisst Polartag oder Polarnacht — die Sonne bleibt an diesem Tag
/// ueber oder unter dem Horizont, es gibt schlicht kein Ereignis. Bei uns
/// kommt das nie vor; geraten wird trotzdem nicht, denn eine erfundene Uhrzeit
/// wuerde einen Rollladen bewegen.
pub fn sonnenereignis(mittags: i64, ort: Ort, ereignis: Sonnenereignis) -> Option<i64> {
    // Zwei Durchgaenge: der erste rechnet mit der Sonnenstellung am Mittag,
    // der zweite mit der zum gefundenen Zeitpunkt. Die Deklination wandert an
    // einem Tag um bis zu 0,4°, und ein halber Tag Abstand macht daraus einige
    // Sekunden. Ein dritter Durchgang aendert nichts mehr.
    let erster = naechster_zu(mittags, ereignis_um(mittags, ort, ereignis)?);
    Some(naechster_zu(mittags, ereignis_um(erster, ort, ereignis)?))
}

/// Ein Durchgang: die Sonnenstellung zum Zeitpunkt `bezug`, daraus das
/// Ereignis.
fn ereignis_um(bezug: i64, ort: Ort, ereignis: Sonnenereignis) -> Option<i64> {
    let jahrhundert = julianisches_jahrhundert(bezug);

    let mittlere_laenge =
        grad_kuerzen(280.466_46 + jahrhundert * (36_000.769_83 + jahrhundert * 0.000_303_2));
    let anomalie = 357.529_11 + jahrhundert * (35_999.050_29 - 0.000_153_7 * jahrhundert);
    let exzentrizitaet =
        0.016_708_634 - jahrhundert * (0.000_042_037 + 0.000_000_126_7 * jahrhundert);

    // Mittelpunktsgleichung: der Unterschied zwischen der gedachten
    // gleichfoermigen und der wirklichen Bewegung auf der Ellipse.
    let mittelpunkt = sin_grad(anomalie)
        * (1.914_602 - jahrhundert * (0.004_817 + 0.000_014 * jahrhundert))
        + sin_grad(2.0 * anomalie) * (0.019_993 - 0.000_101 * jahrhundert)
        + sin_grad(3.0 * anomalie) * 0.000_289;

    let wahre_laenge = mittlere_laenge + mittelpunkt;
    let scheinbare_laenge =
        wahre_laenge - 0.005_69 - 0.004_78 * sin_grad(125.04 - 1_934.136 * jahrhundert);

    let mittlere_schiefe = 23.0
        + (26.0
            + (21.448
                - jahrhundert * (46.815 + jahrhundert * (0.000_59 - jahrhundert * 0.001_813)))
                / 60.0)
            / 60.0;
    let schiefe = mittlere_schiefe + 0.002_56 * cos_grad(125.04 - 1_934.136 * jahrhundert);

    let deklination = (sin_grad(schiefe) * sin_grad(scheinbare_laenge))
        .clamp(-1.0, 1.0)
        .asin();

    // Zeitgleichung in Minuten: um so viel geht die Sonnenuhr gegen die
    // gleichmaessig laufende Uhr vor oder nach.
    let y = (schiefe / 2.0).to_radians().tan().powi(2);
    let zeitgleichung = 4.0
        * (y * sin_grad(2.0 * mittlere_laenge) - 2.0 * exzentrizitaet * sin_grad(anomalie)
            + 4.0 * exzentrizitaet * y * sin_grad(anomalie) * cos_grad(2.0 * mittlere_laenge)
            - 0.5 * y * y * sin_grad(4.0 * mittlere_laenge)
            - 1.25 * exzentrizitaet * exzentrizitaet * sin_grad(2.0 * anomalie))
        .to_degrees();

    // Der Stundenwinkel: wie weit sich die Erde vom wahren Mittag aus drehen
    // muss, bis die Sonne den Horizont beruehrt. Ausserhalb von -1..=1 gibt es
    // an diesem Tag kein Ereignis — Polartag oder Polarnacht.
    let breite = ort.breite.to_radians();
    let cos_stundenwinkel = (cos_grad(HORIZONT_GRAD) - breite.sin() * deklination.sin())
        / (breite.cos() * deklination.cos());
    if !(-1.0..=1.0).contains(&cos_stundenwinkel) {
        return None;
    }
    let stundenwinkel = cos_stundenwinkel.acos().to_degrees();

    let vorzeichen = match ereignis {
        Sonnenereignis::Aufgang => 1.0,
        Sonnenereignis::Untergang => -1.0,
    };
    // Minuten nach Mitternacht Weltzeit des Tages, auf den `bezug` faellt.
    let minuten = 720.0 - 4.0 * (ort.laenge + vorzeichen * stundenwinkel) - zeitgleichung;

    Some(weltzeit_mitternacht(bezug) + (minuten * 60.0).round() as i64)
}

/// Die Mitternacht Weltzeit des Tages, auf den dieser Zeitpunkt faellt.
fn weltzeit_mitternacht(zeitpunkt: i64) -> i64 {
    zeitpunkt.div_euclid(86_400) * 86_400
}

/// Julianische Jahrhunderte seit J2000.0.
fn julianisches_jahrhundert(zeitpunkt: i64) -> f64 {
    // 2440587,5 ist der julianische Tag zur Unix-Epoche, 2451545,0 der zu
    // J2000.0.
    let julianischer_tag = zeitpunkt as f64 / 86_400.0 + 2_440_587.5;
    (julianischer_tag - 2_451_545.0) / 36_525.0
}

/// Verschiebt um ganze Tage, bis der Zeitpunkt dem Anker am naechsten liegt.
///
/// Noetig, weil die Rechnung in Weltzeit-Tagen denkt und der Anker in
/// Ortszeit: bei einem Zeitunterschied von zwoelf Stunden faellt der Ortsmittag
/// auf den vorigen oder naechsten Weltzeit-Tag. Auf- und Untergang liegen nie
/// mehr als zwoelf Stunden vom Ortsmittag entfernt, also ist der naechste der
/// richtige.
fn naechster_zu(anker: i64, zeitpunkt: i64) -> i64 {
    let mut beste = zeitpunkt;
    for versetzt in [zeitpunkt - 86_400, zeitpunkt + 86_400] {
        if (versetzt - anker).abs() < (beste - anker).abs() {
            beste = versetzt;
        }
    }
    beste
}

fn sin_grad(grad: f64) -> f64 {
    (grad * PI / 180.0).sin()
}

fn cos_grad(grad: f64) -> f64 {
    (grad * PI / 180.0).cos()
}

/// Bringt einen Winkel nach 0..360.
fn grad_kuerzen(grad: f64) -> f64 {
    grad.rem_euclid(360.0)
}

/// Dasselbe fuer einen **Kalendertag** statt fuer einen Augenblick.
///
/// Die einzige Stelle, an der die Rechnung die Ortszeit ueberhaupt beruehrt:
/// sie fragt nach dem Augenblick, in dem die Uhr an diesem Tag zwoelf zeigt,
/// und rechnet von da an wieder ohne Zeitzone weiter. `sonnenereignis` selbst
/// bleibt frei davon — und damit pruefbar, ohne dass irgendwo eine Uhr steht.
///
/// `None`, wenn es an diesem Tag kein Ereignis gibt oder die Ortszeit keine
/// Auskunft gibt.
pub fn am_tag(
    uhr: &dyn Ortszeit,
    ort: Ort,
    tag: Kalendertag,
    ereignis: Sonnenereignis,
) -> Option<i64> {
    sonnenereignis(uhr.zusammensetzen(tag, 12, 0)?, ort, ereignis)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Leipzig, wie es in einer Kartenanwendung steht.
    const LEIPZIG: Ort = Ort {
        breite: 51.3397,
        laenge: 12.3731,
    };

    /// Der Aequator — dort ist der Tag das ganze Jahr ueber gleich lang.
    const AEQUATOR: Ort = Ort {
        breite: 0.0,
        laenge: 0.0,
    };

    /// 12 Uhr Ortszeit als Anker. Fuer die Tests genuegt ein fester Versatz;
    /// die Zeitzonenfrage steht nicht hier, sondern im Port `Ortszeit`.
    fn mittags(unix_mitternacht_weltzeit: i64, versatz_stunden: i64) -> i64 {
        unix_mitternacht_weltzeit + 12 * 3_600 - versatz_stunden * 3_600
    }

    /// Unix-Zeit von Mitternacht Weltzeit eines Tages.
    fn tag(jahr: i64, monat: i64, tag: i64) -> i64 {
        // Tage seit der Epoche nach Howard Hinnants Verfahren.
        let jahr = jahr - i64::from(monat <= 2);
        let aera = jahr.div_euclid(400);
        let jahr_in_aera = jahr - aera * 400;
        let tag_im_jahr = (153 * (monat + if monat > 2 { -3 } else { 9 }) + 2) / 5 + tag - 1;
        let tag_in_aera = jahr_in_aera * 365 + jahr_in_aera / 4 - jahr_in_aera / 100 + tag_im_jahr;
        (aera * 146_097 + tag_in_aera - 719_468) * 86_400
    }

    /// Stunde und Minute eines Zeitpunkts in einer Zeitzone mit festem Versatz.
    fn uhrzeit(zeitpunkt: i64, versatz_stunden: i64) -> (i64, i64) {
        let ort = zeitpunkt + versatz_stunden * 3_600;
        let am_tag = ort.rem_euclid(86_400);
        (am_tag / 3_600, (am_tag % 3_600) / 60)
    }

    #[test]
    fn die_eigene_hilfsrechnung_stimmt() {
        // Ohne diese Zusage saehe ein Fehler in `tag` aus wie ein Fehler in der
        // Astronomie.
        assert_eq!(tag(1970, 1, 1), 0);
        assert_eq!(tag(2000, 1, 1), 946_684_800);
        assert_eq!(tag(2026, 8, 21), 1_787_270_400);
    }

    #[test]
    fn leipzig_ueber_das_jahr() {
        // Vier Tage, die den Jahresgang aufspannen. Die Uhrzeiten halten den
        // heutigen Stand fest; die **Tageslaenge** daneben ist die Probe, die
        // ohne fremde Tabelle auskommt: sie folgt allein aus der Breite, und
        // 51,3° ergeben zur Sonnenwende gut 16 1/2 gegen knapp 8 Stunden. Am
        // Aequinoktium sind es ueber zwoelf Stunden und nicht genau zwoelf —
        // das ist die Refraktion, wegen der die Sonne noch scheint, wenn sie
        // geometrisch schon unter dem Horizont steht.
        //
        // Wer eine veroeffentlichte Tabelle fuer seinen Standort zur Hand hat,
        // vergleicht sie einmal hiermit. Zwei Minuten Unterschied sind kein
        // Fehler, sondern das Wetter.
        let faelle = [
            // Monat, Tag, Versatz, Aufgang, Untergang, Tageslaenge in Minuten
            (6, 21, 2, (4, 54), (21, 30), 996),
            (12, 21, 1, (8, 12), (16, 4), 471),
            (3, 21, 1, (6, 11), (18, 25), 733),
            (9, 23, 2, (6, 58), (19, 6), 728),
        ];

        for (monat, tag_im_monat, versatz, auf_soll, unter_soll, laenge_soll) in faelle {
            let anker = mittags(tag(2026, monat, tag_im_monat), versatz);
            let auf = sonnenereignis(anker, LEIPZIG, Sonnenereignis::Aufgang).expect("Aufgang");
            let unter =
                sonnenereignis(anker, LEIPZIG, Sonnenereignis::Untergang).expect("Untergang");

            assert_eq!(
                uhrzeit(auf, versatz),
                auf_soll,
                "Aufgang {monat}/{tag_im_monat}"
            );
            assert_eq!(
                uhrzeit(unter, versatz),
                unter_soll,
                "Untergang {monat}/{tag_im_monat}"
            );
            assert_eq!(
                (unter - auf) / 60,
                laenge_soll,
                "Tageslaenge {monat}/{tag_im_monat}"
            );
        }
    }

    #[test]
    fn der_wahre_mittag_liegt_zwischen_beiden() {
        // Die staerkste Probe auf die Rechnung, weil sie ohne fremde Tabelle
        // auskommt: die Mitte zwischen Auf- und Untergang ist der wahre Mittag,
        // und der ergibt sich allein aus Laenge und Zeitgleichung. Beide Haelften
        // der Formel muessen dafuer stimmen.
        for (monat, tag_im_monat) in [(2, 11), (5, 15), (8, 21), (11, 3)] {
            let anker = mittags(tag(2026, monat, tag_im_monat), 1);
            let auf = sonnenereignis(anker, LEIPZIG, Sonnenereignis::Aufgang).expect("Aufgang");
            let unter =
                sonnenereignis(anker, LEIPZIG, Sonnenereignis::Untergang).expect("Untergang");
            let mitte = (auf + unter) / 2;

            // Wahrer Mittag = 12:00 Weltzeit, verschoben um die Laenge
            // (4 Minuten je Grad) und die Zeitgleichung.
            let zeitgleichung_minuten = match (monat, tag_im_monat) {
                (2, 11) => -14.2, // das Jahresminimum
                (5, 15) => 3.7,
                (8, 21) => -3.0,
                (11, 3) => 16.4, // das Jahresmaximum
                _ => unreachable!(),
            };
            let erwartet = weltzeit_mitternacht(anker.max(auf)) + 12 * 3_600
                - (LEIPZIG.laenge * 4.0 * 60.0) as i64
                - (zeitgleichung_minuten * 60.0) as i64;

            assert!(
                (mitte - erwartet).abs() <= 90,
                "{monat}/{tag_im_monat}: Mitte {mitte}, erwartet {erwartet}"
            );
        }
    }

    #[test]
    fn am_aequator_ist_der_tag_immer_gleich_lang() {
        // Etwas ueber zwoelf Stunden, das ganze Jahr — die zusaetzlichen
        // Minuten sind die Refraktion und der Sonnenradius.
        for monat in 1..=12 {
            let anker = mittags(tag(2026, monat, 15), 0);
            let auf = sonnenereignis(anker, AEQUATOR, Sonnenereignis::Aufgang).expect("Aufgang");
            let unter =
                sonnenereignis(anker, AEQUATOR, Sonnenereignis::Untergang).expect("Untergang");
            let laenge_minuten = (unter - auf) / 60;
            assert!(
                (725..=735).contains(&laenge_minuten),
                "Monat {monat}: {laenge_minuten} Minuten"
            );
        }
    }

    #[test]
    fn weiter_westlich_geht_die_sonne_spaeter_unter() {
        // Vier Minuten je Laengengrad — die Erddrehung, und sonst nichts.
        let anker = mittags(tag(2026, 4, 10), 0);
        let ost = Ort::neu(51.0, 13.0).expect("Ort");
        let west = Ort::neu(51.0, 12.0).expect("Ort");
        let unter_ost = sonnenereignis(anker, ost, Sonnenereignis::Untergang).expect("Ost");
        let unter_west = sonnenereignis(anker, west, Sonnenereignis::Untergang).expect("West");
        assert!(
            ((unter_west - unter_ost) - 240).abs() <= 5,
            "{}",
            unter_west - unter_ost
        );
    }

    #[test]
    fn im_hohen_norden_gibt_es_tage_ohne_ereignis() {
        // Spitzbergen im Juni: die Sonne geht nicht unter. Kein geratener
        // Zeitpunkt, sondern gar keiner.
        let spitzbergen = Ort::neu(78.2, 15.6).expect("Ort");
        let anker = mittags(tag(2026, 6, 21), 1);
        assert_eq!(
            sonnenereignis(anker, spitzbergen, Sonnenereignis::Untergang),
            None
        );
        // Und im Dezember geht sie nicht auf.
        let anker = mittags(tag(2026, 12, 21), 1);
        assert_eq!(
            sonnenereignis(anker, spitzbergen, Sonnenereignis::Aufgang),
            None
        );
    }

    #[test]
    fn das_ergebnis_gehoert_zum_tag_des_ankers() {
        // Auch dort, wo der Ortsmittag auf einen anderen Weltzeit-Tag faellt:
        // Neuseeland liegt zwoelf Stunden vor der Weltzeit.
        let neuseeland = Ort::neu(-41.29, 174.78).expect("Ort");
        let anker = mittags(tag(2026, 3, 10), 13);
        let auf = sonnenereignis(anker, neuseeland, Sonnenereignis::Aufgang).expect("Aufgang");
        let unter =
            sonnenereignis(anker, neuseeland, Sonnenereignis::Untergang).expect("Untergang");
        assert!(
            auf < anker && anker < unter,
            "auf {auf}, anker {anker}, unter {unter}"
        );
        assert!((anker - auf) < 12 * 3_600 && (unter - anker) < 12 * 3_600);
    }

    #[test]
    fn ein_ort_ausserhalb_der_erde_wird_abgewiesen() {
        assert!(Ort::neu(95.0, 12.0).is_none());
        assert!(Ort::neu(51.0, 181.0).is_none());
        assert!(Ort::neu(f64::NAN, 12.0).is_none());
        assert!(Ort::neu(-90.0, 180.0).is_some());
    }

    #[test]
    fn der_wortlaut_geht_hin_und_zurueck() {
        for ereignis in [Sonnenereignis::Aufgang, Sonnenereignis::Untergang] {
            assert_eq!(
                Sonnenereignis::aus_text(ereignis.als_text()),
                Some(ereignis)
            );
        }
        assert_eq!(Sonnenereignis::aus_text("mittag"), None);
    }
}
