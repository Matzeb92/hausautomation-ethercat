//! Sicherheitsschicht — hier kommt nichts vorbei.
//!
//! Dieses Crate haelt als einziges das `Schreibrecht` aus `ha-kern` und ist
//! damit der einzige Weg, das Zustandsabbild zu veraendern. Jeder Befehl
//! durchlaeuft [`Sicherheitsschicht::anwenden`], gleich ob er vom Touch-Panel,
//! aus der Diagnose, aus einer Szene, einem Zeitplan oder der API stammt.
//!
//! Zwei Wege fuehren durch diese Schicht, und beide muessen es:
//!
//! - **hinunter** — [`Sicherheitsschicht::anwenden`] nimmt Befehle entgegen und
//!   fuehrt daraus den Sollzustand; [`Sicherheitsschicht::sollwert`] gibt ihn
//!   dem Zyklus, der ihn zur Quelle schreibt.
//! - **herauf** — [`Sicherheitsschicht::rueckmeldung`] nimmt, was die Quelle
//!   meldet, und legt es ins Zustandsabbild.
//!
//! Der Sollzustand ist nicht nur Durchgangsposten: ab Phase 2 braucht die
//! Richtungsverriegelung genau ihn, um zu wissen, ob der Gegenausgang laeuft.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::time::{Duration, Instant};

use ha_kern::analog::Analoggrenzen;
use ha_kern::befehl::{Befehl, Fahrt, Fahrtrichtung, Hoechstdauer};
use ha_kern::datenpunkt::{DatenpunktId, Kanaladresse, Leserichtung, Tausendstel, Wert};
use ha_kern::fahrpaar::Fahrpaare;
use ha_kern::quelle::Kanalfund;
use ha_kern::zuordnung::Zuordnung;
use ha_kern::zustandsabbild::{Schreibrecht, Zustandsabbild};

/// Wie lange beide Ausgaenge eines Paares stromlos sein muessen, bevor die
/// Gegenrichtung anziehen darf.
///
/// Sicherheitsregel 2 aus `docs/regeln.md`. Der Motor laeuft nach dem Abschalten
/// noch aus; ihn in dieser Zeit gegen die eigene Drehrichtung zu bestromen,
/// belastet Getriebe und Wendeschuetz. Fest verdrahtet und nicht je Geraet
/// einstellbar: es gibt keinen Antrieb, dem eine halbe Sekunde schadet, und
/// jede Einstellmoeglichkeit waere eine Einladung, sie kleiner zu machen.
const UMSCHALTPAUSE: Duration = Duration::from_millis(500);

/// Wie lange ein **getasteter** Fahrbefehl laengstens gilt, ohne dass die
/// Oberflaeche ihn nachschickt.
///
/// Das ist das Totmannprinzip, und es steht hier, weil es hier erzwungen
/// werden muss. Ueber eine Weboberflaeche kann das Loslassen einer Taste nie
/// zuverlaessig ankommen — WLAN weg, Browser abgestuerzt, Panel gesperrt,
/// Finger vom Bildschirm gerutscht waehrend die Seite neu laedt. Eine
/// Bedienung, die „fahr los" schickt und das „halt" schuldig bleibt, ist
/// deshalb kein Fehlerfall, sondern der Normalfall.
///
/// Umgedreht ist es sicher: der Befehl gilt hoechstens diese Frist, und die
/// Oberflaeche schickt ihn nach, solange der Finger liegt (etwa alle 200 ms).
/// Bleibt der Nachschub aus, gleich warum, steht der Antrieb von selbst.
///
/// Fest verdrahtet und nicht je Geraet einstellbar, aus demselben Grund wie
/// die [`UMSCHALTPAUSE`]: jede Einstellmoeglichkeit waere eine Einladung, sie
/// groesser zu machen, und groesser heisst hier „faehrt laenger weiter,
/// nachdem niemand mehr hinsieht".
const TOTMANNFRIST: Duration = Duration::from_millis(300);

/// Ob ein Sollwert eine Busstoerung ueberdauern darf.
///
/// Ein Schaltausgang nimmt nach einer Stoerung wieder an, was zuletzt befohlen
/// war: die Lampe im Wohnzimmer war an, sie ist wieder an. Eine **Fahrbewegung**
/// darf das nie. Ein Rollladen, der nach einem Stromausfall von selbst
/// losfaehrt, faehrt in eine Lage, die niemand mehr befohlen hat und die
/// niemand beobachtet — auf ein Hindernis, in den vereisten Rahmen, in den
/// Sturm, aus dem er gerade eingefahren wurde.
///
/// Bewusst **nicht** `non_exhaustive`, und vergeben wird die Kennzeichnung in
/// einem `match` ueber [`Befehl`]: ein neuer Befehlstyp loest dort einen
/// Uebersetzungsfehler aus, und es muss entschieden werden, was fuer ihn gilt.
/// Eine stillschweigende Vorgabe gibt es nicht.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wiederaufnahme {
    /// Gilt nach der Stoerung unveraendert weiter.
    Erlaubt,
    /// Wird bei der Stoerung verworfen und nie von selbst wieder aufgenommen.
    Verboten,
}

/// Ein Sollwert mit der Frage, ob er eine Stoerung ueberdauert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Sollstand {
    wert: Wert,
    wiederaufnahme: Wiederaufnahme,
}

/// Was ein Fahrpaar tun soll — und ab wann es dabei Strom bekommen darf.
///
/// # Warum hier eine Richtung steht und nicht zwei Sollwerte
///
/// Das ist die **Richtungsverriegelung**, und sie ist kein Pruefschritt,
/// sondern ein Typ: `Option<Fahrtrichtung>` kann „beide" nicht ausdruecken. Es
/// gibt keine Reihenfolge von Befehlen, keine Verschraenkung zweier Bedien-
/// stellen und keinen vergessenen Sonderfall, aus dem zwei gegenlaeufige
/// Ausgaenge zugleich anziehen koennten — der Zustand ist nicht hinschreibbar.
///
/// Erzwungen ist sie damit genau dort, wo `docs/regeln.md` es verlangt: beim
/// Schreiben ins Prozessabbild. [`Sicherheitsschicht::sollwert`] ist das, was
/// der Zyklus hinunterschreibt, und sie beantwortet beide Ausgaenge eines
/// Paares aus **diesem einen** Feld.
///
/// # Warum keine Uhr und kein Zustand fuer die Pause
///
/// Umschaltpause und Abschaltgrenze sind eine reine Funktion dieses
/// Standes und der Gegenwart — siehe [`Fahrstand::bestromt`]. Es gibt deshalb
/// keinen Zwischenzustand „wartet auf die Pause", den jemand fortschreiben
/// muesste, und keinen Takt, in dem ein vergessener Aufruf eine Fahrt
/// weiterlaufen liesse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fahrstand {
    /// Die befohlene Richtung. `None` heisst Halt.
    befohlen: Option<Fahrtrichtung>,
    /// Wann dieser Befehl kam.
    befohlen_um: Instant,
    /// Die zuletzt bestromte Richtung und der Augenblick, in dem sie stromlos
    /// wurde. Sie traegt die Umschaltpause.
    zuletzt: Option<(Fahrtrichtung, Instant)>,
    /// Bis wann ein **getasteter** Befehl laengstens bestromt. `None` heisst:
    /// keine zusaetzliche Frist, es gilt allein die Abschaltgrenze.
    ///
    /// # Warum das eine zweite Frist ist und nicht die erste ersetzt
    ///
    /// Die beiden begrenzen Verschiedenes und duerfen sich deshalb nicht
    /// vertreten:
    ///
    /// - Die **Abschaltgrenze** laeuft ab dem Anfahren und laesst sich
    ///   durch wiederholte Befehle **nicht** verlaengern. Genau das ist ihr
    ///   Zweck: eine Bedienung, die im Gedrueckthalten nachschickt, soll sie
    ///   nicht aushebeln koennen.
    /// - Die **Totmannfrist** laeuft ab dem letzten Befehl und muss sich mit
    ///   jedem Nachschub verlaengern — sonst gaebe es kein Gedrueckthalten.
    ///
    /// Mit nur einer Frist waere eines von beidem kaputt. Bestromt wird
    /// deshalb nur, solange **beide** offen sind: Wer die Taste fuenf Minuten
    /// haelt, bekommt trotzdem nur die Abschaltgrenze.
    getastet_bis: Option<Instant>,
}

impl Fahrstand {
    /// Ein Paar, das steht und noch nie gefahren ist.
    fn stehend(jetzt: Instant) -> Self {
        Self {
            befohlen: None,
            befohlen_um: jetzt,
            zuletzt: None,
            getastet_bis: None,
        }
    }

    /// Der Augenblick, ab dem der befohlene Ausgang Strom bekommen darf.
    ///
    /// Bei einem Richtungswechsel liegt er [`UMSCHALTPAUSE`] nach dem
    /// Stromloswerden der Gegenrichtung — auch dann, wenn der Befehl viel
    /// frueher kam. Genau das ist Sicherheitsregel 2.
    ///
    /// Dieselbe Richtung wie zuletzt braucht keine Pause: es kehrt kein Motor
    /// um, es zieht dasselbe Relais wieder an.
    fn freigabe(&self) -> Instant {
        match self.zuletzt {
            Some((richtung, stromlos)) if Some(richtung) != self.befohlen => {
                stromlos + UMSCHALTPAUSE
            }
            _ => self.befohlen_um,
        }
    }

    /// Wann diese Fahrt spaetestens endet.
    ///
    /// Die **fruehere** der beiden Fristen gewinnt, immer. Ein getasteter
    /// Befehl kann damit nie ueber die Abschaltgrenze hinausreichen, und
    /// die Abschaltgrenze haelt einen getasteten Befehl nie kuenstlich am
    /// Leben.
    fn ende(&self, freigabe: Instant, abschaltgrenze: Duration) -> Instant {
        let grenzende = freigabe + abschaltgrenze;
        match self.getastet_bis {
            Some(getastet) => getastet.min(grenzende),
            None => grenzende,
        }
    }

    /// Welche Richtung in diesem Augenblick Strom fuehrt.
    ///
    /// Hier stehen alle Fristen nebeneinander: vor der Freigabe ist beides aus
    /// (Umschaltpause), ab [`Fahrstand::ende`] ebenfalls (Abschaltgrenze
    /// und Totmannfrist, je nachdem welche zuerst faellt). Dazwischen genau
    /// eine Richtung.
    fn bestromt(&self, jetzt: Instant, abschaltgrenze: Duration) -> Option<Fahrtrichtung> {
        let richtung = self.befohlen?;
        let freigabe = self.freigabe();
        (jetzt >= freigabe && jetzt < self.ende(freigabe, abschaltgrenze)).then_some(richtung)
    }

    /// Wann die zuletzt bestromte Richtung stromlos wurde, aus Sicht von
    /// `jetzt`.
    ///
    /// Nicht dasselbe wie das Feld `zuletzt`: eine laufende Fahrt endet in
    /// diesem Augenblick, und eine von der Abschaltgrenze beendete endete
    /// damals. **Ohne diesen Unterschied faenge die Umschaltpause nach einer
    /// abgelaufenen Fahrt bei einem viel aelteren Zeitpunkt an** — der Antrieb
    /// duerfte unmittelbar nach dem Abschalten umkehren.
    fn stromlos_seit(
        &self,
        jetzt: Instant,
        abschaltgrenze: Duration,
    ) -> Option<(Fahrtrichtung, Instant)> {
        let Some(richtung) = self.befohlen else {
            return self.zuletzt;
        };
        let freigabe = self.freigabe();
        if jetzt < freigabe {
            // Noch in der Pause: es floss kein Strom, der alte Stop gilt weiter.
            return self.zuletzt;
        }
        Some((richtung, jetzt.min(self.ende(freigabe, abschaltgrenze))))
    }

    /// Bis wann ein getasteter Befehl laengstens bestromen darf.
    ///
    /// Gerechnet ab dem Augenblick, in dem wirklich Strom fliessen **darf**,
    /// nicht ab dem Befehl. Bei einem Richtungswechsel liegt die Freigabe
    /// hinter der Umschaltpause — eine Frist ab „jetzt" waere abgelaufen,
    /// bevor der Antrieb ueberhaupt anlaufen durfte, und ein getastetes
    /// Umkehren bewegte nie etwas.
    fn getastet_bis(&self, dauer: Hoechstdauer, jetzt: Instant) -> Option<Instant> {
        match dauer {
            Hoechstdauer::Voll => None,
            Hoechstdauer::Getastet => Some(self.freigabe().max(jetzt) + TOTMANNFRIST),
        }
    }

