//! EtherCAT-Adapter auf Basis von `ethercrab`.
//!
//! # Aufbau
//!
//! Drei Dinge laufen hier nebeneinander:
//!
//! - ein **TX/RX-Thread**, der die Rahmen ueber den Raw-Socket schiebt. Er
//!   gehoert `ethercrab` und wird in [`EtherCatQuelle::neu`] gestartet.
//! - das **lokale Prozessabbild**: zwei flache Bytepuffer, die dieser Quelle
//!   allein gehoeren. `lesen` und `schreiben` arbeiten nur darauf.
//! - der **Buszyklus**, der die Puffer mit dem Prozessdatenabbild von
//!   `ethercrab` austauscht.
//!
//! # Was im Takt passieren darf
//!
//! Keine Sperre, keine Allokation, kein Logging, keine Datei, kein Netz ausser
//! dem Bus selbst. Die Puffer stehen nach dem Scan in ihrer endgueltigen
//! Groesse, kopiert wird mit `copy_from_slice`, nachgeschlagen in einer
//! vorbereiteten Tabelle.
//!
//! Eine Einschraenkung gehoert benannt: [`Quelle::zyklus`] wartet auf die
//! Rueckkehr des Rahmens. Das ist keine Verletzung der Regel, sondern ihr
//! Zweck — ein Buszyklus *ist* das Warten auf den Bus. Entscheidend ist die
//! harte Grenze: [`RAHMEN_ZEITGRENZE`] liegt weit unter den rund 100 ms, nach
//! denen die Klemmen-Watchdogs zuschlagen. Unbegrenzt wartet nichts.
//!
//! Das ist der Unterschied zum Mock, wo eine Sperre fuer die Testbarkeit
//! ausdruecklich erlaubt ist.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use ethercrab::std::{ethercat_now, tx_rx_task};
use ethercrab::subdevice_group::Op;
use ethercrab::{DefaultLock, MainDevice, MainDeviceConfig, PduStorage, SubDeviceGroup, Timeouts};

use ha_kern::datenpunkt::{Kanaladresse, Leserichtung, QuellenId, Wert};
use ha_kern::quelle::{Kanalfund, Klemmenangabe, Quelle, QuellenFehler, Quellenzustand};
use ha_klemmen::{treiber_fuer, Geraetekennung, Richtung};

/// Geraete am Strang. Grosszuegig fuer ein Haus: Koppler, Abzweige und
/// Klemmen zusammengezaehlt.
const MAX_SUBGERAETE: usize = 64;

/// Groesse des gesamten Prozessdatenabbilds in Byte. Digitale Klemmen belegen
/// ein bis zwei Byte; 512 reichen fuer weit mehr, als an einen Strang passt.
const PDI_BYTES: usize = 512;

/// Gleichzeitig unterwegs seiende Rahmen.
const MAX_RAHMEN: usize = 16;

/// Groesster Rahmeninhalt in Byte.
const MAX_RAHMEN_DATEN: usize = 1100;

/// Zeitgrenze fuer einen einzelnen Rahmen.
///
/// Muss deutlich unter dem Klemmen-Watchdog von etwa 100 ms liegen: lieber ein
/// gemeldeter Fehler im Takt als eine Steuerung, die wartet, waehrend im Haus
/// die Relais abfallen.
const RAHMEN_ZEITGRENZE: Duration = Duration::from_millis(2);

/// Wartezeit auf die Meldung des TX/RX-Threads, ob der Socket offen ist.
const START_ZEITGRENZE: Duration = Duration::from_secs(2);

/// Rahmenspeicher fuer `ethercrab`.
///
/// Muss ein `static` sein und laesst sich genau einmal aufteilen. Damit kann
/// es je Prozess nur **eine** EtherCAT-Quelle geben — passend zu "ein Segment,
/// ein Master-Port" aus `docs/hardware.md`. Ein zweiter Versuch liefert einen
/// Fehler statt einer Panik.
static RAHMENSPEICHER: PduStorage<MAX_RAHMEN, MAX_RAHMEN_DATEN> = PduStorage::new();

/// Die Gruppe, nachdem sie in OP ist. `DefaultLock` und `NoDc` sind die
/// Vorgaben von `ethercrab`; verteilte Uhren braucht digitales Schalten nicht.
type Busgruppe = SubDeviceGroup<MAX_SUBGERAETE, PDI_BYTES, DefaultLock, Op>;

