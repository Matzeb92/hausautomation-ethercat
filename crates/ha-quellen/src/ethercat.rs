//! EtherCAT-Adapter auf Basis von `ethercrab`.
//!
//! # Aufbau
//!
//! Drei Dinge laufen hier nebeneinander:
//!
//! - ein **TX/RX-Thread**, der die Rahmen ueber den Raw-Socket schiebt. Er
//!   gehoert `ethercrab` und wird beim ersten [`Quelle::scannen`] gestartet —
//!   nicht schon im Konstruktor, damit ein fehlender Bus den Dienst nicht am
//!   Starten hindert. Siehe [`Verbindung`].
//! - das **lokale Prozessabbild**: zwei flache Bytepuffer, die dieser Quelle
//!   allein gehoeren. `lesen` und `schreiben` arbeiten nur darauf.
//! - der **Buszyklus**, der die Puffer mit dem Prozessdatenabbild von
//!   `ethercrab` austauscht.
//!
//! # Was im Takt passieren darf
//!
//! Keine Sperre, keine Allokation, kein Logging, keine Datei, kein Netz ausser
//! dem Bus selbst. Die Puffer stehen nach dem Scan in ihrer endgueltigen
//! Groesse, kopiert wird mit `copy_from_slice`, nachgeschlagen in einer
//! vorbereiteten Tabelle.
//!
//! Eine Einschraenkung gehoert benannt: [`Quelle::zyklus`] wartet auf die
//! Rueckkehr des Rahmens. Das ist keine Verletzung der Regel, sondern ihr
//! Zweck — ein Buszyklus *ist* das Warten auf den Bus. Entscheidend ist die
//! harte Grenze: [`RAHMEN_ZEITGRENZE`] liegt weit unter den rund 100 ms, nach
//! denen die Klemmen-Watchdogs zuschlagen. Unbegrenzt wartet nichts.
//!
//! Das ist der Unterschied zum Mock, wo eine Sperre fuer die Testbarkeit
//! ausdruecklich erlaubt ist.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::{mpsc, Mutex};
use std::thread;
use std::time::Duration;

use ethercrab::std::{ethercat_now, tx_rx_task};
use ethercrab::subdevice_group::Op;
use ethercrab::{
    DefaultLock, MainDevice, MainDeviceConfig, PduLoop, PduStorage, SubDeviceGroup, Timeouts,
};

use ha_kern::datenpunkt::{Kanaladresse, Leserichtung, QuellenId, Wert};
use ha_kern::quelle::{
    Erkennung, Geraetefund, Kanalfund, Klemmenangabe, Quelle, QuellenFehler, Quellenzustand,
    Scanfund,
};
use ha_klemmen::{treiber_fuer, Geraetekennung, Richtung};

/// Geraete am Strang. Grosszuegig fuer ein Haus: Koppler, Abzweige und
/// Klemmen zusammengezaehlt.
const MAX_SUBGERAETE: usize = 64;

/// Groesse des gesamten Prozessdatenabbilds in Byte. Digitale Klemmen belegen
/// ein bis zwei Byte; 512 reichen fuer weit mehr, als an einen Strang passt.
const PDI_BYTES: usize = 512;

/// Gleichzeitig unterwegs seiende Rahmen.
const MAX_RAHMEN: usize = 16;

/// Groesster Rahmeninhalt in Byte.
const MAX_RAHMEN_DATEN: usize = 1100;

/// Zeitgrenze fuer einen einzelnen Rahmen.
///
/// Muss deutlich unter dem Klemmen-Watchdog von etwa 100 ms liegen: lieber ein
/// gemeldeter Fehler im Takt als eine Steuerung, die wartet, waehrend im Haus
/// die Relais abfallen.
const RAHMEN_ZEITGRENZE: Duration = Duration::from_millis(2);

/// Wartezeit auf die Meldung des TX/RX-Threads, ob der Socket offen ist.
const START_ZEITGRENZE: Duration = Duration::from_secs(2);

/// Rahmenspeicher fuer `ethercrab`.
///
/// Muss ein `static` sein und laesst sich genau einmal aufteilen. Damit kann
/// es je Prozess nur **eine** EtherCAT-Quelle geben — passend zu "ein Segment,
/// ein Master-Port" aus `docs/hardware.md`. Ein zweiter Versuch liefert einen
/// Fehler statt einer Panik.
///
/// # Warum das die Reihenfolge in [`EtherCatQuelle::verbinden`] bestimmt
///
/// `try_split` gelingt genau **einmal je Prozess**, und `tx_rx_task`
/// verschluckt die beiden Haelften, wenn das Oeffnen des Sockets scheitert:
/// sie wandern in die Funktion hinein und werden auf dem Fehlerweg
/// weggeworfen. Zurueckholen laesst sich sichtbar nichts — `PduStorage` merkt
/// sich nur, dass aufgeteilt wurde, nicht an wen.
///
/// Ein einziger Fehlversuch wuerde den Adapter also fuer die Lebensdauer des
/// Prozesses lahmlegen. Deshalb steht **jede** Pruefung, die ohne den Bus
/// auskommt, vor dem Aufteilen: Schnittstelle vorhanden, Karte eingeschaltet,
/// Rechte da. Was danach noch schiefgehen kann, ist ein Rennen gegen einen im
/// selben Augenblick gezogenen Stecker — und fuehrt zu
/// [`Verbindung::Verbraucht`].
static RAHMENSPEICHER: PduStorage<MAX_RAHMEN, MAX_RAHMEN_DATEN> = PduStorage::new();

/// Die Gruppe, nachdem sie in OP ist. `DefaultLock` und `NoDc` sind die
/// Vorgaben von `ethercrab`; verteilte Uhren braucht digitales Schalten nicht.
type Busgruppe = SubDeviceGroup<MAX_SUBGERAETE, PDI_BYTES, DefaultLock, Op>;

/// Der Weg zum Bus — und ob es ihn ueberhaupt noch geben kann.
///
/// # Warum die Verbindung nicht mehr im Konstruktor entsteht
///
/// Frueher oeffnete [`EtherCatQuelle::neu`] den Socket, und ein Fehlschlag
/// beendete den ganzen Dienst. Nach einem Stromausfall hiess das: der Rechner
/// kommt hoch, die Klemmen brauchen laenger, und der Bediener steht vor einer
/// toten Adresse — genau dann, wenn er die Oberflaeche am dringendsten braucht.
///
/// Jetzt merkt sich `neu` nur den Namen. Geoeffnet wird beim ersten
/// [`Quelle::scannen`], und das ist zugleich die zweite Sprosse der Leiter aus
/// dem Busausfall-Auftrag. Ein fehlender Bus beim Start und ein fehlender Bus
/// im Betrieb laufen dadurch ueber denselben Weg — ohne eine einzige Zeile in
/// `ha-laufzeit`.
enum Verbindung {
    /// Noch nie geoeffnet. Der Rahmenspeicher ist unberuehrt, ein Versuch ist
    /// jederzeit moeglich.
    Getrennt,
    /// Der Socket steht und der TX/RX-Thread laeuft.
    Offen(OffeneVerbindung),
    /// Der Rahmenspeicher ist aufgeteilt, der Socket dabei aber verloren
    /// gegangen. Aus diesem Zustand fuehrt kein Weg zurueck — siehe
    /// [`RAHMENSPEICHER`].
    Verbraucht(String),
}

