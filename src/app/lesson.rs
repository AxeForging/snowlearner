//! The lesson flow, independent of windows and audio devices:
//! the mage poses a challenge → cue read aloud → listen → score → melt (or
//! retry) → record; plus combos, the daily goal, nudges and the end-of-day
//! recap. It drives the scene and asks the app to run speech jobs.

use crate::app::flashcard::Hand;
use crate::config::settings::DIALOGUE_TURNS;
use crate::lang::text;
use crate::lang::{Lines, Native, T};
use crate::learn::cue::{self, Segment};
use crate::learn::deck::{Answer, Deck, LEVELS, PRE_A1, Phrase, TopicCount, TopicLevels};
use crate::learn::dialogue;
use crate::learn::flashcards::flashcards;
use crate::learn::glossary::Glossary;
use crate::learn::heard;
use crate::learn::path;
use crate::learn::picker::{self, Exercise, Mode, Practice};
use crate::learn::schedule::{self, CONQUERED, Card};
use crate::learn::streak::{self, Streak};
use crate::render::font;
use crate::scene::Scene;
use crate::scene::hud::{self, Caption, Meter, Reward, Stats, Status, SummaryLine, SummaryPanel};
use crate::scene::pyro::Spell;
use crate::speech::endpoint::ListenPlan;
use crate::speech::matcher::{self, WordHit};
use crate::speech::replay;
use crate::speech::tts::Speed;
use crate::speech::worker::{Job, SpeechEvent, Utterance};
use crate::store::history::{Answered, Attempt, History};
use chrono::{DateTime, Local, NaiveDate, NaiveTime};

pub const MAX_TRIES: u32 = 3;
/// Widest caption tag that still fits beside the status, in art pixels (#622).
const TAG_MAX: i32 = 200;
/// Correct answers in a row that call the sun.
pub const SUN_COMBO: u32 = 3;
/// Right answers in a row that call the comet instead of the sun (#114).
pub const COMET_COMBO: u32 = 6;
const _: () = assert!(hud::PIPS == SUN_COMBO, "one pip per answer toward the sun");

/// Right answers still missing after `combo` in a row, and the reward they call (#115).
pub fn next_reward(combo: u32) -> (u32, Reward) {
    let next = (combo / SUN_COMBO + 1) * SUN_COMBO;
    (next - combo, if next % COMET_COMBO == 0 { Reward::Comet } else { Reward::Sun })
}

/// The frost mage's groan on a right answer grows with the streak (#115).
fn groan_for(combo: u32) -> Lines {
    match combo {
        0 | 1 => Lines::MageGroan,
        2..=4 => Lines::MageGroanWorried,
        _ => Lines::MageGroanDesperate,
    }
}
const RESULT_SECONDS: f32 = 3.5;
/// After a replayed answer the spell lands this long after its end (s): the
/// speaker keeps 120 ms plus its latency after the last sample (#252).
const REPLAY_TAIL: f32 = 0.25;
/// The result stays this long after the spell lands (s), so the next listen
/// never opens before the impact is heard (#252).
const IMPACT_SETTLE: f32 = 1.0;
const RETRY_PAUSE: f32 = 2.5;
/// Hotkey auto-repeat / double clicks within this window are ignored.
const DEBOUNCE: f32 = 0.8;
/// How long a "didn't hear you" prompt waits before closing on its own.
const WAIT_USER: f32 = 25.0;
const SUMMARY_LINGER: f32 = 8.0;
const LAST_SUMMARY_KEY: &str = "last_summary_day";
/// The day moving up a level was last offered after an answer (once a day).
const LEVEL_UP_OFFERED_KEY: &str = "level_up_offered_day";
/// "<day> <level>": when the learner said "not now" to moving up from that level.
const LEVEL_UP_DECLINED_KEY: &str = "level_up_declined";
/// Days a "not now" keeps the offer away.
pub const LEVEL_UP_PAUSE_DAYS: i64 = 7;

#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    /// Main hotkey: start a challenge, confirm (no mic), or skip ahead.
    Primary,
    /// Summary hotkey.
    Summary,
    /// Esc / dismiss.
    Dismiss,
    /// The help key: show and say the phrase, then listen again (#461).
    Assist,
    Speech(SpeechEvent),
    Tick {
        dt: f32,
        now: DateTime<Local>,
    },
}

#[derive(Debug, Clone)]
pub struct Options {
    /// The learner's own language: every text here and the cue's native parts.
    pub native: Native,
    pub threshold: f32,
    pub can_listen: bool,
    /// Seconds you get to start answering (recall gets +4).
    pub listen_seconds: f32,
    pub hotkey: String,
    /// Whether `hotkey` reaches the app on this machine (a global hotkey that
    /// registered, or a GNOME shortcut). When not, hints name only the orb.
    pub hotkey_works: bool,
    pub summary_hotkey: String,
    /// The help key, where it reaches the app; None keeps it out of the footers (#461).
    pub assist_hotkey: Option<String>,
    pub summary_at: NaiveTime,
    /// Seconds idle before the warrior nudges you (from the commitment level).
    pub ask_every: f32,
    pub practice: Practice,
    /// Phrases to say, or questions to answer with spaced reinforcement (#220),
    /// one at a time or several in a row (#693).
    pub exercise: Exercise,
    /// Questions in a free dialogue: `DIALOGUE_TURNS`, or 0 for a random length there (#693).
    pub dialogue_turns: u32,
    /// Which answer tier is asked (and shown); every tier always counts.
    pub answer: Answer,
    /// Only practice these topics (empty = all).
    pub topics: Vec<String>,
    /// Highest CEFR level to practice.
    pub max_level: String,
    pub daily_goal: u32,
    /// Play back a right answer in the learner's own voice (#116).
    pub replay_voice: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Stage {
    Speaking,
    Listening,
    Confirm,
    Result {
        until: f32,
    },
    RetryPause {
        until: f32,
    },
    /// Heard nothing: wait for the learner to try again (no auto-retry frenzy).
    WaitUser {
        until: f32,
    },
}

enum State {
    Idle,
    /// `card` is where a question stood when asked (the question exercise).
    Challenge {
        phrase: usize,
        mode: Mode,
        stage: Stage,
        tries: u32,
        job: u64,
        card: Option<Card>,
    },
    Summary {
        job: u64,
        lines: usize,
        close_at: Option<f32>,
    },
}

/// One trace line for a new challenge (#333): why it came, where it stood,
/// and the lines and labels on screen (labels in brackets, the language quoted).
fn challenge_note(
    why: Option<schedule::Reason>,
    card: Option<Card>,
    mode: Mode,
    level: &str,
    p: &Phrase,
    cap: &Caption,
) -> String {
    let why = why.map_or("phrase", schedule::Reason::key);
    let boxed = card.map_or_else(|| "-".to_string(), |c| c.box_index.to_string());
    let mode = match mode {
        Mode::Repeat => "repeat",
        Mode::Recall => "recall",
    };
    let mut lines = vec![String::new()];
    for (i, seg) in cap.segments.iter().enumerate() {
        if cap.breaks.contains(&i) {
            lines.push(String::new());
        }
        let line = lines.last_mut().expect("one line at least");
        if !line.is_empty() {
            line.push(' ');
        }
        match seg {
            Segment::Native(t) => line.push_str(&format!("[{t}]")),
            Segment::Target(t) => line.push_str(&format!("{t:?}")),
        }
    }
    let mut note = format!(
        "challenge: why={why} box={boxed} mode={mode} level={level} item={} topic={} tag={:?} lines={}",
        p.level.as_deref().unwrap_or("-"),
        p.topic,
        cap.tag,
        lines.join(" / ")
    );
    if !cap.alts.is_empty() {
        note.push_str(&format!(" alts={:?}", cap.alts.join(" | ")));
    }
    if !cap.meaning.is_empty() {
        note.push_str(&format!(" meaning={:?}", cap.meaning));
    }
    note
}

/// A question caption's pieces and the ones that start a line (#323).
#[derive(Default)]
struct QuestionView {
    segments: Vec<Segment>,
    breaks: Vec<usize>,
}

impl QuestionView {
    /// Adds a line: its label (native, never spoken), then its piece.
    fn line(&mut self, label: Option<String>, piece: Segment) {
        if !self.segments.is_empty() {
            self.breaks.push(self.segments.len());
        }
        self.segments.extend(label.map(Segment::Native));
        self.segments.push(piece);
    }
}

/// A dialogue being played (#446): its turns in order and how they went.
/// A free dialogue (#693) has no script: its turns are picked one by one.
#[derive(Debug, Clone)]
struct DialogueRun {
    /// The scripted dialogue (position in the deck's) and its level; None
    /// for a free dialogue.
    script: Option<(usize, &'static str)>,
    /// The turns asked so far; a scripted dialogue knows them all from the start.
    turns: Vec<usize>,
    /// How many turns it means to ask. A free dialogue whose topic runs
    /// out of questions ends before.
    length: usize,
    /// Turns answered right, for a free dialogue's closing line.
    right: usize,
    /// The answer is shown and the questions are not graded.
    guided: bool,
    /// The turn being asked.
    at: usize,
    /// Some turn needed more than one try.
    retried: bool,
    /// Some turn ran out of tries and had its answer revealed.
    missed: bool,
}

pub struct Lesson {
    deck: Deck,
    opts: Options,
    history: History,
    state: State,
    clock: f32,
    idle_for: f32,
    next_job: u64,
    last_phrase: Option<String>,
    roll: u32,
    combo: u32,
    done_today: u32,
    goal_celebrated: bool,
    paused: bool,
    last_primary: f32,
    /// Silences in a row on this question: the first one listens again on its own.
    silences: u32,
    /// The question asked last, so it is not asked twice in a row.
    last_ask: Option<String>,
    /// "Today: N to review, M new" was shown since the options last changed.
    outlook_shown: bool,
    /// When speech began in the answer being heard, from `Thinking` (#333).
    onset_ms: Option<u32>,
    /// The answer being heard was already under way when the mic opened (#380).
    cut_in: bool,
    /// This question already heard a cut-in miss again: the next one counts.
    cut_in_heard_again: bool,
    /// The app showed an answer that was hidden, for help or by asking again
    /// after two silences: a pass is not a clean one (#461, #478).
    assisted: bool,
    /// The help card is on screen: more to read, so more time to think (#461).
    assist_open: bool,
    /// What the last challenge showed and why it came, for the trace (#333).
    trace_note: Option<String>,
    /// The dialogue under way, turn by turn (#446).
    dialogue: Option<DialogueRun>,
    /// A dialogue was already offered this session: at most one.
    dialogue_offered: bool,
    /// Which expressions have a meaning, for what is heard on the computer
    /// (#533). Read once, when the first words are heard with this deck.
    glossary: Option<Glossary>,
    /// A deck read again during a lesson, put in once it ends (#622).
    pending_deck: Option<Deck>,
}

impl Lesson {
    /// The note the last challenge left for the trace, once (#333). The app
    /// writes it with the time; the lesson only says what was on screen.
    pub fn take_trace_note(&mut self) -> Option<String> {
        self.trace_note.take()
    }

    /// Leaves the trace note for the challenge just shown, and forgets the
    /// last answer's onset.
    fn note_challenge(
        &mut self,
        why: Option<schedule::Reason>,
        card: Option<Card>,
        mode: Mode,
        p: &Phrase,
        scene: &Scene,
    ) {
        self.onset_ms = None;
        self.cut_in = false;
        if let Some(cap) = &scene.hud.caption {
            self.trace_note = Some(challenge_note(why, card, mode, &self.opts.max_level, p, cap));
        }
    }

    pub fn new(deck: Deck, opts: Options, history: History) -> Lesson {
        let today = Local::now().date_naive();
        let done_today = history
            .day_summary(&deck.language, today)
            .map(|rows| rows.iter().filter(|r| r.successes > 0).count() as u32)
            .unwrap_or(0);
        Lesson {
            goal_celebrated: done_today >= opts.daily_goal,
            deck,
            opts,
            history,
            state: State::Idle,
            clock: 0.0,
            idle_for: 0.0,
            next_job: 1,
            last_phrase: None,
            roll: 7,
            combo: 0,
            done_today,
            paused: false,
            last_primary: f32::NEG_INFINITY,
            silences: 0,
            last_ask: None,
            outlook_shown: false,
            onset_ms: None,
            cut_in: false,
            cut_in_heard_again: false,
            assisted: false,
            assist_open: false,
            trace_note: None,
            dialogue: None,
            dialogue_offered: false,
            glossary: None,
            pending_deck: None,
        }
    }

    /// Puts tips and the progress corner on a fresh scene.
    pub fn attach(&self, scene: &mut Scene) {
        scene.tips = self.tips();
        self.refresh_stats(scene);
    }

    pub fn deck(&self) -> &Deck {
        &self.deck
    }

    pub fn options(&self) -> &Options {
        &self.opts
    }

    /// Pre-A1: the learner knows no English yet.
    fn beginner(&self) -> bool {
        self.opts.max_level == PRE_A1
    }

    fn target_speed(&self) -> Speed {
        target_speed(&self.opts.max_level)
    }

    /// Switches language (deck) live. Cancels whatever is on screen.
    pub fn set_deck(&mut self, deck: Deck, scene: &mut Scene) {
        self.pending_deck = None;
        self.dialogue = None; // its turns point into the old deck
        self.close(scene);
        let today = Local::now().date_naive();
        self.done_today = self
            .history
            .day_summary(&deck.language, today)
            .map(|rows| rows.iter().filter(|r| r.successes > 0).count() as u32)
            .unwrap_or(0);
        self.goal_celebrated = self.done_today >= self.opts.daily_goal;
        let known = deck.topics();
        self.opts.topics.retain(|t| known.contains(t)); // another deck's (or a typo'd) topics mean nothing here
        self.deck = deck;
        self.glossary = None;
        self.last_phrase = None;
        self.last_ask = None;
        self.outlook_shown = false;
        self.combo = 0;
        scene.tips = self.tips();
        self.refresh_stats(scene);
    }

    /// The same language's deck read again (#620: a lesson set added or
    /// removed). Never cuts what is on screen (#622): during a lesson or a
    /// dialogue it waits, and is put in as soon as the learner is free.
    pub fn reload_deck(&mut self, deck: Deck, scene: &mut Scene) {
        if self.is_idle() && self.dialogue.is_none() {
            let combo = self.combo;
            let same = deck.language == self.deck.language;
            self.set_deck(deck, scene);
            if same {
                self.combo = combo;
            }
        } else {
            self.pending_deck = Some(deck);
        }
    }

    /// What to say when nothing can be asked: when only the learner's own
    /// sets are ticked, that they have nothing at this level (#622).
    fn nothing_to_ask(&self) -> String {
        let n = self.opts.native;
        let from_sets = |t: &String| self.deck.phrases.iter().any(|p| p.set.is_some() && &p.topic == t);
        if !self.opts.topics.is_empty() && self.opts.topics.iter().all(from_sets) {
            return T::SetNothingAtLevel.fill(n, &[&self.opts.max_level]);
        }
        T::NoPhrases.get(n).to_string()
    }

    /// Topics with something at the current level and how many items each
    /// has there: what the panel's checklist offers.
    pub fn topics(&self) -> Vec<TopicCount> {
        self.deck.topic_counts(&self.opts.max_level)
    }

    /// What each level adds to every topic, for the panel's level list (#376).
    pub fn topic_levels(&self) -> Vec<TopicLevels> {
        self.deck.topic_levels()
    }

    /// Unticks topics with nothing at the current level ("trabalho" at
    /// pre-A1) and returns them, so the caller can say so and save the
    /// setting. Topics the deck doesn't have at all are unticked quietly.
    /// Untick them all and every topic is in again.
    pub fn drop_empty_topics(&mut self, scene: &mut Scene) -> Vec<String> {
        let open: Vec<String> = self.topics().into_iter().map(|t| t.key).collect();
        let (keep, gone): (Vec<String>, Vec<String>) = self.opts.topics.iter().cloned().partition(|t| open.contains(t));
        if gone.is_empty() {
            return gone;
        }
        self.set_options(|o| o.topics = keep, scene);
        let known = self.deck.topics();
        gone.into_iter().filter(|t| known.contains(t)).collect()
    }

    pub fn set_options(&mut self, f: impl FnOnce(&mut Options), scene: &mut Scene) {
        let exercise = self.opts.exercise;
        f(&mut self.opts);
        self.outlook_shown &= self.opts.exercise == exercise;
        self.goal_celebrated = self.done_today >= self.opts.daily_goal;
        scene.tips = self.tips();
        self.refresh_stats(scene);
    }

    /// Words heard playing on the computer (#462), and the expressions they
    /// make (#533): kept, and nothing else. The words of an expression count
    /// too, so one recognized by mistake never costs a word.
    pub fn hear(&mut self, text: &str) {
        let mut words = heard::words(text);
        words.extend(heard::expressions(text, self.glossary()));
        if let Err(e) = self.history.hear(&self.deck.language, &words, Local::now()) {
            eprintln!("could not keep the words heard: {e:#}");
        }
    }

    fn glossary(&mut self) -> &Glossary {
        let (deck, native) = (&self.deck, self.opts.native);
        self.glossary.get_or_insert_with(|| Glossary::new(&deck.phrases, &deck.language, native))
    }

    /// What the word card works with (#464): the words heard that make a card,
    /// without the ones the lessons taught, and the answers so far. A history
    /// that cannot be read gives no cards.
    pub fn flashcards(&mut self) -> Hand {
        self.glossary();
        let language = &self.deck.language;
        let Some(glossary) = &self.glossary else { return Hand::default() };
        let stats = self.history.stats(language, Local::now().date_naive()).unwrap_or_default();
        let known = heard::known_words(&self.deck.phrases, &stats, glossary);
        let heard = self.history.heard_words(language).unwrap_or_default();
        Hand {
            heard: !heard.is_empty(),
            deck: flashcards(heard.into_iter().map(|w| (w.word, w.count)), &known, glossary),
            log: self.history.flashcard_log(language).unwrap_or_default(),
        }
    }

    /// Keeps one answer to a word card. It is no practice: nothing melts, and
    /// no goal, streak or recap counts it.
    pub fn record_flashcard(&self, word: &str, knew: bool) {
        if let Err(e) = self.history.record_flashcard(&self.deck.language, word, knew, Local::now()) {
            eprintln!("could not keep the word card's answer: {e:#}");
        }
    }

    /// The learner's lesson sets for the panel (#623), from the deck waiting
    /// for the lesson to end when there is one: what the panel changed shows at once.
    pub fn my_sets(&self) -> Vec<crate::app::my_lessons::SetRow> {
        let stats = self.history.stats(&self.deck.language, Local::now().date_naive()).unwrap_or_default();
        crate::app::my_lessons::rows(self.pending_deck.as_ref().unwrap_or(&self.deck), &stats)
    }

    /// What you know, are learning and comes next, for the current filters.
    pub fn progress(&self) -> crate::learn::progress::Progress {
        let stats = self.history.stats(&self.deck.language, Local::now().date_naive()).unwrap_or_default();
        let progress =
            crate::learn::progress::progress(&self.deck.phrases, &self.selection(), &stats).with_streak(self.streak());
        match self.opts.exercise {
            Exercise::Questions | Exercise::Dialogues => {
                let cards = self.cards();
                let dialogues = dialogue::standings(
                    &self.deck.dialogues,
                    &self.deck.phrases,
                    &self.questions(),
                    &cards,
                    &self.dialogue_cards(),
                    &self.opts.max_level,
                );
                progress.with_questions(&self.deck.phrases, &self.selection(), &cards).with_dialogues(dialogues)
            }
            Exercise::Phrases => progress,
        }
    }

    /// Days in a row with a right answer in this language (spec 006 R13).
    pub fn streak(&self) -> Streak {
        let days = self.history.success_days(&self.deck.language).unwrap_or_default();
        streak::streak(&days, Local::now().date_naive())
    }

    /// Phrases currently in rotation (topic + level filters).
    pub fn selection(&self) -> Vec<usize> {
        self.deck.selection(&self.opts.topics, &self.opts.max_level)
    }

    /// Warrior tips built from the hotkeys and the deck.
    pub fn tips(&self) -> Vec<String> {
        let (hk, n) = (&self.opts.hotkey, self.opts.native);
        let mut tips = vec![
            T::TipHotkey.fill(n, &[hk]),
            T::TipFreeze.fill(n, &[hk]),
            T::TipRecap.fill(n, &[&self.opts.summary_hotkey]),
            T::TipSun.fill(n, &[&SUN_COMBO]),
        ];
        if let Some(say) = matcher::assist_phrases(&self.deck.language).first().filter(|_| self.opts.can_listen) {
            tips.push(T::TipAssist.fill(n, &[say]));
        }
        tips.extend(self.deck.tips.iter().cloned());
        for &i in self.selection().iter().take(80) {
            if let Some(t) = &self.deck.phrases[i].tip {
                tips.push(T::TipPrefix.fill(n, &[t]));
            }
        }
        tips
    }

    pub fn is_idle(&self) -> bool {
        matches!(self.state, State::Idle)
    }

    pub fn combo(&self) -> u32 {
        self.combo
    }

    pub fn done_today(&self) -> u32 {
        self.done_today
    }

    fn job_id(&mut self) -> u64 {
        self.next_job += 1;
        self.next_job
    }

    fn roll(&mut self) -> f32 {
        self.roll = self.roll.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        ((self.roll >> 8) % 1000) as f32 / 1000.0
    }

    fn line(&mut self, lines: Lines) -> String {
        let lines = lines.get(self.opts.native);
        let r = self.roll();
        lines[((r * lines.len() as f32) as usize).min(lines.len() - 1)].to_string()
    }

    fn phrase(&self, i: usize) -> &Phrase {
        &self.deck.phrases[i]
    }

    fn parts(&self, segments: &[Segment]) -> Vec<Utterance> {
        segments
            .iter()
            .map(|s| match s {
                Segment::Native(t) => {
                    Utterance { text: t.clone(), lang: self.opts.native.code().into(), speed: Speed::Normal }
                }
                Segment::Target(t) => {
                    Utterance { text: t.clone(), lang: self.deck.language.clone(), speed: self.target_speed() }
                }
            })
            .collect()
    }

    fn cue_for(&self, p: &Phrase, mode: Mode) -> Vec<Segment> {
        match mode {
            Mode::Repeat => p.cue_for(self.opts.answer),
            Mode::Recall => p.recall_cue(&self.deck.language_name, self.opts.native),
        }
    }

    /// The answer the learner is asked for (the chosen tier, or the complete one).
    fn shown(&self, p: &Phrase) -> String {
        p.shown(self.opts.answer).to_string()
    }

    /// Tier of the asked answer: what "confirm" without a mic counts as.
    fn shown_tier(&self, p: &Phrase) -> Answer {
        let shown = p.shown(self.opts.answer);
        p.tiers().into_iter().find(|(_, s)| *s == shown).map_or(Answer::Complete, |(t, _)| t)
    }

    fn tag(&self, p: &Phrase, mode: Mode) -> String {
        let n = self.opts.native;
        // In a dialogue, where it stands: short enough to fit beside the status (#446).
        // A lesson from the learner's own set names it with the mark, where the topic goes (#622, #651).
        let topic = self.deck.topic_name(n, &p.topic);
        if let Some(d) = &self.dialogue {
            let turn = T::DialogueTag.fill(n, &[&(d.at + 1), &d.length]);
            return format!("{turn} · {topic}");
        }
        let mode = match mode {
            Mode::Repeat => T::TagRepeat,
            Mode::Recall => T::TagRecall,
        };
        let kind = if self.opts.exercise.asks_questions() && p.ask.is_some() {
            T::TagQuestion.get(n)
        } else {
            path::Stage::of(p).singular(n)
        };
        let full = format!("{kind} · {topic} · {}", mode.get(n));
        let Some(set) = self.deck.set_label(&p.topic).filter(|_| font::text_width(&full) > TAG_MAX) else {
            return full;
        };
        // A set's long name matters more than the kind and the mode; only a name too long
        // even alone is cut, and the mark stays.
        if font::text_width(&topic) <= TAG_MAX {
            return topic;
        }
        text::mine(&super::flashcard::cut(&set, TAG_MAX - font::text_width(&text::mine(""))))
    }

    fn refresh_stats(&self, scene: &mut Scene) {
        let (to_reward, reward) = next_reward(self.combo);
        scene.hud.stats = Some(Stats {
            streak: text::streak_short(self.opts.native, self.streak().days),
            to_reward,
            reward,
            done: self.done_today,
            goal: self.opts.daily_goal,
            combo: self.combo,
            label: format!(
                "{} · {}",
                self.deck.language.to_uppercase(),
                text::topics_label(self.opts.native, &self.opts.topics, |k| self.deck.topic_name(self.opts.native, k))
                    .unwrap_or_else(|| T::AllTopics.get(self.opts.native).into())
            ),
        });
    }

    /// Paused (black hole): no lessons, nudges or recaps until resumed.
    /// Returns the jobs to send (stopping a recap being read).
    pub fn set_paused(&mut self, on: bool, scene: &mut Scene) -> Vec<Job> {
        let mut jobs = Vec::new();
        self.paused = on;
        if on {
            self.hush(&mut jobs);
            self.dialogue = None; // ends unrecorded, as Esc does
            self.close(scene);
        }
        self.idle_for = 0.0;
        jobs
    }

    /// Leaving the recap stops its reading (at the end of the current line).
    fn hush(&self, jobs: &mut Vec<Job>) {
        if matches!(self.state, State::Summary { .. }) {
            jobs.push(Job::StopSpeaking);
        }
    }

    pub fn handle(&mut self, input: Input, scene: &mut Scene) -> Vec<Job> {
        let mut jobs = Vec::new();
        if self.is_idle()
            && self.dialogue.is_none()
            && let Some(deck) = self.pending_deck.take()
        {
            self.reload_deck(deck, scene);
        }
        if self.paused {
            match input {
                Input::Tick { dt, .. } => self.clock += dt,
                Input::Primary | Input::Summary => scene.hud.toast(T::PausedToast.get(self.opts.native), 3.0),
                _ => {}
            }
            return jobs;
        }
        match input {
            Input::Tick { dt, now } => self.tick(dt, now, scene, &mut jobs),
            Input::Primary => self.primary(scene, &mut jobs),
            Input::Summary => {
                let open = matches!(self.state, State::Summary { .. });
                self.dialogue = None;
                self.hush(&mut jobs);
                self.close(scene);
                if !open {
                    self.start_summary(Local::now(), scene, &mut jobs);
                }
            }
            Input::Dismiss => {
                self.dialogue = None;
                self.hush(&mut jobs);
                self.close(scene);
            }
            Input::Assist => self.assist_key(scene, &mut jobs),
            Input::Speech(ev) => self.speech(ev, scene, &mut jobs),
        }
        jobs
    }

    fn primary(&mut self, scene: &mut Scene, jobs: &mut Vec<Job>) {
        let bounce = self.clock - self.last_primary < DEBOUNCE;
        self.last_primary = self.clock;
        let skipping = matches!(
            self.state,
            State::Summary { .. } | State::Challenge { stage: Stage::Result { .. } | Stage::WaitUser { .. }, .. }
        );
        if bounce && skipping {
            return; // held hotkey / double click: don't skip ahead
        }
        match self.state {
            State::Idle => self.start_challenge(scene, jobs),
            State::Challenge { phrase, stage: Stage::WaitUser { .. }, tries, .. } => {
                self.replay(phrase, tries, scene, jobs)
            }
            State::Challenge { stage: Stage::Listening, .. } => {
                // "I'm done talking": stop the mic now instead of waiting for silence.
                jobs.push(Job::StopListening);
                if let Some(c) = &mut scene.hud.caption {
                    c.footer = T::Analyzing.get(self.opts.native).into();
                }
            }
            State::Challenge { phrase, stage: Stage::Confirm, tries, .. } => {
                let p = self.phrase(phrase);
                let (say, tier) = (self.shown(p), self.shown_tier(p));
                self.finish_attempt(phrase, tries, &say, 1.0, Some(tier), 0.0, scene);
            }
            State::Challenge { stage: Stage::Result { .. }, .. } if self.dialogue.is_some() => {
                self.hush(jobs);
                self.end_challenge(scene, jobs);
            }
            State::Challenge { stage: Stage::Result { .. }, .. } | State::Summary { .. } => {
                self.hush(jobs);
                self.close(scene);
                self.start_challenge(scene, jobs);
            }
            _ => {}
        }
    }

    /// The help key (#461). It works wherever the lesson waits for the learner,
    /// also with no mic. Not while the voice reads (it would only start over)
    /// nor while an answer already said is being judged.
    fn assist_key(&mut self, scene: &mut Scene, jobs: &mut Vec<Job>) {
        let State::Challenge { stage, .. } = self.state else { return };
        let judging = scene.hud.caption.as_ref().is_some_and(|c| c.status == Status::Thinking);
        match stage {
            Stage::Listening if judging => return,
            Stage::Listening => jobs.push(Job::StopListening),
            Stage::Confirm | Stage::RetryPause { .. } | Stage::WaitUser { .. } => {}
            Stage::Speaking | Stage::Result { .. } => return,
        }
        self.assist("key", scene, jobs);
    }

