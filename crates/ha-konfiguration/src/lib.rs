//! Persistenz der Nutzerkonfiguration in SQLite.
//!
//! Haelt Bus, Klemme, Kanal, Zuordnung, Geraet und Raum — alles, was der Nutzer
//! in der Oberflaeche anlegt.
//!
//! # Reine Bedien-Welt
//!
//! Der Echtzeit-Zyklus greift nie hierauf zu. Das ist keine Absprache, sondern
//! eine Eigenschaft des Abhaengigkeitsgraphen: `ha-laufzeit` kennt dieses Crate
//! nicht und sieht den Typ [`Konfiguration`] gar nicht. Ein Datenbankzugriff im
//! Takt liesse sich dort nicht hinschreiben.
//!
//! Die fertige [`Zuordnung`] kommt beim Start als Ganzes zum Zyklus und danach
//! ueber `ha_kern::zuordnung::zuordnungspost`. Der Zyklus schlaegt nie selbst
//! etwas nach.
//!
//! # Schema und Migrationen
//!
//! Siehe [`schema`]. Migrationen laufen nur vorwaerts, jede in einer
//! Transaktion. Eine bestehende Konfiguration darf durch ein Update nie
//! verloren gehen.

pub mod abgleich;
pub mod schema;
pub mod sicherung;

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};

use ha_kern::datenpunkt::{DatenpunktId, Kanaladresse, Leserichtung, QuellenId};
use ha_kern::quelle::{Kanalfund, Klemmenangabe};
use ha_kern::verknuepfung::{Eingangsart, Verknuepfung, Verknuepfungen};
use ha_kern::zuordnung::{Eintrag, Zuordnung};

pub use abgleich::{Abgleich, Befund};
pub use schema::SCHEMA_VERSION;
pub use sicherung::Sicherung;

/// Die geoeffnete Konfigurationsdatenbank.
pub struct Konfiguration {
    verbindung: Connection,
}

/// Ein Bus, wie er gespeichert ist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusZeile {
    pub id: i64,
    pub quellen_id: String,
    pub name: String,
    pub art: String,
    pub schnittstelle: Option<String>,
    /// Unix-Sekunden des letzten Scans. `None` heisst: noch nie gescannt.
    pub zuletzt_gescannt: Option<i64>,
}

/// Eine Klemme mit ihren Kanaelen, so wie die Konfigurationsansicht sie zeigt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KlemmeZeile {
    pub position: u16,
    pub hersteller: String,
    pub typ: String,
    pub revision: u32,
    pub kanaele: Vec<KanalZeile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KanalZeile {
    pub adresse: String,
    pub nummer: u16,
    pub richtung: Leserichtung,
    /// Der Name, den der Nutzer vergeben hat. `None` heisst: noch unbenannt —
    /// der Kanal ist dann unter seiner Adresse bedienbar.
    pub datenpunkt: Option<String>,
    pub bezeichnung: Option<String>,
}

/// Eine Verknuepfung, wie sie gespeichert ist.
///
/// `art` steht als Text — dieses Crate deutet sie nicht, `ha_kern::verknuepfung`
/// kennt die Bedeutung. Die Bezeichnungen kommen mit, damit die Oberflaeche
/// „Taster Flur → Deckenlicht" schreiben kann und nicht nur `taster.flur`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerknuepfungZeile {
    pub id: i64,
    pub eingang: String,
    pub ausgang: String,
    pub art: String,
    pub eingang_bezeichnung: Option<String>,
    pub ausgang_bezeichnung: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RaumZeile {
    pub id: i64,
    pub name: String,
    pub reihenfolge: i64,
}

/// Ein Geraet, wie es gespeichert ist.
///
/// `art` und die Rollen stehen als Text — dieses Crate deutet sie nicht.
/// `ha-geraete` kennt die Bedeutung, und `ha-api` uebersetzt an der Grenze, wo
/// beide zusammenkommen. Das haelt den Abhaengigkeitsgraphen so, wie er in
/// `docs/architektur.md` festgelegt ist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeraetZeile {
    pub id: i64,
    pub name: String,
    pub art: String,
    pub raum: Option<i64>,
    pub reihenfolge: i64,
    /// Hoechstdauer einer Fahrt in Millisekunden.
    ///
    /// Nur fuer Geraete mit Antrieb von Bedeutung; bei allen anderen steht der
    /// Vorgabewert und wird nie gelesen. Was er begrenzt und was nicht, steht
    /// an der Spalte in `schema.rs`.
    pub laufzeit_ms: i64,
    /// Rolle auf Datenpunktnamen.
    pub rollen: BTreeMap<String, String>,
}

impl Konfiguration {
    /// Oeffnet die Datenbankdatei und bringt sie auf den aktuellen Stand.
    pub fn oeffnen(pfad: &Path) -> Result<Self, KonfigFehler> {
        Self::aus_verbindung(Connection::open(pfad)?)
    }

    /// Eine Datenbank nur im Arbeitsspeicher. Fuer Tests.
    pub fn im_speicher() -> Result<Self, KonfigFehler> {
        Self::aus_verbindung(Connection::open_in_memory()?)
    }

    fn aus_verbindung(mut verbindung: Connection) -> Result<Self, KonfigFehler> {
        // Ausserhalb jeder Transaktion zu setzen, sonst wirkt es nicht.
        verbindung.pragma_update(None, "foreign_keys", true)?;
        // Schreiber und Leser behindern einander nicht — die Bedien-Welt greift
        // aus mehreren Anfragen gleichzeitig zu.
        verbindung.pragma_update(None, "journal_mode", "WAL")?;
        schema::migrieren(&mut verbindung)?;
        Ok(Self { verbindung })
    }

    pub fn schema_version(&self) -> Result<u32, KonfigFehler> {
        Ok(self
            .verbindung
            .query_row("PRAGMA user_version", [], |zeile| zeile.get(0))?)
    }

    // ----- Bus -------------------------------------------------------------

    /// Legt den Bus an oder aktualisiert seine Stammdaten. Liefert seine Id.
    pub fn bus_sichern(
        &mut self,
        quellen_id: &str,
        name: &str,
        art: &str,
        schnittstelle: Option<&str>,
    ) -> Result<i64, KonfigFehler> {
        self.verbindung.execute(
            "INSERT INTO bus (quellen_id, name, art, schnittstelle)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (quellen_id) DO UPDATE
               SET name = excluded.name,
                   art = excluded.art,
                   schnittstelle = excluded.schnittstelle",
            params![quellen_id, name, art, schnittstelle],
        )?;
        self.bus_id(quellen_id)
    }

    fn bus_id(&self, quellen_id: &str) -> Result<i64, KonfigFehler> {
        self.verbindung
            .query_row(
                "SELECT id FROM bus WHERE quellen_id = ?1",
                params![quellen_id],
                |zeile| zeile.get(0),
            )
            .optional()?
            .ok_or_else(|| KonfigFehler::BusUnbekannt(quellen_id.to_owned()))
    }

    pub fn busse(&self) -> Result<Vec<BusZeile>, KonfigFehler> {
        let mut abfrage = self.verbindung.prepare(
            "SELECT id, quellen_id, name, art, schnittstelle, zuletzt_gescannt
             FROM bus ORDER BY id",
        )?;
        let zeilen = abfrage.query_map([], |zeile| {
            Ok(BusZeile {
                id: zeile.get(0)?,
                quellen_id: zeile.get(1)?,
                name: zeile.get(2)?,
                art: zeile.get(3)?,
                schnittstelle: zeile.get(4)?,
                zuletzt_gescannt: zeile.get(5)?,
            })
        })?;
        Ok(zeilen.collect::<Result<Vec<_>, _>>()?)
    }

