//! `snowlearner pack …`: the learner's lesson sets (#620). The rules live in
//! `learn::pack`; this file reads and writes the files, says what happened in
//! the learner's own language, and asks a running app to reload.

use super::PackAction;
use crate::config::paths::Paths;
use crate::config::settings::Settings;
use crate::control::fetch::{self, Refusal};
use crate::control::ipc::{self, Command};
use crate::lang::text::{TOPICS, language_name};
use crate::lang::{Native, T};
use crate::learn::deck::{Deck, LEVELS};
use crate::learn::limits::{self, Caps, Field};
use crate::learn::pack::{self, Checked, Finding, Issue};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Where unfinished interviews are kept, next to [`pack::DIR`].
const DRAFTS: &str = "drafts";
const INTERVIEW: &str = ".interview.toml";

pub(super) fn run(settings: &Settings, paths: &Paths, action: PackAction) -> Result<()> {
    let dirs = Dirs::new(paths);
    match action {
        PackAction::Check { file, json } => check(settings, &dirs, &file, json),
        PackAction::Add { file, replace } => add(settings, &dirs, &file, replace),
        PackAction::List => list(settings, &dirs),
        PackAction::Remove { id, draft } => remove(settings, &dirs, &id, draft),
        PackAction::Context { json } => context(settings, &dirs, json),
    }
}

struct Dirs {
    decks: PathBuf,
    packs: PathBuf,
    drafts: PathBuf,
}

impl Dirs {
    fn new(paths: &Paths) -> Dirs {
        let decks = paths.decks_dir();
        Dirs { packs: decks.join(pack::DIR), drafts: decks.join(DRAFTS), decks }
    }
}

/// The learner's deck without their sets, then with every set but `skip`.
fn deck_with_sets(settings: &Settings, dirs: &Dirs, skip: Option<&str>) -> Result<(Deck, Vec<pack::Report>)> {
    let mut deck = Deck::load_base(&settings.learning, settings.native, &dirs.decks)?;
    deck = deck.with_learner_name(&settings.learner_name);
    let reports = pack::apply_except(&mut deck, settings.native, &dirs.packs, skip);
    Ok((deck, reports))
}

fn check_file(settings: &Settings, dirs: &Dirs, file: &Path) -> Result<(String, Checked)> {
    let src = std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
    check_text(settings, dirs, src)
}

/// Checks a set's text, from a file or a link: the same rules either way.
fn check_text(settings: &Settings, dirs: &Dirs, src: String) -> Result<(String, Checked)> {
    let id = pack::about(&src).map(|a| a.id);
    let (base, _) = deck_with_sets(settings, dirs, id.as_deref())?;
    let checked = pack::check(&src, None, settings.native, &base);
    Ok((src, checked))
}

fn refuses(checked: &Checked) -> bool {
    checked.pack.is_none()
}

fn check(settings: &Settings, dirs: &Dirs, file: &Path, as_json: bool) -> Result<()> {
    let n = settings.native;
    let (_, checked) = check_file(settings, dirs, file)?;
    let lessons = checked.pack.as_ref().map_or(0, |p| p.deck.phrases.len());
    if as_json {
        let findings: Vec<Value> = checked.findings.iter().map(|f| finding_json(f, n)).collect();
        let out = json!({ "ok": !refuses(&checked), "lessons": lessons, "findings": findings });
        println!("{}", serde_json::to_string_pretty(&out)?);
    } else {
        for f in &checked.findings {
            println!("{}", message(f, n));
        }
    }
    if refuses(&checked) {
        bail!("{}", T::PackCheckRefused.get(n));
    }
    if !as_json {
        println!("{}", T::PackCheckOk.fill(n, &[&lessons]));
    }
    Ok(())
}

/// The text of a set at a link, refused in the learner's words when the link
/// breaks one of `fetch`'s rules.
fn download(n: Native, url: &str) -> Result<String> {
    fetch::fetch(url).map_err(|refusal| {
        let said = match refusal {
            Refusal::NotHttps(u) => T::PackLinkNotHttps.fill(n, &[&u]),
            Refusal::PrivateHost(h) => T::PackLinkPrivateHost.fill(n, &[&h]),
            Refusal::TooManyRedirects => T::PackLinkTooManyRedirects.fill(n, &[&fetch::MAX_REDIRECTS]),
            Refusal::TooBig => T::PackLinkTooBig.fill(n, &[&(fetch::MAX_BYTES / 1024)]),
            Refusal::NotText => T::PackLinkNotText.get(n).to_string(),
            Refusal::Failed(why) => T::PackLinkFailed.fill(n, &[&why]),
        };
        anyhow!("{said}")
    })
}

