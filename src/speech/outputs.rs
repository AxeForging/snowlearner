//! How loud each output is right now (#517): what the panel's lists of
//! outputs draw, so the learner sees which one is playing before picking it.
//!
//! One thread per output, so one that is slow or fails to open takes nothing
//! from the others, and one that gathers the levels. Only the peak leaves a
//! block of audio. Dropping [`OutputLevels`] closes every output.

use super::audio;
use super::loudness::SILENCE;
use super::trace;
use anyhow::{Result, bail};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

/// How often the levels are told: one bar of the wave.
const STEP: Duration = Duration::from_millis(70);
/// How often the system's default output is looked up: it may change.
const DEFAULT_CHECK: Duration = Duration::from_secs(1);
/// The loudest sample since the last look, 0 to 1, kept as its bits: positive
/// floats and their bits sort alike.
#[derive(Default)]
struct Peak {
    open: AtomicBool,
    loudest: AtomicU32,
}

impl Peak {
    fn hear(&self, block: &[f32]) {
        let peak = block.iter().fold(0.0f32, |m, s| m.max(s.abs())).min(1.0);
        self.loudest.fetch_max(peak.to_bits(), Ordering::SeqCst);
    }

    /// The peak, starting over; None while the output is not open.
    fn take(&self) -> Option<f32> {
        let loudest = f32::from_bits(self.loudest.swap(0, Ordering::SeqCst));
        self.open.load(Ordering::SeqCst).then_some(loudest)
    }
}

pub struct OutputLevels {
    stop: Arc<AtomicBool>,
    names: Vec<String>,
}

impl OutputLevels {
    /// Measures the outputs `names` until dropped. `notify` gets the level of
    /// each one open, by name, and the system default's under "".
    pub fn start(names: &[String], notify: impl Fn(Vec<(String, f32)>) + Send + 'static) -> OutputLevels {
        let stop = Arc::new(AtomicBool::new(false));
        let outputs: Vec<(String, Arc<Peak>)> = names.iter().map(|n| (n.clone(), Arc::new(Peak::default()))).collect();
        for (name, peak) in outputs.clone() {
            let stop = stop.clone();
            spawn(move || {
                if let Err(e) = measure(&name, &peak, &stop) {
                    trace::line(format_args!("outputs: cannot measure {name:?}: {e:#}"));
                }
                peak.open.store(false, Ordering::SeqCst);
            });
        }
        spawn({
            let stop = stop.clone();
            move || gather(&outputs, &stop, &notify)
        });
        OutputLevels { stop, names: names.to_vec() }
    }

    /// The outputs it was started with.
    pub fn names(&self) -> &[String] {
        &self.names
    }
}

impl Drop for OutputLevels {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

fn spawn(body: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name("output-levels".into()).spawn(body) {
        trace::line(format_args!("outputs: not measured: {e}"));
    }
}

/// Keeps the output `name` open and its peak up to date until told to stop.
fn measure(name: &str, peak: &Peak, stop: &AtomicBool) -> Result<()> {
    let source = audio::loopback(&cpal::default_host(), name)?;
    if source.output.name != name {
        bail!("it is gone"); // what came is the default, standing in for it
    }
    let (_stream, blocks) = audio::record(&source)?;
    peak.open.store(true, Ordering::SeqCst);
    while !stop.load(Ordering::SeqCst) {
        match blocks.recv_timeout(STEP) {
            Ok(Ok(block)) => peak.hear(&block),
            // Windows sends nothing at all while nothing plays.
            Err(RecvTimeoutError::Timeout) => {}
            Ok(Err(e)) if audio::passing(e.kind()) => {}
            Ok(Err(e)) => bail!("{e}"),
            Err(RecvTimeoutError::Disconnected) => bail!("the stream ended"),
        }
    }
    Ok(())
}

fn gather(outputs: &[(String, Arc<Peak>)], stop: &AtomicBool, notify: &impl Fn(Vec<(String, f32)>)) {
    let host = cpal::default_host();
    let default_now = || audio::output_to_hear(&host, "").map(|(_, o)| o.name).unwrap_or_default();
    let (mut default, mut checked) = (default_now(), Instant::now());
    let mut playing: Vec<String> = Vec::new();
    while !stop.load(Ordering::SeqCst) {
        std::thread::sleep(STEP);
        if checked.elapsed() >= DEFAULT_CHECK {
            (default, checked) = (default_now(), Instant::now());
        }
        let now = levels(outputs, &default);
        for (name, _) in now.iter().filter(|(n, l)| !n.is_empty() && *l > SILENCE) {
            if !playing.contains(name) {
                playing.push(name.clone());
            }
        }
        notify(now);
    }
    trace::line(format_args!("outputs: closed, sound seen on {playing:?}"));
}

/// Each open output's level, and the default's again under "".
fn levels(outputs: &[(String, Arc<Peak>)], default: &str) -> Vec<(String, f32)> {
    let mut now: Vec<(String, f32)> =
        outputs.iter().filter_map(|(name, peak)| Some((name.clone(), peak.take()?))).collect();
    if let Some((_, level)) = now.iter().find(|(name, _)| name == default).cloned() {
        now.push((String::new(), level));
    }
    now
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_peak_is_the_loudest_sample_since_the_last_look() {
        let p = Peak::default();
        assert_eq!(p.take(), None, "not open yet");
        p.open.store(true, Ordering::SeqCst);
        assert_eq!(p.take(), Some(0.0), "open and silent");
        p.hear(&[0.1, -0.6, 0.2]);
        p.hear(&[0.3]);
        assert_eq!(p.take(), Some(0.6));
        assert_eq!(p.take(), Some(0.0), "it starts over");
        p.hear(&[4.0]);
        assert_eq!(p.take(), Some(1.0));
        p.open.store(false, Ordering::SeqCst);
        assert_eq!(p.take(), None);
    }

    #[test]
    fn the_default_repeats_its_output_and_a_closed_one_has_no_level() {
        let outputs: Vec<(String, Arc<Peak>)> =
            ["System", "Music", "Broken"].map(|n| (n.to_string(), Arc::new(Peak::default()))).to_vec();
        outputs[0].1.open.store(true, Ordering::SeqCst);
        outputs[1].1.open.store(true, Ordering::SeqCst);
        outputs[0].1.hear(&[0.5]);
        let level = |n: &str, l: f32| (n.to_string(), l);
        assert_eq!(levels(&outputs, "System"), [level("System", 0.5), level("Music", 0.0), level("", 0.5)]);
        assert_eq!(levels(&outputs, "Broken"), [level("System", 0.0), level("Music", 0.0)]);
    }
}
