//! Das Binaerprogramm: Argumente lesen, Quelle waehlen, Schichten verdrahten,
//! starten.
//!
//! Hier steht bewusst kein Verhalten. Der Buszyklus lebt in `ha-laufzeit`, wo
//! er ohne Hardware testbar ist; die Sicherheitsregeln leben in
//! `ha-sicherheit`. Dieses Crate ist die einzige Stelle, die zwischen Mock und
//! EtherCAT entscheidet — und die einzige, die das Schreibrecht in der Hand
//! hat, bevor es an die Sicherheitsschicht uebergeht.

use std::error::Error;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use ha_kern::befehl::befehlsqueue;
use ha_kern::quelle::Quelle;
use ha_kern::zuordnung::Zuordnung;
use ha_kern::zustandsabbild::kern_starten;
use ha_laufzeit::Zyklus;
use ha_quellen::ethercat::EtherCatQuelle;
use ha_quellen::mock::{Bestueckung, MockQuelle};
use ha_sicherheit::Sicherheitsschicht;

/// Takt der Echtzeit-Welt. Die Klemmen-Watchdogs greifen bei etwa 100 ms.
const TAKT: Duration = Duration::from_millis(5);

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

/// Gibt den Fehler ueber `Display` aus, nicht ueber `Debug`.
///
/// `fn main() -> Result<..>` wuerde `Debug` nehmen und aus einem mehrzeiligen
/// Hinweis eine Zeile voller `\n` machen. Gerade die Meldung zu fehlendem
/// CAP_NET_RAW soll aber lesbar sein — sie ist der Grund, warum es sie gibt.
fn main() -> ExitCode {
    match starten() {
        Ok(()) => ExitCode::SUCCESS,
        Err(fehler) => {
            eprintln!("Start fehlgeschlagen: {fehler}");
            ExitCode::FAILURE
        }
    }
}

fn starten() -> Result<(), Box<dyn Error>> {
    let argumente = argumente_lesen();

    // Quellenauswahl: die einzige Stelle im Programm, die beide Adapter kennt.
    let mut quelle: Box<dyn Quelle> = if argumente.mock {
        println!("Starte im Mock-Modus.");
        Box::new(MockQuelle::neu("mock", &Bestueckung::beispiel()))
    } else {
        println!("Starte auf EtherCAT ueber {}.", argumente.schnittstelle);
        // Prueft Schnittstelle und Rechte und startet den TX/RX-Thread.
        // Schlaegt das fehl, sagt die Meldung warum — insbesondere bei
        // fehlendem CAP_NET_RAW, das sich sonst als "kein Interface
        // gefunden" tarnt.
        Box::new(EtherCatQuelle::neu("ethercat", argumente.schnittstelle)?)
    };

    // Bus-Scan vor dem ersten Takt — er darf allokieren und dauern, der Zyklus
    // laeuft noch nicht. Solange die Konfiguration nicht in SQLite liegt, wird
    // jeder gefundene Kanal eins zu eins zum Datenpunkt.
    let funde = quelle.scannen()?;
    let mut zuordnung = Zuordnung::leer();
    zuordnung.vom_scan_uebernehmen(&quelle.kennung(), &funde);
    println!("{} Kanaele gefunden.", zuordnung.anzahl());

    // Das Schreibrecht entsteht hier genau einmal und wandert sofort in die
    // Sicherheitsschicht. Danach besitzt es niemand sonst.
    let (abbild, schreibrecht) = kern_starten();
    let sicherheit = Sicherheitsschicht::neu(schreibrecht);

    let (_absender, empfaenger) = befehlsqueue();
    let mut zyklus = Zyklus::neu(quelle, sicherheit, abbild, empfaenger, zuordnung);

    // Die Bedien-Welt (Webserver, Datenbank) kommt in der naechsten Aufgabe
    // dazu; sie bekommt dann die Sendeseite der Befehlsqueue.
    let weiterlaufen = AtomicBool::new(true);
    zyklus.laufen(TAKT, &weiterlaufen)?;

    Ok(())
}
