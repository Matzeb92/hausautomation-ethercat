//! Simulierter Bus fuer Entwicklung und Tests.
//!
//! Zweck: Frontend-Entwicklung ohne Schaltschrank und automatisierte Tests der
//! Fachlogik und der Sicherheitsregeln.
//!
//! Die Bestueckung ist frei zusammenstellbar, Ausgaenge werden angenommen und
//! zurueckgemeldet, Eingaenge lassen sich ueber einen [`Eingangsgeber`] von
//! aussen ausloesen, ueber den [`Busschalter`] laesst sich der Bus ausfallen
//! und zurueckkehren lassen, und ein [`Fahrmodell`] bewegt einen simulierten
//! Antrieb an zwei gegenlaeufigen Ausgaengen.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use ha_kern::datenpunkt::{Kanaladresse, Leserichtung, QuellenId, Tausendstel, Wert};
use ha_kern::quelle::{
    Erkennung, Geraetefund, Kanalart, Kanalfund, Klemmenangabe, Quelle, QuellenFehler,
    Quellenzustand, Scanfund,
};

/// Eine simulierte Klemme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Klemmenbestueckung {
    pub typ: String,
    pub richtung: Leserichtung,
    pub kanaele: u16,
    /// Ob die Kanaele Bits fuehren oder stufenlose Werte.
    pub art: Kanalart,
    /// Wie die Anlage dieses Geraet einordnet. Siehe [`Erkennung`].
    pub erkennung: Erkennung,
}

impl Klemmenbestueckung {
    /// Eine gewoehnliche digitale Klemme, deren Typ die Anlage kennt.
    pub fn neu(typ: impl Into<String>, richtung: Leserichtung, kanaele: u16) -> Self {
        Self {
            typ: typ.into(),
            richtung,
            kanaele,
            art: Kanalart::Digital,
            erkennung: Erkennung::Erkannt,
        }
    }

    /// Eine analoge Klemme: Temperaturen, Stellwerte, Helligkeit.
    ///
    /// Die Einheit ist die des Kanals — `"°C"` bei einer EL3204, `"%"` bei
    /// einer EL4004 — und dient allein der Anzeige. Gerechnet wird im Mock
    /// nichts: er kennt keine Rohwerte, weil er keine Klemme hat, die welche
    /// lieferte. Was hier hin- und hergeht, sind Tausendstel, also genau das,
    /// was auch oberhalb des echten Adapters unterwegs ist.
    ///
    /// **Deshalb ist er trotzdem der richtige Ort, um Regel 5 zu pruefen:**
    /// die Grenzwerte greifen in der Sicherheitsschicht, und die sieht
    /// Tausendstel. Die Umrechnung von und zu Rohwerten hat ihre eigenen Tests
    /// im EtherCAT-Adapter, wo sie wohnt.
    pub fn analog(
        typ: impl Into<String>,
        richtung: Leserichtung,
        kanaele: u16,
        einheit: impl Into<String>,
    ) -> Self {
        Self {
            typ: typ.into(),
            richtung,
            kanaele,
            art: Kanalart::Analog {
                einheit: einheit.into(),
            },
            erkennung: Erkennung::Erkannt,
        }
    }

    /// Ein Geraet ohne Prozessdaten: Koppler (EK1100), Abzweig (EK1122).
    ///
    /// Es hat keine Kanaele und taucht deshalb in keinem [`Kanalfund`] auf —
    /// wohl aber im Strang. Genau dieser Unterschied ist ohne Hardware sonst
    /// nicht nachstellbar, und er ist der Grund, aus dem es den Strang gibt.
    ///
    /// Die Richtung ist hier ohne Bedeutung; sie steht nur da, weil die
    /// Bestueckung eine verlangt. Bei null Kanaelen wird sie nie gelesen.
    pub fn koppler(typ: impl Into<String>) -> Self {
        Self {
            typ: typ.into(),
            richtung: Leserichtung::Eingang,
            kanaele: 0,
            art: Kanalart::Digital,
            erkennung: Erkennung::Erkannt,
        }
    }

    /// Ein Geraet, fuer das es keinen Treiber gibt.
    ///
    /// Es haelt seine Position besetzt, liefert aber keine Kanaele — und im
    /// Strang steht es ohne Typ, weil ihn niemand kennt. Deshalb nimmt diese
    /// Funktion auch keinen: einen Namen zu fuehren, den die Anlage nicht
    /// zuordnen kann, waere die Behauptung, sie kenne ihn doch.
    pub fn ohne_treiber() -> Self {
        Self {
            typ: String::new(),
            richtung: Leserichtung::Eingang,
            kanaele: 0,
            art: Kanalart::Digital,
            erkennung: Erkennung::KeinTreiber,
        }
    }
}

/// Die Klemmen des simulierten Strangs, in ihrer Reihenfolge.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bestueckung {
    klemmen: Vec<Klemmenbestueckung>,
}

impl Bestueckung {
    pub fn leer() -> Self {
        Self::default()
    }

    pub fn mit(mut self, klemme: Klemmenbestueckung) -> Self {
        self.klemmen.push(klemme);
        self
    }

