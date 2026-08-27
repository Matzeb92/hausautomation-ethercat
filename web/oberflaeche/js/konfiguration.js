/**
 * Die Konfiguration: Bus scannen, Kanaele benennen, Raeume und Geraete pflegen,
 * sichern und einspielen.
 *
 * Was der Nutzer ueber seine Installation weiss, gehoert hierher und nicht in
 * den Code. Fuer Phase 1 heisst das: keine Parameter, keine Gruppen, keine
 * Szenen, kein Layout — die kommen mit ihren Phasen.
 */

import * as anker from "./anker.js";
import * as api from "./api.js";
import * as befehle from "./befehle.js";
import { melden, rueckfragen } from "./meldung.js";
import { antriebsstand, verbunden, wert } from "./verbindung.js";
import {
  positionsgrundtext,
  schaltziel,
  zustandAbleiten,
  zustandstext,
} from "./zustand.js";
import * as zugang from "./zugang.js";
import * as zeitplantexte from "./zeitplan.js";

/**
 * Die Rollen, die ein Geraet dieser Art besetzt — alle, keine mehr.
 *
 * Eine **Liste**, weil ein Antrieb zwei Datenpunkte hat: `auf` und `ab`. Das
 * Formular baut daraus je Rolle ein Feld; ob es eines oder zwei sind, steht
 * nirgends sonst.
 */
const ROLLEN_JE_ART = {
  licht: [{ rolle: "schalten", richtung: "ausgang", art: "digital", beschriftung: "Datenpunkt" }],
  sensor: [{ rolle: "messwert", richtung: "eingang", art: "digital", beschriftung: "Datenpunkt" }],
  rollladen: [
    { rolle: "auf", richtung: "ausgang", art: "digital", beschriftung: "Ausgang „auf“" },
    { rolle: "ab", richtung: "ausgang", art: "digital", beschriftung: "Ausgang „ab“" },
  ],
  dimmbares_licht: [
    { rolle: "stellwert", richtung: "ausgang", art: "analog", beschriftung: "Analogausgang" },
  ],
  temperatur: [
    { rolle: "messgroesse", richtung: "eingang", art: "analog", beschriftung: "Analogeingang" },
  ],
  messwert: [
    { rolle: "messgroesse", richtung: "eingang", art: "analog", beschriftung: "Analogeingang" },
  ],
};

/**
 * Welche Arten eine Umrechnung tragen.
 *
 * Nur der Meßwert. Eine Temperatur braucht keine: die Klemme liefert schon
 * Grad, und die Einheit steht am Kanal — eine zweite Zahl für dieselbe Sache
 * wäre eine Fehlerquelle ohne Nutzen.
 */
const ARTEN_MIT_UMRECHNUNG = new Set(["messwert"]);

/** Welche Arten eine Abschaltgrenze brauchen. */
const FAHRBARE_ARTEN = new Set(["rollladen"]);

/** Vorgabe der Abschaltgrenze in Sekunden — dieselbe wie im Schema. */
const ABSCHALTGRENZE_VORGABE = 120;

/** Kanaladresse auf die Teile ihrer Zeile — fuer das Neuzeichnen der Werte. */
const kanalzeilen = new Map();

/** Beschriftung der Eingangsarten. Eine Stelle, damit Liste und Formular gleich sprechen. */
const EINGANGSARTEN = {
  taster: "Taster",
  schalter: "Schalter",
};

let raeume = [];
let geraete = [];
/** Unix-Sekunden des Prozessstarts, aus `GET /api/geraete`. */
let gestartetAm = null;
let datenpunkte = [];
let verknuepfungen = [];
let antriebsverknuepfungen = [];
let gruppen = [];
let szenen = [];
let zeitplaene = [];
/** Der heutige Kalendertag der **Anlage** — er kommt mit der Zeitplanliste. */
let zeitplanheute = null;
let standort = null;

/** Wird nach jeder Aenderung gerufen, damit die Bedienseite nachzieht. */
let nachAenderung = () => {};

export async function laden() {
  await Promise.all([busLaden(), klemmenLaden(), listenLaden()]);
}

/**
 * Fuehrt einen Servervorgang aus und macht jeden Fehlschlag sichtbar.
 *
 * **Jeder** Aufruf an den Server auf dieser Seite geht hier durch. Das ist der
 * Punkt: Ein einzelner vergessener `catch` hiesse, dass ein abgelehnter Vorgang
 * aussieht wie einer, der nichts tut — und der Nutzer versucht es dann ratlos
 * ein zweites Mal. Mit einer einzigen Stelle kann das nicht passieren.
 *
 * @param {string} was      Woran der Fehler haengt, als Vorspann der Meldung
 * @param {Function} handlung  Der Aufruf selbst
 * @param {"alles"|"listen"|"nichts"} umfang  Was danach neu geladen wird
 * @returns {Promise<{ok: boolean, ergebnis?: any}>}
 */
async function vorgang(was, handlung, umfang = "listen") {
  try {
    const ergebnis = await handlung();

    // Auch das Neuladen gehoert in den Versuch: Schlaegt es fehl, steht sonst
    // eine veraltete Liste da, ohne dass jemand es erfaehrt.
    if (umfang === "alles") {
      await laden();
    } else if (umfang === "listen") {
      await listenLaden();
    }
    if (umfang !== "nichts") {
      nachAenderung();
    }

    return { ok: true, ergebnis };
  } catch (fehler) {
    melden(`${was}: ${fehler.message}`, "fehler");
    return { ok: false };
  }
}

// ----- Bus -------------------------------------------------------------------

async function busLaden() {
  const [zustand, vergleich] = await Promise.all([api.bus(), api.abgleich()]);

  const kennzahlen = document.getElementById("buszustand");
  kennzahlen.replaceChildren(
    kennzahl("Takte", zustand.zyklus.takte),
    kennzahl("Verspätete Takte", zustand.zyklus.verspaetete_takte),
    kennzahl("Längste Taktlücke", `${zustand.zyklus.laengste_taktluecke_ms} ms`),
    kennzahl("Datenpunkte", zustand.zyklus.datenpunkte),
    kennzahl("Scans", zustand.zyklus.scans)
  );

  const befunde = document.getElementById("befunde");
  befunde.replaceChildren();

  const zusammenfassung = document.createElement("p");
  zusammenfassung.className = "leise";
  zusammenfassung.textContent = vergleich.zusammenfassung;
  befunde.append(zusammenfassung);

  for (const befund of vergleich.befunde) {
    const zeile = document.createElement("p");
    zeile.className = "befund";
    zeile.dataset.schwer = befund.schwerwiegend ? "ja" : "nein";
    zeile.textContent = befund.text;
    befunde.append(zeile);
  }
}

function kennzahl(name, inhalt) {
  const kasten = document.createElement("div");
  const titel = document.createElement("dt");
  titel.textContent = name;
  const wertfeld = document.createElement("dd");
  wertfeld.textContent = inhalt;
  kasten.append(titel, wertfeld);
  return kasten;
}

async function scannen() {
  const weiter = await rueckfragen(
    "Bus neu scannen?",
    "Während des Scans werden die Klemmen nicht bedient. Ihre Watchdogs " +
      "schlagen zu, und die Ausgänge fallen im ganzen Haus ab — jedes " +
      "eingeschaltete Licht geht dabei aus. Der Scan dauert einige Sekunden.",
    "Scannen"
  );
  if (!weiter) return;

  const knopf = document.getElementById("knopf-scan");
  knopf.disabled = true;
  knopf.textContent = "Scan läuft …";

  const { ok, ergebnis } = await vorgang("Scan fehlgeschlagen", api.scannen, "alles");
  if (ok) {
    melden(ergebnis?.zusammenfassung || "Scan abgeschlossen.");
  }

  knopf.disabled = false;
  knopf.textContent = "Bus neu scannen";
}

// ----- Klemmen und Kanaele ---------------------------------------------------

async function klemmenLaden() {
  const antwort = await api.klemmen();
  const behaelter = document.getElementById("klemmen");
  behaelter.replaceChildren();
  kanalzeilen.clear();

  if (antwort.klemmen.length === 0) {
    gliederungPositionenZeichnen([]);
    const leer = document.createElement("p");
    leer.className = "leise";
    leer.textContent = "Noch keine Klemmen bekannt. Bus scannen.";
    behaelter.append(leer);
    return;
  }

  for (const klemme of antwort.klemmen) {
    behaelter.append(klemmenblock(klemme));
  }
  gliederungPositionenZeichnen(antwort.klemmen);
  zeichnen();
}

function klemmenblock(klemme) {
  const block = document.createElement("div");
  block.className = "klemme";
  // Sprungziel fuer die Positionen in der Gliederung.
  block.id = `klemme-${klemme.position}`;

  const kopf = document.createElement("div");
  kopf.className = "klemmenkopf";

  const position = document.createElement("span");
  position.className = "merkmal";
  position.textContent = `Position ${klemme.position}`;

  const typ = document.createElement("span");
  typ.className = "typ";
  typ.textContent = `${klemme.hersteller} ${klemme.typ}`;

  const amBus = document.createElement("span");
  amBus.className = "merkmal";
  amBus.dataset.amBus = klemme.am_bus ? "ja" : "nein";
  amBus.textContent = klemme.am_bus ? "am Bus" : "nicht am Bus";

  kopf.append(position, typ, amBus);
  block.append(kopf);

  for (const kanal of klemme.kanaele) {
    block.append(kanalzeile(kanal));
  }
  return block;
}

function kanalzeile(kanal) {
  const zeile = document.createElement("div");
  zeile.className = "kanal";

  const adresse = document.createElement("span");
  adresse.className = "kanaladresse";
  adresse.textContent = kanal.adresse;

  const richtung = document.createElement("span");
  richtung.className = "merkmal";
  richtung.textContent = kanal.richtung === "ausgang" ? "Ausgang" : "Eingang";

  zeile.append(adresse, richtung);

  // Ein Kanal, der zu einem Antrieb gehoert, wird gefahren und nicht
  // geschaltet. Die Sicherheitsschicht weist einen Schaltbefehl auf ihn ab —
  // eine Schaltflaeche dafuer waere eine, die nichts tut, und das ist
  // schlechter als keine. Stattdessen sagt die Zeile, warum.
  if (kanal.antrieb) {
    const hinweis = document.createElement("span");
    hinweis.className = "merkmal";
    hinweis.textContent = "Antrieb";
    hinweis.title = "Gehört zu einem Antrieb und wird über das Gerät gefahren";
    zeile.append(hinweis);
  }

  // Einmessen: jeder Ausgang ist hier einzeln schaltbar, auch unbenannt. Der
  // Befehl nimmt denselben Weg wie jede andere Bedienung — Befehlsqueue,
  // Sicherheitsschicht. Kein Sondermodus.
  let punkt;
  let zustandstextfeld;
  if (kanal.richtung === "ausgang" && !kanal.antrieb) {
    const schalter = document.createElement("button");
    schalter.type = "button";
    schalter.className = "kanalschalter";
    punkt = document.createElement("span");
    punkt.className = "punkt";
    zustandstextfeld = document.createElement("span");
    schalter.append(punkt, zustandstextfeld);
    schalter.addEventListener("click", () => kanalSchalten(kanal));
    zeile.append(schalter);
    kanalzeilen.set(kanal.adresse, { schalter, punkt, text: zustandstextfeld, kanal });
  } else {
    const anzeige = document.createElement("span");
    anzeige.className = "kanalanzeige";
    punkt = document.createElement("span");
    punkt.className = "punkt";
    zustandstextfeld = document.createElement("span");
    anzeige.append(punkt, zustandstextfeld);
    zeile.append(anzeige);
    kanalzeilen.set(kanal.adresse, { punkt, text: zustandstextfeld, kanal });
  }

  const nameFeld = feld("Datenpunkt", kanal.benannt ? kanal.datenpunkt : "", "licht.kueche");
  nameFeld.classList.add("fuellt");
  const bezeichnungFeld = feld("Bezeichnung", kanal.bezeichnung || "", "Deckenlicht Küche");

  const uebernehmen = document.createElement("button");
  uebernehmen.type = "button";
  uebernehmen.className = "taste";
  uebernehmen.textContent = "Übernehmen";
  uebernehmen.addEventListener("click", async () => {
    const name = nameFeld.querySelector("input").value.trim();
    if (name === "") {
      melden(`${kanal.adresse}: Ein Datenpunkt braucht einen Namen.`, "fehler");
      return;
    }
    const bezeichnung = bezeichnungFeld.querySelector("input").value.trim();

    const { ok } = await vorgang(
      kanal.adresse,
      () => api.kanalBenennen(kanal.adresse, name, bezeichnung),
      "alles"
    );
    if (ok) {
      // Ein Ausgang wird beim Umbenennen zurueckgesetzt — das muss der Nutzer
      // wissen, weil ein Licht dabei ausgeht. Ein Eingang wird nicht
      // geschaltet, er meldet nur; ihm "startet aus" nachzusagen, waere
      // schlicht falsch.
      const folge =
        kanal.richtung === "ausgang"
          ? "Der Ausgang startet unter dem neuen Namen aus."
          : "Der Eingang meldet ab sofort unter dem neuen Namen.";
      melden(`${kanal.adresse} heißt jetzt ${name}. ${folge}`);
    }
  });

  zeile.append(nameFeld, bezeichnungFeld, uebernehmen);

  if (kanal.benannt) {
    const loesen = document.createElement("button");
    loesen.type = "button";
    loesen.className = "taste";
    // Nicht "Namen lösen": das liest sich als Tippfehler fuer "löschen", und
    // geloescht wird hier gar nichts — der Kanal bleibt, er heisst nur wieder
    // wie seine Adresse.
    loesen.textContent = "Benennung entfernen";
    loesen.addEventListener("click", async () => {
      const { ok } = await vorgang(
        kanal.adresse,
        () => api.kanalLoesen(kanal.adresse),
        "alles"
      );
      if (ok) {
        melden(`${kanal.adresse} ist wieder unbenannt und unter seiner Adresse bedienbar.`);
      }
    });
    zeile.append(loesen);
  }

  return zeile;
}

