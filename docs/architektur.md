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
│   Gruppen, Szenen, Zeitplaene, Pumpe         │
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

### Die beiden Welten sterben gemeinsam

Endet eine von beiden, endet der Prozess — mit einem Fehlercode. Das ist keine
Kosmetik, sondern die Voraussetzung dafuer, dass ein Neustart durch systemd
ueberhaupt greift. Beide Halbtoten sind im Betrieb schon aufgetreten:

- **Zyklus tot, Webserver lebt.** Der Prozess antwortet noch, kann aber nichts
  mehr: jeder Schaltbefehl endet in "Echtzeit-Welt nimmt keine Befehle mehr
  entgegen".
- **Webserver tot, Zyklus lebt.** Ein Prozess ohne jede Bedienmoeglichkeit
  bedient weiter den echten Bus. Der schlimmere der beiden Faelle.

In beiden sieht der Prozess von aussen gesund aus: systemd startet ihn nicht
neu, und niemand merkt etwas, bis das Licht nicht mehr schaltet.

Umgesetzt ueber ein gemeinsames Lebenszeichen. Wer zuerst geht, setzt es
zurueck; die andere Seite sieht das und hoert ebenfalls auf. Zwei Dinge daran
sind nicht offensichtlich:

- **Kein `join` auf den Zyklus-Thread, sondern eine Frist.** Ein Zyklus, der im
  Bus haengt und nie zurueckkehrt, wuerde ein `join` unbegrenzt aufhalten — der
  Prozess bliebe stehen, ohne noch etwas zu tun. Nach der Frist endet er
  trotzdem.
- **Kein geordnetes Schliessen der HTTP-Verbindungen.** Ein WebSocket schliesst
  sich von selbst nie; darauf zu warten hiesse, dass ein einziger offener
  Browser das Beenden unbegrenzt aufhaelt. Ist der Zyklus fort, gibt es ohnehin
  nichts mehr auszuliefern.

Ein geordnetes Ende gibt es heute nicht: das Programm laeuft, bis es beendet
wird. **Jede** Rueckkehr aus einer der beiden Welten ist deshalb ein Fehler.

Die beiden Welten kommunizieren ausschliesslich ueber drei Dinge, und keines
davon laesst den Zyklus warten:

1. den **Zustandsverteiler** — der Zyklus legt Abschriften hin
2. die **Befehlsqueue** — der Zyklus holt ab, ohne zu warten
3. die **Konfigurationspost** — eine geaenderte Konfiguration kommt als Ganzes,
   und zwar Zuordnung, Verknuepfungen und Fahrpaare zusammen in einem
   `Konfigurationsstand`

Grund: Faellt der Bus-Zyklus laenger als etwa 100 ms aus, schalten die Klemmen
ihre Ausgaenge per Watchdog selbstaendig ab — im ganzen Haus.

### Warum das Zustandsabbild nicht unter einer Sperre liegt

Die Bedien-Welt liest den Zustand aus einem anderen Thread, waehrend der Zyklus
hineinschreibt. Ein `Mutex<Zustandsabbild>` scheitert daran nicht, weil Sperren
teuer waeren, sondern daran, **wie lange ein Leser sie haelt**: ein HTTP-Handler
serialisiert und schreibt in einen Socket. Ein Browser an schlechtem WLAN
brauchte Millisekunden, und so lange stuende der Bus.

Stattdessen gibt der Zyklus seinen Zustand nie her. Er legt festgeschriebene
**Schnappschuesse** hin (`ha_kern::verteilung`), und zwar nur dann, wenn sich
wirklich ein Wert geaendert hat. Vier Dinge zusammen sorgen dafuer, dass er
dabei nicht blockieren kann:

- Der Leser bekommt einen eigenen `Arc` und haelt **keine Sperre und keinen
  Guard**. Er darf beliebig lange brauchen.
- Veroeffentlichen ist ein atomarer Zeigertausch. Er wartet hoechstens fuer die
  Dauer weniger Atomoperationen, nie fuer die Dauer einer HTTP-Antwort.
- In einem stillen Haus wird gar nicht veroeffentlicht.
- Der abgeloeste Puffer wird wiederverwendet, wenn ihn kein Leser mehr haelt —
  kein `malloc` im Takt.

**Der Zyklus ruft niemanden.** Er legt seinen Stand hin und geht weiter; die
Bedien-Welt holt ihn im festen Abholtakt (20 ms), vergleicht ihn mit dem zuletzt
gesendeten und schickt den Unterschied an die WebSocket-Clients. Der Vergleich
steht damit in der Bedien-Welt, nicht im Takt: der Zyklus weiss nicht, wie viele
Browser angeschlossen sind und ob einer langsam ist. Ausgelassene
Zwischenstaende sind unschaedlich — der Browser bekommt den Netto-Unterschied,
nie einen falschen Zustand.

