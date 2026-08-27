//! Der Taktgeber der Zeitplaene — und der Weg von einer Uhrzeit zu einem
//! Befehl.
//!
//! # Warum das kein zweiter Weg nach unten ist
//!
//! Was hier entsteht, sind **gewoehnliche Befehle**, gebaut von derselben
//! Fachlogik, die auch ein Fingerdruck benutzt, und abgesetzt ueber dasselbe
//! [`befehl_senden`](crate::rest::befehl_senden) mit denselben drei
//! Vorpruefungen. Ein Zeitplan ist damit eine Befehlsquelle wie eine
//! Verknuepfung, eine Gruppe oder eine Szene: es gibt weiterhin genau eine
//! Einmuendung in die Sicherheitsschicht.
//!
//! # Warum ein Takt und kein Wecker
//!
//! Ein Wecker muesste bei jeder Aenderung neu gestellt werden — beim Anlegen,
//! beim Aendern, beim Aussetzen, beim Umstellen der Uhr, beim Eintragen des
//! Standorts. Vergisst eine dieser Stellen den Wecker, bleibt ein Zeitplan
//! stumm, und das faellt erst am Abend auf. Ein Takt hat diese Stellen nicht:
//! er sieht jede Sekunde nach, was gerade gilt.
//!
//! Was er dabei kostet, ist eine kleine Abfrage je Sekunde und je Zeitplan eine
//! Umrechnung von Ortszeit. In einem Haus mit zwanzig Zeitplaenen sind das
//! Mikrosekunden — nichts gegen die Zusage, dass es keine vergessene Stelle
//! gibt.
//!
//! # Prioritaet: ein Mensch, der gerade faehrt, gewinnt
//!
//! `docs/regeln.md` stellt die Automatik auf Stufe 3, unter die Handbedienung. Die
//! Stelle dafuer ist hier und nicht die Sicherheitsschicht: die erzwingt
//! Grenzen, sie steuert nicht. Faehrt ein Antrieb gerade wirklich — bestromt,
//! nicht nur befohlen —, ueberspringt der Zeitplan ihn und meldet es.
//!
//! Dieselbe Bauart wie die Positionspruefung beim Szenenabruf: eine Vorpruefung
//! in der Bedien-Welt, gemeldet statt verschwiegen.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

use ha_geraete::astro::{Ort, Sonnenereignis};
use ha_geraete::ortszeit::Ortszeitpunkt;
use ha_geraete::zeitplan::{Auftrag, Handlung, Wochentage, Zeitart, Zeitplan};
use ha_geraete::Geraetefehler;
use ha_kern::befehl::{Befehl, Fahrt, Hoechstdauer};
use ha_konfiguration::ZeitplanZeile;

use crate::rest::{befehl_senden, geraet_laden, gruppe_laden, szene_laden, Fehler};
use crate::zeit::Ortsuhr;
use crate::{jetzt, sperren, Bedienwelt};

/// Wie oft nachgesehen wird, ob ein Zeitplan faellig ist.
///
/// Eine Sekunde: fein genug, dass „20:47" auch 20:47 heisst, und grob genug,
/// dass der Takt nichts kostet. Feiner waere sinnlos — ein Zeitplan wird auf
/// die Minute eingestellt.
const TAKT: Duration = Duration::from_secs(1);

/// Die Zeitplantafel: was die Oberflaeche ueber die Zeitplaene weiss.
///
/// # Warum das nicht gepollt wird
///
/// `docs/oberflaeche.md` sagt „kein Polling": alle Clients sehen denselben
/// Zustand, und sie bekommen ihn geschickt. Die naechste Ausloesung aendert
/// sich selten — wenn eine vorbei ist, wenn jemand etwas einstellt, wenn ein
/// Zeitplan ausgesetzt wird. Der Taktgeber legt sie deshalb hier hin, und der
/// WebSocket-Verteiler vergleicht nur den **Zaehlstand**. In einem ruhigen Haus
/// kostet das einen Zahlenvergleich alle 20 ms.
///
/// Derselbe Zuschnitt wie beim Zustandsverteiler zwischen den beiden Welten,
/// nur eine Etage hoeher und ohne dessen Haerte: hier stehen auf beiden Seiten
/// Aufgaben der Bedien-Welt, und eine Sperre kostet niemanden einen Buszyklus.
#[derive(Debug, Default)]
pub struct Zeitplantafel {
    inhalt: Mutex<Tafelinhalt>,
}

