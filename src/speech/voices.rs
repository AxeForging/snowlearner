//! Which engine reads the lessons aloud:
//! - `system`: the OS voices (see `tts.rs`),
//! - `http`: any OpenAI-compatible speech server — Kokoro-FastAPI, etc. —
//!   `POST {url}/audio/speech` returning WAV, played on the chosen speaker,
//! - `command`: your own command (Piper, a script…), run without a shell.

use super::loudness::Reference;
use super::tts::{Speed, Tts, command_no_window, locale};
use crate::lang::text::{kokoro_language, language_name};
use crate::lang::{Native, T};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::process::Stdio;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum TtsEngine {
    #[default]
    System,
    Http,
    Command,
}

/// Kokoro voice ids start with a language letter: a/b English, e Spanish, p pt-BR…
const KOKORO_PREFIX: &[(&str, &[char])] =
    &[("en", &['a', 'b']), ("es", &['e']), ("pt", &['p']), ("fr", &['f']), ("it", &['i']), ("ja", &['j'])];

/// What a Kokoro voice id says about itself: `bf_emma` is British English
/// (b), female (f), Emma. The letters are Kokoro's own naming scheme.
#[derive(Debug, Clone, PartialEq)]
pub struct KokoroVoice {
    id: String,
    name: String,
    female: bool,
    /// Kokoro's language letter (`a` American English, `p` pt-BR…).
    letter: char,
    /// `v0` voices: the first model's version of a voice.
    old: bool,
}

/// Reads a Kokoro voice id; None for anything outside its naming scheme
/// (system voices, mixes like `af_heart+af_bella`), which stay as they are.
pub fn kokoro_voice(id: &str) -> Option<KokoroVoice> {
    let mut chars = id.chars();
    let (lang, gender, sep) = (chars.next()?, chars.next()?, chars.next()?);
    let rest: String = chars.collect();
    if sep != '_' || rest.is_empty() || !rest.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let female = match gender {
        'f' => true,
        'm' => false,
        _ => return None,
    };
    kokoro_language(Native::PtBr, lang)?;
    let (old, bare) = match rest.strip_prefix("v0") {
        Some(n) if !n.is_empty() => (true, n.to_string()),
        _ => (false, rest),
    };
    let mut name = bare.clone();
    name[..1].make_ascii_uppercase();
    Some(KokoroVoice { id: id.to_string(), name, female, letter: lang, old })
}

impl KokoroVoice {
    /// For the panel row: `Heart · EUA`, `Isabella v0 · RU`, `Dora`.
    pub fn short(&self, native: Native) -> String {
        let v0 = if self.old { " v0" } else { "" };
        let (_, region) = kokoro_language(native, self.letter).unwrap_or_default();
        match region {
            Some(r) => format!("{}{v0} · {r}", self.name),
            None => format!("{}{v0}", self.name),
        }
    }

    /// `Emma: voz feminina, inglês britânico (bf_emma)` / `Emma: female voice, British English (bf_emma)`.
    pub fn describe(&self, native: Native) -> String {
        let gender = if self.female { T::VoiceFemale } else { T::VoiceMale }.get(native);
        let old = if self.old { T::VoiceOld.get(native) } else { "" };
        let (language, _) = kokoro_language(native, self.letter).unwrap_or_default();
        format!("{}: {gender}, {language}{old} ({})", self.name, self.id)
    }
}

/// A line to try a voice with, in its own language.
pub fn sample_text(lang: &str) -> &'static str {
    match lang.split(['-', '_']).next().unwrap_or(lang).to_ascii_lowercase().as_str() {
        "pt" => "Olá! Esta é a voz em português.",
        "es" => "¡Hola! Esta es la voz en español.",
        "nl" => "Hallo! Dit is de Nederlandse stem.",
        _ => "Hello! This is the English voice.",
    }
}

/// Sensible Kokoro voice when none is configured; None for a language Kokoro
/// has no voice in (Dutch), which no voice of another language reads (#587).
pub fn kokoro_default(lang: &str) -> Option<&'static str> {
    match locale(lang).split('-').next().unwrap_or("") {
        "en" => Some("af_heart"),
        "pt" => Some("pf_dora"),
        "es" => Some("ef_dora"),
        "fr" => Some("ff_siwis"),
        "it" => Some("if_sara"),
        _ => None,
    }
}

/// Kokoro's language letters for `lang`; none for a language it has no voice in.
fn kokoro_letters(lang: &str) -> &'static [char] {
    let base = locale(lang).split('-').next().unwrap_or("").to_string();
    KOKORO_PREFIX.iter().find(|(l, _)| *l == base).map_or(&[], |(_, letters)| letters)
}

