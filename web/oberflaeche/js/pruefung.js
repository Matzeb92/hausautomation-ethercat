/**
 * Die Behauptungen ueber `zustand.js`, ausgefuehrt im Browser.
 *
 * Kein Testlaeufer, keine Abhaengigkeit, kein Bauvorgang — die Seite laedt
 * dasselbe Modul, das auch die Bedienseite laedt, und rechnet es durch. Damit
 * laeuft die Pruefung in genau der Umgebung, in der die Oberflaeche spaeter
 * arbeitet.
 *
 * Diese Seite gehoert zum Entwicklungsstand. Im Betriebsstand (`--release`)
 * steht sie nicht in der Auslieferungstabelle von `ha-api` und liegt gar nicht
 * erst im Binary.
 */

import {
  FAHRZUSTAND,
  FAHR_RUECKMELDEFRIST,
  fahrziele,
  fahrzustandAbleiten,
  fahrzustandstext,
  RUECKMELDEFRIST,
  schaltziel,
  UMSCHALTPAUSE,
  vermerkNoetig,
  nachschubErlaubt,
  positionsgrundtext,
  positionstext,
  fuellhoehe,
  ziehbarkeit,
  ziehrichtung,
  griffweg,
  ZIEHSCHWELLE_ANTEIL,
  ZIEHSCHWELLE_MINDESTWEG,
  HALTE_HOECHSTDAUER,
  NACHSCHUBTAKT,
  zustandAbleiten,
  zustandstext,
  ZUSTAND,
} from "./zustand.js";
import * as anker from "./anker.js";
import { befehlskette } from "./halten.js";
import { wechsel } from "./kalibrierung.js";
import { umschalten } from "./thema.js";
import { datumKurz, szenenziel } from "./konfiguration.js";
import { gespeichertertext } from "./bedienung.js";
import { passtZumFilter } from "./diagnose.js";
import {
  ausloesungstext,
  aussetztext,
  koordinatenDeuten,
  tagesabstand,
  versatztext,
  wochentagetext,
  zeilentext,
  zeitangabe,
} from "./zeitplan.js";

const T = 100000;
const faelle = [];

/**
 * Noch laufende Pruefungen.
 *
 * Die meisten Behauptungen sind reine Rechnung und sofort entschieden. Die
 * Reihenfolge abgeschickter Befehle laesst sich aber nur ueber die Zeit
 * pruefen — und gerade sie muss geprueft werden, weil ein Fehler dort selten
 * ist und im Betrieb niemand ihn findet.
 */
const laeufe = [];

function pruefen(name, handlung) {
  try {
    const ergebnis = handlung();
    if (ergebnis && typeof ergebnis.then === "function") {
      laeufe.push(
        ergebnis.then(
          () => faelle.push({ name, bestanden: true }),
          (fehler) => faelle.push({ name, bestanden: false, grund: fehler.message })
        )
      );
      return;
    }
    faelle.push({ name, bestanden: true });
  } catch (fehler) {
    faelle.push({ name, bestanden: false, grund: fehler.message });
  }
}

function gleich(gefunden, erwartet, was) {
  if (gefunden !== erwartet) {
    throw new Error(`${was}: erwartet ${erwartet}, gefunden ${gefunden}`);
  }
}

// ----- Die Behauptungen ------------------------------------------------------

pruefen("Ein gemeldetes Wahr ist an", () => {
  gleich(zustandAbleiten({ wert: true, jetzt: T }), ZUSTAND.an, "Zustand");
});

pruefen("Ein gemeldetes Falsch ist aus", () => {
  gleich(zustandAbleiten({ wert: false, jetzt: T }), ZUSTAND.aus, "Zustand");
});

// Die wichtigste Regel des ganzen Moduls.
pruefen("null ist unbekannt und niemals aus", () => {
  const zustand = zustandAbleiten({ wert: null, jetzt: T });
  gleich(zustand, ZUSTAND.unbekannt, "Zustand");
  if (zustand === ZUSTAND.aus) throw new Error("null wurde zu aus");
});

pruefen("Ein Kanal ohne Bus ist unbekannt und niemals aus", () => {
  const zustand = zustandAbleiten({ wert: null, verfuegbar: false, jetzt: T });
  gleich(zustand, ZUSTAND.unbekannt, "Zustand");
});

pruefen("Ein gemeldetes Falsch ohne Bus bleibt unbekannt", () => {
  // Kommt vor, wenn ein alter Wert im Speicher steht und die Klemme inzwischen
  // fehlt: der Wert sagt dann nichts mehr aus.
  gleich(
    zustandAbleiten({ wert: false, verfuegbar: false, jetzt: T }),
    ZUSTAND.unbekannt,
    "Zustand"
  );
});

pruefen("Nach dem Antippen erscheint der Wartezustand, nicht das Ziel", () => {
  gleich(
    zustandAbleiten({ wert: false, befehl: { ziel: true, seit: T }, jetzt: T + 500 }),
    ZUSTAND.wirdGeschaltet,
    "Zustand"
  );
});

pruefen("Ein Wartezustand aus unbekannt heraus bleibt Wartezustand", () => {
  gleich(
    zustandAbleiten({ wert: null, befehl: { ziel: true, seit: T }, jetzt: T + 100 }),
    ZUSTAND.wirdGeschaltet,
    "Zustand"
  );
});

pruefen("Nach einer Sekunde ohne Rückmeldung wechselt der Zustand", () => {
  gleich(
    zustandAbleiten({
      wert: false,
      befehl: { ziel: true, seit: T },
      jetzt: T + RUECKMELDEFRIST,
    }),
    ZUSTAND.keineRueckmeldung,
    "Zustand"
  );
});

pruefen("Kurz vor der Frist gilt noch der Wartezustand", () => {
  gleich(
    zustandAbleiten({
      wert: false,
      befehl: { ziel: true, seit: T },
      jetzt: T + RUECKMELDEFRIST - 1,
    }),
    ZUSTAND.wirdGeschaltet,
    "Zustand"
  );
});

pruefen("Erreicht der Ist-Wert das Ziel, zeigt die Kachel wieder das Ist", () => {
  gleich(
    zustandAbleiten({ wert: true, befehl: { ziel: true, seit: T }, jetzt: T + 5000 }),
    ZUSTAND.an,
    "Zustand"
  );
});

pruefen("Antippen kehrt an um", () => {
  gleich(schaltziel(true), false, "Ziel");
});

pruefen("Antippen schaltet aus aus und aus unbekannt heraus ein", () => {
  gleich(schaltziel(false), true, "Ziel aus falsch");
  gleich(schaltziel(null), true, "Ziel aus null");
});

pruefen("Die beiden Wege in unbekannt sind im Text unterscheidbar", () => {
  gleich(zustandstext(ZUSTAND.unbekannt, true), "unbekannt", "Text");
  gleich(zustandstext(ZUSTAND.unbekannt, false), "nicht am Bus", "Text");
});

pruefen("Jeder Zustand hat einen Text", () => {
  for (const zustand of Object.values(ZUSTAND)) {
    const text = zustandstext(zustand);
    if (typeof text !== "string" || text === "") {
      throw new Error(`ohne Text: ${zustand}`);
    }
  }
});

// ----- Antriebe --------------------------------------------------------------

pruefen("Ein bestromter Auf-Ausgang heißt fährt auf", () => {
  gleich(
    fahrzustandAbleiten({ auf: true, ab: false, jetzt: T }),
    FAHRZUSTAND.faehrtAuf,
    "Zustand"
  );
});

pruefen("Ein bestromter Ab-Ausgang heißt fährt ab", () => {
  gleich(
    fahrzustandAbleiten({ auf: false, ab: true, jetzt: T }),
    FAHRZUSTAND.faehrtAb,
    "Zustand"
  );
});

pruefen("Beide Ausgänge aus heißt steht", () => {
  gleich(fahrzustandAbleiten({ auf: false, ab: false, jetzt: T }), FAHRZUSTAND.steht, "Zustand");
});

pruefen("Ein nie gemeldeter Ausgang ist unbekannt und niemals steht", () => {
  const zustand = fahrzustandAbleiten({ auf: null, ab: false, jetzt: T });
  gleich(zustand, FAHRZUSTAND.unbekannt, "Zustand");
  if (zustand === FAHRZUSTAND.steht) throw new Error("null wurde zu steht");
});

