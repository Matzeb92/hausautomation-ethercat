//! API-Schicht: REST fuer Befehle und Konfiguration, WebSocket fuer Live-Zustand.
//!
//! Liest das Zustandsabbild ueber den `Zustandsverteiler` und legt Befehle in
//! die Befehlsqueue — mehr Wege nach unten gibt es nicht. Ein `Schreibrecht`
//! besitzt dieses Crate nicht und kann keines herstellen; jeder Befehl von
//! aussen laeuft zwangslaeufig durch die Sicherheitsschicht.
//!
//! # Warum hier Sperren erlaubt sind
//!
//! In [`Bedienwelt`] stehen mehrere `Mutex`. Das ist kein Widerspruch zu der
//! Sorgfalt in `ha_kern::verteilung`, sondern ihr Gegenstueck: **auf beiden
//! Seiten dieser Sperren steht die Bedien-Welt.** Wartet ein HTTP-Handler auf
//! einen anderen HTTP-Handler, dauert eine Anfrage laenger — mehr nicht. Der
//! Buszyklus kommt an keiner davon vorbei, weil er sie nicht sieht.
//!
//! Die Grenze zur Echtzeit-Welt besteht ausschliesslich aus drei wartefreien
//! Dingen: dem Zeigertausch im Verteiler, der Befehlsqueue und der
//! Zuordnungspost.
//!
//! Liefert zusaetzlich die Weboberflaeche aus `web/oberflaeche/` aus. Sie ist
//! ins Binary eingebettet; die Gruende stehen in [`oberflaeche`].

mod dimmwert;
mod oberflaeche;
mod position;
mod rest;
pub mod stimmigkeit;
mod ws;
mod zeit;
mod zeitplan;
pub mod zugang;

/// Der Router mit allen Endpunkten.
///
/// Oeffentlich, damit die Endpunkte ohne Socket und ohne echten Buszyklus
/// geprueft werden koennen — und weil er die eigentliche Schnittstelle dieses
/// Crates ist.
pub use rest::wege;

/// Nimmt ein Scanergebnis auf, das der Zyklus von sich aus gemeldet hat.
///
/// Im Betrieb ruft der Wachposten das im eigenen Takt; oeffentlich ist es,
/// damit der Weg ohne laufenden Server pruefbar bleibt.
pub use rest::scanergebnis_aufnehmen;

/// Ein einzelner Durchgang des Zeitplan-Taktgebers.
///
/// Im Betrieb ruft die Aufgabe das jede Sekunde; oeffentlich ist es, damit der
/// Weg von einer Uhrzeit zu einem Befehl ohne laufenden Server und ohne Warten
/// pruefbar bleibt.
pub use zeitplan::schritt as zeitplan_schritt;

use std::collections::BTreeMap;
use std::future::IntoFuture;
use std::net::{SocketAddr, TcpListener};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::sync::broadcast;

use ha_geraete::{Geraeteart, Rolle};
use ha_kern::ablehnung::Ablehnungsbuch;
use ha_kern::analog::{Analogausgang, Analoggrenzen};
use ha_kern::befehl::{Absender, Fahrtrichtung};
use ha_kern::datenpunkt::{DatenpunktId, Tausendstel};
use ha_kern::fahrpaar::{Fahrpaar, Fahrpaare};
use ha_kern::fahrstrecke::{Positionsgrund, Positionslage, Promille, UNTEN};
use ha_kern::quelle::{Busaufsicht, Geraetefund, Kanalfund, Scanauftrag};
use ha_kern::verteilung::{Betriebszaehler, Zustandsverteiler};
use ha_kern::zuordnung::{Konfigurationsstand, Standgeber, Zuordnung};
use ha_konfiguration::{Abgleich, KonfigFehler, Konfiguration};

use crate::zugang::Zugang;

/// Abholtakt, mit dem die Bedien-Welt beim Verteiler nachsieht.
///
/// Der Zyklus ruft niemanden. Er legt seinen Stand hin und geht weiter; wer ihn
/// haben will, holt ihn. Der Preis sind bis zu 20 ms Verzoegerung zum Panel —
/// unmerklich. Der Gegenwert ist, dass es zwischen den beiden Welten keinen
/// Weckruf gibt, der verloren gehen koennte, und keine Warteschlange, die der
/// Zyklus verwalten muesste.
///
/// Das "kein Polling" aus `docs/oberflaeche.md` bleibt gewahrt, wo es gilt: der
/// Browser wird bedient, er fragt nicht.
const ABHOLTAKT: Duration = Duration::from_millis(20);

/// Wie lange auf das Ergebnis eines angeforderten Bus-Scans gewartet wird.
///
/// Grosszuegig: ein EtherCAT-Scan fuehrt den Bus durch INIT zurueck nach OP und
/// braucht dafuer Sekunden.
const SCAN_ZEITGRENZE: Duration = Duration::from_secs(30);

/// Wie oft die Bedien-Welt nachsieht, ob ein Scanergebnis liegen geblieben ist.
///
/// Gemeint sind die **unaufgeforderten**: nach einer Busstoerung scannt der
/// Zyklus von sich aus. Ein Viertel einer Sekunde reicht dafuer — bis dahin
/// laeuft der Bus ohnehin erst wieder an, und in einem ruhigen Haus kostet der
/// Durchgang eine atomare Leseoperation.
const SCAN_WACHTAKT: Duration = Duration::from_millis(250);