Nachgewiesen wird das in `crates/ha-dienst/tests/langsamer_leser.rs`: Leser
halten ihren Stand 50 ms fest, waehrend der Zyklus mit 5 ms laeuft, und
`Zyklus::laengste_taktluecke` bleibt weit unter dem Watchdog.

Der naechste Termin wird deshalb fortgeschrieben und nicht nach getaner Arbeit
neu gemessen: sonst waere die Zykluszeit "Takt **plus** Arbeitszeit" und
wanderte mit der Last. Dauert ein Schritt laenger als der Takt, wird der
verlorene Takt gezaehlt (`Zyklus::verspaetete_takte`) und auf die Gegenwart
aufgesetzt, statt im Eiltempo aufzuholen. Bleibt dieser Zaehler nicht bei
nahezu null, ist die Anlage in Watchdog-Gefahr — er gehoert in die
Diagnoseansicht.

## Verknuepfungen: warum der Lichtschalter im Zyklus ausgewertet wird

Eine **Verknuepfung** verbindet einen Eingang mit einem Ausgang: der
Lichtschalter an der Wand schaltet das Licht, ohne dass jemand das Panel
anfasst. n:m — ein Schalter kann mehrere Lichter schalten, ein Licht von
mehreren Stellen schaltbar sein. Der Nutzer legt sie in der Oberflaeche an.

Die Auswertung liegt im **Buszyklus** und nicht in der Bedien-Welt. Das ist
eine bewusste Ausnahme von "der Zyklus haelt keine Fachlogik", und sie hat
zwei Gruende:

- **Verfuegbarkeit.** In der Bedien-Welt haenge der Lichtschalter an der
  Tokio-Laufzeit. Ein Import, ein Export, ein langsamer Browser belegen die
  Arbeitsfaeden — und der Schalter tut nichts. Das waere nicht einmal ein
  Absturz: das gemeinsame Lebenszeichen faellt nicht, systemd saehe einen
  gesunden Prozess, und niemand merkte es, bis jemand drueckt. Der Wandschalter
  ist aber gerade das, was man benutzt, wenn das Panel nicht geht.
- **Kurze Flanken.** Der Abholtakt der Bedien-Welt liegt bei 20 ms. Druecken
  und Loslassen innerhalb eines Fensters landen im selben Schnappschuss und
  sehen aus wie "nichts passiert". Der Zyklus sieht bei 5 ms jeden Takt.

Der Preis bleibt klein, weil die Regel abgeschlossen ist: zwei Werte
vergleichen, bei einer Flanke einen Befehl erzeugen. `ha_kern::verknuepfung`
kennt keine Geraeteart, keine Rolle, keinen Raum und keine Uhr — nur
`DatenpunktId` und `Wert`. Im Takt wird nur gelesen und verglichen; allokiert
wird allein bei einer echten Flanke.

**Eine Verknuepfung ist eine Befehlsquelle, kein zweiter Weg.** Was sie
erzeugt, geht in dieselbe Befehlsqueue wie ein Druck aufs Panel und von dort
durch `Sicherheitsschicht::anwenden`. Der Zyklus haelt dafuer eine eigene
Abschrift des `Absender` und holt den Befehl im naechsten Takt selbst wieder
ab — das kostet 5 ms und erhaelt dafuer die Zusage, dass es genau eine
Einmuendung in die Sicherheitsschicht gibt.

Fachlich ist sie **Handbedienung** (Stufe 2 der Prioritaetenordnung) und keine
Automatik: ein Mensch drueckt, nichts entscheidet von selbst.

### Warum das Umschalten ein eigener Befehl ist

Ein Wandschalter kennt keinen Zielzustand, nur "das Gegenteil von jetzt".
`Befehl::Umschalten` wird deshalb erst **beim Anwenden** aufgeloest, in der
Reihenfolge der Queue, dort wo der Sollzustand liegt. Wuerde die Auswertung das
Gegenteil selbst ausrechnen, rechnete sie gegen einen Stand, der bis zum
Anwenden schon ein anderer sein kann — Panel und Wand hoben sich dann
gegenseitig auf, statt einander zu folgen. Nebenbei muss die Auswertung den
Sollzustand so gar nicht sehen.

### Warum eine Flanke zwei bekannte Werte braucht

Ausgewertet wird nur der Uebergang von einem bekannten zu einem anderen
bekannten Wert. Alles andere faellt auf die sichere Seite, und daran haengen
drei Zusagen, die sonst einzeln gebaut werden muessten:

