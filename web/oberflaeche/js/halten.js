/**
 * Tippen und Halten auf einer Fahrtaste.
 *
 * # Das Aufhoeren ist die Sicherheitsfunktion
 *
 * Ein gehaltener Fahrbefehl gilt im Backend nur 300 ms. Solange der Finger
 * liegt, schickt diese Seite ihn nach; hoert sie auf, steht der Antrieb. Damit
 * ist **das Aufhoeren** und nicht das Anfangen die Stelle, an der es darauf
 * ankommt.
 *
 * Sauberes Loslassen ist dabei nur einer von vielen Wegen, wie ein Finger
 * verschwindet: `pointercancel`, ein Fokuswechsel, ein Tabwechsel, ein
 * Verbindungsabriss, ein abgestuerzter Renderer, ein zugeklappter Deckel — und
 * Wege, die hier niemand aufgezaehlt hat. Eine Liste von Endereignissen waere
 * eine Sperrliste, und die vergessene Zeile ist ein Antrieb, der weiterfaehrt,
 * wenn niemand mehr zusieht.
 *
 * Deshalb ist die Regel andersherum gebaut, in
 * [`nachschubErlaubt`](./zustand.js): **nachgeschickt wird nur, solange positiv
 * feststeht, dass der Finger liegt**, und das wird in jedem Takt neu geprueft.
 * Die Ereignisse unten sind nur der schnellere Weg zum selben Ergebnis; die
 * Zusage haengt nicht an ihnen. Ein verpasstes Ereignis kostet einen Takt.
 *
 * Faellt die Seite ganz aus, feuert der Takt nicht, also wird nichts
 * geschickt, also stoppt der Antrieb. Der Ausfall dieses Moduls ist der
 * sichere Zustand.
 *
 * # Warum ueberhaupt zwei Gesten an einer Taste
 *
 * Kurzes Antippen faehrt bis in die Endlage durch — das ist der Alltagsfall
 * und referenziert nebenbei die Position. Gedrueckthalten faehrt nur, solange
 * der Finger liegt. Welche der beiden gemeint war, weiss man beim Aufsetzen
 * noch nicht.
 *
 * Aufgeloest wird das, indem **sofort** der getastete Befehl geht: der Antrieb
 * laeuft ohne merkliche Verzoegerung an, begrenzt auf 300 ms. Kommt das
 * Loslassen schnell genug, war es ein Tipper, und der durchfahrende Befehl
 * loest den getasteten ab — die Sicherheitsschicht behandelt das als dieselbe
 * Fahrt und faengt die Laufzeitbegrenzung nicht neu an.
 */

import { NACHSCHUBTAKT, nachschubErlaubt } from "./zustand.js";

/**
 * Bis hierhin gilt ein Druck als Tipper.
 *
 * Ueber der Totmannfrist waere sinnlos: dann haette der Antrieb zwischendurch
 * schon gestanden. Deutlich darunter faende kaum jemand die Grenze.
 */
const ANTIPPGRENZE = 250;

