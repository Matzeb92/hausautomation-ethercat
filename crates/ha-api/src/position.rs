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
//! # Warum an den Flanken gespeichert wird und nicht im Takt
//!
//! **Die Handkurbel ist nicht der einzige Grund fuer Ungueltigkeit.** Stirbt
//! der Prozess waehrend einer Fahrt, weiss niemand, wie weit der Behang noch
//! gekommen ist. Gespeichert wird deshalb die Position **samt der Angabe, ob
//! gerade gefahren wurde**, und beim Start gilt sie nur, wenn der Antrieb
//! zuletzt stillstand.
//!
//! Daraus folgt zwingend, wie oft geschrieben wird: **gar nicht periodisch.**
//! Wuerde waehrend der Fahrt alle paar Sekunden geschrieben, truege jeder
//! dieser Saetze die Fahrtmarke und wuerde beim naechsten Start verworfen —
//! Schreiben waehrend der Fahrt ist nicht zu teuer, sondern wirkungslos. Es
//! bleiben genau zwei Augenblicke, in denen ein Schreibvorgang etwas aendert:
//!
//! - **Stillstand → Fahrt:** sofort die Fahrtmarke setzen. Ab jetzt ist der
//!   gespeicherte Wert ueberholt, und stirbt der Prozess, sagt der Satz das.
//! - **Fahrt → Stillstand,** nach [`BERUHIGUNG`]: Position und „steht".
//!
//! Im Alltag sind das zwei Schreibvorgaenge je Fahrt. Ein Rollladen faehrt
//! zwei- bis viermal am Tag; zehn Rollladen bleiben unter hundert
//! Schreibvorgaengen taeglich.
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
//! # Warum das hier laeuft und nicht im Zyklus
//!
//! Gespeichert wird in der Datenbank, also in der Bedien-Welt. Der Zyklus
//! fasst sie nicht an — er darf auf nichts warten, was ein Dateisystem
//! beruehrt. Diese Aufgabe liest den Stand ueber den Verteiler (wartefrei,
//! ohne Sperre) und schreibt in ihrer eigenen Welt.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use ha_kern::datenpunkt::DatenpunktId;
use ha_kern::fahrstrecke::Promille;
use ha_kern::verteilung::Zustandsschnappschuss;

use crate::{sperren, Bedienwelt, ABHOLTAKT};

/// Wie lange ein Antrieb stillstehen muss, bevor seine Position gespeichert
/// wird.
///
/// # Wogegen das steht
///
/// Gegen getastete Bedienung. Wer am Wandtaster tippt, erzeugt eine Folge
/// kurzer Fahrten; ohne diese Frist schriebe jeder Tipp zweimal. Mit ihr
/// kostet eine ganze Tippserie einen Schreibvorgang am Anfang und einen am
/// Ende — denn die Fahrtmarke wird nur gesetzt, wenn sie noch nicht steht, und
/// der zweite Tipp findet sie bereits vor.
///
/// # Was sie kostet
///
/// Stirbt der Prozess innerhalb dieser Frist nach einem Halt, steht noch die
/// Fahrtmarke in der Datenbank und die Position gilt beim Start als unbekannt.
/// Das ist die sichere Seite des Fehlers: der Bediener faehrt einmal in die
/// Endlage und hat sie wieder. Umgekehrt waere es eine Position, die falsch
/// ist und richtig aussieht.
const BERUHIGUNG: Duration = Duration::from_secs(2);