    /// Ob dieser Befehl dieselbe, ununterbrochene Fahrt **fortsetzt** — oder
    /// eine neue beginnt.
    ///
    /// Daran haengt die Abschaltgrenze: eine Fortsetzung erbt das
    /// Zeitfenster der laufenden Fahrt, ein neuer Druck bekommt ein eigenes.
    /// Waere jeder Befehl ein neuer Druck, liesse sich die Begrenzung durch
    /// blosses Nachschicken beliebig verlaengern.
    fn fortsetzung(&self, dauer: Hoechstdauer, jetzt: Instant, abschaltgrenze: Duration) -> bool {
        // Fliesst gerade Strom, ist es dieselbe Fahrt — fuer beide Sorten.
        if self.bestromt(jetzt, abschaltgrenze).is_some() {
            return true;
        }

        match dauer {
            // Ein gewoehnlicher Fahrbefehl auf einen stehenden Antrieb ist ein
            // neuer Druck. Das ist gewollt: nach dem Ablauf der
            // Abschaltgrenze muss „ab" wieder losfahren, sonst haelt der
            // Bediener die Anlage fuer defekt.
            Hoechstdauer::Voll => false,
            // Ein getasteter dagegen setzt fort, **solange sein Vorgaenger
            // noch gilt** — also solange der Finger ununterbrochen liegt.
            //
            // Ohne diese Zeile waere der erste Nachschub nach dem Ablauf der
            // Abschaltgrenze ein neuer Druck, und ein gehaltener Finger
            // erneuerte die Begrenzung alle dreissig Sekunden. Sie waere dann
            // genau fuer den Fall ausser Kraft, fuer den es sie gibt.
            Hoechstdauer::Getastet => self.getastet_bis.is_some_and(|bis| jetzt < bis),
        }
    }

    /// Nimmt einen Fahrbefehl an.
    fn befehlen(&mut self, fahrt: Fahrt, dauer: Hoechstdauer, jetzt: Instant, abschaltgrenze: Duration) {
        let richtung = fahrt.richtung();

        // Dieselbe Fahrt geht weiter: die Abschaltgrenze bleibt, wo sie
        // ist. Sonst begaenne sie mit jedem wiederholten Befehl von vorn, und
        // ein Panel, das den Befehl beim Gedrueckthalten nachschickt, haette
        // sie ausgehebelt.
        //
        // **Verschoben wird allein die Totmannfrist** — das ist der Nachschub,
        // und er ist genau das, was er zu sein vorgibt: eine Verlaengerung um
        // 300 ms, nicht um eine ganze Abschaltgrenze.
        if richtung.is_some()
            && richtung == self.befohlen
            && self.fortsetzung(dauer, jetzt, abschaltgrenze)
        {
            self.getastet_bis = self.getastet_bis(dauer, jetzt);
            return;
        }

        self.zuletzt = self.stromlos_seit(jetzt, abschaltgrenze);
        self.befohlen = richtung;
        self.befohlen_um = jetzt;
        // Erst nach dem Fortschreiben: `getastet_bis` fragt die **neue**
        // Freigabe, und die haengt an `zuletzt` und `befohlen`.
        self.getastet_bis = match richtung {
            Some(_) => self.getastet_bis(dauer, jetzt),
            // Ein Halt hat nichts zu begrenzen.
            None => None,
        };
    }

    /// Haelt an, ohne dass jemand es befohlen haette: Busstoerung,
    /// Umkonfiguration.
    ///
    /// Der Stop wird vermerkt, damit die Umschaltpause auch danach gilt — ein
    /// Antrieb, der eben noch lief, darf nicht dadurch sofort umkehren duerfen,
    /// dass jemand die Konfiguration gespeichert hat.
    fn anhalten(&mut self, jetzt: Instant, abschaltgrenze: Duration) {
        self.zuletzt = self.stromlos_seit(jetzt, abschaltgrenze);
        self.befohlen = None;
        self.befohlen_um = jetzt;
    }
}

/// Traegerin des Schreibrechts.
#[derive(Debug)]
pub struct Sicherheitsschicht {
    recht: Schreibrecht,
    /// Was die Bedien-Welt an den Ausgaengen will — geprueft, aber noch nicht
    /// zur Quelle uebertragen.
    ///
    /// Fahrausgaenge stehen hier **nicht**: sie haengen am [`Fahrstand`] ihres
    /// Paares. Ein einzelner Sollwert je Richtung waere die Verriegelung, die
    /// dieses Crate gerade nicht haben will.
    soll: BTreeMap<DatenpunktId, Sollstand>,
    /// Die gegenlaeufigen Paare, wie die Bedien-Welt sie zuletzt geschickt hat.
    fahrpaare: Fahrpaare,
    /// Die Bereiche der Analogausgaenge, wie die Bedien-Welt sie zuletzt
    /// geschickt hat. Sicherheitsregel 5 haengt an ihnen — und zugleich die
    /// Auskunft, welcher Datenpunkt ueberhaupt ein Analogausgang ist.
    grenzen: Analoggrenzen,
    /// Je Paar ein Stand, in der Reihenfolge von [`Fahrpaare::alle`].
    ///
    /// Als `Vec` und nicht als Karte: die Nummer kommt aus dem Verzeichnis der
    /// Paare, und im Takt soll kein Schluessel verglichen werden muessen.
    fahrstaende: Vec<Fahrstand>,
}

impl Sicherheitsschicht {
    /// Nimmt das Schreibrecht per Wert entgegen. Danach besitzt es niemand
    /// sonst mehr — `Schreibrecht` ist nicht klonbar.
    pub fn neu(recht: Schreibrecht) -> Self {
        Self {
            recht,
            soll: BTreeMap::new(),
            fahrpaare: Fahrpaare::leer(),
            grenzen: Analoggrenzen::leer(),
            fahrstaende: Vec::new(),
        }
    }

    /// Prueft einen Befehl und uebernimmt ihn in den Sollzustand.
    ///
    /// Hier werden erzwungen — und nirgendwo sonst:
    ///
    /// - Richtungsverriegelung gegenlaeufiger Ausgaenge
    /// - Umschaltpause von mindestens 500 ms vor Richtungswechsel
    /// - Abschaltgrenze je Fahrbewegung
    /// - Grenzwerte bei Analogausgaengen (Phase 5)
    ///
    /// # Warum die Gegenwart hereingereicht wird
    ///
    /// Zwei der drei Fahrregeln sind Fristen. Wuerde die Schicht dafuer selbst
    /// die Systemuhr befragen, liesse sich keine von beiden pruefen, ohne sie
    /// abzuwarten — eine Abschaltgrenze von zwei Minuten haette dann
    /// entweder keinen Test oder einen, der zwei Minuten dauert. Der Zyklus
    /// misst einmal je Takt und reicht denselben Augenblick an alles weiter,
    /// was ihn braucht.
    pub fn anwenden(&mut self, befehl: Befehl, jetzt: Instant) -> Result<(), Sicherheitsfehler> {
        match befehl {
            // Ein Schaltausgang haelt einen Zustand, er fuehrt keine Bewegung
            // aus. Ihn nach einer Stoerung wieder auf den befohlenen Wert zu
            // bringen, stellt her, was der Nutzer zuletzt wollte — mehr
            // passiert nicht. Siehe [`Wiederaufnahme`].
            //
            // Fuer einen **Analogausgang** gilt dasselbe: er haelt einen Pegel,
            // er faehrt nicht. Was ihn vom Schaltausgang unterscheidet, ist
            // allein Sicherheitsregel 5, und die steht in `wert_pruefen`.
            Befehl::Schalten { datenpunkt, wert } => {
                self.nicht_gebunden(&datenpunkt)?;
                let geprueft = self.wert_pruefen(&datenpunkt, wert)?;
                self.soll_setzen(datenpunkt, geprueft, Wiederaufnahme::Erlaubt);
                Ok(())
            }
            // Dasselbe wie ein Schaltbefehl, nur dass der Zielwert erst hier
            // entsteht — aus dem Sollzustand, wie er in diesem Augenblick ist.
            //
            // **Deshalb steht das Umschalten hier und nicht bei seiner
            // Quelle.** Wer das Gegenteil beim Erzeugen des Befehls
            // ausrechnete, rechnete gegen einen Stand, der bis zum Anwenden
            // schon ein anderer sein kann: zwei Bedienstellen, die kurz
            // hintereinander umschalten, hoben sich dann gegenseitig auf,
            // statt sich zu folgen. In der Reihenfolge der Befehlsqueue
            // aufgeloest, folgt jeder Druck dem vorigen.
            //
            // Fuer die Wiederaufnahme gilt nichts anderes als beim Schalten:
            // herausgekommen ist ein gehaltener Zustand, keine Bewegung.
            Befehl::Umschalten { datenpunkt } => {
                self.nicht_gebunden(&datenpunkt)?;
                // Das Gegenteil von 47,3 % gibt es nicht. Ein Analogausgang
                // hat keinen zweiten Zustand, zwischen dem sich wechseln
                // liesse — „aus und wieder an" waere eine Erfindung dieser
                // Schicht, und ausgerechnet sie darf nichts erfinden.
                //
                // Abgelehnt und nicht stillschweigend uebergangen: ein
                // Wandtaster, den jemand auf einen Dimmer verknuepft hat, soll
                // sagen, warum er nichts tut.
                let umgekehrt = match self.sollwert(&datenpunkt, jetzt) {
                    Wert::Digital(an) => Wert::Digital(!an),
                    Wert::Analog(_) => {
                        return Err(Sicherheitsfehler::Abgelehnt(
                            "ein Analogausgang lässt sich nicht umschalten — \
                             er braucht einen Wert",
                        ))
                    }
                };
                self.soll_setzen(datenpunkt, umgekehrt, Wiederaufnahme::Erlaubt);
                Ok(())
            }
            // Die Entscheidung, die [`Wiederaufnahme`] seit Auftrag 7 an dieser
            // Stelle erzwingt, lautet fuer jede Fahrbewegung **Verboten**: ein
            // Rollladen, der nach einer Stoerung von selbst weiterfaehrt, faehrt
            // in eine Lage, die niemand befohlen hat und niemand beobachtet.
            //
            // Anders als beim Schalten braucht sie dafuer keinen Vermerk am
            // Sollwert: ein Fahrstand liegt gar nicht in `soll`, und
            // `bus_gestoert` haelt jedes Paar an. Ein Vermerk, der nur einen
            // Wert annehmen kann, waere ein Feld, das nichts entscheidet —
            // `Wiederaufnahme::Erlaubt` liesse sich fuer eine Fahrt nicht
            // einmal ausfuehren, denn „weiterfahren" hiesse, eine Bewegung
            // fortzusetzen, deren Ausgangslage niemand mehr kennt.
            Befehl::Fahren {
                datenpunkt,
                fahrt,
                dauer,
            } => {
                let nummer =
                    self.fahrpaare
                        .nummer(&datenpunkt)
                        .ok_or(Sicherheitsfehler::Abgelehnt(
                            "der Datenpunkt gehört zu keinem Antrieb",
                        ))?;
                let abschaltgrenze = self.abschaltgrenze(nummer);
                self.fahrstaende[nummer].befehlen(fahrt, dauer, jetzt, abschaltgrenze);
                Ok(())
            }
            // **Diese Variante darf hier gar nicht ankommen.**
            //
            // Welche Richtung zu einer Position fuehrt, ergibt sich erst aus
            // der aktuellen Position. Die ist Fachlogik und wohnt in
            // `ha_kern::fahrstrecke`; der Zyklus loest den Befehl dort auf und
            // legt ein gewoehnliches `Befehl::Fahren` in die Queue. Diese
            // Schicht kennt keine Positionen und soll keine kennen — sie
            // erzwingt Grenzen, sie steuert nicht.
            //
            // Der Zweig steht trotzdem da und lehnt ab, statt zu raten: kommt
            // der Befehl doch hier an, ist im Zyklus etwas falsch verdrahtet,
            // und stillschweigend nichts zu tun waere ein Antrieb, der auf
            // Befehle nicht reagiert. Die Ablehnung wird gezaehlt und faellt
            // auf.
            Befehl::FahrenNach { .. } => Err(Sicherheitsfehler::Abgelehnt(
                "eine Zielposition wird vor der Sicherheitsschicht aufgelöst, \
                 nicht in ihr — das ist ein Fehler im Buszyklus",
            )),
        }
    }

    /// Weist Befehle ab, die einen Fahrausgang wie einen Schaltausgang
    /// behandeln.
    ///
    /// # Warum das eine Sicherheitsregel ist und keine Bequemlichkeit
    ///
    /// Die Verriegelung sitzt im [`Fahrstand`] des Paares. Ein `Schalten` auf
    /// einen einzelnen seiner beiden Ausgaenge ginge daran vorbei — es wuerde
    /// den Gegenausgang nicht kennen und koennte ihn deshalb nicht ausschalten.
    /// Zwei gegenlaeufige Ausgaenge waeren zugleich aktiv, und zwar ueber einen
    /// ganz gewoehnlichen Bedienpfad: das Panel, eine Verknuepfung, das
    /// Einmessen unter der Kanaladresse.
    ///
    /// Genau deshalb muessen die Paare der Schicht **vor** jedem Befehl bekannt
    /// sein und nicht erst mit ihm ankommen.
    fn nicht_gebunden(&self, datenpunkt: &DatenpunktId) -> Result<(), Sicherheitsfehler> {
        if self.fahrpaare.gebunden(datenpunkt) {
            return Err(Sicherheitsfehler::Abgelehnt(
                "der Ausgang gehört zu einem Antrieb und lässt sich nur fahren, nicht schalten",
            ));
        }
        Ok(())
    }

