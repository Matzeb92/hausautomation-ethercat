# Phasenplan

**Wo das System heute steht:** die Phasen 1 bis 5 sind gebaut und im Betrieb.
Offen sind Wetter- und Windautomatik, DALI, Historie und Diagramme sowie
weitere Quellen-Adapter — alles aus Phase 6 und der ausdrücklich
abgetrennten Windautomatik. Die **Bekannten Lücken** am Ende dieses Dokuments
sind der Ort, an dem steht, was das System noch nicht einhält.

**Wie dieses Dokument zu lesen ist.** Es ist ein Plan und keine Beschreibung
des heutigen Standes. Was hier über eine Phase steht, galt, als sie anstand;
die Abschnitte behalten diese Zeitform, weil an ihnen die Begründungen hängen.
Wer wissen will, was die Anlage *kann*, liest die README und
`docs/architektur.md` — nicht diese Tabelle.

Grundregel bei jedem Schnitt: **eine Phase bleibt bewusst brutal klein.** Keine
Vorgriffe auf spätere Phasen, außer dort, wo das Datenmodell es ohnehin
vorsehen muss. Jede Phase gilt erst als fertig, wenn ihr Abnahmekriterium
erfüllt ist — und der Nutzer sie eine Woche im Alltag benutzt hat.

| Phase | Inhalt | Fertig, wenn |
|---|---|---|
| **1** | Bus-Scan, Klemmen erkennen, Kanäle benennen und zuordnen, Diagnoseansicht, Licht ein/aus, Verknüpfungen Eingang→Ausgang, Mock-Modus, Konfiguration in SQLite | Eine echte Lampe lässt sich vom Panel schalten |
| **2** | Rollladen: Verriegelung, Umschaltpause, Abschaltgrenze, Positionsschätzung, Referenzfahrt | Ein Rollladen fährt sicher auf eine Position |
| **3** | Raumlayout frei konfigurierbar, Gruppen, Zentralschalter, Szenen, Zugriffsschutz | Das Panel ist im Alltag benutzbar |
| **4** | Zeitpläne, Astro (Sonnenauf-/untergang), Wetter- und Windautomatik | Rollladen fahren selbständig und sicher |
| **5** | Analoge Ein- und Ausgänge, Dimmen, Temperaturen, Schieberegler | Ein Wert lässt sich stufenlos stellen |
| **6** | Weitere Quellen-Adapter (Photovoltaik per Modbus TCP), Historie, Diagramme | Erzeugung und Verbrauch sind im Panel sichtbar |

**Stand von Phase 5:** Analoge Ein- und Ausgänge sind gebaut — `Wert::Analog`
in Tausendsteln der Kanaleinheit, Treiber für EL3204 und EL4004, Grenzwerte am
Kanal als Sicherheitsregel 5, und darauf drei Gerätearten: **dimmbares Licht**
(Antippen schaltet, Schieber in der Detailansicht), **Temperatur** und
**Meßwert** mit konfigurierbarer Umrechnung. Ein Wert läßt sich stufenlos
stellen; das Abnahmekriterium ist erfüllt. Der Mock bringt beide Klemmenarten
mit, also geht das auch ohne Schaltschrank.

Offen bleibt aus dieser Phase nichts, was beauftragt war. **Windautomatik,
DALI, Historie und Diagramme** waren ausdrücklich nicht Teil davon — die
Windautomatik braucht weiterhin eine Datenquelle, die es noch nicht gibt, und
ist damit ein eigener Auftrag.

**Stand von Phase 4:** Zeitpläne und Astro sind gebaut — feste Uhrzeit oder
Sonnenauf-/untergang mit Versatz, Wochentage einzeln wählbar, Ziel ist ein
Gerät, eine Gruppe oder eine Szene, dazu „heute aussetzen" auf der Bedienseite.
Ausgelöst wird als gewöhnlicher Befehl durch dieselbe Queue wie ein
Fingerdruck; ein Antrieb, der gerade fährt, wird übersprungen. Die **Wetter-
und Windautomatik** fehlt noch: sie braucht eine Datenquelle, die es noch nicht
gibt, und ist damit ein eigener Auftrag.

## Zusatz zu Phase 1: Verknüpfungen Eingang → Ausgang

Nachgetragen, weil der Phasenplan sie ursprünglich nicht vorsah. Der
Lichtschalter an der Wand schaltet das Licht, ohne dass jemand das Panel
anfasst — n:m, als Konfiguration in der Oberfläche.