struct OffeneVerbindung {
    maindevice: MainDevice<'static>,
    /// Faellt, sobald der TX/RX-Thread endet — samt dem Grund.
    ///
    /// # Warum das ueberwacht werden muss
    ///
    /// Endet die Aufgabe von `ethercrab` mit einem Fehler, endet der Thread,
    /// und **mit ihm sind die beiden Haelften des Rahmenspeichers fort**: die
    /// Aufgabe gibt sie nur bei einem geordneten Ende heraus, nicht auf dem
    /// Fehlerweg.
    ///
    /// Woran sie scheitert, steht damit nicht fest. Ein im Betrieb gezogener
    /// USB-Adapter ist ein Weg dorthin, aber nicht der einzige, und die frueher
    /// hier behauptete Ursache war im Feld nachweislich die falsche — siehe
    /// [`Traeger`].
    ///
    /// Ohne diese Beobachtung saehe die Lage von aussen aus wie eine
    /// gewoehnliche Busstoerung: die Leiter wuerde alle 30 Sekunden erneut
    /// scannen, jeder Versuch liefe in die Zeitgrenze, und das Busband
    /// verspraeche eine Wiederherstellung, die nicht mehr kommen kann — auch
    /// dann nicht, wenn der Adapter wieder eingesteckt wird.
    traeger: Arc<Traeger>,
}

/// Ob der TX/RX-Thread laeuft — und woran er gescheitert ist, falls nicht.
///
/// # Warum der Grund mitgefuehrt wird
///
/// Frueher stand hier nur ein `AtomicBool`, und das Ergebnis der laufenden
/// Aufgabe wurde mit `let _ =` weggeworfen. Die Meldung an den Bediener nannte
/// deshalb eine **geratene** Ursache — „die Karte ist im Betrieb
/// verschwunden" —, und zwar in genau dem Augenblick, in dem der einzige
/// belastbare Hinweis vorlag und verfiel.
///
/// Im Feld war die Vermutung falsch: der Dienst endete mehrfach am Tag mit
/// dieser Meldung, waehrend das Kernel-Log zu denselben Zeitpunkten **kein**
/// Ereignis zur Karte zeigte — kein USB-Abgang, kein Traegerwechsel. Was den
/// Thread wirklich beendet hat, wusste danach niemand mehr.
///
/// Deshalb steht der Grund jetzt hier, wo er beim Beenden anfaellt, und geht
/// woertlich in die Meldung. Geraten wird nicht mehr.
#[derive(Debug)]
struct Traeger {
    laeuft: AtomicBool,
    /// Wortlaut des Fehlers, mit dem `tx_rx_task` zurueckkam. `None` heisst:
    /// die Aufgabe endete ohne Fehler — auch das ist eine Auskunft, denn dann
    /// liegt es nicht am Socket.
    grund: Mutex<Option<String>>,
}

impl Traeger {
    fn laufend() -> Self {
        Self {
            laeuft: AtomicBool::new(true),
            grund: Mutex::new(None),
        }
    }

    fn laeuft(&self) -> bool {
        self.laeuft.load(Ordering::SeqCst)
    }

    /// Der Thread endet — mit oder ohne Fehler.
    fn beendet(&self, grund: Option<String>) {
        // Erst den Grund hinterlegen, dann die Flagge fallen lassen: wer die
        // Flagge unten sieht, soll den Grund schon vorfinden.
        if let Ok(mut fach) = self.grund.lock() {
            *fach = grund;
        }
        self.laeuft.store(false, Ordering::SeqCst);
    }

    /// Was in der Meldung stehen soll, wenn der Traeger fort ist.
    fn ausgefallen(&self) -> String {
        let grund = self
            .grund
            .lock()
            .ok()
            .and_then(|fach| fach.clone())
            .unwrap_or_else(|| String::from("ohne Fehler beendet"));
        format!("{TRAEGER_FORT}: {grund}")
    }
}

/// Wo ein Kanal im lokalen Prozessabbild liegt. Im Takt nachgeschlagen.
#[derive(Debug, Clone, Copy)]
struct Belegung {
    richtung: Leserichtung,
    /// Index im flachen lokalen Puffer der jeweiligen Richtung.
    byte: usize,
    bit: u8,
}

/// Wo ein Subgeraet im lokalen Prozessabbild liegt.
#[derive(Debug, Clone, Copy, Default)]
struct Lage {
    eingang: usize,
    eingang_bytes: usize,
    ausgang: usize,
    ausgang_bytes: usize,
}

pub struct EtherCatQuelle {
    kennung: QuellenId,
    schnittstelle: String,
    verbindung: Verbindung,
    gruppe: Option<Busgruppe>,
    /// Nach Position geordnet, gleiche Reihenfolge wie `gruppe.iter()`.
    lagen: Vec<Lage>,
    belegungen: BTreeMap<Kanaladresse, Belegung>,
    eingangsbild: Vec<u8>,
    ausgangsbild: Vec<u8>,
    zustand: Quellenzustand,
}

impl EtherCatQuelle {
    /// Merkt sich, welche Schnittstelle bedient werden soll. **Fasst keine
    /// Hardware an.**
    ///
    /// `schnittstelle` ist der Name des Netzwerk-Interfaces, z. B. `eth0`.
    ///
    /// Dass hier nichts scheitern kann, ist Absicht und keine Nachlaessigkeit:
    /// der Dienst muss hochkommen, auch wenn die Karte fehlt, ausgeschaltet ist
    /// oder der Bus schweigt. Geoeffnet wird beim ersten [`Quelle::scannen`] —
    /// siehe [`Verbindung`].
    pub fn neu(kennung: impl Into<String>, schnittstelle: impl Into<String>) -> Self {
        Self {
            kennung: QuellenId::neu(kennung),
            schnittstelle: schnittstelle.into(),
            verbindung: Verbindung::Getrennt,
            gruppe: None,
            lagen: Vec::new(),
            belegungen: BTreeMap::new(),
            eingangsbild: Vec::new(),
            ausgangsbild: Vec::new(),
            zustand: Quellenzustand::Unbekannt,
        }
    }

    pub fn schnittstelle(&self) -> &str {
        &self.schnittstelle
    }