#[derive(Debug, Default)]
struct Tafelinhalt {
    /// Steigt mit jeder **echten** Aenderung. Null heisst: noch nie gefuellt.
    stand: u64,
    zeilen: Option<Arc<Value>>,
}

impl Zeitplantafel {
    pub fn neu() -> Self {
        Self::default()
    }

    /// Der Zaehlstand und die Zeilen dazu.
    pub fn lesen(&self) -> (u64, Option<Arc<Value>>) {
        let inhalt = sperren(&self.inhalt);
        (inhalt.stand, inhalt.zeilen.clone())
    }

    /// Legt einen neuen Stand hin — aber nur, wenn er sich unterscheidet.
    ///
    /// Sonst stiege der Zaehler im Sekundentakt, und jeder Browser bekaeme
    /// jede Sekunde dieselbe Liste geschickt.
    fn setzen(&self, zeilen: Value) {
        let mut inhalt = sperren(&self.inhalt);
        if inhalt.zeilen.as_deref() == Some(&zeilen) {
            return;
        }
        inhalt.stand += 1;
        inhalt.zeilen = Some(Arc::new(zeilen));
    }
}

/// Sieht jede Sekunde nach, ob ein Zeitplan faellig ist.
///
/// Laeuft, solange der Webserver laeuft — wie der Abholtakt und der Beobachter
/// der Antriebspositionen.
pub async fn takten(welt: Arc<Bedienwelt>) {
    let mut takt = tokio::time::interval(TAKT);
    // Bleibt der Rechner einmal haengen, wird nicht aufgeholt: die verpassten
    // Ausloesungen holt das Nachholfenster, nicht eine Reihe schneller Takte.
    takt.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        takt.tick().await;
        schritt(&welt, jetzt());
    }
}

/// Ein einzelner Durchgang.
///
/// Getrennt von der Schleife, damit der Weg ohne laufenden Server und ohne
/// Warten pruefbar ist — dieselbe Aufteilung wie bei `Zyklus::schritt`. Der
/// Augenblick kommt als Argument herein und wird nicht hier gemessen: sonst
/// liesse sich kein Zeitplan pruefen, ohne auf ihn zu warten.
pub fn schritt(welt: &Bedienwelt, augenblick: i64) {
    for (zeitplan, ausloesung) in faellige(welt, augenblick) {
        ausfuehren(welt, &zeitplan, ausloesung, augenblick);
    }

    // Erst danach die Tafel: sie soll die Ausloesung von eben schon enthalten,
    // sonst stuende am Panel eine Sekunde lang die vergangene Ausloesung als
    // „naechste".
    welt.zeitplantafel.setzen(sicht(welt, augenblick));
}

/// Alle Zeitplaene, die jetzt faellig sind, samt dem Zeitpunkt ihrer
/// Ausloesung.
///
/// Die Sperre auf die Konfiguration wird dabei **einmal** genommen und wieder
/// abgegeben, bevor Befehle abgehen: das Absetzen sperrt selbst.
fn faellige(welt: &Bedienwelt, augenblick: i64) -> Vec<(Zeitplan, i64)> {
    let konfiguration = sperren(&welt.konfiguration);
    let uhr = Ortsuhr::neu(&konfiguration);
    let ort = crate::zeit::standort(&konfiguration);
    let Ok(zeilen) = konfiguration.zeitplaene() else {
        // Eine Datenbank, die nicht antwortet, meldet sich an lauteren Stellen.
        // Hier wird nichts geraten und nichts gefahren.
        return Vec::new();
    };

    zeilen
        .iter()
        .filter_map(|zeile| {
            let zeitplan = zeitplan_deuten(zeile).ok()?;
            let ausloesung = zeitplan.faellig(&uhr, ort, augenblick)?;
            Some((zeitplan, ausloesung))
        })
        .collect()
}

