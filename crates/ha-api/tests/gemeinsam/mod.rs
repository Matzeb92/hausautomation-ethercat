//! Gemeinsamer Aufbau fuer die API-Tests.
//!
//! An der Stelle des Buszyklus stehen hier seine beiden Enden: die
//! **Empfangsseite der Befehlsqueue** und der **Veroeffentlicher**. Der Test
//! sieht damit genau das, was die Echtzeit-Welt saehe, und kann einen Zustand
//! hinlegen, wie der Zyklus es nach einem Takt taete — ohne Hardware, ohne
//! Takt, ohne Zeitabhaengigkeit.
//!
//! Jede Testdatei ist ein eigenes Programm und benutzt nur einen Teil davon.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;

use ha_api::{Bedienwelt, Bus};
use ha_kern::ablehnung::{ablehnungen_starten, Ablehnungsschreiber};
use ha_kern::befehl::{befehlsqueue, Befehl, Empfaenger};
use ha_kern::datenpunkt::{DatenpunktId, Kanaladresse, Leserichtung, QuellenId, Wert};
use ha_kern::quelle::{Busaufsicht, Erkennung, Geraetefund, Kanalfund, Klemmenangabe, Scanauftrag};
use ha_kern::verteilung::{verteilung_starten, Betriebszaehler, Veroeffentlicher};
use ha_kern::zuordnung::konfigurationspost;
use ha_kern::zustandsabbild::{kern_starten, Schreibrecht, Zustandsabbild};
use ha_konfiguration::Konfiguration;

pub const EINGANG: &str = "mock.p1.k1";
pub const AUSGANG: &str = "mock.p2.k1";
pub const ANDERER_AUSGANG: &str = "mock.p2.k2";

fn fund(position: u16, kanal: u16, typ: &str, richtung: Leserichtung) -> Kanalfund {
    Kanalfund {
        adresse: Kanaladresse::neu(format!("mock.p{position}.k{kanal}")),
        art: ha_kern::quelle::Kanalart::Digital,
        richtung,
        klemme: Klemmenangabe {
            position,
            hersteller: String::from("Mock"),
            typ: String::from(typ),
            revision: 0,
        },
        kanal,
    }
}

/// Zwei Eingaenge und zwei Ausgaenge auf zwei Klemmen.
pub fn bestueckung() -> Vec<Kanalfund> {
    vec![
        fund(1, 1, "EL1809", Leserichtung::Eingang),
        fund(1, 2, "EL1809", Leserichtung::Eingang),
        fund(2, 1, "EL2008", Leserichtung::Ausgang),
        fund(2, 2, "EL2008", Leserichtung::Ausgang),
    ]
}

pub struct Aufbau {
    pub bedienwelt: Arc<Bedienwelt>,
    /// Die Busaufsicht, wie sie sonst der Zyklus fuehrt. Ein Test kann damit
    /// eine Stoerung erklaeren, ohne einen Bus zu haben.
    pub aufsicht: Arc<Busaufsicht>,
    /// Der Scanauftrag, ueber den der Zyklus ein Ergebnis meldet — auch ein
    /// unaufgefordertes, wie nach einer ueberstandenen Stoerung.
    pub scanauftrag: Arc<Scanauftrag>,
    /// Die Schreibseite des Ablehnungsbuchs — sonst im Zyklus. Ein Test
    /// vermerkt damit eine Ablehnung, ohne einen Zyklus zu haben.
    pub ablehnungen: Ablehnungsschreiber,
    befehle: Empfaenger,
    abbild: Zustandsabbild,
    recht: Schreibrecht,
    veroeffentlicher: Veroeffentlicher,
}

impl Aufbau {
    pub fn router(&self) -> Router {
        ha_api::wege(Arc::clone(&self.bedienwelt))
    }

    /// Der naechste Befehl, den die Echtzeit-Welt bekaeme.
    pub fn naechster_befehl(&self) -> Option<Befehl> {
        self.befehle.abholen()
    }

