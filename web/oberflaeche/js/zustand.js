/**
 * Die fuenf Zustaende, an einer Stelle abgeleitet.
 *
 * Reine Funktionen, kein DOM, keine Netzverbindung. Wer wissen will, was eine
 * Kachel anzeigt, fragt hier — und nirgends sonst wird diese Entscheidung noch
 * einmal getroffen.
 */

export const ZUSTAND = {
  an: "an",
  aus: "aus",
  unbekannt: "unbekannt",
  wirdGeschaltet: "wird_geschaltet",
  keineRueckmeldung: "keine_rueckmeldung",
};

/** Die Zustaende eines Antriebs. */
export const FAHRZUSTAND = {
  faehrtAuf: "faehrt_auf",
  faehrtAb: "faehrt_ab",
  steht: "steht",
  unbekannt: "unbekannt",
  wirdGefahren: "wird_gefahren",
  keineRueckmeldung: "keine_rueckmeldung",
};

/**
 * Wie lange ein Befehl ohne Aenderung des Ist-Werts als "wird geschaltet"
 * gilt. Danach heisst es "keine Rueckmeldung".
 */
export const RUECKMELDEFRIST = 1000;

/**
 * Die Umschaltpause der Sicherheitsschicht, in Millisekunden.
 *
 * Muss mit `UMSCHALTPAUSE` in `crates/ha-sicherheit/src/lib.rs` uebereinstimmen.
 * Sie steht hier **nicht**, um sie durchzusetzen — das tut allein die
 * Sicherheitsschicht —, sondern damit die Anzeige weiss, wie lange ein
 * ausbleibender Wert noch normal ist.
 */
export const UMSCHALTPAUSE = 500;

/**
 * Frist fuer Fahrbefehle. Laenger als die fuers Schalten, und zwar genau um
 * die Umschaltpause.
 *
 * # Warum sie nicht dieselbe sein darf
 *
 * Bei einem Richtungswechsel schaltet die Sicherheitsschicht zuerst
 * `UMSCHALTPAUSE` lang **beide** Ausgaenge aus und gibt die neue Richtung erst
 * danach frei. Der Vermerk erwartet den neuen Wert aber ab dem Absenden. Mit
 * der Schaltfrist von 1000 ms blieben nur 500 ms Luft fuer Netz, Buszyklus und
 * WebSocket — eine **korrekt arbeitende** Umschaltpause erschiene dann als
 * "keine Rueckmeldung", also als Stoerung.
 *
 * Das waere die schlimmste Sorte Fehlmeldung: Sie beschuldigt die Anlage
 * genau in dem Augenblick, in dem eine Sicherheitsregel ihre Arbeit tut. Der
 * Bediener drueckt dann noch einmal.
 *
 * Deshalb bekommt die Fahrt dieselbe Luft wie das Schalten **zusaetzlich** zur
 * bekannten Pause. Eine ausbleibende Rueckmeldung heisst damit weiterhin, was
 * sie heissen soll: die Anlage antwortet nicht.
 */
export const FAHR_RUECKMELDEFRIST = UMSCHALTPAUSE + RUECKMELDEFRIST;

/**
 * Leitet den Zustand eines Datenpunkts ab.
 *
 * @param {object} lage
 * @param {boolean|null} lage.wert       gemeldeter Ist-Wert; `null` heisst
 *                                       "nie gemeldet" und ist **nicht** `false`
 * @param {boolean} [lage.verfuegbar]    ob der Kanal am Bus ist
 * @param {{ziel: boolean, seit: number}|null} [lage.befehl] offener Befehl
 * @param {number} lage.jetzt            Zeitstempel in ms
 * @returns {string} einer aus ZUSTAND
 */
