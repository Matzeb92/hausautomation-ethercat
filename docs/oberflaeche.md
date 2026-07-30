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

## 2. Konfiguration

Der Ort, an dem der Nutzer seine Installation einpflegt:

1. **Bus scannen** → gefundene Klemmen mit Position, Typ, Hersteller anzeigen
2. **Kanaele benennen** und einem Geraetetyp zuordnen
3. **Raum zuordnen**
4. **Parameter setzen**: Laufzeiten, Grenzwerte, Windautomatik ja/nein
5. **Gruppen und Szenen** anlegen
6. **Layout des Touch-Panels** festlegen (Reihenfolge, Zusammenstellung)
7. **Konfiguration exportieren/importieren** (Backup als Datei)

Beim Zuordnen hilfreich: einzelne Ausgaenge direkt schalten koennen, um beim
Einmessen zu sehen, welche Lampe an welchem Kanal haengt.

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
