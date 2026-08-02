/**
 * Was die Oberflaeche dem Nutzer sagt — und was sie ihn fragt.
 *
 * Fehler aus der API werden im Klartext gezeigt und nicht verschluckt. Wer
 * eine Lampe drueckt und nichts sieht, soll den Grund lesen koennen.
 */

/** Wie lange eine bestaetigende Meldung stehen bleibt. */
const MELDEDAUER = 6000;

let verbergen = null;

function band() {
  return document.getElementById("meldung");
}

/**
 * Zeigt eine Meldung im Band unter dem Kopf.
 *
 * **Ein Fehler verschwindet nicht von selbst.** Er bleibt stehen, bis ihn
 * jemand antippt oder die naechste Meldung ihn ersetzt. Eine Begruendung, die
 * sich nach ein paar Sekunden wegstiehlt, ist so gut wie keine — besonders,
 * wenn man beim Tippen gerade woanders hinsieht. Bestaetigungen duerfen gehen.
 */
export function melden(text, art = "hinweis") {
  const feld = band();
  feld.textContent = text;
  feld.classList.toggle("band-fehler", art === "fehler");
  feld.hidden = false;

  clearTimeout(verbergen);
  verbergen = null;
  if (art !== "fehler") {
    verbergen = setTimeout(() => {
      feld.hidden = true;
    }, MELDEDAUER);
  }
}

export function meldungLoeschen() {
  clearTimeout(verbergen);
  verbergen = null;
  band().hidden = true;
}

/**
 * Rueckfrage vor einer eingreifenden Handlung.
 *
 * Ein Bus-Scan legt im ganzen Haus die Ausgaenge um, eine eingespielte
 * Sicherung ersetzt die Konfiguration. Beides darf nicht beilaeufig passieren.
 *
 * @returns {Promise<boolean>}
 */
export function rueckfragen(titel, text, knopftext) {
  const dialog = document.getElementById("rueckfrage");
  document.getElementById("rueckfrage-titel").textContent = titel;
  document.getElementById("rueckfrage-text").textContent = text;

  const weiter = document.getElementById("rueckfrage-weiter");
  const abbrechen = document.getElementById("rueckfrage-abbrechen");
  weiter.textContent = knopftext;

  return new Promise((erfuellen) => {
    const beenden = (antwort) => {
      weiter.removeEventListener("click", ja);
      abbrechen.removeEventListener("click", nein);
      dialog.removeEventListener("cancel", nein);
      dialog.close();
      erfuellen(antwort);
    };
    const ja = () => beenden(true);
    const nein = () => beenden(false);

    weiter.addEventListener("click", ja);
    abbrechen.addEventListener("click", nein);
    dialog.addEventListener("cancel", nein);
    dialog.showModal();
  });
}
