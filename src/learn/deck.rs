//! Phrase decks: TOML data, built-in for `en`, `es` and `nl` (pt-BR cues) and
//! `pt-BR` (English cues), overridable by dropping `<lang>.toml` into the
//! config `decks/` folder. The hand-curated ones are a folder per language
//! (`decks/<lang>/`), one file per theme.
//!
//! Phrases are real situations, not vocabulary drills: each has a topic, a
//! situation in the learner's own language, accepted variants and an
//! optional practical tip. A deck is written for one native language; a
//! translation overlay (`decks/i18n/<deck>.<native>.toml`, keyed by `say`)
//! brings it to another, and phrases it does not translate are left out.
//! A phrase may come in three tiers: `short` (the quickest way to say it),
//! `say` (the complete one) and `polished` (the most courteous one).

use super::cue::{self, Segment};
use super::dialogue::{self, Dialogue, MIN_TURNS};
use super::pack;
use crate::lang::{Native, T};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// One deck out of a folder under `decks/`: `deck.toml` (header and tips),
/// then a file of phrases per theme, joined in the order listed. A new theme
/// file must be listed here.
macro_rules! themed {
    ($dir:literal: $($theme:literal),+ $(,)?) => {
        concat!(
            include_str!(concat!("../../decks/", $dir, "/deck.toml")),
            $("\n", include_str!(concat!("../../decks/", $dir, "/", $theme, ".toml"))),+
        )
    };
}

/// The hand-curated decks, one folder per language.
const EN: &str = themed!("en":
    "work", "tech", "job-interview", "security", "travel", "restaurant", "shopping", "health", "social", "phone",
    "emergency",
    "first-contact", "routine-and-transport", "health-and-social", "home-and-paperwork", "slang-and-small-talk",
);
pub(crate) const ES: &str = themed!("es":
    "work", "travel", "restaurant", "shopping", "health", "social", "phone", "emergency",
    "first-contact", "routine-and-transport", "health-and-social", "home-and-paperwork", "slang-and-small-talk",
);
const NL: &str = themed!("nl":
    "work", "travel", "restaurant", "shopping", "phone", "emergency",
    "first-contact", "routine-and-transport", "health-and-social", "home-and-paperwork",
);
const PT: &str = themed!("pt":
    "phone", "health", "emergency", "social", "shopping", "restaurant", "travel",
    "first-contact", "routine-and-transport", "health-and-social", "home-and-paperwork", "slang-and-small-talk",
);
/// `decks/es` for English speakers, theme by theme.
const ES_EN: &str = themed!("i18n/es.en":
    "work", "travel", "restaurant", "shopping", "health", "social", "phone", "emergency",
    "first-contact", "routine-and-transport", "health-and-social", "home-and-paperwork", "slang-and-small-talk",
);
/// `decks/nl` for English speakers, theme by theme.
const NL_EN: &str = themed!("i18n/nl.en":
    "work", "travel", "restaurant", "shopping", "phone", "emergency",
    "first-contact", "routine-and-transport", "health-and-social", "home-and-paperwork",
);

/// Built-in decks per language: hand-curated phrases, the first words and
/// chunks (`<lang>.basics.toml`), then the phrases ported from Lexicaster
/// (`scripts/port-lexicaster.mjs`). Duplicates keep the first.
const BUILTIN: &[(&str, &[&str])] = &[
    ("en", &[EN, include_str!("../../decks/en.basics.toml"), include_str!("../../decks/en.lexicaster.toml")]),
    ("es", &[ES, include_str!("../../decks/es.basics.toml"), include_str!("../../decks/es.lexicaster.toml")]),
    ("nl", &[NL, include_str!("../../decks/nl.basics.toml")]),
    ("pt-BR", &[PT, include_str!("../../decks/pt.basics.toml")]),
];

/// Answer tiers and levels for the generated decks, hand-curated and keyed by
/// `say` (`<lang>.lexicaster.tiers.toml`), so regenerating a deck never loses
/// them. The generator only knows one level a unit; the phrase's own is here.
const TIERS: &[(&str, &str)] = &[
    ("en", include_str!("../../decks/en.lexicaster.tiers.toml")),
    ("es", include_str!("../../decks/es.lexicaster.tiers.toml")),
];

/// Built-in translations: (deck language, native, overlays keyed by `say`).
/// The Lexicaster ports have none yet, so English speakers don't get them.
const TRANSLATIONS: &[(&str, Native, &[&str])] = &[
    ("es", Native::En, &[ES_EN, include_str!("../../decks/i18n/es.basics.en.toml")]),
    ("nl", Native::En, &[NL_EN, include_str!("../../decks/i18n/nl.basics.en.toml")]),
];

/// CEFR levels, easiest first. Pre-A1 (CEFR Companion Volume, 2020) is the
/// learner who knows nothing yet: isolated words and set expressions.
pub const LEVELS: &[&str] = &[PRE_A1, "A1", "A2", "B1", "B2", "C1", "C2"];
pub const PRE_A1: &str = "PRE-A1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeckFile {
    language: String,
    native: String,
    title: String,
    /// Language name in the native language ("inglês"), used in recall prompts.
    #[serde(default)]
    language_name: Option<String>,
    #[serde(default)]
    default_cue: Option<String>,
    #[serde(rename = "phrase", default)]
    phrases: Vec<PhraseFile>,
    /// General tips (false friends, pronunciation, culture) for the warrior.
    #[serde(rename = "tip", default)]
    tips: Vec<TipFile>,
    /// Scripted exchanges built from question families (#445).
    #[serde(rename = "dialogue", default)]
    dialogues: Vec<DialogueFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DialogueFile {
    id: String,
    topic: String,
    situation: String,
    turns: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PhraseFile {
    say: String,
    #[serde(default)]
    cue: Option<String>,
    #[serde(default)]
    meaning: Option<String>,
    #[serde(default)]
    situation: Option<String>,
    #[serde(default)]
    topic: Option<String>,
    #[serde(default)]
    accept: Vec<String>,
    /// Shortest natural way to say it ("Mute!"); `say` is the complete one.
    #[serde(default)]
    short: Option<String>,
    /// Most courteous way to say it.
    #[serde(default)]
    polished: Option<String>,
    #[serde(default)]
    tip: Option<String>,
    /// How `say` sounds, written in the spelling of the deck's native (#461).
    #[serde(default)]
    respelling: Option<String>,
    /// CEFR level (A1..C2).
    #[serde(default)]
    level: Option<String>,
    /// The question someone asks that this phrase answers, in the target
    /// language (#220). Never translated.
    #[serde(default)]
    ask: Option<String>,
    /// Ties one situation's rungs across levels (#220): ASCII, kebab-case.
    #[serde(default)]
    family: Option<String>,
    /// Wordings this `ask` shipped with before, so their answers keep counting (#331).
    #[serde(default)]
    former_asks: Vec<String>,
    /// Why this curated phrase may go past its level's word caps (#628).
    /// Built-in decks only: a learner's lesson set with it is refused.
    #[serde(default)]
    oversize: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TipFile {
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TiersFile {
    #[serde(rename = "tier", default)]
    tiers: Vec<TierFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TierFile {
    say: String,
    #[serde(default)]
    short: Option<String>,
    #[serde(default)]
    polished: Option<String>,
    /// CEFR level of this phrase, in place of the unit's level in the generated deck.
    #[serde(default)]
    level: Option<String>,
    /// How `say` sounds, in the spelling of the deck's native (#666).
    #[serde(default)]
    respelling: Option<String>,
}

/// Same phrase once case, accents and punctuation go.
fn same_key(s: &str) -> String {
    crate::speech::matcher::normalize(s).join(" ")
}

/// Trimmed short and polished tiers; a tier equal to a lower one collapses.
fn clean_tiers(say: &str, short: Option<String>, polished: Option<String>) -> (Option<String>, Option<String>) {
    let tier = |t: Option<String>, below: &[Option<&str>]| {
        t.map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty() && below.iter().flatten().all(|b| same_key(b) != same_key(t)))
    };
    let short = tier(short, &[Some(say)]);
    let polished = tier(polished, &[Some(say), short.as_deref()]);
    (short, polished)
}

/// A deck's text in another native language, keyed by the phrase's `say`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OverlayFile {
    language: String,
    native: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    language_name: Option<String>,
    #[serde(default)]
    default_cue: Option<String>,
    #[serde(rename = "phrase", default)]
    phrases: Vec<OverlayPhrase>,
    #[serde(rename = "tip", default)]
    tips: Vec<TipFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OverlayPhrase {
    say: String,
    meaning: String,
    #[serde(default)]
    situation: Option<String>,
    #[serde(default)]
    tip: Option<String>,
    /// For this native; the deck's own never crosses over (#461).
    #[serde(default)]
    respelling: Option<String>,
    #[serde(default)]
    cue: Option<String>,
}

/// A topic and what it holds at a level: every item, for the phrase
/// exercise, and the items with an `ask`, for the question exercise (#372).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopicCount {
    pub key: String,
    pub phrases: usize,
    pub questions: usize,
    /// For a topic from one of the learner's sets, the set's name as it
    /// reads, without the mark (#651); None for the deck's own topics.
    pub set: Option<String>,
}

/// A topic and what each level holds of it on its own, in `LEVELS` order:
/// phrases and questions, as in `TopicCount` (#376).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopicLevels {
    pub key: String,
    pub at: Vec<(usize, usize)>,
}

/// The cue a phrase gets without its own: the situation then "Say:", or the
/// deck's default ("Repeat: {}").
fn derived_cue(native: Native, situation: Option<&str>, default_cue: Option<&str>, ask: bool) -> String {
    match (situation, default_cue) {
        // A phrase that answers a question plays the question first (#220).
        (Some(s), _) if ask => format!("{s} {{?}} {} {{}}", T::CueSay.get(native)),
        (None, _) if ask => format!("{{?}} {} {{}}", T::CueSay.get(native)),
        (Some(s), _) => format!("{s} {} {{}}", T::CueSay.get(native)),
        (None, Some(d)) => d.to_string(),
        (None, None) => format!("{} {{}}", T::CueRepeat.get(native)),
    }
}

pub const DEFAULT_TOPIC: &str = "geral";

/// Where a phrase says the learner's first name (#340): "I'm {name}.".
pub const NAME_SLOT: &str = "{name}";

/// A deck text with a placeholder other than [`NAME_SLOT`] is a typo the
/// learner would see as written ("{nome}"), so it fails the deck.
fn check_placeholders(text: &str) -> Result<()> {
    if text.replace(NAME_SLOT, "").contains(['{', '}']) {
        bail!("unknown placeholder in {text:?}: only {NAME_SLOT} is filled in");
    }
    Ok(())
}

/// Which answer the learner practices: every tier shown, or a single one.
/// A tier is `Short`, `Complete` or `Polished`; `All` only picks what is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Answer {
    #[default]
    #[serde(alias = "todas")]
    All,
    #[serde(alias = "curta")]
    Short,
    #[serde(alias = "completa")]
    Complete,
    #[serde(alias = "polida")]
    Polished,
}

impl Answer {
    pub const CHOICES: [Answer; 4] = [Answer::All, Answer::Short, Answer::Complete, Answer::Polished];

    pub fn label(self, native: Native) -> &'static str {
        match self {
            Answer::All => T::AnswerAll,
            Answer::Short => T::AnswerShort,
            Answer::Complete => T::AnswerComplete,
            Answer::Polished => T::AnswerPolished,
        }
        .get(native)
    }
}

#[derive(Debug, Clone)]
pub struct Phrase {
    /// What the learner must say, in the target language.
    pub say: String,
    /// Other answers that also count ("Can you…" vs "Could you…"), as complete.
    pub accept: Vec<String>,
    /// Shorter tier; None when the deck has none (or it equals `say`).
    pub short: Option<String>,
    /// Politer tier; None when the deck has none (or it equals another tier).
    pub polished: Option<String>,
    /// Native-language meaning (shown in captions and the daily summary).
    pub meaning: String,
    /// Real-life context in the native language ("Você entrou na call…").
    pub situation: Option<String>,
    /// Lowercase topic, e.g. "trabalho", "viagem".
    pub topic: String,
    /// Repeat-mode cue: native + target segments, read aloud with matching voices.
    pub cue: Vec<Segment>,
    /// Optional pronunciation / usage tip the warrior can give.
    pub tip: Option<String>,
    /// Roughly how `say` sounds, in the learner's own spelling: shown on the
    /// help card only, always with the audio (#461).
    pub respelling: Option<String>,
    /// CEFR level, when the deck says (A1..C2).
    pub level: Option<String>,
    /// The question this phrase answers, in the target language (#220):
    /// only phrases with one are asked in the question-and-answer exercise.
    pub ask: Option<String>,
    /// The situation this phrase is one rung of, across levels (#220).
    pub family: Option<String>,
    /// Earlier wordings of `ask`: answers recorded under them still count
    /// for this question (#331). Never shown or spoken.
    pub former_asks: Vec<String>,
    /// The learner's name, when this phrase was filled with it (#340): its
    /// words are never scored, so a misheard name fails nothing.
    pub learner_name: Option<String>,
    /// The id of the learner's lesson set this phrase came from (#619);
    /// None for the deck's own phrases.
    pub set: Option<String>,
    /// Why this curated phrase is exempt from its level's word caps (#628).
    pub oversize: Option<String>,
}

impl Phrase {
    /// A minimal phrase (custom decks built in code, tests).
    pub fn new(say: &str, meaning: &str) -> Phrase {
        Phrase {
            say: say.to_string(),
            accept: Vec::new(),
            short: None,
            polished: None,
            meaning: meaning.to_string(),
            situation: None,
            topic: DEFAULT_TOPIC.to_string(),
            cue: vec![Segment::Target(say.to_string())],
            tip: None,
            respelling: None,
            level: None,
            ask: None,
            family: None,
            former_asks: Vec::new(),
            learner_name: None,
            set: None,
            oversize: None,
        }
    }

    /// Every answer that counts with its tier, shortest tier first (so a tie
    /// in scoring goes to the higher tier). Accepted variants count as complete.
    pub fn answers(&self) -> Vec<(Answer, &str)> {
        let short = self.short.as_deref().map(|s| (Answer::Short, s));
        let polished = self.polished.as_deref().map(|s| (Answer::Polished, s));
        short
            .into_iter()
            .chain(std::iter::once((Answer::Complete, self.say.as_str())))
            .chain(self.accept.iter().map(|a| (Answer::Complete, a.as_str())))
            .chain(polished)
            .collect()
    }

    /// The options of a choice question in `language` ("AWS, Azure or Google
    /// Cloud?" → AWS, Azure, Google Cloud), or none when the ask offers no
    /// choice (#350).
    pub fn choices(&self, language: &str) -> Vec<String> {
        let Some(ask) = &self.ask else { return Vec::new() };
        let or = crate::speech::matcher::choice_word(language);
        let ask = ask.trim().trim_start_matches('¿').trim_end_matches(['?', '.', '!']);
        let between = format!(" {or} ");
        if !ask.contains(between.as_str()) {
            // A comma alone ("Hi, is this Alex?") offers no choice.
            return Vec::new();
        }
        let mut options: Vec<String> = ask
            .split(',')
            .flat_map(|part| part.split(between.as_str()))
            .map(|o| o.trim())
            .map(|o| o.strip_prefix(&format!("{or} ")).unwrap_or(o).to_string())
            .filter(|o| !o.is_empty())
            .collect();
        if options.len() < 2 {
            return Vec::new();
        }
        // The first piece carries the question's lead ("Is your English
        // basic"): keep only as many words as the shortest other option.
        let words = options[1..].iter().map(|o| o.split_whitespace().count()).min().unwrap_or(1);
        let first: Vec<&str> = options[0].split_whitespace().collect();
        options[0] = first[first.len().saturating_sub(words)..].join(" ");
        options
    }

    /// The distinct tiers this phrase has: short, complete, polished.
    pub fn tiers(&self) -> Vec<(Answer, &str)> {
        self.answers().into_iter().filter(|(t, s)| *t != Answer::Complete || *s == self.say).collect()
    }

    /// The tier the learner is asked for; a missing tier falls back to `say`,
    /// and `All` asks for the complete one (the others are shown beside it).
    pub fn shown(&self, answer: Answer) -> &str {
        let tier = match answer {
            Answer::Short => self.short.as_deref(),
            Answer::Polished => self.polished.as_deref(),
            Answer::All | Answer::Complete => None,
        };
        tier.unwrap_or(&self.say)
    }

    /// The repeat cue with the asked tier in place of the complete phrase.
    pub fn cue_for(&self, answer: Answer) -> Vec<Segment> {
        let shown = self.shown(answer);
        self.cue
            .iter()
            .map(|s| match s {
                Segment::Target(t) if *t == self.say => Segment::Target(shown.to_string()),
                other => other.clone(),
            })
            .collect()
    }

    /// With `All`: the other tiers, labeled ("curta: Mute!"), to show under
    /// the cue (which holds the complete one). Nothing for a single tier.
    pub fn alternatives(&self, answer: Answer, native: Native) -> Vec<String> {
        if answer != Answer::All {
            return Vec::new();
        }
        self.tiers()
            .into_iter()
            .filter(|(t, _)| *t != Answer::Complete)
            .map(|(t, s)| format!("{}: {s}", t.label(native)))
            .collect()
    }

