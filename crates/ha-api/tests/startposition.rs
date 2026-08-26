//! Welche gespeicherte Position beim Start noch gilt — und wo nicht, warum
//! nicht.
//!
//! Das ist die Ausnahme von Sicherheitsregel 4. Jede Bedingung hat hier ihren
//! eigenen Nachweis, und jede Lage „unbekannt" nennt ihren Grund: eine
//! Sammelmeldung zwang bei jedem Vorkommnis zum Raten.

use std::collections::BTreeMap;

use ha_kern::datenpunkt::{DatenpunktId, Kanaladresse, Leserichtung};
use ha_kern::fahrstrecke::{Positionsgrund, Positionslage};
use ha_kern::quelle::{Kanalfund, Klemmenangabe};
use ha_konfiguration::{Herkunft, Konfiguration};

const AUF: &str = "rollladen.sued.auf";
const AB: &str = "rollladen.sued.ab";

/// Die Fahrdauer dieses Rollladens. Zwanzig Sekunden, wie ein üblicher
/// Rohrmotor an anderthalb Metern Behang.
const FAHRDAUER_MS: i64 = 20_000;

/// Was ein Satz aus laufender Fahrt beim Start zugeschlagen bekommt, in
/// Promille: ein Prozent Schreibschritt und die 100 ms bis zur
/// Watchdog-Abschaltung, hier fünf Promille.
///
/// Hier ausgerechnet und nicht aus `ha-api` übernommen — ein Test, der die
/// Formel des Prüflings benutzt, prüft nichts.
const ZUSCHLAG: u16 = 10 + 5;

