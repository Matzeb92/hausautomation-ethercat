//! Fachlogik: Geraete als fachliche Einheiten aus Datenpunkten.
//!
//! Arbeitet ausschliesslich auf Datenpunkten, nie auf Klemmen, Bytes oder Bits.
//! Schreibt nie selbst: Zustandsaenderungen gehen als Befehl in die
//! Befehlsqueue und von dort durch die Sicherheitsschicht.
//!
//! Phase 1 kennt zwei Geraetearten: Licht und Sensor. Rollladen, Markise und
//! Tor kommen ab Phase 2 dazu — die Struktur ist auf sie ausgelegt, die Logik
//! bewusst noch nicht da.
//!
//! # Warum ein Geraet seine Datenpunkte ueber Rollen fuehrt
//!
//! Ein Licht haengt an einem Datenpunkt, ein Rollladen an zweien, ein Tor an
//! einem Impulsausgang und spaeter zusaetzlich an Endlagen-Eingaengen. Wuerde
//! ein Geraet einfach *einen* Datenpunkt fuehren, muesste das Datenmodell fuer
//! jede neue Geraeteart umgebaut werden. Mit [`Rolle`] ist jeder dieser Faelle
//! dieselbe Struktur: eine Abbildung von Rolle auf Datenpunkt.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

use ha_kern::befehl::Befehl;
use ha_kern::datenpunkt::{DatenpunktId, Leserichtung, Wert};

/// Was fuer ein Geraet das ist.
///
/// Bewusst **nicht** `non_exhaustive`: kommt `Rollladen` dazu, sollen alle
/// Stellen brechen, die heute nur zwei Arten kennen — allen voran die
/// Sicherheitsschicht, die dann ueber Verriegelung, Umschaltpause und
/// Laufzeitbegrenzung entscheiden muss.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Geraeteart {
    /// Eine schaltbare Leuchte an einem digitalen Ausgang.
    Licht,
    /// Ein Melder an einem digitalen Eingang: Taster, Fensterkontakt,
    /// Bewegungsmelder.
    Sensor,
}

impl Geraeteart {
    /// Wie die Art in der Konfigurationsdatenbank steht.
    ///
    /// Die Spalte dort ist offener Text ohne feste Liste: eine neue Geraeteart
    /// ist ein neuer Wert und kein `ALTER TABLE`.
    pub fn als_text(self) -> &'static str {
        match self {
            Self::Licht => "licht",
            Self::Sensor => "sensor",
        }
    }

    pub fn aus_text(text: &str) -> Result<Self, Geraetefehler> {
        match text {
            "licht" => Ok(Self::Licht),
            "sensor" => Ok(Self::Sensor),
            sonst => Err(Geraetefehler::UnbekannteArt(sonst.to_owned())),
        }
    }

    /// Die Rollen, die ein Geraet dieser Art besetzen muss — alle, keine mehr.
    pub fn rollen(self) -> &'static [Rolle] {
        match self {
            Self::Licht => &[Rolle::Schalten],
            Self::Sensor => &[Rolle::Messwert],
        }
    }

    /// Ob ein Geraet dieser Art sich schalten laesst.
    pub fn schaltbar(self) -> bool {
        match self {
            Self::Licht => true,
            Self::Sensor => false,
        }
    }
}

/// Wozu ein Datenpunkt an einem Geraet dient.
///
/// Ebenfalls **nicht** `non_exhaustive`, aus demselben Grund: `Auf` und `Ab`
/// eines Rollladens sind gegenlaeufig, und wer sie einfuehrt, muss dort
/// entscheiden, wo die Verriegelung greift.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rolle {
    /// Der Ausgang, den das Geraet schaltet.
    Schalten,
    /// Der Eingang, den das Geraet meldet.
    Messwert,
}

