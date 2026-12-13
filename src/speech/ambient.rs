//! Ambient listening (#462): what the computer plays, turned into text until
//! it is switched off. Two threads: one records the output and cuts it at
//! pauses (`segment`), the other transcribes, so a slow recognizer never
//! costs audio. The speech model is an instance of its own: a lesson never
//! waits for the radio.
//!
//! Dropping an [`Ambient`] ends it: the device is closed and what was still
//! on its way is thrown away. The audio only ever lives in memory.

use super::remote::{Refusal, Remote, refusal};
use super::trace;
use super::transcriber::Transcriber;
use anyhow::Result;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::time::{Duration, Instant};

/// Threads whisper gets here: 25 s of speech in about 5 s (measured on a
/// Ryzen 7 2700), leaving the rest of the machine to the learner's work.
#[cfg(feature = "stt")]
const THREADS: i32 = 2;
/// Chunks waiting for the recognizer; past this it cannot keep up and the
/// newest is dropped, so what is heard never lags minutes behind.
const WAITING: usize = 2;
/// How often the threads look up from waiting.
const TICK: Duration = Duration::from_millis(200);
/// Silence kept after the app stops speaking: the speaker's own buffer.
#[cfg(feature = "audio")]
const HOLD_TAIL: Duration = Duration::from_millis(500);
/// How often the output listened to is checked: headphones come and go.
const DEVICE_CHECK: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq)]
pub struct AmbientSettings {
    /// The output listened to; "" = the system's default, wherever it goes.
    pub device: String,
    pub lang: String,
    pub model: PathBuf,
    /// The server the sound goes to; None = whisper.cpp in the app.
    pub remote: Option<Remote>,
}

