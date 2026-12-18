//! Subcommand implementations.

use super::{AudioAction, Cli, Cmd, ConfigAction, ModelAction, RunArgs, ShortcutAction, SkillAction, VoicesAction};
use crate::app::flashcard;
use crate::app::platform::{self, Session};
use crate::app::release_notes::{ReleaseNotes, Version};
use crate::config::level::Commitment;
use crate::config::paths::Paths;
use crate::config::settings::{MODELS, Settings};
use crate::control::{
    console, gnome,
    ipc::{self, Command},
    notice,
};
use crate::lang::{Native, T};
use crate::learn::deck::Deck;
use crate::learn::glossary::Glossary;
use crate::learn::picker::Mode;
use crate::render::{canvas::Canvas, png_out};
use crate::scene::Scene;
use crate::scene::hud::{Caption, Status};
use crate::speech::remote::SttEngine;
use crate::store::history::History;
use anyhow::{Context, Result, bail};
use chrono::{Local, NaiveDate};
use std::collections::HashMap;
use std::io::{Read, Write};

pub fn dispatch(cli: Cli) -> Result<()> {
    // Before the config: the update's helper must not stop on it (#576).
    if let Some(Cmd::FinishUpdate { port }) = cli.command {
        return finish_update(port, &cli.run);
    }
    let paths = Paths::resolve()?;
    // `setup --lang es --native en` switches both at once: check them together.
    let setup_lang = match &cli.command {
        Some(Cmd::Setup { lang, .. }) => lang.clone(),
        _ => None,
    };
    let settings = load_settings(&paths, &cli.run, setup_lang.as_deref())?;
    match cli.command.unwrap_or(Cmd::Run) {
        Cmd::Run => run(settings, paths, cli.run.level, cli.run.update_failed),
        Cmd::Setup { lang, no_model } => setup(settings, &paths, lang.as_deref(), cli.run.native.is_some(), no_model),
        Cmd::Say => remote(&settings, Command::Challenge),
        Cmd::Summary => remote(&settings, Command::Summary),
        Cmd::Quit => remote(&settings, Command::Quit),
        Cmd::Menu => remote(&settings, Command::Menu),
        Cmd::Shortcuts { action } => shortcuts(&settings, action),
        Cmd::Pause => remote(&settings, Command::Pause),
        Cmd::Grab => remote(&settings, Command::Grab),
        Cmd::Assist => remote(&settings, Command::Assist),
        Cmd::Ambient { words: false } => remote(&settings, Command::Ambient),
        Cmd::Ambient { words: true } => heard_words(&settings, &paths),
        Cmd::Flashcard => remote(&settings, Command::Flashcard),
        Cmd::Progress { print: false } if remote(&settings, Command::Progress).is_ok() => Ok(()),
        Cmd::Progress { .. } => progress(&settings, &paths),
        Cmd::Report { date, speak, answers } => report(&settings, &paths, date.as_deref(), speak, answers),
        Cmd::Decks => decks(&settings, &paths),
        Cmd::Pack { action } => super::pack::run(&settings, &paths, action),
        Cmd::Skill { action: SkillAction::Install { dir } } => super::skill::install(&settings, dir.as_deref()),
        Cmd::Config { action: ConfigAction::Init { force } } => {
            let file = paths.config_file();
            Settings::write_default(&file, force)?;
            println!("wrote {}", file.display());
            Ok(())
        }
        Cmd::Config { action: ConfigAction::Path } => {
            println!("config   {}", paths.config_file().display());
            println!("decks    {}", paths.decks_dir().display());
            println!("history  {}", paths.db_file().display());
            println!("models   {}", paths.models_dir().display());
            println!("log      {}", paths.log_file().display());
            Ok(())
        }
        Cmd::Model { action: ModelAction::Download { name } } => {
            download_model(&paths, name.as_deref().unwrap_or(&settings.model))
        }
        Cmd::Model { action: ModelAction::Path } => {
            let p = paths.model_file(&settings.model);
            println!("{} ({})", p.display(), if p.exists() { "present" } else { "missing" });
            Ok(())
        }
        Cmd::Model { action: ModelAction::Bench { wav } } => bench_model(&settings, &paths, wav.as_deref()),
        Cmd::FinishUpdate { port } => finish_update(port, &cli.run),
        Cmd::ReleaseNotes => {
            print!("{}", ReleaseNotes::built_in().release_text(Version::running())?);
            Ok(())
        }
        Cmd::Doctor => doctor(&settings, &paths),
        Cmd::Audio { action } => audio(&settings, &paths, action),
        Cmd::Voices { action } => voices(&settings, action),
        Cmd::Snapshot { out, seconds, width, height, scale, overlay, caption, seed, scenario, frames, fps } => {
            let shot = Shot { seconds, width, height, scale, overlay, caption, seed, scenario, frames, fps };
            snapshot(&settings, &paths, &out, shot, cli.run.level)
        }
    }
}

fn load_settings(paths: &Paths, run: &RunArgs, setup_lang: Option<&str>) -> Result<Settings> {
    let mut s = Settings::load(&paths.config_file())?;
    if let Some(m) = run.mode {
        s.mode = m;
    }
    if let Some(l) = run.level {
        s.commitment = l;
    }
    if let Some(lang) = run.learning.as_deref().or(setup_lang) {
        s.learning = lang.to_string();
    }
    if let Some(n) = &run.native {
        s.native = Native::parse(n).with_context(|| format!("--native must be pt-BR or en, got {n:?}"))?;
    }
    s.validate()?;
    Ok(s)
}

/// Starts the app, unless one is already running: that one opens its panel,
/// and this start ends before touching the log the running app writes to.
fn run(settings: Settings, paths: Paths, level: Option<Commitment>, update_failed: bool) -> Result<()> {
    let native = settings.native;
    if ipc::send(settings.ipc_port, Command::Menu).is_ok() {
        println!("{}", T::AlreadyRunning.get(native));
        return Ok(());
    }
    let released = console::release_own_console(&paths.log_file());
    let result = crate::app::run(settings, paths, level, update_failed);
    if let (true, Err(e)) = (released, &result) {
        notice::error(T::StartFailed.get(native), &format!("{e:#}"));
    }
    result
}

/// The helper of an update (#576), in the mode the app was in.
fn finish_update(port: u16, run: &RunArgs) -> Result<()> {
    let mode = crate::control::self_update::mode_arg(run.mode.unwrap_or_default());
    crate::control::self_update::finish(port, &mode).map(|_| ())
}

fn remote(settings: &Settings, cmd: Command) -> Result<()> {
    ipc::send(settings.ipc_port, cmd)
}

fn shortcuts(settings: &Settings, action: ShortcutAction) -> Result<()> {
    if !gnome::available() {
        bail!(
            "automatic shortcuts are only supported on GNOME; bind these commands in your desktop's keyboard settings: {} say / summary / menu",
            std::env::current_exe()?.display()
        );
    }
    match action {
        ShortcutAction::Install => {
            let exe = std::env::current_exe()?.canonicalize()?.display().to_string();
            let list = shortcut_list(settings);
            gnome::install(&exe, &list)?;
            for s in &list {
                println!("  {:<12} → {exe} {}", s.keys, s.id);
            }
            println!("GNOME shortcuts installed (remove with `snowlearner shortcuts remove`).");
        }
        ShortcutAction::Remove => println!("removed {} snowlearner shortcut(s)", gnome::remove()?),
    }
    Ok(())
}

pub(crate) fn shortcut_list(settings: &Settings) -> [gnome::Shortcut; 8] {
    [
        gnome::Shortcut { id: "say", name: "Snowlearner: praticar", keys: settings.hotkey_challenge.clone() },
        gnome::Shortcut { id: "summary", name: "Snowlearner: resumo", keys: settings.hotkey_summary.clone() },
        gnome::Shortcut { id: "menu", name: "Snowlearner: painel", keys: settings.hotkey_menu.clone() },
        gnome::Shortcut { id: "grab", name: "Snowlearner: mão mágica", keys: settings.hotkey_grab.clone() },
        gnome::Shortcut { id: "assist", name: "Snowlearner: ajuda", keys: settings.hotkey_assist.clone() },
        gnome::Shortcut { id: "progress", name: "Snowlearner: progresso", keys: settings.hotkey_progress.clone() },
        gnome::Shortcut { id: "ambient", name: "Snowlearner: escutar", keys: settings.hotkey_ambient.clone() },
        gnome::Shortcut { id: "flashcard", name: "Snowlearner: carta", keys: settings.hotkey_flashcard.clone() },
    ]
}