impl Rolle {
    pub fn als_text(self) -> &'static str {
        match self {
            Self::Schalten => "schalten",
            Self::Messwert => "messwert",
        }
    }

    pub fn aus_text(text: &str) -> Result<Self, Geraetefehler> {
        match text {
            "schalten" => Ok(Self::Schalten),
            "messwert" => Ok(Self::Messwert),
            sonst => Err(Geraetefehler::UnbekannteRolle(sonst.to_owned())),
        }
    }

    /// Welche Leserichtung ein Datenpunkt in dieser Rolle haben muss.
    ///
    /// Geprueft wird das beim Anlegen: eine Lampe an einem Eingang ist kein
    /// Betriebsfehler, sondern ein Konfigurationsfehler, und den soll der
    /// Nutzer sofort sehen — nicht erst, wenn beim Druecken nichts passiert.
    pub fn richtung(self) -> Leserichtung {
        match self {
            Self::Schalten => Leserichtung::Ausgang,
            Self::Messwert => Leserichtung::Eingang,
        }
    }
}

impl fmt::Display for Rolle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.als_text())
    }
}

/// Eine fachliche Einheit aus einem oder mehreren Datenpunkten.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Geraet {
    pub id: i64,
    pub name: String,
    pub art: Geraeteart,
    pub raum: Option<i64>,
    pub reihenfolge: i64,
    pub datenpunkte: BTreeMap<Rolle, DatenpunktId>,
}

impl Geraet {
    /// Der Befehl, mit dem dieses Geraet ein- oder ausgeschaltet wird.
    ///
    /// Erzeugt **nur** den Befehl — geschaltet wird hier nichts. Er geht in die
    /// Befehlsqueue und von dort durch die Sicherheitsschicht, genau wie jede
    /// Bedienung aus der Diagnose oder vom Panel. Dieses Crate besitzt kein
    /// `Schreibrecht` und kann keines herstellen; ein Weg an der
    /// Sicherheitsschicht vorbei liesse sich hier gar nicht hinschreiben.
    pub fn schaltbefehl(&self, an: bool) -> Result<Befehl, Geraetefehler> {
        if !self.art.schaltbar() {
            return Err(Geraetefehler::NichtSchaltbar(self.art));
        }

        let datenpunkt = self
            .datenpunkte
            .get(&Rolle::Schalten)
            .ok_or(Geraetefehler::RolleFehlt(Rolle::Schalten))?;

        Ok(Befehl::Schalten {
            datenpunkt: datenpunkt.clone(),
            wert: Wert::Digital(an),
        })
    }

    /// Prueft, ob alle Rollen der Art besetzt sind und keine fremde dabei ist.
    pub fn rollen_pruefen(&self) -> Result<(), Geraetefehler> {
        for rolle in self.art.rollen() {
            if !self.datenpunkte.contains_key(rolle) {
                return Err(Geraetefehler::RolleFehlt(*rolle));
            }
        }
        for rolle in self.datenpunkte.keys() {
            if !self.art.rollen().contains(rolle) {
                return Err(Geraetefehler::RolleUnpassend {
                    art: self.art,
                    rolle: *rolle,
                });
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Geraetefehler {
    /// Die Konfiguration nennt eine Geraeteart, die es (noch) nicht gibt.
    UnbekannteArt(String),
    UnbekannteRolle(String),
    /// Diese Geraeteart laesst sich nicht schalten — ein Sensor etwa.
    NichtSchaltbar(Geraeteart),
    /// Dem Geraet fehlt ein Datenpunkt, den seine Art braucht.
    RolleFehlt(Rolle),
    /// Diese Rolle gehoert nicht zu dieser Geraeteart.
    RolleUnpassend {
        art: Geraeteart,
        rolle: Rolle,
    },
    /// Der Datenpunkt zeigt in die falsche Richtung: eine Lampe an einem
    /// Eingang, ein Sensor an einem Ausgang.
    RichtungFalsch {
        rolle: Rolle,
        erwartet: Leserichtung,
    },
}

impl fmt::Display for Geraetefehler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnbekannteArt(art) => write!(f, "unbekannte Geraeteart: {art}"),
            Self::UnbekannteRolle(rolle) => write!(f, "unbekannte Rolle: {rolle}"),
            Self::NichtSchaltbar(art) => write!(
                f,
                "ein Geraet der Art {} laesst sich nicht schalten",
                art.als_text()
            ),
            Self::RolleFehlt(rolle) => write!(f, "dem Geraet fehlt der Datenpunkt fuer {rolle}"),
            Self::RolleUnpassend { art, rolle } => write!(
                f,
                "die Rolle {rolle} gehoert nicht zu einem Geraet der Art {}",
                art.als_text()
            ),
            Self::RichtungFalsch { rolle, erwartet } => {
                let richtung = match erwartet {
                    Leserichtung::Eingang => "Eingang",
                    Leserichtung::Ausgang => "Ausgang",
                };
                write!(f, "die Rolle {rolle} verlangt einen {richtung}")
            }
        }
    }
}

impl Error for Geraetefehler {}

#[cfg(test)]
mod tests {
    use super::*;

