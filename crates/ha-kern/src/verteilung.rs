//! Uebergabe des Zustandsabbilds von der Echtzeit- in die Bedien-Welt.
//!
//! # Warum nicht einfach ein Mutex
//!
//! Ein `Mutex<Zustandsabbild>` scheitert nicht daran, dass Sperren teuer
//! waeren, sondern daran, **wie lange ein Leser sie haelt**. Der Leser ist ein
//! HTTP-Handler: er serialisiert und schreibt in einen TCP-Socket. Das dauert
//! Millisekunden, und an einem schlechten WLAN laenger. Der Buszyklus haette
//! so lange zu warten. Nach rund 100 ms schalten die Klemmen per Watchdog ab —
//! im ganzen Haus.
//!
//! # Wie es stattdessen laeuft
//!
//! Der Zyklus gibt seinen Zustand nie her. Er legt **Abschriften** hin:
//! [`Veroeffentlicher::veroeffentlichen`] tauscht einen Zeiger, die Bedien-Welt
//! holt sich ueber [`Zustandsverteiler::lesen`] einen festgeschriebenen Stand
//! und darf sich danach beliebig viel Zeit lassen.
//!
//! Vier Dinge zusammen sorgen dafuer, dass der Zyklus dabei nicht blockieren
//! kann:
//!
//! 1. **Der Leser haelt nichts.** [`Zustandsverteiler::lesen`] ruft
//!    `load_full()` und gibt einen echten `Arc` zurueck — keinen `Guard`, keine
//!    Sperre. Das ist die Stelle, an der es schiefgehen koennte: ein
//!    `arc_swap::Guard` (aus `load()`) wuerde die Schreibseite genau so lange
//!    aufhalten, wie er lebt. Deshalb ist `lesen` der einzige Zugang, und er
//!    gibt keinen Guard heraus — ein Aufrufer kann den Fehler nicht machen.
//! 2. **Veroeffentlichen ist ein atomarer Zeigertausch.** Er wartet hoechstens
//!    darauf, dass ein Leser *innerhalb* von `load_full()` ist, also fuer die
//!    Dauer weniger Atomoperationen — nicht fuer die Dauer einer HTTP-Antwort.
//! 3. **Veroeffentlicht wird nur bei echter Aenderung.** In einem stillen Haus
//!    schreibt der Zyklus jeden Takt dieselben Werte hinunter und bekommt
//!    dieselben zurueck. Dann geschieht hier gar nichts.
//! 4. **Der Puffer wird zurueckgewonnen.** Der abgeloeste Stand kommt aus dem
//!    Tausch zurueck; haelt ihn kein Leser mehr — der Normalfall —, wird er an
//!    Ort und Stelle neu befuellt. Kein `malloc` im Takt.
//!
//! Der Zyklus **ruft niemanden**. Er legt seinen Stand hin und geht weiter. Wer
//! ihn haben will, holt ihn. Damit gibt es zwischen den beiden Welten keinen
//! Weckruf, der verloren gehen koennte, und keine Warteschlange, die der Zyklus
//! verwalten muesste.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use arc_swap::ArcSwap;

use crate::befehl::Fahrtrichtung;
use crate::datenpunkt::{DatenpunktId, Wert};
use crate::fahrstrecke::{Positionslage, Promille};
use crate::zustandsabbild::Zustandsabbild;

