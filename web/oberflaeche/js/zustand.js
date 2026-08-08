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
