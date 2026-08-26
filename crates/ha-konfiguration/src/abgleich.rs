//! Abgleich: gespeicherte Konfiguration gegen den tatsaechlich gefundenen Bus.
//!
//! # Was bei einer Abweichung passiert
//!
//! **Das System startet.** Immer. Eine ausgefallene Klemme im Keller darf nicht
//! das ganze Haus dunkel machen, und die Oberflaeche wird gerade dann gebraucht,
//! wenn etwas nicht stimmt.
//!
//! **In der Zuordnung, die der Zyklus abfaehrt, steht ausschliesslich, was am
//! Bus gefunden wurde.** Das ist keine Bequemlichkeit, sondern Notwendigkeit:
//! ein Datenpunkt auf einer fehlenden Klemme lieferte in jedem Takt einen
//! `UnbekannterKanal`, und die Schleife bricht beim ersten Fehler ab. Die eine
//! fehlende Klemme wuerde also alle anderen mit abschalten.
//!
//! **Die Konfiguration bleibt vollstaendig erhalten.** Es wird nie etwas
//! geloescht, nur ergaenzt und aktualisiert. Kommt die Klemme zurueck, ist beim
//! naechsten Scan alles wieder da.
//!
//! **Ein Datenpunkt ohne Kanal hat keinen Wert** — `None`, nicht `false`. Die
//! Oberflaeche zeigt "nicht verfuegbar", nicht "aus".
//!
//! **Gefundene Klemmen, die niemand benannt hat, erzeugen Datenpunkte** unter
//! ihrer Kanaladresse. Nur so laesst sich ein Schaltschrank einmessen, ohne
//! vorher benennen zu muessen, was man noch nicht kennt.

use ha_kern::datenpunkt::Leserichtung;
use ha_kern::quelle::Kanalfund;

/// Eine einzelne Abweichung zwischen Konfiguration und Bus.
///
/// Bewusst **nicht** `non_exhaustive`: die Oberflaeche muss jede Abweichung
/// benennen koennen. Eine neue Sorte soll dort einen Uebersetzungsfehler
/// ausloesen, damit sie nicht unter "sonstiges" verschwindet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Befund {
    /// An dieser Position stand eine Klemme, jetzt ist dort keine mehr.
    KlemmeFehlt {
        position: u16,
        typ: String,
        /// Datenpunkte, die dadurch ohne Kanal sind.
        betroffene_datenpunkte: Vec<String>,
    },
    /// An dieser Position steht eine andere Klemme als gespeichert.
    KlemmeAnders {
        position: u16,
        erwartet: String,
        gefunden: String,
    },
    /// Diese Klemme ist am Bus, aber in der Konfiguration unbekannt. Ihre
    /// Kanaele sind trotzdem sofort bedienbar — unter ihrer Adresse.
    KlemmeUnerwartet { position: u16, typ: String },
    /// Ein benannter Kanal ist nicht am Bus. Sein Name bleibt gespeichert.
    KanalFehlt { adresse: String, datenpunkt: String },
    /// Der Kanal ist da, zeigt aber in die andere Richtung als gespeichert.
    /// Ein Ausgang, der zum Eingang geworden ist, darf nicht geschaltet werden.
    RichtungAnders {
        adresse: String,
        datenpunkt: String,
        erwartet: Leserichtung,
        gefunden: Leserichtung,
    },
}

impl Befund {
    /// Ob dieser Befund den Betrieb einschraenkt oder nur eine Feststellung
    /// ist. Eine unerwartete Klemme ist kein Mangel — sie ist neu und wartet
    /// darauf, benannt zu werden.
    pub fn schwerwiegend(&self) -> bool {
        match self {
            Self::KlemmeFehlt { .. }
            | Self::KlemmeAnders { .. }
            | Self::KanalFehlt { .. }
            | Self::RichtungAnders { .. } => true,
            Self::KlemmeUnerwartet { .. } => false,
        }
    }
}

/// Das Ergebnis eines Abgleichs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Abgleich {
    pub befunde: Vec<Befund>,
    /// Kanaele, die der Scan gefunden hat.
    pub kanaele_am_bus: usize,
    /// Datenpunkte mit einem Namen vom Nutzer, deren Kanal am Bus ist.
    pub benannt_und_verfuegbar: usize,
    /// Gefundene Kanaele ohne Namen. Sie sind unter ihrer Adresse bedienbar.
    pub unbenannt: usize,
    /// Benannte Datenpunkte, deren Kanal nicht am Bus ist. Sie bleiben
    /// gespeichert, gehen aber nicht in den Zyklus.
    pub benannt_ohne_kanal: usize,
}

impl Abgleich {
    /// Ob etwas gefunden wurde, das den Betrieb einschraenkt.
    pub fn beanstandet(&self) -> bool {
        self.befunde.iter().any(Befund::schwerwiegend)
    }

