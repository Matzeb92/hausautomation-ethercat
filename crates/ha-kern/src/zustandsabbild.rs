//! Zustandsabbild und Schreibrecht.
//!
//! Lesen darf jeder. Schreiben verlangt zusaetzlich ein [`Schreibrecht`] —
//! einen Wert, den kein anderes Crate konstruieren kann, weil sein Feld privat
//! ist. `ha-dienst` erzeugt das Paar beim Start mit [`kern_starten`] und
//! uebergibt das Schreibrecht per Wert an `ha-sicherheit`; dort bleibt es.
//!
//! Damit ist "kein Bedienpfad umgeht die Sicherheitsschicht" eine Eigenschaft,
//! die der Compiler prueft, und keine Konvention: `ha-geraete` und `ha-api`
//! bekommen nur `&Zustandsabbild` und koennen mangels `Schreibrecht` gar keinen
//! Schreibaufruf hinschreiben, der uebersetzt.

use std::collections::BTreeMap;

use crate::datenpunkt::{DatenpunktId, Tausendstel, Wert};

/// Wie weit ein Analogwert sich bewegen muss, damit es eine Aenderung ist.
///
/// **0,1 Einheit**, also 0,1 °C an einem Fuehler und 0,1 % an einem Stellwert.
///
/// # Warum es das gibt
///
/// Ein Analogeingang zappelt im letzten Bit. Ohne Totband waere jeder Takt
/// eine Aenderung, und der Zyklus veroeffentlichte 200-mal je Sekunde — jedes
/// Mal ein Zeigertausch und das Umkopieren des ganzen Abbilds. Die Bedien-Welt
/// faengt davon schon einiges ab, weil sie im Abholtakt vergleicht und nur den
/// Unterschied schickt; die Arbeit im **Takt** faengt sie nicht ab, und der
/// Takt ist die Stelle mit den harten Zusagen.
///
/// # Warum hier und nicht im Adapter
///
/// Weil hier ohnehin schon entschieden wird, was als Aenderung zaehlt — und
/// weil es hier **einmal** steht. Im Adapter braeuchte jede Quelle ihre eigene
/// Fassung: Mock, EtherCAT, spaeter Modbus. Zwei Fassungen derselben Regel
/// laufen auseinander; dieselbe Ueberlegung steht bei Regel 5 in
/// `ha_quellen::mock`.
///
/// # Warum der Wert nicht uebernommen wird, statt nur den Merker zu sparen
///
/// Damit die Vergleichsbasis der zuletzt **angenommene** Wert bleibt. Eine
/// langsame Drift in Schritten unter dem Totband summiert sich damit und kommt
/// durch; ein Zappeln um denselben Punkt nie. Wuerde still uebernommen und nur
/// nicht gemeldet, verschoebe sich die Basis mit jedem Takt, und die Anzeige
/// koennte beliebig weit hinterherhaengen.
///
/// # Warum eine feste Zahl und keine Einstellung
///
/// Ein Digit der EL3204 ist genau 0,1 °C — ein Digit auf und ein Digit ab sind
/// nicht auseinanderzuhalten, und die Anzeige mit einer Nachkommastelle liegt
/// damit hoechstens um ihre eigene Genauigkeit daneben. Eine Einstellung
/// dafuer aenderte nur an den Extremen etwas und kostete den Nutzer eine
/// Entscheidung, die er ohne Anschauung treffen muesste — dieselbe Ueberlegung
/// wie beim Nachholfenster der Zeitplaene.
pub const TOTBAND: Tausendstel = Tausendstel::neu(100);

/// Ob dieser Schreibvorgang eine Aenderung ist.
///
/// Fuer ein Bit ist die Frage einfach: es ist anders oder nicht. Fuer einen
/// Analogwert entscheidet das [`TOTBAND`], und zwar **echt groesser** — ein
/// Schritt von genau einem Digit ist von Rauschen nicht zu unterscheiden.
///
/// Ein Wechsel der Wertart zaehlt immer. Er kommt vor, wenn aus einem Bitkanal
/// ein Analogkanal wird; ein alter `Digital`-Wert, der stehenbliebe, waere eine
/// Aussage ueber eine Klemme, die nicht mehr dort steckt.
fn zaehlt_als_aenderung(vorhanden: Wert, neu: Wert) -> bool {
    match (vorhanden, neu) {
        (Wert::Analog(alt), Wert::Analog(neu)) => {
            let abstand = i64::from(neu.tausendstel()) - i64::from(alt.tausendstel());
            abstand.abs() > i64::from(TOTBAND.tausendstel())
        }
        (alt, neu) => alt != neu,
    }
}