function feld(beschriftung, inhalt, platzhalter) {
  const kasten = document.createElement("label");
  kasten.className = "feld";

  const titel = document.createElement("span");
  titel.textContent = beschriftung;

  const eingabe = document.createElement("input");
  eingabe.type = "text";
  eingabe.value = inhalt;
  eingabe.placeholder = platzhalter;
  eingabe.autocomplete = "off";

  kasten.append(titel, eingabe);
  return kasten;
}

async function kanalSchalten(kanal) {
  if (!verbunden()) return;

  const ziel = schaltziel(wert(kanal.datenpunkt));
  befehle.vermerken(kanal.datenpunkt, ziel);

  // Nichts neu laden: Der Zustand kommt ueber den WebSocket, und ein Neuaufbau
  // der Kanalliste risse dem Nutzer beim Einmessen die Eingabefelder unter den
  // Fingern weg.
  const { ok } = await vorgang(
    kanal.adresse,
    () => api.datenpunktSchalten(kanal.datenpunkt, ziel),
    "nichts"
  );
  if (!ok) {
    befehle.verwerfen(kanal.datenpunkt);
  }
}

/** Zeichnet die Live-Werte der Kanalliste neu. */
export function zeichnen() {
  for (const teile of kanalzeilen.values()) {
    const kanal = teile.kanal;
    const zustand = zustandAbleiten({
      wert: wert(kanal.datenpunkt),
      verfuegbar: kanal.verfuegbar,
      befehl: befehle.offenerBefehl(kanal.datenpunkt),
      jetzt: Date.now(),
    });

    teile.punkt.dataset.zustand = zustand;
    teile.text.textContent = zustandstext(zustand, kanal.verfuegbar);
    if (teile.schalter) {
      teile.schalter.dataset.zustand = zustand;
    }
  }
}

// ----- Raeume und Geraete ----------------------------------------------------

async function listenLaden() {
  const [
    antwortRaeume,
    antwortGeraete,
    antwortPunkte,
    antwortVerknuepfungen,
    antwortGruppen,
    antwortSzenen,
    antwortZeitplaene,
    antwortStandort,
  ] = await Promise.all([
    api.raeume(),
    api.geraete(),
    api.datenpunkte(),
    api.verknuepfungen(),
    api.gruppen(),
    api.szenen(),
    api.zeitplaene(),
    api.standort(),
  ]);
  raeume = [...antwortRaeume.raeume].sort((a, b) => a.reihenfolge - b.reihenfolge);
  geraete = antwortGeraete.geraete;
  // Für „seit dem Neustart um HH:MM": die Zeitzone kennt nur der Browser.
  gestartetAm = antwortGeraete.gestartet_am ?? null;
  datenpunkte = antwortPunkte.datenpunkte;
  verknuepfungen = antwortVerknuepfungen.verknuepfungen;
  antriebsverknuepfungen = antwortVerknuepfungen.antriebsverknuepfungen;
  gruppen = antwortGruppen.gruppen;
  szenen = antwortSzenen.szenen;
  zeitplaene = antwortZeitplaene.zeitplaene;
  zeitplanheute = antwortZeitplaene.heute;
  standort = antwortStandort;

  raeumeZeichnen();
  geraeteZeichnen();
  gruppenZeichnen();
  szenenZeichnen();
  zeitplaeneZeichnen();
  verknuepfungenZeichnen();
  antriebsverknuepfungenZeichnen();
  formularFuellen();
}

function raeumeZeichnen() {
  const liste = document.getElementById("raeume-liste");
  liste.replaceChildren();

  for (const [stelle, raum] of raeume.entries()) {
    const zeile = document.createElement("li");

    const name = document.createElement("input");
    name.className = "fuellt";
    name.type = "text";
    name.value = raum.name;
    name.addEventListener("change", async () => {
      const { ok } = await vorgang(`Raum ${raum.name}`, () =>
        api.raumUmbenennen(raum.id, name.value.trim())
      );
      // Abgelehnt: das Feld zeigt wieder den Namen, der tatsaechlich gilt.
      if (!ok) name.value = raum.name;
    });

    const hoch = tasteKlein("▲", "Nach oben", stelle === 0, () => verschieben(stelle, -1));
    const runter = tasteKlein("▼", "Nach unten", stelle === raeume.length - 1, () =>
      verschieben(stelle, 1)
    );

    const loeschen = document.createElement("button");
    loeschen.type = "button";
    loeschen.className = "taste";
    loeschen.textContent = "Löschen";
    loeschen.addEventListener("click", async () => {
      const weiter = await rueckfragen(
        `Raum ${raum.name} löschen?`,
        "Die Geräte des Raums bleiben erhalten und stehen danach unter " +
          "„Ohne Raum“.",
        "Löschen"
      );
      if (!weiter) return;
      await vorgang(`Raum ${raum.name}`, () => api.raumLoeschen(raum.id));
    });

    zeile.append(name, hoch, runter, loeschen);
    liste.append(zeile);
  }
}

function tasteKlein(zeichen, beschriftung, gesperrt, handlung) {
  const taste = document.createElement("button");
  taste.type = "button";
  taste.className = "taste taste-klein";
  taste.textContent = zeichen;
  taste.setAttribute("aria-label", beschriftung);
  taste.disabled = gesperrt;
  taste.addEventListener("click", handlung);
  return taste;
}

async function verschieben(stelle, richtung) {
  const ids = raeume.map((raum) => raum.id);
  const ziel = stelle + richtung;
  [ids[stelle], ids[ziel]] = [ids[ziel], ids[stelle]];

  await vorgang("Reihenfolge", () => api.raeumeSortieren(ids));
}

/**
 * Die Geraeteliste, nach Raeumen gegliedert.
 *
 * # Warum gegliedert und nicht flach
 *
 * Weil `geraet.reihenfolge` **je Raum** zaehlt und die Auf/Ab-Tasten deshalb
 * nur innerhalb eines Raums etwas bedeuten. Eine flache Liste mit Pfeilen
 * daran haette an jeder Raumgrenze eine Taste, die nichts tut oder etwas
 * anderes tut als sie verspricht. Nebenbei steht die Liste damit so da wie die
 * Bedienseite — und genau die wird hier eingerichtet.
 *
 * „Ohne Raum" ist eine eigene Gruppe und steht zuletzt, wie dort.
 */
function geraeteZeichnen() {
  const behaelter = document.getElementById("geraete-liste");
  behaelter.replaceChildren();

  const nachRaum = new Map();
  for (const geraet of geraete) {
    const schluessel = geraet.raum === null || geraet.raum === undefined ? "" : geraet.raum;
    if (!nachRaum.has(schluessel)) nachRaum.set(schluessel, []);
    nachRaum.get(schluessel).push(geraet);
  }

  for (const raum of raeume) {
    const eigene = nachRaum.get(raum.id);
    if (eigene && eigene.length > 0) behaelter.append(raumgruppe(raum.name, raum.id, eigene));
  }
  const ohneRaum = nachRaum.get("");
  if (ohneRaum && ohneRaum.length > 0) {
    behaelter.append(raumgruppe("Ohne Raum", null, ohneRaum));
  }
}

function raumgruppe(name, raumId, eigene) {
  const gruppe = document.createElement("section");
  gruppe.className = "raumgruppe";

  const titel = document.createElement("h3");
  titel.className = "raumgruppen-titel";
  titel.textContent = name;

  const liste = document.createElement("ol");
  liste.className = "liste";
  for (const [stelle, geraet] of eigene.entries()) {
    liste.append(geraetezeile(geraet, raumId, stelle, eigene));
  }

  gruppe.append(titel, liste);
  return gruppe;
}

/**
 * Verschiebt ein Geraet um eine Stelle innerhalb seines Raums.
 *
 * Geschickt wird die **ganze** Reihenfolge des Raums und nicht der eine neue
 * Platz: so gibt es keinen Zwischenstand, in dem zwei Geraete dieselbe Stelle
 * haben — dieselbe Regel wie bei den Raeumen.
 */
async function geraetVerschieben(raumId, eigene, stelle, richtung) {
  const ids = eigene.map((geraet) => geraet.id);
  const ziel = stelle + richtung;
  [ids[stelle], ids[ziel]] = [ids[ziel], ids[stelle]];

  await vorgang("Reihenfolge", () => api.geraeteSortieren(raumId, ids));
}

function geraetezeile(geraet, raumId, stelle, eigene) {
  const zeile = document.createElement("li");

  const name = document.createElement("input");
  name.className = "fuellt";
  name.type = "text";
  name.value = geraet.name;
  name.addEventListener("change", async () => {
    const { ok } = await vorgang(geraet.name, () =>
      api.geraetAendern(geraet.id, { name: name.value.trim() })
    );
    if (!ok) name.value = geraet.name;
  });

  const raumwahl = raumauswahl(geraet.raum);
  const vorherigerRaum = raumwahl.value;
  raumwahl.addEventListener("change", async () => {
    const gewaehlt = raumwahl.value === "" ? null : Number(raumwahl.value);
    const { ok } = await vorgang(geraet.name, () =>
      api.geraetAendern(geraet.id, { raum: gewaehlt })
    );
    if (!ok) raumwahl.value = vorherigerRaum;
  });

  const angabe = document.createElement("span");
  angabe.className = "leise";
  angabe.textContent = geraeteangabe(geraet);

  // Die Fahrdauer lässt sich erst **nach** dem Anlegen kennen: man misst sie,
  // indem man den Antrieb einmal von Endlage zu Endlage laufen lässt. Ein
  // Feld, das es nur im Anlegen-Formular gäbe, wäre deshalb keins — man
  // müsste das Gerät löschen und neu anlegen, um eine Messung nachzutragen.
  const grenze = geraet.fahrbar ? abschaltgrenzefeld(geraet) : null;
  const zusatz = geraet.fahrbar ? fahrdauerfeld(geraet) : null;
  const handbetrieb = geraet.fahrbar ? handfeld(geraet) : null;
  // Die Grenzwerte hängen am **Kanal** und nicht am Gerät — sie beschreiben,
  // was der Draht aushält. Sie stehen trotzdem hier, weil hier hinsieht, wer
  // ein Gerät einrichtet: ein Dimmer ohne sie nimmt keinen Wert an, und das
  // fiele sonst erst am nicht reagierenden Licht auf.
  const grenzwerte = geraet.stellbar ? grenzwertfeld(geraet) : null;
  const umrechnung = ARTEN_MIT_UMRECHNUNG.has(geraet.art) ? umrechnungsfeld(geraet) : null;

  // Auf/Ab wie bei den Räumen — und wie dort gesperrt, wo es nicht weitergeht.
  // Die Reihenfolge zählt je Raum: über die Raumgrenze schiebt nicht dieser
  // Pfeil, sondern die Raumauswahl daneben.
  const hoch = tasteKlein("▲", "Nach oben", stelle === 0, () =>
    geraetVerschieben(raumId, eigene, stelle, -1)
  );
  const runter = tasteKlein("▼", "Nach unten", stelle === eigene.length - 1, () =>
    geraetVerschieben(raumId, eigene, stelle, 1)
  );

  const loeschen = document.createElement("button");
  loeschen.type = "button";
  loeschen.className = "taste";
  loeschen.textContent = "Löschen";
  loeschen.addEventListener("click", async () => {
    const weiter = await rueckfragen(
      `${geraet.name} löschen?`,
      "Die Benennung des Kanals bleibt erhalten. Nur das Gerät verschwindet " +
        "von der Bedienseite.",
      "Löschen"
    );
    if (!weiter) return;
    await vorgang(geraet.name, () => api.geraetLoeschen(geraet.id));
  });

  zeile.append(name, raumwahl, angabe);
  if (grenze) zeile.append(grenze);
  if (zusatz) zeile.append(zusatz);
  if (handbetrieb) zeile.append(handbetrieb);
  if (grenzwerte) zeile.append(grenzwerte);
  if (umrechnung) zeile.append(umrechnung);
  zeile.append(hoch, runter, loeschen);
  return zeile;
}

/**
 * Die Grenzwerte eines Analogausgangs, in Prozent seiner Kanaleinheit.
 *
 * # Warum sie hier stehen und trotzdem am Kanal hängen
 *
 * Gespeichert sind sie an der Kanalzeile — sie beschreiben, was am Draht hängt,
 * und ein Umbenennen des Datenpunkts ändert daran nichts. Bedient werden sie
 * hier, weil hier hinsieht, wer ein dimmbares Licht einrichtet.
 *
 * **Ohne sie nimmt der Ausgang keinen Wert an** (Sicherheitsregel 5). Das ist
 * keine Nebenwirkung, sondern die Zusage; deshalb sagt das Feld es, statt es
 * den Bediener am nicht reagierenden Licht herausfinden zu lassen.
 */
function grenzwertfeld(geraet) {
  const adresse = geraet.analog?.adresse;
  const kasten = document.createElement("span");
  kasten.className = "abschaltgrenze";
  kasten.title =
    "Der Bereich, in dem dieser Ausgang stehen darf. Ohne ihn nimmt er " +
    "keinen Wert an. Erzwungen wird er in der Sicherheitsschicht, bei jedem " +
    "Befehl und in jedem Takt.";

  const titel = document.createElement("span");
  titel.className = "leise";
  titel.textContent = "Grenzen";

  const felder = [];
  for (const [stelle, beschriftung] of [
    ["min", "kleinster erlaubter Wert"],
    ["max", "größter erlaubter Wert"],
  ]) {
    const feld = document.createElement("input");
    feld.type = "number";
    feld.min = "0";
    feld.max = "100";
    feld.step = "1";
    feld.inputMode = "numeric";
    feld.autocomplete = "off";
    feld.dataset.stelle = stelle;
    feld.setAttribute("aria-label", `${geraet.name}: ${beschriftung} in Prozent`);
    felder.push(feld);
  }

  const gesetzt = () => {
    const grenzen = geraet.analog?.grenzen;
    felder[0].value = grenzen ? String(Math.round(grenzen.min / 1000)) : "";
    felder[1].value = grenzen ? String(Math.round(grenzen.max / 1000)) : "";
  };
  gesetzt();

  const uebernehmen = async () => {
    const zahlen = felder.map((feld) => feld.value.trim());
    // Beide leer heißt: zurücknehmen. Beide gesetzt heißt: eintragen. Eine
    // halbe Grenze gibt es nicht — sie wäre nach einer Seite offen, ohne daß
    // es jemand hingeschrieben hätte.
    if (zahlen.every((wert) => wert === "")) {
      await vorgang(geraet.name, () => api.kanalGrenzenLoeschen(adresse));
      return;
    }
    const [min, max] = zahlen.map(Number);
    if (!Number.isFinite(min) || !Number.isFinite(max)) {
      melden(`${geraet.name}: beide Grenzen zusammen oder keine.`, "fehler");
      gesetzt();
      return;
    }
    const { ok } = await vorgang(geraet.name, () =>
      api.kanalGrenzenSetzen(adresse, Math.round(min * 1000), Math.round(max * 1000))
    );
    if (!ok) gesetzt();
  };

  for (const feld of felder) feld.addEventListener("change", uebernehmen);

  const bis = document.createElement("span");
  bis.className = "leise";
  bis.textContent = "bis";
  const einheit = document.createElement("span");
  einheit.className = "leise";
  einheit.textContent = geraet.analog?.einheit || "%";

  kasten.append(titel, felder[0], bis, felder[1], einheit);
  return kasten;
}