    /// Opens the help card: what the phrase means, how it sounds and when it is
    /// said, then the phrase aloud and the mic again (#461). Not a try: nothing
    /// is recorded. A hidden answer is now shown, so the item goes on as a
    /// repeat and its pass counts like one after a miss, never as a clean one.
    fn assist(&mut self, via: &str, scene: &mut Scene, jobs: &mut Vec<Job>) {
        let State::Challenge { phrase, mode, tries, card, .. } = self.state else { return };
        let revealed = mode == Mode::Recall && tries == 0;
        self.onset_ms = None;
        self.cut_in = false;
        scene.set_listening(false);
        scene.set_thinking(false);
        self.replay(phrase, tries, scene, jobs);
        self.assist_open = true;
        let p = self.phrase(phrase).clone();
        let shown = self.shown(&p);
        let view = if card.is_some() && p.ask.is_some() {
            self.question_caption_written(&p)
        } else {
            QuestionView { segments: vec![Segment::Target(shown.clone())], breaks: Vec::new() }
        };
        self.trace_note = Some(format!("assist: via={via} tries={tries} revealed={revealed}"));
        let Some(c) = &mut scene.hud.caption else { return };
        c.voiced = cue::voiced(&view.segments, &[Segment::Target(shown.clone())]);
        c.active = c.voiced[0];
        (c.segments, c.breaks) = (view.segments, view.breaks);
        c.alts = Vec::new(); // one phrase to read: the card explains this one
        c.counted = None;
        c.listen = None;
        // Written for `say`: another tier on screen sounds different.
        c.respelling = p.respelling.filter(|_| shown == p.say);
        c.situation = p.situation;
        c.tip = p.tip;
    }

    /// `footer` with the help key after it, where the key reaches the app.
    fn with_assist(&self, footer: String) -> String {
        match &self.opts.assist_hotkey {
            Some(key) => format!("{footer} · {}", T::FooterAssist.fill(self.opts.native, &[key])),
            None => footer,
        }
    }

    fn start_challenge(&mut self, scene: &mut Scene, jobs: &mut Vec<Job>) {
        match self.opts.exercise {
            Exercise::Questions => return self.start_question(scene, jobs),
            Exercise::Dialogues => return self.start_conversation(scene, jobs),
            Exercise::Phrases => {}
        }
        let today = Local::now().date_naive();
        let stats = self.history.stats(&self.deck.language, today).unwrap_or_default();
        let roll = self.roll();
        // The path opens words first, then chunks, then phrases.
        let open = path::unlocked(&self.deck.phrases, &self.selection(), &stats);
        let Some(i) = picker::pick(&self.deck.phrases, &open, &stats, self.last_phrase.as_deref(), roll) else {
            scene.hud.toast(self.nothing_to_ask(), 4.0);
            return;
        };
        let p = self.phrase(i).clone();
        // Someone who knows nothing yet always hears the answer first.
        let practice = if self.beginner() { Practice::Repeat } else { self.opts.practice };
        let mode = picker::mode_for(practice, stats.get(&p.say).copied().unwrap_or_default());
        self.last_phrase = Some(p.say.clone());
        let job = self.job_id();
        self.state = State::Challenge { phrase: i, mode, stage: Stage::Speaking, tries: 0, job, card: None };
        self.silences = 0;
        self.cut_in_heard_again = false;
        (self.assisted, self.assist_open) = (false, false);
        self.idle_for = 0.0;
        scene.set_practicing(true);
        let ask = self.line(if mode == Mode::Recall { Lines::MageAskRecall } else { Lines::MageAskRepeat });
        scene.mage_say(ask, 3.0);
        scene.hud.summary = None;
        let cue = self.cue_for(&p, mode);
        scene.hud.caption = Some(Caption {
            segments: cue.clone(),
            breaks: Vec::new(),
            question: None,
            voiced: Vec::new(),
            say: self.shown(&p),
            active: None,
            alts: if mode == Mode::Repeat { p.alternatives(self.opts.answer, self.opts.native) } else { Vec::new() },
            counted: None,
            meaning: if mode == Mode::Repeat { p.meaning.clone() } else { String::new() },
            status: Status::Speaking,
            feedback: None,
            heard: None,
            tip: None,
            respelling: None,
            situation: None,
            footer: String::new(),
            tag: self.tag(&p, mode),
            listen: None,
        });
        self.note_challenge(None, None, mode, &p, scene);
        jobs.push(Job::Speak { id: job, parts: self.parts(&cue) });
    }

    /// Phrases with a question, within the filters, in path order (#220).
    pub fn questions(&self) -> Vec<usize> {
        let with_ask: Vec<usize> =
            self.selection().into_iter().filter(|&i| self.deck.phrases[i].ask.is_some()).collect();
        path::ordered(&self.deck.phrases, &with_ask)
    }

    /// Every question's box, rebuilt from the history.
    fn cards(&self) -> std::collections::HashMap<String, Card> {
        let log = self.history.question_log(&self.deck.language).unwrap_or_default();
        schedule::cards(&schedule::current_asks(log, &self.deck.phrases), self.opts.answer, MAX_TRIES)
    }

    /// Up to A1 the question is also written; from A2 it is only heard
    /// until the learner has answered.
    fn question_written(&self) -> bool {
        let rank = |l: &str| LEVELS.iter().position(|x| *x == l);
        rank(&self.opts.max_level) <= rank("A1")
    }

    /// A question screen, one line per part: the situation (when `situation`),
    /// the question (written, or "listen" when `written` is false) and the answer
    /// to say (when `answer`). At pre-A1 the question and the answer are
    /// labelled "Pergunta:" and "Diga:", so they never read as one sentence (#323).
    fn question_view(&self, p: &Phrase, situation: bool, written: bool, answer: bool) -> QuestionView {
        let n = self.opts.native;
        let labels = self.beginner();
        let mut view = QuestionView::default();
        if situation {
            view.segments.extend(p.situation.iter().map(|s| Segment::Native(s.clone())));
        }
        let question = if written {
            Segment::Target(p.ask.clone().unwrap_or_default())
        } else {
            let lang = text::language_name(n, &self.deck.language);
            Segment::Native(T::ListenQuestion.fill(n, &[&lang]))
        };
        view.line(labels.then(|| T::QuestionLabel.get(n).to_string()), question);
        if answer {
            view.line(labels.then(|| T::CueSay.get(n).to_string()), Segment::Target(self.shown(p)));
        }
        view
    }

    /// The question's caption. A pre-A1 learner reads the situation first: many
    /// of their answers are facts the situation sets, not the question's words
    /// (#312), and in repeat it says why this is the answer (#323).
    fn question_caption(&self, p: &Phrase, mode: Mode) -> QuestionView {
        self.question_view(p, self.beginner(), self.question_written(), mode == Mode::Repeat)
    }

    /// After a miss: the situation, the question and the answer.
    fn question_reveal(&self, p: &Phrase) -> QuestionView {
        self.question_view(p, true, true, true)
    }

    /// After a right answer: the question written, then the answer.
    fn question_caption_written(&self, p: &Phrase) -> QuestionView {
        self.question_view(p, false, true, true)
    }

    /// The answer tiers shown beside the asked one. None on a pre-A1 question
    /// screen, so there is one answer to read; every tier still counts when said (#323).
    fn alternatives(&self, p: &Phrase) -> Vec<String> {
        if self.tiers_hidden(p) { Vec::new() } else { p.alternatives(self.opts.answer, self.opts.native) }
    }

    /// A choice question answered by listing its options: that is not
    /// choosing (#350, #368).
    fn lists_choices(&self, p: &Phrase, heard: &str) -> bool {
        let lang = &self.deck.language;
        self.opts.exercise.asks_questions() && matcher::lists_choices(heard, &p.choices(lang), lang)
    }

    fn tiers_hidden(&self, p: &Phrase) -> bool {
        self.beginner() && p.ask.is_some() && self.opts.exercise.asks_questions()
    }

    /// The question exercise: the schedule picks, only the language is spoken.
    /// Once a session, an open dialogue comes first (#446).
    fn start_question(&mut self, scene: &mut Scene, jobs: &mut Vec<Job>) {
        let today = Local::now().date_naive();
        let questions = self.questions();
        let cards = self.cards();
        if self.dialogue.is_none() && !self.dialogue_offered && self.start_dialogue(&questions, &cards, scene) {
            return self.start_turn(scene, jobs);
        }
        let picked =
            schedule::pick_with_reason(&self.deck.phrases, &questions, &cards, today, self.last_ask.as_deref());
        let Some((i, why)) = picked else {
            scene.hud.toast(T::NoQuestions.get(self.opts.native), 4.0);
            return;
        };
        if !self.outlook_shown {
            self.outlook_shown = true;
            let (due, new) = schedule::outlook(&self.deck.phrases, &questions, &cards, today);
            scene.hud.toast(T::QuestionsToday.fill(self.opts.native, &[&due, &new]), 4.0);
        }
        let card = self.phrase(i).ask.as_ref().and_then(|a| cards.get(a)).copied().unwrap_or_default();
        let mode = schedule::mode_for(self.opts.practice, card, self.beginner());
        self.ask_question(i, Some(why), card, mode, scene, jobs);
    }

    /// Every dialogue's own card, rebuilt from the history (#446).
    fn dialogue_cards(&self) -> std::collections::HashMap<String, Card> {
        let log = self.history.dialogue_log(&self.deck.language).unwrap_or_default();
        schedule::cards(&log, Answer::All, MAX_TRIES)
    }

    /// Starts the dialogue that is open and due, if any: says where it
    /// happens. True when one starts; at most one is offered a session in
    /// the question exercise. In the dialogue exercise there is no such
    /// limit, but one played today waits for tomorrow (#693): a guided run
    /// stays due all day, and replaying it would take every press.
    fn start_dialogue(
        &mut self,
        questions: &[usize],
        cards: &std::collections::HashMap<String, Card>,
        scene: &mut Scene,
    ) -> bool {
        let today = Local::now().date_naive();
        let dialogue_cards = self.dialogue_cards();
        let level = dialogue::level_for(&self.opts.max_level);
        let played_today = |d: &dialogue::Dialogue| {
            let card = level.and_then(|l| dialogue_cards.get(&dialogue::key(&d.id, l)));
            card.is_some_and(|c| c.last_day == Some(today))
        };
        let again = self.opts.exercise == Exercise::Dialogues;
        let open: Vec<usize> =
            (0..self.deck.dialogues.len()).filter(|&i| !(again && played_today(&self.deck.dialogues[i]))).collect();
        let dialogues: Vec<dialogue::Dialogue> = open.iter().map(|&i| self.deck.dialogues[i].clone()).collect();
        let Some(o) = dialogue::offer(
            &dialogues,
            &self.deck.phrases,
            questions,
            cards,
            &dialogue_cards,
            &self.opts.max_level,
            today,
        ) else {
            return false;
        };
        let at = open[o.dialogue];
        self.dialogue_offered = true;
        let situation = self.deck.dialogues[at].situation.clone();
        scene.hud.toast(T::DialogueStart.fill(self.opts.native, &[&situation]), 6.0);
        self.dialogue = Some(DialogueRun {
            script: Some((at, o.level)),
            length: o.turns.len(),
            turns: o.turns,
            right: 0,
            guided: o.guided,
            at: 0,
            retried: false,
            missed: false,
        });
        true
    }

    /// The dialogue exercise (#693): every press starts a dialogue. A
    /// scripted one open and due comes first; otherwise a free one, whose
    /// first question the schedule picks as in the question exercise and
    /// whose topic the next ones keep to.
    fn start_conversation(&mut self, scene: &mut Scene, jobs: &mut Vec<Job>) {
        let today = Local::now().date_naive();
        let questions = self.questions();
        let cards = self.cards();
        if self.start_dialogue(&questions, &cards, scene) {
            return self.start_turn(scene, jobs);
        }
        let picked =
            schedule::pick_with_reason(&self.deck.phrases, &questions, &cards, today, self.last_ask.as_deref());
        let Some((i, why)) = picked else {
            scene.hud.toast(T::NoQuestions.get(self.opts.native), 4.0);
            return;
        };
        let length = self.dialogue_length();
        let n = self.opts.native;
        let topic = self.deck.topic_name(n, &self.phrase(i).topic);
        scene.hud.toast(T::DialogueStart.fill(n, &[&topic]), 4.0);
        self.dialogue = Some(DialogueRun {
            script: None,
            turns: vec![i],
            length,
            right: 0,
            guided: false,
            at: 0,
            retried: false,
            missed: false,
        });
        self.ask_free_turn(i, why, &cards, scene, jobs);
    }

    /// How many questions this free dialogue asks: the setting, or a roll
    /// of the lesson's own when it is 0 (random).
    fn dialogue_length(&mut self) -> usize {
        let (low, high) = (*DIALOGUE_TURNS.start(), *DIALOGUE_TURNS.end());
        let turns = match self.opts.dialogue_turns {
            0 => (low + (self.roll() * (high - low + 1) as f32) as u32).min(high),
            n => n.clamp(low, high),
        };
        turns as usize
    }

    /// The next question of a free dialogue, as the question exercise's
    /// schedule picks it, among the questions of its first turn's topic it
    /// has not asked yet. A new one only while the schedule may open one
    /// today over every question, so a dialogue spends no more of the daily
    /// cap than single presses would. None: the topic ran out.
    fn next_free_turn(&self, asked: &[usize]) -> Option<(usize, schedule::Reason)> {
        let today = Local::now().date_naive();
        let questions = self.questions();
        let cards = self.cards();
        let (_, can_open) = schedule::outlook(&self.deck.phrases, &questions, &cards, today);
        let topic = &self.phrase(*asked.first()?).topic;
        let left: Vec<usize> = questions
            .iter()
            .copied()
            .filter(|i| !asked.contains(i) && &self.phrase(*i).topic == topic)
            .filter(|&i| can_open > 0 || !schedule::card_of(&cards, self.phrase(i)).is_new())
            .collect();
        schedule::pick_with_reason(&self.deck.phrases, &left, &cards, today, self.last_ask.as_deref())
    }

    /// Asks question `i` as a free dialogue's turn: shown and graded as in
    /// the question exercise.
    fn ask_free_turn(
        &mut self,
        i: usize,
        why: schedule::Reason,
        cards: &std::collections::HashMap<String, Card>,
        scene: &mut Scene,
        jobs: &mut Vec<Job>,
    ) {
        let card = schedule::card_of(cards, self.phrase(i));
        let mode = schedule::mode_for(self.opts.practice, card, self.beginner());
        self.ask_question(i, Some(why), card, mode, scene, jobs);
        if let (Some(note), Some(run)) = (&mut self.trace_note, &self.dialogue) {
            note.push_str(&format!(" dialogue=free turn={}/{}", run.at + 1, run.length));
        }
    }

    /// Asks the dialogue's current turn: guided with the answer on screen,
    /// or from memory.
    fn start_turn(&mut self, scene: &mut Scene, jobs: &mut Vec<Job>) {
        let Some(run) = &self.dialogue else { return };
        let Some((dialogue, _)) = run.script else { return };
        let (i, guided, at, of) = (run.turns[run.at], run.guided, run.at + 1, run.turns.len());
        let id = self.deck.dialogues[dialogue].id.clone();
        let cards = self.cards();
        let card = self.phrase(i).ask.as_ref().and_then(|a| cards.get(a)).copied().unwrap_or_default();
        let mode = if guided { Mode::Repeat } else { Mode::Recall };
        self.ask_question(i, None, card, mode, scene, jobs);
        if let Some(note) = &mut self.trace_note {
            note.push_str(&format!(" dialogue={id} turn={at}/{of} guided={guided}"));
        }
    }

    /// True while a dialogue's turn is asked with its answer shown: such an
    /// answer is not recall, so it grades nothing.
    fn guided_turn(&self) -> bool {
        self.dialogue.as_ref().is_some_and(|d| d.guided)
    }

    /// A scripted dialogue is under way (#446); a free one is not (#693).
    fn scripted(&self) -> bool {
        self.dialogue.as_ref().is_some_and(|d| d.script.is_some())
    }

    /// Shows question `i` and has it spoken.
    fn ask_question(
        &mut self,
        i: usize,
        why: Option<schedule::Reason>,
        card: Card,
        mode: Mode,
        scene: &mut Scene,
        jobs: &mut Vec<Job>,
    ) {
        let p = self.phrase(i).clone();
        self.last_phrase = Some(p.say.clone());
        self.last_ask = p.ask.clone();
        let job = self.job_id();
        self.state = State::Challenge { phrase: i, mode, stage: Stage::Speaking, tries: 0, job, card: Some(card) };
        self.silences = 0;
        self.cut_in_heard_again = false;
        (self.assisted, self.assist_open) = (false, false);
        self.idle_for = 0.0;
        scene.set_practicing(true);
        let ask = self.line(if mode == Mode::Recall { Lines::MageAskRecall } else { Lines::MageAskRepeat });
        scene.mage_say(ask, 3.0);
        scene.hud.summary = None;
        let mut spoken = vec![Segment::Target(p.ask.clone().unwrap_or_default())];
        if mode == Mode::Repeat {
            spoken.push(Segment::Target(self.shown(&p)));
        }
        let view = self.question_caption(&p, mode);
        scene.hud.caption = Some(Caption {
            voiced: cue::voiced(&view.segments, &spoken),
            segments: view.segments,
            breaks: view.breaks,
            question: if self.beginner() { p.ask.clone() } else { None },
            say: self.shown(&p),
            active: None,
            alts: if mode == Mode::Repeat { self.alternatives(&p) } else { Vec::new() },
            counted: None,
            meaning: if mode == Mode::Repeat { p.meaning.clone() } else { String::new() },
            status: Status::Speaking,
            feedback: None,
            heard: None,
            tip: None,
            respelling: None,
            situation: None,
            footer: String::new(),
            tag: self.tag(&p, mode),
            listen: None,
        });
        self.note_challenge(why, Some(card), mode, &p, scene);
        jobs.push(Job::Speak { id: job, parts: self.parts(&spoken) });
    }

    /// The footer line for a question once it is over: its box move and when
    /// it comes back; a conquest is celebrated with a toast (no melt).
    /// The level the learner may move up to now (#224): the questions at
    /// this level are reinforced, and "not now" was not said from this level
    /// in the last `LEVEL_UP_PAUSE_DAYS`. The game only offers; the learner decides.
    pub fn level_offer(&self) -> Option<&'static str> {
        let today = Local::now().date_naive();
        let declined = self.history.meta(LEVEL_UP_DECLINED_KEY).ok().flatten();
        let paused = declined.as_deref().and_then(|v| v.split_once(' ')).is_some_and(|(day, level)| {
            let day = day.parse::<NaiveDate>().ok();
            level == self.opts.max_level && day.is_some_and(|d| (today - d).num_days() < LEVEL_UP_PAUSE_DAYS)
        });
        if paused {
            return None;
        }
        schedule::level_up(&self.deck.phrases, &self.questions(), &self.cards(), &self.opts.max_level)
    }

    /// "Not now": the offer stays away for `LEVEL_UP_PAUSE_DAYS` at this level.
    pub fn decline_level_up(&mut self) {
        let value = format!("{} {}", Local::now().date_naive(), self.opts.max_level);
        let _ = self.history.set_meta(LEVEL_UP_DECLINED_KEY, &value);
    }

    /// After a right answer to a question: offers moving up, at most once a day.
    fn offer_level_up(&mut self, scene: &mut Scene) {
        let Some(next) = self.level_offer() else { return };
        let today = Local::now().date_naive().to_string();
        if self.history.meta(LEVEL_UP_OFFERED_KEY).ok().flatten().as_deref() == Some(today.as_str()) {
            return;
        }
        let _ = self.history.set_meta(LEVEL_UP_OFFERED_KEY, &today);
        let n = self.opts.native;
        let here = text::level(n, &self.opts.max_level);
        scene.hud.toast(T::LevelUpToast.fill(n, &[&here, &text::level(n, next)]), 6.0);
        // What changes: leaving pre-A1 speeds the voice up (`target_speed`),
        // from A2 the question is only heard (`question_written`).
        let change = match next {
            "A1" => T::LevelUpFaster,
            "A2" => T::LevelUpHeard,
            _ => T::LevelUpLonger,
        };
        scene.warrior.say(change.fill(n, &[&text::level(n, next)]), 6.0);
    }

    fn question_news(&self, p: &Phrase, before: Card, scene: &mut Scene) -> String {
        let Some(ask) = &p.ask else { return String::new() };
        let today = Local::now().date_naive();
        let after = self.cards().get(ask).copied().unwrap_or_default();
        let n = self.opts.native;
        let back = match after.returns_in(today) {
            0 => T::ReturnsToday.get(n).to_string(),
            1 => T::ReturnsTomorrow.get(n).to_string(),
            d => T::ReturnsInDays.fill(n, &[&d]),
        };
        if after.box_index == CONQUERED && before.box_index < CONQUERED {
            scene.hud.toast(T::Conquered.fill(n, &[ask]), 5.0);
        }
        T::QuestionBox.fill(n, &[&before.box_index, &after.box_index, &back])
    }

    fn after_cue(&mut self, scene: &mut Scene, jobs: &mut Vec<Job>) {
        let slack = if self.beginner() { matcher::BEGINNER_SLACK } else { 0 };
        let footer = if self.opts.can_listen { T::FooterDone } else { T::FooterConfirm };
        let footer = self.with_assist(footer.fill(self.opts.native, &[&self.opts.hotkey]));
        let State::Challenge { phrase, mode, stage, job, .. } = &mut self.state else { return };
        // Room for the longest tier: any of them is a right answer.
        let words = self.deck.phrases[*phrase].tiers().iter().map(|(_, s)| s.split_whitespace().count()).max();
        let words = words.unwrap_or(1);
        let recall = *mode == Mode::Recall;
        // Recalling, or reading the help card, takes longer than repeating.
        let more = recall || self.assist_open;
        let mut plan = ListenPlan::for_phrase(words, recall);
        plan.think = self.opts.listen_seconds + if more { 4.0 } else { 0.0 };
        if self.opts.can_listen {
            scene.set_listening(true);
        }
        let cap = scene.hud.caption.as_mut();
        if self.opts.can_listen {
            *stage = Stage::Listening;
            if let Some(c) = cap {
                c.active = None;
                c.status = Status::Listening;
                c.footer = footer;
                c.listen = Some(Meter { level: 0.0, speaking: false, think_left: plan.think, think_total: plan.think });
            }
            let question = self.opts.exercise.asks_questions();
            let expect = expect(&self.deck, *phrase, slack, self.opts.threshold, question);
            jobs.push(Job::Listen { id: *job, lang: self.deck.language.clone(), plan, expect: Some(expect) });
        } else {
            *stage = Stage::Confirm;
            if let Some(c) = cap {
                c.active = None;
                c.status = Status::Confirm;
                c.footer = footer;
            }
        }
    }

    fn speech(&mut self, ev: SpeechEvent, scene: &mut Scene, jobs: &mut Vec<Job>) {
        let current = match self.state {
            State::Challenge { job, .. } | State::Summary { job, .. } => job,
            State::Idle => return,
        };
        if ev.id() != current {
            return; // stale: belongs to a cancelled challenge
        }
        match (&mut self.state, ev) {
            (State::Summary { lines, .. }, SpeechEvent::Part { index, .. }) => {
                if let Some(panel) = &mut scene.hud.summary {
                    panel.active = (index > 0 && index <= *lines).then(|| index - 1);
                }
            }
            (State::Summary { close_at, .. }, SpeechEvent::Spoken { .. } | SpeechEvent::Failed { .. }) => {
                *close_at = Some(self.clock + SUMMARY_LINGER);
                if let Some(panel) = &mut scene.hud.summary {
                    panel.active = None;
                }
            }
            (State::Challenge { stage: Stage::Speaking, .. }, SpeechEvent::Part { index, .. }) => {
                if let Some(c) = &mut scene.hud.caption {
                    c.active = if c.voiced.is_empty() { Some(index) } else { c.voiced.get(index).copied().flatten() };
                }
            }
            (State::Challenge { stage: Stage::Speaking, .. }, SpeechEvent::Spoken { .. }) => {
                self.after_cue(scene, jobs)
            }
            (State::Challenge { stage: Stage::Speaking, .. }, SpeechEvent::Failed { error, .. }) => {
                scene.hud.toast(T::VoiceUnavailable.fill(self.opts.native, &[&error]), 5.0);
                if let Some(c) = &mut scene.hud.caption {
                    c.respelling = None; // it supports the voice, never stands in for it (#461)
                }
                self.after_cue(scene, jobs);
            }
            (State::Challenge { stage: Stage::Listening, .. }, SpeechEvent::Level { level, speaking, .. }) => {
                scene.set_voice(level, speaking);
                if let Some(m) = scene.hud.caption.as_mut().and_then(|c| c.listen.as_mut()) {
                    m.level = level;
                    m.speaking |= speaking;
                }
            }
            (State::Challenge { stage: Stage::Listening, .. }, SpeechEvent::Thinking { onset_ms, cut_in, .. }) => {
                self.onset_ms = onset_ms;
                self.cut_in = cut_in;
                if let Some(c) = &mut scene.hud.caption {
                    c.status = Status::Thinking;
                }
                scene.set_thinking(true);
            }
            (
                State::Challenge { phrase, stage: Stage::Listening, tries, .. },
                SpeechEvent::Heard { id, text, replay_seconds },
            ) => {
                let (phrase, tries) = (*phrase, *tries);
                if matcher::is_hallucination(&text) {
                    // Whisper invented "Thank you for watching" out of noise: that's silence,
                    // even where it would match an answer (#324).
                    self.silence(scene, jobs);
                    return;
                }
                let p = self.phrase(phrase).clone();
                let slack = if self.beginner() { matcher::BEGINNER_SLACK } else { 0 };
                // Every tier counts. The one said is the highest whose words were
                // all heard, not the best score: the shorter tiers sit inside the
                // polished one, so a slip in the long answer must not hand the
                // reward to them; the best score decides when none is whole.
                // The learner's name is never scored (#340): it leaves the answers and what was heard.
                let name = p.learner_name.as_deref().unwrap_or_default();
                let answers = p.answers();
                let texts: Vec<String> = answers.iter().map(|(_, a)| matcher::without(a, name)).collect();
                let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
                let (say, heard) = (matcher::without(&p.say, name), matcher::without(&text, name));
                let lang = &self.deck.language;
                let (m, best) = matcher::score_any(&texts, &say, &heard, slack, lang);
                let passed = m.passed(self.opts.threshold) && !self.lists_choices(&p, &heard);
                if !passed && matcher::asks_for_assist(&text, lang, &texts) {
                    self.assist("voice", scene, jobs);
                    return;
                }
                if !passed && std::mem::take(&mut self.cut_in) && !self.cut_in_heard_again {
                    // Its start was said before the mic opened, so whisper got only
                    // the tail: not a try. Heard again once per question (#380).
                    self.cut_in_heard_again = true;
                    scene.mage_say(T::MageSayAgain.get(self.opts.native), 2.5);
                    scene.hud.toast(T::CutIn.get(self.opts.native), 6.0);
                    self.after_cue(scene, jobs);
                    return;
                }
                let whole = answers.iter().zip(&texts).rev().find_map(|((tier, _), a)| {
                    matcher::score_lenient(a, &heard, slack, lang).words.iter().all(|w| w.hit).then_some(*tier)
                });
                let said = passed.then(|| whole.unwrap_or(answers[best].0));
                // Feedback is shown on the asked phrase. When another option on
                // screen is what counted, that option lights up instead.
                let shown = self.shown(&p);
                let other =
                    said.and_then(|t| p.tiers().into_iter().find(|(tier, _)| *tier == t)).filter(|(_, s)| *s != shown);
                let words = if passed {
                    shown
                        .split_whitespace()
                        .map(|w| WordHit { word: w.to_string(), hit: other.is_none(), stand_in: None })
                        .collect()
                } else {
                    let mut words = matcher::score_tier(&shown, &p.say, &text, slack, &self.deck.language).words;
                    for w in words.iter_mut().filter(|w| matcher::is_unscored(&w.word, name)) {
                        w.hit = true;
                    }
                    words
                };
                let hidden = self.tiers_hidden(&p);
                if let Some(c) = &mut scene.hud.caption {
                    c.feedback = Some(words);
                    c.heard = Some(text.clone());
                    // After a miss the phrase's tip stays through the next tries (#102).
                    c.tip = if passed { None } else { p.tip.clone() };
                    (c.respelling, c.situation) = (None, None);
                    if passed && !hidden {
                        // Now that it's said, show every other way to say it.
                        c.alts = p
                            .tiers()
                            .iter()
                            .filter(|(_, s)| *s != shown)
                            .map(|(t, s)| format!("{}: {s}", t.label(self.opts.native)))
                            .collect();
                    }
                    c.counted = other.and_then(|(_, s)| c.alts.iter().position(|a| a.ends_with(s)));
                }
                self.finish_attempt(phrase, tries, &text, m.score, said, replay_seconds, scene);
                if passed && self.opts.replay_voice {
                    // The worker plays it; the lesson never touches a device.
                    jobs.push(Job::ReplayAnswer { id });
                }
            }
            (State::Challenge { stage: Stage::Listening, .. }, SpeechEvent::NoSpeech { .. }) => {
                self.silence(scene, jobs)
            }
            (State::Challenge { stage, .. }, SpeechEvent::Failed { error, .. }) if *stage == Stage::Listening => {
                // Mic or model trouble: fall back to self-confirmation.
                *stage = Stage::Confirm;
                self.confirm_instead(scene, T::MicUnavailable.fill(self.opts.native, &[&error]));
            }
            (State::Challenge { stage, .. }, SpeechEvent::Refused { refusal, .. }) if *stage == Stage::Listening => {
                // The speech server refused the key or hit its limit: said in the
                // learner's words, and the lesson goes on by self-confirmation.
                *stage = Stage::Confirm;
                self.confirm_instead(scene, crate::lang::text::refusal(self.opts.native, refusal).to_string());
            }
            _ => {}
        }
    }