    /// Eine brauchbare Vorgabe fuer Entwicklung ohne Schaltschrank: eine
    /// Eingangsklemme mit 16 Kanaelen, eine Ausgangsklemme mit 8.
    ///
    /// **Ohne Koppler**, obwohl an einem echten Strang einer ganz links sitzt.
    /// Ihn hier voranzustellen waere wahrheitsgetreuer, wuerde aber jede
    /// Adresse um eine Position verschieben — `mock.p1.k1` hiesse danach
    /// `mock.p2.k1`. Das brauecht nicht nur die Tests, die diese Adressen
    /// nennen, sondern auch jede Entwicklungsdatenbank, in der schon Kanaele
    /// benannt sind. Wer einen Koppler braucht, stellt ihn sich mit
    /// [`Klemmenbestueckung::koppler`] davor.
    /// **Mit analogen Klemmen ab Phase 5.** Ein Dimmer, ein Fuehler und eine
    /// Temperaturkachel lassen sich sonst ohne Schaltschrank nicht ansehen —
    /// und Grundprinzip 4 sagt, dass alles im Mock-Modus lauffaehig ist. Die
    /// beiden neuen Klemmen haengen **hinten** an: sie verschieben keine
    /// Adresse, die es schon gab.
    pub fn beispiel() -> Self {
        Self::leer()
            .mit(Klemmenbestueckung::neu("EL1809", Leserichtung::Eingang, 16))
            .mit(Klemmenbestueckung::neu("EL2008", Leserichtung::Ausgang, 8))
            .mit(Klemmenbestueckung::analog(
                "EL4004",
                Leserichtung::Ausgang,
                4,
                "%",
            ))
            .mit(Klemmenbestueckung::analog(
                "EL3204",
                Leserichtung::Eingang,
                4,
                "°C",
            ))
    }

    pub fn klemmen(&self) -> &[Klemmenbestueckung] {
        &self.klemmen
    }
}

/// Von aussen bedienbare Eingaenge: der Tastendruck, den es ohne Hardware
/// nicht gibt.
///
/// Klonbar und ueber Thread-Grenzen nutzbar — ein Test darf druecken, waehrend
/// der Zyklus in einem anderen Thread laeuft.
#[derive(Debug, Clone)]
pub struct Eingangsgeber {
    eingaenge: Arc<Mutex<BTreeMap<Kanaladresse, Wert>>>,
}

impl Eingangsgeber {
    /// Setzt einen Eingang. Wirksam wird er beim naechsten Buszyklus, genau wie
    /// ein echter Tastendruck erst mit dem naechsten Prozessdatentausch
    /// ankommt.
    pub fn setzen(&self, kanal: &Kanaladresse, wert: Wert) -> Result<(), QuellenFehler> {
        let mut eingaenge = sperren(&self.eingaenge);
        match eingaenge.get_mut(kanal) {
            Some(vorhanden) if !gleiche_art(*vorhanden, wert) => Err(falsche_art()),
            Some(vorhanden) => {
                *vorhanden = wert;
                Ok(())
            }
            None => Err(QuellenFehler::UnbekannterKanal(kanal.clone())),
        }
    }
}

/// Laesst den simulierten Bus ausfallen und zurueckkehren.
///
/// Klonbar und ueber Thread-Grenzen nutzbar, genau wie der [`Eingangsgeber`]:
/// ein Test darf den Stecker ziehen, waehrend der Zyklus laeuft.
///
/// # Was hier nachgestellt wird
///
/// Ein stromloser Strang, ein gezogenes Kabel, ein Koppler, der neu startet.
/// Nach aussen sieht das so aus:
///
/// - [`Quelle::zyklus`] schlaegt fehl, solange der Bus fort ist.
/// - [`Quelle::scannen`] schlaegt ebenfalls fehl — es gibt nichts zu finden.
/// - Nach der Rueckkehr laeuft beides wieder.
///
/// **Wurde waehrenddessen umgebaut, bleibt der Zyklus fehlerhaft, bis einmal
/// gescannt wurde.** Das ist keine Schikane, sondern die Nachbildung des
/// Arbeitszaehlers: ein EtherCAT-Zyklus gelingt nur, wenn die Geraete
/// antworten, die beim Aufbau der Gruppe da waren. Ein Mock, der hier
/// grosszuegiger waere als die Wirklichkeit, machte jeden Test wertlos, der
/// auf ihm aufsetzt.
#[derive(Debug, Clone)]
pub struct Busschalter {
    ausgefallen: Arc<AtomicBool>,
    umbau: Arc<Mutex<Option<Bestueckung>>>,
    umbau_offen: Arc<AtomicBool>,
}

impl Busschalter {
    /// Der Bus antwortet nicht mehr.
    pub fn ausfallen(&self) {
        self.ausgefallen.store(true, Ordering::SeqCst);
    }

    /// Der Bus ist wieder da, unveraendert bestueckt.
    pub fn zurueckkehren(&self) {
        self.ausgefallen.store(false, Ordering::SeqCst);
    }

    /// Der Bus ist wieder da — mit anderer Bestueckung als vorher.
    ///
    /// Wirksam wird sie erst mit dem naechsten Scan. Bis dahin scheitert der
    /// Zyklus: die Gruppe, mit der er faehrt, gibt es so nicht mehr.
    pub fn zurueckkehren_mit(&self, bestueckung: Bestueckung) {
        *sperren(&self.umbau) = Some(bestueckung);
        self.umbau_offen.store(true, Ordering::SeqCst);
        self.ausgefallen.store(false, Ordering::SeqCst);
    }
}

