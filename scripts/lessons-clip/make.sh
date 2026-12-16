#!/usr/bin/env bash
# make.sh <interview.cast> <card.png> <listen.png> <speak.png>: docs/img/makelessons.webp
#
# The README clip of making your own lessons. Unlike the other clips it is recorded, not rendered
# (a real agent session cannot be replayed): how to record it is in docs/development.md, "The
# clip of making your own lessons". This script only cuts and dresses the recording:
#   - cut.py re-times it by parts; a part played faster says so in its caption ("» 12×");
#   - the three overlay frames (1920x1200 shots of the app over scripts/docs-backdrop.html)
#     follow it: the card of new lessons, then a lesson of the set;
#   - captions sit in a band below the picture, never over it;
#   - Claude Code's header (account, folder) is covered while it shows.
# Needs agg, ffmpeg and ImageMagick 7.
set -euo pipefail
[ $# -eq 4 ] || { echo "usage: $0 <interview.cast> <card.png> <listen.png> <speak.png>" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
out=$(cd "$here/../.." && pwd)/docs/img/makelessons.webp
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

python3 -I "$here/cut.py" "$1" "$work/timed.cast" "$work/captions.json"
agg --font-size 16 --fps-cap 15 --idle-time-limit 30 --last-frame-duration 3 "$work/timed.cast" "$work/term.gif" >/dev/null
for n in 2 3 4; do
  magick "${!n}" -crop 1280x934+640+0 +repage -resize '1076x784!' "$work/ov$n.png"
done

python3 -I - "$work" <<'EOF'
import json, subprocess, sys
work = sys.argv[1]
caps = json.load(open(f"{work}/captions.json"))
end = caps[-1]["to"]
caps += [{"from": end, "to": end + 2.5, "text": "O app mostra as lições novas na hora"},
         {"from": end + 2.5, "to": end + 7.6, "text": "Praticar agora: as lições do seu tema, faladas"}]
font = "/usr/share/fonts/liberation-sans-fonts/LiberationSans-Regular.ttf"
draws = ["drawbox=x=0:y=0:w=1076:h=190:color=0x272a35:t=fill:enable='lt(t,9.25)'"]
for i, c in enumerate(caps):
    text = c["text"].replace("⏩", "»")
    open(f"{work}/cap{i}.txt", "w").write(text)
    color = "#f9e2af" if text.startswith("»") else "#cdd6f4"
    draws.append(f"drawtext=fontfile={font}:textfile={work}/cap{i}.txt:fontsize=26:fontcolor={color}:"
                 f"x=(w-text_w)/2:y=784+16:enable='gte(t,{c['from']})*lt(t,{c['to']})'")
graph = ("[0:v]fps=10,pad=1076:784,setsar=1[t];[1:v]fps=10,setsar=1[a];[2:v]fps=10,setsar=1[b];"
         "[3:v]fps=10,setsar=1[c];[t][a][b][c]concat=n=4:v=1,pad=1076:840:0:0:color=#1e1e2e,"
         + ",".join(draws) + "[v]")
run = lambda *a: subprocess.run(["nice", "-n", "10", *a], check=True)
run("ffmpeg", "-loglevel", "error", "-y", "-i", f"{work}/term.gif",
    "-loop", "1", "-t", "2.5", "-i", f"{work}/ov2.png", "-loop", "1", "-t", "2", "-i", f"{work}/ov3.png",
    "-loop", "1", "-t", "3", "-i", f"{work}/ov4.png", "-filter_complex", graph, "-map", "[v]",
    "-c:v", "libx264", "-crf", "20", "-pix_fmt", "yuv420p", f"{work}/clip.mp4")
# Sped-up parts keep 2 frames a second (they are a blur anyway); a still part is one frame.
fast = "+".join(f"between(t,{c['from']},{c['to']})" for c in caps if c["text"].startswith("⏩"))
run("ffmpeg", "-loglevel", "error", "-y", "-i", f"{work}/clip.mp4", "-vf",
    f"fps=6,select='if(gt({fast},0),not(mod(n,3)),1)',scale=860:-1:flags=lanczos,"
    "mpdecimate=hi=512:lo=256:frac=0.5,split[a][b];[a]palettegen=max_colors=32:stats_mode=diff[p];"
    "[b][p]paletteuse=dither=none:diff_mode=rectangle", "-fps_mode", "vfr", "-loop", "0", f"{work}/clip.gif")
EOF
magick "$work/clip.gif" -coalesce -layers OptimizeFrame -quality 35 -define webp:method=6 "$out"
echo "$out ($(du -h "$out" | cut -f1))"
