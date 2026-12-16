//! The card of new lessons (#622): when one of the learner's lesson sets
//! appears or grows, it says so and offers to practice it now; while only
//! that set is ticked, it offers the way back to the learner's own topics.
//! Pure state + drawing, with the look of the what's-new card; the app owns
//! the window, the settings and the mark of what was seen.

use super::flashcard::{ACCENT, BUTTON_H, DIM, INK, button_box, centered, cut, frame};
use crate::lang::text;
use crate::lang::{Native, T};
use crate::learn::deck::{Deck, LEVELS};
use crate::render::canvas::{CLEAR, Canvas};
use crate::render::font;
use std::collections::HashMap;

pub const WIDTH: i32 = 232;
/// The history `meta` key keeping which sets, at which size, were offered.
pub const SEEN_KEY: &str = "lesson_sets_seen";
/// Sets listed on one card; more are counted.
const MOST: usize = 3;
const TOP: i32 = 24;
const ROW_H: i32 = font::LINE_H - 1;
const GAP: i32 = 4;
const BUTTON_W: i32 = (WIDTH - 24) / 2;
const FOOT: i32 = BUTTON_H + 12;

/// A button: what it does, its label, and where it is (x, y, w, h).
type Button = (Click, &'static str, (i32, i32, i32, i32));

/// One of the learner's sets as the deck holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetSummary {
    pub id: String,
    pub title: String,
    pub lessons: usize,
    /// Easiest and hardest level it has.
    pub levels: (String, String),
    pub topics: Vec<String>,
}

/// Every set added to `deck`, in load order.
pub fn summaries(deck: &Deck) -> Vec<SetSummary> {
    let rank = |l: &str| LEVELS.iter().position(|x| *x == l).unwrap_or(0);
    deck.sets
        .iter()
        .map(|s| {
            let lessons: Vec<_> = deck.phrases.iter().filter(|p| p.set.as_deref() == Some(s.id.as_str())).collect();
            let mut levels: Vec<&str> = lessons.iter().filter_map(|p| p.level.as_deref()).collect();
            levels.sort_by_key(|l| rank(l));
            let mut topics: Vec<String> = Vec::new();
            for p in &lessons {
                if !topics.contains(&p.topic) {
                    topics.push(p.topic.clone());
                }
            }
            let (lo, hi) = (levels.first().copied().unwrap_or_default(), levels.last().copied().unwrap_or_default());
            SetSummary {
                id: s.id.clone(),
                title: s.title.clone(),
                lessons: lessons.len(),
                levels: (lo.to_string(), hi.to_string()),
                topics,
            }
        })
        .collect()
}

/// What to keep as seen once the card was offered: each set and its size.
pub fn seen_mark(sets: &[SetSummary]) -> String {
    let mut parts: Vec<String> = sets.iter().map(|s| format!("{}={}", s.id, s.lessons)).collect();
    parts.sort();
    parts.join(",")
}

/// The sets to offer: the ones never seen, or with more lessons than when
/// they were last offered. A set that shrank or stayed the same is not news.
pub fn due(sets: &[SetSummary], seen: Option<&str>) -> Vec<SetSummary> {
    let seen: HashMap<&str, usize> = seen
        .unwrap_or_default()
        .split(',')
        .filter_map(|part| part.split_once('='))
        .filter_map(|(id, n)| Some((id, n.parse().ok()?)))
        .collect();
    sets.iter().filter(|s| seen.get(s.id.as_str()).is_none_or(|&n| s.lessons > n)).cloned().collect()
}

