//! Durchstich fuer den Wandtaster am Rollladen: von der Flanke bis ins
//! Prozessabbild.
//!
//! Die vollstaendige Kette, nur mit dem Mock an der Stelle der Klemme: der
//! Eingang meldet einen Tastendruck, der Zyklus wertet die Verknuepfung aus,
//! der entstehende Fahrbefehl geht durch die **Befehlsqueue** und von dort
//! durch die Sicherheitsschicht auf die beiden Ausgaenge.
//!
//! **Der Gestenautomat selbst hat seine Tests in `ha-kern`.** Hier wird
//! geprueft, was dort niemand sehen kann: dass wirklich ein Antrieb faehrt,
//! dass die Auskunft „faehrt gerade" aus der Sicherheitsschicht ankommt — und
//! dass die Richtungsverriegelung dabei haelt. Der Mock zaehlt jeden Takt mit,
//! in dem beide Richtungen bestromt waren; dieser Zaehler muss null bleiben.
//!
//! Ein Befehl aus der Auswertung wird erst im **naechsten** Takt angewendet:
//! eine Verknuepfung ist eine Befehlsquelle und kein zweiter Weg an der
//! Sicherheitsschicht vorbei. Die Tests fahren deshalb immer mindestens zwei
//! Takte, bevor sie hinsehen.

mod gemeinsam;

use std::time::{Duration, Instant};

use ha_kern::befehl::Fahrtrichtung;
use ha_kern::datenpunkt::{DatenpunktId, Kanaladresse, Wert};

use gemeinsam::{aufbauen_mit_kalibrierten_wandtastern, aufbauen_nach_neustart};
use gemeinsam::{
    aufbauen_mit_wandtastern, Anlage, ANTRIEB_AB, ANTRIEB_AUF, EINGANG, TAKT, ZWEITER_EINGANG,
};

/// Die Werte einer echten Anlage — Fahrdauer gemessen, Abschaltgrenze darueber.
const FAHRDAUER: Duration = Duration::from_millis(12_510);
const ABSCHALTGRENZE: Duration = Duration::from_millis(15_000);

/// Die geschaetzte Position, so wie die Bedien-Welt sie sieht. `None` heisst
/// unbekannt — und genau das steht in der Oberflaeche, wenn der Schieber
/// gesperrt bleibt.
fn position(anlage: &Anlage) -> Option<u16> {
    anlage
        .verteiler
        .lesen()
        .antrieb_von(&DatenpunktId::neu(ANTRIEB_AUF))
        .and_then(|stand| stand.position())
}

fn takte(anlage: &mut Anlage, jetzt: Instant, anzahl: u32) -> Instant {
    let mut jetzt = jetzt;
    for _ in 0..anzahl {
        anlage.zyklus.schritt_um(jetzt).expect("der Bus steht");
        jetzt += TAKT;
    }
    jetzt
}

/// Wie viele Takte auf `dauer` gehen.
fn in_takten(dauer: Duration) -> u32 {
    (dauer.as_micros() / TAKT.as_micros()) as u32
}

/// Die Taste druecken oder loslassen — so, wie es die Klemme meldet.
fn taste(anlage: &Anlage, kanal: &str, gedrueckt: bool) {
    anlage
        .geber
        .setzen(&Kanaladresse::neu(kanal), Wert::Digital(gedrueckt))
        .expect("der Kanal gehoert zur Beispielbestueckung");
}

/// Was gerade wirklich bestromt ist: (auf, ab).
fn ausgaenge(anlage: &Anlage) -> (bool, bool) {
    let stand = anlage.verteiler.lesen();
    let lesen = |name: &str| stand.lesen(&DatenpunktId::neu(name)) == Some(Wert::Digital(true));
    (lesen(ANTRIEB_AUF), lesen(ANTRIEB_AB))
}

