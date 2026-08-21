//! Fachlogik: Geraete als fachliche Einheiten aus Datenpunkten.
//!
//! Arbeitet ausschliesslich auf Datenpunkten, nie auf Klemmen, Bytes oder Bits.
//! Schreibt nie selbst: Zustandsaenderungen gehen als Befehl in die
//! Befehlsqueue und von dort durch die Sicherheitsschicht.
//!
//! Phase 1 kennt zwei Geraetearten: Licht und Sensor. Rollladen, Markise und
//! Tor kommen ab Phase 2 dazu — die Struktur ist auf sie ausgelegt, die Logik
//! bewusst noch nicht da.
//!
//! # Warum ein Geraet seine Datenpunkte ueber Rollen fuehrt
//!
//! Ein Licht haengt an einem Datenpunkt, ein Rollladen an zweien, ein Tor an
//! einem Impulsausgang und spaeter zusaetzlich an Endlagen-Eingaengen. Wuerde
//! ein Geraet einfach *einen* Datenpunkt fuehren, muesste das Datenmodell fuer
//! jede neue Geraeteart umgebaut werden. Mit [`Rolle`] ist jeder dieser Faelle
//! dieselbe Struktur: eine Abbildung von Rolle auf Datenpunkt.

pub mod astro;
pub mod ortszeit;
pub mod zeitplan;

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

use ha_kern::befehl::{Befehl, Fahrt, Hoechstdauer};
use ha_kern::datenpunkt::{DatenpunktId, Leserichtung, Wert};

/// Was fuer ein Geraet das ist.
///
/// Bewusst **nicht** `non_exhaustive`: eine neue Art soll alle Stellen brechen,
/// die heute nur die vorhandenen kennen — allen voran die Sicherheitsschicht,
/// die dann ueber Verriegelung, Umschaltpause und Abschaltgrenze
/// entscheiden muss.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Geraeteart {
    /// Eine schaltbare Leuchte an einem digitalen Ausgang.
    Licht,
    /// Ein Melder an einem digitalen Eingang: Taster, Fensterkontakt,
    /// Bewegungsmelder.
    Sensor,
    /// Ein Antrieb an zwei gegenlaeufigen Ausgaengen.
    ///
    /// Er wird **gefahren, nicht geschaltet**: seine beiden Ausgaenge sind
    /// keine zwei Lampen, sondern zwei Richtungen desselben Motors. Was daraus
    /// folgt — Verriegelung, Umschaltpause, Abschaltgrenze —, erzwingt die
    /// Sicherheitsschicht ueber das
    /// [`Fahrpaar`](ha_kern::fahrpaar::Fahrpaar), das aus diesem Geraet
    /// entsteht. Hier steht davon nichts: die Fachlogik erzeugt Befehle, sie
    /// begrenzt nicht.
    Rollladen,
}

impl Geraeteart {
    /// Wie die Art in der Konfigurationsdatenbank steht.
    ///
    /// Die Spalte dort ist offener Text ohne feste Liste: eine neue Geraeteart
    /// ist ein neuer Wert und kein `ALTER TABLE`.
    pub fn als_text(self) -> &'static str {
        match self {
            Self::Licht => "licht",
            Self::Sensor => "sensor",
            Self::Rollladen => "rollladen",
        }
    }

    pub fn aus_text(text: &str) -> Result<Self, Geraetefehler> {
        match text {
            "licht" => Ok(Self::Licht),
            "sensor" => Ok(Self::Sensor),
            "rollladen" => Ok(Self::Rollladen),
            sonst => Err(Geraetefehler::UnbekannteArt(sonst.to_owned())),
        }
    }

    /// Die Rollen, die ein Geraet dieser Art besetzen muss — alle, keine mehr.
    pub fn rollen(self) -> &'static [Rolle] {
        match self {
            Self::Licht => &[Rolle::Schalten],
            Self::Sensor => &[Rolle::Messwert],
            Self::Rollladen => &[Rolle::Auf, Rolle::Ab],
        }
    }

    /// Ob ein Geraet dieser Art sich schalten laesst.
    pub fn schaltbar(self) -> bool {
        match self {
            Self::Licht => true,
            Self::Sensor => false,
            // Ein Antrieb kennt kein „an": er faehrt, und irgendwann steht er
            // wieder. Siehe [`Geraeteart::fahrbar`].
            Self::Rollladen => false,
        }
    }

    /// Ob ein Geraet dieser Art sich fahren laesst.
    pub fn fahrbar(self) -> bool {
        match self {
            Self::Licht | Self::Sensor => false,
            Self::Rollladen => true,
        }
    }
}

