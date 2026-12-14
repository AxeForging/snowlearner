//! The word cards (#464): which heard words make one, and which comes next.
//! An activity beside the lessons, never a part of them: the lessons' known
//! words are read here, and nothing is written back to the path. Pure: fed
//! the history rows and today's date.
//!
//! The boxes and their days are the questions' ([`Card`]); how an answer
//! moves a word, the daily cap and the gap after a miss are the game
//! designer's judgment, the words left out the language teacher's (#464).

use super::glossary::Glossary;
use super::heard::knows;
use super::schedule::{CONQUERED, Card, Grade, new_today};
use chrono::NaiveDate;
use std::collections::{HashMap, HashSet};

/// Words met for the first time in a day, whatever the answer.
pub const NEW_FLASHCARDS_PER_DAY: usize = 10;

/// Other cards answered before a missed one comes back.
const MISS_GAP: usize = 3;

/// Words a card alone teaches wrong: grammar, the small word of a phrasal verb
/// ("up" of "give up", which has a card of its own), and the ones whose one
/// meaning misleads in everyday sentences ("to" is not always "para").
#[rustfmt::skip]
const NO_CARD: &[&str] = &[
    "the", "an", "to", "at", "on", "by", "as", "it", "do", "does", "did", "would", "been",
    "up", "out", "off", "down", "over", "em",
    "didn't", "haven't", "hasn't", "hadn't", "wouldn't", "i've", "you've", "we've", "they've", "who've",
];

/// One word, or a short set expression, with what it means.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Flashcard {
    /// The base form: "garden" for "gardens".
    pub word: String,
    pub meaning: String,
    /// Times heard, in every form.
    pub heard: u32,
    /// The other forms heard, the most heard first; one that means something
    /// else says it: "tested: testar".
    pub forms: Vec<String>,
    /// The word as the list of capitals writes it: "Monday" for "monday" (#551).
    pub capital: Option<String>,
}

impl Flashcard {
    /// The word as it is written: heard words are kept in lowercase, and
    /// "I'm" and the words that take a capital ("English") are the ones a
    /// beginner must not read that way. Only what is shown: [`Flashcard::word`]
    /// is the key of the history.
    pub fn written(&self) -> String {
        let i_rule = || self.word.strip_prefix("i'").map_or_else(|| self.word.clone(), |rest| format!("I'{rest}"));
        self.capital.clone().unwrap_or_else(i_rule)
    }
}

/// `form`, an inflection heard of a word written `card`, with the capitals of the card: "Mondays"
/// for "mondays", "DVDs" for "dvds". Only when both have as many words, or it would guess which
/// one takes it.
fn like_card(card: &str, form: &str) -> String {
    let (card_words, form_words): (Vec<&str>, Vec<&str>) = (card.split(' ').collect(), form.split(' ').collect());
    if card_words.len() != form_words.len() {
        return form.to_string();
    }
    let like = |(c, f): (&&str, &&str)| match f.to_lowercase().strip_prefix(&c.to_lowercase()) {
        Some(rest) if c.chars().any(char::is_uppercase) => format!("{c}{rest}"),
        _ => f.to_string(),
    };
    card_words.iter().zip(&form_words).map(like).collect::<Vec<String>>().join(" ")
}

/// One answer to a card, as the history keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlashcardAnswer {
    pub word: String,
    pub day: NaiveDate,
    pub knew: bool,
}

