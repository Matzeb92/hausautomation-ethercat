//! Ein dimmbares Licht vom Panel bis zur Klemme.
//!
//! Mock-Bus, Konfigurationsdatenbank, Router, Bedien-Welt, Befehlsqueue,
//! Zyklus und Sicherheitsschicht so verdrahtet wie im laufenden Programm.
//! Geprueft wird der Weg **eines Werts**: was der Endpunkt annimmt, was die
//! Sicherheitsschicht daraus macht und was am Ende im Prozessabbild steht.
//!
//! Der Nachbar dieser Datei, `analogausgang.rs`, prueft denselben Weg fuer die
//! **Grenzen**. Hier geht es um das Geraet darueber: „an" heisst der zuletzt
//! eingestellte Wert, „aus" heisst null, und dazwischen liegt ein Schieber.

mod gemeinsam;

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use serde_json::{json, Value};
use tower::ServiceExt;

use ha_api::Bedienwelt;
use ha_kern::datenpunkt::{DatenpunktId, Tausendstel, Wert};

use gemeinsam::DIMMER;

async fn anfragen(
    router: &Router,
    methode: &str,
    pfad: &str,
    koerper: Option<Value>,
) -> StatusCode {
    let bau = Request::builder().method(methode).uri(pfad);
    let anfrage = match koerper {
        Some(inhalt) => bau
            .header("content-type", "application/json")
            .body(Body::from(inhalt.to_string())),
        None => bau.body(Body::empty()),
    }
    .expect("Anfrage baubar");

    router
        .clone()
        .oneshot(anfrage)
        .await
        .expect("Router antwortet")
        .status()
}

fn prozent(ganze: i32) -> Wert {
    Wert::Analog(Tausendstel::aus_ganzen(ganze))
}

/// Was der Mock am Ausgang fuehrt — der Istwert aus dem Prozessabbild.
fn am_ausgang(anlage: &gemeinsam::Anlage) -> Option<Wert> {
    anlage.zyklus.abbild().lesen(&DatenpunktId::neu(DIMMER))
}

/// Eine laufende Anlage mit einem dimmbaren Licht, samt seiner Nummer.
///
/// `bereich` sind die Grenzwerte am Kanal, `anwert` die erinnerte Helligkeit
/// aus einem frueheren Abend.
fn dimmeranlage(
    bereich: Option<(i32, i32)>,
    anwert: Option<i32>,
) -> (gemeinsam::Anlage, Arc<Bedienwelt>, i64) {
    let mut anlage = gemeinsam::aufbauen_mit_analogausgang(bereich, anwert);
    let id = anlage
        .konfiguration
        .geraete()
        .expect("Geraete lesen")
        .first()
        .expect("das dimmbare Licht steht in der Datenbank")
        .id;
    let welt = gemeinsam::bedienwelt_bauen(&mut anlage);
    (anlage, welt, id)
}

/// **Der Weg eines Werts.** Vom Endpunkt durch die Befehlsqueue in die
/// Sicherheitsschicht und von dort ins Prozessabbild — gekappt auf die
/// Grenzen, die am Kanal stehen.
#[tokio::test]
async fn ein_gestellter_wert_kommt_gekappt_an_der_klemme_an() {
    let (mut anlage, welt, id) = dimmeranlage(Some((0, 60_000)), None);
    let router = ha_api::wege(Arc::clone(&welt));

    let kode = anfragen(
        &router,
        "POST",
        &format!("/api/geraete/{id}/stellen"),
        Some(json!({ "tausendstel": 80_000 })),
    )
    .await;
    assert_eq!(kode, StatusCode::ACCEPTED);

    anlage.zyklus.schritt().expect("Takt");
    assert_eq!(
        am_ausgang(&anlage),
        Some(prozent(60)),
        "der Wert ist nicht gekappt an der Klemme angekommen"
    );

    // Und dazwischen liegt wirklich die Sicherheitsschicht: ein Wert innerhalb
    // der Grenzen geht unveraendert durch.
    let kode = anfragen(
        &router,
        "POST",
        &format!("/api/geraete/{id}/stellen"),
        Some(json!({ "tausendstel": 47_300 })),
    )
    .await;
    assert_eq!(kode, StatusCode::ACCEPTED);
    anlage.zyklus.schritt().expect("Takt");
    assert_eq!(
        am_ausgang(&anlage),
        Some(Wert::Analog(Tausendstel::neu(47_300)))
    );
}

