/**
 * Der Zugriffsschutz in der Oberflaeche.
 *
 * Er haelt den Stand („ist eine PIN gesetzt, ist diese Sitzung offen") und
 * fuehrt die Zifferntastatur. Entschieden wird nichts davon hier: das Backend
 * weist jeden geschuetzten Weg ohne gueltige Sitzung ab, ganz gleich, was diese
 * Seite glaubt. Was hier steht, ist die Bedienung — kein Schloss, sondern der
 * Griff daran.
 *
 * # Warum eine eigene Tastatur und kein Zahlenfeld
 *
 * Am Kiosk gibt es keine Tastatur, und die Bildschirmtastatur des Systems ist
 * im Vollbild nicht verlaesslich da. Eine eigene Tastatur ist ausserdem die
 * einzige, deren Tastengroesse zu `docs/gestaltung.md` passt.
 */

import * as api from "./api.js";
import { melden } from "./meldung.js";

/** Kuerzeste und laengste PIN — dieselben Grenzen wie im Backend. */
const MINDESTLAENGE = 4;
const HOECHSTLAENGE = 8;

/**
 * Was das Backend ueber den Zugang sagt.
 *
 * Die Vorgaben gelten nur, bis [`laden`] das erste Mal geantwortet hat: eine
 * Anlage ohne PIN ist der Normalfall, und wer die Seite oeffnet, soll nicht
 * einen Wimpernschlag lang vor einem Schloss stehen, das es nicht gibt.
 */
let stand = { geschuetzt: false, offen: true, frist_sekunden: 600 };

export async function laden() {
  stand = await api.zugang();
  return stand;
}

/** Ob vor der Konfiguration eine PIN steht. */
export function geschuetzt() {
  return Boolean(stand.geschuetzt);
}

/** Ob die Konfiguration gerade betreten werden darf. */
export function offen() {
  return !stand.geschuetzt || Boolean(stand.offen);
}

/** Die Frist ohne Bedienung, in Millisekunden. */
export function frist() {
  return (stand.frist_sekunden || 600) * 1000;
}

/** Vermerkt, dass die Sitzung nicht mehr gilt — ohne das Backend zu fragen. */
export function verfallen() {
  stand.offen = false;
}

/**
 * Sorgt dafuer, dass die Konfiguration offen ist, und fragt notfalls die PIN.
 *
 * Gibt zurueck, ob es geklappt hat. Ein Abbruch ist kein Fehler und wird nicht
 * gemeldet: wer die Tastatur wegdrueckt, wollte nicht hinein.
 */
export async function sicherstellen() {
  if (offen()) return true;

  const pin = await pinAbfragen({
    titel: "PIN eingeben",
    hinweis: "Die Konfiguration ist geschützt.",
    pruefen: async (eingabe) => {
      await api.anmelden(eingabe);
      stand.offen = true;
    },
  });
  return pin !== null;
}

/**
 * Meldet ab und schliesst damit sofort — ohne auf die Frist zu warten.
 *
 * Fehler bleiben hier liegen: die Sitzung laeuft ohnehin ab, und ein Panel,
 * das beim Verlassen der Konfiguration eine Meldung wirft, verwirrt mehr als
 * es hilft.
 */
export async function sperren() {
  if (!stand.geschuetzt) return;
  stand.offen = false;
  try {
    await api.abmelden();
  } catch (fehler) {
    // Absichtlich still, siehe oben.
  }
}

/**
 * Vergibt die erste PIN oder wechselt eine bestehende.
 *
 * Die neue wird **zweimal** verlangt. Eine vertippte PIN faellt sonst erst auf,
 * wenn niemand mehr hineinkommt — und dann hilft nur noch der Startparameter
 * am Geraet.
 */
