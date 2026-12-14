//! What a heard word means in the learner's language, with no network (#463).
//! Looked up in the order a learner should trust it: the hand-curated
//! corrections, the deck's own meanings, which fit one situation ("Right." is
//! "Direita" there, #532), then the word list.
//! An inflected form ("gardens", "went") falls back to its base. A word found
//! nowhere has no meaning: nothing is ever guessed. Pure.

use super::deck::Phrase;
use crate::lang::Native;
use std::collections::{HashMap, HashSet};

/// Word lists by deck language and the learner's own. A pair without one only
/// has its deck's meanings.
const LISTS: &[(&str, Native, Lists)] = &[(
    "en",
    Native::PtBr,
    Lists {
        curated: include_str!("../../decks/glossary/en.pt-BR.curated.tsv"),
        listed: include_str!("../../decks/glossary/en.pt-BR.tsv"),
        forms: include_str!("../../decks/glossary/en.forms.tsv"),
        separable: include_str!("../../decks/glossary/en.separable.tsv"),
        capitals: include_str!("../../decks/glossary/en.capitals.tsv"),
    },
)];

/// An expression with one of these is fixed: its last word takes no plural.
#[rustfmt::skip]
pub(super) const SMALL_WORDS: &[&str] = &[
    "a", "an", "the", "this", "that", "these", "those", "my", "your", "his", "her", "its", "our", "their",
    "in", "on", "at", "of", "by", "for", "from", "to", "with", "up", "out", "off", "over", "as", "and", "or",
    "i", "you", "he", "she", "it", "we", "they", "be", "is", "are", "was", "not", "no", "all", "so", "just",
    "if", "what", "how", "who", "like", "last", "next",
];

struct Lists {
    /// `word <tab> meaning`, by hand; an empty meaning hides the listed one.
    curated: &'static str,
    /// `word <tab> meaning [<tab> meaning as a verb, when it is another]`, from
    /// `scripts/build-glossary.py`.
    listed: &'static str,
    /// `base <tab> its irregular forms`, by hand.
    forms: &'static str,
    /// One expression a line, by hand: the ones that take an object in the middle.
    separable: &'static str,
    /// One word or expression a line, as it is written, by hand: the ones that take a capital (#551).
    capitals: &'static str,
}

/// A meaning, and the base word it belongs to when that is another one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meaning {
    pub text: String,
    pub base: Option<String>,
}

/// As the learner reads it: "jardim (garden)" for "gardens".
impl std::fmt::Display for Meaning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.base {
            Some(base) => write!(f, "{} ({base})", self.text),
            None => f.write_str(&self.text),
        }
    }
}

#[derive(Default)]
pub struct Glossary {
    deck: HashMap<String, String>,
    /// What the deck's questions mean: only for a word no list has.
    asked: HashMap<String, String>,
    curated: HashMap<&'static str, &'static str>,
    listed: HashMap<&'static str, &'static str>,
    /// What a listed word means as a verb, when that is something else.
    verbs: HashMap<&'static str, &'static str>,
    /// Irregular form → base.
    irregular: HashMap<&'static str, &'static str>,
    /// The expressions that can be said with a short object in the middle (#544).
    separable: HashSet<&'static str>,
    /// Lowercase → as written: "monday" is "Monday" (#551).
    capitals: HashMap<String, &'static str>,
}

