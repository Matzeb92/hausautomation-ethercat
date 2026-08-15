/**
 * Die gefuehrte Fahrdauermessung.
 *
 * # Warum der Nutzer der Sensor ist
 *
 * Zwischen „der Motor faehrt noch" und „der Motor steht an seinem
 * Endschalter" kann diese Software nicht unterscheiden. Es gibt keinen Geber
 * am Rollladen und keine Strommessung an der Klemme; der Ausgang ist
 * bestromt, ob sich etwas dreht oder nicht. **Jede Heuristik darueber waere
 * geraten**, und eine geratene Fahrdauer erzeugt Positionen, die echt aussehen
 * und falsch sind — genau das, wogegen `docs/betrieb.md` sich schon beim
 * Vorgabewert entschieden hat.
 *
 * Also misst nicht die Software, sondern das Auge des Bedieners. Der Ablauf
 * ist nur dazu da, dessen Tastendruck so eindeutig wie moeglich zu machen:
 *
 * - **Durchfahrend, nicht haltend.** Wer zwanzig Sekunden lang eine Taste
 *   halten muss, tut zwei Dinge zugleich — halten und hinsehen —, und eines
 *   davon schlecht. Hier faehrt die Anlage von selbst, und der Bediener hat
 *   nur eine Aufgabe: einmal druecken, wenn nichts mehr geht.
 * - **Gezaehlt wird bestromte Zeit aus dem Buszyklus**, nicht die Wanduhr des
 *   Browsers. Umschaltpause, Befehlsweg und Netzlaufzeit fallen damit heraus.
 *   Die Zahlen kommen als `bestromt_auf_ms`/`bestromt_ab_ms` im Antriebsstand
 *   mit; sie steigen nur, und gemessen wird die Differenz.
 * - **Der Fehler zeigt immer in dieselbe Richtung.** Der Bediener drueckt
 *   *nach* dem Stillstand, nie davor — die Messung faellt also eher zu lang
 *   aus. Das ist die sichere Seite: eine zu kurze Fahrdauer meldete die Endlage
 *   zu frueh.
 *
 * # Warum zweimal gefahren wird
 *
 * Die erste Fahrt (abwaerts) stellt nur die Ausgangslage her — sie beginnt
 * irgendwo und misst deshalb nichts Verlaessliches. Erst die zweite laeuft von
 * einer sicheren Endlage zur anderen. Gespeichert wird trotzdem der
 * **groessere** der beiden Werte: der Behang laeuft bergauf langsamer als
 * bergab, und die laengere Zeit referenziert spaeter statt zu frueh.
 */

import * as api from "./api.js";
import { melden } from "./meldung.js";
import { antriebsstand, beobachten, verbunden } from "./verbindung.js";

/**
 * So lange darf der Zaehler stillstehen, bevor der Ablauf die Fahrt fuer
 * beendet haelt.
 *
 * Der Fall, den das faengt: die Abschaltgrenze hat abgeschaltet, bevor
 * der Bediener eine Endlage melden konnte. Ohne diese Erkennung stuende er
 * vor einer Anlage, die nicht mehr faehrt, und wuesste nicht warum.
 *
 * Eine Sekunde ist reichlich ueber dem Veroeffentlichungstakt (20 ms) und
 * unter jeder Zeit, die ein Mensch als „haengt" empfaende.
 */
const STILLSTANDSGRENZE = 1000;

/**
 * So lange wird nach dem Fahrbefehl auf den ersten bestromten Takt gewartet.
 *
 * Zwischen Befehl und Strom liegen die Umschaltpause (500 ms) und der Weg
 * ueber HTTP. Wer schon dort abbraeche, meldete eine haengende Anlage, waehrend
 * sie nur die Sicherheitsregel einhaelt.
 */
const ANLAUFGEDULD = 2500;

/** Wie oft die Anzeige waehrend einer Messfahrt nachgerechnet wird. */
const ANZEIGETAKT = 100;

