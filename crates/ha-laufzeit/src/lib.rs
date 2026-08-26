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

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ha_kern::ablehnung::Ablehnungsschreiber;
use ha_kern::analog::Analoggrenzen;
use ha_kern::befehl::{Absender, Befehl, Empfaenger, Fahrt, Fahrtrichtung, Hoechstdauer};
use ha_kern::datenpunkt::DatenpunktId;
use ha_kern::fahrpaar::Fahrpaare;
use ha_kern::fahrstrecke::{Fahrstrecken, Positionslage, Promille};
use ha_kern::quelle::{Busaufsicht, Quelle, QuellenFehler, Scanauftrag, Scanfund};
use ha_kern::verknuepfung::Verknuepfungen;
use ha_kern::verteilung::{Antriebsstand, Betriebszaehler, Veroeffentlicher};
use ha_kern::zuordnung::{Standposteingang, Zuordnung};
use ha_kern::zustandsabbild::Zustandsabbild;
use ha_sicherheit::{Sicherheitsfehler, Sicherheitsschicht};

/// Wann ein Bus als gestoert gilt und wie oft versucht wird, ihn zurueckzuholen.
///
/// # Warum die Toleranz so niedrig ist
///
/// Fuenf Takte sind bei 5 ms Takt rund 25 Millisekunden. Der Klemmen-Watchdog
/// greift nach etwa 100 ms — die Stoerung ist also erklaert, lange bevor im
/// Haus die Relais abfallen. Ein einzelner verlorener Rahmen ist auf einem
/// realen Bus normal und laeuft durch, gezaehlt wird er trotzdem.
///
/// # Warum der erste Versuch so frueh kommt
///
/// Waehrend der Stoerung ruht der Buskontakt vollstaendig. War der Aussetzer
/// nur ein Schluckauf und der Bus eigentlich in Ordnung, sorgt genau dieses
/// Ruhen dafuer, dass die Watchdogs zuschlagen und im ganzen Haus die
/// Ausgaenge abfallen. Ein zu frueher Versuch kostet ein paar fehlgeschlagene
/// Rahmen, ein zu spaeter das Licht im ganzen Haus. Deshalb 200 ms, und erst
/// danach wachsende Abstaende bis 30 Sekunden — fuer den Fall, dass jemand
/// ueber Stunden am Schaltschrank arbeitet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Busregeln {
    /// Fehlgeschlagene Takte in Folge, die hingenommen werden.
    pub toleranz: u32,
    pub erste_wartezeit: Duration,
    pub laengste_wartezeit: Duration,
}

impl Default for Busregeln {
    fn default() -> Self {
        Self {
            toleranz: 5,
            erste_wartezeit: Duration::from_millis(200),
            laengste_wartezeit: Duration::from_secs(30),
        }
    }
}

/// Wie lange die Meldung zu einem aussichtslosen Fehler noch stehen darf,
/// bevor der Prozess endet.
///
/// Der Bediener soll im Busband **lesen** koennen, warum die Anlage sich
/// gleich neu startet, statt vor einer Seite zu stehen, die ohne ein Wort
/// verschwindet. Eine halbe Sekunde reicht dafuer weit: der Abholtakt der
/// Bedien-Welt liegt bei 20 ms.
///
/// Sie verzoegert nur das Ende eines Prozesses, der ohnehin nichts mehr tun
/// kann — die Klemmen sind zu diesem Zeitpunkt laengst ueber ihren Watchdog
/// abgefallen.
const ABSCHIEDSFRIST: Duration = Duration::from_millis(500);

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
    /// Der eigene Zugang zur Befehlsqueue, fuer die Verknuepfungen.
    ///
    /// Der Zyklus schickt sich damit selbst Befehle: eine Flanke an einem
    /// Eingang wird hier eingelegt und im **naechsten** Takt zusammen mit allem
    /// abgeholt, was vom Panel kam. Das kostet 5 ms und erhaelt dafuer die
    /// Zusage, an der die ganze Schichtung haengt — es gibt genau eine
    /// Einmuendung in die Sicherheitsschicht, und sie ist die Befehlsqueue.
    eigene_befehle: Absender,
    zuordnung: Zuordnung,
    verknuepfungen: Verknuepfungen,
    /// Die gegenlaeufigen Paare, wie der Zyklus selbst sie braucht.
    ///
    /// Die Sicherheitsschicht hat eine eigene Abschrift — sie muss ihr Paar
    /// auch dann kennen, wenn hier nie jemand nachschlaegt. Hier steht sie
    /// fuer den einen Weg, der die Nummer eines Paares braucht, bevor die
    /// Sicherheitsschicht ueberhaupt gefragt wird: das Aufloesen einer
    /// Zielposition.
    fahrpaare: Fahrpaare,
    /// Wo die Antriebe stehen — geschaetzt aus bestromter Zeit.
    ///
    /// Wohnt hier und nicht in der Bedien-Welt, aus denselben zwei Gruenden
    /// wie die Verknuepfungen: der Abholtakt dort ist 20 ms, dieser Takt ist
    /// 5 ms, und die Abschaltgrenze beendet Fahrten, ohne dass es jemand
    /// erfaehrt. Wer nur jeden vierten Takt sieht, zaehlt falsch.
    fahrstrecken: Fahrstrecken,
    /// Wie die Antriebe heissen, in der Reihenfolge der Fahrpaare.
    ///
    /// Reist mit den Staenden zur Bedien-Welt, damit dort niemand einen Antrieb
    /// ueber seinen Listenplatz wiederfinden muss — siehe
    /// `ha_kern::verteilung::Zustandsschnappschuss`. Neu gebaut nur bei einer
    /// Umkonfiguration.
    antriebsnamen: Arc<Vec<DatenpunktId>>,
    /// Der Puffer, mit dem die Antriebsstaende zur Bedien-Welt gehen.
    ///
    /// Ein Feld und keine Ortsvariable: er wird in jedem Takt neu befuellt,
    /// behaelt dabei seine Kapazitaet und allokiert nach dem ersten Mal nicht
    /// mehr. Im Takt wird nicht allokiert.
    antriebsstaende: Vec<Antriebsstand>,
    konfigurationspost: Standposteingang,
    veroeffentlicher: Veroeffentlicher,
    zaehler: Arc<Betriebszaehler>,
    /// Wohin der Grund einer Ablehnung geht.
    ///
    /// Der Zaehler daneben sagt **dass**, dieser Schreiber sagt **warum**.
    /// Beides zusammen, weil eine Zahl ohne Grund am Panel niemandem hilft
    /// und ein Grund ohne Zahl verschweigt, wie oft es schon passiert ist.
    ablehnungen: Ablehnungsschreiber,
    /// Der Datenpunkt des Befehls, der gerade geprueft wird.
    ///
    /// Ein Feld und keine Ortsvariable, aus demselben Grund wie
    /// `antriebsstaende`: er wird vor jedem Befehl neu befuellt, behaelt dabei
    /// seine Kapazitaet und allokiert nach dem ersten Mal nicht mehr.
    ///
    /// Gebraucht wird er, weil `Sicherheitsschicht::anwenden` den Befehl
    /// **verbraucht**: nach der Ablehnung gibt es ihn nicht mehr, und wem sie
    /// galt, waere ohne diese Abschrift nicht mehr zu sagen.
    gepruefter_datenpunkt: String,
    scanauftrag: Arc<Scanauftrag>,
    aufsicht: Arc<Busaufsicht>,
    regeln: Busregeln,
    /// Wann der naechste Wiederherstellungsversuch faellig ist. `None` heisst:
    /// keiner geplant, weil der Bus laeuft.
    naechster_versuch: Option<Instant>,
    wartezeit: Duration,
}

/// Alles, was der Zyklus zum Laufen braucht.
///
/// Als eigener Typ, weil `Zyklus::neu` sonst zehn Stellungen haette und beim
/// Verdrahten niemand mehr saehe, was wohin geht.
pub struct Ausstattung {
    pub quelle: Box<dyn Quelle>,
    pub sicherheit: Sicherheitsschicht,
    pub abbild: Zustandsabbild,
    pub befehle: Empfaenger,
    pub eigene_befehle: Absender,
    pub zuordnung: Zuordnung,
    pub verknuepfungen: Verknuepfungen,
    /// Die gegenlaeufigen Paare, wie sie beim Start in der Datenbank stehen.
    ///
    /// Als Pflichtfeld und nicht ueber die Konfigurationspost nachgereicht:
    /// sonst haette die Sicherheitsschicht nach jedem Neustart **keine**
    /// Verriegelung, bis der Nutzer zufaellig etwas an der Konfiguration
    /// aendert. Wer einen Zyklus baut, muss sie hinstellen.
    pub fahrpaare: Fahrpaare,
    /// Die Bereiche der Analogausgaenge, wie sie beim Start in der Datenbank
    /// stehen.
    ///
    /// Pflichtfeld aus demselben Grund wie [`Ausstattung::fahrpaare`]:
    /// Sicherheitsregel 5 muss ab dem ersten Takt gelten. Ohne sie kaeme ein
    /// Analogausgang nach jedem Neustart in einen Zustand, in dem er zwar
    /// keinen Wert annimmt — aber auch nicht als Analogausgang bekannt waere,
    /// und dann liefe ein Schaltbefehl auf ihn.
    pub grenzen: Analoggrenzen,
    /// Wo die Antriebe beim letzten Lauf standen, je Auf-Datenpunkt — und wo
    /// nicht, warum nicht.
    ///
    /// **Das Urteil der Bedien-Welt, nicht der Inhalt der Datenbank.** Sie
    /// weiss, ob sich das Geraet von Hand verstellen laesst, ob eine Fahrdauer
    /// gemessen ist und wie gross der Zuschlag auf einen Satz aus laufender
    /// Fahrt ausfaellt; hier kommt nur das Ergebnis an — siehe
    /// [`Fahrstrecken::beim_start`] und `ha_api::startlagen_lesen`.
    ///
    /// Gilt **einmal beim Start**. Eine Umkonfiguration im Betrieb geht
    /// weiterhin durch `Fahrstrecken::gewechselt`, eine Busstoerung durch
    /// `bus_gestoert`; beide laden nichts nach.
    pub startlagen: BTreeMap<DatenpunktId, Positionslage>,
    pub konfigurationspost: Standposteingang,
    pub veroeffentlicher: Veroeffentlicher,
    pub zaehler: Arc<Betriebszaehler>,
    /// Wohin der Grund einer Ablehnung geht. Siehe `ha_kern::ablehnung`.
    pub ablehnungen: Ablehnungsschreiber,
    pub scanauftrag: Arc<Scanauftrag>,
    pub aufsicht: Arc<Busaufsicht>,
    pub regeln: Busregeln,
}