/**
 * Die Umrechnung eines Meßwertgeräts: Rohbereich auf Anzeigebereich.
 *
 * Vier Zahlen und eine Einheit — ein Windgeber liefert 0–10 V und meint
 * 0–30 m/s. Übernommen wird der **ganze Satz**: eine halbe Umrechnung wäre
 * nach einer Seite offen.
 *
 * Daneben steht, woher die Zahlen stammen und seit wann. Wer 0–10 V auf
 * 0–30 m/s abbildet, hat sie entweder im Datenblatt gelesen oder geschätzt,
 * und in zwei Jahren steht die Frage im Raum — dieselbe Auskunft wie bei der
 * Fahrdauer eines Antriebs.
 */
function umrechnungsfeld(geraet) {
  const kasten = document.createElement("span");
  kasten.className = "abschaltgrenze";
  kasten.title =
    "Welcher Rohbereich welchem Anzeigebereich entspricht. Der Rohwert steht " +
    "in der Einheit des Kanals, der Anzeigewert in der, die hier eingetragen " +
    "wird.";

  const titel = document.createElement("span");
  titel.className = "leise";
  titel.textContent = "Umrechnung";

  const zahlen = {};
  for (const [stelle, beschriftung] of [
    ["roh_min", "Rohwert unten"],
    ["roh_max", "Rohwert oben"],
    ["anzeige_min", "Anzeigewert unten"],
    ["anzeige_max", "Anzeigewert oben"],
  ]) {
    const feld = document.createElement("input");
    feld.type = "number";
    feld.step = "any";
    feld.inputMode = "decimal";
    feld.autocomplete = "off";
    feld.setAttribute("aria-label", `${geraet.name}: ${beschriftung}`);
    zahlen[stelle] = feld;
  }

  const einheit = document.createElement("input");
  einheit.type = "text";
  einheit.className = "kurz";
  einheit.autocomplete = "off";
  einheit.placeholder = "m/s";
  einheit.setAttribute("aria-label", `${geraet.name}: Anzeigeeinheit`);

  const herkunft = document.createElement("span");
  herkunft.className = "leise";

  const gesetzt = () => {
    const wert = geraet.analog?.umrechnung;
    for (const stelle of Object.keys(zahlen)) {
      zahlen[stelle].value = wert ? String(wert[stelle] / 1000) : "";
    }
    einheit.value = geraet.analog?.anzeige_einheit || "";
    herkunft.textContent = wert
      ? `${wert.herkunft === "gemessen" ? "gemessen" : "eingetragen"}${
          wert.seit ? ` am ${wert.seit}` : ""
        }`
      : "";
  };
  gesetzt();

  const uebernehmen = async () => {
    const eingaben = Object.entries(zahlen).map(([stelle, feld]) => [
      stelle,
      feld.value.trim(),
    ]);
    if (eingaben.every(([, wert]) => wert === "") && einheit.value.trim() === "") {
      await vorgang(geraet.name, () => api.umrechnungLoeschen(geraet.id));
      return;
    }
    if (eingaben.some(([, wert]) => wert === "" || !Number.isFinite(Number(wert)))) {
      melden(`${geraet.name}: alle vier Zahlen zusammen oder keine.`, "fehler");
      return;
    }

    const umrechnung = { einheit: einheit.value.trim() };
    for (const [stelle, wert] of eingaben) {
      umrechnung[stelle] = Math.round(Number(wert) * 1000);
    }
    const { ok } = await vorgang(geraet.name, () =>
      api.umrechnungSetzen(geraet.id, umrechnung)
    );
    if (!ok) gesetzt();
  };

  for (const feld of [...Object.values(zahlen), einheit]) {
    feld.addEventListener("change", uebernehmen);
  }

  const bis = () => {
    const wort = document.createElement("span");
    wort.className = "leise";
    wort.textContent = "bis";
    return wort;
  };
  const ergibt = document.createElement("span");
  ergibt.className = "leise";
  ergibt.textContent = "ergibt";

  kasten.append(
    titel,
    zahlen.roh_min,
    bis(),
    zahlen.roh_max,
    ergibt,
    zahlen.anzeige_min,
    bis(),
    zahlen.anzeige_max,
    einheit,
    herkunft
  );
  return kasten;
}

// ----- Gruppen ---------------------------------------------------------------

/**
 * Sagt, was eine Gruppe gemeinsam kann — und wenn nichts, warum nicht.
 *
 * Gemeinsam bedienbar ist nur, was **alle** Mitglieder können. Die Alternative
 * wäre eine Taste, die für die Hälfte der Gruppe lautlos nichts tut, und das
 * ist schlechter als keine Taste. Der Satz steht deshalb an der Zeile: eine
 * gemischte Gruppe sieht sonst aus wie eine kaputte.
 */
function gruppenangabe(gruppe) {
  const anzahl = gruppe.mitglieder.length;
  if (anzahl === 0) return "keine Mitglieder";
  const geraete = anzahl === 1 ? "1 Gerät" : `${anzahl} Geräte`;
  if (gruppe.schaltbar) return `${geraete} · schaltbar`;
  if (gruppe.fahrbar) return `${geraete} · fahrbar`;
  return `${geraete} · gemischt, gemeinsam bedienbar ist nichts`;
}

function gruppenZeichnen() {
  const liste = document.getElementById("gruppen-liste");
  liste.replaceChildren();

  for (const [stelle, gruppe] of gruppen.entries()) {
    const zeile = document.createElement("li");

    const name = document.createElement("input");
    name.className = "fuellt";
    name.type = "text";
    name.value = gruppe.name;
    name.addEventListener("change", async () => {
      const { ok } = await vorgang(`Gruppe ${gruppe.name}`, () =>
        api.gruppeUmbenennen(gruppe.id, name.value.trim())
      );
      if (!ok) name.value = gruppe.name;
    });

    const angabe = document.createElement("span");
    angabe.className = "leise";
    angabe.textContent = gruppenangabe(gruppe);

    const hoch = tasteKlein("▲", "Nach oben", stelle === 0, () => gruppeVerschieben(stelle, -1));
    const runter = tasteKlein("▼", "Nach unten", stelle === gruppen.length - 1, () =>
      gruppeVerschieben(stelle, 1)
    );

    const loeschen = document.createElement("button");
    loeschen.type = "button";
    loeschen.className = "taste";
    loeschen.textContent = "Löschen";
    loeschen.addEventListener("click", async () => {
      const weiter = await rueckfragen(
        `Gruppe ${gruppe.name} löschen?`,
        "Die Geräte bleiben erhalten — eine Gruppe ist eine Zusammenstellung " +
          "und kein Besitz.",
        "Löschen"
      );
      if (!weiter) return;
      await vorgang(`Gruppe ${gruppe.name}`, () => api.gruppeLoeschen(gruppe.id));
    });

    zeile.append(name, angabe, hoch, runter, loeschen, mitgliederwahl(gruppe));
    liste.append(zeile);
  }
}

async function gruppeVerschieben(stelle, richtung) {
  const ids = gruppen.map((gruppe) => gruppe.id);
  const ziel = stelle + richtung;
  [ids[stelle], ids[ziel]] = [ids[ziel], ids[stelle]];

  await vorgang("Reihenfolge", () => api.gruppenSortieren(ids));
}

/**
 * Die Mitglieder als Ankreuzliste, nach Räumen gegliedert.
 *
 * # Warum der ganze Satz auf einmal geht
 *
 * Weil der Nutzer den ganzen Satz sieht und ihn bestätigt. Ein Haken je Vorgang
 * hieße, dass ein abgebrochenes Umhaken die Gruppe halb geändert stehen ließe —
 * und wer fünf Geräte umhängt, hätte fünf Meldungen im Stapel.
 */
function mitgliederwahl(gruppe) {
  const kasten = document.createElement("div");
  kasten.className = "mitgliederwahl";

  const drin = new Set(gruppe.mitglieder.map((mitglied) => mitglied.id));

  const nachRaum = new Map();
  for (const geraet of geraete) {
    const schluessel = geraet.raum === null || geraet.raum === undefined ? "" : geraet.raum;
    if (!nachRaum.has(schluessel)) nachRaum.set(schluessel, []);
    nachRaum.get(schluessel).push(geraet);
  }

  const gruppenkasten = (titel, eigene) => {
    const teil = document.createElement("fieldset");
    teil.className = "mitgliedergruppe";
    const beschriftung = document.createElement("legend");
    beschriftung.textContent = titel;
    teil.append(beschriftung);

    for (const geraet of eigene) {
      const haken = document.createElement("label");
      haken.className = "mitglied";
      const kasten = document.createElement("input");
      kasten.type = "checkbox";
      kasten.value = String(geraet.id);
      kasten.checked = drin.has(geraet.id);
      const text = document.createElement("span");
      text.textContent = geraet.name;
      haken.append(kasten, text);
      teil.append(haken);
    }
    return teil;
  };

  for (const raum of raeume) {
    const eigene = nachRaum.get(raum.id);
    if (eigene && eigene.length > 0) kasten.append(gruppenkasten(raum.name, eigene));
  }
  const ohneRaum = nachRaum.get("");
  if (ohneRaum && ohneRaum.length > 0) kasten.append(gruppenkasten("Ohne Raum", ohneRaum));

  if (geraete.length === 0) {
    const leer = document.createElement("p");
    leer.className = "leise";
    leer.textContent = "Noch keine Geräte, die sich zusammenfassen ließen.";
    kasten.append(leer);
    return kasten;
  }

  const uebernehmen = document.createElement("button");
  uebernehmen.type = "button";
  uebernehmen.className = "taste";
  uebernehmen.textContent = "Übernehmen";
  uebernehmen.addEventListener("click", async () => {
    const gewaehlt = [...kasten.querySelectorAll("input:checked")].map((feld) =>
      Number(feld.value)
    );
    await vorgang(`Gruppe ${gruppe.name}`, () => api.gruppeMitglieder(gruppe.id, gewaehlt));
  });
  kasten.append(uebernehmen);

  return kasten;
}

// ----- Szenen ----------------------------------------------------------------

function szenenangabe(szene) {
  const anzahl = szene.schritte.length;
  if (anzahl === 0) return "keine Ziele";
  return anzahl === 1 ? "1 Ziel" : `${anzahl} Ziele`;
}

function szenenZeichnen() {
  const liste = document.getElementById("szenen-liste");
  liste.replaceChildren();

  for (const [stelle, szene] of szenen.entries()) {
    const zeile = document.createElement("li");

    const name = document.createElement("input");
    name.className = "fuellt";
    name.type = "text";
    name.value = szene.name;
    name.addEventListener("change", async () => {
      const { ok } = await vorgang(`Szene ${szene.name}`, () =>
        api.szeneUmbenennen(szene.id, name.value.trim())
      );
      if (!ok) name.value = szene.name;
    });

    const angabe = document.createElement("span");
    angabe.className = "leise";
    angabe.textContent = szenenangabe(szene);

    const hoch = tasteKlein("▲", "Nach oben", stelle === 0, () => szeneVerschieben(stelle, -1));
    const runter = tasteKlein("▼", "Nach unten", stelle === szenen.length - 1, () =>
      szeneVerschieben(stelle, 1)
    );

    const loeschen = document.createElement("button");
    loeschen.type = "button";
    loeschen.className = "taste";
    loeschen.textContent = "Löschen";
    loeschen.addEventListener("click", async () => {
      const weiter = await rueckfragen(
        `Szene ${szene.name} löschen?`,
        "Die Geräte bleiben erhalten — eine Szene hält nur Zielzustände fest.",
        "Löschen"
      );
      if (!weiter) return;
      await vorgang(`Szene ${szene.name}`, () => api.szeneLoeschen(szene.id));
    });

    zeile.append(name, angabe, hoch, runter, loeschen, zielwahl(szene));
    liste.append(zeile);
  }
}

async function szeneVerschieben(stelle, richtung) {
  const ids = szenen.map((szene) => szene.id);
  const ziel = stelle + richtung;
  [ids[stelle], ids[ziel]] = [ids[ziel], ids[stelle]];

  await vorgang("Reihenfolge", () => api.szenenSortieren(ids));
}

/**
 * Die Ziele einer Szene, nach Räumen gegliedert.
 *
 * # Warum jedes Gerät drei Zustände hat und nicht zwei
 *
 * „Nicht in der Szene" ist etwas anderes als „aus". Eine Szene stellt her, was
 * in ihr steht, und rührt den Rest nicht an — „Fernsehen" soll die Stehlampe
 * anmachen und den Rollladen fahren, aber das Licht im Bad nicht anfassen.
 * Ohne diesen dritten Zustand müsste jede Szene das ganze Haus beschreiben.
 *
 * Beim Licht ist die Wahl deshalb dreiteilig, beim Antrieb ein Haken plus
 * Prozentfeld. Der Antrieb bekommt kein „an/aus": er kennt keins.
 */
