# snowlearner — working notes

Pixel-art desktop language-practice app (Rust). Specs: `docs/specs/` (001 MVP, 002 fight/lessons/orb, 003 audio/voices/listening, 007 question and answer, 008 lesson sets).

## Layout — one domain per directory, one concept per file

```
src/
  main.rs            thin entry → cli::main
  lib.rs             module list only
  cli/               mod.rs = clap definitions, commands.rs = subcommand bodies,
                     pack.rs = `snowlearner pack …` (the learner's lesson sets)
                     skill.rs = `snowlearner skill install` (writes the embedded /snowlearner-lessons skill)
  app/               mod.rs = winit loop + windows (main, orb, panel), lesson.rs = lesson state
                     machine (pure), menu.rs = control panel (pure), ambient.rs = the ambient listening
                     sign (pure), flashcard.rs = the word card: its faces, buttons and drawing (pure),
                     whats_new.rs = the card of what changed in a new version (pure),
                     lessons_card.rs = the card of new lessons: Practice now / My topics (pure),
                     my_lessons.rs = the panel's "Minhas lições": sets, on/off, share, delete (pure),
                     release_notes.rs = release-notes.toml: which notes are due, the GitHub text (pure),
                     update_notice.rs = the notice of a newer version and the days it stays away (pure),
                     platform.rs = session decisions
  scene/             pure seeded simulation; one file per actor/element
                     (mage, pyro = fire mage, warrior, mobs, friends, fire, ice, snow,
                     blanket = the pile as drawn, glass = frost crystals on the glass,
                     vortex = black hole + orb, hand = magic hand, slide = sliding down steep piles,
                     owl = ice owl + its snowballs, duel = the warrior and the frost mage fight,
                     backdrop, hud, rng)
  render/            canvas.rs (CPU pixels), font.rs (bitmap font), screen.rs (picks the presenter),
                     cpu.rs (softbuffer present, default), damage.rs (redraw only what changed),
                     gpu.rs (wgpu present, `gpu` feature, see-through fallback), png_out.rs,
                     icon.rs (the mage as .ico/.png for the Start menu and app menu, written by `setup`)
  speech/            voices.rs (SpeechEngine trait + system/http/command engines), tts.rs (OS
                     voices), worker.rs (thread), matcher.rs, endpoint.rs (listening), resample.rs,
                     highpass.rs (DC/rumble removal before measuring),
                     tail.rs (trims the silence a voice engine leaves after a line),
                     resident.rs (loads the whisper model on demand, frees it when idle),
                     trace.rs (timestamped speech steps in the log),
                     bench.rs (what `model bench` times: its clip and its passes),
                     recordings.rs (`keep_recordings`: answers kept as WAV for diagnosis),
                     ambient.rs (what the computer plays → text, own threads and model),
                     outputs.rs (how loud each output is, for the panel's lists),
                     segment.rs (cuts endless sound at its pauses, pure),
                     transcriber.rs (the lesson's two passes, shared by both recognizers),
                     translate.rs (`translate_url`: meanings for the words no list has),
                     remote.rs (`stt_engine`: a Whisper server, openai or asr shape);
                     audio.rs with `audio`; mic.rs + stt.rs (whisper.cpp) with `stt`
  learn/             deck.rs, cue.rs ({{target}} segments), picker.rs, path.rs (words → chunks →
                     phrases, unlock window), progress.rs (known/learning/next per stage & topic),
                     heard.rs (a transcript → words and expressions; which ones the lessons taught),
                     glossary.rs (what a heard word means, offline: deck → curated → list → base form),
                     flashcards.rs (heard words → word cards; which one comes next),
                     schedule.rs (question boxes: spaced reinforcement for `exercise = "questions"`)
                     limits.rs (word caps per level and field: every phrase, and question items)
                     pack.rs (the learner's lesson sets in decks/packs/: checked, added on top of the deck)
  control/           hotkeys.rs, ipc.rs (localhost commands + single instance), gnome.rs (shortcuts),
                     console.rs (Windows: frees the console, logs to snowlearner.log),
                     launcher.rs (Linux app-menu entry),
                     modkeys.rs (global Ctrl+Alt state where the OS allows),
                     notice.rs (Windows: a message box when the app cannot start),
                     update_check.rs (asks GitHub once a day for a newer version, anonymously; the
                     install command the notice copies),
                     self_update.rs (the notice's "Update": download, SHA-256, swap, and the
                     hidden `finish-update` helper that opens the new version or puts the old one back)
  lang/              native.rs (the learner's own language: pt-BR | en), text.rs (EVERY
                     user-facing string, both languages, plus topic/language/voice names)
  config/            settings.rs, level.rs (commitment), paths.rs
  store/             history.rs (SQLite)
decks/<lang>/        hand-curated built-in decks (en, es, nl for pt-BR speakers; pt for English
                     speakers): deck.toml = header + general tips, then one file of phrases
                     per theme, named in English (work.toml, health.toml…; the `topic` keys
                     inside stay pt-BR). `themed!` in learn/deck.rs joins them; a new theme
                     file must be listed there
decks/<lang>.basics.toml  hand-curated first words + short chunks (where the path starts)
decks/<lang>.lexicaster.toml  GENERATED by scripts/port-lexicaster.mjs — never edit by hand
decks/<lang>.lexicaster.tiers.toml  hand-curated short/polished answers for the generated deck,
                     keyed by `say` and merged at load (a stale `say` fails the deck tests)
decks/glossary/      word list for heard words, CC BY-SA (its README has the sources): en.pt-BR.tsv is
                     GENERATED by scripts/build-glossary.py; fix a meaning in en.pt-BR.curated.tsv
decks/pt.basics.toml first Brazilian Portuguese words + chunks, written for English speakers
decks/i18n/<deck>.<native>  translation overlay keyed by `say` (meaning, situation, tip, cue)
                     bringing a deck to another native: es.en/ and nl.en/ mirror decks/es/ and
                     decks/nl/ theme by theme; es.basics.en.toml and nl.basics.en.toml are one file
skills/snowlearner-lessons/SKILL.md  the agent skill that interviews the learner and writes a lesson
                     set; embedded in the binary, its commands checked against the CLI (cli/skill.rs)
release-notes.toml   what changed in each version, told to the learner (pt-BR and en): the card of
                     a new version and the text of its GitHub release
tests/docs.rs        README size, first screen, links and clips (#442)
tests/cli.rs         drives the built binary (CARGO_BIN_EXE_snowlearner) with SNOWLEARNER_HOME
tests/install.rs     install.sh end to end against a local fake release (real script, real binary)
tests/speech_e2e.rs  real whisper run on synthesized speech (#[ignore], needs a model)
tests/windows_e2e.rs the app on a headless GNOME (mutter + XWayland): orb and cards on top, keyboard kept
                     (#[ignore], `make test-windows`; run it after touching how windows open)
install.sh / install.ps1  one-command installers (download release, verify SHA-256, `setup`)
.github/workflows/   ci.yml Linux-only (free-tier minutes); release.yml builds all OSes on `v*` tags
                     (run by hand it builds the same archives as artifacts and publishes nothing)
```

