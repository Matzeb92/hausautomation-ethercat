//! Das Trait, gegen das jeder Quellen-Adapter implementiert wird.
//!
//! Das Trait wohnt im Kern, die Implementierungen liegen in `ha-quellen`.
//! Dadurch zeigt die Abhaengigkeit von der Quelle zum Kern und nicht umgekehrt:
//! der Kern kennt EtherCAT nicht und muss fuer eine neue Quelle nicht angefasst
//! werden.

use std::error::Error;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use arc_swap::ArcSwapOption;

use crate::datenpunkt::{Kanaladresse, Leserichtung, QuellenId, Wert};

/// Was der Scan ueber eine gefundene Klemme berichtet.
///
/// Reine Anzeigedaten fuer die Diagnoseansicht. Der Kern wertet nichts davon
/// aus — er weiss nicht, was ein "EL2008" ist, und soll es nicht wissen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Klemmenangabe {
    /// Stellung im Strang, wie sie der Nutzer im Schaltschrank abzaehlt.
    pub position: u16,
    pub hersteller: String,
    pub typ: String,
    pub revision: u32,
}

/// Was fuer eine Art Wert ein Kanal fuehrt.
///
/// # Warum der Kern das wissen muss
///
/// Er deutet weiterhin keine [`Kanaladresse`] und kennt keine Klemme. Aber
/// welche Art Wert an einem Kanal haengt, entscheidet, was mit ihm ueberhaupt
/// geschehen darf: ein Analogausgang braucht Grenzwerte, bevor er einen Wert
/// annimmt (Sicherheitsregel 5), und ein `Schalten` mit `true` gehoert nicht
/// auf ihn. Diese Auskunft kommt vom Scan, wird in der Konfiguration
/// festgehalten und ist die Grundlage dafuer, dass die Oberflaeche gar nicht
/// erst anbietet, was die Sicherheitsschicht abweisen wuerde.
///
/// Kein `#[non_exhaustive]`: eine dritte Art muss ueberall dort einen
/// Uebersetzungsfehler ausloesen, wo ueber Kanaele entschieden wird.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kanalart {
    /// Ein Bit: Taster, Relais.
    Digital,
    /// Ein stufenloser Wert in Tausendsteln seiner Einheit.
    Analog {
        /// Einheit zur Anzeige: `"°C"`, `"%"`. Reine Beschriftung — der Kern
        /// rechnet damit nichts, genau wie er mit [`Klemmenangabe::typ`] nichts
        /// rechnet.
        einheit: String,
    },
}

/// Ein beim Scan gefundener Kanal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kanalfund {
    pub adresse: Kanaladresse,
    pub richtung: Leserichtung,
    /// Ob der Kanal ein Bit fuehrt oder einen stufenlosen Wert.
    pub art: Kanalart,
    /// Klemme, an der der Kanal sitzt.
    pub klemme: Klemmenangabe,
    /// Nummer des Kanals innerhalb seiner Klemme, ab 1 — so, wie sie auf der
    /// Klemme aufgedruckt ist. Nur zur Anzeige; die Bitrechnung im Adapter
    /// bleibt davon unberuehrt.
    pub kanal: u16,
}

/// Wie gut der Scan ein Geraet am Strang einordnen konnte.
///
/// # Warum das drei Faelle sind und nicht zwei
///
/// Weil sie im Schaltschrank zu verschiedenen Handgriffen fuehren. Ein Geraet
/// **ohne Treiber** ist der Anlage schlicht unbekannt — da hilft nur ein neuer
/// Treiber. Ein Geraet, dessen **Prozessabbild nicht passt**, hat einen
/// Treiber, aber der stimmt nicht mit dem ueberein, was das Geraet meldet:
/// dann steckt eine andere Klemme im Strang, als die Kennung behauptet, oder
/// der Treiber ist falsch. Beides als „nicht erkannt" zu melden hiesse, den
/// Nutzer raten zu lassen, welcher der beiden Faelle vorliegt — und die beiden
/// verlangen Verschiedenes.
///
/// Kein `#[non_exhaustive]`: eine neue Variante muss ueberall dort einen
/// Uebersetzungsfehler ausloesen, wo ueber die Erkennung entschieden wird.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Erkennung {
    /// Treiber vorhanden, Prozessabbild stimmt. Die Kanaele sind nutzbar.
    Erkannt,
    /// Kein Treiber fuer diese Kennung. Das Geraet laeuft ohne Kanaele mit und
    /// haelt dabei seine Position besetzt.
    KeinTreiber,
    /// Treiber vorhanden, aber das gemeldete Prozessabbild passt nicht zu dem,
    /// was er angibt. Der Bus ist die Wahrheit — dann lieber keine Kanaele als
    /// falsch zugeordnete Bits.
    AbbildPasstNicht,
}

