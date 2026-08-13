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
use std::time::{Duration, Instant};

use crate::befehl::{Befehl, Fahrt, Fahrtrichtung, Hoechstdauer};
use crate::datenpunkt::{DatenpunktId, Wert};
use crate::zustandsabbild::Zustandsabbild;

/// Bis hierhin gilt ein Druck als Tipper.
///
/// Dieselbe Zahl wie `ANTIPPGRENZE` in `web/oberflaeche/js/halten.js`, und das
/// ist der ganze Grund: dieselbe Geste soll sich an der Wand anfuehlen wie am
/// Panel. Wer sie hier aendert, aendert sie dort mit.
pub const ANTIPPGRENZE: Duration = Duration::from_millis(250);

/// Wie oft ein gehaltener Fahrbefehl nachgeschickt wird.
///
/// Ein getasteter Befehl gilt 300 ms (`TOTMANNFRIST` in `ha-sicherheit`), also
/// liegen hier drei Nachschuebe je Frist. Am Panel sind es 200 ms; hier darf es
/// enger sein, weil ein Nachschub nichts kostet — und es soll enger sein, weil
/// die Auswertung bei fehlgeschlagenen Takten aussetzt (siehe `Busregeln`) und
/// ein ausgelassener Nachschub den Antrieb sonst mitten im Halten anhielte.
const NACHSCHUBTAKT: Duration = Duration::from_millis(100);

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

/// Ein Eingang faehrt einen Antrieb in eine Richtung.
///
/// # Warum das nicht dieselbe Zeile ist wie oben
///
/// Ein Fahrausgang wird gefahren und nicht geschaltet — die Sicherheitsschicht
/// weist ein `Schalten` darauf ab, und der Stimmigkeitstrichter laesst eine
/// gewoehnliche [`Verknuepfung`] darauf gar nicht erst entstehen. Verknuepft
/// wird deshalb nicht Kanal auf Kanal, sondern Eingang auf **Geraet**, mit
/// Richtung, und was entsteht, ist ein [`Befehl::Fahren`].
///
/// `antrieb` benennt das **Paar**, nicht den Kanal der Richtung: `Fahren` nimmt
/// jeden der beiden Datenpunkte eines Paares als Kennung an, und welcher davon
/// Strom bekommt, sagt `richtung`. Die Bedien-Welt setzt hier den Datenpunkt
/// ein, den sie beim Bauen des Fahrpaares ohnehin nachschlaegt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Antriebsverknuepfung {
    pub eingang: DatenpunktId,
    pub antrieb: DatenpunktId,
    pub richtung: Fahrtrichtung,
}

