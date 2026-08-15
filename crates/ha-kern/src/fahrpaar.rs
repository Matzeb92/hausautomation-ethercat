//! Fahrpaare: zwei gegenlaeufige Ausgaenge, die zu einem Antrieb gehoeren.
//!
//! Ein Rollladen haengt an zwei Ausgangskanaelen — einer faehrt auf, einer ab.
//! Beide zugleich zu bestromen ist der Fehler, der nie passieren darf; bei
//! einem Antrieb mit Wendeschuetz waere es ein Kurzschluss, bei einem Rohrmotor
//! ein Betriebszustand, fuer den er nicht gebaut ist.
//!
//! # Warum das hier liegt und nicht bei den Geraeten
//!
//! Die Sicherheitsschicht muss von diesem Zusammenhang wissen — sie erzwingt
//! die Verriegelung beim Schreiben ins Prozessabbild. Sie darf aber keine
//! Geraete kennen: das Geraetemodell liegt ueber ihr, und `ha-sicherheit`
//! haengt allein von `ha-kern` ab.
//!
//! Ein [`Fahrpaar`] ist deshalb genau das, was uebrig bleibt, wenn man von
//! einem Rollladen alles abzieht, was die Sicherheitsschicht nichts angeht:
//! zwei [`DatenpunktId`] und eine Hoechstdauer. Keine Geraeteart, keine Rolle,
//! kein Raum, kein Name. Eine Markise und ein Tor sind dasselbe Paar mit
//! anderen Werten — eine neue Geraeteart kostet in der Sicherheitsschicht
//! keine Zeile.
//!
//! # Wie die Paare dorthin kommen
//!
//! Wie die [`Verknuepfungen`](crate::verknuepfung::Verknuepfungen): die
//! Bedien-Welt baut sie aus der Datenbank fertig und schickt sie als Teil des
//! [`Konfigurationsstand`](crate::zuordnung::Konfigurationsstand) hinunter. Der
//! Zyklus schlaegt nie selbst etwas nach, und weil Zuordnung und Paare in
//! **einem** Zeigertausch ankommen, gibt es keinen Takt, in dem ein Paar auf
//! einen Namen zeigt, den es nach einer Umbenennung gerade nicht gibt.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::datenpunkt::DatenpunktId;

/// Zwei gegenlaeufige Ausgaenge und die Hoechstdauer einer Fahrt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fahrpaar {
    pub auf: DatenpunktId,
    pub ab: DatenpunktId,
    /// Wie lange ein Ausgang laengstens am Stueck bestromt sein darf.
    ///
    /// Sie schuetzt gegen einen **haengenden Fahrbefehl**, also gegen einen
    /// Fehler in dieser Software. Nicht gegen einen klemmenden Behang — dafuer
    /// hat der Rohrmotor Endabschaltung und Thermoschutz. Der Wert gehoert
    /// deshalb ueber die echte Fahrdauer; siehe `docs/betrieb.md`.
    pub abschaltgrenze: Duration,
    /// Wie lange der Antrieb von einer Endlage zur anderen braucht.
    ///
    /// `None` heisst: noch nicht gemessen. Dann gibt es **keine Position** —
    /// weder eine geschaetzte noch eine geratene. Der Antrieb faehrt
    /// vollstaendig normal, nur bleibt seine Position unbekannt, und nur die
    /// Endlagen sind anfahrbar.
    ///
    /// Anders als [`Fahrpaar::abschaltgrenze`] ist das eine **Messung und keine
    /// Grenze**: sie ist der Nenner der Schaetzung, und ein zu grosszuegiger
    /// Wert macht sie nicht sicherer, sondern falsch.
    pub fahrdauer: Option<Duration>,
}

