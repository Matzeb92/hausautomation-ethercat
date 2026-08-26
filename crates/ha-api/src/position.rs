//! Die Position eines Antriebs ueber einen Neustart retten.
//!
//! # Warum es das gibt
//!
//! Ein Rollladen ohne Handkurbel laesst sich nur ueber diese Anlage bewegen.
//! Wer ihn von Hand verstellen wollte, muesste ihn abklemmen — also kann sich
//! zwischen zwei Laeufen nichts an seiner Lage geaendert haben. Die Position
//! beim Start zu vergessen hiesse dort, ein Wissen wegzuwerfen, das noch
//! stimmt, und den Bediener zu einer Referenzfahrt zu zwingen, die nichts
//! herausfindet, was nicht schon bekannt waere.
//!
//! Das ist die begruendete Ausnahme von Sicherheitsregel 4. Sie gilt nur, wo
//! der Nutzer sie ausdruecklich eingetragen hat, und sie gilt auch dort nicht
//! bedingungslos — siehe unten.
//!
//! # Warum auch waehrend der Fahrt gespeichert wird
//!
//! **Weil die laufende Fahrt der Fall ist, in dem es darauf ankommt.** Stirbt
//! der Prozess im Stillstand, steht der letzte Satz ohnehin richtig da. Stirbt
//! er mitten in der Fahrt, entscheidet sich am Alter des Satzes, ob beim
//! naechsten Start eine Position uebrigbleibt oder nicht.
//!
//! Frueher wurde waehrend der Fahrt nichts geschrieben, und das war folgerichtig,
//! solange ein Satz mit Fahrtmarke beim Start **verworfen** wurde: er haette
//! nichts geaendert. Seit die Marke stattdessen einen Zuschlag ausloest, kehrt
//! sich das um — der Zuschlag kann nur so klein sein, wie der Satz frisch ist.
//! Ein Satz von vor zehn Sekunden Fahrt taugte fuer gar keinen Zuschlag; einer
//! von vor einem Prozent Fahrweg taugt fuer einen von einem Prozent.
//!
//! Geschrieben wird deshalb, sobald sich am Stand etwas aendert, das beim
//! naechsten Start zaehlt:
//!
//! - **Stillstand → Fahrt:** sofort, mit der Richtung. Ab hier wandert die
//!   Position, und der Satz sagt, wohin.
//! - **Waehrend der Fahrt:** jedes [`SCHREIBSCHRITT`] Promille. Das ist die
//!   ganze Ungenauigkeit, die ein Absturz kostet — neben dem, was der Antrieb
//!   bis zur Watchdog-Abschaltung noch laeuft ([`WATCHDOG_ABSCHALTUNG`]).
//! - **Fahrt → Stillstand,** nach [`BERUHIGUNG`]: die genaue Position und
//!   „steht". Hier zaehlt jede Aenderung, nicht erst ein Prozent — dieser Satz
//!   ist der einzige, der ohne Zuschlag gilt.
//!
//! # Was das kostet
//!
//! Eine volle Fahrt kostet hundert Schreibvorgaenge statt zwei. Zehn Rollladen
//! mit je zwei vollen Fahrten am Tag sind rund zweitausend statt hundert —
//! kleine `UPDATE`s auf eine Tabelle mit einer Zeile je Geraet, in der
//! Bedien-Welt, ohne Stimmigkeitspruefung. Eine getastete Fahrt von einer
//! Sekunde kostet weiterhin zwei: unter einem Prozent Fahrweg wird nichts
//! geschrieben.
//!
//! Dafuer ist die Position nach einem Absturz nicht mehr weg, sondern um
//! anderthalb Prozent unsicher. Genau das war der Anlass: „Position unbekannt"
//! trat zum dritten Mal auf, und jedes Mal war der Behang in Wahrheit dort, wo
//! die Anlage ihn zuletzt gesehen hatte.
//!
//! # Warum im Abholtakt beobachtet wird
//!
//! Der **Vergleich** laeuft mit [`crate::ABHOLTAKT`], also so oft, wie die
//! Bedien-Welt ohnehin beim Verteiler nachsieht; er kostet keinen
//! Datenbankzugriff. Es geht dabei allein um das Restfenster an der
//! Startflanke: wird der Fahrtbeginn erst 250 ms spaeter bemerkt, ist der
//! Behang schon gut ein Prozent weit und der gespeicherte Satz behauptet noch
//! Stillstand. Bei 20 ms ist es ein Zehntel Prozent — unter der Drift der
//! Schaetzung selbst.
//!
//! Der Takt begrenzt zugleich, wie fein [`SCHREIBSCHRITT`] ueberhaupt sein
//! kann: bei zwanzig Sekunden Fahrdauer legt ein Abholtakt ein Promille
//! zurueck. Ein Schreibschritt darunter waere ein Schritt, den dieser
//! Beobachter gar nicht sehen kann.
//!
//! # Warum das hier laeuft und nicht im Zyklus
//!
//! Gespeichert wird in der Datenbank, also in der Bedien-Welt. Der Zyklus
//! fasst sie nicht an — er darf auf nichts warten, was ein Dateisystem
//! beruehrt. Diese Aufgabe liest den Stand ueber den Verteiler (wartefrei,
//! ohne Sperre) und schreibt in ihrer eigenen Welt.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use ha_kern::befehl::Fahrtrichtung;
use ha_kern::datenpunkt::DatenpunktId;
use ha_kern::fahrstrecke::Promille;
use ha_kern::verteilung::Zustandsschnappschuss;
use tracing::warn;

