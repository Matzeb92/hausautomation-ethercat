//! Der Lichtschalter an der Wand, durch alle Schichten.
//!
//! Mock-Bus, Konfigurationsdatenbank, Zyklus und Sicherheitsschicht so
//! verdrahtet wie im laufenden Programm. Was hier geprueft wird, loest keines
//! der Teile allein ein: **eine Verknuepfung, die der Nutzer in der Datenbank
//! anlegt, schaltet einen echten Ausgang — ohne dass eine Bedien-Welt daran
//! beteiligt waere.** In diesem Test gibt es keinen Webserver.

mod gemeinsam;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ha_kern::befehl::Befehl;
use ha_kern::datenpunkt::{DatenpunktId, Kanaladresse, Wert};
use ha_laufzeit::Busregeln;

use gemeinsam::{AUSGANG, EINGANG};

const TAKT: Duration = Duration::from_millis(5);
/// Wie lange auf eine Wirkung des laufenden Takts gewartet wird.
const GEDULD: Duration = Duration::from_secs(5);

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

const TASTER: &str = "taster.flur";
const LICHT: &str = "licht.flur";
/// Zweiter Eingang und zweiter Ausgang der Beispielbestueckung.
const ZWEITER_EINGANG: &str = "mock.p1.k2";
const ZWEITER_AUSGANG: &str = "mock.p2.k2";

/// Eine Anlage, in der ein Taster ein Licht schaltet — so, wie der Nutzer sie
/// in der Oberflaeche einrichtet: benennen, verknuepfen, Stand an den Zyklus.
fn anlage_mit_verknuepfung(art: &str) -> gemeinsam::Anlage {
    let mut anlage = gemeinsam::aufbauen();

    anlage
        .konfiguration
        .zuordnung_setzen(EINGANG, TASTER, Some("Taster Flur"))
        .expect("Eingang benennen");
    anlage
        .konfiguration
        .zuordnung_setzen(AUSGANG, LICHT, Some("Deckenlicht Flur"))
        .expect("Ausgang benennen");
    anlage
        .konfiguration
        .verknuepfung_anlegen(TASTER, LICHT, art)
        .expect("verknuepfen");
    anlage.stand_senden();

    // Der Taster liegt an und ist nicht gedrueckt.
    anlage.eingang(EINGANG, false);
    anlage.zyklus.schritt().expect("Mock-Takt");
    anlage
}

/// Was die Anlage gerade am Ausgang fuehrt.
fn licht(anlage: &gemeinsam::Anlage) -> Option<Wert> {
    anlage.verteiler.lesen().lesen(&DatenpunktId::neu(LICHT))
}

/// Druecken und wieder loslassen, mit genug Takten, dass der Befehl aus der
/// Queue auch angewandt wird.
fn druecken(anlage: &mut gemeinsam::Anlage) {
    anlage.eingang(EINGANG, true);
    anlage.zyklus.schritt().expect("Mock-Takt");
    anlage.zyklus.schritt().expect("Mock-Takt");
    anlage.eingang(EINGANG, false);
    anlage.zyklus.schritt().expect("Mock-Takt");
    anlage.zyklus.schritt().expect("Mock-Takt");
}

/// Der Auftrag in einem Satz: der Lichtschalter an der Wand schaltet das Licht,
/// ohne dass jemand das Panel anfasst.
#[test]
fn ein_taster_schaltet_das_licht_ohne_bedien_welt() {
    let mut anlage = anlage_mit_verknuepfung("taster");
    assert_eq!(licht(&anlage), Some(Wert::Digital(false)));

    druecken(&mut anlage);
    assert_eq!(
        licht(&anlage),
        Some(Wert::Digital(true)),
        "das Licht ist nicht angegangen"
    );

    druecken(&mut anlage);
    assert_eq!(licht(&anlage), Some(Wert::Digital(false)));
}

/// Der Schalter schaltet in beide Richtungen um — seine Stellung sagt nichts
/// darueber, ob die Lampe brennt.
#[test]
fn ein_schalter_schaltet_bei_jeder_aenderung() {
    let mut anlage = anlage_mit_verknuepfung("schalter");

    anlage.eingang(EINGANG, true);
    anlage.zyklus.schritt().expect("Mock-Takt");
    anlage.zyklus.schritt().expect("Mock-Takt");
    assert_eq!(licht(&anlage), Some(Wert::Digital(true)));

    // Zurueckkippen: beim Taster folgenlos, hier nicht.
    anlage.eingang(EINGANG, false);
    anlage.zyklus.schritt().expect("Mock-Takt");
    anlage.zyklus.schritt().expect("Mock-Takt");
    assert_eq!(licht(&anlage), Some(Wert::Digital(false)));
}

