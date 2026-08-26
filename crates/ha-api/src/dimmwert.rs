//! Was ein dimmbares Licht zuletzt geleuchtet hat.
//!
//! # Wofuer
//!
//! Damit „an" den zuletzt eingestellten Wert wiederherstellt und nicht auf
//! volle Helligkeit springt. Wer gestern auf 30 % gedimmt hat, will beim
//! Einschalten nicht geblendet werden.
//!
//! # Warum ein Beobachter und kein Schreiben am Befehlsweg
//!
//! Weil es sonst mehrere Stellen waeren. Ein Wert kommt vom Panel, aus einer
//! Szene, aus einem Zeitplan, aus einer Gruppe und aus einem Zentralbefehl;
//! jede dieser Stellen muesste mitschreiben, und die vergessene waere ein
//! Licht, das nach dem Ausschalten seine Helligkeit verliert. Beobachtet wird
//! stattdessen das **Ergebnis** — der Istwert, den die Klemme zurueckmeldet —,
//! und das ist ohnehin die ehrlichere Auskunft: gemerkt wird, was wirklich am
//! Draht stand, nicht was jemand befohlen hat.
//!
//! Dieselbe Bauart wie [`crate::position`], und aus demselben Grund am selben
//! Ort: **der Zyklus fasst die Datenbank nicht an.** Der Beobachter lebt in
//! der Bedien-Welt, liest den Stand ueber den Verteiler und schreibt in seiner
//! eigenen Welt.
//!
//! # Warum die Null nicht gemerkt wird
//!
//! Weil sie kein erinnerter Stand ist, sondern das Gegenteil davon. Wer
//! ausschaltet, laesst die alte Zeile stehen — genau sie ist es, die das
//! naechste „an" wiederfindet.

use std::collections::BTreeMap;
use std::sync::Arc;

use ha_geraete::{Geraeteart, Rolle};
use ha_kern::datenpunkt::{DatenpunktId, Wert};
use tracing::warn;

use crate::{sperren, Bedienwelt, ABHOLTAKT};

/// Beobachtet die dimmbaren Lichter und haelt ihre Helligkeit fest.
///
/// Laeuft, solange der Webserver laeuft.
pub async fn merken(welt: Arc<Bedienwelt>) {
    let mut takt = tokio::time::interval(ABHOLTAKT);
    takt.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    // Datenpunkt auf Geraetenummer, fuer jedes stellbare Geraet. Neu gebaut,
    // wenn sich an der Konfiguration etwas geaendert hat — ein frisch
    // angelegter Dimmer soll nicht bis zum naechsten Neustart durchfallen.
    let mut beobachtet: BTreeMap<DatenpunktId, i64> = BTreeMap::new();
    let mut geschrieben: BTreeMap<i64, i32> = BTreeMap::new();
    let mut zaehler = None;

    loop {
        takt.tick().await;

        let jetziger_zaehler = welt.konfigurationszaehler();
        if zaehler != Some(jetziger_zaehler) {
            match zuordnung_bauen(&welt) {
                Ok(neu) => beobachtet = neu,
                // Die Datenbank antwortet nicht. Eine ungemerkte Helligkeit ist
                // der kleinere Schaden — beim naechsten Durchgang wieder.
                Err(fehler) => {
                    warn!(grund = %fehler, "Dimmwerte: Geräte nicht lesbar");
                    continue;
                }
            }
            // Was wir zuletzt geschrieben haben, gilt weiter: die Zeile in der
            // Datenbank steht ja noch. Wir raeumen nur die Geraete fort, die
            // es nicht mehr gibt.
            geschrieben.retain(|id, _| beobachtet.values().any(|geraet| geraet == id));
            zaehler = Some(jetziger_zaehler);
        }
        if beobachtet.is_empty() {
            continue;
        }

        let stand = welt.verteiler.lesen();
        durchgang(&stand, &beobachtet, &mut geschrieben, |geraet_id, wert| {
            sperren(&welt.konfiguration).dimmwert_sichern(geraet_id, wert, crate::jetzt())
        });
    }
}

