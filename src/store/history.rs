//! Practice history in SQLite: every attempt, plus small key/value meta
//! (e.g. the last day the recap was shown). Since #220 an attempt also keeps
//! how it was asked (exercise, question, tier said, try, mode), which the
//! question schedule replays; a history from before gains those columns with
//! defaults when it opens.

use crate::learn::deck::Answer;
use crate::learn::flashcards::FlashcardAnswer;
use crate::learn::picker::{Exercise, Mode, PhraseStats};
use crate::learn::schedule::QuestionAttempt;
use anyhow::{Context, Result};
use chrono::{DateTime, Local, NaiveDate};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct Attempt {
    pub at: DateTime<Local>,
    pub language: String,
    pub say: String,
    pub meaning: String,
    pub heard: String,
    pub score: f32,
    pub success: bool,
}

/// How an attempt was asked (#220). The default is a phrase attempt from
/// before these were kept: first try, nothing else known.
#[derive(Debug, Clone, PartialEq)]
pub struct Answered {
    pub exercise: Exercise,
    /// The question answered, in the question exercise.
    pub ask: Option<String>,
    /// The tier said on a right answer.
    pub tier: Option<Answer>,
    /// 1 for the first try at a question.
    pub try_number: u32,
    pub mode: Option<Mode>,
    /// The learner's level when it was asked (`max_level`, #333).
    pub level: Option<String>,
    /// Milliseconds from the mic opening to the start of speech (#333).
    pub onset_ms: Option<u32>,
    /// The dialogue this answer was a turn of, as "<id> <turn>/<turns>" (#446).
    pub dialogue: Option<String>,
    /// The app showed the hidden answer before this try: help, or asking again after two silences (#461, #478).
    pub assisted: bool,
}

impl Default for Answered {
    fn default() -> Answered {
        Answered {
            exercise: Exercise::Phrases,
            ask: None,
            tier: None,
            try_number: 1,
            mode: None,
            level: None,
            onset_ms: None,
            dialogue: None,
            assisted: false,
        }
    }
}

/// One answer as the history keeps it, for `report --answers` (#333).
#[derive(Debug, Clone, PartialEq)]
pub struct AnswerRecord {
    pub at: DateTime<Local>,
    pub day: NaiveDate,
    pub say: String,
    pub heard: String,
    pub success: bool,
    pub how: Answered,
}

impl AnswerRecord {
    /// The question answer the schedule replays, if it was one.
    pub fn question(&self) -> Option<QuestionAttempt> {
        let ask = self.how.ask.clone().filter(|_| self.how.exercise == Exercise::Questions)?;
        Some(QuestionAttempt {
            ask,
            day: self.day,
            success: self.success,
            tier: self.how.tier,
            try_number: self.how.try_number,
            mode: self.how.mode.unwrap_or(Mode::Repeat),
            assisted: self.how.assisted,
        })
    }
}

/// Columns added since the first history (#220, #333, #461), with the type and
/// default an old history gets.
const ANSWERED_COLUMNS: [(&str, &str); 9] = [
    ("exercise", "TEXT NOT NULL DEFAULT 'phrases'"),
    ("ask", "TEXT"),
    ("tier", "TEXT"),
    ("try_number", "INTEGER NOT NULL DEFAULT 1"),
    ("mode", "TEXT"),
    ("level", "TEXT"),
    ("onset_ms", "INTEGER"),
    ("dialogue", "TEXT"),
    ("assisted", "INTEGER NOT NULL DEFAULT 0"),
];

fn tier_key(t: Answer) -> &'static str {
    match t {
        Answer::Short => "short",
        Answer::All | Answer::Complete => "complete",
        Answer::Polished => "polished",
    }
}

fn tier_of(s: &str) -> Option<Answer> {
    match s {
        "short" => Some(Answer::Short),
        "complete" => Some(Answer::Complete),
        "polished" => Some(Answer::Polished),
        _ => None,
    }
}

fn mode_of(s: &str) -> Option<Mode> {
    match s {
        "repeat" => Some(Mode::Repeat),
        "recall" => Some(Mode::Recall),
        _ => None,
    }
}

fn exercise_of(s: &str) -> Exercise {
    if s == Exercise::Questions.key() { Exercise::Questions } else { Exercise::Phrases }
}