/// Keeps voices whose Kokoro prefix matches `lang` (none for a language Kokoro
/// lacks); lists without the Kokoro naming scheme are returned untouched.
pub fn filter_kokoro(voices: Vec<String>, lang: &str) -> Vec<String> {
    let kokoro_style = voices.iter().all(|v| v.len() > 3 && v.as_bytes()[2] == b'_');
    if !kokoro_style {
        return voices;
    }
    let letters = kokoro_letters(lang);
    voices.into_iter().filter(|v| v.chars().next().is_some_and(|c| letters.contains(&c))).collect()
}

/// A line the engine has no voice for in its language (#587): it goes unread,
/// and the lesson goes on in text, instead of a voice of another language reading it.
#[derive(Debug)]
pub struct NoVoice {
    pub lang: String,
}

impl std::fmt::Display for NoVoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "no voice for {:?} in this voice engine", self.lang)
    }
}

impl std::error::Error for NoVoice {}

/// A line that could not be read, told to the learner: a missing voice in
/// their own words, anything else as the engine said it.
pub fn told(e: &anyhow::Error, native: Native) -> String {
    match e.downcast_ref::<NoVoice>() {
        Some(n) => T::NoVoiceFor.fill(native, &[&language_name(native, &n.lang)]),
        None => format!("{e:#}"),
    }
}

/// Parses `GET /audio/voices`: `{"voices": [...]}` or a plain array.
pub fn parse_voice_list(body: &str) -> Result<Vec<String>> {
    let v: serde_json::Value = serde_json::from_str(body).context("voices response is not JSON")?;
    let arr = v.get("voices").unwrap_or(&v).as_array().context("voices response has no list")?;
    Ok(arr
        .iter()
        .filter_map(|x| {
            x.as_str().map(str::to_string).or_else(|| x.get("id").and_then(|i| i.as_str()).map(str::to_string))
        })
        .collect())
}