const ablauf = {
  dialog: null,
  geraet: null,
  /**
   * „vorbereitung", „ab", „auf", „ergebnis", „gespeichert",
   * „referenzieren" oder „kontrolle".
   */
  schritt: "vorbereitung",
  /** Die laufende Messfahrt, oder `null`. */
  fahrt: null,
  /** Die beiden Messwerte in Millisekunden. */
  gemessen: { ab: null, auf: null },
  takt: null,
  abbestellen: null,
  /** Wird nach dem Speichern gerufen, damit die Bedienseite neu laedt. */
  fertig: null,
};

/**
 * Oeffnet den Ablauf fuer einen Antrieb.
 *
 * `fertig` wird gerufen, wenn eine neue Fahrdauer gespeichert wurde — die
 * Bedienseite holt sich die Geraete dann neu, sonst zeigte sie die alte Zahl
 * und liesse den Schieber weiter gesperrt.
 */
export function oeffnen(geraet, fertig) {
  if (!ablauf.dialog) ablauf.dialog = bauen();
  ablauf.geraet = geraet;
  ablauf.fertig = fertig || null;
  ablauf.schritt = "vorbereitung";
  ablauf.fahrt = null;
  ablauf.gemessen = { ab: null, auf: null };
  zeichnen();
  ablauf.dialog.showModal();
}

function bauen() {
  const dialog = document.createElement("dialog");
  dialog.className = "messung";
  dialog.innerHTML = `
    <h2 class="messung-titel"></h2>
    <p class="messung-text"></p>
    <p class="messung-uhr" hidden></p>
    <p class="messung-warnung warnung" hidden></p>
    <div class="messung-tasten"></div>
  `;

  // Schliessen heisst anhalten — auf jedem Weg, auch ueber die
  // Zurueck-Taste des Browsers oder Escape. Ein Ablauf, der sich schliessen
  // laesst, waehrend der Antrieb noch faehrt, waere genau die Art von
  // vergessenem Ausgang, gegen die `halten.js` so herum gebaut ist.
  dialog.addEventListener("close", () => aufraeumen(true));
  document.body.append(dialog);
  return dialog;
}

/**
 * Beendet Takt und Beobachtung — und haelt den Antrieb an, wenn noch eine
 * Messfahrt laeuft.
 */
function aufraeumen(anhalten) {
  if (ablauf.takt !== null) {
    clearInterval(ablauf.takt);
    ablauf.takt = null;
  }
  if (ablauf.abbestellen) {
    ablauf.abbestellen();
    ablauf.abbestellen = null;
  }
  if (anhalten && ablauf.fahrt && ablauf.geraet) {
    halten(ablauf.geraet);
  }
  ablauf.fahrt = null;
}

function halten(geraet) {
  return api.geraetFahren(geraet.id, "halt").catch((fehler) => {
    melden(`${geraet.name}: ${fehler.message}`, "fehler");
  });
}

/**
 * Der Richtungswechsel zwischen den beiden Messfahrten: erst der Halt, dann
 * die Gegenfahrt — **nacheinander**.
 *
 * # Der Wettlauf, den das ausschliesst
 *
 * Ueber HTTP ist die Reihenfolge des Eintreffens nicht garantiert: zwei
 * Anfragen koennen ueber zwei Verbindungen laufen und sich ueberholen. Genau
 * hier faellt das an, weil der Browser fuer die zweite erst eine Verbindung
 * aufmachen muss — der erste Wechsel einer Messung trifft es deshalb am
 * haeufigsten.
 *
 * Ueberholt der Halt die Gegenfahrt, laeuft der Antrieb an und wird sofort
 * wieder stromlos. Der Zaehler steht, der Ablauf bricht nach der Anlaufgeduld
 * ab und meldet „Es ist kein Strom geflossen" an einer Anlage, an der nichts
 * kaputt ist.
 *
 * Dieselbe Zusage wie in [`befehlskette`](./halten.js), nur ohne Kette: die
 * API antwortet mit „angenommen", **nachdem** der Befehl in der Befehlsqueue
 * liegt. Wer den naechsten erst danach abschickt, legt ihn zwangslaeufig
 * dahinter.
 *
 * Ausgelagert, damit die Pruefseite die Reihenfolge des Eintreffens sehen
 * kann. `senden` bekommt „halt" und „auf".
 */