    /// **Sicherheitsregel 5**, erste Haelfte: welcher Wert auf welchen Ausgang
    /// ueberhaupt gehoert.
    ///
    /// Hier wird abgewiesen, gekappt wird in [`Sicherheitsschicht::sollwert`].
    /// Die Aufteilung ist Absicht und keine Umstaendlichkeit:
    ///
    /// - **Abweisen** kann nur, wer einen Befehl vor sich hat. Es gehoert
    ///   hierher, weil der Bediener eine Antwort bekommen soll.
    /// - **Kappen** muss in jedem Takt geschehen, auch ohne Befehl. Wuerde nur
    ///   hier gekappt, stuende ein Sollwert von gestern weiter am Ausgang,
    ///   nachdem der Nutzer die Grenzen enger gestellt hat.
    ///
    /// # Die drei Faelle
    ///
    /// Ein Analogwert auf einem Ausgang **ohne eingetragene Grenzen** wird
    /// abgewiesen. Das ist die Antwort auf die Frage, die Sicherheitsregel 5
    /// offen laesst — siehe [`ha_kern::analog`], „Was ohne eingetragene Grenzen
    /// gilt".
    ///
    /// Ein Analogwert auf einem **Schaltausgang** und ein digitaler Wert auf
    /// einem **Analogausgang** werden ebenfalls abgewiesen. Beides waere ein
    /// Wert, den die Quelle nicht schreiben kann; ihn bis dorthin laufen zu
    /// lassen, hiesse, den Fehler erst am Bus zu bemerken — und zwar in jedem
    /// Takt neu, weil der Sollwert stehen bliebe.
    fn wert_pruefen(
        &self,
        datenpunkt: &DatenpunktId,
        wert: Wert,
    ) -> Result<Wert, Sicherheitsfehler> {
        match (wert, self.grenzen.ist_analog(datenpunkt)) {
            (Wert::Digital(_), false) => Ok(wert),
            (Wert::Analog(_), true) => match self.grenzen.grenze(datenpunkt) {
                Some(_) => Ok(wert),
                None => Err(Sicherheitsfehler::Abgelehnt(
                    "für diesen Analogausgang sind keine Grenzwerte eingetragen — \
                     ohne sie nimmt er keinen Wert an",
                )),
            },
            (Wert::Analog(_), false) => Err(Sicherheitsfehler::Abgelehnt(
                "dieser Ausgang führt keinen Analogwert",
            )),
            (Wert::Digital(_), true) => Err(Sicherheitsfehler::Abgelehnt(
                "dieser Ausgang führt einen Analogwert und lässt sich nicht schalten",
            )),
        }
    }

    /// Die Hoechstdauer einer Fahrt dieses Paares.
    ///
    /// `Duration::ZERO` fuer eine Nummer, die es nicht gibt: dann faehrt nichts.
    /// Vorkommen kann das nicht — die Nummer stammt aus dem Verzeichnis der
    /// Paare —, und wenn doch, ist Stillstand die richtige Antwort.
    fn abschaltgrenze(&self, nummer: usize) -> Duration {
        self.fahrpaare
            .paar(nummer)
            .map(|paar| paar.abschaltgrenze)
            .unwrap_or(Duration::ZERO)
    }

    /// Traegt einen geprueften Sollwert ein. Allokiert nur beim ersten Mal je
    /// Datenpunkt — der Aufruf steht im Takt.
    fn soll_setzen(
        &mut self,
        datenpunkt: DatenpunktId,
        wert: Wert,
        wiederaufnahme: Wiederaufnahme,
    ) {
        let stand = Sollstand {
            wert,
            wiederaufnahme,
        };
        match self.soll.get_mut(&datenpunkt) {
            Some(vorhanden) => *vorhanden = stand,
            None => {
                self.soll.insert(datenpunkt, stand);
            }
        }
    }

    /// Der Wert, den ein Ausgang fuehren soll.
    ///
    /// Ohne Befehl gilt **aus**. Das ist Sicherheitsregel 4: Ausgaenge starten
    /// aus, nicht in einem zufaelligen oder uebernommenen Zustand. Der Zyklus
    /// schreibt diesen Wert in jedem Takt hinunter — auch unveraendert. Das
    /// treibt einen Ausgang, den niemand befohlen hat, aktiv nach aus, statt
    /// darauf zu vertrauen, dass die Klemme schon aus sein wird.
    ///
    /// # Hier greifen alle drei Fahrregeln
    ///
    /// Fuer einen Ausgang, der zu einem Antrieb gehoert, kommt die Antwort
    /// allein aus dem [`Fahrstand`] seines Paares — nie aus `soll`. Damit ist
    /// dieser Aufruf die Stelle, an der die Verriegelung wirkt: er kann fuer
    /// beide Ausgaenge eines Paares nicht zugleich `true` liefern, weil eine
    /// Richtung nicht zwei sein kann. Umschaltpause und Abschaltgrenze
    /// verschieben und beenden das Zeitfenster, in dem er ueberhaupt `true`
    /// sagt.
    ///
    /// Weil der Zyklus in **jedem** Takt schreibt, ist die Abschaltgrenze
    /// damit auch ohne eigenen Ausloeser wirksam: nach Ablauf sagt dieser
    /// Aufruf aus, und der naechste Takt traegt es zur Klemme.
    ///
    /// # Und hier greift Sicherheitsregel 5
    ///
    /// Aus demselben Grund. Ein Analogausgang bekommt seinen Wert hier
    /// **gekappt**, in jedem Takt neu — nicht einmalig beim Befehl. Der
    /// Unterschied faellt genau dann auf, wenn jemand die Grenzen enger stellt,
    /// waehrend der Ausgang steht: der naechste Takt traegt den engeren Wert
    /// zur Klemme, ohne dass jemand etwas befehlen muesste.
    ///
    /// Ohne Befehl fuehrt ein Analogausgang seinen
    /// [`Ruhewert`](ha_kern::analog::Analoggrenze::ruhewert) — die gekappte
    /// Null, also Regel 4 und Regel 5 zusammen.
    ///
    /// Ein Analogausgang **ohne brauchbare Grenze** fuehrt `Analog(0)`. Er hat
    /// keinen Bereich, in den sich kappen liesse, und `Digital(false)` waere
    /// hier die falsche Art von Wert — die Quelle kann es an einem Analogkanal
    /// nicht schreiben.
    pub fn sollwert(&self, id: &DatenpunktId, jetzt: Instant) -> Wert {
        if self.fahrpaare.gebunden(id) {
            let bestromt = self.fahrpaare.nummer(id).and_then(|nummer| {
                let richtung = self.fahrstaende[nummer].bestromt(jetzt, self.abschaltgrenze(nummer))?;
                let paar = self.fahrpaare.paar(nummer)?;
                Some(match richtung {
                    Fahrtrichtung::Auf => &paar.auf,
                    Fahrtrichtung::Ab => &paar.ab,
                })
            });
            return Wert::Digital(bestromt == Some(id));
        }

        if self.grenzen.ist_analog(id) {
            let Some(grenze) = self.grenzen.grenze(id) else {
                return Wert::Analog(Tausendstel::NULL);
            };
            let befohlen = match self.soll.get(id).map(|stand| stand.wert) {
                Some(Wert::Analog(wert)) => wert,
                // Kein Befehl — oder ein digitaler Sollwert, der noch aus der
                // Zeit stammt, bevor dieser Kanal ein Analogausgang war. Beides
                // heisst hier dasselbe: es liegt nichts vor, was gelten koennte.
                Some(Wert::Digital(_)) | None => Tausendstel::NULL,
            };
            return Wert::Analog(grenze.kappen(befohlen));
        }

        self.soll
            .get(id)
            .map(|stand| stand.wert)
            .unwrap_or(Wert::Digital(false))
    }

    /// Uebernimmt die gegenlaeufigen Paare aus einem neuen Konfigurationsstand.
    ///
    /// **Jede Umkonfiguration haelt jeden Antrieb an.** Aus demselben Grund,
    /// aus dem das Anlegen einer Verknuepfung nie ein Licht schaltet: was der
    /// Nutzer beim Speichern gerade tat, war Konfigurieren und nicht Bedienen.
    ///
    /// Ein Paar, das es vorher schon gab, bringt seinen Stop mit. Sonst duerfte
    /// die Gegenrichtung unmittelbar nach dem Speichern anziehen — die
    /// Umschaltpause waere dann keine Zusage mehr, sondern eine, die man
    /// versehentlich uebergehen kann.
    pub fn fahrpaare_gewechselt(&mut self, neu: Fahrpaare, jetzt: Instant) {
        let mut staende = Vec::with_capacity(neu.anzahl());
        for paar in neu.alle() {
            let vorher = self.fahrpaare.nummer(&paar.auf).and_then(|nummer| {
                let abschaltgrenze = self.abschaltgrenze(nummer);
                self.fahrstaende
                    .get(nummer)
                    .and_then(|stand| stand.stromlos_seit(jetzt, abschaltgrenze))
            });
            staende.push(Fahrstand {
                zuletzt: vorher,
                ..Fahrstand::stehend(jetzt)
            });
        }

        self.fahrpaare = neu;
        self.fahrstaende = staende;

        // Ein Datenpunkt, der jetzt zu einem Antrieb gehoert, darf keinen alten
        // Schalt-Sollwert behalten: er wuerde nie wieder gelesen, aber er stuende
        // wieder da, sobald jemand das Geraet aufloest.
        let paare = &self.fahrpaare;
        self.soll.retain(|id, _| !paare.gebunden(id));
    }

    /// Uebernimmt die Bereiche der Analogausgaenge aus einem neuen
    /// Konfigurationsstand.
    ///
    /// **Hier wird nichts angehalten und nichts zurueckgesetzt**, anders als
    /// bei [`Sicherheitsschicht::fahrpaare_gewechselt`]. Der Unterschied ist
    /// kein Versehen: ein Antrieb faehrt, und eine Bewegung, die niemand mehr
    /// beobachtet, muss enden. Ein Analogausgang haelt einen Pegel — ihn beim
    /// Speichern der Konfiguration auf null zu ziehen, hiesse, dass jede
    /// Aenderung an irgendeiner Stelle der Anlage das Licht ausmacht.
    ///
    /// Was ein enger gewordener Bereich mit einem stehenden Sollwert macht,
    /// entscheidet [`Sicherheitsschicht::sollwert`] im naechsten Takt: er kappt
    /// ihn. Der Ausgang faehrt also von selbst in den neuen Bereich, ohne dass
    /// jemand etwas befehlen muss.
    ///
    /// Ein Datenpunkt, der **kein** Analogausgang mehr ist, verliert seinen
    /// Sollwert. Sonst stuende ein Analogwert in `soll`, den `sollwert` als
    /// digitalen Ausgang ausliefern wuerde — und die Quelle bekaeme an einem
    /// Bitkanal einen Wert, den sie nicht schreiben kann.
    pub fn grenzen_gewechselt(&mut self, neu: Analoggrenzen) {
        let vorher_analog: Vec<DatenpunktId> = self
            .soll
            .keys()
            .filter(|id| self.grenzen.ist_analog(id) && !neu.ist_analog(id))
            .cloned()
            .collect();
        for id in vorher_analog {
            self.soll.remove(&id);
        }

        self.grenzen = neu;
    }

    /// Nimmt entgegen, was die Quelle meldet, und legt es ins Zustandsabbild.
    ///
    /// Laeuft ueber diese Schicht, weil sie das Schreibrecht haelt — und weil
    /// ab Phase 2 hier Meldungen ausgewertet werden, die Sicherheitsregeln
    /// ausloesen (Abschaltgrenze, Windsensor).
    ///
    /// **Was hier ankommt, ist bei digitalen Ausgaengen kein Messwert.** Die
    /// Klemme spiegelt ihr eigenes Prozessabbild zurueck: sie bestaetigt, dass
    /// das Bit angekommen ist, nicht dass die Lampe brennt oder der Motor
    /// dreht. Der "Ist"-Wert eines Ausgangs heisst deshalb genau "befohlen und
    /// zum Bus uebertragen". Kabelbruch hinter der Klemme, defektes
    /// Leuchtmittel oder klebendes Relais bleiben unsichtbar. Wer daraus
    /// spaeter eine Anzeige baut, darf keine Rueckmeldung vortaeuschen, die es
    /// nicht gibt — echte Rueckmeldung braucht einen eigenen Eingang, der den
    /// Stromfluss oder die Endlage meldet.
    ///
    /// Bei Eingaengen ist der Wert dagegen das, was die Anlage liefert.
    pub fn rueckmeldung(&mut self, abbild: &mut Zustandsabbild, id: &DatenpunktId, wert: Wert) {
        abbild.schreiben(&mut self.recht, id, wert);
    }

