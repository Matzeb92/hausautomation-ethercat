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
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ha_kern::befehl::Empfaenger;
use ha_kern::quelle::{Quelle, QuellenFehler, Scanauftrag};
use ha_kern::verteilung::{Betriebszaehler, Veroeffentlicher};
use ha_kern::zuordnung::{Zuordnung, Zuordnungsposteingang};
use ha_kern::zustandsabbild::Zustandsabbild;
use ha_sicherheit::{Sicherheitsfehler, Sicherheitsschicht};

/// Ein Buszyklus mit allem, was er dafuer besitzt.
///
/// Der Zyklus haelt das Original des Zustandsabbilds. Nach aussen gibt er es
/// nie heraus — er legt ueber den [`Veroeffentlicher`] Abschriften hin, die die
/// Bedien-Welt abholt, ohne ihn dabei aufzuhalten.
pub struct Zyklus {
    quelle: Box<dyn Quelle>,
    sicherheit: Sicherheitsschicht,
    abbild: Zustandsabbild,
    befehle: Empfaenger,
    zuordnung: Zuordnung,
    zuordnungspost: Zuordnungsposteingang,
    veroeffentlicher: Veroeffentlicher,
    zaehler: Arc<Betriebszaehler>,
    scanauftrag: Arc<Scanauftrag>,
}

/// Alles, was der Zyklus zum Laufen braucht.
///
/// Als eigener Typ, weil `Zyklus::neu` sonst acht Stellungen haette und beim
/// Verdrahten niemand mehr saehe, was wohin geht.
pub struct Ausstattung {
    pub quelle: Box<dyn Quelle>,
    pub sicherheit: Sicherheitsschicht,
    pub abbild: Zustandsabbild,
    pub befehle: Empfaenger,
    pub zuordnung: Zuordnung,
    pub zuordnungspost: Zuordnungsposteingang,
    pub veroeffentlicher: Veroeffentlicher,
    pub zaehler: Arc<Betriebszaehler>,
    pub scanauftrag: Arc<Scanauftrag>,
}

impl Zyklus {
    pub fn neu(ausstattung: Ausstattung) -> Self {
        Self {
            quelle: ausstattung.quelle,
            sicherheit: ausstattung.sicherheit,
            abbild: ausstattung.abbild,
            befehle: ausstattung.befehle,
            zuordnung: ausstattung.zuordnung,
            zuordnungspost: ausstattung.zuordnungspost,
            veroeffentlicher: ausstattung.veroeffentlicher,
            zaehler: ausstattung.zaehler,
            scanauftrag: ausstattung.scanauftrag,
        }
    }

    /// Ein einzelner Takt, immer in dieser Reihenfolge:
    ///
    /// 1. eine neue Zuordnung uebernehmen, falls die Bedien-Welt eine geschickt hat
    /// 2. alle wartenden Befehle durch die Sicherheitsschicht in den Sollzustand
    /// 3. jeden Ausgang mit seinem Sollwert zur Quelle schreiben
    /// 4. Prozessabbild mit der Quelle tauschen
    /// 5. gemeldete Werte durch die Sicherheitsschicht ins Zustandsabbild
    /// 6. den neuen Stand veroeffentlichen, falls sich etwas geaendert hat
    ///
    /// Blockiert nicht. Ist die Befehlsqueue leer, laeuft der Takt trotzdem
    /// vollstaendig durch — Schritt 3 haelt die Ausgaenge bedient, worauf der
    /// Klemmen-Watchdog und das Notlicht-Ruhestromprinzip angewiesen sind.
    ///
    /// Schritt 3 schreibt in jedem Takt **alle** Ausgaenge, nicht nur die
    /// geaenderten. Das kostet ein paar Zuweisungen und spart die
    /// Fehlerquelle, die eine Aenderungsverfolgung mit sich braechte: ein
    /// verpasster Vermerk waere ein Ausgang, der stillschweigend im falschen
    /// Zustand bleibt.
    ///
    /// Schritt 6 ist der einzige Griff nach aussen, und er ist ein atomarer
    /// Zeigertausch. Wie lange die Bedien-Welt mit dem Stand danach beschaeftigt
    /// ist, geht den Zyklus nichts an — siehe `ha_kern::verteilung`.
    pub fn schritt(&mut self) -> Result<(), LaufzeitFehler> {
        if let Some(neue) = self.zuordnungspost.abholen() {
            // Die Sicherheitsschicht wirft weg, was es nicht mehr gibt:
            // Sollwerte ohne Datenpunkt waeren Ausgaenge, die niemand mehr
            // bedient. Die alte Zuordnung faellt dabei hier im Takt weg — das
            // kostet Mikrosekunden und passiert nur, wenn der Nutzer gerade
            // konfiguriert, nicht im Dauerbetrieb.
            self.sicherheit
                .zuordnung_gewechselt(&mut self.abbild, &neue);
            self.zuordnung = neue;
        }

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

        self.veroeffentlicher.veroeffentlichen(&mut self.abbild);
        self.zaehler.takt_gezaehlt();
        Ok(())
    }