export async function wechsel(senden) {
  await senden("halt");
  return senden("auf");
}

/** Die bestromte Zeit dieses Antriebs in der gefragten Richtung. */
function zaehlerstand(richtung) {
  const stand = antriebsstand(ablauf.geraet?.antrieb);
  if (!stand) return null;
  const wert = richtung === "ab" ? stand.bestromt_ab_ms : stand.bestromt_auf_ms;
  return Number.isFinite(wert) ? wert : null;
}

/**
 * Startet eine Fahrt und beobachtet ihren Zaehler.
 *
 * `zweck` ist „messen" — dann wartet der Ablauf auf den Bediener — oder
 * „referenzieren", dann wartet er darauf, dass die Anlage von selbst wieder
 * eine Position hat.
 *
 * Der Zaehlerstand wird **vor** dem Befehl abgelesen: alles, was danach
 * dazukommt, gehoert zu dieser Fahrt.
 */
async function fahrtStarten(richtung, zweck) {
  const geraet = ablauf.geraet;
  if (!geraet) return;
  if (!verbunden()) {
    warnen("Keine Verbindung zur Anlage. Die Messung braucht sie durchgehend.");
    return;
  }

  const basis = zaehlerstand(richtung);
  if (basis === null) {
    warnen("Dieser Antrieb meldet keinen Stand. Läuft der Bus?");
    return;
  }

  ablauf.fahrt = {
    richtung,
    zweck,
    basis,
    begonnen: Date.now(),
    /** Der zuletzt gesehene Zuwachs und wann er sich zuletzt geaendert hat. */
    zuwachs: 0,
    zuletztBewegt: Date.now(),
    angelaufen: false,
  };
  ablauf.schritt = zweck === "messen" ? richtung : "referenzieren";
  zeichnen();

  try {
    // Durchfahrend: `gehalten` bleibt falsch. Es ist derselbe Befehl wie ein
    // Antippen auf der Bedienseite und geht denselben Weg durch die
    // Sicherheitsschicht — die Kalibrierung hat keinen eigenen.
    await api.geraetFahren(geraet.id, richtung);
  } catch (fehler) {
    ablauf.fahrt = null;
    ablauf.schritt = "vorbereitung";
    melden(`${geraet.name}: ${fehler.message}`, "fehler");
    zeichnen();
    return;
  }

  ablauf.abbestellen = ablauf.abbestellen || beobachten(pruefen);
  if (ablauf.takt === null) ablauf.takt = setInterval(pruefen, ANZEIGETAKT);
}

const messfahrtStarten = (richtung) => fahrtStarten(richtung, "messen");

/**
 * Von vorn messen — und dabei die alten Werte wegwerfen.
 *
 * Ohne das Wegwerfen ueberlebte ein zu grosser Messwert jede Wiederholung:
 * eingetragen wird der groessere der beiden, und der alte stuende noch da.
 * Wer „noch einmal" drueckt, hat der vorigen Messung gerade widersprochen.
 */
function neuMessen() {
  ablauf.gemessen = { ab: null, auf: null };
  messfahrtStarten("ab");
}

/**
 * Ein Takt waehrend der Messfahrt: Zuwachs nachrechnen, Stillstand erkennen.
 */