/// Ein Durchgang: vergleichen und, wo noetig, schreiben.
///
/// Getrennt von der Schleife und von der Datenbank, damit die Regel ohne Uhr,
/// ohne Server und ohne Datei pruefbar ist — dieselbe Aufteilung wie in
/// [`crate::position`].
fn durchgang(
    stand: &ha_kern::verteilung::Zustandsschnappschuss,
    beobachtet: &BTreeMap<DatenpunktId, i64>,
    geschrieben: &mut BTreeMap<i64, i32>,
    mut schreiben: impl FnMut(i64, i32) -> Result<(), ha_konfiguration::KonfigFehler>,
) {
    for (datenpunkt, geraet_id) in beobachtet {
        // Nur ein Analogwert ueber null, und nur, wenn er sich seit dem
        // letzten Schreiben geaendert hat. In einem ruhigen Haus kostet dieser
        // Durchgang damit einen Vergleich je Dimmer.
        let Some(Wert::Analog(wert)) = stand.lesen(datenpunkt) else {
            continue;
        };
        let tausendstel = wert.tausendstel();
        if tausendstel <= 0 || geschrieben.get(geraet_id) == Some(&tausendstel) {
            continue;
        }

        match schreiben(*geraet_id, tausendstel) {
            Ok(()) => {
                geschrieben.insert(*geraet_id, tausendstel);
            }
            Err(fehler) => {
                warn!(geraet = geraet_id, grund = %fehler, "Dimmwert nicht speicherbar")
            }
        }
    }
}