    /// Raeumt auf, nachdem der Nutzer die Konfiguration geaendert hat.
    ///
    /// Datenpunkte, die es in der neuen Zuordnung nicht mehr gibt, verlieren
    /// ihren Sollwert und ihren Eintrag im Zustandsabbild.
    ///
    /// Das ist Sicherheitsregel 4 nach einer Umbenennung: benennt der Nutzer
    /// `mock.p2.k1` in `licht.kueche` um, waehrend der Ausgang an ist, faellt
    /// der Ausgang aus. Der neue Datenpunkt hat keinen Sollwert, und ohne
    /// Sollwert gilt **aus**.
    ///
    /// Das ist eine Entscheidung und kein Versehen: einen Sollwert ueber einen
    /// Identitaetswechsel mitzuschleppen hiesse, dass die Sicherheitsschicht
    /// annimmt, zwei verschieden benannte Datenpunkte seien dieselbe Sache.
    /// Spaetestens bei der Richtungsverriegelung waere diese Annahme
    /// gefaehrlich. Beim Einmessen ist das Verhalten sogar nuetzlich:
    /// Einschalten unter dem neuen Namen bestaetigt, dass die Benennung sitzt.
    pub fn zuordnung_gewechselt(&mut self, abbild: &mut Zustandsabbild, neu: &Zuordnung) {
        self.soll.retain(|id, _| neu.eintrag(id).is_some());
        abbild.behalten(&mut self.recht, |id| neu.eintrag(id).is_some());
    }

    /// Der Bus antwortet nicht mehr. Raeumt auf, was jetzt nicht mehr gilt.
    ///
    /// Zwei Dinge geschehen, und beide sind Sicherheitsregel 4 auf einen Bus
    /// angewandt, der schweigt:
    ///
    /// **Fahrbefehle verlieren ihren Sollwert.** Sofort bei der Stoerung, nicht
    /// erst bei der Rueckkehr — was schon verworfen ist, kann auch nicht mehr
    /// versehentlich wieder angewandt werden, egal ueber welchen Weg der Bus
    /// zurueckkommt. Ohne Sollwert gilt aus: beide Richtungen stromlos, der
    /// Antrieb steht. Schaltausgaenge behalten ihren Sollwert und nehmen ihn
    /// wieder an, sobald der Bus antwortet.
    ///
    /// **Alle Istwerte werden unbekannt.** Was die Klemmen zuletzt gemeldet
    /// haben, ist eine Aussage ueber die Vergangenheit. Stehen zu lassen hiesse,
    /// eingefrorene Werte zu zeigen, die aussehen wie echte — der gefaehrlichere
    /// Fehler, weil ihn niemand bemerkt. `None` heisst "unbekannt" und ist
    /// **nicht** "aus"; die Oberflaeche zeigt dafuer die Schraffur.
    ///
    /// Angehalten wird **jedes** Paar, auch eines, das gerade erst befohlen war
    /// und noch in der Umschaltpause stand. Ein wartender Fahrbefehl ist
    /// derselbe Fall wie ein laufender: er wuerde bei der Rueckkehr des Busses
    /// eine Bewegung beginnen, die niemand mehr veranlasst hat.
    pub fn bus_gestoert(&mut self, abbild: &mut Zustandsabbild, jetzt: Instant) {
        self.soll
            .retain(|_, stand| stand.wiederaufnahme == Wiederaufnahme::Erlaubt);
        let paare = &self.fahrpaare;
        for (nummer, stand) in self.fahrstaende.iter_mut().enumerate() {
            let abschaltgrenze = paare
                .paar(nummer)
                .map(|paar| paar.abschaltgrenze)
                .unwrap_or(Duration::ZERO);
            stand.anhalten(jetzt, abschaltgrenze);
        }
        abbild.behalten(&mut self.recht, |_| false);
    }

    /// Welche Richtung dieses Paar in diesem Augenblick wirklich bestromt.
    ///
    /// # Warum diese Auskunft nach oben geht
    ///
    /// Die Positionsschaetzung muss zaehlen, was **bestromt** war, nicht was
    /// befohlen war — waehrend der Umschaltpause bewegt sich nichts, und die
    /// Abschaltgrenze beendet eine Fahrt, ohne dass es sonst jemand
    /// erfaehrt. Diese Auskunft hat nur diese Schicht.
    ///
    /// Sie ist trotzdem **keine neue Befugnis**: [`Sicherheitsschicht::sollwert`]
    /// gibt dieselbe Tatsache heute schon je Datenpunkt heraus, nur
    /// umstaendlicher. Hier wird nichts entschieden und nichts geschrieben —
    /// die Schicht wiederholt, was sie in diesem Takt ohnehin ins
    /// Prozessabbild legt. Fachlogik kommt dadurch nicht herein: wer fragt,
    /// bekommt eine Richtung und keine Erlaubnis.
    pub fn bestromt(&self, nummer: usize, jetzt: Instant) -> Option<Fahrtrichtung> {
        self.fahrstaende
            .get(nummer)?
            .bestromt(jetzt, self.abschaltgrenze(nummer))
    }

    /// Der Bus wurde neu gescannt. Verwirft jeden Sollwert, dessen Kanal nicht
    /// mehr da ist oder in die andere Richtung zeigt.
    ///
    /// # Warum das sein muss
    ///
    /// Ein Sollwert kann den Bus ueberdauern — das ist gewollt: das Licht, das
    /// vor der Stoerung an war, geht danach wieder an. Er kann sogar entstehen,
    /// **bevor** der Bus je geantwortet hat, seit die Zuordnung beim Start aus
    /// dem zuletzt gespeicherten Scan kommt. Wer nach einem Stromausfall vor
    /// dem Panel steht und das Licht einschaltet, erzeugt genau das: einen
    /// Sollwert, der auf den Bus wartet.
    ///
    /// Wartet er, waehrend jemand am Schaltschrank arbeitet, dann trifft er bei
    /// der Rueckkehr womoeglich einen anderen physischen Ausgang als den
    /// gemeinten — die Klemme getauscht, umgesteckt, eine Position
    /// verschoben. Ein Befehl, den niemand mehr so gemeint hat, landet auf
    /// einem Geraet, das niemand beobachtet.
    ///
    /// Deshalb dieselbe Entscheidung wie bei den Fahrbefehlen in
    /// [`Sicherheitsschicht::bus_gestoert`]: im Zweifel verwerfen. Ohne
    /// Sollwert gilt **aus**, und wer das Licht wieder haben will, drueckt
    /// erneut — an einem Panel, das dann zeigt, was wirklich am Bus haengt.
    ///
    /// # Warum synchron im Zyklus und nicht in der Bedien-Welt
    ///
    /// Die Bedien-Welt gleicht dasselbe ab und baut daraus die neue Zuordnung,
    /// aber sie tut es **spaeter**: ihr Wachposten schaut alle 250 ms nach
    /// einem Scanergebnis. Bei 5 ms Takt liegen dazwischen rund fuenfzig Takte,
    /// in denen der Zyklus die alten Sollwerte auf den neuen Strang schreibt.
    /// Diese Luecke schliesst nur eine Pruefung, die zwischen dem Scan und dem
    /// naechsten Takt liegt — hier.
    ///
    /// Die Istwerte fallen mit derselben Pruefung weg, und zwar auch bei
    /// Eingaengen: was ein Kanal gemeldet hat, den es nicht mehr gibt, ist eine
    /// Aussage ueber eine Anlage, die es nicht mehr gibt.
    ///
    /// # Was sie **nicht** faengt
    ///
    /// Eine Klemme, die an derselben Position durch eine andere desselben Typs
    /// oder mit gleicher Kanalrichtung ersetzt wurde, behaelt ihre Adressen und
    /// damit ihre Sollwerte. Dafuer braeuchte es den Vergleich der
    /// Klemmentypen, den die Bedien-Welt gegen die Datenbank fuehrt und als
    /// Befund meldet — der Zyklus kennt keine Klemmentypen.
    pub fn bus_neu_gescannt(
        &mut self,
        abbild: &mut Zustandsabbild,
        zuordnung: &Zuordnung,
        funde: &[Kanalfund],
    ) {
        // Einmal aufgebaut statt je Sollwert durch die Funde gesucht: das laeuft
        // zwischen zwei Takten, aber ein Haus hat leicht hundert Kanaele.
        let am_bus: BTreeMap<&Kanaladresse, Leserichtung> = funde
            .iter()
            .map(|fund| (&fund.adresse, fund.richtung))
            .collect();

        let traegt_noch = |id: &DatenpunktId| {
            zuordnung
                .eintrag(id)
                .is_some_and(|eintrag| am_bus.get(&eintrag.adresse) == Some(&eintrag.richtung))
        };

        self.soll.retain(|id, _| traegt_noch(id));
        abbild.behalten(&mut self.recht, traegt_noch);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sicherheitsfehler {
    /// Der Befehl wurde von einer Sicherheitsregel abgelehnt.
    Abgelehnt(&'static str),
}

impl Sicherheitsfehler {
    /// Der Wortlaut ohne den Vorsatz „Befehl abgelehnt".
    ///
    /// Damit reist der Grund aus dem Takt heraus, **ohne dass etwas angelegt
    /// wird**: er steht im Programmtext, und was hier herauskommt, ist ein
    /// Zeiger darauf. Siehe `ha_kern::ablehnung`.
    pub fn grund(&self) -> &'static str {
        match self {
            Self::Abgelehnt(grund) => grund,
        }
    }
}

impl fmt::Display for Sicherheitsfehler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Abgelehnt(grund) => write!(f, "Befehl abgelehnt: {grund}"),
        }
    }
}

impl Error for Sicherheitsfehler {}

#[cfg(test)]
mod tests {
    use super::*;

    use ha_kern::zustandsabbild::kern_starten;

    /// Irgendein Augenblick — fuer alles, was mit den Fristen nichts zu tun
    /// hat. Die Fahrtests rechnen selbst und messen nie.
    fn jetzt() -> Instant {
        Instant::now()
    }

    #[test]
    fn ausgang_ohne_befehl_ist_aus() {
        let (_abbild, recht) = kern_starten();
        let sicherheit = Sicherheitsschicht::neu(recht);

        assert_eq!(
            sicherheit.sollwert(&DatenpunktId::neu("nie.befohlen"), jetzt()),
            Wert::Digital(false)
        );
    }

    #[test]
    fn befehl_wird_zum_sollwert() {
        let (_abbild, recht) = kern_starten();
        let mut sicherheit = Sicherheitsschicht::neu(recht);
        let id = DatenpunktId::neu("licht.kueche");

        assert_eq!(
            sicherheit.anwenden(
                Befehl::Schalten {
                    datenpunkt: id.clone(),
                    wert: Wert::Digital(true),
                },
                jetzt()
            ),
            Ok(())
        );
        assert_eq!(sicherheit.sollwert(&id, jetzt()), Wert::Digital(true));

        assert_eq!(
            sicherheit.anwenden(
                Befehl::Schalten {
                    datenpunkt: id.clone(),
                    wert: Wert::Digital(false),
                },
                jetzt()
            ),
            Ok(())
        );
        assert_eq!(sicherheit.sollwert(&id, jetzt()), Wert::Digital(false));
    }

    /// Der Wandschalter: umschalten kehrt den Sollwert um. Ohne vorherigen
    /// Befehl gilt aus, der erste Druck macht also an.
    #[test]
    fn umschalten_kehrt_den_sollwert_um() {
        let (_abbild, recht) = kern_starten();
        let mut sicherheit = Sicherheitsschicht::neu(recht);
        let id = DatenpunktId::neu("licht.flur");

        assert_eq!(sicherheit.sollwert(&id, jetzt()), Wert::Digital(false));

        for erwartet in [true, false, true] {
            assert_eq!(
                sicherheit.anwenden(
                    Befehl::Umschalten {
                        datenpunkt: id.clone(),
                    },
                    jetzt()
                ),
                Ok(())
            );
            assert_eq!(sicherheit.sollwert(&id, jetzt()), Wert::Digital(erwartet));
        }
    }

