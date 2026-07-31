//! Zustandsabbild und Schreibrecht.
//!
//! Lesen darf jeder. Schreiben verlangt zusaetzlich ein [`Schreibrecht`] —
//! einen Wert, den kein anderes Crate konstruieren kann, weil sein Feld privat
//! ist. `ha-dienst` erzeugt das Paar beim Start mit [`kern_starten`] und
//! uebergibt das Schreibrecht per Wert an `ha-sicherheit`; dort bleibt es.
//!
//! Damit ist "kein Bedienpfad umgeht die Sicherheitsschicht" eine Eigenschaft,
//! die der Compiler prueft, und keine Konvention: `ha-geraete` und `ha-api`
//! bekommen nur `&Zustandsabbild` und koennen mangels `Schreibrecht` gar keinen
//! Schreibaufruf hinschreiben, der uebersetzt.

use std::collections::BTreeMap;

use crate::datenpunkt::{DatenpunktId, Wert};

/// Nachweis der Schreibberechtigung.
///
/// Das Feld ist privat — ausserhalb von `ha-kern` laesst sich der Typ nicht
/// konstruieren. Er ist weder `Clone` noch `Copy`: wer ihn weitergibt, hat ihn
/// danach nicht mehr.
#[derive(Debug)]
pub struct Schreibrecht(());

/// Der gemeinsam gelesene Zustand aller Datenpunkte.
///
/// Die Echtzeit-Welt haelt das Original und schreibt hinein, die Bedien-Welt
/// liest eine Abschrift. Wie die Abschrift ohne Sperre zur Bedien-Welt kommt
/// (Doppelpuffer), entscheidet die Aufgabe, die den Webserver anbindet.
#[derive(Debug, Default)]
pub struct Zustandsabbild {
    werte: BTreeMap<DatenpunktId, Wert>,
}

impl Zustandsabbild {
    /// Liest einen Datenpunkt. Fuer jeden zugaenglich.
    ///
    /// `None` heisst: die Quelle hat diesen Kanal noch nie gemeldet — vor dem
    /// ersten Buszyklus, oder weil er ihr unbekannt ist.
    ///
    /// **Was hier steht, ist bei digitalen Ausgaengen keine Messung.** Die
    /// Klemme spiegelt nur ihr eigenes Prozessabbild zurueck; sie meldet nicht,
    /// ob die Lampe wirklich brennt. Der Wert heisst also "befohlen und zum Bus
    /// uebertragen", nicht "in der Anlage eingetreten". Ein Kabelbruch hinter
    /// der Klemme, ein defektes Leuchtmittel, ein haengendes Relais sind hier
    /// nicht zu sehen. Die Oberflaeche darf daraus keine groessere Sicherheit
    /// ableiten, als der Wert hergibt.
    pub fn lesen(&self, id: &DatenpunktId) -> Option<Wert> {
        self.werte.get(id).copied()
    }

    /// Liest alle Datenpunkte. Fuer jeden zugaenglich.
    pub fn alle(&self) -> impl Iterator<Item = (&DatenpunktId, &Wert)> {
        self.werte.iter()
    }

    pub fn anzahl(&self) -> usize {
        self.werte.len()
    }

    /// Setzt einen Datenpunkt. Nur mit Schreibrecht, also nur aus
    /// `ha-sicherheit` heraus.
    ///
    /// Nimmt die Id geliehen und klont sie nur beim ersten Mal: der Aufruf
    /// steht im Takt, und ab dem zweiten Zyklus soll er nicht mehr allokieren.
    pub fn schreiben(&mut self, _recht: &mut Schreibrecht, id: &DatenpunktId, wert: Wert) {
        match self.werte.get_mut(id) {
            Some(vorhanden) => *vorhanden = wert,
            None => {
                self.werte.insert(id.clone(), wert);
            }
        }
    }
}

/// Erzeugt ein leeres Zustandsabbild und das dazugehoerige Schreibrecht.
///
/// Aufzurufen genau einmal beim Start in `ha-dienst`. Ein zweiter Aufruf liefert
/// zwar ein weiteres Paar, aber ein Schreibrecht wirkt nur zusammen mit einem
/// `&mut Zustandsabbild` — und das Original besitzt allein die Echtzeit-Welt.
pub fn kern_starten() -> (Zustandsabbild, Schreibrecht) {
    (Zustandsabbild::default(), Schreibrecht(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schreiben_und_lesen() {
        let (mut abbild, mut recht) = kern_starten();
        let id = DatenpunktId::neu("licht.kueche");

        assert_eq!(abbild.lesen(&id), None);
        abbild.schreiben(&mut recht, &id, Wert::Digital(true));
        assert_eq!(abbild.lesen(&id), Some(Wert::Digital(true)));

        abbild.schreiben(&mut recht, &id, Wert::Digital(false));
        assert_eq!(abbild.lesen(&id), Some(Wert::Digital(false)));
        assert_eq!(abbild.anzahl(), 1);
    }
}