/// Wie viele Nachrichten ein WebSocket-Client zurueckhaengen darf.
///
/// Wer mehr verpasst, wird abgehaengt und holt sich beim Neuverbinden ein
/// Vollbild. Ein langsamer Browser darf die uebrigen nicht ausbremsen — und den
/// Zyklus erreicht das ohnehin nicht, weil zwischen ihm und dieser
/// Warteschlange der Verteiler steht.
const LIVE_PUFFER: usize = 64;

/// Wie oft die Bedien-Welt nachsieht, ob die Echtzeit-Welt noch lebt.
///
/// Ein gepolltes Flag statt eines Weckrufs, und das ist hier die richtige
/// Richtung: 100 ms Verzoegerung beim **Beenden** merkt niemand, und ein Flag
/// kann — anders als ein Weckruf — nicht verloren gehen. Genau auf diesem Weg
/// waere ein verlorenes Signal am teuersten: es hiesse, dass ein Webserver
/// ohne Buszyklus weiterlaeuft.
const ENDE_PRUEFTAKT: Duration = Duration::from_millis(100);

/// Wie lange die Laufzeit beim Beenden noch aufraeumen darf.
///
/// Begrenzt statt unbegrenzt: eine haengende Aufgabe darf den Prozess nicht am
/// Leben halten. Ein Prozess, der nicht endet, sieht fuer systemd gesund aus
/// und wird nicht neu gestartet.
const ABSCHALTFRIST: Duration = Duration::from_secs(2);

/// Alles, was die Bedien-Welt besitzt.
pub struct Bedienwelt {
    konfiguration: Mutex<Konfiguration>,
    verteiler: Arc<Zustandsverteiler>,
    zaehler: Arc<Betriebszaehler>,
    befehle: Absender,
    standgeber: Standgeber,
    scanauftrag: Arc<Scanauftrag>,
    aufsicht: Arc<Busaufsicht>,
    /// Warum der Zyklus zuletzt einen Befehl abgelehnt hat.
    ///
    /// Der Zaehler daneben sagt **dass**, dieses Buch sagt **warum**. Gelesen
    /// wird es im Abholtakt von [`ws::verteilen`] — dort faellt eine gestiegene
    /// Nummer auf, und der Grund geht als Meldung an alle Browser.
    ablehnungen: Arc<Ablehnungsbuch>,
    bus: Bus,
    /// Nummer des zuletzt verarbeiteten Scanergebnisses.
    ///
    /// Nicht jeder Scan wird angefordert: nach einer Busstoerung scannt der
    /// Zyklus von sich aus, um zurueckzukommen. Damit ein solches Ergebnis
    /// **genau einmal** in Datenbank und Zuordnung landet — vom Wachposten
    /// oder vom wartenden Handler, wer zuerst kommt —, wird hier vermerkt, was
    /// schon verarbeitet ist.
    verarbeiteter_scan: Mutex<u64>,
    /// Die Zuordnung, die zuletzt an den Zyklus ging. Die Bedien-Welt baut sie,
    /// also kennt sie sie auch — der Zyklus wird dafuer nie befragt.
    zuordnung: Mutex<Arc<Zuordnung>>,
    /// Die Fahrpaare, die zuletzt an den Zyklus gingen.
    ///
    /// Aus demselben Grund hier wie die Zuordnung, und mit einem zweiten dazu:
    /// diese Schicht weist damit **beim Anlegen** ab, was die
    /// Sicherheitsschicht spaeter zur Laufzeit ablehnen wuerde. Weil beide
    /// dieselbe Auskunft benutzen — `Fahrpaare::gebunden` —, koennen sie nicht
    /// auseinanderlaufen.
    fahrpaare: Mutex<Arc<Fahrpaare>>,
    /// Das letzte Scanergebnis und der letzte Abgleich, fuer die
    /// Konfigurations- und die Diagnoseansicht.
    letzter_scan: Mutex<Vec<Kanalfund>>,
    /// Der Strang aus demselben Scan: jedes Geraet, auch das ohne Kanaele.
    ///
    /// **Nur hier und nicht in der Datenbank.** Der Strang ist eine Beobachtung
    /// des Busses; in der Datenbank steht, was der Nutzer ueber seine Anlage
    /// weiss. Stuende er dort, naehme ihn der Export mit, und eine eingespielte
    /// Sicherung von gestern zeigte den Schaltschrank von gestern — mit einer
    /// Klemme, die seither getauscht ist.
    ///
    /// Vor dem ersten gelungenen Scan ist er leer, und die Diagnose sagt das:
    /// „noch nicht gescannt" ist etwas anderes als „nichts am Bus".
    letzter_strang: Mutex<Vec<Geraetefund>>,
    letzter_abgleich: Mutex<Abgleich>,
    /// Steigt mit jeder Aenderung an der Konfiguration.
    ///
    /// # Wofuer ein Zaehler neben dem Konfigurationsstand
    ///
    /// Weil nicht jede Aenderung im Zyklus sichtbar wird. Wer „von Hand
    /// verstellbar" umstellt, aendert weder Zuordnung noch Fahrpaare — der
    /// Stand, den der Zyklus zurueckmeldet, sieht danach genauso aus wie
    /// vorher. Wer sich allein daran ausrichtet, merkt die Aenderung nie.
    ///
    /// Das ist im Betrieb aufgefallen: der Beobachter der Antriebspositionen
    /// nahm einen frisch umgestellten Antrieb erst nach einem Neustart auf,
    /// und bis dahin ueberlebte dessen Position keinen — genau die Funktion,
    /// die gerade eingeschaltet worden war.
    konfigurationszaehler: AtomicU64,
    /// Was die Oberflaeche ueber die Zeitplaene weiss.
    ///
    /// Gefuellt vom Taktgeber, gelesen vom WebSocket-Verteiler. Siehe
    /// [`zeitplan::Zeitplantafel`].
    zeitplantafel: zeitplan::Zeitplantafel,
    /// Der Zugriffsschutz vor der Konfiguration. Siehe [`crate::zugang`].
    zugang: Zugang,
    live: broadcast::Sender<String>,
}