    /// Every text of this phrase that may hold [`NAME_SLOT`] (not the cue,
    /// which is built from them).
    fn texts_mut(&mut self) -> impl Iterator<Item = &mut String> {
        std::iter::once(&mut self.say)
            .chain(&mut self.short)
            .chain(&mut self.polished)
            .chain(&mut self.accept)
            .chain(std::iter::once(&mut self.meaning))
            .chain(&mut self.situation)
            .chain(&mut self.tip)
            .chain(&mut self.respelling)
            .chain(&mut self.ask)
            .chain(&mut self.former_asks)
            .chain(self.cue.iter_mut().map(|s| match s {
                Segment::Native(t) | Segment::Target(t) => t,
            }))
    }

    /// True when the phrase needs the learner's name: it says, asks or shows
    /// [`NAME_SLOT`] somewhere (#340).
    pub fn uses_learner_name(&self) -> bool {
        self.clone().texts_mut().any(|t| t.contains(NAME_SLOT))
    }

    /// Recall-mode cue: the situation and meaning, but not the answer.
    pub fn recall_cue(&self, language_name: &str, native: Native) -> Vec<Segment> {
        let mut out = Vec::new();
        if let Some(s) = &self.situation {
            out.push(Segment::Native(s.clone()));
        }
        out.push(Segment::Native(T::RecallAsk.fill(native, &[&language_name, &self.meaning])));
        out
    }
}

#[derive(Debug, Clone)]
pub struct Deck {
    pub language: String,
    pub native: String,
    pub title: String,
    pub language_name: String,
    pub phrases: Vec<Phrase>,
    pub tips: Vec<String>,
    /// Checked against the phrases once the deck's sources are merged.
    pub dialogues: Vec<Dialogue>,
    /// The learner's lesson sets added on top (#619), in load order: what a
    /// set lesson's `Phrase::set` names, and what the New lessons card shows (#622).
    pub sets: Vec<SetInfo>,
    /// Sets the learner turned off in the panel (#623, `disabled_sets`), and
    /// their lessons, kept aside: never practiced, still counted.
    pub sets_off: Vec<SetInfo>,
    pub set_aside: Vec<Phrase>,
}

/// A lesson set added to the deck: its id and the title the learner gave it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetInfo {
    pub id: String,
    pub title: String,
}

/// `[[dialogue]]` entries as written: an id, a topic, a situation and at
/// least [`MIN_TURNS`] families. Whether the families exist is checked on the
/// whole deck ([`dialogue::check`]), since they may live in another source.
fn parse_dialogues(raw: Vec<DialogueFile>) -> Result<Vec<Dialogue>> {
    let mut ids = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(raw.len());
    for d in raw {
        let id = d.id.trim().to_string();
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
            bail!("dialogue {id:?}: use lowercase ASCII and '-' for its id");
        }
        if !ids.insert(id.clone()) {
            bail!("dialogue {id:?} is declared twice");
        }
        let turns: Vec<String> = d.turns.iter().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
        if turns.len() < MIN_TURNS {
            bail!("dialogue {id:?} has {} turn(s); a dialogue needs at least {MIN_TURNS}", turns.len());
        }
        if d.situation.trim().is_empty() {
            bail!("dialogue {id:?} has an empty `situation`");
        }
        out.push(Dialogue { id, topic: d.topic.trim().to_lowercase(), situation: d.situation, turns });
    }
    Ok(out)
}

impl Deck {
    pub fn parse(src: &str) -> Result<Deck> {
        let file: DeckFile = toml::from_str(src).context("invalid deck TOML")?;
        if file.language.trim().is_empty() {
            bail!("deck `language` must not be empty");
        }
        if file.phrases.is_empty() {
            bail!("deck {:?} has no [[phrase]] entries", file.title);
        }
        // Custom decks may name any native; their cue words fall back to pt-BR.
        let native = Native::parse(&file.native).unwrap_or_default();
        let mut phrases = Vec::with_capacity(file.phrases.len());
        let mut asked = std::collections::HashSet::new();
        for (i, p) in file.phrases.into_iter().enumerate() {
            let say = p.say.trim().to_string();
            if say.is_empty() {
                bail!("phrase #{} has an empty `say`", i + 1);
            }
            let ask = p.ask.map(|a| a.trim().to_string()).filter(|a| !a.is_empty());
            if let Some(a) = &ask
                && !asked.insert(same_key(a))
            {
                bail!("phrase #{} ({say:?}) asks {a:?}, which another phrase already asks", i + 1);
            }
            let oversize = match p.oversize.map(|r| r.trim().to_string()) {
                Some(r) if r.is_empty() => {
                    bail!("phrase #{} ({say:?}) has an empty `oversize`: say why it is long", i + 1)
                }
                other => other,
            };
            let family = p.family.map(|f| f.trim().to_string()).filter(|f| !f.is_empty());
            if let Some(f) = &family
                && !f.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            {
                bail!("phrase #{} ({say:?}) has family {f:?}; use lowercase ASCII and '-'", i + 1);
            }
            let former_asks: Vec<String> =
                p.former_asks.into_iter().map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect();
            if ask.is_none() && !former_asks.is_empty() {
                bail!("phrase #{} ({say:?}) has `former_asks` but no `ask`", i + 1);
            }
            let cue_src = p.cue.unwrap_or_else(|| {
                derived_cue(native, p.situation.as_deref(), file.default_cue.as_deref(), ask.is_some())
            });
            let cue = cue::parse_with(&cue_src, &say, ask.as_deref())
                .with_context(|| format!("phrase #{} ({say:?})", i + 1))?;
            let (short, polished) = clean_tiers(&say, p.short, p.polished);
            let texts = [Some(&say), short.as_ref(), polished.as_ref(), p.meaning.as_ref(), p.situation.as_ref()]
                .into_iter()
                .chain([p.tip.as_ref(), p.respelling.as_ref(), ask.as_ref()])
                .flatten()
                .chain(&p.accept)
                .chain(&former_asks);
            for t in texts {
                check_placeholders(t).with_context(|| format!("phrase #{} ({say:?})", i + 1))?;
            }
            // The name is never scored (#340): an answer that is only the name asks for nothing.
            for t in [Some(&say), short.as_ref(), polished.as_ref()].into_iter().flatten().chain(&p.accept) {
                if t.contains(NAME_SLOT) && same_key(&t.replace(NAME_SLOT, "")).is_empty() {
                    bail!("phrase #{} ({say:?}): {t:?} is only the name, which is never scored", i + 1);
                }
            }
            let topic = p.topic.map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty());
            let level = p.level.map(|l| l.trim().to_uppercase());
            if let Some(l) = &level
                && !LEVELS.contains(&l.as_str())
            {
                bail!("phrase #{} ({say:?}) has level {l:?}; use one of {LEVELS:?}", i + 1);
            }
            phrases.push(Phrase {
                meaning: p.meaning.unwrap_or_default(),
                accept: p.accept.into_iter().map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect(),
                short,
                polished,
                situation: p.situation,
                topic: topic.unwrap_or_else(|| DEFAULT_TOPIC.to_string()),
                say,
                cue,
                tip: p.tip,
                respelling: p.respelling.map(|r| r.trim().to_string()).filter(|r| !r.is_empty()),
                level,
                ask,
                family,
                former_asks,
                learner_name: None,
                set: None,
                oversize,
            });
        }
        let language_name = file.language_name.unwrap_or_else(|| file.language.clone());
        let tips = file.tips.into_iter().map(|t| t.text).collect();
        let dialogues = parse_dialogues(file.dialogues)?;
        Ok(Deck {
            language: file.language,
            native: file.native,
            title: file.title,
            language_name,
            phrases,
            tips,
            dialogues,
            sets: Vec::new(),
            sets_off: Vec::new(),
            set_aside: Vec::new(),
        })
    }

    /// This deck with the sets in `off` (by id) turned off (#623): their
    /// lessons move to [`Deck::set_aside`], out of every lesson.
    pub fn turning_off(mut self, off: &[String]) -> Deck {
        let is_off = |set: &Option<String>| set.as_ref().is_some_and(|id| off.contains(id));
        let (aside, kept) = std::mem::take(&mut self.phrases).into_iter().partition(|p| is_off(&p.set));
        self.phrases = kept;
        self.set_aside = aside;
        let (sets_off, sets) = std::mem::take(&mut self.sets).into_iter().partition(|s| off.contains(&s.id));
        self.sets = sets;
        self.sets_off = sets_off;
        self
    }

    /// This deck for a learner called `name` (#340): [`NAME_SLOT`] becomes
    /// the name everywhere it appears, so what is shown, spoken, judged and
    /// recorded agree. With no name, the phrases that need one are left out
    /// (never shown with an empty slot).
    pub fn with_learner_name(mut self, name: &str) -> Deck {
        let name = name.trim();
        if name.is_empty() {
            self.phrases.retain(|p| !p.uses_learner_name());
            return self;
        }
        for p in self.phrases.iter_mut().filter(|p| p.uses_learner_name()) {
            for t in p.texts_mut() {
                *t = t.replace(NAME_SLOT, name);
            }
            p.learner_name = Some(name.to_string());
        }
        self
    }

    pub fn builtin(language: &str) -> Option<Deck> {
        let (_, sources) = BUILTIN.iter().find(|(l, _)| *l == language)?;
        let mut decks = sources.iter().map(|src| Deck::parse(src).expect("built-in deck must be valid"));
        let mut deck = decks.next()?;
        for more in decks {
            deck.merge(more);
        }
        if let Some((_, overlay)) = TIERS.iter().find(|(l, _)| *l == language) {
            deck.apply_tiers(overlay).expect("built-in tier overlay must match its deck");
        }
        dialogue::check(&deck.dialogues, &deck.phrases).expect("built-in dialogues must match their deck");
        Some(deck)
    }

    pub fn builtin_languages() -> &'static [&'static str] {
        &["en", "es", "nl", "pt-BR"]
    }

    /// The built-in deck for `language` in the learner's `native` language:
    /// as written, or through its built-in translation. None when there is
    /// no such deck or no translation for that native.
    pub fn builtin_for(language: &str, native: Native) -> Option<Deck> {
        let deck = Deck::builtin(language)?;
        deck.localize(native, &builtin_overlays(language, native)).ok()
    }

    /// Built-in languages there is something to learn in for this native
    /// (written for it or translated), never the native itself.
    pub fn languages_for(native: Native) -> Vec<&'static str> {
        Deck::builtin_languages()
            .iter()
            .copied()
            .filter(|l| !native.is(l))
            .filter(|l| {
                let written = BUILTIN.iter().find(|(b, _)| b == l).and_then(|(_, s)| s.first());
                written.is_some_and(|src| Deck::parse(src).is_ok_and(|d| Native::parse(&d.native) == Some(native)))
                    || TRANSLATIONS.iter().any(|(b, n, _)| b == l && *n == native)
            })
            .collect()
    }

    /// This deck in `native`: unchanged when written for it; otherwise the
    /// overlays give each phrase its meaning, situation, tip and cue, and a
    /// phrase they leave out is dropped (never shown half translated). An
    /// overlay entry for a phrase the deck doesn't have is an error: it went
    /// stale when the deck changed.
    pub fn localize(mut self, native: Native, overlays: &[&str]) -> Result<Deck> {
        if Native::parse(&self.native) == Some(native) {
            return Ok(self);
        }
        if overlays.is_empty() {
            bail!("deck {:?} is for {} speakers and has no {} translation", self.language, self.native, native.code());
        }
        let deck_keys: std::collections::HashSet<String> = self.phrases.iter().map(|p| same_key(&p.say)).collect();
        let mut by_say: std::collections::HashMap<String, (OverlayPhrase, Option<String>)> = Default::default();
        let mut tips = Vec::new();
        let (mut title, mut language_name) = (None, None);
        for (n, src) in overlays.iter().enumerate() {
            let file: OverlayFile = toml::from_str(src).with_context(|| format!("invalid translation #{}", n + 1))?;
            if file.language != self.language || Native::parse(&file.native) != Some(native) {
                bail!(
                    "translation #{} is {} -> {}, the deck needs {} -> {}",
                    n + 1,
                    file.native,
                    file.language,
                    native.code(),
                    self.language
                );
            }
            title = title.or(file.title);
            language_name = language_name.or(file.language_name);
            tips.extend(file.tips.into_iter().map(|t| t.text));
            for p in file.phrases {
                let k = same_key(&p.say);
                if !deck_keys.contains(&k) {
                    bail!("translation of {:?} matches no phrase in the {} deck (stale?)", p.say, self.language);
                }
                if p.meaning.trim().is_empty() {
                    bail!("translation of {:?} has an empty `meaning`", p.say);
                }
                let say = p.say.clone();
                if by_say.insert(k, (p, file.default_cue.clone())).is_some() {
                    bail!("{say:?} is translated twice");
                }
            }
        }
        let mut phrases = Vec::new();
        for mut p in std::mem::take(&mut self.phrases) {
            let Some((t, default_cue)) = by_say.remove(&same_key(&p.say)) else { continue };
            let src = t.cue.unwrap_or_else(|| {
                derived_cue(native, t.situation.as_deref(), default_cue.as_deref(), p.ask.is_some())
            });
            p.cue = cue::parse_with(&src, &p.say, p.ask.as_deref())
                .with_context(|| format!("translated cue of {:?}", p.say))?;
            p.meaning = t.meaning;
            p.situation = t.situation;
            p.tip = t.tip;
            // Written for one native's spelling: never the deck's own (#461).
            p.respelling = t.respelling.map(|r| r.trim().to_string()).filter(|r| !r.is_empty());
            phrases.push(p);
        }
        self.phrases = phrases;
        self.tips = tips;
        // A dialogue's situation is written for the deck's native and overlays
        // don't translate it yet: never shown half translated.
        self.dialogues.clear();
        self.native = native.code().to_string();
        self.title = title.unwrap_or(self.title);
        self.language_name = language_name.unwrap_or_else(|| crate::lang::text::language_name(native, &self.language));
        Ok(self)
    }

    /// Sets the short / polished tiers, and the level and respelling when the
    /// entry has them, from an overlay (`[[tier]]` entries keyed by `say`,
    /// compared ignoring case and punctuation). An entry whose `say` is not in
    /// the deck is an error: a stale overlay must not go unnoticed.
    pub fn apply_tiers(&mut self, src: &str) -> Result<()> {
        let file: TiersFile = toml::from_str(src).context("invalid tier overlay TOML")?;
        for t in file.tiers {
            let key = same_key(&t.say);
            let Some(p) = self.phrases.iter_mut().find(|p| same_key(&p.say) == key) else {
                bail!("tier overlay entry {:?} matches no phrase in the deck (stale overlay?)", t.say);
            };
            (p.short, p.polished) = clean_tiers(&p.say, t.short, t.polished);
            if let Some(r) = t.respelling.map(|r| r.trim().to_string()).filter(|r| !r.is_empty()) {
                p.respelling = Some(r);
            }
            if let Some(level) = t.level {
                let level = level.trim().to_uppercase();
                if !LEVELS.contains(&level.as_str()) {
                    bail!("tier overlay entry {:?} has level {level:?}; use one of {LEVELS:?}", t.say);
                }
                p.level = Some(level);
            }
        }
        Ok(())
    }

    /// Appends phrases and tips from `other`, skipping phrases already present
    /// (compared ignoring case, accents and punctuation).
    pub fn merge(&mut self, other: Deck) {
        let mut seen: std::collections::HashSet<String> = self.phrases.iter().map(|p| same_key(&p.say)).collect();
        for p in other.phrases {
            if seen.insert(same_key(&p.say)) {
                self.phrases.push(p);
            }
        }
        self.tips.extend(other.tips);
        let ids: std::collections::HashSet<String> = self.dialogues.iter().map(|d| d.id.clone()).collect();
        self.dialogues.extend(other.dialogues.into_iter().filter(|d| !ids.contains(&d.id)));
    }

    /// Phrases at or below `max_level` (unleveled phrases always count) and in
    /// one of `topics` (empty = every topic). Returns indices into `phrases`.
    pub fn selection(&self, topics: &[String], max_level: &str) -> Vec<usize> {
        let max = LEVELS.iter().position(|l| *l == max_level).unwrap_or(LEVELS.len() - 1);
        (0..self.phrases.len())
            .filter(|&i| {
                let p = &self.phrases[i];
                // Unleveled phrases count at every level but pre-A1, where
                // someone who knows nothing must not get full phrases.
                let level_ok = match p.level.as_deref().and_then(|l| LEVELS.iter().position(|x| *x == l)) {
                    Some(l) => l <= max,
                    None => max_level != PRE_A1,
                };
                level_ok && (topics.is_empty() || topics.contains(&p.topic))
            })
            .collect()
    }

    /// The deck for `language` in the learner's `native` language. A custom
    /// `<decks_dir>/<language>.toml` wins over the built-in deck; one written
    /// for another native is translated by `<decks_dir>/i18n/<language>.<native>.toml`.
    /// The learner's lesson sets in `<decks_dir>/packs/` are then added on top
    /// (#619); a set that cannot load is logged and left out, never an error.
    pub fn load(language: &str, native: Native, decks_dir: &Path) -> Result<Deck> {
        let mut deck = Deck::load_base(language, native, decks_dir)?;
        for report in pack::apply(&mut deck, native, &decks_dir.join(pack::DIR)) {
            for f in &report.findings {
                eprintln!("lesson set {}: {f}", report.file.display());
            }
            if !report.loaded {
                eprintln!("lesson set {}: not loaded", report.file.display());
            }
        }
        Ok(deck)
    }

    /// [`Deck::load`] before the learner's lesson sets (`<decks_dir>/packs/`)
    /// are added on top.
    pub fn load_base(language: &str, native: Native, decks_dir: &Path) -> Result<Deck> {
        if native.is(language) {
            bail!("{language:?} is your own language: choose another one to learn");
        }
        let custom = decks_dir.join(format!("{language}.toml"));
        let read = |p: &Path| std::fs::read_to_string(p).with_context(|| format!("reading {}", p.display()));
        if custom.exists() {
            let deck = Deck::parse(&read(&custom)?).with_context(|| format!("in {}", custom.display()))?;
            dialogue::check(&deck.dialogues, &deck.phrases).with_context(|| format!("in {}", custom.display()))?;
            let overlay = decks_dir.join("i18n").join(format!("{language}.{}.toml", native.code()));
            let overlays = if overlay.exists() { vec![read(&overlay)?] } else { Vec::new() };
            let refs: Vec<&str> = overlays.iter().map(String::as_str).collect();
            return deck.localize(native, &refs).with_context(|| format!("in {}", custom.display()));
        }
        let Some(deck) = Deck::builtin(language) else {
            bail!(
                "no deck for language {language:?}: built-in decks are {:?}, or create {}",
                Deck::builtin_languages(),
                custom.display()
            );
        };
        deck.localize(native, &builtin_overlays(language, native))
    }

    /// The title of the lesson set `id`, when it is one of this deck's.
    pub fn set_title(&self, id: &str) -> Option<&str> {
        self.sets.iter().find(|s| s.id == id).map(|s| s.title.as_str())
    }

    /// The set a topic comes from, as it reads without the mark (#651): its
    /// title, then the topic when the set has more than one. None for a
    /// topic of the deck's own.
    pub fn set_label(&self, topic: &str) -> Option<String> {
        let id = self.phrases.iter().find(|p| p.topic == topic).and_then(|p| p.set.as_deref())?;
        let title = self.set_title(id)?;
        let mut topics = self.phrases.iter().filter(|p| p.set.as_deref() == Some(id)).map(|p| &p.topic);
        let first = topics.next();
        let several = topics.any(|t| Some(t) != first);
        Some(if several { format!("{title} · {topic}") } else { title.to_string() })
    }

    /// A topic as every place names it: a set's with the mark and the set's
    /// name ("★ Plantão de SRE"), any other as `text::topic` reads it.
    pub fn topic_name(&self, native: Native, topic: &str) -> String {
        self.set_label(topic).map_or_else(|| crate::lang::text::topic(native, topic), |l| crate::lang::text::mine(&l))
    }

    /// Topics with something to practice at `max_level`, in deck order.
    pub fn topics_at(&self, max_level: &str) -> Vec<String> {
        self.topic_counts(max_level).into_iter().map(|t| t.key).collect()
    }

    /// Each topic with something at `max_level` and what it holds there, in
    /// deck order: what the panel's topic checklist shows.
    pub fn topic_counts(&self, max_level: &str) -> Vec<TopicCount> {
        let mut out: Vec<TopicCount> = Vec::new();
        for i in self.selection(&[], max_level) {
            let p = &self.phrases[i];
            let at = match out.iter().position(|t| t.key == p.topic) {
                Some(at) => at,
                None => {
                    let set = self.set_label(&p.topic);
                    out.push(TopicCount { key: p.topic.clone(), phrases: 0, questions: 0, set });
                    out.len() - 1
                }
            };
            out[at].phrases += 1;
            out[at].questions += usize::from(p.ask.is_some());
        }
        out
    }

    /// Each topic and what every level adds to it, in deck order. An item
    /// without a level counts at A1, the first level `selection` lets it in.
    pub fn topic_levels(&self) -> Vec<TopicLevels> {
        let mut out: Vec<TopicLevels> = Vec::new();
        for p in &self.phrases {
            let level = p.level.as_deref().and_then(|l| LEVELS.iter().position(|x| *x == l)).unwrap_or(1);
            let at = match out.iter().position(|t| t.key == p.topic) {
                Some(at) => at,
                None => {
                    out.push(TopicLevels { key: p.topic.clone(), at: vec![(0, 0); LEVELS.len()] });
                    out.len() - 1
                }
            };
            out[at].at[level].0 += 1;
            out[at].at[level].1 += usize::from(p.ask.is_some());
        }
        out
    }

    /// Topics in first-seen order.
    pub fn topics(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for p in &self.phrases {
            if !out.contains(&p.topic) {
                out.push(p.topic.clone());
            }
        }
        out
    }
}