fn mode_key(m: Mode) -> &'static str {
    match m {
        Mode::Repeat => "repeat",
        Mode::Recall => "recall",
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DayPhrase {
    pub say: String,
    pub meaning: String,
    pub attempts: u32,
    pub successes: u32,
    pub best_score: f32,
}

/// A word or a short expression (#533) heard playing on the computer (#462).
#[derive(Debug, Clone, PartialEq)]
pub struct HeardWord {
    pub word: String,
    pub count: u32,
    pub first_at: DateTime<Local>,
    pub last_at: DateTime<Local>,
}

pub struct History {
    conn: Connection,
}

impl History {
    /// Opens (or creates) the history. A damaged file is kept next to it as
    /// `<name>.corrupt` and a fresh history starts, rather than the app not
    /// starting at all.
    pub fn open(path: &Path) -> Result<History> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        match Self::open_intact(path) {
            Err(e) if damaged(&e) => {
                let aside = path.with_extension("sqlite3.corrupt");
                for side in ["", "-wal", "-shm"] {
                    let (mut from, mut to) = (path.as_os_str().to_owned(), aside.as_os_str().to_owned());
                    from.push(side);
                    to.push(side);
                    if std::path::Path::new(&from).exists() {
                        std::fs::rename(&from, &to).with_context(|| format!("moving aside {}", path.display()))?;
                    }
                }
                eprintln!("History was damaged ({e:#}); kept it as {} and started a new one.", aside.display());
                Self::open_intact(path)
            }
            opened => opened,
        }
    }

    fn open_intact(path: &Path) -> Result<History> {
        let conn = Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
        let check: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        if check != "ok" {
            return Err(Damaged(check).into());
        }
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS attempts (
                 id INTEGER PRIMARY KEY,
                 at TEXT NOT NULL,
                 day TEXT NOT NULL,
                 language TEXT NOT NULL,
                 say TEXT NOT NULL,
                 meaning TEXT NOT NULL,
                 heard TEXT NOT NULL,
                 score REAL NOT NULL,
                 success INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS attempts_day ON attempts(language, day);
             CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS dialogues (
                 id INTEGER PRIMARY KEY,
                 at TEXT NOT NULL,
                 day TEXT NOT NULL,
                 language TEXT NOT NULL,
                 key TEXT NOT NULL,
                 success INTEGER NOT NULL,
                 try_number INTEGER NOT NULL,
                 mode TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS heard_words (
                 language TEXT NOT NULL,
                 word TEXT NOT NULL,
                 count INTEGER NOT NULL,
                 first_at TEXT NOT NULL,
                 last_at TEXT NOT NULL,
                 PRIMARY KEY (language, word)
             );
             CREATE TABLE IF NOT EXISTS flashcards (
                 id INTEGER PRIMARY KEY,
                 at TEXT NOT NULL,
                 day TEXT NOT NULL,
                 language TEXT NOT NULL,
                 word TEXT NOT NULL,
                 knew INTEGER NOT NULL
             );",
        )?;
        let have: Vec<String> = conn
            .prepare("SELECT name FROM pragma_table_info('attempts')")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        for (name, kind) in ANSWERED_COLUMNS {
            if !have.iter().any(|h| h == name) {
                conn.execute_batch(&format!("ALTER TABLE attempts ADD COLUMN {name} {kind};"))?;
            }
        }
        Ok(History { conn })
    }

    /// Records a phrase attempt asked the way attempts were before #220.
    pub fn record(&self, a: &Attempt) -> Result<()> {
        self.record_answer(a, &Answered::default())
    }

    /// Records an attempt with how it was asked.
    pub fn record_answer(&self, a: &Attempt, how: &Answered) -> Result<()> {
        self.conn.execute(
            "INSERT INTO attempts (at, day, language, say, meaning, heard, score, success,
                                   exercise, ask, tier, try_number, mode, level, onset_ms, dialogue, assisted)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
            params![
                a.at.to_rfc3339(),
                a.at.date_naive().to_string(),
                a.language,
                a.say,
                a.meaning,
                a.heard,
                a.score,
                a.success,
                how.exercise.key(),
                how.ask,
                how.tier.map(tier_key),
                how.try_number,
                how.mode.map(mode_key),
                how.level,
                how.onset_ms,
                how.dialogue,
                how.assisted,
            ],
        )?;
        Ok(())
    }

    /// One played dialogue (#446), kept apart from the answers so it never
    /// shows up as a phrase in the recap, the stats or the streak.
    pub fn record_dialogue(
        &self,
        language: &str,
        key: &str,
        at: DateTime<Local>,
        success: bool,
        try_number: u32,
        mode: Mode,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO dialogues (at, day, language, key, success, try_number, mode)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![at.to_rfc3339(), at.date_naive().to_string(), language, key, success, try_number, mode_key(mode)],
        )?;
        Ok(())
    }

    /// Adds the words heard playing on the computer at `at` (#462): each one
    /// is kept once, with how many times it was heard.
    pub fn hear(&self, language: &str, words: &[String], at: DateTime<Local>) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for word in words {
            tx.execute(
                "INSERT INTO heard_words (language, word, count, first_at, last_at) VALUES (?1, ?2, 1, ?3, ?3)
                 ON CONFLICT (language, word) DO UPDATE SET count = count + 1, last_at = ?3",
                params![language, word, at.to_rfc3339()],
            )?;
        }
        Ok(tx.commit()?)
    }

    /// The words heard in `language`, the most heard first.
    pub fn heard_words(&self, language: &str) -> Result<Vec<HeardWord>> {
        let mut stmt = self.conn.prepare(
            "SELECT word, count, first_at, last_at FROM heard_words WHERE language = ?1 ORDER BY count DESC, word",
        )?;
        let rows = stmt.query_map(params![language], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (word, count, first, last) = row?;
            let when = |t: &str| DateTime::parse_from_rfc3339(t).map(|t| t.with_timezone(&Local));
            let (Ok(first_at), Ok(last_at)) = (when(&first), when(&last)) else { continue };
            out.push(HeardWord { word, count, first_at, last_at });
        }
        Ok(out)
    }

    /// One answered word card (#464), kept apart from the answers like a
    /// dialogue: it is not practice, so no recap, goal or streak counts it.
    pub fn record_flashcard(&self, language: &str, word: &str, knew: bool, at: DateTime<Local>) -> Result<()> {
        self.conn.execute(
            "INSERT INTO flashcards (at, day, language, word, knew) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![at.to_rfc3339(), at.date_naive().to_string(), language, word, knew],
        )?;
        Ok(())
    }

    /// Every answered word card in `language`, oldest first.
    pub fn flashcard_log(&self, language: &str) -> Result<Vec<FlashcardAnswer>> {
        let mut stmt = self.conn.prepare("SELECT word, day, knew FROM flashcards WHERE language = ?1 ORDER BY id")?;
        let rows = stmt.query_map(params![language], |r| Ok((r.get(0)?, r.get::<_, String>(1)?, r.get(2)?)))?;
        let mut out = Vec::new();
        for row in rows {
            let (word, day, knew) = row?;
            let Ok(day) = day.parse::<NaiveDate>() else { continue };
            out.push(FlashcardAnswer { word, day, knew });
        }
        Ok(out)
    }

    /// Every played dialogue in `language`, oldest first, shaped like the
    /// question log so `learn::schedule::cards` rebuilds their cards.
    pub fn dialogue_log(&self, language: &str) -> Result<Vec<QuestionAttempt>> {
        let mut stmt = self
            .conn
            .prepare("SELECT key, day, success, try_number, mode FROM dialogues WHERE language = ?1 ORDER BY id")?;
        let rows = stmt.query_map(params![language], |r| {
            let day: String = r.get(1)?;
            let mode: String = r.get(4)?;
            Ok((r.get::<_, String>(0)?, day, r.get::<_, bool>(2)?, r.get::<_, u32>(3)?, mode))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (ask, day, success, try_number, mode) = row?;
            let Ok(day) = day.parse::<NaiveDate>() else { continue };
            let mode = if mode == "recall" { Mode::Recall } else { Mode::Repeat };
            out.push(QuestionAttempt { ask, day, success, tier: None, try_number, mode, assisted: false });
        }
        Ok(out)
    }

    /// Every answer to a question in `language`, oldest first, for the
    /// question schedule (`learn::schedule::cards`).
    pub fn question_log(&self, language: &str) -> Result<Vec<QuestionAttempt>> {
        let mut stmt = self.conn.prepare(
            "SELECT ask, day, success, tier, try_number, mode, assisted FROM attempts
             WHERE language = ?1 AND exercise = 'questions' AND ask IS NOT NULL ORDER BY id",
        )?;
        let rows = stmt.query_map(params![language], |r| {
            let day: String = r.get(1)?;
            let tier: Option<String> = r.get(3)?;
            let mode: Option<String> = r.get(5)?;
            let assisted: bool = r.get(6)?;
            Ok((r.get::<_, String>(0)?, day, r.get::<_, bool>(2)?, tier, r.get::<_, u32>(4)?, mode, assisted))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (ask, day, success, tier, try_number, mode, assisted) = row?;
            let Ok(day) = day.parse::<NaiveDate>() else { continue };
            let mode = if mode.as_deref() == Some("recall") { Mode::Recall } else { Mode::Repeat };
            let tier = tier.as_deref().and_then(tier_of);
            out.push(QuestionAttempt { ask, day, success, tier, try_number, mode, assisted });
        }
        Ok(out)
    }

    /// Every answer in `language`, oldest first, with how it was asked (#333).
    pub fn answers(&self, language: &str) -> Result<Vec<AnswerRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT at, day, say, heard, success, exercise, ask, tier, try_number, mode, level, onset_ms, dialogue,
                    assisted
             FROM attempts WHERE language = ?1 ORDER BY id",
        )?;
        let rows = stmt.query_map(params![language], |r| {
            let how = Answered {
                exercise: exercise_of(&r.get::<_, String>(5)?),
                ask: r.get(6)?,
                tier: r.get::<_, Option<String>>(7)?.as_deref().and_then(tier_of),
                try_number: r.get(8)?,
                mode: r.get::<_, Option<String>>(9)?.as_deref().and_then(mode_of),
                level: r.get(10)?,
                onset_ms: r.get(11)?,
                dialogue: r.get(12)?,
                assisted: r.get(13)?,
            };
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get(2)?, r.get(3)?, r.get(4)?, how))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (at, day, say, heard, success, how) = row?;
            // A row whose time no longer parses is skipped, never invented.
            let (Ok(at), Ok(day)) = (DateTime::parse_from_rfc3339(&at), day.parse::<NaiveDate>()) else { continue };
            out.push(AnswerRecord { at: at.with_timezone(&Local), day, say, heard, success, how });
        }
        Ok(out)
    }

    /// Days with at least one right answer in `language`, oldest first: what
    /// the practice streak counts (`learn::streak`).
    pub fn success_days(&self, language: &str) -> Result<Vec<NaiveDate>> {
        let mut stmt =
            self.conn.prepare("SELECT DISTINCT day FROM attempts WHERE language = ?1 AND success = 1 ORDER BY day")?;
        let rows = stmt.query_map(params![language], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for day in rows {
            if let Ok(d) = day?.parse::<NaiveDate>() {
                out.push(d);
            }
        }
        Ok(out)
    }

    /// Phrases practiced on `day`, in the order they were first tried.
    pub fn day_summary(&self, language: &str, day: NaiveDate) -> Result<Vec<DayPhrase>> {
        let mut stmt = self.conn.prepare(
            "SELECT say, meaning, COUNT(*), SUM(success), MAX(score)
             FROM attempts WHERE language = ?1 AND day = ?2
             GROUP BY say ORDER BY MIN(id)",
        )?;
        let rows = stmt.query_map(params![language, day.to_string()], |r| {
            Ok(DayPhrase {
                say: r.get(0)?,
                meaning: r.get(1)?,
                attempts: r.get(2)?,
                successes: r.get(3)?,
                best_score: r.get::<_, f64>(4)? as f32,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn stats(&self, language: &str, today: NaiveDate) -> Result<HashMap<String, PhraseStats>> {
        let mut stmt = self.conn.prepare(
            "SELECT a.say,
                    SUM(CASE WHEN a.day = ?2 THEN a.success ELSE 0 END),
                    SUM(a.success),
                    (SELECT b.success FROM attempts b
                      WHERE b.language = ?1 AND b.say = a.say ORDER BY b.id DESC LIMIT 1)
             FROM attempts a WHERE a.language = ?1 GROUP BY a.say",
        )?;
        let rows = stmt.query_map(params![language, today.to_string()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                PhraseStats {
                    successes_today: r.get(1)?,
                    successes_total: r.get(2)?,
                    last_failed: !r.get::<_, bool>(3)?,
                },
            ))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Whether anything was ever practiced here, in any language (#570).
    pub fn has_practice(&self) -> Result<bool> {
        Ok(self.conn.query_row("SELECT EXISTS (SELECT 1 FROM attempts)", [], |r| r.get(0))?)
    }

    pub fn meta(&self, key: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional()?)
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }
}

/// `PRAGMA quick_check` found damage.
#[derive(Debug)]
struct Damaged(String);

impl std::fmt::Display for Damaged {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "integrity check: {}", self.0)
    }
}

impl std::error::Error for Damaged {}

/// Only real damage moves the file aside — never a lock or a full disk.
fn damaged(e: &anyhow::Error) -> bool {
    use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
    e.chain().any(|c| {
        c.is::<Damaged>()
            || matches!(
                c.downcast_ref::<rusqlite::Error>().and_then(rusqlite::Error::sqlite_error_code),
                Some(DatabaseCorrupt | NotADatabase)
            )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(day: u32, hour: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 9, day, hour, 0, 0).unwrap()
    }

    fn attempt(day: u32, hour: u32, lang: &str, say: &str, score: f32, success: bool) -> Attempt {
        Attempt {
            at: at(day, hour),
            language: lang.into(),
            say: say.into(),
            meaning: format!("m:{say}"),
            heard: say.to_lowercase(),
            score,
            success,
        }
    }

    fn db() -> (tempfile::TempDir, History) {
        let dir = tempfile::tempdir().unwrap();
        let h = History::open(&dir.path().join("nested/h.sqlite3")).unwrap();
        (dir, h)
    }

    #[test]
    fn day_summary_groups_attempts_per_phrase_in_first_seen_order() {
        let (_d, h) = db();
        h.record(&attempt(27, 9, "en", "I'm hungry", 0.4, false)).unwrap();
        h.record(&attempt(27, 10, "en", "Good morning", 1.0, true)).unwrap();
        h.record(&attempt(27, 11, "en", "I'm hungry", 0.9, true)).unwrap();

        let s = h.day_summary("en", at(27, 0).date_naive()).unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].say, "I'm hungry");
        assert_eq!((s[0].attempts, s[0].successes), (2, 1));
        assert!((s[0].best_score - 0.9).abs() < 1e-6);
        assert_eq!(s[1].say, "Good morning");
    }

    #[test]
    fn day_summary_excludes_other_days_and_languages() {
        let (_d, h) = db();
        h.record(&attempt(26, 23, "en", "yesterday", 1.0, true)).unwrap();
        h.record(&attempt(27, 9, "es", "Hola", 1.0, true)).unwrap();
        assert!(h.day_summary("en", at(27, 0).date_naive()).unwrap().is_empty());
    }

    #[test]
    fn stats_split_today_from_all_time() {
        let (_d, h) = db();
        h.record(&attempt(20, 9, "en", "Hi", 1.0, true)).unwrap();
        h.record(&attempt(27, 9, "en", "Hi", 1.0, true)).unwrap();
        h.record(&attempt(27, 10, "en", "Hi", 0.1, false)).unwrap();
        let s = h.stats("en", at(27, 0).date_naive()).unwrap();
        assert_eq!(s["Hi"], PhraseStats { successes_today: 1, successes_total: 2, last_failed: true });
        h.record(&attempt(27, 11, "en", "Hi", 1.0, true)).unwrap();
        assert!(!h.stats("en", at(27, 0).date_naive()).unwrap()["Hi"].last_failed, "fixed by the latest try");
    }

    #[test]
    fn success_days_are_distinct_right_answer_days_of_one_language() {
        let (_d, h) = db();
        h.record(&attempt(25, 9, "en", "Hi", 1.0, true)).unwrap();
        h.record(&attempt(25, 10, "en", "Bye", 1.0, true)).unwrap();
        h.record(&attempt(26, 9, "en", "Hi", 0.2, false)).unwrap();
        h.record(&attempt(27, 9, "es", "Hola", 1.0, true)).unwrap();
        h.record(&attempt(27, 10, "en", "Hi", 1.0, true)).unwrap();
        let days: Vec<String> = h.success_days("en").unwrap().iter().map(|d| d.to_string()).collect();
        assert_eq!(days, ["2026-09-25", "2026-09-27"], "a failed day and another language do not count");
        assert!(h.success_days("pt").unwrap().is_empty());
    }

    #[test]
    fn there_is_practice_after_one_answer_in_any_language_right_or_not() {
        let (_d, h) = db();
        assert!(!h.has_practice().unwrap());
        h.record(&attempt(27, 9, "es", "Hola", 0.1, false)).unwrap();
        assert!(h.has_practice().unwrap());
    }

    #[test]
    fn a_question_answer_keeps_how_it_was_asked() {
        let (_d, h) = db();
        let how = Answered {
            exercise: Exercise::Questions,
            ask: Some("Ready?".into()),
            tier: Some(Answer::Short),
            try_number: 2,
            mode: Some(Mode::Recall),
            assisted: true,
            ..Answered::default()
        };
        h.record_answer(&attempt(27, 9, "en", "Yes, I'm ready.", 1.0, true), &how).unwrap();
        h.record(&attempt(27, 10, "en", "Hello.", 1.0, true)).unwrap();
        let log = h.question_log("en").unwrap();
        assert_eq!(
            log,
            vec![QuestionAttempt {
                ask: "Ready?".into(),
                day: at(27, 0).date_naive(),
                success: true,
                tier: Some(Answer::Short),
                try_number: 2,
                mode: Mode::Recall,
                assisted: true,
            }],
            "phrase attempts stay out of the question log"
        );
        assert_eq!(h.stats("en", at(27, 0).date_naive()).unwrap().len(), 2, "both still count for the phrases");
    }

    #[test]
    fn an_answer_keeps_its_level_and_onset() {
        let (_d, h) = db();
        let how = Answered {
            exercise: Exercise::Questions,
            ask: Some("Ready?".into()),
            tier: Some(Answer::Complete),
            mode: Some(Mode::Repeat),
            level: Some("A1".into()),
            onset_ms: Some(1320),
            ..Answered::default()
        };
        h.record_answer(&attempt(27, 9, "en", "Yes, I'm ready.", 1.0, true), &how).unwrap();
        h.record(&attempt(27, 10, "en", "Hello.", 0.2, false)).unwrap();
        h.record(&attempt(27, 11, "es", "Hola.", 1.0, true)).unwrap();
        let answers = h.answers("en").unwrap();
        assert_eq!(answers.len(), 2, "one language, oldest first");
        assert_eq!(answers[0].how, how);
        assert_eq!((answers[0].at, answers[0].day), (at(27, 9), at(27, 9).date_naive()));
        assert_eq!((answers[1].say.as_str(), answers[1].success), ("Hello.", false));
        assert_eq!(answers[1].how, Answered::default(), "a phrase answer, nothing more known");
        assert_eq!(answers[0].question(), h.question_log("en").unwrap().first().cloned());
        assert_eq!(answers[1].question(), None);
    }

    #[test]
    fn a_history_from_before_level_and_onset_opens_without_loss() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.sqlite3");
        {
            let c = Connection::open(&path).unwrap();
            c.execute_batch(
                "CREATE TABLE attempts (id INTEGER PRIMARY KEY, at TEXT NOT NULL, day TEXT NOT NULL,
                     language TEXT NOT NULL, say TEXT NOT NULL, meaning TEXT NOT NULL, heard TEXT NOT NULL,
                     score REAL NOT NULL, success INTEGER NOT NULL, exercise TEXT NOT NULL DEFAULT 'phrases',
                     ask TEXT, tier TEXT, try_number INTEGER NOT NULL DEFAULT 1, mode TEXT);
                 INSERT INTO attempts (at, day, language, say, meaning, heard, score, success,
                                       exercise, ask, tier, try_number, mode)
                     VALUES ('2026-09-27T09:00:00-03:00', '2026-09-27', 'en', 'Water.', 'Água.', 'water', 1.0, 1,
                             'questions', 'Anything to drink?', 'short', 2, 'recall');",
            )
            .unwrap();
        }
        let h = History::open(&path).unwrap();
        let answers = h.answers("en").unwrap();
        assert_eq!(answers.len(), 1);
        let how = &answers[0].how;
        assert_eq!(
            (how.ask.as_deref(), how.tier, how.try_number, how.mode),
            (Some("Anything to drink?"), Some(Answer::Short), 2, Some(Mode::Recall)),
            "what was kept before is all still there"
        );
        assert_eq!((how.level.as_deref(), how.onset_ms), (None, None), "unknown, never invented");
        h.record_answer(
            &attempt(27, 11, "en", "Water.", 1.0, true),
            &Answered { level: Some("pre-A1".into()), onset_ms: Some(900), ..Answered::default() },
        )
        .unwrap();
        drop(h);
        let h = History::open(&path).expect("opens again once migrated");
        assert_eq!(h.answers("en").unwrap()[1].how.onset_ms, Some(900));
        assert_eq!(h.question_log("en").unwrap().len(), 1);
    }

    #[test]
    fn a_history_from_before_the_question_columns_opens_and_keeps_its_stats() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.sqlite3");
        {
            let c = Connection::open(&path).unwrap();
            c.execute_batch(
                "CREATE TABLE attempts (id INTEGER PRIMARY KEY, at TEXT NOT NULL, day TEXT NOT NULL,
                     language TEXT NOT NULL, say TEXT NOT NULL, meaning TEXT NOT NULL, heard TEXT NOT NULL,
                     score REAL NOT NULL, success INTEGER NOT NULL);
                 INSERT INTO attempts (at, day, language, say, meaning, heard, score, success)
                     VALUES ('2026-09-27T09:00:00-03:00', '2026-09-27', 'en', 'Water.', 'Água.', 'water', 1.0, 1);",
            )
            .unwrap();
        }
        let h = History::open(&path).unwrap();
        let s = h.stats("en", at(27, 0).date_naive()).unwrap();
        assert_eq!(s["Water."], PhraseStats { successes_today: 1, successes_total: 1, last_failed: false });
        assert!(h.question_log("en").unwrap().is_empty(), "an old attempt is a phrase attempt");
        h.record_answer(
            &attempt(27, 11, "en", "Water.", 1.0, true),
            &Answered { exercise: Exercise::Questions, ask: Some("Anything to drink?".into()), ..Answered::default() },
        )
        .unwrap();
        drop(h);
        let h = History::open(&path).expect("opens again once migrated");
        assert_eq!(h.question_log("en").unwrap().len(), 1);
        assert_eq!(h.stats("en", at(27, 0).date_naive()).unwrap()["Water."].successes_total, 2);
    }

    #[test]
    fn meta_upserts_and_survives_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("h.sqlite3");
        {
            let h = History::open(&path).unwrap();
            assert_eq!(h.meta("last_summary").unwrap(), None);
            h.set_meta("last_summary", "2026-09-26").unwrap();
            h.set_meta("last_summary", "2026-09-27").unwrap();
        }
        let h = History::open(&path).unwrap();
        assert_eq!(h.meta("last_summary").unwrap().as_deref(), Some("2026-09-27"));
    }

    #[test]
    fn a_corrupted_history_is_set_aside_and_a_fresh_one_opens() {
        // What stderr written into the file did on Windows: page 2 overwritten with log text.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.sqlite3");
        History::open(&path).unwrap().record(&attempt(27, 10, "en", "Hello.", 1.0, true)).unwrap();
        let mut bytes = std::fs::read(&path).unwrap();
        let junk = b"Global hotkeys unavailable: could not register Ctrl+Alt+G (taken by another app?)\r\n";
        for (i, b) in bytes[4096..8192].iter_mut().enumerate() {
            *b = junk[i % junk.len()];
        }
        std::fs::write(&path, &bytes).unwrap();

        let h = History::open(&path).expect("a broken history must not keep the app from starting");
        h.record(&attempt(27, 11, "en", "Hi", 1.0, true)).unwrap();
        assert_eq!(h.day_summary("en", at(27, 0).date_naive()).unwrap().len(), 1, "starts over");
        assert_eq!(std::fs::read(dir.path().join("history.sqlite3.corrupt")).unwrap(), bytes, "old file kept as is");
    }

    #[test]
    fn a_file_that_is_not_a_database_is_set_aside_too() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.sqlite3");
        std::fs::write(&path, "Hotkey unavailable: Ctrl+Alt+G\r\n".repeat(200)).unwrap();
        History::open(&path).unwrap().record(&attempt(27, 11, "en", "Hi", 1.0, true)).unwrap();
        assert!(dir.path().join("history.sqlite3.corrupt").exists());
    }

    #[test]
    fn a_healthy_history_is_never_moved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.sqlite3");
        History::open(&path).unwrap().record(&attempt(27, 10, "en", "Hello.", 1.0, true)).unwrap();
        let h = History::open(&path).unwrap();
        assert_eq!(h.day_summary("en", at(27, 0).date_naive()).unwrap().len(), 1);
        assert!(!dir.path().join("history.sqlite3.corrupt").exists());
    }

    #[test]
    fn a_heard_word_is_kept_once_with_its_count_and_its_first_and_last_time() {
        let dir = tempfile::tempdir().unwrap();
        let h = History::open(&dir.path().join("h.sqlite3")).unwrap();
        let said = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        let (first, later) = (Local::now() - chrono::Duration::days(1), Local::now());
        h.hear("en", &said(&["the", "bridge", "the"]), first).unwrap();
        h.hear("en", &said(&["the", "snow"]), later).unwrap();
        h.hear("es", &said(&["nieve"]), later).unwrap();
        let heard = h.heard_words("en").unwrap();
        let counts: Vec<(&str, u32)> = heard.iter().map(|w| (w.word.as_str(), w.count)).collect();
        assert_eq!(counts, [("the", 3), ("bridge", 1), ("snow", 1)], "the most heard first, one language");
        assert_eq!((heard[0].first_at, heard[0].last_at), (first, later));
        assert_eq!((heard[1].first_at, heard[1].last_at), (first, first));
    }

    #[test]
    fn a_history_from_before_the_heard_words_gains_them_and_keeps_its_answers() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("h.sqlite3");
        let h = History::open(&path).unwrap();
        h.record(&attempt(1, 9, "en", "Thank you.", 1.0, true)).unwrap();
        h.conn.execute_batch("DROP TABLE heard_words;").unwrap();
        drop(h);
        let h = History::open(&path).unwrap();
        assert!(h.heard_words("en").unwrap().is_empty());
        h.hear("en", &["ship".to_string()], Local::now()).unwrap();
        assert_eq!(h.heard_words("en").unwrap().len(), 1);
        assert_eq!(h.answers("en").unwrap().len(), 1, "the practice is still there");
    }

    #[test]
    fn expressions_join_the_words_of_a_history_from_before_them() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("h.sqlite3");
        let h = History::open(&path).unwrap();
        h.record(&attempt(1, 9, "en", "Thank you.", 1.0, true)).unwrap();
        h.hear("en", &["give".to_string(), "up".to_string()], Local::now()).unwrap();
        drop(h);
        let h = History::open(&path).unwrap();
        h.hear("en", &["give".to_string(), "up".to_string(), "give up".to_string()], Local::now()).unwrap();
        let heard: Vec<_> = h.heard_words("en").unwrap().into_iter().map(|w| (w.word, w.count)).collect();
        assert_eq!(heard, [("give".into(), 2), ("up".into(), 2), ("give up".into(), 1)]);
        assert_eq!(h.answers("en").unwrap().len(), 1, "the practice is still there");
    }

    /// The tables of 0.1.116, as that version wrote them.
    const BEFORE_FLASHCARDS: &str = "
        CREATE TABLE attempts (id INTEGER PRIMARY KEY, at TEXT NOT NULL, day TEXT NOT NULL, language TEXT NOT NULL,
            say TEXT NOT NULL, meaning TEXT NOT NULL, heard TEXT NOT NULL, score REAL NOT NULL, success INTEGER NOT NULL,
            exercise TEXT NOT NULL DEFAULT 'phrases', ask TEXT, tier TEXT, try_number INTEGER NOT NULL DEFAULT 1,
            mode TEXT, level TEXT, onset_ms INTEGER, dialogue TEXT, assisted INTEGER NOT NULL DEFAULT 0);
        CREATE INDEX attempts_day ON attempts(language, day);
        CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
        CREATE TABLE dialogues (id INTEGER PRIMARY KEY, at TEXT NOT NULL, day TEXT NOT NULL, language TEXT NOT NULL,
            key TEXT NOT NULL, success INTEGER NOT NULL, try_number INTEGER NOT NULL, mode TEXT NOT NULL);
        CREATE TABLE heard_words (language TEXT NOT NULL, word TEXT NOT NULL, count INTEGER NOT NULL,
            first_at TEXT NOT NULL, last_at TEXT NOT NULL, PRIMARY KEY (language, word));
        INSERT INTO attempts (at, day, language, say, meaning, heard, score, success, exercise, ask, tier, mode, level)
            VALUES ('2026-09-27T09:00:00-03:00', '2026-09-27', 'en', 'Water.', 'Água.', 'water', 1.0, 1,
                    'questions', 'Anything to drink?', 'short', 'recall', 'PRE-A1');
        INSERT INTO meta VALUES ('last_summary', '2026-09-26');
        INSERT INTO dialogues (at, day, language, key, success, try_number, mode)
            VALUES ('2026-09-27T10:00:00-03:00', '2026-09-27', 'en', 'dialogue:opening:PRE-A1', 1, 1, 'repeat');
        INSERT INTO heard_words VALUES
            ('en', 'bridge', 4, '2026-09-26T09:00:00-03:00', '2026-09-27T09:00:00-03:00');";

    #[test]
    fn a_history_of_the_previous_version_gains_the_word_cards_and_loses_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("h.sqlite3");
        Connection::open(&path).unwrap().execute_batch(BEFORE_FLASHCARDS).unwrap();
        for opening in 0..2 {
            let h = History::open(&path).unwrap();
            assert_eq!(h.flashcard_log("en").unwrap().len(), opening, "none at first, then the one answered");
            h.record_flashcard("en", "bridge", true, at(28, 9)).unwrap();
            let answers = h.answers("en").unwrap();
            assert_eq!((answers.len(), answers[0].say.as_str()), (1, "Water."));
            assert_eq!(answers[0].how.ask.as_deref(), Some("Anything to drink?"));
            assert_eq!(h.meta("last_summary").unwrap().as_deref(), Some("2026-09-26"));
            assert_eq!(h.dialogue_log("en").unwrap().len(), 1);
            let heard = h.heard_words("en").unwrap();
            assert_eq!((heard.len(), heard[0].word.as_str(), heard[0].count), (1, "bridge", 4));
        }
        assert!(!dir.path().join("h.sqlite3.corrupt").exists(), "opened, not set aside");
    }

    #[test]
    fn an_answered_word_card_is_kept_apart_from_the_practice() {
        let (_d, h) = db();
        h.record_flashcard("en", "bridge", false, at(3, 9)).unwrap();
        h.record_flashcard("en", "give up", true, at(4, 9)).unwrap();
        h.record_flashcard("es", "nieve", true, at(4, 9)).unwrap();
        let day = |d| at(d, 0).date_naive();
        let answer = |word: &str, d, knew| FlashcardAnswer { word: word.into(), day: day(d), knew };
        assert_eq!(h.flashcard_log("en").unwrap(), [answer("bridge", 3, false), answer("give up", 4, true)]);
        assert!(h.day_summary("en", day(4)).unwrap().is_empty(), "never in the recap or the daily goal");
        assert!(h.stats("en", day(4)).unwrap().is_empty(), "never in the path");
        assert!(h.success_days("en").unwrap().is_empty(), "never in the streak");
        assert!(h.question_log("en").unwrap().is_empty(), "never a question");
    }

    #[test]
    fn a_played_dialogue_is_kept_apart_from_the_answers() {
        let dir = tempfile::tempdir().unwrap();
        let h = History::open(&dir.path().join("h.sqlite3")).unwrap();
        h.record_dialogue("en", "dialogue:opening:PRE-A1", at(3, 9), true, 2, Mode::Repeat).unwrap();
        h.record_dialogue("es", "dialogue:opening:PRE-A1", at(3, 10), true, 1, Mode::Recall).unwrap();
        let log = h.dialogue_log("en").unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!((log[0].ask.as_str(), log[0].success, log[0].try_number), ("dialogue:opening:PRE-A1", true, 2));
        assert_eq!(log[0].mode, Mode::Repeat);
        let day = at(3, 9).date_naive();
        assert!(h.day_summary("en", day).unwrap().is_empty(), "never in the recap");
        assert!(h.stats("en", day).unwrap().is_empty(), "never in the phrase stats");
        assert!(h.success_days("en").unwrap().is_empty(), "never in the streak");
        assert!(h.question_log("en").unwrap().is_empty(), "never a question");
    }
}
