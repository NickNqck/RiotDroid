#!/usr/bin/env bash
# Essaie l'installateur sous Wine, dans un préfixe jetable effacé à la fin.
#
#     installateur/essai-wine.sh [riotdroid.exe]
#
# Sans argument, compile d'abord l'exe pour x86_64-pc-windows-gnu (CARGO_TARGET_DIR
# et RUSTFLAGS sont respectés). WINE et WINESERVER désignent un autre Wine.
#
# Wine n'a pas de vrai PowerShell : les raccourcis et la commande « riotdroid » ne
# sont pas essayés ici, ni la fenêtre de l'installateur, ni ses messages.
set -euo pipefail

racine=$(cd -- "$(dirname -- "$0")/.." && pwd)
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$racine/Cargo.toml" | head -n 1)

premier() {
    local candidat
    for candidat in "$@"; do
        if command -v "$candidat" >/dev/null 2>&1; then
            command -v "$candidat"
            return
        fi
    done
    echo "Wine introuvable ($*) : indique-le par WINE et WINESERVER." >&2
    return 1
}
wine_bin=${WINE:-$(premier wine64 /usr/lib/wine/wine64 wine)}
wineserver_bin=${WINESERVER:-$(premier wineserver64 /usr/lib/wine/wineserver64 wineserver)}

