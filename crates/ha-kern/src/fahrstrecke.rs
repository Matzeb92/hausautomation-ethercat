//! Wo ein Antrieb steht — geschaetzt aus der Zeit, in der er wirklich Strom
//! bekommen hat.
//!
//! # Eine Schaetzung, keine Messung
//!
//! Es gibt keinen Geber am Rollladen. Was hier entsteht, ist die Summe der
//! bestromten Millisekunden, geteilt durch die gemessene Fahrdauer — nicht
//! mehr. Sie driftet: der Behang laeuft bergauf langsamer als bergab, der
//! Motor braucht eine Anlaufzeit, und die gemessene Fahrdauer ist selbst nur
//! ungefaehr. **Jede Stelle, die diese Zahl herausreicht, muss das dazusagen.**
//!
//! Gegen die Drift steht die **Selbstreferenzierung**: wer eine Fahrdauer samt
//! Zuschlag in dieselbe Richtung gefahren ist, ohne zwischendurch
//! zurueckzufahren, steht in der Endlage — der Rohrmotor hat sich dort an
//! seiner eigenen Endabschaltung gestoppt, und danach ist die Position nicht
//! geschaetzt, sondern bekannt. Da Rollladen im Alltag ohnehin regelmaessig
//! ganz hochfahren, richtet sich das System praktisch taeglich selbst.
//!
//! Gezaehlt wird dabei **ueber Pausen hinweg**: ein stehender Behang bewegt
//! sich nicht, und zwei Druecke von je sechs Sekunden legen denselben Weg
//! zurueck wie ein Druck von zwoelf. Wer haltend bedient, laesst los, sobald
//! nichts mehr faehrt — also vor dem Zuschlag. Verlangte die Referenzierung
//! einen ununterbrochenen Druck, referenzierte er nie. Siehe
//! [`Strecke::gefahren`].
//!
//! Solange das noch nicht geschehen ist, gibt es **keine** Position — nicht
//! null, nicht „ungefaehr". `None` heisst unbekannt, und das ist eine Aussage
//! ueber unser Wissen, keine ueber den Rollladen.
//!
//! # Warum gezaehlt wird, was bestromt war, und nicht was befohlen war
//!
//! Zwischen Befehl und Bewegung liegen zwei Sicherheitsregeln. Waehrend der
//! **Umschaltpause** ist befohlen, aber nichts bewegt sich. Die
//! **Abschaltgrenze** beendet eine Fahrt, ohne dass die Bedien-Welt davon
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

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::befehl::Fahrtrichtung;
use crate::datenpunkt::DatenpunktId;
use crate::fahrpaar::Fahrpaare;

/// Position eines Antriebs in Promille.
///
/// 0 = ganz oben, offen. 1000 = ganz unten, geschlossen. Die Konvention aus
/// `docs/gestaltung.md`, ueberall dieselbe.
///
/// Promille und nicht Prozent: gerechnet wird in Millisekunden, und bei
/// zwanzig Sekunden Fahrdauer waere ein Prozentschritt 200 ms grob. Nach aussen
/// wird daraus wieder Prozent.
pub type Promille = u16;

/// Ganz oben, offen.
pub const OBEN: Promille = 0;
/// Ganz unten, geschlossen.
pub const UNTEN: Promille = 1000;

/// Warum es keine Position gibt.
///
/// # Warum ein Grund und keine Sammelmeldung
///
/// „Die Position ist unbekannt" war die einzige Auskunft, und sie zwang bei
/// jedem Vorkommnis zum Raten. Die Lagen dahinter sind verschieden und
/// verlangen Verschiedenes: eine fehlende Fahrdauer geht erst weg, wenn jemand
/// misst; eine unterbrochene Fahrt schon mit der naechsten Endlagenfahrt; und
/// ein von Hand verstellbarer Antrieb ist nach **jedem** Neustart so — daran
/// ist gar nichts kaputt.
///
/// Der Grund entsteht deshalb dort, wo die Position verlorengeht, und reist mit
/// ihr bis in die Oberflaeche.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Positionsgrund {
    /// Seit dem Start war dieser Antrieb nie in einer Endlage, und es gab beim
    /// Start nichts zu laden.
    NieReferenziert,
    /// Keine gemessene Fahrdauer. Ohne Mass gibt es keine Position, in die sich
    /// eine Zahl uebersetzen liesse.
    FahrdauerFehlt,
    /// Beim Start bewusst verworfen: das Geraet ist als von Hand verstellbar
    /// eingerichtet, also kann jemand zwischen zwei Laeufen gekurbelt haben.
    SeitNeustart,
    /// Eine laufende Fahrt wurde von einer Busstoerung unterbrochen. Wie weit
    /// der Behang dabei noch gekommen ist, weiss niemand.
    FahrtUnterbrochen,
    /// Die Fahrdauer wurde geaendert. Jede daraus gerechnete Position waere
    /// eine Zahl aus der alten Rechnung.
    FahrdauerGeaendert,
}

impl Positionsgrund {
    /// Der Name, unter dem dieser Grund die Oberflaeche erreicht.
    ///
    /// Kurz und ohne Umlaute wie jede Kennung in diesem Projekt. Den Satz, den
    /// ein Mensch liest, baut die Oberflaeche daraus — sie kennt dabei den
    /// Neustartzeitpunkt, den diese Ebene nicht hat.
    pub fn als_text(self) -> &'static str {
        match self {
            Self::NieReferenziert => "nie-referenziert",
            Self::FahrdauerFehlt => "fahrdauer-fehlt",
            Self::SeitNeustart => "seit-neustart",
            Self::FahrtUnterbrochen => "fahrt-unterbrochen",
            Self::FahrdauerGeaendert => "fahrdauer-geaendert",
        }
    }
}

/// Wo ein Antrieb steht — oder, wenn das niemand weiss, warum nicht.
///
/// **Ein Feld und nicht zwei.** Eine Position neben einem Grund waeren zwei
/// Angaben, die einander widersprechen koennen: eine Zahl mit Grund daneben
/// oder ein Nichts ohne. Hier gibt es beides nie zugleich und nie keines von
/// beiden.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Positionslage {
    Bekannt(Promille),
    Unbekannt(Positionsgrund),
}

impl Positionslage {
    /// Die Position, falls es eine gibt. `None` heisst unbekannt — nicht null.
    pub fn position(self) -> Option<Promille> {
        match self {
            Self::Bekannt(position) => Some(position),
            Self::Unbekannt(_) => None,
        }
    }

    /// Der Grund, falls es keine gibt.
    pub fn grund(self) -> Option<Positionsgrund> {
        match self {
            Self::Bekannt(_) => None,
            Self::Unbekannt(grund) => Some(grund),
        }
    }
}