    /// Oeffnet den Socket und startet den TX/RX-Thread, falls noetig.
    ///
    /// Laeuft **ausserhalb** des Takts, gerufen aus [`Quelle::scannen`]. Steht
    /// die Verbindung und traegt sie noch, kehrt sie sofort zurueck.
    ///
    /// Die Reihenfolge der Pruefungen ist keine Geschmacksfrage, sondern von
    /// [`RAHMENSPEICHER`] erzwungen: erst alles, was ohne den Bus zu
    /// beantworten ist, dann das Aufteilen, das sich nicht ruecknehmen laesst.
    ///
    /// # Warum eine offene Verbindung trotzdem geprueft wird
    ///
    /// „Offen" heisst nicht „traegt". Verschwindet die Karte im Betrieb, endet
    /// der TX/RX-Thread und nimmt beide Haelften des Rahmenspeichers mit —
    /// das `MainDevice` bleibt aber stehen und sieht unveraendert aus. Ohne
    /// diese Pruefung waere das von aussen eine gewoehnliche Busstoerung: die
    /// Leiter scannte alle 30 Sekunden weiter, jeder Versuch liefe in die
    /// Zeitgrenze, und das Busband verspraeche eine Wiederherstellung, die
    /// nicht mehr kommen kann — auch dann nicht, wenn der Adapter wieder
    /// eingesteckt wird. Siehe [`OffeneVerbindung::traeger`].
    fn verbinden(&mut self) -> Result<(), QuellenFehler> {
        match &self.verbindung {
            // Offen und der Traeger laeuft: nichts zu tun.
            Verbindung::Offen(offen) if offen.traeger.laeuft() => return Ok(()),
            // Offen gewesen, aber der TX/RX-Thread ist fort — der Fall des
            // verlorenen USB-Adapters. Der Rahmenspeicher ist mit ihm
            // gegangen, also ist auch diese Verbindung verbraucht.
            Verbindung::Offen(offen) => {
                // Woertlich das, was `tx_rx_task` gemeldet hat — nicht mehr
                // eine geratene Ursache. Siehe [`Traeger`].
                let grund = offen.traeger.ausgefallen();
                let fehler = verbraucht_melden(&grund);
                self.verbindung = Verbindung::Verbraucht(grund);
                return Err(fehler);
            }
            Verbindung::Verbraucht(grund) => return Err(verbraucht_melden(grund)),
            Verbindung::Getrennt => {}
        }

        // Die drei Fragen, die sonst als irrefuehrender Socket-Fehler
        // zurueckkommen. Siehe `docs/hardware.md`, "Rechte".
        schnittstelle_pruefen(&self.schnittstelle)?;
        schnittstelle_eingeschaltet_pruefen(&self.schnittstelle)?;
        rechte_pruefen()?;

        match socket_oeffnen(&self.schnittstelle) {
            Ok((rahmenschleife, traeger)) => {
                self.verbindung = Verbindung::Offen(OffeneVerbindung {
                    maindevice: MainDevice::new(
                        rahmenschleife,
                        Timeouts {
                            pdu: RAHMEN_ZEITGRENZE,
                            wait_loop_delay: Duration::from_millis(2),
                            mailbox_response: Duration::from_millis(1000),
                            ..Default::default()
                        },
                        MainDeviceConfig::default(),
                    ),
                    traeger,
                });
                Ok(())
            }
            Err(Oeffnungsfehler::VorDemAufteilen(fehler)) => Err(fehler),
            Err(Oeffnungsfehler::SpeicherVerbraucht(grund)) => {
                let fehler = verbraucht_melden(&grund);
                self.verbindung = Verbindung::Verbraucht(grund);
                Err(fehler)
            }
        }
    }
}

/// Woran das Oeffnen gescheitert ist — und ob es dabei den Rahmenspeicher
/// gekostet hat. Genau diese Unterscheidung entscheidet ueber das Leben des
/// Prozesses, deshalb steht sie im Typ und nicht in einem Kommentar.
enum Oeffnungsfehler {
    /// Der Rahmenspeicher ist noch unberuehrt, ein spaeterer Versuch kann
    /// gelingen.
    VorDemAufteilen(QuellenFehler),
    /// Aufgeteilt und trotzdem gescheitert. Kein Weg zurueck.
    SpeicherVerbraucht(String),
}

/// Teilt den Rahmenspeicher auf, oeffnet den Socket und startet den
/// TX/RX-Thread.
fn socket_oeffnen(
    schnittstelle: &str,
) -> Result<(PduLoop<'static>, Arc<Traeger>), Oeffnungsfehler> {
    let (sender, empfaenger, rahmenschleife) = RAHMENSPEICHER.try_split().map_err(|()| {
        Oeffnungsfehler::VorDemAufteilen(QuellenFehler::NichtUnterstuetzt(
            "mehr als eine EtherCAT-Quelle je Prozess — der Rahmenspeicher \
             laesst sich nur einmal aufteilen",
        ))
    })?;

    // Ab hier ist der Rahmenspeicher vergeben. Jeder Fehlerweg von hier bis
    // zum Ende der Funktion kostet ihn.

    // Der Socket wird im Thread geoeffnet und sein Ergebnis zurueckgemeldet,
    // damit ein Fehler beim Oeffnen hier ankommt und nicht still in einem
    // Thread verschwindet.
    let (rueckmeldung, antwort) = mpsc::channel();
    let name = String::from(schnittstelle);
    let traeger = Arc::new(Traeger::laufend());
    let im_thread = Arc::clone(&traeger);
    thread::Builder::new()
        .name(String::from("ethercat-tx-rx"))
        .spawn(move || {
            // **Der Fehler der laufenden Aufgabe wird festgehalten.** Er ist
            // der einzige Zeuge dafuer, warum der Bus abgerissen ist, und er
            // faellt genau einmal an — hier.
            let grund = match tx_rx_task(&name, sender, empfaenger) {
                Ok(aufgabe) => {
                    let _ = rueckmeldung.send(Ok(()));
                    async_io::block_on(aufgabe)
                        .err()
                        .map(|fehler| fehler.to_string())
                }
                Err(fehler) => {
                    let _ = rueckmeldung.send(Err(fehler.to_string()));
                    Some(fehler.to_string())
                }
            };
            // Ende des Threads, gleich auf welchem Weg. Ab hier geht kein
            // Rahmen mehr hinaus, und die Haelften des Rahmenspeichers sind
            // fort — siehe `OffeneVerbindung::traeger_laeuft`.
            im_thread.beendet(grund);
        })
        .map_err(|fehler| {
            Oeffnungsfehler::SpeicherVerbraucht(format!("TX/RX-Thread nicht startbar: {fehler}"))
        })?;

    match antwort.recv_timeout(START_ZEITGRENZE) {
        Ok(Ok(())) => Ok((rahmenschleife, traeger)),
        Ok(Err(grund)) => Err(Oeffnungsfehler::SpeicherVerbraucht(
            socket_fehler_deuten(schnittstelle, &grund).to_string(),
        )),
        // Der Thread lebt vielleicht noch und meldet sich spaeter — die
        // Haelften sind damit weder zurueck noch verlaesslich in Benutzung.
        // Auch das ist ein verbrauchter Rahmenspeicher.
        Err(_) => Err(Oeffnungsfehler::SpeicherVerbraucht(format!(
            "TX/RX-Thread hat sich nach {} s nicht gemeldet",
            START_ZEITGRENZE.as_secs()
        ))),
    }
}