impl Fahrpaar {
    /// Um wie viel eine Fahrt in die Endlage laenger bestromt wird als die
    /// reine Fahrdauer.
    ///
    /// Das ist die **Selbstreferenzierung**: der Rohrmotor stoppt sich an
    /// seiner eigenen Endabschaltung, und weil laenger bestromt wurde als die
    /// Strecke dauert, ist danach sicher, dass er wirklich dort steht. Ohne
    /// den Zuschlag endete die Fahrt rechnerisch bei „ungefaehr null" und die
    /// Schaetzung driftete von Fahrt zu Fahrt weiter.
    pub const ENDLAGENZUSCHLAG: u32 = 10;

    /// Wie lange eine Fahrt in eine Endlage laengstens bestromt werden soll.
    ///
    /// `None`, solange die Fahrdauer nicht gemessen ist — dann begrenzt allein
    /// [`Fahrpaar::abschaltgrenze`], und der Antrieb faehrt wie vor Phase 2b.
    pub fn endlagenfahrt(&self) -> Option<Duration> {
        self.fahrdauer
            .map(|fahrdauer| fahrdauer + fahrdauer * Self::ENDLAGENZUSCHLAG / 100)
    }
}

/// Alle Fahrpaare einer Anlage, samt Verzeichnis fuer den Takt.
///
/// Im Takt wird darin nur nachgeschlagen — das Verzeichnis entsteht einmal
/// beim Bauen, in der Bedien-Welt.
#[derive(Debug, Default, Clone)]
pub struct Fahrpaare {
    eintraege: Vec<Fahrpaar>,
    /// Jeder Datenpunkt, der zu irgendeinem angebotenen Paar gehoert.
    ///
    /// `Some(nummer)` zeigt auf sein Paar in `eintraege`, `None` heisst
    /// **gebunden, aber ohne fahrbares Paar** — siehe [`Fahrpaare::neu`].
    verzeichnis: BTreeMap<DatenpunktId, Option<usize>>,
}

impl Fahrpaare {
    pub fn leer() -> Self {
        Self::default()
    }

    /// Baut aus der Liste der Bedien-Welt den Stand, den der Zyklus abfaehrt.
    ///
    /// # Was hier abgewiesen wird
    ///
    /// Ein Paar, dessen beide Seiten derselbe Datenpunkt sind, und ein Paar,
    /// das einen Datenpunkt beansprucht, der schon zu einem frueheren gehoert.
    /// Beides ist eine Konfiguration, die es nicht geben darf: ein Ausgang, der
    /// in zwei Antrieben steckt, haette zwei Sollzustaende, und dann waere die
    /// Verriegelung genau das, was sie nie sein darf — eine Frage der
    /// Reihenfolge.
    ///
    /// Abgewiesen heisst **nicht** freigegeben: die Datenpunkte eines
    /// verworfenen Paares bleiben im Verzeichnis stehen, mit `None`. Sie lassen
    /// sich damit weder fahren noch schalten. Ein widerspruechlich
    /// konfigurierter Antrieb steht still — er darf nicht dadurch, dass sein
    /// Paar verworfen wurde, ueber einen gewoehnlichen Schaltbefehl erreichbar
    /// werden.
    pub fn neu(eintraege: Vec<Fahrpaar>) -> Self {
        let mut verzeichnis: BTreeMap<DatenpunktId, Option<usize>> = BTreeMap::new();
        let mut behalten = Vec::with_capacity(eintraege.len());

        for paar in eintraege {
            let brauchbar = paar.auf != paar.ab
                && !verzeichnis.contains_key(&paar.auf)
                && !verzeichnis.contains_key(&paar.ab);

            let nummer = brauchbar.then_some(behalten.len());
            // Auch beim verworfenen Paar: gebunden bleibt gebunden.
            verzeichnis.entry(paar.auf.clone()).or_insert(nummer);
            verzeichnis.entry(paar.ab.clone()).or_insert(nummer);
            if brauchbar {
                behalten.push(paar);
            }
        }

        Self {
            eintraege: behalten,
            verzeichnis,
        }
    }

    pub fn anzahl(&self) -> usize {
        self.eintraege.len()
    }

