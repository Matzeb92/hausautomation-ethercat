# Hausautomatisierung — Projektregeln

Dieses Dokument gilt in **jeder** Sitzung. Bei Widerspruch zwischen einem
Auftrag und diesen Regeln: nachfragen, nicht stillschweigend abweichen.

Vertiefende Dokumente (bei Bedarf lesen):
- `docs/architektur.md` — Schichten, Datenmodell, Laufzeitverhalten
- `docs/hardware.md` — EtherCAT, Klemmen, Topologie, Watchdog
- `docs/oberflaeche.md` — Aufbau der drei UI-Bereiche
- `docs/gestaltung.md` — Farben, Zustaende, Bedienregeln der Oberflaeche
- `docs/phasen.md` — Phasenplan und Abnahmekriterien

## /goal

Ein selbst entwickeltes, dauerhaft laufendes Hausautomatisierungs-System auf
Basis von EtherCAT-Klemmen, bedient als **Webanwendung** über ein Touch-Panel.

Der Nutzer konfiguriert seine Installation vollstaendig in der Oberflaeche:
Bus scannen, Kanaele benennen, Raeumen und Geraetetypen zuordnen, bedienen.
Ohne Codeaenderung, ohne Handarbeit an Konfigurationsdateien.

Das System muss ueber Jahre unbeaufsichtigt laufen und ueber Jahre erweiterbar
bleiben: neue Klemmentypen, neue Geraetearten, neue Hersteller, spaeter auch
ganz andere Datenquellen (z. B. Photovoltaik).

## Nicht-Ziele

- Kein Ersatz fuer sicherheitsgerichtete Technik (Brandmelder, Alarm, Not-Aus)
- Keine Cloud, kein Fernzugriff aus dem Internet — nur lokales Netz
- Keine Sprachassistenten, keine Fremd-Oekosysteme
- Kein Multi-Haus-Betrieb

## Technologie

- Backend: **Rust**, EtherCAT-Master: `ethercrab`
- Frontend: **Webanwendung** im Browser, touch-optimiert (Kiosk-Modus am Panel)
- Transport: REST fuer Befehle und Konfiguration, WebSocket fuer Live-Zustand
- Konfiguration: **SQLite** (eine Datei, transaktionssicher, exportierbar)
- Zielsystem: NixOS, Betrieb als systemd-Dienst

## Grundprinzipien

1. **Klein anfangen und benutzbar bleiben.** Jede Phase muss fuer sich allein
   im Alltag nutzbar sein. Keine Vorgriffe auf spaetere Phasen.
2. **Sicherheit gehoert nach unten.** Verriegelungen und Grenzwerte werden in
   der untersten Schicht erzwungen, nicht in Oberflaeche oder Automatik.
3. **Der Kern kennt keine Hardware.** Fachlogik arbeitet mit Datenpunkten,
   nie mit Klemmen, Bytes oder Bits.
4. **Ohne Hardware entwickelbar.** Alles muss im Mock-Modus lauffaehig und
   testbar sein.
5. **Konfiguration ist Nutzersache.** Was der Nutzer ueber seine Installation
   weiss, gehoert in die UI, nicht in den Code.
6. **Der Mensch entscheidet.** Automatiken sind abwaehlbar — bewusst bei der
   Einrichtung, nicht versehentlich im Alltag.

## Sicherheitsregeln (unverhandelbar)

Werden in der Sicherheitsschicht erzwungen und gelten fuer **jeden** Befehl:
Touch-Panel, Diagnose, Szene, Zeitplan, API.

1. **Richtungsverriegelung.** Bei gegenlaeufigen Ausgaengen (Rollladen,
   Markise, Tor) duerfen nie beide gleichzeitig aktiv sein. Erzwungen beim
   Schreiben ins Prozessabbild.
2. **Umschaltpause.** Vor Richtungswechsel mindestens 500 ms beide Ausgaenge
   aus (Motor auslaufen lassen).
3. **Laufzeitbegrenzung.** Jede Fahrbewegung hat eine konfigurierte
   Maximaldauer, danach Abschaltung.
4. **Definierter Zustand nach Neustart.** Ausgaenge starten aus. Positionen
   von Fahrgeraeten gelten als unbekannt bis zur Referenzfahrt.
5. **Grenzwerte bei Analogausgaengen** werden hart begrenzt.

### Wetter-/Windautomatik

Pro Geraet konfigurierbar, **standardmaessig aktiv**. Abwaehlen nur bewusst
bei der Einrichtung. Ist sie aktiv, darf sie im Betrieb nicht durch Szene,
Zeitplan oder Bedienung uebersteuert werden.

