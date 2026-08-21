/**
 * Was ein Zeitplan auf dem Bildschirm sagt.
 *
 * Reine Funktionen, kein DOM, keine Netzverbindung — wie `zustand.js`. Der
 * Server liefert Zahlen und Zeitpunkte, hier entsteht daraus der Satz, den ein
 * Mensch liest.
 *
 * # Warum die Uhrzeiten vom Server kommen und nicht aus `Date`
 *
 * Weil ein Zeitplan in der Zeitzone der **Anlage** laeuft. Ein Handy im Urlaub
 * zeigte sonst „22:47", und das Haus faehrt trotzdem um 20:47. Der Server
 * schickt Tag und Uhrzeit vor Ort mit; hier wird nur noch entschieden, ob
 * „heute", „morgen" oder ein Wochentag davorsteht.
 */

/** Die sieben Tage in der Reihenfolge der Bitmaske: Bit 0 ist Montag. */
export const WOCHENTAGE = [
  { kuerzel: "Mo", name: "Montag" },
  { kuerzel: "Di", name: "Dienstag" },
  { kuerzel: "Mi", name: "Mittwoch" },
  { kuerzel: "Do", name: "Donnerstag" },
  { kuerzel: "Fr", name: "Freitag" },
  { kuerzel: "Sa", name: "Samstag" },
  { kuerzel: "So", name: "Sonntag" },
];

/** Alle sieben Tage. */
export const ALLE_TAGE = 0b111_1111;

/**
 * Die Wochentage einer Maske als Text.
 *
 * „Täglich" und „Wochentags" sind eigene Faelle: sie sind kuerzer als die
 * Aufzaehlung und genau das, was jemand meint, der sie angehakt hat.
 */
export function wochentagetext(maske) {
  if (maske === ALLE_TAGE) return "täglich";
  if (maske === 0b001_1111) return "Montag bis Freitag";
  if (maske === 0b110_0000) return "am Wochenende";

  const gewaehlt = WOCHENTAGE.filter((_, stelle) => (maske & (1 << stelle)) !== 0);
  if (gewaehlt.length === 0) return "an keinem Tag";
  // Klein und mit s: „nur sonntags" ist ein Umstandswort, kein Datum.
  if (gewaehlt.length === 1) return `nur ${gewaehlt[0].name.toLowerCase()}s`;
  return gewaehlt.map((tag) => tag.kuerzel).join(", ");
}

/**
 * Die Zeitangabe eines Zeitplans, ohne den konkreten Tag.
 *
 * Beim Astro-Zeitplan steht hier das **Ereignis** und nicht die ausgerechnete
 * Uhrzeit: „Sonnenuntergang −30 min" sagt, warum die Zeit morgen eine andere
 * ist. Ein Minuszeichen und kein Bindestrich — es ist ein Vorzeichen.
 */
export function zeitangabe(zeit) {
  if (!zeit) return "";
  if (zeit.art === "astro") {
    const ereignis = zeit.ereignis === "aufgang" ? "Sonnenaufgang" : "Sonnenuntergang";
    const versatz = zeit.versatz_minuten ?? 0;
    if (versatz === 0) return ereignis;
    return `${ereignis} ${versatz < 0 ? "−" : "+"}${Math.abs(versatz)} min`;
  }
  const stunde = String(zeit.stunde ?? 0).padStart(2, "0");
  const minute = String(zeit.minute ?? 0).padStart(2, "0");
  return `${stunde}:${minute}`;
}

/**
 * Wann die naechste Ausloesung faellig ist, im Klartext.
 *
 * `naechste` und `heute` kommen beide vom Server und tragen dieselbe Zeitzone —
 * die der Anlage. Verglichen werden **Kalendertage** als Zeichenkette und nicht
 * Zeitpunkte: „heute" endet um Mitternacht, und das ist eine Frage des Datums,
 * nicht der verstrichenen Stunden.
 */
export function ausloesungstext(naechste, heute) {
  if (!naechste || !naechste.tag) return "";
  const abstand = tagesabstand(heute, naechste.tag);
  if (abstand === 0) return `heute ${naechste.uhr}`;
  if (abstand === 1) return `morgen ${naechste.uhr}`;
  if (abstand !== null && abstand > 1 && abstand < 7) {
    return `${wochentagName(naechste.tag)} ${naechste.uhr}`;
  }
  return `${datumKurz(naechste.tag)} ${naechste.uhr}`;
}

/**
 * Der ganze Satz an einer Zeitplanzeile.
 *
 * „heute 20:47, Sonnenuntergang −30 min" — erst wann, dann warum. Die
 * Reihenfolge ist Absicht: gesucht wird die Uhrzeit, die Begruendung steht
 * dahinter.
 */
