//! Der Zugriffsschutz vor der Konfiguration.
//!
//! # Was er ist und was er nicht ist
//!
//! Er schuetzt **gegen Verstellen**, nicht gegen Angriff: am Panel im Flur soll
//! niemand nebenbei einen Raum loeschen, und im Heimnetz soll ein neugieriges
//! Geraet nicht die Anlage umbauen. Mit der Sicherheitsschicht hat er nichts zu
//! tun — Verriegelung, Umschaltpause und Abschaltgrenze gelten unabhaengig
//! davon, wer gerade angemeldet ist, und die **Bedienung bleibt frei**. Wer vor
//! der Lampe steht, schaltet sie an.
//!
//! # Warum die Sitzungen im Arbeitsspeicher stehen
//!
//! Zwei Gruende. Erstens sperrt ein Neustart damit von selbst zu: nach einem
//! Stromausfall steht das Panel wieder geschlossen da, ohne dass jemand daran
//! gedacht haben muss. Zweitens ist eine Sitzung nichts, was der Nutzer
//! eingerichtet hat — in der Konfigurationsdatenbank steht, was er ueber seine
//! Installation weiss, und nicht, wer heute Mittag angemeldet war.
//!
//! # Woran der Schutz haengt
//!
//! An der Zeile in `zugang` (siehe `ha_konfiguration::schema`): eine Zeile
//! heisst geschuetzt, keine Zeile heisst offen. Die Vorgabe ist **offen** — der
//! Nutzer vergibt die PIN bewusst bei der Einrichtung, so wie er auch die
//! Wetterautomatik bewusst abwaehlt.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::rest::Fehler;
use crate::{jetzt, sperren, Bedienwelt};

/// Wie lange eine Sitzung ohne Zugriff gilt.
///
/// Zehn Minuten sind lang genug, um einen Raum einzurichten, und kurz genug,
/// dass ein Panel, an dem niemand mehr steht, nicht offen bleibt. Die
/// Oberflaeche fragt die Frist ab und schaltet von sich aus zurueck; hier
/// zaehlt sie trotzdem mit — ein Browser, der nichts tut, ist keine Zusage.
pub const SITZUNGSFRIST: Duration = Duration::from_secs(600);

/// Laenge der Sitzungskennung in Byte.
const KENNUNGSLAENGE: usize = 32;

/// Name des Kekses. Er traegt nur die Kennung; alles Weitere steht hier.
const KEKSNAME: &str = "sitzung";

/// So viele Fehlversuche gehen ohne Wartezeit durch — Vertippen am
/// Touch-Panel ist der Normalfall, nicht der Verdachtsfall.
const FREIVERSUCHE: u32 = 3;

/// Erste Wartezeit nach den Freiversuchen; sie verdoppelt sich mit jedem
/// weiteren Fehlversuch bis [`HOECHSTE_BREMSE`].
const ERSTE_BREMSE: Duration = Duration::from_secs(5);

/// Laengste Wartezeit. Weiter zu verdoppeln hiesse, den Nutzer auszusperren,
/// der seine eigene PIN gerade dreimal falsch eingegeben hat.
const HOECHSTE_BREMSE: Duration = Duration::from_secs(300);

/// Die offenen Sitzungen und die Bremse gegen das Durchprobieren.
pub struct Zugang {
    /// Kennung auf „zuletzt benutzt". Mehr braucht es nicht: es gibt keine
    /// Konten, nur die Frage, ob dieser Browser angemeldet ist.
    sitzungen: Mutex<HashMap<String, Instant>>,
    bremse: Mutex<Bremse>,
    /// Ob eine PIN gesetzt ist.
    ///
    /// Ein Spiegel der Datenbank und keine zweite Wahrheit: gesetzt beim Start,
    /// nachgezogen beim Vergeben und Entfernen. Der Waechter laeuft **vor jeder
    /// geschuetzten Anfrage** — ihn dafuer jedes Mal in die Datenbank schicken
    /// hiesse, eine Sperre zu nehmen, die gerade ein Schreibvorgang haelt.
    geschuetzt: AtomicBool,
}

