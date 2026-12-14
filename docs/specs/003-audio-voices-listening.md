# 003 — Audio devices, voices, pluggable TTS and learner-friendly listening

Status: approved in chat (2026-09-27).

## Problem
- No way to choose/test the microphone or speakers, or to pick/test voices.
- OS voices are robotic; people running local neural TTS (Kokoro, Piper) can't use it.
- Listening is tuned for fluent speakers: 4 s to start, cut after 0.9 s of silence,
  fixed 7 s cap — learners need thinking time and hesitate mid-sentence.

## Listening (endpointer v2)
- **Echo guard**: ignore the first 250 ms after the mic opens (tail of the TTS voice).
- **Thinking time** before you start: repeat 6 s, recall 10 s (countdown shown).
- **DC removal** (2026-09-27): a 30 Hz high-pass runs on the mono mic signal before the
  endpointer and whisper. A laptop mic measured +0.044 DC on one channel (room noise ~0.0013);
  counted as noise, it raised the gate above a normal voice.
- **Calibration** (revised 2026-09-27): the floor is the 20th percentile of the last 6 s
  (guard included) and is frozen once speech starts; onset = 3 loud frames within 5; a
  word-sized burst (≤ 1.5 s) already going when the mic opens counts once the quiet after it
  shows the real floor; a word begun as thinking time ends gets 0.5 s of grace.
- *(original)* **Calibration** from the quietest frames (not the first ones), so starting to talk
  instantly doesn't make it deaf; the noise floor keeps adapting while you're quiet.
- **Adaptive pause**: expected duration ≈ 0.45 s/word + 0.6 s. Until you've spoken
  ~60% of that, a pause may last 1.8 s ("I'm… hungry"); after, 0.8 s ends the turn.