/// The topics to tick to practice `sets` alone.
pub fn topics_of(sets: &[SetSummary]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in sets.iter().flat_map(|s| &s.topics) {
        if !out.contains(t) {
            out.push(t.clone());
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Offer {
    /// Sets that appeared or grew.
    New(Vec<SetSummary>),
    /// Only this set is being practiced; the learner's topics wait.
    Back { title: String },
}

/// What a click on the card asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    Practice,
    Back,
    Close,
}

pub struct LessonsCard {
    offer: Offer,
    native: Native,
    /// The button the keyboard is on: 0 the main one, 1 Fechar.
    focus: usize,
}

impl LessonsCard {
    pub fn new(offer: Offer) -> LessonsCard {
        LessonsCard { offer, native: Native::default(), focus: 0 }
    }

    pub fn offer(&self) -> &Offer {
        &self.offer
    }

    /// For a window about to open, in the learner's language.
    pub fn open(&mut self, native: Native) {
        self.native = native;
    }

    fn title(&self) -> String {
        match &self.offer {
            Offer::New(_) => T::NewLessonsTitle.get(self.native).to_string(),
            Offer::Back { title } => T::PracticingSet.fill(self.native, &[&text::mine(title)]),
        }
    }

    /// The rows under the title, each with its colour and the gap over it.
    pub fn rows(&self) -> Vec<(String, crate::render::canvas::Rgba, i32)> {
        let n = self.native;
        match &self.offer {
            Offer::New(sets) => {
                let mut out = Vec::new();
                for s in sets.iter().take(MOST) {
                    let levels = if s.levels.0 == s.levels.1 {
                        s.levels.0.clone()
                    } else {
                        format!("{}–{}", s.levels.0, s.levels.1)
                    };
                    out.push((text::mine(&s.title), ACCENT, GAP));
                    out.push((T::NewLessonsCount.fill(n, &[&s.lessons, &levels]), DIM, 0));
                }
                if sets.len() > MOST {
                    out.push((T::NewLessonsMore.fill(n, &[&(sets.len() - MOST)]), DIM, GAP));
                }
                out
            }
            Offer::Back { .. } => vec![(T::PracticingHint.get(n).to_string(), DIM, 0)],
        }
    }

    /// Art pixels the card takes.
    pub fn size(&self) -> (i32, i32) {
        let rows: i32 = self.rows().iter().enumerate().map(|(i, r)| ROW_H + if i == 0 { 0 } else { r.2 }).sum();
        (WIDTH, TOP + rows + FOOT)
    }

    fn buttons(&self) -> [Button; 2] {
        let y = self.size().1 - BUTTON_H - 6;
        let main = match self.offer {
            Offer::New(_) => (Click::Practice, T::NewLessonsPractice.get(self.native)),
            Offer::Back { .. } => (Click::Back, T::BackToMyTopics.get(self.native)),
        };
        [
            (main.0, main.1, (8, y, BUTTON_W, BUTTON_H)),
            (Click::Close, T::CardClose.get(self.native), (16 + BUTTON_W, y, BUTTON_W, BUTTON_H)),
        ]
    }

    /// ← → (and Tab) move the keyboard between the two buttons.
    pub fn step(&mut self, _forward: bool) {
        self.focus = 1 - self.focus;
    }

    /// What Enter presses: the button the keyboard is on.
    pub fn enter(&self) -> Click {
        self.buttons()[self.focus].0
    }

    /// The button under a click at art coordinates.
    pub fn click_at(&self, (x, y): (i32, i32)) -> Option<Click> {
        self.buttons()
            .into_iter()
            .find(|(_, _, (bx, by, bw, bh))| (*bx..bx + bw).contains(&x) && (*by..by + bh).contains(&y))
            .map(|(c, _, _)| c)
    }

    /// The card on a canvas of its [`size`](LessonsCard::size); `cursor` lights
    /// the button under it.
    pub fn draw(&self, c: &mut Canvas, cursor: Option<(i32, i32)>) {
        c.clear(CLEAR);
        frame(c);
        centered(c, &self.title(), 8, INK);
        let mut y = TOP;
        for (i, (text, ink, gap)) in self.rows().into_iter().enumerate() {
            if i > 0 {
                y += gap;
            }
            font::draw(c, 8, y, &cut(&text, WIDTH - 16), ink);
            y += ROW_H;
        }
        let hover = cursor.and_then(|p| self.click_at(p));
        for (i, (click, label, at)) in self.buttons().into_iter().enumerate() {
            let lit = hover.map_or(i == self.focus, |h| h == click);
            button_box(c, at, i == 0, lit);
            let label = cut(label, at.2 - 4);
            font::draw(c, at.0 + (at.2 - font::text_width(&label)) / 2, at.1, &label, INK);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learn::deck::{Phrase, SetInfo};

    fn deck_with(sets: &[(&str, &str, &[&str])]) -> Deck {
        let mut deck =
            Deck::parse("language='en'\nnative='pt-BR'\ntitle='t'\n[[phrase]]\nsay='Hi'\nmeaning='Oi'\n").unwrap();
        for (id, title, levels) in sets {
            deck.sets.push(SetInfo { id: id.to_string(), title: title.to_string() });
            for (i, level) in levels.iter().enumerate() {
                let mut p = Phrase::new(&format!("{id} {i}"), "m");
                p.level = Some(level.to_string());
                p.topic = format!("{id} topic");
                p.set = Some(id.to_string());
                deck.phrases.push(p);
            }
        }
        deck
    }

    #[test]
    fn a_set_is_summed_up_by_its_lessons_levels_and_topic() {
        let s = &summaries(&deck_with(&[("sre", "Plantão de SRE", &["A2", "PRE-A1", "A1"])]))[0];
        assert_eq!((s.lessons, s.levels.clone()), (3, ("PRE-A1".into(), "A2".into())));
        assert_eq!(s.topics, ["sre topic"]);
    }

    #[test]
    fn a_new_set_is_offered_once_and_again_only_when_it_grows() {
        let first = summaries(&deck_with(&[("sre", "SRE", &["A1", "A1"])]));
        assert_eq!(due(&first, None).len(), 1, "never seen");
        let mark = seen_mark(&first);
        assert!(due(&first, Some(&mark)).is_empty(), "the same set at the same size is not news");
        let grown = summaries(&deck_with(&[("sre", "SRE", &["A1", "A1", "A2"])]));
        assert_eq!(due(&grown, Some(&mark)).len(), 1, "it grew");
        let shrunk = summaries(&deck_with(&[("sre", "SRE", &["A1"])]));
        assert!(due(&shrunk, Some(&mark)).is_empty(), "fewer lessons is not news");
        let other = summaries(&deck_with(&[("sre", "SRE", &["A1", "A1"]), ("dba", "DBA", &["A1"])]));
        assert_eq!(due(&other, Some(&mark)).iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["dba"]);
    }

    #[test]
    fn a_broken_mark_offers_every_set_rather_than_none() {
        let sets = summaries(&deck_with(&[("sre", "SRE", &["A1"])]));
        assert_eq!(due(&sets, Some("garbage,,=x")).len(), 1);
    }

    #[test]
    fn the_card_names_each_new_set_its_size_and_levels() {
        let sets = summaries(&deck_with(&[("sre", "Plantão de SRE", &["PRE-A1", "A2"])]));
        let mut card = LessonsCard::new(Offer::New(sets));
        card.open(Native::PtBr);
        let rows: Vec<String> = card.rows().into_iter().map(|r| r.0).collect();
        assert_eq!(rows, ["★ Plantão de SRE", "2 lições · PRE-A1–A2"], "the set's name carries the mark");
        card.open(Native::En);
        assert_eq!(card.rows()[1].0, "2 lessons · PRE-A1–A2");
    }

    #[test]
    fn many_new_sets_fit_and_the_rest_are_counted() {
        let five: Vec<(String, String)> = (0..5).map(|i| (format!("s{i}"), format!("Set {i}"))).collect();
        let specs: Vec<(&str, &str, &[&str])> =
            five.iter().map(|(id, t)| (id.as_str(), t.as_str(), &["A1"][..])).collect();
        let mut card = LessonsCard::new(Offer::New(summaries(&deck_with(&specs))));
        card.open(Native::PtBr);
        assert_eq!(card.rows().len(), MOST * 2 + 1);
        assert!(
            card.size().1 <= super::super::whats_new::MAX_HEIGHT,
            "no taller than the card of what changed: {:?}",
            card.size()
        );
    }

    #[test]
    fn the_buttons_answer_clicks_and_their_labels_fit() {
        for native in [Native::PtBr, Native::En] {
            for offer in [Offer::New(Vec::new()), Offer::Back { title: "SRE".into() }] {
                let mut card = LessonsCard::new(offer);
                card.open(native);
                let [(main, label, at), (close, close_label, cat)] = card.buttons();
                assert!(font::text_width(label) <= at.2 - 4, "{label:?} overflows its button");
                assert!(font::text_width(close_label) <= cat.2 - 4);
                assert_eq!(card.click_at((at.0 + 2, at.1 + 2)), Some(main));
                assert_eq!(card.click_at((cat.0 + 2, cat.1 + 2)), Some(close));
                assert_eq!(card.click_at((1, 1)), None);
            }
        }
    }

    #[test]
    fn practicing_one_set_ticks_its_topics_once() {
        let sets = summaries(&deck_with(&[("sre", "SRE", &["A1"]), ("dba", "DBA", &["A1"])]));
        assert_eq!(topics_of(&sets), ["sre topic", "dba topic"]);
    }

    #[test]
    fn the_keyboard_answers_like_the_mouse() {
        let mut card = LessonsCard::new(Offer::New(Vec::new()));
        assert_eq!(card.enter(), Click::Practice, "Enter takes the main button first");
        card.step(true);
        assert_eq!(card.enter(), Click::Close, "→ moves to Fechar");
        card.step(true);
        assert_eq!(card.enter(), Click::Practice, "and wraps back");
        card.step(false);
        assert_eq!(card.enter(), Click::Close, "← moves the other way");
        let mut back = LessonsCard::new(Offer::Back { title: "SRE".into() });
        assert_eq!(back.enter(), Click::Back, "on the way back Enter gives the topics back");
        back.open(Native::En);
        assert_eq!(back.title(), "Practicing: ★ SRE", "the set being practiced carries the mark");
    }

    #[test]
    fn the_button_the_keyboard_is_on_is_drawn_lit() {
        let mut card = LessonsCard::new(Offer::New(Vec::new()));
        card.open(Native::PtBr);
        let (w, h) = card.size();
        let lit = |card: &LessonsCard| {
            let mut c = Canvas::new(w, h);
            card.draw(&mut c, None);
            c
        };
        let first = lit(&card);
        card.step(true);
        let second = lit(&card);
        assert_ne!(first.bytes(), second.bytes(), "moving the keyboard focus changes what is lit");
    }
}