/// Nachweis der Schreibberechtigung.
///
/// Das Feld ist privat — ausserhalb von `ha-kern` laesst sich der Typ nicht
/// konstruieren. Er ist weder `Clone` noch `Copy`: wer ihn weitergibt, hat ihn
/// danach nicht mehr.
#[derive(Debug)]
pub struct Schreibrecht(());

/// Der gemeinsam gelesene Zustand aller Datenpunkte.
///
/// Die Echtzeit-Welt haelt das Original und schreibt hinein, die Bedien-Welt
/// liest eine Abschrift. Wie die Abschrift ohne Sperre hinueberkommt, steht in
/// [`crate::verteilung`].
#[derive(Debug, Default)]
pub struct Zustandsabbild {
    werte: BTreeMap<DatenpunktId, Wert>,
    /// Ob sich seit der letzten Veroeffentlichung wirklich ein Wert geaendert
    /// hat. Spart dem Zyklus in einem stillen Haus jede Arbeit.
    veraendert: bool,
}

impl Zustandsabbild {
    /// Liest einen Datenpunkt. Fuer jeden zugaenglich.
    ///
    /// `None` heisst: die Quelle hat diesen Kanal noch nie gemeldet — vor dem
    /// ersten Buszyklus, oder weil er ihr unbekannt ist.
    ///
    /// **Was hier steht, ist bei digitalen Ausgaengen keine Messung.** Die
    /// Klemme spiegelt nur ihr eigenes Prozessabbild zurueck; sie meldet nicht,
    /// ob die Lampe wirklich brennt. Der Wert heisst also "befohlen und zum Bus
    /// uebertragen", nicht "in der Anlage eingetreten". Ein Kabelbruch hinter
    /// der Klemme, ein defektes Leuchtmittel, ein haengendes Relais sind hier
    /// nicht zu sehen. Die Oberflaeche darf daraus keine groessere Sicherheit
    /// ableiten, als der Wert hergibt.
    pub fn lesen(&self, id: &DatenpunktId) -> Option<Wert> {
        self.werte.get(id).copied()
    }

    /// Liest alle Datenpunkte. Fuer jeden zugaenglich.
    pub fn alle(&self) -> impl Iterator<Item = (&DatenpunktId, &Wert)> {
        self.werte.iter()
    }

    pub fn anzahl(&self) -> usize {
        self.werte.len()
    }

    /// Setzt einen Datenpunkt. Nur mit Schreibrecht, also nur aus
    /// `ha-sicherheit` heraus.
    ///
    /// Nimmt die Id geliehen und klont sie nur beim ersten Mal: der Aufruf
    /// steht im Takt, und ab dem zweiten Zyklus soll er nicht mehr allokieren.
    ///
    /// Der Aenderungsmerker wird nur gesetzt, wenn der Wert sich wirklich
    /// unterscheidet. Der Zyklus schreibt in jedem Takt alle Ausgaenge
    /// hinunter und bekommt alle Werte zurueck; ohne diesen Vergleich saehe
    /// jeder Takt wie eine Aenderung aus, und die Bedien-Welt bekaeme 200-mal
    /// je Sekunde denselben Zustand vorgelegt.
    ///
    /// Bei einem Analogwert entscheidet darueber das [`TOTBAND`]: eine
    /// Aenderung darunter wird **gar nicht erst uebernommen**. Siehe dort.
    pub fn schreiben(&mut self, _recht: &mut Schreibrecht, id: &DatenpunktId, wert: Wert) {
        match self.werte.get_mut(id) {
            Some(vorhanden) => {
                if zaehlt_als_aenderung(*vorhanden, wert) {
                    *vorhanden = wert;
                    self.veraendert = true;
                }
            }
            None => {
                self.werte.insert(id.clone(), wert);
                self.veraendert = true;
            }
        }
    }

