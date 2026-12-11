//! Dialogues (#445): a short scripted exchange in one situation, the way a
//! job interview opens or a daily stand-up goes. Each turn is an existing
//! question family (#220) played at the dialogue's level, so a dialogue only
//! ever asks phrases the path already teaches. Pure: decks in, phrases out.

use super::deck::{PRE_A1, Phrase};
use anyhow::{Result, bail};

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
        self.turns.iter().map(|f| rung(phrases, f, level)).collect()
    }
}

/// The question of `family` at `level`.
fn rung<'a>(phrases: &'a [Phrase], family: &str, level: &str) -> Option<&'a Phrase> {
    phrases.iter().find(|p| p.ask.is_some() && p.family.as_deref() == Some(family) && p.level.as_deref() == Some(level))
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
                let Some(p) = rung(phrases, family, level) else {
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
