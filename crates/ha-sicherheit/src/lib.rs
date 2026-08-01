//! Sicherheitsschicht — hier kommt nichts vorbei.
//!
//! Dieses Crate haelt als einziges das `Schreibrecht` aus `ha-kern` und ist
//! damit der einzige Weg, das Zustandsabbild zu veraendern. Jeder Befehl
//! durchlaeuft [`Sicherheitsschicht::anwenden`], gleich ob er vom Touch-Panel,
//! aus der Diagnose, aus einer Szene, einem Zeitplan oder der API stammt.
//!
//! Zwei Wege fuehren durch diese Schicht, und beide muessen es:
//!
//! - **hinunter** — [`Sicherheitsschicht::anwenden`] nimmt Befehle entgegen und
//!   fuehrt daraus den Sollzustand; [`Sicherheitsschicht::sollwert`] gibt ihn
//!   dem Zyklus, der ihn zur Quelle schreibt.
//! - **herauf** — [`Sicherheitsschicht::rueckmeldung`] nimmt, was die Quelle
//!   meldet, und legt es ins Zustandsabbild.
//!
//! Der Sollzustand ist nicht nur Durchgangsposten: ab Phase 2 braucht die
//! Richtungsverriegelung genau ihn, um zu wissen, ob der Gegenausgang laeuft.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

use ha_kern::befehl::Befehl;
use ha_kern::datenpunkt::{DatenpunktId, Wert};
use ha_kern::zuordnung::Zuordnung;
use ha_kern::zustandsabbild::{Schreibrecht, Zustandsabbild};

/// Traegerin des Schreibrechts.
#[derive(Debug)]
pub struct Sicherheitsschicht {
    recht: Schreibrecht,
    /// Was die Bedien-Welt an den Ausgaengen will — geprueft, aber noch nicht
    /// zur Quelle uebertragen.
    soll: BTreeMap<DatenpunktId, Wert>,
}

impl Sicherheitsschicht {
    /// Nimmt das Schreibrecht per Wert entgegen. Danach besitzt es niemand
    /// sonst mehr — `Schreibrecht` ist nicht klonbar.
    pub fn neu(recht: Schreibrecht) -> Self {
        Self {
            recht,
            soll: BTreeMap::new(),
        }
    }

    /// Prueft einen Befehl und uebernimmt ihn in den Sollzustand.
    ///
    /// Phase 1 prueft noch nichts: es gibt ausschliesslich einzelne digitale
    /// Ausgaenge ohne Gegenlaeufigkeit. Ab Phase 2 werden hier erzwungen —
    /// und nirgendwo sonst:
    ///
    /// - Richtungsverriegelung gegenlaeufiger Ausgaenge
    /// - Umschaltpause von mindestens 500 ms vor Richtungswechsel
    /// - Laufzeitbegrenzung je Fahrbewegung
    /// - Grenzwerte bei Analogausgaengen (Phase 5)
    pub fn anwenden(&mut self, befehl: Befehl) -> Result<(), Sicherheitsfehler> {
        match befehl {
            Befehl::Schalten { datenpunkt, wert } => {
                match self.soll.get_mut(&datenpunkt) {
                    Some(vorhanden) => *vorhanden = wert,
                    None => {
                        self.soll.insert(datenpunkt, wert);
                    }
                }
                Ok(())
            }
        }
    }

    /// Der Wert, den ein Ausgang fuehren soll.
    ///
    /// Ohne Befehl gilt **aus**. Das ist Sicherheitsregel 4: Ausgaenge starten
    /// aus, nicht in einem zufaelligen oder uebernommenen Zustand. Der Zyklus
    /// schreibt diesen Wert in jedem Takt hinunter — auch unveraendert. Das
    /// treibt einen Ausgang, den niemand befohlen hat, aktiv nach aus, statt
    /// darauf zu vertrauen, dass die Klemme schon aus sein wird.
    pub fn sollwert(&self, id: &DatenpunktId) -> Wert {
        self.soll.get(id).copied().unwrap_or(Wert::Digital(false))
    }

    /// Nimmt entgegen, was die Quelle meldet, und legt es ins Zustandsabbild.
    ///
    /// Laeuft ueber diese Schicht, weil sie das Schreibrecht haelt — und weil
    /// ab Phase 2 hier Meldungen ausgewertet werden, die Sicherheitsregeln
    /// ausloesen (Laufzeitueberwachung, Windsensor).
    ///
    /// **Was hier ankommt, ist bei digitalen Ausgaengen kein Messwert.** Die
    /// Klemme spiegelt ihr eigenes Prozessabbild zurueck: sie bestaetigt, dass
    /// das Bit angekommen ist, nicht dass die Lampe brennt oder der Motor
    /// dreht. Der "Ist"-Wert eines Ausgangs heisst deshalb genau "befohlen und
    /// zum Bus uebertragen". Kabelbruch hinter der Klemme, defektes
    /// Leuchtmittel oder klebendes Relais bleiben unsichtbar. Wer daraus
    /// spaeter eine Anzeige baut, darf keine Rueckmeldung vortaeuschen, die es
    /// nicht gibt — echte Rueckmeldung braucht einen eigenen Eingang, der den
    /// Stromfluss oder die Endlage meldet.
    ///
    /// Bei Eingaengen ist der Wert dagegen das, was die Anlage liefert.
    pub fn rueckmeldung(&mut self, abbild: &mut Zustandsabbild, id: &DatenpunktId, wert: Wert) {
        abbild.schreiben(&mut self.recht, id, wert);
    }

