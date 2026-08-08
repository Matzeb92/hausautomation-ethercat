# Hausautomatisierung — Projektregeln

Dieses Dokument gilt in **jeder** Sitzung. Bei Widerspruch zwischen einem
Auftrag und diesen Regeln: nachfragen, nicht stillschweigend abweichen.

Vertiefende Dokumente (bei Bedarf lesen):
- `docs/architektur.md` — Schichten, Datenmodell, Laufzeitverhalten
- `docs/hardware.md` — EtherCAT, Klemmen, Topologie, Watchdog
- `docs/oberflaeche.md` — Aufbau der drei UI-Bereiche
- `docs/gestaltung.md` — Farben, Zustände, Bedienregeln der Oberfläche
- `docs/phasen.md` — Phasenplan und Abnahmekriterien

## /goal

Ein selbst entwickeltes, dauerhaft laufendes Hausautomatisierungs-System auf
Basis von EtherCAT-Klemmen, bedient als **Webanwendung** über ein Touch-Panel.

Der Nutzer konfiguriert seine Installation vollständig in der Oberfläche:
Bus scannen, Kanäle benennen, Räumen und Gerätetypen zuordnen, bedienen.
Ohne Codeänderung, ohne Handarbeit an Konfigurationsdateien.

Das System muss über Jahre unbeaufsichtigt laufen und über Jahre erweiterbar
bleiben: neue Klemmentypen, neue Gerätearten, neue Hersteller, später auch
ganz andere Datenquellen (z. B. Photovoltaik).

## Nicht-Ziele

- Kein Ersatz für sicherheitsgerichtete Technik (Brandmelder, Alarm, Not-Aus)
- Keine Cloud, kein Fernzugriff aus dem Internet — nur lokales Netz
- Keine Sprachassistenten, keine Fremd-Ökosysteme
- Kein Multi-Haus-Betrieb

## Technologie

- Backend: **Rust**, EtherCAT-Master: `ethercrab`
- Frontend: **Webanwendung** im Browser, touch-optimiert (Kiosk-Modus am Panel)
- Transport: REST für Befehle und Konfiguration, WebSocket für Live-Zustand
- Konfiguration: **SQLite** (eine Datei, transaktionssicher, exportierbar)
- Zielsystem: NixOS, Betrieb als systemd-Dienst

## Grundprinzipien

1. **Klein anfangen und benutzbar bleiben.** Jede Phase muss für sich allein
   im Alltag nutzbar sein. Keine Vorgriffe auf spätere Phasen.
2. **Sicherheit gehört nach unten.** Verriegelungen und Grenzwerte werden in
   der untersten Schicht erzwungen, nicht in Oberfläche oder Automatik.
3. **Der Kern kennt keine Hardware.** Fachlogik arbeitet mit Datenpunkten,
   nie mit Klemmen, Bytes oder Bits.
4. **Ohne Hardware entwickelbar.** Alles muss im Mock-Modus lauffähig und
   testbar sein.
5. **Konfiguration ist Nutzersache.** Was der Nutzer über seine Installation
   weiß, gehört in die UI, nicht in den Code.
6. **Der Mensch entscheidet.** Automatiken sind abwählbar — bewusst bei der
   Einrichtung, nicht versehentlich im Alltag.

## Sicherheitsregeln (unverhandelbar)

Werden in der Sicherheitsschicht erzwungen und gelten für **jeden** Befehl:
Touch-Panel, Diagnose, Szene, Zeitplan, API.

1. **Richtungsverriegelung.** Bei gegenläufigen Ausgängen (Rollladen,
   Markise, Tor) dürfen nie beide gleichzeitig aktiv sein. Erzwungen beim
   Schreiben ins Prozessabbild.
2. **Umschaltpause.** Vor Richtungswechsel mindestens 500 ms beide Ausgänge
   aus (Motor auslaufen lassen).
3. **Laufzeitbegrenzung.** Jede Fahrbewegung hat eine konfigurierte
   Maximaldauer, danach Abschaltung.
4. **Definierter Zustand nach Neustart.** Ausgänge starten aus. Positionen
   von Fahrgeräten gelten als unbekannt bis zur Referenzfahrt.
5. **Grenzwerte bei Analogausgängen** werden hart begrenzt.

### Wetter-/Windautomatik

Pro Gerät konfigurierbar, **standardmäßig aktiv**. Abwählen nur bewusst
bei der Einrichtung. Ist sie aktiv, darf sie im Betrieb nicht durch Szene,
Zeitplan oder Bedienung übersteuert werden.

Fachlich unterscheiden: Markisen fahren bei Wind ein (Geräteschutz),
Rollladen sind bei Wind meist nicht gefährdet. Kein pauschales Verhalten.

### Prioritätenordnung

```
1. Sicherheit (Wind, Laufzeit, Verriegelung)   höchste
2. Handbedienung durch den Nutzer
3. Automatik (Zeitplan, Astro, Sensorik)
4. Szene / Voreinstellung                      niedrigste
```

