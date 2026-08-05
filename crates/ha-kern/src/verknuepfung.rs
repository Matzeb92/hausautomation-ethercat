//! Verknuepfungen: der Lichtschalter an der Wand schaltet das Licht.
//!
//! Eine Verknuepfung verbindet einen Eingang mit einem Ausgang. Der Nutzer legt
//! sie in der Oberflaeche an, n:m — ein Schalter kann mehrere Lichter schalten,
//! ein Licht von mehreren Stellen schaltbar sein.
//!
//! # Warum das hier liegt und im Zyklus ausgewertet wird
//!
//! Ein Lichtschalter im Haus muss immer gehen. Liefe die Auswertung in der
//! Bedien-Welt, haenge er an der Tokio-Laufzeit: ein Import, ein Export, ein
//! langsamer Browser belegen die Arbeitsfaeden, und der Schalter tut nichts.
//! Das waere nicht einmal ein Absturz — das gemeinsame Lebenszeichen faellt
//! nicht, systemd saehe einen gesunden Prozess, und niemand merkte es, bis
//! jemand drueckt. Dazu kaeme, dass der Abholtakt der Bedien-Welt alle 20 ms
//! nachsieht: Druecken und Loslassen innerhalb eines Fensters landen im selben
//! Schnappschuss und sehen aus wie „nichts passiert". Der Zyklus sieht bei 5 ms
//! jeden Takt.
//!
//! Der Preis ist, dass hier Fachlogik im Echtzeitpfad steht. Er bleibt klein,
//! weil die Regel abgeschlossen ist: zwei [`Wert`] vergleichen, bei einer
//! Flanke einen [`Befehl`] erzeugen. Keine Geraeteart, keine Rolle, kein Raum,
//! keine Uhr — [`Verknuepfungen::auswerten`] arbeitet auf `DatenpunktId` und
//! `Wert` und sonst nichts. Das ist dieselbe Sorte Wissen, die mit der
//! [`Zuordnung`](crate::zuordnung::Zuordnung) laengst im Takt liegt.
//!
//! # Kein zweiter Weg an der Sicherheit vorbei
//!
//! Eine Verknuepfung ist eine **Befehlsquelle**, mehr nicht. Was sie erzeugt,
//! geht in dieselbe Befehlsqueue wie ein Druck aufs Panel und von dort durch
//! `Sicherheitsschicht::anwenden`. Dieses Modul besitzt kein `Schreibrecht` und
//! kann keines herstellen; ein Weg an der Sicherheitsschicht vorbei liesse sich
//! hier gar nicht hinschreiben.
//!
//! Fachlich ist sie **Handbedienung** (Stufe 2 der Prioritaetenordnung), nicht
//! Automatik: ein Mensch drueckt, nichts entscheidet von selbst.

use std::collections::BTreeMap;
use std::fmt;

use crate::befehl::Befehl;
use crate::datenpunkt::{DatenpunktId, Wert};
use crate::zustandsabbild::Zustandsabbild;

/// Was fuer ein Geber am Eingang haengt — je Verknuepfung waehlbar.
///
/// Bewusst **nicht** `non_exhaustive`: eine dritte Art muss in
/// [`Verknuepfungen::auswerten`] einen Uebersetzungsfehler ausloesen, damit
/// jemand entscheidet, welche Flanke sie auswertet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Eingangsart {
    /// Ein Taster: schaltet bei der steigenden Flanke um. Loslassen tut nichts.
    Taster,
    /// Ein Schalter: schaltet bei jeder Aenderung um, in beide Richtungen.
    ///
    /// Seine Stellung sagt nichts ueber den Zustand der Lampe — genau wie bei
    /// einem Stromstossschalter. Wer eine feste Zuordnung von Stellung zu
    /// Zustand will, haette nach dem ersten Schalten am Panel eine Lampe, die
    /// „falsch herum" haengt.
    Schalter,
}