/// Ein simulierter Antrieb an zwei gegenlaeufigen Ausgangskanaelen.
///
/// # Warum in Takten gerechnet wird und nicht an einer Uhr
///
/// Der Mock bewegt seinen Antrieb um einen Schritt je [`Quelle::zyklus`] — er
/// fragt keine Systemzeit. Damit laeuft ein Test, der eine dreissig Sekunden
/// lange Fahrt zu Ende faehrt, in Millisekunden ab und liefert bei jedem Lauf
/// dasselbe Ergebnis. Ein Mock, der die Uhr befragte, haette Tests, die auf
/// einem langsamen Rechner anders ausgehen.
///
/// Wie lange ein Takt dauert, sagt der Aufrufer beim Anlegen: `fahrdauer`
/// geteilt durch `takt` ergibt die Zahl der Takte je voller Fahrt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fahrmodell {
    auf: Kanaladresse,
    ab: Kanaladresse,
    takte_je_fahrt: u32,
}

impl Fahrmodell {
    /// `fahrdauer` ist die Dauer einer vollen Fahrt von Endlage zu Endlage,
    /// `takt` die Taktzeit des Zyklus, der diesen Mock bedient.
    pub fn neu(
        auf: Kanaladresse,
        ab: Kanaladresse,
        fahrdauer: Duration,
        takt: Duration,
    ) -> Result<Self, QuellenFehler> {
        if auf == ab {
            return Err(QuellenFehler::UnbekannterKanal(ab));
        }
        let takte = if takt.is_zero() {
            1
        } else {
            (fahrdauer.as_nanos() / takt.as_nanos().max(1)).max(1)
        };
        Ok(Self {
            auf,
            ab,
            takte_je_fahrt: u32::try_from(takte).unwrap_or(u32::MAX),
        })
    }
}

/// Wo der simulierte Antrieb steht und ob er je verriegelungswidrig bestromt
/// wurde.
///
/// Klonbar und ueber Thread-Grenzen nutzbar wie [`Eingangsgeber`] und
/// [`Busschalter`]: der Test darf nachsehen, waehrend der Zyklus laeuft.
#[derive(Debug, Clone)]
pub struct Fahrbeobachter {
    stand: Arc<Fahrstand>,
}

#[derive(Debug, Default)]
struct Fahrstand {
    zurueckgelegt: AtomicU32,
    takte_je_fahrt: AtomicU32,
    verstoesse: AtomicU32,
}

impl Fahrbeobachter {
    /// Wo der Antrieb steht, in Promille: 0 = ganz oben, 1000 = ganz unten.
    ///
    /// Dieselbe Richtung wie die Prozentangabe der Oberflaeche
    /// (`docs/gestaltung.md`).
    ///
    /// **Diesen Wert gibt es in der Wirklichkeit nicht.** Eine EL2008 meldet
    /// keine Position; sie spiegelt nur ihre eigenen Bits zurueck. Er steht
    /// hier fuer den Test — nicht als Rueckmeldung, die die Anlage haette.
    pub fn position_promille(&self) -> u32 {
        let takte = self.stand.takte_je_fahrt.load(Ordering::SeqCst).max(1);
        self.stand.zurueckgelegt.load(Ordering::SeqCst) * 1000 / takte
    }

    /// Wie oft beide Richtungen im selben Takt bestromt waren.
    ///
    /// Der Zeuge fuer die Richtungsverriegelung, und zwar dort, wo sie
    /// wirklich zaehlt: im Prozessabbild, nicht im Sollzustand. Bleibt der Wert
    /// nicht bei null, ist etwas an der Sicherheitsschicht vorbeigekommen.
    pub fn verstoesse(&self) -> u32 {
        self.stand.verstoesse.load(Ordering::SeqCst)
    }
}

/// Ein Antrieb im Mock: sein Modell und der geteilte Stand.
#[derive(Debug)]
struct Antrieb {
    modell: Fahrmodell,
    stand: Arc<Fahrstand>,
}

impl Antrieb {
    /// Ein Takt Bewegung, aus dem Stand der beiden Ausgaenge.
    fn schritt(&self, ausgangsabbild: &BTreeMap<Kanaladresse, Wert>) {
        let an = |adresse| ausgangsabbild.get(adresse) == Some(&Wert::Digital(true));
        let (auf, ab) = (an(&self.modell.auf), an(&self.modell.ab));

        if auf && ab {
            // Am echten Antrieb waere das der Fall, den es nie geben darf.
            // Hier wird er gezaehlt statt nachgestellt: was ein Motor dabei
            // tut, weiss der Mock nicht, und er soll es auch nicht erfinden.
            self.stand.verstoesse.fetch_add(1, Ordering::SeqCst);
            return;
        }

        let takte = self.modell.takte_je_fahrt;
        let vorher = self.stand.zurueckgelegt.load(Ordering::SeqCst);
        let nachher = match (auf, ab) {
            (true, false) => vorher.saturating_sub(1),
            (false, true) => (vorher + 1).min(takte),
            _ => vorher,
        };
        self.stand.zurueckgelegt.store(nachher, Ordering::SeqCst);
    }
}

/// Ob zwei Werte dieselbe Art haben.
///
/// # Warum der Mock das ueberhaupt prueft
///
/// Weil der echte Adapter es tut, und weil ein Mock, der mehr annimmt als die
/// Hardware, genau die Fehler durchgehen laesst, gegen die er schuetzen soll.
/// Ein `Digital(true)` auf einem Analogkanal ist am Bus ein Wort, das niemand
/// beschreiben kann; hier waere es stillschweigend gespeichert worden und
/// haette im Test wie ein Erfolg ausgesehen.
///
/// Die Art steht dabei nirgends zusaetzlich: der Kanal traegt seit dem Scan
/// einen Wert, und dessen Art **ist** die Art des Kanals. Eine zweite Karte
/// daneben waere eine zweite Wahrheit.
fn gleiche_art(einer: Wert, anderer: Wert) -> bool {
    matches!(
        (einer, anderer),
        (Wert::Digital(_), Wert::Digital(_)) | (Wert::Analog(_), Wert::Analog(_))
    )
}

