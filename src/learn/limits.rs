//! How many words a lesson may have, per level and field: the one place the
//! deck tests, the loader and learner-made lesson sets (#617) read them from.
//! Pure: no deck files, no windows.

use super::deck::{PRE_A1, Phrase};

/// Most words per field of one phrase at one level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Caps {
    pub ask: usize,
    pub say: usize,
    pub short: usize,
    pub polished: usize,
}

impl Caps {
    const fn new(ask: usize, say: usize, short: usize, polished: usize) -> Caps {
        Caps { ask, say, short, polished }
    }

    pub fn of(self, field: Field) -> usize {
        match field {
            Field::Ask => self.ask,
            Field::Say => self.say,
            Field::Short => self.short,
            Field::Polished => self.polished,
        }
    }
}

/// A capped field of a phrase. `accept` is never capped: a longer accepted
/// answer only means fewer unfair misses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Ask,
    Say,
    Short,
    Polished,
}

impl Field {
    pub const ALL: [Field; 4] = [Field::Ask, Field::Say, Field::Short, Field::Polished];

    pub fn name(self) -> &'static str {
        match self {
            Field::Ask => "ask",
            Field::Say => "say",
            Field::Short => "short",
            Field::Polished => "polished",
        }
    }

    fn text(self, p: &Phrase) -> Option<&str> {
        match self {
            Field::Ask => p.ask.as_deref(),
            Field::Say => Some(&p.say),
            Field::Short => p.short.as_deref(),
            Field::Polished => p.polished.as_deref(),
        }
    }
}

/// Question items (phrases with an `ask`), PRE-A1 to B1: a beginner hears
/// small questions and gives smaller answers, and both grow with the level
/// (#322). Above B1 only [`HARD_CAPS`] apply.
pub const QUESTION_CAPS: &[(&str, Caps)] = &[
    (PRE_A1, Caps::new(5, 3, 2, 5)),
    ("A1", Caps::new(6, 5, 3, 8)),
    ("A2", Caps::new(8, 8, 5, 12)),
    ("B1", Caps::new(10, 12, 8, 15)),
];

/// Every phrase, at every level: past these an answer no longer fits one
/// spoken turn and one caption (#618). Design judgment, set just above the
/// longest built-in phrase of each level and field on 2026-12-16, so they
/// stop a runaway lesson without touching the curated ones.
/// Only ever loosen them: a learner's lesson set past a hard cap is refused
/// whole (#619), so a tighter cap would make installed sets vanish.
pub const HARD_CAPS: &[(&str, Caps)] = &[
    (PRE_A1, Caps::new(5, 3, 2, 8)),
    ("A1", Caps::new(6, 7, 5, 13)),
    ("A2", Caps::new(8, 11, 6, 15)),
    ("B1", Caps::new(10, 12, 8, 16)),
    ("B2", Caps::new(12, 14, 8, 18)),
    ("C1", Caps::new(14, 16, 9, 20)),
    ("C2", Caps::new(16, 18, 10, 22)),
];

/// Where an unleveled phrase is measured, as the learning path places it.
const UNLEVELED: &str = "B1";

/// A field over its cap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overflow {
    pub field: Field,
    pub words: usize,
    pub cap: usize,
}

pub fn words(text: &str) -> usize {
    text.split_whitespace().count()
}

pub fn caps_at(table: &[(&str, Caps)], level: &str) -> Option<Caps> {
    table.iter().find(|(l, _)| *l == level).map(|(_, c)| *c)
}

/// Fields of `p` over the hard caps of its level (an unleveled phrase is
/// measured at B1). Nothing for a phrase with an `oversize` reason (#628).
pub fn over_hard_caps(p: &Phrase) -> Vec<Overflow> {
    if p.oversize.is_some() { Vec::new() } else { hard(p) }
}

/// Fields of a question item over its level's question caps; nothing for a
/// phrase without an `ask`, above B1, or with an `oversize` reason.
pub fn over_question_caps(p: &Phrase) -> Vec<Overflow> {
    if p.oversize.is_some() { Vec::new() } else { question(p) }
}

/// Whether `p` carries an `oversize` reason it no longer needs: within every
/// cap of its level, so the exception must go.
pub fn stale_oversize(p: &Phrase) -> bool {
    p.oversize.is_some() && hard(p).is_empty() && question(p).is_empty()
}

fn hard(p: &Phrase) -> Vec<Overflow> {
    let level = p.level.as_deref().unwrap_or(UNLEVELED);
    caps_at(HARD_CAPS, level).map_or_else(Vec::new, |caps| over(p, caps))
}

fn question(p: &Phrase) -> Vec<Overflow> {
    if p.ask.is_none() {
        return Vec::new();
    }
    let level = p.level.as_deref().unwrap_or_default();
    caps_at(QUESTION_CAPS, level).map_or_else(Vec::new, |caps| over(p, caps))
}

