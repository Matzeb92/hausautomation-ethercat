//! Tests der Konfigurationsdatenbank auf einer Datenbank im Arbeitsspeicher.
//!
//! Schwerpunkt sind die beiden Zusagen, die das Projekt sonst nirgends
//! einloest: **die Zuordnung kommt aus der Datenbank** und **eine Abweichung
//! zwischen Konfiguration und Bus haelt die Anlage nicht an und loescht nichts**.

use std::collections::BTreeMap;

use ha_kern::datenpunkt::{DatenpunktId, Kanaladresse, Leserichtung, QuellenId};
use ha_kern::quelle::{Kanalfund, Klemmenangabe};
use ha_konfiguration::{Befund, KonfigFehler, Konfiguration, SCHEMA_VERSION};

const JETZT: i64 = 1_800_000_000;

fn fund(position: u16, kanal: u16, typ: &str, richtung: Leserichtung) -> Kanalfund {
    Kanalfund {
        adresse: Kanaladresse::neu(format!("mock.p{position}.k{kanal}")),
        richtung,
        klemme: Klemmenangabe {
            position,
            hersteller: String::from("Mock"),
            typ: String::from(typ),
            revision: 0,
        },
        kanal,
    }
}

/// Eine Eingangs- und eine Ausgangsklemme mit je zwei Kanaelen.
fn bestueckung() -> Vec<Kanalfund> {
    vec![
        fund(1, 1, "EL1809", Leserichtung::Eingang),
        fund(1, 2, "EL1809", Leserichtung::Eingang),
        fund(2, 1, "EL2008", Leserichtung::Ausgang),
        fund(2, 2, "EL2008", Leserichtung::Ausgang),
    ]
}

fn frisch_gescannt() -> (Konfiguration, i64) {
    let mut konfiguration = Konfiguration::im_speicher().expect("Datenbank im Speicher");
    let bus_id = konfiguration
        .bus_sichern("mock", "Schaltschrank", "mock", None)
        .expect("Bus anlegen");
    konfiguration
        .scan_sichern(bus_id, &bestueckung(), JETZT)
        .expect("Scan sichern");
    (konfiguration, bus_id)
}

fn quelle() -> QuellenId {
    QuellenId::neu("mock")
}

#[test]
fn eine_frische_datenbank_ist_auf_der_aktuellen_schemaversion() {
    let konfiguration = Konfiguration::im_speicher().expect("Datenbank im Speicher");
    assert_eq!(
        konfiguration.schema_version().expect("Version"),
        SCHEMA_VERSION
    );
    assert_eq!(konfiguration.busse().expect("Busse"), Vec::new());
}

/// Die Erstinbetriebnahme legt **keine** Zuordnung an — und trotzdem ist jeder
/// Kanal bedienbar. Ohne das liesse sich ein Schaltschrank nicht einmessen:
/// man muesste benennen, was man noch nicht kennt.
#[test]
fn nach_dem_ersten_scan_ist_jeder_kanal_unbenannt_bedienbar() {
    let (konfiguration, bus_id) = frisch_gescannt();

    let klemmen = konfiguration.klemmen(bus_id).expect("Klemmen");
    assert_eq!(klemmen.len(), 2);
    assert!(klemmen
        .iter()
        .flat_map(|klemme| &klemme.kanaele)
        .all(|kanal| kanal.datenpunkt.is_none()));

    let zuordnung = konfiguration
        .zuordnung_aufbauen(&quelle(), &bestueckung())
        .expect("Zuordnung");

    assert_eq!(zuordnung.anzahl(), 4);
    assert_eq!(zuordnung.ausgaenge().count(), 2);
    assert!(zuordnung
        .eintrag(&DatenpunktId::neu("mock.p2.k1"))
        .is_some());
}

/// Benennen ist eine Umbenennung: der neue Name kommt, die Adresse geht — und
/// der Kanal taucht nicht doppelt auf.
#[test]
fn benennen_ersetzt_den_datenpunkt_unter_der_adresse() {
    let (mut konfiguration, _) = frisch_gescannt();

    konfiguration
        .zuordnung_setzen("mock.p2.k1", "licht.kueche", Some("Deckenlicht Kueche"))
        .expect("benennen");

    let zuordnung = konfiguration
        .zuordnung_aufbauen(&quelle(), &bestueckung())
        .expect("Zuordnung");

    assert_eq!(zuordnung.anzahl(), 4);
    assert!(zuordnung
        .eintrag(&DatenpunktId::neu("licht.kueche"))
        .is_some());
    assert!(zuordnung
        .eintrag(&DatenpunktId::neu("mock.p2.k1"))
        .is_none());
    assert!(zuordnung
        .eintrag(&DatenpunktId::neu("mock.p2.k2"))
        .is_some());
}

