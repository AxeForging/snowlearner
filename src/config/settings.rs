//! User settings (`config.toml`). Every field has a default, unknown keys are
//! rejected so typos surface instead of being silently ignored.

use super::level::Commitment;
use crate::lang::Native;
use crate::learn::deck::{Answer, Deck, LEVELS};
use crate::learn::picker::{Exercise, Practice};
use crate::speech::remote::{Remote, SttEngine};
use crate::speech::translate::Translator;
use crate::speech::voices::TtsEngine;
use anyhow::{Context, Result, bail};
use chrono::NaiveTime;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum WindowMode {
    /// Overlay where the platform supports it, a normal window otherwise.
    #[default]
    Auto,
    /// Regular window with the full winter scene.
    Window,
    /// Transparent, click-through, always-on-top layer over your desktop.
    Overlay,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Layout of this file (#204). Missing = 0, a file written before the key
    /// existed; `load` migrates it to `CONFIG_VERSION` once and writes it back.
    #[serde(default)]
    pub config_version: u32,
    /// Language you are learning (deck name): "en", "es", or a custom deck.
    pub learning: String,
    /// Your own language: every text, cue and meaning, and the voice that
    /// reads them. "pt-BR" or "en"; never the language you are learning.
    pub native: Native,
    pub commitment: Commitment,
    pub mode: WindowMode,
    /// Screen pixels per art pixel; 0 picks it from the monitor's height
    /// (`Settings::scale_for`, #181).
    pub pixel_scale: u32,
    pub hotkey_challenge: String,
    pub hotkey_summary: String,
    /// Opens the control panel (settings, pause, practice now).
    pub hotkey_menu: String,
    /// Magic hand for 15 s (holding Ctrl+Alt does it too where the OS allows).
    pub hotkey_grab: String,
    /// Opens the panel on PROGRESSO: what you know and what comes next.
    pub hotkey_progress: String,
    /// Help mid-lesson: hear the phrase, see what it means and how it sounds (#461).
    pub hotkey_assist: String,
    /// Turns ambient listening on and off (#462).
    pub hotkey_ambient: String,
    /// Opens and closes the word card (#464).
    pub hotkey_flashcard: String,
    /// Where the magic orb sits on screen (overlay mode); negative = top-right corner.
    pub orb_x: i32,
    pub orb_y: i32,
    /// Local time ("HH:MM") for the automatic end-of-day recap.
    pub summary_time: String,
    /// 0..1 similarity needed for a phrase to count.
    pub match_threshold: f32,
    /// Local port of the control channel (`snowlearner say|menu|quit`).
    pub ipc_port: u16,
    /// Whisper model size: tiny | base | small.
    pub model: String,
    /// Seconds you get to start answering (recall mode gets +4).
    pub listen_seconds: f32,
    /// Optional TTS voice names; empty = pick by language.
    pub voice_native: String,
    pub voice_learning: String,
    /// system (OS voices) | http (OpenAI-compatible server, e.g. Kokoro) | command.
    pub tts_engine: TtsEngine,
    /// Base URL of the HTTP speech server (Kokoro-FastAPI default shown).
    pub tts_url: String,
    pub tts_model: String,
    /// Command template for `command`: {text} {lang} {voice} {out}.
    pub tts_command: String,
    /// Who turns answers into text: local (whisper.cpp in the app, offline) |
    /// openai | asr (a Whisper server at `stt_url`: each answer's audio goes there) |
    /// groq (Groq's cloud, with `stt_key`).
    pub stt_engine: SttEngine,
    /// Base URL of that server: `http://host:port/v1` for openai, `http://host:port` for asr.
    pub stt_url: String,
    /// Model asked of an openai server ("" = the server's default).
    pub stt_model: String,
    /// API key sent to the speech server (Groq's `gsk_…`); "" = none.
    pub stt_key: String,
    /// Microphone name ("" = system default). `snowlearner audio mics` lists them.
    pub mic: String,
    /// Speaker for audio the app plays itself ("" = default).
    pub speaker: String,
    /// Ambient listening (#462): the output it hears ("" = system default,
    /// wherever it goes). `snowlearner audio speakers` lists them.
    pub ambient_device: String,
    /// Who turns what plays into text, with the choices of `stt_engine` but
    /// never taken from it: a server hears the radio only when chosen here.
    pub ambient_engine: SttEngine,
    /// That server's address, model and key, as `stt_url`, `stt_model` and `stt_key`.
    pub ambient_url: String,
    pub ambient_model: String,
    pub ambient_key: String,
    /// Translation server for the heard words the app has no meaning for (#463):
    /// LibreTranslate's address, `http://host:port`; "" = none, nothing is sent.
    pub translate_url: String,
    /// auto (repeat new phrases, recall known ones) | repeat | recall.
    pub practice: Practice,
    /// phrases (say a phrase) | questions (answer a question asked in the
    /// language, with spaced reinforcement, #220) | dialogues (several
    /// questions in a row on each press, #693).
    pub exercise: Exercise,
    /// Questions in a free dialogue (`exercise = "dialogues"`): 3..=7, or 0 for
    /// a random length in that range on each press (#693).
    pub dialogue_turns: u32,
    /// all (short, complete and polished shown) | short | complete | polished.
    pub answer: Answer,
    /// Only practice these topics; empty = all topics. An old config's
    /// single `topic = "x"` still loads as `["x"]`.
    #[serde(alias = "topic", deserialize_with = "one_or_many")]
    pub topics: Vec<String>,
    /// While a lesson set is practiced alone (#622): its title, and the
    /// topics ticked before "Practice now", given back by "Back to my topics".
    pub practicing_set: String,
    pub topics_before_set: Vec<String>,
    /// Lesson sets turned off in the panel, by id (#623): kept, never practiced.
    pub disabled_sets: Vec<String>,
    /// Highest CEFR level to practice: A1 A2 B1 B2 C1 C2.
    pub max_level: String,
    /// Phrases per day you aim for.
    pub daily_goal: u32,
    /// Diagnostics: keep the last answers the speech model heard as WAV files
    /// next to the log (`<data>/recordings`). Your voice, never sent anywhere.
    pub keep_recordings: bool,
    /// On a right answer, play back what you just said (#116). Kept only in
    /// memory until the next answer; never written to disk.
    pub replay_voice: bool,
    /// The spell hitting the frost mage is heard (#163), at the lesson voice's level.
    pub sound_effects: bool,
    /// Ask GitHub once a day whether a newer version is out (#571); the app
    /// never updates by itself. Off = no request about versions.
    pub update_check: bool,
    /// Your first name (#340): the interview greets you by it and asks you to
    /// say it. Empty = none, and the phrases that need it are left out.
    pub learner_name: String,
    /// The panel asked for the name once (answered or skipped): never again.
    pub learner_name_asked: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            config_version: CONFIG_VERSION,
            learning: "en".into(),
            native: Native::PtBr,
            commitment: Commitment::Steady,
            mode: WindowMode::Auto,
            pixel_scale: 0,
            hotkey_challenge: "Ctrl+Alt+M".into(),
            hotkey_summary: "Ctrl+Alt+J".into(),
            hotkey_menu: "Ctrl+Alt+K".into(),
            hotkey_grab: "Ctrl+Alt+G".into(),
            hotkey_progress: "Ctrl+Alt+P".into(),
            hotkey_assist: "Ctrl+Alt+H".into(),
            hotkey_ambient: "Ctrl+Alt+O".into(),
            hotkey_flashcard: "Ctrl+Alt+F".into(),
            orb_x: -1,
            orb_y: -1,
            summary_time: "21:00".into(),
            match_threshold: 0.72,
            ipc_port: DEFAULT_IPC_PORT,
            model: "base".into(),
            listen_seconds: 6.0,
            voice_native: String::new(),
            voice_learning: String::new(),
            tts_engine: TtsEngine::System,
            tts_url: "http://localhost:8880/v1".into(),
            tts_model: "kokoro".into(),
            tts_command: String::new(),
            stt_engine: SttEngine::Local,
            stt_url: String::new(),
            stt_model: String::new(),
            stt_key: String::new(),
            mic: String::new(),
            speaker: String::new(),
            ambient_device: String::new(),
            ambient_engine: SttEngine::Local,
            ambient_url: String::new(),
            ambient_model: String::new(),
            ambient_key: String::new(),
            translate_url: String::new(),
            practice: Practice::Auto,
            exercise: Exercise::Phrases,
            // Three turns: the run ends on the sun's third pip, and the interruption stays short (#693, game-designer).
            dialogue_turns: DIALOGUE_TURNS_DEFAULT,
            answer: Answer::All,
            topics: Vec::new(),
            practicing_set: String::new(),
            topics_before_set: Vec::new(),
            disabled_sets: Vec::new(),
            max_level: "B2".into(),
            daily_goal: 10,
            keep_recordings: false,
            replay_voice: false,
            sound_effects: true,
            update_check: true,
            learner_name: String::new(),
            learner_name_asked: false,
        }
    }
}