/// Fuehrt einen faelligen Zeitplan aus und vermerkt ihn.
///
/// # Warum nichts vermerkt wird, wenn nichts hinausging
///
/// Weil die Ausloesung dann nicht stattgefunden hat. Ist der Bus gestoert oder
/// fehlt jede Klemme, soll es das Nachholfenster in der naechsten Sekunde
/// wieder versuchen — und nicht der Vermerk sagen, es sei erledigt. Ging ein
/// **Teil** hinaus, gilt der Zeitplan als ausgeloest; die uebrigen werden
/// gemeldet, wie bei einer Gruppe oder einer Szene.
fn ausfuehren(welt: &Bedienwelt, zeitplan: &Zeitplan, ausloesung: i64, augenblick: i64) {
    let (gesendet, ausgelassen) = absetzen(welt, zeitplan);

    if gesendet == 0 {
        // Nichts ging hinaus. Jetzt entscheidet, **woran** es lag.
        if ausgelassen.iter().any(|posten| posten.vergaenglich) {
            // Es kann von selbst wieder gehen: eine Klemme, die zurueckkommt,
            // ein Antrieb, der gleich steht. Kein Vermerk — dann versucht es
            // das Nachholfenster in der naechsten Sekunde noch einmal.
            //
            // Und **keine Meldung**: sonst staenden in einer Stunde
            // dreitausend gleiche Zeilen im Meldungsstapel. Geht es spaeter
            // doch, sagt die Meldung „nachgeholt" ohnehin alles; geht es gar
            // nicht, war der Bus gestoert, und das steht als Band ueber der
            // Seite.
            return;
        }
        // Es liegt an der Konfiguration und wird sich in dieser Stunde nicht
        // aendern — eine gemischte Gruppe, ein Antrieb ohne Referenzfahrt. Die
        // Ausloesung ist damit verbraucht: sie wird vermerkt, damit nicht jede
        // Sekunde ein neuer Versuch dieselbe Meldung erzeugt.
        vermerken(welt, zeitplan, ausloesung);
        melden(
            welt,
            &format!(
                "Der Zeitplan „{}“ konnte nichts ausführen — {}",
                zeitplan.name,
                ausgelassen
                    .first()
                    .map_or_else(|| String::from("er hat kein Ziel"), |posten| posten
                        .grund
                        .clone())
            ),
        );
        return;
    }

    vermerken(welt, zeitplan, ausloesung);

    // Eine nachgeholte Ausloesung sagt das dazu. Ein Rollladen, der um 20:31
    // von selbst zufaehrt, ist sonst ein Raetsel.
    let verspaetung = augenblick - ausloesung;
    let nachgeholt = if verspaetung >= 60 {
        format!(" (nachgeholt, {} Minuten später)", verspaetung / 60)
    } else {
        String::new()
    };
    let rest = if ausgelassen.is_empty() {
        String::new()
    } else {
        let liste: Vec<String> = ausgelassen
            .iter()
            .map(|posten| format!("{}: {}", posten.name, posten.grund))
            .collect();
        format!(" — ausgelassen: {}", liste.join(", "))
    };
    melden(
        welt,
        &format!(
            "Der Zeitplan „{}“ hat ausgelöst{nachgeholt}{rest}",
            zeitplan.name
        ),
    );
}

/// Haelt fest, dass diese Ausloesung erledigt ist.
fn vermerken(welt: &Bedienwelt, zeitplan: &Zeitplan, ausloesung: i64) {
    if let Err(fehler) = sperren(&welt.konfiguration).zeitplan_ausgeloest(zeitplan.id, ausloesung) {
        // Ohne Vermerk kaeme dieselbe Ausloesung im Nachholfenster ein zweites
        // Mal. Das gehoert gemeldet.
        melden(
            welt,
            &format!(
                "Der Zeitplan „{}“ ließ sich nicht vermerken: {fehler}",
                zeitplan.name
            ),
        );
    }
}