**Das ist Handbedienung, keine Automatik**, und damit kein Widerspruch zu
"Keine Automatik jeder Art" unten: ein Mensch drückt, nichts entscheidet von
selbst. In der Prioritätenordnung steht eine Verknüpfung auf Stufe 2, neben
dem Panel und nicht neben dem Zeitplan.

Ausgewertet wird sie im Buszyklus. Warum dort und nicht in der Bedien-Welt,
steht in `docs/architektur.md`, Abschnitt "Verknüpfungen".

### Wandtaster auf Antrieben (Phase 2)

Dieselbe Sache für Rollladen, nachgetragen mit den Antrieben: verknüpft wird
Eingang auf **Gerät** mit Richtung, und was entsteht, ist ein Fahrbefehl statt
eines Schaltbefehls. Antippen fährt bis zur Endlage, Gedrückthalten fährt
solange gehalten wird, und während der Fahrt hält jede der beiden Tasten an —
ein zweigeteilter Taster braucht keine Stop-Taste. Wie „Antippen" und „Halten"
an einer einzigen Flanke auseinandergehalten werden, steht in
`docs/architektur.md`, Abschnitt "Wandtaster auf Antrieben".

## Was in Phase 1 ausdrücklich NICHT gebaut wird

**Historisch — dieser Abschnitt beschreibt den Schnitt von Phase 1, nicht den
heutigen Stand.** Alles hier Aufgezählte gibt es inzwischen; es kam mit den
Phasen 2 bis 5. Der Abschnitt bleibt stehen, weil die Begründung darunter die
wichtigere Hälfte ist.

- Keine Rollladen-Logik (nur die Datenstruktur darf sie vorsehen)
- Keine Szenen, Gruppen, Zeitpläne
- Keine Automatik jeder Art
- Keine Analogwerte
- Keine Historie
- Kein Zugriffsschutz (kommt mit Phase 3)

Grund: Die häufigste Todesursache solcher Projekte ist nicht schlechter Code,
sondern dass nach Monaten halbfertige Teilsysteme herumliegen und nichts davon
im Alltag benutzbar ist.

## Bekannte Lücken

Bewusst offen gelassen, nicht übersehen. Jede Zeile hier ist eine Zusage, die
das System **noch nicht** einhält — und der Ort, an dem nachgesehen wird,
bevor die Anlage in den Dauerbetrieb geht.

### ~~Geräte ohne Prozessdaten fehlen im Scanergebnis~~ — geschlossen

`scannen()` lieferte Kanäle. Geräte, die keine Prozessdaten haben — Koppler
(EK1100), Abzweige (EK1122) — haben keine Kanäle und tauchten deshalb im
Ergebnis nicht auf. Für die Konfiguration war das richtig: Es gibt an ihnen
nichts zu benennen und nichts zu schalten. Für die **Diagnoseansicht** war es
falsch: sie soll den Bus so zeigen, wie er im Schaltschrank steht — lückenlos,
mit jedem Gerät an seiner Position.

**Geschlossen mit der Diagnoseansicht.** `scannen()` liefert jetzt einen
`Scanfund` aus zwei Listen: die Kanäle wie bisher und daneben den **Strang** —
je ein `Geraetefund` für jedes Subgerät, mit Position, Identität, erkanntem Typ
und belegten Prozessdaten-Bytes. Beides entsteht im selben Buslauf und fährt
zusammen zurück; ein zweiter Weg über die Thread-Grenze wäre ein zweiter
Zeitpunkt und damit ein zweiter Stand.

Wie gut ein Gerät eingeordnet werden konnte, sagt `Erkennung` in drei Fällen:
`Erkannt`, `KeinTreiber` und `AbbildPasstNicht`. Die letzten beiden sind
bewusst getrennt — „die Anlage kennt diesen Typ nicht" und „der Treiber passt
nicht zu dem, was das Gerät meldet" führen im Schaltschrank zu verschiedenen
Handgriffen.

Der Strang steht **nicht** in der Datenbank. Er ist eine Beobachtung des Busses;
was in der Datenbank steht, ist die Konfiguration. Vor dem ersten gelungenen
Scan meldet `GET /api/bus/strang` deshalb `gescannt: false` — „noch nicht
gescannt" ist etwas anderes als „nichts am Bus".

### Ein unbekannter Klemmentyp braucht einen Codeeingriff

Neue Klemmentypen erfordern eine neue Treiberdatei in `ha-klemmen`. Über die
Oberfläche kann der Nutzer Kanäle benennen und zuordnen, aber keinen
unbekannten Klemmentyp bekannt machen — steckt eine Klemme im Schaltschrank,
für die es keinen Treiber gibt, hat sie keine Kanäle und damit nichts, was
sich benennen ließe.

