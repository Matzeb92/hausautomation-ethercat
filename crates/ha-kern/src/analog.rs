//! Grenzwerte fuer Analogausgaenge — Sicherheitsregel 5.
//!
//! Ein Analogausgang stellt keinen Zustand, sondern einen Pegel: 0–10 V an
//! einem Dimmer, an einem Stellantrieb, an einem Frequenzumrichter. Was daran
//! haengt, weiss die Software nicht — sie weiss nur, dass es einen Bereich
//! gibt, ausserhalb dessen der Pegel nie liegen darf.
//!
//! # Warum das hier liegt und nicht bei den Geraeten
//!
//! Aus demselben Grund wie [`Fahrpaare`](crate::fahrpaar::Fahrpaare): die
//! Sicherheitsschicht muss die Grenzen kennen, weil sie sie erzwingt, und sie
//! darf keine Geraete kennen. Ein Eintrag hier ist deshalb genau das, was von
//! einem Dimmer uebrig bleibt, wenn man alles abzieht, was die
//! Sicherheitsschicht nichts angeht: ein Datenpunktname und zwei Zahlen.
//!
//! # Warum die Grenzen am Kanal haengen und nicht am Datenpunkt
//!
//! In der Datenbank stehen sie an der Kanalzeile, also an dem, was im
//! Schaltschrank verdrahtet ist. Wer den Datenpunkt umbenennt, hat die
//! Verdrahtung nicht geaendert; die Grenzen bleiben, wo sie hingehoeren. Hier
//! im Kern sind sie dann nach Datenpunkt verzeichnet, weil die
//! Sicherheitsschicht Kanaele nicht kennt — dieselbe Uebersetzung wie bei allem
//! anderen, was aus der Konfiguration hinunterkommt.
//!
//! # Was ohne eingetragene Grenzen gilt
//!
//! **Der Ausgang nimmt keinen Wert an.** Das ist die Antwort auf die Frage, die
//! Sicherheitsregel 5 offen laesst, und sie ist bewusst die unbequeme:
//! Gegen eine stillschweigende Vorgabe „voller Bereich" zu begrenzen waere kein
//! Begrenzen, sondern eine Grenze, die niemand gewaehlt hat. Es ist dieselbe
//! Entscheidung wie bei der Handkurbel in `docs/regeln.md`: die sichere Annahme ist
//! die Vorgabe, die Ausnahme traegt der Nutzer bewusst ein.

use std::collections::BTreeMap;

use crate::datenpunkt::{DatenpunktId, Tausendstel};

/// Ein Analogausgang, wie die Bedien-Welt ihn hinunterreicht.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Analogausgang {
    pub datenpunkt: DatenpunktId,
    pub min: Tausendstel,
    pub max: Tausendstel,
}

/// Der Bereich, in dem ein Ausgang stehen darf.
///
/// Nur ueber [`Analoggrenze::neu`] zu bekommen, und die nimmt `min > max` nicht
/// an: ein leerer Bereich waere eine Grenze, die sich nicht einhalten laesst.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Analoggrenze {
    min: Tausendstel,
    max: Tausendstel,
}

impl Analoggrenze {
    /// `None`, wenn das Minimum ueber dem Maximum liegt.
    pub fn neu(min: Tausendstel, max: Tausendstel) -> Option<Self> {
        (min <= max).then_some(Self { min, max })
    }

    pub fn min(&self) -> Tausendstel {
        self.min
    }

    pub fn max(&self) -> Tausendstel {
        self.max
    }

    /// Der Wert, auf den Bereich gebracht.
    ///
    /// Das ist das „hart begrenzt" aus Sicherheitsregel 5, und es ist ein
    /// **Kappen und kein Abweisen**: wer 150 % befiehlt, bekommt das Maximum
    /// und nicht einen stehengebliebenen Ausgang.
    pub fn kappen(&self, wert: Tausendstel) -> Tausendstel {
        wert.max(self.min).min(self.max)
    }

    /// Der Wert, den dieser Ausgang ohne Befehl fuehrt.
    ///
    /// Sicherheitsregel 4 sagt „Ausgaenge starten aus", Regel 5 sagt „nie
    /// ausserhalb der Grenzen". Beides zusammen ist die gekappte Null: bei
    /// einem Bereich 0–100 % ist das 0, bei einem Bereich 20–80 % sind es 20.
    ///
    /// Wer will, dass 0 erreichbar ist, traegt 0 als Minimum ein. Der Bereich
    /// sagt, was am Draht ueberhaupt je anliegen darf — nicht, in welchem
    /// Bereich sich bedienen laesst.
    pub fn ruhewert(&self) -> Tausendstel {
        self.kappen(Tausendstel::NULL)
    }
}

/// Alle Analogausgaenge einer Anlage, samt Verzeichnis fuer den Takt.
///
/// Im Takt wird darin nur nachgeschlagen — das Verzeichnis entsteht einmal beim
/// Bauen, in der Bedien-Welt.
///
/// Das Verzeichnis beantwortet **zwei** Fragen, und beide braucht die
/// Sicherheitsschicht: ob ein Datenpunkt ueberhaupt ein Analogausgang ist, und
/// welchen Bereich er hat. Ein Eintrag mit `None` heisst „analog, aber ohne
/// brauchbare Grenze".
#[derive(Debug, Default, Clone)]
pub struct Analoggrenzen {
    verzeichnis: BTreeMap<DatenpunktId, Option<Analoggrenze>>,
}

impl Analoggrenzen {
    pub fn leer() -> Self {
        Self::default()
    }