/// Everything a first start needs, each step idempotent and non-fatal: a
/// missing network or desktop feature is reported, not an abort.
fn setup(mut settings: Settings, paths: &Paths, lang: Option<&str>, native: bool, no_model: bool) -> Result<()> {
    let file = paths.config_file();
    if let Some(lang) = lang {
        settings.learning = lang.to_string();
    }
    Deck::load(&settings.learning, settings.native, &paths.decks_dir())
        .with_context(|| format!("--lang {}", settings.learning))?;
    if lang.is_some() || native || !file.exists() {
        settings.save(&file)?;
        println!("✓ configuração    {} (aprendendo: {})", file.display(), settings.learning);
    } else {
        println!("✓ configuração    {} (mantida)", file.display());
    }

    if no_model || !cfg!(feature = "stt") {
        println!("- reconhecimento  pulado: você confirma as frases com {}", settings.hotkey_challenge);
    } else if let Err(e) = download_model(paths, &settings.model) {
        println!("! reconhecimento  não baixou ({e:#}); tente de novo: snowlearner model download");
    } else {
        println!("✓ reconhecimento  modelo {} pronto (offline)", settings.model);
    }

    let exe_path = crate::config::paths::plain(std::env::current_exe()?.canonicalize()?);
    let exe = exe_path.display().to_string();
    if gnome::available() {
        match gnome::install(&exe, &shortcut_list(&settings)) {
            Ok(()) => println!(
                "✓ atalhos         GNOME: {} praticar, {} progresso",
                settings.hotkey_challenge, settings.hotkey_progress
            ),
            Err(e) => println!("! atalhos         não registrados ({e:#})"),
        }
    } else if platform::Session::detect().global_hotkeys() {
        println!("✓ atalhos         {} praticar, {} progresso", settings.hotkey_challenge, settings.hotkey_progress);
    } else {
        println!("! atalhos         configure no seu desktop: `snowlearner doctor` mostra como");
    }

    #[cfg(windows)]
    match write_ico(&exe_path) {
        Ok(f) => println!("✓ ícone           {}", f.display()),
        Err(e) => println!("! ícone           não gravado ({e:#})"),
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use crate::control::launcher;
        let icon = match write_menu_icon(paths) {
            Ok(f) => f.display().to_string(),
            Err(e) => {
                println!("! ícone           não gravado ({e:#})");
                launcher::FALLBACK_ICON.to_string()
            }
        };
        match launcher::applications_dir().map(|d| launcher::install(&exe, &icon, &d)) {
            Some(Ok(f)) => println!("✓ menu de apps    {}", f.display()),
            Some(Err(e)) => println!("! menu de apps    {e:#}"),
            None => {}
        }
    }

    println!("\nPronto! Abra o Snowlearner pelo menu de apps ou rode: snowlearner");
    println!("Você começa pelas primeiras palavras; veja seu progresso com {}.", settings.hotkey_progress);
    Ok(())
}

/// The mage as an `.ico` next to the executable, where `install.ps1` points
/// the Start menu shortcut. Rewritten on every `setup`, so a new mage reaches the menu.
#[cfg(windows)]
fn write_ico(exe: &std::path::Path) -> Result<std::path::PathBuf> {
    use crate::render::icon;
    let file = exe.parent().context("the executable has no folder")?.join(icon::ICO_FILE);
    let bytes = icon::ico(&crate::scene::mage::portrait(), &icon::ICO_SCALES)?;
    std::fs::write(&file, bytes).with_context(|| format!("writing {}", file.display()))?;
    Ok(file)
}

/// The mage as a PNG for the app menu entry, rewritten on every `setup`.
#[cfg(all(unix, not(target_os = "macos")))]
fn write_menu_icon(paths: &Paths) -> Result<std::path::PathBuf> {
    let file = paths.menu_icon_file();
    png_out::write(&crate::scene::mage::portrait(), crate::render::icon::PNG_SCALE, &file)?;
    Ok(file)
}

fn voices(settings: &Settings, action: VoicesAction) -> Result<()> {
    let voice = settings.voice();
    match action {
        VoicesAction::List { lang } => {
            let lang = lang.unwrap_or_else(|| settings.learning.clone());
            let list = voice.voices(&lang)?;
            println!("{} · {lang}: {} voice(s)", voice.describe(), list.len());
            for v in list {
                println!("  {v}");
            }
        }
        VoicesAction::Test { lang, voice: name, text } => {
            let lang = lang.unwrap_or_else(|| settings.learning.clone());
            let configured = if settings.native.is(&lang) { &settings.voice_native } else { &settings.voice_learning };
            let name = name.unwrap_or_else(|| configured.clone());
            let text = text.unwrap_or_else(|| crate::speech::voices::sample_text(&lang).to_string());
            println!("{} · {lang} · {}", voice.describe(), if name.is_empty() { "automatic voice" } else { &name });
            voice.speak(&text, &lang, &name, crate::speech::tts::Speed::Normal)?;
        }
    }
    Ok(())
}

#[cfg(feature = "audio")]
fn audio(settings: &Settings, paths: &Paths, action: AudioAction) -> Result<()> {
    use crate::speech::audio;
    let mark = |name: &str, chosen: &str| if name == chosen { "*" } else { " " };
    match action {
        AudioAction::Mics => {
            println!("microphones from {} (* = configured; empty config = system default):", audio::host_name());
            for m in audio::input_names() {
                println!(" {} {m}", mark(&m, &settings.mic));
            }
        }
        AudioAction::Speakers => {
            println!("speakers from {} (* = configured; empty config = system default):", audio::host_name());
            for m in audio::output_names() {
                println!(" {} {m}", mark(&m, &settings.speaker));
            }
        }
        AudioAction::TestMic => test_mic(settings, paths)?,
    }
    Ok(())
}

#[cfg(not(feature = "audio"))]
fn audio(_: &Settings, _: &Paths, _: AudioAction) -> Result<()> {
    bail!("this build has no audio support (build with the default features)")
}

#[cfg(feature = "stt")]
fn test_mic(settings: &Settings, paths: &Paths) -> Result<()> {
    use crate::speech::endpoint::ListenPlan;
    use std::sync::atomic::AtomicBool;
    let mic = if settings.mic.is_empty() { "system default".to_string() } else { settings.mic.clone() };
    println!("Mic: {mic}. Say something in {} (you have ~6 s to start)...", settings.learning);
    let stop = AtomicBool::new(false);
    let plan = ListenPlan { think: 6.0, expected: 3.0 };
    let rec = crate::speech::mic::record(plan, &settings.mic, None, &stop, |level, speaking| {
        let bars = ((level.sqrt() * 2.2).clamp(0.0, 1.0) * 30.0) as usize;
        print!("\r  [{:<30}] {}", "#".repeat(bars), if speaking { "speaking " } else { "listening" });
        std::io::stdout().flush().ok();
    })?;
    println!();
    if !rec.heard_speech {
        println!("No speech detected. Check the mic and its volume, or pick another: `snowlearner audio mics`.");
        return Ok(());
    }
    use crate::speech::transcriber::Transcriber;
    let text = match settings.remote_stt() {
        Some(server) => {
            println!("Sending it to {}...", server.endpoint());
            server.pass(&rec.samples, &settings.learning, None)?
        }
        None => {
            let recognizer = crate::speech::stt::Recognizer::load(&paths.model_file(&settings.model))?;
            recognizer.transcribe(&rec.samples, &settings.learning, None)?
        }
    };
    println!("Heard: \"{text}\"");
    Ok(())
}

#[cfg(all(feature = "audio", not(feature = "stt")))]
fn test_mic(_: &Settings, _: &Paths) -> Result<()> {
    bail!("this build has no speech recognition")
}

/// Times the speech model the way lessons run it, then with other thread counts
/// and narrower encoder windows, so a slow machine shows where the time goes.
#[cfg(feature = "stt")]
fn bench_model(settings: &Settings, paths: &Paths, wav: Option<&std::path::Path>) -> Result<()> {
    use crate::speech::bench;
    use crate::speech::resample::{WHISPER_RATE, resample};
    use crate::speech::stt::{self, Recognizer};
    use std::time::Instant;
    let (samples, source) = match wav {
        Some(path) => {
            let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
            let (mono, rate) = crate::speech::audio::decode_wav(&bytes)?;
            (resample(&mono, rate, WHISPER_RATE), path.display().to_string())
        }
        None => (bench::clip(), "built-in clip".to_string()),
    };
    let model = paths.model_file(&settings.model);
    let started = Instant::now();
    let recognizer = Recognizer::load(&model)?;
    let loaded = started.elapsed().as_secs_f32();
    let cores = std::thread::available_parallelism().map(|n| n.get() as i32).unwrap_or(1);
    let seconds = samples.len() as f32 / WHISPER_RATE as f32;
    println!("snowlearner {}, whisper.cpp {}", env!("CARGO_PKG_VERSION"), stt::engine_version());
    println!("model    {} at {} (loaded in {loaded:.2} s)", settings.model, model.display());
    println!("cpu      {cores} threads available, lessons use {}", stt::lesson_threads());
    println!("engine   {}", stt::system_info());
    println!("audio    {source}, {seconds:.1} s, language {}", settings.learning);
    println!();
    println!("threads  window    time     heard");
    // What whisper gets is longer than the clip: the lead-in and the padding count too.
    let padded = crate::speech::transcriber::prepare(&samples).len() as f32 / WHISPER_RATE as f32;
    for pass in bench::passes(stt::lesson_threads(), cores, padded) {
        let started = Instant::now();
        let heard = recognizer.transcribe_as(&samples, &settings.learning, pass)?;
        let took = started.elapsed().as_secs_f32();
        println!("{:>7}  {:>4.1} s  {took:>6.2} s  {heard:?}", pass.threads, pass.window_seconds());
    }
    let pairs = bench::pairs(stt::lesson_threads(), cores);
    if !pairs.is_empty() {
        println!();
        println!("two passes at once (a lesson's plain and hinted pass, if run together)");
        println!("threads     first    second      both  heard");
    }
    let lang = settings.learning.as_str();
    let run = |threads: i32| {
        let started = Instant::now();
        let heard = recognizer.transcribe_as(&samples, lang, bench::Pass { threads, audio_ctx: 0 });
        (heard, started.elapsed().as_secs_f32())
    };
    for (a, b) in pairs {
        let started = Instant::now();
        let ((first, t1), (second, t2)) = std::thread::scope(|s| {
            let other = s.spawn(|| run(b));
            let mine = run(a);
            (mine, other.join().expect("a bench pass crashed"))
        });
        let both = started.elapsed().as_secs_f32();
        let (first, second) = (first?, second?);
        println!("{a:>3} + {b:<3}  {t1:>6.2} s  {t2:>6.2} s  {both:>6.2} s  {first:?} / {second:?}");
    }
    Ok(())
}

