//! Quellen-Adapter: die Implementierungen von `ha_kern::quelle::Quelle`.
//!
//! Dieses Crate haengt vom Kern ab, nicht umgekehrt. Es ist die einzige Stelle,
//! die spaeter `ethercrab` kennt. Weitere Quellen (Photovoltaik per Modbus TCP,
//! Wetterdienst per HTTP) kommen als weitere Module hier hinein, ohne Eingriff
//! in Kern oder Fachlogik.
//!
//! Welcher Adapter tatsaechlich laeuft, entscheidet allein `ha-dienst` beim
//! Start.

pub mod ethercat;
pub mod mock;