- **Cap counted from speech start**: expected × 2.5 + 2 s (4–20 s).
- **Manual**: the practice hotkey / orb click while listening = "done".
- **Visible**: live level meter + "speaking" indicator in the caption.
- **Whisper junk filter**: transcripts that are only a known hallucination
  ("Thank you for watching", "Legendas pela comunidade Amara.org"…) count as silence, checked
  before scoring: an exact "Thank you" never passes, even for an item that would accept it
  (#324). So no built-in answer is a known hallucination (deck test). Whisper only runs once
  the endpointer heard speech-level sound, so a silent room cannot produce one; a cough or a TV can.
- **Silence** (`Lesson::silence`, #98): nothing heard, or only a known hallucination, is never an
  attempt. The first silence of a question opens the mic again at once ("Hã? Fala de novo!"):
  the learner may just have been slow to start. A second silence in a row shows *NÃO OUVI NADA*
  (`Status::Silent`, not the wrong-answer header) and a footer counting down to closing
  ("… · fecha em 25 s"); the hotkey or the orb asks again, with a fresh second chance. So a
  learner who walked away is asked twice at most, never in a loop (the reason for 9352f02).
  The footer names the hotkey only when it reaches the app here (a global hotkey that registered,
  or the GNOME shortcut); otherwise only the orb. A long footer wraps inside the caption.
  Before #98 the first silence already waited 25 s under "QUASE! TENTE DE NOVO" with no sign of
  what came next, and a learner on Linux read it as frozen.

## Audio devices
- `mic` / `speaker` settings (empty = system default), chosen by name.
- On Linux the devices come from the sound server (PulseAudio, or PipeWire through
  pipewire-pulse) by the names the desktop shows, and from ALSA only when no server
  answers (#205); ALSA alone listed its plugins and missed USB and Bluetooth mics.
  The microphone list leaves out the server's monitors (`<sink>.monitor`, the
  speakers' loopback). `audio mics|speakers` and `doctor` name the system in use.
- A microphone or speaker opens in its own default sample format, whichever of the
  ones cpal names (integer 8 to 64 bits, 24-bit, float 32/64), converted to and from
  f32 by cpal (#256): a laptop mic that records I32 used to fail every listen.
- On PulseAudio the streams ask for fixed buffers, 20 ms per microphone block and
  40 ms per speaker block (#209): the server's default of about 2 s cut the end of
  every line and fed the endpointer 2 s blocks. A speaker stays open for the latency
  its stream reports plus 120 ms after the last sample; a host that refuses a fixed
  buffer gets its default, and the trace says so, as it says how the mic's blocks arrived.
- `snowlearner audio mics|speakers`, `snowlearner audio test-mic` (live meter, then
  shows what the recognizer heard).
- Panel "Áudio" tab: microphone, test mic (meter + transcript), speaker, then two switches
  (#273): *Ouvir minha resposta* (`replay_voice`) and *Efeitos sonoros* (`sound_effects`),
  Sim/Não. Both apply live: replay reaches the running lesson (`set_options`) and the
  speech worker (`Job::Configure`); the effects are read every frame. The panel grew from
  224 to 248 pixel rows so the tab keeps its three result lines above the footer.
- `replay_voice` (off by default, #116; a panel switch since #273): on a right answer the
  learner hears what they just said, and the fireball lands just after it plays (#252):
  the worker reports the kept answer's length with what it heard, the fire mage holds
  the spell (flame lit and pulsing) and casts it so the impact comes 0.25 s after the
  answer ends, and the result stays a second past the impact. Leaving or skipping casts
  a held spell at once. The worker keeps only the
  last answer's spoken part (silence trimmed, at most 3 s) in memory until the next
  listen, and plays it on `speaker` when the lesson sends `Job::ReplayAnswer`. A miss
  plays nothing, and nothing is written to disk for it.
- The replay plays as loud as the lesson voice (#162, `speech/loudness.rs`): each WAV the
  voice engine hands over is measured as ITU-R BS.1770 does (K-weighting, gated 400 ms
  blocks) and kept as the reference; the OS voices, which speak by themselves, use a fixed
  level (Windows SAPI measured at -20.2 LUFS; Linux and macOS use the same value,
  unmeasured). The answer gets one gain to that level, at most +24 dB so a near-silent
  clip stays quiet, then a limiter at -1 dBFS. Only the played copy changes: what the
  recognizer and `keep_recordings` got is untouched.
- Sound effects (`sound_effects`, on by default, #163): when the fire mage's spell hits
  the frost mage the scene queues a `scene::Sound` (by spell tier, or the comet) and the
  app plays it. `speech/effects.rs` synthesizes it in code (a falling thump, a crackle of
  fire, a rumble for the heaviest; spark < fireball < blaze < comet, 0.35 to 1.8 s), at
  the lesson voice's reference level, on its own output stream so it overlaps the replay
  instead of waiting in the speech worker's queue. Nothing is queued while the mic is
  open; a speaker that cannot open a second stream skips the sound and logs it.
  The scene's own sounds (#387) follow two rules. What a right answer earns, the warrior's
  finishing strike (a whoosh) or its arrow (a twang, then a thunk), is heard like the hit.
  The rest, a slide or snowboard run starting (a hiss, once per run) and his fall, is heard
  only while a lesson is open, so nothing sounds while the learner works. His ordinary
  swings are never heard, and neither are his own shots (opening arrows, the owl): he only
  takes them outside a lesson (#385). Each plays under the voice
  (`effects::offset_db`): a rock of the meteor rain before the last −4 dB (#559), strike −6,
  arrow hit −8, twang −10, a fire person landing −10 (#560), slide and fall −12.

## Voices & engines (`tts_engine`)
| engine | how | voices listed from |
|---|---|---|
| `system` (default) | spd-say / espeak-ng / say / SAPI | the engine's own list |
| `http` | OpenAI-compatible `POST {tts_url}/audio/speech` → WAV, played by the app | `GET {tts_url}/audio/voices` (Kokoro-FastAPI) |
| `command` | `tts_command` template (`{text}` `{lang}` `{voice}` `{out}`), run without a shell; if `{out}` is used the app plays the WAV | — |

Kokoro defaults when the voice is empty: pt-BR `pf_dora`, en `af_heart`, es `ef_dora`.
`snowlearner voices list [--lang]`, `snowlearner voices test [--lang] [--voice]`;
panel: engine, native voice, target voice, test voices.

## Recognition on a server (`stt_engine`, #59)
| engine | request | reply |
|---|---|---|
| `local` (default) | whisper.cpp in the app | — |
| `openai` | `POST {stt_url}/audio/transcriptions`, multipart: `file` (WAV), `language`, `response_format=json`, `model` when `stt_model` is set, `prompt` on the hinted pass | `{"text": …}` |
| `asr` | `POST {stt_url}/asr?language=…&output=json[&initial_prompt=…]`, multipart: `audio_file` (WAV) | `{"text": …, "segments": …}` |

Both shapes were read from the reporter's servers' own OpenAPI (Whisper Asr Webservice 1.9.1):
`192.168.15.4:9000` exposes only `/asr`, `192.168.15.6:9000` both. The WAV is the answer as
whisper.cpp would get it (`transcriber::prepare`: 0.3 s lead-in, at least 1.1 s), 16-bit mono 16 kHz.

- **Opt-in.** The default is `local`; with it no request is ever made. Otherwise the answer's audio
  goes to `stt_url` only, and the README says so.
- **Same lesson logic.** `transcriber::Transcriber` holds the two passes (the hinted one only when
  the first missed) and their log lines for both recognizers; the server is one more `pass`.
- **Timeouts.** 3 s to connect, 30 s per answer: a server loading `large-v3-turbo` for its first
  request took 18 s. A failure is a `SpeechEvent::Failed` → self-confirmation, reason in the log.
- **Measured** with a synthetic clip ("Me too, I love pizza.", Windows SAPI voice), 2026-11-17:
  `/asr` 0.6–0.9 s on .4 and 0.4 s on .6; `/v1` with `base` 0.2 s on .6. Local `base` is about
  1.9 s per pass on the same machine.
- **Known quirk.** On `/v1` with model `base`, the hint "Me too." made the server drop those words
  ("I love pizza."); `turbo`, `large-v3-turbo` and `/asr` kept them. The hinted pass only runs after
  a miss, so the worst case is an answer that is not rescued.
- The panel's *Reconhecimento* row offers a server only once *Servidor* has an address (a server
  without one would not load). A typed address ending in `/v1` picks `openai`, others `asr`.
- Switching from a missing local model to a server in the panel takes effect for listening after
  a restart (`can_listen` is decided when the speech worker starts).

## Recognition on Groq's cloud (`stt_engine = "groq"`, #94)
- **Request.** The `openai` shape against `https://api.groq.com/openai/v1` with
  `model = whisper-large-v3-turbo` and `Authorization: Bearer {stt_key}`
  (https://console.groq.com/docs/speech-to-text, https://console.groq.com/docs/api-reference).
  Address and model are built in: `stt_url`/`stt_model` stay for the learner's own server, so
  switching between Groq and it needs no editing.
- **Key check before a lesson.** `Remote::check_key` is `GET {url}/models` with the key:
  200 = taken; 401/403 = `Refusal::KeyRefused`; no key = `Refusal::KeyMissing` without a request.
  The panel runs it (`Job::CheckKey` → `SpeechEvent::KeyWorks` / `Refused`) when a key is saved or
  Groq is picked with one; `doctor` runs it whenever a key is set.
- **Refusals by name.** 401/403 and 429 (`Refusal::Limited`) during a lesson arrive as
  `SpeechEvent::Refused` and are said with `text::refusal` in the learner's language; the turn goes
  to self-confirmation like any failed recognition.
- **The key is never shown whole.** `ApiKey`'s `Debug` and `mask_key` keep its first and last four
  characters (`gsk_…WXYZ`); the panel shows stars while it is typed, and a new key starts from an
  empty field. It is stored in plain text in the config file.
- **Panel.** *Groq (nuvem)* is always offered in *Reconhecimento*; picking it without a key opens
  *Chave*. Ctrl+V pastes into any open field (`arboard`, text only); on GNOME Wayland pasting may
  fail, which the panel says, and `stt_key` can be written in the config file instead. The panel is
  one row taller (224 px) for the *Chave* row.
- **Not measured.** No answer has gone through Groq from this repository: a key is the learner's.
  Free-plan limits for Whisper were not readable on Groq's rate-limits page (the Developer plan
  lists 20 requests per minute and 7,200 audio seconds per hour).

## Docs
Animated WebP clips in the README rendered from `snowlearner snapshot --scenario … --frames`.

## Tests
Endpointer (echo guard, think time per mode, hesitation kept, cap from speech start,
instant talker, manual finish), hallucination filter, voice-list parsers (spd-say,
espeak-ng, Kokoro JSON + language filter), command template (no shell, `{out}`),
HTTP engine against a local fake server, player resampling/channel mapping, settings
validation, panel tabs, lesson think-time/manual stop.

## Added during the round
- **TTS as a trait**: `SpeechEngine` (describe / available / voices / speak → played or WAV);
  engines register in `Voice::new`; playback and pickers are shared.
- **Shortcut cheat sheet** next to the orb: on hover, or while Ctrl+Alt is held
  (`control/modkeys.rs`: Windows `GetAsyncKeyState`, macOS `CGEventSourceFlagsState`,
  X11 `XQueryKeymap`; Wayland can't — hover only).
- **Magic hand**: hold Ctrl+Alt, or `snowlearner grab` / Ctrl+Alt+G for 15 s. The overlay takes
  clicks only while it's on. Pick up the mage (grumpy lines) or the warrior (shy lines), drag,
  release → they fall into the snow. Frozen warriors can't be lifted; a held mage can't cast.

## Recognition speed (2026-11-13, #58)
A learner on Windows waited about 16 s for every one-word answer. Measured with
`snowlearner model bench` on the same machine (AMD Ryzen 7 2700, `base` model, 6 threads, the
same built-in clip, whisper's full 30 s window):

| build | one pass |
|---|---|
| Windows, v0.1.9 as released | 17.21 s |
| Windows, whisper.cpp compiled with `/O2` | 3.26 s |
| Linux (WSL2) | 3.13 s |

- **Cause: the Windows build of whisper.cpp was not optimized.** With the Visual Studio generator
  the `cmake` crate (0.1.58) passes `CMAKE_C_FLAGS_RELEASE` and `CMAKE_CXX_FLAGS_RELEASE` itself,
  replacing CMake's `/O2 /Ob2 /DNDEBUG` with `-nologo -MD -Brepro -W0`: no compiler line of the
  build had an optimization flag. The release workflow now sets both variables on Windows
  (`-MD -O2 -Ob2 -DNDEBUG`); a source build on Windows must do the same (README).
- **Target:** a one-word answer is transcribed in 4 s or less on that machine with the `base`
  model. `transcribed in N s` in `snowlearner.log` is the real number; `snowlearner model bench`
  gives it without a microphone, and its first two rows are what a lesson does.
- **Threads stay at six.** With the optimized Windows build, giving whisper all 16 threads took
  76.84 s for the pass that takes 3.26 s with six.
- **Tried and rejected: a narrower encoder window.** Whisper encodes its whole 30 s window even
  for one word, and a 7.5 s window (`audio_ctx` 375) cut a pass to 0.67 s. It also made
  recognition worse in the one end-to-end run made with it: "Muchas gracias" was heard as
  "Muchas latias", and with the vocabulary hint "Vale" was accepted as "¡Pare!". Accepting a
  wrong answer costs a learner more than two seconds, so lessons keep the full window. Other
  widths were not tested.
- **Adopted in #72: ggml's `GGML_LLAMAFILE=ON` matrix code**, first measured at 1.88 s (Windows)
  and 2.29 s (Linux) for the same pass. It does not touch the window. `.cargo/config.toml` turns
  it on for every build inside the repository (CI, releases, `make`); `cargo install --git` does
  not read that file (README).

## The hinted second pass (2026-11-14, #72)
When the first pass is not accepted, a lesson runs a second pass with the expected words as a
hint (`Recognizer::transcribe_expecting`), so that answer takes two passes. Each pass is logged
with what it heard, its time and its verdict (`first pass "…" in N s: …`).

In one practice session on v0.1.13 (20 answers, the reporting machine), 15 were accepted on the
first pass in 2.8–3.1 s; the hinted pass ran for 5, turned 3 of them into a pass ("Ten", "Nine",
"Cold", 5.8–9.5 s in all) and changed nothing for 2 (6.1 s). The first pass had lost or changed
the word's first sound ("Ten" → "And", "Cold" → "Hold"). So the hinted pass stays: it rescues
right answers.

Measured with `model bench` on the reporting machine (6 threads per pass, full window):

| build | one pass | two passes at the same time |
|---|---|---|
| v0.1.13 | 3.15–3.46 s | 4.53–4.67 s (3 + 3 threads: 6.13–6.42 s) |
| `GGML_LLAMAFILE=ON` | 1.79–2.14 s | 2.48–2.85 s (3 + 3 threads: 2.97–3.22 s) |

Every 30 s row heard the same text in both builds ("10, please.", "Cold.", "4" from the Windows
Zira voice), and the speech end-to-end tests pass with it.

- **Tried and rejected: running both passes at once on v0.1.13.** They share the CPU, so every
  answer would take about 4.6 s, above the target, against 3.3 s for three answers in four.
- **Adopted: the faster build.** The hinted pass still runs after the first one; with one pass
  at about 1.9 s, an answer that needs it takes about 3.8 s.
- **Not adopted: both passes at once on the faster build** (about 2.5 s for every answer). It
  doubles the CPU spent on every answer to speed up one in four; it is worth its own change only
  if real sessions show hinted answers above 4 s.

## Ambient listening (2026-12-13, #462)

The learner turns it on; the app transcribes what the computer plays and counts the words in
`heard_words` (language, word, count, first and last time), and since #533 its short expressions.
Nothing else is kept.

- **Where the sound comes from.** Windows: the output device itself, opened for recording (WASAPI
  loopback). Linux: the PulseAudio/PipeWire source `<sink>.monitor`. Never the microphone. Any other
  host is refused with a message.
- **Continuous, in pieces cut at pauses** of 15 to 28 s, inside whisper's 30 s window. Measured on a
  Ryzen 7 2700 with `base` over 25 s of speech: 4.8 s on two threads, 8.3 s on one, about 3 s on
  four or six. Two threads keep up five times over, so listening only now and then was not needed.
- **A model instance of its own**, freed when idle: sharing the lessons' worker would make an answer
  wait up to 5 s for the radio.
- **Held during lessons and the app's own speech**, plus half a second for the speaker to fall silent.
  What was heard before is transcribed after the lesson.
- **WASAPI sends nothing while nothing plays**, so time without blocks counts as silence.
- **The output is checked every 2 s**; when the one to hear changes, the stream is opened again.
- **At most two pieces wait.** A slower machine loses the newest instead of lagging behind.
- **A separate recognizer choice** (`ambient_engine`), because agreeing to send one's answers to a
  server is not agreeing to send everything the computer plays.

## Meanings of heard words (2026-12-13, #463)

`learn/glossary.rs` looks a word up in the hand-curated corrections, the deck, the irregular forms,
the generated list, then the regular base forms. Pure, with no network.

- **Why WikDict.** Compared with FreeDict and Apertium (GPL), MUSE (non-commercial) and
  OpenWordnet-PT (keyed by concept, with no order), it is the only one found with a free licence
  (CC BY-SA), translations in order and set expressions. The data stays in its own folder with its
  own licence; the code stays MIT.
- **Brazilian Portuguese is inferred.** No source marks it. A word at least 6 times more frequent in
  Portugal's subtitles than in Brazil's is dropped: "autocarro" is 32 times, "desporto" 23, "cão" 2.
- **An inflected form goes to its base** unless WikDict's score for it is 120 or more: "working" was
  "funcional" and is now "trabalhar (work)"; "meeting" (142) keeps "reunião".
  A form in "-ed" or "-ing" takes what the base means as a verb: "tested" is "testar", "tests" is "teste".
- **Corrected by hand where it counts.** The 3,000 most frequent words were read one by one (1,000
  rows in `en.pt-BR.curated.tsv`). Outside them, about 1 in 10 was wrong in a random sample of 150; with
  names of people, unknown acronyms and vulgar words filtered, about 1 in 20 in a later one of 220.
- **Words 3,001 to 7,000 read too** (2026-12-13, #534): 941 more rows by hand and 5 changed. Of 200 random words of
  that range with a meaning, graded without saying which were corrected, 2 were wrong (1 in 100). Less
  frequent words keep the 1 in 20.
- **No new rule came out of it.** What was wrong was a rare sense first ("elder" was "sabugueiro"), a
  false friend ("embarrass" was "embaraçar") or a person's name. A filter for any of them would also
  drop right meanings, so they are corrected by hand.
- **A corrected word that is a noun and a verb shows both**, and its forms take that text. The common
  ones that read badly have a row of their own: "sunk" is "afundar", not the "pia" of "sink".
- **Checking each translation back** (Portuguese to English) was tried and dropped: it agreed with the
  reviewed words 1,666 times out of 2,015, against 1,755 for WikDict's own first choice.
- **The corrections come before the deck** (#532; #463 had the deck first). A lesson's meaning fits its
  situation: "right" was "Direita" and "pleasure" was "A passeio". The 73 one-word phrases of the
  English deck were compared with the common meaning: 56 have no correction and show the deck's, 17 have one.
  A deck of your own also comes after the corrections. The lessons themselves keep their meanings.
- **A question in the deck is not a meaning.** "Sorry?" is "Como? Pode repetir?"; the word is "desculpa".
- **Set expressions are in the list** ("give up"); since #533 the ones heard are stored too (below).
- **The server is asked once**, for all the words without a meaning together, so a slow one costs at
  most one timeout.

## Expressions heard (2026-12-13, #533)

`heard::expressions` finds the two and three word expressions of the word list in what was heard, and
`Lesson::hear` stores them in `heard_words` beside the words. No new table and no migration: an
expression is a row whose `word` has spaces.

- **Only what is in the list**, so each one has a meaning. The deck is left out: its short phrases are
  whole sentences ("Yes, please.").
- **The words of an expression count too.** One recognized by mistake then never costs a word, and the
  counts from before the change still mean the same.
- **The longest wins**: "take care of", not "take care". The first word may be any form ("gave up",
  "points of view"); the last one only a plural, and only when the expression has no small word in it,
  because "in times" is not "in time".
- **Nothing crosses punctuation**, a comma included. The limit is the recognizer, which may leave the mark out: in
  8 synthetic clips heard by `base`, 46 of the 49 expressions found were right, and the other 3 were
  "Look, after lunch" and "What did they give? Up there" written without it.
- **Known from the lessons** means a learned phrase has the expression. Knowing "give" and "up" does not
  hide "give up".
- **The list was read for this.** Measured on 7.3 million words of talks (TED2020, OPUS) and 3.2 million of
  everyday sentences (one in five of Tatoeba's), 1,200 expressions are 93% of those found. They were read
  one by one, then the less common ones with a verb or a small word. 773 were corrected by hand, 103 of
  them hidden: words that only happen to meet ("to go", "and that"). "Look at" was "observar" and
  "used to" was "acostumado".
- **The less common ones.** In a random sample of 200 of them, 24 were wrong. The verb ones among them,
  about 1 in 3 wrong, were then read; the others, mostly names of things, were left for #545.
- **The rest of what is heard was read too** (2026-12-13, #545): the same count over the two sources leaves
  3,294 expressions not read yet and heard at least once. 767 have a new row by hand, 26 of them hidden:
  names that are the same in Portuguese ("las vegas") and words that only happen to meet. "Zip code" was
  "código postal" and "body count" was "quilometragem". In a new random sample of 200 of the 3,268 that
  show a meaning, graded without saying which were corrected, 3 were wrong and 15 odd; those were corrected
  after the count.
- **What is left.** 1,689 expressions of the list were not read: they did not appear once in those
  10.4 million words.
- **Cost**: 20 to 30 ms once, at the first words heard, then under 0.1 ms for each piece of audio.

## Expressions said with a word in the middle (2026-12-14, #544)

"She gave it up" counts for "give up", "Turn the light on" for "turn on". `heard::expressions` first finds
the expressions in one piece as before, then looks, in the words left, for a verb, a short object and a
particle (`taken_apart`).

- **Only the expressions of `decks/glossary/en.separable.tsv`.** 102 verbs with a particle (62 from #544, 37 from #563, 3 from #572), chosen by hand: "give up" is
  there, "look after" is not (nobody says "look the kids after"). The source is judgment, with no dictionary;
  `language-teacher` read it once and took `work out`, `show off` and `screw up` out, because their meanings in the
  word list did not fit the separated use; #572 put them back (below). A test checks that
  every entry exists in the word list with a meaning (`Glossary::separated`).
- **The object is short**: one pronoun ("it", "them", "that"), or a small word ("the", "my", "an") with one or two words
  that name a thing ("the light", "my red bag"). Never a verb, a number, a contraction or another small word.
- **The clause ends right after the particle**, or the next word is "and", "but", "or", "then", "again", "now", "so" or
  "too": "Turn the light on the table" is not "turn on". "Up and down" (one look) is not "look up" either.
- **Nothing is used twice**: a word already in an expression found in one piece, or in another taken apart, is not
  joined again ("Give it up front" is "up front"). Nothing crosses punctuation.
- **Counts as the same row** ("give up"), and its words count as today.
- **Some objects never count**: "step", "guard", "hair", "head", "foot", "way", "time" and the names of periods ("week",
  "night"): "take a step back", "let your guard down", "put your head down", "take the week off" are not "take back",
  "let down", "put down", "take off".

### Measured (real transcripts, the real code)

The same two sources as #533 and #545: 7.3 million words of talks (TED2020, OPUS) and 3.2 million of everyday
sentences (one in five of Tatoeba's). They were no longer on the machine and were downloaded again. A separate agent
saw only the sentence and the expression found, and decided whether the verb and the particle really make it. Every
round was a new sample of 200, not seen before.

| Round | Rule | Separated finds | Wrong in 200 |
|---|---|---|---|
| 1 | first rule, 66 expressions | 2,351 | 7 (3.5%): "take a step back" x4, "find the light out", "put your fingers on", "put a PC on" |
| 2 | "step" and `find out` out | 2,272 | 9 (4.5%): "let his guard down" x4 and "let your hair down", "took the easy way out", "looked me up and down", "put their head on", "wear it out" |
| 3 | "guard", "hair", "way" out; "up and down" out | 2,249 | 2 (1.0%): "take some time out", "I'll take a time-out" |
| 4 | "time", "foot", periods of time out; 3 entries out | 2,196 | 7 (3.5%), below |

Round 4 is the rule as it is, minus `head` (added after, it only removes finds, and was not measured again).
The share is 3.5% of 200, so the real one is somewhere between about 1.4% and 7%; the four rounds together (800 graded,
25 wrong) give 3.1%. The wrong ones of round 4:

- "to soften them up, to take the gloves off." (an idiom)
- "We're going to take it back, way back, back into time." (the second "back" is another)
- "And she put her head back and she said" (a posture)
- "by putting your head down and performing with diligence" (an idiom)
- "Take the meeting off, and have peace of mind" (borderline: removed from the schedule)
- "connect with each other, take this mission out." (not the phrasal sense)
- "it takes a strong back and a soft front" ("back" is a noun)

What is left is the idiom that uses the same words ("take the gloves off") and a particle that is a noun or another
adverb ("a strong back"), which only a parser could tell. Each wrong find is also a wrong word card (#464), but a list that was empty before, with about 1 in 30 wrong, is the price chosen here. Recall was not measured: sentences that carry an
expression taken apart and are not found (a name as object, an adverb in the middle, "off" before "the") are left
out on purpose.

### 37 more expressions (2026-12-14, #563)

`language-teacher` proposed 37 very common ones in #544: `try out`, `slow down`, `speed up`, `warm up`, `cool down`,
`plug in`, `wrap up`, `narrow down`, `think over`, `think through`, `put together`, `tell apart`, `ask out`, `lay off`,
`beat up`, `lock up`, `knock out`, `knock over`, `carry out`, `rule out`, `cover up`, `track down`, `turn around`,
`turn over`, `mix up`, `blow out`, `pull off`, `set aside`, `shake off`, `run over`, `hold back`, `creep out`,
`stress out`, `tire out`, `leave behind`, `put through`, `roll out`. All are in the word list with a meaning and are
now in `en.separable.tsv` (99 in all). The rule is the same; `PARTICLES` gained "apart", "around", "aside", "behind",
"through" and "together". The source is still judgment (no dictionary).

Measured as in #544: the same TED2020 and Tatoeba sources, the real code with the list empty and with the list full,
the difference being the separated finds: 2,816 in all, of them 593 of the new expressions (`lay off` was found
nowhere). A separate agent (not the one that wrote the rule) saw only the sentence and the expression found. Each
sample is new and random.

| Round | Sample | Wrong | Share (95% interval) |
|---|---|---|---|
| 1 | 200 of the 593 new finds | 2 | 1.0% (0.3% to 3.6%) |
| 1 | 200 of the 2,816 finds, the whole list | 4, and 1 undecided | 2.0% (0.8% to 5.0%); 2.5% with the undecided |

The whole-list share is below the 3.5% of #544, so no expression was left out. The wrong ones: "put their hands
together" and "put our hands together" (literal), "shake their waists off" (a dance idiom), "put it on an exponential
curve", "put it on the market", "put his fingers through" (literal); undecided: "put my thumb out". The sample is of
200, so the interval is wide; the grader is an AI agent with its own judgment.

### Meanings fixed and 3 expressions back (2026-12-14, #572)

`work out`, `show off` and `screw up` are in `en.separable.tsv` again (102 in all), after the meanings that kept them out
were fixed (#562): `work out` is now `resolver, dar certo, malhar`, chosen by `language-teacher` (the deck teaches
"I work out twice a week", and "it worked out" needs `dar certo`). `pull off` is `conseguir, tirar`, which fits "we pulled it
off" and "he pulled his shirt off", the finding that #563 made visible. Also corrected in `en.pt-BR.curated.tsv`:
`argentine` (`argentino`), `basque` (`basco`), `goal kick` (`tiro de meta`) and `valentine`
(`namorado ou namorada, cartão de Dia dos Namorados`). "Argentine" and "Basque" take a capital on their cards; their rare
lowercase readings (a fish, a bodice) are not what the card shows.

A rule had to go with them: "I screwed it up" found `screw it` ("dane-se", one piece, found first) and never `screw up`.
In `expressions_in`, a one-piece expression of two words (a verb and its object) is now skipped when a separable
expression runs past it (`apart_at`, the same conditions as `taken_apart`: short object, clause ends after the particle).
"Screw it, let's go." and "Screw it." still give `screw it`. The maintainer approved this rule on 2026-12-14 although #572
listed "a new rule for finding expressions" as out of scope. Longer one-piece expressions are kept: a first version
without the two-word limit turned "take a look back" into `take back`, which is wrong.

Measured as in #563: TED2020 (452,574 lines) and every fifth sentence of Tatoeba (408,622 lines), downloaded again, the
real code with the list empty, with the 99 old entries and with 102 and the rule. Comparing the finds of 102 entries
without the rule and with it, over all the text, only 2 expressions changed, both in the right direction: `screw it`
5 fewer and `screw up` 5 more (the 5 sentences "screw it up" / "screwed it up" / "screwing it up"), and `give me` 1 fewer,
`give away` 1 more ("my appearance always gave me away"). Nothing else was affected: no other listed expression is a
verb and a pronoun followed by a particle that is also a separable one in the texts. Separated finds: 2,859 in all
(2,816 with 99 entries, the same number as #563); 43 differ from the 99-entry list: `work out` 21, `screw up` 19,
`show off` 2, `give away` 1. A separate agent (not the one that wrote the rule) saw only the sentence and the expression:
none of the 43 is wrong (`screw me up` and `screwing him up` are the sense "harm, upset"). For 200 random finds of the
2,859 (seed 5722) it found 4 wrong ("put their heads down", "mash-up" read as `call up`, "a strong back", "put this on" at
the end of a question) and 2 undecided ("throw it out", "knock the books out"): 2.0% (95% interval 0.8% to 5.0%), 3.0% with
the undecided (1.4% to 6.4%). That is under 3.5% as a point value, so none of the three was left out; the interval is wide.
An earlier sample of 200 of the 2,853 finds before the rule gave 1 wrong and 3 undecided; the two samples differ and
the grader is an AI agent with its own judgment, so the two points (0.5% and 2.0%) are what was measured, not a range. Recall was not measured.