/// Ein Geraet am Strang, wie der Scan es vorgefunden hat.
///
/// # Warum das neben [`Kanalfund`] steht und nicht darin
///
/// Weil nicht jedes Geraet Kanaele hat. Koppler (EK1100) und Abzweige (EK1122)
/// haben keine Prozessdaten und tauchen deshalb in keinem `Kanalfund` auf. Fuer
/// die Konfiguration ist das richtig — an ihnen gibt es nichts zu benennen und
/// nichts zu schalten. Die Diagnose soll den Strang aber so zeigen, wie er im
/// Schaltschrank steht: lueckenlos, mit jedem Geraet an seiner Position. Fehlt
/// der Koppler dort, stimmt das Bild nicht mit dem ueberein, was der Nutzer vor
/// sich sieht, und eine ausgefallene Abzweigklemme waere gar nicht erkennbar.
///
/// # Warum hier Zahlen stehen und keine `Geraetekennung`
///
/// Aus demselben Grund, aus dem [`Klemmenangabe`] Zeichenketten traegt: der
/// Kern kennt `ha-klemmen` nicht und soll es nicht kennen. Was hier steht, ist
/// eine Abschrift zur Anzeige, kein Typ, mit dem der Kern rechnet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Geraetefund {
    /// Stellung im Strang, wie sie der Nutzer im Schaltschrank abzaehlt —
    /// Koppler eingerechnet. Dieselbe Zaehlung wie in [`Klemmenangabe`].
    pub position: u16,
    pub hersteller_id: u32,
    pub produkt_id: u32,
    pub revision: u32,
    /// Name des Herstellers, sofern ein Treiber ihn kennt.
    pub hersteller: Option<String>,
    /// Typbezeichnung, sofern ein Treiber sie kennt: `"EL2008"`.
    pub typ: Option<String>,
    /// Bytes, die das Geraet im Eingangs- und im Ausgangsabbild belegt. Bei
    /// einem Koppler ist beides null — und genau daran ist er zu erkennen.
    pub eingangsbytes: usize,
    pub ausgangsbytes: usize,
    pub erkennung: Erkennung,
}

/// Was ein Scan zutage gefoerdert hat: die nutzbaren Kanaele und der Strang.
///
/// # Warum beides zusammen zurueckfaehrt
///
/// Beide entstehen im selben Buslauf. Ein zweiter Weg ueber die Thread-Grenze
/// — eine Abfrage, die die Bedien-Welt spaeter an der Quelle stellt — waere ein
/// zweiter Zeitpunkt und damit ein zweiter Stand: der Strang von eben, die
/// Kanaele von vorhin. Zusammen gemeldet koennen sie nicht auseinanderlaufen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scanfund {
    pub kanaele: Vec<Kanalfund>,
    /// Jedes Geraet am Strang, aufsteigend nach Position und lueckenlos — auch
    /// die ohne Prozessdaten und die ohne Treiber.
    pub geraete: Vec<Geraetefund>,
}

/// Betriebszustand einer Quelle. Fuer Diagnose und Oberflaeche.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Quellenzustand {
    /// Noch nicht gescannt — was am Bus haengt, ist unbekannt.
    Unbekannt,
    /// Gescannt und betriebsbereit.
    Bereit,
    Gestoert(QuellenFehler),
}

/// Eine Datenquelle, die im Takt der Echtzeit-Welt bedient wird.
pub trait Quelle: Send {
    /// Kennung dieser Quelle, wie sie in Datenpunkten auftaucht.
    fn kennung(&self) -> QuellenId;

