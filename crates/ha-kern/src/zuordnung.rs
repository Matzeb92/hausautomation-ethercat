//! Zuordnung: welcher Datenpunkt haengt an welchem Kanal welcher Quelle.
//!
//! Das Verzeichnis, das der Buszyklus abfaehrt. Es ist die einzige Stelle, an
//! der ein vom Nutzer vergebener Name (`licht.kueche`) auf eine von der Quelle
//! vergebene Adresse trifft. Beide Seiten bleiben dadurch unabhaengig: die
//! Quelle kennt keine Nutzernamen, der Datenpunkt kennt keine Klemme. Benennt
//! der Nutzer spaeter in der Oberflaeche um, aendert sich hier ein Schluessel
//! und sonst nichts.
//!
//! # Woher das Verzeichnis kommt
//!
//! Aus zwei Quellen, und die Trennung ist wichtig:
//!
//! - Was der Nutzer **benannt** hat, steht in der Konfigurationsdatenbank und
//!   wird von `ha-konfiguration` eingetragen.
//! - Jeder gefundene Kanal **ohne** Namen kommt ueber
//!   [`Zuordnung::unbenannte_uebernehmen`] dazu und traegt seine Kanaladresse
//!   als Namen.
//!
//! Damit gilt: **jeder gefundene Kanal hat genau einen Datenpunkt.** Ein frisch
//! gescannter Schaltschrank ist ab dem ersten Takt vollstaendig bedienbar — man
//! muss ihn zum Einmessen nicht erst benennen, und das Benennen ist danach eine
//! Umbenennung, kein Freischalten. Ein unbenannter Datenpunkt ist dabei ein
//! ganz gewoehnlicher: derselbe Befehlsweg, derselbe Sollzustand, dieselbe
//! Sicherheitsschicht. Es gibt keinen Einmessmodus.
//!
//! Was **nicht** gefunden wurde, steht hier nicht — auch dann nicht, wenn der
//! Nutzer es benannt hat. Sonst liefe der Zyklus in jedem Takt in einen
//! `UnbekannterKanal` und eine einzige ausgefallene Klemme legte die ganze
//! Anlage still. In der Konfiguration bleibt der Name selbstverstaendlich
//! stehen.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;
use std::sync::mpsc::{self, Receiver, Sender};

use crate::analog::Analoggrenzen;
use crate::datenpunkt::{Datenpunkt, DatenpunktId, Kanaladresse, Leserichtung, QuellenId};
use crate::fahrpaar::Fahrpaare;
use crate::quelle::Kanalfund;
use crate::verknuepfung::Verknuepfungen;
use crate::zustandsabbild::Zustandsabbild;

/// Wo ein Datenpunkt physisch haengt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Eintrag {
    pub quelle: QuellenId,
    pub adresse: Kanaladresse,
    pub richtung: Leserichtung,
}

#[derive(Debug, Default, Clone)]
pub struct Zuordnung {
    eintraege: BTreeMap<DatenpunktId, Eintrag>,
}

impl Zuordnung {
    pub fn leer() -> Self {
        Self::default()
    }

    /// Nimmt einen Datenpunkt auf. Ein vorhandener Eintrag wird ersetzt und
    /// zurueckgegeben.
    pub fn aufnehmen(&mut self, id: DatenpunktId, eintrag: Eintrag) -> Option<Eintrag> {
        self.eintraege.insert(id, eintrag)
    }

    pub fn eintrag(&self, id: &DatenpunktId) -> Option<&Eintrag> {
        self.eintraege.get(id)
    }

    pub fn alle(&self) -> impl Iterator<Item = (&DatenpunktId, &Eintrag)> {
        self.eintraege.iter()
    }

    /// Nur die Ausgaenge — das, was der Zyklus zur Quelle hinunterschreibt.
    pub fn ausgaenge(&self) -> impl Iterator<Item = (&DatenpunktId, &Eintrag)> {
        self.eintraege.iter().filter(|(_, eintrag)| {
            // Ausdrueckliches match statt `== Ausgang`: eine dritte Richtung
            // soll hier einen Uebersetzungsfehler ausloesen, damit jemand
            // entscheidet, ob der Zyklus sie schreiben muss.
            match eintrag.richtung {
                Leserichtung::Ausgang => true,
                Leserichtung::Eingang => false,
            }
        })
    }