/// Der eine Bus, den die Laufzeit bedient.
#[derive(Debug, Clone)]
pub struct Bus {
    pub id: i64,
    pub quellen_id: String,
    /// Der Takt, mit dem der Buszyklus faehrt — der **Sollwert**, nicht eine
    /// Messung.
    ///
    /// # Warum die Diagnose ihn braucht
    ///
    /// Weil die gemessenen Zahlen ohne ihn nichts bedeuten. Eine laengste
    /// Taktluecke von 40 ms ist bei 5 ms Takt ein Alarm und bei 50 ms Takt
    /// belanglos. Er kommt von `ha-dienst`, wo er festgelegt wird; ihn hier
    /// noch einmal hinzuschreiben hiesse, zwei Zahlen zu pflegen, die
    /// auseinanderlaufen koennen.
    pub takt: Duration,
}

impl Bedienwelt {
    #[allow(clippy::too_many_arguments)]
    pub fn neu(
        konfiguration: Konfiguration,
        verteiler: Arc<Zustandsverteiler>,
        zaehler: Arc<Betriebszaehler>,
        befehle: Absender,
        standgeber: Standgeber,
        scanauftrag: Arc<Scanauftrag>,
        aufsicht: Arc<Busaufsicht>,
        ablehnungen: Arc<Ablehnungsbuch>,
        bus: Bus,
        zuordnung: Zuordnung,
        fahrpaare: Fahrpaare,
        funde: Vec<Kanalfund>,
        strang: Vec<Geraetefund>,
        abgleich: Abgleich,
    ) -> Arc<Self> {
        // Kann die Zeile nicht gelesen werden, gilt die Anlage als geschuetzt:
        // ein Zugang, der bei einem Lesefehler aufgeht, ist keiner. Die
        // Oberflaeche sagt dann beim Anmelden, was los ist.
        let geschuetzt = konfiguration.pin_gesetzt().unwrap_or(true);
        // Jetzt festhalten und nicht bei der ersten Anfrage: sonst waere „seit
        // dem Neustart um" der Zeitpunkt, an dem der erste Browser vorbeikam.
        gestartet_am();
        let (live, _) = broadcast::channel(LIVE_PUFFER);
        let verarbeiteter_scan = scanauftrag.stand();
        Arc::new(Self {
            konfiguration: Mutex::new(konfiguration),
            verteiler,
            zaehler,
            befehle,
            standgeber,
            scanauftrag,
            aufsicht,
            ablehnungen,
            bus,
            verarbeiteter_scan: Mutex::new(verarbeiteter_scan),
            zuordnung: Mutex::new(Arc::new(zuordnung)),
            fahrpaare: Mutex::new(Arc::new(fahrpaare)),
            letzter_scan: Mutex::new(funde),
            letzter_strang: Mutex::new(strang),
            letzter_abgleich: Mutex::new(abgleich),
            konfigurationszaehler: AtomicU64::new(0),
            zeitplantafel: zeitplan::Zeitplantafel::neu(),
            zugang: Zugang::neu(geschuetzt),
            live,
        })
    }

