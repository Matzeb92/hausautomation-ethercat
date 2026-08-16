//! Durchstich fuer den Rollladen: vom Fahrbefehl bis ins Prozessabbild.
//!
//! Was hier laeuft, ist die vollstaendige Kette — Befehlsqueue,
//! Sicherheitsschicht, Buszyklus, Klemme —, nur dass an der Stelle der Klemme
//! der Mock steht und dort ein simulierter Antrieb haengt.
//!
//! **Die Sicherheitsregeln selbst haben ihre Tests in `ha-sicherheit`.** Hier
//! wird das geprueft, was dort niemand sehen kann: dass die Verriegelung
//! tatsaechlich im **Prozessabbild** ankommt und nicht nur im Sollzustand. Der
//! Mock zaehlt jeden Takt mit, in dem beide Richtungen bestromt waren; im
//! Betrieb muss dieser Zaehler bei null bleiben.
//!
//! Gefahren wird ueber `Zyklus::schritt_um` mit einer gerechneten Gegenwart:
//! ein Rollladen faehrt zwanzig Sekunden, und kein Test soll zwanzig Sekunden
//! dauern.

mod gemeinsam;

use std::time::{Duration, Instant};

use ha_kern::befehl::{Befehl, Fahrt, Fahrtrichtung, Hoechstdauer};
use ha_kern::datenpunkt::{DatenpunktId, Wert};
use ha_kern::fahrpaar::{Fahrpaar, Fahrpaare};

use gemeinsam::{
    aufbauen_mit_antrieb, aufbauen_mit_antrieb_aus_der_datenbank, Anlage, ANDERER_AUSGANG,
    ANTRIEB_AB, ANTRIEB_AUF, AUSGANG, TAKT,
};

/// Eine volle Fahrt von Endlage zu Endlage.
const FAHRDAUER: Duration = Duration::from_secs(20);

/// Die Hoechstdauer je Fahrt. Ueber der echten Fahrdauer, wie es sein muss —
/// sie faengt einen haengenden Befehl ab, keinen langsamen Rollladen.
const ABSCHALTGRENZE: Duration = Duration::from_secs(30);

fn paar() -> Fahrpaare {
    Fahrpaare::neu(vec![Fahrpaar {
        auf: DatenpunktId::neu(AUSGANG),
        ab: DatenpunktId::neu(ANDERER_AUSGANG),
        abschaltgrenze: ABSCHALTGRENZE,
        fahrdauer: Some(FAHRDAUER),
    }])
}

/// Faehrt eine Anzahl Takte und gibt die neue Gegenwart zurueck.
///
/// Mock und Sicherheitsschicht bleiben damit in derselben Zeitrechnung: ein
/// Takt ist hier wie dort [`TAKT`].
fn takte(anlage: &mut Anlage, jetzt: Instant, anzahl: u32) -> Instant {
    let mut jetzt = jetzt;
    for _ in 0..anzahl {
        anlage.zyklus.schritt_um(jetzt).expect("der Bus steht");
        jetzt += TAKT;
    }
    jetzt
}

fn fahren(anlage: &Anlage, fahrt: Fahrt) {
    fahren_an(anlage, AUSGANG, fahrt);
}

/// Ein getasteter Fahrbefehl — der, den die Oberflaeche beim Gedrueckthalten
/// nachschickt.
fn tasten(anlage: &Anlage, fahrt: Fahrt) {
    senden(anlage, AUSGANG, fahrt, Hoechstdauer::Getastet);
}

/// `datenpunkt` benennt das Paar, nicht die Richtung — die steht in `fahrt`.
fn fahren_an(anlage: &Anlage, datenpunkt: &str, fahrt: Fahrt) {
    senden(anlage, datenpunkt, fahrt, Hoechstdauer::Voll);
}

fn senden(anlage: &Anlage, datenpunkt: &str, fahrt: Fahrt, dauer: Hoechstdauer) {
    anlage
        .absender
        .senden(Befehl::Fahren {
            datenpunkt: DatenpunktId::neu(datenpunkt),
            fahrt,
            dauer,
        })
        .expect("Zyklus lebt");
}