    fn licht() -> Geraet {
        Geraet {
            id: 1,
            name: String::from("Deckenlicht"),
            art: Geraeteart::Licht,
            raum: Some(1),
            reihenfolge: 0,
            datenpunkte: BTreeMap::from([(Rolle::Schalten, DatenpunktId::neu("licht.kueche"))]),
        }
    }

    #[test]
    fn licht_erzeugt_einen_schaltbefehl() {
        assert_eq!(
            licht().schaltbefehl(true),
            Ok(Befehl::Schalten {
                datenpunkt: DatenpunktId::neu("licht.kueche"),
                wert: Wert::Digital(true),
            })
        );
    }

    #[test]
    fn ein_sensor_laesst_sich_nicht_schalten() {
        let sensor = Geraet {
            art: Geraeteart::Sensor,
            datenpunkte: BTreeMap::from([(Rolle::Messwert, DatenpunktId::neu("taster.flur"))]),
            ..licht()
        };

        assert_eq!(
            sensor.schaltbefehl(true),
            Err(Geraetefehler::NichtSchaltbar(Geraeteart::Sensor))
        );
    }

    #[test]
    fn fehlende_und_fremde_rollen_werden_erkannt() {
        assert_eq!(licht().rollen_pruefen(), Ok(()));

        let ohne = Geraet {
            datenpunkte: BTreeMap::new(),
            ..licht()
        };
        assert_eq!(
            ohne.rollen_pruefen(),
            Err(Geraetefehler::RolleFehlt(Rolle::Schalten))
        );

        let vermischt = Geraet {
            datenpunkte: BTreeMap::from([
                (Rolle::Schalten, DatenpunktId::neu("licht.kueche")),
                (Rolle::Messwert, DatenpunktId::neu("taster.flur")),
            ]),
            ..licht()
        };
        assert_eq!(
            vermischt.rollen_pruefen(),
            Err(Geraetefehler::RolleUnpassend {
                art: Geraeteart::Licht,
                rolle: Rolle::Messwert,
            })
        );
    }

    /// Jede Art und jede Rolle muss den Weg durch die Datenbank hin und zurueck
    /// ueberstehen — sonst faende eine gespeicherte Konfiguration ihre Geraete
    /// nach einem Neustart nicht wieder.
    #[test]
    fn arten_und_rollen_ueberstehen_die_datenbank() {
        for art in [Geraeteart::Licht, Geraeteart::Sensor] {
            assert_eq!(Geraeteart::aus_text(art.als_text()), Ok(art));
            for rolle in art.rollen() {
                assert_eq!(Rolle::aus_text(rolle.als_text()), Ok(*rolle));
            }
        }

        assert_eq!(
            Geraeteart::aus_text("rollladen"),
            Err(Geraetefehler::UnbekannteArt(String::from("rollladen")))
        );
    }
}
