//! Die REST-Endpunkte.
//!
//! Alle Schaltbefehle — vom Panel, aus der Diagnose, beim Einmessen — gehen
//! denselben Weg: [`ha_kern::befehl::Absender`], Befehlsqueue,
//! Sicherheitsschicht. Es gibt keinen Sondermodus und keine Umgehung. Dass es
//! keine geben *kann*, prueft der Compiler: dieses Crate sieht `ha-sicherheit`
//! nicht und kann kein `Schreibrecht` herstellen.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::time::Instant;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use ha_geraete::{Geraet, Geraeteart, Geraetefehler, Gruppe, Rolle, Szene, Ziel};
use ha_kern::datenpunkt::{DatenpunktId, Leserichtung, Tausendstel, Wert};
use ha_kern::fahrstrecke::Positionsgrund;
use ha_kern::quelle::{Erkennung, Scanergebnis};
use ha_konfiguration::{richtung_als_text, Abgleich, Befund, Herkunft, KonfigFehler, Sicherung};
use tracing::{info, warn};

use crate::{gestartet_am, jetzt, sperren, ws, zugang, Bedienwelt, SCAN_WACHTAKT, SCAN_ZEITGRENZE};

/// Alle Wege, geteilt in zwei Router: frei und geschuetzt.
///
/// # Warum zwei Router und kein Waechter je Handler
///
/// Weil dann an **einer** Stelle steht, was hinter der PIN liegt, und sich
/// ablesen laesst. Ein Waechter, den jeder Handler selbst rufen muesste, waere
/// beim naechsten neuen Endpunkt vergessen — und das faellt niemandem auf, denn
/// der Endpunkt funktioniert ja.
///
/// # Was frei bleibt und warum
///
/// **Bedienen.** Schalten, fahren, Szene abrufen, Zentralschalter, dazu die
/// Listen, aus denen die Bedienansicht ihre Kacheln baut, und der WebSocket mit
/// dem Live-Zustand. Wer vor der Lampe steht, schaltet sie an; eine PIN davor
/// waere kein Schutz, sondern eine Zumutung im Dunkeln.
///
/// **Geschuetzt** ist alles Aendernde, dazu der Bus-Scan, das Einzelschalten
/// von Kanaelen in der Diagnose — was am Panel niemand versehentlich tun soll —
/// und Export wie Import, denn die Sicherung ist die ganze Anlage in einer
/// Datei.
pub fn wege(bedienwelt: Arc<Bedienwelt>) -> Router {
    frei(Arc::clone(&bedienwelt))
        .merge(geschuetzt(Arc::clone(&bedienwelt)))
        // Die Oberflaeche haengt als Auffanghandler dahinter: sie kann keinen
        // `/api`-Weg verdecken, weil sie erst drankommt, wenn keiner gepasst
        // hat.
        .fallback(crate::oberflaeche::ausliefern)
}

/// Ohne Anmeldung erreichbar.
fn frei(bedienwelt: Arc<Bedienwelt>) -> Router {
    Router::new()
        .route("/api/bus", get(bus))
        .route("/api/bus/abgleich", get(abgleich))
        .route("/api/bus/strang", get(strang))
        .route("/api/klemmen", get(klemmen))
        .route("/api/raeume", get(raeume))
        .route("/api/geraete", get(geraete))
        .route("/api/geraete/{id}/schalten", post(geraet_schalten))
        .route("/api/geraete/{id}/fahren", post(geraet_fahren))
        .route("/api/geraete/{id}/fahrziel", post(geraet_fahrziel))
        .route("/api/geraete/{id}/stellen", post(geraet_stellen))
        .route("/api/gruppen", get(gruppen))
        .route("/api/gruppen/{id}/schalten", post(gruppe_schalten))
        .route("/api/gruppen/{id}/fahren", post(gruppe_fahren))
        // Kein `GET /api/zentral`: was ein Licht ist und was ein Antrieb, sagt
        // `GET /api/geraete` je Zeile ueber `schaltbar` und `fahrbar` — aus
        // derselben Eigenschaft, aus der auch der Filter unten liest. Ein
        // zweiter Weg dafuer waere eine zweite Stelle, an der entschieden wird,
        // was dazugehoert, und zwei solche Stellen laufen auseinander.
        .route("/api/szenen", get(szenen))
        .route("/api/szenen/{id}/abrufen", post(szene_abrufen))
        .route("/api/zentral/lichter/schalten", post(zentral_lichter))
        .route("/api/zentral/rollladen/fahren", post(zentral_rollladen))
        .route("/api/datenpunkte", get(datenpunkte))
        .route("/api/analogausgaenge", get(analogausgaenge))
        .route("/api/verknuepfungen", get(verknuepfungen))
        .route("/api/konfiguration/stimmigkeit", get(stimmigkeit))
        // Frei wie jede andere Auskunft: die Konfigurationsansicht liest ihn,
        // und geaendert wird er nur ueber den geschuetzten Weg daneben.
        .route("/api/standort", get(standort))
        .route("/api/zeitplaene", get(zeitplaene))
        // Aussetzen ist Bedienung und keine Konfiguration: umkehrbar, endet
        // von selbst, steht auf der Bedienseite.
        .route("/api/zeitplaene/{id}/aussetzen", post(zeitplan_aussetzen))
        .route("/api/gesundheit", get(gesundheit))
        .route("/ws", get(ws::verbinden))
        .merge(zugang::wege_frei())
        .with_state(bedienwelt)
}

/// Nur mit gueltiger Sitzung erreichbar — solange eine PIN gesetzt ist.
///
/// Der Waechter haengt als `route_layer` und nicht als `layer`: er soll nur
/// laufen, wenn hier auch ein Weg gepasst hat. Sonst beantwortete er eine
/// Anfrage an die Bedienansicht mit „Anmeldung nötig", statt sie zum freien
/// Router weiterzureichen.
fn geschuetzt(bedienwelt: Arc<Bedienwelt>) -> Router {
    Router::new()
        .route("/api/bus/scan", post(scannen))
        .route(
            "/api/kanaele/{adresse}/zuordnung",
            put(zuordnung_setzen).delete(zuordnung_loesen),
        )
        .route(
            "/api/kanaele/{adresse}/grenzen",
            put(grenzen_setzen).delete(grenzen_loeschen),
        )
        .route("/api/raeume", post(raum_anlegen))
        .route("/api/raeume/reihenfolge", put(raeume_sortieren))
        .route(
            "/api/raeume/{id}",
            patch(raum_umbenennen).delete(raum_loeschen),
        )
        .route("/api/geraete", post(geraet_anlegen))
        .route("/api/geraete/reihenfolge", put(geraete_sortieren))
        .route(
            "/api/geraete/{id}",
            patch(geraet_aendern).delete(geraet_loeschen),
        )
        .route(
            "/api/geraete/{id}/umrechnung",
            put(umrechnung_setzen).delete(umrechnung_loeschen),
        )
        .route("/api/gruppen", post(gruppe_anlegen))
        .route("/api/gruppen/reihenfolge", put(gruppen_sortieren))
        .route(
            "/api/gruppen/{id}",
            patch(gruppe_umbenennen).delete(gruppe_loeschen),
        )
        .route(
            "/api/gruppen/{id}/mitglieder",
            put(gruppe_mitglieder_setzen),
        )
        .route("/api/szenen", post(szene_anlegen))
        .route("/api/szenen/reihenfolge", put(szenen_sortieren))
        .route(
            "/api/szenen/{id}",
            patch(szene_umbenennen).delete(szene_loeschen),
        )
        .route("/api/szenen/{id}/schritte", put(szene_schritte_setzen))
        // Das Einzelschalten aus der Diagnose. Es geht denselben Befehlsweg wie
        // jede Bedienung — geschuetzt ist es trotzdem, weil es einen Ausgang
        // ohne Geraet dahinter bewegt: am Panel ist das kein Bedienen, sondern
        // Einmessen.
        .route("/api/datenpunkte/{id}/schalten", post(datenpunkt_schalten))
        .route("/api/verknuepfungen", post(verknuepfung_anlegen))
        .route(
            "/api/verknuepfungen/{id}",
            patch(verknuepfung_aendern).delete(verknuepfung_loeschen),
        )
        .route(
            "/api/antriebsverknuepfungen",
            post(antriebsverknuepfung_anlegen),
        )
        .route(
            "/api/antriebsverknuepfungen/{id}",
            patch(antriebsverknuepfung_aendern).delete(antriebsverknuepfung_loeschen),
        )
        .route("/api/standort", put(standort_setzen))
        .route("/api/zeitplaene", post(zeitplan_anlegen))
        .route(
            "/api/zeitplaene/{id}",
            patch(zeitplan_aendern).delete(zeitplan_loeschen),
        )
        .route(
            "/api/konfiguration",
            get(konfiguration_holen).put(konfiguration_einspielen),
        )
        .merge(zugang::wege_geschuetzt())
        .route_layer(axum::middleware::from_fn_with_state(
            Arc::clone(&bedienwelt),
            zugang::waechter,
        ))
        .with_state(bedienwelt)
}

/// Lebenszeichen fuer den Dienst-Watchdog und die Inbetriebnahme.
async fn gesundheit(State(welt): State<Arc<Bedienwelt>>) -> Json<Value> {
    Json(json!({
        "takte": welt.zaehler.takte(),
        "verspaetete_takte": welt.zaehler.verspaetete_takte(),
        "laengste_taktluecke_ms": welt.zaehler.laengste_taktluecke().as_millis(),
    }))
}

// ----- Bus und Scan --------------------------------------------------------

async fn bus(State(welt): State<Arc<Bedienwelt>>) -> Result<Json<Value>, Fehler> {
    let busse = sperren(&welt.konfiguration).busse()?;
    let stand = welt.verteiler.lesen();

    Ok(Json(json!({
        "busse": busse.iter().map(|bus| json!({
            "id": bus.id,
            "quellen_id": bus.quellen_id,
            "name": bus.name,
            "art": bus.art,
            "schnittstelle": bus.schnittstelle,
            "zuletzt_gescannt": bus.zuletzt_gescannt,
        })).collect::<Vec<_>>(),
        "zyklus": {
            // Der Sollwert. Ohne ihn sagen die gemessenen Zahlen darunter
            // nichts: 40 ms Taktluecke sind bei 5 ms Takt ein Alarm und bei
            // 50 ms belanglos.
            "takt_ms": welt.bus.takt.as_millis(),
            "takte": welt.zaehler.takte(),
            "verspaetete_takte": welt.zaehler.verspaetete_takte(),
            "laengste_taktluecke_ms": welt.zaehler.laengste_taktluecke().as_millis(),
            "scans": welt.zaehler.scans(),
            "stand": stand.stand(),
            "datenpunkte": stand.anzahl(),
        },
        "stoerung": busstand_als_json(&welt.aufsicht.stand()),
    })))
}

/// Der Zustand des Busses als JSON.
///
/// Auch fuer die WebSocket-Nachricht: die Oberflaeche soll den Wortlaut nicht
/// an zwei Stellen deuten muessen.
pub(crate) fn busstand_als_json(stand: &ha_kern::quelle::Busstand) -> Value {
    json!({
        "gestoert": stand.gestoert,
        "seit": stand.gestoert_seit,
        "versuche": stand.versuche,
        "fehlschlaege_in_folge": stand.fehlschlaege_in_folge,
        "fehlschlaege_gesamt": stand.fehlschlaege_gesamt,
        "letzter_grund": stand.letzter_grund.as_ref().map(ToString::to_string),
        "zuordnungsfehler": stand.zuordnungsfehler,
        "erster_zuordnungsfehler": stand
            .erster_zuordnungsfehler
            .as_ref()
            .map(ToString::to_string),
    })
}

/// Scannt den Bus neu.
///
/// Der Scan gehoert der Echtzeit-Welt, weil ihr die Quelle gehoert. Er laeuft
/// zwischen zwei Takten — und in dieser Zeit werden die Klemmen nicht bedient,
/// ihre Watchdogs schlagen zu und die Ausgaenge fallen ab. Das liegt in der
/// Natur eines erneuten Bus-Scans: bei EtherCAT geht der Strang dabei durch
/// INIT zurueck nach OP. Die Oberflaeche muss den Endpunkt deshalb als das
/// anbieten, was er ist, und nicht als beilaeufige Aktualisierung.
async fn scannen(State(welt): State<Arc<Bedienwelt>>) -> Result<Json<Value>, Fehler> {
    let vorher = welt.scanauftrag.stand();
    welt.scanauftrag.anfordern();

    let begonnen = Instant::now();
    let ergebnis = loop {
        if welt.scanauftrag.stand() != vorher {
            match welt.scanauftrag.ergebnis() {
                Some(ergebnis) => break ergebnis,
                None => return Err(Fehler::Zyklus(String::from("Scanergebnis fehlt"))),
            }
        }
        if begonnen.elapsed() > SCAN_ZEITGRENZE {
            return Err(Fehler::Zeitgrenze(format!(
                "der Buszyklus hat den Scan in {} s nicht ausgeführt — läuft er noch?",
                SCAN_ZEITGRENZE.as_secs()
            )));
        }
        tokio::time::sleep(crate::ABHOLTAKT).await;
    };

    if let Some(fehler) = &ergebnis.fehler {
        return Err(Fehler::Zyklus(fehler.to_string()));
    }

    Ok(Json(abgleich_als_json(&scanergebnis_uebernehmen(
        &welt, &ergebnis,
    )?)))
}

/// Traegt ein Scanergebnis in Datenbank, Abgleich und Zuordnung ein.
///
/// **Genau einmal je Ergebnis.** Es gibt zwei Wege hierher: den Handler oben,
/// der auf einen angeforderten Scan wartet, und den Wachposten, der
/// unaufgeforderte Ergebnisse aufnimmt. Nach einer Busstoerung scannt der
/// Zyklus von sich aus, um zurueckzukommen — dieses Ergebnis fordert niemand
/// an, und trotzdem muss es abgeglichen werden. Wer zuerst kommt, macht die
/// Arbeit; der andere bekommt den fertigen Abgleich.
pub(crate) fn scanergebnis_uebernehmen(
    welt: &Bedienwelt,
    ergebnis: &Scanergebnis,
) -> Result<Abgleich, Fehler> {
    // Die aeusserste Sperre: sie ordnet die beiden Wege, und niemand sonst
    // nimmt sie.
    let mut verarbeitet = sperren(&welt.verarbeiteter_scan);
    if *verarbeitet == ergebnis.stand {
        return Ok(sperren(&welt.letzter_abgleich).clone());
    }

    // Erst vergleichen, dann sichern: danach waere die Konfiguration
    // angeglichen und der Abgleich faende naturgemaess keine Abweichung mehr.
    let neuer_abgleich = {
        let mut konfiguration = sperren(&welt.konfiguration);
        let neuer_abgleich = konfiguration.abgleichen(welt.bus.id, &ergebnis.fund.kanaele)?;
        konfiguration.scan_sichern(welt.bus.id, &ergebnis.fund.kanaele, jetzt())?;
        neuer_abgleich
    };

    *sperren(&welt.letzter_scan) = ergebnis.fund.kanaele.clone();
    // Der Strang bleibt im Arbeitsspeicher. Er ist eine Beobachtung des Busses
    // und keine Konfiguration — dieselbe Begruendung, aus der die
    // Antriebsposition nicht in `geraet` steht. Wer eine Sicherung einspielt,
    // tauscht seine Raeume aus, nicht den Schaltschrank, in dem er steht.
    *sperren(&welt.letzter_strang) = ergebnis.fund.geraete.clone();
    *sperren(&welt.letzter_abgleich) = neuer_abgleich.clone();
    welt.stand_erneuern()?;
    *verarbeitet = ergebnis.stand;

    // **Der Scan gehört ins Journal, auch wenn er gelingt.** Er führt den
    // Strang durch INIT zurück nach OP, und dabei fallen im ganzen Haus für
    // einen Augenblick die Ausgänge ab. Wer später fragt, warum um 3:12 nachts
    // das Licht flackerte, findet die Antwort nur hier.
    //
    // Hier und nicht bei den beiden Aufrufern: dies ist die Stelle, die die
    // Arbeit **genau einmal je Ergebnis** tut — der Wächter über
    // `verarbeitet` steht ein paar Zeilen weiter oben. Eine Zeile bei jedem
    // Aufrufer stünde bei einem selbsttätigen Scan doppelt da.
    //
    // Ob der Scan angefordert war, steht bewusst nicht dabei: einem
    // selbsttätigen geht immer ein „Bus gestört" voraus, und das sagt mehr
    // als ein Feld.
    info!(
        stand = ergebnis.stand,
        kanaele = ergebnis.fund.kanaele.len(),
        geraete = ergebnis.fund.geraete.len(),
        befunde = neuer_abgleich.befunde.len(),
        "Bus-Scan aufgenommen"
    );

    Ok(neuer_abgleich)
}