/// Wozu ein Datenpunkt an einem Geraet dient.
///
/// Ebenfalls **nicht** `non_exhaustive`, aus demselben Grund: `Auf` und `Ab`
/// eines Rollladens sind gegenlaeufig, und wer sie einfuehrt, muss dort
/// entscheiden, wo die Verriegelung greift.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rolle {
    /// Der Ausgang, den das Geraet schaltet.
    Schalten,
    /// Der Eingang, den das Geraet meldet.
    Messwert,
    /// Der Ausgang, der den Antrieb aufwaerts fahren laesst.
    Auf,
    /// Der Ausgang, der den Antrieb abwaerts fahren laesst.
    ///
    /// Zusammen mit [`Rolle::Auf`] das gegenlaeufige Paar. Dass sie nie
    /// zugleich bestromt werden duerfen, weiss dieses Crate **nicht** — es
    /// erzeugt nur Befehle. Erzwungen wird es in `ha-sicherheit`, und zwar
    /// ueber Datenpunkte statt ueber Rollen: die Sicherheitsschicht kennt keine
    /// Geraete.
    Ab,
}

impl Rolle {
    pub fn als_text(self) -> &'static str {
        match self {
            Self::Schalten => "schalten",
            Self::Messwert => "messwert",
            Self::Auf => "auf",
            Self::Ab => "ab",
        }
    }

    pub fn aus_text(text: &str) -> Result<Self, Geraetefehler> {
        match text {
            "schalten" => Ok(Self::Schalten),
            "messwert" => Ok(Self::Messwert),
            "auf" => Ok(Self::Auf),
            "ab" => Ok(Self::Ab),
            sonst => Err(Geraetefehler::UnbekannteRolle(sonst.to_owned())),
        }
    }

    /// Welche Leserichtung ein Datenpunkt in dieser Rolle haben muss.
    ///
    /// Geprueft wird das beim Anlegen: eine Lampe an einem Eingang ist kein
    /// Betriebsfehler, sondern ein Konfigurationsfehler, und den soll der
    /// Nutzer sofort sehen — nicht erst, wenn beim Druecken nichts passiert.
    pub fn richtung(self) -> Leserichtung {
        match self {
            Self::Schalten | Self::Auf | Self::Ab => Leserichtung::Ausgang,
            Self::Messwert => Leserichtung::Eingang,
        }
    }
}

impl fmt::Display for Rolle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.als_text())
    }
}

/// Eine fachliche Einheit aus einem oder mehreren Datenpunkten.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Geraet {
    pub id: i64,
    pub name: String,
    pub art: Geraeteart,
    pub raum: Option<i64>,
    pub reihenfolge: i64,
    pub datenpunkte: BTreeMap<Rolle, DatenpunktId>,
}

impl Geraet {
    /// Der Befehl, mit dem dieses Geraet ein- oder ausgeschaltet wird.
    ///
    /// Erzeugt **nur** den Befehl — geschaltet wird hier nichts. Er geht in die
    /// Befehlsqueue und von dort durch die Sicherheitsschicht, genau wie jede
    /// Bedienung aus der Diagnose oder vom Panel. Dieses Crate besitzt kein
    /// `Schreibrecht` und kann keines herstellen; ein Weg an der
    /// Sicherheitsschicht vorbei liesse sich hier gar nicht hinschreiben.
    pub fn schaltbefehl(&self, an: bool) -> Result<Befehl, Geraetefehler> {
        if !self.art.schaltbar() {
            return Err(Geraetefehler::NichtSchaltbar(self.art));
        }

        let datenpunkt = self
            .datenpunkte
            .get(&Rolle::Schalten)
            .ok_or(Geraetefehler::RolleFehlt(Rolle::Schalten))?;

        Ok(Befehl::Schalten {
            datenpunkt: datenpunkt.clone(),
            wert: Wert::Digital(an),
        })
    }

    /// Der Befehl, mit dem dieses Geraet faehrt oder anhaelt.
    ///
    /// Erzeugt **nur** den Befehl, wie [`Geraet::schaltbefehl`]. Ob er
    /// ausgefuehrt wird und wann, entscheidet die Sicherheitsschicht: sie
    /// verriegelt die Richtungen gegeneinander, haelt die Umschaltpause ein und
    /// begrenzt die Abschaltgrenze. Hier steht keine dieser Regeln, und sie liesse
    /// sich hier auch nicht umgehen — dieses Crate besitzt kein `Schreibrecht`.
    ///
    /// Als Kennung des Paares geht der **Auf**-Datenpunkt hinunter. Die Wahl
    /// ist eine Festlegung und keine Bedeutung: die Sicherheitsschicht nimmt
    /// jeden der beiden Datenpunkte als Namen des Paares an, und die Richtung
    /// steht in `fahrt`.
    pub fn fahrbefehl(&self, fahrt: Fahrt, dauer: Hoechstdauer) -> Result<Befehl, Geraetefehler> {
        Ok(Befehl::Fahren {
            datenpunkt: self.antriebspunkt()?.clone(),
            fahrt,
            dauer,
        })
    }

