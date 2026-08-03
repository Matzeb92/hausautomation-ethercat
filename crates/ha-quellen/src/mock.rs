//! Simulierter Bus fuer Entwicklung und Tests.
//!
//! Zweck: Frontend-Entwicklung ohne Schaltschrank und automatisierte Tests der
//! Fachlogik und der Sicherheitsregeln.
//!
//! Die Bestueckung ist frei zusammenstellbar, Ausgaenge werden angenommen und
//! zurueckgemeldet, Eingaenge lassen sich ueber einen [`Eingangsgeber`] von
//! aussen ausloesen, und ueber den [`Busschalter`] laesst sich der Bus
//! ausfallen und zurueckkehren lassen. Simulierte Fahrzeiten kommen mit der
//! Phase, die sie braucht.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use ha_kern::datenpunkt::{Kanaladresse, Leserichtung, QuellenId, Wert};
use ha_kern::quelle::{Kanalfund, Klemmenangabe, Quelle, QuellenFehler, Quellenzustand};

/// Eine simulierte Klemme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Klemmenbestueckung {
    pub typ: String,
    pub richtung: Leserichtung,
    pub kanaele: u16,
}

impl Klemmenbestueckung {
    pub fn neu(typ: impl Into<String>, richtung: Leserichtung, kanaele: u16) -> Self {
        Self {
            typ: typ.into(),
            richtung,
            kanaele,
        }
    }
}

/// Die Klemmen des simulierten Strangs, in ihrer Reihenfolge.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bestueckung {
    klemmen: Vec<Klemmenbestueckung>,
}

impl Bestueckung {
    pub fn leer() -> Self {
        Self::default()
    }

    pub fn mit(mut self, klemme: Klemmenbestueckung) -> Self {
        self.klemmen.push(klemme);
        self
    }

    /// Eine brauchbare Vorgabe fuer Entwicklung ohne Schaltschrank: eine
    /// Eingangsklemme mit 16 Kanaelen, eine Ausgangsklemme mit 8.
    pub fn beispiel() -> Self {
        Self::leer()
            .mit(Klemmenbestueckung::neu("EL1809", Leserichtung::Eingang, 16))
            .mit(Klemmenbestueckung::neu("EL2008", Leserichtung::Ausgang, 8))
    }

    pub fn klemmen(&self) -> &[Klemmenbestueckung] {
        &self.klemmen
    }
}

/// Von aussen bedienbare Eingaenge: der Tastendruck, den es ohne Hardware
/// nicht gibt.
///
/// Klonbar und ueber Thread-Grenzen nutzbar — ein Test darf druecken, waehrend
/// der Zyklus in einem anderen Thread laeuft.
#[derive(Debug, Clone)]
pub struct Eingangsgeber {
    eingaenge: Arc<Mutex<BTreeMap<Kanaladresse, Wert>>>,
}

impl Eingangsgeber {
    /// Setzt einen Eingang. Wirksam wird er beim naechsten Buszyklus, genau wie
    /// ein echter Tastendruck erst mit dem naechsten Prozessdatentausch
    /// ankommt.
    pub fn setzen(&self, kanal: &Kanaladresse, wert: Wert) -> Result<(), QuellenFehler> {
        let mut eingaenge = sperren(&self.eingaenge);
        match eingaenge.get_mut(kanal) {
            Some(vorhanden) => {
                *vorhanden = wert;
                Ok(())
            }
            None => Err(QuellenFehler::UnbekannterKanal(kanal.clone())),
        }
    }
}

/// Laesst den simulierten Bus ausfallen und zurueckkehren.
///
/// Klonbar und ueber Thread-Grenzen nutzbar, genau wie der [`Eingangsgeber`]:
/// ein Test darf den Stecker ziehen, waehrend der Zyklus laeuft.
///
/// # Was hier nachgestellt wird
///
/// Ein stromloser Strang, ein gezogenes Kabel, ein Koppler, der neu startet.
/// Nach aussen sieht das so aus:
///
/// - [`Quelle::zyklus`] schlaegt fehl, solange der Bus fort ist.
/// - [`Quelle::scannen`] schlaegt ebenfalls fehl — es gibt nichts zu finden.
/// - Nach der Rueckkehr laeuft beides wieder.
///
/// **Wurde waehrenddessen umgebaut, bleibt der Zyklus fehlerhaft, bis einmal
/// gescannt wurde.** Das ist keine Schikane, sondern die Nachbildung des
/// Arbeitszaehlers: ein EtherCAT-Zyklus gelingt nur, wenn die Geraete
/// antworten, die beim Aufbau der Gruppe da waren. Ein Mock, der hier
/// grosszuegiger waere als die Wirklichkeit, machte jeden Test wertlos, der
/// auf ihm aufsetzt.
#[derive(Debug, Clone)]
pub struct Busschalter {
    ausgefallen: Arc<AtomicBool>,
    umbau: Arc<Mutex<Option<Bestueckung>>>,
    umbau_offen: Arc<AtomicBool>,
}

