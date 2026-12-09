//! One timestamped line per step of the voice pipeline (spoken, mic opened,
//! loudness, what was heard), for finding out why an answer wasn't heard.
//! Only when stderr is not a terminal: the Windows log file
//! (`snowlearner config path`), a journal, or `2> speech.log`.

use std::io::IsTerminal;

pub fn line(msg: std::fmt::Arguments) {
    if !std::io::stderr().is_terminal() {
        eprintln!("{} {msg}", chrono::Local::now().format("%H:%M:%S%.3f"));
    }
}

/// The line `mic::record` leaves when the mic closes: how long it stayed open,
/// when speech began (#333) and whether it began before the mic opened (#380),
/// the loudest frame against the gate.
pub fn mic_closed(open_s: f32, onset: Option<f32>, cut_in: bool, peak: f32, gate: f32, speech: bool) -> String {
    let began = onset.map_or_else(|| "-".to_string(), |s| format!("{s:.1} s"));
    let began = if cut_in { format!("{began} (already under way when the mic opened)") } else { began };
    let speech = if speech { "yes" } else { "no" };
    let level = format!("peak level {peak:.4}, speech gate {gate:.4}, speech {speech}");
    format!("mic closed after {open_s:.1} s: began at {began}, {level}")
}

/// Where a spoken line's time went (#418): synthesis, the speaker starting,
/// the sound itself, and how long the speaker was held after the last sample.
#[cfg(feature = "audio")]
pub fn voice_played(synthesized: std::time::Duration, p: &super::audio::Played) -> String {
    let ms = |d: std::time::Duration| d.as_millis();
    format!(
        "voice: synthesized in {} ms, speaker started in {} ms, sound {:.1} s, held {} ms after it (device latency {} ms)",
        ms(synthesized),
        ms(p.start),
        p.sound.as_secs_f32(),
        ms(p.held),
        ms(p.latency)
    )
}

/// When the mic's first sound was captured (#418): how long the mic took to
/// start and, after a spoken line, how far that was from the voice falling
/// silent. Negative: the mic was already capturing the voice's last sound.
pub fn mic_first_sound(
    opening: std::time::Duration,
    voice_end: Option<std::time::Instant>,
    first: std::time::Instant,
) -> String {
    let opened = format!("mic capturing {} ms after it was asked for", opening.as_millis());
    match voice_end {
        Some(end) => {
            let gap = if first >= end {
                first.duration_since(end).as_millis() as i64
            } else {
                -(end.duration_since(first).as_millis() as i64)
            };
            format!("{opened}, {gap} ms after the voice fell silent")
        }
        None => opened,
    }
}

/// The line an orb click leaves (#419): what the press played, or why it
/// played nothing; `None` is a Ctrl+click, which opens the panel.
pub fn orb_pressed(played: Option<Result<crate::scene::vortex::OrbPress, crate::scene::vortex::Phase>>) -> String {
    use crate::scene::vortex::{OrbPress, Phase};
    let what = match played {
        None => "panel".to_string(),
        Some(Ok(OrbPress::Flare)) => "flare".to_string(),
        Some(Ok(OrbPress::Shatter(shell))) => format!("shatter (shell {shell:.2})"),
        Some(Err(Phase::Closing(_))) => "nothing (vortex closing)".to_string(),
        Some(Err(Phase::Closed)) => "nothing (paused)".to_string(),
        Some(Err(Phase::Opening(_))) => "nothing (vortex opening)".to_string(),
        Some(Err(Phase::Open)) => "nothing".to_string(),
    };
    format!("orb pressed: {what}")
}

/// The first line of a run: which version wrote the trace below it (#333).
pub fn started(version: &str) -> String {
    format!("snowlearner {version} started")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mic_line_says_when_speech_began_apart_from_how_long_the_mic_was_open() {
        let line = mic_closed(4.1, Some(1.32), false, 0.0812, 0.012, true);
        assert_eq!(line, "mic closed after 4.1 s: began at 1.3 s, peak level 0.0812, speech gate 0.0120, speech yes");
        let silent = mic_closed(6.3, None, false, 0.004, 0.012, false);
        assert_eq!(silent, "mic closed after 6.3 s: began at -, peak level 0.0040, speech gate 0.0120, speech no");
    }

    #[test]
    fn the_mic_line_says_when_the_answer_began_before_the_mic_opened() {
        let line = mic_closed(2.2, Some(0.26), true, 0.1274, 0.0696, true);
        assert_eq!(
            line,
            "mic closed after 2.2 s: began at 0.3 s (already under way when the mic opened), \
             peak level 0.1274, speech gate 0.0696, speech yes"
        );
    }

    #[test]
    fn the_orb_line_says_what_a_click_played() {
        use crate::scene::vortex::{OrbPress, Phase};
        assert_eq!(orb_pressed(Some(Ok(OrbPress::Flare))), "orb pressed: flare");
        assert_eq!(orb_pressed(Some(Ok(OrbPress::Shatter(0.624)))), "orb pressed: shatter (shell 0.62)");
        assert_eq!(orb_pressed(Some(Err(Phase::Closing(0.3)))), "orb pressed: nothing (vortex closing)");
        assert_eq!(orb_pressed(Some(Err(Phase::Closed))), "orb pressed: nothing (paused)");
        assert_eq!(orb_pressed(None), "orb pressed: panel");
    }

    #[cfg(feature = "audio")]
    #[test]
    fn the_voice_line_splits_where_a_spoken_line_spent_its_time() {
        use std::time::{Duration, Instant};
        let played = crate::speech::audio::Played {
            sound: Duration::from_millis(540),
            start: Duration::from_millis(85),
            latency: Duration::from_millis(30),
            held: Duration::from_millis(152),
            written: Instant::now(),
        };
        assert_eq!(
            voice_played(Duration::from_millis(412), &played),
            "voice: synthesized in 412 ms, speaker started in 85 ms, sound 0.5 s, held 152 ms after it \
             (device latency 30 ms)"
        );
    }

    #[test]
    fn the_first_sound_line_gives_the_gap_after_the_voice() {
        use std::time::{Duration, Instant};
        let end = Instant::now();
        let late = mic_first_sound(Duration::from_millis(48), Some(end), end + Duration::from_millis(73));
        assert_eq!(late, "mic capturing 48 ms after it was asked for, 73 ms after the voice fell silent");
        let early = mic_first_sound(Duration::from_millis(40), Some(end + Duration::from_millis(20)), end);
        assert_eq!(early, "mic capturing 40 ms after it was asked for, -20 ms after the voice fell silent");
        assert_eq!(mic_first_sound(Duration::from_millis(52), None, end), "mic capturing 52 ms after it was asked for");
    }

    #[test]
    fn a_run_starts_its_trace_with_the_version() {
        assert_eq!(started("0.1.77"), "snowlearner 0.1.77 started");
    }
}
