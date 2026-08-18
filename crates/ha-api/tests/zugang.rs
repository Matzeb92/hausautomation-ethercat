//! Tests des Zugriffsschutzes vor der Konfiguration.
//!
//! Die Zusage, die hier eingelöst wird, hat zwei Hälften und beide zählen: Was
//! die Anlage **ändert**, verlangt die PIN — und was sie **bedient**, verlangt
//! sie nie. Ein Schutz, der das Licht im Flur mitsperrt, wird abgeschaltet und
//! schützt dann gar nichts mehr.

mod gemeinsam;

use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

use gemeinsam::{aufbauen, Aufbau, AUSGANG};

/// Eine Anfrage, wahlweise mit Keks — und zurück kommt auch der Keks, den die
/// Antwort setzt.
async fn anfragen(
    router: &Router,
    methode: &str,
    pfad: &str,
    koerper: Option<Value>,
    keks: Option<&str>,
) -> (StatusCode, Value, Option<String>) {
    let mut bau = Request::builder().method(methode).uri(pfad);
    if let Some(keks) = keks {
        bau = bau.header("cookie", format!("sitzung={keks}"));
    }
    let anfrage = match koerper {
        Some(inhalt) => bau
            .header("content-type", "application/json")
            .body(Body::from(inhalt.to_string())),
        None => bau.body(Body::empty()),
    }
    .expect("Anfrage baubar");

    let antwort = router
        .clone()
        .oneshot(anfrage)
        .await
        .expect("Router antwortet");
    let kode = antwort.status();
    let gesetzt = antwort
        .headers()
        .get("set-cookie")
        .and_then(|wert| wert.to_str().ok())
        .and_then(|zeile| zeile.strip_prefix("sitzung="))
        .and_then(|rest| rest.split(';').next())
        .filter(|kennung| !kennung.is_empty())
        .map(str::to_string);

    let rohdaten = antwort
        .into_body()
        .collect()
        .await
        .expect("Koerper lesbar")
        .to_bytes();
    let inhalt = if rohdaten.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&rohdaten).unwrap_or(Value::Null)
    };
    (kode, inhalt, gesetzt)
}

/// Vergibt die erste PIN und liefert die Sitzung, die dabei entsteht.
async fn pin_vergeben(router: &Router, pin: &str) -> String {
    let (kode, _, keks) = anfragen(
        router,
        "PUT",
        "/api/zugang/pin",
        Some(json!({ "pin_neu": pin })),
        None,
    )
    .await;
    assert_eq!(kode, StatusCode::NO_CONTENT);
    keks.expect("die erste PIN öffnet gleich eine Sitzung")
}

/// Ein Licht, das sich bedienen lässt — angelegt, solange noch keine PIN steht.
async fn licht_anlegen(aufbau: &Aufbau) -> i64 {
    let router = aufbau.router();
    anfragen(
        &router,
        "PUT",
        &format!("/api/kanaele/{AUSGANG}/zuordnung"),
        Some(json!({ "datenpunkt": "licht.kueche" })),
        None,
    )
    .await;
    let (kode, geraet, _) = anfragen(
        &router,
        "POST",
        "/api/geraete",
        Some(json!({
            "name": "Deckenlicht",
            "art": "licht",
            "datenpunkte": { "schalten": "licht.kueche" },
        })),
        None,
    )
    .await;
    assert_eq!(kode, StatusCode::CREATED);
    geraet["id"].as_i64().expect("Nummer")
}

/// Die Vorgabe: keine PIN, nichts verstellt. Wer eine Anlage einrichtet, soll
/// nicht erst ein Schloss anbringen müssen.
#[tokio::test]
async fn ohne_vergebene_pin_ist_jeder_weg_offen() {
    let aufbau = aufbauen();
    let router = aufbau.router();

    let (kode, zustand, _) = anfragen(&router, "GET", "/api/zugang", None, None).await;
    assert_eq!(kode, StatusCode::OK);
    assert_eq!(zustand["geschuetzt"], json!(false));
    assert_eq!(zustand["offen"], json!(true));
    assert!(zustand["frist_sekunden"].as_u64().expect("Frist") > 0);

    let (kode, _, _) = anfragen(
        &router,
        "POST",
        "/api/raeume",
        Some(json!({ "name": "Küche" })),
        None,
    )
    .await;
    assert_eq!(kode, StatusCode::CREATED);
}

