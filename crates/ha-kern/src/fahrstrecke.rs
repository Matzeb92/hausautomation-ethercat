//! Wo ein Antrieb steht — geschaetzt aus der Zeit, in der er wirklich Strom
//! bekommen hat.
//!
//! # Eine Schaetzung, keine Messung
//!
//! Es gibt keinen Geber am Rollladen. Was hier entsteht, ist die Summe der
//! bestromten Millisekunden, geteilt durch die gemessene Fahrzeit — nicht
//! mehr. Sie driftet: der Behang laeuft bergauf langsamer als bergab, der
//! Motor braucht eine Anlaufzeit, und die gemessene Fahrzeit ist selbst nur
//! ungefaehr. **Jede Stelle, die diese Zahl herausreicht, muss das dazusagen.**
//!
//! Gegen die Drift steht die **Selbstreferenzierung**: eine Fahrt in eine
//! Endlage laeuft mit Zuschlag, der Rohrmotor stoppt sich an seiner eigenen
//! Endabschaltung, und danach ist die Position nicht geschaetzt, sondern
//! bekannt. Da Rollladen im Alltag ohnehin regelmaessig ganz hochfahren,
//! richtet sich das System praktisch taeglich selbst.
//!
//! Solange das noch nicht geschehen ist, gibt es **keine** Position — nicht
//! null, nicht „ungefaehr". `None` heisst unbekannt, und das ist eine Aussage
//! ueber unser Wissen, keine ueber den Rollladen.
//!
//! # Warum gezaehlt wird, was bestromt war, und nicht was befohlen war
//!
//! Zwischen Befehl und Bewegung liegen zwei Sicherheitsregeln. Waehrend der
//! **Umschaltpause** ist befohlen, aber nichts bewegt sich. Die
//! **Laufzeitbegrenzung** beendet eine Fahrt, ohne dass die Bedien-Welt davon
//! erfaehrt — der Sollzustand traegt die Richtung dann noch. Wer den Befehl
//! zaehlt statt den Strom, zaehlt beides falsch, und zwar in dieselbe
//! Richtung: er glaubt, der Rollladen sei weiter unten als er ist.
//!
//! # Warum das im Takt laeuft und nicht in der Bedien-Welt
//!
//! Aus denselben zwei Gruenden wie die Verknuepfungen
//! (`docs/architektur.md`): der Abholtakt der Bedien-Welt liegt bei 20 ms, der
//! Zyklus bei 5 ms. Sie saehe nur jeden vierten Takt, und eine getastete Fahrt
//! von 300 ms haette dort einen Zaehlfehler von bis zu sieben Prozent. Was
//! kuerzer ist als ein Abholtakt, saehe sie gar nicht.
//!
//! Dieses Modul kennt trotzdem **keine Sicherheitsregel**. Es fragt in jedem
//! Takt, welche Richtung gerade Strom fuehrt, und rechnet. Wer diese Auskunft
//! gibt, ist ihm gleich; im Betrieb ist es die Sicherheitsschicht, die dabei
//! nur wiederholt, was sie ohnehin gerade ins Prozessabbild schreibt.

use std::time::{Duration, Instant};

use crate::befehl::Fahrtrichtung;
use crate::fahrpaar::Fahrpaare;

/// Position eines Antriebs in Promille.
///
/// 0 = ganz oben, offen. 1000 = ganz unten, geschlossen. Die Konvention aus
/// `docs/gestaltung.md`, ueberall dieselbe.
///
/// Promille und nicht Prozent: gerechnet wird in Millisekunden, und bei
/// zwanzig Sekunden Fahrzeit waere ein Prozentschritt 200 ms grob. Nach aussen
/// wird daraus wieder Prozent.
pub type Promille = u16;

/// Ganz oben, offen.
pub const OBEN: Promille = 0;
/// Ganz unten, geschlossen.
pub const UNTEN: Promille = 1000;

