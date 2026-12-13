//! Words out of what the app heard playing on the computer (#462). Pure.
//! What is left out: the phrases a recognizer makes up over music and
//! silence, numbers, and lone letters. Words the learner already knows from
//! the lessons are left out when the list is read ([`known_words`]), not
//! here: what is known changes with practice.

use super::deck::Phrase;
use super::path::{is_known, stats_of};
use super::picker::PhraseStats;
use crate::speech::matcher::{is_hallucination, normalize};
use std::collections::{HashMap, HashSet};

/// The words of `transcript`, lowercase and in order, repeated as often as
/// they were said. A contraction stays one word ("don't").
pub fn words(transcript: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut last = "";
    for sentence in transcript.split_inclusive(['.', '!', '?']).map(str::trim) {
        // Over music a recognizer may write the same sentence on and on.
        if sentence == last || is_hallucination(sentence) {
            continue;
        }
        last = sentence;
        out.extend(split(sentence));
    }
    out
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

/// The words of every phrase the learner knows, as [`knows`] compares them.
pub fn known_words(phrases: &[Phrase], stats: &HashMap<String, PhraseStats>) -> HashSet<String> {
    let known = phrases.iter().filter(|p| is_known(stats_of(stats, p)));
    known.flat_map(|p| split(&p.say)).collect()
}

/// Whether `word` is among the `known` ones. A contraction is known by its
/// halves too ("don't" with "do" and "not"), but only one written as such:
/// "were" is a word of its own, not "we are".
pub fn knows(known: &HashSet<String>, word: &str) -> bool {
    let halves = || normalize(word).into_iter().filter(|w| w.chars().count() > 1);
    known.contains(word) || (word.contains('\'') && halves().count() > 0 && halves().all(|w| known.contains(&w)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learn::deck::Deck;
    use crate::learn::picker::RECALL_AFTER;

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
        let right = |n| PhraseStats { successes_total: n, ..Default::default() };
        let mut stats = HashMap::from([("We do not need a bridge.".to_string(), right(1))]);
        assert!(known_words(&deck.phrases, &stats).is_empty(), "said right once is still learning");
        stats.insert("We do not need a bridge.".into(), right(RECALL_AFTER));
        let known = known_words(&deck.phrases, &stats);
        assert!(knows(&known, "bridge") && knows(&known, "don't"));
        assert!(!knows(&known, "they"));
        stats.insert("They are here.".into(), right(RECALL_AFTER));
        let known = known_words(&deck.phrases, &stats);
        assert!(knows(&known, "they're"));
        assert!(!knows(&known, "were"), "not \"we are\" without its apostrophe");
    }
}