/// Der Fall, an dem ein naives Modell zerbricht: jemand nennt einen Kanal so,
/// wie ein anderer Kanal heisst. Waere das erlaubt, wuerde der andere Kanal
/// beim Aufbauen der Zuordnung lautlos verschwinden.
#[test]
fn ein_name_darf_nicht_die_adresse_eines_anderen_kanals_sein() {
    let (mut konfiguration, _) = frisch_gescannt();

    let fehler = konfiguration
        .zuordnung_setzen("mock.p2.k1", "mock.p2.k2", None)
        .expect_err("muss abgewiesen werden");

    assert!(matches!(
        fehler,
        KonfigFehler::NameIstFremdeKanaladresse { .. }
    ));

    // Der eigene Adressname bleibt erlaubt — er aendert nichts.
    konfiguration
        .zuordnung_setzen("mock.p2.k1", "mock.p2.k1", None)
        .expect("eigener Name ist zulaessig");
}

#[test]
fn ein_name_wird_nicht_zweimal_vergeben() {
    let (mut konfiguration, _) = frisch_gescannt();

    konfiguration
        .zuordnung_setzen("mock.p2.k1", "licht.kueche", None)
        .expect("benennen");
    let fehler = konfiguration
        .zuordnung_setzen("mock.p2.k2", "licht.kueche", None)
        .expect_err("muss abgewiesen werden");

    // Der Fehler nennt den Kanal, an dem der Name schon haengt. Ohne diese
    // Angabe muesste der Nutzer beim Einmessen den Schaltschrank absuchen.
    assert!(matches!(
        &fehler,
        KonfigFehler::NameAnKanalVergeben { name, adresse }
            if name == "licht.kueche" && adresse == "mock.p2.k1"
    ));
    assert!(fehler.to_string().contains("mock.p2.k1"));
}

/// Die Kernzusage aus Auftrag 4: eine fehlende Klemme wird **gemeldet**, das
/// System laeuft weiter, und die Konfiguration bleibt vollstaendig erhalten.
#[test]
fn fehlende_klemme_meldet_sich_nimmt_aber_nichts_mit() {
    let (mut konfiguration, bus_id) = frisch_gescannt();
    konfiguration
        .zuordnung_setzen("mock.p2.k1", "licht.kueche", None)
        .expect("benennen");
    konfiguration
        .zuordnung_setzen("mock.p1.k1", "taster.flur", None)
        .expect("benennen");

    // Die Eingangsklemme ist abgeklemmt.
    let ohne_eingaenge: Vec<Kanalfund> = bestueckung()
        .into_iter()
        .filter(|fund| fund.klemme.position == 2)
        .collect();

    let abgleich = konfiguration
        .abgleichen(bus_id, &ohne_eingaenge)
        .expect("Abgleich");

    assert!(abgleich.beanstandet());
    assert!(abgleich
        .befunde
        .iter()
        .any(|befund| matches!(befund, Befund::KlemmeFehlt { position: 1, .. })));
    assert!(abgleich.befunde.iter().any(|befund| matches!(
        befund,
        Befund::KanalFehlt { datenpunkt, .. } if datenpunkt == "taster.flur"
    )));

    // Der Zyklus faehrt nur, was am Bus ist — sonst liefe er in jedem Takt in
    // einen UnbekannterKanal und die eine fehlende Klemme legte alles still.
    let zuordnung = konfiguration
        .zuordnung_aufbauen(&quelle(), &ohne_eingaenge)
        .expect("Zuordnung");
    assert_eq!(zuordnung.anzahl(), 2);
    assert!(zuordnung
        .eintrag(&DatenpunktId::neu("taster.flur"))
        .is_none());
    assert!(zuordnung
        .eintrag(&DatenpunktId::neu("licht.kueche"))
        .is_some());

    // Nichts ist verloren gegangen: ein erneuter Scan mit vollstaendiger
    // Bestueckung bringt den Namen unveraendert zurueck.
    konfiguration
        .scan_sichern(bus_id, &ohne_eingaenge, JETZT + 60)
        .expect("Scan sichern");
    let wieder = konfiguration
        .zuordnung_aufbauen(&quelle(), &bestueckung())
        .expect("Zuordnung");
    assert!(wieder.eintrag(&DatenpunktId::neu("taster.flur")).is_some());
}

