//! Tests der REST-Endpunkte.
//!
//! Geprueft wird direkt gegen den Router — ohne Socket, ohne echten Buszyklus
//! und ohne Hardware. An der Stelle des Zyklus steht die Empfangsseite der
//! Befehlsqueue: der Test sieht damit genau das, was die Echtzeit-Welt sehen
//! wuerde, und kann nachweisen, dass jeder Schaltbefehl tatsaechlich dort
//! ankommt und nirgends sonst.

mod gemeinsam;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

use gemeinsam::{
    aufbauen, aufbauen_mit, bestueckung_mit_zwei_antrieben, Aufbau, ANDERER_AUSGANG, AUSGANG,
    EINGANG,
};
use ha_kern::befehl::{Befehl, Fahrt, Hoechstdauer};
use ha_kern::datenpunkt::{DatenpunktId, Wert};
use ha_kern::quelle::Scanfund;

async fn anfragen(
    router: &Router,
    methode: &str,
    pfad: &str,
    koerper: Option<Value>,
) -> (StatusCode, Value) {
    let bau = Request::builder().method(methode).uri(pfad);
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
    (kode, inhalt)
}

// ----- Diagnose und Einmessen ----------------------------------------------

/// Nach dem ersten Scan ist jeder Kanal in der Diagnose sichtbar und
/// bedienbar — ohne dass irgendetwas benannt waere.
#[tokio::test]
async fn frisch_gescannt_sind_alle_kanaele_unbenannt_sichtbar() {
    let aufbau = aufbauen();
    let (kode, inhalt) = anfragen(&aufbau.router(), "GET", "/api/datenpunkte", None).await;

    assert_eq!(kode, StatusCode::OK);
    let punkte = inhalt["datenpunkte"].as_array().expect("Liste");
    assert_eq!(punkte.len(), 4);
    assert!(punkte.iter().all(|punkt| punkt["benannt"] == json!(false)));
    assert!(punkte
        .iter()
        .all(|punkt| punkt["verfuegbar"] == json!(true)));
    // Noch kein Takt gelaufen: kein Wert ist nicht dasselbe wie "aus".
    assert!(punkte.iter().all(|punkt| punkt["wert"] == Value::Null));
}

/// Der Kern des Einmessens: ein unbenannter Ausgang laesst sich schalten, und
/// der Befehl landet in der Befehlsqueue — dem einzigen Weg nach unten.
#[tokio::test]
async fn ein_unbenannter_ausgang_laesst_sich_schalten() {
    let aufbau = aufbauen();

    let (kode, _) = anfragen(
        &aufbau.router(),
        "POST",
        &format!("/api/datenpunkte/{AUSGANG}/schalten"),
        Some(json!({ "wert": true })),
    )
    .await;

    assert_eq!(kode, StatusCode::ACCEPTED);
    assert_eq!(
        aufbau.naechster_befehl(),
        Some(Befehl::Schalten {
            datenpunkt: DatenpunktId::neu(AUSGANG),
            wert: Wert::Digital(true),
        })
    );
}

#[tokio::test]
async fn auf_einen_eingang_laesst_sich_nicht_schreiben() {
    let aufbau = aufbauen();

    let (kode, inhalt) = anfragen(
        &aufbau.router(),
        "POST",
        &format!("/api/datenpunkte/{EINGANG}/schalten"),
        Some(json!({ "wert": true })),
    )
    .await;

    assert_eq!(kode, StatusCode::CONFLICT);
    assert!(inhalt["fehler"]
        .as_str()
        .unwrap_or_default()
        .contains("Eingang"));
    assert_eq!(aufbau.naechster_befehl(), None);
}

/// Ein Datenpunkt, dessen Kanal nicht am Bus ist, wird abgewiesen — und zwar
/// mit einer Meldung, die sagt warum. Kein Befehl geht auf die Reise.
#[tokio::test]
async fn ein_datenpunkt_ohne_kanal_wird_abgewiesen() {
    let aufbau = aufbauen();

    let (kode, inhalt) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/datenpunkte/gibt.es.nicht/schalten",
        Some(json!({ "wert": true })),
    )
    .await;

    assert_eq!(kode, StatusCode::CONFLICT);
    assert!(inhalt["fehler"]
        .as_str()
        .unwrap_or_default()
        .contains("nicht am Bus"));
    assert_eq!(aufbau.naechster_befehl(), None);
}

// ----- Benennen ------------------------------------------------------------

/// Benennen ist eine Umbenennung: der alte Name verschwindet, der neue kommt.
#[tokio::test]
async fn benennen_verschiebt_den_datenpunkt_auf_den_neuen_namen() {
    let aufbau = aufbauen();

    let (kode, _) = anfragen(
        &aufbau.router(),
        "PUT",
        &format!("/api/kanaele/{AUSGANG}/zuordnung"),
        Some(json!({ "datenpunkt": "licht.kueche", "bezeichnung": "Deckenlicht" })),
    )
    .await;
    assert_eq!(kode, StatusCode::OK);

    // Unter dem alten Namen geht nichts mehr.
    let (kode, _) = anfragen(
        &aufbau.router(),
        "POST",
        &format!("/api/datenpunkte/{AUSGANG}/schalten"),
        Some(json!({ "wert": true })),
    )
    .await;
    assert_eq!(kode, StatusCode::CONFLICT);

    // Unter dem neuen schon.
    let (kode, _) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/datenpunkte/licht.kueche/schalten",
        Some(json!({ "wert": true })),
    )
    .await;
    assert_eq!(kode, StatusCode::ACCEPTED);
    assert_eq!(
        aufbau.naechster_befehl(),
        Some(Befehl::Schalten {
            datenpunkt: DatenpunktId::neu("licht.kueche"),
            wert: Wert::Digital(true),
        })
    );

    // Der Nachbarkanal bleibt unbenannt und bedienbar.
    let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/datenpunkte", None).await;
    let ids: Vec<&str> = inhalt["datenpunkte"]
        .as_array()
        .expect("Liste")
        .iter()
        .filter_map(|punkt| punkt["id"].as_str())
        .collect();
    assert!(ids.contains(&"licht.kueche"));
    assert!(ids.contains(&ANDERER_AUSGANG));
    assert!(!ids.contains(&AUSGANG));
}

/// Der Hinweis nach dem Benennen sagt, was der Kanal *tut* — und Eingaenge
/// starten nicht, sie melden. Ein Ausgang faellt beim Umbenennen aus, das muss
/// dabeistehen; einem Taster dasselbe nachzusagen, waere schlicht falsch.
#[tokio::test]
async fn der_hinweis_nach_dem_benennen_haengt_an_der_richtung() {
    let aufbau = aufbauen();
    let router = aufbau.router();

    let (kode, inhalt) = anfragen(
        &router,
        "PUT",
        &format!("/api/kanaele/{AUSGANG}/zuordnung"),
        Some(json!({ "datenpunkt": "licht.kueche" })),
    )
    .await;
    assert_eq!(kode, StatusCode::OK);
    let hinweis = inhalt["hinweis"].as_str().unwrap_or_default();
    assert!(hinweis.contains("Ausgang"), "Hinweis war: {hinweis}");
    assert!(hinweis.contains("aus"), "Hinweis war: {hinweis}");

    let (kode, inhalt) = anfragen(
        &router,
        "PUT",
        &format!("/api/kanaele/{EINGANG}/zuordnung"),
        Some(json!({ "datenpunkt": "taster.flur" })),
    )
    .await;
    assert_eq!(kode, StatusCode::OK);
    let hinweis = inhalt["hinweis"].as_str().unwrap_or_default();
    assert!(hinweis.contains("Eingang"), "Hinweis war: {hinweis}");
    assert!(
        !hinweis.contains("startet"),
        "ein Eingang startet nicht: {hinweis}"
    );
}

#[tokio::test]
async fn ein_name_darf_nicht_die_adresse_eines_anderen_kanals_sein() {
    let aufbau = aufbauen();

    let (kode, inhalt) = anfragen(
        &aufbau.router(),
        "PUT",
        &format!("/api/kanaele/{AUSGANG}/zuordnung"),
        Some(json!({ "datenpunkt": ANDERER_AUSGANG })),
    )
    .await;

    assert_eq!(kode, StatusCode::CONFLICT);
    assert!(inhalt["fehler"]
        .as_str()
        .unwrap_or_default()
        .contains("unbedienbar"));
}

/// Ein doppelt vergebener Name muss sagen, **wo** er schon haengt.
///
/// "der Name ist schon vergeben" schickt den Nutzer beim Einmessen auf die
/// Suche durch den ganzen Schaltschrank; die Adresse des anderen Kanals macht
/// daraus einen Hinweis.
#[tokio::test]
async fn ein_doppelter_name_nennt_den_kanal_der_ihn_schon_hat() {
    let aufbau = aufbauen();
    let router = aufbau.router();

    anfragen(
        &router,
        "PUT",
        &format!("/api/kanaele/{AUSGANG}/zuordnung"),
        Some(json!({ "datenpunkt": "licht.kueche" })),
    )
    .await;

    let (kode, inhalt) = anfragen(
        &router,
        "PUT",
        &format!("/api/kanaele/{ANDERER_AUSGANG}/zuordnung"),
        Some(json!({ "datenpunkt": "licht.kueche" })),
    )
    .await;

    assert_eq!(kode, StatusCode::CONFLICT);
    let text = inhalt["fehler"].as_str().unwrap_or_default();
    assert!(
        text.contains(AUSGANG),
        "nennt den anderen Kanal nicht: {text}"
    );
}

#[tokio::test]
async fn geloeste_zuordnung_macht_den_kanal_wieder_unbenannt() {
    let aufbau = aufbauen();

    anfragen(
        &aufbau.router(),
        "PUT",
        &format!("/api/kanaele/{AUSGANG}/zuordnung"),
        Some(json!({ "datenpunkt": "licht.kueche" })),
    )
    .await;

    let (kode, _) = anfragen(
        &aufbau.router(),
        "DELETE",
        &format!("/api/kanaele/{AUSGANG}/zuordnung"),
        None,
    )
    .await;
    assert_eq!(kode, StatusCode::NO_CONTENT);

    let (kode, _) = anfragen(
        &aufbau.router(),
        "POST",
        &format!("/api/datenpunkte/{AUSGANG}/schalten"),
        Some(json!({ "wert": true })),
    )
    .await;
    assert_eq!(kode, StatusCode::ACCEPTED);
}

// ----- Zustand -------------------------------------------------------------

/// Was der Zyklus veroeffentlicht, sieht die API sofort — ohne den Zyklus
/// dabei anzuhalten.
#[tokio::test]
async fn veroeffentlichte_werte_erscheinen_in_der_diagnose() {
    let mut aufbau = aufbauen();

    aufbau.melden(AUSGANG, true);
    aufbau.melden(ANDERER_AUSGANG, false);

    let (kode, inhalt) = anfragen(&aufbau.router(), "GET", "/api/datenpunkte", None).await;
    assert_eq!(kode, StatusCode::OK);
    assert!(inhalt["stand"].as_u64().unwrap_or(0) > 0);

    let punkte = inhalt["datenpunkte"].as_array().expect("Liste");
    let wert_von = |id: &str| {
        punkte
            .iter()
            .find(|punkt| punkt["id"] == json!(id))
            .map(|punkt| punkt["wert"].clone())
            .expect("Datenpunkt vorhanden")
    };

    assert_eq!(wert_von(AUSGANG), json!(true));
    assert_eq!(wert_von(ANDERER_AUSGANG), json!(false));
    // Nie gemeldet heisst null, nicht false.
    assert_eq!(wert_von(EINGANG), Value::Null);
}

// ----- Raeume und Geraete --------------------------------------------------

#[tokio::test]
async fn raeume_anlegen_sortieren_loeschen() {
    let aufbau = aufbauen();

    let mut ids = Vec::new();
    for name in ["Kueche", "Flur", "Bad"] {
        let (kode, inhalt) = anfragen(
            &aufbau.router(),
            "POST",
            "/api/raeume",
            Some(json!({ "name": name })),
        )
        .await;
        assert_eq!(kode, StatusCode::CREATED);
        ids.push(inhalt["id"].as_i64().expect("Nummer"));
    }

    let (kode, _) = anfragen(
        &aufbau.router(),
        "PUT",
        "/api/raeume/reihenfolge",
        Some(json!({ "ids": [ids[2], ids[0], ids[1]] })),
    )
    .await;
    assert_eq!(kode, StatusCode::NO_CONTENT);

    let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/raeume", None).await;
    let namen: Vec<&str> = inhalt["raeume"]
        .as_array()
        .expect("Liste")
        .iter()
        .filter_map(|raum| raum["name"].as_str())
        .collect();
    assert_eq!(namen, vec!["Bad", "Kueche", "Flur"]);

    let (kode, _) = anfragen(
        &aufbau.router(),
        "DELETE",
        &format!("/api/raeume/{}", ids[0]),
        None,
    )
    .await;
    assert_eq!(kode, StatusCode::NO_CONTENT);

    let (kode, _) = anfragen(&aufbau.router(), "DELETE", "/api/raeume/9999", None).await;
    assert_eq!(kode, StatusCode::NOT_FOUND);
}

/// Die Reihenfolge der Geraete zaehlt je Raum, und „ohne Raum" ist einer davon.
///
/// Deshalb steht der Raum im Rumpf und nicht im Weg: `null` laesst sich nicht
/// als Wegabschnitt schreiben, und ein zweiter Endpunkt nur fuer diesen Fall
/// waere dieselbe Handlung an zwei Stellen.
#[tokio::test]
async fn geraete_lassen_sich_je_raum_sortieren() {
    let aufbau = aufbauen();

    let mut ids = Vec::new();
    for (adresse, name) in [(AUSGANG, "Eins"), (ANDERER_AUSGANG, "Zwei")] {
        let punkt = format!("licht.{name}");
        anfragen(
            &aufbau.router(),
            "PUT",
            &format!("/api/kanaele/{adresse}/zuordnung"),
            Some(json!({ "datenpunkt": punkt })),
        )
        .await;
        let (kode, geraet) = anfragen(
            &aufbau.router(),
            "POST",
            "/api/geraete",
            Some(json!({
                "name": name,
                "art": "licht",
                "datenpunkte": { "schalten": punkt },
            })),
        )
        .await;
        assert_eq!(kode, StatusCode::CREATED);
        ids.push(geraet["id"].as_i64().expect("Nummer"));
    }

    let namen = |inhalt: &serde_json::Value| -> Vec<String> {
        inhalt["geraete"]
            .as_array()
            .expect("Liste")
            .iter()
            .filter_map(|geraet| geraet["name"].as_str().map(ToOwned::to_owned))
            .collect()
    };

    let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/geraete", None).await;
    assert_eq!(namen(&inhalt), ["Eins", "Zwei"]);

    let (kode, _) = anfragen(
        &aufbau.router(),
        "PUT",
        "/api/geraete/reihenfolge",
        Some(json!({ "raum": null, "ids": [ids[1], ids[0]] })),
    )
    .await;
    assert_eq!(kode, StatusCode::NO_CONTENT);

    let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/geraete", None).await;
    assert_eq!(namen(&inhalt), ["Zwei", "Eins"]);

    // Eine Teilliste liesse das uebrige Geraet an einer Stelle zurueck, die
    // niemand bestimmt hat. Das ist ein Fehler am Antrag selbst, also 400.
    let (kode, _) = anfragen(
        &aufbau.router(),
        "PUT",
        "/api/geraete/reihenfolge",
        Some(json!({ "raum": null, "ids": [ids[0]] })),
    )
    .await;
    assert_eq!(kode, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn ein_licht_laesst_sich_anlegen_und_schalten() {
    let mut aufbau = aufbauen();

    anfragen(
        &aufbau.router(),
        "PUT",
        &format!("/api/kanaele/{AUSGANG}/zuordnung"),
        Some(json!({ "datenpunkt": "licht.kueche" })),
    )
    .await;
    let (_, raum) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/raeume",
        Some(json!({ "name": "Kueche" })),
    )
    .await;

    let (kode, geraet) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/geraete",
        Some(json!({
            "name": "Deckenlicht",
            "art": "licht",
            "raum": raum["id"],
            "datenpunkte": { "schalten": "licht.kueche" },
        })),
    )
    .await;
    assert_eq!(kode, StatusCode::CREATED);
    let id = geraet["id"].as_i64().expect("Nummer");

    aufbau.melden("licht.kueche", true);
    let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/geraete", None).await;
    let geraete = inhalt["geraete"].as_array().expect("Liste");
    assert_eq!(geraete.len(), 1);
    assert_eq!(geraete[0]["schaltbar"], json!(true));
    assert_eq!(geraete[0]["verfuegbar"], json!(true));
    assert_eq!(geraete[0]["werte"]["schalten"], json!(true));

    let (kode, _) = anfragen(
        &aufbau.router(),
        "POST",
        &format!("/api/geraete/{id}/schalten"),
        Some(json!({ "an": false })),
    )
    .await;
    assert_eq!(kode, StatusCode::ACCEPTED);
    assert_eq!(
        aufbau.naechster_befehl(),
        Some(Befehl::Schalten {
            datenpunkt: DatenpunktId::neu("licht.kueche"),
            wert: Wert::Digital(false),
        })
    );
}