pruefen("Ohne Bus ist der Antrieb unbekannt", () => {
  gleich(
    fahrzustandAbleiten({ auf: false, ab: false, verfuegbar: false, jetzt: T }),
    FAHRZUSTAND.unbekannt,
    "Zustand"
  );
});

// Darf es nicht geben — die Sicherheitsschicht laesst es nicht zu. Wenn doch,
// ist jede Richtungsangabe eine Behauptung, die niemand pruefen kann.
pruefen("Beide Ausgänge an ist unbekannt, keine Richtung", () => {
  gleich(fahrzustandAbleiten({ auf: true, ab: true, jetzt: T }), FAHRZUSTAND.unbekannt, "Zustand");
});

pruefen("Nach dem Antippen erscheint der Wartezustand", () => {
  gleich(
    fahrzustandAbleiten({
      auf: false,
      ab: false,
      befehlAuf: { ziel: true, seit: T },
      befehlAb: { ziel: false, seit: T },
      jetzt: T + 100,
    }),
    FAHRZUSTAND.wirdGefahren,
    "Zustand"
  );
});

/*
 * Die Behauptung, um die es bei der Frist geht.
 *
 * Bei einem Richtungswechsel schaltet die Sicherheitsschicht zuerst 500 ms
 * beide Ausgaenge aus. Waehrend dieser Pause arbeitet die Anlage korrekt — sie
 * ist nur absichtlich langsam. Erschiene das als "keine Rueckmeldung", wuerde
 * die Oberflaeche eine Sicherheitsregel als Stoerung ausgeben, und der Bediener
 * drueckte noch einmal.
 */
pruefen("Eine korrekt arbeitende Umschaltpause ist nie keine Rückmeldung", () => {
  // Unguenstigster Fall: die Pause laeuft voll aus, und danach kommt der Wert
  // erst mit dem naechsten Takt und ueber den WebSocket.
  const zustand = fahrzustandAbleiten({
    auf: false,
    ab: false,
    befehlAuf: { ziel: false, seit: T },
    befehlAb: { ziel: true, seit: T },
    jetzt: T + UMSCHALTPAUSE,
  });
  gleich(zustand, FAHRZUSTAND.wirdGefahren, "Zustand am Ende der Umschaltpause");
});

pruefen("Die Fahrfrist lässt der Umschaltpause die volle Schaltfrist Luft", () => {
  gleich(FAHR_RUECKMELDEFRIST, UMSCHALTPAUSE + RUECKMELDEFRIST, "Frist");
  if (FAHR_RUECKMELDEFRIST <= RUECKMELDEFRIST) {
    throw new Error("die Fahrfrist muss länger sein als die Schaltfrist");
  }
});

pruefen("Nach der Fahrfrist wechselt der Zustand doch", () => {
  gleich(
    fahrzustandAbleiten({
      auf: false,
      ab: false,
      befehlAb: { ziel: true, seit: T },
      jetzt: T + FAHR_RUECKMELDEFRIST,
    }),
    FAHRZUSTAND.keineRueckmeldung,
    "Zustand"
  );
});

pruefen("Meldet die Anlage die Fahrt, zeigt die Kachel wieder das Ist", () => {
  gleich(
    fahrzustandAbleiten({
      auf: false,
      ab: true,
      befehlAuf: { ziel: false, seit: T },
      befehlAb: { ziel: true, seit: T },
      jetzt: T + 5000,
    }),
    FAHRZUSTAND.faehrtAb,
    "Zustand"
  );
});

pruefen("Der älteste offene Befehl bestimmt die Frist", () => {
  // Sonst schoebe ein spaeter nachgereichter Vermerk die Stoerungsmeldung
  // immer weiter hinaus.
  gleich(
    fahrzustandAbleiten({
      auf: false,
      ab: false,
      befehlAb: { ziel: true, seit: T },
      befehlAuf: { ziel: true, seit: T + FAHR_RUECKMELDEFRIST },
      jetzt: T + FAHR_RUECKMELDEFRIST,
    }),
    FAHRZUSTAND.keineRueckmeldung,
    "Zustand"
  );
});

pruefen("Die Fahrziele belegen immer beide Ausgänge", () => {
  gleich(JSON.stringify(fahrziele("auf")), JSON.stringify({ auf: true, ab: false }), "auf");
  gleich(JSON.stringify(fahrziele("ab")), JSON.stringify({ auf: false, ab: true }), "ab");
  gleich(JSON.stringify(fahrziele("halt")), JSON.stringify({ auf: false, ab: false }), "halt");
});

pruefen("Jeder Fahrzustand hat einen Text", () => {
  for (const zustand of Object.values(FAHRZUSTAND)) {
    const text = fahrzustandstext(zustand);
    if (typeof text !== "string" || text === "") {
      throw new Error(`ohne Text: ${zustand}`);
    }
  }
});

pruefen("Die beiden Wege in unbekannt sind auch beim Antrieb unterscheidbar", () => {
  gleich(fahrzustandstext(FAHRZUSTAND.unbekannt, true), "unbekannt", "Text");
  gleich(fahrzustandstext(FAHRZUSTAND.unbekannt, false), "nicht am Bus", "Text");
});

// ----- Wartet dieser Befehl ueberhaupt? --------------------------------------

/*
 * Der Fehler aus dem Betrieb: eine Kachel meldete „keine Rückmeldung", obwohl
 * die Anlage genau das tat, was befohlen war.
 *
 * Der WebSocket schickt nach dem Vollbild nur noch **Aenderungen**. Ein
 * Befehl, dessen Zielwert schon anliegt, aendert nichts — es kommt also nie
 * eine Meldung, die den Vermerk aufloest. Er bleibt stehen und wird nach
 * 1,5 s zur Stoerungsanzeige.
 */

pruefen("Ein Befehl auf einen Wert, der schon anliegt, wartet nicht", () => {
  gleich(vermerkNoetig(true, true), false, "an, und an ist schon");
  gleich(vermerkNoetig(false, false), false, "aus, und aus ist schon");
});

pruefen("Ein Befehl auf einen anderen Wert wartet", () => {
  gleich(vermerkNoetig(false, true), true, "aus nach an");
  gleich(vermerkNoetig(true, false), true, "an nach aus");
});

// `null` ist nicht `false` — dieselbe Regel wie ueberall in diesem Modul.
pruefen("Auf einen nie gemeldeten Wert wird gewartet", () => {
  gleich(vermerkNoetig(null, false), true, "nie gemeldet, Ziel aus");
  gleich(vermerkNoetig(null, true), true, "nie gemeldet, Ziel an");
});

/*
 * Der konkrete Fall am Antrieb. Ein Fahrbefehl vermerkt **beide** Ausgaenge,
 * und beim Losfahren stimmt einer davon schon: „Ab" will den Auf-Ausgang aus,
 * und aus ist er.
 */
pruefen("Beim Losfahren wartet nur die Richtung, die sich ändert", () => {
  const ziele = fahrziele("ab");
  gleich(vermerkNoetig(false, ziele.auf), false, "Auf-Ausgang war schon aus");
  gleich(vermerkNoetig(false, ziele.ab), true, "Ab-Ausgang muss anziehen");
});

/*
 * Der schlimmste Fall: „Stop" an einem Antrieb, der schon steht. Beide
 * Ausgaenge sind aus und sollen aus sein — es aendert sich **gar nichts**.
 * Wartete die Kachel darauf, meldete sie unweigerlich eine Stoerung.
 */
pruefen("Stop an einem stehenden Antrieb wartet auf nichts", () => {
  const ziele = fahrziele("halt");
  gleich(vermerkNoetig(false, ziele.auf), false, "Auf-Ausgang");
  gleich(vermerkNoetig(false, ziele.ab), false, "Ab-Ausgang");
});

/*
 * Und die Gegenprobe: dieselbe Taste an einem fahrenden Antrieb wartet sehr
 * wohl. Der Vermerk darf nicht pauschal wegfallen, sonst zeigte die Kachel
 * nie mehr „wird gefahren …".
 */
pruefen("Stop an einem fahrenden Antrieb wartet", () => {
  const ziele = fahrziele("halt");
  gleich(vermerkNoetig(true, ziele.ab), true, "Ab-Ausgang läuft noch");
});

