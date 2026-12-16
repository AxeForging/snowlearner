//! Lesson sets made by the learner (#617, #619): `<config>/decks/packs/<id>.toml`,
//! added on top of the deck, never in its place. The learner calls them
//! "Minhas lições"; here they are packs.
//!
//! A set is refused whole when it cannot be shown right (bad format, a glyph
//! the font lacks, an answer past its level's hard cap, no level, a built-in
//! topic name…). A lesson that only repeats what the deck or another set
//! already teaches, or a question item past its question caps, is dropped
//! alone and reported: a release that grows the deck never makes a set vanish.

use super::deck::{Deck, LEVELS, PRE_A1, Phrase};
use super::limits::{self, Overflow};
use crate::lang::Native;
use crate::lang::text::TOPICS;
use crate::render::font;
use serde::Deserialize;
use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};

/// The folder under `decks/` that holds the installed sets.
pub const DIR: &str = "packs";
/// Most lessons one set may hold.
pub const MAX_PHRASES: usize = 120;
/// Longest title, in characters: it names the set in captions and the panel.
pub const MAX_TITLE_CHARS: usize = 32;
/// Longest topic name, in characters (the longest built-in one has 20).
pub const MAX_TOPIC_CHARS: usize = 24;
/// Longest `id`, in characters.
pub const MAX_ID_CHARS: usize = 40;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PackFile {
    pack: Header,
    #[serde(rename = "phrase", default)]
    phrases: Vec<toml::Table>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    id: String,
    title: String,
    language: String,
    native: String,
    #[serde(default)]
    sources: Vec<String>,
}

/// A set that passed: its header and the lessons it adds.
#[derive(Debug, Clone)]
pub struct Pack {
    pub id: String,
    pub title: String,
    pub language: String,
    pub native: String,
    pub sources: Vec<String>,
    /// The lessons kept, as a deck (duplicates already dropped).
    pub deck: Deck,
}

/// Something wrong with a set, or with one of its lessons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Issue {
    // The set is refused.
    Format(String),
    BadId(String),
    FileName {
        expected: String,
    },
    NotANative(String),
    OwnLanguage,
    TooMany(usize),
    TitleTooLong(usize),
    TopicTooLong {
        topic: String,
        chars: usize,
    },
    BuiltinTopic(String),
    MissingLevel,
    OverCap(Overflow),
    Glyphs {
        field: &'static str,
    },
    /// `oversize` is for curated built-in lessons only (#628).
    Oversize,
    /// Written for speakers of another language than the learner's.
    ForAnotherNative(String),
    /// Teaches another language than the one being learned.
    ForAnotherLanguage(String),
    // Only the lesson is dropped, or nothing is (a note).
    DuplicateInSet,
    DuplicateOfDeck,
    DuplicateOfSet(String),
    OverQuestionCap(Overflow),
    /// Nothing at pre-A1: a learner who starts from zero gets nothing from it.
    NoFirstWords,
    /// At load only: the app now has a topic of this name, so the set's lessons went under
    /// another (its title, else its id) rather than the set being refused.
    TopicRenamed {
        from: String,
        to: String,
    },
}