export function zeilentext(zeitplan, heute) {
  const angabe = zeitangabe(zeitplan.zeit);
  if (!zeitplan.aktiv) return `abgeschaltet · ${angabe}`;
  if (zeitplan.hindernis) return zeitplan.hindernis;
  if (!zeitplan.naechste) return angabe;

  const wann = ausloesungstext(zeitplan.naechste, heute);
  // Bei einer festen Uhrzeit stuende die Angabe zweimal da — „heute 20:00,
  // 20:00" liest sich wie ein Fehler.
  if (zeitplan.zeit && zeitplan.zeit.art === "astro") return `${wann}, ${angabe}`;
  return wann;
}

/**
 * Der Satz am Schieber „heute aussetzen".
 *
 * Ausgesetzt nennt er den Zeitpunkt, ab dem der Zeitplan wieder greift; sonst
 * den, der entfallen wuerde. Beide Male ein konkreter Zeitpunkt — „ausgesetzt"
 * allein zwingt zum Nachrechnen, ab wann wieder.
 */
export function aussetztext(zeitplan, heute) {
  const wann = ausloesungstext(zeitplan.naechste, heute);
  if (!wann) return "";
  return zeitplan.ausgesetzt ? `ausgesetzt, wieder ${wann}` : `nächste Auslösung ${wann}`;
}

/** Ein Datum `JJJJ-MM-TT` als `TT.MM.` */
export function datumKurz(tag) {
  const teile = zerlegen(tag);
  if (!teile) return tag;
  return `${String(teile.tag).padStart(2, "0")}.${String(teile.monat).padStart(2, "0")}.`;
}

/**
 * Wie viele Kalendertage zwischen zwei Datumsangaben liegen.
 *
 * `null`, wenn eine der beiden fehlt oder sich nicht deuten laesst — dann steht
 * das Datum da statt „heute", und das ist die Auskunft, die stimmt.
 */
export function tagesabstand(von, bis) {
  const a = zerlegen(von);
  const b = zerlegen(bis);
  if (!a || !b) return null;
  return tageszahl(b) - tageszahl(a);
}

function wochentagName(tag) {
  const zerlegt = zerlegen(tag);
  if (!zerlegt) return "";
  // Der 1. Januar 1970 war ein Donnerstag — Stelle 3 in der Liste, die bei
  // Montag anfaengt.
  const stelle = (((tageszahl(zerlegt) + 3) % 7) + 7) % 7;
  return WOCHENTAGE[stelle].name;
}

function zerlegen(tag) {
  if (typeof tag !== "string") return null;
  const treffer = /^(\d{4})-(\d{2})-(\d{2})$/.exec(tag);
  if (!treffer) return null;
  return {
    jahr: Number(treffer[1]),
    monat: Number(treffer[2]),
    tag: Number(treffer[3]),
  };
}

/**
 * Tage seit dem 1. Januar 1970, nach dem Verfahren von Howard Hinnant.
 *
 * Ohne `Date`: das rechnet in der Zeitzone des Browsers, und hier geht es um
 * Kalendertage der **Anlage**. Ein `new Date("2026-08-21")` waere in Kalifornien
 * der 20. August.
 */
function tageszahl({ jahr, monat, tag }) {
  const j = jahr - (monat <= 2 ? 1 : 0);
  const aera = Math.floor(j / 400);
  const jahrInAera = j - aera * 400;
  const tagImJahr = Math.floor((153 * (monat + (monat > 2 ? -3 : 9)) + 2) / 5) + tag - 1;
  const tagInAera =
    jahrInAera * 365 +
    Math.floor(jahrInAera / 4) -
    Math.floor(jahrInAera / 100) +
    tagImJahr;
  return aera * 146097 + tagInAera - 719468;
}

/**
 * Deutet, was jemand als Koordinaten einfuegt.
 *
 * # Warum ein Feld und nicht zwei Zahlenfelder
 *
 * Weil niemand Koordinaten tippt — er fuegt sie ein, aus einer Kartenanwendung
 * oder aus dem Telefon. Was dabei ankommt, sieht jedes Mal ein bisschen anders
 * aus: mit Komma oder Punkt als Dezimaltrennung, mit oder ohne Gradzeichen, mit
 * Himmelsrichtung davor oder dahinter, in Grad und Minuten. Zwei Zahlenfelder
 * zwaengen ihn, das von Hand auseinanderzunehmen.
 *
 * Angenommen wird deshalb alles davon:
 *
 * - `51.3397, 12.3731`
 * - `51,3397 12,3731`
 * - `51.3397° N, 12.3731° E`
 * - `N 51° 20.382' E 12° 22.386'`
 * - `51°20'23"N 12°22'23"E`
 *
 * Liefert `{ breite, laenge }` oder `null`. **Nichts wird zurechtgebogen**: was
 * sich nicht eindeutig deuten laesst, wird abgewiesen, denn eine geratene
 * Koordinate ergibt keinen Fehler, sondern eine falsche Uhrzeit — und die sieht
 * echt aus.
 */