/// Der Befehl aus der Verknuepfung nimmt denselben Weg wie jeder andere: er
/// wird durch die Sicherheitsschicht zum Sollwert, und der Sollwert geht in
/// jedem Takt zum Bus. Also gilt er ueber eine Busstoerung hinweg — und die
/// Rueckkehr des Busses erzeugt dabei keinen Tastendruck, den niemand getan hat.
///
/// Mit laufendem Takt in einem eigenen Thread, weil nur so die
/// Wiederherstellungsleiter mitlaeuft.
#[test]
fn eine_stoerung_erhaelt_das_licht_und_erfindet_keinen_druck() {
    let mut anlage = gemeinsam::aufbauen_mit(Busregeln {
        erste_wartezeit: Duration::from_millis(20),
        laengste_wartezeit: Duration::from_millis(20),
        ..Busregeln::default()
    });

    anlage
        .konfiguration
        .zuordnung_setzen(EINGANG, TASTER, None)
        .expect("Eingang benennen");
    anlage
        .konfiguration
        .zuordnung_setzen(AUSGANG, LICHT, None)
        .expect("Ausgang benennen");
    anlage
        .konfiguration
        .verknuepfung_anlegen(TASTER, LICHT, "schalter")
        .expect("verknuepfen");
    anlage.stand_senden();
    anlage.eingang(EINGANG, false);

    let schalter = anlage.busschalter.clone();
    let aufsicht = Arc::clone(&anlage.aufsicht);
    let verteiler = Arc::clone(&anlage.verteiler);
    let geber = anlage.geber.clone();
    let id = DatenpunktId::neu(LICHT);

    let weiterlaufen = Arc::new(AtomicBool::new(true));
    let signal = Arc::clone(&weiterlaufen);
    let takt = thread::Builder::new()
        .name(String::from("buszyklus"))
        .spawn(move || anlage.zyklus.laufen(TAKT, &signal))
        .expect("Thread startbar");

    // Erst abwarten, dass der Zyklus den Taster ueberhaupt einmal gelesen hat.
    // Ohne das koennte der Druck vor dem ersten Takt liegen — dann waere „an"
    // der Anfangsstand und nie eine Flanke, und der Test pruefte den Wettlauf
    // statt der Sache.
    let taster = DatenpunktId::neu(TASTER);
    assert!(
        warten_bis(|| verteiler.lesen().lesen(&taster) == Some(Wert::Digital(false))),
        "der Zyklus hat den Taster nicht gelesen"
    );

    // Ein Druck an der Wand: das Licht geht an.
    geber
        .setzen(&Kanaladresse::neu(EINGANG), Wert::Digital(true))
        .expect("der Kanal gehoert zur Bestueckung");
    assert!(
        warten_bis(|| verteiler.lesen().lesen(&id) == Some(Wert::Digital(true))),
        "das Licht ist nicht angegangen"
    );

    // Der Bus faellt aus.
    schalter.ausfallen();
    assert!(
        warten_bis(|| aufsicht.gestoert()),
        "die Stoerung wurde nicht erklaert"
    );

    // Und kommt zurueck. Der Schalter steht unveraendert auf „an".
    schalter.zurueckkehren();
    assert!(
        warten_bis(|| !aufsicht.gestoert()),
        "der Bus wurde nicht zurueckgeholt"
    );

    // Der Sollwert hat ueberlebt: das Licht ist wieder an. Haette die
    // Rueckkehr eine Flanke erzeugt, waere es stattdessen ausgegangen.
    assert!(
        warten_bis(|| verteiler.lesen().lesen(&id) == Some(Wert::Digital(true))),
        "das Licht ist nach der Stoerung nicht wiedergekommen"
    );
    thread::sleep(Duration::from_millis(50));
    assert_eq!(
        verteiler.lesen().lesen(&id),
        Some(Wert::Digital(true)),
        "die Rueckkehr des Busses wurde als Tastendruck gewertet"
    );

    weiterlaufen.store(false, Ordering::Relaxed);
    assert_eq!(
        takt.join().expect("Zyklus-Thread ohne Panik"),
        Ok(()),
        "der Zyklus ist mit einem Fehler zurueckgekommen"
    );
}

