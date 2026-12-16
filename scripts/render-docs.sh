#!/usr/bin/env bash
# Renders the README clips (animated WebP) from the real scene, no window needed.
#   scripts/render-docs.sh            # every clip
#   scripts/render-docs.sh comet      # only the clips named
# SNOWLEARNER_BIN picks the binary (a release one, on a machine without Rust); else it is built.
# The encoder is pinned (#644): the frames are the same everywhere, but each libwebp packs them
# into other bytes, so the script downloads one static ffmpeg build once (Linux x86_64, needs
# curl and unzip), checks its SHA-256 and caches it. FFMPEG picks another ffmpeg with libwebp
# for a one-off; its clips will not match the committed bytes.
# The overlay clip's backdrop is the committed scripts/docs-backdrop.png (800x450),
# so every machine renders the same bytes; BACKDROP_PNG picks another one.
#   scripts/render-docs.sh backdrop   # re-render that PNG from scripts/docs-backdrop.html
#                                     # (needs Chromium; only when named, never by default)
set -euo pipefail
cd "$(dirname "$0")/.."
bin=${SNOWLEARNER_BIN:-target/release/snowlearner}
[ -x "$bin" ] || cargo build --release --quiet

# ffmpeg n8.0.1-48-g0592be14ff, the build the `static-ffmpeg` Python package installs, pinned
# to a commit of its binaries repository (a Git LFS file: the SHA-256 is the one its pointer names).
ffmpeg_zip=https://github.com/zackees/ffmpeg_bins/raw/df95abcb0ce6efff710dda5ef28a2f6f1dc21493/v8.0/linux.zip
ffmpeg_sha=ca75b05e887c7a97676632f673031875847be83daa9794298fed9cef8cac14ad
ffmpeg=${FFMPEG:-${XDG_CACHE_HOME:-$HOME/.cache}/snowlearner/ffmpeg-n8.0.1/ffmpeg}
if [ ! -x "$ffmpeg" ]; then
  [ -z "${FFMPEG:-}" ] || { echo "FFMPEG=$FFMPEG is not an executable" >&2; exit 1; }
  [ "$(uname -sm)" = "Linux x86_64" ] || { echo "the pinned ffmpeg is Linux x86_64 only; set FFMPEG" >&2; exit 1; }
  part=$(dirname "$ffmpeg")/part   # an interrupted download never leaves a half ffmpeg in place
  rm -rf "$part" && mkdir -p "$part"
  echo "downloading the pinned ffmpeg (142 MB, once) into $(dirname "$ffmpeg")"
  curl -fsSL -o "$part/linux.zip" "$ffmpeg_zip"
  echo "$ffmpeg_sha  $part/linux.zip" | sha256sum -c --quiet -
  unzip -q -j "$part/linux.zip" linux/ffmpeg -d "$part"
  mv "$part/ffmpeg" "$ffmpeg" && rm -rf "$part"
fi
[[ $("$ffmpeg" -hide_banner -encoders 2>/dev/null) == *libwebp_anim* ]] || { echo "$ffmpeg has no libwebp" >&2; exit 1; }
only=("$@")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export SNOWLEARNER_HOME="$tmp/home"   # never touch the user's config/history

wanted() { # name: on the command line, or nothing named
  [ ${#only[@]} -eq 0 ] && return 0
  local n
  for n in "${only[@]}"; do [ "$n" = "$1" ] && return 0; done
  return 1
}

# Frames "$1"-*.png → docs/img/$2.webp. Pixel art: no smoothing, lossless, loop
# forever. 15 fps = 7/100 s per frame.
animate() { # frames-prefix name
  "$ffmpeg" -loglevel error -y -framerate 100/7 -pattern_type glob -i "$1-*.png" \
    -c:v libwebp_anim -lossless 1 -compression_level 6 -loop 0 "docs/img/$2.webp"
  echo "docs/img/$2.webp ($(du -h "docs/img/$2.webp" | cut -f1))"
}

clip() { # name scenario seconds-before frames level [seed, 11 by default]
  wanted "$1" || return 0
  "$bin" --level "$5" snapshot "$tmp/$1.png" --scenario "$2" --seconds "$3" --frames "$4" --fps 15 --scale 2 --seed "${6:-11}" >/dev/null
  animate "$tmp/$1" "$1"
}

# The overlay as people really use it: transparent frames composited over a
# neutral work screen (a local fake editor page). The page is rendered once to a
# committed PNG: Chromium draws its fonts differently on each machine (#616).
backdrop=scripts/docs-backdrop.png
if [[ " ${only[*]} " == *" backdrop "* ]]; then
  # A throwaway Chromium profile: nothing from this machine ends up in the image.
  chrome=$(command -v chromium-browser || command -v chromium || command -v google-chrome) || { echo "backdrop needs Chromium" >&2; exit 1; }
  "$chrome" --headless=new --disable-gpu --no-first-run --user-data-dir="$tmp/chrome" --hide-scrollbars \
    --window-size=800,450 --screenshot="$tmp/backdrop.png" "file://$PWD/scripts/docs-backdrop.html" 2>/dev/null || true
  [ -s "$tmp/backdrop.png" ] || { echo "Chromium wrote no backdrop (in a container it may need --no-sandbox)" >&2; exit 1; }
  mv "$tmp/backdrop.png" "$backdrop"
  echo "$backdrop ($(du -h "$backdrop" | cut -f1))"
fi
overlay_clip() { # name scenario seconds-before frames level
  wanted "$1" || return 0
  cp "${BACKDROP_PNG:-$backdrop}" "$tmp/backdrop.png"
  "$bin" --level "$5" snapshot "$tmp/$1.png" --overlay --scenario "$2" --seconds "$3" --frames "$4" --fps 15 \
    --width 400 --height 225 --scale 2 --seed 11 >/dev/null
  for f in "$tmp/$1"-*.png; do
    "$ffmpeg" -loglevel error -y -i "$tmp/backdrop.png" -i "$f" -filter_complex overlay "$f.tmp.png" && mv "$f.tmp.png" "$f"
  done
  animate "$tmp/$1" "$1"
}

overlay_clip overlay lesson 240 75 committed
clip lesson lesson 120 75 committed
clip fight fight 39 135 steady
clip duel duel 0 330 steady
clip truce truce 0 60 steady
clip snowstorm snowstorm 30 90 relentless
clip comet comet 30 75 steady
clip summon summon 30 75 steady
clip forms forms 30 135 steady
clip blackhole blackhole 150 80 relentless
clip question question 120 75 committed
clip assist assist 120 135 committed
clip flashcard flashcard 60 142 steady
clip newlessons new-lessons 30 78 steady

# "Minhas lições" open in the panel, one still at its own size (#623).
if wanted mylessons; then
  "$bin" snapshot docs/img/mylessons.png --scenario my-lessons --scale 2 >/dev/null
  echo "docs/img/mylessons.png ($(du -h docs/img/mylessons.png | cut -f1))"
fi

# The PROGRESSO tab is one still at the panel's own size (#271).
if wanted progress; then
  "$bin" snapshot docs/img/progress.png --scenario progress --scale 2 >/dev/null
  echo "docs/img/progress.png ($(du -h docs/img/progress.png | cut -f1))"
fi
