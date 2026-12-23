#!/bin/bash
# Opens the selection and records a little. Nobody can click here, so the keys go through System Events.
exe=$PWD/target/debug/FastScreen
out=$PWD/pictures
say() { echo "::notice title=mac::$*"; }
dir="$HOME/Library/Application Support/FastScreen"; mkdir -p "$dir"
echo 'first_run_done = true' > "$dir/settings.toml"
"$exe" --background & pid=$!
sleep 4; screencapture -x "$out/try-idle.png"
"$exe"; sleep 4; screencapture -x "$out/try-selection.png"
swift .github/try/drag.swift; sleep 1; screencapture -x "$out/try-dragged.png"
osascript -e 'tell application "System Events" to keystroke "s" using command down' 2>&1; sleep 3
"$exe"; sleep 3; swift .github/try/drag.swift; sleep 1
osascript -e 'tell application "System Events" to keystroke "r"' 2>&1; sleep 4; screencapture -x "$out/try-recording.png"
osascript -e 'tell application "System Events" to keystroke "2" using {command down, shift down}' 2>&1; sleep 4
say "alive: $(kill -0 $pid && echo yes || echo no)"
say "files: $(find ~/Pictures/FastScreen ~/Movies/FastScreen -type f -size +1k 2>&1 | tr '\n' ' ')"
say "video: $(ffprobe -v error -show_entries stream=codec_name,width,height,duration -of csv=p=0 ~/Movies/FastScreen/*.mp4 2>&1 | tr '\n' ' ')"
kill $pid; sleep 1
say "log: $(tail -20 ~/Library/Logs/FastScreen.log | tr '\n' '|')"
bash .github/try/show.sh $out/try-*.png ~/Pictures/FastScreen/*.png