/// Ein festgeschriebener Stand des Zustandsabbilds.
///
/// Unveraenderlich, sobald er veroeffentlicht ist. Wer ihn haelt, sieht bis zum
/// Loslassen genau einen widerspruchsfreien Augenblick der Anlage — nie eine
/// Mischung aus zwei Takten.
#[derive(Debug, Default)]
pub struct Zustandsschnappschuss {
    stand: u64,
    werte: BTreeMap<DatenpunktId, Wert>,
    /// Je Antrieb, in der Reihenfolge der Fahrpaare.
    antriebe: Vec<Antriebsstand>,
    /// Wie die Antriebe heissen — der Auf-Datenpunkt je Fahrpaar, in derselben
    /// Reihenfolge.
    ///
    /// # Warum der Name mitreisen muss
    ///
    /// **Die Nummer eines Antriebs ist ein Platz und keine Kennung.** Sie
    /// ergibt sich aus der Reihenfolge der Geraeteliste, und die verschiebt
    /// sich, sobald ein Antrieb dazukommt, der davor einsortiert. Wer sich eine
    /// Nummer merkt — eine offene Bedienseite tut genau das —, liest danach den
    /// Stand eines **anderen** Antriebs: der Ausgang ist an, der abgelesene
    /// Zaehler steht still.
    ///
    /// Der Name kommt deshalb **mit dem Stand aus demselben Takt** und wird
    /// nicht nachtraeglich in der Bedien-Welt angeklebt. Die haelt eine eigene
    /// Kopie der Fahrpaare, die dem Zyklus um bis zu einen Takt voraus ist —
    /// beschriftete sie damit, waere dieselbe Verwechslung wieder da, nur
    /// kuerzer und schwerer zu finden.
    ///
    /// Als `Arc`, weil sich die Namen nur bei einer Umkonfiguration aendern:
    /// im Takt kostet das Weiterreichen einen Zaehler und keine Allokation.
    antriebsnamen: Arc<Vec<DatenpunktId>>,
}

/// Was ein Antrieb ueber seine Lage sagt.
///
/// **Beides sind Schaetzungen aus Fahrdauer, keine Messungen.** Es gibt keinen
/// Geber am Rollladen; was hier steht, ist gerechnete bestromte Zeit. Wer es
/// anzeigt, sagt das dazu — siehe `crate::fahrstrecke`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Antriebsstand {
    /// Wo er steht — oder, wenn das niemand weiss, warum nicht.
    ///
    /// **Als eine Angabe und nicht als Zahl plus Grund daneben.** Eine
    /// Position ohne Grund und ein Grund ohne Position sind die beiden
    /// einzigen sinnvollen Lagen; zwei Felder liessen zwei weitere zu, die
    /// niemand deuten koennte. Wer nur die Zahl braucht, nimmt
    /// [`Antriebsstand::position`].
    pub lage: Positionslage,
    /// Worauf er gerade zufaehrt, falls eine Zielfahrt laeuft.
    ///
    /// Die Oberflaeche zeigt daraus die zweite, schwaechere Marke: ein
    /// Rollladen faehrt zwanzig Sekunden, und ohne sie spraenge der Griff
    /// unter dem Finger zurueck.
    pub ziel: Option<Promille>,
    /// Was dieser Antrieb je aufwaerts bestromt wurde, seit der Dienst laeuft.
    ///
    /// Anders als `position` **keine Schaetzung, sondern gezaehlte Zeit** —
    /// und damit das, woraus die Kalibrierung eine Fahrdauer macht. Die
    /// Oberflaeche nimmt die Differenz zwischen dem Beginn einer Messfahrt und
    /// dem Augenblick, in dem der Nutzer den Stillstand meldet.
    pub bestromt_auf: Duration,
    /// Dasselbe abwaerts. Siehe [`Antriebsstand::bestromt_auf`].
    pub bestromt_ab: Duration,
    /// In welche Richtung dieser Antrieb gerade wirklich Strom fuehrt.
    /// `None` heisst Stillstand.
    ///
    /// Ebenfalls keine Schaetzung: bestromt, nicht befohlen. Die Bedien-Welt
    /// haelt beides fest — dass gefahren wurde und wohin —, denn eine
    /// gespeicherte Position aus einer Fahrt bekommt beim naechsten Start
    /// einen Zuschlag **in Fahrtrichtung**.
    ///
    /// Aus den beiden Bestromungszaehlern liesse sich das zwar ableiten, aber
    /// nur ueber die Differenz zweier Ablesungen. Ein Stand, der fuer sich
    /// gelesen werden kann, ist das ehrlichere Stueck Auskunft.
    pub richtung: Option<Fahrtrichtung>,
}

impl Antriebsstand {
    /// Ob dieser Antrieb gerade wirklich Strom fuehrt.
    pub fn faehrt(&self) -> bool {
        self.richtung.is_some()
    }

    /// Wo er steht. `None` heisst unbekannt — nicht null.
    ///
    /// Wer die Auskunft **anzeigt**, nimmt stattdessen `lage`: dort steht bei
    /// `None` auch, warum. Diese Abkuerzung ist fuer alles gedacht, das mit der
    /// Zahl rechnet und mit dem Grund nichts anfangen kann.
    pub fn position(&self) -> Option<Promille> {
        self.lage.position()
    }
}