/*
 * Ein Antrieb, den die Abschaltgrenze abgeschaltet hat, steht: beide
 * Ausgaenge aus. Ein erneutes „Ab" muss ihn wieder anfahren lassen — die
 * Sicherheitsschicht tut das auch —, und die Kachel muss darauf warten.
 */
pruefen("Nach der Abschaltgrenze wartet dieselbe Richtung wieder", () => {
  const ziele = fahrziele("ab");
  gleich(vermerkNoetig(false, ziele.ab), true, "Ab-Ausgang muss wieder anziehen");
});

// ----- Der Nachschub beim Gedrückthalten -------------------------------------

/*
 * Die wichtigste Regel dieses Auftrags.
 *
 * Ein gehaltener Fahrbefehl gilt im Backend nur 300 ms; die Oberfläche schickt
 * ihn nach, solange der Finger liegt. Das **Aufhören** ist dabei die
 * Sicherheitsfunktion, und sauberes Loslassen ist nur einer von vielen Wegen,
 * wie ein Finger verschwindet.
 *
 * Deshalb ist die Frage andersherum gestellt: nachgeschickt wird nur, solange
 * positiv feststeht, dass der Finger liegt. Was hier geprüft wird, ist genau
 * dieses „nur".
 */

/** Ein Zustand, in dem alles stimmt — Ausgangspunkt jeder Gegenprobe. */
function haltend(abweichung = {}) {
  return {
    fingerLiegt: true,
    sichtbar: true,
    fokus: true,
    verbunden: true,
    imDokument: true,
    seit: T,
    jetzt: T + 1000,
    ...abweichung,
  };
}

pruefen("Solange alles stimmt, wird nachgeschickt", () => {
  gleich(nachschubErlaubt(haltend()), true, "Nachschub");
});

/*
 * Jede einzelne Bedingung muss für sich genügen, den Nachschub zu beenden.
 * Diese Schleife ist der Grund, warum die Regel als Zustandsfrage gebaut ist
 * und nicht als Liste von Endereignissen: Ereignisse muss man aufzählen,
 * Zustände nicht.
 */
pruefen("Jede fehlende Bedingung beendet den Nachschub", () => {
  for (const feld of ["fingerLiegt", "sichtbar", "fokus", "verbunden", "imDokument"]) {
    gleich(nachschubErlaubt(haltend({ [feld]: false })), false, `ohne ${feld}`);
  }
});

/*
 * Ein unbekannter Zustand ist kein Beweis. `undefined` heißt „ich weiß es
 * nicht", und wer es nicht weiß, schickt nicht nach — sonst hinge die
 * Sicherheit daran, dass jeder Aufrufer alle Felder füllt.
 */
pruefen("Ein unbekannter Zustand gilt nicht als liegender Finger", () => {
  gleich(nachschubErlaubt({ jetzt: T, seit: T }), false, "leere Lage");
  gleich(nachschubErlaubt(haltend({ fingerLiegt: undefined })), false, "Finger unbekannt");
});

/*
 * Der eine Fall, den weder die Zustandsprüfung noch der Totmann im Backend
 * abfangen: ein Touch-Treiber, der das Loslassen verschluckt. Der Zeiger gilt
 * dann weiter als erfasst, und die Seite schickt brav weiter nach.
 */
pruefen("Nach der Höchsthaltedauer hört das Halten von selbst auf", () => {
  gleich(nachschubErlaubt(haltend({ jetzt: T + HALTE_HOECHSTDAUER - 1 })), true, "davor");
  gleich(nachschubErlaubt(haltend({ jetzt: T + HALTE_HOECHSTDAUER })), false, "danach");
});

pruefen("Der Nachschubtakt liegt unter der Totmannfrist", () => {
  // 300 ms hält der Befehl im Backend. Läge der Takt darüber, stotterte jede
  // gehaltene Fahrt; läge er genau darauf, hinge sie an einem einzelnen
  // Befehl, der nicht verloren gehen darf.
  if (!(NACHSCHUBTAKT < 300)) {
    throw new Error(`Takt ${NACHSCHUBTAKT} ms ist nicht kürzer als die Totmannfrist`);
  }
});

// ----- Position und Schieber -------------------------------------------------

pruefen("Eine unbekannte Position ist ein Strich und keine Null", () => {
  gleich(positionstext(null), "—", "null");
  gleich(positionstext(undefined), "—", "undefined");
  gleich(positionstext(0), "0 %", "wirklich ganz oben");
  gleich(positionstext(47.4), "47 %", "gerundet");
});

pruefen("Die Füllung wächst von oben nach unten", () => {
  gleich(fuellhoehe(0), 0, "offen ist leer");
  gleich(fuellhoehe(100), 100, "geschlossen ist voll");
  gleich(fuellhoehe(null), 0, "unbekannt füllt nichts");
  gleich(fuellhoehe(140), 100, "über den Anschlag hinaus");
  gleich(fuellhoehe(-20), 0, "unter den Anschlag");
});

pruefen("Ohne Fahrdauer lässt sich der Schieber nicht ziehen", () => {
  const lage = ziehbarkeit({ position_prozent: null, position_grund: "fahrdauer-fehlt" });
  gleich(lage.ziehbar, false, "ziehbar");
  gleich(lage.kurz, "Fahrdauer fehlt", "Kurzform");
  if (!lage.grund.includes("Konfiguration")) throw new Error(`Grund war: ${lage.grund}`);
});

pruefen("Ohne Position lässt sich der Schieber nicht ziehen", () => {
  const lage = ziehbarkeit({ position_prozent: null, position_grund: "nie-referenziert" });
  gleich(lage.ziehbar, false, "ziehbar");
  gleich(lage.kurz, "noch nie referenziert", "Kurzform");
  if (!lage.grund.includes("Endlagen")) throw new Error(`Grund war: ${lage.grund}`);
});

pruefen("Mit Fahrdauer und Position ist er ziehbar", () => {
  const lage = ziehbarkeit({ position_prozent: 0 });
  gleich(lage.ziehbar, true, "ziehbar");
  gleich(lage.grund, null, "Grund");
});

/*
 * Der Live-Stand schlaegt die Geraeteliste. Eine Busstoerung macht aus einer
 * bekannten Position eine unbekannte, waehrend die Bedienseite offen steht —
 * und die Geraeteliste ist dann Stunden alt.
 */
pruefen("Der Antriebsstand aus dem WebSocket gilt vor der Geräteliste", () => {
  const geraet = { position_prozent: 40, position_grund: null };
  const stand = { position_prozent: null, position_grund: "fahrt-unterbrochen" };
  const lage = ziehbarkeit(geraet, stand);
  gleich(lage.ziehbar, false, "ziehbar");
  gleich(lage.kurz, "Fahrt wurde unterbrochen", "Kurzform");
});

// ----- Warum es keine Position gibt ------------------------------------------

/*
 * **Eine Meldung fuer viele Ursachen zwingt jedes Mal zum Raten.** Die fuenf
 * Lagen verlangen Verschiedenes: messen, referenzieren, oder gar nichts. Jede
 * bekommt deshalb ihren eigenen halben Satz.
 */
pruefen("Jeder Grund hat seinen eigenen Satz", () => {
  gleich(positionsgrundtext("nie-referenziert"), "noch nie referenziert", "nie referenziert");
  gleich(positionsgrundtext("fahrdauer-fehlt"), "Fahrdauer fehlt", "Fahrdauer");
  gleich(positionsgrundtext("fahrt-unterbrochen"), "Fahrt wurde unterbrochen", "unterbrochen");
  gleich(positionsgrundtext("fahrdauer-geaendert"), "Fahrdauer wurde geändert", "geändert");
});

/*
 * „Seit dem Neustart" allein sieht nach Fehler aus. Mit der Uhrzeit daneben
 * sieht es nach Stromausfall aus, und genau das ist es meistens.
 */
pruefen("Beim Neustart steht die Uhrzeit dabei", () => {
  // 03:12 Ortszeit, wie immer der Prüfrechner steht.
  const zeitpunkt = new Date();
  zeitpunkt.setHours(3, 12, 0, 0);
  const sekunden = Math.floor(zeitpunkt.getTime() / 1000);
  gleich(positionsgrundtext("seit-neustart", sekunden), "seit dem Neustart um 03:12", "mit Uhr");
  // Ohne bekannten Zeitpunkt wird keine erfunden.
  gleich(positionsgrundtext("seit-neustart", null), "seit dem Neustart", "ohne Uhr");
});

