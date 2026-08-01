//! Das Binaerprogramm: Argumente lesen, Quelle waehlen, Schichten verdrahten,
//! starten.
//!
//! Hier steht bewusst kein Verhalten. Der Buszyklus lebt in `ha-laufzeit`, wo
//! er ohne Hardware testbar ist; die Sicherheitsregeln leben in
//! `ha-sicherheit`; die Endpunkte in `ha-api`. Dieses Crate ist die einzige
//! Stelle, die zwischen Mock und EtherCAT entscheidet — und die einzige, die
//! das Schreibrecht in der Hand hat, bevor es an die Sicherheitsschicht
//! uebergeht.
//!
//! # Die beiden Welten
//!
//! Nach dem Start laufen zwei Dinge nebeneinander:
//!
//! - der **Buszyklus** in einem eigenen Thread, fester Takt, ohne Datenbank und
//!   ohne Netz ausser dem Bus selbst;
//! - die **Bedien-Welt** auf dem Hauptthread: Webserver, SQLite, WebSocket.
//!
//! Zwischen beiden liegen genau drei wartefreie Dinge: der Zustandsverteiler,
//! die Befehlsqueue und die Zuordnungspost. Keines davon laesst den Zyklus auf
//! die Bedien-Welt warten.

use std::error::Error;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ha_api::{Bedienwelt, Bus};
use ha_kern::befehl::befehlsqueue;
use ha_kern::quelle::{Quelle, Scanauftrag};
use ha_kern::verteilung::{verteilung_starten, Betriebszaehler};
use ha_kern::zuordnung::zuordnungspost;
use ha_kern::zustandsabbild::kern_starten;
use ha_konfiguration::{Abgleich, Befund, Konfiguration};
use ha_laufzeit::{Ausstattung, Zyklus};
use ha_quellen::ethercat::EtherCatQuelle;
use ha_quellen::mock::{Bestueckung, MockQuelle};
use ha_sicherheit::Sicherheitsschicht;

/// Takt der Echtzeit-Welt. Die Klemmen-Watchdogs greifen bei etwa 100 ms.
const TAKT: Duration = Duration::from_millis(5);

struct Argumente {
    mock: bool,
    schnittstelle: String,
    datenbank: PathBuf,
    adresse: SocketAddr,
}