/// Was gegen das Durchprobieren zaehlt.
///
/// Vier Ziffern sind zehntausend Moeglichkeiten; ohne Bremse ist das die Arbeit
/// einer Minute. Gezaehlt wird fuer die ganze Anlage und nicht je Absender: wer
/// probiert, wechselt sonst die Adresse.
#[derive(Default)]
struct Bremse {
    fehlversuche: u32,
    frei_ab: Option<Instant>,
}

impl Zugang {
    pub fn neu(geschuetzt: bool) -> Self {
        Self {
            sitzungen: Mutex::new(HashMap::new()),
            bremse: Mutex::new(Bremse::default()),
            geschuetzt: AtomicBool::new(geschuetzt),
        }
    }

    /// Ob vor der Konfiguration eine PIN steht.
    pub fn geschuetzt(&self) -> bool {
        self.geschuetzt.load(Ordering::Relaxed)
    }

    fn schutz_vermerken(&self, geschuetzt: bool) {
        self.geschuetzt.store(geschuetzt, Ordering::Relaxed);
    }

    /// Prueft die Kennung und verlaengert die Sitzung.
    ///
    /// Abgelaufene Sitzungen fliegen dabei heraus: der Zeitpunkt des Zugriffs
    /// ist der einzige, an dem sicher jemand hinsieht — ein Aufraeumer im Takt
    /// waere ein Zeitgeber fuer eine Handvoll Eintraege.
    fn sitzung_gueltig(&self, kennung: Option<&str>) -> bool {
        let Some(kennung) = kennung else {
            return false;
        };
        let jetzt = Instant::now();
        let mut sitzungen = sperren(&self.sitzungen);
        sitzungen.retain(|_, zuletzt| jetzt.duration_since(*zuletzt) < SITZUNGSFRIST);
        match sitzungen.get_mut(kennung) {
            Some(zuletzt) => {
                *zuletzt = jetzt;
                true
            }
            None => false,
        }
    }

    fn sitzung_eroeffnen(&self) -> Result<String, Fehler> {
        let mut roh = [0u8; KENNUNGSLAENGE];
        getrandom::fill(&mut roh).map_err(|fehler| {
            Fehler::Unerwartet(format!("keine Zufallszahl für die Sitzung: {fehler}"))
        })?;
        let kennung: String = roh.iter().map(|byte| format!("{byte:02x}")).collect();
        sperren(&self.sitzungen).insert(kennung.clone(), Instant::now());
        Ok(kennung)
    }

    fn sitzung_schliessen(&self, kennung: Option<&str>) {
        if let Some(kennung) = kennung {
            sperren(&self.sitzungen).remove(kennung);
        }
    }

    /// Alle Sitzungen verwerfen. Nach jeder Aenderung am Schloss: wer mit der
    /// alten PIN hereinkam, meldet sich mit der neuen wieder an.
    fn sitzungen_verwerfen(&self) {
        sperren(&self.sitzungen).clear();
    }

    /// Wie lange noch gewartet werden muss, oder nichts.
    fn wartezeit(&self) -> Option<Duration> {
        let bremse = sperren(&self.bremse);
        bremse
            .frei_ab
            .and_then(|zeitpunkt| zeitpunkt.checked_duration_since(Instant::now()))
    }

    fn fehlversuch_vermerken(&self) {
        let mut bremse = sperren(&self.bremse);
        bremse.fehlversuche = bremse.fehlversuche.saturating_add(1);
        if bremse.fehlversuche > FREIVERSUCHE {
            let stufe = bremse.fehlversuche - FREIVERSUCHE - 1;
            let warten = ERSTE_BREMSE
                .saturating_mul(2u32.saturating_pow(stufe.min(16)))
                .min(HOECHSTE_BREMSE);
            bremse.frei_ab = Some(Instant::now() + warten);
        }
    }

    fn treffer_vermerken(&self) {
        *sperren(&self.bremse) = Bremse::default();
    }

    /// Laesst alle offenen Sitzungen um `um` altern.
    ///
    /// Nur fuer Tests: dass eine Sitzung nach der Frist nicht mehr gilt, laesst
    /// sich sonst nur durch Warten zeigen, und ein Test, der zehn Minuten
    /// wartet, wird nicht ausgefuehrt.
    pub fn altern_lassen_fuer_test(&self, um: Duration) {
        let mut sitzungen = sperren(&self.sitzungen);
        for zuletzt in sitzungen.values_mut() {
            *zuletzt = zuletzt.checked_sub(um).unwrap_or(*zuletzt);
        }
    }
}

