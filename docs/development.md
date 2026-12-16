# Development

Building from source, platform support and the tools for working on snowlearner. Back to the [README](../README.md).

## What the installer does

The installer downloads the latest [release](https://github.com/AxeForging/snowlearner/releases),
checks its SHA-256, puts `snowlearner` in `~/.local/bin` (Windows: your user programs + PATH +
Start menu) and runs `snowlearner setup`, which is safe to run again any time:

- writes the config (`--lang en|es|pt-BR`, `--native pt-BR|en`), downloads the ~142 MB offline speech model (`--no-model` skips it),
- registers the shortcuts on GNOME, adds Snowlearner to the app menu (Linux).

Then start it from the app menu or with `snowlearner`. `snowlearner doctor` tells you what works
on your machine and how to fix the rest; started from the menu, the app logs to `snowlearner.log`
(`snowlearner config path`). Linux needs a voice installed for the app to talk
(`speech-dispatcher` or `espeak-ng`, present on most desktops). No GPU required.

## Windows and Microsoft Defender

Paste the install command in a PowerShell window that is already open. Passed as an argument
(`powershell -Command "irm … | iex"`, also from `cmd`, the Run box or a script), Defender blocks the
same command as `Trojan:Win32/Commando.B!ml`: it distrusts that shape of command line. Typed in the
window, it raised no detection (checked on Windows 11 on 2026-12-13, #521).

The executable is not signed, and Defender may flag a new build by mistake (`…!ml` names are
machine-learning verdicts). Every build of the release workflow therefore scans it, and a flagged
one stops the release before it is published (`scripts/defender-scan.ps1`). The scan also fails when
it proves nothing: old definitions, no answer from Defender's cloud, or a test file it should flag
and did not. Old definitions get the update again every 10 seconds for up to 3 minutes, and the log
shows what each failed try answered (#538); if they are still old, running the job again is the
way out, since another run may get a runner that updates. When a build is flagged:

1. Read the name Defender gave in the log of the *build* job.
2. Send the file to Microsoft as a false positive: <https://www.microsoft.com/wdsi/filesubmission>.
3. Run the failed job again once the definitions change, or release the next version.

The verdict changes with Defender's definitions, so a clean scan lowers the chance of a warning and
does not rule it out. Never work around it with an antivirus exclusion.

## Build from source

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

## Platforms

| | Windows | macOS | Linux X11 | Linux Wayland |
|---|---|---|---|---|
| Default display | transparent overlay | transparent overlay | transparent overlay | window (`--mode overlay` runs through XWayland) |
| Global hotkeys | ✓ | ✓ | ✓ | `snowlearner setup` registers them (GNOME), or bind `snowlearner say/menu/summary/grab/progress/assist/ambient/flashcard` |
| Hold Ctrl+Alt (cheat sheet, hand) | ✓ | ✓ | ✓ | hover the orb / `Ctrl+Alt+G` |
| Voice (system) | SAPI via PowerShell | `say` | `spd-say` / `espeak-ng` | same |
| Recognition | whisper.cpp | whisper.cpp | whisper.cpp | whisper.cpp |

Tested hands-on on Fedora 42 and a second GNOME Wayland machine, and on Windows 11; macOS binaries are built by the
release workflow on every `v*` tag (CI itself runs on Linux: `gh workflow run ci`). A release goes out as soon as
Linux and Windows are built; the macOS archive joins it when its runner frees up, and until then the
installer on a Mac says to try again in a few minutes.

## How long a lesson may be

`src/learn/limits.rs` holds the word caps per CEFR level and field (`ask`, `say`, `short`,
`polished`; `accept` is never capped). `HARD_CAPS` hold for every phrase at every level: past them an
answer no longer fits one spoken turn and one caption. `QUESTION_CAPS` are tighter and judge the
question items (`ask`) from pre-A1 to B1. The deck tests read the same constants
(`every_builtin_phrase_fits_its_level`, `questions_grow_with_the_level`), and lesson sets made by
learners will be checked against them too (#617). To change a cap, change it there: the tests check
that the caps climb with the level and that the question caps fit inside the hard ones.

A curated built-in phrase that has to be long (a full address said as one block) may carry
`oversize = "<why>"`: it is then exempt from both caps. The deck tests allow at most `MAX_OVERSIZE`
(5) per built-in deck and fail on a reason a phrase no longer needs. Lesson sets never get this:
`pack check` refuses a set with `oversize`. Prefer that to loosening a cap, and loosen a hard cap
only when a whole level needs it, never tighten one (installed sets would be refused).

## The clip of making your own lessons

`docs/img/makelessons.webp` is the one README clip that is recorded, not rendered: it shows a real
agent session of `/snowlearner-lessons`, which cannot be replayed. Nothing in it is real.

1. A fake Claude Code folder: `scripts/lessons-clip/fake-sessions.py <dir>` writes three made-up
   sessions; link your `.credentials.json` into `<dir>` so the agent can log in, and start it once
   to pass its first screens. The skill then sees only those sessions.
2. A fresh `SNOWLEARNER_HOME` (`ipc_port` of its own) and a project folder with the skill
   (`snowlearner skill install --dir <project>/.claude/skills`).
3. Record a 110x34 terminal: `asciinema rec -c 'claude …' interview.cast` with
   `CLAUDE_CONFIG_DIR=<dir>`, and answer like a person (typing pauses, one typed answer).
4. The app on a hidden display (`Xvfb :97`, `DISPLAY=:97`), so no real screen is filmed: shots of
   the card and of a lesson from the set, composited over `scripts/docs-backdrop.html`.
5. `scripts/lessons-clip/make.sh <interview.cast> <card.png> <listen.png> <speak.png>`. The parts
   in `scripts/lessons-clip/cut.py` fit the recording they were cut from: a new recording needs
   new ones.

## Release notes

`release-notes.toml` has what changed in each version, in Portuguese and in English. It is inside the
binary, and it feeds two places: the [card of a new version](features.md#whats-new) and the text of the
GitHub release. There is nothing else to write when releasing.

**When.** A change the learner notices adds its line in the same pull request, in the section of the next
version, the one after `version` in `Cargo.toml`; create the section if it is not there. A change nobody
notices (a refactor, a test, the build) adds nothing.

```toml
["0.1.200"]
improvement = [
  { pt-BR = "O cartão de palavra agora mostra um exemplo.", en = "The word card now shows an example." },
]
fix = [
  { pt-BR = "O app não fecha mais ao trocar de microfone.", en = "The app no longer closes when you switch microphones." },
]
```

**How.** One change, one short line (three rows of the card at most, a test checks), about what the
learner sees or can do, in words they use:

| | Line |
|---|---|
| Good | *The app no longer closes when you switch microphones.* |
| Bad | *Fix panic in `audio.rs` when the cpal stream is rebuilt (#123).* |

**When releasing.** The pull request that changes `version` in `Cargo.toml` checks that the section has
that number (rename it if the version turned out to be another one) and the lines of every change that
goes out. A version with nothing to tell says so with `quiet = true`, and opens no card. With neither, the
tests fail, and so does the release workflow, before it publishes. A section newer than the version going out is
refused too (`release_text` in `src/app/release_notes.rs`): installed apps take the newest section for the newest
version, so they would announce one that does not exist yet.

`snowlearner release-notes` prints the text of the release of its own version; a manual run of the release
workflow keeps it as the `release-text` artifact. Rehearse on the `release/vX.Y.Z` branch, after the bump: from
`main`, between releases, the next version's section is already there and the step refuses it. `release-notes.toml` is published with the archives.

## Trying the notice of a newer version

Installed apps look for a [newer version](features.md#when-a-newer-version-is-out) at
`releases/latest/download`. Debug builds never do, so use an optimized one, and point it at a folder with a
`release-notes.toml` that has a higher version and the archive of your system (any file with its name will do
to see the notice):

```sh
(cd dist && python3 -m http.server 8000) &
SNOWLEARNER_HOME=/tmp/sl SNOWLEARNER_DOWNLOAD_BASE=http://127.0.0.1:8000 target/release/snowlearner 2> trace.log
```

`trace.log` gets one `update check:` line. The notice shows once a day: delete `/tmp/sl` to see it again.
`install.sh` takes the same variable, so the copied command installs from that folder when the archive is a
real one; `install.ps1` does not.

## Trying the update

The [one-click update](features.md#updating-with-one-click) (#576) needs a copy where the installer puts it
and an optimized build. Put real archives of a higher version in the served folder, as the release packs
them (`snowlearner-<target>/snowlearner` in a `tar -czf`, its `.sha256` from `sha256sum`), and install the
older build into a folder of its own:

```sh
mkdir -p /tmp/sl-bin && cp target/release/snowlearner /tmp/sl-bin/
SNOWLEARNER_BIN_DIR=/tmp/sl-bin SNOWLEARNER_HOME=/tmp/sl SNOWLEARNER_DOWNLOAD_BASE=http://127.0.0.1:8000 \
  /tmp/sl-bin/snowlearner 2> trace.log
```

`SNOWLEARNER_BIN_DIR` says where the installer puts the program, as in `install.sh`. On Windows the
installer's folder is `%LOCALAPPDATA%\Programs\snowlearner`; to try it without touching the installed app,
start the build from `<folder>\Programs\snowlearner\snowlearner.exe` with `LOCALAPPDATA` set to
`<folder>` for that process only. Both are read from the environment, never from the network.

How it runs, in `src/control/self_update.rs`:

1. The download goes to `snowlearner.part` beside the program, with the archive's `.sha256` read first; the
   program comes out of the archive as `snowlearner.new`. Any failure removes both.
2. With no lesson, panel or word card open, two renames put it in place: `snowlearner` becomes
   `snowlearner.previous` and `snowlearner.new` becomes `snowlearner` (`.exe` on Windows, where a running
   program can be renamed but not overwritten). The app starts `snowlearner.previous finish-update --port
   <ipc_port> --mode <mode>`, a hidden command, and closes.
3. That helper waits for the app's port to be free, starts the new program with `--mode <mode>`, and waits for
   it to answer `ping` on the port and still run 5 seconds later. If it does not within 60 seconds, the helper
   stops it, puts `snowlearner.previous` back in its place, removes the new program and starts the previous one
   with the hidden `--update-failed`, which makes it check again at once and show the failure on its notice.
4. A copy that finds `snowlearner.previous` beside it removes it 95 seconds after it starts, once the helper
   cannot need it.

The helper and the new version start with no window of their own on Windows (`CREATE_NO_WINDOW`), so no
console shows. `trace.log`, or `snowlearner.log` on Windows, gets the `update:` lines. The archives are read by
a few lines of code that take one known file out of the release's own `tar -czf` and `7z a` archives;
`flate2` and `ring`, already built in for `ureq`, unpack and hash them.

On Windows, read `Get-MpThreatDetection` and the `Microsoft-Windows-Windows Defender/Operational` event log
before and after a run: the renames of a running program and the helper are what Defender could object to.
On 2026-12-14 (definitions 1.465.89.0), an update from 0.1.118 to 0.1.119, a wrong SHA-256 and a new
program that exits at once added no detection and no event.

## Clips

`scripts/render-docs.sh` draws every frame from the real scene with a fixed seed, so the frames are the
same on every machine and every run. Two things are not, and the bytes of a clip depend on them (#616):

- **The encoder.** ImageMagick and each libwebp version pack the same frames into different bytes
  (Debian bookworm's ffmpeg 5.1 draws the same pixels but writes other bytes for every clip). So the
  script pins one: the static ffmpeg n8.0.1-48-g0592be14ff, the build the `static-ffmpeg` Python
  package installs, downloaded once from a fixed commit of `zackees/ffmpeg_bins` (142 MB), checked by
  SHA-256 and cached in `~/.cache/snowlearner/ffmpeg-n8.0.1/` (#644). It needs Linux x86_64 (WSL and
  a container count), `curl` and `unzip`. Elsewhere, `FFMPEG=/path/to/ffmpeg` picks another ffmpeg
  with libwebp; its clips are fine to look at but will not match the committed bytes, so do not
  commit them.
- **The overlay backdrop.** Chromium draws the fonts of `scripts/docs-backdrop.html` differently on
  each machine, so the page is rendered once to the committed `scripts/docs-backdrop.png` (Chromium
  156 on Debian bookworm, `fonts-dejavu-core`) and the overlay clip uses that PNG. After a change to
  the page, run `scripts/render-docs.sh backdrop` and commit the new PNG with the clip. It needs
  Chromium; in a container, Chromium may also need `--no-sandbox` (a wrapper script named `chromium`
  first in `PATH`). `BACKDROP_PNG` still picks another backdrop for a one-off.

A clip goes stale when a scene change touches what it shows, even through the random numbers: most
actors share the scene's one seeded generator, so a new draw moves the stars and snowflakes after it.
The check, on a clean tree: `scripts/render-docs.sh && git status --short docs/img`. The files it lists
are the clips your change touched (or that were already stale); a second run changes nothing more. A
machine without Rust passes a Linux release binary built elsewhere (`cargo build --release
--no-default-features` is enough for the clips) as `SNOWLEARNER_BIN`.

There is no CI job for it: `ci.yml` runs only by hand, so a job would be the same command on
someone's click, plus a release build and the 142 MB download each run.

## Commands

```sh
make test               # unit + binary tests
make test-speech        # real speech recognition end-to-end (needs model + espeak-ng)
make test-windows       # orb and cards on top, keyboard kept, on a headless GNOME (needs mutter, zenity, xprop, xdotool)
make lint               # rustfmt --check + clippy -D warnings (all feature sets)
gh workflow run release --ref <branch>  # build the three OS archives and the release text as artifacts, without publishing
cargo run -- release-notes  # the text of this version's GitHub release
scripts/render-docs.sh  # re-render the README clips (animated WebP) from the real scene
cargo test --release --lib -- --ignored --nocapture fill_times step_costs  # how fast the screen fills, what a frame costs
scripts/evidence.sh owl-lesson /tmp/owl.gif  # a staged scenario as a GIF + what the arrows did (PR evidence)
```

See [`CLAUDE.md`](../CLAUDE.md) for layout and conventions and [`docs/specs`](specs) for specs.
