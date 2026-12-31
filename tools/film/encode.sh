#!/bin/bash
# The rendered clips, made small enough for the program. Colours stay as they are tagged (BT.709).
O=${1:?the folder with the rendered clips}; A=$(cd "$(dirname "$0")/../.." && pwd)/assets/first
for c in wait fall rest hop; do ffmpeg -v error -y -i $O/$c.mp4 -c:v libx264 -preset veryslow -crf 20 -profile:v high -pix_fmt yuv420p -g 60 -bf 2 -x264-params "aq-mode=3" -colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv -an -movflags +faststart $A/$c.mp4 & done; wait
ffmpeg -v error -y -i $A/wait.mp4 -frames:v 1 -vf scale=1400:1000 -q:v 4 $A/wait.jpg; ffmpeg -v error -y -i $A/rest.mp4 -frames:v 1 -vf scale=1400:1000 -q:v 4 $A/rest.jpg
