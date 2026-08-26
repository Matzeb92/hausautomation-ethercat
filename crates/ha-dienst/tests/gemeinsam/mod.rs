//! Gemeinsamer Aufbau fuer die Durchstich-Tests.
//!
//! Verdrahtet dieselben Teile in derselben Reihenfolge wie `main.rs`: Mock-Bus
//! scannen, Scan in die Datenbank, Zuordnung **aus der Datenbank** aufbauen,
//! Zyklus damit ausstatten. Was hier laeuft, laeuft im Betrieb genauso.
//!
//! Jede Testdatei ist ein eigenes Programm und benutzt nur einen Teil davon.

#![allow(dead_code)]

use std::sync::Arc;
use std::time::Duration;

use ha_api::{Bedienwelt, Bus};
use ha_kern::ablehnung::ablehnungen_starten;
use ha_kern::befehl::{befehlsqueue, Absender, Fahrtrichtung};
use ha_kern::datenpunkt::{Kanaladresse, Leserichtung, QuellenId, Wert};
use ha_kern::fahrpaar::Fahrpaare;
use ha_kern::quelle::{Busaufsicht, Kanalfund, Quelle, QuellenFehler, Scanauftrag};
use ha_kern::verteilung::{verteilung_starten, Betriebszaehler, Zustandsverteiler};
use ha_kern::zuordnung::{konfigurationspost, Konfigurationsstand, Standgeber, Zuordnung};
use ha_kern::zustandsabbild::kern_starten;
use ha_konfiguration::{Herkunft, Konfiguration};
use ha_laufzeit::{Ausstattung, Busregeln, Zyklus};
use ha_quellen::mock::{
    Bestueckung, Busschalter, Eingangsgeber, Fahrbeobachter, Fahrmodell, Klemmenbestueckung,
    MockQuelle,
};
use ha_sicherheit::Sicherheitsschicht;

/// Erster Eingang und erster Ausgang der Beispielbestueckung: Klemme 1 ist die
/// Eingangsklemme mit 16 Kanaelen, Klemme 2 die Ausgangsklemme mit 8.
pub const EINGANG: &str = "mock.p1.k1";
pub const AUSGANG: &str = "mock.p2.k1";
/// Kanal 1 der analogen Ausgangsklemme aus
/// [`aufbauen_mit_analogausgang`].
pub const ANALOGAUSGANG: &str = "mock.p3.k1";
/// Der Name, unter dem dieser Kanal benannt wird, und zugleich der Datenpunkt
/// des dimmbaren Lichts, das darauf steht.
pub const DIMMER: &str = "dimmer.wohnen";
pub const ANDERER_AUSGANG: &str = "mock.p2.k2";

/// Taktzeit, mit der die Laufzeit faehrt. Hier steht sie, damit Mock und Test
/// in derselben Zeitrechnung bleiben.
pub const TAKT: Duration = Duration::from_millis(5);

/// Namen der beiden Fahrausgaenge, wenn der Rollladen als Geraet in der
/// Datenbank steht.
pub const ANTRIEB_AUF: &str = "rollladen.auf";
pub const ANTRIEB_AB: &str = "rollladen.ab";

/// Ein zweiter Eingangskanal — ein zweigeteilter Wandtaster braucht zwei.
pub const ZWEITER_EINGANG: &str = "mock.p1.k2";

/// Namen der beiden Tasterhaelften, wenn sie benannt sind.
pub const TASTER_AUF: &str = "taster.wz.auf";
pub const TASTER_AB: &str = "taster.wz.ab";

pub struct Anlage {
    pub zyklus: Zyklus,
    pub absender: Absender,
    pub geber: Eingangsgeber,
    pub busschalter: Busschalter,
    pub aufsicht: Arc<Busaufsicht>,
    pub scanauftrag: Arc<Scanauftrag>,
    pub verteiler: Arc<Zustandsverteiler>,
    pub standgeber: Standgeber,
    pub zaehler: Arc<Betriebszaehler>,
    pub konfiguration: Konfiguration,
    pub bus_id: i64,
    pub funde: Vec<Kanalfund>,
    pub zuordnung: Zuordnung,
    pub kennung: QuellenId,
}