    // ----- Scan und Abgleich ----------------------------------------------

    /// Vergleicht die gespeicherte Konfiguration mit einem Scanergebnis.
    ///
    /// Aendert nichts. Aufzurufen **vor** [`Konfiguration::scan_sichern`] — sonst
    /// waere die Konfiguration schon angeglichen und der Abgleich faende
    /// naturgemaess keine Abweichung mehr.
    pub fn abgleichen(&self, bus_id: i64, funde: &[Kanalfund]) -> Result<Abgleich, KonfigFehler> {
        let klemmen = self.gespeicherte_klemmen(bus_id)?;
        let kanaele = self.gespeicherte_kanaele(bus_id)?;
        Ok(abgleich::vergleichen(&klemmen, &kanaele, funde))
    }

    fn gespeicherte_klemmen(
        &self,
        bus_id: i64,
    ) -> Result<Vec<abgleich::GespeicherteKlemme>, KonfigFehler> {
        let mut abfrage = self
            .verbindung
            .prepare("SELECT position, typ FROM klemme WHERE bus_id = ?1 ORDER BY position")?;
        let zeilen = abfrage.query_map(params![bus_id], |zeile| {
            Ok(abgleich::GespeicherteKlemme {
                position: zeile.get::<_, i64>(0)? as u16,
                typ: zeile.get(1)?,
            })
        })?;
        Ok(zeilen.collect::<Result<Vec<_>, _>>()?)
    }

    fn gespeicherte_kanaele(
        &self,
        bus_id: i64,
    ) -> Result<Vec<abgleich::GespeicherterKanal>, KonfigFehler> {
        let mut abfrage = self.verbindung.prepare(
            "SELECT k.adresse, kl.position, k.richtung, z.datenpunkt
             FROM kanal k
             JOIN klemme kl ON kl.id = k.klemme_id
             LEFT JOIN zuordnung z ON z.kanal_id = k.id
             WHERE k.bus_id = ?1
             ORDER BY kl.position, k.nummer",
        )?;
        let zeilen = abfrage.query_map(params![bus_id], |zeile| {
            Ok(abgleich::GespeicherterKanal {
                adresse: zeile.get(0)?,
                position: zeile.get::<_, i64>(1)? as u16,
                richtung: richtung_aus_text(&zeile.get::<_, String>(2)?),
                datenpunkt: zeile.get(3)?,
            })
        })?;
        Ok(zeilen.collect::<Result<Vec<_>, _>>()?)
    }

    /// Uebernimmt ein Scanergebnis in die Datenbank.
    ///
    /// **Loescht nie.** Eine Klemme, die der Scan nicht gefunden hat, bleibt
    /// mitsamt ihren Kanaelen und Namen stehen: sie kann abgeklemmt, defekt
    /// oder schlicht ausgeschaltet sein. Kommt sie zurueck, ist alles wieder
    /// da. Was der Nutzer benannt hat, verschwindet nur, wenn er es selbst
    /// loescht.
    pub fn scan_sichern(
        &mut self,
        bus_id: i64,
        funde: &[Kanalfund],
        zeitpunkt: i64,
    ) -> Result<(), KonfigFehler> {
        let transaktion = self.verbindung.transaction()?;

        for fund in funde {
            let position = i64::from(fund.klemme.position);
            transaktion.execute(
                "INSERT INTO klemme (bus_id, position, hersteller, typ, revision)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (bus_id, position) DO UPDATE
                   SET hersteller = excluded.hersteller,
                       typ = excluded.typ,
                       revision = excluded.revision",
                params![
                    bus_id,
                    position,
                    fund.klemme.hersteller,
                    fund.klemme.typ,
                    fund.klemme.revision
                ],
            )?;
            let klemme_id: i64 = transaktion.query_row(
                "SELECT id FROM klemme WHERE bus_id = ?1 AND position = ?2",
                params![bus_id, position],
                |zeile| zeile.get(0),
            )?;

            transaktion.execute(
                "INSERT INTO kanal (bus_id, klemme_id, adresse, nummer, richtung)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (bus_id, adresse) DO UPDATE
                   SET klemme_id = excluded.klemme_id,
                       nummer = excluded.nummer,
                       richtung = excluded.richtung",
                params![
                    bus_id,
                    klemme_id,
                    fund.adresse.text(),
                    i64::from(fund.kanal),
                    richtung_als_text(fund.richtung)
                ],
            )?;
        }

        transaktion.execute(
            "UPDATE bus SET zuletzt_gescannt = ?2 WHERE id = ?1",
            params![bus_id, zeitpunkt],
        )?;
        transaktion.commit()?;
        Ok(())
    }

    /// Der zuletzt gespeicherte Scan, in derselben Form, in der ihn eine Quelle
    /// liefern wuerde.
    ///
    /// # Wofuer das da ist
    ///
    /// Der Dienst kommt hoch, auch wenn der Bus beim Start nicht antwortet —
    /// nach einem Stromausfall ist genau das der Normalfall, denn die Klemmen
    /// brauchen laenger als der Rechner. Ohne Funde haette die Oberflaeche dann
    /// **null Datenpunkte**: ein leeres Haus mit einem Band darueber, kaum
    /// besser als eine tote Adresse.
    ///
    /// Die Datenbank weiss aber bereits alles, was ein [`Kanalfund`] enthaelt —
    /// sie hat es beim letzten [`Konfiguration::scan_sichern`] bekommen. Damit
    /// steht das Haus vollstaendig da, mit unbekannten Istwerten und dem Grund
    /// im Busband: **derselbe Anblick wie bei einer Stoerung im Betrieb**.
    ///
    /// Das ist ausdruecklich eine Erinnerung, keine Messung. Was hier
    /// herauskommt, sagt "so war es beim letzten Scan", nicht "so ist es". Die
    /// Sicherheitsschicht behandelt es entsprechend: sobald der Bus wieder
    /// antwortet, verwirft
    /// [`bus_neu_gescannt`](ha_sicherheit::Sicherheitsschicht::bus_neu_gescannt)
    /// jeden Sollwert, dessen Kanal die Erinnerung nicht bestaetigt hat.
    pub fn letzter_scan(&self, bus_id: i64) -> Result<Vec<Kanalfund>, KonfigFehler> {
        let mut abfrage = self.verbindung.prepare(
            "SELECT k.adresse, k.nummer, k.richtung,
                    kl.position, kl.hersteller, kl.typ, kl.revision
             FROM kanal k
             JOIN klemme kl ON kl.id = k.klemme_id
             WHERE k.bus_id = ?1
             ORDER BY kl.position, k.nummer",
        )?;
        let zeilen = abfrage.query_map(params![bus_id], |zeile| {
            Ok(Kanalfund {
                adresse: Kanaladresse::neu(zeile.get::<_, String>(0)?),
                kanal: zeile.get::<_, i64>(1)? as u16,
                richtung: richtung_aus_text(&zeile.get::<_, String>(2)?),
                klemme: Klemmenangabe {
                    position: zeile.get::<_, i64>(3)? as u16,
                    hersteller: zeile.get(4)?,
                    typ: zeile.get(5)?,
                    revision: zeile.get::<_, i64>(6)? as u32,
                },
            })
        })?;
        Ok(zeilen.collect::<Result<Vec<_>, _>>()?)
    }