function pruefen() {
  const fahrt = ablauf.fahrt;
  if (!fahrt) return;

  const jetzt = Date.now();
  const stand = zaehlerstand(fahrt.richtung);
  if (stand !== null && stand - fahrt.basis > fahrt.zuwachs) {
    fahrt.zuwachs = stand - fahrt.basis;
    fahrt.zuletztBewegt = jetzt;
    fahrt.angelaufen = true;
  }

  // Die Referenzfahrt endet nicht an einem Tastendruck, sondern daran, dass
  // die Anlage wieder eine Position hat. Von da an ist der Schieber frei und
  // die Kontrollfahrt moeglich.
  if (fahrt.zweck === "referenzieren" && positionBekannt()) {
    kontrollfahrtStarten();
    return;
  }

  // Solange der erste bestromte Takt aussteht, laeuft nur die Anlaufgeduld:
  // die Umschaltpause gehoert zur Fahrt, nicht zum Fehler.
  const frist = fahrt.angelaufen ? STILLSTANDSGRENZE : ANLAUFGEDULD;
  const seit = fahrt.angelaufen ? fahrt.zuletztBewegt : fahrt.begonnen;
  if (jetzt - seit > frist) {
    abgebrochen(fahrt);
    return;
  }

  uhrZeichnen();
}

function positionBekannt() {
  const stand = antriebsstand(ablauf.geraet?.antrieb);
  return typeof stand?.position_prozent === "number";
}

/**
 * Die Fahrt hat von selbst aufgehoert — der Zaehler steht, obwohl niemand
 * angehalten hat.
 *
 * Zwei Ursachen, und beide gehoeren dem Bediener gesagt statt in eine Zahl
 * eingerechnet: die Abschaltgrenze war kuerzer als die Fahrdauer, oder es
 * floss ueberhaupt nie Strom.
 */
function abgebrochen(fahrt) {
  aufraeumen(false);
  ablauf.schritt = "vorbereitung";
  const geraet = ablauf.geraet;
  const grenze = Number.isFinite(geraet?.abschaltgrenze_ms)
    ? ` Die Abschaltgrenze steht auf ${sekunden(geraet.abschaltgrenze_ms)} s.`
    : "";
  warnen(
    fahrt.angelaufen
      ? "Der Antrieb hat von selbst abgeschaltet, bevor Sie eine Endlage " +
          `gemeldet haben — vermutlich die Abschaltgrenze.${grenze} ` +
          "Erhöhen Sie sie in der Konfiguration über die erwartete Fahrdauer " +
          "und messen Sie erneut."
      : "Es ist kein Strom geflossen. Prüfen Sie in der Konfiguration, ob " +
          "beide Fahrtrichtungen zugeordnet sind, und ob der Bus läuft."
  );
  zeichnen();
}

/** Der Bediener meldet: der Behang steht. */
function stillstandGemeldet() {
  const fahrt = ablauf.fahrt;
  const geraet = ablauf.geraet;
  if (!fahrt || !geraet) return;

  // Erst anhalten, dann rechnen. Der Zuwachs, der zwischen Tastendruck und
  // wirklichem Halt noch anfaellt, gehoert nicht in die Messung: der Behang
  // stand da schon.
  const gemessen = fahrt.zuwachs;
  aufraeumen(false);

  ablauf.gemessen[fahrt.richtung] = gemessen;
  if (fahrt.richtung === "ab") {
    // Weiter aufwaerts. Die Umschaltpause der Sicherheitsschicht liegt
    // dazwischen und wird nicht mitgezaehlt — der Zaehler steht in ihr still.
    wechsel((befehl) => (befehl === "halt" ? halten(geraet) : messfahrtStarten("auf")));
    return;
  }
  halten(geraet);
  ablauf.schritt = "ergebnis";
  zeichnen();
}

/** Der gespeicherte Wert: der groessere der beiden. Siehe den Modulkopf. */
function eingetragen() {
  return Math.max(ablauf.gemessen.ab || 0, ablauf.gemessen.auf || 0);
}

