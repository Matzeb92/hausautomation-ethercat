/**
 * Die REST-Aufrufe.
 *
 * Duenne Schicht: sie kennt die Wege und uebersetzt die Fehlerantwort der API
 * (`{"fehler": "…"}`) in einen Fehler mit lesbarem Text. Fachliches steht
 * hier nicht.
 */

/**
 * Deutet einen Antwortrumpf.
 *
 * Nicht jede Antwort hat einen: Ein Schaltbefehl wird mit **202 angenommen**,
 * eine Loeschung mit **204 ohne Inhalt** beantwortet — beide leer. Deshalb wird
 * hier der gelesene Text geprueft und nicht am Statuscode geraten. Wer nach
 * Kennziffern sortiert, uebersieht die naechste.
 */
function deuten(rohtext) {
  if (rohtext.trim() === "") return null;
  try {
    return JSON.parse(rohtext);
  } catch (fehler) {
    return null;
  }
}

/**
 * Zeitgrenze fuer einen gewoehnlichen Aufruf.
 *
 * `fetch` hat von sich aus **keine**. Bleibt eine Anfrage haengen — Netz weg
 * mitten in der Verbindung, Gegenstelle antwortet nicht mehr —, wartet der
 * Aufrufer unbegrenzt. Fuer eine Liste ist das laestig; fuer einen Befehl,
 * hinter dem weitere Befehle in einer Reihe warten, legt es die Taste still.
 */
const ZEITGRENZE = 8000;

/**
 * Zeitgrenze fuer einen Fahrbefehl. Deutlich kuerzer — aus zwei Gruenden.
 *
 * **Bedienbarkeit:** hinter einem Fahrbefehl warten die uebrigen Befehle
 * derselben Taste. Haengt er, reagiert diese Taste bis zur Grenze nicht, und
 * niemand saehe warum.
 *
 * **Richtigkeit:** ein getasteter Befehl gilt im Backend 300 ms. Einer, der
 * laenger als eine Sekunde unterwegs war, kommt in eine Lage, die es nicht
 * mehr gibt — der Finger ist weg, der Antrieb steht. Ihn dann noch
 * auszuliefern hiesse, eine Fahrt zu starten, die niemand mehr will. Frueh
 * abzubrechen ist hier nicht nur schneller, sondern richtiger.
 */
const ZEITGRENZE_BEFEHL = 1000;

async function anfragen(verfahren, weg, koerper, zeitgrenze = ZEITGRENZE) {
  const einstellungen = {
    method: verfahren,
    headers: {},
    signal: AbortSignal.timeout(zeitgrenze),
  };
  if (koerper !== undefined) {
    einstellungen.headers["content-type"] = "application/json";
    einstellungen.body = JSON.stringify(koerper);
  }

  let antwort;
  try {
    antwort = await fetch(weg, einstellungen);
  } catch (fehler) {
    // Ein Abbruch ist kein Netzfehler und darf nicht so heissen: „failed to
    // fetch" schickt den Nutzer auf die Suche nach einem Kabel, das in
    // Ordnung ist.
    if (fehler.name === "TimeoutError") {
      throw new Error(
        `die Anlage hat nicht innerhalb von ${zeitgrenze / 1000} s geantwortet`
      );
    }
    throw fehler;
  }

  // Einmal lesen, dann deuten. Ein Rumpf laesst sich nur einmal abholen, und
  // Erfolgs- wie Fehlerfall brauchen ihn.
  const inhalt = deuten(await antwort.text());

  if (!antwort.ok) {
    const text =
      inhalt && typeof inhalt.fehler === "string"
        ? inhalt.fehler
        : `${antwort.status} ${antwort.statusText}`;
    const gemeldet = new Error(text);
    gemeldet.kode = antwort.status;
    // 401 heisst: die Sitzung gilt nicht mehr. Das geht **jeden** an, der
    // gerade in der Konfiguration steht, und nicht nur den Aufrufer dieser
    // einen Anfrage — deshalb einmal zentral hinausgerufen statt an jeder
    // Fangstelle einzeln gedeutet.
    if (antwort.status === 401) {
      window.dispatchEvent(new CustomEvent("zugang-abgelaufen"));
    }
    throw gemeldet;
  }

  return inhalt;
}

export const holen = (weg) => anfragen("GET", weg);

// ----- Bus -------------------------------------------------------------------

export const bus = () => holen("/api/bus");
export const abgleich = () => holen("/api/bus/abgleich");
export const scannen = () => anfragen("POST", "/api/bus/scan", {});

/**
 * Der Strang: jedes Geraet am Bus, auch das ohne Prozessdaten.
 *
 * Nicht dasselbe wie `klemmen()`. Das kommt aus der Datenbank — die benannten
 * Kanaele, die der Nutzer eingepflegt hat. Das hier ist die Beobachtung des
 * Busses selbst und enthaelt auch, was in der Datenbank nie stehen wird:
 * Koppler, Abzweige, Geraete ohne Treiber.
 */
