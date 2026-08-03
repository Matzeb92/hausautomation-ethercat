//! Test am fertigen Programm: **der Prozess endet, wenn eine der beiden Welten
//! endet — mit einem Fehlercode.**
//!
//! Anders als die uebrigen Tests startet dieser das gebaute Binaerprogramm als
//! eigenen Prozess. Nur so laesst sich pruefen, was den Betrieb im Haus
//! ausmacht: ob `main` wirklich zurueckkehrt und mit welchem Code.
//!
//! Der Fall stammt aus dem Betrieb. Die Adresse war belegt, `main` meldete den
//! Fehlschlag — und der Prozess lief trotzdem weiter: der Buszyklus bediente
//! als root den echten EtherCAT-Bus, ohne dass es dafuer noch eine Bedienung
//! gab. systemd haelt so einen Prozess fuer gesund und startet ihn nicht neu.

use std::io::Read;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// So lange darf der Prozess zum Enden brauchen. Grosszuegig: die Frist fuer
/// den Buszyklus liegt bei 2 s, dazu kommt der Start.
const GEDULD: Duration = Duration::from_secs(20);

/// Eine eigene Datenbankdatei je Lauf, damit der Test nichts anfasst, was
/// jemandem gehoert.
fn datenbankpfad(zweck: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "ha-prozessende-{zweck}-{}.sqlite",
        std::process::id()
    ))
}

fn aufraeumen(pfad: &Path) {
    for endung in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{endung}", pfad.display()));
    }
}

#[test]
fn eine_belegte_adresse_beendet_den_prozess_mit_fehlercode() {
    let datenbank = datenbankpfad("belegt");
    aufraeumen(&datenbank);

    // Den Port besetzt halten, solange der Prozess laeuft.
    let besetzer = TcpListener::bind("127.0.0.1:0").expect("Port frei");
    let adresse = besetzer.local_addr().expect("Adresse");

    let mut prozess = Command::new(env!("CARGO_BIN_EXE_hausautomation"))
        .args([
            "--mock",
            "--datenbank",
            &datenbank.display().to_string(),
            "--adresse",
            &adresse.to_string(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Binaerprogramm startbar");

    let begonnen = Instant::now();
    let ende = loop {
        match prozess.try_wait().expect("Prozesszustand lesbar") {
            Some(ende) => break ende,
            None if begonnen.elapsed() > GEDULD => {
                let _ = prozess.kill();
                let _ = prozess.wait();
                aufraeumen(&datenbank);
                panic!(
                    "der Prozess laeuft nach {GEDULD:?} noch — der Buszyklus bedient den Bus, \
                     obwohl es keine Bedienung gibt"
                );
            }
            None => thread::sleep(Duration::from_millis(50)),
        }
    };

    let mut meldung = String::new();
    if let Some(mut stderr) = prozess.stderr.take() {
        let _ = stderr.read_to_string(&mut meldung);
    }
    drop(besetzer);

    // Der Riegel: der zweite Prozess muss sterben, **bevor** er irgendetwas
    // angefasst hat. Am echten Bus haette ein Scan den Strang durch INIT nach
    // OP gefahren und im ganzen Haus die Ausgaenge umgelegt — und zwar
    // ausgerechnet dann, wenn schon ein Dienst laeuft und das Haus bedient.
    //
    // Sichtbar wird das an der Datenbank: sie wird nach dem Belegen geoeffnet.
    // Gibt es sie nicht, ist der Prozess vorher gegangen.
    let datenbank_angelegt = datenbank.exists();
    aufraeumen(&datenbank);

    assert!(
        !ende.success(),
        "der Prozess endete erfolgreich, obwohl er nie bedienbar war — \
         systemd wuerde ihn nicht neu starten"
    );
    assert!(
        meldung.contains(&adresse.to_string()),
        "die Meldung muss die belegte Adresse nennen, gefunden: {meldung}"
    );
    assert!(
        !datenbank_angelegt,
        "der Prozess hat die Datenbank angelegt, obwohl die Adresse belegt war — \
         dann hat er auch die Quelle angefasst und am echten Bus gescannt"
    );
}

/// Die Gegenprobe: mit freier Adresse laeuft der Prozess und **bleibt** stehen.
///
/// Ohne sie liesse sich der Test oben auch mit einem Programm bestehen, das
/// immer sofort abbricht.
#[test]
fn mit_freier_adresse_laeuft_der_prozess_weiter() {
    let datenbank = datenbankpfad("frei");
    aufraeumen(&datenbank);

    let adresse = {
        let horcher = TcpListener::bind("127.0.0.1:0").expect("Port frei");
        horcher.local_addr().expect("Adresse")
    };

    let mut prozess = Command::new(env!("CARGO_BIN_EXE_hausautomation"))
        .args([
            "--mock",
            "--datenbank",
            &datenbank.display().to_string(),
            "--adresse",
            &adresse.to_string(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("Binaerprogramm startbar");

    // Erreichbar werden lassen und dann noch einen Moment zusehen.
    let mut erreichbar = false;
    for _ in 0..100 {
        if std::net::TcpStream::connect(adresse).is_ok() {
            erreichbar = true;
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }

    // Kurz zusehen: der Prozess soll nicht bloss den Socket geoeffnet haben,
    // sondern stehen bleiben.
    thread::sleep(Duration::from_millis(500));
    let laeuft_noch = prozess.try_wait().expect("Prozesszustand lesbar").is_none();

    let _ = prozess.kill();
    let _ = prozess.wait();
    aufraeumen(&datenbank);

    assert!(erreichbar, "die Bedienung ist nicht erreichbar geworden");
    assert!(laeuft_noch, "der Prozess hat sich von selbst beendet");
}