    /// Baut den Konfigurationsstand neu aus Datenbank und letztem Scan und
    /// schickt ihn an den Zyklus.
    ///
    /// Nach jeder Aenderung aufzurufen, die den Zusammenhang von Datenpunkt und
    /// Kanal beruehrt: Benennen, Loesen, Import, Scan — und nach jeder
    /// Aenderung an den Verknuepfungen.
    ///
    /// **Zuordnung, Verknuepfungen und Fahrpaare gehen zusammen hinunter.**
    /// Verknuepfungen und Fahrpaare nennen Datenpunkte beim Namen, und die
    /// Namen vergibt die Zuordnung; getrennt verschickt gaebe es ein Fenster,
    /// in dem eine Verknuepfung auf einen Namen zeigt, den es gerade nicht
    /// gibt — und bei einem Fahrpaar waere dieses Fenster ein Antrieb ohne
    /// Verriegelung.
    fn stand_erneuern(&self) -> Result<(), rest::Fehler> {
        let funde = sperren(&self.letzter_scan).clone();
        let konfiguration = sperren(&self.konfiguration);
        let zuordnung = konfiguration.zuordnung_aufbauen(
            &ha_kern::datenpunkt::QuellenId::neu(&self.bus.quellen_id),
            &funde,
        )?;
        let verknuepfungen = konfiguration.verknuepfungen_aufbauen()?;
        let fahrpaare = fahrpaare_aufbauen(&konfiguration)?;
        let grenzen = analoggrenzen_aufbauen(&konfiguration)?;
        drop(konfiguration);

        *sperren(&self.zuordnung) = Arc::new(zuordnung.clone());
        *sperren(&self.fahrpaare) = Arc::new(fahrpaare.clone());
        // Kommt der Zyklus nicht mehr an, laeuft die Bedien-Welt weiter — sie
        // kann dem Nutzer immer noch sagen, was los ist.
        let _ = self.standgeber.senden(Konfigurationsstand {
            zuordnung,
            verknuepfungen,
            fahrpaare,
            grenzen,
        });
        // Auch fuer die Aenderungen, die im Zyklus gar nicht ankommen — siehe
        // `konfigurationszaehler`.
        self.konfigurationszaehler.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    /// Vermerkt eine Aenderung, die den **Zyklus nichts angeht**.
    ///
    /// Die Umrechnung eines Messwertgeraets etwa: sie beschriftet eine Anzeige
    /// und beruehrt keinen Ausgang. Einen Konfigurationsstand dafuer
    /// hinunterzuschicken waere ein Stand, in dem sich nichts geaendert hat —
    /// und ein Anstoss, den der Zyklus verarbeiten muesste, ohne dass er etwas
    /// davon hat.
    ///
    /// Der Zaehler steigt trotzdem: die Bedienseite muss die Kachel neu
    /// beschriften, und sie erfaehrt davon nur hierueber.
    pub(crate) fn konfiguration_geaendert(&self) {
        self.konfigurationszaehler.fetch_add(1, Ordering::Relaxed);
    }

    /// Steht auf einer anderen Zahl, sobald sich an der Konfiguration etwas
    /// geaendert hat. Fuer Aufgaben, die daraufhin nachlesen muessen.
    fn konfigurationszaehler(&self) -> u64 {
        self.konfigurationszaehler.load(Ordering::Relaxed)
    }

    /// Der Zugriffsschutz.
    ///
    /// Oeffentlich nur fuer Tests: dass eine Sitzung nach ihrer Frist nicht
    /// mehr gilt, laesst sich sonst nur durch Warten zeigen.
    pub fn zugang(&self) -> &Zugang {
        &self.zugang
    }

    /// Derselbe Zaehler, von aussen lesbar.
    ///
    /// Nur fuer Tests: eine Aenderung, die im Zyklus **nicht** sichtbar wird,
    /// laesst sich sonst an keiner Stelle nachweisen — und genau die ist im
    /// Betrieb durchgerutscht.
    pub fn konfigurationszaehler_fuer_test(&self) -> u64 {
        self.konfigurationszaehler()
    }

    /// Legt einen gespeicherten Antriebsstand in die Datenbank.
    ///
    /// Nur fuer Tests: im Betrieb schreibt ihn [`position::sichern`] aus dem
    /// laufenden Stand, und ein Test ohne Buszyklus hat keinen. Ohne diesen Weg
    /// liesse sich nicht pruefen, dass der Satz auch wirklich in `/api/geraete`
    /// ankommt — die eine Stelle, an der die Detailansicht ihn herbekommt.
    pub fn antriebsposition_sichern_fuer_test(
        &self,
        geraet_id: i64,
        position: Option<i64>,
        richtung: Option<&str>,
        zeitpunkt: i64,
    ) -> Result<(), KonfigFehler> {
        sperren(&self.konfiguration)
            .antriebsposition_sichern(geraet_id, position, richtung, zeitpunkt)
    }

    fn zuordnung(&self) -> Arc<Zuordnung> {
        Arc::clone(&sperren(&self.zuordnung))
    }

    fn fahrpaare(&self) -> Arc<Fahrpaare> {
        Arc::clone(&sperren(&self.fahrpaare))
    }
}

/// Baut die gegenlaeufigen Paare, die die Sicherheitsschicht verriegelt.
///
/// # Warum das hier steht und nicht in `ha-konfiguration`
///
/// Dort stehen Geraeteart und Rollen als **Text**, und jenes Crate deutet ihn
/// nicht — nach den Abhaengigkeitsregeln kennt es `ha-geraete` gar nicht.
/// `ha-api` ist die Stelle, an der beide zusammenkommen, dieselbe wie bei
/// `rest::geraet_pruefen`. Hinunter geht danach wieder nur, was `ha-kern`
/// kennt: zwei Datenpunktnamen und eine Dauer.
///
/// **Nicht gefiltert wird gegen das Scanergebnis**, aus demselben Grund wie bei
/// den Verknuepfungen: ein Paar, dessen Kanaele gerade nicht am Bus haengen,
/// kostet nichts — geschrieben wird ohnehin nur, was in der Zuordnung steht.
///
/// Oeffentlich, weil `ha-dienst` sie beim Anlauf braucht: die Verriegelung muss
/// ab dem ersten Takt gelten und nicht erst ab der ersten Umkonfiguration.
pub fn fahrpaare_aufbauen(konfiguration: &Konfiguration) -> Result<Fahrpaare, KonfigFehler> {
    let paare = konfiguration
        .geraete()?
        .iter()
        .filter_map(|zeile| {
            fahrpaar_aus(
                &zeile.art,
                &zeile.rollen,
                zeile.abschaltgrenze_ms,
                zeile.fahrdauer_ms,
                String::as_str,
            )
        })
        .collect();

    Ok(Fahrpaare::neu(paare))
}

/// Baut die Bereiche, auf die die Sicherheitsschicht Analogausgaenge kappt.
///
/// # Warum das hier steht und nicht in `ha-konfiguration`
///
/// Aus demselben Grund wie [`fahrpaare_aufbauen`]: hinunter geht nur, was
/// `ha-kern` kennt — ein Datenpunktname und zwei Zahlen. Die Einheit bleibt
/// oben; sie ist Beschriftung und keine Rechengroesse.
///
/// # Warum jeder benannte Analogausgang aufgenommen wird
///
/// Auch der **ohne** eingetragene Grenzen. Das ist der Unterschied, aus dem
/// die Sicherheitsschicht ihre Antwort zieht: „analog, aber ohne Grenze"
/// heisst „nimmt keinen Wert an", waehrend „gar kein Analogausgang" hiesse,
/// dass ein gewoehnlicher Schaltbefehl ihn erreicht. Fiele er hier heraus,
/// waere ein Dimmer ohne Grenzwerte schaltbar — genau der Weg, den Regel 5
/// zumacht.
///
/// Ein Ausgang ohne Grenzen kommt deshalb mit einem Bereich herunter, den
/// [`Analoggrenzen::neu`] verwirft: `min` ueber `max`. Das ist kein Trick,
/// sondern dieselbe Aussage in der Sprache der unteren Schicht — sie kennt
/// „unbrauchbare Grenze" und behandelt sie genau so, wie sie behandelt werden
/// muss.
///
/// **Nicht gefiltert wird gegen das Scanergebnis**, aus demselben Grund wie bei
/// den Fahrpaaren: ein Ausgang, der gerade nicht am Bus haengt, kostet nichts.
///
/// Oeffentlich, weil `ha-dienst` sie beim Anlauf braucht: Regel 5 muss ab dem
/// ersten Takt gelten und nicht erst ab der ersten Umkonfiguration.
pub fn analoggrenzen_aufbauen(
    konfiguration: &Konfiguration,
) -> Result<Analoggrenzen, KonfigFehler> {
    let ausgaenge = konfiguration
        .analogausgaenge()?
        .into_iter()
        .map(|zeile| match (zeile.grenze_min, zeile.grenze_max) {
            (Some(min), Some(max)) => Analogausgang {
                datenpunkt: DatenpunktId::neu(zeile.datenpunkt),
                min: Tausendstel::neu(min),
                max: Tausendstel::neu(max),
            },
            // Ohne Grenzen: bekannt als Analogausgang, ohne brauchbaren
            // Bereich. Siehe oben.
            _ => Analogausgang {
                datenpunkt: DatenpunktId::neu(zeile.datenpunkt),
                min: Tausendstel::neu(1),
                max: Tausendstel::NULL,
            },
        })
        .collect();

    Ok(Analoggrenzen::neu(ausgaenge))
}

/// Wo die Antriebe beim letzten Lauf standen — und wo nicht, warum nicht.
///
/// # Wann ein gespeicherter Stand gilt
///
/// **Ein Rollladen ohne Handkurbel kann sich ohne Strom nicht bewegen.** Faellt
/// der Rechner aus, schalten die Klemmen ihre Ausgaenge nach etwa 100 ms per
/// Watchdog ab; danach steht der Behang, gleich wie lange der Ausfall dauert.
/// Was gespeichert war, gilt also weiter — es kommt nicht darauf an, ob der
/// Ausfall zehn Sekunden oder zehn Tage her ist.
///
/// Drei Dinge muessen halten, damit ein Satz durchkommt:
///
/// 1. **Das Geraet laesst sich nicht von Hand verstellen.** Sonst kann jemand
///    zwischen zwei Laeufen gekurbelt haben, und die Zahl waere geraten.
///    Andernfalls: [`Positionsgrund::SeitNeustart`].
/// 2. **Der Antrieb hat eine gemessene Fahrdauer.** Ohne sie gibt es ueberhaupt
///    keine Groesse, in der eine Position ausgedrueckt waere.
///    Andernfalls: [`Positionsgrund::FahrdauerFehlt`].
/// 3. **Es gibt einen Satz mit Position.** Kein Satz oder `NULL` heisst: noch
///    nie referenziert. Andernfalls: [`Positionsgrund::NieReferenziert`].
///
/// **Dass der Antrieb dabei stillstand, gehoert nicht mehr dazu.** Diese
/// Bedingung hat drei Jahre lang Positionen weggeworfen, die noch stimmten:
/// wer waehrend einer Fahrt abstuerzt, verliert nicht die Position, sondern
/// hoechstens den letzten Prozentschritt. Statt zu verwerfen bekommt so ein
/// Satz einen Zuschlag — siehe [`zuschlag`].
///
/// Die eine Ausnahme ist der Satz aus einer Anlage von **vor** Schemaversion
/// 12: er traegt die Fahrtmarke, aber keine Richtung, und ohne Richtung laesst
/// sich nicht zuschlagen. Das trifft jede Anlage hoechstens einmal, beim ersten
/// Start nach dem Update, und auch nur dann, wenn beim letzten Herunterfahren
/// gerade etwas fuhr.
///
/// # Warum das hier steht und nicht in `ha-konfiguration`
///
/// Aus demselben Grund wie [`fahrpaare_aufbauen`]: Bedingung 2 haengt an der
/// Geraeteart, und die steht dort als Text, den jenes Crate nicht deutet.
/// Hinunter geht danach wieder nur, was `ha-kern` kennt — ein Datenpunktname
/// und eine Lage.
pub fn startlagen_lesen(
    konfiguration: &Konfiguration,
) -> Result<BTreeMap<DatenpunktId, Positionslage>, KonfigFehler> {
    let gespeichert: BTreeMap<i64, ha_konfiguration::AntriebspositionZeile> = konfiguration
        .antriebspositionen()?
        .into_iter()
        .map(|zeile| (zeile.geraet_id, zeile))
        .collect();

    let mut lagen = BTreeMap::new();
    for geraet in konfiguration.geraete()? {
        // Eine Art, die dieser Programmstand nicht kennt, wird uebersprungen
        // statt geraten — wie beim Fahrpaar. Sie kommt gar nicht erst vor:
        // einen Grund zu nennen hiesse, ueber ein Geraet zu urteilen, das
        // dieser Programmstand nicht beurteilen kann.
        if !Geraeteart::aus_text(&geraet.art).is_ok_and(Geraeteart::fahrbar) {
            continue;
        }
        let Some(auf) = geraet.rollen.get(Rolle::Auf.als_text()) else {
            continue;
        };
        lagen.insert(
            DatenpunktId::neu(auf),
            startlage_deuten(&geraet, gespeichert.get(&geraet.id)),
        );
    }
    Ok(lagen)
}

/// Was von einem Geraet und seinem gespeicherten Satz beim Start uebrigbleibt.
///
/// Getrennt von der Schleife, damit sich die Regel ohne Datenbank pruefen
/// laesst — und damit jeder Zweig **eine** Antwort gibt statt eines `continue`,
/// hinter dem man den Grund nicht mehr sieht.
fn startlage_deuten(
    geraet: &ha_konfiguration::GeraetZeile,
    satz: Option<&ha_konfiguration::AntriebspositionZeile>,
) -> Positionslage {
    if geraet.von_hand_verstellbar {
        return Positionslage::Unbekannt(Positionsgrund::SeitNeustart);
    }
    // Nur ein positiver Wert ist eine Messung — wie in `fahrpaar_aus`.
    let Some(fahrdauer_ms) = geraet.fahrdauer_ms.filter(|wert| *wert > 0) else {
        return Positionslage::Unbekannt(Positionsgrund::FahrdauerFehlt);
    };
    let Some(position) = satz.and_then(|zeile| zeile.position) else {
        return Positionslage::Unbekannt(Positionsgrund::NieReferenziert);
    };
    // Geklemmt statt abgewiesen: eine Zahl ausserhalb des Wegs kann diese
    // Anwendung nicht herstellen, und faende sich doch eine, ist die
    // naechstgelegene Endlage die vernuenftigste Deutung.
    let position = position.clamp(0, i64::from(UNTEN)) as Promille;

    let richtung = satz
        .and_then(|zeile| zeile.richtung.as_deref())
        .and_then(Fahrtrichtung::aus_text);
    match (satz.is_some_and(|zeile| zeile.fuhr), richtung) {
        (true, Some(richtung)) => Positionslage::Bekannt(zuschlag(
            position,
            richtung,
            Duration::from_millis(fahrdauer_ms as u64),
        )),
        // Fuhr, aber ohne Richtung: ein Satz aus einer Anlage von vor
        // Schemaversion 12. Ohne Richtung laesst sich nicht zuschlagen, und
        // symmetrisch zuzuschlagen waere in einer der beiden Richtungen die
        // unsichere Annahme.
        (true, None) => Positionslage::Unbekannt(Positionsgrund::FahrtUnterbrochen),
        (false, _) => Positionslage::Bekannt(position),
    }
}

/// Rueckt eine Position, die aus einer laufenden Fahrt stammt, auf die
/// unsichere Seite.
///
/// # Woraus sich der Zuschlag zusammensetzt
///
/// Aus den beiden einzigen Wegstuecken, die zwischen dem gespeicherten Satz
/// und dem Stillstand noch liegen koennen:
///
/// - **[`position::SCHREIBSCHRITT`]** — so alt darf der Satz hoechstens sein,
///   denn spaetestens nach einem Prozent Fahrweg wird der naechste geschrieben.
/// - **[`position::WATCHDOG_ABSCHALTUNG`]** — so weit laeuft der Antrieb nach
///   dem Ausfall des Rechners noch, bis die Klemme abschaltet. Bei zwanzig
///   Sekunden Fahrdauer ein halbes Prozent, bei einer schnellen Markise mehr;
///   deshalb wird es aus der Fahrdauer gerechnet und nicht geschaetzt.
///
/// # Warum in Fahrtrichtung und nicht dagegen
///
/// Weil das die Annahme ist, die nichts verspricht, was nicht gehalten werden
/// kann. Wer abwaerts fuhr, steht **hoechstens** so tief wie hier gerechnet —
/// und wenn die Anlage einen Behang tiefer meldet als er ist, faehrt sie beim
/// naechsten Ziel zu frueh los und zu kurz, statt eine Verdunkelung zu
/// versprechen, die gar nicht steht.
///
/// An der Endlage wird geklemmt: weiter als bis zum Anschlag kommt niemand.
fn zuschlag(position: Promille, richtung: Fahrtrichtung, fahrdauer: Duration) -> Promille {
    let nachlauf = if fahrdauer.is_zero() {
        0
    } else {
        (f64::from(UNTEN) * position::WATCHDOG_ABSCHALTUNG.as_secs_f64() / fahrdauer.as_secs_f64())
            .round()
            .clamp(0.0, f64::from(UNTEN)) as Promille
    };
    let weite = position::SCHREIBSCHRITT.saturating_add(nachlauf);
    match richtung {
        // Aufwaerts endet an `OBEN`, und das ist null — `saturating_sub` haelt
        // dort von selbst an.
        Fahrtrichtung::Auf => position.saturating_sub(weite),
        Fahrtrichtung::Ab => position.saturating_add(weite).min(UNTEN),
    }
}

/// Das Fahrpaar, das ein einzelnes Geraet beschreibt — oder `None`, wenn es
/// keinen Antrieb beschreibt.
///
/// # Warum das eine eigene Funktion ist und nicht in der Schleife steht
///
/// Zwei Stellen brauchen dieselbe Antwort auf „gehoert dieser Datenpunkt zu
/// einem Antrieb": der laufende Stand ueber [`fahrpaare_aufbauen`] — und der
/// Import einer Sicherung, deren Geraete noch gar nicht in der Datenbank
/// stehen. Stuende die Regel zweimal da, liesse die eine Fassung irgendwann ein
/// Backup durch, das die andere im Betrieb nicht ausfuehrt.
///
/// Absichtlich ueber die **Textfelder** statt ueber einen gemeinsamen Typ:
/// `GeraetZeile` und `StandGeraet` sind zwei Sichten auf dieselben drei
/// Angaben, und einen dritten Typ dazwischen zu erfinden waere mehr Bau als
/// Nutzen. Wie man aus einem Rolleneintrag den Namen bekommt, sagt `name` —
/// die eine Stelle, an der sich die beiden Sichten unterscheiden.
pub(crate) fn fahrpaar_aus<W>(
    art: &str,
    rollen: &std::collections::BTreeMap<String, W>,
    abschaltgrenze_ms: i64,
    fahrdauer_ms: Option<i64>,
    name: impl Fn(&W) -> &str,
) -> Option<Fahrpaar> {
    // Eine Art, die dieser Programmstand nicht kennt, wird uebersprungen statt
    // geraten — sie kann nur aus einer neueren Konfiguration stammen.
    let art = Geraeteart::aus_text(art).ok()?;
    if !art.fahrbar() {
        return None;
    }
    // Ein Antrieb, dem eine Richtung fehlt, bekommt kein Paar. Anlegen laesst
    // er sich so nicht (`rollen_pruefen`); wer ihn an der Oberflaeche vorbei
    // herstellt, soll ihn stillstehen sehen.
    let auf = rollen.get(Rolle::Auf.als_text())?;
    let ab = rollen.get(Rolle::Ab.als_text())?;

    Some(Fahrpaar {
        auf: DatenpunktId::neu(name(auf)),
        ab: DatenpunktId::neu(name(ab)),
        // Ein unsinniger Wert kann hier nicht mehr ankommen — `geraet_aendern`
        // weist ihn ab —, und faende sich doch einer in der Datenbank, hiesse
        // `0` schlicht: dieser Antrieb faehrt nicht.
        abschaltgrenze: Duration::from_millis(abschaltgrenze_ms.max(0) as u64),
        // Nur ein **positiver** Wert ist eine Messung. Null oder negativ kann
        // `geraet_aendern` nicht mehr herstellen; faende sich doch einer in
        // der Datenbank, ist „nicht gemessen" die richtige Antwort und nicht
        // ein Nenner, mit dem sich nicht rechnen laesst.
        fahrdauer: fahrdauer_ms
            .filter(|wert| *wert > 0)
            .map(|wert| Duration::from_millis(wert as u64)),
    })
}

/// Belegt die Adresse, auf der bedient wird.
///
/// # Warum das getrennt vom Bedienen ist
///
/// **Ein belegter Port ist der Riegel gegen zwei Master am selben Bus.** Auf
/// demselben Rechner koennen ein Dienst und ein Entwicklungslauf stehen, und
/// zwei EtherCAT-Master an einem Strang gehen nicht. Wer zuerst da ist, hat die
/// Adresse; der zweite scheitert hier — **bevor** er die Quelle anfasst und den
/// Strang durch INIT nach OP faehrt, was im ganzen Haus die Ausgaenge umlegt.
///
/// Deshalb wird die Adresse als Erstes belegt und der fertige Horcher
/// weitergereicht, statt sie erst beim Starten des Servers zu belegen. Eine
/// Warnung in der Anleitung liest niemand im falschen Moment.
pub fn adresse_belegen(adresse: SocketAddr) -> Result<TcpListener, String> {
    let horcher = TcpListener::bind(adresse)
        .map_err(|fehler| format!("{adresse} nicht belegbar: {fehler}"))?;
    horcher
        .set_nonblocking(true)
        .map_err(|fehler| format!("{adresse} nicht auf nichtblockierend stellbar: {fehler}"))?;
    Ok(horcher)
}

/// Startet den Webserver auf einem bereits belegten Horcher. Kehrt erst
/// zurueck, wenn er endet.
///
/// Bringt seine eigene Laufzeit mit: der Aufrufer ist `ha-dienst` und damit ein
/// gewoehnliches Programm ohne `async`. Der Buszyklus laeuft in einem eigenen,
/// ganz normalen Thread und weiss von alldem nichts.
///
/// # Die beiden Welten leben und sterben gemeinsam
///
/// `weiterlaufen` ist das gemeinsame Lebenszeichen, und es wirkt in **beide**
/// Richtungen:
///
/// - **Faellt es**, weil der Buszyklus gegangen ist, hoert dieser Server auf.
///   Ein Webserver ohne Bus antwortet zwar noch, kann aber nichts mehr: jeder
///   Schaltbefehl endete in "Echtzeit-Welt nimmt keine Befehle mehr entgegen".
///   Von aussen saehe der Prozess gesund aus, und systemd startete ihn nicht
///   neu.
/// - **Kehrt diese Funktion zurueck**, gleich ob mit Fehler oder ohne, wird es
///   zurueckgesetzt. Sonst bediente ein Zyklus ohne jede Bedienmoeglichkeit
///   weiter den echten Bus — der gefaehrlichere der beiden Faelle.
///
/// # Kein geordnetes Schliessen der Verbindungen
///
/// Bewusst ohne `with_graceful_shutdown`: das wartet, bis alle Verbindungen
/// geschlossen sind, und ein WebSocket schliesst sich von selbst nie. Ein
/// einziger offener Browser wuerde das Beenden also unbegrenzt aufhalten —
/// genau die Haengepartie, um die es hier geht. Ist der Zyklus fort, gibt es
/// ohnehin nichts mehr auszuliefern.
pub fn bedienen(
    bedienwelt: Arc<Bedienwelt>,
    horcher: TcpListener,
    weiterlaufen: Arc<AtomicBool>,
) -> Result<(), String> {
    let laufzeit = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|fehler| format!("Laufzeit nicht startbar: {fehler}"))?;