/// Ein Ziel, das ausgelassen wurde, samt Grund.
struct Ausgelassen {
    name: String,
    grund: String,
    /// Ob der Grund von selbst vergehen kann.
    ///
    /// # Warum das der Unterschied ist, der zaehlt
    ///
    /// Weil daran haengt, ob die Ausloesung verbraucht ist. Eine fehlende
    /// Klemme kommt zurueck, ein fahrender Antrieb steht gleich — das gehoert
    /// nachgeholt. Eine gemischte Gruppe dagegen ist in einer Stunde immer noch
    /// gemischt; sie jede Sekunde erneut zu versuchen hiesse dreitausend
    /// gleiche Meldungen fuer ein Ergebnis, das feststeht.
    vergaenglich: bool,
}

/// Setzt die Befehle eines Zeitplans ab. Liefert, wie viele hinausgingen und
/// was aus welchem Grund liegen blieb.
fn absetzen(welt: &Bedienwelt, zeitplan: &Zeitplan) -> (usize, Vec<Ausgelassen>) {
    let posten = match befehle_bauen(welt, zeitplan) {
        Ok(posten) => posten,
        Err(fehler) => {
            return (
                0,
                vec![Ausgelassen {
                    name: zeitplan.name.clone(),
                    grund: fehler.to_string(),
                    vergaenglich: vergaenglich(&fehler),
                }],
            )
        }
    };

    let stand = welt.verteiler.lesen();
    let mut gesendet = 0;
    let mut ausgelassen = Vec::new();

    for (name, befehl) in posten {
        // Erst das Hindernis aus dem Stand, dann der Befehlsweg: das eine weiss,
        // was gerade los ist, das andere, ob der Datenpunkt ueberhaupt bedienbar
        // ist.
        let posten = match befehl.map_err(Fehler::from) {
            Err(fehler) => Err((fehler.to_string(), vergaenglich(&fehler))),
            Ok(befehl) => match hindernis(&stand, &befehl) {
                Some(hindernis) => Err((hindernis.grund, hindernis.vergaenglich)),
                None => befehl_senden(welt, befehl)
                    .map_err(|fehler| (fehler.to_string(), vergaenglich(&fehler))),
            },
        };
        match posten {
            Ok(_) => gesendet += 1,
            Err((grund, vergaenglich)) => ausgelassen.push(Ausgelassen {
                name,
                grund,
                vergaenglich,
            }),
        }
    }

    (gesendet, ausgelassen)
}

/// Ob dieser Fehler von selbst vergehen kann.
///
/// Nur zwei koennen es: eine Klemme, die nicht am Bus ist, und eine
/// Echtzeit-Welt, die den Befehl nicht annimmt. Alles andere sagt etwas ueber
/// die **Konfiguration** aus, und die aendert sich nicht dadurch, dass man es
/// noch einmal versucht.
fn vergaenglich(fehler: &Fehler) -> bool {
    matches!(fehler, Fehler::NichtVerfuegbar(_) | Fehler::Zyklus(_))
}

/// Was diesem einen Befehl **jetzt** entgegensteht, obwohl er gut gebaut ist.
/// Was diesem einen Befehl **jetzt** entgegensteht, obwohl er gut gebaut ist.
struct Hindernis {
    grund: String,
    vergaenglich: bool,
}

