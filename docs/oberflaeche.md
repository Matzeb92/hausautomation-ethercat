# Oberfläche

Webanwendung, im Browser bedienbar. Am Touch-Panel im Kiosk-Modus (Vollbild
ohne Adressleiste), gleichzeitig von Handy und Laptop erreichbar. Alle Clients
sehen denselben Zustand — Aktualisierung per WebSocket, kein Polling.

Drei klar getrennte Bereiche.

## 1. Bedienung (Touch-Panel)

- **Raumweises Layout**: pro Raum eine Zeile oder Kachel mit allen Geräten
  dieses Raums (Licht, Rollladen, …)
- Reihenfolge der Räume und Zusammenstellung der Geräte **frei
  konfigurierbar** — beides über Auf/Ab in der Konfiguration. Die Reihenfolge
  der Geräte zählt dabei **je Raum**: über die Raumgrenze schiebt kein Pfeil,
  sondern die Raumauswahl an der Gerätezeile. „Ohne Raum" ist eine Zeile wie
  jede andere und hat eine eigene Reihenfolge
- Von weit nach eng: **Szenen**, **Zentralbefehle**, **Gruppen**, dann die
  Räume — und ganz unten die **Zeitpläne**, die nichts bedienen, sondern sich
  für heute aussetzen lassen
- Große Bedienflächen, für Finger ausgelegt
- Bei typischer Raumzahl ohne Scrollen bedienbar
- Zustand sofort sichtbar (Licht an/aus, Rollladenposition)

### Szenen am Panel

Ganz oben, über den Zentralbefehlen: einen Zustand herzustellen ist im Alltag
häufiger, als ein einzelnes Gerät zu bedienen.

Eine Szene ist ein **Knopf**, kein Ziehen. Das ist der Unterschied zum
Zentralbefehl und er ist beabsichtigt: „Fernsehen" ist benannt und bestimmt und
rührt nur an, was in ihm steht — die Ziehgeste ist der Schutz gegen die große,
versehentliche Handlung, und eine Szene ist keine.

Die Kachel trägt **keinen Zustand**, auch kein „aktiv". Ob das Haus gerade so
dasteht, wie die Szene es hätte, weiß niemand: der Bediener kann danach jede
Lampe einzeln umgeschaltet haben. Sie nennt die Zahl ihrer Ziele.

Eine Szene ohne Ziele steht nicht da — der Knopf täte nichts.

Bleibt ein Schritt liegen — ein Antrieb, dessen Position unbekannt ist —, wird
er **gemeldet**. Der Rest läuft.

### Zentralbefehle am Panel

Ganz oben, über den Gruppen und den Räumen — von weit nach eng. „Alle Lichter"
und „Alle Rollladen", jeweils mit Sinnbild und lesbarem Namen.

Bedient über eine **Ziehgeste aus der Mitte nach beiden Seiten**, nicht über
einen Knopf: „Alle Rollladen ab" gilt dem ganzen Haus und darf nicht im
Vorbeigehen ausgelöst sein. Antippen des ruhenden Griffs hält alle Antriebe an.
Einzelheiten — Schwelle, Rückfedern, Tastatur — in `docs/gestaltung.md`.

**Der Satz wird abgeleitet, nicht gepflegt.** Ein neu angelegtes Licht ist
sofort dabei, ohne dass jemand etwas konfiguriert; eine gepflegte Liste
veraltete, und das fiele erst auf, wenn das Haus beim Weggehen nicht dunkel
wird. Ein Zentralbefehl, für den es kein Gerät gibt, steht gar nicht da.

Wer einen **Ausschnitt** will statt des ganzen Hauses, legt eine Gruppe an.

### Gruppen am Panel