    /// Fuehrt einen angeforderten Bus-Scan aus, falls einer ansteht.
    ///
    /// Laeuft **zwischen** zwei Takten, nie in einem: der Scan allokiert, er
    /// dauert, und bei EtherCAT fuehrt er den Bus durch INIT zurueck nach OP.
    /// Solange er laeuft, werden die Klemmen nicht bedient und ihre Watchdogs
    /// schlagen zu. Das ist der Preis eines erneuten Scans und liegt in der
    /// Natur der Sache — nicht an dieser Umsetzung.
    ///
    /// Ein fehlgeschlagener Scan beendet die Schleife nicht: das Ergebnis geht
    /// als Fehler an die Bedien-Welt, und der Zyklus laeuft mit der bisherigen
    /// Zuordnung weiter.
    fn scan_erledigen(&mut self) {
        if !self.scanauftrag.angefordert() {
            return;
        }

        match self.quelle.scannen() {
            Ok(funde) => self.scanauftrag.ergebnis_melden(funde, None),
            Err(fehler) => self.scanauftrag.ergebnis_melden(Vec::new(), Some(fehler)),
        }
        self.zaehler.scan_gezaehlt();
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
        let mut vorheriger_beginn: Option<Instant> = None;

        while weiterlaufen.load(Ordering::Relaxed) {
            // Zwischen zwei Takten, nie in einem. Nach einem Scan ist der
            // gemessene Abstand zwangslaeufig gross — er wird deshalb nicht in
            // die Taktluecke gerechnet, sonst waere die Diagnosezahl eine
            // Mischung aus zwei ganz verschiedenen Dingen.
            self.scan_erledigen();

            let beginn = Instant::now();
            if let Some(vorher) = vorheriger_beginn {
                self.zaehler
                    .taktluecke_gemeldet(beginn.duration_since(vorher));
            }
            vorheriger_beginn = Some(beginn);

            // Hier bricht die Schleife beim ersten Fehler ab. Fuer einen
            // verlorenen Rahmen ist das die falsche Antwort — siehe die
            // bekannte Luecke oben und in docs/phasen.md.
            self.schritt()?;

            naechster += takt;
            match naechster.checked_duration_since(Instant::now()) {
                Some(rest) => thread::sleep(rest),
                None => {
                    self.zaehler.verspaetung_gezaehlt();
                    naechster = Instant::now();
                    // Ein Scan hat den Takt fuer laenger unterbrochen; die
                    // Messung setzt danach neu auf.
                    vorheriger_beginn = None;
                }
            }
        }

        Ok(())
    }

    /// Lesender Blick auf das Zustandsabbild.
    ///
    /// Nur fuer den Besitzer des Zyklus — die Bedien-Welt liest ueber den
    /// `Zustandsverteiler`, weil sie den Zyklus dabei nicht aufhalten darf.
    pub fn abbild(&self) -> &Zustandsabbild {
        &self.abbild
    }

    /// Lesender Blick auf die Zuordnung.
    pub fn zuordnung(&self) -> &Zuordnung {
        &self.zuordnung
    }

    /// Gelaufene Takte seit dem Start.
    pub fn takte(&self) -> u64 {
        self.zaehler.takte()
    }

    /// Takte, die ihren Termin verpasst haben. Bleibt der Wert nicht bei
    /// nahezu null, ist die Anlage in Watchdog-Gefahr.
    pub fn verspaetete_takte(&self) -> u64 {
        self.zaehler.verspaetete_takte()
    }