impl Anlage {
    /// Setzt einen Eingang der Mock-Anlage — ein Tastendruck an der Wand.
    ///
    /// Wirksam wird er beim naechsten Buszyklus, genau wie ein echter
    /// Tastendruck erst mit dem naechsten Prozessdatentausch ankommt.
    pub fn eingang(&self, adresse: &str, an: bool) {
        self.geber
            .setzen(&Kanaladresse::neu(adresse), Wert::Digital(an))
            .expect("der Kanal gehoert zur Beispielbestueckung");
    }

    /// Baut den Konfigurationsstand neu aus der Datenbank und schickt ihn an
    /// den Zyklus — genau das, was `Bedienwelt::stand_erneuern` im Betrieb tut.
    ///
    /// Der Weg, auf dem eine frisch angelegte Verknuepfung in den laufenden
    /// Zyklus kommt. Ohne Neustart, ohne erneutes Scannen.
    pub fn stand_senden(&self) {
        self.stand_senden_mit(Fahrpaare::leer());
    }

    /// Wie `stand_senden`, zusaetzlich mit den gegenlaeufigen Paaren.
    ///
    /// Die baut im Betrieb `ha-api` aus Geraeteart und Rollen, weil nur dort
    /// beide Crates zusammenkommen. Fuer den Durchstich genuegt es, sie von
    /// Hand hinzustellen — die Sicherheitsschicht sieht ohnehin nur
    /// Datenpunkte.
    ///
    /// Die Bereiche der Analogausgaenge kommen dagegen **aus der Datenbank**,
    /// wie Zuordnung und Verknuepfungen und ueber dieselbe Funktion, die
    /// `Bedienwelt::stand_erneuern` benutzt. Von Hand hingestellt waeren sie
    /// die eine Angabe, an der kein Test mehr bemerkt, dass der Weg aus der
    /// Datenbank heraus gerissen ist.
    pub fn stand_senden_mit(&self, fahrpaare: Fahrpaare) {
        let grenzen =
            ha_api::analoggrenzen_aufbauen(&self.konfiguration).expect("Analoggrenzen aufbauen");
        let zuordnung = self
            .konfiguration
            .zuordnung_aufbauen(&self.kennung, &self.funde)
            .expect("Zuordnung aufbauen");
        let verknuepfungen = self
            .konfiguration
            .verknuepfungen_aufbauen()
            .expect("Verknuepfungen aufbauen");
        self.standgeber
            .senden(Konfigurationsstand {
                zuordnung,
                verknuepfungen,
                fahrpaare,
                grenzen,
            })
            .expect("Zyklus lebt");
    }

    /// Gibt die Konfiguration heraus und laesst eine leere zurueck.
    ///
    /// Fuer den Test, der eine echte Bedien-Welt braucht: die besitzt die
    /// Konfiguration im Betrieb auch, und zwei Griffe auf dieselbe Datenbank
    /// im Arbeitsspeicher gibt es nicht. Danach ist `stand_senden` wirkungslos
    /// — wer sie herausgibt, hat seine Anlage fertig eingerichtet.
    pub fn konfiguration_hergeben(&mut self) -> Konfiguration {
        std::mem::replace(
            &mut self.konfiguration,
            Konfiguration::im_speicher(Box::new(ha_api::stimmigkeit::stand_pruefen))
                .expect("Ersatzdatenbank"),
        )
    }
}

