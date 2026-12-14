//! Words, and short expressions (#533), out of what the app heard playing on
//! the computer (#462). Pure.
//! What is left out: the phrases a recognizer makes up over music and
//! silence, numbers, and lone letters. Words the learner already knows from
//! the lessons are left out when the list is read ([`known_words`]), not
//! here: what is known changes with practice.

use super::deck::Phrase;
use super::glossary::{Glossary, SMALL_WORDS};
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

/// Most words between a verb and its particle: a small word and two more ("the old light").
const MAX_OBJECT_WORDS: usize = 3;

#[rustfmt::skip]
const PRONOUNS: &[&str] = &[
    "it", "them", "him", "her", "me", "you", "us", "this", "that", "these", "those",
    "everything", "something", "anything",
];

#[rustfmt::skip]
const DETERMINERS: &[&str] = &[
    "the", "a", "an", "my", "your", "his", "her", "our", "their", "its", "this", "that", "these", "those",
    "some", "any",
];

/// The particles an expression taken apart ends with.
const PARTICLES: &[&str] = &[
    "up", "down", "on", "off", "out", "in", "back", "away", "over", "apart", "around", "aside", "behind", "through",
    "together",
];

/// What may follow the particle of an expression taken apart: the end of the clause, or a word that
/// starts another one. "Turn the light on the table" is not "turn on".
const AFTER_PARTICLE: &[&str] = &["and", "but", "or", "then", "again", "now", "so", "too"];

/// Words that are no name of a thing, so no part of an object.
const NOT_A_NOUN: &[&str] = &[
    "step",
    "guard",
    "hair",
    "way",
    "time",
    "foot",
    "head",
    "week",
    "weekend",
    "month",
    "year",
    "morning",
    "afternoon",
    "evening",
    "night",
    "summer",
    "shift",
    "there",
    "here",
    "never",
    "also",
    "very",
    "still",
    "only",
    "ever",
    "always",
    "already",
    "really",
];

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
        let mut found = Vec::new();
        let mut taken = vec![false; words.len()];
        let mut at = 0;
        while at < words.len() {
            let longest = (2..=EXPRESSION_WORDS.min(words.len() - at)).rev();
            let one = longest.into_iter().find_map(|n| Some((glossary.expression(&words[at..at + n])?, n)));
            // "Screw it up" is "screw up", not "screw it" (#572): a verb and its object, when a separable
            // expression runs past them. Longer ones stay: "take a look back" is not "take back".
            let one = one
                .filter(|(_, n)| *n > 2 || apart_at(&words, &taken, at, glossary).is_none_or(|(end, _)| end < at + n));
            let n = one.as_ref().map_or(1, |(_, n)| *n);
            if let Some((expression, n)) = one {
                taken[at..at + n].fill(true);
                found.push((at, expression));
            }
            at += n;
        }
        found.extend(taken_apart(&words, &mut taken, glossary));
        found.sort_by_key(|(at, _)| *at);
        out.extend(found.into_iter().map(|(_, expression)| expression));
    }
    out
}

/// The separable expressions of `words` said with an object in the middle (#544). A word already
/// in an expression, or in another taken apart, is never used again.
fn taken_apart(words: &[&str], taken: &mut [bool], glossary: &Glossary) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for at in 0..words.len() {
        if let Some((particle, expression)) = apart_at(words, taken, at, glossary) {
            taken[at..=particle].fill(true);
            found.push((at, expression));
        }
    }
    found
}

/// The separable expression that starts at `at`, with the index of its particle.
fn apart_at(words: &[&str], taken: &[bool], at: usize, glossary: &Glossary) -> Option<(usize, String)> {
    // "the turn it on" is no verb.
    if taken[at] || at > 0 && DETERMINERS.contains(&words[at - 1]) {
        return None;
    }
    for particle in (at + 2)..=(at + 1 + MAX_OBJECT_WORDS).min(words.len().saturating_sub(1)) {
        let free = !taken[at..=particle].iter().any(|t| *t);
        let ends = match words.get(particle + 1) {
            None => true,
            // "up and down" is one look, not "look up".
            Some(&"and") => words.get(particle + 2).is_none_or(|w| !PARTICLES.contains(w)),
            Some(next) => AFTER_PARTICLE.contains(next),
        };
        if free && ends && is_object(&words[at + 1..particle]) {
            if let Some(expression) = glossary.separated(words[at], words[particle]) {
                return Some((particle, expression));
            }
        }
    }
    None
}