export const strang = () => holen("/api/bus/strang");

/** Was die Konfiguration in sich selbst widerspricht. */
export const stimmigkeit = () => holen("/api/konfiguration/stimmigkeit");

// ----- Klemmen und Kanaele ---------------------------------------------------

export const klemmen = () => holen("/api/klemmen");
export const datenpunkte = () => holen("/api/datenpunkte");

export const kanalBenennen = (adresse, datenpunkt, bezeichnung) =>
  anfragen("PUT", `/api/kanaele/${encodeURIComponent(adresse)}/zuordnung`, {
    datenpunkt,
    bezeichnung: bezeichnung || null,
  });

export const kanalLoesen = (adresse) =>
  anfragen("DELETE", `/api/kanaele/${encodeURIComponent(adresse)}/zuordnung`);

export const datenpunktSchalten = (id, wert) =>
  anfragen("POST", `/api/datenpunkte/${encodeURIComponent(id)}/schalten`, { wert });

// ----- Raeume ----------------------------------------------------------------

export const raeume = () => holen("/api/raeume");
export const raumAnlegen = (name) => anfragen("POST", "/api/raeume", { name });
export const raumUmbenennen = (id, name) => anfragen("PATCH", `/api/raeume/${id}`, { name });
export const raumLoeschen = (id) => anfragen("DELETE", `/api/raeume/${id}`);
export const raeumeSortieren = (ids) => anfragen("PUT", "/api/raeume/reihenfolge", { ids });

// ----- Szenen ----------------------------------------------------------------

export const szenen = () => holen("/api/szenen");

export const szeneAnlegen = (name) => anfragen("POST", "/api/szenen", { name });
export const szeneUmbenennen = (id, name) => anfragen("PATCH", `/api/szenen/${id}`, { name });
export const szeneLoeschen = (id) => anfragen("DELETE", `/api/szenen/${id}`);
export const szenenSortieren = (ids) => anfragen("PUT", "/api/szenen/reihenfolge", { ids });

/**
 * Setzt die Schritte auf **genau** diese.
 *
 * Je Schritt `{ geraet_id, art, wert }`. `art` ist „schalten" oder „position";
 * `wert` ist 0/1 beziehungsweise **Prozent** — nach außen Prozent wie überall,
 * nach innen rechnet das Backend in Promille.
 */
export const szeneSchritte = (id, schritte) =>
  anfragen("PUT", `/api/szenen/${id}/schritte`, { schritte });

/**
 * Ruft eine Szene ab.
 *
 * Was zurückkommt, sagt wie viele Befehle hinausgingen und welcher Schritt
 * liegen blieb — ein Antrieb ohne bekannte Position etwa. Ein Schritt, der
 * wortlos verschwindet, ist genau das, was eine Szene tückisch macht.
 */
export const szeneAbrufen = (id) =>
  anfragen("POST", `/api/szenen/${id}/abrufen`, undefined, ZEITGRENZE_BEFEHL);

// ----- Zentralbefehle --------------------------------------------------------

/**
 * „Alle Lichter" und „Alle Rollladen".
 *
 * Es gibt **kein** `GET /api/zentral`: was ein Licht ist und was ein Antrieb,
 * sagt `GET /api/geraete` je Zeile über `schaltbar` und `fahrbar` — dieselbe
 * Eigenschaft, aus der auch das Backend seinen Satz filtert. Ein zweiter Weg
 * dafür wäre eine zweite Stelle, an der entschieden wird, was dazugehört, und
 * zwei solche Stellen laufen auseinander.
 *
 * Aufgefächert wird **im Backend**: N einzelne Anfragen aus dem Browser
 * hießen, dass eine verlorene Anfrage das halbe Haus stehen ließe.
 */
export const zentralLichter = (an) =>
  anfragen("POST", "/api/zentral/lichter/schalten", { an }, ZEITGRENZE_BEFEHL);

/**
 * `fahrt` ist „auf", „ab" oder „halt".
 *
 * Kein `gehalten`: eine Ziehgeste hat kein Halten, und ein getasteter Befehl
 * ohne jemanden, der ihn nachschickt, endete nach 300 ms wie ein Wackelkontakt.
 */
export const zentralRollladen = (fahrt) =>
  anfragen("POST", "/api/zentral/rollladen/fahren", { fahrt }, ZEITGRENZE_BEFEHL);

// ----- Gruppen ---------------------------------------------------------------

export const gruppen = () => holen("/api/gruppen");

