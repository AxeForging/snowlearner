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
/// when speech began (#333), the loudest frame against the gate.
pub fn mic_closed(open_s: f32, onset: Option<f32>, peak: f32, gate: f32, speech: bool) -> String {
    let began = onset.map_or_else(|| "-".to_string(), |s| format!("{s:.1} s"));
    let speech = if speech { "yes" } else { "no" };
    let level = format!("peak level {peak:.4}, speech gate {gate:.4}, speech {speech}");
    format!("mic closed after {open_s:.1} s: began at {began}, {level}")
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
        let line = mic_closed(4.1, Some(1.32), 0.0812, 0.012, true);
        assert_eq!(line, "mic closed after 4.1 s: began at 1.3 s, peak level 0.0812, speech gate 0.0120, speech yes");
        let silent = mic_closed(6.3, None, 0.004, 0.012, false);
        assert_eq!(silent, "mic closed after 6.3 s: began at -, peak level 0.0040, speech gate 0.0120, speech no");
    }

    #[test]
    fn a_run_starts_its_trace_with_the_version() {
        assert_eq!(started("0.1.77"), "snowlearner 0.1.77 started");
    }
}