    /// Kurzfassung fuer die Startausgabe und das Betriebstagebuch.
    pub fn zusammenfassung(&self) -> String {
        format!(
            "{} Kanäle am Bus, davon {} benannt und {} unbenannt; \
             {} benannte Datenpunkte ohne Kanal; {} Befunde",
            self.kanaele_am_bus,
            self.benannt_und_verfuegbar,
            self.unbenannt,
            self.benannt_ohne_kanal,
            self.befunde.len()
        )
    }
}

/// Was die Datenbank ueber einen gespeicherten Kanal weiss.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GespeicherterKanal {
    pub adresse: String,
    pub position: u16,
    pub richtung: Leserichtung,
    pub datenpunkt: Option<String>,
}

/// Was die Datenbank ueber eine gespeicherte Klemme weiss.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GespeicherteKlemme {
    pub position: u16,
    pub typ: String,
}

/// Vergleicht Gespeichertes mit Gefundenem.
///
/// Reine Rechnung ohne Datenbank — dadurch ohne SQLite testbar, und die
/// Reihenfolge der Befunde ist vorhersagbar: erst die Klemmen nach Position,
/// dann die Kanaele nach Adresse.
pub fn vergleichen(
    gespeicherte_klemmen: &[GespeicherteKlemme],
    gespeicherte_kanaele: &[GespeicherterKanal],
    funde: &[Kanalfund],
) -> Abgleich {
    let mut abgleich = Abgleich {
        kanaele_am_bus: funde.len(),
        ..Abgleich::default()
    };

    // Klemmen nach Position vergleichen.
    for gespeichert in gespeicherte_klemmen {
        let gefunden = funde
            .iter()
            .find(|fund| fund.klemme.position == gespeichert.position);

        match gefunden {
            None => {
                let betroffene = gespeicherte_kanaele
                    .iter()
                    .filter(|kanal| kanal.position == gespeichert.position)
                    .filter_map(|kanal| kanal.datenpunkt.clone())
                    .collect();
                abgleich.befunde.push(Befund::KlemmeFehlt {
                    position: gespeichert.position,
                    typ: gespeichert.typ.clone(),
                    betroffene_datenpunkte: betroffene,
                });
            }
            Some(fund) if fund.klemme.typ != gespeichert.typ => {
                abgleich.befunde.push(Befund::KlemmeAnders {
                    position: gespeichert.position,
                    erwartet: gespeichert.typ.clone(),
                    gefunden: fund.klemme.typ.clone(),
                });
            }
            Some(_) => {}
        }
    }

    for fund in funde {
        let bekannt = gespeicherte_klemmen
            .iter()
            .any(|klemme| klemme.position == fund.klemme.position);
        let schon_gemeldet = abgleich.befunde.iter().any(|befund| {
            matches!(
                befund,
                Befund::KlemmeUnerwartet { position, .. } if *position == fund.klemme.position
            )
        });
        if !bekannt && !schon_gemeldet {
            abgleich.befunde.push(Befund::KlemmeUnerwartet {
                position: fund.klemme.position,
                typ: fund.klemme.typ.clone(),
            });
        }
    }

    // Kanaele vergleichen. Nur benannte Kanaele koennen fehlen — ein
    // unbenannter, der nicht mehr da ist, ist nichts als eine Klemme weniger.
    for gespeichert in gespeicherte_kanaele {
        let Some(datenpunkt) = &gespeichert.datenpunkt else {
            continue;
        };
        match funde
            .iter()
            .find(|fund| fund.adresse.text() == gespeichert.adresse)
        {
            None => {
                abgleich.benannt_ohne_kanal += 1;
                abgleich.befunde.push(Befund::KanalFehlt {
                    adresse: gespeichert.adresse.clone(),
                    datenpunkt: datenpunkt.clone(),
                });
            }
            Some(fund) if fund.richtung != gespeichert.richtung => {
                abgleich.benannt_ohne_kanal += 1;
                abgleich.befunde.push(Befund::RichtungAnders {
                    adresse: gespeichert.adresse.clone(),
                    datenpunkt: datenpunkt.clone(),
                    erwartet: gespeichert.richtung,
                    gefunden: fund.richtung,
                });
            }
            Some(_) => abgleich.benannt_und_verfuegbar += 1,
        }
    }

    abgleich.unbenannt = funde
        .iter()
        .filter(|fund| {
            !gespeicherte_kanaele.iter().any(|kanal| {
                kanal.adresse == fund.adresse.text()
                    && kanal.datenpunkt.is_some()
                    && kanal.richtung == fund.richtung
            })
        })
        .count();

    abgleich
}

#[cfg(test)]
mod tests {
    use super::*;

    use ha_kern::datenpunkt::Kanaladresse;
    use ha_kern::quelle::{Kanalart, Klemmenangabe};

