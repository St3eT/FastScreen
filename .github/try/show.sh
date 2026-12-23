#!/bin/bash
# Puts pictures on the page of the run, as text anyone can read back.
for f in "$@"; do
  [ -f "$f" ] || { echo "::notice title=missing::$f"; continue; }
  ffmpeg -v error -y -i "$f" -frames:v 1 -vf "scale='min(900,iw)':-1" -q:v 6 /tmp/show.jpg
  echo "::notice title=picture $(basename "$f")::$(base64 < /tmp/show.jpg | tr -d '\n')"
done