fn falsche_art() -> QuellenFehler {
    QuellenFehler::NichtUnterstuetzt("der Wert passt nicht zur Art dieses Kanals")
}

fn bus_fort() -> QuellenFehler {
    QuellenFehler::Zyklus(String::from("kein Gerät am Bus antwortet"))
}

/// Nimmt die Sperre und arbeitet auch nach einer Panik in einem anderen Thread
/// weiter: `into_inner` statt `unwrap`. Ein vergifteter Mutex haelt hier
/// hoechstens veraltete Eingangswerte — kein Grund, den Buszyklus mitzureissen.
fn sperren<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(gehalten) => gehalten,
        Err(vergiftet) => vergiftet.into_inner(),
    }
}

#[derive(Debug)]
pub struct MockQuelle {
    kennung: QuellenId,
    /// Was der letzte Aufbau ergeben hat: Kanaele und Strang.
    fund: Scanfund,
    /// Was die Steuerung geschrieben hat. Die simulierte Klemme uebernimmt es
    /// unveraendert und meldet es zurueck.
    ausgangsabbild: BTreeMap<Kanaladresse, Wert>,
    /// Stand der Eingaenge zum letzten Zyklus. Gehoert allein dem Zyklus und
    /// wird ohne Sperre gelesen.
    eingangsabbild: BTreeMap<Kanaladresse, Wert>,
    /// Von aussen gesetzte Eingaenge.
    ///
    /// Die Sperre steht hier **allein fuer die Testbarkeit**: nur so kann ein
    /// Test oder die Oberflaeche einen Tastendruck ausloesen, waehrend der
    /// Zyklus laeuft. Sie wird genau einmal je Takt genommen, unbestritten,
    /// und nur um die Werte in `eingangsabbild` zu kopieren — `lesen` und
    /// `schreiben` fassen sie nie an.
    ///
    /// Im echten EtherCAT-Adapter hat eine Sperre im Zyklus-Pfad **nichts zu
    /// suchen**: dort kommen die Eingaenge aus dem Prozessabbild des Masters,
    /// niemand schreibt von aussen hinein, und ein Warten auf ein Schloss
    /// waere genau die Blockade, die nach 100 ms die Klemmen-Watchdogs im
    /// ganzen Haus ausloest.
    eingaenge_von_aussen: Arc<Mutex<BTreeMap<Kanaladresse, Wert>>>,
    /// Der Bus antwortet nicht. Im Takt gelesen — ohne Sperre, weil im Takt
    /// keine noetig ist.
    ausgefallen: Arc<AtomicBool>,
    /// Eine andere Bestueckung wartet darauf, gescannt zu werden.
    umbau: Arc<Mutex<Option<Bestueckung>>>,
    /// Spiegel von `umbau.is_some()`, damit der Takt dafuer keine Sperre
    /// nehmen muss.
    umbau_offen: Arc<AtomicBool>,
    /// Simulierte Antriebe. Sie gehoeren dem Zyklus und brauchen keine Sperre:
    /// von aussen wird nur in Atomzahlen gelesen.
    antriebe: Vec<Antrieb>,
    gescannt: bool,
    zyklen: u64,
}

