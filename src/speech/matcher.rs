//! Scores what the recognizer heard against the target phrase.
//!
//! Learners often wrap the answer in their own language ("hmm, é… I'm hungry"),
//! so the score is the best-matching *window* of heard words, compared with
//! case, punctuation, apostrophes and accents folded away.

use strsim::normalized_levenshtein;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

#[derive(Debug, Clone, PartialEq)]
pub struct WordHit {
    pub word: String,
    pub hit: bool,
    /// Another real word heard in place of this one, the lesson's word held
    /// exact (#80): "bedroom" for "bathroom", "eighty (80)" for "eight" (#102).
    pub stand_in: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MatchResult {
    /// 0..=1 similarity of the best window.
    pub score: f32,
    /// Target words (original spelling) with whether each was heard.
    pub words: Vec<WordHit>,
    /// How many target words are also words of the phrase the lesson teaches
    /// (`say`), and how many of those were heard. Both 0 when the target was
    /// scored on its own (`score_lenient`) or shares no word with `say`.
    pub key_words: usize,
    pub key_hits: usize,
}

impl MatchResult {
    /// Passes on overall similarity, or when every target word was heard
    /// (each allowed a small slip) — recognition noise must not fail a learner
    /// who said it right.
    ///
    /// A phrase that is merely *similar* (score ≥ threshold) must still have at
    /// least 3 of every 4 words right, so "I'm angry" never passes for
    /// "I'm hungry" just because the letters look alike.
    ///
    /// The words the lesson teaches must reach that 3 of 4 on their own (all
    /// of them when there are fewer than four), so the one word allowed to
    /// miss is never the lesson's: "See for me please." is not "Tea for me,
    /// please." for `Tea.`.
    pub fn passed(&self, threshold: f32) -> bool {
        if self.words.is_empty() {
            return false;
        }
        if self.key_words > 0 && (self.key_hits as f32 / self.key_words as f32) < 0.75 {
            return false;
        }
        let hits = self.words.iter().filter(|w| w.hit).count() as f32;
        let ratio = hits / self.words.len() as f32;
        ratio >= 1.0 || (self.score >= threshold && ratio >= 0.75)
    }
}

/// Spoken-English contractions: both sides are expanded so "I'm" == "I am".
const CONTRACTIONS: &[(&str, &str)] = &[
    ("im", "i am"),
    ("youre", "you are"),
    ("were", "we are"),
    ("theyre", "they are"),
    ("dont", "do not"),
    ("doesnt", "does not"),
    ("cant", "can not"),
    ("cannot", "can not"),
    ("wont", "will not"),
    ("isnt", "is not"),
    ("its", "it is"),
    ("whats", "what is"),
    ("thats", "that is"),
    ("lets", "let us"),
    ("id", "i would"),
    ("ill", "i will"),
];

fn fold_word(w: &str) -> String {
    w.nfd().filter(|c| !is_combining_mark(*c)).collect::<String>()
}

/// Lowercased, accent-folded, punctuation-free words with contractions expanded.
pub fn normalize(text: &str) -> Vec<String> {
    let lowered = text.to_lowercase().replace(['’', '‘', '\''], "");
    let cleaned: String = lowered.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let mut out = Vec::new();
    for w in cleaned.split_whitespace() {
        let w = fold_word(w);
        match CONTRACTIONS.iter().find(|(k, _)| *k == w) {
            Some((_, full)) => out.extend(full.split(' ').map(str::to_string)),
            None => out.push(w),
        }
    }
    out
}

/// Letters whisper writes for a whole short word that sounds like their name.
const SPANISH_LETTER_NAMES: &[(&str, &str)] = &[("c", "si")];

/// How a (normalized) Spanish word sounds: b/v, ll/y, c(e,i)/z/s, silent h,
/// j/g(e,i), qu/k/c(a,o,u) each fold to one letter.
fn spanish_sound(w: &str) -> String {
    if let Some((_, name)) = SPANISH_LETTER_NAMES.iter().find(|(l, _)| *l == w) {
        return name.to_string();
    }
    let s: Vec<char> = w.chars().collect();
    let at = |i: usize| s.get(i).copied().unwrap_or(' ');
    let soft = |c: char| c == 'e' || c == 'i';
    let mut out = String::with_capacity(w.len());
    let mut i = 0;
    while i < s.len() {
        let (sound, used) = match (s[i], at(i + 1)) {
            ('l', 'l') => ("y", 2),
            ('c', 'h') => ("ch", 2),
            ('c', n) if soft(n) => ("s", 1),
            ('c', _) | ('k', _) => ("k", 1),
            ('q', 'u') => ("k", 2),
            ('g', 'u') if soft(at(i + 2)) => ("g", 2),
            ('g', n) if soft(n) => ("j", 1),
            ('z', _) => ("s", 1),
            ('v', _) => ("b", 1),
            ('h', _) => ("", 1),
            _ => {
                out.push(s[i]);
                i += 1;
                continue;
            }
        };
        out.push_str(sound);
        i += used;
    }
    out
}

/// True when `lang` (e.g. "es", "es-MX") gets words compared by sound.
fn folds_sound(lang: &str) -> bool {
    lang.split('-').next() == Some("es")
}

/// Words as they sound in `lang`; languages without a fold keep the spelling.
fn sounds(words: Vec<String>, lang: &str) -> Vec<String> {
    if !folds_sound(lang) {
        return words;
    }
    words.iter().map(|w| spanish_sound(w)).collect()
}

/// Extra letter slips per word for a pre-A1 learner, who is still finding the
/// sounds and says single words with no context to lean on.
pub const BEGINNER_SLACK: usize = 1;

/// Same word, allowing 1 slip in words of 3–6 letters and 2 in longer ones
/// (recognizer slips like "hungre", "repeet", "tomorow") — but not enough to
/// turn "hungry" into "angry". Words of one or two letters stay exact ("no" is
/// not "so"). `slack` adds to that only from five letters up: two slips turn
/// a shorter word into another one ("tea" into "see", "wait" into "what").
fn similar(a: &str, b: &str, slack: usize) -> bool {
    if a == b {
        return true;
    }
    let len = a.chars().count().max(b.chars().count());
    let allowed = if len <= 2 {
        0
    } else if len <= 4 {
        1
    } else if len <= 6 {
        1 + slack
    } else {
        2 + slack
    };
    strsim::levenshtein(a, b) <= allowed
}

/// What a listen is expected to hear, so the recognizer can take a second,
/// hinted pass when the first one misses. Whisper mishears a lone short word
/// with no context ("¡Pare!" came back as "body", "¿Vale?", "*Suscríbete*");
/// a vocabulary hint (like phrase hints in phone dictation) fixes most of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Expect {
    pub answers: Vec<String>,
    /// The phrase the lesson teaches: its words must be in any answer that passes.
    pub say: String,
    pub lang: String,
    pub slack: usize,
    pub threshold: f32,
    /// Initial prompt for the second pass: deck vocabulary around the target.
    pub hint: String,
    /// Words never scored (the learner's name, #340): `answers` and `say`
    /// come without them, and they are dropped from what is heard.
    pub unscored: String,
    /// The options of a choice question ("AWS, Azure or Google Cloud?"):
    /// naming two of them is not a choice (#350). Empty for other questions.
    pub choices: Vec<String>,
}