/// Der Vorspann, mit dem ein beendeter TX/RX-Thread die Verbindung verbraucht.
///
/// **Er nennt die Tatsache, nicht die Ursache.** Was den Thread beendet hat,
/// haengt `Traeger::ausgefallen` woertlich an — geraten wird nichts mehr, siehe
/// [`Traeger`].
///
/// Als Konstante, damit die Meldung an den Bediener und der Test denselben
/// Wortlaut benutzen.
const TRAEGER_FORT: &str = "der TX/RX-Thread ist beendet";

/// Die Meldung zum verbrauchten Rahmenspeicher.
///
/// Sie sagt drei Dinge, weil genau die drei jetzt zaehlen: was passiert ist,
/// warum kein Versuch mehr hilft, und dass der Neustart schon laeuft.
fn verbraucht_melden(grund: &str) -> QuellenFehler {
    QuellenFehler::Endgueltig(format!(
        "Der EtherCAT-Adapter lässt sich in diesem Prozess nicht mehr öffnen: {grund}\n  \
         Der Rahmenspeicher von ethercrab ist vergeben und lässt sich nicht zurückholen. \
         Weitere Versuche wären aussichtslos.\n  \
         Der Dienst beendet sich deshalb. systemd startet ihn neu, und weil er auch ohne \
         Bus hochkommt, ist die Oberfläche in wenigen Sekunden wieder da."
    ))
}

impl Quelle for EtherCatQuelle {
    fn kennung(&self) -> QuellenId {
        self.kennung.clone()
    }

    fn zustand(&self) -> Quellenzustand {
        self.zustand.clone()
    }

    /// Verbindung herstellen, Bus scannen, nach OP schalten und je Kanal einen
    /// Fund liefern.
    ///
    /// Laeuft **ausserhalb** des Takts und darf allokieren und dauern.
    ///
    /// **Hier wird auch geoeffnet.** Das ist die Stelle, an der ein fehlender
    /// Bus beim Start und ein fehlender Bus im Betrieb zusammenlaufen: die
    /// Leiter in `ha-laufzeit` ruft ab dem zweiten Versuch genau diese
    /// Funktion, und ob dabei ein Socket neu entsteht oder nur ein Strang neu
    /// gescannt wird, braucht sie nicht zu wissen.
    ///
    /// Geraete ohne Prozessdaten — Koppler, Abzweige, unbekannte Typen —
    /// liefern keinen Fund, zaehlen aber bei der Position mit. Nur so bleiben
    /// die Adressen der Klemmen dahinter ueber Umbauten hinweg stabil.
    fn scannen(&mut self) -> Result<Scanfund, QuellenFehler> {
        self.verbinden()?;
        let Verbindung::Offen(offen) = &self.verbindung else {
            return Err(QuellenFehler::NichtVerbunden);
        };
        let maindevice = &offen.maindevice;

        let gruppe = async_io::block_on(
            maindevice.init_single_group::<MAX_SUBGERAETE, PDI_BYTES>(ethercat_now),
        )
        .map_err(|fehler| QuellenFehler::Zyklus(format!("Bus-Scan fehlgeschlagen: {fehler}")))?;

        let gruppe = async_io::block_on(gruppe.into_op(maindevice)).map_err(|fehler| {
            QuellenFehler::Zyklus(format!("Übergang nach OP fehlgeschlagen: {fehler}"))
        })?;

        let mut funde = Vec::new();
        let mut strang = Vec::new();
        let mut lagen = Vec::new();
        let mut belegungen = BTreeMap::new();
        let mut eingang_gesamt = 0usize;
        let mut ausgang_gesamt = 0usize;

        for (index, subgeraet) in gruppe.iter(maindevice).enumerate() {
            // Position wie im Schaltschrank abgezaehlt, Koppler eingerechnet.
            let position = u16::try_from(index + 1).unwrap_or(u16::MAX);
            let identitaet = subgeraet.identity();
            let kennung = Geraetekennung {
                hersteller_id: identitaet.vendor_id,
                produkt_id: identitaet.product_id,
                revision: identitaet.revision,
            };

            let ein_aus = subgeraet.io_raw();
            let lage = Lage {
                eingang: eingang_gesamt,
                eingang_bytes: ein_aus.inputs().len(),
                ausgang: ausgang_gesamt,
                ausgang_bytes: ein_aus.outputs().len(),
            };
            eingang_gesamt += lage.eingang_bytes;
            ausgang_gesamt += lage.ausgang_bytes;
            lagen.push(lage);

            // Jedes Geraet kommt in den Strang, auch das ohne Kanaele und das
            // ohne Treiber. Das ist der Unterschied zwischen dieser Liste und
            // den Kanalfunden: die Konfiguration braucht, was sich benennen
            // laesst, die Diagnose den Schaltschrank, wie er dasteht.
            let mut melden = |hersteller: Option<&str>, typ: Option<&str>, erkennung| {
                strang.push(Geraetefund {
                    position,
                    hersteller_id: identitaet.vendor_id,
                    produkt_id: identitaet.product_id,
                    revision: identitaet.revision,
                    hersteller: hersteller.map(String::from),
                    typ: typ.map(String::from),
                    eingangsbytes: lage.eingang_bytes,
                    ausgangsbytes: lage.ausgang_bytes,
                    erkennung,
                });
            };

            let Some(treiber) = treiber_fuer(kennung) else {
                // Unbekannter Typ: kein Fund, aber die Position ist vergeben
                // und die Bytes sind gezaehlt. Die Anlage laeuft weiter.
                melden(None, None, Erkennung::KeinTreiber);
                continue;
            };

            // Der Bus ist die Wahrheit. Weicht das Prozessabbild von dem ab,
            // was der Treiber angibt, passt der Treiber nicht zum Geraet —
            // dann lieber keine Kanaele als falsch zugeordnete Bits.
            if treiber.eingangsbytes() != lage.eingang_bytes
                || treiber.ausgangsbytes() != lage.ausgang_bytes
            {
                // Der Typ steht trotzdem da: dass hier eine EL2008 gemeldet
                // wird, deren Abbild nicht zu einer EL2008 passt, ist die
                // ganze Auskunft. Ohne den Namen bliebe nur „irgendetwas
                // stimmt nicht".
                melden(
                    Some(treiber.hersteller()),
                    Some(treiber.typ()),
                    Erkennung::AbbildPasstNicht,
                );
                continue;
            }

            melden(
                Some(treiber.hersteller()),
                Some(treiber.typ()),
                Erkennung::Erkannt,
            );

            let klemme = Klemmenangabe {
                position,
                hersteller: String::from(treiber.hersteller()),
                typ: String::from(treiber.typ()),
                revision: identitaet.revision,
            };

            for kanal in treiber.kanaele() {
                let adresse = adresse_bauen(&self.kennung, position, kanal.nummer);
                let (richtung, versatz) = match kanal.richtung {
                    Richtung::Eingang => (Leserichtung::Eingang, lage.eingang),
                    Richtung::Ausgang => (Leserichtung::Ausgang, lage.ausgang),
                };

                belegungen.insert(
                    adresse.clone(),
                    Belegung {
                        richtung,
                        byte: versatz + kanal.byte,
                        bit: kanal.bit,
                    },
                );

                funde.push(Kanalfund {
                    adresse,
                    richtung,
                    klemme: klemme.clone(),
                    kanal: kanal.nummer,
                });
            }
        }

        // Definierter Zustand nach dem Start: alles aus.
        self.eingangsbild = vec![0; eingang_gesamt];
        self.ausgangsbild = vec![0; ausgang_gesamt];
        self.lagen = lagen;
        self.belegungen = belegungen;
        self.gruppe = Some(gruppe);
        self.zustand = Quellenzustand::Bereit;

        Ok(Scanfund {
            kanaele: funde,
            geraete: strang,
        })
    }