Fachlich unterscheiden: Markisen fahren bei Wind ein (Geraeteschutz),
Rollladen sind bei Wind meist nicht gefaehrdet. Kein pauschales Verhalten.

### Prioritaetenordnung

```
1. Sicherheit (Wind, Laufzeit, Verriegelung)   hoechste
2. Handbedienung durch den Nutzer
3. Automatik (Zeitplan, Astro, Sensorik)
4. Szene / Voreinstellung                       niedrigste
```

## Konventionen

- **Sprache:** Code, Bezeichner, Kommentare, Commits und Oberflaeche auf
  **Deutsch**. Wo die Umlaute stehen, entscheidet nicht der Rang des Textes,
  sondern **wer ihn wo liest**.

  **In Quelldateien ein Alphabet: Bezeichner und Kommentare ohne Umlaute und
  ohne ß** — also `hoehe`, `verzoegerung`, `groesse`, und daneben „die
  Verzoegerung“ im Kommentar. Bezeichner muessen ASCII sein; schriebe der
  Kommentar darueber dasselbe Wort anders, stuenden im selben Blick zwei
  Schreibweisen desselben Begriffs. Das gilt fuer Variablen, Funktionen, Typen,
  Felder, Dateinamen, Datenpunktnamen, CSS-Klassen und fuer jeden Kommentar,
  auch fuer Doc-Kommentare. Ausnahme: Namen aus Fremdbibliotheken bleiben, wie
  sie sind.

  **Alles, was ein Mensch ohne den Code daneben liest, ist richtiges Deutsch**
  — mit Umlauten und ß: Oberflaechentexte, Fehlermeldungen (auch die aus der
  API, denn sie erscheinen in der Oberflaeche), Namen von Pruefungen, die auf
  einer Seite erscheinen, Commit-Nachrichten und alles unter `docs/`.
  „Übernehmen“, nicht „Uebernehmen“. „Längste Taktlücke“, nicht „Laengste
  Taktluecke“.

  **Ein woertliches Zitat bleibt woertlich.** Nennt ein Kommentar eine
  Oberflaechenbeschriftung, eine Fehlermeldung oder eine Formulierung, um die
  es gerade geht, steht sie in Anfuehrungszeichen genau so da, wie sie ist:
  `// die Taste heisst „Übernehmen“`. Ein Zitat, das anders geschrieben ist als
  das Zitierte, ist keins mehr — und der Zweck der Regel oben, Wort und
  Bezeichner zur Deckung zu bringen, verlangt hier dasselbe.
- **Fehlerbehandlung:** kein `unwrap()`/`expect()` ausserhalb von Tests und
  Startup. Fehler typisiert und nach oben reichen.
- **Logging:** strukturiert mit Ebenen. Der Echtzeit-Thread loggt nicht im
  Zyklus, sondern reicht Ereignisse weiter.
- **Tests:** Fachlogik und Sicherheitsregeln sind ohne Hardware testbar und
  haben Tests. Jede Sicherheitsregel hat einen Test im Mock-Modus.
- **Migrationen:** Datenbankschema versioniert. Eine bestehende Konfiguration
  darf durch ein Update nie verloren gehen.
- **Abhaengigkeiten:** sparsam, jede neue begruenden.

## Was niemals passieren darf

- Zwei gegenlaeufige Ausgaenge gleichzeitig aktiv
- Der Bus-Zyklus wartet auf Web, Datenbank oder Datei
- Hardware-Details (Klemmentyp, Byte, Bit) sickern in die Fachlogik
- Ein Bedienpfad umgeht die Sicherheitsschicht
- Ein Update loescht oder beschaedigt die Nutzerkonfiguration
- Neue Klemmentypen erfordern Aenderungen am Kern
- Das System ist ohne angeschlossene Hardware nicht startbar
- `#[non_exhaustive]` auf Typen, die die Sicherheitsschicht auswertet. Eine
  neue Variante muss dort einen Uebersetzungsfehler ausloesen, damit bewusst
  entschieden wird, welche Sicherheitsregeln fuer sie gelten.

## Arbeitsweise in diesem Projekt

- Vor groesseren Aenderungen erst einen Plan zeigen, dann umsetzen.
- Nach jeder Aufgabe: `cargo build` und `cargo test` muessen fehlerfrei sein.
- Kleine, nachvollziehbare Commits. Eine Aufgabe, ein Commit.
- Keine ungefragten Zusatzfunktionen. Was nicht beauftragt ist, wird
  vorgeschlagen, nicht gebaut.
