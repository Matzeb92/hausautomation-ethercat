//! Der Fall aus dem Betrieb: die Anlage wird kurz stromlos gemacht.
//!
//! Frueher starb daran der Buszyklus, und weil beide Welten gemeinsam enden,
//! der ganze Prozess. Im Haus fiel damit jedes Relais — nicht wegen des
//! Stromausfalls, sondern weil danach niemand mehr da war, der die Klemmen
//! bedient.
//!
//! Geprueft wird hier der **ganze Weg** mit laufendem Takt in einem eigenen
//! Thread, Mock-Bus, Konfigurationsdatenbank und Sicherheitsschicht — so
//! verdrahtet wie im Programm. Die Einzelteile haben ihre eigenen Tests; was
//! hier zaehlt, ist ihr Zusammenspiel unter Zeit.
//!
//! Dieser Test wohnt in `ha-dienst`, weil nur dieses Crate Quelle, Laufzeit und
//! Konfiguration gleichzeitig sehen darf.

mod gemeinsam;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ha_kern::befehl::Befehl;
use ha_kern::datenpunkt::{DatenpunktId, Wert};
use ha_laufzeit::Busregeln;
use ha_quellen::mock::{Bestueckung, Klemmenbestueckung};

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

/// Wartet, bis die Bedingung zutrifft. Liefert `false`, wenn die Geduld
/// abgelaufen ist.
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

/// Der Bus faellt aus, der Takt laeuft weiter, der Bus kommt zurueck — und
/// das Licht geht wieder an, ohne dass jemand den Schalter noch einmal
/// druecken muss.
#[test]
fn ein_busausfall_beendet_den_zyklus_nicht() {
    let mut anlage = gemeinsam::aufbauen_mit(regeln());
    let schalter = anlage.busschalter.clone();
    let aufsicht = Arc::clone(&anlage.aufsicht);
    let zaehler = Arc::clone(&anlage.zaehler);
    let verteiler = Arc::clone(&anlage.verteiler);
    let absender = anlage.absender.clone();
    let id = DatenpunktId::neu(AUSGANG);

    let weiterlaufen = Arc::new(AtomicBool::new(true));
    let signal = Arc::clone(&weiterlaufen);
    let takt = thread::Builder::new()
        .name(String::from("buszyklus"))
        .spawn(move || anlage.zyklus.laufen(TAKT, &signal))
        .expect("Thread startbar");

    // Das Licht ist an.
    absender
        .senden(Befehl::Schalten {
            datenpunkt: id.clone(),
            wert: Wert::Digital(true),
        })
        .expect("Empfaenger lebt");
    assert!(
        warten_bis(|| verteiler.lesen().lesen(&id) == Some(Wert::Digital(true))),
        "der Ausgang ist nicht angegangen"
    );

    // Jemand macht die Anlage stromlos.
    schalter.ausfallen();
    assert!(
        warten_bis(|| aufsicht.gestoert()),
        "die Stoerung wurde nicht erklaert"
    );

    // Der Takt laeuft weiter — das ist der Kern der Sache. Frueher waere hier
    // der Prozess beendet gewesen.
    let takte_vorher = zaehler.takte();
    assert!(
        warten_bis(|| zaehler.takte() > takte_vorher + 20),
        "der Takt steht: {} Takte",
        zaehler.takte()
    );
    assert!(!takt.is_finished(), "der Zyklus-Thread ist gestorben");

    // Und die Werte stehen nicht eingefroren da, sondern sind unbekannt.
    assert!(
        warten_bis(|| verteiler.lesen().lesen(&id).is_none()),
        "der letzte bekannte Wert steht noch da — er sieht aus wie ein echter"
    );

    // Der Strom kommt zurueck.
    schalter.zurueckkehren();
    assert!(
        warten_bis(|| !aufsicht.gestoert()),
        "der Bus wurde nicht zurueckgeholt"
    );

    // Sicherheitsregel 4 gilt im laufenden Prozess nicht als Neustart: der
    // Sollzustand hat ueberlebt, der Ausgang nimmt ihn wieder an.
    assert!(
        warten_bis(|| verteiler.lesen().lesen(&id) == Some(Wert::Digital(true))),
        "das Licht ist nach der Stoerung nicht wieder angegangen"
    );

    weiterlaufen.store(false, Ordering::Relaxed);
    assert_eq!(
        takt.join().expect("Zyklus-Thread ohne Panik"),
        Ok(()),
        "der Zyklus ist mit einem Fehler zurueckgekommen"
    );
}

/// Der Bus kommt anders bestueckt zurueck.
///
/// Der leichte Versuch — ein einzelner Zyklus — kann dann nicht gelingen: es
/// antworten andere Geraete als beim Aufbau der Gruppe. Der Weg zurueck fuehrt
/// deshalb zwingend ueber den vollen Scan, und dessen Funde gehen an die
/// Bedien-Welt, die sie gegen die Konfiguration haelt.
#[test]
fn eine_veraenderte_bestueckung_kommt_ueber_den_scan_zurueck() {
    let mut anlage = gemeinsam::aufbauen_mit(regeln());
    let schalter = anlage.busschalter.clone();
    let aufsicht = Arc::clone(&anlage.aufsicht);
    let scanauftrag = Arc::clone(&anlage.scanauftrag);
    let konfiguration = anlage.konfiguration;
    let bus_id = anlage.bus_id;

    let weiterlaufen = Arc::new(AtomicBool::new(true));
    let signal = Arc::clone(&weiterlaufen);
    let takt = thread::Builder::new()
        .name(String::from("buszyklus"))
        .spawn(move || anlage.zyklus.laufen(TAKT, &signal))
        .expect("Thread startbar");

    schalter.ausfallen();
    assert!(warten_bis(|| aufsicht.gestoert()), "keine Stoerung");

    // Waehrend der Bus fort war, wurde eine Klemme dazugesteckt.
    schalter.zurueckkehren_mit(Bestueckung::beispiel().mit(Klemmenbestueckung::neu(
        "EL2008",
        ha_kern::datenpunkt::Leserichtung::Ausgang,
        8,
    )));

    assert!(
        warten_bis(|| !aufsicht.gestoert()),
        "der Bus wurde nicht zurueckgeholt"
    );
    weiterlaufen.store(false, Ordering::Relaxed);
    assert_eq!(takt.join().expect("Zyklus-Thread ohne Panik"), Ok(()));

    // Der Zyklus hat gescannt und das Ergebnis der Bedien-Welt hingelegt.
    let ergebnis = scanauftrag.ergebnis().expect("ein Scanergebnis liegt vor");
    assert_eq!(ergebnis.fehler, None);
    assert_eq!(
        ergebnis.fund.kanaele.len(),
        40,
        "die Beispielbestueckung plus die dazugesteckte Ausgangsklemme erwartet"
    );

    // Und der Abgleich meldet die neue Klemme, statt sie stillschweigend zu
    // uebernehmen. Es ist derselbe Abgleich wie beim Start.
    let abgleich = konfiguration
        .abgleichen(bus_id, &ergebnis.fund.kanaele)
        .expect("Abgleich");
    let neue: Vec<&ha_konfiguration::Befund> = abgleich
        .befunde
        .iter()
        .filter(|befund| {
            matches!(
                befund,
                ha_konfiguration::Befund::KlemmeUnerwartet { position: 5, .. }
            )
        })
        .collect();
    assert_eq!(
        neue.len(),
        1,
        "die neue Klemme wurde nicht gemeldet: {:?}",
        abgleich.befunde
    );
}
