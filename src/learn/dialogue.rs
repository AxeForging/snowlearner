//! Dialogues (#445): a short scripted exchange in one situation, the way a
//! job interview opens or a daily stand-up goes. Each turn is an existing
//! question family (#220) played at the dialogue's level, so a dialogue only
//! ever asks phrases the path already teaches. Pure: decks in, phrases out.

use super::deck::{LEVELS, PRE_A1, Phrase};
use super::schedule::{CONQUERED, Card, REINFORCED_BOX};
use anyhow::{Result, bail};
use chrono::NaiveDate;
use std::collections::HashMap;

/// The levels every dialogue plays at: guided at pre-A1, then from memory
/// at A1. Each turn needs a rung at both.
pub const DIALOGUE_LEVELS: [&str; 2] = [PRE_A1, "A1"];

/// Fewest turns that make an exchange rather than a single question.
pub const MIN_TURNS: usize = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dialogue {
    /// Lowercase ASCII and '-', unique in the deck.
    pub id: String,
    /// The topic every turn belongs to (pt-BR key, like the phrases').
    pub topic: String,
    /// Where it happens, in the deck's native language.
    pub situation: String,
    /// The question families asked, in order.
    pub turns: Vec<String>,
}

impl Dialogue {
    /// The phrase each turn asks at `level`, in order: the rung of its family
    /// there. None when a turn has no question at that level (a deck without
    /// the rung, or one left out because it needs the learner's name).
    pub fn at<'a>(&self, phrases: &'a [Phrase], level: &str) -> Option<Vec<&'a Phrase>> {
        self.indices(phrases, level).map(|ix| ix.into_iter().map(|i| &phrases[i]).collect())
    }

    /// [`Dialogue::at`] as positions in `phrases`.
    pub fn indices(&self, phrases: &[Phrase], level: &str) -> Option<Vec<usize>> {
        self.turns.iter().map(|f| rung(phrases, f, level)).collect()
    }
}

/// Where the question of `family` at `level` sits in `phrases`.
fn rung(phrases: &[Phrase], family: &str, level: &str) -> Option<usize> {
    phrases
        .iter()
        .position(|p| p.ask.is_some() && p.family.as_deref() == Some(family) && p.level.as_deref() == Some(level))
}

/// The history key a dialogue's own card is kept under, one per level (#446).
pub fn key(id: &str, level: &str) -> String {
    format!("dialogue:{id}:{level}")
}

/// The level a learner who practises up to `max_level` plays dialogues at:
/// the highest of [`DIALOGUE_LEVELS`] not above it.
pub fn level_for(max_level: &str) -> Option<&'static str> {
    let rank = |l: &str| LEVELS.iter().position(|x| *x == l);
    let top = rank(max_level)?;
    DIALOGUE_LEVELS.iter().rev().copied().find(|l| rank(l).is_some_and(|r| r <= top))
}

/// Where a dialogue stands for the learner (#446), for PROGRESSO.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// Some turn's question was never answered right (or is outside the topics).
    Locked,
    /// Open with the answers shown.
    Guided,
    /// Open from memory.
    Memory,
    /// Its own card reached `CONQUERED`.
    Conquered,
}

/// Each dialogue at the learner's level with where it stands and the offer
/// it makes when open. Dialogues without every turn at that level are left out.
fn assess(
    dialogues: &[Dialogue],
    phrases: &[Phrase],
    allowed: &[usize],
    cards: &HashMap<String, Card>,
    dialogue_cards: &HashMap<String, Card>,
    max_level: &str,
) -> Vec<(Standing, Offer, Card)> {
    let Some(level) = level_for(max_level) else { return Vec::new() };
    dialogues
        .iter()
        .enumerate()
        .filter_map(|(i, d)| {
            let turns = d.indices(phrases, level)?;
            let boxes: Vec<u8> = turns
                .iter()
                .map(|&t| phrases[t].ask.as_ref().and_then(|a| cards.get(a)).map_or(0, |c| c.box_index))
                .collect();
            let ready = turns.iter().all(|t| allowed.contains(t)) && boxes.iter().all(|&b| b >= 1);
            let guided = boxes.iter().any(|&b| b < REINFORCED_BOX);
            let card = dialogue_cards.get(&key(&d.id, level)).copied().unwrap_or_default();
            let standing = match () {
                _ if !ready => Standing::Locked,
                _ if card.box_index >= CONQUERED => Standing::Conquered,
                _ if guided => Standing::Guided,
                _ => Standing::Memory,
            };
            Some((standing, Offer { dialogue: i, level, turns, guided }, card))
        })
        .collect()
}

