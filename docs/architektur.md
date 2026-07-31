# Architektur

## Schichtenmodell

```
┌─────────────────────────────────────────────┐
│ Weboberflaeche                               │
│   Bedienung │ Konfiguration │ Diagnose       │
└───────────────┬─────────────────────────────┘
                │ REST + WebSocket
┌───────────────▼─────────────────────────────┐
│ API-Schicht                                  │
│   liest Zustandsabbild, legt Befehle in      │
│   die Befehlsqueue                           │
└───────────────┬─────────────────────────────┘
┌───────────────▼─────────────────────────────┐
│ Fachlogik (Geraete)                          │
│   Licht, Rollladen, Markise, Tor, Sensor,    │
│   Gruppen, Szenen, Zeitplaene                │
└───────────────┬─────────────────────────────┘
┌───────────────▼─────────────────────────────┐
│ SICHERHEITSSCHICHT   nichts kommt vorbei     │
│   Verriegelung, Umschaltpause, Laufzeit,     │
│   Grenzwerte                                 │
└───────────────┬─────────────────────────────┘
┌───────────────▼─────────────────────────────┐
│ Datenpunkt-Kern                              │
│   benannte Werte, unabhaengig von Herkunft   │
└───────────────┬─────────────────────────────┘
┌───────────────▼─────────────────────────────┐
│ Quellen-Adapter (austauschbar)               │
│   EtherCAT │ Mock │ (spaeter: Modbus, …)     │
└───────────────┬─────────────────────────────┘
┌───────────────▼─────────────────────────────┐
│ Geraete-Treiber (pro Klemmentyp)             │
│   EL2008, EL1809, EL2622, WAGO 750-xxx, …    │
└─────────────────────────────────────────────┘
```

## Warum die Adapter-Schicht

Der Kern kennt nur Datenpunkte, nicht EtherCAT. Das kostet heute fast nichts
und ist spaeter der Unterschied zwischen "ein Modul dazuschreiben" und "das
halbe System umbauen".

Konkret der Unterschied:

```rust
// FALSCH — EtherCAT ist im Kern verdrahtet
struct Kanal { subgeraet_index: u16, byte: usize, bit: u8 }

// RICHTIG — der Kern kennt nur Datenpunkte
struct Datenpunkt {
    id: DatenpunktId,
    wert: Option<Wert>,
    richtung: Leserichtung,
    quelle: QuellenId,
    adresse: Kanaladresse,
}
```

`wert` ist `Option`, weil ein Kanal vor dem ersten Buszyklus keinen Wert hat.
Kein Wert ist nicht dasselbe wie "aus".

Das Gegenstueck zum falschen `Kanal` oben hat einen Namen: die
**`Kanaladresse`**. Fuer den Kern ist sie eine undurchsichtige Zeichenkette,
die die Quelle beim Scan vergibt und unveraendert zurueckbekommt. Was dahinter
steckt — Subgeraet, Byte und Bit bei EtherCAT, ein Register bei Modbus, ein
Feldname bei einem Wetterdienst —, weiss allein die Quelle. Der Kern
vergleicht Adressen, er deutet sie nie. Genau daran haengt, dass ein neuer
Klemmentyp keine Zeile im Kern kostet.

In Phase 1 existiert genau ein echter Adapter (EtherCAT) plus der Mock. Weitere
Quellen (Photovoltaik per Modbus TCP, Wetterdienst per HTTP) kommen spaeter als
zusaetzliche Adapter, ohne Eingriff in Kern oder Fachlogik.

## Geraete-Treiber-Schicht

Pro Klemmentyp ein kleines Modul, das beschreibt: wie viele Kanaele, welcher
Typ (digital/analog, Ein-/Ausgang), welche Bytes und Bits im Prozessabbild.

Ein neuer Klemmentyp — egal ob Beckhoff oder WAGO — bedeutet: **eine neue
Datei anlegen**, nichts am Kern aendern. Das Vorbild ist die HAL von QiTech
Control, die Beckhoff- und WAGO-Module nebeneinander in derselben
Abstraktion fuehrt.

## Zwei getrennte Laufzeit-Welten

**Echtzeit-Welt:** ein Thread, fester Takt (5–10 ms; die Laufzeit faehrt
5 ms). Bedient den Bus, wendet die Sicherheitsschicht an, aktualisiert das
Zustandsabbild.

Dieser Thread darf **niemals** blockieren:
- kein Warten auf HTTP
- keine Datenbankzugriffe
- keine Dateizugriffe
- moeglichst keine Allokationen im Zyklus
- kein Logging im Zyklus (Ereignisse weiterreichen)