impl AmbientSettings {
    pub fn from(s: &crate::config::settings::Settings, paths: &crate::config::paths::Paths) -> AmbientSettings {
        AmbientSettings {
            device: s.ambient_device.clone(),
            lang: s.learning.clone(),
            model: paths.model_file(&s.model),
            remote: s.remote_ambient(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum AmbientEvent {
    /// The output now being heard, by name.
    Listening {
        device: String,
    },
    /// The output cannot be heard; it is tried again every few seconds.
    CannotHear {
        error: String,
    },
    Heard {
        text: String,
    },
    /// This much audio left the machine.
    Sent {
        seconds: f32,
    },
    Refused(Refusal),
    /// The server did not answer, or the model did not work: that chunk is lost.
    Failed {
        error: String,
    },
    /// No speech model on disk (or in this build) and no server chosen.
    NoRecognizer,
}

pub struct Ambient {
    stop: Arc<AtomicBool>,
    hold: Arc<AtomicBool>,
}

impl Ambient {
    /// `held`: a lesson is running right now (see [`Ambient::hold`]).
    pub fn start(cfg: AmbientSettings, held: bool, notify: impl Fn(AmbientEvent) + Clone + Send + 'static) -> Ambient {
        let (stop, hold) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(held)));
        let ambient = Ambient { stop: stop.clone(), hold: hold.clone() };
        if cfg.remote.is_none() && !(cfg!(feature = "stt") && cfg.model.exists()) {
            notify(AmbientEvent::NoRecognizer);
            return ambient;
        }
        let (tx, rx) = sync_channel(WAITING);
        let threads = [
            spawn("ambient-capture", {
                let (device, gates, notify) = (cfg.device.clone(), Gates(stop.clone(), hold.clone()), notify.clone());
                move || capture(&device, &gates, &tx, &notify)
            }),
            spawn("ambient-words", move || {
                let leaves = cfg.remote.is_some();
                let mut pass = recognizer(cfg);
                transcribe(&rx, &Gates(stop, hold), leaves, &mut pass, &notify);
            }),
        ];
        for e in threads.into_iter().filter_map(Result::err) {
            trace::line(format_args!("ambient listening did not start: {e}"));
        }
        ambient
    }

    /// While on, what plays is not for us: a lesson is running or the app
    /// itself is speaking. Nothing is recorded and no chunk is transcribed.
    pub fn hold(&self, on: bool) {
        self.hold.store(on, Ordering::SeqCst);
    }
}

impl Drop for Ambient {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

fn spawn(name: &str, body: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    std::thread::Builder::new().name(name.into()).spawn(body).map(drop)
}

/// Switched off, and held back for now.
struct Gates(Arc<AtomicBool>, Arc<AtomicBool>);

impl Gates {
    fn stopped(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    fn held(&self) -> bool {
        self.1.load(Ordering::SeqCst)
    }
}

/// Sound to transcribe: mono, at the output's own rate.
struct Chunk {
    samples: Vec<f32>,
    rate: u32,
}

/// What one pass over a 16 kHz chunk gives. `None` as the chunk: nothing to
/// do for a while, the moment to free an idle model.
type Pass = Box<dyn FnMut(Option<&[f32]>) -> Result<String>>;

/// Turns chunks into text until switched off. A lesson holds it: the chunk
/// waits. `leaves`: the sound goes to a server, so how much is reported.
fn transcribe(rx: &Receiver<Chunk>, gates: &Gates, leaves: bool, pass: &mut Pass, notify: &impl Fn(AmbientEvent)) {
    loop {
        let chunk = match rx.recv_timeout(TICK) {
            Ok(chunk) => chunk,
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                if gates.stopped() {
                    return;
                }
                let _ = pass(None);
                continue;
            }
        };
        while gates.held() && !gates.stopped() {
            std::thread::sleep(TICK);
        }
        if gates.stopped() {
            return;
        }
        let samples = super::resample::resample(&chunk.samples, chunk.rate, super::resample::WHISPER_RATE);
        let (seconds, started) = (samples.len() as f32 / super::resample::WHISPER_RATE as f32, Instant::now());
        let heard = pass(Some(&samples));
        if gates.stopped() {
            return;
        }
        // How long, never what: the log is not a record of what played.
        let took = started.elapsed().as_secs_f32();
        match heard {
            Ok(text) => {
                trace::line(format_args!("ambient: {seconds:.1} s transcribed in {took:.1} s"));
                if leaves {
                    notify(AmbientEvent::Sent { seconds });
                }
                notify(AmbientEvent::Heard { text });
            }
            Err(e) => {
                trace::line(format_args!("ambient: {seconds:.1} s lost: {e:#}"));
                notify(match refusal(&e) {
                    Some(refusal) => AmbientEvent::Refused(refusal),
                    None => AmbientEvent::Failed { error: format!("{e:#}") },
                });
            }
        }
    }
}

/// The recognizer chosen for ambient listening.
fn recognizer(cfg: AmbientSettings) -> Pass {
    if let Some(server) = cfg.remote {
        trace::line(format_args!("ambient: what plays goes to {}", server.endpoint()));
        return Box::new(move |samples| samples.map_or(Ok(String::new()), |s| server.pass(s, &cfg.lang, None)));
    }
    #[cfg(feature = "stt")]
    {
        use super::resident::{Resident, SPEECH_MODEL_IDLE};
        use super::stt::Recognizer;
        let mut model = Resident::<Recognizer>::new(SPEECH_MODEL_IDLE, Instant::now());
        Box::new(move |samples| {
            let Some(samples) = samples else {
                model.release_if_idle(Instant::now());
                return Ok(String::new());
            };
            let pass = super::bench::Pass { threads: THREADS, audio_ctx: 0 };
            model.get_or_load(&cfg.model, Instant::now(), Recognizer::load)?.transcribe_as(samples, &cfg.lang, pass)
        })
    }
    #[cfg(not(feature = "stt"))]
    Box::new(|_| anyhow::bail!("built without speech recognition"))
}

/// Records the output until switched off, opening it again whenever it
/// changes or fails.
fn capture(device: &str, gates: &Gates, tx: &SyncSender<Chunk>, notify: &impl Fn(AmbientEvent)) {
    // Said once, however many times it is tried: the log is not for repeating it.
    let mut said = String::new();
    while !gates.stopped() {
        let opened = Instant::now();
        if let Err(e) = record(device, gates, tx, notify) {
            let error = format!("{e:#}");
            if error != said || opened.elapsed() > 5 * DEVICE_CHECK {
                trace::line(format_args!("ambient: cannot hear the output: {error}"));
                said = error.clone();
            }
            notify(AmbientEvent::CannotHear { error });
            let until = Instant::now() + DEVICE_CHECK;
            while Instant::now() < until && !gates.stopped() {
                std::thread::sleep(TICK);
            }
        }
    }
    trace::line(format_args!("ambient: off"));
}

#[cfg(any(feature = "audio", test))]
fn send(tx: &SyncSender<Chunk>, samples: Option<Vec<f32>>, rate: u32) {
    if let Some(samples) = samples
        && let Err(std::sync::mpsc::TrySendError::Full(lost)) = tx.try_send(Chunk { samples, rate })
    {
        let seconds = lost.samples.len() as f32 / rate as f32;
        trace::line(format_args!("ambient: the recognizer cannot keep up, {seconds:.1} s lost"));
    }
}

#[cfg(not(feature = "audio"))]
fn record(_: &str, _: &Gates, _: &SyncSender<Chunk>, _: &impl Fn(AmbientEvent)) -> Result<()> {
    anyhow::bail!("built without audio")
}

/// Listens to one output until it is no longer the one to hear (Ok), it
/// fails (Err) or ambient listening is switched off (Ok).
#[cfg(feature = "audio")]
fn record(device: &str, gates: &Gates, tx: &SyncSender<Chunk>, notify: &impl Fn(AmbientEvent)) -> Result<()> {
    use super::audio::{self, Loopback};
    use super::segment::Segmenter;
    use anyhow::{anyhow, bail};
    use cpal::traits::{DeviceTrait, StreamTrait};
    use std::sync::mpsc;

    let host = cpal::default_host();
    let Loopback { output, device: source, config: supported } = audio::loopback(&host, device)?;
    let (rate, channels) = (supported.sample_rate(), supported.channels());
    let (block_tx, blocks) = mpsc::channel::<Result<Vec<f32>, cpal::Error>>();
    fn build<T>(
        source: &cpal::Device,
        config: cpal::StreamConfig,
        tx: mpsc::Sender<Result<Vec<f32>, cpal::Error>>,
    ) -> Result<cpal::Stream, cpal::Error>
    where
        T: cpal::SizedSample + Send + 'static,
        f32: cpal::FromSample<T>,
    {
        let failed = tx.clone();
        source.build_input_stream(
            config,
            move |data: &[T], _: &_| drop(tx.send(Ok(audio::to_f32(data)))),
            move |e| drop(failed.send(Err(e))),
            None,
        )
    }
    let stream = audio::open_stream(supported.config(), true, |config: cpal::StreamConfig| {
        audio::by_sample_type!(supported.sample_format(), T => build::<T>(&source, config, block_tx.clone()),
            _ => Err(cpal::Error::new(cpal::ErrorKind::UnsupportedConfig)))
    })
    .map_err(|e| anyhow!("opening {:?}: {e}", output.name))?;
    stream.play().map_err(|e| anyhow!("listening to {:?}: {e}", output.name))?;
    trace::line(format_args!("ambient: listening to {:?} ({rate} Hz, {channels} ch)", output.name));
    notify(AmbientEvent::Listening { device: output.name.clone() });

    let mut segments = Segmenter::new(rate);
    let quiet = vec![0.0; (rate as f32 * TICK.as_secs_f32()) as usize];
    let mut checked = Instant::now();
    let mut held_at: Option<Instant> = None;
    while !gates.stopped() {
        let block = match blocks.recv_timeout(TICK) {
            Ok(Ok(block)) => super::resample::to_mono(&block, channels),
            // Windows sends nothing at all while nothing plays.
            Err(RecvTimeoutError::Timeout) => quiet.clone(),
            Ok(Err(e)) if passing(e.kind()) => continue,
            Ok(Err(e)) => bail!("{e}"),
            Err(RecvTimeoutError::Disconnected) => bail!("the stream ended"),
        };
        if gates.held() {
            if held_at.is_none() {
                send(tx, segments.cut(), rate);
            }
            held_at = Some(Instant::now());
        } else if held_at.is_none_or(|t| t.elapsed() >= HOLD_TAIL) {
            held_at = None;
            for chunk in segments.feed(&block) {
                send(tx, Some(chunk), rate);
            }
        }
        if checked.elapsed() >= DEVICE_CHECK {
            checked = Instant::now();
            if audio::output_to_hear(&host, device)?.1 != output {
                send(tx, segments.cut(), rate);
                return Ok(());
            }
        }
    }
    Ok(())
}

/// Stream news that takes nothing away: a glitch, or the system moving the
/// stream to a new default output (the device check opens it again).
#[cfg(feature = "audio")]
fn passing(kind: cpal::ErrorKind) -> bool {
    use cpal::ErrorKind::{DeviceChanged, RealtimeDenied, Xrun};
    matches!(kind, DeviceChanged | RealtimeDenied | Xrun)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn chunk(seconds: f32) -> Chunk {
        Chunk { samples: vec![0.1; (seconds * 48_000.0) as usize], rate: 48_000 }
    }

    /// Runs the transcribing half over a fake recognizer.
    fn start(
        mut pass: impl FnMut(&[f32]) -> Result<String> + Send + 'static,
    ) -> (SyncSender<Chunk>, Ambient, mpsc::Receiver<AmbientEvent>) {
        let (stop, hold) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let ambient = Ambient { stop: stop.clone(), hold: hold.clone() };
        let (tx, rx) = sync_channel(WAITING);
        let (events, heard) = mpsc::channel();
        spawn("test", move || {
            let mut pass: Pass = Box::new(move |s| s.map_or(Ok(String::new()), &mut pass));
            transcribe(&rx, &Gates(stop, hold), true, &mut pass, &|e| drop(events.send(e)));
        })
        .unwrap();
        (tx, ambient, heard)
    }

    const SOON: Duration = Duration::from_secs(5);

    #[test]
    fn each_chunk_reaches_the_recognizer_at_its_own_rate_and_comes_back_as_text() {
        let (tx, _ambient, heard) = start(|s| Ok(format!("{} samples", s.len())));
        tx.send(chunk(2.0)).unwrap();
        assert_eq!(heard.recv_timeout(SOON).unwrap(), AmbientEvent::Sent { seconds: 2.0 });
        assert_eq!(heard.recv_timeout(SOON).unwrap(), AmbientEvent::Heard { text: "32000 samples".into() });
    }

    #[test]
    fn a_lesson_holds_the_chunk_and_it_is_transcribed_afterwards() {
        let (tx, ambient, heard) = start(|_| Ok("the bridge".into()));
        ambient.hold(true);
        tx.send(chunk(1.0)).unwrap();
        assert!(heard.recv_timeout(Duration::from_millis(700)).is_err(), "nothing while the lesson runs");
        ambient.hold(false);
        assert_eq!(heard.recv_timeout(SOON).unwrap(), AmbientEvent::Sent { seconds: 1.0 });
    }

    #[test]
    fn a_server_that_fails_loses_that_chunk_and_the_next_one_is_heard() {
        let mut calls = 0;
        let (tx, _ambient, heard) = start(move |_| {
            calls += 1;
            match calls {
                1 => Err(anyhow::anyhow!("speech server did not answer")),
                2 => Err(anyhow::Error::new(Refusal::Limited).context("HTTP 429")),
                _ => Ok("snow".into()),
            }
        });
        tx.send(chunk(1.0)).unwrap();
        assert!(matches!(heard.recv_timeout(SOON).unwrap(), AmbientEvent::Failed { .. }));
        tx.send(chunk(1.0)).unwrap();
        assert_eq!(heard.recv_timeout(SOON).unwrap(), AmbientEvent::Refused(Refusal::Limited), "once, not in a loop");
        tx.send(chunk(1.0)).unwrap();
        assert!(matches!(heard.recv_timeout(SOON).unwrap(), AmbientEvent::Sent { .. }));
    }

    #[test]
    fn switched_off_nothing_waiting_is_transcribed() {
        let (asked, passes) = mpsc::channel();
        let (tx, ambient, heard) = start(move |_| {
            asked.send(()).unwrap();
            Ok("late".into())
        });
        ambient.hold(true);
        tx.send(chunk(1.0)).unwrap();
        std::thread::sleep(TICK);
        drop(ambient);
        assert!(matches!(heard.recv_timeout(SOON), Err(RecvTimeoutError::Disconnected)), "the thread ended, silent");
        assert!(passes.try_recv().is_err(), "and the recognizer was never asked");
    }

    #[test]
    fn a_recognizer_that_cannot_keep_up_drops_the_newest_chunk() {
        let (tx, rx) = sync_channel(WAITING);
        for seconds in [1.0, 2.0, 3.0] {
            send(&tx, Some(chunk(seconds).samples), 48_000);
        }
        let waiting: Vec<f32> = rx.try_iter().map(|c| c.samples.len() as f32 / 48_000.0).collect();
        assert_eq!(waiting, [1.0, 2.0]);
    }

    #[test]
    fn without_a_model_or_a_server_it_says_so_and_opens_nothing() {
        let (events, heard) = mpsc::channel();
        let cfg = AmbientSettings {
            device: String::new(),
            lang: "en".into(),
            model: "/nope/ggml-base.bin".into(),
            remote: None,
        };
        let _ambient = Ambient::start(cfg, false, move |e| drop(events.send(e)));
        assert_eq!(heard.recv_timeout(SOON).unwrap(), AmbientEvent::NoRecognizer);
        assert!(matches!(heard.recv_timeout(SOON), Err(RecvTimeoutError::Disconnected)), "no thread was left behind");
    }
}