/// Wo ein Kanal im lokalen Prozessabbild liegt. Im Takt nachgeschlagen.
#[derive(Debug, Clone, Copy)]
struct Belegung {
    richtung: Leserichtung,
    /// Index im flachen lokalen Puffer der jeweiligen Richtung.
    byte: usize,
    bit: u8,
}

/// Wo ein Subgeraet im lokalen Prozessabbild liegt.
#[derive(Debug, Clone, Copy, Default)]
struct Lage {
    eingang: usize,
    eingang_bytes: usize,
    ausgang: usize,
    ausgang_bytes: usize,
}

pub struct EtherCatQuelle {
    kennung: QuellenId,
    schnittstelle: String,
    maindevice: MainDevice<'static>,
    gruppe: Option<Busgruppe>,
    /// Nach Position geordnet, gleiche Reihenfolge wie `gruppe.iter()`.
    lagen: Vec<Lage>,
    belegungen: BTreeMap<Kanaladresse, Belegung>,
    eingangsbild: Vec<u8>,
    ausgangsbild: Vec<u8>,
    zustand: Quellenzustand,
}

impl EtherCatQuelle {
    /// Prueft die Voraussetzungen, oeffnet den Socket und startet den
    /// TX/RX-Thread.
    ///
    /// `schnittstelle` ist der Name des Netzwerk-Interfaces, z. B. `eth0`.
    pub fn neu(
        kennung: impl Into<String>,
        schnittstelle: impl Into<String>,
    ) -> Result<Self, QuellenFehler> {
        let kennung = QuellenId::neu(kennung);
        let schnittstelle = schnittstelle.into();

        // Erst die beiden Fragen beantworten, die sonst als irrefuehrender
        // Socket-Fehler zurueckkommen. Siehe `docs/hardware.md`, "Rechte".
        schnittstelle_pruefen(&schnittstelle)?;
        rechte_pruefen()?;

        let (sender, empfaenger, rahmenschleife) = RAHMENSPEICHER.try_split().map_err(|_| {
            QuellenFehler::NichtUnterstuetzt(
                "mehr als eine EtherCAT-Quelle je Prozess — der Rahmenspeicher \
                 laesst sich nur einmal aufteilen",
            )
        })?;

        // Der Socket wird im Thread geoeffnet und sein Ergebnis
        // zurueckgemeldet, damit ein Fehler beim Oeffnen hier ankommt und
        // nicht still in einem Thread verschwindet.
        let (rueckmeldung, antwort) = mpsc::channel();
        let name = schnittstelle.clone();
        thread::Builder::new()
            .name(String::from("ethercat-tx-rx"))
            .spawn(move || match tx_rx_task(&name, sender, empfaenger) {
                Ok(aufgabe) => {
                    let _ = rueckmeldung.send(Ok(()));
                    let _ = async_io::block_on(aufgabe);
                }
                Err(fehler) => {
                    let _ = rueckmeldung.send(Err(fehler.to_string()));
                }
            })
            .map_err(|fehler| {
                QuellenFehler::Zyklus(format!("TX/RX-Thread nicht startbar: {fehler}"))
            })?;

        match antwort.recv_timeout(START_ZEITGRENZE) {
            Ok(Ok(())) => {}
            Ok(Err(grund)) => return Err(socket_fehler_deuten(&schnittstelle, &grund)),
            Err(_) => {
                return Err(QuellenFehler::Zyklus(format!(
                    "TX/RX-Thread hat sich nach {} s nicht gemeldet",
                    START_ZEITGRENZE.as_secs()
                )))
            }
        }

        let maindevice = MainDevice::new(
            rahmenschleife,
            Timeouts {
                pdu: RAHMEN_ZEITGRENZE,
                wait_loop_delay: Duration::from_millis(2),
                mailbox_response: Duration::from_millis(1000),
                ..Default::default()
            },
            MainDeviceConfig::default(),
        );

        Ok(Self {
            kennung,
            schnittstelle,
            maindevice,
            gruppe: None,
            lagen: Vec::new(),
            belegungen: BTreeMap::new(),
            eingangsbild: Vec::new(),
            ausgangsbild: Vec::new(),
            zustand: Quellenzustand::Unbekannt,
        })
    }

