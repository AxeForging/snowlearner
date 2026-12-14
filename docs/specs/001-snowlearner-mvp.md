# 001 — Snowlearner MVP

Status: approved by user in chat (2026-09-27), iterating.

## Problem
Practicing speaking a new language needs small, frequent nudges. A pixel-art frost
mage lives on the desktop, slowly freezing the screen. Saying phrases in the
language you are learning melts the ice. At the end of the day it recaps what you
practiced, out loud.

## Users
A pt-BR speaker learning English (first) or Spanish. Decks are data, so other
pairs work too.

## Requirements
1. **Mage** — pixel-art mage walks along the bottom of the screen and throws ice
   cubes that shatter and pile up as snow.
2. **Summons** — every so often the mage summons a friend (snowman, penguin) that
   bursts snow (onto the screen edges too, until #488).
3. **Warrior** — a small warrior tries to survive the freeze: wanders, builds
   *fogueiras* (campfires) that melt a hollow in the snow, and has a warmth meter that
   drops as the screen freezes. He gives pt-BR tips (hotkey, hint for the next phrase).
   The lines the characters say on their own (tips, reactions, friends' shouts, idle
   nudges) wait until the learner is away from mouse and keyboard: 30 seconds for a
   one-line bubble, 5 minutes for a longer one, and they go as soon as the learner is back
   (#260, `control/away.rs`: Windows, GNOME, X11, macOS; elsewhere they show as before).
   Replies to the learner (a click, the magic hand, anything during practice) always show.
   At zero warmth he becomes an ice statue until you get a phrase right; every success
   gives him a warm burst.
4. **Commitment level** (*compromisso*) — `chill | steady | committed | relentless`
   scales snow rate, summon interval and how often the mage asks you to practice.
5. **Lessons** — phrases have a pt-BR cue with the target part marked:
   `Para dizer que estou com fome, devo dizer: {{I'm hungry}}`.
   - TTS reads native segments with the native voice, `{{…}}` with the target voice.
   - Captions show the cue; target text highlighted; the segment being spoken lit up.
6. **Speaking** — hotkey (or `snowlearner say`) starts a challenge: cue is spoken,
   mic listens, local STT transcribes in the target language, and the best-matching
   window of what was heard is scored (so mixed pt/en answers still pass).
   Per-word green/red feedback. Success melts snow and frost.
7. **End of day** — at `summary_time` (or hotkey / `snowlearner summary`) a panel lists
   the phrases practiced today and TTS reads them back.
8. **No cloud, no LLM** — OS-native TTS; STT is local whisper.cpp (Linux has no OS
   STT). Without the `stt` feature, phrases are self-confirmed with the hotkey.

## Cross-platform design
| Concern | Windows | macOS | Linux X11 | Linux Wayland |
|---|---|---|---|---|
| Window (default `auto`) | overlay | overlay | overlay | window (forced X11 overlay with `--mode overlay`) |
| Transparency | if surface supports alpha, else window mode | yes | yes (compositor) | via XWayland |
| Global hotkey | `global-hotkey` | `global-hotkey` | `global-hotkey` | bind a system shortcut to `snowlearner say` (IPC) |
| TTS | PowerShell System.Speech (SAPI) | `say` | `spd-say` → `espeak-ng` | same |
| STT | whisper.cpp | whisper.cpp | whisper.cpp | whisper.cpp |

`snowlearner doctor` reports what works on the current machine and how to fix the rest.

## Design
- Render: CPU pixel canvas (virtual resolution = window / pixel scale) uploaded to a
  wgpu texture, nearest-neighbour upscale; alpha mode picked from surface caps.
- Scene is a pure, seeded simulation (`step(dt)` + `draw(canvas)`) — testable headless,
  and `snowlearner snapshot out.png` renders frames without a window.
- Speech runs on a worker thread; results come back as winit user events.
- IPC: localhost TCP (`127.0.0.1:<ipc_port>`), line protocol `challenge|summary|quit`.
  The port is taken before anything else starts. A second start that finds a snowlearner
  there sends it `menu` and exits without touching its log. When anything else holds the port,
  the error names the port and the config file; on Windows it shows in a message box, since the
  console was released. Default `ipc_port` 31821, below the ranges systems take on their own:
  Linux ephemeral ports (32768–60999), WSL mirrored mode (44619–48715 measured in #84) and the
  Windows dynamic range (49152–65535).
- Storage: SQLite (`attempts` table) in the platform data dir; `SNOWLEARNER_HOME`
  overrides all paths (tests, portable installs).

## Test plan
- Unit: matcher (exact, punctuation/case, missing accents, mixed-language window,
  unrelated, empty), cue parser, endpointer, resampler, snow/frost melt & caps,
  commitment levels, phrase picker, deck + config validation, font coverage, store
  aggregation, deterministic scene run.
- Binary (built `snowlearner`): `--help`, `decks`, `config init` (no clobber),
  `summary` empty + seeded DB, `say` with/without a listener, `snapshot` writes a PNG.
- Whisper end-to-end test is `#[ignore]`d unless a model is present.

## Out of scope (v1)
Native macOS/Windows STT backends, CJK fonts, spaced repetition beyond
"least-practiced first", tray icon.