/// Die Kennung aus dem Keks der Anfrage.
fn kennung_lesen(koepfe: &HeaderMap) -> Option<String> {
    koepfe
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|wert| wert.to_str().ok())
        .flat_map(|zeile| zeile.split(';'))
        .filter_map(|keks| keks.trim().split_once('='))
        .find(|(name, _)| *name == KEKSNAME)
        .map(|(_, wert)| wert.to_string())
}

/// Der Keks, der die Sitzung traegt.
///
/// **Ohne `Secure`**, und das ist kein Versehen: im Heimnetz laeuft schlichtes
/// HTTP, das Panel spricht mit `http://…` — ein Keks mit `Secure` wuerde nie
/// gesendet. `HttpOnly` schliesst dafuer JavaScript aus, `SameSite=Strict`
/// fremde Seiten. Kein `Max-Age`: mit dem Fenster ist die Sitzung vorbei.
fn keks_setzen(kennung: &str) -> [(header::HeaderName, HeaderValue); 1] {
    let wert = format!("{KEKSNAME}={kennung}; Path=/; HttpOnly; SameSite=Strict");
    [(
        header::SET_COOKIE,
        HeaderValue::from_str(&wert).unwrap_or(HeaderValue::from_static("")),
    )]
}

fn keks_loeschen() -> [(header::HeaderName, HeaderValue); 1] {
    [(
        header::SET_COOKIE,
        HeaderValue::from_static("sitzung=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0"),
    )]
}

/// Der Waechter vor den geschuetzten Wegen.
///
/// Er haengt an einem eigenen Teilrouter (siehe `rest::wege`), damit die Liste
/// dessen, was geschuetzt ist, an **einer** Stelle steht und sich ablesen
/// laesst. Ein Waechter, den jeder Handler selbst rufen muesste, waere beim
/// naechsten neuen Endpunkt vergessen.
pub async fn waechter(
    State(welt): State<Arc<Bedienwelt>>,
    anfrage: Request,
    naechster: Next,
) -> Response {
    if !welt.zugang.geschuetzt() {
        return naechster.run(anfrage).await;
    }

    let kennung = kennung_lesen(anfrage.headers());
    if welt.zugang.sitzung_gueltig(kennung.as_deref()) {
        naechster.run(anfrage).await
    } else {
        Fehler::Anmeldung.into_response()
    }
}

#[derive(Deserialize)]
struct Anmeldung {
    pin: String,
}

#[derive(Deserialize)]
struct Pinwunsch {
    /// Die bisherige PIN. Noetig, sobald eine gesetzt ist — eine offene
    /// Sitzung allein reicht nicht: am unbeaufsichtigten Panel saesse sonst das
    /// neue Schloss in fremder Hand.
    pin_alt: Option<String>,
    pin_neu: String,
}

#[derive(Deserialize)]
struct Pinabgabe {
    pin: String,
}

/// Was die Oberflaeche beim Laden wissen muss.
async fn zustand(State(welt): State<Arc<Bedienwelt>>, koepfe: HeaderMap) -> Json<Value> {
    let kennung = kennung_lesen(&koepfe);
    let geschuetzt = welt.zugang.geschuetzt();
    // Ohne Schutz ist alles offen — und die Oberflaeche fragt gar nicht erst.
    let offen = !geschuetzt || welt.zugang.sitzung_gueltig(kennung.as_deref());
    Json(json!({
        "geschuetzt": geschuetzt,
        "offen": offen,
        "frist_sekunden": SITZUNGSFRIST.as_secs(),
    }))
}

async fn anmelden(
    State(welt): State<Arc<Bedienwelt>>,
    Json(wunsch): Json<Anmeldung>,
) -> Result<Response, Fehler> {
    if let Some(warten) = welt.zugang.wartezeit() {
        return Err(Fehler::Gebremst(warten.as_secs() + 1));
    }
    if !welt.zugang.geschuetzt() {
        return Err(Fehler::Entgegenstehend(String::from(
            "für diese Anlage ist keine PIN vergeben — die Konfiguration ist offen",
        )));
    }

    if !sperren(&welt.konfiguration).pin_stimmt(&wunsch.pin)? {
        welt.zugang.fehlversuch_vermerken();
        return Err(Fehler::Anmeldung);
    }

    welt.zugang.treffer_vermerken();
    let kennung = welt.zugang.sitzung_eroeffnen()?;
    Ok((StatusCode::NO_CONTENT, keks_setzen(&kennung)).into_response())
}