/// Nimmt Scanergebnisse auf, die niemand angefordert hat.
///
/// Nach einer Busstoerung holt der Zyklus den Bus selbsttaetig zurueck und
/// scannt dabei. Kommt der Strang dabei anders bestueckt wieder — eine Klemme
/// ausgefallen, eine getauscht, eine dazugesteckt —, darf das nicht
/// stillschweigend uebernommen werden. Hier faellt es auf, und zwar ueber
/// denselben Abgleich wie beim Start: gemeldet wird es, geloescht wird nichts.
///
/// Laeuft in der Bedien-Welt, nicht im Takt. Der Zyklus legt sein Ergebnis hin
/// und geht weiter — er wartet auf nichts davon.
pub(crate) async fn scans_beobachten(welt: Arc<Bedienwelt>) {
    let mut takt = tokio::time::interval(SCAN_WACHTAKT);
    takt.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        takt.tick().await;
        scanergebnis_aufnehmen(&welt);
    }
}

/// Ein Durchgang des Wachpostens: liegt ein unverarbeitetes Scanergebnis da,
/// wird es aufgenommen. Liefert, ob das geschehen ist.
///
/// Oeffentlich, damit sich der Weg ohne laufenden Server pruefen laesst — es
/// ist derselbe Griff, den der Wachposten im Takt tut.
pub fn scanergebnis_aufnehmen(welt: &Bedienwelt) -> bool {
    // In einem ruhigen Haus passiert hier nichts als dieser Vergleich.
    if welt.scanauftrag.stand() == *sperren(&welt.verarbeiteter_scan) {
        return false;
    }

    let Some(ergebnis) = welt.scanauftrag.ergebnis() else {
        return false;
    };

    // Ein gescheiterter Scan hat nichts gefunden. Ihn abzugleichen hiesse,
    // einen leeren Bus in die Konfiguration zu schreiben — und damit jeden
    // benannten Kanal als "nicht am Bus" zu fuehren.
    if let Some(fehler) = &ergebnis.fehler {
        warn!(stand = ergebnis.stand, grund = %fehler, "Bus-Scan fehlgeschlagen");
        *sperren(&welt.verarbeiteter_scan) = ergebnis.stand;
        return false;
    }

    match scanergebnis_uebernehmen(welt, &ergebnis) {
        Ok(_) => true,
        Err(fehler) => {
            // Den Stand bewusst **nicht** vermerken: beim naechsten Durchgang
            // noch einmal versuchen. Eine gesperrte Datenbank ist meist
            // voruebergehend, ein verlorener Abgleich nicht.
            warn!(
                stand = ergebnis.stand,
                grund = %fehler,
                "Scanergebnis nach Busstörung nicht übernommen — wird erneut versucht"
            );
            false
        }
    }
}

async fn abgleich(State(welt): State<Arc<Bedienwelt>>) -> Json<Value> {
    Json(abgleich_als_json(&sperren(&welt.letzter_abgleich)))
}

/// Der Strang, wie der letzte Scan ihn vorgefunden hat.
///
/// # Warum das nicht `/api/klemmen` ist
///
/// Weil `/api/klemmen` aus der **Datenbank** kommt: die benannten Kanaele, die
/// der Nutzer eingepflegt hat, samt der Auskunft, ob sie gerade am Bus sind.
/// Was hier zurueckkommt, ist die Beobachtung des Busses selbst — und die
/// enthaelt auch, was in der Datenbank nie stehen wird: Koppler, Abzweige,
/// Geraete ohne Treiber. Beides in einen Endpunkt zu legen hiesse, zwei
/// Auskuenfte mit verschiedener Herkunft und verschiedener Lebensdauer als eine
/// auszugeben.
///
/// `gescannt: false` heisst **noch nicht gescannt** und ist etwas anderes als
/// ein leerer Strang: Letzteres waere die Aussage, am Bus haenge nichts.
async fn strang(State(welt): State<Arc<Bedienwelt>>) -> Json<Value> {
    let strang = sperren(&welt.letzter_strang);
    Json(json!({
        "gescannt": !strang.is_empty(),
        "geraete": strang.iter().map(|geraet| json!({
            "position": geraet.position,
            "hersteller": geraet.hersteller,
            "typ": geraet.typ,
            "hersteller_id": geraet.hersteller_id,
            "produkt_id": geraet.produkt_id,
            "revision": geraet.revision,
            "eingangsbytes": geraet.eingangsbytes,
            "ausgangsbytes": geraet.ausgangsbytes,
            // Ein Geraet ohne Prozessdaten: Koppler, Abzweig. Ausgerechnet und
            // nicht geraten — es gibt nichts zu benennen und nichts zu
            // schalten, und die Oberflaeche sagt genau das dazu.
            "ohne_prozessdaten": geraet.eingangsbytes == 0 && geraet.ausgangsbytes == 0,
            "erkennung": erkennung_als_text(geraet.erkennung),
        })).collect::<Vec<_>>(),
    }))
}

/// Die drei Faelle als Text fuer die Oberflaeche.
///
/// `match` ohne Auffangzweig: kommt eine vierte Variante dazu, faellt es hier
/// beim Uebersetzen auf und nicht am Panel.
fn erkennung_als_text(erkennung: Erkennung) -> &'static str {
    match erkennung {
        Erkennung::Erkannt => "erkannt",
        Erkennung::KeinTreiber => "kein_treiber",
        Erkennung::AbbildPasstNicht => "abbild_passt_nicht",
    }
}

fn abgleich_als_json(abgleich: &ha_konfiguration::Abgleich) -> Value {
    json!({
        "beanstandet": abgleich.beanstandet(),
        "zusammenfassung": abgleich.zusammenfassung(),
        "kanaele_am_bus": abgleich.kanaele_am_bus,
        "benannt_und_verfuegbar": abgleich.benannt_und_verfuegbar,
        "unbenannt": abgleich.unbenannt,
        "benannt_ohne_kanal": abgleich.benannt_ohne_kanal,
        "befunde": abgleich.befunde.iter().map(befund_als_json).collect::<Vec<_>>(),
    })
}

fn befund_als_json(befund: &Befund) -> Value {
    let schwerwiegend = befund.schwerwiegend();
    match befund {
        Befund::KlemmeFehlt {
            position,
            typ,
            betroffene_datenpunkte,
        } => json!({
            "art": "klemme_fehlt",
            "schwerwiegend": schwerwiegend,
            "position": position,
            "typ": typ,
            "betroffene_datenpunkte": betroffene_datenpunkte,
            "text": format!(
                "An Position {position} fehlt die Klemme {typ}. {} Datenpunkte sind ohne Kanal.",
                betroffene_datenpunkte.len()
            ),
        }),
        Befund::KlemmeAnders {
            position,
            erwartet,
            gefunden,
        } => json!({
            "art": "klemme_anders",
            "schwerwiegend": schwerwiegend,
            "position": position,
            "erwartet": erwartet,
            "gefunden": gefunden,
            "text": format!(
                "An Position {position} steht {gefunden}, erwartet war {erwartet}."
            ),
        }),
        Befund::KlemmeUnerwartet { position, typ } => json!({
            "art": "klemme_unerwartet",
            "schwerwiegend": schwerwiegend,
            "position": position,
            "typ": typ,
            "text": format!(
                "An Position {position} ist eine neue Klemme {typ}. \
                 Ihre Kanäle sind unter ihrer Adresse bedienbar."
            ),
        }),
        Befund::KanalFehlt {
            adresse,
            datenpunkt,
        } => json!({
            "art": "kanal_fehlt",
            "schwerwiegend": schwerwiegend,
            "adresse": adresse,
            "datenpunkt": datenpunkt,
            "text": format!(
                "Der Kanal {adresse} zu {datenpunkt} ist nicht am Bus. \
                 Der Name bleibt gespeichert."
            ),
        }),
        Befund::RichtungAnders {
            adresse,
            datenpunkt,
            erwartet,
            gefunden,
        } => json!({
            "art": "richtung_anders",
            "schwerwiegend": schwerwiegend,
            "adresse": adresse,
            "datenpunkt": datenpunkt,
            "erwartet": richtung_als_text(*erwartet),
            "gefunden": richtung_als_text(*gefunden),
            "text": format!(
                "Der Kanal {adresse} ({datenpunkt}) ist jetzt ein {}, gespeichert war ein {}.",
                richtung_als_text(*gefunden),
                richtung_als_text(*erwartet)
            ),
        }),
    }
}

// ----- Klemmen und Kanaele -------------------------------------------------

async fn klemmen(State(welt): State<Arc<Bedienwelt>>) -> Result<Json<Value>, Fehler> {
    let klemmen = sperren(&welt.konfiguration).klemmen(welt.bus.id)?;
    let am_bus: Vec<String> = sperren(&welt.letzter_scan)
        .iter()
        .map(|fund| fund.adresse.text().to_owned())
        .collect();
    let stand = welt.verteiler.lesen();
    let zuordnung = welt.zuordnung();
    let fahrpaare = welt.fahrpaare();

    let klemmen: Vec<Value> = klemmen
        .into_iter()
        .map(|klemme| {
            let kanaele: Vec<Value> = klemme
                .kanaele
                .iter()
                .map(|kanal| {
                    // Der Datenpunkt eines unbenannten Kanals ist seine
                    // Adresse — genau so faehrt der Zyklus ihn ab.
                    let id = DatenpunktId::neu(
                        kanal
                            .datenpunkt
                            .clone()
                            .unwrap_or_else(|| kanal.adresse.clone()),
                    );
                    let verfuegbar = zuordnung.eintrag(&id).is_some();
                    json!({
                        "adresse": kanal.adresse,
                        "nummer": kanal.nummer,
                        "richtung": richtung_als_text(kanal.richtung),
                        "art": kanal.art,
                        "einheit": kanal.einheit,
                        // Beide Zahlen oder `null`. Die Tabelle laesst keine
                        // halbe Grenze zu, und die Oberflaeche soll gar nicht
                        // erst lernen, mit einer umzugehen.
                        "grenzen": match (kanal.grenze_min, kanal.grenze_max) {
                            (Some(min), Some(max)) => json!({ "min": min, "max": max }),
                            _ => Value::Null,
                        },
                        "datenpunkt": id.text(),
                        "benannt": kanal.datenpunkt.is_some(),
                        "bezeichnung": kanal.bezeichnung,
                        "am_bus": am_bus.contains(&kanal.adresse),
                        "verfuegbar": verfuegbar,
                        // Gehoert der Kanal zu einem Antrieb, gibt es fuer ihn
                        // keinen Schaltbefehl. Die Oberflaeche bietet dann auch
                        // keinen an — eine Schaltflaeche, die nichts tut, ist
                        // schlechter als keine.
                        "antrieb": fahrpaare.gebunden(&id),
                        "wert": wert_als_json(stand.lesen(&id)),
                    })
                })
                .collect();
            json!({
                "position": klemme.position,
                "hersteller": klemme.hersteller,
                "typ": klemme.typ,
                "revision": klemme.revision,
                "am_bus": klemme.kanaele.iter().any(|kanal| am_bus.contains(&kanal.adresse)),
                "kanaele": kanaele,
            })
        })
        .collect();

    Ok(Json(json!({ "stand": stand.stand(), "klemmen": klemmen })))
}

/// Die Grenzen eines Analogausgangs, in Tausendsteln seiner Einheit.
///
/// Beide Zahlen zusammen oder keine: ein halber Bereich waere nach einer Seite
/// begrenzt und nach der anderen offen, ohne dass es jemand hingeschrieben
/// haette. Zum Loeschen gibt es `DELETE`.
#[derive(Debug, Deserialize)]
struct GrenzenWunsch {
    min: i32,
    max: i32,
}

/// Traegt die Grenzen eines Analogausgangs ein.
///
/// **Sicherheitsregel 5 wird hier nicht erzwungen, sondern eingestellt.**
/// Erzwungen wird sie in `ha-sicherheit`, bei jedem Befehl und in jedem Takt.
/// Dieser Weg schreibt nur in die Datenbank und schickt den neuen Stand
/// hinunter; wer ihn umgeht und die Zahlen von Hand in die Datei schreibt,
/// bekommt genau dieselbe Begrenzung.
async fn grenzen_setzen(
    State(welt): State<Arc<Bedienwelt>>,
    Path(adresse): Path<String>,
    Json(wunsch): Json<GrenzenWunsch>,
) -> Result<Json<Value>, Fehler> {
    sperren(&welt.konfiguration).kanal_grenzen_setzen(&adresse, Some((wunsch.min, wunsch.max)))?;
    welt.stand_erneuern()?;

    Ok(Json(json!({
        "adresse": adresse,
        "min": wunsch.min,
        "max": wunsch.max,
        "hinweis": "Der Ausgang nimmt ab sofort nur noch Werte in diesem Bereich an.",
    })))
}

/// Nimmt die Grenzen eines Analogausgangs zurueck.
///
/// Danach nimmt der Ausgang **keinen Wert mehr an**, und er faellt auf seinen
/// Ruhewert. Das ist keine Nebenwirkung, sondern die Zusage von Regel 5: ohne
/// eingetragene Grenzen gibt es nichts, wogegen begrenzt werden koennte, und
/// dann faehrt der Ausgang gar nicht erst. Der Hinweis sagt es, damit niemand
/// einen Defekt sucht.
async fn grenzen_loeschen(
    State(welt): State<Arc<Bedienwelt>>,
    Path(adresse): Path<String>,
) -> Result<Json<Value>, Fehler> {
    sperren(&welt.konfiguration).kanal_grenzen_setzen(&adresse, None)?;
    welt.stand_erneuern()?;

    Ok(Json(json!({
        "adresse": adresse,
        "hinweis": "Ohne Grenzwerte nimmt der Ausgang keinen Wert mehr an und steht auf 0.",
    })))
}

/// Alle Analogausgaenge mit ihren Grenzen.
///
/// **Frei erreichbar**, wie jede andere Auskunft: hinsehen darf jeder, ändern
/// nicht. Steht `grenzen` auf `null`, nimmt der Ausgang keinen Wert an — und
/// genau dafuer gibt es diese Liste, denn sonst ist ein Dimmer, der nicht
/// reagiert, von einem defekten nicht zu unterscheiden.
async fn analogausgaenge(State(welt): State<Arc<Bedienwelt>>) -> Result<Json<Value>, Fehler> {
    let zeilen = sperren(&welt.konfiguration).analogausgaenge()?;
    let ausgaenge: Vec<Value> = zeilen
        .into_iter()
        .map(|zeile| {
            let grenzen = match (zeile.grenze_min, zeile.grenze_max) {
                (Some(min), Some(max)) => json!({ "min": min, "max": max }),
                _ => Value::Null,
            };
            json!({
                "datenpunkt": zeile.datenpunkt,
                "adresse": zeile.adresse,
                "einheit": zeile.einheit,
                "grenzen": grenzen,
            })
        })
        .collect();

    Ok(Json(json!({ "ausgaenge": ausgaenge })))
}

#[derive(Debug, Deserialize)]
struct ZuordnungWunsch {
    datenpunkt: String,
    #[serde(default)]
    bezeichnung: Option<String>,
}

async fn zuordnung_setzen(
    State(welt): State<Arc<Bedienwelt>>,
    Path(adresse): Path<String>,
    Json(wunsch): Json<ZuordnungWunsch>,
) -> Result<Json<Value>, Fehler> {
    let datenpunkt = wunsch.datenpunkt.trim().to_owned();

    let richtung = {
        let mut konfiguration = sperren(&welt.konfiguration);
        konfiguration.zuordnung_setzen(&adresse, &datenpunkt, wunsch.bezeichnung.as_deref())?;
        konfiguration.datenpunkt_richtung(&datenpunkt)?
    };
    welt.stand_erneuern()?;

    // Ein Ausgang wird beim Umbenennen zurueckgesetzt — das gehoert gesagt,
    // weil dabei ein Licht ausgeht. Ein Eingang wird nicht geschaltet, er
    // meldet nur; ihm "startet aus" nachzusagen, waere schlicht falsch.
    let hinweis = match richtung {
        Some(Leserichtung::Ausgang) => "Der Ausgang startet unter dem neuen Namen aus.",
        Some(Leserichtung::Eingang) => "Der Eingang meldet ab sofort unter dem neuen Namen.",
        // Unmittelbar nach dem Setzen gibt es die Zuordnung; ein leeres
        // Ergebnis waere ein Fehler anderswo. Dann lieber nichts behaupten,
        // was die Richtung angeht.
        None => "Der Kanal trägt ab sofort den neuen Namen.",
    };

    Ok(Json(json!({
        "adresse": adresse,
        "datenpunkt": datenpunkt,
        "hinweis": hinweis,
    })))
}

