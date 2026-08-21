/**
 * Verdrahtung: Ansichten, Thema, Verbindungsanzeige.
 *
 * Drei Ansichten auf einer Seite, umgeschaltet ueber den Anker; die
 * Konfiguration traegt ihren Abschnitt dahinter: `#konfiguration/raeume`.
 * Kein Router, keine Bibliothek — fuer drei Ansichten und eine Gliederung
 * waere beides mehr Aufwand als Nutzen.
 */

import * as bedienung from "./bedienung.js";
import * as befehle from "./befehle.js";
import * as diagnose from "./diagnose.js";
import * as konfiguration from "./konfiguration.js";
import { melden } from "./meldung.js";
import * as thema from "./thema.js";
import {
  ablehnungBeobachten,
  zeitplaeneBeobachten,
  zeitplanmeldungBeobachten,
  beobachten,
  buszustand,
  starten,
  verbunden,
} from "./verbindung.js";
import * as zugang from "./zugang.js";

const ANSICHTEN = ["bedienung", "konfiguration", "diagnose"];

/**
 * Welche Ansichten hinter der PIN liegen.
 *
 * Die **Bedienung bleibt frei** — wer vor der Lampe steht, schaltet sie an.
 * Die Diagnose nicht: dort laesst sich jeder Ausgang einzeln schalten, und
 * das gehoert nicht in freie Hand.
 *
 * Erzwungen wird das ohnehin im Backend, fuer jeden einzelnen Weg. Was hier
 * steht, ist die Oberflaeche, die danach fragt — sie entscheidet nichts.
 */
const GESCHUETZT = new Set(["konfiguration", "diagnose"]);

let aktiv = "bedienung";
let konfigurationGeladen = false;
let diagnoseGeladen = false;

/** Laufende Leerlauffrist der Konfiguration, siehe `leerlaufErneuern`. */
let leerlauf = null;

/**
 * Nimmt den Anker auseinander: `#konfiguration/raeume` sind zwei Angaben.
 *
 * Die Konfiguration hat mehr als eine Seite, und welche gerade offen ist,
 * gehoert in die Adresse — sonst laege der Nutzer nach einem Neuladen oder
 * einem Druck auf „Zurück" wieder woanders, als er stand.
 */
function ankerLesen() {
  const [ansicht, abschnitt] = location.hash.slice(1).split("/");
  return { ansicht, abschnitt };
}

/**
 * Sperrt die Konfiguration nach einer Weile ohne Bedienung.
 *
 * Die Frist kommt vom Backend, das dieselbe mitzaehlt — hier laeuft sie
 * mit, damit das Panel von sich aus zumacht, statt beim naechsten Griff mit
 * „Anmeldung nötig" zu antworten. Wer weggeht, hat zugemacht.
 */
function leerlaufErneuern() {
  clearTimeout(leerlauf);
  if (!GESCHUETZT.has(aktiv) || !zugang.geschuetzt()) return;

  leerlauf = setTimeout(async () => {
    await zugang.sperren();
    location.hash = "#bedienung";
    melden("Die geschützten Ansichten wurden nach einer Weile ohne Bedienung gesperrt.");
  }, zugang.frist());
}