async fn abmelden(State(welt): State<Arc<Bedienwelt>>, koepfe: HeaderMap) -> Response {
    welt.zugang
        .sitzung_schliessen(kennung_lesen(&koepfe).as_deref());
    (StatusCode::NO_CONTENT, keks_loeschen()).into_response()
}

/// Vergibt die PIN oder aendert sie.
///
/// Der Weg haengt am geschuetzten Teilrouter. Solange keine PIN gesetzt ist,
/// laesst der Waechter jeden durch — genau so soll es sein: die erste PIN
/// vergibt, wer am offenen Panel steht.
async fn pin_setzen(
    State(welt): State<Arc<Bedienwelt>>,
    Json(wunsch): Json<Pinwunsch>,
) -> Result<Response, Fehler> {
    if welt.zugang.geschuetzt() {
        if let Some(warten) = welt.zugang.wartezeit() {
            return Err(Fehler::Gebremst(warten.as_secs() + 1));
        }
        let alte = wunsch.pin_alt.as_deref().unwrap_or_default();
        if !sperren(&welt.konfiguration).pin_stimmt(alte)? {
            welt.zugang.fehlversuch_vermerken();
            return Err(Fehler::Anmeldung);
        }
        welt.zugang.treffer_vermerken();
    }

    sperren(&welt.konfiguration).pin_setzen(&wunsch.pin_neu, jetzt())?;
    welt.zugang.schutz_vermerken(true);
    // Wer das Schloss wechselt, bekommt den neuen Schluessel sofort: sonst
    // stuende er nach dem Vergeben der ersten PIN vor seiner eigenen Tuer.
    welt.zugang.sitzungen_verwerfen();
    let kennung = welt.zugang.sitzung_eroeffnen()?;
    Ok((StatusCode::NO_CONTENT, keks_setzen(&kennung)).into_response())
}

/// Nimmt den Zugriffsschutz zurueck.
///
/// Verlangt die geltende PIN, nicht nur eine offene Sitzung: das Schloss
/// abzuschrauben ist der eine Griff, den niemand nebenbei tun soll.
async fn pin_entfernen(
    State(welt): State<Arc<Bedienwelt>>,
    Json(abgabe): Json<Pinabgabe>,
) -> Result<Response, Fehler> {
    if !welt.zugang.geschuetzt() {
        return Ok((StatusCode::NO_CONTENT, keks_loeschen()).into_response());
    }
    if let Some(warten) = welt.zugang.wartezeit() {
        return Err(Fehler::Gebremst(warten.as_secs() + 1));
    }
    if !sperren(&welt.konfiguration).pin_stimmt(&abgabe.pin)? {
        welt.zugang.fehlversuch_vermerken();
        return Err(Fehler::Anmeldung);
    }

    welt.zugang.treffer_vermerken();
    sperren(&welt.konfiguration).pin_entfernen()?;
    welt.zugang.schutz_vermerken(false);
    welt.zugang.sitzungen_verwerfen();
    Ok((StatusCode::NO_CONTENT, keks_loeschen()).into_response())
}

/// Die Wege, die **ohne** Anmeldung erreichbar sein muessen.
///
/// Anmelden hinter den Waechter zu haengen waere eine Tuer, deren Klinke
/// hinter der Tuer sitzt.
pub fn wege_frei() -> Router<Arc<Bedienwelt>> {
    Router::new()
        .route("/api/zugang", get(zustand))
        .route("/api/zugang/anmelden", post(anmelden))
        .route("/api/zugang/abmelden", post(abmelden))
}

/// Die Wege am Schloss selbst. Sie gehoeren hinter den Waechter — solange
/// keine PIN gesetzt ist, laesst der jeden durch.
pub fn wege_geschuetzt() -> Router<Arc<Bedienwelt>> {
    Router::new().route("/api/zugang/pin", put(pin_setzen).delete(pin_entfernen))
}