    /// Setzt ein Bit im lokalen Ausgangsabbild. Kein Buskontakt.
    fn schreiben(&mut self, kanal: &Kanaladresse, wert: Wert) -> Result<(), QuellenFehler> {
        let Some(belegung) = self.belegungen.get(kanal) else {
            return Err(QuellenFehler::UnbekannterKanal(kanal.clone()));
        };

        let Wert::Digital(gesetzt) = wert;
        match belegung.richtung {
            Leserichtung::Ausgang => {
                if bit_setzen(&mut self.ausgangsbild, belegung.byte, belegung.bit, gesetzt) {
                    Ok(())
                } else {
                    Err(QuellenFehler::UnbekannterKanal(kanal.clone()))
                }
            }
            Leserichtung::Eingang => Err(QuellenFehler::NichtUnterstuetzt(
                "auf einen Eingang laesst sich nicht schreiben",
            )),
        }
    }

    /// Liest ein Bit aus dem lokalen Prozessabbild. Kein Buskontakt.
    ///
    /// Bei Ausgaengen kommt zurueck, was zuletzt geschrieben wurde. Das ist
    /// keine Messung — die Klemme spiegelt ihr Prozessabbild, sie sieht nicht,
    /// ob die Lampe brennt.
    fn lesen(&self, kanal: &Kanaladresse) -> Option<Wert> {
        let belegung = self.belegungen.get(kanal)?;
        let bild = match belegung.richtung {
            Leserichtung::Eingang => &self.eingangsbild,
            Leserichtung::Ausgang => &self.ausgangsbild,
        };

        bit_lesen(bild, belegung.byte, belegung.bit).map(Wert::Digital)
    }

    /// Ein Buszyklus: Ausgaenge hinaus, Rahmen tauschen, Eingaenge herein.
    fn zyklus(&mut self) -> Result<(), QuellenFehler> {
        let Some(gruppe) = self.gruppe.as_ref() else {
            return Err(QuellenFehler::NichtVerbunden);
        };
        // Der Traeger wird hier **nicht** geprueft: das gehoert nach
        // `verbinden`. Endet der TX/RX-Thread im Betrieb, laeuft dieser Takt in
        // die Zeitgrenze und meldet einen gewoehnlichen Busfehler — nach fuenf
        // davon erklaert die Aufsicht die Stoerung, und die zweite Sprosse der
        // Leiter fuehrt ueber `scannen` nach `verbinden`. Dort faellt auf, dass
        // der Traeger fort ist. Ein zusaetzlicher Griff im Takt braechte
        // hoechstens eine halbe Sekunde und stuende an der Stelle mit den
        // haertesten Zusagen.
        let Verbindung::Offen(offen) = &self.verbindung else {
            return Err(QuellenFehler::NichtVerbunden);
        };
        let maindevice = &offen.maindevice;

        // Die Sperren um das Prozessdatenabbild gehoeren `ethercrab` und sind
        // unbestritten: sie werden je Subgeraet genommen und sofort wieder
        // abgegeben. Ueber `tx_rx` hinweg darf keine gehalten werden — das
        // waere eine Verklemmung, denn `tx_rx` nimmt dieselbe Sperre.
        for (index, subgeraet) in gruppe.iter(maindevice).enumerate() {
            let lage = self.lagen[index];
            if lage.ausgang_bytes == 0 {
                continue;
            }
            let mut ein_aus = subgeraet.io_raw_mut();
            ein_aus.outputs().copy_from_slice(
                &self.ausgangsbild[lage.ausgang..lage.ausgang + lage.ausgang_bytes],
            );
        }

        if let Err(fehler) = async_io::block_on(gruppe.tx_rx(maindevice)) {
            let fehler = QuellenFehler::Zyklus(fehler.to_string());
            self.zustand = Quellenzustand::Gestoert(fehler.clone());
            return Err(fehler);
        }

        for (index, subgeraet) in gruppe.iter(maindevice).enumerate() {
            let lage = self.lagen[index];
            if lage.eingang_bytes == 0 {
                continue;
            }
            let ein_aus = subgeraet.io_raw();
            self.eingangsbild[lage.eingang..lage.eingang + lage.eingang_bytes]
                .copy_from_slice(ein_aus.inputs());
        }

        Ok(())
    }
}

/// Adresse eines Kanals: Quelle, Position im Strang, Kanalnummer.
///
/// Die Position zaehlt **alle** Geraete am Strang mit, auch Koppler und
/// Abzweige ohne Prozessdaten — genau so, wie der Nutzer sie im Schaltschrank
/// abzaehlt. Die Kanalnummer ist die auf der Klemme aufgedruckte, ab 1.
///
/// Warum gerade diese beiden Angaben, wo die Adresse spaeter in SQLite steht
/// und danach noch passen muss:
///
/// - Die Position ergibt sich aus der **Verkabelung**, nicht aus der
///   Reihenfolge oder dem Zeitpunkt eines Scans. Sie ist ueber Neustarts
///   identisch, solange niemand umbaut.
/// - Nicht die Station Address (`0x1000 + n`): die vergibt der Master, sie ist
///   sein Implementierungsdetail und darf sich aendern.
/// - Nicht ein Index ueber nur die Klemmen mit Prozessdaten: der Einbau eines
///   Abzweigs wuerde alles dahinter verschieben.
/// - Nicht die Seriennummer: dann waere nach dem Tausch einer defekten Klemme
///   die halbe Konfiguration ungueltig.
///
/// Bleibt ein Fall, gegen den keine Adresse hilft: wer mitten im Strang eine
/// Klemme **einfuegt**, verschiebt alles dahinter. Dagegen hilft nur ein
/// Vergleich beim Scan — Hersteller, Typ und Revision stehen dafuer im
/// [`Kanalfund`], sobald die Konfiguration in SQLite liegt.
fn adresse_bauen(quelle: &QuellenId, position: u16, kanal: u16) -> Kanaladresse {
    Kanaladresse::neu(format!("{quelle}.p{position}.k{kanal}"))
}

fn bit_lesen(bild: &[u8], byte: usize, bit: u8) -> Option<bool> {
    bild.get(byte).map(|inhalt| inhalt & (1 << bit) != 0)
}