    /// Listening failed: `note` says why, and the learner confirms the answer themselves.
    fn confirm_instead(&self, scene: &mut Scene, note: String) {
        scene.hud.toast(note, 6.0);
        let footer = self.with_assist(T::FooterConfirm.fill(self.opts.native, &[&self.opts.hotkey]));
        if let Some(c) = &mut scene.hud.caption {
            c.listen = None;
            c.status = Status::Confirm;
            c.footer = footer;
        }
    }

    /// Nothing (real) was heard: not a wrong answer, never recorded. The
    /// first time the mic opens again at once (the learner may just have been
    /// slow to start); the second time in a row the lesson says it heard
    /// nothing and waits for the learner, counting down to closing, so someone
    /// who walked away is asked at most twice (#98).
    fn silence(&mut self, scene: &mut Scene, jobs: &mut Vec<Job>) {
        let n = self.opts.native;
        self.silences += 1;
        if self.silences == 1 {
            scene.mage_say(T::MageSayAgain.get(n), 2.5);
            self.after_cue(scene, jobs);
            return;
        }
        if let State::Challenge { stage, .. } = &mut self.state {
            *stage = Stage::WaitUser { until: self.clock + WAIT_USER };
        }
        scene.set_listening(false);
        scene.mage_say(T::MageHeardNothing.get(n), 2.5);
        let footer = self.silence_footer(WAIT_USER);
        if let Some(c) = &mut scene.hud.caption {
            c.status = Status::Silent;
            c.listen = None;
            c.heard = Some(T::Silence.get(n).into());
            c.footer = footer;
        }
    }

    /// What to do after a silence, and in how many seconds the question closes.
    /// The hotkey is named only where it reaches the app.
    fn silence_footer(&self, left: f32) -> String {
        let (n, secs) = (self.opts.native, left.max(0.0).ceil() as u32);
        self.with_assist(if self.opts.hotkey_works {
            T::FooterSilence.fill(n, &[&self.opts.hotkey, &secs])
        } else {
            T::FooterSilenceOrb.fill(n, &[&secs])
        })
    }

    /// Tells the learner what they just learned and what the path opened.
    fn path_news(&self, p: &Phrase, open_before: &[usize], scene: &mut Scene) {
        let Ok(stats) = self.history.stats(&self.deck.language, Local::now().date_naive()) else { return };
        if stats.get(&p.say).is_none_or(|s| s.successes_total != picker::RECALL_AFTER) {
            return; // not the moment it became known
        }
        scene.learned();
        let opened: Vec<usize> = path::unlocked(&self.deck.phrases, &self.selection(), &stats)
            .into_iter()
            .filter(|i| !open_before.contains(i))
            .collect();
        let n = self.opts.native;
        let mut news = T::Learned.fill(n, &[&p.say]);
        if let Some(&i) = opened.first() {
            let next = &self.deck.phrases[i];
            let stage = path::Stage::of(next);
            let reached = open_before.iter().all(|&j| path::Stage::of(&self.deck.phrases[j]) < stage);
            news = if reached {
                T::StageFirst.fill(n, &[&stage.welcome(n), &next.say])
            } else {
                T::NewItem.fill(n, &[&news, &stage.singular(n), &next.say])
            };
        }
        scene.hud.toast(news, 5.0);
    }

    /// Records an attempt; `said` is the tier of a right answer (None = a miss).
    /// `replay_seconds`: how long the answer plays back (`replay_voice`), 0.0 when it doesn't.
    #[allow(clippy::too_many_arguments)]
    fn finish_attempt(
        &mut self,
        phrase: usize,
        tries: u32,
        heard: &str,
        score: f32,
        said: Option<Answer>,
        replay_seconds: f32,
        scene: &mut Scene,
    ) {
        let passed = said.is_some();
        // The spell lands just after the replayed answer, never over it (#252).
        let land_in = if passed && self.opts.replay_voice && replay_seconds > 0.0 {
            (replay_seconds + REPLAY_TAIL).min(replay::MAX_SECONDS + REPLAY_TAIL)
        } else {
            0.0
        };
        let p = self.phrase(phrase).clone();
        let State::Challenge { mode, card, .. } = self.state else { return };
        let question = card.filter(|_| p.ask.is_some());
        // A guided dialogue turn shows its answer: it is said, not recalled.
        // A clean turn from memory moves no box either (only a miss does): the
        // question was already reinforced, the dialogue has its own card (#446).
        // A free dialogue has no card: its turns are graded as single questions (#693).
        let assisted = self.assisted;
        let clean_turn = self.scripted() && passed && tries == 0 && !assisted;
        let graded = question.filter(|_| !self.guided_turn() && !clean_turn);
        let turn = self.dialogue.as_ref().map(|d| {
            let id = d.script.map_or("free", |(i, _)| self.deck.dialogues[i].id.as_str());
            format!("{id} {}/{}", d.at + 1, d.length)
        });
        scene.set_listening(false);
        let today = Local::now().date_naive();
        let open_before = self
            .history
            .stats(&self.deck.language, today)
            .map(|s| path::unlocked(&self.deck.phrases, &self.selection(), &s))
            .unwrap_or_default();
        let exercise = if graded.is_some() { Exercise::Questions } else { Exercise::Phrases };
        let how = Answered {
            exercise,
            ask: graded.and(p.ask.clone()),
            tier: said,
            try_number: tries + 1,
            mode: Some(mode),
            level: Some(self.opts.max_level.clone()),
            onset_ms: self.onset_ms.take(),
            dialogue: turn,
            assisted,
        };
        let attempt = Attempt {
            at: Local::now(),
            language: self.deck.language.clone(),
            say: p.say.clone(),
            meaning: p.meaning.clone(),
            heard: heard.to_string(),
            score,
            success: passed,
        };
        let _ = self.history.record_answer(&attempt, &how);
        let tries = tries + 1;
        let n = self.opts.native;
        let over = passed || tries >= MAX_TRIES;
        let news = graded.filter(|_| over).map(|before| self.question_news(&p, before, scene));
        if over && let Some(run) = &mut self.dialogue {
            run.retried |= passed && (tries > 1 || assisted);
            run.missed |= !passed;
            run.right += usize::from(passed);
        }
        let with_news = |line: String| match &news {
            Some(box_line) => format!("{box_line} · {line}"),
            None => line,
        };
        // Inside a dialogue the key brings the next turn sooner, or ends it on the last one.
        let turn_line = self.dialogue.as_ref().map(|run| {
            let line = if run.at + 1 < run.length { T::FooterNextTurn } else { T::FooterLastTurn };
            with_news(line.fill(n, &[&self.opts.hotkey]))
        });
        let (stage, footer) = if passed {
            // With options on screen, tell which one counted (it picks the spell).
            let counted = said.filter(|_| p.tiers().len() > 1).map(|t| T::AnswerCounted.fill(n, &[&t.label(n)]));
            let next = turn_line.clone().unwrap_or_else(|| with_news(T::FooterNext.fill(n, &[&self.opts.hotkey])));
            let until = self.clock + RESULT_SECONDS.max(land_in + IMPACT_SETTLE);
            (Stage::Result { until }, format!("{}{next}", counted.unwrap_or_default()))
        } else if tries < MAX_TRIES {
            let hint = if self.lists_choices(&p, heard) {
                T::ChooseOne.fill(n, &[&p.say])
            } else {
                if mode == Mode::Recall { T::RetryRecall } else { T::RetryRepeat }.get(n).to_string()
            };
            (Stage::RetryPause { until: self.clock + RETRY_PAUSE }, T::Attempt.fill(n, &[&tries, &MAX_TRIES, &hint]))
        } else {
            (
                Stage::Result { until: self.clock + RESULT_SECONDS },
                turn_line.unwrap_or_else(|| with_news(T::GiveUp.get(n).into())),
            )
        };
        if let State::Challenge { stage: s, tries: t, .. } = &mut self.state {
            *s = stage;
            *t = tries;
        }

        if passed {
            let first_today = self
                .history
                .stats(&self.deck.language, Local::now().date_naive())
                .ok()
                .and_then(|s| s.get(&p.say).copied())
                .is_some_and(|s| s.successes_today == 1);
            if first_today {
                self.done_today += 1;
            }
            self.combo += 1;
            // Remembering from scratch is worth more than repeating.
            let power = if mode == Mode::Recall && tries == 1 { 1.5 } else { 1.0 };
            scene.celebrate(power, spell_for(said.unwrap_or(Answer::Complete)), land_in);
            let groan = self.line(groan_for(self.combo));
            scene.mage_say(groan, 3.5);
            if self.combo % COMET_COMBO == 0 {
                scene.comet();
                scene.hud.toast(T::ComboComet.fill(n, &[&self.combo]), 4.0);
            } else if self.combo % SUN_COMBO == 0 {
                scene.sun();
                scene.hud.toast(T::ComboSun.fill(n, &[&self.combo]), 4.0);
            }
            if question.is_none() {
                self.path_news(&p, &open_before, scene);
            }
            if self.done_today >= self.opts.daily_goal && !self.goal_celebrated {
                self.goal_celebrated = true;
                scene.hud.toast(T::GoalToast.fill(n, &[&self.opts.daily_goal]), 5.0);
                scene.warrior.say(T::GoalWarrior.get(n), 5.0);
            }
            if graded.is_some() && !self.scripted() {
                self.offer_level_up(scene);
            }
        } else {
            let laugh = self.line(Lines::MageLaugh);
            scene.miss();
            scene.mage_say(laugh, 3.5);
            if tries >= MAX_TRIES {
                self.combo = 0;
            }
        }
        self.refresh_stats(scene);
        let alts = self.alternatives(&p);
        if let Some(c) = &mut scene.hud.caption {
            c.active = None;
            c.listen = None;
            c.status = if passed { Status::Passed } else { Status::Failed };
            c.footer = footer;
            if question.is_some() && (over || mode == Mode::Recall) {
                // Once answered (or missed from memory) the question shows written.
                let view = if passed { self.question_caption_written(&p) } else { self.question_reveal(&p) };
                (c.segments, c.breaks) = (view.segments, view.breaks);
                if !passed {
                    c.alts = alts;
                    c.meaning = p.meaning.clone();
                }
            } else if !passed && mode == Mode::Recall {
                // Reveal the answer so the retry becomes a repeat.
                (c.segments, c.breaks) = (p.cue_for(self.opts.answer), Vec::new());
                c.alts = alts;
                c.meaning = p.meaning.clone();
            }
        }
    }

    fn tick(&mut self, dt: f32, now: DateTime<Local>, scene: &mut Scene, jobs: &mut Vec<Job>) {
        self.clock += dt;
        if let State::Challenge { stage: Stage::Listening, .. } = self.state
            && let Some(m) = scene.hud.caption.as_mut().and_then(|c| c.listen.as_mut())
            && !m.speaking
        {
            m.think_left = (m.think_left - dt).max(0.0);
        }
        // A meteor rain strikes rock by rock and the scene draws it only as the
        // spell is cast (#559): the result waits for its last rock to settle.
        if let State::Challenge { stage: Stage::Result { until }, .. } = &mut self.state
            && let Some(left) = scene.rain_left()
        {
            *until = until.max(self.clock + left + IMPACT_SETTLE);
        }
        match self.state {
            State::Idle => {
                self.idle_for += dt;
                if self.idle_for >= self.opts.ask_every {
                    self.idle_for = 0.0;
                    let n = self.opts.native;
                    scene.idle_nudge(&text::language_name(n, &self.deck.language));
                    let idle = T::WarriorIdle.fill(n, &[&self.opts.hotkey]);
                    scene.ambient_say(crate::scene::hand::Who::Warrior, idle, 6.0);
                    scene.hud.toast(T::ToastIdle.fill(n, &[&self.opts.hotkey]), 5.0);
                }
                self.maybe_auto_summary(now, scene, jobs);
            }
            State::Challenge { stage: Stage::Result { until }, .. } if self.clock >= until => {
                self.end_challenge(scene, jobs)
            }
            State::Challenge { phrase, stage: Stage::RetryPause { until }, tries, .. } if self.clock >= until => {
                self.replay(phrase, tries, scene, jobs)
            }
            State::Challenge { stage: Stage::WaitUser { until }, .. } if self.clock >= until => {
                // Gone mid-dialogue: it ends unrecorded and comes back another session.
                self.dialogue = None;
                self.close(scene)
            }
            State::Challenge { stage: Stage::WaitUser { until }, .. } => {
                let footer = self.silence_footer(until - self.clock);
                if let Some(c) = &mut scene.hud.caption {
                    c.footer = footer;
                }
            }
            State::Summary { close_at: Some(t), .. } if self.clock >= t => self.close(scene),
            _ => {}
        }
    }

    /// Replays just the target phrase (recall turns into repeat), then listens again.
    fn replay(&mut self, phrase: usize, tries: u32, scene: &mut Scene, jobs: &mut Vec<Job>) {
        let p = self.phrase(phrase).clone();
        let job = self.job_id();
        let card = match self.state {
            State::Challenge { card, mode, .. } => {
                // From here on the answer is on screen: after a miss the miss says so.
                self.assisted |= mode == Mode::Recall && tries == 0;
                card
            }
            _ => None,
        };
        self.state = State::Challenge { phrase, mode: Mode::Repeat, stage: Stage::Speaking, tries, job, card };
        self.silences = 0; // asked again: the next silence gets its own second chance
        self.assist_open = false;
        let tag = self.tag(&p, Mode::Repeat);
        let shown = self.shown(&p);
        let alts = self.alternatives(&p);
        if let Some(c) = &mut scene.hud.caption {
            c.status = Status::Speaking;
            c.feedback = None;
            c.heard = None;
            c.footer = String::new();
            c.tag = tag;
            (c.respelling, c.situation) = (None, None);
            let view = if card.is_some() && p.ask.is_some() {
                self.question_reveal(&p)
            } else {
                QuestionView { segments: p.cue_for(self.opts.answer), breaks: Vec::new() }
            };
            (c.segments, c.breaks) = (view.segments, view.breaks);
            c.alts = alts;
            c.meaning = p.meaning.clone();
            // Only the answer is spoken: its part lights the answer, not the first piece.
            c.voiced = cue::voiced(&c.segments, &[Segment::Target(shown.clone())]);
            c.active = c.voiced[0];
        }
        let part = Utterance { text: shown, lang: self.deck.language.clone(), speed: self.target_speed() };
        jobs.push(Job::Speak { id: job, parts: vec![part] });
    }

    fn maybe_auto_summary(&mut self, now: DateTime<Local>, scene: &mut Scene, jobs: &mut Vec<Job>) {
        if now.time() < self.opts.summary_at {
            return;
        }
        let today = now.date_naive().to_string();
        if self.history.meta(LAST_SUMMARY_KEY).ok().flatten().as_deref() == Some(today.as_str()) {
            return;
        }
        let _ = self.history.set_meta(LAST_SUMMARY_KEY, &today);
        self.start_summary(now, scene, jobs);
    }

    fn start_summary(&mut self, now: DateTime<Local>, scene: &mut Scene, jobs: &mut Vec<Job>) {
        let day = now.date_naive();
        let rows = self.history.day_summary(&self.deck.language, day).unwrap_or_default();
        let learned: Vec<_> = rows.iter().filter(|r| r.successes > 0).collect();
        let job = self.job_id();
        let n = self.opts.native;
        let mut parts = vec![Utterance {
            text: match learned.len() {
                0 => T::RecapNone.get(n).to_string(),
                1 => T::RecapOne.get(n).to_string(),
                k => T::RecapMany.fill(n, &[&k]),
            },
            lang: n.code().into(),
            speed: Speed::Normal,
        }];
        parts.extend(rows.iter().map(|r| Utterance {
            text: r.say.clone(),
            lang: self.deck.language.clone(),
            speed: self.target_speed(),
        }));
        scene.hud.caption = None;
        scene.hud.summary = Some(SummaryPanel {
            title: T::RecapTitle.fill(n, &[&day.format(T::RecapDate.get(n))]),
            lines: rows
                .iter()
                .map(|r| SummaryLine { say: r.say.clone(), meaning: r.meaning.clone(), ok: r.successes > 0 })
                .collect(),
            active: None,
            footer: T::RecapFooter.fill(n, &[&learned.len(), &rows.len(), &self.opts.daily_goal]),
        });
        self.state = State::Summary { job, lines: rows.len(), close_at: None };
        scene.set_practicing(true);
        jobs.push(Job::Speak { id: job, parts });
    }

    /// A challenge's result is over: in a dialogue the next turn comes at
    /// once, and after the last one a scripted dialogue is written down
    /// (#446) and a free one says how many went right (#693).
    fn end_challenge(&mut self, scene: &mut Scene, jobs: &mut Vec<Job>) {
        self.close(scene);
        let Some(run) = &self.dialogue else { return };
        if run.at + 1 < run.length {
            if run.script.is_some() {
                self.dialogue.as_mut().expect("a dialogue under way").at += 1;
                return self.start_turn(scene, jobs);
            }
            if let Some((i, why)) = self.next_free_turn(&run.turns) {
                let run = self.dialogue.as_mut().expect("a dialogue under way");
                run.turns.push(i);
                run.at += 1;
                let cards = self.cards();
                return self.ask_free_turn(i, why, &cards, scene, jobs);
            }
        }
        let run = self.dialogue.take().expect("a dialogue under way");
        let n = self.opts.native;
        let Some((dialogue, level)) = run.script else {
            scene.hud.toast(T::DialogueScore.fill(n, &[&run.right, &run.turns.len()]), 5.0);
            return;
        };
        let id = &self.deck.dialogues[dialogue].id;
        let (passed, try_number) = dialogue::outcome(run.retried, run.missed);
        let mode = if run.guided { Mode::Repeat } else { Mode::Recall };
        let key = dialogue::key(id, level);
        let _ = self.history.record_dialogue(&self.deck.language, &key, Local::now(), passed, try_number, mode);
        let done = if passed && !run.retried { T::DialogueDone } else { T::DialogueAgain };
        scene.hud.toast(done.get(n), 5.0);
    }

    fn close(&mut self, scene: &mut Scene) {
        self.state = State::Idle;
        self.idle_for = 0.0;
        scene.hud.caption = None;
        scene.hud.summary = None;
        scene.set_practicing(false);
    }
}

/// Says which ticked topics had nothing at the level (the HUD then shows
/// what is left, or "todos os temas"); short enough for a 320 px window:
/// names that don't fit become a count ("Sem 2 temas nesse nível.").
pub fn topic_dropped(native: Native, dropped: &[String]) -> String {
    let named = T::TopicDropped
        .fill(native, &[&text::topics_label(native, dropped, |k| text::topic(native, k)).unwrap_or_default()]);
    if crate::render::font::text_width(&named) <= 316 {
        return named;
    }
    T::TopicDropped.fill(native, &[&T::TopicsCount.fill(native, &[&dropped.len()])])
}

/// The fire mage's spell for the tier the learner said: fuller answer, bigger spell.
pub fn spell_for(said: Answer) -> Spell {
    match said {
        Answer::Short => Spell::Spark,
        Answer::Polished => Spell::Blaze,
        Answer::All | Answer::Complete => Spell::Fireball,
    }
}

/// How the target language is read: slower for a pre-A1 learner.
pub fn target_speed(max_level: &str) -> Speed {
    if max_level == PRE_A1 { Speed::Slower } else { Speed::Slow }
}

/// What the listener should expect: every right answer, and as a hint for a
/// second pass, deck phrases around this one with the target last.
fn expect(deck: &Deck, i: usize, slack: usize, threshold: f32, question: bool) -> matcher::Expect {
    let p = &deck.phrases[i];
    let around = deck.phrases.iter().enumerate().skip(i.saturating_sub(3)).take(7).filter(|(j, _)| *j != i);
    let mut hint: Vec<&str> = around.map(|(_, q)| q.say.as_str()).collect();
    hint.push(&p.say);
    // The name is in the hint, so whisper spells it, but never in what is scored (#340).
    let name = p.learner_name.clone().unwrap_or_default();
    matcher::Expect {
        answers: p.answers().into_iter().map(|(_, a)| matcher::without(a, &name)).collect(),
        say: matcher::without(&p.say, &name),
        lang: deck.language.clone(),
        slack,
        threshold,
        hint: hint.join(" "),
        unscored: name,
        choices: if question { p.choices(&deck.language) } else { Vec::new() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::level::Commitment;
    use crate::scene::form::Form;
    use crate::scene::sound::Sound;
    use chrono::TimeZone;

    struct Fixture {
        _dir: tempfile::TempDir,
        lesson: Lesson,
        scene: Scene,
    }

    const DECK: &str = "language='en'\nnative='pt-BR'\ntitle='t'\nlanguage_name='inglês'\n\
         [[tip]]\ntext='Falso amigo: actually'\n\
         [[phrase]]\nsay=\"I'm hungry\"\nmeaning='Estou com fome'\nsituation='Na hora do almoço.'\ntopic='comida'\nlevel='A1'\n\
         [[phrase]]\nsay='Could you repeat that?'\naccept=['Can you repeat that?']\nmeaning='Pode repetir?'\nsituation='Na call.'\ntopic='trabalho'\nlevel='A2'\n\
         [[phrase]]\nsay='Let us negotiate the contract'\nmeaning='Vamos negociar o contrato'\nsituation='Reunião.'\ntopic='trabalho'\nlevel='B2'";

    fn options(can_listen: bool) -> Options {
        Options {
            native: Native::PtBr,
            threshold: 0.72,
            can_listen,
            listen_seconds: 7.0,
            hotkey: "Ctrl+Alt+M".into(),
            hotkey_works: true,
            summary_hotkey: "Ctrl+Alt+J".into(),
            assist_hotkey: Some("Ctrl+Alt+H".into()),
            summary_at: NaiveTime::from_hms_opt(21, 0, 0).unwrap(),
            ask_every: 60.0,
            practice: Practice::Repeat,
            exercise: Exercise::Phrases,
            dialogue_turns: 3,
            answer: Answer::All,
            topics: Vec::new(),
            max_level: "B1".into(),
            daily_goal: 2,
            replay_voice: false,
        }
    }

    fn fixture_with(opts: Options) -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let history = History::open(&dir.path().join("h.sqlite3")).unwrap();
        let deck = Deck::parse(DECK).unwrap();
        let mut scene = Scene::new(240, 135, 1, Commitment::Relentless.pace(), true);
        for _ in 0..(120 * 30) {
            scene.step(1.0 / 30.0); // let snow pile up so melting is observable
        }
        Fixture { _dir: dir, lesson: Lesson::new(deck, opts, history), scene }
    }

    fn fixture(can_listen: bool) -> Fixture {
        fixture_with(options(can_listen))
    }

    #[test]
    fn what_the_computer_plays_is_kept_as_words_and_expressions_never_as_sentences() {
        let mut f = fixture(true);
        f.lesson.hear("They give up. She gave up, and zarch took care of it.");
        f.lesson.hear("What did they give? Up there it snows.");
        let heard = f.lesson.history.heard_words("en").unwrap();
        let count = |word: &str| heard.iter().find(|w| w.word == word).map_or(0, |w| w.count);
        assert_eq!((count("give up"), count("take care of")), (2, 1));
        assert_eq!((count("gave"), count("care")), (1, 1), "its words count too");
        assert!(heard.iter().all(|w| w.word.split(' ').count() <= 3), "{heard:?}");
    }

    #[test]
    fn heard_words_become_word_cards_and_answering_one_is_never_practice() {
        let mut f = fixture(true);
        assert!(!f.lesson.flashcards().heard, "nothing heard yet");
        f.lesson.hear("The old bridge. A new bridge over the river.");
        let (snow, done) = (f.scene.freeze_level(), f.lesson.done_today());
        f.lesson.record_flashcard("bridge", true);
        let hand = f.lesson.flashcards();
        assert!(hand.heard && hand.deck.iter().any(|c| c.word == "bridge" && c.heard == 2 && c.meaning == "ponte"));
        assert!(hand.deck.iter().all(|c| c.word != "the"));
        assert_eq!(hand.log.iter().map(|a| (a.word.as_str(), a.knew)).collect::<Vec<_>>(), [("bridge", true)]);
        assert_eq!((f.scene.freeze_level(), f.lesson.done_today(), f.lesson.combo()), (snow, done, 0));
        assert_eq!(f.lesson.streak().days, 0, "no streak either");
        assert!(f.lesson.is_idle());
    }

    #[test]
    fn another_language_is_heard_without_the_expressions_of_the_last_one() {
        let mut f = fixture(true);
        f.lesson.hear("They give up.");
        f.lesson.set_deck(Deck::builtin_for("es", Native::PtBr).unwrap(), &mut f.scene);
        f.lesson.hear("give up");
        let heard = f.lesson.history.heard_words("es").unwrap();
        assert!(heard.iter().all(|w| w.word != "give up"), "{heard:?}");
    }

    fn fixture_deck(src: &str) -> Fixture {
        let mut f = fixture(true);
        let deck = Deck::parse(src).unwrap();
        f.lesson.set_deck(deck, &mut f.scene);
        f
    }

    fn morning() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 9, 27, 10, 0, 0).unwrap()
    }

    impl Fixture {
        fn send(&mut self, i: Input) -> Vec<Job> {
            self.lesson.handle(i, &mut self.scene)
        }
        fn tick(&mut self, seconds: f32) -> Vec<Job> {
            let mut jobs = Vec::new();
            for _ in 0..(seconds * 10.0) as i32 {
                jobs.extend(self.send(Input::Tick { dt: 0.1, now: morning() }));
            }
            jobs
        }
        fn speak_job(jobs: &[Job]) -> (u64, Vec<Utterance>) {
            jobs.iter()
                .find_map(|j| match j {
                    Job::Speak { id, parts } => Some((*id, parts.clone())),
                    _ => None,
                })
                .expect("a Speak job")
        }
        fn current_say(&self) -> String {
            self.scene.hud.caption.as_ref().unwrap().say.clone()
        }
        /// Starts a challenge and answers it (correctly or not). Returns the phrase.
        fn answer(&mut self, correct: bool) -> String {
            let (id, _) = Fixture::speak_job(&self.send(Input::Primary));
            self.send(Input::Speech(SpeechEvent::Spoken { id }));
            let say = self.current_say();
            let text = if correct { say.clone() } else { "banana split".into() };
            self.send(Input::Speech(SpeechEvent::Heard { id, text, replay_seconds: 0.0 }));
            self.settle();
            say
        }
        /// Lets fireballs fly and land, a meteor rain to its last rock.
        fn settle(&mut self) {
            for _ in 0..105 {
                self.scene.step(1.0 / 30.0);
            }
        }
        fn finish(&mut self) {
            self.tick(RESULT_SECONDS + 0.2);
        }
    }

    /// The deck with one more lesson, as a set added while the app runs would make it.
    fn grown_deck() -> Deck {
        let mut deck = Deck::parse(DECK).unwrap();
        let mut extra = Phrase::new("Pager", "Bipe");
        extra.level = Some("A1".into());
        extra.topic = "plantão".into();
        extra.set = Some("sre-on-call".into());
        deck.phrases.push(extra);
        deck
    }

    #[test]
    fn a_reload_never_cuts_the_lesson_being_answered() {
        let mut f = fixture(true);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        let say = f.current_say();
        f.lesson.reload_deck(grown_deck(), &mut f.scene);
        assert!(!f.lesson.is_idle(), "the lesson goes on");
        assert_eq!(f.current_say(), say, "the same question stays on screen");
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        f.send(Input::Speech(SpeechEvent::Heard { id, text: say.clone(), replay_seconds: 0.0 }));
        assert_eq!(f.lesson.combo(), 1, "and its answer counts");
        assert_eq!(f.lesson.deck().phrases.len(), 3, "the new deck waits for the lesson to end");
        f.finish();
        assert!(f.lesson.is_idle());
        f.tick(0.2);
        assert_eq!(f.lesson.deck().phrases.len(), 4, "then it is in");
        assert_eq!(f.lesson.combo(), 1, "a reload of the same language keeps the streak of right answers");
    }

    #[test]
    fn a_reload_between_lessons_is_in_at_once() {
        let mut f = fixture(true);
        f.lesson.reload_deck(grown_deck(), &mut f.scene);
        assert_eq!(f.lesson.deck().phrases.len(), 4);
    }

    #[test]
    fn a_lesson_from_a_set_names_the_set_where_the_topic_goes() {
        let mut deck = grown_deck();
        deck.sets.push(crate::learn::deck::SetInfo { id: "sre-on-call".into(), title: "Plantão de SRE".into() });
        let mut f = fixture(true);
        f.lesson.set_deck(deck, &mut f.scene);
        f.lesson.set_options(|o| o.topics = vec!["plantão".into()], &mut f.scene);
        f.send(Input::Primary);
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert_eq!(cap.say, "Pager");
        assert!(cap.tag.contains("★ Plantão de SRE"), "the mark and the set's name where the topic goes: {}", cap.tag);
        assert!(!cap.tag.contains("suas lições"), "the mark says it, no words needed: {}", cap.tag);
        assert!(font::text_width(&cap.tag) <= TAG_MAX, "the tag fits beside the status");
    }