async fn zuordnung_loesen(
    State(welt): State<Arc<Bedienwelt>>,
    Path(adresse): Path<String>,
) -> Result<StatusCode, Fehler> {
    let geloest = sperren(&welt.konfiguration).zuordnung_loesen(&adresse)?;
    if !geloest {
        return Err(Fehler::NichtGefunden(format!(
            "der Kanal {adresse} ist nicht benannt"
        )));
    }
    welt.stand_erneuern()?;
    Ok(StatusCode::NO_CONTENT)
}

// ----- Raeume --------------------------------------------------------------

async fn raeume(State(welt): State<Arc<Bedienwelt>>) -> Result<Json<Value>, Fehler> {
    let raeume = sperren(&welt.konfiguration).raeume()?;
    Ok(Json(json!({
        "raeume": raeume.iter().map(|raum| json!({
            "id": raum.id,
            "name": raum.name,
            "reihenfolge": raum.reihenfolge,
        })).collect::<Vec<_>>(),
    })))
}

#[derive(Debug, Deserialize)]
struct RaumWunsch {
    name: String,
}

async fn raum_anlegen(
    State(welt): State<Arc<Bedienwelt>>,
    Json(wunsch): Json<RaumWunsch>,
) -> Result<(StatusCode, Json<Value>), Fehler> {
    let id = sperren(&welt.konfiguration).raum_anlegen(&wunsch.name)?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": id, "name": wunsch.name.trim() })),
    ))
}

async fn raum_umbenennen(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
    Json(wunsch): Json<RaumWunsch>,
) -> Result<StatusCode, Fehler> {
    if sperren(&welt.konfiguration).raum_umbenennen(id, &wunsch.name)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Fehler::NichtGefunden(format!(
            "kein Raum mit der Nummer {id}"
        )))
    }
}

async fn raum_loeschen(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
) -> Result<StatusCode, Fehler> {
    if sperren(&welt.konfiguration).raum_loeschen(id)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Fehler::NichtGefunden(format!(
            "kein Raum mit der Nummer {id}"
        )))
    }
}

#[derive(Debug, Deserialize)]
struct Reihenfolge {
    ids: Vec<i64>,
}

async fn raeume_sortieren(
    State(welt): State<Arc<Bedienwelt>>,
    Json(wunsch): Json<Reihenfolge>,
) -> Result<StatusCode, Fehler> {
    sperren(&welt.konfiguration).raeume_sortieren(&wunsch.ids)?;
    Ok(StatusCode::NO_CONTENT)
}

// ----- Geraete -------------------------------------------------------------

async fn geraete(State(welt): State<Arc<Bedienwelt>>) -> Result<Json<Value>, Fehler> {
    let (zeilen, gespeichert, kanaele) = {
        let konfiguration = sperren(&welt.konfiguration);
        let zeilen = konfiguration.geraete()?;
        // Der zuletzt gespeicherte Stand je Geraet. Er geht **immer** mit
        // hinaus, auch wenn die Position gerade gilt: die Detailansicht
        // zeigt ihn, wenn sie erklaeren muss, warum sie nicht gilt, und einen
        // zweiten Endpunkt dafuer zu oeffnen hiesse, denselben Stand zweimal
        // zu holen.
        let gespeichert: BTreeMap<i64, ha_konfiguration::AntriebspositionZeile> = konfiguration
            .antriebspositionen()?
            .into_iter()
            .map(|zeile| (zeile.geraet_id, zeile))
            .collect();
        // Einheit und Grenzen je Datenpunkt. Einmal geholt und nicht je
        // Geraet: die Liste steht auf jeder Bedienseite.
        let kanaele: BTreeMap<String, ha_konfiguration::AnalogkanalZeile> = konfiguration
            .analogkanaele()?
            .into_iter()
            .map(|zeile| (zeile.datenpunkt.clone(), zeile))
            .collect();
        (zeilen, gespeichert, kanaele)
    };
    let stand = welt.verteiler.lesen();
    let zuordnung = welt.zuordnung();

    let geraete: Vec<Value> = zeilen
        .into_iter()
        .map(|zeile| {
            let art = Geraeteart::aus_text(&zeile.art);
            let werte: BTreeMap<&str, Value> = zeile
                .rollen
                .iter()
                .map(|(rolle, datenpunkt)| {
                    let id = DatenpunktId::neu(datenpunkt.as_str());
                    (rolle.as_str(), wert_als_json(stand.lesen(&id)))
                })
                .collect();
            // "Nicht verfuegbar" ist nicht dasselbe wie "aus": haengt der
            // Datenpunkt an einer Klemme, die nicht am Bus ist, hat er keinen
            // Wert, und die Oberflaeche darf keinen vortaeuschen.
            // Der Antriebsstand haengt am Fahrpaar, nicht am Datenpunkt: die
            // Position gehoert dem Geraet als Ganzem. Benannt wird das Paar
            // ueber den Auf-Ausgang, dieselbe Festlegung wie beim Fahrbefehl.
            // Dieser Name geht **mit hinaus**: der WebSocket schickt die
            // Staende samt Namen, und die Oberflaeche findet ihren darueber
            // wieder, ohne je Takt die Datenbank zu befragen.
            //
            // **Ein Name und keine Nummer.** Die laufende Nummer des
            // Fahrpaares waere billiger zu vergleichen und trotzdem falsch:
            // sie ist ein Platz in der Geraeteliste und verschiebt sich,
            // sobald ein Antrieb dazukommt, der davor einsortiert. Eine
            // Bedienseite steht im Kiosk tagelang offen und erfaehrt von einer
            // Umkonfiguration nichts — sie laese von da an den Stand eines
            // anderen Antriebs, ohne dass es ihr jemand ansieht.
            let antriebsname = zeile
                .rollen
                .get(Rolle::Auf.als_text())
                .map(|name| DatenpunktId::neu(name.as_str()))
                .filter(|id| welt.fahrpaare().gebunden(id));
            let antrieb = antriebsname
                .as_ref()
                .and_then(|id| stand.antrieb_von(id));

            let verfuegbar = zeile.rollen.values().all(|name| {
                zuordnung
                    .eintrag(&DatenpunktId::neu(name.as_str()))
                    .is_some()
            });

            json!({
                "id": zeile.id,
                "name": zeile.name,
                "art": zeile.art,
                "art_bekannt": art.is_ok(),
                "schaltbar": art.as_ref().map(|art| art.schaltbar()).unwrap_or(false),
                // Die Oberflaeche soll die Kachel an einer **Eigenschaft**
                // festmachen und nicht an `art === "rollladen"`. Sonst braucht
                // jede neue fahrbare Art — Markise, Tor — eine Aenderung an der
                // Oberflaeche, obwohl sich dort nichts geaendert hat.
                "fahrbar": art.as_ref().map(|art| art.fahrbar()).unwrap_or(false),
                "raum": zeile.raum,
                "reihenfolge": zeile.reihenfolge,
                "datenpunkte": zeile.rollen,
                // Nur bei Antrieben von Bedeutung; die Konfigurationsansicht
                // zeigt damit den geltenden Wert an, statt ihn zu raten.
                "abschaltgrenze_ms": zeile.abschaltgrenze_ms,
                // **Schaetzung aus Fahrdauer, keine Messung** — es gibt keinen
                // Geber am Rollladen. `null` heisst unbekannt und ist nicht
                // null Prozent.
                "antrieb": antriebsname.as_ref().map(|id| id.text()),
                "position_prozent": antrieb.map(|stand| prozent(stand.position())).unwrap_or(Value::Null),
                // **Warum es keine gibt** — und zwar der konkrete Grund, nicht
                // „unbekannt". Eine Sammelmeldung zwang den Bediener bei jedem
                // Vorkommnis zum Raten, ob er messen, referenzieren oder gar
                // nichts tun muss. `null`, solange es eine Position gibt.
                "position_grund": antrieb
                    .and_then(|stand| stand.lage.grund())
                    .map(Positionsgrund::als_text),
                // Der zuletzt gespeicherte Stand, datiert. Die Detailansicht
                // zeigt ihn neben dem Grund: „62 % von gestern abend" ist eine
                // Auskunft, „unbekannt" allein ist keine.
                "letzte_position": letzte_position(gespeichert.get(&zeile.id)),
                "fahrziel_prozent": antrieb.map(|stand| prozent(stand.ziel)).unwrap_or(Value::Null),
                // Die gemessene Fahrdauer, oder `null`. Ohne sie gibt es keine
                // Position — die Oberflaeche macht daran ihren Hinweis fest
                // und muss die Bedingung nicht selbst kennen.
                "fahrdauer_ms": zeile.fahrdauer_ms,
                // Woher die Zahl stammt und seit wann. `null` heisst „weiss
                // niemand" — bei einer Anlage, die aelter ist als diese
                // Spalten. Die Oberflaeche sagt das so und raet nicht.
                "fahrdauer_herkunft": zeile.fahrdauer_herkunft,
                "fahrdauer_seit": zeile.fahrdauer_seit,
                // Steht sie auf `false`, ueberlebt die Position einen
                // Neustart. Die Konfigurationsansicht zeigt den geltenden Wert
                // an, statt die Vorgabe zu raten.
                "von_hand_verstellbar": zeile.von_hand_verstellbar,
                // Die dritte Eigenschaft neben `schaltbar` und `fahrbar`, und
                // sie steht aus demselben Grund hier: die Oberflaeche macht
                // den Schieber daran fest und nicht an der Art.
                "stellbar": art.as_ref().map(|art| art.stellbar()).unwrap_or(false),
                "analog": analogsicht(&kanaele, &zeile),
                "verfuegbar": verfuegbar,
                "werte": werte,
            })
        })
        .collect();

    Ok(Json(json!({
        "stand": stand.stand(),
        // Seit wann dieser Prozess laeuft, in Unix-Sekunden. Die Oberflaeche
        // baut daraus „seit dem Neustart um HH:MM" — sie kennt die Zeitzone
        // des Panels, dieses Crate nicht.
        "gestartet_am": gestartet_am(),
        "geraete": geraete,
    })))
}

/// Was ein Geraet ueber seinen Analogkanal zu sagen hat.
///
/// `null` an allem, was an keinem haengt — ein Licht, ein Rollladen, ein
/// Taster. Sonst ein Block mit allem, was die Kachel braucht, und mit einem
/// Grund, wo etwas fehlt.
///
/// # Warum die Einheit hier steht und nicht am Wert
///
/// Weil sie zum **Kanal** gehoert und nicht zum Augenblick. Der WebSocket
/// schickt jede Sekunde Zahlen; die Einheit aendert sich, wenn jemand den
/// Schaltschrank umbaut. Sie mitzuschicken hiesse, dieselbe Zeichenkette
/// fuenfzigmal je Sekunde ueber die Leitung zu geben.
///
/// # Die zwei Einheiten
///
/// `einheit` ist die des Kanals — `"%"`, `"°C"` —, und in ihr steht alles, was
/// die Sicherheitsschicht sieht: der Wert, die Grenzen, ein Stellbefehl.
/// `anzeige` traegt daneben die **umgerechnete** Groesse eines
/// Messwertgeraets, mit ihrer eigenen Einheit. Die Oberflaeche zeigt `anzeige`,
/// wo es sie gibt, und sonst den Wert der Kanaleinheit.
fn analogsicht(
    kanaele: &BTreeMap<String, ha_konfiguration::AnalogkanalZeile>,
    zeile: &ha_konfiguration::GeraetZeile,
) -> Value {
    let Some(kanal) = zeile
        .rollen
        .values()
        .find_map(|name| kanaele.get(name.as_str()))
    else {
        return Value::Null;
    };

    let grenzen = match (kanal.grenze_min, kanal.grenze_max) {
        (Some(min), Some(max)) => json!({ "min": min, "max": max }),
        _ => Value::Null,
    };
    // Die Umrechnung entsteht aus denselben vier Zahlen wie in der Fachlogik
    // und ueber dieselbe Pruefung: ein Rohbereich ohne Breite ergibt keine.
    let umrechnung = match (
        zeile.roh_min,
        zeile.roh_max,
        zeile.anzeige_min,
        zeile.anzeige_max,
    ) {
        (Some(roh_min), Some(roh_max), Some(anzeige_min), Some(anzeige_max)) => json!({
            "roh_min": roh_min,
            "roh_max": roh_max,
            "anzeige_min": anzeige_min,
            "anzeige_max": anzeige_max,
            // Woher die Zahlen stammen und seit wann — dieselbe Auskunft wie
            // bei der Fahrdauer und aus demselben Grund.
            "herkunft": zeile.umrechnung_herkunft,
            "seit": zeile.umrechnung_seit,
        }),
        _ => Value::Null,
    };

    json!({
        "adresse": kanal.adresse,
        "einheit": kanal.einheit,
        "richtung": richtung_als_text(kanal.richtung),
        // `null` heisst: keine Grenzen eingetragen, und dann nimmt der Ausgang
        // **keinen Wert an** (Sicherheitsregel 5). Genau dafuer steht die
        // Angabe hier — ein Dimmer, der nicht reagiert, ist sonst von einem
        // defekten nicht zu unterscheiden.
        "grenzen": grenzen,
        "anzeige_einheit": zeile.anzeige_einheit,
        "umrechnung": umrechnung,
    })
}

/// Der zuletzt gespeicherte Stand eines Antriebs, wie die Oberflaeche ihn
/// anzeigt.
///
/// `null`, wo noch nie etwas gespeichert wurde. Die Position steht in
/// **Prozent** wie ueberall nach aussen; `gespeichert_am` ist `null` bei
/// Saetzen aus der Zeit vor Schemaversion 12, und die Oberflaeche sagt dann
/// „Zeitpunkt unbekannt", statt zu raten.
fn letzte_position(zeile: Option<&ha_konfiguration::AntriebspositionZeile>) -> Value {
    let Some(zeile) = zeile else {
        return Value::Null;
    };
    json!({
        "prozent": zeile
            .position
            .map(|wert| prozent(Some(wert.clamp(0, 1000) as u16)))
            .unwrap_or(Value::Null),
        "richtung": zeile.richtung,
        "fuhr": zeile.fuhr,
        "gespeichert_am": zeile.gespeichert_am,
    })
}

#[derive(Debug, Deserialize)]
struct GeraetWunsch {
    name: String,
    art: String,
    #[serde(default)]
    raum: Option<i64>,
    /// Rolle auf Datenpunktnamen, etwa `{"schalten": "licht.kueche"}`.
    datenpunkte: BTreeMap<String, String>,
}

