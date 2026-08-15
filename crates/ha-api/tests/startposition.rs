//! Welche gespeicherte Position beim Start noch gilt — und welche nicht.
//!
//! Das ist die Ausnahme von Sicherheitsregel 4, und sie ist an vier
//! Bedingungen geknüpft. Jede davon hat hier ihren eigenen Nachweis: fällt
//! eine, bleibt die Position unbekannt wie vorher.

use std::collections::BTreeMap;

use ha_kern::datenpunkt::{DatenpunktId, Kanaladresse, Leserichtung};
use ha_kern::quelle::{Kanalfund, Klemmenangabe};
use ha_konfiguration::{Herkunft, Konfiguration};

const AUF: &str = "rollladen.sued.auf";
const AB: &str = "rollladen.sued.ab";

/// Zwei Ausgaenge auf einer Klemme — mehr braucht ein Rollladen nicht.
fn bestueckung() -> Vec<Kanalfund> {
    (1..=2)
        .map(|kanal| Kanalfund {
            adresse: Kanaladresse::neu(format!("mock.p2.k{kanal}")),
            richtung: Leserichtung::Ausgang,
            klemme: Klemmenangabe {
                position: 2,
                hersteller: String::from("Mock"),
                typ: String::from("EL2008"),
                revision: 0,
            },
            kanal,
        })
        .collect()
}

/// Eine eingerichtete Anlage mit einem Rollladen, der nicht von Hand
/// verstellbar ist und dessen Fahrdauer gemessen wurde. Gibt die Gerätenummer
/// zurück — der Ausgangspunkt, von dem aus jeder Test genau eine Bedingung
/// wegnimmt.
fn anlage() -> (Konfiguration, i64) {
    let mut konfiguration =
        Konfiguration::im_speicher(Box::new(ha_api::stimmigkeit::stand_pruefen))
            .expect("Datenbank im Speicher");
    let bus_id = konfiguration
        .bus_sichern("mock", "Hausbus", "mock", None)
        .expect("Bus anlegen");

    konfiguration
        .scan_sichern(bus_id, &bestueckung(), 0)
        .expect("Scan sichern");

    for (adresse, name) in [("mock.p2.k1", AUF), ("mock.p2.k2", AB)] {
        konfiguration
            .zuordnung_setzen(adresse, name, None)
            .expect("benennen");
    }

    let id = konfiguration
        .geraet_anlegen(
            "Südfenster",
            "rollladen",
            None,
            &BTreeMap::from([
                (String::from("auf"), String::from(AUF)),
                (String::from("ab"), String::from(AB)),
            ]),
        )
        .expect("Rollladen anlegen");

    konfiguration
        .geraet_aendern(id, None, None, None, None, Some(Some(20_000)), Herkunft::Gemessen, Some(false))
        .expect("Fahrdauer eintragen, nicht von Hand verstellbar");

    (konfiguration, id)
}

fn gelesen(konfiguration: &Konfiguration) -> BTreeMap<DatenpunktId, u16> {
    ha_api::startpositionen_lesen(konfiguration).expect("Startpositionen lesen")
}

/// Der Fall, für den es die Funktion gibt: alle vier Bedingungen halten.
#[test]
fn ein_stillstehender_antrieb_ohne_handkurbel_behaelt_seine_position() {
    let (mut konfiguration, id) = anlage();
    konfiguration
        .antriebsposition_sichern(id, Some(500), false)
        .expect("sichern");

    assert_eq!(
        gelesen(&konfiguration).get(&DatenpunktId::neu(AUF)),
        Some(&500)
    );
}

/// **Bedingung 2.** Stirbt der Prozess während einer Fahrt, weiß niemand, wie
/// weit der Behang noch gekommen ist. Das ist der Fall, der die Handkurbel
/// allein nicht abdeckt.
#[test]
fn wer_zuletzt_fuhr_hat_keine_gueltige_position() {
    let (mut konfiguration, id) = anlage();
    konfiguration
        .antriebsposition_sichern(id, Some(500), true)
        .expect("sichern");

    assert!(
        gelesen(&konfiguration).is_empty(),
        "die Position einer abgebrochenen Fahrt wurde übernommen"
    );
}

/// **Bedingung 1.** Wer von Hand verstellen kann, hat nach einem Neustart eine
/// unbekannte Position — und das ist zugleich die Vorgabe.
#[test]
fn ein_von_hand_verstellbarer_antrieb_laedt_nichts() {
    let (mut konfiguration, id) = anlage();
    konfiguration
        .antriebsposition_sichern(id, Some(500), false)
        .expect("sichern");
    konfiguration
        .geraet_aendern(id, None, None, None, None, None, Herkunft::Hand, Some(true))
        .expect("umstellen");

    assert!(gelesen(&konfiguration).is_empty());
}

/// **Bedingung 4.** Ohne gemessene Fahrdauer gibt es überhaupt keine Position,
/// in die sich eine Promillezahl übersetzen ließe.
#[test]
fn ohne_fahrdauer_gibt_es_nichts_zu_laden() {
    let (mut konfiguration, id) = anlage();
    konfiguration
        .antriebsposition_sichern(id, Some(500), false)
        .expect("sichern");
    konfiguration
        .geraet_aendern(id, None, None, None, None, Some(None), Herkunft::Hand, None)
        .expect("Fahrdauer austragen");

    assert!(gelesen(&konfiguration).is_empty());
}

/// **Bedingung 3.** `NULL` heißt unbekannt, und unbekannt bleibt unbekannt.
#[test]
fn eine_unbekannte_position_bleibt_unbekannt() {
    let (mut konfiguration, id) = anlage();
    konfiguration
        .antriebsposition_sichern(id, None, false)
        .expect("sichern");

    assert!(gelesen(&konfiguration).is_empty());
}

/// Ohne gespeicherten Satz — der Normalfall beim allerersten Lauf — gibt es
/// nichts zu laden, und das ist kein Fehler.
#[test]
fn ohne_gespeicherten_satz_bleibt_es_beim_grundsatz() {
    let (konfiguration, _) = anlage();
    assert!(gelesen(&konfiguration).is_empty());
}