impl Zyklus {
    pub fn neu(ausstattung: Ausstattung) -> Self {
        let mut sicherheit = ausstattung.sicherheit;
        // Die Verriegelung gilt ab dem **ersten** Takt, nicht erst ab der
        // ersten Umkonfiguration. Sicherheitsregel 4 sagt ohnehin, dass alle
        // Ausgaenge aus starten — das Anhalten in `fahrpaare_gewechselt` ist
        // hier also folgenlos und trotzdem derselbe Weg.
        let fahrpaare = ausstattung.fahrpaare;
        let fahrstrecken = Fahrstrecken::beim_start(&fahrpaare, &ausstattung.startlagen);
        let antriebsnamen = antriebsnamen_bauen(&fahrpaare);
        sicherheit.fahrpaare_gewechselt(fahrpaare.clone(), Instant::now());
        sicherheit.grenzen_gewechselt(ausstattung.grenzen);

        Self {
            quelle: ausstattung.quelle,
            sicherheit,
            abbild: ausstattung.abbild,
            befehle: ausstattung.befehle,
            eigene_befehle: ausstattung.eigene_befehle,
            zuordnung: ausstattung.zuordnung,
            verknuepfungen: ausstattung.verknuepfungen,
            fahrpaare,
            fahrstrecken,
            antriebsnamen,
            antriebsstaende: Vec::new(),
            konfigurationspost: ausstattung.konfigurationspost,
            veroeffentlicher: ausstattung.veroeffentlicher,
            zaehler: ausstattung.zaehler,
            ablehnungen: ausstattung.ablehnungen,
            gepruefter_datenpunkt: String::new(),
            scanauftrag: ausstattung.scanauftrag,
            aufsicht: ausstattung.aufsicht,
            wartezeit: ausstattung.regeln.erste_wartezeit,
            regeln: ausstattung.regeln,
            naechster_versuch: None,
        }
    }

    /// Ein einzelner Takt, immer in dieser Reihenfolge:
    ///
    /// 1. einen neuen Konfigurationsstand uebernehmen, falls die Bedien-Welt
    ///    einen geschickt hat
    /// 2. alle wartenden Befehle durch die Sicherheitsschicht in den Sollzustand
    /// 3. jeden Ausgang mit seinem Sollwert zur Quelle schreiben
    /// 4. Prozessabbild mit der Quelle tauschen
    /// 5. gemeldete Werte durch die Sicherheitsschicht ins Zustandsabbild
    /// 6. die Verknuepfungen auswerten und ihre Befehle in die Queue legen
    /// 7. den neuen Stand veroeffentlichen, falls sich etwas geaendert hat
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
    /// Schritt 6 ist der Grund, warum der Lichtschalter an der Wand auch dann
    /// geht, wenn der Webserver haengt: er braucht die Bedien-Welt nicht. Was
    /// dabei entsteht, ist ein ganz gewoehnlicher [`Befehl`](ha_kern::befehl::Befehl) in derselben
    /// Queue, die Schritt 2 leert — eine Verknuepfung ist eine Befehlsquelle
    /// und kein zweiter Weg an der Sicherheitsschicht vorbei. Angewandt wird er
    /// deshalb erst im **naechsten** Takt, rund 5 ms spaeter.
    ///
    /// Schritt 7 ist der einzige Griff nach aussen, und er ist ein atomarer
    /// Zeigertausch. Wie lange die Bedien-Welt mit dem Stand danach beschaeftigt
    /// ist, geht den Zyklus nichts an — siehe `ha_kern::verteilung`.
    ///
    /// # Was ein Busfehler **nicht** mehr tut
    ///
    /// Er beendet die Schleife nicht. Ein verlorener Rahmen ist auf einem
    /// realen Bus ein normales Ereignis; frueher endete daran der ganze
    /// Prozess, und mit ihm fiel im Haus jedes Relais. Fehlgeschlagene Takte
    /// werden gezaehlt, und erst eine Serie erklaert den Bus fuer gestoert
    /// (siehe [`Busregeln`]). Hochgereicht wird nur noch, was kein Busfehler
    /// ist — dafuer gilt weiter: beide Welten gehen gemeinsam.
    pub fn schritt(&mut self) -> Result<(), LaufzeitFehler> {
        self.schritt_um(Instant::now())
    }

