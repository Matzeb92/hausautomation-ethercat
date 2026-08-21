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

import { melden } from "./meldung.js";

const ERSTE_WARTEZEIT = 1000;
const LAENGSTE_WARTEZEIT = 10000;

/** Datenpunktname auf `true` | `false`. Fehlt ein Name, ist sein Wert `null`. */
const werte = new Map();

/**
 * Position und Fahrziel je Antrieb, in der Reihenfolge der Fahrpaare.
 *
 * **Schaetzungen aus Fahrdauer, keine Messungen** — es gibt keinen Geber am
 * Rollladen. `null` heisst unbekannt und ist nicht null Prozent.
 *
 * Anders als die Werte kommt das immer vollstaendig und nicht als
 * Unterschied: es sind eine Handvoll Zahlen je Anlage.
 */
let antriebe = [];

/**
 * Was die Anlage ueber ihren Bus sagt. `null`, solange nichts gemeldet wurde.
 *
 * Das ist **nicht** dasselbe wie der Verbindungszustand dieses Browsers. Zwei
 * verschiedene Stoerungen, zwei verschiedene Anzeigen:
 *
 * - Browser erreicht den Server nicht → die Seite weiss gar nichts mehr.
 * - Server erreicht die Klemmen nicht → die Seite weiss genau, was los ist,
 *   und kann es sagen.
 */
let bus = null;

const horcher = new Set();

/**
 * Wer erfahren will, dass die Anlage einen Befehl abgelehnt hat.
 *
 * Ein eigener Satz Horcher und nicht [`beobachten`]: eine Ablehnung ist ein
 * **Ereignis** und kein Zustand. Sie geschieht einmal und gehoert einmal in den
 * Meldungsstapel — die Zustandshorcher laufen dagegen bei jedem Zeichenlauf und
 * wuerden dieselbe Ablehnung wieder und wieder melden.
 */
const ablehnungshorcher = new Set();

/**
 * Wer eine neue Sicht auf die Zeitplaene sehen will.
 *
 * Wie die Ablehnung ein **Ereignis** und kein Zustand: der Taktgeber legt eine
 * neue Sicht hin, wenn sich etwas geaendert hat, und sie geht einmal an die
 * Horcher. Kein Polling — `docs/oberflaeche.md`.
 */
const zeitplanhorcher = new Set();

/**
 * Wer die Meldungen der Zeitplaene sehen will.
 *
 * Getrennt von der Sicht: die Sicht ist ein Zustand und wird gezeichnet, die
 * Meldung ist ein Ereignis und gehoert einmal in den Meldungsstapel.
 */
const zeitplanmeldungshorcher = new Set();

let steckdose = null;
let offen = false;
let wartezeit = ERSTE_WARTEZEIT;
let nachlauf = null;
let unlesbaresGemeldet = false;

/**
 * Meldet sich bei jeder Aenderung von Werten oder Verbindungszustand.
 * Liefert eine Funktion zum Abmelden.
 */
export function beobachten(rueckruf) {
  horcher.add(rueckruf);
  return () => horcher.delete(rueckruf);
}

/**
 * Meldet sich, wenn die Anlage einen Befehl abgelehnt hat.
 *
 * Der Rueckruf bekommt `{ grund, datenpunkt, uebersprungen }`. Liefert eine
 * Funktion zum Abmelden.
 */
export function ablehnungBeobachten(rueckruf) {
  ablehnungshorcher.add(rueckruf);
  return () => ablehnungshorcher.delete(rueckruf);
}

/**
 * Meldet sich, wenn der Server eine neue Sicht auf die Zeitplaene schickt.
 *
 * Der Rueckruf bekommt `{ heute, zeitplaene }`. Liefert eine Funktion zum
 * Abmelden.
 */
export function zeitplaeneBeobachten(rueckruf) {
  zeitplanhorcher.add(rueckruf);
  return () => zeitplanhorcher.delete(rueckruf);
}

/**
 * Meldet sich, wenn ein Zeitplan etwas getan hat.
 *
 * Der Rueckruf bekommt den fertigen Satz. **Alle** Browser bekommen ihn: wer am
 * Panel steht, hat unter Umstaenden ein anderes Geraet in der Hand — und ein
 * Rollladen, der von selbst faehrt, ist ohne diese Zeile eine Stoerung.
 */
export function zeitplanmeldungBeobachten(rueckruf) {
  zeitplanmeldungshorcher.add(rueckruf);
  return () => zeitplanmeldungshorcher.delete(rueckruf);
}

/**
 * Sagt allen Horchern Bescheid — und laesst sich von keinem aufhalten.
 *
 * Jeder Rueckruf steht fuer sich: wirft einer beim Zeichnen, bekommen die
 * uebrigen ihre Nachricht trotzdem. Sonst haette ein Fehler in einer einzigen
 * Kachel zur Folge, dass die ganze Seite auf altem Stand stehen bleibt — und
 * zwar ohne dass man es ihr ansieht.
 */
