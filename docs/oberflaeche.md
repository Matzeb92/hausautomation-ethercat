# Oberfläche

Webanwendung, im Browser bedienbar. Am Touch-Panel im Kiosk-Modus (Vollbild
ohne Adressleiste), gleichzeitig von Handy und Laptop erreichbar. Alle Clients
sehen denselben Zustand — Aktualisierung per WebSocket, kein Polling.

Drei klar getrennte Bereiche.

## 1. Bedienung (Touch-Panel)

- **Raumweises Layout**: pro Raum eine Zeile oder Kachel mit allen Geräten
  dieses Raums (Licht, Rollladen, …)
- Reihenfolge der Räume und Zusammenstellung der Geräte **frei
  konfigurierbar**
- Große Bedienflächen, für Finger ausgelegt
- Bei typischer Raumzahl ohne Scrollen bedienbar
- Zustand sofort sichtbar (Licht an/aus, Rollladenposition)

### Rollladen am Panel

Die Rollladenkachel zeigt **drei Tasten — Auf, Stop, Ab** — und darunter
Position und Zustand („45 % · fährt ab"). Antippen der Kachel öffnet die
**Detailansicht**: große Prozentanzeige, senkrechter Schieber mit zwei Marken,
Feintasten in Fünf-Prozent-Schritten, noch einmal Auf/Stop/Ab. Oben rechts ein
**Zahnrad**, das durch die Fahrdauermessung führt.

Das Zahnrad sitzt hier und nicht in der Konfigurationsansicht, weil man beim
Messen den Rollladen sehen muss: gemessen wird, was der Bediener am Fenster
beobachtet, und der steht dabei nicht vor der Geräteliste. Der Ablauf selbst
steht in `docs/betrieb.md`.

**In der Raumzeile gibt es keinen Schieber.** Er würde beim Vorbeigehen
verstellt; eine Zeile ist eine Übersicht. Das ist zugleich der Streifschutz,
den `docs/gestaltung.md` verlangt — nicht über eine Verzögerung, sondern
dadurch, dass man den Schieber erst aufmachen muss.

Auf und Ab können zweierlei: kurzes Antippen fährt bis in die Endlage durch
und referenziert dabei die Position, Gedrückthalten fährt nur, solange der
Finger liegt. Wie das Aufhören abgesichert ist, steht in `docs/gestaltung.md`
und in `js/halten.js`.

Ein Antrieb **ohne eingetragene Fahrdauer** ist als solcher markiert: seine
Position bleibt dauerhaft unbekannt, und das ist etwas anderes als „gerade
unbekannt". Der Grund steht an der Kachel, eintragen lässt sich die Fahrdauer
in der Konfigurationsansicht.

## 2. Konfiguration

Der Ort, an dem der Nutzer seine Installation einpflegt:

1. **Bus scannen** → gefundene Klemmen mit Position, Typ, Hersteller anzeigen
2. **Kanäle benennen** und einem Gerätetyp zuordnen
3. **Raum zuordnen**
4. **Verknüpfungen anlegen**: welcher Eingang schaltet welchen Ausgang
5. **Parameter setzen**: Abschaltgrenzen, Grenzwerte, Windautomatik ja/nein
6. **Gruppen und Szenen** anlegen
7. **Layout des Touch-Panels** festlegen (Reihenfolge, Zusammenstellung)
8. **Konfiguration exportieren/importieren** (Backup als Datei)

Beim Zuordnen hilfreich: einzelne Ausgänge direkt schalten können, um beim
Einmessen zu sehen, welche Lampe an welchem Kanal hängt.

### Verknüpfungen

Der Lichtschalter an der Wand. Je Verknüpfung wählbar:

- **Taster** — schaltet beim Drücken um, das Loslassen tut nichts
- **Schalter** — schaltet bei jeder Änderung um, in beide Richtungen

Zur Wahl stehen nur **benannte** Kanäle, und nur in der richtigen Richtung:
links Eingänge, rechts Ausgänge. Wo es eine Bezeichnung oder ein Gerät zum
Datenpunkt gibt, steht sie dahinter — der Nutzer denkt in "Deckenlicht Flur"
und nicht in `licht.flur`.

Ein Kanal, der gerade **nicht am Bus** ist, bleibt wählbar. Anders als beim
Anlegen eines Geräts kostet das nichts: der Eingang hat dann keinen Wert, und
ohne Wert gibt es keine Flanke. Ihn zu verstecken hieße, dass sich eine
Wechselschaltung nicht einrichten lässt, solange eine Klemme im Keller aus
ist.

**Einen Namen zu lösen, an dem Verknüpfungen hängen, wird abgewiesen** — mit
der Angabe, welche das sind. Die Datenbank würde sie sonst stillschweigend
mitlöschen. Wer nur den Namen ändern will, benennt um; das erhält die
Verknüpfungen, weil sie am Kanal hängen und nicht am Namen. Die Wandtaster
zählen dabei mit.

### Wandtaster für Antriebe

Eine zweite Liste im selben Abschnitt, weil ein Rollladen gefahren und nicht
geschaltet wird: gewählt werden **Eingang, Gerät und Richtung**, nicht Kanal
auf Kanal. Zur Wahl stehen nur Geräte, die wirklich einen Antrieb haben; eine
Eingangsart gibt es hier nicht, ein Wandtaster für Rollladen ist immer ein
Taster.

Bedient wird damit genau wie am Panel:

- **Kurzes Antippen** fährt bis in die Endlage — der Alltagsfall, der die
  Position nebenbei referenziert.
- **Gedrückthalten** fährt nur, solange die Taste liegt.
- **Antippen während der Fahrt hält an**, egal welche der beiden Tasten. Ein
  zweigeteilter Taster braucht deshalb keine Stop-Taste. Wer die Taste danach
  weiter hält, bekommt nichts — erst der nächste Druck fährt wieder.

Zeigt ein Wandtaster auf ein Gerät, das kein Antrieb (mehr) ist — weil jemand
seine Art geändert oder ihm einen Datenpunkt gelöst hat —, steht das an der
Zeile und im Stimmigkeitsbericht. Der Taster täte sonst lautlos nichts.

## 3. Diagnose

- **Alle Ein- und Ausgänge als Liste** mit Zustandsanzeige:
  rot = aus, grün = an, live aktualisiert
- Analogwerte mit Zahlenwert
- **Einzelne Ausgänge direkt schaltbar** — über denselben Befehlsweg wie
  jede andere Bedienung, damit die Sicherheitsregeln greifen. Kein
  Sondermodus, keine Umgehung.
- **Buszustand**: Zykluszeit, Fehlerzähler, fehlende Klemmen, letzte Fehler

## Analogwerte bedienen

**Schieberegler 0–100 %**, nicht Drehregler — Drehregler sind auf Touch
schlechter bedienbar (Kreisbewegung mit dem Finger). Dazu:
- Zahlenanzeige des aktuellen Werts
- Feintasten −1 / +1 für genaue Anpassung

## Zugriffsschutz

- **Bedienung**: frei, ohne Anmeldung
- **Konfiguration**: hinter einer PIN — nicht aus Sicherheitsgründen, sondern
  damit am Panel nichts versehentlich verstellt wird