/// Baut die Bedien-Welt aus denselben Teilen, die auch `main.rs` ihr gibt.
///
/// Die Konfiguration wandert dabei in die Bedien-Welt — sie besitzt sie im
/// Betrieb auch. Der Test greift danach ueber sie darauf zu, und
/// [`Anlage::stand_senden`] ist danach wirkungslos: was von hier an in die
/// Datenbank geht, muss den Zyklus auf dem Weg des Betriebs erreichen.
pub fn bedienwelt_bauen(anlage: &mut Anlage) -> Arc<Bedienwelt> {
    let konfiguration = anlage.konfiguration_hergeben();
    let fahrpaare = ha_api::fahrpaare_aufbauen(&konfiguration).expect("Fahrpaare");
    let zuordnung = konfiguration
        .zuordnung_aufbauen(&anlage.kennung, &anlage.funde)
        .expect("Zuordnung");
    // Das Buch liest sonst der WebSocket-Verteiler; hier wird es nicht
    // gebraucht, muss aber dasein.
    let (buch, _schreiber) = ablehnungen_starten();

    Bedienwelt::neu(
        konfiguration,
        Arc::clone(&anlage.verteiler),
        Arc::clone(&anlage.zaehler),
        anlage.absender.clone(),
        anlage.standgeber.clone(),
        Arc::clone(&anlage.scanauftrag),
        Arc::clone(&anlage.aufsicht),
        buch,
        Bus {
            id: anlage.bus_id,
            quellen_id: anlage.kennung.text().to_owned(),
            takt: TAKT,
        },
        zuordnung,
        fahrpaare,
        anlage.funde.clone(),
        Vec::new(),
        ha_konfiguration::Abgleich::default(),
    )
}

pub fn aufbauen() -> Anlage {
    aufbauen_mit(Busregeln::default())
}

/// Eine Anlage, an deren beiden ersten Ausgaengen ein simulierter Antrieb
/// haengt.
///
/// `fahrdauer` ist die Dauer einer vollen Fahrt von Endlage zu Endlage. Der Mock
/// rechnet in Takten von [`TAKT`] — er befragt keine Uhr, und der Test tut es
/// auch nicht.
pub fn aufbauen_mit_antrieb(fahrdauer: Duration) -> (Anlage, Fahrbeobachter) {
    antrieb_aufbauen(fahrdauer, false, false, None, None)
}

/// Wie `aufbauen_mit_antrieb`, aber der Rollladen steht schon **als Geraet** in
/// der Datenbank.
///
/// Damit kommen die Fahrpaare denselben Weg wie im Betrieb: ueber den Anlauf
/// aus der Konfiguration, vor dem ersten Takt. Kein Test schickt sie hier von
/// Hand hinunter.
pub fn aufbauen_mit_antrieb_aus_der_datenbank(fahrdauer: Duration) -> (Anlage, Fahrbeobachter) {
    antrieb_aufbauen(fahrdauer, true, false, None, None)
}

/// Wie `aufbauen_mit_antrieb_aus_der_datenbank`, dazu zwei Wandtaster auf dem
/// Rollladen: [`EINGANG`] faehrt auf, [`ZWEITER_EINGANG`] faehrt ab.
///
/// Auch sie kommen den Weg des Betriebs: in die Datenbank, von dort in die
/// Verknuepfungen, die der Zyklus vor dem ersten Takt bekommt.
pub fn aufbauen_mit_wandtastern(fahrdauer: Duration) -> (Anlage, Fahrbeobachter) {
    antrieb_aufbauen(fahrdauer, true, true, None, None)
}

/// Wie `aufbauen_mit_wandtastern`, aber mit **eingetragener Fahrdauer und
/// Abschaltgrenze** in der Datenbank.
///
/// Der Unterschied ist nicht kosmetisch: ohne Fahrdauer in der Datenbank gibt es
/// keine Positionsschaetzung, und ein Test, der nur den simulierten Antrieb
/// befragt, merkt davon nichts. Wer die **Schaetzung** pruefen will, braucht
/// diesen Aufbau.
///
/// `fahrdauer` ist zugleich das Modell des Mock und der Eintrag in der
/// Datenbank — im Betrieb dasselbe, sobald der Nutzer richtig kalibriert hat.
pub fn aufbauen_mit_kalibrierten_wandtastern(
    fahrdauer: Duration,
    abschaltgrenze: Duration,
) -> (Anlage, Fahrbeobachter) {
    antrieb_aufbauen(fahrdauer, true, true, Some(abschaltgrenze), None)
}

