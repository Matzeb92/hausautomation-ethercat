//! Warum ein Befehl abgelehnt wurde — vom Takt in die Bedien-Welt.
//!
//! # Wozu das gebraucht wird
//!
//! Die Sicherheitsschicht lehnt Befehle ab, und das ist ein gewoehnlicher
//! Vorgang: wer einen Rollladenausgang schalten will, bekommt ein Nein, und das
//! Haus laeuft weiter. Gezaehlt wurde das bisher in
//! [`Betriebszaehler::befehl_abgelehnt`](crate::verteilung::Betriebszaehler::befehl_abgelehnt)
//! — **der Grund ging dabei verloren.** Am Panel blieb ein Bedienelement
//! stehen, ohne dass jemand erfuhr, woran es lag.
//!
//! # Warum der Kern den Fehlertyp trotzdem nicht kennt
//!
//! Weil hier eine Zeichenkette ankommt und kein `Sicherheitsfehler`. Der Grund
//! ist ein `&'static str`, den die ablehnende Schicht selbst formuliert; der
//! Kern reicht ihn weiter, ohne ihn zu deuten. Damit bleibt die
//! Abhaengigkeitsrichtung, wie sie ist: `ha-sicherheit` kennt `ha-kern`, nicht
//! umgekehrt.
//!
//! # Warum im Takt nichts angelegt wird
//!
//! Dasselbe Muster wie beim
//! [`Veroeffentlicher`](crate::verteilung::Veroeffentlicher): der Schreiber
//! behaelt den **abgeloesten** `Arc` und befuellt ihn beim naechsten Mal neu,
//! statt einen frischen anzulegen. Der Datenpunktname wandert per `clear` und
//! `push_str` in einen `String`, der seine Kapazitaet behaelt.
//!
//! Im eingeschwungenen Zustand kostet eine Ablehnung damit einen Zeigertausch
//! und ein memcpy von ein paar Byte — keine Allokation und keine Freigabe. Nur
//! die ersten beiden Vermerke legen an; sie schwingen den Doppelpuffer ein.
//!
//! # Warum nur die juengste Ablehnung
//!
//! Weil eine Ablehnung eine **Bedienung** ist und Bedienungen im
//! Sekundenabstand kommen, waehrend die Bedien-Welt alle 20 ms abholt. Ein Ring
//! aus vergangenen Ablehnungen waere Speicher fuer einen Fall, den es im
//! Alltag nicht gibt.
//!
//! Verloren geht trotzdem nichts: die **laufende Nummer** steigt mit jeder
//! Ablehnung. Holt die Bedien-Welt zwei auf einmal ab, sieht sie an der Luecke,
//! dass sie eine verpasst hat, und kann es sagen. Bei einem Client, der im
//! Sekundentakt gegen eine Sicherheitsregel laeuft, ist „3 abgelehnt, zuletzt
//! …" ohnehin die richtigere Meldung als drei gleichlautende Zeilen.

use std::sync::Arc;

use arc_swap::ArcSwapOption;

/// Eine abgelehnte Bedienung.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ablehnung {
    /// Laufende Nummer, ab 1. Die Bedien-Welt erkennt daran, was sie schon
    /// gesehen hat — und an einer Luecke, dass ihr etwas entgangen ist.
    pub stand: u64,
    /// Woran es lag, im Wortlaut der ablehnenden Schicht.
    ///
    /// Ein `&'static str` und keine aufgebaute Zeichenkette: der Grund steht im
    /// Programmtext, es gibt nichts zusammenzusetzen. Genau das macht den Weg
    /// aus dem Takt heraus ueberhaupt allokationsfrei.
    pub grund: &'static str,
    /// Wem der Befehl galt.
    ///
    /// Ein `String` und keine `DatenpunktId`: er wird **wiederbefuellt** und
    /// nicht neu angelegt. Eine `DatenpunktId` gaebe ihre Kapazitaet bei jedem
    /// Vermerk auf, und genau das soll im Takt nicht geschehen.
    pub datenpunkt: String,
}

