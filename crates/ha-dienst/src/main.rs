//! Das Binaerprogramm: Argumente lesen, Quelle waehlen, Schichten verdrahten,
//! starten.
//!
//! Hier steht bewusst kein Verhalten. Der Buszyklus lebt in `ha-laufzeit`, wo
//! er ohne Hardware testbar ist; die Sicherheitsregeln leben in
//! `ha-sicherheit`. Dieses Crate ist die einzige Stelle, die zwischen Mock und
//! EtherCAT entscheidet — und die einzige, die das Schreibrecht in der Hand
//! hat, bevor es an die Sicherheitsschicht uebergeht.

use std::error::Error;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use ha_kern::befehl::befehlsqueue;
use ha_kern::quelle::Quelle;
use ha_kern::zustandsabbild::kern_starten;
use ha_laufzeit::Zyklus;
use ha_quellen::ethercat::EtherCatQuelle;
use ha_quellen::mock::MockQuelle;
use ha_sicherheit::Sicherheitsschicht;

/// Takt der Echtzeit-Welt. Die Klemmen-Watchdogs greifen bei etwa 100 ms.
const TAKT: Duration = Duration::from_millis(10);

struct Argumente {
    mock: bool,
    schnittstelle: String,
}

fn argumente_lesen() -> Argumente {
    let mut mock = false;
    let mut schnittstelle = String::from("eth0");

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--mock" => mock = true,
            "--schnittstelle" => {
                if let Some(wert) = args.next() {
                    schnittstelle = wert;
                }
            }
            _ => {}
        }
    }

    Argumente {
        mock,
        schnittstelle,
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let argumente = argumente_lesen();

    // Quellenauswahl: die einzige Stelle im Programm, die beide Adapter kennt.
    let quelle: Box<dyn Quelle> = if argumente.mock {
        println!("Starte im Mock-Modus.");
        Box::new(MockQuelle::neu("mock"))
    } else {
        println!("Starte auf EtherCAT ueber {}.", argumente.schnittstelle);
        Box::new(EtherCatQuelle::neu("ethercat", argumente.schnittstelle))
    };

    // Das Schreibrecht entsteht hier genau einmal und wandert sofort in die
    // Sicherheitsschicht. Danach besitzt es niemand sonst.
    let (abbild, schreibrecht) = kern_starten();
    let sicherheit = Sicherheitsschicht::neu(schreibrecht);

    let (_absender, empfaenger) = befehlsqueue();
    let mut zyklus = Zyklus::neu(quelle, sicherheit, abbild, empfaenger);

    // Die Bedien-Welt (Webserver, Datenbank) kommt in der naechsten Aufgabe
    // dazu; sie bekommt dann die Sendeseite der Befehlsqueue.
    let weiterlaufen = AtomicBool::new(true);
    zyklus.laufen(TAKT, &weiterlaufen)?;

    Ok(())
}
