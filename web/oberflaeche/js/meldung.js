/**
 * Was die Oberflaeche dem Nutzer sagt — und was sie ihn fragt.
 *
 * Fehler aus der API werden im Klartext gezeigt und nicht verschluckt. Wer
 * eine Lampe drueckt und nichts sieht, soll den Grund lesen koennen.
 */

/** Wie lange eine bestaetigende Meldung stehen bleibt. */
const MELDEDAUER = 6000;

/**
 * Wie viele Meldungen gleichzeitig stehen.
 *
 * Der Kopfbereich bleibt beim Rollen stehen; ein unbegrenzter Stapel schoebe
 * die Bedienung irgendwann ganz vom Schirm. Ist der Stapel voll, faellt die
 * **aelteste** heraus — nie die neueste.
 */
const HOECHSTZAHL = 5;

const ZEITFORMAT = new Intl.DateTimeFormat("de-DE", {
  day: "2-digit",
  month: "2-digit",
  year: "numeric",
  hour: "2-digit",
  minute: "2-digit",
  second: "2-digit",
});

/** Laufende Frist je Meldung, damit sie beim Wegklicken mit stirbt. */
const fristen = new WeakMap();

function stapel() {
  return document.getElementById("meldungen");
}

function entfernen(eintrag) {
  if (!eintrag) return;
  clearTimeout(fristen.get(eintrag));
  fristen.delete(eintrag);
  eintrag.remove();
}

/**
 * Zeigt eine Meldung im Stapel unter dem Kopf.
 *
 * **Ein Fehler verschwindet nicht von selbst.** Er bleibt stehen, bis ihn
 * jemand wegklickt. Eine Begruendung, die sich nach ein paar Sekunden
 * wegstiehlt, ist so gut wie keine — besonders, wenn man beim Tippen gerade
 * woanders hinsieht. Bestaetigungen duerfen gehen.
 *
 * **Eine neue Meldung ersetzt keine alte.** Wer drei Kanaele hintereinander
 * benennt, hat drei Vorgaenge gemacht und soll drei Antworten sehen; und ein
 * Fehler darf nicht von der naechsten Bestaetigung ueberschrieben werden.
 * Deshalb ein Stapel, neueste oben, jede mit Zeitpunkt und eigenem Kreuz.
 */
export function melden(text, art = "hinweis") {
  const zeitpunkt = new Date();

  const eintrag = document.createElement("div");
  eintrag.className = "band meldung";
  eintrag.classList.toggle("band-fehler", art === "fehler");

  // Der Zeitpunkt beantwortet die Frage, die bei einem Stapel als erste kommt:
  // gehoert diese Meldung zu dem, was ich gerade getan habe, oder steht sie
  // seit heute Morgen da? Datum, weil das Panel tagelang unberuehrt laeuft.
  const zeit = document.createElement("time");
  zeit.className = "meldungszeit";
  zeit.dateTime = zeitpunkt.toISOString();
  zeit.textContent = ZEITFORMAT.format(zeitpunkt);

  const inhalt = document.createElement("span");
  inhalt.className = "meldungstext";
  inhalt.textContent = text;

  const schliessen = document.createElement("button");
  schliessen.type = "button";
  schliessen.className = "meldung-schliessen";
  schliessen.setAttribute("aria-label", "Meldung schließen");
  schliessen.textContent = "×";
  schliessen.addEventListener("click", () => entfernen(eintrag));

  eintrag.append(zeit, inhalt, schliessen);

  const liste = stapel();
  liste.prepend(eintrag);

  if (art !== "fehler") {
    fristen.set(
      eintrag,
      setTimeout(() => entfernen(eintrag), MELDEDAUER)
    );
  }

  while (liste.children.length > HOECHSTZAHL) {
    entfernen(liste.lastElementChild);
  }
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