    /// Wie [`Zyklus::schritt`], mit der Gegenwart als Argument.
    ///
    /// Die Sicherheitsschicht braucht sie fuer Umschaltpause und
    /// Abschaltgrenze, und sie soll sich nicht selbst bedienen: sonst
    /// liesse sich keine der beiden pruefen, ohne sie abzuwarten. Gemessen wird
    /// deshalb **einmal** je Takt, hier, und derselbe Augenblick geht an
    /// alles, was ihn braucht. Zwei Messungen innerhalb eines Takts waeren
    /// zwei verschiedene Gegenwarten fuer denselben Vorgang.
    pub fn schritt_um(&mut self, jetzt: Instant) -> Result<(), LaufzeitFehler> {
        if let Some(neuer) = self.konfigurationspost.abholen() {
            // Die Sicherheitsschicht wirft weg, was es nicht mehr gibt:
            // Sollwerte ohne Datenpunkt waeren Ausgaenge, die niemand mehr
            // bedient. Die alte Zuordnung faellt dabei hier im Takt weg — das
            // kostet Mikrosekunden und passiert nur, wenn der Nutzer gerade
            // konfiguriert, nicht im Dauerbetrieb.
            self.sicherheit
                .zuordnung_gewechselt(&mut self.abbild, &neuer.zuordnung);
            // Die Paare gehen an die Sicherheitsschicht und nicht an den
            // Zyklus: er hat mit ihnen nichts zu tun, er schreibt Sollwerte.
            // Jede Umkonfiguration haelt dabei jeden Antrieb an — was der
            // Nutzer beim Speichern tat, war Konfigurieren und nicht Bedienen.
            self.sicherheit
                .fahrpaare_gewechselt(neuer.fahrpaare.clone(), jetzt);
            // Die Grenzen ebenso — und ohne dass dabei etwas angehalten wird.
            // Ein Analogausgang haelt einen Pegel; ihn beim Speichern der
            // Konfiguration auf null zu ziehen, hiesse, dass jede Aenderung
            // irgendwo in der Anlage das Licht ausmacht. Ein enger gewordener
            // Bereich wirkt trotzdem sofort: `sollwert` kappt im naechsten
            // Takt.
            self.sicherheit.grenzen_gewechselt(neuer.grenzen.clone());
            // Die Positionen ueberleben eine Umkonfiguration, soweit sie
            // koennen: wer einen Raum umbenennt, soll nicht die Position jedes
            // Rollladens verlieren. Eine geaenderte Fahrdauer verwirft sie
            // trotzdem — sie waere aus der alten Rechnung.
            self.fahrstrecken.gewechselt(&neuer.fahrpaare);
            // Die Namen reisen mit den Staenden zur Bedien-Welt und gelten
            // ab demselben Takt wie die neuen Paare. Gebaut wird hier, weil
            // eine Umkonfiguration ohnehin der teure Augenblick ist — im
            // Takt kostet das Weiterreichen danach nur einen Zaehler.
            self.antriebsnamen = antriebsnamen_bauen(&neuer.fahrpaare);
            self.fahrpaare = neuer.fahrpaare;
            self.zuordnung = neuer.zuordnung;
            // Das Gedaechtnis der Verknuepfungen faengt damit leer an: der
            // erste Wert nach einer Umkonfiguration ist eine Feststellung und
            // keine Flanke. Konfigurieren schaltet nie ein Licht.
            self.verknuepfungen = neuer.verknuepfungen;
        }

        // Befehle werden auch bei gestoertem Bus angenommen. Sie stehen dann im
        // Sollzustand und gelten, sobald der Bus wieder antwortet — wer im
        // Dunkeln auf den Lichtschalter drueckt, hat das gemeint und soll es
        // nicht ein zweites Mal tun muessen.
        while let Some(befehl) = self.befehle.abholen() {
            // Eine Zielposition ist der eine Befehl, der die
            // Sicherheitsschicht nicht erreicht: welche Richtung dorthin
            // fuehrt, ergibt sich erst aus der Position, und die ist
            // Fachlogik. Aufgeloest wird er hier und geht dann als
            // gewoehnlicher Fahrbefehl **durch dieselbe Queue** — wie eine
            // Verknuepfung eine Befehlsquelle ist und kein zweiter Weg.
            if let Befehl::FahrenNach { datenpunkt, ziel } = &befehl {
                self.fahrziel_aufloesen(datenpunkt, *ziel);
                continue;
            }

            // **Ein abgelehnter Befehl beendet den Takt nicht.** Bis Phase 1
            // konnte hier nichts fehlschlagen, und der Fehler ging nach oben —
            // was den Prozess beendet haette. Mit den Fahrregeln ist die
            // Ablehnung ein gewoehnlicher Vorgang: wer einen Rollladenausgang
            // schalten will, bekommt ein Nein, und das Haus laeuft weiter. Ein
            // Bedienfehler darf nicht die Anlage abschalten.
            // Wem der Befehl galt, **vor** dem Anwenden abschreiben: `anwenden`
            // verbraucht ihn, und nach der Ablehnung waere nicht mehr zu sagen,
            // welcher Ausgang gemeint war. Ein `clear` und ein `push_str` in
            // einen Puffer, der seine Kapazitaet behaelt — im Takt wird nichts
            // angelegt.
            self.gepruefter_datenpunkt.clear();
            self.gepruefter_datenpunkt
                .push_str(befehl.datenpunkt().text());

            if let Err(fehler) = self.sicherheit.anwenden(befehl, jetzt) {
                // Zaehlen sagt **dass**, vermerken sagt **warum**. Ohne das
                // Zweite stand am Panel ein Bedienelement still, und niemand
                // erfuhr, woran es lag.
                self.zaehler.befehl_abgelehnt();
                self.ablehnungen
                    .vermerken(fehler.grund(), &self.gepruefter_datenpunkt);
            }
        }

        if self.aufsicht.gestoert() {
            // Kein Buskontakt, solange die Stoerung anliegt: jeder Versuch
            // liefe in die Zeitgrenze des Adapters und fraesse den Takt auf.
            // Die Rueckkehr wird ueber `wiederherstellung_erledigen` bemerkt,
            // nicht ueber einen weiterhin scheiternden Takt. Der Takt selbst
            // laeuft vollstaendig weiter — Befehle oben, Zaehler hier.
            self.antriebsstaende_sammeln();
            self.veroeffentlicher.veroeffentlichen(
                &mut self.abbild,
                &self.antriebsstaende,
                &self.antriebsnamen,
            );
            self.zaehler.takt_gezaehlt();
            return Ok(());
        }

        for (id, eintrag) in self.zuordnung.ausgaenge() {
            // Ein Kanal, den die Quelle nicht kennt, ist ein Zuordnungsfehler
            // und kein Busfehler: `schreiben` fasst nur den lokalen Puffer an.
            // Er darf deshalb weder die Stoerungszaehlung anstossen noch die
            // uebrigen Ausgaenge mitreissen — sonst legte eine einzige falsche
            // Adresse das ganze Haus stumm.
            if let Err(fehler) = self
                .quelle
                .schreiben(&eintrag.adresse, self.sicherheit.sollwert(id, jetzt))
            {
                self.aufsicht.zuordnungsfehler(&fehler);
            }
        }

        match self.quelle.zyklus() {
            Ok(()) => {
                self.aufsicht.takt_gelungen();
                for (id, eintrag) in self.zuordnung.alle() {
                    if let Some(wert) = self.quelle.lesen(&eintrag.adresse) {
                        self.sicherheit.rueckmeldung(&mut self.abbild, id, wert);
                    }
                }

                // Erst jetzt: die Verknuepfungen wollen die frischen
                // Eingangswerte sehen, nicht die vom vorigen Takt.
                //
                // Bewusst **im Ok-Zweig**. Bei einem fehlgeschlagenen Takt
                // wurde nichts eingelesen, und der Stand im Abbild ist der von
                // vor dem Fehlschlag — daraus eine Flanke abzuleiten hiesse,
                // einen Tastendruck zu erfinden, den niemand getan hat.
                let queue = &self.eigene_befehle;
                // Die eine Auskunft, die ein Wandtaster auf einem Antrieb
                // braucht: faehrt der Antrieb gerade? Nur die
                // Sicherheitsschicht weiss es — waehrend der Umschaltpause
                // fliesst kein Strom, und die Abschaltgrenze beendet eine
                // Fahrt, ohne dass es sonst jemand erfaehrt. Gefragt wird nach
                // dem Antrieb und nicht nach dem Taster: ein Druck an der Wand
                // stoppt auch eine Fahrt, die am Panel begonnen hat.
                let fahrpaare = &self.fahrpaare;
                let sicherheit = &self.sicherheit;
                let faehrt = |antrieb: &DatenpunktId| {
                    fahrpaare
                        .nummer(antrieb)
                        .is_some_and(|nummer| sicherheit.bestromt(nummer, jetzt).is_some())
                };
                self.verknuepfungen
                    .auswerten(&self.abbild, jetzt, faehrt, |befehl| {
                        // Ist der Empfaenger fort, gibt es keinen Zyklus mehr,
                        // der den Befehl ausfuehren koennte — dann ist auch
                        // dieser Takt der letzte. Nichts, worauf hier zu
                        // reagieren waere.
                        let _ = queue.senden(befehl);
                    });

                self.positionen_fortschreiben(jetzt);
            }
            Err(fehler) => {
                // Ein aussichtsloser Fehler wird nicht toleriert und nicht
                // gezaehlt: es gibt nichts, worauf zu warten waere.
                if fehler.endgueltig() {
                    return Err(fehler.into());
                }
                // Nichts einlesen: was im Abbild der Quelle steht, ist der
                // Stand von vor dem Fehlschlag. Ihn zu uebernehmen hiesse,
                // einen alten Wert als frischen auszugeben.
                if self.aufsicht.takt_misslungen(&fehler) >= self.regeln.toleranz {
                    self.aufsicht.stoerung_erklaert(&fehler);
                    self.sicherheit.bus_gestoert(&mut self.abbild, jetzt);
                    // Waehrend der Toleranz wurde bestromte Zeit gezaehlt, von
                    // der niemand weiss, ob die Klemmen sie ausgefuehrt haben —
                    // der Watchdog kann laengst abgeschaltet haben. Das ist ein
                    // Zehntel Prozent, und „unbekannt" ist trotzdem ehrlicher:
                    // eine Position, die fast stimmt, sieht aus wie eine, die
                    // stimmt. Die naechste Fahrt in eine Endlage stellt sie her.
                    self.fahrstrecken.bus_gestoert();
                }
            }
        }

        self.antriebsstaende_sammeln();
        self.veroeffentlicher.veroeffentlichen(
            &mut self.abbild,
            &self.antriebsstaende,
            &self.antriebsnamen,
        );
        self.zaehler.takt_gezaehlt();
        Ok(())
    }

    /// Schreibt die Positionsschaetzung um diesen Takt fort und haelt an, was
    /// sein Ziel erreicht hat.
    ///
    /// # Warum die Auskunft aus der Sicherheitsschicht kommt
    ///
    /// Gezaehlt werden muss die **bestromte** Zeit, nicht die befohlene, und
    /// wer gerade wirklich Strom fuehrt, weiss allein die Sicherheitsschicht:
    /// sie haelt Umschaltpause, Abschaltgrenze und Totmannfrist. Gefragt
    /// wird sie nach genau dem, was sie in diesem Takt ohnehin ins
    /// Prozessabbild geschrieben hat — sie bekommt dadurch keine Fachlogik und
    /// die Schaetzung keine Sicherheitsregel.
    ///
    /// # Warum der Halt durch die Queue geht
    ///
    /// Aus demselben Grund wie bei den Verknuepfungen: es gibt genau eine
    /// Einmuendung in die Sicherheitsschicht. Der Haltbefehl wirkt damit erst
    /// im naechsten Takt, also 5 ms spaeter — bei zwanzig Sekunden Fahrdauer
    /// ein Vierzigstel Promille. Das ist billiger als eine zweite Tuer nach
    /// unten.
    fn positionen_fortschreiben(&mut self, jetzt: Instant) {
        // Feldweise ausgeliehen: die Schaetzung wird veraendert, waehrend die
        // Sicherheitsschicht nur gelesen wird. Ueber `self` ginge das nicht.
        let Self {
            fahrstrecken,
            sicherheit,
            fahrpaare,
            eigene_befehle,
            ..
        } = self;

        fahrstrecken.fortschreiben(
            jetzt,
            |nummer| sicherheit.bestromt(nummer, jetzt),
            |nummer| {
                let Some(paar) = fahrpaare.paar(nummer) else {
                    return;
                };
                let _ = eigene_befehle.senden(Befehl::Fahren {
                    datenpunkt: paar.auf.clone(),
                    fahrt: Fahrt::Halt,
                    dauer: Hoechstdauer::Voll,
                });
            },
        );
    }

    /// Fuellt den Puffer, mit dem die Antriebsstaende zur Bedien-Welt gehen.
    ///
    /// Ohne Allokation nach dem ersten Takt: `clear` behaelt die Kapazitaet.
    fn antriebsstaende_sammeln(&mut self) {
        self.antriebsstaende.clear();
        for nummer in 0..self.fahrstrecken.anzahl() {
            self.antriebsstaende.push(Antriebsstand {
                lage: self.fahrstrecken.lage(nummer),
                ziel: self.fahrstrecken.ziel(nummer),
                bestromt_auf: self.fahrstrecken.bestromt(nummer, Fahrtrichtung::Auf),
                bestromt_ab: self.fahrstrecken.bestromt(nummer, Fahrtrichtung::Ab),
                richtung: self.fahrstrecken.richtung(nummer),
            });
        }
    }