impl Issue {
    /// A stable name for the skill and `--json` (never translated).
    pub fn code(&self) -> &'static str {
        match self {
            Issue::Format(_) => "format",
            Issue::BadId(_) => "bad_id",
            Issue::FileName { .. } => "file_name",
            Issue::NotANative(_) => "not_a_native",
            Issue::OwnLanguage => "own_language",
            Issue::TooMany(_) => "too_many",
            Issue::TitleTooLong(_) => "title_too_long",
            Issue::TopicTooLong { .. } => "topic_too_long",
            Issue::BuiltinTopic(_) => "builtin_topic",
            Issue::MissingLevel => "missing_level",
            Issue::OverCap(_) => "over_cap",
            Issue::Glyphs { .. } => "glyphs",
            Issue::Oversize => "oversize",
            Issue::ForAnotherNative(_) => "for_another_native",
            Issue::ForAnotherLanguage(_) => "for_another_language",
            Issue::DuplicateInSet => "duplicate_in_set",
            Issue::DuplicateOfDeck => "duplicate_of_deck",
            Issue::DuplicateOfSet(_) => "duplicate_of_set",
            Issue::OverQuestionCap(_) => "over_question_cap",
            Issue::NoFirstWords => "no_first_words",
            Issue::TopicRenamed { .. } => "topic_renamed",
        }
    }

    /// The field of the lesson (or header) the issue is about, when one is.
    pub fn field(&self) -> Option<&'static str> {
        match self {
            Issue::OverCap(o) | Issue::OverQuestionCap(o) => Some(o.field.name()),
            Issue::Glyphs { field } => Some(field),
            Issue::MissingLevel => Some("level"),
            Issue::TopicTooLong { .. } | Issue::BuiltinTopic(_) => Some("topic"),
            Issue::TitleTooLong(_) => Some("title"),
            Issue::BadId(_) | Issue::FileName { .. } => Some("id"),
            Issue::NotANative(_) | Issue::ForAnotherNative(_) => Some("native"),
            Issue::OwnLanguage | Issue::ForAnotherLanguage(_) => Some("language"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// 1-based lesson number in the file, when the issue is one lesson's.
    pub phrase: Option<usize>,
    pub say: Option<String>,
    /// That lesson's CEFR level, when it has one.
    pub level: Option<String>,
    pub issue: Issue,
}

impl Finding {
    fn set(issue: Issue) -> Finding {
        Finding { phrase: None, say: None, level: None, issue }
    }

    fn lesson(n: usize, p: &Phrase, issue: Issue) -> Finding {
        Finding { phrase: Some(n), say: Some(p.say.clone()), level: p.level.clone(), issue }
    }

    /// Whether this keeps the whole set out.
    pub fn refuses(&self) -> bool {
        !matches!(
            self.issue,
            Issue::DuplicateInSet
                | Issue::DuplicateOfDeck
                | Issue::DuplicateOfSet(_)
                | Issue::OverQuestionCap(_)
                | Issue::NoFirstWords
                | Issue::TopicRenamed { .. }
        )
    }

    /// Whether this drops its lesson (and only it).
    pub fn drops_lesson(&self) -> bool {
        !self.refuses() && self.phrase.is_some()
    }
}

/// The log line; what the learner reads lives in `lang/text.rs` (#620).
impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let (Some(n), Some(say)) = (self.phrase, &self.say) {
            write!(f, "lesson {n} ({say:?}): ")?;
        }
        match &self.issue {
            Issue::Format(e) => write!(f, "not a lesson set: {e}"),
            Issue::BadId(id) => write!(f, "id {id:?}: use lowercase ASCII, digits and '-', at most {MAX_ID_CHARS}"),
            Issue::FileName { expected } => write!(f, "the file must be named {expected}"),
            Issue::NotANative(n) => write!(f, "native {n:?} is not a language the app speaks (pt-BR, en)"),
            Issue::OwnLanguage => write!(f, "the set teaches the language it is written in"),
            Issue::TooMany(n) => write!(f, "{n} lessons; a set holds at most {MAX_PHRASES}"),
            Issue::TitleTooLong(n) => write!(f, "title has {n} characters; at most {MAX_TITLE_CHARS}"),
            Issue::TopicTooLong { topic, chars } => {
                write!(f, "topic {topic:?} has {chars} characters; at most {MAX_TOPIC_CHARS}")
            }
            Issue::BuiltinTopic(t) => write!(f, "topic {t:?} is a built-in topic; give the set its own"),
            Issue::MissingLevel => write!(f, "no `level`; every lesson of a set needs one"),
            Issue::OverCap(o) => write!(f, "`{}` has {} words; its level allows {}", o.field.name(), o.words, o.cap),
            Issue::Glyphs { field } => write!(f, "`{field}` has letters the app cannot draw"),
            Issue::Oversize => write!(f, "`oversize` is for built-in lessons; shorten the lesson instead"),
            Issue::ForAnotherNative(n) => write!(f, "written for {n} speakers"),
            Issue::ForAnotherLanguage(l) => write!(f, "teaches {l:?}, not the language being learned"),
            Issue::DuplicateInSet => write!(f, "repeats an earlier lesson of this set; dropped"),
            Issue::DuplicateOfDeck => write!(f, "the built-in lessons already teach it; dropped"),
            Issue::DuplicateOfSet(id) => write!(f, "the set {id:?} already teaches it; dropped"),
            Issue::OverQuestionCap(o) => {
                write!(
                    f,
                    "`{}` has {} words; a question at its level allows {}; dropped",
                    o.field.name(),
                    o.words,
                    o.cap
                )
            }
            Issue::NoFirstWords => write!(f, "no PRE-A1 lessons: a learner starting from zero gets none of it"),
            Issue::TopicRenamed { from, to } => {
                write!(f, "topic {from:?} is now built in; the set's lessons are under {to:?}")
            }
        }
    }
}

/// What checking a set gave: the set when nothing refuses it, and every finding.
#[derive(Debug, Clone)]
pub struct Checked {
    pub pack: Option<Pack>,
    pub findings: Vec<Finding>,
}