export function zustandAbleiten({ wert, verfuegbar = true, befehl = null, jetzt }) {
  // Solange der Ist-Wert dem Befehl noch nicht gefolgt ist, zeigt die Kachel
  // den Wartezustand — nie den Zielzustand. Angezeigt wird das Ist.
  if (befehl && wert !== befehl.ziel) {
    return jetzt - befehl.seit >= RUECKMELDEFRIST
      ? ZUSTAND.keineRueckmeldung
      : ZUSTAND.wirdGeschaltet;
  }

  // Ohne Kanal am Bus gibt es keinen Wert. Das ist eine Aussage ueber die
  // Anlage, keine ueber den Schaltzustand — also nie "aus".
  if (!verfuegbar) {
    return ZUSTAND.unbekannt;
  }

  if (wert === true) return ZUSTAND.an;
  if (wert === false) return ZUSTAND.aus;
  return ZUSTAND.unbekannt;
}

/**
 * Der Text unter dem Namen. Bestaetigt, was die Flaeche schon zeigt.
 *
 * `verfuegbar` unterscheidet die beiden Wege in den Zustand "unbekannt":
 * nie gemeldet, oder Kanal gar nicht am Bus.
 */
export function zustandstext(zustand, verfuegbar = true) {
  switch (zustand) {
    case ZUSTAND.an:
      return "an";
    case ZUSTAND.aus:
      return "aus";
    case ZUSTAND.wirdGeschaltet:
      return "wird geschaltet …";
    case ZUSTAND.keineRueckmeldung:
      return "keine Rückmeldung";
    default:
      return verfuegbar ? "unbekannt" : "nicht am Bus";
  }
}

/**
 * Was ein Antippen bewirken soll.
 *
 * Aus "an" wird aus, aus allem anderen wird an. Ein Geraet, dessen Zustand
 * niemand kennt, laesst sich damit einschalten — das ist die Handlung, die
 * gemeint ist, wenn man auf eine schraffierte Kachel tippt.
 */
export function schaltziel(wert) {
  return wert !== true;
}

/**
 * Ob ein soeben abgesetzter Befehl ueberhaupt auf eine Rueckmeldung wartet.
 *
 * # Warum es diese Frage geben muss
 *
 * Ein Vermerk verfaellt, sobald die Anlage den Zielwert **meldet**. Gemeldet
 * wird aber nur, was sich **aendert** — der WebSocket schickt nach dem
 * Vollbild nur noch Aenderungen. Ein Befehl, dessen Zielwert schon anliegt,
 * loest deshalb gar keine Meldung aus: der Vermerk bliebe stehen, bis
 * irgendwann ein fremder Wert zufaellig das Abgleichen anstoesst, und die
 * Kachel meldete nach 1,5 s „keine Rückmeldung" — eine Stoerung, die es nicht
 * gibt.
 *
 * Am deutlichsten beim Antrieb, weil ein Fahrbefehl **zwei** Ausgaenge
 * vermerkt und einer davon fast immer schon stimmt: „Ab" will den
 * Auf-Ausgang aus, und der ist es meistens schon. „Stop" an einem stehenden
 * Antrieb will beide aus — dann aendert sich gar nichts, und die Kachel
 * meldete eine Stoerung, obwohl die Anlage genau das tut, was befohlen wurde.
 *
 * `null` heisst „nie gemeldet" und ist **nicht** `false`: darauf wird
 * gewartet, denn was anliegt, weiss niemand.
 */
export function vermerkNoetig(istwert, ziel) {
  return istwert !== ziel;
}

/**
 * Leitet den Zustand eines Antriebs aus **beiden** Ausgaengen ab.
 *
 * Der Unterschied zum Schalten: Es gibt keinen Sollzustand, den man anzeigen
 * koennte. Ein Antrieb ist nicht "auf" oder "ab" — er faehrt gerade, oder er
 * steht. Wo er dabei steht, weiss diese Phase nicht; die Positionsanzeige
 * kommt mit Phase 2b.
 *
 * @param {object} lage
 * @param {boolean|null} lage.auf        Ist-Wert des Auf-Ausgangs
 * @param {boolean|null} lage.ab         Ist-Wert des Ab-Ausgangs
 * @param {boolean} [lage.verfuegbar]    ob beide Kanaele am Bus sind
 * @param {{ziel: boolean, seit: number}|null} [lage.befehlAuf] offener Befehl
 * @param {{ziel: boolean, seit: number}|null} [lage.befehlAb]  offener Befehl
 * @param {number} lage.jetzt            Zeitstempel in ms
 * @returns {string} einer aus FAHRZUSTAND
 */