impl Glossary {
    /// The meanings for a learner of `language` whose own is `native`.
    pub fn new(phrases: &[Phrase], language: &str, native: Native) -> Glossary {
        let (deck, asked) = deck_meanings(phrases);
        let mut glossary = Glossary { deck, asked, ..Default::default() };
        if let Some((_, _, lists)) = LISTS.iter().find(|(l, n, _)| *l == language && *n == native) {
            glossary.curated = rows(lists.curated).collect();
            for (word, right) in rows(lists.listed) {
                let (meaning, verb) = right.split_once('\t').map_or((right, None), |(m, v)| (m, Some(v)));
                glossary.listed.insert(word, meaning);
                glossary.verbs.extend(verb.map(|v| (word, v)));
            }
            glossary.irregular =
                rows(lists.forms).flat_map(|(base, forms)| forms.split(' ').map(move |form| (form, base))).collect();
            glossary.separable = lists.separable.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).collect();
            let written = lists.capitals.lines().filter(|l| !l.starts_with('#') && !l.is_empty());
            glossary.capitals = written.map(|w| (w.to_lowercase(), w)).collect();
        }
        glossary
    }

    /// Whether there is a word list for this pair, whose sources must be credited.
    pub fn has_list(&self) -> bool {
        !self.listed.is_empty()
    }

    /// How `word` is written when that takes a capital: "Monday" for "monday". None for the
    /// ones written in lowercase, which are most of them (#551).
    pub fn written(&self, word: &str) -> Option<&'static str> {
        self.capitals.get(word.trim().to_lowercase().as_str()).copied()
    }

    /// What `word` (or a short set expression, "give up") means, or None.
    pub fn look_up(&self, word: &str) -> Option<Meaning> {
        let word = word.trim().to_lowercase();
        if let Some(text) = self.curated.get(word.as_str()) {
            return (!text.is_empty()).then(|| Meaning { text: text.to_string(), base: None });
        }
        if let Some(text) = self.deck.get(&key(&word)) {
            return Some(Meaning { text: text.clone(), base: None });
        }
        // "found" is "find" before it is the verb "to found".
        if let Some(meaning) = self.irregular.get(word.as_str()).and_then(|base| self.of_base(base, false)) {
            return Some(meaning);
        }
        if let Some(text) = self.listed.get(word.as_str()) {
            return Some(Meaning { text: text.to_string(), base: None });
        }
        let asked = || self.asked.get(&key(&word)).map(|text| Meaning { text: text.clone(), base: None });
        let verb = word.ends_with("ed") || word.ends_with("ing");
        let long = |base: &&String| base.chars().count() > 2;
        bases(&word).iter().filter(long).find_map(|base| self.of_base(base, verb)).or_else(asked)
    }

    /// The expression of the lists that `words` say, as listed: "give up" for
    /// "gave up", "credit card" for "credit cards". The deck is left out: its
    /// short phrases are whole sentences.
    pub fn expression(&self, words: &[&str]) -> Option<String> {
        let (first, last) = (words.first()?, words.last()?);
        let listed = |e: &String| match self.curated.get(e.as_str()) {
            Some(text) => !text.is_empty(),
            None => self.listed.contains_key(e.as_str()),
        };
        let exact = Some(words.join(" ")).filter(listed);
        let of_first = || {
            let rest = words[1..].join(" ");
            let irregular = self.irregular.get(first).map(|base| base.to_string());
            // A verb takes the form ("gave up"), or a noun: "points of view".
            // "That's" is not the plural of "that".
            let regular = if first.contains('\'') { Vec::new() } else { bases(first) };
            irregular.into_iter().chain(regular).map(|base| format!("{base} {rest}")).find(listed)
        };
        let of_last = || {
            // Only a plural, and only of a name of things: "in times" is not "in time".
            let plural = last.ends_with('s') && !words.iter().any(|w| SMALL_WORDS.contains(w));
            let rest = words[..words.len() - 1].join(" ");
            bases(last).into_iter().filter(|_| plural).map(|base| format!("{rest} {base}")).find(listed)
        };
        exact.or_else(of_first).or_else(of_last)
    }

    /// The expression that `verb` and `particle` make when a short object stands between them, as
    /// listed: "give up" for "gave" and "up". Only the ones in the separable list: "look after" is
    /// never said "look the kids after".
    pub fn separated(&self, verb: &str, particle: &str) -> Option<String> {
        self.expression(&[verb, particle]).filter(|e| self.separable.contains(e.as_str()))
    }

    /// The meaning a form takes from `base`, as a `verb` when the form is one:
    /// "tested" is "testar" and "tests" is "teste". The lists come before the
    /// deck here, whose phrases say "Pare!" where "stopped" needs "parar".
    fn of_base(&self, base: &str, verb: bool) -> Option<Meaning> {
        let listed = || self.verbs.get(base).filter(|_| verb).or_else(|| self.listed.get(base)).copied();
        let text = match self.curated.get(base) {
            Some(text) => Some(*text).filter(|t| !t.is_empty())?,
            None => listed().or_else(|| self.deck.get(&key(base)).map(String::as_str))?,
        };
        Some(Meaning { text: text.to_string(), base: Some(base.to_string()) })
    }
}

