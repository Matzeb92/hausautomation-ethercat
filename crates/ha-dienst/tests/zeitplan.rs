//! Ein Zeitplan schaltet einen echten Ausgang — durch alle Schichten.
//!
//! Mock-Bus, Konfigurationsdatenbank, Bedien-Welt, Befehlsqueue, Zyklus und
//! Sicherheitsschicht so verdrahtet wie im laufenden Programm. Was hier geprueft
//! wird, loest keines der Teile allein ein: **eine Uhrzeit, die der Nutzer in
//! der Oberflaeche eintraegt, bewegt ein Relais** — und zwar auf demselben Weg
//! wie ein Fingerdruck, ohne Sonderweg an der Sicherheitsschicht vorbei.
//!
//! Die Uhr laeuft dabei nicht mit: `ha_api::zeitplan_schritt` bekommt den
//! Augenblick als Argument. Ein Test, der auf 20 Uhr wartet, waere keiner.

mod gemeinsam;

use std::sync::Arc;

use ha_api::Bedienwelt;
use ha_kern::datenpunkt::{DatenpunktId, Wert};

use gemeinsam::AUSGANG;

const LICHT: &str = "licht.kueche";

/// Was die Anlage gerade am Ausgang fuehrt — der Istwert, den der Mock
/// zurueckmeldet, und nicht der Sollwert.
fn am_ausgang(anlage: &gemeinsam::Anlage) -> Option<Wert> {
    anlage.verteiler.lesen().lesen(&DatenpunktId::neu(LICHT))
}

/// Eine Anlage mit einem Licht und einem Zeitplan darauf, der **jetzt** faellig
/// ist.
///
/// Die Uhrzeit kommt aus der Datenbank selbst: sie kennt die Ortszeit, und
/// damit gilt der Test in jeder Zeitzone. Der Wochentag ist offen — alle
/// sieben.
fn anlage_mit_zeitplan() -> (gemeinsam::Anlage, Arc<Bedienwelt>) {
    let mut anlage = gemeinsam::aufbauen();
    let jetzt = jetzt();

    anlage
        .konfiguration
        .zuordnung_setzen(AUSGANG, LICHT, Some("Küchenlicht"))
        .expect("Ausgang benennen");
    let geraet = anlage
        .konfiguration
        .geraet_anlegen(
            "Küchenlicht",
            "licht",
            None,
            &std::collections::BTreeMap::from([(
                String::from("schalten"),
                String::from(LICHT),
            )]),
        )
        .expect("Geraet anlegen");

    let ortszeit = anlage
        .konfiguration
        .ortszeit(jetzt)
        .expect("Ortszeit")
        .expect("Angabe");
    anlage
        .konfiguration
        .zeitplan_anlegen(&ha_konfiguration::ZeitplanEingabe {
            name: String::from("Abends an"),
            aktiv: true,
            zeitart: String::from("uhr"),
            stunde: Some(ortszeit.stunde),
            minute: Some(ortszeit.minute),
            tage: 0b111_1111,
            geraet_id: Some(geraet),
            handlung_art: Some(String::from("schalten")),
            handlung_wert: Some(1),
            ..ha_konfiguration::ZeitplanEingabe::default()
        })
        .expect("Zeitplan anlegen");

    anlage.stand_senden();

    let welt = gemeinsam::bedienwelt_bauen(&mut anlage);
    (anlage, welt)
}

fn jetzt() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("nach 1970")
        .as_secs() as i64
}

/// Der ganze Weg: Uhrzeit → Befehlsqueue → Sicherheitsschicht → Prozessabbild
/// → Relais.
#[test]
fn ein_faelliger_zeitplan_schaltet_einen_echten_ausgang() {
    let (mut anlage, welt) = anlage_mit_zeitplan();

    // Ein Takt, bevor irgendetwas ausgeloest hat: der Ausgang ist aus.
    // Sicherheitsregel 4 — ohne Sollwert gilt aus.
    anlage.zyklus.schritt().expect("Takt");
    assert_eq!(am_ausgang(&anlage), Some(Wert::Digital(false)));

    ha_api::zeitplan_schritt(&welt, jetzt());

    // Der Befehl liegt in der Queue und wirkt im naechsten Takt — kein
    // Sonderweg, der ihn schneller machen wuerde.
    anlage.zyklus.schritt().expect("Takt");
    assert_eq!(
        am_ausgang(&anlage),
        Some(Wert::Digital(true)),
        "der Zeitplan hat den Ausgang nicht bewegt"
    );
}

