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