impl Eingangsart {
    /// Wie die Art in der Konfigurationsdatenbank steht.
    pub fn als_text(self) -> &'static str {
        match self {
            Self::Taster => "taster",
            Self::Schalter => "schalter",
        }
    }

    pub fn aus_text(text: &str) -> Option<Self> {
        match text {
            "taster" => Some(Self::Taster),
            "schalter" => Some(Self::Schalter),
            _ => None,
        }
    }

    /// Ob dieser Uebergang eine Umschaltung ausloest.
    ///
    /// Beide Werte sind bekannt — der Fall „noch nie gemeldet" wird eine Ebene
    /// hoeher abgefangen, siehe [`Verknuepfungen::auswerten`].
    fn loest_aus(self, vorher: Wert, jetzt: Wert) -> bool {
        match self {
            // Steigende Flanke: aus → an. Das Loslassen ist die fallende und
            // bleibt folgenlos.
            Self::Taster => vorher == Wert::Digital(false) && jetzt == Wert::Digital(true),
            // Jede Aenderung, in beide Richtungen. Dass `vorher != jetzt` gilt,
            // hat der Aufrufer schon geprueft; ausdruecklich hier noch einmal,
            // damit die Regel an einer Stelle vollstaendig lesbar ist.
            Self::Schalter => vorher != jetzt,
        }
    }
}

impl fmt::Display for Eingangsart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.als_text())
    }
}

/// Ein Eingang schaltet einen Ausgang.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verknuepfung {
    pub eingang: DatenpunktId,
    pub ausgang: DatenpunktId,
    pub art: Eingangsart,
}

/// Was ein Eingang zwischen dem vorigen und diesem Takt getan hat.
///
/// `None` heisst **unbekannt**: die Quelle hat den Kanal noch nie gemeldet, der
/// Bus ist gestoert, oder es ist der erste Takt nach einer Umkonfiguration.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Uebergang {
    vorher: Option<Wert>,
    jetzt: Option<Wert>,
}

/// Alle Verknuepfungen samt dem, was der Zyklus sich dazu merken muss.
///
/// Wird von der Bedien-Welt fertig gebaut und als Teil des
/// [`Konfigurationsstand`](crate::zuordnung::Konfigurationsstand) geschickt.
/// Der Zyklus schlaegt nie selbst etwas nach.
#[derive(Debug, Default, Clone)]
pub struct Verknuepfungen {
    eintraege: Vec<Verknuepfung>,
    /// Der beobachtete Uebergang je **Eingang**, nicht je Verknuepfung.
    ///
    /// Das ist der Unterschied zwischen einer Wechselschaltung, die geht, und
    /// einer, die nur das erste Licht schaltet: haengen drei Lampen an einem
    /// Taster, wuerde ein Gedaechtnis je Verknuepfung die Flanke der ersten
    /// Verknuepfung „aufbrauchen" — die zweite saehe schon den neuen Wert als
    /// alten und faende keine Aenderung mehr.
    ///
    /// Die Karte wird beim Bauen einmal angelegt und enthaelt jeden
    /// vorkommenden Eingang. Im Takt wird darin nur gelesen und ueberschrieben,
    /// nie eingefuegt — sonst allokierte die Auswertung.
    gedaechtnis: BTreeMap<DatenpunktId, Uebergang>,
}

impl Verknuepfungen {
    pub fn leer() -> Self {
        Self::default()
    }

    /// Baut aus der Liste des Nutzers den Stand, den der Zyklus abfaehrt.
    ///
    /// Das Gedaechtnis startet **leer**, und das ist die wichtigste Eigenschaft
    /// dieses Konstruktors: nach einer Aenderung an der Konfiguration ist jeder
    /// Eingang zunaechst unbekannt, und der erste gelesene Wert loest nichts
    /// aus. **Konfigurieren schaltet nie ein Licht.**
    pub fn neu(eintraege: Vec<Verknuepfung>) -> Self {
        let gedaechtnis = eintraege
            .iter()
            .map(|verknuepfung| (verknuepfung.eingang.clone(), Uebergang::default()))
            .collect();
        Self {
            eintraege,
            gedaechtnis,
        }
    }