/// Der Rechner nach einem Neustart: in der Datenbank steht, wo der Antrieb
/// zuletzt stand und ob und wohin er dabei fuhr.
///
/// Der Rollladen ist dabei als **nicht von Hand verstellbar** eingerichtet —
/// sonst gaebe es nichts zu laden. Das ist die Ausnahme von Sicherheitsregel 4,
/// und dieser Aufbau ist der einzige Weg, sie im Durchstich zu pruefen.
pub fn aufbauen_nach_neustart(
    fahrdauer: Duration,
    abschaltgrenze: Duration,
    gespeichert: (u16, Option<Fahrtrichtung>),
) -> (Anlage, Fahrbeobachter) {
    antrieb_aufbauen(
        fahrdauer,
        true,
        true,
        Some(abschaltgrenze),
        Some(gespeichert),
    )
}

fn antrieb_aufbauen(
    fahrdauer: Duration,
    als_geraet: bool,
    mit_wandtastern: bool,
    kalibriert: Option<Duration>,
    gespeichert: Option<(u16, Option<Fahrtrichtung>)>,
) -> (Anlage, Fahrbeobachter) {
    let mut quelle = MockQuelle::neu("mock", &Bestueckung::beispiel());
    let kennung = quelle.kennung();
    let funde = quelle
        .scannen()
        .expect("Mock scannt immer erfolgreich")
        .kanaele;

    let beobachter = quelle
        .antrieb_aufnehmen(
            Fahrmodell::neu(
                Kanaladresse::neu(AUSGANG),
                Kanaladresse::neu(ANDERER_AUSGANG),
                fahrdauer,
                TAKT,
            )
            .expect("zwei verschiedene Kanaele"),
        )
        .expect("beide sind Ausgaenge der Beispielbestueckung");

    let mut konfiguration =
        Konfiguration::im_speicher(Box::new(ha_api::stimmigkeit::stand_pruefen))
            .expect("Datenbank im Speicher");
    let bus_id = konfiguration
        .bus_sichern("mock", "Hausbus", "mock", None)
        .expect("Bus anlegen");
    konfiguration
        .scan_sichern(bus_id, &funde, 0)
        .expect("Scan sichern");

    if als_geraet {
        // Wie der Nutzer es in der Oberflaeche taete: beide Kanaele benennen,
        // dann daraus einen Rollladen machen.
        for (adresse, name) in [(AUSGANG, ANTRIEB_AUF), (ANDERER_AUSGANG, ANTRIEB_AB)] {
            konfiguration
                .zuordnung_setzen(adresse, name, None)
                .expect("benennen");
        }
        konfiguration
            .geraet_anlegen(
                "Südfenster",
                "rollladen",
                None,
                &std::collections::BTreeMap::from([
                    (String::from("auf"), String::from(ANTRIEB_AUF)),
                    (String::from("ab"), String::from(ANTRIEB_AB)),
                ]),
            )
            .expect("Rollladen anlegen");

        // Erst damit gibt es eine Positionsschaetzung: ohne Fahrdauer in der
        // Datenbank rechnet `Fahrstrecken` nichts aus.
        if let Some(abschaltgrenze) = kalibriert {
            let id = konfiguration.geraete().expect("Geraete lesen")[0].id;
            konfiguration
                .geraet_aendern(
                    id,
                    None,
                    None,
                    None,
                    Some(abschaltgrenze.as_millis() as i64),
                    Some(Some(fahrdauer.as_millis() as i64)),
                    Herkunft::Gemessen,
                    None,
                )
                .expect("Zeiten eintragen");
        }

        // Was ein frueherer Lauf hinterlassen hat. Ohne „nicht von Hand
        // verstellbar" wuerde davon nichts geladen — die Angabe gehoert zum
        // Vorlauf dazu.
        if let Some((position, richtung)) = gespeichert {
            let id = konfiguration.geraete().expect("Geraete lesen")[0].id;
            konfiguration
                .geraet_aendern(
                    id,
                    None,
                    None,
                    None,
                    None,
                    None,
                    Herkunft::Hand,
                    Some(false),
                )
                .expect("nicht von Hand verstellbar");
            konfiguration
                .antriebsposition_sichern(
                    id,
                    Some(i64::from(position)),
                    richtung.map(Fahrtrichtung::als_text),
                    1_000,
                )
                .expect("Position aus dem frueheren Lauf");
        }
    }

    if mit_wandtastern {
        let geraet_id = konfiguration
            .geraete()
            .expect("Geraete lesen")
            .first()
            .expect("der Rollladen steht in der Datenbank")
            .id;
        for (adresse, name, richtung) in [
            (EINGANG, TASTER_AUF, "auf"),
            (ZWEITER_EINGANG, TASTER_AB, "ab"),
        ] {
            konfiguration
                .zuordnung_setzen(adresse, name, None)
                .expect("Taster benennen");
            konfiguration
                .antriebsverknuepfung_anlegen(name, geraet_id, richtung)
                .expect("Wandtaster anlegen");
        }
    }

    let zuordnung = konfiguration
        .zuordnung_aufbauen(&kennung, &funde)
        .expect("Zuordnung aufbauen");

    let anlage = verdrahten(
        quelle,
        konfiguration,
        bus_id,
        funde,
        zuordnung,
        kennung,
        Busregeln::default(),
        None,
    );
    (anlage, beobachter)
}