- **Beim Start** ist jeder Eingang unbekannt. Sonst legte jeder Neustart jedes
  Licht um, dessen Schalter gerade geschlossen ist.
- **Nach einer Busstoerung** hat `bus_gestoert` das Zustandsabbild geraeumt.
  Die Rueckkehr des Busses erzeugt damit keine Geisterflanke.
- **Nach einer Umkonfiguration** ist das Gedaechtnis neu und leer:
  Konfigurieren schaltet nie ein Licht.

Das Gedaechtnis steht dabei je **Eingang**, nicht je Verknuepfung — sonst
braeuchte die erste Verknuepfung eines Tasters die Flanke auf, und die
Wechselschaltung schaltete nur das erste Licht.

### Was eine Verknuepfung nicht ueberlebt

Einen toten Prozess. Bis systemd neu gestartet hat, geht nichts — und waehrend
einer Busstoerung wird nicht ausgewertet, weil es keine frischen Eingangswerte
gibt. Da sind die Ausgaenge ueber den Klemmen-Watchdog ohnehin abgefallen. Ein
Schalter, der wirklich immer geht, muesste an der Steuerung vorbei verdrahtet
sein.

## Fahrpaare: woher die Sicherheitsschicht von zwei Richtungen weiss

Die Richtungsverriegelung muss beim Schreiben ins Prozessabbild greifen, also
in `ha-sicherheit`. Diese Schicht kennt aber keine Geraete — das Geraetemodell
liegt ueber ihr, und `ha-sicherheit` haengt allein von `ha-kern` ab. Woher weiss
sie dann, dass zwei bestimmte Datenpunkte gegenlaeufig sind?

**Die Paare reisen im Konfigurationsstand mit**, wie die Verknuepfungen. Ein
`Fahrpaar` (`ha_kern::fahrpaar`) ist genau das, was von einem Rollladen uebrig
bleibt, wenn man abzieht, was die Sicherheitsschicht nichts angeht: zwei
`DatenpunktId` und eine Hoechstdauer. Keine Geraeteart, keine Rolle, kein Raum.
Gebaut werden sie in `ha-api`, wo Geraetemodell und Konfiguration ohnehin
zusammenkommen — `ha-konfiguration` fuehrt Art und Rollen nur als Text und
deutet ihn nicht.

Der naheliegende Gegenentwurf — der **Fahrbefehl** bringt beide Datenpunkte
selbst mit — traegt nicht: dann kennte die Schicht das Paar nur, solange ein
Fahrbefehl vorliegt, und ein gewoehnliches `Befehl::Schalten` auf einen der
beiden Ausgaenge ginge an der Verriegelung vorbei. Vom Panel, aus einer
Verknuepfung, beim Einmessen unter der Kanaladresse. Die Verriegelung muss eine
Eigenschaft der **Datenpunkte** sein, bekannt bevor irgendein Befehl eintrifft.
Deshalb weist die Schicht `Schalten` und `Umschalten` auf einem Datenpunkt, der
zu einem Paar gehoert, ausdruecklich ab.

Verriegelt wird nicht durch eine Pruefung, sondern durch einen Typ: je Paar
fuehrt die Schicht **eine** befohlene Richtung und keine zwei Sollwerte. „Beide
zugleich" ist damit kein Fehler, den ein Test finden muesste, sondern ein
Zustand, der sich nicht hinschreiben laesst.

Weil die Paare schon beim **Anlauf** aus der Datenbank kommen und nicht erst
mit der ersten Umkonfiguration, gilt das ab dem ersten Takt.

### Dieselbe Auskunft gilt schon beim Konfigurieren

Eine Ablehnung im Zyklus ist eine Ablehnung, die niemand sieht: die Anlage
nimmt den Befehl an, fuehrt ihn nicht aus, und der Bediener sucht den Fehler in
der Verkabelung. Was die Sicherheitsschicht spaeter ablehnen wuerde, soll
deshalb gar nicht erst entstehen.

Der erste Anlauf dazu waren Einzelpruefungen an den Stellen, an denen es
auffiel: die Verknuepfung auf einen Fahrausgang, das Licht auf einem
Fahrausgang, der Schaltbefehl aus der Kanalliste, der Import einer Sicherung.
Vier Tueren, vier Fundstellen — und zwei weitere, die noch offen standen: einen
Antrieb auf einem schon verknuepften Ausgang anlegen, und einem Antriebsausgang
den Namen loesen (`geraet_datenpunkt` haengt mit `ON DELETE CASCADE` an
`zuordnung`, der Antrieb verlor dabei stillschweigend eine Richtung).

Sieben Wege in denselben Zustand, jeder einzeln gefunden. Der achte waere auch
vergessen worden.

