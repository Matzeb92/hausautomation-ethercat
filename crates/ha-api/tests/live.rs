//! Test des WebSockets: **Zustandsaenderungen erreichen alle verbundenen
//! Clients, ohne dass der Browser fragt.**
//!
//! Anders als die REST-Tests laeuft hier der echte Server auf einem echten
//! Socket, mit einem echten WebSocket-Client als Gegenstelle. Der Weg vom
//! veroeffentlichten Stand ueber den Abholtakt bis zur Nachricht im Browser
//! laesst sich sonst nicht als Ganzes pruefen.
//!
//! Der Buszyklus ist dabei durch den `Veroeffentlicher` vertreten: der Test
//! legt einen Stand hin, genau wie der Zyklus es nach einem Takt tut.

mod gemeinsam;

use std::net::{SocketAddr, TcpListener};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

use gemeinsam::{ANDERER_AUSGANG, AUSGANG};

/// So lange wird auf eine Nachricht gewartet. Grosszuegig gegenueber dem
/// Abholtakt von 20 ms, damit eine ausgelastete Testmaschine nicht faelschlich
/// durchfaellt.
const GEDULD: Duration = Duration::from_secs(5);

/// Sucht einen freien Port, indem er ihn kurz belegt und wieder freigibt.
fn freier_port() -> SocketAddr {
    let horcher = TcpListener::bind("127.0.0.1:0").expect("Port frei");
    horcher.local_addr().expect("Adresse")
}

/// Die naechste Nachricht, die den Test angeht.
///
/// **Uebersprungen werden die Zeitplan-Nachrichten.** Der Taktgeber legt jede
/// Sekunde seine Sicht hin, und wer auf eine Aenderung oder eine Ablehnung
/// wartet, soll nicht darueber stolpern. Wer sie meint, liest sie mit
/// [`naechste_zeitplannachricht`].
async fn naechste_nachricht(
    strom: &mut (impl StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin),
) -> Value {
    loop {
        let nachricht = naechste_rohe_nachricht(strom).await;
        if nachricht["art"] != json!("zeitplaene") {
            return nachricht;
        }
    }
}

/// Die naechste Nachricht ueber die Zeitplaene.
#[allow(dead_code)]
async fn naechste_zeitplannachricht(
    strom: &mut (impl StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin),
) -> Value {
    loop {
        let nachricht = naechste_rohe_nachricht(strom).await;
        if nachricht["art"] == json!("zeitplaene") {
            return nachricht;
        }
    }
}

