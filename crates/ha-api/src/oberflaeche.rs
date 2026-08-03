//! Auslieferung der Weboberflaeche.
//!
//! Die Dateien liegen im Quellbaum unter `web/oberflaeche/` und werden beim
//! Uebersetzen **eingebettet**. Das hat drei Gruende, und keiner davon ist
//! Bequemlichkeit:
//!
//! - Der Betriebsstand ist nach `docs/betrieb.md` ein Paket, und die
//!   systemd-Unit startet ein Binary. Ein Programm, das zusaetzlich ein
//!   Verzeichnis am richtigen Ort braucht, hat eine Abhaengigkeit, die erst im
//!   Betrieb auffaellt — und dann als leere Seite am Wandpanel.
//! - Ausgeliefert wird ausschliesslich, was in der Tabelle unten steht. Es gibt
//!   keinen Pfad, den ein Client zusammensetzen koennte, und damit auch keine
//!   Pfaddurchquerung. `web/entwurf/` kann gar nicht versehentlich mitgehen.
//! - Keine neue Abhaengigkeit.
//!
//! Der Preis ist ein Neustart nach jeder Aenderung an der Oberflaeche. Cargo
//! merkt die Aenderung von selbst: Dateien aus `include_str!` stehen in den
//! Abhaengigkeiten des Uebersetzungslaufs.

use axum::http::{header, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

/// Eine ausgelieferte Datei.
struct Datei {
    /// Der Weg, unter dem sie erreichbar ist.
    weg: &'static str,
    /// Der Inhaltstyp mitsamt Zeichensatz.
    typ: &'static str,
    inhalt: &'static str,
}

const HTML: &str = "text/html; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";
const JS: &str = "text/javascript; charset=utf-8";
const SVG: &str = "image/svg+xml; charset=utf-8";

/// Alles, was ausgeliefert wird. Eine neue Datei gehoert hier hinein.
const DATEIEN: &[Datei] = &[
    Datei {
        weg: "/index.html",
        typ: HTML,
        inhalt: include_str!("../../../web/oberflaeche/index.html"),
    },
    // Ohne diesen Eintrag fragt jeder Browser nach dem Sinnbild fuers Tab und
    // bekommt eine 404. Verwiesen wird darauf in jeder Seite; wer nur
    // /favicon.ico kennt, geht weiterhin leer aus — das betrifft keinen
    // Browser, der dieses Panel bedient.
    Datei {
        weg: "/favicon.svg",
        typ: SVG,
        inhalt: include_str!("../../../web/oberflaeche/favicon.svg"),
    },
    Datei {
        weg: "/gestaltung.css",
        typ: CSS,
        inhalt: include_str!("../../../web/oberflaeche/gestaltung.css"),
    },
    Datei {
        weg: "/oberflaeche.css",
        typ: CSS,
        inhalt: include_str!("../../../web/oberflaeche/oberflaeche.css"),
    },
    Datei {
        weg: "/js/haupt.js",
        typ: JS,
        inhalt: include_str!("../../../web/oberflaeche/js/haupt.js"),
    },
    Datei {
        weg: "/js/api.js",
        typ: JS,
        inhalt: include_str!("../../../web/oberflaeche/js/api.js"),
    },
    Datei {
        weg: "/js/befehle.js",
        typ: JS,
        inhalt: include_str!("../../../web/oberflaeche/js/befehle.js"),
    },
    Datei {
        weg: "/js/bedienung.js",
        typ: JS,
        inhalt: include_str!("../../../web/oberflaeche/js/bedienung.js"),
    },
    Datei {
        weg: "/js/konfiguration.js",
        typ: JS,
        inhalt: include_str!("../../../web/oberflaeche/js/konfiguration.js"),
    },
    Datei {
        weg: "/js/meldung.js",
        typ: JS,
        inhalt: include_str!("../../../web/oberflaeche/js/meldung.js"),
    },
    Datei {
        weg: "/js/thema.js",
        typ: JS,
        inhalt: include_str!("../../../web/oberflaeche/js/thema.js"),
    },
    Datei {
        weg: "/js/verbindung.js",
        typ: JS,
        inhalt: include_str!("../../../web/oberflaeche/js/verbindung.js"),
    },
    Datei {
        weg: "/js/zustand.js",
        typ: JS,
        inhalt: include_str!("../../../web/oberflaeche/js/zustand.js"),
    },
];

/// Was nur der Entwicklungsstand ausliefert.
///
/// Die Pruefseite rechnet `js/zustand.js` im Browser durch — dieselbe Umgebung,
/// in der die echte Oberflaeche laeuft. Im Betriebsstand hat sie nichts zu
/// suchen: sie wird nie gebraucht und waere im Haus nur eine weitere Flaeche,
/// die antwortet. Ueber `debug_assertions` faellt mit dem Eintrag auch das
/// `include_str!` weg — im `--release`-Binary liegt sie also gar nicht erst.
#[cfg(debug_assertions)]
const ENTWICKLUNG: &[Datei] = &[
    Datei {
        weg: "/pruefung.html",
        typ: HTML,
        inhalt: include_str!("../../../web/oberflaeche/pruefung.html"),
    },
    Datei {
        weg: "/js/pruefung.js",
        typ: JS,
        inhalt: include_str!("../../../web/oberflaeche/js/pruefung.js"),
    },
];

#[cfg(not(debug_assertions))]
const ENTWICKLUNG: &[Datei] = &[];

/// Liefert eine Datei der Oberflaeche aus.
///
/// Haengt als Auffanghandler am Router und greift damit erst, wenn kein
/// `/api`-Weg gepasst hat. Ein unbekannter Weg endet in 404 — die Oberflaeche
/// braucht keinen Auffangpfad, weil sie ihre Ansichten ueber den Anker
/// unterscheidet und nicht ueber den Pfad.
pub(crate) async fn ausliefern(uri: Uri) -> Response {
    let weg = match uri.path() {
        "/" => "/index.html",
        sonst => sonst,
    };

    match DATEIEN
        .iter()
        .chain(ENTWICKLUNG.iter())
        .find(|datei| datei.weg == weg)
    {
        Some(datei) => (
            [
                (header::CONTENT_TYPE, datei.typ),
                // Die Oberflaeche steckt im Binary. Nach einem Update darf das
                // Panel nicht die alte Fassung aus seinem Zwischenspeicher
                // zeigen — es haengt an der Wand, und niemand leert dort
                // Zwischenspeicher.
                (header::CACHE_CONTROL, "no-cache"),
            ],
            datei.inhalt,
        )
            .into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "fehler": format!("{weg} gibt es nicht") })),
        )
            .into_response(),
    }
}