/*
 * Ein Grund, den diese Oberflaeche nicht kennt, kann nur aus einer neueren
 * Steuerung stammen. Dann ist „unbekannt" ohne Erklaerung die Auskunft, die
 * stimmt — geraten wird nicht.
 */
pruefen("Ein unbekannter Grund wird nicht geraten", () => {
  gleich(positionsgrundtext("windautomatik-hat-uebernommen"), "unbekannt", "neuer Grund");
  gleich(positionsgrundtext(null), "unbekannt", "gar kein Grund");
});

/*
 * Der letzte gespeicherte Wert beantwortet die Frage, die als naechstes kommt:
 * „und wo war er vorher?". Ohne Zeitstempel bleibt er weg — eine Zahl ohne
 * Datum ist eine Zahl ohne Halt.
 */
pruefen("Der letzte gespeicherte Wert steht datiert dabei", () => {
  const heute = new Date();
  heute.setHours(7, 14, 0, 0);
  const geraet = {
    letzte_position: { prozent: 62, gespeichert_am: Math.floor(heute.getTime() / 1000) },
  };
  gleich(
    gespeichertertext(geraet, "Fahrt wurde unterbrochen"),
    "Position unbekannt: Fahrt wurde unterbrochen. Zuletzt gespeichert: 62 % um 07:14.",
    "mit Zeitstempel"
  );
});

pruefen("Ohne Zeitstempel bleibt der alte Wert weg", () => {
  const geraet = { letzte_position: { prozent: 62, gespeichert_am: null } };
  gleich(
    gespeichertertext(geraet, "Fahrt wurde unterbrochen"),
    "Position unbekannt: Fahrt wurde unterbrochen.",
    "ohne Zeitstempel"
  );
});

pruefen("Ohne gespeicherten Satz steht nur der Grund da", () => {
  gleich(
    gespeichertertext({ letzte_position: null }, "noch nie referenziert"),
    "Position unbekannt: noch nie referenziert.",
    "ohne Satz"
  );
});

// ----- Herkunft der Fahrdauer ------------------------------------------------

/*
 * Die Jahreszahl steht nur da, wenn sie etwas sagt. Sie wegzulassen, wenn sie
 * zaehlt, waere der schlimmere Fehler: „gemessen am 14.08." an einem fuenf
 * Jahre alten Wert liest sich wie neulich, und genau davor soll die Angabe
 * schuetzen.
 */
pruefen("Ein Datum aus diesem Jahr steht ohne Jahreszahl", () => {
  const jahr = new Date().getFullYear();
  gleich(datumKurz(`${jahr}-08-14`), "14.08.", "Datum");
});

pruefen("Ein Datum aus einem anderen Jahr trägt die Jahreszahl", () => {
  const vorjahr = new Date().getFullYear() - 1;
  gleich(datumKurz(`${vorjahr}-08-14`), `14.08.${vorjahr}`, "Datum");
});

pruefen("Ohne Datum gibt es keine Angabe", () => {
  gleich(datumKurz(null), null, "null");
  gleich(datumKurz(""), null, "leer");
  // Kein halb geratenes Datum aus etwas, das keines ist.
  gleich(datumKurz("neulich"), null, "Unfug");
});

// ----- Ist-Zustand als Szenenziel --------------------------------------------

/*
 * Die eine Regel, um die es hier geht: **aus unbekannt wird kein Ziel.**
 *
 * Eine erfundene Position sieht echt aus und ist falsch — und sie wuerde beim
 * naechsten Abruf der Szene wirklich angefahren. Dafuer gibt es den dritten
 * Zustand „nicht in der Szene", und der bleibt hier stehen.
 */

/*
 * Das Gerät kommt so aus `/api/geraete`. **Ein Antrieb ohne Position trägt
 * immer einen Grund** — serverseitig ist beides ein Feld (`Positionslage` ist
 * entweder `Bekannt(position)` oder `Unbekannt(grund)`), es gibt die
 * Kombination „keine Position, kein Grund" also gar nicht. Die Behauptungen
 * unten geben deshalb nie ein Gerät ohne `position_grund` hinein: das wäre ein
 * Zustand, den die Anlage nicht herstellen kann, und was dabei herauskommt,
 * sagt über die Oberfläche nichts aus.
 */
const ANTRIEB = {
  fahrbar: true,
  antrieb: "rollladen.sued.auf",
  fahrdauer_ms: 20000,
  position_grund: "nie-referenziert",
};
const LICHT = { fahrbar: false, verfuegbar: true, datenpunkte: { schalten: "licht.flur" } };

pruefen("Eine bekannte Position wird zum Ziel", () => {
  const ziel = szenenziel(ANTRIEB, { position_prozent: 42.4 });
  gleich(ziel.art, "position", "Art");
  // Die Schaetzung traegt eine Nachkommastelle, das Zielfeld ganze Prozent.
  gleich(ziel.prozent, 42, "Prozent");
  gleich(ziel.grund, undefined, "kein Grund");
});

/*
 * **Der Grund steht da, nicht „unbekannt".** Eine Sammelmeldung zwaenge den
 * Bediener zum Raten, ob er messen, referenzieren oder gar nichts tun muss —
 * genau die Frage, die der `Positionsgrund` beantwortet.
 */
pruefen("Eine unbekannte Position wird kein Ziel und nennt den Grund", () => {
  const ziel = szenenziel(ANTRIEB, { position_prozent: null, position_grund: "nie-referenziert" });
  gleich(ziel.art, undefined, "keine Art");
  gleich(ziel.grund, "noch nie referenziert", "Grund");
});

/*
 * Zwei Gruende, und sie sind verschieden: das eine geht mit der naechsten
 * Referenzfahrt weg, das andere erst, wenn jemand misst. Wer den Unterschied
 * nicht liest, wartet auf etwas, das nie von selbst kommt.
 */
pruefen("Ohne Fahrdauer nennt der Grund die Fahrdauer", () => {
  // So meldet die Anlage diesen Fall: `fahrdauer_ms` leer und dazu der
  // passende Grund. Nachgestellt an einer laufenden Anlage.
  const ohne = { ...ANTRIEB, fahrdauer_ms: null, position_grund: "fahrdauer-fehlt" };
  gleich(
    szenenziel(ohne, { position_prozent: null, position_grund: "fahrdauer-fehlt" }).grund,
    "Fahrdauer fehlt",
    "Grund"
  );
});

/*
 * Der Live-Stand schlaegt die Geraeteliste. Sie steht im Kiosk tagelang; wird
 * aus einer bekannten Position waehrend einer Busstoerung eine unbekannte, ist
 * der frische Grund der richtige.
 */
pruefen("Der Live-Grund gilt vor dem aus der Geräteliste", () => {
  const veraltet = { ...ANTRIEB, position_grund: "nie-referenziert" };
  gleich(
    szenenziel(veraltet, { position_prozent: null, position_grund: "fahrt-unterbrochen" }).grund,
    "Fahrt wurde unterbrochen",
    "Grund"
  );
});

/*
 * Der Rueckfall auf die Geraeteliste, wenn der Live-Kanal fuer diesen Antrieb
 * noch nichts geliefert hat. Der Aufrufer gibt dann `null` — und `null` darf
 * den Grund nicht verschlucken.
 */
pruefen("Ohne Live-Stand kommt der Grund aus der Geräteliste", () => {
  gleich(
    szenenziel(ANTRIEB, { position_prozent: null, position_grund: null }).grund,
    "noch nie referenziert",
    "Grund"
  );
});

/*
 * Die Zusage als Ganzes: **kein Grund, den die Anlage kennt, wird zur
 * Sammelmeldung.** „unbekannt" bleibt dem Fall vorbehalten, in dem eine
 * neuere Steuerung einen Grund schickt, den diese Oberflaeche nicht kennt.
 */
pruefen("Kein Grund der Anlage wird zur Sammelmeldung", () => {
  for (const grund of [
    "nie-referenziert",
    "fahrdauer-fehlt",
    "seit-neustart",
    "fahrt-unterbrochen",
    "fahrdauer-geaendert",
  ]) {
    const ziel = szenenziel({ ...ANTRIEB, position_grund: grund }, { position_prozent: null });
    if (ziel.grund === "unbekannt") throw new Error(`${grund} wurde zur Sammelmeldung`);
    if (!ziel.grund) throw new Error(`${grund} ergab gar keinen Grund`);
  }
});

