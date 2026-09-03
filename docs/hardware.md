# Hardware-Kontext

## Topologie

Ein EtherCAT-Segment, sternförmig verzweigt. Als Beispiel eine Anlage mit
einem Hauptverteiler und zwei Unterverteilern — die eigene sieht anders aus,
das Muster bleibt:

```
Mini-PC ── Hauptverteiler
             ├─ EK1100 + Klemmen (Verteiler A)
             ├─ EK1122 ──→ Unterverteiler B (EK1100 + Klemmen)
             ├─ EK1122 ──→ Unterverteiler C (EK1100 + Klemmen)
             └─ EK1122 ──→ frei fuer spaeter
```

- **EK1100** = Buskoppler. Er beginnt einen Klemmenstrang und speist ihn.
- **EK1122** = 2-Port-Abzweig, an beliebiger Stelle im Klemmenstrang,
  ermöglicht Sterntopologie. Mehrere davon = modularer Sternverteiler.
- **EK1110** = reine Verlängerung ohne Abzweig (E-Bus → 100BASE-TX).
- Physikalisch ein Stern, logisch **ein** Segment mit **einem** Master-Port.
- Erweitern = freien Abzweigport nutzen. Kein Koppler bildet ein "Ende".
- **Ringredundanz** bleibt als spätere Option offen (Kabel vom Ende zurück
  zu einem zweiten Port; Kabelbruch fällt dann nicht mehr auf).

## Zwei Busse, nicht einer

Das Wort „Bus" meint hier zweierlei, und die beiden auseinanderzuhalten erspart
später viel Ratlosigkeit:

- **EtherCAT** ist der Bus zwischen Rechner und Kopplern. Er läuft über
  gewöhnliches Ethernet-Kabel, und auf ihm reist der Rahmen, der in jedem Takt
  den ganzen Strang durchquert.
- **Der E-Bus** ist der Bus *innerhalb* eines Klemmenstrangs. Er läuft über die
  Kontakte, mit denen die Klemmen seitlich aneinanderstecken — kein Kabel,
  keine Stecker. Der Koppler (EK1100) setzt EtherCAT auf E-Bus um und speist
  ihn zugleich mit Strom.

Daran hängen zwei praktische Folgen. Der E-Bus hat ein **Strombudget**: jede
Klemme zieht daraus, und wenn ein Strang zu lang wird, braucht er ein
Einspeisemodul (EL9410). Und ein **EK1110** ist keine Klemme, sondern die
Umkehrung des Kopplers — er setzt E-Bus zurück auf 100BASE-TX, damit der Strang
über ein Kabel in einen anderen Schrank weiterlaufen kann.

## Netzwerkport

EtherCAT braucht einen **eigenen, exklusiven** Netzwerkport.

- Kein Switch, kein Router in der Strecke
- Direktverkabelung: PC-Port → EK1100 Port **"IN"** (oberer RJ45)
- Der eingebaute Port des Rechners bleibt für das Heimnetz
- Für Entwicklung genügt ein USB-Ethernet-Adapter (RTL8153, Treiber `r8152`).
  Für den Dauerbetrieb im Haus besser eine eingebaute Netzwerkkarte:
  weniger Timing-Jitter, mechanisch zuverlässiger, eigener Interrupt.

## Rechte

Der Master braucht Raw-Socket-Zugriff (`CAP_NET_RAW`), also root oder
gesetzte Capability. **Fehlende Rechte äußern sich irreführend als
"kein Interface gefunden"** — das ist die häufigste Fehlerursache
überhaupt und kostet ohne dieses Wissen Stunden.

```bash
sudo setcap cap_net_raw,cap_net_admin+eip ./target/release/<programm>
```

Im Dauerbetrieb läuft der Dienst als systemd-Unit mit den passenden
Capabilities, nicht als root-Login.

## Die Karte muss eingeschaltet sein