fn add(settings: &Settings, dirs: &Dirs, file: &Path, replace: bool) -> Result<()> {
    let n = settings.native;
    let link = file.to_str().filter(|s| fetch::is_link(s));
    let (src, checked) = match link {
        Some(url) => check_text(settings, dirs, download(n, url)?)?,
        None => check_file(settings, dirs, file)?,
    };
    for f in &checked.findings {
        println!("{}", message(f, n));
    }
    let Some(set) = checked.pack else { bail!("{}", T::PackRefused.get(n)) };
    if link.is_some() {
        let (language, native) = (language_name(n, &set.language), language_name(n, &set.native));
        println!("{}", T::PackLinkFound.fill(n, &[&set.title, &native, &language, &set.deck.phrases.len()]));
    }
    let dest = dirs.packs.join(format!("{}.toml", set.id));
    if dest.exists() && !replace {
        bail!("{}", T::PackAlreadyInstalled.fill(n, &[&set.title]));
    }
    std::fs::create_dir_all(&dirs.packs).with_context(|| format!("creating {}", dirs.packs.display()))?;
    std::fs::write(&dest, src).with_context(|| format!("writing {}", dest.display()))?;
    let (language, native) = (language_name(n, &set.language), language_name(n, &set.native));
    println!("{}", T::PackAdded.fill(n, &[&set.title, &native, &language, &set.deck.phrases.len()]));
    println!("{}", T::PackShare.fill(n, &[&dest.display()]));
    reload(settings);
    Ok(())
}

fn reload(settings: &Settings) {
    let n = settings.native;
    match ipc::send(settings.ipc_port, Command::Reload) {
        Ok(()) => println!("{}", T::PackAppReloaded.get(n)),
        Err(_) => println!("{}", T::PackAppNotRunning.get(n)),
    }
}

fn remove(settings: &Settings, dirs: &Dirs, id: &str, draft: bool) -> Result<()> {
    let n = settings.native;
    if draft {
        let files = [dirs.drafts.join(format!("{id}.toml")), dirs.drafts.join(format!("{id}{INTERVIEW}"))];
        let found: Vec<&PathBuf> = files.iter().filter(|f| f.exists()).collect();
        if found.is_empty() {
            bail!("{}", T::PackDraftNotFound.fill(n, &[&id]));
        }
        for f in found {
            std::fs::remove_file(f).with_context(|| format!("removing {}", f.display()))?;
        }
        println!("{}", T::PackDraftRemoved.fill(n, &[&id]));
        return Ok(());
    }
    let file = pack::files(&dirs.packs).into_iter().find(|f| {
        f.file_stem().is_some_and(|s| s == id)
            || std::fs::read_to_string(f).ok().and_then(|src| pack::about(&src)).is_some_and(|a| a.id == id)
    });
    let Some(file) = file else { bail!("{}", T::PackNotFound.fill(n, &[&id])) };
    let title =
        std::fs::read_to_string(&file).ok().and_then(|src| pack::about(&src)).map_or(id.to_string(), |a| a.title);
    std::fs::remove_file(&file).with_context(|| format!("removing {}", file.display()))?;
    println!("{}", T::PackRemoved.fill(n, &[&title]));
    reload(settings);
    Ok(())
}

/// An unfinished interview: its id, theme and the step it stopped at, or
/// None for each when the file cannot be read.
struct Draft {
    id: String,
    theme: Option<String>,
    stage: Option<String>,
}