/// Worauf eine Fahrt zulaeuft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fahrziel {
    /// Die Zwischenposition, bei der angehalten wird.
    position: Promille,
    /// Die Richtung, in der dieses Ziel angefahren wird.
    ///
    /// # Warum das Ziel seine eigene Richtung mitbringt
    ///
    /// „Erreicht" heisst „nicht mehr davor", und wovor haengt an der
    /// Fahrtrichtung: bei einer Abwaertsfahrt ist 500 erreicht, sobald die
    /// Position **mindestens** 500 ist, bei einer Aufwaertsfahrt hoechstens.
    ///
    /// Die gerade **bestromte** Richtung taugt dafuer nicht. Wenn das Ziel
    /// gesetzt wird, laeuft womoeglich noch die vorige Fahrt aus, und die geht
    /// in die Gegenrichtung — dann waere das Ziel im selben Augenblick
    /// „erreicht", in dem es gesetzt wurde, und der Antrieb bekaeme sofort
    /// einen Halt. Genau das ist beim Bauen passiert.
    richtung: Fahrtrichtung,
    /// Ob die Fahrt dorthin schon **angelaufen** ist.
    ///
    /// Zwischen dem Setzen des Ziels und der ersten Bewegung dorthin liegen
    /// zwei Dinge, die beide aussehen wie „aufgegeben": die vorige Fahrt
    /// laeuft womoeglich noch in die Gegenrichtung aus, und danach kommt die
    /// Umschaltpause, in der gar nichts fliesst. Wer schon dort abbraeche,
    /// koennte aus einer laufenden Fahrt heraus nie ein Ziel setzen — und
    /// genau das tut ein Bediener, der den Schieber zieht, waehrend der
    /// Rollladen noch hochfaehrt.
    ///
    /// Erst nach dem Anlaufen gilt: Gegenrichtung heisst Handbedienung, und
    /// Handbedienung schlaegt die Zielfahrt.
    angelaufen: bool,
    /// Wie lange schon auf das Anlaufen gewartet wird.
    ///
    /// Ohne diese Grenze bliebe ein Ziel, das nie anlaeuft — etwa weil der
    /// Fahrbefehl abgewiesen wurde —, unbegrenzt stehen und hielte
    /// irgendwann eine ganz andere Fahrt an.
    wartet: Duration,
}

/// Wie lange ein Ziel auf das Anlaufen der Fahrt wartet.
///
/// Muss ueber der Umschaltpause der Sicherheitsschicht liegen (500 ms) und
/// zusaetzlich Luft fuer eine auslaufende Gegenfahrt lassen. Zwei Sekunden
/// sind reichlich; laenger zu warten hiesse, ein Ziel am Leben zu halten, das
/// offenbar nicht ausgefuehrt wird.
const ANLAUFGEDULD: Duration = Duration::from_secs(2);

/// Warum eine Zielposition nicht angefahren werden kann.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fahrzielfehler {
    /// Der Datenpunkt gehoert zu keinem Antrieb.
    KeinAntrieb,
    /// Fuer diesen Antrieb ist keine Fahrzeit gemessen — es gibt gar keine
    /// Position, auf die man zufahren koennte.
    OhneFahrzeit,
    /// Die Position ist unbekannt. Ohne sie gibt es keine Richtung zum Ziel.
    ///
    /// Erreichbar sind dann nur die Endlagen, und die faehrt man mit einem
    /// gewoehnlichen Fahrbefehl an — der referenziert zugleich.
    PositionUnbekannt,
}

impl std::fmt::Display for Fahrzielfehler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::KeinAntrieb => write!(f, "der Datenpunkt gehört zu keinem Antrieb"),
            Self::OhneFahrzeit => write!(
                f,
                "für diesen Antrieb ist keine Fahrzeit eingetragen — ohne sie gibt es keine \
                 Position. Die Fahrzeit lässt sich in der Konfiguration nachtragen."
            ),
            Self::PositionUnbekannt => write!(
                f,
                "die Position dieses Antriebs ist unbekannt — erreichbar sind nur die Endlagen. \
                 Einmal ganz auf oder ganz zu fahren stellt sie wieder her."
            ),
        }
    }
}

impl std::error::Error for Fahrzielfehler {}

/// Der Stand eines einzelnen Antriebs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Strecke {
    /// Die gemessene Fahrzeit. Ohne sie gibt es keine Schaetzung.
    fahrzeit: Option<Duration>,
    /// Wo er steht, als **Fahrzeit ab der oberen Endlage**. `None` heisst
    /// unbekannt — **nicht** null.
    ///
    /// # Warum hier eine Dauer steht und keine Promille
    ///
    /// Ein Takt sind 5 ms. Bei zwanzig Sekunden Fahrzeit ist das ein Viertel
    /// Promille — gerundet also **null**. Wer je Takt in Promille rechnet,
    /// bewegt die Position nie: der Rollladen faehrt zwanzig Sekunden und die
    /// Schaetzung steht still. In der Waehrung der Messung, also in Zeit,
    /// summiert sich jeder Takt exakt auf, und Promille entsteht erst beim
    /// Herausreichen.
    abstand_von_oben: Option<Duration>,
    ziel: Option<Fahrziel>,
    /// Wie lange ununterbrochen in der aktuellen Richtung bestromt wurde.
    ///
    /// Traegt die Selbstreferenzierung: erreicht sie die Endlagenfahrt, steht
    /// der Antrieb sicher in der Endlage, gleich wo er vorher stand oder ob
    /// wir es wussten.
    ununterbrochen: Duration,
    /// Die Richtung, auf die sich [`Strecke::ununterbrochen`] bezieht.
    richtung: Option<Fahrtrichtung>,
}