use crate::{sperren, Bedienwelt, ABHOLTAKT};

/// Wie lange ein Antrieb stillstehen muss, bevor seine Position gespeichert
/// wird.
///
/// # Wogegen das steht
///
/// Gegen getastete Bedienung. Wer am Wandtaster tippt, erzeugt eine Folge
/// kurzer Fahrten; ohne diese Frist schriebe jeder Tipp zweimal. Mit ihr kostet
/// eine ganze Tippserie einen Schreibvorgang am Anfang und einen am Ende: die
/// Richtung steht nach dem ersten Tipp schon, ein einzelner Tipp bringt den
/// Behang keinen [`SCHREIBSCHRITT`] weit, und die Frist laeuft bei jedem neuen
/// Tipp von vorn los.
///
/// # Was sie kostet
///
/// Stirbt der Prozess innerhalb dieser Frist nach einem Halt, steht noch die
/// Fahrtmarke in der Datenbank — der Satz ist dann der letzte aus der Fahrt und
/// bekommt beim Start seinen Zuschlag. Das kostet anderthalb Prozent
/// Ungenauigkeit an einem Behang, der in Wahrheit genau steht. Frueher kostete
/// dasselbe Fenster die ganze Position.
const BERUHIGUNG: Duration = Duration::from_secs(2);

/// Wie weit der Behang fahren darf, bevor der naechste Satz faellig wird.
///
/// # Warum ein Weg und keine Frist
///
/// Weil es um den Weg geht. Eine Frist von einer Sekunde schreibt bei einem
/// langsamen Antrieb zu oft und bei einem schnellen zu selten; ein Promillemass
/// sagt unmittelbar, wie gross der Zuschlag beim naechsten Start ausfaellt —
/// naemlich genau so gross.
///
/// # Warum ein Prozent
///
/// Ein Prozent ist an einem Rollladen von anderthalb Metern gut ein
/// Zentimeter, also unter dem, was die Schaetzung ohnehin driftet. Feiner zu
/// schreiben brauchte mehr Schreibvorgaenge, um eine Zahl zu verbessern, die
/// hinter dem Komma ohnehin nicht stimmt. Gruender zu schreiben spart wenig
/// und macht den Zuschlag sichtbar: bei fuenf Prozent stuende ein Behang eine
/// Handbreit neben seiner Anzeige.
pub(crate) const SCHREIBSCHRITT: Promille = 10;

/// Wie lange ein Antrieb nach einem Ausfall der Steuerung noch laeuft.
///
/// Die Klemmen schalten ihre Ausgaenge selbstaendig ab, wenn laenger als etwa
/// 100 ms keine Prozessdaten ankommen (`docs/hardware.md`). Faellt der Rechner
/// aus, faehrt der Behang also noch diese Spanne weiter — und keine Sekunde
/// laenger, gleich wie lange der Ausfall dauert.
///
/// **Das ist der Grund, warum eine gespeicherte Position einen Absturz
/// ueberlebt.** Bei zwanzig Sekunden Fahrdauer sind 100 ms ein halbes Prozent.
pub(crate) const WATCHDOG_ABSCHALTUNG: Duration = Duration::from_millis(100);

