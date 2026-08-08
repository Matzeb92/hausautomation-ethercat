/**
 * Die Bedienseite: Raeume als Zeilen, darin die Geraete des Raums.
 *
 * Phase 1 kennt Licht und Sensor. Die Kachelzeile ist ein Raster — eine
 * Rollladenkachel ist dort spaeter ein weiteres Kind, keine Umstellung.
 * Zentralbefehle ("Alle Lichter") gehoeren zu Phase 3 und stehen bewusst noch
 * nicht hier.
 */

import * as api from "./api.js";
import * as befehle from "./befehle.js";
import { melden } from "./meldung.js";
import { verbunden, wert } from "./verbindung.js";
import {
  fahrziele,
  fahrzustandAbleiten,
  fahrzustandstext,
  schaltziel,
  zustandAbleiten,
  zustandstext,
  ZUSTAND,
} from "./zustand.js";

/** Die drei Tasten einer Antriebskachel, in der Reihenfolge der Anzeige. */
const FAHRTASTEN = [
  { fahrt: "auf", beschriftung: "Auf", zeichen: "▲" },
  { fahrt: "halt", beschriftung: "Stop", zeichen: "■" },
  { fahrt: "ab", beschriftung: "Ab", zeichen: "▼" },
];

/** Geraete-Nummer auf die Teile ihrer Kachel. */
const kacheln = new Map();

let raeume = [];
let geraete = [];

/** Der Datenpunkt, der den Zustand des Geraets traegt. */
function hauptdatenpunkt(geraet) {
  const punkte = geraet.datenpunkte || {};
  return punkte.schalten || punkte.messwert || Object.values(punkte)[0] || null;
}

function lageVon(geraet) {
  const datenpunkt = hauptdatenpunkt(geraet);
  return {
    datenpunkt,
    wert: datenpunkt ? wert(datenpunkt) : null,
    verfuegbar: geraet.verfuegbar,
    befehl: datenpunkt ? befehle.offenerBefehl(datenpunkt) : null,
    jetzt: Date.now(),
  };
}

export async function laden() {
  const [antwortRaeume, antwortGeraete] = await Promise.all([api.raeume(), api.geraete()]);
  raeume = antwortRaeume.raeume;
  geraete = antwortGeraete.geraete;
  bauen();
}

function bauen() {
  const behaelter = document.getElementById("raeume");
  const leer = document.getElementById("bedienung-leer");
  behaelter.replaceChildren();
  kacheln.clear();

  leer.hidden = geraete.length > 0;

  const nachRaum = new Map();
  for (const geraet of geraete) {
    const schluessel = geraet.raum === null || geraet.raum === undefined ? "" : geraet.raum;
    if (!nachRaum.has(schluessel)) nachRaum.set(schluessel, []);
    nachRaum.get(schluessel).push(geraet);
  }

  const sortiert = [...raeume].sort((a, b) => a.reihenfolge - b.reihenfolge);
  for (const raum of sortiert) {
    const eigene = nachRaum.get(raum.id);
    // Ein Raum ohne Geraete ist auf der Bedienseite nichts zum Bedienen.
    if (eigene && eigene.length > 0) {
      behaelter.append(raumzeile(raum.name, eigene));
    }
  }

  const ohneRaum = nachRaum.get("");
  if (ohneRaum && ohneRaum.length > 0) {
    behaelter.append(raumzeile("Ohne Raum", ohneRaum));
  }

  zeichnen();
}

function raumzeile(name, eigene) {
  const zeile = document.createElement("section");
  zeile.className = "raumzeile";

  const titel = document.createElement("h2");
  titel.className = "raumname";
  titel.textContent = name;

  const raster = document.createElement("div");
  raster.className = "geraete";
  for (const geraet of [...eigene].sort(vergleichen)) {
    raster.append(kachel(geraet));
  }

  zeile.append(titel, raster);
  return zeile;
}

function vergleichen(a, b) {
  return a.reihenfolge - b.reihenfolge || a.name.localeCompare(b.name, "de");
}