async fn geraet_anlegen(
    State(welt): State<Arc<Bedienwelt>>,
    Json(wunsch): Json<GeraetWunsch>,
) -> Result<(StatusCode, Json<Value>), Fehler> {
    let mut konfiguration = sperren(&welt.konfiguration);
    geraet_pruefen(&konfiguration, &wunsch.art, &wunsch.datenpunkte)?;

    let id = konfiguration.geraet_anlegen(
        &wunsch.name,
        &wunsch.art,
        wunsch.raum,
        &wunsch.datenpunkte,
    )?;
    // Vor dem Erneuern loslassen: `stand_erneuern` nimmt dieselbe Sperre.
    drop(konfiguration);

    // Ein Antrieb entsteht **hier** — vorher waren es zwei gewoehnliche
    // Ausgaenge. Ohne diesen Anstoss bekaeme die Sicherheitsschicht ihr
    // Fahrpaar erst bei der naechsten Aenderung an irgendetwas anderem, und
    // bis dahin liesse sich jede Richtung einzeln schalten.
    welt.stand_erneuern()?;

    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

/// Prueft ein Geraet, bevor es in die Datenbank geht.
///
/// Diese Uebersetzung von Text nach Fachbegriff sitzt bewusst hier und nicht in
/// `ha-konfiguration`: nach den Abhaengigkeitsregeln kennt die Konfiguration
/// `ha-geraete` nicht. `ha-api` ist die Stelle, an der beide zusammenkommen —
/// und die Stelle, an der Eingaben von aussen geprueft gehoeren.
fn geraet_pruefen(
    konfiguration: &ha_konfiguration::Konfiguration,
    art: &str,
    datenpunkte: &BTreeMap<String, String>,
) -> Result<(), Fehler> {
    let art = Geraeteart::aus_text(art)?;

    let mut rollen = Vec::new();
    for (rolle, datenpunkt) in datenpunkte {
        let rolle = Rolle::aus_text(rolle)?;
        rollen.push(rolle);

        match konfiguration.datenpunkt_richtung(datenpunkt)? {
            None => return Err(KonfigFehler::DatenpunktUnbekannt(datenpunkt.clone()).into()),
            Some(richtung) if richtung != rolle.richtung() => {
                return Err(Geraetefehler::RichtungFalsch {
                    rolle,
                    erwartet: rolle.richtung(),
                }
                .into())
            }
            Some(_) => {}
        }
    }

    // Ueber ein leeres Geraet baut sich `Geraet::rollen_pruefen` die Antwort
    // selbst — dieselbe Pruefung wie in der Fachlogik, nicht eine zweite
    // daneben.
    let probe = Geraet {
        id: 0,
        name: String::new(),
        art,
        raum: None,
        reihenfolge: 0,
        datenpunkte: rollen
            .into_iter()
            .map(|rolle| (rolle, DatenpunktId::neu("")))
            .collect(),
        anwert: None,
    };
    probe.rollen_pruefen()?;
    Ok(())
}

#[derive(Debug, Deserialize)]
struct GeraetAenderung {
    #[serde(default)]
    name: Option<String>,
    /// Doppeltes `Option`: aussen "nicht angegeben", innen "keinem Raum
    /// zugeordnet".
    #[serde(default, deserialize_with = "doppelt_optional")]
    raum: Option<Option<i64>>,
    #[serde(default)]
    reihenfolge: Option<i64>,
    /// Hoechstdauer einer Fahrt in Millisekunden — nur bei Antrieben von
    /// Bedeutung.
    #[serde(default)]
    abschaltgrenze_ms: Option<i64>,
    /// Gemessene Fahrdauer von Endlage zu Endlage, in Millisekunden.
    ///
    /// Doppeltes `Option` wie beim Raum, und hier traegt der Unterschied
    /// etwas: aussen „nicht angegeben, also unveraendert", innen
    /// `null` = „nicht gemessen". Ohne die Unterscheidung liesse sich eine
    /// einmal eingetragene Fahrdauer nie wieder austragen.
    #[serde(default, deserialize_with = "doppelt_optional")]
    fahrdauer_ms: Option<Option<i64>>,
    /// Auf welchem Weg die Fahrdauer hereinkam: `"gemessen"` oder `"hand"`.
    ///
    /// Nur zusammen mit `fahrdauer_ms` von Bedeutung. Fehlt die Angabe, gilt
    /// `"hand"` — eine unbeschriftete Eintragung **ist** eine Handeingabe, und
    /// „gemessen" darf nur sagen, wer wirklich gemessen hat.
    #[serde(default)]
    fahrdauer_herkunft: Option<String>,
    /// Ob sich das Geraet auch ohne die Steuerung bewegen laesst.
    ///
    /// Steht sie auf `false`, ueberlebt die Position einen Neustart. Ein
    /// schlichtes `Option`: hier gibt es kein „ausdruecklich unbekannt", die
    /// Angabe ist entweder ja oder nein.
    #[serde(default)]
    von_hand_verstellbar: Option<bool>,
}

fn doppelt_optional<'de, D>(geber: D) -> Result<Option<Option<i64>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<i64>::deserialize(geber).map(Some)
}

async fn geraet_aendern(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
    Json(aenderung): Json<GeraetAenderung>,
) -> Result<StatusCode, Fehler> {
    let herkunft = match aenderung.fahrdauer_herkunft.as_deref() {
        Some(text) => Herkunft::aus_text(text)?,
        None => Herkunft::Hand,
    };
    let geaendert = sperren(&welt.konfiguration).geraet_aendern(
        id,
        aenderung.name.as_deref(),
        aenderung.raum,
        aenderung.reihenfolge,
        aenderung.abschaltgrenze_ms,
        aenderung.fahrdauer_ms,
        herkunft,
        aenderung.von_hand_verstellbar,
    )?;
    if geaendert {
        // Die Abschaltgrenze steht im Fahrpaar, und das faehrt der Zyklus
        // ab. Ohne diesen Anstoss gaelte die neue Grenze erst nach einem
        // Neustart — eine Sicherheitsregel, die stillschweigend die alte
        // bleibt, ist die schlechteste Sorte.
        welt.stand_erneuern()?;
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Fehler::NichtGefunden(format!(
            "kein Gerät mit der Nummer {id}"
        )))
    }
}

/// Die Geraete **eines** Raums in eine Reihenfolge bringen.
///
/// # Warum der Raum im Rumpf steht und nicht im Weg
///
/// Weil „ohne Raum" dazugehoert: auf der Bedienseite ist es eine eigene Zeile
/// mit eigener Reihenfolge, und `null` laesst sich nicht als Wegabschnitt
/// schreiben. Ein zweiter Weg nur fuer diesen einen Fall waere dieselbe
/// Handlung an zwei Stellen.
#[derive(Debug, Deserialize)]
struct GeraeteReihenfolge {
    #[serde(default)]
    raum: Option<i64>,
    ids: Vec<i64>,
}

async fn geraete_sortieren(
    State(welt): State<Arc<Bedienwelt>>,
    Json(wunsch): Json<GeraeteReihenfolge>,
) -> Result<StatusCode, Fehler> {
    sperren(&welt.konfiguration).geraete_sortieren(wunsch.raum, &wunsch.ids)?;
    // Kein `stand_erneuern`: die Reihenfolge ist Anzeige. Zuordnung,
    // Verknuepfungen und Fahrpaare bleiben, wie sie sind — der Zyklus hat von
    // dieser Aenderung nichts zu erfahren.
    Ok(StatusCode::NO_CONTENT)
}

async fn geraet_loeschen(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
) -> Result<StatusCode, Fehler> {
    if sperren(&welt.konfiguration).geraet_loeschen(id)? {
        // Mit dem Geraet faellt sein Fahrpaar weg: die beiden Ausgaenge sind
        // danach wieder gewoehnliche Schaltausgaenge, und sie starten aus.
        welt.stand_erneuern()?;
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Fehler::NichtGefunden(format!(
            "kein Gerät mit der Nummer {id}"
        )))
    }
}

#[derive(Debug, Deserialize)]
struct SchaltWunsch {
    an: bool,
}

/// Baut aus der gespeicherten Zeile das Geraet, das Befehle erzeugen kann.
///
/// Die Uebersetzung von Text nach Typ liegt hier, wo `ha-konfiguration` und
/// `ha-geraete` zusammenkommen — dieselbe Grenze wie bei `fahrpaare_aufbauen`.
pub(crate) fn geraet_laden(welt: &Bedienwelt, id: i64) -> Result<Geraet, Fehler> {
    let zeile = sperren(&welt.konfiguration)
        .geraet(id)?
        .ok_or_else(|| Fehler::NichtGefunden(format!("kein Gerät mit der Nummer {id}")))?;
    geraet_deuten(zeile)
}

/// Uebersetzt eine gespeicherte Zeile in das Geraet der Fachlogik.
fn geraet_deuten(zeile: ha_konfiguration::GeraetZeile) -> Result<Geraet, Fehler> {
    let mut datenpunkte = BTreeMap::new();
    for (rolle, name) in &zeile.rollen {
        datenpunkte.insert(Rolle::aus_text(rolle)?, DatenpunktId::neu(name.as_str()));
    }
    Ok(Geraet {
        id: zeile.id,
        name: zeile.name,
        art: Geraeteart::aus_text(&zeile.art)?,
        raum: zeile.raum,
        reihenfolge: zeile.reihenfolge,
        datenpunkte,
        // Kommt mit der Zeile aus der Datenbank, damit ihn kein Befehlsweg
        // vergessen kann — siehe `GeraetZeile::dimmwert`.
        anwert: zeile.dimmwert.map(Tausendstel::neu),
    })
}

async fn geraet_schalten(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
    Json(wunsch): Json<SchaltWunsch>,
) -> Result<StatusCode, Fehler> {
    let geraet = geraet_laden(&welt, id)?;
    befehl_senden(&welt, geraet.schaltbefehl(wunsch.an)?)
}

/// Der Wert, den ein stellbares Geraet annehmen soll.
///
/// **Tausendstel der Kanaleinheit**, wie ueberall unterhalb der Anzeige: 47,3 %
/// sind `47300`. Nicht in der Anzeigeeinheit eines Messwertgeraets — die gibt
/// es an einem Ausgang nicht, und eine Zahl, deren Einheit von der
/// Konfiguration abhinge, waere an einem Bedienweg die falsche Art von Angabe.
#[derive(Debug, Deserialize)]
struct StellWunsch {
    tausendstel: i32,
}

/// Stellt ein dimmbares Licht auf einen Wert.
///
/// **Begrenzt wird hier nichts.** Der Befehl geht durch dieselbe Queue wie ein
/// Fingerdruck auf eine Lichtkachel, und die Sicherheitsschicht kappt ihn auf
/// die Grenzen, die am Kanal stehen — oder weist ihn ab, wenn dort keine
/// stehen (Sicherheitsregel 5). Wer diesen Weg umgeht und den Wert von Hand in
/// die Befehlsqueue legte, bekaeme genau dieselbe Begrenzung.
async fn geraet_stellen(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
    Json(wunsch): Json<StellWunsch>,
) -> Result<StatusCode, Fehler> {
    let geraet = geraet_laden(&welt, id)?;
    befehl_senden(
        &welt,
        geraet.stellbefehl(Tausendstel::neu(wunsch.tausendstel))?,
    )
}

/// Die Umrechnung eines Messwertgeraets, wie die Oberflaeche sie schickt.
#[derive(Debug, Deserialize)]
struct UmrechnungWunsch {
    einheit: String,
    roh_min: i32,
    roh_max: i32,
    anzeige_min: i32,
    anzeige_max: i32,
    /// `"gemessen"` oder `"hand"`. Fehlt sie, gilt `"hand"` — wer nichts sagt,
    /// hat getippt, und eine getippte Zahl ist oft geschaetzt. Dieselbe
    /// Vorgabe wie bei der Fahrdauer.
    #[serde(default)]
    herkunft: Option<String>,
}

/// Traegt die Umrechnung eines Messwertgeraets ein.
///
/// **Sie beruehrt keinen Ausgang.** Was hier eingestellt wird, ist die
/// Beschriftung einer Anzeige: welche Groesse der Fuehler meint. Die Grenzen,
/// die etwas erzwingen, stehen am Kanal und heissen anders.
///
/// Deshalb geht danach auch **kein** neuer Stand hinunter: der Zyklus erfaehrt
/// von dieser Aenderung nichts, weil ihn nichts davon angeht. Der
/// Konfigurationszaehler steigt trotzdem — die Bedienseite muss die Kachel neu
/// beschriften.
async fn umrechnung_setzen(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
    Json(wunsch): Json<UmrechnungWunsch>,
) -> Result<Json<Value>, Fehler> {
    let herkunft = match wunsch.herkunft.as_deref() {
        Some(text) => ha_konfiguration::Herkunft::aus_text(text)?,
        None => ha_konfiguration::Herkunft::Hand,
    };
    let eingabe = ha_konfiguration::UmrechnungEingabe {
        einheit: wunsch.einheit,
        roh_min: wunsch.roh_min,
        roh_max: wunsch.roh_max,
        anzeige_min: wunsch.anzeige_min,
        anzeige_max: wunsch.anzeige_max,
    };
    sperren(&welt.konfiguration).geraet_umrechnung_setzen(id, Some(&eingabe), herkunft)?;
    welt.konfiguration_geaendert();

    Ok(Json(json!({
        "id": id,
        "einheit": eingabe.einheit,
        "hinweis": "Die Anzeige rechnet ab sofort in dieser Einheit.",
    })))
}

