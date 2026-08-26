//! Ob ein Konfigurationsstand stimmig ist.
//!
//! # Warum eine Regel und nicht sieben Pruefungen
//!
//! Es gab sieben Wege in denselben verbotenen Zustand — ein Fahrausgang, der
//! wie ein Schaltausgang benutzt wird: die Verknuepfung, der Schaltbefehl aus
//! der Kanalliste, das Licht auf dem Fahrausgang, der Import einer Sicherung,
//! das Anlegen eines Antriebs auf einem schon verknuepften Ausgang, das Loesen
//! eines Namens, an dem ein Antrieb haengt. Jeder wurde einzeln gefunden und
//! einzeln geschlossen, und der achte waere auch vergessen worden.
//!
//! Hier steht die Regel deshalb **einmal**, und sie prueft nicht den Vorgang,
//! sondern den Zustand, der danach dasteht. `ha_konfiguration::Konfiguration`
//! laesst jeden Schreibweg hindurchlaufen, bevor die Transaktion steht — auch
//! den, den noch niemand geschrieben hat.
//!
//! # Warum sie hier liegt und nicht bei der Konfiguration
//!
//! Sie muss Geraeteart und Rolle **deuten**. `ha-konfiguration` fuehrt beide
//! nur als Text und kennt `ha-geraete` nach dem Abhaengigkeitsgraphen in
//! `docs/architektur.md` nicht. `ha-api` ist die Stelle, an der beide
//! zusammenkommen — dieselbe wie bei `fahrpaare_aufbauen` und
//! `rest::geraet_pruefen`.

use std::collections::BTreeMap;

use ha_geraete::zeitplan::Handlung;
use ha_geraete::{Geraet, Geraeteart, Geraetefehler, Rolle, Wertart, Ziel};
use ha_kern::datenpunkt::DatenpunktId;
use ha_konfiguration::{Stand, StandGeraet, Verstoss};

use crate::fahrpaar_aus;

/// Nimmt einen Konfigurationsstand ab.
///
/// Leer heisst stimmig. Nicht leer heisst nicht zwingend „abgewiesen": ein
/// Verstoss, der schon vorher dastand, wird geduldet, damit eine Altlast sich
/// noch aufraeumen laesst. Das entscheidet
/// [`Konfiguration::schreiben`](ha_konfiguration::Konfiguration), nicht diese
/// Funktion — sie sagt nur, was sie sieht.
pub fn stand_pruefen(stand: &Stand) -> Vec<Verstoss> {
    let mut verstoesse = Vec::new();
    let antriebe = antriebe_sammeln(stand, &mut verstoesse);

    rollen_pruefen(stand, &mut verstoesse);
    wertarten_pruefen(stand, &mut verstoesse);
    geraete_gegen_antriebe(stand, &antriebe, &mut verstoesse);
    verknuepfungen_gegen_antriebe(stand, &antriebe, &mut verstoesse);
    wandtaster_pruefen(stand, &mut verstoesse);
    fahrdauern_pruefen(stand, &mut verstoesse);
    szenenschritte_pruefen(stand, &mut verstoesse);
    zeitplaene_pruefen(stand, &mut verstoesse);

    verstoesse
}