    /// Der Befehl, mit dem dieses Geraet eine **Position** anfaehrt.
    ///
    /// Ob sie erreichbar ist, entscheidet er nicht: bei unbekannter Position
    /// gibt es keine Richtung dorthin, und das merkt erst die
    /// Positionsschaetzung im Zyklus. Hier entsteht nur der Befehl — wie bei
    /// [`Geraet::fahrbefehl`] auch.
    pub fn fahrzielbefehl(&self, ziel: u16) -> Result<Befehl, Geraetefehler> {
        Ok(Befehl::FahrenNach {
            datenpunkt: self.antriebspunkt()?.clone(),
            ziel,
        })
    }

    /// Der Datenpunkt, unter dem dieses Geraet sein Fahrpaar benennt.
    fn antriebspunkt(&self) -> Result<&DatenpunktId, Geraetefehler> {
        if !self.art.fahrbar() {
            return Err(Geraetefehler::NichtFahrbar(self.art));
        }
        self.datenpunkte
            .get(&Rolle::Auf)
            .ok_or(Geraetefehler::RolleFehlt(Rolle::Auf))
    }

    /// Prueft, ob alle Rollen der Art besetzt sind und keine fremde dabei ist.
    pub fn rollen_pruefen(&self) -> Result<(), Geraetefehler> {
        for rolle in self.art.rollen() {
            if !self.datenpunkte.contains_key(rolle) {
                return Err(Geraetefehler::RolleFehlt(*rolle));
            }
        }
        for rolle in self.datenpunkte.keys() {
            if !self.art.rollen().contains(rolle) {
                return Err(Geraetefehler::RolleUnpassend {
                    art: self.art,
                    rolle: *rolle,
                });
            }
        }
        Ok(())
    }
}

/// Mehrere Geraete unter einem Namen, gemeinsam bedienbar.
///
/// # Warum eine Gruppe **ein Befehl je Geraet** ist und kein Sammelbefehl
///
/// Naheliegend waere ein `Befehl::Gruppe`, den die Sicherheitsschicht
/// auffaechert. Das ginge genau falsch herum: [`Befehl`] ist bewusst nicht
/// `non_exhaustive`, damit eine neue Variante dort eine Entscheidung erzwingt —
/// und die Entscheidung waere, dass `ha-sicherheit` Mitgliedschaften aufloest.
/// Damit waere „diese fuenf Rollladen heissen Suedseite" eine Angelegenheit der
/// Sicherheitsschicht geworden. Sie kennt `DatenpunktId` und `Fahrpaar` und
/// soll nichts weiter kennen.
///
/// Stattdessen entstehen hier **gewoehnliche Befehle**, einer je Mitglied, und
/// sie gehen durch dieselbe Queue wie ein Tastendruck aufs Panel. Eine Gruppe
/// ist damit eine Befehlsquelle wie eine Verknuepfung und kein zweiter Weg: es
/// gibt weiterhin genau eine Einmuendung in die Sicherheitsschicht. Der Zyklus
/// leert die Queue in **einem** Takt, also wirken alle Mitglieder im selben
/// 5-ms-Fenster und gehen in einem Rahmen auf den Bus.
///
/// # Warum eine Gruppe keine Geraeteart ist
///
/// Weil sie keine eigenen Datenpunkte hat und keine Rollen — `rollen_pruefen`
/// haette nichts zu pruefen. Und weil [`Geraet::schaltbefehl`] genau **einen**
/// Befehl liefert; die ganze befehlserzeugende Schnittstelle von [`Geraet`] ist
/// auf eins zu eins gebaut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gruppe {
    pub id: i64,
    pub name: String,
    pub mitglieder: Vec<Geraet>,
}

impl Gruppe {
    /// Ob sich diese Gruppe als Ganzes schalten laesst.
    ///
    /// Verlangt wird, dass **jedes** Mitglied es kann. Eine gemischte Gruppe
    /// bietet damit nichts an, statt eine Taste zu zeigen, die fuer die Haelfte
    /// der Mitglieder lautlos nichts tut. Wer beides will, legt zwei Gruppen an.
    ///
    /// Eine leere Gruppe kann nichts: sie ist im Entstehen und hat noch keinen
    /// Adressaten.
    pub fn schaltbar(&self) -> bool {
        !self.mitglieder.is_empty() && self.mitglieder.iter().all(|geraet| geraet.art.schaltbar())
    }

    /// Ob sich diese Gruppe als Ganzes fahren laesst. Dieselbe Regel wie bei
    /// [`Gruppe::schaltbar`].
    pub fn fahrbar(&self) -> bool {
        !self.mitglieder.is_empty() && self.mitglieder.iter().all(|geraet| geraet.art.fahrbar())
    }

    /// Ein Schaltbefehl je Mitglied, samt der Geraetenummer, zu der er gehoert.
    ///
    /// Die Nummer reist mit, damit der Aufrufer benennen kann, wessen Befehl
    /// nicht abgesetzt werden konnte — ein Mitglied, dessen Klemme gerade nicht
    /// am Bus ist, darf die uebrigen nicht aufhalten.
    pub fn schaltbefehle(&self, an: bool) -> Result<Vec<(i64, Befehl)>, Geraetefehler> {
        self.befehle(Gruppe::schaltbar, |geraet| geraet.schaltbefehl(an))
    }

