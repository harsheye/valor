#!/bin/bash
# Run from the Valor Rust workspace with libmpv, ffmpeg and cached Cargo dependencies.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d "${TMPDIR:-/tmp}/valor-seeks.XXXXXXXX")"
echo "Results in $work"
export VALOR_ADAPTIVE_RANGES=1 CARGO_INCREMENTAL=0
export LIBRARY_PATH="/opt/homebrew/lib:/opt/homebrew/opt/mpv/lib:${LIBRARY_PATH:-}"
fixture() {
  ffmpeg -nostdin -loglevel error -f lavfi -i "testsrc2=size=$2:rate=24" -t "$3" \
    -c:v libx264 -preset ultrafast -threads 2 -g 24 -b:v "$4" -minrate "$4" -maxrate "$4" \
    -bufsize "$4" -x264-params nal-hrd=cbr -movflags +faststart "$1/check.mp4"
  shasum -a 256 "$1/check.mp4" > "$1/sha"
}
python3 "$here/build.py" "$work" 12
fixture "$work" 640x360 680 12M
python3 "$here/run.py" "$work" 12 14 5 > "$work/long" &
soaks=$!
python3 "$here/run.py" "$work" 12 4 1234 > "$work/short"
wait "$soaks"
python3 "$here/report.py" "$work"
rm "$work/check.mp4"
python3 "$here/build.py" "$work/high" 32
fixture "$work/high" 960x540 100 32M
python3 "$here/run.py" "$work/high" 32 7 12345 > "$work/high/short"
python3 "$here/report.py" "$work"
rm "$work/high/check.mp4"
