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

/**
 * Wie lange ein Befehl ohne Aenderung des Ist-Werts als "wird geschaltet"
 * gilt. Danach heisst es "keine Rueckmeldung".
 */
export const RUECKMELDEFRIST = 1000;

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
      return "keine Rueckmeldung";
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