/// Aus einem Ausgang ist ein Eingang geworden. Der Datenpunkt darf nicht in den
/// Zyklus — der Kanal bleibt aber unter seiner Adresse sichtbar.
#[test]
fn gedrehte_richtung_nimmt_den_datenpunkt_aus_dem_betrieb() {
    let (mut konfiguration, bus_id) = frisch_gescannt();
    konfiguration
        .zuordnung_setzen("mock.p2.k1", "licht.kueche", None)
        .expect("benennen");

    let mut gedreht = bestueckung();
    gedreht[2].richtung = Leserichtung::Eingang;

    let abgleich = konfiguration
        .abgleichen(bus_id, &gedreht)
        .expect("Abgleich");
    assert!(abgleich.beanstandet());

    let zuordnung = konfiguration
        .zuordnung_aufbauen(&quelle(), &gedreht)
        .expect("Zuordnung");
    assert!(zuordnung
        .eintrag(&DatenpunktId::neu("licht.kueche"))
        .is_none());
    assert_eq!(
        zuordnung
            .eintrag(&DatenpunktId::neu("mock.p2.k1"))
            .map(|eintrag| eintrag.richtung),
        Some(Leserichtung::Eingang)
    );
}

#[test]
fn raeume_lassen_sich_anlegen_und_sortieren() {
    let mut konfiguration = Konfiguration::im_speicher().expect("Datenbank");

    let kueche = konfiguration.raum_anlegen("Kueche").expect("Raum");
    let flur = konfiguration.raum_anlegen("Flur").expect("Raum");
    let bad = konfiguration.raum_anlegen("Bad").expect("Raum");

    let namen: Vec<String> = konfiguration
        .raeume()
        .expect("Raeume")
        .into_iter()
        .map(|raum| raum.name)
        .collect();
    assert_eq!(namen, vec!["Kueche", "Flur", "Bad"]);

    konfiguration
        .raeume_sortieren(&[bad, kueche, flur])
        .expect("sortieren");
    let namen: Vec<String> = konfiguration
        .raeume()
        .expect("Raeume")
        .into_iter()
        .map(|raum| raum.name)
        .collect();
    assert_eq!(namen, vec!["Bad", "Kueche", "Flur"]);

    // Eine Teilliste liesse die uebrigen Raeume in einer Reihenfolge zurueck,
    // die niemand bestimmt hat.
    assert!(matches!(
        konfiguration.raeume_sortieren(&[bad, kueche]),
        Err(KonfigFehler::SortierungUnvollstaendig { .. })
    ));
}

#[test]
fn ein_geraet_haengt_ueber_seine_rolle_am_datenpunkt() {
    let (mut konfiguration, _) = frisch_gescannt();
    konfiguration
        .zuordnung_setzen("mock.p2.k1", "licht.kueche", None)
        .expect("benennen");
    let raum = konfiguration.raum_anlegen("Kueche").expect("Raum");

    let id = konfiguration
        .geraet_anlegen(
            "Deckenlicht",
            "licht",
            Some(raum),
            &BTreeMap::from([(String::from("schalten"), String::from("licht.kueche"))]),
        )
        .expect("Geraet anlegen");

    let geraet = konfiguration.geraet(id).expect("lesen").expect("vorhanden");
    assert_eq!(geraet.art, "licht");
    assert_eq!(geraet.raum, Some(raum));
    assert_eq!(
        geraet.rollen.get("schalten").map(String::as_str),
        Some("licht.kueche")
    );

    // Ein Geraet an einem unbenannten Kanal gibt es nicht: sein Datenpunkt
    // wuerde beim naechsten Benennen den Namen wechseln.
    assert!(matches!(
        konfiguration.geraet_anlegen(
            "Falsch",
            "licht",
            None,
            &BTreeMap::from([(String::from("schalten"), String::from("mock.p2.k2"))]),
        ),
        Err(KonfigFehler::DatenpunktUnbekannt(_))
    ));
}