    /// Alle gespeicherten Klemmen eines Busses mit ihren Kanaelen.
    pub fn klemmen(&self, bus_id: i64) -> Result<Vec<KlemmeZeile>, KonfigFehler> {
        let mut klemmen_abfrage = self.verbindung.prepare(
            "SELECT id, position, hersteller, typ, revision
             FROM klemme WHERE bus_id = ?1 ORDER BY position",
        )?;
        let roh: Vec<(i64, KlemmeZeile)> = klemmen_abfrage
            .query_map(params![bus_id], |zeile| {
                Ok((
                    zeile.get(0)?,
                    KlemmeZeile {
                        position: zeile.get::<_, i64>(1)? as u16,
                        hersteller: zeile.get(2)?,
                        typ: zeile.get(3)?,
                        revision: zeile.get(4)?,
                        kanaele: Vec::new(),
                    },
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut kanal_abfrage = self.verbindung.prepare(
            "SELECT k.adresse, k.nummer, k.richtung, z.datenpunkt, z.bezeichnung
             FROM kanal k
             LEFT JOIN zuordnung z ON z.kanal_id = k.id
             WHERE k.klemme_id = ?1
             ORDER BY k.nummer",
        )?;

        let mut klemmen = Vec::with_capacity(roh.len());
        for (klemme_id, mut klemme) in roh {
            klemme.kanaele = kanal_abfrage
                .query_map(params![klemme_id], |zeile| {
                    Ok(KanalZeile {
                        adresse: zeile.get(0)?,
                        nummer: zeile.get::<_, i64>(1)? as u16,
                        richtung: richtung_aus_text(&zeile.get::<_, String>(2)?),
                        datenpunkt: zeile.get(3)?,
                        bezeichnung: zeile.get(4)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            klemmen.push(klemme);
        }

        Ok(klemmen)
    }

    // ----- Zuordnung -------------------------------------------------------

    /// Benennt einen Kanal, oder benennt ihn um.
    pub fn zuordnung_setzen(
        &mut self,
        adresse: &str,
        datenpunkt: &str,
        bezeichnung: Option<&str>,
    ) -> Result<(), KonfigFehler> {
        let name = datenpunkt.trim();
        if name.is_empty() {
            return Err(KonfigFehler::NameLeer);
        }

        let kanal_id: i64 = self
            .verbindung
            .query_row(
                "SELECT id FROM kanal WHERE adresse = ?1",
                params![adresse],
                |zeile| zeile.get(0),
            )
            .optional()?
            .ok_or_else(|| KonfigFehler::KanalUnbekannt(adresse.to_owned()))?;

        // Ein Name, der die Adresse eines *anderen* Kanals ist, wuerde diesen
        // anderen Kanal lautlos verschwinden lassen: unbenannte Kanaele werden
        // unter ihrer Adresse gefuehrt, und zwei Datenpunkte mit demselben
        // Namen kann es nicht geben. Deshalb hier abweisen und nicht erst beim
        // Aufbauen der Zuordnung schweigend aufloesen.
        let fremde_adresse: Option<String> = self
            .verbindung
            .query_row(
                "SELECT adresse FROM kanal WHERE adresse = ?1 AND id <> ?2",
                params![name, kanal_id],
                |zeile| zeile.get(0),
            )
            .optional()?;
        if let Some(adresse) = fremde_adresse {
            return Err(KonfigFehler::NameIstFremdeKanaladresse {
                name: name.to_owned(),
                adresse,
            });
        }

        // Gleich die Adresse des anderen Kanals mitlesen, nicht nur seine Id:
        // "der Name ist schon vergeben" laesst den Nutzer suchen, "vergeben an
        // mock.p2.k1" nicht. Beim Einmessen eines Schaltschranks ist das der
        // Unterschied zwischen einer Meldung und einem Hinweis.
        let vergeben: Option<(i64, String)> = self
            .verbindung
            .query_row(
                "SELECT zuordnung.kanal_id, kanal.adresse
                 FROM zuordnung JOIN kanal ON kanal.id = zuordnung.kanal_id
                 WHERE zuordnung.datenpunkt = ?1",
                params![name],
                |zeile| Ok((zeile.get(0)?, zeile.get(1)?)),
            )
            .optional()?;
        if let Some((anderer, adresse)) = vergeben {
            if anderer != kanal_id {
                return Err(KonfigFehler::NameAnKanalVergeben {
                    name: name.to_owned(),
                    adresse,
                });
            }
        }

        self.verbindung.execute(
            "INSERT INTO zuordnung (datenpunkt, kanal_id, bezeichnung)
             VALUES (?1, ?2, ?3)
             ON CONFLICT (kanal_id) DO UPDATE
               SET datenpunkt = excluded.datenpunkt,
                   bezeichnung = excluded.bezeichnung",
            params![name, kanal_id, bezeichnung],
        )?;
        Ok(())
    }

    /// Nimmt einem Kanal seinen Namen. Er bleibt danach unter seiner Adresse
    /// bedienbar.
    ///
    /// `false` heisst: dieser Kanal war gar nicht benannt.
    ///
    /// # Warum das abgewiesen wird, solange Verknuepfungen daran haengen
    ///
    /// `verknuepfung` verweist mit `ON DELETE CASCADE` auf `zuordnung`. Ohne
    /// diese Pruefung raeumte die Datenbank hier stillschweigend mit: der
    /// Nutzer nimmt einen Namen fort, um ihn neu zu vergeben, und verliert
    /// dabei wortlos die Wechselschaltung im Treppenhaus. „Ein Update loescht
    /// oder beschaedigt die Nutzerkonfiguration nie" gilt auch fuer eine
    /// Fremdschluessel-Kaskade — die ist nur die technische Form, in der es
    /// passiert waere.
    ///
    /// Die Kaskade bleibt als Rueckfalllinie im Schema stehen: sie verhindert
    /// verwaiste Zeilen, falls je ein anderer Weg zum Loeschen entsteht.
    ///
    /// **Umbenennen ist davon nicht betroffen** — es behaelt die Zeile und
    /// damit die Verknuepfung, siehe [`Konfiguration::zuordnung_setzen`].
    pub fn zuordnung_loesen(&mut self, adresse: &str) -> Result<bool, KonfigFehler> {
        let name: Option<String> = self
            .verbindung
            .query_row(
                "SELECT z.datenpunkt FROM zuordnung z
                 JOIN kanal k ON k.id = z.kanal_id
                 WHERE k.adresse = ?1",
                params![adresse],
                |zeile| zeile.get(0),
            )
            .optional()?;
        let Some(name) = name else {
            return Ok(false);
        };

        let verknuepfungen = self.verknuepfungen_an(&name)?;
        if !verknuepfungen.is_empty() {
            return Err(KonfigFehler::DatenpunktInVerknuepfung {
                datenpunkt: name,
                verknuepfungen,
            });
        }

        let betroffen = self.verbindung.execute(
            "DELETE FROM zuordnung
             WHERE kanal_id = (SELECT id FROM kanal WHERE adresse = ?1)",
            params![adresse],
        )?;
        Ok(betroffen > 0)
    }

    /// Baut die Zuordnung, die der Buszyklus abfaehrt.
    ///
    /// Zwei Sorten Eintraege, und die Reihenfolge ist wichtig:
    ///
    /// 1. **Benannt** — aus der Datenbank, aber nur, wenn der Kanal auch am Bus
    ///    gefunden wurde und in dieselbe Richtung zeigt wie gespeichert.
    /// 2. **Unbenannt** — jeder uebrige gefundene Kanal, unter seiner Adresse.
    ///
    /// Damit hat jeder gefundene Kanal genau einen Datenpunkt. Ein frisch
    /// gescannter Schaltschrank ist sofort einmessbar, ohne dass jemand
    /// benennen muesste, was er noch nicht kennt — und Benennen ist danach eine
    /// Umbenennung, kein Freischalten.
    ///
    /// Was **nicht** gefunden wurde, steht hier nicht, auch wenn es benannt
    /// ist. Sonst liefe der Zyklus in jedem Takt in einen `UnbekannterKanal`.
    pub fn zuordnung_aufbauen(
        &self,
        quelle: &QuellenId,
        funde: &[Kanalfund],
    ) -> Result<Zuordnung, KonfigFehler> {
        let mut abfrage = self.verbindung.prepare(
            "SELECT z.datenpunkt, k.adresse, k.richtung
             FROM zuordnung z
             JOIN kanal k ON k.id = z.kanal_id
             ORDER BY z.datenpunkt",
        )?;
        let benannte: Vec<(String, String, Leserichtung)> = abfrage
            .query_map([], |zeile| {
                Ok((
                    zeile.get(0)?,
                    zeile.get(1)?,
                    richtung_aus_text(&zeile.get::<_, String>(2)?),
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut zuordnung = Zuordnung::leer();
        for (datenpunkt, adresse, richtung) in benannte {
            let Some(fund) = funde.iter().find(|fund| fund.adresse.text() == adresse) else {
                continue;
            };
            if fund.richtung != richtung {
                continue;
            }
            zuordnung.aufnehmen(
                DatenpunktId::neu(datenpunkt),
                Eintrag {
                    quelle: quelle.clone(),
                    adresse: Kanaladresse::neu(adresse),
                    richtung: fund.richtung,
                },
            );
        }

        zuordnung.unbenannte_uebernehmen(quelle, funde);
        Ok(zuordnung)
    }

    // ----- Verknuepfungen --------------------------------------------------

    /// Alle Verknuepfungen, wie die Konfigurationsansicht sie zeigt.
    pub fn verknuepfungen(&self) -> Result<Vec<VerknuepfungZeile>, KonfigFehler> {
        let mut abfrage = self.verbindung.prepare(
            "SELECT v.id, ein.datenpunkt, aus.datenpunkt, v.art,
                    ein.bezeichnung, aus.bezeichnung
             FROM verknuepfung v
             JOIN zuordnung ein ON ein.id = v.eingang_id
             JOIN zuordnung aus ON aus.id = v.ausgang_id
             ORDER BY ein.datenpunkt, aus.datenpunkt",
        )?;
        let zeilen = abfrage
            .query_map([], |zeile| {
                Ok(VerknuepfungZeile {
                    id: zeile.get(0)?,
                    eingang: zeile.get(1)?,
                    ausgang: zeile.get(2)?,
                    art: zeile.get(3)?,
                    eingang_bezeichnung: zeile.get(4)?,
                    ausgang_bezeichnung: zeile.get(5)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(zeilen)
    }

    /// Legt eine Verknuepfung an. Liefert ihre Nummer.
    ///
    /// Geprueft wird alles, was der Nutzer sofort erklaert bekommen soll:
    ///
    /// - Beide Datenpunkte muessen **benannt** sein. Eine Verknuepfung an einem
    ///   unbenannten Kanal haenge an einem Namen, der sich beim naechsten
    ///   Benennen aendert.
    /// - Der Eingang muss ein Eingang sein, der Ausgang ein Ausgang. Ein
    ///   Lichtschalter, der auf einen Eingang zeigt, ist kein Betriebsfehler,
    ///   sondern ein Konfigurationsfehler — und der soll auffallen, bevor
    ///   jemand vor der Wand steht und drueckt.
    /// - Nicht derselbe Datenpunkt auf beiden Seiten. Das kann nach der
    ///   Richtungspruefung ohnehin nicht mehr vorkommen; die Pruefung steht
    ///   trotzdem da, weil sie eine andere Meldung verdient.
    pub fn verknuepfung_anlegen(
        &mut self,
        eingang: &str,
        ausgang: &str,
        art: &str,
    ) -> Result<i64, KonfigFehler> {
        if Eingangsart::aus_text(art).is_none() {
            return Err(KonfigFehler::EingangsartUnbekannt(art.to_owned()));
        }
        if eingang == ausgang {
            return Err(KonfigFehler::VerknuepfungAufSichSelbst(eingang.to_owned()));
        }

        let eingang_id = self.zuordnung_id_pruefen(eingang, Leserichtung::Eingang)?;
        let ausgang_id = self.zuordnung_id_pruefen(ausgang, Leserichtung::Ausgang)?;

        let vorhanden: Option<i64> = self
            .verbindung
            .query_row(
                "SELECT id FROM verknuepfung WHERE eingang_id = ?1 AND ausgang_id = ?2",
                params![eingang_id, ausgang_id],
                |zeile| zeile.get(0),
            )
            .optional()?;
        if vorhanden.is_some() {
            return Err(KonfigFehler::VerknuepfungVorhanden {
                eingang: eingang.to_owned(),
                ausgang: ausgang.to_owned(),
            });
        }

        self.verbindung.execute(
            "INSERT INTO verknuepfung (eingang_id, ausgang_id, art) VALUES (?1, ?2, ?3)",
            params![eingang_id, ausgang_id, art],
        )?;
        Ok(self.verbindung.last_insert_rowid())
    }

    /// Aendert die Eingangsart einer Verknuepfung.
    ///
    /// `false` heisst: es gibt keine Verknuepfung mit dieser Nummer. Nur die
    /// Art laesst sich aendern — wer die Strecke aendern will, meint eine
    /// andere Verknuepfung und legt sie an.
    pub fn verknuepfung_art_setzen(&mut self, id: i64, art: &str) -> Result<bool, KonfigFehler> {
        if Eingangsart::aus_text(art).is_none() {
            return Err(KonfigFehler::EingangsartUnbekannt(art.to_owned()));
        }
        let betroffen = self.verbindung.execute(
            "UPDATE verknuepfung SET art = ?2 WHERE id = ?1",
            params![id, art],
        )?;
        Ok(betroffen > 0)
    }

    /// Loescht eine Verknuepfung. `false` heisst: es gab keine mit dieser Nummer.
    pub fn verknuepfung_loeschen(&mut self, id: i64) -> Result<bool, KonfigFehler> {
        let betroffen = self
            .verbindung
            .execute("DELETE FROM verknuepfung WHERE id = ?1", params![id])?;
        Ok(betroffen > 0)
    }

    /// Baut die Verknuepfungen, die der Buszyklus auswertet.
    ///
    /// Anders als bei der Zuordnung wird hier **nicht** gegen das Scanergebnis
    /// gefiltert. Eine Verknuepfung, deren Kanal gerade nicht am Bus ist, kostet
    /// nichts: ihr Eingang hat dann keinen Wert, und ohne Wert gibt es keine
    /// Flanke. Sie herauszunehmen haette denselben Effekt und braeuchte eine
    /// zweite Stelle, an der die Bedeutung von „nicht am Bus" steht.
    pub fn verknuepfungen_aufbauen(&self) -> Result<Verknuepfungen, KonfigFehler> {
        let eintraege = self
            .verknuepfungen()?
            .into_iter()
            .filter_map(|zeile| {
                // Eine Art, die dieser Programmstand nicht kennt, wird
                // uebersprungen statt geraten — die CHECK-Liste im Schema laesst
                // sie ohnehin nicht herein.
                Eingangsart::aus_text(&zeile.art).map(|art| Verknuepfung {
                    eingang: DatenpunktId::neu(zeile.eingang),
                    ausgang: DatenpunktId::neu(zeile.ausgang),
                    art,
                })
            })
            .collect();
        Ok(Verknuepfungen::neu(eintraege))
    }

    /// Die Nummer der Zuordnungszeile eines benannten Datenpunkts, samt
    /// Pruefung der Richtung.
    fn zuordnung_id_pruefen(
        &self,
        datenpunkt: &str,
        erwartet: Leserichtung,
    ) -> Result<i64, KonfigFehler> {
        let gefunden: Option<(i64, String)> = self
            .verbindung
            .query_row(
                "SELECT z.id, k.richtung FROM zuordnung z
                 JOIN kanal k ON k.id = z.kanal_id
                 WHERE z.datenpunkt = ?1",
                params![datenpunkt],
                |zeile| Ok((zeile.get(0)?, zeile.get(1)?)),
            )
            .optional()?;

        let Some((id, richtung)) = gefunden else {
            return Err(KonfigFehler::DatenpunktUnbenannt(datenpunkt.to_owned()));
        };
        let richtung = richtung_aus_text(&richtung);
        if richtung != erwartet {
            return Err(KonfigFehler::RichtungFalsch {
                datenpunkt: datenpunkt.to_owned(),
                erwartet,
            });
        }
        Ok(id)
    }

    /// Die Verknuepfungen, die an einem benannten Datenpunkt haengen.
    ///
    /// Fuer die Meldung beim Loesen eines Namens: der Nutzer soll lesen, was er
    /// gerade verlieren wuerde, und nicht raten muessen.
    fn verknuepfungen_an(&self, datenpunkt: &str) -> Result<Vec<String>, KonfigFehler> {
        let mut abfrage = self.verbindung.prepare(
            "SELECT ein.datenpunkt, aus.datenpunkt
             FROM verknuepfung v
             JOIN zuordnung ein ON ein.id = v.eingang_id
             JOIN zuordnung aus ON aus.id = v.ausgang_id
             WHERE ein.datenpunkt = ?1 OR aus.datenpunkt = ?1
             ORDER BY ein.datenpunkt, aus.datenpunkt",
        )?;
        let zeilen = abfrage
            .query_map(params![datenpunkt], |zeile| {
                let eingang: String = zeile.get(0)?;
                let ausgang: String = zeile.get(1)?;
                Ok(format!("{eingang} → {ausgang}"))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(zeilen)
    }

    /// In welche Richtung der Kanal zeigt, der diesen Datenpunkt traegt.
    ///
    /// Aus der **Datenbank**, nicht aus der Zuordnung: beim Anlegen eines
    /// Geraets muss auch dann geprueft werden koennen, ob eine Lampe an einem
    /// Ausgang haengt, wenn die Klemme gerade nicht am Bus ist.
    pub fn datenpunkt_richtung(
        &self,
        datenpunkt: &str,
    ) -> Result<Option<Leserichtung>, KonfigFehler> {
        let richtung: Option<String> = self
            .verbindung
            .query_row(
                "SELECT k.richtung FROM zuordnung z
                 JOIN kanal k ON k.id = z.kanal_id
                 WHERE z.datenpunkt = ?1",
                params![datenpunkt],
                |zeile| zeile.get(0),
            )
            .optional()?;
        Ok(richtung.as_deref().map(richtung_aus_text))
    }

    // ----- Raeume ----------------------------------------------------------

    pub fn raeume(&self) -> Result<Vec<RaumZeile>, KonfigFehler> {
        let mut abfrage = self
            .verbindung
            .prepare("SELECT id, name, reihenfolge FROM raum ORDER BY reihenfolge, id")?;
        let zeilen = abfrage.query_map([], |zeile| {
            Ok(RaumZeile {
                id: zeile.get(0)?,
                name: zeile.get(1)?,
                reihenfolge: zeile.get(2)?,
            })
        })?;
        Ok(zeilen.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn raum_anlegen(&mut self, name: &str) -> Result<i64, KonfigFehler> {
        let name = name.trim();
        if name.is_empty() {
            return Err(KonfigFehler::NameLeer);
        }
        let naechste: i64 = self.verbindung.query_row(
            "SELECT COALESCE(MAX(reihenfolge) + 1, 0) FROM raum",
            [],
            |zeile| zeile.get(0),
        )?;
        self.verbindung
            .execute(
                "INSERT INTO raum (name, reihenfolge) VALUES (?1, ?2)",
                params![name, naechste],
            )
            .map_err(|fehler| {
                eindeutig_deuten(fehler, || KonfigFehler::NameVergeben(name.to_owned()))
            })?;
        Ok(self.verbindung.last_insert_rowid())
    }

    pub fn raum_umbenennen(&mut self, id: i64, name: &str) -> Result<bool, KonfigFehler> {
        let name = name.trim();
        if name.is_empty() {
            return Err(KonfigFehler::NameLeer);
        }
        let betroffen = self
            .verbindung
            .execute("UPDATE raum SET name = ?2 WHERE id = ?1", params![id, name])
            .map_err(|fehler| {
                eindeutig_deuten(fehler, || KonfigFehler::NameVergeben(name.to_owned()))
            })?;
        Ok(betroffen > 0)
    }

    pub fn raum_loeschen(&mut self, id: i64) -> Result<bool, KonfigFehler> {
        let betroffen = self
            .verbindung
            .execute("DELETE FROM raum WHERE id = ?1", params![id])?;
        Ok(betroffen > 0)
    }

    /// Bringt die Raeume in die angegebene Reihenfolge.
    ///
    /// Die Liste muss **alle** Raeume genau einmal nennen. Eine Teilliste waere
    /// die haeufigste Fehlerquelle beim Sortieren: was nicht genannt ist, haette
    /// eine Reihenfolge, die niemand bestimmt hat.
    pub fn raeume_sortieren(&mut self, ids: &[i64]) -> Result<(), KonfigFehler> {
        let vorhanden: Vec<i64> = self.raeume()?.into_iter().map(|raum| raum.id).collect();
        let mut sortiert = ids.to_vec();
        sortiert.sort_unstable();
        sortiert.dedup();
        let mut erwartet = vorhanden.clone();
        erwartet.sort_unstable();
        if sortiert != erwartet {
            return Err(KonfigFehler::SortierungUnvollstaendig {
                genannt: ids.len(),
                vorhanden: vorhanden.len(),
            });
        }

        let transaktion = self.verbindung.transaction()?;
        for (rang, id) in ids.iter().enumerate() {
            transaktion.execute(
                "UPDATE raum SET reihenfolge = ?2 WHERE id = ?1",
                params![id, rang as i64],
            )?;
        }
        transaktion.commit()?;
        Ok(())
    }

    // ----- Geraete ---------------------------------------------------------

    pub fn geraete(&self) -> Result<Vec<GeraetZeile>, KonfigFehler> {
        let mut abfrage = self.verbindung.prepare(
            "SELECT g.id, g.name, g.art, g.raum_id, g.reihenfolge, g.laufzeit_ms
             FROM geraet g
             LEFT JOIN raum r ON r.id = g.raum_id
             ORDER BY r.reihenfolge, g.reihenfolge, g.id",
        )?;
        let mut geraete: Vec<GeraetZeile> = abfrage
            .query_map([], |zeile| {
                Ok(GeraetZeile {
                    id: zeile.get(0)?,
                    name: zeile.get(1)?,
                    art: zeile.get(2)?,
                    raum: zeile.get(3)?,
                    reihenfolge: zeile.get(4)?,
                    laufzeit_ms: zeile.get(5)?,
                    rollen: BTreeMap::new(),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut rollen_abfrage = self.verbindung.prepare(
            "SELECT gd.rolle, z.datenpunkt
             FROM geraet_datenpunkt gd
             JOIN zuordnung z ON z.id = gd.zuordnung_id
             WHERE gd.geraet_id = ?1",
        )?;
        for geraet in &mut geraete {
            geraet.rollen = rollen_abfrage
                .query_map(params![geraet.id], |zeile| {
                    Ok((zeile.get::<_, String>(0)?, zeile.get::<_, String>(1)?))
                })?
                .collect::<Result<BTreeMap<_, _>, _>>()?;
        }

        Ok(geraete)
    }

    pub fn geraet(&self, id: i64) -> Result<Option<GeraetZeile>, KonfigFehler> {
        Ok(self.geraete()?.into_iter().find(|geraet| geraet.id == id))
    }

    /// Legt ein Geraet an. `rollen` bildet Rollennamen auf Datenpunktnamen ab.
    ///
    /// Die Datenpunkte muessen benannt sein — ein Geraet an einem unbenannten
    /// Kanal waere ein Geraet, dessen Kanal beim naechsten Benennen den Namen
    /// wechselt. Wer ein Geraet anlegt, hat den Kanal eingemessen und weiss,
    /// wie er heissen soll.
    pub fn geraet_anlegen(
        &mut self,
        name: &str,
        art: &str,
        raum: Option<i64>,
        rollen: &BTreeMap<String, String>,
    ) -> Result<i64, KonfigFehler> {
        let name = name.trim();
        if name.is_empty() {
            return Err(KonfigFehler::NameLeer);
        }

        let naechste: i64 = self.verbindung.query_row(
            "SELECT COALESCE(MAX(reihenfolge) + 1, 0) FROM geraet WHERE raum_id IS ?1",
            params![raum],
            |zeile| zeile.get(0),
        )?;

        let transaktion = self.verbindung.transaction()?;
        transaktion
            .execute(
                "INSERT INTO geraet (name, art, raum_id, reihenfolge) VALUES (?1, ?2, ?3, ?4)",
                params![name, art, raum, naechste],
            )
            .map_err(|fehler| {
                eindeutig_deuten(fehler, || KonfigFehler::NameVergeben(name.to_owned()))
            })?;
        let geraet_id = transaktion.last_insert_rowid();

        for (rolle, datenpunkt) in rollen {
            let zuordnung_id: i64 = transaktion
                .query_row(
                    "SELECT id FROM zuordnung WHERE datenpunkt = ?1",
                    params![datenpunkt],
                    |zeile| zeile.get(0),
                )
                .optional()?
                .ok_or_else(|| KonfigFehler::DatenpunktUnbekannt(datenpunkt.clone()))?;
            transaktion.execute(
                "INSERT INTO geraet_datenpunkt (geraet_id, rolle, zuordnung_id)
                 VALUES (?1, ?2, ?3)",
                params![geraet_id, rolle, zuordnung_id],
            )?;
        }

        transaktion.commit()?;
        Ok(geraet_id)
    }

    /// Aendert Name, Raum, Reihenfolge oder Laufzeit eines Geraets. `None`
    /// laesst das jeweilige Feld unveraendert.
    ///
    /// Eine Laufzeit von null oder weniger wird abgewiesen: sie waere ein
    /// Antrieb, der sich nicht mehr bewegen laesst, und dass eine
    /// Sicherheitsregel ein Geraet lahmlegt, soll niemand aus Versehen
    /// einstellen koennen.
    pub fn geraet_aendern(
        &mut self,
        id: i64,
        name: Option<&str>,
        raum: Option<Option<i64>>,
        reihenfolge: Option<i64>,
        laufzeit_ms: Option<i64>,
    ) -> Result<bool, KonfigFehler> {
        let Some(vorhanden) = self.geraet(id)? else {
            return Ok(false);
        };

        let name = match name {
            Some(neu) if neu.trim().is_empty() => return Err(KonfigFehler::NameLeer),
            Some(neu) => neu.trim().to_owned(),
            None => vorhanden.name,
        };
        let raum = raum.unwrap_or(vorhanden.raum);
        let reihenfolge = reihenfolge.unwrap_or(vorhanden.reihenfolge);
        let laufzeit_ms = match laufzeit_ms {
            Some(neu) if neu <= 0 => return Err(KonfigFehler::LaufzeitUngueltig(neu)),
            Some(neu) => neu,
            None => vorhanden.laufzeit_ms,
        };

        self.verbindung
            .execute(
                "UPDATE geraet SET name = ?2, raum_id = ?3, reihenfolge = ?4, laufzeit_ms = ?5
                 WHERE id = ?1",
                params![id, name, raum, reihenfolge, laufzeit_ms],
            )
            .map_err(|fehler| {
                eindeutig_deuten(fehler, || KonfigFehler::NameVergeben(name.clone()))
            })?;
        Ok(true)
    }

    pub fn geraet_loeschen(&mut self, id: i64) -> Result<bool, KonfigFehler> {
        let betroffen = self
            .verbindung
            .execute("DELETE FROM geraet WHERE id = ?1", params![id])?;
        Ok(betroffen > 0)
    }

    // ----- Sicherung -------------------------------------------------------

    /// Die vollstaendige Konfiguration als Sicherung.
    pub fn exportieren(&self) -> Result<Sicherung, KonfigFehler> {
        let raeume: Vec<RaumZeile> = self.raeume()?;
        let raum_namen: BTreeMap<i64, String> = raeume
            .iter()
            .map(|raum| (raum.id, raum.name.clone()))
            .collect();

        let mut busse = Vec::new();
        for bus in self.busse()? {
            let klemmen = self
                .klemmen(bus.id)?
                .into_iter()
                .map(|klemme| sicherung::KlemmeSicherung {
                    position: klemme.position,
                    hersteller: klemme.hersteller,
                    typ: klemme.typ,
                    revision: klemme.revision,
                    kanaele: klemme
                        .kanaele
                        .into_iter()
                        .map(|kanal| sicherung::KanalSicherung {
                            adresse: kanal.adresse,
                            nummer: kanal.nummer,
                            richtung: richtung_als_text(kanal.richtung).to_owned(),
                            datenpunkt: kanal.datenpunkt,
                            bezeichnung: kanal.bezeichnung,
                        })
                        .collect(),
                })
                .collect();
            busse.push(sicherung::BusSicherung {
                quellen_id: bus.quellen_id,
                name: bus.name,
                art: bus.art,
                schnittstelle: bus.schnittstelle,
                klemmen,
            });
        }

        let geraete = self
            .geraete()?
            .into_iter()
            .map(|geraet| sicherung::GeraetSicherung {
                name: geraet.name,
                art: geraet.art,
                raum: geraet.raum.and_then(|id| raum_namen.get(&id).cloned()),
                reihenfolge: geraet.reihenfolge,
                laufzeit_ms: geraet.laufzeit_ms,
                rollen: geraet.rollen,
            })
            .collect();

        let verknuepfungen = self
            .verknuepfungen()?
            .into_iter()
            .map(|zeile| sicherung::VerknuepfungSicherung {
                eingang: zeile.eingang,
                ausgang: zeile.ausgang,
                art: zeile.art,
            })
            .collect();

        Ok(Sicherung {
            schema_version: SCHEMA_VERSION,
            busse,
            raeume: raeume
                .into_iter()
                .map(|raum| sicherung::RaumSicherung {
                    name: raum.name,
                    reihenfolge: raum.reihenfolge,
                })
                .collect(),
            geraete,
            verknuepfungen,
        })
    }

    /// Spielt eine Sicherung ein und ersetzt dabei die gesamte Konfiguration.
    ///
    /// Alles in **einer** Transaktion: entweder die Sicherung ist vollstaendig
    /// eingespielt, oder die bisherige Konfiguration steht unveraendert da. Ein
    /// halb eingespieltes Backup gibt es nicht.
    ///
    /// Eine Sicherung aus einer anderen Schemaversion wird abgewiesen und nicht
    /// zurechtgebogen. Lieber eine klare Absage als eine Konfiguration, von der
    /// niemand weiss, was von ihr angekommen ist.
    pub fn importieren(&mut self, sicherung: &Sicherung) -> Result<(), KonfigFehler> {
        if sicherung.schema_version != SCHEMA_VERSION {
            return Err(KonfigFehler::SicherungVersion {
                gefunden: sicherung.schema_version,
                erwartet: SCHEMA_VERSION,
            });
        }

        let transaktion = self.verbindung.transaction()?;

        // Die Fremdschluessel raeumen mit: Klemmen, Kanaele, Zuordnungen und
        // Geraete-Rollen haengen an Bus, Raum und Geraet.
        transaktion.execute("DELETE FROM geraet", [])?;
        transaktion.execute("DELETE FROM bus", [])?;
        transaktion.execute("DELETE FROM raum", [])?;

        let mut raum_ids: BTreeMap<String, i64> = BTreeMap::new();
        for raum in &sicherung.raeume {
            transaktion.execute(
                "INSERT INTO raum (name, reihenfolge) VALUES (?1, ?2)",
                params![raum.name, raum.reihenfolge],
            )?;
            raum_ids.insert(raum.name.clone(), transaktion.last_insert_rowid());
        }

        let mut zuordnung_ids: BTreeMap<String, i64> = BTreeMap::new();
        for bus in &sicherung.busse {
            transaktion.execute(
                "INSERT INTO bus (quellen_id, name, art, schnittstelle) VALUES (?1, ?2, ?3, ?4)",
                params![bus.quellen_id, bus.name, bus.art, bus.schnittstelle],
            )?;
            let bus_id = transaktion.last_insert_rowid();

            for klemme in &bus.klemmen {
                transaktion.execute(
                    "INSERT INTO klemme (bus_id, position, hersteller, typ, revision)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        bus_id,
                        i64::from(klemme.position),
                        klemme.hersteller,
                        klemme.typ,
                        klemme.revision
                    ],
                )?;
                let klemme_id = transaktion.last_insert_rowid();

                for kanal in &klemme.kanaele {
                    if kanal.richtung != "eingang" && kanal.richtung != "ausgang" {
                        return Err(KonfigFehler::SicherungUnschluessig(format!(
                            "Kanal {} hat die Richtung {:?}, die es nicht gibt",
                            kanal.adresse, kanal.richtung
                        )));
                    }
                    transaktion.execute(
                        "INSERT INTO kanal (bus_id, klemme_id, adresse, nummer, richtung)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![
                            bus_id,
                            klemme_id,
                            kanal.adresse,
                            i64::from(kanal.nummer),
                            kanal.richtung
                        ],
                    )?;
                    let kanal_id = transaktion.last_insert_rowid();

                    if let Some(datenpunkt) = &kanal.datenpunkt {
                        transaktion.execute(
                            "INSERT INTO zuordnung (datenpunkt, kanal_id, bezeichnung)
                             VALUES (?1, ?2, ?3)",
                            params![datenpunkt, kanal_id, kanal.bezeichnung],
                        )?;
                        zuordnung_ids.insert(datenpunkt.clone(), transaktion.last_insert_rowid());
                    }
                }
            }
        }

        // Dieselbe Pruefung wie beim Benennen ueber die Oberflaeche: ein Name,
        // der die Adresse eines anderen Kanals ist, liesse diesen Kanal beim
        // Aufbauen der Zuordnung lautlos verschwinden.
        for datenpunkt in zuordnung_ids.keys() {
            let fremd: Option<String> = transaktion
                .query_row(
                    "SELECT k.adresse FROM kanal k
                     LEFT JOIN zuordnung z ON z.kanal_id = k.id
                     WHERE k.adresse = ?1 AND (z.datenpunkt IS NULL OR z.datenpunkt <> ?1)",
                    params![datenpunkt],
                    |zeile| zeile.get(0),
                )
                .optional()?;
            if let Some(adresse) = fremd {
                return Err(KonfigFehler::NameIstFremdeKanaladresse {
                    name: datenpunkt.clone(),
                    adresse,
                });
            }
        }

        for geraet in &sicherung.geraete {
            let raum_id = match &geraet.raum {
                Some(name) => Some(*raum_ids.get(name).ok_or_else(|| {
                    KonfigFehler::SicherungUnschluessig(format!(
                        "Gerät {:?} nennt den Raum {name:?}, den es in der Sicherung nicht gibt",
                        geraet.name
                    ))
                })?),
                None => None,
            };

            transaktion.execute(
                "INSERT INTO geraet (name, art, raum_id, reihenfolge, laufzeit_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    geraet.name,
                    geraet.art,
                    raum_id,
                    geraet.reihenfolge,
                    geraet.laufzeit_ms
                ],
            )?;
            let geraet_id = transaktion.last_insert_rowid();

            for (rolle, datenpunkt) in &geraet.rollen {
                let zuordnung_id = *zuordnung_ids.get(datenpunkt).ok_or_else(|| {
                    KonfigFehler::SicherungUnschluessig(format!(
                        "Geraet {:?} nennt den Datenpunkt {datenpunkt:?}, den es in der \
                         Sicherung nicht gibt",
                        geraet.name
                    ))
                })?;
                transaktion.execute(
                    "INSERT INTO geraet_datenpunkt (geraet_id, rolle, zuordnung_id)
                     VALUES (?1, ?2, ?3)",
                    params![geraet_id, rolle, zuordnung_id],
                )?;
            }
        }

        // Die Verknuepfungen zum Schluss: sie verweisen auf Zuordnungszeilen,
        // die es erst geben muss.
        //
        // Geprueft wird hier dasselbe wie beim Anlegen ueber die Oberflaeche,
        // nur mit anderer Meldung — eine von Hand reparierte Sicherungsdatei
        // soll nicht stillschweigend eine Verknuepfung verlieren oder eine
        // anlegen, die in die falsche Richtung zeigt.
        for verknuepfung in &sicherung.verknuepfungen {
            if Eingangsart::aus_text(&verknuepfung.art).is_none() {
                return Err(KonfigFehler::EingangsartUnbekannt(verknuepfung.art.clone()));
            }

            let seite = |datenpunkt: &String, erwartet: Leserichtung| {
                let id = *zuordnung_ids.get(datenpunkt).ok_or_else(|| {
                    KonfigFehler::SicherungUnschluessig(format!(
                        "eine Verknüpfung nennt den Datenpunkt {datenpunkt:?}, den es in der \
                         Sicherung nicht gibt"
                    ))
                })?;
                let richtung: String = transaktion.query_row(
                    "SELECT k.richtung FROM zuordnung z
                     JOIN kanal k ON k.id = z.kanal_id
                     WHERE z.id = ?1",
                    params![id],
                    |zeile| zeile.get(0),
                )?;
                if richtung_aus_text(&richtung) != erwartet {
                    return Err(KonfigFehler::RichtungFalsch {
                        datenpunkt: datenpunkt.clone(),
                        erwartet,
                    });
                }
                Ok::<i64, KonfigFehler>(id)
            };

            let eingang_id = seite(&verknuepfung.eingang, Leserichtung::Eingang)?;
            let ausgang_id = seite(&verknuepfung.ausgang, Leserichtung::Ausgang)?;

            transaktion.execute(
                "INSERT INTO verknuepfung (eingang_id, ausgang_id, art) VALUES (?1, ?2, ?3)",
                params![eingang_id, ausgang_id, verknuepfung.art],
            )?;
        }

        transaktion.commit()?;
        Ok(())
    }
}

pub fn richtung_als_text(richtung: Leserichtung) -> &'static str {
    match richtung {
        Leserichtung::Eingang => "eingang",
        Leserichtung::Ausgang => "ausgang",
    }
}

/// Deutet den Text aus der Datenbank.
///
/// Alles ausser `"ausgang"` gilt als Eingang. Das ist die vorsichtige Seite:
/// auf einen Eingang wird nicht geschrieben. Ein `CHECK` in der Tabelle laesst
/// ohnehin nur die beiden Werte zu.
fn richtung_aus_text(text: &str) -> Leserichtung {
    match text {
        "ausgang" => Leserichtung::Ausgang,
        _ => Leserichtung::Eingang,
    }
}

/// Macht aus einem Eindeutigkeitsverstoss der Datenbank eine Meldung, die dem
/// Nutzer sagt, was los ist.
fn eindeutig_deuten(
    fehler: rusqlite::Error,
    deutung: impl FnOnce() -> KonfigFehler,
) -> KonfigFehler {
    match &fehler {
        rusqlite::Error::SqliteFailure(sqlite, _)
            if sqlite.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            deutung()
        }
        _ => KonfigFehler::from(fehler),
    }
}

#[derive(Debug)]
pub enum KonfigFehler {
    Datenbank(rusqlite::Error),
    /// Die Datei stammt von einem neueren Programmstand.
    SchemaZuNeu {
        gefunden: u32,
        unterstuetzt: u32,
    },
    BusUnbekannt(String),
    KanalUnbekannt(String),
    DatenpunktUnbekannt(String),
    NameLeer,
    /// Die Laufzeitbegrenzung eines Antriebs ist null oder negativ.
    LaufzeitUngueltig(i64),
    /// Ein Raum- oder Geraetename ist schon vergeben.
    NameVergeben(String),
    /// Der gewuenschte Datenpunktname gehoert schon einem anderen Kanal.
    ///
    /// Eigene Variante statt [`KonfigFehler::NameVergeben`], weil hier ein Ort
    /// dazugehoert: Der Nutzer muss wissen, **wo** der Name schon haengt, sonst
    /// sucht er ihn im halben Schaltschrank.
    NameAnKanalVergeben {
        name: String,
        adresse: String,
    },
    /// Der gewuenschte Name ist die Adresse eines anderen Kanals. Vergeben
    /// wuerde er diesen anderen Kanal unbedienbar machen.
    NameIstFremdeKanaladresse {
        name: String,
        adresse: String,
    },
    SortierungUnvollstaendig {
        genannt: usize,
        vorhanden: usize,
    },
    SicherungVersion {
        gefunden: u32,
        erwartet: u32,
    },
    SicherungUnschluessig(String),
    /// Eine Eingangsart, die dieser Programmstand nicht kennt.
    EingangsartUnbekannt(String),
    /// Verknuepft werden kann nur, was benannt ist.
    DatenpunktUnbenannt(String),
    /// Der Datenpunkt zeigt in die falsche Richtung: ein Schalter am Ausgang,
    /// eine Lampe am Eingang.
    RichtungFalsch {
        datenpunkt: String,
        erwartet: Leserichtung,
    },
    VerknuepfungAufSichSelbst(String),
    VerknuepfungVorhanden {
        eingang: String,
        ausgang: String,
    },
    /// Der Name soll geloest werden, aber es haengen Verknuepfungen daran.
    ///
    /// Sie mitzuloeschen waere ein stiller Verlust von Konfiguration, siehe
    /// [`Konfiguration::zuordnung_loesen`].
    DatenpunktInVerknuepfung {
        datenpunkt: String,
        verknuepfungen: Vec<String>,
    },
}

impl fmt::Display for KonfigFehler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Datenbank(fehler) => write!(f, "Datenbankfehler: {fehler}"),
            Self::SchemaZuNeu {
                gefunden,
                unterstuetzt,
            } => write!(
                f,
                "die Konfiguration hat Schemaversion {gefunden}, dieser Programmstand kennt \
                 nur bis {unterstuetzt} — bitte die neuere Fassung des Dienstes verwenden"
            ),
            Self::BusUnbekannt(quelle) => write!(f, "kein Bus mit der Quelle {quelle}"),
            Self::KanalUnbekannt(adresse) => write!(f, "kein Kanal mit der Adresse {adresse}"),
            Self::DatenpunktUnbekannt(name) => write!(
                f,
                "der Datenpunkt {name} ist nicht vergeben — der Kanal muss erst benannt werden"
            ),
            Self::NameLeer => write!(f, "der Name darf nicht leer sein"),
            Self::LaufzeitUngueltig(wert) => write!(
                f,
                "die Laufzeitbegrenzung muss größer als null sein, nicht {wert} ms"
            ),
            Self::NameVergeben(name) => write!(f, "der Name {name} ist schon vergeben"),
            Self::NameAnKanalVergeben { name, adresse } => write!(
                f,
                "der Name {name} ist schon an den Kanal {adresse} vergeben — \
                 dort zuerst die Benennung entfernen oder einen anderen Namen wählen"
            ),
            Self::NameIstFremdeKanaladresse { name, adresse } => write!(
                f,
                "der Name {name} ist die Adresse des Kanals {adresse}; er würde diesen Kanal \
                 unbedienbar machen"
            ),
            Self::SortierungUnvollstaendig { genannt, vorhanden } => write!(
                f,
                "die Sortierung nennt {genannt} Räume, es gibt aber {vorhanden} — sie muss \
                 alle genau einmal nennen"
            ),
            Self::SicherungVersion { gefunden, erwartet } => write!(
                f,
                "die Sicherung stammt aus Schemaversion {gefunden}, erwartet wird {erwartet}"
            ),
            Self::SicherungUnschluessig(grund) => write!(f, "Sicherung unschlüssig: {grund}"),
            Self::EingangsartUnbekannt(art) => write!(
                f,
                "unbekannte Eingangsart: {art} — möglich sind „taster“ und „schalter“"
            ),
            Self::DatenpunktUnbenannt(name) => write!(
                f,
                "{name} ist kein benannter Datenpunkt — verknüpfen lässt sich nur, was einen \
                 Namen hat"
            ),
            Self::RichtungFalsch {
                datenpunkt,
                erwartet,
            } => {
                let richtung = match erwartet {
                    Leserichtung::Eingang => "Eingang",
                    Leserichtung::Ausgang => "Ausgang",
                };
                write!(f, "{datenpunkt} ist kein {richtung}")
            }
            Self::VerknuepfungAufSichSelbst(name) => write!(
                f,
                "{name} kann sich nicht selbst schalten — Eingang und Ausgang müssen \
                 verschieden sein"
            ),
            Self::VerknuepfungVorhanden { eingang, ausgang } => write!(
                f,
                "{eingang} schaltet {ausgang} bereits — eine zweite Verknüpfung derselben \
                 Strecke würde bei jedem Druck zweimal umschalten und damit gar nichts"
            ),
            Self::DatenpunktInVerknuepfung {
                datenpunkt,
                verknuepfungen,
            } => write!(
                f,
                "an {datenpunkt} hängen noch Verknüpfungen ({}) — sie zuerst löschen. \
                 Zum Ändern des Namens genügt Umbenennen; das erhält die Verknüpfungen.",
                verknuepfungen.join(", ")
            ),
        }
    }
}

impl Error for KonfigFehler {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Datenbank(fehler) => Some(fehler),
            _ => None,
        }
    }
}

impl From<rusqlite::Error> for KonfigFehler {
    fn from(fehler: rusqlite::Error) -> Self {
        Self::Datenbank(fehler)
    }
}
