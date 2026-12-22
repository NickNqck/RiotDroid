#!/usr/bin/env bash
# Construit les trois fichiers publiés : RiotDroid-Installateur.exe, riotdroid.exe
# et version.toml.
#
#     installateur/construire.sh <riotdroid.exe> <version> <dossier de sortie>
#
# Il faut makensis (NSIS 3.09).
set -euo pipefail

if [ $# -ne 3 ]; then
    echo "Usage : $0 <riotdroid.exe> <version> <dossier de sortie>" >&2
    exit 2
fi
version=$2
if ! [[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "Version attendue sous la forme X.Y.Z, pas « $version »." >&2
    exit 2
fi
if [ ! -f "$1" ]; then
    echo "Fichier introuvable : $1" >&2
    exit 2
fi
ici=$(cd -- "$(dirname -- "$0")" && pwd)
mkdir -p -- "$3"
# Chemins complets : makensis se place dans le dossier du script.
sortie=$(cd -- "$3" && pwd)
[ "$1" -ef "$sortie/riotdroid.exe" ] || cp -- "$1" "$sortie/riotdroid.exe"

# -WX : un avertissement de makensis arrête la construction.
makensis -WX -V2 -INPUTCHARSET UTF8 \
    "-DVERSION=$version" \
    "-DEXE=$sortie/riotdroid.exe" \
    "-DSORTIE=$sortie" \
    "$ici/riotdroid.nsi"

empreinte=$(sha256sum < "$sortie/riotdroid.exe" | cut -d ' ' -f 1)
taille=$(wc -c < "$sortie/riotdroid.exe" | tr -d ' ')
printf 'version = "%s"\nsha256 = "%s"\ntaille = %s\n' \
    "$version" "$empreinte" "$taille" > "$sortie/version.toml"