    pub fn schnittstelle(&self) -> &str {
        &self.schnittstelle
    }
}

impl Quelle for EtherCatQuelle {
    fn kennung(&self) -> QuellenId {
        self.kennung.clone()
    }

    fn zustand(&self) -> Quellenzustand {
        self.zustand.clone()
    }

    /// Bus scannen, nach OP schalten und je Kanal einen Fund liefern.
    ///
    /// Laeuft vor dem ersten Takt und darf allokieren und dauern.
    ///
    /// Geraete ohne Prozessdaten — Koppler, Abzweige, unbekannte Typen —
    /// liefern keinen Fund, zaehlen aber bei der Position mit. Nur so bleiben
    /// die Adressen der Klemmen dahinter ueber Umbauten hinweg stabil.
    fn scannen(&mut self) -> Result<Vec<Kanalfund>, QuellenFehler> {
        let gruppe = async_io::block_on(
            self.maindevice
                .init_single_group::<MAX_SUBGERAETE, PDI_BYTES>(ethercat_now),
        )
        .map_err(|fehler| QuellenFehler::Zyklus(format!("Bus-Scan fehlgeschlagen: {fehler}")))?;

        let gruppe = async_io::block_on(gruppe.into_op(&self.maindevice)).map_err(|fehler| {
            QuellenFehler::Zyklus(format!("Uebergang nach OP fehlgeschlagen: {fehler}"))
        })?;

        let mut funde = Vec::new();
        let mut lagen = Vec::new();
        let mut belegungen = BTreeMap::new();
        let mut eingang_gesamt = 0usize;
        let mut ausgang_gesamt = 0usize;

        for (index, subgeraet) in gruppe.iter(&self.maindevice).enumerate() {
            // Position wie im Schaltschrank abgezaehlt, Koppler eingerechnet.
            let position = u16::try_from(index + 1).unwrap_or(u16::MAX);
            let identitaet = subgeraet.identity();
            let kennung = Geraetekennung {
                hersteller_id: identitaet.vendor_id,
                produkt_id: identitaet.product_id,
                revision: identitaet.revision,
            };

            let ein_aus = subgeraet.io_raw();
            let lage = Lage {
                eingang: eingang_gesamt,
                eingang_bytes: ein_aus.inputs().len(),
                ausgang: ausgang_gesamt,
                ausgang_bytes: ein_aus.outputs().len(),
            };
            eingang_gesamt += lage.eingang_bytes;
            ausgang_gesamt += lage.ausgang_bytes;
            lagen.push(lage);

            let Some(treiber) = treiber_fuer(kennung) else {
                // Unbekannter Typ: kein Fund, aber die Position ist vergeben
                // und die Bytes sind gezaehlt. Die Anlage laeuft weiter.
                continue;
            };

            // Der Bus ist die Wahrheit. Weicht das Prozessabbild von dem ab,
            // was der Treiber angibt, passt der Treiber nicht zum Geraet —
            // dann lieber keine Kanaele als falsch zugeordnete Bits.
            if treiber.eingangsbytes() != lage.eingang_bytes
                || treiber.ausgangsbytes() != lage.ausgang_bytes
            {
                continue;
            }

            let klemme = Klemmenangabe {
                position,
                hersteller: String::from(treiber.hersteller()),
                typ: String::from(treiber.typ()),
                revision: identitaet.revision,
            };

            for kanal in treiber.kanaele() {
                let adresse = adresse_bauen(&self.kennung, position, kanal.nummer);
                let (richtung, versatz) = match kanal.richtung {
                    Richtung::Eingang => (Leserichtung::Eingang, lage.eingang),
                    Richtung::Ausgang => (Leserichtung::Ausgang, lage.ausgang),
                };

                belegungen.insert(
                    adresse.clone(),
                    Belegung {
                        richtung,
                        byte: versatz + kanal.byte,
                        bit: kanal.bit,
                    },
                );

                funde.push(Kanalfund {
                    adresse,
                    richtung,
                    klemme: klemme.clone(),
                    kanal: kanal.nummer,
                });
            }
        }

        // Definierter Zustand nach dem Start: alles aus.
        self.eingangsbild = vec![0; eingang_gesamt];
        self.ausgangsbild = vec![0; ausgang_gesamt];
        self.lagen = lagen;
        self.belegungen = belegungen;
        self.gruppe = Some(gruppe);
        self.zustand = Quellenzustand::Bereit;

        Ok(funde)
    }