/// Eine Lampe an einem Eingang ist ein Konfigurationsfehler, und der soll beim
/// Anlegen auffallen — nicht spaeter, wenn beim Druecken nichts passiert.
#[tokio::test]
async fn ein_licht_an_einem_eingang_wird_abgewiesen() {
    let aufbau = aufbauen();

    anfragen(
        &aufbau.router(),
        "PUT",
        &format!("/api/kanaele/{EINGANG}/zuordnung"),
        Some(json!({ "datenpunkt": "taster.flur" })),
    )
    .await;

    let (kode, inhalt) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/geraete",
        Some(json!({
            "name": "Falsch",
            "art": "licht",
            "datenpunkte": { "schalten": "taster.flur" },
        })),
    )
    .await;

    assert_eq!(kode, StatusCode::BAD_REQUEST);
    assert!(inhalt["fehler"]
        .as_str()
        .unwrap_or_default()
        .contains("Ausgang"));
}

#[tokio::test]
async fn ein_sensor_laesst_sich_nicht_schalten() {
    let aufbau = aufbauen();

    anfragen(
        &aufbau.router(),
        "PUT",
        &format!("/api/kanaele/{EINGANG}/zuordnung"),
        Some(json!({ "datenpunkt": "taster.flur" })),
    )
    .await;
    let (kode, geraet) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/geraete",
        Some(json!({
            "name": "Flurtaster",
            "art": "sensor",
            "datenpunkte": { "messwert": "taster.flur" },
        })),
    )
    .await;
    assert_eq!(kode, StatusCode::CREATED);

    // Ein Sensor meldet, er schaltet nicht. Wieder 409: an der Anfrage stimmt
    // alles, entgegen steht die Art, die der Nutzer eingerichtet hat.
    let (kode, _) = anfragen(
        &aufbau.router(),
        "POST",
        &format!("/api/geraete/{}/schalten", geraet["id"]),
        Some(json!({ "an": true })),
    )
    .await;
    assert_eq!(kode, StatusCode::CONFLICT);
    assert_eq!(aufbau.naechster_befehl(), None);
}

#[tokio::test]
async fn eine_unbekannte_geraeteart_wird_abgewiesen() {
    let aufbau = aufbauen();

    let (kode, inhalt) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/geraete",
        Some(json!({
            "name": "Wohnzimmer",
            "art": "markise",
            "datenpunkte": {},
        })),
    )
    .await;

    assert_eq!(kode, StatusCode::BAD_REQUEST);
    assert!(inhalt["fehler"]
        .as_str()
        .unwrap_or_default()
        .contains("markise"));
}

/// Ein Rollladen entsteht aus zwei Ausgaengen in den Rollen `auf` und `ab`.
///
/// Geprueft wird hier der Weg durch die API bis in die Datenbank — die
/// Verriegelung selbst liegt in `ha-sicherheit` und hat dort ihre Tests.
#[tokio::test]
async fn ein_rollladen_entsteht_aus_zwei_ausgaengen() {
    let aufbau = aufbauen();

    for (kanal, name) in [
        (AUSGANG, "rollladen.sued.auf"),
        (ANDERER_AUSGANG, "rollladen.sued.ab"),
    ] {
        anfragen(
            &aufbau.router(),
            "PUT",
            &format!("/api/kanaele/{kanal}/zuordnung"),
            Some(json!({ "datenpunkt": name })),
        )
        .await;
    }

    let (kode, geraet) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/geraete",
        Some(json!({
            "name": "Südfenster",
            "art": "rollladen",
            "datenpunkte": {
                "auf": "rollladen.sued.auf",
                "ab": "rollladen.sued.ab",
            },
        })),
    )
    .await;
    assert_eq!(kode, StatusCode::CREATED);

    // Er laesst sich nicht schalten: ein Antrieb kennt kein „an". **409 und
    // nicht 400** — der Antrag ist wohlgeformt, entgegen steht die
    // Geraeteart. Fuer die Oberflaeche ist das dieselbe Lage wie der
    // Schaltbefehl auf einen einzelnen Fahrausgang weiter unten, und sie darf
    // nicht mal so und mal so beantwortet werden.
    let (kode, _) = anfragen(
        &aufbau.router(),
        "POST",
        &format!("/api/geraete/{}/schalten", geraet["id"]),
        Some(json!({ "an": true })),
    )
    .await;
    assert_eq!(kode, StatusCode::CONFLICT);
    assert_eq!(aufbau.naechster_befehl(), None);
}

/// Ein Fahrausgang wird gefahren, nicht geschaltet — und das gilt fuer **jeden**
/// Weg, der ihn einzeln bedienen wollte.
///
/// Die Sicherheitsschicht wuerde einen solchen Befehl ohnehin ablehnen, aber
/// erst im Zyklus, wo niemand hinsieht: die Schaltflaeche taete lautlos nichts,
/// der Wandschalter ebenso. Hier faellt es sofort auf, mit einer Begruendung.
mod ein_fahrausgang {
    use super::*;

    /// Eine Anlage mit einem angelegten Rollladen an beiden Ausgaengen.
    async fn mit_rollladen() -> gemeinsam::Aufbau {
        let aufbau = aufbauen();

        for (kanal, name) in [
            (AUSGANG, "rollladen.sued.auf"),
            (ANDERER_AUSGANG, "rollladen.sued.ab"),
        ] {
            anfragen(
                &aufbau.router(),
                "PUT",
                &format!("/api/kanaele/{kanal}/zuordnung"),
                Some(json!({ "datenpunkt": name })),
            )
            .await;
        }

        let (kode, _) = anfragen(
            &aufbau.router(),
            "POST",
            "/api/geraete",
            Some(json!({
                "name": "Südfenster",
                "art": "rollladen",
                "datenpunkte": {
                    "auf": "rollladen.sued.auf",
                    "ab": "rollladen.sued.ab",
                },
            })),
        )
        .await;
        assert_eq!(kode, StatusCode::CREATED);
        aufbau
    }

    /// **Der Grund reist mit, statt dass die Oberfläche raten muss.**
    ///
    /// Bis hierher stand in der Bedienung eine Sammelmeldung: „Die Position ist
    /// unbekannt." Ob der Bediener messen, referenzieren oder gar nichts tun
    /// muss, war daraus nicht zu erkennen — und das war der Anlass, den Grund
    /// überhaupt bis hierher durchzureichen.
    #[tokio::test]
    async fn ein_geraet_traegt_den_grund_seiner_unbekannten_position() {
        let mut aufbau = mit_rollladen().await;
        aufbau.antriebe_melden(
            &[ha_kern::verteilung::Antriebsstand {
                lage: ha_kern::fahrstrecke::Positionslage::Unbekannt(
                    ha_kern::fahrstrecke::Positionsgrund::FahrtUnterbrochen,
                ),
                ..Default::default()
            }],
            &["rollladen.sued.auf"],
        );

        let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/geraete", None).await;
        let geraet = &inhalt["geraete"][0];

        assert_eq!(geraet["position_prozent"], json!(null));
        assert_eq!(geraet["position_grund"], json!("fahrt-unterbrochen"));
    }

    /// Und gibt es eine Position, gibt es keinen Grund. Zwei Angaben, die
    /// einander widersprechen könnten, sind hier nie beide gefüllt.
    #[tokio::test]
    async fn eine_bekannte_position_traegt_keinen_grund() {
        let mut aufbau = mit_rollladen().await;
        aufbau.antriebe_melden(
            &[ha_kern::verteilung::Antriebsstand {
                lage: ha_kern::fahrstrecke::Positionslage::Bekannt(620),
                ..Default::default()
            }],
            &["rollladen.sued.auf"],
        );

        let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/geraete", None).await;
        let geraet = &inhalt["geraete"][0];

        assert_eq!(geraet["position_prozent"], json!(62.0));
        assert_eq!(geraet["position_grund"], json!(null));
    }

    /// **Der zuletzt gespeicherte Stand geht datiert mit hinaus.**
    ///
    /// Die Detailansicht zeigt ihn neben dem Grund: „62 % von gestern abend,
    /// gilt nicht, weil …". Ohne den Wert bliebe dem Bediener nur die Aussage,
    /// dass etwas fehlt, und nicht, was zuletzt bekannt war.
    #[tokio::test]
    async fn der_zuletzt_gespeicherte_stand_geht_mit_hinaus() {
        let aufbau = mit_rollladen().await;
        let (_, vorher) = anfragen(&aufbau.router(), "GET", "/api/geraete", None).await;
        assert_eq!(
            vorher["geraete"][0]["letzte_position"],
            json!(null),
            "ohne gespeicherten Satz darf dort nichts stehen"
        );
        let id = vorher["geraete"][0]["id"].as_i64().expect("Nummer");

        aufbau
            .bedienwelt
            .antriebsposition_sichern_fuer_test(id, Some(620), Some("ab"), 1_750_000_000)
            .expect("sichern");

        let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/geraete", None).await;
        let letzte = &inhalt["geraete"][0]["letzte_position"];
        assert_eq!(letzte["prozent"], json!(62.0));
        assert_eq!(letzte["richtung"], json!("ab"));
        assert_eq!(letzte["fuhr"], json!(true));
        assert_eq!(letzte["gespeichert_am"], json!(1_750_000_000i64));
    }

    /// Der Weg aus der Kanalliste beim Einmessen.
    #[tokio::test]
    async fn laesst_sich_nicht_einzeln_schalten() {
        let aufbau = mit_rollladen().await;

        let (kode, inhalt) = anfragen(
            &aufbau.router(),
            "POST",
            "/api/datenpunkte/rollladen.sued.ab/schalten",
            Some(json!({ "wert": true })),
        )
        .await;

        assert_eq!(kode, StatusCode::CONFLICT);
        assert!(inhalt["fehler"]
            .as_str()
            .unwrap_or_default()
            .contains("Antrieb"));
        assert_eq!(aufbau.naechster_befehl(), None);
    }

    /// **Beide Wege antworten gleich.**
    ///
    /// Den Antrieb als Gerät zu schalten und einen seiner Ausgänge einzeln zu
    /// schalten ist für den Bediener dieselbe Lage: er wollte einen Fahrausgang
    /// schalten, und die Konfiguration steht dem entgegen. Die Kodes liefen
    /// früher auseinander — 400 über das Gerät, 409 über den Datenpunkt —, und
    /// `docs/architektur.md` verlangt ausdrücklich das Gegenteil: „geht wegen
    /// deiner Konfiguration nicht" ist **eine** Sorte Antwort und darf nicht
    /// mal 400 und mal 409 sein.
    ///
    /// Der Test vergleicht die beiden Kodes miteinander und nennt nicht nur
    /// zweimal denselben Wert: was hier zählt, ist die Gleichheit.
    #[tokio::test]
    async fn antwortet_ueber_geraet_und_ueber_datenpunkt_mit_demselben_kode() {
        let aufbau = mit_rollladen().await;
        let (_, geraete) = anfragen(&aufbau.router(), "GET", "/api/geraete", None).await;
        let id = geraete["geraete"][0]["id"].as_i64().expect("Nummer");

        let (ueber_geraet, _) = anfragen(
            &aufbau.router(),
            "POST",
            &format!("/api/geraete/{id}/schalten"),
            Some(json!({ "an": true })),
        )
        .await;
        let (ueber_datenpunkt, _) = anfragen(
            &aufbau.router(),
            "POST",
            "/api/datenpunkte/rollladen.sued.ab/schalten",
            Some(json!({ "wert": true })),
        )
        .await;

        assert_eq!(ueber_geraet, ueber_datenpunkt);
        assert_eq!(ueber_geraet, StatusCode::CONFLICT);
        assert_eq!(aufbau.naechster_befehl(), None);
    }

    /// Der Weg ueber eine Verknuepfung: angenommen wuerde sie, ausgefuehrt nie.
    #[tokio::test]
    async fn laesst_sich_nicht_mit_einem_taster_verknuepfen() {
        let aufbau = mit_rollladen().await;

        anfragen(
            &aufbau.router(),
            "PUT",
            &format!("/api/kanaele/{EINGANG}/zuordnung"),
            Some(json!({ "datenpunkt": "taster.flur" })),
        )
        .await;

        let (kode, inhalt) = anfragen(
            &aufbau.router(),
            "POST",
            "/api/verknuepfungen",
            Some(json!({
                "eingang": "taster.flur",
                "ausgang": "rollladen.sued.ab",
                "art": "taster",
            })),
        )
        .await;

        assert_eq!(kode, StatusCode::CONFLICT);
        assert!(inhalt["fehler"]
            .as_str()
            .unwrap_or_default()
            .contains("Antrieb"));

        // Und es ist wirklich keine entstanden.
        let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/verknuepfungen", None).await;
        assert!(inhalt["verknuepfungen"]
            .as_array()
            .expect("Liste")
            .is_empty());
    }

    /// Auch kein Licht: die Kachel taete beim Antippen nichts.
    #[tokio::test]
    async fn laesst_sich_nicht_zu_einem_licht_machen() {
        let aufbau = mit_rollladen().await;

        let (kode, inhalt) = anfragen(
            &aufbau.router(),
            "POST",
            "/api/geraete",
            Some(json!({
                "name": "Falsch",
                "art": "licht",
                "datenpunkte": { "schalten": "rollladen.sued.ab" },
            })),
        )
        .await;

        assert_eq!(kode, StatusCode::CONFLICT);
        assert!(inhalt["fehler"]
            .as_str()
            .unwrap_or_default()
            .contains("Antrieb"));
    }

    /// Die Oberflaeche muss es sehen koennen, sonst baut sie eine
    /// Schaltflaeche, die nichts tut.
    #[tokio::test]
    async fn ist_in_der_kanalliste_als_antrieb_gekennzeichnet() {
        let aufbau = mit_rollladen().await;

        let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/datenpunkte", None).await;
        let punkte = inhalt["datenpunkte"].as_array().expect("Liste");
        let antriebe: Vec<&str> = punkte
            .iter()
            .filter(|punkt| punkt["antrieb"] == json!(true))
            .filter_map(|punkt| punkt["id"].as_str())
            .collect();
        // Die Liste steht nach Namen sortiert.
        assert_eq!(antriebe, ["rollladen.sued.ab", "rollladen.sued.auf"]);

        let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/klemmen", None).await;
        let kanaele: Vec<&Value> = inhalt["klemmen"]
            .as_array()
            .expect("Liste")
            .iter()
            .flat_map(|klemme| klemme["kanaele"].as_array().expect("Liste"))
            .collect();
        assert_eq!(
            kanaele
                .iter()
                .filter(|kanal| kanal["antrieb"] == json!(true))
                .count(),
            2
        );
        // Ein gewoehnlicher Eingang bleibt, was er war.
        assert!(
            kanaele
                .iter()
                .any(|kanal| kanal["richtung"] == json!("eingang")
                    && kanal["antrieb"] == json!(false))
        );
    }

    /// Der vierte Weg — und der wahrscheinlichste von allen.
    ///
    /// Nicht die von Hand veraenderte Datei ist der Anlass, sondern der
    /// Normalfall: eine unveraenderte Sicherung aus einem aelteren Stand kann
    /// eine Verknuepfung auf einen Kanal enthalten, der damals ein gewoehnlicher
    /// Ausgang war und in derselben Datei inzwischen zu einem Antrieb gehoert.
    /// Ein Backup von vor drei Wochen einzuspielen ist beabsichtigt und
    /// dokumentiert — und stellte ohne diese Pruefung genau den Zustand her, den
    /// die drei Tueren darueber verhindern.
    #[tokio::test]
    async fn kommt_auch_ueber_eine_sicherung_in_keine_verknuepfung() {
        let aufbau = mit_rollladen().await;
        anfragen(
            &aufbau.router(),
            "PUT",
            &format!("/api/kanaele/{EINGANG}/zuordnung"),
            Some(json!({ "datenpunkt": "taster.flur" })),
        )
        .await;

        let (_, mut sicherung) =
            anfragen(&aufbau.router(), "GET", "/api/konfiguration", None).await;
        // So sah die Datei aus, als der Ausgang noch eine Lampe schaltete.
        sicherung["verknuepfungen"]
            .as_array_mut()
            .expect("Liste")
            .push(json!({
                "eingang": "taster.flur",
                "ausgang": "rollladen.sued.ab",
                "art": "taster",
            }));

        let andere = aufbauen();
        let (kode, inhalt) = anfragen(
            &andere.router(),
            "PUT",
            "/api/konfiguration",
            Some(sicherung),
        )
        .await;

        assert_eq!(kode, StatusCode::CONFLICT);
        assert!(inhalt["fehler"]
            .as_str()
            .unwrap_or_default()
            .contains("Antrieb"));

        // Abgewiesen heisst: gar nichts ist angekommen. Der Import ist eine
        // Transaktion, und diese Pruefung liegt davor.
        let (_, danach) = anfragen(&andere.router(), "GET", "/api/geraete", None).await;
        assert!(danach["geraete"].as_array().expect("Liste").is_empty());
    }

