//! The control panel ("Painel"): a small pixel window to change settings live
//! and trigger actions, in four tabs — JOGO (game), ÁUDIO (mic, voices),
//! TECLAS (the global hotkeys) and PROGRESSO (what you know, what you're
//! learning, what comes next).
//! Pure state + drawing; the app owns the window.
//! Keys: ↑/↓ choose, ←/→ change, Enter act, Tab switch tab, Esc close. Mouse: click.

use super::my_lessons::{Browser, Outcome, SetRow};
use crate::config::level::Commitment;
use crate::config::settings::{DIALOGUE_TURNS, Settings, WindowMode, learner_name_ok};
use crate::lang::text::{self, language_name, topic, topics_label};
use crate::lang::{Native, T};
use crate::learn::deck::{Answer, Deck, LEVELS, PRE_A1, TopicCount, TopicLevels};
use crate::learn::picker::{Exercise, Practice};
use crate::learn::progress::{Progress, Tally};
use crate::render::canvas::{Canvas, Rgba, hex};
use crate::render::font;
use crate::speech::remote::{SttEngine, mask_key};
use crate::speech::voices::{TtsEngine, kokoro_default, kokoro_voice};

pub const WIDTH: i32 = 232;
pub const HEIGHT: i32 = 284;
const ROW_H: i32 = 12;
const TABS_Y: i32 = 13;
const TOP: i32 = 28;
const GOALS: &[u32] = &[3, 5, 10, 15, 20, 30, 50];
/// First row of an open list (its header sits on the first menu row).
const LIST_TOP: i32 = TOP + ROW_H;
/// Rows an open list shows at once; longer lists scroll.
pub const LIST_ROWS: usize = ((HEIGHT - 15 - LIST_TOP) / ROW_H) as usize;
/// Rows "Minhas lições" shows at once: three lines of note stay under them.
const SETS_ROWS: usize = LIST_ROWS - 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    /// The learner's own language: every text, meaning and the native voice.
    Native,
    /// The learner's first name (#340), typed in the panel.
    Name,
    Language,
    Commitment,
    Topic,
    /// The learner's lesson sets (#623): progress, on/off, share, delete.
    MyLessons,
    Level,
    Practice,
    /// Say phrases, or answer questions asked in the language (#220), one at
    /// a time or as a dialogue (#693).
    Exercise,
    /// How many questions a free dialogue asks, or a random number (#693).
    DialogueTurns,
    /// Which answer tier to practice (short, complete, polished, or all).
    Answer,
    Goal,
    Mode,
    PracticeNow,
    /// The word card (#464).
    Flashcard,
    Summary,
    Pause,
    Quit,
    /// "Move up a level?": shown only while the lesson offers it (#224), in
    /// the status line's place; ← → pick yes or not now, Enter confirms.
    LevelUp,
    Mic,
    TestMic,
    /// Who turns answers into text: the app or a Whisper server.
    SttEngine,
    /// Address of that Whisper server (typed in the panel).
    SttEndpoint,
    /// API key for the speech server (Groq's), typed or pasted in the panel.
    SttKey,
    Engine,
    /// Address of the HTTP voice server (typed in the panel).
    Endpoint,
    VoiceNative,
    VoiceLearning,
    TestVoices,
    Speaker,
    /// Hear your own answer played back when it is right (`replay_voice`, #273).
    ReplayVoice,
    /// The hit of the spell on the frost mage (`sound_effects`, #273).
    SoundEffects,
    /// Ambient listening on or off (#462).
    Ambient,
    /// The output it hears.
    AmbientDevice,
    /// Who turns what plays into text.
    AmbientEngine,
    /// The global hotkeys, one row each.
    KeyPractice,
    KeyAssist,
    KeyRecap,
    KeyPanel,
    KeyGrab,
    KeyProgress,
    KeyAmbient,
    KeyFlashcard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Game,
    Audio,
    Keys,
    Progress,
}

const TABS: [(Tab, T); 4] =
    [(Tab::Game, T::TabGame), (Tab::Audio, T::TabAudio), (Tab::Keys, T::TabKeys), (Tab::Progress, T::TabProgress)];

pub const GAME: &[Item] = &[
    Item::Native,
    Item::Name,
    Item::Language,
    Item::Commitment,
    Item::Topic,
    Item::MyLessons,
    Item::Level,
    Item::Practice,
    Item::Exercise,
    Item::DialogueTurns,
    Item::Answer,
    Item::Goal,
    Item::Mode,
    Item::PracticeNow,
    Item::Flashcard,
    Item::Summary,
    Item::Pause,
    Item::Quit,
];

/// GAME while moving up a level is offered: the offer takes the status
/// line's place at the bottom, so the other rows keep their places.
pub const GAME_OFFER: &[Item] = &[
    Item::Native,
    Item::Name,
    Item::Language,
    Item::Commitment,
    Item::Topic,
    Item::MyLessons,
    Item::Level,
    Item::Practice,
    Item::Exercise,
    Item::DialogueTurns,
    Item::Answer,
    Item::Goal,
    Item::Mode,
    Item::PracticeNow,
    Item::Flashcard,
    Item::Summary,
    Item::Pause,
    Item::Quit,
    Item::LevelUp,
];

pub const AUDIO: &[Item] = &[
    Item::Mic,
    Item::TestMic,
    Item::SttEngine,
    Item::SttEndpoint,
    Item::SttKey,
    Item::Engine,
    Item::Endpoint,
    Item::VoiceNative,
    Item::VoiceLearning,
    Item::TestVoices,
    Item::Speaker,
    Item::ReplayVoice,
    Item::SoundEffects,
    Item::Ambient,
    Item::AmbientDevice,
    Item::AmbientEngine,
];

pub const KEYS: &[Item] = &[
    Item::KeyPractice,
    Item::KeyAssist,
    Item::KeyRecap,
    Item::KeyPanel,
    Item::KeyGrab,
    Item::KeyProgress,
    Item::KeyAmbient,
    Item::KeyFlashcard,
];

/// The setting a hotkey row changes.
fn hotkey(s: &mut Settings, item: Item) -> Option<&mut String> {
    Some(match item {
        Item::KeyPractice => &mut s.hotkey_challenge,
        Item::KeyAssist => &mut s.hotkey_assist,
        Item::KeyRecap => &mut s.hotkey_summary,
        Item::KeyPanel => &mut s.hotkey_menu,
        Item::KeyGrab => &mut s.hotkey_grab,
        Item::KeyProgress => &mut s.hotkey_progress,
        Item::KeyAmbient => &mut s.hotkey_ambient,
        Item::KeyFlashcard => &mut s.hotkey_flashcard,
        _ => return None,
    })
}

/// The combination a hotkey row holds; None for any other row.
pub fn combo(s: &Settings, item: Item) -> Option<String> {
    hotkey(&mut s.clone(), item).cloned()
}

/// What a hotkey row offers: every letter and digit under the modifiers the
/// hotkey already has ("Ctrl+Alt"), minus the keys the other hotkeys hold.
fn key_options(s: &Settings, item: Item) -> Vec<String> {
    let mut s = s.clone();
    let held = |s: &mut Settings, i: Item| hotkey(s, i).map(|h| h.replace(' ', "").to_lowercase());
    let others: Vec<String> = KEYS.iter().filter(|k| **k != item).filter_map(|k| held(&mut s, *k)).collect();
    let current = hotkey(&mut s, item).map(|h| h.replace(' ', "")).unwrap_or_default();
    let mods = current.rsplit_once('+').map_or("Ctrl+Alt", |(mods, _)| mods);
    ('A'..='Z')
        .chain('0'..='9')
        .map(|k| format!("{mods}+{k}"))
        .filter(|k| !others.contains(&k.to_lowercase()))
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Tab,
    Esc,
    /// Typed text, for the address field.
    Char(char),
    Backspace,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    None,
    /// A setting changed: save and apply.
    Changed(Item),
    PracticeNow,
    Flashcard,
    Summary,
    TogglePause,
    ToggleAmbient,
    TestMic,
    TestVoices,
    /// Not now to moving up a level: the offer stays away for a while.
    /// (Yes is `Changed(Item::Level)`: the level row's own change.)
    LevelStay,
    /// "Minhas lições" (#623): copy what makes lessons; copy a set's file path;
    /// delete a set's file (after its confirm). On/off is `Changed(MyLessons)`.
    CopyLessonsStart,
    ShareSet(String),
    DeleteSet(String),
    Quit,
    Close,
}

pub struct Menu {
    pub tab: Tab,
    pub sel: usize,
    pub languages: Vec<String>,
    /// Topics with something at the current level, each with how many
    /// phrases and questions it has there (the checklist adds "all topics").
    pub topics: Vec<TopicCount>,
    /// Every topic with what each level adds to it: the level list counts
    /// the ticked ones (#376).
    pub levels: Vec<TopicLevels>,
    pub mics: Vec<String>,
    pub speakers: Vec<String>,
    pub voices_native: Vec<String>,
    pub voices_learning: Vec<String>,
    pub paused: bool,
    /// Ambient listening is on (#462). Not a setting: it starts off every time.
    pub ambient: bool,
    /// The last levels of each output being measured, oldest first, by name
    /// ("" = the system's default); one that could not be opened is not here (#517).
    pub output_levels: Vec<(String, [f32; WAVE_BARS])>,
    /// Live mic level while testing (None = not testing).
    pub meter: Option<f32>,
    /// Result line of the last mic/voice test.
    pub test_result: String,
    /// Line shown at the bottom ("Hoje: 4/10 · combo x2").
    pub status: String,
    /// What the PROGRESSO tab shows (the app refreshes it).
    pub progress: Option<Progress>,
    /// Hotkey combinations that could not be registered (another program
    /// has them), as written in the settings; the app keeps this current.
    pub keys_taken: Vec<String>,
    /// The address being typed; keys go to it until Enter or Esc.
    /// The address field open for typing: which item, and what is typed so far.
    edit: Option<(Item, String)>,
    /// The list open over the rows (every option of one item at once).
    list: Option<List>,
    /// The level moving up to is offered for (the app keeps this current).
    pub level_offer: Option<String>,
    /// On the offer row: yes (true) or not now.
    pub level_yes: bool,
    /// The learner's lesson sets (the app keeps this current), their list
    /// when open, and what the last thing done there said (#623).
    pub sets: Vec<SetRow>,
    sets_open: Option<Browser>,
    pub sets_note: String,
}

/// A choice row opened as a list: every option at once, or, for topics, a
/// checklist. Keys and clicks go to it until a pick or Esc.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct List {
    item: Item,
    /// Row under the cursor.
    cursor: usize,
    /// First row shown (lists longer than [`LIST_ROWS`] scroll).
    top: usize,
}

impl List {
    /// Keeps the cursor on screen, scrolling as little as possible.
    fn scrolled(mut self, len: usize) -> List {
        self.cursor = self.cursor.min(len.saturating_sub(1));
        self.top = self.top.min(self.cursor).max((self.cursor + 1).saturating_sub(LIST_ROWS));
        self.top = self.top.min(len.saturating_sub(LIST_ROWS));
        self
    }
}

/// A row of the topic checklist: "all topics", a topic (its place in
/// `Menu::topics`), or the header over the learner's own sets (#651).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TopicRow {
    All,
    Topic(usize),
    Yours,
}

/// Every value of one setting as the settings it would make, in order.
fn each<V>(s: &Settings, values: impl IntoIterator<Item = V>, set: impl Fn(&mut Settings, V)) -> Vec<Settings> {
    values
        .into_iter()
        .map(|v| {
            let mut c = s.clone();
            set(&mut c, v);
            c
        })
        .collect()
}

/// Of `languages`, those this native can learn: never their own, nor a
/// `builtin` one missing from `readable` (no deck written or translated for them).
fn offered(languages: &[String], native: Native, builtin: &[&str], readable: &[&str]) -> Vec<String> {
    languages
        .iter()
        .filter(|l| !native.is(l))
        .filter(|l| !builtin.contains(&l.as_str()) || readable.contains(&l.as_str()))
        .cloned()
        .collect()
}

/// A key being typed, as the panel shows it: stars, but its last four
/// characters, so the learner sees the paste landed without showing the key.
fn hidden(key: &str) -> String {
    let n = key.chars().count();
    key.chars().enumerate().map(|(i, c)| if i + 4 < n { '*' } else { c }).collect()
}

/// Completes a typed voice server address: `192.168.0.10:8880` becomes
/// `http://192.168.0.10:8880/v1` (Kokoro-FastAPI's base). An explicit path
/// is kept. None when it can't be an http(s) address.
pub fn normalize_url(raw: &str) -> Option<String> {
    complete_url(raw, "/v1")
}

/// Completes a typed Whisper server address: `http://` when missing, the path
/// as typed (`/v1` for the OpenAI shape, none for `/asr`). None when it can't
/// be an http(s) address.
pub fn normalize_stt_url(raw: &str) -> Option<String> {
    complete_url(raw, "")
}

/// `raw` with a scheme, and `default_path` when it has no path of its own.
fn complete_url(raw: &str, default_path: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() || t.chars().any(char::is_whitespace) {
        return None;
    }
    let (scheme, rest) = match t.split_once("://") {
        Some((sc, r)) if sc.eq_ignore_ascii_case("http") || sc.eq_ignore_ascii_case("https") => (sc, r),
        Some(_) => return None,
        None => ("http", t),
    };
    let rest = rest.trim_end_matches('/');
    if rest.is_empty() || rest.starts_with('/') {
        return None;
    }
    let path = if rest.contains('/') { "" } else { default_path };
    Some(format!("{}://{rest}{path}", scheme.to_ascii_lowercase()))
}

/// "" (automatic/default) first, then the given names.
fn with_default(names: &[String]) -> Vec<String> {
    std::iter::once(String::new()).chain(names.iter().cloned()).collect()
}

/// A recognizer by the name the learner reads.
pub fn engine_label(engine: SttEngine, n: Native) -> &'static str {
    match engine {
        SttEngine::Local => T::SttLocal,
        SttEngine::Openai => T::SttOpenai,
        SttEngine::Asr => T::SttAsr,
        SttEngine::Groq => T::SttGroq,
    }
    .get(n)
}

pub fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { format!("{}…", s.chars().take(max - 1).collect::<String>()) }
}

/// Shortens `text` with "…" until it fits `max` pixels.
fn fit(text: &str, max: i32) -> String {
    let mut out = text.to_string();
    while font::text_width(&out) > max && out.chars().count() > 1 {
        out = format!("{}…", out.chars().take(out.chars().count() - 2).collect::<String>());
    }
    out
}

/// How many past levels an output's wave shows.
pub const WAVE_BARS: usize = 7;
/// Pixels a wave takes: bars of 2 with a gap of 1.
const WAVE_W: i32 = WAVE_BARS as i32 * 3 - 1;

/// An output's last levels, the newest at the right, so it moves with the
/// sound; a flat line when nothing plays there (#517).
fn wave(c: &mut Canvas, x: i32, y: i32, levels: &[f32; WAVE_BARS], on: Rgba, flat: Rgba) {
    for (i, level) in levels.iter().enumerate() {
        let x = x + i as i32 * 3;
        if *level > crate::speech::loudness::SILENCE {
            // By ear, not by amplitude: from -45 dB, two pixels, up to the row at -5 dB.
            let half = ((level.log10() * 20.0 + 45.0) / 10.0 + 1.0).clamp(1.0, 5.0) as i32;
            c.rect(x, y + ROW_H / 2 - half, 2, half * 2, on);
        } else {
            c.rect(x, y + ROW_H / 2, 2, 1, flat);
        }
    }
}

/// Known (green), learning (yellow), not started (dark).
fn meter(c: &mut Canvas, x: i32, y: i32, w: i32, t: Tally) {
    c.rect(x, y, w, 5, hex(0x1d2a5a));
    if t.total == 0 {
        return;
    }
    let known = (t.known * w as usize / t.total) as i32;
    let learning = ((t.known + t.learning) * w as usize / t.total) as i32 - known;
    c.rect(x, y, known, 5, hex(0x7dff9b));
    c.rect(x + known, y, learning, 5, hex(0xffd64a));
}

/// The question exercise's boxes per topic (#228), from `y` down: as many
/// topics as fit above the footer, the rest counted in one line.
/// Each topic is named by `name` (a set's with the mark, #651).
fn draw_questions(
    c: &mut Canvas,
    p: &Progress,
    mut y: i32,
    n: Native,
    name: impl Fn(&str) -> String,
    [ink, dim, accent]: [Rgba; 3],
) -> i32 {
    let all = p.questions_total();
    let head = T::QuestionsPanelHead.fill(n, &[&all.conquered, &all.review]);
    font::draw(c, 6, y - 2, &fit(&head, WIDTH - 12), hex(0xffd64a));
    if let Some(line) = p.dialogues_line(n) {
        y += ROW_H - 1;
        font::draw(c, 6, y - 2, &fit(&line, WIDTH - 12), accent);
    }
    let room = ((HEIGHT - 13 - font::LINE_H + 2 - y) / (ROW_H - 1)).max(0) as usize;
    let shown = if p.questions.len() > room { room.saturating_sub(1) } else { p.questions.len() };
    for (key, t) in p.questions.iter().take(shown) {
        y += ROW_H - 1;
        font::draw(c, 10, y - 2, &fit(&name(key), 110), ink);
        meter(c, 124, y + 3, 56, t.as_tally());
        let num = format!("{}/{}", t.conquered, t.total);
        font::draw(c, WIDTH - font::text_width(&num) - 6, y - 2, &num, accent);
    }
    if shown < p.questions.len() {
        y += ROW_H - 1;
        font::draw(c, 10, y - 2, &T::MoreTopics.fill(n, &[&(p.questions.len() - shown)]), dim);
    }
    y - 2 + font::LINE_H
}

impl Menu {
    pub fn new(languages: Vec<String>, topics: Vec<TopicCount>) -> Menu {
        Menu {
            tab: Tab::Game,
            sel: 0,
            languages,
            topics,
            levels: Vec::new(),
            mics: Vec::new(),
            speakers: Vec::new(),
            voices_native: Vec::new(),
            voices_learning: Vec::new(),
            paused: false,
            ambient: false,
            output_levels: Vec::new(),
            meter: None,
            test_result: String::new(),
            status: String::new(),
            progress: None,
            keys_taken: Vec::new(),
            edit: None,
            list: None,
            level_offer: None,
            level_yes: true,
            sets: Vec::new(),
            sets_open: None,
            sets_note: String::new(),
        }
    }