impl Zustandsschnappschuss {
    /// Laufende Nummer. Steigt mit jeder Veroeffentlichung, also nur dann,
    /// wenn sich wirklich ein Wert geaendert hat.
    pub fn stand(&self) -> u64 {
        self.stand
    }

    /// `None` heisst: dieser Datenpunkt hat noch nie einen Wert gemeldet, oder
    /// es gibt ihn nicht. Kein Wert ist nicht dasselbe wie "aus".
    pub fn lesen(&self, id: &DatenpunktId) -> Option<Wert> {
        self.werte.get(id).copied()
    }

    pub fn alle(&self) -> impl Iterator<Item = (&DatenpunktId, &Wert)> {
        self.werte.iter()
    }

    pub fn anzahl(&self) -> usize {
        self.werte.len()
    }

    /// Der Stand eines Antriebs, ueber seine Nummer im Verzeichnis der
    /// Fahrpaare.
    ///
    /// **Nur innerhalb eines Augenblicks gueltig.** Wer die Nummer aufhebt und
    /// spaeter wieder fragt, bekommt womoeglich einen anderen Antrieb — siehe
    /// `antriebsnamen`. Ueber die Grenze dieser Schicht hinaus geht deshalb
    /// [`Zustandsschnappschuss::antrieb_von`].
    pub fn antrieb(&self, nummer: usize) -> Option<Antriebsstand> {
        self.antriebe.get(nummer).copied()
    }

    /// Der Stand des Antriebs, dessen Auf-Datenpunkt so heisst.
    ///
    /// Der Weg fuer alles, was einen Antrieb ueber die Zeit wiederfindet: der
    /// Name gehoert dem Geraet und ueberlebt jede Umkonfiguration, die ihn
    /// nicht selbst aendert.
    pub fn antrieb_von(&self, auf: &DatenpunktId) -> Option<Antriebsstand> {
        let nummer = self.antriebsnamen.iter().position(|name| name == auf)?;
        self.antriebe.get(nummer).copied()
    }

    pub fn antriebe(&self) -> &[Antriebsstand] {
        &self.antriebe
    }

    /// Die Namen der Antriebe, in derselben Reihenfolge wie [`Self::antriebe`].
    pub fn antriebsnamen(&self) -> &[DatenpunktId] {
        &self.antriebsnamen
    }

    /// Was sich gegenueber einem aelteren Stand geaendert hat.
    ///
    /// `None` als Wert heisst: der Datenpunkt ist weggefallen — etwa weil der
    /// Nutzer ihn umbenannt hat oder seine Klemme nicht mehr am Bus haengt.
    ///
    /// Laeuft in der **Bedien-Welt**, nicht im Takt. Genau dafuer ist der
    /// Zuschnitt gedacht: der Zyklus legt nur Staende hin, den Vergleich macht,
    /// wer die Aenderungen braucht.
    pub fn unterschied_zu(&self, vorher: &Self) -> Vec<(DatenpunktId, Option<Wert>)> {
        let mut aenderungen = Vec::new();

        for (id, wert) in &self.werte {
            if vorher.werte.get(id) != Some(wert) {
                aenderungen.push((id.clone(), Some(*wert)));
            }
        }
        for id in vorher.werte.keys() {
            if !self.werte.contains_key(id) {
                aenderungen.push((id.clone(), None));
            }
        }

        aenderungen
    }

    /// Befuellt diesen Schnappschuss neu — moeglichst ohne zu allokieren.
    ///
    /// Solange der Schluesselsatz derselbe ist (also zwischen zwei
    /// Umkonfigurationen: immer), werden nur Werte ueberschrieben. Erst wenn
    /// sich die Datenpunkte selbst geaendert haben, wird die Ablage neu
    /// aufgebaut.
    fn uebernehmen(
        &mut self,
        abbild: &Zustandsabbild,
        antriebe: &[Antriebsstand],
        namen: &Arc<Vec<DatenpunktId>>,
        stand: u64,
    ) {
        self.stand = stand;
        // Nur ein Zaehler: die Namen aendern sich erst mit den Fahrpaaren.
        if !Arc::ptr_eq(&self.antriebsnamen, namen) {
            self.antriebsnamen = Arc::clone(namen);
        }
        // `clear` + `extend` statt Zuweisung: die Kapazitaet bleibt erhalten,
        // und nach dem ersten Mal wird im Takt nicht mehr allokiert.
        self.antriebe.clear();
        self.antriebe.extend_from_slice(antriebe);

        let mut passt = self.werte.len() == abbild.anzahl();
        if passt {
            for (id, wert) in abbild.alle() {
                match self.werte.get_mut(id) {
                    Some(vorhanden) => *vorhanden = *wert,
                    None => {
                        passt = false;
                        break;
                    }
                }
            }
        }

        if !passt {
            self.werte.clear();
            for (id, wert) in abbild.alle() {
                self.werte.insert(id.clone(), *wert);
            }
        }
    }