    /// Setzt einen Wert und veroeffentlicht ihn — so, wie der Zyklus es nach
    /// einem Takt tut.
    pub fn melden(&mut self, id: &str, wert: bool) {
        self.abbild
            .schreiben(&mut self.recht, &DatenpunktId::neu(id), Wert::Digital(wert));
        self.veroeffentlicher
            .veroeffentlichen(&mut self.abbild, &[], &ohne_antriebe());
    }

    /// Legt Antriebsstaende hin, wie der Zyklus sie nach einem Takt sammelt.
    ///
    /// `namen` benennt sie in derselben Reihenfolge — der Auf-Datenpunkt je
    /// Fahrpaar. Darueber findet die Oberflaeche ihren Stand wieder.
    pub fn antriebe_melden(
        &mut self,
        antriebe: &[ha_kern::verteilung::Antriebsstand],
        namen: &[&str],
    ) {
        let namen = Arc::new(namen.iter().map(|name| DatenpunktId::neu(*name)).collect());
        self.veroeffentlicher
            .veroeffentlichen(&mut self.abbild, antriebe, &namen);
    }
}

/// Immer derselbe leere Namensatz — ein neuer `Arc` sae eine Aenderung, wo
/// keine ist.
fn ohne_antriebe() -> Arc<Vec<DatenpunktId>> {
    static LEER: std::sync::OnceLock<Arc<Vec<DatenpunktId>>> = std::sync::OnceLock::new();
    Arc::clone(LEER.get_or_init(|| Arc::new(Vec::new())))
}

/// Wie [`bestueckung`], dazu ein analoger Stellausgang und ein analoger
/// Fuehler.
///
/// Beide Richtungen, weil die Endpunkte um die Grenzwerte genau zwischen ihnen
/// unterscheiden muessen: ein Fuehler hat nichts zu begrenzen, er misst, was
/// ist.
pub fn bestueckung_mit_analog() -> Vec<Kanalfund> {
    let mut funde = bestueckung();
    funde.push(Kanalfund {
        art: ha_kern::quelle::Kanalart::Analog {
            einheit: String::from("%"),
        },
        ..fund(3, 1, "EL4004", Leserichtung::Ausgang)
    });
    funde.push(Kanalfund {
        art: ha_kern::quelle::Kanalart::Analog {
            einheit: String::from("°C"),
        },
        ..fund(4, 1, "EL3204", Leserichtung::Eingang)
    });
    funde
}

/// Der analoge Stellausgang aus [`bestueckung_mit_analog`].
pub const ANALOGAUSGANG: &str = "mock.p3.k1";

/// Wie [`bestueckung`], mit zwei weiteren Ausgaengen.
///
/// Fuer Tests, die **zwei** Antriebe brauchen: woran ein Antriebsstand haengt,
/// sieht man erst, wenn es einen zweiten gibt, der sich davor schiebt.
pub fn bestueckung_mit_zwei_antrieben() -> Vec<Kanalfund> {
    let mut funde = bestueckung();
    funde.push(fund(2, 3, "EL2008", Leserichtung::Ausgang));
    funde.push(fund(2, 4, "EL2008", Leserichtung::Ausgang));
    funde
}

/// Der Takt, mit dem die Tests rechnen. Derselbe Wert wie in `ha-dienst`.
pub const TEST_TAKT: Duration = Duration::from_millis(5);

/// Baut aus Kanalfunden den Strang, den ein Scan dazu geliefert haette.
///
/// Die Testbestueckung entsteht von Hand als Liste von Kanaelen; ein echter
/// Scan liefert beides zusammen. Hier wird das Zweite aus dem Ersten
/// abgeleitet, damit die Angaben nicht auseinanderlaufen — mit der Einbusse,
/// dass ein Geraet **ohne** Kanaele so nicht entstehen kann. Genau dafuer gibt
/// es [`strang_mit_koppler`].
pub fn strang_aus(funde: &[Kanalfund]) -> Vec<Geraetefund> {
    let mut nach_position: BTreeMap<u16, Geraetefund> = BTreeMap::new();

    for fund in funde {
        let eintrag = nach_position
            .entry(fund.klemme.position)
            .or_insert_with(|| Geraetefund {
                position: fund.klemme.position,
                hersteller_id: 0,
                produkt_id: u32::from(fund.klemme.position),
                revision: fund.klemme.revision,
                hersteller: Some(fund.klemme.hersteller.clone()),
                typ: Some(fund.klemme.typ.clone()),
                eingangsbytes: 0,
                ausgangsbytes: 0,
                erkennung: Erkennung::Erkannt,
            });

        // Ein Bit je Kanal, aufgerundet auf ganze Byte — dieselbe Rechnung wie
        // an einer echten digitalen Klemme.
        match fund.richtung {
            Leserichtung::Eingang => {
                eintrag.eingangsbytes = usize::from(fund.kanal).div_ceil(8);
            }
            Leserichtung::Ausgang => {
                eintrag.ausgangsbytes = usize::from(fund.kanal).div_ceil(8);
            }
        }
    }

    nach_position.into_values().collect()
}