export function fahrzustandAbleiten({
  auf,
  ab,
  verfuegbar = true,
  befehlAuf = null,
  befehlAb = null,
  jetzt,
}) {
  // Solange ein Ausgang seinem Befehl noch nicht gefolgt ist, zeigt die Kachel
  // den Wartezustand. Waehrend der Umschaltpause ist das der richtige und
  // gewollte Zustand: die Anlage arbeitet, sie ist nur absichtlich langsam.
  const offen = [
    befehlAuf && auf !== befehlAuf.ziel ? befehlAuf : null,
    befehlAb && ab !== befehlAb.ziel ? befehlAb : null,
  ].filter(Boolean);

  if (offen.length > 0) {
    // Der aelteste offene Befehl entscheidet: er wartet am laengsten.
    const seit = Math.min(...offen.map((befehl) => befehl.seit));
    return jetzt - seit >= FAHR_RUECKMELDEFRIST
      ? FAHRZUSTAND.keineRueckmeldung
      : FAHRZUSTAND.wirdGefahren;
  }

  if (!verfuegbar) {
    return FAHRZUSTAND.unbekannt;
  }

  // Beide zugleich darf es nicht geben — die Sicherheitsschicht laesst es
  // nicht zu. Faende es sich hier doch, waere "faehrt auf" eine Behauptung,
  // die niemand pruefen kann. Dann lieber "unbekannt".
  if (auf === true && ab === true) return FAHRZUSTAND.unbekannt;

  if (auf === true) return FAHRZUSTAND.faehrtAuf;
  if (ab === true) return FAHRZUSTAND.faehrtAb;
  if (auf === false && ab === false) return FAHRZUSTAND.steht;
  return FAHRZUSTAND.unbekannt;
}

/** Der Text unter dem Namen einer Antriebskachel. */
export function fahrzustandstext(zustand, verfuegbar = true) {
  switch (zustand) {
    case FAHRZUSTAND.faehrtAuf:
      return "fährt auf";
    case FAHRZUSTAND.faehrtAb:
      return "fährt ab";
    case FAHRZUSTAND.steht:
      return "steht";
    case FAHRZUSTAND.wirdGefahren:
      return "wird gefahren …";
    case FAHRZUSTAND.keineRueckmeldung:
      return "keine Rückmeldung";
    default:
      return verfuegbar ? "unbekannt" : "nicht am Bus";
  }
}

/**
 * Welche Werte die beiden Ausgaenge nach einer Fahrt haben sollen.
 *
 * Damit laesst sich ein Fahrbefehl auf die vorhandene Vermerk-Mechanik
 * abbilden, die je Datenpunkt einen Zielwert kennt — ein Fahrbefehl braucht
 * dort keinen Sonderfall.
 */
export function fahrziele(fahrt) {
  switch (fahrt) {
    case "auf":
      return { auf: true, ab: false };
    case "ab":
      return { auf: false, ab: true };
    default:
      return { auf: false, ab: false };
  }
}

// ----- Position und Schieber -------------------------------------------------

/**
 * Wie oft ein gehaltener Fahrbefehl nachgeschickt wird, in Millisekunden.
 *
 * Deutlich unter der Totmannfrist des Backends (300 ms), damit ein einzelner
 * verlorener Befehl den Antrieb nicht sofort anhalten laesst. Zu kurz waere
 * es auch nicht besser: jeder Nachschub ist eine HTTP-Anfrage.
 */
export const NACHSCHUBTAKT = 200;

