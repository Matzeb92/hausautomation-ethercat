//! Was die Bedien-Welt tut, waehrend der Bus nicht antwortet — und was sie
//! tut, wenn er zurueckkommt.
//!
//! Zwei Zusagen stehen hier auf dem Pruefstand:
//!
//! - **Der Buszustand ist sichtbar.** Wer aufs Panel schaut, soll nicht raten
//!   muessen, warum nichts schaltet: seit wann, wie oft versucht, woran es
//!   liegt.
//! - **Eine veraenderte Bestueckung wird gemeldet, nicht uebernommen.** Nach
//!   einer Stoerung scannt der Zyklus von sich aus. Dieses Ergebnis fordert
//!   niemand an — abgeglichen werden muss es trotzdem, und zwar mit demselben
//!   Abgleich wie beim Start.
//!
//! Der Buszyklus ist dabei durch seine beiden Enden vertreten: die Busaufsicht,
//! in die er schreibt, und den Scanauftrag, in den er sein Ergebnis legt.

mod gemeinsam;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;

use ha_kern::datenpunkt::{Kanaladresse, Leserichtung};
use ha_kern::quelle::{Kanalfund, Klemmenangabe, QuellenFehler, Scanfund};

use gemeinsam::{aufbauen, bestueckung};

async fn holen(router: &Router, pfad: &str) -> (StatusCode, Value) {
    let antwort = router
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(pfad)
                .body(Body::empty())
                .expect("Anfrage baubar"),
        )
        .await
        .expect("Router antwortet");

    let kode = antwort.status();
    let rohdaten = antwort
        .into_body()
        .collect()
        .await
        .expect("Koerper lesbar")
        .to_bytes();

    (
        kode,
        serde_json::from_slice(&rohdaten).unwrap_or(Value::Null),
    )
}

fn kabelbruch() -> QuellenFehler {
    QuellenFehler::Zyklus(String::from("kein Gerät am Bus antwortet"))
}

/// Ein gestoerter Bus steht in `/api/bus` — mit allem, was die Oberflaeche
/// braucht, um es dem Nutzer zu sagen.
#[tokio::test]
async fn der_buszustand_steht_in_der_api() {
    let aufbau = aufbauen();
    let router = aufbau.router();

    let (kode, inhalt) = holen(&router, "/api/bus").await;
    assert_eq!(kode, StatusCode::OK);
    assert_eq!(inhalt["stoerung"]["gestoert"], Value::Bool(false));
    assert_eq!(inhalt["stoerung"]["seit"], Value::Null);

    // Der Zyklus verliert Rahmen und erklaert schliesslich die Stoerung.
    aufbau.aufsicht.takt_misslungen(&kabelbruch());
    aufbau.aufsicht.takt_misslungen(&kabelbruch());
    aufbau.aufsicht.stoerung_erklaert(&kabelbruch());
    aufbau.aufsicht.versuch_gescheitert(&kabelbruch());

    let (kode, inhalt) = holen(&router, "/api/bus").await;
    assert_eq!(kode, StatusCode::OK);

    let stoerung = &inhalt["stoerung"];
    assert_eq!(stoerung["gestoert"], Value::Bool(true));
    assert!(
        stoerung["seit"].as_i64().unwrap_or(0) > 0,
        "seit wann fehlt: {stoerung}"
    );
    assert_eq!(stoerung["versuche"], serde_json::json!(1));
    assert_eq!(stoerung["fehlschlaege_gesamt"], serde_json::json!(2));
    assert!(
        stoerung["letzter_grund"]
            .as_str()
            .unwrap_or_default()
            .contains("antwortet"),
        "der Grund fehlt: {stoerung}"
    );
}