/// Ein Szenenschritt muss zur Art seines Geräts passen.
///
/// # Warum das eine Stimmigkeitsregel ist und keine Pruefung beim Eintragen
///
/// Beim Eintragen passt es, sonst haette die Oberflaeche das Ziel gar nicht
/// angeboten. Kaputtgehen kann es **danach**: wer aus einem Rollladen ein Licht
/// macht oder ihm eine Richtung loest, laesst eine Positionsangabe zurueck, die
/// beim naechsten Abruf ins Leere geht. Die Szene taete dann stillschweigend
/// weniger als sie verspricht — und sie tut sonst ja etwas, also faellt es
/// niemandem auf.
///
/// Dieselbe Bauart wie beim Wandtaster: geprueft wird der Zustand, nicht der
/// Vorgang.
fn szenenschritte_pruefen(stand: &Stand, verstoesse: &mut Vec<Verstoss>) {
    let geraete: BTreeMap<i64, &StandGeraet> = stand
        .geraete
        .iter()
        .map(|geraet| (geraet.id, geraet))
        .collect();

    for schritt in &stand.szenenschritte {
        let Some(geraet) = geraete.get(&schritt.geraet_id) else {
            // Ueber den Fremdschluessel nicht moeglich; geraten wird trotzdem
            // nicht.
            verstoesse.push(Verstoss {
                kennung: format!("szenenschritt-ohne-geraet:{}:{}", schritt.szene_id, schritt.geraet_id),
                meldung: format!(
                    "die Szene „{}“ nennt ein Gerät, das es nicht gibt",
                    schritt.szene
                ),
            });
            continue;
        };

        // Eine Art, die dieser Programmstand nicht kennt, wird uebersprungen
        // statt geraten — sie kann nur aus einer neueren Konfiguration stammen.
        let Ok(art) = Geraeteart::aus_text(&geraet.art) else {
            continue;
        };

        let (moeglich, verlangt) = match Ziel::aus_teilen(&schritt.art, schritt.wert) {
            Ok(Ziel::Schalten(_)) => (art.schaltbar(), "geschaltet"),
            Ok(Ziel::Position(_)) => (art.fahrbar(), "auf eine Position gefahren"),
            Ok(Ziel::Stellwert(_)) => (art.stellbar(), "auf einen Wert gestellt"),
            // Eine Zielart, die dieser Programmstand nicht kennt, oder ein Wert
            // ausserhalb seiner Bahn. Beides kann nur von Hand oder aus einem
            // neueren Stand hereingekommen sein, und beides bleibt liegen, bis
            // es jemand sieht.
            Err(fehler) => {
                verstoesse.push(Verstoss {
                    kennung: format!(
                        "szenenziel-unlesbar:{}:{}",
                        schritt.szene_id, schritt.geraet_id
                    ),
                    meldung: format!(
                        "die Szene „{}“ gibt „{}“ ein Ziel, das dieser Programmstand nicht \
                         deuten kann: {fehler}",
                        schritt.szene, geraet.name
                    ),
                });
                continue;
            }
        };
        if moeglich {
            continue;
        }

        verstoesse.push(Verstoss {
            // Aus den Zeilennummern und nicht aus Namen: eine Umbenennung darf
            // aus einer geduldeten Altlast keinen neuen Verstoss machen.
            kennung: format!(
                "szenenschritt-unpassend:{}:{}",
                schritt.szene_id, schritt.geraet_id
            ),
            meldung: format!(
                "die Szene „{}“ will, dass „{}“ {verlangt} wird, aber ein Gerät der Art {} \
                 kann das nicht — dieser Schritt bliebe beim Abruf liegen",
                schritt.szene,
                geraet.name,
                art.als_text()
            ),
        });
    }
}


