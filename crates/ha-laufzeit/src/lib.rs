//! Echtzeit-Welt: der getaktete Buszyklus.
//!
//! Eigenes Crate, damit der Zyklus ohne Hardware und ohne `ha-dienst` testbar
//! ist — `ha-dienst` verdrahtet nur, hier liegt das Verhalten. Der Zyklus kennt
//! ausschliesslich `dyn Quelle` und nie einen konkreten Adapter; im Test tritt
//! eine beliebige Attrappe an die Stelle des Busses.
//!
//! Der Zyklus darf **niemals** blockieren: kein Warten auf HTTP, keine
//! Datenbank, keine Datei, kein Logging im Takt. Faellt er laenger als etwa
//! 100 ms aus, schalten die Klemmen per Watchdog im ganzen Haus ab.

use std::error::Error;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use ha_kern::befehl::Empfaenger;
use ha_kern::quelle::{Quelle, QuellenFehler};
use ha_kern::zuordnung::Zuordnung;
use ha_kern::zustandsabbild::Zustandsabbild;
use ha_sicherheit::{Sicherheitsfehler, Sicherheitsschicht};

/// Ein Buszyklus mit allem, was er dafuer besitzt.
///
/// Der Zyklus haelt das Original des Zustandsabbilds. Nach aussen gibt er es
/// nur lesend heraus.
pub struct Zyklus {
    quelle: Box<dyn Quelle>,
    sicherheit: Sicherheitsschicht,
    abbild: Zustandsabbild,
    befehle: Empfaenger,
    zuordnung: Zuordnung,
    takte: u64,
    verspaetete_takte: u64,
}

impl Zyklus {
    pub fn neu(
        quelle: Box<dyn Quelle>,
        sicherheit: Sicherheitsschicht,
        abbild: Zustandsabbild,
        befehle: Empfaenger,
        zuordnung: Zuordnung,
    ) -> Self {
        Self {
            quelle,
            sicherheit,
            abbild,
            befehle,
            zuordnung,
            takte: 0,
            verspaetete_takte: 0,
        }
    }

    /// Ein einzelner Takt, immer in dieser Reihenfolge:
    ///
    /// 1. alle wartenden Befehle durch die Sicherheitsschicht in den Sollzustand
    /// 2. jeden Ausgang mit seinem Sollwert zur Quelle schreiben
    /// 3. Prozessabbild mit der Quelle tauschen
    /// 4. gemeldete Werte durch die Sicherheitsschicht ins Zustandsabbild
    ///
    /// Blockiert nicht. Ist die Befehlsqueue leer, laeuft der Takt trotzdem
    /// vollstaendig durch — Schritt 2 haelt die Ausgaenge bedient, worauf der
    /// Klemmen-Watchdog und das Notlicht-Ruhestromprinzip angewiesen sind.
    ///
    /// Schritt 2 schreibt in jedem Takt **alle** Ausgaenge, nicht nur die
    /// geaenderten. Das kostet ein paar Zuweisungen und spart die
    /// Fehlerquelle, die eine Aenderungsverfolgung mit sich braechte: ein
    /// verpasster Vermerk waere ein Ausgang, der stillschweigend im falschen
    /// Zustand bleibt.
    pub fn schritt(&mut self) -> Result<(), LaufzeitFehler> {
        while let Some(befehl) = self.befehle.abholen() {
            self.sicherheit.anwenden(befehl)?;
        }

        for (id, eintrag) in self.zuordnung.ausgaenge() {
            self.quelle
                .schreiben(&eintrag.adresse, self.sicherheit.sollwert(id))?;
        }

        self.quelle.zyklus()?;

        for (id, eintrag) in self.zuordnung.alle() {
            if let Some(wert) = self.quelle.lesen(&eintrag.adresse) {
                self.sicherheit.rueckmeldung(&mut self.abbild, id, wert);
            }
        }

        self.takte = self.takte.saturating_add(1);
        Ok(())
    }