/// Welcher Datenpunkt zu welchem stellbaren Geraet gehoert.
fn zuordnung_bauen(
    welt: &Bedienwelt,
) -> Result<BTreeMap<DatenpunktId, i64>, ha_konfiguration::KonfigFehler> {
    let zeilen = sperren(&welt.konfiguration).geraete()?;
    Ok(zeilen
        .into_iter()
        .filter(|zeile| Geraeteart::aus_text(&zeile.art).is_ok_and(|art| art.stellbar()))
        .filter_map(|zeile| {
            let name = zeile.rollen.get(Rolle::Stellwert.als_text())?;
            Some((DatenpunktId::neu(name.as_str()), zeile.id))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    use ha_kern::datenpunkt::Tausendstel;
    use ha_kern::verteilung::{verteilung_starten, Zustandsschnappschuss};
    use ha_kern::zustandsabbild::{kern_starten, Zustandsabbild};

    const DIMMER: &str = "dimmer.wohnen";
    const GERAET: i64 = 7;

    fn beobachtet() -> BTreeMap<DatenpunktId, i64> {
        BTreeMap::from([(DatenpunktId::neu(DIMMER), GERAET)])
    }

    /// Legt einen Stand hin, wie der Zyklus es nach einem Takt taete.
    struct Zyklus {
        abbild: Zustandsabbild,
        recht: ha_kern::zustandsabbild::Schreibrecht,
        veroeffentlicher: ha_kern::verteilung::Veroeffentlicher,
        verteiler: Arc<ha_kern::verteilung::Zustandsverteiler>,
    }

    impl Zyklus {
        fn neu() -> Self {
            let (abbild, recht) = kern_starten();
            let (verteiler, veroeffentlicher) = verteilung_starten();
            Self {
                abbild,
                recht,
                veroeffentlicher,
                verteiler,
            }
        }

        fn melden(&mut self, wert: Wert) -> Arc<Zustandsschnappschuss> {
            self.abbild
                .schreiben(&mut self.recht, &DatenpunktId::neu(DIMMER), wert);
            self.veroeffentlicher
                .veroeffentlichen(&mut self.abbild, &[], &Arc::new(Vec::new()));
            self.verteiler.lesen()
        }
    }

    /// Sammelt, was geschrieben worden waere.
    fn buch() -> (Vec<(i64, i32)>, BTreeMap<i64, i32>) {
        (Vec::new(), BTreeMap::new())
    }

    fn analog(tausendstel: i32) -> Wert {
        Wert::Analog(Tausendstel::neu(tausendstel))
    }

    #[test]
    fn ein_neuer_wert_wird_gemerkt() {
        let mut zyklus = Zyklus::neu();
        let (mut geschriebenes, mut geschrieben) = buch();
        let stand = zyklus.melden(analog(30_000));

        durchgang(&stand, &beobachtet(), &mut geschrieben, |id, wert| {
            geschriebenes.push((id, wert));
            Ok(())
        });

        assert_eq!(geschriebenes, vec![(GERAET, 30_000)]);
    }

    /// **Der Grund fuer den Merker.** Der Zyklus meldet denselben Wert in jedem
    /// Takt; ohne diesen Vergleich schriebe der Beobachter fuenfzigmal je
    /// Sekunde dieselbe Zeile.
    #[test]
    fn derselbe_wert_wird_nicht_zweimal_geschrieben() {
        let mut zyklus = Zyklus::neu();
        let (mut geschriebenes, mut geschrieben) = buch();

        for _ in 0..3 {
            let stand = zyklus.melden(analog(30_000));
            durchgang(&stand, &beobachtet(), &mut geschrieben, |id, wert| {
                geschriebenes.push((id, wert));
                Ok(())
            });
        }

        assert_eq!(geschriebenes, vec![(GERAET, 30_000)]);
    }

    /// **Aus ist kein erinnerter Stand.** Wer ausschaltet, laesst die alte
    /// Zeile stehen — genau sie findet das naechste „an" wieder.
    #[test]
    fn die_null_ueberschreibt_die_erinnerung_nicht() {
        let mut zyklus = Zyklus::neu();
        let (mut geschriebenes, mut geschrieben) = buch();

        let stand = zyklus.melden(analog(30_000));
        durchgang(&stand, &beobachtet(), &mut geschrieben, |id, wert| {
            geschriebenes.push((id, wert));
            Ok(())
        });
        let stand = zyklus.melden(analog(0));
        durchgang(&stand, &beobachtet(), &mut geschrieben, |id, wert| {
            geschriebenes.push((id, wert));
            Ok(())
        });

        assert_eq!(geschriebenes, vec![(GERAET, 30_000)]);
    }

    /// Ohne Meldung gibt es nichts zu merken — und ein digitaler Wert an
    /// diesem Datenpunkt ist keine Helligkeit.
    #[test]
    fn ohne_analogwert_geschieht_nichts() {
        let mut zyklus = Zyklus::neu();
        let (mut geschriebenes, mut geschrieben) = buch();

        let stand = zyklus.melden(Wert::Digital(true));
        durchgang(&stand, &beobachtet(), &mut geschrieben, |id, wert| {
            geschriebenes.push((id, wert));
            Ok(())
        });

        assert!(geschriebenes.is_empty());
    }

    /// Schlaegt das Schreiben fehl, bleibt der Merker leer — der naechste
    /// Durchgang versucht es wieder. Sonst waere eine Helligkeit fuer immer
    /// verloren, weil die Datenbank einmal belegt war.
    #[test]
    fn ein_fehlgeschlagenes_schreiben_wird_wiederholt() {
        let mut zyklus = Zyklus::neu();
        let mut versuche = 0;
        let mut geschrieben = BTreeMap::new();

        for _ in 0..2 {
            let stand = zyklus.melden(analog(30_000));
            durchgang(&stand, &beobachtet(), &mut geschrieben, |_, _| {
                versuche += 1;
                Err(ha_konfiguration::KonfigFehler::GeraetUnbekannt(GERAET))
            });
        }

        assert_eq!(versuche, 2);
    }
}