/// Nimmt die Umrechnung zurueck.
///
/// Danach zeigt das Geraet den Wert der **Kanaleinheit** — also das, was am
/// Draht anliegt. Das ist keine Fehlanzeige, sondern die ehrlichere: ohne
/// Umrechnung weiss niemand, welche Groesse gemeint ist.
async fn umrechnung_loeschen(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, Fehler> {
    sperren(&welt.konfiguration).geraet_umrechnung_setzen(
        id,
        None,
        ha_konfiguration::Herkunft::Hand,
    )?;
    welt.konfiguration_geaendert();

    Ok(Json(json!({
        "id": id,
        "hinweis": "Ohne Umrechnung zeigt das Gerät den Wert seines Kanals.",
    })))
}

#[derive(Debug, Deserialize)]
struct FahrWunsch {
    /// `"auf"`, `"ab"` oder `"halt"`.
    fahrt: String,
    /// Ob der Finger auf der Taste liegt.
    ///
    /// `false` (die Vorgabe) ist das kurze Antippen: der Antrieb faehrt bis in
    /// die Endlage durch. `true` ist das Gedrueckthalten — dann gilt der
    /// Befehl nur fuer die Totmannfrist, und die Oberflaeche muss ihn
    /// nachschicken, solange der Finger liegt.
    ///
    /// **Die Vorgabe ist mit Bedacht die harmlosere.** Eine Oberflaeche, die
    /// das Feld nicht kennt, bekommt einen gewoehnlichen Fahrbefehl mit der
    /// Abschaltgrenze darueber — nicht einen, der nach 300 ms endet und
    /// wie ein Wackelkontakt aussieht.
    #[serde(default)]
    gehalten: bool,
}

#[derive(Debug, Deserialize)]
struct FahrzielWunsch {
    /// Zielposition in Prozent: 0 = ganz oben/offen, 100 = ganz
    /// unten/geschlossen.
    ///
    /// Nach aussen Prozent, nach innen Promille — die Schaetzung rechnet in
    /// Millisekunden, und bei zwanzig Sekunden Fahrdauer waere ein
    /// Prozentschritt 200 ms grob.
    prozent: f64,
}

/// Faehrt einen Antrieb auf, ab oder haelt ihn an.
///
/// # Warum das ein eigener Endpunkt ist und kein Schalten
///
/// Ein Antrieb kennt kein „an". Er hat zwei gegenlaeufige Ausgaenge, von denen
/// nie beide bestromt sein duerfen, und die Entscheidung darueber gehoert nicht
/// hierher: dieser Endpunkt erzeugt einen [`Befehl::Fahren`] und legt ihn in
/// dieselbe Queue wie jeder Schaltbefehl. Verriegelung, Umschaltpause und
/// Abschaltgrenze erzwingt `ha-sicherheit` beim Schreiben ins
/// Prozessabbild — hier steht keine dieser Regeln, und sie liesse sich hier
/// auch nicht umgehen.
///
/// Die beiden Gesten unterscheiden sich nur in `gehalten` — die Frist selbst
/// steht in `ha-sicherheit` und wird dort erzwungen. Diese Schicht darf sie
/// nicht kennen und schon gar nicht setzen: eine Bedienung, die ihre eigene
/// Totmannfrist mitbringt, waere keine.
///
/// [`Befehl::Fahren`]: ha_kern::befehl::Befehl::Fahren
async fn geraet_fahren(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
    Json(wunsch): Json<FahrWunsch>,
) -> Result<StatusCode, Fehler> {
    let fahrt = fahrt_deuten(&wunsch.fahrt)?;
    let dauer = if wunsch.gehalten {
        ha_kern::befehl::Hoechstdauer::Getastet
    } else {
        ha_kern::befehl::Hoechstdauer::Voll
    };

    let geraet = geraet_laden(&welt, id)?;
    befehl_senden(&welt, geraet.fahrbefehl(fahrt, dauer)?)
}

/// Faehrt einen Antrieb auf eine Position.
///
/// # Warum die Ablehnung erst spaeter kommt
///
/// Bei **unbekannter** Position gibt es keine Richtung zum Ziel, und der
/// Befehl ist nicht ausfuehrbar. Das laesst sich hier nicht entscheiden: die
/// Position lebt im Buszyklus, und was diese Schicht ueber den Schnappschuss
/// saehe, waere bis zu einen Abholtakt alt. Antworten wird deshalb wie ueberall
/// „angenommen", und die Ablehnung erscheint als Meldung — dieselbe Zusage wie
/// bei jedem anderen Befehl: die API sagt nicht „erledigt", sie sagt
/// „unterwegs".
async fn geraet_fahrziel(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
    Json(wunsch): Json<FahrzielWunsch>,
) -> Result<StatusCode, Fehler> {
    if !(0.0..=100.0).contains(&wunsch.prozent) {
        return Err(Fehler::Ungueltig(format!(
            "die Zielposition muss zwischen 0 % (ganz oben) und 100 % (ganz unten) liegen, \
             nicht {} %",
            wunsch.prozent
        )));
    }

    let geraet = geraet_laden(&welt, id)?;
    befehl_senden(&welt, geraet.fahrzielbefehl(promille(wunsch.prozent))?)
}

/// Der Wortlaut, mit dem die Oberflaeche eine Fahrt anfordert.
///
/// Gedeutet wird er in `ha_kern::befehl` und nicht hier — wer eine vierte
/// Moeglichkeit einfuehrt, soll sie dort benennen muessen, wo er sie erfindet.
fn fahrt_deuten(text: &str) -> Result<ha_kern::befehl::Fahrt, Fehler> {
    ha_kern::befehl::Fahrt::aus_text(text).ok_or_else(|| {
        Fehler::Ungueltig(format!(
            "unbekannte Fahrt: {text} — möglich sind „auf“, „ab“ und „halt“"
        ))
    })
}

/// Prozent aus der Oberflaeche in Promille fuer den Kern.
fn promille(prozent: f64) -> u16 {
    (prozent * 10.0).round().clamp(0.0, 1000.0) as u16
}

/// Promille aus dem Kern in Prozent fuer die Oberflaeche.
///
/// `None` wird zu `null` und heisst **unbekannt** — nicht null Prozent. Das ist
/// dieselbe Unterscheidung wie bei einem Datenpunkt ohne Wert, und sie ist
/// hier genauso wichtig: ein Rollladen, dessen Lage niemand kennt, darf nicht
/// als „ganz offen" erscheinen.
pub(crate) fn prozent(promille: Option<ha_kern::fahrstrecke::Promille>) -> Value {
    match promille {
        // Eine Nachkommastelle: mehr behauptet eine Schaetzung aus Fahrdauer
        // nicht, und weniger liesse den Balken springen.
        Some(wert) => json!(f64::from(wert) / 10.0),
        None => Value::Null,
    }
}

#[derive(Debug, Deserialize)]
struct WertWunsch {
    wert: bool,
}

/// Schaltet einen einzelnen Datenpunkt.
///
/// Der Weg fuers Einmessen: unbenannte Kanaele heissen wie ihre Adresse und
/// lassen sich damit sofort schalten, ohne dass jemand benennen muesste, was er
/// noch nicht kennt. Kein Sondermodus — derselbe Befehlsweg wie beim Panel.
async fn datenpunkt_schalten(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<String>,
    Json(wunsch): Json<WertWunsch>,
) -> Result<StatusCode, Fehler> {
    schalten(&welt, &DatenpunktId::neu(id), Wert::Digital(wunsch.wert))
}

fn schalten(welt: &Bedienwelt, id: &DatenpunktId, wert: Wert) -> Result<StatusCode, Fehler> {
    befehl_senden(
        welt,
        ha_kern::befehl::Befehl::Schalten {
            datenpunkt: id.clone(),
            wert,
        },
    )
}

/// Prueft, ob der Datenpunkt bedienbar ist, und legt den Befehl in die Queue.
///
/// Die eine Stelle, an der diese Schicht nach unten spricht. Was danach
/// geschieht, entscheidet die Sicherheitsschicht — hier wird nur abgewiesen,
/// was der Nutzer sofort erklaert bekommen soll, statt es im Zyklus verpuffen
/// zu lassen.
pub(crate) fn befehl_senden(welt: &Bedienwelt, befehl: ha_kern::befehl::Befehl) -> Result<StatusCode, Fehler> {
    let id = befehl.datenpunkt();
    let zuordnung = welt.zuordnung();
    let Some(eintrag) = zuordnung.eintrag(id) else {
        return Err(Fehler::NichtVerfuegbar(format!(
            "der Datenpunkt {id} ist nicht am Bus — die Klemme fehlt oder der Name ist unbekannt"
        )));
    };

    match eintrag.richtung {
        Leserichtung::Ausgang => {}
        Leserichtung::Eingang => {
            return Err(Fehler::Entgegenstehend(format!(
                "{id} ist ein Eingang; auf einen Eingang lässt sich nicht schreiben"
            )))
        }
    }

    // Ein Fahrausgang wird nur ueber Fahrbefehle bedient. Die Sicherheitsschicht
    // lehnt einen Schaltbefehl auf ihn ohnehin ab — dort aber lautlos, im
    // Zyklus, wo niemand hinsieht. Hier bekommt der Nutzer den Grund.
    //
    // Der `match` ueber den Befehl ist Absicht: ein neuer Befehlstyp muss hier
    // dieselbe Entscheidung treffen wie in `ha-sicherheit`.
    //
    // **Die eine Pruefung, die der Stimmigkeitstrichter nicht abdeckt**, und
    // zwar aus einem strukturellen Grund: ein Befehl schreibt nichts in die
    // Konfiguration. Er stellt keinen Zustand her, den man abnehmen koennte —
    // er wird abgesetzt oder nicht. Was der Trichter prueft, ist der Bestand;
    // was hier geprueft wird, ist ein Vorgang.
    match &befehl {
        ha_kern::befehl::Befehl::Schalten { datenpunkt, .. }
        | ha_kern::befehl::Befehl::Umschalten { datenpunkt } => {
            if welt.fahrpaare().gebunden(datenpunkt) {
                return Err(Fehler::Entgegenstehend(format!(
                    "{datenpunkt} gehört zu einem Antrieb; \
                     ein Fahrausgang wird gefahren, nicht geschaltet"
                )));
            }
        }
        // Beide Fahrwege gehen an der Pruefung oben vorbei — sie **sollen**
        // ja auf einen Fahrausgang wirken. Der `match` steht trotzdem
        // ausgeschrieben da: ein neuer Befehlstyp muss hier dieselbe
        // Entscheidung treffen wie in `ha-sicherheit`.
        ha_kern::befehl::Befehl::Fahren { .. } | ha_kern::befehl::Befehl::FahrenNach { .. } => {}
    }

    welt.befehle
        .senden(befehl)
        .map_err(|fehler| Fehler::Zyklus(fehler.to_string()))?;

    // Angenommen, nicht ausgefuehrt: der Befehl wirkt im naechsten Takt, und
    // was dabei herauskommt, meldet der Zyklus ueber den WebSocket. Ein
    // "erledigt" waere hier eine Behauptung ueber die Anlage, die diese Schicht
    // gar nicht pruefen kann.
    Ok(StatusCode::ACCEPTED)
}

// ----- Gruppen -------------------------------------------------------------

/// Baut aus der gespeicherten Zeile die Gruppe, die Befehle erzeugen kann.
///
/// Ein Mitglied, dessen Art dieser Programmstand nicht kennt, laesst die ganze
/// Gruppe scheitern statt still herauszufallen: eine Gruppe, die einen Teil
/// ihrer Mitglieder nicht bedient, waere schlimmer als eine, die absagt.
pub(crate) fn gruppe_laden(welt: &Bedienwelt, id: i64) -> Result<Gruppe, Fehler> {
    let konfiguration = sperren(&welt.konfiguration);
    let zeile = konfiguration
        .gruppe(id)?
        .ok_or_else(|| Fehler::NichtGefunden(format!("keine Gruppe mit der Nummer {id}")))?;
    let geraete: BTreeMap<i64, ha_konfiguration::GeraetZeile> = konfiguration
        .geraete()?
        .into_iter()
        .map(|geraet| (geraet.id, geraet))
        .collect();
    drop(konfiguration);

    let mut mitglieder = Vec::new();
    for geraet_id in &zeile.mitglieder {
        // Ueber den Fremdschluessel kann es das nicht geben; geraten wird
        // trotzdem nicht.
        let geraet = geraete.get(geraet_id).cloned().ok_or_else(|| {
            Fehler::NichtGefunden(format!("kein Gerät mit der Nummer {geraet_id}"))
        })?;
        mitglieder.push(geraet_deuten(geraet)?);
    }

    Ok(Gruppe {
        id: zeile.id,
        name: zeile.name,
        mitglieder,
    })
}

async fn gruppen(State(welt): State<Arc<Bedienwelt>>) -> Result<Json<Value>, Fehler> {
    let konfiguration = sperren(&welt.konfiguration);
    let zeilen = konfiguration.gruppen()?;
    let geraete: BTreeMap<i64, ha_konfiguration::GeraetZeile> = konfiguration
        .geraete()?
        .into_iter()
        .map(|geraet| (geraet.id, geraet))
        .collect();
    drop(konfiguration);

    let gruppen: Vec<Value> = zeilen
        .into_iter()
        .map(|zeile| {
            // Die Mitglieder als Geraete der Fachlogik, soweit ihre Art bekannt
            // ist. Was hier herausfaellt, macht die Gruppe nicht bedienbar —
            // und genau das soll die Oberflaeche anzeigen.
            let gedeutet: Vec<Geraet> = zeile
                .mitglieder
                .iter()
                .filter_map(|id| geraete.get(id).cloned())
                .filter_map(|geraet| geraet_deuten(geraet).ok())
                .collect();
            let vollstaendig = gedeutet.len() == zeile.mitglieder.len();
            let gruppe = Gruppe {
                id: zeile.id,
                name: zeile.name.clone(),
                mitglieder: gedeutet,
            };

            json!({
                "id": zeile.id,
                "name": zeile.name,
                "reihenfolge": zeile.reihenfolge,
                // Die Oberflaeche macht ihre Tasten an diesen beiden
                // Eigenschaften fest und nicht an der Art der Mitglieder — wie
                // bei den Geraeten. Eine neue schaltbare Art aendert hier
                // nichts.
                //
                // Beide sind `false`, wenn ein Mitglied eine Art traegt, die
                // dieser Programmstand nicht kennt: dann liesse sich die Gruppe
                // nicht vollstaendig bedienen, und halb ist keine Antwort.
                "schaltbar": vollstaendig && gruppe.schaltbar(),
                "fahrbar": vollstaendig && gruppe.fahrbar(),
                "mitglieder": gruppe.mitglieder.iter().map(|geraet| json!({
                    "id": geraet.id,
                    "name": geraet.name,
                    "art": geraet.art.als_text(),
                    "raum": geraet.raum,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();

    Ok(Json(json!({ "gruppen": gruppen })))
}

#[derive(Debug, Deserialize)]
struct GruppeWunsch {
    name: String,
}

async fn gruppe_anlegen(
    State(welt): State<Arc<Bedienwelt>>,
    Json(wunsch): Json<GruppeWunsch>,
) -> Result<(StatusCode, Json<Value>), Fehler> {
    let id = sperren(&welt.konfiguration).gruppe_anlegen(&wunsch.name)?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": id, "name": wunsch.name.trim() })),
    ))
}

async fn gruppe_umbenennen(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
    Json(wunsch): Json<GruppeWunsch>,
) -> Result<StatusCode, Fehler> {
    if sperren(&welt.konfiguration).gruppe_umbenennen(id, &wunsch.name)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Fehler::NichtGefunden(format!(
            "keine Gruppe mit der Nummer {id}"
        )))
    }
}

async fn gruppe_loeschen(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
) -> Result<StatusCode, Fehler> {
    if sperren(&welt.konfiguration).gruppe_loeschen(id)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Fehler::NichtGefunden(format!(
            "keine Gruppe mit der Nummer {id}"
        )))
    }
}

async fn gruppen_sortieren(
    State(welt): State<Arc<Bedienwelt>>,
    Json(wunsch): Json<Reihenfolge>,
) -> Result<StatusCode, Fehler> {
    sperren(&welt.konfiguration).gruppen_sortieren(&wunsch.ids)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
struct MitgliederWunsch {
    geraet_ids: Vec<i64>,
}

/// Setzt die Mitgliedschaft auf **genau** diese Geraete.
///
/// Der ganze Satz und nicht ein Haken: die Oberflaeche ist eine Ankreuzliste,
/// der Nutzer sieht den ganzen Satz und bestaetigt ihn. Zwei Wege — einer je
/// Haken — waeren zwei Vorgaenge fuer eine Handlung.
async fn gruppe_mitglieder_setzen(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
    Json(wunsch): Json<MitgliederWunsch>,
) -> Result<StatusCode, Fehler> {
    if sperren(&welt.konfiguration).gruppe_mitglieder_setzen(id, &wunsch.geraet_ids)? {
        // Kein `stand_erneuern`: eine Gruppe aendert weder Zuordnung noch
        // Verknuepfungen noch Fahrpaare. Der Zyklus hat davon nichts zu
        // erfahren — er sieht nur die Befehle, die daraus entstehen.
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Fehler::NichtGefunden(format!(
            "keine Gruppe mit der Nummer {id}"
        )))
    }
}

async fn gruppe_schalten(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
    Json(wunsch): Json<SchaltWunsch>,
) -> Result<(StatusCode, Json<Value>), Fehler> {
    let gruppe = gruppe_laden(&welt, id)?;
    let befehle = gruppe.schaltbefehle(wunsch.an)?;
    gruppenbefehle_senden(&welt, &gruppe, befehle)
}

async fn gruppe_fahren(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
    Json(wunsch): Json<FahrWunsch>,
) -> Result<(StatusCode, Json<Value>), Fehler> {
    let fahrt = fahrt_deuten(&wunsch.fahrt)?;
    let dauer = if wunsch.gehalten {
        ha_kern::befehl::Hoechstdauer::Getastet
    } else {
        ha_kern::befehl::Hoechstdauer::Voll
    };

    let gruppe = gruppe_laden(&welt, id)?;
    let befehle = gruppe.fahrbefehle(fahrt, dauer)?;
    gruppenbefehle_senden(&welt, &gruppe, befehle)
}

/// Legt die Befehle einer Gruppe in die Queue — **einen je Mitglied**.
///
/// # Warum ein Mitglied die uebrigen nicht aufhalten darf
///
/// Eine Klemme im Keller ist aus, und „Alle Rollladen ab" täte gar nichts. Also
/// geht der Befehl an jeden, der ihn annehmen kann, und die Antwort nennt die
/// uebrigen samt Grund. Nur wenn **nichts** hinausging, ist das ein Fehler.
///
/// Uebersprungen wird dabei nie aus einem Sicherheitsgrund: was hier prueft,
/// ist [`befehl_senden`] — derselbe Griff wie beim einzelnen Geraet, mit
/// denselben drei Vorpruefungen. Was die Sicherheitsschicht ablehnt, lehnt sie
/// spaeter im Zyklus ab, fuer jedes Mitglied einzeln.
fn gruppenbefehle_senden(
    welt: &Bedienwelt,
    gruppe: &Gruppe,
    befehle: Vec<(i64, ha_kern::befehl::Befehl)>,
) -> Result<(StatusCode, Json<Value>), Fehler> {
    let namen: BTreeMap<i64, &str> = gruppe
        .mitglieder
        .iter()
        .map(|geraet| (geraet.id, geraet.name.as_str()))
        .collect();
    let posten = befehle
        .into_iter()
        .map(|(id, befehl)| (id, Ok(befehl)))
        .collect();
    befehle_faechern(welt, &namen, posten)
}

/// Der gemeinsame Fächer für Gruppen, Zentralbefehle und Szenen.
///
/// Ein Posten, der schon als `Err` hereinkommt, ist ein Schritt, den die
/// Fachlogik gar nicht erst bauen konnte — eine Szene, deren Gerät die Art
/// gewechselt hat. Er wird gemeldet wie ein Gerät ohne Kanal: der Unterschied
/// interessiert den Bediener nicht, für ihn ist beides „das eine ging nicht".
fn befehle_faechern(
    welt: &Bedienwelt,
    namen: &BTreeMap<i64, &str>,
    posten: Vec<(i64, Result<ha_kern::befehl::Befehl, Geraetefehler>)>,
) -> Result<(StatusCode, Json<Value>), Fehler> {
    let mut gesendet = 0usize;
    let mut uebersprungen = Vec::new();
    let mut letzter: Option<Fehler> = None;

    for (geraet_id, posten) in posten {
        let ergebnis = posten
            .map_err(Fehler::from)
            .and_then(|befehl| befehl_senden(welt, befehl));
        match ergebnis {
            Ok(_) => gesendet += 1,
            Err(fehler) => {
                uebersprungen.push(json!({
                    "geraet_id": geraet_id,
                    "geraet": namen.get(&geraet_id),
                    "grund": fehler.to_string(),
                }));
                letzter = Some(fehler);
            }
        }
    }

    // Ging nichts hinaus, ist das kein Teilerfolg, sondern eine Absage — und
    // sie traegt den Kode des letzten Grundes, nicht einen eigenen. Fuer den
    // Bediener ist es dieselbe Lage wie beim einzelnen Geraet.
    if gesendet == 0 {
        if let Some(fehler) = letzter {
            return Err(fehler);
        }
    }

    Ok((
        StatusCode::ACCEPTED,
        Json(json!({ "gesendet": gesendet, "uebersprungen": uebersprungen })),
    ))
}

// ----- Szenen --------------------------------------------------------------

/// Baut aus der gespeicherten Zeile die Szene, die Befehle erzeugen kann.
///
/// Ein Schritt, dessen Geraet oder Ziel sich nicht deuten laesst, faellt hier
/// **nicht** heraus: er wird zum `Err`, das bis in die Antwort durchgereicht
/// wird. Ein stillschweigend uebergangener Schritt waere genau das, was eine
/// Szene so tueckisch macht — sie tut ja etwas, also faellt niemandem auf, dass
/// sie weniger tut als sie verspricht.
pub(crate) fn szene_laden(welt: &Bedienwelt, id: i64) -> Result<(Szene, Vec<(i64, Geraetefehler)>), Fehler> {
    let konfiguration = sperren(&welt.konfiguration);
    let zeile = konfiguration
        .szene(id)?
        .ok_or_else(|| Fehler::NichtGefunden(format!("keine Szene mit der Nummer {id}")))?;
    let geraete: BTreeMap<i64, ha_konfiguration::GeraetZeile> = konfiguration
        .geraete()?
        .into_iter()
        .map(|geraet| (geraet.id, geraet))
        .collect();
    drop(konfiguration);

    let mut schritte = Vec::new();
    let mut unlesbar = Vec::new();
    for schritt in &zeile.schritte {
        let ziel = match Ziel::aus_teilen(&schritt.art, schritt.wert) {
            Ok(ziel) => ziel,
            Err(fehler) => {
                unlesbar.push((schritt.geraet_id, fehler));
                continue;
            }
        };
        let Some(gespeichert) = geraete.get(&schritt.geraet_id).cloned() else {
            continue;
        };
        match geraet_deuten(gespeichert) {
            Ok(geraet) => schritte.push((geraet, ziel)),
            Err(Fehler::Geraet(fehler)) => unlesbar.push((schritt.geraet_id, fehler)),
            Err(fehler) => return Err(fehler),
        }
    }

    Ok((
        Szene {
            id: zeile.id,
            name: zeile.name,
            schritte,
        },
        unlesbar,
    ))
}

async fn szenen(State(welt): State<Arc<Bedienwelt>>) -> Result<Json<Value>, Fehler> {
    let zeilen = sperren(&welt.konfiguration).szenen()?;

    let szenen: Vec<Value> = zeilen
        .into_iter()
        .map(|zeile| {
            json!({
                "id": zeile.id,
                "name": zeile.name,
                "reihenfolge": zeile.reihenfolge,
                "schritte": zeile.schritte.iter().map(|schritt| json!({
                    "geraet_id": schritt.geraet_id,
                    "art": schritt.art,
                    "wert": schritt.wert,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();

    Ok(Json(json!({ "szenen": szenen })))
}

#[derive(Debug, Deserialize)]
struct SzeneWunsch {
    name: String,
}

async fn szene_anlegen(
    State(welt): State<Arc<Bedienwelt>>,
    Json(wunsch): Json<SzeneWunsch>,
) -> Result<(StatusCode, Json<Value>), Fehler> {
    let id = sperren(&welt.konfiguration).szene_anlegen(&wunsch.name)?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": id, "name": wunsch.name.trim() })),
    ))
}

async fn szene_umbenennen(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
    Json(wunsch): Json<SzeneWunsch>,
) -> Result<StatusCode, Fehler> {
    if sperren(&welt.konfiguration).szene_umbenennen(id, &wunsch.name)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Fehler::NichtGefunden(format!(
            "keine Szene mit der Nummer {id}"
        )))
    }
}

async fn szene_loeschen(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
) -> Result<StatusCode, Fehler> {
    if sperren(&welt.konfiguration).szene_loeschen(id)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Fehler::NichtGefunden(format!(
            "keine Szene mit der Nummer {id}"
        )))
    }
}

async fn szenen_sortieren(
    State(welt): State<Arc<Bedienwelt>>,
    Json(wunsch): Json<Reihenfolge>,
) -> Result<StatusCode, Fehler> {
    sperren(&welt.konfiguration).szenen_sortieren(&wunsch.ids)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
struct SchrittWunsch {
    geraet_id: i64,
    /// `"schalten"` oder `"position"`.
    art: String,
    /// 0 oder 1 bei `schalten`, **Prozent** bei `position`.
    ///
    /// Nach aussen Prozent wie ueberall, nach innen Promille — dieselbe
    /// Umrechnung wie beim Fahrziel.
    wert: f64,
}

#[derive(Debug, Deserialize)]
struct SchritteWunsch {
    schritte: Vec<SchrittWunsch>,
}

/// Setzt die Schritte einer Szene auf **genau** diese.
///
/// Der ganze Satz, wie bei den Mitgliedern einer Gruppe: die Oberflaeche zeigt
/// alle Geraete auf einmal, und der Nutzer bestaetigt, was danach gelten soll.
///
/// Gedeutet wird jedes Ziel **hier**, bevor es in die Datenbank geht. Die
/// CHECK-Liste im Schema faengt nur die Art ab; ob 1500 Promille ein
/// zulaessiger Wert ist, weiss allein `ha-geraete`.
async fn szene_schritte_setzen(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
    Json(wunsch): Json<SchritteWunsch>,
) -> Result<StatusCode, Fehler> {
    let mut schritte = Vec::new();
    for schritt in &wunsch.schritte {
        let roh = match schritt.art.as_str() {
            "position" => {
                if !(0.0..=100.0).contains(&schritt.wert) {
                    return Err(Fehler::Ungueltig(format!(
                        "die Zielposition muss zwischen 0 % (ganz oben) und 100 % \
                         (ganz unten) liegen, nicht {} %",
                        schritt.wert
                    )));
                }
                i64::from(promille(schritt.wert))
            }
            _ => i64::from(schritt.wert != 0.0),
        };
        // Ueber den Typ und nicht ueber ein `if`: eine dritte Zielart muss hier
        // einen Uebersetzungsfehler ausloesen.
        let ziel = Ziel::aus_teilen(&schritt.art, roh)?;

        schritte.push(ha_konfiguration::SzenenschrittZeile {
            geraet_id: schritt.geraet_id,
            art: ziel.art_als_text().to_owned(),
            wert: ziel.wert(),
        });
    }

    if sperren(&welt.konfiguration).szene_schritte_setzen(id, &schritte)? {
        // Kein `stand_erneuern`: eine Szene aendert weder Zuordnung noch
        // Verknuepfungen noch Fahrpaare. Der Zyklus sieht nur die Befehle, die
        // beim Abruf entstehen.
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Fehler::NichtGefunden(format!(
            "keine Szene mit der Nummer {id}"
        )))
    }
}

/// Ruft eine Szene ab: ein Befehl je Schritt, in dieselbe Queue.
///
/// # Warum die unbekannte Position hier vorher geprüft wird und beim einzelnen
/// Gerät nicht
///
/// Ein `Befehl::FahrenNach` auf einen Antrieb ohne bekannte Position wird im
/// Zyklus verworfen — dort, wo niemand hinsieht. Beim einzelnen Gerät ist das
/// vertretbar, weil die **Oberflaeche** vorher sperrt und den Grund hinschreibt
/// (`ziehbarkeit`): der Finger kommt gar nicht erst an den Schieber.
///
/// Eine Szene hat diesen Schutz nicht. Ein Knopf steht fuer N Geraete, und ein
/// Schritt, der wortlos verschwindet, ist genau das, was eine Szene tueckisch
/// macht — sie tut ja etwas. Der Preis ist, dass die Position hier aus dem
/// Schnappschuss kommt und bis zu einen Abholtakt (20 ms) alt ist. Das ist die
/// richtige Seite des Irrtums: im schlimmsten Fall steht „nicht ausgeführt" an
/// einem Schritt, der gerade eben ausführbar geworden wäre — statt dass er
/// stillschweigend ausbleibt.
async fn szene_abrufen(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
) -> Result<(StatusCode, Json<Value>), Fehler> {
    let (szene, unlesbar) = szene_laden(&welt, id)?;

    let namen: BTreeMap<i64, &str> = szene
        .schritte
        .iter()
        .map(|(geraet, _)| (geraet.id, geraet.name.as_str()))
        .collect();

    let stand = welt.verteiler.lesen();
    let mut posten: Vec<(i64, Result<ha_kern::befehl::Befehl, Geraetefehler>)> = Vec::new();
    for (geraet_id, befehl) in szene.befehle() {
        let ohne_position = match &befehl {
            // Kein `is_none_or`: das gibt es erst seit Rust 1.82, und dieses
            // Projekt steht auf 1.75.
            Ok(ha_kern::befehl::Befehl::FahrenNach { datenpunkt, .. }) => stand
                .antrieb_von(datenpunkt)
                .map_or(true, |antrieb| antrieb.position().is_none()),
            _ => false,
        };
        if ohne_position {
            posten.push((
                geraet_id,
                // Kein eigener Fehlertyp: fuer den Bediener ist es dieselbe
                // Lage wie ein Geraet ohne Kanal — dieser eine Schritt geht
                // nicht, und hier steht warum.
                Err(Geraetefehler::PositionUnbekannt),
            ));
            continue;
        }
        posten.push((geraet_id, befehl));
    }
    posten.extend(
        unlesbar
            .into_iter()
            .map(|(geraet_id, fehler)| (geraet_id, Err(fehler))),
    );

    befehle_faechern(&welt, &namen, posten)
}

// ----- Zentralbefehle ------------------------------------------------------

/// „Alle Lichter" und „Alle Rollladen" — der ganze Satz, nicht ein Ausschnitt.
///
/// # Warum das nicht konfiguriert wird
///
/// Ein Zentralbefehl ist **kein** Datensatz: keine Gruppe mit einem Haken
/// „zentral", keine eigene Tabelle. Er ist eine Feststellung — alles im Haus,
/// was schaltbar ist, beziehungsweise alles, was fahrbar ist.
///
/// Der Grund ist der Fehlerfall. Eine gespeicherte Liste veraltet: der Nutzer
/// haengt eine Lampe dazu, sie fehlt im Zentralbefehl, und niemand merkt es,
/// bis das Haus beim Weggehen nicht dunkel wird. Dieselbe Trennung wie bei der
/// Zuordnung — was der Nutzer ueber seine Installation weiss, gehoert in die
/// Oberflaeche; was am Bus haengt, ist keine Konfiguration.
///
/// Eine [`Gruppe`] aus Teil 2 bleibt daneben sinnvoll: sie ist der
/// **Ausschnitt**, den der Nutzer waehlt. Der Zentralbefehl ist die
/// **Gesamtheit**, die er nicht waehlt.
///
/// # Warum es trotzdem eine `Gruppe` ist
///
/// Weil danach alles gleich laeuft: ein Befehl je Geraet, durch dieselbe Queue,
/// ueber dasselbe [`befehl_senden`]. Nur die Mitgliedschaft kommt aus einem
/// Filter statt aus `gruppe_geraet`. Ein eigener Typ waere ein zweiter Weg dort,
/// wo es keinen zweiten geben soll.
///
/// Der Satz ist durch den Filter von Bauart her einheitlich — die
/// Gemischt-Regel kann gar nicht greifen, und ein Sensor faellt heraus, weil er
/// weder schaltbar noch fahrbar ist.
fn zentral_laden(welt: &Bedienwelt, name: &str, fahrbar: bool) -> Result<Gruppe, Fehler> {
    let zeilen = sperren(&welt.konfiguration).geraete()?;

    let mut mitglieder = Vec::new();
    for zeile in zeilen {
        // Eine Art, die dieser Programmstand nicht kennt, faellt still heraus.
        // Anders als bei einer benannten Gruppe ist das hier richtig: der
        // Nutzer hat diesen Satz nicht zusammengestellt, und ein Zentralbefehl,
        // der wegen **eines** unbekannten Geraets gar nichts mehr tut, waere
        // schlimmer als einer, der das Bekannte bedient.
        let Ok(geraet) = geraet_deuten(zeile) else {
            continue;
        };
        let passt = if fahrbar {
            geraet.art.fahrbar()
        } else {
            geraet.art.schaltbar()
        };
        if passt {
            mitglieder.push(geraet);
        }
    }

    Ok(Gruppe {
        // Ein Zentralbefehl hat keine Zeile und damit keine Nummer. Null steht
        // hier fuer „nicht aus der Datenbank" und wird nirgends nachgeschlagen.
        id: 0,
        name: name.to_owned(),
        mitglieder,
    })
}

async fn zentral_lichter(
    State(welt): State<Arc<Bedienwelt>>,
    Json(wunsch): Json<SchaltWunsch>,
) -> Result<(StatusCode, Json<Value>), Fehler> {
    let alle = zentral_laden(&welt, "Alle Lichter", false)?;
    let befehle = alle.schaltbefehle(wunsch.an)?;
    gruppenbefehle_senden(&welt, &alle, befehle)
}

/// Faehrt alle Antriebe im Haus.
///
/// `gehalten` gibt es hier nicht: die Ziehgeste hat kein Halten, und ein
/// getasteter Befehl ohne jemanden, der ihn nachschickt, waere eine Fahrt, die
/// nach 300 ms wie ein Wackelkontakt aussieht. Angenommen wird deshalb nur der
/// durchfahrende Befehl — `FahrWunsch::gehalten` bleibt bei seiner Vorgabe.
async fn zentral_rollladen(
    State(welt): State<Arc<Bedienwelt>>,
    Json(wunsch): Json<FahrWunsch>,
) -> Result<(StatusCode, Json<Value>), Fehler> {
    let fahrt = fahrt_deuten(&wunsch.fahrt)?;
    let alle = zentral_laden(&welt, "Alle Rollladen", true)?;
    let befehle = alle.fahrbefehle(fahrt, ha_kern::befehl::Hoechstdauer::Voll)?;
    gruppenbefehle_senden(&welt, &alle, befehle)
}

// ----- Verknuepfungen ------------------------------------------------------

/// Beide Sorten in **einer** Antwort: die Oberflaeche zeigt sie in einem
/// Abschnitt, und wer wissen will, was ein Taster tut, soll nicht zwei Anfragen
/// zusammensetzen muessen.
async fn verknuepfungen(State(welt): State<Arc<Bedienwelt>>) -> Result<Json<Value>, Fehler> {
    let konfiguration = sperren(&welt.konfiguration);
    let zeilen = konfiguration.verknuepfungen()?;
    let taster = konfiguration.antriebsverknuepfungen()?;
    Ok(Json(json!({
        "verknuepfungen": zeilen.iter().map(|zeile| json!({
            "id": zeile.id,
            "eingang": zeile.eingang,
            "ausgang": zeile.ausgang,
            "art": zeile.art,
            "eingang_bezeichnung": zeile.eingang_bezeichnung,
            "ausgang_bezeichnung": zeile.ausgang_bezeichnung,
        })).collect::<Vec<_>>(),
        "antriebsverknuepfungen": taster.iter().map(|zeile| json!({
            "id": zeile.id,
            "eingang": zeile.eingang,
            "eingang_bezeichnung": zeile.eingang_bezeichnung,
            "geraet_id": zeile.geraet_id,
            "geraet": zeile.geraet,
            "richtung": zeile.richtung,
            // `false` heisst: das Geraet ist kein Antrieb (mehr). Der Taster
            // taete nichts; der Stimmigkeitstrichter sagt es ausfuehrlich.
            "fahrbar": zeile.antrieb.is_some(),
        })).collect::<Vec<_>>(),
    })))
}

#[derive(Debug, Deserialize)]
struct AntriebsverknuepfungWunsch {
    eingang: String,
    geraet_id: i64,
    richtung: String,
}

/// Legt einen Wandtaster auf einem Antrieb an: dieser Eingang fährt dieses
/// Gerät auf oder ab.
async fn antriebsverknuepfung_anlegen(
    State(welt): State<Arc<Bedienwelt>>,
    Json(wunsch): Json<AntriebsverknuepfungWunsch>,
) -> Result<(StatusCode, Json<Value>), Fehler> {
    let id = sperren(&welt.konfiguration).antriebsverknuepfung_anlegen(
        &wunsch.eingang,
        wunsch.geraet_id,
        &wunsch.richtung,
    )?;
    welt.stand_erneuern()?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

#[derive(Debug, Deserialize)]
struct RichtungWunsch {
    richtung: String,
}

/// Aendert die Fahrtrichtung. Wer Eingang oder Gerät wechseln will, meint einen
/// anderen Taster — dieselbe Regel wie bei der Eingangsart.
async fn antriebsverknuepfung_aendern(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
    Json(wunsch): Json<RichtungWunsch>,
) -> Result<StatusCode, Fehler> {
    if !sperren(&welt.konfiguration).antriebsverknuepfung_richtung_setzen(id, &wunsch.richtung)? {
        return Err(Fehler::NichtGefunden(format!(
            "keine Antriebsverknüpfung mit der Nummer {id}"
        )));
    }
    welt.stand_erneuern()?;
    Ok(StatusCode::NO_CONTENT)
}

async fn antriebsverknuepfung_loeschen(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
) -> Result<StatusCode, Fehler> {
    if !sperren(&welt.konfiguration).antriebsverknuepfung_loeschen(id)? {
        return Err(Fehler::NichtGefunden(format!(
            "keine Antriebsverknüpfung mit der Nummer {id}"
        )));
    }
    welt.stand_erneuern()?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
struct VerknuepfungWunsch {
    eingang: String,
    ausgang: String,
    art: String,
}

/// Legt eine Verknuepfung an: dieser Eingang schaltet diesen Ausgang.
///
/// Danach geht der neue Stand sofort an den Zyklus — ab dem naechsten Takt
/// schaltet der Wandschalter. Kein Neustart, kein erneutes Scannen.
async fn verknuepfung_anlegen(
    State(welt): State<Arc<Bedienwelt>>,
    Json(wunsch): Json<VerknuepfungWunsch>,
) -> Result<(StatusCode, Json<Value>), Fehler> {
    let id = sperren(&welt.konfiguration).verknuepfung_anlegen(
        &wunsch.eingang,
        &wunsch.ausgang,
        &wunsch.art,
    )?;
    welt.stand_erneuern()?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

#[derive(Debug, Deserialize)]
struct ArtWunsch {
    art: String,
}

/// Aendert die Eingangsart. Die Strecke selbst bleibt — wer sie aendern will,
/// meint eine andere Verknuepfung.
async fn verknuepfung_aendern(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
    Json(wunsch): Json<ArtWunsch>,
) -> Result<StatusCode, Fehler> {
    if !sperren(&welt.konfiguration).verknuepfung_art_setzen(id, &wunsch.art)? {
        return Err(Fehler::NichtGefunden(format!(
            "keine Verknüpfung mit der Nummer {id}"
        )));
    }
    welt.stand_erneuern()?;
    Ok(StatusCode::NO_CONTENT)
}

async fn verknuepfung_loeschen(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
) -> Result<StatusCode, Fehler> {
    if !sperren(&welt.konfiguration).verknuepfung_loeschen(id)? {
        return Err(Fehler::NichtGefunden(format!(
            "keine Verknüpfung mit der Nummer {id}"
        )));
    }
    welt.stand_erneuern()?;
    Ok(StatusCode::NO_CONTENT)
}

// ----- Datenpunkte ---------------------------------------------------------

async fn datenpunkte(State(welt): State<Arc<Bedienwelt>>) -> Result<Json<Value>, Fehler> {
    let stand = welt.verteiler.lesen();
    let zuordnung = welt.zuordnung();
    let fahrpaare = welt.fahrpaare();
    let (benennungen, analoge) = {
        let konfiguration = sperren(&welt.konfiguration);
        let benennungen: BTreeMap<String, (String, Option<String>)> = konfiguration
            .klemmen(welt.bus.id)?
            .into_iter()
            .flat_map(|klemme| klemme.kanaele)
            .filter_map(|kanal| {
                kanal
                    .datenpunkt
                    .map(|name| (name, (kanal.adresse, kanal.bezeichnung)))
            })
            .collect();
        // Welche Datenpunkte an einem Analogkanal haengen, samt Einheit. Die
        // Geraetewahl braucht es: eine Rolle verlangt eine Wertart, und ein
        // Formular, das den falschen Kanal anbietet, laesst den Nutzer in ein
        // 409 laufen, das er selbst haette sehen koennen.
        let analoge: BTreeMap<String, Option<String>> = konfiguration
            .analogkanaele()?
            .into_iter()
            .map(|zeile| (zeile.datenpunkt, zeile.einheit))
            .collect();
        (benennungen, analoge)
    };

    let mut datenpunkte: Vec<Value> = zuordnung
        .alle()
        .map(|(id, eintrag)| {
            json!({
                "id": id.text(),
                "adresse": eintrag.adresse.text(),
                "quelle": eintrag.quelle.text(),
                "richtung": richtung_als_text(eintrag.richtung),
                "benannt": benennungen.contains_key(id.text()),
                "bezeichnung": benennungen.get(id.text()).and_then(|(_, text)| text.clone()),
                "verfuegbar": true,
                // Gehoert zu einem Antrieb: nicht schaltbar und nicht
                // verknuepfbar. Die Verknuepfungswahl blendet ihn damit aus,
                // statt eine Strecke anzubieten, die beim Anlegen abgewiesen
                // wird.
                "antrieb": fahrpaare.gebunden(id),
                // `"digital"` oder `"analog"`, dazu die Einheit eines
                // Analogkanals. Die Konfigurationsansicht stellt danach die
                // richtigen Kanaele zur Wahl.
                "art": if analoge.contains_key(id.text()) { "analog" } else { "digital" },
                "einheit": analoge.get(id.text()).cloned().flatten(),
                "wert": wert_als_json(stand.lesen(id)),
            })
        })
        .collect();

    // Benannte Datenpunkte, deren Kanal nicht am Bus ist. Sie stehen weiter in
    // der Konfiguration und gehoeren in die Anzeige — als "nicht verfuegbar",
    // nicht als "aus".
    for (name, (adresse, bezeichnung)) in &benennungen {
        if zuordnung
            .eintrag(&DatenpunktId::neu(name.as_str()))
            .is_none()
        {
            datenpunkte.push(json!({
                "id": name,
                "adresse": adresse,
                "quelle": welt.bus.quellen_id,
                "richtung": Value::Null,
                "benannt": true,
                "bezeichnung": bezeichnung,
                "verfuegbar": false,
                // Auch hier: dass die Klemme fehlt, macht aus einem
                // Fahrausgang keinen Schaltausgang.
                "antrieb": fahrpaare.gebunden(&DatenpunktId::neu(name.as_str())),
                "wert": Value::Null,
            }));
        }
    }

    Ok(Json(json!({
        "stand": stand.stand(),
        "datenpunkte": datenpunkte,
    })))
}

pub(crate) fn wert_als_json(wert: Option<Wert>) -> Value {
    match wert {
        // `null` heisst "noch nie gemeldet" und ist etwas anderes als `false`.
        None => Value::Null,
        Some(Wert::Digital(gesetzt)) => Value::Bool(gesetzt),
        // Tausendstel der Kanaleinheit, als ganze Zahl: 21,5 °C sind 21500.
        //
        // Nicht als Dezimalzahl, weil die Zahl damit exakt bleibt — dieselbe
        // Ueberlegung wie bei `Tausendstel` selbst. Wer sie anzeigen will,
        // teilt durch 1000 und haengt die Einheit des Kanals an; die steht in
        // der Konfiguration und nicht am Wert.
        Some(Wert::Analog(tausendstel)) => Value::from(tausendstel.tausendstel()),
    }
}

// ----- Zeitplaene ----------------------------------------------------------

/// Alle Zeitplaene samt ihrer naechsten Ausloesung.
///
/// **Frei erreichbar**, wie jede andere Auskunft der Bedienseite: dort steht
/// je Zeitplan ein Schieber „heute aussetzen", und der braucht die Liste.
async fn zeitplaene(State(welt): State<Arc<Bedienwelt>>) -> Json<Value> {
    Json(crate::zeitplan::sicht(&welt, jetzt()))
}

/// Was beim Anlegen und Aendern hereinkommt.
///
/// Flach und nicht verschachtelt: es ist dasselbe Formular, das der Nutzer
/// ausfuellt, und dieselben Spalten, die in der Datenbank stehen. Eine dritte
/// Gestalt dazwischen waere eine dritte Stelle, an der jemand ein Feld
/// vergessen kann.
#[derive(Debug, Deserialize)]
struct ZeitplanWunsch {
    name: String,
    #[serde(default = "wahr")]
    aktiv: bool,
    /// `"uhr"` oder `"astro"`.
    zeitart: String,
    stunde: Option<u8>,
    minute: Option<u8>,
    /// `"aufgang"` oder `"untergang"`.
    ereignis: Option<String>,
    versatz_minuten: Option<i16>,
    /// Bitmaske der Wochentage, Montag ist Bit 0.
    tage: u8,
    /// `"geraet"`, `"gruppe"` oder `"szene"`.
    zielart: String,
    ziel_id: i64,
    /// `"schalten"`, `"position"` oder `"fahren"`; bei einer Szene weglassen.
    handlung_art: Option<String>,
    handlung_wert: Option<i64>,
}

fn wahr() -> bool {
    true
}

impl ZeitplanWunsch {
    /// Prueft den Wunsch und macht daraus, was die Datenbank annimmt.
    ///
    /// # Warum die Pruefung ueber den Umweg der Fachlogik laeuft
    ///
    /// Weil dieselbe Uebersetzung auch beim **Lesen** stattfindet
    /// ([`crate::zeitplan::zeitplan_deuten`]). Wer hier eine zweite Pruefung
    /// hinschriebe, haette zwei Vorstellungen davon, was ein gueltiger Zeitplan
    /// ist, und die liefen auseinander. Der Umweg kostet eine Zeile und spart
    /// die zweite Wahrheit.
    fn pruefen(&self) -> Result<ha_konfiguration::ZeitplanEingabe, Fehler> {
        let (geraet_id, gruppe_id, szene_id) = match self.zielart.as_str() {
            "geraet" => (Some(self.ziel_id), None, None),
            "gruppe" => (None, Some(self.ziel_id), None),
            "szene" => (None, None, Some(self.ziel_id)),
            sonst => {
                return Err(Fehler::Ungueltig(format!(
                    "„{sonst}“ ist keine Zielart; möglich sind „geraet“, „gruppe“ und „szene“"
                )))
            }
        };

        let probe = ha_konfiguration::ZeitplanZeile {
            id: 0,
            name: self.name.clone(),
            aktiv: self.aktiv,
            zeitart: self.zeitart.clone(),
            stunde: self.stunde,
            minute: self.minute,
            ereignis: self.ereignis.clone(),
            versatz_minuten: self.versatz_minuten,
            tage: self.tage,
            geraet_id,
            gruppe_id,
            szene_id,
            handlung_art: self.handlung_art.clone(),
            handlung_wert: self.handlung_wert,
            zuletzt_ausgeloest: None,
            ausgesetzt_bis: None,
        };
        crate::zeitplan::zeitplan_deuten(&probe)?;

        Ok(ha_konfiguration::ZeitplanEingabe {
            name: self.name.clone(),
            aktiv: self.aktiv,
            zeitart: self.zeitart.clone(),
            stunde: self.stunde,
            minute: self.minute,
            ereignis: self.ereignis.clone(),
            versatz_minuten: self.versatz_minuten,
            tage: self.tage,
            geraet_id,
            gruppe_id,
            szene_id,
            handlung_art: self.handlung_art.clone(),
            handlung_wert: self.handlung_wert,
        })
    }
}

async fn zeitplan_anlegen(
    State(welt): State<Arc<Bedienwelt>>,
    Json(wunsch): Json<ZeitplanWunsch>,
) -> Result<(StatusCode, Json<Value>), Fehler> {
    let eingabe = wunsch.pruefen()?;
    let id = sperren(&welt.konfiguration).zeitplan_anlegen(&eingabe)?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

async fn zeitplan_aendern(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
    Json(wunsch): Json<ZeitplanWunsch>,
) -> Result<StatusCode, Fehler> {
    let eingabe = wunsch.pruefen()?;
    if sperren(&welt.konfiguration).zeitplan_aendern(id, &eingabe)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Fehler::NichtGefunden(format!(
            "kein Zeitplan mit der Nummer {id}"
        )))
    }
}

async fn zeitplan_loeschen(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
) -> Result<StatusCode, Fehler> {
    if sperren(&welt.konfiguration).zeitplan_loeschen(id)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Fehler::NichtGefunden(format!(
            "kein Zeitplan mit der Nummer {id}"
        )))
    }
}

#[derive(Debug, Deserialize)]
struct AussetzWunsch {
    aussetzen: bool,
}

/// Setzt einen Zeitplan fuer die naechste Ausloesung aus — oder nimmt das
/// zurueck.
///
/// # Warum das frei erreichbar ist
///
/// Weil es **Bedienung** ist und keine Konfiguration: wie ein Licht
/// anzuschalten, nur folgenloser. Es ist umkehrbar, es endet von selbst, und es
/// steht auf der Bedienseite. Die PIN schuetzt vor dem Verstellen einer Anlage,
/// nicht davor, heute abend keine Rollladen zu wollen.
///
/// # Warum die uebernaechste Ausloesung gespeichert wird
///
/// Damit „heute" dort endet, wo es fachlich endet — zwischen zwei Ausloesungen
/// und nicht um Mitternacht. Die Rechnung dazu steht in `ha-geraete`.
async fn zeitplan_aussetzen(
    State(welt): State<Arc<Bedienwelt>>,
    Path(id): Path<i64>,
    Json(wunsch): Json<AussetzWunsch>,
) -> Result<Json<Value>, Fehler> {
    let augenblick = jetzt();
    let bis = if wunsch.aussetzen {
        let konfiguration = sperren(&welt.konfiguration);
        let zeile = konfiguration
            .zeitplan(id)?
            .ok_or_else(|| Fehler::NichtGefunden(format!("kein Zeitplan mit der Nummer {id}")))?;
        let zeitplan = crate::zeitplan::zeitplan_deuten(&zeile)?;
        let (uhr, ort) = crate::zeitplan::planungsgrundlage(&konfiguration);
        let (_entfaellt, danach) = zeitplan
            .aussetzung(&uhr, ort, augenblick)
            .ok_or_else(|| {
                Fehler::Entgegenstehend(String::from(
                    "dieser Zeitplan hat keine nächste Auslösung, die sich aussetzen ließe",
                ))
            })?;
        drop(konfiguration);
        Some(danach)
    } else {
        None
    };

    if !sperren(&welt.konfiguration).zeitplan_aussetzen(id, bis)? {
        return Err(Fehler::NichtGefunden(format!(
            "kein Zeitplan mit der Nummer {id}"
        )));
    }

    // Die ganze Liste zurueck, nicht nur die eine Zeile: sie entsteht ohnehin
    // aus einer Abfrage, und der Browser hat damit denselben Stand, den ihm der
    // WebSocket eine Sekunde spaeter noch einmal schickt.
    Ok(Json(crate::zeitplan::sicht(&welt, augenblick)))
}

// ----- Standort und Ortszeit -----------------------------------------------

/// Der Standort samt Probe: was die Anlage daraus fuer heute ausrechnet.
///
/// # Warum die Uhrzeiten hier stehen und nicht im Browser gerechnet werden
///
/// Weil sie die **Probe auf die Eingabe** sind. Zwei vertauschte Zahlen oder
/// ein falsches Vorzeichen ergeben keinen Fehler, sondern eine Uhrzeit — und
/// die sieht echt aus. Wer daneben liest, dass die Sonne um 6:12 aufgeht,
/// erkennt einen Zahlendreher sofort; wer nur „51,34 / 12,37" sieht, erkennt
/// gar nichts.
///
/// Aus demselben Grund steht die **Ortszeit der Anlage** dabei. Sie kommt vom
/// Server und nicht aus der Uhr des Browsers: gemeint ist die Zeitzone, in der
/// die Zeitplaene laufen, und wenn die falsch steht, ist jede Uhrzeit in jedem
/// Zeitplan falsch.
async fn standort(State(welt): State<Arc<Bedienwelt>>) -> Result<Json<Value>, Fehler> {
    let konfiguration = sperren(&welt.konfiguration);
    let uhr = crate::zeit::Ortsuhr::neu(&konfiguration);
    let jetzt = jetzt();
    let ortszeit = uhr.jetzt(jetzt);

    let ort = crate::zeit::standort(&konfiguration);
    let sonnenzeiten = match (ort, ortszeit) {
        (Some(ort), Some(zeitpunkt)) => {
            let (aufgang, untergang) = crate::zeit::sonnenzeiten(&uhr, ort, zeitpunkt.tag);
            json!({
                "aufgang": uhrzeit_am_ort(&uhr, aufgang),
                "untergang": uhrzeit_am_ort(&uhr, untergang),
            })
        }
        // Ohne Standort gibt es keine Sonnenzeiten. Kein leeres Feld, das wie
        // „Mitternacht" aussieht.
        _ => Value::Null,
    };

    let gespeichert = konfiguration.standort()?;
    Ok(Json(json!({
        "breite": gespeichert.map(|(breite, _)| breite),
        "laenge": gespeichert.map(|(_, laenge)| laenge),
        "ortszeit": ortszeit.map(|zeitpunkt| {
            json!({
                "tag": zeitpunkt.tag.to_string(),
                "uhr": format!("{:02}:{:02}", zeitpunkt.stunde, zeitpunkt.minute),
            })
        }),
        // In Minuten und nicht in Stunden: es gibt Zeitzonen mit halben und
        // mit dreiviertel Stunden.
        "versatz_minuten": uhr.versatz(jetzt).map(|sekunden| sekunden / 60),
        "sonne": sonnenzeiten,
    })))
}

/// Ein Zeitpunkt als Uhrzeit vor Ort, `null` wenn es ihn nicht gibt.
fn uhrzeit_am_ort(uhr: &crate::zeit::Ortsuhr<'_>, zeitpunkt: Option<i64>) -> Value {
    zeitpunkt
        .and_then(|zeitpunkt| uhr.jetzt(zeitpunkt))
        .map(|zeitpunkt| {
            Value::String(format!("{:02}:{:02}", zeitpunkt.stunde, zeitpunkt.minute))
        })
        .unwrap_or(Value::Null)
}

#[derive(Debug, Deserialize)]
struct StandortWunsch {
    breite: f64,
    laenge: f64,
}

/// Traegt den Standort ein. Die Oberflaeche deutet die Schreibweise, hier
/// kommen zwei Zahlen an.
///
/// # Warum das Deuten im Browser steht
///
/// Weil es Eingabehilfe ist und keine Fachregel: „51.3397, 12.3731" aus einer
/// Kartenanwendung, „51,3397 12,3731" mit Komma, Grad und Minuten mit
/// Himmelsrichtung. Was davon jemand einfuegt, aendert nichts an dem, was die
/// Anlage speichert — und die Schnittstelle bleibt zwei Zahlen und nicht ein
/// Textfeld, dessen Deutung zwei Stellen kennen muessten.
async fn standort_setzen(
    State(welt): State<Arc<Bedienwelt>>,
    Json(wunsch): Json<StandortWunsch>,
) -> Result<StatusCode, Fehler> {
    // Geprueft wird mit derselben Regel, die auch die Rechnung benutzt.
    if ha_geraete::astro::Ort::neu(wunsch.breite, wunsch.laenge).is_none() {
        return Err(Fehler::Ungueltig(String::from(
            "Breite und Länge müssen ein Punkt auf der Erde sein: Breite −90 bis 90, \
             Länge −180 bis 180",
        )));
    }
    sperren(&welt.konfiguration).standort_setzen(wunsch.breite, wunsch.laenge, jetzt())?;
    Ok(StatusCode::NO_CONTENT)
}

// ----- Konfiguration sichern und einspielen --------------------------------

async fn konfiguration_holen(
    State(welt): State<Arc<Bedienwelt>>,
) -> Result<Json<Sicherung>, Fehler> {
    Ok(Json(sperren(&welt.konfiguration).exportieren()?))
}

/// Was am gespeicherten Stand gerade nicht stimmt.
///
/// Im Regelfall eine leere Liste. Nicht leer heisst: eine **Altlast** wird
/// geduldet — abgewiesen wird nur, was neu hinzukommt, sonst kaeme der Nutzer
/// aus einer einmal unstimmigen Konfiguration nicht mehr heraus.
///
/// Herausgereicht wird sie, damit die Oberflaeche sie zeigen kann. Ein
/// geduldeter Verstoss, den niemand sieht, liegt jahrelang herum und faellt
/// erst auf, wenn ein Backup daran scheitert — und dann im ungeeignetsten
/// Moment, naemlich beim Wiederherstellen.
async fn stimmigkeit(State(welt): State<Arc<Bedienwelt>>) -> Result<Json<Value>, Fehler> {
    let verstoesse = sperren(&welt.konfiguration).verstoesse()?;
    Ok(Json(json!({
        "stimmig": verstoesse.is_empty(),
        "verstoesse": verstoesse
            .iter()
            .map(|verstoss| json!({
                "kennung": verstoss.kennung,
                "meldung": verstoss.meldung,
            }))
            .collect::<Vec<_>>(),
    })))
}

async fn konfiguration_einspielen(
    State(welt): State<Arc<Bedienwelt>>,
    Json(sicherung): Json<Sicherung>,
) -> Result<Json<Value>, Fehler> {
    // Erst pruefen, was diese Schicht pruefen kann: Geraetearten und Rollen
    // deutet `ha-konfiguration` nicht. Eine Sicherung mit einer unbekannten Art
    // wuerde sonst still in der Datenbank landen und erst beim Lesen auffallen.
    for geraet in &sicherung.geraete {
        let art = Geraeteart::aus_text(&geraet.art)?;
        let mut rollen = BTreeMap::new();
        for rolle in geraet.rollen.keys() {
            rollen.insert(Rolle::aus_text(rolle)?, DatenpunktId::neu(""));
        }
        Geraet {
            id: 0,
            name: geraet.name.clone(),
            art,
            raum: None,
            reihenfolge: 0,
            datenpunkte: rollen,
            anwert: None,
        }
        .rollen_pruefen()?;
    }

    // Ob die Sicherung einen Fahrausgang wie einen Schaltausgang benutzt, wird
    // hier **nicht** mehr geprueft: `importieren` laeuft durch denselben
    // Trichter wie jeder andere Schreibweg und nimmt den Stand ab, der danach
    // dasteht. Der Import war einmal der vierte Sonderweg — jetzt ist er keiner
    // mehr.
    sperren(&welt.konfiguration).importieren(&sicherung)?;
    welt.stand_erneuern()?;

    Ok(Json(json!({
        "raeume": sicherung.raeume.len(),
        "geraete": sicherung.geraete.len(),
        "hinweis": "Alle Ausgänge starten aus.",
    })))
}

// ----- Fehler --------------------------------------------------------------

#[derive(Debug)]
pub enum Fehler {
    Konfiguration(KonfigFehler),
    Geraet(Geraetefehler),
    NichtGefunden(String),
    /// Am **Antrag** stimmt etwas nicht: ein Wort, das es nicht gibt.
    ///
    /// Die Gegenprobe zu [`Fehler::Entgegenstehend`]: dort ist die Anfrage in
    /// Ordnung und die Anlage steht ihr entgegen, hier ist schon die Anfrage
    /// nicht zu deuten. Deshalb 400 und nicht 409.
    Ungueltig(String),
    /// Der Antrag ist wohlgeformt — die **Konfiguration** steht ihm entgegen.
    ///
    /// Auf einen Eingang laesst sich nicht schreiben, und ein Fahrausgang wird
    /// gefahren, nicht geschaltet. Beides sagt nichts ueber die Anfrage aus,
    /// sondern etwas ueber die Anlage, an die sie geht.
    ///
    /// Eigene Variante und nicht `Ungueltig`, damit der Kode am Typ haengt und
    /// nicht an der Aufmerksamkeit des naechsten Aufrufers: „geht wegen deiner
    /// Konfiguration nicht" ist fuer die Oberflaeche **eine** Sorte Antwort und
    /// darf nicht mal 400 und mal 409 sein. Dieselbe Sorte wie
    /// `KonfigFehler::StandUnstimmig`, nur fuer einen Vorgang statt fuer den
    /// Bestand.
    Entgegenstehend(String),
    /// Der Datenpunkt gibt es, aber sein Kanal ist nicht am Bus.
    NichtVerfuegbar(String),
    /// Vor diesem Weg steht eine PIN, und der Anfrage fehlt die Anmeldung.
    ///
    /// Auch die Antwort auf eine falsche PIN: **401 in beiden Faellen**, mit
    /// demselben Wortlaut. Wer probiert, soll nicht daran ablesen koennen, ob
    /// er eine gueltige Sitzung erwischt hat.
    Anmeldung,
    /// Zu viele Fehlversuche; die Zahl ist die Wartezeit in Sekunden.
    Gebremst(u64),
    /// Etwas, das der Nutzer nicht richtigstellen kann. Die Zufallsquelle des
    /// Betriebssystems etwa, die nichts hergibt.
    Unerwartet(String),
    Zeitgrenze(String),
    Zyklus(String),
}

impl From<KonfigFehler> for Fehler {
    fn from(fehler: KonfigFehler) -> Self {
        Self::Konfiguration(fehler)
    }
}

impl From<Geraetefehler> for Fehler {
    fn from(fehler: Geraetefehler) -> Self {
        Self::Geraet(fehler)
    }
}

impl Fehler {
    /// Kode und Klartext. Beides an einer Stelle, damit die Antwort an den
    /// Browser und die Zeile im Journal denselben Wortlaut haben.
    fn deuten(&self) -> (StatusCode, String) {
        match self {
            Self::Konfiguration(fehler) => (konfig_kode(fehler), fehler.to_string()),
            Self::Geraet(fehler) => (geraete_kode(fehler), fehler.to_string()),
            Self::NichtGefunden(text) => (StatusCode::NOT_FOUND, text.clone()),
            Self::Ungueltig(text) => (StatusCode::BAD_REQUEST, text.clone()),
            Self::Entgegenstehend(text) => (StatusCode::CONFLICT, text.clone()),
            Self::NichtVerfuegbar(text) => (StatusCode::CONFLICT, text.clone()),
            Self::Anmeldung => (
                StatusCode::UNAUTHORIZED,
                String::from("Anmeldung nötig — die Konfiguration ist mit einer PIN geschützt"),
            ),
            Self::Gebremst(sekunden) => (
                StatusCode::TOO_MANY_REQUESTS,
                format!("zu viele Fehlversuche — noch {sekunden} Sekunden warten"),
            ),
            Self::Unerwartet(text) => (StatusCode::INTERNAL_SERVER_ERROR, text.clone()),
            Self::Zeitgrenze(text) => (StatusCode::GATEWAY_TIMEOUT, text.clone()),
            Self::Zyklus(text) => (StatusCode::SERVICE_UNAVAILABLE, text.clone()),
        }
    }
}

impl fmt::Display for Fehler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.deuten().1)
    }
}