    /// Der Grund, warum das Umschalten eine eigene Befehlsvariante ist: es wird
    /// **beim Anwenden** aufgeloest, in der Reihenfolge der Queue. Panel und
    /// Wandschalter folgen einander damit, statt sich aufzuheben.
    #[test]
    fn umschalten_folgt_dem_befehl_davor() {
        let (_abbild, recht) = kern_starten();
        let mut sicherheit = Sicherheitsschicht::neu(recht);
        let id = DatenpunktId::neu("licht.flur");

        // Das Panel schaltet ein.
        sicherheit
            .anwenden(
                Befehl::Schalten {
                    datenpunkt: id.clone(),
                    wert: Wert::Digital(true),
                },
                jetzt(),
            )
            .expect("Phase 1 lehnt nichts ab");

        // Der Wandschalter kommt danach und sieht den frischen Stand.
        sicherheit
            .anwenden(
                Befehl::Umschalten {
                    datenpunkt: id.clone(),
                },
                jetzt(),
            )
            .expect("Phase 1 lehnt nichts ab");

        assert_eq!(
            sicherheit.sollwert(&id, jetzt()),
            Wert::Digital(false),
            "das Umschalten hat gegen einen veralteten Stand gerechnet"
        );
    }

    /// Auch ein umgeschalteter Ausgang haelt nur einen Zustand — er darf eine
    /// Stoerung ueberdauern wie jeder Schaltausgang.
    #[test]
    fn ein_umschaltbefehl_darf_wieder_aufgenommen_werden() {
        let (_abbild, recht) = kern_starten();
        let mut sicherheit = Sicherheitsschicht::neu(recht);
        let id = DatenpunktId::neu("licht.flur");

        sicherheit
            .anwenden(
                Befehl::Umschalten {
                    datenpunkt: id.clone(),
                },
                jetzt(),
            )
            .expect("Phase 1 lehnt nichts ab");

        assert_eq!(
            sicherheit.soll.get(&id).map(|stand| stand.wiederaufnahme),
            Some(Wiederaufnahme::Erlaubt)
        );
    }

    /// Ein Befehl allein aendert das Zustandsabbild nicht. Was dort steht,
    /// kommt von der Quelle zurueck — nicht aus dem Wunsch der Bedien-Welt.
    #[test]
    fn befehl_allein_faelscht_das_abbild_nicht() {
        let (mut abbild, recht) = kern_starten();
        let mut sicherheit = Sicherheitsschicht::neu(recht);
        let id = DatenpunktId::neu("licht.kueche");

        assert_eq!(
            sicherheit.anwenden(
                Befehl::Schalten {
                    datenpunkt: id.clone(),
                    wert: Wert::Digital(true),
                },
                jetzt()
            ),
            Ok(())
        );
        assert_eq!(abbild.lesen(&id), None);

        sicherheit.rueckmeldung(&mut abbild, &id, Wert::Digital(true));
        assert_eq!(abbild.lesen(&id), Some(Wert::Digital(true)));
    }

    /// Sicherheitsregel 4 nach einer Umbenennung: der neue Name startet aus,
    /// und der alte Zustand bleibt nicht als Geist stehen.
    #[test]
    fn umbenannter_ausgang_faellt_in_den_definierten_zustand() {
        use ha_kern::datenpunkt::{Kanaladresse, Leserichtung, QuellenId};
        use ha_kern::zuordnung::Eintrag;

        let (mut abbild, recht) = kern_starten();
        let mut sicherheit = Sicherheitsschicht::neu(recht);
        let alt = DatenpunktId::neu("mock.p2.k1");
        let neu = DatenpunktId::neu("licht.kueche");

        // Beim Einmessen unter der Adresse eingeschaltet.
        assert_eq!(
            sicherheit.anwenden(
                Befehl::Schalten {
                    datenpunkt: alt.clone(),
                    wert: Wert::Digital(true),
                },
                jetzt()
            ),
            Ok(())
        );
        sicherheit.rueckmeldung(&mut abbild, &alt, Wert::Digital(true));
        assert_eq!(sicherheit.sollwert(&alt, jetzt()), Wert::Digital(true));

        // Derselbe Kanal, jetzt benannt.
        let mut zuordnung = Zuordnung::leer();
        zuordnung.aufnehmen(
            neu.clone(),
            Eintrag {
                quelle: QuellenId::neu("mock"),
                adresse: Kanaladresse::neu("mock.p2.k1"),
                richtung: Leserichtung::Ausgang,
            },
        );
        sicherheit.zuordnung_gewechselt(&mut abbild, &zuordnung);

        assert_eq!(sicherheit.sollwert(&alt, jetzt()), Wert::Digital(false));
        assert_eq!(sicherheit.sollwert(&neu, jetzt()), Wert::Digital(false));
        assert_eq!(abbild.lesen(&alt), None);
    }

    /// Was ein Befehl fuer die Wiederaufnahme bedeutet, wird beim Anwenden
    /// entschieden — nicht spaeter geraten.
    #[test]
    fn ein_schaltbefehl_darf_wieder_aufgenommen_werden() {
        let (_abbild, recht) = kern_starten();
        let mut sicherheit = Sicherheitsschicht::neu(recht);
        let id = DatenpunktId::neu("licht.kueche");

        sicherheit
            .anwenden(
                Befehl::Schalten {
                    datenpunkt: id.clone(),
                    wert: Wert::Digital(true),
                },
                jetzt(),
            )
            .expect("Phase 1 lehnt nichts ab");

        assert_eq!(
            sicherheit.soll.get(&id).map(|stand| stand.wiederaufnahme),
            Some(Wiederaufnahme::Erlaubt)
        );
    }

    /// Der Kern von Punkt 5 des Auftrags: nach einer Busstoerung nimmt ein
    /// Schaltausgang seinen Sollwert wieder an — eine Fahrbewegung **nie**.
    #[test]
    fn eine_fahrbewegung_wird_nach_einer_stoerung_nicht_wieder_aufgenommen() {
        let start = jetzt();
        let (mut sicherheit, mut abbild) = fahren::anlage(start);
        let licht = DatenpunktId::neu("licht.kueche");

        sicherheit
            .anwenden(
                Befehl::Schalten {
                    datenpunkt: licht.clone(),
                    wert: Wert::Digital(true),
                },
                start,
            )
            .expect("ein gewoehnlicher Schaltausgang");
        fahren::fahren(&mut sicherheit, Fahrt::Ab, start).expect("das Paar steht");
        sicherheit.rueckmeldung(&mut abbild, &licht, Wert::Digital(true));

        let stoerung = start + Duration::from_secs(2);
        assert_eq!(fahren::ausgaenge(&sicherheit, stoerung), (false, true));

        sicherheit.bus_gestoert(&mut abbild, stoerung);

        assert_eq!(
            sicherheit.sollwert(&licht, stoerung),
            Wert::Digital(true),
            "das Licht soll wieder angehen, wenn der Bus zurueckkommt"
        );
        assert_eq!(
            fahren::ausgaenge(&sicherheit, stoerung + Duration::from_secs(10)),
            (false, false),
            "der Rollladen faehrt nach der Stoerung von selbst weiter"
        );
        // Und die Istwerte sind fort: was der Bus zuletzt meldete, gilt nicht
        // mehr.
        assert_eq!(abbild.lesen(&licht), None);
    }

    /// **Sicherheitsregel 5.** Jeder Test hier wird rot, wenn genau eine Zeile
    /// der Regel verschwindet — das ist der Zweck der Aufteilung.
    mod grenzwerte {
        use super::*;

        use ha_kern::analog::{Analogausgang, Analoggrenzen};
        use ha_kern::datenpunkt::Tausendstel;

        fn dimmer() -> DatenpunktId {
            DatenpunktId::neu("dimmer.wohnen")
        }

        fn prozent(ganze: i32) -> Wert {
            Wert::Analog(Tausendstel::aus_ganzen(ganze))
        }

        /// Eine Anlage mit genau einem Analogausgang und dem Bereich `min..max`
        /// in ganzen Prozent.
        fn anlage(min: i32, max: i32) -> Sicherheitsschicht {
            let (_abbild, recht) = kern_starten();
            let mut sicherheit = Sicherheitsschicht::neu(recht);
            sicherheit.grenzen_gewechselt(Analoggrenzen::neu(vec![Analogausgang {
                datenpunkt: dimmer(),
                min: Tausendstel::aus_ganzen(min),
                max: Tausendstel::aus_ganzen(max),
            }]));
            sicherheit
        }

        fn stellen(
            sicherheit: &mut Sicherheitsschicht,
            wert: Wert,
        ) -> Result<(), Sicherheitsfehler> {
            sicherheit.anwenden(
                Befehl::Schalten {
                    datenpunkt: dimmer(),
                    wert,
                },
                jetzt(),
            )
        }

        /// Die Antwort auf die Frage, die Regel 5 offen laesst. Ohne die
        /// Abweisung in `wert_pruefen` faehrt ein Ausgang, den niemand
        /// eingerichtet hat, auf jeden Wert, den irgendein Client schickt.
        #[test]
        fn ohne_grenzen_nimmt_ein_analogausgang_keinen_wert_an() {
            let (_abbild, recht) = kern_starten();
            let mut sicherheit = Sicherheitsschicht::neu(recht);
            // Bekannt als Analogausgang, aber mit unbrauchbarem Bereich —
            // genau das, was `ha_api::analoggrenzen_aufbauen` hinunterreicht,
            // wenn in der Datenbank keine Grenzen stehen.
            sicherheit.grenzen_gewechselt(Analoggrenzen::neu(vec![Analogausgang {
                datenpunkt: dimmer(),
                min: Tausendstel::neu(1),
                max: Tausendstel::NULL,
            }]));

            let fehler = stellen(&mut sicherheit, prozent(50)).expect_err("ohne Grenzen kein Wert");
            assert!(
                fehler.grund().contains("keine Grenzwerte"),
                "der Grund nennt nicht, was fehlt: {fehler}"
            );

            // Und er steht auf null, nicht auf dem befohlenen Wert.
            assert_eq!(
                sicherheit.sollwert(&dimmer(), jetzt()),
                Wert::Analog(Tausendstel::NULL)
            );
        }

        /// „Hart begrenzt" heisst kappen und nicht abweisen: wer 150 %
        /// befiehlt, bekommt das Maximum und keinen stehengebliebenen Ausgang.
        #[test]
        fn ein_wert_ueber_der_grenze_wird_auf_die_grenze_gekappt() {
            let mut sicherheit = anlage(20, 80);

            stellen(&mut sicherheit, prozent(150)).expect("der Befehl gilt");
            assert_eq!(
                sicherheit.sollwert(&dimmer(), jetzt()),
                prozent(80),
                "die obere Grenze haelt nicht"
            );

            stellen(&mut sicherheit, prozent(-30)).expect("der Befehl gilt");
            assert_eq!(
                sicherheit.sollwert(&dimmer(), jetzt()),
                prozent(20),
                "die untere Grenze haelt nicht"
            );

            // Dazwischen bleibt der Wert unangetastet.
            stellen(&mut sicherheit, prozent(47)).expect("der Befehl gilt");
            assert_eq!(sicherheit.sollwert(&dimmer(), jetzt()), prozent(47));
        }

        /// **Der Test, der die Aufteilung traegt.** Wuerde nur beim Anwenden
        /// gekappt und nicht in jedem Takt, stuende hier nach der
        /// Umkonfiguration weiter 80 % am Ausgang — ein Wert ausserhalb der
        /// Grenzen, die der Nutzer gerade eingetragen hat.
        #[test]
        fn enger_gewordene_grenzen_kappen_einen_stehenden_sollwert() {
            let mut sicherheit = anlage(0, 100);
            stellen(&mut sicherheit, prozent(80)).expect("der Befehl gilt");
            assert_eq!(sicherheit.sollwert(&dimmer(), jetzt()), prozent(80));

            // Der Nutzer stellt den Bereich enger. Niemand befiehlt etwas.
            sicherheit.grenzen_gewechselt(Analoggrenzen::neu(vec![Analogausgang {
                datenpunkt: dimmer(),
                min: Tausendstel::NULL,
                max: Tausendstel::aus_ganzen(60),
            }]));

            assert_eq!(
                sicherheit.sollwert(&dimmer(), jetzt()),
                prozent(60),
                "der stehende Sollwert wurde nicht nachgekappt"
            );
        }

        /// Regel 4 und Regel 5 zusammen: aus, soweit die Grenzen es zulassen.
        #[test]
        fn ohne_befehl_fuehrt_ein_analogausgang_sein_minimum() {
            let sicherheit = anlage(20, 80);
            assert_eq!(sicherheit.sollwert(&dimmer(), jetzt()), prozent(20));

            let von_null_an = anlage(0, 100);
            assert_eq!(
                von_null_an.sollwert(&dimmer(), jetzt()),
                Wert::Analog(Tausendstel::NULL)
            );
        }