impl Default for Positionslage {
    /// Unbekannt, und zwar mangels Referenzfahrt — die Lage, in der ein
    /// Antrieb ohne gespeicherten Stand hochkommt.
    fn default() -> Self {
        Self::Unbekannt(Positionsgrund::NieReferenziert)
    }
}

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
    /// Fuer diesen Antrieb ist keine Fahrdauer gemessen — es gibt gar keine
    /// Position, auf die man zufahren koennte.
    OhneFahrdauer,
    /// Die Position ist unbekannt. Ohne sie gibt es keine Richtung zum Ziel.
    ///
    /// Erreichbar sind dann nur die Endlagen, und die faehrt man mit einem
    /// gewoehnlichen Fahrbefehl an — der referenziert zugleich.
    PositionUnbekannt,
}

impl Fahrzielfehler {
    /// Der Wortlaut als `&'static str`.
    ///
    /// Damit reist der Grund aus dem Takt heraus, **ohne dass etwas angelegt
    /// wird** — `to_string()` waere eine Allokation je Ablehnung. Siehe
    /// [`crate::ablehnung`].
    pub fn grund(&self) -> &'static str {
        match self {
            Self::KeinAntrieb => "der Datenpunkt gehört zu keinem Antrieb",
            Self::OhneFahrdauer => {
                "für diesen Antrieb ist keine Fahrdauer eingetragen — ohne sie gibt es keine \
                 Position. Die Fahrdauer lässt sich in der Konfiguration nachtragen."
            }
            Self::PositionUnbekannt => {
                "die Position dieses Antriebs ist unbekannt — erreichbar sind nur die Endlagen. \
                 Einmal ganz auf oder ganz zu fahren stellt sie wieder her."
            }
        }
    }
}

impl std::fmt::Display for Fahrzielfehler {
    /// Reicht [`Fahrzielfehler::grund`] durch. Zwei Wortlaute fuer denselben
    /// Fehler liefen mit der Zeit auseinander, und dann stuende am Panel etwas
    /// anderes als in der Meldung aus dem Takt.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.grund())
    }
}

impl std::error::Error for Fahrzielfehler {}

/// Der Stand eines einzelnen Antriebs.
///
/// # Was hier steht, ist ein Bereich und kein Punkt
///
/// Wo der Behang steht, weiss dieses Modul nie genau — es weiss nur, **worauf
/// er sich eingrenzen laesst**. Deshalb stehen hier zwei Schranken und nicht
/// ein Wert: der frueheste und der spaeteste Stand, die mit allem vereinbar
/// sind, was bisher bestromt wurde.
///
/// Nach dem Start ist das der ganze Weg — von ganz oben bis ganz unten. Jede
/// Fahrt verschiebt **beide** Schranken um dieselbe Zeit, und die Endlagen
/// **stauchen** sie: wer abwaerts faehrt, kann nicht weiter als bis unten, und
/// dort laeuft die obere Schranke gegen den Anschlag, waehrend die untere
/// nachrueckt. Fallen die beiden zusammen, ist die Position bekannt — nicht
/// weil jemand sie gemessen hat, sondern weil kein anderer Stand mehr
/// uebrigbleibt.
///
/// **Das ist die Selbstreferenzierung, und sie faellt hier als Rechnung an
/// statt als Sonderfall.** Eine Fahrt von einer Fahrdauer in dieselbe Richtung
/// staucht den Bereich in jedem Fall auf null, gleich wie breit er vorher war
/// und gleich ob sie am Stueck gefahren wurde oder in mehreren Druecken: ein
/// stehender Behang bewegt sich nicht, und die Schranken stehen still, solange
/// kein Strom fliesst.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Strecke {
    /// Die gemessene Fahrdauer. Ohne sie gibt es keine Schaetzung.
    fahrdauer: Option<Duration>,
    /// Die kleinstmoegliche Entfernung von der oberen Endlage.
    ///
    /// # Warum hier eine Dauer steht und keine Promille
    ///
    /// Ein Takt sind 5 ms. Bei zwanzig Sekunden Fahrdauer ist das ein Viertel
    /// Promille — gerundet also **null**. Wer je Takt in Promille rechnet,
    /// bewegt die Position nie: der Rollladen faehrt zwanzig Sekunden und die
    /// Schaetzung steht still. In der Waehrung der Messung, also in Zeit,
    /// summiert sich jeder Takt exakt auf, und Promille entsteht erst beim
    /// Herausreichen.
    frueheste: Duration,
    /// Die groesstmoegliche Entfernung von der oberen Endlage.
    ///
    /// Nie kleiner als [`Strecke::frueheste`]. Sind beide gleich, ist die
    /// Position bekannt.
    spaeteste: Duration,
    ziel: Option<Fahrziel>,
    /// Die gerade bestromte Richtung, `None` im Stillstand.
    ///
    /// Nur fuer die Zielfahrt: daran erkennt [`Strecke::ziel_pruefen`], ob
    /// jemand von Hand gegen das Ziel gefahren ist.
    richtung: Option<Fahrtrichtung>,
    /// Was dieser Antrieb je aufwaerts bestromt wurde, seit der Dienst laeuft.
    ///
    /// # Wofuer eine Zahl, die nur steigt
    ///
    /// Fuer die Kalibrierung. Die Oberflaeche nimmt die Differenz zwischen dem
    /// Beginn einer Messfahrt und dem Augenblick, in dem der Nutzer meldet,
    /// dass der Behang steht — das ist die Fahrdauer.
    ///
    /// **Monoton, damit die Differenz nie luegen kann.** Ein Zaehler, der bei
    /// jedem Richtungswechsel oder Neustart auf null zurueckspringt, macht aus
    /// einer verpassten Ruecksetzung eine negative oder viel zu kleine
    /// Messung, und niemand saehe der Zahl das an. Ein Zaehler, der nur
    /// steigt, hat diesen Fall nicht.
    ///
    /// **Gezaehlt wird auch ohne eingetragene Fahrdauer** — sonst liesse sich
    /// gerade der Fall nicht messen, fuer den es die Messung gibt.
    bestromt_auf: Duration,
    /// Dasselbe abwaerts. Siehe [`Strecke::bestromt_auf`].
    bestromt_ab: Duration,
    /// Warum es gerade keine Position gibt.
    ///
    /// Nur von Bedeutung, solange der Bereich offen ist; faellt er zusammen,
    /// gibt es eine Position und der Grund ist gegenstandslos. Er wird
    /// trotzdem mitgefuehrt und nicht bei jeder Frage neu hergeleitet: die
    /// Lagen unterscheiden sich allein durch **ihre Vorgeschichte**, und die
    /// steht sonst nirgends.
    grund: Positionsgrund,
}