/// Baut Kanaele und Prozessabbild aus einer Bestueckung.
///
/// Eigene Funktion, weil das nicht nur beim Anlegen gebraucht wird: nach einem
/// Umbau am ausgefallenen Bus entsteht beim naechsten Scan ein neues Abbild.
fn abbild_aufbauen(
    kennung: &QuellenId,
    bestueckung: &Bestueckung,
) -> (
    Scanfund,
    BTreeMap<Kanaladresse, Wert>,
    BTreeMap<Kanaladresse, Wert>,
) {
    let mut kanaele = Vec::new();
    let mut strang = Vec::new();
    let mut ausgangsabbild = BTreeMap::new();
    let mut eingangsabbild = BTreeMap::new();

    for (index, klemme) in bestueckung.klemmen().iter().enumerate() {
        // Position wie im Schaltschrank abgezaehlt: die erste Klemme ist 1.
        let position = index.saturating_add(1).min(u16::MAX as usize) as u16;

        // Ein Bit je Kanal, aufgerundet auf ganze Byte — dieselbe Rechnung wie
        // bei einer echten digitalen Klemme. Bei einer analogen sind es zwei
        // Byte je Kanal, wie bei einer EL4004. Ein Koppler kommt damit auf
        // null, und daran ist er im Strang zu erkennen.
        //
        // Die Zahl wird im Mock nirgends zum Rechnen benutzt; sie steht im
        // Strang, damit die Diagnoseansicht dasselbe zeigt wie am echten Bus.
        let bytes = match klemme.art {
            Kanalart::Digital => usize::from(klemme.kanaele).div_ceil(8),
            Kanalart::Analog { .. } => usize::from(klemme.kanaele) * 2,
        };
        let (eingangsbytes, ausgangsbytes) = match klemme.richtung {
            Leserichtung::Eingang => (bytes, 0),
            Leserichtung::Ausgang => (0, bytes),
        };

        strang.push(Geraetefund {
            position,
            // Der Mock hat keine echten Kennungen. Was hier steht, ist die
            // Position — eindeutig innerhalb eines Strangs und damit gut
            // genug, um zwei Geraete auseinanderzuhalten.
            hersteller_id: 0,
            produkt_id: u32::from(position),
            revision: 0,
            hersteller: match klemme.erkennung {
                Erkennung::KeinTreiber => None,
                Erkennung::Erkannt | Erkennung::AbbildPasstNicht => Some(String::from("Mock")),
            },
            typ: match klemme.erkennung {
                Erkennung::KeinTreiber => None,
                Erkennung::Erkannt | Erkennung::AbbildPasstNicht => Some(klemme.typ.clone()),
            },
            eingangsbytes,
            ausgangsbytes,
            erkennung: klemme.erkennung,
        });

        // Kanalnummern ab 1, wie auf einer echten Klemme aufgedruckt, und
        // dieselbe Adressgrammatik wie beim EtherCAT-Adapter. Zwei Quellen
        // mit zwei Adress-Sprachen waeren genau die Unordnung, die spaeter
        // in der Konfigurationsdatenbank wehtut.
        for kanal in 1..=klemme.kanaele {
            let adresse = Kanaladresse::neu(format!("{kennung}.p{position}.k{kanal}"));

            // Definierter Zustand von Anfang an: alles aus. Bei einem
            // Analogkanal ist das die Null seiner Einheit — der Mock hat keine
            // Grenzen, gegen die er kappen koennte, und soll auch keine haben:
            // Sicherheitsregel 5 wohnt eine Schicht hoeher, und eine zweite
            // Fassung davon hier waere die Stelle, an der beide auseinander
            // laufen.
            let aus = match klemme.art {
                Kanalart::Digital => Wert::Digital(false),
                Kanalart::Analog { .. } => Wert::Analog(Tausendstel::NULL),
            };
            match klemme.richtung {
                Leserichtung::Ausgang => {
                    ausgangsabbild.insert(adresse.clone(), aus);
                }
                Leserichtung::Eingang => {
                    eingangsabbild.insert(adresse.clone(), aus);
                }
            }

            kanaele.push(Kanalfund {
                adresse,
                richtung: klemme.richtung,
                art: klemme.art.clone(),
                klemme: Klemmenangabe {
                    position,
                    hersteller: String::from("Mock"),
                    typ: klemme.typ.clone(),
                    revision: 0,
                },
                kanal,
            });
        }
    }

    (
        Scanfund {
            kanaele,
            geraete: strang,
        },
        ausgangsabbild,
        eingangsabbild,
    )
}

impl MockQuelle {
    pub fn neu(kennung: impl Into<String>, bestueckung: &Bestueckung) -> Self {
        let kennung = QuellenId::neu(kennung);
        let (fund, ausgangsabbild, eingangsabbild) = abbild_aufbauen(&kennung, bestueckung);

        Self {
            kennung,
            fund,
            ausgangsabbild,
            eingaenge_von_aussen: Arc::new(Mutex::new(eingangsabbild.clone())),
            eingangsabbild,
            ausgefallen: Arc::new(AtomicBool::new(false)),
            umbau: Arc::new(Mutex::new(None)),
            umbau_offen: Arc::new(AtomicBool::new(false)),
            antriebe: Vec::new(),
            gescannt: false,
            zyklen: 0,
        }
    }

    /// Haengt einen simulierten Antrieb an zwei Ausgangskanaele.
    ///
    /// Beide muessen Ausgaenge der aktuellen Bestueckung sein — ein Antrieb an
    /// einem Eingang waere eine Anlage, die es nicht geben kann, und ein Mock,
    /// der sie zulaesst, macht jeden Test wertlos, der auf ihm steht.
    ///
    /// Er startet **oben**. Das ist eine Festlegung des Modells und keine
    /// Aussage ueber die Wirklichkeit: nach einem Neustart ist die Lage eines
    /// echten Rollladens unbekannt, bis er einmal in einer Endlage war.
    pub fn antrieb_aufnehmen(
        &mut self,
        modell: Fahrmodell,
    ) -> Result<Fahrbeobachter, QuellenFehler> {
        for adresse in [&modell.auf, &modell.ab] {
            if !self.ausgangsabbild.contains_key(adresse) {
                return Err(QuellenFehler::UnbekannterKanal(adresse.clone()));
            }
        }

        let stand = Arc::new(Fahrstand::default());
        stand
            .takte_je_fahrt
            .store(modell.takte_je_fahrt, Ordering::SeqCst);
        self.antriebe.push(Antrieb {
            modell,
            stand: Arc::clone(&stand),
        });

        Ok(Fahrbeobachter { stand })
    }

    /// Griff, um Eingaenge von aussen auszuloesen.
    pub fn eingangsgeber(&self) -> Eingangsgeber {
        Eingangsgeber {
            eingaenge: Arc::clone(&self.eingaenge_von_aussen),
        }
    }

    /// Griff, um den Bus ausfallen und zurueckkehren zu lassen.
    pub fn busschalter(&self) -> Busschalter {
        Busschalter {
            ausgefallen: Arc::clone(&self.ausgefallen),
            umbau: Arc::clone(&self.umbau),
            umbau_offen: Arc::clone(&self.umbau_offen),
        }
    }

    /// Anzahl gelaufener Zyklen — fuer Tests und Diagnose.
    pub fn zyklen(&self) -> u64 {
        self.zyklen
    }

    fn ausgefallen(&self) -> bool {
        self.ausgefallen.load(Ordering::SeqCst)
    }
}

impl Default for MockQuelle {
    fn default() -> Self {
        Self::neu("mock", &Bestueckung::beispiel())
    }
}