    pub fn anzahl(&self) -> usize {
        self.eintraege.len()
    }

    /// Nimmt jeden gefundenen Kanal auf, der noch keinen Datenpunkt traegt.
    /// Seine Id ist dann seine Kanaladresse.
    ///
    /// Aufzurufen **nach** den benannten Eintraegen aus der Konfiguration: was
    /// der Nutzer benannt hat, behaelt seinen Namen, alles uebrige wird unter
    /// seiner Adresse bedienbar. Damit ist ein frisch gescannter Schaltschrank
    /// sofort einmessbar, ohne dass jemand benennen muesste, was er noch nicht
    /// kennt.
    ///
    /// Traegt ein benannter Datenpunkt zufaellig den Namen der Adresse eines
    /// anderen Kanals, gewinnt der benannte und der andere Kanal bekommt
    /// keinen Datenpunkt. Das darf gar nicht erst vorkommen — `ha-konfiguration`
    /// weist solche Namen beim Anlegen und beim Import zurueck.
    pub fn unbenannte_uebernehmen(&mut self, quelle: &QuellenId, funde: &[Kanalfund]) {
        let belegt: BTreeSet<&Kanaladresse> = self
            .eintraege
            .values()
            .filter(|eintrag| &eintrag.quelle == quelle)
            .map(|eintrag| &eintrag.adresse)
            .collect();
        let unbenannt: Vec<&Kanalfund> = funde
            .iter()
            .filter(|fund| !belegt.contains(&fund.adresse))
            .collect();

        for fund in unbenannt {
            let id = DatenpunktId::neu(fund.adresse.text());
            if self.eintraege.contains_key(&id) {
                continue;
            }
            self.aufnehmen(
                id,
                Eintrag {
                    quelle: quelle.clone(),
                    adresse: fund.adresse.clone(),
                    richtung: fund.richtung,
                },
            );
        }
    }

    /// Baut die Datenpunktsicht fuer Diagnose und Oberflaeche.
    ///
    /// Allokiert — gehoert in die Bedien-Welt, nicht in den Takt.
    pub fn datenpunkte<'a>(
        &'a self,
        abbild: &'a Zustandsabbild,
    ) -> impl Iterator<Item = Datenpunkt> + 'a {
        self.eintraege.iter().map(|(id, eintrag)| Datenpunkt {
            id: id.clone(),
            wert: abbild.lesen(id),
            richtung: eintrag.richtung,
            quelle: eintrag.quelle.clone(),
            adresse: eintrag.adresse.clone(),
        })
    }
}

/// Alles, was der Zyklus aus der Konfiguration des Nutzers braucht.
///
/// # Warum alles zusammen reist und nicht in mehreren Posten
///
/// Eine [`Verknuepfung`](crate::verknuepfung::Verknuepfung) nennt Datenpunkte
/// beim Namen, ein [`Fahrpaar`](crate::fahrpaar::Fahrpaar) ebenso, und die
/// Namen vergibt die Zuordnung. Kaemen sie getrennt an, gaebe es ein Fenster
/// von einem oder mehreren Takten, in dem eine Verknuepfung auf einen
/// Datenpunkt zeigt, den es unter diesem Namen gerade nicht gibt — nach einer
/// Umbenennung genau der Moment, in dem der Nutzer hinsieht. Bei einem
/// Fahrpaar waere dieses Fenster ein Antrieb ohne Verriegelung.
///
/// Zusammen ist es ein einziger Zeigertausch: entweder gilt der alte Stand
/// ganz oder der neue ganz.
#[derive(Debug, Default, Clone)]
pub struct Konfigurationsstand {
    pub zuordnung: Zuordnung,
    pub verknuepfungen: Verknuepfungen,
    pub fahrpaare: Fahrpaare,
    /// Die Bereiche, auf die Analogausgaenge gekappt werden.
    pub grenzen: Analoggrenzen,
}

/// Sendeseite fuer einen neuen Konfigurationsstand. Klonbar, gehoert der
/// Bedien-Welt.
#[derive(Debug, Clone)]
pub struct Standgeber(Sender<Konfigurationsstand>);