/// The cards made of the words `heard` (each with its count, the most heard
/// first), without those with no meaning and those in `known`, which the
/// lessons taught. The most heard come first.
pub fn flashcards(
    heard: impl IntoIterator<Item = (String, u32)>,
    known: &HashSet<String>,
    glossary: &Glossary,
) -> Vec<Flashcard> {
    let base_of = |word: &str| glossary.look_up(word).and_then(|m| m.base);
    // "bridges" in a lesson taught "bridge" too.
    let taught: HashSet<String> = known.iter().map(|w| base_of(w).unwrap_or_else(|| w.clone())).collect();
    let no_card = |w: &str| glossary.has_list() && (NO_CARD.contains(&w) || w.ends_with("'d"));
    let mut out: Vec<Flashcard> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for (form, count) in heard {
        let Some(found) = glossary.look_up(&form) else { continue };
        let word = found.base.unwrap_or_else(|| form.clone());
        if no_card(&form) || no_card(&word) || taught.contains(&word) || knows(known, &form) {
            continue;
        }
        let i = *at.entry(word.clone()).or_insert_with(|| {
            let meaning = glossary.look_up(&word).map_or_else(|| found.text.clone(), |m| m.text);
            let capital = glossary.written(&word).map(str::to_string);
            out.push(Flashcard { word: word.clone(), meaning, capital, ..Default::default() });
            out.len() - 1
        });
        let card = &mut out[i];
        card.heard += count;
        if form != word {
            let other = found.text != card.meaning;
            let shown = card.capital.as_deref().map_or_else(|| form.clone(), |capital| like_card(capital, &form));
            card.forms.push(if other { format!("{shown}: {}", found.text) } else { shown });
        }
    }
    out.sort_by_key(|c| std::cmp::Reverse(c.heard)); // stable: ties keep the order heard
    out
}

/// Where each word stands, replaying `log` in order.
pub fn standings(log: &[FlashcardAnswer]) -> HashMap<String, Card> {
    let mut cards: HashMap<String, Card> = HashMap::new();
    for (i, a) in log.iter().enumerate() {
        let card = cards.entry(a.word.clone()).or_default();
        *card = answered(*card, a.knew, a.day);
        card.last_seen = i + 1;
    }
    cards
}

/// `card` after one answer on `day`. A known word goes up a box and never
/// stays in box 1, which comes back the same day; right after a miss that day
/// it keeps its box, or a forgotten word would be gone for three weeks.
fn answered(card: Card, knew: bool, day: NaiveDate) -> Card {
    if !knew {
        return card.after(Grade::Miss, day);
    }
    let missed_today = card.last_failed && card.last_day == Some(day);
    let up = if missed_today { card.box_index } else { card.box_index + 1 };
    Card { box_index: up.clamp(2, CONQUERED), ..card.after(Grade::Improve, day) }
}

/// The card to show on `day`, from `deck`: a review that is due (the lowest
/// box, then the one seen longest ago), else a new word while the day has room
/// for one, else a word missed today, which waits for [`MISS_GAP`] other
/// cards while there are any. None when the day is over.
pub fn deal<'a>(deck: &'a [Flashcard], cards: &HashMap<String, Card>, day: NaiveDate) -> Option<&'a Flashcard> {
    let card = |c: &Flashcard| cards.get(&c.word).copied().unwrap_or_default();
    let answers = cards.values().map(|card| card.last_seen).max().unwrap_or(0);
    let due = |c: &&Flashcard| card(c).is_due(day);
    let waits = |card: Card| card.last_failed && card.last_day == Some(day) && answers - card.last_seen < MISS_GAP;
    let review =
        deck.iter().filter(due).filter(|c| !waits(card(c))).min_by_key(|c| (card(c).box_index, card(c).last_seen));
    let room = new_today(cards, day) < NEW_FLASHCARDS_PER_DAY;
    let new = || deck.iter().find(|c| room && card(c).is_new());
    let missed = || deck.iter().filter(due).min_by_key(|c| card(c).last_seen);
    review.or_else(new).or_else(missed)
}

