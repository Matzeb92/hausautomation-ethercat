# Sicherheitshinweise

Bitte vor dem ersten Einsatz an echter Hardware lesen. Dieses System schaltet
Stromkreise und bewegt Motoren.

---

## 230 V gehört in die Hand einer Elektrofachkraft

Das Verdrahten von Verteilern, Klemmen, Leuchten und Antrieben ist eine Arbeit,
für die es eine Ausbildung gibt. In Deutschland regelt das unter anderem
DIN VDE 0100; in anderen Ländern gilt Entsprechendes.

Diese Software ersetzt diese Arbeit nicht und macht sie nicht einfacher. Sie
setzt eine fachgerecht errichtete Installation voraus und kann Fehler darin
weder erkennen noch ausgleichen. Wer nicht sicher ist, ob er die Arbeit
ausführen darf, darf sie nicht ausführen.

Das gilt auch dann, wenn die Steuerung selbst mit 24 V arbeitet: Koppelrelais,
Leuchten und Rohrmotoren tun es nicht.

## Kein Ersatz für sicherheitsgerichtete Technik

Dieses System ist **nicht** und wird nie sein:

- eine Brandmeldeanlage oder ein Rauchwarnmelder
- eine Einbruchmeldeanlage
- ein Not-Aus, ein Not-Halt oder eine Schutzeinrichtung an einer Maschine
- eine Fluchtweg- oder Sicherheitsbeleuchtung
- eine Funktion nach IEC 61508, EN ISO 13849 oder einer vergleichbaren Norm

Es ist nicht dafür gebaut, nicht dafür geprüft und nicht dafür zugelassen. Es
gibt keine funktionale Sicherheitsbewertung, kein Zertifikat und keinen
Nachweis eines Sicherheits-Integritätslevels.

Wo Sicherheit gefordert ist, gehört dedizierte, dafür zugelassene Technik hin —
unabhängig von dieser Steuerung und ohne Abhängigkeit von ihr. Ein
Rauchwarnmelder muß auch dann melden, wenn dieser Rechner aus ist.

Das im Repo beschriebene **Notlicht-Modul** ist eine Komfortfunktion nach dem
Ruhestromprinzip und deckt allein den Ausfall der *Steuerung* ab, nicht den
Ausfall des *Netzes*. Es ist keine Sicherheitsbeleuchtung im Sinne der Normen.

## Kein Fernzugriff vorgesehen

Das System ist für den Betrieb im eigenen, lokalen Netz gebaut. Konkret:

- **Kein TLS.** Die Verbindung zwischen Panel und Dienst ist unverschlüsseltes
  HTTP.
- **Keine Anmeldung gegenüber dem Internet.** Es gibt keine Benutzerkonten,
  keine Zwei-Faktor-Anmeldung, keine Rechteverwaltung.
- **Die PIN ist kein Schutz gegen Angreifer.** Sie steht vor der
  *Konfiguration* und schützt gegen den versehentlichen Fehlgriff im Haushalt
  — ein Kind, ein Gast, der eigene Daumen. Die Bedienung selbst ist bewußt
  offen; ein Lichtschalter, der eine Anmeldung verlangt, wäre kein
  Lichtschalter.
- **Keine Cloud, keine Fremdkonten, kein Sprachassistent.** Das System spricht
  mit nichts außerhalb des eigenen Netzes.

**Wer das Gerät aus dem Internet erreichbar macht — per Portfreigabe, per
Reverse Proxy ohne Authentifizierung, per exponiertem VPN-losen Zugang —,
handelt gegen die Bauart dieses Systems.** Wer von unterwegs zugreifen will,
baut ein VPN ins eigene Netz und läßt den Dienst dort, wo er hingehört.

## Was die Software zusagt

Diese Zusagen werden in der untersten Schicht erzwungen, beim Schreiben ins
Prozessabbild, und gelten für **jeden** Befehl — Panel, API, Szene, Zeitplan,
Wandtaster:

1. **Richtungsverriegelung.** Zwei gegenläufige Ausgänge eines Antriebs sind
   nie gleichzeitig aktiv.
2. **Umschaltpause.** Vor einem Richtungswechsel sind beide Ausgänge
   mindestens 500 ms aus, damit der Motor auslaufen kann.
3. **Abschaltgrenze.** Jede Fahrbewegung endet nach einer konfigurierten
   Höchstdauer.
4. **Definierter Zustand nach Neustart.** Ausgänge starten aus. Positionen von
   Fahrgeräten gelten als unbekannt, solange sie nicht referenziert sind.
5. **Grenzwerte bei Analogausgängen** werden hart begrenzt.

Es gibt **keinen Bedienpfad an diesen Regeln vorbei.** Das ist die eine Zusage,
die alle anderen trägt.

## Was die Software ausdrücklich nicht ersetzt

- **Mechanische Endschalter** im Antrieb. Die Positionsschätzung ist eine
  Rechnung aus der Fahrdauer, keine Messung. Der Motor muß sich selbst
  abschalten können.
- **Mechanisch verriegelte Koppelrelais** bei Rollladen. Die
  Richtungsverriegelung der Software ist die eine Hälfte; die andere gehört in
  die Hardware. Zwei getrennte Relais nebeneinander sind keine Verriegelung —
  bei verklebtem Kontakt können beide zugleich geschlossen sein.
- **Thermischen Motorschutz.** Die Abschaltgrenze begrenzt die Fahrdauer, nicht
  die Motortemperatur.
- **Überstrom- und Fehlerstromschutz.** Das ist Sache der Installation.
- **Eine unterbrechungsfreie Stromversorgung.** Bei Netzausfall fällt alles
  aus, und beim Wiederkehren starten die Ausgänge aus.

## Was bei einem Ausfall passiert

Das ist Absicht und soll bekannt sein:

- **Fällt der Rechner aus**, schalten die Klemmen ihre Ausgänge nach etwa
  100 ms über ihren eigenen Watchdog ab. Ein Antrieb, der gerade fuhr, bleibt
  stehen; ein Licht, das an war, geht aus.
- **Fällt der Bus aus**, läuft der Takt weiter und der Adapter holt sich den
  Bus selbst zurück. Während der Störung gilt jede Position als unsicher.
- **Nach jedem Neustart legt das System kurz das Licht im ganzen Haus um** —
  Ausgänge starten aus. Updates gehören deshalb in eine ruhige Tageszeit.

## Gewährleistung

Keine. Die Software steht unter der MIT-Lizenz und wird ohne jede
Gewährleistung bereitgestellt, ausdrücklich auch ohne Zusicherung der
Marktgängigkeit oder der Eignung für einen bestimmten Zweck. Der vollständige
Wortlaut steht in [LICENSE](LICENSE).

Wer dieses System in seinem Haus betreibt, tut das auf eigene Verantwortung.

## Eine Schwachstelle melden

Sicherheitslücken bitte **nicht** als öffentliches Issue. Über die private
Meldefunktion des Hosters (bei GitHub: „Report a vulnerability" im Reiter
Security) oder auf einem anderen nicht-öffentlichen Weg an den Autor.

Zur Einordnung: Angriffe, die einen bereits im Heimnetz stehenden Angreifer
voraussetzen, sind für dieses System kein Sonderfall, sondern der offen
dokumentierte Normalfall — siehe „Kein Fernzugriff vorgesehen". Interessant
sind Wege, die darüber hinausgehen: eine Umgehung der Sicherheitsschicht, ein
Weg, über den ein Befehl die Verriegelung ausläßt, oder ein Fehler, der die
Konfigurationsdatenbank beschädigt.