    /// The address being typed, if the field is open.
    pub fn editing(&self) -> Option<&str> {
        self.edit.as_ref().map(|(_, buf)| buf.as_str())
    }

    /// Keys while the address field is open: type, fix, save or cancel.
    fn edit_key(&mut self, key: Key, s: &mut Settings) -> Action {
        let Some((target, buf)) = &mut self.edit else { return Action::None };
        if *target == Item::SttKey && key == Key::Enter {
            let typed = buf.trim().to_string();
            if typed.chars().any(char::is_whitespace) {
                self.test_result = T::KeyInvalid.get(s.native).into();
                return Action::None;
            }
            // A key alone means Groq's: its keys are what this field is for.
            if s.stt_engine == SttEngine::Local && !typed.is_empty() {
                s.stt_engine = SttEngine::Groq;
            }
            s.stt_key = typed;
            self.edit = None;
            self.test_result = if s.stt_key.is_empty() { T::KeyRemoved } else { T::KeyChecking }.get(s.native).into();
            return Action::Changed(Item::SttKey);
        }
        if *target == Item::Name && matches!(key, Key::Enter | Key::Esc) {
            let typed = buf.trim().to_string();
            if key == Key::Esc {
                // Skipped: never asked again, and nothing else changes.
                self.edit = None;
                if s.learner_name_asked {
                    return Action::None;
                }
                s.learner_name_asked = true;
                return Action::Changed(Item::Name);
            }
            if !learner_name_ok(&typed) {
                self.test_result = T::NameInvalid.get(s.native).into();
                return Action::None;
            }
            self.edit = None;
            self.test_result = if typed.is_empty() { T::NameRemoved } else { T::NameSaved }.get(s.native).into();
            s.learner_name = typed;
            s.learner_name_asked = true;
            return Action::Changed(Item::Name);
        }
        if *target == Item::SttEndpoint && key == Key::Enter {
            match normalize_stt_url(buf) {
                Some(url) => {
                    // An address alone picks the server's shape: `/v1` speaks OpenAI's.
                    if s.stt_engine == SttEngine::Local {
                        s.stt_engine = if url.ends_with("/v1") { SttEngine::Openai } else { SttEngine::Asr };
                    }
                    s.stt_url = url;
                    self.edit = None;
                    self.sel = self.items().iter().position(|i| *i == Item::TestMic).unwrap_or(self.sel);
                    self.test_result = T::SttAddressSaved.get(s.native).into();
                    return Action::Changed(Item::SttEndpoint);
                }
                None => {
                    self.test_result = T::SttAddressInvalid.get(s.native).into();
                    return Action::None;
                }
            }
        }
        match key {
            Key::Char(c) if !c.is_control() && buf.chars().count() < 200 => buf.push(c),
            Key::Backspace => drop(buf.pop()),
            Key::Enter => match normalize_url(buf) {
                Some(url) => {
                    s.tts_url = url;
                    s.tts_engine = TtsEngine::Http;
                    self.edit = None;
                    self.sel = self.items().iter().position(|i| *i == Item::TestVoices).unwrap_or(self.sel);
                    self.test_result = T::AddressSaved.get(s.native).into();
                    return Action::Changed(Item::Endpoint);
                }
                None => self.test_result = T::AddressInvalid.get(s.native).into(),
            },
            Key::Esc => self.edit = None,
            _ => {}
        }
        Action::None
    }

