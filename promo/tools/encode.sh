#!/bin/bash
# tools/encode.sh FRAMES_DIR OUT.mp4 [crf]
set -e; cd "$(dirname "$0")/.."
ffmpeg -v error -y -framerate 60 -i "$1/f%04d.jpg" -i audio/mix.wav -vf "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p" -c:v libx264 -preset "${PRESET:-slow}" -crf "${3:-17}" \
  -colorspace bt709 -color_primaries bt709 -color_trc bt709 -c:a aac -b:a 256k -t 14 -movflags +faststart "$2"
