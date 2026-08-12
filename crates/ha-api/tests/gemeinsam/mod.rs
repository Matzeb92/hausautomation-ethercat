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

use std::sync::Arc;

use axum::Router;

use ha_api::{Bedienwelt, Bus};
use ha_kern::befehl::{befehlsqueue, Befehl, Empfaenger};
use ha_kern::datenpunkt::{DatenpunktId, Kanaladresse, Leserichtung, QuellenId, Wert};
use ha_kern::quelle::{Busaufsicht, Kanalfund, Klemmenangabe, Scanauftrag};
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

    let (abbild, recht) = kern_starten();
    let (absender, empfaenger) = befehlsqueue();
    let (standgeber, _posteingang) = konfigurationspost();
    let (verteiler, veroeffentlicher) = verteilung_starten();

    // Der Posteingang wird hier absichtlich fallen gelassen: die API muss auch
    // dann arbeiten, wenn der Zyklus nicht mehr zuhoert. Sie soll dem Nutzer
    // dann immer noch sagen koennen, was los ist.
    let aufsicht = Busaufsicht::neu();
    let scanauftrag = Scanauftrag::neu();
    let bedienwelt = Bedienwelt::neu(
        konfiguration,
        verteiler,
        Arc::new(Betriebszaehler::default()),
        absender,
        standgeber,
        Arc::clone(&scanauftrag),
        Arc::clone(&aufsicht),
        Bus {
            id: bus_id,
            quellen_id: String::from("mock"),
        },
        zuordnung,
        fahrpaare,
        funde,
        abgleich,
    );

    Aufbau {
        bedienwelt,
        aufsicht,
        scanauftrag,
        befehle: empfaenger,
        abbild,
        recht,
        veroeffentlicher,
    }
}
