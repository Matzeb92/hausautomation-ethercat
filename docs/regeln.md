# Projektregeln

**Das verbindlichste Dokument des Projekts.** Es legt fest, was gebaut wird und
was nicht, welche Sicherheitsregeln unverhandelbar sind und wie geschrieben
wird. Alle anderen Dokumente stehen darunter: widerspricht eines davon diesen
Regeln, gelten die Regeln.

Das gilt für jeden, der etwas beiträgt — Mensch wie Werkzeug. Widerspricht ein
Auftrag diesen Regeln: nachfragen, nicht stillschweigend abweichen.

Die übrigen Dokumente, bei Bedarf: `docs/architektur.md` (Begriffe, Schichten,
Laufzeit) · `docs/hardware.md` (EtherCAT, Klemmen, Topologie, Watchdog) ·
`docs/oberflaeche.md` (die drei Bereiche der Oberfläche) ·
`docs/gestaltung.md` (Farben, Zustände, Bedienregeln) · `docs/betrieb.md`
(Dauerbetrieb, Sicherung, Antriebe einmessen) · `docs/phasen.md` (Phasenplan,
historisch)

## Ziel

Selbst entwickelte Hausautomatisierung auf EtherCAT-Klemmen, bedient als
Webanwendung über ein Touch-Panel. Der Nutzer richtet seine Installation
vollständig in der Oberfläche ein — Bus scannen, Kanäle benennen, Räumen und
Gerätetypen zuordnen, bedienen — ohne Codeänderung und ohne Handarbeit an
Konfigurationsdateien.

Das System läuft über Jahre unbeaufsichtigt und bleibt über Jahre erweiterbar:
neue Klemmentypen, Gerätearten, Hersteller, später andere Datenquellen (PV).

**Nicht-Ziele:** kein Ersatz für sicherheitsgerichtete Technik (Brandmelder,
Alarm, Not-Aus) · keine Cloud, kein Fernzugriff · keine Sprachassistenten oder
Fremd-Ökosysteme · kein Multi-Haus-Betrieb

## Technologie

Rust, EtherCAT-Master `ethercrab` · Webanwendung im Browser, touch-optimiert
(Kiosk-Modus) · REST für Befehle und Konfiguration, WebSocket für Live-Zustand
· SQLite als Konfiguration (eine Datei, transaktionssicher, exportierbar) ·
NixOS, Betrieb als systemd-Dienst

## Grundprinzipien

1. **Klein anfangen, benutzbar bleiben.** Jede Phase ist für sich im Alltag
   nutzbar. Keine Vorgriffe auf spätere Phasen.
2. **Sicherheit gehört nach unten.** Verriegelungen und Grenzwerte werden in
   der untersten Schicht erzwungen, nicht in Oberfläche oder Automatik.
3. **Der Kern kennt keine Hardware.** Fachlogik arbeitet mit Datenpunkten, nie
   mit Klemmen, Bytes oder Bits.
4. **Ohne Hardware entwickelbar.** Alles im Mock-Modus lauffähig und testbar.
5. **Konfiguration ist Nutzersache.** Was der Nutzer über seine Installation
   weiß, gehört in die UI, nicht in den Code.
6. **Der Mensch entscheidet.** Automatiken sind abwählbar — bewusst bei der
   Einrichtung, nicht versehentlich im Alltag.

## Sicherheitsregeln (unverhandelbar)

Erzwungen in der Sicherheitsschicht, für **jeden** Befehl: Touch-Panel,
Diagnose, Szene, Zeitplan, API.

1. **Richtungsverriegelung.** Gegenläufige Ausgänge (Rollladen, Markise, Tor)
   nie gleichzeitig aktiv. Erzwungen beim Schreiben ins Prozessabbild.
2. **Umschaltpause.** Vor Richtungswechsel mindestens 500 ms beide Ausgänge
   aus (Motor auslaufen lassen).
3. **Abschaltgrenze.** Jede Fahrbewegung hat eine konfigurierte
   Maximaldauer, danach Abschaltung.
4. **Definierter Zustand nach Neustart.** Ausgänge starten aus. Positionen von
   Fahrgeräten gelten bis zur Referenzfahrt als unbekannt — **Ausnahme:** ein
   Gerät, das der Nutzer als nicht von Hand verstellbar eingerichtet hat, lädt
   seine gespeicherte Position. Ohne Strom kann es sich nicht bewegen, und
   fällt der Rechner aus, schalten die Klemmen ihre Ausgänge nach etwa 100 ms
   per Watchdog ab; wie lange der Ausfall dauerte, ändert daran nichts. Fuhr
   der Antrieb beim letzten Speichern, gilt die Position **mit Zuschlag zur
   unsicheren Seite** — in Fahrtrichtung, höchstens um den Schreibabstand plus
   die Zeit bis zur Watchdog-Abschaltung. Unbekannt bleibt sie nur, wo es
   nichts zu laden gibt: nie referenziert, keine gemessene Fahrdauer, oder von
   Hand verstellbar. Die Vorgabe ist „von Hand verstellbar"; die Ausnahme trägt
   der Nutzer bewusst bei der Einrichtung ein, denn nur er weiß, ob sein Behang
   eine Handkurbel hat.

   **„Unbekannt" tritt nie ohne Grund auf.** Jede unbekannte Position nennt
   ihren: nie referenziert, Fahrdauer fehlt, seit dem Neustart, Fahrt
   unterbrochen, Fahrdauer geändert. Eine Sammelmeldung für mehrere Ursachen
   zwingt den Bediener jedes Mal zum Raten, ob er messen, referenzieren oder
   gar nichts tun muss.