    /// Ein Fahrbefehl je Mitglied.
    ///
    /// Jedes Mitglied bekommt seine **eigene** [`Hoechstdauer`]. Das
    /// Totmannprinzip ueberlebt das Auffaechern damit unveraendert: die Frist
    /// gilt je Fahrpaar in `ha-sicherheit`, und bleibt der Nachschub aus,
    /// stehen alle.
    pub fn fahrbefehle(
        &self,
        fahrt: Fahrt,
        dauer: Hoechstdauer,
    ) -> Result<Vec<(i64, Befehl)>, Geraetefehler> {
        self.befehle(Gruppe::fahrbar, |geraet| geraet.fahrbefehl(fahrt, dauer))
    }

    /// Ein Fahrbefehl auf eine **Position** je Mitglied.
    ///
    /// Wie [`Gruppe::fahrbefehle`], nur mit einem Ziel statt einer Richtung.
    /// Ein Mitglied, dessen Position unbekannt ist, wird dabei nicht hier
    /// abgefangen — der Befehl entsteht, und wer ihn absetzt, prueft vorher
    /// den Stand. Dieselbe Aufteilung wie bei einer Szene: die Fachlogik baut
    /// den Wunsch, die Schicht darueber weiss, ob er heute erfuellbar ist.
    pub fn fahrzielbefehle(&self, ziel: u16) -> Result<Vec<(i64, Befehl)>, Geraetefehler> {
        self.befehle(Gruppe::fahrbar, |geraet| geraet.fahrzielbefehl(ziel))
    }

    /// Der gemeinsame Teil: erst die Gruppe als Ganzes, dann Mitglied fuer
    /// Mitglied.
    ///
    /// Die Vorpruefung steht **vor** der Schleife, damit eine gemischte Gruppe
    /// gar nichts absetzt statt die Haelfte. Ein halb ausgefuehrter
    /// Gruppenbefehl waere der schlechteste Ausgang: die Anlage staende danach
    /// in einem Zustand, den niemand befohlen hat.
    fn befehle(
        &self,
        moeglich: fn(&Self) -> bool,
        bauen: impl Fn(&Geraet) -> Result<Befehl, Geraetefehler>,
    ) -> Result<Vec<(i64, Befehl)>, Geraetefehler> {
        if self.mitglieder.is_empty() {
            return Err(Geraetefehler::GruppeLeer);
        }
        if !moeglich(self) {
            // Die Art des ersten Mitglieds, das nicht mitmacht — sie steht in
            // der Meldung und sagt dem Nutzer, welches Mitglied er sucht.
            let sperrig = self
                .mitglieder
                .iter()
                .find(|geraet| bauen(geraet).is_err())
                .map(|geraet| geraet.art);
            return Err(match sperrig {
                Some(art) => Geraetefehler::GruppeGemischt(art),
                // Kann nicht vorkommen: `moeglich` ist falsch, also scheitert
                // mindestens ein Mitglied. Geraten wird trotzdem nicht.
                None => Geraetefehler::GruppeLeer,
            });
        }

        self.mitglieder
            .iter()
            .map(|geraet| bauen(geraet).map(|befehl| (geraet.id, befehl)))
            .collect()
    }
}

/// Der Zielzustand eines Geraets in einer Szene.
///
/// Bewusst **nicht** `non_exhaustive`, wie [`Geraeteart`] und [`Rolle`]: eine
/// dritte Zielart — Phase 5 bringt die Analogwerte — muss ueberall dort einen
/// Uebersetzungsfehler ausloesen, wo heute nur zwei bedacht sind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ziel {
    /// An oder aus. Fuer alles, was sich schalten laesst.
    Schalten(bool),
    /// Eine Position in **Promille** von der oberen Endlage.
    ///
    /// Dieselbe Einheit wie `antriebsposition` und aus demselben Grund: sie
    /// bleibt richtig, wenn jemand die Fahrdauer nachmisst.
    Position(u16),
}

impl Ziel {
    /// Wie die Art in der Spalte `szene_schritt.art` steht.
    pub fn art_als_text(self) -> &'static str {
        match self {
            Self::Schalten(_) => "schalten",
            Self::Position(_) => "position",
        }
    }

    /// Der Wert, wie er in der Spalte `szene_schritt.wert` steht.
    pub fn wert(self) -> i64 {
        match self {
            Self::Schalten(an) => i64::from(an),
            Self::Position(promille) => i64::from(promille),
        }
    }

    /// Deutet, was aus der Datenbank oder von aussen kommt.
    ///
    /// Eine Position ausserhalb von 0..=1000 wird abgewiesen und nicht
    /// zurechtgebogen: sie waere eine Zielangabe, die kein Behang erreichen
    /// kann, und ein stillschweigend gekappter Wert saehe hinterher aus, als
    /// haette der Nutzer ihn so gemeint.
    pub fn aus_teilen(art: &str, wert: i64) -> Result<Self, Geraetefehler> {
        match art {
            "schalten" => Ok(Self::Schalten(wert != 0)),
            "position" => match u16::try_from(wert) {
                Ok(promille) if promille <= 1000 => Ok(Self::Position(promille)),
                _ => Err(Geraetefehler::ZielwertUngueltig { art: "position", wert }),
            },
            sonst => Err(Geraetefehler::UnbekanntesZiel(sonst.to_owned())),
        }
    }
}

