//! API-Schicht: REST fuer Befehle und Konfiguration, WebSocket fuer Live-Zustand.
//!
//! Liest das Zustandsabbild und legt Befehle in die Befehlsqueue — mehr Wege
//! nach unten gibt es nicht. Ein `Schreibrecht` besitzt dieses Crate nicht und
//! kann keines herstellen; jeder Befehl von aussen laeuft zwangslaeufig durch
//! die Sicherheitsschicht.
//!
//! Liefert spaeter zusaetzlich das gebaute Frontend aus `web/dist` als
//! statische Dateien aus.
//!
//! Noch leer: der Webserver entsteht mit der Aufgabe, die die Diagnoseansicht
//! baut.