### Der Stimmigkeitstrichter

Stattdessen prueft eine Regel den **Zustand**, der nach einem Schreibvorgang
dasteht — nicht den Vorgang. `ha_konfiguration::Konfiguration::schreiben` ist
der einzige schreibende Weg, und er laeuft immer gleich ab:

```
SAVEPOINT → Aenderung → Stand abnehmen → RELEASE | ROLLBACK
```

Damit gilt die Regel auch fuer den Schreibweg, den noch niemand geschrieben
hat. Der Import ist kein Sonderweg mehr, sondern derselbe Weg wie jeder andere.

Geprueft wird in `ha_api::stimmigkeit`: keine Verknuepfung auf einem
Fahrausgang, kein Geraet auf dem Ausgang eines fremden Antriebs, kein Ausgang in
zwei Antrieben, kein Geraet ohne die Rollen seiner Art. Die letzte Regel hat
niemand fuer das Loesen eines Namens geschrieben — sie faengt es trotzdem, und
das ist der ganze Punkt.

**Warum die Regel oben liegt.** Sie muss Geraeteart und Rolle deuten;
`ha-konfiguration` fuehrt beide als Text und kennt `ha-geraete` nach dem
Abhaengigkeitsgraphen unten nicht. Sie kommt deshalb beim Oeffnen als
**Pflichtangabe** herein — aus demselben Grund wie die Fahrpaare in der
Ausstattung des Zyklus: was optional ist, wird vergessen.

**Warum roher Sicherungspunkt statt `Transaction`.** Ein `Transaction` von
rusqlite leiht die Verbindung aus, und dann liesse sich der Aenderungsschritt
nicht mehr aufrufen. Als reines SQL haelt niemand eine Ausleihe, und jeder
vorhandene Methodenrumpf bleibt unveraendert: `self.verbindung.execute(...)`
nimmt am offenen Sicherungspunkt teil, ohne davon zu wissen.

**Warum nur neue Verstoesse abgewiesen werden.** Ein Stand aus einem aelteren
Programmstand kann bereits einen Verstoss enthalten. Wiese der Trichter ihn hart
ab, schluege jeder weitere Schreibvorgang fehl — der Nutzer benennt einen Raum
um und bekommt eine Meldung ueber eine Verknuepfung, mit der er nichts zu tun
hat. Er kaeme aus seiner Konfiguration nicht mehr heraus, auch nicht, um die
Altlast aufzuraeumen. Verglichen wird ueber `Verstoss::kennung` aus den
beteiligten Zeilennummern, **nie** ueber den Meldungstext: sonst gaelte eine
Altlast nach einer Umbenennung als neu.

Geduldete Verstoesse stehen unter `GET /api/konfiguration/stimmigkeit`. Einer,
den niemand sieht, liegt jahrelang herum und faellt erst auf, wenn ein Backup
daran scheitert.

**Was ausserhalb bleibt.** Der Schaltbefehl auf einen Fahrausgang, geprueft in
`rest::befehl_senden`. Ein Befehl schreibt nichts in die Konfiguration; er
stellt keinen Zustand her, den man abnehmen koennte. Was der Trichter prueft,
ist der Bestand — was dort geprueft wird, ist ein Vorgang.

Nach aussen ist das trotzdem **dieselbe Sorte Antwort**: der Antrag ist
wohlgeformt, und was ihm entgegensteht, ist die Konfiguration. Beides
beantwortet die API mit **409**, der Trichter ueber
`KonfigFehler::StandUnstimmig` und der Befehlsweg ueber
`rest::Fehler::Entgegenstehend`. Fuer die Oberflaeche ist „geht wegen deiner
Konfiguration nicht" eine Lage und nicht zwei; sie darf nicht mal 400 und mal
409 sein. Dass der Kode am Typ haengt und nicht an der Aufmerksamkeit des
naechsten Aufrufers, ist Absicht.

400 bleibt dem vorbehalten, was am **Antrag** selbst nicht stimmt: eine
unbekannte Geraeteart, eine Rolle, die es nicht gibt, eine Laufzeit von null.

Ein Rollladen bleibt bedienbar und spaeter auch verknuepfbar — **als Geraet**,
ueber einen Fahrbefehl, nicht als einzelner Kanal. Welches Geraet ein Fahrpaar
beschreibt, steht dabei nur einmal da (`fahrpaar_aus`): der laufende Stand und
die Stimmigkeitsregel fragen dieselbe Funktion.

### Die Positionsschaetzung: eine zweite Befehlsquelle im Takt

Ein Rollladen hat keinen Geber. Wo er steht, ist die Summe der **bestromten**
Millisekunden geteilt durch die gemessene Fahrzeit — eine Schaetzung, und jede
Stelle, die sie herausreicht, sagt das dazu.