function kachel(geraet) {
  if (geraet.fahrbar === true) return fahrkachel(geraet);

  const schaltbar = geraet.schaltbar === true;
  const element = document.createElement(schaltbar ? "button" : "div");
  element.className = "kachel";
  element.dataset.schaltbar = schaltbar ? "ja" : "nein";
  if (schaltbar) element.type = "button";

  const sinnbild = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  sinnbild.setAttribute("class", "sinnbild");
  sinnbild.setAttribute("viewBox", "0 0 24 24");
  sinnbild.setAttribute("aria-hidden", "true");
  const zeichen = document.createElementNS("http://www.w3.org/2000/svg", "use");
  sinnbild.append(zeichen);

  const text = document.createElement("span");
  text.className = "kachel-text";
  const name = document.createElement("span");
  name.className = "kachel-name";
  name.textContent = geraet.name;
  // Ein zu langer Name wird abgeschnitten statt umgebrochen. Damit er dabei
  // nicht verloren geht, steht er hier noch einmal ganz.
  name.title = geraet.name;
  const zustand = document.createElement("span");
  zustand.className = "kachel-zustand";
  text.append(name, zustand);

  element.append(sinnbild, text);

  if (schaltbar) {
    element.addEventListener("click", () => schalten(geraet));
  }

  kacheln.set(geraet.id, { element, zeichen, zustand, geraet });
  return element;
}

/**
 * Die Kachel eines Antriebs: drei Tasten statt einer Flaeche.
 *
 * # Warum die ganze Kachel keine Taste ist
 *
 * Bei einem Licht gibt es genau eine sinnvolle Handlung — umschalten. Bei einem
 * Antrieb sind es drei, und keine davon ist die naheliegende. Waere die Flaeche
 * eine Taste, muesste sie raten, was gemeint war.
 *
 * Bewusst ohne Schieber, ohne Positionsanzeige und ohne Gedruecktahlten: die
 * kommen mit Phase 2b und 2c. Was hier steht, ist das Noetigste, um einen
 * Antrieb ueberhaupt vom Panel aus zu bewegen — und damit die Verriegelung an
 * echter Hardware zu pruefen.
 */
function fahrkachel(geraet) {
  const element = document.createElement("div");
  element.className = "kachel kachel-antrieb";
  element.dataset.schaltbar = "nein";

  const sinnbild = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  sinnbild.setAttribute("class", "sinnbild");
  sinnbild.setAttribute("viewBox", "0 0 24 24");
  sinnbild.setAttribute("aria-hidden", "true");
  const zeichen = document.createElementNS("http://www.w3.org/2000/svg", "use");
  zeichen.setAttribute("href", "#sinnbild-rollladen");
  sinnbild.append(zeichen);

  const text = document.createElement("span");
  text.className = "kachel-text";
  const name = document.createElement("span");
  name.className = "kachel-name";
  name.textContent = geraet.name;
  // Ein zu langer Name wird abgeschnitten statt umgebrochen. Damit er dabei
  // nicht verloren geht, steht er hier noch einmal ganz.
  name.title = geraet.name;
  const zustand = document.createElement("span");
  zustand.className = "kachel-zustand";
  text.append(name, zustand);

  const tasten = document.createElement("div");
  tasten.className = "fahrtasten";
  for (const { fahrt, beschriftung, zeichen: symbol } of FAHRTASTEN) {
    const taste = document.createElement("button");
    taste.type = "button";
    taste.className = "fahrtaste";
    taste.dataset.fahrt = fahrt;
    taste.textContent = symbol;
    // Das Symbol allein ist fuer die Sprachausgabe nichts.
    taste.setAttribute("aria-label", `${geraet.name}: ${beschriftung}`);
    taste.title = beschriftung;
    taste.addEventListener("click", () => fahren(geraet, fahrt));
    tasten.append(taste);
  }

  element.append(sinnbild, text, tasten);
  kacheln.set(geraet.id, { element, zeichen, zustand, geraet, antrieb: true });
  return element;
}