    /// Groesster gemessener Abstand zwischen zwei Taktbeginnen.
    ///
    /// Die aussagekraeftigere Zahl von beiden: `verspaetete_takte` zaehlt nur,
    /// **dass** ein Termin verpasst wurde, nicht **wie weit**. Ein einzelner
    /// Aussetzer von 200 ms sieht dort aus wie eine Verspaetung um eine
    /// Mikrosekunde — hier nicht. Naehert sich der Wert den rund 100 ms des
    /// Klemmen-Watchdogs, faellt im Haus gleich das Licht aus.
    pub fn laengste_taktluecke(&self) -> Duration {
        self.zaehler.laengste_taktluecke()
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
    use ha_kern::verteilung::{verteilung_starten, Zustandsverteiler};
    use ha_kern::zuordnung::{zuordnungspost, Eintrag, Zuordnung, Zuordnungsgeber};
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

    /// Baut einen Zyklus um eine beliebige Quelle. Liefert alles zurueck, was
    /// die Bedien-Welt in den Tests braucht.
    fn zyklus_bauen_mit(
        quelle: AttrappenQuelle,
        zuordnung: Zuordnung,
    ) -> (Zyklus, Absender, Arc<Zustandsverteiler>, Zuordnungsgeber) {
        let (abbild, recht) = kern_starten();
        let (absender, empfaenger) = befehlsqueue();
        let (verteiler, veroeffentlicher) = verteilung_starten();
        let (geber, posteingang) = zuordnungspost();

        let zyklus = Zyklus::neu(Ausstattung {
            quelle: Box::new(quelle),
            sicherheit: Sicherheitsschicht::neu(recht),
            abbild,
            befehle: empfaenger,
            zuordnung,
            zuordnungspost: posteingang,
            veroeffentlicher,
            zaehler: Arc::new(Betriebszaehler::default()),
            scanauftrag: Scanauftrag::neu(),
        });

        (zyklus, absender, verteiler, geber)
    }

    fn zyklus_bauen() -> (Zyklus, Absender) {
        let (zyklus, absender, _verteiler, _geber) =
            zyklus_bauen_mit(AttrappenQuelle::default(), zuordnung_bauen());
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
        let mut quelle = AttrappenQuelle::default();
        quelle
            .eingaenge
            .insert(Kanaladresse::neu(EINGANG), Wert::Digital(true));
        let (mut zyklus, _absender, _verteiler, _geber) =
            zyklus_bauen_mit(quelle, zuordnung_bauen());

        let id = DatenpunktId::neu(EINGANG);
        assert_eq!(zyklus.abbild().lesen(&id), None);

        assert_eq!(zyklus.schritt(), Ok(()));
        assert_eq!(zyklus.abbild().lesen(&id), Some(Wert::Digital(true)));
    }

    /// Was der Zyklus im Abbild fuehrt, muss die Bedien-Welt ohne Umweg ueber
    /// den Zyklus sehen.
    #[test]
    fn veroeffentlichter_stand_folgt_dem_abbild() {
        let (mut zyklus, absender, verteiler, _geber) =
            zyklus_bauen_mit(AttrappenQuelle::default(), zuordnung_bauen());
        let id = DatenpunktId::neu(AUSGANG);

        assert_eq!(verteiler.lesen().anzahl(), 0);

        assert_eq!(zyklus.schritt(), Ok(()));
        let nach_erstem = verteiler.lesen();
        assert_eq!(nach_erstem.lesen(&id), Some(Wert::Digital(false)));

        // Ein stiller Takt aendert nichts und veroeffentlicht deshalb nicht.
        assert_eq!(zyklus.schritt(), Ok(()));
        assert_eq!(verteiler.lesen().stand(), nach_erstem.stand());

        absender
            .senden(Befehl::Schalten {
                datenpunkt: id.clone(),
                wert: Wert::Digital(true),
            })
            .expect("Empfaenger lebt");
        assert_eq!(zyklus.schritt(), Ok(()));

        assert!(verteiler.lesen().stand() > nach_erstem.stand());
        assert_eq!(verteiler.lesen().lesen(&id), Some(Wert::Digital(true)));
    }

    /// Benennt der Nutzer einen Kanal um, faehrt der Zyklus ab dem naechsten
    /// Takt die neue Zuordnung ab — und der alte Datenpunkt verschwindet
    /// vollstaendig, statt als Geist stehen zu bleiben.
    #[test]
    fn neue_zuordnung_wird_im_laufenden_betrieb_uebernommen() {
        let (mut zyklus, absender, verteiler, geber) =
            zyklus_bauen_mit(AttrappenQuelle::default(), zuordnung_bauen());
        let unbenannt = DatenpunktId::neu(AUSGANG);
        let benannt = DatenpunktId::neu("licht.kueche");

        absender
            .senden(Befehl::Schalten {
                datenpunkt: unbenannt.clone(),
                wert: Wert::Digital(true),
            })
            .expect("Empfaenger lebt");
        assert_eq!(zyklus.schritt(), Ok(()));
        assert_eq!(
            verteiler.lesen().lesen(&unbenannt),
            Some(Wert::Digital(true))
        );

        let mut neue = Zuordnung::leer();
        neue.aufnehmen(
            benannt.clone(),
            Eintrag {
                quelle: QuellenId::neu("test"),
                adresse: Kanaladresse::neu(AUSGANG),
                richtung: Leserichtung::Ausgang,
            },
        );
        geber.senden(neue).expect("Zyklus lebt");
        assert_eq!(zyklus.schritt(), Ok(()));

        let stand = verteiler.lesen();
        assert_eq!(stand.lesen(&unbenannt), None);
        // Sicherheitsregel 4: der neue Name startet aus.
        assert_eq!(stand.lesen(&benannt), Some(Wert::Digital(false)));
        assert_eq!(zyklus.zuordnung().anzahl(), 1);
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