/**
 * Nach dieser Zeit hoert das Halten von selbst auf, auch wenn der Finger noch
 * zu liegen scheint.
 *
 * # Wogegen das schuetzt
 *
 * Gegen den einen Fall, den weder die Zustandspruefung noch der Totmann im
 * Backend abfangen: ein Touch-Treiber, der das Loslassen verschluckt. Der
 * Zeiger gilt dann weiter als erfasst, die Seite schickt brav nach, und das
 * Backend sieht einen Finger, der nie losgelassen wird.
 *
 * Eine Minute ist reichlich — ein Rollladen faehrt zwanzig Sekunden. Wer so
 * lange haelt, haelt nicht mehr; er ist weg. Die Abschaltgrenze im Backend
 * faenge es ohnehin, das hier ist die frueher greifende Bremse.
 */
export const HALTE_HOECHSTDAUER = 60_000;

/**
 * Ob in diesem Augenblick nachgeschickt werden darf.
 *
 * # Warum das eine Frage nach dem Zustand ist und keine nach Ereignissen
 *
 * „Der Finger ist weg" laesst sich auf viele Arten mitteilen: `pointerup`,
 * `pointercancel`, `pointerleave`, ein Fokuswechsel, ein Tabwechsel, ein
 * `pagehide`, ein Verbindungsabriss — und auf Arten, die hier niemand
 * aufgezaehlt hat. Eine Liste von Endereignissen ist eine Sperrliste, und
 * Sperrlisten sind unvollstaendig; die vergessene Zeile ist ein Antrieb, der
 * weiterfaehrt, wenn niemand mehr zusieht.
 *
 * Deshalb steht die Frage andersherum: **nachgeschickt wird nur, solange
 * positiv feststeht, dass der Finger liegt.** Jeder Takt prueft das neu. Ein
 * verpasstes Ereignis kostet dann hoechstens einen Takt, keine Zusage — und
 * die Ereignisse selbst sind nur der schnellere Weg zum selben Ergebnis.
 *
 * Faellt die Seite ganz aus — gedrosselter Tab, haengender Renderer,
 * geschlossener Deckel —, feuert der Takt nicht, also wird nichts geschickt,
 * also stoppt der Antrieb. **Der Ausfall des Nachschubs ist der sichere
 * Zustand.** Genau dafuer ist das Totmannprinzip so herum gebaut.
 *
 * @param {object} lage
 * # Wenn eine Bedingung je herausfaellt
 *
 * Jede steht fuer sich, und jede laesst sich einzeln entfernen. Wer eine
 * herausnimmt, **schreibt hier hin, welche und warum** — sonst sieht die Liste
 * hinterher aus wie eine, die nie vollstaendig war, und der naechste raeumt
 * die restlichen gleich mit weg.
 *
 * Unter Beobachtung steht `fokus`. Im Kioskbetrieb sollte `document.hasFocus()`
 * durchgehend wahr sein; liefert das Panel dort `false`, endet jede gehaltene
 * Fahrt nach 300 ms. Das faellt sofort auf und ist ungefaehrlich — aber falls
 * es so kommt, faellt **nur diese eine** Bedingung weg, nicht die Pruefung.
 *
 * @param {boolean} lage.fingerLiegt  Der Zeiger ist noch von dieser Taste erfasst
 * @param {boolean} lage.sichtbar     `document.visibilityState === "visible"`
 * @param {boolean} lage.fokus        `document.hasFocus()`
 * @param {boolean} lage.verbunden    Der WebSocket steht
 * @param {boolean} lage.imDokument   Die Taste haengt noch im Dokument
 * @param {number}  lage.seit         Wann das Halten begann
 * @param {number}  lage.jetzt        Zeitstempel in ms
 */
export function nachschubErlaubt({
  fingerLiegt,
  sichtbar,
  fokus,
  verbunden,
  imDokument,
  seit,
  jetzt,
}) {
  return (
    fingerLiegt === true &&
    sichtbar === true &&
    fokus === true &&
    verbunden === true &&
    imDokument === true &&
    jetzt - seit < HALTE_HOECHSTDAUER
  );
}