impl Strecke {
    fn neu(fahrzeit: Option<Duration>) -> Self {
        Self {
            fahrzeit,
            abstand_von_oben: None,
            ziel: None,
            ununterbrochen: Duration::ZERO,
            richtung: None,
        }
    }

    /// Uebernimmt, was von einem gleich gebliebenen Antrieb weitergilt.
    ///
    /// Nur bei **unveraenderter** Fahrzeit: eine neue Fahrzeit heisst, dass
    /// der Nutzer nachgemessen hat, und dann ist jede daraus gerechnete
    /// Position eine Zahl aus der alten Rechnung.
    fn erben_von(&mut self, alt: &Strecke) {
        if self.fahrzeit == alt.fahrzeit {
            self.abstand_von_oben = alt.abstand_von_oben;
        }
    }
}

/// Die Positionsschaetzung aller Antriebe einer Anlage.
///
/// Die Reihenfolge ist die von [`Fahrpaare::alle`] — dieselbe Nummer wie in
/// der Sicherheitsschicht, damit im Takt kein Schluessel verglichen werden
/// muss.
#[derive(Debug, Default)]
pub struct Fahrstrecken {
    strecken: Vec<Strecke>,
    /// Wann zuletzt fortgeschrieben wurde. `None` vor dem ersten Takt.
    zuletzt: Option<Instant>,
}

impl Fahrstrecken {
    pub fn leer() -> Self {
        Self::default()
    }

    /// Baut den Stand aus den Fahrpaaren der Konfiguration.
    ///
    /// **Ohne Positionen.** Die Fahrpaare reisen im Konfigurationsstand mit,
    /// die Positionen nicht: sie sind kein Konfigurationswert, sondern eine
    /// Beobachtung, und eine Beobachtung aus einem Prozess, den es nicht mehr
    /// gibt, ist keine. Das ist Sicherheitsregel 4, und sie kostet hier keine
    /// Zeile — sie ergibt sich daraus, dass gar nichts geladen wird.
    pub fn neu(paare: &Fahrpaare) -> Self {
        Self {
            strecken: paare.alle().map(|paar| Strecke::neu(paar.fahrzeit)).collect(),
            zuletzt: None,
        }
    }

    /// Uebernimmt neue Fahrpaare und rettet dabei, was weitergilt.
    ///
    /// Eine Umkonfiguration ist kein Neustart: wer einen Raum umbenennt, soll
    /// nicht die Positionen aller Rollladen verlieren. Uebernommen wird eine
    /// Position aber nur, wenn Nummer **und** Fahrzeit dieselben geblieben
    /// sind — sonst zeigte sie auf einen anderen Antrieb oder waere aus einer
    /// ueberholten Rechnung.
    ///
    /// Das laufende **Ziel** wird dabei immer verworfen: jede Umkonfiguration
    /// haelt jeden Antrieb an (siehe `Sicherheitsschicht::fahrpaare_gewechselt`),
    /// und ein Ziel ohne Fahrt waere ein Versprechen, das niemand mehr
    /// einloest.
    pub fn gewechselt(&mut self, paare: &Fahrpaare) {
        let alt = std::mem::take(&mut self.strecken);
        self.strecken = paare
            .alle()
            .enumerate()
            .map(|(nummer, paar)| {
                let mut neu = Strecke::neu(paar.fahrzeit);
                if let Some(vorher) = alt.get(nummer) {
                    neu.erben_von(vorher);
                }
                neu
            })
            .collect();
    }

    /// Die geschaetzte Position eines Antriebs. `None` heisst unbekannt.
    ///
    /// **Eine Schaetzung aus Fahrzeit, keine Messung** — siehe den Kopf dieses
    /// Moduls. Wer sie herausreicht, sagt das dazu.
    pub fn position(&self, nummer: usize) -> Option<Promille> {
        self.strecken.get(nummer)?.promille()
    }