    fn aus(
        abbild: &Zustandsabbild,
        antriebe: &[Antriebsstand],
        namen: &Arc<Vec<DatenpunktId>>,
        stand: u64,
    ) -> Self {
        let mut neu = Self::default();
        neu.uebernehmen(abbild, antriebe, namen, stand);
        neu
    }
}

/// Die Uebergabestelle. Die Bedien-Welt haelt einen `Arc` darauf.
#[derive(Debug, Default)]
pub struct Zustandsverteiler {
    aktuell: ArcSwap<Zustandsschnappschuss>,
}

impl Zustandsverteiler {
    /// Holt den aktuellen Stand.
    ///
    /// Wartefrei, und der Aufrufer darf danach beliebig lange brauchen: er
    /// haelt einen eigenen `Arc`, keine Sperre und keinen `Guard`. Der Zyklus
    /// ist laengst weiter.
    pub fn lesen(&self) -> Arc<Zustandsschnappschuss> {
        self.aktuell.load_full()
    }
}

/// Die Schreibseite. Besitzt allein der Buszyklus.
///
/// Nicht klonbar: es gibt genau einen Veroeffentlicher je Verteiler, und er
/// gehoert der Echtzeit-Welt.
#[derive(Debug)]
pub struct Veroeffentlicher {
    verteiler: Arc<Zustandsverteiler>,
    stand: u64,
    /// Der zuletzt abgeloeste Stand. Haelt ihn kein Leser mehr, wird sein
    /// Speicher wiederverwendet statt freigegeben.
    frei: Option<Arc<Zustandsschnappschuss>>,
    /// Die zuletzt veroeffentlichten Antriebsstaende.
    ///
    /// Nur dafuer da, eine Aenderung zu erkennen: waehrend einer Fahrt aendert
    /// sich am **Abbild** nichts — der Ausgang steht durchgehend an —, aber die
    /// Position wandert. Ohne diesen Vergleich fiele die Anzeige waehrend jeder
    /// Fahrt ein: der Balken stuende still und spraenge am Ende.
    letzte_antriebe: Vec<Antriebsstand>,
    /// Die zuletzt veroeffentlichten Namen — als Zeiger, nicht als Inhalt.
    ///
    /// Sie aendern sich nur mit den Fahrpaaren, und dann zaehlt das als
    /// Aenderung: die Staende koennen dabei dieselben Zahlen tragen und
    /// trotzdem anderen Antrieben gehoeren.
    letzte_namen: Arc<Vec<DatenpunktId>>,
    wiederverwendet: u64,
    neu_angelegt: u64,
}

