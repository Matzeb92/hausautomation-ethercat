//! Export und Import der Konfiguration als Sicherungsdatei.
//!
//! # Warum verschachteltes JSON und keine Kopie der Datenbankdatei
//!
//! Eine Sicherung soll lesbar sein. Wer nach zwei Jahren nachsehen will, an
//! welchem Kanal die Kuechenlampe haengt, soll die Datei oeffnen koennen und
//! nicht ein SQLite-Werkzeug suchen muessen.
//!
//! # Warum keine Datenbank-Ids in der Datei stehen
//!
//! `raum.id` ist eine Zaehlnummer dieser einen Installation und sagt sonst
//! nichts. Ein Geraet verweist in der Sicherung deshalb auf den **Namen**
//! seines Raums und auf den **Namen** seines Datenpunkts. Beides hat der Nutzer
//! vergeben, beides bleibt beim Einspielen gueltig, und eine Sicherung laesst
//! sich von Hand lesen und notfalls von Hand reparieren.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Die Vorgabe fuer `KanalSicherung::art`: alles, was aus einem aelteren Stand
/// kommt, ist digital.
fn digital() -> String {
    String::from("digital")
}

/// Eine vollstaendige Konfiguration als Datei.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sicherung {
    /// Schemaversion, aus der die Sicherung stammt. Eingespielt wird nur, was
    /// zum laufenden Programmstand passt.
    pub schema_version: u32,
    pub busse: Vec<BusSicherung>,
    pub raeume: Vec<RaumSicherung>,
    pub geraete: Vec<GeraetSicherung>,
    pub verknuepfungen: Vec<VerknuepfungSicherung>,
    /// Die Wandtaster auf Antrieben.
    ///
    /// `#[serde(default)]`, damit eine Sicherung aus einem Stand ohne diese
    /// Tabelle lesbar bleibt — sie hat dann eben keine.
    #[serde(default)]
    pub antriebsverknuepfungen: Vec<AntriebsverknuepfungSicherung>,
    /// Die Gruppen. `#[serde(default)]` aus demselben Grund wie oben.
    #[serde(default)]
    pub gruppen: Vec<GruppeSicherung>,
    /// Die Szenen. Ebenso.
    #[serde(default)]
    pub szenen: Vec<SzeneSicherung>,
    /// Die Zeitplaene. Ebenso.
    #[serde(default)]
    pub zeitplaene: Vec<ZeitplanSicherung>,
    /// Der Standort fuer die Sonnenzeiten.
    ///
    /// Er gehoert zur **Anlage** und nicht zum Geraet — anders als der
    /// Zugang, der in keiner Sicherung steht. Wer seine Konfiguration auf
    /// neue Hardware umzieht, zieht sein Haus nicht um.
    ///
    /// `#[serde(default)]` wie oben: eine Sicherung ohne diese Angabe hat
    /// eben keinen Standort.
    #[serde(default)]
    pub standort: Option<StandortSicherung>,
}

/// Der Standort in der Sicherungsdatei. Dezimalgrad, Nord und Ost positiv.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StandortSicherung {
    pub breite: f64,
    pub laenge: f64,
}

/// Eine Szene in der Sicherungsdatei.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SzeneSicherung {
    pub name: String,
    pub reihenfolge: i64,
    pub schritte: Vec<SzenenschrittSicherung>,
}

/// Ein Zielzustand in der Sicherungsdatei.
///
/// Das Geraet steht wie ueberall hier als **Name im Raum** und nicht als
/// Zaehlnummer — wer die Datei nach zwei Jahren oeffnet, soll
/// `Rollladen Süd (Wohnzimmer) → 80 %` lesen koennen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SzenenschrittSicherung {
    pub geraet: String,
    /// Name des Raums — `None` heisst „ohne Raum".
    pub raum: Option<String>,
    /// `"schalten"` oder `"position"`.
    pub art: String,
    /// 0 oder 1 bei `schalten`, Promille bei `position`.
    pub wert: i64,
}

/// Eine Gruppe in der Sicherungsdatei.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GruppeSicherung {
    pub name: String,
    pub reihenfolge: i64,
    pub mitglieder: Vec<MitgliedSicherung>,
}

/// Ein Mitglied einer Gruppe — bezeichnet wie ueberall hier ueber Namen.
///
/// Der Geraetename ist je Raum eindeutig, also gehoert der Raum dazu. Dieselbe
/// Bezeichnung wie bei [`AntriebsverknuepfungSicherung`]: wer die Datei
/// oeffnet, soll „Rollladen Süd (Wohnzimmer)" lesen und nicht `42`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MitgliedSicherung {
    pub geraet: String,
    /// Name des Raums — `None` heisst „ohne Raum".
    pub raum: Option<String>,
}

