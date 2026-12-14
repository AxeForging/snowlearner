//! Words, and short expressions (#533), out of what the app heard playing on
//! the computer (#462). Pure.
//! What is left out: the phrases a recognizer makes up over music and
//! silence, numbers, and lone letters. Words the learner already knows from
//! the lessons are left out when the list is read ([`known_words`]), not
//! here: what is known changes with practice.

use super::deck::Phrase;
use super::glossary::Glossary;
use super::path::{is_known, stats_of};
use super::picker::PhraseStats;
use crate::speech::matcher::{is_hallucination, normalize};
use std::collections::{HashMap, HashSet};

/// The words of `transcript`, lowercase and in order, repeated as often as
/// they were said. A contraction stays one word ("don't").
pub fn words(transcript: &str) -> Vec<String> {
    sentences(transcript).flat_map(split).collect()
}

/// The short expressions of `transcript` that `glossary` has a meaning for, as
/// it lists them and as often as they were said: "gave up" is "give up". The
/// longest one wins ("take care of", not "take care"), and none goes over a
/// comma or the end of a sentence.
pub fn expressions(transcript: &str, glossary: &Glossary) -> Vec<String> {
    sentences(transcript).flat_map(|s| expressions_in(s, glossary)).collect()
}

/// The longest expression looked for, in words.
const EXPRESSION_WORDS: usize = 3;

fn expressions_in(sentence: &str, glossary: &Glossary) -> Vec<String> {
    let mut out = Vec::new();
    let sentence = sentence.replace(['’', '‘'], "'").replace(" - ", ",").to_lowercase();
    for clause in sentence.split(|c: char| ",;:()[]\"“”–—…".contains(c)) {
        // Lone letters and numbers stay here: "take a look" needs its "a".
        let words: Vec<&str> = clause
            .split(|c: char| c.is_whitespace() || "-/".contains(c))
            .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
            .filter(|w| !w.is_empty())
            .collect();
        let mut at = 0;
        while at < words.len() {
            let longest = (2..=EXPRESSION_WORDS.min(words.len() - at)).rev();
            let found = longest.into_iter().find_map(|n| Some((glossary.expression(&words[at..at + n])?, n)));
            at += found.as_ref().map_or(1, |(_, n)| *n);
            out.extend(found.map(|(expression, _)| expression));
        }
    }
    out
}

/// The sentences of `transcript`, without what a recognizer makes up.
fn sentences(transcript: &str) -> impl Iterator<Item = &str> {
    let mut last = "";
    transcript.split_inclusive(['.', '!', '?']).map(str::trim).filter(move |sentence| {
        // Over music a recognizer may write the same sentence on and on.
        if *sentence == last || is_hallucination(sentence) {
            return false;
        }
        last = sentence;
        true
    })
}

/// The words of one sentence; a hyphen or a slash joins two of them.
fn split(sentence: &str) -> impl Iterator<Item = String> {
    sentence.split(|c: char| c.is_whitespace() || "-–—/…".contains(c)).filter_map(word)
}

/// `raw` as a word to keep, without the punctuation around it.
fn word(raw: &str) -> Option<String> {
    let w = raw.replace(['’', '‘'], "'").to_lowercase();
    let w = w.trim_matches(|c: char| !c.is_alphanumeric());
    // Lone letters ("a", "I", a spelled name) teach nothing; "3pm" is a number.
    (w.chars().count() > 1 && w.chars().all(|c| c.is_alphabetic() || c == '\'')).then(|| w.to_string())
}

/// The words and expressions of every phrase the learner knows, as [`knows`]
/// compares them.
pub fn known_words(phrases: &[Phrase], stats: &HashMap<String, PhraseStats>, glossary: &Glossary) -> HashSet<String> {
    let known = phrases.iter().filter(|p| is_known(stats_of(stats, p)));
    known.flat_map(|p| split(&p.say).chain(expressions(&p.say, glossary))).collect()
}

