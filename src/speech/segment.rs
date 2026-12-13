//! Cuts a sound that never ends (the radio, #462) into chunks to transcribe.
//! Pure: samples in, chunks out, no device and no clock. `endpoint` is the
//! other listener: it waits for one answer and stops; this one keeps going.
//!
//! Whisper works on 30 s windows and costs about the same however little of
//! one is used, so chunks are long and end at a pause. Silence is never
//! handed over: it costs a pass and whisper invents words for it.

/// Frame the loudness is measured on.
const FRAME_S: f32 = 0.02;
/// Below this nothing plays, whatever came before.
const SILENCE: f32 = 0.000_5;
/// A frame this much quieter than the loud ones is a pause.
const PAUSE_RATIO: f32 = 0.08;
/// How long the level takes to forget a loud passage (per frame).
const LOUD_DECAY: f32 = 0.999;
/// A pause between words or sentences.
const PAUSE_S: f32 = 0.3;
/// From this length on, the next pause ends the chunk.
const TARGET_S: f32 = 15.0;
/// Nothing for this long ends the chunk, however short it is.
const ENDED_S: f32 = 3.0;
/// The longest chunk: what fits whisper's window after its lead-in. Speech
/// over music never pauses, so there the quietest moment is the cut.
pub const MAX_S: f32 = 28.0;
/// Less sound than this is a click or a notification, not speech.
const MIN_SOUND_S: f32 = 0.6;
/// Silence kept before the first sound and after the last one.
const MARGIN_S: f32 = 0.2;

pub struct Segmenter {
    frame: usize,
    /// Samples not yet in a whole frame.
    partial: Vec<f32>,
    samples: Vec<f32>,
    /// Loudness of each frame of `samples`.
    levels: Vec<f32>,
    loud: f32,
    /// Frames in a row that were a pause, up to now.
    quiet_run: usize,
    /// Frames of `samples` with sound in them.
    sounding: usize,
}

impl Segmenter {
    /// `rate`: samples per second of the mono sound fed.
    pub fn new(rate: u32) -> Segmenter {
        Segmenter {
            frame: ((rate as f32 * FRAME_S) as usize).max(1),
            partial: Vec::new(),
            samples: Vec::new(),
            levels: Vec::new(),
            loud: 0.0,
            quiet_run: 0,
            sounding: 0,
        }
    }

    /// Takes the next samples; returns the chunks they complete.
    pub fn feed(&mut self, mono: &[f32]) -> Vec<Vec<f32>> {
        let mut out = Vec::new();
        self.partial.extend_from_slice(mono);
        let whole = self.partial.len() / self.frame * self.frame;
        let frames: Vec<f32> = self.partial.drain(..whole).collect();
        for frame in frames.chunks_exact(self.frame) {
            out.extend(self.frame(frame));
        }
        out
    }

    /// Ends the chunk here (a lesson starts): what was heard so far, if it is enough.
    pub fn cut(&mut self) -> Option<Vec<f32>> {
        self.partial.clear();
        self.take(self.levels.len())
    }

    fn frame(&mut self, frame: &[f32]) -> Option<Vec<f32>> {
        let level = (frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32).sqrt();
        self.loud = (self.loud * LOUD_DECAY).max(level);
        let pause = level < SILENCE.max(self.loud * PAUSE_RATIO);
        self.samples.extend_from_slice(frame);
        self.levels.push(level);
        if pause {
            self.quiet_run += 1;
        } else {
            self.quiet_run = 0;
            self.sounding += 1;
        }
        if self.sounding == 0 {
            // Nothing yet: keep only the margin before the first sound.
            self.drop_front(self.levels.len().saturating_sub(frames(MARGIN_S)));
            return None;
        }
        let quiet = self.quiet_run;
        let ended = quiet >= frames(ENDED_S);
        let paused = quiet >= frames(PAUSE_S) && self.levels.len() >= frames(TARGET_S);
        if ended || paused {
            return self.take(self.levels.len());
        }
        if self.levels.len() >= frames(MAX_S) {
            return self.take(self.quietest());
        }
        None
    }

    /// The quietest moment of the second half of a chunk with no pause.
    fn quietest(&self) -> usize {
        let span = frames(MARGIN_S);
        let sums = self.levels.windows(span).map(|w| w.iter().sum::<f32>());
        let start = self.levels.len() / 2;
        let best = sums.enumerate().skip(start).min_by(|a, b| a.1.total_cmp(&b.1));
        best.map_or(self.levels.len(), |(i, _)| i + span / 2)
    }

    /// Takes the first `n` frames as a chunk, its trailing silence trimmed;
    /// what follows begins the next one. None when there is too little sound.
    fn take(&mut self, n: usize) -> Option<Vec<f32>> {
        let quiet = SILENCE.max(self.loud * PAUSE_RATIO);
        let sounding = self.levels[..n].iter().filter(|l| **l >= quiet).count();
        let last = self.levels[..n].iter().rposition(|l| *l >= quiet).map_or(0, |i| i + 1);
        let end = (last + frames(MARGIN_S)).min(n);
        let chunk = self.samples[..end * self.frame].to_vec();
        self.drop_front(n);
        self.sounding = self.levels.iter().filter(|l| **l >= quiet).count();
        self.quiet_run = self.quiet_run.min(self.levels.len());
        (sounding >= frames(MIN_SOUND_S)).then_some(chunk)
    }