/// Ein Zeitplan muss zu seinem Ziel passen — und eine Sonnenzeit braucht einen
/// Standort.
///
/// # Warum das eine Stimmigkeitsregel ist und keine Pruefung beim Anlegen
///
/// Aus demselben Grund wie bei den Szenenschritten: beim Anlegen passt es,
/// sonst haette die Oberflaeche die Handlung gar nicht angeboten. Kaputtgehen
/// kann es **danach** — wer aus einem Rollladen ein Licht macht, laesst einen
/// Zeitplan zurueck, der jeden Abend „ab" auf ein Licht schickt und lautlos
/// nichts tut. Ein Zeitplan ist dabei tueckischer als eine Szene: niemand steht
/// daneben, wenn er ausbleibt.
///
/// # Warum die Gruppe hier nicht geprueft wird
///
/// Weil dafuer die Mitgliedschaften im [`Stand`] stehen muessten, und Gruppen
/// stehen dort bewusst nicht. Ob eine Gruppe gemischt ist, sagt ohnehin ihre
/// eigene Zeile in der Konfiguration („gemischt, gemeinsam bedienbar ist
/// nichts"), und die Zeitplanliste sagt es an ihrem Zeitplan noch einmal.
fn zeitplaene_pruefen(stand: &Stand, verstoesse: &mut Vec<Verstoss>) {
    let geraete: BTreeMap<i64, &StandGeraet> = stand
        .geraete
        .iter()
        .map(|geraet| (geraet.id, geraet))
        .collect();

    for zeitplan in &stand.zeitplaene {
        if zeitplan.zeitart == "astro" && !stand.standort_gesetzt {
            verstoesse.push(Verstoss {
                kennung: format!("zeitplan-ohne-standort:{}", zeitplan.id),
                meldung: format!(
                    "der Zeitplan „{}“ richtet sich nach der Sonne, aber es ist kein Standort \
                     eingerichtet — ohne ihn löst er nie aus",
                    zeitplan.name
                ),
            });
        }

        // Eine Gruppe oder eine Szene traegt ihre eigene Pruefung: die Gruppe
        // ueber ihre Mitglieder, die Szene ueber ihre Schritte.
        let Some(geraet_id) = zeitplan.geraet_id else {
            continue;
        };
        let Some(geraet) = geraete.get(&geraet_id) else {
            verstoesse.push(Verstoss {
                kennung: format!("zeitplan-ohne-geraet:{}", zeitplan.id),
                meldung: format!(
                    "der Zeitplan „{}“ nennt ein Gerät, das es nicht gibt",
                    zeitplan.name
                ),
            });
            continue;
        };

        // Eine Art, die dieser Programmstand nicht kennt, wird uebersprungen
        // statt geraten — wie bei den Szenenschritten.
        let Ok(art) = Geraeteart::aus_text(&geraet.art) else {
            continue;
        };

        let handlung = match (&zeitplan.handlung_art, zeitplan.handlung_wert) {
            (Some(art), Some(wert)) => Handlung::aus_teilen(art, wert),
            // Der CHECK der Tabelle laesst das nicht zu; geraten wird trotzdem
            // nicht.
            _ => Err(Geraetefehler::UnbekanntesZiel(String::from("(keine)"))),
        };

        let (moeglich, verlangt) = match handlung {
            Ok(Handlung::Schalten(_)) => (art.schaltbar(), "geschaltet"),
            Ok(Handlung::Position(_)) => (art.fahrbar(), "auf eine Position gefahren"),
            Ok(Handlung::Fahren(_)) => (art.fahrbar(), "gefahren"),
            Ok(Handlung::Stellwert(_)) => (art.stellbar(), "auf einen Wert gestellt"),
            Err(fehler) => {
                verstoesse.push(Verstoss {
                    kennung: format!("zeitplan-handlung-unlesbar:{}", zeitplan.id),
                    meldung: format!(
                        "der Zeitplan „{}“ verlangt etwas, das dieser Programmstand nicht \
                         deuten kann: {fehler}",
                        zeitplan.name
                    ),
                });
                continue;
            }
        };
        if moeglich {
            continue;
        }

        verstoesse.push(Verstoss {
            // Aus der Zeilennummer und nicht aus Namen: eine Umbenennung darf
            // aus einer geduldeten Altlast keinen neuen Verstoss machen.
            kennung: format!("zeitplan-unpassend:{}", zeitplan.id),
            meldung: format!(
                "der Zeitplan „{}“ will, dass „{}“ {verlangt} wird, aber ein Gerät der Art {} \
                 kann das nicht — er löst aus und bewirkt nichts",
                zeitplan.name,
                geraet.name,
                art.als_text()
            ),
        });
    }
}

/// Ein Wandtaster muss auf einem Gerät liegen, das wirklich ein Antrieb ist.
///
/// # Warum das eine Stimmigkeitsregel ist und keine Pruefung beim Anlegen
///
/// Beim Anlegen ist das Geraet ein Antrieb, sonst stuende es nicht zur Wahl.
/// Kaputtgehen kann es **danach**: wer die Art eines Geraets von Rollladen auf
/// Licht aendert oder ihm den Datenpunkt einer Richtung loest, hat einen Taster
/// an der Wand, der lautlos nichts tut. Ohne Fahrpaar entsteht kein Fahrbefehl,
/// und niemand koennte sagen, warum der Rollladen „nicht mehr geht".
///
/// Dieselbe Bauart wie alles hier: geprueft wird der Zustand, nicht der Vorgang.
fn wandtaster_pruefen(stand: &Stand, verstoesse: &mut Vec<Verstoss>) {
    let geraete: BTreeMap<i64, &StandGeraet> = stand
        .geraete
        .iter()
        .map(|geraet| (geraet.id, geraet))
        .collect();

    for taster in &stand.antriebsverknuepfungen {
        let (kennung, meldung) = match geraete.get(&taster.geraet_id) {
            Some(geraet) if fahrpaar_von(geraet).is_some() => continue,
            Some(geraet) => (
                format!("wandtaster-ohne-antrieb:{}", taster.id),
                format!(
                    "{} fährt „{}“, aber das ist kein Antrieb — ein Wandtaster erzeugt einen \
                     Fahrbefehl, und ohne Fahrpaar geht der ins Leere",
                    taster.eingang.name, geraet.name
                ),
            ),
            // Kann durch den Fremdschluessel nicht vorkommen; geraten wird
            // trotzdem nicht.
            None => (
                format!("wandtaster-ohne-geraet:{}", taster.id),
                format!("{} fährt ein Gerät, das es nicht gibt", taster.eingang.name),
            ),
        };
        verstoesse.push(Verstoss { kennung, meldung });
    }
}