Die zweithäufigste Fehlerursache, und sie tarnt sich noch besser: **eine Karte,
die niemand eingeschaltet hat.** Sie steht in `ip link show`, sie hat ihren
Namen, der Raw-Socket lässt sich öffnen und binden — nur verlässt kein Rahmen
den Rechner. Sichtbar wird das erst als "kein Gerät antwortet", also scheinbar
als Busfehler.

Sie tritt auf, sobald die Karte dem NetworkManager entzogen wird: der schaltete
sie vorher nebenbei mit ein.

**`state DOWN` heißt zweierlei**, und das zu verwechseln kostet Zeit:

```bash
ip -o link show ethercat0
# <BROADCAST,MULTICAST> … state DOWN               → administrativ aus
# <NO-CARRIER,BROADCAST,MULTICAST,UP> … state DOWN → an, aber kein Kabel/kein Strom
cat /sys/class/net/ethercat0/flags   # 0x1003: unterstes Bit ist IFF_UP
```

- **Administrativ aus** (`UP` fehlt in der Klammer): niemand hat die Karte
  eingeschaltet. `sudo ip link set dev ethercat0 up` behebt es. Der Dienst
  prüft `IFF_UP` vor jedem Verbindungsversuch und sagt genau das im Klartext.
- **`NO-CARRIER` bei gesetztem `UP`**: die Karte ist an, am anderen Ende hängt
  nur nichts — Kabel ab oder der Koppler ist stromlos. Das hält den Dienst
  **nicht** auf: daraus wird eine gewöhnliche Busstörung, aus der die
  Wiederherstellung zurückfindet, sobald der Schaltschrank Strom hat.

Wie die Karte dauerhaft eingeschaltet wird, steht in `docs/betrieb.md`,
Abschnitt "Die Karte muss eingeschaltet sein".

## Watchdog

Klemmen schalten ihre Ausgänge selbständig ab, wenn länger als etwa 100 ms
keine Prozessdaten ankommen. Konsequenzen:

- Bus-Zyklus dauerhaft schnell fahren (5–10 ms)
- Logik-Schritte über Zähler steuern, **nicht** über `sleep`
- Ein Absturz der Steuerung bedeutet: alle Relais fallen ab

Der letzte Punkt ist zugleich eine **Zusage**, auf der die Positionsspeicherung
steht: ein Antrieb läuft nach einem Ausfall der Steuerung höchstens diese
100 ms weiter, gleich wie lange der Ausfall dauert. Bei zwanzig Sekunden
Fahrdauer sind das unter einem Prozent Fahrweg. Deshalb gilt die gespeicherte
Position eines Antriebs ohne Handkurbel auch dann, wenn er beim Speichern fuhr
— sie bekommt nur einen Zuschlag. Siehe `docs/architektur.md`, „Die Position
über einen Neustart hinweg".

## Prozessabbild

Digitale Klemmen belegen Bytes, 1 Bit = 1 Kanal:
- EL2008 (8 Ausgänge) = 1 Byte
- EL1008 (8 Eingänge) = 1 Byte
- EL1809 (16 Eingänge) = 2 Byte
- EL2809 (16 Ausgänge) = 2 Byte
- EL2622 (2 Relaisausgänge) = 1 Byte, davon 2 Bit genutzt
- EL9110 (Einspeisung mit Diagnose) = 1 Byte Eingang, davon 1 Bit (`PowerOK`)
- Koppler (EK1100) = 0 Byte

Ein Teilnehmer belegt immer **ganze Bytes**: der Master richtet das
Prozessabbild jedes Teilnehmers an einer Bytegrenze aus (`ethercrab`:
`PdiOffset::increment_byte_aligned`). Zwei Kanäle wie bei der EL2622 kosten
deshalb genauso ein Byte wie acht.

Beckhoff kodiert die Typbezeichnung in die Product-ID:
`0x07d83052` → `0x07D8` = 2008 dezimal → EL2008.

