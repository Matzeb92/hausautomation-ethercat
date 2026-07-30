//! Fachlogik: Geraete als fachliche Einheiten aus Datenpunkten.
//!
//! Lampe (ein Ausgang), Rollladen (zwei Ausgaenge und Laufzeiten), Markise,
//! Tor (ein Impulsausgang), Sensor (ein Eingang) — spaeter Gruppen, Szenen und
//! Zeitplaene.
//!
//! Arbeitet ausschliesslich auf Datenpunkten, nie auf Klemmen, Bytes oder Bits.
//! Schreibt nie selbst: Zustandsaenderungen gehen als Befehl in die
//! Befehlsqueue und von dort durch die Sicherheitsschicht.
//!
//! Noch leer: Phase 1 baut nur Licht ein/aus, und das entsteht mit der Aufgabe,
//! die Geraete konfigurierbar macht.
