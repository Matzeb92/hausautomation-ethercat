# Phasenplan

Grundregel: **Phase 1 bleibt bewusst brutal klein.** Keine Vorgriffe auf
spaetere Phasen, ausser dort, wo das Datenmodell es ohnehin vorsehen muss.

Jede Phase gilt erst als fertig, wenn ihr Abnahmekriterium erfuellt ist —
und der Nutzer sie eine Woche im Alltag benutzt hat.

| Phase | Inhalt | Fertig, wenn |
|---|---|---|
| **1** | Bus-Scan, Klemmen erkennen, Kanaele benennen und zuordnen, Diagnoseansicht, Licht ein/aus, Verknuepfungen Eingang→Ausgang, Mock-Modus, Konfiguration in SQLite | Eine echte Lampe laesst sich vom Panel schalten |
| **2** | Rollladen: Verriegelung, Umschaltpause, Laufzeitbegrenzung, Positionsschaetzung, Referenzfahrt | Ein Rollladen faehrt sicher auf eine Position |
| **3** | Raumlayout frei konfigurierbar, Gruppen, Zentralschalter, Szenen | Das Panel ist im Alltag benutzbar |
| **4** | Zeitplaene, Astro (Sonnenauf-/untergang), Wetter- und Windautomatik | Rollladen fahren selbstaendig und sicher |
| **5** | Analoge Ein- und Ausgaenge, Dimmen, Temperaturen, Schieberegler | Ein Wert laesst sich stufenlos stellen |
| **6** | Weitere Quellen-Adapter (Photovoltaik per Modbus TCP), Historie, Diagramme | Erzeugung und Verbrauch sind im Panel sichtbar |

## Zusatz zu Phase 1: Verknuepfungen Eingang → Ausgang

Nachgetragen, weil der Phasenplan sie urspruenglich nicht vorsah. Der
Lichtschalter an der Wand schaltet das Licht, ohne dass jemand das Panel
anfasst — n:m, als Konfiguration in der Oberflaeche.

**Das ist Handbedienung, keine Automatik**, und damit kein Widerspruch zu
"Keine Automatik jeder Art" unten: ein Mensch drueckt, nichts entscheidet von
selbst. In der Prioritaetenordnung steht eine Verknuepfung auf Stufe 2, neben
dem Panel und nicht neben dem Zeitplan.

Ausgewertet wird sie im Buszyklus. Warum dort und nicht in der Bedien-Welt,
steht in `docs/architektur.md`, Abschnitt "Verknuepfungen".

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

### Jede Migration macht alle vorhandenen Sicherungsdateien unbrauchbar

`Konfiguration::importieren` nimmt nur die **exakte** Schemaversion an. Steigt
sie — Schemaversion 2 kam mit den Verknuepfungen —, laesst sich jede zuvor
erzeugte Sicherungsdatei nicht mehr einspielen. Das Backup von gestern ist nach
dem Update von heute wertlos.

Die strenge Absage war fuer den **umgekehrten** Fall gedacht: eine Datei aus
einem neueren Programmstand, von der niemand weiss, was von ihr ankaeme. Fuer
eine **aeltere** Datei ist sie die falsche Antwort. Fuer ein System, das ueber
Jahre laufen soll, ist das auf Dauer untragbar: dann gibt es Sicherungen aus
mehreren Jahren, und die aeltesten sind genau die, die im Ernstfall gebraucht
werden.

Was fehlt: Der Import muesste eine aeltere Sicherung **durch die Migrationen
schicken**, statt sie abzuweisen — dieselbe Reihenfolge, die auch die Datenbank
durchlaeuft. Zu klaeren ist dabei, ob die Migrationen auf dem JSON oder auf
einer eingespielten Zwischendatenbank laufen; das Zweite hat den Vorzug, dass
es dieselben SQL-Schritte benutzt, die ohnehin gepflegt werden.

Neuere Sicherungen bleiben abgewiesen. Das ist richtig so.

**Eigener Auftrag.**

### Ein abgelehnter Befehl wird nur gezaehlt, nicht erklaert

Mit den Fahrregeln kann die Sicherheitsschicht Befehle ablehnen. Der Zyklus
zaehlt das in `Betriebszaehler::abgelehnte_befehle` und laeuft weiter; **der
Grund geht dabei verloren.** Der Zaehler wohnt im Kern, und der kennt
`ha-sicherheit` nicht.