    pub fn anzahl(&self) -> usize {
        self.eintraege.len()
    }

    pub fn alle(&self) -> impl Iterator<Item = &Verknuepfung> {
        self.eintraege.iter()
    }

    /// Wertet einmal aus und ruft `ausgeben` fuer jeden entstehenden Befehl.
    ///
    /// Laeuft **im Takt**, nach dem Einlesen der Rueckmeldungen. Allokiert
    /// nicht: das Gedaechtnis steht, es wird darin nur gelesen und
    /// ueberschrieben. Der Aufwand ist O(Zahl der Verknuepfungen) — ein Haus
    /// mit sechzig Verknuepfungen sind sechzig Kartenzugriffe alle 5 ms.
    ///
    /// # Warum eine Flanke zwei bekannte Werte braucht
    ///
    /// Ausgewertet wird nur der Uebergang von einem bekannten zu einem anderen
    /// bekannten Wert. Alles andere faellt auf die sichere Seite, und daran
    /// haengen drei Zusagen, die sonst einzeln gebaut werden muessten:
    ///
    /// - **Beim Start** ist jeder Eingang unbekannt. Sonst legte jeder Neustart
    ///   jedes Licht um, dessen Schalter gerade geschlossen ist.
    /// - **Nach einer Busstoerung** hat `Sicherheitsschicht::bus_gestoert` das
    ///   Zustandsabbild geraeumt. Der Eingang wird damit wieder unbekannt, und
    ///   die Rueckkehr des Busses erzeugt keine Geisterflanke.
    /// - **Nach einer Umkonfiguration** ist das Gedaechtnis neu und leer, siehe
    ///   [`Verknuepfungen::neu`].
    ///
    /// # Warum jeder Ausgang fuer sich umschaltet
    ///
    /// Ein Schalter auf drei Lampen, von denen zwei brennen: ein Druck macht
    /// zwei aus und eine an. Das ist das Verhalten dreier Stromstossrelais und
    /// die einzige Deutung, die ohne einen Gruppenbegriff auskommt — den bringt
    /// Phase 3.
    pub fn auswerten(&mut self, abbild: &Zustandsabbild, mut ausgeben: impl FnMut(Befehl)) {
        // Erst jeden **Eingang** einmal fortschreiben, dann die Verknuepfungen
        // auswerten. Beides in einem Durchgang zu erledigen waere die
        // Wechselschaltung, die nur das erste Licht schaltet: die erste
        // Verknuepfung eines Eingangs braeuchte die Flanke auf, und jede
        // weitere saehe den neuen Wert schon als alten.
        for (eingang, uebergang) in &mut self.gedaechtnis {
            uebergang.vorher = uebergang.jetzt;
            uebergang.jetzt = abbild.lesen(eingang);
        }

        for verknuepfung in &self.eintraege {
            // Fehlt der Eingang in der Karte, wurde `eintraege` an `neu` vorbei
            // gefuellt. Dann lieber nichts tun als raten.
            let Some(uebergang) = self.gedaechtnis.get(&verknuepfung.eingang) else {
                continue;
            };
            let (Some(vorher), Some(jetzt)) = (uebergang.vorher, uebergang.jetzt) else {
                continue;
            };
            if verknuepfung.art.loest_aus(vorher, jetzt) {
                ausgeben(Befehl::Umschalten {
                    datenpunkt: verknuepfung.ausgang.clone(),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::zustandsabbild::{kern_starten, Schreibrecht, Zustandsabbild};

    const SCHALTER: &str = "taster.flur";
    const ZWEITER_SCHALTER: &str = "taster.flur.oben";
    const LICHT: &str = "licht.flur";
    const ZWEITES_LICHT: &str = "licht.treppe";

    /// Die Anlage im Test: ein Zustandsabbild, in das der „Bus" schreibt.
    struct Anlage {
        abbild: Zustandsabbild,
        recht: Schreibrecht,
    }

    impl Anlage {
        fn neu() -> Self {
            let (abbild, recht) = kern_starten();
            Self { abbild, recht }
        }

        /// Der Eingang meldet einen Wert — so, wie es der Zyklus nach dem
        /// Buszyklus tut.
        fn melden(&mut self, eingang: &str, an: bool) {
            self.abbild.schreiben(
                &mut self.recht,
                &DatenpunktId::neu(eingang),
                Wert::Digital(an),
            );
        }

        /// Der Bus ist fort: alle Istwerte werden unbekannt.
        fn bus_verloren(&mut self) {
            self.abbild.behalten(&mut self.recht, |_| false);
        }

        /// Wertet aus und sammelt, was dabei an Befehlen entsteht.
        fn takt(&self, verknuepfungen: &mut Verknuepfungen) -> Vec<Befehl> {
            let mut befehle = Vec::new();
            verknuepfungen.auswerten(&self.abbild, |befehl| befehle.push(befehl));
            befehle
        }
    }

    fn umschalten(ausgang: &str) -> Befehl {
        Befehl::Umschalten {
            datenpunkt: DatenpunktId::neu(ausgang),
        }
    }

    fn eine(eingang: &str, ausgang: &str, art: Eingangsart) -> Verknuepfungen {
        Verknuepfungen::neu(vec![Verknuepfung {
            eingang: DatenpunktId::neu(eingang),
            ausgang: DatenpunktId::neu(ausgang),
            art,
        }])
    }

    /// Der Taster: druecken schaltet um, loslassen nicht.
    #[test]
    fn ein_taster_schaltet_bei_der_steigenden_flanke() {
        let mut anlage = Anlage::neu();
        let mut verknuepfungen = eine(SCHALTER, LICHT, Eingangsart::Taster);

        anlage.melden(SCHALTER, false);
        assert_eq!(anlage.takt(&mut verknuepfungen), vec![]);

        anlage.melden(SCHALTER, true);
        assert_eq!(anlage.takt(&mut verknuepfungen), vec![umschalten(LICHT)]);

        // Gedrueckt gehalten: kein weiterer Befehl, solange sich nichts aendert.
        assert_eq!(anlage.takt(&mut verknuepfungen), vec![]);

        // Loslassen ist die fallende Flanke und bleibt folgenlos.
        anlage.melden(SCHALTER, false);
        assert_eq!(anlage.takt(&mut verknuepfungen), vec![]);

        // Der naechste Druck schaltet wieder um.
        anlage.melden(SCHALTER, true);
        assert_eq!(anlage.takt(&mut verknuepfungen), vec![umschalten(LICHT)]);
    }

    /// Der Schalter: jede Aenderung schaltet um, in beide Richtungen. Seine
    /// Stellung sagt nichts darueber, ob die Lampe brennt.
    #[test]
    fn ein_schalter_schaltet_in_beide_richtungen() {
        let mut anlage = Anlage::neu();
        let mut verknuepfungen = eine(SCHALTER, LICHT, Eingangsart::Schalter);

        anlage.melden(SCHALTER, false);
        assert_eq!(anlage.takt(&mut verknuepfungen), vec![]);

        anlage.melden(SCHALTER, true);
        assert_eq!(anlage.takt(&mut verknuepfungen), vec![umschalten(LICHT)]);

        anlage.melden(SCHALTER, false);
        assert_eq!(
            anlage.takt(&mut verknuepfungen),
            vec![umschalten(LICHT)],
            "beim Zurueckkippen ist nichts passiert — das verhaelt sich wie ein Taster"
        );
    }

    /// Sicherheitsregel 4 in dieser Ecke: der erste gelesene Wert ist eine
    /// Feststellung, keine Flanke. Sonst legte jeder Neustart jedes Licht um,
    /// dessen Schalter gerade geschlossen ist.
    #[test]
    fn der_erste_gelesene_wert_schaltet_nichts() {
        for art in [Eingangsart::Taster, Eingangsart::Schalter] {
            let mut anlage = Anlage::neu();
            let mut verknuepfungen = eine(SCHALTER, LICHT, art);

            // Der Schalter steht beim Start auf „an".
            anlage.melden(SCHALTER, true);
            assert_eq!(
                anlage.takt(&mut verknuepfungen),
                vec![],
                "{art}: der Anfangsstand wurde als Flanke gewertet"
            );
        }
    }

    /// Ein Eingang, der noch nie gemeldet hat — die Klemme fehlt am Bus, der
    /// Kanal ist nicht da. Kein Wert ist nicht „aus".
    #[test]
    fn ein_eingang_ohne_wert_schaltet_nichts() {
        let anlage = Anlage::neu();
        let mut verknuepfungen = eine(SCHALTER, LICHT, Eingangsart::Taster);

        for _ in 0..10 {
            assert_eq!(anlage.takt(&mut verknuepfungen), vec![]);
        }
    }

    /// Nach einer Busstoerung sind alle Istwerte unbekannt. Kommt der Bus
    /// zurueck, ist der erste Wert wieder eine Feststellung — sonst ginge nach
    /// jeder Stoerung im Haus das Licht an.
    #[test]
    fn eine_busstoerung_erzeugt_keine_geisterflanke() {
        let mut anlage = Anlage::neu();
        let mut verknuepfungen = eine(SCHALTER, LICHT, Eingangsart::Schalter);

        anlage.melden(SCHALTER, false);
        assert_eq!(anlage.takt(&mut verknuepfungen), vec![]);

        anlage.bus_verloren();
        assert_eq!(anlage.takt(&mut verknuepfungen), vec![]);

        // Der Bus ist zurueck, der Schalter steht anders als vorher — das ist
        // trotzdem keine beobachtete Flanke, sondern ein neuer Anfangsstand.
        anlage.melden(SCHALTER, true);
        assert_eq!(
            anlage.takt(&mut verknuepfungen),
            vec![],
            "die Rueckkehr des Busses wurde als Flanke gewertet"
        );

        // Ab jetzt zaehlt wieder jede Aenderung.
        anlage.melden(SCHALTER, false);
        assert_eq!(anlage.takt(&mut verknuepfungen), vec![umschalten(LICHT)]);
    }

    /// Der Nutzer aendert die Konfiguration, waehrend Schalter gedrueckt sind.
    /// Ein neuer Stand faengt mit leerem Gedaechtnis an.
    #[test]
    fn eine_neue_konfiguration_schaltet_nichts() {
        let mut anlage = Anlage::neu();
        let mut verknuepfungen = eine(SCHALTER, LICHT, Eingangsart::Schalter);

        anlage.melden(SCHALTER, true);
        assert_eq!(anlage.takt(&mut verknuepfungen), vec![]);

        // So kommt ein neuer Stand aus der Bedien-Welt.
        let mut neue = eine(SCHALTER, LICHT, Eingangsart::Schalter);
        assert_eq!(
            anlage.takt(&mut neue),
            vec![],
            "der neue Stand hat den anliegenden Wert als Flanke gewertet"
        );
    }

    /// n:m, Richtung eins: ein Schalter, mehrere Lichter. Jeder Ausgang
    /// bekommt seinen eigenen Umschaltbefehl.
    #[test]
    fn ein_schalter_schaltet_mehrere_lichter() {
        let mut anlage = Anlage::neu();
        let mut verknuepfungen = Verknuepfungen::neu(vec![
            Verknuepfung {
                eingang: DatenpunktId::neu(SCHALTER),
                ausgang: DatenpunktId::neu(LICHT),
                art: Eingangsart::Taster,
            },
            Verknuepfung {
                eingang: DatenpunktId::neu(SCHALTER),
                ausgang: DatenpunktId::neu(ZWEITES_LICHT),
                art: Eingangsart::Taster,
            },
        ]);

        anlage.melden(SCHALTER, false);
        assert_eq!(anlage.takt(&mut verknuepfungen), vec![]);

        anlage.melden(SCHALTER, true);
        assert_eq!(
            anlage.takt(&mut verknuepfungen),
            vec![umschalten(LICHT), umschalten(ZWEITES_LICHT)]
        );
    }

    /// n:m, Richtung zwei: ein Licht, mehrere Schaltstellen. Jede fuer sich
    /// schaltet um — die Wechselschaltung im Treppenhaus.
    #[test]
    fn ein_licht_ist_von_mehreren_stellen_schaltbar() {
        let mut anlage = Anlage::neu();
        let mut verknuepfungen = Verknuepfungen::neu(vec![
            Verknuepfung {
                eingang: DatenpunktId::neu(SCHALTER),
                ausgang: DatenpunktId::neu(LICHT),
                art: Eingangsart::Taster,
            },
            Verknuepfung {
                eingang: DatenpunktId::neu(ZWEITER_SCHALTER),
                ausgang: DatenpunktId::neu(LICHT),
                art: Eingangsart::Taster,
            },
        ]);

        anlage.melden(SCHALTER, false);
        anlage.melden(ZWEITER_SCHALTER, false);
        assert_eq!(anlage.takt(&mut verknuepfungen), vec![]);

        anlage.melden(SCHALTER, true);
        assert_eq!(anlage.takt(&mut verknuepfungen), vec![umschalten(LICHT)]);

        anlage.melden(ZWEITER_SCHALTER, true);
        assert_eq!(anlage.takt(&mut verknuepfungen), vec![umschalten(LICHT)]);
    }

    /// Derselbe Eingang darf in einer Verknuepfung Taster und in einer anderen
    /// Schalter sein — der Auftrag laesst die Art je Verknuepfung waehlen.
    /// Beide Regeln laufen dann unabhaengig auf demselben Wertepaar.
    #[test]
    fn derselbe_eingang_kann_zwei_arten_tragen() {
        let mut anlage = Anlage::neu();
        let mut verknuepfungen = Verknuepfungen::neu(vec![
            Verknuepfung {
                eingang: DatenpunktId::neu(SCHALTER),
                ausgang: DatenpunktId::neu(LICHT),
                art: Eingangsart::Taster,
            },
            Verknuepfung {
                eingang: DatenpunktId::neu(SCHALTER),
                ausgang: DatenpunktId::neu(ZWEITES_LICHT),
                art: Eingangsart::Schalter,
            },
        ]);

        anlage.melden(SCHALTER, false);
        assert_eq!(anlage.takt(&mut verknuepfungen), vec![]);

        // Steigende Flanke: beide reagieren.
        anlage.melden(SCHALTER, true);
        assert_eq!(
            anlage.takt(&mut verknuepfungen),
            vec![umschalten(LICHT), umschalten(ZWEITES_LICHT)]
        );

        // Fallende Flanke: nur der Schalter.
        anlage.melden(SCHALTER, false);
        assert_eq!(
            anlage.takt(&mut verknuepfungen),
            vec![umschalten(ZWEITES_LICHT)]
        );
    }

    /// Jede Art muss den Weg durch die Datenbank hin und zurueck ueberstehen.
    #[test]
    fn arten_ueberstehen_die_datenbank() {
        for art in [Eingangsart::Taster, Eingangsart::Schalter] {
            assert_eq!(Eingangsart::aus_text(art.als_text()), Some(art));
        }
        assert_eq!(Eingangsart::aus_text("stromstoss"), None);
    }

    /// Ohne Verknuepfungen kostet die Auswertung nichts — der Normalfall in
    /// einer Anlage, in der noch nichts eingerichtet ist.
    #[test]
    fn ohne_verknuepfungen_passiert_nichts() {
        let anlage = Anlage::neu();
        let mut leer = Verknuepfungen::leer();

        assert_eq!(leer.anzahl(), 0);
        assert_eq!(anlage.takt(&mut leer), vec![]);
    }
}
