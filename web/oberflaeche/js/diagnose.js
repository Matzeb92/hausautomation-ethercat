/**
 * Die Diagnoseansicht — der dritte Bereich aus `docs/oberflaeche.md`.
 *
 * Zweck: beim Einmessen des Schaltschranks und bei der Fehlersuche sehen, was
 * die Anlage **wirklich** tut. Nicht, was die Konfiguration behauptet.
 *
 * # Warum Gruen und Rot ausgerechnet hier
 *
 * `docs/gestaltung.md` haelt die beiden Farben fuer diese Ansicht frei. Hier
 * geht es um das nackte Bit an der Klemme, ohne Deutung — und haetten Gruen und
 * Rot in der Bedienung schon eine Bedeutung, koennten sie hier keine mehr
 * bekommen.
 *
 * Die Farbe traegt die Aussage trotzdem nie allein: daneben steht der
 * Zustandstext, und die Form unterscheidet sich ebenfalls. Rot-Gruen ist die
 * haeufigste Farbschwaeche, und eine Kanalliste, die nur ueber den Farbton
 * spricht, waere fuer einen Teil der Nutzer eine Liste gleich aussehender
 * Punkte.
 *
 * # Wie die Liste bei zweihundert Kanaelen fluessig bleibt
 *
 * Das ist die Frage, an der diese Ansicht steht oder faellt. Bei 5 ms Takt und
 * dem Abholtakt des WebSockets kommt mehrmals je Sekunde eine Nachricht, und
 * eine Anlage mit zwanzig Klemmen hat leicht zweihundert Kanaele.
 *
 * Vier Dinge zusammen halten das aus:
 *
 * 1. **Das DOM entsteht einmal.** Beim Laden wird je Kanal eine Zeile gebaut
 *    und ihre Griffe in [`kanalzeilen`] abgelegt. Eine WS-Nachricht rendert
 *    **nie** neu — sie fasst nur die Griffe an.
 * 2. **Nur geaenderte Zeilen werden angefasst.** Jede Zeile merkt sich ihren
 *    zuletzt gezeichneten Zustand; stimmt der abgeleitete ueberein, passiert
 *    gar nichts. Ohne das waeren es zweihundert `dataset`-Schreibvorgaenge je
 *    Nachricht auch in einem stillen Haus, und jeder einzelne stoesst eine
 *    Stilrechnung an. Mit ihm ist der Normalfall null.
 * 3. **Ein Zeichenlauf je Bild.** Die Rueckrufe sammeln sich in einem
 *    `requestAnimationFrame`. Kommen zwei Nachrichten zwischen zwei Bildern,
 *    wird einmal gezeichnet — und liegt die Ansicht im Hintergrund, haelt der
 *    Browser sie von selbst an.
 * 4. **Der Filter blendet aus, statt neu zu bauen.** Er setzt ein
 *    `data-filter` am Behaelter, die Auswahl macht CSS. Kein Element wird dafuer
 *    erzeugt oder zerstoert.
 *
 * Was hier bewusst **nicht** steht, ist virtualisiertes Scrollen: zweihundert
 * Zeilen sind dafuer zu wenig, und es kostet die Bedienbarkeit mit dem Finger.
 */

import * as api from "./api.js";
import * as befehle from "./befehle.js";
import { melden } from "./meldung.js";
import { beobachten, buszustand, wert } from "./verbindung.js";
import { messwerttext, schaltziel, zustandAbleiten, zustandstext, ZUSTAND } from "./zustand.js";

/**
 * Adresse auf die Griffe ihrer Zeile.
 *
 * `zuletzt` ist der Kern der Sparsamkeit aus dem Kopf dieser Datei: der
 * zuletzt gezeichnete Zustand. Steht er noch, wird die Zeile nicht angefasst.
 */
const kanalzeilen = new Map();

/** Ob die Ansicht schon einmal geladen wurde. */
let geladen = false;

/** Angeforderter, noch nicht ausgefuehrter Zeichenlauf. */
let bild = null;

// ----- Laden -----------------------------------------------------------------