    #[test]
    fn the_hud_names_a_ticked_set_by_its_title_with_the_mark() {
        let mut deck = grown_deck();
        deck.sets.push(crate::learn::deck::SetInfo { id: "sre-on-call".into(), title: "Plantão de SRE".into() });
        let mut f = fixture(true);
        f.lesson.set_deck(deck, &mut f.scene);
        f.lesson.set_options(|o| o.topics = vec!["plantão".into()], &mut f.scene);
        f.send(Input::Primary);
        let label = &f.scene.hud.stats.as_ref().unwrap().label;
        assert!(label.ends_with(" · ★ Plantão de SRE"), "{label}");
        f.lesson.set_options(|o| o.topics = vec!["plantão".into(), "trabalho".into()], &mut f.scene);
        f.send(Input::Primary);
        let label = &f.scene.hud.stats.as_ref().unwrap().label;
        assert!(label.contains("★ Plantão de SRE") && label.contains("trabalho"), "{label}");
    }

    fn tag_for_set(title: &str) -> String {
        let mut deck = grown_deck();
        deck.sets.push(crate::learn::deck::SetInfo { id: "sre-on-call".into(), title: title.into() });
        let mut f = fixture(true);
        f.lesson.set_deck(deck, &mut f.scene);
        f.lesson.set_options(|o| o.topics = vec!["plantão".into()], &mut f.scene);
        f.send(Input::Primary);
        f.scene.hud.caption.as_ref().unwrap().tag.clone()
    }

    #[test]
    fn a_long_set_title_shows_whole_when_it_fits_alone() {
        // Seen live: "suas lições: Cozinha de restaura…". The name matters more than the kind.
        let title = "Cozinha de restaurante";
        let tag = tag_for_set(title);
        assert!(tag.contains(title) && !tag.contains('…'), "{tag}");
        assert!(font::text_width(&tag) <= TAG_MAX, "{tag}");
    }

    #[test]
    fn a_title_too_long_even_alone_is_cut_and_still_fits() {
        let title = "Plantão de SRE e bancos de dados";
        let tag = tag_for_set(title);
        assert!(tag.starts_with("★ Plantão de SRE"), "the mark stays when the title is cut: {tag}");
        assert!(font::text_width(&tag) <= TAG_MAX, "{tag}");
    }

    #[test]
    fn a_ticked_set_with_nothing_at_the_level_says_so() {
        let mut deck = grown_deck();
        deck.phrases.last_mut().unwrap().level = Some("B2".into());
        let mut f = fixture(true);
        f.lesson.set_deck(deck, &mut f.scene);
        f.lesson.set_options(|o| o.topics = vec!["plantão".into()], &mut f.scene);
        f.send(Input::Primary);
        assert!(f.lesson.is_idle());
        let toast = f.scene.hud.toast.as_ref().map(|t| t.text.clone()).unwrap_or_default();
        assert_eq!(toast, "Suas lições não têm nada no B1: suba o nível no painel.");
    }

    const TIER_DECK: &str = "language='en'\nnative='pt-BR'\ntitle='t'\n\
         [[phrase]]\nsay='Can you share your screen?'\nshort='Share your screen?'\n\
         polished='Could you please share your screen?'\naccept=['Could you share your screen?']\n\
         meaning='Pode compartilhar sua tela?'\nsituation='Na call.'\ntopic='trabalho'\nlevel='A2'";

    /// A lesson on the one tiered phrase, asking for `answer`.
    fn tier_fixture(answer: Answer) -> Fixture {
        let mut f = fixture_deck(TIER_DECK);
        f.lesson.set_options(|o| o.answer = answer, &mut f.scene);
        f
    }

    #[test]
    fn with_every_tier_shown_the_complete_one_is_asked_and_the_others_listed() {
        let mut f = tier_fixture(Answer::All);
        let (_, parts) = Fixture::speak_job(&f.send(Input::Primary));
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert_eq!(cap.say, "Can you share your screen?");
        assert_eq!(cap.alts, vec!["curta: Share your screen?", "polida: Could you please share your screen?"]);
        assert_eq!(parts.last().unwrap().text, "Can you share your screen?", "the complete one is read aloud");
    }

    #[test]
    fn a_single_tier_is_shown_read_and_replayed_alone() {
        let mut f = tier_fixture(Answer::Short);
        let (id, parts) = Fixture::speak_job(&f.send(Input::Primary));
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert_eq!(cap.say, "Share your screen?");
        assert!(cap.alts.is_empty(), "only the chosen tier");
        assert!(cap.segments.iter().any(|s| s.is_target() && s.text() == "Share your screen?"));
        assert_eq!(parts.last().unwrap().text, "Share your screen?");
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        f.send(Input::Speech(SpeechEvent::Heard { id, text: "banana split".into(), replay_seconds: 0.0 }));
        let (_, retry) = Fixture::speak_job(&f.tick(RETRY_PAUSE + 0.2));
        assert_eq!(retry[0].text, "Share your screen?");
    }

    #[test]
    fn recall_keeps_the_other_tiers_hidden_until_a_miss_reveals_them() {
        let mut f = tier_fixture(Answer::All);
        f.lesson.set_options(|o| o.practice = Practice::Recall, &mut f.scene);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        assert!(f.scene.hud.caption.as_ref().unwrap().alts.is_empty(), "no answer while recalling");
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        f.send(Input::Speech(SpeechEvent::Heard { id, text: "no idea".into(), replay_seconds: 0.0 }));
        assert_eq!(f.scene.hud.caption.as_ref().unwrap().alts.len(), 2);
    }

    /// Asks the tiered phrase, answers `heard`; returns (passed, spell, snow melted).
    fn say_tier(answer: Answer, heard: &str) -> (bool, Option<Spell>, f32) {
        let mut f = tier_fixture(answer);
        f.scene.fires.clear(); // a campfire thawing nearby is not the lesson melting
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        let before = f.scene.snow.fill();
        f.send(Input::Speech(SpeechEvent::Heard { id, text: heard.into(), replay_seconds: 0.0 }));
        f.settle();
        let passed = f.scene.hud.caption.as_ref().unwrap().status == Status::Passed;
        (passed, f.scene.last_spell(), before - f.scene.snow.fill())
    }

    #[test]
    fn any_tier_passes_whichever_one_is_asked() {
        for answer in Answer::CHOICES {
            for heard in [
                "Share your screen?",
                "Can you share your screen?",
                "Could you share your screen?",
                "Could you please share your screen?",
            ] {
                assert!(say_tier(answer, heard).0, "{answer:?}: {heard:?} must pass");
            }
            assert!(!say_tier(answer, "banana split").0);
        }
    }

    #[test]
    fn the_tier_said_picks_the_spell_and_a_fuller_answer_melts_more() {
        let (_, short, short_melt) = say_tier(Answer::Short, "Share your screen");
        let (_, complete, complete_melt) = say_tier(Answer::Short, "Can you share your screen");
        let (_, variant, _) = say_tier(Answer::Short, "Could you share your screen");
        let (_, polished, polished_melt) = say_tier(Answer::Short, "Could you please share your screen");
        assert_eq!(short, Some(Spell::Spark));
        assert_eq!(complete, Some(Spell::Fireball), "the short tier inside it ties; the higher tier wins");
        assert_eq!(variant, Some(Spell::Fireball), "an accepted variant counts as complete");
        assert_eq!(polished, Some(Spell::Blaze));
        assert!(
            0.0 < short_melt && short_melt < complete_melt && complete_melt < polished_melt,
            "{short_melt} {complete_melt} {polished_melt}"
        );
        let (passed, spell, missed) = say_tier(Answer::Polished, "banana split");
        assert!(!passed && spell.is_none());
        assert!(missed <= 1e-6, "a miss melts nothing: {missed}");
    }

    #[test]
    fn the_longest_answer_said_counts_even_with_a_recognizer_slip() {
        // The shorter tiers sit inside the polished one and score a perfect
        // window; a slip in the long answer must not hand the reward to them.
        let (passed, spell, _) = say_tier(Answer::Short, "Could you plese share your screen");
        assert!(passed);
        assert_eq!(spell, Some(Spell::Blaze), "the learner said the polished answer");
        let (_, spell, _) = say_tier(Answer::Short, "Can yu share your screen");
        assert_eq!(spell, Some(Spell::Fireball));
    }

    #[test]
    fn the_caption_says_which_answer_counted() {
        let footer = |heard: &str| {
            let mut f = tier_fixture(Answer::All);
            let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
            f.send(Input::Speech(SpeechEvent::Spoken { id }));
            f.send(Input::Speech(SpeechEvent::Heard { id, text: heard.into(), replay_seconds: 0.0 }));
            f.scene.hud.caption.as_ref().unwrap().footer.clone()
        };
        assert!(footer("Could you please share your screen").starts_with("Resposta polida!"));
        assert!(footer("Share your screen").starts_with("Resposta curta!"));
        assert!(footer("Can you share your screen").starts_with("Resposta completa!"));
        let mut f = fixture(true);
        f.answer(true);
        assert!(!f.scene.hud.caption.as_ref().unwrap().footer.starts_with("Resposta"), "no tiers, nothing to tell");
    }

    #[test]
    fn the_option_that_counted_is_the_one_lit_green() {
        let answered = |heard: &str| {
            let mut f = tier_fixture(Answer::All);
            let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
            f.send(Input::Speech(SpeechEvent::Spoken { id }));
            f.send(Input::Speech(SpeechEvent::Heard { id, text: heard.into(), replay_seconds: 0.0 }));
            let c = f.scene.hud.caption.take().unwrap();
            let asked_green = c.feedback.as_ref().is_some_and(|w| w.iter().all(|w| w.hit));
            (c.counted.map(|i| c.alts[i].clone()), asked_green)
        };
        let (counted, asked_green) = answered("perdon could you please share your screen");
        assert_eq!(counted.as_deref(), Some("polida: Could you please share your screen?"));
        assert!(!asked_green, "the asked phrase is not what counted");
        assert_eq!(answered("Share your screen").0.as_deref(), Some("curta: Share your screen?"));
        assert_eq!(answered("Can you share your screen"), (None, true), "the asked one lights itself");
    }

    #[test]
    fn after_a_right_answer_every_other_option_is_shown_even_when_one_was_asked() {
        let mut f = tier_fixture(Answer::Short);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        assert!(f.scene.hud.caption.as_ref().unwrap().alts.is_empty(), "only the asked option before answering");
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        let text: String = "Could you please share your screen".into();
        f.send(Input::Speech(SpeechEvent::Heard { id, text, replay_seconds: 0.0 }));
        let c = f.scene.hud.caption.as_ref().unwrap();
        assert_eq!(
            c.alts,
            vec!["completa: Can you share your screen?", "polida: Could you please share your screen?"],
            "the learner sees what else they could say"
        );
        assert_eq!(c.counted, Some(1), "with the one recognized lit green");
    }

    #[test]
    fn a_phrase_without_tiers_casts_the_usual_fireball() {
        let mut f = fixture(true);
        f.lesson.set_options(|o| o.answer = Answer::Polished, &mut f.scene);
        let say = f.answer(true);
        assert_eq!(f.scene.last_spell(), Some(Spell::Fireball), "{say:?} has only the complete tier");
        assert!(f.scene.hud.caption.as_ref().unwrap().alts.is_empty());
    }

    #[test]
    fn confirming_without_a_mic_counts_the_asked_tier() {
        let mut o = options(false);
        o.answer = Answer::Short;
        let mut f = fixture_with(o);
        f.lesson.set_deck(Deck::parse(TIER_DECK).unwrap(), &mut f.scene);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        f.send(Input::Primary);
        assert_eq!(f.scene.last_spell(), Some(Spell::Spark));
    }

    #[test]
    fn a_new_learner_is_asked_first_words_not_full_phrases() {
        let item = |say: &str, level: &str| {
            format!("[[phrase]]\nsay='{say}'\nmeaning='m'\nsituation='s'\ntopic='t'\nlevel='{level}'\n")
        };
        let mut src = "language='en'\nnative='pt-BR'\ntitle='t'\n".to_string();
        for (say, level) in [("Could you repeat that please?", "A1"), ("Where is the train station?", "A1")] {
            src += &item(say, level);
        }
        for w in ["Water.", "Hello.", "Coffee.", "Bye."] {
            src += &item(w, "A1");
        }
        let mut f = fixture_deck(&src);
        let mut asked = std::collections::HashSet::new();
        for _ in 0..4 {
            let say = f.answer(true);
            assert_eq!(say.split_whitespace().count(), 1, "asked {say:?} before the first words");
            asked.insert(say);
            f.finish();
        }
        assert_eq!(asked.len(), 4, "every first word gets its turn");
        // Knowing words (2 successes) opens the phrases, one per word learned.
        let later: Vec<String> = (0..8)
            .map(|_| {
                let say = f.answer(true);
                f.finish();
                say
            })
            .collect();
        assert!(later.iter().any(|s| s.split_whitespace().count() > 1), "phrases never opened: {later:?}");
    }

    /// Answers correctly until the path announces something; returns (word, toast).
    fn first_path_news(items: &[&str]) -> (String, String) {
        let mut src = "language='en'\nnative='pt-BR'\ntitle='t'\n".to_string();
        for say in items {
            src += &format!("[[phrase]]\nsay='{say}'\nmeaning='m'\nsituation='s'\ntopic='t'\nlevel='A1'\n");
        }
        let mut f = fixture_deck(&src);
        let mut news = None;
        for _ in 0..12 {
            let say = f.answer(true);
            assert!(f.scene.hud.caption.as_ref().unwrap().tag.starts_with("palavra · "), "stage in the caption");
            let toast = f.scene.hud.toast.as_ref().map(|t| t.text.clone()).unwrap_or_default();
            f.finish();
            if toast.starts_with("Aprendeu") || toast.starts_with("Nova etapa") {
                news = Some((say, toast));
                break;
            }
        }
        news.expect("a word became known within 12 answers")
    }

    #[test]
    fn the_learned_moment_comes_once_exactly_when_the_phrase_becomes_known() {
        let src = "language='en'\nnative='pt-BR'\ntitle='t'\n\
             [[phrase]]\nsay='Hello.'\nmeaning='m'\nsituation='s'\ntopic='t'\nlevel='A1'\n";
        let mut f = fixture_deck(src);
        for pass in 1..=picker::RECALL_AFTER + 3 {
            f.answer(true);
            f.finish();
            let expected = u32::from(pass >= picker::RECALL_AFTER);
            assert_eq!(f.scene.learned_count(), expected, "after pass {pass}");
        }
    }

    #[test]
    fn learning_a_word_says_so_and_names_the_word_it_opened() {
        let (say, toast) = first_path_news(&["Hello.", "Bye.", "Yes.", "No.", "Please."]);
        assert_eq!(toast, format!("Aprendeu: {say} · Nova palavra: Please."));
    }

    #[test]
    fn finishing_the_words_announces_the_expressions_stage() {
        let (_, toast) = first_path_news(&["Hello.", "Bye.", "Yes.", "No.", "Good morning."]);
        assert_eq!(toast, "Nova etapa: expressões! Agora você junta palavras. Primeira: Good morning.");
    }

    const PRE_DECK: &str = "language='en'\nnative='pt-BR'\ntitle='t'\nlanguage_name='inglês'\n\
         [[phrase]]\nsay='Thanks.'\nmeaning='Obrigado.'\nsituation='O garçom traz a água.'\ntopic='restaurante'\nlevel='PRE-A1'";

    /// A pre-A1 learner answers the only phrase with `heard`; true if it passed.
    fn beginner_answers(max_level: &str, heard: &str) -> (bool, Vec<Utterance>, String) {
        let mut o = options(true);
        o.practice = Practice::Recall; // asks from memory, unless the learner knows nothing yet
        o.max_level = max_level.into();
        let mut f = fixture_with(o);
        f.lesson.set_deck(Deck::parse(PRE_DECK).unwrap(), &mut f.scene);
        let (id, parts) = Fixture::speak_job(&f.send(Input::Primary));
        let tag = f.scene.hud.caption.as_ref().unwrap().tag.clone();
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        f.send(Input::Speech(SpeechEvent::Heard { id, text: heard.into(), replay_seconds: 0.0 }));
        (f.scene.hud.caption.as_ref().unwrap().status == Status::Passed, parts, tag)
    }

    #[test]
    fn a_pre_a1_learner_always_hears_the_answer_slower() {
        let (passed, parts, tag) = beginner_answers(PRE_A1, "Thanks!");
        assert!(tag.contains("repita"), "never from memory at pre-A1: {tag}");
        let target = parts.iter().find(|p| p.lang == "en").expect("the answer is read out");
        assert_eq!(target.speed, Speed::Slower);
        assert!(passed);

        let (passed, parts, tag) = beginner_answers("A1", "Thanks!");
        assert!(tag.contains("memória"), "{tag}");
        assert!(parts.iter().all(|p| p.lang != "en" || p.speed == Speed::Slow));
        assert!(passed);
    }

    #[test]
    fn the_lessons_own_word_gets_no_slip_at_any_level() {
        // #80: a slip on the lesson's word is another word; the hinted pass
        // rescues a right answer whisper misspelled.
        for level in [PRE_A1, "A1"] {
            let (passed, _, _) = beginner_answers(level, "tenks");
            assert!(!passed, "{level}");
        }
    }

    const SMALL_DECK: &str = "language='en'\nnative='pt-BR'\ntitle='t'\nlanguage_name='inglês'\n\
         [[phrase]]\nsay='Small.'\npolished='A small one, please.'\naccept=['Small, please']\nmeaning='Pequeno.'\n\
         situation='O atendente pergunta o tamanho do café.'\ntopic='restaurante'\nlevel='PRE-A1'";

    #[test]
    fn another_word_for_the_lessons_word_fails_and_is_marked_missing() {
        let mut o = options(true);
        o.max_level = PRE_A1.into();
        o.answer = Answer::All;
        let mut f = fixture_with(o);
        f.lesson.set_deck(Deck::parse(SMALL_DECK).unwrap(), &mut f.scene);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        // Heard in a learner's practice on 2026-11-17, and accepted then.
        f.send(Input::Speech(SpeechEvent::Heard { id, text: "Smile one, please.".into(), replay_seconds: 0.0 }));
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert_eq!(cap.status, Status::Failed);
        let small = cap.feedback.as_ref().unwrap().iter().find(|w| w.word.to_lowercase().starts_with("small"));
        assert!(small.is_some_and(|w| !w.hit), "{:?}", cap.feedback);
        assert_eq!(small.and_then(|w| w.stand_in.as_deref()), Some("smile"), "#102: the word heard in its place");
    }

    const EIGHT_DECK: &str = "language='en'\nnative='pt-BR'\ntitle='t'\nlanguage_name='inglês'\n\
         [[phrase]]\nsay='Eight.'\npolished='Eight, please.'\nmeaning='Oito.'\ntip='Sem i depois do t.'\n\
         situation='Na padaria, perguntam quantos pães você quer: oito.'\ntopic='restaurante'\nlevel='PRE-A1'";

    #[test]
    fn a_near_miss_names_the_word_heard_and_the_tip_stays_until_it_passes() {
        // #102: heard in a learner's practice on 2026-11-17, three times in a row.
        let mut o = options(true);
        o.max_level = PRE_A1.into();
        o.answer = Answer::All;
        let mut f = fixture_with(o);
        f.lesson.set_deck(Deck::parse(EIGHT_DECK).unwrap(), &mut f.scene);
        let id = listening(&mut f);
        f.send(Input::Speech(SpeechEvent::Heard { id, text: "80 please.".into(), replay_seconds: 0.0 }));
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert_eq!(cap.status, Status::Failed);
        let eight = cap.feedback.iter().flatten().find(|w| w.word.starts_with("Eight"));
        assert_eq!(eight.and_then(|w| w.stand_in.as_deref()), Some("eighty (80)"), "{:?}", cap.feedback);
        assert_eq!(cap.tip.as_deref(), Some("Sem i depois do t."));

        let (retry, _) = Fixture::speak_job(&f.tick(RETRY_PAUSE + 0.2));
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert!(cap.feedback.is_none(), "the word heard goes with the old answer");
        assert_eq!(cap.tip.as_deref(), Some("Sem i depois do t."), "the tip stays for the next try");

        f.send(Input::Speech(SpeechEvent::Spoken { id: retry }));
        f.send(Input::Speech(SpeechEvent::Heard { id: retry, text: "Eight, please.".into(), replay_seconds: 0.0 }));
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert_eq!(cap.status, Status::Passed);
        assert!(cap.tip.is_none(), "passed: nothing left to fix");
        assert!(cap.feedback.iter().flatten().all(|w| w.stand_in.is_none()));
    }

    #[test]
    fn a_miss_with_no_close_word_shows_the_tip_but_names_no_word() {
        let mut o = options(true);
        o.max_level = PRE_A1.into();
        let mut f = fixture_with(o);
        f.lesson.set_deck(Deck::parse(EIGHT_DECK).unwrap(), &mut f.scene);
        let id = listening(&mut f);
        f.send(Input::Speech(SpeechEvent::Heard { id, text: "Hey, please.".into(), replay_seconds: 0.0 }));
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert_eq!(cap.status, Status::Failed);
        assert!(cap.feedback.iter().flatten().all(|w| w.stand_in.is_none()), "{:?}", cap.feedback);
        assert!(cap.tip.is_some());
    }

    const TEA_DECK: &str = "language='en'\nnative='pt-BR'\ntitle='t'\nlanguage_name='inglês'\n\
         [[phrase]]\nsay='Tea.'\npolished='Tea for me, please.'\nmeaning='Chá.'\n\
         situation='O garçom pergunta o que você quer beber.'\ntopic='restaurante'\nlevel='PRE-A1'";

    #[test]
    fn a_long_answer_with_another_word_does_not_pass_for_the_lessons_word() {
        let answers = |heard: &str| {
            let mut o = options(true);
            o.max_level = PRE_A1.into();
            o.answer = Answer::All;
            let mut f = fixture_with(o);
            f.lesson.set_deck(Deck::parse(TEA_DECK).unwrap(), &mut f.scene);
            let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
            f.send(Input::Speech(SpeechEvent::Spoken { id }));
            f.send(Input::Speech(SpeechEvent::Heard { id, text: heard.into(), replay_seconds: 0.0 }));
            f.scene.hud.caption.as_ref().unwrap().status == Status::Passed
        };
        assert!(!answers("See for me please."), "a pre-A1 learner's history: it passed before #68");
        assert!(answers("Tea for me please."));
        assert!(answers("Tea."));
    }

    #[test]
    fn the_dropped_topic_notice_fits_the_narrowest_screen_for_every_topic() {
        for native in Native::ALL {
            for topic in Deck::languages_for(native).iter().flat_map(|l| Deck::builtin_for(l, native).unwrap().topics())
            {
                let text = topic_dropped(native, std::slice::from_ref(&topic));
                assert!(text.contains(&crate::lang::text::topic(native, &topic)), "{text}");
                assert!(crate::render::font::text_width(&text) <= 316, "{text:?} overflows a 320 px window");
                assert!(crate::render::font::supports(&text), "{text:?}");
            }
        }
    }

    #[test]
    fn a_topic_with_nothing_at_the_level_is_dropped_and_named() {
        let mut o = options(true);
        o.topics = vec!["trabalho".into()];
        o.max_level = "B2".into();
        let mut f = fixture_with(o);
        assert!(f.lesson.drop_empty_topics(&mut f.scene).is_empty(), "trabalho has B2 phrases");
        f.lesson.set_options(|o| o.max_level = PRE_A1.into(), &mut f.scene);
        let deck = format!(
            "{PRE_DECK}\n[[phrase]]\nsay='Could you repeat that?'\nmeaning='Pode repetir?'\nsituation='Na call.'\n\
             topic='trabalho'\nlevel='A2'"
        );
        f.lesson.set_deck(Deck::parse(&deck).unwrap(), &mut f.scene);
        let ticked = ["trabalho", "restaurante", "sumido"].map(String::from).to_vec();
        f.lesson.set_options(|o| o.topics = ticked, &mut f.scene);
        let offered: Vec<String> = f.lesson.topics().into_iter().map(|t| t.key).collect();
        assert_eq!(offered, ["restaurante"], "the panel offers only what exists at pre-A1");
        assert_eq!(f.lesson.drop_empty_topics(&mut f.scene), ["trabalho"], "a topic the deck lacks goes quietly");
        assert_eq!(f.lesson.options().topics, ["restaurante"], "what still has items stays ticked");
        f.lesson.set_options(|o| o.topics = vec!["trabalho".into()], &mut f.scene);
        assert_eq!(f.lesson.drop_empty_topics(&mut f.scene), ["trabalho"]);
        assert!(f.lesson.options().topics.is_empty(), "nothing left ticked = every topic");
        let (_, parts) = Fixture::speak_job(&f.send(Input::Primary));
        assert!(!parts.is_empty(), "a lesson starts instead of 'Nenhuma frase com esse tema/nível'");
    }