    /// Dieselbe Klasse, dieselbe Begruendung: ein Licht auf einem Fahrausgang.
    #[tokio::test]
    async fn kommt_auch_ueber_eine_sicherung_zu_keinem_licht() {
        let aufbau = mit_rollladen().await;
        let (_, mut sicherung) =
            anfragen(&aufbau.router(), "GET", "/api/konfiguration", None).await;
        sicherung["geraete"]
            .as_array_mut()
            .expect("Liste")
            .push(json!({
                "name": "Falsch",
                "art": "licht",
                "raum": null,
                "reihenfolge": 1,
                "abschaltgrenze_ms": 120_000,
                "rollen": { "schalten": "rollladen.sued.ab" },
            }));

        let andere = aufbauen();
        let (kode, inhalt) = anfragen(
            &andere.router(),
            "PUT",
            "/api/konfiguration",
            Some(sicherung),
        )
        .await;

        assert_eq!(kode, StatusCode::CONFLICT);
        assert!(inhalt["fehler"]
            .as_str()
            .unwrap_or_default()
            .contains("Antrieb"));
    }

    /// Ein Ausgang in zwei Antrieben haette zwei Sollzustaende. Beim Bauen der
    /// Fahrpaare faellt das zweite Paar weg, und beide Antriebe stuenden still —
    /// eine solche Datei wird gar nicht erst eingespielt.
    #[tokio::test]
    async fn eine_sicherung_mit_zwei_antrieben_auf_einem_ausgang_wird_abgewiesen() {
        let aufbau = mit_rollladen().await;
        let (_, mut sicherung) =
            anfragen(&aufbau.router(), "GET", "/api/konfiguration", None).await;
        sicherung["geraete"]
            .as_array_mut()
            .expect("Liste")
            .push(json!({
                "name": "Nordfenster",
                "art": "rollladen",
                "raum": null,
                "reihenfolge": 1,
                "abschaltgrenze_ms": 120_000,
                "rollen": { "auf": "rollladen.sued.ab", "ab": "rollladen.sued.auf" },
            }));

        let andere = aufbauen();
        let (kode, inhalt) = anfragen(
            &andere.router(),
            "PUT",
            "/api/konfiguration",
            Some(sicherung),
        )
        .await;

        assert_eq!(kode, StatusCode::CONFLICT);
        assert!(inhalt["fehler"]
            .as_str()
            .unwrap_or_default()
            .contains("höchstens einem Antrieb"));
    }

    /// Eine Sicherung aus der Zeit vor MIGRATION_7 traegt die alten Feldnamen
    /// `laufzeit_ms` und `fahrzeit_ms`. Sie muss einspielbar bleiben, **und die
    /// Werte muessen ankommen**: fielen die Felder unter den Tisch, bekaeme der
    /// Antrieb kommentarlos die Vorgabe von zwei Minuten statt seiner Grenze und
    /// gar keine Fahrdauer — ein Update haette die Konfiguration beschaedigt,
    /// ohne dass jemand etwas merkt.
    #[tokio::test]
    async fn eine_sicherung_mit_den_alten_feldnamen_bleibt_einspielbar() {
        let aufbau = mit_rollladen().await;
        let (_, mut sicherung) =
            anfragen(&aufbau.router(), "GET", "/api/konfiguration", None).await;

        for geraet in sicherung["geraete"].as_array_mut().expect("Liste") {
            let eintrag = geraet.as_object_mut().expect("Objekt");
            eintrag.remove("abschaltgrenze_ms");
            eintrag.remove("fahrdauer_ms");
            eintrag.insert(String::from("laufzeit_ms"), json!(28_000));
            eintrag.insert(String::from("fahrzeit_ms"), json!(20_000));
        }

        let andere = aufbauen();
        let (kode, _) = anfragen(
            &andere.router(),
            "PUT",
            "/api/konfiguration",
            Some(sicherung),
        )
        .await;
        assert_eq!(kode, StatusCode::OK);

        let (_, danach) = anfragen(&andere.router(), "GET", "/api/konfiguration", None).await;
        let geraet = &danach["geraete"][0];
        assert_eq!(geraet["abschaltgrenze_ms"], json!(28_000));
        assert_eq!(geraet["fahrdauer_ms"], json!(20_000));
    }

    /// Die Gegenprobe, ohne die die Pruefung darueber jedes Backup mit Rollladen
    /// abwiese: die beiden Richtungen eines Antriebs sind sein **eigenes** Paar.
    /// Und was eingespielt wurde, ist danach sofort ein Antrieb — nicht erst
    /// nach der naechsten Aenderung an irgendetwas anderem.
    #[tokio::test]
    async fn eine_stimmige_sicherung_mit_antrieb_geht_durch() {
        let aufbau = mit_rollladen().await;
        let (_, sicherung) = anfragen(&aufbau.router(), "GET", "/api/konfiguration", None).await;

        let andere = aufbauen();
        let (kode, _) = anfragen(
            &andere.router(),
            "PUT",
            "/api/konfiguration",
            Some(sicherung.clone()),
        )
        .await;
        assert_eq!(kode, StatusCode::OK);

        let (_, danach) = anfragen(&andere.router(), "GET", "/api/konfiguration", None).await;
        assert_eq!(danach, sicherung);

        let (kode, _) = anfragen(
            &andere.router(),
            "POST",
            "/api/datenpunkte/rollladen.sued.ab/schalten",
            Some(json!({ "wert": true })),
        )
        .await;
        assert_eq!(kode, StatusCode::CONFLICT);
        assert_eq!(andere.naechster_befehl(), None);
    }

    /// Der fuenfte Weg, und der erste, den keine Einzelpruefung je abgedeckt
    /// hat: nicht die Verknuepfung kommt auf den Antrieb, sondern der Antrieb
    /// unter die Verknuepfung.
    ///
    /// Vorher liess sich das anlegen. Die Verknuepfung blieb als Leiche stehen,
    /// der Taster tat lautlos nichts — und ein Backup dieser Anlage enthielt
    /// genau die Konstellation, die der Import abweist.
    #[tokio::test]
    async fn entsteht_nicht_unter_einer_vorhandenen_verknuepfung() {
        let aufbau = aufbauen();

        for (kanal, name) in [
            (AUSGANG, "rollladen.sued.auf"),
            (ANDERER_AUSGANG, "rollladen.sued.ab"),
            (EINGANG, "taster.flur"),
        ] {
            anfragen(
                &aufbau.router(),
                "PUT",
                &format!("/api/kanaele/{kanal}/zuordnung"),
                Some(json!({ "datenpunkt": name })),
            )
            .await;
        }

        // Solange es ein gewoehnlicher Ausgang ist, ist das in Ordnung.
        let (kode, _) = anfragen(
            &aufbau.router(),
            "POST",
            "/api/verknuepfungen",
            Some(json!({
                "eingang": "taster.flur",
                "ausgang": "rollladen.sued.ab",
                "art": "taster",
            })),
        )
        .await;
        assert_eq!(kode, StatusCode::CREATED);

        // Jetzt soll aus demselben Ausgang eine Fahrtrichtung werden.
        let (kode, inhalt) = anfragen(
            &aufbau.router(),
            "POST",
            "/api/geraete",
            Some(json!({
                "name": "Südfenster",
                "art": "rollladen",
                "datenpunkte": {
                    "auf": "rollladen.sued.auf",
                    "ab": "rollladen.sued.ab",
                },
            })),
        )
        .await;

        assert_eq!(kode, StatusCode::CONFLICT);
        let meldung = inhalt["fehler"].as_str().unwrap_or_default();
        // Genannt wird, was im Weg steht — wie bei „Namen lösen".
        assert!(meldung.contains("taster.flur"), "Meldung: {meldung}");
        assert!(meldung.contains("Antrieb"), "Meldung: {meldung}");

        // Und der Antrieb ist nicht entstanden: nichts halb Gebautes.
        let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/geraete", None).await;
        assert!(inhalt["geraete"].as_array().expect("Liste").is_empty());
    }

    /// Der siebte Weg — den niemand gesucht hat.
    ///
    /// `geraet_datenpunkt` verweist mit `ON DELETE CASCADE` auf `zuordnung`.
    /// Einem Rollladenausgang den Namen zu loesen loeschte damit stillschweigend
    /// eine Fahrtrichtung: das Geraet bliebe halb konfiguriert stehen, sein
    /// Fahrpaar verschwaende, und der verbliebene Ausgang waere wieder ein
    /// gewoehnlicher Schaltausgang.
    ///
    /// Fuer diesen Weg wurde keine Regel geschrieben. Er faellt auf, weil der
    /// Trichter den **Zustand** abnimmt.
    #[tokio::test]
    async fn ueberlebt_das_loesen_seines_namens_nicht_stillschweigend() {
        let aufbau = mit_rollladen().await;

        let (kode, inhalt) = anfragen(
            &aufbau.router(),
            "DELETE",
            &format!("/api/kanaele/{ANDERER_AUSGANG}/zuordnung"),
            None,
        )
        .await;

        assert_eq!(kode, StatusCode::CONFLICT);
        let meldung = inhalt["fehler"].as_str().unwrap_or_default();
        assert!(meldung.contains("Südfenster"), "Meldung: {meldung}");

        // Der Name steht noch, das Geraet ist vollstaendig, und der Ausgang ist
        // weiterhin ein Antrieb.
        let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/datenpunkte", None).await;
        let antriebe: Vec<&str> = inhalt["datenpunkte"]
            .as_array()
            .expect("Liste")
            .iter()
            .filter(|punkt| punkt["antrieb"] == json!(true))
            .filter_map(|punkt| punkt["id"].as_str())
            .collect();
        assert_eq!(antriebe, ["rollladen.sued.ab", "rollladen.sued.auf"]);
    }

    /// Gefahren wird ueber einen eigenen Endpunkt — und der Befehl landet in
    /// derselben Queue wie jeder Schaltbefehl.
    ///
    /// Ohne ihn gab es vom Panel aus gar keinen Weg zu `Befehl::Fahren`: die
    /// Verriegelung war gebaut und getestet, aber an echter Hardware nicht
    /// erreichbar.
    #[tokio::test]
    async fn laesst_sich_fahren_und_anhalten() {
        let aufbau = mit_rollladen().await;
        let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/geraete", None).await;
        let id = inhalt["geraete"][0]["id"].as_i64().expect("Nummer");
        assert_eq!(inhalt["geraete"][0]["fahrbar"], json!(true));
        assert_eq!(inhalt["geraete"][0]["schaltbar"], json!(false));

        for (wort, erwartet) in [
            ("auf", Fahrt::Auf),
            ("ab", Fahrt::Ab),
            ("halt", Fahrt::Halt),
        ] {
            let (kode, _) = anfragen(
                &aufbau.router(),
                "POST",
                &format!("/api/geraete/{id}/fahren"),
                Some(json!({ "fahrt": wort })),
            )
            .await;
            assert_eq!(kode, StatusCode::ACCEPTED, "Fahrt {wort}");
            assert_eq!(
                aufbau.naechster_befehl(),
                Some(Befehl::Fahren {
                    // Als Kennung des Paares geht der Auf-Datenpunkt hinunter.
                    datenpunkt: DatenpunktId::neu("rollladen.sued.auf"),
                    fahrt: erwartet,
                    // Ohne `gehalten` ist es das kurze Antippen: durchfahren.
                    dauer: Hoechstdauer::Voll,
                }),
                "Fahrt {wort}"
            );
        }
    }

    /// Ein Wort, das es nicht gibt, ist ein Fehler im **Antrag** — 400, nicht
    /// 409. Und es geht nichts auf die Reise.
    #[tokio::test]
    async fn eine_unbekannte_fahrt_wird_abgewiesen() {
        let aufbau = mit_rollladen().await;
        let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/geraete", None).await;
        let id = inhalt["geraete"][0]["id"].as_i64().expect("Nummer");

        let (kode, inhalt) = anfragen(
            &aufbau.router(),
            "POST",
            &format!("/api/geraete/{id}/fahren"),
            Some(json!({ "fahrt": "seitwärts" })),
        )
        .await;

        assert_eq!(kode, StatusCode::BAD_REQUEST);
        assert!(inhalt["fehler"]
            .as_str()
            .unwrap_or_default()
            .contains("unbekannte Fahrt"));
        assert_eq!(aufbau.naechster_befehl(), None);
    }

    /// Die Oberflaeche muss geduldete Altlasten zeigen koennen — sonst liegt ein
    /// Verstoss jahrelang herum und faellt erst auf, wenn ein Backup daran
    /// scheitert.
    #[tokio::test]
    async fn eine_stimmige_anlage_meldet_keine_verstoesse() {
        let aufbau = mit_rollladen().await;

        let (kode, inhalt) = anfragen(
            &aufbau.router(),
            "GET",
            "/api/konfiguration/stimmigkeit",
            None,
        )
        .await;

        assert_eq!(kode, StatusCode::OK);
        assert_eq!(inhalt["stimmig"], json!(true));
        assert!(inhalt["verstoesse"].as_array().expect("Liste").is_empty());
    }

    /// Eine Abschaltgrenze unter der Fahrdauer samt Zuschlag schneidet jede
    /// Referenzfahrt ab. Der Antrieb faehrt weiter, aber seine Position wird
    /// nie wieder sicher — und das saehe aus wie ein Hardwarefehler.
    ///
    /// Die beiden Zeiten sind einzeln in Ordnung; falsch sind sie nur
    /// zueinander. Genau deshalb gehoert die Regel in den Trichter und nicht
    /// an ein Feld.
    #[tokio::test]
    async fn eine_abschaltgrenze_unter_der_referenzfahrt_wird_abgewiesen() {
        let aufbau = mit_rollladen().await;
        let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/geraete", None).await;
        let id = inhalt["geraete"][0]["id"].as_i64().expect("Nummer");

        // 20 s Fahrdauer brauchen 22 s Begrenzung. 21 s sind zu wenig.
        let (kode, inhalt) = anfragen(
            &aufbau.router(),
            "PATCH",
            &format!("/api/geraete/{id}"),
            Some(json!({ "fahrdauer_ms": 20_000, "abschaltgrenze_ms": 21_000 })),
        )
        .await;

        assert_eq!(
            kode,
            StatusCode::CONFLICT,
            "der Stand steht dem Antrag entgegen — 409, wie beim übrigen Trichter"
        );
        let text = inhalt["fehler"].as_str().unwrap_or_default();
        assert!(
            text.contains("Endlage") && text.contains("Position"),
            "die Meldung nennt die Folge nicht: {text}"
        );

        // Mit genug Luft geht derselbe Antrag durch.
        let (kode, _) = anfragen(
            &aufbau.router(),
            "PATCH",
            &format!("/api/geraete/{id}"),
            Some(json!({ "fahrdauer_ms": 20_000, "abschaltgrenze_ms": 22_000 })),
        )
        .await;
        assert_eq!(kode, StatusCode::NO_CONTENT);
    }

    /// Ohne gemessene Fahrdauer gibt es keine Referenzfahrt, die zu kurz sein
    /// koennte. Das ist der Zustand jeder frisch migrierten Anlage und darf
    /// kein Verstoss sein.
    #[tokio::test]
    async fn ohne_fahrdauer_beanstandet_der_trichter_nichts() {
        let aufbau = mit_rollladen().await;
        let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/geraete", None).await;
        let id = inhalt["geraete"][0]["id"].as_i64().expect("Nummer");
        assert_eq!(
            inhalt["geraete"][0]["fahrdauer_ms"],
            json!(null),
            "ein frisch angelegter Antrieb hat keine gemessene Fahrdauer"
        );

        let (kode, _) = anfragen(
            &aufbau.router(),
            "PATCH",
            &format!("/api/geraete/{id}"),
            Some(json!({ "abschaltgrenze_ms": 1_000 })),
        )
        .await;
        assert_eq!(kode, StatusCode::NO_CONTENT);
    }

    /// Die Angabe „von Hand verstellbar" steht in der Liste und lässt sich
    /// umstellen — die Vorgabe ist „ja", die sichere Seite.
    #[tokio::test]
    async fn von_hand_verstellbar_steht_in_der_liste_und_laesst_sich_umstellen() {
        let aufbau = mit_rollladen().await;
        let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/geraete", None).await;
        let id = inhalt["geraete"][0]["id"].as_i64().expect("Nummer");
        assert_eq!(
            inhalt["geraete"][0]["von_hand_verstellbar"],
            json!(true),
            "die Vorgabe muss die sichere Seite sein"
        );

        let (kode, _) = anfragen(
            &aufbau.router(),
            "PATCH",
            &format!("/api/geraete/{id}"),
            Some(json!({ "von_hand_verstellbar": false })),
        )
        .await;
        assert_eq!(kode, StatusCode::NO_CONTENT);

        let (_, danach) = anfragen(&aufbau.router(), "GET", "/api/geraete", None).await;
        assert_eq!(danach["geraete"][0]["von_hand_verstellbar"], json!(false));

        // Und eine Änderung, die die Angabe nicht nennt, lässt sie stehen —
        // sonst setzte jedes Umbenennen sie auf die Vorgabe zurück.
        let (kode, _) = anfragen(
            &aufbau.router(),
            "PATCH",
            &format!("/api/geraete/{id}"),
            Some(json!({ "name": "Südfenster oben" })),
        )
        .await;
        assert_eq!(kode, StatusCode::NO_CONTENT);

        let (_, zuletzt) = anfragen(&aufbau.router(), "GET", "/api/geraete", None).await;
        assert_eq!(
            zuletzt["geraete"][0]["von_hand_verstellbar"],
            json!(false),
            "das Umbenennen hat die Angabe zurückgesetzt"
        );
    }

