# Sichert die Konfigurationsdatenbank.
#
# Aufruf:
#   sicherung <datenbank> <zielverzeichnis> <aufbewahrungstage> \
#             <mindestens-behalten> <mindestabstand-minuten>
#
# Benutzt von zwei Stellen: vom taeglichen Timer (Mindestabstand 0) und vor
# jedem Start des Dienstes (Mindestabstand > 0, Begruendung unten).
#
# # Warum sqlite3 '.backup' und nicht cp
#
# Die Datenbank laeuft im WAL-Modus und wird vom Dienst offen gehalten. Eine
# Dateikopie erwischt dabei einen Stand zwischen zwei Schreibvorgaengen — die
# Kopie sieht heil aus und ist es nicht. `.backup` benutzt die
# Sicherungs-Schnittstelle von SQLite und liefert einen in sich stimmigen
# Stand, auch waehrend geschrieben wird.
set -euo pipefail

datenbank="$1"
ziel="$2"
aufbewahrungstage="$3"
mindestens_behalten="$4"
mindestabstand_minuten="$5"

if [ ! -f "$datenbank" ]; then
    echo "Keine Datenbank unter $datenbank — nichts zu sichern."
    exit 0
fi

mkdir -p "$ziel"

# **Der Mindestabstand ist der Schutz gegen die Neustartschleife.**
#
# Der Dienst startet endlos neu (RestartSec=5s, ohne StartLimitBurst). Ohne
# diese Sperre entstuende bei einem Startproblem alle fuenf Sekunden eine
# Sicherung: die Platte liefe voll, und die Aufbewahrung von Monaten waere von
# einer einzigen Nacht aufgefressen — ausgerechnet dann, wenn etwas nicht
# stimmt und die alten Staende gebraucht werden.
#
# Der Zweck bleibt erhalten: vor einem Update gibt es einen frischen Stand,
# denn dann liegt der letzte Start lange zurueck.
if [ "$mindestabstand_minuten" -gt 0 ]; then
    if find "$ziel" -maxdepth 1 -name 'hausautomation-*.sqlite' \
        -newermt "-$mindestabstand_minuten minutes" | grep -q .; then
        echo "Sicherung uebersprungen: es gibt eine juenger als" \
            "$mindestabstand_minuten Minuten."
        exit 0
    fi
fi

stand="$(date +%Y-%m-%dT%H-%M-%S)"
zieldatei="$ziel/hausautomation-$stand.sqlite"

sqlite3 "$datenbank" ".backup '$zieldatei'"
chmod 0640 "$zieldatei"
echo "Gesichert nach $zieldatei"

# Aufraeumen — aber nie das letzte Netz wegnehmen.
#
# Die juengsten Staende bleiben immer stehen, auch wenn sie aelter sind als die
# Aufbewahrungsfrist. Sonst raeumte der erste Lauf nach einem langen Stillstand
# alles weg, was es noch gab.
alle=()
while IFS= read -r zeile; do
    alle+=("${zeile#* }")
done < <(find "$ziel" -maxdepth 1 -name 'hausautomation-*.sqlite' -printf '%T@ %p\n' |
    sort -rn)

nummer=0
for datei in "${alle[@]}"; do
    nummer=$((nummer + 1))
    if [ "$nummer" -le "$mindestens_behalten" ]; then
        continue
    fi
    if [ -n "$(find "$datei" -maxdepth 0 -mtime "+$aufbewahrungstage")" ]; then
        rm -f -- "$datei"
        echo "Verworfen (aelter als $aufbewahrungstage Tage): $datei"
    fi
done