/**
 * Reiht die Befehle **einer Geste** so ein, dass sie in der Reihenfolge
 * ankommen, in der sie gemeint waren.
 *
 * # Der Wettlauf, den das ausschliesst
 *
 * Eine Geste schickt mehrere Befehle: beim Tipper den getasteten (Aufsetzen)
 * und den durchfahrenden (Loslassen), beim Halten eine Reihe von Nachschueben
 * und danach den Halt. Ueber HTTP ist die Reihenfolge des **Eintreffens**
 * nicht garantiert — zwei Anfragen koennen ueber zwei Verbindungen laufen und
 * sich ueberholen.
 *
 * Dreht sich dabei ein Paar um, ist das Ergebnis jedes Mal dasselbe: der
 * getastete Befehl gilt zuletzt, und der Antrieb steht nach 300 ms.
 *
 * - Beim **Tipper**: der durchfahrende kommt zuerst an, der getastete
 *   ueberholt ihn. Ein Antippen, das bis zur Endlage sollte, bewegt den
 *   Rollladen einen Fingerbreit.
 * - Beim **Loslassen**: ein noch fliegender Nachschub kommt nach dem Halt an
 *   und startet neue 300 ms — der Antrieb faehrt nach dem Loslassen weiter.
 *
 * Beides ist selten und kaum nachzustellen, also genau die Sorte Fehler, die
 * spaeter niemand findet.
 *
 * # Warum eine Kette genuegt
 *
 * Die API antwortet mit „angenommen", **nachdem** der Befehl in der
 * Befehlsqueue liegt. Wer den naechsten erst nach dieser Antwort abschickt,
 * legt ihn zwangslaeufig dahinter — und die Queue ist eine Reihe, die der
 * Zyklus der Reihe nach leert. Aus „in der richtigen Reihenfolge abgeschickt"
 * wird damit „in der richtigen Reihenfolge angewendet".
 *
 * Ein **gescheiterter** Befehl haelt die Kette nicht auf. Sonst bliebe nach
 * einem abgelehnten Nachschub der Halt liegen — der eine Befehl, der niemals
 * ausfallen darf.
 *
 * # Eine Kette je Taste, nicht je Geste und nicht fuer alle
 *
 * **Nicht global:** eine haengende Anfrage darf nicht das ganze Panel
 * stillegen. Jede Taste hat ihre eigene Kette, und der Schieber benutzt gar
 * keine — betroffen waere hoechstens die eine Taste, an der es haengt.
 *
 * **Aber auch nicht je Geste**, und das ist kein Versehen: die Ketten
 * ueberdauern die Geste absichtlich. Beginnt eine neue, waehrend der Halt der
 * vorigen noch unterwegs ist, muss sie sich dahinter einreihen — sonst
 * ueberholte ihr erster Fahrbefehl den alten Halt, und der wuerde die **neue**
 * Fahrt stoppen. Je Geste zu ketten hiesse, den Wettlauf an der Nahtstelle
 * zwischen zwei Gesten wieder aufzumachen.
 *
 * # Was bleibt
 *
 * Die Kette wartet, solange eine Anfrage laeuft. Begrenzt wird das nicht hier,
 * sondern an der Anfrage selbst: `api.js` gibt jedem Fahrbefehl eine
 * Zeitgrenze von einer Sekunde. Laenger zu warten waere ohnehin sinnlos — ein
 * getasteter Befehl gilt 300 ms, danach ist er ueberholt.
 *
 * Ein abgebrochener Befehl kann trotzdem noch ankommen: der Abbruch beendet
 * das Warten, nicht die Zustellung. Traefe er nach dem Halt ein, faehre der
 * Antrieb noch einmal 300 ms. Das ist der Rest, den diese Kette nicht deckt —
 * begrenzt durch die Totmannfrist, und erst erreichbar, wenn eine Anfrage im
 * eigenen Netz laenger als eine Sekunde braucht und danach doch zugestellt
 * wird.
 */
export function befehlskette() {
  let letzte = Promise.resolve();
  let offen = 0;

  return {
    /** Wie viele Befehle dieser Geste noch unterwegs sind. */
    get offen() {
      return offen;
    },
    einreihen(handlung) {
      offen += 1;
      letzte = letzte
        .then(handlung, handlung)
        .catch(() => {})
        .finally(() => {
          offen -= 1;
        });
      return letzte;
    },
  };
}

/**
 * Macht eine Taste tipp- und haltbar.
 *
 * @param {HTMLElement} taste
 * @param {object} handlungen
 * @param {() => void} handlungen.getastet   Ein gehaltener Fahrbefehl
 * @param {() => void} handlungen.durchfahren Ein Tipper: bis zur Endlage
 * @param {() => void} handlungen.anhalten   Nach dem Loslassen eines Halters
 * @param {() => boolean} handlungen.verbunden Ob die Anlage erreichbar ist
 * @returns {() => void} loest die Ueberwachung wieder
 */
