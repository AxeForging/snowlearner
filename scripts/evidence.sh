#!/usr/bin/env bash
# Evidence for a scene delivery (#429): a staged scenario of the real scene as
# a GIF, plus the tally the binary prints (what the warrior's arrows did).
#   scripts/evidence.sh owl-lesson /tmp/owl.gif            # 90 frames at 15 fps
#   scripts/evidence.sh owl-lesson /tmp/owl.gif 150 15
# Needs ffmpeg or ImageMagick 7 (`magick`). SNOWLEARNER_BIN picks the binary
# (a release one, on a machine without Rust); else it is built.
set -euo pipefail
[ $# -ge 2 ] || { echo "usage: $0 <scenario> <out.gif> [frames] [fps]" >&2; exit 2; }
scenario=$1
out=$2
frames=${3:-90}
fps=${4:-15}
cd "$(dirname "$0")/.."
bin=${SNOWLEARNER_BIN:-target/release/snowlearner}
[ -x "$bin" ] || cargo build --release --quiet
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export SNOWLEARNER_HOME="$tmp/home" # never touch the user's config/history

"$bin" snapshot "$tmp/f.png" --scenario "$scenario" --frames "$frames" --fps "$fps" \
  --width 320 --height 180 --scale 2 --seconds 0 >"$tmp/log"
if command -v ffmpeg >/dev/null; then
  ffmpeg -loglevel error -y -framerate "$fps" -pattern_type glob -i "$tmp/f-*.png" \
    -vf "split[a][b];[a]palettegen=reserve_transparent=0[p];[b][p]paletteuse=dither=none" -loop 0 "$out"
elif command -v magick >/dev/null; then
  magick -delay $((100 / fps)) -loop 0 "$tmp"/f-*.png "$out"
else
  echo "evidence needs ffmpeg or ImageMagick 7 (magick)" >&2
  exit 1
fi
echo "evidence: $out ($frames frames at $fps fps, scenario $scenario)"
grep '^tally: ' "$tmp/log"
