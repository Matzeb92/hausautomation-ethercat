//! Durchstich ohne Hardware: Mock-Quelle, Sicherheitsschicht und Zyklus so
//! verdrahtet wie im laufenden Programm.
//!
//! Die Einzelteile haben ihre eigenen Tests. Was hier geprueft wird, ist die
//! Zusage aus den Projektregeln, die keines der Teile allein einloest: das
//! System ist ohne angeschlossene Hardware startbar und bedienbar.
//!
//! Dieser Test wohnt in `ha-dienst`, weil nur dieses Crate Quelle und Laufzeit
//! gleichzeitig sehen darf — `ha-laufzeit` kennt `ha-quellen` bewusst nicht.

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use ha_kern::befehl::{befehlsqueue, Absender, Befehl};
use ha_kern::datenpunkt::{DatenpunktId, Kanaladresse, Wert};
use ha_kern::quelle::Quelle;
use ha_kern::zuordnung::Zuordnung;
use ha_kern::zustandsabbild::kern_starten;
use ha_laufzeit::Zyklus;
use ha_quellen::mock::{Bestueckung, Eingangsgeber, MockQuelle};
use ha_sicherheit::Sicherheitsschicht;

const TAKT: Duration = Duration::from_millis(5);

/// Erster Eingang und erster Ausgang der Beispielbestueckung: Klemme 1 ist die
/// Eingangsklemme, Klemme 2 die Ausgangsklemme.
const EINGANG: &str = "mock.p1.k1";
const AUSGANG: &str = "mock.p2.k1";

fn anlage_aufbauen() -> (Zyklus, Absender, Eingangsgeber) {
    let mut quelle = MockQuelle::neu("mock", &Bestueckung::beispiel());
    let geber = quelle.eingangsgeber();

    let funde = quelle.scannen().expect("Mock scannt immer erfolgreich");
    let mut zuordnung = Zuordnung::leer();
    zuordnung.vom_scan_uebernehmen(&quelle.kennung(), &funde);

    let (abbild, schreibrecht) = kern_starten();
    let (absender, empfaenger) = befehlsqueue();
    let zyklus = Zyklus::neu(
        Box::new(quelle),
        Sicherheitsschicht::neu(schreibrecht),
        abbild,
        empfaenger,
        zuordnung,
    );

    (zyklus, absender, geber)
}

#[test]
fn befehl_erreicht_den_ausgang_der_mock_anlage() {
    let (mut zyklus, absender, _geber) = anlage_aufbauen();
    let id = DatenpunktId::neu(AUSGANG);

    // 16 Eingaenge plus 8 Ausgaenge der Beispielbestueckung.
    assert_eq!(zyklus.zuordnung().anzahl(), 24);

    absender
        .senden(Befehl::Schalten {
            datenpunkt: id.clone(),
            wert: Wert::Digital(true),
        })
        .expect("Empfaenger lebt");

    zyklus.schritt().expect("Mock-Takt laeuft fehlerfrei");
    assert_eq!(zyklus.abbild().lesen(&id), Some(Wert::Digital(true)));

    // Kein Nachbarausgang ist mitgegangen.
    assert_eq!(
        zyklus.abbild().lesen(&DatenpunktId::neu("mock.p2.k2")),
        Some(Wert::Digital(false))
    );

    absender
        .senden(Befehl::Schalten {
            datenpunkt: id.clone(),
            wert: Wert::Digital(false),
        })
        .expect("Empfaenger lebt");

    zyklus.schritt().expect("Mock-Takt laeuft fehlerfrei");
    assert_eq!(zyklus.abbild().lesen(&id), Some(Wert::Digital(false)));
}

#[test]
fn ausgeloester_eingang_erscheint_im_zustandsabbild() {
    let (mut zyklus, _absender, geber) = anlage_aufbauen();
    let id = DatenpunktId::neu(EINGANG);

    zyklus.schritt().expect("Mock-Takt laeuft fehlerfrei");
    assert_eq!(zyklus.abbild().lesen(&id), Some(Wert::Digital(false)));

    geber
        .setzen(&Kanaladresse::neu(EINGANG), Wert::Digital(true))
        .expect("Kanal stammt aus dem Scan");

    zyklus.schritt().expect("Mock-Takt laeuft fehlerfrei");
    assert_eq!(zyklus.abbild().lesen(&id), Some(Wert::Digital(true)));
}

/// Der Takt laeuft in seinem eigenen Thread weiter, waehrend die Bedien-Welt
/// von aussen dazwischenfunkt — ohne Verklemmung und im ungefaehren Tempo.
#[test]
fn getakteter_lauf_nimmt_bedienung_von_aussen_an() {
    let (mut zyklus, absender, geber) = anlage_aufbauen();
    let weiterlaufen = AtomicBool::new(true);
    let ausgang = DatenpunktId::neu(AUSGANG);
    let eingang = DatenpunktId::neu(EINGANG);

    thread::scope(|bereich| {
        let laeuft = bereich.spawn(|| zyklus.laufen(TAKT, &weiterlaufen));

        absender
            .senden(Befehl::Schalten {
                datenpunkt: ausgang.clone(),
                wert: Wert::Digital(true),
            })
            .expect("Empfaenger lebt");
        geber
            .setzen(&Kanaladresse::neu(EINGANG), Wert::Digital(true))
            .expect("Kanal stammt aus dem Scan");

        thread::sleep(Duration::from_millis(100));
        weiterlaufen.store(false, Ordering::Relaxed);

        laeuft
            .join()
            .expect("Takt-Thread ist nicht abgestuerzt")
            .expect("Mock-Takt laeuft fehlerfrei");
    });

    assert_eq!(zyklus.abbild().lesen(&ausgang), Some(Wert::Digital(true)));
    assert_eq!(zyklus.abbild().lesen(&eingang), Some(Wert::Digital(true)));

    // 100 ms bei 5 ms Takt waeren rund 20 Takte. Die Schranke ist bewusst
    // niedrig: sie soll Blockade und Verklemmung fangen, nicht die
    // Zeitgenauigkeit einer Testmaschine unter Last bewerten.
    assert!(
        zyklus.takte() >= 5,
        "nur {} Takte in 100 ms — der Zyklus haengt",
        zyklus.takte()
    );
}