/// n:m durch alle Schichten: ein Taster auf zwei Lichter, ein Licht von zwei
/// Tastern. Jeder Ausgang schaltet fuer sich um — das Verhalten dreier
/// Stromstossrelais.
#[test]
fn ein_taster_schaltet_zwei_lichter_und_ein_licht_haengt_an_zwei_tastern() {
    let mut anlage = gemeinsam::aufbauen();
    let zweites_licht = "licht.treppe";
    let zweiter_taster = "taster.treppe";

    for (adresse, name) in [
        (EINGANG, TASTER),
        (ZWEITER_EINGANG, zweiter_taster),
        (AUSGANG, LICHT),
        (ZWEITER_AUSGANG, zweites_licht),
    ] {
        anlage
            .konfiguration
            .zuordnung_setzen(adresse, name, None)
            .expect("benennen");
    }
    for (eingang, ausgang) in [
        (TASTER, LICHT),
        (TASTER, zweites_licht),
        (zweiter_taster, zweites_licht),
    ] {
        anlage
            .konfiguration
            .verknuepfung_anlegen(eingang, ausgang, "taster")
            .expect("verknuepfen");
    }
    anlage.stand_senden();

    anlage.eingang(EINGANG, false);
    anlage.eingang(ZWEITER_EINGANG, false);
    anlage.zyklus.schritt().expect("Mock-Takt");

    // Ein Druck auf den ersten Taster: beide Lichter gehen an.
    druecken(&mut anlage);
    let stand = anlage.verteiler.lesen();
    assert_eq!(
        stand.lesen(&DatenpunktId::neu(LICHT)),
        Some(Wert::Digital(true))
    );
    assert_eq!(
        stand.lesen(&DatenpunktId::neu(zweites_licht)),
        Some(Wert::Digital(true))
    );

    // Der zweite Taster schaltet nur das Treppenlicht — und zwar aus.
    anlage.eingang(ZWEITER_EINGANG, true);
    anlage.zyklus.schritt().expect("Mock-Takt");
    anlage.zyklus.schritt().expect("Mock-Takt");

    let stand = anlage.verteiler.lesen();
    assert_eq!(
        stand.lesen(&DatenpunktId::neu(zweites_licht)),
        Some(Wert::Digital(false)),
        "die zweite Schaltstelle wirkt nicht"
    );
    assert_eq!(
        stand.lesen(&DatenpunktId::neu(LICHT)),
        Some(Wert::Digital(true)),
        "der zweite Taster hat ein Licht geschaltet, das nicht an ihm haengt"
    );
}

/// Panel und Wand am selben Licht. Sie heben sich nicht auf, sie folgen
/// einander — der Grund, warum `Befehl::Umschalten` erst in der
/// Sicherheitsschicht aufgeloest wird.
#[test]
fn panel_und_wand_schalten_dasselbe_licht() {
    let mut anlage = anlage_mit_verknuepfung("taster");

    // Das Panel schaltet ein.
    anlage
        .absender
        .senden(Befehl::Schalten {
            datenpunkt: DatenpunktId::neu(LICHT),
            wert: Wert::Digital(true),
        })
        .expect("Empfaenger lebt");
    anlage.zyklus.schritt().expect("Mock-Takt");
    assert_eq!(licht(&anlage), Some(Wert::Digital(true)));

    // Jetzt drueckt jemand an der Wand.
    druecken(&mut anlage);
    assert_eq!(
        licht(&anlage),
        Some(Wert::Digital(false)),
        "der Wandschalter hat gegen einen veralteten Stand gerechnet"
    );
}

/// Das Anlegen einer Verknuepfung darf kein Licht schalten, auch wenn der
/// Taster in diesem Moment gedrueckt ist.
#[test]
fn das_anlegen_einer_verknuepfung_schaltet_nichts() {
    let mut anlage = gemeinsam::aufbauen();

    anlage
        .konfiguration
        .zuordnung_setzen(EINGANG, TASTER, None)
        .expect("Eingang benennen");
    anlage
        .konfiguration
        .zuordnung_setzen(AUSGANG, LICHT, None)
        .expect("Ausgang benennen");
    anlage.stand_senden();

    // Der Taster ist gedrueckt, waehrend der Nutzer konfiguriert.
    anlage.eingang(EINGANG, true);
    for _ in 0..3 {
        anlage.zyklus.schritt().expect("Mock-Takt");
    }

    anlage
        .konfiguration
        .verknuepfung_anlegen(TASTER, LICHT, "schalter")
        .expect("verknuepfen");
    anlage.stand_senden();

    for _ in 0..5 {
        anlage.zyklus.schritt().expect("Mock-Takt");
    }
    assert_eq!(
        licht(&anlage),
        Some(Wert::Digital(false)),
        "das Anlegen der Verknuepfung hat das Licht geschaltet"
    );

    // Ab jetzt zaehlt die naechste Aenderung.
    anlage.eingang(EINGANG, false);
    anlage.zyklus.schritt().expect("Mock-Takt");
    anlage.zyklus.schritt().expect("Mock-Takt");
    assert_eq!(licht(&anlage), Some(Wert::Digital(true)));
}