function benachrichtigen() {
  for (const rueckruf of horcher) {
    try {
      rueckruf();
    } catch (fehler) {
      console.error("Fehler beim Zeichnen nach einer Zustandsänderung:", fehler);
    }
  }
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

/**
 * Der Stand eines Antriebs, ueber den Schluessel am Geraet (`antrieb`).
 *
 * # Warum ein Name und keine Nummer
 *
 * Der Schluessel ist der Auf-Datenpunkt des Antriebs. Er gehoert dem Geraet
 * und ueberlebt jede Umkonfiguration, die ihn nicht selbst aendert.
 *
 * Der Listenplatz taete das nicht: er verschiebt sich, sobald ein Antrieb
 * dazukommt, der davor einsortiert. **Und diese Seite erfaehrt davon nichts** —
 * Konfigurationsaenderungen kommen nicht ueber den WebSocket, und im Kiosk
 * steht sie tagelang offen. Sie laese dann den Stand eines anderen Antriebs,
 * ohne dass es ihr jemand ansieht: der Ausgang ist an, der abgelesene Zaehler
 * steht still.
 */
export function antriebsstand(schluessel) {
  if (typeof schluessel !== "string") return null;
  return antriebe.find((stand) => stand.antrieb === schluessel) || null;
}

export function verbunden() {
  return offen;
}

/**
 * Der zuletzt gemeldete Buszustand, oder `null`.
 *
 * Ist die Verbindung zum Server fort, ist auch diese Auskunft veraltet — dann
 * gilt sie nicht mehr, und die Oberflaeche zeigt sie nicht an.
 */
export function buszustand() {
  return offen ? bus : null;
}

function uebernehmen(nachricht) {
  // Der Buszustand faehrt sowohl im Vollbild als auch in einer eigenen
  // Nachricht mit: beim Verbinden muss er sofort dastehen, spaeter aendert er
  // sich unabhaengig von den Werten.
  if (nachricht.bus) {
    bus = nachricht.bus;
  }

  if (nachricht.art === "bus") {
    offen = true;
    benachrichtigen();
    return;
  }

  // Eine abgelehnte Bedienung. Sie geht nicht in den Zustand, sondern einmal
  // an die Horcher — der Meldungsstapel haelt sie danach selbst fest.
  if (nachricht.art === "ablehnung") {
    offen = true;
    for (const rueckruf of ablehnungshorcher) {
      try {
        rueckruf({
          grund: nachricht.grund,
          datenpunkt: nachricht.datenpunkt,
          uebersprungen: nachricht.uebersprungen || 0,
        });
      } catch (fehler) {
        console.error("Fehler beim Melden einer Ablehnung:", fehler);
      }
    }
    benachrichtigen();
    return;
  }

  // Was ein Zeitplan getan hat. Einmal in den Meldungsstapel, wie eine
  // Ablehnung.
  if (nachricht.art === "zeitplan") {
    offen = true;
    for (const rueckruf of zeitplanmeldungshorcher) {
      try {
        rueckruf(nachricht.meldung);
      } catch (fehler) {
        console.error("Fehler beim Melden eines Zeitplans:", fehler);
      }
    }
    benachrichtigen();
    return;
  }

  // Die Zeitplaene: eine eigene Nachricht, weil sie sich unabhaengig von den
  // Werten aendern — eine Ausloesung geht vorbei, jemand setzt einen aus.
  if (nachricht.art === "zeitplaene") {
    offen = true;
    for (const rueckruf of zeitplanhorcher) {
      try {
        rueckruf(nachricht.sicht);
      } catch (fehler) {
        console.error("Fehler beim Zeichnen der Zeitpläne:", fehler);
      }
    }
    benachrichtigen();
    return;
  }

  if (nachricht.art === "vollbild") {
    werte.clear();
    // Ein Vollbild kann nur ueber eine offene Leitung kommen. Es gilt deshalb
    // als Beweis, dass die Verbindung steht — unabhaengig davon, ob das
    // "open"-Ereignis vorher durchgekommen ist. Bliebe der Zustand hier auf
    // "getrennt" stehen, zeigte die Seite das Trennungsband, waehrend sie
    // gerade frische Werte auspackt.
    offen = true;
  } else if (nachricht.art !== "aenderung") {
    // Eine Nachrichtenart, die dieser Stand nicht kennt, ist kein Fehler: der
    // Server darf neue dazunehmen, ohne alte Browser abzuhaengen.
    return;
  }

  if (Array.isArray(nachricht.antriebe)) {
    antriebe = nachricht.antriebe;
  }

  for (const [name, gemeldet] of Object.entries(nachricht.werte || {})) {
    if (gemeldet === null) {
      werte.delete(name);
    } else {
      werte.set(name, gemeldet);
    }
  }
  benachrichtigen();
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
    unlesbaresGemeldet = false;
    benachrichtigen();
  });

  // Eine einzelne kaputte Nachricht darf den Empfaenger nicht lahmlegen.
  //
  // Faellt er stumm aus, zeigt das Panel die zuletzt empfangenen Werte weiter
  // — eingefroren, aber aussehend wie echte, und ohne Band, weil die Leitung
  // ja steht. Das ist der gefaehrlichere Ausgang. Deshalb: verwerfen, melden,
  // weiterhoeren.
  steckdose.addEventListener("message", (ereignis) => {
    try {
      uebernehmen(JSON.parse(ereignis.data));
    } catch (fehler) {
      console.error("Unlesbare Nachricht von der Anlage verworfen:", fehler);
      // Nur die erste je Verbindung in die Oberflaeche: ein dauerhaft
      // kaputter Strom wuerde sonst den Meldungsstapel leerdruecken und
      // gerade die Meldungen verdraengen, die den Grund nennen koennten.
      if (!unlesbaresGemeldet) {
        unlesbaresGemeldet = true;
        melden(
          "Eine Nachricht der Anlage war unlesbar und wurde verworfen. " +
            "Die Verbindung läuft weiter; einzelne Werte können veraltet sein.",
          "fehler"
        );
      }
    }
  });

  // "close" kommt auch nach "error"; ein Ort fuer den Wiederaufbau genuegt.
  steckdose.addEventListener("close", () => {
    steckdose = null;
    offen = false;
    benachrichtigen();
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
