# Configuration

Everything here is also editable live in the control panel (`Ctrl+Alt+K`). Back to the [README](../README.md).

## Settings

Everything is editable live in the panel; it's saved to `config.toml` (`snowlearner config path`):

```toml
learning = "en"          # "en", "es" or "pt-BR" built in, or your own decks/<name>.toml
native = "pt-BR"         # your own language: "pt-BR" or "en" (never the one you learn)
commitment = "steady"    # chill | steady | committed | relentless
practice = "auto"        # auto | repeat | recall
exercise = "phrases"     # phrases | questions (asked in the language, spaced like flashcards)
topics = []              # [] = all, or e.g. ["trabalho", "viagem"] (old `topic = "x"` still works)
practicing_set = ""      # the lesson set "Practice now" ticked alone; "" = none (the card of new lessons)
topics_before_set = []   # your topics from before it, given back by "Back to my topics"
disabled_sets = []       # ids of your lesson sets turned off in "Minhas lições" (kept, never practiced)
max_level = "B2"         # PRE-A1 | A1..C2
daily_goal = 10
listen_seconds = 6.0     # time to start answering (recall and the help card get +4)
mic = ""                 # "" = system default (see `snowlearner audio mics`)
speaker = ""
tts_engine = "system"    # system | http | command
stt_engine = "local"     # local | openai | asr (a Whisper server at stt_url) | groq (see [Audio & voices](#audio--voices))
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
ambient_device = ""      # output heard by "listen to the computer"; "" = system default
ambient_engine = "local" # local | openai | asr | groq: who hears it (see [below](#listen-to-the-computer))
ambient_url = ""         # address of that openai or asr server
ambient_model = ""       # model asked of an openai server
ambient_key = ""         # API key for groq (or an openai server that needs one)
translate_url = ""       # translation server for heard words with no meaning; "" = none (see [below](#meanings-of-heard-words))
hotkey_flashcard = "Ctrl+Alt+F"  # opens and closes the word card (see [features](features.md#word-cards)); panel: TECLAS
update_check = true      # false = never ask GitHub whether a newer version is out (see [features](features.md#when-a-newer-version-is-out)); config file only
learner_name = ""        # your first name: the interviewer calls you by it ("" = none); panel: JOGO → Nome
```

`keep_recordings` is for diagnosing what the speech model heard. Each answer it transcribes
is saved to `recordings/` in the folder of `snowlearner.log`, exactly as the model got it, and
only the newest 20 are kept. They are your voice: nothing sends them anywhere. Replay one with
`snowlearner model bench --wav <file>`. Set it back to `false` and delete the folder when done.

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
server, e.g. `192.168.0.10:8880`), pt-BR voice, target-language voice, *Testar vozes*, *Voz sai em*
(`speaker`, where the app's voice plays), *Ouvir minha resposta* (`replay_voice`) and *Efeitos sonoros* (`sound_effects`).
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

### Listen to the computer

[What it does](features.md#listen-to-the-computer). Its recognizer is set apart from the lessons'
one: **choosing a server in `stt_engine` never sends it what your computer plays.** To use a server
for it, fill its keys in `config.toml`; only then does the panel's *Quem transcreve* offer it.

| `ambient_engine` | what leaves the machine | config |
|---|---|---|
| `local` (default) | nothing | `model = "base"`, the same file the lessons use |
| `asr` | everything that plays, to your server | `ambient_url = "http://192.168.0.10:9000"` |
| `openai` | everything that plays, to that server | `ambient_url`, `ambient_model`, `ambient_key` |
| `groq` | everything that plays, to Groq | `ambient_key = "gsk_…"` |

- `ambient_device` takes a name exactly as `snowlearner audio speakers` prints it, as `speaker` does. A
  name that matches none means the system default, and the sign says which output is heard.
- **A paid server charges for all of it.** One hour of radio is up to one hour of audio sent. The
  sign counts the minutes transcribed since the app started; silence is not sent.
- OpenAI's own API: `ambient_url = "https://api.openai.com/v1"` and `ambient_model = "gpt-transcribe"`
  (a model name is required there). The request follows OpenAI's published API, but it has not
  been tried with a real key.
- A refused key, a reached limit or a server that is down is said in the sign. That piece of audio
  is lost, not sent again, and the next one is tried.
- `local` uses 2 threads while something is being said: about 5 s of work for each 25 s of speech
  on a Ryzen 7 2700. A computer that can't keep up skips pieces instead of falling behind (the log says so).
- The recognizer is told it hears the language you learn. Speech in another one gives wrong words,
  and so does music.

### Meanings of heard words

`snowlearner ambient --words` shows what each word means, looked up in this order:

1. the common meanings checked by hand (English for Portuguese speakers);
2. the deck you practice;
3. the word list inside the app (the same pair), with the base of a plural or a verb form;
4. your translation server, only if you set one:

```toml
translate_url = "http://localhost:5000"   # a LibreTranslate server; "" (default) = nothing is sent
```

Only the words the first three do not have are sent, as bare words in one request each time you ask for
the list: no sentence, no audio, no count. A server that is down, or takes more than 15 s, leaves them
*(sem significado)* and the list comes all the same. A word the server hands back unchanged also stays
without a meaning. To run one ([LibreTranslate](https://github.com/LibreTranslate/LibreTranslate)):

```sh
docker run -p 127.0.0.1:5000:5000 -e LT_LOAD_ONLY=en,pt,pb libretranslate/libretranslate
```

The [word cards](features.md#word-cards) use steps 1 to 3 only. A word whose meaning comes from your
server is in the list, and makes no card.

The word list is under its own licence, CC BY-SA 4.0: sources and credits in
[`decks/glossary`](../decks/glossary/README.md).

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

## Your own phrases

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

A deck dropped there replaces the built-in one. To **add** lessons instead, keep the built-in deck
and put a lesson set in `<config>/decks/packs/<id>.toml`: its lessons join the deck under their own
topic. The format, and what makes a set refused or a lesson dropped, are in
[spec 008](specs/008-lesson-sets.md); problems are written to the log (`snowlearner.log` on Windows).
`snowlearner pack check | add | list | remove` manage them (see [Your own lessons](features.md#your-own-lessons));
`pack context --json` is what an agent reads to write lessons for you (your languages, level, word caps and
the topics already in use, never a lesson's text). Unfinished interviews of that agent are kept in
`<config>/decks/drafts/` (`<id>.toml` and `<id>.interview.toml`), listed by `pack list` and deleted with
`pack remove <id> --draft`.

A phrase may also carry a `respelling` (`"gud mórnin."` for `"Good morning."`): roughly how
`say` sounds, written in the learner's own spelling. Only
the [help card](features.md#asking-for-help) shows it, always with the audio. It belongs to one
native language, so a translated deck (`decks/i18n/`) brings its own or shows none. The built-in
ones for Portuguese speakers follow these rules: one respelled word per word, all lowercase; the
accent mark is the stress, at most one a word; a final consonant stays bare (`gud`, never
`gudi`); `th` stays `th`; `h` is the English *h* and `r` only the English *r*; `k`, `sh` and
`tch` for those sounds. Leave it out when the tip already spells the sound, or for long phrases.

The built-in decks combine hand-written phrases, the first words and expressions
(`decks/<lang>.basics.toml`) and the Lexicaster curriculum
(`node scripts/port-lexicaster.mjs ../learn-lang-game` regenerates `decks/*.lexicaster.toml`).