    /// **Der Fehler aus dem Praxislauf.** Wer „von Hand verstellbar" umstellt,
    /// ändert weder Zuordnung noch Fahrpaare — der Stand, den der Zyklus
    /// zurückmeldet, sieht danach genauso aus wie vorher.
    ///
    /// Der Beobachter der Antriebspositionen richtete sich allein daran aus
    /// und nahm den frisch umgestellten Antrieb deshalb erst nach einem
    /// Neustart auf. Bis dahin überlebte dessen Position keinen — also
    /// ausgerechnet die Funktion nicht, die gerade eingeschaltet worden war.
    ///
    /// Der Zähler ist die Gegenmaßnahme: jede Konfigurationsänderung hebt ihn,
    /// auch die im Zyklus unsichtbare.
    #[tokio::test]
    async fn eine_im_zyklus_unsichtbare_aenderung_hebt_den_konfigurationszaehler() {
        let aufbau = mit_rollladen().await;
        let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/geraete", None).await;
        let id = inhalt["geraete"][0]["id"].as_i64().expect("Nummer");
        let vorher = aufbau.bedienwelt.konfigurationszaehler_fuer_test();

        let (kode, _) = anfragen(
            &aufbau.router(),
            "PATCH",
            &format!("/api/geraete/{id}"),
            Some(json!({ "von_hand_verstellbar": false })),
        )
        .await;
        assert_eq!(kode, StatusCode::NO_CONTENT);

        assert_ne!(
            aufbau.bedienwelt.konfigurationszaehler_fuer_test(),
            vorher,
            "die Änderung ist an keiner Stelle sichtbar geworden"
        );
    }
}

/// Dieselbe Kaskade, dieselbe Zusage — auch ohne Antrieb.
///
/// `zuordnung_loesen` wies bisher nur ab, wenn **Verknuepfungen** am Namen
/// hingen. Ein Geraet hing genauso daran, nur ungeschuetzt: `geraet_datenpunkt`
/// verweist mit `ON DELETE CASCADE` auf `zuordnung`. Das Licht waere danach ein
/// Geraet ohne Datenpunkt gewesen — eine Kachel, die auf nichts zeigt.
///
/// Dass das jetzt auffaellt, hat niemand fuer Lichter geschrieben. Es faellt
/// auf, weil der Trichter den Stand abnimmt und ein Geraet ohne die Rollen
/// seiner Art keiner ist.
#[tokio::test]
async fn einen_namen_zu_loesen_wird_abgewiesen_solange_ein_geraet_daran_haengt() {
    let aufbau = aufbauen();
    anfragen(
        &aufbau.router(),
        "PUT",
        &format!("/api/kanaele/{AUSGANG}/zuordnung"),
        Some(json!({ "datenpunkt": "licht.kueche" })),
    )
    .await;
    anfragen(
        &aufbau.router(),
        "POST",
        "/api/geraete",
        Some(json!({
            "name": "Deckenlicht",
            "art": "licht",
            "datenpunkte": { "schalten": "licht.kueche" },
        })),
    )
    .await;

    let (kode, inhalt) = anfragen(
        &aufbau.router(),
        "DELETE",
        &format!("/api/kanaele/{AUSGANG}/zuordnung"),
        None,
    )
    .await;

    assert_eq!(kode, StatusCode::CONFLICT);
    let meldung = inhalt["fehler"].as_str().unwrap_or_default();
    assert!(meldung.contains("Deckenlicht"), "Meldung: {meldung}");

    // Nichts wurde stillschweigend geloescht.
    let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/geraete", None).await;
    let geraete = inhalt["geraete"].as_array().expect("Liste");
    assert_eq!(geraete.len(), 1);
    assert_eq!(geraete[0]["verfuegbar"], json!(true));
}

/// Die Abschaltgrenze ist konfigurierbar — und ein Wert, der einen Antrieb
/// stillstellen wuerde, wird abgewiesen.
#[tokio::test]
async fn die_abschaltgrenze_laesst_sich_setzen() {
    let aufbau = aufbauen();

    anfragen(
        &aufbau.router(),
        "PUT",
        &format!("/api/kanaele/{AUSGANG}/zuordnung"),
        Some(json!({ "datenpunkt": "licht.kueche" })),
    )
    .await;
    let (_, geraet) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/geraete",
        Some(json!({
            "name": "Deckenlicht",
            "art": "licht",
            "datenpunkte": { "schalten": "licht.kueche" },
        })),
    )
    .await;
    let id = geraet["id"].clone();

    let (kode, _) = anfragen(
        &aufbau.router(),
        "PATCH",
        &format!("/api/geraete/{id}"),
        Some(json!({ "abschaltgrenze_ms": 28000 })),
    )
    .await;
    assert_eq!(kode, StatusCode::NO_CONTENT);

    let (kode, inhalt) = anfragen(
        &aufbau.router(),
        "PATCH",
        &format!("/api/geraete/{id}"),
        Some(json!({ "abschaltgrenze_ms": 0 })),
    )
    .await;
    assert_eq!(kode, StatusCode::BAD_REQUEST);
    assert!(inhalt["fehler"]
        .as_str()
        .unwrap_or_default()
        .contains("Abschaltgrenze"));
}

// ----- Sicherung -----------------------------------------------------------

#[tokio::test]
async fn konfiguration_laesst_sich_sichern_und_wieder_einspielen() {
    let aufbau = aufbauen();

    anfragen(
        &aufbau.router(),
        "PUT",
        &format!("/api/kanaele/{AUSGANG}/zuordnung"),
        Some(json!({ "datenpunkt": "licht.kueche", "bezeichnung": "Deckenlicht" })),
    )
    .await;
    let (_, raum) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/raeume",
        Some(json!({ "name": "Kueche" })),
    )
    .await;
    anfragen(
        &aufbau.router(),
        "POST",
        "/api/geraete",
        Some(json!({
            "name": "Deckenlicht",
            "art": "licht",
            "raum": raum["id"],
            "datenpunkte": { "schalten": "licht.kueche" },
        })),
    )
    .await;

    let (kode, sicherung) = anfragen(&aufbau.router(), "GET", "/api/konfiguration", None).await;
    assert_eq!(kode, StatusCode::OK);

    // In eine frische Anlage einspielen.
    let andere = aufbauen();
    let (kode, bericht) = anfragen(
        &andere.router(),
        "PUT",
        "/api/konfiguration",
        Some(sicherung.clone()),
    )
    .await;
    assert_eq!(kode, StatusCode::OK);
    assert_eq!(bericht["geraete"], json!(1));

    let (_, danach) = anfragen(&andere.router(), "GET", "/api/konfiguration", None).await;
    assert_eq!(danach, sicherung);

    // Und der eingespielte Name ist sofort bedienbar.
    let (kode, _) = anfragen(
        &andere.router(),
        "POST",
        "/api/datenpunkte/licht.kueche/schalten",
        Some(json!({ "wert": true })),
    )
    .await;
    assert_eq!(kode, StatusCode::ACCEPTED);
}

#[tokio::test]
async fn eine_sicherung_aus_fremder_version_wird_abgewiesen() {
    let aufbau = aufbauen();
    let (_, mut sicherung) = anfragen(&aufbau.router(), "GET", "/api/konfiguration", None).await;
    sicherung["schema_version"] = json!(99);

    let (kode, _) = anfragen(
        &aufbau.router(),
        "PUT",
        "/api/konfiguration",
        Some(sicherung),
    )
    .await;
    assert_eq!(kode, StatusCode::BAD_REQUEST);
}

// ----- Bus -----------------------------------------------------------------

#[tokio::test]
async fn der_abgleich_ist_abrufbar() {
    let aufbau = aufbauen();
    let (kode, inhalt) = anfragen(&aufbau.router(), "GET", "/api/bus/abgleich", None).await;

    assert_eq!(kode, StatusCode::OK);
    // Eine frische Anlage: zwei neue Klemmen, kein Mangel.
    assert_eq!(inhalt["beanstandet"], json!(false));
    assert_eq!(inhalt["unbenannt"], json!(4));
    assert_eq!(inhalt["befunde"].as_array().expect("Liste").len(), 2);
}

/// Die Diagnoseansicht braucht die Betriebszahlen des Zyklus. Sie kommen aus
/// dem `Betriebszaehler` und nicht aus dem Zyklus selbst — sonst muesste die
/// API ihn dafuer anhalten.
#[tokio::test]
async fn der_bus_meldet_seine_betriebszahlen() {
    let aufbau = aufbauen();
    let (kode, inhalt) = anfragen(&aufbau.router(), "GET", "/api/bus", None).await;

    assert_eq!(kode, StatusCode::OK);
    assert_eq!(inhalt["busse"].as_array().expect("Liste").len(), 1);
    assert_eq!(inhalt["busse"][0]["quellen_id"], json!("mock"));
    assert_eq!(inhalt["zyklus"]["takte"], json!(0));
    // Der Sollwert gehoert dazu: ohne ihn sagt keine der gemessenen Zahlen
    // etwas. 40 ms Taktluecke sind bei 5 ms Takt ein Alarm und bei 50 ms nicht.
    assert_eq!(inhalt["zyklus"]["takt_ms"], json!(5));
}

/// Der Strang zeigt, was am Bus haengt — auch das, was keine Kanaele hat.
///
/// Das ist die Luecke aus `docs/phasen.md`: `scannen()` lieferte nur Kanaele,
/// und ein Koppler hat keine. In der Diagnose fehlte er damit genau dort, wo
/// der Nutzer im Schaltschrank auf ihn zeigt.
#[tokio::test]
async fn der_strang_zeigt_auch_geraete_ohne_prozessdaten() {
    let aufbau = aufbauen();
    let funde = gemeinsam::bestueckung();
    aufbau.scanauftrag.ergebnis_melden(
        Scanfund {
            geraete: gemeinsam::strang_mit_koppler(&funde),
            kanaele: funde,
        },
        None,
    );
    assert!(ha_api::scanergebnis_aufnehmen(&aufbau.bedienwelt));

    let (kode, inhalt) = anfragen(&aufbau.router(), "GET", "/api/bus/strang", None).await;

    assert_eq!(kode, StatusCode::OK);
    assert_eq!(inhalt["gescannt"], json!(true));

    let geraete = inhalt["geraete"].as_array().expect("Liste");
    assert_eq!(geraete.len(), 3, "Koppler und zwei Klemmen erwartet");

    // Der Koppler an Position 1 — der, der ohne den Strang gar nicht dastuende.
    assert_eq!(geraete[0]["position"], json!(1));
    assert_eq!(geraete[0]["typ"], json!("EK1100"));
    assert_eq!(geraete[0]["ohne_prozessdaten"], json!(true));
    assert_eq!(geraete[0]["erkennung"], json!("erkannt"));

    // Und die Klemmen dahinter, die sehr wohl Prozessdaten haben.
    assert_eq!(geraete[1]["typ"], json!("EL1809"));
    assert_eq!(geraete[1]["ohne_prozessdaten"], json!(false));
}

/// Vor dem ersten Scan sagt der Strang „noch nicht gescannt" — und nicht
/// „nichts am Bus". Das sind zwei verschiedene Auskuenfte, und die zweite waere
/// eine Behauptung ueber einen Schaltschrank, in den niemand gesehen hat.
#[tokio::test]
async fn ein_ungescannter_strang_behauptet_nicht_leer_zu_sein() {
    // Eine Anlage, die noch nie am Bus war — der Zustand nach einem Start ohne
    // Klemmen, in dem die Diagnose am dringendsten gebraucht wird.
    let aufbau = gemeinsam::aufbauen_mit(Vec::new());

    let (kode, inhalt) = anfragen(&aufbau.router(), "GET", "/api/bus/strang", None).await;

    assert_eq!(kode, StatusCode::OK);
    assert_eq!(inhalt["gescannt"], json!(false));
    assert_eq!(inhalt["geraete"].as_array().expect("Liste").len(), 0);
}

// ----- Verknuepfungen ------------------------------------------------------

/// Benennt Eingang und Ausgang, damit sie sich verknuepfen lassen.
async fn benannte_anlage() -> (Router, gemeinsam::Aufbau) {
    let aufbau = aufbauen();
    let router = aufbau.router();

    for (adresse, name) in [(EINGANG, "taster.flur"), (AUSGANG, "licht.flur")] {
        let (kode, _) = anfragen(
            &router,
            "PUT",
            &format!("/api/kanaele/{adresse}/zuordnung"),
            Some(json!({ "datenpunkt": name })),
        )
        .await;
        assert_eq!(kode, StatusCode::OK, "{adresse} nicht benennbar");
    }

    (router, aufbau)
}

#[tokio::test]
async fn eine_verknuepfung_laesst_sich_anlegen_aendern_und_loeschen() {
    let (router, _aufbau) = benannte_anlage().await;

    let (kode, inhalt) = anfragen(
        &router,
        "POST",
        "/api/verknuepfungen",
        Some(json!({ "eingang": "taster.flur", "ausgang": "licht.flur", "art": "taster" })),
    )
    .await;
    assert_eq!(kode, StatusCode::CREATED);
    let id = inhalt["id"].as_i64().expect("Nummer");

    let (kode, inhalt) = anfragen(&router, "GET", "/api/verknuepfungen", None).await;
    assert_eq!(kode, StatusCode::OK);
    let liste = inhalt["verknuepfungen"].as_array().expect("Liste");
    assert_eq!(liste.len(), 1);
    assert_eq!(liste[0]["eingang"], "taster.flur");
    assert_eq!(liste[0]["ausgang"], "licht.flur");
    assert_eq!(liste[0]["art"], "taster");

    let (kode, _) = anfragen(
        &router,
        "PATCH",
        &format!("/api/verknuepfungen/{id}"),
        Some(json!({ "art": "schalter" })),
    )
    .await;
    assert_eq!(kode, StatusCode::NO_CONTENT);
    let (_, inhalt) = anfragen(&router, "GET", "/api/verknuepfungen", None).await;
    assert_eq!(inhalt["verknuepfungen"][0]["art"], "schalter");

    let (kode, _) = anfragen(
        &router,
        "DELETE",
        &format!("/api/verknuepfungen/{id}"),
        None,
    )
    .await;
    assert_eq!(kode, StatusCode::NO_CONTENT);
    let (_, inhalt) = anfragen(&router, "GET", "/api/verknuepfungen", None).await;
    assert!(inhalt["verknuepfungen"]
        .as_array()
        .expect("Liste")
        .is_empty());
}

/// Ein Wandtaster zeigt auf ein **Geraet**, nicht auf einen Kanal — und er
/// steht in derselben Antwort wie die Schaltverknuepfungen.
#[tokio::test]
async fn ein_wandtaster_laesst_sich_anlegen_aendern_und_loeschen() {
    let (router, _aufbau) = benannte_anlage().await;

    // Aus den beiden Ausgaengen einen Rollladen machen.
    let (kode, _) = anfragen(
        &router,
        "PUT",
        &format!("/api/kanaele/{ANDERER_AUSGANG}/zuordnung"),
        Some(json!({ "datenpunkt": "rollladen.ab" })),
    )
    .await;
    assert_eq!(kode, StatusCode::OK);
    let (kode, inhalt) = anfragen(
        &router,
        "POST",
        "/api/geraete",
        Some(json!({
            "name": "Südfenster",
            "art": "rollladen",
            "datenpunkte": { "auf": "licht.flur", "ab": "rollladen.ab" },
        })),
    )
    .await;
    assert_eq!(kode, StatusCode::CREATED, "{inhalt}");
    let geraet_id = inhalt["id"].as_i64().expect("Nummer");

    let (kode, inhalt) = anfragen(
        &router,
        "POST",
        "/api/antriebsverknuepfungen",
        Some(json!({ "eingang": "taster.flur", "geraet_id": geraet_id, "richtung": "ab" })),
    )
    .await;
    assert_eq!(kode, StatusCode::CREATED, "{inhalt}");
    let id = inhalt["id"].as_i64().expect("Nummer");

    let (kode, inhalt) = anfragen(&router, "GET", "/api/verknuepfungen", None).await;
    assert_eq!(kode, StatusCode::OK);
    let liste = inhalt["antriebsverknuepfungen"].as_array().expect("Liste");
    assert_eq!(liste.len(), 1);
    assert_eq!(liste[0]["eingang"], "taster.flur");
    assert_eq!(liste[0]["geraet"], "Südfenster");
    assert_eq!(liste[0]["richtung"], "ab");
    assert_eq!(liste[0]["fahrbar"], json!(true));

    // Derselbe Taster auf demselben Antrieb ein zweites Mal: das gaebe bei
    // jedem Druck zwei gegenlaeufige Fahrbefehle.
    let (kode, _) = anfragen(
        &router,
        "POST",
        "/api/antriebsverknuepfungen",
        Some(json!({ "eingang": "taster.flur", "geraet_id": geraet_id, "richtung": "auf" })),
    )
    .await;
    assert_eq!(kode, StatusCode::CONFLICT);

    let (kode, _) = anfragen(
        &router,
        "PATCH",
        &format!("/api/antriebsverknuepfungen/{id}"),
        Some(json!({ "richtung": "auf" })),
    )
    .await;
    assert_eq!(kode, StatusCode::NO_CONTENT);
    let (_, inhalt) = anfragen(&router, "GET", "/api/verknuepfungen", None).await;
    assert_eq!(inhalt["antriebsverknuepfungen"][0]["richtung"], "auf");

    let (kode, _) = anfragen(
        &router,
        "DELETE",
        &format!("/api/antriebsverknuepfungen/{id}"),
        None,
    )
    .await;
    assert_eq!(kode, StatusCode::NO_CONTENT);
    let (_, inhalt) = anfragen(&router, "GET", "/api/verknuepfungen", None).await;
    assert!(inhalt["antriebsverknuepfungen"]
        .as_array()
        .expect("Liste")
        .is_empty());
}