impl Veroeffentlicher {
    /// Legt den aktuellen Stand hin, falls sich etwas geaendert hat.
    ///
    /// Tut nichts, wenn das Abbild unveraendert ist — der Normalfall in einem
    /// stillen Haus. Blockiert nie.
    /// `antriebe` sind die geschaetzten Positionen, je Fahrpaar. Sie wandern
    /// waehrend einer Fahrt, ohne dass sich am Abbild etwas aendert, und
    /// zaehlen deshalb als eigener Grund zu veroeffentlichen.
    ///
    /// Das kostet waehrend einer Fahrt ungefaehr einen Zeigertausch je
    /// Promilleschritt — bei zwanzig Sekunden Fahrdauer rund fuenfzig in der
    /// Sekunde, und genau so oft holt die Bedien-Welt ohnehin ab. In einem
    /// stillen Haus aendert sich keine Position, und es geschieht weiterhin
    /// gar nichts.
    /// `namen` benennt die Antriebe — je Fahrpaar sein Auf-Datenpunkt, in
    /// derselben Reihenfolge. Sie reisen mit, damit niemand einen Stand ueber
    /// seinen Listenplatz wiederfinden muss; siehe
    /// `Zustandsschnappschuss::antriebsnamen`.
    pub fn veroeffentlichen(
        &mut self,
        abbild: &mut Zustandsabbild,
        antriebe: &[Antriebsstand],
        namen: &Arc<Vec<DatenpunktId>>,
    ) {
        let namen_gleich = Arc::ptr_eq(&self.letzte_namen, namen);
        if !abbild.veraendert() && self.letzte_antriebe == antriebe && namen_gleich {
            return;
        }
        self.letzte_antriebe.clear();
        self.letzte_antriebe.extend_from_slice(antriebe);
        if !namen_gleich {
            self.letzte_namen = Arc::clone(namen);
        }

        self.stand = self.stand.wrapping_add(1);

        let neu = match self.frei.take() {
            // Kein Leser haelt den abgeloesten Stand mehr: neu befuellen statt
            // neu anlegen.
            Some(mut puffer) => match Arc::get_mut(&mut puffer) {
                Some(inhalt) => {
                    inhalt.uebernehmen(abbild, antriebe, namen, self.stand);
                    self.wiederverwendet = self.wiederverwendet.saturating_add(1);
                    puffer
                }
                // Doch noch jemand daran. Dann eben ein frischer — auch das
                // wartet auf niemanden.
                None => {
                    self.neu_angelegt = self.neu_angelegt.saturating_add(1);
                    Arc::new(Zustandsschnappschuss::aus(
                        abbild, antriebe, namen, self.stand,
                    ))
                }
            },
            None => {
                self.neu_angelegt = self.neu_angelegt.saturating_add(1);
                Arc::new(Zustandsschnappschuss::aus(
                    abbild, antriebe, namen, self.stand,
                ))
            }
        };

        self.frei = Some(self.verteiler.aktuell.swap(neu));
        abbild.veraenderung_bestaetigen();
    }

    /// Veroeffentlichungen, bei denen ein Puffer wiederverwendet wurde. Fuer
    /// Tests und Diagnose.
    pub fn wiederverwendet(&self) -> u64 {
        self.wiederverwendet
    }

    /// Veroeffentlichungen, die einen neuen Puffer anlegen mussten.
    pub fn neu_angelegt(&self) -> u64 {
        self.neu_angelegt
    }
}

/// Erzeugt Verteiler und Veroeffentlicher als Paar.
///
/// Aufzurufen beim Start in `ha-dienst`. Der Veroeffentlicher geht in den
/// Zyklus, der Verteiler in die Bedien-Welt.
pub fn verteilung_starten() -> (Arc<Zustandsverteiler>, Veroeffentlicher) {
    let verteiler = Arc::new(Zustandsverteiler::default());
    let veroeffentlicher = Veroeffentlicher {
        verteiler: Arc::clone(&verteiler),
        stand: 0,
        frei: None,
        letzte_antriebe: Vec::new(),
        letzte_namen: Arc::new(Vec::new()),
        wiederverwendet: 0,
        neu_angelegt: 0,
    };
    (verteiler, veroeffentlicher)
}

/// Betriebszahlen des Buszyklus, von aussen lesbar.
///
/// Der Zyklus schreibt sie in jedem Takt mit einzelnen Atomoperationen — kein
/// Schloss, keine Allokation. Die Diagnoseansicht liest sie, waehrend der
/// Zyklus laeuft.
///
/// Sie wohnen im Kern und nicht in `ha-laufzeit`, weil `ha-api` sie braucht und
/// die Laufzeit nach den Abhaengigkeitsregeln nicht kennen darf.
#[derive(Debug, Default)]
pub struct Betriebszaehler {
    takte: AtomicU64,
    verspaetete_takte: AtomicU64,
    laengste_taktluecke_us: AtomicU64,
    scans: AtomicU64,
    abgelehnte_befehle: AtomicU64,
}

impl Betriebszaehler {
    pub fn takt_gezaehlt(&self) {
        self.takte.fetch_add(1, Ordering::Relaxed);
    }

    pub fn verspaetung_gezaehlt(&self) {
        self.verspaetete_takte.fetch_add(1, Ordering::Relaxed);
    }