    /// Wirft alles weg, was der Pruefung nicht standhaelt.
    ///
    /// Gebraucht nach einer Umkonfiguration: benennt der Nutzer einen Kanal um,
    /// verschwindet der alte Datenpunkt. Bliebe sein Wert stehen, wuerde die
    /// Oberflaeche einen Zustand anzeigen, den niemand mehr bedient.
    ///
    /// Verlangt Schreibrecht wie [`Zustandsabbild::schreiben`] — hier
    /// verschwinden Werte, und das ist eine Aenderung am Zustand der Anlage.
    pub fn behalten(
        &mut self,
        _recht: &mut Schreibrecht,
        pruefung: impl Fn(&DatenpunktId) -> bool,
    ) {
        let vorher = self.werte.len();
        self.werte.retain(|id, _| pruefung(id));
        if self.werte.len() != vorher {
            self.veraendert = true;
        }
    }

    /// Ob sich seit der letzten Bestaetigung ein Wert geaendert hat.
    pub fn veraendert(&self) -> bool {
        self.veraendert
    }

    /// Setzt den Aenderungsmerker zurueck.
    ///
    /// Braucht **kein** Schreibrecht: hier aendert sich kein Wert und damit
    /// nichts an der Anlage. Der Merker sagt nur, ob jemand die Werte schon
    /// abgeholt hat. Wer ihn zurechtruecken wollte, koennte damit hoechstens
    /// eine Veroeffentlichung verpassen — nie einen Ausgang schalten.
    pub fn veraenderung_bestaetigen(&mut self) {
        self.veraendert = false;
    }
}