fn builtin_overlays(language: &str, native: Native) -> Vec<&'static str> {
    TRANSLATIONS
        .iter()
        .filter(|(l, n, _)| *l == language && *n == native)
        .flat_map(|(_, _, o)| o.iter().copied())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learn::limits;
    use std::collections::{BTreeMap, HashSet};

    const HEAD: &str = "language='en'\nnative='pt-BR'\ntitle='t'\n";
    /// Built-in decks written for pt-BR speakers.
    const PT_BR_DECKS: &[&str] = &["en", "es", "nl"];
    const ES_HEAD: &str = "language='es'\nnative='pt-BR'\ntitle='t'\n";
    const ES_EN: &str = "language='es'\nnative='en'\ntitle='Spanish'\nlanguage_name='Spanish'\n";

    #[test]
    fn an_overlay_brings_a_deck_to_english_speakers_and_drops_what_it_does_not_translate() {
        let deck = Deck::parse(&format!(
            "{ES_HEAD}language_name='espanhol'\n[[tip]]\ntext='Falso amigo: polvo.'\n\
             [[phrase]]\nsay='Hola.'\nmeaning='Olá.'\nsituation='Você entra na loja.'\ntip='O h é mudo.'\n\
             [[phrase]]\nsay='La cuenta.'\nmeaning='A conta.'\nsituation='Você terminou de jantar.'\n\
             [[phrase]]\nsay='Gracias.'\nmeaning='Obrigado.'\ntip='Dica só em português.'"
        ))
        .unwrap();
        let overlay = format!(
            "{ES_EN}[[tip]]\ntext='False friend: embarazada.'\n\
             [[phrase]]\nsay='hola'\nmeaning='Hello.'\nsituation='You walk into a shop.'\ntip='The h is silent.'\n\
             [[phrase]]\nsay='Gracias.'\nmeaning='Thank you.'"
        );
        let d = deck.localize(Native::En, &[&overlay]).unwrap();
        assert_eq!(d.native, "en");
        assert_eq!(d.language_name, "Spanish");
        assert_eq!(d.tips, vec!["False friend: embarazada."], "the deck's own tips are for pt-BR speakers");
        let says: Vec<&str> = d.phrases.iter().map(|p| p.say.as_str()).collect();
        assert_eq!(says, vec!["Hola.", "Gracias."], "no translation, no phrase");
        let hola = &d.phrases[0];
        assert_eq!((hola.meaning.as_str(), hola.tip.as_deref()), ("Hello.", Some("The h is silent.")));
        assert_eq!(
            hola.cue,
            vec![Segment::Native("You walk into a shop. Say:".into()), Segment::Target("Hola.".into())]
        );
        let gracias = &d.phrases[1];
        assert_eq!(gracias.tip, None, "a tip left untranslated is not shown in Portuguese");
        assert_eq!(gracias.cue[0], Segment::Native("Repeat:".into()));
    }

    #[test]
    fn a_stale_or_doubled_overlay_entry_is_an_error() {
        let deck = Deck::parse(&format!("{ES_HEAD}[[phrase]]\nsay='Hola.'\nmeaning='Olá.'")).unwrap();
        let stale = format!("{ES_EN}[[phrase]]\nsay='Adiós.'\nmeaning='Bye.'");
        let err = format!("{:#}", deck.clone().localize(Native::En, &[&stale]).unwrap_err());
        assert!(err.contains("Adiós") && err.contains("stale"), "{err}");
        let twice = format!("{ES_EN}[[phrase]]\nsay='Hola.'\nmeaning='Hi.'");
        assert!(deck.clone().localize(Native::En, &[&twice, &twice]).is_err());
        let wrong_pair = "language='en'\nnative='en'\n[[phrase]]\nsay='Hola.'\nmeaning='Hi.'";
        assert!(deck.clone().localize(Native::En, &[wrong_pair]).is_err(), "an overlay for another deck");
        let typo = format!("{ES_EN}[[phrase]]\nsay='Hola.'\nmeening='Hi.'");
        assert!(deck.clone().localize(Native::En, &[&typo]).is_err(), "unknown fields are not ignored");
        let err = format!("{:#}", deck.clone().localize(Native::En, &[]).unwrap_err());
        assert!(err.contains("no en translation"), "{err}");
        assert_eq!(deck.localize(Native::PtBr, &[]).unwrap().phrases[0].meaning, "Olá.", "already in pt-BR");
    }

    #[test]
    fn english_speakers_get_the_whole_curated_spanish_deck_in_english() {
        let pt = Deck::builtin("es").unwrap();
        let en = Deck::builtin_for("es", Native::En).unwrap();
        let curated = Deck::parse(ES).unwrap().phrases.len()
            + Deck::parse(include_str!("../../decks/es.basics.toml")).unwrap().phrases.len();
        assert_eq!(en.phrases.len(), curated, "es.toml and es.basics are fully translated; Lexicaster is not");
        assert!(en.phrases.len() < pt.phrases.len());
        assert!(en.tips.len() >= 10, "tips for English speakers");
        assert_eq!(en.language_name, "Spanish");
        for p in &en.phrases {
            assert!(p.situation.is_some(), "{:?} has no situation", p.say);
            assert!(p.cue.iter().any(|s| matches!(s, Segment::Native(t) if t.ends_with("Say:"))), "{:?}", p.say);
            let text =
                format!("{} {:?} {:?} {:?}", p.meaning, p.situation, p.tip, p.alternatives(Answer::All, Native::En));
            assert!(crate::render::font::supports(&text), "{text}");
        }
        for t in &en.tips {
            assert!(crate::render::font::supports(t), "{t}");
        }
        let pre = en.selection(&[], PRE_A1);
        assert!(pre.len() >= 40, "an English beginner has {} first items", pre.len());
        let first = crate::learn::path::ordered(&en.phrases, &en.selection(&[], "C2"))[0];
        assert_eq!(crate::learn::path::Stage::of(&en.phrases[first]), crate::learn::path::Stage::Words);
    }

    /// #588: every Dutch item and tip reaches English speakers, and the
    /// ladder climbs for them as it does for Brazilians.
    #[test]
    fn english_speakers_get_the_whole_dutch_deck_in_english() {
        let pt = Deck::builtin("nl").unwrap();
        let en = Deck::builtin_for("nl", Native::En).unwrap();
        assert_eq!((en.native.as_str(), en.language_name.as_str()), ("en", "Dutch"));
        assert_eq!(en.phrases.len(), pt.phrases.len(), "no Dutch phrase is dropped for English speakers");
        assert_eq!(en.tips.len(), pt.tips.len(), "every general tip is translated");
        for (e, p) in en.phrases.iter().zip(&pt.phrases) {
            assert_eq!(
                (e.say.as_str(), e.level.as_deref(), e.topic.as_str()),
                (p.say.as_str(), p.level.as_deref(), p.topic.as_str())
            );
            assert_ne!(e.meaning, p.meaning, "{:?} kept its Portuguese meaning", e.say);
            assert!(e.situation.is_some() && e.situation != p.situation, "{:?} has no English situation", e.say);
            assert_eq!(e.tip.is_some(), p.tip.is_some(), "{:?}: a tip lost or invented in translation", e.say);
            assert!(e.cue.iter().any(|s| matches!(s, Segment::Native(t) if t.ends_with("Say:"))), "{:?}", e.say);
            let text = format!("{} {:?} {:?}", e.meaning, e.situation, e.tip);
            assert!(crate::render::font::supports(&text), "{text}");
        }
        for t in &en.tips {
            assert!(crate::render::font::supports(t), "{t}");
        }
        for topic in CORE_TOPICS {
            for level in LADDER {
                let n = en.phrases.iter().filter(|p| p.topic == *topic && p.level.as_deref() == Some(level)).count();
                assert!(n >= RUNG_MIN, "nl for en: {topic} {level} has {n}");
            }
        }
        let first = crate::learn::path::ordered(&en.phrases, &en.selection(&[], "C2"))[0];
        assert_eq!(crate::learn::path::Stage::of(&en.phrases[first]), crate::learn::path::Stage::Words);
    }

    #[test]
    fn english_speakers_can_learn_brazilian_portuguese_from_single_words() {
        use crate::learn::path::Stage;
        let d = Deck::builtin_for("pt-BR", Native::En).unwrap();
        assert_eq!((d.language.as_str(), d.native.as_str()), ("pt-BR", "en"));
        assert!(d.phrases.len() >= 60, "{} items", d.phrases.len());
        let count = |st: Stage| d.phrases.iter().filter(|p| Stage::of(p) == st).count();
        assert!(count(Stage::Words) >= 40, "{} first words", count(Stage::Words));
        assert!(count(Stage::Chunks) >= 20, "{} short chunks", count(Stage::Chunks));
        assert!(count(Stage::Phrases) >= 40, "{} full phrases", count(Stage::Phrases));
        assert!(d.tips.len() >= 10, "tips for English speakers");
        let order = crate::learn::path::ordered(&d.phrases, &d.selection(&[], "C2"));
        assert_eq!(Stage::of(&d.phrases[order[0]]), Stage::Words, "the path starts with a word");
        for p in &d.phrases {
            assert!(p.situation.is_some() && !p.meaning.is_empty(), "{:?}", p.say);
            assert_ne!(p.topic, DEFAULT_TOPIC, "{:?} has no topic", p.say);
            assert!(crate::render::font::supports(&format!("{} {:?} {:?}", p.meaning, p.situation, p.tip)));
        }
        for topic in CORE_TOPICS {
            for level in [PRE_A1, "A1"] {
                let n = d.phrases.iter().filter(|p| p.topic == *topic && p.level.as_deref() == Some(level)).count();
                assert!(n >= RUNG_MIN, "pt-BR: {topic} {level} has {n}");
            }
        }
    }

    #[test]
    fn nobody_is_offered_their_own_language_or_a_deck_they_cannot_read() {
        assert_eq!(Deck::languages_for(Native::PtBr), vec!["en", "es", "nl"]);
        assert_eq!(Deck::languages_for(Native::En), vec!["es", "nl", "pt-BR"], "Dutch through its overlay (#588)");
        assert!(Deck::builtin_for("pt-BR", Native::PtBr).is_none());
        assert!(Deck::builtin_for("en", Native::En).is_none());
        let dir = tempfile::tempdir().unwrap();
        let err = format!("{:#}", Deck::load("en", Native::En, dir.path()).unwrap_err());
        assert!(err.contains("own language"), "{err}");
        assert!(Deck::load("pt", Native::PtBr, dir.path()).is_err());
    }

    #[test]
    fn portuguese_speakers_keep_the_same_decks_as_before() {
        for lang in PT_BR_DECKS {
            let dir = tempfile::tempdir().unwrap();
            let loaded = Deck::load(lang, Native::PtBr, dir.path()).unwrap();
            let raw = Deck::builtin(lang).unwrap();
            assert_eq!(loaded.phrases.len(), raw.phrases.len());
            assert_eq!(loaded.tips, raw.tips);
            assert!(loaded.phrases.iter().zip(&raw.phrases).all(|(a, b)| a.meaning == b.meaning && a.cue == b.cue));
            assert!(loaded.phrases.iter().any(|p| p.cue.iter().any(|s| s.text().ends_with("Diga:"))));
        }
    }

    #[test]
    fn a_custom_deck_is_translated_by_its_own_overlay() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("es.toml"), format!("{ES_HEAD}[[phrase]]\nsay='Hola.'\nmeaning='Olá.'"))
            .unwrap();
        let err = format!("{:#}", Deck::load("es", Native::En, dir.path()).unwrap_err());
        assert!(err.contains("no en translation"), "{err}");
        std::fs::create_dir(dir.path().join("i18n")).unwrap();
        std::fs::write(dir.path().join("i18n/es.en.toml"), format!("{ES_EN}[[phrase]]\nsay='Hola.'\nmeaning='Hi.'"))
            .unwrap();
        assert_eq!(Deck::load("es", Native::En, dir.path()).unwrap().phrases[0].meaning, "Hi.");
    }

    #[test]
    fn builtin_decks_are_rich_real_life_decks() {
        for lang in PT_BR_DECKS {
            let deck = Deck::builtin(lang).unwrap();
            assert_eq!(&deck.language, lang);
            assert_eq!(deck.native, "pt-BR");
            assert!(deck.phrases.len() >= 250, "{lang} deck too small: {}", deck.phrases.len());
            assert!(deck.topics().len() >= 10, "{lang} needs varied situations: {:?}", deck.topics());
            assert!(deck.tips.len() >= 10, "{lang} needs general tips");
            for p in &deck.phrases {
                assert!(p.cue.iter().any(Segment::is_target), "{:?} has no target", p.say);
                assert!(!p.meaning.is_empty(), "{:?} has no meaning", p.say);
                assert!(p.situation.is_some(), "{:?} has no real-life situation", p.say);
                assert_ne!(p.topic, DEFAULT_TOPIC, "{:?} has no topic", p.say);
            }
        }
    }

    #[test]
    fn builtin_decks_give_a_pre_a1_learner_words_and_set_expressions_only() {
        for lang in PT_BR_DECKS {
            let deck = Deck::builtin(lang).unwrap();
            let pre = deck.selection(&[], PRE_A1);
            assert!(pre.len() >= 60, "{lang}: only {} pre-A1 items", pre.len());
            for &i in &pre {
                let p = &deck.phrases[i];
                assert_eq!(p.level.as_deref(), Some(PRE_A1), "{lang}: {:?} is not pre-A1", p.say);
                assert!(p.say.split_whitespace().count() <= 3, "{lang}: {:?} is a full phrase", p.say);
                assert!(crate::render::font::supports(&format!("{} {}", p.say, p.meaning)), "{lang}: {:?}", p.say);
            }
        }
    }

    /// Topics that come back at every level, harder each time, the way a
    /// language app's units recur from section to section.
    const CORE_TOPICS: &[&str] =
        &["primeiros contatos", "trabalho", "restaurante", "viagem", "compras", "saúde e social"];
    /// Levels every core topic climbs through.
    const LADDER: &[&str] = &[PRE_A1, "A1", "A2", "B1"];
    /// Fewest items that make a rung.
    const RUNG_MIN: usize = 3;
    /// Rungs still missing in the built-in decks. Filling one means removing it
    /// here: the test fails while a filled rung is still listed. None are left.
    const LADDER_GAPS: &[(&str, &str)] = &[];

    #[test]
    fn core_topics_climb_every_level_from_pre_a1_to_b1() {
        for lang in PT_BR_DECKS {
            let deck = Deck::builtin(lang).unwrap();
            for topic in CORE_TOPICS {
                for level in LADDER {
                    let n =
                        deck.phrases.iter().filter(|p| p.topic == *topic && p.level.as_deref() == Some(level)).count();
                    let pending = LADDER_GAPS.contains(&(topic, level));
                    if pending {
                        assert!(n < RUNG_MIN, "{lang}: {topic} {level} has {n} items now; take it off LADDER_GAPS");
                    } else {
                        assert!(n >= RUNG_MIN, "{lang}: {topic} {level} has {n} items, a rung needs {RUNG_MIN}");
                    }
                }
            }
        }
    }

    /// #448: work and tech questions keep climbing past A1, so the stand-up
    /// and the work dialogues have rungs to grow into.
    #[test]
    fn work_and_tech_have_questions_at_a2_and_b1() {
        let deck = Deck::builtin("en").unwrap();
        for topic in ["trabalho", "tecnologia"] {
            for level in ["A2", "B1"] {
                let n = deck
                    .phrases
                    .iter()
                    .filter(|p| p.ask.is_some() && p.topic == topic && p.level.as_deref() == Some(level))
                    .count();
                assert!(n >= RUNG_MIN, "{topic} {level} has {n} questions, a rung needs {RUNG_MIN}");
            }
        }
    }

    /// Fewest items a rung of the tech topic holds.
    const TECH_RUNG_MIN: usize = 8;

    /// The tech topic climbs the same ladder as the core ones. English only:
    /// the other decks have no tech theme yet.
    #[test]
    fn the_tech_topic_climbs_from_pre_a1_to_b1_in_english() {
        let deck = Deck::builtin("en").unwrap();
        let tech: Vec<&Phrase> = deck.phrases.iter().filter(|p| p.topic == "tecnologia").collect();
        for level in LADDER {
            let n = tech.iter().filter(|p| p.level.as_deref() == Some(*level)).count();
            assert!(n >= TECH_RUNG_MIN, "en: tecnologia {level} has {n} items, a rung needs {TECH_RUNG_MIN}");
        }
    }

    /// Fewest items a level of the security topic holds.
    const SECURITY_RUNG_MIN: usize = 4;

    /// The security topic runs from A1 to B1, in English only for now.
    #[test]
    fn the_security_topic_runs_from_a1_to_b1_in_english() {
        let deck = Deck::builtin("en").unwrap();
        let items: Vec<&Phrase> = deck.phrases.iter().filter(|p| p.topic == "cibersegurança").collect();
        for level in ["A1", "A2", "B1"] {
            let n = items.iter().filter(|p| p.level.as_deref() == Some(level)).count();
            assert!(n >= SECURITY_RUNG_MIN, "en: cibersegurança {level} has {n} items");
        }
    }

    /// #408: daily work and tech keep asking past pre-A1. At A1 each topic
    /// has its own questions, and a fragment answer stays a short answer: it is
    /// never also accepted as the complete one.
    #[test]
    fn work_and_tech_questions_go_on_at_a1_in_english() {
        let deck = Deck::builtin("en").unwrap();
        let plain = |s: &str| s.trim_end_matches(['.', '!', '?']).to_lowercase();
        for topic in ["trabalho", "tecnologia"] {
            let asked: Vec<&Phrase> = deck
                .phrases
                .iter()
                .filter(|p| p.topic == topic && p.level.as_deref() == Some("A1") && p.ask.is_some())
                .collect();
            assert!(asked.len() >= 3, "en: {topic} has {} A1 questions", asked.len());
            for p in asked {
                if let Some(short) = &p.short {
                    assert!(
                        !p.accept.iter().any(|a| plain(a) == plain(short)),
                        "{:?}: {short:?} is short, not complete",
                        p.say
                    );
                }
            }
        }
    }

    /// #304: a beginner who picks security or the phone starts with words
    /// and set expressions, as the path does everywhere else. Learners with
    /// no name saved still get a rung (one phone item greets by name).
    #[test]
    fn security_and_phone_start_at_pre_a1_in_english() {
        let deck = Deck::builtin("en").unwrap().with_learner_name("");
        for topic in ["cibersegurança", "telefone"] {
            let n = deck.phrases.iter().filter(|p| p.topic == topic && p.level.as_deref() == Some(PRE_A1)).count();
            assert!(n >= RUNG_MIN, "en: {topic} PRE-A1 has {n} items, a rung needs {RUNG_MIN}");
        }
    }

    /// Fewest items a level of the interview topic holds.
    const INTERVIEW_RUNG_MIN: usize = 6;

    /// The interview topic runs from A1 to B1 in English. Each item plays the
    /// interviewer's question in English, then asks for the answer.
    #[test]
    fn interview_items_play_the_question_in_english_then_ask_for_the_answer() {
        let deck = Deck::builtin("en").unwrap();
        let items: Vec<&Phrase> = deck.phrases.iter().filter(|p| p.topic == "entrevista").collect();
        for level in ["A1", "A2", "B1"] {
            let n = items.iter().filter(|p| p.level.as_deref() == Some(level)).count();
            assert!(n >= INTERVIEW_RUNG_MIN, "en: entrevista {level} has {n} items");
        }
        for p in items {
            let spoken: Vec<&str> = p.cue.iter().filter(|s| s.is_target()).map(|s| s.text()).collect();
            let ask = p.ask.as_deref().unwrap_or_else(|| panic!("{:?} has no `ask`", p.say));
            assert_eq!(spoken.len(), 2, "{:?}: the question, then the answer", p.say);
            assert_eq!(spoken[0], ask, "{:?}: the first English part is its `ask` (#220)", p.say);
            assert_eq!(spoken[1], p.say, "{:?}: the lesson ends asking for the answer", p.say);
        }
        let src = include_str!("../../decks/en/job-interview.toml");
        assert!(!src.contains("{{"), "interview cues play the question through {{?}}, never a second copy");
    }

    /// A learner who picks only the interview topic has enough questions at
    /// each early level to stay there a while (#267).
    #[test]
    fn interview_questions_fill_the_first_three_levels() {
        let deck = Deck::builtin("en").unwrap();
        for (level, min) in [(PRE_A1, 16), ("A1", 20), ("A2", 20)] {
            let n = deck
                .phrases
                .iter()
                .filter(|p| p.topic == "entrevista" && p.ask.is_some() && p.level.as_deref() == Some(level))
                .count();
            assert!(n >= min, "en: entrevista {level} has {n} questions, it needs {min}");
        }
    }

    /// A question is asked by one phrase only, across every file a deck joins.
    #[test]
    fn every_question_is_asked_by_one_phrase_only() {
        for lang in Deck::builtin_languages() {
            let deck = Deck::builtin(lang).unwrap();
            let mut seen = std::collections::HashMap::new();
            for p in deck.phrases.iter().filter(|p| p.ask.is_some()) {
                let ask = p.ask.as_deref().unwrap();
                if let Some(other) = seen.insert(same_key(ask), &p.say) {
                    panic!("{lang}: {ask:?} is asked by {other:?} and {:?}", p.say);
                }
            }
        }
    }

    /// The rungs of a family: one topic, one phrase per level, no gap (#220).
    #[test]
    fn a_family_climbs_one_rung_per_level_in_one_topic() {
        for lang in Deck::builtin_languages() {
            let deck = Deck::builtin(lang).unwrap();
            let mut families: std::collections::BTreeMap<&str, Vec<&Phrase>> = Default::default();
            for p in &deck.phrases {
                if let Some(f) = &p.family {
                    families.entry(f).or_default().push(p);
                    assert!(p.ask.is_some(), "{lang}: {:?} is in family {f:?} but asks nothing", p.say);
                }
            }
            for (f, rungs) in families {
                assert!(rungs.iter().all(|p| p.topic == rungs[0].topic), "{lang}: {f} mixes topics");
                let mut at: Vec<usize> = rungs
                    .iter()
                    .map(|p| LEVELS.iter().position(|l| Some(*l) == p.level.as_deref()).expect("leveled"))
                    .collect();
                at.sort();
                let len = at.len();
                at.dedup();
                assert_eq!(at.len(), len, "{lang}: {f} has two rungs at one level");
                assert!(at.windows(2).all(|w| w[1] == w[0] + 1), "{lang}: {f} skips a level: {at:?}");
            }
        }
    }

    /// #245: one-word and set-expression answers sit where their mirror items
    /// are (`Card.`, `Downtown.`, `One moment, please.`), and the hotel check-in
    /// answer says something the clerk can use.
    #[test]
    fn re_leveled_answers_and_the_check_in_answer_load_as_reviewed() {
        let deck = Deck::builtin_for("en", Native::PtBr).unwrap();
        let level = |say: &str| deck.phrases.iter().find(|p| p.say == say).and_then(|p| p.level.clone());
        for say in ["Cash.", "Airport.", "Here you go.", "Card.", "Downtown."] {
            assert_eq!(level(say).as_deref(), Some(PRE_A1), "{say}");
        }
        let hotel = deck.phrases.iter().find(|p| p.say == "I have a reservation for two nights").unwrap();
        assert_eq!((hotel.level.as_deref(), hotel.family.as_deref()), (Some("A2"), Some("travel-hotel")));
        assert!(!deck.phrases.iter().any(|p| p.say.contains("under my name")));
    }

    /// #289: a pre-A1 learner can ask the interviewer to repeat or slow down,
    /// and "Sorry?" opens the A1 repeat request as its next rung.
    #[test]
    fn interview_repair_items_load_at_pre_a1_and_sorry_opens_the_repeat_family() {
        let deck = Deck::builtin_for("en", Native::PtBr).unwrap();
        for say in ["Sorry?", "Slower, please."] {
            let p = deck.phrases.iter().find(|p| p.say == say).unwrap_or_else(|| panic!("{say} is missing"));
            assert_eq!((p.topic.as_str(), p.level.as_deref()), ("entrevista", Some(PRE_A1)), "{say}");
            assert!(p.ask.is_some(), "{say} asks nothing");
        }
        let rungs: Vec<(&str, &str)> = deck
            .phrases
            .iter()
            .filter(|p| p.family.as_deref() == Some("interview-repeat"))
            .map(|p| (p.level.as_deref().unwrap_or(""), p.say.as_str()))
            .collect();
        assert_eq!(rungs, [(PRE_A1, "Sorry?"), ("A1", "Can you repeat that, please?")]);
    }

    /// #303: a beginner can say their time zone the way remote teams ask it,
    /// in a rung of its own: `interview-location` already has "Brazil." at pre-A1.
    #[test]
    fn time_zone_answer_loads_at_pre_a1_with_its_question() {
        let deck = Deck::builtin_for("en", Native::PtBr).unwrap();
        let p = deck.phrases.iter().find(|p| p.say == "GMT minus three.").expect("the time-zone answer is missing");
        assert_eq!((p.topic.as_str(), p.level.as_deref()), ("entrevista", Some(PRE_A1)));
        assert_eq!(p.ask.as_deref(), Some("What's your time zone?"));
        assert_eq!(p.family, None);
    }

    /// #290: a learner can answer an interviewer honestly, each answer to its
    /// own question: an honest no about a tool from pre-A1, and "I'm not
    /// sure." at A1, where Cambridge's A2 Key list puts "I'm (not) sure.".
    #[test]
    fn interview_honest_answers_load_with_their_question() {
        let deck = Deck::builtin_for("en", Native::PtBr).unwrap();
        for (say, ask, level) in
            [("No, not yet.", "Do you know Ansible?", PRE_A1), ("I'm not sure.", "What is a service mesh?", "A1")]
        {
            let p = deck.phrases.iter().find(|p| p.say == say).unwrap_or_else(|| panic!("{say} is missing"));
            assert_eq!((p.topic.as_str(), p.level.as_deref()), ("entrevista", Some(level)), "{say}");
            assert_eq!(p.ask.as_deref(), Some(ask), "{say}");
        }
    }

    /// #291: a pre-A1 learner can confirm who they are when the call opens and
    /// return the interviewer's goodbye, each to its own question.
    #[test]
    fn interview_call_opening_and_goodbye_load_at_pre_a1_with_their_question() {
        let deck = Deck::builtin_for("en", Native::PtBr).unwrap();
        for (say, ask) in [("Yes, that's me.", "Hi, is this {name}?"), ("Thanks, you too!", "Thanks, have a good day!")]
        {
            let p = deck.phrases.iter().find(|p| p.say == say).unwrap_or_else(|| panic!("{say} is missing"));
            assert_eq!((p.topic.as_str(), p.level.as_deref()), ("entrevista", Some(PRE_A1)), "{say}");
            assert_eq!(p.ask.as_deref(), Some(ask), "{say}");
        }
    }

    /// #302: when the interviewer says they can't hear you, an A1 learner
    /// says they were on mute.
    #[test]
    fn interview_mute_recovery_loads_at_a1_with_its_question() {
        let deck = Deck::builtin_for("en", Native::PtBr).unwrap();
        let say = "Sorry, I was on mute.";
        let p = deck.phrases.iter().find(|p| p.say == say).unwrap_or_else(|| panic!("{say} is missing"));
        assert_eq!((p.topic.as_str(), p.level.as_deref()), ("entrevista", Some("A1")));
        assert_eq!(p.ask.as_deref(), Some("I think you're on mute."), "short enough for A1 (#322)");
    }

    /// #301: the visa question climbs one rung per level, pre-A1 to B1, each a
    /// question the recruiter asks about moving for the job.
    #[test]
    fn interview_visa_family_climbs_from_pre_a1_to_b1() {
        let deck = Deck::builtin_for("en", Native::PtBr).unwrap();
        let rungs: Vec<_> = deck
            .phrases
            .iter()
            .filter(|p| p.family.as_deref() == Some("interview-visa"))
            .map(|p| (p.level.as_deref().unwrap_or(""), p.ask.as_deref().unwrap_or(""), p.topic.as_str()))
            .collect();
        assert_eq!(
            rungs,
            [
                (PRE_A1, "Do you need visa sponsorship?", "entrevista"),
                ("A1", "Do you have a work visa?", "entrevista"),
                ("A2", "Are you willing to relocate?", "entrevista"),
                ("B1", "How much time would you need to relocate?", "entrevista"),
            ]
        );
    }

    /// #312: a pre-A1 learner cannot work out "between jobs" from its words, so
    /// the question is the short one; the answers still teach the phrase.
    #[test]
    fn interview_work_status_question_is_short_at_pre_a1() {
        let deck = Deck::builtin_for("en", Native::PtBr).unwrap();
        let p = deck.phrases.iter().find(|p| p.say == "I'm working.").expect("the work status item");
        assert_eq!((p.level.as_deref(), p.ask.as_deref()), (Some(PRE_A1), Some("Are you working now?")));
        assert!(p.accept.iter().any(|a| a == "I'm between jobs."), "{:?}", p.accept);
    }

    /// #301: "Yes, I do." is the visa answer. "Yes, I need." (the error its tip
    /// names) and "Yes, please." must not pass: no bare "Yes." short, and the
    /// accept is "Yes, I'll need it." ("I'll" is one word that needs its "will").
    #[test]
    fn interview_visa_pre_a1_wants_the_auxiliary_not_any_yes() {
        use crate::speech::matcher::{BEGINNER_SLACK, score_any};
        let deck = Deck::builtin_for("en", Native::PtBr).unwrap();
        let p = deck.phrases.iter().find(|p| p.say == "Yes, I do.").expect("the visa item");
        let answers: Vec<&str> = p.answers().into_iter().map(|(_, a)| a).collect();
        let threshold = crate::config::settings::Settings::default().match_threshold;
        let passes = |heard: &str| score_any(&answers, &p.say, heard, BEGINNER_SLACK, "en").0.passed(threshold);
        for heard in ["Yes, I do.", "Yes, I'll need it.", "Yes, I will need it.", "Yes, I'll need visa sponsorship."] {
            assert!(passes(heard), "{heard} should pass");
        }
        for heard in ["Yes, I need.", "Yes, I need it.", "Yes, please.", "No, I don't.", "Yes.", "Yes, I will."] {
            assert!(!passes(heard), "{heard} should not pass");
        }
    }

    /// The topics with questions, each with at least three families climbing
    /// from pre-A1 to B1: in English restaurant and interview (#220), shopping,
    /// travel and first contact (#226); in Spanish and Portuguese, restaurant (#227).
    #[test]
    fn question_topics_each_have_three_families_from_pre_a1_to_b1() {
        let topics: &[(&str, &[&str])] = &[
            ("en", &["restaurante", "entrevista", "compras", "viagem", "primeiros contatos"]),
            ("es", &["restaurante"]),
            ("pt-BR", &["restaurante"]),
        ];
        for (lang, topics) in topics {
            let deck = Deck::builtin(lang).unwrap();
            for topic in *topics {
                let mut families: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
                for p in deck.phrases.iter().filter(|p| p.topic == *topic) {
                    if let (Some(f), Some(l)) = (&p.family, &p.level) {
                        families.entry(f).or_default().push(l);
                    }
                }
                let full = families.values().filter(|ls| ["PRE-A1", "A1", "A2", "B1"].iter().all(|l| ls.contains(l)));
                assert!(full.count() >= 3, "{lang} {topic}: {families:?}");
            }
        }
    }

    /// A phrase without a translation is dropped for that native, silently:
    /// every Spanish question must reach English speakers too (#227).
    #[test]
    fn every_spanish_question_has_its_english_translation() {
        let written = Deck::builtin("es").unwrap();
        let translated = Deck::builtin_for("es", Native::En).unwrap();
        for p in written.phrases.iter().filter(|p| p.ask.is_some()) {
            let q = translated.phrases.iter().find(|t| t.say == p.say);
            let q = q.unwrap_or_else(|| panic!("{:?} has no English overlay entry", p.say));
            assert_eq!(q.ask, p.ask, "{:?}: the question is never translated", p.say);
            assert!(q.meaning != p.meaning, "{:?}: its meaning is still the Portuguese one", p.say);
        }
    }

    /// An unleveled phrase passes every `max_level` but pre-A1, so one in a
    /// built-in deck reaches beginners it was never meant for. Custom decks
    /// may still leave the level out.
    #[test]
    fn every_builtin_phrase_has_a_level() {
        for lang in Deck::builtin_languages() {
            let deck = Deck::builtin(lang).unwrap();
            for p in &deck.phrases {
                assert!(p.level.is_some(), "{lang}: {:?} has no level", p.say);
            }
        }
    }

    /// The core topics keep climbing to B2 in English. Spanish stops at B1 for now.
    #[test]
    fn core_topics_reach_b2_in_english() {
        let deck = Deck::builtin("en").unwrap();
        for topic in CORE_TOPICS {
            let n = deck.phrases.iter().filter(|p| p.topic == *topic && p.level.as_deref() == Some("B2")).count();
            assert!(n >= RUNG_MIN, "en: {topic} B2 has {n} items, a rung needs {RUNG_MIN}");
        }
    }

    /// #324: an exact whisper hallucination is treated as silence, so an
    /// answer that is one could never count.
    #[test]
    fn no_builtin_answer_is_a_whisper_hallucination() {
        for lang in Deck::builtin_languages() {
            for p in Deck::builtin(lang).unwrap().phrases {
                for (_, a) in p.answers() {
                    assert!(!crate::speech::matcher::is_hallucination(a), "{lang}: {:?} answers with {a:?}", p.say);
                }
            }
        }
    }

    #[test]
    fn a_choice_ask_splits_into_its_options() {
        let ask = |a: &str| Phrase { ask: Some(a.into()), ..Phrase::new("x", "") };
        assert_eq!(ask("AWS, Azure or Google Cloud?").choices("en"), ["AWS", "Azure", "Google Cloud"]);
        assert_eq!(ask("Remote or in the office?").choices("en"), ["Remote", "in the office"]);
        assert_eq!(
            ask("Is your English basic, intermediate or advanced?").choices("en"),
            ["basic", "intermediate", "advanced"]
        );
        assert_eq!(ask("¿Con gas o sin gas?").choices("es"), ["Con gas", "sin gas"]);
        assert_eq!(ask("Vai querer suco, refrigerante ou vinho?").choices("pt-BR"), ["suco", "refrigerante", "vinho"]);
        assert!(ask("Where are you from?").choices("en").is_empty(), "no choice offered");
        assert!(ask("Can you share your screen, please?").choices("en").is_empty(), "a comma alone is no choice");
        assert!(ask("Hi, is this Alex?").choices("en").is_empty());
        assert!(Phrase::new("x", "").choices("en").is_empty(), "no ask at all");
    }

    /// #350, #368: no built-in answer may name two options or say the
    /// question's "or", or saying it would fail.
    #[test]
    fn no_builtin_answer_names_two_options() {
        let mut asks = 0;
        for lang in Deck::builtin_languages() {
            for p in Deck::builtin(lang).unwrap().phrases {
                let choices = p.choices(lang);
                if p.ask.as_deref().is_some_and(|a| a.contains(" or ") || a.contains(" o ") || a.contains(" ou ")) {
                    assert!(choices.len() >= 2, "{lang}: {:?} should offer a choice: {choices:?}", p.ask);
                    asks += 1;
                }
                for (_, a) in p.answers() {
                    let lists = crate::speech::matcher::lists_choices(a, &choices, lang);
                    assert!(!lists, "{lang}: {a:?} lists the options of {choices:?}");
                }
            }
        }
        assert!(asks >= 20, "the choice questions were found: {asks}");
    }

    #[test]
    fn builtin_decks_have_no_duplicate_phrases() {
        for lang in Deck::builtin_languages() {
            let deck = Deck::builtin(lang).unwrap();
            let mut seen = std::collections::HashSet::new();
            for p in &deck.phrases {
                let key = crate::speech::matcher::normalize(&p.say).join(" ");
                assert!(seen.insert(key), "duplicate {:?} in {lang}", p.say);
            }
        }
    }

    /// #331: a former wording leads to one question only, and never to a
    /// question that is still asked, or two questions would share a box.
    #[test]
    fn former_asks_belong_to_one_question_and_are_never_a_current_ask() {
        for lang in Deck::builtin_languages() {
            let deck = Deck::builtin(lang).unwrap();
            let current: std::collections::HashSet<&str> =
                deck.phrases.iter().filter_map(|p| p.ask.as_deref()).collect();
            let mut former = std::collections::HashSet::new();
            for p in &deck.phrases {
                for f in &p.former_asks {
                    assert!(!current.contains(f.as_str()), "{lang}: former ask {f:?} is still asked");
                    assert!(former.insert(f.as_str()), "{lang}: former ask {f:?} is on two questions");
                }
            }
        }
    }

    /// #331: the asks shortened by #312 and by the level caps (#322) keep
    /// the progress made under their old wording.
    /// #455: the learner is never cast as somebody else. Where the learner
    /// is named, the deck says `{name}`; a situation or tip never makes them
    /// "o Alex" or "a Maria" for the exercise.
    #[test]
    fn the_learner_is_never_given_a_made_up_name() {
        for lang in PT_BR_DECKS {
            let deck = Deck::builtin(lang).unwrap();
            for p in &deck.phrases {
                for text in p.situation.iter().chain(p.tip.iter()) {
                    let lower = text.to_lowercase();
                    let cast = ["você é o ", "você é a "].iter().any(|k| {
                        lower
                            .match_indices(k)
                            .any(|(i, _)| text[i + k.len()..].chars().next().is_some_and(char::is_uppercase))
                    });
                    assert!(!cast, "{lang}: {:?} casts the learner as someone else: {text:?}", p.say);
                }
            }
        }
    }

    #[test]
    fn the_learner_name_reaches_the_phone_screening() {
        let deck = Deck::builtin("en").unwrap().with_learner_name("Dana");
        let p = deck.phrases.iter().find(|p| p.say == "Yes, that's me.").expect("the phone screening");
        assert_eq!(p.ask.as_deref(), Some("Hi, is this Dana?"));
        assert_eq!(p.polished.as_deref(), Some("Yes, this is Dana."));
        let nameless = Deck::builtin("en").unwrap().with_learner_name("");
        assert!(nameless.phrases.iter().all(|p| p.say != "Yes, that's me."), "without a name it is left out");
    }

    #[test]
    fn the_shortened_asks_keep_their_old_wording() {
        let deck = Deck::builtin("en").unwrap();
        let pinned = [
            ("Is your English basic, intermediate or advanced?", "Basic, intermediate or advanced?"),
            ("Can you walk me through your last deployment?", "So, tell me about your..."),
            ("Are you working now, or between jobs?", "Are you working now?"),
            ("Would you like juice, soda, or wine?", "Would you like juice or soda?"),
            ("Hi, is this Alex?", "Hi, is this {name}?"),
        ];
        for (old, new) in pinned {
            let p = deck.phrases.iter().find(|p| p.former_asks.iter().any(|f| f == old));
            assert_eq!(p.and_then(|p| p.ask.as_deref()), Some(new), "{old:?}");
        }
        let total: usize = deck.phrases.iter().map(|p| p.former_asks.len()).sum();
        assert!(total >= 27, "27 asks were reworded by #312 and #322; only {total} are kept");
    }

    /// #332: a beginner is not told to claim a level they don't have; the
    /// other levels still count for whoever has them.
    #[test]
    fn a_beginner_answers_the_level_question_truthfully() {
        let deck = Deck::builtin("en").unwrap();
        let p = deck
            .phrases
            .iter()
            .find(|p| p.family.as_deref() == Some("interview-english") && p.level.as_deref() == Some(PRE_A1))
            .expect("the PRE-A1 rung of interview-english");
        assert_eq!(p.say, "Basic.");
        for other in ["Intermediate.", "Advanced."] {
            assert!(p.accept.iter().any(|a| a == other), "{other:?} still counts");
        }
    }

    /// #340: one phrase that greets the learner by name and asks them to
    /// introduce themselves, beside one that needs no name.
    const NAMED: &str = "language='en'\nnative='pt-BR'\ntitle='t'\n\
         [[phrase]]\nsay='Hello.'\nmeaning='Olá.'\nlevel='PRE-A1'\n\
         [[phrase]]\nask='Hi, {name}.'\nsay=\"I'm {name}.\"\npolished='My name is {name}.'\n\
         accept=['I am {name}.']\nmeaning='Sou {name}.'\nsituation='A entrevistadora chama você de {name}.'\n\
         tip='Diga só o primeiro nome, {name}.'\ntopic='entrevista'\nlevel='PRE-A1'\nfamily='interview-greeting'";

    #[test]
    fn the_learner_name_fills_every_text_it_appears_in() {
        let deck = Deck::parse(NAMED).unwrap().with_learner_name("Diego");
        let p = &deck.phrases[1];
        assert_eq!(p.ask.as_deref(), Some("Hi, Diego."));
        assert_eq!(p.say, "I'm Diego.");
        assert_eq!(p.polished.as_deref(), Some("My name is Diego."));
        assert_eq!(p.accept, vec!["I am Diego."]);
        assert_eq!(p.meaning, "Sou Diego.");
        assert_eq!(p.situation.as_deref(), Some("A entrevistadora chama você de Diego."));
        assert_eq!(p.tip.as_deref(), Some("Diga só o primeiro nome, Diego."));
        let cue: Vec<&str> = p.cue.iter().map(|s| s.text()).collect();
        assert!(cue.iter().all(|t| !t.contains("{name}")), "{cue:?}");
        assert!(cue.contains(&"Hi, Diego.") && cue.contains(&"I'm Diego."), "{cue:?}");
        assert_eq!(p.learner_name.as_deref(), Some("Diego"), "scoring knows which words are the name");
        assert_eq!(deck.phrases[0].learner_name, None);
    }

    #[test]
    fn without_a_name_the_phrases_that_need_one_are_left_out() {
        for blank in ["", "   "] {
            let deck = Deck::parse(NAMED).unwrap().with_learner_name(blank);
            let says: Vec<&str> = deck.phrases.iter().map(|p| p.say.as_str()).collect();
            assert_eq!(says, vec!["Hello."], "never shown with an empty slot");
        }
    }

    #[test]
    fn an_unknown_placeholder_or_a_name_alone_fails_the_deck() {
        for (field, bad) in [("say", "Hi, {nome}."), ("meaning", "Oi {user}."), ("tip", "Use {}.")] {
            let fields = [("say", "Hi."), ("meaning", "Oi."), ("tip", "Sorria.")];
            let lines: Vec<String> =
                fields.iter().map(|(k, v)| format!("{k}='{}'", if *k == field { bad } else { v })).collect();
            let toml = format!("{HEAD}[[phrase]]\n{}", lines.join("\n"));
            let err = format!("{:#}", Deck::parse(&toml).unwrap_err());
            assert!(err.contains("placeholder"), "{field} = {bad:?}: {err}");
        }
        // Once the name is not scored, a tier that is only the name asks for nothing.
        for tier in ["short", "polished"] {
            let toml = format!("{HEAD}[[phrase]]\nsay=\"I'm {{name}}.\"\nmeaning='Sou.'\n{tier}='{{name}}.'");
            let err = format!("{:#}", Deck::parse(&toml).unwrap_err());
            assert!(err.contains("only the name"), "{tier}: {err}");
        }
    }

    /// #340: the interview opens with the learner's name, both ways.
    #[test]
    fn a_beginner_is_greeted_by_name_and_introduces_themselves() {
        let deck = Deck::builtin("en").unwrap();
        let pre_a1 = |p: &&Phrase| p.topic == "entrevista" && p.level.as_deref() == Some(PRE_A1) && p.ask.is_some();
        let intro = deck.phrases.iter().filter(pre_a1).find(|p| p.say.contains("{name}"));
        let intro = intro.expect("a PRE-A1 interview item where the learner says their name");
        assert!(!intro.ask.as_deref().unwrap().contains("{name}"), "the name is asked for, not given");
        let greeting = deck.phrases.iter().filter(pre_a1).find(|p| p.ask.as_deref().unwrap().contains("{name}"));
        let greeting = greeting.expect("a PRE-A1 interview item where the interviewer says the learner's name");
        assert!(!greeting.say.contains("{name}"), "the learner answers the greeting without repeating their name");
        let unnamed = deck.with_learner_name("");
        assert!(unnamed.phrases.iter().all(|p| !p.uses_learner_name()), "nothing left with an empty slot");
    }

    #[test]
    fn former_asks_without_an_ask_are_rejected() {
        let toml = format!("{HEAD}[[phrase]]\nsay='Hi.'\nmeaning='Oi.'\nformer_asks=['Hello?']");
        let err = format!("{:#}", Deck::parse(&toml).unwrap_err());
        assert!(err.contains("former_asks"), "{err}");
    }

    #[test]
    fn builtin_deck_text_renders_with_the_pixel_font() {
        for lang in Deck::builtin_languages() {
            let deck = Deck::builtin(lang).unwrap();
            for t in &deck.tips {
                assert!(crate::render::font::supports(t), "unrenderable tip {t:?}");
            }
            for p in deck.phrases {
                let cue = p.cue.iter().map(|s| s.text()).collect::<Vec<_>>().join(" ");
                let all = format!(
                    "{} {} {cue} {:?} {:?} {} {:?}",
                    p.say,
                    p.meaning,
                    p.situation,
                    p.tip,
                    p.accept.join(" "),
                    p.alternatives(Answer::All, Native::parse(&deck.native).unwrap())
                );
                assert!(crate::render::font::supports(&all), "unrenderable text in {all:?}");
            }
        }
    }

    #[test]
    fn builtin_tiers_grow_from_short_to_complete_to_polished() {
        let words = |s: &str| s.split_whitespace().count();
        for lang in Deck::builtin_languages() {
            let deck = Deck::builtin(lang).unwrap();
            let tiered: Vec<&Phrase> = deck.phrases.iter().filter(|p| p.tiers().len() > 1).collect();
            assert!(tiered.len() >= 40, "{lang}: only {} phrases with tiers", tiered.len());
            for p in tiered {
                if p.level.as_deref() == Some(PRE_A1) {
                    let cap = limits::caps_at(limits::HARD_CAPS, PRE_A1).unwrap().say;
                    assert!(words(&p.say) <= cap, "{lang}: pre-A1 {:?} is asked as a word or set expression", p.say);
                }
                if let Some(s) = &p.short {
                    assert!(words(s) <= words(&p.say), "{lang}: short {s:?} longer than {:?}", p.say);
                }
                if let Some(pol) = &p.polished {
                    assert!(words(&p.say) <= words(pol), "{lang}: polished {pol:?} shorter than {:?}", p.say);
                }
                if let (Some(s), Some(pol)) = (&p.short, &p.polished) {
                    assert!(words(s) < words(pol), "{lang}: {s:?} and {pol:?} are the same size");
                }
            }
        }
    }

    #[test]
    fn questions_grow_with_the_level() {
        let mut over = Vec::new();
        for lang in Deck::builtin_languages() {
            let deck = Deck::builtin(lang).unwrap();
            for p in &deck.phrases {
                for o in limits::over_question_caps(p) {
                    let level = p.level.as_deref().unwrap_or_default();
                    over.push(format!("{lang} {level} {} {:?}: {} > {}", o.field.name(), p.say, o.words, o.cap));
                }
            }
        }
        assert!(over.is_empty(), "{} over the level's caps:\n{}", over.len(), over.join("\n"));
    }

    #[test]
    fn every_builtin_phrase_fits_its_level() {
        let mut over = Vec::new();
        for lang in Deck::builtin_languages() {
            let deck = Deck::builtin(lang).unwrap();
            for p in &deck.phrases {
                for o in limits::over_hard_caps(p) {
                    let level = p.level.as_deref().unwrap_or("-");
                    over.push(format!("{lang} {level} {} {:?}: {} > {}", o.field.name(), p.say, o.words, o.cap));
                }
            }
        }
        assert!(over.is_empty(), "{} over the hard caps (learn/limits.rs):\n{}", over.len(), over.join("\n"));
    }

    /// Most curated phrases one built-in deck may excuse from its caps with
    /// `oversize` (#628): an exception, reviewed like any deck entry.
    const MAX_OVERSIZE: usize = 5;

    /// What is wrong with a deck's `oversize` reasons: too many, or one a
    /// phrase no longer needs.
    fn oversize_problems(lang: &str, deck: &Deck) -> Vec<String> {
        let excused: Vec<&Phrase> = deck.phrases.iter().filter(|p| p.oversize.is_some()).collect();
        let mut out: Vec<String> = excused
            .iter()
            .filter(|p| limits::stale_oversize(p))
            .map(|p| format!("{lang} {:?}: fits its caps now, remove its `oversize`", p.say))
            .collect();
        if excused.len() > MAX_OVERSIZE {
            out.push(format!("{lang}: {} phrases with `oversize`, at most {MAX_OVERSIZE}", excused.len()));
        }
        out
    }

    #[test]
    fn builtin_oversize_reasons_are_few_and_still_needed() {
        let problems: Vec<String> = Deck::builtin_languages()
            .iter()
            .flat_map(|lang| oversize_problems(lang, &Deck::builtin(lang).unwrap()))
            .collect();
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    #[test]
    fn an_oversize_reason_excuses_a_long_phrase_and_must_be_needed_and_rare() {
        let long = ["word"; 9].join(" ");
        let row = |say: &str, why: &str| format!("[[phrase]]\nsay='{say}'\nmeaning='m'\nlevel='A1'\n{why}");
        let without = Deck::parse(&format!("{HEAD}{}", row(&long, ""))).unwrap();
        assert!(!limits::over_hard_caps(&without.phrases[0]).is_empty(), "a long A1 phrase is over its cap");
        let excused = Deck::parse(&format!("{HEAD}{}", row(&long, "oversize='a full address'\n"))).unwrap();
        assert_eq!(excused.phrases[0].oversize.as_deref(), Some("a full address"));
        assert!(limits::over_hard_caps(&excused.phrases[0]).is_empty());
        assert!(oversize_problems("t", &excused).is_empty());
        let stale = Deck::parse(&format!("{HEAD}{}", row("Short one", "oversize='was long once'\n"))).unwrap();
        assert_eq!(oversize_problems("t", &stale).len(), 1, "a reason no longer needed must go");
        let many: String = (0..=MAX_OVERSIZE).map(|i| row(&format!("{long} {i}"), "oversize='why'\n")).collect();
        let over_budget = Deck::parse(&format!("{HEAD}{many}")).unwrap();
        assert!(oversize_problems("t", &over_budget).iter().any(|e| e.contains("at most")));
    }

    #[test]
    fn an_oversize_without_a_reason_is_a_deck_error() {
        let err = Deck::parse(&format!("{HEAD}[[phrase]]\nsay='Hi'\nmeaning='m'\noversize='  '\n")).unwrap_err();
        assert!(format!("{err:#}").contains("empty `oversize`"), "{err:#}");
    }

    /// The first-words decks, where the learning path starts.
    const BASICS: &[(&str, &str)] = &[
        ("en", include_str!("../../decks/en.basics.toml")),
        ("es", include_str!("../../decks/es.basics.toml")),
        ("nl", include_str!("../../decks/nl.basics.toml")),
        ("pt-BR", include_str!("../../decks/pt.basics.toml")),
    ];

    #[test]
    fn first_words_keep_their_shape_and_offer_a_polished_sentence() {
        let words = |s: &str| s.split_whitespace().count();
        let key = |s: &str| crate::speech::matcher::normalize(s).join(" ");
        for (lang, src) in BASICS {
            let deck = Deck::parse(src).unwrap();
            for p in &deck.phrases {
                assert!(words(&p.say) <= 3, "{lang}: basics {:?} is asked as a word or short chunk", p.say);
                let pol = p.polished.as_deref().unwrap_or_else(|| panic!("{lang}: {:?} has no polished tier", p.say));
                assert_ne!(key(pol), key(&p.say), "{lang}: polished {pol:?} repeats the word");
                assert!(words(pol) > words(&p.say), "{lang}: polished {pol:?} is no fuller than {:?}", p.say);
                assert!(words(pol) <= 7, "{lang}: polished {pol:?} is too long for a beginner");
                assert_eq!(p.shown(Answer::Complete), p.say, "{lang}: the complete tier still asks the word");
                let native = Native::parse(&deck.native).unwrap();
                let label = Answer::Polished.label(native);
                assert_eq!(p.alternatives(Answer::All, native), vec![format!("{label}: {pol}")]);
            }
        }
    }

    #[test]
    fn every_builtin_item_offers_at_least_two_answers() {
        for lang in Deck::builtin_languages() {
            let deck = Deck::builtin(lang).unwrap();
            for p in &deck.phrases {
                assert!(p.polished.is_some(), "{lang}: {:?} has no polished answer", p.say);
                assert!(p.tiers().len() >= 2, "{lang}: {:?} offers only {:?}", p.say, p.tiers());
            }
        }
    }

    /// The generated decks and their hand-curated tier overlays.
    const GENERATED: &[(&str, &str, &str)] = &[
        ("en", include_str!("../../decks/en.lexicaster.toml"), include_str!("../../decks/en.lexicaster.tiers.toml")),
        ("es", include_str!("../../decks/es.lexicaster.toml"), include_str!("../../decks/es.lexicaster.tiers.toml")),
    ];

    #[test]
    fn every_tier_overlay_entry_names_a_phrase_of_the_generated_deck() {
        for (lang, deck, tiers) in GENERATED {
            let mut d = Deck::parse(deck).unwrap();
            if let Err(e) = d.apply_tiers(tiers) {
                panic!("{lang}: {e:#}");
            }
        }
    }

    /// The generator copies one level a unit, so every phrase of a generated
    /// topic would share it; the overlay holds each phrase's own.
    #[test]
    fn every_tier_overlay_entry_levels_its_phrase() {
        for (lang, _, tiers) in GENERATED {
            let file: TiersFile = toml::from_str(tiers).unwrap();
            for t in file.tiers {
                assert!(t.level.is_some(), "{lang}: {:?} has no level of its own", t.say);
            }
        }
    }

    #[test]
    fn a_tier_overlay_level_replaces_the_generated_one() {
        let mut d = Deck::parse(&format!("{HEAD}[[phrase]]\nsay='Hi'\nmeaning='x'\nlevel='B1'")).unwrap();
        d.apply_tiers("[[tier]]\nsay='Hi'\nlevel='a1'").unwrap();
        assert_eq!(d.phrases[0].level.as_deref(), Some("A1"));
        let err = d.apply_tiers("[[tier]]\nsay='Hi'\nlevel='Z9'").unwrap_err();
        assert!(format!("{err:#}").contains("Z9"));
    }

    /// The generated deck is never edited by hand: its pronunciations live in
    /// the tiers file, like its levels (#666).
    #[test]
    fn a_tier_overlay_respelling_reaches_the_phrase() {
        let mut d =
            Deck::parse(&format!("{HEAD}[[phrase]]\nsay='Hi'\nmeaning='x'\n[[phrase]]\nsay='Bye'\nmeaning='y'"))
                .unwrap();
        d.apply_tiers("[[tier]]\nsay='hi'\nrespelling=' rái '\n[[tier]]\nsay='Bye'\nrespelling=' '").unwrap();
        let got: Vec<_> = d.phrases.iter().map(|p| p.respelling.as_deref()).collect();
        assert_eq!(got, [Some("rái"), None], "trimmed, and a blank one is none");
        d.apply_tiers("[[tier]]\nsay='Hi'\npolished='Hi there'").unwrap();
        assert_eq!(d.phrases[0].respelling.as_deref(), Some("rái"), "an entry without one keeps it");
        let err = d.apply_tiers("[[tier]]\nsay='Hello'\nrespelling='relôu'").unwrap_err();
        assert!(format!("{err:#}").contains("stale"), "{err:#}");
    }

    #[test]
    fn a_stale_tier_overlay_entry_fails_loudly() {
        let mut d = Deck::parse(&format!("{HEAD}[[phrase]]\nsay='Thank you very much!'\nmeaning='x'")).unwrap();
        let err = d.apply_tiers("[[tier]]\nsay='Thanks a ton!'\npolished='Thanks a ton, really!'").unwrap_err();
        let msg = format!("{err:#}");
        assert!(msg.contains("Thanks a ton!") && msg.contains("stale"), "{msg}");
        assert!(d.apply_tiers("[[tier]]\nsay='Hi'\npolishd='x'").is_err(), "typos in the overlay are rejected");
    }

    #[test]
    fn a_tier_overlay_fills_tiers_by_say_ignoring_case_and_punctuation() {
        let mut d = Deck::parse(&format!("{HEAD}[[phrase]]\nsay='Thank you very much!'\nmeaning='x'")).unwrap();
        d.apply_tiers(
            "[[tier]]\nsay='thank you very much'\nshort='Thanks a lot!'\npolished='Thank you so much, really!'",
        )
        .unwrap();
        let p = &d.phrases[0];
        assert_eq!(p.say, "Thank you very much!", "say is untouched");
        assert_eq!(p.short.as_deref(), Some("Thanks a lot!"));
        assert_eq!(p.polished.as_deref(), Some("Thank you so much, really!"));
        d.apply_tiers("[[tier]]\nsay='Thank you very much!'\npolished='THANK YOU VERY MUCH'").unwrap();
        assert_eq!(d.phrases[0].polished, None, "a tier equal to say collapses, as in decks");
    }

    #[test]
    fn tiers_are_optional_and_missing_ones_fall_back_to_say() {
        let d = Deck::parse(&format!(
            "{HEAD}[[phrase]]\nsay='Can you share your screen?'\nmeaning='x'\nshort='Share your screen?'\n\
             polished='Would you mind sharing your screen?'\naccept=['Could you share your screen?']\n\
             [[phrase]]\nsay='Hi'\nmeaning='Oi'"
        ))
        .unwrap();
        let (tiered, plain) = (&d.phrases[0], &d.phrases[1]);
        assert_eq!(tiered.shown(Answer::Short), "Share your screen?");
        assert_eq!(tiered.shown(Answer::Complete), "Can you share your screen?");
        assert_eq!(tiered.shown(Answer::All), "Can you share your screen?", "all asks the complete one");
        assert_eq!(tiered.shown(Answer::Polished), "Would you mind sharing your screen?");
        assert_eq!(
            tiered.answers(),
            vec![
                (Answer::Short, "Share your screen?"),
                (Answer::Complete, "Can you share your screen?"),
                (Answer::Complete, "Could you share your screen?"),
                (Answer::Polished, "Would you mind sharing your screen?"),
            ],
            "every tier counts, shortest first"
        );
        assert_eq!(
            tiered.alternatives(Answer::All, Native::PtBr),
            vec!["curta: Share your screen?", "polida: Would you mind sharing your screen?"]
        );
        assert!(tiered.alternatives(Answer::Short, Native::PtBr).is_empty(), "one tier shows only itself");
        for a in Answer::CHOICES {
            assert_eq!(plain.shown(a), "Hi", "{a:?} falls back to say");
            assert!(plain.alternatives(a, Native::PtBr).is_empty());
        }
        assert_eq!(plain.tiers(), vec![(Answer::Complete, "Hi")]);
    }

    #[test]
    fn the_cue_asks_for_the_chosen_tier() {
        let d = Deck::parse(&format!(
            "{HEAD}[[phrase]]\nsay='Thank you so much'\nmeaning='x'\nsituation='Ajudaram você.'\nshort='Thanks!'"
        ))
        .unwrap();
        let p = &d.phrases[0];
        assert_eq!(p.cue_for(Answer::Short)[1], Segment::Target("Thanks!".into()));
        assert_eq!(p.cue_for(Answer::All), p.cue, "all reads the complete one");
        assert_eq!(p.cue_for(Answer::Polished), p.cue, "no polished tier: the complete one");
    }

    #[test]
    fn empty_and_duplicate_tiers_collapse() {
        let d = Deck::parse(&format!(
            "{HEAD}[[phrase]]\nsay='Thanks a lot.'\nmeaning='x'\nshort='  '\npolished='thanks a lot'\n\
             [[phrase]]\nsay='Thank you'\nmeaning='x'\nshort='Thanks'\npolished='THANKS!'"
        ))
        .unwrap();
        assert_eq!((d.phrases[0].short.as_deref(), d.phrases[0].polished.as_deref()), (None, None));
        assert_eq!(d.phrases[0].tiers().len(), 1);
        assert_eq!(d.phrases[1].short.as_deref(), Some("Thanks"));
        assert_eq!(d.phrases[1].polished, None, "equal to short once case and punctuation go");
    }

    #[test]
    fn situation_becomes_the_default_cue() {
        let d =
            Deck::parse(&format!("{HEAD}[[phrase]]\nsay='Hi'\nmeaning='Oi'\nsituation='Você chega no escritório.'"))
                .unwrap();
        assert_eq!(
            d.phrases[0].cue,
            vec![Segment::Native("Você chega no escritório. Diga:".into()), Segment::Target("Hi".into())]
        );
    }

    #[test]
    fn missing_cue_and_situation_use_the_deck_default() {
        let d = Deck::parse(&format!("{HEAD}default_cue='Fale: {{}}'\n[[phrase]]\nsay='Hi'\nmeaning='Oi'")).unwrap();
        assert_eq!(d.phrases[0].cue, vec![Segment::Native("Fale:".into()), Segment::Target("Hi".into())]);
        assert_eq!(d.phrases[0].topic, DEFAULT_TOPIC);
    }

    #[test]
    fn recall_cue_never_contains_the_answer() {
        let d = Deck::parse(&format!(
            "{HEAD}language_name='inglês'\n[[phrase]]\nsay='Can you share your screen?'\nmeaning='Pode compartilhar sua tela?'\nsituation='Na call.'"
        ))
        .unwrap();
        let recall = d.phrases[0].recall_cue(&d.language_name, Native::PtBr);
        assert!(recall.iter().all(|s| !s.is_target()));
        let text = recall.iter().map(Segment::text).collect::<Vec<_>>().join(" ");
        assert!(!text.contains("share"), "{text}");
        assert!(text.contains("Na call.") && text.contains("inglês") && text.contains("compartilhar"));
    }

    #[test]
    fn accepted_variants_and_topics_are_normalized() {
        let d = Deck::parse(&format!(
            "{HEAD}[[phrase]]\nsay='Could you repeat that?'\nmeaning='x'\ntopic=' Trabalho '\naccept=['Can you repeat that?', '  ']"
        ))
        .unwrap();
        let answers: Vec<&str> = d.phrases[0].answers().into_iter().map(|(_, a)| a).collect();
        assert_eq!(answers, vec!["Could you repeat that?", "Can you repeat that?"]);
        assert_eq!(d.phrases[0].topic, "trabalho");
    }

    #[test]
    fn a_phrase_with_a_question_plays_it_before_asking_for_the_answer() {
        let d = Deck::parse(&format!(
            "{HEAD}[[phrase]]\nsay='Water.'\nask='Anything to drink?'\nfamily='restaurant-drink'\nmeaning='Água.'\n\
             situation='O garçom pergunta.'"
        ))
        .unwrap();
        let p = &d.phrases[0];
        assert_eq!(p.ask.as_deref(), Some("Anything to drink?"));
        assert_eq!(p.family.as_deref(), Some("restaurant-drink"));
        let texts: Vec<&str> = p.cue.iter().map(|s| s.text()).collect();
        assert_eq!(texts, vec!["O garçom pergunta.", "Anything to drink?", "Diga:", "Water."]);
    }

    #[test]
    fn two_phrases_asking_the_same_question_or_a_bad_family_are_rejected() {
        let twice = format!(
            "{HEAD}[[phrase]]\nsay='Water.'\nask='Anything to drink?'\nmeaning='x'\n\
             [[phrase]]\nsay='Tea.'\nask='anything to drink'\nmeaning='y'"
        );
        assert!(Deck::parse(&twice).is_err());
        let family = format!("{HEAD}[[phrase]]\nsay='Water.'\nask='Anything?'\nfamily='Bebida'\nmeaning='x'");
        assert!(Deck::parse(&family).is_err(), "family ids are lowercase ASCII");
    }

    #[test]
    fn merge_skips_phrases_that_only_differ_in_case_or_punctuation() {
        let mut a = Deck::parse(&format!("{HEAD}[[phrase]]\nsay=\"I'm hungry\"\nmeaning='x'")).unwrap();
        let b = Deck::parse(&format!(
            "{HEAD}[[tip]]\ntext='t'\n[[phrase]]\nsay=\"i'm hungry.\"\nmeaning='y'\n[[phrase]]\nsay='New one'\nmeaning='z'"
        ))
        .unwrap();
        a.merge(b);
        assert_eq!(a.phrases.iter().map(|p| p.say.as_str()).collect::<Vec<_>>(), vec!["I'm hungry", "New one"]);
        assert_eq!(a.phrases[0].meaning, "x", "the first (curated) version wins");
        assert_eq!(a.tips, vec!["t"]);
    }

    #[test]
    fn pre_a1_is_below_a1_and_keeps_beginners_to_their_own_items() {
        let d = Deck::parse(&format!(
            "{HEAD}[[phrase]]\nsay='Hello.'\nmeaning='x'\nlevel='pre-a1'\n\
             [[phrase]]\nsay='Good morning.'\nmeaning='x'\nlevel='A1'\n\
             [[phrase]]\nsay='Where is the station?'\nmeaning='x'"
        ))
        .unwrap();
        assert_eq!(LEVELS[0], PRE_A1);
        assert_eq!(d.phrases[0].level.as_deref(), Some(PRE_A1), "any case is read as PRE-A1");
        assert_eq!(d.selection(&[], PRE_A1), vec![0], "neither A1 nor unleveled phrases for someone who knows nothing");
        assert_eq!(d.selection(&[], "A1"), vec![0, 1, 2], "A1 and up still take pre-A1 and unleveled phrases");
    }

    #[test]
    fn topics_at_a_level_are_those_with_something_to_practice_there() {
        let d = Deck::parse(&format!(
            "{HEAD}[[phrase]]\nsay='a'\nmeaning='x'\ntopic='viagem'\nlevel='PRE-A1'\n\
             [[phrase]]\nsay='b'\nmeaning='x'\ntopic='trabalho'\nlevel='B1'\n\
             [[phrase]]\nsay='c'\nmeaning='x'\ntopic='compras'\nlevel='A1'"
        ))
        .unwrap();
        assert_eq!(d.topics_at(PRE_A1), vec!["viagem"]);
        assert_eq!(d.topics_at("A1"), vec!["viagem", "compras"]);
        assert_eq!(d.topics_at("C2"), d.topics(), "every topic once nothing is filtered out");
    }

    #[test]
    fn selection_filters_by_topic_and_level() {
        let d = Deck::parse(&format!(
            "{HEAD}[[phrase]]\nsay='a'\nmeaning='x'\ntopic='viagem'\nlevel='A1'\n\
             [[phrase]]\nsay='b'\nmeaning='x'\ntopic='viagem'\nlevel='B2'\n\
             [[phrase]]\nsay='c'\nmeaning='x'\ntopic='trabalho'"
        ))
        .unwrap();
        assert_eq!(d.selection(&[], "C2"), vec![0, 1, 2]);
        assert_eq!(d.selection(&[], "A2"), vec![0, 2], "unleveled phrases are always in");
        assert_eq!(d.selection(&["viagem".into()], "C2"), vec![0, 1]);
        assert!(d.selection(&["nada".into()], "C2").is_empty());
    }

    #[test]
    fn selection_takes_every_ticked_topic_at_once() {
        let d = Deck::parse(&format!(
            "{HEAD}[[phrase]]\nsay='a'\nmeaning='x'\ntopic='viagem'\nlevel='A1'\n\
             [[phrase]]\nsay='b'\nmeaning='x'\ntopic='comida'\nlevel='A1'\n\
             [[phrase]]\nsay='c'\nmeaning='x'\ntopic='trabalho'\nlevel='A1'\n\
             [[phrase]]\nsay='d'\nmeaning='x'\ntopic='trabalho'\nlevel='B2'"
        ))
        .unwrap();
        let ticked = ["trabalho".to_string(), "viagem".to_string()];
        assert_eq!(d.selection(&ticked, "C2"), vec![0, 2, 3], "work + travel, never food");
        assert_eq!(d.selection(&ticked, "A1"), vec![0, 2], "the level still applies to each topic");
        assert_eq!(d.selection(&[], "A1"), vec![0, 1, 2], "nothing ticked = every topic");
        assert_eq!(d.selection(&["nada".into(), "viagem".into()], "C2"), vec![0], "an unknown topic adds nothing");
    }

    #[test]
    fn topic_counts_say_how_many_items_each_topic_has_at_the_level() {
        let d = Deck::parse(&format!(
            "{HEAD}[[phrase]]\nsay='a'\nmeaning='x'\ntopic='viagem'\nlevel='PRE-A1'\n\
             [[phrase]]\nsay='b'\nmeaning='x'\ntopic='trabalho'\nlevel='B1'\n\
             [[phrase]]\nsay='c'\nmeaning='x'\ntopic='viagem'\nlevel='A1'\n\
             [[phrase]]\nsay='d'\nmeaning='x'\ntopic='trabalho'\nlevel='A1'"
        ))
        .unwrap();
        let counts = |level: &str| -> Vec<(String, usize)> {
            d.topic_counts(level).into_iter().map(|t| (t.key, t.phrases)).collect()
        };
        assert_eq!(counts(PRE_A1), vec![("viagem".to_string(), 1)]);
        assert_eq!(counts("A1"), vec![("viagem".to_string(), 2), ("trabalho".to_string(), 1)]);
        assert_eq!(counts("C2"), vec![("viagem".to_string(), 2), ("trabalho".to_string(), 2)]);
    }

    /// #376: what each level holds on its own, an unleveled item at A1,
    /// adding up to what `selection` takes at every level.
    #[test]
    fn topic_levels_say_what_each_level_adds() {
        let d = Deck::parse(&format!(
            "{HEAD}[[phrase]]\nsay='a'\nmeaning='x'\ntopic='viagem'\nlevel='PRE-A1'\nask='a?'\n\
             [[phrase]]\nsay='b'\nmeaning='x'\ntopic='trabalho'\nlevel='B1'\n\
             [[phrase]]\nsay='c'\nmeaning='x'\ntopic='viagem'\n\
             [[phrase]]\nsay='d'\nmeaning='x'\ntopic='viagem'\nlevel='A1'\nask='d?'"
        ))
        .unwrap();
        let levels = d.topic_levels();
        let viagem = levels.iter().find(|t| t.key == "viagem").unwrap();
        assert_eq!(viagem.at, [(1, 1), (2, 1), (0, 0), (0, 0), (0, 0), (0, 0), (0, 0)]);
        let trabalho = levels.iter().find(|t| t.key == "trabalho").unwrap();
        assert_eq!(trabalho.at[3], (1, 0), "B1");
        let real = Deck::builtin_for("en", Native::PtBr).unwrap();
        let mine: Vec<String> = ["entrevista", "trabalho", "tecnologia"].map(String::from).to_vec();
        let levels = real.topic_levels();
        let (mut phrases, mut questions) = (0, 0);
        for (i, level) in LEVELS.iter().enumerate() {
            for t in levels.iter().filter(|t| mine.contains(&t.key)) {
                phrases += t.at[i].0;
                questions += t.at[i].1;
            }
            let sel = real.selection(&mine, level);
            let asked = sel.iter().filter(|&&i| real.phrases[i].ask.is_some()).count();
            assert_eq!((phrases, questions), (sel.len(), asked), "up to {level}");
        }
    }

    /// #372: the checklist counts phrases and questions apart, so a topic
    /// with no question ("rotina e transporte" at pre-A1) shows it.
    #[test]
    fn topic_counts_tell_phrases_from_questions() {
        let d = Deck::builtin_for("en", Native::PtBr).unwrap();
        let counts = d.topic_counts(PRE_A1);
        let of = |key: &str| counts.iter().find(|t| t.key == key).map(|t| (t.phrases, t.questions)).unwrap();
        assert_eq!(of("rotina e transporte"), (11, 0));
        assert_eq!(of("trabalho"), (10, 8));
        assert_eq!(of("entrevista"), (30, 30));
    }

    #[test]
    fn builtin_decks_start_from_single_words_and_short_chunks() {
        use crate::learn::path::Stage;
        for lang in PT_BR_DECKS {
            let d = Deck::builtin(lang).unwrap();
            let count = |st: Stage| d.phrases.iter().filter(|p| Stage::of(p) == st).count();
            assert!(count(Stage::Words) >= 40, "{lang}: {} first words", count(Stage::Words));
            assert!(count(Stage::Chunks) >= 40, "{lang}: {} short chunks", count(Stage::Chunks));
            let first = crate::learn::path::ordered(&d.phrases, &d.selection(&[], "C2"))[0];
            assert_eq!(Stage::of(&d.phrases[first]), Stage::Words, "{lang} path starts with a word");
        }
    }

    #[test]
    fn builtin_decks_cover_beginner_to_advanced() {
        let d = Deck::builtin("en").unwrap();
        assert!(d.selection(&[], "A1").len() >= 40);
        assert!(d.selection(&[], "A1").len() < d.selection(&[], "B2").len());
        assert!(d.topics().contains(&"trabalho".to_string()));
    }

    #[test]
    fn invalid_levels_are_rejected() {
        let err = Deck::parse(&format!("{HEAD}[[phrase]]\nsay='a'\nmeaning='x'\nlevel='Z9'")).unwrap_err();
        assert!(format!("{err:#}").contains("Z9"));
    }

    #[test]
    fn invalid_decks_are_rejected_with_context() {
        let empty = Deck::parse(HEAD).unwrap_err();
        assert!(format!("{empty:#}").contains("no [[phrase]]"));

        let blank_say = Deck::parse(&format!("{HEAD}[[phrase]]\nsay='  '")).unwrap_err();
        assert!(format!("{blank_say:#}").contains("empty `say`"));

        let bad_cue = Deck::parse(&format!("{HEAD}[[phrase]]\nsay='Hi'\ncue='{{{{Hi'")).unwrap_err();
        assert!(format!("{bad_cue:#}").contains("unclosed"));

        let typo = Deck::parse(&format!("{HEAD}[[phrase]]\nsay='Hi'\nmeening='Oi'"));
        assert!(typo.is_err(), "unknown fields must not be silently ignored");
    }

    /// A deck with two sets of two lessons each, as `pack::apply` leaves it.
    fn with_two_sets() -> Deck {
        let mut d = Deck::parse(&format!("{HEAD}[[phrase]]\nsay='Hi'\nmeaning='Oi'")).unwrap();
        for id in ["sre", "dba"] {
            d.sets.push(SetInfo { id: id.into(), title: id.to_uppercase() });
            for i in 0..2 {
                let mut p = Phrase::new(&format!("{id} {i}"), "m");
                p.set = Some(id.into());
                d.phrases.push(p);
            }
        }
        d
    }

    /// #651: a set's topic reads as the set, with the mark; a set with two
    /// topics names each one after its title; any other topic as before.
    #[test]
    fn a_topic_from_your_own_set_is_named_by_the_set_with_the_mark() {
        let mut d = Deck::parse(&format!("{HEAD}[[phrase]]\nsay='Hi'\nmeaning='Oi'\ntopic='trabalho'")).unwrap();
        let mut add = |id: &str, title: &str, topics: &[&str]| {
            d.sets.push(SetInfo { id: id.into(), title: title.into() });
            for t in topics {
                let mut p = Phrase::new(&format!("{id} {t}"), "m");
                (p.set, p.topic) = (Some(id.into()), t.to_string());
                d.phrases.push(p);
            }
        };
        add("sre", "Plantão de SRE", &["plantão de sre"]);
        add("dba", "DBA", &["backups", "índices"]);
        assert_eq!(d.topic_name(Native::En, "trabalho"), "work", "a built-in topic as before");
        assert_eq!(d.topic_name(Native::En, "plantão de sre"), "★ Plantão de SRE");
        assert_eq!(d.topic_name(Native::PtBr, "backups"), "★ DBA · backups", "two topics stay apart");
        assert_eq!(d.topic_name(Native::PtBr, "sumido"), "sumido", "a topic no one has");
        let sets: Vec<Option<String>> = d.topic_counts("C2").into_iter().map(|t| t.set).collect();
        assert_eq!(
            sets,
            [None, Some("Plantão de SRE".into()), Some("DBA · backups".into()), Some("DBA · índices".into())],
            "the checklist knows which topics are yours"
        );
    }

    #[test]
    fn a_set_turned_off_leaves_the_lessons_and_is_kept_aside() {
        let d = with_two_sets().turning_off(&["sre".to_string()]);
        let says: Vec<&str> = d.phrases.iter().map(|p| p.say.as_str()).collect();
        assert_eq!(says, ["Hi", "dba 0", "dba 1"], "the deck and the other set stay");
        assert_eq!(d.sets.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["dba"]);
        assert_eq!(d.sets_off.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["SRE"]);
        assert_eq!(d.set_aside.len(), 2, "its lessons wait aside, for the panel to count");
    }

    #[test]
    fn turning_off_an_unknown_or_no_set_changes_nothing() {
        let all = with_two_sets();
        for off in [vec![], vec!["gone".to_string()]] {
            let d = with_two_sets().turning_off(&off);
            assert_eq!(d.phrases.len(), all.phrases.len());
            assert!(d.sets_off.is_empty() && d.set_aside.is_empty());
        }
    }

    #[test]
    fn custom_deck_file_overrides_builtin() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("en.toml"), format!("{HEAD}[[phrase]]\nsay='Custom'\nmeaning='x'")).unwrap();
        let d = Deck::load("en", Native::PtBr, dir.path()).unwrap();
        assert_eq!(d.phrases[0].say, "Custom");
        assert_eq!(Deck::load("es", Native::PtBr, dir.path()).unwrap().language, "es");
    }

    #[test]
    fn unknown_language_without_custom_file_explains_how_to_fix() {
        let dir = tempfile::tempdir().unwrap();
        let err = format!("{:#}", Deck::load("fr", Native::PtBr, dir.path()).unwrap_err());
        assert!(err.contains("fr.toml"), "{err}");
    }

    #[test]
    fn a_respelling_is_optional_and_belongs_to_one_native() {
        let deck = Deck::parse(&format!(
            "{ES_HEAD}[[phrase]]\nsay='Hola.'\nmeaning='Olá.'\nrespelling=' óla. '\n\
             [[phrase]]\nsay='Gracias.'\nmeaning='Obrigado.'\nrespelling='grácias.'\n\
             [[phrase]]\nsay='Adiós.'\nmeaning='Tchau.'"
        ))
        .unwrap();
        let got: Vec<_> = deck.phrases.iter().map(|p| p.respelling.as_deref()).collect();
        assert_eq!(got, [Some("óla."), Some("grácias."), None]);
        let overlay = format!(
            "{ES_EN}[[phrase]]\nsay='Hola.'\nmeaning='Hello.'\nrespelling='OH-lah.'\n\
             [[phrase]]\nsay='Gracias.'\nmeaning='Thank you.'"
        );
        let en = deck.clone().localize(Native::En, &[&overlay]).unwrap();
        let got: Vec<_> = en.phrases.iter().map(|p| p.respelling.as_deref()).collect();
        assert_eq!(got, [Some("OH-lah."), None], "one written in Portuguese spelling never reaches an English speaker");
        let stale = format!("{ES_EN}[[phrase]]\nsay='Buenas.'\nmeaning='Hi.'\nrespelling='BWEH-nas.'");
        assert!(deck.localize(Native::En, &[&stale]).is_err());
    }

    /// One spelling for one sound (#479): a tip that spells an English word
    /// with 'h' never writes that 'h' as 'r', or "hot" reads like "rot".
    #[test]
    fn no_tip_spells_the_english_h_with_an_r() {
        let deck = Deck::builtin("en").unwrap();
        for (say, tip) in deck.phrases.iter().filter_map(|p| Some((&p.say, p.tip.as_ref()?))) {
            let quoted: Vec<String> = tip.split('\'').skip(1).step_by(2).map(str::to_lowercase).collect();
            let about_h = quoted.first().is_some_and(|w| w.starts_with('h'));
            let as_r = quoted.iter().find(|w| w.starts_with('r') && !["r", "rato"].contains(&w.as_str()));
            assert!(!about_h || as_r.is_none(), "{say}: {tip}");
            // In Portuguese a written 'h' is silent: the tip has to say it is a breath.
            let portuguese = |w: &str| ["há ", "horário "].iter().any(|p| w.starts_with(p));
            let spelled = |w: &String| w.starts_with('h') && !w.is_ascii() && !portuguese(w);
            assert!(!quoted.iter().any(spelled) || tip.contains("sopr"), "{say}: {tip}");
            assert!(!tip.contains("polícs"), "{say}: {tip}");
        }
    }

    /// How a respelling shows the stressed syllable.
    enum Stress {
        /// At most one of these marks a word part (English for pt-BR, #461).
        AtMostOne(&'static str),
        /// A word of two or more vowels carries exactly one mark; a one-vowel
        /// word marks only e and o, `ê` and `ô` (Spanish for pt-BR).
        EveryVowelWord,
        /// At most one mark a word, and a word of two or more syllables carries
        /// one unless its one `ü` or `ö` takes the stress (Dutch for pt-BR).
        MarkOrRounded,
        /// Syllables split by hyphens, the stressed one in capitals (for English speakers).
        Capitals,
    }

    /// A respelling convention `language-teacher` set (#461, #666), as written
    /// in docs/configuration.md.
    struct Convention {
        lang: &'static str,
        native: Native,
        /// Every character it may use.
        chars: &'static str,
        stress: Stress,
    }

    const CONVENTIONS: &[Convention] = &[
        Convention {
            lang: "en",
            native: Native::PtBr,
            chars: "abcdefghijklmnopqrstuvwxyzáéíóúâêô -.,?!",
            stress: Stress::AtMostOne("áéíóúâêô"),
        },
        Convention {
            lang: "es",
            native: Native::PtBr,
            chars: "abcdefghiklmnoprstuáêíôú .,?!",
            stress: Stress::EveryVowelWord,
        },
        Convention {
            lang: "nl",
            native: Native::PtBr,
            chars: "abcdefghijklmnoprstuvzáéíóúêôüö -.,?!",
            stress: Stress::MarkOrRounded,
        },
        Convention {
            lang: "pt-BR",
            native: Native::En,
            chars: "abcdefghijklmnoprstvwyzABCDEFGHIJKLMNOPRSTVWYZ -.,?!",
            stress: Stress::Capitals,
        },
        Convention {
            lang: "es",
            native: Native::En,
            chars: "abcdefghiklmnoprstuwyABCDEFGHIKLMNOPRSTUWY -.,?!",
            stress: Stress::Capitals,
        },
        Convention {
            lang: "nl",
            native: Native::En,
            chars: "abcdefghiklmnoprstuvwyzüöABCDEFGHIKLMNOPRSTUVWYZÜÖ -.,?!'",
            stress: Stress::Capitals,
        },
    ];

    /// Why `r` breaks convention `c` as the respelling of `say`, if it does.
    fn breaks(c: &Convention, say: &str, r: &str) -> Option<String> {
        const PUNCT: &str = ".,?!";
        if !crate::render::font::supports(r) {
            return Some("the font cannot draw it".into());
        }
        // The learner's name is filled in later, in every field alike.
        if let Some(ch) = r.replace("{name}", "").chars().find(|ch| !c.chars.contains(*ch)) {
            return Some(format!("{ch:?} is not one of its characters"));
        }
        if r.split_whitespace().count() != say.split_whitespace().count() {
            return Some("one respelled word per word of `say`".into());
        }
        let marks = |w: &str| PUNCT.chars().filter(|p| w.contains(*p)).count();
        for (s, w) in say.split_whitespace().zip(r.split_whitespace()) {
            let only = |w: &str| w.chars().filter(|ch| PUNCT.contains(*ch)).collect::<String>();
            if only(s) != only(w) {
                return Some(format!("{w:?} does not keep the punctuation of {s:?}"));
            }
            let w = w.trim_end_matches(|ch| PUNCT.contains(ch));
            if w.contains("{name}") || w == "'s" {
                continue;
            }
            if w.char_indices().any(|(i, ch)| ch.eq_ignore_ascii_case(&'c') && !w[i + 1..].starts_with(['h', 'H'])) {
                return Some(format!("{w:?}: `c` only in `ch`"));
            }
            if marks(w) > 0 {
                return Some(format!("{w:?}: punctuation inside a word"));
            }
            if let Some(why) = stress_breaks(&c.stress, w) {
                return Some(format!("{w:?}: {why}"));
            }
        }
        None
    }

    /// Why one respelled word, without its punctuation, marks its stress wrong.
    fn stress_breaks(stress: &Stress, w: &str) -> Option<&'static str> {
        let count = |w: &str, set: &str| w.chars().filter(|ch| set.contains(*ch)).count();
        match stress {
            Stress::AtMostOne(marks) => w.split('-').any(|part| count(part, marks) > 1).then_some("one stress a word"),
            Stress::EveryVowelWord => {
                let (vowels, marked) = (count(w, "aeiouáêíôú"), count(w, "áêíôú"));
                let one = w.chars().find(|ch| "aeiouáêíôú".contains(*ch));
                if vowels >= 2 && marked != 1 {
                    Some("a word of two or more vowels carries one mark")
                } else if vowels == 1 && one.is_some_and(|v| !"êôaiu".contains(v)) {
                    Some("a one-vowel word marks only e and o")
                } else {
                    None
                }
            }
            Stress::MarkOrRounded => {
                let marked = count(w, "áéíóúêô");
                let groups: Vec<String> = w
                    .split(|ch: char| !"aeiouáéíóúêôüö".contains(ch))
                    .filter(|g| !g.is_empty())
                    .map(str::to_string)
                    .collect();
                let rounded = groups.iter().filter(|g| g.contains(['ü', 'ö'])).count();
                if marked > 1 {
                    Some("one stress a word")
                } else if groups.len() >= 2 && marked == 0 && rounded != 1 {
                    Some("a word of two or more syllables shows its stress")
                } else {
                    None
                }
            }
            Stress::Capitals => {
                let pieces: Vec<&str> = w.split('-').collect();
                let lower = |p: &&str| p.chars().filter(|ch| ch.is_alphabetic()).all(char::is_lowercase);
                let upper = |p: &&str| p.chars().filter(|ch| ch.is_alphabetic()).all(char::is_uppercase);
                let stressed = pieces.iter().filter(|p| !lower(p)).count();
                if pieces.iter().any(|p| p.is_empty() || !(lower(p) || upper(p))) {
                    Some("each syllable is all lowercase or all capitals")
                } else if pieces.len() == 1 && stressed > 0 {
                    Some("a one-syllable word has no capitals")
                } else if pieces.len() > 1 && stressed != 1 {
                    Some("one syllable in capitals, the stressed one")
                } else {
                    None
                }
            }
        }
    }

    fn convention(lang: &str, native: Native) -> &'static Convention {
        CONVENTIONS.iter().find(|c| c.lang == lang && c.native == native).unwrap()
    }

    /// Examples `language-teacher` gave with each convention (#666), and ways to break it.
    #[test]
    fn each_convention_tells_a_good_respelling_from_a_bad_one() {
        let cases: &[(&str, Native, &str, &str, bool)] = &[
            ("en", Native::PtBr, "No, thanks.", "nôu, thénks.", true),
            ("en", Native::PtBr, "No, thanks.", "nôu, thénks thénks.", false),
            ("es", Native::PtBr, "Buenas noches.", "buênas nôtches.", true),
            ("es", Native::PtBr, "¿Qué hora es?", "kê ôra ês?", true),
            ("es", Native::PtBr, "Buenas noches.", "buenas nôtches.", false),
            ("es", Native::PtBr, "¿Qué hora es?", "ke ôra ês?", false),
            ("es", Native::PtBr, "Gracias.", "grássias", false),
            ("nl", Native::PtBr, "Goedemorgen.", "rrudamór-rra.", true),
            ("nl", Native::PtBr, "Welterusten.", "veltarösta.", true),
            ("nl", Native::PtBr, "Goedemorgen.", "rrudamorrra.", false),
            ("nl", Native::PtBr, "Dank je.", "dank yuh.", false),
            ("pt-BR", Native::En, "Bom dia.", "bohng JEE-ah.", true),
            ("pt-BR", Native::En, "Obrigado.", "oh-bree-GAH-doo.", true),
            ("pt-BR", Native::En, "Obrigado.", "oh-BREE-GAH-doo.", false),
            ("pt-BR", Native::En, "Casa.", "CAH-zah.", false),
            ("es", Native::En, "Gracias.", "GRAH-syahs.", true),
            ("es", Native::En, "Buenos días.", "BWEH-nohs DEE-ahs.", true),
            ("es", Native::En, "Gracias.", "gráh-syahs.", false),
            ("es", Native::En, "Gracias.", "grah-syahs.", false),
            ("nl", Native::En, "Goedemorgen.", "khoo-duh-MOR-khuh.", true),
            ("nl", Native::En, "Biertje.", "BEER-chuh.", true),
            ("nl", Native::En, "Dank je.", "DAHNK yuh.", false),
            ("nl", Native::En, "Ja.", "yaa", false),
        ];
        for &(lang, native, say, r, good) in cases {
            let why = breaks(convention(lang, native), say, r);
            assert_eq!(why.is_none(), good, "{lang} for {}: {say:?} as {r:?}: {why:?}", native.code());
        }
    }

    /// Every built-in respelling follows the convention of its deck and native.
    #[test]
    fn every_respelling_follows_its_convention() {
        let mut errors = Vec::new();
        let mut seen = 0;
        for c in CONVENTIONS {
            for p in Deck::builtin_for(c.lang, c.native).unwrap().phrases {
                let Some(r) = &p.respelling else { continue };
                seen += 1;
                if let Some(why) = breaks(c, &p.say, r) {
                    errors.push(format!("{} for {}: {:?} as {r:?}: {why}", c.lang, c.native.code(), p.say));
                }
            }
        }
        assert!(errors.is_empty(), "{} respellings break their convention:\n{}", errors.len(), errors.join("\n"));
        assert!(seen >= 25, "{seen}");
    }

    /// Built-in entries still without a pronunciation (#665): deck, native,
    /// source (`SOURCES`), level and how many. Every built-in phrase carries
    /// one, so this list only shrinks: a new phrase brings its own, and each
    /// content item removes its rows.
    const RESPELLING_GAPS: &[(&str, &str, &str, &str, usize)] = &[
        ("en", "pt-BR", "basics", "A1", 17),
        ("en", "pt-BR", "basics", "A2", 3),
        ("en", "pt-BR", "basics", "PRE-A1", 69),
        ("en", "pt-BR", "curated", "A1", 112),
        ("en", "pt-BR", "curated", "A2", 142),
        ("en", "pt-BR", "curated", "B1", 98),
        ("en", "pt-BR", "curated", "B2", 27),
        ("en", "pt-BR", "curated", "PRE-A1", 38),
        ("en", "pt-BR", "lexicaster", "A1", 81),
        ("en", "pt-BR", "lexicaster", "A2", 115),
        ("en", "pt-BR", "lexicaster", "B1", 44),
        ("en", "pt-BR", "lexicaster", "B2", 9),
        ("en", "pt-BR", "lexicaster", "PRE-A1", 2),
        ("es", "pt-BR", "basics", "A1", 31),
        ("es", "pt-BR", "basics", "A2", 4),
        ("es", "pt-BR", "basics", "PRE-A1", 66),
        ("es", "pt-BR", "curated", "A1", 56),
        ("es", "pt-BR", "curated", "A2", 83),
        ("es", "pt-BR", "curated", "B1", 48),
        ("es", "pt-BR", "curated", "PRE-A1", 1),
        ("es", "pt-BR", "lexicaster", "A1", 80),
        ("es", "pt-BR", "lexicaster", "A2", 108),
        ("es", "pt-BR", "lexicaster", "B1", 45),
        ("es", "pt-BR", "lexicaster", "B2", 4),
        ("es", "pt-BR", "lexicaster", "PRE-A1", 13),
        ("es", "en", "basics", "A1", 31),
        ("es", "en", "basics", "A2", 4),
        ("es", "en", "basics", "PRE-A1", 66),
        ("es", "en", "curated", "A1", 56),
        ("es", "en", "curated", "A2", 83),
        ("es", "en", "curated", "B1", 48),
        ("es", "en", "curated", "PRE-A1", 1),
        ("nl", "pt-BR", "basics", "A1", 17),
        ("nl", "pt-BR", "basics", "A2", 1),
        ("nl", "pt-BR", "basics", "PRE-A1", 84),
        ("nl", "pt-BR", "curated", "A1", 44),
        ("nl", "pt-BR", "curated", "A2", 65),
        ("nl", "pt-BR", "curated", "B1", 41),
        ("nl", "en", "basics", "A1", 17),
        ("nl", "en", "basics", "A2", 1),
        ("nl", "en", "basics", "PRE-A1", 84),
        ("nl", "en", "curated", "A1", 44),
        ("nl", "en", "curated", "A2", 65),
        ("nl", "en", "curated", "B1", 41),
        ("pt-BR", "en", "basics", "A1", 47),
        ("pt-BR", "en", "basics", "PRE-A1", 68),
        ("pt-BR", "en", "curated", "A1", 28),
        ("pt-BR", "en", "curated", "A2", 50),
        ("pt-BR", "en", "curated", "B1", 45),
    ];

    /// What each source of a `BUILTIN` deck is, in its order.
    const SOURCES: &[&str] = &["curated", "basics", "lexicaster"];

    /// Entries of `deck` without a pronunciation, by (source, level). The
    /// source is the first of `sources` holding the phrase, as `merge` keeps it.
    fn missing_respellings(sources: &[&str], deck: &Deck) -> BTreeMap<(String, String), usize> {
        let keys: Vec<HashSet<String>> = sources
            .iter()
            .map(|s| Deck::parse(s).unwrap().phrases.iter().map(|p| same_key(&p.say)).collect())
            .collect();
        let mut missing = BTreeMap::new();
        for p in deck.phrases.iter().filter(|p| p.respelling.is_none()) {
            let k = same_key(&p.say);
            let source = keys.iter().position(|s| s.contains(&k)).map_or("?", |i| SOURCES[i]);
            let level = p.level.as_deref().unwrap_or("-");
            *missing.entry((source.to_string(), level.to_string())).or_insert(0) += 1;
        }
        missing
    }

    /// What is missing against the listed (source, level, count) gaps: each
    /// difference, or nothing when they match exactly.
    fn gaps_differ(missing: &BTreeMap<(String, String), usize>, listed: &[(&str, &str, usize)]) -> Vec<String> {
        let listed: BTreeMap<(String, String), usize> =
            listed.iter().map(|&(s, l, n)| ((s.to_string(), l.to_string()), n)).collect();
        let keys: std::collections::BTreeSet<_> = missing.keys().chain(listed.keys()).collect();
        keys.into_iter()
            .filter_map(|k| {
                let (now, row) = (missing.get(k).copied().unwrap_or(0), listed.get(k).copied().unwrap_or(0));
                let (source, level) = k;
                match (now, row) {
                    _ if now == row => None,
                    (0, _) => Some(format!("{source} {level}: done, remove its row")),
                    _ if now > row => Some(format!("{source} {level}: {now} without one, {row} listed: write it")),
                    _ => Some(format!("{source} {level}: {now} left, {row} listed: lower the row")),
                }
            })
            .collect()
    }

    #[test]
    fn the_respelling_gaps_only_shrink() {
        let src = format!(
            "{HEAD}[[phrase]]\nsay='Hi'\nmeaning='x'\nlevel='A1'\nrespelling='rái'\n\
             [[phrase]]\nsay='Bye'\nmeaning='y'\nlevel='A1'"
        );
        let deck = Deck::parse(&src).unwrap();
        let missing = missing_respellings(&[&src], &deck);
        assert!(gaps_differ(&missing, &[("curated", "A1", 1)]).is_empty());
        assert!(!gaps_differ(&missing, &[]).is_empty(), "a phrase added without one fails");
        let mut done = deck;
        done.phrases[1].respelling = Some("bái".into());
        let missing = missing_respellings(&[&src], &done);
        assert!(!gaps_differ(&missing, &[("curated", "A1", 1)]).is_empty(), "a closed gap keeps no row");
        assert!(gaps_differ(&missing, &[]).is_empty());
    }

    /// Every built-in phrase shows how it sounds, for every native that reads
    /// it (#665), but the gaps still listed.
    #[test]
    fn every_builtin_phrase_has_a_respelling_but_the_listed_gaps() {
        let (mut errors, mut rows, mut pairs) = (Vec::new(), String::new(), Vec::new());
        for (lang, sources) in BUILTIN {
            for native in [Native::PtBr, Native::En] {
                let Some(deck) = Deck::builtin_for(lang, native) else { continue };
                pairs.push((*lang, native.code()));
                let listed: Vec<_> = RESPELLING_GAPS
                    .iter()
                    .filter(|g| g.0 == *lang && g.1 == native.code())
                    .map(|g| (g.2, g.3, g.4))
                    .collect();
                let missing = missing_respellings(sources, &deck);
                for ((source, level), n) in &missing {
                    rows.push_str(&format!(
                        "        (\"{lang}\", \"{}\", \"{source}\", \"{level}\", {n}),\n",
                        native.code()
                    ));
                }
                for d in gaps_differ(&missing, &listed) {
                    errors.push(format!("{lang} for {} speakers, {d}", native.code()));
                }
            }
        }
        for g in RESPELLING_GAPS.iter().filter(|g| !pairs.contains(&(g.0, g.1))) {
            errors.push(format!("{g:?} names no built-in deck"));
        }
        assert!(errors.is_empty(), "RESPELLING_GAPS is out of date:\n{}\n\ntoday:\n{rows}", errors.join("\n"));
    }
}
