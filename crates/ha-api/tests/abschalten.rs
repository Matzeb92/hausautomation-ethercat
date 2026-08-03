//! Tests des gemeinsamen Endes: **die beiden Welten leben und sterben
//! zusammen.**
//!
//! Geprueft wird die Bedien-Welt-Haelfte der Zusage. Beide Richtungen sind im
//! Betrieb schon schiefgegangen, und beide sehen von aussen gesund aus:
//!
//! - Stirbt der Buszyklus und der Webserver laeuft weiter, antwortet der
//!   Prozess noch, kann aber nichts mehr.
//! - Kommt der Webserver nicht hoch und der Zyklus laeuft weiter, bedient ein
//!   Prozess ohne jede Bedienmoeglichkeit den echten Bus.
//!
//! systemd haelt so einen Prozess fuer gesund und startet ihn nicht neu.

mod gemeinsam;

use std::net::{SocketAddr, TcpListener};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

/// So lange darf das Beenden dauern. Der Prueftakt auf das Lebenszeichen liegt
/// bei 100 ms; die Schranke laesst einer ausgelasteten Testmaschine Luft, ist
/// aber weit von "haengt" entfernt.
const ABSCHALTGEDULD: Duration = Duration::from_secs(5);

fn freier_port() -> SocketAddr {
    let horcher = TcpListener::bind("127.0.0.1:0").expect("Port frei");
    horcher.local_addr().expect("Adresse")
}

/// Startet den Server in einem Thread und liefert den Kanal, ueber den sein
/// Ergebnis zurueckkommt.
fn server_starten(
    bedienwelt: Arc<ha_api::Bedienwelt>,
    adresse: SocketAddr,
    weiterlaufen: Arc<AtomicBool>,
) -> mpsc::Receiver<Result<(), String>> {
    let horcher = ha_api::adresse_belegen(adresse).expect("Adresse belegbar");
    let (melder, ende) = mpsc::channel();
    thread::Builder::new()
        .name(String::from("testserver"))
        .spawn(move || {
            let _ = melder.send(ha_api::bedienen(bedienwelt, horcher, weiterlaufen));
        })
        .expect("Thread startbar");
    ende
}

fn warten_bis_erreichbar(adresse: SocketAddr) {
    for _ in 0..250 {
        if std::net::TcpStream::connect(adresse).is_ok() {
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }
    panic!("Server auf {adresse} ist nicht hochgekommen");
}

/// Richtung eins: der Buszyklus ist gegangen, also hoert auch der Webserver
/// auf. Sonst bliebe ein Prozess zurueck, der antwortet, aber nichts mehr kann.
#[test]
fn ein_gefallenes_lebenszeichen_beendet_den_webserver() {
    let aufbau = gemeinsam::aufbauen();
    let adresse = freier_port();
    let weiterlaufen = Arc::new(AtomicBool::new(true));

    let ende = server_starten(
        Arc::clone(&aufbau.bedienwelt),
        adresse,
        Arc::clone(&weiterlaufen),
    );
    warten_bis_erreichbar(adresse);

    // So wie es der Zyklus-Thread tut, wenn `laufen` zurueckkehrt.
    weiterlaufen.store(false, Ordering::Relaxed);

    let ergebnis = ende
        .recv_timeout(ABSCHALTGEDULD)
        .expect("der Webserver muss nach dem Signal zurueckkehren");
    assert_eq!(ergebnis, Ok(()));
}

/// Richtung zwei: eine belegte Adresse faellt auf, **bevor** irgendetwas
/// anderes passiert.
///
/// Der Riegel gegen zwei Master am selben Bus. Frueher belegte erst der
/// Webserver die Adresse — da hatte ein zweiter Prozess laengst gescannt und
/// im ganzen Haus die Ausgaenge umgelegt. Deshalb ist das Belegen ein eigener
/// Schritt, den `ha-dienst` als Allererstes tut.
///
/// Dass danach auch der Buszyklus mitgeht, prueft
/// `ha-dienst/tests/prozessende.rs` am fertigen Programm.
#[test]
fn eine_belegte_adresse_faellt_beim_belegen_auf() {
    let adresse = freier_port();

    // Den Port besetzt halten, solange der Test laeuft.
    let besetzer = TcpListener::bind(adresse).expect("Port belegbar");

    let fehler = ha_api::adresse_belegen(adresse).expect_err("eine belegte Adresse ist ein Fehler");
    assert!(
        fehler.contains(&adresse.to_string()),
        "die Meldung muss die Adresse nennen: {fehler}"
    );

    drop(besetzer);

    // Und danach geht es wieder — der Fehler haengt an der Belegung, nicht an
    // der Adresse selbst.
    assert!(ha_api::adresse_belegen(adresse).is_ok());
}

/// Die Falle, die ein geordnetes Schliessen der Verbindungen stellen wuerde:
/// ein WebSocket schliesst sich von selbst nie. Ein einziger offener Browser
/// duerfte das Beenden nicht unbegrenzt aufhalten.
#[test]
fn ein_offener_websocket_haelt_das_beenden_nicht_auf() {
    let aufbau = gemeinsam::aufbauen();
    let adresse = freier_port();
    let weiterlaufen = Arc::new(AtomicBool::new(true));

    let ende = server_starten(
        Arc::clone(&aufbau.bedienwelt),
        adresse,
        Arc::clone(&weiterlaufen),
    );
    warten_bis_erreichbar(adresse);

    // Eine WebSocket-Verbindung von Hand aufbauen und offen liegen lassen —
    // ohne Client-Bibliothek, weil hier nur zaehlt, dass die Verbindung steht.
    let mut browser = std::net::TcpStream::connect(adresse).expect("Verbindung");
    {
        use std::io::Write;
        browser
            .write_all(
                b"GET /ws HTTP/1.1\r\n\
                  Host: localhost\r\n\
                  Connection: Upgrade\r\n\
                  Upgrade: websocket\r\n\
                  Sec-WebSocket-Version: 13\r\n\
                  Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
            )
            .expect("Anfrage schreibbar");
    }

    // Warten, bis der Server geantwortet hat — erst dann steht die Verbindung
    // wirklich und der Test prueft, was er pruefen will.
    {
        use std::io::Read;
        browser
            .set_read_timeout(Some(ABSCHALTGEDULD))
            .expect("Zeitgrenze setzbar");
        let mut puffer = [0u8; 64];
        let gelesen = browser.read(&mut puffer).expect("Antwort");
        assert!(
            String::from_utf8_lossy(&puffer[..gelesen]).contains("101"),
            "der Server haette die Verbindung uebernehmen muessen"
        );
    }

    weiterlaufen.store(false, Ordering::Relaxed);

    let ergebnis = ende
        .recv_timeout(ABSCHALTGEDULD)
        .expect("ein offener WebSocket darf das Beenden nicht aufhalten");
    assert_eq!(ergebnis, Ok(()));
}