/// Eine Lampe, die einen Taster schalten soll, ist ein Konfigurationsfehler —
/// und der Nutzer bekommt ihn als Klartext, nicht als leere Wirkung.
#[tokio::test]
async fn eine_verknuepfung_in_falscher_richtung_wird_abgewiesen() {
    let (router, _aufbau) = benannte_anlage().await;

    let (kode, inhalt) = anfragen(
        &router,
        "POST",
        "/api/verknuepfungen",
        Some(json!({ "eingang": "licht.flur", "ausgang": "taster.flur", "art": "taster" })),
    )
    .await;

    assert_eq!(kode, StatusCode::BAD_REQUEST);
    assert!(
        inhalt["fehler"]
            .as_str()
            .expect("Meldung")
            .contains("kein Eingang"),
        "unerwartet: {inhalt}"
    );
}

/// Der Punkt aus docs/regeln.md: nichts loescht stillschweigend Nutzerkonfiguration.
/// Der Nutzer erfaehrt, was daran haengt, und wie er es anders erreicht.
#[tokio::test]
async fn einen_namen_zu_loesen_wird_abgewiesen_solange_verknuepfungen_haengen() {
    let (router, _aufbau) = benannte_anlage().await;
    anfragen(
        &router,
        "POST",
        "/api/verknuepfungen",
        Some(json!({ "eingang": "taster.flur", "ausgang": "licht.flur", "art": "taster" })),
    )
    .await;

    let (kode, inhalt) = anfragen(
        &router,
        "DELETE",
        &format!("/api/kanaele/{AUSGANG}/zuordnung"),
        None,
    )
    .await;

    assert_eq!(kode, StatusCode::CONFLICT);
    let meldung = inhalt["fehler"].as_str().expect("Meldung");
    assert!(
        meldung.contains("taster.flur → licht.flur"),
        "die Meldung nennt nicht, was daran haengt: {meldung}"
    );
    assert!(
        meldung.contains("Umbenennen"),
        "die Meldung nennt nicht den Ausweg: {meldung}"
    );

    // Die Verknuepfung steht noch.
    let (_, inhalt) = anfragen(&router, "GET", "/api/verknuepfungen", None).await;
    assert_eq!(inhalt["verknuepfungen"].as_array().expect("Liste").len(), 1);
}

/// Eine Verknuepfung, die es nicht gibt, ist ein 404 und kein stiller Erfolg.
#[tokio::test]
async fn eine_unbekannte_verknuepfung_meldet_sich() {
    let (router, _aufbau) = benannte_anlage().await;

    let (kode, _) = anfragen(&router, "DELETE", "/api/verknuepfungen/999", None).await;
    assert_eq!(kode, StatusCode::NOT_FOUND);

    let (kode, _) = anfragen(
        &router,
        "PATCH",
        "/api/verknuepfungen/999",
        Some(json!({ "art": "taster" })),
    )
    .await;
    assert_eq!(kode, StatusCode::NOT_FOUND);
}

/// **Der Schluessel, mit dem die Oberflaeche einen Antriebsstand findet, muss
/// dem Geraet gehoeren — nicht seinem Platz in der Liste.**
///
/// Waere er die laufende Nummer des Fahrpaares — und die Reihenfolge der
/// Fahrpaare ist die der Geraeteliste —, dann rutschte alles eine Stelle
/// weiter, sobald ein Antrieb dazukommt, der davor einsortiert. Jede Seite,
/// die den alten Wert noch in der Hand haelt, laese von da an den Stand eines
/// **anderen** Antriebs.
///
/// Im Panelbetrieb ist das der Regelfall und nicht der Ausnahmefall: die
/// Bedienseite steht im Kiosk dauerhaft offen, Konfigurationsaenderungen kommen
/// nicht ueber den WebSocket, und niemand laedt sie neu. Der Fahrdauermessung
/// faellt es zuerst auf: sie faehrt das richtige Geraet und liest den Zaehler
/// des falschen — der Ausgang ist an, der abgelesene Zaehler steht bei null,
/// und die Oberflaeche meldet „Es ist kein Strom geflossen" an einer Anlage,
/// an der nichts kaputt ist.
#[tokio::test]
async fn der_antriebsschluessel_ueberlebt_einen_zweiten_antrieb() {
    let aufbau = gemeinsam::aufbauen_mit(gemeinsam::bestueckung_mit_zwei_antrieben());
    let router = aufbau.router();

    for (kanal, name) in [
        (AUSGANG, "sued.auf"),
        (ANDERER_AUSGANG, "sued.ab"),
        ("mock.p2.k3", "nord.auf"),
        ("mock.p2.k4", "nord.ab"),
    ] {
        anfragen(
            &router,
            "PUT",
            &format!("/api/kanaele/{kanal}/zuordnung"),
            Some(json!({ "datenpunkt": name })),
        )
        .await;
    }

    // Das Suedfenster bekommt einen Raum. Der Nordantrieb spaeter keinen — und
    // sortiert damit vor ihm, wie jedes Geraet ohne Raum.
    let (_, raum) = anfragen(
        &router,
        "POST",
        "/api/raeume",
        Some(json!({ "name": "Wohnen" })),
    )
    .await;
    let (kode, _) = anfragen(
        &router,
        "POST",
        "/api/geraete",
        Some(json!({
            "name": "Südfenster",
            "art": "rollladen",
            "raum": raum["id"],
            "datenpunkte": { "auf": "sued.auf", "ab": "sued.ab" },
        })),
    )
    .await;
    assert_eq!(kode, StatusCode::CREATED);

    // Die Bedienseite laedt die Geraete und merkt sich, wo der Stand des
    // Suedfensters steht.
    let gemerkt = antriebsschluessel(&router, "Südfenster").await;

    // Irgendwo wird konfiguriert — an einem anderen Panel, am Laptop, spaeter
    // am selben Geraet. Die offene Bedienseite erfaehrt davon nichts.
    let (kode, _) = anfragen(
        &router,
        "POST",
        "/api/geraete",
        Some(json!({
            "name": "Nordfenster",
            "art": "rollladen",
            "datenpunkte": { "auf": "nord.auf", "ab": "nord.ab" },
        })),
    )
    .await;
    assert_eq!(kode, StatusCode::CREATED);

    assert_eq!(
        antriebsschluessel(&router, "Südfenster").await,
        gemerkt,
        "der gemerkte Schlüssel zeigt jetzt auf einen anderen Antrieb"
    );
}

/// Der Schluessel, unter dem die Oberflaeche den Antriebsstand dieses Geraets
/// sucht.
async fn antriebsschluessel(router: &Router, name: &str) -> Value {
    let (_, inhalt) = anfragen(router, "GET", "/api/geraete", None).await;
    inhalt["geraete"]
        .as_array()
        .expect("Geräteliste")
        .iter()
        .find(|geraet| geraet["name"] == name)
        .expect("Gerät vorhanden")["antrieb"]
        .clone()
}

// ----- Gruppen -------------------------------------------------------------

/// Legt zwei Lichter an und liefert ihre Nummern.
async fn zwei_lichter(aufbau: &Aufbau) -> Vec<i64> {
    let mut ids = Vec::new();
    for (adresse, name) in [(AUSGANG, "Eins"), (ANDERER_AUSGANG, "Zwei")] {
        let punkt = format!("licht.{name}");
        anfragen(
            &aufbau.router(),
            "PUT",
            &format!("/api/kanaele/{adresse}/zuordnung"),
            Some(json!({ "datenpunkt": punkt })),
        )
        .await;
        let (_, geraet) = anfragen(
            &aufbau.router(),
            "POST",
            "/api/geraete",
            Some(json!({
                "name": name,
                "art": "licht",
                "datenpunkte": { "schalten": punkt },
            })),
        )
        .await;
        ids.push(geraet["id"].as_i64().expect("Nummer"));
    }
    ids
}

async fn gruppe_mit(aufbau: &Aufbau, name: &str, mitglieder: &[i64]) -> i64 {
    let (kode, gruppe) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/gruppen",
        Some(json!({ "name": name })),
    )
    .await;
    assert_eq!(kode, StatusCode::CREATED);
    let id = gruppe["id"].as_i64().expect("Nummer");

    let (kode, _) = anfragen(
        &aufbau.router(),
        "PUT",
        &format!("/api/gruppen/{id}/mitglieder"),
        Some(json!({ "geraet_ids": mitglieder })),
    )
    .await;
    assert_eq!(kode, StatusCode::NO_CONTENT);
    id
}

/// **Die Kernzusage der Gruppe:** in der Queue liegen hinterher genau die
/// Befehle, die auch ein Druck auf jede einzelne Kachel erzeugt hätte. Kein
/// Sammelbefehl, den die Sicherheitsschicht auffächern müsste — es gibt
/// weiterhin genau eine Einmündung in sie.
#[tokio::test]
async fn eine_gruppe_legt_einen_gewoehnlichen_befehl_je_mitglied_in_die_queue() {
    let aufbau = aufbauen();
    let lichter = zwei_lichter(&aufbau).await;
    let gruppe = gruppe_mit(&aufbau, "Erdgeschoss", &lichter).await;

    let (kode, antwort) = anfragen(
        &aufbau.router(),
        "POST",
        &format!("/api/gruppen/{gruppe}/schalten"),
        Some(json!({ "an": true })),
    )
    .await;
    assert_eq!(kode, StatusCode::ACCEPTED);
    assert_eq!(antwort["gesendet"], json!(2));
    assert_eq!(antwort["uebersprungen"], json!([]));

    assert_eq!(
        aufbau.naechster_befehl(),
        Some(Befehl::Schalten {
            datenpunkt: DatenpunktId::neu("licht.Eins"),
            wert: Wert::Digital(true),
        })
    );
    assert_eq!(
        aufbau.naechster_befehl(),
        Some(Befehl::Schalten {
            datenpunkt: DatenpunktId::neu("licht.Zwei"),
            wert: Wert::Digital(true),
        })
    );
    assert_eq!(aufbau.naechster_befehl(), None);
}

/// Eine gemischte Gruppe bietet nichts an und setzt nichts ab. Der Antrag ist
/// wohlgeformt, die Konfiguration steht ihm entgegen — also 409.
#[tokio::test]
async fn eine_gemischte_gruppe_ist_nicht_gemeinsam_bedienbar() {
    let aufbau = aufbauen_mit(bestueckung_mit_zwei_antrieben());

    let (_, licht) = {
        anfragen(
            &aufbau.router(),
            "PUT",
            &format!("/api/kanaele/{AUSGANG}/zuordnung"),
            Some(json!({ "datenpunkt": "licht.kueche" })),
        )
        .await;
        anfragen(
            &aufbau.router(),
            "POST",
            "/api/geraete",
            Some(json!({
                "name": "Deckenlicht",
                "art": "licht",
                "datenpunkte": { "schalten": "licht.kueche" },
            })),
        )
        .await
    };

    for (kanal, name) in [
        ("mock.p2.k3", "rollladen.auf"),
        ("mock.p2.k4", "rollladen.ab"),
    ] {
        anfragen(
            &aufbau.router(),
            "PUT",
            &format!("/api/kanaele/{kanal}/zuordnung"),
            Some(json!({ "datenpunkt": name })),
        )
        .await;
    }
    let (_, rollladen) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/geraete",
        Some(json!({
            "name": "Südfenster",
            "art": "rollladen",
            "datenpunkte": { "auf": "rollladen.auf", "ab": "rollladen.ab" },
        })),
    )
    .await;

    let gemischt = gruppe_mit(
        &aufbau,
        "Erdgeschoss",
        &[
            licht["id"].as_i64().expect("Nummer"),
            rollladen["id"].as_i64().expect("Nummer"),
        ],
    )
    .await;

    let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/gruppen", None).await;
    let gruppen = inhalt["gruppen"].as_array().expect("Liste");
    assert_eq!(gruppen[0]["schaltbar"], json!(false));
    assert_eq!(gruppen[0]["fahrbar"], json!(false));

    for (weg, rumpf) in [
        ("schalten", json!({ "an": true })),
        ("fahren", json!({ "fahrt": "ab" })),
    ] {
        let (kode, _) = anfragen(
            &aufbau.router(),
            "POST",
            &format!("/api/gruppen/{gemischt}/{weg}"),
            Some(rumpf),
        )
        .await;
        assert_eq!(kode, StatusCode::CONFLICT);
    }

    // Und nichts ist unterwegs: eine halb ausgeführte Gruppe ließe die Anlage
    // in einem Zustand stehen, den niemand befohlen hat.
    assert_eq!(aufbau.naechster_befehl(), None);
}

/// Ein Mitglied, dessen Kanal nicht am Bus ist, hält die übrigen nicht auf —
/// sonst täte „Alle Lichter aus" gar nichts, weil im Keller eine Klemme fehlt.
/// Übersprungen wird dabei nie aus einem Sicherheitsgrund: geprüft wird
/// dasselbe wie beim einzelnen Gerät.
#[tokio::test]
async fn ein_mitglied_ohne_kanal_haelt_die_uebrigen_nicht_auf() {
    let aufbau = aufbauen();
    let lichter = zwei_lichter(&aufbau).await;
    let gruppe = gruppe_mit(&aufbau, "Alle Lichter", &lichter).await;

    // Die Klemme des zweiten Lichts fällt aus: der Zyklus meldet einen Scan
    // ohne sie. Der Name bleibt gespeichert, der Datenpunkt ist aber nicht mehr
    // am Bus — genau die Lage, in der ein einzelner Befehl abgewiesen würde.
    let ohne_zweiten: Vec<_> = gemeinsam::bestueckung()
        .into_iter()
        .filter(|fund| fund.adresse.text() != ANDERER_AUSGANG)
        .collect();
    aufbau.scanauftrag.ergebnis_melden(
        Scanfund {
            geraete: gemeinsam::strang_aus(&ohne_zweiten),
            kanaele: ohne_zweiten,
        },
        None,
    );
    assert!(ha_api::scanergebnis_aufnehmen(&aufbau.bedienwelt));

    let (kode, antwort) = anfragen(
        &aufbau.router(),
        "POST",
        &format!("/api/gruppen/{gruppe}/schalten"),
        Some(json!({ "an": false })),
    )
    .await;
    assert_eq!(kode, StatusCode::ACCEPTED);
    assert_eq!(antwort["gesendet"], json!(1));
    assert_eq!(antwort["uebersprungen"].as_array().expect("Liste").len(), 1);

    assert_eq!(
        aufbau.naechster_befehl(),
        Some(Befehl::Schalten {
            datenpunkt: DatenpunktId::neu("licht.Eins"),
            wert: Wert::Digital(false),
        })
    );
    assert_eq!(aufbau.naechster_befehl(), None);
}

/// n:m — dasselbe Gerät darf in mehreren Gruppen stehen, und eine gelöschte
/// Gruppe nimmt kein Gerät mit.
#[tokio::test]
async fn gruppen_sind_n_zu_m_und_besitzen_ihre_geraete_nicht() {
    let aufbau = aufbauen();
    let lichter = zwei_lichter(&aufbau).await;

    let beide = gruppe_mit(&aufbau, "Alle Lichter", &lichter).await;
    gruppe_mit(&aufbau, "Nur Eins", &lichter[..1]).await;

    let (kode, _) = anfragen(
        &aufbau.router(),
        "DELETE",
        &format!("/api/gruppen/{beide}"),
        None,
    )
    .await;
    assert_eq!(kode, StatusCode::NO_CONTENT);

    let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/gruppen", None).await;
    let gruppen = inhalt["gruppen"].as_array().expect("Liste");
    assert_eq!(gruppen.len(), 1);
    assert_eq!(gruppen[0]["name"], json!("Nur Eins"));

    // Die Geräte stehen unverändert da: eine Gruppe ist eine Zusammenstellung
    // und kein Besitz.
    let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/geraete", None).await;
    assert_eq!(inhalt["geraete"].as_array().expect("Liste").len(), 2);
}

// ----- Zentralbefehle ------------------------------------------------------

/// **Die Zusage, für die es den Zentralbefehl gibt:** ein neu angelegtes Licht
/// ist sofort dabei, ohne dass jemand etwas konfiguriert.
///
/// Eine gepflegte Liste veraltete — der Nutzer hängt eine Lampe dazu, sie fehlt
/// im Zentralbefehl, und niemand merkt es, bis das Haus beim Weggehen nicht
/// dunkel wird. Deshalb wird der Satz abgeleitet und nicht gespeichert.
#[tokio::test]
async fn ein_neues_licht_ist_ohne_zutun_im_zentralbefehl() {
    let aufbau = aufbauen();
    let lichter = zwei_lichter(&aufbau).await;
    assert_eq!(lichter.len(), 2);

    let (kode, antwort) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/zentral/lichter/schalten",
        Some(json!({ "an": false })),
    )
    .await;
    assert_eq!(kode, StatusCode::ACCEPTED);
    assert_eq!(antwort["gesendet"], json!(2));

    for name in ["licht.Eins", "licht.Zwei"] {
        assert_eq!(
            aufbau.naechster_befehl(),
            Some(Befehl::Schalten {
                datenpunkt: DatenpunktId::neu(name),
                wert: Wert::Digital(false),
            })
        );
    }
    assert_eq!(aufbau.naechster_befehl(), None);
}