Die **Revision** bleibt bei der Erkennung außen vor, und das ist keine
Nachlässigkeit: Beckhoff führt Produktvarianten dort, nicht in der Product-ID.
EL2622 und EL2622-0010 melden beide `0x0a3e3052` und unterscheiden sich nur in
der Revision (`0x00100000` gegenüber `0x0010000a`). Ihr Prozessabbild ist
identisch — ein Treiber deckt beide ab, und ein Ersatzteil aus einer jüngeren
Serie macht die Konfiguration nicht ungültig.

## Klemmen, die am Bus nicht erscheinen

**Passive Klemmen** nehmen nicht am Datenaustausch teil. Beckhoffs eigenes
Erkennungsmerkmal dafür ist die fehlende Stromaufnahme aus dem E-Bus; in der
Gerätebeschreibung (ESI) haben sie **keine Product-ID und keine Revision**. Sie
antworten also nicht auf den Scan, tauchen im Strang nicht auf und zählen bei
der Position **nicht** mit — anders als der EK1100, der zwar null Byte belegt,
aber sehr wohl ein Teilnehmer ist.

Passiv sind unter anderem:

| Klemme | Zweck |
|---|---|
| EL9011 | Endkappe |
| EL9100 | Einspeisung 24 V, **ohne** Diagnose |
| EL9190 | Einspeisung 0–230 V |
| EL9184 … EL9189 | Potenzialverteilung (darunter EL9186, 8 × 24 V) |

Für sie gibt es **keinen Treiber**, und das wäre auch keiner: ein leerer
Treiber für ein Gerät, das der Scan nie meldet, würde nur vortäuschen, das
System kenne die Klemme.

Die Ausnahme ist die **EL9110** — dieselbe Einspeisung *mit* Diagnose. Sie
nimmt typ. 90 mA aus dem E-Bus, hat die Product-ID `0x23963052` und liefert ein
Bit `PowerOK`. Sie ist ein vollwertiger Teilnehmer, zählt bei der Position mit
und hat einen Treiber.

Wer beim Aufbau eine passive Klemme in den Strang setzt, verschiebt die
Positionen dahinter also **nicht**. Wer eine EL9100 gegen eine EL9110 tauscht,
verschiebt sie um eins.

## Rollladenposition

Ist eine **Schätzung aus Fahrdauer**, keine Messung. Ohne Rückmeldung driftet
sie.

**Selbstreferenzierung** statt zusätzlicher Sensoren: Der Motor stoppt sich an
seinem internen Endschalter selbst. Wer eine ganze Fahrdauer in dieselbe
Richtung gefahren ist — am Stück oder in mehreren Drücken —, steht deshalb
sicher in der Endlage, gleich wo er vorher stand. Danach ist die Position
sicher bekannt (0 % bzw. 100 %). Eine Fahrt in die Endlage läuft zusätzlich
mit Zeitzuschlag (+10 %), damit der Endschalter auch bei etwas zu kurz
eingetragener Fahrdauer erreicht wird. Da Rollladen im Alltag regelmäßig ganz
hochfahren, referenziert sich das System praktisch täglich selbst.

## Notlicht (optionales Modul)

Ruhestromprinzip: Ein **zyklisch bedienter** Ausgang hält ein Relais
angezogen. Fällt die Steuerung aus, fällt der Ausgang ab (dafür sorgt der
Watchdog von selbst), das Relais fällt ab, der Öffnerkontakt schaltet die
Notbeleuchtung ein.

- Deckt **Steuerungsausfall** ab (Absturz, Kabel gezogen, Software hängt)
- Deckt **nicht** Netzausfall ab — dafür wären gepufferte Leuchten nötig
- Der Ausgang muss zyklisch bedient werden, nicht einmalig gesetzt

## Klemmen je Zweck