impl Busschalter {
    /// Der Bus antwortet nicht mehr.
    pub fn ausfallen(&self) {
        self.ausgefallen.store(true, Ordering::SeqCst);
    }

    /// Der Bus ist wieder da, unveraendert bestueckt.
    pub fn zurueckkehren(&self) {
        self.ausgefallen.store(false, Ordering::SeqCst);
    }

    /// Der Bus ist wieder da — mit anderer Bestueckung als vorher.
    ///
    /// Wirksam wird sie erst mit dem naechsten Scan. Bis dahin scheitert der
    /// Zyklus: die Gruppe, mit der er faehrt, gibt es so nicht mehr.
    pub fn zurueckkehren_mit(&self, bestueckung: Bestueckung) {
        *sperren(&self.umbau) = Some(bestueckung);
        self.umbau_offen.store(true, Ordering::SeqCst);
        self.ausgefallen.store(false, Ordering::SeqCst);
    }
}

fn bus_fort() -> QuellenFehler {
    QuellenFehler::Zyklus(String::from("kein Gerät am Bus antwortet"))
}

/// Nimmt die Sperre und arbeitet auch nach einer Panik in einem anderen Thread
/// weiter: `into_inner` statt `unwrap`. Ein vergifteter Mutex haelt hier
/// hoechstens veraltete Eingangswerte — kein Grund, den Buszyklus mitzureissen.
fn sperren<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(gehalten) => gehalten,
        Err(vergiftet) => vergiftet.into_inner(),
    }
}

#[derive(Debug)]
pub struct MockQuelle {
    kennung: QuellenId,
    kanaele: Vec<Kanalfund>,
    /// Was die Steuerung geschrieben hat. Die simulierte Klemme uebernimmt es
    /// unveraendert und meldet es zurueck.
    ausgangsabbild: BTreeMap<Kanaladresse, Wert>,
    /// Stand der Eingaenge zum letzten Zyklus. Gehoert allein dem Zyklus und
    /// wird ohne Sperre gelesen.
    eingangsabbild: BTreeMap<Kanaladresse, Wert>,
    /// Von aussen gesetzte Eingaenge.
    ///
    /// Die Sperre steht hier **allein fuer die Testbarkeit**: nur so kann ein
    /// Test oder die Oberflaeche einen Tastendruck ausloesen, waehrend der
    /// Zyklus laeuft. Sie wird genau einmal je Takt genommen, unbestritten,
    /// und nur um die Werte in `eingangsabbild` zu kopieren — `lesen` und
    /// `schreiben` fassen sie nie an.
    ///
    /// Im echten EtherCAT-Adapter hat eine Sperre im Zyklus-Pfad **nichts zu
    /// suchen**: dort kommen die Eingaenge aus dem Prozessabbild des Masters,
    /// niemand schreibt von aussen hinein, und ein Warten auf ein Schloss
    /// waere genau die Blockade, die nach 100 ms die Klemmen-Watchdogs im
    /// ganzen Haus ausloest.
    eingaenge_von_aussen: Arc<Mutex<BTreeMap<Kanaladresse, Wert>>>,
    /// Der Bus antwortet nicht. Im Takt gelesen — ohne Sperre, weil im Takt
    /// keine noetig ist.
    ausgefallen: Arc<AtomicBool>,
    /// Eine andere Bestueckung wartet darauf, gescannt zu werden.
    umbau: Arc<Mutex<Option<Bestueckung>>>,
    /// Spiegel von `umbau.is_some()`, damit der Takt dafuer keine Sperre
    /// nehmen muss.
    umbau_offen: Arc<AtomicBool>,
    gescannt: bool,
    zyklen: u64,
}