/// Every dialogue at the learner's level and where it stands, in deck order.
pub fn standings(
    dialogues: &[Dialogue],
    phrases: &[Phrase],
    allowed: &[usize],
    cards: &HashMap<String, Card>,
    dialogue_cards: &HashMap<String, Card>,
    max_level: &str,
) -> Vec<Standing> {
    assess(dialogues, phrases, allowed, cards, dialogue_cards, max_level).into_iter().map(|(s, _, _)| s).collect()
}

/// A dialogue ready to play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// Position in the deck's dialogues.
    pub dialogue: usize,
    pub level: &'static str,
    /// The phrase each turn asks, in order.
    pub turns: Vec<usize>,
    /// The answer is shown on every turn (some turn is not reinforced yet):
    /// a run that never grades its questions and keeps its own card low.
    pub guided: bool,
}

/// The dialogue to play now, if any (#446). One opens once every turn's
/// question was answered right at least once (box 1); it is played guided
/// until every turn is reinforced (`REINFORCED_BOX`), then from memory. Of
/// the open ones, a due one comes first, then one never played, in deck
/// order. `allowed` are the questions the learner's topics and level let in.
pub fn offer(
    dialogues: &[Dialogue],
    phrases: &[Phrase],
    allowed: &[usize],
    cards: &HashMap<String, Card>,
    dialogue_cards: &HashMap<String, Card>,
    max_level: &str,
    today: NaiveDate,
) -> Option<Offer> {
    let open: Vec<(Offer, Card)> = assess(dialogues, phrases, allowed, cards, dialogue_cards, max_level)
        .into_iter()
        .filter(|(s, _, _)| *s != Standing::Locked)
        .map(|(_, o, c)| (o, c))
        .collect();
    let due = open.iter().find(|(_, c)| c.is_due(today));
    let new = open.iter().find(|(_, c)| c.is_new());
    due.or(new).map(|(o, _)| o.clone())
}

/// How a played dialogue is written down for its card: (passed, try number).
/// Every turn clean is a clean answer; a turn that needed a retry makes it a
/// pass on a later try; a turn whose answer had to be revealed is a miss.
pub fn outcome(retried: bool, missed: bool) -> (bool, u32) {
    match (missed, retried) {
        (true, _) => (false, 1),
        (false, true) => (true, 2),
        (false, false) => (true, 1),
    }
}