    /// Setzt ein Bit im lokalen Ausgangsabbild. Kein Buskontakt.
    fn schreiben(&mut self, kanal: &Kanaladresse, wert: Wert) -> Result<(), QuellenFehler> {
        let Some(belegung) = self.belegungen.get(kanal) else {
            return Err(QuellenFehler::UnbekannterKanal(kanal.clone()));
        };

        let Wert::Digital(gesetzt) = wert;
        match belegung.richtung {
            Leserichtung::Ausgang => {
                if bit_setzen(&mut self.ausgangsbild, belegung.byte, belegung.bit, gesetzt) {
                    Ok(())
                } else {
                    Err(QuellenFehler::UnbekannterKanal(kanal.clone()))
                }
            }
            Leserichtung::Eingang => Err(QuellenFehler::NichtUnterstuetzt(
                "auf einen Eingang laesst sich nicht schreiben",
            )),
        }
    }

    /// Liest ein Bit aus dem lokalen Prozessabbild. Kein Buskontakt.
    ///
    /// Bei Ausgaengen kommt zurueck, was zuletzt geschrieben wurde. Das ist
    /// keine Messung — die Klemme spiegelt ihr Prozessabbild, sie sieht nicht,
    /// ob die Lampe brennt.
    fn lesen(&self, kanal: &Kanaladresse) -> Option<Wert> {
        let belegung = self.belegungen.get(kanal)?;
        let bild = match belegung.richtung {
            Leserichtung::Eingang => &self.eingangsbild,
            Leserichtung::Ausgang => &self.ausgangsbild,
        };

        bit_lesen(bild, belegung.byte, belegung.bit).map(Wert::Digital)
    }

    /// Ein Buszyklus: Ausgaenge hinaus, Rahmen tauschen, Eingaenge herein.
    fn zyklus(&mut self) -> Result<(), QuellenFehler> {
        let Some(gruppe) = self.gruppe.as_ref() else {
            return Err(QuellenFehler::NichtVerbunden);
        };

        // Die Sperren um das Prozessdatenabbild gehoeren `ethercrab` und sind
        // unbestritten: sie werden je Subgeraet genommen und sofort wieder
        // abgegeben. Ueber `tx_rx` hinweg darf keine gehalten werden — das
        // waere eine Verklemmung, denn `tx_rx` nimmt dieselbe Sperre.
        for (index, subgeraet) in gruppe.iter(&self.maindevice).enumerate() {
            let lage = self.lagen[index];
            if lage.ausgang_bytes == 0 {
                continue;
            }
            let mut ein_aus = subgeraet.io_raw_mut();
            ein_aus.outputs().copy_from_slice(
                &self.ausgangsbild[lage.ausgang..lage.ausgang + lage.ausgang_bytes],
            );
        }

        if let Err(fehler) = async_io::block_on(gruppe.tx_rx(&self.maindevice)) {
            let fehler = QuellenFehler::Zyklus(fehler.to_string());
            self.zustand = Quellenzustand::Gestoert(fehler.clone());
            return Err(fehler);
        }

        for (index, subgeraet) in gruppe.iter(&self.maindevice).enumerate() {
            let lage = self.lagen[index];
            if lage.eingang_bytes == 0 {
                continue;
            }
            let ein_aus = subgeraet.io_raw();
            self.eingangsbild[lage.eingang..lage.eingang + lage.eingang_bytes]
                .copy_from_slice(ein_aus.inputs());
        }

        Ok(())
    }
}