/// **Die Verriegelung gilt ab dem ersten Takt**, nicht erst ab der ersten
/// Umkonfiguration.
///
/// Hier wird nichts hinuntergeschickt: die Anlage baut ihre Fahrpaare beim
/// Anlauf aus der Datenbank, genau wie `main.rs`. Ohne das waere ein frisch
/// gestartetes System so lange unverriegelt, bis jemand zufaellig etwas
/// speichert — und niemand haette es bemerkt, weil danach alles stimmt.
#[test]
fn die_verriegelung_steht_schon_vor_dem_ersten_takt() {
    let (mut anlage, rollladen) = aufbauen_mit_antrieb_aus_der_datenbank(FAHRDAUER);
    let jetzt = Instant::now();

    // Kein `stand_senden_mit` — was gilt, kommt aus dem Anlauf.
    anlage
        .absender
        .senden(Befehl::Schalten {
            datenpunkt: DatenpunktId::neu(ANTRIEB_AB),
            wert: Wert::Digital(true),
        })
        .expect("Zyklus lebt");
    let jetzt = takte(&mut anlage, jetzt, 5);

    assert_eq!(anlage.zyklus.abgelehnte_befehle(), 1);
    assert_eq!(
        anlage.zyklus.abbild().lesen(&DatenpunktId::neu(ANTRIEB_AB)),
        Some(Wert::Digital(false)),
        "der Ausgang war nach dem Start noch ein gewöhnlicher Schaltausgang"
    );

    // Und gefahren wird er trotzdem — die Paare sind wirklich da.
    fahren_an(&anlage, ANTRIEB_AUF, Fahrt::Ab);
    takte(&mut anlage, jetzt, 200);
    assert!(rollladen.position_promille() > 0);
    assert_eq!(rollladen.verstoesse(), 0);
}

/// Der Alltagsfall: abwaerts fahren, mitten in der Fahrt umkehren, anhalten.
/// Der Rollladen bewegt sich wie erwartet — und beide Ausgaenge waren nie
/// zugleich bestromt.
#[test]
fn ein_rollladen_faehrt_und_kehrt_um_ohne_je_beide_ausgaenge_zu_bestromen() {
    let (mut anlage, rollladen) = aufbauen_mit_antrieb(FAHRDAUER);
    let jetzt = Instant::now();
    anlage.stand_senden_mit(paar());
    let jetzt = takte(&mut anlage, jetzt, 1);

    // Halbe Fahrt abwaerts: 10 s bei 5 ms Takt.
    fahren(&anlage, Fahrt::Ab);
    let jetzt = takte(&mut anlage, jetzt, 2000);
    assert!(
        (480..=520).contains(&rollladen.position_promille()),
        "der Rollladen steht bei {} Promille",
        rollladen.position_promille()
    );

    // Umkehren. In der Umschaltpause bewegt sich nichts.
    fahren(&anlage, Fahrt::Auf);
    let stand_bei_umkehr = rollladen.position_promille();
    let jetzt = takte(&mut anlage, jetzt, 99);
    assert_eq!(
        rollladen.position_promille(),
        stand_bei_umkehr,
        "der Antrieb ist waehrend der Umschaltpause gelaufen"
    );

    // Nach der Pause geht es aufwaerts.
    let jetzt = takte(&mut anlage, jetzt, 1000);
    assert!(
        rollladen.position_promille() < stand_bei_umkehr,
        "nach der Umschaltpause muss er aufwaerts fahren"
    );

    // Anhalten steht still.
    fahren(&anlage, Fahrt::Halt);
    let jetzt = takte(&mut anlage, jetzt, 2);
    let gehalten = rollladen.position_promille();
    takte(&mut anlage, jetzt, 500);
    assert_eq!(rollladen.position_promille(), gehalten);

    assert_eq!(
        rollladen.verstoesse(),
        0,
        "beide Richtungen waren im selben Takt bestromt"
    );
}