impl IntoResponse for Fehler {
    fn into_response(self) -> Response {
        let (kode, text) = self.deuten();
        (kode, Json(json!({ "fehler": text }))).into_response()
    }
}

/// Der Kode zu einem Fachfehler.
///
/// Dieselbe Trennung wie bei [`konfig_kode`]: **400** ist ein Fehler am Antrag
/// — ein Wort, das es nicht gibt, eine Rolle, die nicht zur Art passt. **409**
/// heisst, der Antrag ist wohlgeformt und die **Anlage** steht ihm entgegen.
///
/// # Warum „nicht schaltbar" 409 ist und nicht 400
///
/// Weil es dieselbe Lage ist wie `Fehler::Entgegenstehend` in
/// [`befehl_senden`]: „dieser Ausgang gehört zu einem Antrieb, ein Fahrausgang
/// wird gefahren, nicht geschaltet". Beide Wege beschreiben denselben Vorgang —
/// jemand will einen Antrieb schalten —, und `docs/architektur.md` verlangt,
/// dass die Oberflaeche das als **eine** Sorte Antwort sieht: „geht wegen
/// deiner Konfiguration nicht" darf nicht mal 400 und mal 409 sein. Am Antrag
/// selbst stimmt nichts weniger als beim Fahrbefehl; was ihm entgegensteht, ist
/// die Geraeteart, und die hat der Nutzer eingerichtet.
///
/// Dass der Kode am Typ haengt und nicht an der Aufmerksamkeit des naechsten
/// Aufrufers, ist Absicht — deshalb steht die Entscheidung hier und nicht in
/// den Handlern.
///
/// # Die drei Rollenfehler bleiben bei 400
///
/// Sie entstehen im Wesentlichen in [`geraet_pruefen`], also beim **Anlegen**
/// eines Geraets, und dort ist wirklich der Antrag falsch: er nennt eine Rolle,
/// die nicht zur Art gehoert, oder laesst eine aus. Dass dieselben Varianten
/// auch aus einem Befehl auf ein halb konfiguriertes Geraet fallen koennen, ist
/// bekannt und der seltenere Fall; ihn zu trennen hiesse, die Varianten je
/// Herkunft zu spalten, und der Stimmigkeitsbericht nennt diesen Zustand
/// ohnehin beim Namen.
///
/// Der `match` steht ausgeschrieben da, damit eine neue Variante hier eine
/// Entscheidung erzwingt — `Geraetefehler` ist nicht `non_exhaustive`.
fn geraete_kode(fehler: &Geraetefehler) -> StatusCode {
    match fehler {
        Geraetefehler::UnbekannteArt(_)
        | Geraetefehler::UnbekannteRolle(_)
        | Geraetefehler::RolleFehlt(_)
        | Geraetefehler::RolleUnpassend { .. }
        | Geraetefehler::RichtungFalsch { .. }
        // Am Antrag: eine Zielart, die es nicht gibt, ein Prozentwert
        // ausserhalb der Bahn.
        | Geraetefehler::UnbekanntesZiel(_)
        | Geraetefehler::ZielwertUngueltig { .. } => StatusCode::BAD_REQUEST,
        Geraetefehler::NichtSchaltbar(_)
        | Geraetefehler::NichtFahrbar(_)
        | Geraetefehler::NichtStellbar(_)
        | Geraetefehler::GruppeLeer
        | Geraetefehler::GruppeGemischt(_)
        // Am Antrag stimmt alles; entgegen steht der Zustand der Anlage —
        // dieser Antrieb war seit dem Start in keiner Endlage.
        | Geraetefehler::PositionUnbekannt => StatusCode::CONFLICT,
    }
}

