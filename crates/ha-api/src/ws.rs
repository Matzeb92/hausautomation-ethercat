//! WebSocket: Zustandsaenderungen an alle verbundenen Clients.
//!
//! # Wie die Aenderungen entstehen
//!
//! Der Buszyklus ruft niemanden. Er legt seinen Stand im
//! `Zustandsverteiler` hin und geht weiter. Hier holt eine Aufgabe ihn im
//! festen Abholtakt ab, **vergleicht ihn mit dem zuletzt gesendeten** und
//! schickt den Unterschied an alle Clients.
//!
//! Der Vergleich steht damit in der Bedien-Welt und nicht im Takt. Das ist der
//! Kern des Zuschnitts: der Zyklus weiss nicht, wie viele Browser
//! angeschlossen sind, ob einer langsam ist und ob ueberhaupt einer zusieht.
//!
//! Ausgelassene Zwischenstaende sind unschaedlich. Wird zwischen zwei
//! Abholungen zweimal geschaltet, sieht der Browser den Netto-Unterschied — nie
//! einen falschen Zustand. Fuer eine Zustandsanzeige ist das genau richtig.
//!
//! # Wenn ein Client nicht hinterherkommt
//!
//! Jeder Client haengt an einer begrenzten Warteschlange. Laeuft sie ueber,
//! wird ihm ein neues Vollbild geschickt, statt ihn mit luechenhaften
//! Aenderungen weiterlaufen zu lassen. Reicht auch das nicht, wird er getrennt
//! und holt sich beim Neuverbinden ein Vollbild. Den Buszyklus erreicht davon
//! nichts: zwischen ihm und dieser Warteschlange steht der Verteiler.

use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::Response;
use serde_json::{json, Value};
use tokio::sync::broadcast::error::RecvError;

use ha_kern::quelle::Busstand;
use ha_kern::verteilung::Zustandsschnappschuss;
use tracing::{info, warn};

use crate::rest::wert_als_json;
use crate::{Bedienwelt, ABHOLTAKT};