pruefen("Ein Antrieb ohne zugeordnete Kanäle wird kein Ziel", () => {
  const ohne = { ...ANTRIEB, antrieb: null };
  gleich(szenenziel(ohne, { position_prozent: 50 }).grund, "kein Antrieb zugeordnet", "Grund");
});

pruefen("Ein Licht wird zum Ziel, an wie aus", () => {
  gleich(szenenziel(LICHT, { wert: true }).an, true, "an");
  gleich(szenenziel(LICHT, { wert: false }).an, false, "aus");
  gleich(szenenziel(LICHT, { wert: false }).art, "schalten", "Art");
});

/*
 * `null` heisst „nie gemeldet" und ist etwas anderes als „aus". Wer daraus ein
 * „aus" machte, schriebe in die Szene, das Licht solle ausgehen — und traefe
 * damit zufaellig in der Haelfte der Faelle daneben.
 */
pruefen("Ein nie gemeldeter Wert wird kein Ziel", () => {
  gleich(szenenziel(LICHT, { wert: null }).grund, "nie gemeldet", "Grund");
});

pruefen("Ein Licht ohne Klemme wird kein Ziel", () => {
  const fort = { ...LICHT, verfuegbar: false };
  gleich(szenenziel(fort, { wert: true }).grund, "Klemme fehlt", "Grund");
});

pruefen("Ein Licht ohne Datenpunkt wird kein Ziel", () => {
  const leer = { ...LICHT, datenpunkte: {} };
  gleich(szenenziel(leer, { wert: true }).grund, "kein Datenpunkt zugeordnet", "Grund");
});

// ----- Die Reihenfolge der Befehle einer Geste -------------------------------

/*
 * Der Wettlauf, um den es hier geht.
 *
 * Eine Geste schickt mehrere Befehle. Über HTTP ist die Reihenfolge des
 * Eintreffens nicht garantiert — zwei Anfragen können über zwei Verbindungen
 * laufen und sich überholen. Dreht sich dabei ein Paar um, gilt am Ende der
 * getastete Befehl, und der Antrieb steht nach 300 ms:
 *
 * - Beim Tipper: der durchfahrende kommt zuerst an, der getastete überholt
 *   ihn. Ein Antippen, das bis zur Endlage sollte, bewegt den Rollladen einen
 *   Fingerbreit.
 * - Beim Loslassen: ein noch fliegender Nachschub kommt nach dem „halt" an und
 *   startet neue 300 ms.
 *
 * Beides ist selten und kaum nachzustellen — also genau die Sorte Fehler, die
 * später niemand findet. Deshalb steht sie hier.
 */

/** Ein Absender, der sich Zeit lässt und mitschreibt, was ankommt. */
function langsamerAbsender() {
  const angekommen = [];
  return {
    angekommen,
    // Der erste Befehl braucht am längsten. Ohne Kette überholt ihn jeder
    // folgende — genau der Fall aus dem Betrieb.
    schicken: (name, dauer) =>
      new Promise((fertig) =>
        setTimeout(() => {
          angekommen.push(name);
          fertig();
        }, dauer)
      ),
  };
}

pruefen("Ein langsamer erster Befehl wird nicht überholt", async () => {
  const netz = langsamerAbsender();
  const kette = befehlskette();

  kette.einreihen(() => netz.schicken("getastet", 40));
  await kette.einreihen(() => netz.schicken("durchfahren", 0));

  gleich(netz.angekommen.join(" → "), "getastet → durchfahren", "Reihenfolge");
});

pruefen("Der Halt kommt hinter jedem Nachschub an", async () => {
  const netz = langsamerAbsender();
  const kette = befehlskette();

  kette.einreihen(() => netz.schicken("nachschub 1", 30));
  kette.einreihen(() => netz.schicken("nachschub 2", 20));
  await kette.einreihen(() => netz.schicken("halt", 0));

  gleich(
    netz.angekommen.join(" → "),
    "nachschub 1 → nachschub 2 → halt",
    "Reihenfolge"
  );
});

/*
 * Der Halt ist der eine Befehl, der niemals ausfallen darf. Hielte ein
 * abgelehnter Nachschub die Kette auf, bliebe er liegen — und der Antrieb
 * führe, bis der Totmann greift.
 */
pruefen("Ein gescheiterter Befehl hält die Kette nicht auf", async () => {
  const netz = langsamerAbsender();
  const kette = befehlskette();

  kette.einreihen(() => Promise.reject(new Error("abgelehnt")));
  await kette.einreihen(() => netz.schicken("halt", 0));

  gleich(netz.angekommen.join(" → "), "halt", "Reihenfolge");
});

/*
 * Solange etwas unterwegs ist, wird kein Nachschub nachgelegt: an langsamem
 * Netz stauten sie sich sonst. Ein ausgelassener Takt kostet nichts, die
 * Totmannfrist ist länger.
 */
/*
 * Derselbe Wettlauf an der Fahrdauermessung — und dort mit sichtbarer Folge.
 *
 * Beim gemeldeten Stillstand gehen zwei Befehle hinaus: der Halt der ersten
 * Messfahrt und die Gegenfahrt der zweiten. Überholt der Halt die Gegenfahrt,
 * läuft der Antrieb an und wird sofort wieder stromlos. Die bestromte Zeit
 * wächst dann nicht, der Ablauf bricht nach der Anlaufgeduld ab und meldet
 * „Es ist kein Strom geflossen" — an einer Anlage, an der nichts kaputt ist.
 * Ohne Messung bleibt die Fahrdauer leer und der Schieber gesperrt.
 */
pruefen("Beim Richtungswechsel der Messung überholt die Gegenfahrt den Halt nicht", async () => {
  const netz = langsamerAbsender();

  // Der Halt braucht länger — genau der Fall aus dem Betrieb: er geht zuerst
  // ab, muss sich aber erst eine zweite Verbindung suchen.
  await wechsel((befehl) => netz.schicken(befehl, befehl === "halt" ? 40 : 0));

  gleich(netz.angekommen.join(" → "), "halt → auf", "Reihenfolge");
});

pruefen("Die Kette sagt, ob noch etwas unterwegs ist", async () => {
  const netz = langsamerAbsender();
  const kette = befehlskette();

  gleich(kette.offen, 0, "vorher");
  const lauf = kette.einreihen(() => netz.schicken("nachschub", 10));
  gleich(kette.offen, 1, "während");
  await lauf;
  gleich(kette.offen, 0, "danach");
});

// ----- Die Ziehgeste der Zentralbefehle --------------------------------------

pruefen("Ein Antippen ohne Weg löst keinen Zentralbefehl aus", () => {
  gleich(ziehrichtung(0, 600), null, "Richtung");
  gleich(ziehrichtung(3, 600), null, "Richtung");
  gleich(ziehrichtung(-3, 600), null, "Richtung");
});

pruefen("Diesseits der Schwelle passiert nichts", () => {
  // 600 breit, halbe Bahn 300, Anteilsschwelle 120 — über dem Mindestweg.
  const schwelle = 300 * ZIEHSCHWELLE_ANTEIL;
  gleich(ziehrichtung(schwelle - 1, 600), null, "knapp davor");
  gleich(ziehrichtung(-(schwelle - 1), 600), null, "knapp davor, links");
});

pruefen("Jenseits der Schwelle löst die gezogene Richtung aus", () => {
  const schwelle = 300 * ZIEHSCHWELLE_ANTEIL;
  gleich(ziehrichtung(schwelle, 600), "rechts", "rechts");
  gleich(ziehrichtung(-schwelle, 600), "links", "links");
  gleich(ziehrichtung(9999, 600), "rechts", "weit rechts");
});

pruefen("Auf schmaler Bahn gilt der Mindestweg", () => {
  // 120 breit, halbe Bahn 60, Anteilsschwelle 24 — darunter greift der
  // Mindestweg. Sonst wäre die Geste am Handy ein paar Millimeter.
  gleich(ziehrichtung(30, 120), null, "unter dem Mindestweg");
  gleich(ziehrichtung(ZIEHSCHWELLE_MINDESTWEG, 120), "rechts", "am Mindestweg");
});

