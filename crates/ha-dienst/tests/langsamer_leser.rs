//! Der Nachweis zu Punkt 5: **ein langsamer Leser haelt den Buszyklus nicht
//! auf.**
//!
//! # Was hier eigentlich geprueft wird
//!
//! Die Bedien-Welt liest das Zustandsabbild aus einem anderen Thread, waehrend
//! der Zyklus hineinschreibt. Mit einem gemeinsamen Mutex waere ein Browser,
//! der laenger braucht, ein Browser, der den Bus anhaelt — und nach rund 100 ms
//! fallen im ganzen Haus die Relais.
//!
//! Die Leser hier tun genau das, woran ein Mutex zerbrechen wuerde: sie holen
//! sich einen Stand und **halten ihn 50 ms fest**, das Zehnfache des Takts,
//! wieder und wieder. Nicht weil ein echter HTTP-Handler so langsam waere,
//! sondern weil der Test die Blockade zeigen soll, wenn es sie gibt.
//!
//! # Warum die laengste Taktluecke die entscheidende Zahl ist
//!
//! Ein Zaehler gelaufener Takte allein wuerde einen einzelnen Aussetzer von
//! 200 ms verstecken: in 400 ms waeren dann immer noch 40 Takte gelaufen, und
//! der Test bliebe gruen, obwohl das Haus laengst im Watchdog gewesen waere.
//! `laengste_taktluecke` misst den groessten Abstand zwischen zwei
//! Taktbeginnen — genau die Zahl, an der der Watchdog haengt.

mod gemeinsam;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use ha_kern::befehl::Befehl;
use ha_kern::datenpunkt::{DatenpunktId, Wert};

use gemeinsam::AUSGANG;

const TAKT: Duration = Duration::from_millis(5);
/// So lange haelt ein Leser seinen Stand fest: das Zehnfache des Takts, und
/// die Haelfte dessen, was der Klemmen-Watchdog hergibt.
const LESEDAUER: Duration = Duration::from_millis(50);
const LAUFZEIT: Duration = Duration::from_millis(400);
const LESER: usize = 4;

/// Die Schranke fuer die groesste Taktluecke.
///
/// Grosszuegig gegenueber den 5 ms Takt, damit eine Testmaschine unter Last
/// nicht faelschlich durchfaellt — aber deutlich unter den rund 100 ms, nach
/// denen die Klemmen abschalten, und unter der Zeit, die ein einzelner Leser
/// seinen Stand festhaelt. Blockierte der Zyklus auf einem Leser, laege die
/// Luecke bei mindestens 50 ms.
const LUECKE_HOECHSTENS: Duration = Duration::from_millis(40);