/// Zwei Ausgaenge auf einer Klemme — mehr braucht ein Rollladen nicht.
fn bestueckung() -> Vec<Kanalfund> {
    (1..=2)
        .map(|kanal| Kanalfund {
            adresse: Kanaladresse::neu(format!("mock.p2.k{kanal}")),
            art: ha_kern::quelle::Kanalart::Digital,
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
        .geraet_aendern(
            id,
            None,
            None,
            None,
            None,
            Some(Some(FAHRDAUER_MS)),
            Herkunft::Gemessen,
            Some(false),
        )
        .expect("Fahrdauer eintragen, nicht von Hand verstellbar");

    (konfiguration, id)
}

/// Die Lage, mit der dieser Rollladen in den Zyklus geht.
fn lage(konfiguration: &Konfiguration) -> Positionslage {
    *ha_api::startlagen_lesen(konfiguration)
        .expect("Startlagen lesen")
        .get(&DatenpunktId::neu(AUF))
        .expect("der Rollladen kommt vor")
}

/// Der Fall, für den es die Funktion gibt: der Antrieb stand, niemand kann ihn
/// gekurbelt haben, die Position gilt unverändert.
#[test]
fn ein_stillstehender_antrieb_ohne_handkurbel_behaelt_seine_position() {
    let (mut konfiguration, id) = anlage();
    konfiguration
        .antriebsposition_sichern(id, Some(500), None, 1000)
        .expect("sichern");

    assert_eq!(lage(&konfiguration), Positionslage::Bekannt(500));
}

/// **Die neue Regel.** Ein Rollladen ohne Handkurbel kann sich ohne Strom nicht
/// bewegen: fällt der Rechner aus, schaltet die Klemme nach 100 ms ab. Wer
/// beim letzten Satz fuhr, hat die Position also nicht verloren — er steht
/// höchstens einen Zuschlag weiter.
///
/// Bis hierher wurde in genau diesem Fall alles verworfen, und genau dieser
/// Fall trat dreimal im Betrieb auf.
#[test]
fn wer_zuletzt_fuhr_behaelt_seine_position_mit_zuschlag() {
    let (mut konfiguration, id) = anlage();
    konfiguration
        .antriebsposition_sichern(id, Some(500), Some("ab"), 1000)
        .expect("sichern");

    assert_eq!(
        lage(&konfiguration),
        Positionslage::Bekannt(500 + ZUSCHLAG),
        "die Position einer unterbrochenen Fahrt wurde verworfen"
    );
}

/// **Der Zuschlag geht in Fahrtrichtung.** Wer aufwärts fuhr, steht höchstens
/// weiter oben — die Annahme, die nichts verspricht, was nicht gehalten werden
/// kann.
#[test]
fn der_zuschlag_geht_in_fahrtrichtung() {
    let (mut konfiguration, id) = anlage();
    konfiguration
        .antriebsposition_sichern(id, Some(500), Some("auf"), 1000)
        .expect("sichern");

    assert_eq!(
        lage(&konfiguration),
        Positionslage::Bekannt(500 - ZUSCHLAG),
        "der Zuschlag ging gegen die Fahrtrichtung"
    );
}

/// Und er endet am Anschlag: weiter als bis ganz unten kommt niemand.
#[test]
fn der_zuschlag_haelt_an_der_endlage() {
    let (mut konfiguration, id) = anlage();
    konfiguration
        .antriebsposition_sichern(id, Some(995), Some("ab"), 1000)
        .expect("sichern");

    assert_eq!(lage(&konfiguration), Positionslage::Bekannt(1000));
}

/// Ein Satz aus einer Anlage von **vor** Schemaversion 12 trägt die Fahrtmarke,
/// aber keine Richtung. Ohne sie gibt es keine Seite, auf die zugeschlagen
/// werden könnte — symmetrisch zuzuschlagen wäre in einer der beiden
/// Richtungen die unsichere Annahme.
#[test]
fn ohne_richtung_bleibt_eine_unterbrochene_fahrt_unbekannt() {
    let (mut konfiguration, id) = anlage();
    konfiguration
        .antriebsposition_sichern(id, Some(500), Some("ab"), 1000)
        .expect("sichern");
    // Wie eine Zeile, die die Migration vorgefunden hat: `fuhr` steht, die
    // Richtung ist NULL.
    konfiguration
        .antriebsrichtung_loeschen_fuer_test(id)
        .expect("Altbestand nachstellen");

    assert_eq!(
        lage(&konfiguration),
        Positionslage::Unbekannt(Positionsgrund::FahrtUnterbrochen)
    );
}

/// **Bedingung 1.** Wer von Hand verstellen kann, hat nach einem Neustart eine
/// unbekannte Position — und das ist zugleich die Vorgabe. Der Grund sagt das
/// auch so: daran ist nichts kaputt, das ist die Einrichtung.
#[test]
fn ein_von_hand_verstellbarer_antrieb_meldet_seit_dem_neustart() {
    let (mut konfiguration, id) = anlage();
    konfiguration
        .antriebsposition_sichern(id, Some(500), None, 1000)
        .expect("sichern");
    konfiguration
        .geraet_aendern(id, None, None, None, None, None, Herkunft::Hand, Some(true))
        .expect("umstellen");

    assert_eq!(
        lage(&konfiguration),
        Positionslage::Unbekannt(Positionsgrund::SeitNeustart)
    );
}

/// **Bedingung 2.** Ohne gemessene Fahrdauer gibt es überhaupt keine Größe, in
/// der eine Position ausgedrückt wäre. Das geht erst weg, wenn jemand misst —
/// eine Referenzfahrt hilft hier nicht.
#[test]
fn ohne_fahrdauer_heisst_der_grund_fahrdauer_fehlt() {
    let (mut konfiguration, id) = anlage();
    konfiguration
        .antriebsposition_sichern(id, Some(500), None, 1000)
        .expect("sichern");
    konfiguration
        .geraet_aendern(id, None, None, None, None, Some(None), Herkunft::Hand, None)
        .expect("Fahrdauer austragen");

    assert_eq!(
        lage(&konfiguration),
        Positionslage::Unbekannt(Positionsgrund::FahrdauerFehlt)
    );
}

/// **Bedingung 3.** `NULL` heißt unbekannt, und unbekannt bleibt unbekannt.
#[test]
fn eine_unbekannte_position_heisst_nie_referenziert() {
    let (mut konfiguration, id) = anlage();
    konfiguration
        .antriebsposition_sichern(id, None, None, 1000)
        .expect("sichern");

    assert_eq!(
        lage(&konfiguration),
        Positionslage::Unbekannt(Positionsgrund::NieReferenziert)
    );
}

/// Ohne gespeicherten Satz — der Normalfall beim allerersten Lauf — gibt es
/// nichts zu laden, und das ist kein Fehler, sondern derselbe Grund.
#[test]
fn ohne_gespeicherten_satz_heisst_der_grund_nie_referenziert() {
    let (konfiguration, _) = anlage();
    assert_eq!(
        lage(&konfiguration),
        Positionslage::Unbekannt(Positionsgrund::NieReferenziert)
    );
}