    /// Laeuft im festen Takt, solange `weiterlaufen` gesetzt ist.
    ///
    /// Der naechste Termin wird fortgeschrieben, nicht nach getaner Arbeit neu
    /// gemessen: sonst waere die Taktzeit `takt` **plus** Arbeitszeit und
    /// wanderte mit der Last. Dauert ein Schritt laenger als der Takt, wird der
    /// verlorene Takt gezaehlt und auf die Gegenwart aufgesetzt, statt
    /// aufzuholen — nachgeholte Takte im Eiltempo helfen niemandem.
    ///
    /// Bricht beim ersten Fehler ab — der Aufrufer entscheidet, ob das Haus in
    /// den Watchdog laufen soll oder ob neu verbunden wird.
    ///
    /// # Bekannte Luecke: Rahmenverlust
    ///
    /// Dass **jeder** Fehler sofort abbricht, ist fuer den Dauerbetrieb zu
    /// scharf. Ein einzelner verlorener EtherCAT-Rahmen ist auf einem realen
    /// Bus ein normales Ereignis und darf nicht das ganze Haus dunkel machen.
    /// Was fehlt — Toleranz, definiertes Verhalten beim Aufgeben, Tests —
    /// steht in `docs/phasen.md`, Abschnitt "Bekannte Luecken". Eigener
    /// Auftrag, faellig vor der ersten echten Inbetriebnahme.
    pub fn laufen(
        &mut self,
        takt: Duration,
        weiterlaufen: &AtomicBool,
    ) -> Result<(), LaufzeitFehler> {
        let mut naechster = Instant::now();

        while weiterlaufen.load(Ordering::Relaxed) {
            // Hier bricht die Schleife beim ersten Fehler ab. Fuer einen
            // verlorenen Rahmen ist das die falsche Antwort — siehe die
            // bekannte Luecke oben und in docs/phasen.md.
            self.schritt()?;

            naechster += takt;
            match naechster.checked_duration_since(Instant::now()) {
                Some(rest) => thread::sleep(rest),
                None => {
                    self.verspaetete_takte = self.verspaetete_takte.saturating_add(1);
                    naechster = Instant::now();
                }
            }
        }

        Ok(())
    }

    /// Lesender Blick auf das Zustandsabbild.
    pub fn abbild(&self) -> &Zustandsabbild {
        &self.abbild
    }

    /// Lesender Blick auf die Zuordnung — die Diagnose braucht beides
    /// zusammen, um Datenpunkte anzuzeigen.
    pub fn zuordnung(&self) -> &Zuordnung {
        &self.zuordnung
    }

    /// Gelaufene Takte seit dem Start.
    pub fn takte(&self) -> u64 {
        self.takte
    }

    /// Takte, die ihren Termin verpasst haben. Bleibt der Wert nicht bei
    /// nahezu null, ist die Anlage in Watchdog-Gefahr.
    pub fn verspaetete_takte(&self) -> u64 {
        self.verspaetete_takte
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaufzeitFehler {
    Quelle(QuellenFehler),
    Sicherheit(Sicherheitsfehler),
}

impl fmt::Display for LaufzeitFehler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Quelle(fehler) => write!(f, "{fehler}"),
            Self::Sicherheit(fehler) => write!(f, "{fehler}"),
        }
    }
}

impl Error for LaufzeitFehler {}

impl From<QuellenFehler> for LaufzeitFehler {
    fn from(fehler: QuellenFehler) -> Self {
        Self::Quelle(fehler)
    }
}