/// Wie `aufbauen`, aber mit eigenen Busregeln — fuer Tests, die eine Stoerung
/// nicht in echter Zeit abwarten wollen.
pub fn aufbauen_mit(regeln: Busregeln) -> Anlage {
    let mut quelle = MockQuelle::neu("mock", &Bestueckung::beispiel());
    let kennung = quelle.kennung();
    let funde = quelle
        .scannen()
        .expect("Mock scannt immer erfolgreich")
        .kanaele;

    let mut konfiguration =
        Konfiguration::im_speicher(Box::new(ha_api::stimmigkeit::stand_pruefen))
            .expect("Datenbank im Speicher");
    let bus_id = konfiguration
        .bus_sichern("mock", "Hausbus", "mock", None)
        .expect("Bus anlegen");
    konfiguration
        .scan_sichern(bus_id, &funde, 0)
        .expect("Scan sichern");
    let zuordnung = konfiguration
        .zuordnung_aufbauen(&kennung, &funde)
        .expect("Zuordnung aufbauen");

    verdrahten(
        quelle,
        konfiguration,
        bus_id,
        funde,
        zuordnung,
        kennung,
        regeln,
        None,
    )
}

/// Eine Anlage mit einer analogen Ausgangsklemme an Position 3.
///
/// Die Grenzen gehen dabei durch die **Datenbank** und nicht an ihr vorbei:
/// `kanal_grenzen_setzen` schreibt sie, `analoggrenzen_aufbauen` liest sie
/// beim Verdrahten wieder — derselbe Weg, den `ha-dienst/src/anlauf.rs` beim
/// Start des Dienstes geht. Ein Test, der die Grenzen von Hand in die
/// Sicherheitsschicht stellte, prueft die Regel, aber nicht den Weg dorthin.
///
/// `bereich` ist `None` fuer einen Ausgang, fuer den nie jemand Grenzen
/// eingetragen hat; `anwert` ist die erinnerte Helligkeit aus einem frueheren
/// Abend, `None` fuer ein Licht, das noch nie gedimmt wurde.
pub fn aufbauen_mit_analogausgang(bereich: Option<(i32, i32)>, anwert: Option<i32>) -> Anlage {
    let bestueckung = Bestueckung::beispiel().mit(Klemmenbestueckung::analog(
        "EL4004",
        Leserichtung::Ausgang,
        4,
        "%",
    ));
    let mut quelle = MockQuelle::neu("mock", &bestueckung);
    let kennung = quelle.kennung();
    let funde = quelle
        .scannen()
        .expect("Mock scannt immer erfolgreich")
        .kanaele;

    let mut konfiguration =
        Konfiguration::im_speicher(Box::new(ha_api::stimmigkeit::stand_pruefen))
            .expect("Datenbank im Speicher");
    let bus_id = konfiguration
        .bus_sichern("mock", "Hausbus", "mock", None)
        .expect("Bus anlegen");
    konfiguration
        .scan_sichern(bus_id, &funde, 0)
        .expect("Scan sichern");
    konfiguration
        .zuordnung_setzen(ANALOGAUSGANG, DIMMER, None)
        .expect("Analogausgang benennen");
    if let Some((min, max)) = bereich {
        konfiguration
            .kanal_grenzen_setzen(ANALOGAUSGANG, Some((min, max)))
            .expect("Grenzen eintragen");
    }
    // Wie der Nutzer es in der Oberflaeche taete: benennen, dann daraus ein
    // dimmbares Licht machen. Es steht auch fuer die Tests da, die den Kanal
    // unmittelbar bedienen — ein Geraet mehr aendert an dessen Weg nichts.
    let geraet = konfiguration
        .geraet_anlegen(
            "Deckenlicht Wohnen",
            "dimmbares_licht",
            None,
            &std::collections::BTreeMap::from([(String::from("stellwert"), String::from(DIMMER))]),
        )
        .expect("dimmbares Licht anlegen");
    // Was ein frueherer Abend hinterlassen hat. Ohne ihn faellt „an" auf den
    // vollen Wert zurueck — auch das ist ein Fall, den ein Test braucht.
    if let Some(tausendstel) = anwert {
        konfiguration
            .dimmwert_sichern(geraet, tausendstel, 1_000)
            .expect("erinnerte Helligkeit");
    }

    let zuordnung = konfiguration
        .zuordnung_aufbauen(&kennung, &funde)
        .expect("Zuordnung aufbauen");

    verdrahten(
        quelle,
        konfiguration,
        bus_id,
        funde,
        zuordnung,
        kennung,
        Busregeln::default(),
        None,
    )
}