    /// Macht aus einer Zielposition eine Richtung — oder verwirft sie.
    ///
    /// Die Ablehnung wird gezaehlt wie jede andere: „die Position ist
    /// unbekannt" ist kein Fehler in der Anlage, sondern eine Auskunft ueber
    /// unser Wissen. Ausgefuehrt wird dann nichts, und das ist richtiger, als
    /// in eine geratene Richtung zu fahren.
    fn fahrziel_aufloesen(&mut self, datenpunkt: &DatenpunktId, ziel: u16) {
        let Some(nummer) = self.fahrpaare.nummer(datenpunkt) else {
            self.zaehler.befehl_abgelehnt();
            self.ablehnungen
                .vermerken("der Datenpunkt gehört zu keinem Antrieb", datenpunkt.text());
            return;
        };

        match self.fahrstrecken.ziel_setzen(nummer, ziel) {
            // Schon da. Der Befehl ist **erfuellt**, nicht gescheitert: es gibt
            // nichts zu fahren, weil der Behang bereits steht, wo er stehen
            // soll. Kein Fahrbefehl, und vor allem kein abgelehnter Befehl —
            // der Zaehler ist eine Stoerungsanzeige, und hier ist nichts
            // gestoert.
            Ok(None) => {}
            Ok(Some(richtung)) => {
                let fahrt = match richtung {
                    Fahrtrichtung::Auf => Fahrt::Auf,
                    Fahrtrichtung::Ab => Fahrt::Ab,
                };
                // Ueber die Queue, nicht direkt in die Sicherheitsschicht:
                // eine Einmuendung, immer dieselbe.
                let _ = self.eigene_befehle.senden(Befehl::Fahren {
                    datenpunkt: datenpunkt.clone(),
                    fahrt,
                    // Begrenzt wird die Fahrt von der Abschaltgrenze; der
                    // Stopp am Ziel kommt aus der Schaetzung. Eine Totmannfrist
                    // waere hier falsch — niemand haelt einen Finger auf einen
                    // Zielbefehl.
                    dauer: Hoechstdauer::Voll,
                });
            }
            Err(fehler) => {
                self.zaehler.befehl_abgelehnt();
                // `Fahrzielfehler` traegt seine Begruendung ebenfalls im
                // Programmtext — nichts zusammenzusetzen, nichts anzulegen.
                self.ablehnungen
                    .vermerken(fehler.grund(), datenpunkt.text());
            }
        }
    }

