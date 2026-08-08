# Gestaltung

Verbindliche Vorgaben fuer die Weboberflaeche. Abgeleitet aus dem Entwurf,
der als Screenshots unter `web/entwurf/` liegt.

Der Entwurf selbst ist **nicht** als Vorlage verwendbar — er stammt aus einem
Entwurfswerkzeug mit eigenem Format. Was zaehlt, steht hier.

Bei Zweifelsfaellen gilt: dieses Dokument vor dem Screenshot, `CLAUDE.md` vor
diesem Dokument.

---

## Farbpalette

Als CSS-Variablen anlegen. Zwei Themen, dunkel ist die Vorgabe. Umschaltbar,
und die Wahl bleibt erhalten.

```css
:root, [data-thema="dunkel"] {
  --grund:            oklch(13% 0.012 250);
  --flaeche:          oklch(19% 0.014 250);
  --flaeche-rand:     oklch(30% 0.02 250);
  --raum-grund:       oklch(22% 0.015 250);
  --raum-rand:        oklch(30% 0.018 250);
  --text:             oklch(96% 0.006 90);
  --text-leise:       oklch(66% 0.02 250);

  /* Kachel im Zustand aus */
  --aus-grund:        oklch(25% 0.016 250);
  --aus-rand:         oklch(35% 0.02 250);
  --aus-symbol:       oklch(62% 0.02 250);

  /* Licht an — Bernstein, nur fuer Licht */
  --licht-grund:      oklch(74% 0.15 68);
  --licht-text:       oklch(20% 0.04 68);
  --licht-symbol:     oklch(22% 0.05 68);

  /* unbekannt — Schraffur, keine Farbe */
  --unbekannt-rand:   oklch(40% 0.02 250);
  --unbekannt-text:   oklch(70% 0.02 250);
  --unbekannt-grund:  repeating-linear-gradient(135deg,
                        oklch(24% 0.014 250) 0px, oklch(24% 0.014 250) 8px,
                        oklch(29% 0.016 250) 8px, oklch(29% 0.016 250) 16px);

  /* Stoerung — hell, kein Rot (Rot bleibt der Diagnose) */
  --stoerung:         oklch(88% 0.015 250);

  /* Rollladen — Blau, nur fuer Rollladen */
  --rollladen:        oklch(62% 0.11 235);
  --rollladen-zu:     oklch(34% 0.11 235);
  --rollladen-zu-text: oklch(95% 0.02 235);

  --bahn:             oklch(24% 0.016 250);
  --neutral:          oklch(55% 0.02 250);
}

[data-thema="hell"] {
  --grund:            oklch(95% 0.005 95);
  --flaeche:          oklch(99% 0.003 95);
  --flaeche-rand:     oklch(85% 0.008 95);
  --raum-grund:       oklch(97% 0.004 95);
  --raum-rand:        oklch(88% 0.008 95);
  --text:             oklch(22% 0.012 250);
  --text-leise:       oklch(45% 0.015 250);

  --aus-grund:        oklch(92% 0.006 95);
  --aus-rand:         oklch(80% 0.01 95);
  --aus-symbol:       oklch(48% 0.015 250);

  --licht-grund:      oklch(70% 0.16 65);
  --licht-text:       oklch(20% 0.04 65);
  --licht-symbol:     oklch(22% 0.05 65);

  --unbekannt-rand:   oklch(70% 0.01 95);
  --unbekannt-text:   oklch(45% 0.015 250);
  --unbekannt-grund:  repeating-linear-gradient(135deg,
                        oklch(90% 0.006 95) 0px, oklch(90% 0.006 95) 8px,
                        oklch(85% 0.008 95) 8px, oklch(85% 0.008 95) 16px);

  --stoerung:         oklch(35% 0.02 250);

  --rollladen:        oklch(50% 0.12 235);
  --rollladen-zu:     oklch(84% 0.07 235);
  --rollladen-zu-text: oklch(24% 0.09 235);

  --bahn:             oklch(90% 0.006 95);
  --neutral:          oklch(48% 0.02 250);
}
```

**Farbzuordnung ist verbindlich:** Bernstein gehoert dem Licht, Blau dem
Rollladen. Gruen und Rot sind fuer die spaetere Diagnoseansicht reserviert und
kommen in der Bedienung nicht vor.

---

## Die fuenf Zustaende

Jedes Geraet zeigt genau einen davon. Sie muessen ohne Text unterscheidbar
sein — der Text ist Bestaetigung, nicht Traeger.