async function ansichtZeigen({ ansicht, abschnitt }) {
  const ziel = ANSICHTEN.includes(ansicht) ? ansicht : "bedienung";

  // Vor einer geschuetzten Ansicht steht unter Umstaenden die PIN. Erst fragen,
  // dann umschalten — eine Ansicht, die kurz aufblitzt und dann wieder
  // verschwindet, hat ihren Inhalt bereits gezeigt.
  if (GESCHUETZT.has(ziel) && !(await zugang.sicherstellen())) {
    location.hash = "#bedienung";
    return;
  }

  // Und wer den geschuetzten Bereich verlaesst, schliesst hinter sich ab. Der
  // Wechsel **zwischen** zwei geschuetzten Ansichten ist kein Verlassen:
  // dazwischen noch einmal die PIN zu verlangen, waere ein Schloss an einer
  // Innentuer.
  if (GESCHUETZT.has(aktiv) && !GESCHUETZT.has(ziel)) {
    zugang.sperren();
  }

  aktiv = ziel;

  for (const name of ANSICHTEN) {
    document.getElementById(`ansicht-${name}`).hidden = name !== aktiv;
  }

  const inKonfiguration = aktiv === "konfiguration";
  const inDiagnose = aktiv === "diagnose";

  const knopf = document.getElementById("knopf-ansicht");
  knopf.setAttribute("aria-pressed", String(inKonfiguration));
  knopf.setAttribute(
    "aria-label",
    inKonfiguration ? "Zurück zur Bedienung" : "Konfiguration"
  );

  const diagnoseknopf = document.getElementById("knopf-diagnose");
  diagnoseknopf.setAttribute("aria-pressed", String(inDiagnose));
  diagnoseknopf.setAttribute(
    "aria-label",
    inDiagnose ? "Zurück zur Bedienung" : "Diagnose"
  );

  if (inDiagnose && !diagnoseGeladen) {
    diagnoseGeladen = true;
    diagnose.laden().catch((fehler) => {
      diagnoseGeladen = false;
      melden(`Diagnose nicht ladbar: ${fehler.message}`, "fehler");
    });
  }

  if (inKonfiguration) {
    // Der Abschnitt entscheidet sich hier und nicht in der Leiste: es gibt
    // einen Weg von der Adresse zur Anzeige, nicht zwei.
    const gewaehlt = konfiguration.abschnittZeigen(abschnitt);
    // Eine unvollstaendige oder veraltete Adresse gerade ziehen — mit
    // `replaceState`, damit die Zurück-Taste nicht auf einem Anker landet,
    // den es so nie gab.
    if (gewaehlt !== abschnitt) {
      history.replaceState(null, "", `#konfiguration/${gewaehlt}`);
    }
  }

  if (inKonfiguration) {
    konfiguration.zugangZeichnen();
  }
  leerlaufErneuern();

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

const UHRZEIT = new Intl.DateTimeFormat("de-DE", {
  hour: "2-digit",
  minute: "2-digit",
  second: "2-digit",
});

/**
 * Zeigt an, dass die Steuerung ihre Klemmen nicht erreicht.
 *
 * Ein eigener Zustand, klar getrennt vom Verbindungsband darueber: dort geht
 * es um diesen Browser, hier um die Anlage. Der Text sagt drei Dinge, weil
 * genau die drei vor dem Schaltschrank gefragt werden — seit wann, was
 * versucht wird, woran es liegt.
 *
 * Die Bedienelemente bleiben **bedienbar**. Anders als bei einem
 * Verbindungsabriss weiss die Anlage hier von jedem Befehl: er steht im
 * Sollzustand und wird ausgefuehrt, sobald der Bus antwortet. Das gehoert
 * dazugesagt, sonst drueckt man ratlos ein zweites Mal.
 */
function busAnzeigen() {
  const band = document.getElementById("busband");
  const zustand = buszustand();

  if (!zustand || !zustand.gestoert) {
    band.hidden = true;
    return;
  }

  const seit = zustand.seit
    ? ` seit ${UHRZEIT.format(new Date(zustand.seit * 1000))}`
    : "";
  const versuche =
    zustand.versuche > 0
      ? ` ${zustand.versuche} Versuche, die Verbindung wiederherzustellen.`
      : " Die Wiederherstellung läuft.";
  const grund = zustand.letzter_grund ? ` Zuletzt: ${zustand.letzter_grund}.` : "";

  band.textContent =
    `Die Anlage erreicht ihre Klemmen nicht${seit}.${versuche}${grund}` +
    " Die Gerätezustände sind unbekannt. Schaltbefehle werden angenommen und" +
    " ausgeführt, sobald der Bus wieder antwortet.";
  band.hidden = false;
}

function zeichnen() {
  verbindungAnzeigen();
  busAnzeigen();
  bedienung.zeichnen();
  konfiguration.zeichnen();
  diagnose.zeichnen();
}

async function aufsetzen() {
  document.getElementById("knopf-ansicht").addEventListener("click", () => {
    location.hash = aktiv === "konfiguration" ? "#bedienung" : "#konfiguration";
  });

  document.getElementById("knopf-diagnose").addEventListener("click", () => {
    location.hash = aktiv === "diagnose" ? "#bedienung" : "#diagnose";
  });

  document.getElementById("knopf-thema").addEventListener("click", () => {
    thema.umschalten();
    themaKnopfSetzen();
  });

  for (const knopf of document.querySelectorAll("[data-ansicht]")) {
    knopf.addEventListener("click", () => {
      location.hash = `#${knopf.dataset.ansicht}`;
    });
  }

  window.addEventListener("hashchange", () => ansichtZeigen(ankerLesen()));

  // Jede Bedienung in einer geschuetzten Ansicht schiebt die Leerlauffrist nach
  // vorn. Am `pointerdown` und nicht am `click`: ein Wisch durch eine lange
  // Liste ist Bedienung, auch wenn er keine Taste trifft.
  for (const name of GESCHUETZT) {
    const ansicht = document.getElementById(`ansicht-${name}`);
    for (const ereignis of ["pointerdown", "keydown"]) {
      ansicht.addEventListener(ereignis, leerlaufErneuern, { passive: true });
    }
  }

  // Eine frisch vergebene oder abgeschaltete PIN aendert, ob ueberhaupt eine
  // Frist laeuft.
  window.addEventListener("zugang-geaendert", leerlaufErneuern);

  // Die Sitzung kann auch von der anderen Seite enden — abgelaufen, neu
  // gestartete Anlage, PIN gewechselt. `api.js` ruft das einmal zentral aus.
  window.addEventListener("zugang-abgelaufen", () => {
    zugang.verfallen();
    if (GESCHUETZT.has(aktiv)) {
      location.hash = "#bedienung";
      melden("Die Sitzung ist abgelaufen — der geschützte Bereich ist wieder gesperrt.", "fehler");
    }
  });

  // Aenderungen an der Konfiguration wirken sich auf die Bedienseite aus:
  // ein neues Geraet, ein umbenannter Raum, ein geloester Kanal. Und auf die
  // Diagnose: ein frisch benannter Kanal traegt dort seinen Namen, ein Scan
  // bringt einen neuen Strang.
  konfiguration.aufsetzen(() => {
    bedienung.laden().catch((fehler) => melden(fehler.message, "fehler"));
    diagnose.erneuern().catch((fehler) => melden(fehler.message, "fehler"));
  });

  diagnose.aufsetzen();

  beobachten(zeichnen);
  befehle.beobachten(zeichnen);

  // Ein Befehl, den die Anlage abgelehnt hat.
  //
  // Als **Fehler** und nicht als Hinweis: er bleibt damit stehen, bis ihn
  // jemand wegklickt. Eine Begründung, die sich nach ein paar Sekunden
  // wegstiehlt, ist so gut wie keine — und wer gerade auf den Rollladen
  // geschaut hat statt auf das Panel, hätte sie nie gesehen.
  ablehnungBeobachten(({ grund, datenpunkt, uebersprungen }) => {
    // Die Lücke in der Nummer: kommen zwei Ablehnungen zwischen zwei
    // Abholungen, sieht der Browser nur die jüngere. Sie zu verschweigen
    // hieße, eine Bedienung spurlos verschwinden zu lassen.
    const weitere =
      uebersprungen > 0
        ? ` (${uebersprungen} weitere Ablehnung${uebersprungen === 1 ? "" : "en"} davor)`
        : "";
    melden(`${datenpunkt}: ${grund}${weitere}`, "fehler");
  });

  // Eine neue Sicht auf die Zeitplaene — eine Ausloesung ist vorbei, jemand hat
  // einen ausgesetzt. Sie kommt geschickt und wird nicht erfragt.
  zeitplaeneBeobachten((sicht) => bedienung.zeitplaeneNeu(sicht));

  // Und die Meldung einer Automatik, die etwas getan hat. Als **Hinweis** und
  // nicht als Fehler: es ist ja nichts schiefgegangen. Ein Rollladen, der von
  // selbst faehrt, ist ohne diese Zeile trotzdem eine Stoerung.
  zeitplanmeldungBeobachten((text) => melden(text, "hinweis"));

  themaKnopfSetzen();

  // Erst den Zugang holen, dann die Ansicht waehlen: wer mit `#konfiguration`
  // im Lesezeichen ankommt, soll die PIN sehen und nicht eine Seite, die dann
  // auf jede Anfrage „Anmeldung nötig" antwortet. Antwortet die Anlage nicht,
  // bleibt es bei der Vorgabe „offen" — das Backend weist trotzdem ab.
  try {
    await zugang.laden();
  } catch (fehler) {
    melden(`Zugriffsschutz nicht abfragbar: ${fehler.message}`, "fehler");
  }

  await ansichtZeigen(ankerLesen());
  verbindungAnzeigen();

  starten();
  setTimeout(() => {
    imAnlauf = false;
    verbindungAnzeigen();
  }, ANLAUFFRIST);

  bedienung.laden().catch((fehler) => melden(`Geräte nicht ladbar: ${fehler.message}`, "fehler"));
}

aufsetzen();
