//! "Minhas lições" in the panel (#623): the learner's lesson sets, each with
//! how much of it is learned, on or off, shared or deleted; and, with none
//! yet, how to make some. Pure: the app reads the files and the history.

use super::menu::Key;
use crate::lang::text;
use crate::lang::{Native, T};
use crate::learn::deck::{Deck, Phrase, SetInfo};
use crate::learn::path;
use crate::learn::picker::PhraseStats;
use std::collections::HashMap;

/// One set as the panel lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetRow {
    pub id: String,
    pub title: String,
    pub on: bool,
    pub learned: usize,
    pub lessons: usize,
}

/// Every set of `deck`, on or off, by id (the order of their files): turning
/// one off or on never moves it.
pub fn rows(deck: &Deck, stats: &HashMap<String, PhraseStats>) -> Vec<SetRow> {
    let row = |s: &SetInfo, on: bool, phrases: &[Phrase]| {
        let mine: Vec<&Phrase> = phrases.iter().filter(|p| p.set.as_deref() == Some(s.id.as_str())).collect();
        SetRow {
            id: s.id.clone(),
            title: s.title.clone(),
            on,
            learned: mine.iter().filter(|p| path::is_known(path::stats_of(stats, p))).count(),
            lessons: mine.len(),
        }
    };
    let mut out: Vec<SetRow> = deck.sets.iter().map(|s| row(s, true, &deck.phrases)).collect();
    out.extend(deck.sets_off.iter().map(|s| row(s, false, &deck.set_aside)));
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// What the list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    /// Every set, or the way to make the first.
    Sets,
    /// What can be done with set `i`.
    Actions(usize),
    /// "Delete it?" for set `i`.
    Confirm(usize),
}

/// What a key or a click asks of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    None,
    /// The list is closed.
    Closed,
    /// Copy what starts the interview (no sets yet).
    Start,
    Toggle(String),
    Share(String),
    Delete(String),
}

/// A row of the list: its text, the count on its right, and its tick (on or
/// off) for the rows that are sets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub right: String,
    pub tick: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Browser {
    pub view: View,
    pub cursor: usize,
}

impl Browser {
    pub fn new() -> Browser {
        Browser { view: View::Sets, cursor: 0 }
    }

    /// The list's header.
    pub fn heading(&self, sets: &[SetRow], n: Native) -> String {
        match self.view {
            View::Sets => T::ItemMyLessons.get(n).to_string(),
            View::Actions(i) => sets.get(i).map_or_else(String::new, |s| text::mine(&s.title)),
            View::Confirm(i) => T::MyLessonsDeleteAsk.fill(n, &[&sets.get(i).map_or("", |s| s.title.as_str())]),
        }
    }