/**
 * Holt alles, was die Ansicht braucht — vier Abfragen auf einmal.
 *
 * Nebenlaeufig und nicht nacheinander: sie haengen nicht voneinander ab, und am
 * Panel ist der Unterschied zwischen einer und vier Wartezeiten sichtbar.
 */
export async function laden() {
  const [zustand, strang, kanaele, stimmigkeit] = await Promise.all([
    api.bus(),
    api.strang(),
    api.klemmen(),
    api.stimmigkeit(),
  ]);

  geladen = true;
  zahlenZeichnen(zustand);
  strangZeichnen(strang);
  kanaeleAufbauen(kanaele.klemmen);
  stimmigkeitZeichnen(stimmigkeit);
}

/** Nach einem Scan oder einer Konfigurationsaenderung neu holen. */
export async function erneuern() {
  if (!geladen) return;
  await laden();
}

// ----- Buszustand ------------------------------------------------------------

/**
 * Die Betriebszahlen des Zyklus.
 *
 * Der **Takt** steht bewusst voran und ist als Sollwert beschriftet: ohne ihn
 * sagt keine der Zahlen darunter etwas. Eine laengste Taktluecke von 40 ms ist
 * bei 5 ms Takt ein Alarm und bei 50 ms Takt belanglos.
 */
function zahlenZeichnen(zustand) {
  const stoerung = zustand.stoerung;
  const zahlen = document.getElementById("diagnose-zahlen");

  zahlen.replaceChildren(
    kennzahl("Takt (Sollwert)", `${zustand.zyklus.takt_ms} ms`),
    kennzahl("Takte", zustand.zyklus.takte),
    kennzahl("Verspätete Takte", zustand.zyklus.verspaetete_takte, {
      // Ein einzelner Aussetzer von 200 ms sieht hier aus wie eine
      // Verspätung um eine Mikrosekunde. Die Zahl daneben sagt, wie weit.
      warnung: zustand.zyklus.verspaetete_takte > 0,
    }),
    kennzahl("Längste Taktlücke", `${zustand.zyklus.laengste_taktluecke_ms} ms`, {
      // Der Klemmen-Watchdog schlägt nach rund 100 ms zu. Nähert sich der Wert
      // dem an, fällt im Haus gleich das Licht aus — das ist keine Statistik
      // mehr, sondern eine Vorwarnung.
      warnung: zustand.zyklus.laengste_taktluecke_ms >= WATCHDOG_NAEHE,
    }),
    kennzahl("Fehlschläge gesamt", stoerung.fehlschlaege_gesamt, {
      warnung: stoerung.fehlschlaege_gesamt > 0,
    }),
    kennzahl("Fehlschläge in Folge", stoerung.fehlschlaege_in_folge, {
      warnung: stoerung.fehlschlaege_in_folge > 0,
    }),
    kennzahl("Wiederherstellungsversuche", stoerung.versuche, {
      warnung: stoerung.versuche > 0,
    }),
    kennzahl("Zuordnungsfehler", stoerung.zuordnungsfehler, {
      warnung: stoerung.zuordnungsfehler > 0,
    }),
    kennzahl("Datenpunkte", zustand.zyklus.datenpunkte),
    kennzahl("Scans", zustand.zyklus.scans),
    kennzahl("Zuletzt gescannt", zeitpunkt(zustand.busse[0]?.zuletzt_gescannt)),
    // Der Grund steht am Ende und über die ganze Breite: er ist ein Satz und
    // keine Zahl.
    kennzahl("Letzter Grund", stoerung.letzter_grund || "—", {
      breit: true,
      warnung: Boolean(stoerung.letzter_grund),
    })
  );
}

/**
 * Ab wann die längste Taktlücke eine Vorwarnung ist, in Millisekunden.
 *
 * Der Klemmen-Watchdog schlägt nach rund 100 ms zu (`docs/hardware.md`). Die
 * Hälfte davon ist früh genug, um es zu bemerken, und weit genug weg vom
 * normalen Betrieb, um nicht dauernd zu leuchten.
 */
