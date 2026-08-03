//! Gemeinsamer Aufbau fuer die Durchstich-Tests.
//!
//! Verdrahtet dieselben Teile in derselben Reihenfolge wie `main.rs`: Mock-Bus
//! scannen, Scan in die Datenbank, Zuordnung **aus der Datenbank** aufbauen,
//! Zyklus damit ausstatten. Was hier laeuft, laeuft im Betrieb genauso.
//!
//! Jede Testdatei ist ein eigenes Programm und benutzt nur einen Teil davon.

#![allow(dead_code)]

use std::sync::Arc;

use ha_kern::befehl::{befehlsqueue, Absender};
use ha_kern::quelle::{Busaufsicht, Kanalfund, Quelle, Scanauftrag};
use ha_kern::verteilung::{verteilung_starten, Betriebszaehler, Zustandsverteiler};
use ha_kern::zuordnung::{zuordnungspost, Zuordnung, Zuordnungsgeber};
use ha_kern::zustandsabbild::kern_starten;
use ha_konfiguration::Konfiguration;
use ha_laufzeit::{Ausstattung, Busregeln, Zyklus};
use ha_quellen::mock::{Bestueckung, Busschalter, Eingangsgeber, MockQuelle};
use ha_sicherheit::Sicherheitsschicht;

/// Erster Eingang und erster Ausgang der Beispielbestueckung: Klemme 1 ist die
/// Eingangsklemme mit 16 Kanaelen, Klemme 2 die Ausgangsklemme mit 8.
pub const EINGANG: &str = "mock.p1.k1";
pub const AUSGANG: &str = "mock.p2.k1";

pub struct Anlage {
    pub zyklus: Zyklus,
    pub absender: Absender,
    pub geber: Eingangsgeber,
    pub busschalter: Busschalter,
    pub aufsicht: Arc<Busaufsicht>,
    pub scanauftrag: Arc<Scanauftrag>,
    pub verteiler: Arc<Zustandsverteiler>,
    pub zuordnungsgeber: Zuordnungsgeber,
    pub zaehler: Arc<Betriebszaehler>,
    pub konfiguration: Konfiguration,
    pub bus_id: i64,
    pub funde: Vec<Kanalfund>,
    pub zuordnung: Zuordnung,
}

pub fn aufbauen() -> Anlage {
    aufbauen_mit(Busregeln::default())
}

/// Wie `aufbauen`, aber mit eigenen Busregeln — fuer Tests, die eine Stoerung
/// nicht in echter Zeit abwarten wollen.
pub fn aufbauen_mit(regeln: Busregeln) -> Anlage {
    let mut quelle = MockQuelle::neu("mock", &Bestueckung::beispiel());
    let geber = quelle.eingangsgeber();
    let busschalter = quelle.busschalter();
    let kennung = quelle.kennung();
    let funde = quelle.scannen().expect("Mock scannt immer erfolgreich");

    let mut konfiguration = Konfiguration::im_speicher().expect("Datenbank im Speicher");
    let bus_id = konfiguration
        .bus_sichern("mock", "Hausbus", "mock", None)
        .expect("Bus anlegen");
    konfiguration
        .scan_sichern(bus_id, &funde, 0)
        .expect("Scan sichern");
    let zuordnung = konfiguration
        .zuordnung_aufbauen(&kennung, &funde)
        .expect("Zuordnung aufbauen");

    let (abbild, schreibrecht) = kern_starten();
    let (absender, empfaenger) = befehlsqueue();
    let (zuordnungsgeber, zuordnungspost) = zuordnungspost();
    let (verteiler, veroeffentlicher) = verteilung_starten();
    let zaehler = Arc::new(Betriebszaehler::default());
    let aufsicht = Busaufsicht::neu();
    let scanauftrag = Scanauftrag::neu();

    let zyklus = Zyklus::neu(Ausstattung {
        quelle: Box::new(quelle),
        sicherheit: Sicherheitsschicht::neu(schreibrecht),
        abbild,
        befehle: empfaenger,
        zuordnung: zuordnung.clone(),
        zuordnungspost,
        veroeffentlicher,
        zaehler: Arc::clone(&zaehler),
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
        zuordnungsgeber,
        zaehler,
        konfiguration,
        bus_id,
        funde,
        zuordnung,
    }
}