/// Holt im festen Takt beim Verteiler ab und sendet Unterschiede.
///
/// Laeuft, solange der Webserver laeuft.
pub async fn verteilen(welt: Arc<Bedienwelt>) {
    let mut letzter = welt.verteiler.lesen();
    let mut letzter_busstand = welt.aufsicht.stand();
    // Was beim Start schon im Buch stand, ist nicht neu. Ohne diesen Anfangs-
    // wert bekaeme jeder Browser beim Verbinden die letzte Ablehnung noch
    // einmal — auch die von gestern Abend.
    let mut letzte_ablehnung = welt
        .ablehnungen
        .juengste()
        .map_or(0, |ablehnung| ablehnung.stand);
    let mut letzter_zeitplanstand = 0u64;
    let mut takt = tokio::time::interval(ABHOLTAKT);
    takt.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        takt.tick().await;

        // Der Buszustand faehrt auf demselben Weg mit wie die Werte: er
        // aendert sich selten, muss aber sofort am Panel stehen. Ihn erfragen
        // zu lassen hiesse, dass die Seite waehrend einer Stoerung pollt —
        // ausgerechnet dann.
        let busstand = welt.aufsicht.stand();
        if busstand != letzter_busstand {
            busstand_protokollieren(&letzter_busstand, &busstand);
            letzter_busstand = busstand.clone();
            let _ = welt.live.send(
                json!({
                    "art": "bus",
                    "bus": crate::rest::busstand_als_json(&busstand),
                })
                .to_string(),
            );
        }

        // Ein abgelehnter Befehl. Der Zaehler sagte bisher nur, **dass** einer
        // abgelehnt wurde; hier faehrt der Grund mit und landet im
        // Meldungsstapel der Oberflaeche.
        //
        // Ueber denselben Weg wie alles andere und nicht ueber eine Antwort auf
        // die urspruengliche Anfrage: die ist laengst mit „angenommen"
        // beantwortet, denn zwischen dem Absetzen und dem Takt, der ablehnt,
        // liegt die Befehlsqueue. Und **alle** Browser sollen es sehen: wer am
        // Panel steht, hat unter Umstaenden ein anderes Geraet in der Hand.
        if let Some(ablehnung) = welt.ablehnungen.juengste() {
            if ablehnung.stand > letzte_ablehnung {
                // Wie viele seit dem letzten Blick — die Luecke in der Nummer.
                // Bei einer Bedienung im Sekundentakt ist das immer eins; wer
                // eine Sicherheitsregel automatisiert anrennt, sieht es hier.
                let uebersprungen = ablehnung.stand - letzte_ablehnung - 1;
                letzte_ablehnung = ablehnung.stand;
                // Ins Journal, nicht nur in den Meldungsstapel: der wird
                // weggeklickt, das Journal bleibt. Eine Sicherheitsregel, die
                // im Alltag greift, muss auch dann noch nachvollziehbar sein,
                // wenn niemand mehr weiß, was er damals gedrückt hat.
                warn!(
                    stand = ablehnung.stand,
                    grund = ablehnung.grund,
                    datenpunkt = %ablehnung.datenpunkt,
                    uebersprungen,
                    "Befehl abgelehnt"
                );
                let _ = welt.live.send(
                    json!({
                        "art": "ablehnung",
                        "stand": ablehnung.stand,
                        "grund": ablehnung.grund,
                        "datenpunkt": ablehnung.datenpunkt,
                        "uebersprungen": uebersprungen,
                    })
                    .to_string(),
                );
            }
        }

        // Die Zeitplaene faehrt derselbe Weg wie der Buszustand: sie aendern
        // sich selten, muessen aber ohne Nachfrage am Panel stehen. Der
        // Taktgeber legt sie hin, hier wird nur der Zaehlstand verglichen — in
        // einem ruhigen Haus kostet das einen Zahlenvergleich.
        let (zeitplanstand, zeitplaene) = welt.zeitplantafel.lesen();
        if zeitplanstand != letzter_zeitplanstand {
            letzter_zeitplanstand = zeitplanstand;
            if let Some(zeitplaene) = zeitplaene {
                let _ = welt.live.send(
                    json!({
                        "art": "zeitplaene",
                        "sicht": &*zeitplaene,
                    })
                    .to_string(),
                );
            }
        }

        let jetzt = welt.verteiler.lesen();
        // Der Stand steigt mit jeder Veroeffentlichung, und veroeffentlicht
        // wird nur bei echter Aenderung. In einem stillen Haus passiert hier
        // also nichts als dieser Vergleich.
        if jetzt.stand() == letzter.stand() {
            continue;
        }

        let aenderungen = jetzt.unterschied_zu(&letzter);
        let antriebe = antriebe_als_json(&jetzt);
        let antriebe_gleich = antriebe == antriebe_als_json(&letzter);
        letzter = jetzt;
        // Waehrend einer Fahrt aendert sich kein Wert — der Ausgang steht
        // durchgehend an —, aber die Position wandert. Ohne diesen zweiten
        // Grund bliebe die Anzeige die ganze Fahrt ueber stehen und spraenge
        // erst am Ende.
        if aenderungen.is_empty() && antriebe_gleich {
            continue;
        }

        let werte: serde_json::Map<String, Value> = aenderungen
            .into_iter()
            .map(|(id, wert)| (id.text().to_owned(), wert_als_json(wert)))
            .collect();

        // Kein Empfaenger ist kein Fehler: dann sieht gerade niemand zu.
        let _ = welt.live.send(
            json!({
                "art": "aenderung",
                "stand": letzter.stand(),
                "werte": werte,
                "antriebe": antriebe,
            })
            .to_string(),
        );
    }
}

