//! Zeitpläne: was die Anlage von selbst tut, und wann.
//!
//! # Was hier steht und was nicht
//!
//! Hier steht **wann** — die ganze Rechnerei um Wochentage, Sonnenzeiten,
//! verpasste und ausgesetzte Ausloesungen. Was dann geschieht, entsteht
//! anderswo: ein Zeitplan benennt sein Ziel mit einer Nummer, und wer ihn
//! ausloest, laedt Geraet, Gruppe oder Szene und laesst sie ihre Befehle bauen
//! — dieselben, die auch ein Fingerdruck erzeugt.
//!
//! Das ist kein Zufall der Aufteilung, sondern der Grund dafuer, dass ein
//! Zeitplan **kein zweiter Weg nach unten** ist. Er hat keinen eigenen Befehl,
//! keine eigene Queue und keine Ausnahme in der Sicherheitsschicht; er ist eine
//! Befehlsquelle wie eine Verknuepfung, eine Gruppe oder eine Szene.
//!
//! # Warum der Takt nichts kostet
//!
//! Die Zeitplaene liegen in der Bedien-Welt und werden dort im Sekundentakt
//! durchgesehen. Der Buszyklus weiss von ihnen nichts — anders als bei den
//! Verknuepfungen, wo die Auswertung im Takt sitzt, weil ein Tastendruck 20 ms
//! nicht ueberlebt. Eine Uhrzeit ist keine Flanke: eine Sekunde Ungenauigkeit
//! an einem Rollladen, der zwanzig Sekunden faehrt, merkt niemand.

use crate::astro::{self, Ort, Sonnenereignis};
use crate::ortszeit::{Kalendertag, Ortszeit, Wochentag};
use crate::Geraetefehler;
use ha_kern::befehl::Fahrtrichtung;
use ha_kern::datenpunkt::Tausendstel;

/// Wie lange eine verpasste Ausloesung noch nachgeholt wird.
///
/// # Warum ueberhaupt nachgeholt wird
///
/// Weil der haeufigste Grund fuers Verpassen ein Neustart ist — ein Update, ein
/// Stromausfall, ein Rechner, der eine Minute nach den Klemmen hochkommt. Wer
/// um 20:00 die Rollladen zufahren laesst und um 20:20 einen laufenden Rechner
/// hat, will sie zu haben.
///
/// # Warum nicht unbegrenzt
///
/// Weil eine Absicht verfaellt. Faehrt der Rollladen um drei Uhr nachts zu,
/// weil um 20:00 der Strom weg war, ist das keine Erfuellung des Zeitplans
/// mehr, sondern eine Ueberraschung — und zwar eine, die niemand beobachtet.
///
/// # Warum eine Stunde und keine Einstellung
///
/// Eine Stunde deckt Neustart, Update und kurzen Stromausfall ab und laeuft ab,
/// bevor der Abend ein anderer ist. Eine Einstellung dafuer aendert nur an den
/// Extremen etwas und kostet den Nutzer eine Entscheidung, die er ohne
/// Anschauung treffen muesste.
pub const NACHHOLFENSTER: i64 = 60 * 60;

/// Wie weit nach vorn nach der naechsten Ausloesung gesucht wird.
///
/// Acht Tage: jede nicht leere Auswahl von Wochentagen kommt in sieben Tagen
/// mindestens einmal vor, und der achte faengt den Versatz ab, der eine
/// Sonnenzeit ueber Mitternacht schiebt.
const SUCHTAGE: i64 = 8;

/// An welchen Wochentagen ein Zeitplan gilt. Bit 0 ist Montag.
///
/// # Warum eine Maske und keine Liste
///
/// Weil „Montag und Montag" keine Bedeutung haette und eine Liste es
/// hinschreiben liesse. Als Bitmaske ist jeder Tag entweder dabei oder nicht,
/// die Reihenfolge ist die des Kalenders, und in der Datenbank steht eine Zahl
/// statt einer zweiten Tabelle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Wochentage(u8);

impl Wochentage {
    /// Alle sieben Tage.
    pub const ALLE: Wochentage = Wochentage(0b111_1111);

    /// Weist die leere Auswahl zurueck: ein Zeitplan, der nie ausloest, ist
    /// keiner — und er saehe am Panel aus wie ein kaputter.
    pub fn neu(maske: u8) -> Option<Self> {
        (maske != 0 && maske <= 0b111_1111).then_some(Self(maske))
    }

    pub fn maske(self) -> u8 {
        self.0
    }

    pub fn enthaelt(self, tag: Wochentag) -> bool {
        self.0 & (1 << tag.zahl()) != 0
    }
}