/// Die Abschaltgrenze wirkt im Prozessabbild, ohne dass jemand sie
/// ausloest: der Zyklus schreibt in jedem Takt den Sollwert, und irgendwann ist
/// das eine Null.
#[test]
fn die_abschaltgrenze_erreicht_die_klemme() {
    let (mut anlage, rollladen) = aufbauen_mit_antrieb(FAHRDAUER);
    let jetzt = Instant::now();
    anlage.stand_senden_mit(paar());
    let jetzt = takte(&mut anlage, jetzt, 1);

    // Ein Fahrbefehl, den niemand zuruecknimmt.
    fahren(&anlage, Fahrt::Ab);

    // Bis kurz vor die Hoechstdauer: der Ausgang steht an.
    let takte_bis_grenze = (ABSCHALTGRENZE.as_millis() / TAKT.as_millis()) as u32;
    let jetzt = takte(&mut anlage, jetzt, takte_bis_grenze - 1);
    assert_eq!(
        anlage
            .zyklus
            .abbild()
            .lesen(&DatenpunktId::neu(ANDERER_AUSGANG)),
        Some(Wert::Digital(true))
    );

    // Und darueber hinaus: aus, ohne dass irgendetwas ausgeloest haette.
    let jetzt = takte(&mut anlage, jetzt, 2);
    assert_eq!(
        anlage
            .zyklus
            .abbild()
            .lesen(&DatenpunktId::neu(ANDERER_AUSGANG)),
        Some(Wert::Digital(false)),
        "der Ausgang bleibt ueber die Hoechstdauer hinaus bestromt"
    );

    // Der Rollladen steht laengst unten und ist dort geblieben.
    assert_eq!(rollladen.position_promille(), 1000);
    let unten = rollladen.position_promille();
    takte(&mut anlage, jetzt, 1000);
    assert_eq!(rollladen.position_promille(), unten);
    assert_eq!(rollladen.verstoesse(), 0);
}

/// Nach der Abschaltgrenze faehrt **dieselbe** Richtung wieder an.
///
/// Der Fall aus dem Betrieb: die Hoechstdauer hat abgeschaltet, der Bediener
/// drueckt noch einmal „Ab". Faehrt dann nichts an, wartet das Panel auf eine
/// Rueckmeldung, die nie kommt, und meldet nach 1,5 s eine Stoerung — die
/// Anlage sieht defekt aus, obwohl sie nur nicht losgefahren ist.
///
/// Geprueft wird am **Prozessabbild** und nicht an der Position: der Rollladen
/// steht nach der ersten Fahrt unten und kann sich gar nicht mehr bewegen.
/// Bestromt werden muss der Ausgang trotzdem.
#[test]
fn nach_der_abschaltgrenze_faehrt_dieselbe_richtung_wieder_an() {
    let (mut anlage, rollladen) = aufbauen_mit_antrieb(FAHRDAUER);
    let jetzt = Instant::now();
    anlage.stand_senden_mit(paar());
    let jetzt = takte(&mut anlage, jetzt, 1);

    fahren(&anlage, Fahrt::Ab);
    let takte_bis_grenze = (ABSCHALTGRENZE.as_millis() / TAKT.as_millis()) as u32;
    let jetzt = takte(&mut anlage, jetzt, takte_bis_grenze + 1);
    assert_eq!(
        anlage
            .zyklus
            .abbild()
            .lesen(&DatenpunktId::neu(ANDERER_AUSGANG)),
        Some(Wert::Digital(false)),
        "die Abschaltgrenze hat nicht abgeschaltet"
    );

    // Der Bediener drueckt noch einmal dieselbe Richtung.
    fahren(&anlage, Fahrt::Ab);
    let jetzt = takte(&mut anlage, jetzt, 2);
    assert_eq!(
        anlage
            .zyklus
            .abbild()
            .lesen(&DatenpunktId::neu(ANDERER_AUSGANG)),
        Some(Wert::Digital(true)),
        "der zweite Druck auf dieselbe Richtung ist ins Leere gelaufen"
    );

    // Und die Fahrt laeuft wieder eine volle Hoechstdauer, nicht den Rest der
    // alten.
    let jetzt = takte(&mut anlage, jetzt, takte_bis_grenze - 10);
    assert_eq!(
        anlage
            .zyklus
            .abbild()
            .lesen(&DatenpunktId::neu(ANDERER_AUSGANG)),
        Some(Wert::Digital(true)),
        "die Abschaltgrenze hat nicht von vorn angefangen"
    );

    takte(&mut anlage, jetzt, 20);
    assert_eq!(
        anlage
            .zyklus
            .abbild()
            .lesen(&DatenpunktId::neu(ANDERER_AUSGANG)),
        Some(Wert::Digital(false))
    );
    assert_eq!(rollladen.verstoesse(), 0);
}