async function uebernehmen() {
  const geraet = ablauf.geraet;
  const fahrdauer = eingetragen();
  if (!geraet || fahrdauer <= 0) return;

  try {
    // „gemessen" darf nur sagen, wer wirklich gemessen hat — und das ist
    // genau dieser Ablauf. Jeder andere Weg in die Fahrdauer ist eine
    // Handeingabe und wird auch so festgehalten.
    await api.geraetAendern(geraet.id, {
      fahrdauer_ms: fahrdauer,
      fahrdauer_herkunft: "gemessen",
    });
  } catch (fehler) {
    // Der haeufige Fall: die Abschaltgrenze liegt unter Fahrdauer samt
    // Zuschlag, und der Stimmigkeitstrichter weist ab. Seine Meldung sagt das
    // genauer, als es hier stuende — deshalb steht sie unveraendert da.
    warnen(fehler.message);
    return;
  }

  ablauf.schritt = "gespeichert";
  melden(`${geraet.name}: Fahrdauer ${sekunden(fahrdauer)} s übernommen.`);
  if (ablauf.fertig) ablauf.fertig();
  zeichnen();
}

/**
 * Die Kontrollfahrt auf die Mitte — in zwei Zuegen.
 *
 * # Warum vorher noch einmal gefahren werden muss
 *
 * Eine neue Fahrdauer **verwirft die Position**, und das zu Recht: die
 * Schaetzung lebt in Zeit, und eine Zeit aus der alten Rechnung zeigte nach
 * dem Nachmessen auf eine andere Stelle. Nach dem Uebernehmen ist die Lage
 * also unbekannt, so genau die Messung auch war — auf eine Position fahren
 * laesst sich damit nicht.
 *
 * Deshalb faehrt der Ablauf erst noch einmal aufwaerts. Der Behang steht
 * dabei schon oben und bewegt sich nicht; der Rohrmotor haengt an seiner
 * eigenen Endabschaltung, und bestromt wird nur, bis die Anlage eine
 * Fahrdauer lang in dieselbe Richtung gezaehlt hat. Das ist genau, was ein
 * gewoehnliches Antippen auch tut.
 */
function kontrollfahrtVorbereiten() {
  if (positionBekannt()) {
    kontrollfahrtStarten();
    return;
  }
  fahrtStarten("auf", "referenzieren");
}

async function kontrollfahrtStarten() {
  aufraeumen(false);
  const geraet = ablauf.geraet;
  if (!geraet) return;
  ablauf.schritt = "kontrolle";
  zeichnen();
  try {
    await api.geraetFahrziel(geraet.id, 50);
  } catch (fehler) {
    warnen(fehler.message);
  }
}

// ----- Anzeige ---------------------------------------------------------------

function sekunden(ms) {
  return (ms / 1000).toFixed(1).replace(".", ",");
}

function warnen(text) {
  const feld = ablauf.dialog?.querySelector(".messung-warnung");
  if (!feld) return;
  feld.textContent = text || "";
  feld.hidden = !text;
}

function uhrZeichnen() {
  const uhr = ablauf.dialog?.querySelector(".messung-uhr");
  if (!uhr) return;
  const laeuft = Boolean(ablauf.fahrt);
  uhr.hidden = !laeuft;
  if (laeuft) uhr.textContent = `${sekunden(ablauf.fahrt.zuwachs)} s`;
}