/// Woraus sich der Zeitpunkt ergibt.
///
/// Bewusst **nicht** `non_exhaustive`: eine dritte Art — ein Sonnenstand, eine
/// Daemmerung, ein Zeitpunkt aus einer Messung — muss ueberall dort einen
/// Uebersetzungsfehler ausloesen, wo heute zwei bedacht sind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zeitart {
    /// Eine feste Uhrzeit nach der Uhr an der Wand.
    ///
    /// Und damit **nicht** ein fester Abstand: zwischen zwei Ausloesungen um
    /// 20:00 liegen in der Umstellungsnacht 23 oder 25 Stunden. Das ist der
    /// Sinn der Sache und kein Fehler.
    Uhr { stunde: u8, minute: u8 },
    /// Sonnenauf- oder -untergang, verschoben um Minuten.
    ///
    /// Der Versatz ist vorzeichenbehaftet: negativ heisst davor.
    Astro {
        ereignis: Sonnenereignis,
        versatz_minuten: i16,
    },
}

impl Zeitart {
    /// Wie die Art in der Spalte `zeitplan.zeitart` steht.
    pub fn als_text(self) -> &'static str {
        match self {
            Self::Uhr { .. } => "uhr",
            Self::Astro { .. } => "astro",
        }
    }

    /// Ob die Angaben ein Zeitpunkt sein koennen.
    ///
    /// Ein Versatz von mehr als drei Stunden wird abgewiesen: er schoebe die
    /// Ausloesung so weit von ihrem Ereignis fort, dass der Bezug zur Sonne
    /// keiner mehr waere — und er liesse sich als „22:00" ehrlicher
    /// hinschreiben.
    pub fn gueltig(self) -> bool {
        match self {
            Self::Uhr { stunde, minute } => stunde < 24 && minute < 60,
            Self::Astro {
                versatz_minuten, ..
            } => (-180..=180).contains(&versatz_minuten),
        }
    }
}

/// Was der Zeitplan mit seinem Ziel vorhat.
///
/// Bewusst **nicht** `non_exhaustive`, wie [`crate::Ziel`] und aus demselben
/// Grund.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handlung {
    Schalten(bool),
    /// Eine Position in Promille von der oberen Endlage.
    Position(u16),
    /// Eine Fahrt bis in die Endlage.
    ///
    /// # Warum das neben [`Handlung::Position`] steht
    ///
    /// Weil eine Automatik nicht an einer unbekannten Position scheitern darf.
    /// „Bei Sonnenuntergang zu" soll auch dann fahren, wenn der Behang seit
    /// einer Busstoerung nicht weiss, wo er steht — eine Fahrt in die Endlage
    /// braucht keine Referenz, sie stellt sie her. Eine Zielposition dagegen
    /// braucht sie und wird abgewiesen, wenn sie fehlt.
    Fahren(Fahrtrichtung),
    /// Auf einen **Wert** stellen, in Tausendsteln der Kanaleinheit.
    ///
    /// Fuer ein dimmbares Licht. Anders als `Schalten(true)`, das den zuletzt
    /// eingestellten Wert wiederherstellt: hier steht die Helligkeit im
    /// Zeitplan und nicht in der Erinnerung von heute abend.
    Stellwert(Tausendstel),
}

impl Handlung {
    /// Wie die Handlung in `zeitplan.handlung_art` steht.
    pub fn art_als_text(self) -> &'static str {
        match self {
            Self::Schalten(_) => "schalten",
            Self::Position(_) => "position",
            Self::Fahren(_) => "fahren",
            Self::Stellwert(_) => "stellwert",
        }
    }

    /// Der Wert dazu, wie er in `zeitplan.handlung_wert` steht.
    pub fn wert(self) -> i64 {
        match self {
            Self::Schalten(an) => i64::from(an),
            Self::Position(promille) => i64::from(promille),
            Self::Fahren(Fahrtrichtung::Auf) => 0,
            Self::Fahren(Fahrtrichtung::Ab) => 1,
            Self::Stellwert(wert) => i64::from(wert.tausendstel()),
        }
    }

    /// Deutet, was aus der Datenbank oder von aussen kommt.
    ///
    /// Wie bei [`crate::Ziel::aus_teilen`] wird nichts zurechtgebogen: ein
    /// Wert ausserhalb seiner Bahn ist eine Angabe, die kein Geraet erreichen
    /// kann, und ein stillschweigend gekappter saehe hinterher aus, als haette
    /// der Nutzer ihn so gemeint.
    pub fn aus_teilen(art: &str, wert: i64) -> Result<Self, Geraetefehler> {
        match art {
            "schalten" => Ok(Self::Schalten(wert != 0)),
            "position" => match u16::try_from(wert) {
                Ok(promille) if promille <= 1000 => Ok(Self::Position(promille)),
                _ => Err(Geraetefehler::ZielwertUngueltig {
                    art: "position",
                    wert,
                }),
            },
            "fahren" => match wert {
                0 => Ok(Self::Fahren(Fahrtrichtung::Auf)),
                1 => Ok(Self::Fahren(Fahrtrichtung::Ab)),
                _ => Err(Geraetefehler::ZielwertUngueltig {
                    art: "fahren",
                    wert,
                }),
            },
            // Wie bei [`crate::Ziel::Stellwert`]: eine Bahn, gegen die sich
            // pruefen liesse, gibt es hier nicht — welcher Bereich gilt, steht
            // am Kanal. Gekappt wird in der Sicherheitsschicht.
            "stellwert" => match i32::try_from(wert) {
                Ok(tausendstel) => Ok(Self::Stellwert(Tausendstel::neu(tausendstel))),
                Err(_) => Err(Geraetefehler::ZielwertUngueltig {
                    art: "stellwert",
                    wert,
                }),
            },
            sonst => Err(Geraetefehler::UnbekanntesZiel(sonst.to_owned())),
        }
    }
}