const WATCHDOG_NAEHE = 50;

function kennzahl(name, inhalt, { warnung = false, breit = false } = {}) {
  const kasten = document.createElement("div");
  if (breit) kasten.className = "kennzahl-breit";
  if (warnung) kasten.dataset.warnung = "ja";

  const titel = document.createElement("dt");
  titel.textContent = name;
  const wertfeld = document.createElement("dd");
  wertfeld.textContent = inhalt;

  kasten.append(titel, wertfeld);
  return kasten;
}

const ZEITPUNKT = new Intl.DateTimeFormat("de-DE", {
  dateStyle: "short",
  timeStyle: "short",
});

/** Unix-Sekunden als lesbarer Zeitpunkt. `null` wird zum Strich, nie zu 1970. */
function zeitpunkt(sekunden) {
  if (typeof sekunden !== "number") return "nie";
  return ZEITPUNKT.format(new Date(sekunden * 1000));
}

// ----- Strang ----------------------------------------------------------------

/**
 * Die Geraete am Bus, lueckenlos.
 *
 * Das Stueck, das ohne den `Scanfund` aus `ha-kern` nicht ginge: ein Koppler
 * hat keine Kanaele und steht deshalb in keiner Klemmenliste. Im Schaltschrank
 * steht er sehr wohl, und wer dort die dritte Klemme von links sucht, zaehlt
 * ihn mit.
 */
function strangZeichnen(strang) {
  const behaelter = document.getElementById("diagnose-strang");
  behaelter.replaceChildren();

  // „Noch nicht gescannt" ist etwas anderes als „nichts am Bus". Das zweite
  // waere eine Behauptung über einen Schaltschrank, in den niemand gesehen hat.
  if (!strang.gescannt) {
    const hinweis = document.createElement("p");
    hinweis.className = "hinweis";
    hinweis.textContent =
      "Seit dem Start wurde nicht erfolgreich gescannt. Was am Bus hängt, " +
      "ist deshalb unbekannt — die Kanäle unten stammen aus der gespeicherten " +
      "Konfiguration.";
    behaelter.append(hinweis);
    return;
  }

  for (const geraet of strang.geraete) {
    behaelter.append(strangzeile(geraet));
  }
}

function strangzeile(geraet) {
  const zeile = document.createElement("div");
  zeile.className = "strangzeile";
  zeile.dataset.erkennung = geraet.erkennung;

  const position = document.createElement("span");
  position.className = "merkmal";
  position.textContent = `Position ${geraet.position}`;

  const typ = document.createElement("span");
  typ.className = "typ";
  // Ohne Treiber gibt es keinen Namen. Einen zu erfinden hiesse zu behaupten,
  // die Anlage kenne das Gerät — sie kennt nur seine Nummern.
  typ.textContent = geraet.typ
    ? `${geraet.hersteller} ${geraet.typ}`
    : "unbekannter Typ";

  zeile.append(position, typ);

  if (geraet.ohne_prozessdaten) {
    zeile.append(merkmal("ohne Prozessdaten", "Koppler oder Abzweig — nichts zu benennen, nichts zu schalten"));
  } else {
    zeile.append(
      merkmal(
        `${geraet.eingangsbytes} E / ${geraet.ausgangsbytes} A Byte`,
        "Bytes im Eingangs- und im Ausgangsabbild"
      )
    );
  }

  zeile.append(erkennungsmerkmal(geraet));

  // Die gemeldete Kennung — das, was beim unbekannten Typ als Einziges
  // dasteht, und das, womit sich ein Treiber schreiben lässt.
  const kennung = document.createElement("span");
  kennung.className = "kennung";
  kennung.textContent =
    `0x${geraet.hersteller_id.toString(16)} · ` +
    `0x${geraet.produkt_id.toString(16)} · Rev ${geraet.revision}`;
  kennung.title = "Hersteller-ID, Produkt-ID, Revision — wie das Gerät sich meldet";
  zeile.append(kennung);

  return zeile;
}