/// `topics = ["a", "b"]`, or the old single `topic = "a"` ("" = all).
fn one_or_many<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
    }
    Ok(match OneOrMany::deserialize(d)? {
        OneOrMany::One(t) => vec![t],
        OneOrMany::Many(ts) => ts,
    })
}

/// Lowercase, trimmed, no blanks and no repeats, in the order given.
pub fn normalize_topics(topics: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in topics.iter().map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty()) {
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

pub const MODELS: &[&str] = &["tiny", "base", "small"];

/// Longest first name the panel takes (#340): it shares a line with others.
pub const LEARNER_NAME_MAX: usize = 24;

/// A first name the app can say and draw: at most [`LEARNER_NAME_MAX`]
/// characters, each one the pixel font has, and no braces (deck placeholders).
/// Empty is fine: no name.
pub fn learner_name_ok(name: &str) -> bool {
    name.chars().count() <= LEARNER_NAME_MAX
        && !name.chars().any(|c| c.is_control() || c == '{' || c == '}')
        && crate::render::font::supports(name)
}

/// Below every range a system hands out or reserves on its own: Linux's
/// ephemeral ports (32768–60999 by default), the Windows ports WSL takes in
/// mirrored mode (44619–48715 on the machine that reported #84) and the
/// Windows dynamic range (49152–65535). The old 47821 sat inside the first two.
pub const DEFAULT_IPC_PORT: u16 = 31821;

/// The layout `save` writes (#204). 1: `pixel_scale = 0` is the default
/// (by the screen); a file without the key still holds the old default 4.
pub const CONFIG_VERSION: u32 = 1;
/// How many questions a free dialogue can have (#693); `dialogue_turns = 0`
/// draws one of them on each press.
pub const DIALOGUE_TURNS: std::ops::RangeInclusive<u32> = 3..=7;
/// The length a new config starts with (#693, from `game-designer`).
pub const DIALOGUE_TURNS_DEFAULT: u32 = 3;
/// What every config written before 0.1.43 holds unless someone changed it.
const OLD_DEFAULT_SCALE: u32 = 4;

const HEADER: &str = "# snowlearner config (also editable live: `snowlearner menu`)\n\
    # config_version: written by snowlearner, leave it as it is\n\
    # learning: deck to practice (\"en\", \"es\", \"pt-BR\" or a custom decks/<name>.toml)\n\
    # native: your own language, \"pt-BR\" or \"en\" (never the one you learn)\n\
    # commitment: chill | steady | committed | relentless\n\
    # mode: auto | window | overlay    practice: auto | repeat | recall\n\
    # pixel_scale: size of the characters, 1..12 screen pixels per art pixel; 0 = by the screen\n\
    # answer: all | short | complete | polished    exercise: phrases | questions | dialogues\n\
    # dialogue_turns: questions in a dialogue, 3..7; 0 = a random length in that range\n\
    # topics: [] for all, or e.g. [\"trabalho\", \"viagem\"]    max_level: PRE-A1, A1..C2\n\
    # practicing_set, topics_before_set: kept by the card of new lessons while you practice them alone\n\
    # disabled_sets: ids of your lesson sets turned off in the panel's \"Minhas lições\"\n\
    # keep_recordings: true keeps your last 20 answers as WAV in the log's folder (diagnostics)\n\
    # replay_voice: true plays your answer back when you get it right (kept in memory only)\n\
    # sound_effects: false silences the effects: the spell's hit, the warrior's strike and arrows, slides (on by default)\n\
    # update_check: false = never ask GitHub whether a newer version is out (asked once a day by default)\n\
    # learner_name: your first name; the interview greets you by it (\"\" = none)\n\
    # ipc_port: local port for `snowlearner say|menu|quit`; change it if another program holds it\n\
    # stt_engine: local (offline) | openai | asr = a Whisper server at stt_url hears your answers\n\
    #   | groq = Groq's cloud hears them, with your API key in stt_key (console.groq.com/keys)\n\
    # ambient_engine: who hears what the computer plays while ambient listening is on: local (offline)\n\
    #   | openai | asr = the server at ambient_url | groq = with ambient_key. Never taken from stt_engine\n\
    # translate_url: \"\" = offline; a LibreTranslate server gets the heard words the app has no meaning for\n\n";

/// Screen rows the automatic `pixel_scale` aims the scene at: the learner's
/// 1080p at 2 put the characters inside the taskbar (#181).
const AUTO_SCALE_ROWS: f32 = 540.0;

impl Settings {
    /// Screen pixels per art pixel on a screen `screen_h` pixels tall:
    /// `pixel_scale` when set, else what keeps the characters at the size the
    /// learner chose on 1080p (2 there, 3 on 1440p, 4 on 4K).
    pub fn scale_for(&self, screen_h: u32) -> u32 {
        if self.pixel_scale > 0 {
            return self.pixel_scale;
        }
        (screen_h as f32 / AUTO_SCALE_ROWS).round().max(1.0) as u32
    }

    /// Missing file → defaults. Invalid file → error naming the problem.
    pub fn load(path: &Path) -> Result<Settings> {
        if !path.exists() {
            return Ok(Settings::default());
        }
        let src = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let mut s: Settings = toml::from_str(&src).with_context(|| format!("invalid config {}", path.display()))?;
        s.max_level = s.max_level.trim().to_uppercase(); // "pre-a1", "b1" …
        s.topics = normalize_topics(&s.topics);
        s.learner_name = s.learner_name.trim().to_string();
        s.validate().with_context(|| format!("invalid config {}", path.display()))?;
        if s.migrate() {
            // Once, and only when a value changed (a hand-written file is left
            // as it is otherwise): from now on the file says what it is.
            if let Err(e) = s.save(path) {
                eprintln!("config: migrated in memory, but writing {} failed: {e:#}", path.display());
            }
        }
        Ok(s)
    }

    /// Brings a file written before `config_version` existed up to date; true
    /// when a value changed, so the file has to be written. The old default
    /// `pixel_scale = 4` becomes 0 (by the screen, #181), since nothing tells
    /// it apart from a 4 chosen on purpose.
    pub fn migrate(&mut self) -> bool {
        if self.config_version >= CONFIG_VERSION {
            return false;
        }
        self.config_version = CONFIG_VERSION;
        if self.pixel_scale == OLD_DEFAULT_SCALE {
            self.pixel_scale = 0;
            return true;
        }
        false
    }

    pub fn validate(&self) -> Result<()> {
        if self.learning.trim().is_empty() {
            bail!("`learning` must name a deck, e.g. \"en\" or \"es\"");
        }
        if self.native.is(&self.learning) {
            bail!("`learning` {:?} is your own language (`native`): pick another one to learn", self.learning);
        }
        if !(self.match_threshold > 0.0 && self.match_threshold <= 1.0) {
            bail!("`match_threshold` must be in (0, 1], got {}", self.match_threshold);
        }
        if self.pixel_scale > 12 {
            bail!("`pixel_scale` must be 0 (by the screen) or 1..=12, got {}", self.pixel_scale);
        }
        if !(2.0..=30.0).contains(&self.listen_seconds) {
            bail!("`listen_seconds` must be 2..=30, got {}", self.listen_seconds);
        }
        if !MODELS.contains(&self.model.as_str()) {
            bail!("`model` must be one of {MODELS:?}, got {:?}", self.model);
        }
        if !LEVELS.contains(&self.max_level.as_str()) {
            bail!("`max_level` must be one of {LEVELS:?}, got {:?}", self.max_level);
        }
        if self.tts_engine == TtsEngine::Http && !self.tts_url.starts_with("http") {
            bail!("`tts_url` must be an http(s) URL, got {:?}", self.tts_url);
        }
        for (prefix, engine, url, key) in [
            ("stt", self.stt_engine, &self.stt_url, &self.stt_key),
            ("ambient", self.ambient_engine, &self.ambient_url, &self.ambient_key),
        ] {
            if key.trim().chars().any(char::is_whitespace) {
                bail!("`{prefix}_key` must be one word with no spaces inside");
            }
            if matches!(engine, SttEngine::Openai | SttEngine::Asr) && !url.starts_with("http") {
                bail!("`{prefix}_url` must be an http(s) URL when `{prefix}_engine` is not \"local\", got {url:?}");
            }
        }
        if !self.translate_url.is_empty() && !self.translate_url.starts_with("http") {
            bail!("`translate_url` must be an http(s) URL, or \"\" for none, got {:?}", self.translate_url);
        }
        if self.tts_engine == TtsEngine::Command && self.tts_command.trim().is_empty() {
            bail!("`tts_command` is required when `tts_engine = \"command\"`");
        }
        if !(1..=200).contains(&self.daily_goal) {
            bail!("`daily_goal` must be 1..=200, got {}", self.daily_goal);
        }
        if self.dialogue_turns != 0 && !DIALOGUE_TURNS.contains(&self.dialogue_turns) {
            bail!("`dialogue_turns` must be 0 (random) or 3..=7, got {}", self.dialogue_turns);
        }
        if !learner_name_ok(&self.learner_name) {
            bail!(
                "`learner_name` must be a first name of up to {LEARNER_NAME_MAX} letters the app can draw, got {:?}",
                self.learner_name
            );
        }
        self.summary_at()?;
        Ok(())
    }

    /// The deck these settings practice, for this learner: in their native
    /// language, with their name filled in (#340).
    pub fn deck(&self, decks_dir: &Path) -> Result<Deck> {
        let deck = Deck::load(&self.learning, self.native, decks_dir)?;
        Ok(deck.with_learner_name(&self.learner_name).turning_off(&self.disabled_sets))
    }

    /// The Whisper server answers go to, or None when recognition is local.
    pub fn remote_stt(&self) -> Option<Remote> {
        Remote::new(self.stt_engine, &self.stt_url, &self.stt_model, &self.stt_key)
    }

    /// The Whisper server ambient listening sends what plays to, or None when
    /// it stays on the machine. Never the lessons' server by itself.
    pub fn remote_ambient(&self) -> Option<Remote> {
        Remote::new(self.ambient_engine, &self.ambient_url, &self.ambient_model, &self.ambient_key)
    }

    /// The server asked about heard words without a meaning, or None: the default.
    pub fn translator(&self) -> Option<Translator> {
        Translator::new(&self.translate_url)
    }

    /// The voice engine these settings describe.
    pub fn voice(&self) -> crate::speech::voices::Voice {
        crate::speech::voices::Voice::new(
            self.tts_engine,
            &self.tts_url,
            &self.tts_model,
            &self.tts_command,
            &self.speaker,
        )
    }

    /// "Practice now" (#622): only `topics` ticked, the learner's own kept to
    /// give back. Practicing another set first keeps the topics from before
    /// both, never the first set's.
    pub fn practice_set(&mut self, title: &str, topics: Vec<String>) {
        if self.practicing_set.is_empty() {
            self.topics_before_set = std::mem::take(&mut self.topics);
        }
        self.practicing_set = title.to_string();
        self.topics = topics;
    }

    /// "Back to my topics" (#622): the topics ticked before, exactly.
    pub fn back_to_my_topics(&mut self) {
        if self.practicing_set.is_empty() {
            return;
        }
        self.topics = std::mem::take(&mut self.topics_before_set);
        self.practicing_set.clear();
    }

    /// A lesson set off if it was on, on if it was off (#623). Turning off the set being
    /// practiced alone gives the learner's own topics back, or nothing would be left ticked.
    pub fn toggle_set(&mut self, id: &str, title: &str) {
        match self.disabled_sets.iter().position(|d| d == id) {
            Some(i) => drop(self.disabled_sets.remove(i)),
            None => {
                self.disabled_sets.push(id.to_string());
                self.stop_practicing(title);
            }
        }
    }

    /// A deleted set leaves no trace here: not off, not practiced alone.
    pub fn forget_set(&mut self, id: &str, title: &str) {
        self.disabled_sets.retain(|d| d != id);
        self.stop_practicing(title);
    }

    fn stop_practicing(&mut self, title: &str) {
        if self.practicing_set == title {
            self.back_to_my_topics();
        }
    }

    /// Persists the current settings (used by the in-app menu).
    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let body = toml::to_string_pretty(self)?;
        std::fs::write(path, format!("{HEADER}{body}"))?;
        Ok(())
    }

    pub fn summary_at(&self) -> Result<NaiveTime> {
        NaiveTime::parse_from_str(&self.summary_time, "%H:%M")
            .with_context(|| format!("`summary_time` must be HH:MM, got {:?}", self.summary_time))
    }

    /// Writes a commented default config. Refuses to clobber unless `force`.
    pub fn write_default(path: &Path, force: bool) -> Result<()> {
        if path.exists() && !force {
            bail!("{} already exists (use --force to overwrite)", path.display());
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let body = toml::to_string_pretty(&Settings::default())?;
        std::fs::write(path, format!("{HEADER}{body}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Settings::load(&dir.path().join("nope.toml")).unwrap(), Settings::default());
    }

    #[test]
    fn a_server_for_the_lessons_never_hears_what_the_computer_plays() {
        let lessons = Settings {
            stt_engine: SttEngine::Groq,
            stt_key: "gsk_lessons".into(),
            stt_url: "http://192.168.0.10:9000".into(),
            ..Settings::default()
        };
        assert!(lessons.remote_stt().is_some());
        assert_eq!(lessons.remote_ambient(), None, "ambient listening stays local until a server is chosen for it");
        let radio = Settings { ambient_engine: SttEngine::Groq, ambient_key: "gsk_radio".into(), ..Default::default() };
        assert_eq!(radio.remote_stt(), None, "and the other way around");
        assert_eq!(radio.remote_ambient().unwrap().key, crate::speech::remote::ApiKey::new("gsk_radio"));
    }

    #[test]
    fn no_translation_server_is_asked_unless_one_is_set() {
        assert_eq!(Settings::default().translator(), None);
        let set = Settings { translate_url: "http://localhost:5000".into(), ..Default::default() };
        set.validate().unwrap();
        assert!(set.translator().is_some());
        let err = Settings { translate_url: "localhost:5000".into(), ..Default::default() }.validate().unwrap_err();
        assert!(err.to_string().contains("`translate_url`"), "{err}");
    }

    #[test]
    fn an_ambient_server_without_an_address_or_with_a_broken_key_is_refused_by_name() {
        let error = |s: Settings| format!("{:#}", s.validate().unwrap_err());
        assert!(error(Settings { ambient_engine: SttEngine::Asr, ..Default::default() }).contains("`ambient_url`"));
        assert!(error(Settings { ambient_key: "two words".into(), ..Default::default() }).contains("`ambient_key`"));
    }

    #[test]
    fn partial_file_overrides_only_given_keys() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("c.toml");
        std::fs::write(&p, "learning = 'es'\ncommitment = 'relentless'\n").unwrap();
        let s = Settings::load(&p).unwrap();
        assert_eq!(s.learning, "es");
        assert_eq!(s.commitment, Commitment::Relentless);
        assert_eq!(s.pixel_scale, Settings::default().pixel_scale);
    }

    #[test]
    fn the_default_scale_keeps_the_characters_the_size_chosen_on_1080p() {
        let auto = Settings::default();
        let picked: Vec<u32> = [768, 1080, 1440, 2160].iter().map(|&h| auto.scale_for(h)).collect();
        assert_eq!(picked, vec![1, 2, 3, 4]);
        let mine = Settings { pixel_scale: 4, ..Settings::default() };
        assert_eq!(mine.scale_for(1080), 4, "a scale in the config wins");
    }

    #[test]
    fn an_old_config_with_the_old_default_scale_gets_the_automatic_one() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        std::fs::write(&p, "learning = 'es'\npixel_scale = 4\n").unwrap();
        let s = Settings::load(&p).unwrap();
        assert_eq!((s.pixel_scale, s.config_version), (0, CONFIG_VERSION));
        assert_eq!(s.learning, "es", "nothing else moves");
    }

    #[test]
    fn an_old_config_keeps_any_other_scale() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        for scale in [0, 1, 2, 3, 12] {
            std::fs::write(&p, format!("pixel_scale = {scale}\n")).unwrap();
            let s = Settings::load(&p).unwrap();
            assert_eq!((s.pixel_scale, s.config_version), (scale, CONFIG_VERSION), "pixel_scale = {scale}");
            assert_eq!(std::fs::read_to_string(&p).unwrap(), format!("pixel_scale = {scale}\n"), "nothing to write");
        }
    }

    #[test]
    fn a_4_chosen_after_the_migration_stays() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        std::fs::write(&p, format!("config_version = {CONFIG_VERSION}\npixel_scale = 4\n")).unwrap();
        assert_eq!(Settings::load(&p).unwrap().pixel_scale, 4);
    }

    #[test]
    fn the_migration_is_written_once_and_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        std::fs::write(&p, "pixel_scale = 4\ncommitment = 'committed'\n").unwrap();
        let s = Settings::load(&p).unwrap();
        let written = std::fs::read_to_string(&p).unwrap();
        assert!(written.contains(&format!("config_version = {CONFIG_VERSION}")), "{written}");
        assert!(written.contains("pixel_scale = 0") && written.contains("commitment = \"committed\""), "{written}");
        assert!(written.contains("# config_version:"), "explained in the header");
        assert_eq!(Settings::load(&p).unwrap(), s, "migrated once, round-trips after");
        assert_eq!(std::fs::read_to_string(&p).unwrap(), written, "a migrated file is not written again");
    }

    #[test]
    fn a_fresh_config_is_already_at_the_current_version_with_the_automatic_scale() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        Settings::write_default(&p, false).unwrap();
        let written = std::fs::read_to_string(&p).unwrap();
        assert!(written.contains(&format!("config_version = {CONFIG_VERSION}")) && written.contains("pixel_scale = 0"));
        assert_eq!(Settings::load(&p).unwrap(), Settings::default());
        assert_eq!(Settings::default().config_version, CONFIG_VERSION);
    }

    #[test]
    fn invalid_values_are_rejected_with_the_key_name() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("c.toml");
        for (src, key) in [
            ("match_threshold = 1.5", "match_threshold"),
            ("match_threshold = 0.0", "match_threshold"),
            ("pixel_scale = 13", "pixel_scale"),
            ("summary_time = '25:99'", "summary_time"),
            ("model = 'huge'", "model"),
            ("listen_seconds = 1.0", "listen_seconds"),
            ("learning = ''", "learning"),
            ("max_level = 'Z1'", "max_level"),
            ("max_level = 'C3'", "max_level"),
            ("daily_goal = 0", "daily_goal"),
            ("dialogue_turns = 2", "dialogue_turns"),
            ("dialogue_turns = 8", "dialogue_turns"),
            ("tts_engine = 'http'\ntts_url = 'localhost'", "tts_url"),
            ("tts_engine = 'command'", "tts_command"),
            ("stt_engine = 'asr'", "stt_url"),
            ("stt_engine = 'openai'\nstt_url = '192.168.15.6:9000/v1'", "stt_url"),
            ("stt_engine = 'cloud'", "stt_engine"),
            ("stt_engine = 'groq'\nstt_key = 'gsk_abc def'", "stt_key"),
            ("answer = 'longest'", "answer"),
            ("native = 'fr'", "native"),
        ] {
            std::fs::write(&p, src).unwrap();
            let err = format!("{:#}", Settings::load(&p).unwrap_err());
            assert!(err.contains(key), "{src} → {err}");
        }
    }

    #[test]
    fn save_round_trips_menu_changes() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        let mut s = Settings {
            learning: "es".into(),
            commitment: Commitment::Committed,
            topics: vec!["trabalho".into(), "viagem".into()],
            practice: Practice::Recall,
            exercise: Exercise::Questions,
            answer: Answer::Polished,
            ..Default::default()
        };
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p).unwrap(), s);
        for (exercise, turns) in [(Exercise::Dialogues, 5), (Exercise::Dialogues, 0)] {
            let d = Settings { exercise, dialogue_turns: turns, ..s.clone() };
            d.save(&p).unwrap();
            let written = std::fs::read_to_string(&p).unwrap();
            assert!(written.contains("exercise = \"dialogues\""), "{written}");
            assert_eq!(Settings::load(&p).unwrap(), d, "dialogue_turns = {turns}");
        }
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p).unwrap(), s);
        assert!(std::fs::read_to_string(&p).unwrap().contains("topics = ["), "saved under the new key");
        s.max_level = "nope".into();
        assert!(s.save(&p).is_err(), "never persist an invalid config");
    }

    #[test]
    fn practicing_a_set_then_going_back_gives_the_topics_back_exactly() {
        let mut s = Settings { topics: vec!["trabalho".into(), "viagem".into()], ..Settings::default() };
        s.practice_set("Plantão de SRE", vec!["plantão de sre".into()]);
        assert_eq!(
            (s.topics.clone(), s.practicing_set.as_str()),
            (vec!["plantão de sre".to_string()], "Plantão de SRE")
        );
        s.practice_set("DBA", vec!["dba".into()]);
        s.back_to_my_topics();
        assert_eq!(s.topics, ["trabalho", "viagem"], "the learner's own, not the first set's");
        assert!(s.practicing_set.is_empty() && s.topics_before_set.is_empty());
        s.back_to_my_topics();
        assert_eq!(s.topics, ["trabalho", "viagem"], "going back twice changes nothing");
    }

    #[test]
    fn going_back_from_every_topic_gives_every_topic_back() {
        let mut s = Settings::default();
        s.practice_set("SRE", vec!["plantão de sre".into()]);
        s.back_to_my_topics();
        assert!(s.topics.is_empty(), "[] = every topic, as before");
    }

    #[test]
    fn practicing_a_set_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        let mut s = Settings { topics: vec!["viagem".into()], ..Settings::default() };
        s.practice_set("SRE", vec!["plantão de sre".into()]);
        s.save(&p).unwrap();
        let mut again = Settings::load(&p).unwrap();
        again.back_to_my_topics();
        assert_eq!(again.topics, ["viagem"]);
    }

    #[test]
    fn unknown_keys_are_errors_not_silently_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("c.toml");
        std::fs::write(&p, "lerning = 'es'").unwrap();
        assert!(Settings::load(&p).is_err());
    }

    #[test]
    fn written_default_loads_back_identically_and_is_not_clobbered() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sub/config.toml");
        Settings::write_default(&p, false).unwrap();
        assert_eq!(Settings::load(&p).unwrap(), Settings::default());
        assert!(Settings::write_default(&p, false).is_err());
        Settings::write_default(&p, true).unwrap();
    }

    #[test]
    fn the_answer_tier_defaults_to_all_and_reads_portuguese_names_too() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("c.toml");
        assert_eq!(Settings::default().answer, Answer::All);
        for (src, want) in [("answer = 'short'", Answer::Short), ("answer = 'polida'", Answer::Polished)] {
            std::fs::write(&p, src).unwrap();
            assert_eq!(Settings::load(&p).unwrap().answer, want, "{src}");
        }
    }

    #[test]
    fn your_own_language_round_trips_and_defaults_to_portuguese() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        assert_eq!(Settings::default().native, Native::PtBr);
        let s = Settings { native: Native::En, learning: "pt-BR".into(), ..Default::default() };
        s.save(&p).unwrap();
        assert!(std::fs::read_to_string(&p).unwrap().contains("native = \"en\""));
        assert_eq!(Settings::load(&p).unwrap(), s);
        std::fs::write(&p, "native = 'en'\nlearning = 'es'\n").unwrap();
        assert_eq!(Settings::load(&p).unwrap().native, Native::En);
        std::fs::write(&p, "native = 'pt'\n").unwrap();
        assert_eq!(Settings::load(&p).unwrap().native, Native::PtBr, "pt is read as pt-BR");
    }

    #[test]
    fn groq_needs_only_its_key_and_keeps_the_home_servers_address() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("c.toml");
        let src = "stt_engine = 'groq'\nstt_key = ' gsk_0123456789abcdef '\nstt_url = 'http://192.168.15.4:9000'";
        std::fs::write(&p, src).unwrap();
        let s = Settings::load(&p).unwrap();
        let groq = s.remote_stt().unwrap();
        assert_eq!(groq.endpoint(), "https://api.groq.com/openai/v1/audio/transcriptions");
        assert_eq!(groq.key.masked(), "gsk_…cdef", "the key, trimmed");
        assert_eq!(s.stt_url, "http://192.168.15.4:9000", "kept for switching back");
        let alone = Settings { stt_engine: SttEngine::Groq, stt_url: String::new(), ..s };
        alone.validate().unwrap();
    }

    #[test]
    fn the_default_port_is_outside_the_ranges_systems_take_on_their_own() {
        let port = Settings::default().ipc_port;
        assert!(port < 32768, "Linux ephemeral ports start at 32768; WSL and Windows reserve higher ones");
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        Settings::write_default(&p, false).unwrap();
        let written = std::fs::read_to_string(&p).unwrap();
        assert!(written.contains(&format!("ipc_port = {port}")));
        assert!(written.contains("# ipc_port:"), "explained in the header");
    }

    #[test]
    fn sound_effects_are_on_until_turned_off_and_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        assert!(Settings::default().sound_effects, "the hit is heard unless you turn it off");
        Settings::write_default(&p, false).unwrap();
        let written = std::fs::read_to_string(&p).unwrap();
        assert!(written.contains("# sound_effects:"), "explained in the header");
        assert!(written.contains("sound_effects = true"));
        std::fs::write(&p, "replay_voice = true\n").unwrap();
        assert!(Settings::load(&p).unwrap().sound_effects, "an older config without it keeps them on");
        std::fs::write(&p, "sound_effects = false\n").unwrap();
        let s = Settings::load(&p).unwrap();
        assert!(!s.sound_effects);
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p).unwrap(), s);
    }

    #[test]
    fn the_check_for_a_newer_version_is_on_until_turned_off_and_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        Settings::write_default(&p, false).unwrap();
        let written = std::fs::read_to_string(&p).unwrap();
        assert!(written.contains("# update_check:"), "explained in the header");
        assert!(written.contains("update_check = true"));
        std::fs::write(&p, "learning = 'en'\n").unwrap();
        assert!(Settings::load(&p).unwrap().update_check, "a config from before it has it on");
        std::fs::write(&p, "update_check = false\n").unwrap();
        let s = Settings::load(&p).unwrap();
        assert!(!s.update_check);
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p).unwrap(), s, "the panel's saves keep it off");
    }

    #[test]
    fn replaying_your_voice_is_off_until_asked_and_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        assert!(!Settings::default().replay_voice, "your voice plays aloud only if you ask");
        Settings::write_default(&p, false).unwrap();
        let written = std::fs::read_to_string(&p).unwrap();
        assert!(written.contains("# replay_voice:"), "explained in the header");
        assert!(written.contains("replay_voice = false"));
        std::fs::write(&p, "replay_voice = true\n").unwrap();
        let s = Settings::load(&p).unwrap();
        assert!(s.replay_voice && !s.keep_recordings, "replaying keeps nothing on disk");
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p).unwrap(), s);
    }

    #[test]
    fn recordings_are_kept_only_when_asked_and_the_written_config_says_how() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        assert!(!Settings::default().keep_recordings, "your voice is not kept unless you ask");
        Settings::write_default(&p, false).unwrap();
        let written = std::fs::read_to_string(&p).unwrap();
        assert!(written.contains("# keep_recordings:"), "explained in the header");
        assert!(written.contains("keep_recordings = false"));
        std::fs::write(&p, "keep_recordings = true\n").unwrap();
        let s = Settings::load(&p).unwrap();
        assert!(s.keep_recordings);
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p).unwrap(), s, "the panel's saves keep it on");
    }

    #[test]
    fn an_unknown_native_language_is_rejected_with_the_key_name() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("c.toml");
        for bad in ["native = 'fr'", "native = ''", "native = 'english'"] {
            std::fs::write(&p, bad).unwrap();
            let err = format!("{:#}", Settings::load(&p).unwrap_err());
            assert!(err.contains("native"), "{bad} -> {err}");
        }
    }

    #[test]
    fn you_never_learn_your_own_language() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("c.toml");
        for src in ["native = 'en'", "native = 'en'\nlearning = 'EN'", "learning = 'pt-BR'", "learning = 'pt'"] {
            std::fs::write(&p, src).unwrap();
            let err = format!("{:#}", Settings::load(&p).unwrap_err());
            assert!(err.contains("own language"), "{src} -> {err}");
        }
        let s = Settings { native: Native::En, learning: "en".into(), ..Default::default() };
        assert!(s.save(&dir.path().join("x.toml")).is_err(), "never persisted either");
    }

    #[test]
    fn pre_a1_is_a_level_whatever_the_case_it_is_written_in() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "max_level = \"pre-a1\"\n").unwrap();
        assert_eq!(Settings::load(&path).unwrap().max_level, "PRE-A1");
    }

    #[test]
    fn an_old_single_topic_config_loads_as_a_one_topic_list() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        for (src, want) in [
            ("topic = 'trabalho'", vec!["trabalho"]),
            ("topic = ' Viagem '", vec!["viagem"]),
            ("topic = ''", vec![]),
            ("topics = ['Trabalho', 'viagem', 'trabalho', ' ']", vec!["trabalho", "viagem"]),
            ("topics = []", vec![]),
            ("", vec![]),
        ] {
            std::fs::write(&p, src).unwrap();
            let s = Settings::load(&p).unwrap();
            assert_eq!(s.topics, want, "{src}");
        }
        std::fs::write(&p, "topic = 'trabalho'").unwrap();
        let mut s = Settings::load(&p).unwrap();
        s.save(&p).unwrap();
        let saved = std::fs::read_to_string(&p).unwrap();
        assert!(saved.contains("topics = [\"trabalho\"]") && !saved.contains("topic ="), "{saved}");
        assert_eq!(Settings::load(&p).unwrap(), s, "migrated once, round-trips after");
        s.topics.push("viagem".into());
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p).unwrap().topics, ["trabalho", "viagem"]);
    }

    #[test]
    fn a_topic_that_is_neither_text_nor_a_list_is_rejected_with_the_key_name() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("c.toml");
        for bad in ["topics = 3", "topic = true", "topics = [1, 2]"] {
            std::fs::write(&p, bad).unwrap();
            assert!(Settings::load(&p).is_err(), "{bad}");
        }
    }

    /// Every key a learner sets is in the README's Configure block or its
    /// tables (#271): a delivery that adds a setting documents it. The exempt
    /// keys are set from the panel (hotkeys, the orb) or are internal.
    /// #340: the name is the learner's first name as the pixel font draws it.
    #[test]
    fn the_learner_name_is_trimmed_and_must_fit_the_pixel_font() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.toml");
        std::fs::write(&path, "learner_name = '  Ana Clara  '\n").unwrap();
        assert_eq!(Settings::load(&path).unwrap().learner_name, "Ana Clara");
        assert!(!Settings::default().learner_name_asked, "a new learner is asked once");
        for ok in ["", "Diego", "João", "Thaís"] {
            assert!(learner_name_ok(ok), "{ok:?}");
        }
        for bad in ["A".repeat(LEARNER_NAME_MAX + 1), "李".into(), "Di{ego}".into(), "Di\tego".into()] {
            assert!(!learner_name_ok(&bad), "{bad:?}");
            std::fs::write(&path, format!("learner_name = {:?}\n", bad)).unwrap();
            assert!(Settings::load(&path).is_err(), "{bad:?} loads");
        }
    }

    #[test]
    fn every_setting_a_learner_sets_is_in_the_configuration_doc() {
        const EXEMPT: &[&str] =
            &["config_version", "orb_x", "orb_y", "ipc_port", "match_threshold", "learner_name_asked"];
        // The settings live in docs/configuration.md since the README was cut short (#442).
        let readme = include_str!("../../docs/configuration.md");
        let value = toml::Value::try_from(Settings::default()).unwrap();
        let missing: Vec<&String> = value
            .as_table()
            .unwrap()
            .keys()
            .filter(|k| !EXEMPT.contains(&k.as_str()) && !k.starts_with("hotkey_"))
            .filter(|k| !readme.contains(&format!("\n{k} =")) && !readme.contains(&format!("`{k} =")))
            .collect();
        assert!(missing.is_empty(), "docs/configuration.md does not document {missing:?}");
    }

    #[test]
    fn turning_off_the_set_being_practiced_gives_the_topics_back() {
        // Found in review (#623): practicing a set alone, then switching it off, left no topic.
        let mut s = Settings { topics: vec!["trabalho".into()], ..Settings::default() };
        s.practice_set("Plantão de SRE", vec!["plantão de sre".into()]);
        s.toggle_set("dba", "DBA");
        assert_eq!(s.practicing_set, "Plantão de SRE", "another set off: still practicing this one");
        s.toggle_set("sre-on-call", "Plantão de SRE");
        assert_eq!(s.topics, ["trabalho"], "the learner's own topics come back");
        assert!(s.practicing_set.is_empty());
        s.toggle_set("sre-on-call", "Plantão de SRE");
        assert_eq!(s.topics, ["trabalho"], "on again does not start practicing it alone");
    }

    #[test]
    fn deleting_the_set_being_practiced_gives_the_topics_back() {
        let mut s = Settings {
            topics: vec!["viagem".into()],
            disabled_sets: vec!["sre-on-call".into()],
            ..Settings::default()
        };
        s.practice_set("Plantão de SRE", vec!["plantão de sre".into()]);
        s.forget_set("sre-on-call", "Plantão de SRE");
        assert_eq!(s.topics, ["viagem"]);
        assert!(s.practicing_set.is_empty() && s.disabled_sets.is_empty());
    }

    #[test]
    fn a_set_turns_off_and_on_and_the_choice_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config.toml");
        let mut s = Settings::default();
        s.toggle_set("sre", "SRE");
        s.toggle_set("dba", "DBA");
        assert_eq!(s.disabled_sets, ["sre", "dba"]);
        s.save(&file).unwrap();
        let mut back = Settings::load(&file).unwrap();
        assert_eq!(back.disabled_sets, ["sre", "dba"], "kept across a restart");
        back.toggle_set("sre", "SRE");
        assert_eq!(back.disabled_sets, ["dba"], "on again");
        assert!(Settings::default().disabled_sets.is_empty(), "every set is on at first");
    }
}
