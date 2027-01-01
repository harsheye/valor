#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p media
echo 'Rendering Orbit at 2560×1440, 60 fps'
ffmpeg -nostdin -v error -stats_period 10 -progress pipe:1 -f lavfi \
  -i "mandelbrot=size=2560x1440:rate=60:end_pts=1000:maxiter=256" \
  -f lavfi -i anullsrc -f lavfi -i "sine=frequency=220" -i orbit.srt \
  -map 0:v -map 1:a -map 2:a -map 3:s -t 65 -c:v libx264 -preset veryfast -crf 18 \
  -pix_fmt yuv420p -c:a aac -c:s srt -disposition:s:0 default -y "media/Orbit S01E01.mkv" |
  awk -F= '$1=="frame" {print $2 "/3900 frames"; fflush()}'
cd media
for t in 4 14 24 34 44 54; do
  echo "Extracting library art at ${t}s"
  ffmpeg -nostdin -v error -ss "$t" -i "Orbit S01E01.mkv" -frames:v 1 -vf scale=1280:720 -q:v 2 -y "orbit-$t.jpg"
done
zip -0jq Orbit.zip "Orbit S01E01.mkv"