/// Baut Kanaele und Prozessabbild aus einer Bestueckung.
///
/// Eigene Funktion, weil das nicht nur beim Anlegen gebraucht wird: nach einem
/// Umbau am ausgefallenen Bus entsteht beim naechsten Scan ein neues Abbild.
fn abbild_aufbauen(
    kennung: &QuellenId,
    bestueckung: &Bestueckung,
) -> (
    Vec<Kanalfund>,
    BTreeMap<Kanaladresse, Wert>,
    BTreeMap<Kanaladresse, Wert>,
) {
    let mut kanaele = Vec::new();
    let mut ausgangsabbild = BTreeMap::new();
    let mut eingangsabbild = BTreeMap::new();

    for (index, klemme) in bestueckung.klemmen().iter().enumerate() {
        // Position wie im Schaltschrank abgezaehlt: die erste Klemme ist 1.
        let position = index.saturating_add(1).min(u16::MAX as usize) as u16;

        // Kanalnummern ab 1, wie auf einer echten Klemme aufgedruckt, und
        // dieselbe Adressgrammatik wie beim EtherCAT-Adapter. Zwei Quellen
        // mit zwei Adress-Sprachen waeren genau die Unordnung, die spaeter
        // in der Konfigurationsdatenbank wehtut.
        for kanal in 1..=klemme.kanaele {
            let adresse = Kanaladresse::neu(format!("{kennung}.p{position}.k{kanal}"));

            // Definierter Zustand von Anfang an: alles aus.
            match klemme.richtung {
                Leserichtung::Ausgang => {
                    ausgangsabbild.insert(adresse.clone(), Wert::Digital(false));
                }
                Leserichtung::Eingang => {
                    eingangsabbild.insert(adresse.clone(), Wert::Digital(false));
                }
            }

            kanaele.push(Kanalfund {
                adresse,
                richtung: klemme.richtung,
                klemme: Klemmenangabe {
                    position,
                    hersteller: String::from("Mock"),
                    typ: klemme.typ.clone(),
                    revision: 0,
                },
                kanal,
            });
        }
    }

    (kanaele, ausgangsabbild, eingangsabbild)
}

impl MockQuelle {
    pub fn neu(kennung: impl Into<String>, bestueckung: &Bestueckung) -> Self {
        let kennung = QuellenId::neu(kennung);
        let (kanaele, ausgangsabbild, eingangsabbild) = abbild_aufbauen(&kennung, bestueckung);

        Self {
            kennung,
            kanaele,
            ausgangsabbild,
            eingaenge_von_aussen: Arc::new(Mutex::new(eingangsabbild.clone())),
            eingangsabbild,
            ausgefallen: Arc::new(AtomicBool::new(false)),
            umbau: Arc::new(Mutex::new(None)),
            umbau_offen: Arc::new(AtomicBool::new(false)),
            gescannt: false,
            zyklen: 0,
        }
    }

    /// Griff, um Eingaenge von aussen auszuloesen.
    pub fn eingangsgeber(&self) -> Eingangsgeber {
        Eingangsgeber {
            eingaenge: Arc::clone(&self.eingaenge_von_aussen),
        }
    }

    /// Griff, um den Bus ausfallen und zurueckkehren zu lassen.
    pub fn busschalter(&self) -> Busschalter {
        Busschalter {
            ausgefallen: Arc::clone(&self.ausgefallen),
            umbau: Arc::clone(&self.umbau),
            umbau_offen: Arc::clone(&self.umbau_offen),
        }
    }

    /// Anzahl gelaufener Zyklen — fuer Tests und Diagnose.
    pub fn zyklen(&self) -> u64 {
        self.zyklen
    }

    fn ausgefallen(&self) -> bool {
        self.ausgefallen.load(Ordering::SeqCst)
    }
}

impl Default for MockQuelle {
    fn default() -> Self {
        Self::neu("mock", &Bestueckung::beispiel())
    }
}

impl Quelle for MockQuelle {
    fn kennung(&self) -> QuellenId {
        self.kennung.clone()
    }

    fn zustand(&self) -> Quellenzustand {
        if self.ausgefallen() {
            Quellenzustand::Gestoert(bus_fort())
        } else if self.gescannt {
            Quellenzustand::Bereit
        } else {
            Quellenzustand::Unbekannt
        }
    }