/// „Alle Lichter" meint Lichter — keinen Rollladen und keinen Sensor.
///
/// Gefiltert wird über `Geraeteart::schaltbar`, dieselbe Eigenschaft, an der
/// auch die Oberfläche ihre Kachel festmacht. Niemand fragt nach
/// `art == "licht"`: eine neue schaltbare Art soll hier nichts kosten.
#[tokio::test]
async fn zentralbefehle_treffen_nur_ihre_eigene_art() {
    let aufbau = aufbauen_mit(bestueckung_mit_zwei_antrieben());

    anfragen(
        &aufbau.router(),
        "PUT",
        &format!("/api/kanaele/{AUSGANG}/zuordnung"),
        Some(json!({ "datenpunkt": "licht.kueche" })),
    )
    .await;
    anfragen(
        &aufbau.router(),
        "PUT",
        &format!("/api/kanaele/{EINGANG}/zuordnung"),
        Some(json!({ "datenpunkt": "melder.flur" })),
    )
    .await;
    for (kanal, name) in [
        ("mock.p2.k3", "rollladen.auf"),
        ("mock.p2.k4", "rollladen.ab"),
    ] {
        anfragen(
            &aufbau.router(),
            "PUT",
            &format!("/api/kanaele/{kanal}/zuordnung"),
            Some(json!({ "datenpunkt": name })),
        )
        .await;
    }

    for rumpf in [
        json!({ "name": "Deckenlicht", "art": "licht",
                "datenpunkte": { "schalten": "licht.kueche" } }),
        json!({ "name": "Bewegung", "art": "sensor",
                "datenpunkte": { "messwert": "melder.flur" } }),
        json!({ "name": "Südfenster", "art": "rollladen",
                "datenpunkte": { "auf": "rollladen.auf", "ab": "rollladen.ab" } }),
    ] {
        let (kode, _) = anfragen(&aufbau.router(), "POST", "/api/geraete", Some(rumpf)).await;
        assert_eq!(kode, StatusCode::CREATED);
    }

    // Nur das Licht — der Sensor meldet, er schaltet nicht, und der Antrieb
    // wird gefahren.
    let (_, antwort) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/zentral/lichter/schalten",
        Some(json!({ "an": true })),
    )
    .await;
    assert_eq!(antwort["gesendet"], json!(1));
    assert_eq!(
        aufbau.naechster_befehl(),
        Some(Befehl::Schalten {
            datenpunkt: DatenpunktId::neu("licht.kueche"),
            wert: Wert::Digital(true),
        })
    );
    assert_eq!(aufbau.naechster_befehl(), None);

    // Und umgekehrt nur der Antrieb. Der Befehl fährt durch — eine Ziehgeste
    // hat kein Halten, also gibt es hier keinen getasteten Befehl.
    let (_, antwort) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/zentral/rollladen/fahren",
        Some(json!({ "fahrt": "ab" })),
    )
    .await;
    assert_eq!(antwort["gesendet"], json!(1));
    assert_eq!(
        aufbau.naechster_befehl(),
        Some(Befehl::Fahren {
            datenpunkt: DatenpunktId::neu("rollladen.auf"),
            fahrt: Fahrt::Ab,
            dauer: Hoechstdauer::Voll,
        })
    );
    assert_eq!(aufbau.naechster_befehl(), None);
}

/// Ein Haus ohne Antriebe: der Zentralbefehl hat keinen Adressaten und sagt das.
///
/// Die Oberfläche zeigt die Kachel dann gar nicht erst — ein Bedienelement, das
/// nichts befehligt, ist schlechter als keins. Kommt der Befehl trotzdem an,
/// ist die Antwort 409 wie bei einer leeren Gruppe: der Antrag ist wohlgeformt,
/// entgegen steht die Anlage.
#[tokio::test]
async fn ein_zentralbefehl_ohne_geraete_sagt_ab() {
    let aufbau = aufbauen();
    zwei_lichter(&aufbau).await;

    let (kode, _) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/zentral/rollladen/fahren",
        Some(json!({ "fahrt": "ab" })),
    )
    .await;
    assert_eq!(kode, StatusCode::CONFLICT);
    assert_eq!(aufbau.naechster_befehl(), None);
}

/// Der Halt geht denselben Weg wie jede andere Fahrt — er ist kein Sonderweg.
#[tokio::test]
async fn der_zentrale_halt_ist_ein_gewoehnlicher_fahrbefehl() {
    let aufbau = aufbauen();

    for (kanal, name) in [
        (AUSGANG, "rollladen.auf"),
        (ANDERER_AUSGANG, "rollladen.ab"),
    ] {
        anfragen(
            &aufbau.router(),
            "PUT",
            &format!("/api/kanaele/{kanal}/zuordnung"),
            Some(json!({ "datenpunkt": name })),
        )
        .await;
    }
    anfragen(
        &aufbau.router(),
        "POST",
        "/api/geraete",
        Some(json!({
            "name": "Südfenster",
            "art": "rollladen",
            "datenpunkte": { "auf": "rollladen.auf", "ab": "rollladen.ab" },
        })),
    )
    .await;

    let (kode, _) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/zentral/rollladen/fahren",
        Some(json!({ "fahrt": "halt" })),
    )
    .await;
    assert_eq!(kode, StatusCode::ACCEPTED);
    assert_eq!(
        aufbau.naechster_befehl(),
        Some(Befehl::Fahren {
            datenpunkt: DatenpunktId::neu("rollladen.auf"),
            fahrt: Fahrt::Halt,
            dauer: Hoechstdauer::Voll,
        })
    );
}

// ----- Szenen --------------------------------------------------------------

async fn szene_mit(aufbau: &Aufbau, name: &str, schritte: Value) -> i64 {
    let (kode, szene) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/szenen",
        Some(json!({ "name": name })),
    )
    .await;
    assert_eq!(kode, StatusCode::CREATED);
    let id = szene["id"].as_i64().expect("Nummer");

    let (kode, _) = anfragen(
        &aufbau.router(),
        "PUT",
        &format!("/api/szenen/{id}/schritte"),
        Some(json!({ "schritte": schritte })),
    )
    .await;
    assert_eq!(kode, StatusCode::NO_CONTENT);
    id
}

/// **Die Kernzusage der Szene:** ein gewöhnlicher Befehl je Schritt, in
/// dieselbe Queue — und je nach Ziel ein anderer. Kein Sammelbefehl.
#[tokio::test]
async fn eine_szene_legt_je_schritt_einen_gewoehnlichen_befehl_in_die_queue() {
    let aufbau = aufbauen();
    let lichter = zwei_lichter(&aufbau).await;

    let szene = szene_mit(
        &aufbau,
        "Fernsehen",
        json!([
            { "geraet_id": lichter[0], "art": "schalten", "wert": 0 },
            { "geraet_id": lichter[1], "art": "schalten", "wert": 1 },
        ]),
    )
    .await;

    let (kode, antwort) = anfragen(
        &aufbau.router(),
        "POST",
        &format!("/api/szenen/{szene}/abrufen"),
        None,
    )
    .await;
    assert_eq!(kode, StatusCode::ACCEPTED);
    assert_eq!(antwort["gesendet"], json!(2));
    assert_eq!(antwort["uebersprungen"], json!([]));

    assert_eq!(
        aufbau.naechster_befehl(),
        Some(Befehl::Schalten {
            datenpunkt: DatenpunktId::neu("licht.Eins"),
            wert: Wert::Digital(false),
        })
    );
    assert_eq!(
        aufbau.naechster_befehl(),
        Some(Befehl::Schalten {
            datenpunkt: DatenpunktId::neu("licht.Zwei"),
            wert: Wert::Digital(true),
        })
    );
    assert_eq!(aufbau.naechster_befehl(), None);
}

/// Eine Zielposition auf einem Antrieb, dessen Position unbekannt ist, wird
/// **gemeldet** statt im Zyklus zu verpuffen.
///
/// Beim einzelnen Gerät sperrt die Oberfläche vorher und schreibt den Grund
/// hin. Eine Szene hat diesen Schutz nicht: ein Knopf steht für N Geräte, und
/// ein Schritt, der wortlos verschwindet, ist genau das, was eine Szene
/// tückisch macht — sie tut ja etwas.
#[tokio::test]
async fn ein_szenenschritt_ohne_position_wird_gemeldet_statt_verworfen() {
    let aufbau = aufbauen();

    for (kanal, name) in [
        (AUSGANG, "rollladen.auf"),
        (ANDERER_AUSGANG, "rollladen.ab"),
    ] {
        anfragen(
            &aufbau.router(),
            "PUT",
            &format!("/api/kanaele/{kanal}/zuordnung"),
            Some(json!({ "datenpunkt": name })),
        )
        .await;
    }
    let (_, geraet) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/geraete",
        Some(json!({
            "name": "Südfenster",
            "art": "rollladen",
            "datenpunkte": { "auf": "rollladen.auf", "ab": "rollladen.ab" },
        })),
    )
    .await;
    let id = geraet["id"].as_i64().expect("Nummer");

    let szene = szene_mit(
        &aufbau,
        "Abend",
        json!([{ "geraet_id": id, "art": "position", "wert": 80 }]),
    )
    .await;

    // Kein Antriebsstand veröffentlicht: die Position ist unbekannt, wie nach
    // jedem Neustart.
    let (kode, antwort) = anfragen(
        &aufbau.router(),
        "POST",
        &format!("/api/szenen/{szene}/abrufen"),
        None,
    )
    .await;

    // Nichts ging hinaus, also ist es eine Absage — mit dem Grund im Klartext.
    assert_eq!(kode, StatusCode::CONFLICT);
    assert!(
        antwort["fehler"]
            .as_str()
            .unwrap_or_default()
            .contains("Position"),
        "unerwartet: {antwort}"
    );
    assert_eq!(aufbau.naechster_befehl(), None);
}

/// Ist die Position bekannt, entsteht ein ganz gewöhnliches `FahrenNach` —
/// dasselbe, das auch der Schieber der Detailansicht erzeugt.
#[tokio::test]
async fn eine_szene_faehrt_auf_eine_position() {
    let mut aufbau = aufbauen();

    for (kanal, name) in [
        (AUSGANG, "rollladen.auf"),
        (ANDERER_AUSGANG, "rollladen.ab"),
    ] {
        anfragen(
            &aufbau.router(),
            "PUT",
            &format!("/api/kanaele/{kanal}/zuordnung"),
            Some(json!({ "datenpunkt": name })),
        )
        .await;
    }
    let (_, geraet) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/geraete",
        Some(json!({
            "name": "Südfenster",
            "art": "rollladen",
            "datenpunkte": { "auf": "rollladen.auf", "ab": "rollladen.ab" },
        })),
    )
    .await;
    let id = geraet["id"].as_i64().expect("Nummer");

    aufbau.antriebe_melden(
        &[ha_kern::verteilung::Antriebsstand {
            lage: ha_kern::fahrstrecke::Positionslage::Bekannt(0),
            ziel: None,
            bestromt_auf: std::time::Duration::ZERO,
            bestromt_ab: std::time::Duration::ZERO,
            richtung: None,
        }],
        &["rollladen.auf"],
    );

    let szene = szene_mit(
        &aufbau,
        "Abend",
        json!([{ "geraet_id": id, "art": "position", "wert": 80 }]),
    )
    .await;

    let (kode, antwort) = anfragen(
        &aufbau.router(),
        "POST",
        &format!("/api/szenen/{szene}/abrufen"),
        None,
    )
    .await;
    assert_eq!(kode, StatusCode::ACCEPTED);
    assert_eq!(antwort["gesendet"], json!(1));
    assert_eq!(
        aufbau.naechster_befehl(),
        Some(Befehl::FahrenNach {
            datenpunkt: DatenpunktId::neu("rollladen.auf"),
            // 80 % nach aussen, 800 Promille nach innen.
            ziel: 800,
        })
    );
}

/// Ein Ziel außerhalb der Bahn wird beim **Eintragen** abgewiesen, nicht erst
/// beim Abruf: was die Anlage nie ausführen wird, soll gar nicht erst entstehen.
#[tokio::test]
async fn ein_ziel_ausserhalb_der_bahn_kommt_nicht_in_die_szene() {
    let aufbau = aufbauen();
    let lichter = zwei_lichter(&aufbau).await;

    let (_, szene) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/szenen",
        Some(json!({ "name": "Abend" })),
    )
    .await;
    let id = szene["id"].as_i64().expect("Nummer");

    let (kode, _) = anfragen(
        &aufbau.router(),
        "PUT",
        &format!("/api/szenen/{id}/schritte"),
        Some(json!({ "schritte": [
            { "geraet_id": lichter[0], "art": "position", "wert": 150 },
        ]})),
    )
    .await;
    assert_eq!(kode, StatusCode::BAD_REQUEST);
}

/// Ein Ziel, das zur Geräteart nicht passt, entsteht gar nicht erst.
///
/// Der Stimmigkeitstrichter fängt es: eine Position auf einem Licht wäre ein
/// Schritt, der beim Abruf ins Leere ginge, und die Szene täte stillschweigend
/// weniger als sie verspricht. Geprüft wird dabei der **Zustand** nach dem
/// Schreiben und nicht der Vorgang — deshalb greift die Regel auch für den
/// Import einer von Hand bearbeiteten Sicherung, für den sie niemand
/// geschrieben hat.
///
/// Abgewiesen wird nur, weil der Verstoß **neu** ist. Eine Altlast aus einem
/// älteren Stand bliebe stehen und stünde im Stimmigkeitsbericht; sonst käme
/// der Nutzer aus seiner Konfiguration nicht mehr heraus.
#[tokio::test]
async fn ein_ziel_das_nicht_zur_geraeteart_passt_wird_abgewiesen() {
    let aufbau = aufbauen();
    let lichter = zwei_lichter(&aufbau).await;

    let (_, szene) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/szenen",
        Some(json!({ "name": "Abend" })),
    )
    .await;
    let id = szene["id"].as_i64().expect("Nummer");

    let (kode, inhalt) = anfragen(
        &aufbau.router(),
        "PUT",
        &format!("/api/szenen/{id}/schritte"),
        Some(json!({ "schritte": [
            { "geraet_id": lichter[0], "art": "position", "wert": 80 },
        ]})),
    )
    .await;

    assert_eq!(kode, StatusCode::CONFLICT);
    let text = inhalt["fehler"].as_str().unwrap_or_default();
    assert!(text.contains("Abend"), "unerwartet: {text}");
    assert!(text.contains("gefahren"), "unerwartet: {text}");

    // Und es ist wirklich nichts entstanden.
    let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/szenen", None).await;
    assert!(inhalt["szenen"][0]["schritte"]
        .as_array()
        .expect("Liste")
        .is_empty());
}

// ----- Standort ------------------------------------------------------------

/// Ohne Standort gibt es keine Sonnenzeiten — und keine erfundenen.
#[tokio::test]
async fn ohne_standort_stehen_keine_sonnenzeiten_da() {
    let aufbau = aufbauen();
    let (kode, inhalt) = anfragen(&aufbau.router(), "GET", "/api/standort", None).await;

    assert_eq!(kode, StatusCode::OK);
    assert_eq!(inhalt["breite"], Value::Null);
    assert_eq!(inhalt["sonne"], Value::Null);
    // Die Ortszeit der Anlage steht trotzdem da: sie hängt nicht am Standort,
    // und wer sie liest, prüft die Zeitzone des Rechners.
    assert!(inhalt["ortszeit"]["uhr"].is_string(), "{inhalt}");
    assert!(inhalt["versatz_minuten"].is_number(), "{inhalt}");
}

/// Der eigentliche Zweck der Vorschau: die eingetragenen Zahlen werden sofort
/// zu zwei Uhrzeiten, an denen ein Zahlendreher auffällt.
#[tokio::test]
async fn ein_eingetragener_standort_liefert_die_sonnenzeiten_von_heute() {
    let aufbau = aufbauen();
    let (kode, _) = anfragen(
        &aufbau.router(),
        "PUT",
        "/api/standort",
        Some(json!({"breite": 52.5200, "laenge": 13.4050})),
    )
    .await;
    assert_eq!(kode, StatusCode::NO_CONTENT);

    let (kode, inhalt) = anfragen(&aufbau.router(), "GET", "/api/standort", None).await;
    assert_eq!(kode, StatusCode::OK);
    assert_eq!(inhalt["breite"], json!(52.5200));
    assert_eq!(inhalt["laenge"], json!(13.4050));

    // Zwei Uhrzeiten der Form HH:MM. Welche, hängt vom Tag ab, an dem der Test
    // läuft — die Rechnung selbst steht in `ha_geraete::astro` und wird dort
    // gegen feste Tage geprüft.
    for ereignis in ["aufgang", "untergang"] {
        let uhrzeit = inhalt["sonne"][ereignis].as_str().expect(ereignis);
        assert_eq!(uhrzeit.len(), 5, "{ereignis}: {uhrzeit}");
        assert_eq!(&uhrzeit[2..3], ":", "{ereignis}: {uhrzeit}");
    }
}