Welche Klemme welche Aufgabe übernimmt — und ob die Anlage sie schon fahren
kann. **Treiber** heißt: `ha-klemmen` kennt ihr Prozessabbild, nach dem Scan
hat sie benennbare Kanäle. Ohne Treiber steckt sie zwar am Bus und erscheint in
der Diagnose, hat aber nichts, was sich zuordnen ließe.

| Zweck | Klemme | Treiber |
|---|---|---|
| Licht 230 V (LED-taugliche Relais, Nulldurchgang) | EL2622-0010 | ja |
| Licht, Solid State (Triac, verschleißfrei) | EL2798 | — |
| Jalousie/Rollladen | EL2008 (24 V) + mechanisch verriegeltes Koppelrelaispaar | ja |
| Tor-Impuls, potentialfrei | EL2624 | — |
| Taster/Schalter 24 V | EL1004 / EL1008 / EL1809 | EL1008, EL1809 |
| Eingänge 230 V | EL1704 | — |
| Temperatur PT100/PT1000 | EL3202 / EL3204 / EL3208 | EL3204, EL3208 |
| Analog 0–10 V, **Eingang** (Helligkeit, Wind) | EL3004 / EL3008 | — |
| Analog 0–10 V, **Ausgang** (Dimmen, Stellantrieb) | EL4004 / EL4008 | ja |
| Analog 4–20 mA, **Eingang** (lange Leitungen) | EL3054 / EL3058 | ja |
| Einspeisung mit Diagnose | EL9110 | ja |
| Koppler | EK1100 | ja |
| Abzweig / Verlängerung | EK1122 / EK1110 | — |
| E-Bus-Netzteil (bei langen Strängen) | EL9410 | — |
| Endkappe (zwingend) | EL9011 | entfällt, passiv |
| DALI (optional, dimmbares Licht) | EL6821 | — |

Die 4–20-mA-Eingänge sind **EL3054/EL3058 und nicht EL3044/EL3048**: beide
Reihen messen Strom, aber nur die 305x haben die **Lebendnull** bei 4 mA, die
den Sinn dieser Verdrahtung ausmacht — unter 4 mA liegt kein gültiger Meßwert,
und damit unterscheidet die Klemme die gemessene Null von der gerissenen
Leitung. Die 304x beginnen bei 0 mA und können das nicht.

Was diese Eingänge liefern, weist `ha-klemmen` als **Prozent des Rohbereichs**
aus, nicht als Strom: `0 %` sind dort `4 mA`. Die Begründung steht am Typ
`Skala` in `crates/ha-klemmen/src/lib.rs`.

### Warum Rollladen über EL2008 statt EL2722

Die beiden Fahrtrichtungen liegen auf **zwei 24-V-Ausgangskanälen** der EL2008
und gehen von dort über ein **mechanisch verriegeltes Koppelrelaispaar** auf den
Motor.

Damit liegt die Richtungsverriegelung **doppelt** vor: einmal in der Software
(Sicherheitsschicht beim Schreiben ins Prozessabbild) und einmal in der
Hardware. Fällt eine der beiden aus — Softwarefehler, verklebter Kontakt —,
hält die andere. Die Triacklemme EL2722 hätte **nur** die Software gehabt: sie
schaltet 230 V direkt, ohne jede mechanische Sperre zwischen den Kanälen.

**Zwei einzelne Koppelrelais genügen dafür nicht.** Verriegelung heißt, dass die
beiden Relais mechanisch gekoppelt sind und das Anziehen des einen das andere
zwangsläufig sperrt. Zwei getrennte Relais, auch wenn sie nebeneinander sitzen
und über Öffnerkontakte gegenseitig verdrahtet sind, können bei verklebtem
Kontakt beide gleichzeitig geschlossen sein — genau der Fall, der nie eintreten
darf.

Triac-Ausgänge (EL2798) haben **keine Hardware-Verriegelung** — wo sie zum
Einsatz kommen, muss das gegenseitige Sperren zwingend die Software leisten.