/// Was zu einem Antrieb zuletzt in der Datenbank steht.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Gespeichert {
    position: Option<Promille>,
    /// Wohin gefahren wurde, als dieser Satz entstand. `None` heisst
    /// Stillstand — und nur dann gilt die Position beim Start ohne Zuschlag.
    richtung: Option<Fahrtrichtung>,
}

impl Gespeichert {
    /// Ob dieser Satz gegenueber dem zuletzt geschriebenen einen
    /// Schreibvorgang wert ist.
    ///
    /// # Warum im Stillstand jede Aenderung zaehlt und in der Fahrt erst ein
    /// Prozent
    ///
    /// Weil die beiden Saetze Verschiedenes leisten. Der Satz aus der Fahrt ist
    /// eine **Schranke**: er sagt, wie weit es hoechstens noch sein kann, und
    /// dafuer genuegt ein Prozent Aufloesung. Der Satz aus dem Stillstand ist
    /// die **Position**, die beim naechsten Start ohne Zuschlag gilt — an ihm
    /// waere jedes verschluckte Promille ein dauerhafter Fehler.
    fn lohnt_gegenueber(&self, vorher: Option<Gespeichert>) -> bool {
        let Some(vorher) = vorher else {
            return true;
        };
        // Jede Flanke: sie ist die Aussage selbst.
        if vorher.richtung != self.richtung {
            return true;
        }
        match (vorher.position, self.position) {
            (Some(alt), Some(neu)) if self.richtung.is_some() => {
                alt.abs_diff(neu) >= SCHREIBSCHRITT
            }
            (alt, neu) => alt != neu,
        }
    }
}

/// Was dieser Beobachter ueber einen Antrieb mitfuehrt.
struct Beobachtet {
    geraet_id: i64,
    /// Der zuletzt geschriebene Satz. `None` heisst: in diesem Lauf wurde noch
    /// nichts geschrieben, und was in der Datenbank steht, ist unbekannt.
    ///
    /// Bewusst nicht mit dem Inhalt der Datenbank vorbelegt: der einzige
    /// Zweck ist, ueberfluessige Schreibvorgaenge zu sparen, und ein
    /// zusaetzlicher am Anfang kostet nichts.
    geschrieben: Option<Gespeichert>,
    /// Wie lange dieser Antrieb schon stillsteht. `None`, solange er faehrt.
    steht_seit: Option<Duration>,
}

/// Beobachtet die Antriebe und haelt ihre Position fest.
///
/// Laeuft, solange der Webserver laeuft.
pub async fn sichern(welt: Arc<Bedienwelt>) {
    let mut takt = tokio::time::interval(ABHOLTAKT);
    takt.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut beobachtet: BTreeMap<DatenpunktId, Beobachtet> = BTreeMap::new();
    // Die Namen, zu denen die Zuordnung gebaut wurde. Sie aendern sich nur mit
    // den Fahrpaaren, also bei einer Umkonfiguration; der Vergleich je
    // Durchgang laeuft ueber eine Handvoll Namen und kostet nichts.
    let mut namen: Option<Vec<DatenpunktId>> = None;
    // **Und der Zaehler dazu.** Die Namen allein genuegen nicht: wer „von Hand
    // verstellbar" umstellt, aendert an den Fahrpaaren nichts, und dieser
    // Beobachter naehme den Antrieb sonst erst nach einem Neustart auf — also
    // ausgerechnet die Funktion nicht, die gerade eingeschaltet wurde. Genau
    // so ist es im Betrieb aufgefallen.
    let mut zaehler = welt.konfigurationszaehler();

    loop {
        takt.tick().await;

        let stand = welt.verteiler.lesen();
        let jetziger_zaehler = welt.konfigurationszaehler();
        // Beides, nicht eines von beiden: der Zaehler steigt womoeglich, bevor
        // der Zyklus die neuen Namen veroeffentlicht hat. Dann faellt ein
        // frisches Geraet beim ersten Neubau noch durch, und der
        // Namensvergleich holt es nach.
        if namen.as_deref() != Some(stand.antriebsnamen())
            || zaehler != jetziger_zaehler
            || namen.is_none()
        {
            match zuordnung_bauen(&welt, &stand) {
                Ok(neu) => beobachtet = neu,
                // Die Datenbank antwortet nicht. Ein Rollladen, dessen
                // Position ungespeichert bleibt, ist der kleinere Schaden —
                // beim naechsten Durchgang wird es wieder versucht.
                Err(fehler) => {
                    warn!(grund = %fehler, "Antriebspositionen: Zuordnung nicht lesbar");
                    continue;
                }
            }
            namen = Some(stand.antriebsnamen().to_vec());
            zaehler = jetziger_zaehler;
        }

        durchgang(&stand, &mut beobachtet, ABHOLTAKT, |geraet_id, satz| {
            sperren(&welt.konfiguration).antriebsposition_sichern(
                geraet_id,
                satz.position.map(i64::from),
                satz.richtung.map(Fahrtrichtung::als_text),
                crate::jetzt(),
            )
        });
    }
}

