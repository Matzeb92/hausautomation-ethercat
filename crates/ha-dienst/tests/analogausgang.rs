//! Ein Grenzwert aus der Oberflaeche begrenzt einen echten Ausgang — durch
//! alle Schichten.
//!
//! Mock-Bus, Konfigurationsdatenbank, Router, Bedien-Welt, Konfigurationspost,
//! Zyklus und Sicherheitsschicht so verdrahtet wie im laufenden Programm.
//! Geprueft wird **der Weg**, nicht die Regel: dass Sicherheitsregel 5 kappt,
//! steht in den Tests von `ha-sicherheit`; hier steht, dass die Zahl, die der
//! Nutzer eintraegt, ohne weiteres Zutun dort ankommt, wo gekappt wird.
//!
//! # Warum ueber den Router und nicht ueber die Datenbank
//!
//! Weil genau dazwischen die Naht liegt, die in diesem Projekt schon dreimal
//! gerissen ist: die Fahrpaare kamen anfangs nur ueber die Konfigurationspost,
//! `geraet_anlegen` schickte den neuen Stand nicht hinunter, der Import ebenso.
//! Jedes Mal sah die Datenbank richtig aus, jedes Mal wirkte die Aenderung erst
//! nach einem Neustart oder nach der naechsten, unbeteiligten Aenderung — und
//! jedes Mal haette ein Test, der die Zahl selbst in den Zyklus stellt, gruen
//! gestanden.
//!
//! Deshalb ruft kein Test hier `stand_senden`. Zwischen dem Eintrag und dem
//! Takt liegt nichts als der Handler, den auch der Browser trifft.
//!
//! # Warum der Befehl hier durch die Befehlsqueue kommt und nicht ueber das
//! Geraet
//!
//! Weil hier der **Kanal** die Sache ist. Ein Bedienweg ueber das Geraet gibt
//! es (`POST /api/geraete/{id}/stellen`, geprueft in `dimmbares_licht.rs`);
//! beide muenden in dieselbe Queue, denn `ha-api` kann kein Schreibrecht
//! herstellen und erreicht die Sicherheitsschicht ausschliesslich hierueber.
//! Fuer die Grenzen ist der kuerzere Weg der schaerfere Test: er laesst
//! zwischen Eintrag und Klemme nichts stehen als das, worum es geht.

mod gemeinsam;

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use serde_json::{json, Value};
use tower::ServiceExt;

use ha_api::Bedienwelt;
use ha_kern::befehl::Befehl;
use ha_kern::datenpunkt::{DatenpunktId, Tausendstel, Wert};

use gemeinsam::ANALOGAUSGANG;

/// Der Name, unter dem `aufbauen_mit_analogausgang` den Kanal benennt.
const DIMMER: &str = "dimmer.wohnen";

/// Schickt eine Anfrage in denselben Router, den `main.rs` aufspannt.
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

/// Was der Mock am Ausgang fuehrt — der Istwert aus dem Prozessabbild, nicht
/// der Sollwert der Sicherheitsschicht.
fn am_ausgang(anlage: &gemeinsam::Anlage) -> Option<Wert> {
    anlage.zyklus.abbild().lesen(&DatenpunktId::neu(DIMMER))
}

/// Stellt den Dimmer — auf dem Weg, den auch ein Bedienelement naehme.
fn befehlen(anlage: &gemeinsam::Anlage, wert: Wert) {
    anlage
        .absender
        .senden(Befehl::Schalten {
            datenpunkt: DatenpunktId::neu(DIMMER),
            wert,
        })
        .expect("Empfaenger lebt");
}

/// Eine laufende Anlage mit einem Dimmer und der Bedien-Welt daneben.
///
/// `bereich` ist der Stand der Datenbank **vor** dem ersten Takt: `None` fuer
/// einen Ausgang, fuer den nie jemand Grenzen eingetragen hat.
fn dimmeranlage(bereich: Option<(i32, i32)>) -> (gemeinsam::Anlage, Arc<Bedienwelt>) {
    let mut anlage = gemeinsam::aufbauen_mit_analogausgang(bereich, None);
    let welt = gemeinsam::bedienwelt_bauen(&mut anlage);
    (anlage, welt)
}