    /// What the line under the rows says, before anything was done.
    pub fn hint(&self, sets: &[SetRow], n: Native) -> &'static str {
        match self.view {
            View::Sets if sets.is_empty() => T::MyLessonsEmpty.get(n),
            View::Sets => T::MyLessonsHint.get(n),
            View::Actions(_) => T::MyLessonsShareHint.get(n),
            View::Confirm(_) => T::MyLessonsDeleteHint.get(n),
        }
    }

    pub fn lines(&self, sets: &[SetRow], n: Native) -> Vec<Line> {
        let plain = |t: T| Line { text: t.get(n).to_string(), right: String::new(), tick: None };
        match self.view {
            View::Sets if sets.is_empty() => vec![plain(T::MyLessonsStart)],
            View::Sets => sets
                .iter()
                .map(|s| Line {
                    text: text::mine(&s.title),
                    right: format!("{}/{}", s.learned, s.lessons),
                    tick: Some(s.on),
                })
                .collect(),
            View::Actions(i) => {
                let on = sets.get(i).is_some_and(|s| s.on);
                vec![
                    plain(if on { T::MyLessonsTurnOff } else { T::MyLessonsTurnOn }),
                    plain(T::MyLessonsShare),
                    plain(T::MyLessonsDelete),
                ]
            }
            View::Confirm(_) => vec![plain(T::MyLessonsDeleteYes), plain(T::MyLessonsDeleteNo)],
        }
    }

    /// The list after `sets` changed under it (a set turned off, deleted):
    /// back to the sets when the one in view is gone, the cursor on a row.
    pub fn fit(&mut self, sets: &[SetRow]) {
        if let View::Actions(i) | View::Confirm(i) = self.view
            && i >= sets.len()
        {
            *self = Browser { view: View::Sets, cursor: sets.len().saturating_sub(1) };
        }
        let len = self.lines(sets, Native::default()).len();
        self.cursor = self.cursor.min(len.saturating_sub(1));
    }

    pub fn key(&mut self, key: Key, sets: &[SetRow]) -> Outcome {
        let len = self.lines(sets, Native::default()).len().max(1);
        match key {
            Key::Up => self.cursor = (self.cursor.min(len - 1) + len - 1) % len,
            Key::Down => self.cursor = (self.cursor + 1) % len,
            Key::Enter => return self.pick(self.cursor, sets),
            Key::Left | Key::Right => {
                let i = match self.view {
                    View::Sets => self.cursor,
                    View::Actions(i) => i,
                    View::Confirm(_) => return Outcome::None,
                };
                return sets.get(i).map_or(Outcome::None, |s| Outcome::Toggle(s.id.clone()));
            }
            Key::Esc | Key::Tab => return self.back(),
            Key::Char(_) | Key::Backspace => {}
        }
        Outcome::None
    }

    /// Enter on row `row`, or a click on it.
    pub fn pick(&mut self, row: usize, sets: &[SetRow]) -> Outcome {
        self.cursor = row;
        match self.view {
            View::Sets if sets.is_empty() => Outcome::Start,
            View::Sets if row < sets.len() => {
                *self = Browser { view: View::Actions(row), cursor: 0 };
                Outcome::None
            }
            View::Sets => Outcome::None,
            View::Actions(i) => {
                let Some(set) = sets.get(i) else { return Outcome::None };
                match row {
                    0 => Outcome::Toggle(set.id.clone()),
                    1 => Outcome::Share(set.id.clone()),
                    2 => {
                        // "No" first: Enter twice never deletes.
                        *self = Browser { view: View::Confirm(i), cursor: 1 };
                        Outcome::None
                    }
                    _ => Outcome::None,
                }
            }
            View::Confirm(i) if row == 0 => {
                let id = sets.get(i).map(|s| s.id.clone());
                *self = Browser { view: View::Sets, cursor: i };
                id.map_or(Outcome::None, Outcome::Delete)
            }
            View::Confirm(i) => {
                *self = Browser { view: View::Actions(i), cursor: 2 };
                Outcome::None
            }
        }
    }

    /// Esc: one step back, and closed from the sets.
    fn back(&mut self) -> Outcome {
        match self.view {
            View::Sets => return Outcome::Closed,
            View::Actions(i) => *self = Browser { view: View::Sets, cursor: i },
            View::Confirm(i) => *self = Browser { view: View::Actions(i), cursor: 2 },
        }
        Outcome::None
    }
}

