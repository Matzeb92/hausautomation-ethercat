//! Zuordnung: welcher Datenpunkt haengt an welchem Kanal welcher Quelle.
//!
//! Das Verzeichnis, das der Buszyklus abfaehrt. Es ist die einzige Stelle, an
//! der ein vom Nutzer vergebener Name (`licht.kueche`) auf eine von der Quelle
//! vergebene Adresse trifft. Beide Seiten bleiben dadurch unabhaengig: die
//! Quelle kennt keine Nutzernamen, der Datenpunkt kennt keine Klemme. Benennt
//! der Nutzer spaeter in der Oberflaeche um, aendert sich hier ein Schluessel
//! und sonst nichts.
//!
//! Gefuellt wird das Verzeichnis in Phase 1 aus dem Bus-Scan
//! ([`Zuordnung::vom_scan_uebernehmen`]). Sobald die Konfiguration in SQLite
//! liegt, kommt es von dort.

use std::collections::BTreeMap;

use crate::datenpunkt::{Datenpunkt, DatenpunktId, Kanaladresse, Leserichtung, QuellenId};
use crate::quelle::Kanalfund;
use crate::zustandsabbild::Zustandsabbild;

/// Wo ein Datenpunkt physisch haengt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Eintrag {
    pub quelle: QuellenId,
    pub adresse: Kanaladresse,
    pub richtung: Leserichtung,
}

#[derive(Debug, Default)]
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

    /// Uebernimmt ein Scanergebnis eins zu eins: jeder gefundene Kanal wird zu
    /// einem Datenpunkt, dessen Id gleich seiner Adresse ist.
    ///
    /// Ein Platzhalter, bis der Nutzer die Kanaele in der Oberflaeche benennt
    /// und Raeumen zuordnet. Er sorgt dafuer, dass die Anlage direkt nach dem
    /// Scan bedienbar und in der Diagnose sichtbar ist.
    pub fn vom_scan_uebernehmen(&mut self, quelle: &QuellenId, funde: &[Kanalfund]) {
        for fund in funde {
            self.aufnehmen(
                DatenpunktId::neu(fund.adresse.text()),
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

#[cfg(test)]
mod tests {
    use super::*;

    use crate::datenpunkt::Wert;
    use crate::quelle::Klemmenangabe;
    use crate::zustandsabbild::kern_starten;

    fn fund(adresse: &str, richtung: Leserichtung) -> Kanalfund {
        Kanalfund {
            adresse: Kanaladresse::neu(adresse),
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
    fn scan_wird_eins_zu_eins_uebernommen() {
        let mut zuordnung = Zuordnung::leer();
        let quelle = QuellenId::neu("mock");

        zuordnung.vom_scan_uebernehmen(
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

    #[test]
    fn datenpunkt_ohne_wert_bleibt_unbekannt() {
        let (mut abbild, mut recht) = kern_starten();
        let mut zuordnung = Zuordnung::leer();
        let quelle = QuellenId::neu("mock");

        zuordnung.vom_scan_uebernehmen(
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