/// Kurzes Antippen faehrt bis in die Endlage — auch nachdem der Finger laengst
/// weg ist.
///
/// Beim Druecken geht nur der getastete Befehl; ohne das Loslassen stuende der
/// Antrieb nach 300 ms. Dass er weiterfaehrt, ist der Beweis, dass die fallende
/// Flanke als Tipper gedeutet und der durchfahrende Befehl nachgeschickt wurde.
#[test]
fn ein_tipper_an_der_wand_faehrt_bis_zur_endlage() {
    let (mut anlage, beobachter) = aufbauen_mit_wandtastern(FAHRDAUER);
    let mut jetzt = takte(&mut anlage, Instant::now(), 2);

    taste(&anlage, ZWEITER_EINGANG, true);
    jetzt = takte(&mut anlage, jetzt, 2);
    assert_eq!(
        ausgaenge(&anlage),
        (false, true),
        "der Druck haette den Antrieb anlaufen lassen muessen"
    );

    // Innerhalb der Antippgrenze wieder los.
    jetzt = takte(&mut anlage, jetzt, in_takten(Duration::from_millis(100)));
    taste(&anlage, ZWEITER_EINGANG, false);
    jetzt = takte(&mut anlage, jetzt, 2);

    // Weit ueber die Totmannfrist hinaus: ein getasteter Befehl waere hier
    // laengst abgelaufen.
    jetzt = takte(&mut anlage, jetzt, in_takten(Duration::from_secs(2)));
    assert_eq!(
        ausgaenge(&anlage),
        (false, true),
        "der Tipper haette bis zur Endlage durchfahren muessen"
    );

    // Und er kommt auch dort an.
    takte(&mut anlage, jetzt, in_takten(FAHRDAUER));
    assert_eq!(beobachter.position_promille(), 1000);
    assert_eq!(beobachter.verstoesse(), 0);
}

/// Gedrueckthalten faehrt, solange gehalten wird — und **nur** solange.
///
/// Das Aufhoeren ist dabei die Sicherheitsfunktion: der Nachschub haelt die
/// Fahrt am Leben, sein Ausbleiben beendet sie.
#[test]
fn gedrueckthalten_faehrt_nur_solange_gehalten_wird() {
    let (mut anlage, beobachter) = aufbauen_mit_wandtastern(FAHRDAUER);
    let mut jetzt = takte(&mut anlage, Instant::now(), 2);

    taste(&anlage, ZWEITER_EINGANG, true);
    jetzt = takte(&mut anlage, jetzt, 2);

    // Zwei Sekunden halten — der Nachschub traegt ueber jede Totmannfrist.
    jetzt = takte(&mut anlage, jetzt, in_takten(Duration::from_secs(2)));
    assert_eq!(ausgaenge(&anlage), (false, true), "der Nachschub blieb aus");
    let unterwegs = beobachter.position_promille();
    assert!(unterwegs > 0 && unterwegs < 1000, "steht bei {unterwegs}");

    // Ueber der Antippgrenze losgelassen: ein Halt, keine volle Fahrt.
    taste(&anlage, ZWEITER_EINGANG, false);
    jetzt = takte(&mut anlage, jetzt, 2);
    assert_eq!(ausgaenge(&anlage), (false, false));

    // Und er bleibt stehen, wo er war.
    takte(&mut anlage, jetzt, in_takten(Duration::from_secs(2)));
    assert_eq!(beobachter.position_promille(), unterwegs);
    assert_eq!(beobachter.verstoesse(), 0);
}