/// Der Bus kommt mit einer Klemme mehr zurueck.
///
/// Das Scanergebnis hat niemand angefordert — der Zyklus hat gescannt, um
/// zurueckzukommen. Es muss trotzdem abgeglichen werden, und die neue Klemme
/// muss als Befund erscheinen, nicht stillschweigend in der Konfiguration
/// landen.
#[tokio::test]
async fn ein_unaufgeforderter_scan_wird_abgeglichen() {
    let aufbau = aufbauen();
    let router = aufbau.router();

    // Ausgangslage: vier Kanaele auf zwei Klemmen. Dass sie im Abgleich als
    // "unerwartet" stehen, ist der frische Zustand einer leeren Datenbank —
    // gescannt war beim Vergleich noch nichts gespeichert.
    let (_, vorher) = holen(&router, "/api/bus/abgleich").await;
    assert_eq!(vorher["kanaele_am_bus"], serde_json::json!(4));
    assert_eq!(
        vorher["befunde"].as_array().map(Vec::len),
        Some(2),
        "unerwartete Ausgangslage: {vorher}"
    );

    // Der Zyklus hat sich den Bus zurueckgeholt und dabei gescannt.
    let mut funde = bestueckung();
    funde.push(Kanalfund {
        adresse: Kanaladresse::neu("mock.p3.k1"),
        art: ha_kern::quelle::Kanalart::Digital,
        richtung: Leserichtung::Ausgang,
        klemme: Klemmenangabe {
            position: 3,
            hersteller: String::from("Mock"),
            typ: String::from("EL2008"),
            revision: 0,
        },
        kanal: 1,
    });
    aufbau.scanauftrag.ergebnis_melden(
        Scanfund {
            geraete: gemeinsam::strang_aus(&funde),
            kanaele: funde,
        },
        None,
    );

    // Der Wachposten laeuft nur im echten Server; hier wird sein Griff direkt
    // geprueft — dieselbe Funktion, die auch er ruft.
    ha_api::scanergebnis_aufnehmen(&aufbau.bedienwelt);

    let (_, nachher) = holen(&router, "/api/bus/abgleich").await;
    assert_eq!(nachher["kanaele_am_bus"], serde_json::json!(5));

    let befunde = nachher["befunde"].as_array().cloned().unwrap_or_default();
    assert_eq!(befunde.len(), 1, "erwartet wurde ein Befund: {nachher}");
    assert_eq!(befunde[0]["art"], serde_json::json!("klemme_unerwartet"));
    assert_eq!(befunde[0]["position"], serde_json::json!(3));

    // Die neue Klemme ist ab sofort unter ihrer Adresse bedienbar — ohne dass
    // jemand sie benennen musste.
    let (_, datenpunkte) = holen(&router, "/api/datenpunkte").await;
    let ids: Vec<&str> = datenpunkte["datenpunkte"]
        .as_array()
        .map(|zeilen| {
            zeilen
                .iter()
                .filter_map(|zeile| zeile["id"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        ids.contains(&"mock.p3.k1"),
        "die neue Klemme fehlt: {ids:?}"
    );
}

/// Dasselbe Ergebnis zweimal aufzunehmen, hiesse es zweimal in die Datenbank
/// zu schreiben — und beim zweiten Mal faende der Abgleich nichts mehr, weil
/// die Konfiguration schon angeglichen ist. Der Befund waere verschwunden,
/// bevor ihn jemand gesehen hat.
#[tokio::test]
async fn ein_ergebnis_wird_nur_einmal_verarbeitet() {
    let aufbau = aufbauen();
    let router = aufbau.router();

    let mut funde = bestueckung();
    funde.push(Kanalfund {
        adresse: Kanaladresse::neu("mock.p3.k1"),
        art: ha_kern::quelle::Kanalart::Digital,
        richtung: Leserichtung::Ausgang,
        klemme: Klemmenangabe {
            position: 3,
            hersteller: String::from("Mock"),
            typ: String::from("EL2008"),
            revision: 0,
        },
        kanal: 1,
    });
    aufbau.scanauftrag.ergebnis_melden(
        Scanfund {
            geraete: gemeinsam::strang_aus(&funde),
            kanaele: funde,
        },
        None,
    );

    ha_api::scanergebnis_aufnehmen(&aufbau.bedienwelt);
    ha_api::scanergebnis_aufnehmen(&aufbau.bedienwelt);

    let (_, abgleich) = holen(&router, "/api/bus/abgleich").await;
    let befunde = abgleich["befunde"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        befunde.len(),
        1,
        "der Befund ist beim zweiten Durchgang verlorengegangen: {abgleich}"
    );
}