/// Ein Durchgang: vergleichen und, wo noetig, schreiben.
///
/// `schreiben` haelt einen Satz fest. Getrennt von der Schleife und von der
/// Datenbank, damit die Flankenlogik ohne Uhr, ohne Webserver und ohne
/// Dateisystem pruefbar ist — gerade die Zusage „zwei Schreibvorgaenge je
/// Fahrt und nicht zwanzig" laesst sich nur zaehlen, wenn das Zaehlen geht.
fn durchgang(
    stand: &Zustandsschnappschuss,
    beobachtet: &mut BTreeMap<DatenpunktId, Beobachtet>,
    spanne: Duration,
    mut schreiben: impl FnMut(i64, Gespeichert) -> Result<(), ha_konfiguration::KonfigFehler>,
) {
    for (auf, eintrag) in beobachtet.iter_mut() {
        let Some(antrieb) = stand.antrieb_von(auf) else {
            continue;
        };

        let faellig = if let Some(richtung) = antrieb.richtung {
            eintrag.steht_seit = None;
            // **Sofort**, ohne Frist, und mit der Position von jetzt: dieser
            // Satz ist die Schranke, an der sich ein Neustart nach einem
            // Absturz festhaelt. Je frischer er ist, desto kleiner der
            // Zuschlag.
            Some(Gespeichert {
                position: antrieb.position(),
                richtung: Some(richtung),
            })
        } else {
            let steht_seit = eintrag.steht_seit.unwrap_or(Duration::ZERO) + spanne;
            eintrag.steht_seit = Some(steht_seit);
            (steht_seit >= BERUHIGUNG).then_some(Gespeichert {
                position: antrieb.position(),
                richtung: None,
            })
        };

        // Nur, wo es sich lohnt. In einem stillen Haus geschieht hier gar
        // nichts, eine Tippserie kostet zwei Schreibvorgaenge statt zwanzig,
        // und waehrend der Fahrt einen je Prozent statt einen je Abholtakt.
        let Some(satz) = faellig.filter(|satz| satz.lohnt_gegenueber(eintrag.geschrieben)) else {
            continue;
        };

        match schreiben(eintrag.geraet_id, satz) {
            Ok(()) => eintrag.geschrieben = Some(satz),
            // Nicht gemerkt: beim naechsten Durchgang wird es wieder versucht.
            Err(fehler) => {
                warn!(antrieb = %auf, grund = %fehler, "Antriebsposition nicht speicherbar");
            }
        }
    }
}

/// Welcher Antrieb zu welchem Geraet gehoert.
///
/// Nur die Geraete, deren Position ueberhaupt gespeichert werden soll: bei
/// „von Hand verstellbar" gaebe es beim Start nichts zu laden, und dann waere
/// jeder Schreibvorgang eine Zeile, die niemand liest.
///
/// Neu gebaut nur, wenn der Schnappschuss andere Antriebsnamen traegt — also
/// bei einer Umkonfiguration.
fn zuordnung_bauen(
    welt: &Bedienwelt,
    stand: &Zustandsschnappschuss,
) -> Result<BTreeMap<DatenpunktId, Beobachtet>, ha_konfiguration::KonfigFehler> {
    let geraete = sperren(&welt.konfiguration).geraete()?;
    let mut zuordnung = BTreeMap::new();

    for geraet in geraete {
        if geraet.von_hand_verstellbar {
            continue;
        }
        let Some(auf) = geraet.rollen.get(ha_geraete::Rolle::Auf.als_text()) else {
            continue;
        };
        let auf = DatenpunktId::neu(auf);
        // Was der Zyklus nicht als Antrieb fuehrt, hat keinen Stand, den man
        // festhalten koennte — ein Geraet ohne brauchbares Fahrpaar etwa.
        if stand.antrieb_von(&auf).is_none() {
            continue;
        }
        zuordnung.insert(
            auf,
            Beobachtet {
                geraet_id: geraet.id,
                geschrieben: None,
                steht_seit: None,
            },
        );
    }

    Ok(zuordnung)
}