Gezaehlt wird in `ha_kern::fahrstrecke`, ausgewertet **im Buszyklus**. Das ist
dieselbe Ausnahme wie bei den Verknuepfungen und hat dieselben zwei Gruende:
der Abholtakt der Bedien-Welt liegt bei 20 ms gegen 5 ms hier, und die
Laufzeitbegrenzung beendet eine Fahrt, ohne dass die Bedien-Welt davon
erfaehrt. Wer nur jeden vierten Takt sieht, zaehlt falsch; wer den **Befehl**
zaehlt statt den Strom, rechnet die Umschaltpause mit.

Die Auskunft „welche Richtung fuehrt jetzt Strom" kommt aus
`Sicherheitsschicht::bestromt`. Das ist **keine neue Befugnis**: `sollwert`
gibt dieselbe Tatsache heute schon je Datenpunkt heraus. Die Schicht bekommt
dadurch keine Fachlogik — sie wiederholt, was sie in diesem Takt ohnehin ins
Prozessabbild schreibt — und die Schaetzung keine Sicherheitsregel.

Erreicht eine Fahrt ihr Ziel, legt die Schaetzung einen `Befehl::Fahren`
mit `Fahrt::Halt` in **dieselbe Queue** wie ein Tastendruck. Sie ist damit eine
Befehlsquelle wie eine Verknuepfung und kein zweiter Weg: es gibt weiterhin
genau eine Einmuendung in die Sicherheitsschicht. Der Preis sind 5 ms
Ueberfahrt, bei zwanzig Sekunden Fahrzeit ein Vierzigstel Promille.

`Befehl::FahrenNach` ist der eine Befehl, der die Sicherheitsschicht **nie**
erreicht: welche Richtung zu einer Position fuehrt, ergibt sich erst aus der
Position, und die kennt sie nicht. Der Zyklus loest ihn vorher auf und schickt
ein gewoehnliches `Befehl::Fahren`. In `anwenden` steht trotzdem ein
ablehnender Zweig — kommt der Befehl doch dort an, ist etwas falsch verdrahtet,
und das soll auffallen statt stillzustehen.

Umschaltpause und Laufzeitbegrenzung sind eine reine Funktion dieses Standes
und der Gegenwart — es gibt keinen wartenden Zwischenzustand, den jemand
fortschreiben muesste. Die Gegenwart kommt dabei als **Argument** herein: der
Zyklus misst einmal je Takt und reicht denselben Augenblick weiter. Sonst
liesse sich keine der beiden Fristen pruefen, ohne sie abzuwarten.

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
  Buszyklus faehrt es in jedem Takt ab. Sie kommt aus der Konfiguration und wird
  beim Start aus ihr gebaut; siehe "Wie die Zuordnung entsteht".
- **Geraet** — fachliche Einheit aus einem oder mehreren Datenpunkten:
  Lampe (1 Ausgang), Rollladen (2 Ausgaenge + Laufzeiten), Markise,
  Tor (1 Impulsausgang), Sensor (1 Eingang).
- **Raum** — Gruppierung fuer die Anzeige, frei benennbar und sortierbar.
- **Gruppe** — geraeteuebergreifend, z. B. "alle Rollladen Suedseite".
- **Verknuepfung** — ein Eingang schaltet einen Ausgang, n:m. Je Verknuepfung
  waehlbar: **Taster** (schaltet bei der steigenden Flanke um) oder **Schalter**
  (schaltet bei jeder Aenderung um, in beide Richtungen). Verknuepft wird nur,
  was benannt ist; die Verknuepfung haengt an der Zuordnungszeile und nicht am
  Namen, deshalb ueberlebt sie ein Umbenennen.
- **Szene** — benannter Satz von Zielzustaenden.

Alles davon legt der **Nutzer in der Oberflaeche** an. Nichts davon steht im
Code.

## Wie die Zuordnung entsteht

Zwei Dinge gehoeren getrennt, und die Trennung traegt den ganzen Einrichtungs-
ablauf:

- **Was in die Datenbank kommt, entscheidet allein der Nutzer.** Die
  Erstinbetriebnahme legt keine Zuordnung an — keine erfundenen Namen, keine
  Geraete, keine Raeume.
- **Was der Zyklus abfaehrt, ergibt sich aus dem, was am Bus haengt.** Das ist
  keine Konfiguration, sondern eine Feststellung.

Daraus die Regel:

> **Jeder gefundene Kanal bekommt genau einen Datenpunkt. Hat der Nutzer ihn
> benannt, traegt er den Namen. Sonst traegt er seine Kanaladresse.**