/// Adresse eines Kanals: Quelle, Position im Strang, Kanalnummer.
///
/// Die Position zaehlt **alle** Geraete am Strang mit, auch Koppler und
/// Abzweige ohne Prozessdaten — genau so, wie der Nutzer sie im Schaltschrank
/// abzaehlt. Die Kanalnummer ist die auf der Klemme aufgedruckte, ab 1.
///
/// Warum gerade diese beiden Angaben, wo die Adresse spaeter in SQLite steht
/// und danach noch passen muss:
///
/// - Die Position ergibt sich aus der **Verkabelung**, nicht aus der
///   Reihenfolge oder dem Zeitpunkt eines Scans. Sie ist ueber Neustarts
///   identisch, solange niemand umbaut.
/// - Nicht die Station Address (`0x1000 + n`): die vergibt der Master, sie ist
///   sein Implementierungsdetail und darf sich aendern.
/// - Nicht ein Index ueber nur die Klemmen mit Prozessdaten: der Einbau eines
///   Abzweigs wuerde alles dahinter verschieben.
/// - Nicht die Seriennummer: dann waere nach dem Tausch einer defekten Klemme
///   die halbe Konfiguration ungueltig.
///
/// Bleibt ein Fall, gegen den keine Adresse hilft: wer mitten im Strang eine
/// Klemme **einfuegt**, verschiebt alles dahinter. Dagegen hilft nur ein
/// Vergleich beim Scan — Hersteller, Typ und Revision stehen dafuer im
/// [`Kanalfund`], sobald die Konfiguration in SQLite liegt.
fn adresse_bauen(quelle: &QuellenId, position: u16, kanal: u16) -> Kanaladresse {
    Kanaladresse::neu(format!("{quelle}.p{position}.k{kanal}"))
}

fn bit_lesen(bild: &[u8], byte: usize, bit: u8) -> Option<bool> {
    bild.get(byte).map(|inhalt| inhalt & (1 << bit) != 0)
}

/// `false`, wenn das Byte ausserhalb des Abbilds liegt.
fn bit_setzen(bild: &mut [u8], byte: usize, bit: u8, gesetzt: bool) -> bool {
    match bild.get_mut(byte) {
        Some(inhalt) => {
            if gesetzt {
                *inhalt |= 1 << bit;
            } else {
                *inhalt &= !(1 << bit);
            }
            true
        }
        None => false,
    }
}

/// Gibt es die Schnittstelle ueberhaupt?
fn schnittstelle_pruefen(name: &str) -> Result<(), QuellenFehler> {
    if Path::new(&format!("/sys/class/net/{name}")).exists() {
        return Ok(());
    }

    Err(QuellenFehler::SchnittstelleFehlt(format!(
        "Netzwerk-Schnittstelle \"{name}\" gibt es nicht. Vorhanden: {}",
        schnittstellen_auflisten().join(", ")
    )))
}

fn schnittstellen_auflisten() -> Vec<String> {
    let Ok(eintraege) = fs::read_dir("/sys/class/net") else {
        return vec![String::from("nicht ermittelbar")];
    };

    let mut namen: Vec<String> = eintraege
        .flatten()
        .map(|eintrag| eintrag.file_name().to_string_lossy().into_owned())
        .collect();
    namen.sort();
    namen
}

/// Bitnummer von CAP_NET_RAW in den Capability-Masken des Kernels.
const CAP_NET_RAW: u32 = 13;

/// Hat der Prozess das Recht, einen Raw-Socket zu oeffnen?
///
/// Fehlt CAP_NET_RAW, aeussert sich das auf der Ebene darunter irrefuehrend
/// als "kein Interface gefunden" — laut `docs/hardware.md` die haeufigste
/// Fehlerursache ueberhaupt. Deshalb wird hier vorher nachgesehen.
///
/// Laesst sich `/proc/self/status` nicht lesen oder nicht deuten, gilt die
/// Pruefung als bestanden: dann spricht eben der Socket-Fehler. Eine Diagnose
/// darf keine neue Fehlerquelle werden.
fn rechte_pruefen() -> Result<(), QuellenFehler> {
    let Ok(status) = fs::read_to_string("/proc/self/status") else {
        return Ok(());
    };
    let Some(zeile) = status.lines().find(|zeile| zeile.starts_with("CapEff:")) else {
        return Ok(());
    };
    let Some(maske) = zeile.split_whitespace().nth(1) else {
        return Ok(());
    };
    let Ok(faehigkeiten) = u64::from_str_radix(maske, 16) else {
        return Ok(());
    };

    if faehigkeiten & (1 << CAP_NET_RAW) != 0 {
        return Ok(());
    }

    Err(QuellenFehler::RechteFehlen(String::from(
        "Dem Prozess fehlt CAP_NET_RAW. Ohne diese Faehigkeit laesst sich kein \
         Raw-Socket oeffnen, und der Fehler kommt weiter unten irrefuehrend als \
         \"kein Interface gefunden\" zurueck.\n  \
         Zum Ausprobieren:  sudo setcap cap_net_raw,cap_net_admin+eip <programm>\n  \
         Im Dauerbetrieb:   systemd-Unit mit \
         AmbientCapabilities=CAP_NET_RAW CAP_NET_ADMIN\n  \
         Oder zum Entwickeln: mit --mock starten, dann wird keine Hardware gebraucht.",
    )))
}