/// Das Totmannprinzip im **Prozessabbild**: bleibt der Nachschub aus, wird der
/// Ausgang stromlos und der Rollladen steht.
///
/// Der Unterschied zum Test in `ha-sicherheit`: dort steht die Frist im
/// Sollzustand. Hier faehrt ein simulierter Antrieb daran, und geprueft wird,
/// dass er wirklich anhaelt — eine Frist, die den Sollwert aendert, aber nie
/// zur Klemme kommt, waere keine.
#[test]
fn ohne_nachschub_haelt_der_antrieb_von_selbst_an() {
    let (mut anlage, rollladen) = aufbauen_mit_antrieb(FAHRDAUER);
    let jetzt = Instant::now();
    anlage.stand_senden_mit(paar());
    let jetzt = takte(&mut anlage, jetzt, 1);

    // Der Finger liegt: alle 200 ms ein getasteter Befehl, insgesamt 2 s.
    let takte_je_nachschub = (200 / TAKT.as_millis()) as u32;
    let mut jetzt = jetzt;
    for _ in 0..10 {
        tasten(&anlage, Fahrt::Ab);
        jetzt = takte(&mut anlage, jetzt, takte_je_nachschub);
    }
    let unterwegs = rollladen.position_promille();
    assert!(
        unterwegs > 0,
        "in zwei Sekunden Gedrückthalten hat sich nichts bewegt"
    );

    // Der Finger geht — und mit ihm der Nachschub. Nach der Totmannfrist ist
    // der Ausgang stromlos.
    let jetzt = takte(&mut anlage, jetzt, (300 / TAKT.as_millis()) as u32 + 2);
    assert_eq!(
        anlage
            .zyklus
            .abbild()
            .lesen(&DatenpunktId::neu(ANDERER_AUSGANG)),
        Some(Wert::Digital(false)),
        "der Ausgang blieb ohne Nachschub bestromt"
    );

    // Und er bleibt stehen. Nicht „faehrt langsamer weiter" — steht.
    let gehalten = rollladen.position_promille();
    takte(&mut anlage, jetzt, 2000);
    assert_eq!(
        rollladen.position_promille(),
        gehalten,
        "der Rollladen ist nach dem Loslassen weitergefahren"
    );
    assert_eq!(rollladen.verstoesse(), 0);
}

/// Ein Fahrausgang laesst sich nicht schalten — und der abgelehnte Befehl
/// beendet weder den Takt noch den Prozess.
///
/// Bis Phase 1 konnte die Sicherheitsschicht nichts ablehnen, und der Fehler
/// ging nach oben, was den Dienst beendet haette. Ein Bedienfehler darf die
/// Anlage nicht abschalten.
#[test]
fn ein_abgelehnter_befehl_haelt_die_anlage_nicht_an() {
    let (mut anlage, rollladen) = aufbauen_mit_antrieb(FAHRDAUER);
    let jetzt = Instant::now();
    anlage.stand_senden_mit(paar());
    let jetzt = takte(&mut anlage, jetzt, 1);

    anlage
        .absender
        .senden(Befehl::Schalten {
            datenpunkt: DatenpunktId::neu(ANDERER_AUSGANG),
            wert: Wert::Digital(true),
        })
        .expect("Zyklus lebt");

    let jetzt = takte(&mut anlage, jetzt, 10);
    assert_eq!(anlage.zyklus.abgelehnte_befehle(), 1);
    assert_eq!(
        anlage
            .zyklus
            .abbild()
            .lesen(&DatenpunktId::neu(ANDERER_AUSGANG)),
        Some(Wert::Digital(false)),
        "ein Schaltbefehl ist an der Verriegelung vorbei zur Klemme gekommen"
    );
    assert_eq!(rollladen.position_promille(), 0);

    // Und der Rollladen faehrt danach ganz normal.
    fahren(&anlage, Fahrt::Ab);
    takte(&mut anlage, jetzt, 200);
    assert!(rollladen.position_promille() > 0);
    assert_eq!(rollladen.verstoesse(), 0);
}