/// **Der Satz aus dem Auftrag:** nach dem Anschalten wird nicht auf hundert
/// Prozent gesprungen.
#[tokio::test]
async fn an_heisst_der_zuletzt_eingestellte_wert() {
    let (mut anlage, welt, id) = dimmeranlage(Some((0, 100_000)), Some(30_000));
    let router = ha_api::wege(Arc::clone(&welt));

    let kode = anfragen(
        &router,
        "POST",
        &format!("/api/geraete/{id}/schalten"),
        Some(json!({ "an": true })),
    )
    .await;
    assert_eq!(kode, StatusCode::ACCEPTED);

    anlage.zyklus.schritt().expect("Takt");
    assert_eq!(
        am_ausgang(&anlage),
        Some(prozent(30)),
        "beim Einschalten kam die erinnerte Helligkeit nicht zurück"
    );
}

/// Aus ist die analoge Null und **kein** `Digital(false)`: die Quelle kann an
/// einem Wortkanal kein Bit schreiben, und der Mock weist es ab wie die
/// Klemme.
#[tokio::test]
async fn aus_ist_die_analoge_null() {
    let (mut anlage, welt, id) = dimmeranlage(Some((0, 100_000)), Some(30_000));
    let router = ha_api::wege(Arc::clone(&welt));

    for (an, erwartet) in [(true, prozent(30)), (false, prozent(0))] {
        let kode = anfragen(
            &router,
            "POST",
            &format!("/api/geraete/{id}/schalten"),
            Some(json!({ "an": an })),
        )
        .await;
        assert_eq!(kode, StatusCode::ACCEPTED);
        anlage.zyklus.schritt().expect("Takt");
        assert_eq!(am_ausgang(&anlage), Some(erwartet));
    }

    assert_eq!(
        anlage.zaehler.abgelehnte_befehle(),
        0,
        "ein Schaltbefehl auf einem Dimmer kam nicht durch"
    );
}

/// Ohne erinnerten Wert gilt voll — und „voll" ist, was die Grenzen zulassen.
/// Bei 20–80 % ist das 80 %, und das ist die richtige Lesart von „an": so hell
/// wie erlaubt, bis jemand dimmt.
#[tokio::test]
async fn ohne_erinnerten_wert_gilt_die_obere_grenze() {
    let (mut anlage, welt, id) = dimmeranlage(Some((20_000, 80_000)), None);
    let router = ha_api::wege(Arc::clone(&welt));

    let kode = anfragen(
        &router,
        "POST",
        &format!("/api/geraete/{id}/schalten"),
        Some(json!({ "an": true })),
    )
    .await;
    assert_eq!(kode, StatusCode::ACCEPTED);

    anlage.zyklus.schritt().expect("Takt");
    assert_eq!(am_ausgang(&anlage), Some(prozent(80)));
}

/// Ohne eingetragene Grenzen nimmt der Ausgang **keinen** Wert an — auch nicht
/// vom Geraet aus. Sicherheitsregel 5 gilt fuer jeden Bedienweg.
#[tokio::test]
async fn ohne_grenzen_bleibt_auch_das_geraet_wirkungslos() {
    let (mut anlage, welt, id) = dimmeranlage(None, Some(30_000));
    let router = ha_api::wege(Arc::clone(&welt));

    let kode = anfragen(
        &router,
        "POST",
        &format!("/api/geraete/{id}/stellen"),
        Some(json!({ "tausendstel": 50_000 })),
    )
    .await;
    // Angenommen wird er — abgelehnt wird er erst im Takt, wo die
    // Sicherheitsschicht sitzt. Zwischen beidem liegt die Befehlsqueue.
    assert_eq!(kode, StatusCode::ACCEPTED);

    anlage.zyklus.schritt().expect("Takt");
    assert_eq!(am_ausgang(&anlage), Some(Wert::Analog(Tausendstel::NULL)));
    assert_eq!(anlage.zaehler.abgelehnte_befehle(), 1);
}