/// Wem der Zeitplan gilt.
///
/// # Warum nur die Nummer und nicht das Geraet selbst
///
/// Weil der Takt jede Sekunde alle Zeitplaene durchsieht und dabei nichts
/// laden soll, was er fast nie braucht. Geladen wird erst, wenn wirklich
/// ausgeloest wird — und dann laedt derselbe Weg, den auch das Panel benutzt.
///
/// Bewusst **nicht** `non_exhaustive`: ein vierter Adressat muss dort einen
/// Uebersetzungsfehler ausloesen, wo die Befehle gebaut werden.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Auftrag {
    Geraet { id: i64, handlung: Handlung },
    Gruppe { id: i64, handlung: Handlung },
    /// Eine Szene traegt ihre Ziele selbst — deshalb keine Handlung daneben.
    /// Als eigene Variante laesst sich „Szene mit Handlung" gar nicht erst
    /// hinschreiben.
    Szene { id: i64 },
}

/// Ein Zeitplan, wie er in der Datenbank steht.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Zeitplan {
    pub id: i64,
    pub name: String,
    /// Ob der Zeitplan ueberhaupt gilt.
    ///
    /// **Etwas anderes als [`Zeitplan::ausgesetzt_bis`]**, und die beiden
    /// duerfen sich nie aehnlich sehen: das hier ist eine Einstellung in der
    /// Konfiguration und gilt, bis jemand sie zuruecknimmt. Das Aussetzen ist
    /// eine Bedienung und endet von selbst.
    pub aktiv: bool,
    pub zeit: Zeitart,
    pub tage: Wochentage,
    pub auftrag: Auftrag,
    /// Der **Zeitpunkt der Ausloesung**, die zuletzt ausgefuehrt wurde — nicht
    /// der Augenblick des Ausfuehrens.
    ///
    /// # Warum das der Unterschied ist
    ///
    /// Weil daran „nie zweimal dieselbe Ausloesung" haengt. Verglichen wird
    /// eine Ausloesung mit sich selbst: was hier steht, ist 20:00 und nicht
    /// 20:03. Eine nachgeholte Ausloesung traegt damit ihren eigentlichen
    /// Zeitpunkt, und die Regel ist strenger als „nie zweimal am selben Tag" —
    /// sie gilt auch in der Nacht, in der es 02:30 zweimal gibt.
    pub zuletzt_ausgeloest: Option<i64>,
    /// Die erste Ausloesung, die wieder gelten soll — oder `None`.
    ///
    /// # Warum ein Zeitpunkt und kein Datum
    ///
    /// Weil „heute" fuer einen Zeitplan nicht um Mitternacht endet. Ein
    /// Zeitplan um 23:50, um 23:00 ausgesetzt, darf nicht zehn Minuten spaeter
    /// wieder greifen. Steht hier die **uebernaechste** Ausloesung, faellt genau
    /// die naechste aus, und die Grenze liegt dort, wo sie fachlich liegt:
    /// zwischen zwei Ausloesungen.
    pub ausgesetzt_bis: Option<i64>,
}

