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
import { schaltziel, zustandAbleiten, zustandstext, ZUSTAND } from "./zustand.js";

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

function sinnbildname(geraet, zustand) {
  if (geraet.art === "sensor") return "#sinnbild-melder";
  return zustand === ZUSTAND.an ? "#sinnbild-lampe-voll" : "#sinnbild-lampe-umriss";
}

/** Zeichnet die Zustaende neu. Aufgerufen bei jeder Wert- oder Befehlsaenderung. */
export function zeichnen() {
  for (const teile of kacheln.values()) {
    const lage = lageVon(teile.geraet);
    const zustand = zustandAbleiten(lage);

    teile.element.dataset.zustand = zustand;
    teile.zustand.textContent = zustandstext(zustand, teile.geraet.verfuegbar);
    teile.zeichen.setAttribute("href", sinnbildname(teile.geraet, zustand));

    // Der Name allein sagt nichts ueber den Zustand — fuer die Sprachausgabe
    // gehoert er dazu.
    teile.element.setAttribute(
      "aria-label",
      `${teile.geraet.name}: ${zustandstext(zustand, teile.geraet.verfuegbar)}`
    );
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