pruefen("Ohne Bahnbreite löst nichts aus", () => {
  // Beim ersten Zeichnen und in einer verborgenen Ansicht ist die Bahn null
  // breit. Ein Zentralbefehl aus einer ungemessenen Bahn wäre geraten.
  gleich(ziehrichtung(500, 0), null, "keine Breite");
  gleich(ziehrichtung(500, NaN), null, "keine Zahl");
});

pruefen("Der Griff läuft nicht aus seiner Bahn", () => {
  gleich(griffweg(50, 600), 50, "innerhalb");
  gleich(griffweg(9999, 600), 300, "rechts begrenzt");
  gleich(griffweg(-9999, 600), -300, "links begrenzt");
});

pruefen("Der begrenzte Griff nimmt den Befehl nicht zurück", () => {
  // Der Griff zeigt den Weg an, er ist nicht der Weg. Ein Finger weit außerhalb
  // der Bahn löst weiterhin aus, obwohl der Griff längst steht.
  gleich(ziehrichtung(9999, 600), "rechts", "Richtung");
  gleich(griffweg(9999, 600), 300, "Griff steht am Rand");
});

// ----- Diagnose: der Filter über der Kanalliste -------------------------------

const EINGANG_UNBENANNT = { richtung: "eingang", benannt: false };
const AUSGANG_BENANNT = { richtung: "ausgang", benannt: true };

pruefen("Ohne Filter steht jeder Kanal da", () => {
  gleich(passtZumFilter(EINGANG_UNBENANNT, "alle"), true, "Eingang");
  gleich(passtZumFilter(AUSGANG_BENANNT, "alle"), true, "Ausgang");
});

pruefen("Der Richtungsfilter lässt genau eine Richtung durch", () => {
  gleich(passtZumFilter(EINGANG_UNBENANNT, "eingang"), true, "Eingang bei eingang");
  gleich(passtZumFilter(AUSGANG_BENANNT, "eingang"), false, "Ausgang bei eingang");
  gleich(passtZumFilter(AUSGANG_BENANNT, "ausgang"), true, "Ausgang bei ausgang");
  gleich(passtZumFilter(EINGANG_UNBENANNT, "ausgang"), false, "Eingang bei ausgang");
});

pruefen("Der Namensfilter fragt nicht nach der Richtung", () => {
  gleich(passtZumFilter(AUSGANG_BENANNT, "benannt"), true, "benannter Ausgang");
  gleich(passtZumFilter(EINGANG_UNBENANNT, "benannt"), false, "unbenannter Eingang");
  gleich(
    passtZumFilter({ richtung: "eingang", benannt: true }, "benannt"),
    true,
    "benannter Eingang"
  );
});

// Ein unbekannter Filter darf nie alles verschlucken: eine leere Liste sähe aus
// wie eine kaputte Anlage, dabei wäre nur der Filtername falsch geschrieben.
pruefen("Ein unbekannter Filter blendet nichts aus", () => {
  gleich(passtZumFilter(EINGANG_UNBENANNT, "gibtesnicht"), true, "Eingang");
  gleich(passtZumFilter(AUSGANG_BENANNT, undefined), true, "Ausgang ohne Filter");
});

// ----- Diagnose: die Lampe ----------------------------------------------------

// Dieselbe Ableitung wie in der Bedienung — und genau deshalb geprüft: in der
// Diagnose bedeuten Grün und Rot einen Zustand, und ein `null`, das dort als
// Rot erschiene, schickte den Suchenden an die falsche Klemme.
pruefen("Die Lampe wird für null niemals rot", () => {
  const zustand = zustandAbleiten({ wert: null, jetzt: T });
  gleich(zustand, ZUSTAND.unbekannt, "Zustand");
  gleich(zustandstext(zustand, true), "unbekannt", "Text");
});

pruefen("Die Lampe eines Kanals ohne Bus sagt, dass er fehlt", () => {
  const zustand = zustandAbleiten({ wert: null, verfuegbar: false, jetzt: T });
  gleich(zustand, ZUSTAND.unbekannt, "Zustand");
  gleich(zustandstext(zustand, false), "nicht am Bus", "Text");
});

// ----- Zeitpläne: was an der Zeile steht --------------------------------------

pruefen("Alle sieben Tage heißen täglich", () => {
  gleich(wochentagetext(0b111_1111), "täglich", "alle");
  gleich(wochentagetext(0b001_1111), "Montag bis Freitag", "Werktage");
  gleich(wochentagetext(0b110_0000), "am Wochenende", "Wochenende");
  gleich(wochentagetext(0b100_0000), "nur sonntags", "ein Tag");
  gleich(wochentagetext(0b100_0001), "Mo, So", "zwei Tage");
});

pruefen("Der Versatz trägt ein Vorzeichen und kein Minuszeichen aus der Tastatur", () => {
  gleich(
    zeitangabe({ art: "astro", ereignis: "untergang", versatz_minuten: -30 }),
    "Sonnenuntergang −30 min",
    "davor"
  );
  gleich(
    zeitangabe({ art: "astro", ereignis: "aufgang", versatz_minuten: 15 }),
    "Sonnenaufgang +15 min",
    "danach"
  );
  // Ohne Versatz steht das Ereignis allein da — „+0 min" wäre Lärm.
  gleich(
    zeitangabe({ art: "astro", ereignis: "aufgang", versatz_minuten: 0 }),
    "Sonnenaufgang",
    "ohne Versatz"
  );
  gleich(zeitangabe({ art: "uhr", stunde: 7, minute: 5 }), "07:05", "feste Uhrzeit");
});

pruefen("Heute, morgen, Wochentag — in dieser Reihenfolge", () => {
  const heute = "2026-08-21";
  gleich(ausloesungstext({ tag: "2026-08-21", uhr: "20:47" }, heute), "heute 20:47", "heute");
  gleich(ausloesungstext({ tag: "2026-08-22", uhr: "20:47" }, heute), "morgen 20:47", "morgen");
  gleich(
    ausloesungstext({ tag: "2026-08-24", uhr: "07:30" }, heute),
    "Montag 07:30",
    "in der Woche"
  );
  // Weiter weg als eine Woche: dann sagt der Wochentag nichts mehr, und das
  // Datum steht da.
  gleich(
    ausloesungstext({ tag: "2026-09-01", uhr: "07:30" }, heute),
    "01.09. 07:30",
    "weit weg"
  );
});

// Der Kalendertag kommt vom Server und trägt die Zeitzone der Anlage. Würde
// hier `Date` gerechnet, hieße „heute" in Kalifornien „gestern".
pruefen("Der Tagesabstand rechnet über Monats- und Jahresgrenzen", () => {
  gleich(tagesabstand("2026-08-31", "2026-09-01"), 1, "Monatswechsel");
  gleich(tagesabstand("2026-12-31", "2027-01-01"), 1, "Jahreswechsel");
  gleich(tagesabstand("2024-02-28", "2024-03-01"), 2, "Schaltjahr");
  gleich(tagesabstand("2026-08-21", "2026-08-21"), 0, "derselbe Tag");
  gleich(tagesabstand(null, "2026-08-21"), null, "ohne Angabe");
});

pruefen("Ein ausgesetzter Zeitplan nennt, wann er wieder greift", () => {
  const zeitplan = {
    aktiv: true,
    ausgesetzt: true,
    zeit: { art: "uhr", stunde: 20, minute: 47 },
    naechste: { tag: "2026-08-22", uhr: "20:47" },
  };
  gleich(aussetztext(zeitplan, "2026-08-21"), "ausgesetzt, wieder morgen 20:47", "ausgesetzt");
  zeitplan.ausgesetzt = false;
  zeitplan.naechste = { tag: "2026-08-21", uhr: "20:47" };
  gleich(aussetztext(zeitplan, "2026-08-21"), "nächste Auslösung heute 20:47", "in Betrieb");
});

pruefen("Abgeschaltet ist etwas anderes als ausgesetzt", () => {
  const zeitplan = {
    aktiv: false,
    ausgesetzt: false,
    zeit: { art: "uhr", stunde: 20, minute: 0 },
    naechste: null,
  };
  gleich(zeilentext(zeitplan, "2026-08-21"), "abgeschaltet · 20:00", "abgeschaltet");
});