/// Zweigeteilte Taster haben keine Stop-Taste: waehrend der Fahrt haelt jede
/// der beiden Tasten an.
///
/// Hier faehrt der Antrieb wegen der einen Taste und wird von der **anderen**
/// gestoppt — das ist zugleich die Probe darauf, dass die Auskunft „faehrt
/// gerade" wirklich aus der Sicherheitsschicht kommt und nicht aus der Geste
/// des Tasters, der gedrueckt wurde.
#[test]
fn die_andere_taste_stoppt_die_fahrt() {
    let (mut anlage, beobachter) = aufbauen_mit_wandtastern(FAHRDAUER);
    let mut jetzt = takte(&mut anlage, Instant::now(), 2);

    // Antippen: faehrt ab, bis zur Endlage.
    taste(&anlage, ZWEITER_EINGANG, true);
    jetzt = takte(&mut anlage, jetzt, 2);
    taste(&anlage, ZWEITER_EINGANG, false);
    jetzt = takte(&mut anlage, jetzt, 2);
    jetzt = takte(&mut anlage, jetzt, in_takten(Duration::from_secs(3)));
    assert_eq!(ausgaenge(&anlage), (false, true));

    // Jetzt die Auf-Taste antippen. Sie faehrt nicht auf — sie stoppt.
    taste(&anlage, EINGANG, true);
    jetzt = takte(&mut anlage, jetzt, 3);
    assert_eq!(
        ausgaenge(&anlage),
        (false, false),
        "die Gegentaste haette anhalten muessen, statt umzukehren"
    );
    let angehalten = beobachter.position_promille();

    // Weiter halten faehrt nicht an: der Druck war ein Halt und ist erledigt.
    jetzt = takte(&mut anlage, jetzt, in_takten(Duration::from_secs(1)));
    assert_eq!(ausgaenge(&anlage), (false, false));

    // Auch das Loslassen erzeugt nichts mehr.
    taste(&anlage, EINGANG, false);
    jetzt = takte(&mut anlage, jetzt, in_takten(Duration::from_secs(1)));
    assert_eq!(ausgaenge(&anlage), (false, false));
    assert_eq!(beobachter.position_promille(), angehalten);

    // Der naechste Druck faehrt wieder — und zwar auf.
    taste(&anlage, EINGANG, true);
    takte(&mut anlage, jetzt, 3);
    assert_eq!(ausgaenge(&anlage), (true, false));
    assert_eq!(beobachter.verstoesse(), 0);
}

/// Beide Tasten zugleich gedrueckt: die Verriegelung haelt, im Prozessabbild.
///
/// Der Fall, der nie passieren darf, und der einzige Ort, an dem er sich
/// nachweisen laesst — der Mock zaehlt jeden Takt mit, in dem beide Richtungen
/// Strom fuehrten.
#[test]
fn zwei_tasten_zugleich_bestromen_nie_beide_richtungen() {
    let (mut anlage, beobachter) = aufbauen_mit_wandtastern(FAHRDAUER);
    let mut jetzt = takte(&mut anlage, Instant::now(), 2);

    for _ in 0..5 {
        taste(&anlage, EINGANG, true);
        taste(&anlage, ZWEITER_EINGANG, true);
        jetzt = takte(&mut anlage, jetzt, in_takten(Duration::from_millis(400)));

        let (auf, ab) = ausgaenge(&anlage);
        assert!(!(auf && ab), "beide Richtungen zugleich bestromt");

        taste(&anlage, EINGANG, false);
        taste(&anlage, ZWEITER_EINGANG, false);
        jetzt = takte(&mut anlage, jetzt, in_takten(Duration::from_millis(400)));
    }

    assert_eq!(
        beobachter.verstoesse(),
        0,
        "die Richtungsverriegelung hat im Prozessabbild nicht gehalten"
    );
}

/// **Ein Tipper an der Wand muss die Position herstellen.**
///
/// Gefahren wird mit den Werten einer echten Anlage: Fahrdauer 12,510 s,
/// Abschaltgrenze 15,000 s. Gerechnet heisst das
///
/// - der Unsicherheitsbereich ist beim Start der ganze Weg, also 12,510 s
///   breit, und jede bestromte Sekunde verkuerzt ihn um eine Sekunde;
/// - ein durchfahrender Befehl bestromt bis zur Abschaltgrenze, also 15,000 s;
/// - 15,000 − 12,510 = 2,490 s Reserve. Die Abschaltgrenze greift **nicht**
///   vorher.
///
/// Geprueft wird die **Schaetzung** und nicht der simulierte Antrieb. Der
/// Unterschied ist der ganze Punkt: `Fahrbeobachter::position_promille` kennt
/// die Wahrheit des Mock und sagt nichts darueber, ob die Anlage sie ableiten
/// konnte.
#[test]
fn ein_tipper_an_der_wand_stellt_die_position_her() {
    let (mut anlage, _) = aufbauen_mit_kalibrierten_wandtastern(FAHRDAUER, ABSCHALTGRENZE);
    let mut jetzt = takte(&mut anlage, Instant::now(), 2);

    assert_eq!(position(&anlage), None, "nach dem Start ist sie unbekannt");

    // Antippen: druecken, kurz darauf loslassen.
    taste(&anlage, ZWEITER_EINGANG, true);
    jetzt = takte(&mut anlage, jetzt, 2);
    jetzt = takte(&mut anlage, jetzt, in_takten(Duration::from_millis(100)));
    taste(&anlage, ZWEITER_EINGANG, false);
    jetzt = takte(&mut anlage, jetzt, 2);

    // Bis zur Abschaltgrenze durchlaufen lassen.
    takte(
        &mut anlage,
        jetzt,
        in_takten(ABSCHALTGRENZE + Duration::from_secs(1)),
    );

    assert_eq!(
        position(&anlage),
        Some(1000),
        "nach {} s bestromter Fahrt bei {} s Fahrdauer muss die Position unten stehen",
        ABSCHALTGRENZE.as_secs_f32(),
        FAHRDAUER.as_secs_f32()
    );
}