/// Was zu einem Antrieb zuletzt in der Datenbank steht.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Gespeichert {
    position: Option<Promille>,
    fuhr: bool,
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
                    eprintln!("Antriebspositionen: Zuordnung nicht lesbar: {fehler}");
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
                satz.fuhr,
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

        let faellig = if antrieb.faehrt {
            eintrag.steht_seit = None;
            // **Sofort**, ohne Frist: ab jetzt ist der gespeicherte Wert
            // ueberholt, und stirbt der Prozess, muss der Satz das sagen.
            // Die Position bleibt dabei stehen, wie sie ist — sie gilt
            // ohnehin nicht mehr.
            Some(Gespeichert {
                position: eintrag.geschrieben.and_then(|satz| satz.position),
                fuhr: true,
            })
        } else {
            let steht_seit = eintrag.steht_seit.unwrap_or(Duration::ZERO) + spanne;
            eintrag.steht_seit = Some(steht_seit);
            (steht_seit >= BERUHIGUNG).then_some(Gespeichert {
                position: antrieb.position,
                fuhr: false,
            })
        };

        // Nur bei echter Aenderung. In einem stillen Haus geschieht hier gar
        // nichts, und eine Tippserie kostet zwei Schreibvorgaenge statt
        // zwanzig.
        let Some(satz) = faellig.filter(|satz| eintrag.geschrieben != Some(*satz)) else {
            continue;
        };

        match schreiben(eintrag.geraet_id, satz) {
            Ok(()) => eintrag.geschrieben = Some(satz),
            // Nicht gemerkt: beim naechsten Durchgang wird es wieder versucht.
            Err(fehler) => {
                eprintln!("Antriebsposition von {auf} nicht speicherbar: {fehler}");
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

        fn melden(&mut self, position: Option<Promille>, faehrt: bool) -> Arc<Zustandsschnappschuss> {
            self.veroeffentlicher.veroeffentlichen(
                &mut self.abbild,
                &[Antriebsstand {
                    position,
                    ziel: None,
                    bestromt_auf: Duration::ZERO,
                    bestromt_ab: Duration::ZERO,
                    faehrt,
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

    /// **Die Kernzusage: zwei Schreibvorgaenge je Fahrt.**
    ///
    /// Einer beim Anfahren — ab da ist der gespeicherte Wert ueberholt — und
    /// einer, wenn der Antrieb zur Ruhe gekommen ist. Waehrend der Fahrt wird
    /// nicht geschrieben: jeder Satz truege die Fahrtmarke und wuerde beim
    /// naechsten Start ohnehin verworfen.
    #[test]
    fn eine_fahrt_kostet_zwei_schreibvorgaenge() {
        let mut zyklus = Zyklus::neu();
        let mut eintraege = beobachtet();
        let mut buch = Schreibbuch::default();

        // Zwanzig Sekunden Fahrt, im Abholtakt beobachtet — tausend
        // Durchgaenge.
        for takt in 0..1_000 {
            let stand = zyklus.melden(None, true);
            durchgang(&stand, &mut eintraege, ABHOLTAKT, buch.schreiber());
            assert_eq!(buch.0.len(), 1, "im Takt {takt} wurde erneut geschrieben");
        }
        assert!(buch.0[0].1.fuhr, "die Fahrtmarke fehlt");

        // Der Behang steht. Innerhalb der Beruhigung geschieht noch nichts.
        let stand = zyklus.melden(Some(750), false);
        durchgang(&stand, &mut eintraege, BERUHIGUNG / 2, buch.schreiber());
        assert_eq!(buch.0.len(), 1, "vor der Beruhigung wurde schon geschrieben");

        // Und danach genau einmal, gleich wie lange er noch steht.
        for _ in 0..100 {
            let stand = zyklus.melden(Some(750), false);
            durchgang(&stand, &mut eintraege, BERUHIGUNG, buch.schreiber());
        }
        assert_eq!(buch.0.len(), 2, "der Stillstand wurde mehrfach geschrieben");
        assert_eq!(
            buch.0[1].1,
            Gespeichert {
                position: Some(750),
                fuhr: false
            }
        );
    }

    /// **Eine Tippserie kostet zwei Schreibvorgaenge, nicht zwanzig.**
    ///
    /// Der Fall am Wandtaster: kurze Fahrt, kurze Pause, wieder Fahrt. Die
    /// Fahrtmarke steht nach dem ersten Tipp schon, und die Beruhigung laeuft
    /// bei jedem neuen Tipp von vorn los.
    #[test]
    fn eine_tippfolge_schreibt_nicht_bei_jedem_tipp() {
        let mut zyklus = Zyklus::neu();
        let mut eintraege = beobachtet();
        let mut buch = Schreibbuch::default();

        for _ in 0..10 {
            // Ein kurzer Druck ...
            for _ in 0..15 {
                let stand = zyklus.melden(None, true);
                durchgang(&stand, &mut eintraege, ABHOLTAKT, buch.schreiber());
            }
            // ... und eine Pause, kuerzer als die Beruhigung.
            for _ in 0..15 {
                let stand = zyklus.melden(None, false);
                durchgang(&stand, &mut eintraege, ABHOLTAKT, buch.schreiber());
            }
        }
        assert_eq!(
            buch.0.len(),
            1,
            "jeder Tipp hat geschrieben statt nur der erste"
        );

        // Erst die Ruhe danach traegt den Stand ein.
        let stand = zyklus.melden(Some(300), false);
        durchgang(&stand, &mut eintraege, BERUHIGUNG, buch.schreiber());
        assert_eq!(buch.0.len(), 2);
        assert!(!buch.0[1].1.fuhr);
    }

    /// Die Fahrtmarke geht **sofort** raus, ohne Beruhigung. Stirbt der
    /// Prozess mitten in der Fahrt, muss der gespeicherte Satz das sagen —
    /// eine Frist waere hier ein Fenster, in dem er eine Position behauptet,
    /// die gerade wandert.
    #[test]
    fn die_fahrtmarke_wartet_auf_nichts() {
        let mut zyklus = Zyklus::neu();
        let mut eintraege = beobachtet();
        let mut buch = Schreibbuch::default();

        let stand = zyklus.melden(Some(500), true);
        durchgang(&stand, &mut eintraege, ABHOLTAKT, buch.schreiber());

        assert_eq!(buch.0.len(), 1);
        assert!(buch.0[0].1.fuhr);
    }

    /// Wird die Position unbekannt, ohne dass gefahren wurde — nach einer
    /// Busstoerung —, ist auch das eine Aenderung und wird festgehalten. Sonst
    /// stuende in der Datenbank weiter eine Zahl, die niemand mehr verantwortet.
    #[test]
    fn eine_verlorene_position_wird_auch_festgehalten() {
        let mut zyklus = Zyklus::neu();
        let mut eintraege = beobachtet();
        let mut buch = Schreibbuch::default();

        let stand = zyklus.melden(Some(500), false);
        durchgang(&stand, &mut eintraege, BERUHIGUNG, buch.schreiber());
        assert_eq!(buch.0.len(), 1);

        let stand = zyklus.melden(None, false);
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