/// Mit gesetzter PIN verlangt jeder ändernde Weg die Anmeldung — und die
/// Bedienung bleibt frei. Beides in einem Test, weil es dieselbe Zusage ist.
#[tokio::test]
async fn mit_pin_ist_das_aendern_geschuetzt_und_das_bedienen_frei() {
    let aufbau = aufbauen();
    let licht = licht_anlegen(&aufbau).await;
    let router = aufbau.router();
    pin_vergeben(&router, "2468").await;

    let (kode, inhalt, _) = anfragen(
        &router,
        "POST",
        "/api/raeume",
        Some(json!({ "name": "Bad" })),
        None,
    )
    .await;
    assert_eq!(kode, StatusCode::UNAUTHORIZED);
    assert!(
        inhalt["fehler"].as_str().expect("Text").contains("PIN"),
        "die Meldung sagt nicht, woran es liegt: {inhalt}"
    );

    // Lesen für die Bedienansicht: frei.
    let (kode, _, _) = anfragen(&router, "GET", "/api/geraete", None, None).await;
    assert_eq!(kode, StatusCode::OK);

    // Und schalten auch — der Befehl landet in der Queue wie sonst.
    let (kode, _, _) = anfragen(
        &router,
        "POST",
        &format!("/api/geraete/{licht}/schalten"),
        Some(json!({ "an": true })),
        None,
    )
    .await;
    assert_eq!(kode, StatusCode::ACCEPTED);
    assert!(
        aufbau.naechster_befehl().is_some(),
        "der Schaltbefehl ist unterwegs hängen geblieben"
    );
}

/// Anmelden öffnet, Abmelden schließt. Dazwischen geht derselbe Weg durch, der
/// vorher abgewiesen wurde.
#[tokio::test]
async fn anmelden_oeffnet_und_abmelden_schliesst_wieder() {
    let aufbau = aufbauen();
    let router = aufbau.router();
    pin_vergeben(&router, "2468").await;

    let (kode, _, keks) = anfragen(
        &router,
        "POST",
        "/api/zugang/anmelden",
        Some(json!({ "pin": "2468" })),
        None,
    )
    .await;
    assert_eq!(kode, StatusCode::NO_CONTENT);
    let keks = keks.expect("Sitzungskeks");

    let (kode, zustand, _) = anfragen(&router, "GET", "/api/zugang", None, Some(&keks)).await;
    assert_eq!(kode, StatusCode::OK);
    assert_eq!(zustand["geschuetzt"], json!(true));
    assert_eq!(zustand["offen"], json!(true));

    let (kode, _, _) = anfragen(
        &router,
        "POST",
        "/api/raeume",
        Some(json!({ "name": "Bad" })),
        Some(&keks),
    )
    .await;
    assert_eq!(kode, StatusCode::CREATED);

    let (kode, _, _) = anfragen(&router, "POST", "/api/zugang/abmelden", None, Some(&keks)).await;
    assert_eq!(kode, StatusCode::NO_CONTENT);

    let (kode, _, _) = anfragen(
        &router,
        "POST",
        "/api/raeume",
        Some(json!({ "name": "Flur" })),
        Some(&keks),
    )
    .await;
    assert_eq!(kode, StatusCode::UNAUTHORIZED);
}

/// Eine falsche PIN wird abgewiesen, und ab dem vierten Fehlversuch muss
/// gewartet werden. Vier Ziffern sind zehntausend Möglichkeiten — ohne Bremse
/// ist das die Arbeit einer Minute.
#[tokio::test]
async fn zu_viele_fehlversuche_werden_gebremst() {
    let aufbau = aufbauen();
    let router = aufbau.router();
    pin_vergeben(&router, "2468").await;

    for versuch in 1..=3 {
        let (kode, _, keks) = anfragen(
            &router,
            "POST",
            "/api/zugang/anmelden",
            Some(json!({ "pin": "1111" })),
            None,
        )
        .await;
        assert_eq!(kode, StatusCode::UNAUTHORIZED, "Versuch {versuch}");
        assert!(keks.is_none(), "eine falsche PIN hat eine Sitzung geöffnet");
    }

    let (kode, _, _) = anfragen(
        &router,
        "POST",
        "/api/zugang/anmelden",
        Some(json!({ "pin": "1111" })),
        None,
    )
    .await;
    assert_eq!(kode, StatusCode::UNAUTHORIZED);

    // Jetzt greift die Bremse — auch für die richtige PIN. Wer probiert,
    // wechselt sonst einfach zurück auf Raten.
    let (kode, inhalt, _) = anfragen(
        &router,
        "POST",
        "/api/zugang/anmelden",
        Some(json!({ "pin": "2468" })),
        None,
    )
    .await;
    assert_eq!(kode, StatusCode::TOO_MANY_REQUESTS);
    assert!(
        inhalt["fehler"].as_str().expect("Text").contains("warten"),
        "die Meldung nennt die Wartezeit nicht: {inhalt}"
    );
}

