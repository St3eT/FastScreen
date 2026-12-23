#!/bin/bash
# Opens the selection and records a little. Nobody can click here, so the keys go through System Events.
exe=$PWD/target/debug/FastScreen
out=$PWD/pictures
. .github/try/mac-lib.sh
keys() { limit 15 osascript -e "tell application \"System Events\" to $1" 2>&1 || say "keys not sent: $1"; }
shot() { limit 15 screencapture -x "$out/try-$1.png" || say "no picture $1"; }
dir="$HOME/Library/Application Support/FastScreen"; mkdir -p "$dir"
echo 'first_run_done = true' > "$dir/settings.toml"
swiftc -o /tmp/drag .github/try/drag.swift
"$exe" --background & pid=$!
sleep 4; shot idle
limit 10 "$exe"; sleep 4; shot selection
limit 60 /tmp/drag; sleep 1; shot dragged
keys 'keystroke "s" using command down'; sleep 3
limit 10 "$exe"; sleep 3; limit 60 /tmp/drag; sleep 1
keys 'keystroke "r"'; sleep 4; shot recording
keys 'keystroke "2" using {command down, shift down}'; sleep 4
say "alive: $(kill -0 $pid && echo yes || echo no)"
say "files: $(find ~/Pictures/FastScreen ~/Movies/FastScreen -type f -size +1k 2>&1 | tr '\n' ' ')"
say "video: $(ffprobe -v error -show_entries stream=codec_name,width,height,duration -of csv=p=0 ~/Movies/FastScreen/*.mp4 2>&1 | tr '\n' ' ')"
stack $pid
kill $pid; sleep 1
say "log: $(limit 5 tail -20 ~/Library/Logs/FastScreen.log | tr '\n' '|')"