/// Ob die Abschaltgrenze eine Referenzfahrt ueberhaupt zulaesst.
///
/// # Warum das eine Stimmigkeitsregel ist und keine Feldpruefung
///
/// Die beiden Zeiten sind einzeln in Ordnung und nur **zueinander** falsch.
/// Wer die Fahrdauer hochsetzt, kann die Abschaltgrenze dabei unterschreiten, ohne
/// sie anzufassen — eine Pruefung am geaenderten Feld faende das nie. Geprueft
/// wird deshalb der Zustand, der danach dasteht.
///
/// Was dann passierte, saehe nach einem Hardwarefehler aus: die
/// Abschaltgrenze schnitte jede Endlagenfahrt ab, bevor der Rohrmotor
/// seine eigene Endabschaltung erreicht. Die Selbstreferenzierung fiele
/// lautlos aus, die Position driftete von Fahrt zu Fahrt weiter, und niemand
/// koennte sagen, warum der Rollladen „ungenau" wird.
///
/// Geduldet wird das trotzdem wie jeder andere Verstoss — eine Altlast aus
/// einer aelteren Konfiguration darf den Nutzer nicht aussperren.
fn fahrdauern_pruefen(stand: &Stand, verstoesse: &mut Vec<Verstoss>) {
    for geraet in &stand.geraete {
        let Some(paar) = fahrpaar_von(geraet) else {
            continue;
        };
        // Ohne gemessene Fahrdauer gibt es keine Referenzfahrt, die zu kurz
        // sein koennte. Das ist kein Verstoss, sondern der Normalfall vor dem
        // ersten Messen.
        let Some(noetig) = paar.endlagenfahrt() else {
            continue;
        };
        if paar.abschaltgrenze >= noetig {
            continue;
        }

        verstoesse.push(Verstoss {
            kennung: format!("fahrdauer-ueber-abschaltgrenze:{}", geraet.id),
            meldung: format!(
                "„{}“: die Abschaltgrenze von {} s liegt unter der Fahrdauer von {} s samt \
                 {} % Zuschlag ({} s). Die Begrenzung würde jede Fahrt in die Endlage abschneiden, \
                 und die Position bliebe dauerhaft unsicher.",
                geraet.name,
                paar.abschaltgrenze.as_secs_f32(),
                paar.fahrdauer.unwrap_or_default().as_secs_f32(),
                ha_kern::fahrpaar::Fahrpaar::ENDLAGENZUSCHLAG,
                noetig.as_secs_f32(),
            ),
        });
    }
}