/// `false`, wenn das Byte ausserhalb des Abbilds liegt.
fn bit_setzen(bild: &mut [u8], byte: usize, bit: u8, gesetzt: bool) -> bool {
    match bild.get_mut(byte) {
        Some(inhalt) => {
            if gesetzt {
                *inhalt |= 1 << bit;
            } else {
                *inhalt &= !(1 << bit);
            }
            true
        }
        None => false,
    }
}

/// Gibt es die Schnittstelle ueberhaupt?
fn schnittstelle_pruefen(name: &str) -> Result<(), QuellenFehler> {
    if Path::new(&format!("/sys/class/net/{name}")).exists() {
        return Ok(());
    }

    Err(QuellenFehler::SchnittstelleFehlt(format!(
        "Netzwerk-Schnittstelle \"{name}\" gibt es nicht. Vorhanden: {}",
        schnittstellen_auflisten().join(", ")
    )))
}

/// Bitnummer von `IFF_UP` aus `<linux/if.h>`: das unterste Bit der Flags.
const IFF_UP: u32 = 0x1;

/// Ist die Karte eingeschaltet?
///
/// # Warum das eine eigene Pruefung ist
///
/// Eine ausgeschaltete Karte verhaelt sich tueckisch: sie steht in
/// `ip link show`, sie hat ihren Namen, der Socket laesst sich oeffnen, das
/// Binden gelingt — und trotzdem verlaesst kein einziger Rahmen den Rechner.
/// Der Fehler aeussert sich erst weit spaeter als "kein Geraet antwortet", und
/// dann sucht man ihn am Bus statt an der Karte.
///
/// # Geprueft wird `IFF_UP`, nicht der `operstate`
///
/// `ip link show` schreibt "state DOWN" fuer **zwei verschiedene Dinge**, und
/// sie zu verwechseln kostet Zeit:
///
/// - **administrativ aus** — `IFF_UP` fehlt. Niemand hat die Karte
///   eingeschaltet. Nur das ist hier gemeint, und nur das behebt
///   `ip link set … up`.
/// - **kein Traeger** — `NO-CARRIER` bei gesetztem `IFF_UP`. Die Karte ist an,
///   am anderen Ende haengt nur nichts: Kabel ab, Koppler stromlos.
///
/// Der zweite Fall darf das Oeffnen **nicht** aufhalten. Rahmen lassen sich
/// dann zwar hinausschicken, ohne dass jemand antwortet — aber genau daraus
/// wird eine gewoehnliche Busstoerung, aus der die Leiter zurueckfindet, sobald
/// der Schaltschrank Strom hat. Das Oeffnen zu verweigern hiesse, den Adapter
/// nie herzustellen, obwohl an ihm nichts fehlt.
///
/// Die Pruefung steht **vor** dem Aufteilen des [`RAHMENSPEICHER`]s und
/// bewahrt ihn damit zugleich: eine ausgeschaltete Karte kostet so keinen
/// Versuch, sondern nur eine klare Meldung.
///
/// Die Quelle schaltet die Karte **nicht selbst** ein, obwohl der Dienst
/// `CAP_NET_ADMIN` besitzt. Wer eine Netzwerkkarte einschaltet, aendert den
/// Zustand des Systems; das ist Sache der Unit, nicht des Adapters. Wie es
/// dauerhaft geschieht, steht in `docs/betrieb.md`.
fn schnittstelle_eingeschaltet_pruefen(name: &str) -> Result<(), QuellenFehler> {
    // Laesst sich die Datei nicht lesen oder nicht deuten, gilt die Pruefung
    // als bestanden — dann spricht eben der Socket. Eine Diagnose darf keine
    // neue Fehlerquelle werden.
    let Ok(inhalt) = fs::read_to_string(format!("/sys/class/net/{name}/flags")) else {
        return Ok(());
    };

    if ist_eingeschaltet(&inhalt) != Some(false) {
        return Ok(());
    }

    Err(QuellenFehler::SchnittstelleAus(format!(
        "Die Netzwerk-Schnittstelle \"{name}\" ist ausgeschaltet (IFF_UP fehlt). Über eine \
         abgeschaltete Karte geht kein einziger EtherCAT-Rahmen.\n  \
         Sofort:     sudo ip link set dev {name} up\n  \
         Dauerhaft:  services.hausautomation schaltet sie selbst ein — siehe docs/betrieb.md, \
         Abschnitt \"Die Karte muss eingeschaltet sein\"."
    )))
}

/// Deutet den Inhalt von `/sys/class/net/<name>/flags` — eine Hexzahl mit
/// `0x`-Vorsatz, etwa `0x1003`.
///
/// Als eigene Funktion, damit sich die Deutung ohne ausgeschaltete Karte
/// pruefen laesst. `None` heisst: nicht deutbar.
fn ist_eingeschaltet(flags: &str) -> Option<bool> {
    let text = flags.trim();
    let ziffern = text.strip_prefix("0x").unwrap_or(text);
    u32::from_str_radix(ziffern, 16)
        .ok()
        .map(|flags| flags & IFF_UP != 0)
}

fn schnittstellen_auflisten() -> Vec<String> {
    let Ok(eintraege) = fs::read_dir("/sys/class/net") else {
        return vec![String::from("nicht ermittelbar")];
    };

    let mut namen: Vec<String> = eintraege
        .flatten()
        .map(|eintrag| eintrag.file_name().to_string_lossy().into_owned())
        .collect();
    namen.sort();
    namen
}

/// Bitnummer von CAP_NET_RAW in den Capability-Masken des Kernels.
const CAP_NET_RAW: u32 = 13;

/// Hat der Prozess das Recht, einen Raw-Socket zu oeffnen?
///
/// Fehlt CAP_NET_RAW, aeussert sich das auf der Ebene darunter irrefuehrend
/// als "kein Interface gefunden" — laut `docs/hardware.md` die haeufigste
/// Fehlerursache ueberhaupt. Deshalb wird hier vorher nachgesehen.
///
/// Laesst sich `/proc/self/status` nicht lesen oder nicht deuten, gilt die
/// Pruefung als bestanden: dann spricht eben der Socket-Fehler. Eine Diagnose
/// darf keine neue Fehlerquelle werden.
fn rechte_pruefen() -> Result<(), QuellenFehler> {
    let Ok(status) = fs::read_to_string("/proc/self/status") else {
        return Ok(());
    };
    let Some(zeile) = status.lines().find(|zeile| zeile.starts_with("CapEff:")) else {
        return Ok(());
    };
    let Some(maske) = zeile.split_whitespace().nth(1) else {
        return Ok(());
    };
    let Ok(faehigkeiten) = u64::from_str_radix(maske, 16) else {
        return Ok(());
    };

    if faehigkeiten & (1 << CAP_NET_RAW) != 0 {
        return Ok(());
    }

    Err(QuellenFehler::RechteFehlen(String::from(
        "Dem Prozess fehlt CAP_NET_RAW. Ohne diese Faehigkeit laesst sich kein \
         Raw-Socket oeffnen, und der Fehler kommt weiter unten irrefuehrend als \
         \"kein Interface gefunden\" zurueck.\n  \
         Zum Ausprobieren:  sudo setcap cap_net_raw,cap_net_admin+eip <programm>\n  \
         Im Dauerbetrieb:   systemd-Unit mit \
         AmbientCapabilities=CAP_NET_RAW CAP_NET_ADMIN\n  \
         Oder zum Entwickeln: mit --mock starten, dann wird keine Hardware gebraucht.",
    )))
}