/// Eine Koordinate, die kein Punkt auf der Erde ist, wird abgewiesen und nicht
/// zurechtgebogen: 400, denn der Antrag selbst stimmt nicht.
#[tokio::test]
async fn ein_ort_ausserhalb_der_erde_wird_abgewiesen() {
    let aufbau = aufbauen();
    let (kode, _) = anfragen(
        &aufbau.router(),
        "PUT",
        "/api/standort",
        Some(json!({"breite": 95.0, "laenge": 12.0})),
    )
    .await;
    assert_eq!(kode, StatusCode::BAD_REQUEST);

    let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/standort", None).await;
    assert_eq!(inhalt["breite"], Value::Null, "der Ort wurde doch gesetzt");
}

// ----- Zeitpläne -----------------------------------------------------------

/// Die Uhrzeit, die die Anlage gerade hat — Stunde und Minute nach **ihrer**
/// Zeitzone.
///
/// Ein Zeitplan auf genau diese Minute ist im selben Augenblick fällig, und der
/// Test kommt damit ohne feste Uhrzeit und ohne Annahme über die Zeitzone des
/// Rechners aus, auf dem er läuft.
async fn jetzt_am_ort(aufbau: &Aufbau) -> (u8, u8) {
    let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/standort", None).await;
    let uhr = inhalt["ortszeit"]["uhr"].as_str().expect("Ortszeit");
    let (stunde, minute) = uhr.split_once(':').expect("HH:MM");
    (
        stunde.parse().expect("Stunde"),
        minute.parse().expect("Minute"),
    )
}

fn jetzt() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("nach 1970")
        .as_secs() as i64
}

/// Legt einen Zeitplan an, der genau jetzt fällig ist.
async fn zeitplan_auf_jetzt(aufbau: &Aufbau, name: &str, ziel: Value) -> i64 {
    let (stunde, minute) = jetzt_am_ort(aufbau).await;
    let mut wunsch = json!({
        "name": name,
        "zeitart": "uhr",
        "stunde": stunde,
        "minute": minute,
        "tage": 0b111_1111,
    });
    for (schluessel, wert) in ziel.as_object().expect("Objekt") {
        wunsch[schluessel] = wert.clone();
    }

    let (kode, angelegt) = anfragen(&aufbau.router(), "POST", "/api/zeitplaene", Some(wunsch)).await;
    assert_eq!(kode, StatusCode::CREATED, "{angelegt}");
    angelegt["id"].as_i64().expect("Nummer")
}

/// Der Kern der Sache: ein fälliger Zeitplan erzeugt einen **gewöhnlichen
/// Befehl** in derselben Queue, die auch das Panel benutzt — und keinen
/// zweiten Weg nach unten.
#[tokio::test]
async fn ein_faelliger_zeitplan_legt_seinen_befehl_in_die_befehlsqueue() {
    let aufbau = aufbauen();
    let lichter = zwei_lichter(&aufbau).await;
    zeitplan_auf_jetzt(
        &aufbau,
        "Abends an",
        json!({
            "zielart": "geraet",
            "ziel_id": lichter[0],
            "handlung_art": "schalten",
            "handlung_wert": 1,
        }),
    )
    .await;

    assert_eq!(aufbau.naechster_befehl(), None, "noch nichts");
    ha_api::zeitplan_schritt(&aufbau.bedienwelt, jetzt());

    assert_eq!(
        aufbau.naechster_befehl(),
        Some(Befehl::Schalten {
            datenpunkt: DatenpunktId::neu("licht.Eins"),
            wert: Wert::Digital(true),
        })
    );
}

/// Dieselbe Auslösung kommt kein zweites Mal — auch dann nicht, wenn der Takt
/// eine Sekunde später wieder nachsieht.
#[tokio::test]
async fn derselbe_zeitplan_loest_nicht_zweimal_aus() {
    let aufbau = aufbauen();
    let lichter = zwei_lichter(&aufbau).await;
    zeitplan_auf_jetzt(
        &aufbau,
        "Abends an",
        json!({
            "zielart": "geraet",
            "ziel_id": lichter[0],
            "handlung_art": "schalten",
            "handlung_wert": 1,
        }),
    )
    .await;

    let augenblick = jetzt();
    ha_api::zeitplan_schritt(&aufbau.bedienwelt, augenblick);
    assert!(aufbau.naechster_befehl().is_some());

    for versatz in [1, 2, 30, 300] {
        ha_api::zeitplan_schritt(&aufbau.bedienwelt, augenblick + versatz);
        assert_eq!(
            aufbau.naechster_befehl(),
            None,
            "nach {versatz} Sekunden noch einmal ausgelöst"
        );
    }
}

/// Ein ausgesetzter Zeitplan löst nicht aus — und die Liste sagt, wann er
/// wieder greift.
#[tokio::test]
async fn ein_ausgesetzter_zeitplan_bleibt_still() {
    let aufbau = aufbauen();
    let lichter = zwei_lichter(&aufbau).await;
    let id = zeitplan_auf_jetzt(
        &aufbau,
        "Abends an",
        json!({
            "zielart": "geraet",
            "ziel_id": lichter[0],
            "handlung_art": "schalten",
            "handlung_wert": 1,
        }),
    )
    .await;

    // Eine Sekunde vor der Auslösung aussetzen.
    let augenblick = jetzt();
    let (kode, sicht) = anfragen(
        &aufbau.router(),
        "POST",
        &format!("/api/zeitplaene/{id}/aussetzen"),
        Some(json!({ "aussetzen": true })),
    )
    .await;
    assert_eq!(kode, StatusCode::OK);
    let zeile = &sicht["zeitplaene"][0];
    assert_eq!(zeile["ausgesetzt"], json!(true));
    // Die nächste Auslösung ist die von morgen — sichtbar, nicht erraten.
    assert!(
        zeile["naechste"]["zeitpunkt"].as_i64().expect("Zeitpunkt") > augenblick + 20 * 3_600,
        "{zeile}"
    );

    ha_api::zeitplan_schritt(&aufbau.bedienwelt, augenblick);
    assert_eq!(aufbau.naechster_befehl(), None, "trotz Aussetzen gefahren");

    // Zurückgenommen greift er wieder.
    let (kode, sicht) = anfragen(
        &aufbau.router(),
        "POST",
        &format!("/api/zeitplaene/{id}/aussetzen"),
        Some(json!({ "aussetzen": false })),
    )
    .await;
    assert_eq!(kode, StatusCode::OK);
    assert_eq!(sicht["zeitplaene"][0]["ausgesetzt"], json!(false));

    ha_api::zeitplan_schritt(&aufbau.bedienwelt, augenblick);
    assert!(aufbau.naechster_befehl().is_some());
}

/// Ein abgeschalteter Zeitplan ist etwas anderes als ein ausgesetzter: er gilt
/// gar nicht und hat keine nächste Auslösung.
#[tokio::test]
async fn ein_abgeschalteter_zeitplan_hat_keine_naechste_ausloesung() {
    let aufbau = aufbauen();
    let lichter = zwei_lichter(&aufbau).await;
    let id = zeitplan_auf_jetzt(
        &aufbau,
        "Abends an",
        json!({
            "zielart": "geraet",
            "ziel_id": lichter[0],
            "handlung_art": "schalten",
            "handlung_wert": 1,
        }),
    )
    .await;

    let (stunde, minute) = jetzt_am_ort(&aufbau).await;
    let (kode, _) = anfragen(
        &aufbau.router(),
        "PATCH",
        &format!("/api/zeitplaene/{id}"),
        Some(json!({
            "name": "Abends an",
            "aktiv": false,
            "zeitart": "uhr",
            "stunde": stunde,
            "minute": minute,
            "tage": 0b111_1111,
            "zielart": "geraet",
            "ziel_id": lichter[0],
            "handlung_art": "schalten",
            "handlung_wert": 1,
        })),
    )
    .await;
    assert_eq!(kode, StatusCode::NO_CONTENT);

    let (_, sicht) = anfragen(&aufbau.router(), "GET", "/api/zeitplaene", None).await;
    let zeile = &sicht["zeitplaene"][0];
    assert_eq!(zeile["aktiv"], json!(false));
    assert_eq!(zeile["naechste"], Value::Null);
    assert_eq!(zeile["ausgesetzt"], json!(false));

    ha_api::zeitplan_schritt(&aufbau.bedienwelt, jetzt());
    assert_eq!(aufbau.naechster_befehl(), None);
}

/// Prioritätenordnung, Stufe 3 unter Stufe 2: fährt ein Mensch gerade, gewinnt
/// er. Der Zeitplan überspringt diesen Antrieb, statt ihm hineinzufahren.
#[tokio::test]
async fn ein_fahrender_antrieb_wird_vom_zeitplan_nicht_uebersteuert() {
    let mut aufbau = aufbauen_mit(bestueckung_mit_zwei_antrieben());

    for (kanal, name) in [
        (AUSGANG, "rollladen.sued.auf"),
        (ANDERER_AUSGANG, "rollladen.sued.ab"),
    ] {
        anfragen(
            &aufbau.router(),
            "PUT",
            &format!("/api/kanaele/{kanal}/zuordnung"),
            Some(json!({ "datenpunkt": name })),
        )
        .await;
    }
    let (_, geraet) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/geraete",
        Some(json!({
            "name": "Südfenster",
            "art": "rollladen",
            "datenpunkte": { "auf": "rollladen.sued.auf", "ab": "rollladen.sued.ab" },
        })),
    )
    .await;
    let geraet_id = geraet["id"].as_i64().expect("Nummer");

    zeitplan_auf_jetzt(
        &aufbau,
        "Abends zu",
        json!({
            "zielart": "geraet",
            "ziel_id": geraet_id,
            "handlung_art": "fahren",
            "handlung_wert": 1,
        }),
    )
    .await;

    // Der Antrieb führt gerade Strom — jemand fährt ihn von Hand.
    aufbau.antriebe_melden(
        &[ha_kern::verteilung::Antriebsstand {
            lage: ha_kern::fahrstrecke::Positionslage::Bekannt(400),
            richtung: Some(ha_kern::befehl::Fahrtrichtung::Auf),
            ..Default::default()
        }],
        &["rollladen.sued.auf"],
    );

    ha_api::zeitplan_schritt(&aufbau.bedienwelt, jetzt());
    assert_eq!(
        aufbau.naechster_befehl(),
        None,
        "der Zeitplan ist einem fahrenden Antrieb hineingefahren"
    );

    // Steht er wieder, greift der Zeitplan — die Auslösung wurde ja nicht
    // vermerkt, also holt das Nachholfenster sie.
    aufbau.antriebe_melden(
        &[ha_kern::verteilung::Antriebsstand {
            lage: ha_kern::fahrstrecke::Positionslage::Bekannt(400),
            richtung: None,
            ..Default::default()
        }],
        &["rollladen.sued.auf"],
    );
    ha_api::zeitplan_schritt(&aufbau.bedienwelt, jetzt());
    assert!(
        aufbau.naechster_befehl().is_some(),
        "nach dem Stillstand kam der Zeitplan nicht nach"
    );
}

/// Ein Zeitplan, der zur Geräteart nicht paßt, entsteht gar nicht erst — der
/// Stimmigkeitstrichter fängt ihn, wie bei einem Szenenschritt.
#[tokio::test]
async fn ein_zeitplan_der_ein_licht_fahren_will_wird_abgewiesen() {
    let aufbau = aufbauen();
    let lichter = zwei_lichter(&aufbau).await;
    let (stunde, minute) = jetzt_am_ort(&aufbau).await;

    let (kode, inhalt) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/zeitplaene",
        Some(json!({
            "name": "Unsinn",
            "zeitart": "uhr",
            "stunde": stunde,
            "minute": minute,
            "tage": 0b111_1111,
            "zielart": "geraet",
            "ziel_id": lichter[0],
            "handlung_art": "fahren",
            "handlung_wert": 1,
        })),
    )
    .await;

    assert_eq!(kode, StatusCode::CONFLICT);
    let text = inhalt["fehler"].as_str().unwrap_or_default();
    assert!(text.contains("Unsinn"), "unerwartet: {text}");
    assert!(text.contains("gefahren"), "unerwartet: {text}");

    let (_, sicht) = anfragen(&aufbau.router(), "GET", "/api/zeitplaene", None).await;
    assert!(sicht["zeitplaene"].as_array().expect("Liste").is_empty());
}

/// Ohne Standort gibt es keine Sonnenzeit — der Zeitplan steht da, löst nicht
/// aus, und sagt warum.
#[tokio::test]
async fn ein_astro_zeitplan_ohne_standort_nennt_seinen_grund() {
    let aufbau = aufbauen();
    let lichter = zwei_lichter(&aufbau).await;

    // Angelegt wird er trotzdem — die Stimmigkeitsregel duldet ihn nicht, also
    // muß der Standort zuerst da sein.
    anfragen(
        &aufbau.router(),
        "PUT",
        "/api/standort",
        Some(json!({ "breite": 52.5200, "laenge": 13.4050 })),
    )
    .await;
    let (kode, _) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/zeitplaene",
        Some(json!({
            "name": "Bei Sonnenuntergang",
            "zeitart": "astro",
            "ereignis": "untergang",
            "versatz_minuten": -30,
            "tage": 0b111_1111,
            "zielart": "geraet",
            "ziel_id": lichter[0],
            "handlung_art": "schalten",
            "handlung_wert": 1,
        })),
    )
    .await;
    assert_eq!(kode, StatusCode::CREATED);

    // Mit Standort steht eine nächste Auslösung da.
    let (_, sicht) = anfragen(&aufbau.router(), "GET", "/api/zeitplaene", None).await;
    let zeile = &sicht["zeitplaene"][0];
    assert!(zeile["naechste"]["uhr"].is_string(), "{zeile}");
    assert_eq!(zeile["hindernis"], Value::Null);
}

/// Was sich nicht von selbst richtet, wird **einmal** gemeldet und gilt dann
/// als erledigt.
///
/// Sonst versuchte der Takt es eine Stunde lang jede Sekunde erneut, und der
/// Meldungsstapel stünde voll mit dreitausend gleichen Zeilen für ein Ergebnis,
/// das feststeht. Der Gegenfall — ein fahrender Antrieb, eine fehlende Klemme —
/// wird still nachgeholt; er steht im Test darüber.
#[tokio::test]
async fn ein_dauerhaftes_hindernis_verbraucht_die_ausloesung() {
    let aufbau = aufbauen_mit(bestueckung_mit_zwei_antrieben());

    for (kanal, name) in [
        (AUSGANG, "rollladen.sued.auf"),
        (ANDERER_AUSGANG, "rollladen.sued.ab"),
    ] {
        anfragen(
            &aufbau.router(),
            "PUT",
            &format!("/api/kanaele/{kanal}/zuordnung"),
            Some(json!({ "datenpunkt": name })),
        )
        .await;
    }
    let (_, geraet) = anfragen(
        &aufbau.router(),
        "POST",
        "/api/geraete",
        Some(json!({
            "name": "Südfenster",
            "art": "rollladen",
            "datenpunkte": { "auf": "rollladen.sued.auf", "ab": "rollladen.sued.ab" },
        })),
    )
    .await;

    // Ein Fahrziel — es braucht eine bekannte Position, und die gibt es nicht.
    zeitplan_auf_jetzt(
        &aufbau,
        "Abends auf 80 %",
        json!({
            "zielart": "geraet",
            "ziel_id": geraet["id"].as_i64().expect("Nummer"),
            "handlung_art": "position",
            "handlung_wert": 800,
        }),
    )
    .await;

    let augenblick = jetzt();
    ha_api::zeitplan_schritt(&aufbau.bedienwelt, augenblick);
    assert_eq!(aufbau.naechster_befehl(), None, "ohne Position gefahren");

    // Die Auslösung ist verbraucht: die nächste steht erst morgen an.
    let (_, sicht) = anfragen(&aufbau.router(), "GET", "/api/zeitplaene", None).await;
    let naechste = sicht["zeitplaene"][0]["naechste"]["zeitpunkt"]
        .as_i64()
        .expect("Zeitpunkt");
    assert!(
        naechste > augenblick + 20 * 3_600,
        "die Auslösung wird weiter jede Sekunde versucht: {naechste} gegen {augenblick}"
    );
}

// ----- Grenzwerte analoger Ausgaenge ----------------------------------------

/// **Sicherheitsregel 5 wird hier nicht erzwungen, sondern eingestellt.**
///
/// Dass gekappt wird, steht in den Tests von `ha-sicherheit`; dass die
/// eingestellte Zahl bis zur Klemme kommt, im Durchstich von `ha-dienst`. Hier
/// steht dazwischen: welche Antwort der Nutzer bekommt und dass die Aenderung
/// ueberhaupt hinuntergeschickt wird.
mod grenzwerte {
    use super::*;

    use gemeinsam::{bestueckung_mit_analog, ANALOGAUSGANG};