    /// Meldet den Abstand zwischen zwei Taktbeginnen. Gemerkt wird der
    /// groesste.
    ///
    /// Der Zaehler `verspaetete_takte` allein genuegt nicht: ein einzelner
    /// Aussetzer von 200 ms erhoeht ihn um eins und sieht damit aus wie eine
    /// Verspaetung um eine Mikrosekunde. Die groesste Luecke zeigt, wie nah die
    /// Anlage am Klemmen-Watchdog von rund 100 ms war.
    pub fn taktluecke_gemeldet(&self, luecke: Duration) {
        let mikrosekunden = u64::try_from(luecke.as_micros()).unwrap_or(u64::MAX);
        self.laengste_taktluecke_us
            .fetch_max(mikrosekunden, Ordering::Relaxed);
    }

    pub fn scan_gezaehlt(&self) {
        self.scans.fetch_add(1, Ordering::Relaxed);
    }

    /// Ein Befehl ist an einer Sicherheitsregel gescheitert.
    ///
    /// Gezaehlt und nicht hochgereicht: eine Ablehnung ist ein gewoehnlicher
    /// Vorgang, kein Grund, den Takt oder gar den Prozess zu beenden. Wer einen
    /// Rollladenausgang schalten will, bekommt ein Nein — das Haus laeuft
    /// weiter.
    ///
    /// Der **Grund** bleibt hier draussen: dieser Zaehler wohnt im Kern, und
    /// der kennt `ha-sicherheit` nicht. Sobald es strukturiertes Logging gibt
    /// (`docs/phasen.md`, Bekannte Luecken), gehoert er dorthin.
    pub fn befehl_abgelehnt(&self) {
        self.abgelehnte_befehle.fetch_add(1, Ordering::Relaxed);
    }

    pub fn takte(&self) -> u64 {
        self.takte.load(Ordering::Relaxed)
    }

    pub fn verspaetete_takte(&self) -> u64 {
        self.verspaetete_takte.load(Ordering::Relaxed)
    }

    pub fn laengste_taktluecke(&self) -> Duration {
        Duration::from_micros(self.laengste_taktluecke_us.load(Ordering::Relaxed))
    }

    pub fn scans(&self) -> u64 {
        self.scans.load(Ordering::Relaxed)
    }

