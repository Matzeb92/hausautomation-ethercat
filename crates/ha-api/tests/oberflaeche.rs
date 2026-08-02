//! Tests der Auslieferung der Weboberflaeche.
//!
//! Wichtig ist nicht, was in den Dateien steht — das prueft der Browser. Wichtig
//! ist, dass sie ueberhaupt ankommen, dass der Auffanghandler keinen
//! `/api`-Weg verdeckt und dass ein unbekannter Weg nicht heimlich etwas
//! anderes ausliefert.

mod gemeinsam;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use tower::ServiceExt;

use gemeinsam::aufbauen;

async fn holen(router: &Router, pfad: &str) -> (StatusCode, String, String) {
    let anfrage = Request::builder()
        .method("GET")
        .uri(pfad)
        .body(Body::empty())
        .expect("Anfrage baubar");

    let antwort = router
        .clone()
        .oneshot(anfrage)
        .await
        .expect("Router antwortet");

    let kode = antwort.status();
    let typ = antwort
        .headers()
        .get("content-type")
        .and_then(|wert| wert.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let rohdaten = antwort
        .into_body()
        .collect()
        .await
        .expect("Koerper lesbar")
        .to_bytes();

    (kode, typ, String::from_utf8_lossy(&rohdaten).into_owned())
}

#[tokio::test]
async fn die_wurzel_liefert_die_oberflaeche() {
    let router = aufbauen().router();

    let (kode, typ, inhalt) = holen(&router, "/").await;
    assert_eq!(kode, StatusCode::OK);
    assert!(typ.starts_with("text/html"), "Inhaltstyp war {typ}");
    assert!(inhalt.contains("<title>Zuhause</title>"));
    assert!(inhalt.contains("/js/haupt.js"));
}

#[tokio::test]
async fn stilvorlagen_und_module_werden_ausgeliefert() {
    let router = aufbauen().router();

    let (kode, typ, inhalt) = holen(&router, "/gestaltung.css").await;
    assert_eq!(kode, StatusCode::OK);
    assert!(typ.starts_with("text/css"), "Inhaltstyp war {typ}");
    // Die Farbpalette ist verbindlich. Faehrt sie hier nicht mit, sieht das
    // Panel anders aus als `docs/gestaltung.md` vorgibt.
    assert!(inhalt.contains("--licht-grund"));

    let (kode, typ, inhalt) = holen(&router, "/js/zustand.js").await;
    assert_eq!(kode, StatusCode::OK);
    assert!(typ.starts_with("text/javascript"), "Inhaltstyp war {typ}");
    assert!(inhalt.contains("zustandAbleiten"));
}

/// Jedes Modul, das `haupt.js` mitbringt, muss auch abrufbar sein — ein
/// fehlender Eintrag in der Dateitabelle bliebe sonst bis zum ersten Aufruf am
/// Panel unbemerkt.
#[tokio::test]
async fn alle_module_der_oberflaeche_sind_abrufbar() {
    let router = aufbauen().router();

    for modul in [
        "haupt",
        "api",
        "befehle",
        "bedienung",
        "konfiguration",
        "meldung",
        "thema",
        "verbindung",
        "zustand",
    ] {
        let (kode, _, _) = holen(&router, &format!("/js/{modul}.js")).await;
        assert_eq!(kode, StatusCode::OK, "/js/{modul}.js fehlt");
    }
}

#[tokio::test]
async fn ein_unbekannter_weg_endet_in_404() {
    let router = aufbauen().router();

    let (kode, _, _) = holen(&router, "/gibtsnicht.js").await;
    assert_eq!(kode, StatusCode::NOT_FOUND);

    // Der Entwurf liegt im selben Verzeichnisbaum, gehoert aber nicht in die
    // Auslieferung.
    let (kode, _, _) = holen(&router, "/entwurf/Hausautomation-Oberflaeche.png").await;
    assert_eq!(kode, StatusCode::NOT_FOUND);
}

/// Die Pruefseite gehoert zum Entwicklungsstand — und nur dorthin.
///
/// Beide Faelle stehen hier, damit die Zusage in beide Richtungen geprueft ist:
/// `cargo test` fuehrt den ersten aus, `cargo test --release` den zweiten.
#[cfg(debug_assertions)]
#[tokio::test]
async fn die_pruefseite_gehoert_zum_entwicklungsstand() {
    let router = aufbauen().router();

    let (kode, typ, inhalt) = holen(&router, "/pruefung.html").await;
    assert_eq!(kode, StatusCode::OK);
    assert!(typ.starts_with("text/html"), "Inhaltstyp war {typ}");
    assert!(inhalt.contains("/js/pruefung.js"));

    let (kode, _, _) = holen(&router, "/js/pruefung.js").await;
    assert_eq!(kode, StatusCode::OK);
}

#[cfg(not(debug_assertions))]
#[tokio::test]
async fn die_pruefseite_fehlt_im_betriebsstand() {
    let router = aufbauen().router();

    let (kode, _, _) = holen(&router, "/pruefung.html").await;
    assert_eq!(kode, StatusCode::NOT_FOUND);

    let (kode, _, _) = holen(&router, "/js/pruefung.js").await;
    assert_eq!(kode, StatusCode::NOT_FOUND);
}

/// Der Auffanghandler darf die API nicht verdecken.
#[tokio::test]
async fn die_api_bleibt_erreichbar() {
    let router = aufbauen().router();

    let (kode, typ, _) = holen(&router, "/api/gesundheit").await;
    assert_eq!(kode, StatusCode::OK);
    assert!(typ.starts_with("application/json"), "Inhaltstyp war {typ}");
}
