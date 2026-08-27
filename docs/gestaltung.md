# Gestaltung

Verbindliche Vorgaben für die Weboberfläche. **Dieses Dokument ist die
Quelle** — nicht die Bilder im Repo, von denen es zwei Sorten gibt und keine
davon ist verbindlich:

- `web/entwurf/` sind die **Entwurfsbilder**, aus denen die Vorgaben unten
  einmal abgeleitet wurden. Sie stammen aus einem Entwurfswerkzeug mit eigenem
  Format, zeigen einen Stand von vor der Umsetzung und weichen an Stellen ab,
  an denen die Umsetzung sich als besser erwiesen hat. Sie werden nicht
  ausgeliefert und nicht nachgeführt; sie liegen bei, weil sie die Absicht
  zeigen. **Wer eine Frage zur Gestaltung hat, findet die Antwort hier im Text
  und nicht dort im Bild.**
- `docs/bilder/` sind **Bildschirmfotos der laufenden Anwendung**, aufgenommen
  für die README. Sie zeigen den heutigen Stand — sind aber eine Momentaufnahme
  und keine Vorgabe.

Bei Zweifelsfällen gilt: `docs/regeln.md` vor diesem Dokument, dieses Dokument
vor jedem Bild.

---

## Die Wörter dieser Oberfläche

Sie kommen in diesem Dokument, in `docs/oberflaeche.md` und in den
Quelltextkommentaren durchgehend vor:

- **Kachel** — ein Gerät auf der Bedienseite. Die Fläche ist zugleich Anzeige
  und Schalter: sie zeigt den Zustand und nimmt den Fingerdruck entgegen.
- **Zeile** — alle Kacheln eines Raums nebeneinander, mit dem Raumnamen links.
- **Band** — ein waagerechter Streifen über der ganzen Breite, der eine Lage
  meldet statt etwas zu bedienen: „Bus gestört", „Anmeldung nötig". Es steht
  über dem Inhalt und verdrängt ihn, statt ihn zu überdecken.
- **Ziehgeste** — eine Bedienung, bei der der Finger auf der Fläche bleibt und
  wandert, im Unterschied zum Antippen. Sie ist absichtlich schwerer
  auszulösen: was mit ihr bedient wird, soll nicht aus Versehen passieren.
- **Ziehfläche** — die Fläche, auf der eine solche Geste gilt. Es gibt drei
  davon, siehe „Ziehen bewegt nie die Seite".
- **Detailansicht** — was ein längerer Druck auf eine Kachel öffnet: der
  Schieber für eine Position oder einen Stellwert, dazu Herkunft und Grund
  einer unbekannten Angabe.