/**
 * Die Position als Text. `null` heisst unbekannt und wird zum Strich.
 *
 * Ein Strich und keine Null: ein Rollladen, dessen Lage niemand kennt, darf nie
 * als „ganz offen" erscheinen. Dieselbe Regel wie bei einem Datenpunkt ohne
 * Wert.
 */
export function positionstext(prozent) {
  if (typeof prozent !== "number" || Number.isNaN(prozent)) return "—";
  return `${Math.round(prozent)} %`;
}

/**
 * Wie hoch die Fuellung des Schiebers steht, in Prozent von oben.
 *
 * Die Fuellung stellt den **Rollladen selbst** dar und waechst von oben nach
 * unten — wie der Behang am Fenster. Ein leerer Balken heisst offen.
 * Unbekannt heisst keine Fuellung: lieber nichts zeigen als etwas Falsches.
 */
export function fuellhoehe(prozent) {
  if (typeof prozent !== "number" || Number.isNaN(prozent)) return 0;
  return Math.min(100, Math.max(0, prozent));
}

/** Um wie viel Prozent eine Feintaste die Position verschiebt. */
export const FEINSCHRITT = 5;

/**
 * Eine Uhrzeit als `HH:MM`, aus Unix-Sekunden.
 *
 * `null`, wo kein Zeitpunkt bekannt ist — dann sagt der Text das, statt eine
 * Uhrzeit zu erfinden.
 */
export function uhrzeit(sekunden) {
  if (!Number.isFinite(sekunden)) return null;
  const zeitpunkt = new Date(sekunden * 1000);
  if (Number.isNaN(zeitpunkt.getTime())) return null;
  return `${String(zeitpunkt.getHours()).padStart(2, "0")}:${String(
    zeitpunkt.getMinutes()
  ).padStart(2, "0")}`;
}

/**
 * Tag und Uhrzeit, für einen Zeitpunkt, der länger her sein kann.
 *
 * Der Tag fällt weg, wenn er heute ist — „um 07:14" liest sich am Panel
 * flüssiger als das volle Datum, und der Fall ist der häufigste. Die Jahreszahl
 * steht umgekehrt nur da, wenn sie etwas sagt: dieselbe Überlegung wie bei
 * `datumKurz` in der Konfiguration. Ein Wert vom November ohne Jahr liest sich
 * wie neulich, auch wenn er vier Jahre alt ist.
 */
export function zeitpunkttext(sekunden) {
  const zeit = uhrzeit(sekunden);
  if (zeit === null) return null;
  const tag = new Date(sekunden * 1000);
  const heute = new Date();
  const gleicherTag =
    tag.getFullYear() === heute.getFullYear() &&
    tag.getMonth() === heute.getMonth() &&
    tag.getDate() === heute.getDate();
  if (gleicherTag) return `um ${zeit}`;
  const datum =
    `${String(tag.getDate()).padStart(2, "0")}.` +
    `${String(tag.getMonth() + 1).padStart(2, "0")}.` +
    (tag.getFullYear() === heute.getFullYear() ? "" : String(tag.getFullYear()));
  return `am ${datum} um ${zeit}`;
}

/**
 * Warum es keine Position gibt — in einem halben Satz, kurz genug für eine
 * Zeile.
 *
 * # Warum das hier steht und nicht im Backend
 *
 * Weil hier die Uhr des Panels steht. „Seit dem Neustart" allein ist eine
 * schwache Auskunft; „seit dem Neustart um 03:12" sagt dem Bediener sofort,
 * dass nachts der Strom weg war und niemand etwas kaputt gemacht hat. Die
 * Zeitzone kennt nur der Browser.
 *
 * # Warum fünf Sätze und nicht einer
 *
 * Weil die Lagen Verschiedenes verlangen: messen, referenzieren, oder gar
 * nichts. Eine Sammelmeldung zwang bei jedem Vorkommnis zum Raten — das war
 * der Anlass für diese Funktion.
 *
 * @param {string|null} grund  Wie ihn die API liefert
 * @param {number|null} gestartetAm  Unix-Sekunden des Prozessstarts
 */
