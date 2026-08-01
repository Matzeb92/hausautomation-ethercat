//! Durchstich ohne Hardware: Mock-Quelle, Konfigurationsdatenbank,
//! Sicherheitsschicht und Zyklus so verdrahtet wie im laufenden Programm.
//!
//! Die Einzelteile haben ihre eigenen Tests. Was hier geprueft wird, ist die
//! Zusage aus den Projektregeln, die keines der Teile allein einloest: das
//! System ist ohne angeschlossene Hardware startbar und bedienbar.
//!
//! Dieser Test wohnt in `ha-dienst`, weil nur dieses Crate Quelle, Laufzeit und
//! Konfiguration gleichzeitig sehen darf — `ha-laufzeit` kennt `ha-quellen`
//! bewusst nicht und `ha-konfiguration` erst recht nicht.

mod gemeinsam;

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use ha_kern::befehl::Befehl;
use ha_kern::datenpunkt::{DatenpunktId, Kanaladresse, Wert};

use gemeinsam::{AUSGANG, EINGANG};

const TAKT: Duration = Duration::from_millis(5);

#[test]
fn befehl_erreicht_den_ausgang_der_mock_anlage() {
    let mut anlage = gemeinsam::aufbauen();
    let id = DatenpunktId::neu(AUSGANG);

    // 16 Eingaenge plus 8 Ausgaenge der Beispielbestueckung.
    assert_eq!(anlage.zyklus.zuordnung().anzahl(), 24);

    anlage
        .absender
        .senden(Befehl::Schalten {
            datenpunkt: id.clone(),
            wert: Wert::Digital(true),
        })
        .expect("Empfaenger lebt");

    anlage
        .zyklus
        .schritt()
        .expect("Mock-Takt laeuft fehlerfrei");
    assert_eq!(anlage.zyklus.abbild().lesen(&id), Some(Wert::Digital(true)));

    // Kein Nachbarausgang ist mitgegangen.
    assert_eq!(
        anlage
            .zyklus
            .abbild()
            .lesen(&DatenpunktId::neu("mock.p2.k2")),
        Some(Wert::Digital(false))
    );

    anlage
        .absender
        .senden(Befehl::Schalten {
            datenpunkt: id.clone(),
            wert: Wert::Digital(false),
        })
        .expect("Empfaenger lebt");

    anlage
        .zyklus
        .schritt()
        .expect("Mock-Takt laeuft fehlerfrei");
    assert_eq!(
        anlage.zyklus.abbild().lesen(&id),
        Some(Wert::Digital(false))
    );
}

/// Der Fall, den der Auftrag ausdruecklich verlangt: **einmessen, bevor
/// benannt ist**.
///
/// Nach dem allerersten Scan steht in der Datenbank keine einzige Zuordnung.
/// Trotzdem muss sich jeder Ausgang schalten lassen — sonst muesste der Nutzer
/// benennen, was er noch nicht kennt. Der Weg dorthin ist derselbe wie fuer
/// jede andere Bedienung: Befehlsqueue, Sollzustand, Sicherheitsschicht.
#[test]
fn ein_unbenannter_ausgang_laesst_sich_zum_einmessen_schalten() {
    let mut anlage = gemeinsam::aufbauen();

    // Die Erstinbetriebnahme legt keine Konfiguration an.
    let klemmen = anlage
        .konfiguration
        .klemmen(anlage.bus_id)
        .expect("Klemmen");
    assert!(klemmen
        .iter()
        .flat_map(|klemme| &klemme.kanaele)
        .all(|kanal| kanal.datenpunkt.is_none()));

    // Und trotzdem ist jeder Kanal bedienbar — unter seiner Adresse.
    let id = DatenpunktId::neu(AUSGANG);
    anlage
        .absender
        .senden(Befehl::Schalten {
            datenpunkt: id.clone(),
            wert: Wert::Digital(true),
        })
        .expect("Empfaenger lebt");
    anlage.zyklus.schritt().expect("Mock-Takt");

    assert_eq!(
        anlage.verteiler.lesen().lesen(&id),
        Some(Wert::Digital(true))
    );
}

