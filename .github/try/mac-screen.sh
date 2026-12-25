#!/bin/bash
# Which way of storing a video fails.
. .github/try/mac-lib.sh
( while true; do screencapture -x /tmp/busy.png; sleep 1; done ) & busy=$!
test=$(ls -t target/debug/deps/screen-* | grep -v '\.d$' | head -1)
for f in none 10000000/10000000 600/600 2400/600; do
  good=0; text=
  for i in 1 2 3 4 5 6 7 8; do
    if FRAGMENT=$f limit 20 "$test" recording --ignored --nocapture > /tmp/t.txt 2>&1; then good=$((good + 1)); else text=$(grep -a -A4 -E 'panicked|error' /tmp/t.txt | tr '\n' ' ' | cut -c1-700); fi
  done
  say "fragment $f: $good of 8 good; $text"
done
kill $busy
