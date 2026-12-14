//! Ambient listening as the learner sees it (#462): which output is heard,
//! whether the sound leaves the machine and how much did, and what is wrong.
//! Pure: the app feeds it the events of `speech::ambient`.

use crate::lang::{Native, T};
use crate::scene::hud::AmbientSign;
use crate::speech::ambient::AmbientEvent;
use crate::speech::remote::Refusal;

#[derive(Debug, Clone, Default)]
pub struct AmbientState {
    /// The output being heard; None until it opens.
    device: Option<String>,
    /// The server the sound goes to, as the sign names it; None = local.
    server: Option<String>,
    sent_seconds: f32,
    problem: Option<Problem>,
}

#[derive(Debug, Clone, PartialEq)]
enum Problem {
    CannotHear,
    NoRecognizer,
    Refused(Refusal),
    ServerFailed,
}

impl AmbientState {
    /// Switched on: `server` names who hears it, None when it stays here.
    pub fn start(&mut self, server: Option<String>) {
        // What this session already sent still counts: a paid server charged for it.
        *self = AmbientState { server, sent_seconds: self.sent_seconds, ..Default::default() };
    }

    /// Takes an event in; returns the text heard, if it was one.
    pub fn event(&mut self, ev: AmbientEvent) -> Option<String> {
        self.problem = match ev {
            AmbientEvent::Listening { device } => {
                self.device = Some(device);
                None
            }
            AmbientEvent::CannotHear { .. } => Some(Problem::CannotHear),
            AmbientEvent::NoRecognizer => Some(Problem::NoRecognizer),
            AmbientEvent::Refused(why) => Some(Problem::Refused(why)),
            AmbientEvent::Failed { .. } => Some(Problem::ServerFailed),
            AmbientEvent::Sent { seconds } => {
                self.sent_seconds += seconds;
                None
            }
            AmbientEvent::Heard { text } => {
                self.problem = None;
                return Some(text);
            }
        };
        None
    }

    /// The sign that stays on screen while it is on.
    pub fn sign(&self, n: Native) -> AmbientSign {
        let first = match &self.problem {
            Some(Problem::CannotHear) => T::AmbientCannotHear.get(n).to_string(),
            Some(Problem::NoRecognizer) => T::AmbientNoModel.get(n).to_string(),
            Some(Problem::Refused(Refusal::KeyMissing)) => T::AmbientKeyMissing.get(n).to_string(),
            Some(Problem::Refused(Refusal::KeyRefused)) => T::AmbientKeyRefused.get(n).to_string(),
            Some(Problem::Refused(Refusal::Limited)) => T::AmbientLimited.get(n).to_string(),
            Some(Problem::ServerFailed) => T::AmbientFailed.get(n).to_string(),
            None => match &self.device {
                Some(device) => T::AmbientHearing.fill(n, &[&crate::app::menu::shorten(device, 28)]),
                None => T::AmbientOpening.get(n).to_string(),
            },
        };
        let minutes = (self.sent_seconds / 60.0).ceil() as u32;
        let leaves = self.server.as_ref().map(|s| T::AmbientSends.fill(n, &[s, &minutes]));
        AmbientSign { text: first, leaves, failing: self.problem.is_some() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::font;

    const N: Native = Native::PtBr;

    fn hearing(device: &str) -> AmbientEvent {
        AmbientEvent::Listening { device: device.into() }
    }

    #[test]
    fn the_sign_names_the_output_heard_and_follows_it_when_it_changes() {
        let mut a = AmbientState::default();
        a.start(None);
        assert_eq!(a.sign(N).text, T::AmbientOpening.get(N));
        a.event(hearing("Fuxi-H3"));
        assert!(a.sign(N).text.contains("Fuxi-H3"));
        a.event(hearing("Laptop"));
        let sign = a.sign(N);
        assert!(sign.text.contains("Laptop") && !sign.text.contains("Fuxi-H3"));
        assert_eq!(sign.leaves, None, "nothing leaves the machine");
    }

    #[test]
    fn with_a_server_the_sign_says_the_audio_leaves_and_how_many_minutes_went() {
        let mut a = AmbientState::default();
        a.start(Some("Groq".into()));
        a.event(hearing("Laptop"));
        assert_eq!(a.sign(N).leaves, Some(T::AmbientSends.fill(N, &[&"Groq", &0])));
        for _ in 0..5 {
            a.event(AmbientEvent::Sent { seconds: 25.0 });
        }
        assert_eq!(a.sign(N).leaves, Some(T::AmbientSends.fill(N, &[&"Groq", &3])), "2 min 5 s is in the third minute");
        a.start(Some("Groq".into()));
        assert!(a.sign(N).leaves.unwrap().contains('3'), "switching it off and on does not hide what was sent");
    }

    #[test]
    fn a_problem_is_said_until_it_works_again() {
        let mut a = AmbientState::default();
        a.start(None);
        a.event(hearing("Laptop"));
        for ev in [
            AmbientEvent::CannotHear { error: "gone".into() },
            AmbientEvent::NoRecognizer,
            AmbientEvent::Refused(Refusal::Limited),
            AmbientEvent::Failed { error: "timeout".into() },
        ] {
            assert_eq!(a.event(ev), None);
            assert!(a.sign(N).failing);
        }
        assert_eq!(a.event(AmbientEvent::Heard { text: "snow".into() }), Some("snow".into()));
        assert!(!a.sign(N).failing && a.sign(N).text.contains("Laptop"));
    }

    #[test]
    fn every_sign_fits_a_narrow_window_in_both_languages() {
        for n in Native::ALL {
            let mut a = AmbientState::default();
            a.start(Some("servidor OpenAI".into()));
            a.event(AmbientEvent::Sent { seconds: 36_000.0 });
            let mut signs = Vec::new();
            for ev in [
                hearing("Realtek Digital Output (Realtek High Definition Audio)"),
                AmbientEvent::CannotHear { error: String::new() },
                AmbientEvent::NoRecognizer,
                AmbientEvent::Failed { error: String::new() },
                AmbientEvent::Refused(Refusal::KeyMissing),
                AmbientEvent::Refused(Refusal::KeyRefused),
                AmbientEvent::Refused(Refusal::Limited),
            ] {
                a.event(ev);
                signs.push(a.sign(n));
            }
            for s in signs {
                for line in std::iter::once(&s.text).chain(&s.leaves) {
                    // Beside the in-scene orb of the smallest window (320 px).
                    assert!(font::text_width(line) <= 290, "{line:?} is {} px", font::text_width(line));
                    assert!(font::supports(line), "{line:?}");
                }
            }
        }
    }
}