/**
 * Sagt, wie gut die Anlage das Geraet einordnen konnte — und was zu tun ist.
 *
 * Die drei Faelle sind bewusst getrennt: „kein Treiber" und „Abbild passt
 * nicht" fuehren im Schaltschrank zu verschiedenen Handgriffen, und beides als
 * „nicht erkannt" zu melden hiesse, den Nutzer raten zu lassen.
 */
function erkennungsmerkmal(geraet) {
  switch (geraet.erkennung) {
    case "erkannt":
      return merkmal("erkannt", "Treiber vorhanden, Prozessabbild stimmt");
    case "kein_treiber":
      return merkmal(
        "kein Treiber",
        "Für diesen Typ gibt es in der Anlage keinen Treiber. Das Gerät läuft " +
          "ohne Kanäle mit und hält seine Position besetzt — die Adressen der " +
          "Klemmen dahinter bleiben stabil."
      );
    case "abbild_passt_nicht":
      return merkmal(
        "Abbild passt nicht",
        "Der Treiber für diesen Typ erwartet eine andere Größe des " +
          "Prozessabbilds, als das Gerät meldet. Es steckt eine andere Klemme " +
          "im Strang, als die Kennung behauptet. Kanäle entstehen daraus " +
          "keine — lieber keine als falsch zugeordnete Bits."
      );
    default:
      // Kommt im Backend eine vierte Variante dazu, steht hier wenigstens
      // etwas Wahres, statt dass die Zeile stillschweigend leer bleibt.
      return merkmal(geraet.erkennung, "Unbekannte Einordnung");
  }
}

function merkmal(text, titel) {
  const feld = document.createElement("span");
  feld.className = "merkmal";
  feld.textContent = text;
  if (titel) feld.title = titel;
  return feld;
}

// ----- Kanaele ---------------------------------------------------------------

/**
 * Baut die Kanalliste **einmal** auf, nach Klemme und Position gegliedert.
 *
 * Danach fasst [`zeichnen`] nur noch die hier abgelegten Griffe an. Siehe den
 * Kopf dieser Datei.
 */
function kanaeleAufbauen(klemmen) {
  const behaelter = document.getElementById("diagnose-kanaele");
  behaelter.replaceChildren();
  kanalzeilen.clear();

  if (klemmen.length === 0) {
    const leer = document.createElement("p");
    leer.className = "leise";
    leer.textContent = "Noch keine Klemmen bekannt. Bus scannen.";
    behaelter.append(leer);
    kanalzahlZeichnen();
    return;
  }

  for (const klemme of klemmen) {
    behaelter.append(klemmenblock(klemme));
  }

  kanalzahlZeichnen();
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
    block.append(diagnosezeile(kanal));
  }
  return block;
}

/**
 * Eine Kanalzeile: Lampe, Adresse, Richtung, Name, Gerät — und beim Ausgang
 * eine Schaltflaeche.
 *
 * Die Merkmale, nach denen der Filter aussucht, stehen als `data-` am Element.
 * Damit entscheidet CSS, was sichtbar ist, und ein Filterwechsel kostet keinen
 * Neuaufbau.
 */