#[cfg(not(feature = "stt"))]
fn bench_model(_: &Settings, _: &Paths, _: Option<&std::path::Path>) -> Result<()> {
    bail!("this build has no speech recognition")
}

fn parse_day(date: Option<&str>) -> Result<NaiveDate> {
    match date {
        None => Ok(Local::now().date_naive()),
        Some(d) => {
            NaiveDate::parse_from_str(d, "%Y-%m-%d").with_context(|| format!("--date must be YYYY-MM-DD, got {d:?}"))
        }
    }
}

fn report(settings: &Settings, paths: &Paths, date: Option<&str>, speak: bool, answers: bool) -> Result<()> {
    let day = parse_day(date)?;
    let history = History::open(&paths.db_file())?;
    if answers {
        return report_answers(settings, paths, &history, day);
    }
    let n = settings.native;
    let rows = history.day_summary(&settings.learning, day)?;
    println!("{}", T::ReportTitle.fill(n, &[&day.format(T::ReportDate.get(n)), &settings.learning]));
    if rows.is_empty() {
        println!("{}", T::ReportNone.get(n));
        return Ok(());
    }
    for r in &rows {
        let mark = if r.successes > 0 { "✓" } else { "✗" };
        println!("{}", T::ReportRow.fill(n, &[&mark, &r.say, &r.meaning, &r.successes, &r.attempts]));
    }
    let learned = rows.iter().filter(|r| r.successes > 0).count();
    println!("{}", T::ReportLearned.fill(n, &[&learned, &rows.len()]));
    if speak {
        let tts = settings.voice();
        tts.speak(
            &T::RecapMany.fill(settings.native, &[&learned]),
            settings.native.code(),
            &settings.voice_native,
            crate::speech::tts::Speed::Normal,
        )?;
        for r in rows.iter().filter(|r| r.successes > 0) {
            tts.speak(
                &r.say,
                &settings.learning,
                &settings.voice_learning,
                crate::app::lesson::target_speed(&settings.max_level),
            )?;
        }
    }
    Ok(())
}

/// `ambient --words` (#462): the words heard on the computer, the most heard
/// first, without those already known from the lessons. One heard only once
/// is apart: the recognizer may have made it up. Each comes with its meaning
/// (#463), or says it has none.
fn heard_words(settings: &Settings, paths: &Paths) -> Result<()> {
    use crate::learn::heard::{known_words, knows};
    let n = settings.native;
    let deck = settings.deck(&paths.decks_dir())?;
    let history = History::open(&paths.db_file())?;
    let glossary = Glossary::new(&deck.phrases, &deck.language, n);
    let known = known_words(&deck.phrases, &history.stats(&deck.language, Local::now().date_naive())?, &glossary);
    let heard = history.heard_words(&deck.language)?;
    if heard.is_empty() {
        println!("{}", T::AmbientWordsNone.fill(n, &[&settings.hotkey_ambient]));
        return Ok(());
    }
    let (learned, new): (Vec<_>, Vec<_>) = heard.into_iter().partition(|w| knows(&known, &w.word));
    let (once, often): (Vec<_>, Vec<_>) = new.into_iter().partition(|w| w.count == 1);
    let language = crate::lang::text::language_name(n, &deck.language);
    println!("{}", T::AmbientWordsTitle.fill(n, &[&language, &(once.len() + often.len())]));
    let words: Vec<&str> = often.iter().chain(&once).map(|w| w.word.as_str()).collect();
    let (meanings, failure) = meanings_of(&words, &glossary, &deck.language, settings);
    let meaning = |word: &str| meanings.get(word).cloned().unwrap_or_else(|| T::AmbientWordsNoMeaning.get(n).into());
    let when = |t: &chrono::DateTime<Local>| t.format("%Y-%m-%d %H:%M").to_string();
    for w in &often {
        println!(
            "  {:>4}  {:<18} {:<32} {} → {}",
            w.count,
            w.word,
            meaning(&w.word),
            when(&w.first_at),
            when(&w.last_at)
        );
    }
    if !once.is_empty() {
        println!("{}", T::AmbientWordsOnce.get(n));
        for w in &once {
            println!("  {:>4}  {:<18} {:<32} {}", w.count, w.word, meaning(&w.word), when(&w.first_at));
        }
    }
    if let Some(e) = failure {
        println!("{}", T::AmbientWordsServerFailed.fill(n, &[&format!("{e:#}")]));
    }
    if !learned.is_empty() {
        println!("{}", T::AmbientWordsKnown.fill(n, &[&learned.len()]));
    }
    if glossary.has_list() {
        println!("{}", T::AmbientWordsCredit.get(n));
    }
    Ok(())
}

/// The meaning of each of `words` that has one. The learner's translation server, when there is one, is asked
/// about the rest, once; if it fails they stay without a meaning and the error
/// comes back.
fn meanings_of(
    words: &[&str],
    glossary: &Glossary,
    language: &str,
    settings: &Settings,
) -> (HashMap<String, String>, Option<anyhow::Error>) {
    let mut meanings = HashMap::new();
    let mut unknown = Vec::new();
    for word in words {
        match glossary.look_up(word) {
            Some(meaning) => {
                meanings.insert(word.to_string(), meaning.to_string());
            }
            None => unknown.push(*word),
        }
    }
    let Some(server) = settings.translator() else { return (meanings, None) };
    match server.meanings(&unknown, language, settings.native.code()) {
        Ok(found) => {
            meanings.extend(unknown.iter().zip(found).filter_map(|(word, m)| Some((word.to_string(), m?))));
            (meanings, None)
        }
        Err(e) => (meanings, Some(e)),
    }
}

/// `part` of `whole` as a whole percentage (0 when there is no whole).
fn percent(part: usize, whole: usize) -> usize {
    (part * 100 + whole / 2).checked_div(whole).unwrap_or(0)
}

/// `report --answers` (#333): one line per answer on `day`, with its box
/// move and why it came rebuilt from the whole history, then how the day went.
fn report_answers(settings: &Settings, paths: &Paths, history: &History, day: NaiveDate) -> Result<()> {
    use crate::learn::schedule::{self, Reason};
    let n = settings.native;
    println!("{}", T::ReportAnswersTitle.fill(n, &[&day.format(T::ReportDate.get(n)), &settings.learning]));
    let upto: Vec<_> = history.answers(&settings.learning)?.into_iter().filter(|a| a.day <= day).collect();
    let (rows, log): (Vec<usize>, Vec<_>) =
        upto.iter().enumerate().filter_map(|(i, a)| Some((i, a.question()?))).unzip();
    // A question reworded since keeps its answers (#331), as in the app.
    let deck = settings.deck(&paths.decks_dir()).ok();
    let log = match &deck {
        Some(deck) => schedule::current_asks(log, &deck.phrases),
        None => log,
    };
    let max_tries = crate::app::lesson::MAX_TRIES;
    let steps: std::collections::HashMap<usize, schedule::Step> =
        rows.into_iter().zip(schedule::steps(&log, settings.answer, max_tries)).collect();
    let cards = schedule::cards(&log, settings.answer, max_tries);
    let today: Vec<(usize, _)> = upto.iter().enumerate().filter(|(_, a)| a.day == day).collect();
    if today.is_empty() {
        println!("{}", T::ReportNoAnswers.get(n));
        return Ok(());
    }
    let mut previous: Option<chrono::DateTime<Local>> = None;
    for &(i, a) in &today {
        let mut parts: Vec<String> = Vec::new();
        if let Some(mode) = a.how.mode {
            parts.push(if mode == Mode::Recall { T::TagRecall } else { T::TagRepeat }.get(n).to_string());
        }
        parts.push(T::ReportTry.fill(n, &[&a.how.try_number]));
        parts.push(match (a.success, a.how.tier) {
            (true, Some(tier)) => format!("✓ {}", tier.label(n)),
            (true, None) => "✓".to_string(),
            (false, _) => "✗".to_string(),
        });
        if let Some(step) = steps.get(&i) {
            parts.push(match step.after {
                Some(after) => T::ReportBoxMove.fill(n, &[&step.before, &after]),
                None => T::ReportBox.fill(n, &[&step.before]),
            });
            if let Some(why) = step.reason {
                let why = match why {
                    Reason::Missed => T::ReportWhyMissed,
                    Reason::Due => T::ReportWhyDue,
                    Reason::New => T::ReportWhyNew,
                    Reason::Extra => T::ReportWhyExtra,
                };
                parts.push(why.get(n).to_string());
            }
        }
        if let Some(turn) = &a.how.dialogue {
            parts.push(T::ReportDialogue.fill(n, &[turn]));
        }
        if let Some(ms) = a.how.onset_ms {
            parts.push(T::ReportOnset.fill(n, &[&format!("{:.1}", ms as f32 / 1000.0)]));
        }
        if let Some(prev) = previous {
            let gap = (a.at - prev).num_seconds().max(0);
            parts.push(if gap < 120 {
                T::ReportGapSeconds.fill(n, &[&gap])
            } else {
                T::ReportGapMinutes.fill(n, &[&(gap / 60)])
            });
        }
        previous = Some(a.at);
        let what = a.how.ask.as_deref().unwrap_or(&a.say);
        println!("  {}  {what}  · {}", a.at.format("%H:%M:%S"), parts.join(" · "));
    }
    // Each question asked counts once, at its first try.
    let (mut asked, mut extra, mut first_right) = (0, 0, 0);
    for &(i, a) in &today {
        let Some(why) = steps.get(&i).and_then(|s| s.reason) else { continue };
        asked += 1;
        extra += usize::from(why == Reason::Extra);
        first_right += usize::from(a.success);
    }
    let recall = today.iter().filter(|(_, a)| a.how.mode == Some(Mode::Recall)).count();
    println!("{}", T::ReportExtraShare.fill(n, &[&percent(extra, asked), &extra, &asked]));
    println!("{}", T::ReportFirstTry.fill(n, &[&percent(first_right, asked), &first_right, &asked]));
    println!("{}", T::ReportRecallShare.fill(n, &[&percent(recall, today.len()), &recall, &today.len()]));
    // Counted as the app counts them: the questions in the learner's topics and level.
    let learning = match &deck {
        Some(deck) => deck
            .selection(&settings.topics, &settings.max_level)
            .into_iter()
            .filter(|&i| deck.phrases[i].ask.is_some() && schedule::card_of(&cards, &deck.phrases[i]).is_learning())
            .count(),
        None => cards.values().filter(|c| c.is_learning()).count(),
    };
    let new = schedule::new_today(&cards, day);
    println!(
        "{}",
        T::ReportSlots.fill(n, &[&new, &schedule::NEW_PER_DAY, &learning, &crate::learn::path::LEARNING_SLOTS])
    );
    Ok(())
}

