//! Datenpunkt-Kern: benannte Werte, unabhaengig von ihrer Herkunft.
//!
//! Wurzel des Abhaengigkeitsgraphen — dieses Crate haengt von keinem anderen
//! Crate des Projekts ab und kennt weder Klemmen noch Bytes noch Bits.
//! Begruendung in `docs/architektur.md`, Abschnitt "Abhaengigkeitsregeln".

pub mod ablehnung;
pub mod analog;
pub mod befehl;
pub mod datenpunkt;
pub mod fahrpaar;
pub mod fahrstrecke;
pub mod quelle;
pub mod verknuepfung;
pub mod verteilung;
pub mod zuordnung;
pub mod zustandsabbild;