/// Eine Anlage, deren Bus von der ersten Sekunde an nicht antwortet.
///
/// Bildet den Anlauf aus `ha-dienst/src/anlauf.rs` nach — der wohnt im
/// Binaerprogramm und ist von hier aus nicht erreichbar, deshalb dieselben
/// Griffe in derselben Reihenfolge:
///
/// 1. kein Scan, weil keiner gelingt — der Fehler wird zum Grund der Stoerung
/// 2. die Zuordnung kommt aus dem zuletzt gespeicherten Scan
/// 3. die Stoerung steht, bevor der erste Takt gelaufen ist
pub fn aufbauen_ohne_bus(regeln: Busregeln) -> Anlage {
    // Ein frueherer Betriebstag: einmal gescannt, einmal benannt. Genau das
    // findet ein Rechner nach dem Stromausfall in seiner Datenbank vor.
    let mut vorlauf = MockQuelle::neu("mock", &Bestueckung::beispiel());
    let kennung = vorlauf.kennung();
    let mut konfiguration =
        Konfiguration::im_speicher(Box::new(ha_api::stimmigkeit::stand_pruefen))
            .expect("Datenbank im Speicher");
    let bus_id = konfiguration
        .bus_sichern("mock", "Hausbus", "mock", None)
        .expect("Bus anlegen");
    konfiguration
        .scan_sichern(
            bus_id,
            &vorlauf
                .scannen()
                .expect("Mock scannt immer erfolgreich")
                .kanaele,
            0,
        )
        .expect("Scan sichern");

    let mut quelle = MockQuelle::neu("mock", &Bestueckung::beispiel());
    quelle.busschalter().ausfallen();

    let grund = quelle
        .scannen()
        .expect_err("der Bus ist aus — der Scan darf nicht gelingen");
    let funde = konfiguration
        .letzter_scan(bus_id)
        .expect("letzten Scan lesen");
    let zuordnung = konfiguration
        .zuordnung_aufbauen(&kennung, &funde)
        .expect("Zuordnung aufbauen");

    verdrahten(
        quelle,
        konfiguration,
        bus_id,
        funde,
        zuordnung,
        kennung,
        regeln,
        Some(grund),
    )
}