    /// Das laufende Fahrziel, solange eine Fahrt darauf zulaeuft.
    pub fn ziel(&self, nummer: usize) -> Option<Promille> {
        Some(self.strecken.get(nummer)?.ziel?.position)
    }

    pub fn anzahl(&self) -> usize {
        self.strecken.len()
    }

    /// Nimmt eine Zielposition an und sagt, in welche Richtung es geht.
    ///
    /// Weist ab, wenn es keine Position gibt, von der aus sich eine Richtung
    /// ableiten liesse. Das ist keine Sicherheitsregel, sondern schlichte
    /// Unmoeglichkeit — und der Nutzer soll den Grund erfahren, statt auf eine
    /// Fahrt zu warten, die nie beginnt.
    pub fn ziel_setzen(
        &mut self,
        nummer: usize,
        ziel: Promille,
    ) -> Result<Fahrtrichtung, Fahrzielfehler> {
        let strecke = self
            .strecken
            .get_mut(nummer)
            .ok_or(Fahrzielfehler::KeinAntrieb)?;
        if strecke.fahrzeit.is_none() {
            return Err(Fahrzielfehler::OhneFahrzeit);
        }
        let position = strecke.promille().ok_or(Fahrzielfehler::PositionUnbekannt)?;

        let ziel = ziel.min(UNTEN);
        let richtung = match ziel.cmp(&position) {
            std::cmp::Ordering::Greater => Fahrtrichtung::Ab,
            std::cmp::Ordering::Less => Fahrtrichtung::Auf,
            // Schon da. Ein Ziel zu setzen waere eine Fahrt, die im selben
            // Takt endet — sie wuerde den Antrieb nur kurz zucken lassen.
            std::cmp::Ordering::Equal => return Err(Fahrzielfehler::PositionUnbekannt),
        };

        strecke.ziel = Some(Fahrziel {
            position: ziel,
            richtung,
            angelaufen: false,
            wartet: Duration::ZERO,
        });
        Ok(richtung)
    }

    /// Verwirft jede Position. Nach einer Busstoerung.
    ///
    /// # Warum die Position eine Stoerung nicht ueberlebt
    ///
    /// Waehrend der Toleranz von fuenf Takten zaehlt dieses Modul bestromte
    /// Zeit, von der niemand weiss, ob die Klemmen sie ausgefuehrt haben — der
    /// Watchdog kann laengst abgeschaltet haben. Das sind rund 25 ms, also ein
    /// Zehntel Prozent.
    ///
    /// Ehrlicher ist trotzdem „unbekannt". Eine Position, die *fast* stimmt,
    /// sieht genauso aus wie eine, die stimmt, und niemand kann ihr ansehen,
    /// dass sie geraten ist. Die naechste Fahrt in eine Endlage stellt sie
    /// wieder her, und das ist im Alltag taeglich der Fall.
    pub fn bus_gestoert(&mut self) {
        for strecke in &mut self.strecken {
            strecke.abstand_von_oben = None;
            strecke.ziel = None;
            strecke.ununterbrochen = Duration::ZERO;
            strecke.richtung = None;
        }
    }

    /// Schreibt alle Positionen um die seit dem letzten Aufruf verstrichene
    /// Zeit fort und meldet, welche Antriebe ihr Ziel erreicht haben.
    ///
    /// `bestromt` beantwortet je Paarnummer, welche Richtung in **diesem**
    /// Augenblick wirklich Strom fuehrt. Im Betrieb kommt die Auskunft aus der
    /// Sicherheitsschicht; dieses Modul weiss nicht, wer antwortet, und kennt
    /// deshalb keine einzige Sicherheitsregel.
    ///
    /// `angekommen` wird fuer jeden Antrieb aufgerufen, der sein Ziel gerade
    /// erreicht hat. Was daraus wird — ein Haltbefehl in der Queue —,
    /// entscheidet der Zyklus: dieses Crate erzeugt keine Befehle, es rechnet.
    pub fn fortschreiben(
        &mut self,
        jetzt: Instant,
        bestromt: impl Fn(usize) -> Option<Fahrtrichtung>,
        mut angekommen: impl FnMut(usize),
    ) {
        // Der erste Takt hat keine Vorgeschichte: es gibt keine Spanne, die
        // sich fortschreiben liesse. Nur merken und beim naechsten Mal
        // rechnen.
        let Some(vorher) = self.zuletzt.replace(jetzt) else {
            return;
        };
        let spanne = jetzt.saturating_duration_since(vorher);
        if spanne.is_zero() {
            return;
        }

        for (nummer, strecke) in self.strecken.iter_mut().enumerate() {
            if strecke.schritt(bestromt(nummer), spanne) {
                angekommen(nummer);
            }
        }
    }
}