export const gruppeAnlegen = (name) => anfragen("POST", "/api/gruppen", { name });
export const gruppeUmbenennen = (id, name) => anfragen("PATCH", `/api/gruppen/${id}`, { name });
export const gruppeLoeschen = (id) => anfragen("DELETE", `/api/gruppen/${id}`);
export const gruppenSortieren = (ids) => anfragen("PUT", "/api/gruppen/reihenfolge", { ids });

/**
 * Setzt die Mitgliedschaft auf **genau** diese Geraete.
 *
 * Der ganze Satz und nicht ein Haken: die Ankreuzliste zeigt den ganzen Satz,
 * und der Nutzer bestaetigt ihn. Zwei Wege waeren zwei Vorgaenge fuer eine
 * Handlung.
 */
export const gruppeMitglieder = (id, geraetIds) =>
  anfragen("PUT", `/api/gruppen/${id}/mitglieder`, { geraet_ids: geraetIds });

/**
 * Schaltet alle Mitglieder.
 *
 * Was zurueckkommt, sagt **wie viele** Befehle hinausgingen und wer
 * uebersprungen wurde — ein Mitglied, dessen Klemme fehlt, haelt die uebrigen
 * nicht auf.
 */
export const gruppeSchalten = (id, an) =>
  anfragen("POST", `/api/gruppen/${id}/schalten`, { an }, ZEITGRENZE_BEFEHL);

export const gruppeFahren = (id, fahrt, gehalten = false) =>
  anfragen("POST", `/api/gruppen/${id}/fahren`, { fahrt, gehalten }, ZEITGRENZE_BEFEHL);


// ----- Standort und Zeitplaene -----------------------------------------------

/**
 * Der Standort samt Probe: Ortszeit der Anlage und die Sonnenzeiten von heute.
 *
 * Die Uhrzeiten kommen vom **Server** und nicht aus der Uhr des Browsers: sie
 * sind die Probe auf die eingetragenen Koordinaten und auf die Zeitzone des
 * Rechners, in der die Zeitplaene laufen.
 */
export const standort = () => holen("/api/standort");

export const standortSetzen = (breite, laenge) =>
  anfragen("PUT", "/api/standort", { breite, laenge });

/** Alle Zeitplaene samt ihrer naechsten Ausloesung. */
export const zeitplaene = () => holen("/api/zeitplaene");

export const zeitplanAnlegen = (zeitplan) => anfragen("POST", "/api/zeitplaene", zeitplan);
export const zeitplanAendern = (id, zeitplan) =>
  anfragen("PATCH", `/api/zeitplaene/${id}`, zeitplan);
export const zeitplanLoeschen = (id) => anfragen("DELETE", `/api/zeitplaene/${id}`);

/**
 * Setzt einen Zeitplan fuer die naechste Ausloesung aus — oder nimmt das
 * zurueck.
 *
 * Bedienung und keine Konfiguration: frei erreichbar, umkehrbar, endet von
 * selbst. Die Antwort ist die ganze Liste, damit die Bedienseite nicht auf die
 * naechste WebSocket-Nachricht warten muss.
 */
export const zeitplanAussetzen = (id, aussetzen) =>
  anfragen("POST", `/api/zeitplaene/${id}/aussetzen`, { aussetzen });

// ----- Geraete ---------------------------------------------------------------

export const geraete = () => holen("/api/geraete");

export const geraetAnlegen = (name, art, raum, datenpunkte) =>
  anfragen("POST", "/api/geraete", { name, art, raum, datenpunkte });

export const geraetAendern = (id, aenderung) => anfragen("PATCH", `/api/geraete/${id}`, aenderung);
export const geraetLoeschen = (id) => anfragen("DELETE", `/api/geraete/${id}`);

/**
 * Bringt die Geraete **eines** Raums in eine Reihenfolge.
 *
 * `raum` ist `null` fuer die Geraete ohne Raum — auf der Bedienseite eine
 * eigene Zeile mit eigener Reihenfolge. Die Liste muss alle Geraete dieses
 * Raums genau einmal nennen.
 */
export const geraeteSortieren = (raum, ids) =>
  anfragen("PUT", "/api/geraete/reihenfolge", { raum, ids });

export const geraetSchalten = (id, an) => anfragen("POST", `/api/geraete/${id}/schalten`, { an });

/**
 * `fahrt` ist „auf", „ab" oder „halt".
 *
 * `gehalten` unterscheidet die beiden Gesten: `false` (die Vorgabe) faehrt bis
 * in die Endlage durch, `true` gilt nur fuer die Totmannfrist und muss
 * nachgeschickt werden, solange der Finger liegt. Die Frist selbst steht im
 * Backend und wird dort erzwungen — diese Seite kennt sie nicht und setzt sie
 * nicht.
 */
export const geraetFahren = (id, fahrt, gehalten = false) =>
  anfragen("POST", `/api/geraete/${id}/fahren`, { fahrt, gehalten }, ZEITGRENZE_BEFEHL);