/// Eine Umkonfiguration haelt den Antrieb an, mitten in der Fahrt.
///
/// Was der Nutzer beim Speichern tat, war Konfigurieren und nicht Bedienen —
/// dieselbe Zusage wie bei den Verknuepfungen, die nie ein Licht schalten.
///
/// Der Fall der **Busstoerung** steht nicht hier, sondern in `ha-sicherheit`:
/// zurueckholen laesst der Bus sich nur ueber `Zyklus::laufen`, und das misst
/// echte Zeit. Ein Test, der eine zwanzig Sekunden lange Fahrt in echter Zeit
/// abwartet, prueft am Ende die Geduld und nicht die Regel.
#[test]
fn eine_umkonfiguration_haelt_den_antrieb_an() {
    let (mut anlage, rollladen) = aufbauen_mit_antrieb(FAHRDAUER);
    let jetzt = Instant::now();
    anlage.stand_senden_mit(paar());
    let jetzt = takte(&mut anlage, jetzt, 1);

    fahren(&anlage, Fahrt::Ab);
    let jetzt = takte(&mut anlage, jetzt, 400);
    let unterwegs = rollladen.position_promille();
    assert!(unterwegs > 0);

    // Jemand speichert die Konfiguration, waehrend der Rollladen faehrt.
    anlage.stand_senden_mit(paar());
    let jetzt = takte(&mut anlage, jetzt, 2);
    let nach_dem_speichern = rollladen.position_promille();

    takte(&mut anlage, jetzt, 1000);
    assert_eq!(
        rollladen.position_promille(),
        nach_dem_speichern,
        "das Speichern der Konfiguration hat den Rollladen weiterfahren lassen"
    );
    assert_eq!(rollladen.verstoesse(), 0);
}

// ----- Position und Fahrziel -----------------------------------------------

/// **Sicherheitsregel 4 im Durchstich:** nach dem Start ist die Position
/// unbekannt, und eine Endlagenfahrt stellt sie her.
///
/// Der simulierte Antrieb faehrt dabei wirklich — geprueft wird gegen seine
/// tatsaechliche Lage, nicht nur gegen die Rechnung. Eine Schaetzung, die zwar
/// in sich stimmt, aber nicht zum Behang passt, waere wertlos.
#[test]
fn eine_endlagenfahrt_stellt_die_position_her() {
    let (mut anlage, rollladen) = aufbauen_mit_antrieb(FAHRDAUER);
    let jetzt = Instant::now();
    anlage.stand_senden_mit(paar());
    let jetzt = takte(&mut anlage, jetzt, 1);

    assert_eq!(
        anlage.zyklus.position(0),
        None,
        "nach dem Start darf es keine Position geben"
    );

    // Eine halbe Fahrt macht daraus noch nichts: aus einer unbekannten Lage
    // heraus ist auch die halbe Strecke unbekannt.
    let halb = (FAHRDAUER.as_millis() / 2 / TAKT.as_millis()) as u32;
    fahren(&anlage, Fahrt::Ab);
    let jetzt = takte(&mut anlage, jetzt, halb);
    assert_eq!(anlage.zyklus.position(0), None);

    // Die Endlagenfahrt mit Zuschlag referenziert.
    let voll = (FAHRDAUER.as_millis() * 11 / 10 / TAKT.as_millis()) as u32;
    fahren(&anlage, Fahrt::Ab);
    let jetzt = takte(&mut anlage, jetzt, voll + 2);
    assert_eq!(anlage.zyklus.position(0), Some(1000));
    assert_eq!(
        rollladen.position_promille(),
        1000,
        "die Schätzung sagt unten, der Behang steht woanders"
    );

    // Und wieder hinauf.
    fahren(&anlage, Fahrt::Auf);
    let jetzt = takte(&mut anlage, jetzt, voll + 200);
    assert_eq!(anlage.zyklus.position(0), Some(0));
    assert_eq!(rollladen.position_promille(), 0);

    // Ab jetzt wird gerechnet, und die Rechnung trifft den Behang.
    fahren(&anlage, Fahrt::Ab);
    takte(&mut anlage, jetzt, halb);
    let geschaetzt = anlage.zyklus.position(0).expect("bekannt");
    let wirklich = rollladen.position_promille();
    assert!(
        u32::from(geschaetzt).abs_diff(wirklich) <= 20,
        "Schätzung {geschaetzt}, Behang {wirklich}"
    );
    assert_eq!(rollladen.verstoesse(), 0);
}