/// Wo eine Geste an einem Wandtaster gerade steht.
///
/// # Warum es ueberhaupt einen Zustand braucht
///
/// Ein zweigeteilter Taster hat keine Stop-Taste, und ob ein Druck ein Tipper
/// oder ein Halten war, steht erst beim **Loslassen** fest. Genau diese Lage
/// hat das Panel auch: `pointerdown` sagt nicht, was gemeint ist. Aufgeloest
/// wird sie dort wie hier, indem sofort der getastete Befehl geht — der Antrieb
/// laeuft ohne Verzoegerung an, begrenzt auf die Totmannfrist — und das Ende
/// der Geste nachtraeglich entscheidet, was es war.
///
/// Die zweite Flanke ist damit kein Problem, sondern die Loesung: sie **ist**
/// das `pointerup`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Geste {
    /// Keine Taste gedrueckt — oder eine, deren Druck schon abgehandelt ist.
    Ruht,
    /// Gedrueckt, und der Antrieb stand: es wird gefahren, solange die Taste
    /// liegt.
    Faehrt {
        /// Wann gedrueckt wurde. Daran entscheidet sich beim Loslassen, ob es
        /// ein Tipper war.
        seit: Instant,
        /// Wann der letzte Nachschub ging.
        nachschub: Instant,
    },
    /// Gedrueckt, aber der Antrieb fuhr: der Druck war ein Halt und ist damit
    /// erledigt.
    ///
    /// Wer die Taste danach weiter haelt, bekommt nichts — kein Nachschub, kein
    /// Anfahren. Die Alternative waere ein Antrieb, der nach einem Viertel
    /// Sekunde wieder anlaeuft, obwohl der Nutzer ihn gerade angehalten hat.
    Verbraucht,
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
    /// Die Wandtaster auf Antrieben.
    ///
    /// Sie teilen sich das `gedaechtnis` mit den Schaltverknuepfungen: derselbe
    /// Eingang darf ein Licht schalten und einen Rollladen fahren, und die
    /// Flanke gehoert dem Eingang, nicht der Zeile.
    antriebe: Vec<Antriebsverknuepfung>,
    /// Je Antriebsverknuepfung eine Geste, in der Reihenfolge von `antriebe`.
    ///
    /// Als `Vec` und nicht als Karte, und einmal beim Bauen angelegt: im Takt
    /// wird darin nur gelesen und ueberschrieben, nie eingefuegt.
    gesten: Vec<Geste>,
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
    ///
    /// Fuer die Wandtaster gilt dasselbe, und es heisst dort: **Konfigurieren
    /// faehrt nie einen Rollladen.** Jede Geste faengt bei [`Geste::Ruht`] an;
    /// eine Taste, die waehrend des Speicherns gedrueckt war, faehrt erst
    /// wieder, nachdem sie losgelassen und neu gedrueckt wurde.
    pub fn neu(eintraege: Vec<Verknuepfung>, antriebe: Vec<Antriebsverknuepfung>) -> Self {
        let gedaechtnis = eintraege
            .iter()
            .map(|verknuepfung| verknuepfung.eingang.clone())
            .chain(antriebe.iter().map(|taster| taster.eingang.clone()))
            .map(|eingang| (eingang, Uebergang::default()))
            .collect();
        let gesten = vec![Geste::Ruht; antriebe.len()];
        Self {
            eintraege,
            gedaechtnis,
            antriebe,
            gesten,
        }
    }

    pub fn anzahl(&self) -> usize {
        self.eintraege.len()
    }

    pub fn alle(&self) -> impl Iterator<Item = &Verknuepfung> {
        self.eintraege.iter()
    }

    pub fn antriebe_anzahl(&self) -> usize {
        self.antriebe.len()
    }

    pub fn antriebe(&self) -> impl Iterator<Item = &Antriebsverknuepfung> {
        self.antriebe.iter()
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
    ///
    /// # Wie ein Wandtaster einen Antrieb bedient
    ///
    /// Dieselbe Choreografie wie am Panel, siehe [`Geste`], nur mit anderen
    /// Ereignisquellen:
    ///
    /// | | Panel | Wandtaster |
    /// |---|---|---|
    /// | Anfang | `pointerdown` | steigende Flanke |
    /// | Nachschub | alle 200 ms, solange der Finger liegt | alle 100 ms, solange der Eingang `true` meldet |
    /// | kurzes Ende | `pointerup` unter der Antippgrenze | fallende Flanke unter der Antippgrenze |
    /// | langes Ende | `pointerup` darueber | fallende Flanke darueber |
    /// | Ende ohne Ereignis | Tab weg, Netz weg | Klemme weg, Bus gestoert |
    ///
    /// Die Beweislage ist am Eingang sogar besser als am Panel. Dort muss
    /// `nachschubErlaubt` fuenf Dinge positiv nachweisen, weil das Loslassen
    /// ueber einen Browser nie ankommen kann. Hier ist der Nachweis der Wert
    /// selbst, in jedem Takt frisch: `Digital(true)` heisst „die Taste ist
    /// gedrueckt", und **unbekannt ist bereits nicht `true`**.
    ///
    /// Genau darum werden drei Faelle unterschieden und nicht zwei:
    ///
    /// - `Digital(false)` ist ein **beobachtetes Loslassen** und entscheidet
    ///   zwischen Tipper und Halt-Ende.
    /// - **Unbekannt** ist kein Loslassen. Die Geste verfaellt, es wird
    ///   *nichts* gesendet, und der Antrieb steht ueber die Totmannfrist von
    ///   selbst. Ein durchfahrender Befehl an dieser Stelle waere eine Fahrt
    ///   bis zur Endlage, die niemand befohlen hat.
    /// - Jeder andere Wert — kaeme spaeter einmal ein Analogwert an einem
    ///   Eingang an — faellt auf dieselbe sichere Seite wie unbekannt.
    ///
    /// # Woher `faehrt` kommt und warum es hereingereicht wird
    ///
    /// „Antippen waehrend der Fahrt stoppt" braucht eine Auskunft, die allein
    /// die Sicherheitsschicht hat. Sie kommt als Frage mit `bool` als Antwort
    /// herein, wie `ausgeben` als Weg hinaus: dieses Crate lernt dadurch keine
    /// Sicherheitsschicht kennen.
    ///
    /// Gelesen wird sie in **diesem** Takt, angewendet wird der Befehl im
    /// naechsten — die Auskunft ist 5 ms alt. Das ist bewusst nicht wie bei
    /// [`Befehl::Umschalten`] geloest, wo die Aufloesung deshalb in der
    /// Sicherheitsschicht steht: dort war die Falschheit systematisch, hier ist
    /// sie das Zusammentreffen zweier Ereignisse im selben 5-ms-Fenster, und
    /// beide Ausgaenge sind vertretbar. Vor allem aber haengt der **Rest der
    /// Geste** an der Entscheidung: entschiede die Sicherheitsschicht still auf
    /// Halt, liefe der Nachschub weiter und der Antrieb nach dem Stoppen wieder
    /// an. Sie muesste dafuer die ganze Geste fuehren — sie erzwingt Grenzen,
    /// sie steuert nicht.
    ///
    /// Gefragt wird nach dem **Antrieb**, nicht nach dem Taster: ein Wandtaster
    /// stoppt auch eine Fahrt, die am Panel begonnen hat.
    pub fn auswerten(
        &mut self,
        abbild: &Zustandsabbild,
        jetzt: Instant,
        faehrt: impl Fn(&DatenpunktId) -> bool,
        mut ausgeben: impl FnMut(Befehl),
    ) {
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

        for (taster, geste) in self.antriebe.iter().zip(&mut self.gesten) {
            let uebergang = self
                .gedaechtnis
                .get(&taster.eingang)
                .copied()
                .unwrap_or_default();
            // Alles andere als ein gemeldetes „an" gilt als nicht gedrueckt.
            let gedrueckt = uebergang.jetzt == Some(Wert::Digital(true));
            // Ein beobachtetes Loslassen — und nur das. Unbekannt ist es nicht.
            let losgelassen = uebergang.jetzt == Some(Wert::Digital(false));
            // Dieselbe Regel wie bei den Schaltverknuepfungen: eine Flanke
            // braucht zwei bekannte Werte. Sonst faehre jeder Neustart und jede
            // Rueckkehr des Busses jeden Rollladen an, dessen Taster gerade
            // klemmt.
            let steigend = gedrueckt && uebergang.vorher == Some(Wert::Digital(false));

            let mut fahren = |fahrt: Fahrt, dauer: Hoechstdauer| {
                ausgeben(Befehl::Fahren {
                    datenpunkt: taster.antrieb.clone(),
                    fahrt,
                    dauer,
                });
            };

            match *geste {
                Geste::Ruht => {
                    if !steigend {
                        continue;
                    }
                    if faehrt(&taster.antrieb) {
                        // Der Antrieb faehrt: dieser Druck ist ein Halt, egal
                        // welche der beiden Tasten es war.
                        fahren(Fahrt::Halt, Hoechstdauer::Voll);
                        *geste = Geste::Verbraucht;
                    } else {
                        // Der Antrieb steht: losfahren, aber nur auf
                        // Totmannfrist. Ob daraus ein Tipper oder ein Halten
                        // wird, entscheidet erst das Loslassen.
                        fahren(taster.richtung.into(), Hoechstdauer::Getastet);
                        *geste = Geste::Faehrt {
                            seit: jetzt,
                            nachschub: jetzt,
                        };
                    }
                }
                Geste::Faehrt { seit, nachschub } => {
                    if gedrueckt {
                        if jetzt.duration_since(nachschub) >= NACHSCHUBTAKT {
                            fahren(taster.richtung.into(), Hoechstdauer::Getastet);
                            *geste = Geste::Faehrt {
                                seit,
                                nachschub: jetzt,
                            };
                        }
                    } else if losgelassen {
                        // Kurz: es war ein Tipper, und der durchfahrende Befehl
                        // loest den getasteten ab — die Sicherheitsschicht
                        // behandelt das als dieselbe Fahrt und faengt die
                        // Laufzeitbegrenzung nicht neu an.
                        if jetzt.duration_since(seit) < ANTIPPGRENZE {
                            fahren(taster.richtung.into(), Hoechstdauer::Voll);
                        } else {
                            fahren(Fahrt::Halt, Hoechstdauer::Voll);
                        }
                        *geste = Geste::Ruht;
                    } else {
                        // Unbekannt. Kein Loslassen, also kein Befehl: der
                        // ausbleibende Nachschub haelt den Antrieb an.
                        *geste = Geste::Ruht;
                    }
                }
                Geste::Verbraucht => {
                    if !gedrueckt {
                        *geste = Geste::Ruht;
                    }
                }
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
        /// Die Gegenwart. Der Zyklus misst sie einmal je Takt und reicht sie
        /// herein; hier stellt der Test sie.
        jetzt: Instant,
        /// Was die Sicherheitsschicht auf die Frage „faehrt der Antrieb?"
        /// antwortet.
        faehrt: bool,
    }

    impl Anlage {
        fn neu() -> Self {
            let (abbild, recht) = kern_starten();
            Self {
                abbild,
                recht,
                jetzt: Instant::now(),
                faehrt: false,
            }
        }

        /// Zeit vergeht, ohne dass etwas gemeldet wird.
        fn warten(&mut self, ms: u64) {
            self.jetzt += Duration::from_millis(ms);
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
            verknuepfungen.auswerten(
                &self.abbild,
                self.jetzt,
                |_| self.faehrt,
                |befehl| befehle.push(befehl),
            );
            befehle
        }

        /// Ein Takt, nachdem `ms` vergangen sind.
        fn takt_nach(&mut self, ms: u64, verknuepfungen: &mut Verknuepfungen) -> Vec<Befehl> {
            self.warten(ms);
            self.takt(verknuepfungen)
        }
    }

    fn umschalten(ausgang: &str) -> Befehl {
        Befehl::Umschalten {
            datenpunkt: DatenpunktId::neu(ausgang),
        }
    }

    fn eine(eingang: &str, ausgang: &str, art: Eingangsart) -> Verknuepfungen {
        Verknuepfungen::neu(
            vec![Verknuepfung {
                eingang: DatenpunktId::neu(eingang),
                ausgang: DatenpunktId::neu(ausgang),
                art,
            }],
            Vec::new(),
        )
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
        let mut verknuepfungen = Verknuepfungen::neu(
            vec![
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
            ],
            Vec::new(),
        );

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
        let mut verknuepfungen = Verknuepfungen::neu(
            vec![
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
            ],
            Vec::new(),
        );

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
        let mut verknuepfungen = Verknuepfungen::neu(
            vec![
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
            ],
            Vec::new(),
        );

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
        assert_eq!(leer.antriebe_anzahl(), 0);
        assert_eq!(anlage.takt(&mut leer), vec![]);
    }

    // ----- Wandtaster auf Antrieben ----------------------------------------

    const TASTE_AB: &str = "taster.wz.ab";
    const TASTE_AUF: &str = "taster.wz.auf";
    const ROLLLADEN: &str = "rollladen.wz.auf";

    fn ein_taster(eingang: &str, richtung: Fahrtrichtung) -> Verknuepfungen {
        Verknuepfungen::neu(
            Vec::new(),
            vec![Antriebsverknuepfung {
                eingang: DatenpunktId::neu(eingang),
                antrieb: DatenpunktId::neu(ROLLLADEN),
                richtung,
            }],
        )
    }

    fn fahren(fahrt: Fahrt, dauer: Hoechstdauer) -> Befehl {
        Befehl::Fahren {
            datenpunkt: DatenpunktId::neu(ROLLLADEN),
            fahrt,
            dauer,
        }
    }

    /// Der Alltagsfall: kurz antippen faehrt bis in die Endlage.
    ///
    /// Beim Druecken geht der **getastete** Befehl — was gemeint war, weiss zu
    /// diesem Zeitpunkt niemand. Erst das Loslassen entscheidet, und weil es
    /// schnell kam, loest der durchfahrende Befehl den getasteten ab.
    #[test]
    fn ein_tipper_faehrt_bis_zur_endlage() {
        let mut anlage = Anlage::neu();
        let mut taster = ein_taster(TASTE_AB, Fahrtrichtung::Ab);

        anlage.melden(TASTE_AB, false);
        assert_eq!(anlage.takt(&mut taster), vec![]);

        anlage.melden(TASTE_AB, true);
        assert_eq!(
            anlage.takt(&mut taster),
            vec![fahren(Fahrt::Ab, Hoechstdauer::Getastet)],
            "beim Druecken darf nur getastet gefahren werden"
        );

        anlage.warten(120);
        anlage.melden(TASTE_AB, false);
        assert_eq!(
            anlage.takt(&mut taster),
            vec![fahren(Fahrt::Ab, Hoechstdauer::Voll)]
        );

        // Die Geste ist zu Ende: kein Nachschub mehr.
        assert_eq!(anlage.takt_nach(200, &mut taster), vec![]);
    }

    /// Gedrueckthalten faehrt, solange gehalten wird — das Totmannprinzip.
    ///
    /// Der Nachschub ist dabei die Sicherheitsfunktion: er haelt die Fahrt am
    /// Leben, und sein **Ausbleiben** beendet sie.
    #[test]
    fn gedrueckthalten_schickt_nach_und_endet_mit_einem_halt() {
        let mut anlage = Anlage::neu();
        let mut taster = ein_taster(TASTE_AUF, Fahrtrichtung::Auf);

        anlage.melden(TASTE_AUF, false);
        assert_eq!(anlage.takt(&mut taster), vec![]);

        anlage.melden(TASTE_AUF, true);
        assert_eq!(
            anlage.takt(&mut taster),
            vec![fahren(Fahrt::Auf, Hoechstdauer::Getastet)]
        );

        // Vor dem Nachschubtakt kostet ein Takt nichts.
        assert_eq!(anlage.takt_nach(50, &mut taster), vec![]);
        assert_eq!(
            anlage.takt_nach(60, &mut taster),
            vec![fahren(Fahrt::Auf, Hoechstdauer::Getastet)],
            "nach 110 ms war ein Nachschub faellig"
        );

        // Ueber der Antippgrenze losgelassen: ein Halt, keine volle Fahrt.
        anlage.warten(400);
        anlage.melden(TASTE_AUF, false);
        assert_eq!(
            anlage.takt(&mut taster),
            vec![fahren(Fahrt::Halt, Hoechstdauer::Voll)]
        );
    }

    /// Zweigeteilte Taster haben keine Stop-Taste: waehrend der Fahrt haelt
    /// jede der beiden Tasten an.
    #[test]
    fn antippen_waehrend_der_fahrt_stoppt() {
        for taste in [TASTE_AB, TASTE_AUF] {
            let mut anlage = Anlage::neu();
            let mut taster = ein_taster(taste, Fahrtrichtung::Ab);

            anlage.melden(taste, false);
            assert_eq!(anlage.takt(&mut taster), vec![]);

            // Der Antrieb faehrt — gleich, wer ihn gestartet hat.
            anlage.faehrt = true;
            anlage.melden(taste, true);
            assert_eq!(
                anlage.takt(&mut taster),
                vec![fahren(Fahrt::Halt, Hoechstdauer::Voll)],
                "{taste}: der Druck haette anhalten muessen"
            );

            // Der Druck ist damit erledigt: weiter halten faehrt nicht an.
            anlage.faehrt = false;
            assert_eq!(anlage.takt_nach(150, &mut taster), vec![]);
            assert_eq!(anlage.takt_nach(150, &mut taster), vec![]);

            // Auch das Loslassen erzeugt nichts mehr — sonst faehre der eben
            // angehaltene Antrieb bis zur Endlage weiter.
            anlage.melden(taste, false);
            assert_eq!(anlage.takt(&mut taster), vec![]);

            // Der naechste Druck faehrt wieder.
            anlage.melden(taste, true);
            assert_eq!(
                anlage.takt(&mut taster),
                vec![fahren(Fahrt::Ab, Hoechstdauer::Getastet)]
            );
        }
    }

    /// Ein Eingang, dessen Wert verschwindet, ist **kein** Loslassen: die
    /// Klemme ist ausgebaut, der Bus gestoert. Es darf nichts gesendet werden —
    /// weder ein Halt noch eine volle Fahrt. Der ausbleibende Nachschub haelt
    /// den Antrieb an, so wie ein zugeklapptes Panel es tut.
    #[test]
    fn ein_verschwundener_eingang_ist_kein_loslassen() {
        let mut anlage = Anlage::neu();
        let mut taster = ein_taster(TASTE_AB, Fahrtrichtung::Ab);

        anlage.melden(TASTE_AB, false);
        anlage.takt(&mut taster);
        anlage.melden(TASTE_AB, true);
        assert_eq!(
            anlage.takt(&mut taster),
            vec![fahren(Fahrt::Ab, Hoechstdauer::Getastet)]
        );

        anlage.warten(50);
        anlage.bus_verloren();
        assert_eq!(
            anlage.takt(&mut taster),
            vec![],
            "ein verschwundener Eingang wurde als Antippen gewertet"
        );

        // Der Bus ist zurueck, die Taste liegt noch immer — das ist keine
        // beobachtete Flanke, sondern ein Anfangsstand. Es faehrt nichts an.
        anlage.melden(TASTE_AB, true);
        assert_eq!(anlage.takt(&mut taster), vec![]);
        assert_eq!(anlage.takt_nach(200, &mut taster), vec![]);

        // Erst Loslassen und neu Druecken faehrt wieder.
        anlage.melden(TASTE_AB, false);
        assert_eq!(anlage.takt(&mut taster), vec![]);
        anlage.melden(TASTE_AB, true);
        assert_eq!(
            anlage.takt(&mut taster),
            vec![fahren(Fahrt::Ab, Hoechstdauer::Getastet)]
        );
    }

    /// Sicherheitsregel 4 fuer die Wandtaster: der erste gelesene Wert ist eine
    /// Feststellung. Sonst faehre jeder Neustart jeden Rollladen an, dessen
    /// Taster gerade klemmt.
    #[test]
    fn der_erste_gelesene_wert_faehrt_nichts() {
        let mut anlage = Anlage::neu();
        let mut taster = ein_taster(TASTE_AB, Fahrtrichtung::Ab);

        anlage.melden(TASTE_AB, true);
        assert_eq!(anlage.takt(&mut taster), vec![]);
        assert_eq!(anlage.takt_nach(200, &mut taster), vec![]);
    }

    /// Konfigurieren faehrt nie einen Rollladen — dieselbe Zusage wie
    /// „Konfigurieren schaltet nie ein Licht".
    #[test]
    fn eine_neue_konfiguration_faehrt_nichts() {
        let mut anlage = Anlage::neu();
        let mut taster = ein_taster(TASTE_AB, Fahrtrichtung::Ab);

        anlage.melden(TASTE_AB, false);
        anlage.takt(&mut taster);
        anlage.melden(TASTE_AB, true);
        assert_eq!(
            anlage.takt(&mut taster),
            vec![fahren(Fahrt::Ab, Hoechstdauer::Getastet)]
        );

        // So kommt ein neuer Stand aus der Bedien-Welt, waehrend die Taste
        // liegt. Die Geste faengt bei „ruht" an.
        let mut neue = ein_taster(TASTE_AB, Fahrtrichtung::Ab);
        assert_eq!(anlage.takt(&mut neue), vec![]);
        assert_eq!(anlage.takt_nach(200, &mut neue), vec![]);
    }

    /// Derselbe Eingang darf ein Licht schalten und einen Rollladen fahren. Das
    /// Gedaechtnis gehoert dem Eingang, nicht der Zeile — sonst braeuchte die
    /// erste Verknuepfung die Flanke auf.
    #[test]
    fn ein_eingang_traegt_beide_arten() {
        let mut anlage = Anlage::neu();
        let mut beides = Verknuepfungen::neu(
            vec![Verknuepfung {
                eingang: DatenpunktId::neu(TASTE_AB),
                ausgang: DatenpunktId::neu(LICHT),
                art: Eingangsart::Taster,
            }],
            vec![Antriebsverknuepfung {
                eingang: DatenpunktId::neu(TASTE_AB),
                antrieb: DatenpunktId::neu(ROLLLADEN),
                richtung: Fahrtrichtung::Ab,
            }],
        );

        anlage.melden(TASTE_AB, false);
        assert_eq!(anlage.takt(&mut beides), vec![]);

        anlage.melden(TASTE_AB, true);
        assert_eq!(
            anlage.takt(&mut beides),
            vec![umschalten(LICHT), fahren(Fahrt::Ab, Hoechstdauer::Getastet)]
        );
    }

    #[test]
    fn richtungen_ueberstehen_die_datenbank() {
        for richtung in [Fahrtrichtung::Auf, Fahrtrichtung::Ab] {
            assert_eq!(Fahrtrichtung::aus_text(richtung.als_text()), Some(richtung));
        }
        assert_eq!(Fahrtrichtung::aus_text("halt"), None);
    }
}