/// **Auch Gedrueckthalten referenziert** — sofern bis zum Anschlag gehalten wird.
///
/// Nachgestellt, weil die Vermutung nahelag, die Position koenne an der Geste
/// haengen: wer haelt, bestromt nur solange der Finger liegt, ein Tipper
/// dagegen bis zur Abschaltgrenze. Der Unterschied ist fuer die Referenzierung
/// aber keiner, denn gezaehlt wird bestromte Zeit und nicht die Sorte Befehl.
///
/// Die Grenze liegt bei der Fahrdauer selbst: 12,510 s bestromt schliessen den
/// Unsicherheitsbereich, ein Takt weniger laesst ihn offen. Ein Halten, das
/// beim sichtbaren Anschlag endet, liegt genau auf dieser Kante — deshalb
/// steht die Kante hier als Test und nicht als Vermutung.
#[test]
fn gedrueckthalten_bis_zum_anschlag_referenziert_auch() {
    let (mut anlage, beobachter) = aufbauen_mit_kalibrierten_wandtastern(FAHRDAUER, ABSCHALTGRENZE);
    let mut jetzt = takte(&mut anlage, Instant::now(), 2);

    // Halten, bis der Behang unten steht — und in dem Augenblick loslassen.
    taste(&anlage, ZWEITER_EINGANG, true);
    jetzt = takte(&mut anlage, jetzt, 2);
    jetzt = takte(&mut anlage, jetzt, in_takten(FAHRDAUER));
    assert_eq!(
        beobachter.position_promille(),
        1000,
        "der simulierte Behang steht unten"
    );

    taste(&anlage, ZWEITER_EINGANG, false);
    jetzt = takte(&mut anlage, jetzt, 3);
    takte(&mut anlage, jetzt, in_takten(Duration::from_secs(1)));

    assert_eq!(
        position(&anlage),
        Some(1000),
        "die volle Fahrdauer war bestromt — der Bereich muss geschlossen sein"
    );
}

/// Ein Bus, der ausfaellt, waehrend die Taste liegt, ist **kein** Loslassen.
///
/// Der Antrieb steht danach, und zwar ohne dass jemand einen Halt geschickt
/// haette: es kommt kein Nachschub mehr, und das genuegt. Ein gedeutetes
/// Loslassen waere hier das Gefaehrliche — als Tipper gelesen, faehre der
/// Rollladen bis in die Endlage, waehrend der Bus fort ist.
///
/// Dass auch die **Rueckkehr** kein neuer Druck ist, prueft
/// `ha_kern::verknuepfung`: die Wiederherstellung des Busses haengt an der
/// Zyklusschleife, und dieser Test taktet von Hand.
#[test]
fn eine_busstoerung_beendet_die_geste_ohne_sie_zu_deuten() {
    let (mut anlage, beobachter) = aufbauen_mit_wandtastern(FAHRDAUER);
    let mut jetzt = takte(&mut anlage, Instant::now(), 2);

    taste(&anlage, ZWEITER_EINGANG, true);
    jetzt = takte(&mut anlage, jetzt, 2);
    assert_eq!(ausgaenge(&anlage), (false, true));

    // Der Bus faellt aus, waehrend die Taste liegt.
    anlage.busschalter.ausfallen();
    jetzt = takte(&mut anlage, jetzt, in_takten(Duration::from_millis(100)));
    assert!(anlage.aufsicht.gestoert());
    assert_eq!(
        ausgaenge(&anlage),
        (false, false),
        "waehrend der Stoerung darf nichts bestromt sein"
    );

    // Und es bleibt dabei: weit ueber jede Totmannfrist hinaus faehrt nichts
    // mehr an, obwohl die Taste unveraendert liegt.
    takte(&mut anlage, jetzt, in_takten(Duration::from_secs(2)));
    assert_eq!(ausgaenge(&anlage), (false, false));
    assert_eq!(beobachter.verstoesse(), 0);
}

