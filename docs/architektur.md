# Architektur

Wie das System geschnitten ist und warum. Der Einstieg für jemanden, der es
noch nicht kennt, steht in den ersten beiden Abschnitten: einmal der ganze Weg
eines Tastendrucks, dann die Begriffe, mit denen der Rest dieses Dokuments
arbeitet.

---

## Vom Finger bis zum Relais

Jemand tippt am Panel auf die Kachel „Deckenlicht". Was dann passiert, in einem
Zug — jeder Schritt hat weiter unten einen eigenen Abschnitt, aber hier steht
er als Ganzes:

1. **Die Oberfläche schickt einen Befehl.** Ein `POST` auf
   `/api/geraete/1/schalten`. Sie rechnet nichts aus und schaltet nichts; sie
   sagt nur, was gewünscht ist.

2. **Die API-Schicht übersetzt ihn in Datenpunkte.** Aus „Gerät 1 an" wird
   „der Datenpunkt `licht.wohnzimmer.decke` soll `true` sein". Welcher
   Datenpunkt zu welchem Gerät gehört, weiß die Konfiguration — die
   **Fachlogik** entscheidet, wie viele Befehle daraus werden: bei einer Lampe
   einer, bei einer Gruppe einer je Mitglied, bei einem Rollladen zwei
   Ausgänge, von denen nur einer bestromt werden darf.

3. **Der Befehl geht in die Befehlsqueue.** Und damit über die Grenze zwischen
   den beiden Laufzeit-Welten. Die API-Schicht wartet nicht auf das Ergebnis;
   sie legt ab und antwortet `202`. Das ist der Punkt, an dem der Webteil
   aufhört, Einfluß zu haben.

4. **Der Buszyklus nimmt ihn im nächsten Takt.** Alle 5 ms läuft ein Thread
   los, der nichts anderes tut: Befehle abholen, Verknüpfungen auswerten,
   schreiben, lesen. Er wartet auf nichts — kein HTTP, keine Datenbank, keine
   Datei.

5. **Die Sicherheitsschicht sieht ihn als letzte.** Hier und nirgends sonst
   werden Richtungsverriegelung, Umschaltpause, Abschaltgrenze und Grenzwerte
   erzwungen. Ein Befehl, der gegen eine dieser Regeln verstößt, wird
   abgelehnt oder gekappt — **gleich, wer ihn geschickt hat.** Panel,
   Wandtaster, Szene, Zeitplan und `curl` gehen alle durch dieselbe Stelle.

6. **Der Wert landet im Prozessabbild.** Ein Bit in einem Byte, an der Stelle,
   die der Klemmentreiber für diesen Kanal nennt. Die Fachlogik hat davon nie
   etwas gesehen: sie kennt `licht.wohnzimmer.decke`, nicht „Position 2,
   Byte 0, Bit 0".

7. **Der Quellen-Adapter schickt das Abbild auf den Bus.** Bei EtherCAT ein
   Rahmen, der den ganzen Strang durchläuft und dabei Ausgänge setzt und
   Eingänge einsammelt. Im Mock passiert dasselbe gegen eine Simulation.

8. **Das Relais zieht an.** Und dieselbe Runde bringt zurück, was die Klemmen
   melden — daraus entsteht das **Zustandsabbild**.

9. **Der Weg zurück.** Die API-Schicht liest das Zustandsabbild und schickt
   Änderungen über den WebSocket an alle offenen Oberflächen. Die Kachel wird
   gelb, nicht weil sie den Befehl abgeschickt hat, sondern weil die Anlage
   gemeldet hat, daß der Ausgang an ist.

**Der letzte Punkt ist der wichtigste.** Die Oberfläche zeigt nie, was sie
gewollt hat, sondern immer, was gemeldet wurde. Deshalb gibt es einen
Wartezustand zwischen Antippen und Rückmeldung, und deshalb heißt ein nie
gemeldeter Wert „unbekannt" und nicht „aus".

Ein Wandtaster an der Wand nimmt eine Abkürzung: er wird in Schritt 4
ausgewertet, im Zyklus selbst, und braucht die Bedien-Welt gar nicht. Warum,
steht unter „Verknüpfungen".

---

## Die Begriffe

Das Datenmodell und zugleich das Wörterbuch für den Rest dieses Dokuments.
**Alles davon legt der Nutzer in der Oberfläche an** — nichts davon steht im
Code.

- **Bus** — eine EtherCAT-Strecke: Name, Netzwerk-Interface, Zustand.
  Das Modell erlaubt **mehrere**; die Laufzeit implementiert zunächst einen.
- **Klemme** — physisch am Bus gefunden: Position, Hersteller, Typ, Revision.
- **Kanal** — ein einzelner Ein-/Ausgang einer Klemme (Bit oder Analogwert).
- **Datenpunkt** — benannter Wert im Kern, kennt seine Quelle.
- **Zuordnung** — welcher Datenpunkt an welchem Kanal welcher Quelle hängt.
  Das Verzeichnis zwischen beiden Seiten: hier trifft der vom Nutzer vergebene
  Name (`licht.kueche`) auf die von der Quelle vergebene Kanaladresse, und der
  Buszyklus fährt es in jedem Takt ab. Sie kommt aus der Konfiguration und wird
  beim Start aus ihr gebaut; siehe "Wie die Zuordnung entsteht".
- **Gerät** — fachliche Einheit aus einem oder mehreren Datenpunkten:
  Lampe (1 Ausgang), Rollladen (2 Ausgänge + Abschaltgrenzen), Markise,
  Tor (1 Impulsausgang), Sensor (1 Eingang), dimmbares Licht (1 Analogausgang),
  Temperatur und Meßwert (je 1 Analogeingang, der Meßwert mit Umrechnung).
  Welche Rolle welche **Wertart** verlangt, sagt `Rolle::wertart`; daß Rolle
  und Kanal zusammenpassen, prüft der Stimmigkeitstrichter.
- **Raum** — Gruppierung für die Anzeige, frei benennbar und sortierbar.
- **Gruppe** — geräteübergreifend, z. B. "alle Rollladen Südseite". n:m; der
  Name ist global eindeutig, denn eine Gruppe steht in keinem Raum. Siehe
  "Gruppen: ein Befehl je Gerät".
- **Verknüpfung** — ein Eingang schaltet einen Ausgang, n:m. Je Verknüpfung
  wählbar: **Taster** (schaltet bei der steigenden Flanke um) oder **Schalter**
  (schaltet bei jeder Änderung um, in beide Richtungen). Verknüpft wird nur,
  was benannt ist; die Verknüpfung hängt an der Zuordnungszeile und nicht am
  Namen, deshalb überlebt sie ein Umbenennen.
- **Wandtaster auf einem Antrieb** — ein Eingang fährt ein **Gerät** in eine
  Richtung (`auf` oder `ab`). Eigene Zeile und eigene Tabelle, weil ein
  Fahrausgang gefahren und nicht geschaltet wird; eine Eingangsart gibt es
  dort nicht, die Geste *ist* die Tasterlogik. Derselbe Taster fährt denselben
  Antrieb in höchstens eine Richtung.
- **Szene** — benannter Satz von Zielzuständen, ein Ziel je Gerät. Was nicht
  darin steht, lässt sie in Ruhe. Siehe "Szenen: viele unabhängige Wünsche".
- **Zeitplan** — eine Zeit und ein Ziel: Gerät, Gruppe oder Szene. Die Zeit ist
  eine feste Uhrzeit oder ein Sonnenereignis mit Versatz, dazu die Wochentage.
  Genau ein Ziel je Zeitplan, erzwungen über einen `CHECK`; ein gelöschtes Ziel
  nimmt seinen Zeitplan mit. Siehe "Zeitpläne: eine Befehlsquelle mit einer Uhr".
- **Standort** — Breite und Länge der Anlage, eine Zeile oder keine. Ohne ihn
  gibt es keine Sonnenzeiten und damit keinen Astro-Zeitplan.

### Weitere Wörter, die in diesem Dokument vorkommen

Die Liste oben ist das, was der Nutzer anlegt. Das hier ist die Sprache der
Umsetzung — sie taucht überall auf und wird sonst nirgends eingeführt:

- **Prozessabbild** — die rohen Bytes, die in jedem Takt zum Bus hinausgehen
  und von ihm zurückkommen. Ein Ausgangsabbild und ein Eingangsabbild, beide
  eine flache Bytefolge; jede Klemme belegt darin einen Abschnitt, und
  innerhalb ihres Abschnitts liegt jeder Kanal an einer festen Stelle. Wer
  darin liest oder schreibt, arbeitet mit Byte und Bit — deshalb tut das
  außerhalb von `ha-quellen` und `ha-klemmen` niemand.
- **Zustandsabbild** — das Gegenstück nach oben: für jeden Datenpunkt der
  zuletzt gemeldete Wert, benannt statt adressiert. Der Zyklus schreibt es,
  die Bedien-Welt liest es. `None` heißt „nie gemeldet" und ist **nicht** `0`.
- **Befehlsqueue** — der einzige Weg von der Bedien-Welt in den Zyklus. Wer
  etwas schalten will, legt einen Befehl ab und wartet nicht; der Zyklus holt
  im nächsten Takt, was daliegt.
- **Echtzeit-Welt und Bedien-Welt** — die beiden Laufzeiten, zwischen denen
  die Queue vermittelt. Die eine ist ein Thread mit festem Takt, der nie
  blockieren darf; die andere ist alles übrige: Webserver, Datenbank,
  Zeitpläne. Siehe „Zwei getrennte Laufzeit-Welten".
- **Antrieb** — Sammelbegriff für alles, was fährt statt zu schalten:
  Rollladen, Markise, Tor. Zwei gegenläufige Ausgänge, eine Fahrdauer, eine
  geschätzte Position.
- **Behang** — der Panzer eines Rollladens oder das Tuch einer Markise, also
  das, was tatsächlich fährt. Fachwort aus dem Sonnenschutz; es steht überall
  dort, wo es um die Sache und nicht um das Gerät geht.
- **Fahrpaar** — die zwei gegenläufigen Ausgänge eines Antriebs, wie die
  Sicherheitsschicht sie sieht: als **ein** Gegenstand mit einer Verriegelung
  und einer Umschaltpause, nicht als zwei Ausgänge, die zufällig
  zusammengehören. Siehe „Fahrpaare".
- **Einmessen** — der Vorgang bei der Einrichtung: einen noch unbenannten
  Ausgang schalten, um zu sehen, welche Lampe im Haus angeht, und ihn danach
  benennen. Einen Einmessmodus gibt es nicht; es ist gewöhnliches Schalten
  unter einem noch nicht vergebenen Namen.
- **Referenzfahrt** — eine Fahrt bis in die Endlage. Der Motor stoppt sich
  dort an seiner eigenen Endabschaltung, und damit ist die Position wieder
  sicher bekannt, gleich wie unsicher sie vorher war.
- **Stimmigkeitstrichter** — die Prüfung, die eine Konfiguration abweist,
  bevor sie entsteht: ein Fühler an einem Bitkanal, ein Zeitplan ohne
  Standort, eine Szene, die ein Licht auf eine Position fahren will. Er prüft
  Zustände, die die Sicherheitsschicht später ohnehin ablehnen würde — nur
  eben zu einem Zeitpunkt, an dem noch jemand davorsitzt und es richtigstellen
  kann.
- **Kachel** — ein Gerät auf der Bedienseite. Die Fläche ist zugleich Anzeige
  und Schalter; ihre fünf Zustände stehen in `docs/gestaltung.md`.

---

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
│   Gruppen, Szenen, Zeitplaene, Pumpe         │
└───────────────┬─────────────────────────────┘
┌───────────────▼─────────────────────────────┐
│ SICHERHEITSSCHICHT   nichts kommt vorbei     │
│   Verriegelung, Umschaltpause,               │
│   Abschaltgrenze, Grenzwerte                 │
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
und ist später der Unterschied zwischen "ein Modul dazuschreiben" und "das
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

Das Gegenstück zum falschen `Kanal` oben hat einen Namen: die
**`Kanaladresse`**. Für den Kern ist sie eine undurchsichtige Zeichenkette,
die die Quelle beim Scan vergibt und unverändert zurückbekommt. Was dahinter
steckt — Subgerät, Byte und Bit bei EtherCAT, ein Register bei Modbus, ein
Feldname bei einem Wetterdienst —, weiß allein die Quelle. Der Kern
vergleicht Adressen, er deutet sie nie. Genau daran hängt, dass ein neuer
Klemmentyp keine Zeile im Kern kostet.

