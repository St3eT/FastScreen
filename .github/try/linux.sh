#!/bin/bash
# Uses the program like a person would, on a virtual screen.
exe=$PWD/target/debug/FastScreen
out=$PWD/pictures
export XDG_CONFIG_HOME=/tmp/config XDG_STATE_HOME=/tmp/state
mkdir -p $XDG_CONFIG_HOME/fastscreen
printf 'first_run_done = true\nhotkey_key = 83\nhotkey_modifiers = 6\n' > $XDG_CONFIG_HOME/fastscreen/settings.toml
shot() { import -window root "$out/try-$1.png"; }
say() { echo "::notice title=linux::$*"; }
stack() { gdb -p $pid -batch -ex "thread apply all bt 12" 2>/dev/null | grep -E "^Thread|^#" | cut -c1-110 | head -60 | tr "\n" "|"; }
# When something hangs, this tells what and ends it.
trap 'echo "$BASH_COMMAND" > /tmp/at' DEBUG
main=$$
( trap - DEBUG; sleep 170; pid=$(pgrep -o FastScreen); say "too long at: $(cat /tmp/at)"
  say "running: $(ps -eo pid,etimes,stat,args | grep -v '\]$' | tail -25 | cut -c1-120 | tr '\n' '|')"; say "stack: $(stack)"
  say "log: $(tail -20 $XDG_STATE_HOME/fastscreen/fastscreen.log | tr '\n' '|')"
  kill -9 $main; pkill -9 "FastScreen|xdotool|import|xclip|ffmpeg|feh|openbox" ) & guard=$!
openbox & sleep 1
ffmpeg -v error -y -f lavfi -i testsrc2=s=1280x800 -frames:v 1 /tmp/back.png && qrencode -s 5 -o /tmp/code.png https://example.com/fastscreen && convert /tmp/back.png /tmp/code.png -geometry +230+180 -composite /tmp/back.png && feh --bg-center /tmp/back.png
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
select_code() { xdotool key ctrl+shift+s; sleep 2; xdotool mousemove 200 150 mousedown 1 mousemove 300 300 mousemove 500 450 mouseup 1; sleep 2; }
select_code; shot code
xdotool mousemove 345 568 click 1; sleep 1
say "code: $(timeout 5 xclip -selection clipboard -o)"
select_code; xdotool key p; sleep 2; shot pinned
xdotool mousemove 350 400 mousedown 1 mousemove 450 400 mousemove 750 500 mouseup 1; sleep 1
xdotool click --repeat 3 --delay 200 5; sleep 1; shot moved
xdotool click 3; sleep 1; shot closed
# The shortcut twice chooses the same area. Then everything ends as in a crash.
xdotool key ctrl+shift+s; sleep 2; xdotool key ctrl+shift+s; sleep 1; shot again
xdotool key r; sleep 3
crashed=$(ls -t ~/Videos/FastScreen/*.mp4 | head -1)
early=$(stat -c %s "$crashed"); sleep 3
kill -9 $pid $(pgrep gst-launch); sleep 1
say "left by a crash: $early, $(stat -c %s "$crashed") bytes, $(grep -aoE 'ftyp|moov|moof|mvex|mdat' "$crashed" | sort | uniq -c | tr '\n' ' ')"
"$exe" --background & pid=$!
sleep 3
say "after a crash: $(ffprobe -v error -show_entries stream=codec_name,width,height,duration -of csv=p=0 "$crashed" 2>&1 | tr '\n' ' ')"
say "alive: $(kill -0 $pid && echo yes || echo no)"
say "files: $(find ~/Pictures/FastScreen ~/Videos/FastScreen -type f -size +1k 2>&1 | tr '\n' ' ')"
say "video: $(ffprobe -v error -show_entries stream=codec_name,width,height,duration -of csv=p=0 ~/Videos/FastScreen/*.mp4 2>&1 | tr '\n' ' ')"
say "stack: $(stack)"
kill $pid; sleep 2
say "ended: $(kill -0 $pid 2>/dev/null && echo no || echo yes)"
say "log: $(cat $XDG_STATE_HOME/fastscreen/fastscreen.log | tail -20 | tr '\n' '|')"
pkill -P $guard; kill $guard