impl Expect {
    /// How `heard` scores against the best of the answers, as the lesson judges it.
    pub fn judge(&self, heard: &str) -> MatchResult {
        let answers: Vec<&str> = self.answers.iter().map(String::as_str).collect();
        score_any(&answers, &self.say, &without(heard, &self.unscored), self.slack, &self.lang).0
    }

    /// True when `heard` asks for help instead of answering (#461).
    pub fn asks_for_assist(&self, heard: &str) -> bool {
        !self.accepts(heard) && asks_for_assist(heard, &self.lang, &self.answers)
    }

    pub fn accepts(&self, heard: &str) -> bool {
        self.judge(heard).passed(self.threshold) && !lists_choices(heard, &self.choices, &self.lang)
    }

    /// The first transcript, unless it misses and the hinted one (`hinted`,
    /// only run then) is accepted. A hinted miss never replaces the first:
    /// the learner sees what was really heard. No hinted pass when the first
    /// heard no words at all: the hint would only put the answer there (#465,
    /// a burst of noise came back "" and then, hinted, "No." for "No."),
    /// nor when it heard a call for help, which the hint would turn into the
    /// answer (#461). A call for help that only the hinted pass made out counts
    /// too (#509), unless the hint holds those words and may have put them there.
    pub fn pick(&self, first: String, hinted: impl FnOnce(&str) -> Option<String>) -> String {
        if self.accepts(&first) || normalize(&first).is_empty() || self.asks_for_assist(&first) {
            return first;
        }
        match hinted(&self.hint) {
            Some(second) if self.accepts(&second) => second,
            Some(second) if self.asks_for_assist(&second) && asks_for_assist(&second, &self.lang, &[&self.hint]) => {
                second
            }
            _ => first,
        }
    }
}

/// `text` without the words of `unscored` (compared as `normalize` folds
/// them), the rest as written: "I'm Diego." without "Diego" is "I'm" (#340).
pub fn without(text: &str, unscored: &str) -> String {
    if normalize(unscored).is_empty() {
        return text.to_string();
    }
    text.split_whitespace().filter(|w| !is_unscored(w, unscored)).collect::<Vec<_>>().join(" ")
}

/// True when `word` (one written word) is one of the words of `unscored`.
pub fn is_unscored(word: &str, unscored: &str) -> bool {
    let drop = normalize(unscored);
    let parts = normalize(word);
    !drop.is_empty() && !parts.is_empty() && parts.iter().all(|p| drop.contains(p))
}

/// Best score over the accepted answers of the phrase `say`; returns it with
/// the answer's index. Each answer is scored with `score_tier`.
pub fn score_any(answers: &[&str], say: &str, heard: &str, slack: usize, lang: &str) -> (MatchResult, usize) {
    answers
        .iter()
        .enumerate()
        .map(|(i, a)| (score_tier(a, say, heard, slack, lang), i))
        .max_by(|a, b| a.0.score.total_cmp(&b.0.score))
        .unwrap_or_else(|| (score("", heard), 0))
}

/// `score_lenient` for one answer of the phrase `say` (a short, polished or
/// accepted form, or `say` itself): the target words that are also words of
/// `say` are the lesson's. Each must be heard exactly, folded as `sounds` folds
/// it, with no slip: whisper's slips are other real words ("bedroom" for
/// "bathroom", "smile" for "small", "eighty" for "eight"), and a slip allowed
/// on the lesson's word teaches the wrong one (#80). A misheard right answer is
/// rescued by the hinted pass (`Expect::pick`), which spells the word right.
/// `MatchResult::passed` holds them to the 3 of 4 bar on their own. An answer
/// that shares no word with `say` ("Restroom?" for "Bathroom?") stands in for
/// it: its own words are held exact, and only the usual bar applies.
pub fn score_tier(target: &str, say: &str, heard: &str, slack: usize, lang: &str) -> MatchResult {
    let say = sounds(normalize(say), lang);
    let own = sounds(normalize(target), lang);
    let exact = if own.iter().any(|w| say.contains(w)) { &say } else { &own };
    let mut m = score_held(target, heard, slack, lang, exact);
    let key: Vec<bool> = m
        .words
        .iter()
        .filter(|w| sounds(normalize(&w.word), lang).iter().any(|part| say.contains(part)))
        .map(|w| w.hit)
        .collect();
    m.key_words = key.len();
    m.key_hits = key.iter().filter(|&&hit| hit).count();
    m
}

/// Phrases whisper is known to invent on silence/noise (trained on subtitles).
const HALLUCINATIONS: &[&str] = &[
    "thank you for watching",
    "thanks for watching",
    "thank you",
    "subtitles by the amara org community",
    "please subscribe",
    "you",
    "obrigado por assistir",
    "legendas pela comunidade amara org",
    "gracias por ver",
    "subtitulos realizados por la comunidad de amara org",
];

/// What a learner says to ask for help mid-lesson, per language practiced
/// (#461). The first one is the one the app teaches: the recognizer hears it
/// best, while a lone "Help" in a Brazilian accent often comes back as noise.
const ASSIST_PHRASES: &[(&str, &[&str])] = &[
    ("en", &["I need help", "Help", "Help me", "Help, please"]),
    ("es", &["Necesito ayuda", "Ayuda", "Ayúdame", "Ayuda, por favor"]),
    // Dutch shouts "Help!", never the noun "Hulp" alone (#587).
    ("nl", &["Ik heb hulp nodig", "Help", "Help me", "Help me, alsjeblieft", "Help, alsjeblieft"]),
    ("pt", &["Preciso de ajuda", "Ajuda", "Me ajuda", "Ajuda, por favor"]),
];

/// The calls for help in `lang` ("pt-BR" reads as "pt"); none for a custom
/// deck in another language, where the key still works.
pub fn assist_phrases(lang: &str) -> &'static [&'static str] {
    let base = lang.split('-').next().unwrap_or_default();
    ASSIST_PHRASES.iter().find(|(l, _)| *l == base).map_or(&[], |(_, phrases)| phrases)
}

/// True for what the recognizer writes when a learner says "I need help" and it
/// slips: one extra word before "help" ("the", "to", "your"), another ending on
/// "need", or "Needy help". Of 19 calls by one person, 11 came back like this
/// (#472, #482), each with whatever word the model fancied, so the shape
/// counts and not a list of words.
fn is_misheard_need(words: &[String]) -> bool {
    match words.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["needy", "help"] | ["i", "needed" | "needs", "help"] => true,
        ["i", "need" | "needed" | "needs", extra, "help"] => *extra != "no",
        _ => false,
    }
}

/// Words that turn the call right after them into its denial. Spanish and
/// Portuguese drop the subject, so "No necesito ayuda" ends in the call; in
/// English the "I" stands between ("No, I need help" is a call). Dutch has
/// none either: its negation sits inside the call ("Ik heb geen hulp nodig").
fn denials(lang: &str) -> &'static [&'static str] {
    match lang.split('-').next() {
        Some("es") => &["no", "nunca", "tampoco"],
        Some("pt") => &["nao", "nunca"],
        _ => &[],
    }
}

/// The long call for help ("I need help") that closes `said` after an attempt
/// at the answer, as written or misheard (#522). The short calls only count
/// alone: "help me" ends too many answers.
fn closing_call<'a>(said: &'a [String], lang: &str) -> Option<&'a [String]> {
    let long = normalize(assist_phrases(lang).first()?);
    let english = long == normalize("I need help");
    let start = (0..said.len()).find(|&i| said[i..] == long[..] || (english && is_misheard_need(&said[i..])))?;
    let denied = start > 0 && denials(lang).contains(&said[start - 1].as_str());
    (!denied).then_some(&said[start..])
}