/// **Der Stopp am Ziel erreicht die Klemme.**
///
/// Der Haltbefehl entsteht in der Positionsschaetzung, geht durch dieselbe
/// Befehlsqueue wie jeder Tastendruck und von dort durch die
/// Sicherheitsschicht. Geprueft wird deshalb hier und nicht in `ha-kern`: dass
/// gerechnet wird, sagt noch nicht, dass der Ausgang abfaellt.
#[test]
fn eine_zielfahrt_haelt_am_ziel_an() {
    let (mut anlage, rollladen) = aufbauen_mit_antrieb(FAHRDAUER);
    let jetzt = Instant::now();
    anlage.stand_senden_mit(paar());
    let jetzt = takte(&mut anlage, jetzt, 1);

    // Erst referenzieren — ohne Position gibt es kein Ziel.
    let voll = (FAHRDAUER.as_millis() * 11 / 10 / TAKT.as_millis()) as u32;
    fahren(&anlage, Fahrt::Auf);
    let jetzt = takte(&mut anlage, jetzt, voll + 2);
    assert_eq!(anlage.zyklus.position(0), Some(0));

    anlage
        .absender
        .senden(Befehl::FahrenNach {
            datenpunkt: DatenpunktId::neu(AUSGANG),
            ziel: 500,
        })
        .expect("Zyklus lebt");

    // Genug Takte fuer die halbe Fahrt und den Halt.
    let jetzt = takte(
        &mut anlage,
        jetzt,
        (FAHRDAUER.as_millis() / TAKT.as_millis()) as u32,
    );

    assert_eq!(
        anlage
            .zyklus
            .abbild()
            .lesen(&DatenpunktId::neu(ANDERER_AUSGANG)),
        Some(Wert::Digital(false)),
        "der Ausgang ist am Ziel nicht abgefallen"
    );
    let stand = rollladen.position_promille();
    assert!(
        (470..=530).contains(&stand),
        "der Rollladen steht bei {stand} statt bei 500"
    );

    // Und er bleibt stehen.
    takte(&mut anlage, jetzt, 2000);
    assert_eq!(rollladen.position_promille(), stand);
    assert_eq!(rollladen.verstoesse(), 0);
}

/// Ohne bekannte Position gibt es keine Richtung zum Ziel. Der Befehl wird
/// abgewiesen und gezaehlt — es faehrt nichts in eine geratene Richtung.
#[test]
fn ohne_position_wird_ein_fahrziel_abgewiesen() {
    let (mut anlage, rollladen) = aufbauen_mit_antrieb(FAHRDAUER);
    let jetzt = Instant::now();
    anlage.stand_senden_mit(paar());
    let jetzt = takte(&mut anlage, jetzt, 1);

    let vorher = anlage.zyklus.abgelehnte_befehle();
    anlage
        .absender
        .senden(Befehl::FahrenNach {
            datenpunkt: DatenpunktId::neu(AUSGANG),
            ziel: 500,
        })
        .expect("Zyklus lebt");
    takte(&mut anlage, jetzt, 200);

    assert_eq!(anlage.zyklus.abgelehnte_befehle(), vorher + 1);
    assert_eq!(
        rollladen.position_promille(),
        0,
        "es ist in eine geratene Richtung gefahren"
    );
    assert_eq!(rollladen.verstoesse(), 0);
}