/// Ein benannter Satz von Zielzustaenden, per Knopf abrufbar.
///
/// # Warum ein schadhafter Schritt nicht die ganze Szene kostet
///
/// Anders als bei einer [`Gruppe`]. Dort ist **ein** Wunsch an viele gerichtet,
/// und ihn zur Haelfte auszufuehren liesse die Anlage in einem Zustand stehen,
/// den niemand befohlen hat. Eine Szene dagegen ist eine Liste **unabhaengiger**
/// Wuensche: „Abend" soll die Lichter machen, auch wenn ein Rollladen darin
/// inzwischen ein Licht geworden ist.
///
/// [`Szene::befehle`] liefert deshalb je Schritt ein eigenes Ergebnis, und wer
/// es absetzt, entscheidet ueber jeden einzeln — und meldet die uebrigen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Szene {
    pub id: i64,
    pub name: String,
    /// Geraet und sein Ziel, in der Reihenfolge, in der die Befehle abgehen.
    pub schritte: Vec<(Geraet, Ziel)>,
}

impl Szene {
    /// Ein Befehl je Schritt, samt der Geraetenummer — oder der Grund, warum
    /// dieser eine Schritt nicht geht.
    ///
    /// Erzeugt **nur** Befehle. Sie gehen in dieselbe Queue wie ein Tastendruck
    /// aufs Panel und von dort durch die Sicherheitsschicht; eine Szene ist
    /// damit eine Befehlsquelle wie eine Gruppe und kein zweiter Weg.
    pub fn befehle(&self) -> Vec<(i64, Result<Befehl, Geraetefehler>)> {
        self.schritte
            .iter()
            .map(|(geraet, ziel)| {
                let befehl = match ziel {
                    Ziel::Schalten(an) => geraet.schaltbefehl(*an),
                    Ziel::Position(promille) => geraet.fahrzielbefehl(*promille),
                };
                (geraet.id, befehl)
            })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Geraetefehler {
    /// Die Konfiguration nennt eine Geraeteart, die es (noch) nicht gibt.
    UnbekannteArt(String),
    UnbekannteRolle(String),
    /// Diese Geraeteart laesst sich nicht schalten — ein Sensor etwa.
    NichtSchaltbar(Geraeteart),
    /// Diese Geraeteart laesst sich nicht fahren — alles ohne Antrieb.
    NichtFahrbar(Geraeteart),
    /// Dem Geraet fehlt ein Datenpunkt, den seine Art braucht.
    RolleFehlt(Rolle),
    /// Diese Rolle gehoert nicht zu dieser Geraeteart.
    RolleUnpassend {
        art: Geraeteart,
        rolle: Rolle,
    },
    /// Der Datenpunkt zeigt in die falsche Richtung: eine Lampe an einem
    /// Eingang, ein Sensor an einem Ausgang.
    RichtungFalsch {
        rolle: Rolle,
        erwartet: Leserichtung,
    },
    /// Eine Gruppe ohne Mitglieder. Es gibt niemanden, an den der Befehl ginge.
    GruppeLeer,
    /// Nicht alle Mitglieder der Gruppe koennen diesen Befehl annehmen.
    ///
    /// Genannt wird die Art des ersten, das nicht mitmacht — damit der Nutzer
    /// weiss, welches Mitglied er sucht.
    GruppeGemischt(Geraeteart),
    /// Ein Szenenschritt nennt eine Zielart, die es (noch) nicht gibt.
    UnbekanntesZiel(String),
    /// Der Zielwert liegt ausserhalb dessen, was seine Art zulaesst.
    ZielwertUngueltig { art: &'static str, wert: i64 },
    /// Ein Ziel verlangt eine Position, und die des Antriebs ist unbekannt.
    ///
    /// Sie wird nach einer Referenzfahrt wieder bekannt; bis dahin gibt es
    /// keine Richtung zum Ziel.
    PositionUnbekannt,
}

impl fmt::Display for Geraetefehler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnbekannteArt(art) => write!(f, "unbekannte Geräteart: {art}"),
            Self::UnbekannteRolle(rolle) => write!(f, "unbekannte Rolle: {rolle}"),
            Self::NichtSchaltbar(art) => write!(
                f,
                "ein Gerät der Art {} lässt sich nicht schalten",
                art.als_text()
            ),
            Self::NichtFahrbar(art) => write!(
                f,
                "ein Gerät der Art {} lässt sich nicht fahren",
                art.als_text()
            ),
            Self::RolleFehlt(rolle) => write!(f, "dem Gerät fehlt der Datenpunkt für {rolle}"),
            Self::RolleUnpassend { art, rolle } => write!(
                f,
                "die Rolle {rolle} gehört nicht zu einem Gerät der Art {}",
                art.als_text()
            ),
            Self::RichtungFalsch { rolle, erwartet } => {
                let richtung = match erwartet {
                    Leserichtung::Eingang => "Eingang",
                    Leserichtung::Ausgang => "Ausgang",
                };
                write!(f, "die Rolle {rolle} verlangt einen {richtung}")
            }
            Self::UnbekanntesZiel(art) => write!(f, "unbekannte Zielart: {art}"),
            Self::PositionUnbekannt => write!(
                f,
                "die Position dieses Antriebs ist unbekannt — ohne sie gibt es keine Richtung \
                 zum Ziel. Einmal ganz auf oder ganz zu fahren stellt sie wieder her."
            ),
            Self::ZielwertUngueltig { art, wert } => write!(
                f,
                "{wert} ist kein gültiger Wert für ein Ziel der Art {art} — \
                 eine Position liegt zwischen 0 und 1000 Promille"
            ),
            Self::GruppeLeer => write!(f, "die Gruppe hat kein Gerät, das sie bedienen könnte"),
            Self::GruppeGemischt(art) => write!(
                f,
                "die Gruppe enthält ein Gerät der Art {} — gemeinsam bedienbar ist nur, \
                 was alle Mitglieder können",
                art.als_text()
            ),
        }
    }
}