**Bedien-Welt:** Webserver, Datenbank, Automatik-Auswertung, Zeitplaene.

Die beiden Welten kommunizieren ausschliesslich ueber:
1. ein gemeinsam gelesenes **Zustandsabbild**
2. eine **Befehlsqueue**

Grund: Faellt der Bus-Zyklus laenger als etwa 100 ms aus, schalten die Klemmen
ihre Ausgaenge per Watchdog selbstaendig ab — im ganzen Haus.

Der naechste Termin wird deshalb fortgeschrieben und nicht nach getaner Arbeit
neu gemessen: sonst waere die Zykluszeit "Takt **plus** Arbeitszeit" und
wanderte mit der Last. Dauert ein Schritt laenger als der Takt, wird der
verlorene Takt gezaehlt (`Zyklus::verspaetete_takte`) und auf die Gegenwart
aufgesetzt, statt im Eiltempo aufzuholen. Bleibt dieser Zaehler nicht bei
nahezu null, ist die Anlage in Watchdog-Gefahr — er gehoert in die
Diagnoseansicht.

## Abhaengigkeitsregeln

Das Schichtenmodell oben beschreibt den Datenfluss. Der Abhaengigkeitsgraph der
Crates ist damit **nicht** identisch: an der Adapter-Grenze zeigt er bewusst in
die Gegenrichtung. Diese Richtung ist keine Stilfrage — an ihr haengen die
Sicherheitszusagen des Systems. Sie ist verbindlich:

```
ha-kern           ← keine internen Abhaengigkeiten. Wurzel des Graphen.
ha-klemmen        ← keine internen Abhaengigkeiten.
ha-quellen        → ha-kern, ha-klemmen
ha-sicherheit     → ha-kern
ha-laufzeit       → ha-kern, ha-sicherheit
ha-geraete        → ha-kern
ha-konfiguration  → ha-kern
ha-api            → ha-kern, ha-geraete, ha-konfiguration
ha-dienst         → alle
```

### Warum der Kern die Quellen nicht kennen darf

Das Trait `Quelle` wohnt in `ha-kern`, die Implementierungen liegen in
`ha-quellen`. Die Abhaengigkeit zeigt also von der Quelle zum Kern und nicht
umgekehrt. Wuerde der Kern `ha-quellen` kennen, waere EtherCAT im Kern
verdrahtet: jede neue Datenquelle — Photovoltaik per Modbus TCP, ein
Wetterdienst per HTTP — braeuchte dann eine Aenderung am Kern, und darueber an
allem, was auf dem Kern steht.

So dagegen ist eine neue Quelle ein neues Modul in `ha-quellen`, das ein Trait
implementiert. Kern, Sicherheitsschicht und Fachlogik werden nicht angefasst.
Die konkrete Quelle waehlt einzig `ha-dienst` beim Start aus (`--mock` oder
EtherCAT); alle anderen Crates sehen nur `dyn Quelle`. Genau deshalb ist das
System auch ohne angeschlossene Hardware startbar und testbar.

### Warum das Schreibrecht nur ueber ha-sicherheit geht

"Kein Bedienpfad umgeht die Sicherheitsschicht" ist als Konvention wertlos —
irgendwann schreibt jemand doch direkt ins Zustandsabbild, und niemand merkt es.
Deshalb ist die Regel in Typen gegossen:

- `Zustandsabbild::lesen` ist fuer jeden zugaenglich.
- `Zustandsabbild::schreiben` verlangt zusaetzlich ein `&mut Schreibrecht`.
- `Schreibrecht` hat ein privates Feld: **ausserhalb von `ha-kern` laesst sich
  der Typ nicht konstruieren.** Es ist weder `Clone` noch `Copy`.
- `ha-dienst` erzeugt das Paar beim Start mit `kern_starten()` und uebergibt das
  Schreibrecht per Wert an `Sicherheitsschicht::neu`. Dort bleibt es privat.

Damit kann `ha-geraete` oder `ha-api` einen Schreibaufruf gar nicht erst
hinschreiben, der uebersetzt: der Nachweis fehlt und ist nicht herstellbar. Der
Weg nach unten fuehrt zwangslaeufig ueber die Befehlsqueue und von dort durch
`Sicherheitsschicht::anwenden`. Verstaerkt wird das durch den Besitz: das
Original des Zustandsabbilds gehoert der Echtzeit-Welt, nach aussen geht es nur
als `&Zustandsabbild`.

