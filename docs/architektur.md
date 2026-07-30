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
struct Datenpunkt { id: String, wert: Wert, quelle: QuellenId }
```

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

**Echtzeit-Welt:** ein Thread, fester Takt (5–10 ms). Bedient den Bus, wendet
die Sicherheitsschicht an, aktualisiert das Zustandsabbild.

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

## Datenmodell

- **Bus** — eine EtherCAT-Strecke: Name, Netzwerk-Interface, Zustand.
  Das Modell erlaubt **mehrere**; die Laufzeit implementiert zunaechst einen.
- **Klemme** — physisch am Bus gefunden: Position, Hersteller, Typ, Revision.
- **Kanal** — ein einzelner Ein-/Ausgang einer Klemme (Bit oder Analogwert).
- **Datenpunkt** — benannter Wert im Kern, kennt seine Quelle.
- **Geraet** — fachliche Einheit aus einem oder mehreren Datenpunkten:
  Lampe (1 Ausgang), Rollladen (2 Ausgaenge + Laufzeiten), Markise,
  Tor (1 Impulsausgang), Sensor (1 Eingang).
- **Raum** — Gruppierung fuer die Anzeige, frei benennbar und sortierbar.
- **Gruppe** — geraeteuebergreifend, z. B. "alle Rollladen Suedseite".
- **Szene** — benannter Satz von Zielzustaenden.

Alles davon legt der **Nutzer in der Oberflaeche** an. Nichts davon steht im
Code.

## Mock-Modus

Startschalter (z. B. `--mock`) aktiviert einen simulierten Bus:

- liefert eine frei definierbare Klemmenbestueckung
- nimmt Ausgaenge entgegen und meldet sie zurueck
- erlaubt gesteuertes Ausloesen von Eingaengen (Tastendruck, Sensorwerte)
- simuliert Fahrzeiten von Rollladen plausibel
- kann Fehlerfaelle nachstellen: Kabelbruch, Klemme fehlt, Watchdog schlaegt zu

Zweck: Frontend-Entwicklung ohne Schaltschrank, automatisierte Tests der
Fachlogik und der Sicherheitsregeln.