function zielwahl(szene) {
  const kasten = document.createElement("div");
  kasten.className = "zielwahl";

  const gesetzt = new Map(szene.schritte.map((schritt) => [schritt.geraet_id, schritt]));

  const nachRaum = new Map();
  for (const geraet of geraete) {
    // Ein Sensor hat kein Ziel: er meldet, er wird nicht gestellt.
    if (!geraet.schaltbar && !geraet.fahrbar) continue;
    const schluessel = geraet.raum === null || geraet.raum === undefined ? "" : geraet.raum;
    if (!nachRaum.has(schluessel)) nachRaum.set(schluessel, []);
    nachRaum.get(schluessel).push(geraet);
  }

  const raumkasten = (titel, eigene) => {
    const teil = document.createElement("fieldset");
    teil.className = "mitgliedergruppe";
    const beschriftung = document.createElement("legend");
    beschriftung.textContent = titel;
    teil.append(beschriftung);
    for (const geraet of eigene) teil.append(zielzeile(geraet, gesetzt.get(geraet.id)));
    return teil;
  };

  for (const raum of raeume) {
    const eigene = nachRaum.get(raum.id);
    if (eigene && eigene.length > 0) kasten.append(raumkasten(raum.name, eigene));
  }
  const ohneRaum = nachRaum.get("");
  if (ohneRaum && ohneRaum.length > 0) kasten.append(raumkasten("Ohne Raum", ohneRaum));

  if (nachRaum.size === 0) {
    const leer = document.createElement("p");
    leer.className = "leise";
    leer.textContent = "Noch keine Geräte, für die sich ein Ziel setzen ließe.";
    kasten.append(leer);
    return kasten;
  }

  // „Einlesen" und nicht „Ist-Zustand übernehmen": daneben steht „Übernehmen",
  // und von zwei Tasten mit demselben Wort speichert nur eine. Am Panel liest
  // das niemand richtig.
  const einlesen = document.createElement("button");
  einlesen.type = "button";
  einlesen.className = "taste";
  einlesen.textContent = "Ist-Zustand einlesen";
  einlesen.title =
    "Trägt ein, was das Haus gerade tut. Geräte mit unbekanntem Zustand bleiben, wie sie stehen.";
  einlesen.addEventListener("click", () => istzustandEinlesen(kasten, szene));
  kasten.append(einlesen);

  const uebernehmen = document.createElement("button");
  uebernehmen.type = "button";
  uebernehmen.className = "taste";
  uebernehmen.textContent = "Übernehmen";
  uebernehmen.addEventListener("click", async () => {
    const schritte = [];
    for (const zeile of kasten.querySelectorAll(".zielzeile")) {
      const geraetId = Number(zeile.dataset.geraet);
      const art = zeile.dataset.art;
      if (art === "schalten") {
        const wahl = zeile.querySelector("select").value;
        if (wahl === "") continue;
        schritte.push({ geraet_id: geraetId, art: "schalten", wert: wahl === "an" ? 1 : 0 });
      } else {
        if (!zeile.querySelector("input[type=checkbox]").checked) continue;
        const prozent = Number(zeile.querySelector("input[type=number]").value);
        if (!Number.isFinite(prozent) || prozent < 0 || prozent > 100) {
          melden(`Szene ${szene.name}: die Position muss zwischen 0 und 100 % liegen.`, "fehler");
          return;
        }
        schritte.push({ geraet_id: geraetId, art: "position", wert: Math.round(prozent) });
      }
    }
    await vorgang(`Szene ${szene.name}`, () => api.szeneSchritte(szene.id, schritte));
  });
  kasten.append(uebernehmen);

  return kasten;
}

function zielzeile(geraet, schritt) {
  const zeile = document.createElement("div");
  zeile.className = "zielzeile mitglied";
  zeile.dataset.geraet = String(geraet.id);
  zeile.dataset.art = geraet.fahrbar ? "position" : "schalten";

  const name = document.createElement("span");
  name.className = "fuellt";
  name.textContent = geraet.name;

  if (geraet.fahrbar) {
    // Ein Haken statt eines dritten Eintrags in einer Liste: „in der Szene"
    // und „auf welche Position" sind zwei Angaben, und beide gehören sichtbar.
    const haken = document.createElement("input");
    haken.type = "checkbox";
    haken.checked = schritt !== undefined;
    haken.setAttribute("aria-label", `${geraet.name} in dieser Szene`);

    const feld = document.createElement("input");
    feld.type = "number";
    feld.min = "0";
    feld.max = "100";
    feld.step = "1";
    feld.inputMode = "numeric";
    feld.autocomplete = "off";
    feld.className = "zielprozent";
    // Der gespeicherte Wert steht in Promille; angezeigt wird Prozent, wie
    // überall in der Oberfläche.
    feld.value = schritt ? String(Math.round(schritt.wert / 10)) : "";
    feld.placeholder = "0–100";
    feld.setAttribute("aria-label", `${geraet.name}: Zielposition in Prozent`);

    const einheit = document.createElement("span");
    einheit.className = "leise";
    einheit.textContent = "%";

    zeile.append(haken, name, feld, einheit);
    return zeile;
  }

  const wahl = document.createElement("select");
  for (const [wert, text] of [
    ["", "nicht in der Szene"],
    ["an", "an"],
    ["aus", "aus"],
  ]) {
    const eintrag = document.createElement("option");
    eintrag.value = wert;
    eintrag.textContent = text;
    wahl.append(eintrag);
  }
  wahl.value = schritt === undefined ? "" : schritt.wert === 0 ? "aus" : "an";
  wahl.setAttribute("aria-label", `${geraet.name}: Ziel in dieser Szene`);

  zeile.append(name, wahl);
  return zeile;
}

/**
 * Was der Ist-Zustand für ein Gerät hergibt — ein Ziel oder einen Grund.
 *
 * # Warum eine unbekannte Position kein Ziel wird
 *
 * Weil eine erfundene Zahl echt aussieht und falsch ist. Trüge ich hier 0 %
 * oder 50 % ein, stünde in der Szene ein Ziel, das niemand gewählt hat — und
 * beim nächsten Abruf führe der Rollladen dorthin. Dieselbe Überlegung, aus
 * der `fahrdauer_ms` NULL sein darf statt gerechnet zu werden: keine
 * erfundenen Werte.
 *
 * Dafür gibt es den dritten Zustand schon. **„Nicht in der Szene" heißt genau
 * „rühr das nicht an"**, und das ist die Aussage, die stimmt, solange niemand
 * weiß, wo der Behang steht.
 *
 * Der Grund wird zurückgegeben und nicht verschluckt: wer einliest und
 * hinterher zwei Geräte vermisst, soll nicht raten müssen, warum.
 */
export function szenenziel(geraet, lage) {
  if (geraet.fahrbar) {
    if (!geraet.antrieb) return { grund: "kein Antrieb zugeordnet" };

    const prozent = lage.position_prozent;
    if (!Number.isFinite(prozent)) {
      // Der konkrete Grund, nicht „unbekannt": das eine geht mit der nächsten
      // Referenzfahrt weg, das andere erst, wenn jemand misst, und das dritte
      // gar nicht, weil nichts kaputt ist. Wer einliest und hinterher zwei
      // Geräte vermisst, soll nicht raten müssen, was zu tun ist.
      return {
        grund: positionsgrundtext(lage.position_grund ?? geraet.position_grund, gestartetAm),
      };
    }
    return { art: "position", prozent: Math.round(prozent) };
  }

  if (!(geraet.datenpunkte || {}).schalten) return { grund: "kein Datenpunkt zugeordnet" };
  if (!geraet.verfuegbar) return { grund: "Klemme fehlt" };
  // `null` heißt „nie gemeldet" und ist etwas anderes als „aus".
  if (typeof lage.wert !== "boolean") return { grund: "nie gemeldet" };

  return { art: "schalten", an: lage.wert };
}

/**
 * Trägt in die Zielwahl ein, was das Haus gerade tut.
 *
 * # Warum das nur füllt und nicht speichert
 *
 * Weil eine Szene als **ganzer Satz** übernommen wird, wie die Mitglieder
 * einer Gruppe: der Nutzer sieht alles und bestätigt, was danach gelten soll.
 * Einlesen ist ein Vorschlag; er kann danach einzelne Ziele ändern oder ganz
 * weggehen, und nichts ist passiert.
 *
 * # Warum Übergangenes stehen bleibt
 *
 * Einlesen füllt auf, es setzt nicht zurück. Ein Ziel zu löschen, weil gerade
 * eine Klemme im Keller aus ist, nähme dem Nutzer eine bewusste Eingabe weg —
 * und zwar genau die, die er nicht wiederherstellen kann, weil er den Wert
 * nirgends mehr ablesen kann.
 */
function istzustandEinlesen(kasten, szene) {
  if (!verbunden()) {
    // Ohne Verbindung sind alle Werte veraltet. Das ist eine Auskunft und
    // nicht dreißig — jedes Gerät einzeln zu bemängeln verdeckte sie nur.
    melden(
      `Szene ${szene.name}: keine Verbindung zur Anlage — der Ist-Zustand ist unbekannt.`,
      "fehler"
    );
    return;
  }

  let gesetzt = 0;
  const uebergangen = [];

  for (const zeile of kasten.querySelectorAll(".zielzeile")) {
    const geraet = geraete.find((eintrag) => eintrag.id === Number(zeile.dataset.geraet));
    if (!geraet) continue;

    const stand = geraet.antrieb ? antriebsstand(geraet.antrieb) : null;
    const ziel = szenenziel(geraet, {
      // Der Live-Wert und nicht der aus der Geräteliste: die steht im Kiosk
      // tagelang, und „Ist-Zustand" heißt jetzt und nicht beim letzten Laden.
      wert: wert((geraet.datenpunkte || {}).schalten),
      position_prozent: stand ? stand.position_prozent : null,
      position_grund: stand ? stand.position_grund : null,
    });

    if (ziel.grund) {
      uebergangen.push(`„${geraet.name}" (${ziel.grund})`);
      continue;
    }

    if (ziel.art === "position") {
      zeile.querySelector("input[type=checkbox]").checked = true;
      zeile.querySelector("input[type=number]").value = String(ziel.prozent);
    } else {
      zeile.querySelector("select").value = ziel.an ? "an" : "aus";
    }
    gesetzt += 1;
  }

  const teile = [`Ist-Zustand eingelesen: ${gesetzt} Ziele gesetzt`];
  if (uebergangen.length > 0) {
    // Drei Namen genügen. Eine Meldung, die dreißig Geräte aufzählt, liest am
    // Panel niemand, und die Zahl davor sagt schon, wie groß es ist.
    const genannt = uebergangen.slice(0, 3).join(", ");
    const rest = uebergangen.length - 3;
    teile.push(
      `${uebergangen.length} übergangen: ${genannt}${rest > 0 ? ` und ${rest} weitere` : ""}`
    );
  }

  // Ein Hinweis und keine Fehlermeldung, auch mit Übergangenem: dass ein nie
  // referenzierter Antrieb kein Ziel hergibt, ist das vorgesehene Verhalten
  // und nicht der Fehlschlag des Einlesens. Rot für den Normalfall lehrt nur,
  // Rot zu übersehen.
  melden(`${teile.join(", ")}. Noch nichts gespeichert — „Übernehmen" schreibt den Satz fest.`);
}

/**
 * Das Eingabefeld für die Abschaltgrenze eines Antriebs.
 *
 * # Warum sie sich nachträglich ändern lassen muss
 *
 * Weil der richtige Wert erst feststeht, wenn die Fahrdauer gemessen ist: die
 * Grenze gehört über sie, mit Zuschlag. Beim Anlegen weiß das noch niemand,
 * und die Vorgabe von zwei Minuten ist absichtlich großzügig. Wäre das Feld
 * nur im Anlegen-Formular, müsste man das Gerät löschen und neu anlegen, um
 * eine zu knappe Grenze zu weiten — und verlöre dabei Raum und Verknüpfungen.
 *
 * Ganze Sekunden genügen: die Abschaltgrenze ist eine grobe Grenze gegen den
 * Dauerlauf, keine Einstellung, an der etwas hängt. Zu klein weist der
 * Stimmigkeitstrichter ab.
 */
function abschaltgrenzefeld(geraet) {
  const kasten = document.createElement("label");
  kasten.className = "abschaltgrenze";
  kasten.title =
    "Höchstdauer einer Fahrt, in Sekunden. Eine Grenze gegen den hängenden " +
    "Fahrbefehl — sie gehört über die Fahrdauer und darf im Alltag nie greifen.";

  const titel = document.createElement("span");
  titel.className = "leise";
  titel.textContent = "Abschaltgrenze";

  const feld = document.createElement("input");
  feld.type = "number";
  feld.min = "1";
  feld.step = "1";
  feld.inputMode = "numeric";
  feld.autocomplete = "off";
  feld.setAttribute("aria-label", `${geraet.name}: Abschaltgrenze in Sekunden`);

  const einheit = document.createElement("span");
  einheit.className = "leise";
  einheit.textContent = "s";

  const gesetzt = () =>
    Number.isFinite(geraet.abschaltgrenze_ms)
      ? String(Math.round(geraet.abschaltgrenze_ms / 1000))
      : "";
  feld.value = gesetzt();

  feld.addEventListener("change", async () => {
    const sekunden = Number(feld.value.trim());
    // Anders als bei der Fahrdauer gibt es hier kein „nicht gesetzt": eine
    // Fahrt ohne Grenze wäre eine Sicherheitsregel weniger.
    if (!Number.isFinite(sekunden) || sekunden <= 0) {
      melden(`${geraet.name}: die Abschaltgrenze muss größer als null sein.`, "fehler");
      feld.value = gesetzt();
      return;
    }

    const { ok } = await vorgang(geraet.name, () =>
      api.geraetAendern(geraet.id, { abschaltgrenze_ms: Math.round(sekunden * 1000) })
    );
    if (!ok) feld.value = gesetzt();
  });

  kasten.append(titel, feld, einheit);
  return kasten;
}

/**
 * Woher die Fahrdauer stammt und seit wann — „gemessen am 14.08."
 *
 * # Wozu das dasteht
 *
 * Eine Fahrdauer ist eine Zahl, der man nicht ansieht, wie sie zustande kam.
 * Mit dem geführten Ablauf gemessen ist sie auf eine halbe Sekunde genau; von
 * Hand eingetragen ist sie oft geschätzt. In einem Jahr weiß sonst niemand
 * mehr, welche von beiden dastand, und wer dann einer schlechten Position
 * nachgeht, fängt bei der Frage an, ob je gemessen wurde.
 *
 * # Warum „von Hand eingetragen" und nicht „von Hand"
 *
 * Weil in derselben Zeile der Haken „von Hand verstellbar" steht. Der meint
 * die Handkurbel am Behang, nicht die Tastatur. Zwei „von Hand" nebeneinander
 * liest niemand richtig.
 */