5. **Grenzwerte bei Analogausgängen** werden hart begrenzt.

**Wetter-/Windautomatik:** pro Gerät konfigurierbar, standardmäßig aktiv,
abwählbar nur bewusst bei der Einrichtung. Ist sie aktiv, übersteuert sie
weder Szene noch Zeitplan noch Bedienung. Fachlich unterscheiden: Markisen
fahren bei Wind ein (Geräteschutz), Rollladen sind meist nicht gefährdet —
kein pauschales Verhalten.

**Prioritätenordnung:** Sicherheit (Wind, Abschaltgrenze, Verriegelung) > Handbedienung
> Automatik (Zeitplan, Astro, Sensorik) > Szene/Voreinstellung

## Konventionen

**Sprache.** Alles auf Deutsch. Wo Umlaute stehen, entscheidet, **wer den Text
wo liest** — und bei Kommentaren zusätzlich, **in welcher Datei er steht**:

- **Bezeichner tragen nie einen Umlaut, in keiner Sprache** — `hoehe`,
  `verzoegerung`, `groesse`. Gilt für Variablen, Funktionen, Typen, Felder,
  Dateinamen, Datenpunktnamen und CSS-Klassen. Namen aus Fremdbibliotheken
  bleiben unverändert.
- **Ein Alphabet je Datei, nicht je Projekt.** Kommentare folgen der Sprache,
  in der sie stehen:
  - **Rust und CSS ohne Umlaute und ohne ß.** Dort steht die Prosa dicht an den
    Bezeichnern — `// die Verzoegerung` unmittelbar über `verzoegerung`, ein
    Halbsatz hinter einer Deklaration. Zwei Schreibweisen desselben Begriffs im
    selben Blick sind genau das, was diese Regel verhindert.
  - **JavaScript und HTML in richtigem Deutsch**, mit Umlauten und ß. Dort sind
    die Kommentare durchgehender Fließtext: ganze Absätze über einer Funktion,
    in HTML neben der Beschriftung, die sie erklären. Ein Bezeichner steht
    darin nur in Backticks, und dann gilt die Faustregel unten.
  - **Gezählt, nicht geraten** (Stand August 2026). Kommentarzeilen mit Umlaut:
    Rust 194 von 9343, CSS 4 von 526 — je rund 2 % und darunter. JavaScript 269
    von 2642, also 10 %, und in `bedienung.js` wie `konfiguration.js` sind es
    die Doc-Kommentare durchgehend; HTML 22 von 38 Kommentaren. Die Regel
    schreibt fest, was gelebt wird, statt gegen den Bestand zu stehen.
  - **Eine neue Datei folgt ihrer Sprache, nicht dem Projekt.** Eine neue `.rs`
    schreibt „die Verzoegerung", eine neue `.js` schreibt „die Verzögerung" —
    auch wenn beide am selben Tag für dieselbe Sache entstehen.
- **Was ein Mensch ohne den Code daneben liest, ist richtiges Deutsch** mit
  Umlauten und ß: Oberflächentexte, Fehlermeldungen (auch die aus der API, denn
  sie erscheinen in der Oberfläche), Namen von Prüfungen, die auf einer Seite
  erscheinen, Commit-Nachrichten, dieses Dokument, alles unter `docs/`.
  „Übernehmen", nicht „Uebernehmen".
- **Zitate bleiben wörtlich, in beide Richtungen.** Nennt ein Kommentar eine
  Beschriftung oder Fehlermeldung, steht sie da wie sie ist:
  `// die Taste heisst „Übernehmen"`. Und in `docs/` behalten Bezeichner,
  Pfade, Befehle, CSS-Variablen und SQL ihre Code-Schreibweise, auch mitten im
  Fließtext: `Oeffnungsfehler` heißt so — „Öffnungsfehler" benennt nichts, was
  es gibt. Umgestellt wird allein die Prosa.
- **Faustregel:** wer einen Bezeichner meint, setzt ihn in Backticks. Was in
  Backticks steht, wird nie umgeschrieben.

**Weiteres.** Kein `unwrap()`/`expect()` außerhalb von Tests und Startup,
Fehler typisiert nach oben reichen · Logging strukturiert mit Ebenen, der
Echtzeit-Thread loggt nicht im Zyklus, sondern reicht Ereignisse weiter ·
Fachlogik und Sicherheitsregeln sind ohne Hardware testbar, jede
Sicherheitsregel hat einen Test im Mock-Modus · Datenbankschema versioniert,
eine bestehende Konfiguration geht durch ein Update nie verloren ·
Abhängigkeiten sparsam, jede neue begründen

## Was niemals passieren darf

- Zwei gegenläufige Ausgänge gleichzeitig aktiv
- Der Bus-Zyklus wartet auf Web, Datenbank oder Datei
- Hardware-Details (Klemmentyp, Byte, Bit) sickern in die Fachlogik
- Ein Bedienpfad umgeht die Sicherheitsschicht
- Ein Update löscht oder beschädigt die Nutzerkonfiguration
- Neue Klemmentypen erfordern Änderungen am Kern
- Das System ist ohne angeschlossene Hardware nicht startbar
- `#[non_exhaustive]` auf Typen, die die Sicherheitsschicht auswertet — eine
  neue Variante muss dort einen Übersetzungsfehler auslösen

## Arbeitsweise

- Vor größeren Änderungen erst einen Plan zeigen, dann umsetzen
- Nach jeder Aufgabe: `cargo build` und `cargo test` fehlerfrei
- Kleine, nachvollziehbare Commits — eine Aufgabe, ein Commit
- Keine ungefragten Zusatzfunktionen: was nicht beauftragt ist, wird
  vorgeschlagen, nicht gebaut