/// Und der Schritt danach: der Nutzer hat gesehen, welche Lampe brennt, und
/// benennt den Kanal. Ab dem naechsten Takt traegt derselbe Ausgang den neuen
/// Namen — und faellt dabei in den definierten Zustand.
#[test]
fn benennen_im_betrieb_wechselt_den_namen_des_ausgangs() {
    let mut anlage = gemeinsam::aufbauen();
    let unbenannt = DatenpunktId::neu(AUSGANG);
    let benannt = DatenpunktId::neu("licht.kueche");

    anlage
        .absender
        .senden(Befehl::Schalten {
            datenpunkt: unbenannt.clone(),
            wert: Wert::Digital(true),
        })
        .expect("Empfaenger lebt");
    anlage.zyklus.schritt().expect("Mock-Takt");
    assert_eq!(
        anlage.verteiler.lesen().lesen(&unbenannt),
        Some(Wert::Digital(true))
    );

    // So macht es die API: benennen, Zuordnung neu bauen, an den Zyklus.
    anlage
        .konfiguration
        .zuordnung_setzen(AUSGANG, "licht.kueche", Some("Deckenlicht Kueche"))
        .expect("benennen");
    let neue = anlage
        .konfiguration
        .zuordnung_aufbauen(&ha_kern::datenpunkt::QuellenId::neu("mock"), &anlage.funde)
        .expect("Zuordnung");
    anlage.zuordnungsgeber.senden(neue).expect("Zyklus lebt");

    anlage.zyklus.schritt().expect("Mock-Takt");

    let stand = anlage.verteiler.lesen();
    assert_eq!(stand.lesen(&unbenannt), None);
    // Sicherheitsregel 4: der neue Name startet aus.
    assert_eq!(stand.lesen(&benannt), Some(Wert::Digital(false)));
    assert_eq!(anlage.zyklus.zuordnung().anzahl(), 24);

    // Und unter dem neuen Namen laesst er sich wieder einschalten.
    anlage
        .absender
        .senden(Befehl::Schalten {
            datenpunkt: benannt.clone(),
            wert: Wert::Digital(true),
        })
        .expect("Empfaenger lebt");
    anlage.zyklus.schritt().expect("Mock-Takt");
    assert_eq!(
        anlage.verteiler.lesen().lesen(&benannt),
        Some(Wert::Digital(true))
    );
}

#[test]
fn ausgeloester_eingang_erscheint_im_zustandsabbild() {
    let mut anlage = gemeinsam::aufbauen();
    let id = DatenpunktId::neu(EINGANG);

    anlage
        .zyklus
        .schritt()
        .expect("Mock-Takt laeuft fehlerfrei");
    assert_eq!(
        anlage.zyklus.abbild().lesen(&id),
        Some(Wert::Digital(false))
    );

    anlage
        .geber
        .setzen(&Kanaladresse::neu(EINGANG), Wert::Digital(true))
        .expect("Kanal stammt aus dem Scan");

    anlage
        .zyklus
        .schritt()
        .expect("Mock-Takt laeuft fehlerfrei");
    assert_eq!(anlage.zyklus.abbild().lesen(&id), Some(Wert::Digital(true)));
}

/// Der Takt laeuft in seinem eigenen Thread weiter, waehrend die Bedien-Welt
/// von aussen dazwischenfunkt — ohne Verklemmung und im ungefaehren Tempo.
#[test]
fn getakteter_lauf_nimmt_bedienung_von_aussen_an() {
    let mut anlage = gemeinsam::aufbauen();
    let weiterlaufen = AtomicBool::new(true);
    let ausgang = DatenpunktId::neu(AUSGANG);
    let eingang = DatenpunktId::neu(EINGANG);

    let zyklus = &mut anlage.zyklus;
    let absender = &anlage.absender;
    let geber = &anlage.geber;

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

    assert_eq!(
        anlage.zyklus.abbild().lesen(&ausgang),
        Some(Wert::Digital(true))
    );
    assert_eq!(
        anlage.zyklus.abbild().lesen(&eingang),
        Some(Wert::Digital(true))
    );

    // 100 ms bei 5 ms Takt waeren rund 20 Takte. Die Schranke ist bewusst
    // niedrig: sie soll Blockade und Verklemmung fangen, nicht die
    // Zeitgenauigkeit einer Testmaschine unter Last bewerten.
    assert!(
        anlage.zyklus.takte() >= 5,
        "nur {} Takte in 100 ms — der Zyklus haengt",
        anlage.zyklus.takte()
    );
}