    /// Betriebszustand. Wird aus der Bedien-Welt gerufen, nicht im Takt.
    fn zustand(&self) -> Quellenzustand;

    /// Sucht, was an dieser Quelle haengt.
    ///
    /// Laeuft **ausserhalb** des Takts — beim Start und wenn der Nutzer den
    /// Scan in der Oberflaeche anstoesst. Darf allokieren und dauern.
    ///
    /// Liefert beides: die nutzbaren Kanaele und den Strang. Siehe
    /// [`Scanfund`].
    fn scannen(&mut self) -> Result<Scanfund, QuellenFehler>;

    /// Legt einen Wert ins Ausgangsabbild der Quelle.
    ///
    /// Wird im Takt gerufen und wartet nicht auf den Bus: der Wert geht in das
    /// Abbild, uebertragen wird es beim naechsten [`Quelle::zyklus`].
    fn schreiben(&mut self, kanal: &Kanaladresse, wert: Wert) -> Result<(), QuellenFehler>;

    /// Liest einen Wert aus dem zuletzt eingelesenen Abbild.
    ///
    /// Wird im Takt gerufen und wartet nicht auf den Bus. `None` heisst: dieser
    /// Kanal ist der Quelle unbekannt oder hat noch nie einen Wert geliefert.
    fn lesen(&self, kanal: &Kanaladresse) -> Option<Wert>;

    /// Ein Buszyklus: anstehende Ausgaenge schreiben, Eingaenge einlesen.
    ///
    /// Wird aus dem Echtzeit-Thread gerufen und darf **niemals** blockieren —
    /// kein Warten auf Netz, Datenbank oder Datei.
    fn zyklus(&mut self) -> Result<(), QuellenFehler>;
}

/// Was ein Scan ergeben hat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scanergebnis {
    /// Laufende Nummer. Die Bedien-Welt erkennt daran, dass ihr Auftrag
    /// erledigt ist.
    pub stand: u64,
    pub fund: Scanfund,
    /// Gesetzt, wenn der Scan fehlgeschlagen ist. Dann ist `fund` leer.
    pub fehler: Option<QuellenFehler>,
}

/// Ein aus der Oberflaeche angeforderter Bus-Scan.
///
/// # Warum das ueber die Echtzeit-Welt laeuft
///
/// Die Quelle gehoert dem Buszyklus — nur er darf sie anfassen. Ein Scan darf
/// aber nicht **im** Takt laufen: er allokiert, er dauert, und bei EtherCAT
/// fuehrt er den Bus durch INIT zurueck nach OP. Deshalb liegt er **zwischen**
/// zwei Takten, und der Zyklus schaut vor jedem Takt nach, ob einer ansteht.
///
/// Das hat einen Preis, der benannt gehoert: waehrend eines erneuten Scans
/// werden die Klemmen nicht bedient, ihre Watchdogs schlagen zu und die
/// Ausgaenge fallen ab. Ein Scan ist deshalb nichts, was nebenbei passiert —
/// die Oberflaeche muss ihn als das anbieten, was er ist.
#[derive(Debug, Default)]
pub struct Scanauftrag {
    angefordert: AtomicBool,
    ergebnis: ArcSwapOption<Scanergebnis>,
    stand: AtomicU64,
}

impl Scanauftrag {
    pub fn neu() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Bedien-Welt: fordert einen Scan an. Kehrt sofort zurueck.
    pub fn anfordern(&self) {
        self.angefordert.store(true, Ordering::SeqCst);
    }

    /// Echtzeit-Welt: `true`, wenn ein Scan ansteht. Nimmt die Anforderung
    /// dabei zurueck.
    pub fn angefordert(&self) -> bool {
        self.angefordert.swap(false, Ordering::SeqCst)
    }

    /// Echtzeit-Welt: legt das Ergebnis hin.
    pub fn ergebnis_melden(&self, fund: Scanfund, fehler: Option<QuellenFehler>) {
        let stand = self.stand.load(Ordering::SeqCst).wrapping_add(1);
        self.ergebnis.store(Some(Arc::new(Scanergebnis {
            stand,
            fund,
            fehler,
        })));
        self.stand.store(stand, Ordering::SeqCst);
    }