impl Ablehnung {
    fn aus(stand: u64, grund: &'static str, datenpunkt: &str) -> Self {
        Self {
            stand,
            grund,
            datenpunkt: datenpunkt.to_owned(),
        }
    }

    /// Befuellt einen abgeloesten Puffer neu. Behaelt die Kapazitaet des
    /// Namens — das ist der ganze Zweck der Uebung.
    fn uebernehmen(&mut self, stand: u64, grund: &'static str, datenpunkt: &str) {
        self.stand = stand;
        self.grund = grund;
        self.datenpunkt.clear();
        self.datenpunkt.push_str(datenpunkt);
    }
}

/// Die Leseseite: was die Bedien-Welt sieht.
///
/// Wartefrei wie der [`Zustandsverteiler`](crate::verteilung::Zustandsverteiler)
/// und aus demselben Grund — zwischen Takt und Bedien-Welt steht nie eine
/// Sperre, auf die der Zyklus warten koennte.
#[derive(Debug, Default)]
pub struct Ablehnungsbuch {
    juengste: ArcSwapOption<Ablehnung>,
}

impl Ablehnungsbuch {
    /// Die zuletzt abgelehnte Bedienung. `None` heisst: seit dem Start keine.
    pub fn juengste(&self) -> Option<Arc<Ablehnung>> {
        self.juengste.load_full()
    }
}

/// Die Schreibseite. Gehoert dem Echtzeit-Thread; es gibt genau eine.
///
/// Nicht klonbar, wie der `Veroeffentlicher`: zwei Schreiber wuerden sich den
/// Puffer gegenseitig wegnehmen, und der Gewinn dieses Moduls waere fort.
#[derive(Debug)]
pub struct Ablehnungsschreiber {
    buch: Arc<Ablehnungsbuch>,
    stand: u64,
    /// Der zuletzt abgeloeste Vermerk. Haelt ihn kein Leser mehr, wird sein
    /// Speicher wiederverwendet statt freigegeben.
    frei: Option<Arc<Ablehnung>>,
    wiederverwendet: u64,
    neu_angelegt: u64,
}

impl Ablehnungsschreiber {
    /// Haelt fest, dass ein Befehl abgelehnt wurde. Blockiert nie.
    ///
    /// `datenpunkt` als `&str` und nicht als `DatenpunktId`: eine anzulegen
    /// hiesse, im Takt einen `String` zu erzeugen — genau das, was dieses Modul
    /// vermeidet.
    pub fn vermerken(&mut self, grund: &'static str, datenpunkt: &str) {
        self.stand = self.stand.wrapping_add(1);

        let neu = match self.frei.take() {
            // Kein Leser haelt den abgeloesten Vermerk mehr: neu befuellen
            // statt neu anlegen. Der Normalfall ab dem dritten Vermerk.
            Some(mut puffer) => match Arc::get_mut(&mut puffer) {
                Some(inhalt) => {
                    inhalt.uebernehmen(self.stand, grund, datenpunkt);
                    self.wiederverwendet = self.wiederverwendet.saturating_add(1);
                    puffer
                }
                // Doch noch jemand daran — ein Browser liest gerade. Dann eben
                // ein frischer; auch das wartet auf niemanden.
                None => {
                    self.neu_angelegt = self.neu_angelegt.saturating_add(1);
                    Arc::new(Ablehnung::aus(self.stand, grund, datenpunkt))
                }
            },
            None => {
                self.neu_angelegt = self.neu_angelegt.saturating_add(1);
                Arc::new(Ablehnung::aus(self.stand, grund, datenpunkt))
            }
        };

        self.frei = self.buch.juengste.swap(Some(neu));
    }

    /// Vermerke, bei denen ein Puffer wiederverwendet wurde. Fuer Tests und
    /// Diagnose — hier laesst sich nachweisen, dass der Takt nichts anlegt.
    pub fn wiederverwendet(&self) -> u64 {
        self.wiederverwendet
    }

    /// Vermerke, die einen neuen Puffer anlegen mussten.
    pub fn neu_angelegt(&self) -> u64 {
        self.neu_angelegt
    }
}

