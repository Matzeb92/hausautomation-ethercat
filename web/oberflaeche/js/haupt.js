/**
 * Verdrahtung: Ansichten, Thema, Verbindungsanzeige.
 *
 * Zwei Ansichten auf einer Seite, umgeschaltet ueber den Anker. Kein Router,
 * keine Bibliothek — bei zwei Ansichten waere beides mehr Aufwand als Nutzen.
 */

import * as bedienung from "./bedienung.js";
import * as befehle from "./befehle.js";
import * as konfiguration from "./konfiguration.js";
import { melden, meldungLoeschen } from "./meldung.js";
import * as thema from "./thema.js";
import { beobachten, starten, verbunden } from "./verbindung.js";

const ANSICHTEN = ["bedienung", "konfiguration"];

let aktiv = "bedienung";
let konfigurationGeladen = false;

function ansichtZeigen(name) {
  aktiv = ANSICHTEN.includes(name) ? name : "bedienung";

  for (const ansicht of ANSICHTEN) {
    document.getElementById(`ansicht-${ansicht}`).hidden = ansicht !== aktiv;
  }

  const knopf = document.getElementById("knopf-ansicht");
  const inKonfiguration = aktiv === "konfiguration";
  knopf.setAttribute("aria-pressed", String(inKonfiguration));
  knopf.setAttribute(
    "aria-label",
    inKonfiguration ? "Zurück zur Bedienung" : "Konfiguration"
  );

  if (inKonfiguration && !konfigurationGeladen) {
    konfigurationGeladen = true;
    konfiguration.laden().catch((fehler) => {
      konfigurationGeladen = false;
      melden(`Konfiguration nicht ladbar: ${fehler.message}`, "fehler");
    });
  }
}

function themaKnopfSetzen() {
  const knopf = document.getElementById("knopf-thema");
  const dunkel = thema.aktuell() === "dunkel";
  knopf
    .querySelector("use")
    .setAttribute("href", dunkel ? "#sinnbild-mond" : "#sinnbild-sonne");
  knopf.setAttribute("aria-label", dunkel ? "Helles Thema" : "Dunkles Thema");
}

/**
 * Solange der erste Verbindungsversuch laeuft, ist "keine Verbindung" noch
 * keine Aussage, sondern nur der Anfangszustand. Erst danach ist das Band eine
 * Meldung.
 */
const ANLAUFFRIST = 1500;
let imAnlauf = true;

/**
 * Zeigt an, ob die Werte noch aktuell sind.
 *
 * Ohne diese Anzeige zeigte die Seite nach einem Abriss eingefrorene Werte, die
 * aussehen wie echte — der gefaehrlichere Fehler, weil man ihn nicht bemerkt.
 */
function verbindungAnzeigen() {
  const offen = verbunden();
  if (offen) imAnlauf = false;

  document.body.dataset.verbindung = offen ? "offen" : "getrennt";
  document.getElementById("verbindungsband").hidden = offen || imAnlauf;
}

function zeichnen() {
  verbindungAnzeigen();
  bedienung.zeichnen();
  konfiguration.zeichnen();
}

function aufsetzen() {
  document.getElementById("knopf-ansicht").addEventListener("click", () => {
    location.hash = aktiv === "konfiguration" ? "#bedienung" : "#konfiguration";
  });

  document.getElementById("meldung").addEventListener("click", meldungLoeschen);

  document.getElementById("knopf-thema").addEventListener("click", () => {
    thema.umschalten();
    themaKnopfSetzen();
  });

  for (const knopf of document.querySelectorAll("[data-ansicht]")) {
    knopf.addEventListener("click", () => {
      location.hash = `#${knopf.dataset.ansicht}`;
    });
  }

  window.addEventListener("hashchange", () => ansichtZeigen(location.hash.slice(1)));

  // Aenderungen an der Konfiguration wirken sich auf die Bedienseite aus:
  // ein neues Geraet, ein umbenannter Raum, ein geloester Kanal.
  konfiguration.aufsetzen(() => {
    bedienung.laden().catch((fehler) => melden(fehler.message, "fehler"));
  });

  beobachten(zeichnen);
  befehle.beobachten(zeichnen);

  themaKnopfSetzen();
  ansichtZeigen(location.hash.slice(1));
  verbindungAnzeigen();

  starten();
  setTimeout(() => {
    imAnlauf = false;
    verbindungAnzeigen();
  }, ANLAUFFRIST);

  bedienung.laden().catch((fehler) => melden(`Geräte nicht ladbar: ${fehler.message}`, "fehler"));
}

aufsetzen();
