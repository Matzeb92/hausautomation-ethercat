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
//! Liefert spaeter zusaetzlich das gebaute Frontend aus `web/dist` als
//! statische Dateien aus.

mod rest;
mod ws;

/// Der Router mit allen Endpunkten.
///
/// Oeffentlich, damit die Endpunkte ohne Socket und ohne echten Buszyklus
/// geprueft werden koennen — und weil er die eigentliche Schnittstelle dieses
/// Crates ist.
pub use rest::wege;

use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::sync::broadcast;

use ha_kern::befehl::Absender;
use ha_kern::quelle::{Kanalfund, Scanauftrag};
use ha_kern::verteilung::{Betriebszaehler, Zustandsverteiler};
use ha_kern::zuordnung::{Zuordnung, Zuordnungsgeber};
use ha_konfiguration::{Abgleich, Konfiguration};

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

/// Wie viele Nachrichten ein WebSocket-Client zurueckhaengen darf.
///
/// Wer mehr verpasst, wird abgehaengt und holt sich beim Neuverbinden ein
/// Vollbild. Ein langsamer Browser darf die uebrigen nicht ausbremsen — und den
/// Zyklus erreicht das ohnehin nicht, weil zwischen ihm und dieser
/// Warteschlange der Verteiler steht.
const LIVE_PUFFER: usize = 64;

/// Alles, was die Bedien-Welt besitzt.
pub struct Bedienwelt {
    konfiguration: Mutex<Konfiguration>,
    verteiler: Arc<Zustandsverteiler>,
    zaehler: Arc<Betriebszaehler>,
    befehle: Absender,
    zuordnungsgeber: Zuordnungsgeber,
    scanauftrag: Arc<Scanauftrag>,
    bus: Bus,
    /// Die Zuordnung, die zuletzt an den Zyklus ging. Die Bedien-Welt baut sie,
    /// also kennt sie sie auch — der Zyklus wird dafuer nie befragt.
    zuordnung: Mutex<Arc<Zuordnung>>,
    /// Das letzte Scanergebnis und der letzte Abgleich, fuer die
    /// Konfigurations- und die Diagnoseansicht.
    letzter_scan: Mutex<Vec<Kanalfund>>,
    letzter_abgleich: Mutex<Abgleich>,
    live: broadcast::Sender<String>,
}

/// Der eine Bus, den die Laufzeit bedient.
#[derive(Debug, Clone)]
pub struct Bus {
    pub id: i64,
    pub quellen_id: String,
}

impl Bedienwelt {
    #[allow(clippy::too_many_arguments)]
    pub fn neu(
        konfiguration: Konfiguration,
        verteiler: Arc<Zustandsverteiler>,
        zaehler: Arc<Betriebszaehler>,
        befehle: Absender,
        zuordnungsgeber: Zuordnungsgeber,
        scanauftrag: Arc<Scanauftrag>,
        bus: Bus,
        zuordnung: Zuordnung,
        funde: Vec<Kanalfund>,
        abgleich: Abgleich,
    ) -> Arc<Self> {
        let (live, _) = broadcast::channel(LIVE_PUFFER);
        Arc::new(Self {
            konfiguration: Mutex::new(konfiguration),
            verteiler,
            zaehler,
            befehle,
            zuordnungsgeber,
            scanauftrag,
            bus,
            zuordnung: Mutex::new(Arc::new(zuordnung)),
            letzter_scan: Mutex::new(funde),
            letzter_abgleich: Mutex::new(abgleich),
            live,
        })
    }

    /// Baut die Zuordnung neu aus Datenbank und letztem Scan und schickt sie an
    /// den Zyklus.
    ///
    /// Nach jeder Aenderung aufzurufen, die den Zusammenhang von Datenpunkt und
    /// Kanal beruehrt: Benennen, Loesen, Import, Scan.
    fn zuordnung_erneuern(&self) -> Result<(), rest::Fehler> {
        let funde = sperren(&self.letzter_scan).clone();
        let neue = sperren(&self.konfiguration).zuordnung_aufbauen(
            &ha_kern::datenpunkt::QuellenId::neu(&self.bus.quellen_id),
            &funde,
        )?;

        *sperren(&self.zuordnung) = Arc::new(neue.clone());
        // Kommt der Zyklus nicht mehr an, laeuft die Bedien-Welt weiter — sie
        // kann dem Nutzer immer noch sagen, was los ist.
        let _ = self.zuordnungsgeber.senden(neue);
        Ok(())
    }

    fn zuordnung(&self) -> Arc<Zuordnung> {
        Arc::clone(&sperren(&self.zuordnung))
    }
}

/// Startet den Webserver. Kehrt erst zurueck, wenn er endet.
///
/// Bringt seine eigene Laufzeit mit: der Aufrufer ist `ha-dienst` und damit ein
/// gewoehnliches Programm ohne `async`. Der Buszyklus laeuft in einem eigenen,
/// ganz normalen Thread und weiss von alldem nichts.
pub fn bedienen(bedienwelt: Arc<Bedienwelt>, adresse: SocketAddr) -> Result<(), String> {
    let laufzeit = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|fehler| format!("Laufzeit nicht startbar: {fehler}"))?;

    laufzeit.block_on(async move {
        // Der Abholtakt laeuft, solange der Server laeuft.
        tokio::spawn(ws::verteilen(Arc::clone(&bedienwelt)));

        let horcher = tokio::net::TcpListener::bind(adresse)
            .await
            .map_err(|fehler| format!("{adresse} nicht belegbar: {fehler}"))?;

        axum::serve(horcher, rest::wege(bedienwelt))
            .await
            .map_err(|fehler| format!("Webserver beendet: {fehler}"))
    })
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

/// Unix-Sekunden. Fuer `zuletzt_gescannt`.
fn jetzt() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|dauer| i64::try_from(dauer.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}