| Zustand | Woher | Darstellung |
|---|---|---|
| **an** | Wert vorhanden, wahr | volle Farbflaeche (Licht: Bernstein) |
| **aus** | Wert vorhanden, falsch | neutrale Flaeche mit Rand |
| **unbekannt** | Wert ist `null` — die Quelle hat nie gemeldet | Schraffur. Nicht wie "aus" |
| **wird geschaltet** | befohlen, Wert noch nicht nachgezogen | ruhiger Puls, Text "wird geschaltet …" |
| **keine Rueckmeldung** | laenger als 1 s befohlen ohne Aenderung | heller Rand, Text "keine Rueckmeldung" |

`null` ist **nicht** `false`. Ein Datenpunkt ohne Wert darf niemals als "aus"
erscheinen — er sagt nichts aus, und das muss man sehen.

---

## Masse und Trefferflaechen

- Jede bedienbare Flaeche mindestens **48 x 48 px**, am Wandpanel besser 60.
- Schriftgroessen und Trefferflaechen skalieren **nicht** mit der
  Bildschirmbreite. Ein Finger ist immer gleich gross.
- Zwischen benachbarten Bedienelementen mindestens **12 px** Abstand, zwischen
  Anzeige und Tastenreihe mehr — sonst greift man daneben.
- Sichtbare Marken duerfen schmal sein; ihre Greifflaeche nicht.

### Zwei Anordnungen

- **breit** (Wandpanel): Raeume als Zeilen untereinander, Geraete nebeneinander
  in der Zeile. Bei acht Raeumen mit je zwei bis vier Geraeten moeglichst ohne
  Scrollen.
- **schmal** (Handy): Raeume als gestapelte Karten, Geraete darin. Scrollen ist
  hier normal.

Dieselben Bedienelemente, nur andere Anordnung.

---

## Bedienregeln

### Grundsatz

Schaltflaechen aendern beim Druecken **weder Groesse noch Position**. Sonst
verrutscht das Layout und man tippt daneben. Rueckmeldung ueber Helligkeit,
Rand oder einen kurzen Impuls.

Die Anzeige zeigt das **Ist**, nie den Wunsch. Nach dem Antippen erscheint der
Wartezustand, nicht der Zielzustand.

### Meldungen

Meldungen stehen unter dem Kopf, **die neueste oben**, und jede trägt Datum und
Uhrzeit. Eine neue Meldung ersetzt keine alte: wer drei Kanäle hintereinander
benennt, hat drei Vorgänge gemacht und soll drei Antworten sehen. Ein Fehler
darf nicht von der nächsten Bestätigung überschrieben werden.

- **Bestätigungen** verschwinden nach ein paar Sekunden von selbst.
- **Fehler** bleiben stehen, bis jemand sie wegklickt — jede Meldung hat dafür
  ihr eigenes Kreuz rechts.
- Der Stapel ist begrenzt; ist er voll, fällt die **älteste** Meldung heraus.

Der Text sagt, was tatsächlich geschieht. Ein Ausgang, der beim Umbenennen
zurückgesetzt wird, „startet aus“ — ein Eingang wird nicht geschaltet, er
meldet nur, und darf das auch nicht behaupten.

**Ein Verbindungsabriss ist keine Meldung, sondern ein Zustand der Seite.** Er
steht als Band über dem Stapel, solange er gilt, und lässt sich nicht
wegklicken; wegklickbar wäre nur die Anzeige, nicht der Abriss.

### Zwei Störungen, zwei Bänder

Sie dürfen nicht wie dieselbe aussehen, denn sie führen zu verschiedenen
Handlungen:

| Band | Was fehlt | Was die Seite noch weiß |
|---|---|---|
| **Keine Verbindung zur Anlage** | Browser ↔ Server | nichts; alle Werte sind der letzte Stand |
| **Die Anlage erreicht ihre Klemmen nicht** | Server ↔ Bus | genau, was los ist — seit wann, welcher Versuch, welcher Grund |

Beim Verbindungsabriss sind die Bedienelemente **gedämpft und gesperrt**: kein
Befehl käme an. Bei einer Busstörung bleiben sie **bedienbar** — die Anlage
nimmt jeden Befehl an und führt ihn aus, sobald der Bus antwortet. Das gehört
im Text dazugesagt, sonst drückt man ratlos ein zweites Mal.

Die Gerätezustände sind während einer Busstörung **unbekannt** (Schraffur),
nicht „aus“. Was die Klemmen zuletzt gemeldet haben, ist eine Aussage über die
Vergangenheit.

### Licht

Antippen schaltet um. Mehr nicht.

### Dimmbares Licht (Phase 5)

Antippen schaltet an/aus. Auf der Kachel ein Fuellstand mit Prozentwert.
Der Schieber zum Dimmen sitzt in der Detailansicht.

### Rollladen