/// Whether `words` are a short object: "it", "the light", "my old bag".
fn is_object(words: &[&str]) -> bool {
    let noun = |w: &&str| {
        let name = w.chars().count() > 1 && w.chars().all(char::is_alphabetic);
        name && ![SMALL_WORDS, PRONOUNS, DETERMINERS, AFTER_PARTICLE, NOT_A_NOUN].iter().any(|list| list.contains(w))
    };
    match words {
        [one] => PRONOUNS.contains(one),
        [determiner, rest @ ..] => DETERMINERS.contains(determiner) && !rest.is_empty() && rest.iter().all(noun),
        [] => false,
    }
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
    fn an_expression_said_with_its_object_in_the_middle_counts_for_it() {
        assert_eq!(heard("She gave it up."), ["give up"]);
        assert_eq!(heard("Turn the light on."), ["turn on"]);
        for said in ["Pick it up.", "Pick the book up!", "She picked up her bag", "Pick my red bag up."] {
            assert_eq!(heard(said), ["pick up"], "{said}");
        }
        assert_eq!(heard("He is turning them off and putting it away."), ["turn off", "put away"]);
        assert_eq!(heard("I gave it up and she gave up."), ["give up", "give up"], "apart or not, the same row");
    }

    #[test]
    fn work_show_and_screw_count_when_an_object_is_in_the_middle() {
        assert_eq!(heard("Work it out."), ["work out"]);
        assert_eq!(heard("She showed it off."), ["show off"]);
        assert_eq!(heard("I screwed it up."), ["screw up"]);
    }

    #[test]
    fn a_one_piece_expression_is_kept_unless_a_separable_one_runs_past_it() {
        assert_eq!(heard("I screwed it up."), ["screw up"], "not \"screw it\"");
        assert_eq!(heard("Screw it, let's go."), ["screw it"]);
        assert_eq!(heard("Screw it."), ["screw it"]);
        assert_eq!(heard("Screw it up there."), ["screw it"], "\"up there\" is no particle here");
        assert_eq!(heard("Take care of it."), ["take care of"]);
        assert_eq!(heard("Take a look back."), ["take a look"], "not \"take back\"");
        assert_eq!(heard("My look gave me away."), ["give away"]);
    }

    #[test]
    fn a_verb_and_a_particle_that_do_not_belong_together_are_not_joined() {
        assert!(heard("They give it to the man up there.").is_empty());
        assert!(heard("I put the book on the table.").is_empty(), "\"on\" is a preposition here");
        assert!(heard("She took the kids out to dinner.").is_empty());
        assert!(heard("He gave the money to the people up there.").is_empty());
        assert!(heard("Turn the old light by the door on.").is_empty(), "too long to be an object");
        assert!(heard("Turn the key in the lock.").is_empty());
        assert!(!heard("Let me take a step back and think.").contains(&"take back".to_string()), "an idiom");
        for idiom in ["I let my guard down.", "Let your hair down!", "He took the easy way out."] {
            assert!(heard(idiom).is_empty(), "{idiom}");
        }
        assert!(heard("She looked me up and down.").is_empty(), "\"up and down\" is one look");
        for said in ["I'll take a time-out.", "I thought I would take some time out and speak to it."] {
            assert!(!heard(said).contains(&"take out".to_string()), "{said}");
        }
        assert!(heard("And she put her head back and she said it.").is_empty(), "a posture, not \"put back\"");
        assert!(heard("Putting your head down and working.").is_empty());
        assert!(heard("I'm taking the week off.").is_empty(), "time off is no \"take off\"");
        assert!(heard("It is time to put your foot down.").is_empty(), "an idiom");
        assert!(heard("They helped me find the light out.").is_empty(), "\"find out\" is said in one piece");
    }

    #[test]
    fn the_expressions_added_in_563_are_found_with_it_in_the_middle() {
        for expression in [
            "try out",
            "slow down",
            "speed up",
            "warm up",
            "cool down",
            "plug in",
            "wrap up",
            "narrow down",
            "think over",
            "think through",
            "put together",
            "tell apart",
            "ask out",
            "lay off",
            "beat up",
            "lock up",
            "knock out",
            "knock over",
            "carry out",
            "rule out",
            "cover up",
            "track down",
            "turn around",
            "turn over",
            "mix up",
            "blow out",
            "pull off",
            "set aside",
            "shake off",
            "run over",
            "hold back",
            "creep out",
            "stress out",
            "tire out",
            "leave behind",
            "put through",
            "roll out",
        ] {
            let (verb, particle) = expression.split_once(' ').unwrap();
            let said = format!("Please {verb} it {particle}.");
            assert_eq!(heard(&said), [expression], "{said}");
        }
        assert_eq!(heard("Slow it down."), ["slow down"]);
        assert_eq!(heard("I tried this out."), ["try out"]);
        assert_eq!(heard("We should think the plan through."), ["think through"]);
        assert_eq!(heard("Put the team together."), ["put together"]);
        assert!(heard("Turn the car around his house.").is_empty(), "\"around\" is a preposition here");
        assert!(heard("He put the book behind the door.").is_empty());
        assert!(heard("He ran through the door.").is_empty());
    }

    #[test]
    fn an_expression_that_cannot_be_taken_apart_is_never_found_apart() {
        assert_eq!(heard("She looked after the kids."), ["look after"], "in one piece it is found");
        assert!(heard("She looked the kids after.").is_empty());
        assert!(heard("Look it after.").is_empty());
        assert!(heard("He got the kids by.").is_empty());
    }

    #[test]
    fn nothing_is_joined_over_punctuation_when_taken_apart() {
        for said in ["Give it, up", "Turn the light. On", "Turn the light, on", "Turn (the light) on", "Give it - up"] {
            assert!(heard(said).is_empty(), "{said}");
        }
    }

    #[test]
    fn a_particle_already_in_another_expression_is_not_used_again() {
        assert_eq!(heard("Give it up front."), ["up front"]);
        assert_eq!(
            heard("Pick it up on time."),
            ["on time"],
            "\"up\" goes on to a word of its own: not worth the risk"
        );
        assert_eq!(heard("Turn it on and turn the radio off."), ["turn on", "turn off"]);
    }

    #[test]
    fn what_a_real_transcript_says_with_the_object_in_the_middle() {
        for (said, found) in [
            ("You should give that up.", "give up"),
            ("You can look it up.", "look up"),
            ("Please turn the TV off.", "turn off"),
            ("We must figure it out.", "figure out"),
            ("Why did you put it off?", "put off"),
            ("Tom took his clothes off.", "take off"),
            ("Since it's cold outside, you'd better put your overcoat on.", "put on"),
            ("What time did Tom and Mary say they'd pick us up?", "pick up"),
            ("I want you to check it out.", "check out"),
        ] {
            assert_eq!(heard(said), [found], "{said}");
        }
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