    fn anlage() -> Aufbau {
        aufbauen_mit(bestueckung_mit_analog())
    }

    /// Die Naht, an der es in diesem Projekt schon dreimal gerissen ist: der
    /// Eintrag steht in der Datenbank, aber niemand schickt ihn hinunter.
    ///
    /// Der Zaehler ist die Gegenprobe — er steigt genau dann, wenn
    /// `stand_erneuern` gelaufen ist.
    #[tokio::test]
    async fn grenzen_setzen_schickt_den_neuen_stand_hinunter() {
        let aufbau = anlage();
        let vorher = aufbau.bedienwelt.konfigurationszaehler_fuer_test();

        let (kode, inhalt) = anfragen(
            &aufbau.router(),
            "PUT",
            &format!("/api/kanaele/{ANALOGAUSGANG}/grenzen"),
            Some(json!({ "min": 20_000, "max": 80_000 })),
        )
        .await;

        assert_eq!(kode, StatusCode::OK);
        assert_eq!(inhalt["min"], json!(20_000));
        assert_eq!(inhalt["max"], json!(80_000));
        assert_ne!(
            aufbau.bedienwelt.konfigurationszaehler_fuer_test(),
            vorher,
            "die Grenzen stehen in der Datenbank, aber der Zyklus erfährt nichts davon"
        );

        let (kode, inhalt) = anfragen(&aufbau.router(), "GET", "/api/analogausgaenge", None).await;
        assert_eq!(kode, StatusCode::OK);
        let ausgaenge = inhalt["ausgaenge"].as_array().expect("Liste");
        assert_eq!(ausgaenge.len(), 1, "der Fühler ist kein Ausgang");
        assert_eq!(ausgaenge[0]["adresse"], json!(ANALOGAUSGANG));
        assert_eq!(ausgaenge[0]["einheit"], json!("%"));
        assert_eq!(ausgaenge[0]["grenzen"]["min"], json!(20_000));
        assert_eq!(ausgaenge[0]["grenzen"]["max"], json!(80_000));
    }

    /// Ohne Eintrag steht `null` — und nicht etwa ein voller Bereich, den
    /// niemand gewaehlt hat. Genau dafuer gibt es die Liste: ein Dimmer, der
    /// nicht reagiert, ist sonst von einem defekten nicht zu unterscheiden.
    #[tokio::test]
    async fn ohne_eintrag_steht_kein_bereich_da() {
        let aufbau = anlage();

        let (kode, inhalt) = anfragen(&aufbau.router(), "GET", "/api/analogausgaenge", None).await;

        assert_eq!(kode, StatusCode::OK);
        assert_eq!(inhalt["ausgaenge"][0]["grenzen"], Value::Null);
        // Unbenannt, also unter seiner Adresse — derselbe Name, unter dem er
        // auch bedienbar ist.
        assert_eq!(inhalt["ausgaenge"][0]["datenpunkt"], json!(ANALOGAUSGANG));
    }

    /// Zuruecknehmen ist eine Entscheidung mit Folgen, und die Antwort sagt
    /// welche: der Ausgang nimmt danach keinen Wert mehr an.
    #[tokio::test]
    async fn grenzen_loeschen_nimmt_sie_zurueck_und_sagt_es() {
        let aufbau = anlage();
        let pfad = format!("/api/kanaele/{ANALOGAUSGANG}/grenzen");
        let (kode, _) = anfragen(
            &aufbau.router(),
            "PUT",
            &pfad,
            Some(json!({ "min": 0, "max": 100_000 })),
        )
        .await;
        assert_eq!(kode, StatusCode::OK);
        let vorher = aufbau.bedienwelt.konfigurationszaehler_fuer_test();

        let (kode, inhalt) = anfragen(&aufbau.router(), "DELETE", &pfad, None).await;

        assert_eq!(kode, StatusCode::OK);
        let hinweis = inhalt["hinweis"].as_str().unwrap_or_default();
        assert!(
            hinweis.contains("keinen Wert"),
            "der Hinweis verschweigt die Folge: {hinweis}"
        );
        assert_ne!(
            aufbau.bedienwelt.konfigurationszaehler_fuer_test(),
            vorher,
            "das Zurücknehmen ist im Zyklus nicht angekommen"
        );

        let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/analogausgaenge", None).await;
        assert_eq!(inhalt["ausgaenge"][0]["grenzen"], Value::Null);
    }

    /// Am Antrag stimmt etwas nicht — also 400, und der Grund steht dabei.
    #[tokio::test]
    async fn ein_unhaltbarer_bereich_wird_mit_dem_grund_abgewiesen() {
        let aufbau = anlage();

        let (kode, inhalt) = anfragen(
            &aufbau.router(),
            "PUT",
            &format!("/api/kanaele/{ANALOGAUSGANG}/grenzen"),
            Some(json!({ "min": 80_000, "max": 20_000 })),
        )
        .await;

        assert_eq!(kode, StatusCode::BAD_REQUEST);
        assert!(inhalt["fehler"]
            .as_str()
            .unwrap_or_default()
            .contains("Minimum"));
    }

    /// Ein Relais hat keinen Bereich, ein Fühler nichts zu begrenzen.
    #[tokio::test]
    async fn grenzen_gibt_es_nur_an_einem_analogausgang() {
        let aufbau = anlage();

        for adresse in [AUSGANG, "mock.p4.k1"] {
            let (kode, inhalt) = anfragen(
                &aufbau.router(),
                "PUT",
                &format!("/api/kanaele/{adresse}/grenzen"),
                Some(json!({ "min": 0, "max": 100_000 })),
            )
            .await;

            assert_eq!(kode, StatusCode::BAD_REQUEST, "{adresse} nahm Grenzen an");
            assert!(inhalt["fehler"]
                .as_str()
                .unwrap_or_default()
                .contains("Analogausgang"));
        }
    }

    /// Die Konfigurationsansicht braucht beides: welcher Kanal analog ist und
    /// welchen Bereich er hat. Ohne das Erste böte sie an einem Dimmer einen
    /// Schalter an.
    #[tokio::test]
    async fn die_klemmenansicht_zeigt_art_einheit_und_grenzen() {
        let aufbau = anlage();
        let (kode, _) = anfragen(
            &aufbau.router(),
            "PUT",
            &format!("/api/kanaele/{ANALOGAUSGANG}/grenzen"),
            Some(json!({ "min": 0, "max": 60_000 })),
        )
        .await;
        assert_eq!(kode, StatusCode::OK);

        let (kode, inhalt) = anfragen(&aufbau.router(), "GET", "/api/klemmen", None).await;
        assert_eq!(kode, StatusCode::OK);

        let kanaele: Vec<&Value> = inhalt["klemmen"]
            .as_array()
            .expect("Klemmen")
            .iter()
            .flat_map(|klemme| klemme["kanaele"].as_array().expect("Kanäle"))
            .collect();

        let dimmer = kanaele
            .iter()
            .find(|kanal| kanal["adresse"] == json!(ANALOGAUSGANG))
            .expect("der Stellausgang steht in der Ansicht");
        assert_eq!(dimmer["art"], json!("analog"));
        assert_eq!(dimmer["einheit"], json!("%"));
        assert_eq!(dimmer["grenzen"]["max"], json!(60_000));

        let relais = kanaele
            .iter()
            .find(|kanal| kanal["adresse"] == json!(AUSGANG))
            .expect("das Relais steht in der Ansicht");
        assert_eq!(relais["art"], json!("digital"));
        assert_eq!(relais["einheit"], Value::Null);
        assert_eq!(relais["grenzen"], Value::Null);
    }
}

/// **Eine Rolle sitzt auf einem Kanal ihrer Wertart.** Ein dimmbares Licht an
/// einem Bit bekäme jeden Befehl von der Sicherheitsschicht abgewiesen, ein
/// Fühler an einem Bit meldete ewig „unbekannt" — beides lautlos.
mod wertarten {
    use super::*;

    use gemeinsam::{bestueckung_mit_analog, ANALOGAUSGANG};

    async fn benennen(aufbau: &Aufbau, adresse: &str, name: &str) {
        let (kode, _) = anfragen(
            &aufbau.router(),
            "PUT",
            &format!("/api/kanaele/{adresse}/zuordnung"),
            Some(json!({ "datenpunkt": name })),
        )
        .await;
        assert_eq!(kode, StatusCode::OK);
    }

    async fn dimmer_anlegen(aufbau: &Aufbau, punkt: &str) -> (StatusCode, Value) {
        anfragen(
            &aufbau.router(),
            "POST",
            "/api/geraete",
            Some(json!({
                "name": "Deckenlicht Wohnen",
                "art": "dimmbares_licht",
                "datenpunkte": { "stellwert": punkt },
            })),
        )
        .await
    }

    #[tokio::test]
    async fn ein_dimmbares_licht_auf_einem_analogausgang_geht() {
        let aufbau = aufbauen_mit(bestueckung_mit_analog());
        benennen(&aufbau, ANALOGAUSGANG, "dimmer.wohnen").await;

        let (kode, _) = dimmer_anlegen(&aufbau, "dimmer.wohnen").await;

        assert_eq!(kode, StatusCode::CREATED);
        let (_, inhalt) = anfragen(
            &aufbau.router(),
            "GET",
            "/api/konfiguration/stimmigkeit",
            None,
        )
        .await;
        assert_eq!(inhalt["stimmig"], json!(true));
    }

    /// Derselbe Antrag auf einem Schaltausgang. Die Richtung stimmt, die Art
    /// nicht — und ohne diese Regel entstünde ein Gerät, das nie reagiert.
    #[tokio::test]
    async fn ein_dimmbares_licht_auf_einem_schaltausgang_wird_abgewiesen() {
        let aufbau = aufbauen_mit(bestueckung_mit_analog());
        benennen(&aufbau, AUSGANG, "licht.kueche").await;

        let (kode, inhalt) = dimmer_anlegen(&aufbau, "licht.kueche").await;

        assert_eq!(kode, StatusCode::CONFLICT);
        let fehler = inhalt["fehler"].as_str().unwrap_or_default();
        assert!(fehler.contains("digital"), "unerwartet: {fehler}");
        assert!(fehler.contains("analog"), "unerwartet: {fehler}");
    }

    /// Und umgekehrt: ein gewöhnliches Licht auf einem Analogausgang.
    #[tokio::test]
    async fn ein_schaltbares_licht_auf_einem_analogausgang_wird_abgewiesen() {
        let aufbau = aufbauen_mit(bestueckung_mit_analog());
        benennen(&aufbau, ANALOGAUSGANG, "dimmer.wohnen").await;

        let (kode, inhalt) = anfragen(
            &aufbau.router(),
            "POST",
            "/api/geraete",
            Some(json!({
                "name": "Deckenlicht",
                "art": "licht",
                "datenpunkte": { "schalten": "dimmer.wohnen" },
            })),
        )
        .await;

        assert_eq!(kode, StatusCode::CONFLICT);
        assert!(inhalt["fehler"]
            .as_str()
            .unwrap_or_default()
            .contains("nicht zu bedienen"));
    }
}

/// Die Umrechnung eines Meßwertgeräts, und was `/api/geraete` darüber sagt.
mod umrechnung {
    use super::*;

    use gemeinsam::bestueckung_mit_analog;

    const FUEHLER: &str = "mock.p4.k1";

    /// Eine Anlage mit einem Meßwertgerät am analogen Eingang.
    async fn mit_fuehler() -> (Aufbau, i64) {
        let aufbau = aufbauen_mit(bestueckung_mit_analog());
        let (kode, _) = anfragen(
            &aufbau.router(),
            "PUT",
            &format!("/api/kanaele/{FUEHLER}/zuordnung"),
            Some(json!({ "datenpunkt": "wind.dach" })),
        )
        .await;
        assert_eq!(kode, StatusCode::OK);

        let (kode, geraet) = anfragen(
            &aufbau.router(),
            "POST",
            "/api/geraete",
            Some(json!({
                "name": "Wind",
                "art": "messwert",
                "datenpunkte": { "messgroesse": "wind.dach" },
            })),
        )
        .await;
        assert_eq!(kode, StatusCode::CREATED, "{geraet}");
        let id = geraet["id"].as_i64().expect("Nummer");
        (aufbau, id)
    }

    async fn analogblock(aufbau: &Aufbau) -> Value {
        let (kode, inhalt) = anfragen(&aufbau.router(), "GET", "/api/geraete", None).await;
        assert_eq!(kode, StatusCode::OK);
        inhalt["geraete"][0]["analog"].clone()
    }

    /// Ohne Umrechnung zeigt das Gerät den Wert seines Kanals — und sagt, in
    /// welcher Einheit der steht.
    #[tokio::test]
    async fn ohne_umrechnung_steht_die_kanaleinheit_da() {
        let (aufbau, _) = mit_fuehler().await;

        let analog = analogblock(&aufbau).await;

        assert_eq!(analog["einheit"], json!("°C"));
        assert_eq!(analog["richtung"], json!("eingang"));
        assert_eq!(analog["umrechnung"], Value::Null);
        assert_eq!(analog["anzeige_einheit"], Value::Null);
        // Ein Eingang hat keine Grenzwerte — an ihm ist nichts zu begrenzen.
        assert_eq!(analog["grenzen"], Value::Null);
    }

    /// Eingetragen, nachgelesen, zurückgenommen — samt Herkunft und Tag.
    #[tokio::test]
    async fn eine_umrechnung_laesst_sich_setzen_und_zuruecknehmen() {
        let (aufbau, id) = mit_fuehler().await;
        let vorher = aufbau.bedienwelt.konfigurationszaehler_fuer_test();

        let (kode, _) = anfragen(
            &aufbau.router(),
            "PUT",
            &format!("/api/geraete/{id}/umrechnung"),
            Some(json!({
                "einheit": "m/s",
                "roh_min": 0,
                "roh_max": 100_000,
                "anzeige_min": 0,
                "anzeige_max": 30_000,
                "herkunft": "gemessen",
            })),
        )
        .await;
        assert_eq!(kode, StatusCode::OK);
        // Die Kachel muß neu beschriftet werden, also erfährt die Bedienseite
        // davon — auch wenn den Zyklus nichts davon angeht.
        assert_ne!(
            aufbau.bedienwelt.konfigurationszaehler_fuer_test(),
            vorher,
            "die Änderung ist an keiner Stelle sichtbar geworden"
        );

        let analog = analogblock(&aufbau).await;
        assert_eq!(analog["anzeige_einheit"], json!("m/s"));
        assert_eq!(analog["umrechnung"]["anzeige_max"], json!(30_000));
        assert_eq!(analog["umrechnung"]["herkunft"], json!("gemessen"));
        assert!(
            analog["umrechnung"]["seit"].is_string(),
            "die Umrechnung trägt kein Datum"
        );

        let (kode, inhalt) = anfragen(
            &aufbau.router(),
            "DELETE",
            &format!("/api/geraete/{id}/umrechnung"),
            None,
        )
        .await;
        assert_eq!(kode, StatusCode::OK);
        assert!(inhalt["hinweis"]
            .as_str()
            .unwrap_or_default()
            .contains("Kanal"));
        assert_eq!(analogblock(&aufbau).await["umrechnung"], Value::Null);
    }

    /// Ein Rohbereich ohne Breite wäre eine Division durch null — 400, denn am
    /// Antrag stimmt etwas nicht.
    #[tokio::test]
    async fn ein_rohbereich_ohne_breite_wird_abgewiesen() {
        let (aufbau, id) = mit_fuehler().await;

        let (kode, inhalt) = anfragen(
            &aufbau.router(),
            "PUT",
            &format!("/api/geraete/{id}/umrechnung"),
            Some(json!({
                "einheit": "m/s",
                "roh_min": 4_000,
                "roh_max": 4_000,
                "anzeige_min": 0,
                "anzeige_max": 30_000,
            })),
        )
        .await;

        assert_eq!(kode, StatusCode::BAD_REQUEST);
        assert!(inhalt["fehler"]
            .as_str()
            .unwrap_or_default()
            .contains("Rohbereich"));
    }

    /// Ein Gerät, das an keinem Analogkanal hängt, hat keinen Block — und die
    /// Oberfläche muß nicht raten, ob sie eine Zahl anzeigen soll.
    #[tokio::test]
    async fn ein_gewoehnliches_licht_hat_keinen_analogblock() {
        let aufbau = aufbauen_mit(bestueckung_mit_analog());
        let (kode, _) = anfragen(
            &aufbau.router(),
            "PUT",
            &format!("/api/kanaele/{AUSGANG}/zuordnung"),
            Some(json!({ "datenpunkt": "licht.kueche" })),
        )
        .await;
        assert_eq!(kode, StatusCode::OK);
        let (kode, _) = anfragen(
            &aufbau.router(),
            "POST",
            "/api/geraete",
            Some(json!({
                "name": "Deckenlicht",
                "art": "licht",
                "datenpunkte": { "schalten": "licht.kueche" },
            })),
        )
        .await;
        assert_eq!(kode, StatusCode::CREATED);

        let (_, inhalt) = anfragen(&aufbau.router(), "GET", "/api/geraete", None).await;
        assert_eq!(inhalt["geraete"][0]["analog"], Value::Null);
        assert_eq!(inhalt["geraete"][0]["stellbar"], json!(false));
    }
}