/// Ein Wandtaster auf einem Antrieb in der Sicherungsdatei.
///
/// Wie ueberall hier Namen statt Zaehlnummern — das Ziel ist der **Geraetename**
/// und nicht seine Nummer, damit `taster.wz.ab → Rollladen Süd (ab)` dasteht.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AntriebsverknuepfungSicherung {
    pub eingang: String,
    /// Name des Geraets. Er ist je Raum eindeutig; steht ein Raum dabei, gehoert
    /// er dazu.
    pub geraet: String,
    /// Name des Raums, in dem das Geraet steht — `None` heisst „ohne Raum".
    pub raum: Option<String>,
    /// `"auf"` oder `"ab"`.
    pub richtung: String,
}

/// Eine Verknuepfung in der Sicherungsdatei.
///
/// Wie ueberall hier: Datenpunkt**namen** statt Zaehlnummern. Wer die Datei
/// nach zwei Jahren oeffnet, soll `taster.flur → licht.flur` lesen und nicht
/// `17 → 42`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerknuepfungSicherung {
    pub eingang: String,
    pub ausgang: String,
    /// `"taster"` oder `"schalter"`.
    pub art: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BusSicherung {
    pub quellen_id: String,
    pub name: String,
    pub art: String,
    pub schnittstelle: Option<String>,
    pub klemmen: Vec<KlemmeSicherung>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KlemmeSicherung {
    pub position: u16,
    pub hersteller: String,
    pub typ: String,
    pub revision: u32,
    pub kanaele: Vec<KanalSicherung>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KanalSicherung {
    pub adresse: String,
    pub nummer: u16,
    /// `"eingang"` oder `"ausgang"`.
    pub richtung: String,
    /// `"digital"` oder `"analog"`. `#[serde(default)]`, damit eine Sicherung
    /// aus einem Stand vor den Analogwerten lesbar bleibt — dort war jeder
    /// Kanal digital.
    #[serde(default = "digital")]
    pub art: String,
    /// Einheit eines Analogkanals: `"°C"`, `"%"`.
    #[serde(default)]
    pub einheit: Option<String>,
    /// Die Grenzen eines Analogausgangs, in Tausendsteln seiner Einheit.
    ///
    /// Sie gehoeren in die Sicherung, weil sie Konfiguration sind und nicht
    /// Beobachtung: wer seine Anlage auf neue Hardware umzieht, will nicht,
    /// dass jeder Dimmer wieder bei „nimmt keinen Wert an" anfaengt.
    #[serde(default)]
    pub grenze_min: Option<i32>,
    #[serde(default)]
    pub grenze_max: Option<i32>,
    /// Der vom Nutzer vergebene Name, falls es einen gibt.
    pub datenpunkt: Option<String>,
    pub bezeichnung: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RaumSicherung {
    pub name: String,
    pub reihenfolge: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeraetSicherung {
    pub name: String,
    pub art: String,
    /// Name des Raums, nicht seine Nummer.
    pub raum: Option<String>,
    pub reihenfolge: i64,
    /// Hoechstdauer einer Fahrt in Millisekunden.
    ///
    /// `#[serde(default)]`, damit eine Sicherung aus einem Stand ohne diese
    /// Spalte lesbar bleibt: sie bekommt dann die Vorgabe des Schemas. Was der
    /// Wert begrenzt, steht an der Spalte in `schema.rs`.
    ///
    /// Der `alias` ist der alte Name aus der Zeit vor MIGRATION_7. Eine
    /// Sicherung, die damals geschrieben wurde, bleibt damit einspielbar —
    /// sonst faenden diese und die naechste Angabe ihren Wert nicht und der
    /// Antrieb bekaeme kommentarlos die Vorgabe statt seiner Einstellung.
    #[serde(default = "abschaltgrenze_vorgabe", alias = "laufzeit_ms")]
    pub abschaltgrenze_ms: i64,
    /// Gemessene Fahrdauer in Millisekunden, oder `None`.
    ///
    /// Hier genuegt das schlichte `#[serde(default)]`: das Fehlen der Angabe
    /// und der Wert `null` bedeuten dasselbe — nicht gemessen. Es gibt keine
    /// Vorgabe, die eingesetzt werden koennte, und das ist der Punkt.
    #[serde(default, alias = "fahrzeit_ms")]
    pub fahrdauer_ms: Option<i64>,
    /// Woher die Fahrdauer stammt: `"gemessen"` oder `"hand"`.
    ///
    /// Fehlt sie, bleibt sie unbekannt — und das ist die richtige Antwort fuer
    /// eine Sicherung aus der Zeit davor. Eine eingesetzte Vorgabe waere eine
    /// erfundene Auskunft ueber etwas, das niemand mehr weiss.
    #[serde(default)]
    pub fahrdauer_herkunft: Option<String>,
    /// Der Tag, an dem die Fahrdauer gesetzt wurde, als `JJJJ-MM-TT`.
    ///
    /// Er wird mitgenommen und nicht beim Einspielen neu gestempelt: eine
    /// Sicherung zurueckzuspielen misst nichts nach. Stuende danach das Datum
    /// von heute da, waere aus einer alten Messung eine frische geworden.
    #[serde(default)]
    pub fahrdauer_seit: Option<String>,
    /// Ob sich das Geraet auch ohne die Steuerung bewegen laesst.
    ///
    /// Wie bei `abschaltgrenze_ms` mit ausdruecklicher Vorgabe statt mit
    /// `Default::default()`: `bool` faellt sonst auf `false` zurueck, und das
    /// waere ausgerechnet die unsichere Seite — eine alte Sicherung liesse
    /// jeden Antrieb seine Position laden, ohne dass jemand das zugesagt hat.
    #[serde(default = "von_hand_verstellbar_vorgabe")]
    pub von_hand_verstellbar: bool,
    /// Die Umrechnung eines Messwertgeraets: Einheit, Rohbereich,
    /// Anzeigebereich, Herkunft und Tag.
    ///
    /// Sie gehoert in die Sicherung, weil sie **Konfiguration** ist: der
    /// Nutzer hat sie eingetragen, und wer seine Anlage auf neue Hardware
    /// umzieht, will nicht jeden Fuehler noch einmal ausmessen. Das
    /// unterscheidet sie vom erinnerten Dimmwert, der eine Beobachtung ist und
    /// deshalb hier fehlt — so wie die Antriebsposition fehlt.
    ///
    /// Der Tag wird wie bei der Fahrdauer mitgenommen und nicht neu
    /// gestempelt: eine Sicherung zurueckzuspielen misst nichts nach.
    #[serde(default)]
    pub anzeige_einheit: Option<String>,
    #[serde(default)]
    pub roh_min: Option<i32>,
    #[serde(default)]
    pub roh_max: Option<i32>,
    #[serde(default)]
    pub anzeige_min: Option<i32>,
    #[serde(default)]
    pub anzeige_max: Option<i32>,
    #[serde(default)]
    pub umrechnung_herkunft: Option<String>,
    #[serde(default)]
    pub umrechnung_seit: Option<String>,
    /// Rolle auf Datenpunktnamen, etwa `{"schalten": "licht.kueche"}`.
    pub rollen: BTreeMap<String, String>,
}

/// Dieselbe Vorgabe wie im Schema — eine Sicherung ohne Angabe fuehrt zu
/// derselben Anlage wie eine Datenbank, die die Spalte gerade erst bekommen hat.
fn abschaltgrenze_vorgabe() -> i64 {
    120_000
}

/// Ebenso, und hier ist die Vorgabe zugleich die sichere Seite. Siehe die
/// Spalte in `schema.rs`.
fn von_hand_verstellbar_vorgabe() -> bool {
    true
}

/// Ein Zeitplan in der Sicherungsdatei.
///
/// Sein Ziel steht wie ueberall hier als **Name** und nicht als Zaehlnummer.
/// Welche Art von Ziel es ist, sagt `zielart` — anders als in der Datenbank,
/// wo drei Spalten stehen: eine Datei soll lesbar sein, und `"gruppe"` neben
/// `"Südseite"` liest sich besser als zwei leere Felder und ein gefuelltes.
///
/// Der Raum gehoert dazu, wenn das Ziel ein **Geraet** ist: Geraetenamen sind
/// nur je Raum eindeutig. Bei Gruppe und Szene bleibt er leer, denn die stehen
/// in keinem Raum.
///
/// **Nicht enthalten sind `zuletzt_ausgeloest` und `ausgesetzt_bis`.** Das eine
/// ist eine Beobachtung, das andere eine Bedienung von heute abend — beides
/// gehoert nicht in die Konfiguration einer Anlage. Eine Sicherung von gestern
/// brachte sonst das Aussetzen von gestern zurueck.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZeitplanSicherung {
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
    /// `"geraet"`, `"gruppe"` oder `"szene"`.
    pub zielart: String,
    pub ziel: String,
    /// Der Raum des Geraets — nur bei `zielart = "geraet"`, und `None` heisst
    /// dort „ohne Raum".
    pub raum: Option<String>,
    /// `"schalten"`, `"position"` oder `"fahren"`; bei einer Szene leer.
    pub handlung_art: Option<String>,
    pub handlung_wert: Option<i64>,
}