Über den Räumen steht eine Zeile mit den Gruppen — sie fassen zusammen, was
darunter einzeln steht. Eine Gruppenkachel zeigt **keinen Zustand**: die fünf
Zustände aus `docs/gestaltung.md` gelten je Gerät, und fünf Mitglieder können
sich uneinig sein. Was sie zeigt, ist eine **Auszählung** („3 von 5 an"), und
sie ist als solche beschriftet.

Daraus folgt, dass die Fläche keine Taste ist: ohne einen Zustand gibt es kein
Gegenteil, in das ein Antippen umschalten könnte. Eine schaltbare Gruppe trägt
deshalb zwei Tasten — **Ein** und **Aus** —, eine fahrbare dieselben drei wie
eine Rollladenkachel, samt Antippen und Gedrückthalten.

Gemischte Gruppen stehen hier **nicht**: dort gäbe es nichts zu drücken. Sie
stehen in der Konfiguration, samt Grund.

Ein Mitglied, dessen Klemme fehlt, hält die übrigen nicht auf — es wird
gemeldet, und der Rest fährt.

### Rollladen am Panel

Die Rollladenkachel zeigt **drei Tasten — Auf, Stop, Ab** — und darunter
Position und Zustand („45 % · fährt ab"). Antippen der Kachel öffnet die
**Detailansicht**: große Prozentanzeige, senkrechter Schieber mit zwei Marken,
Feintasten in Fünf-Prozent-Schritten, noch einmal Auf/Stop/Ab. Oben rechts ein
**Zahnrad**, das durch die Fahrdauermessung führt.

Das Zahnrad sitzt hier und nicht in der Konfigurationsansicht, weil man beim
Messen den Rollladen sehen muss: gemessen wird, was der Bediener am Fenster
beobachtet, und der steht dabei nicht vor der Geräteliste. Der Ablauf selbst
steht in `docs/betrieb.md`.

**In der Raumzeile gibt es keinen Schieber.** Er würde beim Vorbeigehen
verstellt; eine Zeile ist eine Übersicht. Das ist zugleich der Streifschutz,
den `docs/gestaltung.md` verlangt — nicht über eine Verzögerung, sondern
dadurch, dass man den Schieber erst aufmachen muss.

Auf und Ab können zweierlei: kurzes Antippen fährt bis in die Endlage durch
und referenziert dabei die Position, Gedrückthalten fährt nur, solange der
Finger liegt. Wie das Aufhören abgesichert ist, steht in `docs/gestaltung.md`
und in `js/halten.js`.

Ein Antrieb **ohne eingetragene Fahrdauer** ist als solcher markiert: seine
Position bleibt dauerhaft unbekannt, und das ist etwas anderes als „gerade
unbekannt". Der Grund steht an der Kachel, eintragen lässt sich die Fahrdauer
in der Konfigurationsansicht.

### Zeitpläne am Panel

Ganz unten, unter den Räumen: eine Zeile je Zeitplan mit seinem Namen, der
nächsten Auslösung im Klartext und einem **Kippschalter** „heute aussetzen".

Unten, weil er selten angefasst wird und die Lichter nicht nach unten schieben
darf. Eingeklappt steht er trotzdem nicht — ein Schalter, den man nicht sieht,
wird nicht benutzt.

**Der Zweck ist der Wecker.** Samstagabend nicht zu Hause, die Rollladen sollen
heute nicht zufahren: ein Griff, und am nächsten Tag greift der Zeitplan wieder
von selbst. Wer dafür in die Konfiguration müsste, änderte am Ende den Zeitplan —
und vergäße, ihn zurückzustellen.

**„Heute" endet, wenn die nächste Auslösung fällig wäre**, nicht um Mitternacht.
Ein Zeitplan um 23:50, um 23:00 ausgesetzt, greift nicht zehn Minuten später
wieder.

**Ein Kippschalter, keine Ziehgeste.** Das ist keine Fahrt, sondern eine Einstellung,
und sie ist folgenlos umkehrbar — die Ziehgeste ist der Schutz gegen die große,
versehentliche Handlung, und das hier ist keine.

Er heißt so und nicht „Schieber": dieses Wort ist in dieser Oberfläche der
Positionsregler eines Antriebs, und zwei verschiedene Dinge unter demselben
Namen verwechselt jeder. Einzelheiten in `docs/gestaltung.md`.

Daneben steht immer der konkrete Zeitpunkt: „ausgesetzt, wieder morgen 20:47"
oder „nächste Auslösung heute 20:47". „Ausgesetzt" allein zwingt zum Nachrechnen,
ab wann wieder. Ausgesetzte Zeilen sind gedämpft — die Farbe trägt die Aussage
aber nicht allein, der Satz steht daneben.

**Abgeschaltete Zeitpläne stehen hier nicht.** Sie sind eine Einstellung in der
Konfiguration und etwas anderes als ein ausgesetzter; der deutlichste
Unterschied, den es gibt, ist ein anderer Ort. Ihre Zahl steht als stille Zeile
darunter („2 Zeitpläne sind abgeschaltet"), damit niemand sein Verschwinden für
einen Fehler hält.

Was ein Zeitplan getan hat, steht als **Meldung** im Stapel — auch auf jedem
anderen Browser. Ein Rollladen, der von selbst fährt, ist ohne diese Zeile eine
Störung. Eine nachgeholte Auslösung sagt, dass sie eine ist.

## 2. Konfiguration

Der Ort, an dem der Nutzer seine Installation einpflegt:

1. **Bus scannen** → gefundene Klemmen mit Position, Typ, Hersteller anzeigen
2. **Kanäle benennen** und einem Gerätetyp zuordnen
3. **Raum zuordnen**
4. **Verknüpfungen anlegen**: welcher Eingang schaltet welchen Ausgang
5. **Parameter setzen**: Abschaltgrenzen, Grenzwerte, Windautomatik ja/nein
6. **Gruppen und Szenen** anlegen
7. **Layout des Touch-Panels** festlegen (Reihenfolge, Zusammenstellung)
8. **Konfiguration exportieren/importieren** (Backup als Datei)

Punkt 7 hat **keinen eigenen Abschnitt**. Das Layout der Bedienseite ist die
Reihenfolge der Räume und die Reihenfolge der Geräte darin, und beides steht
dort, wo es ohnehin bearbeitet wird: die Räume unter „Räume", die Geräte unter
„Lichter, Schalter, Geräte". Ein dritter Ort dafür hieße, die Raumreihenfolge
an zwei Stellen zu führen — und wer ein Gerät verschiebt, wählt in derselben
Zeile auch seinen Raum.

Beim Zuordnen hilfreich: einzelne Ausgänge direkt schalten können, um beim
Einmessen zu sehen, welche Lampe an welchem Kanal hängt.

### Die Seitenleiste

Die Konfiguration ist lang, und am Touch-Panel ist ein langer Rollweg die
teuerste Bedienung, die es gibt: er braucht beide Hände oder mehrere Wische,
und unterwegs weiß niemand mehr, wo er ist. Deshalb steht links eine Leiste
mit neun Bereichen, und **ein Klick schaltet um, statt zu rollen** — ein
Abschnitt zur Zeit, der auf einen Blick passt.

| Eintrag | Inhalt |
|---|---|
| Klemmen und Kanäle | die Bestückung; einklappbar, darunter die Positionen als Sprungziel |
| Räume | anlegen, umbenennen, sortieren |
| Lichter, Schalter, Geräte | Geräte samt Abschaltgrenze, Fahrdauer und „von Hand verstellbar"; nach Räumen gegliedert und darin sortierbar |
| Gruppen | mehrere Geräte unter einem Namen, Mitglieder als Ankreuzliste |
| Szenen | benannte Zielzustände, ein Ziel je Gerät |
| Zeitpläne | Standort für die Sonnenzeiten, darunter die Zeitpläne |
| Verknüpfungen | Eingang auf Ausgang, und Wandtaster auf Antriebe |
| Sicherung | Konfiguration als Datei sichern und einspielen |
| Zugriffsschutz | PIN vergeben, ändern, abschalten; „Jetzt sperren" |

Die Klemmenpositionen sind **zugeklappt** vorgegeben: sie sind ein Sprungziel
für den, der eine bestimmte Klemme sucht — die, an der er gerade im
Schaltschrank steht —, kein Dauerinhalt. Eine Anlage kann zwanzig davon haben.

Welcher Bereich offen ist, steht in der Adresse: `#konfiguration/raeume`. Nach
einem Neuladen liegt der Nutzer damit wieder da, wo er stand. Beim ersten Start
ist **Klemmen und Kanäle** offen — der Anfang jeder Einrichtung. Eine
unbekannte oder veraltete Adresse fällt still darauf zurück.

Die Adresse ist dabei ein **Merkzettel, kein Weg**: ein Bereichswechsel legt
keinen Verlaufseintrag an, und die Zurück-Taste wechselt nichts. Warum, steht
in `docs/gestaltung.md` unter „Die Ansicht wechselt nur über die Knöpfe".

Der **Bus-Zustand steht darüber und nicht darin**. Eine Störung im
Schaltschrank, die man erst nach einem Klick sähe, wäre am Panel keine Meldung
mehr.

Im **Hochformat** schrumpft die Leiste zu einer schmalen Spalte mit
Sinnbildern. Sie bleibt eine Spalte und wird keine Reihe über dem Abschnitt:
durch eine Reihe müsste man wischen, und das versteckt gerade die Einträge am
Rand. Sie verschwindet auch nicht hinter einem Menüknopf — das wäre ein Griff
mehr für jeden Wechsel. Die Beschriftungen bleiben dabei im Dokument, für
Schirmleser und als Text unter dem Finger.

**Die Bedienseite bleibt flach.** Sie hat keine Leiste: dort sind Räume und
Kacheln der Inhalt, und wer das Licht anmachen will, soll nicht erst navigieren.

### Gruppen

Mehrere Geräte unter einem Namen, gemeinsam bedienbar — „Alle Rollladen
Südseite". Ein Gerät darf in mehreren Gruppen stehen; die Mitglieder stehen als
Ankreuzliste, nach Räumen gegliedert, und werden als **ganzer Satz**
übernommen. Ein Haken je Vorgang hieße, dass ein abgebrochenes Umhaken die
Gruppe halb geändert stehen ließe.

**Gemeinsam bedienbar ist nur, was alle Mitglieder können.** Eine Gruppe aus
Licht und Rollladen bietet deshalb nichts an — eine Taste, die für die Hälfte
der Gruppe lautlos nichts tut, ist schlechter als keine. Was eine Gruppe kann,
steht an ihrer Zeile („4 Geräte · fahrbar", „gemischt, gemeinsam bedienbar ist
nichts"), damit eine gemischte Gruppe nicht wie eine kaputte aussieht.

Eine Gruppe zu löschen löscht kein Gerät: sie ist eine Zusammenstellung und
kein Besitz.

### Szenen

Ein benannter Satz von Zielzuständen, am Panel per Knopf abrufbar. Je Gerät
**ein** Ziel: an oder aus beim Licht, eine Position beim Antrieb. Ein Sensor
steht nicht zur Wahl — er meldet, er wird nicht gestellt.

Jedes Gerät hat dabei **drei** Möglichkeiten und nicht zwei: „nicht in der
Szene" ist etwas anderes als „aus". Eine Szene stellt her, was in ihr steht, und
rührt den Rest nicht an; ohne diesen dritten Zustand müsste jede Szene das ganze
Haus beschreiben, und jedes neue Gerät müsste in jede Szene nachgetragen werden.

Übernommen wird der **ganze Satz** auf einmal, wie bei den Mitgliedern einer
Gruppe: der Nutzer sieht alles und bestätigt, was danach gelten soll.

**Ist-Zustand einlesen.** Eine Szene entsteht meist, indem jemand das Haus
einmal so einstellt, wie er es haben will, und diesen Stand festhält. Dafür
trägt „Ist-Zustand einlesen" ein, was gerade gilt. Die Taste **füllt nur** —
gespeichert wird weiter mit „Übernehmen", denn eine Szene wird als ganzer Satz
bestätigt. Sie heißt deshalb auch nicht „Ist-Zustand übernehmen": von zwei
Tasten mit demselben Wort speichert nur eine, und das liest am Panel niemand
richtig.

Ein Gerät, dessen Zustand **unbekannt** ist, wird dabei übergangen und
gemeldet — ein Antrieb ohne Referenzfahrt oder ohne Fahrdauer, ein Licht,
dessen Klemme fehlt. Eine erfundene Position sähe echt aus und würde beim
nächsten Abruf wirklich angefahren; „nicht in der Szene" ist die Aussage, die
stimmt, solange niemand weiß, wo der Behang steht. Und übergangen heißt
**nicht gelöscht**: stand für das Gerät schon ein Ziel, bleibt es stehen. Sonst
nähme ein Klick eine bewusste Eingabe weg, weil gerade eine Klemme im Keller
aus ist.

Ein Ziel, das zur Geräteart nicht passt — eine Position auf einem Licht —, wird
abgewiesen: es ginge beim Abruf ins Leere, und die Szene täte stillschweigend
weniger als sie verspricht.

### Zeitpläne

Ein Zeitplan fährt ein Gerät, eine Gruppe oder eine Szene zu einer Zeit. Zwei
Arten von Zeit: eine **feste Uhrzeit**, oder **Sonnenauf- und -untergang** mit
Versatz in Minuten — „30 Minuten vor Sonnenuntergang". Dazu die Wochentage,
einzeln wählbar; keiner angehakt wird abgewiesen, denn ein Zeitplan, der nie
auslöst, sieht am Panel aus wie ein kaputter.

Jede Zeile ist zugleich das Formular, mit dem sie geändert wird — dieselben
Felder in derselben Reihenfolge wie beim Anlegen. Übernommen wird der **ganze
Satz** auf einmal, wie bei den Mitgliedern einer Gruppe: ein Feld je Vorgang
hieße, dass ein abgebrochenes Ändern den Zeitplan halb geändert stehen ließe.

Darunter steht in Worten, was die Felder darüber einstellen: „heute 20:47,
Sonnenuntergang −30 min · täglich". Bei einer festen Uhrzeit steht die Angabe
nur einmal da — „heute 20:00, 20:00" liest sich wie ein Fehler.

**Einzeln abschaltbar** über einen Haken in derselben Zeile. Das ist etwas
anderes als „heute aussetzen" auf der Bedienseite, und beide dürfen nicht gleich
aussehen: das eine gilt, bis jemand es zurücknimmt, das andere endet von selbst.
Ein abgeschalteter Zeitplan steht auf der Bedienseite gar nicht.

Ein Zeitplan, dessen Handlung zur Geräteart nicht passt — „zufahren" auf einem
Licht —, wird abgewiesen: er löste jeden Abend aus und bewirkte nichts.

#### Der Standort

Steht über der Liste, denn ohne ihn gibt es keine Sonnenzeiten. **Ein Feld**,
in das man einfügt, was aus der Karte kommt: `52.5200, 13.4050`, mit Komma
statt Punkt, mit Gradzeichen, mit Himmelsrichtung, in Grad und Minuten. Niemand
tippt Koordinaten — er fügt sie ein, und zwei Zahlenfelder zwängen ihn, das von
Hand auseinanderzunehmen.

Was sich nicht **eindeutig** deuten lässt, wird abgewiesen und nicht
zurechtgebogen. Eine geratene Koordinate ergibt keinen Fehler, sondern eine
falsche Uhrzeit, und die sieht echt aus.

Darunter steht die Probe, und sie ist der eigentliche Punkt:

```
52,5200° Nord · 13,4050° Ost
Heute: Sonnenaufgang 05:58, Sonnenuntergang 20:19
Ortszeit der Anlage: 21.08. 20:21 (UTC+2)
```

Zwei vertauschte Zahlen oder ein falsches Vorzeichen ergeben keine Fehlermeldung,
sondern zwei Uhrzeiten — und die sieht man sofort an. Die **Ortszeit der Anlage**
steht dabei, weil in ihrer Zeitzone die Zeitpläne laufen: steht sie falsch, ist
jede Uhrzeit in jedem Zeitplan falsch. Wer dort UTC+0 liest, weiß Bescheid.

### Verknüpfungen

Der Lichtschalter an der Wand. Je Verknüpfung wählbar:

- **Taster** — schaltet beim Drücken um, das Loslassen tut nichts
- **Schalter** — schaltet bei jeder Änderung um, in beide Richtungen

Zur Wahl stehen nur **benannte** Kanäle, und nur in der richtigen Richtung:
links Eingänge, rechts Ausgänge. Wo es eine Bezeichnung oder ein Gerät zum
Datenpunkt gibt, steht sie dahinter — der Nutzer denkt in "Deckenlicht Flur"
und nicht in `licht.flur`.

Ein Kanal, der gerade **nicht am Bus** ist, bleibt wählbar. Anders als beim
Anlegen eines Geräts kostet das nichts: der Eingang hat dann keinen Wert, und
ohne Wert gibt es keine Flanke. Ihn zu verstecken hieße, dass sich eine
Wechselschaltung nicht einrichten lässt, solange eine Klemme im Keller aus
ist.

**Einen Namen zu lösen, an dem Verknüpfungen hängen, wird abgewiesen** — mit
der Angabe, welche das sind. Die Datenbank würde sie sonst stillschweigend
mitlöschen. Wer nur den Namen ändern will, benennt um; das erhält die
Verknüpfungen, weil sie am Kanal hängen und nicht am Namen. Die Wandtaster
zählen dabei mit.

### Wandtaster für Antriebe

Eine zweite Liste im selben Abschnitt, weil ein Rollladen gefahren und nicht
geschaltet wird: gewählt werden **Eingang, Gerät und Richtung**, nicht Kanal
auf Kanal. Zur Wahl stehen nur Geräte, die wirklich einen Antrieb haben; eine
Eingangsart gibt es hier nicht, ein Wandtaster für Rollladen ist immer ein
Taster.

Bedient wird damit genau wie am Panel:

- **Kurzes Antippen** fährt bis in die Endlage — der Alltagsfall, der die
  Position nebenbei referenziert.
- **Gedrückthalten** fährt nur, solange die Taste liegt.
- **Antippen während der Fahrt hält an**, egal welche der beiden Tasten. Ein
  zweigeteilter Taster braucht deshalb keine Stop-Taste. Wer die Taste danach
  weiter hält, bekommt nichts — erst der nächste Druck fährt wieder.

Zeigt ein Wandtaster auf ein Gerät, das kein Antrieb (mehr) ist — weil jemand
seine Art geändert oder ihm einen Datenpunkt gelöst hat —, steht das an der
Zeile und im Stimmigkeitsbericht. Der Taster täte sonst lautlos nichts.

## 3. Diagnose

> **Stand heute: gebaut.** Was hier steht, beschreibt den Zustand und nicht mehr
> das Ziel — Analogwerte eingeschlossen.

Der Ort für zwei Lagen: beim **Einmessen** des Schaltschranks sehen, welcher
Kanal welche Lampe schaltet, und bei der **Fehlersuche** sehen, was die Anlage
wirklich tut statt dessen, was die Konfiguration behauptet.

Vier Abschnitte, von grob nach fein.

### Buszustand

Zykluszeit, längste Taktlücke, verspätete Takte, Fehlschläge gesamt und in
Folge, Wiederherstellungsversuche, letzter Grund, Zeitpunkt des letzten Scans.

Der **Takt steht als Sollwert voran**, und das ist keine Zierde: ohne ihn sagt
keine der Zahlen darunter etwas. Eine längste Taktlücke von 40 ms ist bei 5 ms
Takt ein Alarm und bei 50 ms Takt belanglos. Zahlen, die gerade nach dem
Rechten zu sehen verlangen, tragen eine Marke — darunter die Taktlücke, sobald
sie sich den rund 100 ms des Klemmen-Watchdogs nähert.

Während einer Busstörung sind die Zahlen **gedämpft**: sie stimmen dann nicht
mehr. Versteckt werden sie trotzdem nicht, denn was zuletzt gemeldet wurde, ist
beim Suchen das Nützlichste, was dasteht.

### Geräte am Strang

Jedes Gerät, das der letzte Scan vorgefunden hat — **auch die ohne
Prozessdaten**. Koppler (EK1100) und Abzweige (EK1122) haben keine Kanäle und
stehen deshalb in keiner Klemmenliste; im Schaltschrank stehen sie sehr wohl,
und wer dort die dritte Klemme von links sucht, zählt sie mit. Ohne sie stimmte
das Bild nicht mit dem überein, was der Nutzer vor sich sieht, und eine
ausgefallene Abzweigklemme wäre gar nicht erkennbar.

Je Gerät: Position, Hersteller, Typ, belegte Prozessdaten-Bytes und die
gemeldete Kennung. Dazu, wie gut die Anlage es einordnen konnte — und das sind
**drei** Fälle und nicht zwei:

| Angabe | Was los ist |
|---|---|
| erkannt | Treiber vorhanden, Prozessabbild stimmt |
| kein Treiber | Für diesen Typ hat die Anlage keinen. Das Gerät läuft ohne Kanäle mit und hält seine Position besetzt |
| Abbild passt nicht | Der Treiber erwartet eine andere Größe des Prozessabbilds, als das Gerät meldet — es steckt eine andere Klemme im Strang, als die Kennung behauptet |

Die letzten beiden zusammenzufassen hieße, den Nutzer raten zu lassen: „ich
brauche einen Treiber" und „hier steckt die falsche Klemme" führen im
Schaltschrank zu verschiedenen Handgriffen.

Wurde seit dem Start **nicht erfolgreich gescannt**, sagt der Abschnitt das —
und zwar statt einer leeren Liste. „Noch nicht gescannt" ist etwas anderes als
„nichts am Bus"; das zweite wäre eine Behauptung über einen Schaltschrank, in
den niemand gesehen hat.

### Ein- und Ausgänge

Alle Kanäle als Liste, nach Klemme und Position gegliedert, live über den
WebSocket. Je Zeile eine **Lampe**, der Zustandstext, die Adresse, die
Richtung, dazu Name und Bezeichnung, wo es sie gibt.

**Einzelne Ausgänge sind direkt schaltbar** — über denselben Befehlsweg wie
jede andere Bedienung, damit die Sicherheitsregeln greifen. Kein Sondermodus,
keine Umgehung. **Fahrausgänge sind dabei gesperrt**, mit dem Grund an der
Zeile: sie gehören zu einem Antrieb, werden gefahren statt geschaltet, und die
Richtungsverriegelung weist einen Einzelbefehl ohnehin ab. Eine Taste, die
lautlos nichts tut, ist schlechter als keine.

Ein **Filter** blendet auf Eingänge, Ausgänge oder benannte Kanäle ein. Er
blendet nur **aus** und baut nichts neu; darunter steht, wie viele Kanäle zu
sehen sind („18 von 214"), damit eine gefilterte Liste nicht wie eine kaputte
aussieht.

Ein **Analogkanal** trägt statt dessen seinen Wert mit Einheit und **keine
Schalttaste**: er führt keinen Schaltzustand, sondern einen Pegel. Ein Ausgang
wird über sein Gerät gestellt, ein Eingang mißt — die Sicherheitsschicht weist
einen Schaltbefehl auf beiden ab, und eine Taste, die lautlos nichts tut, ist
schlechter als keine. Seine Lampe ist weder grün noch rot: die beiden Farben
gehören dem nackten Bit, und eine Temperatur ist keines.

Die Farben: **grün = an, rot = aus, schraffiert = unbekannt.** Das ist die eine
Ansicht, für die Grün und Rot laut `docs/gestaltung.md` reserviert sind. Die
Farbe trägt die Aussage nie allein — daneben steht der Zustandstext, und die
Form unterscheidet sich ebenfalls. `null` bleibt auch hier Schraffur und wird
nie rot: wer beim Einmessen einen roten Punkt für einen stummen Eingang hält,
sucht den Fehler an der falschen Klemme.

### Stimmigkeit

Die Liste aus dem Stimmigkeitstrichter — was die Konfiguration in sich selbst
widerspricht. Geprüft wird dasselbe wie beim Einspielen einer Sicherung.

Sie steht hier, weil ein Verstoß sonst **jahrelang unbemerkt liegt** und erst
beim Einspielen eines Backups zuschlägt — also ausgerechnet dann, wenn jemand
ohnehin schon ein Problem hat.

### Hinter der PIN

Die Diagnose liegt hinter derselben PIN wie die Konfiguration: hier lässt sich
jeder Ausgang einzeln schalten, und das gehört nicht in freie Hand. Der Wechsel
**zwischen** Diagnose und Konfiguration verlangt sie nicht noch einmal — das
wäre ein Schloss an einer Innentür. Erzwungen wird der Schutz wie überall im
Backend; die Oberfläche fragt nur.

## Analogwerte bedienen

> **Stand heute: gebaut.** Was hier steht, beschreibt den Zustand und nicht
> mehr das Ziel.

**Schieberegler 0–100 %**, nicht Drehregler — Drehregler sind auf Touch
schlechter bedienbar (Kreisbewegung mit dem Finger). Dazu:
- Zahlenanzeige des aktuellen Werts
- Feintasten −1 / +1 für genaue Anpassung

Der Schieber sitzt in der **Detailansicht** und nicht in der Raumzeile —
derselbe Streifschutz wie beim Rollladen und aus demselben Grund. Er wächst von
unten nach oben: die Füllung stellt hier das Licht dar und nicht den Behang,
und mehr Licht ist mehr Balken.

**Ohne eingetragene Grenzwerte am Kanal ist er gesperrt**, mit dem Grund
daneben. Der Ausgang nimmt dann keinen Wert an (Sicherheitsregel 5), und ein
Schieber, der sich trotzdem ziehen ließe, hätte den Bediener schon zielen
lassen.

### Die drei analogen Gerätearten

| Art | Kanal | Bedienung |
|---|---|---|
| **Dimmbares Licht** | ein Analogausgang | Antippen schaltet an/aus, der Schieber dimmt |
| **Temperatur** | ein Analogeingang, PT100/PT1000 | nur Anzeige, Grad mit einer Nachkommastelle |
| **Meßwert** | ein Analogeingang, 0–10 V oder 4–20 mA | nur Anzeige, mit konfigurierbarer Einheit und Umrechnung |

„An" heißt beim dimmbaren Licht **der zuletzt eingestellte Wert**, „aus" heißt
null. Nach dem Anschalten springt nichts auf hundert Prozent — wer gestern auf
30 % gedimmt hat, will beim Einschalten nicht geblendet werden. Was zuletzt
galt, merkt sich die Anlage als Beobachtung; es steht in keiner Sicherungsdatei,
so wie die Rollladenstellung dort nicht steht.

Der **Meßwert** deckt Wind, Helligkeit und Regen ab, ohne daß eine davon je
eine eigene Geräteart bräuchte: eingetragen wird, welcher Rohbereich welchem
Anzeigebereich entspricht und wie die Größe heißt. Die **Temperatur** braucht
davon nichts — die Klemme liefert schon Grad.

**Die Herkunft der Umrechnung steht dabei**, wie bei der Fahrdauer eines
Antriebs: „gemessen am 12.03." oder „eingetragen am 12.03.". Wer 0–10 V auf
0–30 m/s abbildet, hat die Zahlen entweder im Datenblatt gelesen oder
geschätzt, und in zwei Jahren steht die Frage im Raum.

Ein Fühler steht **nicht** in Szenen und Gruppen zur Wahl: er meldet, er wird
nicht gestellt. Ein dimmbares Licht dagegen ist überall dabei, wo ein Licht
dabei ist — in „Alle Lichter", in Gruppen, in Szenen und in Zeitplänen. Eine
Szene kann ihm dabei einen **Wert** geben und nicht nur an oder aus.

## Zugriffsschutz

- **Bedienung**: frei, ohne Anmeldung. Wer vor der Lampe steht, schaltet sie
  an — Licht, Rollladen, Szenen und Zentralschalter verlangen nie eine PIN.
- **Konfiguration**: hinter einer PIN, sobald der Nutzer eine vergeben hat.
  Nicht aus Sicherheitsgründen, sondern damit am Panel nichts versehentlich
  verstellt wird.

**Die Vorgabe ist offen.** Der Schutz gilt, sobald im Abschnitt
„Zugriffsschutz" eine PIN vergeben wird, und er endet, wenn sie dort wieder
entfernt wird — beides bewusst, wie das Abwählen einer Automatik bei der
Einrichtung. Wer eine Anlage einrichtet, soll nicht erst ein Schloss anbringen
müssen; wer sie eingerichtet hat, soll eines anbringen können.

Vier bis acht Ziffern, eingegeben auf einer **eigenen Zifferntastatur**: am
Kiosk gibt es keine Tastatur, und die Bildschirmtastatur des Systems ist im
Vollbild nicht verlässlich da. Angezeigt werden Punkte, keine Ziffern — über
dem Panel steht oft jemand.

**Geschützt ist**, was die Anlage verändert: Räume, Geräte, Gruppen, Szenen,
Verknüpfungen, die Benennung der Kanäle, der Bus-Scan, das Einzelschalten von
Kanälen in der Diagnose sowie Sichern und Einspielen — die Sicherungsdatei ist
die ganze Anlage in einer Datei. Erzwungen wird das **im Backend** für jeden
dieser Wege; die Oberfläche fragt die PIN nur ab, sie entscheidet nichts.

**Gesperrt wird** beim Wechsel zurück zur Bedienung, nach zehn Minuten ohne
Bedienung und bei jedem Neustart der Anlage. Dazu die Taste „Jetzt sperren".

**PIN vergessen?** Am Gerät selbst hilft ein Start mit
`hausautomation --pin-loeschen`; aus dem Netz führt kein Weg dorthin. Nach zu
vielen Fehlversuchen wächst eine Wartezeit — vier Ziffern sind zehntausend
Möglichkeiten und ohne Bremse die Arbeit einer Minute.

Der Zugang gehört zum **Gerät** und nicht zur Anlage: er steht in keiner
Sicherungsdatei, und wer eine einspielt, tauscht seine Räume aus, nicht sein
Schloss.
