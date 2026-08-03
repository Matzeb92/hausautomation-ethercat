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

/// Ob ein Sollwert eine Busstoerung ueberdauern darf.
///
/// Ein Schaltausgang nimmt nach einer Stoerung wieder an, was zuletzt befohlen
/// war: die Lampe im Wohnzimmer war an, sie ist wieder an. Eine **Fahrbewegung**
/// darf das nie. Ein Rollladen, der nach einem Stromausfall von selbst
/// losfaehrt, faehrt in eine Lage, die niemand mehr befohlen hat und die
/// niemand beobachtet — auf ein Hindernis, in den vereisten Rahmen, in den
/// Sturm, aus dem er gerade eingefahren wurde.
///
/// Bewusst **nicht** `non_exhaustive`, und vergeben wird die Kennzeichnung in
/// einem `match` ueber [`Befehl`]: ein neuer Befehlstyp loest dort einen
/// Uebersetzungsfehler aus, und es muss entschieden werden, was fuer ihn gilt.
/// Eine stillschweigende Vorgabe gibt es nicht.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wiederaufnahme {
    /// Gilt nach der Stoerung unveraendert weiter.
    Erlaubt,
    /// Wird bei der Stoerung verworfen und nie von selbst wieder aufgenommen.
    Verboten,
}

/// Ein Sollwert mit der Frage, ob er eine Stoerung ueberdauert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Sollstand {
    wert: Wert,
    wiederaufnahme: Wiederaufnahme,
}

/// Traegerin des Schreibrechts.
#[derive(Debug)]
pub struct Sicherheitsschicht {
    recht: Schreibrecht,
    /// Was die Bedien-Welt an den Ausgaengen will — geprueft, aber noch nicht
    /// zur Quelle uebertragen.
    soll: BTreeMap<DatenpunktId, Sollstand>,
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
            // Ein Schaltausgang haelt einen Zustand, er fuehrt keine Bewegung
            // aus. Ihn nach einer Stoerung wieder auf den befohlenen Wert zu
            // bringen, stellt her, was der Nutzer zuletzt wollte — mehr
            // passiert nicht. Siehe [`Wiederaufnahme`].
            Befehl::Schalten { datenpunkt, wert } => {
                let stand = Sollstand {
                    wert,
                    wiederaufnahme: Wiederaufnahme::Erlaubt,
                };
                match self.soll.get_mut(&datenpunkt) {
                    Some(vorhanden) => *vorhanden = stand,
                    None => {
                        self.soll.insert(datenpunkt, stand);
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
        self.soll
            .get(id)
            .map(|stand| stand.wert)
            .unwrap_or(Wert::Digital(false))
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

    /// Der Bus antwortet nicht mehr. Raeumt auf, was jetzt nicht mehr gilt.
    ///
    /// Zwei Dinge geschehen, und beide sind Sicherheitsregel 4 auf einen Bus
    /// angewandt, der schweigt:
    ///
    /// **Fahrbefehle verlieren ihren Sollwert.** Sofort bei der Stoerung, nicht
    /// erst bei der Rueckkehr — was schon verworfen ist, kann auch nicht mehr
    /// versehentlich wieder angewandt werden, egal ueber welchen Weg der Bus
    /// zurueckkommt. Ohne Sollwert gilt aus: beide Richtungen stromlos, der
    /// Antrieb steht. Schaltausgaenge behalten ihren Sollwert und nehmen ihn
    /// wieder an, sobald der Bus antwortet.
    ///
    /// **Alle Istwerte werden unbekannt.** Was die Klemmen zuletzt gemeldet
    /// haben, ist eine Aussage ueber die Vergangenheit. Stehen zu lassen hiesse,
    /// eingefrorene Werte zu zeigen, die aussehen wie echte — der gefaehrlichere
    /// Fehler, weil ihn niemand bemerkt. `None` heisst "unbekannt" und ist
    /// **nicht** "aus"; die Oberflaeche zeigt dafuer die Schraffur.
    pub fn bus_gestoert(&mut self, abbild: &mut Zustandsabbild) {
        self.soll
            .retain(|_, stand| stand.wiederaufnahme == Wiederaufnahme::Erlaubt);
        abbild.behalten(&mut self.recht, |_| false);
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

    /// Was ein Befehl fuer die Wiederaufnahme bedeutet, wird beim Anwenden
    /// entschieden — nicht spaeter geraten.
    #[test]
    fn ein_schaltbefehl_darf_wieder_aufgenommen_werden() {
        let (_abbild, recht) = kern_starten();
        let mut sicherheit = Sicherheitsschicht::neu(recht);
        let id = DatenpunktId::neu("licht.kueche");

        sicherheit
            .anwenden(Befehl::Schalten {
                datenpunkt: id.clone(),
                wert: Wert::Digital(true),
            })
            .expect("Phase 1 lehnt nichts ab");

        assert_eq!(
            sicherheit.soll.get(&id).map(|stand| stand.wiederaufnahme),
            Some(Wiederaufnahme::Erlaubt)
        );
    }

    /// Der Kern von Punkt 5 des Auftrags: nach einer Busstoerung nimmt ein
    /// Schaltausgang seinen Sollwert wieder an — eine Fahrbewegung **nie**.
    ///
    /// Fahrbefehle gibt es in Phase 1 noch nicht; die Unterscheidung steht
    /// trotzdem schon, und hier wird sie gepruegt. Der Sollstand wird dafuer
    /// von Hand gesetzt, weil kein Befehl ihn heute erzeugen kann. Sobald es
    /// `Befehl::Fahren` gibt, erzwingt der `match` in `anwenden` die
    /// Entscheidung — vergessen kann man sie nicht.
    #[test]
    fn eine_fahrbewegung_wird_nach_einer_stoerung_nicht_wieder_aufgenommen() {
        let (mut abbild, recht) = kern_starten();
        let mut sicherheit = Sicherheitsschicht::neu(recht);
        let licht = DatenpunktId::neu("licht.kueche");
        let rollladen = DatenpunktId::neu("rollladen.sued.ab");

        sicherheit
            .anwenden(Befehl::Schalten {
                datenpunkt: licht.clone(),
                wert: Wert::Digital(true),
            })
            .expect("Phase 1 lehnt nichts ab");
        sicherheit.soll.insert(
            rollladen.clone(),
            Sollstand {
                wert: Wert::Digital(true),
                wiederaufnahme: Wiederaufnahme::Verboten,
            },
        );
        sicherheit.rueckmeldung(&mut abbild, &licht, Wert::Digital(true));

        sicherheit.bus_gestoert(&mut abbild);

        assert_eq!(
            sicherheit.sollwert(&licht),
            Wert::Digital(true),
            "das Licht soll wieder angehen, wenn der Bus zurueckkommt"
        );
        assert_eq!(
            sicherheit.sollwert(&rollladen),
            Wert::Digital(false),
            "der Rollladen faehrt nach der Stoerung von selbst weiter"
        );
        // Und die Istwerte sind fort: was der Bus zuletzt meldete, gilt nicht
        // mehr.
        assert_eq!(abbild.lesen(&licht), None);
    }
}