#[cfg(test)]
mod tests {
    use super::*;

    use ha_kern::fahrstrecke::{Positionslage, UNTEN};
    use ha_kern::verteilung::{verteilung_starten, Antriebsstand, Veroeffentlicher};
    use ha_kern::zustandsabbild::kern_starten;

    const AUF: &str = "r.sued.auf";

    /// Der Antrieb, den diese Tests beobachten.
    fn beobachtet() -> BTreeMap<DatenpunktId, Beobachtet> {
        BTreeMap::from([(
            DatenpunktId::neu(AUF),
            Beobachtet {
                geraet_id: 1,
                geschrieben: None,
                steht_seit: None,
            },
        )])
    }

    /// Legt einen Stand hin, wie der Zyklus es nach einem Takt taete.
    struct Zyklus {
        abbild: ha_kern::zustandsabbild::Zustandsabbild,
        veroeffentlicher: Veroeffentlicher,
        verteiler: Arc<ha_kern::verteilung::Zustandsverteiler>,
        namen: Arc<Vec<DatenpunktId>>,
    }

    impl Zyklus {
        fn neu() -> Self {
            let (abbild, _recht) = kern_starten();
            let (verteiler, veroeffentlicher) = verteilung_starten();
            Self {
                abbild,
                veroeffentlicher,
                verteiler,
                namen: Arc::new(vec![DatenpunktId::neu(AUF)]),
            }
        }

        fn melden(
            &mut self,
            position: Option<Promille>,
            richtung: Option<Fahrtrichtung>,
        ) -> Arc<Zustandsschnappschuss> {
            self.veroeffentlicher.veroeffentlichen(
                &mut self.abbild,
                &[Antriebsstand {
                    lage: match position {
                        Some(position) => Positionslage::Bekannt(position),
                        None => Positionslage::default(),
                    },
                    ziel: None,
                    bestromt_auf: Duration::ZERO,
                    bestromt_ab: Duration::ZERO,
                    richtung,
                }],
                &self.namen,
            );
            self.verteiler.lesen()
        }
    }

    /// Zaehlt, was geschrieben wurde — die Zusage dieses Moduls ist eine
    /// Aussage ueber die Anzahl.
    #[derive(Default)]
    struct Schreibbuch(Vec<(i64, Gespeichert)>);