/// Welcher Ausgang zu welchem Antrieb gehoert.
///
/// Der Schluessel ist die **Zeilennummer** der Zuordnung, nicht der Name: eine
/// Umbenennung darf keine Kennung wechseln, sonst gaelte eine geduldete Altlast
/// hinterher als neuer Verstoss.
fn antriebe_sammeln<'a>(
    stand: &'a Stand,
    verstoesse: &mut Vec<Verstoss>,
) -> BTreeMap<i64, &'a StandGeraet> {
    let mut antriebe: BTreeMap<i64, &StandGeraet> = BTreeMap::new();

    for geraet in &stand.geraete {
        if fahrpaar_von(geraet).is_none() {
            continue;
        }
        for rolle in [Rolle::Auf, Rolle::Ab] {
            let Some(punkt) = geraet.rollen.get(rolle.als_text()) else {
                continue;
            };
            // Ein Ausgang in zwei Antrieben haette zwei Sollzustaende. Beim
            // Bauen der Fahrpaare faellt das zweite Paar weg, und **beide**
            // Antriebe stehen dann still — die Verriegelung waere eine Frage
            // der Reihenfolge, und das darf sie nie sein.
            if let Some(erster) = antriebe.get(&punkt.zuordnung_id) {
                if erster.id != geraet.id {
                    verstoesse.push(Verstoss {
                        kennung: format!(
                            "antrieb-doppelt:{}:{}:{}",
                            punkt.zuordnung_id, erster.id, geraet.id
                        ),
                        meldung: format!(
                            "{} wird von „{}“ und „{}“ zugleich beansprucht; ein Ausgang gehört \
                             zu höchstens einem Antrieb",
                            punkt.name, erster.name, geraet.name
                        ),
                    });
                }
                continue;
            }
            antriebe.insert(punkt.zuordnung_id, geraet);
        }
    }

    antriebe
}

/// Kein Geraet darf den Ausgang eines **fremden** Antriebs belegen.
///
/// Die eigenen beiden Richtungen sind erlaubt — sie *sind* das Paar.
/// Unterschieden wird ueber die Nummer des Geraets, nicht ueber den Namen: zwei
/// Geraete duerfen gleich heissen.
fn geraete_gegen_antriebe(
    stand: &Stand,
    antriebe: &BTreeMap<i64, &StandGeraet>,
    verstoesse: &mut Vec<Verstoss>,
) {
    for geraet in &stand.geraete {
        for (rolle, punkt) in &geraet.rollen {
            let Some(antrieb) = antriebe.get(&punkt.zuordnung_id) else {
                continue;
            };
            if antrieb.id == geraet.id {
                continue;
            }
            verstoesse.push(Verstoss {
                kennung: format!("geraet-auf-antrieb:{}:{rolle}:{}", geraet.id, antrieb.id),
                meldung: format!(
                    "„{}“ benutzt {} als {rolle}, aber der Ausgang gehört zum Antrieb „{}“ — \
                     ein Fahrausgang wird gefahren, nicht geschaltet",
                    geraet.name, punkt.name, antrieb.name
                ),
            });
        }
    }
}

/// Keine Verknuepfung darf auf einem Fahrausgang liegen.
///
/// Weder mit dem Ausgang noch mit dem Eingang: die Sicherheitsschicht wiese den
/// entstehenden Schaltbefehl ab, und der Wandschalter taete lautlos nichts.
fn verknuepfungen_gegen_antriebe(
    stand: &Stand,
    antriebe: &BTreeMap<i64, &StandGeraet>,
    verstoesse: &mut Vec<Verstoss>,
) {
    for verknuepfung in &stand.verknuepfungen {
        for seite in [&verknuepfung.eingang, &verknuepfung.ausgang] {
            let Some(antrieb) = antriebe.get(&seite.zuordnung_id) else {
                continue;
            };
            verstoesse.push(Verstoss {
                kennung: format!(
                    "verknuepfung-auf-antrieb:{}:{}",
                    verknuepfung.id, antrieb.id
                ),
                meldung: format!(
                    "die Verknüpfung {} → {} liegt auf {}, einem Ausgang des Antriebs „{}“ — \
                     ein Fahrausgang wird gefahren, nicht geschaltet",
                    verknuepfung.eingang.name, verknuepfung.ausgang.name, seite.name, antrieb.name
                ),
            });
        }
    }
}