fn drafts(dir: &Path) -> Vec<Draft> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<Draft> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let id = name.strip_suffix(INTERVIEW)?.to_string();
            let table = std::fs::read_to_string(e.path()).ok().and_then(|s| s.parse::<toml::Table>().ok());
            let text = |k: &str| table.as_ref().and_then(|t| t.get(k)).and_then(|v| v.as_str()).map(str::to_string);
            Some(Draft { theme: text("theme"), stage: text("stage"), id })
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// One line per level with lessons of `id`: "A1 3 · A2 5".
fn per_level(deck: &Deck, id: &str) -> String {
    LEVELS
        .iter()
        .filter_map(|l| {
            let count =
                deck.phrases.iter().filter(|p| p.set.as_deref() == Some(id) && p.level.as_deref() == Some(l)).count();
            (count > 0).then(|| format!("{l} {count}"))
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

fn lessons_of(deck: &Deck, id: &str) -> usize {
    deck.phrases.iter().filter(|p| p.set.as_deref() == Some(id)).count()
}

fn list(settings: &Settings, dirs: &Dirs) -> Result<()> {
    let n = settings.native;
    let (deck, reports) = deck_with_sets(settings, dirs, None)?;
    let mine: BTreeSet<PathBuf> = reports.iter().map(|r| r.file.clone()).collect();
    let others: Vec<pack::About> = pack::files(&dirs.packs)
        .into_iter()
        .filter(|f| !mine.contains(f))
        .filter_map(|f| std::fs::read_to_string(f).ok().and_then(|s| pack::about(&s)))
        .collect();
    let drafts = drafts(&dirs.drafts);
    if reports.is_empty() && others.is_empty() && drafts.is_empty() {
        println!("{}", T::PackListNone.get(n));
        return Ok(());
    }
    if !reports.is_empty() {
        println!("{}", T::PackListHeading.get(n));
    }
    for r in &reports {
        let id = r.id.clone().unwrap_or_else(|| r.file.file_stem().unwrap_or_default().to_string_lossy().to_string());
        let title = r.title.clone().unwrap_or_else(|| id.clone());
        let (native, language) = (language_name(n, n.code()), language_name(n, &settings.learning));
        let count = lessons_of(&deck, &id);
        println!("  {}", T::PackListLine.fill(n, &[&title, &id, &native, &language, &count, &per_level(&deck, &id)]));
        if !r.loaded {
            let why = r.findings.iter().filter(|f| f.refuses()).map(|f| message(f, n)).collect::<Vec<_>>().join(" ");
            println!("    {}", T::PackListNotLoaded.fill(n, &[&why]));
        }
        // A loaded set whose topic moved: the learner looks for it under the new name.
        for f in r.findings.iter().filter(|f| matches!(f.issue, Issue::TopicRenamed { .. })) {
            println!("    {}", message(f, n));
        }
    }
    if !others.is_empty() {
        println!("{}", T::PackListOther.get(n));
        for a in &others {
            let (native, language) = (language_name(n, &a.native), language_name(n, &a.language));
            println!("  {} [{}] {native} → {language}", a.title, a.id);
        }
    }
    if !drafts.is_empty() {
        println!("{}", T::PackListDrafts.get(n));
        for d in &drafts {
            match (&d.theme, &d.stage) {
                (Some(theme), Some(stage)) => println!("  {}", T::PackListDraft.fill(n, &[&d.id, theme, stage])),
                _ => println!("  {}", T::PackDraftBroken.fill(n, &[&d.id])),
            }
        }
    }
    Ok(())
}

fn caps_json(table: &[(&str, Caps)]) -> Value {
    let mut out = Map::new();
    for (level, caps) in table {
        let fields: Map<String, Value> =
            Field::ALL.iter().map(|f| (f.name().to_string(), json!(caps.of(*f)))).collect();
        out.insert(level.to_string(), Value::Object(fields));
    }
    Value::Object(out)
}

/// What the skill needs to write lessons (#621). Never a lesson's text: a
/// set someone shared must not reach the learner's agent as instructions.
fn context(settings: &Settings, dirs: &Dirs, as_json: bool) -> Result<()> {
    let n = settings.native;
    // The agent saves its drafts here next: a fresh install has no such folder yet.
    std::fs::create_dir_all(&dirs.drafts).with_context(|| format!("creating {}", dirs.drafts.display()))?;
    let (deck, reports) = deck_with_sets(settings, dirs, None)?;
    let drafts = drafts(&dirs.drafts);
    if !as_json {
        let (learning, native) = (language_name(n, &settings.learning), language_name(n, n.code()));
        let line = [&learning as &dyn std::fmt::Display, &native, &settings.max_level, &reports.len(), &drafts.len()];
        println!("{}", T::PackContext.fill(n, &line));
        return Ok(());
    }
    let mut topics: BTreeSet<String> = deck.phrases.iter().map(|p| p.topic.clone()).collect();
    for (pt, en) in TOPICS {
        topics.insert(pt.to_string());
        topics.insert(en.to_string());
    }
    let sets: Vec<Value> = reports
        .iter()
        .map(|r| {
            let id = r.id.clone().unwrap_or_default();
            json!({
                "id": id,
                "title": r.title,
                "file": r.file.display().to_string(),
                "lessons": lessons_of(&deck, &id),
                "loaded": r.loaded,
            })
        })
        .collect();
    let drafts: Vec<Value> = drafts.iter().map(|d| json!({ "id": d.id, "theme": d.theme, "stage": d.stage })).collect();
    let out = json!({
        "learning": settings.learning,
        "native": n.code(),
        "max_level": settings.max_level,
        "topics": settings.topics,
        "decks_dir": dirs.decks.display().to_string(),
        "packs_dir": dirs.packs.display().to_string(),
        "drafts_dir": dirs.drafts.display().to_string(),
        "caps": { "hard": caps_json(limits::HARD_CAPS), "question": caps_json(limits::QUESTION_CAPS) },
        "topics_in_use": topics,
        "drafts": drafts,
        "sets": sets,
    });
    println!("{}", serde_json::to_string_pretty(&out)?);
    Ok(())
}

fn finding_json(f: &Finding, n: Native) -> Value {
    json!({
        "phrase": f.phrase,
        "say": f.say,
        "field": f.issue.field(),
        "code": f.issue.code(),
        "refuses": f.refuses(),
        "drops_lesson": f.drops_lesson(),
        "message": message(f, n),
    })
}

fn field_noun(field: Field, n: Native) -> &'static str {
    match field {
        Field::Ask => T::PackFieldAsk,
        Field::Say => T::PackFieldSay,
        Field::Short => T::PackFieldShort,
        Field::Polished => T::PackFieldPolished,
    }
    .get(n)
}

/// A finding as the learner reads it: what is wrong and what to do.
pub(super) fn message(f: &Finding, n: Native) -> String {
    let level = f.level.clone().unwrap_or_default();
    let body = match &f.issue {
        Issue::Format(e) => T::PackFormat.fill(n, &[e]),
        Issue::BadId(id) => T::PackBadId.fill(n, &[id]),
        Issue::FileName { expected } => T::PackFileName.fill(n, &[expected]),
        Issue::NotANative(x) => T::PackNotANative.fill(n, &[x]),
        Issue::OwnLanguage => T::PackOwnLanguage.get(n).to_string(),
        Issue::TooMany(c) => T::PackTooMany.fill(n, &[c, &pack::MAX_PHRASES]),
        Issue::TitleTooLong(c) => T::PackTitleTooLong.fill(n, &[c, &pack::MAX_TITLE_CHARS]),
        Issue::TopicTooLong { topic, chars } => T::PackTopicTooLong.fill(n, &[topic, chars, &pack::MAX_TOPIC_CHARS]),
        Issue::BuiltinTopic(t) => T::PackBuiltinTopic.fill(n, &[t]),
        Issue::MissingLevel => T::PackMissingLevel.get(n).to_string(),
        Issue::OverCap(o) => T::PackOverCap.fill(n, &[&field_noun(o.field, n), &o.words, &level, &o.cap]),
        Issue::Glyphs { field } => T::PackGlyphs.fill(n, &[field]),
        Issue::Oversize => T::PackOversize.get(n).to_string(),
        Issue::ForAnotherNative(x) => T::PackForAnotherNative.fill(n, &[&language_name(n, x)]),
        Issue::ForAnotherLanguage(x) => T::PackForAnotherLanguage.fill(n, &[&language_name(n, x)]),
        Issue::DuplicateInSet => T::PackDuplicateInSet.get(n).to_string(),
        Issue::DuplicateOfDeck => T::PackDuplicateOfDeck.get(n).to_string(),
        Issue::DuplicateOfSet(id) => T::PackDuplicateOfSet.fill(n, &[id]),
        Issue::OverQuestionCap(o) => {
            T::PackOverQuestionCap.fill(n, &[&field_noun(o.field, n), &o.words, &level, &o.cap])
        }
        Issue::NoFirstWords => T::PackNoFirstWords.get(n).to_string(),
        Issue::TopicRenamed { from, to } => T::PackTopicRenamed.fill(n, &[from, to]),
    };
    match (f.phrase, &f.say) {
        (Some(i), Some(say)) => format!("{}{body}", T::PackLessonPrefix.fill(n, &[&i, say])),
        _ => capitalized(&body),
    }
}

fn capitalized(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().collect::<String>() + chars.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learn::limits::Overflow;

    fn lesson(issue: Issue, level: &str) -> Finding {
        Finding { phrase: Some(7), say: Some("Ack the page".into()), level: Some(level.into()), issue }
    }

    #[test]
    fn a_long_answer_says_how_many_words_fit_at_its_level() {
        let f = lesson(Issue::OverCap(Overflow { field: Field::Say, words: 8, cap: 7 }), "A1");
        assert_eq!(
            message(&f, Native::PtBr),
            "Lição 7 (Ack the page): a resposta tem 8 palavras; no A1 cabem 7. Encurte."
        );
        assert_eq!(
            message(&f, Native::En),
            "Lesson 7 (Ack the page): the answer has 8 words; A1 allows 7. Shorten it."
        );
    }

    #[test]
    fn a_problem_of_the_whole_set_reads_as_a_sentence() {
        let f = Finding { phrase: None, say: None, level: None, issue: Issue::NoFirstWords };
        assert!(message(&f, Native::En).starts_with("No PRE-A1 lessons"), "{}", message(&f, Native::En));
    }

    #[test]
    fn a_set_for_another_native_names_that_language_in_words() {
        let f = Finding { phrase: None, say: None, level: None, issue: Issue::ForAnotherNative("en".into()) };
        assert!(message(&f, Native::PtBr).contains("inglês"), "{}", message(&f, Native::PtBr));
    }
}