    /// Baut aus der Liste der Bedien-Welt den Stand, den der Zyklus abfaehrt.
    ///
    /// # Was hier abgewiesen wird
    ///
    /// Ein Bereich, dessen Minimum ueber dem Maximum liegt. Dieselbe Haltung
    /// wie bei [`Fahrpaare::neu`](crate::fahrpaar::Fahrpaare::neu):
    /// **abgewiesen heisst nicht freigegeben.** Der Datenpunkt bleibt mit
    /// `None` im Verzeichnis stehen und ist damit weiterhin als Analogausgang
    /// bekannt — er nimmt nur keinen Wert mehr an. Fiele er ganz heraus, waere
    /// er ein gewoehnlicher Datenpunkt, und ein `Schalten` mit `Digital` haette
    /// ihn erreicht: ein widerspruechlich eingetragener Bereich haette den
    /// Ausgang dadurch schaltbar gemacht, dass seine Grenze unbrauchbar ist.
    ///
    /// Ein Datenpunkt, der zweimal vorkommt, behaelt seinen ersten Eintrag.
    pub fn neu(ausgaenge: Vec<Analogausgang>) -> Self {
        let mut verzeichnis: BTreeMap<DatenpunktId, Option<Analoggrenze>> = BTreeMap::new();

        for ausgang in ausgaenge {
            verzeichnis
                .entry(ausgang.datenpunkt)
                .or_insert_with(|| Analoggrenze::neu(ausgang.min, ausgang.max));
        }

        Self { verzeichnis }
    }

    /// Ob dieser Datenpunkt ein Analogausgang ist — gleich, ob seine Grenze
    /// brauchbar ist.
    pub fn ist_analog(&self, datenpunkt: &DatenpunktId) -> bool {
        self.verzeichnis.contains_key(datenpunkt)
    }

    /// Der Bereich dieses Ausgangs.
    ///
    /// `None` heisst zweierlei, und fuer die Sicherheitsschicht ist es
    /// dasselbe: kein Analogausgang, oder einer ohne brauchbare Grenze. Beide
    /// Male nimmt er keinen Analogwert an.
    pub fn grenze(&self, datenpunkt: &DatenpunktId) -> Option<Analoggrenze> {
        self.verzeichnis.get(datenpunkt).copied().flatten()
    }

    pub fn anzahl(&self) -> usize {
        self.verzeichnis.len()
    }

    pub fn alle(&self) -> impl Iterator<Item = (&DatenpunktId, Option<Analoggrenze>)> {
        self.verzeichnis
            .iter()
            .map(|(id, grenze)| (id, grenze.as_ref().copied()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn punkt(name: &str) -> DatenpunktId {
        DatenpunktId::neu(name)
    }

    fn ausgang(name: &str, min: i32, max: i32) -> Analogausgang {
        Analogausgang {
            datenpunkt: punkt(name),
            min: Tausendstel::neu(min),
            max: Tausendstel::neu(max),
        }
    }

    #[test]
    fn kappen_bringt_den_wert_in_den_bereich() {
        let grenze = Analoggrenze::neu(Tausendstel::neu(20_000), Tausendstel::neu(80_000))
            .expect("Bereich ist gueltig");

        assert_eq!(
            grenze.kappen(Tausendstel::neu(150_000)).tausendstel(),
            80_000
        );
        assert_eq!(
            grenze.kappen(Tausendstel::neu(-5_000)).tausendstel(),
            20_000
        );
        assert_eq!(
            grenze.kappen(Tausendstel::neu(47_300)).tausendstel(),
            47_300
        );
    }

    /// Regel 4 und Regel 5 zusammen: aus, soweit die Grenzen es zulassen.
    #[test]
    fn der_ruhewert_ist_die_gekappte_null() {
        let bis_hundert = Analoggrenze::neu(Tausendstel::NULL, Tausendstel::aus_ganzen(100))
            .expect("Bereich ist gueltig");
        assert_eq!(bis_hundert.ruhewert(), Tausendstel::NULL);

        let ab_zwanzig =
            Analoggrenze::neu(Tausendstel::aus_ganzen(20), Tausendstel::aus_ganzen(80))
                .expect("Bereich ist gueltig");
        assert_eq!(ab_zwanzig.ruhewert(), Tausendstel::aus_ganzen(20));
    }

    #[test]
    fn ein_leerer_bereich_ist_keine_grenze() {
        assert!(Analoggrenze::neu(Tausendstel::neu(80_000), Tausendstel::neu(20_000)).is_none());
        assert!(Analoggrenze::neu(Tausendstel::neu(20_000), Tausendstel::neu(20_000)).is_some());
    }

    /// Der Kern der Sache: ein unbrauchbarer Bereich darf den Ausgang nicht
    /// schaltbar machen.
    #[test]
    fn ein_verworfener_bereich_bleibt_ein_analogausgang() {
        let grenzen = Analoggrenzen::neu(vec![ausgang("dimmer", 80_000, 20_000)]);

        assert!(grenzen.ist_analog(&punkt("dimmer")));
        assert!(grenzen.grenze(&punkt("dimmer")).is_none());
    }

    #[test]
    fn ein_unbekannter_datenpunkt_ist_kein_analogausgang() {
        let grenzen = Analoggrenzen::neu(vec![ausgang("dimmer", 0, 100_000)]);

        assert!(!grenzen.ist_analog(&punkt("licht.kueche")));
        assert!(grenzen.grenze(&punkt("licht.kueche")).is_none());
    }

    #[test]
    fn ein_doppelter_datenpunkt_behaelt_seinen_ersten_eintrag() {
        let grenzen = Analoggrenzen::neu(vec![
            ausgang("dimmer", 0, 50_000),
            ausgang("dimmer", 0, 100_000),
        ]);

        let grenze = grenzen.grenze(&punkt("dimmer")).expect("Grenze steht");
        assert_eq!(grenze.max().tausendstel(), 50_000);
        assert_eq!(grenzen.anzahl(), 1);
    }
}