function diagnosezeile(kanal) {
  const zeile = document.createElement("div");
  zeile.className = "kanal diagnosekanal";
  zeile.dataset.richtung = kanal.richtung;
  zeile.dataset.benannt = kanal.benannt ? "ja" : "nein";

  // Die Lampe zuerst: sie ist das, wonach beim Einmessen gesucht wird.
  const lampe = document.createElement("span");
  lampe.className = "lampe";

  const zustandstextfeld = document.createElement("span");
  zustandstextfeld.className = "lampentext";

  const adresse = document.createElement("span");
  adresse.className = "kanaladresse";
  adresse.textContent = kanal.adresse;

  const richtung = document.createElement("span");
  richtung.className = "merkmal";
  richtung.textContent = kanal.richtung === "ausgang" ? "Ausgang" : "Eingang";

  zeile.append(lampe, zustandstextfeld, adresse, richtung);

  // Name und Gerät nur, wo es sie gibt. Eine leere Spalte „—" verbrauchte in
  // jeder der zweihundert Zeilen Platz für nichts.
  if (kanal.benannt) {
    const name = document.createElement("span");
    name.className = "kanalname";
    name.textContent = kanal.datenpunkt;
    zeile.append(name);
  }

  if (kanal.bezeichnung) {
    const bezeichnung = document.createElement("span");
    bezeichnung.className = "merkmal";
    bezeichnung.textContent = kanal.bezeichnung;
    zeile.append(bezeichnung);
  }

  let schalter = null;

  if (kanal.antrieb) {
    // Ein Kanal, der zu einem Antrieb gehört, wird gefahren und nicht
    // geschaltet. Die Sicherheitsschicht weist einen Schaltbefehl auf ihn ab —
    // eine Schaltfläche dafür wäre eine, die nichts tut, und das ist schlechter
    // als keine. Stattdessen sagt die Zeile, warum.
    zeile.append(
      merkmal(
        "Antrieb",
        "Gehört zu einem Antrieb und wird über das Gerät gefahren, nicht " +
          "einzeln geschaltet. Die Richtungsverriegelung lässt einen " +
          "Einzelbefehl nicht zu."
      )
    );
  } else if (kanal.art === "analog") {
    // Ein Analogkanal trägt keinen Schaltzustand, also gibt es hier nichts
    // umzuschalten. Ein Ausgang nimmt einen **Wert** an, und den stellt man am
    // Gerät; ein Eingang mißt. Die Sicherheitsschicht weist einen Schaltbefehl
    // auf beiden ab — eine Taste dafür wäre eine, die nichts tut.
    zeile.append(
      merkmal(
        "Analog",
        kanal.richtung === "ausgang"
          ? "Führt einen Wert und keinen Schaltzustand. Gestellt wird er über das Gerät."
          : "Ein Meßwert. Er wird gemeldet, nicht geschaltet."
      )
    );
  } else if (kanal.richtung === "ausgang") {
    // Einmessen: jeder Ausgang ist hier einzeln schaltbar, auch unbenannt. Der
    // Befehl nimmt denselben Weg wie jede andere Bedienung — Befehlsqueue,
    // Sicherheitsschicht. Kein Sondermodus, keine Umgehung.
    // Eine schlichte Taste und nicht der zustandsfarbige `.kanalschalter` der
    // Konfiguration: hier traegt die Lampe den Zustand. Zwei Elemente in
    // derselben Zeile, die beide denselben Zustand faerben, waeren eine
    // Verdopplung — und die Lampe ist die genauere von beiden.
    schalter = document.createElement("button");
    schalter.type = "button";
    schalter.className = "taste kanaltaste";
    schalter.textContent = "Schalten";
    schalter.addEventListener("click", () => kanalSchalten(kanal));
    zeile.append(schalter);
  }

  // Ueber die Adresse und nicht ueber den Datenpunkt: die Adresse ist je
  // Klemme eindeutig, der Datenpunkt eines unbenannten Kanals ist seine
  // Adresse — ein benannter Datenpunkt koennte also mit der Adresse eines
  // anderen zusammenfallen und dessen Zeile aus der Liste draengen.
  kanalzeilen.set(kanal.adresse, {
    kanal,
    lampe,
    text: zustandstextfeld,
    schalter,
    zuletzt: null,
  });

  return zeile;
}

/**
 * Schaltet einen einzelnen Kanal — ueber denselben Befehlsweg wie jede andere
 * Bedienung.
 *
 * Der Zielwert kommt aus [`schaltziel`]: aus „an" wird aus, aus allem anderen
 * wird an. Ein Kanal, dessen Zustand niemand kennt, laesst sich damit
 * einschalten, und genau das ist beim Einmessen gemeint.
 */
async function kanalSchalten(kanal) {
  const ziel = schaltziel(wert(kanal.datenpunkt));
  befehle.vermerken(kanal.datenpunkt, ziel);

  try {
    await api.datenpunktSchalten(kanal.datenpunkt, ziel);
  } catch (fehler) {
    // Der Vermerk muss weg, sonst wartete die Zeile auf eine Rückmeldung zu
    // einem Befehl, den die Anlage nie angenommen hat.
    befehle.verwerfen(kanal.datenpunkt);
    melden(`${kanal.adresse}: ${fehler.message}`, "fehler");
  }
}

