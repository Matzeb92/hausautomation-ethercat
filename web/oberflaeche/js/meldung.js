/**
 * Was die Oberflaeche dem Nutzer sagt — und was sie ihn fragt.
 *
 * Fehler aus der API werden im Klartext gezeigt und nicht verschluckt. Wer
 * eine Lampe drueckt und nichts sieht, soll den Grund lesen koennen.
 */

const MELDEDAUER = 6000;

let verbergen = null;

export function melden(text, art = "hinweis") {
  const band = document.getElementById("meldung");
  band.textContent = text;
  band.classList.toggle("band-fehler", art === "fehler");
  band.hidden = false;

  clearTimeout(verbergen);
  verbergen = setTimeout(() => {
    band.hidden = true;
  }, MELDEDAUER);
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