/// Was diesem einen Befehl jetzt entgegensteht — oder nichts.
///
/// Zwei Faelle, und beide gehoeren gemeldet statt verschwiegen:
///
/// - **Ein Mensch faehrt gerade.** Prioritaetenordnung, Stufe 3 unter Stufe 2.
///   Gefragt wird nach dem Strom und nicht nach dem Befehl: waehrend der
///   Umschaltpause fliesst keiner, und eine abgelaufene Abschaltgrenze beendet
///   eine Fahrt, ohne dass es sonst jemand erfaehrt.
/// - **Die Position ist unbekannt.** Ein `FahrenNach` darauf wird im Zyklus
///   verworfen, und zwar dort, wo niemand hinsieht — dieselbe Vorpruefung wie
///   beim Szenenabruf, aus demselben Grund.
///
/// Beides kommt aus dem Schnappschuss und ist damit bis zu einen Abholtakt
/// (20 ms) alt. Das ist die richtige Seite des Irrtums: im schlimmsten Fall
/// steht „ausgelassen" an einem Schritt, der gerade eben ausfuehrbar geworden
/// waere — statt dass er stillschweigend ausbleibt.
fn hindernis(
    stand: &ha_kern::verteilung::Zustandsschnappschuss,
    befehl: &Befehl,
) -> Option<Hindernis> {
    let antrieb = stand.antrieb_von(befehl.datenpunkt());
    if antrieb.is_some_and(|antrieb| antrieb.faehrt()) {
        return Some(Hindernis {
            grund: String::from("der Antrieb fährt gerade — Handbedienung geht der Automatik vor"),
            // Er steht gleich wieder. Dann holt das Nachholfenster die
            // Ausloesung nach — die Handbedienung hat Vorrang, nicht das
            // letzte Wort.
            vergaenglich: true,
        });
    }
    // Kein Antriebsstand heisst **auch** „Position unbekannt": bis zum ersten
    // Takt weiss niemand, wo der Behang steht. Dieselbe Lesart wie beim
    // Szenenabruf — dort steht sie seit dem ersten Tag so.
    let ohne_position = antrieb.map_or(true, |antrieb| antrieb.position().is_none());
    match befehl {
        Befehl::FahrenNach { .. } if ohne_position => Some(Hindernis {
            grund: String::from("die Position ist unbekannt — erst eine Referenzfahrt"),
            // Dagegen hilft nur eine Referenzfahrt, und die faehrt niemand in
            // der naechsten Sekunde. Es jede Sekunde erneut zu versuchen waere
            // eine Stunde lang dieselbe Meldung.
            vergaenglich: false,
        }),
        _ => None,
    }
}

/// Ein Befehl samt dem Namen des Geraets, dem er gilt — oder der Grund, warum
/// die Fachlogik ihn gar nicht bauen konnte.
///
/// Das `Result` innen ist nicht dasselbe wie das aussen: aussen scheitert der
/// **ganze** Zeitplan (eine gemischte Gruppe, ein geloeschtes Ziel), innen nur
/// dieser eine Schritt (ein Szenenschritt, dessen Geraet die Art gewechselt
/// hat). Dieselbe Unterscheidung wie bei `Szene::befehle`.
type Posten = (String, Result<Befehl, Geraetefehler>);

/// Baut die Befehle eines Zeitplans, je Ziel einen.
fn befehle_bauen(welt: &Bedienwelt, zeitplan: &Zeitplan) -> Result<Vec<Posten>, Fehler> {
    match zeitplan.auftrag {
        Auftrag::Geraet { id, handlung } => {
            let geraet = geraet_laden(welt, id)?;
            let befehl = match handlung {
                Handlung::Schalten(an) => geraet.schaltbefehl(an),
                Handlung::Position(ziel) => geraet.fahrzielbefehl(ziel),
                Handlung::Fahren(richtung) => {
                    geraet.fahrbefehl(Fahrt::from(richtung), Hoechstdauer::Voll)
                }
                Handlung::Stellwert(wert) => geraet.stellbefehl(wert),
            };
            Ok(vec![(geraet.name, befehl)])
        }
        Auftrag::Gruppe { id, handlung } => {
            let gruppe = gruppe_laden(welt, id)?;
            let namen: BTreeMap<i64, String> = gruppe
                .mitglieder
                .iter()
                .map(|geraet| (geraet.id, geraet.name.clone()))
                .collect();
            // Eine gemischte Gruppe setzt gar nichts ab — dieselbe Regel wie
            // am Panel, und sie steht in `ha-geraete`, nicht hier.
            let befehle = match handlung {
                Handlung::Schalten(an) => gruppe.schaltbefehle(an),
                Handlung::Position(ziel) => gruppe.fahrzielbefehle(ziel),
                Handlung::Fahren(richtung) => {
                    gruppe.fahrbefehle(Fahrt::from(richtung), Hoechstdauer::Voll)
                }
                Handlung::Stellwert(wert) => gruppe.stellbefehle(wert),
            }?;
            Ok(befehle
                .into_iter()
                .map(|(geraet_id, befehl)| {
                    (
                        namen.get(&geraet_id).cloned().unwrap_or_default(),
                        Ok(befehl),
                    )
                })
                .collect())
        }
        Auftrag::Szene { id } => {
            let (szene, unlesbar) = szene_laden(welt, id)?;
            let namen: BTreeMap<i64, String> = szene
                .schritte
                .iter()
                .map(|(geraet, _)| (geraet.id, geraet.name.clone()))
                .collect();
            let mut posten: Vec<Posten> = szene
                .befehle()
                .into_iter()
                .map(|(geraet_id, befehl)| {
                    (namen.get(&geraet_id).cloned().unwrap_or_default(), befehl)
                })
                .collect();
            posten.extend(unlesbar.into_iter().map(|(geraet_id, fehler)| {
                (
                    namen.get(&geraet_id).cloned().unwrap_or_default(),
                    Err(fehler),
                )
            }));
            Ok(posten)
        }
    }
}