/// Days until there is a card again, once [`deal`] has none for `day`; None
/// when `deck` has no card at all.
pub fn returns_in(deck: &[Flashcard], cards: &HashMap<String, Card>, day: NaiveDate) -> Option<i64> {
    // A word still new only waits for tomorrow's room.
    deck.iter().map(|c| cards.get(&c.word).map_or(1, |card| card.returns_in(day)).max(1)).min()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::Native;

    fn day(n: i64) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 1).unwrap() + chrono::Duration::days(n)
    }

    fn english() -> Glossary {
        Glossary::new(&[], "en", Native::PtBr)
    }

    fn made_of(heard: &[(&str, u32)], known: &[&str]) -> Vec<Flashcard> {
        let known = known.iter().map(|w| w.to_string()).collect();
        flashcards(heard.iter().map(|(w, n)| (w.to_string(), *n)), &known, &english())
    }

    fn words(deck: &[Flashcard]) -> Vec<&str> {
        deck.iter().map(|c| c.word.as_str()).collect()
    }

    fn deck(words: &[&str]) -> Vec<Flashcard> {
        words.iter().map(|w| Flashcard { word: w.to_string(), ..Default::default() }).collect()
    }

    /// A learner going through `deck`: what is dealt, and what they answer.
    struct Play {
        deck: Vec<Flashcard>,
        log: Vec<FlashcardAnswer>,
    }

    impl Play {
        fn new(words: &[&str]) -> Play {
            Play { deck: deck(words), log: Vec::new() }
        }

        fn dealt(&self, d: i64) -> Option<String> {
            deal(&self.deck, &standings(&self.log), day(d)).map(|c| c.word.clone())
        }

        /// Answers the card dealt on day `d`; returns its word.
        fn answer(&mut self, d: i64, knew: bool) -> String {
            let word = self.dealt(d).expect("a card");
            self.log.push(FlashcardAnswer { word: word.clone(), day: day(d), knew });
            word
        }

        fn box_of(&self, word: &str) -> u8 {
            standings(&self.log)[word].box_index
        }
    }

    #[test]
    fn a_heard_word_makes_a_card_with_its_meaning_the_most_heard_first() {
        let cards = made_of(&[("water", 1), ("bridge", 7), ("give up", 3)], &[]);
        assert_eq!(words(&cards), ["bridge", "give up", "water"]);
        assert_eq!((cards[0].meaning.as_str(), cards[0].heard), ("ponte", 7));
        assert_eq!(cards[1].meaning, "desistir", "a short set expression is a card too");
    }

    #[test]
    fn a_word_with_no_meaning_never_makes_a_card() {
        assert!(made_of(&[("zarch", 40), ("astad", 9)], &[]).is_empty());
    }

    #[test]
    fn a_word_the_lessons_taught_makes_no_card_in_any_of_its_forms() {
        assert_eq!(words(&made_of(&[("bridge", 4), ("water", 2)], &["bridge"])), ["water"]);
        assert!(made_of(&[("bridges", 4)], &["bridge"]).is_empty(), "heard in the plural");
        assert!(made_of(&[("bridge", 4)], &["bridges"]).is_empty(), "taught in the plural");
    }

    #[test]
    fn the_forms_of_a_word_are_one_card_that_says_what_was_heard() {
        let cards = made_of(&[("went", 5), ("gardens", 3), ("garden", 2), ("goes", 1)], &[]);
        assert_eq!(words(&cards), ["go", "garden"]);
        assert_eq!((cards[0].heard, &cards[0].forms), (6, &vec!["went".to_string(), "goes".to_string()]));
        assert_eq!((cards[1].meaning.as_str(), cards[1].heard), ("jardim", 5));
        let test = &made_of(&[("tested", 2), ("test", 1)], &[])[0];
        assert_eq!((test.meaning.as_str(), test.forms[0].as_str()), ("teste", "tested: testar"));
    }

    #[test]
    fn a_word_that_takes_a_capital_is_shown_with_it_and_kept_in_lowercase() {
        let heard = [("english", 9), ("monday", 8), ("january", 7), ("brazil", 6), ("bridge", 5), ("i'm", 4)];
        let cards = made_of(&heard, &[]);
        let shown: Vec<String> = cards.iter().map(Flashcard::written).collect();
        assert_eq!(shown, ["English", "Monday", "January", "Brazil", "bridge", "I'm"]);
        assert_eq!(
            words(&cards),
            ["english", "monday", "january", "brazil", "bridge", "i'm"],
            "the key of the history"
        );
    }

    #[test]
    fn the_names_that_gained_a_meaning_make_a_card_with_their_capital() {
        let heard = [
            ("christian", 5),
            ("argentinian", 4),
            ("new zealand", 3),
            ("netflix", 2),
            ("valentine's day", 1),
            ("iran", 1),
        ];
        let cards = made_of(&heard, &[]);
        let shown: Vec<String> = cards.iter().map(Flashcard::written).collect();
        assert_eq!(shown, ["Christian", "Argentinian", "New Zealand", "Netflix", "Valentine's Day", "Iran"]);
        assert_eq!(cards[5].meaning, "Irã");
    }

    #[test]
    fn a_nationality_made_of_a_common_word_is_shown_with_its_capital() {
        let cards = made_of(&[("argentine", 2), ("basque", 1)], &[]);
        assert_eq!(cards.iter().map(Flashcard::written).collect::<Vec<_>>(), ["Argentine", "Basque"]);
    }

    #[test]
    fn a_word_with_two_senses_stays_in_lowercase() {
        let cards = made_of(&[("march", 3), ("polish", 2), ("may", 1)], &[]);
        assert_eq!(cards.iter().map(Flashcard::written).collect::<Vec<_>>(), ["march", "polish", "may"]);
    }

    #[test]
    fn an_expression_is_shown_as_it_is_written() {
        let cards = made_of(&[("merry christmas", 2), ("arctic ocean", 1), ("give up", 1)], &[]);
        assert_eq!(
            cards.iter().map(Flashcard::written).collect::<Vec<_>>(),
            ["Merry Christmas", "Arctic Ocean", "give up"]
        );
        assert_eq!(cards[0].word, "merry christmas");
    }

    #[test]
    fn the_forms_heard_are_written_like_the_card() {
        let cards = made_of(&[("monday", 3), ("mondays", 2), ("went", 1), ("go", 1)], &[]);
        assert_eq!((cards[0].written().as_str(), &cards[0].forms), ("Monday", &vec!["Mondays".to_string()]));
        assert_eq!(cards[1].forms, ["went"], "a word in lowercase keeps its forms so");
        let dvd = &made_of(&[("dvd", 3), ("dvds", 2)], &[]);
        assert_eq!((dvd[0].written().as_str(), &dvd[0].forms), ("DVD", &vec!["DVDs".to_string()]));
        let american = &made_of(&[("americans", 2)], &[])[0];
        assert_eq!((american.written().as_str(), american.word.as_str()), ("American", "american"));
    }

    #[test]
    fn grammar_and_particles_make_no_card_and_the_expression_does() {
        let heard = [("the", 90), ("to", 80), ("up", 30), ("does", 9), ("been", 8), ("i'd", 5), ("give up", 2)];
        assert_eq!(words(&made_of(&heard, &[])), ["give up"]);
        assert_eq!(words(&made_of(&[("i'm", 3), ("you", 2), ("is", 1)], &[])), ["i'm", "you", "is"]);
    }

    #[test]
    fn a_word_known_at_first_sight_comes_back_tomorrow_and_then_ever_later() {
        let mut p = Play::new(&["bridge"]);
        let mut d = 0;
        for (gap, box_index) in [(1, 2), (3, 3), (7, 4), (21, 5), (21, 5)] {
            p.answer(d, true);
            assert_eq!(p.box_of("bridge"), box_index);
            assert_eq!(p.dealt(d), None, "not again the same day");
            assert_eq!(p.dealt(d + gap - 1), None);
            d += gap;
            assert!(p.dealt(d).is_some(), "back after {gap} days");
        }
    }

    #[test]
    fn a_missed_word_returns_after_three_others_and_a_known_one_does_not() {
        let mut p = Play::new(&["a1", "b2", "c3", "d4", "e5"]);
        p.answer(0, false);
        let next: Vec<String> = (0..3).map(|_| p.answer(0, true)).collect();
        assert_eq!(next, ["b2", "c3", "d4"]);
        assert_eq!(p.answer(0, true), "a1", "back after three");
        assert_eq!(p.answer(0, true), "e5");
        assert_eq!(p.dealt(0), None, "every one of them is known now");
    }

    #[test]
    fn a_missed_word_comes_back_at_once_when_nothing_else_is_left() {
        let mut p = Play::new(&["a1", "b2"]);
        p.answer(0, false);
        p.answer(0, true);
        assert_eq!(p.answer(0, false), "a1");
        assert_eq!(p.dealt(0).as_deref(), Some("a1"));
    }

    #[test]
    fn a_word_left_on_a_miss_is_the_first_one_the_next_day() {
        let mut p = Play::new(&["a1", "b2"]);
        p.answer(0, false);
        assert_eq!(p.dealt(1).as_deref(), Some("a1"));
        assert_eq!(p.dealt(5).as_deref(), Some("a1"));
    }

    #[test]
    fn knowing_a_word_right_after_missing_it_does_not_send_it_three_weeks_away() {
        let mut p = Play::new(&["bridge"]);
        for d in [0, 1, 4, 11] {
            p.answer(d, true);
        }
        assert_eq!(p.box_of("bridge"), CONQUERED);
        p.answer(32, false);
        p.answer(32, true);
        assert_eq!(p.box_of("bridge"), 4);
        assert_eq!((p.dealt(38), p.dealt(39).as_deref()), (None, Some("bridge")), "seven days, not 21");
    }

    #[test]
    fn no_more_new_words_than_the_cap_are_dealt_in_a_day() {
        let many: Vec<String> = (0..40).map(|i| format!("word{i}")).collect();
        let mut p = Play::new(&many.iter().map(String::as_str).collect::<Vec<_>>());
        // Every word missed the first time and known the second.
        let mut met = HashSet::new();
        while let Some(word) = p.dealt(0) {
            let again = !met.insert(word);
            p.answer(0, again);
        }
        assert_eq!((met.len(), p.log.len()), (NEW_FLASHCARDS_PER_DAY, 20));
        p.log.clear();
        (0..10).for_each(|_| drop(p.answer(0, true)));
        assert_eq!(p.dealt(0), None);
        assert_eq!(returns_in(&p.deck, &standings(&p.log), day(0)), Some(1));
        let tomorrow: HashSet<String> = (0..20).map(|_| p.answer(1, true)).collect();
        assert_eq!(tomorrow.len(), 20, "ten reviews and ten new ones");
        assert_eq!(p.dealt(1), None);
    }

    #[test]
    fn reviews_come_before_new_words() {
        let mut p = Play::new(&["a1", "b2"]);
        p.answer(0, true);
        p.deck.insert(0, Flashcard { word: "new".into(), ..Default::default() });
        assert_eq!(p.dealt(1).as_deref(), Some("a1"));
    }

    #[test]
    fn the_day_s_end_says_in_how_many_days_the_next_card_comes() {
        let mut p = Play::new(&["a1"]);
        assert_eq!(returns_in(&[], &HashMap::new(), day(0)), None, "no card at all");
        p.answer(0, true);
        p.answer(1, true);
        assert_eq!(returns_in(&p.deck, &standings(&p.log), day(1)), Some(3));
        assert_eq!(returns_in(&p.deck, &standings(&p.log), day(3)), Some(1));
    }

    #[test]
    fn a_word_the_lessons_taught_since_is_dealt_no_more() {
        let mut p = Play::new(&["a1"]);
        p.answer(0, true);
        p.deck.clear();
        assert_eq!(p.dealt(9), None);
    }

    /// `NO_CARD` must name words the glossary really has, or a typo hides nothing.
    #[test]
    fn every_word_left_out_has_a_meaning_to_leave_out() {
        let g = english();
        for w in NO_CARD {
            assert!(g.look_up(w).is_some(), "{w}");
        }
    }
}
