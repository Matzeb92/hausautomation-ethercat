/**
 * Offene Befehle — der Wartezustand.
 *
 * Ein Befehl wird hier nur **vermerkt**. Angezeigt wird weiter der gemeldete
 * Ist-Wert; der Vermerk sagt allein, dass etwas unterwegs ist. Er verfaellt,
 * sobald die Anlage den Zielwert meldet — nicht, wenn der Server die Anfrage
 * annimmt. Die API antwortet dort bewusst mit "angenommen", nicht mit
 * "erledigt".
 *
 * Bleibt die Rueckmeldung laenger als eine Sekunde aus, wird aus dem
 * Wartezustand "keine Rueckmeldung". Der Vermerk bleibt dann stehen: er
 * verschwindet erst, wenn die Anlage tatsaechlich meldet.
 *
 * **Vermerkt wird nur, worauf es etwas zu warten gibt.** Ein Befehl auf einen
 * Wert, der schon anliegt, bekommt keinen — sonst wartete die Kachel auf eine
 * Meldung, die es nie geben wird, denn gemeldet werden nur Aenderungen.
 */

import { beobachten as werteBeobachten, wert } from "./verbindung.js";
import { FAHR_RUECKMELDEFRIST, vermerkNoetig } from "./zustand.js";

/** Datenpunktname auf `{ziel, seit}`. */
const offene = new Map();

const horcher = new Set();
let takt = null;

export function beobachten(rueckruf) {
  horcher.add(rueckruf);
  return () => horcher.delete(rueckruf);
}

function melden() {
  for (const rueckruf of horcher) rueckruf();
}

/** Der offene Befehl zu einem Datenpunkt, oder `null`. */
export function offenerBefehl(datenpunkt) {
  return offene.get(datenpunkt) || null;
}

/**
 * Vermerkt einen soeben abgeschickten Befehl.
 *
 * Liegt der Zielwert schon an, entsteht **kein** Vermerk: es gibt nichts
 * abzuwarten, und weil der WebSocket nur Aenderungen schickt, kaeme auch nie
 * eine Meldung, die ihn wieder aufloeste. Siehe [`vermerkNoetig`].
 */
export function vermerken(datenpunkt, ziel) {
  if (!vermerkNoetig(wert(datenpunkt), ziel)) {
    // Ein aelterer Vermerk auf denselben Datenpunkt ist damit erledigt — der
    // Wert steht ja, wo er stehen soll.
    verwerfen(datenpunkt);
    return;
  }

  offene.set(datenpunkt, { ziel, seit: Date.now() });
  taktPruefen();
  melden();
}

/** Nimmt einen Vermerk zurueck — etwa, wenn die API den Befehl abgelehnt hat. */
export function verwerfen(datenpunkt) {
  if (offene.delete(datenpunkt)) {
    melden();
  }
}

/**
 * Loescht alle Vermerke, deren Zielwert die Anlage inzwischen meldet.
 *
 * Der Ist-Wert entscheidet, nicht die Zeit: erreicht der Datenpunkt sein Ziel,
 * ist der Befehl erledigt, gleich ob durch diesen Befehl oder durch einen
 * Taster an der Wand.
 */
function abgleichen() {
  let geaendert = false;
  for (const [datenpunkt, befehl] of offene) {
    if (wert(datenpunkt) === befehl.ziel) {
      offene.delete(datenpunkt);
      geaendert = true;
    }
  }
  if (geaendert) melden();
}

/**
 * Haelt die Anzeige waehrend der Wartezeit in Bewegung.
 *
 * Der Uebergang von "wird geschaltet" nach "keine Rueckmeldung" haengt an der
 * Uhr und nicht an einem Ereignis — ohne diesen Takt bliebe die Kachel auf
 * "wird geschaltet" stehen. Sobald alle offenen Befehle die Frist ueberschritten
 * haben, gibt es nichts mehr neu zu zeichnen, und der Takt hoert auf.
 *
 * Massgeblich ist die **laengste** Frist, also die fuers Fahren. Dieser Takt
 * weiss nicht, wozu ein Vermerk gehoert, und soll es auch nicht wissen; hoerte
 * er nach der kuerzeren auf, bliebe eine Antriebskachel auf "wird gefahren …"
 * stehen, statt zur faelligen Stoerungsmeldung zu wechseln. Zu lange zu takten
 * kostet nur ein paar Neuzeichnungen ohne Aenderung.
 */
function taktPruefen() {
  const wartet = [...offene.values()].some(
    (befehl) => Date.now() - befehl.seit < FAHR_RUECKMELDEFRIST
  );

  if (wartet && takt === null) {
    takt = setInterval(() => {
      melden();
      taktPruefen();
    }, 200);
  } else if (!wartet && takt !== null) {
    clearInterval(takt);
    takt = null;
    melden();
  }
}

werteBeobachten(abgleichen);
