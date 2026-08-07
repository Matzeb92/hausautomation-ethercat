# Oberflaeche

Webanwendung, im Browser bedienbar. Am Touch-Panel im Kiosk-Modus (Vollbild
ohne Adressleiste), gleichzeitig von Handy und Laptop erreichbar. Alle Clients
sehen denselben Zustand — Aktualisierung per WebSocket, kein Polling.

Drei klar getrennte Bereiche.

## 1. Bedienung (Touch-Panel)

- **Raumweises Layout**: pro Raum eine Zeile oder Kachel mit allen Geraeten
  dieses Raums (Licht, Rollladen, …)
- Reihenfolge der Raeume und Zusammenstellung der Geraete **frei
  konfigurierbar**
- Grosse Bedienflaechen, fuer Finger ausgelegt
- Bei typischer Raumzahl ohne Scrollen bedienbar
- Zustand sofort sichtbar (Licht an/aus, Rollladenposition)

### Was davon heute gebaut ist

Die Rollladenkachel ist bewusst auf das Noetigste beschraenkt: **drei Tasten —
Auf, Stop, Ab** — und darunter der Zustand (faehrt auf, faehrt ab, steht,
unbekannt, keine Rueckmeldung).

**Kein Schieber, keine Positionsanzeige, kein Gedruecktahlten.** Die volle
Gestaltung steht in `docs/gestaltung.md` und kommt mit Phase 2b und 2c; sie
setzt eine Positionsverfolgung voraus, die es noch nicht gibt.

Der Zweck dieser kleinen Fassung ist ein anderer: Bis dahin war ein Antrieb vom
Panel aus ueberhaupt nicht zu bewegen — es gab keinen Weg zu `Befehl::Fahren`.
Verriegelung, Umschaltpause und Laufzeitbegrenzung waren gebaut und getestet,
aber an echter Hardware nie erprobt.

## 2. Konfiguration

Der Ort, an dem der Nutzer seine Installation einpflegt:

1. **Bus scannen** → gefundene Klemmen mit Position, Typ, Hersteller anzeigen
2. **Kanaele benennen** und einem Geraetetyp zuordnen
3. **Raum zuordnen**
4. **Verknuepfungen anlegen**: welcher Eingang schaltet welchen Ausgang
5. **Parameter setzen**: Laufzeiten, Grenzwerte, Windautomatik ja/nein
6. **Gruppen und Szenen** anlegen
7. **Layout des Touch-Panels** festlegen (Reihenfolge, Zusammenstellung)
8. **Konfiguration exportieren/importieren** (Backup als Datei)

Beim Zuordnen hilfreich: einzelne Ausgaenge direkt schalten koennen, um beim
Einmessen zu sehen, welche Lampe an welchem Kanal haengt.

### Verknuepfungen

Der Lichtschalter an der Wand. Je Verknuepfung waehlbar:

- **Taster** — schaltet beim Druecken um, das Loslassen tut nichts
- **Schalter** — schaltet bei jeder Aenderung um, in beide Richtungen

Zur Wahl stehen nur **benannte** Kanaele, und nur in der richtigen Richtung:
links Eingaenge, rechts Ausgaenge. Wo es eine Bezeichnung oder ein Geraet zum
Datenpunkt gibt, steht sie dahinter — der Nutzer denkt in "Deckenlicht Flur"
und nicht in `licht.flur`.

Ein Kanal, der gerade **nicht am Bus** ist, bleibt waehlbar. Anders als beim
Anlegen eines Geraets kostet das nichts: der Eingang hat dann keinen Wert, und
ohne Wert gibt es keine Flanke. Ihn zu verstecken hiesse, dass sich eine
Wechselschaltung nicht einrichten laesst, solange eine Klemme im Keller aus
ist.

**Einen Namen zu loesen, an dem Verknuepfungen haengen, wird abgewiesen** — mit
der Angabe, welche das sind. Die Datenbank wuerde sie sonst stillschweigend
mitloeschen. Wer nur den Namen aendern will, benennt um; das erhaelt die
Verknuepfungen, weil sie am Kanal haengen und nicht am Namen.

## 3. Diagnose

- **Alle Ein- und Ausgaenge als Liste** mit Zustandsanzeige:
  rot = aus, gruen = an, live aktualisiert
- Analogwerte mit Zahlenwert
- **Einzelne Ausgaenge direkt schaltbar** — ueber denselben Befehlsweg wie
  jede andere Bedienung, damit die Sicherheitsregeln greifen. Kein
  Sondermodus, keine Umgehung.
- **Buszustand**: Zykluszeit, Fehlerzaehler, fehlende Klemmen, letzte Fehler

## Analogwerte bedienen

**Schieberegler 0–100 %**, nicht Drehregler — Drehregler sind auf Touch
schlechter bedienbar (Kreisbewegung mit dem Finger). Dazu:
- Zahlenanzeige des aktuellen Werts
- Feintasten −1 / +1 fuer genaue Anpassung

## Zugriffsschutz

- **Bedienung**: frei, ohne Anmeldung
- **Konfiguration**: hinter einer PIN — nicht aus Sicherheitsgruenden, sondern
  damit am Panel nichts versehentlich verstellt wird