impl Strecke {
    fn neu(fahrdauer: Option<Duration>) -> Self {
        Self {
            fahrdauer,
            frueheste: Duration::ZERO,
            spaeteste: fahrdauer.unwrap_or(Duration::ZERO),
            ziel: None,
            richtung: None,
            bestromt_auf: Duration::ZERO,
            bestromt_ab: Duration::ZERO,
            grund: match fahrdauer {
                Some(_) => Positionsgrund::NieReferenziert,
                None => Positionsgrund::FahrdauerFehlt,
            },
        }
    }

    /// Setzt den Bereich auf den ganzen Weg zurueck: Position unbekannt, und
    /// hier steht, warum.
    fn vergessen(&mut self, grund: Positionsgrund) {
        self.frueheste = Duration::ZERO;
        self.spaeteste = self.fahrdauer.unwrap_or(Duration::ZERO);
        self.ziel = None;
        self.richtung = None;
        self.grund = grund;
    }

    /// Setzt beide Schranken auf eine gespeicherte Position.
    ///
    /// Danach ist die Position **bekannt** — derselbe Zustand, den sonst erst
    /// eine Endlagenfahrt herstellt. Ob er zugesagt werden durfte, entscheidet
    /// nicht diese Ebene; siehe [`Fahrstrecken::beim_start`].
    ///
    /// **Ohne gemessene Fahrdauer geschieht nichts.** Dann gibt es gar keine
    /// Position, in die sich eine Promillezahl umrechnen liesse, und eine
    /// erfundene waere schlimmer als keine.
    fn gespeicherte_position_uebernehmen(&mut self, position: Promille) {
        let Some(fahrdauer) = self.fahrdauer else {
            return;
        };
        let anteil = f64::from(position.min(UNTEN)) / f64::from(UNTEN);
        let gefahren = fahrdauer.mul_f64(anteil);
        self.frueheste = gefahren;
        self.spaeteste = gefahren;
    }

    /// Uebernimmt, was von einem gleich gebliebenen Antrieb weitergilt.
    ///
    /// Nur bei **unveraenderter** Fahrdauer: eine neue Fahrdauer heisst, dass
    /// der Nutzer nachgemessen hat, und dann ist jede daraus gerechnete
    /// Position eine Zahl aus der alten Rechnung.
    ///
    /// Faellt die Position dabei weg, sagt der Grund das auch so: **geaendert**
    /// heisst nicht **nie referenziert**. Nur wenn es vorher gar keine
    /// Fahrdauer gab, wurde auch nichts verworfen — dann bleibt es beim
    /// Grundsatz.
    fn erben_von(&mut self, alt: &Strecke) {
        // Die Bestromungszaehler ueberdauern jede Umkonfiguration. Sie sind
        // keine Position, sondern rohe Zeit, und eine laufende Messfahrt soll
        // nicht dadurch unbrauchbar werden, dass jemand nebenan einen Raum
        // umbenennt — die Differenz spraenge sonst ins Negative.
        self.bestromt_auf = alt.bestromt_auf;
        self.bestromt_ab = alt.bestromt_ab;
        if self.fahrdauer == alt.fahrdauer {
            self.frueheste = alt.frueheste;
            self.spaeteste = alt.spaeteste;
            self.grund = alt.grund;
        } else if alt.fahrdauer.is_some() {
            self.grund = Positionsgrund::FahrdauerGeaendert;
        }
    }

