#!/bin/bash
# Puts pictures on the page of the run, as text anyone can read back. One
# message holds 4 kB and a step can have ten of each kind.
levels=(notice warning error); n=0
for f in "$@"; do
  [ -f "$f" ] || { echo "missing $f"; continue; }
  if [ "$(uname)" = Darwin ]; then
    from=$f; [[ $f == *.mp4 ]] && ffprobe -frame /tmp/show.png "$f" && from=/tmp/show.png
    width=$(sips -g pixelWidth "$from" | awk '/pixelWidth/ {print $2}')
    sips -s format jpeg -s formatOptions 30 --resampleWidth $((width < 720 ? width : 720)) "$from" --out /tmp/show.jpg > /dev/null
  else
    ffmpeg -v error -y -i "$f" -frames:v 1 -vf "scale='min(720,iw)':-1" -c:v mjpeg -q:v 14 -f image2 /tmp/show.jpg
  fi || { echo "::notice title=${TAG}mac::picture not converted: $f"; continue; }
  base64 < /tmp/show.jpg | tr -d '\n' | fold -w 3900 > /tmp/show.txt; echo >> /tmp/show.txt
  part=0
  while read -r line; do
    [ -n "$line" ] && echo "::${levels[$((n / 10))]} title=picture $TAG$(basename "$f") $part::$line"
    part=$((part + 1)); n=$((n + 1))
  done < /tmp/show.txt
done
