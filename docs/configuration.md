# Configuration

Everything here is also editable live in the control panel (`Ctrl+Alt+K`). Back to the [README](../README.md).

## Settings

Everything is editable live in the panel; it's saved to `config.toml` (`snowlearner config path`):

```toml
learning = "en"          # "en", "es" or "pt-BR" built in, or your own decks/<name>.toml
native = "pt-BR"         # your own language: "pt-BR" or "en" (never the one you learn)
commitment = "steady"    # chill | steady | committed | relentless
practice = "auto"        # auto | repeat | recall
exercise = "phrases"     # phrases | questions (asked in the language, spaced like flashcards) | dialogues (several in a row)
dialogue_turns = 3       # questions in a dialogue (exercise = "dialogues"): 3..7; 0 = a random length in that range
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

A phrase may also carry a `respelling` (`"gud mórnin."` for `"Good morning."`): roughly how `say`
sounds, written in the learner's own spelling. Only the [help card](features.md#asking-for-help)
shows it, always with the audio. It belongs to one native language, so a translated deck
(`decks/i18n/`) brings its own or shows none. Every built-in phrase carries one, for every native
that reads it: a translated deck in its overlay, and the generated Lexicaster decks in
`<lang>.lexicaster.tiers.toml` (a `respelling` there, next to `short`, `polished` and `level`). The
deck tests list the built-in phrases still without one (`RESPELLING_GAPS` in `src/learn/deck.rs`):
that list only shrinks, so a new phrase comes with its respelling. Each one follows the convention
of its language pair, which `language-teacher` set and `every_respelling_follows_its_convention`
checks (the characters, one respelled word per word of `say`, and how the stress is marked).

- **English for Portuguese speakers.** One respelled word per word, all lowercase, each keeping the
  `.,?!` of its word in `say`; the accent mark is the stress, at most one a word; a final consonant
  stays bare (`gud`, never `gudi`); `th` stays `th`; `h` is the English *h* and `r` only the English
  *r*; `k`, `sh` and `tch` for those sounds (`c` only in `tch`).
- **Spanish for Portuguese speakers.** The built-in Spanish ones for Portuguese speakers follow
  these rules. Write one respelled word per word of `say`, all lowercase, keeping its `.`, `,`, `?`,
  `!` and `...` and dropping `¿` and `¡`. The only accent marks are `á ê í ô ú`, and they mark the
  stress. A word with two or more vowel letters carries exactly one, on the vowel `say` stresses, and
  on the same vowel as `say`'s written accent when it has one (`kássa`, `estassiôn`, `buêno`). A word
  with one vowel letter carries `ê` or `ô` when that vowel is e or o (`dê`, `kê`, `nô`, `êl`) and no
  accent otherwise (`la`, `mi`, `un`). Spanish e and o are never written `é` or `ó`, and a final
  unstressed e or o is never written `i` or `u` (`nôtche`, `tôdo`). `v` is `b`. The k sound (`c`,
  `qu`, `k`) is `k`. `z` and `c` before e/i are `s` (seseo, the sound of Latin America and the Canary
  Islands). Every s sound between two vowels is written `ss`. `j`, `g` before e/i and the x of México
  are `rr`, and every Spanish `r` and `rr` is a single `r`. `ll` and consonant `y` are `i` (`iô`,
  `káie`). `ñ` is `nh`, `ch` is `tch`, and `x` and `cc` are `ks`. `h` is dropped. A hard g before e/i
  is written `gu` (`seguír`). `l`, `d` and the other final consonants stay bare (`êl`, `ustêd`).
  Nothing is written nasal (no `ã`, `õ`, `m` for `n`).
- **Dutch for Portuguese speakers.** The built-in ones for Portuguese speakers learning Dutch follow
  these rules. Write one respelled word for each word of `say`, all lowercase (names too). Keep say's
  `.,?!` in the same places and drop its apostrophes (`'s` becomes `s`). An acute or circumflex marks
  the stress, at most one a word, and every word of two or more syllables carries one. The exception
  is a word whose stressed vowel is `ü` or `ö`: it carries no mark at all, and the reader stresses the
  `ü` or `ö` (`ütrerrt`). `á é í ó ú` are open vowels and `ê ô` are closed ones; `áa` is the long *aa*
  and only appears stressed. The weak *e* (schwa) is written `a`, and the *n* of a final *-en* is
  dropped: `goedemorgen` is `rrudamór-rra`. No word ends in a bare `e`, because a Brazilian reads that
  as *i*. `rr` is only ever *g* and *ch*, the rasp of *carro* (`rrut`). A *gr* or *schr* merges into
  that rasp, and an *r* right before it takes a hyphen (`mór-rra`). A single `r` is always the soft
  *r* of *caro*, never the rasp. `ü` is *uu* and the *u* that ends a syllable, said as an *i* with
  rounded lips. `ö` is *eu* and the *u* in a closed syllable, said as an *ê* with rounded lips. `öi`
  is *ui*, `éi` is *ij* and *ei*, `áu` is *ou* and *au*, and `u` is *oe*. Dutch *j* is `i`, *w* is
  `v`, and a *v* that starts a word is `f`. A final *d* is `t` and a final *b* is `p`. `g` appears
  only in `ng`, and `j` only for the French *j* sound of loanwords (`barráaja`). `k`, `ss`, `sh`,
  `tch` and `h` work as in the English rules.