impl Zeitplan {
    /// Der Zeitpunkt, zu dem dieser Zeitplan an diesem Kalendertag ausloest.
    ///
    /// `None`, wenn der Wochentag nicht dabei ist, wenn die Ortszeit keine
    /// Auskunft gibt, wenn eine Sonnenzeit ohne Standort verlangt wird oder
    /// wenn es das Ereignis an diesem Tag nicht gibt (Polartag).
    ///
    /// # Welcher Tag beim Versatz gilt
    ///
    /// Der Tag der **Rechnung**, nicht der des Ergebnisses. „Samstags drei
    /// Stunden nach Sonnenuntergang" meint den Samstagabend, auch wenn daraus
    /// rechnerisch der Sonntag wird. So sagt es auch der, der es einstellt.
    pub fn ausloesung_am(
        &self,
        uhr: &dyn Ortszeit,
        ort: Option<Ort>,
        tag: Kalendertag,
    ) -> Option<i64> {
        if !self.tage.enthaelt(tag.wochentag()) {
            return None;
        }
        match self.zeit {
            Zeitart::Uhr { stunde, minute } => uhr.zusammensetzen(tag, stunde, minute),
            Zeitart::Astro {
                ereignis,
                versatz_minuten,
            } => Some(astro::am_tag(uhr, ort?, tag, ereignis)? + i64::from(versatz_minuten) * 60),
        }
    }

    /// Die naechste Ausloesung, die wirklich stattfinden wird.
    ///
    /// Beruecksichtigt das Aussetzen — das ist der Zeitpunkt, den die
    /// Oberflaeche anzeigt: „ausgesetzt, wieder morgen 20:47". Ein
    /// **abgeschalteter** Zeitplan hat keine; er steht in der Konfiguration und
    /// nicht auf der Bedienseite.
    pub fn naechste_ausloesung(
        &self,
        uhr: &dyn Ortszeit,
        ort: Option<Ort>,
        jetzt: i64,
    ) -> Option<i64> {
        if !self.aktiv {
            return None;
        }
        self.erste_ab(uhr, ort, jetzt, self.ausgesetzt_bis.unwrap_or(i64::MIN))
    }

    /// Die Ausloesung, die beim Aussetzen uebersprungen wuerde, und die
    /// danach — beides zusammen, weil das Aussetzen beide braucht.
    ///
    /// Die erste ist das, was entfaellt; die zweite ist, was in
    /// [`Zeitplan::ausgesetzt_bis`] eingetragen wird.
    pub fn aussetzung(
        &self,
        uhr: &dyn Ortszeit,
        ort: Option<Ort>,
        jetzt: i64,
    ) -> Option<(i64, i64)> {
        let naechste = self.naechste_ausloesung(uhr, ort, jetzt)?;
        let danach = self.erste_ab(uhr, ort, naechste, i64::MIN)?;
        Some((naechste, danach))
    }

    /// Ob jetzt ausgeloest werden soll — und wenn ja, welche Ausloesung das
    /// ist.
    ///
    /// Der Rueckgabewert ist der **Zeitpunkt der Ausloesung** und nicht die
    /// Gegenwart: er wird nach dem Ausfuehren in
    /// [`Zeitplan::zuletzt_ausgeloest`] vermerkt, und nur so bleibt „nie
    /// zweimal dieselbe" richtig.
    ///
    /// # Warum auch der Vortag geprueft wird
    ///
    /// Weil das Nachholfenster ueber Mitternacht reicht. Ein Zeitplan um 23:50,
    /// verpasst, ist um 00:10 noch faellig — und um 00:10 ist „heute" schon der
    /// naechste Tag.
    pub fn faellig(&self, uhr: &dyn Ortszeit, ort: Option<Ort>, jetzt: i64) -> Option<i64> {
        if !self.aktiv {
            return None;
        }
        let heute = uhr.zerlegen(jetzt)?.tag;
        // Heute zuerst: liegen beide im Fenster, gilt die juengere Ausloesung.
        [heute, heute.vortag()]
            .into_iter()
            .filter_map(|tag| self.ausloesung_am(uhr, ort, tag))
            .find(|zeitpunkt| self.faellig_um(*zeitpunkt, jetzt))
    }

    /// Ob diese eine Ausloesung jetzt auszufuehren waere.
    fn faellig_um(&self, ausloesung: i64, jetzt: i64) -> bool {
        // Noch nicht dran, oder laengst vorbei.
        if ausloesung > jetzt || jetzt - ausloesung > NACHHOLFENSTER {
            return false;
        }
        // Ausgesetzt: alles vor der Grenze faellt aus.
        if self.ausgesetzt_bis.is_some_and(|grenze| ausloesung < grenze) {
            return false;
        }
        match self.zuletzt_ausgeloest {
            // Diese Ausloesung war schon dran.
            Some(zuletzt) if zuletzt >= ausloesung => {
                // Es sei denn, der Vermerk stammt aus der Zukunft. Dann ging
                // die Uhr des Rechners falsch — ein frisch aufgesetztes System
                // ohne Zeitserver etwa —, und ein Vermerk von uebermorgen
                // legte den Zeitplan sonst bis uebermorgen still.
                zuletzt > jetzt
            }
            _ => true,
        }
    }