Der Compiler prueft das bei jedem Build. Ein spaeterer Verstoss ist kein
uebersehener Review-Punkt, sondern ein Uebersetzungsfehler.

### Warum die Echtzeit-Schleife ein eigenes Crate ist

Der getaktete Buszyklus ist die Stelle mit den haertesten Zusagen: er darf nicht
blockieren, er muss Befehle durch die Sicherheitsschicht fuehren, und er muss
den Takt halten, sonst laufen die Klemmen-Watchdogs. Genau so etwas gehoert
getestet.

Laege die Schleife in `ha-dienst`, waere sie im Binaerprogramm eingesperrt:
Tests muessten den Prozess starten, `main` haette Verhalten statt nur
Verdrahtung, und die Quelle liesse sich nicht austauschen. Als eigenes Crate
`ha-laufzeit` ist der Zyklus dagegen normal testbar — `Zyklus::schritt()`
fuehrt einen einzelnen Takt aus, und an die Stelle des Busses tritt eine
beliebige Attrappe, weil das Crate nur `dyn Quelle` kennt und `ha-quellen`
nicht einmal als Abhaengigkeit hat.

`ha-dienst` bleibt damit auf seiner eigentlichen Aufgabe: Argumente lesen,
Quelle waehlen, Schichten verdrahten, starten. Kein Verhalten, das man testen
muesste.

## Datenmodell

- **Bus** — eine EtherCAT-Strecke: Name, Netzwerk-Interface, Zustand.
  Das Modell erlaubt **mehrere**; die Laufzeit implementiert zunaechst einen.
- **Klemme** — physisch am Bus gefunden: Position, Hersteller, Typ, Revision.
- **Kanal** — ein einzelner Ein-/Ausgang einer Klemme (Bit oder Analogwert).
- **Datenpunkt** — benannter Wert im Kern, kennt seine Quelle.
- **Zuordnung** — welcher Datenpunkt an welchem Kanal welcher Quelle haengt.
  Das Verzeichnis zwischen beiden Seiten: hier trifft der vom Nutzer vergebene
  Name (`licht.kueche`) auf die von der Quelle vergebene Kanaladresse, und der
  Buszyklus faehrt es in jedem Takt ab. Sie ist das Ergebnis von "Kanaele
  benennen und zuordnen" in der Oberflaeche und gehoert damit in die
  Konfiguration. Solange die noch nicht steht, uebernimmt der Start das
  Scanergebnis eins zu eins: Datenpunkt-Id gleich Kanaladresse.
- **Geraet** — fachliche Einheit aus einem oder mehreren Datenpunkten:
  Lampe (1 Ausgang), Rollladen (2 Ausgaenge + Laufzeiten), Markise,
  Tor (1 Impulsausgang), Sensor (1 Eingang).
- **Raum** — Gruppierung fuer die Anzeige, frei benennbar und sortierbar.
- **Gruppe** — geraeteuebergreifend, z. B. "alle Rollladen Suedseite".
- **Szene** — benannter Satz von Zielzustaenden.

Alles davon legt der **Nutzer in der Oberflaeche** an. Nichts davon steht im
Code.

## Mock-Modus

Startschalter `--mock` aktiviert einen simulierten Bus. Zweck:
Frontend-Entwicklung ohne Schaltschrank, automatisierte Tests der Fachlogik und
der Sicherheitsregeln.

**Gebaut:**

- liefert eine frei definierbare Klemmenbestueckung (`Bestueckung`); der Scan
  gibt sie als Kanaele mit Adresse, Richtung und Klemmenangaben zurueck
- nimmt Ausgaenge entgegen und meldet sie unveraendert zurueck — genau wie eine
  echte Klemme ihr eigenes Prozessabbild spiegelt, ohne zu wissen, ob die Lampe
  brennt
- erlaubt gesteuertes Ausloesen von Eingaengen ueber den `Eingangsgeber`, auch
  waehrend der Zyklus laeuft

**Noch nicht gebaut,** kommt mit der Phase, die es braucht:

- simulierte Fahrzeiten von Rollladen — Phase 2, zusammen mit der
  Rollladenlogik, die sie auswertet
- nachgestellte Fehlerfaelle (Kabelbruch, Klemme fehlt, Watchdog schlaegt zu) —
  mit dem Bus-Scan und der Diagnoseansicht, die sie sichtbar machen

Diese Trennung ist nicht Buchhaltung: auf dem Mock stehen die Tests der
Sicherheitsregeln. Ein Mock, der mehr verspricht als er kann, macht jeden Test
wertlos, der auf ihm aufsetzt.