        /// Ein Analogausgang ist kein Schaltausgang, und umgekehrt. Beides
        /// waere ein Wert, den die Quelle nicht schreiben kann.
        #[test]
        fn die_art_des_werts_muss_zum_ausgang_passen() {
            let mut sicherheit = anlage(0, 100);

            let fehler =
                stellen(&mut sicherheit, Wert::Digital(true)).expect_err("kein Schaltbefehl");
            assert!(
                fehler.grund().contains("Analogwert"),
                "unerwartet: {fehler}"
            );

            // Und andersherum, auf einem gewoehnlichen Schaltausgang.
            let fehler = sicherheit
                .anwenden(
                    Befehl::Schalten {
                        datenpunkt: DatenpunktId::neu("licht.kueche"),
                        wert: prozent(50),
                    },
                    jetzt(),
                )
                .expect_err("kein Analogbefehl");
            assert!(
                fehler.grund().contains("keinen Analogwert"),
                "unerwartet: {fehler}"
            );
        }

        /// Das Gegenteil von 47,3 % gibt es nicht.
        #[test]
        fn ein_analogausgang_laesst_sich_nicht_umschalten() {
            let mut sicherheit = anlage(0, 100);

            let fehler = sicherheit
                .anwenden(
                    Befehl::Umschalten {
                        datenpunkt: dimmer(),
                    },
                    jetzt(),
                )
                .expect_err("umschalten geht nicht");
            assert!(
                fehler.grund().contains("umschalten"),
                "unerwartet: {fehler}"
            );
        }

        /// Ein Kanal, der aufhoert, ein Analogausgang zu sein, nimmt seinen
        /// Sollwert mit. Sonst reichte die Schicht einen Analogwert an einen
        /// Bitkanal weiter — und der Adapter weist ihn in jedem Takt neu ab.
        #[test]
        fn wer_kein_analogausgang_mehr_ist_verliert_seinen_sollwert() {
            let mut sicherheit = anlage(0, 100);
            stellen(&mut sicherheit, prozent(50)).expect("der Befehl gilt");

            sicherheit.grenzen_gewechselt(Analoggrenzen::leer());

            assert_eq!(
                sicherheit.sollwert(&dimmer(), jetzt()),
                Wert::Digital(false)
            );
        }

        /// Ein Analogausgang haelt einen Pegel, er faehrt nicht — nach einer
        /// Stoerung gilt wieder, was zuletzt befohlen war. Das ist dieselbe
        /// Entscheidung wie beim Schaltausgang und ausdruecklich **nicht** die
        /// der Fahrbewegung.
        #[test]
        fn ein_analogwert_ueberdauert_eine_busstoerung() {
            let (mut abbild, recht) = kern_starten();
            let mut sicherheit = Sicherheitsschicht::neu(recht);
            sicherheit.grenzen_gewechselt(Analoggrenzen::neu(vec![Analogausgang {
                datenpunkt: dimmer(),
                min: Tausendstel::NULL,
                max: Tausendstel::aus_ganzen(100),
            }]));
            stellen(&mut sicherheit, prozent(40)).expect("der Befehl gilt");

            sicherheit.bus_gestoert(&mut abbild, jetzt());

            assert_eq!(sicherheit.sollwert(&dimmer(), jetzt()), prozent(40));
        }
    }

    /// Die drei Sicherheitsregeln aus `docs/regeln.md`, die mit dem Rollladen zum
    /// ersten Mal gelten: Richtungsverriegelung, Umschaltpause,
    /// Abschaltgrenze.
    ///
    /// **Kein Test wartet.** Die Gegenwart ist ein Argument, also wird sie
    /// gerechnet: `start + 499 ms` ist hier eine Zeile und keine halbe Sekunde
    /// Abschaltgrenze im Testlauf.
    mod fahren {
        use super::*;

        use ha_kern::fahrpaar::Fahrpaar;

        pub const AUF: &str = "rollladen.sued.auf";
        pub const AB: &str = "rollladen.sued.ab";
        pub const ABSCHALTGRENZE: Duration = Duration::from_secs(30);
        /// Die gemessene Strecke. Liegt unter [`ABSCHALTGRENZE`], wie es sein muss.
        /// Diese Schicht rechnet nicht damit — sie steht hier, weil ein
        /// Fahrpaar ohne sie nicht vollstaendig waere.
        pub const FAHRDAUER: Duration = Duration::from_secs(20);

        /// Eine Anlage mit genau einem Rollladen.
        pub fn anlage(start: Instant) -> (Sicherheitsschicht, Zustandsabbild) {
            let (abbild, recht) = kern_starten();
            let mut sicherheit = Sicherheitsschicht::neu(recht);
            sicherheit.fahrpaare_gewechselt(paare(), start);
            (sicherheit, abbild)
        }

        pub fn paare() -> Fahrpaare {
            Fahrpaare::neu(vec![Fahrpaar {
                auf: DatenpunktId::neu(AUF),
                ab: DatenpunktId::neu(AB),
                abschaltgrenze: ABSCHALTGRENZE,
                fahrdauer: Some(FAHRDAUER),
            }])
        }

        /// Was der Zyklus in diesem Augenblick ins Prozessabbild schriebe:
        /// (auf, ab).
        pub fn ausgaenge(sicherheit: &Sicherheitsschicht, jetzt: Instant) -> (bool, bool) {
            let an = |name: &str| {
                sicherheit.sollwert(&DatenpunktId::neu(name), jetzt) == Wert::Digital(true)
            };
            (an(AUF), an(AB))
        }

        /// Der gewoehnliche Fahrbefehl: bis zur Endlage, ohne Totmannfrist.
        pub fn fahren(
            sicherheit: &mut Sicherheitsschicht,
            fahrt: Fahrt,
            jetzt: Instant,
        ) -> Result<(), Sicherheitsfehler> {
            fahren_mit(sicherheit, fahrt, Hoechstdauer::Voll, jetzt)
        }

        /// Der getastete Fahrbefehl: gilt nur fuer die Totmannfrist und muss
        /// nachgeschickt werden.
        pub fn tasten(
            sicherheit: &mut Sicherheitsschicht,
            fahrt: Fahrt,
            jetzt: Instant,
        ) -> Result<(), Sicherheitsfehler> {
            fahren_mit(sicherheit, fahrt, Hoechstdauer::Getastet, jetzt)
        }

        fn fahren_mit(
            sicherheit: &mut Sicherheitsschicht,
            fahrt: Fahrt,
            dauer: Hoechstdauer,
            jetzt: Instant,
        ) -> Result<(), Sicherheitsfehler> {
            sicherheit.anwenden(
                Befehl::Fahren {
                    // Das Paar wird ueber einen seiner Datenpunkte benannt,
                    // nicht ueber die Richtung — die steht in `fahrt`.
                    datenpunkt: DatenpunktId::neu(AB),
                    fahrt,
                    dauer,
                },
                jetzt,
            )
        }

        fn ms(anzahl: u64) -> Duration {
            Duration::from_millis(anzahl)
        }

        /// **Regel 1.** Ueber eine ganze Umkehrfolge hinweg, in feiner
        /// Abtastung: nie sind beide Richtungen zugleich bestromt.
        #[test]
        fn nie_sind_beide_richtungen_zugleich_aktiv() {
            let start = jetzt();
            let (mut sicherheit, _abbild) = anlage(start);

            // Ab fahren, mitten in der Fahrt umkehren, kurz darauf wieder
            // umkehren, dann anhalten.
            let umkehr = start + Duration::from_secs(5);
            let zweite_umkehr = umkehr + ms(200);
            let halt = zweite_umkehr + Duration::from_secs(3);

            fahren(&mut sicherheit, Fahrt::Ab, start).expect("das Paar steht");

            for schritt in 0..2000u64 {
                let jetzt = start + ms(schritt * 5);
                if jetzt == umkehr {
                    fahren(&mut sicherheit, Fahrt::Auf, jetzt).expect("umkehren ist erlaubt");
                }
                if jetzt == zweite_umkehr {
                    fahren(&mut sicherheit, Fahrt::Ab, jetzt).expect("umkehren ist erlaubt");
                }
                if jetzt == halt {
                    fahren(&mut sicherheit, Fahrt::Halt, jetzt).expect("anhalten ist immer");
                }

                let (auf, ab) = ausgaenge(&sicherheit, jetzt);
                assert!(
                    !(auf && ab),
                    "beide Richtungen bestromt, {:?} nach dem Start",
                    jetzt - start
                );
            }
        }

        /// **Regel 1, andere Seite.** Ein Fahrausgang ist kein Schaltausgang.
        /// Ohne diese Ablehnung liesse sich die Verriegelung ueber einen ganz
        /// gewoehnlichen Bedienpfad umgehen — Panel, Verknuepfung, Einmessen.
        #[test]
        fn ein_fahrausgang_laesst_sich_nicht_schalten() {
            let start = jetzt();
            let (mut sicherheit, _abbild) = anlage(start);

            for befehl in [
                Befehl::Schalten {
                    datenpunkt: DatenpunktId::neu(AB),
                    wert: Wert::Digital(true),
                },
                Befehl::Umschalten {
                    datenpunkt: DatenpunktId::neu(AUF),
                },
            ] {
                assert!(
                    sicherheit.anwenden(befehl.clone(), start).is_err(),
                    "{befehl:?} kam an der Verriegelung vorbei"
                );
            }

            assert_eq!(ausgaenge(&sicherheit, start), (false, false));
        }

        /// **Regel 2.** Vor dem Richtungswechsel sind beide Ausgaenge
        /// mindestens 500 ms aus.
        #[test]
        fn die_gegenrichtung_wartet_die_umschaltpause_ab() {
            let start = jetzt();
            let (mut sicherheit, _abbild) = anlage(start);

            fahren(&mut sicherheit, Fahrt::Ab, start).expect("das Paar steht");
            let umkehr = start + Duration::from_secs(5);
            assert_eq!(ausgaenge(&sicherheit, umkehr), (false, true));

            fahren(&mut sicherheit, Fahrt::Auf, umkehr).expect("umkehren ist erlaubt");

            assert_eq!(
                ausgaenge(&sicherheit, umkehr),
                (false, false),
                "die Gegenrichtung zieht im selben Augenblick an"
            );
            assert_eq!(
                ausgaenge(&sicherheit, umkehr + ms(499)),
                (false, false),
                "die Umschaltpause ist zu kurz"
            );
            assert_eq!(
                ausgaenge(&sicherheit, umkehr + ms(500)),
                (true, false),
                "nach der Pause muss die neue Richtung anziehen"
            );
        }

        /// **Regel 3.** Nach der konfigurierten Hoechstdauer ist Schluss, ohne
        /// dass jemand etwas ausloesen muesste.
        #[test]
        fn die_abschaltgrenze_schaltet_ab() {
            let start = jetzt();
            let (mut sicherheit, _abbild) = anlage(start);

            fahren(&mut sicherheit, Fahrt::Ab, start).expect("das Paar steht");

            assert_eq!(
                ausgaenge(&sicherheit, start + ABSCHALTGRENZE - ms(1)),
                (false, true)
            );
            assert_eq!(
                ausgaenge(&sicherheit, start + ABSCHALTGRENZE),
                (false, false),
                "der Ausgang bleibt ueber die Hoechstdauer hinaus bestromt"
            );
            assert_eq!(
                ausgaenge(&sicherheit, start + Duration::from_secs(3600)),
                (false, false)
            );
        }

        /// Die Abschaltgrenze zaehlt ab dem Bestromen, nicht ab dem Befehl: sonst
        /// aesse die Umschaltpause sie an.
        #[test]
        fn die_abschaltgrenze_beginnt_erst_nach_der_pause() {
            let start = jetzt();
            let (mut sicherheit, _abbild) = anlage(start);

            fahren(&mut sicherheit, Fahrt::Ab, start).expect("das Paar steht");
            let umkehr = start + Duration::from_secs(5);
            fahren(&mut sicherheit, Fahrt::Auf, umkehr).expect("umkehren ist erlaubt");

            let freigabe = umkehr + ms(500);
            assert_eq!(
                ausgaenge(&sicherheit, freigabe + ABSCHALTGRENZE - ms(1)),
                (true, false)
            );
            assert_eq!(ausgaenge(&sicherheit, freigabe + ABSCHALTGRENZE), (false, false));
        }

        /// Der gefaehrliche Fall: die Abschaltgrenze hat eben abgeschaltet,
        /// und sofort kommt die Gegenrichtung. Auch dieser Stop zaehlt.
        #[test]
        fn nach_der_abschaltgrenze_gilt_die_umschaltpause_erst_recht() {
            let start = jetzt();
            let (mut sicherheit, _abbild) = anlage(start);

            fahren(&mut sicherheit, Fahrt::Ab, start).expect("das Paar steht");
            let abgelaufen = start + ABSCHALTGRENZE;
            assert_eq!(ausgaenge(&sicherheit, abgelaufen), (false, false));

            fahren(&mut sicherheit, Fahrt::Auf, abgelaufen + ms(10)).expect("das Paar steht");

            assert_eq!(
                ausgaenge(&sicherheit, abgelaufen + ms(499)),
                (false, false),
                "die Pause rechnet ab einem Stop, den es so nie gab"
            );
            assert_eq!(ausgaenge(&sicherheit, abgelaufen + ms(500)), (true, false));
        }