fn progress(settings: &Settings, paths: &Paths) -> Result<()> {
    let deck = settings.deck(&paths.decks_dir())?;
    let history = History::open(&paths.db_file())?;
    let stats = history.stats(&deck.language, Local::now().date_naive())?;
    let selection = deck.selection(&settings.topics, &settings.max_level);
    let today = Local::now().date_naive();
    let streak = crate::learn::streak::streak(&history.success_days(&deck.language)?, today);
    let mut report = crate::learn::progress::progress(&deck.phrases, &selection, &stats).with_streak(streak);
    if settings.exercise.asks_questions() {
        let log = crate::learn::schedule::current_asks(history.question_log(&deck.language)?, &deck.phrases);
        let cards = crate::learn::schedule::cards(&log, settings.answer, crate::app::lesson::MAX_TRIES);
        let dialogue_cards = crate::learn::schedule::cards(
            &history.dialogue_log(&deck.language)?,
            crate::learn::deck::Answer::All,
            crate::app::lesson::MAX_TRIES,
        );
        let questions: Vec<usize> = selection.iter().copied().filter(|&i| deck.phrases[i].ask.is_some()).collect();
        let dialogues = crate::learn::dialogue::standings(
            &deck.dialogues,
            &deck.phrases,
            &questions,
            &cards,
            &dialogue_cards,
            &settings.max_level,
        );
        report = report.with_questions(&deck.phrases, &selection, &cards).with_dialogues(dialogues);
    }
    print!("{}", report.render_text(&deck.language_name, settings.native));
    Ok(())
}

fn decks(settings: &Settings, paths: &Paths) -> Result<()> {
    let deck = settings.deck(&paths.decks_dir())?;
    println!("{} [{} → {}] {} phrases", deck.title, deck.native, deck.language, deck.phrases.len());
    for p in &deck.phrases {
        println!("  {:<32} {}", p.say, p.meaning);
    }
    Ok(())
}

fn download_model(paths: &Paths, name: &str) -> Result<()> {
    if !MODELS.contains(&name) {
        bail!("unknown model {name:?}; choose one of {MODELS:?}");
    }
    let dest = paths.model_file(name);
    if dest.exists() {
        println!("already present: {}", dest.display());
        return Ok(());
    }
    std::fs::create_dir_all(paths.models_dir())?;
    let url = format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{name}.bin");
    println!("downloading {url}");
    let resp = ureq::get(&url).call().with_context(|| format!("downloading {url}"))?;
    let total = resp.body().content_length();
    let mut reader = resp.into_body().into_with_config().limit(2_000_000_000).reader();
    let part = dest.with_extension("bin.part");
    let mut file = std::fs::File::create(&part).with_context(|| format!("creating {}", part.display()))?;
    let mut buf = vec![0u8; 1 << 16];
    let mut done: u64 = 0;
    let mut last_pct = u64::MAX;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        done += n as u64;
        if let Some(t) = total {
            let pct = done * 100 / t.max(1);
            if pct != last_pct {
                last_pct = pct;
                print!("\r  {pct:>3}%  {:.1}/{:.1} MB", done as f64 / 1e6, t as f64 / 1e6);
                std::io::stdout().flush().ok();
            }
        }
    }
    println!();
    if total.is_some_and(|t| t != done) || done < 1_000_000 {
        let _ = std::fs::remove_file(&part);
        bail!("download incomplete ({done} bytes); try again");
    }
    std::fs::rename(&part, &dest)?;
    println!("saved {}", dest.display());
    Ok(())
}

fn doctor(settings: &Settings, paths: &Paths) -> Result<()> {
    let session = Session::detect();
    let xwayland = std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty());
    let resolved = platform::resolve(settings.mode, session, xwayland);
    let ok = |b: bool| if b { "ok " } else { "!! " };
    println!("snowlearner {}", env!("CARGO_PKG_VERSION"));
    println!("{}platform      {}", ok(session != Session::Unknown), session.name());
    println!(
        "{}display       {:?} → {}{}",
        ok(true),
        settings.mode,
        if resolved.overlay { "overlay" } else { "window" },
        resolved.note.as_deref().map(|n| format!("  ({n})")).unwrap_or_default()
    );
    let hk = session.global_hotkeys();
    println!(
        "{}hotkeys       {}",
        ok(hk),
        if hk {
            format!(
                "{} practice · {} help · {} recap · {} panel · {} progress",
                settings.hotkey_challenge,
                settings.hotkey_assist,
                settings.hotkey_summary,
                settings.hotkey_menu,
                settings.hotkey_progress
            )
        } else {
            "not available here — see below".into()
        }
    );
    // Ambient speech bubbles wait until the learner is away from mouse and keyboard (#260).
    let away = crate::control::away::detect();
    let unknown = away == crate::control::away::Source::Unknown;
    println!(
        "{}away          {}{}",
        ok(!unknown),
        away.name(),
        if unknown { " — speech bubbles show as before" } else { "" }
    );
    let voice = settings.voice();
    println!(
        "{}voice (TTS)   {}{}",
        ok(voice.available()),
        voice.describe(),
        if voice.available() { "" } else { " — install speech-dispatcher/espeak-ng or set tts_engine" }
    );
    let stt_built = cfg!(feature = "stt");
    let model = paths.model_file(&settings.model);
    match settings.remote_stt() {
        // With a server the local model is neither needed nor loaded.
        Some(server) => {
            // With a key (always with Groq), asking whether it is taken also says the server answers.
            let keyed = !server.key.is_empty() || settings.stt_engine == SttEngine::Groq;
            let answers = if keyed { server.check_key() } else { server.reachable() };
            let masked = server.key.masked();
            let key = if server.key.is_empty() { String::new() } else { format!(", takes the key {masked}") };
            println!(
                "{}recognition   {} server at {}{}",
                ok(stt_built && answers.is_ok()),
                settings.stt_engine.name(),
                server.endpoint(),
                match &answers {
                    Ok(()) => format!(" (answers{key}; your answers' audio goes there)"),
                    Err(e) => format!(" — {e:#}"),
                }
            );
            if !stt_built {
                println!("              this build has no microphone support, so it is not used");
            }
        }
        None => println!(
            "{}recognition   {}",
            ok(stt_built && model.exists()),
            match (stt_built, model.exists()) {
                (false, _) => "not in this build (phrases are confirmed with the hotkey)".to_string(),
                (true, true) => format!("whisper {} at {} (local, offline)", settings.model, model.display()),
                (true, false) => format!("model missing — run `snowlearner model download` ({})", model.display()),
            }
        ),
    }
    #[cfg(feature = "stt")]
    {
        let mic =
            if settings.mic.is_empty() { crate::speech::mic::default_input_name() } else { Some(settings.mic.clone()) };
        println!(
            "{}microphone    {} ({})",
            ok(mic.is_some()),
            mic.unwrap_or_else(|| "none found".into()),
            crate::speech::audio::host_name()
        );
    }
    match settings.deck(&paths.decks_dir()) {
        Ok(d) => println!(
            "{}deck          {} ({} phrases, {} → {})",
            ok(true),
            d.title,
            d.phrases.len(),
            d.native,
            d.language
        ),
        Err(e) => println!("{}deck          {e:#}", ok(false)),
    }
    let cfg = paths.config_file();
    println!(
        "{}config        {}{}",
        ok(true),
        cfg.display(),
        if cfg.exists() { "" } else { " (defaults; `snowlearner config init`)" }
    );
    println!("{}commitment    {:?} ({})", ok(true), settings.commitment, settings.commitment.label(settings.native));
    println!("{}", super::skill::doctor_line());
    if !hk {
        let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "snowlearner".into());
        let bindings = [
            (settings.hotkey_challenge.as_str(), Command::Challenge),
            (settings.hotkey_summary.as_str(), Command::Summary),
            (settings.hotkey_menu.as_str(), Command::Menu),
            (settings.hotkey_grab.as_str(), Command::Grab),
            (settings.hotkey_progress.as_str(), Command::Progress),
            (settings.hotkey_assist.as_str(), Command::Assist),
            (settings.hotkey_ambient.as_str(), Command::Ambient),
            (settings.hotkey_flashcard.as_str(), Command::Flashcard),
            ("(any key)", Command::Pause),
        ];
        println!("\n{}", platform::shortcut_help(&exe, &bindings));
    }
    Ok(())
}