    /// Bedien-Welt: das zuletzt gemeldete Ergebnis. `None` heisst: noch nie
    /// gescannt.
    pub fn ergebnis(&self) -> Option<Arc<Scanergebnis>> {
        self.ergebnis.load_full()
    }

    /// Bedien-Welt: Nummer des zuletzt gemeldeten Ergebnisses.
    pub fn stand(&self) -> u64 {
        self.stand.load(Ordering::SeqCst)
    }
}

/// Was die Bedien-Welt ueber den Zustand des Busses erfaehrt. Eine Abschrift,
/// kein Blick in die laufende Aufsicht.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Busstand {
    pub gestoert: bool,
    /// Unix-Sekunden, seit wann. `None`, solange der Bus laeuft.
    pub gestoert_seit: Option<i64>,
    /// Fehlgeschlagene Takte in ununterbrochener Folge. Geht mit dem ersten
    /// gelungenen Takt auf null zurueck.
    pub fehlschlaege_in_folge: u32,
    /// Alle fehlgeschlagenen Takte seit dem Start — auch die tolerierten.
    /// Steigt diese Zahl im Betrieb stetig, ist die Verkabelung zu pruefen,
    /// lange bevor daraus eine Stoerung wird.
    pub fehlschlaege_gesamt: u64,
    /// Wiederherstellungsversuche der **laufenden** Stoerung.
    pub versuche: u32,
    /// Woran es zuletzt gescheitert ist.
    pub letzter_grund: Option<QuellenFehler>,
    /// Schreibversuche auf Kanaele, die die Quelle nicht kennt. Kein Bus-, ein
    /// Zuordnungsfehler: die Konfiguration passt nicht zu dem, was am Bus
    /// haengt. Der Takt ueberspringt solche Kanaele — sichtbar bleiben muss es
    /// trotzdem.
    pub zuordnungsfehler: u64,
    pub erster_zuordnungsfehler: Option<QuellenFehler>,
}

/// Der geteilte Blick auf die Gesundheit des Busses.
///
/// # Warum das hier steht und nicht in `ha-laufzeit`
///
/// Geschrieben wird aus der Echtzeit-Welt, gelesen aus der Bedien-Welt —
/// dieselbe Lage wie beim [`Betriebszaehler`](crate::verteilung::Betriebszaehler),
/// und dieselbe Loesung: Atomare Felder, kein Schloss. Der Zyklus darf beim
/// Melden einer Stoerung auf niemanden warten. Und `ha-api` braucht den Stand,
/// darf `ha-laufzeit` nach den Abhaengigkeitsregeln aber nicht kennen.
///
/// Das ist etwas anderes als [`Quellenzustand`]: den kennt nur die Quelle
/// selbst, und die gehoert dem Buszyklus. Die Bedien-Welt kann sie gar nicht
/// fragen — sie liest hier.
#[derive(Debug, Default)]
pub struct Busaufsicht {
    gestoert: AtomicBool,
    gestoert_seit: AtomicI64,
    fehlschlaege_in_folge: AtomicU64,
    fehlschlaege_gesamt: AtomicU64,
    versuche: AtomicU64,
    letzter_grund: ArcSwapOption<QuellenFehler>,
    zuordnungsfehler: AtomicU64,
    erster_zuordnungsfehler: ArcSwapOption<QuellenFehler>,
}

impl Busaufsicht {
    pub fn neu() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Echtzeit-Welt: der Takt hat den Bus erreicht.
    pub fn takt_gelungen(&self) {
        self.fehlschlaege_in_folge.store(0, Ordering::Relaxed);
    }

    /// Echtzeit-Welt: der Takt hat den Bus nicht erreicht. Liefert die Laenge
    /// der laufenden Serie.
    ///
    /// Zaehlt nur — ob daraus eine Stoerung wird, entscheidet die Laufzeit
    /// anhand ihrer Toleranz.
    pub fn takt_misslungen(&self, grund: &QuellenFehler) -> u32 {
        self.fehlschlaege_gesamt.fetch_add(1, Ordering::Relaxed);
        self.letzter_grund.store(Some(Arc::new(grund.clone())));
        let serie = self
            .fehlschlaege_in_folge
            .fetch_add(1, Ordering::Relaxed)
            .saturating_add(1);
        u32::try_from(serie).unwrap_or(u32::MAX)
    }

