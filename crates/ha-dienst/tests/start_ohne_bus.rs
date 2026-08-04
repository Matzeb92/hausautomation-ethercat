//! Der Rechner ist nach dem Stromausfall schneller oben als die Klemmen.
//!
//! Frueher endete der Dienst hier: der Scan beim Start scheiterte, und der
//! Bediener stand vor einer toten Adresse ohne jeden Hinweis — genau in dem
//! Moment, in dem er die Oberflaeche am dringendsten braucht. Ein Busausfall
//! im **Betrieb** war da laengst ueberlebbar; nur der Start war es nicht.
//!
//! Geprueft wird der **ganze Weg** mit laufendem Takt in einem eigenen Thread,
//! Mock-Bus, Konfigurationsdatenbank und Sicherheitsschicht — so verdrahtet wie
//! im Programm. Die Entscheidung selbst hat ihre eigenen Tests in
//! `ha-dienst/src/anlauf.rs`; hier zaehlt, dass sie unter Zeit traegt.

mod gemeinsam;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ha_kern::befehl::Befehl;
use ha_kern::datenpunkt::{DatenpunktId, Wert};
use ha_laufzeit::Busregeln;

use gemeinsam::AUSGANG;

const TAKT: Duration = Duration::from_millis(5);

/// So lange wird auf einen erwarteten Zustand gewartet. Grosszuegig gegenueber
/// dem Takt, damit eine ausgelastete Testmaschine nicht faelschlich
/// durchfaellt.
const GEDULD: Duration = Duration::from_secs(5);

/// Regeln fuer den Test: dieselbe Toleranz wie im Betrieb, aber ohne
/// nennenswerte Wartezeit — der Test prueft das Verhalten, nicht die Uhr.
fn regeln() -> Busregeln {
    Busregeln {
        erste_wartezeit: Duration::from_millis(20),
        laengste_wartezeit: Duration::from_millis(20),
        ..Busregeln::default()
    }
}

fn warten_bis(bedingung: impl Fn() -> bool) -> bool {
    let bis = Instant::now() + GEDULD;
    while Instant::now() < bis {
        if bedingung() {
            return true;
        }
        thread::sleep(Duration::from_millis(5));
    }
    false
}

/// Die Zusage in einem Stueck: der Dienst kommt hoch, das Band nennt den Grund,
/// die Bedienung nimmt Befehle an, und die Leiter holt den Bus.
#[test]
fn ohne_bus_kommt_die_anlage_hoch_und_holt_ihn_sich() {
    let anlage = gemeinsam::aufbauen_ohne_bus(regeln());
    let mut zyklus = anlage.zyklus;
    let aufsicht = Arc::clone(&anlage.aufsicht);
    let scanauftrag = Arc::clone(&anlage.scanauftrag);
    let verteiler = Arc::clone(&anlage.verteiler);
    let zaehler = Arc::clone(&anlage.zaehler);
    let ausgang = DatenpunktId::neu(AUSGANG);

    // Vor dem ersten Takt steht die Stoerung schon — mit dem Grund im Klartext.
    let stand = aufsicht.stand();
    assert!(stand.gestoert, "das Busband bliebe beim Start leer");
    assert!(
        stand.letzter_grund.is_some(),
        "der Grund fehlt, und das Band kann nur \"irgendetwas stimmt nicht\" sagen"
    );

    // Das Haus steht trotzdem: die Zuordnung kommt aus dem letzten Scan.
    assert!(
        anlage.zuordnung.eintrag(&ausgang).is_some(),
        "ohne Datenpunkte waere die Oberflaeche leer — kaum besser als eine tote Adresse"
    );

    let weiterlaufen = Arc::new(AtomicBool::new(true));
    let signal = Arc::clone(&weiterlaufen);
    let laeuft = thread::spawn(move || zyklus.laufen(TAKT, &signal));

    // Der Takt laeuft, obwohl der Bus nie geantwortet hat.
    assert!(
        warten_bis(|| zaehler.takte() > 10),
        "der Buszyklus laeuft nicht an"
    );

    // Der Bediener steht vor dem Panel und schaltet das Licht ein. Der Befehl
    // wird angenommen, obwohl der Bus noch nie geantwortet hat.
    anlage
        .absender
        .senden(Befehl::Schalten {
            datenpunkt: ausgang.clone(),
            wert: Wert::Digital(true),
        })
        .expect("die Bedienung nimmt Befehle an, auch ohne Bus");

    // Die Klemmen kommen. Die Leiter holt den Bus von selbst.
    anlage.busschalter.zurueckkehren();
    assert!(
        warten_bis(|| !aufsicht.gestoert()),
        "der Bus wurde nicht selbsttaetig geholt"
    );

    // Der Weg fuehrte ueber einen vollen Scan — anders entsteht die Quelle
    // nicht —, und sein Ergebnis liegt fuer die Bedien-Welt bereit.
    assert!(
        scanauftrag.stand() > 0,
        "ohne gemeldeten Scan hat die Bedien-Welt nichts abzugleichen"
    );

    // Und der wartende Befehl kommt an: der Kanal war im letzten Scan und ist
    // es wieder, also gilt er.
    assert!(
        warten_bis(|| verteiler.lesen().lesen(&ausgang) == Some(Wert::Digital(true))),
        "das Licht ist nicht angegangen, nachdem der Bus da war"
    );

    weiterlaufen.store(false, Ordering::Relaxed);
    assert_eq!(laeuft.join().expect("Zyklus-Thread lebt"), Ok(()));
}