impl Quelle for MockQuelle {
    fn kennung(&self) -> QuellenId {
        self.kennung.clone()
    }

    fn zustand(&self) -> Quellenzustand {
        if self.ausgefallen() {
            Quellenzustand::Gestoert(bus_fort())
        } else if self.gescannt {
            Quellenzustand::Bereit
        } else {
            Quellenzustand::Unbekannt
        }
    }

    /// Scannt — und uebernimmt dabei einen Umbau, der am ausgefallenen Bus
    /// stattgefunden hat.
    ///
    /// Das ist die Stelle, an der eine veraenderte Bestueckung ueberhaupt
    /// sichtbar wird, genau wie beim echten Adapter: erst der Scan sagt, was
    /// jetzt am Strang haengt.
    fn scannen(&mut self) -> Result<Scanfund, QuellenFehler> {
        if self.ausgefallen() {
            return Err(bus_fort());
        }

        if let Some(bestueckung) = sperren(&self.umbau).take() {
            let (fund, ausgangsabbild, eingangsabbild) =
                abbild_aufbauen(&self.kennung, &bestueckung);
            self.fund = fund;
            self.ausgangsabbild = ausgangsabbild;
            *sperren(&self.eingaenge_von_aussen) = eingangsabbild.clone();
            self.eingangsabbild = eingangsabbild;
            self.umbau_offen.store(false, Ordering::SeqCst);
        }

        self.gescannt = true;
        Ok(self.fund.clone())
    }

    fn schreiben(&mut self, kanal: &Kanaladresse, wert: Wert) -> Result<(), QuellenFehler> {
        match self.ausgangsabbild.get_mut(kanal) {
            Some(vorhanden) if !gleiche_art(*vorhanden, wert) => Err(falsche_art()),
            Some(vorhanden) => {
                *vorhanden = wert;
                Ok(())
            }
            None => Err(QuellenFehler::UnbekannterKanal(kanal.clone())),
        }
    }

    fn lesen(&self, kanal: &Kanaladresse) -> Option<Wert> {
        self.ausgangsabbild
            .get(kanal)
            .or_else(|| self.eingangsabbild.get(kanal))
            .copied()
    }

