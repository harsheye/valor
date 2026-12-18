#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -f "$tmp/pair" "$tmp/valor.png"; rmdir "$tmp"' EXIT
swiftc Sources/ShareClient.swift Tools/main.swift -o "$tmp/pair"
"$tmp/pair" "$1" > "$tmp/valor.png"
open -W -a Preview "$tmp/valor.png"
