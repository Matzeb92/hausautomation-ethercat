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

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;
use std::path::Path;

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use rusqlite::{params, Connection, OptionalExtension};

use ha_kern::befehl::Fahrtrichtung;
use ha_kern::datenpunkt::{DatenpunktId, Kanaladresse, Leserichtung, QuellenId};
use ha_kern::quelle::{Kanalart, Kanalfund, Klemmenangabe};
use ha_kern::verknuepfung::{Antriebsverknuepfung, Eingangsart, Verknuepfung, Verknuepfungen};
use ha_kern::zuordnung::{Eintrag, Zuordnung};

pub use abgleich::{Abgleich, Befund};
pub use schema::SCHEMA_VERSION;
pub use sicherung::Sicherung;

/// Die geoeffnete Konfigurationsdatenbank.
pub struct Konfiguration {
    verbindung: Connection,
    /// Die Regel, die jeden Schreibvorgang abnimmt. Siehe
    /// [`Stimmigkeitspruefung`].
    pruefung: Stimmigkeitspruefung,
    /// Wie tief die Sicherungspunkte gerade geschachtelt sind. Nur damit jeder
    /// einen eigenen Namen bekommt.
    tiefe: u32,
}

/// Ein Befund ueber einen Konfigurationsstand, den es so nicht geben darf.
///
/// # Warum die Kennung getrennt vom Text steht
///
/// Ein Schreibvorgang wird abgewiesen, wenn er einen **neuen** Verstoss
/// hinzufuegt — nicht, wenn ohnehin schon einer dasteht (siehe
/// [`Konfiguration::schreiben`]). Verglichen wird dafuer die `kennung`, und die
/// muss aus den beteiligten **Zeilennummern** gebaut sein, nicht aus Namen: eine
/// Altlast, deren Meldung sich durch eine harmlose Umbenennung aendert, gaelte
/// sonst als neu — und blockierte genau die Aenderung, mit der man sie
/// aufraeumen wollte.
///
/// Die `meldung` ist fuer den Menschen und darf sich jederzeit aendern.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Verstoss {
    /// Vergleichbar ueber Umbenennungen hinweg.
    pub kennung: String,
    /// Was im Weg steht, in ganzen Saetzen.
    pub meldung: String,
}

/// Die Regel, die entscheidet, ob ein Konfigurationsstand stimmig ist.
///
/// # Warum sie hereingereicht wird und nicht hier steht
///
/// Sie muss Geraetearten und Rollen **deuten** — „gehoert dieser Ausgang zu
/// einem Antrieb" ist eine Frage an `ha-geraete`. Dieses Crate kennt
/// `ha-geraete` nicht und darf es nach dem Abhaengigkeitsgraphen in
/// `docs/architektur.md` auch nicht kennen; hier stehen Art und Rolle als Text.
///
/// Also kommt die Regel von oben herein — als **Pflichtangabe** beim Oeffnen,
/// aus demselben Grund wie die Fahrpaare in der Ausstattung des Zyklus: was
/// optional ist, wird irgendwann vergessen, und dann laeuft ein Schreibweg
/// ungeprueft.
pub type Stimmigkeitspruefung = Box<dyn Fn(&Stand) -> Vec<Verstoss> + Send>;

/// Der gesamte Konfigurationsstand, soweit die Stimmigkeit ihn braucht.
///
/// # Warum nicht die [`Sicherung`]
///
/// Die traegt bewusst **keine** Zeilennummern, nur Namen — sie soll sich nach
/// zwei Jahren von Hand lesen lassen. Fuer den Vergleich „war dieser Verstoss
/// vorher schon da" ist das genau das Falsche: eine Umbenennung wechselte jede
/// Kennung. Hier stehen deshalb die Nummern, und die Namen nur fuer die
/// Meldung.
///
/// Enthalten ist nur, was die Regeln brauchen: Geraete und Verknuepfungen.
/// Klemmen und Kanaele bleiben draussen — der Stand entsteht bei **jedem**
/// Schreibvorgang zweimal, und was niemand liest, soll auch niemand laden.
/// Ein Augenblick, wie ihn die Uhr an der Wand zeigt.
///
/// # Warum das nicht `ha_geraete::ortszeit::Ortszeitpunkt` ist
///
/// Weil dieses Crate `ha-geraete` nicht kennt und nach dem
/// Abhaengigkeitsgraphen auch nicht kennen darf. Die beiden Angaben tragen
/// dasselbe; zusammengefuehrt werden sie eine Schicht hoeher in `ha-api`, dort,
/// wo Geraetemodell und Konfiguration ohnehin zusammenkommen — dieselbe Stelle
/// und derselbe Grund wie bei den Fahrpaaren.
///
/// Sekunden fehlen mit Absicht: ein Zeitplan wird auf die Minute eingestellt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ortsangabe {
    pub jahr: i32,
    pub monat: u8,
    pub tag: u8,
    pub stunde: u8,
    pub minute: u8,
}

impl Ortsangabe {
    /// Deutet, was `strftime('%Y %m %d %H %M', ...)` liefert.
    ///
    /// Fuenf Zahlen durch Leerzeichen getrennt. Fehlt eine oder ist eine keine
    /// Zahl, gibt es keine Angabe — geraten wird nicht.
    fn aus_feldern(felder: &str) -> Option<Self> {
        let mut teile = felder.split_whitespace();
        let mut naechste = || teile.next()?.parse::<i32>().ok();
        let angabe = Self {
            jahr: naechste()?,
            monat: u8::try_from(naechste()?).ok()?,
            tag: u8::try_from(naechste()?).ok()?,
            stunde: u8::try_from(naechste()?).ok()?,
            minute: u8::try_from(naechste()?).ok()?,
        };
        teile.next().is_none().then_some(angabe)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Stand {
    pub geraete: Vec<StandGeraet>,
    pub verknuepfungen: Vec<StandVerknuepfung>,
    pub antriebsverknuepfungen: Vec<StandAntriebsverknuepfung>,
    /// Die Szenenschritte.
    ///
    /// **Gruppen stehen hier bewusst nicht**, Szenenschritte schon: eine Gruppe
    /// erzeugt gewoehnliche Befehle auf gewoehnliche Geraete, und jeder davon
    /// ist ueber sein Geraet schon abgedeckt. Ein Szenenschritt traegt dagegen
    /// ein **Ziel**, und ob das zur Art seines Geraets passt, sagt niemand
    /// sonst — wer aus einem Rollladen ein Licht macht, laesst eine
    /// Positionsangabe zurueck, die nichts mehr tut.
    pub szenenschritte: Vec<StandSzenenschritt>,
    /// Die Zeitplaene.
    ///
    /// Aus demselben Grund hier wie die Szenenschritte: ein Zeitplan traegt
    /// eine **Handlung**, und ob die zur Art seines Ziels passt, sagt niemand
    /// sonst. Wer aus einem Rollladen ein Licht macht, laesst einen Zeitplan
    /// zurueck, der jeden Abend lautlos nichts tut.
    pub zeitplaene: Vec<StandZeitplan>,
    /// Ob ein Standort eingerichtet ist.
    ///
    /// Eine einzelne Angabe im Stand, und sie traegt genau eine Regel: ein
    /// Zeitplan nach Sonnenauf- oder -untergang braucht einen Standort. Ohne
    /// ihn gibt es keine Sonnenzeit — der Zeitplan stuende da und loeste nie
    /// aus.
    pub standort_gesetzt: bool,
}

/// Ein Zeitplan im [`Stand`]. Zeitart und Handlung wieder als Text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StandZeitplan {
    pub id: i64,
    pub name: String,
    /// `"uhr"` oder `"astro"`.
    pub zeitart: String,
    pub geraet_id: Option<i64>,
    pub gruppe_id: Option<i64>,
    pub szene_id: Option<i64>,
    pub handlung_art: Option<String>,
    pub handlung_wert: Option<i64>,
}

/// Ein Szenenschritt im [`Stand`]. Ziel wieder als Text und Zahl.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StandSzenenschritt {
    pub szene_id: i64,
    pub szene: String,
    pub geraet_id: i64,
    /// `"schalten"` oder `"position"`.
    pub art: String,
    pub wert: i64,
}

/// Die Umrechnung eines Messwertgeraets, wie sie von aussen hereinkommt.
///
/// Alle Zahlen sind **Tausendstel**: `roh_min`/`roh_max` die der Kanaleinheit,
/// `anzeige_min`/`anzeige_max` die der Anzeigeeinheit. Fuenf Angaben in einem
/// Typ, weil sie eine sind — vier einzelne Argumente liessen sich halb
/// uebergeben, und eine halbe Umrechnung waere nach einer Seite offen.
///
/// Dieses Crate deutet sie nicht; es haelt sie. Gerechnet wird mit
/// `ha_geraete::Messumrechnung`, und warum dort, steht ebenfalls dort.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UmrechnungEingabe {
    pub einheit: String,
    pub roh_min: i32,
    pub roh_max: i32,
    pub anzeige_min: i32,
    pub anzeige_max: i32,
}

/// Ein Datenpunkt im [`Stand`]: Nummer zum Vergleichen, Name zum Melden.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct StandPunkt {
    /// Die Zeile in `zuordnung`. Sie ueberlebt eine Umbenennung.
    pub zuordnung_id: i64,
    pub name: String,
    /// `"digital"` oder `"analog"` — die Art des Kanals, an dem er haengt.
    ///
    /// Sie steht hier, weil eine Rolle eine Wertart verlangt: ein
    /// Temperaturgeraet auf einem Bit meldete ewig „unbekannt", ein dimmbares
    /// Licht auf einem Schaltausgang bekaeme jeden Befehl abgewiesen — beides
    /// lautlos. Gedeutet wird der Text hier nicht; das tut
    /// `ha_geraete::Rolle::wertart` eine Schicht hoeher.
    pub art: String,
}

/// Ein Geraet im [`Stand`]. `art` und die Rollen wieder als Text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StandGeraet {
    pub id: i64,
    pub name: String,
    pub art: String,
    pub abschaltgrenze_ms: i64,
    /// Gemessene Fahrdauer in Millisekunden; `None` heisst „nie gemessen".
    pub fahrdauer_ms: Option<i64>,
    /// Ob sich das Geraet auch ohne die Steuerung bewegen laesst.
    pub von_hand_verstellbar: bool,
    /// Rolle auf Datenpunkt.
    pub rollen: BTreeMap<String, StandPunkt>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StandVerknuepfung {
    pub id: i64,
    pub eingang: StandPunkt,
    pub ausgang: StandPunkt,
}

/// Ein Wandtaster auf einem Antrieb im [`Stand`].
///
/// Das Ziel steht als **Geraetenummer** und nicht als Datenpunkt: welche Kanaele
/// dazugehoeren, sagen die Rollen des Geraets, und ob es ueberhaupt ein Antrieb
/// ist, deutet erst `ha-api`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StandAntriebsverknuepfung {
    pub id: i64,
    pub eingang: StandPunkt,
    pub geraet_id: i64,
    /// `"auf"` oder `"ab"`. Wie `art` bei der Verknuepfung: als Text, dieses
    /// Crate deutet sie nicht.
    pub richtung: String,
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
pub struct AnalogausgangZeile {
    pub datenpunkt: String,
    pub adresse: String,
    pub einheit: Option<String>,
    /// Tausendstel der Einheit. `None` heisst: keine Grenzen eingetragen, der
    /// Ausgang nimmt keinen Wert an.
    pub grenze_min: Option<i32>,
    pub grenze_max: Option<i32>,
}

/// Ein analoger Kanal, benannt wie in der Zuordnung — Ein- wie Ausgang.
///
/// Die weitere Fassung von [`AnalogausgangZeile`]: dieselben Angaben, dazu die
/// Richtung, und ohne den Filter darauf. Ein **Eingang** hat keine Grenzwerte
/// — es gibt an ihm nichts zu begrenzen —, aber sehr wohl eine Einheit, und
/// ohne sie stuende an einer Temperaturkachel eine Zahl ohne Grad.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalogkanalZeile {
    pub datenpunkt: String,
    pub adresse: String,
    pub richtung: Leserichtung,
    pub einheit: Option<String>,
    pub grenze_min: Option<i32>,
    pub grenze_max: Option<i32>,
}

/// Ein einzelner Ein- oder Ausgang, wie er gespeichert ist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KanalZeile {
    pub adresse: String,
    pub nummer: u16,
    pub richtung: Leserichtung,
    /// `"digital"` oder `"analog"`. Steht als Text — dieses Crate deutet ihn
    /// nicht, `ha_kern::quelle::Kanalart` kennt die Bedeutung.
    pub art: String,
    /// Einheit eines Analogkanals zur Anzeige. `None` an einem Bitkanal.
    pub einheit: Option<String>,
    /// Die Grenzen eines Analogausgangs, in Tausendsteln seiner Einheit.
    ///
    /// `None` heisst **keine eingetragenen Grenzen** — und damit ein Ausgang,
    /// der keinen Wert annimmt. Siehe `ha_kern::analog`.
    pub grenze_min: Option<i32>,
    pub grenze_max: Option<i32>,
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

/// Ein Wandtaster auf einem Antrieb, wie er gespeichert ist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AntriebsverknuepfungZeile {
    pub id: i64,
    pub eingang: String,
    pub eingang_bezeichnung: Option<String>,
    pub geraet_id: i64,
    pub geraet: String,
    /// `"auf"` oder `"ab"`.
    pub richtung: String,
    /// Der Datenpunkt, der das Fahrpaar benennt — die `auf`-Rolle des Geraets.
    ///
    /// `None` heisst: dieses Geraet hat keine `auf`-Rolle und ist damit kein
    /// Antrieb. Der Taster taete dann nichts; der Stimmigkeitstrichter meldet
    /// es.
    pub antrieb: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RaumZeile {
    pub id: i64,
    pub name: String,
    pub reihenfolge: i64,
}

/// Eine Szene, wie sie gespeichert ist.
///
/// Die Ziele stehen als **Text und Zahl**, wie `art` beim Geraet: dieses Crate
/// deutet sie nicht. `ha-geraete` kennt die Bedeutung, `ha-api` uebersetzt an
/// der Grenze.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SzeneZeile {
    pub id: i64,
    pub name: String,
    pub reihenfolge: i64,
    pub schritte: Vec<SzenenschrittZeile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SzenenschrittZeile {
    pub geraet_id: i64,
    /// `"schalten"` oder `"position"`.
    pub art: String,
    /// 0 oder 1 bei `schalten`, Promille bei `position`.
    pub wert: i64,
}

/// Ein Zeitplan, wie er gespeichert ist.
///
/// Alles Fachliche steht als **Text und Zahl**, wie bei [`SzeneZeile`]: dieses
/// Crate deutet weder Zeitarten noch Handlungen. `ha-geraete` kennt die
/// Bedeutung, `ha-api` uebersetzt an der Grenze.
///
/// Genau eine der drei Zielnummern ist gesetzt; ein `CHECK` in der Tabelle
/// haelt das fest, damit es keine Verabredung bleibt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZeitplanZeile {
    pub id: i64,
    pub name: String,
    pub aktiv: bool,
    /// `"uhr"` oder `"astro"`.
    pub zeitart: String,
    pub stunde: Option<u8>,
    pub minute: Option<u8>,
    /// `"aufgang"` oder `"untergang"`.
    pub ereignis: Option<String>,
    pub versatz_minuten: Option<i16>,
    /// Bitmaske der Wochentage, Montag ist Bit 0.
    pub tage: u8,
    pub geraet_id: Option<i64>,
    pub gruppe_id: Option<i64>,
    pub szene_id: Option<i64>,
    /// `"schalten"`, `"position"` oder `"fahren"`; bei einer Szene `None`.
    pub handlung_art: Option<String>,
    pub handlung_wert: Option<i64>,
    /// Der Zeitpunkt der zuletzt ausgefuehrten Ausloesung — nicht der des
    /// Ausfuehrens.
    pub zuletzt_ausgeloest: Option<i64>,
    /// Die erste Ausloesung, die wieder gelten soll.
    pub ausgesetzt_bis: Option<i64>,
}

/// Was beim Anlegen und Aendern hereinkommt.
///
/// Ohne Nummer, ohne `zuletzt_ausgeloest` und ohne `ausgesetzt_bis`: das eine
/// vergibt die Datenbank, die beiden anderen sind Beobachtung und Bedienung und
/// gehen eine Konfigurationsaenderung nichts an.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ZeitplanEingabe {
    pub name: String,
    pub aktiv: bool,
    pub zeitart: String,
    pub stunde: Option<u8>,
    pub minute: Option<u8>,
    pub ereignis: Option<String>,
    pub versatz_minuten: Option<i16>,
    pub tage: u8,
    pub geraet_id: Option<i64>,
    pub gruppe_id: Option<i64>,
    pub szene_id: Option<i64>,
    pub handlung_art: Option<String>,
    pub handlung_wert: Option<i64>,
}