impl Error for Geraetefehler {}

#[cfg(test)]
mod tests {
    use super::*;

    fn licht() -> Geraet {
        Geraet {
            id: 1,
            name: String::from("Deckenlicht"),
            art: Geraeteart::Licht,
            raum: Some(1),
            reihenfolge: 0,
            datenpunkte: BTreeMap::from([(Rolle::Schalten, DatenpunktId::neu("licht.kueche"))]),
        }
    }

    #[test]
    fn licht_erzeugt_einen_schaltbefehl() {
        assert_eq!(
            licht().schaltbefehl(true),
            Ok(Befehl::Schalten {
                datenpunkt: DatenpunktId::neu("licht.kueche"),
                wert: Wert::Digital(true),
            })
        );
    }

    #[test]
    fn ein_sensor_laesst_sich_nicht_schalten() {
        let sensor = Geraet {
            art: Geraeteart::Sensor,
            datenpunkte: BTreeMap::from([(Rolle::Messwert, DatenpunktId::neu("taster.flur"))]),
            ..licht()
        };

        assert_eq!(
            sensor.schaltbefehl(true),
            Err(Geraetefehler::NichtSchaltbar(Geraeteart::Sensor))
        );
    }

    #[test]
    fn fehlende_und_fremde_rollen_werden_erkannt() {
        assert_eq!(licht().rollen_pruefen(), Ok(()));

        let ohne = Geraet {
            datenpunkte: BTreeMap::new(),
            ..licht()
        };
        assert_eq!(
            ohne.rollen_pruefen(),
            Err(Geraetefehler::RolleFehlt(Rolle::Schalten))
        );

        let vermischt = Geraet {
            datenpunkte: BTreeMap::from([
                (Rolle::Schalten, DatenpunktId::neu("licht.kueche")),
                (Rolle::Messwert, DatenpunktId::neu("taster.flur")),
            ]),
            ..licht()
        };
        assert_eq!(
            vermischt.rollen_pruefen(),
            Err(Geraetefehler::RolleUnpassend {
                art: Geraeteart::Licht,
                rolle: Rolle::Messwert,
            })
        );
    }

    /// Jede Art und jede Rolle muss den Weg durch die Datenbank hin und zurueck
    /// ueberstehen — sonst faende eine gespeicherte Konfiguration ihre Geraete
    /// nach einem Neustart nicht wieder.
    #[test]
    fn arten_und_rollen_ueberstehen_die_datenbank() {
        for art in [Geraeteart::Licht, Geraeteart::Sensor, Geraeteart::Rollladen] {
            assert_eq!(Geraeteart::aus_text(art.als_text()), Ok(art));
            for rolle in art.rollen() {
                assert_eq!(Rolle::aus_text(rolle.als_text()), Ok(*rolle));
            }
        }

        assert_eq!(
            Geraeteart::aus_text("markise"),
            Err(Geraetefehler::UnbekannteArt(String::from("markise")))
        );
    }

    fn rollladen() -> Geraet {
        Geraet {
            id: 2,
            name: String::from("Südfenster"),
            art: Geraeteart::Rollladen,
            raum: Some(1),
            reihenfolge: 0,
            datenpunkte: BTreeMap::from([
                (Rolle::Auf, DatenpunktId::neu("rollladen.sued.auf")),
                (Rolle::Ab, DatenpunktId::neu("rollladen.sued.ab")),
            ]),
        }
    }