Die Faelle, die den Nutzer heute treffen koennten, sind deshalb **vorverlegt**:
jeder Schreibvorgang an der Konfiguration laeuft durch den Stimmigkeitstrichter
und wird zurueckgenommen, wenn er einen Fahrausgang zu einem Schaltausgang
machen wuerde — die Meldung landet im Meldungsstapel und nennt, was im Weg
steht. Was die Anlage im Betrieb nicht ausfuehren wird, entsteht gar nicht erst.
Naeheres in `docs/architektur.md`.

Nicht vorverlegt ist der **Schaltbefehl** auf einen Fahrausgang: er schreibt
nichts und kann deshalb nicht ueber den Stand abgenommen werden. Er wird in
`rest::befehl_senden` einzeln geprueft und dort auch begruendet — nach aussen
mit demselben Kode wie der Trichter, weil es fuer den Bediener dieselbe Lage
ist.

Was bleibt, ist der Rest: eine Ablehnung, die **zur Laufzeit** entsteht — etwa
weil zwei Bedienstellen sich ueberholen. Sie ist heute nur eine Zahl.

**Zu schliessen mit dem strukturierten Logging** (naechster Abschnitt) und mit
der Bedienung, die den Fahrbefehl absetzt.

### Die Laufzeitbegrenzung schützt eine Fahrt, nicht eine Folge von Fahrten

`Fahrpaar::laufzeit` begrenzt, wie lange ein Antrieb **am Stück** fahren darf.
Sie ist gegen den hängenden Fahrbefehl gebaut: einen Fehler in der Software,
eine Bedienung, die den Halt nie schickt, einen Befehl, den niemand
zurücknimmt. Innerhalb einer Fahrt lässt sie sich durch Nachschicken nicht
verlängern — `Fahrstand::fortsetzung` sorgt dafür, und zwar für beide Gesten.

**Was sie nicht abdeckt:** Ist die Grenze gefallen und der Antrieb steht,
beginnt ein gewöhnlicher Fahrbefehl eine **neue** Fahrt mit einem neuen
Zeitfenster. Das ist eine bewusste Entscheidung und nicht das Versehen: nach
dem Ablauf der Begrenzung muss „ab" wieder losfahren, sonst hält der Bediener
die Anlage für defekt. Genau dieser Fehler war schon im Betrieb — der Rollladen
tat nichts, und das Panel meldete nach 1,5 s eine Störung.

Die Kehrseite: wer den Befehl in Dauerschleife schickt, bekommt beliebig viele
Fahrten hintereinander. Ein Client, der alle 200 ms antippt, läuft damit
unbegrenzt.

Das ist kein Bedienfall, sondern eine Grenze der Regel, und sie ist bewusst so
gezogen:

- Für das **Gedrückthalten** greift der Totmann. Ein getasteter Befehl setzt
  dieselbe Fahrt fort, solange der Finger liegt, und erneuert das Zeitfenster
  nie. Wer fünf Minuten hält, bekommt trotzdem nur eine Laufzeit.
- Für **wiederholtes Antippen** greift sie nicht. Physisch fängt das die
  Endabschaltung des Antriebs ab — dieselbe Grenze, auf die sich
  `Fahrpaar::laufzeit` ohnehin verlässt: sie schützt nicht vor einem
  klemmenden Behang und nicht vor einem überlasteten Motor, dafür hat der
  Rohrmotor Endabschaltung und Thermoschutz.

Festgehalten ist das im Test
`abwechselnde_gesten_verlaengern_eine_laufende_fahrt_nicht`. Ein Test ist
allerdings der falsche Ort, um eine Zusage zu **suchen**: wer wissen will,
wogegen die Regel schützt, sieht hier nach und nicht in `ha-sicherheit`.

Zu schließen wäre es mit einer Mindestpause zwischen zwei Fahrten desselben
Antriebs. Das wäre eine neue Sicherheitsregel mit eigener Frist, und sie
stünde gegen die Erwartung von oben — deshalb **nicht** nebenbei, sondern als
eigener Auftrag, falls der Bedarf entsteht.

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
