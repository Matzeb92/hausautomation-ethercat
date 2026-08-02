/**
 * Die Konfiguration: Bus scannen, Kanaele benennen, Raeume und Geraete pflegen,
 * sichern und einspielen.
 *
 * Was der Nutzer ueber seine Installation weiss, gehoert hierher und nicht in
 * den Code. Fuer Phase 1 heisst das: keine Parameter, keine Gruppen, keine
 * Szenen, kein Layout — die kommen mit ihren Phasen.
 */

import * as api from "./api.js";
import * as befehle from "./befehle.js";
import { melden, rueckfragen } from "./meldung.js";
import { verbunden, wert } from "./verbindung.js";
import { schaltziel, zustandAbleiten, zustandstext } from "./zustand.js";

/** Die Rolle, die ein Geraet dieser Art besetzt, und die noetige Richtung. */
const ROLLE_JE_ART = {
  licht: { rolle: "schalten", richtung: "ausgang" },
  sensor: { rolle: "messwert", richtung: "eingang" },
};

/** Kanaladresse auf die Teile ihrer Zeile — fuer das Neuzeichnen der Werte. */
const kanalzeilen = new Map();

let raeume = [];
let geraete = [];
let datenpunkte = [];

export async function laden() {
  await Promise.all([busLaden(), klemmenLaden(), listenLaden()]);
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

  try {
    const ergebnis = await api.scannen();
    melden(ergebnis?.zusammenfassung || "Scan abgeschlossen.");
    await laden();
  } catch (fehler) {
    melden(`Scan fehlgeschlagen: ${fehler.message}`, "fehler");
  } finally {
    knopf.disabled = false;
    knopf.textContent = "Bus neu scannen";
  }
}

// ----- Klemmen und Kanaele ---------------------------------------------------

async function klemmenLaden() {
  const antwort = await api.klemmen();
  const behaelter = document.getElementById("klemmen");
  behaelter.replaceChildren();
  kanalzeilen.clear();

  if (antwort.klemmen.length === 0) {
    const leer = document.createElement("p");
    leer.className = "leise";
    leer.textContent = "Noch keine Klemmen bekannt. Bus scannen.";
    behaelter.append(leer);
    return;
  }

  for (const klemme of antwort.klemmen) {
    behaelter.append(klemmenblock(klemme));
  }
  zeichnen();
}