export function positionsgrundtext(grund, gestartetAm) {
  switch (grund) {
    case "nie-referenziert":
      return "noch nie referenziert";
    case "fahrdauer-fehlt":
      return "Fahrdauer fehlt";
    case "seit-neustart": {
      const zeit = uhrzeit(gestartetAm);
      return zeit === null ? "seit dem Neustart" : `seit dem Neustart um ${zeit}`;
    }
    case "fahrt-unterbrochen":
      return "Fahrt wurde unterbrochen";
    case "fahrdauer-geaendert":
      return "Fahrdauer wurde geändert";
    default:
      // Ein Grund, den diese Oberflaeche nicht kennt, kann nur aus einer
      // neueren Steuerung stammen. Dann ist „unbekannt" ohne Erklaerung die
      // Auskunft, die stimmt — geraten wird nicht.
      return "unbekannt";
  }
}

/**
 * Was mit dieser Lage zu tun ist, als ganzer Satz für den gesperrten Schieber.
 *
 * Der Handgriff steht dabei, nicht nur die Diagnose: „referenzieren" heißt
 * einmal in eine Endlage fahren, „messen" heißt in die Konfiguration gehen.
 */
export function positionsgrundhinweis(grund, gestartetAm) {
  const kurz = positionsgrundtext(grund, gestartetAm);
  switch (grund) {
    case "fahrdauer-fehlt":
      return (
        `Die Position ist unbekannt: ${kurz}. Ohne sie gibt es keine Position — ` +
        "nachtragen lässt sie sich in der Konfiguration."
      );
    case "seit-neustart":
      return (
        `Die Position ist unbekannt: ${kurz}. Dieser Antrieb ist als von Hand ` +
        "verstellbar eingerichtet, deshalb gilt sie nach jedem Neustart neu. " +
        "Einmal ganz auf oder ganz zu fahren stellt sie her."
      );
    default:
      return (
        `Die Position ist unbekannt: ${kurz}. Einmal ganz auf oder ganz zu fahren ` +
        "stellt sie wieder her; bis dahin sind nur die Endlagen erreichbar."
      );
  }
}

/**
 * Ob sich der Schieber ziehen laesst — und wenn nicht, warum.
 *
 * # Warum der Grund hier entsteht und nicht erst beim Abweisen
 *
 * Das Backend weist eine Zielposition ohne bekannte Position ohnehin ab. Ein
 * Bedienelement, das sich ziehen laesst und erst **beim Loslassen** sagt, dass
 * es nicht ging, ist aber schlechter als eines, das es vorher sagt: der
 * Bediener hat dann schon gezielt und bekommt eine Absage auf etwas, das
 * aussah, als ginge es.
 *
 * # Warum der Grund aus dem Antriebsstand kommt und nicht mehr geraten wird
 *
 * Frueher stand hier eine Fallunterscheidung: erst `fahrdauer_ms` pruefen, dann
 * „Position unbekannt" fuer alles Uebrige. Damit gab es genau zwei Auskuenfte
 * fuer fuenf Lagen. Der Grund entsteht jetzt dort, wo die Position
 * verlorengeht, und wird hier nur noch in einen Satz gesetzt.
 *
 * @param {object} geraet  Wie ihn die API liefert
 * @param {object|null} stand  Der Antriebsstand aus dem WebSocket, falls es
 *   einen gibt — er traegt den frischeren Grund
 * @param {number|null} gestartetAm  Unix-Sekunden des Prozessstarts
 * @returns {{ziehbar: boolean, grund: string|null, kurz: string|null}}
 */
export function ziehbarkeit(geraet, stand, gestartetAm) {
  const position = stand ? stand.position_prozent : geraet?.position_prozent;
  if (typeof position === "number") {
    return { ziehbar: true, grund: null, kurz: null };
  }
  const grund = (stand ? stand.position_grund : geraet?.position_grund) || null;
  return {
    ziehbar: false,
    grund: positionsgrundhinweis(grund, gestartetAm),
    kurz: positionsgrundtext(grund, gestartetAm),
  };
}