// ----- Filter ----------------------------------------------------------------

/**
 * Der Filter setzt ein Merkmal am Behaelter — mehr nicht.
 *
 * Welche Zeilen dazu passen, entscheidet CSS. Bei zweihundert Kanaelen waere
 * jeder Filterwechsel sonst ein vollstaendiger Neuaufbau der Liste, samt
 * Verlust aller Griffe in [`kanalzeilen`].
 */
function filterSetzen(filter) {
  document.getElementById("diagnose-kanaele").dataset.filter = filter;

  for (const taste of document.querySelectorAll(".filtertaste")) {
    taste.setAttribute("aria-pressed", String(taste.dataset.filter === filter));
  }

  kanalzahlZeichnen();
}

/**
 * Sagt, wie viele Kanaele gerade zu sehen sind.
 *
 * Ohne diese Zeile sieht eine leere Liste nach einem Fehler aus, dabei hat nur
 * der Filter alles ausgeblendet — „0 von 214" beantwortet das sofort.
 *
 * Gezaehlt wird an den Daten und nicht am DOM: das Ausblenden macht CSS ueber
 * `data-filter`, und die Sichtbarkeit von zweihundert Elementen zurueckzulesen
 * zwaenge den Browser jedes Mal zu einer vollstaendigen Stilrechnung.
 */
function kanalzahlZeichnen() {
  const filter = document.getElementById("diagnose-kanaele").dataset.filter;
  const gesamt = kanalzeilen.size;
  let sichtbar = 0;
  for (const { kanal } of kanalzeilen.values()) {
    if (passtZumFilter(kanal, filter)) sichtbar += 1;
  }

  const zeile = document.getElementById("diagnose-kanalzahl");
  zeile.textContent =
    sichtbar === gesamt
      ? `${gesamt} Kanäle`
      : `${sichtbar} von ${gesamt} Kanälen — der Rest ist ausgeblendet, nicht fort.`;
}

/**
 * Dieselbe Auswahl, die das CSS trifft — nur zum Zaehlen.
 *
 * Zwei Orte fuer eine Regel sind einer zu viel; sie stehen hier bewusst
 * nebeneinander im Kommentar, damit beim Aendern beide auffallen. Das CSS
 * waehlt ueber `[data-filter]` am Behaelter und `[data-richtung]` /
 * `[data-benannt]` an der Zeile.
 */
export function passtZumFilter(kanal, filter) {
  switch (filter) {
    case "eingang":
      return kanal.richtung === "eingang";
    case "ausgang":
      return kanal.richtung === "ausgang";
    case "benannt":
      return kanal.benannt;
    default:
      return true;
  }
}

// ----- Stimmigkeit -----------------------------------------------------------

/**
 * Was die Konfiguration in sich selbst widerspricht.
 *
 * Geprueft wird dasselbe wie beim Einspielen einer Sicherung. Ohne diese
 * Anzeige liegt ein Verstoss jahrelang unbemerkt und schlaegt erst dann zu —
 * also ausgerechnet dann, wenn jemand ohnehin gerade ein Problem hat.
 */
function stimmigkeitZeichnen(bericht) {
  const behaelter = document.getElementById("diagnose-stimmigkeit");
  behaelter.replaceChildren();

  if (bericht.stimmig) {
    const gut = document.createElement("p");
    gut.className = "leise";
    gut.textContent = "Keine Verstöße. Die Konfiguration ist in sich stimmig.";
    behaelter.append(gut);
    return;
  }

  for (const verstoss of bericht.verstoesse) {
    const zeile = document.createElement("p");
    zeile.className = "befund";
    // Ein Verstoß ist immer schwerwiegend: er hält das Einspielen einer
    // Sicherung auf. Es gibt hier keine harmlose Sorte.
    zeile.dataset.schwer = "ja";
    zeile.textContent = verstoss.meldung;
    zeile.title = verstoss.kennung;
    behaelter.append(zeile);
  }
}