/// A scripted event in a snapshot clip: (seconds into the clip, action).
type Cue = (f32, Box<dyn Fn(&mut Scene)>);

pub struct Shot {
    pub seconds: f32,
    pub width: i32,
    pub height: i32,
    pub scale: u32,
    pub overlay: bool,
    pub caption: bool,
    pub seed: u64,
    pub scenario: super::Scenario,
    pub frames: u32,
    pub fps: u32,
}

fn lesson_caption(p: &crate::learn::deck::Phrase, native: Native, status: Status) -> Caption {
    let topic = crate::lang::text::topic(native, &p.topic);
    let repeat = T::TagRepeat.get(native);
    Caption {
        segments: p.cue.clone(),
        breaks: Vec::new(),
        question: None,
        voiced: Vec::new(),
        say: p.say.clone(),
        active: p.cue.iter().position(|s| s.is_target()),
        alts: p.alternatives(crate::learn::deck::Answer::All, native),
        counted: None,
        meaning: p.meaning.clone(),
        status,
        feedback: None,
        heard: None,
        tip: None,
        respelling: None,
        situation: None,
        footer: String::new(),
        tag: match &p.level {
            Some(l) => format!("{topic} · {l} · {repeat}"),
            None => format!("{topic} · {repeat}"),
        },
        listen: None,
    }
}

/// When the learner of the word card's clip presses what (#464).
const CARD_PRESSES: [(f32, flashcard::Button); 5] = {
    use flashcard::Button::{Flip, Knew, Missed};
    [(1.5, Flip), (3.3, Knew), (4.8, Flip), (6.6, Missed), (8.1, Flip)]
};

/// The word card as a learner who heard a few words finds it (#464): the real
/// view with the real meanings, and no history behind it.
fn staged_card(deck: &Deck, settings: &Settings) -> flashcard::FlashcardView {
    let heard = [("bridge", 12), ("went", 7), ("give up", 4), ("go", 2)].map(|(w, n)| (w.to_string(), n));
    let glossary = Glossary::new(&deck.phrases, &deck.language, settings.native);
    let cards = crate::learn::flashcards::flashcards(heard, &Default::default(), &glossary);
    let mut view = flashcard::FlashcardView::new();
    let hand = flashcard::Hand { deck: cards, log: Vec::new(), heard: true };
    view.open(hand, settings, Local::now().date_naive());
    view
}

/// A help request as the real lesson answers it (#461): a phrase asked from
/// memory, "Help" heard, the card, then the phrase said right. Its history
/// lives in memory, never in the learner's.
fn stage_assist(deck: &Deck, settings: &Settings, scene: &mut Scene, script: &mut Vec<Cue>) -> Result<()> {
    use crate::app::lesson::{Input, Lesson};
    use crate::learn::picker::Practice;
    use crate::speech::worker::SpeechEvent;
    let mut deck = deck.clone();
    let full = |p: &&crate::learn::deck::Phrase| p.respelling.is_some() && p.tip.is_some() && p.situation.is_some();
    // One the staged learner can get, or the lesson has nothing to ask (#665).
    let reachable: Vec<_> = deck.selection(&[], STAGED_LEVEL).into_iter().map(|i| &deck.phrases[i]).collect();
    let phrase =
        reachable.iter().copied().find(full).or(reachable.first().copied()).unwrap_or(&deck.phrases[0]).clone();
    let say = phrase.say.clone();
    let help = crate::speech::matcher::assist_phrases(&deck.language).first().copied().unwrap_or_default();
    deck.phrases = vec![phrase];
    deck.dialogues.clear();
    let opts = staged_options(settings, Practice::Recall, Vec::new())?;
    let mut at =
        staged_lesson(Lesson::new(deck, opts, History::open(std::path::Path::new(":memory:"))?), scene, script);
    let hear =
        |text: String| move |id| Input::Speech(SpeechEvent::Heard { id, text: text.clone(), replay_seconds: 0.0 });
    at(0.0, Box::new(|_| Input::Primary));
    at(0.8, Box::new(|id| Input::Speech(SpeechEvent::Spoken { id })));
    at(2.0, Box::new(hear(help.to_string())));
    at(4.5, Box::new(|id| Input::Speech(SpeechEvent::Spoken { id })));
    at(7.0, Box::new(hear(say)));
    tick_lesson(&mut at, 0.0, 150);
    Ok(())
}

/// Seconds of the dialogue clip the staged learner is driven for: three
/// turns and the closing line fit well inside.
const STAGED_DIALOGUE_SECONDS: f32 = 40.0;

/// A free dialogue of three questions as the real lesson plays it (#693):
/// one press, each question asked by itself after the last result, every
/// one answered right, then the closing line. The learner answers what is on
/// screen, so the clip never depends on which question the schedule picks.
/// Its history lives in memory, never in the learner's.
fn stage_dialogue(deck: &Deck, settings: &Settings, scene: &mut Scene, script: &mut Vec<Cue>) -> Result<()> {
    use crate::app::lesson::{Input, Lesson};
    use crate::learn::picker::{Exercise, Practice};
    use crate::speech::worker::{Job, SpeechEvent};
    use std::{cell::RefCell, rc::Rc};
    let mut deck = deck.clone();
    deck.dialogues.clear(); // a free dialogue: the scripted ones would come first
    let asks: Vec<_> =
        deck.selection(&[], STAGED_LEVEL).into_iter().filter(|&i| deck.phrases[i].ask.is_some()).collect();
    let topic = asks.iter().map(|&i| deck.phrases[i].topic.clone()).find(|t| t == "entrevista");
    let Some(topic) = topic.or_else(|| asks.first().map(|&i| deck.phrases[i].topic.clone())) else {
        bail!("the {} deck has no question at {STAGED_LEVEL}", deck.language)
    };
    let mut opts = staged_options(settings, Practice::Repeat, vec![topic])?;
    opts.exercise = Exercise::Dialogues;
    opts.dialogue_turns = 3;
    let lesson = Lesson::new(deck, opts, History::open(std::path::Path::new(":memory:"))?);
    lesson.attach(scene);
    // The lesson, the speech job it asked for last, what the caption showed and for how long.
    let stage = Rc::new(RefCell::new((lesson, 0u64, None::<Status>, 0.0f32)));
    let dt = 1.0 / 15.0;
    // A morning: rendered late in the day, the end-of-day recap would cover the closing line.
    let morning = Local::now().date_naive().and_hms_opt(10, 0, 0).and_then(|t| t.and_local_timezone(Local).single());
    let now = morning.unwrap_or_else(Local::now);
    for k in 0..(STAGED_DIALOGUE_SECONDS / dt) as usize {
        let stage = stage.clone();
        script.push((
            k as f32 * dt,
            Box::new(move |s: &mut Scene| {
                let (lesson, job, shown, since) = &mut *stage.borrow_mut();
                let send = |lesson: &mut Lesson, job: &mut u64, input: Input, s: &mut Scene| {
                    for j in lesson.handle(input, s) {
                        if let Job::Speak { id, .. } = j {
                            *job = id;
                        }
                    }
                };
                if k == 0 {
                    send(lesson, job, Input::Primary, s);
                }
                send(lesson, job, Input::Tick { dt, now }, s);
                let status = s.hud.caption.as_ref().map(|c| c.status);
                *since = if status == *shown { *since + dt } else { 0.0 };
                *shown = status;
                let id = *job;
                let input = match status {
                    Some(Status::Speaking) if *since >= 0.9 => Input::Speech(SpeechEvent::Spoken { id }),
                    Some(Status::Listening) if *since >= 1.4 => {
                        let text = s.hud.caption.as_ref().map(|c| c.say.clone()).unwrap_or_default();
                        Input::Speech(SpeechEvent::Heard { id, text, replay_seconds: 0.0 })
                    }
                    _ => return,
                };
                send(lesson, job, input, s);
            }),
        ));
    }
    Ok(())
}

/// The level of a staged lesson's learner.
const STAGED_LEVEL: &str = "A1";

/// A staged lesson's options: an A1 learner, nothing asked by itself.
fn staged_options(
    settings: &Settings,
    practice: crate::learn::picker::Practice,
    topics: Vec<String>,
) -> Result<crate::app::lesson::Options> {
    Ok(crate::app::lesson::Options {
        native: settings.native,
        threshold: settings.match_threshold,
        can_listen: true,
        listen_seconds: settings.listen_seconds,
        hotkey: settings.hotkey_challenge.clone(),
        hotkey_works: true,
        summary_hotkey: settings.hotkey_summary.clone(),
        assist_hotkey: Some(settings.hotkey_assist.clone()),
        summary_at: settings.summary_at()?,
        ask_every: f32::MAX,
        practice,
        exercise: crate::learn::picker::Exercise::Phrases,
        dialogue_turns: settings.dialogue_turns,
        answer: settings.answer,
        topics,
        max_level: STAGED_LEVEL.into(),
        daily_goal: settings.daily_goal,
        replay_voice: false,
    })
}