Treiber gibt es bisher für **EK1100, EL1008, EL1809, EL2008, EL2622, EL2809,
EL3054, EL3058, EL3204, EL3208, EL4004, EL4008 und EL9110**. Weitere geplante
Klemmen fehlen noch: EL2798, EL2722, EL2624, EL1704, EL3202, EL3004/EL3008.
Die vollständige Zuordnung steht in `docs/hardware.md`, „Klemmen je Zweck".

Zu prüfen ist ein **automatischer Ersatztreiber für unbekannte, rein digitale
Klemmen**: Er leitet die Kanäle aus der gemeldeten Größe des Prozessabbilds
ab und markiert sie ausdrücklich als **vermutet**, damit in Konfiguration und
Diagnose sichtbar bleibt, dass hier geraten wurde.

Die Einschränkung ist der eigentliche Punkt: Ein solcher Ersatztreiber darf
**nur** dort greifen, wo das Gerät sich sicher als digital zu erkennen gibt.
Analoge Klemmen dürfen davon nie erfasst werden — bei ihnen sagt die Größe
des Prozessabbilds nichts über die Zahl der Kanäle, und geratene Kanäle auf
einem Analogausgang wären eine falsche Aussage genau dort, wo die
Sicherheitsschicht Grenzwerte erzwingen muss.

**Eigener Auftrag.**

### Drei Analogtreiber beschreiben ein abgeleitetes Prozessabbild

Die Treiber für **EL3208, EL3054 und EL3058** sind aus der Familie abgeleitet
und nicht am Datenblatt nachgesehen. Angenommen ist, dass diese Klemmen wie die
EL3204 vor jedes Datenwort ein Statuswort legen — vier Byte je Kanal, also
16 Byte für die EL3054 und je 32 Byte für die EL3208 und die EL3058.

Trifft das nicht zu, weil eine der drei ab Werk eine kompakte PDO-Auswahl fährt
— nur Datenwörter, halb so viele Bytes —, dann steht in ihrer Kanaltabelle
jedes Byte falsch.