// ----- Zeichnen --------------------------------------------------------------

/**
 * Uebernimmt die gemeldeten Werte in die Zeilen — und faellt sonst nicht auf.
 *
 * Angefordert wird ein Bild, nicht sofort gezeichnet: kommen zwischen zwei
 * Bildern mehrere WS-Nachrichten, wird trotzdem nur einmal gezeichnet. Liegt
 * die Ansicht im Hintergrund, haelt der Browser `requestAnimationFrame` von
 * selbst an — dann kostet ein stiller Lauf gar nichts.
 */
export function zeichnen() {
  if (bild !== null) return;
  bild = requestAnimationFrame(() => {
    bild = null;
    zeilenZeichnen();
  });
}

function zeilenZeichnen() {
  const jetzt = Date.now();

  // Unbedingt und nicht nur bei einer Wertaenderung: der Bus kann stoeren,
  // ohne dass sich ein einziger Kanal bewegt — und genau dann ist der Hinweis
  // am wichtigsten. Ein `dataset`-Schreibvorgang je Bild ist dafuer nichts.
  busstandUebernehmen();

  for (const teile of kanalzeilen.values()) {
    const kanal = teile.kanal;
    // Ein Analogkanal hat keinen der fünf Zustände: er ist weder an noch aus,
    // sondern hat eine Zahl — oder eben keine. Grün und Rot gehören hier dem
    // nackten Bit, und eine Temperatur ist keines.
    if (kanal.art === "analog") {
      const gemessen = kanal.verfuegbar ? wert(kanal.datenpunkt) : null;
      const text = messwerttext(gemessen, kanal.einheit);
      if (text === teile.zuletzt) continue;
      teile.zuletzt = text;
      teile.lampe.dataset.zustand =
        typeof gemessen === "number" ? "gemeldet" : ZUSTAND.unbekannt;
      teile.text.textContent = kanal.verfuegbar ? text : "nicht am Bus";
      continue;
    }

    const zustand = zustandAbleiten({
      wert: wert(kanal.datenpunkt),
      verfuegbar: kanal.verfuegbar,
      befehl: befehle.offenerBefehl(kanal.datenpunkt),
      jetzt,
    });

    // Der Kern der Sparsamkeit: steht der Zustand noch, wird die Zeile nicht
    // angefasst. In einem stillen Haus ist das der Normalfall, und dann kostet
    // ein Durchgang nur diesen Vergleich.
    if (zustand === teile.zuletzt) continue;
    teile.zuletzt = zustand;

    teile.lampe.dataset.zustand = zustand;
    teile.text.textContent = zustandstext(zustand, kanal.verfuegbar);

    if (teile.schalter) {
      // Ein Kanal, der nicht am Bus ist, lässt sich nicht schalten. Die
      // Sicherheitsschicht weist den Befehl ohnehin ab; eine Taste, die
      // sichtbar nichts tut, ist schlechter als eine gesperrte.
      teile.schalter.disabled = !kanal.verfuegbar;
    }
  }
}

/**
 * Waehrend einer Busstoerung stimmt keine der angezeigten Zahlen mehr.
 *
 * Sie werden deshalb nicht versteckt — was zuletzt gemeldet wurde, ist eine
 * Aussage ueber die Vergangenheit und beim Suchen nuetzlich —, aber der Block
 * sagt, dass er alt ist.
 */
function busstandUebernehmen() {
  const zustand = buszustand();
  const zahlen = document.getElementById("diagnose-zahlen");
  zahlen.dataset.gestoert = zustand && zustand.gestoert ? "ja" : "nein";
}

// ----- Aufsetzen -------------------------------------------------------------

export function aufsetzen() {
  for (const taste of document.querySelectorAll(".filtertaste")) {
    taste.addEventListener("click", () => filterSetzen(taste.dataset.filter));
  }

  beobachten(zeichnen);
  befehle.beobachten(zeichnen);
}