    let signal = Arc::clone(&weiterlaufen);
    let ergebnis = laufzeit.block_on(async move {
        // Der Abholtakt laeuft, solange der Server laeuft.
        tokio::spawn(ws::verteilen(Arc::clone(&bedienwelt)));
        // Ebenso der Wachposten fuer Scans, die der Zyklus von sich aus
        // gemacht hat — nach einer Busstoerung.
        tokio::spawn(rest::scans_beobachten(Arc::clone(&bedienwelt)));
        // Und der Beobachter, der die Position der Antriebe ueber einen
        // Neustart rettet. Er schreibt an den Flanken einer Fahrt, nicht im
        // Takt; die Gruende stehen in `position`.
        tokio::spawn(position::sichern(Arc::clone(&bedienwelt)));
        tokio::spawn(dimmwert::merken(Arc::clone(&bedienwelt)));
        // Und der Taktgeber der Zeitplaene. Er sieht jede Sekunde nach, was
        // faellig ist, und legt daneben hin, was die Oberflaeche zeigen soll.
        tokio::spawn(zeitplan::takten(Arc::clone(&bedienwelt)));

        // Der Horcher ist schon belegt; hier bekommt er nur den Reaktor der
        // Laufzeit. Das muss innerhalb von `block_on` geschehen, weil es
        // ausserhalb keinen gibt.
        let horcher = tokio::net::TcpListener::from_std(horcher)
            .map_err(|fehler| format!("Horcher nicht uebernehmbar: {fehler}"))?;

        tokio::select! {
            ergebnis = axum::serve(horcher, rest::wege(bedienwelt)).into_future() => {
                ergebnis.map_err(|fehler| format!("Webserver beendet: {fehler}"))
            }
            () = ende_abwarten(&signal) => Ok(()),
        }
    });