/** Die Beschriftung je Schritt: Titel, Text und die Tasten darunter. */
function seite() {
  const name = ablauf.geraet?.name || "Antrieb";
  switch (ablauf.schritt) {
    case "ab":
      return {
        titel: "Ganz ab fahren",
        text:
          "Der Antrieb fährt jetzt nach unten. Sehen Sie hin und drücken Sie, " +
          "sobald sich nichts mehr bewegt.",
        tasten: [{ text: "Steht unten", haupt: true, tun: stillstandGemeldet }],
      };
    case "auf":
      return {
        titel: "Ganz auf fahren",
        text:
          "Jetzt nach oben — das ist die eigentliche Messung. Wieder drücken, " +
          "sobald sich nichts mehr bewegt.",
        tasten: [{ text: "Steht oben", haupt: true, tun: stillstandGemeldet }],
      };
    case "ergebnis": {
      const fahrdauer = eingetragen();
      return {
        titel: "Gemessen",
        text:
          `Abwärts ${sekunden(ablauf.gemessen.ab || 0)} s, ` +
          `aufwärts ${sekunden(ablauf.gemessen.auf || 0)} s. ` +
          `Eingetragen wird ${sekunden(fahrdauer)} s — der größere der beiden ` +
          "Werte, weil der Behang bergauf langsamer läuft.",
        tasten: [
          { text: "Übernehmen", haupt: true, tun: uebernehmen },
          { text: "Noch einmal messen", tun: neuMessen },
          { text: "Verwerfen", tun: () => ablauf.dialog.close() },
        ],
      };
    }
    case "referenzieren":
      return {
        titel: "Position herstellen",
        text:
          "Der Rollladen steht schon oben und bewegt sich nicht. Die Anlage " +
          "fährt trotzdem noch einmal dagegen: mit der neuen Fahrdauer rechnet " +
          "sie neu und muss die Endlage einmal selbst erreicht haben, bevor " +
          "sie eine Position nennen darf. Das dauert etwa eine Fahrdauer.",
        tasten: [{ text: "Abbrechen", tun: () => ablauf.dialog.close() }],
      };
    case "kontrolle":
      return {
        titel: "Kontrollfahrt",
        text:
          "Der Rollladen fährt auf 50 %. Steht er danach ungefähr auf halber " +
          "Höhe, stimmt die gemessene Fahrdauer. Steht er deutlich daneben, " +
          "messen Sie noch einmal — und achten Sie darauf, erst zu drücken, " +
          "wenn sich wirklich nichts mehr bewegt.",
        tasten: [{ text: "Fertig", haupt: true, tun: () => ablauf.dialog.close() }],
      };
    case "gespeichert":
      return {
        titel: "Übernommen",
        text:
          `${sekunden(eingetragen())} s sind eingetragen. Die Position gilt ` +
          "vorerst als unbekannt — mit einer neuen Fahrdauer wäre jede aus der " +
          "alten Rechnung falsch. Die Kontrollfahrt stellt sie wieder her und " +
          "prüft dabei die Zahl.",
        tasten: [
          { text: "Kontrollfahrt auf 50 %", haupt: true, tun: kontrollfahrtVorbereiten },
          { text: "Fertig", tun: () => ablauf.dialog.close() },
        ],
      };
    default:
      return {
        titel: `Fahrdauer messen — ${name}`,
        text:
          "Der Antrieb fährt zweimal ganz durch, einmal ab und einmal auf. " +
          "Sie melden jeweils, wenn er steht; die Anlage misst dabei selbst, " +
          "wie lange Strom geflossen ist. Sorgen Sie vorher dafür, dass der " +
          "Weg frei ist. Abbrechen hält sofort an.",
        tasten: [
          { text: "Messung beginnen", haupt: true, tun: neuMessen },
          { text: "Abbrechen", tun: () => ablauf.dialog.close() },
        ],
      };
  }
}

function zeichnen() {
  const dialog = ablauf.dialog;
  if (!dialog) return;

  const { titel, text, tasten } = seite();
  dialog.querySelector(".messung-titel").textContent = titel;
  dialog.querySelector(".messung-text").textContent = text;

  const platz = dialog.querySelector(".messung-tasten");
  platz.replaceChildren();
  for (const eintrag of tasten) {
    const taste = document.createElement("button");
    taste.type = "button";
    taste.className = eintrag.haupt ? "taste taste-eingriff" : "taste";
    taste.textContent = eintrag.text;
    taste.addEventListener("click", eintrag.tun);
    platz.append(taste);
  }

  // Waehrend einer Messfahrt steht keine alte Warnung mehr da: sie bezoege
  // sich auf einen Versuch, den es nicht mehr gibt.
  if (ablauf.fahrt) warnen("");
  uhrZeichnen();
}