- **Brazilian Portuguese for English speakers.** The built-in ones for English speakers learning
  Brazilian Portuguese use the respelling style English readers know from dictionaries and the BBC.
  Each word of `say` gets one respelled word, and `say`'s punctuation goes on the same word. A
  hyphenated word such as `wi-fi` stays one word. Hyphens separate the syllables. A word of two or
  more syllables has exactly one syllable in capitals, the stressed one; a one-syllable word has none
  (`oh-bree-GAH-doo.`, `bohng JEE-ah.`). There are no accent marks, no `q`, `u` or `x`, and `c`
  appears only in `ch`. Every vowel is written as one of `ah`, `eh` (open é and unstressed e), `ay`
  (closed ê, and ei), `ee`, `aw` (open ó), `oh` (closed ô, unstressed o, and ou), `oo`, `ow` (as in
  now: au, and al closing a syllable), `oy` or `igh` (ai); a vowel letter never stands alone. A final
  unstressed `e` is `ee` and a final unstressed `o` is `oo` (`PAW-jee`, `TOO-doo`). An `l` that ends a
  syllable is `w` (`oh-TEHW`, `jees-KOOW-pah`). A nasal at the end of a word is `ng` (`nowng`,
  `bayng`, `seeng`, `oong`); before a consonant it is `n`, or `m` before p and b (`ZHAYN-chee`,
  `TAYM-poo`). `t` and `d` before an *ee* sound are `ch` and `j` (`NOY-chee`, `JEE-ah`), and `j` is
  used for nothing else. The Portuguese `j` and the soft `g` are `zh`; `lh` and `nh` are `ly` and
  `ny`; a hard g before an e sound is `gh`; `ch` and most `x` are `sh`. The written `h` is silent, so
  a respelled `h` is always the strong Portuguese r: a word-initial `r`, `rr`, or an r after n, l or s
  (`KAH-hoo`, `HEE-oo`). A respelled `r` is either the tapped r between vowels or after a consonant,
  or the r that closes a syllable (`KAH-roo`, `TAHR-jee`, `fee-KAHR`). An `s` closing a syllable is
  `s`, as in São Paulo. It is `z` between vowels, before a voiced consonant, and at the end of a word
  when the next word starts with a vowel (`MAY-zah`, `AW-rahz AH-bree`). A stressed last vowel before
  a final s or z takes its glide (`fighs`, `dehys`, `trays`).
- **Spanish for English speakers.** The respellings for English speakers learning Spanish follow
  these rules. Each word of `say` gets one respelled word. Each word keeps the `,` `.` `?` `!` that
  follows it in `say`, and `¿` and `¡` are dropped. Inside a word, hyphens join the Spanish syllables,
  one piece per syllable, and the stressed one, the syllable Spanish spelling stresses, is written in
  capitals (`GRAH-syahs` for *Gracias.*); every other piece is lowercase, and a one-syllable word has
  no capitals (`BWEH-nohs DEE-ahs`, `see`). No accent marks are used. A vowel is always written the
  same way, stressed or not: `ah`, `eh`, `ee`, `oh`, `oo`. Unstressed *i* and *u* before another vowel
  are `y` and `w` (`byehn`, `KWAHN-toh`). *ai* is `eye` (`igh` after a consonant), *ei* is `ay`, *oi*
  is `oy`, *au* is `ow`, and *eu* is two syllables, `eh-oo`. The pronunciation is Latin American: *c*
  and *z* before e/i are `s`, and *ll* and *y* are `y`. A silent *h* is dropped (`OH-lah`), and `h`
  stands only for the sound of *j* and of *g* before e/i (`HOO-goh`). *v* is `b`, *ñ* is `ny`, and
  *qu* and a hard *c* are `k`. A hard *g* before e/i is `gh` (`seh-GHEER`). The trilled *r* is `rr`:
  at the start of a word, for *rr*, and after *l*, *n* or *s*. A single tapped *r* stays `r`. The
  letters *j*, *q*, *v*, *x* and *z* never appear, and *c* appears only in `ch`.
- **Dutch for English speakers.** The built-in ones for English speakers learning Dutch
  (`decks/i18n/nl.en/`, `decks/i18n/nl.basics.en.toml`) follow these rules, the way English
  dictionaries and Wikipedia respell a word. There is one respelled word for each word of `say`, in
  the same order and with the same punctuation. Everything is lowercase, including the first word and
  names. Only `'s` keeps its apostrophe. A word of two or more syllables has a hyphen between every
  syllable, and its stressed syllable is written in capitals (`khoo-duh-MOR-khuh.` for
  `Goedemorgen.`). A one-syllable word has no capitals. No accent marks are used. The sounds are
  written like this: `kh` is the throat rasp of `g` and `ch` (Scottish *loch*); `ü` is `uu` (an *ee*
  said with rounded lips); `ö` is `eu` and short `u`; `öy` is `ui`; `ai` is `ij` and `ei`; `ay` is
  `ee`, but `ee` before an `r` (`keer`, `wanneer`); `oo` is `oe`; `oh` is `oo`; `ah` is short `a` and
  `aa` long `a`; `ow` is `ou` and `au`; `uh` is the weak `e`. Dutch `w` is written `v`, a `v` that
  starts a word is written `f`, `j` is `y`, and `-tje` is `chuh`. A final `d` or `b` becomes `t` or
  `p`, and a final `-en` is `uh`. A consonant Dutch writes double appears on both sides of the hyphen
  (`LEK-kuhr`). The letters `j`, `q`, `x` and `th` never appear. `c` appears only in `ch` (as in
  *church*), `g` only in `ng`, `w` only after a vowel, and plain `u` only in `uh`. A syllable never
  ends in a lone `a`, `e`, `i`, `o` or `u`, and a word that ends in a vowel sound plus `s` writes `ss`
  (`iss`, `kaass`).

The built-in decks combine hand-written phrases, the first words and expressions
(`decks/<lang>.basics.toml`) and the Lexicaster curriculum
(`node scripts/port-lexicaster.mjs ../learn-lang-game` regenerates `decks/*.lexicaster.toml`).