/// Empfangsseite. Genau eine, im Echtzeit-Thread.
#[derive(Debug)]
pub struct Standposteingang(Receiver<Konfigurationsstand>);

/// Der Weg, auf dem eine geaenderte Konfiguration in den laufenden Zyklus
/// kommt.
///
/// Wie bei der Befehlsqueue: der Zyklus holt ab, ohne zu warten. Die
/// Bedien-Welt baut den neuen Stand fertig aus der Datenbank und schickt ihn
/// als Ganzes — der Zyklus faengt nie an, selbst nachzuschlagen.
pub fn konfigurationspost() -> (Standgeber, Standposteingang) {
    let (sender, receiver) = mpsc::channel();
    (Standgeber(sender), Standposteingang(receiver))
}

impl Standgeber {
    pub fn senden(&self, stand: Konfigurationsstand) -> Result<(), ZuordnungFehler> {
        self.0
            .send(stand)
            .map_err(|_| ZuordnungFehler::EmpfaengerFort)
    }
}

impl Standposteingang {
    /// Holt den zuletzt gesendeten Stand, ohne zu warten.
    ///
    /// Liegen mehrere vor, gilt der neueste; die aelteren werden verworfen.
    /// Zwischenstaende einer Konfiguration nacheinander abzufahren haette
    /// keinen Wert — der Nutzer will den Stand, den er zuletzt gespeichert hat.
    pub fn abholen(&self) -> Option<Konfigurationsstand> {
        let mut neuester = None;
        while let Ok(stand) = self.0.try_recv() {
            neuester = Some(stand);
        }
        neuester
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZuordnungFehler {
    /// Die Echtzeit-Welt nimmt keine Zuordnung mehr entgegen.
    EmpfaengerFort,
}

impl fmt::Display for ZuordnungFehler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmpfaengerFort => write!(f, "Echtzeit-Welt nimmt keine Zuordnung mehr entgegen"),
        }
    }
}

