#!/bin/bash
# tools/sheet.sh OUT.jpg COLS SIZE SUB t1,t2,...   quick contact sheet
set -e; d=$(mktemp -d); node "$(dirname "$0")/render.mjs" --size "$3" --sub "$4" --times "$5" --dir "$d" --jobs 3
n=$(ls "$d" | wc -l); i=0; for f in $(echo "$5" | tr , ' '); do cp "$d/t$(printf %.3f "$f").jpg" "$d/s$(printf %03d $i).jpg"; i=$((i+1)); done
ffmpeg -v error -y -framerate 1 -i "$d/s%03d.jpg" -vf "tile=$2x$(( (n + $2 - 1) / $2 )):padding=6:color=gray" -frames:v 1 -q:v 2 "$1"; rm -rf "$d"