    /// Die erste Ausloesung, die spaeter als `nach` liegt und nicht vor
    /// `mindestens`.
    fn erste_ab(
        &self,
        uhr: &dyn Ortszeit,
        ort: Option<Ort>,
        nach: i64,
        mindestens: i64,
    ) -> Option<i64> {
        let heute = uhr.zerlegen(nach)?.tag;
        (0..SUCHTAGE)
            .map(|versatz| Kalendertag::aus_tageszahl(heute.tageszahl() + versatz))
            .filter_map(|tag| self.ausloesung_am(uhr, ort, tag))
            .find(|zeitpunkt| *zeitpunkt > nach && *zeitpunkt >= mindestens)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ortszeit::pruefuhr::Mitteleuropa;

    /// Leipzig.
    const ORT: Ort = Ort {
        breite: 51.3397,
        laenge: 12.3731,
    };

    fn tag(jahr: i32, monat: u8, tag: u8) -> Kalendertag {
        Kalendertag::neu(jahr, monat, tag).expect("Tag")
    }

    /// Ein Zeitpunkt aus Ortszeit — so, wie ihn der Nutzer meint.
    fn um(jahr: i32, monat: u8, tag_im_monat: u8, stunde: u8, minute: u8) -> i64 {
        Mitteleuropa
            .zusammensetzen(tag(jahr, monat, tag_im_monat), stunde, minute)
            .expect("Zeitpunkt")
    }

    fn plan(zeit: Zeitart, tage: Wochentage) -> Zeitplan {
        Zeitplan {
            id: 1,
            name: String::from("Rollladen abends"),
            aktiv: true,
            zeit,
            tage,
            auftrag: Auftrag::Geraet {
                id: 7,
                handlung: Handlung::Fahren(Fahrtrichtung::Ab),
            },
            zuletzt_ausgeloest: None,
            ausgesetzt_bis: None,
        }
    }

    fn um_zwanzig_uhr() -> Zeitplan {
        plan(
            Zeitart::Uhr {
                stunde: 20,
                minute: 0,
            },
            Wochentage::ALLE,
        )
    }

    // ----- Wochentage ------------------------------------------------------

    #[test]
    fn eine_leere_auswahl_ist_kein_zeitplan() {
        assert!(Wochentage::neu(0).is_none());
        assert!(Wochentage::neu(0b1000_0000).is_none());
        assert_eq!(Wochentage::neu(0b111_1111), Some(Wochentage::ALLE));
    }

    #[test]
    fn die_maske_faengt_bei_montag_an() {
        let nur_montag = Wochentage::neu(0b000_0001).expect("Maske");
        assert!(nur_montag.enthaelt(Wochentag::Montag));
        assert!(!nur_montag.enthaelt(Wochentag::Sonntag));

        let wochenende = Wochentage::neu(0b110_0000).expect("Maske");
        assert!(wochenende.enthaelt(Wochentag::Samstag));
        assert!(wochenende.enthaelt(Wochentag::Sonntag));
        assert!(!wochenende.enthaelt(Wochentag::Freitag));
    }

    #[test]
    fn nur_an_gewaehlten_tagen_wird_ausgeloest() {
        // Der 21. August 2026 ist ein Freitag, der 22. ein Samstag.
        let nur_samstags = plan(
            Zeitart::Uhr {
                stunde: 20,
                minute: 0,
            },
            Wochentage::neu(0b010_0000).expect("Maske"),
        );
        assert_eq!(
            nur_samstags.ausloesung_am(&Mitteleuropa, None, tag(2026, 8, 21)),
            None
        );
        assert_eq!(
            nur_samstags.ausloesung_am(&Mitteleuropa, None, tag(2026, 8, 22)),
            Some(um(2026, 8, 22, 20, 0))
        );
    }

    // ----- Die naechste Ausloesung -----------------------------------------

    #[test]
    fn die_naechste_ausloesung_ist_heute_oder_morgen() {
        let zeitplan = um_zwanzig_uhr();
        // Nachmittags: heute abend.
        assert_eq!(
            zeitplan.naechste_ausloesung(&Mitteleuropa, None, um(2026, 8, 21, 15, 0)),
            Some(um(2026, 8, 21, 20, 0))
        );
        // Nach der Ausloesung: morgen abend.
        assert_eq!(
            zeitplan.naechste_ausloesung(&Mitteleuropa, None, um(2026, 8, 21, 20, 1)),
            Some(um(2026, 8, 22, 20, 0))
        );
        // Genau im Augenblick der Ausloesung gilt sie als vorbei — sie wird ja
        // gerade ausgefuehrt.
        assert_eq!(
            zeitplan.naechste_ausloesung(&Mitteleuropa, None, um(2026, 8, 21, 20, 0)),
            Some(um(2026, 8, 22, 20, 0))
        );
    }

    #[test]
    fn ein_abgeschalteter_zeitplan_hat_keine_naechste_ausloesung() {
        let mut zeitplan = um_zwanzig_uhr();
        zeitplan.aktiv = false;
        assert_eq!(
            zeitplan.naechste_ausloesung(&Mitteleuropa, None, um(2026, 8, 21, 15, 0)),
            None
        );
        assert_eq!(
            zeitplan.faellig(&Mitteleuropa, None, um(2026, 8, 21, 20, 0)),
            None
        );
    }

    #[test]
    fn ueber_die_wochengrenze_hinweg() {
        // Nur montags, und jetzt ist Freitag.
        let montags = plan(
            Zeitart::Uhr {
                stunde: 7,
                minute: 30,
            },
            Wochentage::neu(0b000_0001).expect("Maske"),
        );
        assert_eq!(
            montags.naechste_ausloesung(&Mitteleuropa, None, um(2026, 8, 21, 15, 0)),
            Some(um(2026, 8, 24, 7, 30))
        );
    }

    // ----- Faelligkeit und Nachholen ---------------------------------------

    #[test]
    fn punktgenau_ist_faellig() {
        let zeitplan = um_zwanzig_uhr();
        let ausloesung = um(2026, 8, 21, 20, 0);
        assert_eq!(
            zeitplan.faellig(&Mitteleuropa, None, ausloesung),
            Some(ausloesung)
        );
        // Eine Sekunde davor noch nicht.
        assert_eq!(zeitplan.faellig(&Mitteleuropa, None, ausloesung - 1), None);
    }

    #[test]
    fn eine_verpasste_ausloesung_wird_eine_stunde_lang_nachgeholt() {
        let zeitplan = um_zwanzig_uhr();
        let ausloesung = um(2026, 8, 21, 20, 0);

        // Der Rechner kommt um 20:30 hoch: noch faellig.
        assert_eq!(
            zeitplan.faellig(&Mitteleuropa, None, ausloesung + 30 * 60),
            Some(ausloesung)
        );
        // Genau am Rand des Fensters: noch faellig.
        assert_eq!(
            zeitplan.faellig(&Mitteleuropa, None, ausloesung + NACHHOLFENSTER),
            Some(ausloesung)
        );
        // Eine Sekunde spaeter nicht mehr — sonst faehrt nachts um drei der
        // Rollladen zu.
        assert_eq!(
            zeitplan.faellig(&Mitteleuropa, None, ausloesung + NACHHOLFENSTER + 1),
            None
        );
    }

    #[test]
    fn das_nachholfenster_reicht_ueber_mitternacht() {
        let zeitplan = plan(
            Zeitart::Uhr {
                stunde: 23,
                minute: 50,
            },
            Wochentage::ALLE,
        );
        let ausloesung = um(2026, 8, 21, 23, 50);
        // Zwanzig Minuten spaeter ist schon der naechste Tag.
        assert_eq!(
            zeitplan.faellig(&Mitteleuropa, None, um(2026, 8, 22, 0, 10)),
            Some(ausloesung)
        );
    }

    #[test]
    fn dieselbe_ausloesung_kommt_kein_zweites_mal() {
        let mut zeitplan = um_zwanzig_uhr();
        let ausloesung = um(2026, 8, 21, 20, 0);
        zeitplan.zuletzt_ausgeloest = Some(ausloesung);

        assert_eq!(zeitplan.faellig(&Mitteleuropa, None, ausloesung), None);
        assert_eq!(
            zeitplan.faellig(&Mitteleuropa, None, ausloesung + 30 * 60),
            None
        );
        // Die von morgen aber schon.
        let morgen = um(2026, 8, 22, 20, 0);
        assert_eq!(zeitplan.faellig(&Mitteleuropa, None, morgen), Some(morgen));
    }

    #[test]
    fn ein_vermerk_aus_der_zukunft_legt_den_zeitplan_nicht_still() {
        // Die Uhr des Rechners ging falsch, und der Vermerk steht auf
        // uebermorgen. Ohne diese Regel bliebe der Zeitplan bis uebermorgen
        // stumm.
        let mut zeitplan = um_zwanzig_uhr();
        zeitplan.zuletzt_ausgeloest = Some(um(2026, 8, 23, 20, 0));
        let heute = um(2026, 8, 21, 20, 0);
        assert_eq!(zeitplan.faellig(&Mitteleuropa, None, heute), Some(heute));
    }

    // ----- Aussetzen -------------------------------------------------------

    #[test]
    fn ausgesetzt_faellt_die_naechste_ausloesung_aus_und_die_danach_nicht() {
        let mut zeitplan = um_zwanzig_uhr();
        let jetzt = um(2026, 8, 21, 18, 0);
        let (entfaellt, danach) = zeitplan
            .aussetzung(&Mitteleuropa, None, jetzt)
            .expect("Aussetzung");
        assert_eq!(entfaellt, um(2026, 8, 21, 20, 0));
        assert_eq!(danach, um(2026, 8, 22, 20, 0));

        zeitplan.ausgesetzt_bis = Some(danach);
        assert_eq!(zeitplan.faellig(&Mitteleuropa, None, entfaellt), None);
        assert_eq!(
            zeitplan.faellig(&Mitteleuropa, None, danach),
            Some(danach),
            "am naechsten Tag greift er wieder von selbst"
        );
        // Und die Anzeige nennt genau diesen Zeitpunkt.
        assert_eq!(
            zeitplan.naechste_ausloesung(&Mitteleuropa, None, jetzt),
            Some(danach)
        );
    }

    /// Der Fall, an dem „heute aussetzen bis Mitternacht" scheitern wuerde.
    #[test]
    fn ein_zeitplan_um_2350_greift_nach_dem_aussetzen_nicht_zehn_minuten_spaeter() {
        let mut zeitplan = plan(
            Zeitart::Uhr {
                stunde: 23,
                minute: 50,
            },
            Wochentage::ALLE,
        );
        let jetzt = um(2026, 8, 21, 23, 0);
        let (entfaellt, danach) = zeitplan
            .aussetzung(&Mitteleuropa, None, jetzt)
            .expect("Aussetzung");
        zeitplan.ausgesetzt_bis = Some(danach);

        assert_eq!(entfaellt, um(2026, 8, 21, 23, 50));
        assert_eq!(danach, um(2026, 8, 22, 23, 50));
        // Mitternacht ist vorbei, und trotzdem bleibt er ausgesetzt.
        assert_eq!(
            zeitplan.faellig(&Mitteleuropa, None, um(2026, 8, 22, 0, 1)),
            None
        );
        assert_eq!(
            zeitplan.naechste_ausloesung(&Mitteleuropa, None, um(2026, 8, 22, 0, 1)),
            Some(danach)
        );
    }

    #[test]
    fn ein_ausgesetzter_zeitplan_holt_die_uebersprungene_ausloesung_nicht_nach() {
        let mut zeitplan = um_zwanzig_uhr();
        zeitplan.ausgesetzt_bis = Some(um(2026, 8, 22, 20, 0));
        // Mitten im Nachholfenster der uebersprungenen Ausloesung.
        assert_eq!(
            zeitplan.faellig(&Mitteleuropa, None, um(2026, 8, 21, 20, 30)),
            None
        );
    }

    // ----- Sommerzeit ------------------------------------------------------

    #[test]
    fn eine_feste_uhrzeit_bleibt_ueber_die_umstellung_dieselbe_uhrzeit() {
        let zeitplan = um_zwanzig_uhr();
        // Am Samstag vor der Umstellung (28. Maerz 2026) und am Sonntag danach.
        let davor = zeitplan
            .naechste_ausloesung(&Mitteleuropa, None, um(2026, 3, 28, 12, 0))
            .expect("davor");
        let danach = zeitplan
            .naechste_ausloesung(&Mitteleuropa, None, um(2026, 3, 29, 12, 0))
            .expect("danach");

        assert_eq!(Mitteleuropa.zerlegen(davor).expect("zerlegen").stunde, 20);
        assert_eq!(Mitteleuropa.zerlegen(danach).expect("zerlegen").stunde, 20);
        // Zwischen den beiden liegen 23 Stunden und nicht 24 — genau das ist
        // der Sinn einer festen Uhrzeit.
        assert_eq!(danach - davor, 23 * 3_600);
    }

    #[test]
    fn in_der_umstellungsnacht_loest_ein_zeitplan_hoechstens_einmal_aus() {
        // Am 25. Oktober 2026 gibt es 02:30 zweimal. Der Vermerk ueber die
        // ausgefuehrte Ausloesung verhindert die zweite — und zwar ohne eine
        // eigene Regel fuer diesen Tag.
        let mut zeitplan = plan(
            Zeitart::Uhr {
                stunde: 2,
                minute: 30,
            },
            Wochentage::ALLE,
        );
        let ausloesung = zeitplan
            .ausloesung_am(&Mitteleuropa, None, tag(2026, 10, 25))
            .expect("Ausloesung");
        assert_eq!(
            zeitplan.faellig(&Mitteleuropa, None, ausloesung),
            Some(ausloesung)
        );

        zeitplan.zuletzt_ausgeloest = Some(ausloesung);
        // Eine Stunde spaeter — in der wiederholten Stunde — nicht noch einmal.
        assert_eq!(
            zeitplan.faellig(&Mitteleuropa, None, ausloesung + 3_600),
            None
        );
    }

    // ----- Astro -----------------------------------------------------------

    #[test]
    fn eine_astro_ausloesung_folgt_der_sonne() {
        let zeitplan = plan(
            Zeitart::Astro {
                ereignis: Sonnenereignis::Untergang,
                versatz_minuten: -30,
            },
            Wochentage::ALLE,
        );
        // Untergang am 21. August 2026 in Leipzig: 20:16 Ortszeit (siehe die
        // Ankerwerte in `astro`). Dreissig Minuten davor ist 19:46.
        let ausloesung = zeitplan
            .ausloesung_am(&Mitteleuropa, Some(ORT), tag(2026, 8, 21))
            .expect("Ausloesung");
        let ortszeit = Mitteleuropa.zerlegen(ausloesung).expect("zerlegen");
        assert_eq!(ortszeit.tag, tag(2026, 8, 21));
        assert!(
            (18..=21).contains(&ortszeit.stunde),
            "{ortszeit:?} liegt nicht am Abend"
        );

        // Der Untergang selbst liegt genau dreissig Minuten spaeter.
        let ohne_versatz = plan(
            Zeitart::Astro {
                ereignis: Sonnenereignis::Untergang,
                versatz_minuten: 0,
            },
            Wochentage::ALLE,
        );
        assert_eq!(
            ohne_versatz
                .ausloesung_am(&Mitteleuropa, Some(ORT), tag(2026, 8, 21))
                .expect("Ausloesung"),
            ausloesung + 30 * 60
        );
    }

    #[test]
    fn eine_astro_ausloesung_wandert_uebers_jahr() {
        let zeitplan = plan(
            Zeitart::Astro {
                ereignis: Sonnenereignis::Untergang,
                versatz_minuten: 0,
            },
            Wochentage::ALLE,
        );
        let im_juni = zeitplan
            .ausloesung_am(&Mitteleuropa, Some(ORT), tag(2026, 6, 21))
            .expect("Juni");
        let im_dezember = zeitplan
            .ausloesung_am(&Mitteleuropa, Some(ORT), tag(2026, 12, 21))
            .expect("Dezember");

        assert_eq!(Mitteleuropa.zerlegen(im_juni).expect("zerlegen").stunde, 21);
        assert_eq!(
            Mitteleuropa.zerlegen(im_dezember).expect("zerlegen").stunde,
            16
        );
    }

    #[test]
    fn ohne_standort_loest_eine_astro_ausloesung_nicht_aus() {
        // Kein geratener Zeitpunkt und keine Ausloesung um Mitternacht: ohne
        // Standort gibt es die Sonnenzeit schlicht nicht. Die Oberflaeche sagt
        // das dazu.
        let zeitplan = plan(
            Zeitart::Astro {
                ereignis: Sonnenereignis::Untergang,
                versatz_minuten: 0,
            },
            Wochentage::ALLE,
        );
        assert_eq!(
            zeitplan.ausloesung_am(&Mitteleuropa, None, tag(2026, 8, 21)),
            None
        );
        assert_eq!(
            zeitplan.faellig(&Mitteleuropa, None, um(2026, 8, 21, 20, 16)),
            None
        );
        assert_eq!(
            zeitplan.naechste_ausloesung(&Mitteleuropa, None, um(2026, 8, 21, 12, 0)),
            None
        );
    }

    // ----- Handlungen ------------------------------------------------------

    #[test]
    fn handlungen_ueberstehen_die_datenbank() {
        for handlung in [
            Handlung::Schalten(true),
            Handlung::Schalten(false),
            Handlung::Position(0),
            Handlung::Position(800),
            Handlung::Position(1000),
            Handlung::Fahren(Fahrtrichtung::Auf),
            Handlung::Fahren(Fahrtrichtung::Ab),
        ] {
            assert_eq!(
                Handlung::aus_teilen(handlung.art_als_text(), handlung.wert()),
                Ok(handlung)
            );
        }
    }

    #[test]
    fn eine_unmoegliche_handlung_wird_abgewiesen() {
        assert!(Handlung::aus_teilen("position", 1001).is_err());
        assert!(Handlung::aus_teilen("fahren", 2).is_err());
        assert!(Handlung::aus_teilen("dimmen", 50).is_err());
    }

    #[test]
    fn eine_unmoegliche_zeitangabe_wird_abgewiesen() {
        assert!(!Zeitart::Uhr {
            stunde: 24,
            minute: 0
        }
        .gueltig());
        assert!(!Zeitart::Uhr {
            stunde: 23,
            minute: 60
        }
        .gueltig());
        assert!(!Zeitart::Astro {
            ereignis: Sonnenereignis::Aufgang,
            versatz_minuten: 181
        }
        .gueltig());
        assert!(Zeitart::Astro {
            ereignis: Sonnenereignis::Aufgang,
            versatz_minuten: -180
        }
        .gueltig());
    }
}
