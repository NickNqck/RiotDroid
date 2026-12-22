#!/bin/sh
# Tests des en-têtes portables de la caméra, sous Linux, avec les analyseurs d'adresses et de comportements indéfinis.
set -eu
cd "$(dirname "$0")"
binaire="$(mktemp)"
trap 'rm -f "$binaire"' EXIT
g++ -std=c++17 -Wall -Wextra -Werror -fsanitize=address,undefined -fno-sanitize-recover=all tests.cpp -o "$binaire"
"$binaire"
