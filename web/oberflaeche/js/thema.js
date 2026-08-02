/**
 * Dunkel oder hell — und die Wahl bleibt erhalten.
 *
 * Gesetzt wird das Thema bereits im `<head>` von `index.html`, damit beim Laden
 * nicht kurz das falsche aufblitzt. Hier steht nur das Umschalten. Beide
 * Stellen benutzen denselben Schluessel.
 */

const SCHLUESSEL = "thema";

export function aktuell() {
  return document.documentElement.dataset.thema === "hell" ? "hell" : "dunkel";
}

export function umschalten() {
  const naechstes = aktuell() === "hell" ? "dunkel" : "hell";
  document.documentElement.dataset.thema = naechstes;
  try {
    localStorage.setItem(SCHLUESSEL, naechstes);
  } catch (fehler) {
    // Privater Modus oder gesperrter Speicher: das Thema gilt dann nur fuer
    // diese Sitzung. Kein Grund, die Bedienung anzuhalten.
  }
  return naechstes;
}
