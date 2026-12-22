#!/bin/sh
# Compile la webcam et l'assistant pour Windows x64 avec mingw-w64 (liaison statique), dans bin/.
set -eu
cd "$(dirname "$0")"
mkdir -p bin
CXX=x86_64-w64-mingw32-g++
# Sans date dans les binaires : les mêmes sources donnent les mêmes octets.
OPTIONS="-O2 -std=c++17 -Wall -Wextra -Werror -s -static -static-libgcc -static-libstdc++ -Wl,--no-insert-timestamp"
OPTIONS="$OPTIONS -D_WIN32_WINNT=0x0A00 -DNTDDI_VERSION=0x0A00000C"
$CXX $OPTIONS -shared -o bin/RiotDroidCam.dll webcam.cpp webcam.def \
    -lmfplat -lmfuuid -lole32 -luuid -ladvapi32
$CXX $OPTIONS -o bin/riotdroid-camera.exe assistant.cpp \
    -lmfplat -lmfuuid -lole32 -luuid -ladvapi32 -lshell32 -luser32 -lgdi32
# Empreinte des sources, sans les \r que Git peut ajouter sous Windows ; vérifiée par tests/native_test.rs.
for f in *.cpp *.def *.h; do
    printf '%s  %s\n' "$(tr -d '\r' < "$f" | sha256sum | cut -d ' ' -f 1)" "$f"
done > bin/SOURCES.sha256
echo "OK : native/camera/bin/"
