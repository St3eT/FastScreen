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
swiftc -o /tmp/pin .github/try/pin.swift 2> /tmp/pin.txt || say "pin: $(grep error: /tmp/pin.txt | tr '\n' '|')"
swiftc -o /tmp/press .github/try/press.swift
log="$HOME/Library/Logs/FastScreen.log"
shown() { grep -c 'selection shown' "$log" 2>/dev/null; }
ready() { ffprobe -v error -show_entries stream=codec_name,width,height,duration -of csv=p=0 ~/Movies/FastScreen/*.mp4 2>&1 | tr '\n' ' '; }
"$exe" --background & pid=$!
sleep 4; shot idle
before=$(shown); limit 10 /tmp/press; sleep 2; after=$(shown)
say "shortcut as from a keyboard: $before -> $after"
keys 'key code 53'; sleep 1
before=$(shown); keys 'keystroke "2" using {command down, shift down}'; sleep 2; after=$(shown)
say "shortcut from System Events: $before -> $after"
keys 'key code 53'; sleep 1
limit 10 "$exe"; sleep 4; shot selection
limit 60 /tmp/drag; sleep 1; shot dragged
keys 'keystroke "s" using command down'; sleep 3
limit 10 "$exe"; sleep 3; limit 60 /tmp/drag; sleep 1
keys 'keystroke "r"'; sleep 4; shot recording
limit 10 /tmp/press; sleep 3
say "after the shortcut: $(ready)"
if ! grep -q 'Video saved' "$log"; then
  # Starting the program again does the same as the shortcut.
  limit 10 "$exe"; sleep 4
  say "after another start: $(ready)"
fi
limit 10 "$exe"; sleep 3; limit 60 /tmp/drag; sleep 1
keys 'keystroke "p"'; sleep 2
moved=$(limit 20 /tmp/pin); shot pinned
closed=$(limit 20 /tmp/pin close); shot closed
say "pin: $moved $closed"
limit 10 "$exe"; sleep 3; limit 60 /tmp/drag; sleep 1
keys 'keystroke "r"'; sleep 7
kill -9 $pid; sleep 1
crashed=$(ls -t ~/Movies/FastScreen/*.mp4 | head -1)
"$exe" --background & pid=$!
sleep 4
say "after a crash: $(ffprobe -v error -show_entries stream=codec_name,width,height,duration -of csv=p=0 "$crashed" 2>&1 | tr '\n' ' ')"
say "alive: $(kill -0 $pid && echo yes || echo no)"
say "files: $(find ~/Pictures/FastScreen ~/Movies/FastScreen -type f -size +1k 2>&1 | tr '\n' ' ')"
stack $pid
kill $pid; sleep 1
say "log: $(limit 5 tail -20 "$log" | tr '\n' '|')"