Naming: files are the noun they hold (`snow.rs` holds `Snow`); a directory's `mod.rs` is
either the orchestrator (`scene/mod.rs`, `app/mod.rs`) or just the module list.
New actors go in `scene/<actor>.rs`; new platform integrations in the matching domain dir.

## Rules

- Keep `scene/`, `app/lesson.rs`, `app/platform.rs`, `learn/`, `speech/matcher.rs` free of
  windows, audio devices and wall-clock reads — that's what makes them testable.
- Art is 1-bit alpha only (fully opaque or clear); fake transparency with `canvas::bayer` dithering.
- User-facing text follows the learner's own language (`settings.native`: pt-BR or en). Every
  string lives in `lang/text.rs` (`T` / `Lines`), in both languages — the macro won't compile a
  key without both, and its tests run `font::supports` on all of them. No literals elsewhere.
  Topic keys stay pt-BR in decks and settings; `text::topic` is how they read.
- Nobody learns their own language: settings reject it, the panel skips it.
- Deck content per native: a deck is written for one native; others come from overlays in
  `decks/i18n/` keyed by `say`. A phrase without a translation is dropped for that native
  (never shown half translated); a stale overlay key is an error. Lexicaster decks have no
  English overlay yet, so English speakers get only the curated decks.
- No GPU required: windows present through `render/screen.rs`; the GPU is only a fallback.
- Never pass user text through a shell (see `speech/tts.rs` tests).
- Balance: one correct answer melts only `Pace::melt_fraction`; nothing melts snow for free.
- New lessons must be real situations (topic + situation + meaning in the deck's native), never
  drills; a phrase added to a translated deck needs its overlay entry too.
- Beginners start at single words: new content goes through `learn/path.rs` ordering, never
  bypasses it (a beginner must not get full phrases first).
- `PRE-A1` items: single words or set expressions (≤ 3 words), real situations like the rest.
- Core topics climb every level, pre-A1 to B1 (≥ 3 items each); open rungs are listed in
  `LADDER_GAPS` (deck tests) and only ever shrink.
- New TTS engines implement `speech::voices::SpeechEngine` and register in `Voice::new` — nothing else.
- Every user-visible delivery updates the docs in the same PR (#271): the detail goes to
  `docs/features.md` (mechanics), `docs/configuration.md` (a new key: a test fails without it) or
  `docs/development.md`; the clips (`scripts/render-docs.sh`) when what the learner sees changed.
  A spec alone is not enough. The README is the short front door (#442): touch it only when the
  first screen, the feature bullets or a clip changes; `tests/docs.rs` caps it at 150 lines and
  1,200 words, checks every link and that every image in `docs/img` is shown.
- A change the learner notices adds its line to `release-notes.toml` in the same PR, in the section
  of the next version, in both languages and in the learner's words (how: `docs/development.md`,
  "Release notes"). The PR that bumps `Cargo.toml` needs that section: its lines, or `quiet = true`
  when there is nothing to tell. A test fails with neither.
- README clips are generated (`scripts/render-docs.sh`); don't hand-edit images. The overlay clip
  uses `scripts/docs-backdrop.html` (fictional editor) — never a real screen capture. One exception:
  `makelessons.webp` is a recorded agent session, cut by `scripts/lessons-clip/make.sh` (how:
  `docs/development.md`); its sessions and notes are made up.

## Learners per language

Each target language has its own learner in the team. When an item waits on real practice in a
language (history, kept recordings, how a lesson felt), mention that person on the issue; it is
their pending test, not the maintainer's.

| Language | Learner | GitHub |
|---|---|---|
| English | Diego Silva (maintainer) | `didevlab` |
| Dutch | Murilo Machado | `murilopmachado` |
| Spanish | Lucas Machado | `machado144` |

## Agents

Specialists in `.claude/agents/`. They advise and never edit: what they propose becomes a backlog
item and a pull request like any other change. Every proposal carries its sources, or says it has none.

| Agent | Runs when |
|---|---|
| `feedback-router` | A learner says how a lesson, phrase, level, topic or mechanic felt. It classifies the feedback and calls the specialists below. Start here; the learner is not asked to judge the language |
| `mentor` | Someone asks what to study next, or content for the goal (working abroad) is missing. It measures what the decks cover per level, orders the gaps, and settles the `job-interviewer` / `language-teacher` debate |
| `language-teacher` | Deck content is written, leveled or questioned. Reviews every new or changed deck entry before it ships |
| `job-interviewer` | Content about interviews, work or tech roles is planned. Its drafts go to `language-teacher` |
| `game-designer` | A mechanic, pacing or balance change is planned or questioned |
| `researcher` | A decision needs evidence. The other agents call it for sources |

Speech-recognition complaints and bugs go to no specialist: the router reports them for
investigation (`src/speech/matcher.rs`, `src/speech/endpoint.rs`).

## Commands

```sh
make test / make lint / make test-speech / make test-windows / scripts/render-docs.sh
scripts/evidence.sh <scenario> <out.gif>   # staged scene as a GIF + tally: evidence for a scene PR
cargo run -- --mode window        # run from source
cargo run -- doctor
```

## Tests

Behavior-named, no mocks inside the crate. Binary behavior is tested through the real binary.
Bugs: write the failing test first, then fix.