/// Whether `word` is among the `known` ones. A contraction is known by its
/// halves too ("don't" with "do" and "not"), but only one written as such:
/// "were" is a word of its own, not "we are". An expression is never known by
/// its words: "give" and "up" do not tell what "give up" is.
pub fn knows(known: &HashSet<String>, word: &str) -> bool {
    let halves = || normalize(word).into_iter().filter(|w| w.chars().count() > 1);
    let contraction = word.contains('\'') && !word.contains(' ');
    known.contains(word) || (contraction && halves().count() > 0 && halves().all(|w| known.contains(&w)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::Native;
    use crate::learn::deck::Deck;
    use crate::learn::picker::RECALL_AFTER;

    fn heard(transcript: &str) -> Vec<String> {
        expressions(transcript, &Glossary::new(&[], "en", Native::PtBr))
    }

    #[test]
    fn an_expression_is_found_whatever_the_form_of_its_verb() {
        for said in ["They give up.", "She gives up!", "He gave up", "never giving up", "I've given up, sorry"] {
            assert_eq!(heard(said), ["give up"], "{said}");
        }
        assert_eq!(heard("We are going home"), ["go home"]);
    }

    #[test]
    fn the_plural_of_an_expression_counts_for_it() {
        assert_eq!(heard("Two ice creams and three credit cards."), ["ice cream", "credit card"]);
        assert_eq!(heard("The points of view."), ["point of view"]);
        assert!(!heard("In times like these").contains(&"in time".to_string()), "\"in times\" is not \"in time\"");
    }

    #[test]
    fn the_longest_expression_wins_and_each_one_said_counts() {
        assert_eq!(heard("Take care of it. I take a look."), ["take care of", "take a look"]);
        assert_eq!(heard("Give up, give up now"), ["give up", "give up"]);
    }

    #[test]
    fn words_apart_never_make_an_expression() {
        assert!(heard("What did they give? Up there it snows.").is_empty(), "two sentences");
        assert!(heard("They give, up there, some water").is_empty(), "two clauses");
        assert!(heard("Things they give — up there").is_empty() && heard("Things they give - up there").is_empty());
        assert!(heard("They give 3 up").is_empty(), "a number between them");
    }

    #[test]
    fn what_is_not_an_expression_or_was_made_up_is_left_out() {
        assert!(heard("The bridge over the river is old.").is_empty());
        assert!(heard("Thank you for watching.").is_empty(), "the recognizer made it up");
        assert_eq!(heard("They gave up. They gave up. They gave up."), ["give up"], "a loop counts once");
        assert!(heard("").is_empty());
    }

    #[test]
    fn an_expression_is_known_from_a_phrase_with_it_and_not_from_its_words() {
        let phrase = |say: &str| {
            format!(
                "[[phrase]]\nsay = \"{say}\"\nmeaning = \"m\"\nsituation = \"s\"\ntopic = \"trabalho\"\nlevel = \"A1\"\n"
            )
        };
        let source = ["They give it.", "Stand up.", "I have to go home."].map(phrase).concat();
        let deck = Deck::parse(&format!("language = \"en\"\nnative = \"pt-BR\"\ntitle = \"t\"\n{source}")).unwrap();
        let right = PhraseStats { successes_total: RECALL_AFTER, ..Default::default() };
        let stats = deck.phrases.iter().map(|p| (p.say.clone(), right)).collect();
        let known = known_words(&deck.phrases, &stats, &Glossary::new(&[], "en", Native::PtBr));
        assert!(knows(&known, "give") && knows(&known, "up"));
        assert!(!knows(&known, "give up"));
        assert!(knows(&known, "stand up") && knows(&known, "go home"));
    }

    #[test]
    fn a_transcript_becomes_lowercase_words_without_punctuation() {
        assert_eq!(
            words("Good evening. The bridge, over the \u{201c}river\u{201d}!"),
            ["good", "evening", "the", "bridge", "over", "the", "river"]
        );
        assert_eq!(words("It’s a well-known ship - don't go…"), ["it's", "well", "known", "ship", "don't", "go"]);
        assert_eq!(words("Ele não está aqui."), ["ele", "não", "está", "aqui"], "accents stay");
    }

    #[test]
    fn numbers_and_lone_letters_are_not_words() {
        assert_eq!(words("I paid 300 dollars at 3pm for a 2.5 b."), ["paid", "dollars", "at", "for"]);
        assert!(words("  ...  ").is_empty());
    }

    #[test]
    fn what_a_recognizer_makes_up_is_dropped_and_the_rest_kept() {
        assert!(words("Thank you for watching.").is_empty());
        assert!(words("You").is_empty());
        assert_eq!(words("The ice melts. Thank you for watching!"), ["the", "ice", "melts"]);
        assert_eq!(
            words("Let's go home. Let's go home. Let's go home."),
            ["let's", "go", "home"],
            "a loop counts once"
        );
    }

    #[test]
    fn a_word_is_known_once_a_phrase_with_it_is_and_not_before() {
        let deck = Deck::parse(
            r#"
language = "en"
native = "pt-BR"
title = "t"
[[phrase]]
say = "We do not need a bridge."
meaning = "m"
situation = "s"
topic = "trabalho"
level = "A1"
[[phrase]]
say = "They are here."
meaning = "m"
situation = "s"
topic = "trabalho"
level = "A1"
"#,
        )
        .unwrap();
        let glossary = Glossary::default();
        let right = |n| PhraseStats { successes_total: n, ..Default::default() };
        let mut stats = HashMap::from([("We do not need a bridge.".to_string(), right(1))]);
        assert!(known_words(&deck.phrases, &stats, &glossary).is_empty(), "said right once is still learning");
        stats.insert("We do not need a bridge.".into(), right(RECALL_AFTER));
        let known = known_words(&deck.phrases, &stats, &glossary);
        assert!(knows(&known, "bridge") && knows(&known, "don't"));
        assert!(!knows(&known, "they"));
        stats.insert("They are here.".into(), right(RECALL_AFTER));
        let known = known_words(&deck.phrases, &stats, &glossary);
        assert!(knows(&known, "they're"));
        assert!(!knows(&known, "were"), "not \"we are\" without its apostrophe");
    }
}