/// Nach der Frist ohne Zugriff gilt die Sitzung nicht mehr — auch wenn der
/// Browser seinen Keks noch hat.
#[tokio::test]
async fn eine_abgelaufene_sitzung_gilt_nicht_mehr() {
    let aufbau = aufbauen();
    let router = aufbau.router();
    let keks = pin_vergeben(&router, "2468").await;

    aufbau
        .bedienwelt
        .zugang()
        .altern_lassen_fuer_test(ha_api::zugang::SITZUNGSFRIST + Duration::from_secs(1));

    let (kode, _, _) = anfragen(
        &router,
        "POST",
        "/api/raeume",
        Some(json!({ "name": "Bad" })),
        Some(&keks),
    )
    .await;
    assert_eq!(kode, StatusCode::UNAUTHORIZED);
}

/// Die PIN zu ändern verlangt die alte, und das Abschalten verlangt die
/// geltende: das Schloss abzuschrauben ist der eine Griff, den niemand nebenbei
/// tun soll — auch nicht an einem Panel, an dem noch eine Sitzung offen steht.
#[tokio::test]
async fn schloss_wechseln_und_abschrauben_verlangen_die_geltende_pin() {
    let aufbau = aufbauen();
    let router = aufbau.router();
    let keks = pin_vergeben(&router, "2468").await;

    let (kode, _, _) = anfragen(
        &router,
        "PUT",
        "/api/zugang/pin",
        Some(json!({ "pin_neu": "1357" })),
        Some(&keks),
    )
    .await;
    assert_eq!(kode, StatusCode::UNAUTHORIZED, "ohne die alte PIN geändert");

    let (kode, _, neuer_keks) = anfragen(
        &router,
        "PUT",
        "/api/zugang/pin",
        Some(json!({ "pin_alt": "2468", "pin_neu": "1357" })),
        Some(&keks),
    )
    .await;
    assert_eq!(kode, StatusCode::NO_CONTENT);
    let neuer_keks = neuer_keks.expect("neue Sitzung nach dem Wechsel");

    // Die alte Sitzung ist mit dem alten Schloss weg.
    let (kode, _, _) = anfragen(
        &router,
        "POST",
        "/api/raeume",
        Some(json!({ "name": "Bad" })),
        Some(&keks),
    )
    .await;
    assert_eq!(kode, StatusCode::UNAUTHORIZED);

    let (kode, _, _) = anfragen(
        &router,
        "DELETE",
        "/api/zugang/pin",
        Some(json!({ "pin": "2468" })),
        Some(&neuer_keks),
    )
    .await;
    assert_eq!(
        kode,
        StatusCode::UNAUTHORIZED,
        "mit der alten PIN entsperrt"
    );

    let (kode, _, _) = anfragen(
        &router,
        "DELETE",
        "/api/zugang/pin",
        Some(json!({ "pin": "1357" })),
        Some(&neuer_keks),
    )
    .await;
    assert_eq!(kode, StatusCode::NO_CONTENT);

    // Und danach ist wieder alles offen, ohne Anmeldung.
    let (kode, _, _) = anfragen(
        &router,
        "POST",
        "/api/raeume",
        Some(json!({ "name": "Flur" })),
        None,
    )
    .await;
    assert_eq!(kode, StatusCode::CREATED);
}

/// Die Diagnose schaltet einzelne Kanäle und der Export trägt die ganze Anlage
/// in einer Datei: beides gehört hinter die PIN. Der Scan auch — er schreibt in
/// die Konfiguration.
#[tokio::test]
async fn diagnose_scan_und_sicherung_liegen_hinter_der_pin() {
    let aufbau = aufbauen();
    let router = aufbau.router();
    pin_vergeben(&router, "2468").await;

    for (methode, pfad, koerper) in [
        (
            "POST",
            format!("/api/datenpunkte/{AUSGANG}/schalten"),
            Some(json!({ "wert": true })),
        ),
        ("POST", String::from("/api/bus/scan"), None),
        ("GET", String::from("/api/konfiguration"), None),
    ] {
        let (kode, _, _) = anfragen(&router, methode, &pfad, koerper, None).await;
        assert_eq!(kode, StatusCode::UNAUTHORIZED, "{methode} {pfad}");
    }
}