    pub fn abgelehnte_befehle(&self) -> u64 {
        self.abgelehnte_befehle.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::zustandsabbild::kern_starten;

    /// Diese Tests pruefen den Puffer, nicht die Antriebe: ohne Antriebe gibt
    /// es auch keine Namen.
    ///
    /// **Immer derselbe `Arc`**, sonst saehe der Veroeffentlicher bei jedem
    /// Aufruf neue Namen und damit eine Aenderung — und die Tests, die gerade
    /// nachweisen, dass er ohne Aenderung nichts tut, waeren still entwertet.
    fn ohne_namen() -> Arc<Vec<DatenpunktId>> {
        static LEER: std::sync::OnceLock<Arc<Vec<DatenpunktId>>> = std::sync::OnceLock::new();
        Arc::clone(LEER.get_or_init(|| Arc::new(Vec::new())))
    }

    #[test]
    fn veroeffentlicht_nur_bei_echter_aenderung() {
        let (mut abbild, mut recht) = kern_starten();
        let (verteiler, mut veroeffentlicher) = verteilung_starten();
        let id = DatenpunktId::neu("licht.kueche");

        // Vor der ersten Veroeffentlichung: leerer Stand, kein Wert.
        assert_eq!(verteiler.lesen().stand(), 0);

        abbild.schreiben(&mut recht, &id, Wert::Digital(true));
        veroeffentlicher.veroeffentlichen(&mut abbild, &[], &ohne_namen());
        assert_eq!(verteiler.lesen().stand(), 1);
        assert_eq!(verteiler.lesen().lesen(&id), Some(Wert::Digital(true)));

        // Derselbe Wert noch einmal geschrieben: keine Aenderung, keine
        // Veroeffentlichung. Genau das haelt den stillen Zyklus ruhig.
        abbild.schreiben(&mut recht, &id, Wert::Digital(true));
        veroeffentlicher.veroeffentlichen(&mut abbild, &[], &ohne_namen());
        assert_eq!(verteiler.lesen().stand(), 1);

        abbild.schreiben(&mut recht, &id, Wert::Digital(false));
        veroeffentlicher.veroeffentlichen(&mut abbild, &[], &ohne_namen());
        assert_eq!(verteiler.lesen().stand(), 2);
    }

    /// Der Kern der Zusage: ein festgehaltener Stand aendert sich nicht mehr,
    /// und das Veroeffentlichen laeuft trotzdem durch.
    #[test]
    fn festgehaltener_stand_bleibt_stehen_und_haelt_niemanden_auf() {
        let (mut abbild, mut recht) = kern_starten();
        let (verteiler, mut veroeffentlicher) = verteilung_starten();
        let id = DatenpunktId::neu("licht.kueche");

        abbild.schreiben(&mut recht, &id, Wert::Digital(true));
        veroeffentlicher.veroeffentlichen(&mut abbild, &[], &ohne_namen());

        // Ein langsamer Leser haelt seinen Stand fest ...
        let festgehalten = verteiler.lesen();

        // ... waehrend die Echtzeit-Welt weiterlaeuft.
        for _ in 0..100 {
            abbild.schreiben(&mut recht, &id, Wert::Digital(false));
            veroeffentlicher.veroeffentlichen(&mut abbild, &[], &ohne_namen());
            abbild.schreiben(&mut recht, &id, Wert::Digital(true));
            veroeffentlicher.veroeffentlichen(&mut abbild, &[], &ohne_namen());
        }

        assert_eq!(festgehalten.lesen(&id), Some(Wert::Digital(true)));
        assert_eq!(festgehalten.stand(), 1);
        assert_eq!(verteiler.lesen().stand(), 201);
    }

    /// Ohne Leser wird der abgeloeste Puffer wiederverwendet — der Takt
    /// allokiert nicht.
    #[test]
    fn puffer_wird_wiederverwendet() {
        let (mut abbild, mut recht) = kern_starten();
        let (_verteiler, mut veroeffentlicher) = verteilung_starten();
        let id = DatenpunktId::neu("licht.kueche");

        for lauf in 0..20 {
            abbild.schreiben(&mut recht, &id, Wert::Digital(lauf % 2 == 0));
            veroeffentlicher.veroeffentlichen(&mut abbild, &[], &ohne_namen());
        }

        // Nur die erste Veroeffentlichung muss anlegen: ab da gibt es einen
        // abgeloesten Puffer, den kein Leser mehr haelt.
        assert_eq!(veroeffentlicher.neu_angelegt(), 1);
        assert_eq!(veroeffentlicher.wiederverwendet(), 19);
    }

    #[test]
    fn unterschied_meldet_auch_weggefallene_datenpunkte() {
        let (mut abbild, mut recht) = kern_starten();
        let (verteiler, mut veroeffentlicher) = verteilung_starten();
        let alt = DatenpunktId::neu("mock.p2.k1");
        let neu = DatenpunktId::neu("licht.kueche");

        abbild.schreiben(&mut recht, &alt, Wert::Digital(true));
        veroeffentlicher.veroeffentlichen(&mut abbild, &[], &ohne_namen());
        let vorher = verteiler.lesen();

        // Umbenannt: der alte Datenpunkt faellt weg, der neue kommt.
        abbild.behalten(&mut recht, |id| id != &alt);
        abbild.schreiben(&mut recht, &neu, Wert::Digital(false));
        veroeffentlicher.veroeffentlichen(&mut abbild, &[], &ohne_namen());

        let mut unterschied = verteiler.lesen().unterschied_zu(&vorher);
        unterschied.sort_by(|links, rechts| links.0.cmp(&rechts.0));
        assert_eq!(
            unterschied,
            vec![(neu, Some(Wert::Digital(false))), (alt, None)]
        );
    }

    #[test]
    fn laengste_taktluecke_merkt_sich_den_groessten_wert() {
        let zaehler = Betriebszaehler::default();

        zaehler.taktluecke_gemeldet(Duration::from_millis(5));
        zaehler.taktluecke_gemeldet(Duration::from_millis(42));
        zaehler.taktluecke_gemeldet(Duration::from_millis(6));

        assert_eq!(zaehler.laengste_taktluecke(), Duration::from_millis(42));
    }
}