impl Error for ZuordnungFehler {}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::datenpunkt::Wert;
    use crate::quelle::{Kanalart, Klemmenangabe};
    use crate::zustandsabbild::kern_starten;

    fn fund(adresse: &str, richtung: Leserichtung) -> Kanalfund {
        Kanalfund {
            adresse: Kanaladresse::neu(adresse),
            art: Kanalart::Digital,
            richtung,
            klemme: Klemmenangabe {
                position: 1,
                hersteller: String::from("Test"),
                typ: String::from("T1"),
                revision: 0,
            },
            kanal: 1,
        }
    }

    #[test]
    fn unbenannte_kanaele_werden_unter_ihrer_adresse_bedienbar() {
        let mut zuordnung = Zuordnung::leer();
        let quelle = QuellenId::neu("mock");

        zuordnung.unbenannte_uebernehmen(
            &quelle,
            &[
                fund("mock.p1.k1", Leserichtung::Eingang),
                fund("mock.p2.k1", Leserichtung::Ausgang),
            ],
        );

        assert_eq!(zuordnung.anzahl(), 2);
        assert_eq!(zuordnung.ausgaenge().count(), 1);

        let eintrag = zuordnung.eintrag(&DatenpunktId::neu("mock.p2.k1"));
        assert_eq!(
            eintrag.map(|eintrag| eintrag.richtung),
            Some(Leserichtung::Ausgang)
        );
    }

    /// Der Fall aus dem Alltag: ein Kanal ist benannt, die uebrigen fuenfzehn
    /// sind es nicht. Beide Sorten muessen nebeneinander bedienbar sein, und
    /// der benannte darf nicht doppelt auftauchen.
    #[test]
    fn benannte_und_unbenannte_stehen_nebeneinander() {
        let mut zuordnung = Zuordnung::leer();
        let quelle = QuellenId::neu("mock");
        let funde = [
            fund("mock.p2.k1", Leserichtung::Ausgang),
            fund("mock.p2.k2", Leserichtung::Ausgang),
        ];

        // So traegt `ha-konfiguration` ein, was der Nutzer benannt hat.
        zuordnung.aufnehmen(
            DatenpunktId::neu("licht.kueche"),
            Eintrag {
                quelle: quelle.clone(),
                adresse: Kanaladresse::neu("mock.p2.k1"),
                richtung: Leserichtung::Ausgang,
            },
        );
        zuordnung.unbenannte_uebernehmen(&quelle, &funde);

        assert_eq!(zuordnung.anzahl(), 2);
        assert!(zuordnung
            .eintrag(&DatenpunktId::neu("licht.kueche"))
            .is_some());
        assert!(zuordnung
            .eintrag(&DatenpunktId::neu("mock.p2.k2"))
            .is_some());
        // Der benannte Kanal taucht nicht zusaetzlich unter seiner Adresse auf
        // — sonst haette derselbe Ausgang zwei Sollwerte.
        assert!(zuordnung
            .eintrag(&DatenpunktId::neu("mock.p2.k1"))
            .is_none());
    }

    #[test]
    fn konfigurationspost_liefert_den_neuesten_stand() {
        let (geber, posteingang) = konfigurationspost();
        assert!(posteingang.abholen().is_none());

        for adresse in ["mock.p1.k1", "mock.p1.k2", "mock.p1.k3"] {
            let mut zuordnung = Zuordnung::leer();
            zuordnung.unbenannte_uebernehmen(
                &QuellenId::neu("mock"),
                &[fund(adresse, Leserichtung::Eingang)],
            );
            assert_eq!(
                geber.senden(Konfigurationsstand {
                    zuordnung,
                    grenzen: Default::default(),
                    verknuepfungen: Verknuepfungen::leer(),
                    fahrpaare: Fahrpaare::leer(),
                }),
                Ok(())
            );
        }

        let abgeholt = posteingang.abholen().expect("drei Staende gesendet");
        assert!(abgeholt
            .zuordnung
            .eintrag(&DatenpunktId::neu("mock.p1.k3"))
            .is_some());
        assert!(posteingang.abholen().is_none());
    }

    /// Zuordnung und Verknuepfungen wechseln gemeinsam. Getrennt gaebe es ein
    /// Fenster, in dem eine Verknuepfung auf einen Namen zeigt, den es gerade
    /// nicht gibt.
    #[test]
    fn der_stand_traegt_beides_zusammen() {
        use crate::verknuepfung::{Eingangsart, Verknuepfung};

        let (geber, posteingang) = konfigurationspost();
        let mut zuordnung = Zuordnung::leer();
        zuordnung.aufnehmen(
            DatenpunktId::neu("licht.flur"),
            Eintrag {
                quelle: QuellenId::neu("mock"),
                adresse: Kanaladresse::neu("mock.p2.k1"),
                richtung: Leserichtung::Ausgang,
            },
        );

        assert_eq!(
            geber.senden(Konfigurationsstand {
                zuordnung,
                grenzen: Default::default(),
                verknuepfungen: Verknuepfungen::neu(
                    vec![Verknuepfung {
                        eingang: DatenpunktId::neu("taster.flur"),
                        ausgang: DatenpunktId::neu("licht.flur"),
                        art: Eingangsart::Taster,
                    }],
                    Vec::new()
                ),
                fahrpaare: Fahrpaare::leer(),
            }),
            Ok(())
        );

        let abgeholt = posteingang.abholen().expect("ein Stand gesendet");
        assert_eq!(abgeholt.zuordnung.anzahl(), 1);
        assert_eq!(abgeholt.verknuepfungen.anzahl(), 1);
    }

    #[test]
    fn datenpunkt_ohne_wert_bleibt_unbekannt() {
        let (mut abbild, mut recht) = kern_starten();
        let mut zuordnung = Zuordnung::leer();
        let quelle = QuellenId::neu("mock");

        zuordnung.unbenannte_uebernehmen(
            &quelle,
            &[
                fund("mock.p1.k1", Leserichtung::Eingang),
                fund("mock.p1.k2", Leserichtung::Eingang),
            ],
        );
        abbild.schreiben(
            &mut recht,
            &DatenpunktId::neu("mock.p1.k1"),
            Wert::Digital(true),
        );

        let werte: Vec<Option<Wert>> = zuordnung
            .datenpunkte(&abbild)
            .map(|punkt| punkt.wert)
            .collect();

        // Der zweite Kanal hat noch nie gemeldet: kein Wert, nicht "aus".
        assert_eq!(werte, vec![Some(Wert::Digital(true)), None]);
    }
}