/// Verdrahtet die Teile so, wie `main.rs` es tut.
#[allow(clippy::too_many_arguments)]
fn verdrahten(
    quelle: MockQuelle,
    konfiguration: Konfiguration,
    bus_id: i64,
    funde: Vec<Kanalfund>,
    zuordnung: Zuordnung,
    kennung: QuellenId,
    regeln: Busregeln,
    anlauffehler: Option<QuellenFehler>,
) -> Anlage {
    let geber = quelle.eingangsgeber();
    let busschalter = quelle.busschalter();

    let verknuepfungen = konfiguration
        .verknuepfungen_aufbauen()
        .expect("Verknuepfungen aufbauen");
    // Wie im Betrieb: die Verriegelung steht vor dem ersten Takt.
    let fahrpaare = ha_api::fahrpaare_aufbauen(&konfiguration).expect("Fahrpaare aufbauen");
    // Und ebenso die gespeicherten Positionen: was hier ankommt, hat dieselbe
    // Pruefung durchlaufen wie im Betrieb.
    let startlagen = ha_api::startlagen_lesen(&konfiguration).expect("Startlagen lesen");
    // Und ebenso Sicherheitsregel 5: die Grenzen gelten ab dem ersten Takt.
    let grenzen = ha_api::analoggrenzen_aufbauen(&konfiguration).expect("Analoggrenzen aufbauen");

    let (abbild, schreibrecht) = kern_starten();
    let (absender, empfaenger) = befehlsqueue();
    let (standgeber, konfigurationspost) = konfigurationspost();
    let (verteiler, veroeffentlicher) = verteilung_starten();
    let zaehler = Arc::new(Betriebszaehler::default());
    let aufsicht = Busaufsicht::neu();
    let scanauftrag = Scanauftrag::neu();
    let (_ablehnungsbuch, ablehnungen) = ablehnungen_starten();

    // Gestoert, bevor der erste Takt gelaufen ist: das Band steht damit, bevor
    // der erste Browser fragt.
    if let Some(grund) = &anlauffehler {
        aufsicht.stoerung_erklaert(grund);
    }

    let zyklus = Zyklus::neu(Ausstattung {
        quelle: Box::new(quelle),
        sicherheit: Sicherheitsschicht::neu(schreibrecht),
        abbild,
        befehle: empfaenger,
        eigene_befehle: absender.clone(),
        zuordnung: zuordnung.clone(),
        verknuepfungen,
        fahrpaare,
        grenzen,
        startlagen,
        konfigurationspost,
        veroeffentlicher,
        zaehler: Arc::clone(&zaehler),
        ablehnungen,
        scanauftrag: Arc::clone(&scanauftrag),
        aufsicht: Arc::clone(&aufsicht),
        regeln,
    });

    Anlage {
        zyklus,
        absender,
        geber,
        busschalter,
        aufsicht,
        scanauftrag,
        verteiler,
        standgeber,
        zaehler,
        konfiguration,
        bus_id,
        funde,
        zuordnung,
        kennung,
    }
}