Damit ist ein frisch gescannter Schaltschrank ab dem ersten Takt vollstaendig
bedienbar — unter `mock.p2.k1` statt unter `licht.kueche`. Das ist die
Voraussetzung fuers **Einmessen**: einzelne Ausgaenge schalten, um zu sehen,
welche Lampe an welchem Kanal haengt (`docs/oberflaeche.md`). Ohne diese Regel
muesste man benennen, was man noch nicht kennt.

Ein unbenannter Datenpunkt ist dabei ein ganz gewoehnlicher: derselbe
Befehlsweg, derselbe Sollzustand, dieselbe Sicherheitsschicht. **Es gibt keinen
Einmessmodus.** Der einzige Unterschied ist, wie der Datenpunkt heisst.

Benennen ist deshalb eine **Umbenennung**, kein Freischalten. Der alte
Datenpunkt verschwindet, der neue entsteht ohne Sollwert — und ohne Sollwert
gilt aus (Sicherheitsregel 4). Der Ausgang faellt beim Benennen also ab. Das ist
eine Entscheidung: einen Sollwert ueber einen Identitaetswechsel mitzuschleppen
hiesse, dass die Sicherheitsschicht zwei verschieden benannte Datenpunkte fuer
dieselbe Sache haelt — spaetestens bei der Richtungsverriegelung gefaehrlich.

Ein Name, der die Kanaladresse eines **anderen** Kanals ist, wird abgewiesen:
er wuerde diesen anderen Kanal lautlos unbedienbar machen.

## Abgleich beim Start

Beim Start wird gescannt und das Ergebnis gegen die gespeicherte Konfiguration
gehalten — **falls** der Bus antwortet; tut er es nicht, siehe "Wenn der Bus
beim Start fehlt" weiter unten. Bei einer Abweichung gilt:

- **Das System startet.** Immer. Eine ausgefallene Klemme im Keller darf nicht
  das ganze Haus dunkel machen, und die Oberflaeche wird gerade dann gebraucht,
  wenn etwas nicht stimmt.
- **In der Zuordnung steht ausschliesslich, was am Bus gefunden wurde.** Sonst
  liefe der Zyklus in jedem Takt in einen `UnbekannterKanal` — heute
  uebersprungen und gezaehlt statt toedlich, aber immer noch ein Ausgang, den
  die Konfiguration erwartet und den es nicht gibt.
- **Die Konfiguration bleibt vollstaendig erhalten.** Es wird nie etwas
  geloescht, nur ergaenzt und aktualisiert.
- **Ein Datenpunkt ohne Kanal hat keinen Wert** — `None`, nicht "aus". Die
  Oberflaeche zeigt "nicht verfuegbar".
- **Gemeldet wird zweifach:** beim Start auf der Konsole und dauerhaft ueber
  `GET /api/bus/abgleich` fuer die Diagnoseansicht.

## Was bei einem Busausfall passiert

Ein verlorener EtherCAT-Rahmen ist auf einem realen Bus ein normales Ereignis.
Frueher beendete er die Echtzeit-Schleife und damit den Prozess — im Haus fiel
jedes Relais, nicht wegen der Stoerung, sondern weil danach niemand mehr die
Klemmen bediente. Heute gilt:

**Toleranz.** Fuenf fehlgeschlagene Takte **in Folge** (rund 25 ms) werden
hingenommen, erst danach gilt der Bus als gestoert. Ein gelungener Takt setzt
die Serie zurueck. Gezaehlt wird trotzdem jeder: steigt `fehlschlaege_gesamt`
im Betrieb stetig, ist die Verkabelung zu pruefen, lange bevor daraus eine
Stoerung wird.

**Der Prozess laeuft weiter.** Der Takt laeuft, Befehle werden angenommen, der
Webserver bleibt erreichbar. Nur der Buskontakt ruht: jeder Versuch liefe in
die Zeitgrenze des Adapters und fraesse den Takt auf.

**Zwei Fehlerarten, die nicht zusammengehoeren.** Buskontakt hat im Takt allein
`Quelle::zyklus`. Ein Fehler aus `Quelle::schreiben` betrifft nur den lokalen
Puffer und heisst "diesen Kanal kennt die Quelle nicht" — ein Zuordnungs-, kein
Busfehler. Er ueberspringt den Kanal, wird gezaehlt und darf weder die
Stoerungszaehlung anstossen noch die uebrigen Ausgaenge mitreissen.

**Istwerte werden unbekannt**, sobald die Stoerung erklaert ist — `None`, nicht
"aus". Eingefrorene Werte, die aussehen wie echte, sind der gefaehrlichere
Fehler, weil ihn niemand bemerkt.