/// **Der Test, um dessentwillen es diese Datei gibt.**
///
/// Zwischen dem `PUT` und dem Takt liegt nichts: kein Neustart, kein Scan,
/// keine zweite Aenderung, kein Griff des Tests in den Zyklus.
#[tokio::test]
async fn eine_frisch_gesetzte_grenze_kommt_ohne_weiteres_zutun_am_ausgang_an() {
    let (mut anlage, welt) = dimmeranlage(None);
    let router = ha_api::wege(Arc::clone(&welt));

    // Vorher: der Ausgang ist als Analogausgang bekannt, hat aber keinen
    // Bereich — er nimmt keinen Wert an und steht auf null.
    befehlen(&anlage, prozent(50));
    anlage.zyklus.schritt().expect("Takt");
    assert_eq!(
        am_ausgang(&anlage),
        Some(Wert::Analog(Tausendstel::NULL)),
        "ohne eingetragene Grenzen darf kein Wert am Ausgang stehen"
    );
    assert_eq!(
        anlage.zaehler.abgelehnte_befehle(),
        1,
        "der Befehl wurde nicht abgelehnt, sondern stillschweigend verschluckt"
    );

    // Der Nutzer traegt in der Oberflaeche 0–60 % ein.
    let kode = anfragen(
        &router,
        "PUT",
        &format!("/api/kanaele/{ANALOGAUSGANG}/grenzen"),
        Some(json!({ "min": 0, "max": 60_000 })),
    )
    .await;
    assert_eq!(kode, StatusCode::OK);

    // Und stellt den Dimmer auf 80 %. Ein einziger Takt danach steht die
    // gekappte Zahl im Prozessabbild des Mock.
    befehlen(&anlage, prozent(80));
    anlage.zyklus.schritt().expect("Takt");

    assert_eq!(
        am_ausgang(&anlage),
        Some(prozent(60)),
        "die frisch eingetragene Grenze ist nicht bis zur Klemme gekommen"
    );
    assert_eq!(
        anlage.zaehler.abgelehnte_befehle(),
        1,
        "der Befehl wurde abgelehnt, obwohl die Grenzen jetzt stehen"
    );
}

/// Enger gestellte Grenzen wirken auch auf einen **stehenden** Ausgang.
///
/// Niemand befiehlt hier etwas nach dem `PUT`. Wuerde erst beim naechsten
/// Befehl gekappt, stuenden am Draht weiterhin 80 % — ein Wert ausserhalb der
/// Grenzen, die der Nutzer gerade eingetragen hat, und keine Bedienung, die
/// ihn wieder hineinbraechte.
#[tokio::test]
async fn enger_gestellte_grenzen_ziehen_einen_stehenden_ausgang_nach() {
    let (mut anlage, welt) = dimmeranlage(Some((0, 100_000)));
    let router = ha_api::wege(Arc::clone(&welt));

    befehlen(&anlage, prozent(80));
    anlage.zyklus.schritt().expect("Takt");
    assert_eq!(am_ausgang(&anlage), Some(prozent(80)));

    let kode = anfragen(
        &router,
        "PUT",
        &format!("/api/kanaele/{ANALOGAUSGANG}/grenzen"),
        Some(json!({ "min": 0, "max": 60_000 })),
    )
    .await;
    assert_eq!(kode, StatusCode::OK);

    anlage.zyklus.schritt().expect("Takt");
    assert_eq!(
        am_ausgang(&anlage),
        Some(prozent(60)),
        "der stehende Ausgang wurde nicht nachgezogen"
    );
}

/// Zurueckgenommene Grenzen nehmen dem Ausgang seinen Wert.
///
/// Die unbequeme Seite derselben Zusage: ohne eingetragenen Bereich gibt es
/// nichts, wogegen begrenzt werden koennte, und dann fuehrt der Ausgang
/// nichts. Der Endpunkt sagt das im Hinweis, damit niemand einen Defekt sucht
/// — hier steht, dass es auch wirklich geschieht.
#[tokio::test]
async fn zurueckgenommene_grenzen_lassen_den_ausgang_auf_null_fallen() {
    let (mut anlage, welt) = dimmeranlage(Some((0, 100_000)));
    let router = ha_api::wege(Arc::clone(&welt));

    befehlen(&anlage, prozent(80));
    anlage.zyklus.schritt().expect("Takt");
    assert_eq!(am_ausgang(&anlage), Some(prozent(80)));

    let kode = anfragen(
        &router,
        "DELETE",
        &format!("/api/kanaele/{ANALOGAUSGANG}/grenzen"),
        None,
    )
    .await;
    assert_eq!(kode, StatusCode::OK);

    anlage.zyklus.schritt().expect("Takt");
    assert_eq!(
        am_ausgang(&anlage),
        Some(Wert::Analog(Tausendstel::NULL)),
        "der Ausgang fuehrt weiter einen Wert, den keine Grenze mehr deckt"
    );

    // Und er nimmt auch keinen neuen mehr an.
    befehlen(&anlage, prozent(30));
    anlage.zyklus.schritt().expect("Takt");
    assert_eq!(am_ausgang(&anlage), Some(Wert::Analog(Tausendstel::NULL)));
    assert_eq!(anlage.zaehler.abgelehnte_befehle(), 1);
}