// ----- Die Ziehgeste der Zentralbefehle --------------------------------------

/**
 * Wie weit gezogen werden muss, damit ein Zentralbefehl auslöst — als Anteil
 * der **halben** Bahn.
 *
 * Die Geste ist der ganze Schutz. „Alle Rollladen ab" ist ein Befehl an das
 * ganze Haus, und ein Knopf dafür wäre im Vorbeigehen ausgelöst; deshalb
 * verlangt `docs/gestaltung.md` hier eine bewusste Geste statt eines
 * Tastendrucks. Ein Schwellenwert, den man mit einem Streifen erreicht, wäre
 * derselbe Knopf mit mehr Schritten.
 */
export const ZIEHSCHWELLE_ANTEIL = 0.4;

/**
 * Und mindestens so viele Pixel, unabhängig von der Bahnbreite.
 *
 * Auf einem schmalen Handy wären 40 % einer halben Bahn ein paar Millimeter —
 * weniger als das Wackeln beim Antippen. Die zwei Bedingungen zusammen sind
 * dasselbe Maß auf jedem Gerät: ein Weg, den nur zurücklegt, wer ihn meint.
 */
export const ZIEHSCHWELLE_MINDESTWEG = 44;

/**
 * Deutet einen Ziehweg: `null`, `"links"` oder `"rechts"`.
 *
 * `null` heißt **nichts tun** — der Griff federt zurück in die Mitte und kein
 * Befehl geht hinaus. Das ist der Normalfall bei jedem Antippen und bei jedem
 * versehentlichen Streifen.
 *
 * Die Bahnbreite ist die **ganze** Bahn; gezogen wird aus ihrer Mitte, also
 * steht die Schwelle auf der halben.
 *
 * @param {number} weg      Waagerechter Weg vom Mittelpunkt, in Pixeln.
 *                          Negativ ist nach links.
 * @param {number} breite   Breite der ganzen Bahn, in Pixeln.
 * @returns {"links"|"rechts"|null}
 */
export function ziehrichtung(weg, breite) {
  // Eine Bahn ohne Breite gibt es beim ersten Zeichnen und in einer verborgenen
  // Ansicht. Dann löst nichts aus — geraten wird nicht.
  if (!Number.isFinite(weg) || !Number.isFinite(breite) || breite <= 0) return null;

  const schwelle = Math.max((breite / 2) * ZIEHSCHWELLE_ANTEIL, ZIEHSCHWELLE_MINDESTWEG);
  if (Math.abs(weg) < schwelle) return null;
  return weg < 0 ? "links" : "rechts";
}

/**
 * Wie weit der Griff dem Finger folgen darf, in Pixeln — er läuft nicht aus
 * seiner Bahn heraus.
 *
 * Der Griff zeigt den Weg an, er ist nicht der Weg: ausgelöst wird über
 * [`ziehrichtung`] am tatsächlich zurückgelegten Weg. Beides zu vermengen
 * hieße, dass ein Finger, der über den Rand hinausgeht, den Befehl wieder
 * zurücknähme.
 */
export function griffweg(weg, breite) {
  if (!Number.isFinite(weg) || !Number.isFinite(breite) || breite <= 0) return 0;
  const rand = breite / 2;
  return Math.min(rand, Math.max(-rand, weg));
}

// ----- Analogwerte -----------------------------------------------------------

/**
 * Wie viele Tausendstel eine Einheit hat.
 *
 * Alles Analoge kommt als Ganzzahl über die Leitung — 21,5 °C sind `21500`.
 * Der Grund steht in `ha_kern::datenpunkt::Tausendstel`: `Wert` leitet `Eq`
 * ab, und `NaN.clamp(a, b)` ist NaN. Geteilt wird erst hier, wo angezeigt
 * wird.
 */
export const TAUSENDSTEL = 1000;