    /// Echtzeit-Welt: auf einen Kanal, den die Quelle nicht kennt, liess sich
    /// nicht schreiben.
    ///
    /// Zaehlt nur — und merkt sich den Grund allein beim **ersten** Mal. Der
    /// Fall tritt in jedem Takt erneut auf, solange die Zuordnung nicht zum Bus
    /// passt; jedes Mal einen Grund abzulegen hiesse, im Takt zu allokieren.
    pub fn zuordnungsfehler(&self, grund: &QuellenFehler) {
        if self.zuordnungsfehler.fetch_add(1, Ordering::Relaxed) == 0 {
            self.erster_zuordnungsfehler
                .store(Some(Arc::new(grund.clone())));
        }
    }

    /// Echtzeit-Welt: die Toleranz ist aufgebraucht, der Bus gilt als gestoert.
    ///
    /// Die Uhrzeit wird genau hier gelesen — einmal je Stoerung, nicht im Takt.
    /// Ohne sie koennte die Oberflaeche nicht sagen, seit wann etwas nicht
    /// stimmt, und genau das ist die erste Frage vor dem Schaltschrank.
    pub fn stoerung_erklaert(&self, grund: &QuellenFehler) {
        self.letzter_grund.store(Some(Arc::new(grund.clone())));
        self.versuche.store(0, Ordering::Relaxed);
        self.gestoert_seit.store(unix_sekunden(), Ordering::Relaxed);
        self.gestoert.store(true, Ordering::SeqCst);
    }

    /// Echtzeit-Welt: ein Wiederherstellungsversuch ist gescheitert.
    pub fn versuch_gescheitert(&self, grund: &QuellenFehler) {
        self.versuche.fetch_add(1, Ordering::Relaxed);
        self.letzter_grund.store(Some(Arc::new(grund.clone())));
    }

    /// Echtzeit-Welt: der Bus ist zurueck.
    ///
    /// Der letzte Grund bleibt stehen. Nach einer ueberstandenen Stoerung ist
    /// er die einzige Spur, die davon bleibt — geloescht waere sie genau dann
    /// fort, wenn jemand nachsieht, warum das Licht kurz aus war.
    pub fn wiederhergestellt(&self) {
        self.versuche.fetch_add(1, Ordering::Relaxed);
        self.fehlschlaege_in_folge.store(0, Ordering::Relaxed);
        self.gestoert_seit.store(0, Ordering::Relaxed);
        self.gestoert.store(false, Ordering::SeqCst);
    }

    /// Gilt der Bus als gestoert? Im Takt gelesen.
    pub fn gestoert(&self) -> bool {
        self.gestoert.load(Ordering::SeqCst)
    }

    /// Abschrift fuer die Bedien-Welt.
    pub fn stand(&self) -> Busstand {
        let seit = self.gestoert_seit.load(Ordering::Relaxed);
        Busstand {
            gestoert: self.gestoert(),
            gestoert_seit: (seit != 0).then_some(seit),
            fehlschlaege_in_folge: u32::try_from(
                self.fehlschlaege_in_folge.load(Ordering::Relaxed),
            )
            .unwrap_or(u32::MAX),
            fehlschlaege_gesamt: self.fehlschlaege_gesamt.load(Ordering::Relaxed),
            versuche: u32::try_from(self.versuche.load(Ordering::Relaxed)).unwrap_or(u32::MAX),
            letzter_grund: self.letzter_grund.load_full().map(|grund| (*grund).clone()),
            zuordnungsfehler: self.zuordnungsfehler.load(Ordering::Relaxed),
            erster_zuordnungsfehler: self
                .erster_zuordnungsfehler
                .load_full()
                .map(|grund| (*grund).clone()),
        }
    }
}