type StagedInput = Box<dyn Fn(u64) -> crate::app::lesson::Input>;

/// `lesson` on the scene, and a way to script what it hears at a time in
/// the clip; each event gets the speech job the lesson last asked for.
fn staged_lesson<'a>(
    lesson: crate::app::lesson::Lesson,
    scene: &mut Scene,
    script: &'a mut Vec<Cue>,
) -> impl FnMut(f32, StagedInput) + 'a {
    use crate::speech::worker::Job;
    use std::{cell::RefCell, rc::Rc};
    lesson.attach(scene);
    let stage = Rc::new(RefCell::new((lesson, 0u64)));
    move |t: f32, event: StagedInput| {
        let stage = stage.clone();
        script.push((
            t,
            Box::new(move |s: &mut Scene| {
                let (lesson, job) = &mut *stage.borrow_mut();
                for j in lesson.handle(event(*job), s) {
                    if let Job::Speak { id, .. } = j {
                        *job = id;
                    }
                }
            }),
        ));
    }
}

/// `frames` ticks of a 15 fps clip from `from` seconds, so the lesson's clock runs.
fn tick_lesson(at: &mut impl FnMut(f32, StagedInput), from: f32, frames: usize) {
    let tick = 1.0 / 15.0;
    for i in 0..frames {
        let now = chrono::Local::now();
        at(from + i as f32 * tick, Box::new(move |_| crate::app::lesson::Input::Tick { dt: tick, now }));
    }
}

/// The lesson set the new-lessons clip shows (#622), for a Portuguese
/// speaker learning English: checked by the same code as a real one.
const STAGED_SET: &str = r#"[pack]
id = "sre-on-call"
title = "Plantão de SRE"
language = "en"
native = "pt-BR"

[[phrase]]
topic = "plantão de sre"
level = "PRE-A1"
situation = "O celular apita de madrugada: é o alerta do plantão."
say = "Pager"
meaning = "Bipe de plantão"

[[phrase]]
topic = "plantão de sre"
level = "A1"
situation = "Você abre o painel e nada responde."
say = "The site is down"
meaning = "O site caiu"

[[phrase]]
topic = "plantão de sre"
level = "A1"
situation = "O alarme do plantão tocou e o time quer saber por quê."
say = "The pager went off"
meaning = "O bipe de plantão tocou"
"#;

/// Seconds the card of new lessons stays in the clip before "Practice now".
const STAGED_CARD_SECONDS: f32 = 1.8;

/// The new-lessons clip (#622): the card offering the staged set, its
/// "Practice now" lit, then the first lesson of the set, answered right.
fn stage_new_lessons(
    deck: &Deck,
    settings: &Settings,
    scene: &mut Scene,
    script: &mut Vec<Cue>,
) -> Result<crate::app::lessons_card::LessonsCard> {
    use crate::app::lesson::{Input, Lesson};
    use crate::app::lessons_card::{LessonsCard, Offer, summaries, topics_of};
    use crate::learn::deck::SetInfo;
    use crate::learn::picker::Practice;
    use crate::speech::worker::SpeechEvent;
    if deck.language != "en" || settings.native != crate::lang::Native::PtBr {
        bail!("the new-lessons scenario is staged for Portuguese speakers learning English");
    }
    let checked = crate::learn::pack::check(STAGED_SET, None, settings.native, deck);
    let dropped: Vec<_> = checked.findings.iter().filter(|f| f.drops_lesson()).collect();
    let Some(set) = checked.pack.filter(|_| dropped.is_empty()) else {
        bail!("the staged set no longer passes whole: {:?}", checked.findings)
    };
    let mut deck = deck.clone();
    deck.dialogues.clear();
    for mut p in set.deck.phrases {
        p.set = Some(set.id.clone());
        deck.phrases.push(p);
    }
    deck.sets.push(SetInfo { id: set.id, title: set.title });
    let sets = summaries(&deck);
    let first = deck.phrases.iter().find(|p| p.set.is_some()).map(|p| p.say.clone()).unwrap_or_default();
    let opts = staged_options(settings, Practice::Repeat, topics_of(&sets))?;
    let mut card = LessonsCard::new(Offer::New(sets));
    card.open(settings.native);
    let start = STAGED_CARD_SECONDS + 0.1;
    let mut at =
        staged_lesson(Lesson::new(deck, opts, History::open(std::path::Path::new(":memory:"))?), scene, script);
    at(start, Box::new(|_| Input::Primary));
    at(start + 0.9, Box::new(|id| Input::Speech(SpeechEvent::Spoken { id })));
    let heard = move |id| Input::Speech(SpeechEvent::Heard { id, text: first.clone(), replay_seconds: 0.0 });
    at(start + 2.4, Box::new(heard));
    tick_lesson(&mut at, 0.0, 90);
    Ok(card)
}

/// The control panel on its PROGRESSO tab (#271), drawn by the app's own
/// `Menu::draw` at the panel's size. Staged like the lesson clip: every fourth
/// question conquered and the next one in review, their phrases known, and a
/// streak of twelve days. Nothing is read from or written to the history.
/// "Minhas lições" open in the panel (#623), with three made-up sets: one
/// half learned, one just started, one turned off.
fn snapshot_my_lessons(settings: &Settings, out: &std::path::Path, scale: u32) -> Result<()> {
    use crate::app::menu::{HEIGHT, Item, Key, Menu, WIDTH};
    use crate::app::my_lessons::SetRow;
    let row = |id: &str, title: &str, on: bool, learned: usize, lessons: usize| SetRow {
        id: id.into(),
        title: title.into(),
        on,
        learned,
        lessons,
    };
    let mut menu = Menu::new(Vec::new(), Vec::new());
    menu.sets = vec![
        row("boulder", "Boulder na academia", true, 3, 10),
        row("data-interview", "Entrevista de dados", false, 0, 8),
        row("sre-on-call", "Plantão de SRE", true, 7, 12),
    ];
    menu.sel = menu.items().iter().position(|i| *i == Item::MyLessons).unwrap_or(0);
    let mut s = settings.clone();
    menu.key(Key::Enter, &mut s);
    menu.key(Key::Down, &mut s);
    let mut canvas = Canvas::new(WIDTH, HEIGHT);
    menu.draw(&mut canvas, &s, 0.0);
    png_out::write(&canvas, scale, out)?;
    println!("wrote {} ({}x{})", out.display(), WIDTH as u32 * scale, HEIGHT as u32 * scale);
    Ok(())
}

fn snapshot_progress(settings: &Settings, paths: &Paths, out: &std::path::Path, scale: u32) -> Result<()> {
    use crate::app::menu::{HEIGHT, Menu, Tab, WIDTH};
    use crate::learn::picker::PhraseStats;
    use crate::learn::schedule::{CONQUERED, Card};
    let deck = settings.deck(&paths.decks_dir())?;
    let selection = deck.selection(&settings.topics, &settings.max_level);
    let mut cards = std::collections::HashMap::new();
    let mut stats = std::collections::HashMap::new();
    for (i, p) in deck.phrases.iter().filter(|p| p.ask.is_some()).enumerate() {
        let box_index = match i % 4 {
            0 => CONQUERED,
            1 => 3,
            _ => continue,
        };
        cards.insert(p.ask.clone().unwrap_or_default(), Card { box_index, ..Default::default() });
        stats.insert(p.say.clone(), PhraseStats { successes_total: 3, ..Default::default() });
    }
    let streak = crate::learn::streak::Streak { days: 12, done_today: true };
    let report = crate::learn::progress::progress(&deck.phrases, &selection, &stats)
        .with_questions(&deck.phrases, &selection, &cards)
        .with_streak(streak);
    let languages = Deck::builtin_languages().iter().map(|l| l.to_string()).collect();
    let mut menu = Menu::new(languages, deck.topic_counts(&settings.max_level));
    menu.show(Tab::Progress);
    menu.progress = Some(report);
    let mut canvas = Canvas::new(WIDTH, HEIGHT);
    menu.draw(&mut canvas, settings, 0.0);
    png_out::write(&canvas, scale, out)?;
    println!("wrote {} ({}x{})", out.display(), WIDTH as u32 * scale, HEIGHT as u32 * scale);
    Ok(())
}

