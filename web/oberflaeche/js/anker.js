/**
 * Die Adresse der offenen Ansicht — ohne Verlaufseinträge.
 *
 * Die drei Bereiche hängen am Anker (`#bedienung`, `#konfiguration/raeume`,
 * `#diagnose`), damit ein Neuladen dort landet, wo der Bediener stand. Was sie
 * dabei **nicht** hinterlassen dürfen, sind Einträge im Verlauf.
 *
 * Denn der Browser blättert im Verlauf, wenn jemand waagerecht über den Rand
 * hinauswischt — die Geste kommt von ihm, nicht von der Seite, und deshalb hat
 * `touch-action` auf den Bedienelementen nichts dagegen ausgerichtet. Solange
 * jeder Ansichtswechsel einen Eintrag legte, war jeder Wisch ein
 * Bereichswechsel. Am Panel wird ausschließlich über die Knöpfe gewechselt.
 *
 * Also `history.replaceState` statt `location.hash = …`: die Adresse wandert
 * mit, der Verlauf bleibt stehen. Das ist die Wurzel — `overscroll-behavior`
 * in `gestaltung.css` deckt dieselbe Geste zusätzlich ab, aber wo es nichts
 * zu blättern gibt, kann auch keine Geste etwas verstellen.
 *
 * `replaceState` löst kein `hashchange` aus. Das schickt diese Datei selbst
 * hinterher, damit es weiterhin **einen** Weg von der Adresse zur Anzeige gibt
 * und nicht zwei.
 */

/**
 * Der Anker, den die Anwendung gerade zeigt.
 *
 * Nicht dasselbe wie `location.hash`: nach einem Druck auf „Zurück" steht in
 * der Adresse kurz ein älterer Wert, und dies hier ist der, auf den
 * `festhalten` sie wieder zurückholt.
 */
let aktuell = location.hash || "#bedienung";

/**
 * Nimmt den Anker auseinander: `#konfiguration/raeume` sind zwei Angaben.
 *
 * Die Konfiguration hat mehr als eine Seite, und welche gerade offen ist,
 * gehört in die Adresse — sonst läge der Nutzer nach einem Neuladen wieder
 * woanders, als er stand.
 */
export function lesen() {
  const [ansicht, abschnitt] = location.hash.slice(1).split("/");
  return { ansicht, abschnitt };
}

/**
 * Zieht die Adresse still an das nach, was ohnehin schon zu sehen ist.
 *
 * Für unvollständige oder veraltete Anker: `#konfiguration` ohne Abschnitt,
 * `#unfug` von Hand eingetippt. Die Anzeige steht dann bereits richtig, nur
 * die Adresse hinkt hinterher — es gibt nichts zu melden.
 */
export function berichtigen(neu) {
  aktuell = neu;
  if (location.hash === neu) return;
  history.replaceState(null, "", neu);
}

/**
 * Wechselt die Ansicht: Adresse geradeziehen und Bescheid geben.
 *
 * Das ist der Weg, den die Knöpfe nehmen. Wer denselben Anker noch einmal
 * setzt, löst nichts aus — genauso, wie es `location.hash` gehalten hat.
 */
export function wechseln(neu) {
  if (location.hash === neu) return;
  berichtigen(neu);
  window.dispatchEvent(new HashChangeEvent("hashchange"));
}

/**
 * Fängt die Zurück-Taste ab.
 *
 * Ohne Verlaufseinträge hat die Anwendung genau einen, und „Zurück" führt aus
 * ihr heraus — am Panel im Kiosk-Modus auf eine leere Seite, aus der kein Weg
 * zurückführt. Ein Eintrag auf Vorrat verhindert das: die Taste verbraucht
 * ihn, und er wird im selben Atemzug ersetzt. Mehr als einen Schritt kann
 * niemand tun, also ist der Vorrat nie leer.
 *
 * Der neue Eintrag trägt `aktuell` und nicht den Anker, auf dem die Taste
 * gelandet ist. Sonst zeigte die Zurück-Taste doch wieder eine andere Ansicht
 * — auf dem Umweg über einen Verlaufseintrag, der von vor dem letzten Wechsel
 * stammt.
 *
 * Damit ist die Zurück-Taste am Panel wirkungslos, und das ist der Zweck: die
 * Ansicht wechselt über die Knöpfe, sonst nirgends.
 */
export function festhalten() {
  history.pushState(null, "", aktuell);
  window.addEventListener("popstate", () => {
    history.pushState(null, "", aktuell);
  });
}