/// Schreibt ins Journal, was sich am Bus geändert hat.
///
/// # Warum das hier steht und nicht im Zyklus
///
/// Der Buszyklus loggt nicht — er kann es nicht einmal, `ha-laufzeit` führt
/// `tracing` gar nicht erst in seiner Werkbank. Er reicht seine Beobachtung
/// über die [`Busaufsicht`](ha_kern::quelle::Busaufsicht) heraus, und hier, im
/// Abholtakt der Bedien-Welt, wird eine Zeile daraus.
///
/// # Warum nicht jede Änderung eine Zeile ist
///
/// Ein `Busstand` ändert sich bei jedem einzelnen verlorenen Rahmen: die
/// Zähler steigen. Aus jeder dieser Änderungen eine Zeile zu machen, hieße
/// bei einer wackligen Leitung, das Journal mit Zählständen zu fluten — und
/// genau darin ginge die eine Zeile unter, auf die es ankommt.
///
/// Gemeldet werden deshalb nur die **Übergänge**: der Bus fällt aus, der Bus
/// ist zurück, und die erste Klemme, die nicht zur Konfiguration passt. Die
/// Zählstände selbst stehen in der Diagnoseansicht, wo sie hingehören.
///
/// Die Entscheidung, **ob** etwas zu melden ist, trifft
/// [`buswechsel_deuten`] — dort und nicht hier, damit sie sich prüfen lässt,
/// ohne einen Empfänger aufzustellen und seine Ausgabe zu lesen.
fn busstand_protokollieren(vorher: &Busstand, jetzt: &Busstand) {
    match buswechsel_deuten(vorher, jetzt) {
        Some(Buswechsel::Gestoert) => warn!(
            grund = jetzt.letzter_grund.as_ref().map(|grund| grund.to_string()),
            fehlschlaege_gesamt = jetzt.fehlschlaege_gesamt,
            "Bus gestört — die Ausgänge fallen über den Klemmen-Watchdog ab"
        ),
        Some(Buswechsel::Zurueck) => info!(versuche = vorher.versuche, "Bus wieder da"),
        Some(Buswechsel::VersuchGescheitert) => tracing::debug!(
            versuch = jetzt.versuche,
            grund = jetzt.letzter_grund.as_ref().map(|grund| grund.to_string()),
            "Bus nicht zurückgeholt"
        ),
        None => {}
    }

    if erster_zuordnungsfehler(vorher, jetzt) {
        warn!(
            grund = jetzt
                .erster_zuordnungsfehler
                .as_ref()
                .map(|grund| grund.to_string()),
            "Schreibversuch auf einen Kanal, den die Quelle nicht kennt — die Konfiguration \
             passt nicht zu dem, was am Bus hängt"
        );
    }
}

/// Was an einem Busstand-Wechsel meldenswert ist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Buswechsel {
    /// Der Bus ist ausgefallen. Im ganzen Haus fallen gleich die Ausgänge ab.
    Gestoert,
    /// Der Bus ist zurück.
    Zurueck,
    /// Ein weiterer Wiederherstellungsversuch ist misslungen.
    ///
    /// Landet auf `debug`, nicht auf `warn`: die Leiter versucht es bei einem
    /// Schaltschrank, an dem jemand über Stunden arbeitet, immer wieder, ohne
    /// je etwas Neues zu sagen. Die Störung selbst steht schon in einer
    /// eigenen Zeile darüber.
    VersuchGescheitert,
}

/// Deutet den Unterschied zweier Buszustände. `None` heißt: nichts, was ins
/// Journal gehört — die Zähler sind gestiegen, mehr nicht.
fn buswechsel_deuten(vorher: &Busstand, jetzt: &Busstand) -> Option<Buswechsel> {
    match (vorher.gestoert, jetzt.gestoert) {
        (false, true) => Some(Buswechsel::Gestoert),
        (true, false) => Some(Buswechsel::Zurueck),
        (true, true) if jetzt.versuche > vorher.versuche => Some(Buswechsel::VersuchGescheitert),
        _ => None,
    }
}

/// Ist gerade der **erste** Zuordnungsfehler aufgetreten?
///
/// **Kein Bus-, ein Zuordnungsfehler:** die Konfiguration nennt einen Kanal,
/// den die Quelle nicht kennt. Der Takt überspringt ihn stillschweigend, und
/// ohne diese Meldung bliebe es dabei — ein Schalter, der nichts tut, ohne
/// dass irgendwo etwas stünde.
///
/// Nur beim ersten Mal: danach steht der Zählstand in der Diagnose, und jede
/// weitere Zeile wäre dieselbe Aussage noch einmal.
fn erster_zuordnungsfehler(vorher: &Busstand, jetzt: &Busstand) -> bool {
    vorher.zuordnungsfehler == 0 && jetzt.zuordnungsfehler > 0
}

pub async fn verbinden(
    aufstieg: WebSocketUpgrade,
    State(welt): State<Arc<Bedienwelt>>,
) -> Response {
    aufstieg.on_upgrade(move |verbindung| bedienen(verbindung, welt))
}