/// Liest eine Zeile der Tabelle `zeitplan`. Die Spaltenreihenfolge steht in den
/// beiden Abfragen und hier — an einer Stelle, damit sie nicht auseinanderlaufen.
fn zeitplanzeile(zeile: &rusqlite::Row<'_>) -> rusqlite::Result<ZeitplanZeile> {
    Ok(ZeitplanZeile {
        id: zeile.get(0)?,
        name: zeile.get(1)?,
        aktiv: zeile.get(2)?,
        zeitart: zeile.get(3)?,
        stunde: zeile.get(4)?,
        minute: zeile.get(5)?,
        ereignis: zeile.get(6)?,
        versatz_minuten: zeile.get(7)?,
        tage: zeile.get(8)?,
        geraet_id: zeile.get(9)?,
        gruppe_id: zeile.get(10)?,
        szene_id: zeile.get(11)?,
        handlung_art: zeile.get(12)?,
        handlung_wert: zeile.get(13)?,
        zuletzt_ausgeloest: zeile.get(14)?,
        ausgesetzt_bis: zeile.get(15)?,
    })
}

/// Eine Gruppe, wie sie gespeichert ist.
///
/// Die Mitglieder stehen als **Geraetenummern**. Ob sie sich gemeinsam bedienen
/// lassen, deutet erst `ha-api`: dazu gehoert die Geraeteart, und dieses Crate
/// fuehrt sie nur als Text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GruppeZeile {
    pub id: i64,
    pub name: String,
    pub reihenfolge: i64,
    pub mitglieder: Vec<i64>,
}

/// Auf welchem Weg eine Fahrdauer hereinkam.
///
/// Bewusst ein Typ und kein `&str`: der Wert steht in einer CHECK-Liste, und
/// ein Tippfehler soll beim Uebersetzen auffallen und nicht erst, wenn die
/// Datenbank die Zeile abweist. **Kein `#[non_exhaustive]`** — kaeme je eine
/// dritte Herkunft dazu, muss jede Stelle, die sie anzeigt, einen Fehler
/// werfen statt sie stillschweigend als „von Hand" auszugeben.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Herkunft {
    /// Mit dem gefuehrten Ablauf gemessen, auf eine halbe Sekunde genau.
    Gemessen,
    /// Von Hand eingetragen. Die Vorgabe: wer nichts anderes sagt, hat
    /// getippt — und eine getippte Zahl ist oft geschaetzt.
    #[default]
    Hand,
}

impl Herkunft {
    /// Der Wert, wie er in der Spalte steht. Siehe die CHECK-Liste in
    /// `schema.rs`.
    pub fn text(self) -> &'static str {
        match self {
            Self::Gemessen => "gemessen",
            Self::Hand => "hand",
        }
    }

    /// Deutet, was aus der Datenbank oder von aussen kommt.
    pub fn aus_text(text: &str) -> Result<Self, KonfigFehler> {
        match text {
            "gemessen" => Ok(Self::Gemessen),
            "hand" => Ok(Self::Hand),
            _ => Err(KonfigFehler::HerkunftUnbekannt(text.to_owned())),
        }
    }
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
    pub abschaltgrenze_ms: i64,
    /// Gemessene Fahrdauer von Endlage zu Endlage, in Millisekunden.
    ///
    /// `None` heisst „noch nie gemessen" — dann hat der Antrieb keine
    /// Position. Bewusst nicht mit einem gerechneten Vorgabewert gefuellt:
    /// eine geratene Fahrdauer erzeugt eine Position, die echt aussieht und
    /// falsch ist. Siehe die Spalte in `schema.rs`.
    pub fahrdauer_ms: Option<i64>,
    /// Woher die Fahrdauer stammt: `"gemessen"` oder `"hand"`.
    ///
    /// `None` heisst „nicht bekannt" und hat zwei Ursachen: es gibt keine
    /// Fahrdauer, oder sie stammt aus der Zeit vor MIGRATION_8. Geraten wird
    /// nichts — eine falsche Herkunft beantwortete genau die Frage falsch,
    /// fuer die sie da ist.
    pub fahrdauer_herkunft: Option<String>,
    /// Der Tag, an dem die Fahrdauer zuletzt gesetzt wurde, als `JJJJ-MM-TT`.
    ///
    /// Steht und faellt mit [`GeraetZeile::fahrdauer_herkunft`]: eine Herkunft
    /// ohne Datum sagte nur halb so viel, denn „gemessen" von vor fuenf Jahren
    /// ist eine andere Auskunft als „gemessen" von gestern.
    pub fahrdauer_seit: Option<String>,
    /// Die Einheit, in der dieses Geraet seinen Wert anzeigt (`"m/s"`, `"lx"`).
    ///
    /// Nur an einem Messwertgeraet belegt. Sie ist **nicht** die Einheit des
    /// Kanals: die steht am Kanal und kommt aus dem Klemmentreiber.
    pub anzeige_einheit: Option<String>,
    /// Der Rohbereich der Umrechnung, in Tausendsteln der **Kanaleinheit**.
    ///
    /// Alle vier zusammen oder keiner. Was sie bedeuten, steht bei
    /// `ha_geraete::Messumrechnung`.
    pub roh_min: Option<i32>,
    pub roh_max: Option<i32>,
    /// Der Anzeigebereich, in Tausendsteln der Anzeigeeinheit. Er darf fallend
    /// sein.
    pub anzeige_min: Option<i32>,
    pub anzeige_max: Option<i32>,
    /// Woher die Umrechnung stammt: `"gemessen"` oder `"hand"`, samt Tag.
    ///
    /// Dieselbe Auskunft und derselbe Grund wie bei der Fahrdauer: wer 0–10 V
    /// auf 0–30 m/s abbildet, hat die Zahlen entweder im Datenblatt gelesen
    /// oder geschaetzt, und in zwei Jahren steht die Frage im Raum.
    pub umrechnung_herkunft: Option<String>,
    pub umrechnung_seit: Option<String>,
    /// Ob sich dieses Geraet auch ohne die Steuerung bewegen laesst.
    ///
    /// Vorgabe `true` — die sichere Seite. Nur bei `false` ueberlebt die
    /// Position einen Neustart; siehe [`Konfiguration::antriebspositionen`].
    pub von_hand_verstellbar: bool,
    /// Was dieses Geraet zuletzt geleuchtet hat, in Tausendsteln der
    /// Kanaleinheit. `None` heisst „noch nie eingestellt".
    ///
    /// # Warum eine Beobachtung in dieser Zeile steht
    ///
    /// Weil sie an **jedem** Befehlsweg gebraucht wird: „an" heisst der
    /// zuletzt eingestellte Wert, und das gilt am Panel, in der Gruppe, in der
    /// Szene, im Zeitplan und im Zentralbefehl. Als getrennte Auskunft musste
    /// jeder dieser Wege sie einzeln dazuholen, und der vergessene waere ein
    /// Licht, das beim Einschalten blendet.
    ///
    /// Die Antriebsposition steht deshalb nicht hier: die braucht nur die
    /// **Anzeige**, und dort holt eine Stelle sie sich. In der Sicherung steht
    /// beides nicht — sie sind Beobachtungen, keine Konfiguration.
    pub dimmwert: Option<i32>,
    /// Rolle auf Datenpunktnamen.
    pub rollen: BTreeMap<String, String>,
}

/// Wo ein Antrieb zuletzt stand, wie es die Bedien-Welt festgehalten hat.
///
/// **Keine Konfiguration, sondern eine Beobachtung.** Sie geht deshalb nicht in
/// die Sicherung; die Gruende stehen an der Tabelle in `schema.rs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AntriebspositionZeile {
    pub geraet_id: i64,
    /// Promille von der oberen Endlage. `None` heisst unbekannt — nicht null.
    pub position: Option<i64>,
    /// Ob der Antrieb fuhr, als dieser Stand geschrieben wurde.
    ///
    /// Ist er gesetzt, bekommt die Position beim Start einen **Zuschlag** in
    /// Fahrtrichtung: waehrend der Fahrt wird mitgeschrieben, aber der letzte
    /// Satz ist um einen Schreibschritt alt, und nach dem Ausfall laeuft der
    /// Antrieb noch bis zur Watchdog-Abschaltung weiter. Wie gross der Zuschlag
    /// ist, entscheidet `ha_api::startlagen_lesen`.
    pub fuhr: bool,
    /// In welche Richtung er fuhr — `"auf"`, `"ab"`, oder `None` im
    /// Stillstand.
    ///
    /// Sagt fuer sich schon alles, was [`AntriebspositionZeile::fuhr`] sagt.
    /// Beide stehen trotzdem da: eine Anlage, die vor Schemaversion 12
    /// eingerichtet wurde, hat Saetze mit `fuhr` und ohne Richtung, und die
    /// muessen weiter zu deuten sein.
    pub richtung: Option<String>,
    /// Wann dieser Satz geschrieben wurde, in Unix-Sekunden. `None` bei
    /// Saetzen aus der Zeit vor Schemaversion 12.
    ///
    /// **Fuer die Anzeige, nicht fuer die Rechnung.** Wie lange der Rechner aus
    /// war, sagt nichts darueber, wie weit der Behang gekommen ist — die
    /// Klemme hat ihn nach 100 ms abgeschaltet.
    pub gespeichert_am: Option<i64>,
}

impl Konfiguration {
    /// Oeffnet die Datenbankdatei und bringt sie auf den aktuellen Stand.
    pub fn oeffnen(pfad: &Path, pruefung: Stimmigkeitspruefung) -> Result<Self, KonfigFehler> {
        Self::aus_verbindung(Connection::open(pfad)?, pruefung)
    }

    /// Eine Datenbank nur im Arbeitsspeicher. Fuer Tests.
    pub fn im_speicher(pruefung: Stimmigkeitspruefung) -> Result<Self, KonfigFehler> {
        Self::aus_verbindung(Connection::open_in_memory()?, pruefung)
    }

    /// Eine Pruefung, die alles durchlaesst.
    ///
    /// **Nicht fuer den Betrieb.** Sie ist fuer Tests, die das Verhalten der
    /// Datenbank selbst pruefen und dafuer keine Fachregel brauchen — dieses
    /// Crate kann die echte Regel gar nicht bilden, es kennt `ha-geraete`
    /// nicht. Wer eine Anlage baut, reicht die echte herein; welche das ist,
    /// steht in `ha_api::stimmigkeit`.
    pub fn ohne_pruefung() -> Stimmigkeitspruefung {
        Box::new(|_| Vec::new())
    }

    fn aus_verbindung(
        mut verbindung: Connection,
        pruefung: Stimmigkeitspruefung,
    ) -> Result<Self, KonfigFehler> {
        // Ausserhalb jeder Transaktion zu setzen, sonst wirkt es nicht.
        verbindung.pragma_update(None, "foreign_keys", true)?;
        // Schreiber und Leser behindern einander nicht — die Bedien-Welt greift
        // aus mehreren Anfragen gleichzeitig zu.
        verbindung.pragma_update(None, "journal_mode", "WAL")?;
        schema::migrieren(&mut verbindung)?;
        Ok(Self {
            verbindung,
            pruefung,
            tiefe: 0,
        })
    }

    // ----- Stimmigkeit -----------------------------------------------------