    impl Schreibbuch {
        fn schreiber(&mut self) -> impl FnMut(i64, Gespeichert) -> Result<(), ha_konfiguration::KonfigFehler> + '_ {
            |geraet_id, satz| {
                self.0.push((geraet_id, satz));
                Ok(())
            }
        }
    }

    /// **Die Kernzusage: ein Schreibvorgang je Prozent Fahrweg.**
    ///
    /// Nicht je Takt — das waeren tausend — und nicht nur an den Flanken. Der
    /// Schreibschritt **ist** die Ungenauigkeit, die ein Absturz kostet; was
    /// hier gezaehlt wird, ist also nicht Sparsamkeit, sondern die Zusage aus
    /// dem Modulkopf in Zahlen.
    #[test]
    fn eine_volle_fahrt_schreibt_je_prozent_einen_satz() {
        let mut zyklus = Zyklus::neu();
        let mut eintraege = beobachtet();
        let mut buch = Schreibbuch::default();

        // Zwanzig Sekunden von ganz oben nach ganz unten, im Abholtakt
        // beobachtet: tausend Durchgaenge, ein Promille je Durchgang.
        for promille in 0..=UNTEN {
            let stand = zyklus.melden(Some(promille), Some(Fahrtrichtung::Ab));
            durchgang(&stand, &mut eintraege, ABHOLTAKT, buch.schreiber());
        }
        assert_eq!(
            buch.0.len(),
            1 + usize::from(UNTEN / SCHREIBSCHRITT),
            "geschrieben wurde weder je Takt noch nur an der Flanke"
        );
        assert_eq!(
            buch.0[0].1,
            Gespeichert {
                position: Some(0),
                richtung: Some(Fahrtrichtung::Ab)
            },
            "der erste Satz traegt Richtung und Position von jetzt"
        );

        // Der Behang steht. Innerhalb der Beruhigung geschieht noch nichts.
        let bisher = buch.0.len();
        let stand = zyklus.melden(Some(UNTEN), None);
        durchgang(&stand, &mut eintraege, BERUHIGUNG / 2, buch.schreiber());
        assert_eq!(
            buch.0.len(),
            bisher,
            "vor der Beruhigung wurde schon geschrieben"
        );

        // Und danach genau einmal, gleich wie lange er noch steht.
        for _ in 0..100 {
            let stand = zyklus.melden(Some(UNTEN), None);
            durchgang(&stand, &mut eintraege, BERUHIGUNG, buch.schreiber());
        }
        assert_eq!(
            buch.0.len(),
            bisher + 1,
            "der Stillstand wurde mehrfach geschrieben"
        );
        assert_eq!(
            buch.0[bisher].1,
            Gespeichert {
                position: Some(UNTEN),
                richtung: None
            }
        );
    }

    /// **Ein halbes Prozent ist noch kein Satz.** Sonst kostete jede Fahrt
    /// tausend Schreibvorgaenge und der Zuschlag beim Start waere um kein
    /// Promille kleiner — er ist auf [`SCHREIBSCHRITT`] festgelegt, gleich wie
    /// oft dazwischen geschrieben wurde.
    #[test]
    fn ein_halbes_prozent_fahrweg_schreibt_noch_nicht() {
        let mut zyklus = Zyklus::neu();
        let mut eintraege = beobachtet();
        let mut buch = Schreibbuch::default();

        let stand = zyklus.melden(Some(500), Some(Fahrtrichtung::Ab));
        durchgang(&stand, &mut eintraege, ABHOLTAKT, buch.schreiber());
        assert_eq!(buch.0.len(), 1, "die Flanke fehlt");

        for promille in 501..500 + SCHREIBSCHRITT {
            let stand = zyklus.melden(Some(promille), Some(Fahrtrichtung::Ab));
            durchgang(&stand, &mut eintraege, ABHOLTAKT, buch.schreiber());
        }
        assert_eq!(buch.0.len(), 1, "unter einem Prozent wurde geschrieben");

        let stand = zyklus.melden(Some(500 + SCHREIBSCHRITT), Some(Fahrtrichtung::Ab));
        durchgang(&stand, &mut eintraege, ABHOLTAKT, buch.schreiber());
        assert_eq!(buch.0.len(), 2, "das volle Prozent wurde nicht geschrieben");
    }

    /// **Im Stillstand zaehlt dagegen jedes Promille.** Dieser Satz ist der
    /// einzige, der beim naechsten Start ohne Zuschlag gilt; ein verschlucktes
    /// Promille waere darin ein dauerhafter Fehler.
    #[test]
    fn der_stillstand_haelt_jedes_promille_fest() {
        let mut zyklus = Zyklus::neu();
        let mut eintraege = beobachtet();
        let mut buch = Schreibbuch::default();

        let stand = zyklus.melden(Some(500), None);
        durchgang(&stand, &mut eintraege, BERUHIGUNG, buch.schreiber());
        assert_eq!(buch.0.len(), 1);

        // Ein Promille weiter — ohne Fahrt, wie es die Schaetzung nach einer
        // Umkonfiguration melden kann.
        let stand = zyklus.melden(Some(501), None);
        durchgang(&stand, &mut eintraege, BERUHIGUNG, buch.schreiber());
        assert_eq!(buch.0.len(), 2, "das Promille wurde verschluckt");
        assert_eq!(buch.0[1].1.position, Some(501));
    }

    /// **Eine Tippserie kostet zwei Schreibvorgaenge, nicht zwanzig.**
    ///
    /// Der Fall am Wandtaster: kurze Fahrt, kurze Pause, wieder Fahrt. Die
    /// Richtung steht nach dem ersten Tipp schon, der Behang kommt in keinem
    /// Tipp ein volles Prozent weit, und die Beruhigung laeuft bei jedem neuen
    /// Tipp von vorn los.
    #[test]
    fn eine_tippfolge_schreibt_nicht_bei_jedem_tipp() {
        let mut zyklus = Zyklus::neu();
        let mut eintraege = beobachtet();
        let mut buch = Schreibbuch::default();

        let mut promille = 300;
        for _ in 0..10 {
            // Ein kurzer Druck ...
            for _ in 0..15 {
                let stand = zyklus.melden(Some(promille), Some(Fahrtrichtung::Ab));
                durchgang(&stand, &mut eintraege, ABHOLTAKT, buch.schreiber());
            }
            // ... und eine Pause, kuerzer als die Beruhigung.
            for _ in 0..15 {
                let stand = zyklus.melden(Some(promille), None);
                durchgang(&stand, &mut eintraege, ABHOLTAKT, buch.schreiber());
            }
            promille += 1;
        }
        assert_eq!(
            buch.0.len(),
            1,
            "jeder Tipp hat geschrieben statt nur der erste"
        );

        // Erst die Ruhe danach traegt den Stand ein.
        let stand = zyklus.melden(Some(promille), None);
        durchgang(&stand, &mut eintraege, BERUHIGUNG, buch.schreiber());
        assert_eq!(buch.0.len(), 2);
        assert_eq!(buch.0[1].1.richtung, None);
    }

    /// Die Richtung geht **sofort** raus, ohne Beruhigung. Stirbt der Prozess
    /// mitten in der Fahrt, muss der gespeicherte Satz sagen, wohin es ging —
    /// sonst gibt es keine Seite, auf die zugeschlagen werden koennte.
    #[test]
    fn die_richtung_wartet_auf_nichts() {
        let mut zyklus = Zyklus::neu();
        let mut eintraege = beobachtet();
        let mut buch = Schreibbuch::default();

        let stand = zyklus.melden(Some(500), Some(Fahrtrichtung::Auf));
        durchgang(&stand, &mut eintraege, ABHOLTAKT, buch.schreiber());

        assert_eq!(buch.0.len(), 1);
        assert_eq!(buch.0[0].1.richtung, Some(Fahrtrichtung::Auf));
    }

    /// Und ein **Richtungswechsel** ebenso, auch wenn sich die Position dabei
    /// nicht um ein Prozent geaendert hat: der Zuschlag geht sonst auf die
    /// falsche Seite.
    #[test]
    fn ein_richtungswechsel_wird_sofort_festgehalten() {
        let mut zyklus = Zyklus::neu();
        let mut eintraege = beobachtet();
        let mut buch = Schreibbuch::default();

        let stand = zyklus.melden(Some(500), Some(Fahrtrichtung::Ab));
        durchgang(&stand, &mut eintraege, ABHOLTAKT, buch.schreiber());
        let stand = zyklus.melden(Some(502), Some(Fahrtrichtung::Auf));
        durchgang(&stand, &mut eintraege, ABHOLTAKT, buch.schreiber());

        assert_eq!(buch.0.len(), 2, "der Wechsel wurde nicht festgehalten");
        assert_eq!(buch.0[1].1.richtung, Some(Fahrtrichtung::Auf));
    }

    /// Wird die Position unbekannt, ohne dass gefahren wurde — nach einer
    /// Busstoerung —, ist auch das eine Aenderung und wird festgehalten. Sonst
    /// stuende in der Datenbank weiter eine Zahl, die niemand mehr verantwortet.
    #[test]
    fn eine_verlorene_position_wird_auch_festgehalten() {
        let mut zyklus = Zyklus::neu();
        let mut eintraege = beobachtet();
        let mut buch = Schreibbuch::default();

        let stand = zyklus.melden(Some(500), None);
        durchgang(&stand, &mut eintraege, BERUHIGUNG, buch.schreiber());
        assert_eq!(buch.0.len(), 1);

        let stand = zyklus.melden(None, None);
        durchgang(&stand, &mut eintraege, BERUHIGUNG, buch.schreiber());
        assert_eq!(buch.0.len(), 2);
        assert_eq!(buch.0[1].1.position, None);
    }

    #[test]
    fn die_beruhigung_liegt_ueber_einer_tippfolge() {
        // Laenger als die Pause zwischen zwei Tippern und kurz genug, dass ein
        // Stromausfall kurz nach dem Halt die Position noch mitnimmt.
        assert!(BERUHIGUNG >= Duration::from_secs(1));
        assert!(BERUHIGUNG <= Duration::from_secs(5));
    }
}