    fn zyklus(&mut self) -> Result<(), QuellenFehler> {
        if self.ausgefallen() {
            return Err(bus_fort());
        }

        // Nachbildung des Arbeitszaehlers: nach einem Umbau antworten nicht
        // mehr die Geraete, mit denen die Gruppe aufgebaut wurde. Der Zyklus
        // scheitert deshalb so lange, bis einmal gescannt wurde — und genau
        // dadurch fuehrt der Weg zurueck zwangslaeufig ueber den Abgleich.
        if self.umbau_offen.load(Ordering::SeqCst) {
            return Err(QuellenFehler::Zyklus(String::from(
                "Arbeitszähler stimmt nicht: am Bus hängt etwas anderes als beim letzten Scan",
            )));
        }

        // Der einzige Griff zur Sperre im ganzen Takt. Siehe die Begruendung
        // an `eingaenge_von_aussen`.
        let von_aussen = sperren(&self.eingaenge_von_aussen);
        for (adresse, wert) in von_aussen.iter() {
            if let Some(ziel) = self.eingangsabbild.get_mut(adresse) {
                *ziel = *wert;
            }
        }
        drop(von_aussen);

        // Erst danach: die Antriebe bewegen sich mit dem Stand der Ausgaenge,
        // den dieser Takt gebracht hat. Ein Takt Bewegung je Zyklus — der Mock
        // kennt keine Uhr, siehe [`Fahrmodell`].
        for antrieb in &self.antriebe {
            antrieb.schritt(&self.ausgangsabbild);
        }

        self.zyklen = self.zyklen.saturating_add(1);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mock() -> MockQuelle {
        MockQuelle::neu(
            "mock",
            &Bestueckung::leer()
                .mit(Klemmenbestueckung::neu("EL1809", Leserichtung::Eingang, 2))
                .mit(Klemmenbestueckung::neu("EL2008", Leserichtung::Ausgang, 2)),
        )
    }

    #[test]
    fn scan_liefert_die_bestueckung() {
        let mut quelle = mock();

        assert_eq!(quelle.zustand(), Quellenzustand::Unbekannt);

        let funde = quelle
            .scannen()
            .expect("Mock scannt immer erfolgreich")
            .kanaele;
        assert_eq!(funde.len(), 4);
        assert_eq!(funde[0].adresse, Kanaladresse::neu("mock.p1.k1"));
        assert_eq!(funde[0].richtung, Leserichtung::Eingang);
        assert_eq!(funde[3].adresse, Kanaladresse::neu("mock.p2.k2"));
        assert_eq!(funde[3].richtung, Leserichtung::Ausgang);
        assert_eq!(funde[3].klemme.typ, "EL2008");
        assert_eq!(quelle.zustand(), Quellenzustand::Bereit);
    }

    /// Die Luecke, um derentwillen es den Strang gibt: ein Koppler hat keine
    /// Kanaele und faellt aus dem Kanalergebnis heraus — im Strang steht er.
    #[test]
    fn ein_koppler_steht_im_strang_und_nicht_in_den_kanaelen() {
        let mut quelle = MockQuelle::neu(
            "mock",
            &Bestueckung::leer()
                .mit(Klemmenbestueckung::koppler("EK1100"))
                .mit(Klemmenbestueckung::neu("EL2008", Leserichtung::Ausgang, 2)),
        );

        let fund = quelle.scannen().expect("Mock scannt immer erfolgreich");

        // Kanaele hat nur die Klemme dahinter — und zwar an Position 2.
        assert_eq!(fund.kanaele.len(), 2);
        assert!(
            fund.kanaele.iter().all(|kanal| kanal.klemme.position == 2),
            "der Koppler hat Kanaele bekommen, die es an ihm nicht gibt"
        );

        // Der Strang zeigt beide, lueckenlos und in der Reihenfolge des
        // Schaltschranks.
        assert_eq!(fund.geraete.len(), 2);
        assert_eq!(fund.geraete[0].position, 1);
        assert_eq!(fund.geraete[0].typ.as_deref(), Some("EK1100"));
        assert_eq!(fund.geraete[0].eingangsbytes, 0);
        assert_eq!(fund.geraete[0].ausgangsbytes, 0);
        assert_eq!(fund.geraete[1].position, 2);
        assert_eq!(fund.geraete[1].typ.as_deref(), Some("EL2008"));
        assert_eq!(fund.geraete[1].ausgangsbytes, 1);
    }

    /// Ein Geraet ohne Treiber haelt seine Position besetzt und nennt keinen
    /// Typ — einen zu nennen hiesse zu behaupten, die Anlage kenne ihn.
    #[test]
    fn ein_geraet_ohne_treiber_steht_ohne_typ_im_strang() {
        let mut quelle = MockQuelle::neu(
            "mock",
            &Bestueckung::leer()
                .mit(Klemmenbestueckung::ohne_treiber())
                .mit(Klemmenbestueckung::neu("EL2008", Leserichtung::Ausgang, 2)),
        );

        let fund = quelle.scannen().expect("Mock scannt immer erfolgreich");

        assert_eq!(fund.geraete[0].erkennung, Erkennung::KeinTreiber);
        assert_eq!(fund.geraete[0].typ, None);
        assert_eq!(fund.geraete[0].hersteller, None);

        // Und die Klemme dahinter behaelt ihre Position — daran haengen alle
        // Adressen, die der Nutzer benannt hat.
        assert_eq!(
            fund.kanaele[0].adresse,
            Kanaladresse::neu("mock.p2.k1"),
            "das unbekannte Geraet hat die Zaehlung verschoben"
        );
    }

    #[test]
    fn ausgang_wird_angenommen_und_zurueckgemeldet() {
        let mut quelle = mock();
        let ausgang = Kanaladresse::neu("mock.p2.k1");

        assert_eq!(quelle.lesen(&ausgang), Some(Wert::Digital(false)));
        assert_eq!(quelle.schreiben(&ausgang, Wert::Digital(true)), Ok(()));
        assert_eq!(quelle.lesen(&ausgang), Some(Wert::Digital(true)));
    }

    #[test]
    fn eingang_wirkt_erst_mit_dem_naechsten_zyklus() {
        let mut quelle = mock();
        let geber = quelle.eingangsgeber();
        let eingang = Kanaladresse::neu("mock.p1.k2");

        assert_eq!(geber.setzen(&eingang, Wert::Digital(true)), Ok(()));
        assert_eq!(quelle.lesen(&eingang), Some(Wert::Digital(false)));

        assert_eq!(quelle.zyklus(), Ok(()));
        assert_eq!(quelle.lesen(&eingang), Some(Wert::Digital(true)));
    }

    #[test]
    fn unbekannte_kanaele_werden_abgewiesen() {
        let mut quelle = mock();
        let erfunden = Kanaladresse::neu("mock.p9.k9");

        assert_eq!(
            quelle.schreiben(&erfunden, Wert::Digital(true)),
            Err(QuellenFehler::UnbekannterKanal(erfunden.clone()))
        );
        assert_eq!(quelle.lesen(&erfunden), None);
        assert_eq!(
            quelle
                .eingangsgeber()
                .setzen(&erfunden, Wert::Digital(true)),
            Err(QuellenFehler::UnbekannterKanal(erfunden))
        );
    }

    /// Der nachgestellte Busausfall: kein Zyklus, kein Scan.
    #[test]
    fn ein_ausgefallener_bus_liefert_nichts_mehr() {
        let mut quelle = mock();
        let schalter = quelle.busschalter();

        quelle.scannen().expect("der Bus steht");
        assert_eq!(quelle.zyklus(), Ok(()));

        schalter.ausfallen();
        assert!(quelle.zyklus().is_err(), "der Zyklus gelingt noch");
        assert!(quelle.scannen().is_err(), "der Scan gelingt noch");
        assert!(matches!(quelle.zustand(), Quellenzustand::Gestoert(_)));

        schalter.zurueckkehren();
        assert_eq!(quelle.zyklus(), Ok(()));
        assert_eq!(quelle.zustand(), Quellenzustand::Bereit);
    }

    /// Kommt der Bus anders bestueckt zurueck, gelingt der Zyklus erst wieder
    /// nach einem Scan — so verhaelt sich der Arbeitszaehler am echten Strang.
    ///
    /// Genau daran haengt, dass eine veraenderte Bestueckung nicht
    /// stillschweigend uebernommen wird: der Weg zurueck fuehrt zwingend ueber
    /// den Scan, und der Scan geht in den Abgleich.
    #[test]
    fn eine_veraenderte_bestueckung_verlangt_einen_scan() {
        let mut quelle = mock();
        let schalter = quelle.busschalter();
        schalter.ausfallen();

        schalter.zurueckkehren_mit(
            Bestueckung::leer()
                .mit(Klemmenbestueckung::neu("EL1809", Leserichtung::Eingang, 2))
                .mit(Klemmenbestueckung::neu("EL2008", Leserichtung::Ausgang, 2))
                .mit(Klemmenbestueckung::neu("EL2008", Leserichtung::Ausgang, 2)),
        );

        assert!(
            quelle.zyklus().is_err(),
            "der Zyklus laeuft weiter, als waere nichts geschehen"
        );

        let funde = quelle.scannen().expect("der Bus ist wieder da").kanaele;
        assert_eq!(funde.len(), 6);
        assert_eq!(funde[5].adresse, Kanaladresse::neu("mock.p3.k2"));

        assert_eq!(quelle.zyklus(), Ok(()));
        // Die neue Klemme ist ab sofort bedienbar.
        assert_eq!(
            quelle.schreiben(&Kanaladresse::neu("mock.p3.k1"), Wert::Digital(true)),
            Ok(())
        );
    }

    /// Simulierte Fahrdauern: der Antrieb bewegt sich mit den Takten, nicht mit
    /// der Uhr — und er kommt an der Endlage an und bleibt dort.
    #[test]
    fn ein_antrieb_faehrt_ueber_die_takte_bis_zur_endlage() {
        let mut quelle = mock();
        let auf = Kanaladresse::neu("mock.p2.k1");
        let ab = Kanaladresse::neu("mock.p2.k2");
        let beobachter = quelle
            .antrieb_aufnehmen(
                Fahrmodell::neu(
                    auf.clone(),
                    ab.clone(),
                    Duration::from_secs(20),
                    Duration::from_millis(5),
                )
                .expect("zwei verschiedene Kanaele"),
            )
            .expect("beide sind Ausgaenge der Bestueckung");

        assert_eq!(beobachter.position_promille(), 0);

        // Abwaerts, halbe Fahrt: 20 s bei 5 ms Takt sind 4000 Takte.
        quelle.schreiben(&ab, Wert::Digital(true)).expect("Ausgang");
        for _ in 0..2000 {
            quelle.zyklus().expect("der Bus steht");
        }
        assert_eq!(beobachter.position_promille(), 500);

        // Weiter bis unten — und darueber hinaus passiert nichts mehr.
        for _ in 0..3000 {
            quelle.zyklus().expect("der Bus steht");
        }
        assert_eq!(beobachter.position_promille(), 1000);

        // Und zurueck nach oben.
        quelle
            .schreiben(&ab, Wert::Digital(false))
            .expect("Ausgang");
        quelle
            .schreiben(&auf, Wert::Digital(true))
            .expect("Ausgang");
        for _ in 0..1000 {
            quelle.zyklus().expect("der Bus steht");
        }
        assert_eq!(beobachter.position_promille(), 750);
        assert_eq!(beobachter.verstoesse(), 0);
    }

    /// Der Mock ist der Zeuge fuer die Richtungsverriegelung: er zaehlt mit,
    /// wenn beide Richtungen im selben Takt bestromt sind. Hier wird er von
    /// Hand ausgeloest — im Betrieb darf das nie vorkommen, und der
    /// Durchstich-Test prueft genau das.
    #[test]
    fn beide_richtungen_zugleich_werden_als_verstoss_gezaehlt() {
        let mut quelle = mock();
        let auf = Kanaladresse::neu("mock.p2.k1");
        let ab = Kanaladresse::neu("mock.p2.k2");
        let beobachter = quelle
            .antrieb_aufnehmen(
                Fahrmodell::neu(
                    auf.clone(),
                    ab.clone(),
                    Duration::from_secs(20),
                    Duration::from_millis(5),
                )
                .expect("zwei verschiedene Kanaele"),
            )
            .expect("beide sind Ausgaenge der Bestueckung");

        quelle
            .schreiben(&auf, Wert::Digital(true))
            .expect("Ausgang");
        quelle.schreiben(&ab, Wert::Digital(true)).expect("Ausgang");
        quelle.zyklus().expect("der Bus steht");

        assert_eq!(beobachter.verstoesse(), 1);
        assert_eq!(
            beobachter.position_promille(),
            0,
            "der Mock erfindet, was ein gegenlaeufig bestromter Motor tut"
        );
    }

    #[test]
    fn ein_antrieb_verlangt_zwei_verschiedene_ausgaenge() {
        let mut quelle = mock();
        let ausgang = Kanaladresse::neu("mock.p2.k1");
        let eingang = Kanaladresse::neu("mock.p1.k1");

        assert!(Fahrmodell::neu(
            ausgang.clone(),
            ausgang.clone(),
            Duration::from_secs(20),
            Duration::from_millis(5),
        )
        .is_err());

        let modell = Fahrmodell::neu(
            ausgang,
            eingang.clone(),
            Duration::from_secs(20),
            Duration::from_millis(5),
        )
        .expect("zwei verschiedene Kanaele");
        assert_eq!(
            quelle.antrieb_aufnehmen(modell).err(),
            Some(QuellenFehler::UnbekannterKanal(eingang))
        );
    }

    /// Ein Ausgang ist kein Eingang: auf einen Ausgangskanal laesst sich von
    /// aussen nichts druecken.
    #[test]
    fn ausgaenge_lassen_sich_nicht_von_aussen_setzen() {
        let quelle = mock();
        let ausgang = Kanaladresse::neu("mock.p2.k1");

        assert_eq!(
            quelle.eingangsgeber().setzen(&ausgang, Wert::Digital(true)),
            Err(QuellenFehler::UnbekannterKanal(ausgang))
        );
    }
}