    fn fund(position: u16, kanal: u16, typ: &str, richtung: Leserichtung) -> Kanalfund {
        Kanalfund {
            adresse: Kanaladresse::neu(format!("mock.p{position}.k{kanal}")),
            art: Kanalart::Digital,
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

    fn gespeichert(
        position: u16,
        kanal: u16,
        richtung: Leserichtung,
        datenpunkt: Option<&str>,
    ) -> GespeicherterKanal {
        GespeicherterKanal {
            adresse: format!("mock.p{position}.k{kanal}"),
            position,
            richtung,
            datenpunkt: datenpunkt.map(str::to_owned),
        }
    }

    #[test]
    fn ohne_abweichung_gibt_es_keine_befunde() {
        let abgleich = vergleichen(
            &[GespeicherteKlemme {
                position: 2,
                typ: String::from("EL2008"),
            }],
            &[gespeichert(
                2,
                1,
                Leserichtung::Ausgang,
                Some("licht.kueche"),
            )],
            &[fund(2, 1, "EL2008", Leserichtung::Ausgang)],
        );

        assert_eq!(abgleich.befunde, Vec::new());
        assert!(!abgleich.beanstandet());
        assert_eq!(abgleich.benannt_und_verfuegbar, 1);
        assert_eq!(abgleich.unbenannt, 0);
    }

    /// Der Fall, der die Anlage nicht anhalten darf: eine benannte Klemme ist
    /// weg. Gemeldet wird sie, gestartet wird trotzdem.
    #[test]
    fn fehlende_klemme_wird_gemeldet_und_nimmt_ihre_datenpunkte_mit() {
        let abgleich = vergleichen(
            &[
                GespeicherteKlemme {
                    position: 1,
                    typ: String::from("EL1809"),
                },
                GespeicherteKlemme {
                    position: 2,
                    typ: String::from("EL2008"),
                },
            ],
            &[
                gespeichert(1, 1, Leserichtung::Eingang, Some("taster.flur")),
                gespeichert(2, 1, Leserichtung::Ausgang, Some("licht.kueche")),
            ],
            &[fund(2, 1, "EL2008", Leserichtung::Ausgang)],
        );

        assert_eq!(
            abgleich.befunde,
            vec![
                Befund::KlemmeFehlt {
                    position: 1,
                    typ: String::from("EL1809"),
                    betroffene_datenpunkte: vec![String::from("taster.flur")],
                },
                Befund::KanalFehlt {
                    adresse: String::from("mock.p1.k1"),
                    datenpunkt: String::from("taster.flur"),
                },
            ]
        );
        assert!(abgleich.beanstandet());
        assert_eq!(abgleich.benannt_ohne_kanal, 1);
        assert_eq!(abgleich.benannt_und_verfuegbar, 1);
    }

    /// Eine neue Klemme ist kein Mangel. Ihre Kanaele sind sofort bedienbar,
    /// damit man sie einmessen kann.
    #[test]
    fn unerwartete_klemme_ist_kein_mangel() {
        let abgleich = vergleichen(
            &[],
            &[],
            &[
                fund(2, 1, "EL2008", Leserichtung::Ausgang),
                fund(2, 2, "EL2008", Leserichtung::Ausgang),
            ],
        );

        assert_eq!(
            abgleich.befunde,
            vec![Befund::KlemmeUnerwartet {
                position: 2,
                typ: String::from("EL2008"),
            }]
        );
        assert!(!abgleich.beanstandet());
        assert_eq!(abgleich.unbenannt, 2);
    }

    #[test]
    fn anderer_typ_an_bekannter_position_faellt_auf() {
        let abgleich = vergleichen(
            &[GespeicherteKlemme {
                position: 2,
                typ: String::from("EL2008"),
            }],
            &[gespeichert(
                2,
                1,
                Leserichtung::Ausgang,
                Some("licht.kueche"),
            )],
            &[fund(2, 1, "EL2622", Leserichtung::Ausgang)],
        );

        assert_eq!(
            abgleich.befunde,
            vec![Befund::KlemmeAnders {
                position: 2,
                erwartet: String::from("EL2008"),
                gefunden: String::from("EL2622"),
            }]
        );
        assert!(abgleich.beanstandet());
    }

    /// Aus einem Ausgang ist ein Eingang geworden. Der Datenpunkt darf nicht
    /// in den Zyklus — sonst schriebe der Zyklus auf einen Eingang.
    #[test]
    fn gedrehte_richtung_nimmt_den_datenpunkt_aus_dem_betrieb() {
        let abgleich = vergleichen(
            &[GespeicherteKlemme {
                position: 2,
                typ: String::from("EL2008"),
            }],
            &[gespeichert(
                2,
                1,
                Leserichtung::Ausgang,
                Some("licht.kueche"),
            )],
            &[fund(2, 1, "EL2008", Leserichtung::Eingang)],
        );

        assert_eq!(
            abgleich.befunde,
            vec![Befund::RichtungAnders {
                adresse: String::from("mock.p2.k1"),
                datenpunkt: String::from("licht.kueche"),
                erwartet: Leserichtung::Ausgang,
                gefunden: Leserichtung::Eingang,
            }]
        );
        assert_eq!(abgleich.benannt_ohne_kanal, 1);
        // Der Kanal ist am Bus, aber nicht benutzbar benannt — er wird als
        // unbenannt gefuehrt und ist damit unter seiner Adresse bedienbar.
        assert_eq!(abgleich.unbenannt, 1);
    }
}