    #[test]
    fn challenge_reads_native_cue_in_native_voice_and_target_in_target_voice() {
        let mut f = fixture(true);
        let jobs = f.send(Input::Primary);
        let (_, parts) = Fixture::speak_job(&jobs);
        let say = f.current_say();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].lang, "pt-BR");
        assert_eq!(parts[0].speed, Speed::Normal);
        assert_eq!((parts[1].text.as_str(), parts[1].lang.as_str(), parts[1].speed), (say.as_str(), "en", Speed::Slow));
        assert_eq!(f.scene.hud.caption.as_ref().unwrap().status, Status::Speaking);
    }

    #[test]
    fn the_mage_poses_the_challenge_and_reacts_to_answers() {
        let mut f = fixture(true);
        f.send(Input::Primary);
        assert!(f.scene.mage_bubble().is_some(), "the mage asks");
        f.send(Input::Dismiss);
        f.answer(false);
        let laugh = f.scene.mage_bubble().unwrap().to_string();
        assert!(Lines::MageLaugh.get(Native::PtBr).contains(&laugh.as_str()), "{laugh}");
        f.tick(RETRY_PAUSE + 0.2);
        f.send(Input::Dismiss);
        f.answer(true);
        assert!(Lines::MageGroan.get(Native::PtBr).contains(&f.scene.mage_bubble().unwrap()));
    }

    #[test]
    fn caption_highlights_the_part_being_spoken_then_listens() {
        let mut f = fixture(true);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Part { id, index: 1 }));
        assert_eq!(f.scene.hud.caption.as_ref().unwrap().active, Some(1));
        let jobs = f.send(Input::Speech(SpeechEvent::Spoken { id }));
        assert!(matches!(jobs.as_slice(), [Job::Listen { lang, .. }] if lang == "en"));
        assert_eq!(f.scene.hud.caption.as_ref().unwrap().status, Status::Listening);
    }

    #[test]
    fn correct_answer_melts_the_screen_records_success_and_closes() {
        let mut f = fixture(true);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        let snow_before = f.scene.snow.fill();
        let say = f.current_say();
        f.send(Input::Speech(SpeechEvent::Heard { id, text: format!("hmm, é... {say}"), replay_seconds: 0.0 }));
        assert_eq!(f.scene.hud.caption.as_ref().unwrap().status, Status::Passed);
        f.settle();
        assert!(f.scene.snow.fill() < snow_before);
        assert!(f.scene.snow.fill() > 0.0, "one answer never clears the screen");
        let s = f.lesson.history.day_summary("en", Local::now().date_naive()).unwrap();
        assert_eq!((s[0].say.as_str(), s[0].successes), (say.as_str(), 1));
        f.finish();
        assert!(f.lesson.is_idle());
        assert!(f.scene.hud.caption.is_none());
    }

    #[test]
    fn an_accepted_variant_counts_and_lights_every_word_green() {
        let mut o = options(true);
        o.topics = vec!["trabalho".into()];
        let mut f = fixture_with(o);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        assert_eq!(f.current_say(), "Could you repeat that?");
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        f.send(Input::Speech(SpeechEvent::Heard { id, text: "Can you repeat that?".into(), replay_seconds: 0.0 }));
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert_eq!(cap.status, Status::Passed);
        assert!(cap.feedback.as_ref().unwrap().iter().all(|w| w.hit));
    }

    #[test]
    fn wrong_answer_shows_feedback_and_replays_only_the_target() {
        let mut f = fixture(true);
        f.scene.fires.clear(); // a campfire thawing nearby is not the lesson melting
        f.scene.warrior.warm_burst(); // nor one he was about to light
        let snow_before = f.scene.snow.fill();
        f.answer(false);
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert_eq!(cap.status, Status::Failed);
        assert!(cap.feedback.as_ref().unwrap().iter().all(|w| !w.hit));
        assert_eq!(cap.heard.as_deref(), Some("banana split"));
        assert!(f.scene.snow.fill() >= snow_before - 1e-6, "no melting on a miss");
        let jobs = f.tick(RETRY_PAUSE + 0.2);
        let (_, parts) = Fixture::speak_job(&jobs);
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].text, f.current_say());
    }

    #[test]
    fn recall_mode_hides_the_answer_and_reveals_it_after_a_miss() {
        let mut o = options(true);
        o.practice = Practice::Recall;
        let mut f = fixture_with(o);
        let (id, parts) = Fixture::speak_job(&f.send(Input::Primary));
        let say = f.current_say();
        assert!(parts.iter().all(|p| p.lang == "pt-BR"), "recall reads only Portuguese");
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert!(cap.segments.iter().all(|s| !s.is_target()));
        assert!(!cap.segments.iter().any(|s| s.text().contains(&say)), "answer must stay hidden");
        assert!(cap.tag.contains("memória"));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        f.send(Input::Speech(SpeechEvent::Heard { id, text: "no idea".into(), replay_seconds: 0.0 }));
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert!(cap.segments.iter().any(|s| s.is_target() && s.text() == say), "revealed after the miss");
        let (_, retry) = Fixture::speak_job(&f.tick(RETRY_PAUSE + 0.2));
        assert_eq!(retry[0].text, say);
    }

    #[test]
    fn recall_on_first_try_melts_more_than_repeat() {
        let run = |practice: Practice| {
            let mut o = options(true);
            o.practice = practice;
            let mut f = fixture_with(o);
            let before = f.scene.snow.fill();
            f.answer(true);
            before - f.scene.snow.fill()
        };
        assert!(run(Practice::Recall) > run(Practice::Repeat));
    }

    #[test]
    fn topic_and_level_filters_limit_what_is_asked() {
        let mut o = options(true);
        o.max_level = "A1".into();
        let mut f = fixture_with(o);
        for _ in 0..4 {
            f.send(Input::Primary);
            assert_eq!(f.current_say(), "I'm hungry");
            f.send(Input::Dismiss);
        }
        let mut o = options(true);
        o.topics = vec!["nada".into()];
        let mut f = fixture_with(o);
        assert!(f.send(Input::Primary).is_empty());
        assert!(f.scene.hud.toast.as_ref().unwrap().text.contains("menu"));
    }

    /// Answers one challenge and returns how many replay jobs it asked for.
    fn replays(f: &mut Fixture, correct: bool) -> usize {
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        let text = if correct { f.current_say() } else { "banana split".into() };
        let jobs = f.send(Input::Speech(SpeechEvent::Heard { id, text, replay_seconds: 0.0 }));
        f.settle();
        f.finish();
        jobs.iter().filter(|j| matches!(j, Job::ReplayAnswer { id: replayed } if *replayed == id)).count()
    }

    #[test]
    fn only_a_right_answer_is_replayed_and_only_when_asked() {
        let mut on = fixture_with(Options { replay_voice: true, ..options(true) });
        assert_eq!(replays(&mut on, true), 1, "a right answer plays back");
        assert_eq!(replays(&mut on, false), 0, "a miss never does");
        let mut off = fixture(true);
        assert_eq!(replays(&mut off, true), 0, "off by default");
    }

    #[test]
    fn turning_replay_on_mid_session_replays_the_next_right_answer() {
        // The panel's switch (#273) reaches a running lesson, no restart.
        let mut f = fixture(true);
        assert_eq!(replays(&mut f, true), 0, "off at start");
        f.lesson.set_options(|o| o.replay_voice = true, &mut f.scene);
        assert_eq!(replays(&mut f, true), 1, "on from the next right answer");
        f.lesson.set_options(|o| o.replay_voice = false, &mut f.scene);
        assert_eq!(replays(&mut f, true), 0, "and off again");
    }

    /// Starts a challenge and answers it right, its replay lasting `replay_seconds`.
    fn answer_replayed(f: &mut Fixture, replay_seconds: f32) {
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        let text = f.current_say();
        f.send(Input::Speech(SpeechEvent::Heard { id, text, replay_seconds }));
    }

    fn showing_result(f: &Fixture) -> bool {
        matches!(f.lesson.state, State::Challenge { stage: Stage::Result { .. }, .. })
    }

    #[test]
    fn a_replayed_answer_keeps_the_result_open_until_the_spell_lands() {
        let mut on = fixture_with(Options { replay_voice: true, ..options(true) });
        answer_replayed(&mut on, 3.0);
        on.tick(RESULT_SECONDS + 0.2);
        assert!(showing_result(&on), "still open: the spell lands only after the 3 s replay");
        on.tick(3.0 + REPLAY_TAIL + IMPACT_SETTLE - RESULT_SECONDS);
        assert!(matches!(on.lesson.state, State::Idle), "closes a second after the spell lands");

        let mut short = fixture_with(Options { replay_voice: true, ..options(true) });
        answer_replayed(&mut short, 0.6);
        short.tick(RESULT_SECONDS - 0.2);
        assert!(showing_result(&short), "a short replay never shortens the result");
        short.tick(0.4);
        assert!(matches!(short.lesson.state, State::Idle));

        let mut off = fixture(true);
        answer_replayed(&mut off, 3.0);
        off.tick(RESULT_SECONDS + 0.2);
        assert!(matches!(off.lesson.state, State::Idle), "without replay_voice nothing waits");
    }

    /// Answers the tiered phrase with `said`, the spell taking `form` and the
    /// answer played back for `replay` s (0.0: not at all). The scene and the
    /// lesson run as in the app; returns when each strike was heard and when
    /// the result closed.
    fn strikes_and_close(said: &str, form: Form, replay: f32) -> (Vec<f32>, f32) {
        let mut f = tier_fixture(Answer::All);
        f.lesson.set_options(|o| o.replay_voice = replay > 0.0, &mut f.scene);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        f.scene.form_next(form);
        f.send(Input::Speech(SpeechEvent::Heard { id, text: said.into(), replay_seconds: replay }));
        let (dt, mut t, mut heard) = (1.0 / 60.0, 0.0, Vec::new());
        while showing_result(&f) {
            f.scene.step(dt);
            t += dt;
            let strikes = f.scene.take_sounds().into_iter();
            heard.extend(strikes.filter(|s| matches!(s, Sound::RockHit | Sound::Impact(_))).map(|_| t));
            f.send(Input::Tick { dt, now: morning() });
            assert!(t < 10.0, "{said:?} {form:?}: the result never closed");
        }
        (heard, t)
    }

    /// What to say for each strength, and how many rocks it rains.
    const RAINS: [(&str, usize); 3] =
        [("Share your screen?", 3), ("Can you share your screen?", 4), ("Could you please share your screen?", 6)];

    #[test]
    fn the_result_stays_a_second_after_the_last_rock_of_a_meteor_rain() {
        for (said, rocks) in RAINS {
            for replay in [0.0, 0.6, 1.5, 3.0] {
                let (heard, closed) = strikes_and_close(said, Form::MeteorRain, replay);
                assert_eq!(heard.len(), rocks, "{said:?}, {replay} s replayed: every rock before it closes");
                let last = heard[rocks - 1];
                assert!(closed >= last + IMPACT_SETTLE - 1e-3, "{said:?}, {replay} s: {closed}, last rock at {last}");
                // No longer than that or the usual 3.5 s, whichever is later.
                let want = RESULT_SECONDS.max(last + IMPACT_SETTLE);
                assert!((closed - want).abs() < 0.05, "{said:?}, {replay} s: closed at {closed} for {want}");
            }
        }
    }

    #[test]
    fn a_fireball_s_result_closes_when_it_always_did() {
        for (said, _) in RAINS {
            let (heard, closed) = strikes_and_close(said, Form::Fireball, 0.0);
            assert_eq!(heard.len(), 1);
            assert!((closed - RESULT_SECONDS).abs() < 0.05, "{said:?}: {closed}");
            let (_, closed) = strikes_and_close(said, Form::Fireball, 3.0);
            assert!((closed - 3.0 - REPLAY_TAIL - IMPACT_SETTLE).abs() < 0.05, "{said:?}: {closed}");
        }
    }

    #[test]
    fn no_rock_strikes_while_the_answer_plays_back() {
        for (said, _) in RAINS {
            let (heard, _) = strikes_and_close(said, Form::MeteorRain, 3.0);
            assert!(heard[0] >= 3.0, "{said:?}: a rock at {} s, during the 3 s replay", heard[0]);
        }
    }

    #[test]
    fn skipping_while_the_spell_waits_for_the_replay_still_lands_it() {
        let mut f = fixture_with(Options { replay_voice: true, ..options(true) });
        answer_replayed(&mut f, 3.0);
        f.tick(DEBOUNCE + 0.1);
        let jobs = f.send(Input::Primary);
        assert!(jobs.iter().any(|j| matches!(j, Job::Speak { .. })), "skipped to the next phrase");
        let mut heard = Vec::new();
        // Arriving (0.6 s), wind-up and flight: well before the 3.25 s it was held for.
        for _ in 0..(2.2 * 30.0) as i32 {
            f.scene.step(1.0 / 30.0);
            heard.extend(f.scene.take_sounds());
        }
        // A slide may start meanwhile, heard in a lesson too: only the spell matters here.
        heard.retain(|s| matches!(s, Sound::Impact(_)));
        assert_eq!(heard, vec![Sound::Impact(Spell::Fireball)], "the held spell landed at once, not after 3 s");
    }

    #[test]
    fn the_lesson_only_asks_for_the_replay_and_never_touches_a_device() {
        let source = include_str!("lesson.rs");
        for device in [["cp", "al"], ["audio", "::"], ["mic", "::"], ["play_", "samples"]] {
            assert!(!source.contains(&device.concat()), "lesson.rs uses {}", device.concat());
        }
    }

    #[test]
    fn the_pips_count_toward_the_next_reward_and_show_the_comet_before_6_and_12() {
        let expect = [
            (0, 3, Reward::Sun),
            (1, 2, Reward::Sun),
            (2, 1, Reward::Sun),
            (3, 3, Reward::Comet),
            (5, 1, Reward::Comet),
            (6, 3, Reward::Sun),
            (8, 1, Reward::Sun),
            (9, 3, Reward::Comet),
            (11, 1, Reward::Comet),
            (12, 3, Reward::Sun),
        ];
        for (combo, left, reward) in expect {
            assert_eq!(next_reward(combo), (left, reward), "combo {combo}");
        }
        let mut f = fixture(true);
        for _ in 0..2 {
            f.answer(true);
            f.finish();
        }
        let st = f.scene.hud.stats.as_ref().unwrap();
        assert_eq!((st.combo, st.to_reward, st.reward), (2, 1, Reward::Sun), "the corner follows the lesson");
    }

    #[test]
    fn the_frost_mages_groan_grows_with_the_streak() {
        assert_eq!(groan_for(1), Lines::MageGroan);
        assert_eq!(groan_for(2), Lines::MageGroanWorried);
        assert_eq!(groan_for(4), Lines::MageGroanWorried);
        assert_eq!(groan_for(5), Lines::MageGroanDesperate);
        assert_eq!(groan_for(9), Lines::MageGroanDesperate);
        let mut f = fixture(true);
        let mut heard = Vec::new();
        for _ in 0..5 {
            f.answer(true);
            heard.push(f.scene.mage_bubble().unwrap_or_default().to_string());
            f.finish();
        }
        let n = Native::PtBr;
        assert!(Lines::MageGroan.get(n).contains(&heard[0].as_str()), "1: {}", heard[0]);
        assert!(Lines::MageGroanWorried.get(n).contains(&heard[1].as_str()), "2: {}", heard[1]);
        assert!(Lines::MageGroanDesperate.get(n).contains(&heard[4].as_str()), "5: {}", heard[4]);
    }

    #[test]
    fn six_in_a_row_call_the_comet_and_three_and_nine_the_sun() {
        let mut f = fixture(true);
        let mut called = Vec::new();
        for _ in 0..9 {
            f.answer(true);
            f.finish();
            called.push((f.scene.sun_active(), f.scene.comet_active()));
            for _ in 0..15 * 30 {
                f.scene.step(1.0 / 30.0); // the sun sets and the comet's rocks fade before the next answer
            }
        }
        assert_eq!(called[2], (true, false), "3: the sun");
        assert_eq!(called[5], (false, true), "6: the comet, not the sun");
        assert_eq!(called[8], (true, false), "9: the sun again");
        assert!(called.iter().enumerate().all(|(i, c)| [2, 5, 8].contains(&i) || *c == (false, false)));
    }

    #[test]
    fn a_streak_of_correct_answers_calls_the_sun_and_a_miss_streak_breaks_it() {
        let mut f = fixture(true);
        for _ in 0..SUN_COMBO {
            f.answer(true);
            f.finish();
        }
        assert_eq!(f.lesson.combo(), SUN_COMBO);
        assert!(f.scene.sun_active());
        let (mut id, _) = Fixture::speak_job(&f.send(Input::Primary));
        for attempt in 1..=MAX_TRIES {
            f.send(Input::Speech(SpeechEvent::Spoken { id }));
            f.send(Input::Speech(SpeechEvent::Heard { id, text: "banana split".into(), replay_seconds: 0.0 }));
            if attempt < MAX_TRIES {
                id = Fixture::speak_job(&f.tick(RETRY_PAUSE + 0.2)).0;
            }
        }
        assert_eq!(f.lesson.combo(), 0);
    }

    #[test]
    fn daily_goal_progress_is_shown_and_celebrated_once() {
        let mut f = fixture(true);
        f.lesson.attach(&mut f.scene);
        let st = f.scene.hud.stats.as_ref().unwrap();
        assert_eq!((st.done, st.goal), (0, 2));
        f.answer(true);
        f.finish();
        assert_eq!(f.scene.hud.stats.as_ref().unwrap().done, 1);
        f.answer(true);
        assert!(f.scene.hud.toast.as_ref().unwrap().text.contains("META"));
        f.finish();
        f.scene.hud.toast = None;
        f.answer(true);
        let toast = f.scene.hud.toast.as_ref().map(|t| t.text.clone()).unwrap_or_default();
        assert!(!toast.contains("META"), "celebrated only once");
    }

    #[test]
    fn repeating_a_phrase_today_does_not_count_twice_for_the_goal() {
        let mut o = options(true);
        o.max_level = "A1".into(); // only one phrase available
        let mut f = fixture_with(o);
        f.answer(true);
        f.finish();
        f.answer(true);
        assert_eq!(f.lesson.done_today(), 1);
    }

    /// Starts a challenge and lets the cue end: the mic is open. Returns its job id.
    fn listening(f: &mut Fixture) -> u64 {
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        id
    }

    fn listens(jobs: &[Job], id: u64) -> bool {
        jobs.iter().any(|j| matches!(j, Job::Listen { id: l, .. } if *l == id))
    }

    fn no_attempts(f: &Fixture) -> bool {
        f.lesson.history.day_summary("en", Local::now().date_naive()).unwrap().is_empty()
    }

    #[test]
    fn a_first_silence_listens_again_at_once_without_counting_an_attempt() {
        let mut f = fixture(true);
        let id = listening(&mut f);
        let jobs = f.send(Input::Speech(SpeechEvent::NoSpeech { id }));
        assert!(listens(&jobs, id), "the mic opens again on its own: {jobs:?}");
        assert_eq!(f.scene.hud.caption.as_ref().unwrap().status, Status::Listening);
        assert_eq!(f.scene.mage_bubble(), Some("Hã? Fala de novo!"));
        assert!(no_attempts(&f), "silence is not an attempt");
    }

    #[test]
    fn whispers_invented_words_count_as_silence_too() {
        let mut f = fixture(true);
        let id = listening(&mut f);
        let text: String = "Thank you for watching!".into();
        let jobs = f.send(Input::Speech(SpeechEvent::Heard { id, text, replay_seconds: 0.0 }));
        assert!(listens(&jobs, id), "{jobs:?}");
        assert!(no_attempts(&f));
    }

    #[test]
    fn a_second_silence_says_so_and_counts_down_to_closing() {
        let mut f = fixture(true);
        let id = listening(&mut f);
        f.send(Input::Speech(SpeechEvent::NoSpeech { id }));
        let jobs = f.send(Input::Speech(SpeechEvent::NoSpeech { id }));
        assert!(!listens(&jobs, id), "no third listen on its own");
        let footer = |f: &Fixture| f.scene.hud.caption.as_ref().unwrap().footer.clone();
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert_eq!(cap.status, Status::Silent, "not the wrong-answer header");
        assert_eq!(cap.heard.as_deref(), Some("(silêncio)"));
        assert_eq!(footer(&f), "Ctrl+Alt+M ou clique no orbe para tentar de novo · fecha em 25 s · Ctrl+Alt+H: ajuda");
        assert!(f.tick(10.5).is_empty(), "no automatic retry");
        assert!(footer(&f).contains("fecha em 15 s"), "{}", footer(&f));
        f.tick(WAIT_USER - 10.5 + 0.5);
        assert!(f.lesson.is_idle(), "closes when the count reaches 0: someone who walked away was asked twice");
        assert!(no_attempts(&f));
    }

    #[test]
    fn after_two_silences_the_learner_asks_again_and_gets_a_fresh_second_chance() {
        let mut f = fixture(true);
        let id = listening(&mut f);
        f.send(Input::Speech(SpeechEvent::NoSpeech { id }));
        f.send(Input::Speech(SpeechEvent::NoSpeech { id }));
        f.tick(1.0);
        let (id, parts) = Fixture::speak_job(&f.send(Input::Primary));
        assert_eq!(parts[0].text, f.current_say(), "retries when asked");
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        assert!(listens(&f.send(Input::Speech(SpeechEvent::NoSpeech { id })), id), "its own extra listen");
    }

    #[test]
    fn where_the_hotkey_does_not_reach_the_app_the_silence_hint_names_only_the_orb() {
        let mut f = fixture_with(Options { hotkey_works: false, assist_hotkey: None, ..options(true) });
        let id = listening(&mut f);
        f.send(Input::Speech(SpeechEvent::NoSpeech { id }));
        f.send(Input::Speech(SpeechEvent::NoSpeech { id }));
        let footer = &f.scene.hud.caption.as_ref().unwrap().footer;
        assert_eq!(footer, "Clique no orbe para tentar de novo · fecha em 25 s");
    }

    #[test]
    fn listening_gets_a_plan_sized_to_the_phrase_and_the_mode() {
        let mut o = options(true);
        o.practice = Practice::Recall;
        let mut f = fixture_with(o);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        let jobs = f.send(Input::Speech(SpeechEvent::Spoken { id }));
        let Some(Job::Listen { plan, .. }) = jobs.first() else { panic!("{jobs:?}") };
        assert_eq!(plan.think, 7.0 + 4.0, "recall gets extra thinking time");
        let words = f.current_say().split_whitespace().count() as f32;
        assert!((plan.expected - (0.45 * words + 0.6)).abs() < 1e-4);
    }

    #[test]
    fn the_caption_shows_a_live_meter_and_a_thinking_countdown() {
        let mut f = fixture(true);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        f.tick(2.0);
        let m = f.scene.hud.caption.as_ref().unwrap().listen.as_ref().unwrap();
        assert!((m.think_left - 5.0).abs() < 0.15, "counting down: {}", m.think_left);
        f.send(Input::Speech(SpeechEvent::Level { id, level: 0.2, speaking: true }));
        f.tick(2.0);
        let m = f.scene.hud.caption.as_ref().unwrap().listen.as_ref().unwrap();
        assert!(m.speaking && m.level > 0.1);
        assert!((m.think_left - 5.0).abs() < 0.15, "countdown stops once you talk");
    }

    #[test]
    fn the_fire_mage_charges_only_once_the_learner_speaks() {
        // #112: an open mic in silence charges nothing; the voice does.
        let mut f = fixture(true);
        let id = listening(&mut f);
        let run = |f: &mut Fixture, seconds: f32| {
            for _ in 0..(seconds * 30.0) as i32 {
                f.scene.step(1.0 / 30.0);
            }
        };
        run(&mut f, 2.0);
        assert_eq!(f.scene.pyro.charge, 0.0, "silent so far");
        f.send(Input::Speech(SpeechEvent::Level { id, level: 0.12, speaking: true }));
        run(&mut f, 1.0);
        assert!(f.scene.pyro.charge > 0.3, "{}", f.scene.pyro.charge);
    }

    #[test]
    fn pressing_the_hotkey_while_talking_means_done() {
        let mut f = fixture(true);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        assert_eq!(f.send(Input::Primary), vec![Job::StopListening]);
    }

    #[test]
    fn a_whisper_hallucination_is_treated_as_silence_not_a_miss() {
        let mut f = fixture(true);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        for _ in 0..2 {
            // The first one gets the extra listen, like any silence (#98).
            let text: String = "Thank you for watching!".into();
            f.send(Input::Speech(SpeechEvent::Heard { id, text, replay_seconds: 0.0 }));
        }
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert_eq!((cap.status, cap.heard.as_deref()), (Status::Silent, Some("(silêncio)")));
        assert!(f.lesson.history.day_summary("en", Local::now().date_naive()).unwrap().is_empty());
    }

    /// #324: whisper invents "Thank you" from noise; it must not pass an item
    /// that happens to accept it, nor melt anything or climb a box.
    #[test]
    fn a_hallucination_never_passes_even_where_it_is_an_accepted_answer() {
        let mut f = fixture_deck(
            "language='en'\nnative='pt-BR'\ntitle='t'\n\
             [[phrase]]\nsay='Thanks.'\naccept=['Thank you']\nmeaning='Obrigado.'\nsituation='O garçom traz o café.'\n\
             topic='comida'\nlevel='PRE-A1'",
        );
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        let jobs = f.send(Input::Speech(SpeechEvent::Heard { id, text: "Thank you.".into(), replay_seconds: 0.0 }));
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert_ne!(cap.status, Status::Passed, "an invented transcript is no answer");
        assert!(jobs.iter().any(|j| matches!(j, Job::Listen { .. })), "the mic reopens, as after silence: {jobs:?}");
        assert!(f.lesson.history.day_summary("en", Local::now().date_naive()).unwrap().is_empty(), "nothing recorded");
    }

    #[test]
    fn a_held_hotkey_does_not_skip_through_phrases() {
        let mut f = fixture(true);
        f.answer(true);
        let passed = f.current_say();
        for _ in 0..5 {
            f.send(Input::Primary); // auto-repeat burst
        }
        assert_eq!(f.current_say(), passed, "still showing the result");
        f.tick(DEBOUNCE + 0.1);
        f.send(Input::Primary);
        assert_ne!(f.current_say(), passed, "a deliberate press moves on");
    }

    #[test]
    fn pause_cancels_the_lesson_and_blocks_new_ones_until_resumed() {
        let mut f = fixture(true);
        f.send(Input::Primary);
        f.lesson.set_paused(true, &mut f.scene);
        assert!(f.lesson.is_idle() && f.scene.hud.caption.is_none());
        assert!(f.send(Input::Primary).is_empty());
        assert!(f.scene.hud.toast.as_ref().unwrap().text.contains("pausa"));
        f.scene.hud.toast = None;
        f.tick(120.0);
        assert!(f.scene.hud.toast.is_none(), "no nudges while paused");
        f.lesson.set_paused(false, &mut f.scene);
        assert!(!f.send(Input::Primary).is_empty());
    }

    #[test]
    fn gives_up_after_max_tries_and_records_each_attempt() {
        let mut f = fixture(true);
        let (mut id, _) = Fixture::speak_job(&f.send(Input::Primary));
        for attempt in 1..=MAX_TRIES {
            f.send(Input::Speech(SpeechEvent::Spoken { id }));
            f.send(Input::Speech(SpeechEvent::Heard { id, text: "banana split".into(), replay_seconds: 0.0 }));
            if attempt < MAX_TRIES {
                id = Fixture::speak_job(&f.tick(RETRY_PAUSE + 0.2)).0;
            }
        }
        let say = f.current_say();
        f.finish();
        assert!(f.lesson.is_idle());
        let s = f.lesson.history.day_summary("en", Local::now().date_naive()).unwrap();
        let row = s.iter().find(|r| r.say == say).unwrap();
        assert_eq!((row.attempts, row.successes), (MAX_TRIES, 0));
    }

    #[test]
    fn without_a_recognizer_the_hotkey_confirms_the_phrase() {
        let mut f = fixture(false);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        let jobs = f.send(Input::Speech(SpeechEvent::Spoken { id }));
        assert!(jobs.is_empty(), "must not try to listen");
        assert_eq!(f.scene.hud.caption.as_ref().unwrap().status, Status::Confirm);
        f.send(Input::Primary);
        assert_eq!(f.scene.hud.caption.as_ref().unwrap().status, Status::Passed);
    }

    #[test]
    fn a_refused_key_or_a_reached_limit_is_said_in_the_learners_words_and_the_lesson_goes_on() {
        use crate::speech::remote::Refusal;
        for (refusal, said) in [(Refusal::KeyRefused, T::SttKeyRefused), (Refusal::Limited, T::SttLimited)] {
            let mut f = fixture(true);
            let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
            f.send(Input::Speech(SpeechEvent::Spoken { id }));
            f.send(Input::Speech(SpeechEvent::Refused { id, refusal }));
            assert_eq!(f.scene.hud.caption.as_ref().unwrap().status, Status::Confirm, "{refusal:?}");
            assert_eq!(f.scene.hud.toast.as_ref().unwrap().text, said.get(Native::PtBr));
            f.send(Input::Primary);
            assert_eq!(f.scene.hud.caption.as_ref().unwrap().status, Status::Passed, "confirmed by hand");
        }
    }

    #[test]
    fn mic_failure_falls_back_to_confirm_instead_of_getting_stuck() {
        let mut f = fixture(true);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        f.send(Input::Speech(SpeechEvent::Failed { id, error: "no microphone found".into() }));
        assert_eq!(f.scene.hud.caption.as_ref().unwrap().status, Status::Confirm);
        assert!(f.scene.hud.toast.as_ref().unwrap().text.contains("no microphone"));
    }

    #[test]
    fn events_from_a_cancelled_challenge_are_ignored() {
        let mut f = fixture(true);
        let (old, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Dismiss);
        let (new, _) = Fixture::speak_job(&f.send(Input::Primary));
        assert_ne!(old, new);
        let jobs = f.send(Input::Speech(SpeechEvent::Spoken { id: old }));
        assert!(jobs.is_empty());
        assert_eq!(f.scene.hud.caption.as_ref().unwrap().status, Status::Speaking);
    }

    #[test]
    fn consecutive_challenges_do_not_repeat_the_same_phrase() {
        let mut f = fixture(true);
        f.send(Input::Primary);
        let first = f.current_say();
        f.send(Input::Dismiss);
        f.send(Input::Primary);
        assert_ne!(f.current_say(), first);
    }

    #[test]
    fn switching_language_live_cancels_and_uses_the_new_deck() {
        let mut f = fixture(true);
        f.send(Input::Primary);
        let mut es = Deck::builtin("es").unwrap();
        es.phrases.truncate(3);
        f.lesson.set_deck(es, &mut f.scene);
        assert!(f.scene.hud.caption.is_none(), "old challenge closed");
        let (_, parts) = Fixture::speak_job(&f.send(Input::Primary));
        assert!(parts.iter().any(|p| p.lang == "es"));
        assert!(f.scene.hud.stats.as_ref().unwrap().label.starts_with("ES"));
    }

    #[test]
    fn after_switching_to_spanish_the_listener_and_the_check_use_spanish() {
        let mut f = fixture_deck(
            "language='es'\nnative='pt-BR'\ntitle='t'\nlanguage_name='espanhol'\n\
             [[phrase]]\nsay='Pollo.'\nmeaning='Frango.'\nsituation='O garçom pergunta o prato.'\ntopic='restaurante'\nlevel='A1'",
        );
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        let jobs = f.send(Input::Speech(SpeechEvent::Spoken { id }));
        assert!(matches!(jobs.as_slice(), [Job::Listen { lang, .. }] if lang == "es"), "{jobs:?}");
        f.send(Input::Speech(SpeechEvent::Heard { id, text: "¡Poyo!".into(), replay_seconds: 0.0 }));
        assert_eq!(f.scene.hud.caption.as_ref().unwrap().status, Status::Passed, "said right, spelled by sound");
    }

    #[test]
    fn the_listener_gets_the_answers_and_the_deck_vocabulary_as_a_hint() {
        let mut f = fixture_deck(
            "language='es'\nnative='pt-BR'\ntitle='t'\nlanguage_name='espanhol'\n\
             [[phrase]]\nsay='¡Pare!'\nmeaning='Pare!'\nsituation='O táxi passou do destino.'\ntopic='viagem'\nlevel='A1'\n\
             [[phrase]]\nsay='Leche.'\nmeaning='Leite.'\nsituation='No café.'\ntopic='comida'\nlevel='A1'",
        );
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        let jobs = f.send(Input::Speech(SpeechEvent::Spoken { id }));
        let [Job::Listen { expect: Some(e), .. }] = jobs.as_slice() else { panic!("{jobs:?}") };
        let target = &f.scene.hud.caption.as_ref().unwrap().say;
        assert_eq!(&e.answers, &vec![target.clone()]);
        assert_eq!(e.lang, "es");
        assert!(e.hint.ends_with(target.as_str()), "target last, where whisper weighs it most: {:?}", e.hint);
        assert!(e.hint.contains("Leche.") || e.hint.contains("¡Pare!"), "neighbours give context: {:?}", e.hint);
        assert!(e.hint.matches(target.as_str()).count() == 1, "{:?}", e.hint);
    }

    /// #340: the learner introduces themselves by name.
    const NAME_DECK: &str = "language='en'\nnative='pt-BR'\ntitle='t'\n\
         [[phrase]]\nsay=\"I'm {name}.\"\npolished='My name is {name}.'\nmeaning='Sou {name}.'\n\
         situation='Na entrevista.'\ntopic='entrevista'\nlevel='PRE-A1'";

    fn name_fixture() -> Fixture {
        let mut f = fixture(true);
        f.lesson.set_deck(Deck::parse(NAME_DECK).unwrap().with_learner_name("Diego"), &mut f.scene);
        f
    }

    #[test]
    fn a_misheard_name_does_not_fail_the_introduction() {
        for (heard, passes) in
            [("I'm Diego.", true), ("I'm Dio.", true), ("I am the ego.", true), ("Diego.", false), ("Hello.", false)]
        {
            let mut f = name_fixture();
            let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
            assert_eq!(f.current_say(), "I'm Diego.");
            f.send(Input::Speech(SpeechEvent::Spoken { id }));
            f.send(Input::Speech(SpeechEvent::Heard { id, text: heard.into(), replay_seconds: 0.0 }));
            let cap = f.scene.hud.caption.as_ref().unwrap();
            assert_eq!(cap.status == Status::Passed, passes, "{heard:?}: {:?}", cap.status);
            if passes {
                continue;
            }
            let name = cap.feedback.as_ref().unwrap().iter().find(|w| w.word == "Diego.");
            assert!(name.is_some_and(|w| w.hit), "the name is never marked wrong: {:?}", cap.feedback);
        }
    }

    #[test]
    fn the_listener_is_hinted_the_name_but_never_scores_it() {
        let mut f = name_fixture();
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        let jobs = f.send(Input::Speech(SpeechEvent::Spoken { id }));
        let [Job::Listen { expect: Some(e), .. }] = jobs.as_slice() else { panic!("{jobs:?}") };
        assert!(e.hint.contains("Diego"), "whisper is told the name: {:?}", e.hint);
        assert!(e.accepts("My name is Dio."), "the second pass does not fail on the name either");
        assert!(!e.accepts("Diego."), "the name alone is not an introduction");
    }

    #[test]
    fn summary_lists_todays_phrases_and_reads_them_back() {
        let mut f = fixture(true);
        let say = f.answer(true);
        let jobs = f.send(Input::Summary);
        let (sid, parts) = Fixture::speak_job(&jobs);
        assert_eq!(parts[0].lang, "pt-BR");
        assert!(parts[0].text.contains("uma frase"));
        assert_eq!(parts[1].text, say);
        let panel = f.scene.hud.summary.as_ref().unwrap();
        assert_eq!(panel.lines.len(), 1);
        assert!(panel.lines[0].ok);
        f.send(Input::Speech(SpeechEvent::Part { id: sid, index: 1 }));
        assert_eq!(f.scene.hud.summary.as_ref().unwrap().active, Some(0));
        f.send(Input::Speech(SpeechEvent::Spoken { id: sid }));
        f.tick(SUMMARY_LINGER + 0.2);
        assert!(f.scene.hud.summary.is_none());
    }

    #[test]
    fn leaving_the_summary_any_way_stops_the_reading() {
        let stops = |jobs: &[Job]| jobs.iter().any(|j| matches!(j, Job::StopSpeaking));
        let reading = || {
            let mut f = fixture(true);
            f.answer(true);
            f.send(Input::Summary);
            assert!(f.scene.hud.summary.is_some());
            f
        };
        let mut f = reading();
        assert!(stops(&f.send(Input::Dismiss)), "Esc");
        assert!(f.scene.hud.summary.is_none());
        let mut f = reading();
        let jobs = f.send(Input::Summary);
        assert!(stops(&jobs), "the summary hotkey again closes it");
        assert!(f.scene.hud.summary.is_none());
        let mut f = reading();
        f.tick(1.0); // past the held-hotkey debounce
        let jobs = f.send(Input::Primary);
        assert!(stops(&jobs) && jobs.iter().any(|j| matches!(j, Job::Speak { .. })), "skip to a challenge");
        let mut f = reading();
        assert!(stops(&f.lesson.set_paused(true, &mut f.scene)), "pausing");
        let mut f = fixture(true);
        assert!(!stops(&f.lesson.set_paused(true, &mut f.scene)), "nothing to stop outside the summary");
    }

    #[test]
    fn auto_summary_fires_once_per_day_after_the_configured_time() {
        let mut f = fixture(true);
        let evening = Local.with_ymd_and_hms(2026, 9, 27, 21, 5, 0).unwrap();
        let before = Local.with_ymd_and_hms(2026, 9, 27, 20, 55, 0).unwrap();
        assert!(f.send(Input::Tick { dt: 0.1, now: before }).is_empty());
        assert!(!f.send(Input::Tick { dt: 0.1, now: evening }).is_empty());
        f.send(Input::Dismiss);
        assert!(f.send(Input::Tick { dt: 0.1, now: evening }).is_empty(), "only once per day");
    }

    #[test]
    fn idle_learner_gets_taunted_by_the_mage_and_nudged() {
        let mut f = fixture(true);
        f.scene.warrior.warm_burst();
        f.tick(61.0);
        assert!(f.scene.hud.toast.is_some());
        assert!(f.scene.mage_bubble().is_some());
    }

    /// The fixture on a fresh screen whose pile is `level` of the way to the ice line.
    fn piled(level: f32) -> Fixture {
        let mut f = fixture(true);
        f.scene = Scene::new(240, 135, 1, Commitment::Relentless.pace(), true);
        f.scene.snow.dust(135.0 * crate::scene::ICE_LINE * level);
        f
    }

    #[test]
    fn on_a_deep_pile_the_nudge_is_a_snowboard_ride_and_a_two_bubble_taunt() {
        let mut f = piled(0.8);
        f.tick(61.0);
        assert_eq!(f.scene.mage.act, crate::scene::mage::Act::Board);
        assert_eq!(f.scene.mage_bubble(), Some(T::MageSnowboard.get(Native::PtBr)));
        for _ in 0..(5.0 * 30.0) as i32 {
            f.scene.step(1.0 / 30.0);
            if f.scene.mage_bubble() != Some(T::MageSnowboard.get(Native::PtBr)) {
                break;
            }
        }
        assert_eq!(f.scene.mage_bubble(), Some("Estuda inglês, hein?"), "the second bubble names the language");
    }

    #[test]
    fn on_a_shallow_pile_the_nudge_is_the_usual_taunt() {
        let mut f = piled(0.2);
        f.tick(61.0);
        assert_ne!(f.scene.mage.act, crate::scene::mage::Act::Board);
        assert_eq!(f.scene.mage_bubble(), Some(T::MageIdle.get(Native::PtBr)));
    }

    #[test]
    fn no_snowboard_during_a_lesson() {
        let mut f = piled(0.8);
        f.send(Input::Primary);
        assert!(!f.lesson.is_idle());
        for _ in 0..(61.0 * 10.0) as i32 {
            f.send(Input::Tick { dt: 0.1, now: morning() });
            assert_ne!(f.scene.mage.act, crate::scene::mage::Act::Board);
        }
    }

    #[test]
    fn tips_include_hotkeys_general_deck_tips_and_phrase_tips() {
        let f = fixture(true);
        let tips = f.lesson.tips();
        assert!(tips.iter().any(|t| t.contains("Ctrl+Alt+M")));
        assert!(tips.iter().any(|t| t.contains("Falso amigo")));
    }

    /// An English speaker learning `language` from the built-in decks.
    fn english_fixture(language: &str, max_level: &str) -> Fixture {
        let opts = Options { native: Native::En, max_level: max_level.into(), ..options(true) };
        let mut f = fixture_with(opts);
        f.scene.set_native(Native::En);
        let dir = tempfile::tempdir().unwrap();
        let deck = Deck::load(language, Native::En, dir.path()).unwrap();
        f.lesson.set_deck(deck, &mut f.scene);
        f
    }

    #[test]
    fn an_english_speaker_learning_spanish_reads_and_hears_english() {
        let mut f = english_fixture("es", "A1");
        let (_, parts) = Fixture::speak_job(&f.send(Input::Primary));
        let cap = f.scene.hud.caption.as_ref().unwrap();
        let p = f.lesson.deck().phrases.iter().find(|p| p.say == cap.say).unwrap().clone();
        let situation = p.situation.clone().unwrap();
        assert!(cap.meaning == p.meaning && !cap.meaning.is_empty());
        assert_eq!(parts[0].text, format!("{situation} Say:"), "the cue is English");
        assert_eq!(parts[0].lang, "en", "and read by the English voice");
        assert_eq!(parts[1].lang, "es");
        assert!(cap.tag.ends_with("· repeat"), "{}", cap.tag);
        let pt_meaning = Deck::builtin("es").unwrap().phrases.into_iter().find(|q| q.say == p.say).unwrap().meaning;
        assert_ne!(cap.meaning, pt_meaning, "not the Portuguese meaning");
        let bubble = f.scene.mage_bubble().unwrap().to_string();
        assert!(Lines::MageAskRepeat.get(Native::En).contains(&bubble.as_str()), "{bubble}");
    }

    #[test]
    fn english_feedback_footers_and_recap_follow_the_native_language() {
        let mut f = english_fixture("es", "A1");
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        assert_eq!(f.scene.hud.caption.as_ref().unwrap().footer, "Done? Ctrl+Alt+M · Esc: cancel · Ctrl+Alt+H: help");
        f.send(Input::Speech(SpeechEvent::NoSpeech { id }));
        assert_eq!(f.scene.mage_bubble(), Some("Huh? Say it again!"));
        f.send(Input::Speech(SpeechEvent::NoSpeech { id }));
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert_eq!(cap.heard.as_deref(), Some("(silence)"));
        assert_eq!(f.scene.mage_bubble(), Some("Huh? I heard nothing!"));
        assert_eq!(cap.footer, "Ctrl+Alt+M or click the orb to try again · closes in 25 s · Ctrl+Alt+H: help");
        f.send(Input::Dismiss);
        f.send(Input::Summary);
        let summary = f.scene.hud.summary.as_ref().unwrap();
        assert!(summary.title.starts_with("TODAY'S RECAP"), "{}", summary.title);
        assert!(f.lesson.tips().iter().any(|t| t.starts_with("Press Ctrl+Alt+M")));
        for t in f.lesson.tips() {
            assert!(!t.starts_with("Dica:") && !t.contains("Aperte"), "Portuguese tip for an English speaker: {t}");
        }
    }

    #[test]
    fn an_english_beginner_starts_brazilian_portuguese_with_single_words() {
        let mut f = english_fixture("pt-BR", PRE_A1);
        for _ in 0..6 {
            let say = f.answer(true);
            assert_eq!(say.split_whitespace().count(), 1, "{say:?} is not a first word");
            f.finish();
        }
        assert!(f.lesson.deck().phrases.iter().all(|p| p.situation.is_some()));
    }

    /// A pt-BR learner of English with `topics` ticked, at `max_level`.
    fn ticked_fixture(topics: &[&str], max_level: &str) -> Fixture {
        let o = Options {
            max_level: max_level.into(),
            topics: topics.iter().map(|t| t.to_string()).collect(),
            ..options(true)
        };
        let mut f = fixture_with(o);
        let dir = tempfile::tempdir().unwrap();
        f.lesson.set_deck(Deck::load("en", Native::PtBr, dir.path()).unwrap(), &mut f.scene);
        f
    }

    fn topic_of(f: &Fixture, say: &str) -> String {
        f.lesson.deck().phrases.iter().find(|p| p.say == say).unwrap().topic.clone()
    }

    #[test]
    fn lessons_ask_only_from_the_ticked_topics() {
        let mut f = ticked_fixture(&["restaurante", "viagem"], "B1");
        assert_eq!(f.lesson.topics().len(), f.lesson.deck().topics_at("B1").len(), "the panel still lists every topic");
        let mut seen = std::collections::HashSet::new();
        for _ in 0..12 {
            let say = f.answer(true);
            seen.insert(topic_of(&f, &say));
            f.finish();
        }
        assert!(seen.iter().all(|t| t == "restaurante" || t == "viagem"), "{seen:?}");
        let sel = f.lesson.selection();
        let in_sel = |t: &str| sel.iter().any(|&i| f.lesson.deck().phrases[i].topic == t);
        assert!(in_sel("restaurante") && in_sel("viagem"), "both ticked topics are in rotation");
        let label = &f.scene.hud.stats.as_ref().unwrap().label;
        assert!(label.ends_with("restaurante + viagem"), "{label}");
    }

    #[test]
    fn a_beginner_with_ticked_topics_still_starts_from_single_words() {
        let mut f = ticked_fixture(&["restaurante", "trabalho"], PRE_A1);
        let sel = f.lesson.selection();
        assert!(!sel.is_empty());
        for &i in &sel {
            let p = &f.lesson.deck().phrases[i];
            assert!(p.topic == "restaurante" || p.topic == "trabalho", "{:?}", p.say);
            assert_eq!(p.level.as_deref(), Some(PRE_A1), "{:?}: nothing above the level", p.say);
        }
        let first = path::ordered(&f.lesson.deck().phrases, &sel)[0];
        assert_eq!(
            path::Stage::of(&f.lesson.deck().phrases[first]),
            path::Stage::Words,
            "the path still starts at words"
        );
        let say = f.answer(true);
        assert_eq!(say.split_whitespace().count(), 1, "{say:?} is not a first word");
    }

    #[test]
    fn nothing_ticked_asks_from_every_topic() {
        let f = ticked_fixture(&[], "B1");
        let all = f.lesson.deck().selection(&[], "B1");
        assert_eq!(f.lesson.selection(), all);
        let label = &f.scene.hud.stats.as_ref().unwrap().label;
        assert!(label.ends_with("todos os temas"), "{label}");
    }

    #[test]
    fn the_notice_for_two_dropped_topics_fits_the_narrowest_screen() {
        for native in Native::ALL {
            for lang in Deck::languages_for(native) {
                let topics = Deck::builtin_for(lang, native).unwrap().topics();
                for pair in topics.windows(2) {
                    let text = topic_dropped(native, pair);
                    assert!(crate::render::font::text_width(&text) <= 316, "{text:?} overflows a 320 px window");
                    assert!(crate::render::font::supports(&text), "{text:?}");
                }
            }
        }
        let two = ["social".to_string(), "viagem".to_string()];
        assert_eq!(topic_dropped(Native::PtBr, &two), "Sem social + viagem nesse nível.", "named when they fit");
        let long: Vec<String> = ["negociação e opinião", "casa e burocracia", "gírias e conversa", "vida no exterior"]
            .map(String::from)
            .to_vec();
        assert_eq!(topic_dropped(Native::PtBr, &long), "Sem 4 temas nesse nível.");
    }

    #[test]
    fn untranslated_phrases_never_reach_an_english_speakers_path() {
        let f = english_fixture("es", "C2");
        let deck = f.lesson.deck();
        let curated: std::collections::HashSet<String> = [
            Deck::parse(crate::learn::deck::ES).unwrap(),
            Deck::parse(include_str!("../../decks/es.basics.toml")).unwrap(),
        ]
        .into_iter()
        .flat_map(|d| d.phrases.into_iter().map(|p| p.say))
        .collect();
        let open = path::ordered(&deck.phrases, &f.lesson.selection());
        assert!(!open.is_empty());
        for i in open {
            assert!(curated.contains(&deck.phrases[i].say), "{:?} has no English translation", deck.phrases[i].say);
        }
    }

    const QUESTION_DECK: &str = "language='en'\nnative='pt-BR'\ntitle='t'\nlanguage_name='inglês'\n\
         [[phrase]]\nsay=\"I'm hungry\"\nmeaning='Estou com fome'\nsituation='No almoço.'\ntopic='restaurante'\nlevel='A1'\n\
         [[phrase]]\nsay='I live in Brazil.'\nask='Where are you based?'\nmeaning='Moro no Brasil.'\n\
         situation='O entrevistador pergunta onde você mora.'\ntopic='entrevista'\nlevel='A1'\n\
         [[phrase]]\nsay='Water.'\nask='Anything to drink?'\nmeaning='Água.'\n\
         situation='O garçom pergunta o que você quer beber.'\ntopic='restaurante'\nlevel='PRE-A1'";

    /// The question exercise on `QUESTION_DECK`, up to `max_level`.
    fn question_fixture(max_level: &str, practice: Practice) -> Fixture {
        let mut f = fixture_deck(QUESTION_DECK);
        let level = max_level.to_string();
        f.lesson.set_options(
            |o| {
                o.exercise = Exercise::Questions;
                o.max_level = level;
                o.practice = practice;
            },
            &mut f.scene,
        );
        f
    }

    /// Records a clean answer to `ask` `days_ago`, as an earlier session would.
    fn answered_before(f: &Fixture, say: &str, ask: &str, days_ago: i64, mode: Mode) {
        let attempt = Attempt {
            at: Local::now() - chrono::Duration::days(days_ago),
            language: "en".into(),
            say: say.into(),
            meaning: String::new(),
            heard: say.into(),
            score: 1.0,
            success: true,
        };
        let how = Answered {
            exercise: Exercise::Questions,
            ask: Some(ask.into()),
            tier: Some(Answer::Complete),
            try_number: 1,
            mode: Some(mode),
            ..Answered::default()
        };
        f.lesson.history.record_answer(&attempt, &how).unwrap();
    }

    const DIALOGUE_DECK: &str = "language='en'\nnative='pt-BR'\ntitle='t'\nlanguage_name='inglês'\n\
         [[phrase]]\nsay='Fine.'\nask='How are you?'\nfamily='greet'\nmeaning='Bem.'\n\
         situation='Começo da call.'\ntopic='entrevista'\nlevel='PRE-A1'\n\
         [[phrase]]\nsay='I am fine, thanks.'\nask='How are you today?'\nfamily='greet'\nmeaning='Estou bem.'\n\
         situation='Começo da call.'\ntopic='entrevista'\nlevel='A1'\n\
         [[phrase]]\nsay='Brazil.'\nask='Where are you from?'\nfamily='from'\nmeaning='Brasil.'\n\
         situation='Perguntam de onde você é.'\ntopic='entrevista'\nlevel='PRE-A1'\n\
         [[phrase]]\nsay='I am from Brazil.'\nask='Where do you come from?'\nfamily='from'\nmeaning='Sou do Brasil.'\n\
         situation='Perguntam de onde você é.'\ntopic='entrevista'\nlevel='A1'\n\
         [[dialogue]]\nid='opening'\ntopic='entrevista'\nsituation='Começo da entrevista.'\nturns=['from', 'greet']";

    /// The question exercise on `DIALOGUE_DECK` at pre-A1, each turn's
    /// question answered on `days_ago` (one day: box 1; 10, 9, 7: box 3).
    fn dialogue_fixture(days_ago: &[i64]) -> Fixture {
        let mut f = fixture_deck(DIALOGUE_DECK);
        f.lesson.set_options(
            |o| {
                o.exercise = Exercise::Questions;
                o.max_level = PRE_A1.into();
                o.practice = Practice::Auto;
            },
            &mut f.scene,
        );
        for &d in days_ago {
            answered_before(&f, "Fine.", "How are you?", d, Mode::Recall);
            answered_before(&f, "Brazil.", "Where are you from?", d, Mode::Recall);
        }
        f
    }

    /// Primary once the last press is out of the debounce window.
    fn next(f: &mut Fixture) -> Vec<Job> {
        f.tick(DEBOUNCE + 0.1);
        f.send(Input::Primary)
    }

    /// Asks the next challenge (Primary) and answers it right, or wrong every
    /// try until the answer is revealed. Returns the answer asked and the tag.
    fn play_turn(f: &mut Fixture, right: bool) -> (String, String) {
        let (mut id, _) = Fixture::speak_job(&next(f));
        let say = f.current_say();
        let tag = f.scene.hud.caption.as_ref().unwrap().tag.clone();
        for t in 0..MAX_TRIES {
            if t > 0 {
                id = Fixture::speak_job(&f.tick(RETRY_PAUSE + 0.2)).0;
            }
            f.send(Input::Speech(SpeechEvent::Spoken { id }));
            let text = if right { say.clone() } else { "banana split".into() };
            f.send(Input::Speech(SpeechEvent::Heard { id, text, replay_seconds: 0.0 }));
            if right {
                break;
            }
        }
        f.settle();
        (say, tag)
    }

    fn toast(f: &Fixture) -> String {
        f.scene.hud.toast.as_ref().map(|t| t.text.clone()).unwrap_or_default()
    }

    #[test]
    fn a_dialogue_asks_its_turns_in_order_and_completes() {
        let mut f = dialogue_fixture(&[1]);
        let (first, tag) = play_turn(&mut f, true);
        assert_eq!(first, "Brazil.", "the dialogue's order, not the deck's");
        assert_eq!(tag, "diálogo 1/2 · entrevista");
        assert_eq!(f.lesson.take_trace_note().map(|n| n.contains("dialogue=opening turn=1/2")), Some(true));
        let (second, tag) = play_turn(&mut f, true);
        assert_eq!(second, "Fine.");
        assert_eq!(tag, "diálogo 2/2 · entrevista");
        let jobs = next(&mut f);
        assert!(!jobs.iter().any(|j| matches!(j, Job::Speak { .. })), "nothing after the last turn");
        assert_eq!(toast(&f), "Diálogo concluído!");
        let log = f.lesson.history.dialogue_log("en").unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!((log[0].ask.as_str(), log[0].success, log[0].try_number), ("dialogue:opening:PRE-A1", true, 1));
        let card = f.lesson.dialogue_cards()["dialogue:opening:PRE-A1"];
        assert_eq!(card.box_index, 1, "the dialogue's own card, rebuilt from the history");
        let turns: Vec<_> =
            f.lesson.history.answers("en").unwrap().into_iter().filter_map(|a| a.how.dialogue).collect();
        assert_eq!(turns, vec!["opening 1/2", "opening 2/2"], "each turn is marked for the report");
    }

    #[test]
    fn a_guided_turn_shows_the_answer_and_moves_no_box() {
        let mut f = dialogue_fixture(&[1]);
        let before = f.lesson.cards();
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert!(cap.segments.iter().any(|s| s.is_target() && s.text() == "Brazil."), "the answer is on screen");
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        f.send(Input::Speech(SpeechEvent::Heard { id, text: "Brazil.".into(), replay_seconds: 0.0 }));
        assert_eq!(f.lesson.cards(), before, "a guided turn grades no question");
        assert!(!footer(&f).contains("caixa"), "{}", footer(&f));
    }

    #[test]
    fn a_missed_turn_reveals_the_answer_and_goes_on() {
        let mut f = dialogue_fixture(&[10, 9, 7]);
        assert_eq!(f.lesson.cards()["Where are you from?"].box_index, 3, "reinforced: from memory");
        let (first, tag) = play_turn(&mut f, false);
        assert_eq!(tag, "diálogo 1/2 · entrevista");
        let retried = f.scene.hud.caption.as_ref().unwrap().tag.clone();
        assert_eq!(retried, tag, "the retries keep the dialogue's place");
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert_eq!(cap.status, Status::Failed);
        assert!(cap.segments.iter().any(|s| s.is_target() && s.text() == first), "the answer is revealed");
        let (second, _) = play_turn(&mut f, true);
        assert_eq!(second, "Fine.", "the next turn comes, no restart");
        next(&mut f);
        assert_eq!(toast(&f), "Diálogo concluído. Ele volta para você treinar de novo.");
        let log = f.lesson.history.dialogue_log("en").unwrap();
        assert!(!log[0].success, "a revealed turn makes the dialogue a miss");
    }

    #[test]
    fn a_missed_memory_turn_grades_its_question_as_a_miss() {
        let mut f = dialogue_fixture(&[10, 9, 7]);
        play_turn(&mut f, false);
        let card = f.lesson.cards()["Where are you from?"];
        assert!(card.last_failed && card.box_index == 2, "{card:?}");
        play_turn(&mut f, true);
        assert_eq!(f.lesson.cards()["How are you?"].box_index, 3, "a clean turn raises no box");
    }

    /// Snow melted by answering both questions right, in a dialogue or not.
    fn melted(in_dialogue: bool) -> f32 {
        let mut f = dialogue_fixture(&[1]);
        f.lesson.dialogue_offered = !in_dialogue;
        f.scene.fires.clear();
        let before = f.scene.snow.fill();
        play_turn(&mut f, true);
        play_turn(&mut f, true);
        next(&mut f);
        // The lowest it gets, not where it ends: past a dialogue the mage may
        // throw again, and that snow is no melt.
        let mut low = f.scene.snow.fill();
        for _ in 0..75 {
            f.scene.step(1.0 / 30.0);
            low = low.min(f.scene.snow.fill());
        }
        before - low
    }

    #[test]
    fn a_dialogue_melts_only_what_its_answers_melt() {
        let (dialogue, plain) = (melted(true), melted(false));
        assert!(plain > 0.0);
        assert!((dialogue - plain).abs() < plain * 0.05, "no bonus for the dialogue: {dialogue} vs {plain}");
    }

    #[test]
    fn only_one_dialogue_per_session() {
        let mut f = dialogue_fixture(&[1]);
        play_turn(&mut f, true);
        f.send(Input::Dismiss);
        assert!(f.lesson.dialogue.is_none(), "leaving ends the dialogue");
        for _ in 0..3 {
            let (_, tag) = play_turn(&mut f, true);
            assert!(!tag.contains("diálogo"), "{tag}");
            f.send(Input::Dismiss);
        }
    }

    #[test]
    fn progress_lists_the_dialogues_by_standing() {
        let f = dialogue_fixture(&[]);
        assert_eq!(f.lesson.progress().dialogues, vec![dialogue::Standing::Locked]);
        let f = dialogue_fixture(&[1]);
        let p = f.lesson.progress();
        assert_eq!(
            p.dialogues_line(Native::PtBr).unwrap(),
            "Diálogos: 0 trancados · 1 guiados · 0 de memória · 0 conquistados"
        );
    }

    /// `DIALOGUE_DECK` in the dialogue exercise (#693), each turn's question
    /// answered on `days_ago`.
    fn scripted_fixture(days_ago: &[i64]) -> Fixture {
        let mut f = dialogue_fixture(days_ago);
        f.lesson.set_options(|o| o.exercise = Exercise::Dialogues, &mut f.scene);
        f
    }

    /// Interview questions (one topic), restaurant questions, and a travel
    /// phrase with no question: what free dialogues are built from (#693).
    fn free_deck() -> String {
        let mut src = String::from("language='en'\nnative='pt-BR'\ntitle='t'\nlanguage_name='inglês'\n");
        let questions = (0..10).map(|k| (k, "entrevista")).chain([(100, "restaurante"), (101, "restaurante")]);
        for (k, topic) in questions {
            src.push_str(&format!(
                "[[phrase]]\nsay='Answer {k}.'\nask='Question {k}?'\nmeaning='Resposta {k}.'\n\
                 situation='Perguntam {k}.'\ntopic='{topic}'\nlevel='PRE-A1'\n"
            ));
        }
        src.push_str(
            "[[phrase]]\nsay='Ticket.'\nmeaning='Passagem.'\nsituation='Na estação.'\ntopic='viagem'\nlevel='PRE-A1'\n",
        );
        src
    }

    /// The dialogue exercise on `free_deck`, `turns` questions a dialogue, on `topics`.
    fn free_fixture(turns: u32, topics: &[&str]) -> Fixture {
        let mut f = fixture_deck(&free_deck());
        let topics: Vec<String> = topics.iter().map(|t| t.to_string()).collect();
        f.lesson.set_options(
            |o| {
                o.exercise = Exercise::Dialogues;
                o.dialogue_turns = turns;
                o.topics = topics;
            },
            &mut f.scene,
        );
        f
    }

    /// One turn of a dialogue, the one asked by speech job `id`: answered
    /// right, or wrong every try, after `misses` wrong tries, then the result
    /// left to run out. Returns what was asked, the tag and the jobs that came next.
    fn answer_turn(f: &mut Fixture, id: u64, misses: u32) -> (String, String, Vec<Job>) {
        let (say, tag) = answer_to_result(f, id, misses);
        let jobs = f.tick(RESULT_SECONDS + IMPACT_SETTLE + 0.5);
        (say, tag, jobs)
    }

    /// The turn answered, its result on screen, the next turn not yet come.
    fn answer_to_result(f: &mut Fixture, mut id: u64, misses: u32) -> (String, String) {
        let say = f.current_say();
        let tag = f.scene.hud.caption.as_ref().unwrap().tag.clone();
        for t in 0..MAX_TRIES {
            if t > 0 {
                id = Fixture::speak_job(&f.tick(RETRY_PAUSE + 0.2)).0;
            }
            f.send(Input::Speech(SpeechEvent::Spoken { id }));
            let text = if t < misses { "banana split".to_string() } else { say.clone() };
            f.send(Input::Speech(SpeechEvent::Heard { id, text, replay_seconds: 0.0 }));
            if t >= misses {
                break;
            }
        }
        f.settle();
        (say, tag)
    }

    fn footer_of(f: &Fixture) -> String {
        f.scene.hud.caption.as_ref().unwrap().footer.clone()
    }

    /// The result footer of each turn of a dialogue, the `k`-th answered after `misses(k)` wrong tries.
    fn dialogue_footers(f: &mut Fixture, misses: impl Fn(usize) -> u32) -> Vec<String> {
        let mut jobs = next(f);
        let mut footers = Vec::new();
        while speaks(&jobs) {
            assert!(footers.len() < 10, "a dialogue never runs on: {footers:?}");
            let (id, _) = Fixture::speak_job(&jobs);
            answer_to_result(f, id, misses(footers.len()));
            footers.push(footer_of(f));
            jobs = f.tick(RESULT_SECONDS + IMPACT_SETTLE + 0.5);
        }
        footers
    }

    fn speaks(jobs: &[Job]) -> bool {
        jobs.iter().any(|j| matches!(j, Job::Speak { .. }))
    }

    /// One press, then every turn as it comes by itself, the `k`-th answered
    /// after `misses(k)` wrong tries. Returns each turn's answer and tag.
    fn play_dialogue(f: &mut Fixture, misses: impl Fn(usize) -> u32) -> Vec<(String, String)> {
        let mut jobs = next(f);
        let mut turns = Vec::new();
        while speaks(&jobs) {
            assert!(turns.len() < 10, "a dialogue never runs on: {turns:?}");
            let (id, _) = Fixture::speak_job(&jobs);
            let (say, tag, after) = answer_turn(f, id, misses(turns.len()));
            turns.push((say, tag));
            jobs = after;
        }
        turns
    }

    fn topic_of_say(f: &Fixture, say: &str) -> String {
        f.lesson.deck.phrases.iter().find(|p| p.say == say).unwrap().topic.clone()
    }

    #[test]
    fn the_dialogue_exercise_plays_a_due_scripted_dialogue_first_with_no_session_limit() {
        let mut f = scripted_fixture(&[1]);
        f.lesson.dialogue_offered = true; // the question exercise's once-a-session limit does not apply
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert!(cap.segments.iter().any(|s| s.is_target() && s.text() == "Brazil."), "guided: the answer is shown");
        let (first, tag, jobs) = answer_turn(&mut f, id, 0);
        assert_eq!((first.as_str(), tag.as_str()), ("Brazil.", "diálogo 1/2 · entrevista"));
        let (id, _) = Fixture::speak_job(&jobs);
        let (second, tag, jobs) = answer_turn(&mut f, id, 0);
        assert_eq!((second.as_str(), tag.as_str()), ("Fine.", "diálogo 2/2 · entrevista"));
        assert!(!speaks(&jobs) && f.lesson.dialogue.is_none());
        assert_eq!(toast(&f), "Diálogo concluído!");
        assert_eq!(f.lesson.history.dialogue_log("en").unwrap().len(), 1, "its own card, as today");
    }

    #[test]
    fn a_reinforced_scripted_dialogue_is_asked_from_memory_in_the_dialogue_exercise() {
        let mut f = scripted_fixture(&[10, 9, 7]);
        f.send(Input::Primary);
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert_eq!(cap.tag, "diálogo 1/2 · entrevista");
        assert!(cap.segments.iter().all(|s| s.text() != "Brazil."), "from memory: the answer is hidden");
    }

    #[test]
    fn a_scripted_dialogue_played_today_leaves_the_next_presses_to_free_dialogues() {
        let mut f = scripted_fixture(&[1]);
        let scripted = play_dialogue(&mut f, |_| 0);
        assert_eq!(scripted.len(), 2);
        // A guided run stays due all day: replaying it would take every press (game-designer).
        for _ in 0..2 {
            let free = play_dialogue(&mut f, |_| 0);
            assert_eq!(free.len(), 2, "the topic has two questions: {free:?}");
            assert!(free.iter().all(|(_, tag)| tag.starts_with("diálogo ") && tag.contains("/3")), "{free:?}");
        }
        assert_eq!(f.lesson.history.dialogue_log("en").unwrap().len(), 1, "a free dialogue has no card of its own");
    }

    #[test]
    fn a_free_dialogue_asks_its_length_on_the_first_turns_topic_each_turn_by_itself() {
        let mut f = free_fixture(3, &[]);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        assert_eq!(toast(&f), "Diálogo: entrevista");
        let mut turns = vec![answer_turn(&mut f, id, 0)];
        while speaks(&turns.last().unwrap().2) {
            let (id, _) = Fixture::speak_job(&turns.last().unwrap().2);
            turns.push(answer_turn(&mut f, id, 0));
        }
        let tags: Vec<&str> = turns.iter().map(|t| t.1.as_str()).collect();
        assert_eq!(tags, ["diálogo 1/3 · entrevista", "diálogo 2/3 · entrevista", "diálogo 3/3 · entrevista"]);
        let topic = topic_of_say(&f, &turns[0].0);
        assert!(turns.iter().all(|t| topic_of_say(&f, &t.0) == topic), "one topic");
        assert_eq!(toast(&f), "Diálogo concluído: 3 de 3 certas.");
        assert!(f.lesson.is_idle() && f.lesson.dialogue.is_none());
        let turns: Vec<_> =
            f.lesson.history.answers("en").unwrap().into_iter().filter_map(|a| a.how.dialogue).collect();
        assert_eq!(turns, ["free 1/3", "free 2/3", "free 3/3"], "each turn is marked for the report");
    }

    #[test]
    fn a_dialogue_result_says_the_key_brings_the_next_question_sooner_and_ends_on_the_last() {
        for mut f in [free_fixture(3, &["entrevista"]), scripted_fixture(&[1])] {
            let footers = dialogue_footers(&mut f, |_| 0);
            let (last, middle) = footers.split_last().unwrap();
            assert!(!middle.is_empty());
            assert!(
                middle.iter().all(|l| l.ends_with("Ctrl+Alt+M: próxima pergunta já · ela vem sozinha")),
                "{footers:?}"
            );
            assert!(last.ends_with("Ctrl+Alt+M: encerrar o diálogo"), "{last}");
        }
    }

    #[test]
    fn a_turn_missed_three_times_in_a_dialogue_shows_the_dialogue_lines_not_give_up() {
        let mut f = free_fixture(3, &["entrevista"]);
        let footers = dialogue_footers(&mut f, |_| MAX_TRIES);
        assert_eq!(footers.len(), 3);
        assert!(footers[..2].iter().all(|l| l.ends_with("Ctrl+Alt+M: próxima pergunta já · ela vem sozinha")));
        assert!(footers[2].ends_with("Ctrl+Alt+M: encerrar o diálogo"), "{}", footers[2]);
        assert!(footers.iter().all(|l| !l.contains("outra depois")), "{footers:?}");
    }

    #[test]
    fn a_single_question_keeps_the_next_phrase_line_and_give_up() {
        let mut q = free_fixture(3, &["entrevista"]);
        q.lesson.set_options(|o| o.exercise = Exercise::Questions, &mut q.scene);
        for (misses, want) in [(0, "Ctrl+Alt+M: próxima frase"), (MAX_TRIES, T::GiveUp.get(Native::PtBr))] {
            let mut jobs = Vec::new();
            let i = q.lesson.deck.phrases.iter().position(|p| p.ask.is_some()).expect("a question");
            let card = schedule::card_of(&q.lesson.cards(), q.lesson.phrase(i));
            q.lesson.ask_question(i, None, card, Mode::Recall, &mut q.scene, &mut jobs);
            assert!(q.lesson.dialogue.is_none());
            answer_to_result(&mut q, Fixture::speak_job(&jobs).0, misses);
            assert!(footer_of(&q).ends_with(want), "{}", footer_of(&q));
            q.tick(RESULT_SECONDS + IMPACT_SETTLE + 0.5);
        }
    }

    #[test]
    fn a_free_dialogue_never_repeats_nor_opens_a_question_the_schedule_would_keep_closed() {
        let mut f = free_fixture(7, &["entrevista"]);
        // Five questions met today: the daily new ones are spent, and the learning slots full.
        for k in 0..5 {
            answered_before(&f, &format!("Answer {k}."), &format!("Question {k}?"), 0, Mode::Repeat);
        }
        let today = Local::now().date_naive();
        let (_, can_open) = schedule::outlook(&f.lesson.deck.phrases, &f.lesson.questions(), &f.lesson.cards(), today);
        assert_eq!(can_open, 0, "the question exercise would open no new question either");
        let turns = play_dialogue(&mut f, |_| 0);
        let says: std::collections::HashSet<&str> = turns.iter().map(|t| t.0.as_str()).collect();
        assert_eq!(says.len(), turns.len(), "never twice: {turns:?}");
        let met: std::collections::HashSet<String> = (0..5).map(|k| format!("Answer {k}.")).collect();
        assert!(says.iter().all(|s| met.contains(*s)), "no new question: {turns:?}");
        assert_eq!(turns.len(), 5, "the topic ran out of questions it may ask: it ends early");
        assert_eq!(toast(&f), "Diálogo concluído: 5 de 5 certas.");
    }

    #[test]
    fn a_short_topic_ends_the_dialogue_early_and_no_question_shows_the_toast() {
        let mut f = free_fixture(5, &["restaurante"]);
        let turns = play_dialogue(&mut f, |k| if k == 1 { MAX_TRIES } else { 0 });
        let tags: Vec<&str> = turns.iter().map(|t| t.1.as_str()).collect();
        assert_eq!(tags, ["diálogo 1/5 · restaurante", "diálogo 2/5 · restaurante"]);
        assert_eq!(toast(&f), "Diálogo concluído: 1 de 2 certas.", "what it had, and how many went right");
        f.lesson.set_options(|o| o.topics = vec!["viagem".into()], &mut f.scene);
        assert!(!speaks(&next(&mut f)));
        assert_eq!(toast(&f), T::NoQuestions.get(Native::PtBr), "as today");
        assert!(f.lesson.dialogue.is_none());
    }

    #[test]
    fn each_free_dialogue_answer_moves_its_box_as_in_the_question_exercise() {
        let seed = |f: &Fixture| {
            for (k, days) in [(0, 10), (1, 1), (2, 3)] {
                answered_before(f, &format!("Answer {k}."), &format!("Question {k}?"), days, Mode::Recall);
            }
        };
        let mut d = free_fixture(3, &["entrevista"]);
        d.lesson.set_options(|o| o.practice = Practice::Auto, &mut d.scene);
        seed(&d);
        let misses = [0, MAX_TRIES, 1];
        let mut asked = Vec::new();
        let mut jobs = next(&mut d);
        while speaks(&jobs) {
            let State::Challenge { phrase, mode, .. } = d.lesson.state else { panic!("a turn on screen") };
            asked.push((phrase, mode));
            let (id, _) = Fixture::speak_job(&jobs);
            jobs = answer_turn(&mut d, id, misses[asked.len() - 1]).2;
        }
        assert_eq!(asked.len(), 3);
        // The same answers to the same questions, each asked as the question exercise asks one.
        let mut q = free_fixture(3, &["entrevista"]);
        q.lesson.set_options(|o| (o.practice, o.exercise) = (Practice::Auto, Exercise::Questions), &mut q.scene);
        seed(&q);
        for (k, &(i, mode)) in asked.iter().enumerate() {
            let card = schedule::card_of(&q.lesson.cards(), q.lesson.phrase(i));
            assert_eq!(schedule::mode_for(Practice::Auto, card, false), mode, "asked the same way");
            let mut jobs = Vec::new();
            q.lesson.ask_question(i, None, card, mode, &mut q.scene, &mut jobs);
            answer_turn(&mut q, Fixture::speak_job(&jobs).0, misses[k]);
        }
        assert_eq!(d.lesson.cards(), q.lesson.cards(), "every box where the question exercise leaves it");
        let log = |f: &Fixture| f.lesson.history.question_log("en").unwrap();
        assert_eq!(log(&d).len(), 3 + 1 + MAX_TRIES as usize + 2);
        assert_eq!(log(&d), log(&q));
    }

    #[test]
    fn a_random_length_covers_three_to_seven_and_nothing_else() {
        let mut f = free_fixture(0, &["entrevista"]);
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..300 {
            f.send(Input::Primary);
            seen.insert(f.lesson.dialogue.as_ref().expect("a dialogue starts").length);
            f.send(Input::Dismiss);
        }
        assert_eq!(seen.into_iter().collect::<Vec<_>>(), [3, 4, 5, 6, 7]);
    }

    #[test]
    fn esc_mid_dialogue_ends_it_and_the_turn_on_screen_leaves_no_attempt() {
        let mut f = free_fixture(3, &["entrevista"]);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        let jobs = answer_turn(&mut f, id, 0).2;
        let (id, _) = Fixture::speak_job(&jobs);
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        f.send(Input::Dismiss);
        assert!(f.lesson.is_idle() && f.lesson.dialogue.is_none());
        assert_eq!(f.lesson.history.answers("en").unwrap().len(), 1, "only the turn answered");
        assert!(!speaks(&f.tick(RESULT_SECONDS + 1.0)), "no turn comes after Esc");
    }

    #[test]
    fn silence_ends_a_dialogue_as_it_ends_a_question() {
        let mut f = free_fixture(3, &["entrevista"]);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        let jobs = answer_turn(&mut f, id, 0).2;
        let (id, _) = Fixture::speak_job(&jobs);
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        f.send(Input::Speech(SpeechEvent::NoSpeech { id }));
        f.send(Input::Speech(SpeechEvent::NoSpeech { id }));
        assert_eq!(f.scene.hud.caption.as_ref().unwrap().status, Status::Silent);
        assert!(!speaks(&f.tick(WAIT_USER + 1.0)), "nothing more is asked");
        assert!(f.lesson.is_idle() && f.lesson.dialogue.is_none());
        assert_eq!(f.lesson.history.answers("en").unwrap().len(), 1, "the silent turn is not recorded");
    }

    /// Found while building #693: pausing closed the turn on screen but left
    /// the dialogue under way, so the next plain question wore its tag and
    /// its result went on with the old turns.
    #[test]
    fn pausing_mid_dialogue_ends_it_and_the_next_question_is_a_plain_one() {
        let mut f = dialogue_fixture(&[1]);
        play_turn(&mut f, true);
        f.lesson.set_paused(true, &mut f.scene);
        f.lesson.set_paused(false, &mut f.scene);
        assert!(f.lesson.dialogue.is_none(), "pausing ends the dialogue, unrecorded");
        let (_, tag) = play_turn(&mut f, true);
        assert!(!tag.contains("diálogo"), "{tag}");
    }

    /// The same for another language: its turns point into the old deck.
    #[test]
    fn switching_language_mid_dialogue_ends_it() {
        let mut f = free_fixture(3, &["entrevista"]);
        f.send(Input::Primary);
        assert!(f.lesson.dialogue.is_some());
        f.lesson.set_deck(Deck::builtin_for("es", Native::PtBr).unwrap(), &mut f.scene);
        assert!(f.lesson.dialogue.is_none());
    }

    /// Snow melted by ten right answers: two free dialogues of five, or ten single questions.
    fn melted_by_ten(dialogues: bool) -> f32 {
        let mut f = free_fixture(5, &["entrevista"]);
        for k in 0..10 {
            for days in [10, 9, 7] {
                answered_before(&f, &format!("Answer {k}."), &format!("Question {k}?"), days, Mode::Recall);
            }
        }
        if !dialogues {
            f.lesson.set_options(|o| o.exercise = Exercise::Questions, &mut f.scene);
        }
        f.scene.fires.clear();
        let before = f.scene.snow.fill();
        let mut right = 0;
        while right < 10 {
            if dialogues {
                right += play_dialogue(&mut f, |_| 0).len();
            } else {
                let (id, _) = Fixture::speak_job(&next(&mut f));
                answer_turn(&mut f, id, 0);
                right += 1;
            }
        }
        assert_eq!(right, 10);
        let mut low = f.scene.snow.fill();
        for _ in 0..75 {
            f.scene.step(1.0 / 30.0);
            low = low.min(f.scene.snow.fill());
        }
        before - low
    }

    #[test]
    fn ten_right_answers_melt_the_same_in_dialogues_as_in_ten_single_questions() {
        let (dialogues, single) = (melted_by_ten(true), melted_by_ten(false));
        assert!(single > 0.0);
        assert!((dialogues - single).abs() < single * 0.05, "no bonus for the dialogue: {dialogues} vs {single}");
    }

    fn footer(f: &Fixture) -> String {
        f.scene.hud.caption.as_ref().unwrap().footer.clone()
    }

    #[test]
    fn the_question_exercise_asks_only_questions_in_the_target_language_in_path_order() {
        let mut f = question_fixture("B1", Practice::Auto);
        let (_, parts) = Fixture::speak_job(&f.send(Input::Primary));
        assert_eq!(f.current_say(), "Water.", "the single word comes first on the path");
        assert_eq!(parts[0].text, "Anything to drink?", "the question is spoken first");
        assert!(parts.iter().all(|u| u.lang == "en"), "nothing is spoken in Portuguese: {parts:?}");
        let tag = f.scene.hud.caption.as_ref().unwrap().tag.clone();
        assert!(tag.starts_with("pergunta"), "{tag}");
        f.lesson.set_options(|o| o.topics = vec!["entrevista".into()], &mut f.scene);
        f.send(Input::Dismiss);
        f.send(Input::Primary);
        assert_eq!(f.current_say(), "I live in Brazil.", "the topic filter holds");
        f.lesson.set_options(|o| o.topics = vec!["restaurante".into()], &mut f.scene);
        for _ in 0..4 {
            f.send(Input::Dismiss);
            f.send(Input::Primary);
            assert_eq!(f.current_say(), "Water.", "a phrase without a question is never asked here");
        }
    }

    #[test]
    fn the_phrase_exercise_is_unchanged_and_keeps_out_of_the_question_log() {
        let mut f = fixture_deck(QUESTION_DECK);
        let (_, parts) = Fixture::speak_job(&f.send(Input::Primary));
        assert!(parts.iter().any(|u| u.lang == "pt-BR"), "phrases keep their Portuguese cue");
        f.send(Input::Dismiss);
        f.answer(true);
        assert!(f.lesson.history.question_log("en").unwrap().is_empty());
        assert!(!footer(&f).contains("caixa"), "{}", footer(&f));
    }

    #[test]
    fn a_question_answered_says_its_box_move_and_when_it_comes_back() {
        let mut f = question_fixture("PRE-A1", Practice::Auto);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        assert!(f.scene.hud.toast.as_ref().unwrap().text.starts_with("Hoje: 0 para revisar, 1 novas"));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        f.send(Input::Speech(SpeechEvent::Heard { id, text: "Water.".into(), replay_seconds: 0.0 }));
        assert!(footer(&f).starts_with("caixa 0 → 1 · volta hoje · "), "{}", footer(&f));
        let log = f.lesson.history.question_log("en").unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].ask, "Anything to drink?");
    }

    #[test]
    fn a_challenge_tells_the_trace_why_it_came_and_what_it_shows() {
        let mut f = question_fixture("PRE-A1", Practice::Auto);
        assert_eq!(f.lesson.take_trace_note(), None, "nothing asked yet");
        f.send(Input::Primary);
        let note = f.lesson.take_trace_note().expect("a new question leaves a note");
        for part in [
            "challenge: why=new box=0 mode=repeat level=PRE-A1 item=PRE-A1 topic=restaurante",
            "\"Anything to drink?\"",
            "\"Water.\"",
            "meaning=\"Água.\"",
        ] {
            assert!(note.contains(part), "{part:?} missing from {note:?}");
        }
        assert!(note.contains("[") && note.contains(" / "), "the labels and line breaks shown: {note:?}");
        assert_eq!(f.lesson.take_trace_note(), None, "one note per challenge");
    }

    #[test]
    fn the_onset_heard_is_recorded_with_the_answer() {
        let mut f = question_fixture("PRE-A1", Practice::Auto);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        f.send(Input::Speech(SpeechEvent::Thinking { id, onset_ms: Some(1320), cut_in: false }));
        f.send(Input::Speech(SpeechEvent::Heard { id, text: "Water.".into(), replay_seconds: 0.0 }));
        let answers = f.lesson.history.answers("en").unwrap();
        assert_eq!(answers.len(), 1);
        assert_eq!((answers[0].how.onset_ms, answers[0].how.level.as_deref()), (Some(1320), Some("PRE-A1")));
    }

    /// Answers `heard` to the open question, said from before the mic opened or not (#380).
    fn answer_cut_in(f: &mut Fixture, id: u64, heard: &str, cut_in: bool) -> Vec<Job> {
        f.send(Input::Speech(SpeechEvent::Thinking { id, onset_ms: Some(260), cut_in }));
        f.send(Input::Speech(SpeechEvent::Heard { id, text: heard.into(), replay_seconds: 0.0 }))
    }

    #[test]
    fn a_miss_begun_before_the_mic_opened_is_heard_again_without_counting() {
        // "Time." for "Full-time.": the start was said over the end of the question (#380).
        let mut f = question_fixture("PRE-A1", Practice::Auto);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        let jobs = answer_cut_in(&mut f, id, "Time.", true);
        assert!(listens(&jobs, id), "the mic opens again on the same question: {jobs:?}");
        assert_eq!(f.scene.hud.caption.as_ref().unwrap().status, Status::Listening);
        assert_eq!(toast(&f), T::CutIn.get(Native::PtBr));
        assert!(f.lesson.history.answers("en").unwrap().is_empty(), "not a try");
        assert!(f.tick(RETRY_PAUSE + 0.2).is_empty(), "no miss retry was scheduled");
    }

    #[test]
    fn a_second_cut_in_miss_on_the_same_question_counts() {
        let mut f = question_fixture("PRE-A1", Practice::Auto);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        answer_cut_in(&mut f, id, "Time.", true);
        let jobs = answer_cut_in(&mut f, id, "Time.", true);
        assert!(!listens(&jobs, id), "heard again once, never in a loop");
        let answers = f.lesson.history.answers("en").unwrap();
        assert_eq!(answers.len(), 1, "the second one is a try");
        assert!(!answers[0].success);
    }

    #[test]
    fn a_cut_in_answer_that_passes_counts_as_usual() {
        let mut f = question_fixture("PRE-A1", Practice::Auto);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        answer_cut_in(&mut f, id, "Water.", true);
        let answers = f.lesson.history.answers("en").unwrap();
        assert_eq!(answers.len(), 1);
        assert!(answers[0].success);
    }

    #[test]
    fn a_miss_begun_after_the_mic_opened_still_counts() {
        let mut f = question_fixture("PRE-A1", Practice::Auto);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        answer_cut_in(&mut f, id, "Time.", false);
        assert_eq!(f.lesson.history.answers("en").unwrap().len(), 1);
    }

    /// #350: saying the options back is not choosing one.
    #[test]
    fn a_list_of_options_is_not_a_choice() {
        for (native, message) in [(Native::PtBr, "Escolha só uma opção"), (Native::En, "Pick just one option")] {
            let mut f = fixture_deck(
                "language='en'\nnative='pt-BR'\ntitle='t'\n\
                 [[phrase]]\nsay='AWS.'\npolished='I use AWS.'\naccept=['Azure.', 'Google Cloud.']\n\
                 ask='AWS, Azure or Google Cloud?'\nmeaning='AWS.'\n\
                 situation='O entrevistador pergunta qual nuvem você usa.'\ntopic='entrevista'\nlevel='PRE-A1'",
            );
            f.lesson.set_options(
                |o| {
                    o.exercise = Exercise::Questions;
                    o.max_level = "PRE-A1".into();
                    o.native = native;
                },
                &mut f.scene,
            );
            let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
            f.send(Input::Speech(SpeechEvent::Spoken { id }));
            let heard = "I use the AWS, Azure, Google Cloud, or Oracle CI.";
            f.send(Input::Speech(SpeechEvent::Heard { id, text: heard.into(), replay_seconds: 0.0 }));
            let cap = f.scene.hud.caption.as_ref().unwrap();
            assert_ne!(cap.status, Status::Passed, "naming every option chose none");
            assert!(cap.footer.contains(message) && cap.footer.contains("AWS."), "{native:?}: {:?}", cap.footer);
            let answers = f.lesson.history.answers("en").unwrap();
            assert_eq!((answers.len(), answers[0].success, answers[0].how.try_number), (1, false, 1), "a missed try");
        }
    }

    /// #368: whisper garbled "Full" into "Good", so only "part time" is an
    /// option heard, and it is an accepted answer; the "or" still shows the
    /// question was read back.
    #[test]
    fn a_choice_read_back_with_a_garbled_option_is_not_a_choice() {
        let mut f = fixture_deck(
            "language='en'\nnative='pt-BR'\ntitle='t'\n\
             [[phrase]]\nsay='Full-time.'\npolished='I am looking for full-time work.'\naccept=['Part-time.']\n\
             ask='Full-time or part-time?'\nmeaning='Período integral.'\n\
             situation='O entrevistador pergunta qual é a jornada que você procura.'\ntopic='entrevista'\nlevel='PRE-A1'",
        );
        f.lesson.set_options(
            |o| {
                o.exercise = Exercise::Questions;
                o.max_level = "PRE-A1".into();
            },
            &mut f.scene,
        );
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        let heard = "Good time or part time.";
        f.send(Input::Speech(SpeechEvent::Heard { id, text: heard.into(), replay_seconds: 0.0 }));
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert_ne!(cap.status, Status::Passed, "reading the options back chose none");
        assert!(cap.footer.contains("Escolha só uma opção"), "{:?}", cap.footer);
        let answers = f.lesson.history.answers("en").unwrap();
        assert_eq!((answers.len(), answers[0].success), (1, false), "a missed try");
    }

    #[test]
    fn a_missed_question_says_it_comes_back_and_shows_the_answer() {
        let mut f = question_fixture("PRE-A1", Practice::Auto);
        let (mut id, _) = Fixture::speak_job(&f.send(Input::Primary));
        for _ in 0..MAX_TRIES {
            f.send(Input::Speech(SpeechEvent::Spoken { id }));
            f.send(Input::Speech(SpeechEvent::Heard { id, text: "banana split".into(), replay_seconds: 0.0 }));
            if let Some((next, _)) = f.tick(RETRY_PAUSE + 0.2).iter().find_map(|j| match j {
                Job::Speak { id, parts } => Some((*id, parts.clone())),
                _ => None,
            }) {
                id = next;
            }
        }
        assert!(footer(&f).contains("caixa 0 → 1 · volta hoje"), "{}", footer(&f));
        let segs = &f.scene.hud.caption.as_ref().unwrap().segments;
        assert!(segs.iter().any(|s| s.text() == "Anything to drink?") && segs.iter().any(|s| s.text() == "Water."));
        assert!(f.lesson.cards()["Anything to drink?"].last_failed);
    }

    #[test]
    fn at_pre_a1_a_question_in_box_2_is_recalled_not_repeated() {
        let mut f = question_fixture("PRE-A1", Practice::Auto);
        answered_before(&f, "Water.", "Anything to drink?", 2, Mode::Repeat);
        answered_before(&f, "Water.", "Anything to drink?", 2, Mode::Repeat);
        assert_eq!(f.lesson.cards()["Anything to drink?"].box_index, 2);
        let (_, parts) = Fixture::speak_job(&f.send(Input::Primary));
        assert_eq!(parts.len(), 1, "only the question: the answer is not played first");
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert!(cap.tag.ends_with("de memória"), "{}", cap.tag);
        assert!(cap.segments.iter().all(|s| s.text() != "Water."), "the answer is hidden");
        let mut fresh = question_fixture("PRE-A1", Practice::Auto);
        let (_, parts) = Fixture::speak_job(&fresh.send(Input::Primary));
        assert_eq!(parts.len(), 2, "a new question: the beginner hears the answer first");
    }

    /// #312: a pre-A1 learner answering from memory sees the situation (pt-BR)
    /// above the question, never the answer or its meaning, and hears only
    /// the question; from A1 the question stands alone.
    #[test]
    fn a_pre_a1_recall_question_shows_its_situation_but_not_the_answer() {
        let mut f = question_fixture("PRE-A1", Practice::Auto);
        answered_before(&f, "Water.", "Anything to drink?", 2, Mode::Repeat);
        answered_before(&f, "Water.", "Anything to drink?", 2, Mode::Repeat);
        let (_, parts) = Fixture::speak_job(&f.send(Input::Primary));
        assert!(parts.iter().all(|u| u.lang == "en"), "nothing in Portuguese is spoken: {parts:?}");
        let cap = f.scene.hud.caption.as_ref().unwrap();
        let shown: Vec<(bool, &str)> = cap.segments.iter().map(|s| (s.is_target(), s.text())).collect();
        assert_eq!(
            shown,
            [(false, "O garçom pergunta o que você quer beber."), (false, "Pergunta:"), (true, "Anything to drink?")]
        );
        assert_eq!(cap.breaks, [1], "the question starts its own line (#323)");
        assert!(cap.meaning.is_empty(), "the meaning stays hidden: {}", cap.meaning);
        let mut a1 = question_fixture("A1", Practice::Recall);
        a1.send(Input::Primary);
        let segs = &a1.scene.hud.caption.as_ref().unwrap().segments;
        assert!(segs.iter().all(|s| s.is_target()), "from A1, no situation: {segs:?}");
    }

    /// One interview question with every answer tier, at `level` for both the
    /// item and the learner (#323).
    fn tiered_question(level: &str, practice: Practice) -> Fixture {
        let mut f = fixture_deck(&format!(
            "language='en'\nnative='pt-BR'\ntitle='t'\nlanguage_name='inglês'\n[[phrase]]\nsay='Sorry?'\n\
             ask='So, tell me about your...'\nshort='Huh?'\npolished='Sorry, can you repeat that?'\n\
             meaning='Como?'\nsituation='A conexão falha.'\ntopic='entrevista'\nlevel='{level}'"
        ));
        let level = level.to_string();
        f.lesson.set_options(
            |o| {
                o.exercise = Exercise::Questions;
                o.max_level = level;
                o.practice = practice;
            },
            &mut f.scene,
        );
        f
    }

    /// The caption's pieces as `(spoken in the language, text)`.
    fn pieces(f: &Fixture) -> Vec<(bool, String)> {
        let cap = f.scene.hud.caption.as_ref().unwrap();
        cap.segments.iter().map(|s| (s.is_target(), s.text().to_string())).collect()
    }

    fn piece(target: bool, text: &str) -> (bool, String) {
        (target, text.to_string())
    }

    #[test]
    fn a_pre_a1_repeat_question_reads_situation_then_question_then_answer() {
        let mut f = tiered_question(PRE_A1, Practice::Auto);
        f.send(Input::Primary);
        assert_eq!(
            pieces(&f),
            [
                piece(false, "A conexão falha."),
                piece(false, "Pergunta:"),
                piece(true, "So, tell me about your..."),
                piece(false, "Diga:"),
                piece(true, "Sorry?"),
            ]
        );
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert_eq!(cap.breaks, [1, 3], "the question and the answer each start a line");
        assert_eq!(cap.question.as_deref(), Some("So, tell me about your..."), "styled apart from the answer");
        assert!(cap.alts.is_empty(), "one answer to read: {:?}", cap.alts);
        assert_eq!(cap.meaning, "Como?");
    }

    #[test]
    fn from_a1_question_and_answer_start_their_own_lines_without_labels() {
        let mut f = tiered_question("A1", Practice::Repeat);
        f.send(Input::Primary);
        assert_eq!(pieces(&f), [piece(true, "So, tell me about your..."), piece(true, "Sorry?")]);
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert_eq!(cap.breaks, [1]);
        assert_eq!(cap.question, None, "styled as before");
        assert_eq!(cap.alts, ["curta: Huh?", "polida: Sorry, can you repeat that?"]);
    }

    /// A pre-A1 question in box 2, asked from memory.
    fn pre_a1_recall() -> (Fixture, u64) {
        let mut f = tiered_question(PRE_A1, Practice::Auto);
        answered_before(&f, "Sorry?", "So, tell me about your...", 2, Mode::Repeat);
        answered_before(&f, "Sorry?", "So, tell me about your...", 2, Mode::Repeat);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        (f, id)
    }

    #[test]
    fn a_pre_a1_miss_from_memory_reveals_the_answer_on_its_own_line() {
        let (mut f, id) = pre_a1_recall();
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        f.send(Input::Speech(SpeechEvent::Heard { id, text: "Docker.".into(), replay_seconds: 0.0 }));
        assert_eq!(
            pieces(&f),
            [
                piece(false, "A conexão falha."),
                piece(false, "Pergunta:"),
                piece(true, "So, tell me about your..."),
                piece(false, "Diga:"),
                piece(true, "Sorry?"),
            ]
        );
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert_eq!(cap.breaks, [1, 3]);
        assert!(cap.alts.is_empty(), "{:?}", cap.alts);
        assert_eq!(cap.meaning, "Como?");
    }

    #[test]
    fn a_pre_a1_polished_answer_still_passes_with_no_tier_lines() {
        let (mut f, id) = pre_a1_recall();
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        f.send(Input::Speech(SpeechEvent::Heard {
            id,
            text: "Sorry, can you repeat that?".into(),
            replay_seconds: 0.0,
        }));
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert_eq!(cap.status, Status::Passed, "every tier still counts");
        assert!(cap.alts.is_empty(), "no tier lines at pre-A1: {:?}", cap.alts);
        assert_eq!(cap.heard.as_deref(), Some("Sorry, can you repeat that?"), "what counted is shown");
        assert_eq!(
            pieces(&f),
            [
                piece(false, "Pergunta:"),
                piece(true, "So, tell me about your..."),
                piece(false, "Diga:"),
                piece(true, "Sorry?"),
            ]
        );
        assert_eq!(f.scene.hud.caption.as_ref().unwrap().breaks, [2]);
    }

    #[test]
    fn the_spoken_question_is_highlighted_not_the_situation_above_it() {
        let (mut f, id) = pre_a1_recall();
        f.send(Input::Speech(SpeechEvent::Part { id, index: 0 }));
        let cap = f.scene.hud.caption.as_ref().unwrap();
        assert_eq!(cap.active, Some(2), "part 0 is the question, segment 2: {:?}", cap.segments);
    }

    #[test]
    fn from_a2_the_question_is_heard_but_written_only_once_answered() {
        let mut f = question_fixture("B1", Practice::Recall);
        let (id, parts) = Fixture::speak_job(&f.send(Input::Primary));
        assert_eq!(parts[0].text, "Anything to drink?");
        let first = f.scene.hud.caption.as_ref().unwrap().segments[0].clone();
        assert!(!first.is_target(), "only heard: {first:?}");
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        f.send(Input::Speech(SpeechEvent::Heard { id, text: "Water.".into(), replay_seconds: 0.0 }));
        assert_eq!(f.scene.hud.caption.as_ref().unwrap().segments[0], Segment::Target("Anything to drink?".into()));
        let mut a1 = question_fixture("A1", Practice::Recall);
        a1.send(Input::Primary);
        assert!(a1.scene.hud.caption.as_ref().unwrap().segments[0].is_target(), "up to A1 it is written");
    }

    #[test]
    fn conquering_a_question_melts_no_more_than_any_right_answer() {
        let melt = |question: bool| {
            let mut f = if question { question_fixture("A1", Practice::Recall) } else { fixture_deck(QUESTION_DECK) };
            if question {
                for days in [40, 40, 39, 36] {
                    answered_before(&f, "Water.", "Anything to drink?", days, Mode::Recall);
                }
                assert_eq!(f.lesson.cards()["Anything to drink?"].box_index, 4);
            } else {
                let level = "A1".to_string();
                f.lesson.set_options(|o| (o.max_level, o.practice) = (level, Practice::Recall), &mut f.scene);
            }
            f.scene.fires.clear();
            let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
            f.send(Input::Speech(SpeechEvent::Spoken { id }));
            let before = f.scene.snow.fill();
            f.send(Input::Speech(SpeechEvent::Heard { id, text: "Water.".into(), replay_seconds: 0.0 }));
            f.settle();
            if question {
                assert_eq!(f.lesson.cards()["Anything to drink?"].box_index, CONQUERED);
                assert!(f.scene.hud.toast.as_ref().unwrap().text.starts_with("Conquistada!"));
            }
            (before - f.scene.snow.fill(), f.lesson.combo())
        };
        let (conquest, combo) = melt(true);
        let (answer, plain_combo) = melt(false);
        assert!((conquest - answer).abs() < 1e-6, "the conquest melts {conquest}, any answer {answer}");
        assert_eq!(combo, plain_combo, "and it counts once toward the sun");
    }

    #[test]
    fn with_no_question_in_the_filters_the_learner_is_told_so() {
        let mut f = question_fixture("B1", Practice::Auto);
        f.lesson.set_options(|o| o.topics = vec!["trabalho".into()], &mut f.scene);
        assert!(f.send(Input::Primary).is_empty());
        assert!(f.lesson.is_idle());
        assert_eq!(f.scene.hud.toast.as_ref().unwrap().text, T::NoQuestions.get(Native::PtBr));
    }

    /// The pre-A1 question in box 2, due today: one clean answer takes it to
    /// box 3, which is every pre-A1 question in `QUESTION_DECK` reinforced.
    fn one_answer_from_moving_up() -> Fixture {
        let f = question_fixture("PRE-A1", Practice::Auto);
        answered_before(&f, "Water.", "Anything to drink?", 3, Mode::Repeat);
        answered_before(&f, "Water.", "Anything to drink?", 3, Mode::Repeat);
        assert_eq!(f.lesson.cards()["Anything to drink?"].box_index, 2);
        assert_eq!(f.lesson.level_offer(), None, "box 2 is not reinforced yet");
        f
    }

    fn answer_the_question(f: &mut Fixture) {
        f.scene.hud.toast = None;
        f.scene.warrior.bubble = None;
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        f.send(Input::Speech(SpeechEvent::Heard { id, text: "Water.".into(), replay_seconds: 0.0 }));
    }

    #[test]
    fn moving_up_is_offered_after_a_right_answer_once_the_level_is_reinforced_at_most_once_a_day() {
        let mut f = one_answer_from_moving_up();
        answer_the_question(&mut f);
        assert_eq!(f.lesson.cards()["Anything to drink?"].box_index, 3);
        assert_eq!(toast(&f), "Você reforçou bem o pré-A1! Quer subir para A1? Veja no painel.");
        let said = f.scene.warrior.bubble.as_ref().map(|b| b.text.clone());
        assert_eq!(said.as_deref(), Some("Bora pro A1? A voz fica um pouco mais rápida!"));
        assert_eq!(f.lesson.level_offer(), Some("A1"), "the panel keeps offering it");
        assert_eq!(f.lesson.options().max_level, "PRE-A1", "the game asks, never moves");
        if let Ok(dir) = std::env::var("SNOWLEARNER_PANEL_PNG") {
            f.tick(0.5);
            let mut c = crate::render::canvas::Canvas::new(f.scene.w, f.scene.h);
            f.scene.draw(&mut c);
            crate::render::png_out::write(&c, 3, &std::path::Path::new(&dir).join("level-up-offer.png")).unwrap();
            f.finish();
            let mut c = crate::render::canvas::Canvas::new(f.scene.w, f.scene.h);
            f.scene.draw(&mut c);
            crate::render::png_out::write(&c, 3, &std::path::Path::new(&dir).join("level-up-warrior.png")).unwrap();
        }
        f.finish();
        answer_the_question(&mut f);
        assert!(!toast(&f).contains("subir"), "once a day: {}", toast(&f));
    }

    #[test]
    fn not_now_keeps_the_offer_away_for_7_days_at_that_level() {
        let mut f = one_answer_from_moving_up();
        f.lesson.decline_level_up();
        answer_the_question(&mut f);
        assert_eq!(f.lesson.cards()["Anything to drink?"].box_index, 3);
        assert!(!toast(&f).contains("subir"), "declined today: {}", toast(&f));
        assert_eq!(f.lesson.level_offer(), None);
        let today = Local::now().date_naive();
        let declined = |f: &Fixture, days_ago: i64, level: &str| {
            let day = today - chrono::Duration::days(days_ago);
            f.lesson.history.set_meta(LEVEL_UP_DECLINED_KEY, &format!("{day} {level}")).unwrap();
            f.lesson.level_offer()
        };
        assert_eq!(declined(&f, LEVEL_UP_PAUSE_DAYS - 1, "PRE-A1"), None, "day 6: still away");
        assert_eq!(declined(&f, LEVEL_UP_PAUSE_DAYS, "PRE-A1"), Some("A1"), "day 7: back");
        assert_eq!(declined(&f, 0, "A1"), Some("A1"), "a \"not now\" at another level does not count here");
    }

    #[test]
    fn the_offer_melts_nothing() {
        let melt = |offered: bool| {
            let mut f = one_answer_from_moving_up();
            if !offered {
                f.lesson.decline_level_up();
            }
            f.scene.fires.clear();
            let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
            f.send(Input::Speech(SpeechEvent::Spoken { id }));
            let before = f.scene.snow.fill();
            f.send(Input::Speech(SpeechEvent::Heard { id, text: "Water.".into(), replay_seconds: 0.0 }));
            f.settle();
            assert_eq!(toast(&f).contains("subir"), offered);
            (before - f.scene.snow.fill(), f.lesson.combo())
        };
        let (with_offer, combo) = melt(true);
        let (without, plain_combo) = melt(false);
        assert!((with_offer - without).abs() < 1e-6, "offer {with_offer}, no offer {without}");
        assert_eq!(combo, plain_combo);
    }

    #[test]
    fn after_moving_up_the_lower_questions_keep_their_boxes_and_stay_in_rotation() {
        let mut f = one_answer_from_moving_up();
        answer_the_question(&mut f);
        let level = f.lesson.level_offer().unwrap().to_string();
        f.lesson.set_options(|o| o.max_level = level, &mut f.scene);
        assert_eq!(f.lesson.cards()["Anything to drink?"].box_index, 3);
        let ask = |&i: &usize| f.lesson.deck.phrases[i].ask.clone().unwrap();
        let asks: Vec<String> = f.lesson.questions().iter().map(ask).collect();
        assert!(asks.contains(&"Anything to drink?".to_string()), "{asks:?}");
        assert!(asks.contains(&"Where are you based?".to_string()), "{asks:?}");
        assert_eq!(f.lesson.level_offer(), None, "the A1 question is new: nothing to offer yet");
    }

    /// #360: a pre-A1 learner on the question exercise who picks a work topic
    /// gets questions from it, not the "no questions" toast.
    #[test]
    fn work_topics_have_questions_at_pre_a1_in_english() {
        let mut f = fixture(true);
        f.lesson.set_deck(Deck::builtin_for("en", Native::PtBr).unwrap(), &mut f.scene);
        f.lesson.set_options(
            |o| {
                o.exercise = Exercise::Questions;
                o.max_level = PRE_A1.into();
            },
            &mut f.scene,
        );
        for topic in ["trabalho", "tecnologia", "cibersegurança", "telefone"] {
            f.lesson.set_options(|o| o.topics = vec![topic.into()], &mut f.scene);
            assert!(!f.lesson.questions().is_empty(), "{topic} has no question at pre-A1");
        }
    }

    // ---------------------------------------------------------------- asking for help (#461)

    const ASSIST_DECK: &str = "language='en'\nnative='pt-BR'\ntitle='t'\nlanguage_name='inglês'\n\
         [[phrase]]\nsay='No, thanks.'\nmeaning='Não, obrigado.'\nsituation='Na loja.'\ntip='Só No soa seco.'\n\
         respelling='nôu, thénks.'\nask='Can I help you?'\npolished=\"No, thanks, I'm okay.\"\ntopic='compras'\nlevel='A1'";

    fn assist_fixture(src: &str, practice: Practice, exercise: Exercise) -> Fixture {
        let mut f = fixture_deck(src);
        f.lesson.set_options(|o| (o.practice, o.exercise) = (practice, exercise), &mut f.scene);
        f
    }

    fn cap(f: &Fixture) -> &Caption {
        f.scene.hud.caption.as_ref().expect("a caption")
    }

    /// Asks the next item and opens the mic; returns its job.
    fn ask(f: &mut Fixture) -> u64 {
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        id
    }

    fn hear(f: &mut Fixture, id: u64, text: &str) -> Vec<Job> {
        f.send(Input::Speech(SpeechEvent::Heard { id, text: text.into(), replay_seconds: 0.0 }))
    }

    fn think_time(jobs: &[Job]) -> f32 {
        jobs.iter()
            .find_map(|j| if let Job::Listen { plan, .. } = j { Some(plan.think) } else { None })
            .expect("a listen")
    }

    fn records(f: &Fixture) -> Vec<crate::store::history::AnswerRecord> {
        f.lesson.history.answers("en").unwrap()
    }

    #[test]
    fn saying_help_opens_the_card_says_the_phrase_and_listens_again() {
        for exercise in [Exercise::Phrases, Exercise::Questions] {
            let mut f = assist_fixture(ASSIST_DECK, Practice::Recall, exercise);
            let id = ask(&mut f);
            assert!(!cap(&f).segments.iter().any(|s| s.text() == "No, thanks."), "asked from memory");
            let (spoken, parts) = Fixture::speak_job(&hear(&mut f, id, "Help."));
            assert_eq!(parts.len(), 1);
            assert_eq!((parts[0].text.as_str(), parts[0].lang.as_str()), ("No, thanks.", "en"));
            let c = cap(&f);
            assert!(c.segments.iter().any(|s| s.is_target() && s.text() == "No, thanks."));
            assert_eq!(c.meaning, "Não, obrigado.");
            assert_eq!(c.respelling.as_deref(), Some("nôu, thénks."));
            assert_eq!(c.situation.as_deref(), Some("Na loja."));
            assert_eq!(c.tip.as_deref(), Some("Só No soa seco."));
            assert!(c.heard.is_none() && c.feedback.is_none(), "not judged");
            let jobs = f.send(Input::Speech(SpeechEvent::Spoken { id: spoken }));
            assert_eq!(think_time(&jobs), 11.0, "7 s, and 4 more to read the card");
            assert_eq!(cap(&f).status, Status::Listening);
            assert!(cap(&f).respelling.is_some(), "the card stays while the learner answers");
            assert!(records(&f).is_empty(), "nothing is recorded");
        }
    }

    #[test]
    fn help_uses_up_no_try() {
        let mut f = assist_fixture(ASSIST_DECK, Practice::Repeat, Exercise::Phrases);
        let mut id = ask(&mut f);
        for _ in 0..5 {
            id = Fixture::speak_job(&hear(&mut f, id, "I need help.")).0;
            f.send(Input::Speech(SpeechEvent::Spoken { id }));
        }
        hear(&mut f, id, "banana split");
        assert!(cap(&f).footer.starts_with("Tentativa 1/3"), "{}", cap(&f).footer);
        assert!(cap(&f).respelling.is_none(), "the result is not the card");
    }

    #[test]
    fn a_call_for_help_heard_with_a_small_slip_is_no_try_either() {
        for heard in ["I need the help.", "I need your help.", "Needy help."] {
            let mut f = assist_fixture(ASSIST_DECK, Practice::Recall, Exercise::Questions);
            let id = ask(&mut f);
            hear(&mut f, id, heard);
            assert!(cap(&f).respelling.is_some(), "{heard}: the card is open");
            assert!(records(&f).is_empty(), "{heard}: nothing is recorded");
        }
    }

    #[test]
    fn a_call_for_help_after_an_attempt_is_no_try_either() {
        for exercise in [Exercise::Phrases, Exercise::Questions] {
            let mut f = assist_fixture(ASSIST_DECK, Practice::Recall, exercise);
            let id = ask(&mut f);
            let (id, _) = Fixture::speak_job(&hear(&mut f, id, "Not and, I need help."));
            assert!(cap(&f).respelling.is_some(), "the card is open");
            assert!(records(&f).is_empty(), "nothing is recorded");
            f.send(Input::Speech(SpeechEvent::Spoken { id }));
            hear(&mut f, id, "No, thanks, I need help.");
            assert!(records(&f)[0].success, "a right answer wins over the call");
            assert_eq!(records(&f)[0].how.try_number, 1);
        }
    }

    #[test]
    fn the_help_key_works_with_the_microphone_off() {
        let mut f = fixture(false);
        f.lesson.set_deck(Deck::parse(ASSIST_DECK).unwrap(), &mut f.scene);
        ask(&mut f);
        assert!(cap(&f).footer.contains("Ctrl+Alt+H"), "{}", cap(&f).footer);
        let (id, _) = Fixture::speak_job(&f.send(Input::Assist));
        assert!(cap(&f).respelling.is_some());
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        assert_eq!(cap(&f).status, Status::Confirm);
        f.send(Input::Primary);
        assert_eq!(records(&f).len(), 1);
        assert_eq!(records(&f)[0].how.try_number, 1);
    }

    #[test]
    fn the_help_key_closes_the_open_mic_and_its_late_result_is_ignored() {
        let mut f = assist_fixture(ASSIST_DECK, Practice::Repeat, Exercise::Phrases);
        let id = ask(&mut f);
        let jobs = f.send(Input::Assist);
        assert_eq!(jobs[0], Job::StopListening);
        Fixture::speak_job(&jobs);
        assert!(hear(&mut f, id, "banana split").is_empty());
        assert!(records(&f).is_empty() && cap(&f).respelling.is_some());
    }

    #[test]
    fn the_help_key_waits_for_the_voice_and_for_an_answer_being_judged() {
        let mut f = assist_fixture(ASSIST_DECK, Practice::Repeat, Exercise::Phrases);
        assert!(f.send(Input::Assist).is_empty(), "nothing is being asked");
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        assert!(f.send(Input::Assist).is_empty(), "the phrase is being read");
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        f.send(Input::Speech(SpeechEvent::Thinking { id, onset_ms: None, cut_in: false }));
        assert!(f.send(Input::Assist).is_empty(), "an answer was said");
        hear(&mut f, id, "No, thanks.");
        assert_eq!(cap(&f).status, Status::Passed);
        assert!(f.send(Input::Assist).is_empty(), "it is over");
    }

    #[test]
    fn the_help_key_works_after_a_miss_and_after_two_silences() {
        let mut f = assist_fixture(ASSIST_DECK, Practice::Recall, Exercise::Phrases);
        let id = ask(&mut f);
        hear(&mut f, id, "banana split");
        let (id, _) = Fixture::speak_job(&f.send(Input::Assist));
        assert!(cap(&f).respelling.is_some());
        assert!(f.tick(RETRY_PAUSE + 0.2).is_empty(), "the pause it cut short does not replay it again");
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        hear(&mut f, id, "No, thanks.");
        assert!(!records(&f)[1].how.assisted, "the miss had already shown the answer");
        assert_eq!(records(&f)[1].how.try_number, 2);

        let mut f = assist_fixture(ASSIST_DECK, Practice::Repeat, Exercise::Phrases);
        let id = ask(&mut f);
        for _ in 0..2 {
            f.send(Input::Speech(SpeechEvent::NoSpeech { id }));
        }
        assert_eq!(cap(&f).status, Status::Silent);
        assert!(cap(&f).footer.contains("Ctrl+Alt+H"));
        Fixture::speak_job(&f.send(Input::Assist));
        assert!(f.tick(WAIT_USER + 1.0).is_empty() && !f.lesson.is_idle(), "the countdown is over");
    }

    #[test]
    fn the_card_keeps_its_time_when_the_first_silence_opens_the_mic_again() {
        let mut f = assist_fixture(ASSIST_DECK, Practice::Repeat, Exercise::Phrases);
        let id = ask(&mut f);
        let (id, _) = Fixture::speak_job(&hear(&mut f, id, "Help"));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        let jobs = f.send(Input::Speech(SpeechEvent::NoSpeech { id }));
        assert_eq!(think_time(&jobs), 11.0);
        assert!(cap(&f).respelling.is_some());
    }

    #[test]
    fn an_answer_that_holds_the_help_phrase_is_judged_as_an_answer() {
        let deck = ASSIST_DECK.replace("say='No, thanks.'", "say='Can you help me?'").replace("polished=", "#");
        let deck = deck.replace("#\"No, thanks, I'm okay.\"\n", "");
        for (heard, passed) in [("Can you help me?", true), ("Help me.", false)] {
            let mut f = assist_fixture(&deck, Practice::Repeat, Exercise::Phrases);
            let id = ask(&mut f);
            hear(&mut f, id, heard);
            assert_eq!(records(&f).len(), 1, "{heard}: judged");
            assert_eq!(records(&f)[0].success, passed, "{heard}");
        }
    }

    #[test]
    fn a_phrase_without_a_respelling_shows_the_rest() {
        let deck = ASSIST_DECK.replace("respelling='nôu, thénks.'\n", "");
        let mut f = assist_fixture(&deck, Practice::Repeat, Exercise::Phrases);
        let id = ask(&mut f);
        hear(&mut f, id, "Help");
        let c = cap(&f);
        assert!(c.respelling.is_none() && c.situation.is_some() && c.tip.is_some());
    }

    #[test]
    fn the_respelling_is_never_shown_for_another_tier_nor_without_the_voice() {
        let mut f = assist_fixture(ASSIST_DECK, Practice::Repeat, Exercise::Phrases);
        f.lesson.set_options(|o| o.answer = Answer::Polished, &mut f.scene);
        let id = ask(&mut f);
        hear(&mut f, id, "Help");
        assert!(cap(&f).respelling.is_none(), "it is written for `say`");

        let mut f = assist_fixture(ASSIST_DECK, Practice::Repeat, Exercise::Phrases);
        let id = ask(&mut f);
        let (id, _) = Fixture::speak_job(&hear(&mut f, id, "Help"));
        f.send(Input::Speech(SpeechEvent::Failed { id, error: "no voice".into() }));
        assert!(cap(&f).respelling.is_none() && cap(&f).situation.is_some());
    }

    /// The box of the one question after a first-try pass, with or without help.
    fn box_after(practice: Practice, asks_for_help: bool) -> (u8, bool) {
        let mut f = assist_fixture(ASSIST_DECK, practice, Exercise::Questions);
        let before = Attempt {
            at: Local::now() - chrono::Duration::days(9),
            language: "en".into(),
            say: "No, thanks.".into(),
            meaning: String::new(),
            heard: String::new(),
            score: 1.0,
            success: true,
        };
        let how = Answered {
            exercise: Exercise::Questions,
            ask: Some("Can I help you?".into()),
            tier: Some(Answer::Complete),
            mode: Some(Mode::Repeat),
            ..Answered::default()
        };
        f.lesson.history.record_answer(&before, &how).unwrap();
        let mut id = ask(&mut f);
        if asks_for_help {
            id = Fixture::speak_job(&hear(&mut f, id, "Help")).0;
            f.send(Input::Speech(SpeechEvent::Spoken { id }));
        }
        hear(&mut f, id, "No, thanks.");
        assert_eq!(cap(&f).status, Status::Passed);
        (f.lesson.cards()["Can I help you?"].box_index, records(&f).last().unwrap().how.assisted)
    }

    #[test]
    fn a_question_passed_after_help_keeps_its_box_when_the_answer_was_hidden() {
        assert_eq!(box_after(Practice::Recall, false), (2, false), "from memory it climbs");
        assert_eq!(box_after(Practice::Recall, true), (1, true), "help showed the answer");
        assert_eq!(box_after(Practice::Repeat, true), (2, false), "the answer was on screen all along");
    }

    /// Two silences, then the hotkey asks again; returns the new listen.
    fn ask_again_after_silence(f: &mut Fixture, id: u64) -> u64 {
        for _ in 0..2 {
            f.send(Input::Speech(SpeechEvent::NoSpeech { id }));
        }
        f.tick(1.0);
        let (id, _) = Fixture::speak_job(&f.send(Input::Primary));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        id
    }

    #[test]
    fn a_hidden_answer_shown_after_two_silences_is_not_a_clean_pass() {
        for (practice, assisted) in [(Practice::Recall, true), (Practice::Repeat, false)] {
            let mut f = assist_fixture(ASSIST_DECK, practice, Exercise::Questions);
            let id = ask(&mut f);
            let id = ask_again_after_silence(&mut f, id);
            hear(&mut f, id, "No, thanks.");
            assert_eq!(cap(&f).status, Status::Passed);
            let how = &records(&f)[0].how;
            assert_eq!((how.assisted, how.try_number), (assisted, 1), "{practice:?}");
        }
        // After a miss the answer was already on screen, and the miss says so.
        let mut f = assist_fixture(ASSIST_DECK, Practice::Recall, Exercise::Questions);
        let id = ask(&mut f);
        hear(&mut f, id, "banana split");
        let (id, _) = Fixture::speak_job(&f.tick(RETRY_PAUSE + 0.2));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        let id = ask_again_after_silence(&mut f, id);
        hear(&mut f, id, "No, thanks.");
        assert!(records(&f).iter().all(|r| !r.how.assisted));
    }

    #[test]
    fn a_dialogue_turn_asked_again_after_two_silences_is_not_a_clean_one() {
        let mut f = dialogue_fixture(&[10, 9, 7]);
        let (id, _) = Fixture::speak_job(&next(&mut f));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        let id = ask_again_after_silence(&mut f, id);
        hear(&mut f, id, "Brazil.");
        assert_eq!(f.lesson.cards()["Where are you from?"].box_index, 3, "the box is kept");
        play_turn(&mut f, true);
        next(&mut f);
        assert_eq!(toast(&f), "Diálogo concluído. Ele volta para você treinar de novo.");
    }

    #[test]
    fn asking_twice_still_counts_as_help_and_the_next_item_starts_clean() {
        let mut f = assist_fixture(ASSIST_DECK, Practice::Recall, Exercise::Phrases);
        let mut id = ask(&mut f);
        for _ in 0..2 {
            id = Fixture::speak_job(&hear(&mut f, id, "Help")).0;
            f.send(Input::Speech(SpeechEvent::Spoken { id }));
        }
        hear(&mut f, id, "No, thanks.");
        f.finish();
        let id = ask(&mut f);
        hear(&mut f, id, "No, thanks.");
        let assisted: Vec<bool> = records(&f).iter().map(|r| r.how.assisted).collect();
        assert_eq!(assisted, [true, false]);
    }

    #[test]
    fn a_dialogue_turn_passed_after_help_is_not_a_clean_one() {
        let mut f = dialogue_fixture(&[10, 9, 7]);
        let (id, _) = Fixture::speak_job(&next(&mut f));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        let (id, _) = Fixture::speak_job(&hear(&mut f, id, "I need help."));
        f.send(Input::Speech(SpeechEvent::Spoken { id }));
        hear(&mut f, id, "Brazil.");
        assert_eq!(f.lesson.cards()["Where are you from?"].box_index, 3, "the box is kept");
        play_turn(&mut f, true);
        next(&mut f);
        assert_eq!(toast(&f), "Diálogo concluído. Ele volta para você treinar de novo.");
        let log = f.lesson.history.dialogue_log("en").unwrap();
        assert_eq!((log[0].success, log[0].try_number), (true, 2), "like a turn that needed a retry");
    }

    #[test]
    fn the_help_key_is_named_only_where_it_reaches_the_app() {
        let mut f = assist_fixture(ASSIST_DECK, Practice::Repeat, Exercise::Phrases);
        f.lesson.set_options(|o| o.assist_hotkey = None, &mut f.scene);
        ask(&mut f);
        assert_eq!(cap(&f).footer, "Terminou? Ctrl+Alt+M · Esc: cancelar");
    }
}
