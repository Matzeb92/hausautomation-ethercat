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

### Was davon heute gebaut ist

Die Rollladenkachel ist bewusst auf das Nötigste beschränkt: **drei Tasten —
Auf, Stop, Ab** — und darunter der Zustand (fährt auf, fährt ab, steht,
unbekannt, keine Rückmeldung).

**Kein Schieber, keine Positionsanzeige, kein Gedrückthalten.** Die volle
Gestaltung steht in `docs/gestaltung.md` und kommt mit Phase 2b und 2c; sie
setzt eine Positionsverfolgung voraus, die es noch nicht gibt.

Der Zweck dieser kleinen Fassung ist ein anderer: Bis dahin war ein Antrieb vom
Panel aus überhaupt nicht zu bewegen — es gab keinen Weg zu `Befehl::Fahren`.
Verriegelung, Umschaltpause und Laufzeitbegrenzung waren gebaut und getestet,
aber an echter Hardware nie erprobt.

## 2. Konfiguration

Der Ort, an dem der Nutzer seine Installation einpflegt:

1. **Bus scannen** → gefundene Klemmen mit Position, Typ, Hersteller anzeigen
2. **Kanäle benennen** und einem Gerätetyp zuordnen
3. **Raum zuordnen**
4. **Verknüpfungen anlegen**: welcher Eingang schaltet welchen Ausgang
5. **Parameter setzen**: Laufzeiten, Grenzwerte, Windautomatik ja/nein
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
Verknüpfungen, weil sie am Kanal hängen und nicht am Namen.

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