    /// Raeumt auf, nachdem der Nutzer die Konfiguration geaendert hat.
    ///
    /// Datenpunkte, die es in der neuen Zuordnung nicht mehr gibt, verlieren
    /// ihren Sollwert und ihren Eintrag im Zustandsabbild.
    ///
    /// Das ist Sicherheitsregel 4 nach einer Umbenennung: benennt der Nutzer
    /// `mock.p2.k1` in `licht.kueche` um, waehrend der Ausgang an ist, faellt
    /// der Ausgang aus. Der neue Datenpunkt hat keinen Sollwert, und ohne
    /// Sollwert gilt **aus**.
    ///
    /// Das ist eine Entscheidung und kein Versehen: einen Sollwert ueber einen
    /// Identitaetswechsel mitzuschleppen hiesse, dass die Sicherheitsschicht
    /// annimmt, zwei verschieden benannte Datenpunkte seien dieselbe Sache.
    /// Spaetestens bei der Richtungsverriegelung waere diese Annahme
    /// gefaehrlich. Beim Einmessen ist das Verhalten sogar nuetzlich:
    /// Einschalten unter dem neuen Namen bestaetigt, dass die Benennung sitzt.
    pub fn zuordnung_gewechselt(&mut self, abbild: &mut Zustandsabbild, neu: &Zuordnung) {
        self.soll.retain(|id, _| neu.eintrag(id).is_some());
        abbild.behalten(&mut self.recht, |id| neu.eintrag(id).is_some());
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sicherheitsfehler {
    /// Der Befehl wurde von einer Sicherheitsregel abgelehnt.
    Abgelehnt(&'static str),
}

impl fmt::Display for Sicherheitsfehler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Abgelehnt(grund) => write!(f, "Befehl abgelehnt: {grund}"),
        }
    }
}

impl Error for Sicherheitsfehler {}

#[cfg(test)]
mod tests {
    use super::*;

    use ha_kern::zustandsabbild::kern_starten;

    #[test]
    fn ausgang_ohne_befehl_ist_aus() {
        let (_abbild, recht) = kern_starten();
        let sicherheit = Sicherheitsschicht::neu(recht);

        assert_eq!(
            sicherheit.sollwert(&DatenpunktId::neu("nie.befohlen")),
            Wert::Digital(false)
        );
    }

    #[test]
    fn befehl_wird_zum_sollwert() {
        let (_abbild, recht) = kern_starten();
        let mut sicherheit = Sicherheitsschicht::neu(recht);
        let id = DatenpunktId::neu("licht.kueche");

        assert_eq!(
            sicherheit.anwenden(Befehl::Schalten {
                datenpunkt: id.clone(),
                wert: Wert::Digital(true),
            }),
            Ok(())
        );
        assert_eq!(sicherheit.sollwert(&id), Wert::Digital(true));

        assert_eq!(
            sicherheit.anwenden(Befehl::Schalten {
                datenpunkt: id.clone(),
                wert: Wert::Digital(false),
            }),
            Ok(())
        );
        assert_eq!(sicherheit.sollwert(&id), Wert::Digital(false));
    }

    /// Ein Befehl allein aendert das Zustandsabbild nicht. Was dort steht,
    /// kommt von der Quelle zurueck — nicht aus dem Wunsch der Bedien-Welt.
    #[test]
    fn befehl_allein_faelscht_das_abbild_nicht() {
        let (mut abbild, recht) = kern_starten();
        let mut sicherheit = Sicherheitsschicht::neu(recht);
        let id = DatenpunktId::neu("licht.kueche");

        assert_eq!(
            sicherheit.anwenden(Befehl::Schalten {
                datenpunkt: id.clone(),
                wert: Wert::Digital(true),
            }),
            Ok(())
        );
        assert_eq!(abbild.lesen(&id), None);

        sicherheit.rueckmeldung(&mut abbild, &id, Wert::Digital(true));
        assert_eq!(abbild.lesen(&id), Some(Wert::Digital(true)));
    }

    /// Sicherheitsregel 4 nach einer Umbenennung: der neue Name startet aus,
    /// und der alte Zustand bleibt nicht als Geist stehen.
    #[test]
    fn umbenannter_ausgang_faellt_in_den_definierten_zustand() {
        use ha_kern::datenpunkt::{Kanaladresse, Leserichtung, QuellenId};
        use ha_kern::zuordnung::Eintrag;

        let (mut abbild, recht) = kern_starten();
        let mut sicherheit = Sicherheitsschicht::neu(recht);
        let alt = DatenpunktId::neu("mock.p2.k1");
        let neu = DatenpunktId::neu("licht.kueche");

        // Beim Einmessen unter der Adresse eingeschaltet.
        assert_eq!(
            sicherheit.anwenden(Befehl::Schalten {
                datenpunkt: alt.clone(),
                wert: Wert::Digital(true),
            }),
            Ok(())
        );
        sicherheit.rueckmeldung(&mut abbild, &alt, Wert::Digital(true));
        assert_eq!(sicherheit.sollwert(&alt), Wert::Digital(true));

        // Derselbe Kanal, jetzt benannt.
        let mut zuordnung = Zuordnung::leer();
        zuordnung.aufnehmen(
            neu.clone(),
            Eintrag {
                quelle: QuellenId::neu("mock"),
                adresse: Kanaladresse::neu("mock.p2.k1"),
                richtung: Leserichtung::Ausgang,
            },
        );
        sicherheit.zuordnung_gewechselt(&mut abbild, &zuordnung);

        assert_eq!(sicherheit.sollwert(&alt), Wert::Digital(false));
        assert_eq!(sicherheit.sollwert(&neu), Wert::Digital(false));
        assert_eq!(abbild.lesen(&alt), None);
    }
}