fn snapshot(
    settings: &Settings,
    paths: &Paths,
    out: &std::path::Path,
    shot: Shot,
    level: Option<crate::config::level::Commitment>,
) -> Result<()> {
    use super::Scenario;
    use crate::scene::hud::{Meter, Stats};
    let Shot { seconds, width, height, scale, overlay, caption, seed, scenario, frames, fps } = shot;
    if !(80..=4000).contains(&width) || !(60..=4000).contains(&height) {
        bail!("--width must be 80..=4000 and --height 60..=4000");
    }
    if !(1..=600).contains(&frames) || !(1..=60).contains(&fps) {
        bail!("--frames must be 1..=600 and --fps 1..=60");
    }
    if scenario == Scenario::Progress {
        return snapshot_progress(settings, paths, out, scale);
    }
    if scenario == Scenario::MyLessons {
        return snapshot_my_lessons(settings, out, scale);
    }
    let pace = level.unwrap_or(settings.commitment).pace();
    let mut scene = Scene::new(width, height, seed, pace, overlay);
    scene.set_native(settings.native);
    let deck = settings.deck(&paths.decks_dir())?;
    scene.tips = vec![T::TipHotkey.fill(settings.native, &[&settings.hotkey_challenge])];
    scene.show_orb = !overlay;
    scene.hole = (10.0, 10.0);
    let step = |scene: &mut Scene, secs: f32| {
        for _ in 0..(secs.max(0.0) * 30.0) as i32 {
            scene.step(1.0 / 30.0);
        }
    };
    step(&mut scene, seconds);
    let phrase = deck.phrases.iter().find(|p| p.situation.is_some()).unwrap_or(&deck.phrases[0]).clone();
    // Scripted events at a given frame time (seconds into the clip).
    let mut script: Vec<Cue> = Vec::new();
    let mut card = None;
    let mut sets_card = None;
    match scenario {
        Scenario::Idle => {
            if caption {
                scene.hud.caption = Some(lesson_caption(&phrase, settings.native, Status::Speaking));
            }
        }
        Scenario::Lesson | Scenario::Question => {
            let n = settings.native;
            let question = scenario == Scenario::Question;
            // The question exercise (#271): an early interview question in repeat,
            // as a box-1 question is asked; the caption written as up to A1.
            let asked = deck
                .phrases
                .iter()
                .filter(|p| p.ask.is_some())
                .find(|p| p.topic == "entrevista" && p.level.as_deref() == Some(crate::learn::deck::PRE_A1))
                .or_else(|| deck.phrases.iter().find(|p| p.ask.is_some()));
            let phrase = match asked {
                Some(p) if question => p.clone(),
                _ => phrase.clone(),
            };
            let label = format!("{} · {}", deck.language.to_uppercase(), crate::lang::text::topic(n, &phrase.topic));
            let (to_reward, reward) = crate::app::lesson::next_reward(2);
            let streak = if question { crate::lang::text::streak_short(n, 3) } else { None };
            scene.hud.stats = Some(Stats { done: 4, goal: 10, combo: 2, label, to_reward, reward, streak });
            scene.set_practicing(true);
            scene.mage_say(crate::lang::Lines::MageAskRepeat.get(n)[0], 3.0);
            step(&mut scene, 1.0);
            scene.set_listening(true);
            let mut cap = lesson_caption(&phrase, n, Status::Listening);
            cap.active = None;
            let assist = T::FooterAssist.fill(n, &[&settings.hotkey_assist]);
            cap.footer = format!("{} · {assist}", T::FooterDone.fill(n, &[&settings.hotkey_challenge]));
            let mut next = T::FooterNext.fill(n, &[&settings.hotkey_challenge]);
            if question {
                use crate::learn::cue::Segment;
                let ask = phrase.ask.clone().unwrap_or_default();
                cap.segments = vec![Segment::Target(ask), Segment::Target(phrase.say.clone())];
                cap.breaks = vec![1]; // the answer on its own line, as the lesson draws it (#323)
                let topic = crate::lang::text::topic(n, &phrase.topic);
                cap.tag = format!("{} · {} · {}", T::TagQuestion.get(n), topic, T::TagRepeat.get(n));
                let moved = T::QuestionBox.fill(n, &[&1, &2, &T::ReturnsTomorrow.get(n)]);
                next = format!("{moved} · {next}");
            }
            cap.listen = Some(Meter { level: 0.0, speaking: false, think_left: 6.0, think_total: 6.0 });
            scene.hud.caption = Some(cap);
            let say = phrase.say.clone();
            script.push((0.0, Box::new(|s: &mut Scene| s.set_listening(true))));
            for i in 0..24 {
                let t = 0.4 + i as f32 * 0.08;
                script.push((
                    t,
                    Box::new(move |s: &mut Scene| {
                        let level = 0.03 + 0.12 * ((i as f32 * 1.7).sin().abs());
                        s.set_voice(level, true);
                        if let Some(m) = s.hud.caption.as_mut().and_then(|c| c.listen.as_mut()) {
                            m.speaking = true;
                            m.level = level;
                        }
                    }),
                ));
            }
            script.push((
                2.4,
                Box::new(move |s: &mut Scene| {
                    if let Some(c) = s.hud.caption.as_mut() {
                        c.listen = None;
                        c.status = Status::Passed;
                        c.footer = next.clone();
                        c.heard = Some(say.to_lowercase());
                        c.feedback = Some(
                            c.say
                                .split_whitespace()
                                .map(|w| crate::speech::matcher::WordHit { word: w.into(), hit: true, stand_in: None })
                                .collect(),
                        );
                    }
                    s.celebrate(1.0, crate::scene::pyro::Spell::Fireball, 0.0);
                    s.mage_say(crate::lang::Lines::MageGroan.get(n)[0], 3.0);
                }),
            ));
        }
        Scenario::Fight => {
            scene.spawn_mobs();
            step(&mut scene, 4.0);
            script.push((0.2, Box::new(|s: &mut Scene| s.cast_skill(crate::scene::Skill::IcicleRain))));
            script.push((2.4, Box::new(|s: &mut Scene| s.cast_skill(crate::scene::Skill::Friend))));
        }
        Scenario::Blackhole => {
            script.push((0.6, Box::new(|s: &mut Scene| s.set_paused(true))));
            script.push((3.6, Box::new(|s: &mut Scene| s.set_paused(false))));
        }
        Scenario::Snowstorm => {
            scene.snow.dust(height as f32 * crate::scene::ICE_LINE * 0.8);
            script.push((0.2, Box::new(|s: &mut Scene| s.cast_skill(crate::scene::Skill::Owl))));
        }
        Scenario::OwlLesson => {
            scene.snow.dust(height as f32 * crate::scene::ICE_LINE * 0.8);
            scene.set_practicing(true);
            script.push((0.2, Box::new(|s: &mut Scene| s.cast_skill(crate::scene::Skill::Owl))));
        }
        Scenario::Comet => {
            scene.snow.dust(height as f32 * crate::scene::ICE_LINE * 0.6);
            scene.set_practicing(true);
            script.push((0.3, Box::new(|s: &mut Scene| s.comet())));
        }
        Scenario::Summon => {
            scene.snow.dust(height as f32 * crate::scene::ICE_LINE * 0.6);
            scene.set_practicing(true);
            script.push((
                0.3,
                Box::new(|s: &mut Scene| {
                    s.summon_next();
                    s.celebrate(1.0, crate::scene::pyro::Spell::Blaze, 0.0);
                }),
            ));
        }
        Scenario::Forms => {
            use crate::scene::form::Form;
            scene.snow.dust(height as f32 * crate::scene::ICE_LINE * 0.6);
            scene.set_practicing(true);
            for (i, form) in Form::NEW.into_iter().enumerate() {
                script.push((
                    0.3 + 1.8 * i as f32,
                    Box::new(move |s: &mut Scene| {
                        s.form_next(form);
                        s.celebrate(1.0, crate::scene::pyro::Spell::Fireball, 0.0);
                    }),
                ));
            }
        }
        Scenario::MeteorRain => {
            use crate::scene::{form::Form, pyro::Spell};
            scene.snow.dust(height as f32 * crate::scene::ICE_LINE * 0.6);
            scene.set_practicing(true);
            for (at, spell) in [(0.3, Spell::Blaze), (2.6, Spell::Fireball)] {
                script.push((
                    at,
                    Box::new(move |s: &mut Scene| {
                        s.form_next(Form::MeteorRain);
                        s.celebrate(1.0, spell, 0.0);
                    }),
                ));
            }
        }
        Scenario::Board => {
            scene.snow.dust(height as f32 * crate::scene::ICE_LINE * 0.8);
            let study = crate::lang::text::language_name(settings.native, &deck.language);
            script.push((0.2, Box::new(move |s: &mut Scene| s.idle_nudge(&study))));
        }
        Scenario::Crest => {
            // Steps going down to the right, for a fast run (#660): a plateau, a
            // steep drop, then four times a kicker 3 px up, a long gentle run-out
            // to land on and a short steep drop. Sized for the 270-row view.
            let view = (height as f32 / 270.0).max(1.0);
            let mut legs = vec![(40, 0.0), (20, 1.0)];
            for _ in 0..4 {
                legs.extend([(6, -0.5), (60, 0.3), (8, 1.0)]);
            }
            let mut top = 90.0_f32;
            let mut profile = vec![];
            for (columns, slope) in legs {
                for _ in 0..columns {
                    profile.push(top.max(0.0));
                    top -= slope;
                }
            }
            scene.snow = crate::scene::snow::Snow::new(width, scene.snow.cap());
            for x in 0..width {
                let at = ((x as f32 / view) as usize).min(profile.len() - 1);
                for _ in 0..(profile[at] * view).round() as i32 {
                    scene.snow.add_grain(x as f32);
                }
            }
            scene.set_practicing(true); // no new ice on the steps
            scene.pyro.x = 2.0; // up on the plateau, out of the run's way
            let half = crate::scene::warrior::WIDTH as f32 / 2.0;
            scene.warrior.x = 36.0 * view - half;
            scene.warrior.walk_to(width as f32 - 20.0);
        }
        Scenario::Ski => {
            // A peak under each of them, a little steeper than a slide needs.
            let (w, peak) = (width as f32, height as f32 * crate::scene::ICE_LINE * 0.9);
            let (mage_at, warrior_at) = (w * 0.2, w * 0.65);
            scene.snow = crate::scene::snow::Snow::new(width, scene.snow.cap());
            for x in 0..width {
                let off = (x as f32 - mage_at).abs().min((x as f32 - warrior_at).abs());
                for _ in 0..(peak - off * 0.8).max(6.0) as i32 {
                    scene.snow.add_grain(x as f32);
                }
            }
            scene.mage.x = mage_at - crate::scene::mage::WIDTH as f32 / 2.0;
            scene.mage.dir = 1.0;
            scene.warrior.x = warrior_at - crate::scene::warrior::WIDTH as f32 / 2.0;
            scene.warrior.walk_to(w * 0.9);
            script.push((0.3, Box::new(|s: &mut Scene| s.mage.start_throw(false))));
            script.push((0.3, Box::new(|s: &mut Scene| s.warrior.warmth = 0.4)));
        }
        Scenario::Duel | Scenario::Truce => {
            scene.snow.dust(height as f32 * crate::scene::ICE_LINE * 0.3);
            scene.stage_duel(scenario == Scenario::Truce);
        }
        Scenario::FrozenWarrior => {
            // He is stuck on the right side of a peak; a wave comes in from the left, one from the right.
            use crate::scene::mobs::Kind::{Bat, Slime};
            let (w, peak) = (width as f32, height as f32 * crate::scene::ICE_LINE * 0.9);
            scene.snow = crate::scene::snow::Snow::new(width, scene.snow.cap());
            for x in 0..width {
                for _ in 0..(peak - (x as f32 - w / 2.0).abs() * 0.7).max(6.0) as i32 {
                    scene.snow.add_grain(x as f32);
                }
            }
            scene.set_practicing(true); // no new ice on the peak
            scene.warrior.x = w * 0.6 - crate::scene::warrior::WIDTH as f32 / 2.0;
            scene.warrior.act = crate::scene::warrior::Act::Frozen;
            for (kind, at, dir) in [(Slime, 0.42, 1.0), (Slime, 0.3, 1.0), (Bat, 0.1, 1.0), (Slime, 0.72, -1.0)] {
                scene.add_mob(kind, w * at, dir);
            }
        }
        Scenario::Buried => {
            scene.snow.dust(height as f32 * (crate::scene::SNOW_TOP - 0.1));
            script.push((2.0, Box::new(|s: &mut Scene| s.set_practicing(true))));
            script.push((3.0, Box::new(|s: &mut Scene| s.celebrate(1.0, crate::scene::pyro::Spell::Fireball, 0.0))));
        }
        Scenario::OrbPress => {
            scene.hole = (width as f32 * 0.5, height as f32 * 0.3);
            for at in [0.3, 1.6] {
                script.push((
                    at,
                    Box::new(|s: &mut Scene| {
                        let _ = s.press_orb();
                    }),
                ));
            }
        }
        Scenario::TwoMonitors => {
            // The left half is the primary (the stage); the warrior heads right.
            scene.set_monitors(&[(0, width / 2), (width / 2, width - width / 2)], 0);
            scene.warrior.x = width as f32 / 2.0 - 30.0;
            scene.warrior.dir = 1.0;
            scene.walk_warrior_to(width as f32 * 0.8);
            script.push((0.5, Box::new(|s: &mut Scene| s.spawn_mobs())));
            // The frost mage walks across the edge, then a lesson brings the
            // fire mage onto the monitor he is on (#604).
            scene.mage.x = width as f32 / 2.0 - 26.0;
            scene.mage.dir = 1.0;
            script.push((5.0, Box::new(|s: &mut Scene| s.set_practicing(true))));
        }
        Scenario::Assist => stage_assist(&deck, settings, &mut scene, &mut script)?,
        Scenario::Dialogue => stage_dialogue(&deck, settings, &mut scene, &mut script)?,
        Scenario::Ambient => {
            use crate::scene::hud::AmbientSign;
            let n = settings.native;
            let text = T::AmbientHearing.fill(n, &[&"Laptop"]);
            let leaves = T::AmbientSends.fill(n, &[&T::SttGroq.get(n), &3]);
            scene.hud.ambient = Some(AmbientSign { text, leaves: None, failing: false });
            let server = move |s: &mut Scene| {
                if let Some(sign) = &mut s.hud.ambient {
                    sign.leaves = Some(leaves.clone());
                }
            };
            script.push((2.0, Box::new(server)));
        }
        Scenario::Flashcard => card = Some(staged_card(&deck, settings)),
        Scenario::NewLessons => sets_card = Some(stage_new_lessons(&deck, settings, &mut scene, &mut script)?),
        Scenario::Progress => unreachable!("drawn by snapshot_progress"),
        Scenario::MyLessons => unreachable!("drawn by snapshot_my_lessons"),
    }
    // The tally says what the clip shows, not the warm-up before it (#429).
    scene.tally = crate::scene::Tally::default();
    let mut canvas = Canvas::new(width, height);
    let frame_dt = 1.0 / fps as f32;
    let mut t = 0.0f32;
    let stem = out.with_extension("");
    for f in 0..frames {
        for (at, action) in &script {
            if *at >= t && *at < t + frame_dt {
                action(&mut scene);
            }
        }
        scene.draw(&mut canvas);
        if let Some(card) = &mut card {
            for (at, button) in CARD_PRESSES {
                if at >= t && at < t + frame_dt {
                    card.press(button, Local::now().date_naive());
                }
            }
            let mut art = Canvas::new(flashcard::WIDTH, flashcard::HEIGHT);
            card.draw(&mut art, None);
            card.tick(frame_dt);
            canvas.blit(&art, 22, 14); // beside the orb
        }
        if let Some(sets) = sets_card.as_ref().filter(|_| t < STAGED_CARD_SECONDS) {
            let (w, h) = sets.size();
            let mut art = Canvas::new(w, h);
            // The pointer rests on "Practice now" for the last half of the card's time.
            let lit = (t > STAGED_CARD_SECONDS / 2.0).then_some((20, h - 12));
            sets.draw(&mut art, lit);
            canvas.blit(&art, 22, 14); // beside the orb
        }
        let path = if frames == 1 {
            out.to_path_buf()
        } else {
            std::path::PathBuf::from(format!("{}-{f:03}.png", stem.display()))
        };
        png_out::write(&canvas, scale, &path)?;
        let sub = (frame_dt * 30.0).round().max(1.0) as i32;
        for _ in 0..sub {
            scene.step(frame_dt / sub as f32);
        }
        t += frame_dt;
    }
    if frames == 1 {
        println!("wrote {} ({}x{})", out.display(), width as u32 * scale, height as u32 * scale);
    } else {
        println!(
            "wrote {frames} frames {}-000.png … ({}x{})",
            stem.display(),
            width as u32 * scale,
            height as u32 * scale
        );
    }
    println!("tally: {}", scene.tally);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_lessons_clip_stages_a_set_that_passes_whole_and_starts_with_its_first_word() {
        let settings = Settings::default();
        let deck = Deck::builtin_for("en", settings.native).unwrap();
        let mut scene = Scene::new(320, 180, 11, settings.commitment.pace(), false);
        let mut script = Vec::new();
        let card = stage_new_lessons(&deck, &settings, &mut scene, &mut script).unwrap();
        let rows: Vec<String> = card.rows().into_iter().map(|r| r.0).collect();
        assert_eq!(rows, ["★ Plantão de SRE", "3 lições · PRE-A1–A1"]);
        for (at, action) in &mut script {
            if *at <= STAGED_CARD_SECONDS + 0.2 {
                action(&mut scene);
            }
        }
        let cap = scene.hud.caption.as_ref().expect("Practice now starts a lesson");
        assert_eq!((cap.say.as_str(), cap.tag.as_str()), ("Pager", "★ Plantão de SRE"));
    }

    /// The help card clip (#461) for every built-in deck and native: the
    /// staged learner gets a phrase of their level, and the card shows how it
    /// sounds now that every phrase carries one (#665).
    #[test]
    fn the_help_card_clip_shows_how_a_phrase_the_staged_learner_can_get_sounds() {
        use crate::lang::Native;
        let pairs = [
            ("en", Native::PtBr),
            ("es", Native::PtBr),
            ("nl", Native::PtBr),
            ("pt-BR", Native::En),
            ("es", Native::En),
            ("nl", Native::En),
        ];
        for (learning, native) in pairs {
            let settings = Settings { native, learning: learning.into(), ..Settings::default() };
            let deck = Deck::builtin_for(learning, native).unwrap();
            let mut scene = Scene::new(320, 180, 11, settings.commitment.pace(), false);
            let mut script = Vec::new();
            stage_assist(&deck, &settings, &mut scene, &mut script).unwrap();
            for (at, action) in &mut script {
                if *at <= 4.0 {
                    action(&mut scene);
                }
            }
            let cap = scene.hud.caption.as_ref().unwrap_or_else(|| panic!("{learning}: no lesson on screen"));
            assert!(cap.respelling.is_some(), "{learning} for {}: {:?} without how it sounds", native.code(), cap.say);
        }
    }

    #[test]
    fn the_new_lessons_clip_refuses_a_learner_it_was_not_staged_for() {
        let settings = Settings { native: crate::lang::Native::En, learning: "es".into(), ..Settings::default() };
        let deck = Deck::builtin_for("es", settings.native).unwrap();
        let mut scene = Scene::new(320, 180, 11, settings.commitment.pace(), false);
        assert!(stage_new_lessons(&deck, &settings, &mut scene, &mut Vec::new()).is_err());
    }
}