/// Jedes Geraet muss die Rollen seiner Art besetzen — alle, keine fremde.
///
/// # Warum das hier steht und nicht nur beim Anlegen
///
/// Beim Anlegen wird es laengst geprueft. Kaputtgehen kann es trotzdem
/// **danach**: `geraet_datenpunkt` verweist mit `ON DELETE CASCADE` auf
/// `zuordnung`, und wer einem Rollladenausgang den Namen loest, loescht damit
/// stillschweigend eine Richtung. Das Geraet bliebe halb konfiguriert stehen,
/// sein Fahrpaar verschwaende — und der verbliebene Ausgang waere wieder ein
/// gewoehnlicher Schaltausgang.
///
/// Diese Regel hat niemand fuer jenen Weg geschrieben. Sie faengt ihn, weil sie
/// den Zustand prueft und nicht den Vorgang.
fn rollen_pruefen(stand: &Stand, verstoesse: &mut Vec<Verstoss>) {
    for geraet in &stand.geraete {
        // Eine Art, die dieser Programmstand nicht kennt, wird uebersprungen
        // statt geraten — sie kann nur aus einer neueren Konfiguration stammen.
        let Ok(art) = Geraeteart::aus_text(&geraet.art) else {
            continue;
        };
        let mut datenpunkte = BTreeMap::new();
        for (rolle, punkt) in &geraet.rollen {
            let Ok(rolle) = Rolle::aus_text(rolle) else {
                continue;
            };
            datenpunkte.insert(rolle, DatenpunktId::neu(punkt.name.as_str()));
        }

        let pruefling = Geraet {
            id: geraet.id,
            name: geraet.name.clone(),
            art,
            raum: None,
            reihenfolge: 0,
            datenpunkte,
            anwert: None,
        };
        let (kennung, meldung) = match pruefling.rollen_pruefen() {
            Ok(()) => continue,
            Err(Geraetefehler::RolleFehlt(rolle)) => (
                format!("rolle-fehlt:{}:{rolle}", geraet.id),
                format!(
                    "„{}“ fehlt der Datenpunkt für {rolle} — ohne ihn ist es kein vollständiges \
                     Gerät seiner Art",
                    geraet.name
                ),
            ),
            Err(fehler) => (
                format!("rolle-unpassend:{}", geraet.id),
                format!("„{}“: {fehler}", geraet.name),
            ),
        };
        verstoesse.push(Verstoss { kennung, meldung });
    }
}

/// Eine Rolle sitzt auf einem Kanal ihrer **Wertart**.
///
/// Ein Temperaturgeraet an einem Bit meldete ewig „unbekannt"; ein dimmbares
/// Licht an einem Schaltausgang bekaeme jeden Befehl von der
/// Sicherheitsschicht abgewiesen. Beides lautlos — genau die Sorte Zustand,
/// gegen die es diesen Trichter gibt.
///
/// # Warum die Richtung hier nicht noch einmal geprueft wird
///
/// Sie wird beim Eintragen geprueft und haengt am Kanal, nicht am Geraet:
/// `zuordnung_setzen` behaelt die Zeile, und ein Kanal wechselt seine Richtung
/// nur, wenn im Schaltschrank eine andere Klemme steckt. Genau dann wechselt
/// er auch seine **Art**, und das faengt diese Regel.
fn wertarten_pruefen(stand: &Stand, verstoesse: &mut Vec<Verstoss>) {
    for geraet in &stand.geraete {
        for (rolle, punkt) in &geraet.rollen {
            // Eine Rolle, die dieser Programmstand nicht kennt, wird
            // uebersprungen statt geraten — sie kann nur aus einer neueren
            // Konfiguration stammen.
            let Ok(rolle) = Rolle::aus_text(rolle) else {
                continue;
            };
            let erwartet = match rolle.wertart() {
                Wertart::Digital => "digital",
                Wertart::Analog => "analog",
            };
            if punkt.art == erwartet {
                continue;
            }

            verstoesse.push(Verstoss {
                kennung: format!("wertart-unpassend:{}:{rolle}", geraet.id),
                meldung: format!(
                    "„{}“ führt {rolle} auf {}, und der Kanal ist {} statt {erwartet} — \
                     an ihm ist die Rolle nicht zu bedienen",
                    geraet.name, punkt.name, punkt.art
                ),
            });
        }
    }
}

/// Ob dieses Geraet einen Antrieb beschreibt — dieselbe Regel, aus der auch der
/// laufende Stand entsteht.
fn fahrpaar_von(geraet: &StandGeraet) -> Option<ha_kern::fahrpaar::Fahrpaar> {
    fahrpaar_aus(
        &geraet.art,
        &geraet.rollen,
        geraet.abschaltgrenze_ms,
        geraet.fahrdauer_ms,
        |punkt| punkt.name.as_str(),
    )
}