/// Checks the set in `src` for a learner whose own language is `learner`,
/// against `base` (what the learner already has: the deck and the sets
/// merged before this one). `stem` is the file's name without `.toml`, when
/// it comes from a file in [`DIR`].
pub fn check(src: &str, stem: Option<&str>, learner: Native, base: &Deck) -> Checked {
    let refused = |issue| Checked { pack: None, findings: vec![Finding::set(issue)] };
    let file: PackFile = match toml::from_str(src) {
        Ok(f) => f,
        Err(e) => return refused(Issue::Format(e.message().to_string())),
    };
    let h = file.pack;
    let mut findings = header_findings(&h, stem, learner, base);
    if file.phrases.len() > MAX_PHRASES {
        findings.push(Finding::set(Issue::TooMany(file.phrases.len())));
    }
    if findings.iter().any(Finding::refuses) {
        return Checked { pack: None, findings };
    }
    let mut table = toml::Table::new();
    table.insert("language".into(), h.language.clone().into());
    table.insert("native".into(), h.native.clone().into());
    table.insert("title".into(), h.title.clone().into());
    table.insert("phrase".into(), toml::Value::Array(file.phrases.into_iter().map(toml::Value::Table).collect()));
    let deck = match toml::to_string(&table).map_err(anyhow::Error::from).and_then(|s| Deck::parse(&s)) {
        Ok(d) => d,
        Err(e) => return refused(Issue::Format(format!("{e:#}"))),
    };
    let topics = builtin_topics(base);
    for (i, p) in deck.phrases.iter().enumerate() {
        findings.extend(lesson_refusals(p, &topics).into_iter().map(|issue| Finding::lesson(i + 1, p, issue)));
    }
    if findings.iter().any(Finding::refuses) {
        return Checked { pack: None, findings };
    }
    let (deck, dropped) = without_repeats(deck, base);
    findings.extend(dropped);
    if !deck.phrases.iter().any(|p| p.level.as_deref() == Some(PRE_A1)) {
        findings.push(Finding::set(Issue::NoFirstWords));
    }
    let pack = Pack { id: h.id, title: h.title, language: h.language, native: h.native, sources: h.sources, deck };
    Checked { pack: Some(pack), findings }
}

fn header_findings(h: &Header, stem: Option<&str>, learner: Native, base: &Deck) -> Vec<Finding> {
    let mut out = Vec::new();
    let id_ok = !h.id.is_empty()
        && h.id.chars().count() <= MAX_ID_CHARS
        && h.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if !id_ok {
        out.push(Finding::set(Issue::BadId(h.id.clone())));
    }
    if id_ok && stem.is_some_and(|s| s != h.id) {
        out.push(Finding::set(Issue::FileName { expected: format!("{}.toml", h.id) }));
    }
    match Native::parse(&h.native) {
        None => out.push(Finding::set(Issue::NotANative(h.native.clone()))),
        Some(n) if n.is(&h.language) => out.push(Finding::set(Issue::OwnLanguage)),
        Some(n) if n != learner => out.push(Finding::set(Issue::ForAnotherNative(h.native.clone()))),
        Some(_) => {}
    }
    if h.language != base.language {
        out.push(Finding::set(Issue::ForAnotherLanguage(h.language.clone())));
    }
    let title = h.title.trim().chars().count();
    if title > MAX_TITLE_CHARS {
        out.push(Finding::set(Issue::TitleTooLong(title)));
    }
    if title == 0 {
        out.push(Finding::set(Issue::Format("empty `title`".into())));
    }
    if !font::supports(&h.title) {
        out.push(Finding::set(Issue::Glyphs { field: "title" }));
    }
    out
}

/// Built-in topic names a set may not take, in both natives' words, so a
/// set never blends into a built-in topic (or reads like one).
fn builtin_topics(base: &Deck) -> HashSet<String> {
    let mut out: HashSet<String> = base.phrases.iter().map(|p| p.topic.clone()).collect();
    for (pt, en) in TOPICS {
        out.insert(pt.to_string());
        out.insert(en.to_string());
    }
    out
}

fn lesson_refusals(p: &Phrase, builtin: &HashSet<String>) -> Vec<Issue> {
    let mut out = Vec::new();
    match p.level.as_deref() {
        None => out.push(Issue::MissingLevel),
        Some(l) if LEVELS.contains(&l) => out.extend(limits::over_hard_caps(p).into_iter().map(Issue::OverCap)),
        Some(_) => {}
    }
    if p.oversize.is_some() {
        out.push(Issue::Oversize);
    }
    let chars = p.topic.chars().count();
    if chars > MAX_TOPIC_CHARS {
        out.push(Issue::TopicTooLong { topic: p.topic.clone(), chars });
    }
    if builtin.contains(&p.topic) {
        out.push(Issue::BuiltinTopic(p.topic.clone()));
    }
    let texts = [
        ("topic", Some(p.topic.as_str())),
        ("say", Some(p.say.as_str())),
        ("short", p.short.as_deref()),
        ("polished", p.polished.as_deref()),
        ("meaning", Some(p.meaning.as_str())),
        ("situation", p.situation.as_deref()),
        ("tip", p.tip.as_deref()),
        ("respelling", p.respelling.as_deref()),
        ("ask", p.ask.as_deref()),
    ];
    let accept = p.accept.iter().map(|a| ("accept", Some(a.as_str())));
    for (field, text) in texts.into_iter().chain(accept) {
        if text.is_some_and(|t| !font::supports(t)) {
            out.push(Issue::Glyphs { field });
            break;
        }
    }
    out
}

