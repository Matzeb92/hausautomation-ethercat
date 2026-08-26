//! Der Empfaenger fuer die Betriebsmeldungen — aufgestellt genau einmal, hier.
//!
//! # Warum ueberhaupt Ebenen
//!
//! Bis hierher meldete das Programm mit `println!` und `eprintln!`. Am
//! Schreibtisch reicht das: man startet den Dienst, sieht die Zeilen laufen und
//! liest mit. Ein systemd-Dienst, den man nach acht Monaten befragt, ist etwas
//! anderes — dort ist die Frage nicht "was steht da gerade", sondern "was war
//! am 14. Maerz um kurz nach fuenf". Dafuer braucht eine Zeile eine Ebene, an
//! der sich filtern laesst, und Felder, nach denen sich suchen laesst.
//!
//! # Wer loggen darf
//!
//! Nur `ha-dienst` und `ha-api`. Die Crates der Echtzeit-Welt — `ha-laufzeit`,
//! `ha-kern`, `ha-sicherheit`, `ha-quellen`, `ha-klemmen` — fuehren `tracing`
//! nicht in ihrer Werkbank. Der Buszyklus **kann** deshalb nicht loggen, statt
//! es bloss nicht zu duerfen: ein `info!` im Takt scheitert dort an der
//! Uebersetzung.
//!
//! Was der Zyklus zu melden hat, reicht er ohnehin schon heraus — die
//! Busaufsicht, das Ablehnungsbuch, der Scanauftrag. Die Bedien-Welt holt es im
//! Abholtakt ab, und dort, nicht im Takt, wird daraus eine Zeile im Journal.
//!
//! # Die Stufen
//!
//! - `error` — der Prozess endet, oder etwas bleibt liegen, bis jemand hinsieht
//! - `warn`  — die Anlage laeuft weiter, aber nicht so, wie sie soll
//! - `info`  — was beim Anlauf gilt, und jedes Ereignis, das ein Mensch
//!   ausgeloest hat oder nachvollziehen koennen muss
//! - `debug` — Einzelheiten, die im Alltag niemanden interessieren

use std::io::IsTerminal;

use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::fmt;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// Die Umgebungsvariable, die dieses Programm liest. `RUST_LOG` gilt
/// ersatzweise mit — sie ist die gewohnte, und ein Dienst, der sie ignoriert,
/// verwirrt genau in dem Augenblick, in dem jemand einen Fehler sucht.
const EIGENE_VARIABLE: &str = "HA_LOG";

/// Die Vorgabe: alles Eigene ab `info`, der EtherCAT-Treiber erst ab `warn`.
///
/// `ethercrab` loggt auf `debug` und `trace` pro Rahmen. Das ist bei der
/// Fehlersuche am Bus Gold wert und im Dauerbetrieb eine Zumutung fuer das
/// Journal — bei 5 ms Takt sind das zweihunderttausend Zeilen je Stunde. Wer
/// sie braucht, holt sie sich mit `HA_LOG=info,ethercrab=trace`.
const VORGABE: &str = "info,ethercrab=warn";

/// Stellt den Empfaenger auf. Genau einmal, beim Start.
///
/// Nach dieser Zeile geht jedes `info!`, `warn!` und `error!` nach stderr —
/// unter systemd also ins Journal. Vorher abgesetzte Meldungen fallen ins
/// Leere; deshalb steht der Aufruf ganz vorn in `starten`.
pub fn einrichten() {
    let schichten = fmt::layer()
        // **Nach stderr, nicht nach stdout.** Betriebsmeldungen sind kein
        // Ergebnis, das jemand weiterverarbeitet. Was auf stdout geht, ist die
        // Antwort auf einen Kommandozeilenbefehl — heute genau eine, die von
        // `--pin-loeschen`, und die bleibt ein `println!`.
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal());

    let filter = filter_bauen(
        std::env::var(EIGENE_VARIABLE).ok().as_deref(),
        std::env::var("RUST_LOG").ok().as_deref(),
    );

    // Unter systemd ohne eigenen Zeitstempel: journald setzt seinen eigenen
    // davor, und zwei Uhrzeiten am Zeilenanfang sind keine Zusatzinformation,
    // sondern eine Stolperstelle beim Lesen. Am Schreibtisch fehlt der
    // Stempel sonst ganz — dort steht er also.
    if unter_systemd(std::env::var_os("JOURNAL_STREAM").is_some()) {
        tracing_subscriber::registry()
            .with(schichten.without_time())
            .with(filter)
            .init();
    } else {
        tracing_subscriber::registry()
            .with(schichten)
            .with(filter)
            .init();
    }
}

