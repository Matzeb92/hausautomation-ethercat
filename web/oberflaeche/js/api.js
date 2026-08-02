/**
 * Die REST-Aufrufe.
 *
 * Duenne Schicht: sie kennt die Wege und uebersetzt die Fehlerantwort der API
 * (`{"fehler": "…"}`) in einen Fehler mit lesbarem Text. Fachliches steht
 * hier nicht.
 */

async function anfragen(verfahren, weg, koerper) {
  const einstellungen = { method: verfahren, headers: {} };
  if (koerper !== undefined) {
    einstellungen.headers["content-type"] = "application/json";
    einstellungen.body = JSON.stringify(koerper);
  }

  const antwort = await fetch(weg, einstellungen);

  if (!antwort.ok) {
    let text = `${antwort.status} ${antwort.statusText}`;
    try {
      const inhalt = await antwort.json();
      if (inhalt && typeof inhalt.fehler === "string") {
        text = inhalt.fehler;
      }
    } catch (fehler) {
      /* Antwort ohne JSON — dann bleibt der Statustext. */
    }
    const gemeldet = new Error(text);
    gemeldet.kode = antwort.status;
    throw gemeldet;
  }

  if (antwort.status === 204) return null;
  return antwort.json();
}

export const holen = (weg) => anfragen("GET", weg);

// ----- Bus -------------------------------------------------------------------

export const bus = () => holen("/api/bus");
export const abgleich = () => holen("/api/bus/abgleich");
export const scannen = () => anfragen("POST", "/api/bus/scan", {});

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

// ----- Geraete ---------------------------------------------------------------

export const geraete = () => holen("/api/geraete");

export const geraetAnlegen = (name, art, raum, datenpunkte) =>
  anfragen("POST", "/api/geraete", { name, art, raum, datenpunkte });

export const geraetAendern = (id, aenderung) => anfragen("PATCH", `/api/geraete/${id}`, aenderung);
export const geraetLoeschen = (id) => anfragen("DELETE", `/api/geraete/${id}`);

export const geraetSchalten = (id, an) => anfragen("POST", `/api/geraete/${id}/schalten`, { an });

// ----- Sicherung -------------------------------------------------------------

export const konfigurationHolen = () => holen("/api/konfiguration");
export const konfigurationEinspielen = (sicherung) =>
  anfragen("PUT", "/api/konfiguration", sicherung);
