#!/bin/sh
set -eu
cd "$(dirname "$0")"
node_modules/.bin/tsc --noEmit
mkdir -p out
node_modules/.bin/remotion render src/Film45.tsx ValorFilm45 out/film-master.mp4 --concurrency=5 --codec=h264 --crf=15 --jpeg-quality=98 --audio-bitrate=256k --pixel-format=yuv420p --overwrite
ffmpeg -loglevel error -y -i out/film-master.mp4 -i public/board45/score.wav -map 0:v -map 1:a -c:v copy -c:a aac -b:a 256k -t 45 -movflags +faststart out/Valor-45.mp4