fn argumente_lesen() -> Result<Argumente, Box<dyn Error>> {
    let mut mock = false;
    let mut schnittstelle = String::from("eth0");
    let mut datenbank = PathBuf::from("hausautomation.sqlite");
    let mut adresse = String::from("0.0.0.0:8080");

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--mock" => mock = true,
            "--schnittstelle" => {
                if let Some(wert) = args.next() {
                    schnittstelle = wert;
                }
            }
            "--datenbank" => {
                if let Some(wert) = args.next() {
                    datenbank = PathBuf::from(wert);
                }
            }
            "--adresse" => {
                if let Some(wert) = args.next() {
                    adresse = wert;
                }
            }
            _ => {}
        }
    }

    Ok(Argumente {
        mock,
        schnittstelle,
        datenbank,
        adresse: adresse
            .parse()
            .map_err(|fehler| format!("--adresse {adresse} ist keine Adresse: {fehler}"))?,
    })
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
    let argumente = argumente_lesen()?;

    let mut konfiguration = Konfiguration::oeffnen(&argumente.datenbank)?;
    println!(
        "Konfiguration: {} (Schemaversion {})",
        argumente.datenbank.display(),
        konfiguration.schema_version()?
    );

    // Quellenauswahl: die einzige Stelle im Programm, die beide Adapter kennt.
    let (mut quelle, art): (Box<dyn Quelle>, &str) = if argumente.mock {
        println!("Starte im Mock-Modus.");
        (
            Box::new(MockQuelle::neu("mock", &Bestueckung::beispiel())),
            "mock",
        )
    } else {
        println!("Starte auf EtherCAT ueber {}.", argumente.schnittstelle);
        // Prueft Schnittstelle und Rechte und startet den TX/RX-Thread.
        // Schlaegt das fehl, sagt die Meldung warum — insbesondere bei
        // fehlendem CAP_NET_RAW, das sich sonst als "kein Interface
        // gefunden" tarnt.
        (
            Box::new(EtherCatQuelle::neu("ethercat", &argumente.schnittstelle)?),
            "ethercat",
        )
    };

    // Bus-Scan vor dem ersten Takt — er darf allokieren und dauern, der Zyklus
    // laeuft noch nicht.
    let kennung = quelle.kennung();
    let funde = quelle.scannen()?;

    let bus_id = konfiguration.bus_sichern(
        kennung.text(),
        "Hausbus",
        art,
        (!argumente.mock).then_some(argumente.schnittstelle.as_str()),
    )?;

    // Erst vergleichen, dann sichern: danach waere die Konfiguration
    // angeglichen und der Abgleich faende naturgemaess keine Abweichung mehr.
    let abgleich = konfiguration.abgleichen(bus_id, &funde)?;
    konfiguration.scan_sichern(bus_id, &funde, jetzt())?;
    abgleich_melden(&abgleich);

    // Die Zuordnung kommt aus der Datenbank, nicht mehr eins zu eins aus dem
    // Scan: benannte Kanaele unter ihrem Namen, alle uebrigen unter ihrer
    // Adresse. Was der Scan nicht gefunden hat, steht nicht darin.
    let zuordnung = konfiguration.zuordnung_aufbauen(&kennung, &funde)?;
    println!("{} Datenpunkte im Betrieb.", zuordnung.anzahl());

    // Das Schreibrecht entsteht hier genau einmal und wandert sofort in die
    // Sicherheitsschicht. Danach besitzt es niemand sonst.
    let (abbild, schreibrecht) = kern_starten();
    let sicherheit = Sicherheitsschicht::neu(schreibrecht);

    let (absender, empfaenger) = befehlsqueue();
    let (zuordnungsgeber, zuordnungspost) = zuordnungspost();
    let (verteiler, veroeffentlicher) = verteilung_starten();
    let zaehler = Arc::new(Betriebszaehler::default());
    let scanauftrag = Scanauftrag::neu();
    // Damit ein spaeter angeforderter Scan an einem Stand ansetzt, der schon
    // einmal gemeldet wurde.
    scanauftrag.ergebnis_melden(funde.clone(), None);

    let mut zyklus = Zyklus::neu(Ausstattung {
        quelle,
        sicherheit,
        abbild,
        befehle: empfaenger,
        zuordnung: zuordnung.clone(),
        zuordnungspost,
        veroeffentlicher,
        zaehler: Arc::clone(&zaehler),
        scanauftrag: Arc::clone(&scanauftrag),
    });

    let bedienwelt = Bedienwelt::neu(
        konfiguration,
        verteiler,
        zaehler,
        absender,
        zuordnungsgeber,
        scanauftrag,
        Bus {
            id: bus_id,
            quellen_id: kennung.text().to_owned(),
        },
        zuordnung,
        funde,
        abgleich,
    );

    let weiterlaufen = Arc::new(AtomicBool::new(true));
    let takt_signal = Arc::clone(&weiterlaufen);
    let takt = thread::Builder::new()
        .name(String::from("buszyklus"))
        .spawn(move || {
            if let Err(fehler) = zyklus.laufen(TAKT, &takt_signal) {
                // Der Buszyklus ist stehengeblieben. Die Bedien-Welt laeuft
                // weiter: der Nutzer soll in der Diagnose sehen koennen, was
                // los ist, statt vor einer Seite zu stehen, die nicht mehr
                // antwortet.
                eprintln!("Buszyklus beendet: {fehler}");
            }
        })?;

    println!("Bedienung auf http://{}", argumente.adresse);
    let ergebnis = ha_api::bedienen(bedienwelt, argumente.adresse);

    weiterlaufen.store(false, Ordering::Relaxed);
    let _ = takt.join();
    ergebnis.map_err(Into::into)
}

/// Meldet Abweichungen zwischen Konfiguration und Bus.
///
/// Fehlende oder unerwartete Klemmen werden **gemeldet, nicht stillschweigend
/// ignoriert** — hier beim Start und dauerhaft ueber `GET /api/bus/abgleich`.
fn abgleich_melden(abgleich: &Abgleich) {
    println!("Bus-Abgleich: {}", abgleich.zusammenfassung());

    for befund in &abgleich.befunde {
        let zeile = match befund {
            Befund::KlemmeFehlt {
                position,
                typ,
                betroffene_datenpunkte,
            } => format!(
                "Position {position}: Klemme {typ} fehlt. Ohne Kanal: {}",
                if betroffene_datenpunkte.is_empty() {
                    String::from("keine Datenpunkte")
                } else {
                    betroffene_datenpunkte.join(", ")
                }
            ),
            Befund::KlemmeAnders {
                position,
                erwartet,
                gefunden,
            } => format!("Position {position}: {gefunden} gefunden, {erwartet} erwartet"),
            Befund::KlemmeUnerwartet { position, typ } => format!(
                "Position {position}: neue Klemme {typ}, ihre Kanaele sind unter ihrer \
                 Adresse bedienbar"
            ),
            Befund::KanalFehlt {
                adresse,
                datenpunkt,
            } => format!("{datenpunkt}: Kanal {adresse} nicht am Bus, Name bleibt gespeichert"),
            Befund::RichtungAnders {
                adresse,
                datenpunkt,
                ..
            } => format!("{datenpunkt}: Kanal {adresse} zeigt in die andere Richtung"),
        };

        if befund.schwerwiegend() {
            eprintln!("  ! {zeile}");
        } else {
            println!("  - {zeile}");
        }
    }

    if abgleich.beanstandet() {
        eprintln!(
            "Die Anlage startet trotzdem. Datenpunkte ohne Kanal gehen nicht in den Zyklus, \
             ihre Namen bleiben gespeichert."
        );
    }
}

fn jetzt() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|dauer| i64::try_from(dauer.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}