/// Baut den Filter aus den beiden Umgebungsvariablen.
///
/// Reihenfolge: die eigene sticht `RUST_LOG`, `RUST_LOG` sticht die Vorgabe.
/// Steht eine Angabe da, die sich nicht lesen laesst, gilt die Vorgabe —
/// **nicht** Stille. Ein Tippfehler in einer Umgebungsvariablen darf keinen
/// Dienst ergeben, der schweigt: das ist genau die Lage, in der jemand
/// stundenlang nach einem Fehler sucht, der nur nicht protokolliert wird.
fn filter_bauen(eigene: Option<&str>, rust_log: Option<&str>) -> Targets {
    eigene
        .or(rust_log)
        .and_then(|angabe| angabe.parse::<Targets>().ok())
        .unwrap_or_else(|| {
            VORGABE
                .parse()
                .unwrap_or_else(|_| Targets::new().with_default(LevelFilter::INFO))
        })
}

/// Laeuft dieser Prozess unter systemd?
///
/// `JOURNAL_STREAM` setzt systemd genau dann, wenn stdout oder stderr in das
/// Journal zeigen. Das ist die Frage, auf die es ankommt — nicht, ob irgendwo
/// ein systemd laeuft, sondern ob **diese** Ausgabe dort landet.
///
/// Als eigene Funktion mit Argument, damit sie sich pruefen laesst: die
/// Umgebung eines laufenden Tests umzustellen, ginge in einer Testsuite mit
/// mehreren Faeden schief.
fn unter_systemd(journal_stream_gesetzt: bool) -> bool {
    journal_stream_gesetzt
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ohne alles gilt die Vorgabe: eigenes ab `info`, `ethercrab` ab `warn`.
    #[test]
    fn ohne_umgebung_gilt_die_vorgabe() {
        let filter = filter_bauen(None, None);

        assert_eq!(filter.default_level(), Some(LevelFilter::INFO));
        let ethercrab = filter
            .iter()
            .find(|(ziel, _)| *ziel == "ethercrab")
            .map(|(_, stufe)| stufe);
        assert_eq!(ethercrab, Some(LevelFilter::WARN));
    }

    /// `HA_LOG` sticht `RUST_LOG`. Wer beides setzt, meint das eigene.
    #[test]
    fn die_eigene_variable_sticht_rust_log() {
        let filter = filter_bauen(Some("debug"), Some("error"));

        assert_eq!(filter.default_level(), Some(LevelFilter::DEBUG));
    }

    /// Ist nur `RUST_LOG` gesetzt, gilt sie. Sie ist die gewohnte, und ein
    /// Dienst, der sie stillschweigend ignoriert, verwirrt beim Fehlersuchen.
    #[test]
    fn rust_log_gilt_ersatzweise() {
        let filter = filter_bauen(None, Some("warn"));

        assert_eq!(filter.default_level(), Some(LevelFilter::WARN));
    }

    /// **Ein Tippfehler darf den Dienst nicht verstummen lassen.**
    ///
    /// Der schlimmste denkbare Ausgang waere eine Anlage, die nichts mehr
    /// meldet, weil in einer Unit-Datei „ifno" steht. Dann gilt die Vorgabe.
    #[test]
    fn eine_unlesbare_angabe_faellt_auf_die_vorgabe_zurueck() {
        let filter = filter_bauen(Some("ifno=nonsense=42"), None);

        assert_eq!(filter.default_level(), Some(LevelFilter::INFO));
    }

    /// Der Zeitstempel entfaellt genau dann, wenn journald schon einen setzt.
    #[test]
    fn der_zeitstempel_entfaellt_nur_unter_systemd() {
        assert!(unter_systemd(true));
        assert!(!unter_systemd(false));
    }
}