**Die Wiederherstellung ist eine Leiter**, zwischen zwei Takten wie der Scan:

1. Nach 200 ms ein **einzelner Buszyklus**. Gelingt er, ist der Bus zurueck —
   ohne INIT, ohne OP-Uebergang, ohne dass irgendwo das Licht ausgeht. Das ist
   der haeufige Fall. Zugleich ist er die Pruefung auf die Bestueckung: ein
   Zyklus gelingt nur, wenn der Arbeitszaehler stimmt, also nur, wenn dieselben
   Geraete an denselben Positionen antworten.
2. Danach in wachsenden Abstaenden (verdoppelnd bis 30 s) der **volle Scan**.
   Seine Funde gehen ueber den Scanauftrag an die Bedien-Welt, die sie gegen
   die Konfiguration haelt — derselbe Abgleich wie beim Start. Uebernommen wird
   nichts stillschweigend.

Der erste Versuch kommt so frueh, weil waehrend der Stoerung der Buskontakt
ruht: war der Aussetzer nur ein Schluckauf, sorgt genau dieses Ruhen dafuer,
dass die Watchdogs zuschlagen. Ein zu frueher Versuch kostet ein paar
fehlgeschlagene Rahmen, ein zu spaeter das Licht im ganzen Haus.

**Wiederaufnahme des Sollzustands.** Schaltausgaenge nehmen wieder an, was
zuletzt befohlen war. **Fahrbefehle nie** — ein Rollladen, der nach einer
Stoerung von selbst losfaehrt, faehrt in eine Lage, die niemand befohlen hat
und niemand beobachtet. Die Unterscheidung traegt `ha_sicherheit::Wiederaufnahme`
und wird beim Anwenden des Befehls vergeben; ein neuer Befehlstyp loest dort
einen Uebersetzungsfehler aus. Verworfen werden Fahr-Sollwerte **bei der
Stoerung**, nicht erst bei der Rueckkehr: was schon fort ist, kann auch kein
Weg zurueck versehentlich wieder anwenden.

Das alles gilt **im laufenden Prozess**. Nach einem Neustart des Rechners ist
der Sollzustand fort und alles startet aus — Sicherheitsregel 4.

**Nur der Busausfall wird ueberlebt.** Endet eine der beiden Welten aus einem
anderen Grund, gilt weiter: beide gehen gemeinsam.

**Und nur, solange Wiederherstellung moeglich ist.** Verschwindet die Karte im
Betrieb, endet der TX/RX-Thread von `ethercrab` und nimmt den Rahmenspeicher
mit; danach laesst sich der Adapter in diesem Prozess nicht mehr herstellen,
auch nicht nach dem Wiedereinstecken. Der Adapter erkennt das auf der zweiten
Sprosse der Leiter und meldet `QuellenFehler::Endgueltig` — der Zyklus stellt
den Grund ins Busband, laesst ihn eine halbe Sekunde stehen und beendet den
Prozess. Einzelheiten in `docs/betrieb.md`, Abschnitt "Der verbrauchte
Rahmenspeicher".

Sichtbar ist der Zustand ueber `GET /api/bus` (Feld `stoerung`) und live ueber
den WebSocket. Die Oberflaeche zeigt ihn als eigenes Band, getrennt vom Verlust
der Verbindung zwischen Browser und Server — das sind zwei verschiedene
Stoerungen.

## Wenn der Bus beim Start fehlt

Derselbe Weg, dieselbe Leiter. Frueher war das anders herum, und der Startfall
war der schlimmere: fiel der Bus im Betrieb aus, ueberlebte der Prozess; fehlte
er beim Start, starb er. Nach einem Stromausfall kommt aber genau das vor — der
Rechner ist schneller oben als die Klemmen —, und dann steht der Bediener vor
einer toten Adresse, obwohl er die Oberflaeche gerade am dringendsten braucht.

**Der Adapter oeffnet sich verzoegert.** `EtherCatQuelle::neu` fasst keine
Hardware mehr an; Socket und TX/RX-Thread entstehen beim ersten `scannen`. Damit
ist das Herstellen der Quelle **dieselbe Handlung** wie die zweite Sprosse der
Leiter oben — `ha-laufzeit` musste dafuer nicht angefasst werden und weiss
nicht, ob es einen Socket neu herstellt oder einen Strang zurueckholt.

**Die Zuordnung kommt aus dem zuletzt gespeicherten Scan.** Ohne Funde haette
die Oberflaeche null Datenpunkte, und ein leeres Haus ist kaum besser als eine
tote Adresse. Die Datenbank weiss aber schon alles, was ein `Kanalfund`
enthaelt. Der Anblick ist damit derselbe wie bei einer Stoerung im Betrieb: alle
Geraete da, alle Istwerte unbekannt, der Grund im Band.

