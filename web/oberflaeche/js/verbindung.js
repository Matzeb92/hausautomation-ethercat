/**
 * Die Verbindung zur Anlage und der Wertespeicher.
 *
 * Der Zustand kommt ueber den WebSocket, nicht ueber wiederholtes Fragen: beim
 * Verbinden ein Vollbild, danach nur noch Aenderungen. Der Browser wird
 * bedient, er fragt nicht.
 *
 * # Warum ein Abriss sichtbar sein muss
 *
 * Reisst die Verbindung ab, bleiben die zuletzt empfangenen Werte stehen. Sie
 * sehen aus wie echte, sind es aber nicht mehr. Deshalb meldet dieses Modul
 * den Verbindungszustand mit, und die Oberflaeche zeigt ihn an — die Werte
 * werden nicht heimlich verworfen und auch nicht heimlich behalten.
 */

const ERSTE_WARTEZEIT = 1000;
const LAENGSTE_WARTEZEIT = 10000;

/** Datenpunktname auf `true` | `false`. Fehlt ein Name, ist sein Wert `null`. */
const werte = new Map();

const horcher = new Set();

let steckdose = null;
let offen = false;
let wartezeit = ERSTE_WARTEZEIT;
let nachlauf = null;

/**
 * Meldet sich bei jeder Aenderung von Werten oder Verbindungszustand.
 * Liefert eine Funktion zum Abmelden.
 */
export function beobachten(rueckruf) {
  horcher.add(rueckruf);
  return () => horcher.delete(rueckruf);
}

function melden() {
  for (const rueckruf of horcher) rueckruf();
}

/**
 * Der zuletzt gemeldete Wert eines Datenpunkts.
 *
 * `null` heisst "nie gemeldet" — und ist etwas anderes als `false`. Ein
 * unbekannter Name faellt in denselben Fall: die Anlage hat nichts dazu
 * gesagt.
 */
export function wert(name) {
  const gemeldet = werte.get(name);
  return gemeldet === undefined ? null : gemeldet;
}

export function verbunden() {
  return offen;
}

function uebernehmen(nachricht) {
  if (nachricht.art === "vollbild") {
    werte.clear();
  } else if (nachricht.art !== "aenderung") {
    return;
  }

  for (const [name, gemeldet] of Object.entries(nachricht.werte || {})) {
    if (gemeldet === null) {
      werte.delete(name);
    } else {
      werte.set(name, gemeldet);
    }
  }
  melden();
}

function verbinden() {
  clearTimeout(nachlauf);
  nachlauf = null;

  const weg = new URL("/ws", location.href);
  weg.protocol = location.protocol === "https:" ? "wss:" : "ws:";

  try {
    steckdose = new WebSocket(weg);
  } catch (fehler) {
    spaeter();
    return;
  }

  steckdose.addEventListener("open", () => {
    offen = true;
    wartezeit = ERSTE_WARTEZEIT;
    melden();
  });

  steckdose.addEventListener("message", (ereignis) => {
    try {
      uebernehmen(JSON.parse(ereignis.data));
    } catch (fehler) {
      /* Unlesbare Nachricht: lieber verwerfen als einen falschen Wert zeigen. */
    }
  });

  // "close" kommt auch nach "error"; ein Ort fuer den Wiederaufbau genuegt.
  steckdose.addEventListener("close", () => {
    steckdose = null;
    offen = false;
    melden();
    spaeter();
  });
}

/** Wiederverbinden mit wachsendem Abstand, damit ein Ausfall nicht haemmert. */
function spaeter() {
  if (nachlauf !== null) return;
  nachlauf = setTimeout(() => {
    nachlauf = null;
    verbinden();
  }, wartezeit);
  wartezeit = Math.min(wartezeit * 2, LAENGSTE_WARTEZEIT);
}

export function starten() {
  verbinden();

  // Kommt das Panel aus dem Ruhezustand zurueck, soll es nicht erst die
  // laufende Wartezeit absitzen.
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "visible" && !offen && steckdose === null) {
      wartezeit = ERSTE_WARTEZEIT;
      clearTimeout(nachlauf);
      nachlauf = null;
      verbinden();
    }
  });
}