        /// Ein wiederholter Befehl in dieselbe Richtung darf die Hoechstdauer
        /// nicht verlaengern — sonst haette ein Panel, das beim Gedrueckthalten
        /// nachschickt, die Regel ausgehebelt.
        #[test]
        fn ein_wiederholter_fahrbefehl_verlaengert_die_abschaltgrenze_nicht() {
            let start = jetzt();
            let (mut sicherheit, _abbild) = anlage(start);

            for schritt in 0..100u64 {
                fahren(&mut sicherheit, Fahrt::Ab, start + ms(schritt * 100))
                    .expect("derselbe Befehl noch einmal");
            }

            assert_eq!(
                ausgaenge(&sicherheit, start + ABSCHALTGRENZE - ms(1)),
                (false, true)
            );
            assert_eq!(ausgaenge(&sicherheit, start + ABSCHALTGRENZE), (false, false));
        }

        // ----- Das Totmannprinzip ---------------------------------------

        /// **Die Regel.** Ein getasteter Befehl endet von selbst, wenn der
        /// Nachschub ausbleibt.
        ///
        /// Das ist der Normalfall beim Loslassen — und der Fall, in dem ueber
        /// eine Weboberflaeche gar nichts mehr ankommen kann: WLAN weg,
        /// Browser abgestuerzt, Panel gesperrt. Ohne diese Frist fuehre der
        /// Antrieb bis zur Abschaltgrenze weiter, also hundertmal laenger
        /// als gewollt, und zwar genau dann, wenn niemand mehr hinsieht.
        #[test]
        fn ein_getasteter_befehl_endet_ohne_nachschub() {
            let start = jetzt();
            let (mut sicherheit, _abbild) = anlage(start);

            tasten(&mut sicherheit, Fahrt::Ab, start).expect("das Paar steht");

            assert_eq!(ausgaenge(&sicherheit, start), (false, true));
            assert_eq!(
                ausgaenge(&sicherheit, start + TOTMANNFRIST - ms(1)),
                (false, true)
            );
            assert_eq!(
                ausgaenge(&sicherheit, start + TOTMANNFRIST),
                (false, false),
                "ohne Nachschub muss der Antrieb von selbst stehen"
            );
            // Und er bleibt aus — nicht erst bis zur Abschaltgrenze.
            assert_eq!(
                ausgaenge(&sicherheit, start + ABSCHALTGRENZE - ms(1)),
                (false, false)
            );
        }

        /// Solange der Finger liegt, schickt die Oberflaeche nach, und der
        /// Antrieb faehrt. Alle 200 ms, wie vorgesehen — deutlich unter der
        /// Frist, damit ein verlorener Befehl nicht sofort stoppt.
        #[test]
        fn nachschub_haelt_die_fahrt_am_leben() {
            let start = jetzt();
            let (mut sicherheit, _abbild) = anlage(start);

            for schritt in 0..25u64 {
                let jetzt = start + ms(schritt * 200);
                tasten(&mut sicherheit, Fahrt::Ab, jetzt).expect("nachgeschickt");
                assert_eq!(
                    ausgaenge(&sicherheit, jetzt),
                    (false, true),
                    "bei {} ms stand der Antrieb",
                    schritt * 200
                );
            }
        }

        /// **Der Nachschub hebelt die Abschaltgrenze nicht aus.**
        ///
        /// Das ist die Stelle, an der die zwei Fristen wirklich zwei sein
        /// muessen. Wuerde ein getasteter Befehl die Abschaltgrenze
        /// mitverlaengern, haette ein Bediener, der die Taste haelt — oder ein
        /// Panel mit einem klemmenden Ereignis — sie vollstaendig ausser Kraft
        /// gesetzt. Genau davor schuetzt sie.
        #[test]
        fn der_nachschub_hebelt_die_abschaltgrenze_nicht_aus() {
            let start = jetzt();
            let (mut sicherheit, _abbild) = anlage(start);

            // Ueber die Abschaltgrenze hinaus gehalten.
            let schritte = (ABSCHALTGRENZE.as_millis() / 200) as u64 + 20;
            let mut zuletzt_gefahren = start;
            for schritt in 0..schritte {
                let jetzt = start + ms(schritt * 200);
                tasten(&mut sicherheit, Fahrt::Ab, jetzt).expect("nachgeschickt");
                if ausgaenge(&sicherheit, jetzt) == (false, true) {
                    zuletzt_gefahren = jetzt;
                }
            }

            assert!(
                zuletzt_gefahren < start + ABSCHALTGRENZE,
                "der Antrieb fuhr {} ms und damit ueber die Abschaltgrenze hinaus",
                (zuletzt_gefahren - start).as_millis()
            );
            assert_eq!(
                ausgaenge(&sicherheit, start + ABSCHALTGRENZE),
                (false, false),
                "gehaltene Taste hat die Abschaltgrenze ausgehebelt"
            );
        }

        /// Ein **getastetes Umkehren** muss seine Frist erst ab dem Anfahren
        /// bekommen, nicht ab dem Befehl.
        ///
        /// Sonst waere sie abgelaufen, bevor die Umschaltpause vorbei ist —
        /// 300 ms Frist gegen 500 ms Pause —, und der Antrieb bewegte sich bei
        /// einem getasteten Richtungswechsel **nie**. Das waere eine
        /// Sicherheitsregel, die eine Bedienung unbrauchbar macht, und der
        /// Bediener drueckte, bis er es aufgibt.
        #[test]
        fn ein_getastetes_umkehren_bekommt_seine_frist_erst_nach_der_pause() {
            let start = jetzt();
            let (mut sicherheit, _abbild) = anlage(start);

            fahren(&mut sicherheit, Fahrt::Ab, start).expect("das Paar steht");
            let umkehr = start + Duration::from_secs(5);
            tasten(&mut sicherheit, Fahrt::Auf, umkehr).expect("umkehren ist erlaubt");

            let freigabe = umkehr + UMSCHALTPAUSE;
            assert_eq!(
                ausgaenge(&sicherheit, freigabe - ms(1)),
                (false, false),
                "die Umschaltpause gilt auch fuer getastete Befehle"
            );
            assert_eq!(
                ausgaenge(&sicherheit, freigabe),
                (true, false),
                "die Totmannfrist war schon abgelaufen, als der Antrieb anfahren durfte"
            );
            assert_eq!(
                ausgaenge(&sicherheit, freigabe + TOTMANNFRIST - ms(1)),
                (true, false),
                "die getastete Fahrt bekommt ihre volle Frist erst ab dem Anfahren"
            );
            assert_eq!(
                ausgaenge(&sicherheit, freigabe + TOTMANNFRIST),
                (false, false)
            );
        }

        /// Die beiden Gesten loesen einander ab, in beide Richtungen.
        ///
        /// Wer nach dem Halten kurz antippt, will durchfahren; wer nach dem
        /// Antippen den Finger auflegt, will wieder selbst bestimmen. Beides
        /// gilt **ohne** die Abschaltgrenze neu zu starten — die laeuft
        /// weiter ab dem ersten Anfahren.
        #[test]
        fn tippen_und_halten_loesen_einander_ab() {
            let start = jetzt();
            let (mut sicherheit, _abbild) = anlage(start);

            // Gehalten, dann angetippt: die Frist faellt weg, es faehrt durch.
            tasten(&mut sicherheit, Fahrt::Ab, start).expect("das Paar steht");
            fahren(&mut sicherheit, Fahrt::Ab, start + ms(100)).expect("derselbe Antrieb");
            assert_eq!(
                ausgaenge(&sicherheit, start + Duration::from_secs(5)),
                (false, true),
                "das Antippen hat die getastete Frist nicht abgeloest"
            );
            // Aber die Abschaltgrenze zaehlt weiter ab dem ersten Anfahren.
            assert_eq!(ausgaenge(&sicherheit, start + ABSCHALTGRENZE), (false, false));

            // Angetippt, dann gehalten: die Frist gilt wieder.
            let (mut sicherheit, _abbild) = anlage(start);
            fahren(&mut sicherheit, Fahrt::Ab, start).expect("das Paar steht");
            let griff = start + Duration::from_secs(1);
            tasten(&mut sicherheit, Fahrt::Ab, griff).expect("derselbe Antrieb");
            assert_eq!(
                ausgaenge(&sicherheit, griff + TOTMANNFRIST - ms(1)),
                (false, true)
            );
            assert_eq!(
                ausgaenge(&sicherheit, griff + TOTMANNFRIST),
                (false, false),
                "der aufgelegte Finger hat die Frist nicht uebernommen"
            );
        }

        /// **Auch abwechselnd nicht.** Ein Bedienpfad, der zwischen den beiden
        /// Gesten wechselt, darf eine **laufende** Fahrt nicht verlaengern.
        ///
        /// Ohne den ersten Zweig von [`Fahrstand::fortsetzung`] waere jeder
        /// getastete Befehl nach einem gewoehnlichen ein neuer Druck: der
        /// Vorgaenger hat keine eigene Frist hinterlassen, an der er sich
        /// festhalten koennte. Abwechselnd geschickt setzte das die
        /// Abschaltgrenze alle 200 ms zurueck, und der Antrieb liefe
        /// unbegrenzt — ohne dass jemand die Absicht dazu haette.
        ///
        /// # Wo diese Zusage endet
        ///
        /// Sie gilt fuer **eine** Fahrt. Ist die Abschaltgrenze einmal
        /// gefallen und der Antrieb steht, faengt ein gewoehnlicher
        /// Fahrbefehl eine neue Fahrt an — das ist die Entscheidung aus
        /// [`nach_der_abschaltgrenze_faehrt_dieselbe_richtung_wieder_an`] und
        /// gewollt: wer „ab" drueckt, erwartet, dass etwas faehrt. Wer den
        /// Befehl in Dauerschleife schickt, bekommt damit beliebig viele
        /// Fahrten hintereinander. Dagegen schuetzt nicht diese Schicht,
        /// sondern die Endabschaltung des Antriebs — dieselbe Grenze, die
        /// `Fahrpaar::abschaltgrenze` ohnehin zieht.
        ///
        /// [`nach_der_abschaltgrenze_faehrt_dieselbe_richtung_wieder_an`]: self::nach_der_abschaltgrenze_faehrt_dieselbe_richtung_wieder_an
        #[test]
        fn abwechselnde_gesten_verlaengern_eine_laufende_fahrt_nicht() {
            let start = jetzt();
            let (mut sicherheit, _abbild) = anlage(start);

            // Bis kurz vor die Grenze abwechselnd nachschicken.
            let schritte = (ABSCHALTGRENZE.as_millis() / 200) as u64;
            for schritt in 0..schritte {
                let jetzt = start + ms(schritt * 200);
                if schritt % 2 == 0 {
                    tasten(&mut sicherheit, Fahrt::Ab, jetzt).expect("gehalten");
                } else {
                    fahren(&mut sicherheit, Fahrt::Ab, jetzt).expect("angetippt");
                }
                assert_eq!(
                    ausgaenge(&sicherheit, jetzt),
                    (false, true),
                    "bei {} ms stand der Antrieb schon",
                    schritt * 200
                );
            }

            assert_eq!(
                ausgaenge(&sicherheit, start + ABSCHALTGRENZE - ms(1)),
                (false, true)
            );
            assert_eq!(
                ausgaenge(&sicherheit, start + ABSCHALTGRENZE),
                (false, false),
                "abwechselnde Gesten haben die laufende Fahrt verlängert"
            );
        }

        /// Eine Zielposition erreicht diese Schicht nie — sie kennt keine
        /// Positionen. Kommt sie doch an, ist im Zyklus etwas falsch
        /// verdrahtet, und dann muss es auffallen statt stillschweigend nichts
        /// zu tun.
        #[test]
        fn eine_zielposition_wird_in_dieser_schicht_abgewiesen() {
            let start = jetzt();
            let (mut sicherheit, _abbild) = anlage(start);

            let fehler = sicherheit.anwenden(
                Befehl::FahrenNach {
                    datenpunkt: DatenpunktId::neu(AB),
                    ziel: 500,
                },
                start,
            );

            assert!(fehler.is_err(), "eine Zielposition gehoert hier nicht hin");
            assert_eq!(ausgaenge(&sicherheit, start), (false, false));
        }