function herkunftsangabe(geraet) {
  const angabe = document.createElement("span");
  angabe.className = "fahrdauer-herkunft";

  const wortlaut = {
    gemessen: "gemessen",
    hand: "von Hand eingetragen",
  }[geraet.fahrdauer_herkunft];

  if (!wortlaut) {
    // Eine Anlage, die älter ist als diese Angabe. Geraten wird nichts: eine
    // erfundene Herkunft beantwortete genau die Frage falsch, für die sie da
    // ist. Beim nächsten Messen oder Eintragen steht es richtig da.
    angabe.textContent = "· Herkunft unbekannt";
    angabe.title =
      "Diese Fahrdauer stammt aus einer Zeit, in der die Anlage noch nicht " +
      "festhielt, woher ein Wert kommt. Messen oder neu eintragen klärt es.";
    return angabe;
  }

  const tag = datumKurz(geraet.fahrdauer_seit);
  angabe.textContent = tag ? `· ${wortlaut} am ${tag}` : `· ${wortlaut}`;
  return angabe;
}

/**
 * `2026-08-14` wird zu `14.08.` — und zu `14.08.2025`, wenn es ein anderes
 * Jahr war.
 *
 * Die Jahreszahl nur dann, weil sie sonst jede Zeile länger macht, ohne etwas
 * zu sagen. Sie wegzulassen, wenn sie zählt, wäre allerdings der schlimmere
 * Fehler: „gemessen am 14.08." an einem fünf Jahre alten Wert liest sich wie
 * neulich, und genau davor soll die Angabe schützen.
 */
export function datumKurz(iso) {
  const treffer = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso || "");
  if (!treffer) return null;
  const [, jahr, monat, tag] = treffer;
  const dieses = String(new Date().getFullYear());
  return jahr === dieses ? `${tag}.${monat}.` : `${tag}.${monat}.${jahr}`;
}

/**
 * Das Eingabefeld für die gemessene Fahrdauer eines Antriebs.
 *
 * Leer heißt **nicht gemessen**, und das ist etwas anderes als null: ohne
 * Fahrdauer gibt es keine Position, nur die Endlagen sind anfahrbar, und die
 * Kachel zeigt dauerhaft „unbekannt". Damit niemand rätselt, warum, steht der
 * Grund daneben statt in der Dokumentation.
 *
 * Das Feld lässt sich auch wieder **leeren**: eine falsch gemessene Fahrdauer
 * ist schlimmer als gar keine, weil sie eine Position erzeugt, die echt
 * aussieht und falsch ist.
 */
function fahrdauerfeld(geraet) {
  const kasten = document.createElement("label");
  kasten.className = "fahrdauer";
  kasten.title = "Gemessene Fahrdauer von Endlage zu Endlage, in Sekunden";

  // Eine nackte Zahl neben dem Namen sagt niemandem, was sie bedeutet — und
  // ein Platzhalter verschwindet genau dann, wenn ein Wert dasteht. Die
  // Beschriftung bleibt deshalb sichtbar.
  const titel = document.createElement("span");
  titel.className = "leise";
  titel.textContent = "Fahrdauer";

  const feld = document.createElement("input");
  feld.type = "number";
  feld.min = "0.1";
  // Eine Nachkommastelle, weil die Messung eine liefert: 12,5 s auf ganze
  // Sekunden gerundet wäre eine halbe Sekunde erfunden, und die Fahrdauer ist
  // der Nenner der Positionsschätzung.
  feld.step = "0.1";
  feld.inputMode = "decimal";
  feld.autocomplete = "off";
  feld.placeholder = "—";
  feld.setAttribute("aria-label", `${geraet.name}: Fahrdauer in Sekunden`);

  const einheit = document.createElement("span");
  einheit.className = "leise";
  einheit.textContent = "s";
  const gemessen = Number.isFinite(geraet.fahrdauer_ms);
  const gesetzt = () => (gemessen ? String(geraet.fahrdauer_ms / 1000) : "");
  feld.value = gesetzt();

  feld.addEventListener("change", async () => {
    const roh = feld.value.trim();
    // Leer heißt ausdrücklich „doch nicht gemessen" — `null`, nicht
    // „unverändert". Deshalb das doppelte Optional in der API.
    const fahrdauer_ms = roh === "" ? null : Math.round(Number(roh) * 1000);
    if (fahrdauer_ms !== null && (!Number.isFinite(fahrdauer_ms) || fahrdauer_ms <= 0)) {
      melden(`${geraet.name}: die Fahrdauer muss größer als null sein.`, "fehler");
      feld.value = gesetzt();
      return;
    }

    // Hier wird getippt, nicht gemessen — und das wird auch so festgehalten.
    // Ohne die Angabe stünde nach einer Korrektur von Hand weiter „gemessen"
    // da, und das wäre die eine Auskunft, für die es die Herkunft gibt.
    const { ok } = await vorgang(geraet.name, () =>
      api.geraetAendern(geraet.id, { fahrdauer_ms, fahrdauer_herkunft: "hand" })
    );
    if (!ok) feld.value = gesetzt();
  });

  kasten.append(titel, feld, einheit);

  if (gemessen) kasten.append(herkunftsangabe(geraet));

  if (!gemessen) {
    // Kurz, damit die Zeile nicht umbricht; das Ganze steht im `title`.
    const hinweis = document.createElement("span");
    hinweis.className = "fahrdauer-fehlt";
    hinweis.textContent = "Position unbekannt";
    hinweis.title =
      "Ohne gemessene Fahrdauer gibt es keine Position. Der Antrieb fährt " +
      "normal, aber nur die Endlagen sind anfahrbar.";
    kasten.append(hinweis);
  }

  return kasten;
}

/**
 * Der Schalter „von Hand verstellbar" eines Antriebs.
 *
 * # Warum das der Nutzer sagen muss
 *
 * Weil es an der Installation hängt und nicht am Gerätetyp. Ein Rollladen mit
 * Handkurbel und einer ohne sind dieselbe Art; nur beim zweiten weiß die
 * Steuerung nach einem Neustart noch, wo der Behang steht — niemand kann ihn
 * zwischendurch bewegt haben, ohne ihn abzuklemmen.
 *
 * # Warum die Vorgabe „ja" ist
 *
 * Sie ist die sichere Seite. Wer von Hand verstellen kann, hat nach einem
 * Neustart eine unbekannte Position, und das ist die Aussage, die stimmt,
 * solange niemand das Gegenteil versichert hat. Der Haken wird deshalb
 * **abgewählt** — bewusst, bei der Einrichtung.
 */
function handfeld(geraet) {
  const kasten = document.createElement("label");
  kasten.className = "handbetrieb";
  kasten.title =
    "Lässt sich dieser Antrieb auch ohne die Steuerung bewegen — mit einer " +
    "Handkurbel etwa? Wenn nicht, merkt sich die Anlage seine Position über " +
    "einen Neustart hinweg.";

  const feld = document.createElement("input");
  feld.type = "checkbox";
  feld.checked = geraet.von_hand_verstellbar !== false;
  feld.setAttribute("aria-label", `${geraet.name}: von Hand verstellbar`);

  const titel = document.createElement("span");
  titel.className = "leise";
  titel.textContent = "von Hand verstellbar";

  feld.addEventListener("change", async () => {
    const gewaehlt = feld.checked;
    const { ok } = await vorgang(geraet.name, () =>
      api.geraetAendern(geraet.id, { von_hand_verstellbar: gewaehlt })
    );
    if (!ok) feld.checked = !gewaehlt;
  });

  kasten.append(feld, titel);
  return kasten;
}

/**
 * Die Zeile unter dem Namen in der Geraeteliste.
 *
 * Bei einem Antrieb muss dastehen, **welcher** Kanal welche Richtung faehrt:
 * „auf: … · ab: …". Die blosse Aufzaehlung beider Namen liesse den Nutzer
 * raten, und wer die Richtungen vertauscht verkabelt hat, sieht es sonst erst
 * an der Wand.
 */
function geraeteangabe(geraet) {
  const rollen = geraet.datenpunkte || {};
  const punkte = geraet.fahrbar
    ? ["auf", "ab"]
        .filter((rolle) => rollen[rolle])
        .map((rolle) => `${rolle}: ${rollen[rolle]}`)
        .join(" · ")
    : Object.values(rollen).join(", ");

  // Die Abschaltgrenze stand hier einmal als Text. Sie steht jetzt in ihrem
  // eigenen Feld daneben — zweimal dieselbe Zahl in einer Zeile, einmal
  // änderbar und einmal nicht, wäre ein Rätsel statt einer Auskunft.
  const teile = [geraet.art, punkte];
  if (!geraet.verfuegbar) teile.push("nicht am Bus");
  return teile.filter(Boolean).join(" · ");
}

function raumauswahl(gewaehlt) {
  const auswahl = document.createElement("select");
  const ohne = document.createElement("option");
  ohne.value = "";
  ohne.textContent = "ohne Raum";
  auswahl.append(ohne);

  for (const raum of raeume) {
    const eintrag = document.createElement("option");
    eintrag.value = String(raum.id);
    eintrag.textContent = raum.name;
    auswahl.append(eintrag);
  }
  auswahl.value = gewaehlt === null || gewaehlt === undefined ? "" : String(gewaehlt);
  return auswahl;
}

/** Fuellt die Auswahlfelder im Formular "Geraet anlegen". */
function formularFuellen() {
  const formular = document.getElementById("geraet-anlegen");

  const raumwahl = formular.elements.raum;
  const vorher = raumwahl.value;
  raumwahl.replaceChildren();
  const ohne = document.createElement("option");
  ohne.value = "";
  ohne.textContent = "ohne Raum";
  raumwahl.append(ohne);
  for (const raum of raeume) {
    const eintrag = document.createElement("option");
    eintrag.value = String(raum.id);
    eintrag.textContent = raum.name;
    raumwahl.append(eintrag);
  }
  raumwahl.value = vorher;

  datenpunktwahlFuellen();
  verknuepfungswahlFuellen();
  antriebswahlFuellen();
}

/**
 * Baut je Rolle der gewaehlten Art ein Auswahlfeld.
 *
 * Drei Bedingungen fuer die Datenpunkte, alle von der API vorgegeben: Ein
 * Geraet braucht einen **benannten** Kanal — ein unbenannter ist nur zum
 * Einmessen da. Die Richtung muss zur Rolle passen; eine Lampe an einem Eingang
 * wuerde die API ohnehin ablehnen, hier steht sie gar nicht erst zur Wahl. Und
 * ein Kanal, der schon zu einem **Antrieb** gehoert, ist vergeben: eine Lampe
 * auf einem Fahrausgang bekaeme eine Kachel, die beim Antippen nichts tut.
 *
 * Bei mehreren Rollen kommt eine vierte dazu: derselbe Kanal darf nicht zweimal
 * genommen werden. Ein Antrieb, dessen beide Richtungen auf demselben Ausgang
 * liegen, waere ein Paar auf sich selbst — `Fahrpaare::neu` verwirft es, und
 * der Antrieb stuende still.
 */
function datenpunktwahlFuellen() {
  const formular = document.getElementById("geraet-anlegen");
  const art = formular.elements.art.value;
  const rollen = ROLLEN_JE_ART[art] || [];
  const behaelter = document.getElementById("geraet-datenpunkte");

  // Die bisherige Wahl behalten, soweit sie zur neuen Art noch passt.
  const vorher = new Map();
  for (const feld of behaelter.querySelectorAll("select")) {
    vorher.set(feld.name, feld.value);
  }

  behaelter.replaceChildren();

  for (const { rolle, richtung, art: kanalart, beschriftung } of rollen) {
    const label = document.createElement("label");
    label.className = "feld";
    const titel = document.createElement("span");
    titel.textContent = beschriftung;

    const auswahl = document.createElement("select");
    auswahl.name = `rolle-${rolle}`;
    auswahl.dataset.rolle = rolle;
    auswahl.required = true;

    // Auch nach der **Wertart** gefiltert: eine Rolle verlangt ein Bit oder
    // ein Wort, und der Stimmigkeitstrichter weist die falsche Paarung ohnehin
    // ab. Ein Formular, das sie erst anbietet, ließe den Nutzer in ein 409
    // laufen, das er selbst hätte sehen können.
    const passend = datenpunkte.filter(
      (punkt) =>
        punkt.benannt &&
        punkt.richtung === richtung &&
        (punkt.art || "digital") === kanalart &&
        punkt.verfuegbar &&
        !punkt.antrieb
    );

    if (passend.length === 0) {
      const leer = document.createElement("option");
      leer.value = "";
      const wort = kanalart === "analog" ? "Analog" : "";
      leer.textContent =
        richtung === "ausgang"
          ? `kein benannter ${wort}Ausgang vorhanden — Kanal zuerst benennen`
          : `kein benannter ${wort}Eingang vorhanden — Kanal zuerst benennen`;
      auswahl.append(leer);
    } else {
      for (const punkt of passend) {
        const eintrag = document.createElement("option");
        eintrag.value = punkt.id;
        eintrag.textContent = punkt.bezeichnung ? `${punkt.id} — ${punkt.bezeichnung}` : punkt.id;
        auswahl.append(eintrag);
      }
      const behalten = vorher.get(auswahl.name);
      if (behalten && passend.some((punkt) => punkt.id === behalten)) {
        auswahl.value = behalten;
      }
    }

    auswahl.addEventListener("change", doppelwahlAufloesen);
    label.append(titel, auswahl);
    behaelter.append(label);
  }

  abschaltgrenzefeldZeigen(art);
  doppelwahlAufloesen();
}

/**
 * Sorgt dafuer, dass kein Kanal in zwei Rollen desselben Geraets steht.
 *
 * Statt die Wahl abzuweisen, wird das andere Feld weitergeschoben — der Nutzer
 * hat gerade gesagt, was er will, und soll nicht raten muessen, warum es nicht
 * geht.
 */
function doppelwahlAufloesen() {
  const felder = [...document.querySelectorAll("#geraet-datenpunkte select")];
  if (felder.length < 2) return;

  const belegt = new Set();
  for (const feld of felder) {
    if (belegt.has(feld.value) && feld.value !== "") {
      const frei = [...feld.options].find((eintrag) => !belegt.has(eintrag.value));
      feld.value = frei ? frei.value : "";
    }
    if (feld.value !== "") belegt.add(feld.value);
  }
}