/// Erzeugt Buch und Schreiber als Paar.
///
/// Aufzurufen beim Start in `ha-dienst`. Der Schreiber geht in den Zyklus, das
/// Buch in die Bedien-Welt.
pub fn ablehnungen_starten() -> (Arc<Ablehnungsbuch>, Ablehnungsschreiber) {
    let buch = Arc::new(Ablehnungsbuch::default());
    let schreiber = Ablehnungsschreiber {
        buch: Arc::clone(&buch),
        stand: 0,
        frei: None,
        wiederverwendet: 0,
        neu_angelegt: 0,
    };
    (buch, schreiber)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vor_der_ersten_ablehnung_steht_nichts_im_buch() {
        let (buch, _schreiber) = ablehnungen_starten();
        assert!(buch.juengste().is_none());
    }

    #[test]
    fn ein_vermerk_traegt_grund_und_datenpunkt() {
        let (buch, mut schreiber) = ablehnungen_starten();
        schreiber.vermerken("kein Antrieb", "licht.kueche");

        let vermerk = buch.juengste().expect("ein Vermerk liegt vor");
        assert_eq!(vermerk.stand, 1);
        assert_eq!(vermerk.grund, "kein Antrieb");
        assert_eq!(vermerk.datenpunkt, "licht.kueche");
    }

    /// Die laufende Nummer ist der Ersatz fuer einen Ring: an ihrer Luecke
    /// sieht die Bedien-Welt, dass ihr etwas entgangen ist.
    #[test]
    fn die_nummer_steigt_mit_jeder_ablehnung() {
        let (buch, mut schreiber) = ablehnungen_starten();
        for _ in 0..5 {
            schreiber.vermerken("abgelehnt", "a");
        }
        assert_eq!(buch.juengste().expect("Vermerk").stand, 5);
    }

    /// Die Behauptung, um die es in diesem Modul geht: **im eingeschwungenen
    /// Zustand legt der Takt nichts an.**
    ///
    /// Zwei Vermerke schwingen den Doppelpuffer ein, und das ist kein Versehen,
    /// sondern die Rechnung: der erste Tausch gibt zurueck, was vorher im Buch
    /// stand, und das war nichts. Erst der zweite liefert einen abgeloesten
    /// Puffer, den der dritte wiederverwenden kann. Ab da wird nie wieder
    /// angelegt — auch nicht fuer einen laengeren Namen, sobald der Puffer
    /// einmal gewachsen ist.
    #[test]
    fn ab_dem_dritten_vermerk_wird_der_puffer_wiederverwendet() {
        let (_buch, mut schreiber) = ablehnungen_starten();

        schreiber.vermerken("erster", "a");
        schreiber.vermerken("zweiter", "b");
        assert_eq!(schreiber.neu_angelegt(), 2, "das Einschwingen");
        assert_eq!(schreiber.wiederverwendet(), 0);

        for _ in 0..100 {
            schreiber.vermerken("weiterer", "laengerer.name.hier");
        }

        assert_eq!(
            schreiber.neu_angelegt(),
            2,
            "der Takt hat nachtraeglich angelegt"
        );
        assert_eq!(schreiber.wiederverwendet(), 100);
    }

    /// Haelt ein Leser den abgeloesten Vermerk noch fest, wird angelegt statt
    /// wiederverwendet — und **nicht** dem Leser der Boden weggezogen.
    #[test]
    fn ein_festgehaltener_vermerk_bleibt_unveraendert() {
        let (buch, mut schreiber) = ablehnungen_starten();
        schreiber.vermerken("erster", "a");
        let festgehalten = buch.juengste().expect("Vermerk");

        schreiber.vermerken("zweiter", "b");

        assert_eq!(
            festgehalten.grund, "erster",
            "der Leser wurde ueberschrieben"
        );
        assert_eq!(festgehalten.datenpunkt, "a");
        assert_eq!(buch.juengste().expect("Vermerk").grund, "zweiter");
    }
}