// ----- Zeitpläne: Koordinaten deuten ------------------------------------------

function koordinatenGleich(eingabe, breite, laenge) {
  const gedeutet = koordinatenDeuten(eingabe);
  if (gedeutet === null) throw new Error(`${eingabe}: nicht gedeutet`);
  if (Math.abs(gedeutet.breite - breite) > 0.001) {
    throw new Error(`${eingabe}: Breite ${gedeutet.breite} statt ${breite}`);
  }
  if (Math.abs(gedeutet.laenge - laenge) > 0.001) {
    throw new Error(`${eingabe}: Länge ${gedeutet.laenge} statt ${laenge}`);
  }
}

pruefen("Koordinaten kommen in jeder Schreibweise an, in der man sie einfügt", () => {
  koordinatenGleich("52.5200, 13.4050", 52.5200, 13.4050);
  koordinatenGleich("52,5200 13,4050", 52.5200, 13.4050);
  koordinatenGleich("52.5200° N, 13.4050° E", 52.5200, 13.4050);
  koordinatenGleich("N 52° 31.200' E 13° 24.300'", 52.5200, 13.4050);
  koordinatenGleich("52°31'12\"N 13°24'18\"E", 52.5200, 13.4050);
  koordinatenGleich("52.5200 13.4050", 52.5200, 13.4050);
});

pruefen("Süd und West sind negativ", () => {
  koordinatenGleich("-33.8688, 151.2093", -33.8688, 151.2093);
  koordinatenGleich("33.8688 S, 151.2093 E", -33.8688, 151.2093);
  koordinatenGleich("40.7128 N, 74.0060 W", 40.7128, -74.006);
});

// Eine geratene Koordinate ergibt keinen Fehler, sondern eine falsche Uhrzeit —
// und die sieht echt aus. Deshalb wird nichts zurechtgebogen.
pruefen("Was sich nicht eindeutig deuten läßt, wird abgewiesen", () => {
  for (const eingabe of [
    "",
    "Berlin",
    "52.5200",
    "52.5200, 13.4050, 42",
    "95, 12",
    "51, 200",
    "-51 N, 12 E",
  ]) {
    if (koordinatenDeuten(eingabe) !== null) {
      throw new Error(`${eingabe} wurde angenommen`);
    }
  }
});

pruefen("Der Versatz zur Weltzeit steht als UTC±", () => {
  gleich(versatztext(120), "UTC+2", "Sommerzeit");
  gleich(versatztext(0), "UTC+0", "Weltzeit");
  gleich(versatztext(-330), "UTC−5:30", "halbe Stunde");
});

// ----- Die Ziehflaechen ------------------------------------------------------

/*
 * Keine Ziehgeste rollt die Seite.
 *
 * Diese Behauptungen messen kein Ergebnis einer Rechnung, sondern das
 * Stilblatt — und zwar an genau dem Markup, das die Oberflaeche baut. Das ist
 * hier der einzige Weg: `touch-action` vererbt sich nicht, massgeblich ist das
 * **getroffene** Element, und ob eines vergessen wurde, sieht man dem Quelltext
 * nicht an. Genau so entstand der gemeldete Fehler — die Schieberbahn war
 * geschuetzt, die Fuellung darin, die fast immer unter dem Finger liegt, nicht.
 *
 * Am Browser gemessen und nicht nachgelesen: es zaehlt, was der Browser des
 * Panels daraus macht.
 */
const ZIEHFLAECHEN = [
  {
    name: "Der Positionsschieber der Detailansicht",
    bauen: () => {
      const bahn = document.createElement("div");
      bahn.className = "schieber-bahn";
      for (const klasse of ["schieber-fuellung", "schieber-ziel", "schieber-griff"]) {
        const teil = document.createElement("div");
        teil.className = klasse;
        bahn.append(teil);
      }
      return bahn;
    },
  },
  {
    name: "Die Bahn des Zentralbefehls",
    bauen: () => {
      const bahn = document.createElement("div");
      bahn.className = "zentralbahn";
      const links = document.createElement("span");
      links.className = "zentral-ende";
      links.textContent = "▲ auf";
      const griff = document.createElement("button");
      griff.type = "button";
      griff.className = "zentral-griff";
      griff.textContent = "↔";
      const rechts = document.createElement("span");
      rechts.className = "zentral-ende";
      rechts.textContent = "ab ▼";
      bahn.append(links, griff, rechts);
      return bahn;
    },
  },
  {
    name: "Die gehaltene Fahrtaste",
    bauen: () => {
      const taste = document.createElement("button");
      taste.type = "button";
      taste.className = "fahrtaste";
      taste.textContent = "▼";
      return taste;
    },
  },
];

// Im Dokument, aber aus dem Bild: mit `hidden` waere es ein anderer Fall als
// der echte, und gemessen werden soll, was am Panel gilt.
const ziehprobe = document.createElement("div");
ziehprobe.style.cssText = "position: absolute; left: -9999px; top: 0";
document.body.append(ziehprobe);

for (const flaeche of ZIEHFLAECHEN) {
  pruefen(`${flaeche.name} gibt den Finger nicht ans Rollen`, () => {
    const wurzel = flaeche.bauen();
    ziehprobe.replaceChildren(wurzel);
    for (const teil of [wurzel, ...wurzel.querySelectorAll("*")]) {
      const benennung = teil.className || teil.localName;
      gleich(getComputedStyle(teil).touchAction, "none", `touch-action an ${benennung}`);
    }
  });
}

ziehprobe.remove();

/*
 * Die Sperre hinter einem Dialog haengt an `:has()` und `:modal`. Beides kann
 * ein Browser koennen oder nicht, und faellt es aus, rollt die Seite hinter der
 * Detailansicht wieder mit — lautlos. Also wird es gemessen und nicht
 * angenommen.
 */
pruefen("Ein offener Dialog sperrt das Rollen der Seite dahinter", () => {
  const dialog = document.createElement("dialog");
  document.body.append(dialog);
  try {
    dialog.showModal();
    if (!document.documentElement.matches(":has(dialog:modal)")) {
      throw new Error("der Browser kennt `:has(dialog:modal)` nicht");
    }
    gleich(getComputedStyle(document.documentElement).overflowY, "hidden", "Rollen der Seite");
  } finally {
    dialog.close();
    dialog.remove();
  }
});

pruefen("Ohne Dialog rollt die Seite wieder", () => {
  gleich(getComputedStyle(document.documentElement).overflowY, "visible", "Rollen der Seite");
});

/*
 * Und ein Wisch bleibt ein Wisch. Ohne diese Angabe deutet der Browser ein
 * waagerechtes Ueberziehen als Blaettern im Verlauf.
 *
 * Gemessen an beiden Elementen: je nach Browser rollt mal `html` und mal
 * `body`, und die Angabe vererbt sich nicht.
 */
for (const [name, element] of [
  ["am Dokument", document.documentElement],
  ["am Rumpf", document.body],
]) {
  pruefen(`Ein Wisch über den Rand hinaus blättert nicht im Verlauf (${name})`, () => {
    const stil = getComputedStyle(element);
    gleich(stil.overscrollBehaviorX, "none", "waagerecht");
    gleich(stil.overscrollBehaviorY, "none", "senkrecht");
  });
}

/*
 * Der eigentliche Riegel: ohne Verlaufseintraege kann kein Blaettern — weder
 * per Wisch noch per Taste — eine andere Ansicht hervorholen. Das ist genau
 * die Art Regel, die beim naechsten `location.hash = …` lautlos zurueckfaellt,
 * also wird sie gemessen — an beiden Stellen, die einen Eintrag anlegen
 * koennten: am Wechsel und am Start.
 *
 * `anker.festhalten` haengt dabei einen bleibenden Zuhoerer ans Fenster. Der
 * stoert hier nicht mehr, seit er nichts mehr anlegt: er zieht die Adresse
 * allein bei einem `popstate` zurecht, und den loest keine Pruefung aus.
 */
pruefen("Der Start legt keinen Verlaufseintrag an", () => {
  const tiefe = history.length;
  anker.festhalten();
  gleich(history.length, tiefe, "Länge des Verlaufs");
});