/// Schickt eine Meldung an alle Browser.
///
/// Ueber denselben Weg wie eine abgelehnte Bedienung und aus demselben Grund:
/// eine Automatik, die etwas tut, muss sagen, dass sie es war. Ein Rollladen,
/// der von selbst faehrt, ist sonst eine Stoerung.
fn melden(welt: &Bedienwelt, text: &str) {
    // **Auch ins Journal, nicht nur in den Meldungsstapel.** Ein Zeitplan
    // löst nachts aus, wenn niemand vor dem Panel steht; bis morgens jemand
    // hinsieht, ist die Meldung längst von der nächsten überschrieben. Die
    // Frage „ist der Rollladen heute früh von selbst hochgefahren, oder war
    // das jemand?" beantwortet nur eine Zeile, die stehen bleibt.
    tracing::info!("{text}");

    let _ = welt.live.send(
        json!({
            "art": "zeitplan",
            "meldung": text,
        })
        .to_string(),
    );
}

// ----- Die Sicht fuer die Oberflaeche --------------------------------------

/// Was die Oberflaeche ueber die Zeitplaene wissen muss.
///
/// # Warum die Uhrzeiten vom Server kommen
///
/// Weil ein Zeitplan in der Zeitzone der **Anlage** laeuft. Ein Handy im Urlaub
/// zeigte sonst „22:47", und das Haus faehrt trotzdem um 20:47. Der Browser
/// setzt daraus nur den Satz zusammen — „heute", „morgen" oder den Wochentag —,
/// und dafuer steht der heutige Tag der Anlage daneben.
pub fn sicht(welt: &Bedienwelt, augenblick: i64) -> Value {
    let konfiguration = sperren(&welt.konfiguration);
    let uhr = Ortsuhr::neu(&konfiguration);
    let ort = crate::zeit::standort(&konfiguration);
    let zeilen = konfiguration.zeitplaene().unwrap_or_default();

    let geraete: BTreeMap<i64, ha_konfiguration::GeraetZeile> = konfiguration
        .geraete()
        .unwrap_or_default()
        .into_iter()
        .map(|geraet| (geraet.id, geraet))
        .collect();
    let gruppen: BTreeMap<i64, String> = konfiguration
        .gruppen()
        .unwrap_or_default()
        .into_iter()
        .map(|gruppe| (gruppe.id, gruppe.name))
        .collect();
    let szenen: BTreeMap<i64, String> = konfiguration
        .szenen()
        .unwrap_or_default()
        .into_iter()
        .map(|szene| (szene.id, szene.name))
        .collect();

    let heute = uhr.jetzt(augenblick);
    let mut eintraege: Vec<(Option<i64>, Value)> = zeilen
        .iter()
        .map(|zeile| {
            let zeitplan = zeitplan_deuten(zeile).ok();
            let naechste = zeitplan
                .as_ref()
                .and_then(|zeitplan| zeitplan.naechste_ausloesung(&uhr, ort, augenblick));
            (
                naechste,
                eintrag(zeile, zeitplan.as_ref(), naechste, &uhr, &geraete, &gruppen, &szenen),
            )
        })
        .collect();

    // Nach der naechsten Ausloesung, dann nach Namen. Ein Zeitplan ohne
    // naechste Ausloesung — abgeschaltet, ohne Standort — steht hinten.
    eintraege.sort_by(|links, rechts| {
        links
            .0
            .is_none()
            .cmp(&rechts.0.is_none())
            .then(links.0.cmp(&rechts.0))
            .then_with(|| {
                links.1["name"]
                    .as_str()
                    .unwrap_or_default()
                    .cmp(rechts.1["name"].as_str().unwrap_or_default())
            })
    });

    json!({
        "heute": heute.map(|zeitpunkt| zeitpunkt.tag.to_string()),
        "zeitplaene": eintraege.into_iter().map(|(_, wert)| wert).collect::<Vec<_>>(),
    })
}