function klemmenblock(klemme) {
  const block = document.createElement("div");
  block.className = "klemme";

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

  // Einmessen: jeder Ausgang ist hier einzeln schaltbar, auch unbenannt. Der
  // Befehl nimmt denselben Weg wie jede andere Bedienung — Befehlsqueue,
  // Sicherheitsschicht. Kein Sondermodus.
  let punkt;
  let zustandstextfeld;
  if (kanal.richtung === "ausgang") {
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
      melden("Ein Datenpunkt braucht einen Namen.", "fehler");
      return;
    }
    try {
      await api.kanalBenennen(kanal.adresse, name, bezeichnungFeld.querySelector("input").value.trim());
      melden(`${kanal.adresse} heißt jetzt ${name}. Der Ausgang startet unter dem neuen Namen aus.`);
      await laden();
    } catch (fehler) {
      melden(`${kanal.adresse}: ${fehler.message}`, "fehler");
    }
  });

  zeile.append(nameFeld, bezeichnungFeld, uebernehmen);

  if (kanal.benannt) {
    const loesen = document.createElement("button");
    loesen.type = "button";
    loesen.className = "taste";
    loesen.textContent = "Namen lösen";
    loesen.addEventListener("click", async () => {
      try {
        await api.kanalLoesen(kanal.adresse);
        await laden();
      } catch (fehler) {
        melden(`${kanal.adresse}: ${fehler.message}`, "fehler");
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

  try {
    await api.datenpunktSchalten(kanal.datenpunkt, ziel);
  } catch (fehler) {
    befehle.verwerfen(kanal.datenpunkt);
    melden(`${kanal.adresse}: ${fehler.message}`, "fehler");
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
  const [antwortRaeume, antwortGeraete, antwortPunkte] = await Promise.all([
    api.raeume(),
    api.geraete(),
    api.datenpunkte(),
  ]);
  raeume = [...antwortRaeume.raeume].sort((a, b) => a.reihenfolge - b.reihenfolge);
  geraete = antwortGeraete.geraete;
  datenpunkte = antwortPunkte.datenpunkte;

  raeumeZeichnen();
  geraeteZeichnen();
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
      try {
        await api.raumUmbenennen(raum.id, name.value.trim());
        await listenLaden();
      } catch (fehler) {
        melden(`Raum: ${fehler.message}`, "fehler");
        name.value = raum.name;
      }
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
      try {
        await api.raumLoeschen(raum.id);
        await listenLaden();
      } catch (fehler) {
        melden(`Raum: ${fehler.message}`, "fehler");
      }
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

  try {
    await api.raeumeSortieren(ids);
    await listenLaden();
  } catch (fehler) {
    melden(`Reihenfolge: ${fehler.message}`, "fehler");
  }
}

function geraeteZeichnen() {
  const liste = document.getElementById("geraete-liste");
  liste.replaceChildren();

  for (const geraet of geraete) {
    const zeile = document.createElement("li");

    const name = document.createElement("input");
    name.className = "fuellt";
    name.type = "text";
    name.value = geraet.name;
    name.addEventListener("change", async () => {
      try {
        await api.geraetAendern(geraet.id, { name: name.value.trim() });
        await listenLaden();
      } catch (fehler) {
        melden(`${geraet.name}: ${fehler.message}`, "fehler");
        name.value = geraet.name;
      }
    });

    const raumwahl = raumauswahl(geraet.raum);
    raumwahl.addEventListener("change", async () => {
      const gewaehlt = raumwahl.value === "" ? null : Number(raumwahl.value);
      try {
        await api.geraetAendern(geraet.id, { raum: gewaehlt });
        await listenLaden();
      } catch (fehler) {
        melden(`${geraet.name}: ${fehler.message}`, "fehler");
      }
    });

    const angabe = document.createElement("span");
    angabe.className = "leise";
    const punkte = Object.values(geraet.datenpunkte || {}).join(", ");
    angabe.textContent = `${geraet.art} · ${punkte}${geraet.verfuegbar ? "" : " · nicht am Bus"}`;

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
      try {
        await api.geraetLoeschen(geraet.id);
        await listenLaden();
      } catch (fehler) {
        melden(`${geraet.name}: ${fehler.message}`, "fehler");
      }
    });

    zeile.append(name, raumwahl, angabe, loeschen);
    liste.append(zeile);
  }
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
}

/**
 * Nur Datenpunkte, die zur gewaehlten Art passen.
 *
 * Zwei Bedingungen, beide von der API vorgegeben: Ein Geraet braucht einen
 * **benannten** Kanal — ein unbenannter ist nur zum Einmessen da. Und die
 * Richtung muss zur Rolle passen; eine Lampe an einem Eingang wuerde die API
 * ohnehin ablehnen, hier steht sie gar nicht erst zur Wahl.
 */
function datenpunktwahlFuellen() {
  const formular = document.getElementById("geraet-anlegen");
  const art = formular.elements.art.value;
  const noetig = ROLLE_JE_ART[art];
  const auswahl = formular.elements.datenpunkt;
  auswahl.replaceChildren();

  const passend = datenpunkte.filter(
    (punkt) => punkt.benannt && punkt.richtung === noetig.richtung && punkt.verfuegbar
  );

  if (passend.length === 0) {
    const leer = document.createElement("option");
    leer.value = "";
    leer.textContent =
      noetig.richtung === "ausgang"
        ? "kein benannter Ausgang vorhanden — Kanal zuerst benennen"
        : "kein benannter Eingang vorhanden — Kanal zuerst benennen";
    auswahl.append(leer);
    return;
  }

  for (const punkt of passend) {
    const eintrag = document.createElement("option");
    eintrag.value = punkt.id;
    eintrag.textContent = punkt.bezeichnung ? `${punkt.id} — ${punkt.bezeichnung}` : punkt.id;
    auswahl.append(eintrag);
  }
}

// ----- Sicherung -------------------------------------------------------------

async function sicherungHolen() {
  try {
    const sicherung = await api.konfigurationHolen();
    const datei = new Blob([JSON.stringify(sicherung, null, 2)], { type: "application/json" });
    const weg = URL.createObjectURL(datei);

    const verweis = document.createElement("a");
    verweis.href = weg;
    verweis.download = `hausautomation-${new Date().toISOString().slice(0, 10)}.json`;
    verweis.click();
    URL.revokeObjectURL(weg);
  } catch (fehler) {
    melden(`Sicherung: ${fehler.message}`, "fehler");
  }
}

async function sicherungEinspielen(datei) {
  const weiter = await rueckfragen(
    "Sicherung einspielen?",
    "Die bestehende Konfiguration wird durch den Inhalt der Datei ersetzt. " +
      "Alle Ausgänge starten danach aus.",
    "Einspielen"
  );
  if (!weiter) return;

  try {
    const inhalt = JSON.parse(await datei.text());
    const ergebnis = await api.konfigurationEinspielen(inhalt);
    melden(
      `Eingespielt: ${ergebnis?.raeume} Räume, ${ergebnis?.geraete} Geräte. ${ergebnis?.hinweis}`
    );
    await laden();
  } catch (fehler) {
    melden(`Sicherung: ${fehler.message}`, "fehler");
  }
}

// ----- Verdrahtung -----------------------------------------------------------

export function aufsetzen(nachAenderung) {
  document.getElementById("knopf-scan").addEventListener("click", async () => {
    await scannen();
    nachAenderung();
  });

  document.getElementById("raum-anlegen").addEventListener("submit", async (ereignis) => {
    ereignis.preventDefault();
    const formular = ereignis.target;
    try {
      await api.raumAnlegen(formular.elements.name.value.trim());
      formular.reset();
      await listenLaden();
      nachAenderung();
    } catch (fehler) {
      melden(`Raum: ${fehler.message}`, "fehler");
    }
  });

  const geraetformular = document.getElementById("geraet-anlegen");
  geraetformular.elements.art.addEventListener("change", datenpunktwahlFuellen);
  geraetformular.addEventListener("submit", async (ereignis) => {
    ereignis.preventDefault();
    const art = geraetformular.elements.art.value;
    const datenpunkt = geraetformular.elements.datenpunkt.value;
    if (datenpunkt === "") {
      melden("Kein passender Datenpunkt gewählt.", "fehler");
      return;
    }

    const raum = geraetformular.elements.raum.value;
    try {
      await api.geraetAnlegen(
        geraetformular.elements.name.value.trim(),
        art,
        raum === "" ? null : Number(raum),
        { [ROLLE_JE_ART[art].rolle]: datenpunkt }
      );
      geraetformular.elements.name.value = "";
      await listenLaden();
      nachAenderung();
    } catch (fehler) {
      melden(`Gerät: ${fehler.message}`, "fehler");
    }
  });

  document.getElementById("knopf-sicherung-holen").addEventListener("click", sicherungHolen);

  const dateifeld = document.getElementById("sicherung-datei");
  document.getElementById("knopf-sicherung-einspielen").addEventListener("click", () => {
    dateifeld.click();
  });
  dateifeld.addEventListener("change", async () => {
    const datei = dateifeld.files[0];
    dateifeld.value = "";
    if (datei) {
      await sicherungEinspielen(datei);
      nachAenderung();
    }
  });
}