impl From<Sicherheitsfehler> for LaufzeitFehler {
    fn from(fehler: Sicherheitsfehler) -> Self {
        Self::Sicherheit(fehler)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::BTreeMap;

    use ha_kern::befehl::{befehlsqueue, Absender, Befehl};
    use ha_kern::datenpunkt::{DatenpunktId, Kanaladresse, Leserichtung, QuellenId, Wert};
    use ha_kern::quelle::{Kanalfund, Klemmenangabe, Quellenzustand};
    use ha_kern::zuordnung::{Eintrag, Zuordnung};
    use ha_kern::zustandsabbild::kern_starten;

    const AUSGANG: &str = "test.a1";
    const ANDERER_AUSGANG: &str = "test.a2";
    const EINGANG: &str = "test.e1";

    /// Attrappe an der Stelle des Busses — zeigt, dass der Zyklus ohne
    /// Hardware und ohne `ha-quellen` testbar ist. Sie merkt sich, was
    /// geschrieben wurde, und meldet es zurueck.
    #[derive(Default)]
    struct AttrappenQuelle {
        zyklen: u64,
        geschrieben: BTreeMap<Kanaladresse, Wert>,
        eingaenge: BTreeMap<Kanaladresse, Wert>,
    }

    impl Quelle for AttrappenQuelle {
        fn kennung(&self) -> QuellenId {
            QuellenId::neu("test")
        }

        fn zustand(&self) -> Quellenzustand {
            Quellenzustand::Bereit
        }

        fn scannen(&mut self) -> Result<Vec<Kanalfund>, QuellenFehler> {
            Ok(vec![Kanalfund {
                adresse: Kanaladresse::neu(AUSGANG),
                richtung: Leserichtung::Ausgang,
                klemme: Klemmenangabe {
                    position: 1,
                    hersteller: String::from("Test"),
                    typ: String::from("T1"),
                    revision: 0,
                },
                kanal: 0,
            }])
        }

        fn schreiben(&mut self, kanal: &Kanaladresse, wert: Wert) -> Result<(), QuellenFehler> {
            self.geschrieben.insert(kanal.clone(), wert);
            Ok(())
        }

        fn lesen(&self, kanal: &Kanaladresse) -> Option<Wert> {
            self.geschrieben
                .get(kanal)
                .or_else(|| self.eingaenge.get(kanal))
                .copied()
        }

        fn zyklus(&mut self) -> Result<(), QuellenFehler> {
            self.zyklen = self.zyklen.saturating_add(1);
            Ok(())
        }
    }

    fn zuordnung_bauen() -> Zuordnung {
        let mut zuordnung = Zuordnung::leer();
        let quelle = QuellenId::neu("test");

        for (adresse, richtung) in [
            (AUSGANG, Leserichtung::Ausgang),
            (ANDERER_AUSGANG, Leserichtung::Ausgang),
            (EINGANG, Leserichtung::Eingang),
        ] {
            zuordnung.aufnehmen(
                DatenpunktId::neu(adresse),
                Eintrag {
                    quelle: quelle.clone(),
                    adresse: Kanaladresse::neu(adresse),
                    richtung,
                },
            );
        }

        zuordnung
    }

    fn zyklus_bauen() -> (Zyklus, Absender) {
        let (abbild, recht) = kern_starten();
        let (absender, empfaenger) = befehlsqueue();
        let zyklus = Zyklus::neu(
            Box::<AttrappenQuelle>::default(),
            Sicherheitsschicht::neu(recht),
            abbild,
            empfaenger,
            zuordnung_bauen(),
        );
        (zyklus, absender)
    }

    #[test]
    fn befehl_erreicht_genau_den_zugeordneten_ausgang() {
        let (mut zyklus, absender) = zyklus_bauen();
        let id = DatenpunktId::neu(AUSGANG);

        assert_eq!(
            absender.senden(Befehl::Schalten {
                datenpunkt: id.clone(),
                wert: Wert::Digital(true),
            }),
            Ok(())
        );
        assert_eq!(zyklus.schritt(), Ok(()));

        assert_eq!(zyklus.abbild().lesen(&id), Some(Wert::Digital(true)));
        // Der Nachbarausgang bleibt aus — der Befehl geht nicht daneben.
        assert_eq!(
            zyklus.abbild().lesen(&DatenpunktId::neu(ANDERER_AUSGANG)),
            Some(Wert::Digital(false))
        );
    }

    #[test]
    fn eingang_erscheint_im_zustandsabbild() {
        let (abbild, recht) = kern_starten();
        let (_absender, empfaenger) = befehlsqueue();
        let mut quelle = AttrappenQuelle::default();
        quelle
            .eingaenge
            .insert(Kanaladresse::neu(EINGANG), Wert::Digital(true));

        let mut zyklus = Zyklus::neu(
            Box::new(quelle),
            Sicherheitsschicht::neu(recht),
            abbild,
            empfaenger,
            zuordnung_bauen(),
        );

        let id = DatenpunktId::neu(EINGANG);
        assert_eq!(zyklus.abbild().lesen(&id), None);

        assert_eq!(zyklus.schritt(), Ok(()));
        assert_eq!(zyklus.abbild().lesen(&id), Some(Wert::Digital(true)));
    }

    /// Sicherheitsregel 4: ein Ausgang, den niemand befohlen hat, wird aktiv
    /// nach aus getrieben — nicht bloss in Ruhe gelassen.
    #[test]
    fn ausgaenge_starten_aus() {
        let (mut zyklus, _absender) = zyklus_bauen();

        assert_eq!(zyklus.schritt(), Ok(()));
        assert_eq!(
            zyklus.abbild().lesen(&DatenpunktId::neu(AUSGANG)),
            Some(Wert::Digital(false))
        );
    }

    #[test]
    fn leere_queue_blockiert_den_takt_nicht() {
        let (mut zyklus, _absender) = zyklus_bauen();
        let begonnen = Instant::now();

        for _ in 0..1000 {
            assert_eq!(zyklus.schritt(), Ok(()));
        }

        // Ohne Wartepunkt sind tausend Takte eine Sache von Millisekunden. Die
        // Schranke ist grosszuegig — sie faengt Blockade, nicht Langsamkeit.
        assert!(
            begonnen.elapsed() < Duration::from_millis(500),
            "1000 leere Takte dauerten {:?} — irgendwo wird gewartet",
            begonnen.elapsed()
        );
        assert_eq!(zyklus.takte(), 1000);
    }

    /// Auch ohne Absender laeuft der Takt weiter: eine abgestuerzte Bedien-Welt
    /// darf den Bus nicht anhalten.
    #[test]
    fn takt_laeuft_ohne_absender_weiter() {
        let (mut zyklus, absender) = zyklus_bauen();
        drop(absender);

        assert_eq!(zyklus.schritt(), Ok(()));
        assert_eq!(zyklus.takte(), 1);
    }

    #[test]
    fn laufen_endet_wenn_das_signal_faellt() {
        let (mut zyklus, _absender) = zyklus_bauen();
        let weiterlaufen = AtomicBool::new(false);

        assert_eq!(
            zyklus.laufen(Duration::from_millis(5), &weiterlaufen),
            Ok(())
        );
    }
}
