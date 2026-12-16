#!/usr/bin/env python3
"""cut.py <in.cast> <out.cast> <captions.json>: re-time the lessons-clip recording by parts.

Each part is (start, end, lasts, caption): from `start` to `end` seconds of the recording, played
in `lasts` seconds. A part played faster says so in its caption ("⏩ 12×"). What is outside every
part is dropped. The parts fit one recording (docs/development.md, "The clip of making your own
lessons"): a new recording needs its own. Captions are written apart, as times in the clip, for a
band below the picture.
"""
import itertools
import json
import sys

# (start, end, how, caption): how = seconds the part lasts in the clip. A part played faster
# than real time gets its speed in the caption, rounded.
SEGMENTS = [
    (6.0, 33.2, 4.0, "Sem tema? Peça lições e deixe ele sugerir"),
    (33.2, 38.0, 4.0, "Três jeitos de começar"),
    (38.0, 60.3, 1.5, "lendo a lista de sessões"),
    (60.3, 66.0, 4.5, "Você escolhe as conversas: só o texto, nunca código"),
    (66.0, 94.5, 1.5, "analisando as conversas"),
    (94.5, 101.0, 6.0, "Temas sugeridos do que você realmente faz"),
    (101.0, 168.5, 2.0, "nível e tipo de lição"),
    (168.5, 173.0, 4.5, "Quantas lições: cada opção diz quanto demora"),
    (173.0, 190.1, 1.0, "planejando"),
    (190.1, 195.0, 4.0, "30 lições = 2 partes de 15"),
    (195.0, 228.5, 1.5, "pesquisando a parte 1"),
    (228.5, 234.5, 5.5, "Você confere cada lição antes de criar"),
    (234.5, 303.4, 1.5, "escrevendo, conferindo e instalando"),
    (303.4, 308.0, 4.0, "15 já instaladas: continuar ou parar"),
    (308.0, 388.4, 1.5, "parte 2"),
    (388.4, 392.0, 3.0, "30 lições prontas"),
]


def label(speed, text):
    return f"⏩ {round(speed)}× · {text}" if speed > 1.5 else text


def main(src, dst, captions_out):
    lines = open(src, encoding="utf-8").read().splitlines()
    header = json.loads(lines[0])
    events = [json.loads(line) for line in lines[1:]]
    times = list(itertools.accumulate(e[0] for e in events))
    out, captions, new_now, carry = [], [], 0.0, 0.0
    # Everything before the first segment still has to reach the terminal (its screen state),
    # in no time at all.
    out += [[0.0, e[1], e[2]] for t, e in zip(times, events) if t < SEGMENTS[0][0]]
    for start, end, lasts, text in SEGMENTS:
        speed = (end - start) / lasts
        seg_start, prev = new_now, start
        for t, e in zip(times, events):
            if start <= t < end:
                # a pause with no output (a segment's tail) is carried into the next event:
                # players skip events that print nothing
                out.append([round(carry + (t - prev) / speed, 4), e[1], e[2]])
                carry, prev = 0.0, t
        carry += (end - prev) / speed
        new_now = seg_start + lasts
        captions.append({"from": round(seg_start, 2), "to": round(new_now, 2), "text": label(speed, text)})
    # the last pause becomes the final frame's duration (agg --last-frame-duration)
    print(f"last frame: {carry:.1f}s")
    with open(dst, "w", encoding="utf-8") as f:
        f.write(json.dumps({k: v for k, v in header.items() if k != "idle_time_limit"}) + "\n")
        for e in out:
            f.write(json.dumps(e, ensure_ascii=False) + "\n")
    json.dump(captions, open(captions_out, "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    print(f"{times[-1]:.0f}s recorded -> {new_now:.1f}s clip, {len(captions)} captions")


if __name__ == "__main__":
    main(*sys.argv[1:4])