/// The set without the lessons `base` (or the set itself, earlier) already
/// teaches, or past their question caps; each drop is a finding naming
/// where the lesson is already taught (the deck, or a set by its id).
fn without_repeats(mut deck: Deck, base: &Deck) -> (Deck, Vec<Finding>) {
    let key = |s: &str| crate::speech::matcher::normalize(s).join(" ");
    let mut taught: std::collections::HashMap<String, Option<String>> = Default::default();
    for p in &base.phrases {
        let owner = p.set.clone();
        taught.insert(key(&p.say), owner.clone());
        if let Some(a) = &p.ask {
            taught.insert(format!("?{}", key(a)), owner);
        }
    }
    let mut seen_here: HashSet<String> = HashSet::new();
    let mut findings = Vec::new();
    let mut kept = Vec::with_capacity(deck.phrases.len());
    for (i, p) in std::mem::take(&mut deck.phrases).into_iter().enumerate() {
        let keys: Vec<String> =
            std::iter::once(key(&p.say)).chain(p.ask.as_deref().map(|a| format!("?{}", key(a)))).collect();
        let issue = if let Some(owner) = keys.iter().find_map(|k| taught.get(k)) {
            Some(owner.clone().map_or(Issue::DuplicateOfDeck, Issue::DuplicateOfSet))
        } else if keys.iter().any(|k| seen_here.contains(k)) {
            Some(Issue::DuplicateInSet)
        } else {
            limits::over_question_caps(&p).into_iter().next().map(Issue::OverQuestionCap)
        };
        match issue {
            Some(issue) => findings.push(Finding::lesson(i + 1, &p, issue)),
            None => {
                seen_here.extend(keys);
                kept.push(p);
            }
        }
    }
    deck.phrases = kept;
    (deck, findings)
}

/// The header of a set, read alone (for listing sets of every language).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    pub id: String,
    pub title: String,
    pub language: String,
    pub native: String,
}

/// The header of the set in `src`, or None when it is not a set.
pub fn about(src: &str) -> Option<About> {
    let h = toml::from_str::<PackFile>(src).ok()?.pack;
    Some(About { id: h.id, title: h.title, language: h.language, native: h.native })
}

/// The `.toml` files of `dir`, by name.
pub fn files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<PathBuf> =
        entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "toml")).collect();
    files.sort();
    files
}

/// The file in `dir` holding set `id`: named after it, or saying it in its header.
pub fn file_of(dir: &Path, id: &str) -> Option<PathBuf> {
    files(dir).into_iter().find(|f| {
        f.file_stem().is_some_and(|s| s == id)
            || std::fs::read_to_string(f).ok().and_then(|src| about(&src)).is_some_and(|a| a.id == id)
    })
}

/// One file of [`DIR`] and what became of it.
#[derive(Debug, Clone)]
pub struct Report {
    pub file: PathBuf,
    /// The set's header, when it was read (title, id…); its lessons are in the deck.
    pub id: Option<String>,
    pub title: Option<String>,
    pub loaded: bool,
    pub findings: Vec<Finding>,
}

/// Adds every set in `dir` meant for this learner to `deck` (sorted by file
/// name, each checked against the deck and the sets before it). Sets for
/// another learned language are left alone without a report: they belong to
/// another deck. Every other file gets a report, loaded or not.
pub fn apply(deck: &mut Deck, learner: Native, dir: &Path) -> Vec<Report> {
    apply_except(deck, learner, dir, None)
}