/** Um wie viel Prozent eine Feintaste einen Stellwert verschiebt. */
export const STELLSCHRITT = 1;

/**
 * Der Zustand eines stellbaren Geräts.
 *
 * Ein Analogwert über null ist „an", die Null ist „aus", und `null` bleibt
 * `null`: ein Dimmer, der nie gemeldet hat, ist **nicht** aus. Ein leerer
 * Füllstand hieße null Prozent, und das ist eine Aussage über die Lampe, die
 * niemand belegen kann.
 *
 * # Warum es hier keinen Wartezustand gibt
 *
 * Weil diese Seite den Zielwert nicht kennt — und ein Wartezustand, der auf
 * den falschen Zielwert wartet, geht nie wieder weg.
 *
 * Bei „an" entscheidet das Backend, welcher Wert gilt: der zuletzt
 * eingestellte, den es sich gemerkt hat. Und bei einem gestellten Wert kappt
 * die Sicherheitsschicht auf die Grenzen am Kanal — wer 80 % schickt und
 * 60 % zurückbekommt, hat keine fehlende Rückmeldung, sondern genau die
 * Antwort, die Sicherheitsregel 5 verspricht.
 *
 * Der Preis ist klein: der Ist-Wert steht innerhalb eines Abholtakts da, also
 * nach 20 ms. Der Wartezustand ist für Rückmeldungen gebaut, die eine Sekunde
 * brauchen.
 */
export function stellzustandAbleiten({ wert, verfuegbar = true }) {
  if (!verfuegbar) return ZUSTAND.unbekannt;
  if (typeof wert !== "number") return ZUSTAND.unbekannt;
  return wert > 0 ? ZUSTAND.an : ZUSTAND.aus;
}

/**
 * Der Prozentwert eines Stellwerts, oder `null`.
 *
 * `null` heißt unbekannt und ist **nicht** null Prozent — dieselbe Regel wie
 * bei der Position eines Antriebs.
 */
export function stellprozent(wert) {
  if (typeof wert !== "number") return null;
  return wert / TAUSENDSTEL;
}

/** „47 %" oder ein Strich, wo niemand etwas weiß. */
export function stellwerttext(wert) {
  const prozent = stellprozent(wert);
  if (prozent === null) return "–";
  return `${Math.round(prozent)} %`;
}

/**
 * Ein gemessener Wert mit seiner Einheit, auf eine Nachkommastelle.
 *
 * Eine Stelle und nicht mehr: eine EL3204 löst 0,1 °C auf, und das Totband im
 * Kern läßt nichts Feineres durch. Weitere Stellen wären erfundene Genauigkeit.
 *
 * Ein Strich, wo nichts gemeldet ist — nie eine Null. Eine Temperatur von
 * 0,0 °C sieht aus wie eine Messung.
 */
export function messwerttext(wert, einheit) {
  if (typeof wert !== "number") return "–";
  const zahl = (wert / TAUSENDSTEL).toFixed(1).replace(".", ",");
  return einheit ? `${zahl} ${einheit}` : zahl;
}

/**
 * Rechnet einen gemessenen Wert in die Anzeigeeinheit um.
 *
 * Dieselbe Formel wie `ha_geraete::Messumrechnung` und dieselbe Einheit:
 * Tausendstel hinein, Tausendstel heraus. **Nicht gekappt** — ein Fühler, der
 * über seinen Bereich hinausgeht, sagt damit etwas.
 *
 * Ohne Umrechnung bleibt der Wert, wie er ist; dann zeigt die Kachel die
 * Kanaleinheit.
 */
export function anzeigewert(wert, umrechnung) {
  if (typeof wert !== "number" || !umrechnung) return wert;
  const breite = umrechnung.roh_max - umrechnung.roh_min;
  if (!breite) return wert;
  const spanne = umrechnung.anzeige_max - umrechnung.anzeige_min;
  return umrechnung.anzeige_min + ((wert - umrechnung.roh_min) * spanne) / breite;
}