/// **Der gemeldete Fehler:** wer haltend bedient, referenziert nie.
///
/// Der Bediener legt den Finger auf „Ab" und laesst ihn liegen, bis der
/// Behang unten steht — genau so, wie man einen Rollladen bedient, den man
/// sieht. Danach muesste die Position bekannt sein: der Antrieb steht in der
/// Endlage, und dass er dort steht, hat der Bediener mit eigenen Augen
/// geprueft.
///
/// Heute bleibt sie unbekannt. Die Selbstreferenzierung verlangt Fahrdauer
/// **plus Zuschlag** an ununterbrochenem Strom, und die letzten zehn Prozent
/// davon faehrt niemand freiwillig: da bewegt sich nichts mehr, und der Finger
/// geht hoch.
#[test]
fn ein_gehaltener_fahrbefehl_bis_in_die_endlage_referenziert() {
    let (mut anlage, rollladen) = aufbauen_mit_antrieb(FAHRDAUER);
    let jetzt = Instant::now();
    anlage.stand_senden_mit(paar());
    let mut jetzt = takte(&mut anlage, jetzt, 1);

    // Der Finger liegt und schickt alle 200 ms nach — bis der Behang unten
    // ankommt. Dort hoert die Bewegung auf, und genau dort geht der Finger.
    let takte_je_nachschub = (200 / TAKT.as_millis()) as u32;
    for _ in 0..200 {
        tasten(&anlage, Fahrt::Ab);
        jetzt = takte(&mut anlage, jetzt, takte_je_nachschub);
        if rollladen.position_promille() >= 1000 {
            break;
        }
    }
    assert_eq!(
        rollladen.position_promille(),
        1000,
        "der Behang ist im Gedrückthalten nicht bis unten gekommen"
    );

    // Finger hoch, der Antrieb steht.
    fahren(&anlage, Fahrt::Halt);
    takte(&mut anlage, jetzt, 4);

    assert_eq!(
        anlage.zyklus.position(0),
        Some(1000),
        "der Behang steht sichtbar unten, die Position gilt trotzdem als unbekannt"
    );
    assert_eq!(rollladen.verstoesse(), 0);
}

/// **Die Grundlage der Kalibrierung im Durchstich:** was die Oberflaeche als
/// bestromte Zeit sieht, ist die Zeit, die der Behang wirklich gefahren ist.
///
/// Nachgestellt wird der gefuehrte Ablauf: ganz ab fahren, beim beobachteten
/// Stillstand anhalten, ganz auf fahren, wieder anhalten. Die Differenz der
/// Zaehler muss die Fahrdauer des simulierten Antriebs treffen — sonst traegt
/// die Messung eine Zahl ein, die zu nichts passt.
#[test]
fn die_bestromte_zeit_misst_die_fahrdauer_des_antriebs() {
    // Der Antrieb faehrt 20 s, die Anlage weiss davon nichts: genau die Lage,
    // in der gemessen wird.
    let (mut anlage, rollladen) = aufbauen_mit_antrieb(FAHRDAUER);
    let jetzt = Instant::now();
    anlage.stand_senden_mit(Fahrpaare::neu(vec![Fahrpaar {
        auf: DatenpunktId::neu(AUSGANG),
        ab: DatenpunktId::neu(ANDERER_AUSGANG),
        abschaltgrenze: ABSCHALTGRENZE,
        fahrdauer: None,
    }]));
    let mut jetzt = takte(&mut anlage, jetzt, 1);

    // Ohne Fahrdauer gibt es keine Position — und trotzdem eine Messung.
    assert_eq!(anlage.zyklus.position(0), None);

    for (fahrt, richtung, ende) in [
        (Fahrt::Ab, Fahrtrichtung::Ab, 1000),
        (Fahrt::Auf, Fahrtrichtung::Auf, 0),
    ] {
        let vorher = anlage.zyklus.bestromt(0, richtung);
        fahren(&anlage, fahrt);
        // Der Bediener sieht hin und drueckt, sobald der Behang steht.
        for _ in 0..1000 {
            jetzt = takte(&mut anlage, jetzt, 10);
            if rollladen.position_promille() == ende {
                break;
            }
        }
        assert_eq!(rollladen.position_promille(), ende);
        let gemessen = anlage.zyklus.bestromt(0, richtung) - vorher;
        fahren(&anlage, Fahrt::Halt);
        jetzt = takte(&mut anlage, jetzt, 2);

        // Der Messfehler ist die Reaktionszeit — hier zehn Takte, weil nur
        // alle zehn hingesehen wird. Er zeigt immer nach oben: gedrueckt wird
        // **nach** dem Stillstand.
        assert!(
            gemessen >= FAHRDAUER && gemessen < FAHRDAUER + Duration::from_millis(200),
            "{richtung:?} gemessen: {gemessen:?}, gefahren: {FAHRDAUER:?}"
        );
    }

    assert_eq!(rollladen.verstoesse(), 0);
}