#[allow(clippy::too_many_arguments)]
fn eintrag(
    zeile: &ZeitplanZeile,
    zeitplan: Option<&Zeitplan>,
    naechste: Option<i64>,
    uhr: &Ortsuhr<'_>,
    geraete: &BTreeMap<i64, ha_konfiguration::GeraetZeile>,
    gruppen: &BTreeMap<i64, String>,
    szenen: &BTreeMap<i64, String>,
) -> Value {
    let ziel = match (zeile.geraet_id, zeile.gruppe_id, zeile.szene_id) {
        (Some(id), _, _) => json!({
            "art": "geraet",
            "id": id,
            "name": geraete.get(&id).map(|geraet| geraet.name.clone()),
            // Die Raumnummer, wie in `/api/geraete`: den Namen dazu hat die
            // Oberflaeche ohnehin.
            "raum": geraete.get(&id).and_then(|geraet| geraet.raum),
        }),
        (_, Some(id), _) => json!({ "art": "gruppe", "id": id, "name": gruppen.get(&id) }),
        (_, _, Some(id)) => json!({ "art": "szene", "id": id, "name": szenen.get(&id) }),
        // Der CHECK der Tabelle laesst das nicht zu.
        _ => Value::Null,
    };

    let zeit = match (&zeile.zeitart[..], zeile.ereignis.as_deref()) {
        ("astro", Some(ereignis)) => json!({
            "art": "astro",
            "ereignis": ereignis,
            "versatz_minuten": zeile.versatz_minuten,
        }),
        _ => json!({
            "art": "uhr",
            "stunde": zeile.stunde,
            "minute": zeile.minute,
        }),
    };

    json!({
        "id": zeile.id,
        "name": zeile.name,
        "aktiv": zeile.aktiv,
        "zeit": zeit,
        "tage": zeile.tage,
        "ziel": ziel,
        "handlung": zeile.handlung_art.as_ref().map(|art| json!({
            "art": art,
            "wert": zeile.handlung_wert,
        })),
        // Ausgesetzt heisst: die naechste Ausloesung ist schon uebersprungen.
        // Erkannt am Vermerk und nicht an einem zweiten Feld — er verfaellt von
        // selbst, sobald die Grenze vorbei ist.
        "ausgesetzt": zeile
            .ausgesetzt_bis
            .is_some_and(|grenze| naechste.is_some_and(|naechste| naechste >= grenze)),
        "naechste": naechste.and_then(|zeitpunkt| ortszeit_als_json(uhr, zeitpunkt)),
        // Warum es keine naechste Ausloesung gibt, wenn es keine gibt.
        "hindernis": hindernis_der_planung(zeile, zeitplan, naechste),
    })
}

/// Warum dieser Zeitplan nicht ausloesen wird — oder `null`.
///
/// „Kein Zeitpunkt" ist die Sorte Auskunft, die ohne Grund zum Raten zwingt.
/// Dieselbe Ueberlegung wie bei der unbekannten Position eines Antriebs: jede
/// nennt ihre Ursache, weil jede etwas anderes verlangt.
fn hindernis_der_planung(
    zeile: &ZeitplanZeile,
    zeitplan: Option<&Zeitplan>,
    naechste: Option<i64>,
) -> Value {
    if zeitplan.is_none() {
        return json!("dieser Zeitplan lässt sich nicht deuten — er stammt wohl aus einem neueren Programmstand");
    }
    if !zeile.aktiv || naechste.is_some() {
        return Value::Null;
    }
    if zeile.zeitart == "astro" {
        return json!("es ist kein Standort eingerichtet — ohne ihn gibt es keine Sonnenzeiten");
    }
    Value::Null
}

