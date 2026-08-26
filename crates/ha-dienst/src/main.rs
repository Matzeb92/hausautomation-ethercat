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
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tracing::{error, info, warn};

mod anlauf;
mod protokoll;

use ha_api::{Bedienwelt, Bus};
use ha_kern::ablehnung::ablehnungen_starten;
use ha_kern::befehl::befehlsqueue;
use ha_kern::quelle::{Busaufsicht, Quelle, Scanauftrag};
use ha_kern::verteilung::{verteilung_starten, Betriebszaehler};
use ha_kern::zuordnung::konfigurationspost;
use ha_kern::zustandsabbild::kern_starten;
use ha_konfiguration::{Abgleich, Befund, Konfiguration};
use ha_laufzeit::{Ausstattung, Busregeln, LaufzeitFehler, Zyklus};
use ha_quellen::ethercat::EtherCatQuelle;
use ha_quellen::mock::{Bestueckung, MockQuelle};
use ha_sicherheit::Sicherheitsschicht;

/// Takt der Echtzeit-Welt. Die Klemmen-Watchdogs greifen bei etwa 100 ms.
const TAKT: Duration = Duration::from_millis(5);

/// Wie lange auf das Ende des Buszyklus gewartet wird, nachdem das gemeinsame
/// Lebenszeichen gefallen ist.
///
/// Danach endet der Prozess trotzdem. Ein Zyklus, der im Bus haengt, darf ihn
/// nicht am Leben halten: ein Prozess, der nicht endet, sieht fuer systemd
/// gesund aus und wird nicht neu gestartet — genau der Zustand, den es hier zu
/// vermeiden gilt.
const ABSCHALTFRIST: Duration = Duration::from_secs(2);

struct Argumente {
    mock: bool,
    schnittstelle: String,
    datenbank: PathBuf,
    adresse: SocketAddr,
    /// Loescht den Zugriffsschutz und beendet — der Notausgang fuer eine
    /// vergessene PIN. Er verlangt Zugriff auf das Geraet selbst; aus dem
    /// Netz gibt es keinen Weg dorthin, und das ist der ganze Punkt.
    pin_loeschen: bool,
}