/// **Ein Schwung Befehle in einem Takt kommt sauber an — der Gruppenfall.**
///
/// Eine Gruppenbedienung ist ein Befehl je Gerät in derselben Queue. Der Zyklus
/// leert sie in **einem** Takt (`while let Some`), also treffen alle Befehle
/// einer Gruppe im selben 5-ms-Fenster ein und wirken vor demselben Schreiben
/// ins Prozessabbild. Genau das wird hier nachgestellt — und zwar im
/// schlimmsten Fall, den eine Gruppe erzeugen könnte: zwei **gegenläufige**
/// Befehle auf denselben Antrieb, ohne einen Takt dazwischen.
///
/// Zwei Zusagen hängen daran. Es gilt der letzte Befehl, und zwar in der
/// Reihenfolge der Queue — nicht ein Gemisch aus beiden. Und im Prozessabbild
/// ist trotzdem nie mehr als eine Richtung bestromt: verriegelt wird nicht
/// durch eine Prüfung, sondern durch den Typ, der je Paar **eine** befohlene
/// Richtung führt.
///
/// Was die Gruppe darüber hinaus tut, entsteht gar nicht erst: derselbe Antrieb
/// kann kein zweites Mal in derselben Gruppe stehen, dafür sorgt der
/// Primärschlüssel von `gruppe_geraet`.
#[test]
fn mehrere_befehle_im_selben_takt_bestromen_nie_beide_richtungen() {
    let (mut anlage, rollladen) = aufbauen_mit_antrieb(FAHRDAUER);
    let jetzt = Instant::now();
    anlage.stand_senden_mit(paar());
    let jetzt = takte(&mut anlage, jetzt, 1);

    // Erst ein Stück abwärts, damit „auf" danach überhaupt fahren kann.
    fahren(&anlage, Fahrt::Ab);
    let jetzt = takte(&mut anlage, jetzt, 2000);
    let vor_dem_schwung = rollladen.position_promille();

    // Der Schwung: beide Richtungen und ein Halt, alles vor demselben Takt.
    fahren(&anlage, Fahrt::Halt);
    fahren(&anlage, Fahrt::Ab);
    fahren(&anlage, Fahrt::Auf);
    let jetzt = takte(&mut anlage, jetzt, 1);

    // Der letzte gilt: nach der Umschaltpause geht es aufwärts und nicht
    // abwärts. Die Pause selbst steht dazwischen, weil zuvor „ab" bestromt war.
    let jetzt = takte(&mut anlage, jetzt, 100);
    let jetzt = takte(&mut anlage, jetzt, 1000);
    assert!(
        rollladen.position_promille() < vor_dem_schwung,
        "der letzte Befehl der Queue muss gelten — der Rollladen steht bei {} statt unter {}",
        rollladen.position_promille(),
        vor_dem_schwung
    );

    fahren(&anlage, Fahrt::Halt);
    takte(&mut anlage, jetzt, 2);

    assert_eq!(
        rollladen.verstoesse(),
        0,
        "beide Richtungen waren im selben Takt bestromt"
    );
}