/// Deutet einen Fehler beim Oeffnen des Sockets.
///
/// Die Vorabpruefung faengt den Regelfall ab. Meldet der Socket trotzdem
/// fehlende Rechte — etwa weil die Capability zwar gesetzt, aber nicht
/// vererbt ist —, soll die Meldung trotzdem sagen, worum es geht.
fn socket_fehler_deuten(schnittstelle: &str, grund: &str) -> QuellenFehler {
    let klein = grund.to_lowercase();
    if klein.contains("permission") || klein.contains("denied") || klein.contains("eperm") {
        return QuellenFehler::RechteFehlen(format!(
            "Socket auf \"{schnittstelle}\" abgelehnt: {grund}\n  \
             Das ist fast immer CAP_NET_RAW. Siehe docs/hardware.md, Abschnitt \"Rechte\"."
        ));
    }

    QuellenFehler::Zyklus(format!(
        "Socket auf \"{schnittstelle}\" nicht zu oeffnen: {grund}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Der Weg Kanalnummer → Byte → Bit → Puffer, ohne Bus.
    mod prozessabbild {
        use super::*;

        #[test]
        fn bit_setzen_und_lesen() {
            let mut bild = vec![0u8; 2];

            assert!(bit_setzen(&mut bild, 0, 0, true));
            assert_eq!(bild[0], 0b0000_0001);
            assert_eq!(bit_lesen(&bild, 0, 0), Some(true));
            assert_eq!(bit_lesen(&bild, 0, 1), Some(false));
        }

        #[test]
        fn bits_stehen_nebeneinander_ohne_sich_zu_stoeren() {
            let mut bild = vec![0u8; 1];

            assert!(bit_setzen(&mut bild, 0, 3, true));
            assert!(bit_setzen(&mut bild, 0, 7, true));
            assert_eq!(bild[0], 0b1000_1000);

            assert!(bit_setzen(&mut bild, 0, 3, false));
            assert_eq!(bild[0], 0b1000_0000);
            assert_eq!(bit_lesen(&bild, 0, 7), Some(true));
        }

        /// Das zweite Byte einer EL1809: Kanal 9 liegt dort auf Bit 0.
        #[test]
        fn zweites_byte_ist_unabhaengig_vom_ersten() {
            let mut bild = vec![0u8; 2];

            assert!(bit_setzen(&mut bild, 1, 0, true));
            assert_eq!(bild, vec![0b0000_0000, 0b0000_0001]);
        }

        #[test]
        fn ausserhalb_des_abbilds_wird_abgewiesen() {
            let mut bild = vec![0u8; 1];

            assert!(!bit_setzen(&mut bild, 5, 0, true));
            assert_eq!(bit_lesen(&bild, 5, 0), None);
        }
    }

    /// Die Zuordnung Klemme + Position → Bit im flachen Abbild, so wie
    /// `scannen` sie aufbaut — nur ohne Bus.
    mod zuordnung_der_klemmen {
        use super::*;

        use ha_klemmen::beckhoff::{el1809::EL1809, el2008::EL2008};
        use ha_klemmen::Klemmentreiber;

        /// Strang: EK1100 (0 Byte), EL1809 (2 Byte ein), EL2008 (1 Byte aus).
        /// Der Koppler belegt nichts, verschiebt also keine Versaetze.
        #[test]
        fn koppler_verschiebt_keine_versaetze() {
            let mut eingang_gesamt = 0;
            let mut ausgang_gesamt = 0;

            // EK1100 an Position 1: null Byte.
            eingang_gesamt += 0;
            ausgang_gesamt += 0;

            // EL1809 an Position 2.
            let el1809_eingang = eingang_gesamt;
            eingang_gesamt += EL1809.eingangsbytes();

            // EL2008 an Position 3.
            let el2008_ausgang = ausgang_gesamt;
            ausgang_gesamt += EL2008.ausgangsbytes();

            assert_eq!((el1809_eingang, eingang_gesamt), (0, 2));
            assert_eq!((el2008_ausgang, ausgang_gesamt), (0, 1));
        }

        /// Zwei EL1809 hintereinander: die zweite faengt bei Byte 2 an, ihr
        /// Kanal 9 landet damit auf Byte 3 Bit 0.
        #[test]
        fn zweite_gleiche_klemme_liegt_dahinter() {
            let erste = 0;
            let zweite = erste + EL1809.eingangsbytes();

            let kanal9 = EL1809.kanaele()[8];
            assert_eq!(kanal9.nummer, 9);

            assert_eq!(erste + kanal9.byte, 1);
            assert_eq!(zweite + kanal9.byte, 3);

            let mut bild = vec![0u8; 4];
            assert!(bit_setzen(
                &mut bild,
                zweite + kanal9.byte,
                kanal9.bit,
                true
            ));
            assert_eq!(bild, vec![0, 0, 0, 0b0000_0001]);
        }

        /// Kanal 8 der EL2008 an Position 3 setzt Bit 7 im ersten
        /// Ausgangsbyte — und sonst nichts.
        #[test]
        fn ausgangskanal_trifft_sein_bit() {
            let versatz = 0;
            let kanal8 = EL2008.kanaele()[7];
            let mut bild = vec![0u8; 1];

            assert!(bit_setzen(
                &mut bild,
                versatz + kanal8.byte,
                kanal8.bit,
                true
            ));
            assert_eq!(bild, vec![0b1000_0000]);
        }
    }

    mod adressen {
        use super::*;

        #[test]
        fn adresse_nennt_position_und_kanal() {
            let adresse = adresse_bauen(&QuellenId::neu("ethercat"), 3, 5);

            assert_eq!(adresse.text(), "ethercat.p3.k5");
        }

        /// Dieselbe Klemme an derselben Position ergibt dieselbe Adresse —
        /// darauf beruht, dass eine gespeicherte Konfiguration nach einem
        /// Neustart noch passt.
        #[test]
        fn adresse_ist_wiederholbar() {
            let quelle = QuellenId::neu("ethercat");

            assert_eq!(adresse_bauen(&quelle, 7, 2), adresse_bauen(&quelle, 7, 2));
            assert_ne!(adresse_bauen(&quelle, 7, 2), adresse_bauen(&quelle, 8, 2));
        }
    }

    mod vorabpruefung {
        use super::*;

        #[test]
        fn erfundene_schnittstelle_wird_erkannt_und_nennt_die_vorhandenen() {
            let fehler = schnittstelle_pruefen("gibtesnicht0");

            match fehler {
                Err(QuellenFehler::SchnittstelleFehlt(text)) => {
                    assert!(text.contains("gibtesnicht0"));
                    assert!(text.contains("Vorhanden:"), "Text war: {text}");
                }
                sonst => panic!("erwartet wurde SchnittstelleFehlt, kam: {sonst:?}"),
            }
        }

        /// `lo` gibt es auf jedem Linux.
        #[test]
        fn vorhandene_schnittstelle_geht_durch() {
            assert_eq!(schnittstelle_pruefen("lo"), Ok(()));
        }

        /// Die Deutung der Flags, ohne dass eine Karte ausgeschaltet werden
        /// muss. `0x1003` ist der Alltagsfall: UP, BROADCAST, MULTICAST.
        #[test]
        fn flags_sagen_ob_die_karte_laeuft() {
            assert_eq!(ist_eingeschaltet("0x1003\n"), Some(true));
            assert_eq!(ist_eingeschaltet("0x1002\n"), Some(false));
            // Ohne Vorsatz und ohne Zeilenende — beides soll durchgehen.
            assert_eq!(ist_eingeschaltet("1003"), Some(true));
        }

        /// Was sich nicht deuten laesst, haelt die Anlage nicht auf: dann
        /// spricht der Socket. Eine Diagnose darf keine neue Fehlerquelle sein.
        #[test]
        fn undeutbare_flags_halten_nicht_auf() {
            assert_eq!(ist_eingeschaltet("keine Zahl"), None);
            assert_eq!(ist_eingeschaltet(""), None);
        }

        /// `lo` ist auf jedem Linux eingeschaltet.
        #[test]
        fn eingeschaltete_schnittstelle_geht_durch() {
            assert_eq!(schnittstelle_eingeschaltet_pruefen("lo"), Ok(()));
        }

        /// Gibt es die Datei nicht, gilt die Pruefung als bestanden — die
        /// fehlende Schnittstelle hat ihre eigene Meldung.
        #[test]
        fn fehlende_schnittstelle_faellt_hier_nicht_durch() {
            assert_eq!(schnittstelle_eingeschaltet_pruefen("gibtesnicht0"), Ok(()));
        }

        #[test]
        fn socket_fehler_mit_permission_wird_als_rechteproblem_gedeutet() {
            let fehler = socket_fehler_deuten("eth0", "Permission denied (os error 13)");

            match fehler {
                QuellenFehler::RechteFehlen(text) => {
                    assert!(text.contains("CAP_NET_RAW"), "Text war: {text}");
                }
                sonst => panic!("erwartet wurde RechteFehlen, kam: {sonst:?}"),
            }
        }

        #[test]
        fn anderer_socket_fehler_bleibt_was_er_ist() {
            let fehler = socket_fehler_deuten("eth0", "No such device");

            assert!(matches!(fehler, QuellenFehler::Zyklus(_)));
        }
    }

    /// Die Grenze zwischen "kommt von selbst zurueck" und "aussichtslos".
    ///
    /// An ihr haengt, ob der Prozess weiterlaeuft oder endet — und damit, ob
    /// der Bediener nach einer Stoerung wieder eine Oberflaeche hat.
    mod verbrauchte_verbindung {
        use super::*;

        /// Der Fall aus dem Betrieb: der TX/RX-Thread endet, waehrend der Bus
        /// laeuft.
        ///
        /// Damit sind beide Haelften des Rahmenspeichers fort — die Aufgabe
        /// gibt sie nur bei einem geordneten Ende heraus, nicht auf dem
        /// Fehlerweg. Weiterversuchen waere aussichtslos, auch nach einem
        /// Wiedereinstecken.
        ///
        /// Der Fehler muss deshalb `endgueltig` sein. Waere er es nicht,
        /// scannte die Leiter alle 30 Sekunden weiter und das Busband
        /// verspraeche eine Wiederherstellung, die nicht mehr kommt.
        #[test]
        fn ein_beendeter_traeger_ist_aussichtslos() {
            let fehler = verbraucht_melden(TRAEGER_FORT);

            assert!(
                fehler.endgueltig(),
                "die Leiter wuerde ewig weiterversuchen: {fehler}"
            );

            let text = fehler.to_string();
            assert!(
                text.contains(TRAEGER_FORT),
                "die Meldung nennt den Grund nicht: {text}"
            );
            // Der Bediener soll im Busband lesen, dass der Neustart schon
            // laeuft — sonst steht er vor einer Seite, die wortlos verschwindet.
            assert!(
                text.contains("systemd startet ihn neu"),
                "die Meldung sagt nicht, wie es weitergeht: {text}"
            );
        }

        /// **Der Grund des Ausfalls kommt woertlich in der Meldung an.**
        ///
        /// Die Zusage, um die es hier geht: `tx_rx_task` meldet genau einmal,
        /// woran es lag, und diese Auskunft darf nicht verfallen. Vorher wurde
        /// sie mit `let _ =` weggeworfen und durch eine Vermutung ersetzt —
        /// „die Karte ist im Betrieb verschwunden" —, die im Feld falsch war:
        /// der Dienst endete mehrfach am Tag so, waehrend das Kernel-Log zu
        /// denselben Zeitpunkten kein Ereignis zur Karte zeigte.
        ///
        /// Wer diese Zeile wieder herausnimmt, nimmt die einzige Spur heraus,
        /// die dieser Fehler hinterlaesst.
        #[test]
        fn der_grund_des_ausfalls_steht_in_der_meldung() {
            let traeger = Traeger::laufend();
            assert!(traeger.laeuft());

            traeger.beendet(Some(String::from(
                "Netzwerkfehler: No buffer space available",
            )));

            assert!(!traeger.laeuft());
            let text = verbraucht_melden(&traeger.ausgefallen()).to_string();
            assert!(
                text.contains("No buffer space available"),
                "der gemeldete Grund fehlt: {text}"
            );
            assert!(text.contains(TRAEGER_FORT), "die Tatsache fehlt: {text}");
        }

        /// Endet die Aufgabe **ohne** Fehler, wird keiner erfunden.
        ///
        /// Auch das ist eine Auskunft, und zwar eine wertvolle: dann lag es
        /// nicht am Socket, und wer sucht, muss anderswo suchen.
        #[test]
        fn ein_ende_ohne_fehler_erfindet_keinen() {
            let traeger = Traeger::laufend();
            traeger.beendet(None);

            let grund = traeger.ausgefallen();
            assert!(
                grund.contains("ohne Fehler beendet"),
                "hier wurde eine Ursache erfunden: {grund}"
            );
        }

        /// Die Gegenprobe: ein gewoehnlicher Busfehler ist **nicht**
        /// aussichtslos. Sonst beendete ein verlorener Rahmen den Prozess,
        /// und im Haus fiele jedes Relais.
        #[test]
        fn ein_gewoehnlicher_busfehler_ist_es_nicht() {
            assert!(!QuellenFehler::Zyklus(String::from("kein Gerät antwortet")).endgueltig());
            assert!(!QuellenFehler::SchnittstelleFehlt(String::from("weg")).endgueltig());
            assert!(!QuellenFehler::SchnittstelleAus(String::from("aus")).endgueltig());
        }
    }
}