function sinnbildname(geraet, zustand) {
  if (geraet.art === "sensor") return "#sinnbild-melder";
  return zustand === ZUSTAND.an ? "#sinnbild-lampe-voll" : "#sinnbild-lampe-umriss";
}

/** Die Lage eines Antriebs — beide Ausgaenge, beide offenen Befehle. */
function fahrlageVon(geraet) {
  const punkte = geraet.datenpunkte || {};
  return {
    auf: punkte.auf ? wert(punkte.auf) : null,
    ab: punkte.ab ? wert(punkte.ab) : null,
    verfuegbar: geraet.verfuegbar,
    befehlAuf: punkte.auf ? befehle.offenerBefehl(punkte.auf) : null,
    befehlAb: punkte.ab ? befehle.offenerBefehl(punkte.ab) : null,
    jetzt: Date.now(),
  };
}

/** Zeichnet die Zustaende neu. Aufgerufen bei jeder Wert- oder Befehlsaenderung. */
export function zeichnen() {
  for (const teile of kacheln.values()) {
    const zustand = teile.antrieb
      ? fahrzustandAbleiten(fahrlageVon(teile.geraet))
      : zustandAbleiten(lageVon(teile.geraet));
    const text = teile.antrieb
      ? fahrzustandstext(zustand, teile.geraet.verfuegbar)
      : zustandstext(zustand, teile.geraet.verfuegbar);

    teile.element.dataset.zustand = zustand;
    teile.zustand.textContent = text;
    if (!teile.antrieb) {
      teile.zeichen.setAttribute("href", sinnbildname(teile.geraet, zustand));
    }

    // Der Name allein sagt nichts ueber den Zustand — fuer die Sprachausgabe
    // gehoert er dazu.
    teile.element.setAttribute("aria-label", `${teile.geraet.name}: ${text}`);
  }
}

/**
 * Setzt einen Fahrbefehl ab.
 *
 * Der Vermerk geht auf **beide** Ausgaenge: „Auf" heisst `auf` an und `ab` aus,
 * „Stop" heisst beide aus. Damit braucht die Vermerk-Mechanik keinen Sonderfall
 * fuer Fahrbefehle — sie kennt weiterhin nur Datenpunkte mit einem Zielwert,
 * und `abgleichen()` loescht jeden Vermerk, sobald die Anlage ihn meldet.
 */
async function fahren(geraet, fahrt) {
  if (!verbunden()) return;

  const punkte = geraet.datenpunkte || {};
  if (!punkte.auf || !punkte.ab) {
    melden(`${geraet.name} fehlt eine Fahrtrichtung.`, "fehler");
    return;
  }

  const ziele = fahrziele(fahrt);
  befehle.vermerken(punkte.auf, ziele.auf);
  befehle.vermerken(punkte.ab, ziele.ab);

  try {
    await api.geraetFahren(geraet.id, fahrt);
  } catch (fehler) {
    // Abgelehnt heisst: nichts ist unterwegs. Beide Vermerke fallen weg, sonst
    // behauptet die Kachel eine Bewegung, die nie begonnen hat.
    befehle.verwerfen(punkte.auf);
    befehle.verwerfen(punkte.ab);
    melden(`${geraet.name}: ${fehler.message}`, "fehler");
  }
}

async function schalten(geraet) {
  if (!verbunden()) return;

  const datenpunkt = hauptdatenpunkt(geraet);
  if (!datenpunkt) {
    melden(`${geraet.name} hat keinen Datenpunkt.`, "fehler");
    return;
  }

  const ziel = schaltziel(wert(datenpunkt));
  befehle.vermerken(datenpunkt, ziel);

  try {
    await api.geraetSchalten(geraet.id, ziel);
  } catch (fehler) {
    // Abgelehnt heisst: nichts ist unterwegs. Der Wartezustand waere eine
    // Behauptung ueber die Anlage, die nicht stimmt.
    befehle.verwerfen(datenpunkt);
    melden(`${geraet.name}: ${fehler.message}`, "fehler");
  }
}