fn unix_sekunden() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|dauer| i64::try_from(dauer.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuellenFehler {
    /// Die Quelle ist (noch) nicht betriebsbereit.
    NichtVerbunden,
    /// Der Zyklus ist fehlgeschlagen.
    Zyklus(String),
    /// Die Quelle kann diesen Betriebsfall nicht bedienen.
    NichtUnterstuetzt(&'static str),
    /// Zu dieser Adresse gehoert an dieser Quelle kein Kanal. Kein Betriebs-,
    /// sondern ein Zuordnungsfehler: die Konfiguration passt nicht zu dem, was
    /// der Scan gefunden hat.
    UnbekannterKanal(Kanaladresse),
    /// Die angegebene Schnittstelle gibt es nicht. Der Text nennt die
    /// vorhandenen.
    SchnittstelleFehlt(String),
    /// Die Schnittstelle gibt es, sie ist aber ausgeschaltet.
    ///
    /// Eigene Variante, weil sich das voellig anders anfuehlt als eine fehlende
    /// Karte: sie steht in `ip link show` da, sie hat ihren Namen, und trotzdem
    /// geht kein einziger Rahmen ueber sie. Ohne eigene Meldung sucht man den
    /// Fehler am Bus statt an der Karte.
    SchnittstelleAus(String),
    /// Dem Prozess fehlen Rechte. Der Text sagt, welche und wie man sie gibt.
    ///
    /// Eigene Variante, weil fehlende Rechte sich auf der untersten Ebene als
    /// etwas voellig anderes aeussern — meist als "kein Interface gefunden".
    /// Diese Verwechslung kostet Stunden, und genau davor soll der Typ hier
    /// schuetzen.
    RechteFehlen(String),
    /// Diese Quelle laesst sich in diesem Prozess nicht mehr herstellen.
    ///
    /// Kein Betriebszustand, aus dem eine Wiederherstellung zurueckfuehrt —
    /// weiter zu versuchen waere Beschaeftigung ohne Aussicht. Der Buszyklus
    /// beendet daraufhin den Prozess, damit systemd ihn neu startet; siehe
    /// [`QuellenFehler::endgueltig`].
    Endgueltig(String),
}

impl QuellenFehler {
    /// Ist dieser Fehler aussichtslos, also durch keinen Versuch behebbar?
    ///
    /// # Warum es diese Frage gibt
    ///
    /// Seit die Anlage einen Busausfall ueberlebt, ist Weiterlaufen die Regel:
    /// ein Bus, der schweigt, kommt meist von selbst zurueck, und bis dahin
    /// bleibt die Oberflaeche bedienbar. Das gilt aber nur, **solange
    /// Wiederherstellung ueberhaupt moeglich ist**.
    ///
    /// Gibt es keinen Weg zurueck, ist Weiterlaufen kein Dienst mehr, sondern
    /// eine Taeuschung: die Leiter liefe ewig, und ein aussichtsloser Zustand
    /// saehe im Busband aus wie einer, der sich gleich erholt. Dann ist ein
    /// Neustart die einzige Erholung — und der ist billig geworden, seit der
    /// Dienst auch ohne Bus hochkommt.
    pub fn endgueltig(&self) -> bool {
        match self {
            Self::Endgueltig(_) => true,
            // Alle uebrigen koennen von selbst zurueckkommen — auch die
            // fehlenden Rechte, denn eine geaenderte Unit braucht keinen
            // Neustart dieses Prozesses, um zu wirken.
            Self::NichtVerbunden
            | Self::Zyklus(_)
            | Self::NichtUnterstuetzt(_)
            | Self::UnbekannterKanal(_)
            | Self::SchnittstelleFehlt(_)
            | Self::SchnittstelleAus(_)
            | Self::RechteFehlen(_) => false,
        }
    }
}

impl fmt::Display for QuellenFehler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NichtVerbunden => write!(f, "Quelle ist nicht verbunden"),
            Self::Zyklus(grund) => write!(f, "Buszyklus fehlgeschlagen: {grund}"),
            Self::NichtUnterstuetzt(was) => write!(f, "nicht unterstützt: {was}"),
            Self::UnbekannterKanal(adresse) => write!(f, "unbekannter Kanal: {adresse}"),
            Self::SchnittstelleFehlt(text) => write!(f, "{text}"),
            Self::SchnittstelleAus(text) => write!(f, "{text}"),
            Self::RechteFehlen(text) => write!(f, "{text}"),
            Self::Endgueltig(text) => write!(f, "{text}"),
        }
    }
}

impl Error for QuellenFehler {}