/// True when the transcript is a call for help in `lang`, or an attempt that
/// ends in the long one, as written or misheard. Never when one of `answers`
/// holds those words, heard or meant ("Can you help me?"): there they are the
/// answer, or a piece of it (#461).
pub fn asks_for_assist<A: AsRef<str>>(heard: &str, lang: &str, answers: &[A]) -> bool {
    let said = normalize(heard);
    let alone = assist_phrases(lang).iter().map(|p| normalize(p)).find(|p| *p == said);
    let (call, meant) = match (alone, closing_call(&said, lang)) {
        (Some(phrase), _) => (&said[..], phrase),
        (None, Some(call)) => (call, normalize(assist_phrases(lang)[0])),
        (None, None) => return false,
    };
    let in_an_answer =
        |words: &[String]| answers.iter().any(|a| normalize(a.as_ref()).windows(words.len()).any(|w| w == words));
    !in_an_answer(call) && !in_an_answer(&meant)
}

/// The word that joins the options of a choice question in `lang`.
pub fn choice_word(lang: &str) -> &'static str {
    match lang.split('-').next() {
        Some("es") => "o",
        Some("pt") => "ou",
        _ => "or",
    }
}

/// True when `heard` answers a choice question (`choices`, in `lang`) by
/// listing its options instead of picking one: two of them named (#350), or
/// the question's own "or" heard, which survives when whisper garbles one of
/// the options ("Good time or part time." for "Full-time or part-time?", #368).
pub fn lists_choices(heard: &str, choices: &[String], lang: &str) -> bool {
    choices.len() >= 2
        && (choices_named(heard, choices) >= 2 || normalize(heard).iter().any(|w| w == choice_word(lang)))
}

/// How many different `choices` were heard, each as its words in order,
/// compared the way `normalize` folds them (#350).
pub fn choices_named(heard: &str, choices: &[String]) -> usize {
    let heard = normalize(heard);
    choices
        .iter()
        .map(|c| normalize(c))
        .filter(|c| !c.is_empty() && heard.windows(c.len()).any(|w| w == c.as_slice()))
        .count()
}

/// True when the whole transcript is one of whisper's stock hallucinations.
pub fn is_hallucination(text: &str) -> bool {
    let norm = normalize(text).join(" ");
    norm.is_empty() || HALLUCINATIONS.iter().any(|h| normalize(h).join(" ") == norm)
}

/// Number names (accent-folded) for the digits whisper writes instead of the
/// word the learner said: English, Spanish, Portuguese.
const NUMBER_WORDS: &[(&str, &[&str])] = &[
    ("0", &["zero", "cero"]),
    ("1", &["one", "uno", "una", "un", "um", "uma"]),
    ("2", &["two", "dos", "dois", "duas"]),
    ("3", &["three", "tres"]),
    ("4", &["four", "cuatro", "quatro"]),
    ("5", &["five", "cinco"]),
    ("6", &["six", "seis"]),
    ("7", &["seven", "siete", "sete"]),
    ("8", &["eight", "ocho", "oito"]),
    ("9", &["nine", "nueve", "nove"]),
    ("10", &["ten", "diez", "dez"]),
    ("11", &["eleven", "once", "onze"]),
    ("12", &["twelve", "doce", "doze"]),
    ("13", &["thirteen", "trece", "treze"]),
    ("14", &["fourteen", "catorce", "catorze", "quatorze"]),
    ("15", &["fifteen", "quince", "quinze"]),
    ("16", &["sixteen", "dieciseis", "dezesseis"]),
    ("17", &["seventeen", "diecisiete", "dezessete"]),
    ("18", &["eighteen", "dieciocho", "dezoito"]),
    ("19", &["nineteen", "diecinueve", "dezenove"]),
    ("20", &["twenty", "veinte", "vinte"]),
    ("30", &["thirty", "treinta", "trinta"]),
    ("40", &["forty", "cuarenta", "quarenta"]),
    ("50", &["fifty", "cincuenta", "cinquenta"]),
    ("60", &["sixty", "sesenta", "sessenta"]),
    ("70", &["seventy", "setenta"]),
    ("80", &["eighty", "ochenta", "oitenta"]),
    ("90", &["ninety", "noventa"]),
];

