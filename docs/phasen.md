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

## Bekannte Luecken

Bewusst offen gelassen, nicht uebersehen. Jede Zeile hier ist eine Zusage, die
das System **noch nicht** einhaelt — und der Ort, an dem nachgesehen wird,
bevor die Anlage in den Dauerbetrieb geht.

### Rahmenverlust bricht die Schleife ab

Geht ein EtherCAT-Rahmen verloren, meldet der Buszyklus einen Fehler, die
Echtzeit-Schleife bricht ab und der Prozess endet. Damit fallen im ganzen Haus
die Relais — der Klemmen-Watchdog tut genau das, wofuer er da ist.

Fuer Phase 1 ist das hinnehmbar: entwickelt wird am Schreibtisch, und ein
Abbruch, den man sieht, ist besser als ein Fehler, den man wegschluckt. Fuer
den Dauerbetrieb im Haus ist es das nicht. Ein einzelner verlorener Rahmen ist
auf einem realen Bus ein normales Ereignis und darf nicht das Licht ausmachen.

Was fehlt:

- **Toleranz** — n verlorene Rahmen in Folge werden hingenommen, erst danach
  gilt der Bus als gestoert. Der Zaehler gehoert in die Diagnose.
- **Definiertes Verhalten beim Abbruch** — was passiert nach dem Aufgeben:
  Neuverbinden, geordnetes Abschalten, Neustart des Dienstes? Heute ist es
  "Prozess endet", und das ist keine Entscheidung, sondern ein Nebeneffekt.
- **Eigene Tests** — Rahmenverlust und Wiederkehr im Mock nachstellen.

**Eigener Auftrag, faellig vor der ersten echten Inbetriebnahme.** Im Code ist
die Stelle in `ha-laufzeit` an der Abbruchstelle kommentiert.

### Geraete ohne Prozessdaten fehlen im Scanergebnis

`scannen()` liefert Kanaele. Geraete, die keine Prozessdaten haben — Koppler
(EK1100), Abzweige (EK1122) — haben keine Kanaele und tauchen deshalb im
Ergebnis nicht auf. Fuer die Konfiguration ist das richtig: Es gibt an ihnen
nichts zu benennen und nichts zu schalten. Bei der Position zaehlen sie mit,
die Adressen der Klemmen dahinter bleiben also stabil.

Fuer die **Diagnoseansicht** ist es falsch. Sie soll den Bus so zeigen, wie er
im Schaltschrank steht — lueckenlos, mit jedem Geraet an seiner Position. Fehlt
der Koppler in der Anzeige, stimmt das Bild nicht mit dem ueberein, was der
Nutzer vor sich sieht, und eine ausgefallene Abzweigklemme ist gar nicht
erkennbar.

Was fehlt: ein zweiter Weg neben `scannen()`, der **alle** Subgeraete meldet —
Position, Identitaet, erkannter Typ, Zustand — unabhaengig davon, ob Kanaele
daraus entstehen.

**Zu schliessen mit dem Auftrag, der die Diagnoseansicht baut.**

### Ein unbekannter Klemmentyp braucht einen Codeeingriff

Neue Klemmentypen erfordern eine neue Treiberdatei in `ha-klemmen`. Ueber die
Oberflaeche kann der Nutzer Kanaele benennen und zuordnen, aber keinen
unbekannten Klemmentyp bekannt machen — steckt eine Klemme im Schaltschrank,
fuer die es keinen Treiber gibt, hat sie keine Kanaele und damit nichts, was
sich benennen liesse.

Treiber gibt es bisher fuer **EK1100, EL2008, EL1809 und EL1008**. Alle
weiteren geplanten Klemmen fehlen noch: EL2622, EL2798, EL2722, EL2624, EL1704,
EL3204, EL3004.

Zu pruefen ist ein **automatischer Ersatztreiber fuer unbekannte, rein digitale
Klemmen**: Er leitet die Kanaele aus der gemeldeten Groesse des Prozessabbilds
ab und markiert sie ausdruecklich als **vermutet**, damit in Konfiguration und
Diagnose sichtbar bleibt, dass hier geraten wurde.

Die Einschraenkung ist der eigentliche Punkt: Ein solcher Ersatztreiber darf
**nur** dort greifen, wo das Geraet sich sicher als digital zu erkennen gibt.
Analoge Klemmen duerfen davon nie erfasst werden — bei ihnen sagt die Groesse
des Prozessabbilds nichts ueber die Zahl der Kanaele, und geratene Kanaele auf
einem Analogausgang waeren eine falsche Aussage genau dort, wo die
Sicherheitsschicht Grenzwerte erzwingen muss.

**Eigener Auftrag.**

### Ein erneuter Scan legt die Ausgaenge um

`POST /api/bus/scan` laesst den Buszyklus zwischen zwei Takten neu scannen.
Solange das laeuft, werden die Klemmen nicht bedient, ihre Watchdogs schlagen zu
und die Ausgaenge fallen im ganzen Haus ab.

Das ist kein Umsetzungsfehler — bei EtherCAT geht der Strang beim Scan durch
INIT zurueck nach OP, und waehrenddessen gibt es keine Prozessdaten. Es ist
aber ein Verhalten, das der Nutzer **vorher** wissen muss.

**Geschlossen mit der Konfigurationsansicht.** Der Scan sitzt dort hinter einer
Rueckfrage, die das Verhalten beim Namen nennt, und der Knopf ist als
eingreifende Handlung gekennzeichnet. Das Verhalten selbst bleibt, wie es ist —
es liegt in der Natur eines EtherCAT-Scans.

### Kein strukturiertes Logging

Die Projektregeln verlangen Logging mit Ebenen. Gemeldet wird heute ueber
`println!` und `eprintln!` beim Start plus die API (`GET /api/bus/abgleich`).
Fuer die Entwicklung am Schreibtisch reicht das; fuer einen systemd-Dienst, den
man nach Monaten befragt, nicht.

Was fehlt: `tracing` mit Ebenen, im Zyklus ereignisbasiert statt im Takt.
**Eigener Auftrag.**

### Kein Zugriffsschutz auf der API

`docs/oberflaeche.md` sieht eine PIN vor der Konfiguration vor, `docs/phasen.md`
schiebt sie ausdruecklich auf Phase 3. Bis dahin kann jeder im lokalen Netz die
Konfiguration aendern, exportieren und einspielen. Das ist die bewusste
Entscheidung aus dem Phasenplan — hier festgehalten, damit sie nicht vergessen
wird, bevor die Anlage in den Dauerbetrieb geht.
