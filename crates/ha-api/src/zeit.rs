//! Die Ortszeit der Anlage — hier treffen der Port aus `ha-geraete` und die
//! Auskunft aus `ha-konfiguration` aufeinander.
//!
//! # Warum die Verdrahtung hier steht
//!
//! Dieselbe Stelle und derselbe Grund wie bei den Fahrpaaren: `ha-geraete`
//! stellt die Frage ([`Ortszeit`]), `ha-konfiguration` kann sie beantworten —
//! SQLite benutzt dafuer die Zeitzonendatenbank des Betriebssystems —, aber
//! die beiden kennen einander nicht und duerfen es nach dem
//! Abhaengigkeitsgraphen auch nicht. `ha-api` kennt beide.
//!
//! # Warum die Uhr eine Ausleihe haelt und keine Sperre nimmt
//!
//! Weil sie **waehrend** eines Konfigurationszugriffs benutzt wird: der
//! Taktgeber der Zeitplaene sperrt einmal, liest seine Zeilen und rechnet dann
//! die naechsten Ausloesungen aus — jede davon fragt die Uhr. Wuerde die Uhr
//! ihrerseits sperren, staende der Prozess an dieser Stelle still, denn ein
//! `Mutex` in Rust ist nicht wiedereintrittsfaehig. Wer die Uhr baut, hat die
//! Sperre also schon.

use ha_geraete::astro::{Ort, Sonnenereignis};
use ha_geraete::ortszeit::{Kalendertag, Ortszeit, Ortszeitpunkt};
use ha_konfiguration::Konfiguration;

/// Die Uhr an der Wand, wie die Datenbank sie sieht.
pub struct Ortsuhr<'a> {
    konfiguration: &'a Konfiguration,
}

impl<'a> Ortsuhr<'a> {
    pub fn neu(konfiguration: &'a Konfiguration) -> Self {
        Self { konfiguration }
    }

    /// Der Versatz zur Weltzeit in Sekunden, in diesem Augenblick.
    ///
    /// # Wofuer
    ///
    /// Fuer genau eine Zeile in der Oberflaeche: „Ortszeit der Anlage:
    /// 21.08.2026 20:47 (UTC+2)". Steht die Zeitzone des Rechners falsch, ist
    /// jede Uhrzeit in jedem Zeitplan falsch — und das faellt sonst erst auf,
    /// wenn die Rollladen zwei Stunden zu frueh fahren. Wer dort UTC+0 liest,
    /// weiss es sofort.
    pub fn versatz(&self, zeitpunkt: i64) -> Option<i64> {
        let ortszeit = self.zerlegen(zeitpunkt)?;
        let als_weltzeit = ortszeit.tag.tageszahl() * 86_400
            + i64::from(ortszeit.stunde) * 3_600
            + i64::from(ortszeit.minute) * 60;
        // Die Sekunden fallen in der Zerlegung weg; sie duerfen den Versatz
        // nicht um eine Minute verschieben.
        Some(als_weltzeit - (zeitpunkt - zeitpunkt.rem_euclid(60)))
    }

    /// Welchen Tag und wieviel Uhr die Anlage gerade hat.
    pub fn jetzt(&self, zeitpunkt: i64) -> Option<Ortszeitpunkt> {
        self.zerlegen(zeitpunkt)
    }
}

impl Ortszeit for Ortsuhr<'_> {
    fn zerlegen(&self, zeitpunkt: i64) -> Option<Ortszeitpunkt> {
        // Ein Datenbankfehler ist hier kein Sonderfall mit eigener Behandlung:
        // er heisst „keine Auskunft", und wer fragt, kommt damit zurecht. Eine
        // geratene Uhrzeit wuerde einen Rollladen bewegen.
        let angabe = self.konfiguration.ortszeit(zeitpunkt).ok().flatten()?;
        Some(Ortszeitpunkt {
            tag: Kalendertag::neu(angabe.jahr, angabe.monat, angabe.tag)?,
            stunde: angabe.stunde,
            minute: angabe.minute,
        })
    }

    fn zusammensetzen(&self, tag: Kalendertag, stunde: u8, minute: u8) -> Option<i64> {
        self.konfiguration
            .ortszeitpunkt(tag.jahr, tag.monat, tag.tag, stunde, minute)
            .ok()
            .flatten()
    }
}

/// Der Standort, wie ihn die Rechnung braucht — oder keiner.
///
/// Ein Wert, den die Datenbank nicht als Punkt auf der Erde ausweisen kann,
/// gilt als **nicht eingerichtet** und nicht als halb richtig. Der `CHECK` in
/// der Tabelle laesst so etwas gar nicht erst zu; hier steht der zweite Riegel
/// fuer den Fall, dass jemand die Datei von Hand bearbeitet hat.
pub fn standort(konfiguration: &Konfiguration) -> Option<Ort> {
    let (breite, laenge) = konfiguration.standort().ok().flatten()?;
    Ort::neu(breite, laenge)
}

/// Sonnenaufgang und -untergang an einem Tag, beide zusammen.
///
/// Sie werden immer gemeinsam gebraucht — in der Vorschau der Einrichtung und
/// beim Ausrechnen der naechsten Ausloesung.
pub fn sonnenzeiten(
    uhr: &Ortsuhr<'_>,
    ort: Ort,
    tag: Kalendertag,
) -> (Option<i64>, Option<i64>) {
    (
        ha_geraete::astro::am_tag(uhr, ort, tag, Sonnenereignis::Aufgang),
        ha_geraete::astro::am_tag(uhr, ort, tag, Sonnenereignis::Untergang),
    )
}
