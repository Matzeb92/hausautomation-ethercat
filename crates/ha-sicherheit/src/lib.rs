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
use ha_kern::datenpunkt::{DatenpunktId, Kanaladresse, Leserichtung, Wert};
use ha_kern::quelle::Kanalfund;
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
                self.soll_setzen(datenpunkt, wert, Wiederaufnahme::Erlaubt);
                Ok(())
            }
            // Dasselbe wie ein Schaltbefehl, nur dass der Zielwert erst hier
            // entsteht — aus dem Sollzustand, wie er in diesem Augenblick ist.
            //
            // **Deshalb steht das Umschalten hier und nicht bei seiner
            // Quelle.** Wer das Gegenteil beim Erzeugen des Befehls
            // ausrechnete, rechnete gegen einen Stand, der bis zum Anwenden
            // schon ein anderer sein kann: zwei Bedienstellen, die kurz
            // hintereinander umschalten, hoben sich dann gegenseitig auf,
            // statt sich zu folgen. In der Reihenfolge der Befehlsqueue
            // aufgeloest, folgt jeder Druck dem vorigen.
            //
            // Fuer die Wiederaufnahme gilt nichts anderes als beim Schalten:
            // herausgekommen ist ein gehaltener Zustand, keine Bewegung.
            Befehl::Umschalten { datenpunkt } => {
                let umgekehrt = match self.sollwert(&datenpunkt) {
                    Wert::Digital(an) => Wert::Digital(!an),
                };
                self.soll_setzen(datenpunkt, umgekehrt, Wiederaufnahme::Erlaubt);
                Ok(())
            }
        }
    }

    /// Traegt einen geprueften Sollwert ein. Allokiert nur beim ersten Mal je
    /// Datenpunkt — der Aufruf steht im Takt.
    fn soll_setzen(
        &mut self,
        datenpunkt: DatenpunktId,
        wert: Wert,
        wiederaufnahme: Wiederaufnahme,
    ) {
        let stand = Sollstand {
            wert,
            wiederaufnahme,
        };
        match self.soll.get_mut(&datenpunkt) {
            Some(vorhanden) => *vorhanden = stand,
            None => {
                self.soll.insert(datenpunkt, stand);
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

    /// Der Bus wurde neu gescannt. Verwirft jeden Sollwert, dessen Kanal nicht
    /// mehr da ist oder in die andere Richtung zeigt.
    ///
    /// # Warum das sein muss
    ///
    /// Ein Sollwert kann den Bus ueberdauern — das ist gewollt: das Licht, das
    /// vor der Stoerung an war, geht danach wieder an. Er kann sogar entstehen,
    /// **bevor** der Bus je geantwortet hat, seit die Zuordnung beim Start aus
    /// dem zuletzt gespeicherten Scan kommt. Wer nach einem Stromausfall vor
    /// dem Panel steht und das Licht einschaltet, erzeugt genau das: einen
    /// Sollwert, der auf den Bus wartet.
    ///
    /// Wartet er, waehrend jemand am Schaltschrank arbeitet, dann trifft er bei
    /// der Rueckkehr womoeglich einen anderen physischen Ausgang als den
    /// gemeinten — die Klemme getauscht, umgesteckt, eine Position
    /// verschoben. Ein Befehl, den niemand mehr so gemeint hat, landet auf
    /// einem Geraet, das niemand beobachtet.
    ///
    /// Deshalb dieselbe Entscheidung wie bei den Fahrbefehlen in
    /// [`Sicherheitsschicht::bus_gestoert`]: im Zweifel verwerfen. Ohne
    /// Sollwert gilt **aus**, und wer das Licht wieder haben will, drueckt
    /// erneut — an einem Panel, das dann zeigt, was wirklich am Bus haengt.
    ///
    /// # Warum synchron im Zyklus und nicht in der Bedien-Welt
    ///
    /// Die Bedien-Welt gleicht dasselbe ab und baut daraus die neue Zuordnung,
    /// aber sie tut es **spaeter**: ihr Wachposten schaut alle 250 ms nach
    /// einem Scanergebnis. Bei 5 ms Takt liegen dazwischen rund fuenfzig Takte,
    /// in denen der Zyklus die alten Sollwerte auf den neuen Strang schreibt.
    /// Diese Luecke schliesst nur eine Pruefung, die zwischen dem Scan und dem
    /// naechsten Takt liegt — hier.
    ///
    /// Die Istwerte fallen mit derselben Pruefung weg, und zwar auch bei
    /// Eingaengen: was ein Kanal gemeldet hat, den es nicht mehr gibt, ist eine
    /// Aussage ueber eine Anlage, die es nicht mehr gibt.
    ///
    /// # Was sie **nicht** faengt
    ///
    /// Eine Klemme, die an derselben Position durch eine andere desselben Typs
    /// oder mit gleicher Kanalrichtung ersetzt wurde, behaelt ihre Adressen und
    /// damit ihre Sollwerte. Dafuer braeuchte es den Vergleich der
    /// Klemmentypen, den die Bedien-Welt gegen die Datenbank fuehrt und als
    /// Befund meldet — der Zyklus kennt keine Klemmentypen.
    pub fn bus_neu_gescannt(
        &mut self,
        abbild: &mut Zustandsabbild,
        zuordnung: &Zuordnung,
        funde: &[Kanalfund],
    ) {
        // Einmal aufgebaut statt je Sollwert durch die Funde gesucht: das laeuft
        // zwischen zwei Takten, aber ein Haus hat leicht hundert Kanaele.
        let am_bus: BTreeMap<&Kanaladresse, Leserichtung> = funde
            .iter()
            .map(|fund| (&fund.adresse, fund.richtung))
            .collect();

        let traegt_noch = |id: &DatenpunktId| {
            zuordnung
                .eintrag(id)
                .is_some_and(|eintrag| am_bus.get(&eintrag.adresse) == Some(&eintrag.richtung))
        };

        self.soll.retain(|id, _| traegt_noch(id));
        abbild.behalten(&mut self.recht, traegt_noch);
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

    /// Der Wandschalter: umschalten kehrt den Sollwert um. Ohne vorherigen
    /// Befehl gilt aus, der erste Druck macht also an.
    #[test]
    fn umschalten_kehrt_den_sollwert_um() {
        let (_abbild, recht) = kern_starten();
        let mut sicherheit = Sicherheitsschicht::neu(recht);
        let id = DatenpunktId::neu("licht.flur");

        assert_eq!(sicherheit.sollwert(&id), Wert::Digital(false));

        for erwartet in [true, false, true] {
            assert_eq!(
                sicherheit.anwenden(Befehl::Umschalten {
                    datenpunkt: id.clone(),
                }),
                Ok(())
            );
            assert_eq!(sicherheit.sollwert(&id), Wert::Digital(erwartet));
        }
    }

    /// Der Grund, warum das Umschalten eine eigene Befehlsvariante ist: es wird
    /// **beim Anwenden** aufgeloest, in der Reihenfolge der Queue. Panel und
    /// Wandschalter folgen einander damit, statt sich aufzuheben.
    #[test]
    fn umschalten_folgt_dem_befehl_davor() {
        let (_abbild, recht) = kern_starten();
        let mut sicherheit = Sicherheitsschicht::neu(recht);
        let id = DatenpunktId::neu("licht.flur");

        // Das Panel schaltet ein.
        sicherheit
            .anwenden(Befehl::Schalten {
                datenpunkt: id.clone(),
                wert: Wert::Digital(true),
            })
            .expect("Phase 1 lehnt nichts ab");

        // Der Wandschalter kommt danach und sieht den frischen Stand.
        sicherheit
            .anwenden(Befehl::Umschalten {
                datenpunkt: id.clone(),
            })
            .expect("Phase 1 lehnt nichts ab");

        assert_eq!(
            sicherheit.sollwert(&id),
            Wert::Digital(false),
            "das Umschalten hat gegen einen veralteten Stand gerechnet"
        );
    }

    /// Auch ein umgeschalteter Ausgang haelt nur einen Zustand — er darf eine
    /// Stoerung ueberdauern wie jeder Schaltausgang.
    #[test]
    fn ein_umschaltbefehl_darf_wieder_aufgenommen_werden() {
        let (_abbild, recht) = kern_starten();
        let mut sicherheit = Sicherheitsschicht::neu(recht);
        let id = DatenpunktId::neu("licht.flur");

        sicherheit
            .anwenden(Befehl::Umschalten {
                datenpunkt: id.clone(),
            })
            .expect("Phase 1 lehnt nichts ab");

        assert_eq!(
            sicherheit.soll.get(&id).map(|stand| stand.wiederaufnahme),
            Some(Wiederaufnahme::Erlaubt)
        );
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

    /// Was nach einem Scan mit den wartenden Sollwerten geschieht.
    ///
    /// Der Fall aus dem Betrieb: der Rechner kommt nach einem Stromausfall
    /// hoch, bevor die Klemmen da sind. Die Zuordnung stammt aus dem zuletzt
    /// gespeicherten Scan, der Bediener schaltet das Licht ein — und der
    /// Sollwert wartet auf einen Bus, den noch niemand gesehen hat.
    mod nach_einem_scan {
        use super::*;

        use ha_kern::datenpunkt::{Kanaladresse, Leserichtung, QuellenId};
        use ha_kern::quelle::{Kanalfund, Klemmenangabe};
        use ha_kern::zuordnung::Eintrag;

        const LICHT: &str = "licht.kueche";
        const KANAL: &str = "ethercat.p2.k1";

        fn zuordnung_mit(richtung: Leserichtung) -> Zuordnung {
            let mut zuordnung = Zuordnung::leer();
            zuordnung.aufnehmen(
                DatenpunktId::neu(LICHT),
                Eintrag {
                    quelle: QuellenId::neu("ethercat"),
                    adresse: Kanaladresse::neu(KANAL),
                    richtung,
                },
            );
            zuordnung
        }

        fn fund(adresse: &str, richtung: Leserichtung) -> Kanalfund {
            Kanalfund {
                adresse: Kanaladresse::neu(adresse),
                richtung,
                klemme: Klemmenangabe {
                    position: 2,
                    hersteller: String::from("Beckhoff"),
                    typ: String::from("EL2008"),
                    revision: 0,
                },
                kanal: 1,
            }
        }

        /// Baut eine Anlage mit einem wartenden Sollwert und einem bereits
        /// gemeldeten Istwert.
        fn wartendes_licht() -> (Sicherheitsschicht, Zustandsabbild, DatenpunktId) {
            let (mut abbild, recht) = kern_starten();
            let mut sicherheit = Sicherheitsschicht::neu(recht);
            let licht = DatenpunktId::neu(LICHT);

            sicherheit
                .anwenden(Befehl::Schalten {
                    datenpunkt: licht.clone(),
                    wert: Wert::Digital(true),
                })
                .expect("Phase 1 lehnt nichts ab");
            sicherheit.rueckmeldung(&mut abbild, &licht, Wert::Digital(true));

            (sicherheit, abbild, licht)
        }

        /// Der gute Fall: es steht noch dieselbe Klemme da. Der Sollwert gilt.
        #[test]
        fn ein_bestaetigter_kanal_behaelt_seinen_sollwert() {
            let (mut sicherheit, mut abbild, licht) = wartendes_licht();

            sicherheit.bus_neu_gescannt(
                &mut abbild,
                &zuordnung_mit(Leserichtung::Ausgang),
                &[fund(KANAL, Leserichtung::Ausgang)],
            );

            assert_eq!(
                sicherheit.sollwert(&licht),
                Wert::Digital(true),
                "das Licht muss angehen, sobald der Bus antwortet"
            );
        }

        /// Der Kanal ist nicht mehr am Bus — umgesteckt, ausgebaut, die Klemme
        /// an eine andere Position gewandert. Der Sollwert traefe irgendetwas.
        #[test]
        fn ein_verschwundener_kanal_verliert_seinen_sollwert() {
            let (mut sicherheit, mut abbild, licht) = wartendes_licht();

            sicherheit.bus_neu_gescannt(
                &mut abbild,
                &zuordnung_mit(Leserichtung::Ausgang),
                &[fund("ethercat.p3.k1", Leserichtung::Ausgang)],
            );

            assert_eq!(
                sicherheit.sollwert(&licht),
                Wert::Digital(false),
                "der Sollwert wartet weiter — auf einen Ausgang, den es nicht mehr gibt"
            );
            assert_eq!(abbild.lesen(&licht), None);
        }

        /// An derselben Adresse sitzt jetzt ein **Eingang**. Dort hinein zu
        /// schalten ergibt keinen Sinn, und der alte Ausgang ist fort.
        #[test]
        fn eine_andere_richtung_verliert_den_sollwert() {
            let (mut sicherheit, mut abbild, licht) = wartendes_licht();

            sicherheit.bus_neu_gescannt(
                &mut abbild,
                &zuordnung_mit(Leserichtung::Ausgang),
                &[fund(KANAL, Leserichtung::Eingang)],
            );

            assert_eq!(sicherheit.sollwert(&licht), Wert::Digital(false));
            assert_eq!(abbild.lesen(&licht), None);
        }

        /// Ein leerer Scan ist kein Grund, Sollwerte zu behalten: dann haengt
        /// gar nichts mehr am Strang, was der Datenpunkt meinen koennte.
        #[test]
        fn ein_leerer_scan_verwirft_alles() {
            let (mut sicherheit, mut abbild, licht) = wartendes_licht();

            sicherheit.bus_neu_gescannt(&mut abbild, &zuordnung_mit(Leserichtung::Ausgang), &[]);

            assert_eq!(sicherheit.sollwert(&licht), Wert::Digital(false));
        }
    }
}