> **Stand heute:** Die Positionsverfolgung gibt es seit Phase 2b — im
> **Backend**. Position und Fahrziel stehen ueber REST und WebSocket bereit,
> das Totmannprinzip fuer das Gedrueckthalten ist in der Sicherheitsschicht
> erzwungen, und eine Zielposition laesst sich anfahren.
>
> Die **Oberflaeche** dazu fehlt noch: gebaut ist weiterhin nur die reduzierte
> Fassung — drei Tasten (Auf, Stop, Ab) und der Zustand als Text. Kein
> Schieber, keine zwei Marken, keine Prozentangabe, kein Gedruecktahlten. Alles
> Folgende beschreibt, was daraus wird.
>
> Waehrend der Umschaltpause zeigt die Kachel den Wartezustand — dieselbe
> Strichelung wie beim Schalten. Das ist Absicht: die Anlage arbeitet dann
> korrekt, sie ist nur absichtlich langsam. Als Stoerung darf das nie
> erscheinen; die Frist dafuer steht in `js/zustand.js`.

**Prozent-Konvention, ueberall gleich:**
```
0 %   = ganz oben, Fenster frei
100 % = ganz unten, geschlossen
```

Die Fuellung stellt den **Rollladen selbst** dar und waechst **von oben nach
unten** — wie das Behanglaufwerk am Fenster. Ein leerer Balken heisst offen.

**Auf/Ab-Tasten, zwei Gesten:**
- kurzes Antippen: faehrt bis zur Endlage durch
- Gedruecktahlten: faehrt nur, solange der Finger liegt; Loslassen stoppt

**Schieber auf der Kachel** ist bedienbar, aber gegen Streifen geschuetzt: Er
folgt dem Finger erst nach kurzem Halten (~300 ms) und einem sichtbaren
"entriegelt"-Impuls.

**Zwei Marken, solange gefahren wird:**
- Ist-Position: kraeftig, die Hauptmarke
- Soll-Position: schwaecher, als Umriss oder gestrichelt

Waehrend der Fahrt wandert die Ist-Marke zur Soll-Marke. Am Ziel verschwindet
die Soll-Marke. Grund: Ein Rollladen faehrt etwa zwanzig Sekunden — ohne die
zweite Marke spraenge der Griff unter dem Finger zurueck.

**Position unbekannt:** Strich statt Prozentzahl, Bedienelement schraffiert.
Gilt nach jedem Neustart und nach jeder Busstoerung, bis der Rollladen einmal
in einer Endlage war — und dauerhaft, solange fuer ihn keine Fahrzeit gemessen
ist. Die API schickt dafuer `null`, und `null` ist **nicht** null Prozent:
ein Rollladen, dessen Lage niemand kennt, darf nie als „ganz offen"
erscheinen. Dieselbe Regel wie bei einem Datenpunkt ohne Wert.

### Schiebergriffe

Der Griff ist **breiter als seine Bahn** und ueberragt sie beidseitig. Ein
Griff, der schmaler ist als die Bahn, wirkt aufgesetzt.

### Zentralbefehle

"Alle Lichter" und "Alle Rollladen", jeweils mit Symbol und lesbarem Namen —
aus zwei Metern erkennbar, ohne den Kleintext zu lesen.

Beide verlangen eine **bewusste Ziehgeste**, keinen Tastendruck. Der
Rollladen-Schieber laesst sich aus der Mitte nach beiden Seiten ziehen (auf /
ab), damit es keinen Mischfall gibt, in dem eine Richtung fehlt.

---

## Neue Ansichten

Neue Ansichten benutzen die **vorhandenen Klassen und CSS-Variablen**. Braucht
eine Ansicht einen Farbwert, einen Abstand oder eine Größe, die es noch nicht
gibt, wird dafür eine **Variable angelegt** — nie ein fester Wert direkt in eine
Regel geschrieben.

Grund: Die Oberfläche soll später optisch überarbeitet werden können, ohne dass
jede Ansicht einzeln angefasst werden muss.

---

## Was nicht

- **Keine Mischmodi** (`mix-blend-mode`) fuer Fuellungen. Auf farbigem
  Untergrund wird der Balken damit unlesbar. Feste Farbwerte mit geprueftem
  Kontrast, notfalls je Zustand eigene.
- **Keine Farbe als alleinige Positionsanzeige.** Ein halb gefahrener Rollladen
  waere als Mischfarbe nicht ablesbar. Fuellstand traegt die Information;
  Farbe nur zusaetzlich fuer "ganz geschlossen".
- **Keine erfundenen Werte.** Kein Wetter, keine Statistik, keine Kacheln fuer
  Funktionen, die es nicht gibt.
- **Kein grelles Weiss im dunklen Thema.** Das Panel haengt im Flur und soll
  nachts nicht blenden.