    /// Scannt — und uebernimmt dabei einen Umbau, der am ausgefallenen Bus
    /// stattgefunden hat.
    ///
    /// Das ist die Stelle, an der eine veraenderte Bestueckung ueberhaupt
    /// sichtbar wird, genau wie beim echten Adapter: erst der Scan sagt, was
    /// jetzt am Strang haengt.
    fn scannen(&mut self) -> Result<Vec<Kanalfund>, QuellenFehler> {
        if self.ausgefallen() {
            return Err(bus_fort());
        }

        if let Some(bestueckung) = sperren(&self.umbau).take() {
            let (kanaele, ausgangsabbild, eingangsabbild) =
                abbild_aufbauen(&self.kennung, &bestueckung);
            self.kanaele = kanaele;
            self.ausgangsabbild = ausgangsabbild;
            *sperren(&self.eingaenge_von_aussen) = eingangsabbild.clone();
            self.eingangsabbild = eingangsabbild;
            self.umbau_offen.store(false, Ordering::SeqCst);
        }

        self.gescannt = true;
        Ok(self.kanaele.clone())
    }

    fn schreiben(&mut self, kanal: &Kanaladresse, wert: Wert) -> Result<(), QuellenFehler> {
        match self.ausgangsabbild.get_mut(kanal) {
            Some(vorhanden) => {
                *vorhanden = wert;
                Ok(())
            }
            None => Err(QuellenFehler::UnbekannterKanal(kanal.clone())),
        }
    }

    fn lesen(&self, kanal: &Kanaladresse) -> Option<Wert> {
        self.ausgangsabbild
            .get(kanal)
            .or_else(|| self.eingangsabbild.get(kanal))
            .copied()
    }

