#!/usr/bin/env bash
# Construit les quatre fichiers publiés : RiotDroid-Installateur.exe, riotdroid.exe,
# riotdroidw.exe et version.toml.
#
#     installateur/construire.sh <riotdroid.exe> <riotdroidw.exe> <version> <dossier de sortie>
#
# Il faut makensis (NSIS 3.09).
set -euo pipefail

if [ $# -ne 4 ]; then
    echo "Usage : $0 <riotdroid.exe> <riotdroidw.exe> <version> <dossier de sortie>" >&2
    exit 2
fi
version=$3
if ! [[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "Version attendue sous la forme X.Y.Z, pas « $version »." >&2
    exit 2
fi
for exe in "$1" "$2"; do
    if [ ! -f "$exe" ]; then
        echo "Fichier introuvable : $exe" >&2
        exit 2
    fi
done
ici=$(cd -- "$(dirname -- "$0")" && pwd)
mkdir -p -- "$4"
# Chemins complets : makensis se place dans le dossier du script.
sortie=$(cd -- "$4" && pwd)
[ "$1" -ef "$sortie/riotdroid.exe" ] || cp -- "$1" "$sortie/riotdroid.exe"
[ "$2" -ef "$sortie/riotdroidw.exe" ] || cp -- "$2" "$sortie/riotdroidw.exe"

# -WX : un avertissement de makensis arrête la construction.
makensis -WX -V2 -INPUTCHARSET UTF8 \
    "-DVERSION=$version" \
    "-DEXE=$sortie/riotdroid.exe" \
    "-DFENETRE=$sortie/riotdroidw.exe" \
    "-DSORTIE=$sortie" \
    "$ici/riotdroid.nsi"

empreinte() { sha256sum < "$1" | cut -d ' ' -f 1; }
taille() { wc -c < "$1" | tr -d ' '; }
{
    printf 'version = "%s"\n' "$version"
    printf 'sha256 = "%s"\n' "$(empreinte "$sortie/riotdroid.exe")"
    printf 'taille = %s\n' "$(taille "$sortie/riotdroid.exe")"
    printf 'fenetre_sha256 = "%s"\n' "$(empreinte "$sortie/riotdroidw.exe")"
    printf 'fenetre_taille = %s\n' "$(taille "$sortie/riotdroidw.exe")"
} > "$sortie/version.toml"
