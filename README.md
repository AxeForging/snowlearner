# snowlearner

Practice speaking English out loud with a pixel-art frost mage who freezes your screen until you answer.

![overlay mode: the frost mage over a code editor, a lesson, the fire mage melts the ice](docs/img/overlay.webp)

```sh
curl -fsSL https://raw.githubusercontent.com/AxeForging/snowlearner/main/install.sh | sh
```

On Windows, in an open PowerShell window: `irm https://raw.githubusercontent.com/AxeForging/snowlearner/main/install.ps1 | iex`

[Features](docs/features.md) · [Install](#install) · [Use](#use) · [Configuration](docs/configuration.md) · [Development](docs/development.md)

## How it works

Snow piles up over whatever you're working on, from the bottom of the screen to the top. Start a
lesson, hear a real situation, **answer out loud**: every right answer melts some of it.
Speech is recognized offline, on your machine. English, Spanish, Dutch or Brazilian Portuguese.

## Features

- 🪜 **Starts from zero**: single words, then short expressions, then full phrases, pre-A1 to B2.
- 🗣️ **Real situations**: meetings, travel, restaurant, doctor, phone, job interviews, tech work.
- ❓ **Questions** asked in the language, spaced like flashcards: answer them aloud.
- 🎙️ **Listens like a patient teacher**: time to think, room to hesitate, judged by how it sounds.
- 🔥 **Spells**: right answers cast fireballs, fire people, a sun, a comet; ignore the mage and it gets worse.
- ⚔️ **A warrior** fights the frost mage's monsters, gives tips and skis down the snow.
- 🧩 **Your own lessons**: `/snowlearner-lessons` in your agent interviews you and adds lessons on any theme.
- 📈 **Progress and streak**: what you know, what you're learning, what comes next.
- 🌎 Speaks **Portuguese or English** as your own language; voices from your OS or a TTS server.

Every mechanic in detail: [docs/features.md](docs/features.md).

| A lesson (window mode) | Icicle rain, summons, mobs | Deep snow: ice owl, sliding |
|---|---|---|
| ![lesson](docs/img/lesson.webp) | ![fight](docs/img/fight.webp) | ![ice owl](docs/img/snowstorm.webp) |

| Six in a row: the comet and its fire people | A right answer that summons fire people | Pause = black hole |
|---|---|---|
| ![comet](docs/img/comet.webp) | ![summon](docs/img/summon.webp) | ![black hole](docs/img/blackhole.webp) |

| Questions: an interview question, your answer, its box | Progress: stages, streak, conquered questions | The spell's other forms: pillar, phoenix, flame wave, meteor rain |
|---|---|---|
| ![a question](docs/img/question.webp) | ![progress](docs/img/progress.png) | ![spell forms](docs/img/forms.webp) |

| Your own lessons: ask your agent; it suggests, you confirm (sped-up parts say so) | Then the app offers them: Practice now, a lesson from the set |
|---|---|
| ![making your own lessons](docs/img/makelessons.webp) | ![your own lessons](docs/img/newlessons.webp) |

**Private and light**: no cloud, no LLM, no GPU. About 2–3% of one CPU core and ~30 MB RAM.

## Install

**Linux (x86_64) and macOS (Apple Silicon):**

```sh
curl -fsSL https://raw.githubusercontent.com/AxeForging/snowlearner/main/install.sh | sh
curl -fsSL https://raw.githubusercontent.com/AxeForging/snowlearner/main/install.sh | sh -s -- --lang es   # Spanish
curl -fsSL https://raw.githubusercontent.com/AxeForging/snowlearner/main/install.sh | sh -s -- --native en --lang pt-BR   # English speaker, Portuguese
```

**Windows**: open PowerShell and paste this in its window ([why](docs/development.md#windows-and-microsoft-defender)):

```powershell
irm https://raw.githubusercontent.com/AxeForging/snowlearner/main/install.ps1 | iex
```

It installs the latest release, downloads the offline speech model and registers the shortcuts.
Then open **Snowlearner** from your app menu (or run `snowlearner`); `snowlearner doctor` says
what works on your machine. Details and building from source: [docs/development.md](docs/development.md).

## Use

| Action | Hotkey / mouse | Command |
|---|---|---|
| Practice a phrase · "I'm done talking" · next | `Ctrl+Alt+M` · click the orb | `snowlearner say` |
| Stuck? Hear the phrase, what it means and how it sounds | say *I need help* · `Ctrl+Alt+H` | `snowlearner assist` |
| Control panel (game, audio, keys, progress tabs) | `Ctrl+Alt+K` · Ctrl+click the orb | `snowlearner menu` |
| Your progress: known · learning · next | `Ctrl+Alt+P` | `snowlearner progress` (`--print` in the terminal) |
| Magic hand (15 s) | hold `Ctrl+Alt` · `Ctrl+Alt+G` | `snowlearner grab` |
| Pause (black hole) / resume | right-click the orb · `P` | `snowlearner pause` |
| Listen to what the computer plays and keep its words | `Ctrl+Alt+O` | `snowlearner ambient` (`--words` lists them) |
| Word card: a word you heard, then its meaning | `Ctrl+Alt+F` · Shift+click the orb | `snowlearner flashcard` |
| Today's recap | `Ctrl+Alt+J` · `S` | `snowlearner summary` |
| What you practiced on a day | — | `snowlearner report` (`--answers` one line per answer, `--date YYYY-MM-DD`) |
| Shortcut cheat sheet | hover the orb · hold `Ctrl+Alt` | — |
| Quit | — | `snowlearner quit` |

Everything is set in the control panel and saved to `config.toml`. Every setting, the voice and
recognition engines and your own phrase decks: [docs/configuration.md](docs/configuration.md).

## Develop

```sh
make test    # unit + binary tests
make lint    # rustfmt --check + clippy -D warnings
```

Layout and conventions: [CLAUDE.md](CLAUDE.md). More commands and platform support:
[docs/development.md](docs/development.md). Design specs: [docs/specs](docs/specs).

## License

MIT, as declared in `Cargo.toml`. The word list in [decks/glossary](decks/glossary/README.md) is CC BY-SA 4.0.