export function haltbar(taste, { getastet, durchfahren, anhalten, verbunden }) {
  let lauf = null;
  // Eine Kette je Taste: alle Befehle dieser Geste gehen der Reihe nach
  // hinunter. Siehe [`befehlskette`] — ohne sie koennen sich der getastete
  // und der durchfahrende Befehl eines Tippers ueberholen.
  const kette = befehlskette();

  /**
   * Beendet den Nachschub. **Mehrfach aufrufbar** — das ist wesentlich: die
   * Ereignisse unten koennen sich ueberschneiden, und jedes muss beenden
   * duerfen, ohne zu wissen, ob ein anderes schon war.
   */
  function beenden(sauber) {
    if (lauf === null) return;
    const gelaufen = lauf;
    lauf = null;
    clearInterval(gelaufen.takt);
    try {
      gelaufen.taste.releasePointerCapture(gelaufen.zeigerId);
    } catch {
      // Der Zeiger war schon weg. Genau dafuer ist dieser Weg mehrfach
      // begehbar.
    }
    taste.removeAttribute("data-gehalten");

    if (!sauber) return;
    // Ein sauberes Loslassen sagt es der Anlage sofort, statt sie in die
    // Totmannfrist laufen zu lassen. **Eine Beschleunigung, keine Zusage:**
    // geht dieser Befehl verloren, steht der Antrieb 300 ms spaeter trotzdem.
    //
    // Durch die Kette und damit **hinter** allem, was diese Geste sonst noch
    // abgeschickt hat: ein Nachschub, der danach ankaeme, startete neue
    // 300 ms.
    const tipper = Date.now() - gelaufen.seit < ANTIPPGRENZE;
    kette.einreihen(() => (tipper ? durchfahren() : anhalten()));
  }

  function pruefen() {
    if (lauf === null) return;
    const erlaubt = nachschubErlaubt({
      // Die einzige Auskunft, die wirklich „der Finger liegt hier" heisst.
      // Ohne Zeigererfassung waere sie nicht zu bekommen: rutscht der Finger
      // von der Taste, gingen die Ereignisse woandershin.
      fingerLiegt: lauf.taste.hasPointerCapture(lauf.zeigerId),
      sichtbar: document.visibilityState === "visible",
      fokus: document.hasFocus(),
      verbunden: verbunden(),
      // Alle fuenf Angaben kommen von aussen oder aus dem DOM. Dieses Modul
      // haengt an keinem anderen — die Pruefseite kann es laden, ohne die
      // halbe Anwendung mitzuziehen.
      imDokument: lauf.taste.isConnected,
      seit: lauf.seit,
      jetzt: Date.now(),
    });

    if (!erlaubt) {
      beenden(false);
      return;
    }
    // Kein zweiter Nachschub, solange der erste unterwegs ist: an langsamem
    // Netz stauten sie sich sonst, und der Antrieb bekaeme nach dem Loslassen
    // noch eine Handvoll Nachzuegler. Ein ausgelassener Takt kostet nichts —
    // die Totmannfrist ist laenger als der Takt.
    if (kette.offen > 0) return;
    kette.einreihen(getastet);
  }

  function beginnen(ereignis) {
    if (lauf !== null) return;
    // Nur der Hauptzeiger, und keine rechte Maustaste.
    if (ereignis.button !== 0 && ereignis.pointerType === "mouse") return;

    try {
      taste.setPointerCapture(ereignis.pointerId);
    } catch {
      // Ohne Erfassung gibt es keine verlaessliche Auskunft ueber den Finger —
      // dann lieber gar nicht halten als blind nachschicken.
      return;
    }

    lauf = {
      taste,
      zeigerId: ereignis.pointerId,
      seit: Date.now(),
      takt: setInterval(pruefen, NACHSCHUBTAKT),
    };
    taste.dataset.gehalten = "ja";
    // Sofort losfahren, nicht erst mit dem naechsten Takt: 200 ms
    // Verzoegerung fuehlen sich an, als haette die Taste nicht gegriffen.
    pruefen();
  }

  const sauberesEnde = () => beenden(true);
  const abbruch = () => beenden(false);

  taste.addEventListener("pointerdown", beginnen);
  taste.addEventListener("pointerup", sauberesEnde);
  // Ab hier: der schnelle Weg. Jedes dieser Ereignisse aendert einen Zustand,
  // den `pruefen` ohnehin abfragt — sie ersparen nur das Warten auf den
  // naechsten Takt.
  taste.addEventListener("pointercancel", abbruch);
  taste.addEventListener("lostpointercapture", abbruch);
  window.addEventListener("blur", abbruch);
  window.addEventListener("pagehide", abbruch);
  document.addEventListener("visibilitychange", abbruch);

  return () => {
    beenden(false);
    taste.removeEventListener("pointerdown", beginnen);
    taste.removeEventListener("pointerup", sauberesEnde);
    taste.removeEventListener("pointercancel", abbruch);
    taste.removeEventListener("lostpointercapture", abbruch);
    window.removeEventListener("blur", abbruch);
    window.removeEventListener("pagehide", abbruch);
    document.removeEventListener("visibilitychange", abbruch);
  };
}