// ----- Die Position ueberlebt einen Neustart -------------------------------

/// **Die Ausnahme von Sicherheitsregel 4 im Durchstich.**
///
/// Ein Rollladen ohne Handkurbel, der beim letzten Lauf im Stillstand bei 500
/// Promille festgehalten wurde: die Anlage kommt mit genau dieser Position
/// hoch, ohne dass jemand eine Referenzfahrt machen müsste.
///
/// Geprüft wird die **ganze Kette** — Datenbank, `startlagen_lesen`,
/// `Ausstattung`, `Fahrstrecken::beim_start` —, so wie `main.rs` sie beim
/// Anlauf durchläuft.
#[test]
fn eine_gespeicherte_position_steht_nach_dem_start_bereit() {
    let (mut anlage, _) = aufbauen_nach_neustart(FAHRDAUER, ABSCHALTGRENZE, (500, None));
    let jetzt = takte(&mut anlage, Instant::now(), 2);

    assert_eq!(
        position(&anlage),
        Some(500),
        "die gespeicherte Position kam nicht im Zyklus an"
    );

    // Und sie ist eine echte Position, keine Zierde: von hier aus lässt sich
    // ein Ziel anfahren, was bei unbekannter Lage abgewiesen würde.
    taste(&anlage, EINGANG, true);
    let jetzt = takte(&mut anlage, jetzt, in_takten(Duration::from_millis(300)));
    taste(&anlage, EINGANG, false);
    takte(&mut anlage, jetzt, 2);

    let gefahren = position(&anlage).expect("die Position bleibt bekannt");
    assert!(
        gefahren < 500,
        "nach der Aufwärtsfahrt steht er bei {gefahren} statt weiter oben"
    );
}

/// **Fuhr der Antrieb, gilt die Position mit Zuschlag.** Er kann sich ohne
/// Strom nicht bewegen, und die Klemme hat ihn nach 100 ms abgeschaltet — was
/// fehlt, ist ein Prozent Schreibschritt und dieser Nachlauf, nicht die
/// Position.
///
/// Derselbe Aufbau wie oben, nur mit laufender Abwärtsfahrt. Wie groß der
/// Zuschlag genau ausfällt, steht in `ha-api/tests/startposition.rs`; hier
/// zählt, dass er die Kette überhaupt durchläuft und in die richtige Richtung
/// geht.
#[test]
fn eine_position_aus_einer_abgebrochenen_fahrt_gilt_mit_zuschlag() {
    let (mut anlage, _) =
        aufbauen_nach_neustart(FAHRDAUER, ABSCHALTGRENZE, (500, Some(Fahrtrichtung::Ab)));
    takte(&mut anlage, Instant::now(), 2);

    let geladen = position(&anlage).expect("die Position einer Fahrt wurde verworfen");
    assert!(
        (501..=530).contains(&geladen),
        "geladen wurde {geladen} statt eines kleinen Zuschlags oberhalb von 500"
    );
}

/// Und der Grundsatz bleibt, wo die Ausnahme nicht greift: derselbe Rollladen
/// ohne gespeicherten Satz startet ohne Position.
#[test]
fn ohne_gespeicherten_satz_bleibt_die_position_unbekannt() {
    let (mut anlage, _) = aufbauen_mit_kalibrierten_wandtastern(FAHRDAUER, ABSCHALTGRENZE);
    takte(&mut anlage, Instant::now(), 2);

    assert_eq!(position(&anlage), None);
}
