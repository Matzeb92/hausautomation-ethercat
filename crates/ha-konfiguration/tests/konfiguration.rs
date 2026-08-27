//! Tests der Konfigurationsdatenbank auf einer Datenbank im Arbeitsspeicher.
//!
//! Schwerpunkt sind die beiden Zusagen, die das Projekt sonst nirgends
//! einloest: **die Zuordnung kommt aus der Datenbank** und **eine Abweichung
//! zwischen Konfiguration und Bus haelt die Anlage nicht an und loescht nichts**.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use ha_kern::datenpunkt::{DatenpunktId, Kanaladresse, Leserichtung, QuellenId};
use ha_kern::quelle::{Kanalfund, Klemmenangabe};
use ha_konfiguration::{
    Befund, Herkunft, KonfigFehler, Konfiguration, SzenenschrittZeile, ZeitplanEingabe,
    SCHEMA_VERSION,
};

const JETZT: i64 = 1_800_000_000;

fn fund(position: u16, kanal: u16, typ: &str, richtung: Leserichtung) -> Kanalfund {
    Kanalfund {
        adresse: Kanaladresse::neu(format!("mock.p{position}.k{kanal}")),
        art: ha_kern::quelle::Kanalart::Digital,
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
    let mut konfiguration =
        Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank im Speicher");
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
    let konfiguration =
        Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank im Speicher");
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
    let mut konfiguration =
        Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank");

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

/// Benennt einen Ausgang und haengt ein Licht daran. Liefert die Geraetenummer.
fn licht_anlegen(
    konfiguration: &mut Konfiguration,
    kanal: u16,
    name: &str,
    raum: Option<i64>,
) -> i64 {
    let adresse = format!("mock.p2.k{kanal}");
    let punkt = format!("licht.{kanal}");
    konfiguration
        .zuordnung_setzen(&adresse, &punkt, None)
        .expect("benennen");
    konfiguration
        .geraet_anlegen(
            name,
            "licht",
            raum,
            &BTreeMap::from([(String::from("schalten"), punkt)]),
        )
        .expect("Geraet anlegen")
}

/// Die Namen der Geraete eines Raums, in der Reihenfolge, in der die
/// Bedienseite sie zeigt.
fn geraetenamen(konfiguration: &Konfiguration, raum: Option<i64>) -> Vec<String> {
    konfiguration
        .geraete()
        .expect("Geraete")
        .into_iter()
        .filter(|geraet| geraet.raum == raum)
        .map(|geraet| geraet.name)
        .collect()
}

/// Die Reihenfolge der Geraete zaehlt **je Raum** — Auf/Ab wirkt nur innerhalb
/// eines Raums, und „ohne Raum" ist dabei einer.
#[test]
fn geraete_lassen_sich_je_raum_sortieren() {
    let (mut konfiguration, _) = frisch_gescannt();
    let kueche = konfiguration.raum_anlegen("Kueche").expect("Raum");
    let eins = licht_anlegen(&mut konfiguration, 1, "Eins", Some(kueche));
    let zwei = licht_anlegen(&mut konfiguration, 2, "Zwei", Some(kueche));

    assert_eq!(geraetenamen(&konfiguration, Some(kueche)), ["Eins", "Zwei"]);

    konfiguration
        .geraete_sortieren(Some(kueche), &[zwei, eins])
        .expect("sortieren");
    assert_eq!(geraetenamen(&konfiguration, Some(kueche)), ["Zwei", "Eins"]);

    // Eine Teilliste liesse das uebrige Geraet an einer Stelle zurueck, die
    // niemand bestimmt hat — dieselbe Regel wie bei den Raeumen.
    assert!(matches!(
        konfiguration.geraete_sortieren(Some(kueche), &[eins]),
        Err(KonfigFehler::SortierungUnvollstaendig { .. })
    ));

    // Und ein Geraet aus einem **anderen** Raum gehoert nicht in diese Liste.
    assert!(matches!(
        konfiguration.geraete_sortieren(None, &[eins, zwei]),
        Err(KonfigFehler::SortierungUnvollstaendig { .. })
    ));
}

/// „Ohne Raum" ist auf der Bedienseite eine eigene Zeile und hat deshalb eine
/// eigene Reihenfolge. `raum_id IS NULL` faellt in SQL sonst durch jeden
/// Vergleich.
#[test]
fn auch_die_geraete_ohne_raum_lassen_sich_sortieren() {
    let (mut konfiguration, _) = frisch_gescannt();
    let eins = licht_anlegen(&mut konfiguration, 1, "Eins", None);
    let zwei = licht_anlegen(&mut konfiguration, 2, "Zwei", None);

    konfiguration
        .geraete_sortieren(None, &[zwei, eins])
        .expect("sortieren");

    assert_eq!(geraetenamen(&konfiguration, None), ["Zwei", "Eins"]);
}

/// Wandert ein Geraet in einen anderen Raum, stellt es sich dort **hinten** an.
///
/// Naehme es seine alte Stelle mit, koennte sie im neuen Raum schon belegt
/// sein, und dann entschiede die Zeilennummer, wer vorn steht.
#[test]
fn ein_geraet_stellt_sich_im_neuen_raum_hinten_an() {
    let (mut konfiguration, bus_id) = frisch_gescannt();
    // Ein dritter Ausgang: die Standardbestueckung hat nur zwei.
    let mut breiter = bestueckung();
    breiter.push(fund(2, 3, "EL2008", Leserichtung::Ausgang));
    konfiguration
        .scan_sichern(bus_id, &breiter, JETZT)
        .expect("Scan sichern");

    let kueche = konfiguration.raum_anlegen("Kueche").expect("Raum");
    licht_anlegen(&mut konfiguration, 1, "Eins", Some(kueche));
    licht_anlegen(&mut konfiguration, 2, "Zwei", Some(kueche));

    // „Drei" steht ohne Raum an Stelle 0 — genau der Wert, den „Eins" in der
    // Kueche schon hat. Naehme es ihn mit, entschiede die Zeilennummer.
    let drei = licht_anlegen(&mut konfiguration, 3, "Drei", None);

    konfiguration
        .geraet_aendern(
            drei,
            None,
            Some(Some(kueche)),
            None,
            None,
            None,
            Herkunft::Hand,
            None,
        )
        .expect("Raum wechseln");

    assert_eq!(
        geraetenamen(&konfiguration, Some(kueche)),
        ["Eins", "Zwei", "Drei"]
    );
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
    let mut konfiguration =
        Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank im Speicher");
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

// ----- Verknuepfungen ------------------------------------------------------

/// Eine gescannte und benannte Anlage: ein Taster, ein zweiter Taster, zwei
/// Lichter. Der Ausgangspunkt fuer alles, was mit Verknuepfungen zu tun hat.
fn benannte_anlage() -> (Konfiguration, i64) {
    let (mut konfiguration, bus_id) = frisch_gescannt();
    for (adresse, name) in [
        ("mock.p1.k1", "taster.flur"),
        ("mock.p1.k2", "taster.treppe"),
        ("mock.p2.k1", "licht.flur"),
        ("mock.p2.k2", "licht.treppe"),
    ] {
        konfiguration
            .zuordnung_setzen(adresse, name, None)
            .expect("benennen");
    }
    (konfiguration, bus_id)
}

/// n:m in beide Richtungen — mehr braucht der Auftrag nicht zu koennen.
#[test]
fn verknuepfungen_sind_n_zu_m() {
    let (mut konfiguration, _) = benannte_anlage();

    // Ein Taster schaltet zwei Lichter.
    konfiguration
        .verknuepfung_anlegen("taster.flur", "licht.flur", "taster")
        .expect("anlegen");
    konfiguration
        .verknuepfung_anlegen("taster.flur", "licht.treppe", "taster")
        .expect("anlegen");
    // Und ein Licht haengt an zwei Tastern: die Wechselschaltung.
    konfiguration
        .verknuepfung_anlegen("taster.treppe", "licht.treppe", "schalter")
        .expect("anlegen");

    let zeilen = konfiguration.verknuepfungen().expect("lesen");
    assert_eq!(zeilen.len(), 3);

    let verknuepfungen = konfiguration.verknuepfungen_aufbauen().expect("aufbauen");
    assert_eq!(verknuepfungen.anzahl(), 3);
}

/// Ein Lichtschalter, der auf einen Eingang zeigt, ist ein
/// Konfigurationsfehler. Er soll auffallen, bevor jemand vor der Wand steht.
#[test]
fn die_richtung_wird_geprueft() {
    let (mut konfiguration, _) = benannte_anlage();

    let fehler = konfiguration
        .verknuepfung_anlegen("licht.flur", "licht.treppe", "taster")
        .expect_err("ein Ausgang ist kein Taster");
    assert!(
        matches!(fehler, KonfigFehler::RichtungFalsch { .. }),
        "unerwartet: {fehler}"
    );

    let fehler = konfiguration
        .verknuepfung_anlegen("taster.flur", "taster.treppe", "taster")
        .expect_err("ein Eingang ist keine Lampe");
    assert!(
        matches!(fehler, KonfigFehler::RichtungFalsch { .. }),
        "unerwartet: {fehler}"
    );
}

/// Verknuepft wird nur, was benannt ist — sonst haenge die Verknuepfung an
/// einem Namen, der sich beim naechsten Benennen aendert.
#[test]
fn unbenannte_kanaele_lassen_sich_nicht_verknuepfen() {
    let (mut konfiguration, _) = benannte_anlage();

    let fehler = konfiguration
        .verknuepfung_anlegen("mock.p1.k1", "licht.flur", "taster")
        .expect_err("die Adresse ist kein benannter Datenpunkt");
    assert!(
        matches!(fehler, KonfigFehler::DatenpunktUnbenannt(_)),
        "unerwartet: {fehler}"
    );
}

/// Dieselbe Strecke zweimal waere zweimal dasselbe Umschalten bei jedem Druck
/// — die Lampe bliebe, wie sie war.
#[test]
fn dieselbe_strecke_gibt_es_nur_einmal() {
    let (mut konfiguration, _) = benannte_anlage();
    konfiguration
        .verknuepfung_anlegen("taster.flur", "licht.flur", "taster")
        .expect("anlegen");

    let fehler = konfiguration
        .verknuepfung_anlegen("taster.flur", "licht.flur", "schalter")
        .expect_err("die Strecke gibt es schon");
    assert!(
        matches!(fehler, KonfigFehler::VerknuepfungVorhanden { .. }),
        "unerwartet: {fehler}"
    );
}

/// Eine Art, die dieser Programmstand nicht kennt, wird abgewiesen und nicht
/// geraten.
#[test]
fn eine_unbekannte_eingangsart_wird_abgewiesen() {
    let (mut konfiguration, _) = benannte_anlage();

    let fehler = konfiguration
        .verknuepfung_anlegen("taster.flur", "licht.flur", "stromstoss")
        .expect_err("die Art gibt es nicht");
    assert!(
        matches!(fehler, KonfigFehler::EingangsartUnbekannt(_)),
        "unerwartet: {fehler}"
    );
}

/// Die Art laesst sich aendern, ohne die Verknuepfung neu anzulegen.
#[test]
fn die_eingangsart_laesst_sich_aendern() {
    let (mut konfiguration, _) = benannte_anlage();
    let id = konfiguration
        .verknuepfung_anlegen("taster.flur", "licht.flur", "taster")
        .expect("anlegen");

    assert!(konfiguration
        .verknuepfung_art_setzen(id, "schalter")
        .expect("aendern"));
    assert_eq!(
        konfiguration.verknuepfungen().expect("lesen")[0].art,
        "schalter"
    );

    assert!(!konfiguration
        .verknuepfung_art_setzen(999, "taster")
        .expect("es gibt keine 999"));
}

/// **Umbenennen erhaelt die Verknuepfung.** Sie haengt an der Zuordnungszeile
/// und nicht am Namen — wer beim Einmessen erst benennt und dann umbenennt,
/// verliert nichts.
#[test]
fn umbenennen_erhaelt_die_verknuepfung() {
    let (mut konfiguration, _) = benannte_anlage();
    konfiguration
        .verknuepfung_anlegen("taster.flur", "licht.flur", "taster")
        .expect("anlegen");

    konfiguration
        .zuordnung_setzen("mock.p2.k1", "licht.garderobe", None)
        .expect("umbenennen");

    let zeilen = konfiguration.verknuepfungen().expect("lesen");
    assert_eq!(
        zeilen.len(),
        1,
        "die Verknuepfung ist beim Umbenennen verschwunden"
    );
    assert_eq!(zeilen[0].ausgang, "licht.garderobe");
}

/// Der Punkt aus docs/regeln.md, "Was niemals passieren darf": eine
/// Fremdschluessel-Kaskade darf keine Nutzerkonfiguration stillschweigend
/// mitnehmen. Der Nutzer bekommt gesagt, was daran haengt.
#[test]
fn einen_namen_zu_loesen_wird_abgewiesen_solange_verknuepfungen_haengen() {
    let (mut konfiguration, _) = benannte_anlage();
    konfiguration
        .verknuepfung_anlegen("taster.flur", "licht.flur", "taster")
        .expect("anlegen");

    for adresse in ["mock.p1.k1", "mock.p2.k1"] {
        let fehler = konfiguration
            .zuordnung_loesen(adresse)
            .expect_err("das haette die Verknuepfung stillschweigend geloescht");
        let KonfigFehler::DatenpunktInVerknuepfung { verknuepfungen, .. } = &fehler else {
            panic!("unerwartet: {fehler}");
        };
        assert_eq!(
            verknuepfungen,
            &vec![String::from("taster.flur → licht.flur")]
        );
    }

    // Die Verknuepfung steht noch, und die Benennung auch.
    assert_eq!(konfiguration.verknuepfungen().expect("lesen").len(), 1);

    // Nach dem Loeschen der Verknuepfung geht es.
    let id = konfiguration.verknuepfungen().expect("lesen")[0].id;
    assert!(konfiguration.verknuepfung_loeschen(id).expect("loeschen"));
    assert!(konfiguration
        .zuordnung_loesen("mock.p1.k1")
        .expect("jetzt haengt nichts mehr daran"));
}

/// Ein unbenannter Kanal laesst sich weiterhin folgenlos „loesen".
#[test]
fn ein_unbenannter_kanal_laesst_sich_weiter_loesen() {
    let (mut konfiguration, _) = frisch_gescannt();

    assert!(!konfiguration
        .zuordnung_loesen("mock.p1.k1")
        .expect("kein Fehler"));
}

/// Verknuepfungen gehoeren in die Sicherung. Ein Backup, das die
/// Wechselschaltung im Treppenhaus vergisst, ist keins.
#[test]
fn verknuepfungen_ueberstehen_export_und_import() {
    let (mut konfiguration, _) = benannte_anlage();
    konfiguration
        .verknuepfung_anlegen("taster.flur", "licht.flur", "taster")
        .expect("anlegen");
    konfiguration
        .verknuepfung_anlegen("taster.treppe", "licht.flur", "schalter")
        .expect("anlegen");

    let sicherung = konfiguration.exportieren().expect("exportieren");
    assert_eq!(sicherung.verknuepfungen.len(), 2);

    let mut andere =
        Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank im Speicher");
    andere.importieren(&sicherung).expect("einspielen");

    let zeilen = andere.verknuepfungen().expect("lesen");
    assert_eq!(zeilen.len(), 2);
    assert_eq!(zeilen[0].eingang, "taster.flur");
    assert_eq!(zeilen[0].ausgang, "licht.flur");
    assert_eq!(zeilen[0].art, "taster");
    assert_eq!(zeilen[1].eingang, "taster.treppe");
    assert_eq!(zeilen[1].art, "schalter");
}

/// Eine von Hand veraenderte Sicherung darf keine Verknuepfung einspielen, die
/// in die falsche Richtung zeigt.
#[test]
fn eine_sicherung_mit_falscher_richtung_wird_abgewiesen() {
    let (konfiguration, _) = benannte_anlage();
    let mut sicherung = konfiguration.exportieren().expect("exportieren");
    sicherung
        .verknuepfungen
        .push(ha_konfiguration::sicherung::VerknuepfungSicherung {
            eingang: String::from("licht.flur"),
            ausgang: String::from("licht.treppe"),
            art: String::from("taster"),
        });

    let mut andere =
        Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank im Speicher");
    let fehler = andere
        .importieren(&sicherung)
        .expect_err("ein Ausgang ist kein Taster");
    assert!(
        matches!(fehler, KonfigFehler::RichtungFalsch { .. }),
        "unerwartet: {fehler}"
    );

    // Und die Zieldatenbank ist unveraendert: eine Transaktion, ganz oder gar
    // nicht.
    assert!(andere.busse().expect("lesen").is_empty());
}

/// Jede Migration darf eine bestehende Konfiguration nicht anfassen.
#[test]
fn die_migration_erhaelt_die_bestehende_konfiguration() {
    let (mut konfiguration, _) = benannte_anlage();

    assert_eq!(
        konfiguration.schema_version().expect("Version"),
        SCHEMA_VERSION
    );
    assert_eq!(SCHEMA_VERSION, 16);
    // Die Benennungen aus Schemaversion 1 stehen noch.
    assert_eq!(
        konfiguration
            .datenpunkt_richtung("licht.flur")
            .expect("lesen"),
        Some(Leserichtung::Ausgang)
    );
    assert!(konfiguration.verknuepfungen().expect("lesen").is_empty());

    // Und die Spalte aus Schemaversion 3 traegt ihre Vorgabe — genau das
    // bekommt auch ein Geraet, das vor der Migration angelegt wurde.
    let id = konfiguration
        .geraet_anlegen(
            "Deckenlicht",
            "licht",
            None,
            &BTreeMap::from([(String::from("schalten"), String::from("licht.flur"))]),
        )
        .expect("anlegen");
    assert_eq!(
        konfiguration
            .geraet(id)
            .expect("lesen")
            .map(|zeile| zeile.abschaltgrenze_ms),
        Some(120_000)
    );

    // Die Spalte aus Schemaversion 4 traegt dagegen **nichts** — und das ist
    // ihr ganzer Sinn. Eine gerechnete Vorgabe waere eine Fahrdauer, die
    // niemand gemessen hat, und daraus entstuende eine Position, die echt
    // aussieht und falsch ist.
    assert_eq!(
        konfiguration
            .geraet(id)
            .expect("lesen")
            .and_then(|zeile| zeile.fahrdauer_ms),
        None,
        "die Migration hat eine Fahrdauer erfunden"
    );

    // Und die Spalte aus Schemaversion 6 traegt „ja" — die sichere Seite. Eine
    // bestehende Anlage darf durch ein Update nicht anfangen, Positionen zu
    // laden, die ihr niemand zugesagt hat.
    assert_eq!(
        konfiguration
            .geraet(id)
            .expect("lesen")
            .map(|zeile| zeile.von_hand_verstellbar),
        Some(true),
        "die Migration hat die unsichere Vorgabe gesetzt"
    );

    // Die Spalten aus Schemaversion 15 tragen ihre Vorgabe, und die Benennung
    // steht noch. Diese Migration hat als einzige bisher eine bestehende
    // Tabelle angefasst — waere sie als Neubau geschrieben worden, haette der
    // Fremdschluessel von `zuordnung` jeden Namen mitgenommen, den der Nutzer
    // je vergeben hat. Genau das prueft diese Stelle.
    let klemmen = konfiguration.klemmen(1).expect("Klemmen lesen");
    let kanaele: Vec<_> = klemmen.iter().flat_map(|klemme| &klemme.kanaele).collect();
    assert!(
        !kanaele.is_empty(),
        "die Migration hat die Kanaele verloren"
    );
    for kanal in &kanaele {
        assert_eq!(
            kanal.art, "digital",
            "{} ist analog geworden",
            kanal.adresse
        );
        assert_eq!(kanal.einheit, None);
        assert_eq!(kanal.grenze_min, None);
        assert_eq!(kanal.grenze_max, None);
    }
    assert!(
        kanaele
            .iter()
            .any(|kanal| kanal.datenpunkt.as_deref() == Some("licht.flur")),
        "die Migration hat die Zuordnung verloren"
    );

    // Dasselbe fuer Schemaversion 16: auch sie hat `geraet` angefasst statt
    // neu gebaut. Die Umrechnungsspalten stehen leer da, und kein Geraet ist
    // dabei verlorengegangen.
    let geraete = konfiguration.geraete().expect("Geraete lesen");
    assert!(
        !geraete.is_empty(),
        "die Migration hat die Geraete verloren"
    );
    for geraet in &geraete {
        assert_eq!(
            geraet.anzeige_einheit, None,
            "{} hat eine Einheit",
            geraet.name
        );
        assert_eq!(geraet.roh_min, None);
        assert_eq!(geraet.anzeige_max, None);
        assert_eq!(geraet.umrechnung_herkunft, None);
    }
    // Und die Beobachtung, die es noch nicht geben kann.
    assert!(konfiguration
        .dimmwerte()
        .expect("Dimmwerte lesen")
        .is_empty());
}

/// Die Angabe „von Hand verstellbar" ist Konfiguration: sie laesst sich
/// aendern und ueberlebt eine Sicherung.
#[test]
fn von_hand_verstellbar_laesst_sich_setzen_und_ueberlebt_die_sicherung() {
    let (mut konfiguration, _) = benannte_anlage();
    let id = rollladen_anlegen(&mut konfiguration);

    assert!(
        konfiguration
            .geraet(id)
            .expect("lesen")
            .expect("da")
            .von_hand_verstellbar,
        "von Hand verstellbar muss die Vorgabe sein"
    );

    assert!(konfiguration
        .geraet_aendern(
            id,
            None,
            None,
            None,
            None,
            None,
            Herkunft::Hand,
            Some(false)
        )
        .expect("ändern"));

    let sicherung = konfiguration.exportieren().expect("exportieren");
    let mut andere =
        Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank im Speicher");
    andere.importieren(&sicherung).expect("importieren");

    assert_eq!(
        andere
            .geraete()
            .expect("lesen")
            .iter()
            .find(|zeile| zeile.name == "Südfenster")
            .map(|zeile| zeile.von_hand_verstellbar),
        Some(false),
        "die Angabe hat die Sicherung nicht überlebt"
    );
}

/// Die Position dagegen ist **keine** Konfiguration: sie wird gespeichert,
/// gelesen — und geht nicht in die Sicherung.
#[test]
fn die_position_wird_gespeichert_aber_nicht_gesichert() {
    let (mut konfiguration, _) = benannte_anlage();
    let id = rollladen_anlegen(&mut konfiguration);

    konfiguration
        .antriebsposition_sichern(id, Some(500), None, 1000)
        .expect("sichern");
    let zeilen = konfiguration.antriebspositionen().expect("lesen");
    assert_eq!(zeilen.len(), 1);
    assert_eq!(zeilen[0].geraet_id, id);
    assert_eq!(zeilen[0].position, Some(500));
    assert!(!zeilen[0].fuhr);

    assert_eq!(zeilen[0].richtung, None, "im Stillstand keine Richtung");
    assert_eq!(zeilen[0].gespeichert_am, Some(1000));

    // Zweimal sichern legt keine zweite Zeile an, sondern schreibt fort.
    konfiguration
        .antriebsposition_sichern(id, Some(500), Some("ab"), 2000)
        .expect("sichern");
    let zeilen = konfiguration.antriebspositionen().expect("lesen");
    assert_eq!(zeilen.len(), 1);
    // `fuhr` ergibt sich aus der Richtung — zwei Angaben, die dasselbe sagen,
    // könnten auseinanderlaufen.
    assert!(zeilen[0].fuhr);
    assert_eq!(zeilen[0].richtung.as_deref(), Some("ab"));
    assert_eq!(zeilen[0].gespeichert_am, Some(2000));

    // Eine Sicherung von gestern brächte sonst die Rollladenstellung von
    // gestern zurück.
    let sicherung = konfiguration.exportieren().expect("exportieren");
    let mut andere =
        Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank im Speicher");
    andere.importieren(&sicherung).expect("importieren");
    assert!(
        andere.antriebspositionen().expect("lesen").is_empty(),
        "die Sicherung hat eine Position mitgebracht"
    );
}

/// Wer wieder von Hand verstellen kann, hat keine gültige Position mehr. Der
/// gespeicherte Stand bliebe sonst liegen und käme bei einem späteren
/// Zurückstellen steinalt zurück.
#[test]
fn von_hand_verstellbar_wirft_die_gespeicherte_position_weg() {
    let (mut konfiguration, _) = benannte_anlage();
    let id = rollladen_anlegen(&mut konfiguration);

    konfiguration
        .geraet_aendern(
            id,
            None,
            None,
            None,
            None,
            None,
            Herkunft::Hand,
            Some(false),
        )
        .expect("ändern");
    konfiguration
        .antriebsposition_sichern(id, Some(500), None, 1000)
        .expect("sichern");

    // Eine Änderung, die die Angabe nicht anfasst, lässt die Position stehen.
    konfiguration
        .geraet_aendern(
            id,
            Some("Südfenster oben"),
            None,
            None,
            None,
            None,
            Herkunft::Hand,
            None,
        )
        .expect("ändern");
    assert_eq!(konfiguration.antriebspositionen().expect("lesen").len(), 1);

    konfiguration
        .geraet_aendern(id, None, None, None, None, None, Herkunft::Hand, Some(true))
        .expect("ändern");
    assert!(
        konfiguration
            .antriebspositionen()
            .expect("lesen")
            .is_empty(),
        "die Position hat das Zurückstellen überlebt"
    );
}

fn rollladen_anlegen(konfiguration: &mut Konfiguration) -> i64 {
    konfiguration
        .geraet_anlegen(
            "Südfenster",
            "rollladen",
            None,
            &BTreeMap::from([
                (String::from("auf"), String::from("licht.flur")),
                (String::from("ab"), String::from("licht.treppe")),
            ]),
        )
        .expect("anlegen")
}

/// Die Abschaltgrenze ist eine Konfiguration wie jede andere: sie laesst
/// sich aendern, sie ueberlebt eine Sicherung, und ein Wert, der einen Antrieb
/// stillstellen wuerde, wird abgewiesen.
#[test]
fn die_abschaltgrenze_laesst_sich_setzen_und_ueberlebt_die_sicherung() {
    let (mut konfiguration, _) = benannte_anlage();
    let id = konfiguration
        .geraet_anlegen(
            "Südfenster",
            "rollladen",
            None,
            &BTreeMap::from([
                (String::from("auf"), String::from("licht.flur")),
                (String::from("ab"), String::from("licht.treppe")),
            ]),
        )
        .expect("anlegen");

    assert!(konfiguration
        .geraet_aendern(
            id,
            None,
            None,
            None,
            Some(28_000),
            None,
            Herkunft::Hand,
            None
        )
        .expect("ändern"));
    assert_eq!(
        konfiguration
            .geraet(id)
            .expect("lesen")
            .map(|zeile| zeile.abschaltgrenze_ms),
        Some(28_000)
    );

    // Null hiesse: dieser Antrieb faehrt nie wieder.
    assert!(matches!(
        konfiguration.geraet_aendern(id, None, None, None, Some(0), None, Herkunft::Hand, None),
        Err(KonfigFehler::AbschaltgrenzeUngueltig(0))
    ));

    // Ein Name ohne Abschaltgrenze laesst die Abschaltgrenze stehen.
    assert!(konfiguration
        .geraet_aendern(
            id,
            Some("Südfenster oben"),
            None,
            None,
            None,
            None,
            Herkunft::Hand,
            None
        )
        .expect("ändern"));

    let sicherung = konfiguration.exportieren().expect("exportieren");
    let mut andere =
        Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank im Speicher");
    andere.importieren(&sicherung).expect("einspielen");

    let geraet = andere
        .geraete()
        .expect("lesen")
        .into_iter()
        .find(|zeile| zeile.name == "Südfenster oben")
        .expect("der Rollladen ist mitgekommen");
    assert_eq!(geraet.abschaltgrenze_ms, 28_000);
    assert_eq!(geraet.rollen.len(), 2);
}

/// Die Fahrdauer ist eine Messung und keine Grenze — deshalb darf sie **fehlen**,
/// und ein einmal eingetragener Wert muss sich auch wieder austragen lassen.
///
/// Das doppelte `Option` traegt genau diesen Unterschied: aussen „nicht
/// angegeben", innen „nicht gemessen". Ohne ihn bliebe eine falsch gemessene
/// Fahrdauer fuer immer stehen, und der Nutzer haette eine Position, von der er
/// weiss, dass sie nicht stimmt, ohne sie loswerden zu koennen.
#[test]
fn die_fahrdauer_laesst_sich_setzen_leeren_und_ueberlebt_die_sicherung() {
    let (mut konfiguration, _) = benannte_anlage();
    let id = konfiguration
        .geraet_anlegen(
            "Südfenster",
            "rollladen",
            None,
            &BTreeMap::from([
                (String::from("auf"), String::from("licht.flur")),
                (String::from("ab"), String::from("licht.treppe")),
            ]),
        )
        .expect("anlegen");

    let fahrdauer = |k: &Konfiguration| k.geraet(id).expect("lesen").and_then(|z| z.fahrdauer_ms);

    // Frisch angelegt: nicht gemessen. Nicht null, nicht geraten.
    assert_eq!(fahrdauer(&konfiguration), None);

    assert!(konfiguration
        .geraet_aendern(
            id,
            None,
            None,
            None,
            None,
            Some(Some(20_000)),
            Herkunft::Gemessen,
            None
        )
        .expect("ändern"));
    assert_eq!(fahrdauer(&konfiguration), Some(20_000));

    // Aussen `None` laesst sie stehen — sonst loeschte jede Umbenennung sie.
    assert!(konfiguration
        .geraet_aendern(
            id,
            Some("Südfenster oben"),
            None,
            None,
            None,
            None,
            Herkunft::Hand,
            None
        )
        .expect("ändern"));
    assert_eq!(fahrdauer(&konfiguration), Some(20_000));

    // Null waere ein Nenner von null.
    assert!(matches!(
        konfiguration.geraet_aendern(
            id,
            None,
            None,
            None,
            None,
            Some(Some(0)),
            Herkunft::Hand,
            None
        ),
        Err(KonfigFehler::FahrdauerUngueltig(0))
    ));
    assert_eq!(fahrdauer(&konfiguration), Some(20_000));

    let sicherung = konfiguration.exportieren().expect("exportieren");

    // Und sie laesst sich wieder austragen: doch nicht gemessen.
    assert!(konfiguration
        .geraet_aendern(id, None, None, None, None, Some(None), Herkunft::Hand, None)
        .expect("ändern"));
    assert_eq!(fahrdauer(&konfiguration), None);

    let mut andere =
        Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank im Speicher");
    andere.importieren(&sicherung).expect("einspielen");
    let geraet = andere
        .geraete()
        .expect("lesen")
        .into_iter()
        .find(|zeile| zeile.name == "Südfenster oben")
        .expect("der Rollladen ist mitgekommen");
    assert_eq!(
        geraet.fahrdauer_ms,
        Some(20_000),
        "die Fahrdauer hat die Sicherung nicht überlebt"
    );
    assert_eq!(
        geraet.fahrdauer_herkunft.as_deref(),
        Some("gemessen"),
        "die Herkunft hat die Sicherung nicht überlebt"
    );
}

/// Zu jeder Fahrdauer gehört, woher sie kommt — sonst weiß in einem Jahr
/// niemand mehr, ob der Wert gemessen oder geraten war.
#[test]
fn die_herkunft_der_fahrdauer_wird_mit_ihr_fortgeschrieben() {
    let (mut konfiguration, _) = benannte_anlage();
    let id = konfiguration
        .geraet_anlegen(
            "Südfenster",
            "rollladen",
            None,
            &BTreeMap::from([
                (String::from("auf"), String::from("licht.flur")),
                (String::from("ab"), String::from("licht.treppe")),
            ]),
        )
        .expect("anlegen");

    let herkunft = |k: &Konfiguration| {
        let zeile = k.geraet(id).expect("lesen").expect("da");
        (zeile.fahrdauer_herkunft, zeile.fahrdauer_seit)
    };

    // Ohne Fahrdauer gibt es auch keine Herkunft.
    assert_eq!(herkunft(&konfiguration), (None, None));

    // Eine Handeingabe traegt sich als solche ein, mit dem heutigen Datum.
    konfiguration
        .geraet_aendern(
            id,
            None,
            None,
            None,
            None,
            Some(Some(19_000)),
            Herkunft::Hand,
            None,
        )
        .expect("ändern");
    let (art, seit) = herkunft(&konfiguration);
    assert_eq!(art.as_deref(), Some("hand"));
    let heute = seit.clone().expect("ein Datum");
    assert!(
        heute.len() == 10 && heute.as_bytes()[4] == b'-',
        "kein Datum der Form JJJJ-MM-TT: {heute}"
    );

    // Nach einer Kalibrierung steht „gemessen" da.
    konfiguration
        .geraet_aendern(
            id,
            None,
            None,
            None,
            None,
            Some(Some(20_000)),
            Herkunft::Gemessen,
            None,
        )
        .expect("ändern");
    assert_eq!(herkunft(&konfiguration).0.as_deref(), Some("gemessen"));

    // Eine Änderung, die die Fahrdauer nicht anfasst, datiert die Messung
    // **nicht** um. Sonst machte jedes Umbenennen aus einer alten Messung eine
    // frische, und die Angabe wäre wertlos.
    konfiguration
        .geraet_aendern(
            id,
            Some("Südfenster oben"),
            None,
            None,
            None,
            None,
            Herkunft::Hand,
            None,
        )
        .expect("ändern");
    assert_eq!(
        herkunft(&konfiguration),
        (Some(String::from("gemessen")), Some(heute))
    );

    // Wird die Fahrdauer ausgetragen, geht die Herkunft mit: „gemessen" an
    // einem Antrieb ohne Fahrdauer wäre eine Auskunft über nichts.
    konfiguration
        .geraet_aendern(id, None, None, None, None, Some(None), Herkunft::Hand, None)
        .expect("ändern");
    assert_eq!(herkunft(&konfiguration), (None, None));
}

// ----- Der Stimmigkeitstrichter --------------------------------------------

/// Eine Pruefung, die sich zur Laufzeit scharf schalten laesst.
///
/// Damit laesst sich nachstellen, was in der Wirklichkeit ein aelterer
/// Programmstand tut: er legt einen Stand an, den die heutige Regel beanstandet.
/// Ueber den Trichter selbst geht das nicht mehr — genau das ist ja sein Zweck.
///
/// Die **Meldung** traegt absichtlich eine Zahl, die sich mit jeder Aenderung
/// bewegt; die **Kennung** bleibt fest. Wuerde ueber den Text verglichen, gaelte
/// dieselbe Altlast nach einer harmlosen Aenderung als neuer Verstoss.
fn schaltbare_pruefung() -> (ha_konfiguration::Stimmigkeitspruefung, Arc<AtomicBool>) {
    let scharf = Arc::new(AtomicBool::new(false));
    let mitleser = Arc::clone(&scharf);
    let pruefung: ha_konfiguration::Stimmigkeitspruefung = Box::new(move |stand| {
        if !mitleser.load(Ordering::Relaxed) {
            return Vec::new();
        }
        stand
            .geraete
            .iter()
            .filter(|geraet| geraet.name.starts_with('!'))
            .map(|geraet| ha_konfiguration::Verstoss {
                kennung: format!("beanstandet:{}", geraet.id),
                meldung: format!(
                    "„{}“ ist beanstandet (gerade {} Geräte)",
                    geraet.name,
                    stand.geraete.len()
                ),
            })
            .collect()
    });
    (pruefung, scharf)
}

fn mit_pruefung(pruefung: ha_konfiguration::Stimmigkeitspruefung) -> Konfiguration {
    let mut konfiguration = Konfiguration::im_speicher(pruefung).expect("Datenbank im Speicher");
    let bus = konfiguration
        .bus_sichern("mock", "Mock", "mock", None)
        .expect("Bus");
    konfiguration
        .scan_sichern(bus, &bestueckung(), JETZT)
        .expect("Scan");
    konfiguration
}

/// Ein Schreibvorgang, der einen Verstoss hinzufuegt, wird abgewiesen — und
/// nimmt dabei alles zurueck, was er schon geschrieben hatte.
#[test]
fn ein_neuer_verstoss_wird_abgewiesen_und_zurueckgenommen() {
    let (pruefung, scharf) = schaltbare_pruefung();
    let mut konfiguration = mit_pruefung(pruefung);
    scharf.store(true, Ordering::Relaxed);

    let fehler = konfiguration
        .geraet_anlegen("!schlecht", "licht", None, &BTreeMap::new())
        .expect_err("der Stand wäre unstimmig");
    match fehler {
        KonfigFehler::StandUnstimmig(verstoesse) => {
            assert_eq!(verstoesse.len(), 1);
            assert!(verstoesse[0].meldung.contains("!schlecht"));
        }
        sonst => panic!("unerwarteter Fehler: {sonst:?}"),
    }

    // Zurueckgenommen heisst zurueckgenommen: die Zeile ist nicht da.
    assert!(konfiguration.geraete().expect("lesen").is_empty());
}

/// Eine Altlast blockiert nicht jede weitere Aenderung.
///
/// Ohne diese Duldung kaeme ein Nutzer aus einer einmal unstimmigen
/// Konfiguration nicht mehr heraus — auch nicht, um sie aufzuraeumen.
#[test]
fn eine_altlast_wird_geduldet_und_laesst_sich_aufraeumen() {
    let (pruefung, scharf) = schaltbare_pruefung();
    let mut konfiguration = mit_pruefung(pruefung);

    // So, wie ein aelterer Programmstand sie hinterlassen haette.
    let altlast = konfiguration
        .geraet_anlegen("!alt", "licht", None, &BTreeMap::new())
        .expect("anlegen, solange niemand hinsieht");
    scharf.store(true, Ordering::Relaxed);

    assert_eq!(konfiguration.verstoesse().expect("prüfen").len(), 1);

    // Etwas voellig anderes zu aendern bleibt moeglich.
    konfiguration.raum_anlegen("Küche").expect("Raum anlegen");

    // Und die Altlast selbst laesst sich beseitigen.
    assert!(konfiguration.geraet_loeschen(altlast).expect("löschen"));
    assert!(konfiguration.verstoesse().expect("prüfen").is_empty());
}

/// Verglichen wird die Kennung, nie der Meldungstext.
///
/// Der Text der Altlast aendert sich hier durch die neue Zeile — die Kennung
/// nicht. Wuerde ueber den Text verglichen, gaelte dieselbe Altlast als neuer
/// Verstoss und blockierte genau die Aenderung, die man braucht.
#[test]
fn eine_altlast_bleibt_dieselbe_auch_wenn_ihre_meldung_sich_aendert() {
    let (pruefung, scharf) = schaltbare_pruefung();
    let mut konfiguration = mit_pruefung(pruefung);

    konfiguration
        .geraet_anlegen("!alt", "licht", None, &BTreeMap::new())
        .expect("anlegen");
    scharf.store(true, Ordering::Relaxed);
    let vorher = konfiguration.verstoesse().expect("prüfen");

    // Ein zweites, unbeanstandetes Geraet — es verschiebt die Zahl in der
    // Meldung der Altlast.
    konfiguration
        .geraet_anlegen("Deckenlicht", "licht", None, &BTreeMap::new())
        .expect("ein unbeanstandetes Gerät bleibt möglich");

    let nachher = konfiguration.verstoesse().expect("prüfen");
    assert_ne!(
        vorher[0].meldung, nachher[0].meldung,
        "die Meldung sollte sich für diesen Test bewegen"
    );
    assert_eq!(
        vorher[0].kennung, nachher[0].kennung,
        "die Kennung darf sich nicht bewegen"
    );
}

/// Ein zweiter Verstoss neben einer geduldeten Altlast wird trotzdem abgewiesen.
#[test]
fn neben_einer_altlast_faellt_ein_neuer_verstoss_trotzdem_auf() {
    let (pruefung, scharf) = schaltbare_pruefung();
    let mut konfiguration = mit_pruefung(pruefung);

    konfiguration
        .geraet_anlegen("!alt", "licht", None, &BTreeMap::new())
        .expect("anlegen");
    scharf.store(true, Ordering::Relaxed);

    let fehler = konfiguration
        .geraet_anlegen("!neu", "licht", None, &BTreeMap::new())
        .expect_err("der zweite Verstoß ist neu");
    match fehler {
        KonfigFehler::StandUnstimmig(verstoesse) => {
            assert_eq!(verstoesse.len(), 1, "nur der neue, nicht die Altlast");
            assert!(verstoesse[0].meldung.contains("!neu"));
        }
        sonst => panic!("unerwarteter Fehler: {sonst:?}"),
    }
}

/// Gruppen sind n:m, und die Sicherung bezeichnet ihre Mitglieder ueber Namen
/// statt ueber Zaehlnummern — sonst waere die Datei nach zwei Jahren nicht mehr
/// zu lesen und nach einem Import nicht mehr richtig.
#[test]
fn gruppen_ueberstehen_export_und_import() {
    let (mut konfiguration, _) = benannte_anlage();
    let kueche = konfiguration.raum_anlegen("Kueche").expect("Raum");

    // Zweimal derselbe Geraetename, in verschiedenen Raeumen: genau der Fall,
    // an dem eine Sicherung ohne Raumangabe zerbraeche.
    let mut ids = Vec::new();
    for (raum, punkt) in [(Some(kueche), "licht.flur"), (None, "licht.treppe")] {
        ids.push(
            konfiguration
                .geraet_anlegen(
                    "Deckenlicht",
                    "licht",
                    raum,
                    &BTreeMap::from([(String::from("schalten"), String::from(punkt))]),
                )
                .expect("Geraet anlegen"),
        );
    }

    let alle = konfiguration
        .gruppe_anlegen("Alle Lichter")
        .expect("Gruppe");
    let eines = konfiguration.gruppe_anlegen("Nur Küche").expect("Gruppe");
    konfiguration
        .gruppe_mitglieder_setzen(alle, &ids)
        .expect("Mitglieder");
    konfiguration
        .gruppe_mitglieder_setzen(eines, &ids[..1])
        .expect("Mitglieder");

    // n:m: dasselbe Geraet steht in beiden Gruppen.
    let vorher = konfiguration.gruppen().expect("Gruppen");
    assert_eq!(vorher.len(), 2);
    assert_eq!(vorher[0].mitglieder.len(), 2);
    assert_eq!(vorher[1].mitglieder.len(), 1);

    let sicherung = konfiguration.exportieren().expect("exportieren");
    // Namen statt Nummern — und der Raum steht dabei, weil erst „Name im Raum"
    // ein Geraet eindeutig macht.
    let mitglieder = &sicherung.gruppen[0].mitglieder;
    assert_eq!(mitglieder[0].geraet, "Deckenlicht");
    assert_eq!(mitglieder[0].raum.as_deref(), Some("Kueche"));
    assert_eq!(mitglieder[1].raum, None);

    let mut andere =
        Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank im Speicher");
    andere.importieren(&sicherung).expect("importieren");

    let nachher = andere.gruppen().expect("Gruppen");
    assert_eq!(nachher.len(), 2);
    assert_eq!(nachher[0].name, "Alle Lichter");
    assert_eq!(nachher[0].mitglieder.len(), 2);
    assert_eq!(nachher[1].name, "Nur Küche");
    assert_eq!(nachher[1].mitglieder.len(), 1);
    // Das eine Mitglied ist das Kuechengeraet und nicht das raumlose.
    let geraete = andere.geraete().expect("Geraete");
    let kuechengeraet = geraete
        .iter()
        .find(|geraet| geraet.raum.is_some())
        .expect("Kuechengeraet");
    assert_eq!(nachher[1].mitglieder, vec![kuechengeraet.id]);
}

/// Eine geloeschte Gruppe nimmt kein Geraet mit, ein geloeschtes Geraet faellt
/// aus seinen Gruppen. Eine Gruppe ist eine Zusammenstellung und kein Besitz.
#[test]
fn eine_gruppe_besitzt_ihre_geraete_nicht() {
    let (mut konfiguration, _) = benannte_anlage();
    let geraet = konfiguration
        .geraet_anlegen(
            "Deckenlicht",
            "licht",
            None,
            &BTreeMap::from([(String::from("schalten"), String::from("licht.flur"))]),
        )
        .expect("Geraet anlegen");
    let gruppe = konfiguration
        .gruppe_anlegen("Alle Lichter")
        .expect("Gruppe");
    konfiguration
        .gruppe_mitglieder_setzen(gruppe, &[geraet])
        .expect("Mitglieder");

    assert!(konfiguration.gruppe_loeschen(gruppe).expect("loeschen"));
    assert_eq!(konfiguration.geraete().expect("Geraete").len(), 1);

    let wieder = konfiguration
        .gruppe_anlegen("Alle Lichter")
        .expect("Gruppe");
    konfiguration
        .gruppe_mitglieder_setzen(wieder, &[geraet])
        .expect("Mitglieder");
    assert!(konfiguration.geraet_loeschen(geraet).expect("loeschen"));
    assert!(konfiguration.gruppen().expect("Gruppen")[0]
        .mitglieder
        .is_empty());
}

/// Ein Geraet, das es nicht gibt, und dasselbe Geraet zweimal: beides wird
/// abgewiesen und nicht stillschweigend bereinigt.
#[test]
fn eine_gruppe_nimmt_kein_unbekanntes_und_kein_doppeltes_mitglied() {
    let (mut konfiguration, _) = benannte_anlage();
    let geraet = konfiguration
        .geraet_anlegen(
            "Deckenlicht",
            "licht",
            None,
            &BTreeMap::from([(String::from("schalten"), String::from("licht.flur"))]),
        )
        .expect("Geraet anlegen");
    let gruppe = konfiguration
        .gruppe_anlegen("Alle Lichter")
        .expect("Gruppe");

    assert!(matches!(
        konfiguration.gruppe_mitglieder_setzen(gruppe, &[9999]),
        Err(KonfigFehler::GeraetUnbekannt(9999))
    ));
    assert!(matches!(
        konfiguration.gruppe_mitglieder_setzen(gruppe, &[geraet, geraet]),
        Err(KonfigFehler::GeraetDoppeltInGruppe(_))
    ));
    // Und die Gruppe steht unveraendert da: der Sicherungspunkt hat
    // zurueckgenommen, was angefangen war.
    assert!(konfiguration.gruppen().expect("Gruppen")[0]
        .mitglieder
        .is_empty());
}

/// Szenen überstehen Export und Import, und die Ziele kommen unverändert
/// zurück — auch die Position, die keine Wahrheitsangabe ist.
#[test]
fn szenen_ueberstehen_export_und_import() {
    let (mut konfiguration, _) = benannte_anlage();
    let wohnen = konfiguration.raum_anlegen("Wohnen").expect("Raum");
    let licht = konfiguration
        .geraet_anlegen(
            "Deckenlicht",
            "licht",
            Some(wohnen),
            &BTreeMap::from([(String::from("schalten"), String::from("licht.flur"))]),
        )
        .expect("Geraet anlegen");
    let zweites = konfiguration
        .geraet_anlegen(
            "Stehlampe",
            "licht",
            None,
            &BTreeMap::from([(String::from("schalten"), String::from("licht.treppe"))]),
        )
        .expect("Geraet anlegen");

    let szene = konfiguration.szene_anlegen("Fernsehen").expect("Szene");
    konfiguration
        .szene_schritte_setzen(
            szene,
            &[
                SzenenschrittZeile {
                    geraet_id: licht,
                    art: String::from("schalten"),
                    wert: 0,
                },
                SzenenschrittZeile {
                    geraet_id: zweites,
                    art: String::from("schalten"),
                    wert: 1,
                },
            ],
        )
        .expect("Schritte");

    let sicherung = konfiguration.exportieren().expect("exportieren");
    assert_eq!(sicherung.szenen.len(), 1);
    // Namen statt Nummern, und der Raum gehört dazu.
    let schritte = &sicherung.szenen[0].schritte;
    assert_eq!(schritte[0].geraet, "Deckenlicht");
    assert_eq!(schritte[0].raum.as_deref(), Some("Wohnen"));
    assert_eq!(schritte[1].raum, None);

    let mut andere =
        Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank im Speicher");
    andere.importieren(&sicherung).expect("importieren");

    let nachher = andere.szenen().expect("Szenen");
    assert_eq!(nachher.len(), 1);
    assert_eq!(nachher[0].name, "Fernsehen");
    assert_eq!(nachher[0].schritte.len(), 2);
    let werte: Vec<i64> = nachher[0].schritte.iter().map(|s| s.wert).collect();
    assert_eq!(werte, vec![0, 1]);
}

/// Ein Gerät hat höchstens **ein** Ziel je Szene: welches gälte, entschiede
/// sonst die Reihenfolge. Und ein Gerät, das es nicht gibt, wird abgewiesen.
#[test]
fn eine_szene_nimmt_kein_doppeltes_und_kein_unbekanntes_geraet() {
    let (mut konfiguration, _) = benannte_anlage();
    let licht = konfiguration
        .geraet_anlegen(
            "Deckenlicht",
            "licht",
            None,
            &BTreeMap::from([(String::from("schalten"), String::from("licht.flur"))]),
        )
        .expect("Geraet anlegen");
    let szene = konfiguration.szene_anlegen("Abend").expect("Szene");

    let schritt = |wert| SzenenschrittZeile {
        geraet_id: licht,
        art: String::from("schalten"),
        wert,
    };

    assert!(matches!(
        konfiguration.szene_schritte_setzen(szene, &[schritt(0), schritt(1)]),
        Err(KonfigFehler::GeraetDoppeltInSzene(_))
    ));
    assert!(matches!(
        konfiguration.szene_schritte_setzen(
            szene,
            &[SzenenschrittZeile {
                geraet_id: 9999,
                art: String::from("schalten"),
                wert: 1,
            }],
        ),
        Err(KonfigFehler::GeraetUnbekannt(9999))
    ));

    // Und die Szene steht unverändert da.
    assert!(konfiguration.szenen().expect("Szenen")[0]
        .schritte
        .is_empty());
}

/// Ein gelöschtes Gerät nimmt seinen Schritt mit, eine gelöschte Szene kein
/// Gerät.
#[test]
fn eine_szene_besitzt_ihre_geraete_nicht() {
    let (mut konfiguration, _) = benannte_anlage();
    let licht = konfiguration
        .geraet_anlegen(
            "Deckenlicht",
            "licht",
            None,
            &BTreeMap::from([(String::from("schalten"), String::from("licht.flur"))]),
        )
        .expect("Geraet anlegen");
    let szene = konfiguration.szene_anlegen("Abend").expect("Szene");
    konfiguration
        .szene_schritte_setzen(
            szene,
            &[SzenenschrittZeile {
                geraet_id: licht,
                art: String::from("schalten"),
                wert: 1,
            }],
        )
        .expect("Schritte");

    assert!(konfiguration.geraet_loeschen(licht).expect("loeschen"));
    assert!(konfiguration.szenen().expect("Szenen")[0]
        .schritte
        .is_empty());
}

// ----- Zugang ---------------------------------------------------------------

/// Ohne vergebene PIN ist die Konfiguration offen — und `pin_stimmt` sagt
/// trotzdem nein. „Stimmt die PIN" und „gilt hier ein Schutz" sind zwei
/// Fragen; wer sie zusammenfasst, lässt den Aufrufer raten, welche er gestellt
/// hat.
#[test]
fn ohne_vergebene_pin_ist_der_zugang_offen() {
    let konfiguration =
        Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank im Speicher");

    assert!(!konfiguration.pin_gesetzt().expect("lesen"));
    assert!(!konfiguration.pin_stimmt("1234").expect("pruefen"));
}

/// Die gesetzte PIN wird erkannt, jede andere abgewiesen — und in der Datenbank
/// steht sie nicht im Klartext.
#[test]
fn eine_gesetzte_pin_wird_erkannt_und_eine_falsche_abgewiesen() {
    let mut konfiguration =
        Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank im Speicher");
    konfiguration.pin_setzen("2468", JETZT).expect("PIN setzen");

    assert!(konfiguration.pin_gesetzt().expect("lesen"));
    assert!(konfiguration.pin_stimmt("2468").expect("pruefen"));
    assert!(!konfiguration.pin_stimmt("2469").expect("pruefen"));
    assert!(!konfiguration.pin_stimmt("").expect("pruefen"));
}

/// Vier bis acht Ziffern, sonst nichts: die Zifferntastatur am Panel gibt nichts
/// anderes her, und eine dreistellige PIN ist keine.
#[test]
fn die_pin_nimmt_nur_vier_bis_acht_ziffern() {
    let mut konfiguration =
        Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank im Speicher");

    for eingabe in ["", "123", "123456789", "12a4", "12 4", "１２３４"] {
        let fehler = konfiguration
            .pin_setzen(eingabe, JETZT)
            .expect_err("angenommen");
        assert!(
            matches!(fehler, KonfigFehler::PinUnzulaessig),
            "unerwartet für {eingabe:?}: {fehler}"
        );
    }
    assert!(
        !konfiguration.pin_gesetzt().expect("lesen"),
        "eine abgewiesene Eingabe hat trotzdem geschützt"
    );

    konfiguration.pin_setzen("1234", JETZT).expect("vier");
    konfiguration
        .pin_setzen("12345678", JETZT)
        .expect("acht Ziffern");
    assert!(konfiguration.pin_stimmt("12345678").expect("pruefen"));
}

/// Eine neue PIN ersetzt die alte, und das Entfernen macht wieder auf. Beides
/// ist die bewusste Entscheidung des Nutzers und kein Fehlerfall.
#[test]
fn eine_neue_pin_ersetzt_die_alte_und_entfernen_macht_wieder_auf() {
    let mut konfiguration =
        Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank im Speicher");

    konfiguration.pin_setzen("1234", JETZT).expect("erste PIN");
    konfiguration.pin_setzen("5678", JETZT).expect("zweite PIN");
    assert!(!konfiguration.pin_stimmt("1234").expect("pruefen"));
    assert!(konfiguration.pin_stimmt("5678").expect("pruefen"));

    konfiguration.pin_entfernen().expect("entfernen");
    assert!(!konfiguration.pin_gesetzt().expect("lesen"));
    assert!(!konfiguration.pin_stimmt("5678").expect("pruefen"));
}

/// Zweimal dieselbe PIN ergibt zwei verschiedene Hashes: jeder bekommt sein
/// eigenes Salt. Ohne das verriete schon der Vergleich zweier Anlagen, dass
/// beide dieselbe PIN tragen.
#[test]
fn zwei_gleiche_pins_ergeben_zwei_verschiedene_hashes() {
    let mut eine =
        Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank im Speicher");
    let mut andere =
        Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank im Speicher");
    eine.pin_setzen("1234", JETZT).expect("PIN");
    andere.pin_setzen("1234", JETZT).expect("PIN");

    assert_ne!(
        eine.pin_hash_fuer_test().expect("lesen"),
        andere.pin_hash_fuer_test().expect("lesen")
    );
    assert!(eine.pin_stimmt("1234").expect("pruefen"));
    assert!(andere.pin_stimmt("1234").expect("pruefen"));
}

/// Der Zugang gehört zum Gerät und nicht zur Anlage: er steht in keiner
/// Sicherung, und wer eine einspielt, tauscht seine Räume aus — nicht sein
/// Schloss.
#[test]
fn der_zugang_steht_in_keiner_sicherung_und_ueberlebt_einen_import() {
    let (mut quell, _) = benannte_anlage();
    quell.pin_setzen("1234", JETZT).expect("PIN");
    let sicherung = quell.exportieren().expect("exportieren");
    // Die `Sicherung` hat gar kein Feld dafuer — das ist die eigentliche Zusage.

    let (mut ziel, _) = benannte_anlage();
    ziel.pin_setzen("8765", JETZT).expect("PIN");
    ziel.importieren(&sicherung).expect("importieren");

    assert!(
        ziel.pin_stimmt("8765").expect("pruefen"),
        "der Import hat das Schloss ausgetauscht"
    );
}

// ----- Standort und Ortszeit -----------------------------------------------

/// Ohne Standort gibt es keine Sonnenzeiten — und keine erfundenen.
#[test]
fn ein_frischer_bestand_hat_keinen_standort() {
    let konfiguration = Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank");
    assert_eq!(konfiguration.standort().expect("lesen"), None);
}

#[test]
fn der_standort_ueberlebt_das_schreiben_und_wird_ersetzt() {
    let mut konfiguration =
        Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank");
    konfiguration
        .standort_setzen(52.5200, 13.4050, JETZT)
        .expect("setzen");
    assert_eq!(
        konfiguration.standort().expect("lesen"),
        Some((52.5200, 13.4050))
    );

    // Ein zweiter Standort ersetzt den ersten, statt eine zweite Zeile
    // anzulegen: es gibt eine Anlage und nicht mehrere.
    konfiguration
        .standort_setzen(48.1372, 11.5756, JETZT + 60)
        .expect("setzen");
    assert_eq!(
        konfiguration.standort().expect("lesen"),
        Some((48.1372, 11.5756))
    );
}

/// Die Probe auf die Zeitzonen-Auskunft, die auf **jedem** Rechner gilt: was
/// zerlegt wurde, laesst sich wieder zusammensetzen.
///
/// Absichtlich keine feste Uhrzeit — die haenge an der Zeitzone des Rechners,
/// auf dem der Test laeuft. Was die Ortszeit fachlich bewirkt, steht in
/// `ha_geraete::zeitplan` und wird dort gegen eine Attrappe geprueft.
#[test]
fn ortszeit_und_zeitpunkt_gehen_hin_und_zurueck() {
    let konfiguration =
        Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank");

    // Vier ueber das Jahr verteilte Zeitpunkte, damit Sommer- und Normalzeit
    // beide vorkommen, wo es sie gibt.
    for zeitpunkt in [
        1_767_225_600, // 1. Januar 2026
        1_774_915_200, // 31. Maerz 2026
        1_782_950_400, // 2. Juli 2026
        1_792_281_600, // 18. Oktober 2026
    ] {
        let angabe = konfiguration.ortszeit(zeitpunkt).expect("Ortszeit").expect("Angabe");
        let zurueck = konfiguration
            .ortszeitpunkt(
                angabe.jahr,
                angabe.monat,
                angabe.tag,
                angabe.stunde,
                angabe.minute,
            )
            .expect("Zeitpunkt")
            .expect("Angabe");
        // Die Sekunden fallen weg — mehr Unterschied darf nicht sein.
        assert_eq!(
            zurueck,
            zeitpunkt - zeitpunkt.rem_euclid(60),
            "{zeitpunkt}: {angabe:?}"
        );
    }
}

/// Die Ortszeit ist die des Rechners und nicht die Weltzeit — sonst waere die
/// ganze Uebung sinnlos. Geprueft wird der **Versatz**, nicht die Uhrzeit: er
/// ist immer ein Vielfaches einer Viertelstunde und liegt zwischen -12 und +14
/// Stunden. Das gilt in jeder Zeitzone der Erde.
#[test]
fn der_versatz_zur_weltzeit_ist_eine_zeitzone() {
    let konfiguration =
        Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank");
    let zeitpunkt = 1_782_950_400;
    let angabe = konfiguration.ortszeit(zeitpunkt).expect("Ortszeit").expect("Angabe");

    // Dieselbe Angabe noch einmal, aber als Weltzeit gelesen.
    let als_weltzeit: i64 = konfiguration
        .ortszeit(0)
        .expect("Ortszeit")
        .map(|_| {
            // Tage seit der Epoche fuer die zerlegte Angabe, nach dem
            // Verfahren von Howard Hinnant — hier ausgeschrieben, damit der
            // Test nicht von der Rechnung abhaengt, die er pruefen soll.
            let jahr = i64::from(angabe.jahr) - i64::from(angabe.monat <= 2);
            let monat = i64::from(angabe.monat);
            let aera = jahr.div_euclid(400);
            let jahr_in_aera = jahr - aera * 400;
            let tag_im_jahr = (153 * (monat + if monat > 2 { -3 } else { 9 }) + 2) / 5
                + i64::from(angabe.tag)
                - 1;
            let tag_in_aera =
                jahr_in_aera * 365 + jahr_in_aera / 4 - jahr_in_aera / 100 + tag_im_jahr;
            let tage = aera * 146_097 + tag_in_aera - 719_468;
            tage * 86_400 + i64::from(angabe.stunde) * 3_600 + i64::from(angabe.minute) * 60
        })
        .expect("Angabe");

    let versatz = als_weltzeit - zeitpunkt;
    assert_eq!(versatz % 900, 0, "Versatz {versatz} ist keine Zeitzone");
    assert!(
        (-12 * 3_600..=14 * 3_600).contains(&versatz),
        "Versatz {versatz} liegt ausserhalb jeder Zeitzone"
    );
}

/// Der Standort gehört zur **Anlage** und reist deshalb in der Sicherung mit —
/// anders als der Zugang, der zum Gerät gehört.
#[test]
fn der_standort_reist_in_der_sicherung_mit() {
    let (mut quell, _) = benannte_anlage();
    quell.standort_setzen(52.5200, 13.4050, JETZT).expect("setzen");
    let sicherung = quell.exportieren().expect("exportieren");

    let (mut ziel, _) = benannte_anlage();
    ziel.importieren(&sicherung).expect("importieren");
    assert_eq!(ziel.standort().expect("lesen"), Some((52.5200, 13.4050)));

    // Und eine Sicherung ohne Standort nimmt den vorhandenen mit: sie ersetzt
    // die Konfiguration als Ganzes.
    let (leere, _) = benannte_anlage();
    let ohne = leere.exportieren().expect("exportieren");
    ziel.importieren(&ohne).expect("importieren");
    assert_eq!(ziel.standort().expect("lesen"), None);
}

// ----- Zeitpläne ------------------------------------------------------------

fn zeitplan_um(name: &str, stunde: u8, geraet_id: i64) -> ZeitplanEingabe {
    ZeitplanEingabe {
        name: String::from(name),
        aktiv: true,
        zeitart: String::from("uhr"),
        stunde: Some(stunde),
        minute: Some(0),
        tage: 0b111_1111,
        geraet_id: Some(geraet_id),
        handlung_art: Some(String::from("schalten")),
        handlung_wert: Some(1),
        ..ZeitplanEingabe::default()
    }
}

#[test]
fn ein_zeitplan_ueberlebt_das_anlegen_und_aendern() {
    let (mut konfiguration, _) = benannte_anlage();
    let geraet = licht_anlegen(&mut konfiguration, 1, "Deckenlicht", None);

    let id = konfiguration
        .zeitplan_anlegen(&zeitplan_um("Abends", 20, geraet))
        .expect("anlegen");
    let zeile = konfiguration.zeitplan(id).expect("lesen").expect("Zeile");
    assert_eq!(zeile.name, "Abends");
    assert!(zeile.aktiv);
    assert_eq!(zeile.stunde, Some(20));
    assert_eq!(zeile.tage, 0b111_1111);
    assert_eq!(zeile.zuletzt_ausgeloest, None);
    assert_eq!(zeile.ausgesetzt_bis, None);

    let mut geaendert = zeitplan_um("Abends", 21, geraet);
    geaendert.aktiv = false;
    assert!(konfiguration
        .zeitplan_aendern(id, &geaendert)
        .expect("ändern"));
    let zeile = konfiguration.zeitplan(id).expect("lesen").expect("Zeile");
    assert_eq!(zeile.stunde, Some(21));
    assert!(!zeile.aktiv);

    assert!(konfiguration.zeitplan_loeschen(id).expect("löschen"));
    assert_eq!(konfiguration.zeitplan(id).expect("lesen"), None);
}

/// Das Aussetzen ist eine Bedienung und keine Konfiguration: eine Änderung am
/// Zeitplan nimmt es nicht zurück.
#[test]
fn eine_aenderung_hebt_das_aussetzen_nicht_auf() {
    let (mut konfiguration, _) = benannte_anlage();
    let geraet = licht_anlegen(&mut konfiguration, 1, "Deckenlicht", None);
    let id = konfiguration
        .zeitplan_anlegen(&zeitplan_um("Abends", 20, geraet))
        .expect("anlegen");

    assert!(konfiguration
        .zeitplan_aussetzen(id, Some(JETZT + 86_400))
        .expect("aussetzen"));
    konfiguration
        .zeitplan_ausgeloest(id, JETZT)
        .expect("vermerken");

    konfiguration
        .zeitplan_aendern(id, &zeitplan_um("Abends früher", 19, geraet))
        .expect("ändern");

    let zeile = konfiguration.zeitplan(id).expect("lesen").expect("Zeile");
    assert_eq!(zeile.name, "Abends früher");
    assert_eq!(zeile.ausgesetzt_bis, Some(JETZT + 86_400));
    assert_eq!(zeile.zuletzt_ausgeloest, Some(JETZT));
}

/// Ein gelöschtes Gerät nimmt seinen Zeitplan mit — er wäre ohne sein Ziel
/// keiner.
#[test]
fn ein_geloeschtes_geraet_nimmt_seinen_zeitplan_mit() {
    let (mut konfiguration, _) = benannte_anlage();
    let geraet = licht_anlegen(&mut konfiguration, 1, "Deckenlicht", None);
    let id = konfiguration
        .zeitplan_anlegen(&zeitplan_um("Abends", 20, geraet))
        .expect("anlegen");

    konfiguration.geraet_loeschen(geraet).expect("löschen");
    assert_eq!(konfiguration.zeitplan(id).expect("lesen"), None);
}

/// Was in der Sicherung steht, ist die Konfiguration — nicht das Aussetzen von
/// heute abend und nicht der Vermerk über die letzte Auslösung.
#[test]
fn ein_zeitplan_reist_in_der_sicherung_mit_ohne_seine_bedienung() {
    let (mut quell, _) = benannte_anlage();
    let geraet = licht_anlegen(&mut quell, 1, "Deckenlicht", None);
    let id = quell
        .zeitplan_anlegen(&zeitplan_um("Abends", 20, geraet))
        .expect("anlegen");
    quell.zeitplan_aussetzen(id, Some(JETZT)).expect("aussetzen");
    quell.zeitplan_ausgeloest(id, JETZT).expect("vermerken");

    let sicherung = quell.exportieren().expect("exportieren");
    assert_eq!(sicherung.zeitplaene.len(), 1);
    assert_eq!(sicherung.zeitplaene[0].zielart, "geraet");

    let (mut ziel, _) = benannte_anlage();
    ziel.importieren(&sicherung).expect("importieren");
    let zeilen = ziel.zeitplaene().expect("lesen");
    assert_eq!(zeilen.len(), 1);
    assert_eq!(zeilen[0].name, "Abends");
    assert_eq!(zeilen[0].stunde, Some(20));
    assert_eq!(
        zeilen[0].ausgesetzt_bis, None,
        "das Aussetzen von gestern kam zurück"
    );
    assert_eq!(zeilen[0].zuletzt_ausgeloest, None);
}

/// Der Stand trägt die Zeitpläne — er ist das, was die Stimmigkeitsregel
/// sieht. Ob ein Zeitplan zu seinem Gerät paßt, entscheidet `ha_api::stimmigkeit`;
/// dieses Crate deutet Gerätearten nicht.
#[test]
fn der_stand_traegt_die_zeitplaene_und_den_standort() {
    let (mut konfiguration, _) = benannte_anlage();
    let geraet = licht_anlegen(&mut konfiguration, 1, "Deckenlicht", None);

    let stand = konfiguration.stand().expect("Stand");
    assert!(stand.zeitplaene.is_empty());
    assert!(!stand.standort_gesetzt);

    konfiguration
        .zeitplan_anlegen(&zeitplan_um("Abends", 20, geraet))
        .expect("anlegen");
    konfiguration
        .standort_setzen(52.5200, 13.4050, JETZT)
        .expect("setzen");

    let stand = konfiguration.stand().expect("Stand");
    assert_eq!(stand.zeitplaene.len(), 1);
    assert_eq!(stand.zeitplaene[0].geraet_id, Some(geraet));
    assert_eq!(stand.zeitplaene[0].handlung_art.as_deref(), Some("schalten"));
    assert!(stand.standort_gesetzt);
}

// ----- Grenzwerte analoger Ausgaenge ----------------------------------------

/// Ein analoger Kanal, wie der Scan ihn meldet.
fn analogfund(
    position: u16,
    kanal: u16,
    typ: &str,
    richtung: Leserichtung,
    einheit: &str,
) -> Kanalfund {
    Kanalfund {
        art: ha_kern::quelle::Kanalart::Analog {
            einheit: String::from(einheit),
        },
        ..fund(position, kanal, typ, richtung)
    }
}

/// Die Bestueckung von oben, dazu ein Stellausgang und ein Temperatureingang.
///
/// Beide Richtungen, weil `analogausgaenge` genau zwischen ihnen unterscheiden
/// muss: ein Fuehler hat keine Grenzwerte, er misst, was ist.
fn bestueckung_mit_analog() -> Vec<Kanalfund> {
    let mut funde = bestueckung();
    funde.push(analogfund(3, 1, "EL4004", Leserichtung::Ausgang, "%"));
    funde.push(analogfund(3, 2, "EL4004", Leserichtung::Ausgang, "%"));
    funde.push(analogfund(4, 1, "EL3204", Leserichtung::Eingang, "°C"));
    funde
}

fn analog_gescannt() -> (Konfiguration, i64) {
    let mut konfiguration =
        Konfiguration::im_speicher(Konfiguration::ohne_pruefung()).expect("Datenbank im Speicher");
    let bus_id = konfiguration
        .bus_sichern("mock", "Schaltschrank", "mock", None)
        .expect("Bus anlegen");
    konfiguration
        .scan_sichern(bus_id, &bestueckung_mit_analog(), JETZT)
        .expect("Scan sichern");
    (konfiguration, bus_id)
}

/// Die Grenzen eines Ausgangs, so wie `analoggrenzen_aufbauen` sie liest.
fn grenzen_von(konfiguration: &Konfiguration, adresse: &str) -> Option<(i32, i32)> {
    let zeile = konfiguration
        .analogausgaenge()
        .expect("Analogausgaenge lesen")
        .into_iter()
        .find(|zeile| zeile.adresse == adresse)
        .unwrap_or_else(|| panic!("{adresse} steht nicht in der Liste"));
    zeile.grenze_min.zip(zeile.grenze_max)
}

/// Der Weg, den die Oberflaeche geht: eintragen, nachlesen, zuruecknehmen.
#[test]
fn grenzen_lassen_sich_setzen_und_zuruecknehmen() {
    let (mut konfiguration, _) = analog_gescannt();

    assert_eq!(grenzen_von(&konfiguration, "mock.p3.k1"), None);

    konfiguration
        .kanal_grenzen_setzen("mock.p3.k1", Some((20_000, 80_000)))
        .expect("Grenzen eintragen");
    assert_eq!(
        grenzen_von(&konfiguration, "mock.p3.k1"),
        Some((20_000, 80_000))
    );

    // Der Nachbarkanal bleibt unberuehrt — die Grenzen haengen am Draht und
    // nicht an der Klemme.
    assert_eq!(grenzen_von(&konfiguration, "mock.p3.k2"), None);

    konfiguration
        .kanal_grenzen_setzen("mock.p3.k1", None)
        .expect("Grenzen zuruecknehmen");
    assert_eq!(grenzen_von(&konfiguration, "mock.p3.k1"), None);
}

/// Umbenennen ist keine Umverdrahtung: die Grenzen bleiben am Kanal.
#[test]
fn die_grenzen_ueberleben_das_umbenennen_des_datenpunkts() {
    let (mut konfiguration, _) = analog_gescannt();
    konfiguration
        .zuordnung_setzen("mock.p3.k1", "dimmer.wohnen", None)
        .expect("benennen");
    konfiguration
        .kanal_grenzen_setzen("mock.p3.k1", Some((0, 60_000)))
        .expect("Grenzen eintragen");

    konfiguration
        .zuordnung_setzen("mock.p3.k1", "dimmer.esszimmer", None)
        .expect("umbenennen");

    let zeilen = konfiguration.analogausgaenge().expect("Liste");
    let zeile = zeilen
        .iter()
        .find(|zeile| zeile.adresse == "mock.p3.k1")
        .expect("der Ausgang steht in der Liste");
    assert_eq!(zeile.datenpunkt, "dimmer.esszimmer");
    assert_eq!(zeile.grenze_min.zip(zeile.grenze_max), Some((0, 60_000)));
}

/// Ein Bereich, den kein Wert einhalten kann, wird abgewiesen — mit einem
/// Grund, den ein Mensch lesen kann, und ohne etwas zu hinterlassen.
#[test]
fn ein_verdrehter_bereich_wird_abgewiesen() {
    let (mut konfiguration, _) = analog_gescannt();
    konfiguration
        .kanal_grenzen_setzen("mock.p3.k1", Some((0, 60_000)))
        .expect("Grenzen eintragen");

    let fehler = konfiguration
        .kanal_grenzen_setzen("mock.p3.k1", Some((80_000, 20_000)))
        .expect_err("ein leerer Bereich ist keine Grenze");
    assert!(matches!(fehler, KonfigFehler::GrenzenVerdreht { .. }));

    // Der alte Eintrag steht unveraendert da.
    assert_eq!(
        grenzen_von(&konfiguration, "mock.p3.k1"),
        Some((0, 60_000)),
        "die abgewiesene Eingabe hat den bestehenden Bereich angetastet"
    );

    // Ein Bereich aus einem einzigen Wert ist dagegen erlaubt: er ist eng,
    // aber einhaltbar.
    konfiguration
        .kanal_grenzen_setzen("mock.p3.k1", Some((30_000, 30_000)))
        .expect("ein Punkt ist ein Bereich");
}

/// Grenzwerte gibt es nur, wo auch etwas zu begrenzen ist.
///
/// Ein Bitkanal hat keinen Bereich. Ein **Temperaturfuehler** hat einen, aber
/// er misst, was ist — eingetragene Zahlen stuenden dort wirkungslos herum,
/// denn `analogausgaenge` liest nur Ausgaenge und die Sicherheitsschicht
/// bekaeme sie nie zu sehen. Eine Grenze, die nichts begrenzt, ist schlimmer
/// als keine.
#[test]
fn grenzen_gibt_es_nur_an_einem_analogausgang() {
    let (mut konfiguration, _) = analog_gescannt();

    for adresse in ["mock.p2.k1", "mock.p4.k1"] {
        assert!(
            matches!(
                konfiguration.kanal_grenzen_setzen(adresse, Some((0, 100_000))),
                Err(KonfigFehler::GrenzenNurAnAnalogkanal(_))
            ),
            "{adresse} hat Grenzwerte angenommen"
        );
    }
    assert!(matches!(
        konfiguration.kanal_grenzen_setzen("mock.p9.k9", Some((0, 100_000))),
        Err(KonfigFehler::KanalUnbekannt(_))
    ));

    // Das Zuruecknehmen an einem Bitkanal ist dagegen kein Fehler: dort ist
    // nichts einzutragen, also auch nichts falsch daran, dass nichts steht.
    konfiguration
        .kanal_grenzen_setzen("mock.p2.k1", None)
        .expect("nichts zurueckzunehmen ist kein Fehler");
}

/// **Jeder** Analogausgang steht in der Liste, auch der unbenannte und der ohne
/// Grenzen. Faende er hier nicht statt, waere er der Sicherheitsschicht als
/// gewoehnlicher Schaltausgang bekannt.
#[test]
fn die_liste_fuehrt_auch_den_unbenannten_ausgang_ohne_grenzen() {
    let (mut konfiguration, _) = analog_gescannt();
    konfiguration
        .zuordnung_setzen("mock.p3.k1", "dimmer.wohnen", None)
        .expect("benennen");

    let zeilen = konfiguration.analogausgaenge().expect("Liste");
    let namen: Vec<&str> = zeilen
        .iter()
        .map(|zeile| zeile.datenpunkt.as_str())
        .collect();

    // Der benannte unter seinem Namen, der unbenannte unter seiner Adresse —
    // genau so, wie `zuordnung_aufbauen` ihn auch fuehrt.
    assert_eq!(namen, vec!["dimmer.wohnen", "mock.p3.k2"]);
    assert!(
        zeilen.iter().all(|zeile| zeile.grenze_min.is_none()),
        "ohne Eintrag darf keine Grenze dastehen"
    );
    assert_eq!(zeilen[0].einheit.as_deref(), Some("%"));

    // Der Temperaturfuehler ist kein Ausgang und hat nichts zu begrenzen.
    assert!(
        !zeilen.iter().any(|zeile| zeile.adresse == "mock.p4.k1"),
        "ein Eingang ist in der Liste der Ausgaenge gelandet"
    );
}

/// Steckt an demselben Draht eine andere Art Klemme, sind die Grenzen fort.
///
/// Sie beschrieben, was vorher dort hing. Ein Bereich, der einen Dimmer meinte
/// und nun an einem Relais stuende, waere schlimmer als keiner.
#[test]
fn ein_kanal_der_die_art_wechselt_verliert_seine_grenzen() {
    let (mut konfiguration, bus_id) = analog_gescannt();
    konfiguration
        .zuordnung_setzen("mock.p3.k1", "dimmer.wohnen", None)
        .expect("benennen");
    konfiguration
        .kanal_grenzen_setzen("mock.p3.k1", Some((20_000, 80_000)))
        .expect("Grenzen eintragen");

    // Derselbe Scan noch einmal: nichts hat sich geaendert, also bleibt alles
    // stehen. Ein erneuter Scan darf keine Konfiguration kosten.
    konfiguration
        .scan_sichern(bus_id, &bestueckung_mit_analog(), JETZT + 60)
        .expect("Scan sichern");
    assert_eq!(
        grenzen_von(&konfiguration, "mock.p3.k1"),
        Some((20_000, 80_000)),
        "ein unveraenderter Scan hat die Grenzen abgeraeumt"
    );

    // Jetzt steckt dort eine Schaltklemme.
    let mut umgebaut = bestueckung();
    umgebaut.push(fund(3, 1, "EL2008", Leserichtung::Ausgang));
    konfiguration
        .scan_sichern(bus_id, &umgebaut, JETZT + 120)
        .expect("Scan sichern");

    assert!(
        konfiguration
            .analogausgaenge()
            .expect("Liste")
            .iter()
            .all(|zeile| zeile.adresse != "mock.p3.k1"),
        "der Kanal gilt weiter als Analogausgang"
    );
    // Die Benennung ueberlebt den Umbau — sie ist Nutzerarbeit, die Grenzen
    // waren eine Aussage ueber die alte Klemme.
    let klemmen = konfiguration.klemmen(bus_id).expect("Klemmen");
    let kanal = klemmen
        .iter()
        .flat_map(|klemme| &klemme.kanaele)
        .find(|kanal| kanal.adresse == "mock.p3.k1")
        .expect("der Kanal steht noch da");
    assert_eq!(kanal.art, "digital");
    assert_eq!(kanal.einheit, None);
    assert_eq!(kanal.grenze_min, None);
    assert_eq!(kanal.grenze_max, None);
    assert_eq!(kanal.datenpunkt.as_deref(), Some("dimmer.wohnen"));
}

/// Wer seine Anlage auf neue Hardware umzieht, will nicht, dass jeder Dimmer
/// wieder bei „nimmt keinen Wert an" anfängt.
#[test]
fn die_sicherung_traegt_art_einheit_und_grenzen() {
    let (mut konfiguration, _) = analog_gescannt();
    konfiguration
        .zuordnung_setzen("mock.p3.k1", "dimmer.wohnen", None)
        .expect("benennen");
    konfiguration
        .kanal_grenzen_setzen("mock.p3.k1", Some((20_000, 80_000)))
        .expect("Grenzen eintragen");

    let sicherung = konfiguration.exportieren().expect("Export");
    let kanal = sicherung
        .busse
        .iter()
        .flat_map(|bus| &bus.klemmen)
        .flat_map(|klemme| &klemme.kanaele)
        .find(|kanal| kanal.adresse == "mock.p3.k1")
        .expect("der Ausgang steht in der Sicherung");
    assert_eq!(kanal.art, "analog");
    assert_eq!(kanal.einheit.as_deref(), Some("%"));
    assert_eq!(kanal.grenze_min, Some(20_000));
    assert_eq!(kanal.grenze_max, Some(80_000));

    let (mut andere, _) = analog_gescannt();
    andere.importieren(&sicherung).expect("Import");
    assert_eq!(grenzen_von(&andere, "mock.p3.k1"), Some((20_000, 80_000)));
    assert_eq!(andere.exportieren().expect("Export"), sicherung);
}

/// Eine Sicherung aus fremder Hand mit einer Art, die es nicht gibt, wird
/// abgewiesen — und zwar mit der Zeile im Wortlaut, nicht als
/// „constraint failed".
#[test]
fn eine_sicherung_mit_unbekannter_kanalart_wird_abgewiesen() {
    let (mut konfiguration, _) = analog_gescannt();
    let mut sicherung = konfiguration.exportieren().expect("Export");
    for bus in &mut sicherung.busse {
        for klemme in &mut bus.klemmen {
            for kanal in &mut klemme.kanaele {
                kanal.art = String::from("stufenlos");
            }
        }
    }

    let fehler = konfiguration
        .importieren(&sicherung)
        .expect_err("die Art gibt es nicht");
    assert!(matches!(fehler, KonfigFehler::SicherungUnschluessig(_)));
    assert!(
        fehler.to_string().contains("stufenlos"),
        "der Grund nennt nicht, was nicht stimmt: {fehler}"
    );
}

// ----- Analoge Geräte -------------------------------------------------------

/// Eine Anlage mit einem Dimmer an `mock.p3.k1` und einem Fühler an
/// `mock.p4.k1`, beide benannt und als Gerät angelegt.
fn analoge_anlage() -> (Konfiguration, i64, i64) {
    let (mut konfiguration, _bus_id) = analog_gescannt();
    konfiguration
        .zuordnung_setzen("mock.p3.k1", "dimmer.wohnen", None)
        .expect("Dimmer benennen");
    konfiguration
        .zuordnung_setzen("mock.p4.k1", "wind.dach", None)
        .expect("Fühler benennen");
    let dimmer = konfiguration
        .geraet_anlegen(
            "Deckenlicht Wohnen",
            "dimmbares_licht",
            None,
            &BTreeMap::from([(String::from("stellwert"), String::from("dimmer.wohnen"))]),
        )
        .expect("Dimmer anlegen");
    let geber = konfiguration
        .geraet_anlegen(
            "Wind",
            "messwert",
            None,
            &BTreeMap::from([(String::from("messgroesse"), String::from("wind.dach"))]),
        )
        .expect("Meßwertgerät anlegen");
    (konfiguration, dimmer, geber)
}

fn windgeber() -> ha_konfiguration::UmrechnungEingabe {
    ha_konfiguration::UmrechnungEingabe {
        einheit: String::from("m/s"),
        roh_min: 0,
        roh_max: 100_000,
        anzeige_min: 0,
        anzeige_max: 30_000,
    }
}

fn geraet_von(konfiguration: &Konfiguration, id: i64) -> ha_konfiguration::GeraetZeile {
    konfiguration
        .geraet(id)
        .expect("Gerät lesen")
        .expect("das Gerät steht in der Datenbank")
}

/// Der Weg, den die Oberfläche geht: eintragen, nachlesen, zurücknehmen.
#[test]
fn eine_umrechnung_laesst_sich_setzen_und_zuruecknehmen() {
    let (mut konfiguration, _, geber) = analoge_anlage();

    assert_eq!(geraet_von(&konfiguration, geber).roh_min, None);

    konfiguration
        .geraet_umrechnung_setzen(geber, Some(&windgeber()), Herkunft::Hand)
        .expect("Umrechnung eintragen");

    let zeile = geraet_von(&konfiguration, geber);
    assert_eq!(zeile.anzeige_einheit.as_deref(), Some("m/s"));
    assert_eq!(zeile.roh_min, Some(0));
    assert_eq!(zeile.roh_max, Some(100_000));
    assert_eq!(zeile.anzeige_min, Some(0));
    assert_eq!(zeile.anzeige_max, Some(30_000));
    // Herkunft und Tag stehen dabei, wie bei der Fahrdauer: in zwei Jahren
    // steht die Frage im Raum, woher die Zahlen kamen.
    assert_eq!(zeile.umrechnung_herkunft.as_deref(), Some("hand"));
    assert!(
        zeile.umrechnung_seit.is_some(),
        "die Umrechnung trägt kein Datum"
    );

    konfiguration
        .geraet_umrechnung_setzen(geber, None, Herkunft::Hand)
        .expect("Umrechnung zurücknehmen");

    let zeile = geraet_von(&konfiguration, geber);
    assert_eq!(zeile.roh_min, None);
    assert_eq!(zeile.anzeige_einheit, None);
    // Und die Herkunft geht mit: ein Tag ohne Aussage darüber, was an ihm
    // geschah, ist keine Auskunft.
    assert_eq!(zeile.umrechnung_herkunft, None);
    assert_eq!(zeile.umrechnung_seit, None);
}

/// Ein Rohbereich ohne Breite wäre eine Division durch null.
#[test]
fn ein_rohbereich_ohne_breite_wird_abgewiesen() {
    let (mut konfiguration, _, geber) = analoge_anlage();
    let mut eingabe = windgeber();
    eingabe.roh_min = 4_000;
    eingabe.roh_max = 4_000;

    assert!(matches!(
        konfiguration.geraet_umrechnung_setzen(geber, Some(&eingabe), Herkunft::Hand),
        Err(KonfigFehler::RohbereichOhneBreite(4_000))
    ));
    assert_eq!(geraet_von(&konfiguration, geber).roh_min, None);
}

/// 4–20 mA auf 100–0 % ist ein gewöhnlicher Fühler und keine Falscheingabe.
#[test]
fn ein_fallender_anzeigebereich_wird_angenommen() {
    let (mut konfiguration, _, geber) = analoge_anlage();
    let eingabe = ha_konfiguration::UmrechnungEingabe {
        einheit: String::from("%"),
        roh_min: 20_000,
        roh_max: 100_000,
        anzeige_min: 100_000,
        anzeige_max: 0,
    };

    konfiguration
        .geraet_umrechnung_setzen(geber, Some(&eingabe), Herkunft::Gemessen)
        .expect("fallend ist erlaubt");

    let zeile = geraet_von(&konfiguration, geber);
    assert_eq!(zeile.anzeige_min, Some(100_000));
    assert_eq!(zeile.anzeige_max, Some(0));
    assert_eq!(zeile.umrechnung_herkunft.as_deref(), Some("gemessen"));
}

/// Wer seine Anlage umzieht, will nicht jeden Fühler noch einmal ausmessen.
#[test]
fn die_umrechnung_ueberlebt_die_sicherung() {
    let (mut konfiguration, _, geber) = analoge_anlage();
    konfiguration
        .geraet_umrechnung_setzen(geber, Some(&windgeber()), Herkunft::Gemessen)
        .expect("Umrechnung eintragen");
    let seit = geraet_von(&konfiguration, geber).umrechnung_seit;

    let sicherung = konfiguration.exportieren().expect("Export");
    let (mut andere, _, _) = analoge_anlage();
    andere.importieren(&sicherung).expect("Import");

    let zeile = andere
        .geraete()
        .expect("Geräte lesen")
        .into_iter()
        .find(|zeile| zeile.name == "Wind")
        .expect("das Meßwertgerät steht da");
    assert_eq!(zeile.anzeige_einheit.as_deref(), Some("m/s"));
    assert_eq!(zeile.anzeige_max, Some(30_000));
    assert_eq!(zeile.umrechnung_herkunft.as_deref(), Some("gemessen"));
    // Zurückgespielt wird nichts nachgemessen: stünde hier das Datum von
    // heute, wäre aus einer alten Messung eine frische geworden.
    assert_eq!(zeile.umrechnung_seit, seit);
    assert_eq!(andere.exportieren().expect("Export"), sicherung);
}

/// Eine halbe Umrechnung aus fremder Hand wird abgewiesen — mit der Zeile im
/// Wortlaut und nicht als „constraint failed".
#[test]
fn eine_halbe_umrechnung_in_der_sicherung_wird_abgewiesen() {
    let (mut konfiguration, _, geber) = analoge_anlage();
    konfiguration
        .geraet_umrechnung_setzen(geber, Some(&windgeber()), Herkunft::Hand)
        .expect("Umrechnung eintragen");
    let mut sicherung = konfiguration.exportieren().expect("Export");
    for geraet in &mut sicherung.geraete {
        geraet.anzeige_max = None;
    }

    let fehler = konfiguration
        .importieren(&sicherung)
        .expect_err("die halbe Umrechnung gilt nicht");
    assert!(matches!(fehler, KonfigFehler::SicherungUnschluessig(_)));
    assert!(
        fehler.to_string().contains("Umrechnung"),
        "der Grund nennt nicht, was fehlt: {fehler}"
    );
}

/// Der erinnerte Dimmwert: eine Beobachtung, keine Konfiguration.
#[test]
fn ein_dimmwert_laesst_sich_merken_und_wiederfinden() {
    let (mut konfiguration, dimmer, _) = analoge_anlage();

    assert!(konfiguration.dimmwerte().expect("lesen").is_empty());

    konfiguration
        .dimmwert_sichern(dimmer, 30_000, JETZT)
        .expect("merken");
    assert_eq!(
        konfiguration.dimmwerte().expect("lesen").get(&dimmer),
        Some(&30_000)
    );

    // Ein zweiter Satz ersetzt den ersten — es gibt je Gerät genau einen.
    konfiguration
        .dimmwert_sichern(dimmer, 55_000, JETZT + 60)
        .expect("merken");
    let werte = konfiguration.dimmwerte().expect("lesen");
    assert_eq!(werte.len(), 1);
    assert_eq!(werte.get(&dimmer), Some(&55_000));
}

/// Aus ist kein erinnerter Stand, sondern das Gegenteil davon. Wer ausschaltet,
/// läßt die alte Zeile stehen — genau sie findet das nächste „an" wieder.
#[test]
fn null_ist_kein_erinnerter_dimmwert() {
    let (mut konfiguration, dimmer, _) = analoge_anlage();

    assert!(matches!(
        konfiguration.dimmwert_sichern(dimmer, 0, JETZT),
        Err(KonfigFehler::DimmwertUngueltig(0))
    ));
    assert!(matches!(
        konfiguration.dimmwert_sichern(dimmer, -5, JETZT),
        Err(KonfigFehler::DimmwertUngueltig(-5))
    ));
}

/// **Er steht in keiner Sicherung.** Ein Import von gestern brächte sonst die
/// Helligkeit von gestern zurück — so wie er die Rollladenstellung von gestern
/// brächte.
#[test]
fn der_dimmwert_steht_in_keiner_sicherung() {
    let (mut konfiguration, dimmer, _) = analoge_anlage();
    konfiguration
        .dimmwert_sichern(dimmer, 30_000, JETZT)
        .expect("merken");

    // Der Typ `Sicherung` hat gar kein Feld dafür — geprüft wird das hier am
    // Ergebnis: was nicht mitfährt, kommt auch nicht an.
    let sicherung = konfiguration.exportieren().expect("Export");
    let (mut andere, _, _) = analoge_anlage();
    andere.importieren(&sicherung).expect("Import");
    assert!(andere.dimmwerte().expect("lesen").is_empty());
}

/// Der Stand trägt die Kanalart je Datenpunkt. Ohne sie könnte die
/// Stimmigkeitsregel nicht sagen, ob ein Fühler an einem Bit hängt.
#[test]
fn der_stand_traegt_die_art_des_kanals() {
    let (konfiguration, _, _) = analoge_anlage();
    let stand = konfiguration.stand().expect("Stand");

    let arten: BTreeMap<&str, &str> = stand
        .geraete
        .iter()
        .flat_map(|geraet| geraet.rollen.values())
        .map(|punkt| (punkt.name.as_str(), punkt.art.as_str()))
        .collect();

    assert_eq!(arten.get("dimmer.wohnen"), Some(&"analog"));
    assert_eq!(arten.get("wind.dach"), Some(&"analog"));
}
