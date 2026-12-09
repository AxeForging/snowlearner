# snowlearner

A pixel-art frost mage lives on your desktop and slowly freezes your screen — right over
whatever you're working on. Snow piles up, then frost creeps in from the edges. The only way to
win your screen back: **speak the language you're learning.** Every answer you get right
melts some of it; ignore him and it only gets worse.

![overlay mode: the frost mage over a code editor, a lesson, the fire mage melts the ice](docs/img/overlay.webp)

```sh
curl -fsSL https://raw.githubusercontent.com/AxeForging/snowlearner/main/install.sh | sh
```

That's it: it installs, downloads the offline speech model and registers the shortcuts.
Then open **Snowlearner** from your app menu (or run `snowlearner`). More in [Install](#install).

- 🧙 The **frost mage** patrols the bottom of the screen throwing ice, calls **icicle rain**,
  and summons **snowmen** and **penguins** that burst frost onto the screen edges; once the snow
  is deep, an **ice owl** flies over dropping snowballs. He asks the questions — and taunts you.
- 🔥 Start a lesson and your **fire mage** teleports in. Answer out loud; get it right and a
  fireball melts part of the ice — or, now and then, the same spell comes as a **fire pillar**
  rising under the frost mage, a **phoenix** diving on him, a **flame wave** running along
  the snow or a **meteor rain** falling from the sky around him, drawn at random, each melting exactly what the fireball would. Every phrase comes **short, complete and polished**: the fuller
  your answer, the bigger the spell and the more it melts. About one right answer in four the
  fireball **bursts into fire people** where it lands instead (3, 4 or 6, by how full your
  answer was), flung all over the screen: each thaws its own patch, melting together the same
  snow the fireball would have, a little at a time — you
  only find out when it lands. Three in a row call the **sun**,
  six a **comet** that lands on the frost mage and leaves little **fire people** dashing to
  the snow, arms flailing, melting it as they run. Turn on *Ouvir minha resposta* (Hear my
  answer) in the panel's **ÁUDIO** tab and you first hear your own answer played back; the
  spell lands right after it, with an impact sound you can turn off there too (*Efeitos
  sonoros*, Sound effects). The warrior's finishing strike or arrow is heard with it; in a
  lesson the slides and his falls are heard too, quieter, and while you work the scene
  stays silent.
- ⚔️ A **warrior** tries to survive, his **bow, quiver and sword on his back**: builds *fogueiras*,
  draws his sword over his shoulder to fight frost slimes and bats (every swing sweeps down from
  overhead behind a burning trail of the cut) and puts it back after, meets each monster still
  coming with one arrow from his **bow** (off his back, an arrow from the quiver, aimed at it), takes a shot at the ice owl as it flies over, in a
  lesson too, when no monster is his to fight (it only startles it: the snowballs keep coming); a right answer lets him finish the
  monster he is fighting or shoot down one out of reach. He gives you tips (false friends,
  pronunciation traps), skis down steep snow piles and coasts up the next one as far as his speed carries him — and freezes
  solid if you ignore him. What the characters say on their own (tips, taunts, friends' shouts)
  waits until you leave mouse and keyboard alone: half a minute for a one-line bubble, five
  minutes for a longer one, and it goes as soon as you're back. Replies to you always show
  (Windows, GNOME, X11 and macOS; `snowlearner doctor` shows which one as `away`).
- 🌎 Speak **Portuguese or English**: pick *My language* in the panel and everything — texts,
  meanings, situations, the voice reading them — follows. Portuguese speakers learn English or
  Spanish; English speakers learn Spanish or Brazilian Portuguese.
- 🪜 You start from **zero**: first single words (*hello, water, thanks*), then short
  expressions (*good morning, the check please*), and only then full phrases — pre-A1 (no
  English at all) to B2. A few new items at a time; learning one opens the next, and it tells you so.
  The panel's level list says how much each level holds for the topics you ticked: pre-A1 its own
  phrases and questions, every level above what it adds (*up to A1 +54 +25*).
- 🗣️ Everything is a **real situation** (meetings, travel, restaurant, doctor, phone, security
  at work, small talk…; in English, phone calls and security at work start at pre-A1 too, with
  *Say that again?* and *Password reset.*), and you tick the topics you want in the panel (Enter on any option lists them all,
  with how many phrases and how many questions each topic has at your level; the count of the exercise you practice is lit,
  and a topic with none for it is dimmed): new items you hear and repeat, known ones you say **from memory**. Missed ones come
  back until you get them. Answers are checked by **how they sound** (Spanish *poyo* is *pollo*,
  accents never matter), and a slip of a letter or two doesn't count against you; a longer
  answer counts only when the word the lesson teaches is in it.
- ❓ **Questions** (`exercise = "questions"`): someone asks you in the language ("Anything to
  drink?") and you answer aloud. Each question sits in a box: a clean answer moves it up and it
  comes back days later, a miss moves it down and it comes back first, like flashcards. With
  nothing due, extra practice goes round every question you have met, the oldest first. Up to 5
  new questions a day, and only while fewer than 4 are still being learned: a question met today
  stays in learning until tomorrow, so on a busy day the rest is review. The first question of a
  session says how many are due and how many new ones can still come today. The
  question and the answer to say each start their own line. At pre-A1 every question screen
  also shows its situation in Portuguese, labels the two lines "Pergunta:" and "Diga:", and
  shows a single answer (the shorter and politer forms still count when you say them). Questions
  and answers grow with the level: at pre-A1 a question has at most 5 words and its answer
  at most 3; by B1, 10 and 12. Once
  your level's questions are reinforced, the game offers the next level; you decide in the panel.
  English has questions for the restaurant, shopping, travel, first contact and **job
  interviews** (26 at pre-A1, 28 with your name, 25 at A1, 24 at A2, 11 at B1, from "Remote
  or in the office?" to "How do you deploy to production?"), and for **work** (8 at pre-A1,
  "Is the report done?"; 3 at A1, "When will it be ready?") and **tech** (9 at pre-A1, "Is the
  bug fixed?"; 7 at A1, "Is it deployed yet?" → "Not yet, in ten minutes."), plus one for security and one
  for the phone; Spanish and Portuguese, for the restaurant. Work items where you speak
  first ("Wi-Fi password?", "Phishing.") stay phrases. Each
  situation climbs a family of rungs, one per level, and once a rung is reinforced its next one
  opens first. When a question is reworded, what you already answered keeps counting.
- 👋 **Your name**: on the first start the panel asks your first name (Esc skips it; the
  *Nome* row changes or clears it later). The interviewer then calls you by it and asks you to
  say it ("I'm Diego."). The name itself is never graded, so a misheard name never fails an
  answer. Without a name, the questions that need one are left out; changing it later starts
  those questions over.
- 📈 **Progress** (`Ctrl+Alt+P`): what you already know, what you're learning now and what
  comes next, per stage and per topic; in the question exercise, each topic's conquered and
  in-review questions. Your **streak** (days in a row with a right answer) shows there and in
  the corner of the screen.
- 🎙️ It listens like a patient teacher: thinking time before you start, room to hesitate
  mid-sentence, a live mic meter, and your hotkey to say "done".
- 🔊 Voices: your OS's own, or **Kokoro** / any OpenAI-compatible TTS server, or any command
  (Piper…). Pick mics, speakers and voices — and test them — in the panel.
- 🌀 A **magic orb** sits in a corner: click to practice, Ctrl+click for the panel, right-click to
  **pause** — everything gets sucked into a black hole until you're back. A click bursts into
  a ring of fire that opens well past it, so you see it beside the cursor; once the glass frosts over, the orb grows a shell of ice that cracks and
  flies off in a ring of shards when you click it, and grows back while the cold lasts (only a show:
  nothing melts).
- ✋ Hold **Ctrl+Alt** (or `snowlearner grab`) and a magic hand lets you pick the mage (grumpy)
  or the warrior (shy) up and drop them in the snow.
- 🖥️ Monitors side by side share **one scene**: the warrior walks from one screen to the next and
  the monsters come over all of them; the mage and the lesson stay on the main one, and a monitor
  above or below gets its own snow.
- 🌙 At the end of the day it shows and **reads back** everything you practiced.

| A lesson (window mode) | Icicle rain, summons, mobs | Deep snow: ice owl, sliding |
|---|---|---|
| ![lesson](docs/img/lesson.webp) | ![fight](docs/img/fight.webp) | ![ice owl](docs/img/snowstorm.webp) |

| Six in a row: the comet and its fire people | A right answer that summons fire people | Pause = black hole |
|---|---|---|
| ![comet](docs/img/comet.webp) | ![summon](docs/img/summon.webp) | ![black hole](docs/img/blackhole.webp) |

| Questions: an interview question, your answer, its box | Progress: stages, streak, conquered questions | The spell's other forms: pillar, phoenix, flame wave, meteor rain |
|---|---|---|
| ![a question](docs/img/question.webp) | ![progress](docs/img/progress.png) | ![spell forms](docs/img/forms.webp) |

No cloud, no LLM required: recognition is whisper.cpp running offline. A Whisper server you run,
or Groq's cloud with your own key, can do it instead (`stt_engine`, below); only then does your
answers' audio leave the machine.
**No GPU needed**: everything is drawn on the CPU and blitted to the window, redrawing only
what changed. About 2–3% of one CPU core and ~30 MB RAM while running (release build; the
speech model adds ~150 MB during a lesson and is freed 2 minutes after).

## Install

**Linux (x86_64) and macOS (Apple Silicon):**

```sh
curl -fsSL https://raw.githubusercontent.com/AxeForging/snowlearner/main/install.sh | sh
curl -fsSL https://raw.githubusercontent.com/AxeForging/snowlearner/main/install.sh | sh -s -- --lang es   # Spanish
curl -fsSL https://raw.githubusercontent.com/AxeForging/snowlearner/main/install.sh | sh -s -- --native en --lang pt-BR   # English speaker, Portuguese
```

**Windows (PowerShell):**

```powershell
irm https://raw.githubusercontent.com/AxeForging/snowlearner/main/install.ps1 | iex
```

The installer downloads the latest [release](https://github.com/AxeForging/snowlearner/releases),
checks its SHA-256, puts `snowlearner` in `~/.local/bin` (Windows: your user programs + PATH +
Start menu) and runs `snowlearner setup`, which is safe to run again any time:

- writes the config (`--lang en|es|pt-BR`, `--native pt-BR|en`), downloads the ~142 MB offline speech model (`--no-model` skips it),
- registers the shortcuts on GNOME, adds Snowlearner to the app menu (Linux).

Then start it from the app menu or with `snowlearner`. `snowlearner doctor` tells you what works
on your machine and how to fix the rest; started from the menu, the app logs to `snowlearner.log`
(`snowlearner config path`). Linux needs a voice installed for the app to talk
(`speech-dispatcher` or `espeak-ng`, present on most desktops). No GPU required.

**From source:** `cargo install --git https://github.com/AxeForging/snowlearner`, then `snowlearner setup`.
Build dependencies: Rust ≥ 1.85, CMake and a C/C++ compiler (for whisper.cpp).
Linux also needs ALSA and libclang headers (`dnf install alsa-lib-devel clang-devel` /
`apt install libasound2-dev libclang-dev`) and, at runtime, `speech-dispatcher` or `espeak-ng`.
On Windows set the two variables below before building, or whisper.cpp is compiled without
optimization and recognition takes about five times longer (the released binaries are built with them):

```powershell
$env:CMAKE_C_FLAGS_RELEASE = "-MD -O2 -Ob2 -DNDEBUG"
$env:CMAKE_CXX_FLAGS_RELEASE = "-MD -O2 -Ob2 -DNDEBUG"
```

A build inside the repository also turns on whisper.cpp's faster matrix code (`GGML_LLAMAFILE`,
`.cargo/config.toml`); `cargo install --git` does not read that file, so set `GGML_LLAMAFILE=ON`
yourself before it (`$env:GGML_LLAMAFILE = "ON"` on Windows).

Feature flags: `stt` (default: mic + recognition), `audio` (devices + playback only),
`gpu` (default: only used for see-through windows on native Wayland/macOS),
none (hotkey confirms your answer, CPU-only drawing). `SNOWLEARNER_RENDERER=cpu|gpu` forces one.

## Use

| Action | Hotkey / mouse | Command |
|---|---|---|
| Practice a phrase · "I'm done talking" · next | `Ctrl+Alt+M` · click the orb | `snowlearner say` |
| Control panel (game, audio, keys, progress tabs) | `Ctrl+Alt+K` · Ctrl+click the orb | `snowlearner menu` |
| Your progress: known · learning · next | `Ctrl+Alt+P` | `snowlearner progress` (`--print` in the terminal) |
| Magic hand (15 s) | hold `Ctrl+Alt` · `Ctrl+Alt+G` | `snowlearner grab` |
| Pause (black hole) / resume | right-click the orb · `P` | `snowlearner pause` |
| Today's recap | `Ctrl+Alt+J` · `S` | `snowlearner summary` |
| What you practiced on a day | — | `snowlearner report` (`--answers` one line per answer, `--date YYYY-MM-DD`) |
| Shortcut cheat sheet | hover the orb · hold `Ctrl+Alt` | — |
| Quit | — | `snowlearner quit` |

A hotkey another program already uses (NVIDIA's overlay takes `Ctrl+Alt+M`, for one) does nothing:
the app says so at startup and marks it `(in use)` in the panel's **keys** tab, where each hotkey
can be moved to a free key. The change applies at once, and every on-screen hint follows it.

Window mode extras: `H` help, `1`–`4` commitment, `L` switch language, click characters to poke them.

**Commitment level (*compromisso*)**: `chill | steady | committed | relentless` — how often the
mage attacks, summons and nudges you, and how much each answer melts (12–25%).

### Check your practice

`snowlearner report` lists the phrases of a day with how many you got right. `snowlearner report
--answers` goes answer by answer, in your own language:

```
  04:47:41  Linux or Windows?  · repita · tentativa 1 · ✗ · caixa 1 · revisão · +11 s
  04:47:49  Linux or Windows?  · repita · tentativa 2 · ✓ completa · caixa 1 → 1 · fala em 1.2 s · +8 s
  Extras: 56% das perguntas (14 de 25)
  Certas de primeira: 88% (22 de 25)
  De memória: 62% das respostas (18 de 29)
  Novas hoje: 3 de 5 · em aprendizado: 4 de 4
```

Each line shows:
- the time and the question;
- the mode: heard first, or from memory;
- the try and the result, with the answer tier you said;
- the box before → after, shown on the answer that ends the question;
- why the question came: missed before, due, new, or extra (asked before it was due);
- when you began to speak after the mic opened;
- the time since the previous answer.

The last lines say how the day went:
- the share of extra questions;
- how many you got right on the first try;
- how many answers you gave from memory;
- the new questions met against the 5 a day;
- the questions still being learned against the 4 open at once.

The boxes and the reasons are rebuilt from your history with the app's own rules. Nothing leaves
your machine.

**The trace** goes to `snowlearner.log` on Windows (`snowlearner config path`). On Linux, started
from the app menu, it goes to your user journal (`journalctl --user | grep snowlearner`). Run
from a terminal, it goes nowhere unless you redirect it (`snowlearner run 2> trace.log`).

It records, one timestamped line per step:
- the version, once per run;
- one `challenge:` line per question: why it came (`why=missed|due|new|extra`, or `phrase`),
  its box, the mode, your level, the item's level, the topic, and the lines and labels on screen
  (labels in brackets, the language you learn in quotes);
- what was spoken, when the mic opened, and `mic closed after N s: began at X s` (X is when your
  voice started);
- both recognition passes and what was heard.

## Audio & voices

```sh
snowlearner audio mics            # list microphones (* = configured)
snowlearner audio speakers
snowlearner audio test-mic        # live meter, then shows what the recognizer heard
snowlearner model bench           # how long recognition takes on this machine (no mic needed)
snowlearner voices list --lang pt-BR
snowlearner voices test --lang en --voice af_heart
```

Or open the panel's **ÁUDIO** tab: microphone, *Testar microfone*, voice engine, *Endereço* (TTS
server, e.g. `192.168.0.10:8880`), pt-BR voice, target-language voice, *Testar vozes*, speaker,
*Ouvir minha resposta* (`replay_voice`) and *Efeitos sonoros* (`sound_effects`).
Changes apply live and are saved.

**Voice engines** (`tts_engine`):

| engine | what | config |
|---|---|---|
| `system` | OS voices: spd-say/espeak-ng, macOS `say`, Windows SAPI | — |
| `http` | any OpenAI-compatible server, e.g. [Kokoro-FastAPI](https://github.com/remsky/Kokoro-FastAPI) — natural pt-BR/en/es voices | `tts_url = "http://localhost:8880/v1"`, `tts_model = "kokoro"` |
| `command` | anything else: `{text}` `{lang}` `{voice}` `{out}` placeholders, run without a shell | `tts_command = "piper --model pt_BR.onnx --output_file {out}"` |

New engines implement one trait (`speech::voices::SpeechEngine`: describe / available / voices /
speak) and get device choice, playback, the panel pickers and the CLI for free.

**Recognition** (`stt_engine`): who turns your answer into text.

| engine | what | config |
|---|---|---|
| `local` (default) | whisper.cpp inside the app, offline: nothing leaves the machine | `model = "base"` |
| `openai` | a Whisper server with the OpenAI-compatible API: `POST {stt_url}/audio/transcriptions` | `stt_url = "http://192.168.0.10:9000/v1"`, `stt_model = ""` (server default) |
| `asr` | [Whisper ASR Webservice](https://github.com/ahmetoner/whisper-asr-webservice)'s own API: `POST {stt_url}/asr` | `stt_url = "http://192.168.0.10:9000"` |
| `groq` | [Groq](https://console.groq.com/docs/speech-to-text)'s cloud, `whisper-large-v3-turbo`, free plan available | `stt_key = "gsk_…"` (from console.groq.com/keys) |

With `openai` or `asr`, **each answer's audio is sent to `stt_url`** (plain HTTP on your network
unless the URL is `https`), and to nowhere else. The local model is then neither needed nor
loaded. The panel's *Reconhecimento* and *Servidor* rows set it; typing an address that ends in
`/v1` picks `openai`, any other picks `asr`. `snowlearner doctor` says whether the server answers,
and `snowlearner audio test-mic` tries it. A server that is down, slower than 30 s or answering an
error ends the turn like a failed recognition: you confirm the answer yourself, and the reason
goes to `snowlearner.log`.

With `groq`, **each answer's audio goes to Groq's servers** (`api.groq.com`, over HTTPS), under
Groq's terms. Pick *Groq (nuvem)* in *Reconhecimento*: the *Chave* field opens; paste your key
(Ctrl+V) and press Enter, and the panel says at once whether Groq takes it. The key is saved in
plain text in the config file, like the other settings, and is shown only as `gsk_…1a2b`
on screen, in the log and in `snowlearner doctor`. A refused key or a reached limit (HTTP 429)
is said in your language and the lesson goes on by self-confirmation. Groq's model is fixed;
`stt_model` is only for your own `openai` server. `stt_key` is also sent, as a Bearer token, to an
`openai` server that needs one.

**How listening works:** the mic ignores the first 250 ms (echo of the voice), gives you 6 s to start
(10 s when recalling from memory — `listen_seconds` tunes it), calibrates on the quietest moments,
lets you pause ~1.8 s mid-phrase until you've said roughly what's expected, and caps the turn
relative to when you started. Stock whisper hallucinations ("Thank you for watching", a bare "Thank you") count as silence, never as an answer.
The mic opens as the question's voice falls silent, so you can answer at once, as in a conversation
(people typically reply about 200 ms after a question ends): the silence voice servers such as Kokoro
leave after each line is not played, and the speaker finishes its last few milliseconds while the
mic is already listening. The log's `mic capturing` line says how far the mic's first sound was
from the voice falling silent, and each `voice:` line where a spoken line spent its time.
An answer you began over the end of the question loses its start: if it then misses, it is not
counted, a note asks you to let the question finish, and the mic opens again, once per question.
The log's `mic closed` line marks such an answer.
A choice question ("AWS, Azure or Google Cloud?") wants one option: naming two or more of them
is a missed try, and the screen says to pick one. So is reading the question back, even when the
recognizer garbles one of the options: an "or" in the answer gives it away. Extra words around one option ("I use AWS.") still count.
Numbers whisper writes as digits count as the words you said: "3" for *three*, and "GMT-3" for
*GMT minus three*.
Any microphone works whatever sample format it records in (some laptop mics deliver 32-bit integers).

## Platforms

| | Windows | macOS | Linux X11 | Linux Wayland |
|---|---|---|---|---|
| Default display | transparent overlay | transparent overlay | transparent overlay | window (`--mode overlay` runs through XWayland) |
| Global hotkeys | ✓ | ✓ | ✓ | `snowlearner setup` registers them (GNOME), or bind `snowlearner say/menu/summary/grab/progress` |
| Hold Ctrl+Alt (cheat sheet, hand) | ✓ | ✓ | ✓ | hover the orb / `Ctrl+Alt+G` |
| Voice (system) | SAPI via PowerShell | `say` | `spd-say` / `espeak-ng` | same |
| Recognition | whisper.cpp | whisper.cpp | whisper.cpp | whisper.cpp |

Tested hands-on on Fedora 42 and a second GNOME Wayland machine, and on Windows 11; macOS binaries are built by the
release workflow on every `v*` tag (CI itself runs on Linux: `gh workflow run ci`). A release goes out as soon as
Linux and Windows are built; the macOS archive joins it when its runner frees up, and until then the
installer on a Mac says to try again in a few minutes.

## Configure

Everything is editable live in the panel; it's saved to `config.toml` (`snowlearner config path`):

```toml
learning = "en"          # "en", "es" or "pt-BR" built in, or your own decks/<name>.toml
native = "pt-BR"         # your own language: "pt-BR" or "en" (never the one you learn)
commitment = "steady"    # chill | steady | committed | relentless
practice = "auto"        # auto | repeat | recall
exercise = "phrases"     # phrases | questions (asked in the language, spaced like flashcards)
topics = []              # [] = all, or e.g. ["trabalho", "viagem"] (old `topic = "x"` still works)
max_level = "B2"         # PRE-A1 | A1..C2
daily_goal = 10
listen_seconds = 6.0     # time to start answering (recall gets +4)
mic = ""                 # "" = system default (see `snowlearner audio mics`)
speaker = ""
tts_engine = "system"    # system | http | command
stt_engine = "local"     # local | openai | asr (a Whisper server at stt_url) | groq (see Audio & voices)
stt_key = ""             # API key for groq (or an openai server that needs one)
voice_native = ""        # "" = automatic
voice_learning = ""
mode = "auto"            # auto | window | overlay
pixel_scale = 0          # size of the characters, 1..12 screen pixels per art pixel; 0 = by the screen
answer = "all"           # all | short | complete | polished: which form of each phrase you're asked
summary_time = "21:00"
model = "base"           # tiny | base | small
keep_recordings = false  # true = keep your last 20 answers as WAV (see below)
replay_voice = false     # true = hear your answer played back when you get it right (memory only); panel: ÁUDIO
sound_effects = true     # false = no sound effects (spell hits, strikes, arrows, slides); panel: ÁUDIO
learner_name = ""        # your first name: the interviewer calls you by it ("" = none); panel: JOGO → Nome
```

`keep_recordings` is for diagnosing what the speech model heard. Each answer it transcribes
is saved to `recordings/` in the folder of `snowlearner.log`, exactly as the model got it, and
only the newest 20 are kept. They are your voice: nothing sends them anywhere. Replay one with
`snowlearner model bench --wav <file>`. Set it back to `false` and delete the folder when done.

### Your own phrases

Drop a deck at `<config>/decks/en.toml` (it overrides the built-in one):

```toml
language = "en"
native = "pt-BR"
language_name = "inglês"
title = "Trabalho"

[[tip]]
text = "Falso amigo: 'actually' é 'na verdade'."

[[phrase]]
topic = "trabalho"
level = "B1"
situation = "Você quer marcar uma reunião com o time."
say = "Let's schedule a meeting"
accept = ["Let's set up a meeting"]
meaning = "Vamos marcar uma reunião"
tip = "Schedule: 'skédjul' no americano."
```

The built-in decks combine hand-written phrases, the first words and expressions
(`decks/<lang>.basics.toml`) and the Lexicaster curriculum
(`node scripts/port-lexicaster.mjs ../learn-lang-game` regenerates `decks/*.lexicaster.toml`).

## Develop

```sh
make test               # unit + binary tests
make test-speech        # real speech recognition end-to-end (needs model + espeak-ng)
make lint               # rustfmt --check + clippy -D warnings (all feature sets)
gh workflow run release --ref <branch>  # build the three OS archives as artifacts, without publishing
scripts/render-docs.sh  # re-render the README clips (animated WebP) from the real scene
scripts/evidence.sh owl-lesson /tmp/owl.gif  # a staged scenario as a GIF + what the arrows did (PR evidence)
```

See [`CLAUDE.md`](CLAUDE.md) for layout and conventions and [`docs/specs`](docs/specs) for specs.