/// The meaning of each phrase by what it says, as [`key`] compares it. The
/// questions come apart: "Sorry?" is "Como? Pode repetir?", which is what one
/// asks with the word and not what the word means.
fn deck_meanings(phrases: &[Phrase]) -> (HashMap<String, String>, HashMap<String, String>) {
    let (mut said, mut asked) = (HashMap::new(), HashMap::new());
    for p in phrases {
        let into = if p.say.trim_end().ends_with('?') { &mut asked } else { &mut said };
        into.entry(key(&p.say)).or_insert_with(|| p.meaning.trim_end_matches(['.', '!', '?']).to_string());
    }
    (said, asked)
}

/// `text` without case or the punctuation around its words, so "Hello." is
/// found by "hello". Apostrophes stay: "we're" is not "were".
fn key(text: &str) -> String {
    let text = text.to_lowercase().replace(['’', '‘'], "'");
    let words = text.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()));
    words.filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// The `left <tab> right` rows of a list, comments left out.
fn rows(src: &'static str) -> impl Iterator<Item = (&'static str, &'static str)> {
    src.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('\t'))
}

/// What `word` may be the plural, the possessive or the regular verb form of,
/// likeliest first: "hoped" is "hope" before "hop". `scripts/build-glossary.py`
/// has the same rules.
fn bases(word: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Some(owner) = word.strip_suffix("'s") {
        out.push(owner.into());
    } else if let Some(stem) = word.strip_suffix('s').filter(|stem| !stem.ends_with('s')) {
        out.push(stem.into());
        out.extend(word.strip_suffix("es").map(str::to_string));
        out.extend(word.strip_suffix("ies").map(|stem| format!("{stem}y")));
    }
    out.extend(word.strip_suffix("ied").map(|stem| format!("{stem}y")));
    if let Some(stem) = word.strip_suffix("ed").or_else(|| word.strip_suffix("ing")) {
        out.push(format!("{stem}e"));
        out.push(stem.into());
        let mut tail = stem.chars().rev();
        if let (Some(last), Some(before)) = (tail.next(), tail.next())
            && last == before
        {
            out.push(stem[..stem.len() - last.len_utf8()].into());
        }
    }
    out.retain(|base| base.chars().count() > 1);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learn::deck::Deck;

    fn english() -> Glossary {
        let deck = Deck::builtin_for("en", Native::PtBr).unwrap();
        Glossary::new(&deck.phrases, "en", Native::PtBr)
    }

    /// The meaning alone, "" when there is none.
    fn text(glossary: &Glossary, word: &str) -> String {
        glossary.look_up(word).map(|m| m.text).unwrap_or_default()
    }

    fn based(glossary: &Glossary, word: &str) -> (String, String) {
        let m = glossary.look_up(word).unwrap_or_else(|| panic!("{word:?} has no meaning"));
        (m.text, m.base.unwrap_or_default())
    }

    #[test]
    fn a_common_word_outside_the_decks_has_a_meaning() {
        let g = english();
        for (word, meaning) in [("bridge", "ponte"), ("tunnel", "túnel"), ("garden", "jardim"), ("wool", "lã")] {
            assert_eq!(text(&g, word), meaning, "{word}");
        }
        assert_eq!(text(&g, "Bridge"), "ponte", "case does not matter");
    }

    #[test]
    fn the_common_meaning_wins_over_the_one_of_a_lesson() {
        let g = english();
        assert_eq!(text(&g, "right").split(", ").next(), Some("certo"), "not only the \"Direita\" of the lesson");
        assert_eq!(text(&g, "help").split(", ").next(), Some("ajudar"), "not only \"Socorro!\"");
    }

    #[test]
    fn the_decks_meaning_wins_over_the_word_list() {
        let g = english();
        assert_eq!(text(&g, "water"), "Água");
        assert_eq!(text(&g, "monday"), "Segunda-feira");
        assert_eq!(text(&g, "sorry"), "desculpa", "not what \"Sorry?\" asks");
        let deck = Deck::builtin_for("en", Native::PtBr).unwrap();
        let single = |say: &str| key(say).split(' ').count() == 1;
        let corrected = |say: &str| g.curated.contains_key(key(say).as_str());
        for p in deck.phrases.iter().filter(|p| single(&p.say) && !p.say.ends_with('?') && !corrected(&p.say)) {
            assert_eq!(text(&g, &key(&p.say)), p.meaning.trim_end_matches(['.', '!']), "{}", p.say);
        }
    }

    #[test]
    fn a_plural_or_a_verb_form_has_the_meaning_of_its_base() {
        let g = english();
        for (form, base) in [
            ("problems", "problem"),
            ("gardens", "garden"),
            ("viruses", "virus"),
            ("cities", "city"),
            ("boxes", "box"),
            ("went", "go"),
            ("found", "find"),
            ("children", "child"),
            ("carried", "carry"),
            ("builder's", "builder"),
        ] {
            assert_eq!(based(&g, form), (text(&g, base), base.to_string()), "{form}");
            assert!(!text(&g, base).is_empty(), "{base}");
        }
        assert_eq!(based(&g, "tested"), ("testar".into(), "test".into()), "a verb form, the verb's meaning");
        assert_eq!(based(&g, "scraping").1, "scrape", "not \"scrap\"");
        assert_eq!(based(&g, "tests"), ("teste".into(), "test".into()));
        assert_eq!(based(&g, "stopped").0, "parar", "not the \"Pare!\" of the lesson");
        assert_eq!(based(&g, "bus").1, "", "a word that only looks like a plural is itself");
    }

    #[test]
    fn a_short_set_expression_is_one_entry() {
        let g = english();
        assert_eq!(text(&g, "give up"), "desistir");
        assert_eq!(text(&g, "ice cream"), "sorvete");
    }

    #[test]
    fn a_word_found_nowhere_has_no_meaning() {
        let g = english();
        for word in ["zarch", "astad", "zarches", "ing", "s", ""] {
            assert_eq!(g.look_up(word), None, "{word:?}");
        }
    }

    #[test]
    fn a_pair_without_a_word_list_still_has_its_decks_meanings() {
        let deck = Deck::builtin_for("es", Native::En).unwrap();
        let g = Glossary::new(&deck.phrases, "es", Native::En);
        assert_eq!(text(&g, "gracias"), "Thank you");
        assert_eq!(g.look_up("bridge"), None);
    }

    #[test]
    fn every_meaning_can_be_drawn_and_every_row_is_whole() {
        for (language, _, lists) in LISTS {
            for (name, src) in [("curated", lists.curated), ("listed", lists.listed), ("forms", lists.forms)] {
                let mut seen = std::collections::HashSet::new();
                for line in src.lines().filter(|l| !l.starts_with('#')) {
                    let (word, right) = line.split_once('\t').unwrap_or_else(|| panic!("{language} {name}: {line:?}"));
                    assert!(seen.insert(word), "{language} {name}: {word:?} twice");
                    assert_eq!(word, word.trim().to_lowercase(), "{language} {name}");
                    let columns = if name == "listed" { 2 } else { 1 };
                    let right: Vec<&str> = right.split('\t').collect();
                    assert!(right.len() <= columns, "{language} {name}: {line:?}");
                    for text in right {
                        assert_eq!(text, text.trim(), "{language} {name}: {line:?}");
                        assert!(name == "curated" || !text.is_empty(), "{language} {name}: {word:?} is empty");
                        assert!(crate::render::font::supports(text), "{language} {name}: {text:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn every_separable_expression_is_in_the_list_with_a_meaning() {
        let g = english();
        assert!(g.separable.len() > 50);
        for entry in &g.separable {
            let words: Vec<&str> = entry.split(' ').collect();
            assert_eq!(words.len(), 2, "{entry}: a verb and its particle");
            assert_eq!(g.expression(&words).as_deref(), Some(*entry), "{entry} is not an expression of the list");
            assert!(g.look_up(entry).is_some(), "{entry} has no meaning");
        }
    }

    #[test]
    fn every_word_that_takes_a_capital_is_in_the_list_with_a_meaning() {
        let g = english();
        let src = LISTS[0].2.capitals;
        let lines: Vec<&str> = src.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).collect();
        assert!(lines.len() > 300);
        assert_eq!(g.capitals.len(), lines.len(), "an entry twice");
        for written in lines {
            let key = written.to_lowercase();
            assert_eq!(written.trim(), written, "{written:?}: spaces around it");
            assert_ne!(written, key, "{written}: it takes no capital");
            assert!(written.is_ascii(), "{written}");
            assert!(g.look_up(&key).is_some(), "{written} has no meaning");
            assert_eq!(g.written(&key), Some(written));
        }
    }

    #[test]
    fn a_word_with_a_second_reading_in_lowercase_is_never_given_a_capital() {
        let g = english();
        for w in ["bridge", "march", "may", "august", "polish", "turkey", "china", "chile", "god", "apple", "amazon"] {
            assert_eq!(g.written(w), None, "{w}");
        }
        assert_eq!((g.written("monday"), g.written(" Monday ")), (Some("Monday"), Some("Monday")));
        assert_eq!(Glossary::default().written("monday"), None, "no list, no capital");
    }

    #[test]
    fn only_a_separable_expression_is_taken_apart() {
        let g = english();
        assert_eq!(g.separated("gave", "up").as_deref(), Some("give up"));
        assert_eq!(g.separated("turned", "off").as_deref(), Some("turn off"));
        assert_eq!(g.separated("looked", "after"), None, "listed, but it cannot be taken apart");
        assert!(g.expression(&["looked", "after"]).is_some());
        assert_eq!(Glossary::default().separated("gave", "up"), None);
    }

    #[test]
    fn a_name_is_written_as_in_brazil_not_as_in_portugal() {
        let g = english();
        for (word, meaning) in [
            ("iran", "Irã"),
            ("estonia", "Estônia"),
            ("slovenia", "Eslovênia"),
            ("yugoslavia", "Iugoslávia"),
            ("czech", "tcheco"),
            ("czechoslovakia", "Tchecoslováquia"),
            ("madrid", "Madri"),
            ("madagascar", "Madagascar"),
            ("galicia", "Galícia"),
            ("tunis", "Túnis"),
            ("bordeaux", "Bordeaux"),
            ("bonn", "Bonn"),
            ("kingdom of italy", "Reino da Itália"),
        ] {
            assert_eq!(text(&g, word), meaning, "{word}");
        }
    }

    #[test]
    fn an_expression_with_an_object_in_the_middle_keeps_a_meaning_that_fits() {
        let g = english();
        for (verb, particle, meaning) in [
            ("cheered", "up", "animar, animar-se"),
            ("backed", "up", "fazer backup, apoiar"),
            ("filled", "in", "preencher, colocar a par"),
            ("broke", "down", "quebrar, dividir em partes"),
            ("cut", "off", "cortar, interromper"),
            ("wore", "out", "desgastar, cansar"),
        ] {
            let expression = g.expression(&[verb, particle]).unwrap_or_else(|| panic!("{verb} {particle}"));
            assert_eq!(text(&g, &expression), meaning, "{expression}");
        }
        for (word, meaning) in [
            ("work out", "resolver, dar certo, malhar"),
            ("show off", "exibir, exibir-se"),
            ("screw up", "estragar, errar"),
        ] {
            assert_eq!(text(&g, word), meaning, "{word}");
        }
    }

    #[test]
    fn a_word_read_wrong_in_the_list_has_a_brazilian_meaning_that_fits() {
        let g = english();
        for (word, meaning) in [
            ("argentine", "argentino"),
            ("basque", "basco"),
            ("goal kick", "tiro de meta"),
            ("valentine", "namorado ou namorada, cartão de Dia dos Namorados"),
            ("pull off", "conseguir, tirar"),
        ] {
            assert_eq!(text(&g, word), meaning, "{word}");
        }
    }

    #[test]
    fn the_three_expressions_left_out_in_544_are_taken_apart() {
        let g = english();
        assert_eq!(g.separated("worked", "out").as_deref(), Some("work out"));
        assert_eq!(g.separated("showed", "off").as_deref(), Some("show off"));
        assert_eq!(g.separated("screwed", "up").as_deref(), Some("screw up"));
    }

    #[test]
    fn a_common_name_that_had_no_meaning_has_one() {
        let g = english();
        for (word, meaning) in [
            ("christian", "cristão"),
            ("argentinian", "argentino"),
            ("new zealand", "Nova Zelândia"),
            ("netflix", "Netflix"),
            ("valentine's day", "Dia dos Namorados"),
        ] {
            assert_eq!(text(&g, word), meaning, "{word}");
        }
    }

    #[test]
    fn every_irregular_form_leads_to_a_base_with_a_meaning() {
        let g = english();
        for (form, base) in &g.irregular {
            assert!(g.look_up(base).is_some(), "{form} -> {base}");
            assert!(g.look_up(form).is_some(), "{form}");
        }
    }
}