/// Erzeugt ein leeres Zustandsabbild und das dazugehoerige Schreibrecht.
///
/// Aufzurufen genau einmal beim Start in `ha-dienst`. Ein zweiter Aufruf liefert
/// zwar ein weiteres Paar, aber ein Schreibrecht wirkt nur zusammen mit einem
/// `&mut Zustandsabbild` — und das Original besitzt allein die Echtzeit-Welt.
pub fn kern_starten() -> (Zustandsabbild, Schreibrecht) {
    (Zustandsabbild::default(), Schreibrecht(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schreiben_und_lesen() {
        let (mut abbild, mut recht) = kern_starten();
        let id = DatenpunktId::neu("licht.kueche");

        assert_eq!(abbild.lesen(&id), None);
        abbild.schreiben(&mut recht, &id, Wert::Digital(true));
        assert_eq!(abbild.lesen(&id), Some(Wert::Digital(true)));

        abbild.schreiben(&mut recht, &id, Wert::Digital(false));
        assert_eq!(abbild.lesen(&id), Some(Wert::Digital(false)));
        assert_eq!(abbild.anzahl(), 1);
    }

    #[test]
    fn derselbe_wert_ist_keine_aenderung() {
        let (mut abbild, mut recht) = kern_starten();
        let id = DatenpunktId::neu("licht.kueche");

        abbild.schreiben(&mut recht, &id, Wert::Digital(true));
        assert!(abbild.veraendert());

        abbild.veraenderung_bestaetigen();
        assert!(!abbild.veraendert());

        // Der Zyklus schreibt in jedem Takt denselben Wert hinunter und
        // bekommt ihn zurueck. Das ist keine Aenderung.
        abbild.schreiben(&mut recht, &id, Wert::Digital(true));
        assert!(!abbild.veraendert());

        abbild.schreiben(&mut recht, &id, Wert::Digital(false));
        assert!(abbild.veraendert());
    }

    #[test]
    fn weggefallene_datenpunkte_verschwinden() {
        let (mut abbild, mut recht) = kern_starten();
        let bleibt = DatenpunktId::neu("licht.kueche");
        let geht = DatenpunktId::neu("mock.p2.k1");

        abbild.schreiben(&mut recht, &bleibt, Wert::Digital(true));
        abbild.schreiben(&mut recht, &geht, Wert::Digital(true));
        abbild.veraenderung_bestaetigen();

        abbild.behalten(&mut recht, |id| id != &geht);

        assert_eq!(abbild.lesen(&geht), None);
        assert_eq!(abbild.lesen(&bleibt), Some(Wert::Digital(true)));
        assert!(abbild.veraendert());
    }

    /// **Das Totband.** Jeder Test hier wird rot, wenn genau eine Zeile davon
    /// verschwindet.
    mod totband {
        use super::*;

        fn analog(tausendstel: i32) -> Wert {
            Wert::Analog(Tausendstel::neu(tausendstel))
        }

        fn fuehler() -> DatenpunktId {
            DatenpunktId::neu("temperatur.wohnen")
        }

        /// Der Fall, um dessentwillen es das Totband gibt: ein Fuehler, der im
        /// letzten Bit zappelt. Ohne diese Regel waere jeder Takt eine
        /// Veroeffentlichung.
        #[test]
        fn ein_zappelndes_letztes_bit_ist_keine_aenderung() {
            let (mut abbild, mut recht) = kern_starten();
            abbild.schreiben(&mut recht, &fuehler(), analog(21_500));
            abbild.veraenderung_bestaetigen();

            for wert in [21_600, 21_400, 21_500, 21_600] {
                abbild.schreiben(&mut recht, &fuehler(), analog(wert));
            }

            assert!(!abbild.veraendert(), "das Zappeln ist durchgekommen");
            assert_eq!(
                abbild.lesen(&fuehler()),
                Some(analog(21_500)),
                "die Vergleichsbasis ist mitgewandert"
            );
        }

        /// Die Gegenprobe, und sie traegt die Entscheidung, den Wert gar nicht
        /// erst zu uebernehmen: eine Drift in lauter kleinen Schritten kommt
        /// durch, weil sie sich gegen denselben Ausgangswert summiert.
        #[test]
        fn eine_drift_in_kleinen_schritten_kommt_durch() {
            let (mut abbild, mut recht) = kern_starten();
            abbild.schreiben(&mut recht, &fuehler(), analog(21_000));
            abbild.veraenderung_bestaetigen();

            abbild.schreiben(&mut recht, &fuehler(), analog(21_080));
            assert!(
                !abbild.veraendert(),
                "80 Tausendstel sind unter dem Totband"
            );

            abbild.schreiben(&mut recht, &fuehler(), analog(21_160));
            assert!(
                abbild.veraendert(),
                "die Drift wurde gegen den zuletzt gemeldeten Wert verrechnet"
            );
            assert_eq!(abbild.lesen(&fuehler()), Some(analog(21_160)));
        }

        /// Genau ein Digit einer EL3204. Von Rauschen nicht zu unterscheiden,
        /// also keine Aenderung — deshalb wird echt groesser verglichen.
        #[test]
        fn genau_das_totband_reicht_nicht() {
            let (mut abbild, mut recht) = kern_starten();
            abbild.schreiben(&mut recht, &fuehler(), analog(0));
            abbild.veraenderung_bestaetigen();

            abbild.schreiben(&mut recht, &fuehler(), analog(TOTBAND.tausendstel()));
            assert!(!abbild.veraendert());

            abbild.schreiben(&mut recht, &fuehler(), analog(TOTBAND.tausendstel() + 1));
            assert!(abbild.veraendert());
        }

        /// Der erste Wert ist immer eine Aenderung — vorher gab es nichts, und
        /// „noch nie gemeldet" ist nicht null.
        #[test]
        fn der_erste_wert_kommt_immer_durch() {
            let (mut abbild, mut recht) = kern_starten();
            abbild.schreiben(&mut recht, &fuehler(), analog(1));

            assert!(abbild.veraendert());
            assert_eq!(abbild.lesen(&fuehler()), Some(analog(1)));
        }

        /// Ein Bit aendert sich oder nicht. Das Totband fasst es nicht an.
        #[test]
        fn digitale_werte_bleiben_unberuehrt() {
            let (mut abbild, mut recht) = kern_starten();
            let licht = DatenpunktId::neu("licht.kueche");
            abbild.schreiben(&mut recht, &licht, Wert::Digital(false));
            abbild.veraenderung_bestaetigen();

            abbild.schreiben(&mut recht, &licht, Wert::Digital(true));
            assert!(abbild.veraendert());
        }

        /// Wird aus einem Bitkanal ein Analogkanal, gilt der alte Wert nichts
        /// mehr — gleich, wie nah die Zahlen beieinander liegen.
        #[test]
        fn ein_wechsel_der_wertart_zaehlt_immer() {
            let (mut abbild, mut recht) = kern_starten();
            let punkt = DatenpunktId::neu("kanal.p3.k1");
            abbild.schreiben(&mut recht, &punkt, Wert::Digital(false));
            abbild.veraenderung_bestaetigen();

            abbild.schreiben(&mut recht, &punkt, analog(0));

            assert!(abbild.veraendert());
            assert_eq!(abbild.lesen(&punkt), Some(analog(0)));
        }
    }
}