/// Every dialogue against the deck it ships in, once its sources are merged:
/// each turn a known family, with a question at every [`DIALOGUE_LEVELS`],
/// in the dialogue's topic.
pub fn check(dialogues: &[Dialogue], phrases: &[Phrase]) -> Result<()> {
    for d in dialogues {
        for family in &d.turns {
            let members: Vec<&Phrase> = phrases.iter().filter(|p| p.family.as_deref() == Some(family)).collect();
            if members.is_empty() {
                bail!("dialogue {:?}: turn {family:?} names no family in the deck", d.id);
            }
            for level in DIALOGUE_LEVELS {
                let Some(p) = rung(phrases, family, level).map(|i| &phrases[i]) else {
                    bail!("dialogue {:?}: family {family:?} has no question at {level}", d.id);
                };
                if p.topic != d.topic {
                    bail!("dialogue {:?}: turn {family:?} is in topic {:?}, not {:?}", d.id, p.topic, d.topic);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learn::deck::Deck;

    const HEAD: &str = "language='en'\nnative='pt-BR'\ntitle='t'\n";

    fn phrase(say: &str, ask: &str, family: &str, level: &str, topic: &str) -> String {
        format!(
            "[[phrase]]\nsay={say:?}\nask={ask:?}\nfamily={family:?}\nlevel={level:?}\ntopic={topic:?}\nmeaning='m'\nsituation='s'\n"
        )
    }

    /// Two families with a pre-A1 and an A1 rung, in "entrevista".
    fn base() -> String {
        [
            phrase("Fine, thanks.", "How are you today?", "greet", "PRE-A1", "entrevista"),
            phrase("Nice to meet you too.", "Nice to meet you, I'm Sarah.", "greet", "A1", "entrevista"),
            phrase("Brazil.", "Where are you from?", "from", "PRE-A1", "entrevista"),
            phrase("I live in Brazil.", "Where do you live?", "from", "A1", "entrevista"),
        ]
        .concat()
    }

    fn deck(dialogues: &str, extra: &str) -> Result<Deck> {
        let d = Deck::parse(&format!("{HEAD}{}{extra}{dialogues}", base()))?;
        check(&d.dialogues, &d.phrases)?;
        Ok(d)
    }

    fn dialogue(id: &str, topic: &str, turns: &str) -> String {
        format!("[[dialogue]]\nid={id:?}\ntopic={topic:?}\nsituation='Uma entrevista.'\nturns={turns}\n")
    }

    fn err(r: Result<Deck>) -> String {
        format!("{:#}", r.expect_err("the deck is refused"))
    }

    #[test]
    fn a_dialogue_resolves_to_the_rung_of_each_turn_at_its_level() {
        let d = deck(&dialogue("opening", "entrevista", r#"["greet", "from"]"#), "").unwrap();
        let asks = |level| -> Vec<String> {
            d.dialogues[0].at(&d.phrases, level).unwrap().iter().map(|p| p.ask.clone().unwrap()).collect()
        };
        assert_eq!(asks("PRE-A1"), ["How are you today?", "Where are you from?"]);
        assert_eq!(asks("A1"), ["Nice to meet you, I'm Sarah.", "Where do you live?"]);
        assert!(d.dialogues[0].at(&d.phrases, "B1").is_none(), "no rung there");
    }

    #[test]
    fn a_turn_naming_an_unknown_family_is_refused() {
        let e = err(deck(&dialogue("opening", "entrevista", r#"["greet", "nope"]"#), ""));
        assert!(e.contains("opening") && e.contains("nope"), "{e}");
    }

    #[test]
    fn a_family_without_a_pre_a1_or_an_a1_rung_is_refused() {
        let only_a1 = phrase("Sure.", "Can you share your screen?", "screen", "A1", "entrevista");
        let e = err(deck(&dialogue("call", "entrevista", r#"["greet", "screen"]"#), &only_a1));
        assert!(e.contains("screen") && e.contains("PRE-A1"), "{e}");
    }

    #[test]
    fn a_turn_from_another_topic_is_refused() {
        let other = [
            phrase("Water.", "Anything to drink?", "drink", "PRE-A1", "restaurante"),
            phrase("Just water.", "Juice or soda?", "drink", "A1", "restaurante"),
        ]
        .concat();
        let e = err(deck(&dialogue("opening", "entrevista", r#"["greet", "drink"]"#), &other));
        assert!(e.contains("drink") && e.contains("restaurante"), "{e}");
    }

    #[test]
    fn a_duplicate_id_a_bad_id_and_a_single_turn_are_refused() {
        let two = dialogue("opening", "entrevista", r#"["greet", "from"]"#);
        assert!(err(deck(&format!("{two}{two}"), "")).contains("opening"));
        assert!(err(deck(&dialogue("Opening!", "entrevista", r#"["greet", "from"]"#), "")).contains("Opening!"));
        assert!(err(deck(&dialogue("solo", "entrevista", r#"["greet"]"#), "")).contains("solo"));
    }

    fn cards_at(d: &Deck, level: &str, boxes: &[u8]) -> HashMap<String, Card> {
        let turns = d.dialogues[0].at(&d.phrases, level).unwrap();
        turns
            .iter()
            .zip(boxes)
            .map(|(p, &b)| (p.ask.clone().unwrap(), Card { box_index: b, ..Card::default() }))
            .collect()
    }

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 11).unwrap()
    }

    fn offered(d: &Deck, cards: &HashMap<String, Card>, played: &HashMap<String, Card>, max: &str) -> Option<Offer> {
        let all: Vec<usize> = (0..d.phrases.len()).collect();
        offer(&d.dialogues, &d.phrases, &all, cards, played, max, today())
    }

    #[test]
    fn a_dialogue_plays_at_the_highest_dialogue_level_the_learner_reaches() {
        assert_eq!(level_for("PRE-A1"), Some("PRE-A1"));
        assert_eq!(level_for("A1"), Some("A1"));
        assert_eq!(level_for("B2"), Some("A1"));
        assert_eq!(level_for("Z9"), None);
    }

    #[test]
    fn a_guided_dialogue_opens_when_every_turn_was_answered_once() {
        let d = deck(&dialogue("opening", "entrevista", r#"["greet", "from"]"#), "").unwrap();
        let none = HashMap::new();
        assert_eq!(offered(&d, &cards_at(&d, "PRE-A1", &[1, 0]), &none, "PRE-A1"), None, "one turn never answered");
        let o = offered(&d, &cards_at(&d, "PRE-A1", &[1, 2]), &none, "PRE-A1").expect("open");
        assert!(o.guided, "a turn not reinforced yet: the answers are shown");
        assert_eq!(o.turns.len(), 2);
    }

    #[test]
    fn a_memory_dialogue_opens_when_every_turn_is_reinforced() {
        let d = deck(&dialogue("opening", "entrevista", r#"["greet", "from"]"#), "").unwrap();
        let o = offered(&d, &cards_at(&d, "PRE-A1", &[3, 4]), &HashMap::new(), "PRE-A1").expect("open");
        assert!(!o.guided, "every turn reinforced: from memory");
    }

    #[test]
    fn a_dialogue_waits_until_its_card_is_due_and_skips_turns_outside_the_topics() {
        let d = deck(&dialogue("opening", "entrevista", r#"["greet", "from"]"#), "").unwrap();
        let cards = cards_at(&d, "PRE-A1", &[3, 3]);
        let played = HashMap::from([(
            key("opening", "PRE-A1"),
            Card { box_index: 2, last_day: Some(today()), ..Card::default() },
        )]);
        assert_eq!(offered(&d, &cards, &played, "PRE-A1"), None, "box 2 comes back tomorrow");
        let only_first: Vec<usize> = d.dialogues[0].indices(&d.phrases, "PRE-A1").unwrap()[..1].to_vec();
        let o = offer(&d.dialogues, &d.phrases, &only_first, &cards, &HashMap::new(), "PRE-A1", today());
        assert_eq!(o, None, "a turn the learner's topics leave out");
    }

    #[test]
    fn progress_tells_locked_guided_memory_and_conquered_dialogues_apart() {
        let d = deck(&dialogue("opening", "entrevista", r#"["greet", "from"]"#), "").unwrap();
        let all: Vec<usize> = (0..d.phrases.len()).collect();
        let at = |boxes: &[u8], played: u8| {
            let played = HashMap::from([(key("opening", "PRE-A1"), Card { box_index: played, ..Card::default() })]);
            standings(&d.dialogues, &d.phrases, &all, &cards_at(&d, "PRE-A1", boxes), &played, "PRE-A1")
        };
        assert_eq!(at(&[0, 1], 0), vec![Standing::Locked]);
        assert_eq!(at(&[1, 4], 0), vec![Standing::Guided]);
        assert_eq!(at(&[3, 4], 2), vec![Standing::Memory]);
        assert_eq!(at(&[3, 4], CONQUERED), vec![Standing::Conquered]);
    }

    #[test]
    fn a_played_dialogue_is_written_as_clean_pass_or_miss() {
        assert_eq!(outcome(false, false), (true, 1));
        assert_eq!(outcome(true, false), (true, 2));
        assert_eq!(outcome(true, true), (false, 1));
        assert_eq!(outcome(false, true), (false, 1));
    }

    #[test]
    fn the_standup_asks_task_blockers_and_deploy_at_both_levels() {
        let deck = Deck::builtin("en").unwrap();
        let standup = deck.dialogues.iter().find(|d| d.id == "standup").expect("the stand-up dialogue");
        let asks = |level| -> Vec<String> {
            standup.at(&deck.phrases, level).unwrap().iter().map(|p| p.ask.clone().unwrap()).collect()
        };
        assert_eq!(asks(PRE_A1), ["What are you doing today?", "Any blockers?", "Is it live yet?"]);
        assert_eq!(asks("A1"), ["What are you working on today?", "Do you have any blockers?", "Is it deployed yet?"]);
    }

    #[test]
    fn the_builtin_english_dialogues_ask_what_the_decks_teach() {
        let en = Deck::builtin("en").unwrap();
        let asks = |id: &str, level| -> Vec<String> {
            let d = en.dialogues.iter().find(|d| d.id == id).unwrap_or_else(|| panic!("no dialogue {id}"));
            d.at(&en.phrases, level).unwrap().iter().map(|p| p.ask.clone().unwrap()).collect()
        };
        assert_eq!(
            asks("interview-opening", "PRE-A1"),
            [
                "How are you today?",
                "Where are you from?",
                "What do you do?",
                "Basic, intermediate or advanced?",
                "Is everything clear?"
            ]
        );
        assert_eq!(asks("interview-opening", "A1").len(), 5);
        assert_eq!(
            asks("tech-check", "PRE-A1"),
            ["Can you hear me?", "Can you see my screen?", "AWS, Azure or Google Cloud?"]
        );
        assert_eq!(
            asks("tech-check", "A1"),
            ["Ready to get started?", "Can you share your screen, please?", "Which cloud do you use?"]
        );
    }
}