In Phase 1 existiert genau ein echter Adapter (EtherCAT) plus der Mock. Weitere
Quellen (Photovoltaik per Modbus TCP, Wetterdienst per HTTP) kommen später als
zusätzliche Adapter, ohne Eingriff in Kern oder Fachlogik.

## Geräte-Treiber-Schicht

Pro Klemmentyp ein kleines Modul, das beschreibt: wie viele Kanäle, welcher
Typ (digital/analog, Ein-/Ausgang), welche Bytes und Bits im Prozessabbild.

Ein neuer Klemmentyp — egal ob Beckhoff oder WAGO — bedeutet: **eine neue
Datei anlegen**, nichts am Kern ändern. Das Vorbild ist die HAL von QiTech
Control, die Beckhoff- und WAGO-Module nebeneinander in derselben
Abstraktion führt.

## Zwei getrennte Laufzeit-Welten

**Echtzeit-Welt:** ein Thread, fester Takt (5–10 ms; die Laufzeit fährt
5 ms). Bedient den Bus, wendet die Sicherheitsschicht an, aktualisiert das
Zustandsabbild.

Dieser Thread darf **niemals** blockieren:
- kein Warten auf HTTP
- keine Datenbankzugriffe
- keine Dateizugriffe
- möglichst keine Allokationen im Zyklus
- kein Logging im Zyklus (Ereignisse weiterreichen) — siehe „Logging" unten;
  die Zusage steht nicht nur hier, sie ist im Abhängigkeitsgraphen erzwungen

**Bedien-Welt:** Webserver, Datenbank, Automatik-Auswertung, Zeitpläne.

### Die beiden Welten sterben gemeinsam

Endet eine von beiden, endet der Prozess — mit einem Fehlercode. Das ist keine
Kosmetik, sondern die Voraussetzung dafür, dass ein Neustart durch systemd
überhaupt greift. Beide Halbtoten sind im Betrieb schon aufgetreten:

- **Zyklus tot, Webserver lebt.** Der Prozess antwortet noch, kann aber nichts
  mehr: jeder Schaltbefehl endet in "Echtzeit-Welt nimmt keine Befehle mehr
  entgegen".
- **Webserver tot, Zyklus lebt.** Ein Prozess ohne jede Bedienmöglichkeit
  bedient weiter den echten Bus. Der schlimmere der beiden Fälle.

In beiden sieht der Prozess von außen gesund aus: systemd startet ihn nicht
neu, und niemand merkt etwas, bis das Licht nicht mehr schaltet.

Umgesetzt über ein gemeinsames Lebenszeichen. Wer zuerst geht, setzt es
zurück; die andere Seite sieht das und hört ebenfalls auf. Zwei Dinge daran
sind nicht offensichtlich:

- **Kein `join` auf den Zyklus-Thread, sondern eine Frist.** Ein Zyklus, der im
  Bus hängt und nie zurückkehrt, würde ein `join` unbegrenzt aufhalten — der
  Prozess bliebe stehen, ohne noch etwas zu tun. Nach der Frist endet er
  trotzdem.
- **Kein geordnetes Schließen der HTTP-Verbindungen.** Ein WebSocket schließt
  sich von selbst nie; darauf zu warten hieße, dass ein einziger offener
  Browser das Beenden unbegrenzt aufhält. Ist der Zyklus fort, gibt es ohnehin
  nichts mehr auszuliefern.

Ein geordnetes Ende gibt es heute nicht: das Programm läuft, bis es beendet
wird. **Jede** Rückkehr aus einer der beiden Welten ist deshalb ein Fehler.

Die beiden Welten kommunizieren ausschließlich über drei Dinge, und keines
davon lässt den Zyklus warten:

1. den **Zustandsverteiler** — der Zyklus legt Abschriften hin
2. die **Befehlsqueue** — der Zyklus holt ab, ohne zu warten
3. die **Konfigurationspost** — eine geänderte Konfiguration kommt als Ganzes,
   und zwar Zuordnung, Verknüpfungen und Fahrpaare zusammen in einem
   `Konfigurationsstand`

Grund: Fällt der Bus-Zyklus länger als etwa 100 ms aus, schalten die Klemmen
ihre Ausgänge per Watchdog selbständig ab — im ganzen Haus.

### Warum das Zustandsabbild nicht unter einer Sperre liegt

Die Bedien-Welt liest den Zustand aus einem anderen Thread, während der Zyklus
hineinschreibt. Ein `Mutex<Zustandsabbild>` scheitert daran nicht, weil Sperren
teuer wären, sondern daran, **wie lange ein Leser sie hält**: ein HTTP-Handler
serialisiert und schreibt in einen Socket. Ein Browser an schlechtem WLAN
brauchte Millisekunden, und so lange stünde der Bus.

Stattdessen gibt der Zyklus seinen Zustand nie her. Er legt festgeschriebene
**Schnappschüsse** hin (`ha_kern::verteilung`), und zwar nur dann, wenn sich
wirklich ein Wert geändert hat. Vier Dinge zusammen sorgen dafür, dass er
dabei nicht blockieren kann:

- Der Leser bekommt einen eigenen `Arc` und hält **keine Sperre und keinen
  Guard**. Er darf beliebig lange brauchen.
- Veröffentlichen ist ein atomarer Zeigertausch. Er wartet höchstens für die
  Dauer weniger Atomoperationen, nie für die Dauer einer HTTP-Antwort.
- In einem stillen Haus wird gar nicht veröffentlicht.
- Der abgelöste Puffer wird wiederverwendet, wenn ihn kein Leser mehr hält —
  kein `malloc` im Takt.

**Der Zyklus ruft niemanden.** Er legt seinen Stand hin und geht weiter; die
Bedien-Welt holt ihn im festen Abholtakt (20 ms), vergleicht ihn mit dem zuletzt
gesendeten und schickt den Unterschied an die WebSocket-Clients. Der Vergleich
steht damit in der Bedien-Welt, nicht im Takt: der Zyklus weiß nicht, wie viele
Browser angeschlossen sind und ob einer langsam ist. Ausgelassene
Zwischenstände sind unschädlich — der Browser bekommt den Netto-Unterschied,
nie einen falschen Zustand.

Nachgewiesen wird das in `crates/ha-dienst/tests/langsamer_leser.rs`: Leser
halten ihren Stand 50 ms fest, während der Zyklus mit 5 ms läuft, und
`Zyklus::laengste_taktluecke` bleibt weit unter dem Watchdog.

Der nächste Termin wird deshalb fortgeschrieben und nicht nach getaner Arbeit
neu gemessen: sonst wäre die Zykluszeit "Takt **plus** Arbeitszeit" und
wanderte mit der Last. Dauert ein Schritt länger als der Takt, wird der
verlorene Takt gezählt (`Zyklus::verspaetete_takte`) und auf die Gegenwart
aufgesetzt, statt im Eiltempo aufzuholen. Bleibt dieser Zähler nicht bei
nahezu null, ist die Anlage in Watchdog-Gefahr — er gehört in die
Diagnoseansicht.

## Verknüpfungen: warum der Lichtschalter im Zyklus ausgewertet wird

Eine **Verknüpfung** verbindet einen Eingang mit einem Ausgang: der
Lichtschalter an der Wand schaltet das Licht, ohne dass jemand das Panel
anfasst. n:m — ein Schalter kann mehrere Lichter schalten, ein Licht von
mehreren Stellen schaltbar sein. Der Nutzer legt sie in der Oberfläche an.

Die Auswertung liegt im **Buszyklus** und nicht in der Bedien-Welt. Das ist
eine bewusste Ausnahme von "der Zyklus hält keine Fachlogik", und sie hat
zwei Gründe:

- **Verfügbarkeit.** In der Bedien-Welt hänge der Lichtschalter an der
  Tokio-Laufzeit. Ein Import, ein Export, ein langsamer Browser belegen die
  Arbeitsfäden — und der Schalter tut nichts. Das wäre nicht einmal ein
  Absturz: das gemeinsame Lebenszeichen fällt nicht, systemd sähe einen
  gesunden Prozess, und niemand merkte es, bis jemand drückt. Der Wandschalter
  ist aber gerade das, was man benutzt, wenn das Panel nicht geht.
- **Kurze Flanken.** Der Abholtakt der Bedien-Welt liegt bei 20 ms. Drücken
  und Loslassen innerhalb eines Fensters landen im selben Schnappschuss und
  sehen aus wie "nichts passiert". Der Zyklus sieht bei 5 ms jeden Takt.

Der Preis bleibt klein, weil die Regel abgeschlossen ist: zwei Werte
vergleichen, bei einer Flanke einen Befehl erzeugen. `ha_kern::verknuepfung`
kennt keine Geräteart, keine Rolle, keinen Raum und keine Uhr — nur
`DatenpunktId` und `Wert`. Im Takt wird nur gelesen und verglichen; allokiert
wird allein bei einer echten Flanke.

**Eine Verknüpfung ist eine Befehlsquelle, kein zweiter Weg.** Was sie
erzeugt, geht in dieselbe Befehlsqueue wie ein Druck aufs Panel und von dort
durch `Sicherheitsschicht::anwenden`. Der Zyklus hält dafür eine eigene
Abschrift des `Absender` und holt den Befehl im nächsten Takt selbst wieder
ab — das kostet 5 ms und erhält dafür die Zusage, dass es genau eine
Einmündung in die Sicherheitsschicht gibt.

Fachlich ist sie **Handbedienung** (Stufe 2 der Prioritätenordnung) und keine
Automatik: ein Mensch drückt, nichts entscheidet von selbst.

### Warum das Umschalten ein eigener Befehl ist

Ein Wandschalter kennt keinen Zielzustand, nur "das Gegenteil von jetzt".
`Befehl::Umschalten` wird deshalb erst **beim Anwenden** aufgelöst, in der
Reihenfolge der Queue, dort wo der Sollzustand liegt. Würde die Auswertung das
Gegenteil selbst ausrechnen, rechnete sie gegen einen Stand, der bis zum
Anwenden schon ein anderer sein kann — Panel und Wand hoben sich dann
gegenseitig auf, statt einander zu folgen. Nebenbei muss die Auswertung den
Sollzustand so gar nicht sehen.

### Warum eine Flanke zwei bekannte Werte braucht

Ausgewertet wird nur der Übergang von einem bekannten zu einem anderen
bekannten Wert. Alles andere fällt auf die sichere Seite, und daran hängen
drei Zusagen, die sonst einzeln gebaut werden müssten:

- **Beim Start** ist jeder Eingang unbekannt. Sonst legte jeder Neustart jedes
  Licht um, dessen Schalter gerade geschlossen ist.
- **Nach einer Busstörung** hat `bus_gestoert` das Zustandsabbild geräumt.
  Die Rückkehr des Busses erzeugt damit keine Geisterflanke.
- **Nach einer Umkonfiguration** ist das Gedächtnis neu und leer:
  Konfigurieren schaltet nie ein Licht.

Das Gedächtnis steht dabei je **Eingang**, nicht je Verknüpfung — sonst
bräuchte die erste Verknüpfung eines Tasters die Flanke auf, und die
Wechselschaltung schaltete nur das erste Licht.

### Wandtaster auf Antrieben

Ein Fahrausgang wird gefahren und nicht geschaltet — die Sicherheitsschicht
weist einen Schaltbefehl darauf ab, und der Stimmigkeitstrichter lässt eine
gewöhnliche Verknüpfung darauf gar nicht erst entstehen. Verknüpft wird deshalb
nicht Kanal auf Kanal, sondern **Eingang auf Gerät, mit Richtung**; was daraus
entsteht, ist ein `Befehl::Fahren` und geht denselben Weg wie jeder andere:
Befehlsqueue, Sicherheitsschicht.

Ein zweigeteilter Taster hat keine Stop-Taste. Die Regel lautet deshalb:

| Zustand | Antippen | Gedrückthalten |
|---|---|---|
| Antrieb steht | fährt bis zur Endlage | fährt, solange gehalten wird |
| Antrieb fährt | hält an, egal welche Taste | hält an; weiter halten tut nichts mehr |

**Ob ein Druck ein Tipper oder ein Halten war, steht erst beim Loslassen
fest.** Genau diese Lage hat das Panel auch — `pointerdown` sagt nicht, was
gemeint ist —, und sie wird an der Wand genauso aufgelöst wie dort: beim
Drücken geht sofort der **getastete** Befehl, begrenzt auf die Totmannfrist;
solange die Taste liegt, wird er nachgeschickt; und die zweite Flanke
entscheidet nachträglich, was es war. Die zweite Flanke ist damit nicht das
Problem, sondern die Lösung — sie ist das `pointerup`.

