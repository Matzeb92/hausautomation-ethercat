//! Tests der Auslieferung der Weboberflaeche.
//!
//! Wichtig ist nicht, was in den Dateien steht — das prueft der Browser. Wichtig
//! ist, dass sie ueberhaupt ankommen, dass der Auffanghandler keinen
//! `/api`-Weg verdeckt und dass ein unbekannter Weg nicht heimlich etwas
//! anderes ausliefert.

mod gemeinsam;

use std::fs;
use std::path::Path;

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

/// Das Verzeichnis der Oberflaeche im Quellbaum.
const WURZEL: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/oberflaeche");

/// Was nur der Entwicklungsstand ausliefert. Dass es im Betriebsstand fehlt,
/// prueft `die_pruefseite_fehlt_im_betriebsstand`.
const NUR_ENTWICKLUNG: &[&str] = &["/pruefung.html", "/js/pruefung.js"];

/// Sammelt die Wege aller Dateien unter `web/oberflaeche/`.
fn wege_im_quellbaum(verzeichnis: &Path, vorsatz: &str, wege: &mut Vec<String>) {
    let eintraege = fs::read_dir(verzeichnis).expect("Verzeichnis der Oberflaeche lesbar");
    for eintrag in eintraege {
        let eintrag = eintrag.expect("Eintrag lesbar");
        let ort = eintrag.path();
        let weg = format!("{vorsatz}/{}", eintrag.file_name().to_string_lossy());
        if ort.is_dir() {
            wege_im_quellbaum(&ort, &weg, wege);
        } else {
            wege.push(weg);
        }
    }
}

/// Womit ein Browser die Endung annimmt. Ein Modul mit falschem Inhaltstyp
/// wird nicht ausgefuehrt, sondern abgelehnt — die Seite bleibt leer, obwohl
/// die Antwort ankam.
fn erwartete_typen(weg: &str) -> &'static [&'static str] {
    match weg.rsplit_once('.') {
        // Beides ist ein JavaScript-MIME, beides fuehrt der Browser aus.
        Some((_, "js")) => &["text/javascript", "application/javascript"],
        Some((_, "css")) => &["text/css"],
        Some((_, "html")) => &["text/html"],
        Some((_, "svg")) => &["image/svg+xml"],
        _ => panic!("keine Erwartung fuer {weg} — Endung hier ergaenzen"),
    }
}

/// Jede Datei der Oberflaeche muss abrufbar sein **und** mit einem Inhaltstyp
/// ankommen, mit dem der Browser etwas anfangen kann.
///
/// Die Liste steht bewusst nicht hier, sondern kommt aus dem Quellbaum: ein
/// fehlender Eintrag in der Dateitabelle bliebe sonst bis zum ersten Aufruf am
/// Panel unbemerkt — ein neues Modul waere in einer Liste, die von Hand
/// gepflegt wird, an zwei Stellen zugleich vergessen.
///
/// Der Kode allein genuegt nicht: eine 404 traegt `application/json` und einen
/// Text, also durchaus eine Antwort. Erst der Inhaltstyp trennt „ausgeliefert“
/// von „irgendetwas kam zurueck“.
#[tokio::test]
async fn alle_module_der_oberflaeche_sind_abrufbar() {
    let router = aufbauen().router();

    let mut wege = Vec::new();
    wege_im_quellbaum(Path::new(WURZEL), "", &mut wege);
    wege.sort();
    assert!(!wege.is_empty(), "unter {WURZEL} liegt nichts");

    for weg in wege {
        if !cfg!(debug_assertions) && NUR_ENTWICKLUNG.contains(&weg.as_str()) {
            continue;
        }

        let (kode, typ, _) = holen(&router, &weg).await;
        assert_eq!(kode, StatusCode::OK, "{weg} fehlt in der Dateitabelle");

        let erwartet = erwartete_typen(&weg);
        assert!(
            erwartet.iter().any(|gut| typ.starts_with(gut)),
            "{weg} kam als {typ}, erwartet war eines von {erwartet:?}"
        );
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
