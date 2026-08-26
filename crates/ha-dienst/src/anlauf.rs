//! Der Anlauf: den Bus scannen, wenn er antwortet — und weitermachen, wenn
//! nicht.
//!
//! # Warum ein fehlender Bus den Start nicht mehr beendet
//!
//! Faellt der Bus im **Betrieb** aus, ueberlebt der Prozess seit dem
//! Busausfall-Auftrag: das Band erscheint, die Oberflaeche bleibt bedienbar,
//! die Leiter holt den Bus selbsttaetig zurueck. Fehlte er beim **Start**,
//! starb der Prozess — und der zweite Fall ist der schlimmere.
//!
//! Nach einem Stromausfall kommt der Rechner hoch, die Klemmen brauchen
//! laenger, und der Bediener stand vor einer toten Adresse ohne jeden Hinweis.
//! Genau dann braucht er die Oberflaeche am dringendsten: um zu sehen, dass die
//! Steuerung lebt und woran es liegt.
//!
//! Beide Faelle laufen jetzt ueber denselben Weg. Der Adapter oeffnet sich
//! verzoegert beim ersten Scan, ein gescheiterter Scan erklaert eine Stoerung
//! wie jede andere, und die Leiter in `ha-laufzeit` versucht es weiter — ohne
//! zu wissen, ob sie einen Socket zum ersten Mal herstellt oder einen Strang
//! zurueckholt.
//!
//! # Wo die Grenze liegt
//!
//! Was **von selbst zurueckkommt**, beendet den Prozess nicht: fehlende
//! Schnittstelle, ausgeschaltete Karte, fehlende Rechte, schweigender Bus.
//!
//! Was den Betrieb grundsaetzlich unmoeglich macht, beendet ihn weiterhin —
//! und das steht in `main.rs`, weil es vor diesem Modul geschieht: eine belegte
//! Adresse (der Riegel gegen zwei Master an einem Strang) und eine Datenbank,
//! die sich nicht oeffnen laesst. Ohne Konfiguration waere die Oberflaeche eine
//! Attrappe, in der jede Seite scheitert.
//!
//! Ein dritter Fall entscheidet sich erst spaeter: laesst sich der Adapter
//! **grundsaetzlich nicht mehr** herstellen, weil der Rahmenspeicher von
//! `ethercrab` verbraucht ist, meldet die Quelle `QuellenFehler::Endgueltig`,
//! und der Buszyklus beendet den Prozess. Das faellt hier bewusst nicht auf:
//! auf diesem Weg bekommt der Bediener den Grund noch ins Busband, bevor der
//! Neustart kommt.

use std::collections::BTreeMap;

use ha_kern::analog::Analoggrenzen;
use ha_kern::datenpunkt::{DatenpunktId, QuellenId};
use ha_kern::fahrpaar::Fahrpaare;
use ha_kern::fahrstrecke::Positionslage;
use ha_kern::quelle::{Busaufsicht, Quelle, QuellenFehler, Scanauftrag, Scanfund};
use ha_kern::verknuepfung::Verknuepfungen;
use ha_kern::zuordnung::Zuordnung;
use ha_konfiguration::{Abgleich, KonfigFehler, Konfiguration};