    #[test]
    fn ein_rollladen_erzeugt_fahrbefehle() {
        for fahrt in [Fahrt::Auf, Fahrt::Ab, Fahrt::Halt] {
            for dauer in [Hoechstdauer::Voll, Hoechstdauer::Getastet] {
                assert_eq!(
                    rollladen().fahrbefehl(fahrt, dauer),
                    Ok(Befehl::Fahren {
                        // Immer derselbe Datenpunkt: er benennt das Paar, die
                        // Richtung steht daneben.
                        datenpunkt: DatenpunktId::neu("rollladen.sued.auf"),
                        fahrt,
                        dauer,
                    })
                );
            }
        }
    }

    /// Eine Zielposition benennt dasselbe Paar. Ob sie erreichbar ist, weiss
    /// dieses Crate nicht — dafuer braeuchte es die Position, und die lebt im
    /// Zyklus.
    #[test]
    fn ein_rollladen_erzeugt_einen_zielbefehl() {
        assert_eq!(
            rollladen().fahrzielbefehl(500),
            Ok(Befehl::FahrenNach {
                datenpunkt: DatenpunktId::neu("rollladen.sued.auf"),
                ziel: 500,
            })
        );
        assert_eq!(
            licht().fahrzielbefehl(500),
            Err(Geraetefehler::NichtFahrbar(Geraeteart::Licht))
        );
    }

    /// Ein Rollladen hat zwei Richtungen und kein „an". Wer ihn schalten will,
    /// meint einen seiner Ausgaenge einzeln — und genau das darf nicht gehen.
    #[test]
    fn ein_rollladen_laesst_sich_nicht_schalten_und_ein_licht_nicht_fahren() {
        assert_eq!(
            rollladen().schaltbefehl(true),
            Err(Geraetefehler::NichtSchaltbar(Geraeteart::Rollladen))
        );
        assert_eq!(
            licht().fahrbefehl(Fahrt::Ab, Hoechstdauer::Voll),
            Err(Geraetefehler::NichtFahrbar(Geraeteart::Licht))
        );
    }

    #[test]
    fn einem_rollladen_fehlt_eine_richtung() {
        let halb = Geraet {
            datenpunkte: BTreeMap::from([(Rolle::Ab, DatenpunktId::neu("rollladen.sued.ab"))]),
            ..rollladen()
        };

        assert_eq!(
            halb.rollen_pruefen(),
            Err(Geraetefehler::RolleFehlt(Rolle::Auf))
        );
        assert_eq!(
            halb.fahrbefehl(Fahrt::Auf, Hoechstdauer::Voll),
            Err(Geraetefehler::RolleFehlt(Rolle::Auf))
        );
    }

    /// Beide Richtungen sind Ausgaenge. Ein Rollladen an einem Eingang ist ein
    /// Konfigurationsfehler, und die Pruefung dafuer haengt an dieser Zuordnung.
    #[test]
    fn beide_fahrrichtungen_verlangen_einen_ausgang() {
        assert_eq!(Rolle::Auf.richtung(), Leserichtung::Ausgang);
        assert_eq!(Rolle::Ab.richtung(), Leserichtung::Ausgang);
    }

    fn zweites_licht() -> Geraet {
        Geraet {
            id: 3,
            name: String::from("Wandlampe"),
            datenpunkte: BTreeMap::from([(Rolle::Schalten, DatenpunktId::neu("licht.wand"))]),
            ..licht()
        }
    }

    fn gruppe(mitglieder: Vec<Geraet>) -> Gruppe {
        Gruppe {
            id: 1,
            name: String::from("Erdgeschoss"),
            mitglieder,
        }
    }

    /// **Die Kernzusage der Gruppe:** ein gewoehnlicher Befehl je Mitglied,
    /// derselbe, den auch ein Tastendruck auf das einzelne Geraet erzeugt. Kein
    /// Sammelbefehl, den die Sicherheitsschicht auffaechern muesste.
    #[test]
    fn eine_gruppe_erzeugt_einen_gewoehnlichen_befehl_je_mitglied() {
        let beide = gruppe(vec![licht(), zweites_licht()]);
        assert!(beide.schaltbar());

        assert_eq!(
            beide.schaltbefehle(true),
            Ok(vec![
                (1, licht().schaltbefehl(true).expect("Befehl")),
                (3, zweites_licht().schaltbefehl(true).expect("Befehl")),
            ])
        );
    }