    /// Holt den Bus zurueck, wenn die Wartezeit abgelaufen ist.
    ///
    /// Laeuft **zwischen** zwei Takten, aus demselben Grund wie der Scan. Die
    /// Gegenwart kommt als Argument herein und wird nicht hier gemessen: so
    /// laesst sich der wachsende Abstand pruefen, ohne ihn abzuwarten.
    ///
    /// # Die Leiter
    ///
    /// **Der erste Versuch ist ein einzelner Buszyklus, kein Scan.** Gelingt
    /// er, ist der Bus zurueck — ohne INIT, ohne OP-Uebergang, ohne dass
    /// irgendwo das Licht ausgeht. Das ist der haeufige Fall: ein Schluckauf
    /// auf der Leitung, die Klemmen stehen unveraendert da.
    ///
    /// Er traegt zugleich die Pruefung aus dem Auftrag mit: ein Zyklus gelingt
    /// nur, wenn der Arbeitszaehler stimmt, also nur, wenn dieselben Geraete an
    /// denselben Positionen antworten. Ist umgebaut worden, scheitert er, und
    /// der Weg fuehrt zwangslaeufig ueber den vollen Scan.
    ///
    /// **Ab dem zweiten Versuch der volle Scan.** Er fuehrt den Strang durch
    /// INIT zurueck nach OP und liefert, was jetzt wirklich am Bus haengt. Die
    /// Funde gehen ueber den Scanauftrag an die Bedien-Welt, die sie gegen die
    /// Konfiguration haelt — derselbe Abgleich wie beim Start. Uebernommen wird
    /// nichts stillschweigend.
    ///
    /// Der Scan ist zugleich der Weg, auf dem eine Quelle **zum ersten Mal**
    /// entsteht: konnte sie beim Start nicht geoeffnet werden, steht die Anlage
    /// von der ersten Sekunde an als gestoert da, und diese Leiter holt sie
    /// herein. Fuer den Zyklus ist das derselbe Vorgang — er weiss nicht, ob
    /// ein Socket neu entsteht oder ein Strang neu gescannt wird.
    ///
    /// Gibt `Err` nur bei einem Fehler zurueck, aus dem keine Wiederherstellung
    /// mehr fuehrt. Alles andere ist ein weiterer Versuch wert und bleibt in
    /// der Busaufsicht stehen.
    fn wiederherstellung_erledigen(&mut self, jetzt: Instant) -> Result<(), LaufzeitFehler> {
        if !self.aufsicht.gestoert() {
            self.naechster_versuch = None;
            self.wartezeit = self.regeln.erste_wartezeit;
            return Ok(());
        }

        let faellig = *self
            .naechster_versuch
            .get_or_insert(jetzt + self.regeln.erste_wartezeit);
        if jetzt < faellig {
            return Ok(());
        }

        let erster = self.aufsicht.stand().versuche == 0;
        let ergebnis = if erster {
            self.quelle.zyklus().map(|()| None)
        } else {
            self.quelle.scannen().map(Some)
        };

        match ergebnis {
            Ok(fund) => {
                if let Some(fund) = fund {
                    // **Vor** `wiederhergestellt`: ab dort schreibt der
                    // naechste Takt wieder Sollwerte auf den Strang, und bis
                    // die Bedien-Welt ihre neue Zuordnung geschickt hat,
                    // vergehen bis zu 250 ms. Was in dieser Zeit auf einen
                    // vertauschten Ausgang liefe, ist hier schon verworfen.
                    self.sicherheit.bus_neu_gescannt(
                        &mut self.abbild,
                        &self.zuordnung,
                        &fund.kanaele,
                    );
                    // Die Bedien-Welt gleicht ab und schickt die Zuordnung
                    // zurueck. Der Zyklus entscheidet nicht, was eine
                    // veraenderte Bestueckung bedeutet — er meldet sie.
                    self.scanauftrag.ergebnis_melden(fund, None);
                    self.zaehler.scan_gezaehlt();
                }
                self.aufsicht.wiederhergestellt();
                self.naechster_versuch = None;
                self.wartezeit = self.regeln.erste_wartezeit;
            }
            Err(fehler) if fehler.endgueltig() => return Err(fehler.into()),
            Err(fehler) => {
                self.aufsicht.versuch_gescheitert(&fehler);
                self.naechster_versuch = Some(jetzt + self.wartezeit);
                self.wartezeit = (self.wartezeit * 2).min(self.regeln.laengste_wartezeit);
            }
        }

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
    /// Zuordnung weiter. Ausgenommen der aussichtslose Fehler — aus dem fuehrt
    /// auch ein weiterer Scan nicht zurueck.
    fn scan_erledigen(&mut self) -> Result<(), LaufzeitFehler> {
        if !self.scanauftrag.angefordert() {
            return Ok(());
        }

        match self.quelle.scannen() {
            Ok(fund) => {
                // Derselbe Grund wie bei der Wiederherstellung: der Nutzer kann
                // waehrend eines Umbaus gescannt haben, und der naechste Takt
                // schreibt sofort wieder.
                self.sicherheit
                    .bus_neu_gescannt(&mut self.abbild, &self.zuordnung, &fund.kanaele);
                self.scanauftrag.ergebnis_melden(fund, None);
            }
            Err(fehler) if fehler.endgueltig() => return Err(fehler.into()),
            Err(fehler) => self
                .scanauftrag
                .ergebnis_melden(Scanfund::default(), Some(fehler)),
        }
        self.zaehler.scan_gezaehlt();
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
    /// **Ein Busfehler beendet die Schleife nicht.** Ein verlorener Rahmen ist
    /// auf einem realen Bus normal; er wird toleriert, gezaehlt und fuehrt
    /// nach einer Serie zur Stoerung mit selbsttaetiger Wiederherstellung.
    /// Abgebrochen wird nur bei einem Fehler, der kein Busfehler ist — dann
    /// gilt weiter, dass beide Welten gemeinsam enden.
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
            if let Err(fehler) = self.scan_erledigen() {
                return Err(self.abschied_nehmen(fehler));
            }

            let beginn = Instant::now();

            // Ebenfalls zwischen zwei Takten: ein Wiederherstellungsversuch
            // dauert. Der erste ist ein einzelner Zyklus und damit kurz, ab dem
            // zweiten steht ein Scan an — beide haben im Takt nichts zu suchen.
            let vorher_gestoert = self.aufsicht.gestoert();
            if let Err(fehler) = self.wiederherstellung_erledigen(beginn) {
                return Err(self.abschied_nehmen(fehler));
            }
            if vorher_gestoert {
                // Waehrend einer Stoerung ist der gemessene Abstand
                // zwangslaeufig gross. Er gehoert nicht in die Taktluecke —
                // sonst mischte die Diagnosezahl zwei ganz verschiedene Dinge.
                vorheriger_beginn = None;
            }

            if let Some(vorher) = vorheriger_beginn {
                self.zaehler
                    .taktluecke_gemeldet(beginn.duration_since(vorher));
            }
            vorheriger_beginn = Some(beginn);

            if let Err(fehler) = self.schritt() {
                return Err(self.abschied_nehmen(fehler));
            }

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

    /// Letzter Dienst vor dem Ende: den Grund dorthin stellen, wo der Bediener
    /// hinsieht, und ihm einen Augenblick lassen, ihn zu lesen.
    ///
    /// Der Prozess endet gleich, und mit ihm die Bedienung. Ohne diesen
    /// Umweg verschwaende die Seite wortlos, und der Bediener saehe nur, dass
    /// nichts mehr geht — dieselbe Ratlosigkeit, gegen die das Busband gebaut
    /// wurde. Ueber die Busaufsicht steht der Grund im Band, die Frist gibt der
    /// Bedien-Welt Zeit, ihn auszuliefern.
    ///
    /// Nur fuer Fehler, aus denen keine Wiederherstellung fuehrt. Alles andere
    /// haelt den Zyklus gar nicht erst an.
    fn abschied_nehmen(&mut self, fehler: LaufzeitFehler) -> LaufzeitFehler {
        let LaufzeitFehler::Quelle(grund) = &fehler else {
            return fehler;
        };
        if !grund.endgueltig() {
            return fehler;
        }

        self.aufsicht.stoerung_erklaert(grund);
        self.sicherheit
            .bus_gestoert(&mut self.abbild, Instant::now());
        self.antriebsstaende_sammeln();
        self.veroeffentlicher.veroeffentlichen(
            &mut self.abbild,
            &self.antriebsstaende,
            &self.antriebsnamen,
        );
        thread::sleep(ABSCHIEDSFRIST);
        fehler
    }

    /// Lesender Blick auf das Zustandsabbild.
    ///
    /// Nur fuer den Besitzer des Zyklus — die Bedien-Welt liest ueber den
    /// `Zustandsverteiler`, weil sie den Zyklus dabei nicht aufhalten darf.
    pub fn abbild(&self) -> &Zustandsabbild {
        &self.abbild
    }

    /// Die geschaetzte Position eines Antriebs — **eine Schaetzung aus
    /// Fahrdauer, keine Messung.**
    ///
    /// Wie [`Zyklus::abbild`] nur fuer den Besitzer des Zyklus; die Bedien-Welt
    /// bekommt sie ueber den `Zustandsverteiler`, damit sie den Takt nicht
    /// aufhaelt.
    pub fn position(&self, nummer: usize) -> Option<Promille> {
        self.fahrstrecken.position(nummer)
    }

    /// Was ein Antrieb je in eine Richtung bestromt wurde — die Zahl, aus der
    /// die Kalibrierung eine Fahrdauer macht.
    ///
    /// **Keine Schaetzung, sondern gezaehlte Zeit**, und sie steigt nur. Die
    /// Bedien-Welt bekommt sie wie die Position ueber den `Zustandsverteiler`.
    pub fn bestromt(&self, nummer: usize, richtung: Fahrtrichtung) -> Duration {
        self.fahrstrecken.bestromt(nummer, richtung)
    }

    /// Lesender Blick auf die Zuordnung.
    pub fn zuordnung(&self) -> &Zuordnung {
        &self.zuordnung
    }

    /// Gilt der Bus gerade als gestoert?
    pub fn bus_gestoert(&self) -> bool {
        self.aufsicht.gestoert()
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

    /// Befehle, die an einer Sicherheitsregel gescheitert sind.
    pub fn abgelehnte_befehle(&self) -> u64 {
        self.zaehler.abgelehnte_befehle()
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

/// Die Namen der Antriebe, in der Reihenfolge der Fahrpaare.
///
/// Benannt wird ein Paar ueber seinen **Auf**-Datenpunkt — dieselbe Festlegung
/// wie beim Fahrbefehl, damit die Bedien-Welt nicht raten muss, welcher der
/// beiden gemeint ist.
fn antriebsnamen_bauen(paare: &Fahrpaare) -> Arc<Vec<DatenpunktId>> {
    Arc::new(paare.alle().map(|paar| paar.auf.clone()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::BTreeMap;

    use ha_kern::ablehnung::ablehnungen_starten;
    use ha_kern::befehl::{befehlsqueue, Befehl};
    use ha_kern::datenpunkt::{DatenpunktId, Kanaladresse, Leserichtung, QuellenId, Wert};
    use ha_kern::quelle::{
        Erkennung, Geraetefund, Kanalart, Kanalfund, Klemmenangabe, Quellenzustand,
    };
    use ha_kern::verknuepfung::{Eingangsart, Verknuepfung};
    use ha_kern::verteilung::{verteilung_starten, Zustandsverteiler};
    use ha_kern::zuordnung::{
        konfigurationspost, Eintrag, Konfigurationsstand, Standgeber, Zuordnung,
    };
    use ha_kern::zustandsabbild::kern_starten;
    use std::sync::atomic::AtomicU32;

    const AUSGANG: &str = "test.a1";
    const ANDERER_AUSGANG: &str = "test.a2";
    const EINGANG: &str = "test.e1";

    /// Der Bus, wie ihn der Test von aussen bedient.
    ///
    /// Geteilt mit der Attrappe, die im Zyklus steckt: der Test kann den
    /// Stecker ziehen, waehrend der Zyklus laeuft.
    #[derive(Debug, Default, Clone)]
    struct Busmodell {
        ausgefallen: Arc<AtomicBool>,
        /// Umgebaut: der Zyklus scheitert, bis einmal gescannt wurde — so
        /// verhaelt sich ein Strang, dessen Arbeitszaehler nicht mehr stimmt.
        umgebaut: Arc<AtomicBool>,
        /// Aussichtslos: die Quelle laesst sich in diesem Prozess nicht mehr
        /// herstellen. So meldet sich ein verbrauchter Rahmenspeicher.
        aussichtslos: Arc<AtomicBool>,
        scans: Arc<AtomicU32>,
    }

    impl Busmodell {
        fn ausfallen(&self) {
            self.ausgefallen.store(true, Ordering::SeqCst);
        }

        fn aussichtslos_werden(&self) {
            self.aussichtslos.store(true, Ordering::SeqCst);
        }

        fn zurueckkehren(&self) {
            self.ausgefallen.store(false, Ordering::SeqCst);
        }

        fn zurueckkehren_umgebaut(&self) {
            self.umgebaut.store(true, Ordering::SeqCst);
            self.ausgefallen.store(false, Ordering::SeqCst);
        }

        fn scans(&self) -> u32 {
            self.scans.load(Ordering::SeqCst)
        }
    }

    /// Die Eingaenge der Attrappe, geteilt mit dem Test.
    ///
    /// Damit laesst sich ein Taster druecken, waehrend der Zyklus laeuft — wie
    /// mit dem `Eingangsgeber` des Mocks. Ohne das koennte der Test an die
    /// Quelle nicht mehr heran, sobald sie im `Box<dyn Quelle>` steckt.
    #[derive(Debug, Default, Clone)]
    struct Eingaenge(Arc<std::sync::Mutex<BTreeMap<Kanaladresse, Wert>>>);

    impl Eingaenge {
        fn setzen(&self, adresse: &str, an: bool) {
            self.0
                .lock()
                .expect("Sperre im Test")
                .insert(Kanaladresse::neu(adresse), Wert::Digital(an));
        }

        fn lesen(&self, adresse: &Kanaladresse) -> Option<Wert> {
            self.0.lock().expect("Sperre im Test").get(adresse).copied()
        }
    }

    /// Attrappe an der Stelle des Busses — zeigt, dass der Zyklus ohne
    /// Hardware und ohne `ha-quellen` testbar ist. Sie merkt sich, was
    /// geschrieben wurde, und meldet es zurueck.
    #[derive(Default)]
    struct AttrappenQuelle {
        bus: Busmodell,
        geschrieben: BTreeMap<Kanaladresse, Wert>,
        eingaenge: Eingaenge,
    }

    impl AttrappenQuelle {
        fn ausgefallen(&self) -> bool {
            self.bus.ausgefallen.load(Ordering::SeqCst)
        }

        /// Der Fehler, aus dem keine Wiederherstellung fuehrt — falls dieser
        /// Bus in dem Zustand ist.
        fn aussichtslos(&self) -> Option<QuellenFehler> {
            self.bus
                .aussichtslos
                .load(Ordering::SeqCst)
                .then(|| QuellenFehler::Endgueltig(String::from("Rahmenspeicher verbraucht")))
        }
    }

    impl Quelle for AttrappenQuelle {
        fn kennung(&self) -> QuellenId {
            QuellenId::neu("test")
        }

        fn zustand(&self) -> Quellenzustand {
            Quellenzustand::Bereit
        }

        fn scannen(&mut self) -> Result<Scanfund, QuellenFehler> {
            if let Some(fehler) = self.aussichtslos() {
                return Err(fehler);
            }
            self.bus.scans.fetch_add(1, Ordering::SeqCst);
            if self.ausgefallen() {
                return Err(QuellenFehler::Zyklus(String::from("kein Gerät antwortet")));
            }
            self.bus.umgebaut.store(false, Ordering::SeqCst);

            Ok(Scanfund {
                kanaele: vec![Kanalfund {
                    adresse: Kanaladresse::neu(AUSGANG),
                    art: Kanalart::Digital,
                    richtung: Leserichtung::Ausgang,
                    klemme: Klemmenangabe {
                        position: 1,
                        hersteller: String::from("Test"),
                        typ: String::from("T1"),
                        revision: 0,
                    },
                    kanal: 0,
                }],
                geraete: vec![Geraetefund {
                    position: 1,
                    hersteller_id: 0,
                    produkt_id: 1,
                    revision: 0,
                    hersteller: Some(String::from("Test")),
                    typ: Some(String::from("T1")),
                    eingangsbytes: 0,
                    ausgangsbytes: 1,
                    erkennung: Erkennung::Erkannt,
                }],
            })
        }

        fn schreiben(&mut self, kanal: &Kanaladresse, wert: Wert) -> Result<(), QuellenFehler> {
            self.geschrieben.insert(kanal.clone(), wert);
            Ok(())
        }

        fn lesen(&self, kanal: &Kanaladresse) -> Option<Wert> {
            self.geschrieben
                .get(kanal)
                .copied()
                .or_else(|| self.eingaenge.lesen(kanal))
        }

        fn zyklus(&mut self) -> Result<(), QuellenFehler> {
            if let Some(fehler) = self.aussichtslos() {
                return Err(fehler);
            }
            if self.ausgefallen() {
                return Err(QuellenFehler::Zyklus(String::from("kein Gerät antwortet")));
            }
            if self.bus.umgebaut.load(Ordering::SeqCst) {
                return Err(QuellenFehler::Zyklus(String::from(
                    "Arbeitszähler stimmt nicht",
                )));
            }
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
    ) -> (Zyklus, Absender, Arc<Zustandsverteiler>, Standgeber) {
        let (zyklus, absender, verteiler, geber, _aufsicht, _scan) = zyklus_bauen_ausfuehrlich(
            quelle,
            zuordnung,
            Verknuepfungen::leer(),
            Busregeln::default(),
        );
        (zyklus, absender, verteiler, geber)
    }

    /// Wie oben, aber mit Zugriff auf Busaufsicht und Scanauftrag — beides
    /// braucht nur, wer Stoerungen prueft.
    fn zyklus_bauen_ausfuehrlich(
        quelle: AttrappenQuelle,
        zuordnung: Zuordnung,
        verknuepfungen: Verknuepfungen,
        regeln: Busregeln,
    ) -> (
        Zyklus,
        Absender,
        Arc<Zustandsverteiler>,
        Standgeber,
        Arc<Busaufsicht>,
        Arc<Scanauftrag>,
    ) {
        let (abbild, recht) = kern_starten();
        let (absender, empfaenger) = befehlsqueue();
        let (verteiler, veroeffentlicher) = verteilung_starten();
        let (geber, posteingang) = konfigurationspost();
        let aufsicht = Busaufsicht::neu();
        let scanauftrag = Scanauftrag::neu();
        let (_ablehnungsbuch, ablehnungsschreiber) = ablehnungen_starten();

        let zyklus = Zyklus::neu(Ausstattung {
            quelle: Box::new(quelle),
            grenzen: Default::default(),
            sicherheit: Sicherheitsschicht::neu(recht),
            abbild,
            befehle: empfaenger,
            eigene_befehle: absender.clone(),
            zuordnung,
            verknuepfungen,
            fahrpaare: Fahrpaare::leer(),
            startlagen: BTreeMap::new(),
            konfigurationspost: posteingang,
            veroeffentlicher,
            zaehler: Arc::new(Betriebszaehler::default()),
            ablehnungen: ablehnungsschreiber,
            scanauftrag: Arc::clone(&scanauftrag),
            aufsicht: Arc::clone(&aufsicht),
            regeln,
        });

        (zyklus, absender, verteiler, geber, aufsicht, scanauftrag)
    }

    fn zyklus_bauen() -> (Zyklus, Absender) {
        let (zyklus, absender, _verteiler, _geber) =
            zyklus_bauen_mit(AttrappenQuelle::default(), zuordnung_bauen());
        (zyklus, absender)
    }

    /// Regeln fuer Tests: dieselbe Toleranz wie im Betrieb, aber ohne
    /// Wartezeit. Ein Test soll die Leiter pruefen, nicht sie abwarten.
    fn regeln_ohne_warten() -> Busregeln {
        Busregeln {
            erste_wartezeit: Duration::ZERO,
            laengste_wartezeit: Duration::ZERO,
            ..Busregeln::default()
        }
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
        let quelle = AttrappenQuelle::default();
        quelle.eingaenge.setzen(EINGANG, true);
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
        geber
            .senden(Konfigurationsstand {
                zuordnung: neue,
                grenzen: Default::default(),
                verknuepfungen: Verknuepfungen::leer(),
                fahrpaare: Fahrpaare::leer(),
            })
            .expect("Zyklus lebt");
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

    /// Der Lichtschalter an der Wand — im Zyklus, ohne Bedien-Welt.
    ///
    /// Hier wird gezeigt, dass Schritt 6 wirklich ueber die Befehlsqueue geht:
    /// die Flanke entsteht in einem Takt, der Ausgang folgt im naechsten.
    mod verknuepfungen {
        use super::*;

        fn taster_auf_ausgang(art: Eingangsart) -> Verknuepfungen {
            Verknuepfungen::neu(
                vec![Verknuepfung {
                    eingang: DatenpunktId::neu(EINGANG),
                    ausgang: DatenpunktId::neu(AUSGANG),
                    art,
                }],
                Vec::new(),
            )
        }

        /// Baut einen Zyklus mit einer Verknuepfung und einem Eingang, den der
        /// Test von aussen bedienen kann.
        fn anlage_mit(art: Eingangsart) -> (Zyklus, Eingaenge) {
            let quelle = AttrappenQuelle::default();
            // Der Taster liegt an und ist nicht gedrueckt.
            quelle.eingaenge.setzen(EINGANG, false);
            let eingaenge = quelle.eingaenge.clone();

            let (zyklus, _absender, _verteiler, _geber, _aufsicht, _scan) =
                zyklus_bauen_ausfuehrlich(
                    quelle,
                    zuordnung_bauen(),
                    taster_auf_ausgang(art),
                    Busregeln::default(),
                );
            (zyklus, eingaenge)
        }

        /// Ein Druck auf den Taster schaltet das Licht ein — ohne dass die
        /// Bedien-Welt beteiligt waere. In diesem Test gibt es sie gar nicht.
        #[test]
        fn ein_tastendruck_schaltet_den_ausgang() {
            let (mut zyklus, eingaenge) = anlage_mit(Eingangsart::Taster);
            let ausgang = DatenpunktId::neu(AUSGANG);

            // Erster Takt: der Eingang wird bekannt, nichts schaltet.
            assert_eq!(zyklus.schritt(), Ok(()));
            assert_eq!(zyklus.abbild().lesen(&ausgang), Some(Wert::Digital(false)));

            // Druecken. Der Takt, der die Flanke sieht, legt den Befehl nur in
            // die Queue — geschaltet wird er im naechsten.
            eingaenge.setzen(EINGANG, true);
            assert_eq!(zyklus.schritt(), Ok(()));
            assert_eq!(
                zyklus.abbild().lesen(&ausgang),
                Some(Wert::Digital(false)),
                "der Befehl hat die Sicherheitsschicht uebersprungen"
            );

            assert_eq!(zyklus.schritt(), Ok(()));
            assert_eq!(
                zyklus.abbild().lesen(&ausgang),
                Some(Wert::Digital(true)),
                "das Licht ist nicht angegangen"
            );

            // Loslassen tut nichts, auch ueber mehrere Takte nicht.
            eingaenge.setzen(EINGANG, false);
            for _ in 0..5 {
                assert_eq!(zyklus.schritt(), Ok(()));
            }
            assert_eq!(zyklus.abbild().lesen(&ausgang), Some(Wert::Digital(true)));

            // Der naechste Druck schaltet wieder aus.
            eingaenge.setzen(EINGANG, true);
            assert_eq!(zyklus.schritt(), Ok(()));
            assert_eq!(zyklus.schritt(), Ok(()));
            assert_eq!(zyklus.abbild().lesen(&ausgang), Some(Wert::Digital(false)));
        }

        /// Das Panel und die Wand schalten denselben Ausgang. Der Wandschalter
        /// folgt dem, was das Panel zuletzt wollte — das ist der Grund, warum
        /// `Befehl::Umschalten` erst beim Anwenden aufgeloest wird.
        #[test]
        fn panel_und_wandschalter_folgen_einander() {
            let quelle = AttrappenQuelle::default();
            quelle.eingaenge.setzen(EINGANG, false);
            let eingaenge = quelle.eingaenge.clone();
            let (mut zyklus, absender, _verteiler, _geber, _aufsicht, _scan) =
                zyklus_bauen_ausfuehrlich(
                    quelle,
                    zuordnung_bauen(),
                    taster_auf_ausgang(Eingangsart::Taster),
                    Busregeln::default(),
                );
            let ausgang = DatenpunktId::neu(AUSGANG);

            assert_eq!(zyklus.schritt(), Ok(()));

            // Das Panel schaltet ein.
            absender
                .senden(Befehl::Schalten {
                    datenpunkt: ausgang.clone(),
                    wert: Wert::Digital(true),
                })
                .expect("Empfaenger lebt");
            assert_eq!(zyklus.schritt(), Ok(()));
            assert_eq!(zyklus.abbild().lesen(&ausgang), Some(Wert::Digital(true)));

            // Jetzt drueckt jemand an der Wand: das Licht muss ausgehen.
            eingaenge.setzen(EINGANG, true);
            assert_eq!(zyklus.schritt(), Ok(()));
            assert_eq!(zyklus.schritt(), Ok(()));
            assert_eq!(
                zyklus.abbild().lesen(&ausgang),
                Some(Wert::Digital(false)),
                "der Wandschalter hat gegen einen veralteten Stand gerechnet"
            );
        }

        /// Waehrend einer Busstoerung gibt es keine frischen Eingangswerte.
        /// Daraus eine Flanke abzuleiten hiesse, einen Tastendruck zu erfinden.
        #[test]
        fn eine_busstoerung_erzeugt_keinen_tastendruck() {
            let quelle = AttrappenQuelle::default();
            quelle.eingaenge.setzen(EINGANG, true);
            let bus = quelle.bus.clone();
            let (mut zyklus, _absender, _verteiler, _geber, aufsicht, _scan) =
                zyklus_bauen_ausfuehrlich(
                    quelle,
                    zuordnung_bauen(),
                    taster_auf_ausgang(Eingangsart::Schalter),
                    regeln_ohne_warten(),
                );
            let ausgang = DatenpunktId::neu(AUSGANG);

            assert_eq!(zyklus.schritt(), Ok(()));
            assert_eq!(zyklus.abbild().lesen(&ausgang), Some(Wert::Digital(false)));

            // Der Bus faellt aus. Alle Istwerte werden unbekannt.
            bus.ausfallen();
            for _ in 0..Busregeln::default().toleranz {
                assert_eq!(zyklus.schritt(), Ok(()));
            }
            assert!(aufsicht.gestoert());

            // Und er kommt zurueck. Der Schalter steht unveraendert auf „an",
            // trotzdem darf daraus keine Flanke werden.
            bus.zurueckkehren();
            assert_eq!(zyklus.wiederherstellung_erledigen(Instant::now()), Ok(()));
            for _ in 0..5 {
                assert_eq!(zyklus.schritt(), Ok(()));
            }

            assert_eq!(
                zyklus.abbild().lesen(&ausgang),
                Some(Wert::Digital(false)),
                "die Rueckkehr des Busses hat das Licht angeschaltet"
            );
        }

        /// Ein neuer Konfigurationsstand bringt die Verknuepfungen mit — und
        /// schaltet dabei nichts, obwohl der Taster gedrueckt anliegt.
        #[test]
        fn eine_neue_konfiguration_schaltet_nichts() {
            let quelle = AttrappenQuelle::default();
            quelle.eingaenge.setzen(EINGANG, true);
            let eingaenge = quelle.eingaenge.clone();
            let (mut zyklus, _absender, _verteiler, geber, _aufsicht, _scan) =
                zyklus_bauen_ausfuehrlich(
                    quelle,
                    zuordnung_bauen(),
                    Verknuepfungen::leer(),
                    Busregeln::default(),
                );
            let ausgang = DatenpunktId::neu(AUSGANG);

            assert_eq!(zyklus.schritt(), Ok(()));

            // Der Nutzer legt die Verknuepfung an, waehrend der Taster anliegt.
            geber
                .senden(Konfigurationsstand {
                    zuordnung: zuordnung_bauen(),
                    grenzen: Default::default(),
                    verknuepfungen: taster_auf_ausgang(Eingangsart::Schalter),
                    fahrpaare: Fahrpaare::leer(),
                })
                .expect("Zyklus lebt");

            for _ in 0..5 {
                assert_eq!(zyklus.schritt(), Ok(()));
            }
            assert_eq!(
                zyklus.abbild().lesen(&ausgang),
                Some(Wert::Digital(false)),
                "das Anlegen der Verknuepfung hat das Licht geschaltet"
            );

            // Ab jetzt zaehlt die naechste Aenderung.
            eingaenge.setzen(EINGANG, false);
            assert_eq!(zyklus.schritt(), Ok(()));
            assert_eq!(zyklus.schritt(), Ok(()));
            assert_eq!(zyklus.abbild().lesen(&ausgang), Some(Wert::Digital(true)));
        }
    }

    /// Der Busausfall und was danach kommt.
    ///
    /// Der Fall aus dem Betrieb: die Anlage wurde kurz stromlos gemacht, der
    /// Zyklus starb, und mit ihm der ganze Prozess. Im Haus fiel damit jedes
    /// Relais — nicht wegen des Stromausfalls, sondern weil danach niemand
    /// mehr da war, der die Klemmen bedient.
    mod busstoerung {
        use super::*;

        /// Baut einen gestoerten Zyklus: Toleranz aufgebraucht, Bus fort.
        fn gestoerte_anlage() -> (
            Zyklus,
            Absender,
            Arc<Busaufsicht>,
            Busmodell,
            Arc<Scanauftrag>,
        ) {
            let quelle = AttrappenQuelle::default();
            let bus = quelle.bus.clone();
            let (mut zyklus, absender, _verteiler, _geber, aufsicht, scanauftrag) =
                zyklus_bauen_ausfuehrlich(
                    quelle,
                    zuordnung_bauen(),
                    Verknuepfungen::leer(),
                    regeln_ohne_warten(),
                );

            bus.ausfallen();
            for _ in 0..Busregeln::default().toleranz {
                assert_eq!(zyklus.schritt(), Ok(()));
            }
            assert!(aufsicht.gestoert(), "die Stoerung wurde nicht erklaert");

            (zyklus, absender, aufsicht, bus, scanauftrag)
        }

        /// Einzelne verlorene Rahmen sind auf einem realen Bus normal. Sie
        /// werden gezaehlt und laufen durch — vier von fuenf toleriert.
        #[test]
        fn einzelne_fehlschlaege_werden_hingenommen() {
            let quelle = AttrappenQuelle::default();
            let bus = quelle.bus.clone();
            let (mut zyklus, _absender, _verteiler, _geber, aufsicht, _scan) =
                zyklus_bauen_ausfuehrlich(
                    quelle,
                    zuordnung_bauen(),
                    Verknuepfungen::leer(),
                    regeln_ohne_warten(),
                );

            bus.ausfallen();
            for _ in 0..Busregeln::default().toleranz - 1 {
                assert_eq!(zyklus.schritt(), Ok(()));
                assert!(!aufsicht.gestoert());
            }

            // Ein gelungener Takt setzt die Serie zurueck: die Toleranz gilt
            // fuer Fehlschlaege **in Folge**, nicht fuer die Gesamtzahl.
            bus.zurueckkehren();
            assert_eq!(zyklus.schritt(), Ok(()));
            assert_eq!(aufsicht.stand().fehlschlaege_in_folge, 0);
            assert_eq!(aufsicht.stand().fehlschlaege_gesamt, 4);
            assert!(!aufsicht.gestoert());
        }

        /// Die Kernzusage: der Zyklus stirbt nicht mehr an einem Busfehler.
        #[test]
        fn eine_serie_erklaert_die_stoerung_ohne_die_schleife_zu_beenden() {
            let (_zyklus, _absender, aufsicht, _bus, _scan) = gestoerte_anlage();

            let stand = aufsicht.stand();
            assert!(stand.gestoert);
            assert!(stand.gestoert_seit.is_some(), "seit wann fehlt");
            assert!(stand.letzter_grund.is_some(), "der Grund fehlt");
        }

        /// Der Takt laeuft waehrend der Stoerung weiter — sonst waere der
        /// Webserver zwar erreichbar, die Anlage aber trotzdem tot.
        #[test]
        fn der_takt_laeuft_waehrend_der_stoerung_weiter() {
            let (mut zyklus, absender, _aufsicht, _bus, _scan) = gestoerte_anlage();
            let vorher = zyklus.takte();

            for _ in 0..50 {
                assert_eq!(zyklus.schritt(), Ok(()));
            }
            assert_eq!(zyklus.takte(), vorher + 50);

            // Und er nimmt weiter Befehle an: wer im Dunkeln auf den Schalter
            // drueckt, soll das nicht zweimal tun muessen.
            absender
                .senden(Befehl::Schalten {
                    datenpunkt: DatenpunktId::neu(AUSGANG),
                    wert: Wert::Digital(true),
                })
                .expect("Empfaenger lebt");
            assert_eq!(zyklus.schritt(), Ok(()));
        }

        /// Was der Bus zuletzt gemeldet hat, ist nach der Stoerung eine Aussage
        /// ueber die Vergangenheit. Eingefrorene Werte, die aussehen wie echte,
        /// sind der gefaehrlichere Fehler.
        #[test]
        fn istwerte_werden_unbekannt() {
            let quelle = AttrappenQuelle::default();
            let bus = quelle.bus.clone();
            let (mut zyklus, _absender, _verteiler, _geber, _aufsicht, _scan) =
                zyklus_bauen_ausfuehrlich(
                    quelle,
                    zuordnung_bauen(),
                    Verknuepfungen::leer(),
                    regeln_ohne_warten(),
                );
            let id = DatenpunktId::neu(AUSGANG);

            assert_eq!(zyklus.schritt(), Ok(()));
            assert_eq!(zyklus.abbild().lesen(&id), Some(Wert::Digital(false)));

            bus.ausfallen();
            for _ in 0..Busregeln::default().toleranz {
                assert_eq!(zyklus.schritt(), Ok(()));
            }

            assert_eq!(
                zyklus.abbild().lesen(&id),
                None,
                "der letzte bekannte Wert steht noch da — er sieht aus wie ein echter"
            );
        }

        /// Der erste Versuch ist ein einzelner Zyklus, kein Scan: ein
        /// Schluckauf auf der Leitung darf nicht den ganzen Strang durch INIT
        /// schicken und dabei im Haus das Licht auslegen.
        #[test]
        fn der_erste_versuch_scannt_nicht() {
            let (mut zyklus, _absender, aufsicht, bus, scanauftrag) = gestoerte_anlage();
            let scans_vorher = bus.scans();

            bus.zurueckkehren();
            assert_eq!(zyklus.wiederherstellung_erledigen(Instant::now()), Ok(()));

            assert!(!aufsicht.gestoert(), "der Bus ist nicht zurueckgekommen");
            assert_eq!(bus.scans(), scans_vorher, "es wurde gescannt");
            assert_eq!(
                scanauftrag.stand(),
                0,
                "ohne Scan gibt es nichts abzugleichen"
            );
        }

        /// Nach einem Umbau gelingt der leichte Versuch nicht — der
        /// Arbeitszaehler stimmt nicht mehr. Erst der volle Scan bringt den Bus
        /// zurueck, und **nur** er liefert die Funde fuer den Abgleich.
        #[test]
        fn nach_einem_umbau_fuehrt_der_weg_ueber_den_scan() {
            let (mut zyklus, _absender, aufsicht, bus, scanauftrag) = gestoerte_anlage();

            bus.zurueckkehren_umgebaut();

            // Erster Versuch: der leichte Weg, und er scheitert.
            assert_eq!(zyklus.wiederherstellung_erledigen(Instant::now()), Ok(()));
            assert!(aufsicht.gestoert(), "ein Umbau blieb unbemerkt");
            assert_eq!(aufsicht.stand().versuche, 1);

            // Zweiter Versuch: der volle Scan.
            assert_eq!(zyklus.wiederherstellung_erledigen(Instant::now()), Ok(()));
            assert!(!aufsicht.gestoert(), "der Scan hat den Bus nicht geholt");
            assert_eq!(bus.scans(), 1);
            assert_eq!(
                scanauftrag.stand(),
                1,
                "die Funde muessen der Bedien-Welt gemeldet werden — sie gleicht ab"
            );
        }

        /// Die Wartezeit waechst, damit ein dauerhaft toter Bus nicht in einer
        /// Dauerschleife aus Scans steckt. Jeder Scan zieht am echten Strang
        /// die Ausgaenge ab.
        #[test]
        fn die_abstaende_wachsen() {
            let quelle = AttrappenQuelle::default();
            let bus = quelle.bus.clone();
            let regeln = Busregeln {
                toleranz: 1,
                erste_wartezeit: Duration::from_millis(200),
                laengste_wartezeit: Duration::from_millis(800),
            };
            let (mut zyklus, _absender, _verteiler, _geber, aufsicht, _scan) =
                zyklus_bauen_ausfuehrlich(
                    quelle,
                    zuordnung_bauen(),
                    Verknuepfungen::leer(),
                    regeln,
                );

            bus.ausfallen();
            assert_eq!(zyklus.schritt(), Ok(()));
            assert!(aufsicht.gestoert());

            let start = Instant::now();
            // Vor der ersten Wartezeit passiert nichts.
            assert_eq!(zyklus.wiederherstellung_erledigen(start), Ok(()));
            assert_eq!(aufsicht.stand().versuche, 0);

            // 200 ms, 400 ms, 800 ms, dann bleibt es bei 800 ms.
            for (nummer, abstand) in [200u64, 600, 1400, 2200].into_iter().enumerate() {
                assert_eq!(
                    zyklus.wiederherstellung_erledigen(start + Duration::from_millis(abstand)),
                    Ok(())
                );
                assert_eq!(
                    aufsicht.stand().versuche,
                    u32::try_from(nummer + 1).unwrap_or(u32::MAX),
                    "Versuch nach {abstand} ms kam nicht"
                );
            }
        }

        /// Sicherheitsregel 4 und die Wiederaufnahme: ein Schaltausgang nimmt
        /// wieder an, was zuletzt befohlen war.
        #[test]
        fn nach_der_rueckkehr_gilt_der_letzte_befehl_wieder() {
            let quelle = AttrappenQuelle::default();
            let bus = quelle.bus.clone();
            let (mut zyklus, absender, _verteiler, _geber, aufsicht, _scan) =
                zyklus_bauen_ausfuehrlich(
                    quelle,
                    zuordnung_bauen(),
                    Verknuepfungen::leer(),
                    regeln_ohne_warten(),
                );
            let id = DatenpunktId::neu(AUSGANG);

            absender
                .senden(Befehl::Schalten {
                    datenpunkt: id.clone(),
                    wert: Wert::Digital(true),
                })
                .expect("Empfaenger lebt");
            assert_eq!(zyklus.schritt(), Ok(()));
            assert_eq!(zyklus.abbild().lesen(&id), Some(Wert::Digital(true)));

            bus.ausfallen();
            for _ in 0..Busregeln::default().toleranz {
                assert_eq!(zyklus.schritt(), Ok(()));
            }
            assert_eq!(zyklus.abbild().lesen(&id), None);

            bus.zurueckkehren();
            assert_eq!(zyklus.wiederherstellung_erledigen(Instant::now()), Ok(()));
            assert!(!aufsicht.gestoert());

            assert_eq!(zyklus.schritt(), Ok(()));
            assert_eq!(
                zyklus.abbild().lesen(&id),
                Some(Wert::Digital(true)),
                "das Licht ist nach der Stoerung nicht wieder angegangen"
            );
        }

        /// Die Kehrseite davon: ein Sollwert, dessen Kanal der Scan **nicht**
        /// bestaetigt, wird verworfen — und zwar hier im Zyklus, nicht erst,
        /// wenn die Bedien-Welt ihre neue Zuordnung schickt.
        ///
        /// Zwischen der Rueckkehr und dieser Zuordnung liegen bis zu 250 ms
        /// Wachtakt. Bei 5 ms Takt sind das rund fuenfzig Takte, in denen der
        /// alte Sollwert auf einen Strang ginge, der anders bestueckt ist als
        /// der, fuer den er gemeint war.
        #[test]
        fn ein_sollwert_ohne_kanal_wird_bei_der_rueckkehr_verworfen() {
            let quelle = AttrappenQuelle::default();
            let bus = quelle.bus.clone();
            let (mut zyklus, absender, _verteiler, _geber, aufsicht, _scan) =
                zyklus_bauen_ausfuehrlich(
                    quelle,
                    zuordnung_bauen(),
                    Verknuepfungen::leer(),
                    regeln_ohne_warten(),
                );
            // Der Scan der Attrappe kennt nur AUSGANG. ANDERER_AUSGANG ist
            // damit der Kanal, den es nach dem Umbau nicht mehr gibt.
            let bleibt = DatenpunktId::neu(AUSGANG);
            let faellt_weg = DatenpunktId::neu(ANDERER_AUSGANG);

            for id in [&bleibt, &faellt_weg] {
                absender
                    .senden(Befehl::Schalten {
                        datenpunkt: id.clone(),
                        wert: Wert::Digital(true),
                    })
                    .expect("Empfaenger lebt");
            }
            assert_eq!(zyklus.schritt(), Ok(()));
            assert_eq!(
                zyklus.abbild().lesen(&faellt_weg),
                Some(Wert::Digital(true))
            );

            bus.ausfallen();
            for _ in 0..Busregeln::default().toleranz {
                assert_eq!(zyklus.schritt(), Ok(()));
            }

            // Umgebaut zurueck: der leichte Versuch scheitert, der Scan holt
            // den Bus — und nur er sagt, was jetzt wirklich da haengt.
            bus.zurueckkehren_umgebaut();
            assert_eq!(zyklus.wiederherstellung_erledigen(Instant::now()), Ok(()));
            assert_eq!(zyklus.wiederherstellung_erledigen(Instant::now()), Ok(()));
            assert!(!aufsicht.gestoert(), "der Scan hat den Bus nicht geholt");

            assert_eq!(zyklus.schritt(), Ok(()));
            assert_eq!(
                zyklus.abbild().lesen(&bleibt),
                Some(Wert::Digital(true)),
                "der bestaetigte Ausgang muss seinen Befehl behalten"
            );
            assert_eq!(
                zyklus.abbild().lesen(&faellt_weg),
                Some(Wert::Digital(false)),
                "der Sollwert landet auf einem Ausgang, den der Scan nicht bestaetigt hat"
            );
        }

        /// Weiterlaufen lohnt sich nur, solange Wiederherstellung moeglich ist.
        ///
        /// Ist sie es nicht — der Rahmenspeicher von `ethercrab` ist vergeben,
        /// und nur ein neuer Prozess bekommt einen neuen —, dann liefe die
        /// Leiter ewig ins Leere, und ein aussichtsloser Zustand saehe im
        /// Busband aus wie einer, der sich gleich erholt.
        #[test]
        fn ein_aussichtsloser_fehler_beendet_den_zyklus() {
            let quelle = AttrappenQuelle::default();
            let bus = quelle.bus.clone();
            let (mut zyklus, _absender, _verteiler, _geber, aufsicht, _scan) =
                zyklus_bauen_ausfuehrlich(
                    quelle,
                    zuordnung_bauen(),
                    Verknuepfungen::leer(),
                    regeln_ohne_warten(),
                );

            bus.aussichtslos_werden();
            let ergebnis = zyklus.laufen(Duration::from_millis(5), &AtomicBool::new(true));

            let Err(fehler) = ergebnis else {
                panic!("der Zyklus laeuft weiter, obwohl es nichts mehr zu holen gibt");
            };
            assert!(
                fehler.to_string().contains("Rahmenspeicher"),
                "die Meldung nennt den Grund nicht: {fehler}"
            );

            // Und der Grund steht im Band, damit ihn der Bediener noch liest,
            // bevor der Prozess endet.
            let stand = aufsicht.stand();
            assert!(stand.gestoert, "das Busband bliebe leer");
            assert_eq!(
                stand.letzter_grund.map(|grund| grund.to_string()),
                Some(String::from("Rahmenspeicher verbraucht"))
            );
        }

        /// Ein aussichtsloser Fehler wird **nicht** toleriert wie ein
        /// verlorener Rahmen: es gibt nichts, worauf zu warten waere.
        #[test]
        fn ein_aussichtsloser_fehler_wird_nicht_erst_gezaehlt() {
            let quelle = AttrappenQuelle::default();
            let bus = quelle.bus.clone();
            let (mut zyklus, _absender, _verteiler, _geber, aufsicht, _scan) =
                zyklus_bauen_ausfuehrlich(
                    quelle,
                    zuordnung_bauen(),
                    Verknuepfungen::leer(),
                    regeln_ohne_warten(),
                );

            bus.aussichtslos_werden();

            assert!(
                zyklus.schritt().is_err(),
                "der erste Takt laeuft noch durch"
            );
            assert_eq!(
                aufsicht.stand().fehlschlaege_gesamt,
                0,
                "ein aussichtsloser Fehler gehoert nicht in die Fehlschlagzaehlung"
            );
        }
    }
}
