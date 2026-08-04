# Hardware-Kontext

## Topologie

Ein EtherCAT-Segment, sternfoermig verzweigt:

```
Mini-PC ── Hauptverteiler
             ├─ EK1100 + Klemmen (Erdgeschoss)
             ├─ EK1122 ──→ Unterverteiler OG (EK1100 + Klemmen)
             ├─ EK1122 ──→ Unterverteiler Keller
             └─ EK1122 ──→ frei fuer spaeter
```

- **EK1122** = 2-Port-Abzweig, an beliebiger Stelle im Klemmenstrang,
  ermoeglicht Sterntopologie. Mehrere davon = modularer Sternverteiler.
- **EK1110** = reine Verlaengerung ohne Abzweig (E-Bus → 100BASE-TX).
- Physikalisch ein Stern, logisch **ein** Segment mit **einem** Master-Port.
- Erweitern = freien Abzweigport nutzen. Kein Koppler bildet ein "Ende".
- **Ringredundanz** bleibt als spaetere Option offen (Kabel vom Ende zurueck
  zu einem zweiten Port; Kabelbruch faellt dann nicht mehr auf).

## Netzwerkport

EtherCAT braucht einen **eigenen, exklusiven** Netzwerkport.

- Kein Switch, kein Router in der Strecke
- Direktverkabelung: PC-Port → EK1100 Port **"IN"** (oberer RJ45)
- Der eingebaute Port des Rechners bleibt fuer das Heimnetz
- Fuer Entwicklung genuegt ein USB-Ethernet-Adapter (RTL8153, Treiber `r8152`).
  Fuer den Dauerbetrieb im Haus besser eine eingebaute Netzwerkkarte:
  weniger Timing-Jitter, mechanisch zuverlaessiger, eigener Interrupt.

## Rechte

Der Master braucht Raw-Socket-Zugriff (`CAP_NET_RAW`), also root oder
gesetzte Capability. **Fehlende Rechte aeussern sich irrefuehrend als
"kein Interface gefunden"** — das ist die haeufigste Fehlerursache
ueberhaupt und kostet ohne dieses Wissen Stunden.

```bash
sudo setcap cap_net_raw,cap_net_admin+eip ./target/release/<programm>
```

Im Dauerbetrieb laeuft der Dienst als systemd-Unit mit den passenden
Capabilities, nicht als root-Login.

## Die Karte muss eingeschaltet sein

Die zweithaeufigste Fehlerursache, und sie tarnt sich noch besser: **eine Karte,
die niemand eingeschaltet hat.** Sie steht in `ip link show`, sie hat ihren
Namen, der Raw-Socket laesst sich oeffnen und binden — nur verlaesst kein Rahmen
den Rechner. Sichtbar wird das erst als "kein Geraet antwortet", also scheinbar
als Busfehler.

Sie tritt auf, sobald die Karte dem NetworkManager entzogen wird: der schaltete
sie vorher nebenbei mit ein.

**`state DOWN` heisst zweierlei**, und das zu verwechseln kostet Zeit:

```bash
ip -o link show ethercat0
# <BROADCAST,MULTICAST> … state DOWN               → administrativ aus
# <NO-CARRIER,BROADCAST,MULTICAST,UP> … state DOWN → an, aber kein Kabel/kein Strom
cat /sys/class/net/ethercat0/flags   # 0x1003: unterstes Bit ist IFF_UP
```

- **Administrativ aus** (`UP` fehlt in der Klammer): niemand hat die Karte
  eingeschaltet. `sudo ip link set dev ethercat0 up` behebt es. Der Dienst
  prueft `IFF_UP` vor jedem Verbindungsversuch und sagt genau das im Klartext.
- **`NO-CARRIER` bei gesetztem `UP`**: die Karte ist an, am anderen Ende haengt
  nur nichts — Kabel ab oder der Koppler ist stromlos. Das haelt den Dienst
  **nicht** auf: daraus wird eine gewoehnliche Busstoerung, aus der die
  Wiederherstellung zurueckfindet, sobald der Schaltschrank Strom hat.