/** Faehrt auf eine Position in Prozent. 0 = ganz oben, 100 = ganz unten. */
export const geraetFahrziel = (id, prozent) =>
  anfragen("POST", `/api/geraete/${id}/fahrziel`, { prozent }, ZEITGRENZE_BEFEHL);

// ----- Verknuepfungen --------------------------------------------------------

export const verknuepfungen = () => holen("/api/verknuepfungen");

export const verknuepfungAnlegen = (eingang, ausgang, art) =>
  anfragen("POST", "/api/verknuepfungen", { eingang, ausgang, art });

export const verknuepfungArtSetzen = (id, art) =>
  anfragen("PATCH", `/api/verknuepfungen/${id}`, { art });

export const verknuepfungLoeschen = (id) => anfragen("DELETE", `/api/verknuepfungen/${id}`);

// Wandtaster auf Antrieben. Gelesen werden sie mit `verknuepfungen()` — beide
// Sorten kommen in einer Antwort, weil sie in einem Abschnitt stehen.
export const antriebsverknuepfungAnlegen = (eingang, geraet_id, richtung) =>
  anfragen("POST", "/api/antriebsverknuepfungen", { eingang, geraet_id, richtung });

export const antriebsverknuepfungRichtungSetzen = (id, richtung) =>
  anfragen("PATCH", `/api/antriebsverknuepfungen/${id}`, { richtung });

export const antriebsverknuepfungLoeschen = (id) =>
  anfragen("DELETE", `/api/antriebsverknuepfungen/${id}`);

// ----- Sicherung -------------------------------------------------------------

export const konfigurationHolen = () => holen("/api/konfiguration");
export const konfigurationEinspielen = (sicherung) =>
  anfragen("PUT", "/api/konfiguration", sicherung);

// ----- Zugang ----------------------------------------------------------------

/**
 * Was der Zugriffsschutz gerade sagt: ob eine PIN gesetzt ist, ob diese
 * Sitzung offen ist und wie lange eine Sitzung ohne Bedienung gilt.
 *
 * Frei erreichbar — die Klinke sitzt nicht hinter der Tuer.
 */
export const zugang = () => holen("/api/zugang");

export const anmelden = (pin) => anfragen("POST", "/api/zugang/anmelden", { pin });
export const abmelden = () => anfragen("POST", "/api/zugang/abmelden");

/**
 * Vergibt die erste PIN oder wechselt eine bestehende.
 *
 * `pinAlt` bleibt beim ersten Mal leer; danach ist sie Pflicht — eine offene
 * Sitzung allein reicht nicht. Am unbeaufsichtigten Panel sässe das neue
 * Schloss sonst in fremder Hand.
 */
export const pinSetzen = (pinNeu, pinAlt) =>
  anfragen("PUT", "/api/zugang/pin", { pin_neu: pinNeu, pin_alt: pinAlt ?? null });

/** Schaltet den Zugriffsschutz ab. Verlangt die geltende PIN. */
export const pinEntfernen = (pin) => anfragen("DELETE", "/api/zugang/pin", { pin });

// ----- Analogwerte -----------------------------------------------------------

/**
 * Stellt ein dimmbares Licht auf einen Wert.
 *
 * `tausendstel` ist die Kanaleinheit: 47,3 % sind `47300`. Begrenzt wird
 * nichts hier — die Sicherheitsschicht kappt auf die Grenzwerte am Kanal und
 * weist ab, wenn dort keine stehen.
 */
export const geraetStellen = (id, tausendstel) =>
  anfragen("POST", `/api/geraete/${id}/stellen`, { tausendstel }, ZEITGRENZE_BEFEHL);

/** Alle Analogausgänge mit ihren Grenzwerten. */
export const analogausgaenge = () => holen("/api/analogausgaenge");

/** Die Grenzwerte eines Analogausgangs, in Tausendsteln seiner Einheit. */
export const kanalGrenzenSetzen = (adresse, min, max) =>
  anfragen("PUT", `/api/kanaele/${encodeURIComponent(adresse)}/grenzen`, { min, max });

export const kanalGrenzenLoeschen = (adresse) =>
  anfragen("DELETE", `/api/kanaele/${encodeURIComponent(adresse)}/grenzen`);

/**
 * Die Umrechnung eines Meßwertgeräts: welcher Rohbereich welchem
 * Anzeigebereich entspricht. Alle Zahlen in Tausendsteln.
 */
export const umrechnungSetzen = (id, umrechnung) =>
  anfragen("PUT", `/api/geraete/${id}/umrechnung`, umrechnung);

export const umrechnungLoeschen = (id) => anfragen("DELETE", `/api/geraete/${id}/umrechnung`);