fn argumente_lesen() -> Result<Argumente, Box<dyn Error>> {
    let mut mock = false;
    let mut schnittstelle = String::from("eth0");
    let mut datenbank = PathBuf::from("hausautomation.sqlite");
    let mut adresse = String::from("0.0.0.0:8080");
    let mut pin_loeschen = false;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--mock" => mock = true,
            "--pin-loeschen" => pin_loeschen = true,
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
        pin_loeschen,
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
///
/// Aus dem Dienstbetrieb kehrt `starten` **nie** mit `Ok` zurueck: solange es
/// kein geordnetes Ende gibt, ist jede Rueckkehr ein Fehler. `Ok` heisst hier
/// deshalb nur eines — eine Aufgabe, die gar kein Dienst ist, ist erledigt:
/// `--pin-loeschen` hat den Zugriffsschutz zurueckgesetzt.
fn main() -> ExitCode {
    match starten() {
        Ok(()) => ExitCode::SUCCESS,
        Err(fehler) => {
            // Die letzte Zeile des Prozesses, und die einzige, die im Journal
            // steht, wenn systemd gleich neu startet. Sie traegt den Grund.
            error!(grund = %fehler, "Beendet");
            ExitCode::FAILURE
        }
    }
}

fn starten() -> Result<(), Box<dyn Error>> {
    // Vor allem anderen: was davor gemeldet wuerde, fiele ins Leere.
    protokoll::einrichten();

    let argumente = argumente_lesen()?;

    // Der Notausgang, noch vor dem Riegel gegen zwei Master: hier wird keine
    // Quelle geoeffnet und kein Rahmen auf den Bus gelegt, nur eine Zeile in
    // der Datenbank geloescht. Wer nicht mehr in seine eigene Konfiguration
    // kommt, soll dafuer nicht erst den laufenden Dienst anhalten muessen.
    if argumente.pin_loeschen {
        let mut konfiguration = Konfiguration::oeffnen(
            &argumente.datenbank,
            Box::new(ha_api::stimmigkeit::stand_pruefen),
        )?;
        let stand = konfiguration.pin_gesetzt()?;
        konfiguration.pin_entfernen()?;
        println!(
            "{}",
            if stand {
                "Der Zugriffsschutz ist gelöscht. Läuft der Dienst gerade, gilt das erst \
                 nach seinem Neustart."
            } else {
                "Es war keine PIN vergeben — nichts zu tun."
            }
        );
        return Ok(());
    }

    // **Der Riegel gegen zwei Master am selben Bus.**
    //
    // Die Adresse wird als Allererstes belegt — vor der Datenbank, vor der
    // Quelle, vor dem Scan. Auf demselben Rechner koennen der Dienst und ein
    // Entwicklungslauf stehen, und zwei EtherCAT-Master an einem Strang gehen
    // nicht.
    //
    // Frueher belegte erst der Webserver die Adresse, und das war zu spaet:
    // bis dahin hatte der zweite Prozess laengst gescannt, den Strang durch
    // INIT nach OP gefahren und damit im ganzen Haus die Ausgaenge umgelegt.
    // Er starb dann zwar am Portkonflikt — aber der Schaden war angerichtet.
    //
    // So scheitert er, bevor er irgendetwas angefasst hat: keine Datenbank
    // angelegt, keine Migration gelaufen, kein Rahmen auf dem Bus.
    let horcher = ha_api::adresse_belegen(argumente.adresse)?;

    let mut konfiguration = Konfiguration::oeffnen(
        &argumente.datenbank,
        Box::new(ha_api::stimmigkeit::stand_pruefen),
    )?;
    info!(
        datei = %argumente.datenbank.display(),
        schemaversion = konfiguration.schema_version()?,
        "Konfiguration geöffnet"
    );
    // **Als eigene Zeile und mit eigenem Feld**, damit sich nachsehen laesst,
    // seit wann eine Anlage offen dasteht:
    // `journalctl -u hausautomation | grep Zugriffsschutz`. So steht es in
    // `docs/betrieb.md`.
    if konfiguration.pin_gesetzt()? {
        info!(
            pin = true,
            "Zugriffsschutz: eine PIN steht vor der Konfiguration"
        );
    } else {
        warn!(
            pin = false,
            "Zugriffsschutz: keine PIN vergeben — die Konfiguration ist offen"
        );
    }

    // Quellenauswahl: die einzige Stelle im Programm, die beide Adapter kennt.
    //
    // **Beide Konstruktoren fassen keine Hardware an.** Der EtherCAT-Adapter
    // oeffnet sich verzoegert beim ersten Scan; ob die Karte da, eingeschaltet
    // und erreichbar ist, entscheidet sich also erst unten — und dort ist es
    // kein Grund mehr, den Dienst nicht zu starten.
    let (mut quelle, art): (Box<dyn Quelle>, &str) = if argumente.mock {
        info!(quelle = "mock", "Starte im Mock-Modus");
        (
            Box::new(MockQuelle::neu("mock", &Bestueckung::beispiel())),
            "mock",
        )
    } else {
        info!(
            quelle = "ethercat",
            schnittstelle = %argumente.schnittstelle,
            "Starte auf EtherCAT"
        );
        (
            Box::new(EtherCatQuelle::neu("ethercat", &argumente.schnittstelle)),
            "ethercat",
        )
    };

    let kennung = quelle.kennung();
    let bus_id = konfiguration.bus_sichern(
        kennung.text(),
        "Hausbus",
        art,
        (!argumente.mock).then_some(argumente.schnittstelle.as_str()),
    )?;

    let (absender, empfaenger) = befehlsqueue();
    let (standgeber, konfigurationspost) = konfigurationspost();
    let (verteiler, veroeffentlicher) = verteilung_starten();
    let zaehler = Arc::new(Betriebszaehler::default());
    // Der Zaehler sagt, **dass** ein Befehl abgelehnt wurde; das Buch sagt,
    // **warum**. Beides geht getrennt in den Zyklus und kommt in der
    // Bedien-Welt wieder zusammen.
    let (ablehnungsbuch, ablehnungsschreiber) = ablehnungen_starten();
    let scanauftrag = Scanauftrag::neu();
    // Der geteilte Blick auf die Gesundheit des Busses: der Zyklus schreibt,
    // die Bedien-Welt liest. Ohne ihn wuesste die Oberflaeche nicht, warum
    // gerade nichts schaltet.
    let aufsicht = Busaufsicht::neu();

    // Bus-Scan vor dem ersten Takt — er darf allokieren und dauern, der Zyklus
    // laeuft noch nicht. Scheitert er, geht die Anlage trotzdem in Betrieb:
    // gestoert, mit dem Grund im Band und der Leiter, die den Bus holt.
    let anlauf = anlauf::anlaufen(
        quelle.as_mut(),
        &mut konfiguration,
        &aufsicht,
        &scanauftrag,
        bus_id,
        &kennung,
        jetzt(),
    )?;
    anlauf_melden(&anlauf);

    // Das Schreibrecht entsteht hier genau einmal und wandert sofort in die
    // Sicherheitsschicht. Danach besitzt es niemand sonst.
    let (abbild, schreibrecht) = kern_starten();
    let sicherheit = Sicherheitsschicht::neu(schreibrecht);

    let anlauf::Anlauf {
        fund,
        abgleich,
        zuordnung,
        verknuepfungen,
        fahrpaare,
        grenzen,
        startlagen,
        fehler: _,
    } = anlauf;

    let mut zyklus = Zyklus::neu(Ausstattung {
        quelle,
        sicherheit,
        abbild,
        befehle: empfaenger,
        // Der Zyklus bekommt eine eigene Abschrift der Sendeseite: die
        // Verknuepfungen legen ihre Befehle in dieselbe Queue wie das Panel.
        eigene_befehle: absender.clone(),
        zuordnung: zuordnung.clone(),
        verknuepfungen,
        fahrpaare: fahrpaare.clone(),
        grenzen,
        startlagen,
        konfigurationspost,
        veroeffentlicher,
        zaehler: Arc::clone(&zaehler),
        ablehnungen: ablehnungsschreiber,
        scanauftrag: Arc::clone(&scanauftrag),
        aufsicht: Arc::clone(&aufsicht),
        regeln: Busregeln::default(),
    });

    let bedienwelt = Bedienwelt::neu(
        konfiguration,
        verteiler,
        zaehler,
        absender,
        standgeber,
        scanauftrag,
        aufsicht,
        ablehnungsbuch,
        Bus {
            id: bus_id,
            quellen_id: kennung.text().to_owned(),
            takt: TAKT,
        },
        zuordnung,
        fahrpaare,
        fund.kanaele,
        fund.geraete,
        abgleich,
    );

    // Ab hier leben die beiden Welten gemeinsam — und sie sterben gemeinsam.
    //
    // Beide Richtungen sind gefaehrlich:
    //
    // - Stirbt der Zyklus und der Webserver laeuft weiter, antwortet der
    //   Prozess noch, kann aber nichts mehr. Jeder Schaltbefehl endet in
    //   "Echtzeit-Welt nimmt keine Befehle mehr entgegen".
    // - Endet die Bedien-Welt und der Zyklus laeuft weiter, bedient ein
    //   Prozess ohne jede Bedienmoeglichkeit weiter den echten Bus. Das ist
    //   der schlimmere der beiden Faelle.
    //
    // In beiden sieht der Prozess von aussen gesund aus: systemd startet ihn
    // nicht neu, und niemand merkt etwas, bis das Licht nicht mehr schaltet.
    // Deshalb nimmt der, der zuerst geht, den anderen mit, und der Prozess
    // endet mit einem Fehlercode.
    let weiterlaufen = Arc::new(AtomicBool::new(true));
    let (melder, zyklus_ende) = mpsc::channel();
    let takt_signal = Arc::clone(&weiterlaufen);

    // Der Griff auf den Thread wird bewusst nicht behalten: `join` wartet
    // unbegrenzt, und ein Zyklus, der im Bus haengt, darf den Prozess nicht am
    // Leben halten. An seine Stelle tritt der Kanal mit Frist.
    thread::Builder::new()
        .name(String::from("buszyklus"))
        .spawn(move || {
            let ergebnis = zyklus.laufen(TAKT, &takt_signal);
            takt_signal.store(false, Ordering::Relaxed);
            let _ = melder.send(ergebnis);
        })?;

    info!(adresse = %argumente.adresse, "Bedienung erreichbar");
    let bedienung = ha_api::bedienen(bedienwelt, horcher, Arc::clone(&weiterlaufen));

    // `bedienen` setzt das Signal beim Zurueckkehren selbst zurueck. Hier noch
    // einmal, damit die Zusage nicht daran haengt, dass die andere Seite sie
    // einhaelt.
    weiterlaufen.store(false, Ordering::Relaxed);

    Err(ende_abwarten(bedienung, &zyklus_ende, ABSCHALTFRIST).into())
}

/// Wartet auf das Ende des Buszyklus und beschreibt, warum der Betrieb endet.
///
/// **Mit Frist statt mit `join`.** Ein Zyklus, der im Bus haengt und nie
/// zurueckkehrt, wuerde ein `join` unbegrenzt aufhalten — der Prozess bliebe
/// stehen, obwohl er nichts mehr tut, und systemd startete ihn nicht neu.
/// Genau dieser Fall ist im Betrieb schon vorgekommen.
///
/// Nach der Frist endet der Prozess trotzdem. Das ist kein Aufgeben, sondern
/// die richtige Reihenfolge: ein Neustart durch systemd bringt die Anlage
/// zurueck, ein haengender Prozess nicht.
fn ende_abwarten(
    bedienung: Result<(), String>,
    zyklus_ende: &mpsc::Receiver<Result<(), LaufzeitFehler>>,
    frist: Duration,
) -> String {
    ende_beschreiben(bedienung, zyklus_ende.recv_timeout(frist), frist)
}

/// Beschreibt, warum der Betrieb geendet hat.
///
/// Liefert **immer** einen Fehler. Es gibt heute kein geordnetes Ende: das
/// Programm laeuft, bis es von aussen beendet wird. Jede Rueckkehr aus einer
/// der beiden Welten ist damit ein Fehler — auch dann, wenn keine der beiden
/// einen gemeldet hat, denn dann fehlt erst recht die Erklaerung.
fn ende_beschreiben(
    bedienung: Result<(), String>,
    zyklus: Result<Result<(), LaufzeitFehler>, RecvTimeoutError>,
    frist: Duration,
) -> String {
    let mut gruende = Vec::new();

    if let Err(grund) = bedienung {
        gruende.push(format!("Bedien-Welt: {grund}"));
    }

    match zyklus {
        // Angehalten, weil die Bedien-Welt gegangen ist — kein eigener Grund.
        Ok(Ok(())) => {}
        Ok(Err(fehler)) => gruende.push(format!("Buszyklus: {fehler}")),
        Err(RecvTimeoutError::Timeout) => gruende.push(format!(
            "der Buszyklus hat nach {frist:?} nicht auf das Abschaltsignal reagiert; \
             der Prozess endet trotzdem"
        )),
        // Der Thread ist gegangen, ohne etwas zu melden — er ist in Panik
        // geraten. Der Kanal ist dann die einzige Spur, die davon bleibt.
        Err(RecvTimeoutError::Disconnected) => {
            gruende.push(String::from("der Buszyklus ist abgestürzt"));
        }
    }

    if gruende.is_empty() {
        gruende.push(String::from(
            "beide Welten sind ohne Fehlermeldung zurückgekehrt",
        ));
    }

    gruende.join("; ")
}

/// Schreibt ins Journal, womit die Anlage in den Betrieb geht.
///
/// Der Grund fuer einen fehlenden Bus steht hier im Klartext und nicht nur im
/// Busband: wer spaeter nachsieht, warum die Anlage nach dem Stromausfall
/// zwanzig Sekunden brauchte, findet ihn nur hier.
fn anlauf_melden(anlauf: &anlauf::Anlauf) {
    if let Some(fehler) = &anlauf.fehler {
        // `warn` und nicht `error`: die Anlage laeuft, sie holt den Bus selbst,
        // und in den meisten Faellen steht sie eine Minute spaeter im Betrieb.
        // Ein `error` waere die Stufe, auf der jemand aufstehen und nachsehen
        // muss — hier muss er das nicht.
        warn!(
            grund = %fehler,
            kanaele_aus_datenbank = anlauf.fund.kanaele.len(),
            "Der Bus antwortet beim Start nicht. Die Anlage startet trotzdem: die Oberfläche \
             läuft, das Busband nennt den Grund, und der Bus wird selbsttätig geholt. \
             Der Bus-Abgleich entfällt, die Kanäle stammen aus dem zuletzt gespeicherten Scan."
        );
    } else {
        abgleich_melden(&anlauf.abgleich);
    }

    info!(datenpunkte = anlauf.zuordnung.anzahl(), "Betriebsbereit");
}

/// Meldet Abweichungen zwischen Konfiguration und Bus.
///
/// Fehlende oder unerwartete Klemmen werden **gemeldet, nicht stillschweigend
/// ignoriert** — hier beim Start und dauerhaft ueber `GET /api/bus/abgleich`.
fn abgleich_melden(abgleich: &Abgleich) {
    info!(
        befunde = abgleich.befunde.len(),
        "Bus-Abgleich: {}",
        abgleich.zusammenfassung()
    );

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

        // Ein schwerwiegender Befund kostet Funktion — ein Datenpunkt, der
        // nicht mehr schaltet. Der harmlose ist eine Beobachtung, die
        // dokumentiert gehoert, aber niemanden aus dem Bett holt.
        if befund.schwerwiegend() {
            warn!("Bus-Abgleich: {zeile}");
        } else {
            info!("Bus-Abgleich: {zeile}");
        }
    }

    if abgleich.beanstandet() {
        warn!(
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

#[cfg(test)]
mod tests {
    use super::*;

    use ha_kern::quelle::QuellenFehler;

    /// Kurze Frist, damit der Test nicht so lange dauert wie der Betriebsfall.
    const TESTFRIST: Duration = Duration::from_millis(100);

    /// Der Kanal, ueber den der Zyklus-Thread sein Ende meldet. Solange der
    /// Absender lebt und schweigt, steht er fuer einen Zyklus, der haengt.
    type Zyklusmeldung = (
        mpsc::Sender<Result<(), LaufzeitFehler>>,
        mpsc::Receiver<Result<(), LaufzeitFehler>>,
    );

    fn zyklus_der_schweigt() -> Zyklusmeldung {
        mpsc::channel()
    }

    /// Der Fall aus dem Betrieb: der Buszyklus haengt und kehrt nie zurueck.
    ///
    /// `join` haette hier unbegrenzt gewartet — der Prozess waere stehen
    /// geblieben, ohne noch etwas zu tun, und systemd haette ihn fuer gesund
    /// gehalten. Mit Frist endet er trotzdem, und die Meldung sagt warum.
    #[test]
    fn ein_haengender_zyklus_haelt_den_prozess_nicht_auf() {
        let (_absender_bleibt_am_leben, empfaenger) = zyklus_der_schweigt();
        let begonnen = std::time::Instant::now();

        let meldung = ende_abwarten(Ok(()), &empfaenger, TESTFRIST);

        assert!(
            begonnen.elapsed() < TESTFRIST * 10,
            "das Warten hat {:?} gedauert — die Frist greift nicht",
            begonnen.elapsed()
        );
        assert!(
            meldung.contains("nicht auf das Abschaltsignal reagiert"),
            "unerwartete Meldung: {meldung}"
        );
        assert!(
            meldung.contains("endet trotzdem"),
            "die Meldung muss sagen, dass der Prozess endet: {meldung}"
        );
    }

    /// Richtung eins: der Zyklus ist mit einem Fehler gegangen. Sein Grund muss
    /// in der Meldung stehen — sonst steht im Journal nur, dass etwas endete.
    #[test]
    fn ein_gestorbener_zyklus_nennt_seinen_grund() {
        let (absender, empfaenger) = zyklus_der_schweigt();
        absender
            .send(Err(LaufzeitFehler::Quelle(QuellenFehler::Zyklus(
                String::from("Rahmen verloren"),
            ))))
            .expect("Empfaenger lebt");

        let meldung = ende_abwarten(Ok(()), &empfaenger, TESTFRIST);

        assert!(meldung.contains("Buszyklus"), "unerwartet: {meldung}");
        assert!(meldung.contains("Rahmen verloren"), "unerwartet: {meldung}");
    }

    /// Richtung zwei: die Bedien-Welt kam nicht hoch, der Zyklus hat sich
    /// daraufhin sauber angehalten. Genannt wird der ausloesende Grund, nicht
    /// die Folge.
    #[test]
    fn eine_gescheiterte_bedien_welt_nennt_ihren_grund() {
        let (absender, empfaenger) = zyklus_der_schweigt();
        absender.send(Ok(())).expect("Empfaenger lebt");

        let meldung = ende_abwarten(
            Err(String::from("0.0.0.0:8080 nicht belegbar: Address in use")),
            &empfaenger,
            TESTFRIST,
        );

        assert!(meldung.contains("Bedien-Welt"), "unerwartet: {meldung}");
        assert!(meldung.contains("nicht belegbar"), "unerwartet: {meldung}");
        // Der Zyklus hat sich nur angehalten — das ist kein eigener Grund.
        assert!(!meldung.contains("Buszyklus"), "unerwartet: {meldung}");
    }

    /// Ein abgestuerzter Zyklus-Thread meldet nichts mehr. Dass der Kanal
    /// abbricht, ist dann die einzige Spur, die davon bleibt.
    #[test]
    fn ein_abgestuerzter_zyklus_wird_als_solcher_gemeldet() {
        let (absender, empfaenger) = zyklus_der_schweigt();
        drop(absender);

        let meldung = ende_abwarten(Ok(()), &empfaenger, TESTFRIST);

        assert!(meldung.contains("abgestürzt"), "unerwartet: {meldung}");
    }

    /// Auch ohne gemeldeten Fehler ist das Ende ein Fehler: es gibt kein
    /// geordnetes Ende, also fehlt dann erst recht die Erklaerung.
    #[test]
    fn ein_ende_ohne_fehler_ist_trotzdem_ein_fehler() {
        let (absender, empfaenger) = zyklus_der_schweigt();
        absender.send(Ok(())).expect("Empfaenger lebt");

        let meldung = ende_abwarten(Ok(()), &empfaenger, TESTFRIST);

        assert!(!meldung.is_empty());
        assert!(
            meldung.contains("ohne Fehlermeldung"),
            "unerwartet: {meldung}"
        );
    }
}