impl Strecke {
    /// Die Position in Promille, aus der gefahrenen Zeit gerechnet.
    fn promille(&self) -> Option<Promille> {
        let abstand = self.abstand_von_oben?;
        let fahrzeit = self.fahrzeit?;
        if fahrzeit.is_zero() {
            return None;
        }
        let anteil = abstand.as_secs_f64() / fahrzeit.as_secs_f64();
        Some((anteil * f64::from(UNTEN)).round().clamp(0.0, f64::from(UNTEN)) as Promille)
    }

    /// Ein Takt. Gibt zurueck, ob das Ziel in diesem Takt erreicht wurde.
    fn schritt(&mut self, bestromt: Option<Fahrtrichtung>, spanne: Duration) -> bool {
        let Some(richtung) = bestromt else {
            // Steht. Die Strecke seit dem letzten Anfahren zaehlt nicht
            // weiter — sonst summierte sich eine Referenzfahrt aus mehreren
            // kurzen Fahrten zusammen, zwischen denen der Behang stand.
            self.ununterbrochen = Duration::ZERO;
            self.richtung = None;
            // Ein Ziel ohne Fahrt gibt es nicht: wer anhaelt, hat es
            // aufgegeben. **Ausser** die Fahrt ist noch gar nicht angelaufen —
            // dann ist der Stillstand die Umschaltpause, und die gehoert zur
            // Fahrt dazu.
            self.ziel = match self.ziel {
                Some(ziel) if !ziel.angelaufen => self.geduld_verbrauchen(ziel, spanne),
                _ => None,
            };
            return false;
        };

        if self.richtung != Some(richtung) {
            self.ununterbrochen = Duration::ZERO;
            self.richtung = Some(richtung);
        }
        self.ununterbrochen += spanne;

        let Some(fahrzeit) = self.fahrzeit else {
            // Ohne Mass keine Schaetzung. Der Antrieb faehrt trotzdem — er
            // hat nur keine Position, und das bleibt so, bis jemand die
            // Fahrzeit nachtraegt.
            return false;
        };

        // **Selbstreferenzierung.** Wer lange genug in eine Richtung
        // bestromt wurde, steht in der Endlage — gleich wo er vorher stand
        // und gleich ob wir es wussten. Der Rohrmotor hat sich dort an seiner
        // eigenen Endabschaltung gestoppt.
        //
        // Das ist die einzige Stelle, an der aus „unbekannt" wieder ein Wert
        // wird.
        let zuschlag = fahrzeit + fahrzeit * crate::fahrpaar::Fahrpaar::ENDLAGENZUSCHLAG / 100;
        if self.ununterbrochen >= zuschlag {
            self.abstand_von_oben = Some(match richtung {
                Fahrtrichtung::Auf => Duration::ZERO,
                Fahrtrichtung::Ab => fahrzeit,
            });
            return self.ziel_pruefen(spanne);
        }

        // Ohne bekannte Position gibt es nichts fortzuschreiben. Gefahren
        // wird trotzdem — nur zaehlt allein die Referenzfahrt oben.
        let Some(abstand) = self.abstand_von_oben else {
            return false;
        };

        // In der Waehrung der Messung gerechnet: jeder Takt zaehlt exakt, und
        // die Endlagen begrenzen. Ueber den Anschlag hinaus wird nicht
        // gezaehlt — dort steht der Behang wirklich still, gleich wie lange
        // der Motor noch bestromt bleibt.
        self.abstand_von_oben = Some(match richtung {
            Fahrtrichtung::Auf => abstand.saturating_sub(spanne),
            Fahrtrichtung::Ab => (abstand + spanne).min(fahrzeit),
        });

        self.ziel_pruefen(spanne)
    }

    /// Laesst die Anlaufgeduld ablaufen. `None` heisst: aufgegeben.
    fn geduld_verbrauchen(&self, mut ziel: Fahrziel, spanne: Duration) -> Option<Fahrziel> {
        ziel.wartet += spanne;
        (ziel.wartet < ANLAUFGEDULD).then_some(ziel)
    }