    /// Jedes Mitglied bekommt seine eigene Hoechstdauer — das Totmannprinzip
    /// ueberlebt das Auffaechern unveraendert.
    #[test]
    fn eine_fahrgruppe_faechert_getastet_wie_voll_auf() {
        let zweiter = Geraet {
            id: 4,
            name: String::from("Nordfenster"),
            datenpunkte: BTreeMap::from([
                (Rolle::Auf, DatenpunktId::neu("rollladen.nord.auf")),
                (Rolle::Ab, DatenpunktId::neu("rollladen.nord.ab")),
            ]),
            ..rollladen()
        };
        let beide = gruppe(vec![rollladen(), zweiter.clone()]);
        assert!(beide.fahrbar());
        assert!(!beide.schaltbar());

        for dauer in [Hoechstdauer::Voll, Hoechstdauer::Getastet] {
            assert_eq!(
                beide.fahrbefehle(Fahrt::Ab, dauer),
                Ok(vec![
                    (2, rollladen().fahrbefehl(Fahrt::Ab, dauer).expect("Befehl")),
                    (4, zweiter.fahrbefehl(Fahrt::Ab, dauer).expect("Befehl")),
                ])
            );
        }
    }

    /// Eine gemischte Gruppe setzt **gar nichts** ab statt die Haelfte. Ein halb
    /// ausgefuehrter Gruppenbefehl liesse die Anlage in einem Zustand stehen,
    /// den niemand befohlen hat.
    #[test]
    fn eine_gemischte_gruppe_setzt_nichts_ab() {
        let gemischt = gruppe(vec![licht(), rollladen()]);
        assert!(!gemischt.schaltbar());
        assert!(!gemischt.fahrbar());

        assert_eq!(
            gemischt.schaltbefehle(true),
            Err(Geraetefehler::GruppeGemischt(Geraeteart::Rollladen))
        );
        assert_eq!(
            gemischt.fahrbefehle(Fahrt::Auf, Hoechstdauer::Voll),
            Err(Geraetefehler::GruppeGemischt(Geraeteart::Licht))
        );
    }

    /// Eine Gruppe im Entstehen hat noch keinen Adressaten.
    #[test]
    fn eine_leere_gruppe_kann_nichts() {
        let leer = gruppe(Vec::new());
        assert!(!leer.schaltbar());
        assert!(!leer.fahrbar());
        assert_eq!(leer.schaltbefehle(true), Err(Geraetefehler::GruppeLeer));
        assert_eq!(
            leer.fahrbefehle(Fahrt::Halt, Hoechstdauer::Voll),
            Err(Geraetefehler::GruppeLeer)
        );
    }

    /// Eine Szene erzeugt je Schritt einen gewoehnlichen Befehl — schalten fuer
    /// das Licht, eine Zielposition fuer den Antrieb.
    #[test]
    fn eine_szene_erzeugt_je_schritt_einen_befehl() {
        let szene = Szene {
            id: 1,
            name: String::from("Fernsehen"),
            schritte: vec![
                (licht(), Ziel::Schalten(false)),
                (rollladen(), Ziel::Position(800)),
            ],
        };

        assert_eq!(
            szene.befehle(),
            vec![
                (1, licht().schaltbefehl(false)),
                (2, rollladen().fahrzielbefehl(800)),
            ]
        );
    }

    /// **Ein schadhafter Schritt kostet nicht die ganze Szene.** Anders als bei
    /// einer Gruppe: dort ist ein Wunsch an viele gerichtet, hier sind es viele
    /// unabhaengige Wuensche.
    #[test]
    fn ein_schadhafter_schritt_laesst_die_uebrigen_stehen() {
        // Jemand hat aus dem Rollladen ein Licht gemacht; sein Ziel ist eine
        // Position und passt nicht mehr.
        let szene = Szene {
            id: 1,
            name: String::from("Abend"),
            schritte: vec![
                (licht(), Ziel::Schalten(true)),
                (licht(), Ziel::Position(500)),
            ],
        };

        let ergebnisse = szene.befehle();
        assert!(ergebnisse[0].1.is_ok());
        assert_eq!(
            ergebnisse[1].1,
            Err(Geraetefehler::NichtFahrbar(Geraeteart::Licht))
        );
    }

    /// Jedes Ziel muss den Weg durch die Datenbank hin und zurueck ueberstehen.
    #[test]
    fn ziele_ueberstehen_die_datenbank() {
        for ziel in [
            Ziel::Schalten(true),
            Ziel::Schalten(false),
            Ziel::Position(0),
            Ziel::Position(1000),
        ] {
            assert_eq!(
                Ziel::aus_teilen(ziel.art_als_text(), ziel.wert()),
                Ok(ziel)
            );
        }
    }

    /// Eine Position ausserhalb der Bahn wird abgewiesen und nicht gekappt: ein
    /// stillschweigend zurechtgebogener Wert saehe hinterher aus, als haette
    /// der Nutzer ihn so gemeint.
    #[test]
    fn ein_ziel_ausserhalb_der_bahn_wird_abgewiesen() {
        assert!(matches!(
            Ziel::aus_teilen("position", 1001),
            Err(Geraetefehler::ZielwertUngueltig { .. })
        ));
        assert!(matches!(
            Ziel::aus_teilen("position", -1),
            Err(Geraetefehler::ZielwertUngueltig { .. })
        ));
        assert!(matches!(
            Ziel::aus_teilen("dimmen", 50),
            Err(Geraetefehler::UnbekanntesZiel(_))
        ));
    }
}
