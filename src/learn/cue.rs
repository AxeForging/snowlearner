//! Lesson cues mix the learner's native language with the target language:
//! `Para dizer que estou com fome, devo dizer: {{I'm hungry}}`.
//! `{{…}}` marks target-language text, `{}` is shorthand for the phrase itself
//! and `{?}` for the question someone asks it in (`ask`, #220).

use anyhow::{Result, bail};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment {
    Native(String),
    Target(String),
}

impl Segment {
    pub fn text(&self) -> &str {
        match self {
            Segment::Native(t) | Segment::Target(t) => t,
        }
    }

    pub fn is_target(&self) -> bool {
        matches!(self, Segment::Target(_))
    }
}

/// For each spoken part, the segment that shows it: the next one of the same
/// kind and text, in order. A part shown nowhere (a question only heard) maps
/// to `None` (#323).
pub fn voiced(segments: &[Segment], spoken: &[Segment]) -> Vec<Option<usize>> {
    let mut from = 0;
    spoken
        .iter()
        .map(|part| {
            let at = segments.iter().skip(from).position(|s| s == part).map(|i| from + i);
            if let Some(i) = at {
                from = i + 1;
            }
            at
        })
        .collect()
}

/// Parses a cue into ordered segments. A cue that never mentions the target
/// gets the phrase appended, so every lesson ends up asking for it.
pub fn parse(cue: &str, say: &str) -> Result<Vec<Segment>> {
    parse_with(cue, say, None)
}

/// As `parse`, with `{?}` standing for `ask`, the question the phrase answers.
pub fn parse_with(cue: &str, say: &str, ask: Option<&str>) -> Result<Vec<Segment>> {
    let mut out = Vec::new();
    let mut native = String::new();
    let mut rest = cue;

    let flush = |native: &mut String, out: &mut Vec<Segment>| {
        let t = native.trim();
        if !t.is_empty() {
            out.push(Segment::Native(t.to_string()));
        }
        native.clear();
    };

    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("{{") {
            let Some(end) = after.find("}}") else {
                bail!("unclosed '{{{{' in cue: {cue:?}");
            };
            let inner = after[..end].trim();
            if inner.is_empty() {
                bail!("empty '{{{{}}}}' in cue: {cue:?}");
            }
            flush(&mut native, &mut out);
            out.push(Segment::Target(inner.to_string()));
            rest = &after[end + 2..];
        } else if let Some(after) = rest.strip_prefix("{?}") {
            let Some(ask) = ask else {
                bail!("'{{?}}' in a cue whose phrase has no `ask`: {cue:?}");
            };
            flush(&mut native, &mut out);
            out.push(Segment::Target(ask.trim().to_string()));
            rest = after;
        } else if let Some(after) = rest.strip_prefix("{}") {
            flush(&mut native, &mut out);
            out.push(Segment::Target(say.trim().to_string()));
            rest = after;
        } else if rest.starts_with("}}") {
            bail!("stray '}}}}' in cue: {cue:?}");
        } else {
            let ch = rest.chars().next().unwrap();
            native.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    flush(&mut native, &mut out);

    if !out.iter().any(Segment::is_target) {
        out.push(Segment::Target(say.trim().to_string()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Segment::*;

    #[test]
    fn splits_native_text_and_marked_target() {
        let s = parse("Para dizer que estou com fome, devo dizer: {{I'm hungry}}", "I'm hungry").unwrap();
        assert_eq!(s, vec![Native("Para dizer que estou com fome, devo dizer:".into()), Target("I'm hungry".into())]);
    }

    #[test]
    fn empty_braces_insert_the_phrase() {
        let s = parse("Repita: {} — agora você!", "Good morning").unwrap();
        assert_eq!(s, vec![Native("Repita:".into()), Target("Good morning".into()), Native("— agora você!".into())]);
    }

    #[test]
    fn multiple_target_parts_keep_their_order() {
        let s = parse("{{cold}} é frio e {{hot}} é quente", "cold").unwrap();
        assert_eq!(
            s,
            vec![Target("cold".into()), Native("é frio e".into()), Target("hot".into()), Native("é quente".into())]
        );
    }

    #[test]
    fn cue_without_target_gets_the_phrase_appended() {
        let s = parse("Como se diz obrigado?", "Thank you").unwrap();
        assert_eq!(s.last(), Some(&Target("Thank you".into())));
    }

    #[test]
    fn unbalanced_or_empty_markers_are_rejected() {
        assert!(parse("diga {{hello", "hello").is_err());
        assert!(parse("diga hello}}", "hello").is_err());
        assert!(parse("diga {{  }}", "hello").is_err());
    }

    #[test]
    fn a_question_mark_in_braces_inserts_the_question() {
        let s = parse_with("O entrevistador pergunta: {?} Diga: {}", "Yes, I'm ready.", Some("Ready?")).unwrap();
        assert_eq!(
            s,
            vec![
                Native("O entrevistador pergunta:".into()),
                Target("Ready?".into()),
                Native("Diga:".into()),
                Target("Yes, I'm ready.".into())
            ]
        );
    }

    #[test]
    fn a_question_placeholder_without_a_question_is_rejected() {
        assert!(parse("Diga: {?} {}", "hello").is_err());
    }

    #[test]
    fn multibyte_native_text_survives_parsing() {
        let s = parse("Ação! Não é? {}", "Action").unwrap();
        assert_eq!(s[0], Native("Ação! Não é?".into()));
    }

    #[test]
    fn voiced_maps_each_spoken_part_to_the_piece_that_shows_it() {
        let t = |s: &str| Target(s.into());
        let n = |s: &str| Native(s.into());
        let shown = [n("A conexão falha."), n("Pergunta:"), t("Q?"), n("Diga:"), t("A.")];
        assert_eq!(voiced(&shown, &[t("Q?"), t("A.")]), [Some(2), Some(4)]);
        // A question only heard (from A2) has no written piece: its part lights nothing.
        assert_eq!(voiced(&[n("Ouça a pergunta."), t("A.")], &[t("Q?"), t("A.")]), [None, Some(1)]);
    }
}