/// Ein Strang mit einem Koppler an Position 1 — dem Geraet ohne Prozessdaten,
/// das in keinem Kanalfund vorkommt und um dessentwillen es den Strang gibt.
pub fn strang_mit_koppler(funde: &[Kanalfund]) -> Vec<Geraetefund> {
    let mut strang = vec![Geraetefund {
        position: 1,
        hersteller_id: 2,
        produkt_id: 1100,
        revision: 0,
        hersteller: Some(String::from("Beckhoff")),
        typ: Some(String::from("EK1100")),
        eingangsbytes: 0,
        ausgangsbytes: 0,
        erkennung: Erkennung::Erkannt,
    }];
    strang.extend(strang_aus(funde));
    strang
}

pub fn aufbauen() -> Aufbau {
    aufbauen_mit(bestueckung())
}

pub fn aufbauen_mit(funde: Vec<Kanalfund>) -> Aufbau {
    let mut konfiguration =
        Konfiguration::im_speicher(Box::new(ha_api::stimmigkeit::stand_pruefen))
            .expect("Datenbank im Speicher");
    let bus_id = konfiguration
        .bus_sichern("mock", "Hausbus", "mock", None)
        .expect("Bus");
    let abgleich = konfiguration.abgleichen(bus_id, &funde).expect("Abgleich");
    konfiguration.scan_sichern(bus_id, &funde, 0).expect("Scan");
    let zuordnung = konfiguration
        .zuordnung_aufbauen(&QuellenId::neu("mock"), &funde)
        .expect("Zuordnung");

    let fahrpaare = ha_api::fahrpaare_aufbauen(&konfiguration).expect("Fahrpaare");
    let strang = strang_aus(&funde);

    let (abbild, recht) = kern_starten();
    let (absender, empfaenger) = befehlsqueue();
    let (standgeber, _posteingang) = konfigurationspost();
    let (verteiler, veroeffentlicher) = verteilung_starten();

    // Der Posteingang wird hier absichtlich fallen gelassen: die API muss auch
    // dann arbeiten, wenn der Zyklus nicht mehr zuhoert. Sie soll dem Nutzer
    // dann immer noch sagen koennen, was los ist.
    let aufsicht = Busaufsicht::neu();
    let scanauftrag = Scanauftrag::neu();
    // Die Schreibseite gehoert sonst dem Zyklus, den es hier nicht gibt. Ein
    // Test, der eine Ablehnung braucht, vermerkt sie ueber `Aufbau::ablehnungen`.
    let (ablehnungsbuch, ablehnungen) = ablehnungen_starten();
    let bedienwelt = Bedienwelt::neu(
        konfiguration,
        verteiler,
        Arc::new(Betriebszaehler::default()),
        absender,
        standgeber,
        Arc::clone(&scanauftrag),
        Arc::clone(&aufsicht),
        ablehnungsbuch,
        Bus {
            id: bus_id,
            quellen_id: String::from("mock"),
            takt: TEST_TAKT,
        },
        zuordnung,
        fahrpaare,
        funde,
        strang,
        abgleich,
    );

    Aufbau {
        bedienwelt,
        aufsicht,
        scanauftrag,
        ablehnungen,
        befehle: empfaenger,
        abbild,
        recht,
        veroeffentlicher,
    }
}