fn konfig_kode(fehler: &KonfigFehler) -> StatusCode {
    match fehler {
        KonfigFehler::BusUnbekannt(_)
        | KonfigFehler::KanalUnbekannt(_)
        | KonfigFehler::GeraetUnbekannt(_)
        | KonfigFehler::DatenpunktUnbekannt(_) => StatusCode::NOT_FOUND,
        KonfigFehler::NameVergeben(_)
        | KonfigFehler::NameAnKanalVergeben { .. }
        | KonfigFehler::NameIstFremdeKanaladresse { .. }
        | KonfigFehler::VerknuepfungVorhanden { .. }
        | KonfigFehler::AntriebsverknuepfungVorhanden { .. }
        // Kein Fehler im Antrag, sondern ein Zustand, der ihm entgegensteht:
        // erst die Verknuepfungen loesen, dann den Namen.
        | KonfigFehler::DatenpunktInVerknuepfung { .. } => StatusCode::CONFLICT,
        KonfigFehler::NameLeer
        | KonfigFehler::AbschaltgrenzeUngueltig(_)
        | KonfigFehler::FahrdauerUngueltig(_)
        | KonfigFehler::HerkunftUnbekannt(_)
        | KonfigFehler::SortierungUnvollstaendig { .. }
        | KonfigFehler::GeraetDoppeltInGruppe(_)
        | KonfigFehler::GeraetDoppeltInSzene(_)
        | KonfigFehler::SicherungVersion { .. }
        | KonfigFehler::SicherungUnschluessig(_)
        | KonfigFehler::EingangsartUnbekannt(_)
        | KonfigFehler::DatenpunktUnbenannt(_)
        | KonfigFehler::RichtungFalsch { .. }
        | KonfigFehler::FahrtrichtungUnbekannt(_)
        | KonfigFehler::VerknuepfungAufSichSelbst(_)
        | KonfigFehler::GrenzenNurAnAnalogkanal(_)
        | KonfigFehler::GrenzenVerdreht { .. }
        | KonfigFehler::RohbereichOhneBreite(_)
        // Am Antrag: eine Helligkeit, die keine ist. Kommt aus dem Beobachter
        // und nicht aus dem Browser, aber der Kode haengt am Typ und nicht an
        // der Aufmerksamkeit des naechsten Aufrufers.
        | KonfigFehler::DimmwertUngueltig(_)
        // Am Antrag: die Ziffernfolge taugt nicht als PIN.
        | KonfigFehler::PinUnzulaessig => StatusCode::BAD_REQUEST,
        // Kein Fehler im Antrag selbst, sondern im Stand, den er hergestellt
        // haette — dieselbe Sorte wie `DatenpunktInVerknuepfung` und deshalb
        // derselbe Kode.
        KonfigFehler::StandUnstimmig(_) => StatusCode::CONFLICT,
        // Nicht der Nutzer hat etwas falsch gemacht: die Zeile in `zugang` ist
        // unlesbar oder die Zufallsquelle gibt nichts her. Der Ausweg steht in
        // der Meldung.
        KonfigFehler::PinAblage(_)
        | KonfigFehler::Datenbank(_)
        | KonfigFehler::SchemaZuNeu { .. } => {
            StatusCode::INTERNAL_SERVER_ERROR
        }
    }
}