    /// Ob das Ziel erreicht ist — und raeumt es dann weg.
    fn ziel_pruefen(&mut self, spanne: Duration) -> bool {
        let (Some(mut ziel), Some(position)) = (self.ziel, self.promille()) else {
            return false;
        };

        // Noch nicht angelaufen: laeuft gerade die Gegenfahrt aus, ist das
        // keine Handbedienung, sondern der Weg zum Ziel. Geduld verbrauchen
        // und abwarten.
        if !ziel.angelaufen {
            if self.richtung == Some(ziel.richtung) {
                ziel.angelaufen = true;
                self.ziel = Some(ziel);
            } else {
                self.ziel = self.geduld_verbrauchen(ziel, spanne);
                return false;
            }
        } else if self.richtung.is_some_and(|richtung| richtung != ziel.richtung) {
            // **Handbedienung schlaegt die Zielfahrt.** Faehrt der Antrieb
            // nach dem Anlaufen gegen die Richtung des Ziels, hat jemand
            // uebernommen — am Panel, am Wandschalter. Es spaeter doch noch
            // anzufahren waere eine Bewegung, die niemand mehr befohlen hat.
            // Prioritaetenordnung: Handbedienung steht ueber der
            // Voreinstellung.
            self.ziel = None;
            return false;
        }

        // Erreicht heisst „nicht mehr davor": in einem Takt kann die
        // Schaetzung ueber das Ziel hinausspringen, und dann waere ein
        // Vergleich auf Gleichheit nie wahr.
        let erreicht = match ziel.richtung {
            Fahrtrichtung::Ab => position >= ziel.position,
            Fahrtrichtung::Auf => position <= ziel.position,
        };
        if erreicht {
            self.ziel = None;
        }
        erreicht
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::datenpunkt::DatenpunktId;
    use crate::fahrpaar::Fahrpaar;

    const FAHRZEIT: Duration = Duration::from_secs(20);
    /// Ein Takt des Buszyklus.
    const TAKT: Duration = Duration::from_millis(5);

    fn paare(fahrzeit: Option<Duration>) -> Fahrpaare {
        Fahrpaare::neu(vec![Fahrpaar {
            auf: DatenpunktId::neu("r.auf"),
            ab: DatenpunktId::neu("r.ab"),
            laufzeit: Duration::from_secs(30),
            fahrzeit,
        }])
    }

    /// Faehrt eine Dauer lang in eine Richtung, Takt fuer Takt wie der Zyklus.
    ///
    /// Gibt zurueck, wie oft ein Ziel erreicht wurde — und die neue Gegenwart.
    fn fahren(
        strecken: &mut Fahrstrecken,
        jetzt: Instant,
        richtung: Option<Fahrtrichtung>,
        dauer: Duration,
    ) -> (Instant, u32) {
        let mut jetzt = jetzt;
        let mut angekommen = 0;
        let takte = dauer.as_millis() / TAKT.as_millis();
        for _ in 0..takte {
            jetzt += TAKT;
            strecken.fortschreiben(jetzt, |_| richtung, |_| angekommen += 1);
        }
        (jetzt, angekommen)
    }

    fn anlage(fahrzeit: Option<Duration>) -> (Fahrstrecken, Instant) {
        let mut strecken = Fahrstrecken::neu(&paare(fahrzeit));
        let start = Instant::now();
        // Der erste Takt setzt nur die Uhr.
        strecken.fortschreiben(start, |_| None, |_| ());
        (strecken, start)
    }

    /// **Sicherheitsregel 4.** Nach dem Start ist keine Position bekannt.
    ///
    /// Nicht null, nicht „ungefaehr oben" — unbekannt. Nach einem Stromausfall
    /// weiss niemand, ob jemand von Hand gekurbelt hat oder eine Fahrt
    /// mittendrin abgebrochen ist.
    #[test]
    fn nach_dem_start_ist_die_position_unbekannt() {
        let (strecken, _) = anlage(Some(FAHRZEIT));
        assert_eq!(strecken.position(0), None);
    }

    /// Eine halbe Fahrt aus dem Unbekannten heraus macht die Position **nicht**
    /// bekannt. Erst die Endlage tut das.
    #[test]
    fn eine_halbe_fahrt_referenziert_nicht() {
        let (mut strecken, start) = anlage(Some(FAHRZEIT));
        fahren(&mut strecken, start, Some(Fahrtrichtung::Ab), FAHRZEIT / 2);
        assert_eq!(
            strecken.position(0),
            None,
            "aus einer unbekannten Lage heraus ist auch die halbe Strecke unbekannt"
        );
    }

    /// **Die Selbstreferenzierung.** Eine Fahrt mit Zuschlag in die Endlage
    /// macht die Position sicher bekannt — von wo auch immer.
    #[test]
    fn eine_endlagenfahrt_referenziert() {
        let (mut strecken, start) = anlage(Some(FAHRZEIT));
        let zuschlag = FAHRZEIT + FAHRZEIT / 10;

        let (jetzt, _) = fahren(&mut strecken, start, Some(Fahrtrichtung::Ab), zuschlag);
        assert_eq!(strecken.position(0), Some(UNTEN));

        // Und wieder hinauf, ebenso sicher.
        let (_, _) = fahren(&mut strecken, jetzt, Some(Fahrtrichtung::Auf), zuschlag);
        assert_eq!(strecken.position(0), Some(OBEN));
    }

    /// Ab da wird gerechnet: eine halbe Fahrt ab einer bekannten Endlage
    /// landet in der Mitte.
    #[test]
    fn ab_der_endlage_wird_gerechnet() {
        let (mut strecken, start) = anlage(Some(FAHRZEIT));
        let (jetzt, _) = fahren(
            &mut strecken,
            start,
            Some(Fahrtrichtung::Auf),
            FAHRZEIT + FAHRZEIT / 10,
        );
        assert_eq!(strecken.position(0), Some(OBEN));

        fahren(&mut strecken, jetzt, Some(Fahrtrichtung::Ab), FAHRZEIT / 2);
        let position = strecken.position(0).expect("jetzt bekannt");
        assert!(
            (480..=520).contains(&position),
            "nach der halben Fahrzeit steht er bei {position} Promille"
        );
    }

    /// **Gezaehlt wird bestromte Zeit, nicht befohlene.**
    ///
    /// Waehrend der Umschaltpause ist befohlen, aber der Antrieb steht. Wer
    /// den Befehl zaehlt, verschiebt die Position um eine halbe Sekunde je
    /// Richtungswechsel — bei zwanzig Sekunden Fahrzeit zweieinhalb Prozent,
    /// jedes Mal in dieselbe Richtung.
    #[test]
    fn stillstand_zaehlt_nicht_mit() {
        let (mut strecken, start) = anlage(Some(FAHRZEIT));
        let (jetzt, _) = fahren(
            &mut strecken,
            start,
            Some(Fahrtrichtung::Auf),
            FAHRZEIT + FAHRZEIT / 10,
        );

        let (jetzt, _) = fahren(&mut strecken, jetzt, Some(Fahrtrichtung::Ab), FAHRZEIT / 4);
        let vor_der_pause = strecken.position(0).expect("bekannt");

        // Eine halbe Sekunde Umschaltpause: nichts fliesst, nichts bewegt sich.
        let (_, _) = fahren(&mut strecken, jetzt, None, Duration::from_millis(500));
        assert_eq!(
            strecken.position(0),
            Some(vor_der_pause),
            "die Umschaltpause ist in die Position eingerechnet worden"
        );
    }

    /// Ohne gemessene Fahrzeit gibt es keine Position — auch nach einer noch
    /// so langen Fahrt nicht. Der Antrieb faehrt, er weiss nur nicht wohin.
    #[test]
    fn ohne_fahrzeit_gibt_es_keine_position() {
        let (mut strecken, start) = anlage(None);
        fahren(
            &mut strecken,
            start,
            Some(Fahrtrichtung::Ab),
            Duration::from_secs(60),
        );

        assert_eq!(strecken.position(0), None);
        assert_eq!(
            strecken.ziel_setzen(0, 500),
            Err(Fahrzielfehler::OhneFahrzeit)
        );
    }

    /// Bei unbekannter Position gibt es keine Richtung zum Ziel. Der Befehl
    /// wird abgewiesen, mit einer Meldung, die genau das sagt.
    #[test]
    fn ohne_position_laesst_sich_kein_ziel_anfahren() {
        let (mut strecken, _) = anlage(Some(FAHRZEIT));
        assert_eq!(
            strecken.ziel_setzen(0, 500),
            Err(Fahrzielfehler::PositionUnbekannt)
        );
        let meldung = Fahrzielfehler::PositionUnbekannt.to_string();
        assert!(meldung.contains("Endlagen"), "Meldung war: {meldung}");
    }

    /// **Der Stopp am Ziel.** Eine Fahrt auf eine Zwischenposition meldet beim
    /// Erreichen, dass sie da ist — genau einmal.
    #[test]
    fn eine_zielfahrt_meldet_das_erreichen() {
        let (mut strecken, start) = anlage(Some(FAHRZEIT));
        let (jetzt, _) = fahren(
            &mut strecken,
            start,
            Some(Fahrtrichtung::Auf),
            FAHRZEIT + FAHRZEIT / 10,
        );

        assert_eq!(strecken.ziel_setzen(0, 500), Ok(Fahrtrichtung::Ab));
        assert_eq!(strecken.ziel(0), Some(500));

        // Kurz vor dem Ziel: noch nichts gemeldet.
        let (jetzt, angekommen) = fahren(
            &mut strecken,
            jetzt,
            Some(Fahrtrichtung::Ab),
            FAHRZEIT / 2 - Duration::from_millis(200),
        );
        assert_eq!(angekommen, 0);

        // Und dann.
        let (jetzt, angekommen) = fahren(
            &mut strecken,
            jetzt,
            Some(Fahrtrichtung::Ab),
            Duration::from_millis(400),
        );
        assert_eq!(angekommen, 1, "das Ziel wurde nicht gemeldet");
        assert_eq!(strecken.ziel(0), None, "das erreichte Ziel steht noch");

        // Nicht noch einmal — der Zyklus soll nicht in jedem Takt einen
        // Haltbefehl schicken.
        let (_, angekommen) = fahren(
            &mut strecken,
            jetzt,
            Some(Fahrtrichtung::Ab),
            Duration::from_secs(1),
        );
        assert_eq!(angekommen, 0);
    }

    /// Wer anhaelt, hat sein Ziel aufgegeben. Sonst faehrt ein Antrieb, den
    /// jemand gestoppt hat, beim naechsten Anlauf woandershin.
    #[test]
    fn ein_halt_verwirft_das_ziel() {
        let (mut strecken, start) = anlage(Some(FAHRZEIT));
        let (jetzt, _) = fahren(
            &mut strecken,
            start,
            Some(Fahrtrichtung::Auf),
            FAHRZEIT + FAHRZEIT / 10,
        );
        assert_eq!(strecken.ziel_setzen(0, 500), Ok(Fahrtrichtung::Ab));

        let (jetzt, _) = fahren(&mut strecken, jetzt, Some(Fahrtrichtung::Ab), FAHRZEIT / 8);
        let (_, _) = fahren(&mut strecken, jetzt, None, TAKT * 2);

        assert_eq!(strecken.ziel(0), None);
    }

    /// Eine Busstoerung macht die Position unbekannt. Waehrend der Toleranz
    /// wurde Zeit gezaehlt, von der niemand weiss, ob die Klemmen sie
    /// ausgefuehrt haben.
    #[test]
    fn eine_busstoerung_verwirft_die_position() {
        let (mut strecken, start) = anlage(Some(FAHRZEIT));
        fahren(
            &mut strecken,
            start,
            Some(Fahrtrichtung::Auf),
            FAHRZEIT + FAHRZEIT / 10,
        );
        assert_eq!(strecken.position(0), Some(OBEN));

        strecken.bus_gestoert();
        assert_eq!(strecken.position(0), None);
        assert_eq!(strecken.ziel(0), None);
    }

    /// Eine Umkonfiguration ist kein Neustart: wer einen Raum umbenennt, soll
    /// nicht die Positionen aller Rollladen verlieren.
    ///
    /// Eine **geaenderte Fahrzeit** dagegen macht jede daraus gerechnete
    /// Position zu einer Zahl aus der alten Rechnung.
    #[test]
    fn eine_umkonfiguration_rettet_die_position_nur_bei_gleicher_fahrzeit() {
        let (mut strecken, start) = anlage(Some(FAHRZEIT));
        fahren(
            &mut strecken,
            start,
            Some(Fahrtrichtung::Ab),
            FAHRZEIT + FAHRZEIT / 10,
        );
        assert_eq!(strecken.position(0), Some(UNTEN));

        strecken.gewechselt(&paare(Some(FAHRZEIT)));
        assert_eq!(
            strecken.position(0),
            Some(UNTEN),
            "eine harmlose Umkonfiguration hat die Position verworfen"
        );

        strecken.gewechselt(&paare(Some(Duration::from_secs(25))));
        assert_eq!(
            strecken.position(0),
            None,
            "eine neue Fahrzeit macht die alte Position ungültig"
        );
    }
}