fn over(p: &Phrase, caps: Caps) -> Vec<Overflow> {
    Field::ALL
        .into_iter()
        .filter_map(|field| {
            let n = words(field.text(p)?);
            let cap = caps.of(field);
            (n > cap).then_some(Overflow { field, words: n, cap })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learn::deck::LEVELS;

    fn phrase(level: Option<&str>, ask: Option<&str>, say: &str) -> Phrase {
        let mut p = Phrase::new(say, "m");
        p.level = level.map(str::to_string);
        p.ask = ask.map(str::to_string);
        p
    }

    fn sized(n: usize) -> String {
        vec!["word"; n].join(" ")
    }

    #[test]
    fn every_level_has_hard_caps() {
        let levels: Vec<&str> = HARD_CAPS.iter().map(|c| c.0).collect();
        assert_eq!(levels, LEVELS, "one row per CEFR level, in order");
    }

    #[test]
    fn hard_caps_never_shrink_from_one_level_to_the_next() {
        for pair in HARD_CAPS.windows(2) {
            let ((l, a), (m, b)) = (pair[0], pair[1]);
            for f in Field::ALL {
                assert!(a.of(f) <= b.of(f), "{m} allows fewer {} words than {l}", f.name());
            }
            assert!(a.say < b.say, "{m} must allow a longer answer than {l}");
        }
    }

    #[test]
    fn question_caps_fit_inside_the_hard_caps() {
        for (level, q) in QUESTION_CAPS {
            let hard = caps_at(HARD_CAPS, level).unwrap();
            for f in Field::ALL {
                assert!(q.of(f) <= hard.of(f), "{level} {}: question cap over the hard cap", f.name());
            }
        }
    }

    #[test]
    fn question_caps_climb_and_nest() {
        for pair in QUESTION_CAPS.windows(2) {
            let ((l, a), (m, b)) = (pair[0], pair[1]);
            for f in Field::ALL {
                assert!(a.of(f) < b.of(f), "{m} must allow more than {l} in {}", f.name());
            }
            assert!(b.short <= a.say, "{m}'s short answer is no longer than {l}'s complete one");
            assert!(a.polished <= b.say, "{l}'s polished answer is no longer than {m}'s complete one");
        }
        let levels: Vec<&str> = QUESTION_CAPS.iter().map(|c| c.0).collect();
        assert_eq!(levels, LEVELS[..4], "every question level up to B1 has caps");
    }

    #[test]
    fn a_phrase_at_its_cap_passes_and_one_word_more_does_not() {
        let at = phrase(Some("A1"), None, &sized(7));
        assert!(over_hard_caps(&at).is_empty());
        let past = phrase(Some("A1"), None, &sized(8));
        assert_eq!(over_hard_caps(&past), vec![Overflow { field: Field::Say, words: 8, cap: 7 }]);
    }

    #[test]
    fn a_phrase_without_a_question_is_still_capped() {
        let p = phrase(Some("C2"), None, &sized(25));
        assert_eq!(over_hard_caps(&p).len(), 1, "a long answer is caught even with no `ask`, at C2");
        assert!(over_question_caps(&p).is_empty(), "question caps only judge question items");
    }

    #[test]
    fn an_unleveled_phrase_is_measured_at_b1() {
        assert!(over_hard_caps(&phrase(None, None, &sized(12))).is_empty());
        assert_eq!(over_hard_caps(&phrase(None, None, &sized(13)))[0].cap, 12);
    }

    #[test]
    fn every_over_long_field_is_reported() {
        let mut p = phrase(Some(PRE_A1), Some(&sized(6)), &sized(4));
        p.short = Some(sized(3));
        p.polished = Some(sized(9));
        let fields: Vec<Field> = over_hard_caps(&p).iter().map(|o| o.field).collect();
        assert_eq!(fields, Field::ALL);
    }

    #[test]
    fn a_stated_reason_lets_a_curated_phrase_past_its_caps_and_goes_stale_when_unneeded() {
        let mut long = phrase(Some("A1"), Some("Where do you live?"), &sized(9));
        assert!(!over_hard_caps(&long).is_empty() && !over_question_caps(&long).is_empty());
        long.oversize = Some("the full address is said as one block".into());
        assert!(over_hard_caps(&long).is_empty() && over_question_caps(&long).is_empty());
        assert!(!stale_oversize(&long), "still needed");
        let mut short = phrase(Some("A1"), None, &sized(3));
        short.oversize = Some("no longer long".into());
        assert!(stale_oversize(&short), "within every cap: the reason must go");
        assert!(!stale_oversize(&phrase(Some("A1"), None, &sized(9))), "no reason, nothing stale");
    }

    #[test]
    fn a_question_item_is_held_to_its_question_caps() {
        // 6 words is fine for any A1 phrase, too long for an A1 question's answer.
        let p = phrase(Some("A1"), Some("Where do you work?"), &sized(6));
        assert!(over_hard_caps(&p).is_empty());
        assert_eq!(over_question_caps(&p), vec![Overflow { field: Field::Say, words: 6, cap: 5 }]);
    }
}