/// [`apply`] leaving out the installed set `skip` (by id): checking a new
/// version of a set must not find its lessons already taught by the old one.
pub fn apply_except(deck: &mut Deck, learner: Native, dir: &Path, skip: Option<&str>) -> Vec<Report> {
    let files = files(dir);
    let mut out = Vec::new();
    for file in files {
        let src = match std::fs::read_to_string(&file) {
            Ok(s) => s,
            Err(e) => {
                let finding = Finding::set(Issue::Format(e.to_string()));
                out.push(Report { file, id: None, title: None, loaded: false, findings: vec![finding] });
                continue;
            }
        };
        if skip.is_some() && about(&src).is_some_and(|a| Some(a.id.as_str()) == skip) {
            continue;
        }
        let stem = file.file_stem().and_then(|s| s.to_str()).map(str::to_string);
        let mut checked = check(&src, stem.as_deref(), learner, deck);
        if checked.findings.iter().filter(|f| f.refuses()).all(|f| matches!(f.issue, Issue::BuiltinTopic(_)))
            && let Some((renamed_src, notes)) = away_from_builtin_topics(&src, deck)
        {
            let again = check(&renamed_src, stem.as_deref(), learner, deck);
            if again.pack.is_some() {
                checked = again;
                checked.findings.extend(notes.into_iter().map(Finding::set));
            }
        }
        if checked.findings.iter().any(|f| matches!(f.issue, Issue::ForAnotherLanguage(_))) {
            continue;
        }
        let header = toml::from_str::<PackFile>(&src).ok().map(|f| f.pack);
        let (id, title) = header.map_or((None, None), |h| (Some(h.id), Some(h.title)));
        let loaded = checked.pack.is_some();
        if let Some(pack) = checked.pack {
            let mut phrases = pack.deck.phrases;
            for p in &mut phrases {
                p.set = Some(pack.id.clone());
            }
            deck.phrases.extend(phrases);
            deck.sets.push(super::deck::SetInfo { id: pack.id, title: pack.title });
        }
        out.push(Report { file, id, title, loaded, findings: checked.findings });
    }
    out
}