- **Trefferfläche** — die Fläche, die ein Finger trifft. Sie ist oft größer als
  das, was man sieht, und dafür gibt es Mindestmaße; siehe „Maße und
  Trefferflächen".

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

  /* Kanalzustand — ausschliesslich in der Diagnose */
  --zustand-an:       oklch(72% 0.17 148);
  --zustand-aus:      oklch(60% 0.19 25);

  /* Rollladen — Blau, nur fuer Rollladen */
  --rollladen:        oklch(62% 0.11 235);
  --rollladen-zu:     oklch(34% 0.11 235);
  --rollladen-zu-text: oklch(95% 0.02 235);

  --bahn:             oklch(24% 0.016 250);
  --neutral:          oklch(55% 0.02 250);

  /* Kippschalter — gedecktes Blau, kein Bernstein: eine Einstellung ist kein
     eingeschaltetes Licht */
  --kipp-aus:         oklch(35% 0.02 250);
  --kipp-an:          oklch(62% 0.08 250);
  --kipp-griff:       oklch(96% 0.006 90);

  /* Dimmbares Licht — derselbe Bernstein, denn es ist ein Licht */
  --fuellstand-grund:  oklch(28% 0.02 68);
  --fuellstand-balken: oklch(66% 0.13 68);

  /* Messwert — kein eigener Farbton, nur die Textfarbe der Zahl */
  --messung-text:      oklch(92% 0.008 90);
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

  --zustand-an:       oklch(52% 0.15 148);
  --zustand-aus:      oklch(52% 0.19 25);

  --rollladen:        oklch(50% 0.12 235);
  --rollladen-zu:     oklch(84% 0.07 235);
  --rollladen-zu-text: oklch(24% 0.09 235);

  --bahn:             oklch(90% 0.006 95);
  --neutral:          oklch(48% 0.02 250);
}
```

**Farbzuordnung ist verbindlich:** Bernstein gehört dem Licht, Blau dem
Rollladen. Grün und Rot gehören der **Diagnose** und kommen in der Bedienung
nicht vor.

### Grün und Rot in der Diagnose

> **Stand heute: in Gebrauch.** Die Diagnoseansicht ist gebaut, und sie ist die
> einzige Stelle, an der `--zustand-an` und `--zustand-aus` vorkommen.

Dort geht es um das nackte Bit an der Klemme — an oder aus, ohne Deutung. Genau
deshalb waren die beiden Farben reserviert: hätten sie in der Bedienung schon
eine Bedeutung, könnten sie hier keine mehr bekommen.

**Die Farbe trägt die Aussage nie allein.** Rot-Grün ist die häufigste
Farbschwäche, und eine Kanalliste, die nur über den Farbton spricht, ist für
einen Teil der Nutzer eine Liste gleich aussehender Punkte. Deshalb zusätzlich:

- **die Form** — „an" ist eine gefüllte Scheibe, „aus" ein Ring mit offener
  Mitte, „unbekannt" die Schraffur aus der Bedienung
- **der Text** daneben, derselbe wie überall: „an", „aus", „unbekannt"

Die fünf Zustände von oben gelten unverändert. `null` bleibt auch hier
**Schraffur** und wird nie rot: ein Kanal, der nie gemeldet hat, ist nicht
„aus". Das ist in der Diagnose sogar der wichtigere Fall — wer beim Einmessen
einen roten Punkt für einen stummen Eingang hält, sucht den Fehler an der
falschen Klemme.

---

## Die fünf Zustände

Jedes Gerät zeigt genau einen davon. Sie müssen ohne Text unterscheidbar
sein — der Text ist Bestätigung, nicht Träger.

| Zustand | Woher | Darstellung |
|---|---|---|
| **an** | Wert vorhanden, wahr | volle Farbfläche (Licht: Bernstein) |
| **aus** | Wert vorhanden, falsch | neutrale Fläche mit Rand |
| **unbekannt** | Wert ist `null` — die Quelle hat nie gemeldet | Schraffur. Nicht wie "aus" |
| **wird geschaltet** | befohlen, Wert noch nicht nachgezogen | ruhiger Puls, Text "wird geschaltet …" |
| **keine Rückmeldung** | länger als 1 s befohlen ohne Änderung | heller Rand, Text "keine Rückmeldung" |

`null` ist **nicht** `false`. Ein Datenpunkt ohne Wert darf niemals als "aus"
erscheinen — er sagt nichts aus, und das muss man sehen.

---

## Maße und Trefferflächen

- Jede bedienbare Fläche mindestens **48 x 48 px**, am Wandpanel besser 60.
- Schriftgrößen und Trefferflächen skalieren **nicht** mit der
  Bildschirmbreite. Ein Finger ist immer gleich groß.
- Zwischen benachbarten Bedienelementen mindestens **12 px** Abstand, zwischen
  Anzeige und Tastenreihe mehr — sonst greift man daneben.
- Sichtbare Marken dürfen schmal sein; ihre Greiffläche nicht.

### Zwei Anordnungen

- **breit** (Wandpanel): Räume als Zeilen untereinander, Geräte nebeneinander
  in der Zeile. Bei acht Räumen mit je zwei bis vier Geräten möglichst ohne
  Scrollen.
- **schmal** (Handy): Räume als gestapelte Karten, Geräte darin. Scrollen ist
  hier normal.

Dieselben Bedienelemente, nur andere Anordnung.

---

## Bedienregeln

### Grundsatz

Schaltflächen ändern beim Drücken **weder Größe noch Position**. Sonst
verrutscht das Layout und man tippt daneben. Rückmeldung über Helligkeit,
Rand oder einen kurzen Impuls.

Die Anzeige zeigt das **Ist**, nie den Wunsch. Nach dem Antippen erscheint der
Wartezustand, nicht der Zielzustand.

### Ziehen bewegt nie die Seite

Wer auf einem Bedienelement zieht, bedient es — die Seite dahinter bleibt
stehen. Am Panel gibt es nur einen Finger, und der kann nicht zugleich einen
Griff führen und rollen. Rollt die Seite trotzdem mit, nimmt der Browser dem
Bedienelement seinen Zeiger weg, und die Geste endet in nichts.

Drei Ziehflächen gibt es: den **Positionsschieber** der Detailansicht, die
**Bahn eines Zentralbefehls** und die **gehaltene Fahrtaste**. Für sie gilt:

- **`touch-action: none`, und zwar samt allem, was darin liegt.** Die Angabe
  vererbt sich nicht, und maßgeblich ist das *getroffene* Element. Eine
  geschützte Bahn mit einem ungeschützten Kind darin ist ungeschützt: die
  Füllung des Schiebers liegt über der Bahn und fast immer unter dem Finger.
  `preventDefault` genügt hier nicht — bei passiven Zuhörern kommt es zu spät.
- **Gerollt wird daneben.** Eine Ziehfläche ist eine Trefferfläche groß, der
  Rest der Kachel und der Zeile bleibt frei. Nur so bleibt eine lange Seite
  bedienbar.

Dazu **friert ein offener Dialog die Seite dahinter ein**. Ein Dialog ist eine
Frage; was dahinter liegt, ist bis zur Antwort nicht bedienbar und darf sich
darum auch nicht bewegen.

Geprüft wird das nicht durch Nachlesen, sondern am geladenen Stilblatt: die
Ziehflächen haben ihre Behauptungen in `pruefung.html`.

### Die Ansicht wechselt nur über die Knöpfe

Ein waagerechter Wisch über den Rand hinaus ist für den Browser ein **Blättern
im Verlauf**, und die Geste gehört ihm, nicht der Seite — `touch-action` auf
den Bedienelementen richtet gegen sie nichts aus. Solange jeder
Bereichswechsel einen Verlaufseintrag anlegte, sprang die Anwendung damit
zwischen Bedienung, Konfiguration und Diagnose hin und her: ein Daumen, der
neben dem Zentralgriff landete, öffnete die Konfiguration, statt alle Rollladen
zu fahren.

Die Wurzel liegt deshalb nicht in der Geste, sondern im Verlauf:

- **Ein Bereichswechsel legt keinen Verlaufseintrag an.** Die Adresse wandert
  mit (`history.replaceState`), der Verlauf bleibt stehen. Wo es nichts zu
  blättern gibt, verstellt auch kein Wisch etwas — gleich, woher er kommt.
- **Auch der Start legt keinen an.** Ein Eintrag auf Vorrat, der die
  Zurück-Taste abfängt, war der erste Versuch — und war zugleich das Einzige,
  was ein Wisch überhaupt erreichen konnte. Solange er dastand, führte jeder
  Wisch irgendwohin: trug er noch den Anker vom letzten Neuladen, öffnete er
  die Konfiguration. Öffnet der Kiosk das Panel als erste Seite, hat der
  Verlauf jetzt einen einzigen Eintrag, und Wisch wie Zurück-Taste laufen ins
  Leere. Das ist der Zweck.
- **Was vorher im Verlauf stand, gehört nicht der Anwendung.** Führt ein Schritt
  dorthin und bleibt im selben Dokument, zieht `anker.festhalten` die Adresse
  still zurück — wieder mit `replaceState`. Einen Schritt auf eine **andere**
  Seite fängt es nicht ab; dort ist das Dokument schon fort.
- **`overscroll-behavior: none` auf `html` und `body`.** Hält die Geste
  zusätzlich schon ab, damit die Seite unter dem Finger nicht federt. Auf
  beiden Elementen, weil je nach Browser mal das eine und mal das andere rollt
  und die Angabe sich nicht vererbt.
- **Am Panel nimmt der Browser die Geste gar nicht erst an.** Das ist die
  einzige Stelle, die auch den letzten Fall abdeckt, denn die Geste gehört ihm.
  Sein Swipe-Tracker schiebt dabei **die ganze Seite** seitlich weg und lässt
  sie zurückfedern. Das sieht aus wie ein Panelwechsel der Anwendung und ist
  keiner: eine eigene Wischnavigation zwischen den drei Bereichen hat sie nie
  gehabt — gewechselt wird über `hidden`, und Zeigerereignisse hängen allein an
  den beiden Schiebern und den Fahrtasten. Wer den Verdacht noch einmal fasst,
  sucht nach `touchstart`, `swipe` und `scroll-snap`; nichts davon kommt vor.
  Und `touch-action` richtet gegen den Tracker nichts aus, weil der eine Ebene
  über dem Inhalt arbeitet.

  Drei Einstellungen schalten ihn ab, **geprüft gegen Firefox 153** — Namen und
  Standardwerte stammen aus `omni.ja` und `libxul.so` des installierten Pakets,
  nicht aus dem Gedächtnis:

  ```
  browser.gesture.swipe.left     ""      (Standard: "Browser:BackOrBackDuplicate")
  browser.gesture.swipe.right    ""      (Standard: "Browser:ForwardOrForwardDuplicate")
  widget.disable-swipe-tracker   true    (Standard: false)
  ```

  Die ersten beiden lösen die Tastenbindung, die dritte schaltet den Tracker ab,
  der die Geste überhaupt erkennt — und damit auch die Schiebeanimation. Dazu
  wahlweise `apz.overscroll.enabled = false`, wenn die Seite unter dem Finger
  nicht einmal mehr federn soll.

  Gesetzt werden sie am Kiosk — über `about:config`, eine `user.js` im Profil
  oder `programs.firefox.preferences` in der NixOS-Konfiguration. Sie gehören
  ans Panel und nicht in die Anwendung: an einem Arbeitsplatz-Browser ist das
  Blättern per Wisch richtig, und eine Webseite, die es abschaltet, wäre
  übergriffig.

Nach einem **Neuladen** steht der Nutzer weiterhin da, wo er war — die Adresse
trägt den Bereich ja nach wie vor.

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

### Dimmbares Licht

> **Stand heute: gebaut.** Was hier steht, beschreibt den Zustand und nicht
> mehr das Ziel.

Antippen schaltet an/aus. Auf der Kachel ein Füllstand mit Prozentwert.
Der Schieber zum Dimmen sitzt in der Detailansicht.

**Es sind zwei Tasten und nicht eine.** Die große Fläche schaltet, eine kleine
daneben öffnet den Schieber — sonst müßte die Kachel raten, ob ein Tipper
„umschalten" oder „aufmachen" heißt. Beide sind eine Trefferfläche groß.

**Der Füllstand wächst von unten nach oben**, anders als beim Rollladen. Dort
stellt die Füllung den Behang dar und fällt deshalb von oben; hier stellt sie
das Licht dar, und mehr Licht ist mehr Balken. Bernstein wie jedes Licht — ein
dimmbares ist eines.

`null` bleibt `null`: ohne Meldung **verschwindet der Balken**, statt auf null
zu stehen. Ein leerer Füllstand hieße null Prozent, und das ist eine Aussage
über die Lampe, die niemand belegen kann. Die Schraffur der Kachel trägt sie.

**Es gibt hier keinen Wartezustand.** Die Seite kennt den Zielwert nicht — bei
„an" entscheidet die Anlage aus der erinnerten Helligkeit, und ein gestellter
Wert wird auf die Grenzwerte des Kanals gekappt. Ein Wartezustand, der auf den
falschen Zielwert wartet, ginge nie wieder weg; wer 80 % schickt und 60 %
zurückbekommt, hat keine fehlende Rückmeldung, sondern genau die Antwort, die
Sicherheitsregel 5 verspricht. Der Ist-Wert steht ohnehin nach einem Abholtakt
da.

**Ohne eingetragene Grenzwerte ist der Schieber gesperrt**, mit sichtbarem
Grund — dieselbe Regel wie bei einer unbekannten Position und aus demselben
Grund: ein Bedienelement, das sich ziehen läßt und erst beim Loslassen absagt,
hat den Bediener schon zielen lassen.

### Temperatur und Meßwert

Eine Zahl, keine Taste. Ein Fühler meldet, er wird nicht gestellt — eine
Fläche, die aussieht wie eine Taste und keine ist, wäre schlechter als keine.
Er trägt deshalb auch keinen der fünf Zustände: er ist weder an noch aus.

**Eine Nachkommastelle und nicht mehr.** Eine EL3204 löst 0,1 °C auf, und das
Totband im Kern läßt nichts Feineres durch; weitere Stellen wären erfundene
Genauigkeit.

Ohne Meldung ein **Strich** und die Schraffur, nie eine Null: eine Temperatur
von 0,0 °C sieht aus wie eine Messung.

**Kein eigener Farbton.** Ein Fühler hat keinen Zustand, den eine Farbe trüge;
er hat eine Zahl. Die steht in der Textfarbe, die Kachel bleibt die neutrale
Fläche.

Das Sinnbild des Meßwerts ist ein **Zeigerinstrument** und bewußt kein Windrad
und keine Sonne: dieselbe Geräteart trägt Wind, Helligkeit und Regen, und ein
Bild, das eine davon meint, wäre bei den anderen falsch.

### Gruppen

Eine Gruppenkachel trägt **keinen** der fünf Zustände. Die gelten je Gerät, und
die Mitglieder einer Gruppe können sich uneinig sein — „an" wäre dann eine
Behauptung über die Anlage, die nicht stimmt. Die Kachel bleibt neutral wie eine
im Zustand aus, und was sie sagt, ist eine **Auszählung**: „3 von 5 an". Weiß
die Seite von keinem Mitglied etwas, steht nur die Zahl der Mitglieder da.

Weil es keinen Zustand gibt, gibt es auch kein Gegenteil: die Fläche ist keine
Taste. Eine schaltbare Gruppe trägt **Ein** und **Aus** als zwei getrennte
Tasten, gleich breit — zwei verschieden breite Tasten nebeneinander sehen aus,
als wäre die eine wichtiger. Eine fahrbare Gruppe trägt dieselbe Tastenreihe wie
eine Rollladenkachel.

Bei Antrieben zählt nichts: „an" gibt es dort nicht, und eine Zahl über halb
gefahrene Rollladen wäre erfunden.

### Rollladen

> **Stand heute: gebaut** — Backend in Phase 2b, Oberfläche in Phase 2c.
> Positionsanzeige, Detailansicht mit Schieber, zwei Marken, Feintasten,
> Tippen und Gedrückthalten. Was hier steht, beschreibt den Zustand und nicht
> mehr das Ziel.
>
> Zwei Abweichungen von dem, was unten stand, beide aus dem Bauen heraus:
>
> Die **Positionsanzeige der Kachel** steht in der Zustandszeile („45 % ·
> fährt ab") und nicht als eigene Spalte. Als Spalte nahm sie dem Gerätenamen
> die letzten Pixel, und breiter lässt sich die Kachel nicht machen — ihre
> Breite ergibt sich aus der Spaltenzahl des Rasters.
>
> Der **Streifschutz** des Schiebers ist keine Verzögerung, sondern seine
> Lage: in der Raumzeile gibt es keinen Schieber, er steht in der
> Detailansicht. Wer eine genaue Position will, macht sie auf; beim
> Vorbeigehen lässt sich nichts verstellen. Das erfüllt denselben Zweck ohne
> ein Bedienelement, das erst nach 300 ms reagiert.
>
> Während der Umschaltpause zeigt die Kachel den Wartezustand — dieselbe
> Strichelung wie beim Schalten. Das ist Absicht: die Anlage arbeitet dann
> korrekt, sie ist nur absichtlich langsam. Als Störung darf das nie
> erscheinen; die Frist dafür steht in `js/zustand.js`.

**Prozent-Konvention, überall gleich:**
```
0 %   = ganz oben, Fenster frei
100 % = ganz unten, geschlossen
```

Die Füllung stellt den **Rollladen selbst** dar und wächst **von oben nach
unten** — wie das Behanglaufwerk am Fenster. Ein leerer Balken heißt offen.

**Auf/Ab-Tasten, zwei Gesten:**
- kurzes Antippen: fährt bis zur Endlage durch — und referenziert dabei die
  Position
- Gedrückthalten: fährt nur, solange der Finger liegt — referenziert ebenso,
  sobald zusammen eine Fahrdauer in dieselbe Richtung zusammengekommen ist,
  auch über mehrere Drücke hinweg

**Das Aufhören ist dabei die Sicherheitsfunktion, nicht das Anfangen.** Ein
gehaltener Fahrbefehl gilt im Backend 300 ms; die Oberfläche schickt ihn nach,
solange der Finger liegt. Sauberes Loslassen ist nur einer von vielen Wegen,
wie ein Finger verschwindet — daneben ein abgebrochener Zeiger, ein
Fokuswechsel, ein Tabwechsel, ein Verbindungsabriss, ein abgestürzter
Renderer.

Eine Liste solcher Ereignisse wäre eine Sperrliste, und die vergessene Zeile
ist ein Antrieb, der weiterfährt, wenn niemand mehr zusieht. Die Regel steht
deshalb andersherum: **nachgeschickt wird nur, solange positiv feststeht, dass
der Finger liegt** — geprüft in jedem Takt, nicht bei einem Ereignis. Fällt
die Seite ganz aus, wird nichts geschickt, und der Antrieb steht. Der Ausfall
ist der sichere Zustand. Umgesetzt in `js/halten.js`.

**Der Schieber sitzt in der Detailansicht**, nicht auf der Kachel. Das ist der
Streifschutz: in einer Raumzeile würde er beim Vorbeigehen verstellt, und eine
Zeile ist eine Übersicht. Wer eine genaue Position will, tippt die Kachel an.

Beim Ziehen folgt der Griff dem Finger; erst beim Loslassen geht ein
Fahrbefehl auf die Zielposition. Während des Ziehens geht **nichts** hinunter
— sonst wäre jede Fingerbewegung eine Fahrt, und der Antrieb ruckelte
hinterher.

Bei **unbekannter Position ist das Ziehen gesperrt**, mit sichtbarem Grund:
ohne Position gibt es keine Richtung zum Ziel. Das Backend weist es ohnehin
ab, aber ein Bedienelement, das sich ziehen lässt und erst beim Loslassen
absagt, hat den Bediener schon zielen lassen.

**Zwei Marken, solange gefahren wird:**
- Ist-Position: kräftig, die Hauptmarke
- Soll-Position: schwächer, als Umriss oder gestrichelt

Während der Fahrt wandert die Ist-Marke zur Soll-Marke. Am Ziel verschwindet
die Soll-Marke. Grund: Ein Rollladen fährt etwa zwanzig Sekunden — ohne die
zweite Marke spränge der Griff unter dem Finger zurück.

**Position unbekannt:** Strich statt Prozentzahl, Bedienelement schraffiert.
Gilt nach einer Busstörung für die Antriebe, die dabei fuhren, und nach einem
Neustart, bis der Rollladen einmal in einer Endlage war — und dauerhaft,
solange für ihn keine Fahrdauer gemessen ist.

**Und immer mit dem Grund daneben, nie als Sammelmeldung.** „Die Position ist
unbekannt" stand für fünf verschiedene Lagen, die Verschiedenes verlangen:
messen, referenzieren, oder gar nichts. Wer den Strich sieht, liest deshalb
daneben, woran es liegt — „noch nie referenziert", „Fahrdauer fehlt", „seit dem
Neustart um 03:12", „Fahrt wurde unterbrochen", „Fahrdauer wurde geändert". Die
Uhrzeit gehört dazu: sie macht aus einer Meldung, die nach Fehler aussieht,
eine, die nach Stromausfall aussieht.

In der **Detailansicht** steht darunter der letzte gespeicherte Wert mit
Zeitstempel — „Zuletzt gespeichert: 62 % um 07:14". Er wird gezeigt, nicht
verwendet: er beantwortet die Frage, die als nächste kommt, und die Anlage
rechnet mit ihm nicht.

Der Neustart hat eine Ausnahme: ein Antrieb, der in der Konfiguration als
**nicht von Hand verstellbar** eingetragen ist, kommt mit seiner letzten
Position hoch und ist sofort bedienbar — auch dann, wenn er fuhr, als der
Prozess endete. Ohne Strom bewegt er sich nicht, und die Klemme schaltet nach
100 ms ab; er steht dann höchstens einen kleinen Zuschlag weiter, und den
bekommt die Position aufgeschlagen. Der Haken sitzt in der Gerätezeile der
Konfiguration und ist **vorgewählt**: die Steuerung nimmt an, dass jemand
kurbeln kann, bis der Nutzer das Gegenteil sagt. Die API schickt für eine
unbekannte Position `null`, und `null` ist **nicht** null Prozent: ein
Rollladen, dessen Lage niemand kennt, darf nie als „ganz offen" erscheinen.
Dieselbe Regel wie bei einem Datenpunkt ohne Wert.

### Schiebergriffe

Der Griff ist **breiter als seine Bahn** und überragt sie beidseitig. Ein
Griff, der schmaler ist als die Bahn, wirkt aufgesetzt.

### Kippschalter

Für Einstellungen, die **keine Bedienung** sind: „heute aussetzen" an einem
Zeitplan. Eine Bahn, ein runder Griff, zwei Zustände — links aus, rechts an.

**Er heißt nicht „Schieber".** Dieses Wort ist in dieser Oberfläche der
Positionsregler eines Antriebs, und zwei verschiedene Dinge unter demselben
Namen verwechselt jeder — im Code wie am Panel. Die CSS-Klasse ist
`kippschalter`.

**Er ist keine Ziehgeste.** Die Ziehgeste ist der Schutz gegen die große,
versehentliche Handlung; hier wird nichts gefahren, sondern eine Einstellung
umgelegt, und sie ist folgenlos umkehrbar. Ein Antippen genügt.

**Eigene Farben** (`--kipp-an`, `--kipp-aus`, `--kipp-griff`), gedecktes Blau
statt Bernstein: er darf nicht aussehen wie ein eingeschaltetes Licht. Was er
einstellt, ist kein Gerätezustand.

Die Trefferfläche ist der ganze Schalter samt Beschriftung, nicht die Bahn
allein. Das Kästchen selbst bleibt im Dokument — für Tastatur und Schirmleser —
und ist nur unsichtbar; der Fokus ist an der Bahn zu sehen.

Neben dem Schalter steht immer, **was gerade gilt**, mit konkretem Zeitpunkt:
„ausgesetzt, wieder morgen 20:47". Ein Schalter, an dem nur „ausgesetzt" steht,
zwingt zum Nachrechnen.

### Zentralbefehle

> **Stand heute: gebaut.** Was hier steht, beschreibt den Zustand und nicht mehr
> das Ziel. Eine Erweiterung gegenüber dem Entwurf ist unten vermerkt.

"Alle Lichter" und "Alle Rollladen", jeweils mit Symbol und lesbarem Namen —
aus zwei Metern erkennbar, ohne den Kleintext zu lesen.

Beide verlangen eine **bewusste Ziehgeste**, keinen Tastendruck. Der
Rollladen-Schieber lässt sich aus der Mitte nach beiden Seiten ziehen (auf /
ab), damit es keinen Mischfall gibt, in dem eine Richtung fehlt.

**Angefasst wird die ganze Bahn, nicht nur der Griff.** Der Griff ist eine
Trefferfläche breit, die Bahn geht über die ganze Kachel — nähme nur der Griff
den Zug an, wäre jeder Daumen daneben eine Geste, die ins Leere läuft. Und weil
daneben die Seite rollt, wurde daraus am Panel ein Blättern im Verlauf und
damit ein Bereichswechsel: eine Geste, die alle Rollladen fahren sollte, öffnete
die Konfiguration. Der Griff ist die **Anzeige** der Geste, nicht ihre
Bedingung. Dass der Wisch überhaupt nichts mehr wechseln kann, steht unter
„Die Ansicht wechselt nur über die Knöpfe".

Er läuft dabei nicht unter den Finger, sondern folgt dem Weg ab dem
Ansatzpunkt: gemessen wird der Zug, nicht die Stelle. Sonst spränge er beim
Anfassen quer über die Bahn, und der Weg bis zur Schwelle wäre je nach
Ansatzpunkt ein anderer.

**Beide Zentralbefehle bekommen dieselbe Geste**, auch das Licht: links ist
„aus" beziehungsweise „auf", rechts „an" beziehungsweise „ab". Zwei
verschiedene Gesten für zwei nebeneinanderliegende Kacheln wären zwei Dinge zu
lernen, und der Mischfall-Grund gilt beim Licht genauso — „alle an" muss
erreichbar sein, ohne dass es dafür einen Modus gibt.

Beim Rollladen ist die Bahn bewusst **waagerecht** und nicht senkrecht wie der
Positionsschieber der Detailansicht: das hier ist ein Richtungs- und kein
Positionsregler. Zwei senkrechte Schieber mit verschiedener Bedeutung wären
eine Falle; ▲ und ▼ an den Enden tragen die Zuordnung.

**Die Schwelle ist die Geste.** Ausgelöst wird erst jenseits von 40 % der halben
Bahn, mindestens aber 44 px — die zwei Bedingungen zusammen sind dasselbe Maß
auf jedem Gerät. Auf einem schmalen Handy wären 40 % einer halben Bahn ein paar
Millimeter, weniger als das Wackeln beim Antippen; ein Schwellenwert, den man
mit einem Streifen erreicht, wäre derselbe Knopf mit mehr Schritten. Die Zahlen
stehen in `js/zustand.js` und haben ihre Behauptungen in `pruefung.html`.

Ab der Schwelle sagt die Bahn es an: der Rand wird kräftiger. Sonst ist die
Schwelle eine Zahl, die nur der Code kennt, und der Bediener erfährt erst am
Ergebnis, ob er weit genug gezogen hat.

**Während des Ziehens geht nichts hinunter** — dieselbe Regel wie beim
Positionsschieber, erst das Loslassen erzeugt einen Befehl. Der Griff federt
danach immer in die Mitte zurück: er ist ein Auslöser und kein Zustand. Ein
abgebrochener Zeiger löst **nicht** aus; ein Befehl an das ganze Haus, den
niemand bestätigt hat, wäre geraten.

**Die Kachel zeigt keinen Zustand**, wie die Gruppenkachel und aus demselben
Grund. Was sie zeigt, ist eine Auszählung.

Ein Zentralbefehl, für den es kein Gerät gibt, steht **gar nicht** da: ein
Bedienelement, das nichts befehligt, ist schlechter als keins.

#### Der zentrale Halt

**Nicht im Entwurf, beim Bauen dazugekommen.** Eine ausgelöste Zentralfahrt
fährt jeden Antrieb bis in die Endlage, und ohne diesen Griff gäbe es keinen
Weg, sie alle wieder anzuhalten — nur einzeln, Kachel für Kachel.

Antippen des ruhenden Griffs hält an. Er braucht kein eigenes Bedienelement: der
Griff steht in der Mitte genau dort, wo der Finger ohnehin ansetzt. Das
widerspricht dem „kein Tastendruck" nicht — das galt dem Zentral*befehl*. Halt
ist die sichere Richtung und muss leicht erreichbar sein.

**Nur der Griff hält an, nicht die ganze Bahn.** Gezogen wird überall, getippt
wird in der Mitte. An den Enden steht „auf ▲" beziehungsweise „ab ▼" — eine
Fläche, die nach Richtung aussieht und beim Antippen anhält, wäre eine Falle.
Ein Tipper neben den Griff tut deshalb **nichts**.

Beim Licht gibt es nichts anzuhalten; ein Antippen tut dort **nichts**. Lieber
keine Wirkung als eine geratene.

#### Über die Tastatur

Der Griff ist eine Taste und kein `div`: ein Bedienelement, das nur auf einen
Zeiger hört, ist für Tastatur und Sprachausgabe totes Blech. Die Pfeiltasten
sind das Gegenstück zur Ziehrichtung, Eingabe und Leertaste halten an. Was es
**nicht** gibt, ist ein Auslösen über einen einzigen Druck ohne Richtung — genau
das wäre der Knopf, den dieser Abschnitt ausschließt.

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

- **Keine Mischmodi** (`mix-blend-mode`) für Füllungen. Auf farbigem
  Untergrund wird der Balken damit unlesbar. Feste Farbwerte mit geprüftem
  Kontrast, notfalls je Zustand eigene.
- **Keine Farbe als alleinige Positionsanzeige.** Ein halb gefahrener Rollladen
  wäre als Mischfarbe nicht ablesbar. Füllstand trägt die Information;
  Farbe nur zusätzlich für "ganz geschlossen".
- **Keine erfundenen Werte.** Kein Wetter, keine Statistik, keine Kacheln für
  Funktionen, die es nicht gibt.
- **Kein grelles Weiß im dunklen Thema.** Das Panel hängt im Flur und soll
  nachts nicht blenden.