    fn zyklus(&mut self) -> Result<(), QuellenFehler> {
        if self.ausgefallen() {
            return Err(bus_fort());
        }

        // Nachbildung des Arbeitszaehlers: nach einem Umbau antworten nicht
        // mehr die Geraete, mit denen die Gruppe aufgebaut wurde. Der Zyklus
        // scheitert deshalb so lange, bis einmal gescannt wurde — und genau
        // dadurch fuehrt der Weg zurueck zwangslaeufig ueber den Abgleich.
        if self.umbau_offen.load(Ordering::SeqCst) {
            return Err(QuellenFehler::Zyklus(String::from(
                "Arbeitszähler stimmt nicht: am Bus hängt etwas anderes als beim letzten Scan",
            )));
        }

        // Der einzige Griff zur Sperre im ganzen Takt. Siehe die Begruendung
        // an `eingaenge_von_aussen`.
        let von_aussen = sperren(&self.eingaenge_von_aussen);
        for (adresse, wert) in von_aussen.iter() {
            if let Some(ziel) = self.eingangsabbild.get_mut(adresse) {
                *ziel = *wert;
            }
        }
        drop(von_aussen);

        self.zyklen = self.zyklen.saturating_add(1);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mock() -> MockQuelle {
        MockQuelle::neu(
            "mock",
            &Bestueckung::leer()
                .mit(Klemmenbestueckung::neu("EL1809", Leserichtung::Eingang, 2))
                .mit(Klemmenbestueckung::neu("EL2008", Leserichtung::Ausgang, 2)),
        )
    }

    #[test]
    fn scan_liefert_die_bestueckung() {
        let mut quelle = mock();

        assert_eq!(quelle.zustand(), Quellenzustand::Unbekannt);

        let funde = quelle.scannen().expect("Mock scannt immer erfolgreich");
        assert_eq!(funde.len(), 4);
        assert_eq!(funde[0].adresse, Kanaladresse::neu("mock.p1.k1"));
        assert_eq!(funde[0].richtung, Leserichtung::Eingang);
        assert_eq!(funde[3].adresse, Kanaladresse::neu("mock.p2.k2"));
        assert_eq!(funde[3].richtung, Leserichtung::Ausgang);
        assert_eq!(funde[3].klemme.typ, "EL2008");
        assert_eq!(quelle.zustand(), Quellenzustand::Bereit);
    }

    #[test]
    fn ausgang_wird_angenommen_und_zurueckgemeldet() {
        let mut quelle = mock();
        let ausgang = Kanaladresse::neu("mock.p2.k1");

        assert_eq!(quelle.lesen(&ausgang), Some(Wert::Digital(false)));
        assert_eq!(quelle.schreiben(&ausgang, Wert::Digital(true)), Ok(()));
        assert_eq!(quelle.lesen(&ausgang), Some(Wert::Digital(true)));
    }

    #[test]
    fn eingang_wirkt_erst_mit_dem_naechsten_zyklus() {
        let mut quelle = mock();
        let geber = quelle.eingangsgeber();
        let eingang = Kanaladresse::neu("mock.p1.k2");

        assert_eq!(geber.setzen(&eingang, Wert::Digital(true)), Ok(()));
        assert_eq!(quelle.lesen(&eingang), Some(Wert::Digital(false)));

        assert_eq!(quelle.zyklus(), Ok(()));
        assert_eq!(quelle.lesen(&eingang), Some(Wert::Digital(true)));
    }

    #[test]
    fn unbekannte_kanaele_werden_abgewiesen() {
        let mut quelle = mock();
        let erfunden = Kanaladresse::neu("mock.p9.k9");

        assert_eq!(
            quelle.schreiben(&erfunden, Wert::Digital(true)),
            Err(QuellenFehler::UnbekannterKanal(erfunden.clone()))
        );
        assert_eq!(quelle.lesen(&erfunden), None);
        assert_eq!(
            quelle
                .eingangsgeber()
                .setzen(&erfunden, Wert::Digital(true)),
            Err(QuellenFehler::UnbekannterKanal(erfunden))
        );
    }

    /// Der nachgestellte Busausfall: kein Zyklus, kein Scan.
    #[test]
    fn ein_ausgefallener_bus_liefert_nichts_mehr() {
        let mut quelle = mock();
        let schalter = quelle.busschalter();

        quelle.scannen().expect("der Bus steht");
        assert_eq!(quelle.zyklus(), Ok(()));

        schalter.ausfallen();
        assert!(quelle.zyklus().is_err(), "der Zyklus gelingt noch");
        assert!(quelle.scannen().is_err(), "der Scan gelingt noch");
        assert!(matches!(quelle.zustand(), Quellenzustand::Gestoert(_)));

        schalter.zurueckkehren();
        assert_eq!(quelle.zyklus(), Ok(()));
        assert_eq!(quelle.zustand(), Quellenzustand::Bereit);
    }

    /// Kommt der Bus anders bestueckt zurueck, gelingt der Zyklus erst wieder
    /// nach einem Scan — so verhaelt sich der Arbeitszaehler am echten Strang.
    ///
    /// Genau daran haengt, dass eine veraenderte Bestueckung nicht
    /// stillschweigend uebernommen wird: der Weg zurueck fuehrt zwingend ueber
    /// den Scan, und der Scan geht in den Abgleich.
    #[test]
    fn eine_veraenderte_bestueckung_verlangt_einen_scan() {
        let mut quelle = mock();
        let schalter = quelle.busschalter();
        schalter.ausfallen();

        schalter.zurueckkehren_mit(
            Bestueckung::leer()
                .mit(Klemmenbestueckung::neu("EL1809", Leserichtung::Eingang, 2))
                .mit(Klemmenbestueckung::neu("EL2008", Leserichtung::Ausgang, 2))
                .mit(Klemmenbestueckung::neu("EL2008", Leserichtung::Ausgang, 2)),
        );

        assert!(
            quelle.zyklus().is_err(),
            "der Zyklus laeuft weiter, als waere nichts geschehen"
        );

        let funde = quelle.scannen().expect("der Bus ist wieder da");
        assert_eq!(funde.len(), 6);
        assert_eq!(funde[5].adresse, Kanaladresse::neu("mock.p3.k2"));

        assert_eq!(quelle.zyklus(), Ok(()));
        // Die neue Klemme ist ab sofort bedienbar.
        assert_eq!(
            quelle.schreiben(&Kanaladresse::neu("mock.p3.k1"), Wert::Digital(true)),
            Ok(())
        );
    }

    /// Ein Ausgang ist kein Eingang: auf einen Ausgangskanal laesst sich von
    /// aussen nichts druecken.
    #[test]
    fn ausgaenge_lassen_sich_nicht_von_aussen_setzen() {
        let quelle = mock();
        let ausgang = Kanaladresse::neu("mock.p2.k1");

        assert_eq!(
            quelle.eingangsgeber().setzen(&ausgang, Wert::Digital(true)),
            Err(QuellenFehler::UnbekannterKanal(ausgang))
        );
    }
}