    /// Der Konfigurationsstand, wie die Stimmigkeitsregel ihn sieht.
    pub fn stand(&self) -> Result<Stand, KonfigFehler> {
        let mut geraete: Vec<StandGeraet> = self
            .verbindung
            .prepare(
                "SELECT id, name, art, abschaltgrenze_ms, fahrdauer_ms, von_hand_verstellbar
                 FROM geraet ORDER BY id",
            )?
            .query_map([], |zeile| {
                Ok(StandGeraet {
                    id: zeile.get(0)?,
                    name: zeile.get(1)?,
                    art: zeile.get(2)?,
                    abschaltgrenze_ms: zeile.get(3)?,
                    fahrdauer_ms: zeile.get(4)?,
                    von_hand_verstellbar: zeile.get(5)?,
                    rollen: BTreeMap::new(),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut rollen = self.verbindung.prepare(
            "SELECT gd.rolle, z.id, z.datenpunkt, k.art
             FROM geraet_datenpunkt gd
             JOIN zuordnung z ON z.id = gd.zuordnung_id
             JOIN kanal k ON k.id = z.kanal_id
             WHERE gd.geraet_id = ?1",
        )?;
        for geraet in &mut geraete {
            geraet.rollen = rollen
                .query_map(params![geraet.id], |zeile| {
                    Ok((
                        zeile.get::<_, String>(0)?,
                        StandPunkt {
                            zuordnung_id: zeile.get(1)?,
                            name: zeile.get(2)?,
                            art: zeile.get(3)?,
                        },
                    ))
                })?
                .collect::<Result<BTreeMap<_, _>, _>>()?;
        }

        let verknuepfungen = self
            .verbindung
            .prepare(
                "SELECT v.id, ein.id, ein.datenpunkt, aus.id, aus.datenpunkt, eink.art, ausk.art
                 FROM verknuepfung v
                 JOIN zuordnung ein ON ein.id = v.eingang_id
                 JOIN zuordnung aus ON aus.id = v.ausgang_id
                 JOIN kanal eink ON eink.id = ein.kanal_id
                 JOIN kanal ausk ON ausk.id = aus.kanal_id
                 ORDER BY v.id",
            )?
            .query_map([], |zeile| {
                Ok(StandVerknuepfung {
                    id: zeile.get(0)?,
                    eingang: StandPunkt {
                        zuordnung_id: zeile.get(1)?,
                        name: zeile.get(2)?,
                        art: zeile.get(5)?,
                    },
                    ausgang: StandPunkt {
                        zuordnung_id: zeile.get(3)?,
                        name: zeile.get(4)?,
                        art: zeile.get(6)?,
                    },
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let antriebsverknuepfungen = self
            .verbindung
            .prepare(
                "SELECT a.id, ein.id, ein.datenpunkt, a.geraet_id, a.richtung, k.art
                 FROM antriebsverknuepfung a
                 JOIN zuordnung ein ON ein.id = a.eingang_id
                 JOIN kanal k ON k.id = ein.kanal_id
                 ORDER BY a.id",
            )?
            .query_map([], |zeile| {
                Ok(StandAntriebsverknuepfung {
                    id: zeile.get(0)?,
                    eingang: StandPunkt {
                        zuordnung_id: zeile.get(1)?,
                        name: zeile.get(2)?,
                        art: zeile.get(5)?,
                    },
                    geraet_id: zeile.get(3)?,
                    richtung: zeile.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let szenenschritte = self
            .verbindung
            .prepare(
                "SELECT ss.szene_id, s.name, ss.geraet_id, ss.art, ss.wert
                 FROM szene_schritt ss
                 JOIN szene s ON s.id = ss.szene_id
                 ORDER BY ss.szene_id, ss.geraet_id",
            )?
            .query_map([], |zeile| {
                Ok(StandSzenenschritt {
                    szene_id: zeile.get(0)?,
                    szene: zeile.get(1)?,
                    geraet_id: zeile.get(2)?,
                    art: zeile.get(3)?,
                    wert: zeile.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let zeitplaene = self
            .verbindung
            .prepare(
                "SELECT id, name, zeitart, geraet_id, gruppe_id, szene_id,
                        handlung_art, handlung_wert
                 FROM zeitplan ORDER BY id",
            )?
            .query_map([], |zeile| {
                Ok(StandZeitplan {
                    id: zeile.get(0)?,
                    name: zeile.get(1)?,
                    zeitart: zeile.get(2)?,
                    geraet_id: zeile.get(3)?,
                    gruppe_id: zeile.get(4)?,
                    szene_id: zeile.get(5)?,
                    handlung_art: zeile.get(6)?,
                    handlung_wert: zeile.get(7)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        Ok(Stand {
            geraete,
            verknuepfungen,
            antriebsverknuepfungen,
            szenenschritte,
            zeitplaene,
            standort_gesetzt: self.standort()?.is_some(),
        })
    }

    /// Was am gespeicherten Stand gerade nicht stimmt.
    ///
    /// Im Regelfall leer. Nicht leer heisst: eine Altlast wird **geduldet** —
    /// abgewiesen wird nur, was neu hinzukommt. Die Oberflaeche soll sie zeigen
    /// koennen, denn ein geduldeter Verstoss, den niemand sieht, liegt jahrelang
    /// herum und faellt erst auf, wenn ein Backup daran scheitert.
    pub fn verstoesse(&self) -> Result<Vec<Verstoss>, KonfigFehler> {
        Ok((self.pruefung)(&self.stand()?))
    }

    /// Der einzige Weg, der schreibt.
    ///
    /// Fuehrt `schritt` aus und nimmt danach den Stand ab, der dasteht. Kommt
    /// dabei ein Verstoss hinzu, den es vorher nicht gab, wird alles
    /// zurueckgenommen — die Datenbank steht dann unveraendert da.
    ///
    /// # Warum der Zustand geprueft wird und nicht der Vorgang
    ///
    /// Es gab sieben Wege in denselben verbotenen Zustand, und jeder wurde
    /// einzeln gefunden und einzeln geschlossen. Der achte wuerde auch
    /// vergessen. Eine Regel, die den **Stand** abnimmt, gilt fuer jeden
    /// Schreibweg, auch fuer den, den noch niemand geschrieben hat.
    ///
    /// # Warum nur neue Verstoesse abgewiesen werden
    ///
    /// Ein Stand aus einem aelteren Programmstand kann bereits einen Verstoss
    /// enthalten. Wiese diese Pruefung ihn hart ab, schluege **jeder** weitere
    /// Schreibvorgang fehl: der Nutzer benennt einen Raum um und bekommt eine
    /// Meldung ueber eine Verknuepfung, mit der er nichts zu tun hat. Er kaeme
    /// aus seiner Konfiguration nicht mehr heraus — auch nicht, um die Altlast
    /// aufzuraeumen.
    ///
    /// Verglichen wird ueber [`Verstoss::kennung`], nie ueber den Meldungstext.
    ///
    /// # Warum roher Sicherungspunkt statt `Transaction`
    ///
    /// Ein `Transaction` von rusqlite leiht die Verbindung aus, und dann liesse
    /// sich `schritt` nicht mehr aufrufen — der braucht sie selbst. Als reines
    /// SQL haelt niemand eine Ausleihe, und **jeder vorhandene Methodenrumpf
    /// bleibt, wie er ist**: `self.verbindung.execute(...)` nimmt am offenen
    /// Sicherungspunkt teil, ohne davon zu wissen. `SAVEPOINT` statt `BEGIN`,
    /// damit Schachtelung nicht scheitert.
    fn schreiben<T>(
        &mut self,
        schritt: impl FnOnce(&mut Self) -> Result<T, KonfigFehler>,
    ) -> Result<T, KonfigFehler> {
        let punkt = format!("stimmig{}", self.tiefe);
        self.verbindung
            .execute_batch(&format!("SAVEPOINT {punkt}"))?;
        self.tiefe += 1;

        let ergebnis = (|| {
            let vorher: Vec<String> = self
                .verstoesse()?
                .into_iter()
                .map(|verstoss| verstoss.kennung)
                .collect();
            let wert = schritt(self)?;
            let neue: Vec<Verstoss> = self
                .verstoesse()?
                .into_iter()
                .filter(|verstoss| !vorher.contains(&verstoss.kennung))
                .collect();
            if neue.is_empty() {
                Ok(wert)
            } else {
                Err(KonfigFehler::StandUnstimmig(neue))
            }
        })();

        self.tiefe -= 1;
        match ergebnis {
            Ok(wert) => {
                self.verbindung.execute_batch(&format!("RELEASE {punkt}"))?;
                Ok(wert)
            }
            Err(fehler) => {
                // Der Rueckweg darf den eigentlichen Fehler nicht verdecken:
                // scheitert er auch noch, ist die Meldung darueber die
                // uninteressantere von beiden.
                let _ = self
                    .verbindung
                    .execute_batch(&format!("ROLLBACK TO {punkt}; RELEASE {punkt}"));
                Err(fehler)
            }
        }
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
        self.schreiben(|k| k.bus_sichern_ungeprueft(quellen_id, name, art, schnittstelle))
    }

    fn bus_sichern_ungeprueft(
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
        self.schreiben(|k| k.scan_sichern_ungeprueft(bus_id, funde, zeitpunkt))
    }

    fn scan_sichern_ungeprueft(
        &mut self,
        bus_id: i64,
        funde: &[Kanalfund],
        zeitpunkt: i64,
    ) -> Result<(), KonfigFehler> {
        // Keine eigene Transaktion mehr: `schreiben` haelt bereits einen
        // Sicherungspunkt, und SQLite laesst darin kein zweites BEGIN zu.
        let transaktion = &self.verbindung;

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
                // Wechselt ein Kanal die Art, verliert er seine Grenzen. Das ist
                // kein Aufraeumen, sondern eine Zusage: die Grenzen gehoerten
                // zu dem, was vorher an diesem Draht hing. Steckt dort jetzt
                // eine andere Klemme, waeren sie ein Bereich fuer ein Geraet,
                // das niemand mehr gesehen hat — und die Tabelle liesse sie an
                // einem Bitkanal ohnehin nicht stehen.
                "INSERT INTO kanal (bus_id, klemme_id, adresse, nummer, richtung, art, einheit)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT (bus_id, adresse) DO UPDATE
                   SET klemme_id = excluded.klemme_id,
                       nummer = excluded.nummer,
                       richtung = excluded.richtung,
                       art = excluded.art,
                       einheit = excluded.einheit,
                       grenze_min = CASE WHEN excluded.art = kanal.art
                                         THEN kanal.grenze_min END,
                       grenze_max = CASE WHEN excluded.art = kanal.art
                                         THEN kanal.grenze_max END",
                params![
                    bus_id,
                    klemme_id,
                    fund.adresse.text(),
                    i64::from(fund.kanal),
                    richtung_als_text(fund.richtung),
                    art_als_text(&fund.art),
                    einheit_aus(&fund.art)
                ],
            )?;
        }

        transaktion.execute(
            "UPDATE bus SET zuletzt_gescannt = ?2 WHERE id = ?1",
            params![bus_id, zeitpunkt],
        )?;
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
            "SELECT k.adresse, k.nummer, k.richtung, k.art, k.einheit,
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
                art: art_aus_text(&zeile.get::<_, String>(3)?, zeile.get(4)?),
                klemme: Klemmenangabe {
                    position: zeile.get::<_, i64>(5)? as u16,
                    hersteller: zeile.get(6)?,
                    typ: zeile.get(7)?,
                    revision: zeile.get::<_, i64>(8)? as u32,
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
            "SELECT k.adresse, k.nummer, k.richtung, z.datenpunkt, z.bezeichnung,
                    k.art, k.einheit, k.grenze_min, k.grenze_max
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
                        art: zeile.get(5)?,
                        einheit: zeile.get(6)?,
                        grenze_min: zeile.get(7)?,
                        grenze_max: zeile.get(8)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            klemmen.push(klemme);
        }

        Ok(klemmen)
    }

    // ----- Grenzwerte analoger Ausgaenge -----------------------------------

    /// Traegt die Grenzen eines Analogausgangs ein — oder nimmt sie zurueck.
    ///
    /// `bereich` ist `None`, um die Grenzen zu loeschen. Danach nimmt der
    /// Ausgang keinen Wert mehr an; das ist keine Nebenwirkung, sondern die
    /// Zusage von Sicherheitsregel 5, siehe `ha_kern::analog`.
    ///
    /// Die Werte sind **Tausendstel der Kanaleinheit**: 20 % sind `20_000`.
    ///
    /// # Warum hier geprueft wird, obwohl die Datenbank dieselben Regeln kennt
    ///
    /// Weil eine abgewiesene Eingabe dem Nutzer sagen soll, was falsch war. Die
    /// CHECK-Regeln der Tabelle sind der Boden, auf den nichts durchfaellt —
    /// aber sie melden sich als „constraint failed", und damit ist niemandem
    /// geholfen, der gerade zwei Zahlen eingetippt hat.
    pub fn kanal_grenzen_setzen(
        &mut self,
        adresse: &str,
        bereich: Option<(i32, i32)>,
    ) -> Result<(), KonfigFehler> {
        self.schreiben(|k| k.kanal_grenzen_setzen_ungeprueft(adresse, bereich))
    }

    fn kanal_grenzen_setzen_ungeprueft(
        &mut self,
        adresse: &str,
        bereich: Option<(i32, i32)>,
    ) -> Result<(), KonfigFehler> {
        let (art, richtung): (String, String) = self
            .verbindung
            .query_row(
                "SELECT art, richtung FROM kanal WHERE adresse = ?1",
                params![adresse],
                |zeile| Ok((zeile.get(0)?, zeile.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| KonfigFehler::KanalUnbekannt(adresse.to_owned()))?;

        if let Some((min, max)) = bereich {
            // **Und die Richtung zaehlt mit.** Ein Temperaturfuehler ist ein
            // Analogkanal, aber an ihm gaebe es nichts zu begrenzen: er misst,
            // was ist. Eingetragene Zahlen stuenden dort fuer immer wirkungslos
            // herum — `analogausgaenge` liest nur Ausgaenge, und die
            // Sicherheitsschicht bekaeme sie nie zu sehen. Eine Grenze, die
            // nichts begrenzt, ist schlimmer als keine.
            if art != "analog" || richtung != "ausgang" {
                return Err(KonfigFehler::GrenzenNurAnAnalogkanal(adresse.to_owned()));
            }
            if min > max {
                return Err(KonfigFehler::GrenzenVerdreht { min, max });
            }
        }

        let (min, max) = match bereich {
            Some((min, max)) => (Some(min), Some(max)),
            None => (None, None),
        };
        self.verbindung.execute(
            "UPDATE kanal SET grenze_min = ?2, grenze_max = ?3 WHERE adresse = ?1",
            params![adresse, min, max],
        )?;
        Ok(())
    }

    /// Alle Analogausgaenge mit ihren Grenzen, benannt wie in der Zuordnung.
    ///
    /// # Auch die unbenannten
    ///
    /// Ein unbenannter Kanal ist **nicht** unbedienbar: `zuordnung_aufbauen`
    /// nimmt ihn ueber `unbenannte_uebernehmen` unter seiner Adresse auf, und
    /// genau so faehrt der Zyklus ihn ab. Faende er hier nicht statt, waere ein
    /// frisch gescannter Analogausgang der Sicherheitsschicht als gewoehnlicher
    /// Schaltausgang bekannt — ein `Schalten` mit `true` liefe durch, und erst
    /// der Adapter wiese ihn ab, in jedem Takt neu.
    ///
    /// Deshalb LEFT JOIN und `COALESCE`: derselbe Name, unter dem der Kanal
    /// auch sonst gefuehrt wird.
    ///
    /// Aufgenommen wird **jeder** benannte Analogausgang, auch der ohne
    /// eingetragene Grenzen. Genau das ist der Unterschied, aus dem die
    /// Sicherheitsschicht ihre Antwort zieht: „analog, aber ohne Grenze" muss
    /// sie von „gar kein Analogausgang" unterscheiden koennen, sonst liefe ein
    /// Schaltbefehl auf einen Dimmer.
    pub fn analogausgaenge(&self) -> Result<Vec<AnalogausgangZeile>, KonfigFehler> {
        Ok(self
            .analogkanaele()?
            .into_iter()
            .filter(|zeile| zeile.richtung == Leserichtung::Ausgang)
            .map(|zeile| AnalogausgangZeile {
                datenpunkt: zeile.datenpunkt,
                adresse: zeile.adresse,
                einheit: zeile.einheit,
                grenze_min: zeile.grenze_min,
                grenze_max: zeile.grenze_max,
            })
            .collect())
    }

    /// Alle analogen Kanaele, Ein- wie Ausgaenge.
    ///
    /// Die weitere Fassung von [`Konfiguration::analogausgaenge`], und beide
    /// lesen dieselbe Abfrage: zwei getrennte liefen auseinander, sobald jemand
    /// eine davon anfasst.
    ///
    /// Gebraucht wird sie fuer die **Anzeige**: ein Temperaturgeraet haengt an
    /// einem Eingang, und ohne seine Einheit stuende an der Kachel eine Zahl
    /// ohne Grad.
    pub fn analogkanaele(&self) -> Result<Vec<AnalogkanalZeile>, KonfigFehler> {
        let mut abfrage = self.verbindung.prepare(
            "SELECT COALESCE(z.datenpunkt, k.adresse), k.adresse, k.richtung,
                    k.einheit, k.grenze_min, k.grenze_max
             FROM kanal k
             LEFT JOIN zuordnung z ON z.kanal_id = k.id
             WHERE k.art = 'analog'
             ORDER BY 1",
        )?;
        let zeilen = abfrage
            .query_map([], |zeile| {
                Ok(AnalogkanalZeile {
                    datenpunkt: zeile.get(0)?,
                    adresse: zeile.get(1)?,
                    richtung: richtung_aus_text(&zeile.get::<_, String>(2)?),
                    einheit: zeile.get(3)?,
                    grenze_min: zeile.get(4)?,
                    grenze_max: zeile.get(5)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(zeilen)
    }

    // ----- Zuordnung -------------------------------------------------------

    /// Benennt einen Kanal, oder benennt ihn um.
    pub fn zuordnung_setzen(
        &mut self,
        adresse: &str,
        datenpunkt: &str,
        bezeichnung: Option<&str>,
    ) -> Result<(), KonfigFehler> {
        self.schreiben(|k| k.zuordnung_setzen_ungeprueft(adresse, datenpunkt, bezeichnung))
    }

    fn zuordnung_setzen_ungeprueft(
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
        self.schreiben(|k| k.zuordnung_loesen_ungeprueft(adresse))
    }

    fn zuordnung_loesen_ungeprueft(&mut self, adresse: &str) -> Result<bool, KonfigFehler> {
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
        self.schreiben(|k| k.verknuepfung_anlegen_ungeprueft(eingang, ausgang, art))
    }

    fn verknuepfung_anlegen_ungeprueft(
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
        self.schreiben(|k| {
            if Eingangsart::aus_text(art).is_none() {
                return Err(KonfigFehler::EingangsartUnbekannt(art.to_owned()));
            }
            let betroffen = k.verbindung.execute(
                "UPDATE verknuepfung SET art = ?2 WHERE id = ?1",
                params![id, art],
            )?;
            Ok(betroffen > 0)
        })
    }

    /// Loescht eine Verknuepfung. `false` heisst: es gab keine mit dieser Nummer.
    pub fn verknuepfung_loeschen(&mut self, id: i64) -> Result<bool, KonfigFehler> {
        self.schreiben(|k| {
            let betroffen = k
                .verbindung
                .execute("DELETE FROM verknuepfung WHERE id = ?1", params![id])?;
            Ok(betroffen > 0)
        })
    }

    // ----- Wandtaster auf Antrieben ----------------------------------------

    /// Alle Antriebsverknuepfungen, wie die Konfigurationsansicht sie zeigt.
    pub fn antriebsverknuepfungen(&self) -> Result<Vec<AntriebsverknuepfungZeile>, KonfigFehler> {
        let mut abfrage = self.verbindung.prepare(
            "SELECT a.id, ein.datenpunkt, ein.bezeichnung, g.id, g.name, a.richtung, auf.datenpunkt
             FROM antriebsverknuepfung a
             JOIN zuordnung ein ON ein.id = a.eingang_id
             JOIN geraet g ON g.id = a.geraet_id
             LEFT JOIN geraet_datenpunkt gd
                    ON gd.geraet_id = g.id AND gd.rolle = 'auf'
             LEFT JOIN zuordnung auf ON auf.id = gd.zuordnung_id
             ORDER BY g.name, ein.datenpunkt",
        )?;
        let zeilen = abfrage
            .query_map([], |zeile| {
                Ok(AntriebsverknuepfungZeile {
                    id: zeile.get(0)?,
                    eingang: zeile.get(1)?,
                    eingang_bezeichnung: zeile.get(2)?,
                    geraet_id: zeile.get(3)?,
                    geraet: zeile.get(4)?,
                    richtung: zeile.get(5)?,
                    antrieb: zeile.get(6)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(zeilen)
    }

    /// Legt einen Wandtaster auf einem Antrieb an. Liefert seine Nummer.
    ///
    /// Geprueft wird, was der Nutzer sofort erklaert bekommen soll: der Eingang
    /// muss **benannt** sein und ein Eingang, die Richtung muss `auf` oder `ab`
    /// heissen, das Geraet muss es geben, und dieselbe Strecke darf es nicht
    /// zweimal geben.
    ///
    /// **Nicht** geprueft wird hier, ob das Geraet ein Antrieb ist: dieses Crate
    /// deutet keine Geraetearten. Das erledigt der Stimmigkeitstrichter in
    /// `ha-api`, und zwar am Zustand statt am Vorgang — sonst faende niemand den
    /// Taster, der erst dadurch ins Leere zeigt, dass jemand das Geraet spaeter
    /// zu einem Licht macht.
    pub fn antriebsverknuepfung_anlegen(
        &mut self,
        eingang: &str,
        geraet_id: i64,
        richtung: &str,
    ) -> Result<i64, KonfigFehler> {
        self.schreiben(|k| {
            if Fahrtrichtung::aus_text(richtung).is_none() {
                return Err(KonfigFehler::FahrtrichtungUnbekannt(richtung.to_owned()));
            }
            let eingang_id = k.zuordnung_id_pruefen(eingang, Leserichtung::Eingang)?;
            let geraet = k.geraet_name(geraet_id)?;

            let vorhanden: Option<i64> = k
                .verbindung
                .query_row(
                    "SELECT id FROM antriebsverknuepfung
                     WHERE eingang_id = ?1 AND geraet_id = ?2",
                    params![eingang_id, geraet_id],
                    |zeile| zeile.get(0),
                )
                .optional()?;
            if vorhanden.is_some() {
                return Err(KonfigFehler::AntriebsverknuepfungVorhanden {
                    eingang: eingang.to_owned(),
                    geraet,
                });
            }

            k.verbindung.execute(
                "INSERT INTO antriebsverknuepfung (eingang_id, geraet_id, richtung)
                 VALUES (?1, ?2, ?3)",
                params![eingang_id, geraet_id, richtung],
            )?;
            Ok(k.verbindung.last_insert_rowid())
        })
    }

    /// Aendert die Fahrtrichtung. `false` heisst: es gibt keine mit dieser
    /// Nummer.
    pub fn antriebsverknuepfung_richtung_setzen(
        &mut self,
        id: i64,
        richtung: &str,
    ) -> Result<bool, KonfigFehler> {
        self.schreiben(|k| {
            if Fahrtrichtung::aus_text(richtung).is_none() {
                return Err(KonfigFehler::FahrtrichtungUnbekannt(richtung.to_owned()));
            }
            let betroffen = k.verbindung.execute(
                "UPDATE antriebsverknuepfung SET richtung = ?2 WHERE id = ?1",
                params![id, richtung],
            )?;
            Ok(betroffen > 0)
        })
    }

    /// Loescht einen Wandtaster. `false` heisst: es gab keinen mit dieser Nummer.
    pub fn antriebsverknuepfung_loeschen(&mut self, id: i64) -> Result<bool, KonfigFehler> {
        self.schreiben(|k| {
            let betroffen = k.verbindung.execute(
                "DELETE FROM antriebsverknuepfung WHERE id = ?1",
                params![id],
            )?;
            Ok(betroffen > 0)
        })
    }

    /// Der Name eines Geraets, oder ein Fehler, wenn es keines mit dieser
    /// Nummer gibt.
    fn geraet_name(&self, geraet_id: i64) -> Result<String, KonfigFehler> {
        self.verbindung
            .query_row(
                "SELECT name FROM geraet WHERE id = ?1",
                params![geraet_id],
                |zeile| zeile.get(0),
            )
            .optional()?
            .ok_or(KonfigFehler::GeraetUnbekannt(geraet_id))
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

        // Der Antrieb wird ueber die `auf`-Rolle seines Geraets benannt: ein
        // Fahrbefehl nimmt jeden der beiden Datenpunkte eines Paares als
        // Kennung an. Ein Geraet ohne `auf`-Rolle ist kein Antrieb — die Zeile
        // faellt hier weg statt zu raten, und der Stimmigkeitstrichter sagt
        // dem Nutzer warum.
        let antriebe = self
            .antriebsverknuepfungen()?
            .into_iter()
            .filter_map(|zeile| {
                let antrieb = zeile.antrieb?;
                let richtung = Fahrtrichtung::aus_text(&zeile.richtung)?;
                Some(Antriebsverknuepfung {
                    eingang: DatenpunktId::neu(zeile.eingang),
                    antrieb: DatenpunktId::neu(antrieb),
                    richtung,
                })
            })
            .collect();

        Ok(Verknuepfungen::neu(eintraege, antriebe))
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
    ///
    /// **Die Wandtaster auf Antrieben zaehlen mit.** Sie haengen mit
    /// `ON DELETE CASCADE` an derselben Zuordnungszeile; ohne diese Zeile
    /// loeschte das Loesen eines Namens sie lautlos mit.
    fn verknuepfungen_an(&self, datenpunkt: &str) -> Result<Vec<String>, KonfigFehler> {
        let mut an_antrieben = self.verbindung.prepare(
            "SELECT ein.datenpunkt, a.richtung, g.name
             FROM antriebsverknuepfung a
             JOIN zuordnung ein ON ein.id = a.eingang_id
             JOIN geraet g ON g.id = a.geraet_id
             WHERE ein.datenpunkt = ?1
             ORDER BY g.name",
        )?;
        let mut zeilen = an_antrieben
            .query_map(params![datenpunkt], |zeile| {
                let eingang: String = zeile.get(0)?;
                let richtung: String = zeile.get(1)?;
                let geraet: String = zeile.get(2)?;
                Ok(format!("{eingang} → {geraet} ({richtung})"))
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut abfrage = self.verbindung.prepare(
            "SELECT ein.datenpunkt, aus.datenpunkt
             FROM verknuepfung v
             JOIN zuordnung ein ON ein.id = v.eingang_id
             JOIN zuordnung aus ON aus.id = v.ausgang_id
             WHERE ein.datenpunkt = ?1 OR aus.datenpunkt = ?1
             ORDER BY ein.datenpunkt, aus.datenpunkt",
        )?;
        zeilen.extend(
            abfrage
                .query_map(params![datenpunkt], |zeile| {
                    let eingang: String = zeile.get(0)?;
                    let ausgang: String = zeile.get(1)?;
                    Ok(format!("{eingang} → {ausgang}"))
                })?
                .collect::<Result<Vec<_>, _>>()?,
        );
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
        self.schreiben(|k| k.raum_anlegen_ungeprueft(name))
    }

    fn raum_anlegen_ungeprueft(&mut self, name: &str) -> Result<i64, KonfigFehler> {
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
        self.schreiben(|k| {
            let name = name.trim();
            if name.is_empty() {
                return Err(KonfigFehler::NameLeer);
            }
            let betroffen = k
                .verbindung
                .execute("UPDATE raum SET name = ?2 WHERE id = ?1", params![id, name])
                .map_err(|fehler| {
                    eindeutig_deuten(fehler, || KonfigFehler::NameVergeben(name.to_owned()))
                })?;
            Ok(betroffen > 0)
        })
    }

    pub fn raum_loeschen(&mut self, id: i64) -> Result<bool, KonfigFehler> {
        self.schreiben(|k| {
            let betroffen = k
                .verbindung
                .execute("DELETE FROM raum WHERE id = ?1", params![id])?;
            Ok(betroffen > 0)
        })
    }

    /// Bringt die Raeume in die angegebene Reihenfolge.
    ///
    /// Die Liste muss **alle** Raeume genau einmal nennen. Eine Teilliste waere
    /// die haeufigste Fehlerquelle beim Sortieren: was nicht genannt ist, haette
    /// eine Reihenfolge, die niemand bestimmt hat.
    pub fn raeume_sortieren(&mut self, ids: &[i64]) -> Result<(), KonfigFehler> {
        self.schreiben(|k| k.raeume_sortieren_ungeprueft(ids))
    }

    fn raeume_sortieren_ungeprueft(&mut self, ids: &[i64]) -> Result<(), KonfigFehler> {
        let vorhanden: Vec<i64> = self.raeume()?.into_iter().map(|raum| raum.id).collect();
        let mut sortiert = ids.to_vec();
        sortiert.sort_unstable();
        sortiert.dedup();
        let mut erwartet = vorhanden.clone();
        erwartet.sort_unstable();
        if sortiert != erwartet {
            return Err(KonfigFehler::SortierungUnvollstaendig {
                was: "Räumen",
                genannt: ids.len(),
                vorhanden: vorhanden.len(),
            });
        }

        // Keine eigene Transaktion: `schreiben` haelt bereits einen
        // Sicherungspunkt.
        for (rang, id) in ids.iter().enumerate() {
            self.verbindung.execute(
                "UPDATE raum SET reihenfolge = ?2 WHERE id = ?1",
                params![id, rang as i64],
            )?;
        }
        Ok(())
    }

    // ----- Gruppen ---------------------------------------------------------

    /// Alle Gruppen samt ihren Mitgliedern.
    ///
    /// Die Mitglieder stehen in der Reihenfolge, in der die Bedienseite die
    /// Geraete zeigt — Raum, dann Stelle im Raum. Das ist zugleich die
    /// Reihenfolge, in der die Befehle in die Queue gehen: was auf der Seite
    /// oben steht, faehrt zuerst los. Eine Reihenfolge nach Zeilennummer waere
    /// die Folge der Anlage und saehe von aussen zufaellig aus.
    pub fn gruppen(&self) -> Result<Vec<GruppeZeile>, KonfigFehler> {
        let mut abfrage = self
            .verbindung
            .prepare("SELECT id, name, reihenfolge FROM gruppe ORDER BY reihenfolge, id")?;
        let mut gruppen: Vec<GruppeZeile> = abfrage
            .query_map([], |zeile| {
                Ok(GruppeZeile {
                    id: zeile.get(0)?,
                    name: zeile.get(1)?,
                    reihenfolge: zeile.get(2)?,
                    mitglieder: Vec::new(),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut mitglieder = self.verbindung.prepare(
            "SELECT gg.geraet_id
             FROM gruppe_geraet gg
             JOIN geraet g ON g.id = gg.geraet_id
             LEFT JOIN raum r ON r.id = g.raum_id
             WHERE gg.gruppe_id = ?1
             -- `r.reihenfolge IS NULL` zuerst: SQLite sortiert NULL sonst nach
             -- vorn, und die Geraete ohne Raum stehen auf der Bedienseite
             -- hinten.
             ORDER BY (r.reihenfolge IS NULL), r.reihenfolge, g.reihenfolge, g.id",
        )?;
        for gruppe in &mut gruppen {
            gruppe.mitglieder = mitglieder
                .query_map(params![gruppe.id], |zeile| zeile.get(0))?
                .collect::<Result<Vec<_>, _>>()?;
        }

        Ok(gruppen)
    }

    pub fn gruppe(&self, id: i64) -> Result<Option<GruppeZeile>, KonfigFehler> {
        Ok(self.gruppen()?.into_iter().find(|gruppe| gruppe.id == id))
    }

    pub fn gruppe_anlegen(&mut self, name: &str) -> Result<i64, KonfigFehler> {
        self.schreiben(|k| {
            let name = name.trim();
            if name.is_empty() {
                return Err(KonfigFehler::NameLeer);
            }
            let naechste: i64 = k.verbindung.query_row(
                "SELECT COALESCE(MAX(reihenfolge) + 1, 0) FROM gruppe",
                [],
                |zeile| zeile.get(0),
            )?;
            k.verbindung
                .execute(
                    "INSERT INTO gruppe (name, reihenfolge) VALUES (?1, ?2)",
                    params![name, naechste],
                )
                .map_err(|fehler| {
                    eindeutig_deuten(fehler, || KonfigFehler::NameVergeben(name.to_owned()))
                })?;
            Ok(k.verbindung.last_insert_rowid())
        })
    }

    pub fn gruppe_umbenennen(&mut self, id: i64, name: &str) -> Result<bool, KonfigFehler> {
        self.schreiben(|k| {
            let name = name.trim();
            if name.is_empty() {
                return Err(KonfigFehler::NameLeer);
            }
            let betroffen = k
                .verbindung
                .execute(
                    "UPDATE gruppe SET name = ?2 WHERE id = ?1",
                    params![id, name],
                )
                .map_err(|fehler| {
                    eindeutig_deuten(fehler, || KonfigFehler::NameVergeben(name.to_owned()))
                })?;
            Ok(betroffen > 0)
        })
    }

    /// Loescht eine Gruppe. Die Geraete bleiben — eine Gruppe ist eine
    /// Zusammenstellung und kein Besitz.
    pub fn gruppe_loeschen(&mut self, id: i64) -> Result<bool, KonfigFehler> {
        self.schreiben(|k| {
            let betroffen = k
                .verbindung
                .execute("DELETE FROM gruppe WHERE id = ?1", params![id])?;
            Ok(betroffen > 0)
        })
    }

    pub fn gruppen_sortieren(&mut self, ids: &[i64]) -> Result<(), KonfigFehler> {
        self.schreiben(|k| {
            let vorhanden: Vec<i64> = k.gruppen()?.into_iter().map(|gruppe| gruppe.id).collect();
            let mut sortiert = ids.to_vec();
            sortiert.sort_unstable();
            sortiert.dedup();
            let mut erwartet = vorhanden.clone();
            erwartet.sort_unstable();
            if sortiert != erwartet {
                return Err(KonfigFehler::SortierungUnvollstaendig {
                    was: "Gruppen",
                    genannt: ids.len(),
                    vorhanden: vorhanden.len(),
                });
            }
            for (rang, id) in ids.iter().enumerate() {
                k.verbindung.execute(
                    "UPDATE gruppe SET reihenfolge = ?2 WHERE id = ?1",
                    params![id, rang as i64],
                )?;
            }
            Ok(())
        })
    }

    /// Setzt die Mitgliedschaft einer Gruppe auf **genau** diese Geraete.
    ///
    /// # Warum der ganze Satz und nicht einzeln hinzufuegen und entfernen
    ///
    /// Weil die Oberflaeche eine Ankreuzliste ist: der Nutzer sieht den ganzen
    /// Satz und bestaetigt ihn. Zwei Wege — einer je Haken — waeren zwei
    /// Vorgaenge fuer eine Handlung, und ein abgebrochenes Umhaken liesse die
    /// Gruppe halb geaendert stehen. Wie bei [`Konfiguration::raeume_sortieren`]
    /// ist die ganze Liste die Angabe.
    ///
    /// Eine unbekannte Geraetenummer wird abgewiesen und nicht uebergangen: sie
    /// waere ein Mitglied, das die Oberflaeche zeigt und das es nicht gibt.
    pub fn gruppe_mitglieder_setzen(
        &mut self,
        id: i64,
        geraete: &[i64],
    ) -> Result<bool, KonfigFehler> {
        self.schreiben(|k| {
            if k.gruppe(id)?.is_none() {
                return Ok(false);
            }
            // Erst pruefen, dann schreiben. Der Fremdschluessel und der
            // Primaerschluessel faengen beides ohnehin ab — aber als
            // `ConstraintViolation`, und die sagt nicht, welche der beiden
            // Regeln griff. Der Nutzer soll lesen, was los ist.
            let bekannt: BTreeSet<i64> = k.geraete()?.into_iter().map(|zeile| zeile.id).collect();
            let mut gesehen = BTreeSet::new();
            for geraet in geraete {
                if !bekannt.contains(geraet) {
                    return Err(KonfigFehler::GeraetUnbekannt(*geraet));
                }
                if !gesehen.insert(*geraet) {
                    return Err(KonfigFehler::GeraetDoppeltInGruppe(*geraet));
                }
            }

            k.verbindung.execute(
                "DELETE FROM gruppe_geraet WHERE gruppe_id = ?1",
                params![id],
            )?;
            for geraet in geraete {
                k.verbindung.execute(
                    "INSERT INTO gruppe_geraet (gruppe_id, geraet_id) VALUES (?1, ?2)",
                    params![id, geraet],
                )?;
            }
            Ok(true)
        })
    }

    // ----- Szenen ----------------------------------------------------------

    /// Alle Szenen samt ihren Schritten.
    ///
    /// Die Schritte stehen in der Reihenfolge, in der die Bedienseite die
    /// Geraete zeigt — Raum, dann Stelle im Raum. Das ist zugleich die
    /// Reihenfolge, in der die Befehle in die Queue gehen, und dieselbe Regel
    /// wie bei den Gruppen: was auf der Seite oben steht, geht zuerst.
    pub fn szenen(&self) -> Result<Vec<SzeneZeile>, KonfigFehler> {
        let mut abfrage = self
            .verbindung
            .prepare("SELECT id, name, reihenfolge FROM szene ORDER BY reihenfolge, id")?;
        let mut szenen: Vec<SzeneZeile> = abfrage
            .query_map([], |zeile| {
                Ok(SzeneZeile {
                    id: zeile.get(0)?,
                    name: zeile.get(1)?,
                    reihenfolge: zeile.get(2)?,
                    schritte: Vec::new(),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut schritte = self.verbindung.prepare(
            "SELECT ss.geraet_id, ss.art, ss.wert
             FROM szene_schritt ss
             JOIN geraet g ON g.id = ss.geraet_id
             LEFT JOIN raum r ON r.id = g.raum_id
             WHERE ss.szene_id = ?1
             -- Wie bei den Gruppen: NULL sortiert in SQLite nach vorn, die
             -- Geraete ohne Raum stehen auf der Bedienseite aber hinten.
             ORDER BY (r.reihenfolge IS NULL), r.reihenfolge, g.reihenfolge, g.id",
        )?;
        for szene in &mut szenen {
            szene.schritte = schritte
                .query_map(params![szene.id], |zeile| {
                    Ok(SzenenschrittZeile {
                        geraet_id: zeile.get(0)?,
                        art: zeile.get(1)?,
                        wert: zeile.get(2)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
        }

        Ok(szenen)
    }

    pub fn szene(&self, id: i64) -> Result<Option<SzeneZeile>, KonfigFehler> {
        Ok(self.szenen()?.into_iter().find(|szene| szene.id == id))
    }

    pub fn szene_anlegen(&mut self, name: &str) -> Result<i64, KonfigFehler> {
        self.schreiben(|k| {
            let name = name.trim();
            if name.is_empty() {
                return Err(KonfigFehler::NameLeer);
            }
            let naechste: i64 = k.verbindung.query_row(
                "SELECT COALESCE(MAX(reihenfolge) + 1, 0) FROM szene",
                [],
                |zeile| zeile.get(0),
            )?;
            k.verbindung
                .execute(
                    "INSERT INTO szene (name, reihenfolge) VALUES (?1, ?2)",
                    params![name, naechste],
                )
                .map_err(|fehler| {
                    eindeutig_deuten(fehler, || KonfigFehler::NameVergeben(name.to_owned()))
                })?;
            Ok(k.verbindung.last_insert_rowid())
        })
    }

    pub fn szene_umbenennen(&mut self, id: i64, name: &str) -> Result<bool, KonfigFehler> {
        self.schreiben(|k| {
            let name = name.trim();
            if name.is_empty() {
                return Err(KonfigFehler::NameLeer);
            }
            let betroffen = k
                .verbindung
                .execute("UPDATE szene SET name = ?2 WHERE id = ?1", params![id, name])
                .map_err(|fehler| {
                    eindeutig_deuten(fehler, || KonfigFehler::NameVergeben(name.to_owned()))
                })?;
            Ok(betroffen > 0)
        })
    }

    /// Loescht eine Szene. Die Geraete bleiben — wie bei einer Gruppe.
    pub fn szene_loeschen(&mut self, id: i64) -> Result<bool, KonfigFehler> {
        self.schreiben(|k| {
            let betroffen = k
                .verbindung
                .execute("DELETE FROM szene WHERE id = ?1", params![id])?;
            Ok(betroffen > 0)
        })
    }

    pub fn szenen_sortieren(&mut self, ids: &[i64]) -> Result<(), KonfigFehler> {
        self.schreiben(|k| {
            let vorhanden: Vec<i64> = k.szenen()?.into_iter().map(|szene| szene.id).collect();
            let mut sortiert = ids.to_vec();
            sortiert.sort_unstable();
            sortiert.dedup();
            let mut erwartet = vorhanden.clone();
            erwartet.sort_unstable();
            if sortiert != erwartet {
                return Err(KonfigFehler::SortierungUnvollstaendig {
                    was: "Szenen",
                    genannt: ids.len(),
                    vorhanden: vorhanden.len(),
                });
            }
            for (rang, id) in ids.iter().enumerate() {
                k.verbindung.execute(
                    "UPDATE szene SET reihenfolge = ?2 WHERE id = ?1",
                    params![id, rang as i64],
                )?;
            }
            Ok(())
        })
    }

    /// Setzt die Schritte einer Szene auf **genau** diese.
    ///
    /// Der ganze Satz, wie bei [`Konfiguration::gruppe_mitglieder_setzen`] und
    /// aus demselben Grund: die Oberflaeche zeigt alle Geraete auf einmal, und
    /// der Nutzer bestaetigt, was danach gelten soll.
    ///
    /// Die **Zielart** wird hier nicht gedeutet — das kann dieses Crate nicht,
    /// es kennt `ha-geraete` nicht. Sie geht als Text durch, und die CHECK-Liste
    /// im Schema faengt ab, was gar nicht vorkommen darf.
    pub fn szene_schritte_setzen(
        &mut self,
        id: i64,
        schritte: &[SzenenschrittZeile],
    ) -> Result<bool, KonfigFehler> {
        self.schreiben(|k| {
            if k.szene(id)?.is_none() {
                return Ok(false);
            }

            // Erst pruefen, dann schreiben — wie bei den Gruppen: der
            // Fremdschluessel und der Primaerschluessel faengen beides ohnehin,
            // aber als `ConstraintViolation`, und die sagt nicht, welche Regel
            // griff.
            let bekannt: BTreeSet<i64> = k.geraete()?.into_iter().map(|zeile| zeile.id).collect();
            let mut gesehen = BTreeSet::new();
            for schritt in schritte {
                if !bekannt.contains(&schritt.geraet_id) {
                    return Err(KonfigFehler::GeraetUnbekannt(schritt.geraet_id));
                }
                if !gesehen.insert(schritt.geraet_id) {
                    return Err(KonfigFehler::GeraetDoppeltInSzene(schritt.geraet_id));
                }
            }

            k.verbindung
                .execute("DELETE FROM szene_schritt WHERE szene_id = ?1", params![id])?;
            for schritt in schritte {
                k.verbindung.execute(
                    "INSERT INTO szene_schritt (szene_id, geraet_id, art, wert)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![id, schritt.geraet_id, schritt.art, schritt.wert],
                )?;
            }
            Ok(true)
        })
    }

    // ----- Geraete ---------------------------------------------------------

    pub fn geraete(&self) -> Result<Vec<GeraetZeile>, KonfigFehler> {
        let mut abfrage = self.verbindung.prepare(
            "SELECT g.id, g.name, g.art, g.raum_id, g.reihenfolge, g.abschaltgrenze_ms, g.fahrdauer_ms,
                    g.von_hand_verstellbar, g.fahrdauer_herkunft, g.fahrdauer_seit,
                    g.anzeige_einheit, g.roh_min, g.roh_max, g.anzeige_min, g.anzeige_max,
                    g.umrechnung_herkunft, g.umrechnung_seit, d.tausendstel
             FROM geraet g
             LEFT JOIN raum r ON r.id = g.raum_id
             LEFT JOIN dimmwert d ON d.geraet_id = g.id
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
                    abschaltgrenze_ms: zeile.get(5)?,
                    fahrdauer_ms: zeile.get(6)?,
                    von_hand_verstellbar: zeile.get(7)?,
                    fahrdauer_herkunft: zeile.get(8)?,
                    fahrdauer_seit: zeile.get(9)?,
                    anzeige_einheit: zeile.get(10)?,
                    roh_min: zeile.get(11)?,
                    roh_max: zeile.get(12)?,
                    anzeige_min: zeile.get(13)?,
                    anzeige_max: zeile.get(14)?,
                    umrechnung_herkunft: zeile.get(15)?,
                    umrechnung_seit: zeile.get(16)?,
                    dimmwert: zeile.get(17)?,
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
        self.schreiben(|k| k.geraet_anlegen_ungeprueft(name, art, raum, rollen))
    }

    fn geraet_anlegen_ungeprueft(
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

        let naechste = self.naechste_stelle_im_raum(raum)?;

        // Keine eigene Transaktion: `schreiben` haelt bereits einen
        // Sicherungspunkt.
        let transaktion = &self.verbindung;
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

        Ok(geraet_id)
    }

    /// Aendert Name, Raum, Reihenfolge, Abschaltgrenze, Fahrdauer oder die Angabe
    /// „von Hand verstellbar" eines Geraets. `None` laesst das jeweilige Feld
    /// unveraendert.
    ///
    /// Eine Abschaltgrenze von null oder weniger wird abgewiesen: sie waere ein
    /// Antrieb, der sich nicht mehr bewegen laesst, und dass eine
    /// Sicherheitsregel ein Geraet lahmlegt, soll niemand aus Versehen
    /// einstellen koennen. Fuer die Fahrdauer gilt dasselbe — mit dem
    /// Unterschied, dass sie **fehlen** darf: `Some(None)` traegt sie
    /// ausdruecklich aus, und der Antrieb hat danach wieder keine Position.
    ///
    /// `herkunft` gilt nur zusammen mit einer neuen Fahrdauer und sagt, auf
    /// welchem Weg sie hereinkam. Sie wird nicht erraten: wer sie nicht angibt,
    /// bekommt [`Herkunft::Hand`] — eine unbeschriftete Eintragung **ist** eine
    /// Handeingabe, und nur der gefuehrte Messablauf darf „gemessen" sagen.
    #[allow(clippy::too_many_arguments)]
    pub fn geraet_aendern(
        &mut self,
        id: i64,
        name: Option<&str>,
        raum: Option<Option<i64>>,
        reihenfolge: Option<i64>,
        abschaltgrenze_ms: Option<i64>,
        fahrdauer_ms: Option<Option<i64>>,
        herkunft: Herkunft,
        von_hand_verstellbar: Option<bool>,
    ) -> Result<bool, KonfigFehler> {
        self.schreiben(|k| {
            k.geraet_aendern_ungeprueft(
                id,
                name,
                raum,
                reihenfolge,
                abschaltgrenze_ms,
                fahrdauer_ms,
                herkunft,
                von_hand_verstellbar,
            )
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn geraet_aendern_ungeprueft(
        &mut self,
        id: i64,
        name: Option<&str>,
        raum: Option<Option<i64>>,
        reihenfolge: Option<i64>,
        abschaltgrenze_ms: Option<i64>,
        fahrdauer_ms: Option<Option<i64>>,
        herkunft: Herkunft,
        von_hand_verstellbar: Option<bool>,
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
        // Die Reihenfolge zaehlt **je Raum**. Wandert ein Geraet in einen
        // anderen Raum, ohne dass jemand eine Stelle nennt, waere seine alte
        // Zahl dort eine fremde Zahl: sie kann eine belegen, die schon steht,
        // und dann entschiede die Zeilennummer, wer vorn ist. Es stellt sich
        // deshalb hinten an — dieselbe Regel wie beim Anlegen.
        let reihenfolge = match (reihenfolge, raum == vorhanden.raum) {
            (Some(gewuenscht), _) => gewuenscht,
            (None, true) => vorhanden.reihenfolge,
            (None, false) => self.naechste_stelle_im_raum(raum)?,
        };
        let abschaltgrenze_ms = match abschaltgrenze_ms {
            Some(neu) if neu <= 0 => return Err(KonfigFehler::AbschaltgrenzeUngueltig(neu)),
            Some(neu) => neu,
            None => vorhanden.abschaltgrenze_ms,
        };
        // Eine Fahrdauer von null waere ein Nenner von null. Sie zu **loeschen**
        // ist dagegen erlaubt und heisst: doch nicht gemessen.
        let fahrdauer_ms = match fahrdauer_ms {
            Some(Some(neu)) if neu <= 0 => return Err(KonfigFehler::FahrdauerUngueltig(neu)),
            Some(neu) => neu,
            None => vorhanden.fahrdauer_ms,
        };
        let von_hand_verstellbar = von_hand_verstellbar.unwrap_or(vorhanden.von_hand_verstellbar);

        // Die Herkunft haengt an der Fahrdauer und wird mit ihr fortgeschrieben:
        // eine neue Zahl bekommt Herkunft und Datum von heute, eine ausgetragene
        // verliert beides. Bleibt die Fahrdauer, wie sie war — etwa weil nur der
        // Name geaendert wurde —, bleibt auch ihre Herkunft stehen. Sonst
        // datierte jedes Umbenennen die Messung auf heute um.
        let (herkunft, seit) = if fahrdauer_ms == vorhanden.fahrdauer_ms {
            (
                vorhanden.fahrdauer_herkunft.clone(),
                vorhanden.fahrdauer_seit.clone(),
            )
        } else if fahrdauer_ms.is_some() {
            // Das Datum kommt aus der Datenbank und nicht aus dem Browser: die
            // Uhr des Servers ist die eine, auf die sich alle Bedienwege
            // verlassen koennen, und eine Datumsbibliothek nur hierfuer waere
            // nicht zu rechtfertigen.
            let heute: String =
                self.verbindung
                    .query_row("SELECT date('now', 'localtime')", [], |zeile| zeile.get(0))?;
            (Some(herkunft.text().to_owned()), Some(heute))
        } else {
            (None, None)
        };

        self.verbindung
            .execute(
                "UPDATE geraet SET name = ?2, raum_id = ?3, reihenfolge = ?4, abschaltgrenze_ms = ?5,
                                   fahrdauer_ms = ?6, von_hand_verstellbar = ?7,
                                   fahrdauer_herkunft = ?8, fahrdauer_seit = ?9
                 WHERE id = ?1",
                params![
                    id,
                    name,
                    raum,
                    reihenfolge,
                    abschaltgrenze_ms,
                    fahrdauer_ms,
                    von_hand_verstellbar,
                    herkunft,
                    seit
                ],
            )
            .map_err(|fehler| {
                eindeutig_deuten(fehler, || KonfigFehler::NameVergeben(name.clone()))
            })?;

        // **Wer wieder von Hand verstellen kann, hat keine gueltige Position
        // mehr.** Der gespeicherte Stand bliebe sonst liegen und kaeme bei
        // einem spaeteren Zurueckstellen steinalt zurueck — mit einem Behang,
        // den jemand zwischendurch von Hand bewegt haben kann.
        if von_hand_verstellbar {
            self.verbindung.execute(
                "DELETE FROM antriebsposition WHERE geraet_id = ?1",
                params![id],
            )?;
        }
        Ok(true)
    }

    /// Die naechste freie Stelle in der Geraetereihenfolge **dieses** Raums.
    ///
    /// `raum` ist `Option`, weil „Ohne Raum" auf der Bedienseite eine eigene
    /// Zeile ist und damit eine eigene Reihenfolge hat. `IS` statt `=`: SQL
    /// vergleicht `NULL` sonst mit sich selbst als unwahr, und jedes raumlose
    /// Geraet begaenne wieder bei null.
    fn naechste_stelle_im_raum(&self, raum: Option<i64>) -> Result<i64, KonfigFehler> {
        Ok(self.verbindung.query_row(
            "SELECT COALESCE(MAX(reihenfolge) + 1, 0) FROM geraet WHERE raum_id IS ?1",
            params![raum],
            |zeile| zeile.get(0),
        )?)
    }

    /// Bringt die Geraete **eines Raums** in die angegebene Reihenfolge.
    ///
    /// # Warum je Raum und nicht ueber alle Geraete
    ///
    /// Weil `geraet.reihenfolge` je Raum zaehlt — `geraet_anlegen` setzt sie so,
    /// und `geraete()` sortiert nach Raumreihenfolge und dann nach ihr. Eine
    /// Liste ueber alle Raeume hinweg muesste die Raumgrenzen mitfuehren und
    /// koennte ein Geraet nebenbei in einen anderen Raum schieben; das ist eine
    /// andere Handlung und hat mit `geraet_aendern` ihren eigenen Weg.
    ///
    /// Die Liste muss **alle** Geraete dieses Raums genau einmal nennen —
    /// dieselbe Regel wie bei [`Konfiguration::raeume_sortieren`] und aus
    /// demselben Grund: was nicht genannt ist, haette eine Reihenfolge, die
    /// niemand bestimmt hat.
    pub fn geraete_sortieren(
        &mut self,
        raum: Option<i64>,
        ids: &[i64],
    ) -> Result<(), KonfigFehler> {
        self.schreiben(|k| k.geraete_sortieren_ungeprueft(raum, ids))
    }

    fn geraete_sortieren_ungeprueft(
        &mut self,
        raum: Option<i64>,
        ids: &[i64],
    ) -> Result<(), KonfigFehler> {
        let vorhanden: Vec<i64> = self
            .geraete()?
            .into_iter()
            .filter(|geraet| geraet.raum == raum)
            .map(|geraet| geraet.id)
            .collect();
        let mut sortiert = ids.to_vec();
        sortiert.sort_unstable();
        sortiert.dedup();
        let mut erwartet = vorhanden.clone();
        erwartet.sort_unstable();
        if sortiert != erwartet {
            return Err(KonfigFehler::SortierungUnvollstaendig {
                was: "Geräten in diesem Raum",
                genannt: ids.len(),
                vorhanden: vorhanden.len(),
            });
        }

        // Keine eigene Transaktion: `schreiben` haelt bereits einen
        // Sicherungspunkt. Der Raum steht trotzdem in der Bedingung — er ist
        // oben geprueft, und eine Zuweisung, die ihn nicht mitnennt, waere die
        // Sorte Anweisung, die nach der naechsten Aenderung zu viel trifft.
        for (rang, id) in ids.iter().enumerate() {
            self.verbindung.execute(
                "UPDATE geraet SET reihenfolge = ?2 WHERE id = ?1 AND raum_id IS ?3",
                params![id, rang as i64, raum],
            )?;
        }
        Ok(())
    }

    // ----- Antriebspositionen ----------------------------------------------

    /// Wo die Antriebe zuletzt standen, je Geraetenummer.
    ///
    /// Gibt zurueck, was gespeichert ist — **ungeprueft**. Ob ein Satz beim
    /// Start gilt, entscheidet nicht dieses Crate: dazu gehoeren die Geraeteart
    /// und die Fahrdauer, und gedeutet wird beides in `ha-api`.
    pub fn antriebspositionen(&self) -> Result<Vec<AntriebspositionZeile>, KonfigFehler> {
        let mut abfrage = self.verbindung.prepare(
            "SELECT geraet_id, position, fuhr, richtung, gespeichert_am
             FROM antriebsposition ORDER BY geraet_id",
        )?;
        let zeilen = abfrage
            .query_map([], |zeile| {
                Ok(AntriebspositionZeile {
                    geraet_id: zeile.get(0)?,
                    position: zeile.get(1)?,
                    fuhr: zeile.get(2)?,
                    richtung: zeile.get(3)?,
                    gespeichert_am: zeile.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(zeilen)
    }

    /// Haelt fest, wo ein Antrieb steht — und ob und wohin er dabei fuhr.
    ///
    /// Wird von der Bedien-Welt gerufen, wenn sich am Stand etwas geaendert
    /// hat, das beim naechsten Start noch zaehlt: an den Flanken einer Fahrt
    /// und waehrend der Fahrt bei jedem Schritt von einem Prozent. Wie oft das
    /// ist und warum, steht bei `ha_api::position`.
    ///
    /// Laeuft **ohne** den Stimmigkeitstrichter: hier aendert sich keine
    /// Konfiguration, sondern eine Beobachtung. Sie durch die Regeln zu
    /// schicken hiesse, bei jedem Rollladenschritt den ganzen Stand zu laden
    /// und zu pruefen.
    pub fn antriebsposition_sichern(
        &mut self,
        geraet_id: i64,
        position: Option<i64>,
        richtung: Option<&str>,
        zeitpunkt: i64,
    ) -> Result<(), KonfigFehler> {
        // `fuhr` ergibt sich aus der Richtung und wird nicht getrennt
        // uebergeben: zwei Angaben, die dasselbe sagen, koennen auseinander
        // laufen — und dann wuesste beim Start niemand, welche gilt.
        let fuhr = richtung.is_some();
        self.verbindung.execute(
            "INSERT INTO antriebsposition (geraet_id, position, fuhr, richtung, gespeichert_am)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (geraet_id) DO UPDATE SET
                 position = ?2, fuhr = ?3, richtung = ?4, gespeichert_am = ?5",
            params![geraet_id, position, fuhr, richtung, zeitpunkt],
        )?;
        Ok(())
    }

    // ----- Der erinnerte Dimmwert ------------------------------------------

    /// Was jedes dimmbare Licht zuletzt geleuchtet hat, nach Geraetenummer.
    ///
    /// **Eine Beobachtung, keine Konfiguration** — wie die Antriebsposition und
    /// aus demselben Grund: der Nutzer hat es nicht eingerichtet, es ist heute
    /// abend so gekommen. Deshalb steht es in keiner Sicherungsdatei.
    pub fn dimmwerte(&self) -> Result<BTreeMap<i64, i32>, KonfigFehler> {
        let mut abfrage = self
            .verbindung
            .prepare("SELECT geraet_id, tausendstel FROM dimmwert")?;
        let zeilen = abfrage
            .query_map([], |zeile| Ok((zeile.get(0)?, zeile.get(1)?)))?
            .collect::<Result<BTreeMap<_, _>, _>>()?;
        Ok(zeilen)
    }

    /// Haelt fest, wie hell ein dimmbares Licht zuletzt stand.
    ///
    /// `tausendstel` ist der Wert in der **Kanaleinheit** und muss ueber null
    /// liegen: aus ist kein erinnerter Stand, sondern das Gegenteil davon. Wer
    /// ausschaltet, laesst die alte Zeile stehen — genau sie ist es, die das
    /// naechste „an" wiederfindet.
    pub fn dimmwert_sichern(
        &mut self,
        geraet_id: i64,
        tausendstel: i32,
        zeitpunkt: i64,
    ) -> Result<(), KonfigFehler> {
        if tausendstel <= 0 {
            return Err(KonfigFehler::DimmwertUngueltig(tausendstel));
        }
        self.verbindung.execute(
            "INSERT INTO dimmwert (geraet_id, tausendstel, zeitpunkt)
             VALUES (?1, ?2, ?3)
             ON CONFLICT (geraet_id) DO UPDATE SET tausendstel = ?2, zeitpunkt = ?3",
            params![geraet_id, tausendstel, zeitpunkt],
        )?;
        Ok(())
    }

    // ----- Die Umrechnung eines Messwerts ----------------------------------

    /// Traegt die Umrechnung eines Messwertgeraets ein — oder nimmt sie
    /// zurueck.
    ///
    /// `eingabe` ist `None`, um sie zu loeschen; danach zeigt das Geraet den
    /// Wert der Kanaleinheit, also das, was am Draht anliegt.
    ///
    /// # Warum das nicht in `geraet_aendern` steht
    ///
    /// Weil das dort das neunte Argument waere und die Zahlen zusammengehoeren:
    /// vier Grenzen und eine Einheit sind **eine** Angabe. Dieselbe Aufteilung
    /// wie bei `kanal_grenzen_setzen`, und aus demselben Grund — eine
    /// abgewiesene Eingabe soll sagen, welche der Zahlen nicht stimmt.
    ///
    /// Herkunft und Tag werden dabei **immer** neu gestempelt, anders als bei
    /// der Fahrdauer. Dort haengt die Herkunft an einer Zahl, die sich beim
    /// Umbenennen nicht aendert; hier ist der Aufruf selbst schon die
    /// Aenderung, und es gibt keinen Weg hierher, der nichts eintraegt.
    pub fn geraet_umrechnung_setzen(
        &mut self,
        id: i64,
        eingabe: Option<&UmrechnungEingabe>,
        herkunft: Herkunft,
    ) -> Result<(), KonfigFehler> {
        self.schreiben(|k| k.geraet_umrechnung_setzen_ungeprueft(id, eingabe, herkunft))
    }

    fn geraet_umrechnung_setzen_ungeprueft(
        &mut self,
        id: i64,
        eingabe: Option<&UmrechnungEingabe>,
        herkunft: Herkunft,
    ) -> Result<(), KonfigFehler> {
        if self.geraet(id)?.is_none() {
            return Err(KonfigFehler::GeraetUnbekannt(id));
        }

        let felder = match eingabe {
            Some(eingabe) => {
                if eingabe.roh_min == eingabe.roh_max {
                    return Err(KonfigFehler::RohbereichOhneBreite(eingabe.roh_min));
                }
                // Das Datum aus der Datenbank und nicht aus dem Browser — die
                // Uhr des Servers ist die eine, auf die sich alle Bedienwege
                // verlassen koennen. Dieselbe Stelle wie bei der Fahrdauer.
                let heute: String =
                    self.verbindung
                        .query_row("SELECT date('now', 'localtime')", [], |zeile| zeile.get(0))?;
                Some((eingabe, heute))
            }
            None => None,
        };

        self.verbindung.execute(
            "UPDATE geraet SET anzeige_einheit = ?2, roh_min = ?3, roh_max = ?4,
                               anzeige_min = ?5, anzeige_max = ?6,
                               umrechnung_herkunft = ?7, umrechnung_seit = ?8
             WHERE id = ?1",
            params![
                id,
                felder.as_ref().map(|(e, _)| e.einheit.as_str()),
                felder.as_ref().map(|(e, _)| e.roh_min),
                felder.as_ref().map(|(e, _)| e.roh_max),
                felder.as_ref().map(|(e, _)| e.anzeige_min),
                felder.as_ref().map(|(e, _)| e.anzeige_max),
                felder.as_ref().map(|_| herkunft.text()),
                felder.as_ref().map(|(_, heute)| heute.as_str()),
            ],
        )?;
        Ok(())
    }

    /// Nimmt einem gespeicherten Satz die Richtung — als haette ihn eine
    /// Anlage vor Schemaversion 12 geschrieben.
    ///
    /// **Nur fuer Tests.** Ein solcher Satz laesst sich mit dieser Anwendung
    /// nicht mehr herstellen, und trotzdem findet ihn jede bestehende Anlage
    /// beim ersten Start nach dem Update vor. Ohne diesen Weg waere der eine
    /// Fall, in dem eine unterbrochene Fahrt weiterhin unbekannt bleibt, nicht
    /// pruefbar.
    pub fn antriebsrichtung_loeschen_fuer_test(
        &mut self,
        geraet_id: i64,
    ) -> Result<(), KonfigFehler> {
        self.verbindung.execute(
            "UPDATE antriebsposition SET richtung = NULL WHERE geraet_id = ?1",
            params![geraet_id],
        )?;
        Ok(())
    }

    pub fn geraet_loeschen(&mut self, id: i64) -> Result<bool, KonfigFehler> {
        self.schreiben(|k| {
            let betroffen = k
                .verbindung
                .execute("DELETE FROM geraet WHERE id = ?1", params![id])?;
            Ok(betroffen > 0)
        })
    }

    // ----- Zugang ----------------------------------------------------------

    /// Ob eine PIN vergeben ist — und damit, ob der Zugriffsschutz gilt.
    ///
    /// Die Zeile in `zugang` **ist** der Schalter; die Begruendung steht an der
    /// Tabelle in `schema.rs`.
    pub fn pin_gesetzt(&self) -> Result<bool, KonfigFehler> {
        let anzahl: i64 =
            self.verbindung
                .query_row("SELECT count(*) FROM zugang", [], |zeile| zeile.get(0))?;
        Ok(anzahl > 0)
    }

    /// Vergibt eine PIN oder ersetzt die vorhandene.
    ///
    /// **Vier bis acht Ziffern.** Bedient wird am Panel ueber eine
    /// Zifferntastatur, und was sich dort eingeben laesst, sind Ziffern; die
    /// Untergrenze haelt die dreistellige PIN ab, die Obergrenze niemanden auf,
    /// der laenger will, aber sie begrenzt, was ohne Rueckmeldung ins Feld
    /// laeuft.
    ///
    /// Laeuft **ohne** den Stimmigkeitstrichter, aus demselben Grund wie
    /// [`Konfiguration::antriebsposition_sichern`]: hier aendert sich keine
    /// Konfiguration der Anlage, sondern das Schloss davor. Kein Verstoss, den
    /// die Stimmigkeit kennt, kann davon abhaengen.
    pub fn pin_setzen(&mut self, pin: &str, zeitpunkt: i64) -> Result<(), KonfigFehler> {
        pin_pruefen(pin)?;
        let hash = pin_hashen(pin)?;
        self.verbindung.execute(
            "INSERT INTO zugang (id, pin_hash, geaendert) VALUES (1, ?1, ?2)
             ON CONFLICT (id) DO UPDATE SET pin_hash = ?1, geaendert = ?2",
            params![hash, zeitpunkt],
        )?;
        Ok(())
    }

    /// Nimmt den Zugriffsschutz zurueck. Danach ist die Konfiguration wieder
    /// frei — das ist eine bewusste Entscheidung des Nutzers und kein Fehler.
    pub fn pin_entfernen(&mut self) -> Result<(), KonfigFehler> {
        self.verbindung.execute("DELETE FROM zugang", [])?;
        Ok(())
    }

    /// Ob die eingegebene PIN die gespeicherte ist.
    ///
    /// Ohne gesetzte PIN ist die Antwort `false` und nicht `true`: „stimmt die
    /// PIN" und „gilt hier ueberhaupt ein Schutz" sind zwei Fragen, und wer
    /// beide in einer Antwort zusammenfasst, laesst den Anrufer raten, welche
    /// er gestellt hat. Die zweite beantwortet [`Konfiguration::pin_gesetzt`].
    pub fn pin_stimmt(&self, pin: &str) -> Result<bool, KonfigFehler> {
        let Some(gespeichert) = self
            .verbindung
            .query_row("SELECT pin_hash FROM zugang WHERE id = 1", [], |zeile| {
                zeile.get::<_, String>(0)
            })
            .optional()?
        else {
            return Ok(false);
        };

        let hash = PasswordHash::new(&gespeichert)
            .map_err(|fehler| KonfigFehler::PinAblage(fehler.to_string()))?;
        // Vergleicht in konstanter Zeit; das besorgt `argon2`.
        Ok(Argon2::default()
            .verify_password(pin.as_bytes(), &hash)
            .is_ok())
    }

    /// Der gespeicherte Hash, roh.
    ///
    /// Nur fuer Tests: dass zwei gleiche PINs zwei verschiedene Hashes ergeben
    /// — jede also ihr eigenes Salt bekommt —, laesst sich von aussen sonst
    /// nirgends nachweisen.
    pub fn pin_hash_fuer_test(&self) -> Result<Option<String>, KonfigFehler> {
        Ok(self
            .verbindung
            .query_row("SELECT pin_hash FROM zugang WHERE id = 1", [], |zeile| {
                zeile.get::<_, String>(0)
            })
            .optional()?)
    }

    // ----- Standort und Ortszeit -------------------------------------------

    /// Wo die Anlage steht: Breite und Laenge in Dezimalgrad, Nord und Ost
    /// positiv. `None` heisst: noch nicht eingerichtet.
    pub fn standort(&self) -> Result<Option<(f64, f64)>, KonfigFehler> {
        Ok(self
            .verbindung
            .query_row(
                "SELECT breite, laenge FROM standort WHERE id = 1",
                [],
                |zeile| Ok((zeile.get::<_, f64>(0)?, zeile.get::<_, f64>(1)?)),
            )
            .optional()?)
    }

    /// Traegt den Standort ein oder ersetzt ihn.
    ///
    /// Ob die Angabe ein Punkt auf der Erde ist, prueft `ha_geraete::astro::Ort`
    /// — dieses Crate deutet Koordinaten nicht. Der `CHECK` in der Tabelle ist
    /// der zweite Riegel, fuer den Weg, der an dieser Methode vorbeigeht.
    pub fn standort_setzen(
        &mut self,
        breite: f64,
        laenge: f64,
        jetzt: i64,
    ) -> Result<(), KonfigFehler> {
        self.schreiben(|selbst| {
            selbst.verbindung.execute(
                "INSERT INTO standort (id, breite, laenge, geaendert) VALUES (1, ?1, ?2, ?3)
                 ON CONFLICT(id) DO UPDATE SET breite = ?1, laenge = ?2, geaendert = ?3",
                params![breite, laenge, jetzt],
            )?;
            Ok(())
        })
    }

    /// Wieviel Uhr es in diesem Augenblick vor Ort ist.
    ///
    /// # Warum die Datenbank das beantwortet
    ///
    /// Weil SQLite dafuer die Zeitzonendatenbank des Betriebssystems benutzt —
    /// dieselbe, die auch `date` auf der Kommandozeile benutzt. Sie kennt die
    /// Umstellungstermine, wird mit dem System gepflegt und gilt auch dann
    /// noch, wenn sich ein Gesetzgeber umentscheidet. Eine Bibliothek dafuer
    /// waere eine zweite Quelle derselben Wahrheit; eine eigene Rechnung mit
    /// „letzter Sonntag im Maerz" waere eine dritte, und beide muesste jemand
    /// pflegen.
    ///
    /// Steht die Zeitzone des Rechners falsch, ist alles falsch. Deshalb zeigt
    /// die Oberflaeche die Ortszeit samt Versatz an: wer dort UTC+0 liest,
    /// weiss sofort Bescheid.
    ///
    /// `None` heisst, dass SQLite den Zeitpunkt nicht deuten konnte — bei einem
    /// Wert weit ausserhalb des Kalenders. Geraten wird dann nicht.
    pub fn ortszeit(&self, zeitpunkt: i64) -> Result<Option<Ortsangabe>, KonfigFehler> {
        let felder: Option<String> = self
            .verbindung
            .query_row(
                "SELECT strftime('%Y %m %d %H %M', ?1, 'unixepoch', 'localtime')",
                params![zeitpunkt],
                |zeile| zeile.get(0),
            )
            .optional()?;
        Ok(felder.as_deref().and_then(Ortsangabe::aus_feldern))
    }

    /// Der umgekehrte Weg: welcher Augenblick ist gemeint, wenn die Uhr vor Ort
    /// diesen Tag und diese Uhrzeit zeigt.
    ///
    /// Der Modifikator `'utc'` sagt SQLite, dass die Angabe **Ortszeit** ist.
    /// In einer Umstellungsnacht faellt das nicht eindeutig aus — im Fruehjahr
    /// gibt es 02:30 nicht, im Herbst zweimal. Was dann herauskommt, entscheidet
    /// die C-Bibliothek, und es ist in beiden Faellen **ein** Zeitpunkt. Mehr
    /// muss es nicht sein: dass ein Zeitplan an einem solchen Tag genau einmal
    /// ausloest, haelt die Regel darueber fest und nicht diese Umrechnung.
    pub fn ortszeitpunkt(
        &self,
        jahr: i32,
        monat: u8,
        tag: u8,
        stunde: u8,
        minute: u8,
    ) -> Result<Option<i64>, KonfigFehler> {
        let angabe = format!("{jahr:04}-{monat:02}-{tag:02} {stunde:02}:{minute:02}:00");
        Ok(self
            .verbindung
            .query_row(
                "SELECT CAST(strftime('%s', ?1, 'utc') AS INTEGER)",
                params![angabe],
                |zeile| zeile.get(0),
            )
            .optional()?)
    }

    // ----- Zeitplaene ------------------------------------------------------

    /// Alle Zeitplaene, nach Namen sortiert.
    ///
    /// # Warum nach Namen und nicht nach der naechsten Ausloesung
    ///
    /// Weil dieses Crate keine Uhr hat und keine haben soll. Die naechste
    /// Ausloesung ergibt sich aus Ortszeit und Standort, und danach sortiert
    /// die Schicht, die beides kennt.
    pub fn zeitplaene(&self) -> Result<Vec<ZeitplanZeile>, KonfigFehler> {
        Ok(self
            .verbindung
            .prepare(
                "SELECT id, name, aktiv, zeitart, stunde, minute, ereignis, versatz_minuten,
                        tage, geraet_id, gruppe_id, szene_id, handlung_art, handlung_wert,
                        zuletzt_ausgeloest, ausgesetzt_bis
                 FROM zeitplan ORDER BY name",
            )?
            .query_map([], zeitplanzeile)?
            .collect::<Result<Vec<_>, _>>()?)
    }

    pub fn zeitplan(&self, id: i64) -> Result<Option<ZeitplanZeile>, KonfigFehler> {
        Ok(self
            .verbindung
            .query_row(
                "SELECT id, name, aktiv, zeitart, stunde, minute, ereignis, versatz_minuten,
                        tage, geraet_id, gruppe_id, szene_id, handlung_art, handlung_wert,
                        zuletzt_ausgeloest, ausgesetzt_bis
                 FROM zeitplan WHERE id = ?1",
                params![id],
                zeitplanzeile,
            )
            .optional()?)
    }

    pub fn zeitplan_anlegen(&mut self, eingabe: &ZeitplanEingabe) -> Result<i64, KonfigFehler> {
        self.schreiben(|k| {
            let name = eingabe.name.trim();
            if name.is_empty() {
                return Err(KonfigFehler::NameLeer);
            }
            k.verbindung
                .execute(
                    "INSERT INTO zeitplan
                        (name, aktiv, zeitart, stunde, minute, ereignis, versatz_minuten,
                         tage, geraet_id, gruppe_id, szene_id, handlung_art, handlung_wert)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                    params![
                        name,
                        eingabe.aktiv,
                        eingabe.zeitart,
                        eingabe.stunde,
                        eingabe.minute,
                        eingabe.ereignis,
                        eingabe.versatz_minuten,
                        eingabe.tage,
                        eingabe.geraet_id,
                        eingabe.gruppe_id,
                        eingabe.szene_id,
                        eingabe.handlung_art,
                        eingabe.handlung_wert,
                    ],
                )
                .map_err(|fehler| {
                    eindeutig_deuten(fehler, || KonfigFehler::NameVergeben(name.to_owned()))
                })?;
            Ok(k.verbindung.last_insert_rowid())
        })
    }

    /// Ersetzt einen Zeitplan bis auf seine Nummer.
    ///
    /// # Warum das Aussetzen dabei stehen bleibt
    ///
    /// Weil es eine **Bedienung** ist und keine Konfiguration. Wer abends
    /// aussetzt und danach den Namen berichtigt, hat nicht die Absicht
    /// zurueckgenommen, heute nicht zu fahren.
    ///
    /// Der Vermerk ueber die letzte Ausloesung bleibt aus dem anderen Grund
    /// stehen: er verhindert, dass eine Aenderung um 20:05 die Ausloesung von
    /// 20:00 noch einmal faellig macht.
    pub fn zeitplan_aendern(
        &mut self,
        id: i64,
        eingabe: &ZeitplanEingabe,
    ) -> Result<bool, KonfigFehler> {
        self.schreiben(|k| {
            let name = eingabe.name.trim();
            if name.is_empty() {
                return Err(KonfigFehler::NameLeer);
            }
            let betroffen = k
                .verbindung
                .execute(
                    "UPDATE zeitplan
                        SET name = ?2, aktiv = ?3, zeitart = ?4, stunde = ?5, minute = ?6,
                            ereignis = ?7, versatz_minuten = ?8, tage = ?9,
                            geraet_id = ?10, gruppe_id = ?11, szene_id = ?12,
                            handlung_art = ?13, handlung_wert = ?14
                      WHERE id = ?1",
                    params![
                        id,
                        name,
                        eingabe.aktiv,
                        eingabe.zeitart,
                        eingabe.stunde,
                        eingabe.minute,
                        eingabe.ereignis,
                        eingabe.versatz_minuten,
                        eingabe.tage,
                        eingabe.geraet_id,
                        eingabe.gruppe_id,
                        eingabe.szene_id,
                        eingabe.handlung_art,
                        eingabe.handlung_wert,
                    ],
                )
                .map_err(|fehler| {
                    eindeutig_deuten(fehler, || KonfigFehler::NameVergeben(name.to_owned()))
                })?;
            Ok(betroffen > 0)
        })
    }

    pub fn zeitplan_loeschen(&mut self, id: i64) -> Result<bool, KonfigFehler> {
        self.schreiben(|k| {
            let betroffen = k
                .verbindung
                .execute("DELETE FROM zeitplan WHERE id = ?1", params![id])?;
            Ok(betroffen > 0)
        })
    }

    /// Vermerkt, welche Ausloesung ausgefuehrt wurde.
    ///
    /// `ausloesung` ist der **Zeitpunkt der Ausloesung** und nicht der des
    /// Ausfuehrens: daran haengt „nie zweimal dieselbe Ausloesung".
    ///
    /// # Warum das nicht durch den Stimmigkeitstrichter geht
    ///
    /// Weil es keine Konfiguration ist, sondern eine Beobachtung — wie die
    /// Antriebsposition. Der Stand aendert sich dadurch nicht, und der
    /// Taktgeber schriebe sonst im Sekundentakt zweimal den ganzen Stand ab.
    pub fn zeitplan_ausgeloest(&mut self, id: i64, ausloesung: i64) -> Result<(), KonfigFehler> {
        self.verbindung.execute(
            "UPDATE zeitplan SET zuletzt_ausgeloest = ?2 WHERE id = ?1",
            params![id, ausloesung],
        )?;
        Ok(())
    }

    /// Setzt einen Zeitplan aus — oder nimmt das zurueck (`None`).
    ///
    /// `bis` ist die erste Ausloesung, die wieder gelten soll. Ausgerechnet
    /// wird sie eine Schicht hoeher, wo die Uhr steht.
    ///
    /// Wie [`Konfiguration::zeitplan_ausgeloest`] ohne Trichter: das Aussetzen
    /// ist eine Bedienung und keine Konfiguration.
    pub fn zeitplan_aussetzen(&mut self, id: i64, bis: Option<i64>) -> Result<bool, KonfigFehler> {
        let betroffen = self.verbindung.execute(
            "UPDATE zeitplan SET ausgesetzt_bis = ?2 WHERE id = ?1",
            params![id, bis],
        )?;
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
                            art: kanal.art,
                            einheit: kanal.einheit,
                            grenze_min: kanal.grenze_min,
                            grenze_max: kanal.grenze_max,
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
                abschaltgrenze_ms: geraet.abschaltgrenze_ms,
                fahrdauer_ms: geraet.fahrdauer_ms,
                fahrdauer_herkunft: geraet.fahrdauer_herkunft,
                fahrdauer_seit: geraet.fahrdauer_seit,
                von_hand_verstellbar: geraet.von_hand_verstellbar,
                anzeige_einheit: geraet.anzeige_einheit,
                roh_min: geraet.roh_min,
                roh_max: geraet.roh_max,
                anzeige_min: geraet.anzeige_min,
                anzeige_max: geraet.anzeige_max,
                umrechnung_herkunft: geraet.umrechnung_herkunft,
                umrechnung_seit: geraet.umrechnung_seit,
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

        // Der Raum steht dabei, weil erst „Name im Raum" ein Geraet eindeutig
        // macht — zwei Raeume duerfen einen „Rollladen" haben.
        let geraeteraeume: BTreeMap<i64, Option<String>> = self
            .geraete()?
            .into_iter()
            .map(|geraet| {
                (
                    geraet.id,
                    geraet.raum.and_then(|id| raum_namen.get(&id).cloned()),
                )
            })
            .collect();

        let antriebsverknuepfungen = self
            .antriebsverknuepfungen()?
            .into_iter()
            .map(|zeile| sicherung::AntriebsverknuepfungSicherung {
                eingang: zeile.eingang,
                raum: geraeteraeume.get(&zeile.geraet_id).cloned().flatten(),
                geraet: zeile.geraet,
                richtung: zeile.richtung,
            })
            .collect();

        // Die Geraetenamen je Nummer — zusammen mit `geraeteraeume` reicht das,
        // um ein Mitglied so zu bezeichnen, wie ein Mensch es liest.
        let geraetenamen: BTreeMap<i64, String> = self
            .geraete()?
            .into_iter()
            .map(|geraet| (geraet.id, geraet.name))
            .collect();

        let gruppen = self
            .gruppen()?
            .into_iter()
            .map(|gruppe| sicherung::GruppeSicherung {
                name: gruppe.name,
                reihenfolge: gruppe.reihenfolge,
                mitglieder: gruppe
                    .mitglieder
                    .into_iter()
                    .filter_map(|id| {
                        // Ein Mitglied ohne Geraet kann es ueber den
                        // Fremdschluessel nicht geben; geraten wird trotzdem
                        // nicht.
                        Some(sicherung::MitgliedSicherung {
                            geraet: geraetenamen.get(&id)?.clone(),
                            raum: geraeteraeume.get(&id).cloned().flatten(),
                        })
                    })
                    .collect(),
            })
            .collect();

        let szenen = self
            .szenen()?
            .into_iter()
            .map(|szene| sicherung::SzeneSicherung {
                name: szene.name,
                reihenfolge: szene.reihenfolge,
                schritte: szene
                    .schritte
                    .into_iter()
                    .filter_map(|schritt| {
                        Some(sicherung::SzenenschrittSicherung {
                            geraet: geraetenamen.get(&schritt.geraet_id)?.clone(),
                            raum: geraeteraeume.get(&schritt.geraet_id).cloned().flatten(),
                            art: schritt.art,
                            wert: schritt.wert,
                        })
                    })
                    .collect(),
            })
            .collect();

        // Die Namen der Gruppen und Szenen, um ein Zeitplanziel so zu
        // bezeichnen, wie ein Mensch es liest.
        let gruppennamen: BTreeMap<i64, String> = self
            .gruppen()?
            .into_iter()
            .map(|gruppe| (gruppe.id, gruppe.name))
            .collect();
        let szenennamen: BTreeMap<i64, String> = self
            .szenen()?
            .into_iter()
            .map(|szene| (szene.id, szene.name))
            .collect();

        let zeitplaene = self
            .zeitplaene()?
            .into_iter()
            .filter_map(|zeitplan| {
                // Genau eine der drei Nummern ist gesetzt; der CHECK der
                // Tabelle haelt das fest.
                let (zielart, ziel, raum) = match (
                    zeitplan.geraet_id,
                    zeitplan.gruppe_id,
                    zeitplan.szene_id,
                ) {
                    (Some(id), _, _) => (
                        "geraet",
                        geraetenamen.get(&id)?.clone(),
                        geraeteraeume.get(&id).cloned().flatten(),
                    ),
                    (_, Some(id), _) => ("gruppe", gruppennamen.get(&id)?.clone(), None),
                    (_, _, Some(id)) => ("szene", szenennamen.get(&id)?.clone(), None),
                    _ => return None,
                };
                Some(sicherung::ZeitplanSicherung {
                    name: zeitplan.name,
                    aktiv: zeitplan.aktiv,
                    zeitart: zeitplan.zeitart,
                    stunde: zeitplan.stunde,
                    minute: zeitplan.minute,
                    ereignis: zeitplan.ereignis,
                    versatz_minuten: zeitplan.versatz_minuten,
                    tage: zeitplan.tage,
                    zielart: String::from(zielart),
                    ziel,
                    raum,
                    handlung_art: zeitplan.handlung_art,
                    handlung_wert: zeitplan.handlung_wert,
                })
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
            antriebsverknuepfungen,
            gruppen,
            szenen,
            zeitplaene,
            standort: self
                .standort()?
                .map(|(breite, laenge)| sicherung::StandortSicherung { breite, laenge }),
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
        self.schreiben(|k| k.importieren_ungeprueft(sicherung))
    }

    fn importieren_ungeprueft(&mut self, sicherung: &Sicherung) -> Result<(), KonfigFehler> {
        if sicherung.schema_version != SCHEMA_VERSION {
            return Err(KonfigFehler::SicherungVersion {
                gefunden: sicherung.schema_version,
                erwartet: SCHEMA_VERSION,
            });
        }

        // Keine eigene Transaktion: `schreiben` haelt bereits einen
        // Sicherungspunkt.
        let transaktion = &self.verbindung;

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
                    // Dieselbe Abweisung fuer die Art. Die CHECK-Regel der
                    // Tabelle faenge es auch, aber als „constraint failed" —
                    // und eine Sicherungsdatei aus fremder Hand soll sagen,
                    // welche Zeile nicht stimmt.
                    if kanal.art != "digital" && kanal.art != "analog" {
                        return Err(KonfigFehler::SicherungUnschluessig(format!(
                            "Kanal {} hat die Art {:?}, die es nicht gibt",
                            kanal.adresse, kanal.art
                        )));
                    }
                    transaktion.execute(
                        "INSERT INTO kanal (bus_id, klemme_id, adresse, nummer, richtung,
                                            art, einheit, grenze_min, grenze_max)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                        params![
                            bus_id,
                            klemme_id,
                            kanal.adresse,
                            i64::from(kanal.nummer),
                            kanal.richtung,
                            kanal.art,
                            kanal.einheit,
                            kanal.grenze_min,
                            kanal.grenze_max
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

        // Erst „Raum, Name" macht ein Geraet eindeutig — zwei Raeume duerfen
        // einen „Rollladen" haben. Die Antriebsverknuepfungen schlagen darin
        // nach, wenn die Zeilen stehen.
        let mut geraet_ids: BTreeMap<(Option<String>, String), i64> = BTreeMap::new();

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

            // Die zuletzt beobachtete Position kommt hier **nicht** mit: sie
            // steht in `antriebsposition`, geht nicht in die Sicherung, und das
            // `DELETE FROM geraet` weiter oben hat sie ueber den
            // Fremdschluessel geraeumt. Eine Sicherung von gestern brachte
            // sonst die Rollladenstellung von gestern zurueck.
            // Die Herkunft wird gedeutet und nicht durchgereicht: eine fremde
            // Sicherung soll hier abgewiesen werden und nicht erst an der
            // CHECK-Liste, deren Meldung niemandem sagt, was gemeint war. Ohne
            // Fahrdauer gibt es auch keine Herkunft — sonst stuende in der
            // Liste „gemessen" an einem Antrieb, der nie gemessen wurde.
            let herkunft = match (&geraet.fahrdauer_ms, &geraet.fahrdauer_herkunft) {
                (Some(_), Some(text)) => Some(Herkunft::aus_text(text)?),
                _ => None,
            };
            // Das Datum haengt an der Herkunft: ein Tag ohne Aussage darueber,
            // was an ihm geschah, ist keine Auskunft.
            let seit = herkunft.and(geraet.fahrdauer_seit.clone());

            // Dieselbe Ueberlegung fuer die Umrechnung, und dieselbe Reihenfolge:
            // die vier Zahlen gelten nur zusammen, die Herkunft nur mit ihnen,
            // das Datum nur mit der Herkunft. Eine Sicherung aus fremder Hand
            // kann jede dieser Ketten unterbrochen haben; was dann bleibt, ist
            // **keine** Umrechnung — die CHECK-Regel der Tabelle wiese die
            // halbe ohnehin ab, nur eben als „constraint failed".
            let bereich = match (
                geraet.roh_min,
                geraet.roh_max,
                geraet.anzeige_min,
                geraet.anzeige_max,
            ) {
                (Some(roh_min), Some(roh_max), Some(anzeige_min), Some(anzeige_max))
                    if roh_min != roh_max =>
                {
                    Some((roh_min, roh_max, anzeige_min, anzeige_max))
                }
                (None, None, None, None) => None,
                _ => {
                    return Err(KonfigFehler::SicherungUnschluessig(format!(
                        "das Gerät {:?} hat eine halbe Umrechnung — Rohbereich und \
                         Anzeigebereich gelten nur zusammen",
                        geraet.name
                    )))
                }
            };
            let umrechnung_herkunft = match (&bereich, &geraet.umrechnung_herkunft) {
                (Some(_), Some(text)) => Some(Herkunft::aus_text(text)?),
                _ => None,
            };
            let umrechnung_seit = umrechnung_herkunft.and(geraet.umrechnung_seit.clone());

            transaktion.execute(
                "INSERT INTO geraet (name, art, raum_id, reihenfolge, abschaltgrenze_ms, fahrdauer_ms,
                                     von_hand_verstellbar, fahrdauer_herkunft, fahrdauer_seit,
                                     anzeige_einheit, roh_min, roh_max, anzeige_min, anzeige_max,
                                     umrechnung_herkunft, umrechnung_seit)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                params![
                    geraet.name,
                    geraet.art,
                    raum_id,
                    geraet.reihenfolge,
                    geraet.abschaltgrenze_ms,
                    geraet.fahrdauer_ms,
                    geraet.von_hand_verstellbar,
                    herkunft.map(|wert| wert.text()),
                    seit,
                    bereich.as_ref().and(geraet.anzeige_einheit.clone()),
                    bereich.map(|(roh_min, _, _, _)| roh_min),
                    bereich.map(|(_, roh_max, _, _)| roh_max),
                    bereich.map(|(_, _, anzeige_min, _)| anzeige_min),
                    bereich.map(|(_, _, _, anzeige_max)| anzeige_max),
                    umrechnung_herkunft.map(|wert| wert.text()),
                    umrechnung_seit
                ],
            )?;
            let geraet_id = transaktion.last_insert_rowid();
            geraet_ids.insert((geraet.raum.clone(), geraet.name.clone()), geraet_id);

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

        for taster in &sicherung.antriebsverknuepfungen {
            if Fahrtrichtung::aus_text(&taster.richtung).is_none() {
                return Err(KonfigFehler::FahrtrichtungUnbekannt(
                    taster.richtung.clone(),
                ));
            }
            let eingang_id = *zuordnung_ids.get(&taster.eingang).ok_or_else(|| {
                KonfigFehler::SicherungUnschluessig(format!(
                    "der Wandtaster auf {:?} nennt den Datenpunkt {:?}, den es in der Sicherung \
                     nicht gibt",
                    taster.geraet, taster.eingang
                ))
            })?;
            let geraet_id = *geraet_ids
                .get(&(taster.raum.clone(), taster.geraet.clone()))
                .ok_or_else(|| {
                    KonfigFehler::SicherungUnschluessig(format!(
                        "der Wandtaster auf {:?} nennt ein Gerät, das es in der Sicherung nicht \
                         gibt",
                        taster.geraet
                    ))
                })?;

            transaktion.execute(
                "INSERT INTO antriebsverknuepfung (eingang_id, geraet_id, richtung)
                 VALUES (?1, ?2, ?3)",
                params![eingang_id, geraet_id, taster.richtung],
            )?;
        }

        // Die Gruppen zuletzt: sie verweisen auf Geraete, die es erst geben
        // muss. `DELETE FROM geraet` oben hat `gruppe_geraet` ueber den
        // Fremdschluessel mitgeraeumt, die Gruppen selbst nicht — sie haengen
        // an nichts.
        transaktion.execute("DELETE FROM gruppe", [])?;
        let mut gruppe_ids: BTreeMap<String, i64> = BTreeMap::new();
        for gruppe in &sicherung.gruppen {
            transaktion.execute(
                "INSERT INTO gruppe (name, reihenfolge) VALUES (?1, ?2)",
                params![gruppe.name, gruppe.reihenfolge],
            )?;
            let gruppe_id = transaktion.last_insert_rowid();
            gruppe_ids.insert(gruppe.name.clone(), gruppe_id);

            for mitglied in &gruppe.mitglieder {
                let geraet_id = *geraet_ids
                    .get(&(mitglied.raum.clone(), mitglied.geraet.clone()))
                    .ok_or_else(|| {
                        KonfigFehler::SicherungUnschluessig(format!(
                            "die Gruppe {:?} nennt das Gerät {:?}, das es in der Sicherung nicht \
                             gibt",
                            gruppe.name, mitglied.geraet
                        ))
                    })?;
                transaktion.execute(
                    "INSERT INTO gruppe_geraet (gruppe_id, geraet_id) VALUES (?1, ?2)",
                    params![gruppe_id, geraet_id],
                )?;
            }
        }

        // Die Szenen zuletzt, aus demselben Grund wie die Gruppen: sie
        // verweisen auf Geraete, die es erst geben muss.
        transaktion.execute("DELETE FROM szene", [])?;
        let mut szene_ids: BTreeMap<String, i64> = BTreeMap::new();
        for szene in &sicherung.szenen {
            transaktion.execute(
                "INSERT INTO szene (name, reihenfolge) VALUES (?1, ?2)",
                params![szene.name, szene.reihenfolge],
            )?;
            let szene_id = transaktion.last_insert_rowid();
            szene_ids.insert(szene.name.clone(), szene_id);

            for schritt in &szene.schritte {
                let geraet_id = *geraet_ids
                    .get(&(schritt.raum.clone(), schritt.geraet.clone()))
                    .ok_or_else(|| {
                        KonfigFehler::SicherungUnschluessig(format!(
                            "die Szene {:?} nennt das Gerät {:?}, das es in der Sicherung nicht \
                             gibt",
                            szene.name, schritt.geraet
                        ))
                    })?;
                transaktion.execute(
                    "INSERT INTO szene_schritt (szene_id, geraet_id, art, wert)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![szene_id, geraet_id, schritt.art, schritt.wert],
                )?;
            }
        }

        // Die Zeitplaene ganz zuletzt: sie verweisen auf Geraete, Gruppen und
        // Szenen, und die muss es alle erst geben. `DELETE FROM geraet`,
        // `gruppe` und `szene` oben haben sie ueber die Fremdschluessel schon
        // mitgeraeumt — die Zeile hier faengt die Zeitplaene ab, deren Ziel es
        // in beiden Staenden nicht gibt.
        transaktion.execute("DELETE FROM zeitplan", [])?;
        for zeitplan in &sicherung.zeitplaene {
            let fehlt = || {
                KonfigFehler::SicherungUnschluessig(format!(
                    "der Zeitplan {:?} nennt {} {:?}, das es in der Sicherung nicht gibt",
                    zeitplan.name, zeitplan.zielart, zeitplan.ziel
                ))
            };
            let (geraet_id, gruppe_id, szene_id) = match zeitplan.zielart.as_str() {
                "geraet" => (
                    Some(
                        *geraet_ids
                            .get(&(zeitplan.raum.clone(), zeitplan.ziel.clone()))
                            .ok_or_else(fehlt)?,
                    ),
                    None,
                    None,
                ),
                "gruppe" => (
                    None,
                    Some(*gruppe_ids.get(&zeitplan.ziel).ok_or_else(fehlt)?),
                    None,
                ),
                "szene" => (
                    None,
                    None,
                    Some(*szene_ids.get(&zeitplan.ziel).ok_or_else(fehlt)?),
                ),
                sonst => {
                    return Err(KonfigFehler::SicherungUnschluessig(format!(
                        "der Zeitplan {:?} nennt eine Zielart {sonst:?}, die es nicht gibt",
                        zeitplan.name
                    )))
                }
            };

            transaktion.execute(
                "INSERT INTO zeitplan
                    (name, aktiv, zeitart, stunde, minute, ereignis, versatz_minuten,
                     tage, geraet_id, gruppe_id, szene_id, handlung_art, handlung_wert)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                params![
                    zeitplan.name,
                    zeitplan.aktiv,
                    zeitplan.zeitart,
                    zeitplan.stunde,
                    zeitplan.minute,
                    zeitplan.ereignis,
                    zeitplan.versatz_minuten,
                    zeitplan.tage,
                    geraet_id,
                    gruppe_id,
                    szene_id,
                    zeitplan.handlung_art,
                    zeitplan.handlung_wert,
                ],
            )?;
        }

        // Der Standort zum Schluss: er haengt an nichts und nimmt nichts mit.
        // Eine Sicherung ohne ihn loescht den vorhandenen — sie ersetzt die
        // Konfiguration als Ganzes, und ein stehengebliebener Standort waere
        // der eine Rest der alten Anlage in der neuen.
        transaktion.execute("DELETE FROM standort", [])?;
        if let Some(standort) = &sicherung.standort {
            transaktion.execute(
                "INSERT INTO standort (id, breite, laenge) VALUES (1, ?1, ?2)",
                params![standort.breite, standort.laenge],
            )?;
        }

        Ok(())
    }
}

/// Kuerzeste und laengste PIN. Begruendung bei [`Konfiguration::pin_setzen`].
const PIN_MINDESTLAENGE: usize = 4;
const PIN_HOECHSTLAENGE: usize = 8;

/// Laenge des Salts in Byte, wie von Argon2 empfohlen.
const SALZLAENGE: usize = 16;

/// Prueft das Format der PIN, bevor sie gehasht wird.
///
/// Der Text der Meldung steht bei [`KonfigFehler::PinUnzulaessig`]; er
/// erscheint unveraendert in der Oberflaeche.
fn pin_pruefen(pin: &str) -> Result<(), KonfigFehler> {
    let laenge = pin.chars().count();
    if !(PIN_MINDESTLAENGE..=PIN_HOECHSTLAENGE).contains(&laenge)
        || !pin.chars().all(|zeichen| zeichen.is_ascii_digit())
    {
        return Err(KonfigFehler::PinUnzulaessig);
    }
    Ok(())
}

/// Hasht die PIN mit Argon2id und einem frischen Salt.
///
/// Das Salt kommt aus der Zufallsquelle des Betriebssystems und nicht aus
/// einem Generator mit eigenem Zustand: ein Dienst, der beim Systemstart als
/// erstes hochkommt, hat wenig, woraus sich ein solcher Zustand saeen liesse.
fn pin_hashen(pin: &str) -> Result<String, KonfigFehler> {
    let mut roh = [0u8; SALZLAENGE];
    getrandom::fill(&mut roh).map_err(|fehler| KonfigFehler::PinAblage(fehler.to_string()))?;
    let salz = SaltString::encode_b64(&roh)
        .map_err(|fehler| KonfigFehler::PinAblage(fehler.to_string()))?;
    Ok(Argon2::default()
        .hash_password(pin.as_bytes(), &salz)
        .map_err(|fehler| KonfigFehler::PinAblage(fehler.to_string()))?
        .to_string())
}

pub fn richtung_als_text(richtung: Leserichtung) -> &'static str {
    match richtung {
        Leserichtung::Eingang => "eingang",
        Leserichtung::Ausgang => "ausgang",
    }
}

/// `"digital"` oder `"analog"` — die Schreibweise, die in der Spalte `art`
/// steht und die die CHECK-Regel der Tabelle kennt.
pub fn art_als_text(art: &Kanalart) -> &'static str {
    match art {
        Kanalart::Digital => "digital",
        Kanalart::Analog { .. } => "analog",
    }
}

/// Die Einheit eines Analogkanals. Bei einem Bitkanal `None` — die Tabelle
/// laesst dort ohnehin keine stehen.
pub fn einheit_aus(art: &Kanalart) -> Option<&str> {
    match art {
        Kanalart::Digital => None,
        Kanalart::Analog { einheit } => Some(einheit.as_str()),
    }
}

/// Deutet Art und Einheit aus der Datenbank.
///
/// Eine Einheit, die an einem als digital gefuehrten Kanal steht, wird
/// verworfen statt gedeutet — die Tabelle laesst sie dort nicht zu, und was
/// trotzdem dort stuende, waere von Hand hineingeschrieben. Eine **fehlende**
/// Einheit an einem Analogkanal wird zur leeren Beschriftung: der Wert gilt
/// trotzdem, er hat dann nur keinen Namen fuer seine Groesse.
pub fn art_aus_text(art: &str, einheit: Option<String>) -> Kanalart {
    match art {
        "analog" => Kanalart::Analog {
            einheit: einheit.unwrap_or_default(),
        },
        _ => Kanalart::Digital,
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
    /// Grenzwerte an einem Kanal, der kein Analogausgang ist.
    GrenzenNurAnAnalogkanal(String),
    /// Ein erinnerter Dimmwert von null oder darunter. Aus ist kein erinnerter
    /// Stand.
    DimmwertUngueltig(i32),
    /// Der Rohbereich einer Umrechnung hat keine Breite.
    RohbereichOhneBreite(i32),
    /// Das Minimum liegt ueber dem Maximum.
    GrenzenVerdreht {
        min: i32,
        max: i32,
    },
    DatenpunktUnbekannt(String),
    /// Dieselbe Geraetenummer steht zweimal in derselben Gruppe.
    GeraetDoppeltInGruppe(i64),
    /// Dieselbe Geraetenummer steht zweimal in derselben Szene.
    GeraetDoppeltInSzene(i64),
    NameLeer,
    /// Die Abschaltgrenze eines Antriebs ist null oder negativ.
    AbschaltgrenzeUngueltig(i64),
    /// Die gemessene Fahrdauer ist null oder negativ.
    ///
    /// Getrennt von [`KonfigFehler::AbschaltgrenzeUngueltig`], weil die beiden Werte
    /// Verschiedenes bedeuten und der Nutzer beide Felder vor sich hat: eine
    /// Meldung ueber „die Abschaltgrenze" waere im falschen Feld gesucht.
    FahrdauerUngueltig(i64),
    /// Die Herkunft einer Fahrdauer ist weder `"gemessen"` noch `"hand"`.
    ///
    /// Trifft eine Sicherungsdatei aus fremder Hand oder eine von Hand
    /// geaenderte Zeile. Lieber eine klare Ablehnung als eine Herkunft, die die
    /// Oberflaeche nicht deuten kann.
    HerkunftUnbekannt(String),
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
        /// Was sortiert werden sollte, fuer die Meldung: `"Räume"` oder
        /// `"Geräten in diesem Raum"`. Es sind zwei Listen mit derselben Regel,
        /// und eine Meldung, die immer von Räumen spricht, schickt den Nutzer
        /// in den falschen Abschnitt.
        was: &'static str,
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
    /// Eine Fahrtrichtung, die dieser Programmstand nicht kennt.
    FahrtrichtungUnbekannt(String),
    /// Ein Geraet mit dieser Nummer gibt es nicht.
    GeraetUnbekannt(i64),
    AntriebsverknuepfungVorhanden {
        eingang: String,
        geraet: String,
    },
    /// Der Name soll geloest werden, aber es haengen Verknuepfungen daran.
    ///
    /// Sie mitzuloeschen waere ein stiller Verlust von Konfiguration, siehe
    /// [`Konfiguration::zuordnung_loesen`].
    DatenpunktInVerknuepfung {
        datenpunkt: String,
        verknuepfungen: Vec<String>,
    },
    /// Die eingegebene PIN hat nicht das verlangte Format.
    PinUnzulaessig,
    /// Die gespeicherte PIN laesst sich nicht lesen oder keine neue schreiben.
    ///
    /// Trifft eine von Hand geaenderte Zeile in `zugang` oder eine
    /// Zufallsquelle, die nichts hergibt. Beides ist nichts, was der Nutzer
    /// richtigstellen kann — deshalb nennt die Meldung den Ausweg und nicht
    /// die Ursache.
    PinAblage(String),
    /// Der Schreibvorgang haette einen Konfigurationsstand hergestellt, den es
    /// so nicht geben darf. Er wurde zurueckgenommen; siehe
    /// [`Konfiguration::schreiben`].
    ///
    /// Enthaelt nur die **neu** hinzugekommenen Verstoesse — was schon vorher
    /// dastand, wird geduldet und steht in [`Konfiguration::verstoesse`].
    StandUnstimmig(Vec<Verstoss>),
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
            Self::DimmwertUngueltig(wert) => write!(
                f,
                "{wert} ist kein erinnerter Dimmwert — ausgeschaltet ist das Gegenteil \
                 davon und wird nicht gemerkt"
            ),
            Self::RohbereichOhneBreite(wert) => write!(
                f,
                "der Rohbereich fängt und endet bei {wert} — daraus läßt sich kein \
                 Anzeigewert rechnen"
            ),
            Self::GrenzenNurAnAnalogkanal(adresse) => write!(
                f,
                "der Kanal {adresse} ist kein Analogausgang — Grenzwerte gibt es nur dort, \
                 wo auch etwas zu begrenzen ist"
            ),
            Self::GrenzenVerdreht { min, max } => write!(
                f,
                "das Minimum {min} liegt über dem Maximum {max} — ein Bereich, den \
                 kein Wert einhalten kann"
            ),
            Self::DatenpunktUnbekannt(name) => write!(
                f,
                "der Datenpunkt {name} ist nicht vergeben — der Kanal muss erst benannt werden"
            ),
            Self::GeraetDoppeltInGruppe(id) => write!(
                f,
                "das Gerät mit der Nummer {id} steht zweimal in derselben Gruppe — \
                 der zweite Befehl täte nichts"
            ),
            Self::GeraetDoppeltInSzene(id) => write!(
                f,
                "das Gerät mit der Nummer {id} hat zweimal ein Ziel in derselben Szene — \
                 welches gälte, entschiede die Reihenfolge"
            ),
            Self::NameLeer => write!(f, "der Name darf nicht leer sein"),
            Self::AbschaltgrenzeUngueltig(wert) => write!(
                f,
                "die Abschaltgrenze muss größer als null sein, nicht {wert} ms"
            ),
            Self::FahrdauerUngueltig(wert) => write!(
                f,
                "die Fahrdauer muss größer als null sein, nicht {wert} ms — \
                 sie darf leer bleiben, dann bleibt die Position unbekannt"
            ),
            Self::HerkunftUnbekannt(text) => write!(
                f,
                "„{text}“ ist keine Herkunft einer Fahrdauer — erlaubt sind \
                 „gemessen“ und „hand“"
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
            Self::SortierungUnvollstaendig {
                was,
                genannt,
                vorhanden,
            } => write!(
                f,
                "die Sortierung nennt {genannt} von {vorhanden} {was} — sie muss alle \
                 genau einmal nennen"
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
            Self::FahrtrichtungUnbekannt(richtung) => write!(
                f,
                "unbekannte Fahrtrichtung: {richtung} — möglich sind „auf“ und „ab“"
            ),
            Self::GeraetUnbekannt(id) => write!(f, "es gibt kein Gerät mit der Nummer {id}"),
            Self::AntriebsverknuepfungVorhanden { eingang, geraet } => write!(
                f,
                "{eingang} fährt „{geraet}“ bereits — derselbe Taster fährt denselben Antrieb \
                 in höchstens eine Richtung, sonst entstünden bei jedem Druck zwei \
                 gegenläufige Fahrbefehle"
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
            Self::PinUnzulaessig => write!(
                f,
                "die PIN besteht aus {PIN_MINDESTLAENGE} bis {PIN_HOECHSTLAENGE} Ziffern"
            ),
            Self::PinAblage(grund) => write!(
                f,
                "der Zugriffsschutz lässt sich nicht lesen ({grund}) — er kann am Gerät mit \
                 „hausautomation --pin-loeschen“ zurückgesetzt werden"
            ),
            // Wie bei „Namen lösen": genannt wird, was im Weg steht, nicht was
            // verboten war. Geloescht wird nichts.
            Self::StandUnstimmig(verstoesse) => write!(
                f,
                "so bliebe die Konfiguration nicht stimmig: {}",
                verstoesse
                    .iter()
                    .map(|verstoss| verstoss.meldung.as_str())
                    .collect::<Vec<_>>()
                    .join("; ")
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