impl Default for Browser {
    fn default() -> Self {
        Browser::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learn::picker::RECALL_AFTER;

    fn set(id: &str, on: bool, learned: usize, lessons: usize) -> SetRow {
        SetRow { id: id.into(), title: id.to_uppercase(), on, learned, lessons }
    }

    fn deck() -> Deck {
        let mut d =
            Deck::parse("language='en'\nnative='pt-BR'\ntitle='t'\n[[phrase]]\nsay='Hi'\nmeaning='Oi'\n").unwrap();
        for (id, n) in [("sre", 3), ("boulder", 2)] {
            d.sets.push(SetInfo { id: id.into(), title: id.to_uppercase() });
            for i in 0..n {
                let mut p = Phrase::new(&format!("{id} {i}"), "m");
                p.set = Some(id.into());
                d.phrases.push(p);
            }
        }
        d
    }

    fn known(says: &[&str]) -> HashMap<String, PhraseStats> {
        let stats = PhraseStats { successes_total: RECALL_AFTER, ..PhraseStats::default() };
        says.iter().map(|s| (s.to_string(), stats)).collect()
    }

    #[test]
    fn each_set_counts_its_learned_lessons_on_or_off() {
        let stats = known(&["sre 0", "sre 2", "boulder 1", "Hi"]);
        let on = rows(&deck(), &stats);
        assert_eq!(
            on,
            [set("boulder", true, 1, 2), set("sre", true, 2, 3)],
            "by id; the deck's own lessons are not a set"
        );
        let off = rows(&deck().turning_off(&["sre".into()]), &stats);
        assert_eq!(off, [set("boulder", true, 1, 2), set("sre", false, 2, 3)], "off keeps its place and its count");
    }

    #[test]
    fn no_sets_offers_the_command_that_makes_them() {
        let mut b = Browser::new();
        let lines = b.lines(&[], Native::PtBr);
        assert_eq!(lines.len(), 1);
        assert_eq!(b.hint(&[], Native::PtBr), T::MyLessonsEmpty.get(Native::PtBr));
        assert_eq!(b.key(Key::Enter, &[]), Outcome::Start);
        assert_eq!(b.key(Key::Right, &[]), Outcome::None, "nothing to turn on");
        assert_eq!(b.key(Key::Esc, &[]), Outcome::Closed);
    }

    #[test]
    fn a_set_row_shows_its_tick_and_progress() {
        let sets = [set("sre", true, 4, 10), set("dba", false, 0, 6)];
        let lines = Browser::new().lines(&sets, Native::PtBr);
        assert_eq!((lines[0].text.as_str(), lines[0].right.as_str(), lines[0].tick), ("★ SRE", "4/10", Some(true)));
        assert_eq!(lines[1].tick, Some(false));
    }

    #[test]
    fn arrows_turn_the_set_under_the_cursor_off_and_on() {
        let sets = [set("sre", true, 0, 3), set("dba", false, 0, 2)];
        let mut b = Browser::new();
        assert_eq!(b.key(Key::Right, &sets), Outcome::Toggle("sre".into()));
        b.key(Key::Down, &sets);
        assert_eq!(b.key(Key::Left, &sets), Outcome::Toggle("dba".into()));
    }

    #[test]
    fn enter_opens_a_set_and_its_rows_toggle_and_share() {
        let sets = [set("sre", true, 0, 3)];
        let mut b = Browser::new();
        assert_eq!(b.key(Key::Enter, &sets), Outcome::None);
        assert_eq!(b.view, View::Actions(0));
        assert_eq!(b.heading(&sets, Native::En), "★ SRE", "the set's own view carries the mark");
        assert_eq!(b.lines(&sets, Native::En)[0].text, T::MyLessonsTurnOff.get(Native::En));
        assert_eq!(b.key(Key::Enter, &sets), Outcome::Toggle("sre".into()));
        b.key(Key::Down, &sets);
        assert_eq!(b.key(Key::Enter, &sets), Outcome::Share("sre".into()));
        let off = [set("sre", false, 0, 3)];
        assert_eq!(b.lines(&off, Native::En)[0].text, T::MyLessonsTurnOn.get(Native::En));
    }

    #[test]
    fn delete_asks_first_and_no_is_the_default() {
        let sets = [set("sre", true, 0, 3), set("dba", true, 0, 2)];
        let mut b = Browser { view: View::Actions(1), cursor: 2 };
        assert_eq!(b.key(Key::Enter, &sets), Outcome::None, "Apagar only asks");
        assert_eq!(b.view, View::Confirm(1));
        assert!(b.heading(&sets, Native::PtBr).contains("DBA"));
        assert_eq!(b.key(Key::Enter, &sets), Outcome::None, "Enter twice keeps it: No is lit");
        assert_eq!(b.view, View::Actions(1));
        b.key(Key::Enter, &sets);
        b.key(Key::Up, &sets);
        assert_eq!(b.key(Key::Enter, &sets), Outcome::Delete("dba".into()));
        assert_eq!(b.view, View::Sets);
    }

    #[test]
    fn esc_steps_back_one_view_at_a_time() {
        let sets = [set("sre", true, 0, 3), set("dba", true, 0, 2)];
        let mut b = Browser { view: View::Confirm(1), cursor: 1 };
        assert_eq!(b.key(Key::Esc, &sets), Outcome::None);
        assert_eq!(b.view, View::Actions(1));
        assert_eq!(b.key(Key::Esc, &sets), Outcome::None);
        assert_eq!(b, Browser { view: View::Sets, cursor: 1 }, "back on the set it came from");
        assert_eq!(b.key(Key::Esc, &sets), Outcome::Closed);
    }

    #[test]
    fn a_deleted_set_leaves_the_cursor_on_a_row() {
        let mut b = Browser { view: View::Actions(1), cursor: 1 };
        let left = [set("sre", true, 0, 3)];
        b.fit(&left);
        assert_eq!(b, Browser { view: View::Sets, cursor: 0 });
        let mut empty = Browser { view: View::Sets, cursor: 3 };
        empty.fit(&[]);
        assert_eq!(empty.cursor, 0);
    }

    #[test]
    fn every_line_reads_in_both_languages() {
        let sets = [set("sre", true, 0, 3)];
        for n in Native::ALL {
            for view in [View::Sets, View::Actions(0), View::Confirm(0)] {
                let b = Browser { view, cursor: 0 };
                assert!(!b.heading(&sets, n).is_empty() && !b.hint(&sets, n).is_empty());
                assert!(b.lines(&sets, n).iter().all(|l| !l.text.is_empty()));
            }
        }
    }
}