/** Die Abschaltgrenze gibt es nur, wo etwas faehrt. */
function abschaltgrenzefeldZeigen(art) {
  const fahrbar = FAHRBARE_ARTEN.has(art);
  document.getElementById("geraet-abschaltgrenze-feld").hidden = !fahrbar;
  document.getElementById("geraet-fahrdauer-feld").hidden = !fahrbar;
}


// ----- Standort ---------------------------------------------------------------

/**
 * Traegt den Standort ein und zeigt sofort, was daraus wird.
 *
 * Die Probe ist der eigentliche Punkt: zwei vertauschte Zahlen ergeben keinen
 * Fehler, sondern eine Uhrzeit, und die sieht echt aus. Wer daneben liest, wann
 * hier die Sonne aufgeht, erkennt einen Zahlendreher sofort.
 */
function standortZeichnen() {
  const feld = document.querySelector("#standort-form input[name=koordinaten]");
  const probe = document.getElementById("standort-probe");
  if (!feld || !probe) return;

  if (standort && typeof standort.breite === "number") {
    // Nur fuellen, wenn niemand gerade tippt — sonst springt die Eingabe unter
    // dem Finger zurueck.
    if (document.activeElement !== feld) {
      feld.value = `${standort.breite}, ${standort.laenge}`;
    }
  }

  const zeilen = [];
  if (standort && typeof standort.breite === "number") {
    zeilen.push(zeitplantexte.koordinatentext(standort.breite, standort.laenge));
  } else {
    zeilen.push("Noch kein Standort — ohne ihn gibt es keine Sonnenzeiten.");
  }
  if (standort && standort.sonne) {
    zeilen.push(
      `Heute: Sonnenaufgang ${standort.sonne.aufgang}, Sonnenuntergang ${standort.sonne.untergang}`
    );
  }
  if (standort && standort.ortszeit) {
    // Die Uhr der **Anlage**, nicht die des Browsers: in ihrer Zeitzone laufen
    // die Zeitplaene. Wer hier UTC+0 liest, weiss sofort Bescheid.
    zeilen.push(
      `Ortszeit der Anlage: ${zeitplantexte.datumKurz(standort.ortszeit.tag)} ` +
        `${standort.ortszeit.uhr} (${zeitplantexte.versatztext(standort.versatz_minuten)})`
    );
  }
  probe.textContent = zeilen.join(" · ");
}

async function standortUebernehmen(ereignis) {
  ereignis.preventDefault();
  const feld = ereignis.target.elements.koordinaten;
  const gedeutet = zeitplantexte.koordinatenDeuten(feld.value);
  if (gedeutet === null) {
    // Nicht geraten: eine halb verstandene Koordinate ergibt eine falsche
    // Uhrzeit, und die sieht echt aus.
    melden(
      "Standort: die Eingabe lässt sich nicht als Koordinaten deuten — " +
        "erwartet werden zwei Zahlen, etwa „52.5200, 13.4050“",
      "fehler"
    );
    return;
  }
  await vorgang(
    "Standort",
    () => api.standortSetzen(gedeutet.breite, gedeutet.laenge),
    "listen"
  );
}

// ----- Zeitplaene -------------------------------------------------------------

/** Was sich mit einem Ziel dieser Art anstellen laesst. */
function handlungenFuer(ziel) {
  if (!ziel) return [];
  if (ziel.art === "szene") return [{ wert: "", text: "abrufen" }];

  const moeglich = [];
  if (ziel.schaltbar) {
    moeglich.push({ wert: "schalten:1", text: "einschalten" });
    moeglich.push({ wert: "schalten:0", text: "ausschalten" });
  }
  if (ziel.fahrbar) {
    // „Auf" und „Ab" vor der Position: eine Fahrt in die Endlage braucht keine
    // bekannte Position, ein Fahrziel schon. Was immer geht, steht oben.
    moeglich.push({ wert: "fahren:0", text: "auffahren" });
    moeglich.push({ wert: "fahren:1", text: "zufahren" });
    for (const anteil of [25, 50, 75]) {
      moeglich.push({ wert: `position:${anteil * 10}`, text: `auf ${anteil} %` });
    }
  }
  return moeglich;
}

/** Alle Ziele, die ein Zeitplan ansprechen kann — Geraete, Gruppen, Szenen. */
function zieleSammeln() {
  const ziele = [];
  for (const geraet of geraete) {
    // Ein Sensor wird nicht gestellt: er meldet.
    if (!geraet.schaltbar && !geraet.fahrbar) continue;
    const raum = raeume.find((eintrag) => eintrag.id === geraet.raum);
    ziele.push({
      schluessel: `geraet:${geraet.id}`,
      art: "geraet",
      id: geraet.id,
      text: raum ? `${geraet.name} (${raum.name})` : geraet.name,
      schaltbar: geraet.schaltbar,
      fahrbar: geraet.fahrbar,
    });
  }
  for (const gruppe of gruppen) {
    // Eine gemischte Gruppe kann als Ganzes nichts — sie stünde als Ziel da,
    // das nie etwas bewirkt.
    if (!gruppe.schaltbar && !gruppe.fahrbar) continue;
    ziele.push({
      schluessel: `gruppe:${gruppe.id}`,
      art: "gruppe",
      id: gruppe.id,
      text: `Gruppe ${gruppe.name}`,
      schaltbar: gruppe.schaltbar,
      fahrbar: gruppe.fahrbar,
    });
  }
  for (const szene of szenen) {
    if (szene.schritte.length === 0) continue;
    ziele.push({
      schluessel: `szene:${szene.id}`,
      art: "szene",
      id: szene.id,
      text: `Szene ${szene.name}`,
      schaltbar: false,
      fahrbar: false,
    });
  }
  return ziele;
}

/** Fuellt eine Zielauswahl und stellt den gewaehlten Eintrag ein. */
function zielwahlFuellen(auswahl, gewaehlt) {
  const ziele = zieleSammeln();
  auswahl.replaceChildren();
  for (const ziel of ziele) {
    const eintrag = document.createElement("option");
    eintrag.value = ziel.schluessel;
    eintrag.textContent = ziel.text;
    auswahl.append(eintrag);
  }
  if (gewaehlt && ziele.some((ziel) => ziel.schluessel === gewaehlt)) {
    auswahl.value = gewaehlt;
  }
  return ziele;
}

/** Fuellt die Handlungsauswahl passend zum gewaehlten Ziel. */
function handlungswahlFuellen(auswahl, ziel, gewaehlt) {
  const moeglich = handlungenFuer(ziel);
  auswahl.replaceChildren();
  for (const handlung of moeglich) {
    const eintrag = document.createElement("option");
    eintrag.value = handlung.wert;
    eintrag.textContent = handlung.text;
    auswahl.append(eintrag);
  }
  if (gewaehlt !== undefined && moeglich.some((handlung) => handlung.wert === gewaehlt)) {
    auswahl.value = gewaehlt;
  }
  // Eine Szene hat nur „abrufen": die Auswahl daneben waere ein Feld ohne Wahl.
  auswahl.disabled = moeglich.length <= 1;
}

/** Die sieben Kaestchen fuer die Wochentage. */
function tagewahlFuellen(kasten, maske) {
  kasten.replaceChildren();
  for (const [stelle, tag] of zeitplantexte.WOCHENTAGE.entries()) {
    const feld = document.createElement("label");
    feld.className = "tag";
    const haken = document.createElement("input");
    haken.type = "checkbox";
    haken.dataset.tag = String(stelle);
    haken.checked = (maske & (1 << stelle)) !== 0;
    const text = document.createElement("span");
    text.textContent = tag.kuerzel;
    text.title = tag.name;
    feld.append(haken, text);
    kasten.append(feld);
  }
}

function tagemaskeLesen(kasten) {
  let maske = 0;
  for (const haken of kasten.querySelectorAll("input[type=checkbox]")) {
    if (haken.checked) maske |= 1 << Number(haken.dataset.tag);
  }
  return maske;
}

/**
 * Liest ein Zeitplanformular aus und macht daraus, was die API annimmt.
 *
 * Gibt `null` zurueck und meldet, was fehlt — ein Zeitplan ohne Wochentag
 * loeste nie aus, und ein Formular, das ihn stillschweigend annimmt, ist
 * schlimmer als eines, das ihn abweist.
 */
function zeitplanAusFormular(formular, name) {
  const felder = formular.elements;
  const tage = tagemaskeLesen(formular.querySelector(".tagewahl"));
  if (tage === 0) {
    melden(`${name}: ohne Wochentag löst ein Zeitplan nie aus`, "fehler");
    return null;
  }

  const zeitart = felder.zeitart.value;
  const zeit =
    zeitart === "uhr"
      ? (() => {
          const [stunde, minute] = felder.uhrzeit.value.split(":");
          return { zeitart: "uhr", stunde: Number(stunde), minute: Number(minute) };
        })()
      : {
          zeitart: "astro",
          ereignis: zeitart,
          versatz_minuten: Number(felder.versatz.value || 0),
        };

  const [zielart, zielId] = felder.ziel.value.split(":");
  if (!zielart) {
    melden(`${name}: es gibt noch kein Ziel, das sich schalten oder fahren ließe`, "fehler");
    return null;
  }
  const [handlungArt, handlungWert] = (felder.handlung.value || "").split(":");

  return {
    name: felder.name ? felder.name.value.trim() : name,
    aktiv: felder.aktiv ? felder.aktiv.checked : true,
    ...zeit,
    tage,
    zielart,
    ziel_id: Number(zielId),
    handlung_art: handlungArt || null,
    handlung_wert: handlungArt ? Number(handlungWert) : null,
  };
}

/** Zeigt je nach Zeitart das Uhrzeit- oder das Versatzfeld. */
function zeitfelderStellen(formular) {
  const astro = formular.elements.zeitart.value !== "uhr";
  for (const feld of formular.querySelectorAll("[data-fuer]")) {
    feld.hidden = feld.dataset.fuer === (astro ? "uhr" : "astro");
  }
  formular.elements.uhrzeit.required = !astro;
}

function zeitplanFormularVerdrahten(formular, beimZielwechsel) {
  formular.elements.zeitart.addEventListener("change", () => zeitfelderStellen(formular));
  formular.elements.ziel.addEventListener("change", beimZielwechsel);
  zeitfelderStellen(formular);
}

function zeitplaeneZeichnen() {
  standortZeichnen();

  const anlegen = document.getElementById("zeitplan-anlegen");
  if (anlegen) {
    const ziele = zielwahlFuellen(anlegen.elements.ziel, anlegen.elements.ziel.value);
    const gewaehlt = ziele.find((ziel) => ziel.schluessel === anlegen.elements.ziel.value);
    handlungswahlFuellen(anlegen.elements.handlung, gewaehlt, anlegen.elements.handlung.value);
    const kasten = anlegen.querySelector(".tagewahl");
    if (kasten.children.length === 0) tagewahlFuellen(kasten, zeitplantexte.ALLE_TAGE);
  }

  const liste = document.getElementById("zeitplaene-liste");
  if (!liste) return;
  liste.replaceChildren();

  if (zeitplaene.length === 0) {
    const leer = document.createElement("li");
    leer.className = "leise";
    leer.textContent = "Noch kein Zeitplan.";
    liste.append(leer);
    return;
  }

  for (const zeitplan of zeitplaene) {
    liste.append(zeitplanzeile(zeitplan));
  }
}

/**
 * Eine Zeile der Zeitplanliste — zugleich das Formular, mit dem sie geaendert
 * wird.
 *
 * Uebernommen wird der **ganze Satz** auf einmal, wie bei den Mitgliedern einer
 * Gruppe: der Nutzer sieht alles und bestaetigt, was danach gelten soll. Ein
 * Feld je Vorgang hiesse, dass ein abgebrochenes Aendern den Zeitplan halb
 * geaendert stehen liesse.
 */