Wie die Karte dauerhaft eingeschaltet wird, steht in `docs/betrieb.md`,
Abschnitt "Die Karte muss eingeschaltet sein".

## Watchdog

Klemmen schalten ihre Ausgaenge selbstaendig ab, wenn laenger als etwa 100 ms
keine Prozessdaten ankommen. Konsequenzen:

- Bus-Zyklus dauerhaft schnell fahren (5–10 ms)
- Logik-Schritte ueber Zaehler steuern, **nicht** ueber `sleep`
- Ein Absturz der Steuerung bedeutet: alle Relais fallen ab

## Prozessabbild

Digitale Klemmen belegen Bytes, 1 Bit = 1 Kanal:
- EL2008 (8 Ausgaenge) = 1 Byte
- EL1008 (8 Eingaenge) = 1 Byte
- EL1809 (16 Eingaenge) = 2 Byte
- Koppler (EK1100) = 0 Byte

Beckhoff kodiert die Typbezeichnung in die Product-ID:
`0x07d83052` → `0x07D8` = 2008 dezimal → EL2008.

## Rollladenposition

Ist eine **Schaetzung aus Fahrzeit**, keine Messung. Ohne Rueckmeldung driftet
sie.

**Selbstreferenzierung** statt zusaetzlicher Sensoren: Bei Fahrt in eine
Endlage mit Zeitzuschlag fahren (z. B. +10 %). Der Motor stoppt sich an seinem
internen Endschalter selbst. Danach ist die Position sicher bekannt (0 % bzw.
100 %). Da Rollladen im Alltag regelmaessig ganz hochfahren, referenziert sich
das System praktisch taeglich selbst.

## Notlicht (optionales Modul)

Ruhestromprinzip: Ein **zyklisch bedienter** Ausgang haelt ein Relais
angezogen. Faellt die Steuerung aus, faellt der Ausgang ab (dafuer sorgt der
Watchdog von selbst), das Relais faellt ab, der Oeffnerkontakt schaltet die
Notbeleuchtung ein.

- Deckt **Steuerungsausfall** ab (Absturz, Kabel gezogen, Software haengt)
- Deckt **nicht** Netzausfall ab — dafuer waeren gepufferte Leuchten noetig
- Der Ausgang muss zyklisch bedient werden, nicht einmalig gesetzt

## Geplante Klemmen

| Zweck | Klemme |
|---|---|
| Licht 230 V (LED-taugliche Relais, Nulldurchgang) | EL2622-0010 |
| Licht, Solid State (Triac, verschleissfrei) | EL2798 |
| Jalousie/Rollladen 230 V | EL2722 (Triac) oder EL2622 |
| Tor-Impuls, potentialfrei | EL2624 |
| Taster/Schalter 24 V | EL1004 / EL1008 / EL1809 |
| Eingaenge 230 V | EL1704 |
| Temperatur PT100/PT1000 | EL3204 / EL3202 |
| Analog 0–10 V (Helligkeit, Wind) | EL3004 / EL3008 |
| Analog 4–20 mA (lange Leitungen) | EL3044 / EL3048 |
| Koppler | EK1100 |
| Abzweig / Verlaengerung | EK1122 / EK1110 |
| E-Bus-Netzteil (bei langen Straengen) | EL9410 |
| Endkappe (zwingend) | EL9011 |
| DALI (optional, dimmbares Licht) | EL6821 |

Triac-Ausgaenge (EL2722, EL2798) haben **keine Hardware-Verriegelung** — das
gegenseitige Sperren muss zwingend die Software leisten. Fuer maximale
Sicherheit koennen im Schaltschrank zusaetzlich mechanisch verriegelte
Koppelrelais nachgeschaltet werden.