/// Reads a sign whisper wrote for a word the learner said: "GMT-3" for "GMT
/// minus three" (#303). A `-`, U+2212 or `+` right before a digit (spaces
/// allowed) becomes "minus" or "plus" when the target has that word. After a
/// digit it stays: there it is a range or a sum ("3-5").
fn read_signs(heard: &str, target: &[String]) -> String {
    let chars: Vec<char> = heard.chars().collect();
    let mut out = String::with_capacity(heard.len());
    for (i, &c) in chars.iter().enumerate() {
        let word = match c {
            '-' | '\u{2212}' => "minus",
            '+' => "plus",
            _ => {
                out.push(c);
                continue;
            }
        };
        let next = chars[i + 1..].iter().find(|c| **c != ' ');
        let before = chars[..i].iter().rev().find(|c| **c != ' ');
        let sign = next.is_some_and(char::is_ascii_digit) && !before.is_some_and(char::is_ascii_digit);
        if sign && target.iter().any(|t| t == word) {
            out.push(' ');
            out.push_str(word);
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out
}

/// Reads the heard text the way the target is written: a digit becomes the
/// target's number word ("3" → "three" when "three" is expected), and a word
/// the recognizer split ("yes ter day") is joined back when that spells a
/// target word exactly.
fn align_to_target(target: &[String], heard: Vec<String>) -> Vec<String> {
    let heard: Vec<String> = heard
        .into_iter()
        .map(|w| {
            NUMBER_WORDS
                .iter()
                .find(|(digits, _)| *digits == w)
                .and_then(|(_, names)| target.iter().find(|t| names.contains(&t.as_str())))
                .cloned()
                .unwrap_or(w)
        })
        .collect();
    let mut out = Vec::with_capacity(heard.len());
    let mut i = 0;
    while i < heard.len() {
        let joined = (2..=3).rev().filter(|n| i + n <= heard.len()).find_map(|n| {
            let word = heard[i..i + n].concat();
            target.contains(&word).then_some((word, n))
        });
        match joined {
            Some((word, n)) if !target.contains(&heard[i]) => {
                out.push(word);
                i += n;
            }
            _ => {
                out.push(heard[i].clone());
                i += 1;
            }
        }
    }
    out
}

/// The word heard in place of the lesson's word `p` (as `sounds` folds it):
/// another real word within a slip of it ("bedroom" for "bathroom"), or a
/// number whisper wrote in digits, named with them ("eighty (80)" for "eight").
fn stand_in(p: &str, said: &[String], slack: usize, lang: &str) -> Option<String> {
    said.iter().find_map(|w| {
        let names = NUMBER_WORDS.iter().find(|(digits, _)| *digits == w.as_str()).map(|(_, names)| *names);
        let near = |c: &&str| {
            let heard = sounds(vec![c.to_string()], lang).concat();
            heard != p && similar(p, &heard, slack)
        };
        match names {
            Some(names) => names.iter().copied().find(near).map(|name| format!("{name} ({w})")),
            None => Some(w.as_str()).filter(near).map(str::to_string),
        }
    })
}

pub fn score(target: &str, heard: &str) -> MatchResult {
    score_lenient(target, heard, 0, "")
}

/// `score` with `slack` extra slips per word (`BEGINNER_SLACK` at pre-A1),
/// comparing words by how they sound in `lang` (the deck language).
pub fn score_lenient(target: &str, heard: &str, slack: usize, lang: &str) -> MatchResult {
    score_held(target, heard, slack, lang, &[])
}

/// `score_lenient`, but a target word that sounds like one of `exact` counts
/// as heard only when it was heard exactly.
fn score_held(target: &str, heard: &str, slack: usize, lang: &str, exact: &[String]) -> MatchResult {
    let t = normalize(target);
    let said = normalize(&read_signs(heard, &t));
    let h = sounds(align_to_target(&t, said.clone()), lang);
    let t = sounds(t, lang);

    // Per original target word: is it (approximately) in what was heard?
    let words = target
        .split_whitespace()
        .map(|orig| {
            let parts = sounds(normalize(orig), lang);
            let found = |p: &String| h.iter().any(|hw| hw == p || (!exact.contains(p) && similar(p, hw, slack)));
            let hit = !parts.is_empty() && parts.iter().all(found);
            let stand_in = if hit {
                None
            } else {
                parts.iter().filter(|p| exact.contains(p)).find_map(|p| stand_in(p, &said, slack, lang))
            };
            WordHit { word: orig.to_string(), hit, stand_in }
        })
        .collect();

    if t.is_empty() || h.is_empty() {
        return MatchResult { score: 0.0, words, key_words: 0, key_hits: 0 };
    }

    let target_joined = t.join(" ");
    let n = t.len();
    let mut best = 0.0f64;
    for len in n.saturating_sub(1).max(1)..=(n + 1) {
        let len = len.min(h.len());
        for start in 0..=(h.len() - len) {
            let window = h[start..start + len].join(" ");
            best = best.max(normalized_levenshtein(&target_joined, &window));
        }
    }
    MatchResult { score: best as f32, words, key_words: 0, key_hits: 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASS: f32 = 0.72;

    #[test]
    fn naming_several_options_of_a_choice_is_no_answer() {
        let cloud = Expect {
            answers: vec!["AWS.".into(), "Azure.".into(), "Google Cloud.".into(), "I use AWS.".into()],
            say: "AWS.".into(),
            lang: "en".into(),
            slack: 0,
            threshold: PASS,
            hint: String::new(),
            unscored: String::new(),
            choices: vec!["AWS".into(), "Azure".into(), "Google Cloud".into()],
        };
        let lists =
            ["I use the AWS, Azure, Google Cloud, or Oracle CI.", "Azure Google Cloud.", "AWS, Asia, or Google Cloud."];
        for list in lists {
            assert!(!cloud.accepts(list), "{list:?} names several options");
        }
        for one in ["AWS.", "I use AWS.", "Google cloud."] {
            assert!(cloud.accepts(one), "{one:?} is a choice");
        }
        let os = ["Linux".to_string(), "Windows".to_string()];
        assert_eq!(choices_named("Linux. I prefer Linux.", &os), 1, "the same option twice is one choice");
        let time = ["Full-time".to_string(), "part-time".to_string()];
        assert_eq!(choices_named("Part time.", &time), 1, "hyphens fold, and \"time\" alone is not \"full time\"");
        assert_eq!(choices_named("Full time or part time?", &time), 2);
    }

    /// #368: the question read back with one option garbled ("Good time" for
    /// "Full-time") names a single option, but its "or" gives it away.
    #[test]
    fn a_choice_read_back_with_a_garbled_option_is_no_answer() {
        let time = Expect {
            answers: vec!["Full-time.".into(), "Part-time.".into(), "I'm looking for full-time work.".into()],
            say: "Full-time.".into(),
            lang: "en".into(),
            slack: 0,
            threshold: PASS,
            hint: String::new(),
            unscored: String::new(),
            choices: vec!["Full-time".into(), "part-time".into()],
        };
        for read_back in ["Good time or part time.", "time full time or time if possible. If possible."] {
            assert!(!time.accepts(read_back), "{read_back:?} reads the options back");
        }
        for one in ["Part time.", "Full-time.", "I'm looking for full-time work."] {
            assert!(time.accepts(one), "{one:?} is a choice");
        }
        let gas = ["Con gas".to_string(), "sin gas".to_string()];
        assert!(lists_choices("Con gas o sin.", &gas, "es"));
        assert!(!lists_choices("Sin gas, por favor.", &gas, "es"));
        let juice = ["suco".to_string(), "vinho".to_string()];
        assert!(lists_choices("Suco ou vim.", &juice, "pt-BR"));
        assert!(!lists_choices("Or maybe later.", &[], "en"), "\"or\" is free when the ask offers no choice");
    }

    fn expect_pare() -> Expect {
        Expect {
            answers: vec!["¡Pare!".into()],
            say: "¡Pare!".into(),
            lang: "es".into(),
            slack: 0,
            threshold: PASS,
            hint: "Leche. Correo. ¡Pare!".into(),
            unscored: String::new(),
            choices: Vec::new(),
        }
    }

    /// A question's answer with one word swapped for another true answer
    /// ("Canada" for "Brazil") is not the lesson's answer (#220): the words
    /// it shares with `say` must all be heard.
    #[test]
    fn a_swapped_word_in_a_question_s_answer_does_not_pass() {
        let e = Expect {
            answers: vec!["In Brazil.".into(), "I live in Brazil.".into(), "I'm based in Brazil.".into()],
            say: "I live in Brazil.".into(),
            lang: "en".into(),
            slack: 0,
            threshold: PASS,
            hint: String::new(),
            unscored: String::new(),
            choices: Vec::new(),
        };
        assert!(e.accepts("I live in Brazil."));
        for heard in ["I live in Canada.", "In Canada.", "I'm based in Portugal."] {
            assert!(!e.accepts(heard), "{heard:?} passed for \"I live in Brazil.\"");
        }
    }

    #[test]
    fn a_first_transcript_that_passes_skips_the_hinted_pass() {
        let mut ran = false;
        let heard = expect_pare().pick("¡Pare!".into(), |_| {
            ran = true;
            None
        });
        assert_eq!(heard, "¡Pare!");
        assert!(!ran, "no second transcription when the first one is right");
    }

    #[test]
    fn a_miss_gets_a_hinted_second_pass_that_can_rescue_it() {
        let mut prompt = String::new();
        let heard = expect_pare().pick("¿Vale?".into(), |hint| {
            prompt = hint.to_string();
            Some("¡Paré!".into())
        });
        assert_eq!(heard, "¡Paré!");
        assert_eq!(prompt, "Leche. Correo. ¡Pare!");
    }

    #[test]
    fn the_verdict_and_the_score_come_from_the_same_judgment() {
        let e = expect_pare();
        assert_eq!(e.judge("¡Pare!").score, 1.0);
        assert!(e.accepts("¡Pare!") && e.judge("¡Pare!").passed(e.threshold));
        let miss = e.judge("¿Vale?");
        assert!(!e.accepts("¿Vale?") && !miss.passed(e.threshold) && miss.score < 1.0);
    }

    #[test]
    fn a_hinted_pass_that_still_misses_keeps_what_was_really_heard() {
        assert_eq!(expect_pare().pick("¿Vale?".into(), |_| Some("Vale.".into())), "¿Vale?");
        assert_eq!(expect_pare().pick("¿Vale?".into(), |_| None), "¿Vale?", "recognizer error on the second pass");
    }

    fn expect_en(say: &str) -> Expect {
        Expect {
            answers: vec![say.into()],
            say: say.into(),
            lang: "en".into(),
            slack: 0,
            threshold: PASS,
            hint: format!("Hello. Thanks. {say}"),
            unscored: String::new(),
            choices: Vec::new(),
        }
    }

    /// #465: a burst of noise reached the recognizer, the first pass heard no
    /// words, and the hinted pass made it the expected answer ("" → "No.").
    /// With nothing heard, the hint no longer runs.
    #[test]
    fn a_first_pass_that_heard_no_words_gets_no_hinted_pass() {
        for first in ["", " ", "...", " [ ] "] {
            let mut ran = false;
            let heard = expect_en("No.").pick(first.into(), |_| {
                ran = true;
                Some("No.".into())
            });
            assert_eq!(heard, first, "{first:?} stays what was heard");
            assert!(!ran, "no hinted pass after {first:?}");
        }
    }

    /// The rescues #465 measured as right keep working: accented answers the
    /// first pass spelled wrong ("Diploid", "No Bloqueiras.", "Whatir.").
    #[test]
    fn an_accented_answer_is_still_rescued_by_the_hint() {
        for (first, say) in [("Diploid", "Deployed."), ("No Bloqueiras.", "No blockers."), ("Whatir.", "Water.")] {
            assert_eq!(expect_en(say).pick(first.into(), |_| Some(say.into())), say);
        }
    }

    #[test]
    fn exact_answer_scores_perfectly() {
        let r = score("I'm hungry", "I'm hungry.");
        assert!((r.score - 1.0).abs() < 1e-6);
        assert!(r.words.iter().all(|w| w.hit));
    }

    #[test]
    fn case_punctuation_and_contractions_do_not_matter() {
        assert!(score("I'm hungry", "i am HUNGRY!!").passed(PASS));
        assert!(score("I don't understand", "I do not understand").passed(PASS));
    }

    #[test]
    fn missing_accents_and_spanish_punctuation_still_pass() {
        assert!(score("¿Dónde está el baño?", "donde esta el bano").passed(PASS));
        assert!(score("Tengo frío", "Tengo frio.").passed(PASS));
    }

    #[test]
    fn answer_wrapped_in_portuguese_still_passes() {
        let r = score("I'm hungry", "hmm é, deixa eu ver, I'm hungry, acho");
        assert!(r.passed(PASS), "score {}", r.score);
    }

    #[test]
    fn small_recognition_slips_pass_but_wrong_phrase_fails() {
        assert!(score("Good morning", "good mourning").passed(PASS));
        assert!(!score("Good morning", "good night").passed(PASS));
        assert!(!score("Where is the bathroom?", "I like pizza very much").passed(PASS));
    }

    #[test]
    fn partial_answer_fails_and_marks_missing_words() {
        let r = score("Can I have the check, please?", "can I have");
        assert!(!r.passed(PASS), "score {}", r.score);
        let missing: Vec<_> = r.words.iter().filter(|w| !w.hit).map(|w| w.word.as_str()).collect();
        assert_eq!(missing, vec!["the", "check,", "please?"]);
    }

    #[test]
    fn any_accepted_variant_can_win() {
        let answers = ["Could you repeat that?", "Can you repeat that?"];
        let (m, i) = score_any(&answers, "Can you repeat that?", "can you repeat that", 0, "en");
        assert!((m.score - 1.0).abs() < 1e-6);
        assert_eq!(i, 1);
        let (m, _) = score_any(&["Could you repeat that?"], "Could you repeat that?", "pizza", 0, "en");
        assert!(!m.passed(PASS));
    }

    #[test]
    fn stock_hallucinations_are_recognized_as_non_answers() {
        assert!(is_hallucination("Thank you for watching!"));
        assert!(is_hallucination(" Legendas pela comunidade Amara.org "));
        assert!(is_hallucination(""));
        assert!(!is_hallucination("Thank you very much"));
        assert!(!is_hallucination("I'm hungry"));
    }

    #[test]
    fn empty_or_silent_input_scores_zero() {
        assert_eq!(score("Hello", "").score, 0.0);
        assert_eq!(score("Hello", " ... ").score, 0.0);
        assert!(score("Hello", "").words.iter().all(|w| !w.hit));
    }

    #[test]
    fn one_or_two_letter_slips_per_word_still_count() {
        for heard in ["I'm hungre", "Could you repeet that", "see you tomorow", "cant you repeat that"] {
            let target = match heard {
                "I'm hungre" => "I'm hungry",
                "see you tomorow" => "See you tomorrow",
                _ => "Could you repeat that?",
            };
            let r = score(target, heard);
            assert!(r.passed(PASS), "{heard:?} vs {target:?}: {}", r.score);
        }
    }

    #[test]
    fn beginners_get_one_more_slip_per_word_but_short_words_stay_exact() {
        assert!(!score("Thanks.", "tenks").passed(PASS), "two slips: too far for everyone else");
        assert!(score_lenient("Thanks.", "tenks", BEGINNER_SLACK, "en").passed(PASS), "fine for a pre-A1 learner");
        assert!(score_lenient("Tomorrow.", "tumorou", BEGINNER_SLACK, "en").passed(PASS));
        assert!(!score_lenient("No.", "so", BEGINNER_SLACK, "en").passed(PASS), "no and so mean different things");
        assert!(!score_lenient("Thanks.", "banana", BEGINNER_SLACK, "en").passed(PASS));
        assert_eq!(score_lenient("Hello.", "hello", 0, "en").score, score("Hello.", "hello").score);
    }

    #[test]
    fn a_beginners_extra_slip_never_turns_a_short_word_into_another() {
        for (target, heard) in [("Tea.", "see"), ("Ten.", "two"), ("Now.", "you"), ("Wait!", "what")] {
            let r = score_lenient(target, heard, BEGINNER_SLACK, "en");
            assert!(!r.passed(PASS), "{heard:?} passed for {target:?}: {r:?}");
        }
        for (target, heard) in [("Tea.", "tee"), ("Wait!", "wayt"), ("Thanks.", "tenks")] {
            let r = score_lenient(target, heard, BEGINNER_SLACK, "en");
            assert!(r.passed(PASS), "{heard:?} must pass for {target:?}: {r:?}");
        }
    }

    #[test]
    fn a_long_answer_fails_when_the_lessons_own_word_is_wrong() {
        // From a pre-A1 learner's history; all three passed before #68.
        let tea = ["Tea.", "Tea for me, please."];
        let bathroom = ["Bathroom?", "Sorry, is there a bathroom?"];
        for (answers, heard) in [
            (tea, "See for me please."),
            (tea, "If all please...use me..please"),
            (bathroom, "What is the battery? Sorry, is there a battery?"),
        ] {
            let (r, _) = score_any(&answers, answers[0], heard, BEGINNER_SLACK, "en");
            assert!(!r.passed(PASS), "{heard:?} passed for {:?}: {r:?}", answers[0]);
        }
        // Scored on its own, the long answer still lets the wrong word through:
        // the lesson's word is what stops it.
        assert!(score_lenient(tea[1], "See for me please.", BEGINNER_SLACK, "en").passed(PASS));
        assert!(score_lenient(bathroom[1], "What is the battery? Sorry, is there a battery?", 0, "en").passed(PASS));
    }

    #[test]
    fn a_long_answer_passes_when_the_lessons_own_word_is_there() {
        let tea = ["Tea.", "Tea for me, please."];
        let coffee = ["Coffee.", "A coffee, please."];
        let bathroom = ["Bathroom?", "Sorry, is there a bathroom?"];
        for (answers, heard) in [
            (tea, "Tea for me please."),
            (tea, "Tea."),
            (coffee, "A coffee, please."),
            (coffee, "Coffee."),
            (bathroom, "Sorry, is there a bathroom?"),
            (bathroom, "Sorry, is there bathroom?"),
        ] {
            for slack in [0, BEGINNER_SLACK] {
                let (r, _) = score_any(&answers, answers[0], heard, slack, "en");
                assert!(r.passed(PASS), "{heard:?} must pass for {:?} (slack {slack}): {r:?}", answers[0]);
            }
        }
    }

    /// Phrases from the basics deck, each with every form a learner may say.
    const NEAR_MISSES: [(&[&str], &str); 4] = [
        (&["Bathroom?", "Sorry, is there a bathroom?", "Restroom?", "Toilet?"], "Sorry, is there a bedroom?"),
        (&["Small.", "A small one, please.", "Small, please"], "Smile one, please."),
        (&["Seven.", "At seven, please."], "Heaven, maybe..."),
        (&["Eight.", "Eight, please."], "Eighty."),
    ];

    #[test]
    fn another_real_word_never_passes_as_the_lessons_word() {
        // #80: all four passed before, three only with the beginner's slip.
        for (answers, heard) in NEAR_MISSES {
            for slack in [0, BEGINNER_SLACK] {
                let (r, _) = score_any(answers, answers[0], heard, slack, "en");
                assert!(!r.passed(PASS), "{heard:?} passed for {:?} (slack {slack}): {r:?}", answers[0]);
            }
        }
    }

    #[test]
    fn every_form_of_the_answer_still_passes_alone_or_said_together() {
        for (answers, _) in NEAR_MISSES {
            let together = format!("{} {}", answers[0], answers[1]);
            for heard in answers.iter().copied().chain([together.as_str()]) {
                for slack in [0, BEGINNER_SLACK] {
                    let (r, _) = score_any(answers, answers[0], heard, slack, "en");
                    assert!(r.passed(PASS), "{heard:?} must pass for {:?} (slack {slack}): {r:?}", answers[0]);
                }
            }
        }
    }

    #[test]
    fn the_hinted_pass_rescues_the_lessons_word_misheard_as_another() {
        let small = Expect {
            answers: NEAR_MISSES[1].0.iter().map(|a| a.to_string()).collect(),
            say: "Small.".into(),
            lang: "en".into(),
            slack: BEGINNER_SLACK,
            threshold: PASS,
            hint: "Big. Small.".into(),
            unscored: String::new(),
            choices: Vec::new(),
        };
        assert_eq!(
            small.pick("Smile one, please.".into(), |_| Some("Small one, please.".into())),
            "Small one, please."
        );
        assert_eq!(
            small.pick("Smile one, please.".into(), |_| Some("Smile one, please.".into())),
            "Smile one, please."
        );
        assert!(!small.accepts("Smile one, please."));
    }

    /// The word heard in place of the lesson's word, as `score_tier` reports it.
    fn stand_ins(answers: &[&str], heard: &str) -> Vec<String> {
        let (r, _) = score_any(answers, answers[0], heard, BEGINNER_SLACK, "en");
        r.words.into_iter().filter_map(|w| w.stand_in).collect()
    }

    #[test]
    fn a_refused_near_miss_names_the_word_heard_in_its_place() {
        // #102: "80 please" for "Eight." — the learner said "eighty", and saw a digit.
        let eight = ["Eight.", "Eight, please."];
        assert_eq!(stand_ins(&eight, "80 please."), ["eighty (80)"]);
        assert_eq!(stand_ins(&eight, "Eighty, please."), ["eighty"]);
        let bathroom = ["Bathroom?", "Sorry, is there a bathroom?"];
        assert_eq!(stand_ins(&bathroom, "Sorry, is there a bedroom?"), ["bedroom"]);
    }

    #[test]
    fn a_miss_with_no_word_close_to_the_lessons_names_none() {
        let eight = ["Eight.", "Eight, please."];
        for heard in ["Hey, please.", "Katie, please.", "Please.", "90, please."] {
            assert!(stand_ins(&eight, heard).is_empty(), "{heard:?}");
        }
    }

    #[test]
    fn an_answer_heard_right_names_no_stand_in() {
        let eight = ["Eight.", "Eight, please."];
        for heard in ["8, please.", "Eight.", "8 8 8, please. 8 Braddies."] {
            let (r, _) = score_any(&eight, "Eight.", heard, BEGINNER_SLACK, "en");
            assert!(r.passed(PASS), "{heard:?} must pass: {r:?}");
            assert!(r.words.iter().all(|w| w.stand_in.is_none()), "{heard:?}: {r:?}");
        }
    }

    #[test]
    fn the_other_words_of_an_answer_keep_their_slips() {
        let tea = ["Tea.", "Tea for me, please."];
        let (r, _) = score_any(&tea, "Tea.", "Tea for me, pleese.", 0, "en");
        assert!(r.words.iter().all(|w| w.hit), "{r:?}");
        let (r, _) = score_any(&tea, "Tea.", "Tee for me, please.", BEGINNER_SLACK, "en");
        assert!(!r.passed(PASS), "but not the lesson's word: {r:?}");
    }

    #[test]
    fn an_answer_standing_in_for_the_lessons_word_is_held_exact_too() {
        // "restroom" is 3 slips from "bedroom": a beginner's budget for 8 letters.
        let r = score_tier("Restroom?", "Bathroom?", "Sorry, is there a bedroom?", BEGINNER_SLACK, "en");
        assert!(!r.passed(PASS), "{r:?}");
        assert!(score_tier("Restroom?", "Bathroom?", "Restroom, please?", BEGINNER_SLACK, "en").passed(PASS));
    }

    #[test]
    fn one_of_four_lesson_words_may_slip_as_in_the_phrase_itself() {
        let say = "Can you share your screen?";
        let answers = [say, "Could you please share your screen?"];
        let (r, _) = score_any(&answers, say, "Could you please your screen", 0, "en");
        assert_eq!((r.key_words, r.key_hits), (4, 3), "{r:?}");
        assert!(r.passed(PASS), "{r:?}");
    }

    #[test]
    fn an_answer_sharing_no_word_with_the_phrase_is_judged_as_before() {
        let r = score_tier("Hi", "Hello.", "Hi", 0, "en");
        assert_eq!(r.key_words, 0);
        assert_eq!(r, score_lenient("Hi", "Hi", 0, "en"));
        assert!(r.passed(PASS));
    }

    #[test]
    fn the_hinted_pass_holds_the_lessons_word_to_the_same_bar() {
        let tea = Expect {
            answers: vec!["Tea.".into(), "Tea for me, please.".into()],
            say: "Tea.".into(),
            lang: "en".into(),
            slack: BEGINNER_SLACK,
            threshold: PASS,
            hint: "Water. Coffee. Tea.".into(),
            unscored: String::new(),
            choices: Vec::new(),
        };
        assert!(!tea.accepts("See for me please."));
        assert_eq!(tea.pick("See for me please.".into(), |_| Some("See for me, please.".into())), "See for me please.");
        assert!(tea.accepts("Tea for me, please."));
    }

    #[test]
    fn slips_do_not_turn_different_words_into_matches() {
        let r = score("Good morning", "good night");
        assert!(!r.passed(PASS));
        assert!(!r.words[1].hit, "night is not morning");
        assert!(!score("I'm hungry", "I'm angry").passed(PASS), "angry is a different word");
        // Two-letter words must match exactly: "no" is not "so".
        assert!(!score("no", "so").passed(PASS));
    }

    #[test]
    fn single_word_target_works_with_longer_answers() {
        assert!(score("Vamos", "vamos!").passed(PASS));
        assert!(score("Vamos", "bom, vamos lá").passed(PASS));
        assert!(!score("Vamos", "banana").passed(PASS));
    }

    #[test]
    fn numbers_written_as_digits_count_as_the_spoken_word() {
        // Whisper writes "3" / "20" for a number the learner said perfectly.
        assert!(score("Three.", "3").passed(PASS));
        assert!(score("Two coffees, please.", "2 coffees, please.").passed(PASS));
        assert!(score("Tengo veinte años.", "tengo 20 años").passed(PASS));
        assert!(score("¿Cinco?", "¿5?").passed(PASS));
        assert!(score("Dois cafés.", "2 cafés").passed(PASS));
        assert!(!score("Three.", "4").passed(PASS), "the wrong number is still wrong");
        assert!(!score("Tengo veinte años.", "tengo 30 años").passed(PASS));
    }

    #[test]
    fn a_sign_before_a_digit_counts_as_the_spoken_word() {
        // #303: whisper wrote "GMT-3" and "GMT - 3" for a clean "GMT minus three."
        assert!(score("GMT minus three.", "GMT-3").passed(PASS));
        assert!(score("GMT minus three.", "GMT - 3").passed(PASS));
        assert!(score("UTC minus three.", "UTC\u{2212}3").passed(PASS));
        assert!(score("UTC plus one.", "UTC+1").passed(PASS));
        assert!(!score("GMT minus three.", "GMT 3").passed(PASS), "no sign, no minus");
        assert!(!score("GMT minus three.", "GMT+3").passed(PASS), "plus is not minus");
        // After a digit it is a range or a sum, not a sign.
        assert_eq!(read_signs("3-5", &normalize("three minus five")), "3-5");
        assert_eq!(read_signs("GMT-3", &normalize("GMT three")), "GMT-3", "only when the target says it");
    }

    #[test]
    fn a_word_the_recognizer_split_in_two_still_counts() {
        // Seen from whisper on a clean "Yesterday.": "Yes,ter day."
        assert!(score("Yesterday.", "Yes,ter day.").passed(PASS));
        assert!(score("Good morning", "good mor ning").passed(PASS));
        assert!(!score("Yesterday.", "Yes, today.").passed(PASS), "joining must not invent a match");
    }

    #[test]
    fn spanish_said_right_passes_however_whisper_spells_it() {
        for (target, heard) in [
            ("Pollo.", "¡Poyo!"),     // yeísmo: ll sounds like y
            ("Cerveza.", "Servisa."), // seseo: c(e) and z sound like s
            ("Cerveza.", "Serfesa."), // seseo plus one slip
            ("Sí.", "C"),             // whisper writes the sound "sí" as the letter C
            ("Hola.", "Ola."),        // silent h
            ("¿Quién?", "kien"),      // qu sounds like k
            ("Gente.", "jente"),      // g(e) sounds like j
            ("Jugo.", "¡Hugo!"),      // j written as an English h: one slip
            ("Vaca.", "baca"),        // b and v sound the same
        ] {
            for slack in [0, BEGINNER_SLACK] {
                let r = score_lenient(target, heard, slack, "es");
                assert!(r.passed(PASS), "{target:?} heard as {heard:?}: {r:?}");
            }
        }
        assert!(score_any(&["Pollo.", "Pollo, por favor"], "Pollo.", "Poyo, por favor", 0, "es").0.passed(PASS));
    }

    #[test]
    fn one_or_two_slips_pass_when_most_of_the_word_is_right() {
        for (target, heard) in [("Pollo.", "polo"), ("Vaca.", "boca"), ("Gracias.", "grasia")] {
            assert!(score_lenient(target, heard, 0, "es").passed(PASS), "{target:?} heard as {heard:?}");
        }
    }

    #[test]
    fn accents_and_spanish_marks_never_matter() {
        for (target, heard) in [("sí", "si"), ("Adiós.", "adios"), ("¿Quién?", "quien"), ("¡Pare!", "pare")] {
            assert!(score_lenient(target, heard, 0, "es").passed(PASS), "{target:?} heard as {heard:?}");
        }
    }

    #[test]
    fn spanish_words_that_are_mostly_wrong_still_fail() {
        assert!(!score_lenient("Cerveza.", "servicio", 0, "es").passed(PASS));
        for (target, heard) in [("Sí.", "D"), ("Sí.", "no"), ("Gracias.", "banana")] {
            for slack in [0, BEGINNER_SLACK] {
                let r = score_lenient(target, heard, slack, "es");
                assert!(!r.passed(PASS), "{target:?} must not pass as {heard:?}: {r:?}");
            }
        }
    }

    #[test]
    fn english_does_not_get_spanish_sound_folds() {
        assert!(score_lenient("very", "berry", 0, "es").passed(PASS), "control: in Spanish they sound alike");
        assert!(!score_lenient("very", "berry", 0, "en").passed(PASS));
        assert!(!score_lenient("Sí.", "C", 0, "en").passed(PASS));
        assert!(!score_lenient("Cerveza.", "Servisa.", 0, "en").passed(PASS));
    }

    const NONE: [&str; 0] = [];

    #[test]
    fn a_call_for_help_is_recognized_in_the_language_practiced() {
        for (lang, said) in [
            ("en", "Help."),
            ("en", "help!"),
            ("en", "I need help."),
            ("en", "Help, please."),
            ("es", "¡Ayuda!"),
            ("es", "Ayudame"),
            ("nl", "Help!"),
            ("nl", "Ik heb hulp nodig."),
            ("pt-BR", "Preciso de ajuda."),
        ] {
            assert!(asks_for_assist(said, lang, &NONE), "{lang}: {said}");
        }
        for (lang, phrases) in ASSIST_PHRASES {
            assert!(phrases.iter().all(|p| asks_for_assist(p, lang, &NONE) && !is_hallucination(p)), "{lang}");
        }
    }

    #[test]
    fn a_call_for_help_at_the_end_of_an_attempt_counts() {
        for (lang, said, answer) in [
            ("en", "GMT, Minion, I need help.", "GMT minus three."), // a practice of 2026-12-13 (#522)
            ("en", "Did you review my PR? I need help.", "Approved."), // 2026-12-12, the hinted pass
            ("en", "GMT minion I need the help.", "GMT minus three."),
            ("en", "No, I need help.", "Yes, please."),
            ("es", "La cuenta... necesito ayuda.", "La cuenta, por favor."),
            ("pt-BR", "Bom... preciso de ajuda.", "Bom dia."),
            ("nl", "Nee, ik heb hulp nodig.", "Ja, graag."),
            ("nl", "De rekening... ik heb hulp nodig.", "De rekening, alsjeblieft."),
        ] {
            assert!(asks_for_assist(said, lang, &[answer]), "{lang}: {said}");
        }
    }

    #[test]
    fn a_denied_call_for_help_is_no_call() {
        // Spanish and Portuguese drop the subject, so the denial still ends in the call.
        for (lang, said) in [
            ("en", "Thanks, I don't need help."),
            ("en", "Thanks, I need no help."),
            ("es", "Gracias, no necesito ayuda."),
            ("pt-BR", "Obrigado, não preciso de ajuda."),
            ("pt-BR", "Eu nunca preciso de ajuda."),
            ("nl", "Dank je, ik heb geen hulp nodig."),
            ("nl", "Ik heb nooit hulp nodig."),
        ] {
            assert!(!asks_for_assist(said, lang, &NONE), "{lang}: {said}");
        }
    }

    #[test]
    fn only_the_long_call_counts_after_other_words_and_only_at_the_end() {
        for said in [
            "GMT, help.",
            "GMT minus, help me.",
            "Deployed. Help, please.",
            "I need help with my PR.",
            "I need help. GMT.",
        ] {
            assert!(!asks_for_assist(said, "en", &NONE), "{said}");
        }
        let yes = ["Yes, please.", "Yes, I need help"];
        assert!(!asks_for_assist("Yeah, I need help.", "en", &yes), "a try at the answer");
        assert!(!asks_for_assist("Bug, I need the help.", "en", &["I need help with this bug."]), "misheard, too");
    }

    #[test]
    fn a_right_answer_that_ends_in_a_call_for_help_is_accepted() {
        let e = expect_en("GMT minus three.");
        let said = "GMT minus three, I need help.";
        assert!(e.accepts(said) && !e.asks_for_assist(said));
    }

    #[test]
    fn no_phrase_of_the_decks_is_taken_for_a_call_for_help_unless_it_is_one() {
        use crate::{lang::native::Native, learn::deck::Deck};
        let (mut seen, mut calls) = (0, Vec::new());
        let decks = [
            ("en", Native::PtBr),
            ("es", Native::PtBr),
            ("es", Native::En),
            ("nl", Native::PtBr),
            ("pt-BR", Native::En),
        ];
        for (lang, native) in decks {
            for p in &Deck::builtin_for(lang, native).unwrap().phrases {
                let answers: Vec<&str> = p.answers().into_iter().map(|(_, a)| a).collect();
                for said in answers.iter().copied().chain(p.ask.as_deref()) {
                    seen += 1;
                    assert!(!asks_for_assist(said, lang, &answers), "{lang}: {said}, in its own lesson");
                    if asks_for_assist(said, lang, &NONE) {
                        calls.push(said.to_string());
                    }
                }
            }
        }
        assert!(seen > 1000, "{seen}");
        calls.sort();
        calls.dedup();
        // Said in another phrase's lesson, each of these is a call for help indeed.
        let real = [
            "Ayuda, por favor",
            "Eu preciso de ajuda",
            "Help me!",
            "Help!",
            "Help, please!",
            "I need help.",
            "Me ajuda!",
            "Por favor, preciso de ajuda.",
            "Preciso de ajuda.",
            "Yes, I need help",
            "¡Ayuda!",
        ];
        assert_eq!(calls, real);
    }

    #[test]
    fn only_the_exact_call_for_help_counts() {
        for said in ["", "Held.", "Hello.", "Helpful.", "Help me with the door.", "I need health.", "Ayuda."] {
            assert!(!asks_for_assist(said, "en", &NONE), "{said}");
        }
        assert!(!asks_for_assist("Help.", "fr", &NONE), "a custom deck's language has no phrase: the key is there");
    }

    #[test]
    fn a_call_for_help_heard_with_a_small_slip_still_counts() {
        // What the base model wrote for a learner saying "I need help" (#472, #482).
        for said in ["I need the help.", "I need to help.", "I need your help.", "I needed help.", "Needy help."] {
            assert!(asks_for_assist(said, "en", &NONE), "{said}");
            assert!(asks_for_assist(said, "en", &["Full-time."]), "{said}");
            assert!(!asks_for_assist(said, "en", &["I need help with this bug."]), "{said}: a try at the answer");
            assert!(!asks_for_assist(said, "es", &NONE), "{said}");
        }
        assert!(!asks_for_assist("I need the help.", "en", &["I need the help of a doctor."]));
        for said in [
            "I need the help of a doctor.",
            "I need to help him.",
            "I don't need help.",
            "I need no help.",
            "I need the menu.",
        ] {
            assert!(!asks_for_assist(said, "en", &NONE), "{said}");
        }
    }

    #[test]
    fn an_answer_that_holds_the_help_phrase_is_never_a_call_for_help() {
        assert!(!asks_for_assist("Help!", "en", &["Help!"]));
        assert!(!asks_for_assist("Help me.", "en", &["Can you help me?"]), "a piece of the answer");
        assert!(asks_for_assist("I need help.", "en", &["Can you help me?"]), "not a piece of it");
    }

    #[test]
    fn a_call_for_help_gets_no_hinted_pass() {
        let e = Expect {
            answers: vec!["Hello.".into()],
            say: "Hello.".into(),
            lang: "en".into(),
            slack: BEGINNER_SLACK,
            threshold: 0.72,
            hint: "Hello.".into(),
            unscored: String::new(),
            choices: Vec::new(),
        };
        for said in ["Help.", "I need the help.", "Needy help.", "Yellow, I need help."] {
            let heard = e.pick(said.into(), |_| panic!("the hint would put the answer there"));
            assert_eq!(heard, said);
        }
        assert_eq!(e.pick("Yellow.".into(), |_| Some("Hello.".into())), "Hello.", "any other miss still gets it");
    }

    #[test]
    fn a_call_for_help_heard_only_by_the_hinted_pass_still_counts() {
        // A practice of 2026-12-13: "I need help", heard by the base model (#509).
        let (first, second) = ("I need to help him.", "I need help.");
        let pick = |e: &Expect, second: &str| e.pick(first.into(), |_| Some(second.into()));
        assert_eq!(pick(&expect_en("Deployed."), second), second);
        assert_eq!(pick(&expect_en("Deployed."), "I need the help."), "I need the help.", "with its slip too");

        assert_eq!(pick(&expect_en("Deployed."), "Deployed."), "Deployed.", "an accepted answer wins");
        assert_eq!(pick(&expect_en("Deployed."), "Applied."), first, "any other miss is not shown");
        let bug = expect_en("I need help with this bug.");
        assert_eq!(pick(&bug, second), first, "a piece of the answer");
        let near = Expect { hint: "I need help. Thanks. Deployed.".into(), ..expect_en("Deployed.") };
        assert_eq!(pick(&near, second), first, "the hint may have put it there");

        // The same after an attempt, a practice of 2026-12-12 (#522).
        let (first, second) = ("Did you review my PR? I need the helping.", "Did you review my PR? I need help.");
        let pick = |e: &Expect| e.pick(first.into(), |_| Some(second.into()));
        assert_eq!(pick(&expect_en("Approved.")), second);
        assert_eq!(pick(&Expect { hint: "I need help. Approved.".into(), ..expect_en("Approved.") }), first);
    }
}