async fn naechste_rohe_nachricht(
    strom: &mut (impl StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin),
) -> Value {
    loop {
        let nachricht = tokio::time::timeout(GEDULD, strom.next())
            .await
            .expect("innerhalb der Geduld eine Nachricht")
            .expect("Verbindung steht")
            .expect("Nachricht lesbar");

        if let Message::Text(text) = nachricht {
            return serde_json::from_str(&text).expect("JSON");
        }
        // Ping und Pong ueberspringen.
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn aenderungen_erreichen_den_client_ohne_dass_er_fragt() {
    let mut aufbau = gemeinsam::aufbauen();
    let adresse = freier_port();

    let bedienwelt = Arc::clone(&aufbau.bedienwelt);
    let weiterlaufen = Arc::new(AtomicBool::new(true));
    let signal = Arc::clone(&weiterlaufen);
    let horcher = ha_api::adresse_belegen(adresse).expect("Adresse belegbar");
    thread::Builder::new()
        .name(String::from("testserver"))
        .spawn(move || {
            let _ = ha_api::bedienen(bedienwelt, horcher, signal);
        })
        .expect("Thread startbar");

    let (mut verbindung, _) = verbinden(adresse).await;

    // Beim Verbinden das Vollbild: alle bekannten Werte auf einmal.
    let vollbild = naechste_nachricht(&mut verbindung).await;
    assert_eq!(vollbild["art"], json!("vollbild"));
    assert_eq!(vollbild["stand"], json!(0));
    assert_eq!(vollbild["werte"], json!({}));

    // Der "Buszyklus" schaltet.
    aufbau.melden(AUSGANG, true);

    let aenderung = naechste_nachricht(&mut verbindung).await;
    assert_eq!(aenderung["art"], json!("aenderung"));
    assert_eq!(aenderung["werte"], json!({ AUSGANG: true }));
    assert!(aenderung["stand"].as_u64().unwrap_or(0) > 0);

    // Nur der Unterschied geht ueber die Leitung, nicht der ganze Zustand.
    aufbau.melden(ANDERER_AUSGANG, false);
    let aenderung = naechste_nachricht(&mut verbindung).await;
    assert_eq!(aenderung["werte"], json!({ ANDERER_AUSGANG: false }));

    // Ein zweiter Client bekommt beim Verbinden den vollstaendigen Stand —
    // nicht nur, was seit seinem Erscheinen passiert ist.
    let (mut zweiter, _) = verbinden(adresse).await;
    let vollbild = naechste_nachricht(&mut zweiter).await;
    assert_eq!(vollbild["art"], json!("vollbild"));
    assert_eq!(
        vollbild["werte"],
        json!({ AUSGANG: true, ANDERER_AUSGANG: false })
    );

    // Und beide sehen dieselbe naechste Aenderung.
    aufbau.melden(AUSGANG, false);
    for client in [&mut verbindung, &mut zweiter] {
        let aenderung = naechste_nachricht(client).await;
        assert_eq!(aenderung["werte"], json!({ AUSGANG: false }));
    }
}

async fn verbinden(
    adresse: SocketAddr,
) -> (
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    tokio_tungstenite::tungstenite::handshake::client::Response,
) {
    let ziel = format!("ws://{adresse}/ws");
    let bis = tokio::time::Instant::now() + GEDULD;

    loop {
        match tokio_tungstenite::connect_async(ziel.clone()).await {
            Ok(verbunden) => return verbunden,
            Err(fehler) if tokio::time::Instant::now() < bis => {
                // Der Server im anderen Thread ist noch nicht so weit.
                let _ = fehler;
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Err(fehler) => panic!("Verbindung zu {ziel} nicht moeglich: {fehler}"),
        }
    }
}

/// **Der Vertrag, auf den die Kalibrierung baut:** die bestromte Zeit steht im
/// Antriebsstand, den der Browser ohnehin bekommt.
///
/// Die Fahrdauermessung in `kalibrierung.js` nimmt die Differenz zweier
/// Ablesungen dieser Felder. Fehlten sie — oder hiessen sie anders —, maesse
/// sie stumm nichts und traege am Ende eine Null ein.
#[tokio::test(flavor = "multi_thread")]
async fn der_antriebsstand_traegt_die_bestromte_zeit() {
    let mut aufbau = gemeinsam::aufbauen();
    let adresse = freier_port();

    let bedienwelt = Arc::clone(&aufbau.bedienwelt);
    let weiterlaufen = Arc::new(AtomicBool::new(true));
    let signal = Arc::clone(&weiterlaufen);
    let horcher = ha_api::adresse_belegen(adresse).expect("Adresse belegbar");
    thread::Builder::new()
        .name(String::from("testserver-antriebe"))
        .spawn(move || {
            let _ = ha_api::bedienen(bedienwelt, horcher, signal);
        })
        .expect("Thread startbar");

    let (mut verbindung, _) = verbinden(adresse).await;
    let _vollbild = naechste_nachricht(&mut verbindung).await;

    // Ein Antrieb ohne Fahrdauer — also ohne Position —, der gerade acht
    // Sekunden abwaerts bestromt wurde. Genau die Lage waehrend einer Messung.
    aufbau.antriebe_melden(
        &[ha_kern::verteilung::Antriebsstand {
            lage: ha_kern::fahrstrecke::Positionslage::default(),
            ziel: None,
            bestromt_auf: Duration::ZERO,
            bestromt_ab: Duration::from_millis(8_000),
            richtung: Some(ha_kern::befehl::Fahrtrichtung::Ab),
        }],
        &["rollladen.sued.auf"],
    );

    let nachricht = naechste_nachricht(&mut verbindung).await;
    let antrieb = &nachricht["antriebe"][0];
    assert_eq!(
        antrieb["bestromt_ab_ms"],
        json!(8_000),
        "die bestromte Zeit fehlt im Antriebsstand: {nachricht}"
    );
    assert_eq!(antrieb["bestromt_auf_ms"], json!(0));
    // Und sie steht **neben** der Position, nicht an ihrer Stelle: gemessen
    // wird gerade der Antrieb, der noch keine hat.
    assert_eq!(antrieb["position_prozent"], Value::Null);
    // Mit dem Grund daneben, und zwar live: eine Busstörung macht aus einer
    // bekannten Position eine unbekannte, während die Bedienseite offen steht.
    // Käme der Grund nur beim Laden mit, stünde dort danach ein Strich ohne
    // Erklärung.
    assert_eq!(antrieb["position_grund"], json!("nie-referenziert"));
    // Und er traegt seinen Namen: darueber findet die Oberflaeche ihn wieder,
    // nicht ueber den Platz in der Liste.
    assert_eq!(antrieb["antrieb"], json!("rollladen.sued.auf"));
}

/// **Der Grund einer Ablehnung erreicht den Browser.**
///
/// Bis hierher war eine abgelehnte Bedienung nur eine Zahl in
/// `Betriebszaehler::abgelehnte_befehle` — am Panel blieb ein Bedienelement
/// stehen, und niemand erfuhr, woran es lag. Der Zaehler sagt **dass**, dieser
/// Weg sagt **warum**.
///
/// Geprueft wird der ganze Weg: der Vermerk aus dem Takt, der Abholtakt der
/// Bedien-Welt und die Nachricht auf der Leitung.
#[tokio::test(flavor = "multi_thread")]
async fn der_grund_einer_ablehnung_erreicht_den_client() {
    let mut aufbau = gemeinsam::aufbauen();
    let adresse = freier_port();

    let bedienwelt = Arc::clone(&aufbau.bedienwelt);
    let weiterlaufen = Arc::new(AtomicBool::new(true));
    let signal = Arc::clone(&weiterlaufen);
    let horcher = ha_api::adresse_belegen(adresse).expect("Adresse belegbar");
    thread::Builder::new()
        .name(String::from("testserver"))
        .spawn(move || {
            let _ = ha_api::bedienen(bedienwelt, horcher, signal);
        })
        .expect("Thread startbar");

    let (mut verbindung, _) = verbinden(adresse).await;
    let vollbild = naechste_nachricht(&mut verbindung).await;
    assert_eq!(vollbild["art"], json!("vollbild"));

    // Der „Buszyklus" lehnt ab — mit demselben Wortlaut, den die
    // Sicherheitsschicht benutzt.
    aufbau.ablehnungen.vermerken(
        "der Ausgang gehört zu einem Antrieb und lässt sich nur fahren, nicht schalten",
        AUSGANG,
    );

    let meldung = naechste_nachricht(&mut verbindung).await;
    assert_eq!(meldung["art"], json!("ablehnung"));
    assert_eq!(
        meldung["grund"],
        json!("der Ausgang gehört zu einem Antrieb und lässt sich nur fahren, nicht schalten"),
        "der Grund fehlt oder ist verstuemmelt: {meldung}"
    );
    // Wem der Befehl galt: ohne das muesste der Bediener in einer Anlage mit
    // zweihundert Kanaelen raten, welcher gemeint war.
    assert_eq!(meldung["datenpunkt"], json!(AUSGANG));
    assert_eq!(meldung["stand"], json!(1));
    assert_eq!(meldung["uebersprungen"], json!(0));

    // Eine zweite Ablehnung ist eine zweite Meldung — sie ersetzt die erste
    // nicht. Am Panel stapeln sich beide, wie `docs/gestaltung.md` es verlangt.
    aufbau
        .ablehnungen
        .vermerken("der Datenpunkt gehört zu keinem Antrieb", ANDERER_AUSGANG);

    let zweite = naechste_nachricht(&mut verbindung).await;
    assert_eq!(zweite["art"], json!("ablehnung"));
    assert_eq!(zweite["datenpunkt"], json!(ANDERER_AUSGANG));
    assert_eq!(zweite["stand"], json!(2));
}