## Konventionen

- **Sprache:** Code, Bezeichner, Kommentare, Commits und Oberfläche auf
  **Deutsch**. Wo die Umlaute stehen, entscheidet nicht der Rang des Textes,
  sondern **wer ihn wo liest**.

  **In Quelldateien ein Alphabet: Bezeichner und Kommentare ohne Umlaute und
  ohne ß** — also `hoehe`, `verzoegerung`, `groesse`, und daneben „die
  Verzoegerung“ im Kommentar. Bezeichner müssen ASCII sein; schriebe der
  Kommentar darüber dasselbe Wort anders, stünden im selben Blick zwei
  Schreibweisen desselben Begriffs. Das gilt für Variablen, Funktionen, Typen,
  Felder, Dateinamen, Datenpunktnamen, CSS-Klassen und für jeden Kommentar,
  auch für Doc-Kommentare. Ausnahme: Namen aus Fremdbibliotheken bleiben, wie
  sie sind.

  **Alles, was ein Mensch ohne den Code daneben liest, ist richtiges Deutsch**
  — mit Umlauten und ß: Oberflächentexte, Fehlermeldungen (auch die aus der
  API, denn sie erscheinen in der Oberfläche), Namen von Prüfungen, die auf
  einer Seite erscheinen, Commit-Nachrichten, dieses Dokument und alles unter
  `docs/`. „Übernehmen“, nicht „Uebernehmen“. „Längste Taktlücke“, nicht
  „Laengste Taktluecke“.

  **Ein wörtliches Zitat bleibt wörtlich.** Nennt ein Kommentar eine
  Oberflächenbeschriftung, eine Fehlermeldung oder eine Formulierung, um die
  es gerade geht, steht sie in Anführungszeichen genau so da, wie sie ist:
  `// die Taste heisst „Übernehmen“`. Ein Zitat, das anders geschrieben ist als
  das Zitierte, ist keins mehr — und der Zweck der Regel oben, Wort und
  Bezeichner zur Deckung zu bringen, verlangt hier dasselbe.

  **Umgekehrt gilt es genauso: in Menschentexten behalten zitierte Bezeichner,
  Pfade und Befehle ihre Schreibweise aus dem Code.** In `docs/` stehen
  Codeblöcke, Typnamen, Dateipfade, Befehlszeilen, CSS-Variablen und SQL — die
  bleiben wörtlich, auch mitten im Fließtext. `Oeffnungsfehler` heißt im Code
  so; eine Dokumentation, die „Öffnungsfehler“ schreibt, benennt nichts mehr,
  was es gibt. Umgestellt wird allein die Prosa.

  Daraus folgt eine Faustregel fürs Schreiben: **wer einen Bezeichner meint,
  setzt ihn in Backticks.** Dann ist ohne Nachdenken klar, was wörtlich bleibt
  — und was in Backticks steht, wird nie umgeschrieben.
- **Fehlerbehandlung:** kein `unwrap()`/`expect()` außerhalb von Tests und
  Startup. Fehler typisiert und nach oben reichen.
- **Logging:** strukturiert mit Ebenen. Der Echtzeit-Thread loggt nicht im
  Zyklus, sondern reicht Ereignisse weiter.
- **Tests:** Fachlogik und Sicherheitsregeln sind ohne Hardware testbar und
  haben Tests. Jede Sicherheitsregel hat einen Test im Mock-Modus.
- **Migrationen:** Datenbankschema versioniert. Eine bestehende Konfiguration
  darf durch ein Update nie verloren gehen.
- **Abhängigkeiten:** sparsam, jede neue begründen.

## Was niemals passieren darf

- Zwei gegenläufige Ausgänge gleichzeitig aktiv
- Der Bus-Zyklus wartet auf Web, Datenbank oder Datei
- Hardware-Details (Klemmentyp, Byte, Bit) sickern in die Fachlogik
- Ein Bedienpfad umgeht die Sicherheitsschicht
- Ein Update löscht oder beschädigt die Nutzerkonfiguration
- Neue Klemmentypen erfordern Änderungen am Kern
- Das System ist ohne angeschlossene Hardware nicht startbar
- `#[non_exhaustive]` auf Typen, die die Sicherheitsschicht auswertet. Eine
  neue Variante muss dort einen Übersetzungsfehler auslösen, damit bewusst
  entschieden wird, welche Sicherheitsregeln für sie gelten.

## Arbeitsweise in diesem Projekt

- Vor größeren Änderungen erst einen Plan zeigen, dann umsetzen.
- Nach jeder Aufgabe: `cargo build` und `cargo test` müssen fehlerfrei sein.
- Kleine, nachvollziehbare Commits. Eine Aufgabe, ein Commit.
- Keine ungefragten Zusatzfunktionen. Was nicht beauftragt ist, wird
  vorgeschlagen, nicht gebaut.