        /// Der Fall aus dem Betrieb: die Abschaltgrenze hat abgeschaltet,
        /// und der Bediener drueckt **dieselbe** Richtung noch einmal.
        ///
        /// Ohne den Neustart traegt der Sollzustand die Richtung noch, das
        /// Zeitfenster ist aber abgelaufen — der Befehl aendert nichts, es
        /// faehrt nichts an, und das Panel wartet auf eine Rueckmeldung, die
        /// nie kommt. Am Antrieb sieht das aus wie ein Defekt.
        ///
        /// Eine Umschaltpause gilt hier **nicht**: es kehrt kein Motor um, er
        /// stand schon. Die Abschaltgrenze faengt von vorn an.
        #[test]
        fn nach_der_abschaltgrenze_faehrt_dieselbe_richtung_wieder_an() {
            let start = jetzt();
            let (mut sicherheit, _abbild) = anlage(start);

            fahren(&mut sicherheit, Fahrt::Ab, start).expect("das Paar steht");
            let abgelaufen = start + ABSCHALTGRENZE;
            assert_eq!(ausgaenge(&sicherheit, abgelaufen), (false, false));

            let erneut = abgelaufen + Duration::from_secs(2);
            fahren(&mut sicherheit, Fahrt::Ab, erneut).expect("dieselbe Richtung noch einmal");

            assert_eq!(
                ausgaenge(&sicherheit, erneut),
                (false, true),
                "der zweite Druck auf dieselbe Richtung ist ins Leere gelaufen"
            );
            assert_eq!(
                ausgaenge(&sicherheit, erneut + ABSCHALTGRENZE - ms(1)),
                (false, true),
                "die Abschaltgrenze faengt nicht von vorn an"
            );
            assert_eq!(ausgaenge(&sicherheit, erneut + ABSCHALTGRENZE), (false, false));
        }

        /// **Der schlimmste Fall dieser Regel:** ein Rollladen, der eine halbe
        /// Sekunde nach dem Stop von selbst anfaehrt.
        #[test]
        fn ein_halt_waehrend_der_pause_laesst_nichts_mehr_anfahren() {
            let start = jetzt();
            let (mut sicherheit, _abbild) = anlage(start);

            fahren(&mut sicherheit, Fahrt::Ab, start).expect("das Paar steht");
            let umkehr = start + Duration::from_secs(5);
            fahren(&mut sicherheit, Fahrt::Auf, umkehr).expect("umkehren ist erlaubt");
            fahren(&mut sicherheit, Fahrt::Halt, umkehr + ms(100)).expect("anhalten ist immer");

            for versatz in [ms(499), ms(500), ms(501), Duration::from_secs(60)] {
                assert_eq!(
                    ausgaenge(&sicherheit, umkehr + versatz),
                    (false, false),
                    "nach dem Halt ist der Rollladen von selbst angefahren"
                );
            }
        }

        /// Umkehren und wieder zurueck, beides waehrend der Pause: die zuletzt
        /// befohlene Richtung gewinnt, und die Pause laeuft weiter — sie faengt
        /// nicht bei jedem Druck von vorn an.
        #[test]
        fn waehrend_der_pause_gewinnt_der_letzte_befehl() {
            let start = jetzt();
            let (mut sicherheit, _abbild) = anlage(start);

            fahren(&mut sicherheit, Fahrt::Ab, start).expect("das Paar steht");
            let umkehr = start + Duration::from_secs(5);
            fahren(&mut sicherheit, Fahrt::Auf, umkehr).expect("umkehren ist erlaubt");
            // Es sich anders ueberlegt, mitten in der Pause.
            fahren(&mut sicherheit, Fahrt::Ab, umkehr + ms(300)).expect("zurueck ist erlaubt");

            assert_eq!(
                ausgaenge(&sicherheit, umkehr + ms(300)),
                (false, true),
                "dieselbe Richtung wie vorher — es kehrt kein Motor um, es zieht dasselbe Relais an"
            );

            // Und noch einmal umkehren: jetzt gilt die Pause ab diesem Stop.
            let dritte = umkehr + ms(400);
            fahren(&mut sicherheit, Fahrt::Auf, dritte).expect("umkehren ist erlaubt");
            assert_eq!(ausgaenge(&sicherheit, dritte + ms(499)), (false, false));
            assert_eq!(ausgaenge(&sicherheit, dritte + ms(500)), (true, false));
        }

        /// Eine Busstoerung waehrend der Pause: der wartende Fahrbefehl ist
        /// derselbe Fall wie ein laufender und wird verworfen.
        #[test]
        fn eine_busstoerung_verwirft_auch_den_wartenden_fahrbefehl() {
            let start = jetzt();
            let (mut sicherheit, mut abbild) = anlage(start);

            fahren(&mut sicherheit, Fahrt::Ab, start).expect("das Paar steht");
            let umkehr = start + Duration::from_secs(5);
            fahren(&mut sicherheit, Fahrt::Auf, umkehr).expect("umkehren ist erlaubt");

            sicherheit.bus_gestoert(&mut abbild, umkehr + ms(100));

            for versatz in [ms(500), ms(600), Duration::from_secs(60)] {
                assert_eq!(
                    ausgaenge(&sicherheit, umkehr + versatz),
                    (false, false),
                    "die Rueckkehr des Busses hat den Rollladen losfahren lassen"
                );
            }
        }

        /// Ein Konfigurationswechsel waehrend der Pause: dasselbe. Und der Stop
        /// bleibt in Erinnerung — sonst duerfte die Gegenrichtung sofort nach
        /// dem Speichern anziehen.
        #[test]
        fn eine_umkonfiguration_haelt_an_und_erhaelt_die_pause() {
            let start = jetzt();
            let (mut sicherheit, _abbild) = anlage(start);

            fahren(&mut sicherheit, Fahrt::Ab, start).expect("das Paar steht");
            let gespeichert = start + Duration::from_secs(5);
            sicherheit.fahrpaare_gewechselt(paare(), gespeichert);

            assert_eq!(
                ausgaenge(&sicherheit, gespeichert + Duration::from_secs(60)),
                (false, false),
                "das Speichern der Konfiguration hat den Rollladen weiterfahren lassen"
            );

            // Der Antrieb lief bis zum Speichern. Wer jetzt aufwaerts drueckt,
            // muss die Pause abwarten.
            fahren(&mut sicherheit, Fahrt::Auf, gespeichert).expect("das Paar steht");
            assert_eq!(
                ausgaenge(&sicherheit, gespeichert + ms(499)),
                (false, false)
            );
            assert_eq!(ausgaenge(&sicherheit, gespeichert + ms(500)), (true, false));
        }

        /// Ein Fahrbefehl an einen Datenpunkt, der zu keinem Antrieb gehoert,
        /// wird abgewiesen — er koennte sonst nur raten, was er bewegen soll.
        #[test]
        fn fahren_ohne_paar_wird_abgewiesen() {
            let start = jetzt();
            let (mut sicherheit, _abbild) = anlage(start);

            let fehler = sicherheit.anwenden(
                Befehl::Fahren {
                    datenpunkt: DatenpunktId::neu("licht.kueche"),
                    fahrt: Fahrt::Ab,
                    dauer: Hoechstdauer::Voll,
                },
                start,
            );

            assert!(fehler.is_err());
            assert_eq!(
                sicherheit.sollwert(&DatenpunktId::neu("licht.kueche"), start),
                Wert::Digital(false)
            );
        }

        /// Wird ein Ausgang zum Antrieb, verliert er seinen alten Sollwert.
        /// Sonst stuende er wieder da, sobald jemand das Geraet aufloest.
        #[test]
        fn ein_alter_schaltwert_faellt_beim_zusammenfassen_weg() {
            let start = jetzt();
            let (abbild, recht) = kern_starten();
            let mut sicherheit = Sicherheitsschicht::neu(recht);
            drop(abbild);

            sicherheit
                .anwenden(
                    Befehl::Schalten {
                        datenpunkt: DatenpunktId::neu(AB),
                        wert: Wert::Digital(true),
                    },
                    start,
                )
                .expect("noch ein gewoehnlicher Ausgang");

            sicherheit.fahrpaare_gewechselt(paare(), start);

            assert_eq!(ausgaenge(&sicherheit, start), (false, false));
            assert!(sicherheit.soll.is_empty());
        }
    }

    /// Was nach einem Scan mit den wartenden Sollwerten geschieht.
    ///
    /// Der Fall aus dem Betrieb: der Rechner kommt nach einem Stromausfall
    /// hoch, bevor die Klemmen da sind. Die Zuordnung stammt aus dem zuletzt
    /// gespeicherten Scan, der Bediener schaltet das Licht ein — und der
    /// Sollwert wartet auf einen Bus, den noch niemand gesehen hat.
    mod nach_einem_scan {
        use super::*;

        use ha_kern::datenpunkt::{Kanaladresse, Leserichtung, QuellenId};
        use ha_kern::quelle::{Kanalfund, Klemmenangabe};
        use ha_kern::zuordnung::Eintrag;

        const LICHT: &str = "licht.kueche";
        const KANAL: &str = "ethercat.p2.k1";

        fn zuordnung_mit(richtung: Leserichtung) -> Zuordnung {
            let mut zuordnung = Zuordnung::leer();
            zuordnung.aufnehmen(
                DatenpunktId::neu(LICHT),
                Eintrag {
                    quelle: QuellenId::neu("ethercat"),
                    adresse: Kanaladresse::neu(KANAL),
                    richtung,
                },
            );
            zuordnung
        }

        fn fund(adresse: &str, richtung: Leserichtung) -> Kanalfund {
            Kanalfund {
                adresse: Kanaladresse::neu(adresse),
                art: ha_kern::quelle::Kanalart::Digital,
                richtung,
                klemme: Klemmenangabe {
                    position: 2,
                    hersteller: String::from("Beckhoff"),
                    typ: String::from("EL2008"),
                    revision: 0,
                },
                kanal: 1,
            }
        }

        /// Baut eine Anlage mit einem wartenden Sollwert und einem bereits
        /// gemeldeten Istwert.
        fn wartendes_licht() -> (Sicherheitsschicht, Zustandsabbild, DatenpunktId) {
            let (mut abbild, recht) = kern_starten();
            let mut sicherheit = Sicherheitsschicht::neu(recht);
            let licht = DatenpunktId::neu(LICHT);

            sicherheit
                .anwenden(
                    Befehl::Schalten {
                        datenpunkt: licht.clone(),
                        wert: Wert::Digital(true),
                    },
                    jetzt(),
                )
                .expect("Phase 1 lehnt nichts ab");
            sicherheit.rueckmeldung(&mut abbild, &licht, Wert::Digital(true));

            (sicherheit, abbild, licht)
        }

        /// Der gute Fall: es steht noch dieselbe Klemme da. Der Sollwert gilt.
        #[test]
        fn ein_bestaetigter_kanal_behaelt_seinen_sollwert() {
            let (mut sicherheit, mut abbild, licht) = wartendes_licht();

            sicherheit.bus_neu_gescannt(
                &mut abbild,
                &zuordnung_mit(Leserichtung::Ausgang),
                &[fund(KANAL, Leserichtung::Ausgang)],
            );

            assert_eq!(
                sicherheit.sollwert(&licht, jetzt()),
                Wert::Digital(true),
                "das Licht muss angehen, sobald der Bus antwortet"
            );
        }

        /// Der Kanal ist nicht mehr am Bus — umgesteckt, ausgebaut, die Klemme
        /// an eine andere Position gewandert. Der Sollwert traefe irgendetwas.
        #[test]
        fn ein_verschwundener_kanal_verliert_seinen_sollwert() {
            let (mut sicherheit, mut abbild, licht) = wartendes_licht();

            sicherheit.bus_neu_gescannt(
                &mut abbild,
                &zuordnung_mit(Leserichtung::Ausgang),
                &[fund("ethercat.p3.k1", Leserichtung::Ausgang)],
            );

            assert_eq!(
                sicherheit.sollwert(&licht, jetzt()),
                Wert::Digital(false),
                "der Sollwert wartet weiter — auf einen Ausgang, den es nicht mehr gibt"
            );
            assert_eq!(abbild.lesen(&licht), None);
        }

        /// An derselben Adresse sitzt jetzt ein **Eingang**. Dort hinein zu
        /// schalten ergibt keinen Sinn, und der alte Ausgang ist fort.
        #[test]
        fn eine_andere_richtung_verliert_den_sollwert() {
            let (mut sicherheit, mut abbild, licht) = wartendes_licht();

            sicherheit.bus_neu_gescannt(
                &mut abbild,
                &zuordnung_mit(Leserichtung::Ausgang),
                &[fund(KANAL, Leserichtung::Eingang)],
            );

            assert_eq!(sicherheit.sollwert(&licht, jetzt()), Wert::Digital(false));
            assert_eq!(abbild.lesen(&licht), None);
        }

        /// Ein leerer Scan ist kein Grund, Sollwerte zu behalten: dann haengt
        /// gar nichts mehr am Strang, was der Datenpunkt meinen koennte.
        #[test]
        fn ein_leerer_scan_verwirft_alles() {
            let (mut sicherheit, mut abbild, licht) = wartendes_licht();

            sicherheit.bus_neu_gescannt(&mut abbild, &zuordnung_mit(Leserichtung::Ausgang), &[]);

            assert_eq!(sicherheit.sollwert(&licht, jetzt()), Wert::Digital(false));
        }
    }
}
