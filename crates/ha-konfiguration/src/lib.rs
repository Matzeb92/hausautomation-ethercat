//! Persistenz der Nutzerkonfiguration in SQLite.
//!
//! Haelt Bus, Klemme, Kanal, Datenpunkt, Geraet und Raum — alles, was der
//! Nutzer in der Oberflaeche anlegt. Reine Bedien-Welt: der Echtzeit-Zyklus
//! greift nie hierauf zu, damit er nie auf die Platte wartet.
//!
//! Das Schema ist versioniert. Eine bestehende Konfiguration darf durch ein
//! Update nie verloren gehen — Migrationen laufen nur vorwaerts und in einer
//! Transaktion.
//!
//! Noch leer: Schema und Migrationen entstehen mit der Aufgabe, die den
//! Bus-Scan persistiert.