/// Ein Zeitpunkt, wie ihn die Anlage sieht: Tag und Uhrzeit vor Ort.
fn ortszeit_als_json(uhr: &Ortsuhr<'_>, zeitpunkt: i64) -> Option<Value> {
    let Ortszeitpunkt { tag, stunde, minute } = uhr.jetzt(zeitpunkt)?;
    Some(json!({
        "zeitpunkt": zeitpunkt,
        "tag": tag.to_string(),
        "uhr": format!("{stunde:02}:{minute:02}"),
    }))
}

// ----- Von der Datenbankzeile zum Zeitplan ---------------------------------

/// Uebersetzt eine gespeicherte Zeile in den Zeitplan der Fachlogik.
///
/// Dieselbe Grenze wie bei [`geraet_deuten`](crate::rest::geraet_laden): die
/// Datenbank fuehrt Zeitart und Handlung als Text, `ha-geraete` kennt ihre
/// Bedeutung, und hier treffen sich beide.
pub fn zeitplan_deuten(zeile: &ZeitplanZeile) -> Result<Zeitplan, Fehler> {
    let zeit = match zeile.zeitart.as_str() {
        "uhr" => Zeitart::Uhr {
            stunde: zeile.stunde.ok_or_else(|| unvollstaendig(zeile))?,
            minute: zeile.minute.ok_or_else(|| unvollstaendig(zeile))?,
        },
        "astro" => Zeitart::Astro {
            ereignis: zeile
                .ereignis
                .as_deref()
                .and_then(Sonnenereignis::aus_text)
                .ok_or_else(|| unvollstaendig(zeile))?,
            versatz_minuten: zeile.versatz_minuten.ok_or_else(|| unvollstaendig(zeile))?,
        },
        sonst => {
            return Err(Fehler::Ungueltig(format!(
                "„{sonst}“ ist keine Zeitart; möglich sind „uhr“ und „astro“"
            )))
        }
    };
    if !zeit.gueltig() {
        return Err(Fehler::Ungueltig(format!(
            "die Zeitangabe des Zeitplans „{}“ ergibt keinen Zeitpunkt",
            zeile.name
        )));
    }

    let tage = Wochentage::neu(zeile.tage).ok_or_else(|| {
        Fehler::Ungueltig(format!(
            "der Zeitplan „{}“ hat keinen Wochentag — er würde nie auslösen",
            zeile.name
        ))
    })?;

    let handlung = match (&zeile.handlung_art, zeile.handlung_wert) {
        (Some(art), Some(wert)) => Some(Handlung::aus_teilen(art, wert)?),
        _ => None,
    };

    let auftrag = match (zeile.geraet_id, zeile.gruppe_id, zeile.szene_id, handlung) {
        (Some(id), _, _, Some(handlung)) => Auftrag::Geraet { id, handlung },
        (_, Some(id), _, Some(handlung)) => Auftrag::Gruppe { id, handlung },
        (_, _, Some(id), None) => Auftrag::Szene { id },
        // Der CHECK der Tabelle laesst das nicht zu; geraten wird trotzdem
        // nicht.
        _ => return Err(unvollstaendig(zeile)),
    };

    Ok(Zeitplan {
        id: zeile.id,
        name: zeile.name.clone(),
        aktiv: zeile.aktiv,
        zeit,
        tage,
        auftrag,
        zuletzt_ausgeloest: zeile.zuletzt_ausgeloest,
        ausgesetzt_bis: zeile.ausgesetzt_bis,
    })
}

fn unvollstaendig(zeile: &ZeitplanZeile) -> Fehler {
    Fehler::Ungueltig(format!(
        "dem Zeitplan „{}“ fehlen Angaben, die zu ihm gehören",
        zeile.name
    ))
}

/// Der Standort und die Uhr zusammen — fuer die Wege, die beides brauchen.
pub fn planungsgrundlage<'a>(
    konfiguration: &'a ha_konfiguration::Konfiguration,
) -> (Ortsuhr<'a>, Option<Ort>) {
    (
        Ortsuhr::neu(konfiguration),
        crate::zeit::standort(konfiguration),
    )
}