/// Export und Import muessen dieselbe Konfiguration ergeben — sonst ist die
/// Sicherung wertlos.
#[test]
fn sicherung_ueberlebt_export_und_import() {
    let (mut konfiguration, _) = frisch_gescannt();
    konfiguration
        .zuordnung_setzen("mock.p2.k1", "licht.kueche", Some("Deckenlicht"))
        .expect("benennen");
    konfiguration
        .zuordnung_setzen("mock.p1.k1", "taster.flur", None)
        .expect("benennen");
    let raum = konfiguration.raum_anlegen("Kueche").expect("Raum");
    konfiguration
        .geraet_anlegen(
            "Deckenlicht",
            "licht",
            Some(raum),
            &BTreeMap::from([(String::from("schalten"), String::from("licht.kueche"))]),
        )
        .expect("Geraet");

    let sicherung = konfiguration.exportieren().expect("Export");
    assert_eq!(sicherung.schema_version, SCHEMA_VERSION);

    // In eine andere, bereits gefuellte Anlage einspielen.
    let (mut andere, _) = frisch_gescannt();
    andere.raum_anlegen("Wird ersetzt").expect("Raum");
    andere.importieren(&sicherung).expect("Import");

    assert_eq!(andere.exportieren().expect("Export"), sicherung);

    let zuordnung = andere
        .zuordnung_aufbauen(&quelle(), &bestueckung())
        .expect("Zuordnung");
    assert!(zuordnung
        .eintrag(&DatenpunktId::neu("licht.kueche"))
        .is_some());

    let geraete = andere.geraete().expect("Geraete");
    assert_eq!(geraete.len(), 1);
    assert_eq!(
        geraete[0].rollen.get("schalten").map(String::as_str),
        Some("licht.kueche")
    );
}

/// Eine Sicherung aus einer anderen Schemaversion wird abgewiesen und nicht
/// zurechtgebogen: lieber eine klare Absage als eine Konfiguration, von der
/// niemand weiss, was von ihr angekommen ist.
#[test]
fn sicherung_aus_fremder_schemaversion_wird_abgewiesen() {
    let (mut konfiguration, _) = frisch_gescannt();
    let mut sicherung = konfiguration.exportieren().expect("Export");
    sicherung.schema_version = SCHEMA_VERSION + 7;

    assert!(matches!(
        konfiguration.importieren(&sicherung),
        Err(KonfigFehler::SicherungVersion { .. })
    ));

    // Die bestehende Konfiguration steht unveraendert da.
    assert_eq!(
        konfiguration.exportieren().expect("Export").schema_version,
        SCHEMA_VERSION
    );
}

/// Ein zweiter Scan derselben Anlage darf nichts verdoppeln und nichts
/// verlieren.
#[test]
fn wiederholter_scan_bleibt_stabil() {
    let (mut konfiguration, bus_id) = frisch_gescannt();
    konfiguration
        .zuordnung_setzen("mock.p2.k1", "licht.kueche", None)
        .expect("benennen");

    konfiguration
        .scan_sichern(bus_id, &bestueckung(), JETZT + 3600)
        .expect("zweiter Scan");

    let klemmen = konfiguration.klemmen(bus_id).expect("Klemmen");
    assert_eq!(klemmen.len(), 2);
    assert_eq!(klemmen.iter().map(|k| k.kanaele.len()).sum::<usize>(), 4);

    let abgleich = konfiguration
        .abgleichen(bus_id, &bestueckung())
        .expect("Abgleich");
    assert_eq!(abgleich.befunde, Vec::new());
    assert_eq!(abgleich.benannt_und_verfuegbar, 1);
    assert_eq!(abgleich.unbenannt, 3);

    let busse = konfiguration.busse().expect("Busse");
    assert_eq!(busse[0].zuletzt_gescannt, Some(JETZT + 3600));
}

/// Der zuletzt gespeicherte Scan muss sich vollstaendig zurueckholen lassen.
///
/// Darauf ruht der Anlauf ohne Bus: kommt der Rechner nach einem Stromausfall
/// hoch, bevor die Klemmen da sind, baut der Dienst seine Zuordnung aus dieser
/// Erinnerung. Faellt hier etwas heraus, stuende die Oberflaeche mit einem
/// halben Haus da — und niemand saehe, dass etwas fehlt.
#[test]
fn der_letzte_scan_kommt_unveraendert_zurueck() {
    let (konfiguration, bus_id) = frisch_gescannt();

    let erinnert = konfiguration
        .letzter_scan(bus_id)
        .expect("letzten Scan lesen");

    assert_eq!(
        erinnert,
        bestueckung(),
        "die Erinnerung weicht vom gespeicherten Scan ab"
    );
}

/// Ein Bus, der noch nie gescannt wurde, erinnert sich an nichts — und das ist
/// kein Fehler, sondern der Zustand einer frisch eingerichteten Anlage.
#[test]
fn ein_bus_ohne_scan_erinnert_sich_an_nichts() {
    let mut konfiguration = Konfiguration::im_speicher().expect("Datenbank im Speicher");
    let bus_id = konfiguration
        .bus_sichern("mock", "Schaltschrank", "mock", None)
        .expect("Bus anlegen");

    assert_eq!(
        konfiguration
            .letzter_scan(bus_id)
            .expect("letzten Scan lesen"),
        Vec::new()
    );
}