| | Panel | Wandtaster |
|---|---|---|
| Anfang | `pointerdown` | steigende Flanke |
| Nachschub | alle 200 ms, solange der Finger liegt | alle 100 ms, solange der Eingang `true` meldet |
| kurzes Ende | `pointerup` unter 250 ms | fallende Flanke unter 250 ms |
| Ende ohne Ereignis | Tab weg, Netz weg | Klemme weg, Bus gestört |

Die Beweislage ist am Eingang sogar besser. Am Panel muss `nachschubErlaubt`
fünf Dinge positiv nachweisen, weil das Loslassen über einen Browser nie
ankommen kann; am Eingang ist der Nachweis der Wert selbst, in jedem Takt
frisch — und **unbekannt ist bereits nicht `true`**. Deshalb werden drei Fälle
unterschieden und nicht zwei: `Digital(false)` ist ein beobachtetes Loslassen,
alles andere ist keines. Bei unbekanntem Wert verfällt die Geste, es wird
*nichts* gesendet, und der ausbleibende Nachschub hält den Antrieb an. Ein
durchfahrender Befehl an dieser Stelle wäre eine Fahrt bis zur Endlage, die
niemand befohlen hat.

Die Auskunft „fährt der Antrieb gerade?" hat allein die Sicherheitsschicht —
während der Umschaltpause fließt kein Strom, und die Abschaltgrenze beendet
eine Fahrt, ohne dass es sonst jemand erfährt. Sie wird als Frage in die
Auswertung hineingereicht, wie der Ausgabeweg hinaus; `ha-kern` lernt dadurch
keine Sicherheitsschicht kennen. Gefragt wird nach dem **Antrieb** und nicht
nach dem Taster: ein Druck an der Wand stoppt auch eine Fahrt, die am Panel
begonnen hat.

Anders als beim Umschalten wird diese Entscheidung **nicht** in die
Sicherheitsschicht verlegt, obwohl die Auskunft dabei einen Takt alt wird. Dort
war die Falschheit systematisch — zwei Bedienstellen hoben sich gegenseitig
auf —, hier ist sie das Zusammentreffen zweier Ereignisse im selben
5-ms-Fenster, und beide Ausgänge sind vertretbar. Vor allem aber hängt der
**Rest der Geste** an der Entscheidung: entschiede die Sicherheitsschicht still
auf Halt, liefe der Nachschub weiter und der Antrieb nach dem Stoppen wieder
an. Sie müsste dafür die ganze Geste samt Antippgrenze führen — sie erzwingt
Grenzen, sie steuert nicht.

### Was eine Verknüpfung nicht überlebt

Einen toten Prozess. Bis systemd neu gestartet hat, geht nichts — und während
einer Busstörung wird nicht ausgewertet, weil es keine frischen Eingangswerte
gibt. Da sind die Ausgänge über den Klemmen-Watchdog ohnehin abgefallen. Ein
Schalter, der wirklich immer geht, müsste an der Steuerung vorbei verdrahtet
sein.

## Gruppen: ein Befehl je Gerät, und kein zweiter Weg

Eine **Gruppe** ist ein Name über mehreren Geräten, gemeinsam bedienbar. n:m —
ein Gerät darf in mehreren Gruppen stehen. Der Nutzer legt sie in der
Oberfläche an.

Was eine Gruppenbedienung erzeugt, sind **gewöhnliche Befehle, einer je
Mitglied**, und sie gehen durch dieselbe Befehlsqueue wie ein Druck aufs Panel.
Eine Gruppe ist damit eine Befehlsquelle wie eine Verknüpfung oder die
Positionsschätzung, und kein zweiter Weg: es gibt weiterhin genau eine
Einmündung in die Sicherheitsschicht.

**`ha-kern`, `ha-sicherheit` und `ha-laufzeit` wissen von Gruppen nichts.** Sie
mussten für diesen Auftrag nicht angefasst werden, und das ist der Punkt.

### Warum es keinen Sammelbefehl gibt

Der naheliegende Gegenentwurf wäre ein `Befehl::Gruppe`, den die
Sicherheitsschicht auffächert. Der ginge genau falsch herum. `Befehl` ist
bewusst nicht `non_exhaustive`, damit eine neue Variante dort eine Entscheidung
erzwingt — und die Entscheidung wäre, dass `ha-sicherheit` Mitgliedschaften
auflöst. Damit wäre „diese fünf Rollladen heißen Südseite" eine Angelegenheit
der Sicherheitsschicht geworden. Sie kennt `DatenpunktId` und `Fahrpaar` und
soll nichts weiter kennen; sie erzwingt Grenzen, sie steuert nicht.

Aufgefächert wird deshalb in `ha-geraete` (`Gruppe`), abgesetzt in `ha-api` über
**dieselbe** Funktion, die auch ein einzelnes Gerät absetzt (`befehl_senden`) —
mit denselben drei Vorprüfungen: am Bus, kein Eingang, kein Fahrausgang. Kein
Weg, den es nicht schon gab.

Dass sich ein zweiter Weg auch gar nicht **hinschreiben** ließe, steht unter
„Warum das Schreibrecht nur über ha-sicherheit geht": `ha-api` und `ha-geraete`
können kein `Schreibrecht` herstellen. Zu vermeiden war allein, dass die
Sicherheitsschicht von Gruppen erfährt.

### Gleichzeitigkeit kostet nichts

`Zyklus::schritt_um` leert die Queue mit `while let Some(...)` — **alle**
anliegenden Befehle im selben Takt, vor demselben Schreiben ins Prozessabbild.
Zehn Rollladen sind zehn `anwenden`-Aufrufe in einem 5-ms-Fenster und gehen in
einem Rahmen auf den Bus. Ein Sammelbefehl könnte das nicht besser. Nach oben
begrenzt die Anlage selbst: mehr Mitglieder als Kanäle am Bus gibt es nicht.

Nachgewiesen wird das in
`crates/ha-dienst/tests/rollladen.rs`, `mehrere_befehle_im_selben_takt_bestromen_nie_beide_richtungen`
— im schlimmsten Fall, den eine Gruppe erzeugen könnte: zwei gegenläufige
Befehle auf denselben Antrieb ohne einen Takt dazwischen. Es gilt der letzte,
und beide Richtungen sind nie zugleich bestromt.

Das **Totmannprinzip** übersteht das Auffächern unverändert: jedes Mitglied
bekommt seine eigene `Hoechstdauer`, und die Frist gilt je Fahrpaar in
`ha-sicherheit`. Bleibt der Nachschub aus, stehen alle.

### Gemeinsam bedienbar ist nur, was alle Mitglieder können

`Gruppe::schaltbar` verlangt, dass **jedes** Mitglied schaltbar ist,
`Gruppe::fahrbar` dasselbe für fahrbar. Eine gemischte Gruppe bietet damit
nichts an. Die Alternative — jeder Befehl wirkt auf die passenden Mitglieder,
der Rest wird übersprungen — wäre eine Taste, die für die Hälfte der Gruppe
lautlos nichts tut, und das ist schlechter als keine Taste. Wer beides will,
legt zwei Gruppen an.

Geprüft wird das **vor** der Schleife: eine gemischte Gruppe setzt gar nichts
ab statt die Hälfte. Ein halb ausgeführter Gruppenbefehl ließe die Anlage in
einem Zustand stehen, den niemand befohlen hat.

Nach außen ist das ein **409**: der Antrag ist wohlgeformt, und was ihm
entgegensteht, ist die Konfiguration — dieselbe Sorte Antwort wie beim
Stimmigkeitstrichter.

### Ein Mitglied hält die übrigen nicht auf

Fehlt die Klemme eines Mitglieds, geht der Befehl trotzdem an alle übrigen, und
die Antwort nennt die Ausgelassenen samt Grund. Nur wenn **nichts** hinausging,
ist es ein Fehler. Sonst täte „Alle Rollladen ab" gar nichts, weil im Keller
eine Klemme aus ist.

Übersprungen wird dabei nie aus einem Sicherheitsgrund. Was die
Sicherheitsschicht ablehnt, lehnt sie später im Zyklus ab, für jedes Mitglied
einzeln — genauso wie bei einem einzelnen Gerät.

### Keine eigene Stimmigkeitsregel

Der Trichter prüft Zustände, die die Sicherheitsschicht später ablehnen würde.
Eine Gruppe erzeugt gewöhnliche Befehle auf gewöhnliche Geräte, und jeder davon
ist über sein Gerät schon abgedeckt. Gruppen stehen deshalb **nicht** im
`Stand` — der entsteht bei jedem Schreibvorgang zweimal, und was niemand liest,
soll auch niemand laden.

Aus demselben Grund braucht eine Gruppenänderung kein `stand_erneuern`:
Zuordnung, Verknüpfungen und Fahrpaare ändern sich dabei nicht.

### Zentralbefehle werden abgeleitet, nicht gespeichert

„Alle Lichter" und „Alle Rollladen" sind **kein** Datensatz: keine Gruppe mit
einem Haken „zentral", keine eigene Tabelle, keine Migration. Sie sind eine
Feststellung — alles im Haus, was schaltbar ist, beziehungsweise alles, was
fahrbar ist.

Der Grund ist der Fehlerfall. Eine gespeicherte Liste veraltet: der Nutzer hängt
eine Lampe dazu, sie fehlt im Zentralbefehl, und niemand merkt es, bis das Haus
beim Weggehen nicht dunkel wird. Das ist dieselbe Trennung wie unter „Wie die
Zuordnung entsteht" — was der Nutzer über seine Installation weiß, gehört in die
Oberfläche; was am Bus hängt, ist keine Konfiguration, sondern eine
Feststellung.