Das ist ausdruecklich eine **Erinnerung, keine Messung**. Deshalb wird nichts
gesichert und nichts abgeglichen, solange kein Scan gelungen ist: `scan_sichern`
wuerde einen Scan behaupten, den es nicht gab, und ein Abgleich gegen nichts
faende jede benannte Klemme als "fehlt" — eine Wand aus Befunden, die nur etwas
ueber die Netzwerkkarte aussagt.

**Ein Sollwert kann aelter sein als der Bus.** Wer davorsteht und einschaltet,
erzeugt einen Sollwert, bevor der Bus je geantwortet hat. Ist inzwischen am
Schaltschrank gearbeitet worden, traefe er womoeglich einen anderen physischen
Ausgang. `Sicherheitsschicht::bus_neu_gescannt` verwirft deshalb beim ersten
gelungenen Scan jeden Sollwert, dessen Kanal nicht mehr da ist oder in die
andere Richtung zeigt — dieselbe Entscheidung wie bei den Fahrbefehlen: im
Zweifel verwerfen, ohne Sollwert gilt aus.

Das geschieht **synchron zwischen Scan und naechstem Takt**, nicht ueber die
Bedien-Welt. Die gleicht dasselbe ab und baut daraus die neue Zuordnung, aber
ihr Wachposten schaut nur alle 250 ms nach — bei 5 ms Takt liegen dazwischen
rund fuenfzig Takte, in denen der Zyklus die alten Sollwerte auf den neuen
Strang schriebe. Nicht gefangen wird eine Klemme, die an derselben Position
durch eine andere mit gleicher Kanalrichtung ersetzt wurde; dafuer braeuchte es
den Vergleich der Klemmentypen, den die Bedien-Welt gegen die Datenbank fuehrt
und als Befund meldet.

**Wo die Grenze liegt**, welcher Fehler den Start ueberlebt und welcher nicht,
steht in `docs/betrieb.md`, Abschnitt "Was den Dienst beendet und was nicht".
Kurz: was von selbst zurueckkommt, beendet den Prozess nicht — und Weiterlaufen
lohnt sich nur, solange Wiederherstellung ueberhaupt moeglich ist.

## Ein erneuter Scan haelt den Bus an

Die Quelle gehoert dem Buszyklus, also fuehrt nur er einen Scan aus — aber nicht
**im** Takt: er allokiert, er dauert, und bei EtherCAT geht der Strang dabei
durch INIT zurueck nach OP. Der Scan liegt deshalb **zwischen** zwei Takten.

Solange er laeuft, werden die Klemmen nicht bedient, ihre Watchdogs schlagen zu
und die Ausgaenge fallen ab. Das liegt in der Natur der Sache und nicht an der
Umsetzung — aber es heisst, dass `POST /api/bus/scan` in der Oberflaeche als
das angeboten werden muss, was es ist, und nicht als beilaeufige
Aktualisierung.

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
- laesst den Bus ueber den `Busschalter` ausfallen und zurueckkehren, auch mit
  anderer Bestueckung. Nachgebildet ist dabei auch der **Arbeitszaehler**: nach
  einem Umbau scheitert der Zyklus, bis einmal gescannt wurde. Ein Mock, der
  hier grosszuegiger waere als die Wirklichkeit, machte die Tests wertlos, die
  auf ihm aufsetzen
- bewegt ueber ein `Fahrmodell` einen simulierten Antrieb an zwei
  gegenlaeufigen Ausgaengen. Gerechnet wird in **Takten** und nicht an einer
  Uhr: eine zwanzig Sekunden lange Fahrt laeuft im Test in Millisekunden ab und
  geht bei jedem Lauf gleich aus. Die Position meldet er **nicht** zurueck — eine
  EL2008 hat keine; sie ist allein fuer den Test ablesbar. Zusaetzlich zaehlt
  er jeden Takt mit, in dem beide Richtungen bestromt waren, und ist damit der
  Zeuge dafuer, dass die Richtungsverriegelung im Prozessabbild ankommt und
  nicht nur im Sollzustand

**Noch nicht gebaut,** kommt mit der Phase, die es braucht:

- einzelne ausgefallene Klemmen statt eines ganzen Strangs, und ein Watchdog,
  der zuschlaegt — mit der Diagnoseansicht, die sie sichtbar macht

Diese Trennung ist nicht Buchhaltung: auf dem Mock stehen die Tests der
Sicherheitsregeln. Ein Mock, der mehr verspricht als er kann, macht jeden Test
wertlos, der auf ihm aufsetzt.