    /// Wo dieser Antrieb steht — oder warum das niemand weiss.
    ///
    /// Ohne Fahrdauer wird der mitgefuehrte Grund **nicht** befragt: es gibt
    /// dann gar keine Groesse, in der eine Position ausgedrueckt waere, und
    /// jeder andere Grund waere daneben die kleinere Wahrheit.
    fn lage(&self) -> Positionslage {
        if self.fahrdauer.is_none() {
            return Positionslage::Unbekannt(Positionsgrund::FahrdauerFehlt);
        }
        match self.promille() {
            Some(position) => Positionslage::Bekannt(position),
            None => Positionslage::Unbekannt(self.grund),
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
    ///
    /// Die begruendete Ausnahme davon steht in [`Fahrstrecken::beim_start`] und
    /// **nur** dort: jeder andere Weg in dieses Modul beginnt weiterhin ohne
    /// Position.
    pub fn neu(paare: &Fahrpaare) -> Self {
        Self {
            strecken: paare
                .alle()
                .map(|paar| Strecke::neu(paar.fahrdauer))
                .collect(),
            zuletzt: None,
        }
    }

    /// Wie [`Fahrstrecken::neu`], uebernimmt aber gespeicherte Positionen.
    ///
    /// # Die Ausnahme von Sicherheitsregel 4
    ///
    /// Ein Rollladen ohne Handkurbel laesst sich nur ueber diese Anlage
    /// bewegen. Wer ihn von Hand verstellen wollte, muesste ihn abklemmen —
    /// also kann sich zwischen zwei Laeufen nichts an seiner Lage geaendert
    /// haben, und die Position beim Start zu vergessen hiesse, ein Wissen
    /// wegzuwerfen, das noch stimmt.
    ///
    /// Das gilt **nicht allgemein**, und deshalb entscheidet diese Ebene es
    /// nicht: geprueft hat das die Bedien-Welt, und was hier ankommt, ist ihr
    /// Urteil — je Antrieb entweder eine Position oder der Grund, warum es
    /// keine gibt. Der Grund wird uebernommen wie die Position: er ist die
    /// Auskunft, die der Bediener spaeter liest.
    ///
    /// Wer gar nicht vorkommt, bleibt bei dem, was [`Fahrstrecken::neu`]
    /// gesetzt hat.
    ///
    /// Zugeordnet wird ueber den **Auf-Datenpunkt** und nicht ueber den
    /// Listenplatz: die Nummer eines Antriebs ergibt sich aus der Reihenfolge
    /// der Geraeteliste, und [`Fahrpaare::neu`] verwirft dabei
    /// widerspruechliche Paare. Ein Platz waere nach jeder Umkonfiguration ein
    /// anderer Antrieb.
    pub fn beim_start(
        paare: &Fahrpaare,
        gespeichert: &BTreeMap<DatenpunktId, Positionslage>,
    ) -> Self {
        let mut strecken = Self::neu(paare);
        for (nummer, paar) in paare.alle().enumerate() {
            let Some(lage) = gespeichert.get(&paar.auf) else {
                continue;
            };
            let Some(strecke) = strecken.strecken.get_mut(nummer) else {
                continue;
            };
            match lage {
                Positionslage::Bekannt(position) => {
                    strecke.gespeicherte_position_uebernehmen(*position)
                }
                Positionslage::Unbekannt(grund) => strecke.vergessen(*grund),
            }
        }
        strecken
    }

    /// Uebernimmt neue Fahrpaare und rettet dabei, was weitergilt.
    ///
    /// Eine Umkonfiguration ist kein Neustart: wer einen Raum umbenennt, soll
    /// nicht die Positionen aller Rollladen verlieren. Uebernommen wird eine
    /// Position aber nur, wenn Nummer **und** Fahrdauer dieselben geblieben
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
                let mut neu = Strecke::neu(paar.fahrdauer);
                if let Some(vorher) = alt.get(nummer) {
                    neu.erben_von(vorher);
                }
                neu
            })
            .collect();
    }

    /// Die geschaetzte Position eines Antriebs. `None` heisst unbekannt.
    ///
    /// **Eine Schaetzung aus Fahrdauer, keine Messung** — siehe den Kopf dieses
    /// Moduls. Wer sie herausreicht, sagt das dazu.
    ///
    /// Wer die Auskunft anzeigt statt mit ihr zu rechnen, nimmt
    /// [`Fahrstrecken::lage`]: dort steht bei `None` auch, warum.
    pub fn position(&self, nummer: usize) -> Option<Promille> {
        self.strecken.get(nummer)?.promille()
    }

    /// Wie [`Fahrstrecken::position`], nur mit dem Grund im Fall „unbekannt".
    ///
    /// Ein Antrieb, den es gar nicht gibt, hat keine Vorgeschichte — daher der
    /// Grundsatz als Antwort.
    pub fn lage(&self, nummer: usize) -> Positionslage {
        match self.strecken.get(nummer) {
            Some(strecke) => strecke.lage(),
            None => Positionslage::default(),
        }
    }

    /// Das laufende Fahrziel, solange eine Fahrt darauf zulaeuft.
    pub fn ziel(&self, nummer: usize) -> Option<Promille> {
        Some(self.strecken.get(nummer)?.ziel?.position)
    }

    /// Ob dieser Antrieb im letzten Takt wirklich Strom gefuehrt hat.
    ///
    /// **Bestromt, nicht befohlen** — dieselbe Waehrung wie die Schaetzung
    /// selbst. Waehrend der Umschaltpause ist befohlen und nichts bewegt sich;
    /// wer das als Fahrt festhielte, verwuerfe beim naechsten Start eine
    /// Position, die noch stimmt.
    pub fn faehrt(&self, nummer: usize) -> bool {
        self.richtung(nummer).is_some()
    }

    /// Wohin dieser Antrieb im letzten Takt bestromt wurde. `None` heisst
    /// Stillstand.
    ///
    /// Die Bedien-Welt haelt die Richtung mit der Position fest: ein Satz aus
    /// einer laufenden Fahrt bekommt beim naechsten Start einen Zuschlag, und
    /// der geht in Fahrtrichtung.
    pub fn richtung(&self, nummer: usize) -> Option<Fahrtrichtung> {
        self.strecken.get(nummer)?.richtung
    }

    /// Was dieser Antrieb je in eine Richtung bestromt wurde — eine Zahl, die
    /// nur steigt.
    ///
    /// Fuer die Kalibrierung gedacht: die Differenz zweier Ablesungen ist die
    /// dazwischen gefahrene Zeit. Siehe [`Strecke::bestromt_auf`].
    pub fn bestromt(&self, nummer: usize, richtung: Fahrtrichtung) -> Duration {
        let Some(strecke) = self.strecken.get(nummer) else {
            return Duration::ZERO;
        };
        match richtung {
            Fahrtrichtung::Auf => strecke.bestromt_auf,
            Fahrtrichtung::Ab => strecke.bestromt_ab,
        }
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
    ///
    /// # Warum `Ok(None)` und kein Fehler
    ///
    /// `None` heisst: der Antrieb steht bereits auf der gewuenschten Position.
    /// Dann gibt es **nichts zu fahren**, und das ist der Unterschied zwischen
    /// einem erfuellten und einem gescheiterten Befehl. „Fahre auf 50 %" an
    /// einem Behang, der auf 50 % steht, hat sein Ziel erreicht, bevor er
    /// losfuhr.
    ///
    /// Frueher stand hier `Err(PositionUnbekannt)`, und das war in beide
    /// Richtungen falsch: der Zyklus zaehlte einen abgelehnten Befehl, wo
    /// keiner abzulehnen war, und die Meldung nach aussen behauptete, die
    /// Position sei unbekannt — dabei ist sie gerade so genau bekannt, dass
    /// sie mit dem Ziel zusammenfaellt. Wer daraufhin eine Referenzfahrt
    /// machte, um eine Position wiederherzustellen, die nie fort war, wurde
    /// von der Meldung dorthin geschickt.
    pub fn ziel_setzen(
        &mut self,
        nummer: usize,
        ziel: Promille,
    ) -> Result<Option<Fahrtrichtung>, Fahrzielfehler> {
        let strecke = self
            .strecken
            .get_mut(nummer)
            .ok_or(Fahrzielfehler::KeinAntrieb)?;
        if strecke.fahrdauer.is_none() {
            return Err(Fahrzielfehler::OhneFahrdauer);
        }
        let position = strecke
            .promille()
            .ok_or(Fahrzielfehler::PositionUnbekannt)?;

        let ziel = ziel.min(UNTEN);
        let richtung = match ziel.cmp(&position) {
            std::cmp::Ordering::Greater => Fahrtrichtung::Ab,
            std::cmp::Ordering::Less => Fahrtrichtung::Auf,
            // Schon da. Ein Ziel zu setzen waere eine Fahrt, die im selben
            // Takt endet — sie wuerde den Antrieb nur kurz zucken lassen.
            //
            // **Kein Ziel eintragen.** Ein Fahrziel auf der eigenen Position
            // haette keine Fahrt, die es abtruege; es bliebe stehen und
            // erschiene am Panel als Soll-Marke neben der Ist-Marke, also als
            // Fahrt, die nie ankommt.
            std::cmp::Ordering::Equal => return Ok(None),
        };

        strecke.ziel = Some(Fahrziel {
            position: ziel,
            richtung,
            angelaufen: false,
            wartet: Duration::ZERO,
        });
        Ok(Some(richtung))
    }

    /// Verwirft die Position jedes Antriebs, der gerade **fuhr**. Nach einer
    /// Busstoerung.
    ///
    /// # Warum eine laufende Fahrt die Stoerung nicht ueberlebt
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
    ///
    /// # Warum ein stehender Antrieb seine behaelt
    ///
    /// Weil an ihm nichts unsicher geworden ist. Ein Behang, der beim Beginn
    /// der Stoerung stillstand, bekommt waehrenddessen keinen Strom — die
    /// Klemme haelt ihn nicht nur nicht, sie schaltet ihn ab. Es gibt keine
    /// gezaehlte Zeit, die falsch sein koennte, und keinen Weg, den er
    /// zurueckgelegt haben koennte. Ihn trotzdem zu vergessen war eine
    /// Sammelabschreibung: nach jedem Netzwerkzucken stand das halbe Haus auf
    /// „unbekannt" und musste referenziert werden.
    ///
    /// Was **jeden** trifft, ist das Fahrziel. Die Sicherheitsschicht haelt in
    /// der Stoerung alles an; ein Ziel, das sie ueberlebte, liefe danach von
    /// selbst wieder los.
    pub fn bus_gestoert(&mut self) {
        for strecke in &mut self.strecken {
            if strecke.richtung.is_some() {
                strecke.vergessen(Positionsgrund::FahrtUnterbrochen);
            } else {
                strecke.ziel = None;
            }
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
    ///
    /// `None`, solange der Bereich noch breit ist: ein Rollladen, der
    /// irgendwo zwischen zwei Schranken steht, hat keine Position, den man
    /// nennen duerfte. Erst wenn die beiden zusammenfallen, gibt es eine.
    fn promille(&self) -> Option<Promille> {
        let fahrdauer = self.fahrdauer?;
        if fahrdauer.is_zero() || self.frueheste != self.spaeteste {
            return None;
        }
        let anteil = self.frueheste.as_secs_f64() / fahrdauer.as_secs_f64();
        Some(
            (anteil * f64::from(UNTEN))
                .round()
                .clamp(0.0, f64::from(UNTEN)) as Promille,
        )
    }

    /// Verschiebt eine Schranke um die bestromte Spanne — und laesst sie an
    /// der Endlage stehen.
    ///
    /// **Das Stauchen an den Endlagen ist die ganze Referenzierung.** Ueber
    /// den Anschlag hinaus wird nicht gezaehlt: dort steht der Behang
    /// wirklich still, gleich wie lange der Motor noch bestromt bleibt. Die
    /// obere Schranke laeuft deshalb zuerst dagegen, die untere holt sie ein.
    fn schranke_fortschreiben(
        schranke: Duration,
        richtung: Fahrtrichtung,
        spanne: Duration,
        fahrdauer: Duration,
    ) -> Duration {
        match richtung {
            Fahrtrichtung::Auf => schranke.saturating_sub(spanne),
            Fahrtrichtung::Ab => (schranke + spanne).min(fahrdauer),
        }
    }

    /// Ein Takt. Gibt zurueck, ob das Ziel in diesem Takt erreicht wurde.
    fn schritt(&mut self, bestromt: Option<Fahrtrichtung>, spanne: Duration) -> bool {
        let Some(richtung) = bestromt else {
            // Steht. Die Schranken bleiben, wo sie sind — ein stehender
            // Behang bewegt sich nicht, also engt der Stillstand nichts ein
            // und wirft auch nichts weg. Wer zweimal sechs Sekunden abwaerts
            // faehrt und dazwischen loslaesst, hat zwoelf Sekunden abwaerts
            // gefahren.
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
        self.richtung = Some(richtung);

        // **Vor** der Fahrdauer: gezaehlt wird auch ohne sie. Die Kalibrierung
        // misst gerade den Antrieb, der noch keine hat.
        match richtung {
            Fahrtrichtung::Auf => self.bestromt_auf += spanne,
            Fahrtrichtung::Ab => self.bestromt_ab += spanne,
        }

        let Some(fahrdauer) = self.fahrdauer else {
            // Ohne Mass keine Schaetzung. Der Antrieb faehrt trotzdem — er
            // hat nur keine Position, und das bleibt so, bis jemand die
            // Fahrdauer nachtraegt.
            return false;
        };

        // Beide Schranken um dieselbe Spanne, beide gegen dieselben Anschlaege.
        // Mehr ist die Schaetzung nicht — und die Selbstreferenzierung faellt
        // dabei von selbst an: an der Endlage laeuft die spaetere Schranke auf
        // den Anschlag, die fruehere holt sie ein, und sobald sie sich treffen,
        // gibt es wieder eine Position.
        self.frueheste = Self::schranke_fortschreiben(self.frueheste, richtung, spanne, fahrdauer);
        self.spaeteste = Self::schranke_fortschreiben(self.spaeteste, richtung, spanne, fahrdauer);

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
        } else if self
            .richtung
            .is_some_and(|richtung| richtung != ziel.richtung)
        {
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

    const FAHRDAUER: Duration = Duration::from_secs(20);
    /// Ein Takt des Buszyklus.
    const TAKT: Duration = Duration::from_millis(5);

    fn paare(fahrdauer: Option<Duration>) -> Fahrpaare {
        Fahrpaare::neu(vec![Fahrpaar {
            auf: DatenpunktId::neu("r.auf"),
            ab: DatenpunktId::neu("r.ab"),
            abschaltgrenze: Duration::from_secs(30),
            fahrdauer,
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

    fn anlage(fahrdauer: Option<Duration>) -> (Fahrstrecken, Instant) {
        let mut strecken = Fahrstrecken::neu(&paare(fahrdauer));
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
        let (strecken, _) = anlage(Some(FAHRDAUER));
        assert_eq!(strecken.position(0), None);
    }

    /// Eine halbe Fahrt aus dem Unbekannten heraus macht die Position **nicht**
    /// bekannt. Erst die Endlage tut das.
    #[test]
    fn eine_halbe_fahrt_referenziert_nicht() {
        let (mut strecken, start) = anlage(Some(FAHRDAUER));
        fahren(&mut strecken, start, Some(Fahrtrichtung::Ab), FAHRDAUER / 2);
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
        let (mut strecken, start) = anlage(Some(FAHRDAUER));
        let zuschlag = FAHRDAUER + FAHRDAUER / 10;

        let (jetzt, _) = fahren(&mut strecken, start, Some(Fahrtrichtung::Ab), zuschlag);
        assert_eq!(strecken.position(0), Some(UNTEN));

        // Und wieder hinauf, ebenso sicher.
        let (_, _) = fahren(&mut strecken, jetzt, Some(Fahrtrichtung::Auf), zuschlag);
        assert_eq!(strecken.position(0), Some(OBEN));
    }

    /// **Eine Fahrdauer reicht** — ohne Zuschlag und ohne dass jemand die
    /// Taste laenger halten muesste, als sich etwas bewegt.
    ///
    /// Der gemeldete Fehler: wer haltend bedient, laesst los, sobald der
    /// Behang steht. Das ist nach einer Fahrdauer, nie nach Fahrdauer plus
    /// Zuschlag. Verlangte die Referenzierung den Zuschlag, referenzierte
    /// solch ein Bediener nie.
    #[test]
    fn eine_fahrdauer_ohne_zuschlag_referenziert_schon() {
        let (mut strecken, start) = anlage(Some(FAHRDAUER));
        fahren(&mut strecken, start, Some(Fahrtrichtung::Ab), FAHRDAUER);
        assert_eq!(strecken.position(0), Some(UNTEN));
    }

    /// Und sie darf in mehreren Druecken zusammenkommen: in der Pause
    /// bewegt sich der Behang nicht, also bleibt gueltig, was er schon
    /// gefahren ist.
    #[test]
    fn zwei_halbe_fahrten_mit_pause_referenzieren_zusammen() {
        let (mut strecken, start) = anlage(Some(FAHRDAUER));

        let (jetzt, _) = fahren(&mut strecken, start, Some(Fahrtrichtung::Ab), FAHRDAUER / 2);
        assert_eq!(strecken.position(0), None, "die halbe Strecke reicht nicht");

        // Der Finger geht, der Antrieb steht — zwei Sekunden lang.
        let (jetzt, _) = fahren(&mut strecken, jetzt, None, Duration::from_secs(2));
        assert_eq!(strecken.position(0), None);

        // Und noch einmal dieselbe halbe Strecke.
        fahren(&mut strecken, jetzt, Some(Fahrtrichtung::Ab), FAHRDAUER / 2);
        assert_eq!(
            strecken.position(0),
            Some(UNTEN),
            "das Loslassen zwischendurch hat die gefahrene Strecke verworfen"
        );
    }

    /// Eine Gegenfahrt dagegen entwertet sie: der Behang steht danach wieder
    /// irgendwo.
    #[test]
    fn eine_gegenfahrt_macht_die_position_wieder_unbekannt() {
        let (mut strecken, start) = anlage(Some(FAHRDAUER));

        let (jetzt, _) = fahren(&mut strecken, start, Some(Fahrtrichtung::Ab), FAHRDAUER / 2);
        let (jetzt, _) = fahren(
            &mut strecken,
            jetzt,
            Some(Fahrtrichtung::Auf),
            FAHRDAUER / 4,
        );
        // Ein Viertel zurueck, dann die zweite Haelfte: zusammen drei Viertel
        // ab dem hoechsten denkbaren Stand — noch nicht sicher unten.
        fahren(&mut strecken, jetzt, Some(Fahrtrichtung::Ab), FAHRDAUER / 2);
        assert_eq!(
            strecken.position(0),
            None,
            "die Gegenfahrt zaehlte nicht gegen die abwaerts gefahrene Strecke"
        );
    }

    /// Ab da wird gerechnet: eine halbe Fahrt ab einer bekannten Endlage
    /// landet in der Mitte.
    #[test]
    fn ab_der_endlage_wird_gerechnet() {
        let (mut strecken, start) = anlage(Some(FAHRDAUER));
        let (jetzt, _) = fahren(
            &mut strecken,
            start,
            Some(Fahrtrichtung::Auf),
            FAHRDAUER + FAHRDAUER / 10,
        );
        assert_eq!(strecken.position(0), Some(OBEN));

        fahren(&mut strecken, jetzt, Some(Fahrtrichtung::Ab), FAHRDAUER / 2);
        let position = strecken.position(0).expect("jetzt bekannt");
        assert!(
            (480..=520).contains(&position),
            "nach der halben Fahrdauer steht er bei {position} Promille"
        );
    }

    /// **Gezaehlt wird bestromte Zeit, nicht befohlene.**
    ///
    /// Waehrend der Umschaltpause ist befohlen, aber der Antrieb steht. Wer
    /// den Befehl zaehlt, verschiebt die Position um eine halbe Sekunde je
    /// Richtungswechsel — bei zwanzig Sekunden Fahrdauer zweieinhalb Prozent,
    /// jedes Mal in dieselbe Richtung.
    #[test]
    fn stillstand_zaehlt_nicht_mit() {
        let (mut strecken, start) = anlage(Some(FAHRDAUER));
        let (jetzt, _) = fahren(
            &mut strecken,
            start,
            Some(Fahrtrichtung::Auf),
            FAHRDAUER + FAHRDAUER / 10,
        );

        let (jetzt, _) = fahren(&mut strecken, jetzt, Some(Fahrtrichtung::Ab), FAHRDAUER / 4);
        let vor_der_pause = strecken.position(0).expect("bekannt");

        // Eine halbe Sekunde Umschaltpause: nichts fliesst, nichts bewegt sich.
        let (_, _) = fahren(&mut strecken, jetzt, None, Duration::from_millis(500));
        assert_eq!(
            strecken.position(0),
            Some(vor_der_pause),
            "die Umschaltpause ist in die Position eingerechnet worden"
        );
    }

    /// **Die Grundlage der Kalibrierung:** bestromte Zeit wird auch dann
    /// gezaehlt, wenn es noch gar keine Fahrdauer gibt — und der Zaehler
    /// steigt nur.
    ///
    /// Genau dieser Antrieb wird gemessen: einer ohne Fahrdauer. Zaehlte der
    /// Zaehler erst ab der ersten eingetragenen Fahrdauer, liesse sich die
    /// erste nie messen.
    #[test]
    fn die_bestromte_zeit_wird_auch_ohne_fahrdauer_gezaehlt() {
        let (mut strecken, start) = anlage(None);
        assert_eq!(strecken.bestromt(0, Fahrtrichtung::Ab), Duration::ZERO);

        let (jetzt, _) = fahren(&mut strecken, start, Some(Fahrtrichtung::Ab), FAHRDAUER);
        let nach_der_fahrt = strecken.bestromt(0, Fahrtrichtung::Ab);
        assert!(
            nach_der_fahrt.abs_diff(FAHRDAUER) <= TAKT,
            "gezaehlt wurden {nach_der_fahrt:?} statt {FAHRDAUER:?}"
        );
        // Die Gegenrichtung hat einen eigenen Zaehler.
        assert_eq!(strecken.bestromt(0, Fahrtrichtung::Auf), Duration::ZERO);

        // Stillstand zaehlt nicht, und nichts faellt zurueck.
        let (jetzt, _) = fahren(&mut strecken, jetzt, None, Duration::from_secs(5));
        assert_eq!(strecken.bestromt(0, Fahrtrichtung::Ab), nach_der_fahrt);

        // Auch eine Gegenfahrt setzt ihn nicht zurueck — er steigt nur.
        let (jetzt, _) = fahren(&mut strecken, jetzt, Some(Fahrtrichtung::Auf), FAHRDAUER);
        assert_eq!(strecken.bestromt(0, Fahrtrichtung::Ab), nach_der_fahrt);

        // Und eine zweite Abwaertsfahrt zaehlt oben drauf.
        fahren(&mut strecken, jetzt, Some(Fahrtrichtung::Ab), FAHRDAUER / 2);
        assert!(strecken.bestromt(0, Fahrtrichtung::Ab) > nach_der_fahrt);
    }

    /// Ohne gemessene Fahrdauer gibt es keine Position — auch nach einer noch
    /// so langen Fahrt nicht. Der Antrieb faehrt, er weiss nur nicht wohin.
    #[test]
    fn ohne_fahrdauer_gibt_es_keine_position() {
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
            Err(Fahrzielfehler::OhneFahrdauer)
        );
    }

    /// Bei unbekannter Position gibt es keine Richtung zum Ziel. Der Befehl
    /// wird abgewiesen, mit einer Meldung, die genau das sagt.
    #[test]
    fn ohne_position_laesst_sich_kein_ziel_anfahren() {
        let (mut strecken, _) = anlage(Some(FAHRDAUER));
        assert_eq!(
            strecken.ziel_setzen(0, 500),
            Err(Fahrzielfehler::PositionUnbekannt)
        );
        let meldung = Fahrzielfehler::PositionUnbekannt.to_string();
        assert!(meldung.contains("Endlagen"), "Meldung war: {meldung}");
    }

    /// Ein Ziel auf der Position, auf der der Antrieb schon steht, ist
    /// **erfuellt** — nicht gescheitert.
    ///
    /// Frueher kam hier `Err(PositionUnbekannt)` heraus, und das war in beide
    /// Richtungen falsch: der Zyklus zaehlte einen abgelehnten Befehl, und die
    /// Meldung behauptete, die Position sei unbekannt, obwohl sie gerade so
    /// genau bekannt ist, dass sie mit dem Ziel zusammenfaellt.
    #[test]
    fn ein_ziel_auf_der_eigenen_position_ist_erfuellt_und_faehrt_nicht() {
        let (mut strecken, start) = anlage(Some(FAHRDAUER));
        // Erst referenzieren, damit es ueberhaupt eine Position gibt.
        fahren(
            &mut strecken,
            start,
            Some(Fahrtrichtung::Auf),
            FAHRDAUER + FAHRDAUER / 10,
        );
        assert_eq!(strecken.position(0), Some(OBEN));

        // Genau dorthin, wo er schon steht.
        assert_eq!(strecken.ziel_setzen(0, OBEN), Ok(None));

        // Und **kein** Ziel eingetragen: ein Fahrziel auf der eigenen Position
        // haette keine Fahrt, die es abtruege. Es bliebe stehen und erschiene
        // am Panel als Soll-Marke neben der Ist-Marke — als Fahrt, die nie
        // ankommt.
        assert_eq!(strecken.ziel(0), None, "ein Ziel blieb stehen");
    }

    /// Dasselbe an der unteren Endlage — damit die Regel nicht zufaellig an
    /// der Null haengt, auf die eine ungesetzte Position ebenfalls fiele.
    #[test]
    fn ein_ziel_auf_der_unteren_endlage_faehrt_ebenfalls_nicht() {
        let (mut strecken, start) = anlage(Some(FAHRDAUER));
        fahren(
            &mut strecken,
            start,
            Some(Fahrtrichtung::Ab),
            FAHRDAUER + FAHRDAUER / 10,
        );
        assert_eq!(strecken.position(0), Some(UNTEN));

        assert_eq!(strecken.ziel_setzen(0, UNTEN), Ok(None));
        assert_eq!(strecken.ziel(0), None, "ein Ziel blieb stehen");
    }

    /// Ein Ziel jenseits der unteren Endlage wird auf sie beschnitten — steht
    /// der Antrieb schon dort, ist auch das erfuellt und keine Fahrt.
    #[test]
    fn ein_ziel_ueber_der_endlage_hinaus_faehrt_nicht_ins_leere() {
        let (mut strecken, start) = anlage(Some(FAHRDAUER));
        fahren(
            &mut strecken,
            start,
            Some(Fahrtrichtung::Ab),
            FAHRDAUER + FAHRDAUER / 10,
        );

        assert_eq!(strecken.ziel_setzen(0, UNTEN + 200), Ok(None));
        assert_eq!(strecken.ziel(0), None);
    }

    /// **Der Stopp am Ziel.** Eine Fahrt auf eine Zwischenposition meldet beim
    /// Erreichen, dass sie da ist — genau einmal.
    #[test]
    fn eine_zielfahrt_meldet_das_erreichen() {
        let (mut strecken, start) = anlage(Some(FAHRDAUER));
        let (jetzt, _) = fahren(
            &mut strecken,
            start,
            Some(Fahrtrichtung::Auf),
            FAHRDAUER + FAHRDAUER / 10,
        );

        assert_eq!(strecken.ziel_setzen(0, 500), Ok(Some(Fahrtrichtung::Ab)));
        assert_eq!(strecken.ziel(0), Some(500));

        // Kurz vor dem Ziel: noch nichts gemeldet.
        let (jetzt, angekommen) = fahren(
            &mut strecken,
            jetzt,
            Some(Fahrtrichtung::Ab),
            FAHRDAUER / 2 - Duration::from_millis(200),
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
        let (mut strecken, start) = anlage(Some(FAHRDAUER));
        let (jetzt, _) = fahren(
            &mut strecken,
            start,
            Some(Fahrtrichtung::Auf),
            FAHRDAUER + FAHRDAUER / 10,
        );
        assert_eq!(strecken.ziel_setzen(0, 500), Ok(Some(Fahrtrichtung::Ab)));

        let (jetzt, _) = fahren(&mut strecken, jetzt, Some(Fahrtrichtung::Ab), FAHRDAUER / 8);
        let (_, _) = fahren(&mut strecken, jetzt, None, TAKT * 2);

        assert_eq!(strecken.ziel(0), None);
    }

    /// Eine Busstoerung macht die Position des **fahrenden** Antriebs
    /// unbekannt. Waehrend der Toleranz wurde Zeit gezaehlt, von der niemand
    /// weiss, ob die Klemmen sie ausgefuehrt haben.
    #[test]
    fn eine_busstoerung_verwirft_die_position_der_laufenden_fahrt() {
        let (mut strecken, start) = anlage(Some(FAHRDAUER));
        fahren(
            &mut strecken,
            start,
            Some(Fahrtrichtung::Auf),
            FAHRDAUER + FAHRDAUER / 10,
        );
        assert_eq!(strecken.position(0), Some(OBEN));

        strecken.bus_gestoert();
        assert_eq!(strecken.position(0), None);
        assert_eq!(strecken.ziel(0), None);
        assert_eq!(
            strecken.lage(0),
            Positionslage::Unbekannt(Positionsgrund::FahrtUnterbrochen)
        );
    }

    /// **Und die des stehenden nicht.** Ein Behang, der beim Beginn der
    /// Stoerung stillstand, bekommt waehrenddessen keinen Strom — es gibt keine
    /// gezaehlte Zeit, die falsch sein koennte. Ihn mitzuverwerfen hiess: nach
    /// jedem Netzwerkzucken steht das halbe Haus auf „unbekannt".
    #[test]
    fn eine_busstoerung_laesst_den_stehenden_antrieb_in_ruhe() {
        let (mut strecken, start) = anlage(Some(FAHRDAUER));
        let (jetzt, _) = fahren(
            &mut strecken,
            start,
            Some(Fahrtrichtung::Auf),
            FAHRDAUER + FAHRDAUER / 10,
        );
        // Der Finger geht, der Behang steht.
        fahren(&mut strecken, jetzt, None, TAKT * 4);
        assert_eq!(strecken.position(0), Some(OBEN));

        strecken.bus_gestoert();
        assert_eq!(strecken.lage(0), Positionslage::Bekannt(OBEN));
    }

    /// Das **Ziel** faellt auch beim stehenden Antrieb. Die
    /// Sicherheitsschicht haelt in der Stoerung alles an; ein Ziel, das sie
    /// ueberlebte, liefe danach von selbst wieder los.
    #[test]
    fn eine_busstoerung_verwirft_jedes_ziel() {
        let (mut strecken, start) = anlage(Some(FAHRDAUER));
        let (jetzt, _) = fahren(
            &mut strecken,
            start,
            Some(Fahrtrichtung::Auf),
            FAHRDAUER + FAHRDAUER / 10,
        );
        assert_eq!(strecken.ziel_setzen(0, 500), Ok(Some(Fahrtrichtung::Ab)));
        // Noch nicht angelaufen: die Umschaltpause laeuft, es steht alles.
        fahren(&mut strecken, jetzt, None, TAKT);
        assert_eq!(strecken.ziel(0), Some(500));

        strecken.bus_gestoert();
        assert_eq!(
            strecken.ziel(0),
            None,
            "das Ziel hat die Stoerung ueberlebt"
        );
        assert_eq!(
            strecken.lage(0),
            Positionslage::Bekannt(OBEN),
            "die Position stand still und gilt weiter"
        );
    }

    /// **Die Ausnahme von Sicherheitsregel 4.** Ein Antrieb, den niemand von
    /// Hand verstellen kann, steht beim Start noch dort, wo er zuletzt stand.
    #[test]
    fn eine_gespeicherte_position_gilt_beim_start() {
        let paare = paare(Some(FAHRDAUER));
        let mut strecken = Fahrstrecken::beim_start(
            &paare,
            &BTreeMap::from([(DatenpunktId::neu("r.auf"), Positionslage::Bekannt(500))]),
        );

        assert_eq!(strecken.position(0), Some(500));

        // Und ab da wird gerechnet wie nach einer Referenzfahrt: eine
        // Viertelfahrt abwaerts landet bei drei Vierteln.
        let start = Instant::now();
        strecken.fortschreiben(start, |_| None, |_| ());
        fahren(&mut strecken, start, Some(Fahrtrichtung::Ab), FAHRDAUER / 4);
        let position = strecken.position(0).expect("bekannt");
        assert!(
            (730..=770).contains(&position),
            "nach der Viertelfahrt steht er bei {position} Promille"
        );
    }

    /// Ohne gemessene Fahrdauer gibt es keine Position, in die sich eine
    /// Promillezahl uebersetzen liesse. Eine erfundene waere schlimmer als
    /// keine.
    #[test]
    fn eine_gespeicherte_position_ohne_fahrdauer_gilt_nicht() {
        let strecken = Fahrstrecken::beim_start(
            &paare(None),
            &BTreeMap::from([(DatenpunktId::neu("r.auf"), Positionslage::Bekannt(500))]),
        );

        assert_eq!(strecken.position(0), None);
    }

    /// Und ohne gespeicherten Satz bleibt es beim Grundsatz: unbekannt.
    #[test]
    fn ohne_gespeicherte_position_bleibt_es_bei_regel_4() {
        let strecken = Fahrstrecken::beim_start(&paare(Some(FAHRDAUER)), &BTreeMap::new());
        assert_eq!(strecken.position(0), None);

        // Ein Name, den es nicht gibt, faellt durch — er darf nicht auf dem
        // Listenplatz eines anderen Antriebs landen.
        let fremd = Fahrstrecken::beim_start(
            &paare(Some(FAHRDAUER)),
            &BTreeMap::from([(DatenpunktId::neu("r.west.auf"), Positionslage::Bekannt(500))]),
        );
        assert_eq!(fremd.position(0), None);
    }

    /// **Bestromt, nicht befohlen.** Waehrend der Umschaltpause ist befohlen
    /// und nichts bewegt sich; wer das als Fahrt festhielte, verwuerfe beim
    /// naechsten Start eine Position, die noch stimmt.
    #[test]
    fn faehrt_meldet_den_strom_und_nicht_den_befehl() {
        let (mut strecken, start) = anlage(Some(FAHRDAUER));
        assert!(!strecken.faehrt(0), "vor der ersten Fahrt faehrt nichts");

        let (jetzt, _) = fahren(&mut strecken, start, Some(Fahrtrichtung::Ab), TAKT * 4);
        assert!(strecken.faehrt(0));

        // Der Finger geht, der Antrieb steht — auch wenn ein Sollzustand noch
        // eine Richtung truege.
        fahren(&mut strecken, jetzt, None, TAKT * 4);
        assert!(!strecken.faehrt(0));
    }

    /// Eine Umkonfiguration ist kein Neustart: wer einen Raum umbenennt, soll
    /// nicht die Positionen aller Rollladen verlieren.
    ///
    /// Eine **geaenderte Fahrdauer** dagegen macht jede daraus gerechnete
    /// Position zu einer Zahl aus der alten Rechnung.
    #[test]
    fn eine_umkonfiguration_rettet_die_position_nur_bei_gleicher_fahrdauer() {
        let (mut strecken, start) = anlage(Some(FAHRDAUER));
        fahren(
            &mut strecken,
            start,
            Some(Fahrtrichtung::Ab),
            FAHRDAUER + FAHRDAUER / 10,
        );
        assert_eq!(strecken.position(0), Some(UNTEN));

        strecken.gewechselt(&paare(Some(FAHRDAUER)));
        assert_eq!(
            strecken.position(0),
            Some(UNTEN),
            "eine harmlose Umkonfiguration hat die Position verworfen"
        );

        strecken.gewechselt(&paare(Some(Duration::from_secs(25))));
        assert_eq!(
            strecken.position(0),
            None,
            "eine neue Fahrdauer macht die alte Position ungültig"
        );
    }
}