Eine **Gruppe** bleibt daneben sinnvoll und ist nicht dasselbe: sie ist der
Ausschnitt, den der Nutzer wählt („Südseite"). Der Zentralbefehl ist die
Gesamtheit, die er nicht wählt.

Technisch ist er trotzdem eine `Gruppe` — nur kommt die Mitgliedschaft aus einem
Filter über `Geraeteart::schaltbar` beziehungsweise `fahrbar` statt aus
`gruppe_geraet`. Danach läuft alles gleich: ein Befehl je Gerät, dieselbe Queue,
dasselbe `befehl_senden`. Ein eigener Typ wäre ein zweiter Weg dort, wo es
keinen zweiten geben soll. Der Satz ist durch den Filter von Bauart her
einheitlich, die Gemischt-Regel kann also gar nicht greifen, und ein Sensor
fällt heraus, weil er weder schaltbar noch fahrbar ist.

**Es gibt kein `GET /api/zentral`.** Was dazugehört, sagt `GET /api/geraete` je
Zeile über `schaltbar` und `fahrbar` — dieselbe Eigenschaft, aus der der Filter
liest. Ein zweiter Weg dafür wäre eine zweite Stelle, an der entschieden wird,
was dazugehört, und zwei solche Stellen laufen auseinander.

Aufgefächert wird im **Backend** und nicht im Browser: N einzelne Anfragen aus
der Oberfläche hießen, dass eine verlorene Anfrage das halbe Haus stehen ließe.

Ein Zentralfahrbefehl ist immer ein **durchfahrender** (`Hoechstdauer::Voll`).
Eine Ziehgeste hat kein Gedrückthalten, und ein getasteter Befehl ohne
jemanden, der ihn nachschickt, endete nach 300 ms wie ein Wackelkontakt. Dass
eine solche Fahrt sich anhalten lassen muss, trägt der zentrale Halt in
`docs/gestaltung.md`.

## Szenen: viele unabhängige Wünsche

Eine **Szene** ist ein benannter Satz von Zielzuständen, per Knopf abrufbar —
„Fernsehen": Deckenlicht aus, Stehlampe an, Rollladen auf 80 %. Ein Ziel je
Gerät, erzwungen über den Primärschlüssel: zwei wären zwei Befehle in derselben
Queue, und welcher gälte, entschiede ihre Reihenfolge.

Der Weg nach unten ist derselbe wie bei Gruppen und Zentralbefehlen: ein Befehl
je Schritt, dieselbe Queue, dasselbe `befehl_senden`. Neu ist nur, dass die
Befehle **ungleichartig** sind — `Schalten` für ein Licht, `FahrenNach` für
einen Antrieb. Welcher entsteht, entscheidet `ha_geraete::Ziel`.

### Warum ein schadhafter Schritt nicht die ganze Szene kostet

Das ist der Unterschied zur Gruppe, und er ist fachlich. Bei einer Gruppe ist
**ein** Wunsch an viele gerichtet; ihn zur Hälfte auszuführen ließe die Anlage
in einem Zustand stehen, den niemand befohlen hat, und deshalb setzt eine
gemischte Gruppe gar nichts ab. Eine Szene ist eine Liste **unabhängiger**
Wünsche: „Abend" soll die Lichter machen, auch wenn ein Rollladen darin
inzwischen ein Licht geworden ist.

`Szene::befehle` liefert deshalb je Schritt ein eigenes Ergebnis, und `ha-api`
entscheidet über jedes einzeln — und meldet die übrigen, wie bei einem Gerät
ohne Kanal.

### Was nicht in der Szene steht, bleibt in Ruhe

Eine Szene stellt her, was in ihr steht, und rührt den Rest nicht an. Ohne
diesen dritten Zustand — „nicht in der Szene", neben „an" und „aus" — müsste
jede Szene das ganze Haus beschreiben, und jedes neue Gerät müsste in jede
Szene nachgetragen werden.

### Die unbekannte Position wird hier vorher geprüft

Ein `Befehl::FahrenNach` auf einen Antrieb ohne bekannte Position wird im Zyklus
verworfen — dort, wo niemand hinsieht (siehe „Ein abgelehnter Befehl wird nur
gezählt, nicht erklärt" in `docs/phasen.md`). Beim **einzelnen** Gerät ist das
vertretbar, weil die Oberfläche vorher sperrt und den Grund hinschreibt: der
Finger kommt gar nicht erst an den Schieber.

Eine Szene hat diesen Schutz nicht. Ein Knopf steht für N Geräte, und ein
Schritt, der wortlos verschwindet, ist genau das, was eine Szene tückisch macht
— sie tut ja etwas, also fällt niemandem auf, dass sie weniger tut als sie
verspricht. `szene_abrufen` prüft die Position deshalb vorher und meldet den
Schritt als übersprungen.

Der Preis ist, dass diese Position aus dem Schnappschuss kommt und bis zu einen
Abholtakt (20 ms) alt ist. Das ist die richtige Seite des Irrtums: im
schlimmsten Fall steht „nicht ausgeführt" an einem Schritt, der gerade eben
ausführbar geworden wäre — statt dass er stillschweigend ausbleibt.

### Die Stimmigkeitsregel dazu

Ein Szenenschritt muss zur Art seines Geräts passen: eine Position auf einem
Licht ginge beim Abruf ins Leere. Geprüft wird wie überall der **Zustand** nach
dem Schreiben, nicht der Vorgang — deshalb greift die Regel auch für den Import
einer von Hand bearbeiteten Sicherung, für den sie niemand geschrieben hat.

Dafür stehen die Szenenschritte im `Stand`, Gruppen dagegen nicht. Der
Unterschied ist nicht Willkür: eine Gruppe erzeugt gewöhnliche Befehle auf
gewöhnliche Geräte, und jeder davon ist über sein Gerät schon abgedeckt. Ein
Szenenschritt trägt ein **Ziel**, und ob das zur Art passt, sagt niemand sonst.

### Die Prioritätenordnung, soweit es sie gibt

`docs/regeln.md` stellt Szenen unter die Handbedienung und die Automatik auf Stufe 3.
Was davon heute wirklich erzwungen wird, steht hier — der Rest ist eine Zusage,
die das System noch nicht einhält, und sie gehört nicht als Behauptung ins
Dokument.

**Erzwungen wird ein Fall, und es ist der, der im Alltag vorkommt:** ein
Zeitplan fährt einen Antrieb nicht an, der gerade wirklich fährt. Gefragt wird
nach dem **Strom** und nicht nach dem Befehl — während der Umschaltpause fließt
keiner, und eine abgelaufene Abschaltgrenze beendet eine Fahrt, ohne dass es
sonst jemand erfährt. Der Ort dafür ist die Bedien-Welt (`ha_api::zeitplan`) und
nicht die Sicherheitsschicht: die erzwingt Grenzen, sie steuert nicht.

**Nicht erzwungen wird alles Übrige.** Eine Szene, die ein Mensch abruft,
übersteuert einen Zeitplan von vor zehn Minuten; ein Zeitplan übersteuert eine
Szene von vor zehn Minuten. Es gibt kein Gedächtnis „von Hand bedient, deshalb
heute keine Automatik mehr" — das wäre eine eigene Regel mit eigener Frist und
gehört in einen eigenen Auftrag, falls der Bedarf entsteht.

Ein Rang **am Befehl** wäre der naheliegende Gegenentwurf und trägt nicht: dann
müsste die Sicherheitsschicht Ränge vergleichen und dafür wissen, wer wann
zuletzt von Hand bedient hat. Sie kennt `DatenpunktId` und `Fahrpaar` und soll
nichts weiter kennen.

## Zeitpläne: eine Befehlsquelle mit einer Uhr

Ein **Zeitplan** fährt ein Gerät, eine Gruppe oder eine Szene zu einer Zeit —
zu einer festen Uhrzeit oder nach Sonnenauf- und -untergang, mit Versatz in
Minuten, an wählbaren Wochentagen.

Der Weg nach unten ist derselbe wie bei Gruppen und Szenen: gewöhnliche
Befehle, gebaut von derselben Fachlogik, die auch ein Fingerdruck benutzt, und
abgesetzt über dasselbe `befehl_senden` mit denselben drei Vorprüfungen. Ein
Zeitplan hat keinen eigenen Befehl, keine eigene Queue und keine Ausnahme in
der Sicherheitsschicht.

### Ein Takt und kein Wecker

Der Taktgeber (`ha_api::zeitplan::takten`) sieht **jede Sekunde** nach, was
fällig ist. Ein Wecker wäre der naheliegende Gegenentwurf und hat eine
Eigenschaft, die ihn ausschließt: er müsste bei jeder Änderung neu gestellt
werden — anlegen, ändern, aussetzen, Uhr umstellen, Standort eintragen. Vergißt
eine dieser Stellen ihn, bleibt ein Zeitplan stumm, und das fällt erst am Abend
auf.

Der Takt hat diese Stellen nicht. Er kostet eine kleine Abfrage je Sekunde und
je Zeitplan eine Umrechnung von Ortszeit; bei zwanzig Zeitplänen sind das
Mikrosekunden. Eine Uhrzeit ist außerdem keine Flanke: eine Sekunde
Ungenauigkeit an einem Rollladen, der zwanzig Sekunden fährt, merkt niemand.
Deshalb liegt die Auswertung in der Bedien-Welt und nicht im Buszyklus — anders
als bei den Verknüpfungen, wo ein Tastendruck 20 ms nicht überlebt.

### Nie zweimal dieselbe Auslösung

`zeitplan.zuletzt_ausgeloest` trägt den **Zeitpunkt der Auslösung** und nicht
den des Ausführens: dort steht 20:00 und nicht 20:03. Verglichen wird eine
Auslösung mit sich selbst, und die Regel ist damit strenger als „nie zweimal am
selben Tag" — sie trägt auch durch die Nacht, in der es 02:30 zweimal gibt, ohne
dass irgendwo eine Sonderregel für diesen Tag stünde.

### Nachgeholt wird eine Stunde lang

Der häufigste Grund fürs Verpassen ist ein Neustart: ein Update, ein
Stromausfall, ein Rechner, der eine Minute nach den Klemmen hochkommt. Wer um
20:00 die Rollladen zufahren lässt und um 20:20 einen laufenden Rechner hat, will
sie zu haben.

Aber eine Absicht verfällt. Um drei Uhr nachts ist dieselbe Fahrt keine
Erfüllung des Zeitplans mehr, sondern eine Überraschung — und zwar eine, die
niemand beobachtet. `NACHHOLFENSTER` steht deshalb auf einer Stunde, fest im
Programm: eine Einstellung dafür änderte nur an den Extremen etwas und kostete
den Nutzer eine Entscheidung, die er ohne Anschauung treffen müsste. Eine
nachgeholte Auslösung sagt in der Meldung, dass sie eine ist.

### Was von selbst vergeht, und was nicht

Ging **nichts** hinaus, entscheidet der Grund, ob die Auslösung verbraucht ist:

| Grund | vergänglich | was daraus folgt |
| --- | --- | --- |
| Klemme nicht am Bus | ja | kein Vermerk, keine Meldung — der nächste Takt versucht es wieder |
| Echtzeit-Welt nimmt nichts an | ja | ebenso |
| Antrieb fährt gerade | ja | ebenso; die Handbedienung hat Vorrang, nicht das letzte Wort |
| Position unbekannt | nein | Vermerk und eine Meldung |
| Gruppe gemischt, Art passt nicht | nein | Vermerk und eine Meldung |

Ohne diese Unterscheidung hätte ein dauerhaft aussichtsloser Zeitplan eine
Stunde lang jede Sekunde dasselbe gemeldet — dreitausend gleiche Zeilen im
Meldungsstapel für ein Ergebnis, das feststeht. Und ohne die andere Hälfte wäre
eine Klemme, die zehn Sekunden später zurückkommt, eine verlorene Auslösung.

### Heute aussetzen: die Grenze liegt zwischen zwei Auslösungen

„Heute aussetzen" überspringt die **nächste** Auslösung. Gespeichert wird dafür
die übernächste (`ausgesetzt_bis`), und damit endet „heute" dort, wo es fachlich
endet: ein Zeitplan um 23:50, um 23:00 ausgesetzt, greift nicht zehn Minuten
später wieder. Mitternacht kommt in der Rechnung nicht vor.

Es steht in der Datenbank und nicht im Arbeitsspeicher — wer samstags abends
aussetzt und um 19 Uhr ein Update einspielt, will nicht um 20 Uhr die Rollladen
zufahren sehen. In der **Sicherung** steht es dagegen nicht: es ist eine
Bedienung von heute abend und keine Konfiguration, wie die Antriebsposition eine
Beobachtung ist.

**Abgeschaltet ist etwas anderes.** Das eine ist eine Einstellung in der
Konfiguration und gilt, bis jemand sie zurücknimmt; das andere endet von selbst.
Sie dürfen nicht gleich aussehen, und der deutlichste Unterschied ist ein
anderer Ort — siehe `docs/oberflaeche.md`.

### Die Sonne rechnet die Anlage selbst

`ha_geraete::astro` rechnet Sonnenauf- und -untergang nach dem Verfahren des
NOAA Solar Calculator: achtzig Zeilen Formeln, keine Fremdabhängigkeit, kein
Netz, unter einer Minute genau bei unseren Breiten. Polartag und Polarnacht
liefern **kein** Ergebnis statt eines geratenen — eine erfundene Uhrzeit würde
einen Rollladen bewegen.

Der Anker ist bewußt der **Ortsmittag** und kein Datum: ein Kalendertag ist ohne
Zeitzone kein Zeitraum. Wer den Anker liefert, hat die Zeitzonenfrage schon
beantwortet, und in der Rechnung kommt sie nicht mehr vor.

### Die Ortszeit ist ein Port, keine Rechnung

Ein Zeitplan um 20:00 meint 20 Uhr **hier**, und im Sommer ist das ein anderer
Augenblick als im Winter. Welcher, weiß allein die Zeitzonendatenbank des
Betriebssystems — sie kennt die Umstellungstermine und wird gepflegt, auch wenn
sich ein Gesetzgeber umentscheidet.

Diese Auskunft steht deshalb als Port in `ha_geraete::ortszeit` (`Ortszeit`),
beantwortet wird sie von SQLite über `strftime(..., 'localtime')` und
`strftime('%s', ..., 'utc')`, und verdrahtet wird beides in `ha-api` — dieselbe
Stelle und derselbe Grund wie bei den Fahrpaaren: `ha-konfiguration` kennt
`ha-geraete` nach dem Abhängigkeitsgraphen nicht.

Eine Bibliothek dafür wäre eine zweite Quelle derselben Wahrheit, eine eigene
Rechnung mit „letzter Sonntag im März" eine dritte. Selbst gerechnet wird allein,
was **ohne** Zeitzone stimmt: Wochentag, Vortag, Folgetag. Ein Kalendertag hat
keine Sommerzeit.

**Steht die Zeitzone des Rechners falsch, ist jeder Zeitplan falsch.** Deshalb
nennt `GET /api/standort` die Ortszeit der Anlage samt Versatz, und die
Oberfläche zeigt sie an. Wer dort UTC+0 liest, weiß sofort Bescheid, statt es
daran zu merken, dass die Rollladen zwei Stunden zu früh fahren.

Die Umstellungsnächte werden gegen eine **Attrappe** mit den Regeln
Mitteleuropas geprüft und nicht gegen die Zeitzone des Rechners, auf dem der
Test zufällig läuft.

### Die Stimmigkeitsregel dazu

Zeitpläne stehen im `Stand`, Gruppen weiterhin nicht — aus demselben Grund wie
die Szenenschritte: ein Zeitplan trägt eine **Handlung**, und ob die zur Art
seines Ziels passt, sagt niemand sonst. Wer aus einem Rollladen ein Licht macht,
lässt einen Zeitplan zurück, der jeden Abend lautlos nichts tut — tückischer als
eine Szene, denn niemand steht daneben, wenn er ausbleibt. Dazu die zweite
Regel: ein Zeitplan nach der Sonne ohne Standort löst nie aus.

Die Gruppe hinter einem Zeitplan wird **nicht** geprüft: dafür müssten die
Mitgliedschaften im `Stand` stehen. Ob eine Gruppe gemischt ist, sagt ohnehin
ihre eigene Zeile in der Konfiguration, und die Zeitplanliste sagt es an ihrem
Zeitplan noch einmal.

## Fahrpaare: woher die Sicherheitsschicht von zwei Richtungen weiß

Die Richtungsverriegelung muss beim Schreiben ins Prozessabbild greifen, also
in `ha-sicherheit`. Diese Schicht kennt aber keine Geräte — das Gerätemodell
liegt über ihr, und `ha-sicherheit` hängt allein von `ha-kern` ab. Woher weiß
sie dann, dass zwei bestimmte Datenpunkte gegenläufig sind?

**Die Paare reisen im Konfigurationsstand mit**, wie die Verknüpfungen. Ein
`Fahrpaar` (`ha_kern::fahrpaar`) ist genau das, was von einem Rollladen übrig
bleibt, wenn man abzieht, was die Sicherheitsschicht nichts angeht: zwei
`DatenpunktId` und eine Höchstdauer. Keine Geräteart, keine Rolle, kein Raum.
Gebaut werden sie in `ha-api`, wo Gerätemodell und Konfiguration ohnehin
zusammenkommen — `ha-konfiguration` führt Art und Rollen nur als Text und
deutet ihn nicht.

Der naheliegende Gegenentwurf — der **Fahrbefehl** bringt beide Datenpunkte
selbst mit — trägt nicht: dann kennte die Schicht das Paar nur, solange ein
Fahrbefehl vorliegt, und ein gewöhnliches `Befehl::Schalten` auf einen der
beiden Ausgänge ginge an der Verriegelung vorbei. Vom Panel, aus einer
Verknüpfung, beim Einmessen unter der Kanaladresse. Die Verriegelung muss eine
Eigenschaft der **Datenpunkte** sein, bekannt bevor irgendein Befehl eintrifft.
Deshalb weist die Schicht `Schalten` und `Umschalten` auf einem Datenpunkt, der
zu einem Paar gehört, ausdrücklich ab.

Verriegelt wird nicht durch eine Prüfung, sondern durch einen Typ: je Paar
führt die Schicht **eine** befohlene Richtung und keine zwei Sollwerte. „Beide
zugleich" ist damit kein Fehler, den ein Test finden müsste, sondern ein
Zustand, der sich nicht hinschreiben lässt.

Weil die Paare schon beim **Anlauf** aus der Datenbank kommen und nicht erst
mit der ersten Umkonfiguration, gilt das ab dem ersten Takt.

### Dieselbe Auskunft gilt schon beim Konfigurieren

Eine Ablehnung im Zyklus ist eine Ablehnung, die niemand sieht: die Anlage
nimmt den Befehl an, führt ihn nicht aus, und der Bediener sucht den Fehler in
der Verkabelung. Was die Sicherheitsschicht später ablehnen würde, soll
deshalb gar nicht erst entstehen.

Der erste Anlauf dazu waren Einzelprüfungen an den Stellen, an denen es
auffiel: die Verknüpfung auf einen Fahrausgang, das Licht auf einem
Fahrausgang, der Schaltbefehl aus der Kanalliste, der Import einer Sicherung.
Vier Türen, vier Fundstellen — und zwei weitere, die noch offen standen: einen
Antrieb auf einem schon verknüpften Ausgang anlegen, und einem Antriebsausgang
den Namen lösen (`geraet_datenpunkt` hängt mit `ON DELETE CASCADE` an
`zuordnung`, der Antrieb verlor dabei stillschweigend eine Richtung).

Sieben Wege in denselben Zustand, jeder einzeln gefunden. Der achte wäre auch
vergessen worden.

### Der Stimmigkeitstrichter

Stattdessen prüft eine Regel den **Zustand**, der nach einem Schreibvorgang
dasteht — nicht den Vorgang. `ha_konfiguration::Konfiguration::schreiben` ist
der einzige schreibende Weg, und er läuft immer gleich ab:

```
SAVEPOINT → Aenderung → Stand abnehmen → RELEASE | ROLLBACK
```

Damit gilt die Regel auch für den Schreibweg, den noch niemand geschrieben
hat. Der Import ist kein Sonderweg mehr, sondern derselbe Weg wie jeder andere.

Geprüft wird in `ha_api::stimmigkeit`: keine Verknüpfung auf einem
Fahrausgang, kein Gerät auf dem Ausgang eines fremden Antriebs, kein Ausgang in
zwei Antrieben, kein Gerät ohne die Rollen seiner Art. Die letzte Regel hat
niemand für das Lösen eines Namens geschrieben — sie fängt es trotzdem, und
das ist der ganze Punkt.

**Warum die Regel oben liegt.** Sie muss Geräteart und Rolle deuten;
`ha-konfiguration` führt beide als Text und kennt `ha-geraete` nach dem
Abhängigkeitsgraphen unten nicht. Sie kommt deshalb beim Öffnen als
**Pflichtangabe** herein — aus demselben Grund wie die Fahrpaare in der
Ausstattung des Zyklus: was optional ist, wird vergessen.

**Warum roher Sicherungspunkt statt `Transaction`.** Ein `Transaction` von
rusqlite leiht die Verbindung aus, und dann ließe sich der Änderungsschritt
nicht mehr aufrufen. Als reines SQL hält niemand eine Ausleihe, und jeder
vorhandene Methodenrumpf bleibt unverändert: `self.verbindung.execute(...)`
nimmt am offenen Sicherungspunkt teil, ohne davon zu wissen.

**Warum nur neue Verstöße abgewiesen werden.** Ein Stand aus einem älteren
Programmstand kann bereits einen Verstoß enthalten. Wiese der Trichter ihn hart
ab, schlüge jeder weitere Schreibvorgang fehl — der Nutzer benennt einen Raum
um und bekommt eine Meldung über eine Verknüpfung, mit der er nichts zu tun
hat. Er käme aus seiner Konfiguration nicht mehr heraus, auch nicht, um die
Altlast aufzuräumen. Verglichen wird über `Verstoss::kennung` aus den
beteiligten Zeilennummern, **nie** über den Meldungstext: sonst gälte eine
Altlast nach einer Umbenennung als neu.

Geduldete Verstöße stehen unter `GET /api/konfiguration/stimmigkeit`. Einer,
den niemand sieht, liegt jahrelang herum und fällt erst auf, wenn ein Backup
daran scheitert.

**Was außerhalb bleibt.** Der Schaltbefehl auf einen Fahrausgang, geprüft in
`rest::befehl_senden`. Ein Befehl schreibt nichts in die Konfiguration; er
stellt keinen Zustand her, den man abnehmen könnte. Was der Trichter prüft,
ist der Bestand — was dort geprüft wird, ist ein Vorgang.

Nach außen ist das trotzdem **dieselbe Sorte Antwort**: der Antrag ist
wohlgeformt, und was ihm entgegensteht, ist die Konfiguration. Beides
beantwortet die API mit **409**, der Trichter über
`KonfigFehler::StandUnstimmig` und der Befehlsweg über
`rest::Fehler::Entgegenstehend`. Für die Oberfläche ist „geht wegen deiner
Konfiguration nicht" eine Lage und nicht zwei; sie darf nicht mal 400 und mal
409 sein. Dass der Kode am Typ hängt und nicht an der Aufmerksamkeit des
nächsten Aufrufers, ist Absicht.

400 bleibt dem vorbehalten, was am **Antrag** selbst nicht stimmt: eine
unbekannte Geräteart, eine Rolle, die es nicht gibt, eine Abschaltgrenze von null.

Dieselbe Regel gilt für die Fachfehler aus `ha-geraete` (`rest::geraete_kode`).
„Ein Gerät der Art Rollladen lässt sich nicht schalten" ist **409**: der Antrag
ist wohlgeformt, entgegen steht die Geräteart, und die hat der Nutzer
eingerichtet. Es ist für den Bediener dieselbe Lage wie der Schaltbefehl auf
einen einzelnen Fahrausgang — er wollte einen Antrieb schalten —, und beide Wege
antworten deshalb gleich. Sie taten es eine Zeitlang nicht: über das Gerät kam
400, über den Datenpunkt 409. Festgehalten ist die Gleichheit jetzt im Test
`antwortet_ueber_geraet_und_ueber_datenpunkt_mit_demselben_kode`, und zwar als
Vergleich der beiden Kodes miteinander und nicht als zweimal derselbe Wert.

Bei 400 bleiben die drei Rollenfehler. Sie entstehen im Wesentlichen beim
**Anlegen** eines Geräts, und dort ist wirklich der Antrag falsch: er nennt eine
Rolle, die nicht zur Art gehört, oder lässt eine aus. Dass dieselben Varianten
auch aus einem Befehl auf ein halb konfiguriertes Gerät fallen können, ist
bekannt und der seltenere Fall; ihn zu trennen hieße, die Varianten je Herkunft
zu spalten, und der Stimmigkeitsbericht nennt diesen Zustand ohnehin beim Namen.

Ein Rollladen bleibt bedienbar und später auch verknüpfbar — **als Gerät**,
über einen Fahrbefehl, nicht als einzelner Kanal. Welches Gerät ein Fahrpaar
beschreibt, steht dabei nur einmal da (`fahrpaar_aus`): der laufende Stand und
die Stimmigkeitsregel fragen dieselbe Funktion.

### Die Positionsschätzung: eine zweite Befehlsquelle im Takt

Ein Rollladen hat keinen Geber. Wo er steht, ist die Summe der **bestromten**
Millisekunden geteilt durch die gemessene Fahrdauer — eine Schätzung, und jede
Stelle, die sie herausreicht, sagt das dazu.

Gezählt wird in `ha_kern::fahrstrecke`, ausgewertet **im Buszyklus**. Das ist
dieselbe Ausnahme wie bei den Verknüpfungen und hat dieselben zwei Gründe:
der Abholtakt der Bedien-Welt liegt bei 20 ms gegen 5 ms hier, und die
Abschaltgrenze beendet eine Fahrt, ohne dass die Bedien-Welt davon
erfährt. Wer nur jeden vierten Takt sieht, zählt falsch; wer den **Befehl**
zählt statt den Strom, rechnet die Umschaltpause mit.

Die Auskunft „welche Richtung führt jetzt Strom" kommt aus
`Sicherheitsschicht::bestromt`. Das ist **keine neue Befugnis**: `sollwert`
gibt dieselbe Tatsache heute schon je Datenpunkt heraus. Die Schicht bekommt
dadurch keine Fachlogik — sie wiederholt, was sie in diesem Takt ohnehin ins
Prozessabbild schreibt — und die Schätzung keine Sicherheitsregel.

Erreicht eine Fahrt ihr Ziel, legt die Schätzung einen `Befehl::Fahren`
mit `Fahrt::Halt` in **dieselbe Queue** wie ein Tastendruck. Sie ist damit eine
Befehlsquelle wie eine Verknüpfung und kein zweiter Weg: es gibt weiterhin
genau eine Einmündung in die Sicherheitsschicht. Der Preis sind 5 ms
Überfahrt, bei zwanzig Sekunden Fahrdauer ein Vierzigstel Promille.

`Befehl::FahrenNach` ist der eine Befehl, der die Sicherheitsschicht **nie**
erreicht: welche Richtung zu einer Position führt, ergibt sich erst aus der
Position, und die kennt sie nicht. Der Zyklus löst ihn vorher auf und schickt
ein gewöhnliches `Befehl::Fahren`. In `anwenden` steht trotzdem ein
ablehnender Zweig — kommt der Befehl doch dort an, ist etwas falsch verdrahtet,
und das soll auffallen statt stillzustehen.

#### Die Position über einen Neustart hinweg

Sicherheitsregel 4 sagt: nach dem Start ist jede Position unbekannt. Für einen
Rollladen **ohne Handkurbel** wirft das ein Wissen weg, das noch stimmt — wer
ihn von Hand verstellen wollte, müsste ihn abklemmen. Deshalb die begründete
Ausnahme, und zwar nur dort, wo der Nutzer sie einträgt: `von_hand_verstellbar`
je Gerät, Vorgabe `1`.

**Der Watchdog ist der zweite Teil der Begründung.** Ein Antrieb ohne Strom
bewegt sich nicht, und Strom bekommt er nur über diese Anlage. Fällt der
Rechner aus, schalten die Klemmen ihre Ausgänge nach etwa 100 ms selbständig ab
(`docs/hardware.md`) — bei zwanzig Sekunden Fahrdauer ein halbes Prozent
Fahrweg. Danach steht der Behang, gleich ob der Ausfall zehn Sekunden oder zehn
Tage dauerte. **Die Dauer des Ausfalls sagt also nichts über die Gültigkeit der
Position.**

Daraus folgt, was `ha_api::startlagen_lesen` prüft: nicht von Hand verstellbar,
Fahrdauer gemessen, Satz mit Position vorhanden. Mehr nicht. Die frühere vierte
Bedingung — „stand beim Speichern still" — ist gefallen. Sie hat drei Jahre
lang Positionen weggeworfen, die noch stimmten, und dreimal stand deshalb im
Betrieb „Position unbekannt" an einem Behang, der nachweislich dort hing, wo
die Anlage ihn zuletzt gesehen hatte.

An ihre Stelle tritt ein **Zuschlag zur unsicheren Seite**. Ein Satz aus einer
laufenden Fahrt bekommt in Fahrtrichtung aufgeschlagen, was der Antrieb seit
dem Schreiben höchstens noch zurückgelegt haben kann: einen Schreibschritt
(`SCHREIBSCHRITT`, ein Prozent) plus den Watchdog-Nachlauf, an der Endlage
geklemmt. Aufwärts heißt das weiter oben, abwärts weiter unten — die Annahme,
die nichts verspricht, was nicht gehalten werden kann. Dafür trägt
`antriebsposition` seit Schemaversion 12 die Spalte `richtung`; ein Satz von
davor hat die Fahrtmarke ohne Richtung, und der bleibt unbekannt, weil ein
symmetrischer Zuschlag in einer der beiden Richtungen die unsichere Annahme
wäre.

Was durchkommt, reist einmal beim Anlauf über die `Ausstattung` in
`Fahrstrecken::beim_start`. `Fahrstrecken::neu` bleibt positionslos, und damit
auch jede Umkonfiguration.

**Geschrieben wird an den Flanken einer Fahrt und einmal je Prozent Fahrweg**
(`ha_api::position`). Ohne den Zuschlag wäre das Schreiben während der Fahrt
wirkungslos: jeder solche Satz trägt die Fahrtmarke und würde beim Start
ohnehin verworfen. Mit dem Zuschlag ist es genau umgekehrt entscheidend —
**der Zuschlag kann nur so klein sein, wie der letzte Satz frisch ist.** Daher
drei Anlässe:

- **Stillstand → Fahrt:** sofort, mit der Richtung.
- **Während der Fahrt:** jedes Prozent. Eine volle Fahrt kostet damit hundert
  Schreibvorgänge statt zwei, zehn Rollladen mit zwei vollen Fahrten am Tag
  rund zweitausend — kleine `UPDATE`s auf eine Tabelle mit einer Zeile je
  Gerät, ohne Stimmigkeitsprüfung.
- **Fahrt → Stillstand,** nach zwei Sekunden Ruhe: die genaue Position und
  „steht". Hier zählt jedes Promille, nicht erst ein Prozent — dieser Satz ist
  der einzige, der ohne Zuschlag gilt. Die Beruhigung fängt getastete Bedienung
  ab, damit eine Tippserie zwei Schreibvorgänge kostet und nicht zwanzig; ihr
  Preis ist heute nur noch ein Zuschlag von anderthalb Prozent an einem Behang,
  der in Wahrheit steht.

**Der Zyklus fasst die Datenbank nicht an.** Der Beobachter lebt in der
Bedien-Welt, liest den Stand über den Verteiler und schreibt in seiner eigenen
Welt. Beobachtet wird im Abholtakt, weil es allein um das Restfenster an der
Startflanke geht: bei 20 ms ist es ein Zehntel Prozent der Strecke, unter der
Drift der Schätzung selbst.

Die Position steht in einer **eigenen Tabelle** `antriebsposition` und nicht in
`geraet`: sie ist keine Konfiguration, sondern eine Beobachtung, und gehört
damit nicht in die Sicherung. Ein Import von gestern brächte sonst die
Rollladenstellung von gestern zurück.

#### Warum „unbekannt" nie ohne Grund auftritt

Es gab dafür eine einzige Meldung — „Die Position ist unbekannt" —, und hinter
ihr standen fünf verschiedene Lagen, die Verschiedenes verlangen: messen,
referenzieren, oder gar nichts. Jedes Vorkommnis zwang deshalb zum Raten.

`ha_kern::fahrstrecke::Positionslage` ist deshalb **ein** Feld und nicht eine
Zahl neben einem Grund: `Bekannt(Promille)` oder `Unbekannt(Positionsgrund)`.
Zwei Felder ließen zwei weitere Zustände zu, die niemand deuten könnte. Der
Grund entsteht dort, wo die Position verlorengeht, und reist über
`Antriebsstand` und WebSocket bis in die Bedienung:

| Grund | wann | was zu tun ist |
| --- | --- | --- |
| `nie-referenziert` | nichts zu laden, seit dem Start keine Endlage | einmal ganz auf oder zu fahren |
| `fahrdauer-fehlt` | keine gemessene Fahrdauer | messen; eine Referenzfahrt hilft nicht |
| `seit-neustart` | Gerät ist von Hand verstellbar | nichts ist kaputt — referenzieren |
| `fahrt-unterbrochen` | Busstörung während einer Fahrt | referenzieren |
| `fahrdauer-geaendert` | jemand hat nachgemessen | referenzieren |

Die Oberfläche macht daraus den Satz, weil dort die Uhr des Panels steht: „seit
dem Neustart um 03:12" sagt dem Bediener sofort, dass nachts der Strom weg war.
In der Detailansicht steht daneben der letzte gespeicherte Wert mit Zeitstempel
— gezeigt, nicht verwendet, wie ein Notizzettel.

**Eine Busstörung verwirft nur die Position der Antriebe, die gerade fuhren.**
Ein Behang, der beim Beginn der Störung stillstand, bekommt währenddessen
keinen Strom; es gibt keine gezählte Zeit, die falsch sein könnte, und keinen
Weg, den er zurückgelegt haben könnte. Ihn mitzuverwerfen war eine
Sammelabschreibung — nach jedem Netzwerkzucken stand das halbe Haus auf
„unbekannt". Das **Fahrziel** fällt dagegen bei jedem: die Sicherheitsschicht
hält in der Störung alles an, und ein Ziel, das sie überlebte, liefe danach von
selbst wieder los.

Umschaltpause und Abschaltgrenze sind eine reine Funktion dieses Standes
und der Gegenwart — es gibt keinen wartenden Zwischenzustand, den jemand
fortschreiben müsste. Die Gegenwart kommt dabei als **Argument** herein: der
Zyklus misst einmal je Takt und reicht denselben Augenblick weiter. Sonst
ließe sich keine der beiden Fristen prüfen, ohne sie abzuwarten.

## Analogwerte: wo umgerechnet wird und was eine Änderung ist

Ein stufenloser Wert reist als **Tausendstel seiner Kanaleinheit** durch das
System — 21,5 °C sind `21500`. Ganzzahlig, weil `Wert` `Eq` ableitet und weil
`NaN.clamp(a, b)` NaN ist: eine Grenze, die genau dann aufhört zu greifen, wenn
schon etwas schiefgegangen ist, wäre keine.

### Zwei Umrechnungen, zwei Orte

Die Trennlinie ist, **wer die Zahl ändern darf**.

| Umrechnung | Wo | Warum dort |
|---|---|---|
| Rohwert → Kanaleinheit | Klemmentreiber, angewandt im Quellen-Adapter | Ein Digit der EL3204 ist 0,1 °C, 32767 der EL4004 sind 10 V. Das steckt in der Klemme; niemand kann es verstellen. Grundprinzip 3 |
| Kanaleinheit → Anzeige | `ha-geraete` (`Messumrechnung`), angewandt in `ha-api`, gespeichert am Gerät | Ein Windgeber liefert 0–10 V und meint 0–30 m/s. Das trägt der Nutzer ein — Grundprinzip 5 |

Daran hängt eine Sicherheitszusage: die Grenzwerte aus Regel 5 stehen **in der
Kanaleinheit** und werden in `ha-sicherheit` erzwungen. Läge die zweite
Umrechnung darunter, verschöbe ein Tippfehler im Feld „Anzeigebereich" eine
Grenze, die einen echten Ausgang begrenzt. Und der Kern deutet keine Einheiten
— so wenig wie eine `Kanaladresse` oder einen Klemmentyp.

Eine **Temperatur** braucht die zweite nicht: die Klemme liefert schon Grad,
und die Einheit steht seit dem Scan am Kanal. Genau darin unterscheidet sie
sich vom Meßwert; eine zweite Zahl für dieselbe Sache wäre eine Fehlerquelle
ohne Nutzen.

### Das Totband

Ein Analogeingang zappelt im letzten Bit. Ohne Gegenmaßnahme wäre jeder Takt
eine Änderung, und der Zyklus veröffentlichte 200-mal je Sekunde — jedes Mal
ein Zeigertausch und das Umkopieren des ganzen Abbilds.

Die Bedien-Welt fängt davon schon einiges ab: sie holt im Abholtakt (20 ms) ab
und schickt **eine** Nachricht mit allen geänderten Werten. Nach oben sind das
50 Nachrichten je Sekunde *insgesamt* und nicht je Kanal — genau die Rate, mit
der eine Rollladenfahrt ohnehin läuft. Die Arbeit **im Takt** fängt sie nicht
ab, und der Takt ist die Stelle mit den harten Zusagen.

Deshalb steht in `Zustandsabbild::schreiben` ein Totband von **0,1 Einheit**:
eine analoge Änderung darunter wird gar nicht erst übernommen. Dort, weil dort
ohnehin schon entschieden wird, was als Änderung zählt — im Adapter bräuchte
jede Quelle ihre eigene Fassung, und zwei Fassungen derselben Regel laufen
auseinander.

**Nicht übernommen und nicht bloß nicht gemeldet.** Daran hängt die Regel: so
bleibt die Vergleichsbasis der zuletzt angenommene Wert, und eine langsame
Drift in lauter kleinen Schritten summiert sich gegen ihn und kommt durch.
Würde still übernommen, verschöbe sich die Basis mit jedem Takt und die Anzeige
dürfte beliebig weit hinterherhängen.

Verglichen wird **echt größer**: ein Digit der EL3204 ist genau 0,1 °C, und ein
Digit auf und ein Digit ab sind nicht auseinanderzuhalten. Digitale Werte sind
unberührt.

### Was ein dimmbares Licht beim Einschalten annimmt

„An" heißt der zuletzt eingestellte Wert. Der ist eine **Beobachtung** und
keine Konfiguration — ein Beobachter in der Bedien-Welt hält im Abholtakt fest,
was die Klemme zurückmeldet, und schreibt es in eine eigene Tabelle. Dieselbe
Bauart und derselbe Grund wie bei der Antriebsposition: der Zyklus faßt die
Datenbank nicht an, und in der Sicherungsdatei steht beides nicht.

Beobachtet wird das **Ergebnis** und nicht der Befehl. Damit merkt sich die
Anlage auch, was eine Szene oder ein Zeitplan eingestellt hat, ohne daß es
dafür einen zweiten Schreibweg gäbe. Die Null wird nicht gemerkt: sie ist kein
erinnerter Stand, sondern das Gegenteil davon.

Anders als bei der Position reist dieser Wert in `GeraetZeile` mit — er wird an
**jedem** Befehlsweg gebraucht (Panel, Gruppe, Szene, Zeitplan, Zentralbefehl),
und der vergessene wäre ein Licht, das beim Einschalten blendet.

## Abhängigkeitsregeln

Das Schichtenmodell oben beschreibt den Datenfluss. Der Abhängigkeitsgraph der
Crates ist damit **nicht** identisch: an der Adapter-Grenze zeigt er bewusst in
die Gegenrichtung. Diese Richtung ist keine Stilfrage — an ihr hängen die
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
`ha-quellen`. Die Abhängigkeit zeigt also von der Quelle zum Kern und nicht
umgekehrt. Würde der Kern `ha-quellen` kennen, wäre EtherCAT im Kern
verdrahtet: jede neue Datenquelle — Photovoltaik per Modbus TCP, ein
Wetterdienst per HTTP — bräuchte dann eine Änderung am Kern, und darüber an
allem, was auf dem Kern steht.

So dagegen ist eine neue Quelle ein neues Modul in `ha-quellen`, das ein Trait
implementiert. Kern, Sicherheitsschicht und Fachlogik werden nicht angefasst.
Die konkrete Quelle wählt einzig `ha-dienst` beim Start aus (`--mock` oder
EtherCAT); alle anderen Crates sehen nur `dyn Quelle`. Genau deshalb ist das
System auch ohne angeschlossene Hardware startbar und testbar.

### Warum das Schreibrecht nur über ha-sicherheit geht

"Kein Bedienpfad umgeht die Sicherheitsschicht" ist als Konvention wertlos —
irgendwann schreibt jemand doch direkt ins Zustandsabbild, und niemand merkt es.
Deshalb ist die Regel in Typen gegossen:

- `Zustandsabbild::lesen` ist für jeden zugänglich.
- `Zustandsabbild::schreiben` verlangt zusätzlich ein `&mut Schreibrecht`.
- `Schreibrecht` hat ein privates Feld: **außerhalb von `ha-kern` lässt sich
  der Typ nicht konstruieren.** Es ist weder `Clone` noch `Copy`.
- `ha-dienst` erzeugt das Paar beim Start mit `kern_starten()` und übergibt das
  Schreibrecht per Wert an `Sicherheitsschicht::neu`. Dort bleibt es privat.

Damit kann `ha-geraete` oder `ha-api` einen Schreibaufruf gar nicht erst
hinschreiben, der übersetzt: der Nachweis fehlt und ist nicht herstellbar. Der
Weg nach unten führt zwangsläufig über die Befehlsqueue und von dort durch
`Sicherheitsschicht::anwenden`. Verstärkt wird das durch den Besitz: das
Original des Zustandsabbilds gehört der Echtzeit-Welt, nach außen geht es nur
als `&Zustandsabbild`.

Der Compiler prüft das bei jedem Build. Ein späterer Verstoß ist kein
übersehener Review-Punkt, sondern ein Übersetzungsfehler.

### Warum die Echtzeit-Schleife ein eigenes Crate ist

Der getaktete Buszyklus ist die Stelle mit den härtesten Zusagen: er darf nicht
blockieren, er muss Befehle durch die Sicherheitsschicht führen, und er muss
den Takt halten, sonst laufen die Klemmen-Watchdogs. Genau so etwas gehört
getestet.

Läge die Schleife in `ha-dienst`, wäre sie im Binärprogramm eingesperrt:
Tests müssten den Prozess starten, `main` hätte Verhalten statt nur
Verdrahtung, und die Quelle ließe sich nicht austauschen. Als eigenes Crate
`ha-laufzeit` ist der Zyklus dagegen normal testbar — `Zyklus::schritt()`
führt einen einzelnen Takt aus, und an die Stelle des Busses tritt eine
beliebige Attrappe, weil das Crate nur `dyn Quelle` kennt und `ha-quellen`
nicht einmal als Abhängigkeit hat.

`ha-dienst` bleibt damit auf seiner eigentlichen Aufgabe: Argumente lesen,
Quelle wählen, Schichten verdrahten, starten. Kein Verhalten, das man testen
müsste.

## Logging: Ebenen, und wer sie benutzen darf

Gemeldet wird mit `tracing`. Der Empfänger wird genau einmal aufgestellt, in
`ha_dienst::protokoll`, und schreibt nach stderr — unter systemd also ins
Journal. Wie man ihn befragt und einstellt, steht in `docs/betrieb.md`.

### Die Ebenen

| Ebene | Wofür |
|---|---|
| `error` | Der Prozess endet, oder etwas bleibt liegen, bis jemand hinsieht |
| `warn` | Die Anlage läuft weiter, aber nicht so, wie sie soll |
| `info` | Was beim Anlauf gilt, und jedes Ereignis, das ein Mensch ausgelöst hat oder nachvollziehen können muss |
| `debug` | Einzelheiten, die im Alltag niemanden interessieren |

Die Trennlinie zwischen `warn` und `error` ist **nicht** die Schwere des
Vorfalls, sondern die Frage, ob jemand aufstehen muss. Ein fehlender Bus beim
Start ist `warn`, obwohl im Haus nichts schaltet: die Anlage holt ihn selbst
zurück, und meistens ist sie eine Minute später im Betrieb.

### Der Zyklus loggt nicht — und kann es nicht

Ein `info!` im Buszyklus wäre keine Stilfrage. Formatieren allokiert, ein
belegter Empfänger sperrt, und beides im 5-ms-Takt kostet die Frist, nach der
die Klemmen-Watchdogs die Ausgänge abwerfen. Eine Regel im Dokument hätte das
irgendwann nicht verhindert.

Deshalb steht sie im Abhängigkeitsgraphen: **`ha-laufzeit`, `ha-kern`,
`ha-sicherheit`, `ha-quellen` und `ha-klemmen` führen `tracing` nicht in ihrer
Werkbank.** Wer dort eine Meldung hinschreibt, bekommt einen
Übersetzungsfehler — dieselbe Bauart wie beim `Schreibrecht` weiter oben.

Loggen dürfen `ha-dienst` und `ha-api`, also die beiden Crates, die ohnehin
keine Echtzeitzusage tragen.

### Was der Zyklus stattdessen tut

Er reicht seine Beobachtungen heraus, so wie er es immer schon getan hat:

| Was | Weg aus dem Takt | Wird geloggt in |
|---|---|---|
| Busstörung, Rückkehr, vergeblicher Versuch | `Busaufsicht` | `ha_api::ws::busstand_protokollieren` |
| Abgelehnter Befehl samt Grund | `Ablehnungsbuch` | `ha_api::ws::verteilen` |
| Scanergebnis | `Scanauftrag` | `ha_api::rest::scanergebnis_aufnehmen` |

Die Bedien-Welt holt das im Abholtakt ab — sie tat das schon vorher, um das
Panel zu versorgen. Eine Zeile im Journal ist derselbe Griff, nur ein zweites
Mal ausgewertet.

### Warum nicht jede Änderung eine Zeile ist

Ein `Busstand` ändert sich bei **jedem einzelnen verlorenen Rahmen** — die
Zähler steigen. Würde daraus jedes Mal eine Zeile, ersöffe das Journal einer
wackligen Leitung in Zählständen, und genau darin ginge die eine Zeile unter,
auf die es ankommt.

Gemeldet werden deshalb nur die Übergänge: der Bus fällt aus, der Bus ist
zurück, und der **erste** Zuordnungsfehler. Die Zählstände selbst stehen in der
Diagnoseansicht, wo sie hingehören.

Diese Regel ist die eine, die beim nächsten Umbau leicht kaputtgeht — deshalb
ist sie von der Ausgabe getrennt (`buswechsel_deuten`, `erster_zuordnungsfehler`)
und mit Tests festgehalten, allen voran
`steigende_zaehler_allein_sind_keine_meldung`.

### Fremde Meldungen

`ethercrab` loggt selbst, auf `debug` und `trace` je Rahmen. Bei 5 ms Takt sind
das zweihunderttausend Zeilen je Stunde. Die Vorgabe des Filters setzt es
deshalb auf `warn`; wer bei der Fehlersuche am Bus mehr braucht, holt es sich
mit `HA_LOG=info,ethercrab=trace`.

## Wie die Zuordnung entsteht

Zwei Dinge gehören getrennt, und die Trennung trägt den ganzen Einrichtungs-
ablauf:

- **Was in die Datenbank kommt, entscheidet allein der Nutzer.** Die
  Erstinbetriebnahme legt keine Zuordnung an — keine erfundenen Namen, keine
  Geräte, keine Räume.
- **Was der Zyklus abfährt, ergibt sich aus dem, was am Bus hängt.** Das ist
  keine Konfiguration, sondern eine Feststellung.

Daraus die Regel:

> **Jeder gefundene Kanal bekommt genau einen Datenpunkt. Hat der Nutzer ihn
> benannt, trägt er den Namen. Sonst trägt er seine Kanaladresse.**

Damit ist ein frisch gescannter Schaltschrank ab dem ersten Takt vollständig
bedienbar — unter `mock.p2.k1` statt unter `licht.kueche`. Das ist die
Voraussetzung fürs **Einmessen**: einzelne Ausgänge schalten, um zu sehen,
welche Lampe an welchem Kanal hängt (`docs/oberflaeche.md`). Ohne diese Regel
müsste man benennen, was man noch nicht kennt.

Ein unbenannter Datenpunkt ist dabei ein ganz gewöhnlicher: derselbe
Befehlsweg, derselbe Sollzustand, dieselbe Sicherheitsschicht. **Es gibt keinen
Einmessmodus.** Der einzige Unterschied ist, wie der Datenpunkt heißt.

Benennen ist deshalb eine **Umbenennung**, kein Freischalten. Der alte
Datenpunkt verschwindet, der neue entsteht ohne Sollwert — und ohne Sollwert
gilt aus (Sicherheitsregel 4). Der Ausgang fällt beim Benennen also ab. Das ist
eine Entscheidung: einen Sollwert über einen Identitätswechsel mitzuschleppen
hieße, dass die Sicherheitsschicht zwei verschieden benannte Datenpunkte für
dieselbe Sache hält — spätestens bei der Richtungsverriegelung gefährlich.

Ein Name, der die Kanaladresse eines **anderen** Kanals ist, wird abgewiesen:
er würde diesen anderen Kanal lautlos unbedienbar machen.

## Abgleich beim Start

Beim Start wird gescannt und das Ergebnis gegen die gespeicherte Konfiguration
gehalten — **falls** der Bus antwortet; tut er es nicht, siehe "Wenn der Bus
beim Start fehlt" weiter unten. Bei einer Abweichung gilt:

- **Das System startet.** Immer. Eine ausgefallene Klemme im Keller darf nicht
  das ganze Haus dunkel machen, und die Oberfläche wird gerade dann gebraucht,
  wenn etwas nicht stimmt.
- **In der Zuordnung steht ausschließlich, was am Bus gefunden wurde.** Sonst
  liefe der Zyklus in jedem Takt in einen `UnbekannterKanal` — heute
  übersprungen und gezählt statt tödlich, aber immer noch ein Ausgang, den
  die Konfiguration erwartet und den es nicht gibt.
- **Die Konfiguration bleibt vollständig erhalten.** Es wird nie etwas
  gelöscht, nur ergänzt und aktualisiert.
- **Ein Datenpunkt ohne Kanal hat keinen Wert** — `None`, nicht "aus". Die
  Oberfläche zeigt "nicht verfügbar".
- **Gemeldet wird zweifach:** beim Start auf der Konsole und dauerhaft über
  `GET /api/bus/abgleich` für die Diagnoseansicht.

## Was bei einem Busausfall passiert

Ein verlorener EtherCAT-Rahmen ist auf einem realen Bus ein normales Ereignis.
Ihn wie einen Fehler zu behandeln — Echtzeit-Schleife beenden, Prozess beenden —
ist die schlechteste aller Möglichkeiten: im Haus fiele jedes Relais, und zwar
nicht wegen der Störung, sondern weil danach niemand mehr die Klemmen bedient.
Statt dessen gilt:

**Toleranz.** Fünf fehlgeschlagene Takte **in Folge** (rund 25 ms) werden
hingenommen, erst danach gilt der Bus als gestört. Ein gelungener Takt setzt
die Serie zurück. Gezählt wird trotzdem jeder: steigt `fehlschlaege_gesamt`
im Betrieb stetig, ist die Verkabelung zu prüfen, lange bevor daraus eine
Störung wird.

**Der Prozess läuft weiter.** Der Takt läuft, Befehle werden angenommen, der
Webserver bleibt erreichbar. Nur der Buskontakt ruht: jeder Versuch liefe in
die Zeitgrenze des Adapters und fräße den Takt auf.

**Zwei Fehlerarten, die nicht zusammengehören.** Buskontakt hat im Takt allein
`Quelle::zyklus`. Ein Fehler aus `Quelle::schreiben` betrifft nur den lokalen
Puffer und heißt "diesen Kanal kennt die Quelle nicht" — ein Zuordnungs-, kein
Busfehler. Er überspringt den Kanal, wird gezählt und darf weder die
Störungszählung anstoßen noch die übrigen Ausgänge mitreißen.

**Istwerte werden unbekannt**, sobald die Störung erklärt ist — `None`, nicht
"aus". Eingefrorene Werte, die aussehen wie echte, sind der gefährlichere
Fehler, weil ihn niemand bemerkt.

**Die Wiederherstellung ist eine Leiter**, zwischen zwei Takten wie der Scan:

1. Nach 200 ms ein **einzelner Buszyklus**. Gelingt er, ist der Bus zurück —
   ohne INIT, ohne OP-Übergang, ohne dass irgendwo das Licht ausgeht. Das ist
   der häufige Fall. Zugleich ist er die Prüfung auf die Bestueckung: ein
   Zyklus gelingt nur, wenn der Arbeitszähler stimmt, also nur, wenn dieselben
   Geräte an denselben Positionen antworten.
2. Danach in wachsenden Abständen (verdoppelnd bis 30 s) der **volle Scan**.
   Seine Funde gehen über den Scanauftrag an die Bedien-Welt, die sie gegen
   die Konfiguration hält — derselbe Abgleich wie beim Start. Übernommen wird
   nichts stillschweigend.

Der erste Versuch kommt so früh, weil während der Störung der Buskontakt
ruht: war der Aussetzer nur ein Schluckauf, sorgt genau dieses Ruhen dafür,
dass die Watchdogs zuschlagen. Ein zu früher Versuch kostet ein paar
fehlgeschlagene Rahmen, ein zu später das Licht im ganzen Haus.

**Wiederaufnahme des Sollzustands.** Schaltausgänge nehmen wieder an, was
zuletzt befohlen war. **Fahrbefehle nie** — ein Rollladen, der nach einer
Störung von selbst losfährt, fährt in eine Lage, die niemand befohlen hat
und niemand beobachtet. Die Unterscheidung trägt `ha_sicherheit::Wiederaufnahme`
und wird beim Anwenden des Befehls vergeben; ein neuer Befehlstyp löst dort
einen Übersetzungsfehler aus. Verworfen werden Fahr-Sollwerte **bei der
Störung**, nicht erst bei der Rückkehr: was schon fort ist, kann auch kein
Weg zurück versehentlich wieder anwenden.

Das alles gilt **im laufenden Prozess**. Nach einem Neustart des Rechners ist
der Sollzustand fort und alles startet aus — Sicherheitsregel 4. Was einen
Neustart überdauert, ist allein die *Positionsangabe* eines Antriebs, den
niemand von Hand verstellen kann; kein Ausgang und kein Sollwert. Siehe
„Die Position über einen Neustart hinweg".

**Nur der Busausfall wird überlebt.** Endet eine der beiden Welten aus einem
anderen Grund, gilt weiter: beide gehen gemeinsam.

**Und nur, solange Wiederherstellung möglich ist.** Verschwindet die Karte im
Betrieb, endet der TX/RX-Thread von `ethercrab` und nimmt den Rahmenspeicher
mit; danach lässt sich der Adapter in diesem Prozess nicht mehr herstellen,
auch nicht nach dem Wiedereinstecken. Der Adapter erkennt das auf der zweiten
Sprosse der Leiter und meldet `QuellenFehler::Endgueltig` — der Zyklus stellt
den Grund ins Busband, lässt ihn eine halbe Sekunde stehen und beendet den
Prozess. Einzelheiten in `docs/betrieb.md`, Abschnitt "Der verbrauchte
Rahmenspeicher".

Sichtbar ist der Zustand über `GET /api/bus` (Feld `stoerung`) und live über
den WebSocket. Die Oberfläche zeigt ihn als eigenes Band, getrennt vom Verlust
der Verbindung zwischen Browser und Server — das sind zwei verschiedene
Störungen.

## Wenn der Bus beim Start fehlt

Derselbe Weg, dieselbe Leiter — und das ist die wichtigere Hälfte der Aussage.
Es liegt nahe, die beiden Fälle verschieden zu behandeln: einen Ausfall im
Betrieb aushalten, aber beim Start auf einer vorhandenen Strecke bestehen und
sonst enden. Genau das wäre falsch herum. Nach einem Stromausfall ist der
Rechner schneller oben als die Klemmen, der fehlende Bus beim Start ist also
der häufigere Fall — und der Bediener stünde vor einer toten Adresse, obwohl er
die Oberfläche gerade am dringendsten braucht.

**Der Adapter öffnet sich verzögert.** `EtherCatQuelle::neu` fasst keine
Hardware mehr an; Socket und TX/RX-Thread entstehen beim ersten `scannen`. Damit
ist das Herstellen der Quelle **dieselbe Handlung** wie die zweite Sprosse der
Leiter oben — `ha-laufzeit` musste dafür nicht angefasst werden und weiß
nicht, ob es einen Socket neu herstellt oder einen Strang zurückholt.

**Die Zuordnung kommt aus dem zuletzt gespeicherten Scan.** Ohne Funde hätte
die Oberfläche null Datenpunkte, und ein leeres Haus ist kaum besser als eine
tote Adresse. Die Datenbank weiß aber schon alles, was ein `Kanalfund`
enthält. Der Anblick ist damit derselbe wie bei einer Störung im Betrieb: alle
Geräte da, alle Istwerte unbekannt, der Grund im Band.

Das ist ausdrücklich eine **Erinnerung, keine Messung**. Deshalb wird nichts
gesichert und nichts abgeglichen, solange kein Scan gelungen ist: `scan_sichern`
würde einen Scan behaupten, den es nicht gab, und ein Abgleich gegen nichts
fände jede benannte Klemme als "fehlt" — eine Wand aus Befunden, die nur etwas
über die Netzwerkkarte aussagt.

**Ein Sollwert kann älter sein als der Bus.** Wer davorsteht und einschaltet,
erzeugt einen Sollwert, bevor der Bus je geantwortet hat. Ist inzwischen am
Schaltschrank gearbeitet worden, träfe er womöglich einen anderen physischen
Ausgang. `Sicherheitsschicht::bus_neu_gescannt` verwirft deshalb beim ersten
gelungenen Scan jeden Sollwert, dessen Kanal nicht mehr da ist oder in die
andere Richtung zeigt — dieselbe Entscheidung wie bei den Fahrbefehlen: im
Zweifel verwerfen, ohne Sollwert gilt aus.

Das geschieht **synchron zwischen Scan und nächstem Takt**, nicht über die
Bedien-Welt. Die gleicht dasselbe ab und baut daraus die neue Zuordnung, aber
ihr Wachposten schaut nur alle 250 ms nach — bei 5 ms Takt liegen dazwischen
rund fünfzig Takte, in denen der Zyklus die alten Sollwerte auf den neuen
Strang schriebe. Nicht gefangen wird eine Klemme, die an derselben Position
durch eine andere mit gleicher Kanalrichtung ersetzt wurde; dafür bräuchte es
den Vergleich der Klemmentypen, den die Bedien-Welt gegen die Datenbank führt
und als Befund meldet.

**Wo die Grenze liegt**, welcher Fehler den Start überlebt und welcher nicht,
steht in `docs/betrieb.md`, Abschnitt "Was den Dienst beendet und was nicht".
Kurz: was von selbst zurückkommt, beendet den Prozess nicht — und Weiterlaufen
lohnt sich nur, solange Wiederherstellung überhaupt möglich ist.

## Ein erneuter Scan hält den Bus an

Die Quelle gehört dem Buszyklus, also führt nur er einen Scan aus — aber nicht
**im** Takt: er allokiert, er dauert, und bei EtherCAT geht der Strang dabei
durch INIT zurück nach OP. Der Scan liegt deshalb **zwischen** zwei Takten.

Solange er läuft, werden die Klemmen nicht bedient, ihre Watchdogs schlagen zu
und die Ausgänge fallen ab. Das liegt in der Natur der Sache und nicht an der
Umsetzung — aber es heißt, dass `POST /api/bus/scan` in der Oberfläche als
das angeboten werden muss, was es ist, und nicht als beiläufige
Aktualisierung.

## Zugriffsschutz: ein Wächter, keine Sicherheitsschicht

Die PIN vor der Konfiguration sitzt in `ha-api` und **nicht** in
`ha-sicherheit`. Das ist keine Bequemlichkeit, sondern die Aussage darüber, was
sie ist: ein Schutz gegen Verstellen, kein sicherheitsgerichtetes Mittel.
Verriegelung, Umschaltpause und Abschaltgrenze gelten unabhängig davon, wer
angemeldet ist — und die Prioritätenordnung kennt keine Stufe „angemeldet".

Umgesetzt ist er als **zweiter Teilrouter**: `rest::wege` baut einen freien und
einen geschützten Router und legt nur auf den zweiten den Wächter
(`route_layer`). Damit steht die Liste dessen, was hinter der PIN liegt, an
einer Stelle und lässt sich ablesen. Ein Wächter, den jeder Handler selbst
rufen müsste, wäre beim nächsten neuen Endpunkt vergessen — und das fiele
niemandem auf, denn der Endpunkt funktioniert ja.

Frei bleibt jeder Bedienweg samt WebSocket. Geschützt ist alles Ändernde, der
Bus-Scan, `POST /api/datenpunkte/{id}/schalten` aus der Diagnose und Export wie
Import.

**Die Sitzungen liegen im Arbeitsspeicher** (`ha_api::zugang::Zugang`), nicht
in der Datenbank. Ein Neustart sperrt damit von selbst zu, und in der
Konfigurationsdatenbank steht weiterhin nur, was der Nutzer über seine
Installation weiß — nicht, wer heute Mittag angemeldet war. Ob überhaupt eine
PIN gesetzt ist, hält der Wächter als `AtomicBool` gespiegelt: er läuft vor
jeder geschützten Anfrage, und ihn dafür in die Datenbank zu schicken hieße,
eine Sperre zu nehmen, die gerade ein Schreibvorgang hält.

Gespeichert wird die PIN als Argon2id-Hash mit Salt in der Tabelle `zugang` —
eine Zeile oder keine, und diese Zeile ist der Schalter. In der Sicherungsdatei
steht sie nicht: der Zugang gehört zum Gerät, die Sicherung zur Anlage.

## Mock-Modus

Startschalter `--mock` aktiviert einen simulierten Bus. Zweck:
Frontend-Entwicklung ohne Schaltschrank, automatisierte Tests der Fachlogik und
der Sicherheitsregeln.

**Gebaut:**

- liefert eine frei definierbare Klemmenbestueckung (`Bestueckung`); der Scan
  gibt sie als Kanäle mit Adresse, Richtung und Klemmenangaben zurück
- nimmt Ausgänge entgegen und meldet sie unverändert zurück — genau wie eine
  echte Klemme ihr eigenes Prozessabbild spiegelt, ohne zu wissen, ob die Lampe
  brennt
- erlaubt gesteuertes Auslösen von Eingängen über den `Eingangsgeber`, auch
  während der Zyklus läuft
- lässt den Bus über den `Busschalter` ausfallen und zurückkehren, auch mit
  anderer Bestueckung. Nachgebildet ist dabei auch der **Arbeitszähler**: nach
  einem Umbau scheitert der Zyklus, bis einmal gescannt wurde. Ein Mock, der
  hier großzügiger wäre als die Wirklichkeit, machte die Tests wertlos, die
  auf ihm aufsetzen
- bewegt über ein `Fahrmodell` einen simulierten Antrieb an zwei
  gegenläufigen Ausgängen. Gerechnet wird in **Takten** und nicht an einer
  Uhr: eine zwanzig Sekunden lange Fahrt läuft im Test in Millisekunden ab und
  geht bei jedem Lauf gleich aus. Die Position meldet er **nicht** zurück — eine
  EL2008 hat keine; sie ist allein für den Test ablesbar. Zusätzlich zählt
  er jeden Takt mit, in dem beide Richtungen bestromt waren, und ist damit der
  Zeuge dafür, dass die Richtungsverriegelung im Prozessabbild ankommt und
  nicht nur im Sollzustand

**Noch nicht gebaut,** kommt mit der Phase, die es braucht:

- einzelne ausgefallene Klemmen statt eines ganzen Strangs, und ein Watchdog,
  der zuschlägt — mit der Diagnoseansicht, die sie sichtbar macht

Diese Trennung ist nicht Buchhaltung: auf dem Mock stehen die Tests der
Sicherheitsregeln. Ein Mock, der mehr verspricht als er kann, macht jeden Test
wertlos, der auf ihm aufsetzt.