/// An installed set whose topic the app has since taken as a built-in one: the same set with its
/// clashing topics moved under its title (lowercase), or its id when the title is taken too.
/// `None` when nothing clashes or the file does not parse; `pack check` refuses such a set anyway.
fn away_from_builtin_topics(src: &str, base: &Deck) -> Option<(String, Vec<Issue>)> {
    let mut file: toml::Table = toml::from_str(src).ok()?;
    let builtin = builtin_topics(base);
    let header = file.get("pack")?.as_table()?;
    let short = |s: &str| s.chars().take(MAX_TOPIC_CHARS).collect::<String>().trim().to_string();
    let title = short(&header.get("title")?.as_str()?.to_lowercase());
    let id = short(header.get("id")?.as_str()?);
    let to = [title, id].into_iter().find(|t| !t.is_empty() && !builtin.contains(t))?;
    let mut notes = Vec::new();
    for phrase in file.get_mut("phrase")?.as_array_mut()? {
        let topic = phrase.get_mut("topic")?;
        let from = topic.as_str()?.to_string();
        if builtin.contains(&from) {
            *topic = to.clone().into();
            let note = Issue::TopicRenamed { from, to: to.clone() };
            if !notes.contains(&note) {
                notes.push(note);
            }
        }
    }
    if notes.is_empty() {
        return None;
    }
    toml::to_string(&file).ok().map(|s| (s, notes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learn::path;
    use std::collections::HashMap;

    const HEAD: &str = "[pack]\nid = 'sre-on-call'\ntitle = 'Plantão de SRE'\nlanguage = 'en'\nnative = 'pt-BR'\n";

    /// One valid lesson of the set's own topic.
    fn lesson(level: &str, say: &str) -> String {
        format!(
            "\n[[phrase]]\ntopic = 'plantão de sre'\nlevel = '{level}'\nsituation = 'O alarme toca de madrugada.'\n\
             say = \"{say}\"\nmeaning = 'significado'\n"
        )
    }

    fn set(lessons: &[String]) -> String {
        format!("{HEAD}{}", lessons.concat())
    }

    fn valid() -> String {
        set(&[lesson("PRE-A1", "Pager"), lesson("A1", "The pager went off"), lesson("A2", "I'm on call this week")])
    }

    fn base() -> Deck {
        Deck::builtin_for("en", Native::PtBr).unwrap()
    }

    fn issues(src: &str) -> Vec<Issue> {
        check(src, Some("sre-on-call"), Native::PtBr, &base()).findings.into_iter().map(|f| f.issue).collect()
    }

    fn refused(src: &str) -> Vec<Issue> {
        let c = check(src, Some("sre-on-call"), Native::PtBr, &base());
        assert!(c.pack.is_none(), "expected the set to be refused, got {:?}", c.findings);
        c.findings.into_iter().map(|f| f.issue).collect()
    }

    fn install(dir: &Path, name: &str, src: &str) {
        std::fs::create_dir_all(dir.join(DIR)).unwrap();
        std::fs::write(dir.join(DIR).join(name), src).unwrap();
    }

    #[test]
    fn a_valid_set_adds_its_lessons_and_topic_and_keeps_every_built_in_one() {
        let dir = tempfile::tempdir().unwrap();
        install(dir.path(), "sre-on-call.toml", &valid());
        let before = base();
        let deck = Deck::load("en", Native::PtBr, dir.path()).unwrap();
        assert_eq!(deck.phrases.len(), before.phrases.len() + 3);
        for (a, b) in before.phrases.iter().zip(&deck.phrases) {
            assert_eq!(a.say, b.say, "built-in phrases keep their place and order");
        }
        assert!(deck.topics().contains(&"plantão de sre".to_string()));
        let added: Vec<&Phrase> = deck.phrases.iter().filter(|p| p.set.is_some()).collect();
        assert_eq!(added.len(), 3);
        assert!(added.iter().all(|p| p.set.as_deref() == Some("sre-on-call")));
    }

    #[test]
    fn a_set_also_adds_to_a_custom_deck() {
        let dir = tempfile::tempdir().unwrap();
        let custom = "language='en'\nnative='pt-BR'\ntitle='t'\n[[phrase]]\nsay='Hello'\nmeaning='Olá'\n";
        std::fs::write(dir.path().join("en.toml"), custom).unwrap();
        install(dir.path(), "sre-on-call.toml", &valid());
        let says: Vec<String> =
            Deck::load("en", Native::PtBr, dir.path()).unwrap().phrases.into_iter().map(|p| p.say).collect();
        assert_eq!(says, ["Hello", "Pager", "The pager went off", "I'm on call this week"]);
    }

    #[test]
    fn a_broken_set_never_stops_the_deck_or_the_other_sets() {
        let dir = tempfile::tempdir().unwrap();
        install(dir.path(), "aaa-broken.toml", "this is not toml [[[");
        install(dir.path(), "sre-on-call.toml", &valid());
        let deck = Deck::load("en", Native::PtBr, dir.path()).unwrap();
        assert_eq!(deck.phrases.iter().filter(|p| p.set.is_some()).count(), 3);
        let reports = apply(&mut base(), Native::PtBr, &dir.path().join(DIR));
        assert!(!reports[0].loaded && matches!(reports[0].findings[0].issue, Issue::Format(_)));
        assert!(reports[1].loaded);
    }

    #[test]
    fn a_set_that_is_not_a_set_is_refused() {
        assert!(matches!(refused("say = 'x'")[..], [Issue::Format(_)]));
        let unknown_field = valid().replace("meaning =", "colour = 'red'\nmeaning =");
        assert!(matches!(refused(&unknown_field)[..], [Issue::Format(_)]), "a misspelt field is not ignored");
        assert!(matches!(refused(HEAD)[..], [Issue::Format(_)]), "a set with no lessons");
    }

    #[test]
    fn an_id_must_be_plain_and_match_its_file() {
        let bad = valid().replace("id = 'sre-on-call'", "id = 'SRE on call'");
        assert!(refused(&bad).contains(&Issue::BadId("SRE on call".into())));
        let c = check(&valid(), Some("my-copy"), Native::PtBr, &base());
        assert!(c.pack.is_none());
        assert_eq!(c.findings[0].issue, Issue::FileName { expected: "sre-on-call.toml".into() });
        assert!(check(&valid(), None, Native::PtBr, &base()).pack.is_some(), "a file to check may have any name");
    }

    #[test]
    fn a_set_must_be_written_for_the_learner_and_not_teach_its_own_language() {
        assert!(
            refused(&valid().replace("native = 'pt-BR'", "native = 'fr'")).contains(&Issue::NotANative("fr".into()))
        );
        let own = valid().replace("language = 'en'", "language = 'pt-BR'");
        assert!(refused(&own).contains(&Issue::OwnLanguage));
        let english =
            valid().replace("native = 'pt-BR'", "native = 'en'").replace("language = 'en'", "language = 'es'");
        let c = check(&english, Some("sre-on-call"), Native::PtBr, &base());
        assert!(c.findings.iter().any(|f| f.issue == Issue::ForAnotherNative("en".into())));
    }

    #[test]
    fn a_set_for_another_language_is_left_to_that_deck_without_a_report() {
        let dir = tempfile::tempdir().unwrap();
        install(dir.path(), "sre-on-call.toml", &valid().replace("language = 'en'", "language = 'es'"));
        let mut deck = base();
        let before = deck.phrases.len();
        assert!(apply(&mut deck, Native::PtBr, &dir.path().join(DIR)).is_empty());
        assert_eq!(deck.phrases.len(), before);
    }

    #[test]
    fn a_set_has_a_size_and_short_names() {
        let many: Vec<String> = (0..=MAX_PHRASES).map(|i| lesson("A1", &format!("Pager number {i}"))).collect();
        assert!(refused(&set(&many)).contains(&Issue::TooMany(MAX_PHRASES + 1)));
        let long_title = valid().replace("Plantão de SRE", &"t".repeat(MAX_TITLE_CHARS + 1));
        assert!(refused(&long_title).contains(&Issue::TitleTooLong(MAX_TITLE_CHARS + 1)));
        let topic = "t".repeat(MAX_TOPIC_CHARS + 1);
        let long_topic = valid().replace("plantão de sre", &topic);
        assert!(refused(&long_topic).contains(&Issue::TopicTooLong { topic, chars: MAX_TOPIC_CHARS + 1 }));
    }

    #[test]
    fn a_set_cannot_take_a_built_in_topic_in_either_language() {
        for name in ["trabalho", "work", "viagem"] {
            let src = valid().replace("plantão de sre", name);
            assert!(refused(&src).contains(&Issue::BuiltinTopic(name.into())), "{name}");
        }
    }

    #[test]
    fn an_installed_set_whose_topic_became_built_in_still_loads_under_its_title() {
        // A newer app may bring a built-in topic with the set's name. `pack check` still refuses
        // that (the author picks another), but a set already installed must not vanish.
        let dir = tempfile::tempdir().unwrap();
        install(dir.path(), "sre-on-call.toml", &valid().replace("plantão de sre", "trabalho"));
        let reports = apply(&mut base(), Native::PtBr, &dir.path().join(DIR));
        assert!(reports[0].loaded, "{:?}", reports[0].findings);
        let renamed = Issue::TopicRenamed { from: "trabalho".into(), to: "plantão de sre".into() };
        assert!(reports[0].findings.iter().any(|f| f.issue == renamed && !f.refuses()), "{:?}", reports[0].findings);
        let deck = Deck::load("en", Native::PtBr, dir.path()).unwrap();
        let mine: Vec<&Phrase> = deck.phrases.iter().filter(|p| p.set.is_some()).collect();
        assert_eq!(mine.len(), 3);
        assert!(
            mine.iter().all(|p| p.topic == "plantão de sre"),
            "the set's lessons stay apart from the built-in topic"
        );
    }

    #[test]
    fn a_renamed_topic_falls_back_to_the_id_when_the_title_is_taken_too() {
        let dir = tempfile::tempdir().unwrap();
        let src =
            valid().replace("plantão de sre", "trabalho").replace("title = 'Plantão de SRE'", "title = 'Trabalho'");
        install(dir.path(), "sre-on-call.toml", &src);
        let reports = apply(&mut base(), Native::PtBr, &dir.path().join(DIR));
        assert!(reports[0].loaded, "{:?}", reports[0].findings);
        let deck = Deck::load("en", Native::PtBr, dir.path()).unwrap();
        assert!(deck.phrases.iter().filter(|p| p.set.is_some()).all(|p| p.topic == "sre-on-call"));
    }

    #[test]
    fn every_lesson_needs_a_level() {
        let src = set(&[lesson("A1", "Pager"), lesson("A1", "Ack the page").replace("level = 'A1'\n", "")]);
        let c = check(&src, None, Native::PtBr, &base());
        assert!(c.pack.is_none());
        assert_eq!((c.findings[0].phrase, &c.findings[0].issue), (Some(2), &Issue::MissingLevel));
    }

    #[test]
    fn a_lesson_past_its_levels_hard_cap_refuses_the_set_naming_the_lesson_and_field() {
        let long = ["word"; 8].join(" ");
        let src = set(&[lesson("A1", "Pager"), lesson("A1", &long)]);
        let c = check(&src, None, Native::PtBr, &base());
        assert!(c.pack.is_none());
        let f = &c.findings[0];
        assert_eq!(f.phrase, Some(2));
        assert!(matches!(&f.issue, Issue::OverCap(o) if o.field.name() == "say" && o.words == 8 && o.cap == 7));
        assert!(f.to_string().starts_with("lesson 2 (\"word word"), "{f}");
    }

    #[test]
    fn a_set_cannot_excuse_a_long_lesson() {
        let long = ["word"; 9].join(" ");
        let excused = lesson("A1", &long).replace("say =", "oversize = 'it must be long'\nsay =");
        let issues = refused(&set(&[lesson("PRE-A1", "Pager"), excused]));
        assert!(issues.contains(&Issue::Oversize), "{issues:?}");
    }

    #[test]
    fn letters_the_app_cannot_draw_refuse_the_set() {
        let src = valid().replace("meaning = 'significado'", "meaning = '意味'");
        assert!(refused(&src).contains(&Issue::Glyphs { field: "meaning" }));
        let title = valid().replace("Plantão de SRE", "SRE 🔥");
        assert!(refused(&title).contains(&Issue::Glyphs { field: "title" }));
    }

    #[test]
    fn a_lesson_the_deck_already_teaches_is_dropped_alone() {
        let src = set(&[lesson("PRE-A1", "Pager"), lesson("A2", "Is breakfast included?")]);
        let c = check(&src, None, Native::PtBr, &base());
        let pack = c.pack.expect("a repeat never refuses the set");
        assert_eq!(pack.deck.phrases.len(), 1);
        assert_eq!((c.findings[0].phrase, &c.findings[0].issue), (Some(2), &Issue::DuplicateOfDeck));
    }

    #[test]
    fn a_question_the_deck_already_asks_is_dropped_even_with_another_answer() {
        let asked = lesson("A2", "Yes, for two nights").replace("say =", "ask = 'Hi, are you checking in?'\nsay =");
        let c = check(&set(&[lesson("PRE-A1", "Pager"), asked]), None, Native::PtBr, &base());
        assert_eq!(c.findings[0].issue, Issue::DuplicateOfDeck);
        assert_eq!(c.pack.unwrap().deck.phrases.len(), 1);
    }

    #[test]
    fn a_lesson_repeated_inside_the_set_keeps_its_first_copy() {
        let c = check(&set(&[lesson("PRE-A1", "Pager"), lesson("A1", "pager!")]), None, Native::PtBr, &base());
        assert_eq!((c.findings[0].phrase, &c.findings[0].issue), (Some(2), &Issue::DuplicateInSet));
        assert_eq!(c.pack.unwrap().deck.phrases[0].say, "Pager");
    }

    #[test]
    fn a_lesson_another_set_teaches_is_dropped_and_names_that_set() {
        let dir = tempfile::tempdir().unwrap();
        install(dir.path(), "sre-on-call.toml", &valid());
        let other = set(&[lesson("PRE-A1", "Pager"), lesson("A1", "Wake up the database")])
            .replace("id = 'sre-on-call'", "id = 'zz-dba'")
            .replace("plantão de sre", "plantão de dba");
        install(dir.path(), "zz-dba.toml", &other);
        let reports = apply(&mut base(), Native::PtBr, &dir.path().join(DIR));
        assert!(reports[1].loaded);
        assert_eq!(reports[1].findings[0].issue, Issue::DuplicateOfSet("sre-on-call".into()));
    }

    #[test]
    fn a_question_past_its_question_caps_is_dropped_alone() {
        // 6 words fits any A1 phrase but not the answer to an A1 question (5).
        let asked = lesson("A1", "I will look at it now").replace("say =", "ask = 'Can you check the alert?'\nsay =");
        let c = check(&set(&[lesson("PRE-A1", "Pager"), asked]), None, Native::PtBr, &base());
        assert!(matches!(&c.findings[0].issue, Issue::OverQuestionCap(o) if o.cap == 5));
        assert!(c.findings[0].drops_lesson() && !c.findings[0].refuses());
        assert_eq!(c.pack.unwrap().deck.phrases.len(), 1);
    }

    #[test]
    fn a_set_with_no_first_words_says_so_and_still_loads() {
        let c = check(&set(&[lesson("A1", "The pager went off")]), None, Native::PtBr, &base());
        assert!(c.pack.is_some());
        assert_eq!(c.findings, vec![Finding { phrase: None, say: None, level: None, issue: Issue::NoFirstWords }]);
        assert!(issues(&valid()).is_empty(), "a set with pre-A1 lessons has nothing to say");
    }

    #[test]
    fn a_beginner_who_ticks_the_set_gets_its_first_words_first() {
        let dir = tempfile::tempdir().unwrap();
        let src = set(&[
            lesson("A2", "I'm on call this week"),
            lesson("A1", "The pager went off"),
            lesson("PRE-A1", "Pager"),
            lesson("PRE-A1", "Outage"),
        ]);
        install(dir.path(), "sre-on-call.toml", &src);
        let deck = Deck::load("en", Native::PtBr, dir.path()).unwrap();
        let topics = vec!["plantão de sre".to_string()];
        let pre_a1 = deck.selection(&topics, PRE_A1);
        let says: Vec<&str> = pre_a1.iter().map(|&i| deck.phrases[i].say.as_str()).collect();
        assert_eq!(says, ["Pager", "Outage"], "a pre-A1 learner sees only the set's first words");
        let all = deck.selection(&topics, "B1");
        let first = path::unlocked(&deck.phrases, &all, &HashMap::new());
        assert!(first.iter().take(2).all(|&i| deck.phrases[i].level.as_deref() == Some(PRE_A1)));
    }

    #[test]
    fn a_set_is_found_by_its_file_name_or_by_the_id_inside() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("sre-on-call.toml"), HEAD).unwrap();
        std::fs::write(dir.path().join("renamed.toml"), HEAD.replace("sre-on-call", "boulder")).unwrap();
        assert_eq!(file_of(dir.path(), "sre-on-call"), Some(dir.path().join("sre-on-call.toml")));
        assert_eq!(file_of(dir.path(), "boulder"), Some(dir.path().join("renamed.toml")), "a file renamed by hand");
        assert_eq!(file_of(dir.path(), "gone"), None);
        assert_eq!(file_of(&dir.path().join("missing"), "boulder"), None, "no folder yet");
    }
}
