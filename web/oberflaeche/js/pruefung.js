/**
 * Die Behauptungen ueber `zustand.js`, ausgefuehrt im Browser.
 *
 * Kein Testlaeufer, keine Abhaengigkeit, kein Bauvorgang — die Seite laedt
 * dasselbe Modul, das auch die Bedienseite laedt, und rechnet es durch. Damit
 * laeuft die Pruefung in genau der Umgebung, in der die Oberflaeche spaeter
 * arbeitet.
 *
 * Diese Seite gehoert zum Entwicklungsstand. Im Betriebsstand (`--release`)
 * steht sie nicht in der Auslieferungstabelle von `ha-api` und liegt gar nicht
 * erst im Binary.
 */

import {
  RUECKMELDEFRIST,
  schaltziel,
  zustandAbleiten,
  zustandstext,
  ZUSTAND,
} from "./zustand.js";
import { umschalten } from "./thema.js";

const T = 100000;
const faelle = [];

function pruefen(name, handlung) {
  try {
    handlung();
    faelle.push({ name, bestanden: true });
  } catch (fehler) {
    faelle.push({ name, bestanden: false, grund: fehler.message });
  }
}

function gleich(gefunden, erwartet, was) {
  if (gefunden !== erwartet) {
    throw new Error(`${was}: erwartet ${erwartet}, gefunden ${gefunden}`);
  }
}

// ----- Die Behauptungen ------------------------------------------------------

pruefen("Ein gemeldetes Wahr ist an", () => {
  gleich(zustandAbleiten({ wert: true, jetzt: T }), ZUSTAND.an, "Zustand");
});

pruefen("Ein gemeldetes Falsch ist aus", () => {
  gleich(zustandAbleiten({ wert: false, jetzt: T }), ZUSTAND.aus, "Zustand");
});

// Die wichtigste Regel des ganzen Moduls.
pruefen("null ist unbekannt und niemals aus", () => {
  const zustand = zustandAbleiten({ wert: null, jetzt: T });
  gleich(zustand, ZUSTAND.unbekannt, "Zustand");
  if (zustand === ZUSTAND.aus) throw new Error("null wurde zu aus");
});

pruefen("Ein Kanal ohne Bus ist unbekannt und niemals aus", () => {
  const zustand = zustandAbleiten({ wert: null, verfuegbar: false, jetzt: T });
  gleich(zustand, ZUSTAND.unbekannt, "Zustand");
});

pruefen("Ein gemeldetes Falsch ohne Bus bleibt unbekannt", () => {
  // Kommt vor, wenn ein alter Wert im Speicher steht und die Klemme inzwischen
  // fehlt: der Wert sagt dann nichts mehr aus.
  gleich(
    zustandAbleiten({ wert: false, verfuegbar: false, jetzt: T }),
    ZUSTAND.unbekannt,
    "Zustand"
  );
});

pruefen("Nach dem Antippen erscheint der Wartezustand, nicht das Ziel", () => {
  gleich(
    zustandAbleiten({ wert: false, befehl: { ziel: true, seit: T }, jetzt: T + 500 }),
    ZUSTAND.wirdGeschaltet,
    "Zustand"
  );
});

pruefen("Ein Wartezustand aus unbekannt heraus bleibt Wartezustand", () => {
  gleich(
    zustandAbleiten({ wert: null, befehl: { ziel: true, seit: T }, jetzt: T + 100 }),
    ZUSTAND.wirdGeschaltet,
    "Zustand"
  );
});

pruefen("Nach einer Sekunde ohne Rueckmeldung wechselt der Zustand", () => {
  gleich(
    zustandAbleiten({
      wert: false,
      befehl: { ziel: true, seit: T },
      jetzt: T + RUECKMELDEFRIST,
    }),
    ZUSTAND.keineRueckmeldung,
    "Zustand"
  );
});

pruefen("Kurz vor der Frist gilt noch der Wartezustand", () => {
  gleich(
    zustandAbleiten({
      wert: false,
      befehl: { ziel: true, seit: T },
      jetzt: T + RUECKMELDEFRIST - 1,
    }),
    ZUSTAND.wirdGeschaltet,
    "Zustand"
  );
});

pruefen("Erreicht der Ist-Wert das Ziel, zeigt die Kachel wieder das Ist", () => {
  gleich(
    zustandAbleiten({ wert: true, befehl: { ziel: true, seit: T }, jetzt: T + 5000 }),
    ZUSTAND.an,
    "Zustand"
  );
});

pruefen("Antippen kehrt an um", () => {
  gleich(schaltziel(true), false, "Ziel");
});

pruefen("Antippen schaltet aus aus und aus unbekannt heraus ein", () => {
  gleich(schaltziel(false), true, "Ziel aus falsch");
  gleich(schaltziel(null), true, "Ziel aus null");
});

pruefen("Die beiden Wege in unbekannt sind im Text unterscheidbar", () => {
  gleich(zustandstext(ZUSTAND.unbekannt, true), "unbekannt", "Text");
  gleich(zustandstext(ZUSTAND.unbekannt, false), "nicht am Bus", "Text");
});

pruefen("Jeder Zustand hat einen Text", () => {
  for (const zustand of Object.values(ZUSTAND)) {
    const text = zustandstext(zustand);
    if (typeof text !== "string" || text === "") {
      throw new Error(`ohne Text: ${zustand}`);
    }
  }
});

// ----- Ergebnis zeigen -------------------------------------------------------

const liste = document.getElementById("faelle");
for (const fall of faelle) {
  const zeile = document.createElement("li");
  const marke = document.createElement("span");
  marke.className = "merkmal";
  marke.textContent = fall.bestanden ? "haelt" : "bricht";
  if (!fall.bestanden) marke.dataset.amBus = "nein";

  const text = document.createElement("span");
  text.className = "fuellt";
  text.textContent = fall.bestanden ? fall.name : `${fall.name} — ${fall.grund}`;

  zeile.append(marke, text);
  liste.append(zeile);
}

const gebrochen = faelle.filter((fall) => !fall.bestanden).length;
const ergebnis = document.getElementById("ergebnis");
ergebnis.textContent =
  gebrochen === 0
    ? `Alle ${faelle.length} Behauptungen halten.`
    : `${gebrochen} von ${faelle.length} Behauptungen brechen.`;
ergebnis.classList.toggle("band-fehler", gebrochen > 0);

// ----- Die Zustaende zum Ansehen ---------------------------------------------

const schau = document.getElementById("schau");
for (const zustand of Object.values(ZUSTAND)) {
  const kachel = document.createElement("div");
  kachel.className = "kachel";
  kachel.dataset.schaltbar = "nein";
  kachel.dataset.zustand = zustand;

  const sinnbild = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  sinnbild.setAttribute("class", "sinnbild");
  sinnbild.setAttribute("viewBox", "0 0 24 24");
  const zeichen = document.createElementNS("http://www.w3.org/2000/svg", "use");
  zeichen.setAttribute(
    "href",
    zustand === ZUSTAND.an ? "#sinnbild-lampe-voll" : "#sinnbild-lampe-umriss"
  );
  sinnbild.append(zeichen);

  const text = document.createElement("span");
  text.className = "kachel-text";
  const name = document.createElement("span");
  name.className = "kachel-name";
  name.textContent = "Deckenlicht";
  const unten = document.createElement("span");
  unten.className = "kachel-zustand";
  unten.textContent = zustandstext(zustand);
  text.append(name, unten);

  kachel.append(sinnbild, text);
  schau.append(kachel);
}

document.getElementById("knopf-thema-pruefung").addEventListener("click", umschalten);
