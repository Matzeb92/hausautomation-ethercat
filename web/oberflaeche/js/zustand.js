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
 * @param {object} geraet  Wie ihn die API liefert
 * @returns {{ziehbar: boolean, grund: string|null}}
 */
export function ziehbarkeit(geraet) {
  if (!Number.isFinite(geraet?.fahrdauer_ms)) {
    return {
      ziehbar: false,
      grund:
        "Für diesen Antrieb ist keine Fahrdauer eingetragen — ohne sie gibt es " +
        "keine Position. Nachtragen lässt sie sich in der Konfiguration.",
    };
  }
  if (typeof geraet?.position_prozent !== "number") {
    return {
      ziehbar: false,
      grund:
        "Die Position ist unbekannt. Einmal ganz auf oder ganz zu fahren " +
        "stellt sie wieder her; bis dahin sind nur die Endlagen erreichbar.",
    };
  }
  return { ziehbar: true, grund: null };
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