**Es fällt auf, bevor es schadet.** Der Adapter vergleicht die vom Gerät
gemeldete Größe des Prozessabbilds mit den Bytes, die der Treiber anmeldet
(`crates/ha-quellen/src/ethercat.rs`, „Der Bus ist die Wahrheit"). Stimmen sie
nicht überein, meldet die Diagnose `AbbildPasstNicht` statt `Erkannt`, und die
Klemme bekommt **keine** Kanäle — lieber keine als falsch zugeordnete. Eine
kompakte Auswahl belegt die Hälfte der Bytes und kann diesem Vergleich nicht
entgehen. Es droht also keine falsche Temperatur, sondern eine Klemme, die sich
nicht einrichten lässt.

Derselbe Vorbehalt steht in jeder der drei Dateien. **Geschlossen ist er erst,
wenn jemand die Klemme am Bus hatte oder ihr Datenblatt danebengelegt hat** —
bis dahin gilt für diese drei nicht, was für die übrigen Treiber gilt, deren
Belegung nachgesehen ist.

Die gleichzeitig entstandene **EL4008 ist nicht betroffen**: Ausgangsklemmen
führen kein Statuswort, und achtmal zwei Byte lassen nichts zu raten übrig.

### Ein erneuter Scan legt die Ausgänge um

`POST /api/bus/scan` lässt den Buszyklus zwischen zwei Takten neu scannen.
Solange das läuft, werden die Klemmen nicht bedient, ihre Watchdogs schlagen zu
und die Ausgänge fallen im ganzen Haus ab.

Das ist kein Umsetzungsfehler — bei EtherCAT geht der Strang beim Scan durch
INIT zurück nach OP, und währenddessen gibt es keine Prozessdaten. Es ist
aber ein Verhalten, das der Nutzer **vorher** wissen muss.

**Geschlossen mit der Konfigurationsansicht.** Der Scan sitzt dort hinter einer
Rückfrage, die das Verhalten beim Namen nennt, und der Knopf ist als
eingreifende Handlung gekennzeichnet. Das Verhalten selbst bleibt, wie es ist —
es liegt in der Natur eines EtherCAT-Scans.

### Jede Migration macht alle vorhandenen Sicherungsdateien unbrauchbar

`Konfiguration::importieren` nimmt nur die **exakte** Schemaversion an. Steigt
sie — Schemaversion 2 kam mit den Verknüpfungen —, lässt sich jede zuvor
erzeugte Sicherungsdatei nicht mehr einspielen. Das Backup von gestern ist nach
dem Update von heute wertlos.

Die strenge Absage war für den **umgekehrten** Fall gedacht: eine Datei aus
einem neueren Programmstand, von der niemand weiß, was von ihr ankäme. Für
eine **ältere** Datei ist sie die falsche Antwort. Für ein System, das über
Jahre laufen soll, ist das auf Dauer untragbar: dann gibt es Sicherungen aus
mehreren Jahren, und die ältesten sind genau die, die im Ernstfall gebraucht
werden.

Was fehlt: Der Import müsste eine ältere Sicherung **durch die Migrationen
schicken**, statt sie abzuweisen — dieselbe Reihenfolge, die auch die Datenbank
durchläuft. Zu klären ist dabei, ob die Migrationen auf dem JSON oder auf
einer eingespielten Zwischendatenbank laufen; das Zweite hat den Vorzug, dass
es dieselben SQL-Schritte benutzt, die ohnehin gepflegt werden.

Neuere Sicherungen bleiben abgewiesen. Das ist richtig so.

**Eigener Auftrag.**

### ~~Ein abgelehnter Befehl wird nur gezählt, nicht erklärt~~ — geschlossen

Mit den Fahrregeln kann die Sicherheitsschicht Befehle ablehnen. Der Zyklus
zählte das in `Betriebszaehler::abgelehnte_befehle` und lief weiter; **der
Grund ging dabei verloren.** Am Panel blieb ein Bedienelement stehen, und
niemand erfuhr, woran es lag.

**Geschlossen mit `ha_kern::ablehnung`.** Der Zähler sagt weiterhin *dass*, das
`Ablehnungsbuch` daneben sagt *warum*. Der Weg heraus geht über denselben
WebSocket wie alles andere und landet als Fehlermeldung im Meldungsstapel —
also dort, wo sie stehen bleibt, bis jemand sie wegklickt.

Das vermeintliche Hindernis — „der Zähler wohnt im Kern, und der kennt
`ha-sicherheit` nicht" — trug nicht: der Kern muss den Fehlertyp gar nicht
kennen. `Sicherheitsfehler::Abgelehnt` trägt seinen Grund schon immer als
`&'static str`, und der Kern reicht eine Zeichenkette weiter, ohne sie zu
deuten. Die Abhängigkeitsrichtung bleibt, wie sie war.

**Im Takt wird dabei nichts angelegt.** Der Grund steht im Programmtext, es
gibt nichts zusammenzusetzen; der Datenpunktname wandert per `clear` und
`push_str` in einen `String`, der seine Kapazität behält, und der `Arc` wird
nach demselben Puffertausch wiederverwendet, den `Veroeffentlicher` schon
benutzt. Nach dem Einschwingen kostet eine Ablehnung einen Zeigertausch und ein
memcpy — keine Allokation, keine Freigabe. Nachgewiesen in
`ablehnung::tests::ab_dem_dritten_vermerk_wird_der_puffer_wiederverwendet`.

Veröffentlicht wird nur die **jüngste** Ablehnung samt laufender Nummer. Kommen
zwei zwischen zwei Abholungen, sieht die Oberfläche die neuere und meldet über
die Lücke in der Nummer, dass sie eine verpasst hat.

Die Fälle, die den Nutzer heute treffen könnten, sind deshalb **vorverlegt**:
jeder Schreibvorgang an der Konfiguration läuft durch den Stimmigkeitstrichter
und wird zurückgenommen, wenn er einen Fahrausgang zu einem Schaltausgang
machen würde — die Meldung landet im Meldungsstapel und nennt, was im Weg
steht. Was die Anlage im Betrieb nicht ausführen wird, entsteht gar nicht erst.
Näheres in `docs/architektur.md`.

Nicht vorverlegt ist der **Schaltbefehl** auf einen Fahrausgang: er schreibt
nichts und kann deshalb nicht über den Stand abgenommen werden. Er wird in
`rest::befehl_senden` einzeln geprüft und dort auch begründet — nach außen
mit demselben Kode wie der Trichter, weil es für den Bediener dieselbe Lage
ist.

Beides bleibt, wie es ist: was sich vorverlegen lässt, wird weiter vorverlegt.
Eine Meldung beim Speichern ist besser als eine im Betrieb, weil sie dort
ankommt, wo jemand gerade etwas eingerichtet hat.

Was der neue Weg trägt, ist der Rest: eine Ablehnung, die **zur Laufzeit**
entsteht — etwa weil zwei Bedienstellen sich überholen, oder weil ein Fahrziel
auf einen Antrieb trifft, dessen Position seit einer Busstörung unbekannt ist.
Sie war nur eine Zahl; jetzt trägt sie ihren Grund und den Datenpunkt, dem der
Befehl galt.

### Die Abschaltgrenze schützt eine Fahrt, nicht eine Folge von Fahrten

`Fahrpaar::abschaltgrenze` begrenzt, wie lange ein Antrieb **am Stück** fahren darf.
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
  nie. Wer fünf Minuten hält, bekommt trotzdem nur eine Abschaltgrenze.
- Für **wiederholtes Antippen** greift sie nicht. Physisch fängt das die
  Endabschaltung des Antriebs ab — dieselbe Grenze, auf die sich
  `Fahrpaar::abschaltgrenze` ohnehin verlässt: sie schützt nicht vor einem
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

### ~~Kein strukturiertes Logging~~ — geschlossen

Gemeldet wurde über `println!` und `eprintln!` beim Start plus die API
(`GET /api/bus/abgleich`). Für die Entwicklung am Schreibtisch reichte das; für
einen systemd-Dienst, den man nach Monaten befragt, nicht — dort ist die Frage
nicht „was steht da gerade", sondern „was war am 14. März um kurz nach fünf".

**Geschlossen mit `tracing`.** Vier Ebenen, benannte Felder, ein Empfänger, der
genau einmal in `ha_dienst::protokoll` aufgestellt wird und nach stderr
schreibt — unter systemd also ins Journal, ohne eigenen Zeitstempel, weil
journald selbst stempelt. Eingestellt über `HA_LOG`, ersatzweise `RUST_LOG`;
die Vorgabe ist `info,ethercrab=warn`, denn der EtherCAT-Treiber meldet bei
5 ms Takt sonst zweihunderttausend Zeilen je Stunde. Wonach sich zu suchen
lohnt, steht in `docs/betrieb.md`, Abschnitt „Das Journal befragen".

**Der Zyklus loggt nicht — und kann es nicht.** `ha-laufzeit`, `ha-kern`,
`ha-sicherheit`, `ha-quellen` und `ha-klemmen` führen `tracing` nicht in ihrer
Werkbank. Ein `info!` im Takt ist dort kein Regelverstoß, sondern ein
Übersetzungsfehler — dieselbe Bauart wie beim `Schreibrecht`. Was der Zyklus zu
melden hat, reichte er ohnehin längst heraus: Busaufsicht, Ablehnungsbuch,
Scanauftrag. Die Bedien-Welt holt das im Abholtakt ab und macht dort eine Zeile
daraus.

Das eine, was dabei leicht kaputtgeht, ist die Sparsamkeit: ein `Busstand`
ändert sich bei **jedem** verlorenen Rahmen, weil die Zähler steigen. Gemeldet
werden nur die Übergänge — Ausfall, Rückkehr, erster Zuordnungsfehler —, und
die Entscheidung darüber ist von der Ausgabe getrennt und mit Tests
festgehalten, allen voran `steigende_zaehler_allein_sind_keine_meldung`.

Neu im Baum sind vier Kisten: `tracing-subscriber` samt `sharded-slab`,
`thread_local` und `lazy_static`. `tracing` selbst stand schon im Lock —
`ethercrab` bringt es mit. Gefiltert wird mit `filter::Targets` statt mit
`EnvFilter`: dieselbe Schreibweise, aber ohne Regex-Maschine, und Feld- oder
Span-Filter braucht hier niemand.

Näheres in `docs/architektur.md`, Abschnitt „Logging".

### Zugriffsschutz: gebaut, aber abwählbar

Der Phasenplan oben schob die PIN auf Phase 3; sie ist da. Geschützt sind alle
ändernden Wege, der Bus-Scan, das Einzelschalten in der Diagnose sowie Export
und Import — erzwungen im Backend, nicht in der Oberfläche. Bedienen bleibt
frei.

**Was offen bleibt, ist eine Entscheidung und kein Versäumnis:** die Vorgabe
ist „keine PIN". Wer keine vergibt, hat weiterhin eine Anlage, die jeder im
Heimnetz umbauen kann. Das steht hier, damit es vor dem Dauerbetrieb jemand
liest — im Abschnitt „Zugriffsschutz" der Oberfläche sind es zwei Griffe.

Kein Fernzugriff, keine Cloud, keine Konten: es gibt einen Zugang, nicht
mehrere. Und keine Verschlüsselung — im Heimnetz läuft schlichtes HTTP, die PIN
geht im Klartext über das eigene Kabel. Wer das ändern will, ändert nicht die
PIN, sondern die Netzstrecke.
