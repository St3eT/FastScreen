#!/bin/bash
# Runs the tests of pictures and recordings, and tells where they are stuck if they are.
. .github/try/mac-lib.sh
failed=0
for t in picture_covers_the_monitor recording_has_the_right_size_length_and_sound; do
  cargo test --locked --test screen -- --ignored --nocapture "$t" > /tmp/$t.txt 2>&1 & test=$!
  for _ in $(seq 100); do kill -0 $test 2>/dev/null || break; sleep 1; done
  if kill -0 $test 2>/dev/null; then
    say "$t is stuck"; stack "$(pgrep -f 'deps/screen-' | head -1)"
    pkill -f 'deps/screen-'; failed=1
  fi
  wait $test || failed=1
  say "$t: $(grep -vE 'Compiling|Finished|Running|^$' /tmp/$t.txt | tail -15 | tr '\n' '|')"
done
exit $failed