/// Splits a command template into argv, honouring quotes — never via a shell.
pub fn split_template(t: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut has = false;
    for c in t.chars() {
        match (quote, c) {
            (None, '"' | '\'') => {
                quote = Some(c);
                has = true;
            }
            (Some(q), c) if c == q => quote = None,
            (None, c) if c.is_whitespace() => {
                if has {
                    args.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            (_, c) => {
                cur.push(c);
                has = true;
            }
        }
    }
    if has {
        args.push(cur);
    }
    args
}

/// Fills `{text}` `{lang}` `{voice}` `{out}` in each argument (as whole values, so
/// the text can never inject extra arguments).
pub fn fill(args: &[String], text: &str, lang: &str, voice: &str, out: &str) -> Vec<String> {
    args.iter()
        .map(|a| a.replace("{text}", text).replace("{lang}", lang).replace("{voice}", voice).replace("{out}", out))
        .collect()
}

pub struct Http {
    pub url: String,
    pub model: String,
}

impl Http {
    fn base(&self) -> String {
        self.url.trim_end_matches('/').to_string()
    }

    /// Asks the server for WAV audio of `text`.
    pub fn synthesize(&self, text: &str, lang: &str, voice: &str, speed: Speed) -> Result<Vec<u8>> {
        let voice = match (voice, kokoro_default(lang)) {
            ("", Some(default)) => default,
            ("", None) => return Err(NoVoice { lang: lang.to_string() }.into()),
            (chosen, _) if kokoro_voice(chosen).is_some_and(|k| !kokoro_letters(lang).contains(&k.letter)) => {
                return Err(NoVoice { lang: lang.to_string() }.into());
            }
            (chosen, _) => chosen,
        };
        let body = serde_json::json!({
            "model": self.model,
            "input": text,
            "voice": voice,
            "response_format": "wav",
            "speed": kokoro_speed(speed),
        });
        let url = format!("{}/audio/speech", self.base());
        let mut resp =
            with_agents(&url, |a| a.post(&url).header("Content-Type", "application/json").send(body.to_string()))
                .with_context(|| format!("TTS server at {url} did not answer — is it running?"))?;
        let bytes = resp.body_mut().with_config().limit(50_000_000).read_to_vec()?;
        if bytes.is_empty() {
            bail!("TTS server at {url} answered with no audio for voice {voice:?} — its log says why");
        }
        Ok(bytes)
    }

    pub fn voices(&self, lang: &str) -> Result<Vec<String>> {
        let url = format!("{}/audio/voices", self.base());
        let mut resp = with_agents(&url, |a| a.get(&url).call()).with_context(|| format!("listing voices at {url}"))?;
        let body = resp.body_mut().read_to_string()?;
        Ok(filter_kokoro(parse_voice_list(&body)?, lang))
    }
}

/// Kokoro slows down by stretching phonemes; below this it sounds choppy
/// (listened on a real server: 0.85 and 0.7 choppy, 0.88 and up clean).
const KOKORO_SLOWEST: f64 = 0.88;

fn kokoro_speed(speed: Speed) -> f64 {
    match speed {
        Speed::Normal => 1.0,
        Speed::Slow => 0.94,
        Speed::Slower => KOKORO_SLOWEST,
    }
}

/// Longest wait for a TTS server to accept the connection; ureq alone waits
/// for the OS timeout (21 s on Windows) on each address that never answers.
const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// `localhost` resolves to `::1` first, but local TTS servers (Docker, WSL)
/// often listen on IPv4 only, and on Windows `::1` then hangs for 21 s
/// instead of refusing. Such URLs try IPv4 first.
pub(crate) fn ipv4_first(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split('/').next().unwrap_or(rest);
    let host = authority.rsplit_once(':').map_or(authority, |(h, _)| h);
    host.eq_ignore_ascii_case("localhost")
}

/// Sends through shared agents (they keep connections open between lines),
/// moving to the next one only when connecting failed, so a server on IPv6
/// loopback alone still answers after the IPv4 try.
fn with_agents<T>(url: &str, mut send: impl FnMut(&ureq::Agent) -> Result<T, ureq::Error>) -> Result<T, ureq::Error> {
    use std::sync::OnceLock;
    use ureq::config::IpFamily;
    static ANY: OnceLock<ureq::Agent> = OnceLock::new();
    static IPV4: OnceLock<ureq::Agent> = OnceLock::new();
    let make =
        |family| ureq::Agent::config_builder().timeout_connect(Some(CONNECT_TIMEOUT)).ip_family(family).build().into();
    let any = ANY.get_or_init(|| make(IpFamily::Any));
    let agents = if ipv4_first(url) { vec![IPV4.get_or_init(|| make(IpFamily::Ipv4Only)), any] } else { vec![any] };
    let mut last = None;
    for agent in agents {
        match send(agent) {
            Err(
                e @ (ureq::Error::Io(_)
                | ureq::Error::ConnectionFailed
                | ureq::Error::HostNotFound
                | ureq::Error::Timeout(_)),
            ) => last = Some(e),
            done => return done,
        }
    }
    Err(last.unwrap_or(ureq::Error::ConnectionFailed))
}

/// What an engine produced for one utterance.
pub enum Audio {
    /// The engine already played it (e.g. OS voices speak by themselves).
    Played,
    /// WAV bytes for the app to play on the chosen speaker.
    Wav(Vec<u8>),
}

/// A text-to-speech engine. Implement this to add a new one (Piper, Coqui,
/// a cloud API…) and register it in [`Voice::new`]; playback, device choice and
/// the panel/CLI voice pickers come for free.
pub trait SpeechEngine: Send {
    /// Human-readable description for `doctor` and the panel.
    fn describe(&self) -> String;
    /// Whether it can speak at all on this machine/config.
    fn available(&self) -> bool;
    /// Voice names for a language (empty = the engine picks by language).
    fn voices(&self, lang: &str) -> Result<Vec<String>>;
    /// Synthesize (or directly speak) `text` at `speed`.
    fn speak(&self, text: &str, lang: &str, voice: &str, speed: Speed) -> Result<Audio>;
}

impl SpeechEngine for Tts {
    fn describe(&self) -> String {
        self.engine().map(|e| e.name().to_string()).unwrap_or_else(|| "none found".into())
    }
    fn available(&self) -> bool {
        self.engine().is_some()
    }
    fn voices(&self, lang: &str) -> Result<Vec<String>> {
        Ok(Tts::voices(self, lang))
    }
    fn speak(&self, text: &str, lang: &str, voice: &str, speed: Speed) -> Result<Audio> {
        if !self.reads(lang, voice) {
            return Err(NoVoice { lang: lang.to_string() }.into());
        }
        Tts::speak(self, text, lang, voice, speed)?;
        Ok(Audio::Played)
    }
}

impl SpeechEngine for Http {
    fn describe(&self) -> String {
        format!("HTTP {} ({})", self.url, self.model)
    }
    fn available(&self) -> bool {
        !self.url.is_empty()
    }
    fn voices(&self, lang: &str) -> Result<Vec<String>> {
        Http::voices(self, lang)
    }
    fn speak(&self, text: &str, lang: &str, voice: &str, speed: Speed) -> Result<Audio> {
        Ok(Audio::Wav(self.synthesize(text, lang, voice, speed)?))
    }
}

/// Runs a user command per utterance (see `split_template` / `fill`).
pub struct CommandEngine {
    pub args: Vec<String>,
}

impl SpeechEngine for CommandEngine {
    fn describe(&self) -> String {
        format!("command: {}", self.args.join(" "))
    }
    fn available(&self) -> bool {
        !self.args.is_empty()
    }
    fn voices(&self, _lang: &str) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
    fn speak(&self, text: &str, lang: &str, voice: &str, _speed: Speed) -> Result<Audio> {
        let Some((prog, rest)) = self.args.split_first() else { bail!("`tts_command` is empty") };
        let out = tempfile_dir().join(format!("snowlearner-tts-{}.wav", std::process::id()));
        let out_s = out.to_string_lossy().to_string();
        let wants_out = self.args.iter().any(|a| a.contains("{out}"));
        let text_in_args = self.args.iter().any(|a| a.contains("{text}"));
        let mut cmd = command_no_window(fill(std::slice::from_ref(prog), text, lang, voice, &out_s).remove(0));
        cmd.args(fill(rest, text, lang, voice, &out_s)).stdout(Stdio::null()).stderr(Stdio::null());
        if !text_in_args {
            cmd.stdin(Stdio::piped());
        }
        let mut child = cmd.spawn().with_context(|| format!("running `{prog}`"))?;
        if !text_in_args && let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        let status = child.wait()?;
        if !status.success() {
            bail!("`{prog}` exited with {status}");
        }
        if wants_out {
            let wav = std::fs::read(&out).with_context(|| format!("`{prog}` did not write {out_s}"))?;
            let _ = std::fs::remove_file(&out);
            return Ok(Audio::Wav(wav));
        }
        Ok(Audio::Played)
    }
}

/// The configured engine plus where its audio goes.
pub struct Voice {
    pub engine: Box<dyn SpeechEngine>,
    /// Output device for audio the app plays itself ("" = default).
    pub speaker: String,
    /// The level of what it last said (#162), for whatever plays next to it.
    pub level: Reference,
}

impl Voice {
    /// Engine factory: add new engines here.
    pub fn new(engine: TtsEngine, url: &str, model: &str, command: &str, speaker: &str) -> Voice {
        let engine: Box<dyn SpeechEngine> = match engine {
            TtsEngine::System => Box::new(Tts::detect()),
            TtsEngine::Http => Box::new(Http { url: url.to_string(), model: model.to_string() }),
            TtsEngine::Command => Box::new(CommandEngine { args: split_template(command) }),
        };
        Voice { engine, speaker: speaker.to_string(), level: Reference::new() }
    }

    pub fn describe(&self) -> String {
        self.engine.describe()
    }

    pub fn available(&self) -> bool {
        self.engine.available()
    }

    pub fn voices(&self, lang: &str) -> Result<Vec<String>> {
        self.engine.voices(lang)
    }

    /// Speaks and blocks until done.
    pub fn speak(&self, text: &str, lang: &str, voice: &str, speed: Speed) -> Result<()> {
        self.say(text, lang, voice, speed, false).map(drop)
    }

    /// Speaks the line a listen follows (#418): returns once its last sound is
    /// out, with the moment the voice falls silent when the app played it
    /// (an engine that plays on its own reports nothing).
    pub fn speak_before_listening(
        &self,
        text: &str,
        lang: &str,
        voice: &str,
        speed: Speed,
    ) -> Result<Option<std::time::Instant>> {
        self.say(text, lang, voice, speed, true)
    }

    fn say(
        &self,
        text: &str,
        lang: &str,
        voice: &str,
        speed: Speed,
        release: bool,
    ) -> Result<Option<std::time::Instant>> {
        let asked = std::time::Instant::now();
        match self.engine.speak(text, lang, voice, speed)? {
            Audio::Played => {
                self.level.heard(None);
                Ok(None)
            }
            Audio::Wav(wav) => {
                let synthesized = asked.elapsed();
                self.play(&wav, synthesized, release).map(Some)
            }
        }
    }

    /// Decodes a WAV the engine handed over and keeps its level as the
    /// reference (a WAV with no speech in it leaves the reference alone).
    #[cfg(feature = "audio")]
    fn hear(&self, wav: &[u8]) -> Result<(Vec<f32>, u32)> {
        let (mono, rate) = super::audio::decode_wav(wav)?;
        if let Some(l) = super::loudness::level(&mono, rate) {
            self.level.heard(Some(l));
        }
        Ok((mono, rate))
    }

    #[cfg(feature = "audio")]
    fn play(&self, wav: &[u8], synthesized: std::time::Duration, release: bool) -> Result<std::time::Instant> {
        let (mono, rate) = self.hear(wav)?;
        let voice = super::tail::without_tail(&mono, rate);
        let played = if release {
            super::audio::play_releasing(voice, rate, &self.speaker)?
        } else {
            super::audio::play_samples(voice, rate, &self.speaker)?
        };
        super::trace::line(format_args!("{}", super::trace::voice_played(synthesized, &played)));
        Ok(played.written + played.latency)
    }

    #[cfg(not(feature = "audio"))]
    fn play(&self, _wav: &[u8], _synthesized: std::time::Duration, _release: bool) -> Result<std::time::Instant> {
        bail!("this build has no audio playback (enable the `audio` feature)")
    }
}

fn tempfile_dir() -> std::path::PathBuf {
    std::env::temp_dir()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read};
    use std::net::TcpListener;

    #[test]
    fn kokoro_voices_are_filtered_by_language_prefix() {
        let all: Vec<String> =
            ["af_heart", "bm_george", "ef_dora", "pf_dora", "pm_alex"].iter().map(|s| s.to_string()).collect();
        assert_eq!(filter_kokoro(all.clone(), "pt-BR"), vec!["pf_dora", "pm_alex"]);
        assert_eq!(filter_kokoro(all.clone(), "en"), vec!["af_heart", "bm_george"]);
        assert_eq!(filter_kokoro(all.clone(), "es"), vec!["ef_dora"]);
        assert!(filter_kokoro(all, "nl").is_empty(), "Kokoro has no Dutch voice: none of another language is offered");
        let other = vec!["alloy".to_string(), "nova".to_string()];
        assert_eq!(filter_kokoro(other.clone(), "pt-BR"), other, "non-Kokoro servers keep every voice");
    }

    #[test]
    fn default_kokoro_voices_speak_the_right_language() {
        assert_eq!(kokoro_default("pt-BR"), Some("pf_dora"));
        assert_eq!(kokoro_default("es"), Some("ef_dora"));
        assert_eq!(kokoro_default("en"), Some("af_heart"));
        assert_eq!(kokoro_default("nl"), None, "no English voice stands in for Dutch (#587)");
    }

    /// #587: Kokoro has no Dutch voice, so a Dutch line goes unread, told in
    /// the learner's words, before any server is asked.
    #[test]
    fn kokoro_never_reads_dutch_with_a_voice_of_another_language() {
        let http = Http { url: "http://127.0.0.1:9".into(), model: "kokoro".into() };
        for voice in ["", "ef_dora", "af_heart"] {
            let err = http.synthesize("Hallo!", "nl", voice, Speed::Normal).expect_err("refused");
            assert!(err.downcast_ref::<NoVoice>().is_some(), "{voice:?}: {err:#}");
            assert_eq!(told(&err, Native::PtBr), "nenhuma voz em holandês encontrada; instale uma no sistema");
            assert_eq!(told(&err, Native::En), "no Dutch voice found; install one on your system");
        }
        let foreign = http.synthesize("Hola", "es", "af_heart", Speed::Normal).expect_err("refused");
        assert!(foreign.downcast_ref::<NoVoice>().is_some(), "an English voice never reads Spanish either");
        let down = http.synthesize("Hola", "es", "", Speed::Normal).expect_err("no server");
        assert!(down.downcast_ref::<NoVoice>().is_none() && told(&down, Native::PtBr).contains("did not answer"));
    }

    #[test]
    fn every_voice_sample_is_in_its_own_language() {
        assert_eq!(sample_text("nl"), "Hallo! Dit is de Nederlandse stem.");
        assert_eq!(sample_text("es-ES"), "¡Hola! Esta es la voz en español.");
    }

    #[test]
    fn voice_lists_parse_in_both_shapes() {
        assert_eq!(parse_voice_list(r#"{"voices":["af_heart","pf_dora"]}"#).unwrap(), vec!["af_heart", "pf_dora"]);
        assert_eq!(parse_voice_list(r#"[{"id":"x"},{"id":"y"}]"#).unwrap(), vec!["x", "y"]);
        assert!(parse_voice_list("<html>").is_err());
    }

    #[test]
    fn templates_split_with_quotes_and_fill_without_injection() {
        let args = split_template(r#"piper --model "/models/pt BR.onnx" --output_file {out}"#);
        assert_eq!(args, vec!["piper", "--model", "/models/pt BR.onnx", "--output_file", "{out}"]);
        let evil = "\"; rm -rf ~ #";
        let filled = fill(&split_template("say-it --text {text}"), evil, "en", "", "/tmp/x.wav");
        assert_eq!(filled, vec!["say-it", "--text", evil], "the text stays one argument");
    }

    /// Any type can be an engine: this is the whole extension contract.
    struct Fake;
    impl SpeechEngine for Fake {
        fn describe(&self) -> String {
            "fake".into()
        }
        fn available(&self) -> bool {
            true
        }
        fn voices(&self, lang: &str) -> Result<Vec<String>> {
            Ok(vec![format!("{lang}-voice")])
        }
        fn speak(&self, _: &str, _: &str, _: &str, _: Speed) -> Result<Audio> {
            Ok(Audio::Played)
        }
    }

    #[test]
    fn custom_engines_plug_in_through_the_trait() {
        let v = Voice { engine: Box::new(Fake), speaker: String::new(), level: Reference::new() };
        assert_eq!(v.describe(), "fake");
        assert_eq!(v.voices("es").unwrap(), vec!["es-voice"]);
        v.speak("hola", "es", "", Speed::Normal).unwrap();
    }

    #[test]
    fn the_os_voice_speaking_puts_the_reference_back_on_its_level() {
        let v = Voice { engine: Box::new(Fake), speaker: String::new(), level: Reference::new() };
        v.level.heard(Some(-12.0));
        v.speak("hola", "es", "", Speed::Normal).unwrap();
        assert_eq!(v.level.get(), crate::speech::loudness::SYSTEM_VOICE);
    }

    #[cfg(feature = "audio")]
    #[test]
    fn a_voice_the_app_plays_becomes_the_reference() {
        let wav = |amp: f32| {
            let mut buf = std::io::Cursor::new(Vec::new());
            let spec = hound::WavSpec {
                channels: 1,
                sample_rate: 24_000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };
            let mut w = hound::WavWriter::new(&mut buf, spec).unwrap();
            for i in 0..24_000 {
                let s = amp * (std::f32::consts::TAU * 997.0 * i as f32 / 24_000.0).sin();
                w.write_sample((s * i16::MAX as f32) as i16).unwrap();
            }
            w.finalize().unwrap();
            buf.into_inner()
        };
        let v = Voice { engine: Box::new(Fake), speaker: String::new(), level: Reference::new() };
        v.hear(&wav(0.5)).unwrap();
        assert!((v.level.get() + 9.03).abs() < 0.3, "a -6 dBFS 1 kHz tone reads about -9 LUFS: {}", v.level.get());
        v.hear(&wav(0.0)).unwrap();
        assert!((v.level.get() + 9.03).abs() < 0.3, "a silent WAV leaves the reference alone");
    }

    /// A lesson set from anyone (a link, #624) reaches the voice engines as
    /// data: its text is one argument, stdin or a JSON field, never a shell line.
    #[cfg(unix)]
    #[test]
    fn a_lesson_set_with_shell_syntax_is_spoken_as_text_and_runs_nothing() {
        use crate::lang::Native;
        use crate::learn::{deck::Deck, pack};
        let dir = tempfile::tempdir().unwrap();
        let pwned = dir.path().join("pwned");
        let evil = format!("Run $(touch {0}) and `touch {0}` now", pwned.display());
        let src = format!(
            "[pack]\nid = 'evil'\ntitle = 'Evil'\nlanguage = 'en'\nnative = 'pt-BR'\n\n[[phrase]]\n\
             topic = 'teste'\nlevel = 'B1'\nsituation = 'Teste.'\nsay = \"{evil}\"\nmeaning = 'teste'\n"
        );
        let base = Deck::builtin_for("en", Native::PtBr).unwrap();
        let checked = pack::check(&src, None, Native::PtBr, &base);
        let set = checked.pack.unwrap_or_else(|| panic!("the set loads: {:?}", checked.findings));
        let say = &set.deck.phrases[0].say;
        assert_eq!(say, &evil, "the set keeps its text as written");

        for template in ["printf %s {text}", "cat"] {
            Voice::new(TtsEngine::Command, "", "", template, "").speak(say, "en", "", Speed::Normal).unwrap();
        }
        let (url, server) = fake_server("");
        Http { url, model: "kokoro".into() }.synthesize(say, "en", "af_heart", Speed::Normal).unwrap();
        let body = server.join().unwrap();
        let sent: serde_json::Value = serde_json::from_str(body.lines().last().unwrap()).unwrap();
        assert_eq!(sent["input"], evil.as_str(), "the server gets the text as a JSON value");
        assert!(!pwned.exists(), "nothing in the text was run");
    }

    #[test]
    fn command_engine_passes_text_on_stdin_when_not_in_the_template() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("got.txt");
        // A stdin sink each OS has: raw bytes, so the UTF-8 text round-trips (#250).
        let sink = if cfg!(windows) {
            format!(
                "powershell -NoProfile -Command \"$m = New-Object IO.MemoryStream; \
                 [Console]::OpenStandardInput().CopyTo($m); [IO.File]::WriteAllBytes('{}', $m.ToArray())\"",
                out.display()
            )
        } else {
            format!("tee {}", out.display())
        };
        let v = Voice::new(TtsEngine::Command, "", "", &sink, "");
        v.speak("Olá mundo", "pt-BR", "", Speed::Normal).unwrap();
        assert_eq!(std::fs::read_to_string(&out).unwrap(), "Olá mundo");
    }

    /// A tiny local stand-in for Kokoro-FastAPI.
    fn fake_server(reply_voices: &'static str) -> (String, std::thread::JoinHandle<String>) {
        fake_server_with(reply_voices, b"RIFFfake")
    }

    fn fake_server_with(
        reply_voices: &'static str,
        reply_audio: &'static [u8],
    ) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(s.try_clone().unwrap());
            let mut head = String::new();
            let mut len = 0usize;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line.to_lowercase().starts_with("content-length:") {
                    len = line[15..].trim().parse().unwrap();
                }
                if line == "\r\n" {
                    break;
                }
                head.push_str(&line);
            }
            let mut body = vec![0; len];
            reader.read_exact(&mut body).unwrap();
            let payload: Vec<u8> =
                if head.starts_with("GET") { reply_voices.as_bytes().to_vec() } else { reply_audio.to_vec() };
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", payload.len());
            s.write_all(resp.as_bytes()).unwrap();
            s.write_all(&payload).unwrap();
            format!("{head}\n{}", String::from_utf8_lossy(&body))
        });
        (url, handle)
    }

    #[test]
    fn http_engine_posts_an_openai_style_request_with_the_kokoro_voice() {
        let (url, server) = fake_server("");
        let h = Http { url, model: "kokoro".into() };
        let wav = h.synthesize("Olá", "pt-BR", "", Speed::Slower).unwrap();
        assert_eq!(wav, b"RIFFfake");
        let req = server.join().unwrap();
        assert!(req.starts_with("POST /v1/audio/speech"), "{req}");
        assert!(req.contains(r#""voice":"pf_dora""#) && req.contains(r#""input":"Olá""#), "{req}");
        assert!(req.contains(r#""response_format":"wav""#));
        assert!(req.contains(r#""speed":0.88"#), "beginner pace, no slower than Kokoro stays clean: {req}");
        // Kokoro wants one-letter codes ("p", "a"): "pt"/"en" made it answer
        // 200 with no audio. Left out, it takes the language from the voice.
        assert!(!req.contains("lang_code"), "{req}");
    }

    #[test]
    fn kokoro_never_goes_below_the_slowest_pace_that_sounds_clean() {
        assert_eq!(kokoro_speed(Speed::Normal), 1.0);
        assert_eq!(kokoro_speed(Speed::Slow), 0.94);
        assert_eq!(kokoro_speed(Speed::Slower), 0.88, "the slowest pace heard clean; below it is choppy");
    }

    #[test]
    fn a_tts_server_answering_without_audio_says_so() {
        let (url, server) = fake_server_with("", b"");
        let h = Http { url, model: "kokoro".into() };
        let err = format!("{:#}", h.synthesize("oi", "en", "af_heart", Speed::Normal).unwrap_err());
        server.join().unwrap();
        assert!(err.contains("no audio") && err.contains("log"), "{err}");
    }

    #[test]
    fn http_engine_lists_voices_for_a_language() {
        let (url, server) = fake_server(r#"{"voices":["af_heart","pf_dora","ef_dora"]}"#);
        let h = Http { url, model: "kokoro".into() };
        assert_eq!(h.voices("es").unwrap(), vec!["ef_dora"]);
        server.join().unwrap();
    }

    #[test]
    fn kokoro_voice_names_say_language_accent_and_gender() {
        let pt = Native::PtBr;
        let v = kokoro_voice("af_heart").unwrap();
        assert_eq!(v.short(pt), "Heart · EUA");
        assert_eq!(v.describe(pt), "Heart: voz feminina, inglês americano (af_heart)");
        assert_eq!(kokoro_voice("bm_george").unwrap().short(pt), "George · RU");
        assert_eq!(kokoro_voice("bf_v0isabella").unwrap().short(pt), "Isabella v0 · RU");
        assert_eq!(kokoro_voice("bf_emma").unwrap().describe(pt), "Emma: voz feminina, inglês britânico (bf_emma)");
        assert_eq!(kokoro_voice("pf_dora").unwrap().short(pt), "Dora", "one Portuguese: no region");
        assert_eq!(kokoro_voice("pm_alex").unwrap().describe(pt), "Alex: voz masculina, português do Brasil (pm_alex)");
        assert_eq!(kokoro_voice("em_santa").unwrap().describe(pt), "Santa: voz masculina, espanhol (em_santa)");
        let old = kokoro_voice("af_v0bella").unwrap();
        assert_eq!(old.short(pt), "Bella v0 · EUA");
        assert_eq!(old.describe(pt), "Bella: voz feminina, inglês americano, versão antiga (af_v0bella)");
        let en = Native::En;
        assert_eq!(v.short(en), "Heart · US");
        assert_eq!(old.describe(en), "Bella: female voice, American English, old version (af_v0bella)");
        assert_eq!(kokoro_voice("pm_alex").unwrap().describe(en), "Alex: male voice, Brazilian Portuguese (pm_alex)");
    }

    #[test]
    fn names_outside_the_kokoro_scheme_are_not_guessed() {
        for id in ["Microsoft Zira Desktop", "alloy", "af_heart+af_bella", "xf_nobody", "a_x", "af_", ""] {
            assert!(kokoro_voice(id).is_none(), "{id:?}");
        }
    }

    #[test]
    fn every_voice_on_a_real_kokoro_server_gets_a_label_the_panel_can_draw() {
        // GET /v1/audio/voices of Kokoro-FastAPI (the user's server, 2026-09-27).
        let ids = "af_alloy af_aoede af_bella af_heart af_jadzia af_jessica af_kore af_nicole af_nova af_river \
            af_sarah af_sky af_v0 af_v0bella af_v0irulan af_v0nicole af_v0sarah af_v0sky am_adam am_echo am_eric \
            am_fenrir am_liam am_michael am_onyx am_puck am_santa am_v0adam am_v0gurney am_v0michael bf_alice \
            bf_emma bf_lily bf_v0emma bf_v0isabella bm_daniel bm_fable bm_george bm_lewis bm_v0george bm_v0lewis \
            ef_dora em_alex em_santa ff_siwis hf_alpha hf_beta hm_omega hm_psi if_sara im_nicola jf_alpha \
            jf_gongitsune jf_nezumi jf_tebukuro jm_kumo pf_dora pm_alex pm_santa zf_xiaobei zf_xiaoni zf_xiaoxiao \
            zf_xiaoyi zm_yunjian zm_yunxi zm_yunxia zm_yunyang";
        for id in ids.split_whitespace() {
            let v = kokoro_voice(id).unwrap_or_else(|| panic!("{id} has no label"));
            for n in Native::ALL {
                assert!(crate::render::font::supports(&v.describe(n)), "{id}: {}", v.describe(n));
                assert!(v.short(n).chars().count() <= 18, "{id}: {:?} too long for the panel row", v.short(n));
            }
        }
    }

    #[test]
    fn localhost_tries_ipv4_first_and_literal_addresses_are_left_alone() {
        assert!(ipv4_first("http://localhost:8880/v1"));
        assert!(ipv4_first("https://LocalHost/v1"));
        assert!(ipv4_first("http://localhost"));
        assert!(!ipv4_first("http://127.0.0.1:8880/v1"));
        assert!(!ipv4_first("http://[::1]:8880/v1"));
        assert!(!ipv4_first("http://kokoro.lan:8880/v1"));
        assert!(!ipv4_first("http://localhost.example.com/v1"));
    }

    #[test]
    fn a_server_on_ipv4_loopback_answers_under_localhost() {
        let (url, server) = fake_server(r#"{"voices":["af_heart","pf_dora"]}"#);
        let h = Http { url: url.replace("127.0.0.1", "localhost"), model: "kokoro".into() };
        assert_eq!(h.voices("pt-BR").unwrap(), vec!["pf_dora"]);
        server.join().unwrap();
    }

    #[test]
    fn a_server_only_on_ipv6_loopback_still_answers_under_localhost() {
        use std::net::ToSocketAddrs;
        let v6_localhost = ("localhost", 1).to_socket_addrs().is_ok_and(|mut a| a.any(|a| a.is_ipv6()));
        let Ok(listener) = TcpListener::bind("[::1]:0") else { return };
        if !v6_localhost {
            return; // this host's `localhost` never means ::1
        }
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(s.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() > 0 && !line.ends_with("\r\n\r\n") {}
            let body = r#"{"voices":["ef_dora"]}"#;
            write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        });
        let h = Http { url: format!("http://localhost:{port}/v1"), model: "kokoro".into() };
        assert_eq!(h.voices("es").unwrap(), vec!["ef_dora"]);
        server.join().unwrap();
    }

    #[test]
    fn a_dead_tts_server_gives_an_actionable_error() {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let h = Http { url: format!("http://127.0.0.1:{port}/v1"), model: "kokoro".into() };
        let err = format!("{:#}", h.synthesize("oi", "pt-BR", "", Speed::Normal).unwrap_err());
        assert!(err.contains("is it running"), "{err}");
    }
}