    // Ab hier gibt es keine Bedienung mehr. Der Zyklus darf das nicht
    // ueberleben — auch dann nicht, wenn die Adresse gar nicht erst belegbar
    // war und der Server nie stand.
    weiterlaufen.store(false, Ordering::Relaxed);
    laufzeit.shutdown_timeout(ABSCHALTFRIST);

    ergebnis
}

/// Kehrt zurueck, sobald das gemeinsame Lebenszeichen faellt.
async fn ende_abwarten(weiterlaufen: &AtomicBool) {
    while weiterlaufen.load(Ordering::Relaxed) {
        tokio::time::sleep(ENDE_PRUEFTAKT).await;
    }
}

/// Nimmt eine Sperre und arbeitet auch nach einer Panik in einem anderen
/// Handler weiter: `into_inner` statt `unwrap`.
///
/// Eine abgestuerzte Anfrage darf die Bedienung nicht dauerhaft lahmlegen — und
/// den Buszyklus beruehrt das ohnehin nicht.
fn sperren<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(gehalten) => gehalten,
        Err(vergiftet) => vergiftet.into_inner(),
    }
}

/// Wann dieser Prozess gestartet ist, in Unix-Sekunden.
///
/// # Wofuer
///
/// Fuer genau einen Satz in der Oberflaeche: „unbekannt seit dem Neustart um
/// 07:14". Bei einem von Hand verstellbaren Antrieb ist die Position nach jedem
/// Start unbekannt, und daran ist nichts kaputt — wer die Uhrzeit daneben
/// sieht, erkennt das sofort und sucht keinen Fehler.
///
/// # Warum einmal gemessen und nicht bei jeder Anfrage
///
/// Weil sich der Startzeitpunkt nicht aendert. Festgehalten wird er beim Bau
/// der [`Bedienwelt`] — nicht bei der ersten Anfrage: sonst waere „seit dem
/// Neustart um" der Zeitpunkt, an dem der erste Browser vorbeikam, und nach
/// einem nachtlichen Neustart stuende dort der naechste Morgen.
fn gestartet_am() -> i64 {
    static GESTARTET: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *GESTARTET.get_or_init(jetzt)
}

/// Unix-Sekunden. Fuer `zuletzt_gescannt`.
fn jetzt() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|dauer| i64::try_from(dauer.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}