function zeitplanzeile(zeitplan) {
  const zeile = document.createElement("li");
  zeile.className = "zeitplanzeile";

  const formular = document.createElement("form");
  formular.className = "zeitplanformular";

  const name = feldMit("Name", eingabe("text", zeitplan.name), "fuellt");
  name.querySelector("input").name = "name";
  name.querySelector("input").required = true;

  const zeitart = auswahl("zeitart", [
    { wert: "uhr", text: "feste Uhrzeit" },
    { wert: "aufgang", text: "Sonnenaufgang" },
    { wert: "untergang", text: "Sonnenuntergang" },
  ]);
  zeitart.value = zeitplan.zeit.art === "astro" ? zeitplan.zeit.ereignis : "uhr";

  const uhrzeit = eingabe("time", uhrzeitAus(zeitplan.zeit));
  uhrzeit.name = "uhrzeit";
  const uhrfeld = feldMit("Uhrzeit", uhrzeit);
  uhrfeld.dataset.fuer = "uhr";

  const versatz = eingabe("number", String(zeitplan.zeit.versatz_minuten ?? 0));
  versatz.name = "versatz";
  versatz.min = "-180";
  versatz.max = "180";
  versatz.step = "5";
  const versatzfeld = feldMit("Versatz (min)", versatz);
  versatzfeld.dataset.fuer = "astro";

  const tage = document.createElement("fieldset");
  tage.className = "wochentage";
  const tagetitel = document.createElement("legend");
  tagetitel.textContent = "Wochentage";
  const tagekasten = document.createElement("div");
  tagekasten.className = "tagewahl";
  tagewahlFuellen(tagekasten, zeitplan.tage);
  tage.append(tagetitel, tagekasten);

  const zielwahl = document.createElement("select");
  zielwahl.name = "ziel";
  const zielfeld = feldMit("Ziel", zielwahl, "fuellt");
  const zielschluessel = `${zeitplan.ziel.art}:${zeitplan.ziel.id}`;
  const ziele = zielwahlFuellen(zielwahl, zielschluessel);

  const handlungswahl = document.createElement("select");
  handlungswahl.name = "handlung";
  const handlungsfeld = feldMit("Was", handlungswahl);
  const gewaehltesZiel = ziele.find((ziel) => ziel.schluessel === zielschluessel);
  const handlungswert = zeitplan.handlung
    ? `${zeitplan.handlung.art}:${zeitplan.handlung.wert}`
    : "";
  handlungswahlFuellen(handlungswahl, gewaehltesZiel, handlungswert);

  // „Abgeschaltet" und nicht „aktiv": auf der Bedienseite steht daneben
  // „ausgesetzt", und zwei Haken, von denen einer „an" und der andere „aus"
  // bedeutet, verwechselt jeder.
  const abgeschaltet = document.createElement("label");
  abgeschaltet.className = "feld feld-haken";
  const hakenAktiv = document.createElement("input");
  hakenAktiv.type = "checkbox";
  hakenAktiv.name = "aktiv";
  hakenAktiv.checked = zeitplan.aktiv;
  const hakentext = document.createElement("span");
  hakentext.textContent = "eingeschaltet";
  abgeschaltet.append(hakenAktiv, hakentext);

  const uebernehmen = document.createElement("button");
  uebernehmen.type = "submit";
  uebernehmen.className = "taste";
  uebernehmen.textContent = "Übernehmen";

  const loeschen = document.createElement("button");
  loeschen.type = "button";
  loeschen.className = "taste";
  loeschen.textContent = "Löschen";
  loeschen.addEventListener("click", async () => {
    const weiter = await rueckfragen(
      `Zeitplan ${zeitplan.name} löschen?`,
      "Das Gerät, die Gruppe oder die Szene dahinter bleibt erhalten.",
      "Löschen"
    );
    if (!weiter) return;
    await vorgang(`Zeitplan ${zeitplan.name}`, () => api.zeitplanLoeschen(zeitplan.id));
  });

  formular.append(
    name,
    feldMit("Zeit", zeitart),
    uhrfeld,
    versatzfeld,
    tage,
    zielfeld,
    handlungsfeld,
    abgeschaltet,
    uebernehmen,
    loeschen
  );

  zeitplanFormularVerdrahten(formular, () => {
    const ziel = zieleSammeln().find((eintrag) => eintrag.schluessel === zielwahl.value);
    handlungswahlFuellen(handlungswahl, ziel);
  });

  formular.addEventListener("submit", async (ereignis) => {
    ereignis.preventDefault();
    const wunsch = zeitplanAusFormular(formular, zeitplan.name);
    if (!wunsch) return;
    await vorgang(`Zeitplan ${zeitplan.name}`, () =>
      api.zeitplanAendern(zeitplan.id, wunsch)
    );
  });

  const angabe = document.createElement("p");
  angabe.className = "leise";
  angabe.textContent = `${zeitplantexte.zeilentext(zeitplan, zeitplanheute)} · ${
    zeitplantexte.wochentagetext(zeitplan.tage)
  }`;

  zeile.append(formular, angabe);
  return zeile;
}

function uhrzeitAus(zeit) {
  if (zeit.art !== "uhr") return "20:00";
  return `${String(zeit.stunde).padStart(2, "0")}:${String(zeit.minute).padStart(2, "0")}`;
}

function eingabe(art, wert, klasse) {
  const feld = document.createElement("input");
  feld.type = art;
  feld.value = wert;
  if (klasse) feld.className = klasse;
  return feld;
}

function auswahl(name, moeglichkeiten) {
  const feld = document.createElement("select");
  feld.name = name;
  for (const moeglichkeit of moeglichkeiten) {
    const eintrag = document.createElement("option");
    eintrag.value = moeglichkeit.wert;
    eintrag.textContent = moeglichkeit.text;
    feld.append(eintrag);
  }
  return feld;
}

function feldMit(beschriftung, steuerung, klasse) {
  const feld = document.createElement("label");
  feld.className = klasse ? `feld ${klasse}` : "feld";
  const text = document.createElement("span");
  text.textContent = beschriftung;
  feld.append(text, steuerung);
  return feld;
}

// ----- Verknuepfungen --------------------------------------------------------

/**
 * Wie ein Datenpunkt in der Liste heisst.
 *
 * Der Name allein (`licht.flur`) sagt beim Einrichten wenig. Wo es eine
 * Bezeichnung oder ein Geraet dazu gibt, steht sie dahinter — der Nutzer denkt
 * in „Deckenlicht Flur“ und nicht in Datenpunkten.
 */
function punktname(id, bezeichnung) {
  const geraet = geraete.find((eintrag) =>
    Object.values(eintrag.datenpunkte || {}).includes(id)
  );
  const zusatz = geraet ? geraet.name : bezeichnung;
  return zusatz ? `${id} — ${zusatz}` : id;
}

function verknuepfungenZeichnen() {
  const liste = document.getElementById("verknuepfungen-liste");
  liste.replaceChildren();

  if (verknuepfungen.length === 0) {
    const leer = document.createElement("li");
    leer.className = "leise";
    leer.textContent = "Noch keine Verknüpfung angelegt.";
    liste.append(leer);
    return;
  }

  for (const verknuepfung of verknuepfungen) {
    const zeile = document.createElement("li");

    const strecke = document.createElement("span");
    strecke.className = "fuellt";
    strecke.textContent = `${punktname(
      verknuepfung.eingang,
      verknuepfung.eingang_bezeichnung
    )} → ${punktname(verknuepfung.ausgang, verknuepfung.ausgang_bezeichnung)}`;

    const artwahl = document.createElement("select");
    for (const [wert, beschriftung] of Object.entries(EINGANGSARTEN)) {
      const eintrag = document.createElement("option");
      eintrag.value = wert;
      eintrag.textContent = beschriftung;
      artwahl.append(eintrag);
    }
    artwahl.value = verknuepfung.art;
    artwahl.setAttribute("aria-label", "Eingangsart");
    artwahl.addEventListener("change", async () => {
      const { ok } = await vorgang("Verknüpfung", () =>
        api.verknuepfungArtSetzen(verknuepfung.id, artwahl.value)
      );
      // Abgelehnt: das Feld zeigt wieder die Art, die tatsaechlich gilt.
      if (!ok) artwahl.value = verknuepfung.art;
    });

    const loeschen = document.createElement("button");
    loeschen.type = "button";
    loeschen.className = "taste";
    loeschen.textContent = "Löschen";
    loeschen.addEventListener("click", async () => {
      const weiter = await rueckfragen(
        "Verknüpfung löschen?",
        `${verknuepfung.eingang} schaltet danach ${verknuepfung.ausgang} nicht mehr. ` +
          "Die Benennung der Kanäle bleibt erhalten.",
        "Löschen"
      );
      if (!weiter) return;
      await vorgang("Verknüpfung", () => api.verknuepfungLoeschen(verknuepfung.id));
    });

    zeile.append(strecke, artwahl, loeschen);
    liste.append(zeile);
  }
}

/**
 * Fuellt die beiden Auswahlfelder im Formular.
 *
 * Dieselben zwei Bedingungen wie beim Anlegen eines Geraets: verknuepfbar ist
 * nur, was **benannt** ist, und die Richtung muss stimmen. Was die API ohnehin
 * ablehnen wuerde, steht hier gar nicht erst zur Wahl.
 *
 * Dazu die dritte: ein Ausgang, der zu einem **Antrieb** gehoert, faellt weg.
 * Er wird gefahren und nicht geschaltet; eine Verknuepfung darauf koennte nur
 * einen Schaltbefehl erzeugen, und den weist die Sicherheitsschicht ab. Der
 * Taster taete dann lautlos nichts. Ein Rollladen wird spaeter als **Geraet**
 * verknuepfbar sein, nicht als einzelner Kanal.
 *
 * Ein Kanal, der gerade **nicht am Bus** ist, bleibt waehlbar — anders als beim
 * Geraet. Eine Verknuepfung auf eine ausgebaute Klemme kostet nichts: ihr
 * Eingang hat dann keinen Wert, und ohne Wert gibt es keine Flanke. Sie hier zu
 * verstecken hiesse, dass der Nutzer seine Wechselschaltung nicht einrichten
 * kann, solange eine Klemme im Keller aus ist.
 */
function verknuepfungswahlFuellen() {
  const formular = document.getElementById("verknuepfung-anlegen");

  for (const [feldname, richtung] of [
    ["eingang", "eingang"],
    ["ausgang", "ausgang"],
  ]) {
    const auswahl = formular.elements[feldname];
    const vorher = auswahl.value;
    auswahl.replaceChildren();

    const passend = datenpunkte.filter(
      (punkt) => punkt.benannt && punkt.richtung === richtung && !punkt.antrieb
    );

    if (passend.length === 0) {
      const leer = document.createElement("option");
      leer.value = "";
      leer.textContent =
        richtung === "eingang"
          ? "kein benannter Eingang vorhanden — Kanal zuerst benennen"
          : "kein schaltbarer Ausgang vorhanden — Kanal zuerst benennen";
      auswahl.append(leer);
      continue;
    }

    for (const punkt of passend) {
      const eintrag = document.createElement("option");
      eintrag.value = punkt.id;
      eintrag.textContent = punktname(punkt.id, punkt.bezeichnung);
      auswahl.append(eintrag);
    }
    auswahl.value = vorher;
  }
}

// ----- Wandtaster auf Antrieben ----------------------------------------------

const RICHTUNGEN = { auf: "auf", ab: "ab" };

function antriebsverknuepfungenZeichnen() {
  const liste = document.getElementById("antriebsverknuepfungen-liste");
  liste.replaceChildren();

  if (antriebsverknuepfungen.length === 0) {
    const leer = document.createElement("li");
    leer.className = "leise";
    leer.textContent = "Noch kein Wandtaster angelegt.";
    liste.append(leer);
    return;
  }

  for (const taster of antriebsverknuepfungen) {
    const zeile = document.createElement("li");

    const strecke = document.createElement("span");
    strecke.className = "fuellt";
    strecke.textContent = `${punktname(
      taster.eingang,
      taster.eingang_bezeichnung
    )} → ${taster.geraet}`;
    // Das Geraet ist kein Antrieb (mehr): der Taster tut nichts. Ausfuehrlich
    // steht das im Stimmigkeitsbericht; hier genuegt der Hinweis an der Zeile,
    // damit er nicht nur dort steht, wo niemand hinsieht.
    if (!taster.fahrbar) {
      strecke.textContent += " — kein Antrieb, der Taster tut nichts";
      strecke.classList.add("warnung");
    }

    const richtungswahl = document.createElement("select");
    for (const [wert, beschriftung] of Object.entries(RICHTUNGEN)) {
      const eintrag = document.createElement("option");
      eintrag.value = wert;
      eintrag.textContent = beschriftung;
      richtungswahl.append(eintrag);
    }
    richtungswahl.value = taster.richtung;
    richtungswahl.setAttribute("aria-label", "Fahrtrichtung");
    richtungswahl.addEventListener("change", async () => {
      const { ok } = await vorgang("Wandtaster", () =>
        api.antriebsverknuepfungRichtungSetzen(taster.id, richtungswahl.value)
      );
      // Abgelehnt: das Feld zeigt wieder die Richtung, die tatsaechlich gilt.
      if (!ok) richtungswahl.value = taster.richtung;
    });

    const loeschen = document.createElement("button");
    loeschen.type = "button";
    loeschen.className = "taste";
    loeschen.textContent = "Löschen";
    loeschen.addEventListener("click", async () => {
      const weiter = await rueckfragen(
        "Wandtaster löschen?",
        `${taster.eingang} fährt danach „${taster.geraet}“ nicht mehr. ` +
          "Die Benennung der Kanäle bleibt erhalten.",
        "Löschen"
      );
      if (!weiter) return;
      await vorgang("Wandtaster", () => api.antriebsverknuepfungLoeschen(taster.id));
    });

    zeile.append(strecke, richtungswahl, loeschen);
    liste.append(zeile);
  }
}

/**
 * Fuellt die beiden Auswahlfelder des Wandtaster-Formulars.
 *
 * Eingaenge wie bei den Verknuepfungen: benannt muss er sein, am Bus muss er
 * nicht haengen. Zur Wahl stehen dagegen nur Geraete **fahrbarer Art** — ein
 * Licht laesst sich nicht auf- und abfahren, und was die API ohnehin als
 * unstimmig meldete, soll hier gar nicht erst angeboten werden.
 */
function antriebswahlFuellen() {
  const formular = document.getElementById("antriebsverknuepfung-anlegen");

  const eingaenge = formular.elements.eingang;
  const vorherEingang = eingaenge.value;
  eingaenge.replaceChildren();
  const passend = datenpunkte.filter(
    (punkt) => punkt.benannt && punkt.richtung === "eingang"
  );
  if (passend.length === 0) {
    const leer = document.createElement("option");
    leer.value = "";
    leer.textContent = "kein benannter Eingang vorhanden — Kanal zuerst benennen";
    eingaenge.append(leer);
  } else {
    for (const punkt of passend) {
      const eintrag = document.createElement("option");
      eintrag.value = punkt.id;
      eintrag.textContent = punktname(punkt.id, punkt.bezeichnung);
      eingaenge.append(eintrag);
    }
    eingaenge.value = vorherEingang;
  }

  const antriebe = formular.elements.geraet;
  const vorherGeraet = antriebe.value;
  antriebe.replaceChildren();
  const fahrbare = geraete.filter((geraet) => FAHRBARE_ARTEN.has(geraet.art));
  if (fahrbare.length === 0) {
    const leer = document.createElement("option");
    leer.value = "";
    leer.textContent = "kein Antrieb angelegt — zuerst ein Gerät anlegen";
    antriebe.append(leer);
    return;
  }
  for (const geraet of fahrbare) {
    const eintrag = document.createElement("option");
    eintrag.value = String(geraet.id);
    eintrag.textContent = geraet.name;
    antriebe.append(eintrag);
  }
  antriebe.value = vorherGeraet;
}

// ----- Sicherung -------------------------------------------------------------

async function sicherungHolen() {
  const { ok, ergebnis } = await vorgang("Sicherung", api.konfigurationHolen, "nichts");
  if (!ok) return;

  const datei = new Blob([JSON.stringify(ergebnis, null, 2)], { type: "application/json" });
  const weg = URL.createObjectURL(datei);

  const verweis = document.createElement("a");
  verweis.href = weg;
  verweis.download = `hausautomation-${new Date().toISOString().slice(0, 10)}.json`;
  verweis.click();
  URL.revokeObjectURL(weg);
}