export function koordinatenDeuten(eingabe) {
  if (typeof eingabe !== "string") return null;
  const text = eingabe.trim();
  if (text === "") return null;

  // Ein Komma trennt oft die beiden Zahlen und ist zugleich das deutsche
  // Dezimalzeichen. Unterschieden wird an der Ziffer dahinter: „51,3397,
  // 12,3731" hat drei Kommas, und nur das mittlere trennt. Sicherer ist die
  // Reihenfolge: erst Dezimalkommas zu Punkten machen, wenn es genau zwei
  // Zahlengruppen gibt.
  const teile = zahlenGruppen(text);
  if (teile.length !== 2) return null;

  const breite = gradDeuten(teile[0], "NS");
  const laenge = gradDeuten(teile[1], "EOW");
  if (breite === null || laenge === null) return null;
  if (Math.abs(breite) > 90 || Math.abs(laenge) > 180) return null;
  return { breite, laenge };
}

/**
 * Teilt die Eingabe in die beiden Haelften — Breite und Laenge.
 *
 * Getrennt wird am Semikolon, am Schraegstrich oder am Komma, das **nicht**
 * zwischen zwei Ziffern steht; sonst am Leerzeichen zwischen zwei
 * Zahlengruppen.
 */
function zahlenGruppen(text) {
  // Dezimalkomma zu Punkt, aber nur zwischen Ziffern.
  const vereinheitlicht = text.replace(/(\d),(\d)/g, "$1.$2");
  const grob = vereinheitlicht
    .split(/[;/,]/)
    .map((teil) => teil.trim())
    .filter((teil) => teil !== "");
  if (grob.length === 2) return grob;
  if (grob.length !== 1) return [];

  // Kein Trennzeichen: dann trennt der Wechsel zur zweiten Zahlengruppe. Eine
  // Himmelsrichtung **vor** der Zahl gehoert zu ihr.
  const stuecke = grob[0].match(/[NSEOW]?\s*[-+]?[\d.]+(?:\s*[°'"′″]\s*[\d.]*)*\s*[NSEOW]?/gi);
  return stuecke && stuecke.length === 2 ? stuecke.map((teil) => teil.trim()) : [];
}

/**
 * Eine einzelne Angabe in Dezimalgrad.
 *
 * `richtungen` sind die Buchstaben, die zu dieser Haelfte passen — sonst wuerde
 * „N" als Laenge angenommen, und das Ergebnis waere eine Koordinate, die
 * niemand gemeint hat.
 */
function gradDeuten(teil, richtungen) {
  const text = teil.trim().toUpperCase();
  const richtung = [...text].find((zeichen) => richtungen.includes(zeichen));
  // Ein Buchstabe, der zur anderen Haelfte gehoert, ist ein vertauschtes Paar
  // und keine Auslegungssache.
  if (/[NSEOW]/.test(text) && richtung === undefined) return null;

  const zahlen = text.match(/[-+]?\d+(?:\.\d+)?/g);
  if (!zahlen || zahlen.length === 0 || zahlen.length > 3) return null;

  const grad = Number(zahlen[0]);
  const minuten = zahlen.length > 1 ? Number(zahlen[1]) : 0;
  const sekunden = zahlen.length > 2 ? Number(zahlen[2]) : 0;
  if (!Number.isFinite(grad) || minuten >= 60 || sekunden >= 60) return null;
  // Ein Vorzeichen **und** eine Himmelsrichtung sind zwei Angaben derselben
  // Sache. Zusammen ergeben sie keinen eindeutigen Punkt — „−51 N" koennte
  // 51 Grad Nord oder 51 Grad Sued meinen —, und geraten wird nicht.
  if (grad < 0 && richtung !== undefined) return null;

  const betrag = Math.abs(grad) + minuten / 60 + sekunden / 3600;
  const negativ = grad < 0 || richtung === "S" || richtung === "W";
  return negativ ? -betrag : betrag;
}

/** Dezimalgrad als Text mit Himmelsrichtung — die Gegenprobe zur Eingabe. */
export function koordinatentext(breite, laenge) {
  if (typeof breite !== "number" || typeof laenge !== "number") return "";
  const zahl = (wert) => Math.abs(wert).toFixed(4).replace(".", ",");
  return `${zahl(breite)}° ${breite < 0 ? "Süd" : "Nord"} · ${zahl(laenge)}° ${
    laenge < 0 ? "West" : "Ost"
  }`;
}

/** Der Versatz zur Weltzeit als `UTC+2`. */
export function versatztext(minuten) {
  if (typeof minuten !== "number") return "";
  const zeichen = minuten < 0 ? "−" : "+";
  const stunden = Math.floor(Math.abs(minuten) / 60);
  const rest = Math.abs(minuten) % 60;
  return rest === 0
    ? `UTC${zeichen}${stunden}`
    : `UTC${zeichen}${stunden}:${String(rest).padStart(2, "0")}`;
}
