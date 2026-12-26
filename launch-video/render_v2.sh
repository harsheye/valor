#!/bin/sh
set -eu
cd "$(dirname "$0")"
node_modules/.bin/tsc --noEmit
mkdir -p out
node_modules/.bin/remotion render src/FilmV2.tsx ValorDemoV2 out/film-v2-master.mp4 \
  --concurrency=8 --codec=h264 --crf=15 --jpeg-quality=96 --audio-bitrate=256k --pixel-format=yuv420p --overwrite
ffmpeg -loglevel error -y -i out/film-v2-master.mp4 -i public/board45/score_v2.wav \
  -map 0:v -map 1:a -c:v copy -c:a aac -b:a 256k -t 45 -movflags +faststart out/Valor-Demo-V2.mp4
ls -lh out/Valor-Demo-V2.mp4
