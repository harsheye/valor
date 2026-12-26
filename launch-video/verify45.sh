#!/bin/sh
set -eu
cd "$(dirname "$0")"
file=out/Valor-45.mp4
ffprobe -v error -show_entries stream=codec_name,width,height,r_frame_rate,nb_frames,duration,sample_rate,channels -of compact "$file"
ffmpeg -hide_banner -nostats -i "$file" -vf 'scale=480:270,blackdetect=d=0.1:pix_th=0.06,freezedetect=n=-55dB:d=0.8' -af volumedetect -f null - 2>out/verify45.log
grep -E 'freeze_|black_start|max_volume|mean_volume|Error|corrupt' out/verify45.log || true
ffmpeg -loglevel error -i "$file" -vf 'fps=1,scale=292:-2,tile=5x9' -frames:v 1 -y out/overview45.jpg