pruefen("Ein Ansichtswechsel legt keinen Verlaufseintrag an", () => {
  const anfangsanker = location.hash;
  const tiefe = history.length;
  try {
    anker.wechseln("#probe-eins");
    anker.wechseln("#probe-zwei");
    anker.berichtigen("#probe-drei");
    gleich(location.hash, "#probe-drei", "Adresse");
    gleich(history.length, tiefe, "Länge des Verlaufs");
  } finally {
    history.replaceState(null, "", anfangsanker || location.pathname);
  }
});

pruefen("Der Wechsel meldet sich, das Geradeziehen nicht", () => {
  const anfangsanker = location.hash;
  let meldungen = 0;
  const zaehlen = () => (meldungen += 1);
  window.addEventListener("hashchange", zaehlen);
  try {
    anker.wechseln("#probe-vier");
    gleich(meldungen, 1, "Meldungen nach dem Wechsel");
    anker.berichtigen("#probe-fuenf");
    gleich(meldungen, 1, "Meldungen nach dem Geradeziehen");
    // Derselbe Anker noch einmal ist kein Wechsel — sonst liefe jeder
    // Knopfdruck auf die schon offene Ansicht durch das ganze Zeichnen.
    anker.wechseln("#probe-fuenf");
    gleich(meldungen, 1, "Meldungen nach dem doppelten Anker");
  } finally {
    window.removeEventListener("hashchange", zaehlen);
    history.replaceState(null, "", anfangsanker || location.pathname);
  }
});

// ----- Ergebnis zeigen -------------------------------------------------------

// Erst abwarten, was noch laeuft. Ohne das stuende die Seite fertig da,
// waehrend die interessantesten Faelle noch unterwegs sind.
await Promise.all(laeufe);

const liste = document.getElementById("faelle");
for (const fall of faelle) {
  const zeile = document.createElement("li");
  const marke = document.createElement("span");
  marke.className = "merkmal";
  marke.textContent = fall.bestanden ? "hält" : "bricht";
  if (!fall.bestanden) marke.dataset.amBus = "nein";

  const text = document.createElement("span");
  text.className = "fuellt";
  text.textContent = fall.bestanden ? fall.name : `${fall.name} — ${fall.grund}`;

  zeile.append(marke, text);
  liste.append(zeile);
}

const gebrochen = faelle.filter((fall) => !fall.bestanden).length;
const ergebnis = document.getElementById("ergebnis");
ergebnis.textContent =
  gebrochen === 0
    ? `Alle ${faelle.length} Behauptungen halten.`
    : `${gebrochen} von ${faelle.length} Behauptungen brechen.`;
ergebnis.classList.toggle("band-fehler", gebrochen > 0);

// ----- Die Zustaende zum Ansehen ---------------------------------------------

/** Eine Position, an der man sieht, dass gerundet und nicht gerechnet wird. */
const BEISPIELPOSITION = 45;

const schau = document.getElementById("schau");
for (const zustand of Object.values(ZUSTAND)) {
  const kachel = document.createElement("div");
  kachel.className = "kachel";
  kachel.dataset.schaltbar = "nein";
  kachel.dataset.zustand = zustand;

  const sinnbild = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  sinnbild.setAttribute("class", "sinnbild");
  sinnbild.setAttribute("viewBox", "0 0 24 24");
  const zeichen = document.createElementNS("http://www.w3.org/2000/svg", "use");
  zeichen.setAttribute(
    "href",
    zustand === ZUSTAND.an ? "#sinnbild-lampe-voll" : "#sinnbild-lampe-umriss"
  );
  sinnbild.append(zeichen);

  const text = document.createElement("span");
  text.className = "kachel-text";
  const name = document.createElement("span");
  name.className = "kachel-name";
  name.textContent = "Deckenlicht";
  const unten = document.createElement("span");
  unten.className = "kachel-zustand";
  unten.textContent = zustandstext(zustand);
  text.append(name, unten);

  kachel.append(sinnbild, text);
  schau.append(kachel);
}

// Dasselbe fuer den Antrieb. Ohne Hardware ist das die einzige Moeglichkeit,
// die Kachel in allen Zustaenden zu sehen.
for (const zustand of Object.values(FAHRZUSTAND)) {
  const kachel = document.createElement("div");
  kachel.className = "kachel kachel-antrieb";
  kachel.dataset.schaltbar = "nein";
  kachel.dataset.zustand = zustand;

  const sinnbild = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  sinnbild.setAttribute("class", "sinnbild");
  sinnbild.setAttribute("viewBox", "0 0 24 24");
  const zeichen = document.createElementNS("http://www.w3.org/2000/svg", "use");
  zeichen.setAttribute("href", "#sinnbild-rollladen");
  sinnbild.append(zeichen);

  const text = document.createElement("span");
  text.className = "kachel-text";
  const name = document.createElement("span");
  name.className = "kachel-name";
  name.textContent = "Südfenster";
  const unterzeile = document.createElement("span");
  unterzeile.className = "kachel-unterzeile";

  // Die Position gehoert zur Schau dazu: „unbekannt" muss als Strich
  // erscheinen und nicht als Null, und das sieht man nur nebeneinander.
  const position = document.createElement("span");
  position.className = "kachel-position";
  const bekannt = zustand !== FAHRZUSTAND.unbekannt;
  position.textContent = positionstext(bekannt ? BEISPIELPOSITION : null);
  const unten = document.createElement("span");
  unten.className = "kachel-zustand";
  unten.textContent = fahrzustandstext(zustand);
  unterzeile.append(position, unten);
  text.append(name, unterzeile);

  const oeffner = document.createElement("button");
  oeffner.type = "button";
  oeffner.className = "kachel-oeffnen";
  oeffner.append(sinnbild, text);

  const tasten = document.createElement("div");
  tasten.className = "fahrtasten";
  for (const zeichenText of ["▲", "■", "▼"]) {
    const taste = document.createElement("button");
    taste.type = "button";
    taste.className = "fahrtaste";
    taste.textContent = zeichenText;
    tasten.append(taste);
  }

  kachel.append(oeffner, tasten);
  schau.append(kachel);
}

// ----- Der Schieber zum Ansehen ----------------------------------------------

/**
 * Die Lagen des Schiebers nebeneinander.
 *
 * Drei Dinge muessen sich dabei ohne Text unterscheiden: eine Fahrt mit Ziel
 * (zwei Marken), eine ohne (eine Marke) und eine gesperrte Bahn. Am Panel
 * sind sie durch zwanzig Sekunden Fahrt getrennt — hier stehen sie
 * nebeneinander.
 */
const SCHIEBERLAGEN = [
  { titel: "offen", ist: 0, ziel: null, ziehbar: true },
  { titel: "halb offen", ist: 45, ziel: null, ziehbar: true },
  { titel: "fährt auf ein Ziel", ist: 45, ziel: 80, ziehbar: true },
  { titel: "geschlossen", ist: 100, ziel: null, ziehbar: true },
  { titel: "Position unbekannt", ist: null, ziel: null, ziehbar: false },
];

const schieberschau = document.getElementById("schieberschau");
for (const lage of SCHIEBERLAGEN) {
  const kasten = document.createElement("div");
  kasten.className = "detail schieberprobe";
  kasten.dataset.ziehbar = lage.ziehbar ? "ja" : "nein";

  const titel = document.createElement("p");
  titel.className = "detail-prozent";
  titel.textContent = positionstext(lage.ist);

  const untertitel = document.createElement("p");
  untertitel.className = "detail-zustand leise";
  untertitel.textContent = lage.titel;

  const schieber = document.createElement("div");
  schieber.className = "schieber";
  const bahn = document.createElement("div");
  bahn.className = "schieber-bahn";

  const fuellung = document.createElement("div");
  fuellung.className = "schieber-fuellung";
  fuellung.style.height = `${fuellhoehe(lage.ist)}%`;

  const zielmarke = document.createElement("div");
  zielmarke.className = "schieber-ziel";
  zielmarke.hidden = lage.ziel === null;
  if (lage.ziel !== null) zielmarke.style.top = `${fuellhoehe(lage.ziel)}%`;

  const griff = document.createElement("div");
  griff.className = "schieber-griff";
  griff.style.top = `${fuellhoehe(lage.ist)}%`;

  bahn.append(fuellung, zielmarke, griff);
  schieber.append(bahn);
  kasten.append(titel, untertitel, schieber);
  schieberschau.append(kasten);
}

document.getElementById("knopf-thema-pruefung").addEventListener("click", umschalten);