    fn drop_front(&mut self, n: usize) {
        self.levels.drain(..n);
        self.samples.drain(..n * self.frame);
    }
}

/// Seconds as whole frames.
fn frames(seconds: f32) -> usize {
    (seconds / FRAME_S).round() as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 16_000;

    /// `seconds` of a tone at `level` (its loudness, not its peak).
    fn tone(seconds: f32, level: f32) -> Vec<f32> {
        let n = (seconds * RATE as f32) as usize;
        (0..n).map(|i| (i as f32 * 0.2).sin() * level * std::f32::consts::SQRT_2).collect()
    }

    fn silence(seconds: f32) -> Vec<f32> {
        vec![0.0; (seconds * RATE as f32) as usize]
    }

    fn seconds(chunk: &[f32]) -> f32 {
        chunk.len() as f32 / RATE as f32
    }

    /// Feeds it the way a device does, in small blocks of an odd size.
    fn feed(s: &mut Segmenter, samples: &[f32]) -> Vec<Vec<f32>> {
        samples.chunks(441).flat_map(|b| s.feed(b)).collect()
    }

    #[test]
    fn silence_never_becomes_a_chunk_nor_piles_up() {
        let mut s = Segmenter::new(RATE);
        assert!(feed(&mut s, &silence(120.0)).is_empty());
        assert!(s.samples.len() <= RATE as usize, "two quiet minutes are not kept in memory");
        assert_eq!(s.cut(), None);
    }

    #[test]
    fn sentences_are_joined_until_the_chunk_is_worth_a_pass_and_cut_at_the_pause() {
        let mut s = Segmenter::new(RATE);
        let mut out = Vec::new();
        for _ in 0..6 {
            out.extend(feed(&mut s, &[tone(4.0, 0.1), silence(0.5)].concat()));
        }
        assert_eq!(out.len(), 1, "four sentences make one chunk, the other two wait");
        let s4 = seconds(&out[0]);
        assert!((17.5..18.1).contains(&s4), "ends at the fourth pause, not inside a sentence: {s4}");
    }

    #[test]
    fn the_last_sentence_comes_out_when_the_sound_stops() {
        let mut s = Segmenter::new(RATE);
        assert!(feed(&mut s, &[silence(5.0), tone(2.0, 0.1), silence(2.5)].concat()).is_empty());
        let out = feed(&mut s, &silence(1.0));
        assert_eq!(out.len(), 1);
        let long = seconds(&out[0]);
        assert!((2.2..2.6).contains(&long), "the silence around it is left out: {long}");
        assert!(feed(&mut s, &silence(30.0)).is_empty(), "and it comes out once");
    }

    #[test]
    fn speech_over_music_is_cut_at_its_quietest_moment_before_whispers_window_ends() {
        let mut s = Segmenter::new(RATE);
        let mut out = Vec::new();
        // Never a pause: the music stays at a third of the voice.
        for _ in 0..10 {
            out.extend(feed(&mut s, &[tone(6.0, 0.1), tone(0.5, 0.033)].concat()));
        }
        assert!(out.len() >= 2, "{}", out.len());
        for c in &out {
            assert!(seconds(c) <= MAX_S, "{}", seconds(c));
            let tail = &c[c.len() - 800..];
            let level = (tail.iter().map(|s| s * s).sum::<f32>() / 800.0).sqrt();
            assert!(level < 0.06, "cut in the quiet half second, not in the voice: {level}");
        }
    }

    #[test]
    fn no_sound_is_lost_between_two_chunks() {
        let mut s = Segmenter::new(RATE);
        let mut out = feed(&mut s, &tone(60.0, 0.1));
        out.extend(s.cut());
        let total: f32 = out.iter().map(|c| seconds(c)).sum();
        assert!((59.9..=60.0).contains(&total), "{total}");
    }

    #[test]
    fn a_click_or_a_notification_is_not_speech() {
        let mut s = Segmenter::new(RATE);
        assert!(feed(&mut s, &[tone(0.3, 0.3), silence(10.0)].concat()).is_empty());
    }

    #[test]
    fn a_quiet_player_is_heard_as_well_as_a_loud_one() {
        for level in [0.003, 0.3] {
            let mut s = Segmenter::new(RATE);
            let out = feed(&mut s, &[tone(5.0, level), silence(4.0)].concat());
            assert_eq!(out.len(), 1, "level {level}");
        }
    }

    #[test]
    fn a_lesson_starting_hands_over_what_was_heard_so_far() {
        let mut s = Segmenter::new(RATE);
        assert!(feed(&mut s, &tone(5.0, 0.1)).is_empty());
        let long = s.cut().map(|c| seconds(&c)).unwrap();
        assert!((4.9..=5.0).contains(&long), "{long}");
        assert_eq!(s.cut(), None, "nothing twice");
    }
}