async function sicherungEinspielen(datei) {
  const weiter = await rueckfragen(
    "Sicherung einspielen?",
    "Die bestehende Konfiguration wird durch den Inhalt der Datei ersetzt. " +
      "Alle Ausgänge starten danach aus.",
    "Einspielen"
  );
  if (!weiter) return;

  // Auch das Lesen und Deuten der Datei gehoert in den Vorgang: Eine Datei, die
  // kein JSON ist, muss denselben sichtbaren Weg nehmen wie eine Ablehnung des
  // Servers.
  const { ok, ergebnis } = await vorgang(
    "Sicherung",
    async () => api.konfigurationEinspielen(JSON.parse(await datei.text())),
    "alles"
  );
  if (ok) {
    melden(
      `Eingespielt: ${ergebnis?.raeume} Räume, ${ergebnis?.geraete} Geräte. ${ergebnis?.hinweis}`
    );
  }
}


// ----- Zugriffsschutz --------------------------------------------------------

/**
 * Schreibt in den Abschnitt, was gerade gilt, und stellt die Tasten danach.
 *
 * Wird nach jeder Aenderung am Schloss gerufen — und beim Aufbau, denn ob eine
 * PIN gesetzt ist, weiss diese Seite erst nach der ersten Antwort.
 */
export function zugangZeichnen() {
  const stand = document.getElementById("zugang-stand");
  const geschuetzt = zugang.geschuetzt();

  stand.textContent = geschuetzt
    ? "Die Konfiguration ist mit einer PIN geschützt."
    : "Es ist keine PIN vergeben — die Konfiguration ist offen.";
  stand.dataset.art = geschuetzt ? "gut" : "hinweis";

  document.getElementById("zugang-frist").textContent = String(
    Math.round(zugang.frist() / 60000)
  );
  document.getElementById("knopf-pin-vergeben").textContent = geschuetzt
    ? "PIN ändern"
    : "PIN vergeben";
  document.getElementById("knopf-pin-abschalten").hidden = !geschuetzt;
  document.getElementById("knopf-sperren").hidden = !geschuetzt;
}

// ----- Gliederung ------------------------------------------------------------

/**
 * Die Abschnitte der Konfiguration, in der Reihenfolge der Leiste.
 *
 * Der erste ist die Vorgabe, und das ist keine Willkuer: **dort faengt das
 * Einrichten an.** Wer zum ersten Mal hierher kommt, hat noch keine Raeume und
 * keine Geraete — er hat einen Bus und muss wissen, welcher Kanal welche Lampe
 * schaltet.
 */
const ABSCHNITTE = [
  "klemmen",
  "raeume",
  "geraete",
  "gruppen",
  "szenen",
  "zeitplaene",
  "verknuepfungen",
  "sicherung",
  "zugang",
];

/**
 * Zeigt einen Abschnitt und gibt zurueck, welcher es wirklich wurde.
 *
 * # Warum umschalten und nicht rollen
 *
 * Am Touch-Panel ist ein langer Rollweg die teuerste Bedienung, die es gibt:
 * er braucht beide Haende oder mehrere Wische, und unterwegs weiss niemand
 * mehr, wo er ist. Ein Abschnitt zur Zeit passt auf einen Blick.
 *
 * Ein unbekannter Name ist kein Fehler, sondern eine veraltete Adresse — etwa
 * ein Lesezeichen aus einem frueheren Stand. Er faellt auf die Vorgabe zurueck.
 */
export function abschnittZeigen(name) {
  const gewaehlt = ABSCHNITTE.includes(name) ? name : ABSCHNITTE[0];

  for (const abschnitt of ABSCHNITTE) {
    document.getElementById(`abschnitt-${abschnitt}`).hidden = abschnitt !== gewaehlt;
  }

  for (const eintrag of document.querySelectorAll(".gliederungseintrag")) {
    const trifft = eintrag.dataset.abschnitt === gewaehlt;
    // `aria-current` und nicht `aria-selected`: das hier ist eine Navigation
    // und keine Registerkarte — die Adresse aendert sich mit.
    if (trifft) {
      eintrag.setAttribute("aria-current", "true");
    } else {
      eintrag.removeAttribute("aria-current");
    }
  }

  return gewaehlt;
}

/**
 * Die Klemmenpositionen unter dem ersten Eintrag.
 *
 * Sie stehen in der Leiste und nicht nur im Abschnitt, weil eine Anlage
 * zwanzig Klemmen haben kann und der Nutzer eine bestimmte sucht — die, an der
 * er gerade im Schaltschrank steht.
 */
function gliederungPositionenZeichnen(klemmen) {
  const liste = document.getElementById("gliederung-klemmen");
  liste.replaceChildren();

  for (const klemme of klemmen) {
    const eintrag = document.createElement("li");
    const taste = document.createElement("button");
    taste.type = "button";
    taste.className = "gliederungsposition";
    taste.textContent = `Position ${klemme.position} — ${klemme.typ}`;
    taste.addEventListener("click", () => {
      anker.wechseln("#konfiguration/klemmen");
      // Erst nach dem Umschalten rollen: vorher ist der Abschnitt verborgen
      // und hat keine Hoehe, an der sich etwas ausrichten liesse.
      document
        .getElementById(`klemme-${klemme.position}`)
        ?.scrollIntoView({ block: "start", behavior: "smooth" });
    });
    eintrag.append(taste);
    liste.append(eintrag);
  }
}

// ----- Verdrahtung -----------------------------------------------------------

export function aufsetzen(beiAenderung) {
  nachAenderung = beiAenderung;

  // Die Eintraege setzen nur die Adresse. Was daraufhin sichtbar wird,
  // entscheidet `haupt.js` beim `hashchange` — ein Weg, nicht zwei, sonst
  // liefen Anzeige und Adresse irgendwann auseinander.
  for (const eintrag of document.querySelectorAll(".gliederungseintrag")) {
    eintrag.addEventListener("click", () => {
      anker.wechseln(`#konfiguration/${eintrag.dataset.abschnitt}`);
    });
  }

  const falte = document.getElementById("knopf-klemmenfalte");
  falte.addEventListener("click", () => {
    const offen = falte.getAttribute("aria-expanded") === "true";
    falte.setAttribute("aria-expanded", String(!offen));
    falte.textContent = offen ? "▸" : "▾";
    falte.setAttribute("aria-label", offen ? "Positionen zeigen" : "Positionen verbergen");
    document.getElementById("gliederung-klemmen").hidden = offen;
  });

  document.getElementById("knopf-scan").addEventListener("click", scannen);

  document.getElementById("raum-anlegen").addEventListener("submit", async (ereignis) => {
    ereignis.preventDefault();
    const formular = ereignis.target;
    const name = formular.elements.name.value.trim();

    const { ok } = await vorgang("Raum anlegen", () => api.raumAnlegen(name));
    // Das Feld nur leeren, wenn der Raum wirklich angelegt wurde — sonst muesste
    // der Nutzer nach einer Ablehnung alles neu tippen.
    if (ok) formular.reset();
  });

  document.getElementById("gruppe-anlegen").addEventListener("submit", async (ereignis) => {
    ereignis.preventDefault();
    const formular = ereignis.target;
    const name = formular.elements.name.value.trim();

    const { ok } = await vorgang("Gruppe anlegen", () => api.gruppeAnlegen(name));
    if (ok) formular.reset();
  });

  document.getElementById("szene-anlegen").addEventListener("submit", async (ereignis) => {
    ereignis.preventDefault();
    const formular = ereignis.target;
    const name = formular.elements.name.value.trim();

    const { ok } = await vorgang("Szene anlegen", () => api.szeneAnlegen(name));
    if (ok) formular.reset();
  });

  document.getElementById("standort-form").addEventListener("submit", standortUebernehmen);

  const zeitplanformular = document.getElementById("zeitplan-anlegen");
  zeitplanFormularVerdrahten(zeitplanformular, () => {
    const ziel = zieleSammeln().find(
      (eintrag) => eintrag.schluessel === zeitplanformular.elements.ziel.value
    );
    handlungswahlFuellen(zeitplanformular.elements.handlung, ziel);
  });
  zeitplanformular.addEventListener("submit", async (ereignis) => {
    ereignis.preventDefault();
    const wunsch = zeitplanAusFormular(zeitplanformular, "Zeitplan anlegen");
    if (!wunsch) return;
    const { ok } = await vorgang("Zeitplan anlegen", () => api.zeitplanAnlegen(wunsch));
    if (ok) {
      // Nur den Namen leeren: wer zwei Zeitplaene hintereinander anlegt, hat
      // meist dieselben Wochentage und dasselbe Ziel im Sinn.
      zeitplanformular.elements.name.value = "";
    }
  });

  const geraetformular = document.getElementById("geraet-anlegen");
  geraetformular.elements.art.addEventListener("change", datenpunktwahlFuellen);
  geraetformular.addEventListener("submit", async (ereignis) => {
    ereignis.preventDefault();
    const art = geraetformular.elements.art.value;

    const rollen = {};
    for (const feld of document.querySelectorAll("#geraet-datenpunkte select")) {
      if (feld.value === "") {
        melden("Gerät anlegen: Kein passender Datenpunkt gewählt.", "fehler");
        return;
      }
      rollen[feld.dataset.rolle] = feld.value;
    }

    const raum = geraetformular.elements.raum.value;
    const name = geraetformular.elements.name.value.trim();
    const { ok, ergebnis: angelegt } = await vorgang("Gerät anlegen", () =>
      api.geraetAnlegen(name, art, raum === "" ? null : Number(raum), rollen)
    );
    if (!ok) return;
    geraetformular.elements.name.value = "";

    // Die Abschaltgrenze kennt der Anlege-Endpunkt nicht; sie kommt ueber denselben
    // PATCH, mit dem sie sich spaeter aendern laesst. Zwei Schritte heissen:
    // der zweite kann fehlschlagen, waehrend der erste steht. Dann bleibt ein
    // Geraet mit der Vorgabe zurueck — und das wird gesagt, nicht verschluckt.
    if (!FAHRBARE_ARTEN.has(art) || !angelegt?.id) return;

    const sekunden = Number(geraetformular.elements.abschaltgrenze.value);
    const fahrsekunden = Number(geraetformular.elements.fahrdauer.value);
    const aenderung = {};
    if (Number.isFinite(sekunden) && sekunden > 0 && sekunden !== ABSCHALTGRENZE_VORGABE) {
      aenderung.abschaltgrenze_ms = Math.round(sekunden * 1000);
    }
    // Die Fahrdauer kennt man beim Anlegen meist noch gar nicht — gemessen wird
    // sie, indem man den Antrieb einmal laufen lässt. Leer zu lassen ist
    // deshalb der Normalfall und kein Versäumnis; nachtragen lässt sie sich in
    // der Geräteliste.
    if (Number.isFinite(fahrsekunden) && fahrsekunden > 0) {
      aenderung.fahrdauer_ms = Math.round(fahrsekunden * 1000);
      // Was hier steht, hat jemand getippt. Gemessen wird später mit dem
      // geführten Ablauf, und der sagt dann selbst „gemessen".
      aenderung.fahrdauer_herkunft = "hand";
    }
    geraetformular.elements.fahrdauer.value = "";
    if (Object.keys(aenderung).length === 0) return;

    try {
      await api.geraetAendern(angelegt.id, aenderung);
      await listenLaden();
    } catch (fehler) {
      melden(
        `${name} ist angelegt, aber Abschaltgrenze und Fahrdauer blieben unverändert: ` +
          `${fehler.message}`,
        "fehler"
      );
    }
  });

  const antriebsformular = document.getElementById("antriebsverknuepfung-anlegen");
  antriebsformular.addEventListener("submit", async (ereignis) => {
    ereignis.preventDefault();
    const eingang = antriebsformular.elements.eingang.value;
    const geraet = antriebsformular.elements.geraet.value;
    if (eingang === "" || geraet === "") {
      melden("Wandtaster anlegen: Es fehlt ein benannter Eingang oder ein Antrieb.", "fehler");
      return;
    }

    await vorgang("Wandtaster anlegen", () =>
      api.antriebsverknuepfungAnlegen(
        eingang,
        Number(geraet),
        antriebsformular.elements.richtung.value
      )
    );
  });

  const verknuepfungsformular = document.getElementById("verknuepfung-anlegen");
  verknuepfungsformular.addEventListener("submit", async (ereignis) => {
    ereignis.preventDefault();
    const eingang = verknuepfungsformular.elements.eingang.value;
    const ausgang = verknuepfungsformular.elements.ausgang.value;
    if (eingang === "" || ausgang === "") {
      melden(
        "Verknüpfung anlegen: Es fehlt ein benannter Eingang oder Ausgang.",
        "fehler"
      );
      return;
    }

    await vorgang("Verknüpfung anlegen", () =>
      api.verknuepfungAnlegen(eingang, ausgang, verknuepfungsformular.elements.art.value)
    );
  });


  document.getElementById("knopf-pin-vergeben").addEventListener("click", async () => {
    await zugang.pinVergeben();
    zugangZeichnen();
    // Der Leerlaufzaehler in `haupt.js` haengt daran, ob eine PIN gesetzt ist —
    // und genau das hat sich gerade geaendert.
    window.dispatchEvent(new CustomEvent("zugang-geaendert"));
  });

  document.getElementById("knopf-pin-abschalten").addEventListener("click", async () => {
    await zugang.pinAbschalten();
    zugangZeichnen();
    window.dispatchEvent(new CustomEvent("zugang-geaendert"));
  });

  // Sperren heisst zurueck zur Bedienung: eine gesperrte Konfiguration, die
  // weiter dasteht, waere eine Liste von Tasten, die alle „Anmeldung nötig"
  // antworten.
  document.getElementById("knopf-sperren").addEventListener("click", async () => {
    await zugang.sperren();
    anker.wechseln("#bedienung");
  });

  document.getElementById("knopf-sicherung-holen").addEventListener("click", sicherungHolen);

  const dateifeld = document.getElementById("sicherung-datei");
  document.getElementById("knopf-sicherung-einspielen").addEventListener("click", () => {
    dateifeld.click();
  });
  dateifeld.addEventListener("change", async () => {
    const datei = dateifeld.files[0];
    dateifeld.value = "";
    if (datei) await sicherungEinspielen(datei);
  });
}