/// Deutet einen Fehler beim Oeffnen des Sockets.
///
/// Die Vorabpruefung faengt den Regelfall ab. Meldet der Socket trotzdem
/// fehlende Rechte — etwa weil die Capability zwar gesetzt, aber nicht
/// vererbt ist —, soll die Meldung trotzdem sagen, worum es geht.
fn socket_fehler_deuten(schnittstelle: &str, grund: &str) -> QuellenFehler {
    let klein = grund.to_lowercase();
    if klein.contains("permission") || klein.contains("denied") || klein.contains("eperm") {
        return QuellenFehler::RechteFehlen(format!(
            "Socket auf \"{schnittstelle}\" abgelehnt: {grund}\n  \
             Das ist fast immer CAP_NET_RAW. Siehe docs/hardware.md, Abschnitt \"Rechte\"."
        ));
    }

    QuellenFehler::Zyklus(format!(
        "Socket auf \"{schnittstelle}\" nicht zu oeffnen: {grund}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Der Weg Kanalnummer → Byte → Bit → Puffer, ohne Bus.
    mod prozessabbild {
        use super::*;

        #[test]
        fn bit_setzen_und_lesen() {
            let mut bild = vec![0u8; 2];

            assert!(bit_setzen(&mut bild, 0, 0, true));
            assert_eq!(bild[0], 0b0000_0001);
            assert_eq!(bit_lesen(&bild, 0, 0), Some(true));
            assert_eq!(bit_lesen(&bild, 0, 1), Some(false));
        }

        #[test]
        fn bits_stehen_nebeneinander_ohne_sich_zu_stoeren() {
            let mut bild = vec![0u8; 1];

            assert!(bit_setzen(&mut bild, 0, 3, true));
            assert!(bit_setzen(&mut bild, 0, 7, true));
            assert_eq!(bild[0], 0b1000_1000);

            assert!(bit_setzen(&mut bild, 0, 3, false));
            assert_eq!(bild[0], 0b1000_0000);
            assert_eq!(bit_lesen(&bild, 0, 7), Some(true));
        }

        /// Das zweite Byte einer EL1809: Kanal 9 liegt dort auf Bit 0.
        #[test]
        fn zweites_byte_ist_unabhaengig_vom_ersten() {
            let mut bild = vec![0u8; 2];

            assert!(bit_setzen(&mut bild, 1, 0, true));
            assert_eq!(bild, vec![0b0000_0000, 0b0000_0001]);
        }

        #[test]
        fn ausserhalb_des_abbilds_wird_abgewiesen() {
            let mut bild = vec![0u8; 1];

            assert!(!bit_setzen(&mut bild, 5, 0, true));
            assert_eq!(bit_lesen(&bild, 5, 0), None);
        }
    }

    /// Die Zuordnung Klemme + Position → Bit im flachen Abbild, so wie
    /// `scannen` sie aufbaut — nur ohne Bus.
    mod zuordnung_der_klemmen {
        use super::*;

        use ha_klemmen::beckhoff::{el1809::EL1809, el2008::EL2008};
        use ha_klemmen::Klemmentreiber;

        /// Strang: EK1100 (0 Byte), EL1809 (2 Byte ein), EL2008 (1 Byte aus).
        /// Der Koppler belegt nichts, verschiebt also keine Versaetze.
        #[test]
        fn koppler_verschiebt_keine_versaetze() {
            let mut eingang_gesamt = 0;
            let mut ausgang_gesamt = 0;

            // EK1100 an Position 1: null Byte.
            eingang_gesamt += 0;
            ausgang_gesamt += 0;

            // EL1809 an Position 2.
            let el1809_eingang = eingang_gesamt;
            eingang_gesamt += EL1809.eingangsbytes();

            // EL2008 an Position 3.
            let el2008_ausgang = ausgang_gesamt;
            ausgang_gesamt += EL2008.ausgangsbytes();

            assert_eq!((el1809_eingang, eingang_gesamt), (0, 2));
            assert_eq!((el2008_ausgang, ausgang_gesamt), (0, 1));
        }

        /// Zwei EL1809 hintereinander: die zweite faengt bei Byte 2 an, ihr
        /// Kanal 9 landet damit auf Byte 3 Bit 0.
        #[test]
        fn zweite_gleiche_klemme_liegt_dahinter() {
            let erste = 0;
            let zweite = erste + EL1809.eingangsbytes();

            let kanal9 = EL1809.kanaele()[8];
            assert_eq!(kanal9.nummer, 9);

            assert_eq!(erste + kanal9.byte, 1);
            assert_eq!(zweite + kanal9.byte, 3);

            let mut bild = vec![0u8; 4];
            assert!(bit_setzen(
                &mut bild,
                zweite + kanal9.byte,
                kanal9.bit,
                true
            ));
            assert_eq!(bild, vec![0, 0, 0, 0b0000_0001]);
        }

        /// Kanal 8 der EL2008 an Position 3 setzt Bit 7 im ersten
        /// Ausgangsbyte — und sonst nichts.
        #[test]
        fn ausgangskanal_trifft_sein_bit() {
            let versatz = 0;
            let kanal8 = EL2008.kanaele()[7];
            let mut bild = vec![0u8; 1];

            assert!(bit_setzen(
                &mut bild,
                versatz + kanal8.byte,
                kanal8.bit,
                true
            ));
            assert_eq!(bild, vec![0b1000_0000]);
        }
    }

    mod adressen {
        use super::*;

        #[test]
        fn adresse_nennt_position_und_kanal() {
            let adresse = adresse_bauen(&QuellenId::neu("ethercat"), 3, 5);

            assert_eq!(adresse.text(), "ethercat.p3.k5");
        }

        /// Dieselbe Klemme an derselben Position ergibt dieselbe Adresse —
        /// darauf beruht, dass eine gespeicherte Konfiguration nach einem
        /// Neustart noch passt.
        #[test]
        fn adresse_ist_wiederholbar() {
            let quelle = QuellenId::neu("ethercat");

            assert_eq!(adresse_bauen(&quelle, 7, 2), adresse_bauen(&quelle, 7, 2));
            assert_ne!(adresse_bauen(&quelle, 7, 2), adresse_bauen(&quelle, 8, 2));
        }
    }

    mod vorabpruefung {
        use super::*;

        #[test]
        fn erfundene_schnittstelle_wird_erkannt_und_nennt_die_vorhandenen() {
            let fehler = schnittstelle_pruefen("gibtesnicht0");

            match fehler {
                Err(QuellenFehler::SchnittstelleFehlt(text)) => {
                    assert!(text.contains("gibtesnicht0"));
                    assert!(text.contains("Vorhanden:"), "Text war: {text}");
                }
                sonst => panic!("erwartet wurde SchnittstelleFehlt, kam: {sonst:?}"),
            }
        }

        /// `lo` gibt es auf jedem Linux.
        #[test]
        fn vorhandene_schnittstelle_geht_durch() {
            assert_eq!(schnittstelle_pruefen("lo"), Ok(()));
        }

        #[test]
        fn socket_fehler_mit_permission_wird_als_rechteproblem_gedeutet() {
            let fehler = socket_fehler_deuten("eth0", "Permission denied (os error 13)");

            match fehler {
                QuellenFehler::RechteFehlen(text) => {
                    assert!(text.contains("CAP_NET_RAW"), "Text war: {text}");
                }
                sonst => panic!("erwartet wurde RechteFehlen, kam: {sonst:?}"),
            }
        }

        #[test]
        fn anderer_socket_fehler_bleibt_was_er_ist() {
            let fehler = socket_fehler_deuten("eth0", "No such device");

            assert!(matches!(fehler, QuellenFehler::Zyklus(_)));
        }
    }
}
