/**
 * Die Bedienseite, von weit nach eng: Szenen, Zentralbefehle, Gruppen, Raeume.
 *
 * Die Kachelzeile ist ein Raster — jede neue Geraeteart ist dort ein weiteres
 * Kind, keine Umstellung.
 *
 * Die vier Zeilen oben unterscheiden sich in dem, was sie bedienen, und darin,
 * wie: eine **Szene** stellt einen benannten Zustand her und ist deshalb ein
 * Knopf. Ein **Zentralbefehl** gilt dem ganzen Haus und verlangt eine
 * Ziehgeste. Eine **Gruppe** ist der Ausschnitt, den der Nutzer gewaehlt hat.
 */

import * as api from "./api.js";
import * as befehle from "./befehle.js";
import { melden } from "./meldung.js";
import { antriebsstand, verbunden, wert } from "./verbindung.js";
import { haltbar } from "./halten.js";
import * as kalibrierung from "./kalibrierung.js";
import * as zeittexte from "./zeitplan.js";
import {
  fahrziele,
  fahrzustandAbleiten,
  fahrzustandstext,
  FEINSCHRITT,
  fuellhoehe,
  griffweg,
  positionstext,
  schaltziel,
  stellprozent,
  stellwerttext,
  stellzustandAbleiten,
  STELLSCHRITT,
  TAUSENDSTEL,
  anzeigewert,
  messwerttext,
  zustandAbleiten,
  ziehbarkeit,
  ziehrichtung,
  zeitpunkttext,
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

/** Gruppen-Nummer auf die Teile ihrer Kachel. */
const gruppenkacheln = new Map();

let raeume = [];
let geraete = [];
/** Unix-Sekunden des Prozessstarts, aus `GET /api/geraete`. */
let gestartetAm = null;
let gruppen = [];
let szenen = [];
let zeitplaene = [];
/** Der heutige Kalendertag der **Anlage** — er kommt mit der Zeitplansicht. */
let zeitplanheute = null;

/** Der Datenpunkt, der den Zustand des Geraets traegt. */
function hauptdatenpunkt(geraet) {
  const punkte = geraet.datenpunkte || {};
  return (
    punkte.schalten ||
    punkte.stellwert ||
    punkte.messwert ||
    punkte.messgroesse ||
    Object.values(punkte)[0] ||
    null
  );
}

/**
 * Ob dieses Gerät nur anzeigt — ein Temperaturfühler, ein Meßwertgeber.
 *
 * Festgemacht an **Eigenschaften** und nicht an der Art: was weder schaltbar
 * noch fahrbar noch stellbar ist und an einem Analogeingang hängt, meldet.
 * Sonst kostet jeder neue Fühler eine Änderung an dieser Stelle.
 */
function nurAnzeige(geraet) {
  return (
    geraet.analog?.richtung === "eingang" &&
    geraet.schaltbar !== true &&
    geraet.fahrbar !== true &&
    geraet.stellbar !== true
  );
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
  const [antwortRaeume, antwortGeraete, antwortGruppen, antwortSzenen, antwortZeitplaene] =
    await Promise.all([api.raeume(), api.geraete(), api.gruppen(), api.szenen(), api.zeitplaene()]);
  raeume = antwortRaeume.raeume;
  geraete = antwortGeraete.geraete;
  // Seit wann die Steuerung läuft. Nur für einen einzigen Satz gebraucht —
  // „seit dem Neustart um 03:12" —, und der macht aus einer Meldung, die nach
  // Fehler aussieht, eine, die nach Stromausfall aussieht.
  gestartetAm = antwortGeraete.gestartet_am ?? null;
  gruppen = antwortGruppen.gruppen;
  szenen = antwortSzenen.szenen;
  zeitplaeneUebernehmen(antwortZeitplaene);
  bauen();
}

function bauen() {
  const behaelter = document.getElementById("raeume");
  const leer = document.getElementById("bedienung-leer");
  behaelter.replaceChildren();
  kacheln.clear();
  szenenBauen();
  zentralBauen();
  gruppenBauen();
  zeitplaeneBauen();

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

// ----- Szenen ----------------------------------------------------------------

/**
 * Die Szenenzeile, ganz oben.
 *
 * # Warum hier ein Knopf steht und beim Zentralbefehl nicht
 *
 * Weil eine Szene benannt und bestimmt ist. „Fernsehen" macht, was in ihm
 * steht, und rührt den Rest nicht an; „Alle Rollladen ab" gilt dem ganzen Haus.
 * Die Ziehgeste ist der Schutz gegen die große, versehentliche Handlung — eine
 * Szene ist keine.
 *
 * Eine Szene **ohne Ziele** steht nicht da: der Knopf täte nichts.
 */
function szenenBauen() {
  const zeile = document.getElementById("szenenzeile");
  const raster = document.getElementById("szenen");
  raster.replaceChildren();

  const abrufbare = szenen.filter((szene) => szene.schritte.length > 0);
  zeile.hidden = abrufbare.length === 0;

  for (const szene of abrufbare) {
    const knopf = document.createElement("button");
    knopf.type = "button";
    knopf.className = "kachel kachel-szene";
    knopf.dataset.schaltbar = "ja";

    const sinnbild = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    sinnbild.setAttribute("class", "sinnbild");
    sinnbild.setAttribute("viewBox", "0 0 24 24");
    sinnbild.setAttribute("aria-hidden", "true");
    const zeichen = document.createElementNS("http://www.w3.org/2000/svg", "use");
    zeichen.setAttribute("href", "#sinnbild-szene");
    sinnbild.append(zeichen);

    const text = document.createElement("span");
    text.className = "kachel-text";
    const name = document.createElement("span");
    name.className = "kachel-name";
    name.textContent = szene.name;
    name.title = szene.name;
    const angabe = document.createElement("span");
    angabe.className = "kachel-zustand";
    const anzahl = szene.schritte.length;
    angabe.textContent = anzahl === 1 ? "1 Ziel" : `${anzahl} Ziele`;
    text.append(name, angabe);

    knopf.append(sinnbild, text);
    knopf.addEventListener("click", () => szeneAbrufen(szene));
    raster.append(knopf);
  }
}

/**
 * Ruft eine Szene ab.
 *
 * Die Wartevermerke gehen je Schritt auf die Datenpunkte des Geräts — die
 * Rückmeldung gehört an die Gerätekacheln, wo der Zustand wohnt. Ein Antrieb
 * bekommt **keinen**: eine Fahrt auf eine Position ist kein Schaltvorgang mit
 * einem Zielwert, den die Vermerk-Mechanik abgleichen könnte.
 */
async function szeneAbrufen(szene) {
  if (!verbunden()) return;

  const punkte = [];
  for (const schritt of szene.schritte) {
    if (schritt.art !== "schalten") continue;
    const geraet = geraete.find((eintrag) => eintrag.id === schritt.geraet_id);
    const datenpunkt = geraet ? hauptdatenpunkt(geraet) : null;
    if (!datenpunkt) continue;
    befehle.vermerken(datenpunkt, schritt.wert !== 0);
    punkte.push(datenpunkt);
  }

  try {
    uebersprungene_melden(szene, await api.szeneAbrufen(szene.id));
  } catch (fehler) {
    for (const datenpunkt of punkte) befehle.verwerfen(datenpunkt);
    melden(`${szene.name}: ${fehler.message}`, "fehler");
  }
}

// ----- Zeitplaene ------------------------------------------------------------

/**
 * Die Zeitplaene mit ihrem Schieber „heute aussetzen".
 *
 * # Warum das hier steht und nicht in der Konfiguration
 *
 * Weil es Bedienung ist. „Samstagabend nicht zu Hause, die Rollladen sollen
 * heute nicht zufahren" ist derselbe Handgriff wie das Aussetzen eines Weckers:
 * einmalig, umkehrbar, und am naechsten Tag gilt wieder, was eingerichtet ist.
 * Wer dafuer in die Konfiguration muesste, aenderte am Ende den Zeitplan — und
 * vergaesse, ihn zurueckzustellen.
 *
 * # Warum abgeschaltete Zeitplaene hier nicht stehen
 *
 * Weil „abgeschaltet" und „ausgesetzt" zwei verschiedene Dinge sind und nicht
 * gleich aussehen duerfen. Das eine ist eine Einstellung und gilt, bis jemand
 * sie zuruecknimmt; das andere endet von selbst. Der deutlichste Unterschied,
 * den es gibt, ist ein anderer Ort — die abgeschalteten stehen in der
 * Konfiguration, und hier steht nur ihre Zahl.
 */
function zeitplaeneBauen() {
  const zeile = document.getElementById("zeitplanzeile");
  const tafel = document.getElementById("zeitplaene");
  const fussnote = document.getElementById("zeitplaene-abgeschaltet");
  if (!zeile || !tafel) return;
  tafel.replaceChildren();

  const laufende = zeitplaene.filter((zeitplan) => zeitplan.aktiv);
  const abgeschaltete = zeitplaene.length - laufende.length;
  zeile.hidden = zeitplaene.length === 0;

  for (const zeitplan of laufende) {
    tafel.append(zeitplanzeile(zeitplan));
  }

  fussnote.hidden = abgeschaltete === 0;
  fussnote.textContent =
    abgeschaltete === 1
      ? "1 Zeitplan ist abgeschaltet."
      : `${abgeschaltete} Zeitpläne sind abgeschaltet.`;
}

function zeitplanzeile(zeitplan) {
  const zeile = document.createElement("div");
  zeile.className = "zeitplanposten";
  zeile.dataset.ausgesetzt = zeitplan.ausgesetzt ? "ja" : "nein";

  const text = document.createElement("div");
  text.className = "zeitplantext";

  const name = document.createElement("span");
  name.className = "zeitplanname";
  name.textContent = zeitplan.name;

  const wann = document.createElement("span");
  wann.className = "zeitplanwann";
  // Der konkrete Zeitpunkt, ausgesetzt oder nicht: „ausgesetzt" allein zwingt
  // zum Nachrechnen, ab wann wieder.
  wann.textContent = zeitplan.hindernis
    ? zeitplan.hindernis
    : `${zeittexte.aussetztext(zeitplan, zeitplanheute)}${
        zeitplan.zeit.art === "astro" ? `, ${zeittexte.zeitangabe(zeitplan.zeit)}` : ""
      }`;

  text.append(name, wann);

  // Ein Kippschalter und keine Ziehgeste: das ist keine Fahrt, sondern eine
  // Einstellung, und sie ist folgenlos umkehrbar. „Schieber" heisst in dieser
  // Oberflaeche der Positionsregler — deshalb ein anderes Wort.
  const schalter = document.createElement("label");
  schalter.className = "kippschalter";
  const haken = document.createElement("input");
  haken.type = "checkbox";
  haken.checked = zeitplan.ausgesetzt;
  haken.setAttribute("aria-label", `${zeitplan.name} heute aussetzen`);
  const bahn = document.createElement("span");
  bahn.className = "kippbahn";
  const beschriftung = document.createElement("span");
  beschriftung.className = "kippschrift";
  beschriftung.textContent = "heute aussetzen";
  schalter.append(haken, bahn, beschriftung);

  haken.addEventListener("change", async () => {
    if (!verbunden()) {
      haken.checked = !haken.checked;
      return;
    }
    const gewuenscht = haken.checked;
    haken.disabled = true;
    try {
      zeitplaeneUebernehmen(await api.zeitplanAussetzen(zeitplan.id, gewuenscht));
      zeitplaeneBauen();
    } catch (fehler) {
      // Zurueck auf den Stand, der wirklich gilt: die Anzeige zeigt das Ist.
      haken.checked = !gewuenscht;
      haken.disabled = false;
      melden(`${zeitplan.name}: ${fehler.message}`, "fehler");
    }
  });

  zeile.append(text, schalter);
  return zeile;
}

/** Nimmt eine Zeitplansicht auf — von der API oder ueber den WebSocket. */
export function zeitplaeneUebernehmen(sicht) {
  if (!sicht) return;
  zeitplaene = sicht.zeitplaene ?? [];
  zeitplanheute = sicht.heute ?? null;
}

/**
 * Eine neue Sicht vom Server, ueber denselben WebSocket wie alles andere.
 *
 * Kein Polling: die naechste Ausloesung aendert sich selten, und wenn sie sich
 * aendert, wird sie geschickt.
 */
export function zeitplaeneNeu(sicht) {
  zeitplaeneUebernehmen(sicht);
  zeitplaeneBauen();
}

// ----- Zentralbefehle --------------------------------------------------------

/**
 * Die beiden Zentralbefehle, in der Reihenfolge der Anzeige.
 *
 * `merkmal` ist die Eigenschaft, an der ein Gerät dazugehört — dieselbe, die
 * auch das Backend filtert. Die Oberfläche fragt nie nach `art === "licht"`:
 * eine neue schaltbare Geräteart soll hier nichts kosten.
 */
const ZENTRALBEFEHLE = [
  {
    schluessel: "lichter",
    name: "Alle Lichter",
    sinnbild: "#sinnbild-lampe-voll",
    merkmal: "schaltbar",
    links: { beschriftung: "aus", zeichen: "○" },
    rechts: { beschriftung: "an", zeichen: "●" },
  },
  {
    schluessel: "rollladen",
    name: "Alle Rollladen",
    sinnbild: "#sinnbild-rollladen",
    merkmal: "fahrbar",
    links: { beschriftung: "auf", zeichen: "▲" },
    rechts: { beschriftung: "ab", zeichen: "▼" },
  },
];

/** Zentralbefehl-Schlüssel auf die Teile seiner Kachel. */
const zentralkacheln = new Map();

/** Die Geräte, die zu einem Zentralbefehl gehören. */
function zentralmitglieder(befehl) {
  return geraete.filter((geraet) => geraet[befehl.merkmal] === true);
}

/**
 * Die Zeile mit den Zentralbefehlen, ganz oben.
 *
 * # Warum der Satz abgeleitet wird und nicht gespeichert
 *
 * „Alle Lichter" ist keine Gruppe, die jemand pflegt, sondern eine
 * Feststellung: alles im Haus, was schaltbar ist. Eine gepflegte Liste
 * veraltete — der Nutzer hängt eine Lampe dazu, sie fehlt im Zentralbefehl, und
 * niemand merkt es, bis das Haus beim Weggehen nicht dunkel wird.
 *
 * Was dazugehört, entscheidet dabei **das Backend**; diese Seite liest
 * dieselbe Eigenschaft aus `GET /api/geraete`, um die Kachel zu zeigen und
 * mitzuzählen. Eine eigene Vorstellung davon hat sie nicht.
 */
function zentralBauen() {
  const zeile = document.getElementById("zentralzeile");
  const raster = document.getElementById("zentral");
  raster.replaceChildren();
  zentralkacheln.clear();

  const vorhandene = ZENTRALBEFEHLE.filter((befehl) => zentralmitglieder(befehl).length > 0);
  zeile.hidden = vorhandene.length === 0;

  for (const befehl of vorhandene) {
    raster.append(zentralkachel(befehl));
  }
}

/**
 * Eine Zentralkachel: Sinnbild, Name, Auszählung und die Ziehbahn.
 *
 * # Warum eine Ziehgeste und kein Knopf
 *
 * `docs/gestaltung.md` verlangt es, und der Grund steht im Befehl selbst: „Alle
 * Rollladen ab" gilt dem ganzen Haus. Ein Knopf dafür wäre im Vorbeigehen
 * ausgelöst. Die Geste **ist** der Schutz — deshalb sitzt die Schwelle in
 * `zustand.js` und hat dort ihre eigenen Behauptungen.
 *
 * # Warum aus der Mitte nach beiden Seiten
 *
 * Damit es keinen Mischfall gibt, in dem eine Richtung fehlt: ein Zug nach
 * links ist „aus" beziehungsweise „auf", einer nach rechts „an"
 * beziehungsweise „ab". Beide Zentralbefehle bekommen dieselbe Geste — zwei
 * verschiedene Gesten für zwei nebeneinanderliegende Kacheln wären zwei Dinge
 * zu lernen.
 *
 * Beim Rollladen ist die Bahn bewusst **waagerecht** und nicht senkrecht wie
 * der Positionsschieber der Detailansicht: das hier ist ein Richtungs- und kein
 * Positionsregler. Zwei senkrechte Schieber mit verschiedener Bedeutung wären
 * eine Falle; ▲ und ▼ an den Enden tragen die Zuordnung.
 */
function zentralkachel(befehl) {
  const element = document.createElement("div");
  element.className = "kachel kachel-zentral";
  element.dataset.schaltbar = "nein";

  const kopf = document.createElement("div");
  kopf.className = "zentral-kopf";

  const sinnbild = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  sinnbild.setAttribute("class", "sinnbild");
  sinnbild.setAttribute("viewBox", "0 0 24 24");
  sinnbild.setAttribute("aria-hidden", "true");
  const zeichen = document.createElementNS("http://www.w3.org/2000/svg", "use");
  zeichen.setAttribute("href", befehl.sinnbild);
  sinnbild.append(zeichen);

  const text = document.createElement("span");
  text.className = "kachel-text";
  const name = document.createElement("span");
  name.className = "kachel-name";
  name.textContent = befehl.name;
  const zaehlung = document.createElement("span");
  zaehlung.className = "kachel-zustand";
  text.append(name, zaehlung);
  kopf.append(sinnbild, text);

  const bahn = document.createElement("div");
  bahn.className = "zentralbahn";
  const links = document.createElement("span");
  links.className = "zentral-ende";
  links.textContent = `${befehl.links.zeichen} ${befehl.links.beschriftung}`;
  const rechts = document.createElement("span");
  rechts.className = "zentral-ende";
  rechts.textContent = `${befehl.rechts.beschriftung} ${befehl.rechts.zeichen}`;

  // Der Griff ist eine Taste, nicht nur eine Fläche: für Tastatur und
  // Sprachausgabe muss der Zentralbefehl erreichbar bleiben, und ein `div`,
  // das nur auf Zeigerereignisse hört, ist es nicht.
  const griff = document.createElement("button");
  griff.type = "button";
  griff.className = "zentral-griff";
  griff.textContent = "↔";
  const halttext = befehl.merkmal === "fahrbar" ? " Antippen hält an." : "";
  griff.setAttribute(
    "aria-label",
    `${befehl.name}: nach links ziehen oder Pfeil links für „${befehl.links.beschriftung}“, ` +
      `nach rechts oder Pfeil rechts für „${befehl.rechts.beschriftung}“.${halttext}`
  );

  bahn.append(links, griff, rechts);
  element.append(kopf, bahn);

  ziehbarMachen(befehl, bahn, griff);
  zentralkacheln.set(befehl.schluessel, { element, zaehlung, befehl });
  return element;
}

/**
 * Macht die Bahn ziehbar.
 *
 * Während des Ziehens geht **nichts** hinunter — dieselbe Regel wie beim
 * Positionsschieber: erst beim Loslassen entsteht ein Befehl. Der Griff federt
 * danach immer in die Mitte zurück; er ist ein Auslöser und kein Zustand.
 *
 * Ein abgebrochener Zeiger löst nicht aus. Er heißt: der Finger ist weg, ohne
 * dass jemand losgelassen hat — und ein Befehl an das ganze Haus, den niemand
 * bestätigt hat, wäre geraten.
 *
 * # Warum die ganze Bahn den Zug annimmt und nicht nur der Griff
 *
 * Der Griff ist eine Trefferfläche breit, die Bahn geht über die ganze Kachel.
 * Nahm nur der Griff den Zug an, war jeder Daumen daneben eine Geste, die ins
 * Leere lief — und weil daneben die Seite rollt, wurde aus dem Zug am Ende ein
 * Blättern im Verlauf und damit ein Bereichswechsel. Der Griff ist die
 * **Anzeige** der Geste, nicht ihre Bedingung.
 *
 * Der Griff läuft dabei nicht unter den Finger, sondern folgt dem Weg ab dem
 * Ansatzpunkt: gemessen wird der Zug, nicht die Stelle. Sonst spränge er beim
 * Anfassen quer über die Bahn, und der Weg bis zur Schwelle wäre je nach
 * Ansatzpunkt ein anderer.
 */
function ziehbarMachen(befehl, bahn, griff) {
  let zeigerId = null;
  let start = 0;
  let weg = 0;
  /*
   * Ob der Zug **auf dem Griff** begann. Nur dann ist ein Antippen der Halt.
   *
   * Ein Tipper auf das Bahnende soll nichts tun: dort steht „auf ▲"
   * beziehungsweise „ab ▼", und eine Fläche, die nach Richtung aussieht und
   * anhält, wäre eine Falle. Angehalten wird in der Mitte, wo der Griff steht
   * — so steht es in `docs/gestaltung.md`, und daran ändert der breitere
   * Ansatz nichts.
   */
  let amGriff = false;

  const zeichnen = () => {
    griff.style.transform = `translateX(${griffweg(weg, bahn.clientWidth)}px)`;
    // Ab hier löst das Loslassen aus. Das gehört sichtbar, sonst ist die
    // Schwelle eine Zahl, die nur der Code kennt.
    bahn.dataset.geladen = ziehrichtung(weg, bahn.clientWidth) === null ? "nein" : "ja";
  };

  const zuruecksetzen = () => {
    zeigerId = null;
    amGriff = false;
    weg = 0;
    griff.style.transform = "";
    delete bahn.dataset.geladen;
  };

  // Alles auf der Bahn, auch die Erfassung: der Zug darf überall ansetzen, und
  // dann ist die Bahn das Element, das ihn annimmt. Ein Druck auf den Griff
  // steigt ohnehin hierher auf.
  bahn.addEventListener("pointerdown", (ereignis) => {
    zeigerId = ereignis.pointerId;
    bahn.setPointerCapture(zeigerId);
    start = ereignis.clientX;
    amGriff = griff.contains(ereignis.target);
    weg = 0;
    zeichnen();
  });

  bahn.addEventListener("pointermove", (ereignis) => {
    if (zeigerId === null) return;
    weg = ereignis.clientX - start;
    zeichnen();
  });

  const loslassen = (abbruch) => {
    if (zeigerId === null) return;
    const richtung = abbruch ? null : ziehrichtung(weg, bahn.clientWidth);
    // Ein Antippen des Griffs ohne Weg ist der Halt — siehe `zentralHalt`. Ein
    // Antippen der Bahn daneben ist gar nichts.
    const angetippt = !abbruch && amGriff && richtung === null && Math.abs(weg) < 4;
    zuruecksetzen();

    if (richtung !== null) zentralAusloesen(befehl, richtung);
    else if (angetippt) zentralHalt(befehl);
  };

  bahn.addEventListener("pointerup", () => loslassen(false));
  bahn.addEventListener("pointercancel", () => loslassen(true));
  bahn.addEventListener("lostpointercapture", () => loslassen(true));

  // # Die Geste über die Tastatur
  //
  // Ein Zeiger ist nicht die einzige Art zu bedienen, und ein Bedienelement,
  // das nur auf ihn hört, ist für Tastatur und Sprachausgabe totes Blech. Die
  // Pfeiltasten sind das Gegenstück zur Ziehrichtung — und sie sind ebenso
  // bewusst: der Griff muss erst den Fokus haben, und dann sagt die Taste die
  // Richtung. Was es hier **nicht** gibt, ist ein Auslösen über einen einzigen
  // Druck ohne Richtung; genau das wäre der Knopf, den `docs/gestaltung.md`
  // ausschließt.
  //
  // `click` wird bewusst nicht behorcht: nach einem Zeigerdruck feuert die
  // Taste ihn zusätzlich, und der Halt ginge doppelt hinaus.
  griff.addEventListener("keydown", (ereignis) => {
    if (ereignis.repeat) return;
    if (ereignis.key === "ArrowLeft") {
      ereignis.preventDefault();
      zentralAusloesen(befehl, "links");
    } else if (ereignis.key === "ArrowRight") {
      ereignis.preventDefault();
      zentralAusloesen(befehl, "rechts");
    } else if (ereignis.key === "Enter" || ereignis.key === " ") {
      // Ohne `preventDefault` machte der Browser daraus ein `click`.
      ereignis.preventDefault();
      zentralHalt(befehl);
    }
  });
}

async function zentralAusloesen(befehl, richtung) {
  if (!verbunden()) return;
  const seite = richtung === "links" ? befehl.links : befehl.rechts;

  if (befehl.merkmal === "fahrbar") {
    await zentralFahren(befehl, seite.beschriftung);
  } else {
    await zentralSchalten(befehl, seite.beschriftung === "an");
  }
}

/**
 * Antippen des ruhenden Griffs hält an — aber nur bei den Antrieben.
 *
 * # Warum es diesen Halt gibt
 *
 * Eine ausgelöste Zentralfahrt fährt jeden Antrieb bis in die Endlage. Ohne
 * diesen Griff gäbe es keinen Weg, sie alle wieder anzuhalten — nur einzeln,
 * Kachel für Kachel. Halt ist die sichere Richtung und muss leicht erreichbar
 * sein; „kein Knopf" aus `docs/gestaltung.md` galt dem Zentral*befehl*, nicht
 * dem Anhalten.
 *
 * Er braucht kein eigenes Bedienelement: der ruhende Griff steht genau dort,
 * wo der Finger ohnehin ansetzt.
 *
 * Beim Licht gibt es nichts anzuhalten. Ein Antippen tut dort **nichts** —
 * lieber keine Wirkung als eine geratene.
 */
function zentralHalt(befehl) {
  if (befehl.merkmal !== "fahrbar") return;
  zentralFahren(befehl, "halt");
}

async function zentralSchalten(befehl, an) {
  const punkte = [];
  for (const geraet of zentralmitglieder(befehl)) {
    const datenpunkt = hauptdatenpunkt(geraet);
    if (!datenpunkt) continue;
    befehle.vermerken(datenpunkt, an);
    punkte.push(datenpunkt);
  }

  try {
    uebersprungene_melden(befehl, await api.zentralLichter(an));
  } catch (fehler) {
    for (const datenpunkt of punkte) befehle.verwerfen(datenpunkt);
    melden(`${befehl.name}: ${fehler.message}`, "fehler");
  }
}

async function zentralFahren(befehl, fahrt) {
  if (!verbunden()) return;

  const ziele = fahrziele(fahrt);
  const punkte = [];
  for (const geraet of zentralmitglieder(befehl)) {
    const eigene = geraet.datenpunkte || {};
    if (!eigene.auf || !eigene.ab) continue;
    befehle.vermerken(eigene.auf, ziele.auf);
    befehle.vermerken(eigene.ab, ziele.ab);
    punkte.push(eigene.auf, eigene.ab);
  }

  try {
    uebersprungene_melden(befehl, await api.zentralRollladen(fahrt));
  } catch (fehler) {
    for (const datenpunkt of punkte) befehle.verwerfen(datenpunkt);
    melden(`${befehl.name}: ${fehler.message}`, "fehler");
  }
}

/** Die Auszählung einer Zentralkachel — wie bei den Gruppen eine Zahl, kein Zustand. */
function zentralzaehlung(befehl) {
  const mitglieder = zentralmitglieder(befehl);
  if (befehl.merkmal === "fahrbar") {
    return mitglieder.length === 1 ? "1 Antrieb" : `${mitglieder.length} Antriebe`;
  }
  return zaehlungAusGeraeten(mitglieder, "Lichter");
}

// ----- Gruppen ---------------------------------------------------------------

/**
 * Die Gruppenzeile über den Räumen.
 *
 * # Warum eine Gruppenkachel keinen Zustand zeigt
 *
 * Die fünf Zustände aus `docs/gestaltung.md` gelten je **Gerät**. Fünf
 * Mitglieder können sich uneinig sein, und dann gibt es keinen einen Zustand,
 * den die Kachel zeigen könnte — „an" wäre eine Behauptung über die Anlage, die
 * nicht stimmt. Was die Kachel stattdessen zeigt, ist eine **Auszählung**, und
 * sie ist als solche beschriftet.
 *
 * Daraus folgt auch, dass die Fläche keine Taste ist: ohne einen Zustand gibt
 * es kein Gegenteil, in das ein Antippen umschalten könnte. Also zwei getrennte
 * Tasten — dasselbe Argument wie bei der Rollladenkachel, wo eine Fläche raten
 * müsste, was gemeint war.
 *
 * Eine gemischte Gruppe steht **nicht** auf der Bedienseite: dort gäbe es
 * nichts zu drücken. Sie steht in der Konfiguration, samt Grund.
 */
function gruppenBauen() {
  const zeile = document.getElementById("gruppenzeile");
  const raster = document.getElementById("gruppen");
  raster.replaceChildren();
  gruppenkacheln.clear();

  const bedienbare = gruppen.filter((gruppe) => gruppe.schaltbar || gruppe.fahrbar);
  zeile.hidden = bedienbare.length === 0;

  for (const gruppe of bedienbare) {
    raster.append(gruppenkachel(gruppe));
  }
}

function gruppenkachel(gruppe) {
  const element = document.createElement("div");
  element.className = "kachel kachel-gruppe";
  element.dataset.schaltbar = "nein";

  const kopf = document.createElement("div");
  kopf.className = "kachel-text";
  const name = document.createElement("span");
  name.className = "kachel-name";
  name.textContent = gruppe.name;
  name.title = gruppe.name;
  const zaehlung = document.createElement("span");
  zaehlung.className = "kachel-zustand";
  kopf.append(name, zaehlung);

  const tasten = document.createElement("div");
  tasten.className = "fahrtasten";
  if (gruppe.fahrbar) {
    // Dieselben drei Tasten wie an einer Antriebskachel, samt Tippen und
    // Gedrückthalten: gehalten wird je Mitglied nachgeschickt, und die
    // Totmannfrist gilt je Fahrpaar im Backend.
    for (const { fahrt, beschriftung, zeichen } of FAHRTASTEN) {
      const taste = document.createElement("button");
      taste.type = "button";
      taste.className = "fahrtaste";
      taste.dataset.fahrt = fahrt;
      taste.textContent = zeichen;
      taste.setAttribute("aria-label", `${gruppe.name}: ${beschriftung}`);
      taste.title = beschriftung;

      if (fahrt === "halt") {
        taste.addEventListener("click", () => gruppeFahren(gruppe, fahrt));
      } else {
        haltbar(taste, {
          getastet: () => gruppeFahren(gruppe, fahrt, true),
          durchfahren: () => gruppeFahren(gruppe, fahrt),
          anhalten: () => gruppeFahren(gruppe, "halt"),
          verbunden,
        });
      }
      tasten.append(taste);
    }
  } else {
    for (const [an, beschriftung] of [
      [true, "Ein"],
      [false, "Aus"],
    ]) {
      const taste = document.createElement("button");
      taste.type = "button";
      taste.className = "fahrtaste gruppentaste";
      taste.textContent = beschriftung;
      taste.setAttribute("aria-label", `${gruppe.name}: ${beschriftung}`);
      taste.addEventListener("click", () => gruppeSchalten(gruppe, an));
      tasten.append(taste);
    }
  }

  element.append(kopf, tasten);
  gruppenkacheln.set(gruppe.id, { element, zaehlung, gruppe });
  return element;
}

/**
 * Wie viele Mitglieder gerade an sind — eine **Auszählung**, kein Zustand.
 *
 * Bei Antrieben zählt nichts: „an" gibt es dort nicht, und eine Zahl über halb
 * gefahrene Rollladen wäre erfunden. Dann steht die Zahl der Mitglieder da und
 * sonst nichts.
 */
function gruppenzaehlung(gruppe) {
  const anzahl = gruppe.mitglieder.length;
  if (gruppe.fahrbar) return anzahl === 1 ? "1 Antrieb" : `${anzahl} Antriebe`;

  const eigene = gruppe.mitglieder
    .map((mitglied) => geraete.find((eintrag) => eintrag.id === mitglied.id))
    .filter(Boolean);
  return zaehlungAusGeraeten(eigene, "Geräte");
}

/**
 * „3 von 5 an" — und wenn nichts bekannt ist, nur die Zahl.
 *
 * Gezählt werden nur Geräte, die wirklich einen Wert gemeldet haben. `null` ist
 * nicht `false`: ein Gerät ohne Wert sagt nichts aus, und es als „aus" zu
 * zählen wäre eine Behauptung über die Anlage, die nicht stimmt.
 */
function zaehlungAusGeraeten(eigene, wort) {
  let an = 0;
  let bekannt = 0;
  for (const geraet of eigene) {
    const datenpunkt = hauptdatenpunkt(geraet);
    const gemeldet = datenpunkt ? wert(datenpunkt) : null;
    if (typeof gemeldet !== "boolean") continue;
    bekannt += 1;
    if (gemeldet) an += 1;
  }

  if (bekannt === 0) return `${eigene.length} ${wort}`;
  return `${an} von ${bekannt} an`;
}

async function gruppeSchalten(gruppe, an) {
  if (!verbunden()) return;

  // Der Wartevermerk geht auf die Datenpunkte der Mitglieder: die Rückmeldung
  // gehört an die Gerätekacheln, wo der Zustand wohnt. Die Gruppenkachel hat
  // keinen eigenen.
  const punkte = [];
  for (const mitglied of gruppe.mitglieder) {
    const geraet = geraete.find((eintrag) => eintrag.id === mitglied.id);
    const datenpunkt = geraet ? hauptdatenpunkt(geraet) : null;
    if (datenpunkt) {
      befehle.vermerken(datenpunkt, an);
      punkte.push(datenpunkt);
    }
  }

  try {
    const antwort = await api.gruppeSchalten(gruppe.id, an);
    uebersprungene_melden(gruppe, antwort);
  } catch (fehler) {
    for (const datenpunkt of punkte) befehle.verwerfen(datenpunkt);
    melden(`${gruppe.name}: ${fehler.message}`, "fehler");
  }
}

async function gruppeFahren(gruppe, fahrt, gehalten = false) {
  if (!verbunden()) return;

  const ziele = fahrziele(fahrt);
  const punkte = [];
  for (const mitglied of gruppe.mitglieder) {
    const geraet = geraete.find((eintrag) => eintrag.id === mitglied.id);
    const eigene = geraet?.datenpunkte || {};
    if (!eigene.auf || !eigene.ab) continue;
    befehle.vermerken(eigene.auf, ziele.auf);
    befehle.vermerken(eigene.ab, ziele.ab);
    punkte.push(eigene.auf, eigene.ab);
  }

  try {
    const antwort = await api.gruppeFahren(gruppe.id, fahrt, gehalten);
    uebersprungene_melden(gruppe, antwort);
  } catch (fehler) {
    for (const datenpunkt of punkte) befehle.verwerfen(datenpunkt);
    melden(`${gruppe.name}: ${fehler.message}`, "fehler");
  }
}

/**
 * Sagt, wer nichts abbekommen hat.
 *
 * Ein Mitglied, dessen Klemme fehlt, hält die übrigen nicht auf — aber es
 * stillschweigend zu übergehen hieße, dass ein Rollladen stehen bleibt und
 * niemand weiß warum. Beim Gedrückthalten wird das jede Nachschubrunde gemeldet;
 * das ist hingenommen, weil der Meldungsstapel begrenzt ist und die Auskunft
 * jedes Mal stimmt.
 */
function uebersprungene_melden(gruppe, antwort) {
  const uebersprungen = antwort?.uebersprungen || [];
  if (uebersprungen.length === 0) return;
  const namen = uebersprungen.map((eintrag) => eintrag.geraet || eintrag.geraet_id).join(", ");
  melden(`${gruppe.name}: ${namen} nicht erreicht — ${uebersprungen[0].grund}`, "fehler");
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
  if (geraet.stellbar === true) return stellkachel(geraet);
  if (nurAnzeige(geraet)) return messkachel(geraet);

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
 * Die Kachel eines dimmbaren Lichts.
 *
 * # Warum Antippen schaltet und nicht dimmt
 *
 * Weil ein Licht im Alltag an- und ausgemacht wird und nicht eingestellt.
 * `docs/gestaltung.md` sagt es so: Antippen schaltet an/aus, der Schieber
 * sitzt in der Detailansicht. Ein Schieber in der Raumzeile würde beim
 * Vorbeigehen verstellt — dieselbe Überlegung wie beim Rollladen, und dort ist
 * es dieselbe Lösung.
 *
 * # Warum es trotzdem zwei Tasten sind
 *
 * Weil die Kachel sonst raten müßte, ob ein Tipper „umschalten" oder
 * „aufmachen" heißt. Die große Fläche schaltet, die kleine daneben öffnet den
 * Schieber — beide sind eine Trefferfläche groß, und beide sagen in der
 * Sprachausgabe, was sie tun.
 */
function stellkachel(geraet) {
  const element = document.createElement("div");
  element.className = "kachel kachel-dimmer";
  element.dataset.schaltbar = "ja";

  const schalter = document.createElement("button");
  schalter.type = "button";
  schalter.className = "kachel-oeffnen";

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
  name.title = geraet.name;
  const unterzeile = document.createElement("span");
  unterzeile.className = "kachel-unterzeile";
  const position = document.createElement("span");
  position.className = "kachel-position";
  const zustand = document.createElement("span");
  zustand.className = "kachel-zustand";
  unterzeile.append(position, zustand);
  text.append(name, unterzeile);

  // Der Füllstand: die Helligkeit als Balken, damit man sie aus zwei Metern
  // sieht. Er wächst **von unten nach oben** — anders als beim Rollladen, wo
  // die Füllung den Behang darstellt und deshalb von oben fällt. Hier stellt
  // sie das Licht dar, und mehr Licht ist mehr Balken.
  const fuellstand = document.createElement("span");
  fuellstand.className = "fuellstand";
  const fuellung = document.createElement("span");
  fuellung.className = "fuellstand-balken";
  fuellstand.append(fuellung);

  schalter.append(sinnbild, text, fuellstand);
  schalter.addEventListener("click", () => stellen(geraet));

  const oeffner = document.createElement("button");
  oeffner.type = "button";
  oeffner.className = "fahrtaste kachel-dimmen";
  oeffner.textContent = "▤";
  oeffner.title = "Helligkeit einstellen";
  oeffner.setAttribute("aria-label", `${geraet.name}: Helligkeit einstellen`);
  oeffner.addEventListener("click", () => stelldetailOeffnen(geraet.id));

  element.append(schalter, oeffner);
  kacheln.set(geraet.id, {
    element,
    zeichen,
    zustand,
    position,
    fuellung,
    geraet,
    stellbar: true,
  });
  return element;
}

/**
 * Die Kachel eines Fühlers: eine Zahl, keine Taste.
 *
 * Sie meldet, sie wird nicht gestellt — also gibt es nichts zu drücken. Eine
 * Fläche, die aussieht wie eine Taste und keine ist, wäre schlechter als
 * keine.
 */
function messkachel(geraet) {
  const element = document.createElement("div");
  element.className = "kachel kachel-messwert";
  element.dataset.schaltbar = "nein";

  const sinnbild = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  sinnbild.setAttribute("class", "sinnbild");
  sinnbild.setAttribute("viewBox", "0 0 24 24");
  sinnbild.setAttribute("aria-hidden", "true");
  const zeichen = document.createElementNS("http://www.w3.org/2000/svg", "use");
  zeichen.setAttribute(
    "href",
    geraet.art === "temperatur" ? "#sinnbild-temperatur" : "#sinnbild-messwert"
  );
  sinnbild.append(zeichen);

  const text = document.createElement("span");
  text.className = "kachel-text";
  const name = document.createElement("span");
  name.className = "kachel-name";
  name.textContent = geraet.name;
  name.title = geraet.name;
  const messung = document.createElement("span");
  messung.className = "kachel-messung";
  text.append(name, messung);

  element.append(sinnbild, text);
  kacheln.set(geraet.id, { element, zeichen, messung, geraet, messwert: true });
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
 * # Warum in der Zeile kein Schieber steht
 *
 * Er wuerde beim Vorbeigehen verstellt. Eine Raumzeile ist eine Uebersicht,
 * kein Bedienfeld fuer eine genaue Position — wer die will, oeffnet die
 * Detailansicht. Dort ist der Schieber, und dort ist er auch gegen Streifen
 * geschuetzt.
 */
function fahrkachel(geraet) {
  const element = document.createElement("div");
  element.className = "kachel kachel-antrieb";
  element.dataset.schaltbar = "nein";

  // # Warum der linke Teil die Taste ist und nicht die ganze Kachel
  //
  // Antippen soll die Detailansicht oeffnen, und die Kachel traegt zugleich
  // drei Fahrtasten. Verschachtelte `<button>` sind ungueltiges HTML, und ein
  // Klick, der von den Tasten nach oben durchschlaegt und dort wieder
  // abgefangen wird, ist eine Falle fuer jede spaetere Aenderung. Also ist
  // nicht die Kachel die Taste, sondern ihr Anzeigeteil — die Fahrtasten
  // stehen als Geschwister daneben, und beide Trefferflaechen sind eindeutig.
  const oeffner = document.createElement("button");
  oeffner.type = "button";
  oeffner.className = "kachel-oeffnen";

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
  // Die Position steht **in** der Zustandszeile und nicht als eigene Spalte
  // daneben. Als Spalte nahm sie dem Namen die letzten Pixel — „Rollladen
  // Süd" wurde zu „Rollladen S…", und breiter laesst sich die Kachel nicht
  // machen: wie breit sie ist, entscheidet die Spaltenzahl des Rasters, nicht
  // ihr Mindestmass. In der Zustandszeile ist ohnehin der Ort, an dem die
  // Kachel sagt, was gerade los ist.
  const unterzeile = document.createElement("span");
  unterzeile.className = "kachel-unterzeile";
  const position = document.createElement("span");
  position.className = "kachel-position";
  const zustand = document.createElement("span");
  zustand.className = "kachel-zustand";
  unterzeile.append(position, zustand);
  text.append(name, unterzeile);

  oeffner.append(sinnbild, text);
  oeffner.addEventListener("click", () => detailOeffnen(geraet.id));

  const tasten = fahrtastenreihe(geraet);

  element.append(oeffner, tasten);
  kacheln.set(geraet.id, {
    element,
    zeichen,
    zustand,
    position,
    geraet,
    antrieb: true,
  });
  return element;
}

/**
 * Die drei Fahrtasten — dieselben in der Kachel wie in der Detailansicht.
 *
 * Auf und Ab koennen zweierlei: kurzes Antippen faehrt bis in die Endlage
 * durch, Gedrueckthalten faehrt nur, solange der Finger liegt. Beides haengt
 * an [`haltbar`](./halten.js); hier steht nur, was dabei abgeschickt wird.
 *
 * **Stop kann das nicht** und bekommt deshalb keinen Halter: einen Halt
 * gedrueckt zu halten ergibt nichts, was ein einzelner Befehl nicht schon
 * taete.
 */
function fahrtastenreihe(geraet) {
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

    if (fahrt === "halt") {
      taste.addEventListener("click", () => fahren(geraet, fahrt));
    } else {
      haltbar(taste, {
        getastet: () => fahren(geraet, fahrt, true),
        durchfahren: () => fahren(geraet, fahrt),
        anhalten: () => fahren(geraet, "halt"),
        verbunden,
      });
    }
    tasten.append(taste);
  }
  return tasten;
}

function sinnbildname(geraet, zustand) {
  if (geraet.art === "sensor") return "#sinnbild-melder";
  return zustand === ZUSTAND.an ? "#sinnbild-lampe-voll" : "#sinnbild-lampe-umriss";
}

/** Der gemeldete Wert eines stellbaren Geraets, in Tausendsteln. */
function stellwertVon(geraet) {
  const datenpunkt = geraet.datenpunkte?.stellwert;
  const gemeldet = datenpunkt ? wert(datenpunkt) : null;
  if (geraet.verfuegbar === false) return null;
  return typeof gemeldet === "number" ? gemeldet : null;
}

/**
 * Zeichnet eine Fühlerkachel: die Zahl, sonst nichts.
 *
 * Wo eine Umrechnung eingetragen ist, steht die **Anzeigeeinheit** — sonst die
 * des Kanals. Wo nichts gemeldet ist, ein Strich und die Schraffur: eine
 * Temperatur von 0,0 °C sähe aus wie eine Messung.
 */
function messkachelZeichnen(teile) {
  const geraet = teile.geraet;
  const datenpunkt = geraet.datenpunkte?.messgroesse;
  const gemeldet = datenpunkt ? wert(datenpunkt) : null;
  const gilt = geraet.verfuegbar !== false && typeof gemeldet === "number";

  const umrechnung = geraet.analog?.umrechnung || null;
  const einheit = umrechnung
    ? geraet.analog?.anzeige_einheit
    : geraet.analog?.einheit;
  const text = messwerttext(gilt ? anzeigewert(gemeldet, umrechnung) : null, einheit);

  teile.element.dataset.zustand = gilt ? "gemeldet" : ZUSTAND.unbekannt;
  teile.messung.textContent = text;
  teile.element.setAttribute(
    "aria-label",
    gilt
      ? `${geraet.name}: ${text}`
      : `${geraet.name}: ${geraet.verfuegbar === false ? "nicht am Bus" : "unbekannt"}`
  );
}

/**
 * Schaltet ein dimmbares Licht um.
 *
 * „An" heißt der zuletzt eingestellte Wert und „aus" die Null — beides
 * entscheidet die Fachlogik im Backend, nicht diese Seite. Sie schickt
 * denselben Schaltbefehl wie bei jedem anderen Licht.
 */
async function stellen(geraet) {
  if (!verbunden()) return;
  // **Kein Vermerk.** Welcher Wert bei „an" gilt, weiß diese Seite nicht — das
  // entscheidet das Backend aus der erinnerten Helligkeit. Ein Vermerk auf den
  // falschen Zielwert bliebe für immer im Wartezustand stehen; siehe
  // `stellzustandAbleiten`.
  const an = schaltziel(stellwertVon(geraet) > 0);
  try {
    await api.geraetSchalten(geraet.id, an);
  } catch (fehler) {
    melden(`${geraet.name}: ${fehler.message}`, "fehler");
  }
}

/** Stellt einen Wert, in Prozent der Kanaleinheit. */
async function stellwertSetzen(geraet, prozent) {
  if (!verbunden()) return;
  const tausendstel = Math.round(fuellhoehe(prozent) * TAUSENDSTEL);
  try {
    await api.geraetStellen(geraet.id, tausendstel);
  } catch (fehler) {
    melden(`${geraet.name}: ${fehler.message}`, "fehler");
  }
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
    // Ein Fühler hat keinen der fünf Zustände: er ist weder an noch aus,
    // sondern hat eine Zahl — oder eben keine.
    if (teile.messwert) {
      messkachelZeichnen(teile);
      continue;
    }

    const zustand = teile.antrieb
      ? fahrzustandAbleiten(fahrlageVon(teile.geraet))
      : teile.stellbar
        ? stellzustandAbleiten(lageVon(teile.geraet))
        : zustandAbleiten(lageVon(teile.geraet));
    const text = teile.antrieb
      ? fahrzustandstext(zustand, teile.geraet.verfuegbar)
      : zustandstext(zustand, teile.geraet.verfuegbar);

    teile.element.dataset.zustand = zustand;
    teile.zustand.textContent = text;
    if (!teile.antrieb) {
      teile.zeichen.setAttribute("href", sinnbildname(teile.geraet, zustand));
    }

    let beschriftung = `${teile.geraet.name}: ${text}`;
    if (teile.stellbar) {
      const wert = stellwertVon(teile.geraet);
      const prozent = stellprozent(wert);
      teile.position.textContent = stellwerttext(wert);
      // Unbekannt ist ein Strich, und die Kachel schraffiert schon ueber ihren
      // Zustand. Beides sagt dasselbe, keins ersetzt das andere.
      teile.position.dataset.bekannt = prozent === null ? "nein" : "ja";
      // **Ein leerer Balken hiesse null Prozent.** Wo nichts gemeldet ist,
      // bleibt er deshalb weg statt auf null zu stehen; die Schraffur der
      // Kachel traegt die Aussage.
      teile.fuellung.style.height = `${prozent === null ? 0 : fuellhoehe(prozent)}%`;
      teile.fuellung.hidden = prozent === null;
      beschriftung += `, ${stellwerttext(wert)}`;
    }
    if (teile.antrieb) {
      const stand = antriebsstand(teile.geraet.antrieb);
      const prozent = stand ? stand.position_prozent : null;
      teile.position.textContent = positionstext(prozent);
      // Unbekannt ist ein Strich — und die Kachel schraffiert schon ueber
      // ihren Zustand. Beides sagt dasselbe, keins ersetzt das andere.
      teile.position.dataset.bekannt = typeof prozent === "number" ? "ja" : "nein";
      beschriftung += `, ${positionstext(prozent)}`;

      // **Warum es keine Position gibt, steht in der Zeile selbst.** Ohne den
      // Grund suchte der Bediener den Fehler an der Anlage, auch wenn nur eine
      // Angabe fehlt, die er selbst eintragen muss — oder wenn gar nichts
      // fehlt und nur der Rechner neu gestartet hat. Der ganze Satz steht im
      // `title`, die Kurzform in der Sprachausgabe.
      const { ziehbar, grund, kurz } = ziehbarkeit(teile.geraet, stand, gestartetAm);
      const ohneFahrdauer = !Number.isFinite(teile.geraet.fahrdauer_ms);
      teile.position.dataset.ohneFahrdauer = ohneFahrdauer ? "ja" : "nein";
      teile.position.title = ziehbar ? "" : grund;
      if (!ziehbar) beschriftung += ` — ${kurz}`;
    }

    // Der Name allein sagt nichts ueber den Zustand — fuer die Sprachausgabe
    // gehoert er dazu.
    teile.element.setAttribute("aria-label", beschriftung);
  }

  for (const teile of zentralkacheln.values()) {
    const zaehlung = zentralzaehlung(teile.befehl);
    teile.zaehlung.textContent = zaehlung;
  }

  for (const teile of gruppenkacheln.values()) {
    const zaehlung = gruppenzaehlung(teile.gruppe);
    teile.zaehlung.textContent = zaehlung;
    teile.element.setAttribute("aria-label", `${teile.gruppe.name}: ${zaehlung}`);
  }

  detailZeichnen();
  stelldetailZeichnen();
}

/**
 * Setzt einen Fahrbefehl ab.
 *
 * Der Vermerk geht auf **beide** Ausgaenge: „Auf" heisst `auf` an und `ab` aus,
 * „Stop" heisst beide aus. Damit braucht die Vermerk-Mechanik keinen Sonderfall
 * fuer Fahrbefehle — sie kennt weiterhin nur Datenpunkte mit einem Zielwert,
 * und `abgleichen()` loescht jeden Vermerk, sobald die Anlage ihn meldet.
 */
async function fahren(geraet, fahrt, gehalten = false) {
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
    await api.geraetFahren(geraet.id, fahrt, gehalten);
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

// ----- Detailansicht ---------------------------------------------------------

/**
 * Die Detailansicht eines Antriebs: grosse Prozentanzeige, senkrechter
 * Schieber, Feintasten, Auf/Stop/Ab.
 *
 * # Warum der Schieber hier steht und nicht in der Zeile
 *
 * In der Raumzeile wuerde er beim Vorbeigehen verstellt. Eine Zeile ist eine
 * Uebersicht; wer eine genaue Position will, oeffnet die Ansicht dafuer. Das
 * ist zugleich der Streifschutz, den `docs/gestaltung.md` verlangt — nicht
 * ueber eine Verzoegerung, sondern dadurch, dass man den Schieber erst
 * aufmachen muss.
 */
const detail = {
  dialog: null,
  geraet: null,
  /** Waehrend des Ziehens: die Position, auf die der Finger zeigt. */
  gezogen: null,
};

function detailOeffnen(geraetId) {
  const geraet = geraete.find((eintrag) => eintrag.id === geraetId);
  if (!geraet) return;

  detail.geraet = geraet;
  detail.gezogen = null;
  if (!detail.dialog) detail.dialog = detailBauen();

  detail.dialog.querySelector(".detail-name").textContent = geraet.name;
  const tastenplatz = detail.dialog.querySelector(".detail-tasten");
  tastenplatz.replaceChildren(fahrtastenreihe(geraet));

  detailZeichnen();
  detail.dialog.showModal();
}

function detailBauen() {
  const dialog = document.createElement("dialog");
  dialog.className = "detail";
  dialog.innerHTML = `
    <div class="detail-kopf">
      <h2 class="detail-name"></h2>
      <button type="button" class="taste taste-klein detail-messen"
              aria-label="Fahrdauer messen" title="Fahrdauer messen">⚙</button>
    </div>
    <p class="detail-prozent"></p>
    <p class="detail-zustand leise"></p>
    <p class="detail-grund leise" hidden></p>
    <div class="schieber">
      <div class="schieber-bahn">
        <div class="schieber-fuellung"></div>
        <div class="schieber-ziel" hidden></div>
        <div class="schieber-griff"></div>
      </div>
    </div>
    <p class="detail-gesperrt warnung" hidden></p>
    <div class="detail-fein"></div>
    <div class="detail-tasten"></div>
    <button type="button" class="taste detail-schliessen">Schließen</button>
  `;

  const fein = dialog.querySelector(".detail-fein");
  for (const schritt of [-FEINSCHRITT, FEINSCHRITT]) {
    const taste = document.createElement("button");
    taste.type = "button";
    taste.className = "fahrtaste feintaste";
    taste.textContent = schritt < 0 ? `−${FEINSCHRITT} %` : `+${FEINSCHRITT} %`;
    taste.setAttribute(
      "aria-label",
      schritt < 0 ? `${FEINSCHRITT} % weiter öffnen` : `${FEINSCHRITT} % weiter schließen`
    );
    taste.addEventListener("click", () => feinschritt(schritt));
    fein.append(taste);
  }

  // Das Zahnrad fuehrt durch die Fahrdauermessung. Es sitzt hier und nicht in
  // der Konfiguration, weil man dabei den Rollladen sehen muss: gemessen wird,
  // was der Bediener am Fenster beobachtet.
  //
  // Die Detailansicht geht zu — zwei offene Dialoge uebereinander waeren zwei
  // Stellen, an denen derselbe Antrieb bedient wird.
  dialog.querySelector(".detail-messen").addEventListener("click", () => {
    const geraet = detail.geraet;
    if (!geraet) return;
    dialog.close();
    kalibrierung.oeffnen(geraet, () => laden());
  });

  dialog
    .querySelector(".detail-schliessen")
    .addEventListener("click", () => dialog.close());
  dialog.addEventListener("close", () => {
    detail.geraet = null;
    detail.gezogen = null;
  });

  schieberBedienbar(dialog.querySelector(".schieber-bahn"), {
    ziehbar: () => ziehbarkeit(detail.geraet).ziehbar,
    zeigen: (prozent) => {
      detail.gezogen = prozent;
      detailZeichnen();
    },
    absetzen: async (abbruch) => {
      const ziel = detail.gezogen;
      detail.gezogen = null;
      detailZeichnen();
      // Abgebrochen heisst: der Finger ist weg, ohne dass jemand losgelassen
      // haette. Dann faehrt nichts — eine Fahrt auf eine Position, die niemand
      // bestaetigt hat, waere geraten.
      if (abbruch || ziel === null || !detail.geraet) return;
      await fahrzielSetzen(detail.geraet, ziel);
    },
  });
  document.body.append(dialog);
  return dialog;
}

/** Der Antriebsstand des gerade offenen Geraets. */
function detailStand() {
  if (!detail.geraet) return null;
  return antriebsstand(detail.geraet.antrieb);
}

function detailZeichnen() {
  if (!detail.dialog || !detail.geraet || !detail.dialog.open) return;

  // Das Geraet aus der Liste neu holen: eine Umkonfiguration kann die
  // Fahrdauer geaendert haben, und dann gilt die Sperre anders.
  const frisch = geraete.find((eintrag) => eintrag.id === detail.geraet.id);
  if (frisch) detail.geraet = frisch;

  const stand = detailStand();
  const ist = stand ? stand.position_prozent : null;
  const ziel = stand ? stand.fahrziel_prozent : null;
  const zustand = fahrzustandAbleiten(fahrlageVon(detail.geraet));

  detail.dialog.dataset.zustand = zustand;
  detail.dialog.querySelector(".detail-prozent").textContent = positionstext(ist);
  detail.dialog.querySelector(".detail-zustand").textContent = fahrzustandstext(
    zustand,
    detail.geraet.verfuegbar
  );

  // **Die Ist-Marke zeigt immer das Ist**, auch waehrend gezogen wird. Wer
  // zieht, verschiebt das Ziel, nicht den Rollladen — und ein Rollladen
  // braucht zwanzig Sekunden. Spraenge die Fuellung dem Finger nach, spraenge
  // sie beim Loslassen wieder zurueck.
  const fuellung = detail.dialog.querySelector(".schieber-fuellung");
  fuellung.style.height = `${fuellhoehe(ist)}%`;

  const griff = detail.dialog.querySelector(".schieber-griff");
  griff.style.top = `${fuellhoehe(ist)}%`;

  // Die zweite, schwaechere Marke: wohin es geht. Waehrend des Ziehens ist
  // das der Finger, sonst das Fahrziel aus der Anlage.
  const zielmarke = detail.dialog.querySelector(".schieber-ziel");
  const zielwert = detail.gezogen !== null ? detail.gezogen : ziel;
  const zielSichtbar = typeof zielwert === "number";
  zielmarke.hidden = !zielSichtbar;
  if (zielSichtbar) zielmarke.style.top = `${fuellhoehe(zielwert)}%`;

  const { ziehbar, grund, kurz } = ziehbarkeit(detail.geraet, stand, gestartetAm);
  const hinweis = detail.dialog.querySelector(".detail-gesperrt");
  hinweis.hidden = ziehbar;
  hinweis.textContent = grund || "";
  detail.dialog.dataset.ziehbar = ziehbar ? "ja" : "nein";

  // Neben dem Prozentwert, wo sonst der Strich allein stünde: der konkrete
  // Grund und, falls es einen gibt, der letzte gespeicherte Wert mit
  // Zeitstempel. Ohne ihn bliebe dem Bediener nur die Auskunft, dass etwas
  // fehlt — nicht, was zuletzt bekannt war.
  const grundzeile = detail.dialog.querySelector(".detail-grund");
  grundzeile.hidden = ziehbar;
  grundzeile.textContent = ziehbar ? "" : gespeichertertext(detail.geraet, kurz);
  for (const taste of detail.dialog.querySelectorAll(".feintaste")) {
    taste.disabled = !ziehbar;
  }
}

/**
 * Der letzte gespeicherte Stand, datiert — und warum er nicht gilt.
 *
 * # Warum der alte Wert überhaupt gezeigt wird
 *
 * Weil er die Frage beantwortet, die als nächste kommt: „und wo war er
 * vorher?". Ohne ihn steht in der Detailansicht ein Strich und ein Grund, und
 * der Bediener weiß immer noch nicht, ob er einen halb geschlossenen Rollladen
 * vor sich hat oder einen offenen.
 *
 * **Gezeigt, nicht verwendet.** Die Anlage rechnet mit dieser Zahl nicht — sie
 * gilt ja gerade nicht. Sie steht als Anhaltspunkt da, wie ein Notizzettel.
 *
 * Ohne Zeitstempel — bei einem Satz aus einer Anlage vor Schemaversion 12 —
 * bleibt die Zahl weg: „62 %" ohne Datum wäre eine Zahl ohne Halt, und der
 * Bediener könnte ihr nicht ansehen, ob sie von gestern oder von vorletztem
 * Jahr stammt.
 */
export function gespeichertertext(geraet, kurz) {
  const grundsatz = kurz ? `Position unbekannt: ${kurz}.` : "Position unbekannt.";
  const letzte = geraet?.letzte_position;
  if (!letzte || typeof letzte.prozent !== "number") return grundsatz;
  const wann = zeitpunkttext(letzte.gespeichert_am);
  if (wann === null) return grundsatz;
  return `${grundsatz} Zuletzt gespeichert: ${Math.round(letzte.prozent)} % ${wann}.`;
}

/**
 * Macht die Schieberbahn ziehbar.
 *
 * Beim Loslassen geht ein Fahrbefehl auf die Zielposition. Waehrend des
 * Ziehens geht **nichts** hinunter: sonst waere jede Fingerbewegung eine
 * Fahrt, und der Antrieb ruckelte dem Finger hinterher.
 */
function schieberBedienbar(bahn, regeln) {
  const {
    // Ob gezogen werden darf. Ein Schieber, der sich ziehen laesst und erst
    // beim Loslassen absagt, hat den Bediener schon zielen lassen.
    ziehbar,
    // Wohin der Finger zeigt, waehrend gezogen wird. Hinunter geht dabei
    // nichts.
    zeigen,
    // Was beim Loslassen abgesetzt wird. `null` heisst: abgebrochen.
    absetzen,
    // Ob von unten nach oben gemessen wird. Beim Rollladen faellt die Fuellung
    // von oben — 0 % ist ganz offen und steht oben. Beim Dimmer waechst sie
    // von unten: mehr Licht ist mehr Balken.
    aufwaerts = false,
  } = regeln;
  let zeigerId = null;

  const ausEreignis = (ereignis) => {
    const masse = bahn.getBoundingClientRect();
    if (masse.height === 0) return 0;
    const anteil = (ereignis.clientY - masse.top) / masse.height;
    const prozent = Math.min(100, Math.max(0, anteil * 100));
    return aufwaerts ? 100 - prozent : prozent;
  };

  bahn.addEventListener("pointerdown", (ereignis) => {
    if (!ziehbar()) return;
    zeigerId = ereignis.pointerId;
    bahn.setPointerCapture(zeigerId);
    zeigen(ausEreignis(ereignis));
  });

  bahn.addEventListener("pointermove", (ereignis) => {
    if (zeigerId === null) return;
    zeigen(ausEreignis(ereignis));
  });

  const loslassen = async (abbruch) => {
    if (zeigerId === null) return;
    zeigerId = null;
    await absetzen(abbruch);
  };

  bahn.addEventListener("pointerup", () => loslassen(false));
  bahn.addEventListener("pointercancel", () => loslassen(true));
  bahn.addEventListener("lostpointercapture", () => loslassen(true));
}

// ----- Die Detailansicht eines dimmbaren Lichts ------------------------------

/**
 * Eigener Dialog und nicht derselbe wie beim Antrieb.
 *
 * Beide haben einen senkrechten Schieber, und dabei hört es auf. Ein Antrieb
 * hat drei Fahrtasten, zwei Marken, einen Grund für eine unbekannte Position
 * und das Zahnrad der Fahrdauermessung; ein Dimmer hat eine Zahl und zwei
 * Feintasten. Ein Dialog für beides wäre in der Hälfte seiner Zeilen leer.
 *
 * Was sie teilen, ist die Ziehmechanik — `schieberBedienbar`, mit eigenen
 * Regeln. Genau dort steckt die Sorgfalt, die man nicht zweimal hinschreiben
 * will.
 */
const stelldetail = {
  dialog: null,
  geraet: null,
  /** Waehrend des Ziehens: der Wert, auf den der Finger zeigt, in Prozent. */
  gezogen: null,
};

function stelldetailOeffnen(geraetId) {
  const geraet = geraete.find((eintrag) => eintrag.id === geraetId);
  if (!geraet) return;

  stelldetail.geraet = geraet;
  stelldetail.gezogen = null;
  if (!stelldetail.dialog) stelldetail.dialog = stelldetailBauen();

  stelldetail.dialog.querySelector(".detail-name").textContent = geraet.name;
  stelldetailZeichnen();
  stelldetail.dialog.showModal();
}

function stelldetailBauen() {
  const dialog = document.createElement("dialog");
  dialog.className = "detail detail-stellen";
  dialog.innerHTML = `
    <div class="detail-kopf">
      <h2 class="detail-name"></h2>
    </div>
    <p class="detail-prozent"></p>
    <p class="detail-zustand leise"></p>
    <div class="schieber schieber-aufwaerts">
      <div class="schieber-bahn">
        <div class="schieber-fuellung"></div>
        <div class="schieber-griff"></div>
      </div>
    </div>
    <p class="detail-gesperrt warnung" hidden></p>
    <div class="detail-fein"></div>
    <button type="button" class="taste detail-schliessen">Schließen</button>
  `;

  const fein = dialog.querySelector(".detail-fein");
  for (const schritt of [-STELLSCHRITT, STELLSCHRITT]) {
    const taste = document.createElement("button");
    taste.type = "button";
    taste.className = "fahrtaste feintaste";
    taste.textContent = schritt < 0 ? `−${STELLSCHRITT} %` : `+${STELLSCHRITT} %`;
    taste.setAttribute(
      "aria-label",
      schritt < 0 ? `${STELLSCHRITT} % dunkler` : `${STELLSCHRITT} % heller`
    );
    taste.addEventListener("click", () => stellfeinschritt(schritt));
    fein.append(taste);
  }

  dialog
    .querySelector(".detail-schliessen")
    .addEventListener("click", () => dialog.close());
  dialog.addEventListener("close", () => {
    stelldetail.geraet = null;
    stelldetail.gezogen = null;
  });

  schieberBedienbar(dialog.querySelector(".schieber-bahn"), {
    // Ohne eingetragene Grenzwerte nimmt der Ausgang keinen Wert an
    // (Sicherheitsregel 5). Ein Schieber, der sich trotzdem ziehen ließe,
    // hätte den Bediener schon zielen lassen — dieselbe Überlegung wie bei
    // einer unbekannten Position.
    ziehbar: () => stellbarkeit(stelldetail.geraet).ziehbar,
    zeigen: (prozent) => {
      stelldetail.gezogen = prozent;
      stelldetailZeichnen();
    },
    absetzen: async (abbruch) => {
      const ziel = stelldetail.gezogen;
      stelldetail.gezogen = null;
      stelldetailZeichnen();
      // Ein abgebrochener Zeiger stellt nichts: ein Wert, den niemand
      // bestätigt hat, wäre geraten.
      if (abbruch || ziel === null || !stelldetail.geraet) return;
      await stellwertSetzen(stelldetail.geraet, ziel);
    },
    aufwaerts: true,
  });
  document.body.append(dialog);
  return dialog;
}

/**
 * Ob sich dieses Gerät stellen läßt — und warum nicht.
 *
 * Der Grund steht an der Stelle, an der sonst der Schieber wäre. Ein Dimmer,
 * der nicht reagiert, ist sonst von einem defekten nicht zu unterscheiden;
 * genau dafür schickt `/api/geraete` die Grenzen mit.
 */
function stellbarkeit(geraet) {
  if (!geraet) return { ziehbar: false, grund: "" };
  if (geraet.verfuegbar === false) {
    return { ziehbar: false, grund: "Der Kanal ist nicht am Bus." };
  }
  if (!geraet.analog?.grenzen) {
    return {
      ziehbar: false,
      grund:
        "Für diesen Ausgang sind keine Grenzwerte eingetragen — ohne sie nimmt " +
        "er keinen Wert an. Sie stehen in der Konfiguration am Kanal.",
    };
  }
  return { ziehbar: true, grund: "" };
}

function stelldetailZeichnen() {
  if (!stelldetail.dialog || !stelldetail.geraet || !stelldetail.dialog.open) return;

  // Das Geraet aus der Liste neu holen: eine Umkonfiguration kann die Grenzen
  // geaendert haben, und dann gilt die Sperre anders.
  const frisch = geraete.find((eintrag) => eintrag.id === stelldetail.geraet.id);
  if (frisch) stelldetail.geraet = frisch;

  const ist = stellwertVon(stelldetail.geraet);
  const zustand = stellzustandAbleiten({
    wert: ist,
    verfuegbar: stelldetail.geraet.verfuegbar,
  });

  stelldetail.dialog.dataset.zustand = zustand;
  stelldetail.dialog.querySelector(".detail-prozent").textContent = stellwerttext(ist);
  stelldetail.dialog.querySelector(".detail-zustand").textContent = zustandstext(
    zustand,
    stelldetail.geraet.verfuegbar
  );

  // **Der Griff zeigt das Ist**, auch während gezogen wird — bis auf den
  // Augenblick des Ziehens selbst, denn ein Dimmer folgt sofort. Anders als
  // beim Rollladen gibt es deshalb keine zweite Marke: es gibt keine zwanzig
  // Sekunden Fahrzeit, in denen Ist und Soll auseinanderlägen.
  const gezeigt = stelldetail.gezogen !== null ? stelldetail.gezogen : stellprozent(ist);
  const hoehe = gezeigt === null ? 0 : fuellhoehe(gezeigt);
  const fuellung = stelldetail.dialog.querySelector(".schieber-fuellung");
  fuellung.style.height = `${hoehe}%`;
  fuellung.hidden = gezeigt === null;
  stelldetail.dialog.querySelector(".schieber-griff").style.bottom = `${hoehe}%`;

  const { ziehbar, grund } = stellbarkeit(stelldetail.geraet);
  const hinweis = stelldetail.dialog.querySelector(".detail-gesperrt");
  hinweis.hidden = ziehbar;
  hinweis.textContent = grund;
  stelldetail.dialog.dataset.ziehbar = ziehbar ? "ja" : "nein";
  for (const taste of stelldetail.dialog.querySelectorAll(".feintaste")) {
    taste.disabled = !ziehbar;
  }
}

function stellfeinschritt(schritt) {
  const ist = stellprozent(stellwertVon(stelldetail.geraet));
  if (ist === null || !stelldetail.geraet) return;
  stellwertSetzen(stelldetail.geraet, ist + schritt);
}

function feinschritt(schritt) {
  const stand = detailStand();
  const ist = stand ? stand.position_prozent : null;
  if (typeof ist !== "number" || !detail.geraet) return;
  fahrzielSetzen(detail.geraet, Math.min(100, Math.max(0, ist + schritt)));
}

async function fahrzielSetzen(geraet, prozent) {
  if (!verbunden()) return;
  try {
    await api.geraetFahrziel(geraet.id, Math.round(prozent));
  } catch (fehler) {
    melden(`${geraet.name}: ${fehler.message}`, "fehler");
  }
}