if [ $# -ge 1 ]; then
    exe=$(realpath -- "$1")
else
    (cd "$racine" && cargo build --release --locked --target x86_64-pc-windows-gnu)
    exe=$(realpath -- "${CARGO_TARGET_DIR:-$racine/target}/x86_64-pc-windows-gnu/release/riotdroid.exe")
fi

tmp=$(mktemp -d)
prefixe=$tmp/prefixe
# Environnement vidé : rien du PC ne doit entrer dans Wine.
propre=(env -i LANG=C.UTF-8 LC_ALL=C.UTF-8 "HOME=$tmp" PATH=/usr/bin:/bin
    "WINEPREFIX=$prefixe" WINEDEBUG=-all "WINEDLLOVERRIDES=mscoree,mshtml=;winemenubuilder.exe=d")
w() { "${propre[@]}" timeout 300 "$wine_bin" "$@"; }
attendre_wine() { "${propre[@]}" timeout 300 "$wineserver_bin" -w; }

ouvert=
nettoyer() {
    exec 9>&- || true
    [ -z "$ouvert" ] || kill "$ouvert" 2>/dev/null || true
    "${propre[@]}" "$wineserver_bin" -k 2>/dev/null || true
    rm -rf -- "$tmp"
}
trap nettoyer EXIT

echec() {
    echo "ÉCHEC : $*" >&2
    exit 1
}

"$racine/installateur/construire.sh" "$exe" "$version" "$tmp/sortie"
installateur=$tmp/sortie/RiotDroid-Installateur.exe

w wineboot -i >/dev/null 2>&1
attendre_wine

dossier_windows() {
    local chemin
    chemin=$(w cmd /c "echo %$1%" 2>/dev/null | tr -d '\r')
    w winepath -u "$chemin" 2>/dev/null | tr -d '\r'
}
local_appdata=$(dossier_windows LOCALAPPDATA)
appdata=$(dossier_windows APPDATA)
[[ $local_appdata == "$prefixe"/* && $appdata == "$prefixe"/* ]] \
    || echec "dossiers Windows hors du préfixe jetable : $local_appdata, $appdata"
programme=$local_appdata/Programs/RiotDroid
cle='HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\RiotDroid'

# Code de sortie de la commande Wine, sans arrêter le script.
code_de() {
    local code=0
    w "$@" >/dev/null 2>&1 || code=$?
    attendre_wine
    echo "$code"
}

valeur() {
    w reg query "$cle" /v "$1" 2>/dev/null | tr -d '\r' \
        | sed -n "s/^ *$1 *REG_[A-Z_]* *//p"
}

# Empreinte de tous les fichiers des deux dossiers de données.
donnees() {
    find "$local_appdata/RiotDroid" "$appdata/RiotDroid" -type f -print0 \
        | sort -z | xargs -0 sha256sum
}

echo "Essai 1 : installation silencieuse"
code=$(code_de "$installateur" /S)
[ "$code" = 0 ] || echec "l'installation rend le code $code"
for fichier in riotdroid.exe Desinstaller.exe LICENSE.txt LICENCES-TIERCES.txt; do
    [ -f "$programme/$fichier" ] || echec "$fichier manque"
done
cmp -s "$exe" "$programme/riotdroid.exe" || echec "riotdroid.exe installé différent de l'original"
for dossier in "$local_appdata/RiotDroid" "$appdata/RiotDroid"; do
    [ ! -e "$dossier" ] || echec "la première installation a créé $dossier"
done
affichee=$(valeur DisplayVersion)
[ "$affichee" = "$version" ] || echec "DisplayVersion = « $affichee » au lieu de $version"
for nom in DisplayName Publisher DisplayIcon InstallLocation UninstallString \
    QuietUninstallString EstimatedSize NoModify NoRepair; do
    [ -n "$(valeur $nom)" ] || echec "valeur $nom absente de la clé de désinstallation"
done

echo "Essai 2 : réinstallation par-dessus, les données ne changent pas"
mkdir -p "$local_appdata/RiotDroid/sdk" "$appdata/RiotDroid"
printf '[[compte]]\nnom = "Essai"\nutilisateur = 10\n' > "$appdata/RiotDroid/comptes.toml"
printf 'camera = false\n' > "$appdata/RiotDroid/config.toml"
echo 'témoin' > "$local_appdata/RiotDroid/sdk/temoin.txt"
avant=$(donnees)
# Un octet en plus : l'exe marche toujours, et on voit s'il est remplacé.
printf 'x' >> "$programme/riotdroid.exe"
code=$(code_de "$installateur" /S)
[ "$code" = 0 ] || echec "la réinstallation rend le code $code"
cmp -s "$exe" "$programme/riotdroid.exe" || echec "riotdroid.exe n'a pas été remplacé"
[ "$(donnees)" = "$avant" ] || echec "la réinstallation a changé les données"

echo "Essai 3 : RiotDroid ouvert, rien n'est touché"
printf 'x' >> "$programme/riotdroid.exe"
empreinte=$(sha256sum < "$programme/riotdroid.exe")
# « compte supprimer » attend qu'on tape le nom : l'exe reste ouvert, sans réseau.
mkfifo "$tmp/entree"
exec 9<>"$tmp/entree"
"${propre[@]}" "$wine_bin" "$programme/riotdroid.exe" compte supprimer Essai \
    <"$tmp/entree" >"$tmp/ouvert.log" 2>&1 9>&- &
ouvert=$!
for _ in $(seq 100); do
    [ -s "$tmp/ouvert.log" ] && break
    sleep 0.2
done
[ -s "$tmp/ouvert.log" ] || echec "RiotDroid ne s'est pas ouvert"
# Pas de attendre_wine ici : RiotDroid tourne encore.
code=0
w "$installateur" /S >/dev/null 2>&1 || code=$?
[ "$code" = 2 ] || echec "installation avec RiotDroid ouvert : code $code au lieu de 2"
code=0
w "$programme/Desinstaller.exe" /S "_?=$(w winepath -w "$programme" | tr -d '\r')" \
    >/dev/null 2>&1 || code=$?
[ "$code" = 2 ] || echec "désinstallation avec RiotDroid ouvert : code $code au lieu de 2"
kill -0 "$ouvert" 2>/dev/null || echec "RiotDroid s'est fermé pendant l'essai"
[ "$(sha256sum < "$programme/riotdroid.exe")" = "$empreinte" ] || echec "riotdroid.exe a changé"
[ -f "$programme/Desinstaller.exe" ] || echec "Desinstaller.exe a disparu"
[ "$(valeur DisplayVersion)" = "$version" ] || echec "la clé de désinstallation a changé"
echo >&9
wait "$ouvert" || true
ouvert=
exec 9>&-
attendre_wine
[ "$(donnees)" = "$avant" ] || echec "les données ont changé"

echo "Essai 4 : désinstallation silencieuse"
for fichier in riotdroid.ancien.exe riotdroid.nouveau.exe riotdroid.nouveau.exe.part; do
    cp "$exe" "$programme/$fichier"
done
# Un fichier qui n'est pas à RiotDroid : la désinstallation doit le laisser.
echo 'à garder' > "$programme/autre.txt"
code=$(code_de "$programme/Desinstaller.exe" /S)
[ "$code" = 0 ] || echec "la désinstallation rend le code $code"
for fichier in riotdroid.exe riotdroid.ancien.exe riotdroid.nouveau.exe riotdroid.nouveau.exe.part Desinstaller.exe \
    LICENSE.txt LICENCES-TIERCES.txt; do
    [ ! -e "$programme/$fichier" ] || echec "$fichier est resté"
done
[ -f "$programme/autre.txt" ] || echec "un fichier étranger a été effacé"
w reg query "$cle" >/dev/null 2>&1 && echec "la clé de désinstallation est restée"
[ "$(donnees)" = "$avant" ] || echec "la désinstallation a touché les données"

# Sans fichier étranger, le dossier du programme part aussi.
rm "$programme/autre.txt"
code=$(code_de "$installateur" /S)
[ "$code" = 0 ] || echec "la nouvelle installation rend le code $code"
code=$(code_de "$programme/Desinstaller.exe" /S)
[ "$code" = 0 ] || echec "la seconde désinstallation rend le code $code"
[ ! -e "$programme" ] || echec "le dossier du programme est resté"
[ "$(donnees)" = "$avant" ] || echec "les données ont changé"

echo "Essai 5 : copie impossible, l'installation échoue"
# Un fichier à la place du dossier du programme : rien ne peut y être posé.
echo 'bloque' > "$programme"
code=$(code_de "$installateur" /S)
[ "$code" != 0 ] || echec "l'installation rend 0 alors que la copie a échoué"
w reg query "$cle" >/dev/null 2>&1 && echec "la clé de désinstallation a été écrite"
[ "$(donnees)" = "$avant" ] || echec "les données ont changé"

# Un seul fichier impossible à écrire suffit.
rm "$programme"
mkdir -p "$programme/LICENSE.txt"
code=$(code_de "$installateur" /S)
[ "$code" != 0 ] || echec "l'installation rend 0 alors qu'un fichier n'a pas été copié"
w reg query "$cle" >/dev/null 2>&1 && echec "la clé de désinstallation a été écrite"

echo "Les 5 essais passent."