    pub fn items(&self) -> &'static [Item] {
        match self.tab {
            Tab::Game if self.level_offer.is_some() => GAME_OFFER,
            Tab::Game => GAME,
            Tab::Audio => AUDIO,
            Tab::Keys => KEYS,
            Tab::Progress => &[],
        }
    }

    pub fn item(&self) -> Item {
        self.items()[self.sel.min(self.items().len() - 1)]
    }

    pub fn switch_tab(&mut self) {
        let i = TABS.iter().position(|(t, _)| *t == self.tab).unwrap_or(0);
        self.show(TABS[(i + 1) % TABS.len()].0);
    }

    pub fn show(&mut self, tab: Tab) {
        self.tab = tab;
        self.sel = 0;
        self.close_list();
    }

    /// What each option of a choice row would make the settings, in the
    /// order ← → step through them and its list shows them. Empty for rows
    /// that are not choices (actions, the address field).
    fn choices(&self, item: Item, s: &Settings) -> Vec<Settings> {
        match item {
            Item::Native => each(s, Native::ALL, |c, n| {
                c.native = n;
                // Nobody learns their own language, or a deck they cannot read: move on to one they can.
                if !self.learnable(n).contains(&c.learning)
                    && let Some(other) = self.learnable(n).first()
                {
                    c.learning = other.clone();
                }
            }),
            Item::Language => each(s, self.learnable(s.native), |c, l| c.learning = l),
            Item::Commitment => each(
                s,
                [Commitment::Chill, Commitment::Steady, Commitment::Committed, Commitment::Relentless],
                |c, v| c.commitment = v,
            ),
            // ← → pick one topic at a time; the checklist ticks several.
            Item::Topic => {
                let one = self.topic_order().into_iter().map(|i| vec![self.topics[i].key.clone()]);
                each(s, std::iter::once(Vec::new()).chain(one), |c, t| c.topics = t)
            }
            Item::Level => each(s, LEVELS, |c, l| c.max_level = l.to_string()),
            Item::Practice => each(s, [Practice::Auto, Practice::Repeat, Practice::Recall], |c, p| c.practice = p),
            Item::Exercise => {
                each(s, [Exercise::Phrases, Exercise::Questions, Exercise::Dialogues], |c, e| c.exercise = e)
            }
            Item::DialogueTurns => each(s, std::iter::once(0).chain(DIALOGUE_TURNS), |c, t| c.dialogue_turns = t),
            Item::Answer => each(s, Answer::CHOICES, |c, a| c.answer = a),
            Item::Goal => each(s, GOALS.iter().copied(), |c, g| c.daily_goal = g),
            Item::Mode => each(s, [WindowMode::Auto, WindowMode::Window, WindowMode::Overlay], |c, m| c.mode = m),
            Item::Mic => each(s, with_default(&self.mics), |c, m| c.mic = m),
            // A server is offered only once its address is set (`stt_url` is required for it);
            // Groq's address is built in, and choosing it without a key opens the key field.
            Item::SttEngine => {
                let mut all = vec![SttEngine::Local, SttEngine::Groq];
                if !s.stt_url.is_empty() {
                    all.extend([SttEngine::Openai, SttEngine::Asr]);
                }
                each(s, all, |c, e| c.stt_engine = e)
            }
            Item::Speaker => each(s, with_default(&self.speakers), |c, m| c.speaker = m),
            Item::AmbientDevice => each(s, with_default(&self.speakers), |c, m| c.ambient_device = m),
            // A server is offered only once the config has what it needs (#462).
            Item::AmbientEngine => {
                let mut all = vec![SttEngine::Local];
                if !s.ambient_key.trim().is_empty() {
                    all.push(SttEngine::Groq);
                }
                if !s.ambient_url.is_empty() {
                    all.extend([SttEngine::Openai, SttEngine::Asr]);
                }
                each(s, all, |c, e| c.ambient_engine = e)
            }
            Item::ReplayVoice => each(s, [false, true], |c, on| c.replay_voice = on),
            Item::SoundEffects => each(s, [false, true], |c, on| c.sound_effects = on),
            Item::Engine => {
                // Only offer engines that can work with the current config.
                let mut all = vec![TtsEngine::System, TtsEngine::Http];
                if !s.tts_command.trim().is_empty() {
                    all.push(TtsEngine::Command);
                }
                each(s, all, |c, e| {
                    c.tts_engine = e;
                    c.voice_native.clear(); // voices belong to the old engine
                    c.voice_learning.clear();
                })
            }
            Item::VoiceNative => each(s, with_default(&self.voices_native), |c, v| c.voice_native = v),
            Item::VoiceLearning => each(s, with_default(&self.voices_learning), |c, v| c.voice_learning = v),
            key if KEYS.contains(&key) => each(s, key_options(s, key), |c, k| {
                if let Some(h) = hotkey(c, key) {
                    *h = k;
                }
            }),
            _ => Vec::new(),
        }
    }

    /// Which of `options` the settings hold now. None for a value no option
    /// has (a goal of 12 written in the config file).
    fn current(&self, item: Item, s: &Settings, options: &[Settings]) -> Option<usize> {
        if item == Item::Goal {
            return GOALS.iter().position(|g| *g == s.daily_goal);
        }
        options.iter().position(|o| o == s).or_else(|| {
            let shown = self.value(item, s);
            options.iter().position(|o| self.value(item, o) == shown)
        })
    }

    /// ← →: the next or previous option of a choice row.
    fn change(&self, item: Item, s: &mut Settings, forward: bool) -> Action {
        let options = self.choices(item, s);
        let n = options.len();
        if n == 0 {
            return Action::None;
        }
        let j = match self.current(item, s, &options) {
            Some(i) if forward => (i + 1) % n,
            Some(i) => (i + n - 1) % n,
            None if item == Item::Goal && forward => GOALS.iter().position(|g| *g > s.daily_goal).unwrap_or(0),
            None if item == Item::Goal => GOALS.iter().rposition(|g| *g < s.daily_goal).unwrap_or(n - 1),
            None => 0,
        };
        *s = options[j].clone();
        Action::Changed(item)
    }

    /// The item whose list is open, if any.
    pub fn list_open(&self) -> Option<Item> {
        self.list.map(|l| l.item).or(self.sets_open.map(|_| Item::MyLessons))
    }

    /// Closes an open list without picking (the panel was reopened).
    pub fn close_list(&mut self) {
        self.list = None;
        self.sets_open = None;
    }

    /// The sets changed under their open list (#623): it stays on a row.
    pub fn sets_changed(&mut self) {
        if let Some(b) = &mut self.sets_open {
            b.fit(&self.sets);
        }
    }

    /// A key or click in "Minhas lições", as the app hears it.
    fn sets_outcome(&mut self, outcome: Outcome, s: &mut Settings) -> Action {
        match outcome {
            Outcome::None => Action::None,
            Outcome::Closed => {
                self.sets_open = None;
                Action::None
            }
            Outcome::Start => Action::CopyLessonsStart,
            Outcome::Toggle(id) => {
                let title = self.sets.iter().find(|r| r.id == id).map_or(id.clone(), |r| r.title.clone());
                s.toggle_set(&id, &title);
                let on = !s.disabled_sets.contains(&id);
                self.sets_note =
                    if on { T::MyLessonsTurnedOn } else { T::MyLessonsTurnedOff }.fill(s.native, &[&title]);
                Action::Changed(Item::MyLessons)
            }
            Outcome::Share(id) => Action::ShareSet(id),
            Outcome::Delete(id) => Action::DeleteSet(id),
        }
    }

    fn sets_key(&mut self, key: Key, s: &mut Settings) -> Action {
        let Some(mut b) = self.sets_open else { return Action::None };
        self.sets_note.clear();
        let outcome = b.key(key, &self.sets);
        self.sets_open = Some(b);
        self.sets_outcome(outcome, s)
    }

    /// Rows of an open list: "all topics" plus each topic, or every option.
    fn list_len(&self, item: Item, s: &Settings) -> usize {
        if item == Item::Topic { self.topic_rows().len() } else { self.choices(item, s).len() }
    }

    /// The topics in the order they are listed: the deck's own, then the
    /// learner's sets (#651).
    fn topic_order(&self) -> Vec<usize> {
        let (yours, deck): (Vec<usize>, Vec<usize>) =
            (0..self.topics.len()).partition(|&i| self.topics[i].set.is_some());
        deck.into_iter().chain(yours).collect()
    }

    /// The checklist's rows: "all topics", the deck's topics, then, under
    /// their header, the learner's own sets (#651).
    fn topic_rows(&self) -> Vec<TopicRow> {
        let order = self.topic_order();
        let deck = order.iter().take_while(|&&i| self.topics[i].set.is_none()).count();
        let mut rows = vec![TopicRow::All];
        rows.extend(order[..deck].iter().map(|&i| TopicRow::Topic(i)));
        if deck < order.len() {
            rows.push(TopicRow::Yours);
            rows.extend(order[deck..].iter().map(|&i| TopicRow::Topic(i)));
        }
        rows
    }

    /// A topic as the panel names it: a set's with the mark (#651).
    fn topic_name(&self, n: Native, key: &str) -> String {
        match self.topics.iter().find(|t| t.key == key).and_then(|t| t.set.as_deref()) {
            Some(set) => text::mine(set),
            None => topic(n, key),
        }
    }

    /// Enter on a choice row: its list opens on the current option.
    fn open_list(&mut self, item: Item, s: &Settings) {
        let cursor = if item == Item::Topic {
            let first = s.topics.first().and_then(|t| self.topics.iter().position(|k| &k.key == t));
            first.and_then(|i| self.topic_rows().iter().position(|r| *r == TopicRow::Topic(i))).unwrap_or(0)
        } else {
            self.current(item, s, &self.choices(item, s)).unwrap_or(0)
        };
        let len = self.list_len(item, s);
        self.list = Some(List { item, cursor, top: 0 }.scrolled(len));
    }

    /// Picks row `row` of the open list. A topic row ticks or unticks it and
    /// the checklist stays open; "all topics" clears every tick (nothing
    /// ticked = all). Any other list sets that option and closes.
    fn pick(&mut self, row: usize, s: &mut Settings) -> Action {
        let Some(list) = self.list else { return Action::None };
        if list.item == Item::Topic {
            match self.topic_rows().get(row) {
                Some(TopicRow::Yours) | None => return Action::None,
                Some(TopicRow::All) => s.topics.clear(),
                Some(TopicRow::Topic(i)) => {
                    let clicked = &self.topics[*i].key;
                    let ticked = |t: &String| s.topics.contains(t) != (t == clicked);
                    s.topics = self.topics.iter().map(|t| &t.key).filter(|t| ticked(t)).cloned().collect();
                }
            }
            self.list = Some(List { cursor: row, ..list }.scrolled(self.list_len(Item::Topic, s)));
            return Action::Changed(Item::Topic);
        }
        self.list = None;
        match self.choices(list.item, s).into_iter().nth(row) {
            Some(option) => {
                *s = option;
                Action::Changed(list.item)
            }
            None => Action::None,
        }
    }

    /// Keys while a list is open: move, pick, or go back.
    fn list_key(&mut self, key: Key, s: &mut Settings) -> Action {
        let Some(mut list) = self.list else { return Action::None };
        let n = self.list_len(list.item, s);
        if n == 0 {
            self.list = None;
            return Action::None;
        }
        match key {
            Key::Up | Key::Down => {
                let step = if key == Key::Up { n - 1 } else { 1 };
                list.cursor = (list.cursor.min(n - 1) + step) % n;
                // The header over the learner's sets is no row to stop on (#651).
                if list.item == Item::Topic && self.topic_rows().get(list.cursor) == Some(&TopicRow::Yours) {
                    list.cursor = (list.cursor + step) % n;
                }
            }
            Key::Enter => return self.pick(list.cursor.min(n - 1), s),
            Key::Esc | Key::Tab => {
                self.list = None;
                return Action::None;
            }
            Key::Left | Key::Right | Key::Char(_) | Key::Backspace => {}
        }
        self.list = Some(list.scrolled(n));
        Action::None
    }

    fn activate(&mut self, item: Item, s: &mut Settings) -> Action {
        match item {
            Item::PracticeNow => Action::PracticeNow,
            Item::Flashcard => Action::Flashcard,
            Item::Summary => Action::Summary,
            Item::Pause => Action::TogglePause,
            Item::Ambient => Action::ToggleAmbient,
            Item::Quit => Action::Quit,
            Item::MyLessons => {
                self.sets_open = Some(Browser::new());
                self.sets_note.clear();
                Action::None
            }
            Item::LevelUp => {
                let Some(next) = self.level_offer.take() else { return Action::None };
                self.sel = GAME.iter().position(|i| *i == Item::Level).unwrap_or(0);
                if !self.level_yes {
                    return Action::LevelStay;
                }
                s.max_level = next;
                Action::Changed(Item::Level)
            }
            Item::TestMic => Action::TestMic,
            Item::TestVoices => Action::TestVoices,
            Item::Endpoint | Item::SttEndpoint => {
                let url = if item == Item::Endpoint { &s.tts_url } else { &s.stt_url };
                self.edit = Some((item, url.clone()));
                self.test_result = T::AddressTyping.get(s.native).into();
                Action::None
            }
            Item::SttKey => {
                self.open_key_field(T::KeyTyping, s);
                Action::None
            }
            Item::Name => {
                self.edit = Some((item, s.learner_name.clone()));
                self.test_result = T::NameTyping.get(s.native).into();
                Action::None
            }
            other => {
                if other == Item::Topic || !self.choices(other, s).is_empty() {
                    self.open_list(other, s);
                }
                Action::None
            }
        }
    }

    pub fn key(&mut self, key: Key, s: &mut Settings) -> Action {
        let action = self.handle_key(key, s);
        self.ask_for_key(action, s)
    }

    /// Pasted text goes into the open field as if typed; nothing happens
    /// when no field is open. Line breaks and tabs are dropped.
    pub fn paste(&mut self, text: &str, s: &mut Settings) {
        if self.edit.is_none() {
            return;
        }
        for c in text.chars().filter(|c| !c.is_control()) {
            self.edit_key(Key::Char(c), s);
        }
    }

    /// A learner never asked their first name gets the field open, once
    /// (#340): true when it opened, so the app shows the panel.
    pub fn ask_for_name(&mut self, s: &Settings) -> bool {
        if s.learner_name_asked || !s.learner_name.is_empty() {
            return false;
        }
        self.show(Tab::Game);
        self.sel = self.items().iter().position(|i| *i == Item::Name).unwrap_or(0);
        self.edit = Some((Item::Name, String::new()));
        self.test_result = T::NameAsk.get(s.native).into();
        true
    }

    /// Groq was just chosen without a key: the key field opens at once, so
    /// the learner is not left with a recognizer that refuses every answer.
    fn ask_for_key(&mut self, action: Action, s: &Settings) -> Action {
        if action == Action::Changed(Item::SttEngine) && s.stt_engine == SttEngine::Groq && s.stt_key.trim().is_empty()
        {
            self.list = None;
            self.open_key_field(T::SttKeyMissing, s);
        }
        action
    }

    /// Moves to the key row and opens its field, empty, with `note` under it.
    fn open_key_field(&mut self, note: T, s: &Settings) {
        self.sel = self.items().iter().position(|i| *i == Item::SttKey).unwrap_or(self.sel);
        self.edit = Some((Item::SttKey, String::new()));
        self.test_result = note.get(s.native).into();
    }

    fn handle_key(&mut self, key: Key, s: &mut Settings) -> Action {
        if self.edit.is_some() {
            return self.edit_key(key, s);
        }
        if self.list.is_some() {
            return self.list_key(key, s);
        }
        if self.sets_open.is_some() {
            return self.sets_key(key, s);
        }
        let n = self.items().len();
        match key {
            // PROGRESSO has nothing to select.
            Key::Up | Key::Down | Key::Left | Key::Right | Key::Enter if n == 0 => Action::None,
            Key::Up => {
                self.sel = (self.sel + n - 1) % n;
                Action::None
            }
            Key::Down => {
                self.sel = (self.sel + 1) % n;
                Action::None
            }
            Key::Left | Key::Right if self.item() == Item::LevelUp => {
                self.level_yes = !self.level_yes;
                Action::None
            }
            Key::Left => self.change(self.item(), s, false),
            Key::Right => self.change(self.item(), s, true),
            Key::Enter => self.activate(self.item(), s),
            Key::Tab => {
                self.switch_tab();
                Action::None
            }
            Key::Esc => Action::Close,
            Key::Char(_) | Key::Backspace => Action::None,
        }
    }

    /// Click at art coordinates: tabs switch pages; rows select and activate
    /// (a choice row opens its list); a click on an open list's row picks it.
    pub fn click(&mut self, x: i32, y: i32, s: &mut Settings) -> Action {
        let action = self.handle_click(x, y, s);
        self.ask_for_key(action, s)
    }

    fn handle_click(&mut self, x: i32, y: i32, s: &mut Settings) -> Action {
        if !(0..WIDTH).contains(&x) {
            return Action::None;
        }
        if (TABS_Y..TABS_Y + ROW_H).contains(&y) {
            self.close_list();
            let want = TABS[(x * TABS.len() as i32 / WIDTH) as usize].0;
            if want != self.tab {
                self.show(want);
            }
            return Action::None;
        }
        if let Some(list) = self.list {
            let shown = (y >= LIST_TOP).then(|| ((y - LIST_TOP) / ROW_H) as usize).filter(|r| *r < LIST_ROWS);
            let Some(row) = shown.map(|r| list.top + r).filter(|r| *r < self.list_len(list.item, s)) else {
                return Action::None;
            };
            if list.item == Item::Topic && self.topic_rows().get(row) == Some(&TopicRow::Yours) {
                return Action::None;
            }
            self.list = Some(List { cursor: row, ..list });
            return self.pick(row, s);
        }
        if let Some(mut b) = self.sets_open {
            let len = b.lines(&self.sets, s.native).len();
            let top = Self::sets_top(b.cursor);
            let shown = (y >= LIST_TOP).then(|| ((y - LIST_TOP) / ROW_H) as usize).filter(|r| *r < SETS_ROWS);
            let Some(row) = shown.map(|r| top + r).filter(|r| *r < len) else { return Action::None };
            self.sets_note.clear();
            let outcome = b.pick(row, &self.sets);
            self.sets_open = Some(b);
            return self.sets_outcome(outcome, s);
        }
        if y < TOP {
            return Action::None;
        }
        let row = ((y - TOP) / ROW_H) as usize;
        if row >= self.items().len() {
            return Action::None;
        }
        self.sel = row;
        if self.items()[row] == Item::LevelUp {
            // A click on "yes" or "not now" confirms it; on the label it only selects.
            let (yes_x, not_x) = self.offer_x(s.native);
            match x {
                x if x >= not_x - 3 => self.level_yes = false,
                x if x >= yes_x - 3 => self.level_yes = true,
                _ => return Action::None,
            }
        }
        self.activate(self.items()[row], s)
    }

    /// The offer row's two answers: "yes → A1" and "not now".
    fn offer_words(&self, n: Native) -> (String, &'static str) {
        let next = self.level_offer.as_deref().map(|l| crate::lang::text::level(n, l)).unwrap_or_default();
        (T::LevelUpYes.fill(n, &[&next]), T::LevelUpNotNow.get(n))
    }

    /// Where "yes" and "not now" start on the offer row.
    fn offer_x(&self, n: Native) -> (i32, i32) {
        let (yes, not_now) = self.offer_words(n);
        let not_x = WIDTH - 6 - font::text_width(not_now);
        (not_x - 12 - font::text_width(&yes), not_x)
    }

    /// Under an ambient listening row: what it does, and how a server gets
    /// on the list. Under a Kokoro voice row: who the voice is (gender, language and
    /// accent, read from its id), or which one "automática" plays.
    pub fn voice_note(&self, s: &Settings) -> Option<String> {
        if self.tab != Tab::Audio {
            return None;
        }
        match self.item() {
            Item::Ambient => return Some(T::AmbientNote.get(s.native).into()),
            Item::AmbientEngine if self.choices(Item::AmbientEngine, s).len() == 1 => {
                return Some(T::AmbientServerNote.get(s.native).into());
            }
            _ => {}
        }
        if s.tts_engine != TtsEngine::Http {
            return None;
        }
        let (voice, lang) = match self.item() {
            Item::VoiceNative => (&s.voice_native, s.native.code()),
            Item::VoiceLearning => (&s.voice_learning, s.learning.as_str()),
            _ => return None,
        };
        if voice.is_empty() {
            return kokoro_default(lang)
                .and_then(kokoro_voice)
                .map(|k| T::VoiceAutoUses.fill(s.native, &[&k.describe(s.native)]));
        }
        kokoro_voice(voice).map(|k| k.describe(s.native))
    }

    /// Languages this native can learn: never their own, nor a built-in deck
    /// with no version for them (written for another native, no overlay).
    fn learnable(&self, native: Native) -> Vec<String> {
        offered(&self.languages, native, Deck::builtin_languages(), &Deck::languages_for(native))
    }

    fn value(&self, item: Item, s: &Settings) -> String {
        let n = s.native;
        let auto = |v: &str, empty: T| if v.is_empty() { empty.get(n).to_string() } else { v.to_string() };
        let yes_no = |on: bool| if on { T::Yes } else { T::No }.get(n).to_string();
        match item {
            Item::Native => language_name(n, n.code()),
            Item::Language => language_name(n, &s.learning),
            Item::Commitment => s.commitment.label(n).into(),
            Item::Topic => {
                topics_label(n, &s.topics, |k| self.topic_name(n, k)).unwrap_or_else(|| T::AllTopicsShort.get(n).into())
            }
            Item::MyLessons => match self.sets.as_slice() {
                [] => T::MyLessonsNone.get(n).into(),
                [one] => text::mine(&one.title),
                all => T::MyLessonsCount.fill(n, &[&all.len()]),
            },
            Item::Level if s.max_level == PRE_A1 => T::LevelBeginner.get(n).into(),
            Item::Level => T::LevelUpTo.fill(n, &[&s.max_level]),
            Item::Practice => match s.practice {
                Practice::Auto => T::PracticeAuto,
                Practice::Repeat => T::PracticeRepeat,
                Practice::Recall => T::PracticeRecall,
            }
            .get(n)
            .into(),
            Item::Exercise => match s.exercise {
                Exercise::Phrases => T::ExercisePhrases,
                Exercise::Questions => T::ExerciseQuestions,
                Exercise::Dialogues => T::ExerciseDialogues,
            }
            .get(n)
            .into(),
            Item::DialogueTurns => match s.dialogue_turns {
                0 => T::DialogueTurnsRandom.fill(n, &[DIALOGUE_TURNS.start(), DIALOGUE_TURNS.end()]),
                t => T::DialogueTurns.fill(n, &[&t]),
            },
            Item::Answer => s.answer.label(n).into(),
            Item::Goal => T::GoalPhrases.fill(n, &[&s.daily_goal]),
            Item::Mode => match s.mode {
                WindowMode::Auto => T::ModeAuto,
                WindowMode::Window => T::ModeWindow,
                WindowMode::Overlay => T::ModeOverlay,
            }
            .get(n)
            .into(),
            Item::Pause => if self.paused { T::Paused } else { T::Active }.get(n).into(),
            Item::Mic => auto(&s.mic, T::SystemDefault),
            Item::Speaker => auto(&s.speaker, T::SystemDefault),
            Item::Ambient => if self.ambient { T::AmbientOn } else { T::AmbientOff }.get(n).into(),
            Item::AmbientDevice => auto(&s.ambient_device, T::SystemDefault),
            Item::ReplayVoice => yes_no(s.replay_voice),
            Item::SoundEffects => yes_no(s.sound_effects),
            Item::Endpoint => s.tts_url.split_once("://").map_or(s.tts_url.as_str(), |(_, r)| r).into(),
            Item::SttEngine => engine_label(s.stt_engine, n).into(),
            Item::AmbientEngine => engine_label(s.ambient_engine, n).into(),
            Item::Name if s.learner_name.is_empty() => T::NameNone.get(n).into(),
            Item::Name => s.learner_name.clone(),
            Item::SttKey if s.stt_key.trim().is_empty() => T::KeyNone.get(n).into(),
            Item::SttKey => mask_key(&s.stt_key),
            Item::SttEndpoint if s.stt_url.is_empty() => T::AddressNone.get(n).into(),
            Item::SttEndpoint => s.stt_url.split_once("://").map_or(s.stt_url.as_str(), |(_, r)| r).into(),
            Item::Engine => match s.tts_engine {
                TtsEngine::System => T::EngineSystem.get(n).into(),
                TtsEngine::Http => "HTTP (Kokoro…)".into(),
                TtsEngine::Command => T::EngineCommand.get(n).into(),
            },
            Item::VoiceNative | Item::VoiceLearning => {
                let v = if item == Item::VoiceNative { &s.voice_native } else { &s.voice_learning };
                match kokoro_voice(v).filter(|_| s.tts_engine == TtsEngine::Http) {
                    Some(k) => k.short(n),
                    None => auto(v, T::VoiceAuto),
                }
            }
            key if KEYS.contains(&key) => {
                let combo = hotkey(&mut s.clone(), key).cloned().unwrap_or_default();
                if self.keys_taken.contains(&combo) { T::KeyTaken.fill(n, &[&combo]) } else { combo }
            }
            _ => String::new(),
        }
    }

    /// `value` cut to what the label leaves of the row, with the brackets a
    /// selected row adds, so selecting it does not change the text.
    fn row_value(&self, item: Item, s: &Settings) -> String {
        let label = font::text_width(Self::label(item, s.native));
        fit(&self.value(item, s), WIDTH - 10 - label - font::ADVANCE - font::text_width("<  >") - 6)
    }

    fn label(item: Item, native: Native) -> &'static str {
        match item {
            Item::Name => T::ItemName,
            Item::Native => T::ItemNative,
            Item::Language => T::ItemLanguage,
            Item::Commitment => T::ItemCommitment,
            Item::Topic => T::ItemTopic,
            Item::MyLessons => T::ItemMyLessons,
            Item::Level => T::ItemLevel,
            Item::Practice => T::ItemPractice,
            Item::Exercise => T::ItemExercise,
            Item::DialogueTurns => T::ItemDialogueTurns,
            Item::Answer => T::ItemAnswer,
            Item::Goal => T::ItemGoal,
            Item::Mode => T::ItemMode,
            Item::PracticeNow => T::ItemPracticeNow,
            Item::Flashcard => T::ItemFlashcard,
            Item::Summary => T::ItemSummary,
            Item::Pause => T::ItemPause,
            Item::Quit => T::ItemQuit,
            Item::LevelUp => T::ItemLevelUp,
            Item::Mic => T::ItemMic,
            Item::TestMic => T::ItemTestMic,
            Item::Engine => T::ItemEngine,
            Item::Endpoint => T::ItemEndpoint,
            Item::SttEngine => T::ItemSttEngine,
            Item::SttEndpoint => T::ItemSttEndpoint,
            Item::SttKey => T::ItemSttKey,
            Item::VoiceNative => T::ItemVoiceNative,
            Item::VoiceLearning => T::ItemVoiceLearning,
            Item::TestVoices => T::ItemTestVoices,
            Item::Speaker => T::ItemSpeaker,
            Item::ReplayVoice => T::ItemReplayVoice,
            Item::SoundEffects => T::ItemSoundEffects,
            Item::Ambient => T::ItemAmbient,
            Item::AmbientDevice => T::ItemAmbientDevice,
            Item::AmbientEngine => T::ItemAmbientEngine,
            Item::KeyPractice => T::ItemKeyPractice,
            Item::KeyAssist => T::ItemKeyAssist,
            Item::KeyRecap => T::ItemKeyRecap,
            Item::KeyPanel => T::ItemKeyPanel,
            Item::KeyGrab => T::ItemKeyGrab,
            Item::KeyProgress => T::ItemKeyProgress,
            Item::KeyAmbient => T::ItemKeyAmbient,
            Item::KeyFlashcard => T::ItemKeyFlashcard,
        }
        .get(native)
    }

    /// The PROGRESSO tab; returns where its last line ends.
    fn draw_progress(&self, c: &mut Canvas, n: Native, ink: Rgba, dim: Rgba, accent: Rgba) -> i32 {
        let gold = hex(0xffd64a);
        let Some(p) = &self.progress else {
            font::draw(c, 6, TOP - 2, T::Loading.get(n), dim);
            return TOP - 2 + font::LINE_H;
        };
        let o = p.overall;
        let head = T::ProgressHead.fill(n, &[&o.known, &o.total, &o.percent(), &o.learning]);
        font::draw(c, 6, TOP - 2, &fit(&head, WIDTH - 12), ink);
        for (k, (stage, t)) in p.stages.iter().enumerate() {
            let y = TOP + (k as i32 + 1) * ROW_H;
            let here = p.current == Some(*stage);
            if here {
                font::draw(c, 3, y - 2, ">", gold);
            }
            font::draw(c, 10, y - 2, stage.label(n), if here { gold } else { ink });
            meter(c, 76, y + 3, 100, *t);
            let n = format!("{}/{}", t.known, t.total);
            font::draw(c, WIDTH - font::text_width(&n) - 6, y - 2, &n, accent);
        }
        let mut y = TOP + 4 * ROW_H + 2;
        if let Some(line) = text::streak(n, p.streak.days, p.streak.done_today) {
            font::draw(c, 6, y - 2, &fit(&line, WIDTH - 12), if p.streak.done_today { gold } else { hex(0xffb03a) });
            y += ROW_H;
        }
        if p.learning.is_empty() && p.next_up.is_empty() {
            font::draw(c, 6, y - 2, T::KnowsAll.get(n), gold);
        } else {
            font::draw(c, 6, y - 2, T::LearningNow.get(n), dim);
            for it in p.learning.iter().take(4) {
                y += ROW_H - 1;
                font::draw(c, 10, y - 2, &fit(&format!("{} = {}", it.say, it.meaning), WIDTH - 16), ink);
            }
            if !p.next_up.is_empty() {
                y += ROW_H + 1;
                let next: Vec<&str> = p.next_up.iter().map(|i| i.say.as_str()).collect();
                font::draw(c, 6, y - 2, &fit(&T::NextUp.fill(n, &[&next.join(" · ")]), WIDTH - 12), dim);
            }
        }
        if p.questions.is_empty() {
            return y - 2 + font::LINE_H;
        }
        draw_questions(c, p, y + ROW_H + 1, n, |k| self.topic_name(n, k), [ink, dim, accent])
    }

    /// Row `row` of an open list: its text, whether it is the current option
    /// (or ticked), and, for a topic, how many phrases and questions it has
    /// at this level (#372).
    fn list_row(
        &self,
        item: Item,
        row: usize,
        s: &Settings,
        options: &[Settings],
    ) -> (String, bool, Option<(usize, usize)>) {
        let n = s.native;
        if item == Item::Level && !self.levels.is_empty() {
            let ticked = |t: &&TopicLevels| s.topics.is_empty() || s.topics.contains(&t.key);
            let adds = self.levels.iter().filter(ticked).fold((0, 0), |(p, q), t| (p + t.at[row].0, q + t.at[row].1));
            return (self.value(item, &options[row]), Some(row) == self.current(item, s, options), Some(adds));
        }
        if item != Item::Topic {
            return (self.value(item, &options[row]), Some(row) == self.current(item, s, options), None);
        }
        match self.topic_rows().get(row).copied().unwrap_or(TopicRow::All) {
            TopicRow::All => {
                let sum = self.topics.iter().fold((0, 0), |(p, q), t| (p + t.phrases, q + t.questions));
                (T::AllTopics.get(n).into(), s.topics.is_empty(), Some(sum))
            }
            TopicRow::Yours => (T::YourLessons.get(n).into(), false, None),
            TopicRow::Topic(i) => {
                let t = &self.topics[i];
                (self.topic_name(n, &t.key), s.topics.contains(&t.key), Some((t.phrases, t.questions)))
            }
        }
    }

    /// Whether the options of `item` are the machine's outputs.
    fn lists_outputs(item: Item) -> bool {
        matches!(item, Item::Speaker | Item::AmbientDevice)
    }

    /// The output on a row of those lists; "" = the system's default.
    fn output_at(&self, row: usize) -> &str {
        row.checked_sub(1).and_then(|i| self.speakers.get(i)).map_or("", String::as_str)
    }

    /// A list of outputs is open: their levels are wanted.
    pub fn picks_output(&self) -> bool {
        self.list.is_some_and(|l| Self::lists_outputs(l.item))
    }

    /// The newest level of each output: its wave moves one bar.
    pub fn hear_outputs(&mut self, now: Vec<(String, f32)>) {
        let before = std::mem::take(&mut self.output_levels);
        self.output_levels = now
            .into_iter()
            .map(|(name, level)| {
                let mut bars = before.iter().find(|(n, _)| *n == name).map_or([0.0; WAVE_BARS], |(_, b)| *b);
                bars.rotate_left(1);
                bars[WAVE_BARS - 1] = level;
                (name, bars)
            })
            .collect();
    }

    /// Where the checklist's two count columns end, phrases then questions,
    /// for a list whose rows end at `right`: each column is as wide as its
    /// header (#372).
    fn count_columns(n: Native, right: i32) -> (i32, i32) {
        let questions = right;
        (questions - font::text_width(T::ColumnQuestions.get(n)) - 4, questions)
    }

    /// The width a topic name has in the checklist, between its box and its
    /// phrase count (`phrases`).
    fn topic_room(n: Native, right: i32, phrases: usize) -> i32 {
        Self::count_columns(n, right).0 - font::text_width(&phrases.to_string()) - 4 - (10 + 12)
    }

    /// The first set row shown with the cursor on `cursor` (#623).
    fn sets_top(cursor: usize) -> usize {
        (cursor + 1).saturating_sub(SETS_ROWS)
    }

    /// "Minhas lições" open over the rows (#623): its header, a row per set
    /// (tick = on, learned/lessons on the right) or per action, then a line
    /// on what is shown or on what was just done.
    fn draw_sets(&self, c: &mut Canvas, b: Browser, n: Native, time: f32) {
        let (ink, dim, accent, gold, sel_bg) =
            (hex(0xe6ecff), hex(0x8f96d8), hex(0x9be8ff), hex(0xffd64a), hex(0x2a5a9a));
        font::draw(c, 6, TOP - 2, &fit(&b.heading(&self.sets, n), WIDTH - 12), gold);
        let lines = b.lines(&self.sets, n);
        let top = Self::sets_top(b.cursor);
        let right = WIDTH - 6;
        for (row, line) in lines.iter().enumerate().skip(top).take(SETS_ROWS) {
            let y = LIST_TOP + (row - top) as i32 * ROW_H;
            let here = row == b.cursor;
            if here {
                c.rect(2, y, right - 1, ROW_H, sel_bg);
                if (time * 3.0) as i32 % 2 == 0 {
                    font::draw(c, 3, y - 2, ">", hex(0xffffff));
                }
            }
            let mut x = 10;
            if let Some(on) = line.tick {
                let col = if on { gold } else { dim };
                c.rect(x, y + 2, 8, 1, col);
                c.rect(x, y + 9, 8, 1, col);
                c.rect(x, y + 2, 1, 8, col);
                c.rect(x + 7, y + 2, 1, 8, col);
                if on {
                    c.rect(x + 2, y + 4, 4, 4, gold);
                }
                x += 12;
            }
            let count_w = font::text_width(&line.right);
            font::draw(c, right - count_w, y - 2, &line.right, if here { hex(0xffffff) } else { accent });
            let off = line.tick == Some(false);
            let col = if here {
                hex(0xffffff)
            } else if off {
                dim
            } else {
                ink
            };
            font::draw(c, x, y - 2, &fit(&line.text, right - count_w - 6 - x), col);
        }
        let note = if self.sets_note.is_empty() { b.hint(&self.sets, n) } else { &self.sets_note };
        let note_y = LIST_TOP + SETS_ROWS as i32 * ROW_H + 2;
        for (k, line) in font::wrap(note, WIDTH - 12).iter().take(3).enumerate() {
            font::draw(c, 6, note_y + k as i32 * (ROW_H - 1), line, if self.sets_note.is_empty() { dim } else { ink });
        }
        let foot = if b.view == super::my_lessons::View::Sets && !self.sets.is_empty() {
            T::MyLessonsFooter
        } else {
            T::PickerFooter
        };
        font::draw(c, 6, c.h - 13, &fit(foot.get(n), WIDTH - 12), dim);
    }

    /// An open list over the rows: header, every option (scrolling when
    /// long), the current one marked; topics as a checklist with counts.
    fn draw_list(&self, c: &mut Canvas, list: List, s: &Settings, time: f32) {
        let n = s.native;
        let (ink, dim, accent, gold, sel_bg) =
            (hex(0xe6ecff), hex(0x8f96d8), hex(0x9be8ff), hex(0xffd64a), hex(0x2a5a9a));
        let checklist = list.item == Item::Topic;
        let label = Self::label(list.item, n);
        font::draw(c, 6, TOP - 2, label, gold);
        let options = if checklist { Vec::new() } else { self.choices(list.item, s) };
        let len = self.list_len(list.item, s);
        let scrolls = len > LIST_ROWS;
        let right = WIDTH - if scrolls { 10 } else { 6 };
        // The count column of the exercise being practiced is lit (#372).
        let questions = s.exercise.asks_questions();
        let (phrase_col, question_col) = Self::count_columns(n, right);
        // The level list counts what each level adds (#376).
        let per_level = list.item == Item::Level && !self.levels.is_empty();
        if checklist || per_level {
            let (ph, qh) = (T::ColumnPhrases.get(n), T::ColumnQuestions.get(n));
            font::draw(c, phrase_col - font::text_width(ph), TOP - 2, ph, if questions { dim } else { accent });
            font::draw(c, question_col - font::text_width(qh), TOP - 2, qh, if questions { accent } else { dim });
            let hint =
                if checklist { Some(T::ChecklistNoneIsAll) } else { (!s.topics.is_empty()).then_some(T::TickedTopics) };
            if let Some(hint) = hint {
                let x = 6 + font::text_width(label) + 8;
                let hint = fit(hint.get(n), phrase_col - font::text_width(ph) - 8 - x);
                font::draw(c, x, TOP - 2, &hint, dim);
            }
        }
        let rows = if checklist { self.topic_rows() } else { Vec::new() };
        for row in list.top..(list.top + LIST_ROWS).min(len) {
            let y = LIST_TOP + (row - list.top) as i32 * ROW_H;
            if rows.get(row) == Some(&TopicRow::Yours) {
                // The header over the learner's own sets (#651): a label and a rule, no box.
                let head = T::YourLessons.get(n);
                font::draw(c, 10, y - 2, head, gold);
                let x = 10 + font::text_width(head) + 6;
                c.rect(x, y + ROW_H / 2, right - 4 - x, 1, dim);
                continue;
            }
            let here = row == list.cursor;
            if here {
                c.rect(2, y, right - 1, ROW_H, sel_bg);
                if (time * 3.0) as i32 % 2 == 0 {
                    font::draw(c, 3, y - 2, ">", hex(0xffffff));
                }
            }
            let (text, on, counts) = self.list_row(list.item, row, s, &options);
            let mut x = 10;
            if checklist {
                let col = if on { gold } else { dim };
                c.rect(x, y + 2, 8, 1, col);
                c.rect(x, y + 9, 8, 1, col);
                c.rect(x, y + 2, 1, 8, col);
                c.rect(x + 7, y + 2, 1, 8, col);
                if on {
                    c.rect(x + 2, y + 4, 4, 4, gold);
                }
                x += 12;
            } else if on && counts.is_none() {
                font::draw(c, right - font::text_width("✓"), y - 2, "✓", gold);
            }
            let outputs = Self::lists_outputs(list.item);
            // Beside the ✓'s place, whether this row has one or not.
            let wave_x = right - 10 - WAVE_W;
            let room = match counts {
                None if outputs => wave_x - x - 4,
                Some((p, _)) if checklist => Self::topic_room(n, right, p),
                Some((p, _)) => Self::topic_room(n, right, p) + 12 - if on { 10 } else { 0 },
                None => right - x - 6 - if on { 10 } else { 0 },
            };
            // A topic with nothing for this exercise stays tickable, dimmed.
            let empty = counts.is_some_and(|(p, q)| if questions { q == 0 } else { p == 0 });
            let col = if here {
                hex(0xffffff)
            } else if on {
                gold
            } else if empty {
                dim
            } else {
                ink
            };
            let text = fit(&text, room);
            font::draw(c, x, y - 2, &text, col);
            if outputs && let Some((_, levels)) = self.output_levels.iter().find(|(n, _)| *n == self.output_at(row)) {
                wave(c, wave_x, y, levels, hex(0x7dff9b), dim);
            }
            if on && !checklist && counts.is_some() {
                // The ✓ sits beside the name, clear of the counts.
                font::draw(c, x + font::text_width(&text) + 4, y - 2, "✓", gold);
            }
            if let Some((p, q)) = counts {
                let lit = if here { hex(0xffffff) } else { accent };
                let (pc, qc) = if questions { (dim, lit) } else { (lit, dim) };
                // Past pre-A1 a level row shows what it adds to the one before.
                let plus = if per_level && row > 0 { "+" } else { "" };
                let (p, q) = (format!("{plus}{p}"), format!("{plus}{q}"));
                font::draw(c, phrase_col - font::text_width(&p), y - 2, &p, pc);
                font::draw(c, question_col - font::text_width(&q), y - 2, &q, qc);
            }
        }
        if scrolls {
            let track = LIST_ROWS as i32 * ROW_H;
            let thumb = (track * LIST_ROWS as i32 / len as i32).max(6);
            let at = (track - thumb) * list.top as i32 / (len - LIST_ROWS) as i32;
            c.rect(WIDTH - 6, LIST_TOP, 3, track, hex(0x1d2a5a));
            c.rect(WIDTH - 6, LIST_TOP + at, 3, thumb, accent);
        }
        let foot = if checklist { T::ChecklistFooter } else { T::PickerFooter };
        font::draw(c, 6, c.h - 13, &fit(foot.get(n), WIDTH - 12), dim);
    }

    pub fn draw(&self, c: &mut Canvas, s: &Settings, time: f32) {
        let n = s.native;
        let (bg, ink, dim, accent, sel_bg): (Rgba, Rgba, Rgba, Rgba, Rgba) =
            (hex(0x0e0c2c), hex(0xe6ecff), hex(0x8f96d8), hex(0x9be8ff), hex(0x2a5a9a));
        c.clear(bg);
        for x in 0..c.w {
            c.set(x, 0, hex(0x4ea2d8));
            c.set(x, c.h - 1, hex(0x4ea2d8));
        }
        font::draw(c, 6, 1, T::PanelTitle.get(n), hex(0xffd64a));
        let tab_w = WIDTH / TABS.len() as i32;
        for (i, (tab, name)) in TABS.iter().enumerate() {
            let x0 = i as i32 * tab_w;
            let on = *tab == self.tab;
            c.rect(x0 + 2, TABS_Y, tab_w - 4, ROW_H, if on { hex(0x2a1650) } else { hex(0x151233) });
            if on {
                c.rect(x0 + 2, TABS_Y + ROW_H - 1, tab_w - 4, 1, hex(0xb46cff));
            }
            let name = name.get(n);
            let tw = font::text_width(name);
            font::draw(c, x0 + (tab_w - tw) / 2, TABS_Y - 2, name, if on { hex(0xffffff) } else { dim });
        }
        if self.tab == Tab::Progress {
            self.draw_progress(c, n, ink, dim, accent);
            font::draw(c, 6, c.h - 13, T::ProgressFooter.get(n), dim);
            return;
        }
        if let Some(list) = self.list {
            self.draw_list(c, list, s, time);
            return;
        }
        if let Some(b) = self.sets_open {
            self.draw_sets(c, b, n, time);
            return;
        }
        for (i, item) in self.items().iter().enumerate() {
            let y = TOP + i as i32 * ROW_H;
            let selected = i == self.sel;
            if selected {
                c.rect(2, y, c.w - 4, ROW_H, sel_bg);
                if (time * 3.0) as i32 % 2 == 0 {
                    font::draw(c, 3, y - 2, ">", hex(0xffffff));
                }
            }
            font::draw(c, 10, y - 2, Self::label(*item, n), if selected { hex(0xffffff) } else { ink });
            if let Some((target, buf)) = &self.edit
                && target == item
            {
                // The end of what is typed, so the cursor stays in view.
                let room = c.w - 70;
                let mut shown: String = if *target == Item::SttKey { hidden(buf) } else { buf.clone() };
                while font::text_width(&shown) > room - 8 && !shown.is_empty() {
                    shown.remove(0);
                }
                let cursor = if (time * 3.0) as i32 % 2 == 0 { "_" } else { " " };
                let text = format!("{shown}{cursor}");
                let w = font::text_width(&text);
                c.rect(c.w - room - 6, y, room + 2, ROW_H, hex(0x151233));
                font::draw(c, c.w - w - 6, y - 2, &text, hex(0xffd64a));
                continue;
            }
            if *item == Item::LevelUp {
                let (yes, not_now) = self.offer_words(n);
                let (yes_x, not_x) = self.offer_x(n);
                let chosen = |on: bool| match (on, selected) {
                    (true, true) => hex(0xffffff),
                    (true, false) => accent,
                    (false, _) => dim,
                };
                font::draw(c, yes_x, y - 2, &yes, chosen(self.level_yes));
                font::draw(c, not_x, y - 2, not_now, chosen(!self.level_yes));
                continue;
            }
            let value = self.row_value(*item, s);
            if !value.is_empty() {
                let text = if selected { format!("< {value} >") } else { value };
                let w = font::text_width(&text);
                font::draw(c, c.w - w - 6, y - 2, &text, if selected { hex(0xffffff) } else { accent });
            }
        }
        let foot_y = TOP + GAME.len() as i32 * ROW_H + 2;
        if self.tab == Tab::Audio {
            let y = TOP + AUDIO.len() as i32 * ROW_H + 6;
            if let Some(level) = self.meter {
                let lit = ((level.sqrt() * 2.2).clamp(0.0, 1.0) * 20.0).round() as i32;
                for i in 0..20 {
                    let col = if i >= lit {
                        hex(0x1d2a5a)
                    } else if i < 12 {
                        hex(0x7dff9b)
                    } else if i < 17 {
                        hex(0xffd64a)
                    } else {
                        hex(0xff6b6b)
                    };
                    c.rect(10 + i * 5, y + 2, 4, 6, col);
                }
                font::draw(c, 116, y - 1, T::SaySomething.get(n), accent);
            }
            let note = self.meter.is_none().then(|| self.voice_note(s)).flatten();
            let text = note.as_deref().unwrap_or(&self.test_result);
            for (k, line) in font::wrap(text, WIDTH - 16).iter().take(3).enumerate() {
                font::draw(c, 6, y + 10 + k as i32 * (ROW_H - 1), line, hex(0xe6ecff));
            }
        } else if self.tab == Tab::Keys {
            let y = TOP + KEYS.len() as i32 * ROW_H + 6;
            for (k, line) in font::wrap(T::KeysHelp.get(n), WIDTH - 16).iter().enumerate() {
                font::draw(c, 6, y + k as i32 * (ROW_H - 1), line, dim);
            }
        } else if self.level_offer.is_none() {
            // While the name is typed, what to do takes the status line's place (#340).
            let typing_name = matches!(self.edit, Some((Item::Name, _)));
            let line = if typing_name { &self.test_result } else { &self.status };
            font::draw(c, 6, foot_y - 2, &fit(line, WIDTH - 12), if typing_name { hex(0xe6ecff) } else { accent });
        }
        font::draw(c, 6, c.h - 13, T::PanelFooter.get(n), dim);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(key: &str, phrases: usize, questions: usize) -> TopicCount {
        TopicCount { key: key.into(), phrases, questions, set: None }
    }

    /// A topic from one of the learner's own sets, named `title` (#651).
    fn yours(key: &str, title: &str, phrases: usize) -> TopicCount {
        TopicCount { set: Some(title.into()), ..count(key, phrases, 0) }
    }

    fn menu() -> Menu {
        let mut m = Menu::new(vec!["en".into(), "es".into()], vec![count("trabalho", 12, 5), count("viagem", 8, 0)]);
        m.mics = vec!["USB Mic".into(), "Laptop Mic".into()];
        m.voices_learning = vec!["af_heart".into(), "am_adam".into()];
        m
    }

    fn select(m: &mut Menu, item: Item) {
        while !m.items().contains(&item) {
            m.switch_tab();
        }
        m.sel = m.items().iter().position(|i| *i == item).unwrap();
    }

    #[test]
    fn arrows_change_the_selected_setting_and_report_it() {
        let mut m = menu();
        let mut s = Settings::default();
        select(&mut m, Item::Language);
        assert_eq!(m.key(Key::Right, &mut s), Action::Changed(Item::Language));
        assert_eq!(s.learning, "es");
        assert_eq!(m.key(Key::Right, &mut s), Action::Changed(Item::Language));
        assert_eq!(s.learning, "en", "wraps around");
        m.key(Key::Down, &mut s);
        m.key(Key::Right, &mut s);
        assert_eq!(s.commitment, Commitment::Committed);
    }

    fn full_menu() -> Menu {
        Menu::new(vec!["en".into(), "es".into(), "pt-BR".into()], vec![count("trabalho", 5, 0)])
    }

    #[test]
    fn my_language_cycles_and_never_leaves_you_learning_it() {
        let mut m = full_menu();
        let mut s = Settings::default();
        assert_eq!(m.item(), Item::Native, "your own language comes first");
        assert_eq!(m.value(Item::Native, &s), "português");
        assert_eq!(m.key(Key::Right, &mut s), Action::Changed(Item::Native));
        assert_eq!(s.native, Native::En);
        assert_eq!(s.learning, "es", "English speakers don't learn English: moved on to the next language");
        s.validate().unwrap();
        assert_eq!(m.value(Item::Native, &s), "English");
        assert_eq!(m.value(Item::Language, &s), "Spanish");
        assert_eq!(m.key(Key::Left, &mut s), Action::Changed(Item::Native));
        assert_eq!((s.native, s.learning.as_str()), (Native::PtBr, "es"), "still learnable: kept");
    }

    #[test]
    fn the_language_row_skips_your_own_language() {
        let mut m = full_menu();
        for native in Native::ALL {
            let learning = if native == Native::En { "es" } else { "en" };
            let mut s = Settings { native, learning: learning.into(), ..Default::default() };
            select(&mut m, Item::Language);
            let mut seen = Vec::new();
            for _ in 0..4 {
                m.key(Key::Right, &mut s);
                seen.push(s.learning.clone());
                s.validate().unwrap();
            }
            assert!(seen.iter().all(|l| !native.is(l)), "{native:?} offered {seen:?}");
            assert_eq!(seen.iter().collect::<std::collections::HashSet<_>>().len(), 2, "{native:?}: {seen:?}");
        }
    }

    /// #587, #588: Dutch is offered to Brazilian and English speakers alike
    /// (the English one through its overlay); switching your own language
    /// while learning it keeps Dutch.
    #[test]
    fn dutch_is_offered_to_both_natives() {
        let mut m =
            Menu::new(vec!["en".into(), "es".into(), "nl".into(), "pt-BR".into()], vec![count("trabalho", 5, 0)]);
        assert_eq!(m.learnable(Native::PtBr), ["en", "es", "nl"]);
        assert_eq!(m.learnable(Native::En), ["es", "nl", "pt-BR"]);
        assert_eq!(m.value(Item::Language, &Settings { learning: "nl".into(), ..Default::default() }), "holandês");
        let mut s = Settings { learning: "nl".into(), ..Default::default() };
        assert_eq!(m.key(Key::Right, &mut s), Action::Changed(Item::Native));
        assert_eq!((s.native, s.learning.as_str()), (Native::En, "nl"), "still learnable: kept");
        assert_eq!(m.value(Item::Language, &s), "Dutch");
    }

    /// #594: every built-in deck reaches both natives today, so the readable
    /// list comes in as data: Dutch readable only in Portuguese.
    #[test]
    fn a_builtin_language_with_no_deck_in_your_language_is_not_offered() {
        let languages: Vec<String> = ["en", "es", "nl", "pt-BR", "fr"].map(String::from).into();
        let builtin = ["en", "es", "nl", "pt-BR"];
        let readable = ["es", "pt-BR"];
        assert_eq!(
            offered(&languages, Native::En, &builtin, &readable),
            ["es", "pt-BR", "fr"],
            "no Dutch: no deck in English; French is not built in, so it stays"
        );
    }

    #[test]
    fn the_whole_panel_reads_in_english_for_an_english_speaker() {
        let mut m = full_menu();
        let s = Settings {
            native: Native::En,
            learning: "pt-BR".into(),
            topics: vec!["trabalho".into()],
            ..Default::default()
        };
        assert_eq!(Menu::label(Item::Native, s.native), "My language");
        assert_eq!(m.value(Item::Language, &s), "Portuguese");
        assert_eq!(m.value(Item::Topic, &s), "work", "topic keys read in English");
        assert_eq!(m.value(Item::Answer, &s), "all");
        assert_eq!(m.value(Item::Goal, &s), "10 phrases");
        select(&mut m, Item::Endpoint);
        let mut s2 = s.clone();
        m.key(Key::Enter, &mut s2);
        assert_eq!(m.test_result, T::AddressTyping.get(Native::En));
        for tab in [Tab::Game, Tab::Audio, Tab::Progress] {
            m.tab = tab;
            let mut c = Canvas::new(WIDTH, HEIGHT);
            m.draw(&mut c, &s, 0.0);
            assert_eq!(c.opaque_in(0, 0, WIDTH, HEIGHT), (WIDTH * HEIGHT) as usize);
        }
    }

    #[test]
    fn the_exercise_row_offers_dialogues_and_the_dialogue_row_its_length() {
        let mut m = menu();
        let mut s = Settings::default();
        select(&mut m, Item::Exercise);
        let mut exercises = vec![m.value(Item::Exercise, &s)];
        for _ in 0..3 {
            assert_eq!(m.key(Key::Right, &mut s), Action::Changed(Item::Exercise));
            exercises.push(m.value(Item::Exercise, &s));
        }
        assert_eq!(exercises, ["frases", "perguntas", "diálogos", "frases"]);
        select(&mut m, Item::DialogueTurns);
        assert_eq!(Menu::label(Item::DialogueTurns, Native::PtBr), "Diálogo");
        let mut lengths = vec![m.value(Item::DialogueTurns, &s)];
        for _ in 0..6 {
            assert_eq!(m.key(Key::Right, &mut s), Action::Changed(Item::DialogueTurns));
            lengths.push(m.value(Item::DialogueTurns, &s));
        }
        let want = ["3 perguntas", "4 perguntas", "5 perguntas", "6 perguntas", "7 perguntas", "aleatório, 3 a 7"];
        assert_eq!(lengths, [&want[..], &want[..1]].concat());
        let en = Settings { native: Native::En, dialogue_turns: 0, ..s };
        assert_eq!(m.value(Item::DialogueTurns, &en), "random, 3 to 7");
    }

    #[test]
    fn every_game_row_and_the_status_fit_above_the_footer() {
        let status_y = TOP + GAME.len() as i32 * ROW_H + 2;
        assert!(status_y + font::LINE_H <= HEIGHT - 13, "status row {status_y} runs into the footer");
    }

    #[test]
    fn tab_cycles_game_audio_keys_progress_and_back() {
        let mut m = menu();
        let mut s = Settings::default();
        m.key(Key::Tab, &mut s);
        assert_eq!(m.item(), Item::Mic);
        m.key(Key::Tab, &mut s);
        assert_eq!(m.item(), Item::KeyPractice);
        m.key(Key::Tab, &mut s);
        assert_eq!(m.tab, Tab::Progress);
        m.key(Key::Tab, &mut s);
        assert_eq!(m.item(), Item::Native);
        assert_eq!(m.click(WIDTH / 2 - 10, TABS_Y + 3, &mut s), Action::None);
        assert_eq!(m.tab, Tab::Audio, "clicking the tab header switches");
        m.click(WIDTH - 10, TABS_Y + 3, &mut s);
        assert_eq!(m.tab, Tab::Progress);
    }

    #[test]
    fn a_hotkey_row_changes_the_key_and_keeps_its_modifiers() {
        let mut m = menu();
        let mut s = Settings::default();
        select(&mut m, Item::KeyPractice);
        assert_eq!(m.value(Item::KeyPractice, &s), "Ctrl+Alt+M");
        assert_eq!(m.key(Key::Right, &mut s), Action::Changed(Item::KeyPractice));
        assert_eq!(s.hotkey_challenge, "Ctrl+Alt+N");
        s.hotkey_grab = "Ctrl+Shift+G".into();
        select(&mut m, Item::KeyGrab);
        m.key(Key::Right, &mut s);
        assert_eq!(s.hotkey_grab, "Ctrl+Shift+H", "the modifiers written in the config stay");
        s.validate().unwrap();
    }

    #[test]
    fn a_hotkey_row_never_offers_a_key_another_action_holds() {
        let mut m = menu();
        let mut s = Settings::default();
        select(&mut m, Item::KeyPractice);
        m.key(Key::Enter, &mut s);
        let offered = list_texts(&m, &s);
        assert!(offered.contains(&"Ctrl+Alt+M".to_string()) && offered.contains(&"Ctrl+Alt+Y".to_string()));
        for held in ["Ctrl+Alt+J", "Ctrl+Alt+K", "Ctrl+Alt+G", "Ctrl+Alt+P", "Ctrl+Alt+H", "Ctrl+Alt+O", "Ctrl+Alt+F"] {
            assert!(!offered.contains(&held.to_string()), "{held} belongs to another action");
        }
        assert_eq!(offered.len(), 26 + 10 - 7, "every free letter and digit");
        // Stepping right from I skips J and K (recap, panel) and lands on L.
        s.hotkey_challenge = "Ctrl+Alt+I".into();
        m.close_list();
        m.key(Key::Right, &mut s);
        assert_eq!(s.hotkey_challenge, "Ctrl+Alt+L");
    }

    #[test]
    fn a_hotkey_another_program_has_is_marked_in_the_row_and_the_list() {
        let mut m = menu();
        let mut s = Settings::default();
        m.keys_taken = vec!["Ctrl+Alt+M".into()];
        assert_eq!(m.value(Item::KeyPractice, &s), "Ctrl+Alt+M (em uso)");
        assert_eq!(m.value(Item::KeyRecap, &s), "Ctrl+Alt+J", "only the taken one");
        s.native = Native::En;
        assert_eq!(m.value(Item::KeyPractice, &s), "Ctrl+Alt+M (in use)");
        select(&mut m, Item::KeyPractice);
        m.key(Key::Enter, &mut s);
        let marked: Vec<String> = list_texts(&m, &s).into_iter().filter(|t| t.contains("in use")).collect();
        assert_eq!(marked, vec!["Ctrl+Alt+M (in use)"]);
        m.key(Key::Down, &mut s);
        assert_eq!(m.key(Key::Enter, &mut s), Action::Changed(Item::KeyPractice));
        assert_eq!(m.value(Item::KeyPractice, &s), "Ctrl+Alt+N", "a free key has no mark");
    }

    #[test]
    fn the_keys_tab_draws_its_rows_and_help_inside_the_panel() {
        let mut m = menu();
        m.show(Tab::Keys);
        m.keys_taken = vec!["Ctrl+Alt+M".into()];
        for native in Native::ALL {
            let s = Settings { native, learning: "es".into(), ..Default::default() };
            let help = font::wrap(T::KeysHelp.get(native), WIDTH - 16);
            let bottom = TOP + KEYS.len() as i32 * ROW_H + 6 + help.len() as i32 * (ROW_H - 1);
            assert!(bottom <= HEIGHT - 13, "{native:?}: the help runs into the footer");
            for item in KEYS {
                let row = format!("{}  < {} >", Menu::label(*item, native), m.value(*item, &s));
                assert!(font::text_width(&row) <= WIDTH - 16, "{row:?} does not fit");
            }
            render(&m, &s);
        }
    }

    #[test]
    fn the_progress_tab_has_nothing_to_select_and_never_panics() {
        let mut m = menu();
        let mut s = Settings::default();
        m.show(Tab::Progress);
        for k in [Key::Up, Key::Down, Key::Left, Key::Right, Key::Enter] {
            assert_eq!(m.key(k, &mut s), Action::None);
        }
        assert_eq!(m.click(50, TOP + 20, &mut s), Action::None);
        assert_eq!(m.key(Key::Esc, &mut s), Action::Close);
    }

    #[test]
    fn the_progress_tab_draws_stages_items_and_long_text_fits() {
        use crate::learn::deck::Phrase;
        use crate::learn::progress::progress;
        let long = "Could you please walk me through the whole deployment process again?";
        let phrases: Vec<Phrase> = ["Água.", "Hello.", "Good morning.", long]
            .iter()
            .map(|s| Phrase { level: Some("A1".into()), ..Phrase::new(s, "significado bem comprido demais") })
            .collect();
        let s = Settings::default();
        let mut m = menu();
        m.show(Tab::Progress);
        for p in [
            None,
            Some(progress(&phrases, &[0, 1, 2, 3], &Default::default())),
            Some(progress(&phrases, &[], &Default::default())),
        ] {
            m.progress = p;
            let mut c = Canvas::new(WIDTH, HEIGHT);
            m.draw(&mut c, &s, 0.0);
            assert_eq!(c.opaque_in(0, 0, WIDTH, HEIGHT), (WIDTH * HEIGHT) as usize);
        }
        assert!(font::text_width(&fit(long, 100)) <= 100);
        assert!(font::supports(&fit(long, 100)));
    }

    /// #228: with every question topic of the real decks, a full learning
    /// list, a streak line (#229) and three-digit counts, the tab ends above the footer in both
    /// languages: the topics that fit, then "+N". PNGs when
    /// `SNOWLEARNER_PANEL_PNG` names a directory.
    #[test]
    fn the_question_boxes_fit_the_progress_tab_above_the_footer() {
        use crate::learn::deck::Deck;
        use crate::learn::progress::progress;
        use crate::learn::schedule::{CONQUERED, Card};
        for (native, language) in [(Native::PtBr, "en"), (Native::En, "es")] {
            let deck = Deck::builtin_for(language, native).unwrap();
            let all = deck.selection(&[], "B1");
            let cards: std::collections::HashMap<String, Card> = deck
                .phrases
                .iter()
                .filter_map(|p| p.ask.clone())
                .enumerate()
                .filter(|(i, _)| i % 3 != 2)
                .map(|(i, a)| (a, Card { box_index: if i % 3 == 0 { CONQUERED } else { 3 }, ..Default::default() }))
                .collect();
            let streak = crate::learn::streak::Streak { days: 365, done_today: false };
            let pr = progress(&deck.phrases, &all, &Default::default())
                .with_questions(&deck.phrases, &all, &cards)
                .with_streak(streak);
            assert!(pr.learning.len() >= 4 && !pr.next_up.is_empty(), "the longest phrase part");
            assert!(pr.questions_total().conquered > 0);
            for (key, _) in &pr.questions {
                assert!(font::text_width(&topic(native, key)) <= 110, "{key:?} is cut");
            }
            for text in [
                T::QuestionsPanelHead.fill(native, &[&999, &999]),
                T::MoreTopics.fill(native, &[&99]),
                "999/999".to_string(),
                text::streak(native, 999, false).unwrap(),
            ] {
                assert!(font::text_width(&text) <= WIDTH - 12, "{text:?} does not fit");
            }
            let s = Settings { native, ..Default::default() };
            let mut m = menu();
            m.show(Tab::Progress);
            let few = Progress { questions: pr.questions.iter().take(2).cloned().collect(), ..pr.clone() };
            for (name, p) in [("all", pr), ("few", few)] {
                m.progress = Some(p);
                let mut c = Canvas::new(WIDTH, HEIGHT);
                let (ink, dim, accent) = (hex(0xffffff), hex(0x8f8fb8), hex(0x7dd3ff));
                let bottom = m.draw_progress(&mut c, native, ink, dim, accent);
                assert!(bottom <= HEIGHT - 13, "{native:?} {name}: the questions end at {bottom}, into the footer");
                let c = render(&m, &s);
                if let Ok(dir) = std::env::var("SNOWLEARNER_PANEL_PNG") {
                    let file = format!("panel-questions-{name}-{}.png", native.code());
                    crate::render::png_out::write(&c, 3, &std::path::Path::new(&dir).join(file)).unwrap();
                }
            }
        }
    }

    #[test]
    fn mic_and_voices_cycle_through_default_then_each_option() {
        let mut m = menu();
        let mut s = Settings::default();
        select(&mut m, Item::Mic);
        m.key(Key::Right, &mut s);
        assert_eq!(s.mic, "USB Mic");
        m.key(Key::Right, &mut s);
        m.key(Key::Right, &mut s);
        assert_eq!(s.mic, "", "back to the system default");
        select(&mut m, Item::VoiceLearning);
        m.key(Key::Right, &mut s);
        assert_eq!(s.voice_learning, "af_heart");
    }

    #[test]
    fn switching_engine_resets_voices_and_hides_an_unconfigured_command() {
        let mut m = menu();
        let mut s = Settings { voice_native: "Luciana".into(), ..Default::default() };
        select(&mut m, Item::Engine);
        m.key(Key::Right, &mut s);
        assert_eq!(s.tts_engine, TtsEngine::Http);
        assert!(s.voice_native.is_empty(), "voices belong to the old engine");
        m.key(Key::Right, &mut s);
        assert_eq!(s.tts_engine, TtsEngine::System, "command skipped: no tts_command set");
        s.validate().unwrap();
    }

    #[test]
    fn test_buttons_trigger_actions() {
        let mut m = menu();
        let mut s = Settings::default();
        select(&mut m, Item::TestMic);
        assert_eq!(m.key(Key::Enter, &mut s), Action::TestMic);
        select(&mut m, Item::TestVoices);
        assert_eq!(m.key(Key::Enter, &mut s), Action::TestVoices);
    }

    #[test]
    fn every_change_keeps_settings_valid() {
        let mut m = menu();
        let mut s = Settings::default();
        for tab in [Tab::Game, Tab::Audio] {
            m.tab = tab;
            for i in 0..m.items().len() {
                m.sel = i;
                for _ in 0..9 {
                    m.key(Key::Right, &mut s);
                    m.key(Key::Left, &mut s);
                    m.key(Key::Left, &mut s);
                    s.validate().unwrap();
                }
            }
        }
    }

    fn type_text(m: &mut Menu, s: &mut Settings, text: &str) {
        for ch in text.chars() {
            assert_eq!(m.key(Key::Char(ch), s), Action::None);
        }
    }

    #[test]
    fn the_speech_server_address_is_typed_and_picks_the_servers_shape() {
        for (typed, url, engine) in [
            ("192.168.15.4:9000", "http://192.168.15.4:9000", SttEngine::Asr),
            ("192.168.15.6:9000/v1/", "http://192.168.15.6:9000/v1", SttEngine::Openai),
        ] {
            let mut m = menu();
            let mut s = Settings::default();
            select(&mut m, Item::SttEndpoint);
            assert_eq!(m.key(Key::Enter, &mut s), Action::None, "Enter starts editing");
            assert_eq!(m.editing(), Some(""), "no address yet");
            type_text(&mut m, &mut s, typed);
            assert_eq!(m.key(Key::Enter, &mut s), Action::Changed(Item::SttEndpoint));
            assert_eq!((s.stt_url.as_str(), s.stt_engine), (url, engine));
            assert_eq!(s.tts_url, Settings::default().tts_url, "the voice address is another field");
            assert_eq!(m.item(), Item::TestMic, "Enter again tries the mic through the server");
            s.validate().unwrap();
        }
    }

    #[test]
    fn a_bad_speech_server_address_keeps_the_field_open() {
        let mut m = menu();
        let mut s = Settings::default();
        select(&mut m, Item::SttEndpoint);
        m.key(Key::Enter, &mut s);
        type_text(&mut m, &mut s, "ftp://x");
        assert_eq!(m.key(Key::Enter, &mut s), Action::None);
        assert_eq!(m.editing(), Some("ftp://x"), "kept for fixing");
        assert_eq!(s.stt_engine, SttEngine::Local);
    }

    const GROQ_KEY: &str = "gsk_0123456789abcdefWXYZ";

    #[test]
    fn choosing_groq_without_a_key_opens_the_key_field() {
        let mut m = menu();
        let mut s = Settings::default();
        select(&mut m, Item::SttEngine);
        assert_eq!(m.key(Key::Right, &mut s), Action::Changed(Item::SttEngine));
        assert_eq!(s.stt_engine, SttEngine::Groq);
        assert_eq!(m.item(), Item::SttKey);
        assert_eq!(m.editing(), Some(""), "the field is open, empty");
        assert_eq!(m.test_result, T::SttKeyMissing.get(s.native));
        m.paste(&format!("  {GROQ_KEY}\r\n"), &mut s);
        assert_eq!(m.editing(), Some(format!("  {GROQ_KEY}").as_str()), "line breaks dropped");
        assert_eq!(m.key(Key::Enter, &mut s), Action::Changed(Item::SttKey));
        assert_eq!(s.stt_key, GROQ_KEY, "saved trimmed");
        assert_eq!(m.test_result, T::KeyChecking.get(s.native), "the app checks it next");
        assert_eq!(m.value(Item::SttKey, &s), "gsk_…WXYZ", "never shown whole");
        s.validate().unwrap();
    }

    /// #340: a new learner is asked their first name once; Esc skips it for good.
    #[test]
    fn the_name_is_asked_once_and_esc_skips_it_for_good() {
        let mut m = menu();
        let mut s = Settings::default();
        assert!(m.ask_for_name(&s), "an empty name never asked opens the field");
        assert_eq!((m.tab, m.item()), (Tab::Game, Item::Name));
        assert_eq!(m.editing(), Some(""));
        assert_eq!(m.test_result, T::NameAsk.get(s.native));
        assert_eq!(m.key(Key::Esc, &mut s), Action::Changed(Item::Name), "the skip is saved");
        assert!(s.learner_name_asked && s.learner_name.is_empty());
        assert_eq!(m.editing(), None);
        assert!(!m.ask_for_name(&s), "never asked again");
        assert_eq!(m.value(Item::Name, &s), T::NameNone.get(s.native));
    }

    #[test]
    fn while_the_name_is_typed_the_game_tab_says_what_to_do_on_one_line() {
        for native in Native::ALL {
            for note in [T::NameAsk, T::NameTyping, T::NameInvalid] {
                let text = note.get(native);
                assert!(font::text_width(text) <= WIDTH - 12, "{text:?} does not fit the status line");
            }
            let mut m = menu();
            let s = Settings { native, ..Settings::default() };
            m.status = "Hoje: 4/10".into();
            m.ask_for_name(&s);
            let typing = render(&m, &s);
            m.edit = None;
            let idle = render(&m, &s);
            let foot_y = TOP + GAME.len() as i32 * ROW_H;
            let row = |c: &Canvas| -> Vec<Option<Rgba>> {
                (foot_y..foot_y + ROW_H)
                    .flat_map(|y| (0..WIDTH).map(move |x| (x, y)))
                    .map(|(x, y)| c.get(x, y))
                    .collect()
            };
            assert_ne!(row(&typing), row(&idle), "the note shows in the status line");
        }
    }

    #[test]
    fn a_typed_name_is_saved_and_one_the_font_cannot_draw_is_refused() {
        let mut m = menu();
        let mut s = Settings::default();
        m.ask_for_name(&s);
        m.paste("  Diego ", &mut s);
        assert_eq!(m.key(Key::Enter, &mut s), Action::Changed(Item::Name));
        assert_eq!((s.learner_name.as_str(), s.learner_name_asked), ("Diego", true));
        assert_eq!(m.value(Item::Name, &s), "Diego");
        assert_eq!(m.test_result, T::NameSaved.get(s.native));
        // Enter on the row reopens it with the name, to fix or clear.
        select(&mut m, Item::Name);
        assert_eq!(m.key(Key::Enter, &mut s), Action::None);
        assert_eq!(m.editing(), Some("Diego"));
        for _ in 0..5 {
            m.key(Key::Backspace, &mut s);
        }
        m.paste("李", &mut s);
        assert_eq!(m.key(Key::Enter, &mut s), Action::None, "refused");
        assert_eq!(m.test_result, T::NameInvalid.get(s.native));
        assert_eq!(s.learner_name, "Diego", "the saved name stays");
        m.key(Key::Backspace, &mut s);
        assert_eq!(m.key(Key::Enter, &mut s), Action::Changed(Item::Name), "an empty name clears it");
        assert!(s.learner_name.is_empty());
        s.validate().unwrap();
    }

    #[test]
    fn choosing_groq_with_a_key_asks_nothing() {
        let mut m = menu();
        let mut s = Settings { stt_key: GROQ_KEY.into(), ..Settings::default() };
        select(&mut m, Item::SttEngine);
        assert_eq!(m.key(Key::Right, &mut s), Action::Changed(Item::SttEngine));
        assert_eq!((s.stt_engine, m.editing()), (SttEngine::Groq, None));
    }

    #[test]
    fn a_key_typed_while_recognition_is_local_picks_groq_and_an_empty_one_removes_it() {
        let mut m = menu();
        let mut s = Settings::default();
        select(&mut m, Item::SttKey);
        assert_eq!(m.key(Key::Enter, &mut s), Action::None, "Enter opens the field");
        assert_eq!(m.test_result, T::KeyTyping.get(s.native));
        type_text(&mut m, &mut s, GROQ_KEY);
        assert_eq!(m.key(Key::Enter, &mut s), Action::Changed(Item::SttKey));
        assert_eq!((s.stt_engine, s.stt_key.as_str()), (SttEngine::Groq, GROQ_KEY));
        m.key(Key::Enter, &mut s);
        assert_eq!(m.editing(), Some(""), "a new key starts empty: the old one is never put on screen");
        assert_eq!(m.key(Key::Enter, &mut s), Action::Changed(Item::SttKey));
        assert_eq!((s.stt_key.as_str(), m.value(Item::SttKey, &s)), ("", T::KeyNone.get(s.native).to_string()));
    }

    #[test]
    fn a_key_with_a_space_inside_keeps_the_field_open() {
        let mut m = menu();
        let mut s = Settings::default();
        select(&mut m, Item::SttKey);
        m.key(Key::Enter, &mut s);
        m.paste("gsk_abc def", &mut s);
        assert_eq!(m.key(Key::Enter, &mut s), Action::None);
        assert_eq!(m.editing(), Some("gsk_abc def"), "kept for fixing");
        assert_eq!(m.test_result, T::KeyInvalid.get(s.native));
        assert!(s.stt_key.is_empty());
    }

    #[test]
    fn pasting_with_no_field_open_does_nothing() {
        let mut m = menu();
        let mut s = Settings::default();
        m.paste(GROQ_KEY, &mut s);
        assert_eq!((m.editing(), s), (None, Settings::default()));
    }

    #[test]
    fn a_key_being_typed_shows_only_its_last_four_characters() {
        assert_eq!(hidden(GROQ_KEY), format!("{}WXYZ", "*".repeat(GROQ_KEY.len() - 4)));
        assert_eq!(hidden("abc"), "abc", "too short to hide yet");
    }

    #[test]
    fn the_audio_tab_result_lines_fit_above_the_footer() {
        // Three wrapped lines under the last row (see `draw`).
        let y = TOP + AUDIO.len() as i32 * ROW_H + 6;
        let last = y + 10 + 2 * (ROW_H - 1);
        assert!(last + font::LINE_H <= HEIGHT - 13, "the third line at {last} runs into the footer");
    }

    #[test]
    fn ambient_listening_is_switched_by_its_row_and_is_no_setting() {
        let mut m = menu();
        let mut s = Settings::default();
        select(&mut m, Item::Ambient);
        assert_eq!(m.value(Item::Ambient, &s), T::AmbientOff.get(s.native), "off until the learner turns it on");
        assert_eq!(m.key(Key::Enter, &mut s), Action::ToggleAmbient);
        assert_eq!(s, Settings::default(), "nothing to save: the next start is off again");
        m.ambient = true;
        assert_eq!(m.value(Item::Ambient, &s), T::AmbientOn.get(s.native));
    }

    #[test]
    fn ambient_listening_offers_the_speakers_and_only_the_servers_the_config_has() {
        let mut m = menu();
        m.speakers = vec!["Laptop".into(), "Fuxi-H3".into()];
        let mut s = Settings { speaker: "Laptop".into(), ..Default::default() };
        select(&mut m, Item::AmbientDevice);
        m.key(Key::Right, &mut s);
        m.key(Key::Right, &mut s);
        assert_eq!((s.ambient_device.as_str(), s.speaker.as_str()), ("Fuxi-H3", "Laptop"), "apart from the voice's");
        let engines =
            |s: &Settings| m.choices(Item::AmbientEngine, s).iter().map(|c| c.ambient_engine).collect::<Vec<_>>();
        let lessons = Settings { stt_key: GROQ_KEY.into(), stt_url: "http://x:9000".into(), ..Default::default() };
        assert_eq!(engines(&lessons), [SttEngine::Local], "the lessons' server is not taken over");
        let own = Settings { ambient_key: GROQ_KEY.into(), ambient_url: "http://x:9000".into(), ..Default::default() };
        assert_eq!(engines(&own), [SttEngine::Local, SttEngine::Groq, SttEngine::Openai, SttEngine::Asr]);
    }

    #[test]
    fn the_ambient_rows_and_notes_fit_the_panel() {
        let mut m = menu();
        for native in Native::ALL {
            let device = "Realtek Digital Output (High Definition Audio)".to_string();
            let s = Settings {
                native,
                ambient_device: device,
                ambient_engine: SttEngine::Openai,
                ambient_url: "http://x/v1".into(),
                ..Default::default()
            };
            for item in [Item::Ambient, Item::AmbientDevice, Item::AmbientEngine, Item::KeyAmbient] {
                let row = font::text_width(Menu::label(item, native)) + font::text_width(&m.row_value(item, &s));
                assert!(row + font::text_width("< > ") + 16 + font::ADVANCE <= WIDTH, "{item:?} {native:?}");
            }
            let local = Settings { native, ..Default::default() };
            for item in [Item::Ambient, Item::AmbientEngine] {
                select(&mut m, item);
                let note = m.voice_note(&local).expect("a note");
                assert!(font::wrap(&note, WIDTH - 16).len() <= 3, "{note:?}");
            }
        }
    }

    #[test]
    fn a_speech_server_is_offered_only_once_it_has_an_address() {
        let m = menu();
        let s = Settings::default();
        let engines = |s: &Settings| m.choices(Item::SttEngine, s).iter().map(|c| c.stt_engine).collect::<Vec<_>>();
        assert_eq!(engines(&s), [SttEngine::Local, SttEngine::Groq], "a server without an address would not load");
        let with = Settings { stt_url: "http://192.168.15.4:9000".into(), ..s };
        assert_eq!(engines(&with), [SttEngine::Local, SttEngine::Groq, SttEngine::Openai, SttEngine::Asr]);
        for c in m.choices(Item::SttEngine, &with) {
            c.validate().unwrap();
        }
    }

    #[test]
    fn the_tts_address_is_typed_saved_and_leads_to_the_voice_test() {
        let mut m = menu();
        let mut s = Settings::default();
        select(&mut m, Item::Endpoint);
        assert_eq!(m.key(Key::Enter, &mut s), Action::None, "Enter starts editing");
        assert!(m.editing().is_some());
        for _ in 0..s.tts_url.chars().count() {
            m.key(Key::Backspace, &mut s);
        }
        type_text(&mut m, &mut s, "192.168.0.10:88800");
        m.key(Key::Backspace, &mut s);
        m.key(Key::Down, &mut s); // arrows don't leave the field
        assert_eq!(m.editing(), Some("192.168.0.10:8880"));
        assert_eq!(m.key(Key::Enter, &mut s), Action::Changed(Item::Endpoint));
        assert_eq!(s.tts_url, "http://192.168.0.10:8880/v1");
        assert_eq!(s.tts_engine, TtsEngine::Http, "an address means the HTTP engine");
        assert!(m.editing().is_none());
        assert_eq!(m.item(), Item::TestVoices, "Enter again plays the voices through it");
        assert_eq!(m.key(Key::Enter, &mut s), Action::TestVoices);
        s.validate().unwrap();
    }

    #[test]
    fn esc_cancels_the_address_edit_without_closing_the_panel() {
        let mut m = menu();
        let mut s = Settings::default();
        let before = s.tts_url.clone();
        select(&mut m, Item::Endpoint);
        m.key(Key::Enter, &mut s);
        type_text(&mut m, &mut s, "zzz");
        assert_eq!(m.key(Key::Esc, &mut s), Action::None);
        assert!(m.editing().is_none());
        assert_eq!(s.tts_url, before);
        assert_eq!(m.key(Key::Esc, &mut s), Action::Close);
    }

    #[test]
    fn an_unusable_address_is_refused_and_stays_in_the_field() {
        let mut m = menu();
        let mut s = Settings::default();
        let before = s.tts_url.clone();
        select(&mut m, Item::Endpoint);
        m.key(Key::Enter, &mut s);
        for _ in 0..before.chars().count() {
            m.key(Key::Backspace, &mut s);
        }
        type_text(&mut m, &mut s, "ftp://x");
        assert_eq!(m.key(Key::Enter, &mut s), Action::None);
        assert_eq!(s.tts_url, before);
        assert_eq!(m.editing(), Some("ftp://x"), "kept for fixing");
        assert!(m.test_result.contains("http://"), "{}", m.test_result);
    }

    #[test]
    fn a_long_address_being_typed_draws_inside_the_panel() {
        let mut m = menu();
        let mut s = Settings::default();
        select(&mut m, Item::Endpoint);
        m.key(Key::Enter, &mut s);
        type_text(&mut m, &mut s, "/very/long/path/to/some/kokoro/server/behind/a/proxy/v1");
        for t in [0.0, 0.4] {
            let mut c = Canvas::new(WIDTH, HEIGHT);
            m.draw(&mut c, &s, t);
            assert_eq!(c.opaque_in(0, 0, WIDTH, HEIGHT), (WIDTH * HEIGHT) as usize);
        }
        assert!(font::supports(&m.test_result), "{}", m.test_result);
    }

    #[test]
    fn kokoro_voices_show_who_they_are_in_the_row_and_below_it() {
        let mut m = menu();
        m.voices_learning = vec!["af_heart".into(), "bf_emma".into()];
        let mut s = Settings { tts_engine: TtsEngine::Http, ..Default::default() };
        select(&mut m, Item::VoiceLearning);
        assert_eq!(
            m.voice_note(&s).as_deref(),
            Some("Automática, usa Heart: voz feminina, inglês americano (af_heart)")
        );
        m.key(Key::Right, &mut s);
        m.key(Key::Right, &mut s);
        assert_eq!(s.voice_learning, "bf_emma", "the setting keeps Kokoro's id");
        assert_eq!(m.value(Item::VoiceLearning, &s), "Emma · RU");
        assert_eq!(m.voice_note(&s).as_deref(), Some("Emma: voz feminina, inglês britânico (bf_emma)"));
        select(&mut m, Item::VoiceNative);
        assert_eq!(
            m.voice_note(&s).as_deref(),
            Some("Automática, usa Dora: voz feminina, português do Brasil (pf_dora)")
        );
        select(&mut m, Item::Speaker);
        assert_eq!(m.voice_note(&s), None, "only on the voice rows");
    }

    #[test]
    fn system_voices_keep_their_own_names() {
        let mut m = menu();
        let s = Settings { voice_learning: "Microsoft Zira Desktop".into(), ..Default::default() };
        select(&mut m, Item::VoiceLearning);
        assert_eq!(m.value(Item::VoiceLearning, &s), "Microsoft Zira Desktop");
        assert_eq!(m.voice_note(&s), None, "nothing to decode outside Kokoro");
    }

    #[test]
    fn the_audio_tab_ends_with_the_sound_switches() {
        // What you hear: the voices, the speaker, then your own answer and the effects (#273).
        assert_eq!(AUDIO[10..13], [Item::Speaker, Item::ReplayVoice, Item::SoundEffects]);
    }

    #[test]
    fn the_sound_switches_flip_with_the_arrows() {
        let mut m = menu();
        let mut s = Settings::default();
        select(&mut m, Item::ReplayVoice);
        assert_eq!(m.value(Item::ReplayVoice, &s), "Não", "off until the learner asks");
        assert_eq!(m.key(Key::Right, &mut s), Action::Changed(Item::ReplayVoice));
        assert!(s.replay_voice);
        assert_eq!(m.value(Item::ReplayVoice, &s), "Sim");
        assert_eq!(m.key(Key::Left, &mut s), Action::Changed(Item::ReplayVoice));
        assert!(!s.replay_voice);

        select(&mut m, Item::SoundEffects);
        assert_eq!(m.value(Item::SoundEffects, &s), "Sim", "on by default");
        assert_eq!(m.key(Key::Right, &mut s), Action::Changed(Item::SoundEffects));
        assert!(!s.sound_effects);
        let en = Settings { native: Native::En, learning: "pt".into(), ..s.clone() };
        assert_eq!(m.value(Item::SoundEffects, &en), "No");
        assert_eq!(m.value(Item::ReplayVoice, &en), "No");
        assert!(s.replay_voice == Settings::default().replay_voice, "one row changes one setting");
    }

    #[test]
    fn enter_on_a_sound_switch_lists_its_two_options() {
        let mut m = menu();
        let mut s = Settings::default();
        select(&mut m, Item::ReplayVoice);
        assert_eq!(m.key(Key::Enter, &mut s), Action::None);
        assert_eq!(m.list_open(), Some(Item::ReplayVoice), "like every other choice row");
        assert_eq!(m.list_len(Item::ReplayVoice, &s), 2, "Não, Sim");
        m.key(Key::Down, &mut s);
        assert_eq!(m.key(Key::Enter, &mut s), Action::Changed(Item::ReplayVoice));
        assert!(s.replay_voice && m.list_open().is_none());
    }

    #[test]
    fn the_level_starts_at_pre_a1_and_says_it_is_for_beginners() {
        let mut m = menu();
        let mut s = Settings { max_level: "A1".into(), ..Default::default() };
        select(&mut m, Item::Level);
        m.key(Key::Left, &mut s);
        assert_eq!(s.max_level, "PRE-A1");
        assert_eq!(m.value(Item::Level, &s), "pré-A1 · iniciante");
        m.key(Key::Right, &mut s);
        assert_eq!(m.value(Item::Level, &s), "até A1");
        s.validate().unwrap();
    }

    #[test]
    fn the_answer_row_cycles_all_short_complete_polished() {
        let mut m = menu();
        let mut s = Settings::default();
        select(&mut m, Item::Answer);
        let mut seen = vec![m.value(Item::Answer, &s)];
        for _ in 0..4 {
            assert_eq!(m.key(Key::Right, &mut s), Action::Changed(Item::Answer));
            seen.push(m.value(Item::Answer, &s));
        }
        assert_eq!(seen, ["todas", "curta", "completa", "polida", "todas"]);
        m.key(Key::Left, &mut s);
        assert_eq!(s.answer, Answer::Polished, "left goes back");
    }

    #[test]
    fn tts_addresses_are_completed_and_checked() {
        assert_eq!(normalize_url("192.168.0.10:8880").as_deref(), Some("http://192.168.0.10:8880/v1"));
        assert_eq!(normalize_url(" localhost:8880 ").as_deref(), Some("http://localhost:8880/v1"));
        assert_eq!(normalize_url("http://h:1/v1/").as_deref(), Some("http://h:1/v1"));
        assert_eq!(normalize_url("https://tts.example.com/api").as_deref(), Some("https://tts.example.com/api"));
        assert_eq!(normalize_url("HTTP://Kokoro:8880").as_deref(), Some("http://Kokoro:8880/v1"));
        for bad in ["", "   ", "http://", "ftp://x", "http://a b"] {
            assert_eq!(normalize_url(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn actions_and_navigation_wrap() {
        let mut m = menu();
        let mut s = Settings::default();
        assert_eq!(m.key(Key::Up, &mut s), Action::None);
        assert_eq!(m.item(), Item::Quit);
        assert_eq!(m.key(Key::Enter, &mut s), Action::Quit);
        assert_eq!(m.key(Key::Esc, &mut s), Action::Close);
    }

    #[test]
    fn clicking_a_row_selects_and_activates_it() {
        let mut m = menu();
        let mut s = Settings::default();
        let pause_row = GAME.iter().position(|i| *i == Item::Pause).unwrap() as i32;
        assert_eq!(m.click(50, TOP + pause_row * ROW_H + 3, &mut s), Action::TogglePause);
        assert_eq!(m.item(), Item::Pause);
        assert_eq!(m.click(50, 5, &mut s), Action::None, "title bar does nothing");
        assert_eq!(m.click(50, HEIGHT + 50, &mut s), Action::None);
    }

    #[test]
    fn panel_renders_both_tabs_with_supported_glyphs() {
        let mut m = menu();
        m.meter = Some(0.1);
        m.test_result = "Ouvi: \"I'm hungry\" ✓".into();
        let s = Settings::default();
        for item in GAME.iter().chain(AUDIO).chain(KEYS) {
            for native in Native::ALL {
                let s = Settings { native, learning: "es".into(), ..s.clone() };
                assert!(font::supports(Menu::label(*item, native)), "{item:?}");
                assert!(font::supports(&m.value(*item, &s)), "{item:?}");
            }
        }
        for tab in [Tab::Game, Tab::Audio, Tab::Keys, Tab::Progress] {
            m.tab = tab;
            let mut c = Canvas::new(WIDTH, HEIGHT);
            m.draw(&mut c, &s, 0.0);
            assert_eq!(c.opaque_in(0, 0, WIDTH, HEIGHT), (WIDTH * HEIGHT) as usize);
        }
    }

    #[test]
    fn the_recognition_rows_fit_the_panel_with_a_server_selected() {
        let m = menu();
        for native in Native::ALL {
            for (engine, url) in [
                (SttEngine::Local, ""),
                (SttEngine::Openai, "http://192.168.15.6:9000/v1"),
                (SttEngine::Asr, "http://192.168.100.200:65535"),
                (SttEngine::Groq, ""),
            ] {
                let s = Settings {
                    native,
                    stt_engine: engine,
                    stt_url: url.into(),
                    stt_key: GROQ_KEY.into(),
                    ..Settings::default()
                };
                for item in [Item::SttEngine, Item::SttEndpoint, Item::SttKey] {
                    let row = font::text_width(Menu::label(item, native)) + font::text_width(&m.row_value(item, &s));
                    // label from x = 10, "< value >" ends 6 from the edge, at least one blank cell between.
                    let selected = row + font::text_width("< > ") + 10 + 6 + font::ADVANCE;
                    assert!(selected <= WIDTH, "{item:?} {native:?} {engine:?}: {selected}px");
                }
            }
        }
    }

    #[test]
    fn long_device_names_are_shortened() {
        assert_eq!(shorten("Built-in Audio Analog Stereo Microphone", 10), "Built-in …");
        assert_eq!(shorten("USB", 10), "USB");
    }

    #[test]
    fn a_device_name_is_cut_only_when_the_list_has_no_room_for_it() {
        let mut m = menu();
        let long = "Realtek Digital Output (Realtek High Definition Audio)";
        m.speakers = vec!["System (TC-HELICON GoXLR)".into(), long.into()];
        let s = Settings::default();
        for item in [Item::Speaker, Item::AmbientDevice] {
            select(&mut m, item);
            let row = m.row_value(item, &Settings { speaker: long.into(), ambient_device: long.into(), ..s.clone() });
            // The row uses the room its label leaves: it ends in "…" and one more letter would not fit.
            let (native, label) = (s.native, Menu::label(item, s.native));
            let room = WIDTH - 10 - font::text_width(label) - font::ADVANCE - font::text_width("<  >") - 6;
            let kept = row.chars().count() - 1;
            let longer: String = long.chars().take(kept + 1).chain(['…']).collect();
            assert!(row.ends_with('…') && font::text_width(&row) <= room, "{item:?} {native:?}: {row}");
            assert!(font::text_width(&longer) > room, "{item:?} {native:?}: room left over after {row}");
            m.key(Key::Enter, &mut s.clone());
            let texts = list_texts(&m, &s);
            let room = WIDTH - 6 - 10 - 6 - 10; // as `draw_list` leaves it beside the ✓
            assert_eq!(fit(&texts[1], room), "System (TC-HELICON GoXLR)", "{item:?}");
            let cut = fit(&texts[2], room);
            assert!(cut.starts_with("Realtek Digital Output (Realte") && cut.ends_with('…'), "{item:?}: {cut}");
            m.key(Key::Esc, &mut s.clone());
        }
    }

    /// The panel with the list of `item` open over these outputs.
    fn outputs_list(item: Item) -> (Menu, Settings) {
        let (mut m, mut s) = (menu(), Settings::default());
        m.speakers = vec!["System (TC-HELICON GoXLR)".into(), "Music (TC-HELICON GoXLR)".into(), "Broken".into()];
        select(&mut m, item);
        assert!(!m.picks_output(), "nothing is measured before the list opens");
        m.key(Key::Enter, &mut s);
        (m, s)
    }

    #[test]
    fn the_output_that_is_playing_moves_in_the_list_and_the_others_stay_flat() {
        for item in [Item::Speaker, Item::AmbientDevice] {
            let (mut m, s) = outputs_list(item);
            assert!(m.picks_output());
            let green = |m: &Menu, row: i32| {
                let (c, y) = (render(m, &s), LIST_TOP + row * ROW_H);
                (y..y + ROW_H)
                    .flat_map(|y| (0..WIDTH).map(move |x| (x, y)))
                    .filter(|&(x, y)| c.get(x, y) == Some(hex(0x7dff9b)))
                    .count()
            };
            let heard =
                |level: f32| vec![(m.speakers[0].clone(), level), (m.speakers[1].clone(), 0.0), (String::new(), level)];
            let (loud, quiet) = (heard(0.5), heard(0.0));
            m.hear_outputs(loud.clone());
            let one = green(&m, 1);
            assert!(one > 0, "{item:?}");
            assert_eq!(green(&m, 0), one, "the default is that output");
            assert_eq!((green(&m, 2), green(&m, 3)), (0, 0), "silent, and not open");
            m.hear_outputs(loud);
            assert_eq!(green(&m, 1), 2 * one, "the wave grows with the sound");
            for _ in 0..WAVE_BARS {
                m.hear_outputs(quiet.clone());
            }
            assert_eq!(green(&m, 1), 0, "flat once it stops");
            m.key(Key::Esc, &mut s.clone());
            assert!(!m.picks_output());
        }
    }

    #[test]
    fn a_name_fits_beside_the_wave() {
        let room = WIDTH - 6 - 10 - WAVE_W - 10 - 4; // as `draw_list` leaves it
        assert!(font::text_width("System (TC-HELICON GoXLR)") <= room);
    }

    /// Every row of both tabs that holds a setting with options to choose.
    const CHOICE_ROWS: &[Item] = &[
        Item::Native,
        Item::Language,
        Item::Commitment,
        Item::Topic,
        Item::Level,
        Item::Practice,
        Item::Exercise,
        Item::DialogueTurns,
        Item::Answer,
        Item::Goal,
        Item::Mode,
        Item::Mic,
        Item::Engine,
        Item::VoiceNative,
        Item::VoiceLearning,
        Item::Speaker,
        Item::KeyPractice,
        Item::KeyAssist,
        Item::KeyRecap,
        Item::KeyPanel,
        Item::KeyGrab,
        Item::KeyProgress,
        Item::KeyAmbient,
        Item::AmbientDevice,
    ];

    /// The options an open list shows, as the panel reads them.
    fn list_texts(m: &Menu, s: &Settings) -> Vec<String> {
        let item = m.list_open().expect("a list is open");
        let options = m.choices(item, s);
        (0..m.list_len(item, s)).map(|r| m.list_row(item, r, s, &options).0).collect()
    }

    fn render(m: &Menu, s: &Settings) -> Canvas {
        let mut c = Canvas::new(WIDTH, HEIGHT);
        m.draw(&mut c, s, 0.0);
        assert_eq!(c.opaque_in(0, 0, WIDTH, HEIGHT), (WIDTH * HEIGHT) as usize);
        c
    }

    #[test]
    fn enter_on_every_choice_row_opens_a_list_with_every_option_and_esc_goes_back() {
        let mut m = menu();
        m.languages.push("pt-BR".into());
        m.speakers = vec!["HDMI".into()];
        m.voices_native = vec!["pf_dora".into()];
        for &item in CHOICE_ROWS {
            for native in Native::ALL {
                let mut s = Settings { native, learning: "es".into(), ..Default::default() };
                let before = s.clone();
                select(&mut m, item);
                assert_eq!(m.key(Key::Enter, &mut s), Action::None, "{item:?}: opening changes nothing");
                assert_eq!(m.list_open(), Some(item), "{item:?}");
                let texts = list_texts(&m, &s);
                let want = if item == Item::Topic { 3 } else { m.choices(item, &s).len() };
                assert_eq!(texts.len(), want, "{item:?}: {texts:?}");
                assert!(texts.len() >= 2, "{item:?} offers a choice: {texts:?}");
                for t in &texts {
                    assert!(font::supports(t), "{item:?} {native:?}: {t:?}");
                }
                render(&m, &s);
                assert_eq!(m.key(Key::Esc, &mut s), Action::None, "{item:?}: Esc leaves the list, not the panel");
                assert_eq!(m.list_open(), None);
                assert_eq!(s, before, "{item:?}: backing out keeps the setting");
                assert_eq!(m.item(), item, "back on the row it came from");
            }
        }
    }

    #[test]
    fn a_list_shows_every_level_at_once_and_enter_picks_the_highlighted_one() {
        let mut m = menu();
        let mut s = Settings { max_level: "A2".into(), ..Default::default() };
        select(&mut m, Item::Level);
        m.key(Key::Enter, &mut s);
        assert_eq!(
            list_texts(&m, &s),
            ["pré-A1 · iniciante", "até A1", "até A2", "até B1", "até B2", "até C1", "até C2"]
        );
        assert_eq!(m.list.unwrap().cursor, 2, "opens on the current level");
        m.key(Key::Down, &mut s);
        m.key(Key::Down, &mut s);
        m.key(Key::Left, &mut s); // ← → don't change anything while the list is open
        assert_eq!(s.max_level, "A2", "moving doesn't change the setting yet");
        assert_eq!(m.key(Key::Enter, &mut s), Action::Changed(Item::Level));
        assert_eq!(s.max_level, "B2");
        assert_eq!(m.list_open(), None, "picking closes the list");
        m.key(Key::Enter, &mut s);
        m.key(Key::Up, &mut s);
        m.key(Key::Up, &mut s);
        m.key(Key::Up, &mut s);
        m.key(Key::Up, &mut s);
        m.key(Key::Up, &mut s);
        assert_eq!(m.key(Key::Enter, &mut s), Action::Changed(Item::Level));
        assert_eq!(s.max_level, "C2", "up from the top wraps to the bottom");
        s.validate().unwrap();
    }

    #[test]
    fn the_current_option_is_marked_in_its_list() {
        let mut m = menu();
        let mut s = Settings { answer: Answer::Complete, ..Default::default() };
        select(&mut m, Item::Answer);
        m.key(Key::Enter, &mut s);
        let options = m.choices(Item::Answer, &s);
        let marked: Vec<String> = (0..options.len())
            .filter(|&r| m.list_row(Item::Answer, r, &s, &options).1)
            .map(|r| list_texts(&m, &s)[r].clone())
            .collect();
        assert_eq!(marked, ["completa"]);
    }

    #[test]
    fn clicking_an_option_in_the_list_picks_it() {
        let mut m = menu();
        let mut s = Settings::default();
        let row = GAME.iter().position(|i| *i == Item::Commitment).unwrap() as i32;
        assert_eq!(m.click(50, TOP + row * ROW_H + 3, &mut s), Action::None, "a click on the row opens its list");
        assert_eq!(m.list_open(), Some(Item::Commitment));
        assert_eq!(m.click(50, LIST_TOP + 3 * ROW_H + 5, &mut s), Action::Changed(Item::Commitment));
        assert_eq!(s.commitment, Commitment::Relentless);
        assert_eq!(m.list_open(), None);
        m.click(50, TOP + row * ROW_H + 3, &mut s);
        assert_eq!(m.click(50, LIST_TOP + 9 * ROW_H, &mut s), Action::None, "below the last option: nothing");
        assert_eq!(m.click(50, TOP + 2, &mut s), Action::None, "the header: nothing");
        assert_eq!(m.list_open(), Some(Item::Commitment));
        assert_eq!(m.click(WIDTH / 2 - 10, TABS_Y + 3, &mut s), Action::None);
        assert_eq!((m.list_open(), m.tab), (None, Tab::Audio), "a tab click leaves the list for that tab");
        assert_eq!(s.commitment, Commitment::Relentless);
    }

    #[test]
    fn arrows_on_a_row_still_cycle_without_opening_a_list() {
        let mut m = menu();
        let mut s = Settings::default();
        select(&mut m, Item::Goal);
        assert_eq!(m.key(Key::Right, &mut s), Action::Changed(Item::Goal));
        assert_eq!(s.daily_goal, 15);
        assert_eq!(m.list_open(), None);
        s.daily_goal = 12; // hand-written in the config: not one of the options
        m.key(Key::Right, &mut s);
        assert_eq!(s.daily_goal, 15, "the next goal up");
        s.daily_goal = 12;
        m.key(Key::Left, &mut s);
        assert_eq!(s.daily_goal, 10, "the next goal down");
        select(&mut m, Item::Topic);
        m.key(Key::Right, &mut s);
        assert_eq!(s.topics, ["trabalho"], "one topic at a time");
        m.key(Key::Right, &mut s);
        assert_eq!(s.topics, ["viagem"]);
        m.key(Key::Right, &mut s);
        assert!(s.topics.is_empty(), "then back to all");
    }

    #[test]
    fn the_topic_checklist_ticks_several_topics_and_none_means_all() {
        let mut m = menu();
        let mut s = Settings::default();
        select(&mut m, Item::Topic);
        m.key(Key::Enter, &mut s);
        assert_eq!(list_texts(&m, &s), ["todos os temas", "trabalho", "viagem"]);
        let ticked =
            |m: &Menu, s: &Settings| -> Vec<bool> { (0..3).map(|r| m.list_row(Item::Topic, r, s, &[]).1).collect() };
        assert_eq!(ticked(&m, &s), [true, false, false], "nothing ticked = all topics");
        m.key(Key::Down, &mut s);
        assert_eq!(m.key(Key::Enter, &mut s), Action::Changed(Item::Topic), "each tick applies at once");
        m.key(Key::Down, &mut s);
        m.key(Key::Enter, &mut s);
        assert_eq!(s.topics, ["trabalho", "viagem"]);
        assert_eq!(m.list_open(), Some(Item::Topic), "the checklist stays open to tick more");
        assert_eq!(ticked(&m, &s), [false, true, true]);
        assert_eq!(m.value(Item::Topic, &s), "trabalho + viagem");
        m.key(Key::Enter, &mut s);
        assert_eq!(s.topics, ["trabalho"], "Enter again unticks");
        m.key(Key::Up, &mut s);
        m.key(Key::Up, &mut s);
        m.key(Key::Enter, &mut s);
        assert!(s.topics.is_empty(), "'all topics' clears every tick");
        assert_eq!(m.value(Item::Topic, &s), "todos");
        assert_eq!(m.key(Key::Esc, &mut s), Action::None);
        assert_eq!(m.list_open(), None);
        s.validate().unwrap();
    }

    /// #651: the learner's own sets come after the deck's topics, under
    /// their own header, each named by the set with the mark. The header is
    /// no topic: the cursor skips it and a click on it ticks nothing.
    #[test]
    fn your_own_lessons_are_listed_apart_under_their_header_with_the_mark() {
        let mut m = menu();
        m.topics.insert(1, yours("plantão de sre", "Plantão de SRE", 6));
        let mut s = Settings::default();
        select(&mut m, Item::Topic);
        m.key(Key::Enter, &mut s);
        assert_eq!(list_texts(&m, &s), ["todos os temas", "trabalho", "viagem", "Suas lições", "★ Plantão de SRE"]);
        assert_eq!(m.list_row(Item::Topic, 4, &s, &[]).2, Some((6, 0)), "the set's counts as any topic's");
        for _ in 0..3 {
            m.key(Key::Down, &mut s);
        }
        assert_eq!(m.list.unwrap().cursor, 4, "Down from the last topic skips the header to the set");
        assert_eq!(m.key(Key::Enter, &mut s), Action::Changed(Item::Topic));
        assert_eq!(s.topics, ["plantão de sre"], "the tick goes to the set's topic");
        assert_eq!(m.value(Item::Topic, &s), "★ Plantão de SRE", "the topic row names the set too");
        m.key(Key::Up, &mut s);
        assert_eq!(m.list.unwrap().cursor, 2, "Up skips the header back");
        assert_eq!(m.click(60, LIST_TOP + 3 * ROW_H + 4, &mut s), Action::None, "the header ticks nothing");
        assert_eq!(s.topics, ["plantão de sre"]);
        assert_eq!(m.list.unwrap().cursor, 2, "and the cursor stays where it was");
        s.native = Native::En;
        assert_eq!(list_texts(&m, &s)[3], "Your lessons");
        m.key(Key::Esc, &mut s);
        s.topics.clear();
        m.key(Key::Right, &mut s);
        m.key(Key::Right, &mut s);
        m.key(Key::Right, &mut s);
        assert_eq!(s.topics, ["plantão de sre"], "← → go through the deck's topics, then yours");
        let canvas = render(&m, &s);
        m.key(Key::Enter, &mut s);
        let open = render(&m, &s);
        assert_ne!(canvas.bytes(), open.bytes());
        if let Ok(dir) = std::env::var("SNOWLEARNER_PANEL_PNG") {
            let dir = std::path::Path::new(&dir);
            crate::render::png_out::write(&open, 3, &dir.join("panel-topics-yours.png")).unwrap();
            crate::render::png_out::write(&canvas, 3, &dir.join("panel-game-yours.png")).unwrap();
        }
    }

    #[test]
    fn checklist_ticks_by_click_keep_deck_order_and_drop_topics_not_offered() {
        let mut m = menu();
        let mut s = Settings { topics: vec!["sumido".into()], ..Default::default() };
        select(&mut m, Item::Topic);
        m.key(Key::Enter, &mut s);
        assert_eq!(m.click(60, LIST_TOP + 2 * ROW_H + 4, &mut s), Action::Changed(Item::Topic));
        assert_eq!(s.topics, ["viagem"], "a topic this level doesn't offer goes on the first tick");
        m.click(60, LIST_TOP + ROW_H + 4, &mut s);
        assert_eq!(s.topics, ["trabalho", "viagem"], "deck order, not click order");
        assert_eq!(m.list_open(), Some(Item::Topic), "clicks keep the checklist open");
        assert_eq!(m.list.unwrap().cursor, 1, "the cursor follows the click");
    }

    /// #376: each level row counts what that level adds, over the ticked
    /// topics or every topic when none is ticked.
    #[test]
    fn the_level_list_counts_what_each_level_adds_for_the_ticked_topics() {
        let mut m = menu();
        let at = |pre: (usize, usize), a1: (usize, usize)| {
            let mut at = vec![(0, 0); LEVELS.len()];
            (at[0], at[1]) = (pre, a1);
            at
        };
        m.levels = vec![
            TopicLevels { key: "trabalho".into(), at: at((3, 2), (5, 1)) },
            TopicLevels { key: "viagem".into(), at: at((1, 0), (2, 2)) },
        ];
        let mut s = Settings::default();
        select(&mut m, Item::Level);
        m.key(Key::Enter, &mut s);
        let options = m.choices(Item::Level, &s);
        let row = |m: &Menu, s: &Settings, r: usize| m.list_row(Item::Level, r, s, &options).2;
        assert_eq!((row(&m, &s, 0), row(&m, &s, 1), row(&m, &s, 2)), (Some((4, 2)), Some((7, 3)), Some((0, 0))));
        s.topics = vec!["trabalho".into()];
        assert_eq!((row(&m, &s, 0), row(&m, &s, 1)), (Some((3, 2)), Some((5, 1))), "only the ticked topic");
    }

    #[test]
    fn the_checklist_counts_phrases_and_questions_per_topic_at_the_level() {
        let mut m = menu();
        let mut s = Settings::default();
        select(&mut m, Item::Topic);
        m.key(Key::Enter, &mut s);
        let counts: Vec<Option<(usize, usize)>> = (0..3).map(|r| m.list_row(Item::Topic, r, &s, &[]).2).collect();
        assert_eq!(counts, [Some((20, 5)), Some((12, 5)), Some((8, 0))], "all = the sums (#372)");
        m.key(Key::Esc, &mut s);
        select(&mut m, Item::Level);
        m.key(Key::Enter, &mut s);
        assert!(
            (0..7).all(|r| m.list_row(Item::Level, r, &s, &m.choices(Item::Level, &s)).2.is_none()),
            "only topics count"
        );
    }

    #[test]
    fn a_long_list_scrolls_to_keep_the_cursor_on_screen() {
        let topics: Vec<TopicCount> = (0..30).map(|i| count(&format!("tema {i:02}"), i + 1, 0)).collect();
        let mut m = Menu::new(vec!["en".into()], topics);
        let mut s = Settings::default();
        select(&mut m, Item::Topic);
        m.key(Key::Enter, &mut s);
        assert_eq!(m.list.unwrap().top, 0);
        m.key(Key::Up, &mut s);
        let l = m.list.unwrap();
        assert_eq!((l.cursor, l.top), (30, 31 - LIST_ROWS), "wrapped to the last row, scrolled to show it");
        render(&m, &s);
        assert_eq!(m.click(60, LIST_TOP + 4, &mut s), Action::Changed(Item::Topic));
        assert_eq!(s.topics, [format!("tema {:02}", 31 - LIST_ROWS - 1)], "a click picks the row shown there");
        m.key(Key::Down, &mut s);
        m.key(Key::Down, &mut s);
        for _ in 0..LIST_ROWS {
            m.key(Key::Down, &mut s);
        }
        let l = m.list.unwrap();
        assert!(l.top <= l.cursor && l.cursor < l.top + LIST_ROWS, "{l:?}");
        assert_eq!(
            m.click(60, LIST_TOP + LIST_ROWS as i32 * ROW_H + 2, &mut s),
            Action::None,
            "the footer isn't a row"
        );
        render(&m, &s);
    }

    #[test]
    fn an_open_list_fits_the_panel_in_both_languages() {
        assert!(LIST_TOP + LIST_ROWS as i32 * ROW_H <= HEIGHT - 13, "rows run into the footer");
        for native in Native::ALL {
            for t in [T::PickerFooter, T::ChecklistFooter] {
                assert!(font::text_width(t.get(native)) <= WIDTH - 12, "{t:?} {native:?}");
            }
        }
    }

    #[test]
    fn the_panel_footer_fits_with_the_keys_that_close_it() {
        for native in Native::ALL {
            let footer = T::PanelFooter.get(native);
            assert!(font::text_width(footer) <= WIDTH - 12, "{footer:?} {native:?} is wider than the panel");
            assert!(footer.ends_with("Esc"), "{footer:?} {native:?} must end with the key that closes the panel");
        }
    }

    #[test]
    fn the_panel_is_reopened_on_its_rows_not_a_stale_list() {
        let mut m = menu();
        let mut s = Settings::default();
        select(&mut m, Item::Mode);
        m.key(Key::Enter, &mut s);
        m.close_list();
        assert_eq!(m.list_open(), None);
        m.key(Key::Enter, &mut s);
        m.show(Tab::Progress);
        assert_eq!(m.list_open(), None, "switching tabs leaves the list");
    }

    /// Renders the topic checklist with the real English deck at A1 (and the
    /// level list) to PNGs when `SNOWLEARNER_PANEL_PNG` names a directory.
    #[test]
    fn the_topic_checklist_renders_with_the_real_deck() {
        let deck = crate::learn::deck::Deck::builtin("en").unwrap();
        let mut m = Menu::new(vec!["en".into(), "es".into()], deck.topic_counts("A1"));
        m.levels = deck.topic_levels();
        let mut s = Settings { max_level: "A1".into(), ..Default::default() };
        select(&mut m, Item::Topic);
        m.key(Key::Enter, &mut s);
        m.key(Key::Down, &mut s);
        m.key(Key::Enter, &mut s);
        m.key(Key::Down, &mut s);
        m.key(Key::Down, &mut s);
        m.key(Key::Enter, &mut s);
        assert_eq!(s.topics.len(), 2);
        let checklist = render(&m, &s);
        m.key(Key::Esc, &mut s);
        select(&mut m, Item::Level);
        m.key(Key::Enter, &mut s);
        let levels = render(&m, &s);
        m.key(Key::Esc, &mut s);
        m.topics = deck.topic_counts("C2");
        assert!(m.topics.len() + 1 > LIST_ROWS, "every topic at C2 needs scrolling");
        select(&mut m, Item::Topic);
        m.key(Key::Enter, &mut s);
        m.key(Key::Up, &mut s);
        m.key(Key::Up, &mut s); // from the first ticked topic, past "all", wraps to the last
        assert!(m.list.unwrap().top > 0, "scrolled down to the last topic");
        let scrolled = render(&m, &s);
        // #372: every topic name fits beside both count columns, scrolling
        // or not, and the questions view renders in both languages.
        for native in [Native::PtBr, Native::En] {
            for t in deck.topic_counts("A1") {
                let name = topic(native, &t.key);
                let room = Menu::topic_room(native, WIDTH - 10, t.phrases);
                assert!(font::text_width(&name) <= room, "{native:?}: {name:?} is cut");
            }
        }
        m.topics = deck.topic_counts("A1");
        let mut quiz = Vec::new();
        for native in [Native::PtBr, Native::En] {
            let mut q = Settings { max_level: "A1".into(), exercise: Exercise::Questions, native, ..s.clone() };
            q.topics = vec!["trabalho".into()];
            m.key(Key::Esc, &mut q);
            select(&mut m, Item::Topic);
            m.key(Key::Enter, &mut q);
            quiz.push((native, render(&m, &q)));
        }
        // #376: the level list with the counts of three ticked topics.
        let mut by_level = Vec::new();
        for native in [Native::PtBr, Native::En] {
            let mut q = Settings { max_level: PRE_A1.into(), exercise: Exercise::Questions, native, ..s.clone() };
            q.topics = ["entrevista", "trabalho", "tecnologia"].map(String::from).to_vec();
            m.key(Key::Esc, &mut q);
            select(&mut m, Item::Level);
            m.key(Key::Enter, &mut q);
            by_level.push((native, render(&m, &q)));
        }
        assert!(font::supports("+0123456789"), "the level counts draw");
        if let Ok(dir) = std::env::var("SNOWLEARNER_PANEL_PNG") {
            let dir = std::path::Path::new(&dir);
            for (native, c) in &by_level {
                crate::render::png_out::write(c, 3, &dir.join(format!("panel-levels-questions-{}.png", native.code())))
                    .unwrap();
            }
            for (native, c) in &quiz {
                crate::render::png_out::write(c, 3, &dir.join(format!("panel-topics-questions-{}.png", native.code())))
                    .unwrap();
            }
            crate::render::png_out::write(&checklist, 3, &dir.join("panel-topics.png")).unwrap();
            crate::render::png_out::write(&levels, 3, &dir.join("panel-levels.png")).unwrap();
            crate::render::png_out::write(&scrolled, 3, &dir.join("panel-topics-scrolled.png")).unwrap();
        }
    }

    fn offering(level: &str) -> Menu {
        let mut m = menu();
        m.level_offer = Some(level.into());
        m
    }

    #[test]
    fn the_offer_row_shows_only_while_offered_in_the_status_line_s_place() {
        let m = menu();
        assert!(!m.items().contains(&Item::LevelUp));
        let m = offering("A1");
        assert_eq!(m.items().last(), Some(&Item::LevelUp));
        assert_eq!(&m.items()[..GAME.len()], GAME, "every other row keeps its place");
        let bottom = TOP + GAME_OFFER.len() as i32 * ROW_H;
        assert!(bottom <= HEIGHT - 13, "the offer row ends at {bottom}, into the footer");
        for native in Native::ALL {
            let label = 10 + font::text_width(Menu::label(Item::LevelUp, native)) + font::ADVANCE;
            let (yes_x, not_x) = m.offer_x(native);
            assert!(
                label <= yes_x && yes_x < not_x,
                "{native:?}: label to {label}, yes at {yes_x}, not now at {not_x}"
            );
            let s = Settings { native, ..Default::default() };
            let yes = render(&m, &s);
            let mut not_now = offering("A1");
            select(&mut not_now, Item::LevelUp);
            not_now.level_yes = false;
            let not_now = render(&not_now, &s);
            if let Ok(dir) = std::env::var("SNOWLEARNER_PANEL_PNG") {
                let dir = std::path::Path::new(&dir);
                let code = native.code();
                crate::render::png_out::write(&yes, 3, &dir.join(format!("panel-level-up-{code}.png"))).unwrap();
                crate::render::png_out::write(&not_now, 3, &dir.join(format!("panel-level-up-not-now-{code}.png")))
                    .unwrap();
            }
        }
    }

    #[test]
    fn yes_on_the_offer_is_the_level_row_s_own_change_to_the_next_level() {
        let mut m = offering("A1");
        let mut s = Settings::default();
        select(&mut m, Item::LevelUp);
        assert_eq!(m.key(Key::Enter, &mut s), Action::Changed(Item::Level));
        assert_eq!(s.max_level, "A1");
        assert_eq!(m.level_offer, None, "answered: the row goes away");
        assert_eq!(m.item(), Item::Level, "the cursor lands on the level it changed");
    }

    #[test]
    fn not_now_on_the_offer_changes_no_setting() {
        let mut m = offering("A1");
        let mut s = Settings::default();
        let before = s.clone();
        select(&mut m, Item::LevelUp);
        assert_eq!(m.key(Key::Right, &mut s), Action::None, "the arrows only pick an answer");
        assert!(!m.level_yes);
        assert_eq!(m.key(Key::Enter, &mut s), Action::LevelStay);
        assert_eq!(s, before);
        assert_eq!(m.level_offer, None);
    }

    #[test]
    fn a_click_on_yes_or_not_now_confirms_it_and_on_the_label_only_selects() {
        let y = TOP + GAME.len() as i32 * ROW_H + 4;
        let mut s = Settings::default();
        let mut m = offering("A1");
        assert_eq!(m.click(20, y, &mut s), Action::None);
        assert_eq!(m.item(), Item::LevelUp);
        let (yes_x, not_x) = m.offer_x(s.native);
        assert_eq!(m.click(not_x + 2, y, &mut s), Action::LevelStay);
        let mut m = offering("A1");
        assert_eq!(m.click(yes_x + 2, y, &mut s), Action::Changed(Item::Level));
        assert_eq!(s.max_level, "A1");
    }

    fn set(id: &str, on: bool) -> SetRow {
        SetRow { id: id.into(), title: id.to_uppercase(), on, learned: 1, lessons: 4 }
    }

    #[test]
    fn my_lessons_row_names_what_there_is() {
        let mut m = menu();
        let s = Settings::default();
        assert_eq!(m.value(Item::MyLessons, &s), "nenhuma");
        m.sets = vec![set("sre", true)];
        assert_eq!(m.value(Item::MyLessons, &s), "★ SRE", "one set: its name, with the mark");
        m.sets.push(set("dba", false));
        assert_eq!(m.value(Item::MyLessons, &s), "2 conjuntos");
    }

    #[test]
    fn my_lessons_with_none_copies_the_way_to_make_them() {
        let mut m = menu();
        let mut s = Settings::default();
        select(&mut m, Item::MyLessons);
        assert_eq!(m.key(Key::Enter, &mut s), Action::None);
        assert_eq!(m.list_open(), Some(Item::MyLessons));
        assert_eq!(m.key(Key::Enter, &mut s), Action::CopyLessonsStart);
        assert_eq!(m.key(Key::Esc, &mut s), Action::None);
        assert_eq!(m.list_open(), None, "Esc closes the list, not the panel");
        assert_eq!(m.key(Key::Esc, &mut s), Action::Close);
    }

    #[test]
    fn arrows_in_my_lessons_turn_a_set_off_in_the_settings() {
        let mut m = menu();
        let mut s = Settings::default();
        m.sets = vec![set("sre", true)];
        select(&mut m, Item::MyLessons);
        m.key(Key::Enter, &mut s);
        assert_eq!(m.key(Key::Right, &mut s), Action::Changed(Item::MyLessons));
        assert_eq!(s.disabled_sets, ["sre"]);
        assert!(m.sets_note.contains("SRE"), "{}", m.sets_note);
        assert_eq!(m.key(Key::Left, &mut s), Action::Changed(Item::MyLessons));
        assert!(s.disabled_sets.is_empty(), "and on again");
    }

    #[test]
    fn a_click_opens_a_set_then_shares_it_and_delete_needs_yes() {
        let mut m = menu();
        let mut s = Settings::default();
        m.sets = vec![set("sre", true), set("dba", true)];
        select(&mut m, Item::MyLessons);
        m.key(Key::Enter, &mut s);
        let row = |r: i32| LIST_TOP + r * ROW_H + 4;
        assert_eq!(m.click(60, row(1), &mut s), Action::None, "opens DBA");
        assert_eq!(m.click(60, row(1), &mut s), Action::ShareSet("dba".into()));
        assert_eq!(m.click(60, row(2), &mut s), Action::None, "Apagar asks");
        assert_eq!(m.click(60, row(0), &mut s), Action::DeleteSet("dba".into()));
        m.sets.pop();
        m.sets_changed();
        assert_eq!(m.list_open(), Some(Item::MyLessons), "the list stays, on the sets left");
    }

    #[test]
    fn my_lessons_draws_in_both_languages_with_a_long_title() {
        for native in Native::ALL {
            assert!(font::text_width(T::MyLessonsFooter.get(native)) <= WIDTH - 12, "the footer is cut");
        }
        let mut m = menu();
        m.sets = vec![SetRow {
            id: "x".into(),
            title: "Um título bem comprido demais para caber".into(),
            on: false,
            learned: 10,
            lessons: 120,
        }];
        for native in Native::ALL {
            let mut s = Settings { native, ..Settings::default() };
            select(&mut m, Item::MyLessons);
            m.key(Key::Enter, &mut s);
            let mut c = Canvas::new(WIDTH, HEIGHT);
            m.draw(&mut c, &s, 0.0);
            m.key(Key::Enter, &mut s);
            m.draw(&mut c, &s, 0.0);
            m.close_list();
        }
    }
}