export async function pinVergeben() {
  let alte = null;
  if (stand.geschuetzt) {
    alte = await pinAbfragen({
      titel: "PIN ändern",
      hinweis: "Zuerst die bisherige PIN.",
    });
    if (alte === null) return false;
  }

  const neue = await pinAbfragen({
    titel: stand.geschuetzt ? "Neue PIN" : "PIN vergeben",
    hinweis: `${MINDESTLAENGE} bis ${HOECHSTLAENGE} Ziffern.`,
  });
  if (neue === null) return false;

  const wiederholung = await pinAbfragen({
    titel: "Zur Bestätigung",
    hinweis: "Dieselbe PIN noch einmal.",
    pruefen: async (eingabe) => {
      if (eingabe !== neue) throw new Error("Die beiden Eingaben sind verschieden.");
      await api.pinSetzen(neue, alte);
    },
  });
  if (wiederholung === null) return false;

  stand.geschuetzt = true;
  stand.offen = true;
  melden("Die Konfiguration ist jetzt mit einer PIN geschützt.");
  return true;
}

/** Schaltet den Zugriffsschutz ab. Verlangt die geltende PIN. */
export async function pinAbschalten() {
  const pin = await pinAbfragen({
    titel: "Zugriffsschutz abschalten",
    hinweis: "Danach ist die Konfiguration wieder frei.",
    pruefen: (eingabe) => api.pinEntfernen(eingabe),
  });
  if (pin === null) return false;

  stand.geschuetzt = false;
  stand.offen = true;
  melden("Der Zugriffsschutz ist abgeschaltet.");
  return true;
}

// ----- Die Zifferntastatur ---------------------------------------------------

/**
 * Fragt eine PIN ab und gibt sie zurueck — oder `null`, wenn abgebrochen wurde.
 *
 * `pruefen` ist die Stelle, an der der Aufrufer die Eingabe pruefen laesst
 * (meist beim Backend). Wirft sie, bleibt die Tastatur **stehen** und zeigt den
 * Grund: eine falsche PIN schickt niemanden auf einen neuen Weg, sie ist der
 * Normalfall am Touch-Panel.
 */
function pinAbfragen({ titel, hinweis, pruefen }) {
  const dialog = document.getElementById("pin");
  const anzeige = document.getElementById("pin-anzeige");
  const meldung = document.getElementById("pin-hinweis");
  const uebernehmen = document.getElementById("pin-uebernehmen");
  const abbrechen = document.getElementById("pin-abbrechen");
  const loeschen = document.getElementById("pin-loeschen");
  const tasten = [...dialog.querySelectorAll("[data-ziffer]")];

  document.getElementById("pin-titel").textContent = titel;
  meldung.textContent = hinweis || "";
  meldung.dataset.art = "hinweis";

  let eingabe = "";

  const zeichnen = () => {
    // Punkte statt Ziffern: ueber dem Panel steht oft jemand.
    anzeige.textContent = "•".repeat(eingabe.length);
    anzeige.dataset.leer = String(eingabe.length === 0);
    uebernehmen.disabled = eingabe.length < MINDESTLAENGE;
    loeschen.disabled = eingabe.length === 0;
  };

  return new Promise((erfuellen) => {
    const aufraeumen = () => {
      for (const taste of tasten) taste.removeEventListener("click", ziffern);
      loeschen.removeEventListener("click", weg);
      uebernehmen.removeEventListener("click", fertig);
      abbrechen.removeEventListener("click", nein);
      dialog.removeEventListener("cancel", nein);
      dialog.close();
    };

    const ziffern = (ereignis) => {
      if (eingabe.length >= HOECHSTLAENGE) return;
      eingabe += ereignis.currentTarget.dataset.ziffer;
      meldung.dataset.art = "hinweis";
      zeichnen();
    };

    const weg = () => {
      eingabe = eingabe.slice(0, -1);
      zeichnen();
    };

    const fertig = async () => {
      if (eingabe.length < MINDESTLAENGE) return;
      if (pruefen) {
        uebernehmen.disabled = true;
        try {
          await pruefen(eingabe);
        } catch (fehler) {
          meldung.textContent = fehler.message;
          meldung.dataset.art = "fehler";
          eingabe = "";
          zeichnen();
          return;
        }
      }
      const ergebnis = eingabe;
      aufraeumen();
      erfuellen(ergebnis);
    };

    const nein = () => {
      aufraeumen();
      erfuellen(null);
    };

    for (const taste of tasten) taste.addEventListener("click", ziffern);
    loeschen.addEventListener("click", weg);
    uebernehmen.addEventListener("click", fertig);
    abbrechen.addEventListener("click", nein);
    dialog.addEventListener("cancel", nein);

    zeichnen();
    dialog.showModal();
  });
}