    pub fn alle(&self) -> impl Iterator<Item = &Fahrpaar> {
        self.eintraege.iter()
    }

    /// Ob dieser Datenpunkt zu einem Antrieb gehoert.
    ///
    /// Wer hier `true` sagt, ist **kein** gewoehnlicher Schaltausgang mehr: ein
    /// `Befehl::Schalten` auf ihn geht an der Verriegelung vorbei und wird
    /// deshalb abgewiesen.
    pub fn gebunden(&self, id: &DatenpunktId) -> bool {
        self.verzeichnis.contains_key(id)
    }

    /// Die Nummer des Paares, zu dem ein Datenpunkt gehoert.
    pub fn nummer(&self, id: &DatenpunktId) -> Option<usize> {
        self.verzeichnis.get(id).copied().flatten()
    }

    pub fn paar(&self, nummer: usize) -> Option<&Fahrpaar> {
        self.eintraege.get(nummer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paar(auf: &str, ab: &str) -> Fahrpaar {
        Fahrpaar {
            auf: DatenpunktId::neu(auf),
            ab: DatenpunktId::neu(ab),
            abschaltgrenze: Duration::from_secs(30),
            fahrdauer: Some(Duration::from_secs(20)),
        }
    }

    /// Die Referenzfahrt laeuft ueber die gemessene Strecke hinaus — sonst
    /// endete sie bei „ungefaehr null" und die Schaetzung driftete weiter.
    #[test]
    fn die_endlagenfahrt_traegt_ihren_zuschlag() {
        let mit = paar("r.auf", "r.ab");
        assert_eq!(mit.endlagenfahrt(), Some(Duration::from_secs(22)));

        let ohne = Fahrpaar {
            fahrdauer: None,
            ..paar("r.auf", "r.ab")
        };
        assert_eq!(
            ohne.endlagenfahrt(),
            None,
            "ohne gemessene Fahrdauer darf keine Dauer erfunden werden"
        );
    }

    #[test]
    fn beide_datenpunkte_finden_ihr_paar() {
        let paare = Fahrpaare::neu(vec![paar("r.sued.auf", "r.sued.ab")]);

        let nummer = paare
            .nummer(&DatenpunktId::neu("r.sued.ab"))
            .expect("der Datenpunkt gehoert zum Paar");
        assert_eq!(Some(nummer), paare.nummer(&DatenpunktId::neu("r.sued.auf")));
        assert_eq!(
            paare.paar(nummer).map(|paar| paar.abschaltgrenze),
            Some(Duration::from_secs(30))
        );
        assert!(!paare.gebunden(&DatenpunktId::neu("licht.kueche")));
    }

    /// Ein Ausgang in zwei Antrieben haette zwei Sollzustaende. Das zweite Paar
    /// faellt weg — aber sein zweiter Ausgang bleibt gebunden und damit
    /// unschaltbar.
    #[test]
    fn ein_doppelt_beanspruchter_ausgang_verwirft_das_zweite_paar() {
        let paare = Fahrpaare::neu(vec![
            paar("r.sued.auf", "r.sued.ab"),
            paar("r.sued.ab", "r.west.ab"),
        ]);

        assert_eq!(paare.anzahl(), 1);
        assert_eq!(paare.nummer(&DatenpunktId::neu("r.west.ab")), None);
        assert!(
            paare.gebunden(&DatenpunktId::neu("r.west.ab")),
            "der Ausgang eines verworfenen Paares waere ueber einen Schaltbefehl erreichbar"
        );
    }

    #[test]
    fn ein_paar_auf_sich_selbst_faellt_weg() {
        let paare = Fahrpaare::neu(vec![paar("r.sued.auf", "r.sued.auf")]);

        assert_eq!(paare.anzahl(), 0);
        assert!(paare.gebunden(&DatenpunktId::neu("r.sued.auf")));
        assert_eq!(paare.nummer(&DatenpunktId::neu("r.sued.auf")), None);
    }
}