/// Womit die Anlage in den Betrieb geht.
pub struct Anlauf {
    /// Kanaele und Strang aus dem Start-Scan.
    pub fund: Scanfund,
    pub abgleich: Abgleich,
    pub zuordnung: Zuordnung,
    /// Die Verknuepfungen aus der Datenbank.
    ///
    /// Sie haengen **nicht** am Scan: eine Verknuepfung, deren Kanal gerade
    /// nicht am Bus ist, kostet nichts, weil ihr Eingang dann keinen Wert hat.
    /// Damit gilt der Wandschalter ab dem ersten Takt — auch nach einem
    /// Stromausfall, bei dem der Rechner vor den Klemmen oben ist.
    pub verknuepfungen: Verknuepfungen,
    /// Die gegenlaeufigen Paare aus der Datenbank.
    ///
    /// Ebenfalls unabhaengig vom Scan, und hier wiegt das schwerer als bei den
    /// Verknuepfungen: die Richtungsverriegelung muss ab dem **ersten** Takt
    /// gelten. Kaemen die Paare erst mit der ersten Umkonfiguration, waere ein
    /// frisch gestartetes System genau so lange unverriegelt, bis jemand
    /// zufaellig etwas speichert.
    pub fahrpaare: Fahrpaare,
    /// Die Bereiche der Analogausgaenge, wie sie beim Start in der Datenbank
    /// stehen — Sicherheitsregel 5 ab dem ersten Takt.
    pub grenzen: Analoggrenzen,
    /// Wo die Antriebe beim letzten Lauf standen — und wo nicht, warum nicht.
    ///
    /// Die begruendete Ausnahme von Sicherheitsregel 4: ein Antrieb, den
    /// niemand von Hand verstellen kann, steht beim Start noch dort, wo er
    /// zuletzt stand — auch, wenn er beim Speichern gerade fuhr, denn die
    /// Klemme hat ihn nach 100 ms abgeschaltet. Welche Bedingungen halten
    /// muessen und wie gross der Zuschlag ausfaellt, sagt
    /// `ha_api::startlagen_lesen` — hier kommt nur das Ergebnis an.
    ///
    /// Ebenfalls unabhaengig vom Scan, aus demselben Grund wie die Fahrpaare:
    /// die Position gehoert dem Geraet und nicht der Klemme.
    pub startlagen: BTreeMap<DatenpunktId, Positionslage>,
    /// Gesetzt, wenn der Bus beim Start nicht erreichbar war. Dann sind die
    /// Kanaele eine Erinnerung aus der Datenbank und kein Messergebnis — und
    /// der Strang ist leer, denn ihn hat niemand gesehen.
    pub fehler: Option<QuellenFehler>,
}

