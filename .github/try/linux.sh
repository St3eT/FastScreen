#!/bin/bash
# Uses the program like a person would, on a virtual screen.
exe=$PWD/target/debug/FastScreen
out=$PWD/pictures
export XDG_CONFIG_HOME=/tmp/config XDG_STATE_HOME=/tmp/state
mkdir -p $XDG_CONFIG_HOME/fastscreen
printf 'first_run_done = true\nhotkey_key = 83\nhotkey_modifiers = 6\n' > $XDG_CONFIG_HOME/fastscreen/settings.toml
shot() { import -window root "$out/try-$1.png"; }
say() { echo "::notice title=linux::$*"; }
openbox & sleep 1
ffmpeg -v error -y -f lavfi -i testsrc2=s=1280x800 -frames:v 1 /tmp/back.png && feh --bg-center /tmp/back.png
"$exe" --background & pid=$!
sleep 4
"$exe"                       # the second copy opens the selection
sleep 2
xdotool mousemove 200 150 mousedown 1 mousemove 500 300 mousemove 800 450 mouseup 1
sleep 1; shot selection
xdotool key ctrl+s; sleep 2
xdotool key ctrl+shift+s; sleep 2   # the shortcut
xdotool mousemove 200 150 mousedown 1 mousemove 500 300 mousemove 840 510 mouseup 1
sleep 1; xdotool key r; sleep 4; shot recording
xdotool key ctrl+shift+s; sleep 4   # stops it
shot end
say "alive: $(kill -0 $pid && echo yes || echo no)"
say "files: $(find ~/Pictures/FastScreen ~/Videos/FastScreen -type f -size +1k 2>&1 | tr '\n' ' ')"
say "video: $(ffprobe -v error -show_entries stream=codec_name,width,height,duration -of csv=p=0 ~/Videos/FastScreen/*.mp4 2>&1 | tr '\n' ' ')"
gdb -p $pid -batch -ex "thread apply all bt 12" 2>/dev/null | grep -E "^Thread|^#" | cut -c1-110 | head -60 > /tmp/bt; say "stack: $(tr "\n" "|" < /tmp/bt)"
kill $pid; sleep 2
say "ended: $(kill -0 $pid 2>/dev/null && echo no || echo yes)"
say "log: $(cat $XDG_STATE_HOME/fastscreen/fastscreen.log | tail -20 | tr '\n' '|')"