#[test]
fn langsame_leser_halten_den_takt_nicht_auf() {
    let mut anlage = gemeinsam::aufbauen();
    let verteiler = Arc::clone(&anlage.verteiler);
    let zaehler = Arc::clone(&anlage.zaehler);
    let weiterlaufen = Arc::new(AtomicBool::new(true));
    let ausgang = DatenpunktId::neu(AUSGANG);

    // Zaehlt, wie viele verschiedene Staende die Leser gesehen haben.
    let gesehen = Arc::new(AtomicU64::new(0));

    thread::scope(|bereich| {
        let takt_signal = Arc::clone(&weiterlaufen);
        let zyklus = &mut anlage.zyklus;
        let laeuft = bereich.spawn(move || zyklus.laufen(TAKT, &takt_signal));

        for _ in 0..LESER {
            let verteiler = Arc::clone(&verteiler);
            let weiterlaufen = Arc::clone(&weiterlaufen);
            let gesehen = Arc::clone(&gesehen);
            bereich.spawn(move || {
                let mut letzter = 0;
                while weiterlaufen.load(Ordering::Relaxed) {
                    // Genau das, was ein HTTP-Handler tut: einen Stand holen
                    // und ihn behalten, solange er ihn braucht.
                    let stand = verteiler.lesen();
                    if stand.stand() != letzter {
                        letzter = stand.stand();
                        gesehen.fetch_add(1, Ordering::Relaxed);
                    }
                    thread::sleep(LESEDAUER);
                    // Erst hier faellt der Stand weg. Bis dahin haelt der
                    // Leser ihn fest — und der Zyklus laeuft trotzdem.
                    drop(stand);
                }
            });
        }

        // Waehrenddessen wird geschaltet, damit es ueberhaupt etwas zu
        // veroeffentlichen gibt.
        let schalter = anlage.absender.clone();
        let schalt_signal = Arc::clone(&weiterlaufen);
        let schalt_ausgang = ausgang.clone();
        bereich.spawn(move || {
            let mut an = false;
            while schalt_signal.load(Ordering::Relaxed) {
                an = !an;
                let _ = schalter.senden(Befehl::Schalten {
                    datenpunkt: schalt_ausgang.clone(),
                    wert: Wert::Digital(an),
                });
                thread::sleep(Duration::from_millis(20));
            }
        });

        thread::sleep(LAUFZEIT);
        weiterlaufen.store(false, Ordering::Relaxed);

        laeuft
            .join()
            .expect("Takt-Thread ist nicht abgestuerzt")
            .expect("Mock-Takt laeuft fehlerfrei");
    });

    let takte = zaehler.takte();
    let luecke = zaehler.laengste_taktluecke();

    // Nominal waeren 400 ms / 5 ms = 80 Takte. Die Schranke laesst einer
    // ausgelasteten Testmaschine Luft, faengt aber jede echte Blockade.
    assert!(
        takte >= 60,
        "nur {takte} Takte in {LAUFZEIT:?} — der Zyklus wurde ausgebremst"
    );

    // Die eigentliche Zusage.
    assert!(
        luecke < LUECKE_HOECHSTENS,
        "groesste Taktluecke {luecke:?} — der Zyklus hat auf einen Leser gewartet \
         (ein Leser haelt seinen Stand {LESEDAUER:?} fest)"
    );

    assert_eq!(
        zaehler.verspaetete_takte(),
        0,
        "Takte haben ihren Termin verpasst, obwohl nur gelesen wurde"
    );

    // Die Leser haben tatsaechlich Fortschritt gesehen — der Test misst nicht
    // bloss einen Zyklus, dem niemand zusieht.
    assert!(
        gesehen.load(Ordering::Relaxed) >= 4,
        "die Leser haben kaum neue Staende gesehen"
    );
}

/// Ein festgehaltener Stand ist unveraenderlich: was ein langsamer Leser
/// serialisiert, ist ein widerspruchsfreier Augenblick der Anlage und nie eine
/// Mischung aus zwei Takten.
#[test]
fn ein_festgehaltener_stand_aendert_sich_nicht_mehr() {
    let mut anlage = gemeinsam::aufbauen();
    let ausgang = DatenpunktId::neu(AUSGANG);

    anlage
        .absender
        .senden(Befehl::Schalten {
            datenpunkt: ausgang.clone(),
            wert: Wert::Digital(true),
        })
        .expect("Empfaenger lebt");
    anlage.zyklus.schritt().expect("Mock-Takt");

    let festgehalten = anlage.verteiler.lesen();
    assert_eq!(festgehalten.lesen(&ausgang), Some(Wert::Digital(true)));

    for lauf in 0..50 {
        anlage
            .absender
            .senden(Befehl::Schalten {
                datenpunkt: ausgang.clone(),
                wert: Wert::Digital(lauf % 2 == 0),
            })
            .expect("Empfaenger lebt");
        anlage.zyklus.schritt().expect("Mock-Takt");
    }

    assert_eq!(festgehalten.lesen(&ausgang), Some(Wert::Digital(true)));
    assert!(anlage.verteiler.lesen().stand() > festgehalten.stand());
}

/// Ein stiller Zyklus veroeffentlicht nicht. Das ist der Grund, warum der
/// Normalbetrieb im Takt weder allokiert noch einen Zeiger tauscht.
#[test]
fn ein_stiller_zyklus_veroeffentlicht_nichts() {
    let mut anlage = gemeinsam::aufbauen();

    // Der erste Takt bringt alle Ausgaenge auf "aus" und alle Eingaenge
    // herein — das ist eine Aenderung.
    anlage.zyklus.schritt().expect("Mock-Takt");
    let nach_dem_ersten = anlage.verteiler.lesen().stand();
    assert!(nach_dem_ersten > 0);

    for _ in 0..200 {
        anlage.zyklus.schritt().expect("Mock-Takt");
    }

    assert_eq!(
        anlage.verteiler.lesen().stand(),
        nach_dem_ersten,
        "200 stille Takte haben veroeffentlicht, obwohl sich nichts geaendert hat"
    );
}