/// Scannt den Bus und stellt zusammen, womit der Betrieb beginnt.
///
/// Gibt `Err` nur bei einem Datenbankfehler zurueck — der beendet den Prozess,
/// ein fehlender Bus nicht.
///
/// # Was bei einem gescheiterten Scan **nicht** passiert
///
/// **Nicht gesichert.** `scan_sichern` bekommt kein leeres Ergebnis zu sehen.
/// Es loescht zwar nie, wuerde aber `zuletzt_gescannt` fortschreiben und damit
/// einen Scan behaupten, den es nicht gab.
///
/// **Nicht abgeglichen.** Ein Abgleich gegen einen Bus, den niemand gesehen
/// hat, faende jede benannte Klemme als "fehlt" — eine Wand aus Befunden, die
/// nichts ueber die Anlage aussagt, sondern nur ueber die Netzwerkkarte. Bis
/// zum ersten gelungenen Scan bleibt er leer; die Bedien-Welt ersetzt ihn,
/// sobald die Leiter Funde liefert.
///
/// **Kein Ergebnis gemeldet.** Der [`Scanauftrag`] bleibt unberuehrt, damit der
/// erste **echte** Scan als neuer Stand auffaellt und in Datenbank, Abgleich
/// und Zuordnung einlaeuft.
pub fn anlaufen(
    quelle: &mut dyn Quelle,
    konfiguration: &mut Konfiguration,
    aufsicht: &Busaufsicht,
    scanauftrag: &Scanauftrag,
    bus_id: i64,
    kennung: &QuellenId,
    zeitpunkt: i64,
) -> Result<Anlauf, KonfigFehler> {
    let fehler = match quelle.scannen() {
        Ok(fund) => {
            // Erst vergleichen, dann sichern: danach waere die Konfiguration
            // angeglichen und der Abgleich faende naturgemaess keine Abweichung
            // mehr.
            let abgleich = konfiguration.abgleichen(bus_id, &fund.kanaele)?;
            konfiguration.scan_sichern(bus_id, &fund.kanaele, zeitpunkt)?;
            let zuordnung = konfiguration.zuordnung_aufbauen(kennung, &fund.kanaele)?;

            // Damit ein spaeter angeforderter Scan an einem Stand ansetzt, der
            // schon einmal gemeldet wurde.
            scanauftrag.ergebnis_melden(fund.clone(), None);

            return Ok(Anlauf {
                fund,
                abgleich,
                zuordnung,
                verknuepfungen: konfiguration.verknuepfungen_aufbauen()?,
                fahrpaare: ha_api::fahrpaare_aufbauen(konfiguration)?,
                grenzen: ha_api::analoggrenzen_aufbauen(konfiguration)?,
                startlagen: ha_api::startlagen_lesen(konfiguration)?,
                fehler: None,
            });
        }
        Err(fehler) => fehler,
    };

    // Die Zuordnung kommt aus dem zuletzt gespeicherten Scan. Ohne sie stuende
    // die Oberflaeche mit null Datenpunkten da — ein leeres Haus, kaum besser
    // als eine tote Adresse. So ist der Anblick derselbe wie bei einer Stoerung
    // im Betrieb: alle Geraete da, alle Istwerte unbekannt, der Grund im Band.
    let funde = konfiguration.letzter_scan(bus_id)?;
    let zuordnung = konfiguration.zuordnung_aufbauen(kennung, &funde)?;

    // Ab der ersten Sekunde gestoert — nicht erst, wenn der Zyklus es
    // bemerkt hat. Das Band steht damit, bevor der erste Browser fragt.
    aufsicht.stoerung_erklaert(&fehler);

    Ok(Anlauf {
        // Kanaele ja, Strang nein. Die Kanaele stehen in der Datenbank, weil
        // der Nutzer sie benannt hat — der Strang steht dort nicht, denn er ist
        // eine Beobachtung und keine Konfiguration. Ihn aus den gespeicherten
        // Kanaelen zurueckzurechnen hiesse, einen Schaltschrank zu zeigen, den
        // gerade niemand gesehen hat; die Diagnose sagt stattdessen, dass noch
        // nicht gescannt wurde.
        fund: Scanfund {
            kanaele: funde,
            geraete: Vec::new(),
        },
        abgleich: Abgleich::default(),
        zuordnung,
        verknuepfungen: konfiguration.verknuepfungen_aufbauen()?,
        fahrpaare: ha_api::fahrpaare_aufbauen(konfiguration)?,
        grenzen: ha_api::analoggrenzen_aufbauen(konfiguration)?,
        startlagen: ha_api::startlagen_lesen(konfiguration)?,
        fehler: Some(fehler),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use ha_kern::quelle::Kanalfund;
    use ha_quellen::mock::{Bestueckung, MockQuelle};

    /// Eine Anlage, die schon einmal gescannt und benannt wurde — der Stand,
    /// den ein Rechner nach dem Stromausfall vorfindet.
    fn eingerichtete_anlage() -> (Konfiguration, i64, QuellenId, Vec<Kanalfund>) {
        let mut quelle = MockQuelle::neu("mock", &Bestueckung::beispiel());
        let kennung = quelle.kennung();
        let funde = quelle.scannen().expect("der Mock scannt").kanaele;

        let mut konfiguration =
            Konfiguration::im_speicher(Box::new(ha_api::stimmigkeit::stand_pruefen))
                .expect("Datenbank im Speicher");
        let bus_id = konfiguration
            .bus_sichern("mock", "Hausbus", "mock", None)
            .expect("Bus anlegen");
        konfiguration
            .scan_sichern(bus_id, &funde, 1000)
            .expect("Scan sichern");
        konfiguration
            .zuordnung_setzen("mock.p2.k1", "licht.kueche", Some("Küche"))
            .expect("benennen");

        (konfiguration, bus_id, kennung, funde)
    }

    fn zuletzt_gescannt(konfiguration: &Konfiguration) -> Option<i64> {
        konfiguration.busse().expect("Busse lesen")[0].zuletzt_gescannt
    }

    #[test]
    fn ein_gelungener_scan_laeuft_wie_bisher() {
        let (mut konfiguration, bus_id, kennung, _) = eingerichtete_anlage();
        let mut quelle = MockQuelle::neu("mock", &Bestueckung::beispiel());
        let aufsicht = Busaufsicht::neu();
        let scanauftrag = Scanauftrag::neu();

        let anlauf = anlaufen(
            &mut quelle,
            &mut konfiguration,
            &aufsicht,
            &scanauftrag,
            bus_id,
            &kennung,
            2000,
        )
        .expect("Datenbank in Ordnung");

        assert!(anlauf.fehler.is_none());
        assert!(!aufsicht.gestoert());
        assert!(!anlauf.fund.kanaele.is_empty());
        assert_eq!(zuletzt_gescannt(&konfiguration), Some(2000));
        // Der Stand ist gemeldet, damit ein spaeterer Scan als neuer auffaellt.
        assert_eq!(scanauftrag.stand(), 1);
    }

    /// Der Fall aus dem Betrieb: der Rechner ist nach dem Stromausfall schneller
    /// oben als die Klemmen.
    #[test]
    fn ohne_bus_kommt_die_anlage_trotzdem_hoch() {
        let (mut konfiguration, bus_id, kennung, funde) = eingerichtete_anlage();
        let mut quelle = MockQuelle::neu("mock", &Bestueckung::beispiel());
        quelle.busschalter().ausfallen();
        let aufsicht = Busaufsicht::neu();
        let scanauftrag = Scanauftrag::neu();

        let anlauf = anlaufen(
            &mut quelle,
            &mut konfiguration,
            &aufsicht,
            &scanauftrag,
            bus_id,
            &kennung,
            2000,
        )
        .expect("die Datenbank ist in Ordnung, nur der Bus nicht");

        // Das Band steht, mit dem Grund.
        assert!(anlauf.fehler.is_some());
        let stand = aufsicht.stand();
        assert!(stand.gestoert, "die Stoerung wurde nicht erklaert");
        assert!(stand.letzter_grund.is_some(), "der Grund fehlt");

        // Und das Haus steht: dieselben Kanaele wie beim letzten Scan.
        assert_eq!(anlauf.fund.kanaele.len(), funde.len());
        assert!(
            anlauf
                .zuordnung
                .eintrag(&ha_kern::datenpunkt::DatenpunktId::neu("licht.kueche"))
                .is_some(),
            "der benannte Datenpunkt fehlt — die Oberflaeche waere leer"
        );
    }

    /// Ein gescheiterter Scan darf den gespeicherten Stand nicht anfassen.
    /// Sonst behauptete die Anlage einen Scan, den es nie gab.
    #[test]
    fn ein_gescheiterter_scan_wird_nicht_gesichert() {
        let (mut konfiguration, bus_id, kennung, _) = eingerichtete_anlage();
        let mut quelle = MockQuelle::neu("mock", &Bestueckung::beispiel());
        quelle.busschalter().ausfallen();
        let aufsicht = Busaufsicht::neu();
        let scanauftrag = Scanauftrag::neu();

        anlaufen(
            &mut quelle,
            &mut konfiguration,
            &aufsicht,
            &scanauftrag,
            bus_id,
            &kennung,
            2000,
        )
        .expect("die Datenbank ist in Ordnung");

        assert_eq!(
            zuletzt_gescannt(&konfiguration),
            Some(1000),
            "der Zeitpunkt des letzten echten Scans wurde ueberschrieben"
        );
        assert_eq!(
            scanauftrag.stand(),
            0,
            "ein Ergebnis wurde gemeldet — der erste echte Scan fiele nicht mehr auf"
        );
    }

    /// Ohne Bus gibt es nichts abzugleichen. Ein Abgleich gegen nichts faende
    /// jede Klemme als fehlend und saehe aus wie eine ausgebaute Anlage.
    #[test]
    fn ohne_bus_gibt_es_keine_befunde() {
        let (mut konfiguration, bus_id, kennung, _) = eingerichtete_anlage();
        let mut quelle = MockQuelle::neu("mock", &Bestueckung::beispiel());
        quelle.busschalter().ausfallen();
        let aufsicht = Busaufsicht::neu();
        let scanauftrag = Scanauftrag::neu();

        let anlauf = anlaufen(
            &mut quelle,
            &mut konfiguration,
            &aufsicht,
            &scanauftrag,
            bus_id,
            &kennung,
            2000,
        )
        .expect("die Datenbank ist in Ordnung");

        assert!(anlauf.abgleich.befunde.is_empty());
        assert!(!anlauf.abgleich.beanstandet());
    }
}
