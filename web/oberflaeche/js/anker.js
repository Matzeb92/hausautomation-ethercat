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
 * Hält die Ansicht fest, falls doch jemand im Verlauf blättert.
 *
 * Die Anwendung legt selbst keinen Eintrag an — **auch nicht beim Start**. Ein
 * Eintrag auf Vorrat, der die Zurück-Taste abfängt, ist ja genau das, was ein
 * Wisch erreichen kann: solange er dasteht, führt jeder Wisch irgendwohin.
 * Öffnet der Kiosk das Panel als erste Seite, hat der Verlauf einen einzigen
 * Eintrag, und Wisch wie Zurück-Taste laufen ins Leere. Das ist der Zweck.
 *
 * Was der Verlauf **vor** dem Start enthielt, gehört nicht der Anwendung.
 * Führt ein Schritt dorthin und bleibt dabei im selben Dokument, zieht dieser
 * Zuhörer die Adresse still auf `aktuell` zurück — mit `replaceState`, also
 * wieder ohne neuen Eintrag — und schickt das `hashchange` hinterher. Erst
 * damit folgt die Anzeige dem Anker, gleich in welcher Reihenfolge der Browser
 * seine beiden Meldungen abgibt: kommt seine zuerst, zeichnet sie kurz die
 * falsche Ansicht, und unsere zieht sie zurück.
 *
 * Einen Schritt auf eine **andere** Seite fängt er nicht ab — dort ist das
 * Dokument schon fort. Dagegen hilft nur, dem Browser die Geste selbst
 * abzugewöhnen; wie, steht in `docs/gestaltung.md`.
 */
export function festhalten() {
  window.addEventListener("popstate", () => {
    if (location.hash === aktuell) return;
    history.replaceState(null, "", aktuell);
    window.dispatchEvent(new HashChangeEvent("hashchange"));
  });
}
