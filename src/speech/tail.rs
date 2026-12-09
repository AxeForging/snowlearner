//! The silence a voice engine leaves after its last word (#418). Kokoro ends
//! every line with about 0.4 s of it, and the mic only opened once that had
//! played, so a learner who answered as the voice stopped was not heard yet.
//! Only the end is trimmed, keeping a margin so the last sound fades out
//! whole. Nothing here touches a device.

/// Frames of this length decide what is sound (s).
const FRAME_S: f32 = 0.01;
/// Kept after the last sound so a soft final consonant is not clipped (s).
const MARGIN_S: f32 = 0.06;
/// A frame is sound when its RMS reaches this share of the loudest frame,
/// and never below `FLOOR`: low enough for a breathy "t" or "s".
const SHARE: f32 = 0.02;
const FLOOR: f32 = 0.002;

/// `samples` (mono at `rate` Hz) without the silence after the last sound,
/// but for `MARGIN_S`. A line with no sound at all is left as it is.
pub fn without_tail(samples: &[f32], rate: u32) -> &[f32] {
    let frame = ((rate as f32 * FRAME_S) as usize).max(1);
    let rms: Vec<f32> =
        samples.chunks(frame).map(|f| (f.iter().map(|s| s * s).sum::<f32>() / f.len() as f32).sqrt()).collect();
    let gate = (rms.iter().copied().fold(0.0, f32::max) * SHARE).max(FLOOR);
    let Some(last) = rms.iter().rposition(|&r| r >= gate) else {
        return samples;
    };
    let end = (last + 1) * frame + (rate as f32 * MARGIN_S) as usize;
    &samples[..end.min(samples.len())]
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 24_000;

    fn tone(seconds: f32, amp: f32) -> Vec<f32> {
        (0..(seconds * RATE as f32) as usize).map(|i| amp * (i as f32 * 0.07).sin()).collect()
    }

    fn secs(s: &[f32]) -> f32 {
        s.len() as f32 / RATE as f32
    }

    #[test]
    fn a_kokoro_line_loses_its_silent_tail_but_for_a_margin() {
        // 50 ms lead, 0.5 s of voice, 380 ms of silence: what Kokoro sends.
        let line = [tone(0.05, 0.0), tone(0.5, 0.4), tone(0.38, 0.0)].concat();
        let kept = without_tail(&line, RATE);
        assert!((secs(kept) - (0.55 + MARGIN_S)).abs() < 0.015, "kept {:.3} s", secs(kept));
        assert_eq!(kept, &line[..kept.len()], "only the end is cut");
    }

    #[test]
    fn a_soft_last_consonant_is_kept() {
        // "Fixed.": the final "t" at 4% of the vowel's level, then silence.
        let line = [tone(0.4, 0.5), tone(0.08, 0.02), tone(0.4, 0.0)].concat();
        assert!(secs(without_tail(&line, RATE)) >= 0.48 + MARGIN_S - 0.01);
    }

    #[test]
    fn a_line_without_tail_or_without_sound_is_left_whole() {
        let voice = tone(0.6, 0.4);
        assert_eq!(without_tail(&voice, RATE).len(), voice.len());
        let silence = tone(0.6, 0.0);
        assert_eq!(without_tail(&silence, RATE).len(), silence.len());
        assert!(without_tail(&[], RATE).is_empty());
    }
}