async fn bedienen(mut verbindung: WebSocket, welt: Arc<Bedienwelt>) {
    // Erst anmelden, dann das Vollbild holen: andersherum koennte zwischen
    // beidem eine Aenderung durchrutschen und der Client bliebe auf einem
    // veralteten Wert stehen. So bekommt er sie hoechstens doppelt, und
    // derselbe Wert zweimal schadet nicht.
    let mut zuhoerer = welt.live.subscribe();
    let stand = welt.verteiler.lesen();
    let busstand = welt.aufsicht.stand();

    if verbindung
        .send(Message::Text(vollbild(&stand, &busstand).into()))
        .await
        .is_err()
    {
        return;
    }

    loop {
        tokio::select! {
            nachricht = zuhoerer.recv() => match nachricht {
                Ok(text) => {
                    if verbindung.send(Message::Text(text.into())).await.is_err() {
                        return;
                    }
                }
                // Der Client haengt zu weit zurueck. Statt ihn mit
                // luechenhaften Aenderungen weiterlaufen zu lassen, bekommt er
                // den ganzen Zustand neu.
                Err(RecvError::Lagged(_)) => {
                    let stand = welt.verteiler.lesen();
                    let busstand = welt.aufsicht.stand();
                    if verbindung
                        .send(Message::Text(vollbild(&stand, &busstand).into()))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
                Err(RecvError::Closed) => return,
            },
            // Der Client schickt nichts Fachliches — Befehle laufen ueber REST,
            // damit sie denselben geprueften Weg nehmen wie jede andere
            // Bedienung. Gelesen wird trotzdem, sonst blieben Ping und
            // Verbindungsabbau unbemerkt.
            eingang = verbindung.recv() => match eingang {
                Some(Ok(_)) => {}
                Some(Err(_)) | None => return,
            },
        }
    }
}

/// Das Vollbild traegt den Buszustand mit.
///
/// Wer gerade verbindet, muss ihn sofort kennen: sonst zeigte ein frisch
/// geladenes Panel waehrend einer Busstoerung eine Seite ohne jeden Hinweis,
/// bis sich der Zustand zufaellig das naechste Mal aendert.
fn vollbild(stand: &Zustandsschnappschuss, busstand: &Busstand) -> String {
    let werte: serde_json::Map<String, Value> = stand
        .alle()
        .map(|(id, wert)| (id.text().to_owned(), wert_als_json(Some(*wert))))
        .collect();

    json!({
        "art": "vollbild",
        "stand": stand.stand(),
        "werte": werte,
        "antriebe": antriebe_als_json(stand),
        "bus": crate::rest::busstand_als_json(busstand),
    })
    .to_string()
}

/// Position und Fahrziel je Antrieb, in der Reihenfolge der Fahrpaare.
///
/// **Beides sind Schaetzungen aus Fahrdauer, keine Messungen.** Es gibt keinen
/// Geber am Rollladen; was hier steht, ist gerechnete bestromte Zeit.
/// `null` heisst unbekannt und ist **nicht** null Prozent — das ist nach jedem
/// Neustart und nach jeder Busstoerung der Fall, bis der Antrieb einmal in
/// einer Endlage war.
///
/// Anders als die Werte geht das **immer vollstaendig** hinaus und nicht als
/// Unterschied: es sind eine Handvoll Zahlen je Anlage, und ein Unterschied
/// darauf waere mehr Verwaltung als Ersparnis.
fn antriebe_als_json(stand: &Zustandsschnappschuss) -> Value {
    Value::Array(
        stand
            .antriebe()
            .iter()
            .zip(stand.antriebsnamen())
            .map(|(antrieb, name)| {
                json!({
                    // **Der Schluessel, unter dem die Oberflaeche diesen Stand
                    // wiederfindet** — und ausdruecklich nicht der Listenplatz.
                    // Der verschiebt sich, sobald ein Antrieb dazukommt, der
                    // davor einsortiert; eine offene Bedienseite laese danach
                    // stumm den Stand eines anderen Antriebs.
                    "antrieb": name.text(),
                    "position_prozent": crate::rest::prozent(antrieb.position()),
                    // **Warum es keine gibt**, und zwar live: eine
                    // Busstoerung macht aus einer bekannten Position eine
                    // unbekannte, waehrend die Bedienseite offen steht. Wer
                    // den Grund nur beim Laden mitbekaeme, saehe danach einen
                    // Strich ohne Erklaerung.
                    "position_grund": antrieb
                        .lage
                        .grund()
                        .map(ha_kern::fahrstrecke::Positionsgrund::als_text),
                    "fahrziel_prozent": crate::rest::prozent(antrieb.ziel),
                    // Rohe bestromte Zeit, aus der die Kalibrierung eine
                    // Fahrdauer macht. Steigt nur — die Oberflaeche nimmt die
                    // Differenz zweier Ablesungen.
                    "bestromt_auf_ms": antrieb.bestromt_auf.as_millis() as u64,
                    "bestromt_ab_ms": antrieb.bestromt_ab.as_millis() as u64,
                })
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    use ha_kern::quelle::QuellenFehler;

    fn laufend() -> Busstand {
        Busstand::default()
    }

    fn gestoert(versuche: u32) -> Busstand {
        Busstand {
            gestoert: true,
            gestoert_seit: Some(1_700_000_000),
            fehlschlaege_in_folge: 5,
            fehlschlaege_gesamt: 12,
            versuche,
            letzter_grund: Some(QuellenFehler::Zyklus(String::from("Rahmen verloren"))),
            ..Busstand::default()
        }
    }

    /// **Der Fall, um den es geht.** Faellt der Bus aus, fallen im Haus die
    /// Ausgaenge ab — das gehoert ins Journal, und zwar als Warnung.
    #[test]
    fn ein_ausfall_wird_gemeldet() {
        assert_eq!(
            buswechsel_deuten(&laufend(), &gestoert(0)),
            Some(Buswechsel::Gestoert)
        );
    }

    /// Und die Rueckkehr ebenso: ohne sie stuende im Journal ein Ausfall ohne
    /// Ende, und niemand wuesste, ob die Anlage wieder laeuft.
    #[test]
    fn die_rueckkehr_wird_gemeldet() {
        assert_eq!(
            buswechsel_deuten(&gestoert(3), &laufend()),
            Some(Buswechsel::Zurueck)
        );
    }

    /// **Die eigentliche Zusage dieser Funktion.** Ein `Busstand` aendert sich
    /// bei jedem einzelnen verlorenen Rahmen — die Zaehler steigen. Wuerde
    /// daraus jedes Mal eine Zeile, ersaeufe das Journal einer wackligen
    /// Leitung in Zaehlstaenden, und genau darin ginge die eine Zeile unter,
    /// auf die es ankommt.
    #[test]
    fn steigende_zaehler_allein_sind_keine_meldung() {
        let vorher = laufend();
        let jetzt = Busstand {
            fehlschlaege_in_folge: 2,
            fehlschlaege_gesamt: 47,
            ..Busstand::default()
        };

        assert_ne!(vorher, jetzt, "der Wachposten sieht hier sehr wohl eine Aenderung");
        assert_eq!(buswechsel_deuten(&vorher, &jetzt), None);
    }

    /// Waehrend einer Stoerung meldet jeder weitere vergebliche Versuch —
    /// aber auf `debug`, siehe [`Buswechsel::VersuchGescheitert`].
    #[test]
    fn ein_weiterer_vergeblicher_versuch_wird_gemeldet() {
        assert_eq!(
            buswechsel_deuten(&gestoert(2), &gestoert(3)),
            Some(Buswechsel::VersuchGescheitert)
        );
    }

    /// Steht die Stoerung unveraendert, gibt es nichts zu sagen. Sonst
    /// wiederholte sich dieselbe Zeile im Abholtakt — fuenfzig Mal je Sekunde.
    #[test]
    fn eine_stehende_stoerung_wiederholt_sich_nicht() {
        assert_eq!(buswechsel_deuten(&gestoert(2), &gestoert(2)), None);
    }

    /// Der erste Zuordnungsfehler wird gemeldet — er ist der, bei dem jemand
    /// nachsehen muss.
    #[test]
    fn der_erste_zuordnungsfehler_wird_gemeldet() {
        let vorher = laufend();
        let jetzt = Busstand {
            zuordnungsfehler: 1,
            erster_zuordnungsfehler: Some(QuellenFehler::UnbekannterKanal(
                ha_kern::datenpunkt::Kanaladresse::neu("2.3"),
            )),
            ..Busstand::default()
        };

        assert!(erster_zuordnungsfehler(&vorher, &jetzt));
    }

    /// Jeder weitere nicht: er sagt dasselbe noch einmal, und der Zaehlstand
    /// steht ohnehin in der Diagnose. Der Takt laeuft mit 5 ms — eine Zeile je
    /// uebersprungenem Kanal waere eine Flut.
    #[test]
    fn jeder_weitere_zuordnungsfehler_schweigt() {
        let vorher = Busstand {
            zuordnungsfehler: 1,
            ..Busstand::default()
        };
        let jetzt = Busstand {
            zuordnungsfehler: 900,
            ..Busstand::default()
        };

        assert!(!erster_zuordnungsfehler(&vorher, &jetzt));
    }
}
