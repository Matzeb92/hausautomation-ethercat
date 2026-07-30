# Phasenplan

Grundregel: **Phase 1 bleibt bewusst brutal klein.** Keine Vorgriffe auf
spaetere Phasen, ausser dort, wo das Datenmodell es ohnehin vorsehen muss.

Jede Phase gilt erst als fertig, wenn ihr Abnahmekriterium erfuellt ist —
und der Nutzer sie eine Woche im Alltag benutzt hat.

| Phase | Inhalt | Fertig, wenn |
|---|---|---|
| **1** | Bus-Scan, Klemmen erkennen, Kanaele benennen und zuordnen, Diagnoseansicht, Licht ein/aus, Mock-Modus, Konfiguration in SQLite | Eine echte Lampe laesst sich vom Panel schalten |
| **2** | Rollladen: Verriegelung, Umschaltpause, Laufzeitbegrenzung, Positionsschaetzung, Referenzfahrt | Ein Rollladen faehrt sicher auf eine Position |
| **3** | Raumlayout frei konfigurierbar, Gruppen, Zentralschalter, Szenen | Das Panel ist im Alltag benutzbar |
| **4** | Zeitplaene, Astro (Sonnenauf-/untergang), Wetter- und Windautomatik | Rollladen fahren selbstaendig und sicher |
| **5** | Analoge Ein- und Ausgaenge, Dimmen, Temperaturen, Schieberegler | Ein Wert laesst sich stufenlos stellen |
| **6** | Weitere Quellen-Adapter (Photovoltaik per Modbus TCP), Historie, Diagramme | Erzeugung und Verbrauch sind im Panel sichtbar |

## Was in Phase 1 ausdruecklich NICHT gebaut wird

- Keine Rollladen-Logik (nur die Datenstruktur darf sie vorsehen)
- Keine Szenen, Gruppen, Zeitplaene
- Keine Automatik jeder Art
- Keine Analogwerte
- Keine Historie
- Kein Zugriffsschutz (kommt mit Phase 3)

Grund: Die haeufigste Todesursache solcher Projekte ist nicht schlechter Code,
sondern dass nach Monaten halbfertige Teilsysteme herumliegen und nichts davon
im Alltag benutzbar ist.