/// Die Kehrseite: war der Bus nie da und der Kanal ist beim ersten Scan nicht
/// dabei, wird der wartende Sollwert verworfen.
///
/// Die Zuordnung beim Start ist eine Erinnerung, keine Messung. Wer davor steht
/// und schaltet, meint die Anlage von gestern — ist inzwischen umgebaut worden,
/// traefe der Befehl einen Ausgang, den niemand gemeint und niemand im Blick
/// hat.
#[test]
fn ein_befehl_auf_einen_verschwundenen_kanal_wird_verworfen() {
    use ha_kern::datenpunkt::Leserichtung;
    use ha_quellen::mock::{Bestueckung, Klemmenbestueckung};

    let anlage = gemeinsam::aufbauen_ohne_bus(regeln());
    let mut zyklus = anlage.zyklus;
    let aufsicht = Arc::clone(&anlage.aufsicht);
    let verteiler = Arc::clone(&anlage.verteiler);
    let ausgang = DatenpunktId::neu(AUSGANG);

    let weiterlaufen = Arc::new(AtomicBool::new(true));
    let signal = Arc::clone(&weiterlaufen);
    let laeuft = thread::spawn(move || zyklus.laufen(TAKT, &signal));

    anlage
        .absender
        .senden(Befehl::Schalten {
            datenpunkt: ausgang.clone(),
            wert: Wert::Digital(true),
        })
        .expect("die Bedienung nimmt Befehle an, auch ohne Bus");

    // Ueber Nacht ist die Ausgangsklemme ausgebaut worden: der Strang kommt
    // nur noch mit Eingaengen zurueck.
    anlage
        .busschalter
        .zurueckkehren_mit(Bestueckung::leer().mit(Klemmenbestueckung::neu(
            "EL1809",
            Leserichtung::Eingang,
            16,
        )));
    assert!(
        warten_bis(|| !aufsicht.gestoert()),
        "der Bus wurde nicht selbsttaetig geholt"
    );

    // Genug Takte, damit ein ueberlebender Sollwert Zeit gehabt haette,
    // hinunterzugehen und als Istwert zurueckzukommen.
    let takte = anlage.zaehler.takte();
    assert!(warten_bis(|| anlage.zaehler.takte() > takte + 20));

    assert_ne!(
        verteiler.lesen().lesen(&ausgang),
        Some(Wert::Digital(true)),
        "der Befehl von vor dem Umbau ist auf dem neuen Strang gelandet"
    );

    weiterlaufen.store(false, Ordering::Relaxed);
    assert_eq!(laeuft.join().expect("Zyklus-Thread lebt"), Ok(()));
}
