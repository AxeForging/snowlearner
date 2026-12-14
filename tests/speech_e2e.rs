//! Real speech recognition, end to end: a synthetic voice (espeak-ng) says the
//! phrase, whisper transcribes it, the matcher must accept it — and reject a
//! different phrase. Needs a model and espeak-ng, so it is opt-in:
//!   SNOWLEARNER_TEST_MODEL=~/.local/share/snowlearner/models/ggml-base.bin \
//!     cargo test --test speech_e2e -- --ignored
#![cfg(feature = "stt")]

use snowlearner::speech::matcher;
use snowlearner::speech::resample::{WHISPER_RATE, resample, to_mono};
use snowlearner::speech::stt::Recognizer;
use snowlearner::speech::transcriber::Transcriber;
use std::path::Path;
use std::process::Command;

fn synth(text: &str, voice: &str, dir: &Path) -> Vec<f32> {
    let wav = dir.join("say.wav");
    let ok = Command::new("espeak-ng").args(["-v", voice, "-s", "140", "-w"]).arg(&wav).arg(text).status().unwrap();
    assert!(ok.success());
    let mut r = hound::WavReader::open(&wav).unwrap();
    let spec = r.spec();
    let raw: Vec<f32> = r.samples::<i16>().map(|s| s.unwrap() as f32 / i16::MAX as f32).collect();
    resample(&to_mono(&raw, spec.channels), spec.sample_rate, WHISPER_RATE)
}

fn recognizer() -> Recognizer {
    let model = std::env::var("SNOWLEARNER_TEST_MODEL").expect("set SNOWLEARNER_TEST_MODEL");
    Recognizer::load(Path::new(&model)).unwrap()
}

#[test]
#[ignore = "needs SNOWLEARNER_TEST_MODEL and espeak-ng"]
fn spoken_english_phrase_is_recognized_and_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let heard = recognizer().transcribe(&synth("I'm hungry", "en-us", dir.path()), "en", None).unwrap();
    let m = matcher::score("I'm hungry", &heard);
    assert!(m.passed(0.72), "heard {heard:?} scored {}", m.score);
}

#[test]
#[ignore = "needs SNOWLEARNER_TEST_MODEL and espeak-ng"]
fn spoken_spanish_phrase_is_recognized_and_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let heard = recognizer().transcribe(&synth("Muchas gracias", "es", dir.path()), "es", None).unwrap();
    let m = matcher::score("Muchas gracias", &heard);
    assert!(m.passed(0.72), "heard {heard:?} scored {}", m.score);
}

#[test]
#[ignore = "needs SNOWLEARNER_TEST_MODEL and espeak-ng"]
fn saying_a_different_phrase_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let heard = recognizer().transcribe(&synth("Good night everyone", "en-us", dir.path()), "en", None).unwrap();
    assert!(!matcher::score("I'm hungry", &heard).passed(0.72), "heard {heard:?}");
}

/// The recording as the mic hands it over when the learner answers the instant
/// listening starts: the word right at sample 0, then the room until the pause
/// ends the turn.
fn answered_instantly(text: &str, dir: &Path) -> Vec<f32> {
    let voice = synth(text, "en-us", dir);
    let start = voice.iter().position(|s| s.abs() > 0.01).unwrap_or(0);
    let end = voice.iter().rposition(|s| s.abs() > 0.01).unwrap_or(voice.len() - 1);
    let mut x: u32 = 0x2545_f491;
    let mut room = move || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        (x as f32 / u32::MAX as f32 * 2.0 - 1.0) * 0.005
    };
    let mut rec: Vec<f32> = voice[start..=end].iter().map(|s| s * 0.3 + room()).collect();
    rec.extend((0..WHISPER_RATE as usize * 18 / 10).map(|_| room()));
    rec
}

#[test]
#[ignore = "needs SNOWLEARNER_TEST_MODEL and espeak-ng"]
fn a_single_word_said_the_instant_listening_starts_is_recognized() {
    // Without a lead-in whisper heard "Sorry." as "I'll read." and
    // "Good morning." as "go tomorrow again."
    let dir = tempfile::tempdir().unwrap();
    let r = recognizer();
    for phrase in ["Sorry.", "Good morning."] {
        let heard = r.transcribe(&answered_instantly(phrase, dir.path()), "en", None).unwrap();
        assert!(matcher::score(phrase, &heard).passed(0.72), "{phrase:?} was heard as {heard:?}");
    }
}

#[test]
#[ignore = "needs SNOWLEARNER_TEST_MODEL and espeak-ng"]
fn a_word_through_a_hissy_48khz_mic_is_recognized() {
    // Mic hiss above 8 kHz folded into the speech band by a plain linear
    // resampler turned "Please." into "Clean.".
    let dir = tempfile::tempdir().unwrap();
    let voice = synth("Please.", "en-us", dir.path());
    let level = (voice.iter().map(|v| v * v).sum::<f32>() / voice.len() as f32).sqrt();
    let at_48k = resample(&voice, WHISPER_RATE, 48_000);
    let mut x: u32 = 0x1234_5679;
    let mut hiss = move || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        (x as f32 / u32::MAX as f32 * 2.0 - 1.0) * 0.0173 // ≈ 0.01 RMS
    };
    let mut mic: Vec<f32> = (0..24_000).map(|_| hiss()).collect();
    mic.extend(at_48k.iter().map(|v| v * 0.05 / level + hiss()));
    mic.extend((0..48_000).map(|_| hiss()));
    let heard = recognizer().transcribe(&resample(&mic, 48_000, WHISPER_RATE), "en", None).unwrap();
    assert!(matcher::score("Please.", &heard).passed(0.72), "heard {heard:?}");
}

/// A lone short word is the hardest case for whisper: "¡Pare!" came back as
/// "body", "¿Vale?", "¡Badi!" and "*Suscríbete*" for a learner who said it right.
/// Without the hinted second pass, 3 of these 5 fail here (base model).
#[test]
#[ignore = "needs SNOWLEARNER_TEST_MODEL and espeak-ng"]
fn a_short_spanish_word_on_its_own_is_recognized_with_the_vocabulary_hint() {
    let dir = tempfile::tempdir().unwrap();
    let r = recognizer();
    // The vocabulary around the target, as a lesson hands it over.
    let vocab = "Disculpe. Adiós. Correo. Jugo. Reunión. Leche. Cuidado.";
    for word in ["¡Pare!", "Sí.", "Pollo.", "Leche.", "¡Ayuda!"] {
        let expect = matcher::Expect {
            answers: vec![word.into()],
            say: word.into(),
            lang: "es".into(),
            slack: 0,
            threshold: 0.72,
            hint: format!("{vocab} {word}"),
            unscored: String::new(),
            choices: Vec::new(),
        };
        let heard = r.transcribe_expecting(&synth(word, "es", dir.path()), "es", Some(&expect)).unwrap();
        let m = matcher::score_lenient(word, &heard, 0, "es");
        assert!(m.passed(0.72), "{word:?} heard as {heard:?}");
    }
}

/// The hint must not make a different word pass for the target.
#[test]
#[ignore = "needs SNOWLEARNER_TEST_MODEL and espeak-ng"]
fn the_vocabulary_hint_does_not_turn_a_different_word_into_the_target() {
    let dir = tempfile::tempdir().unwrap();
    let r = recognizer();
    let vocab = "Disculpe. Adiós. Correo. Jugo. Reunión. Leche. Cuidado.";
    for (target, said) in [("¡Pare!", "Vale"), ("Pollo.", "Pelo"), ("Sí.", "No"), ("¡Ayuda!", "Mañana")] {
        let expect = matcher::Expect {
            answers: vec![target.into()],
            say: target.into(),
            lang: "es".into(),
            slack: 0,
            threshold: 0.72,
            hint: format!("{vocab} {target}"),
            unscored: String::new(),
            choices: Vec::new(),
        };
        let heard = r.transcribe_expecting(&synth(said, "es", dir.path()), "es", Some(&expect)).unwrap();
        assert!(!expect.accepts(&heard), "said {said:?}, heard {heard:?}, passed for {target:?}");
    }
}

/// A long answer with another word in place of the lesson's must not pass,
/// whatever whisper makes of it: "Coffee for me, please." passed for `Tea.`
/// before #68, since three of its four words are right.
#[test]
#[ignore = "needs SNOWLEARNER_TEST_MODEL and espeak-ng"]
fn a_long_answer_with_another_word_does_not_pass_for_the_lessons_word() {
    let dir = tempfile::tempdir().unwrap();
    let r = recognizer();
    let tea = matcher::Expect {
        answers: vec!["Tea.".into(), "Tea for me, please.".into()],
        say: "Tea.".into(),
        lang: "en".into(),
        slack: matcher::BEGINNER_SLACK,
        threshold: 0.72,
        hint: "Water. Coffee. Beer. Tea.".into(),
        unscored: String::new(),
        choices: Vec::new(),
    };
    let coffee = synth("Coffee for me, please.", "en-us", dir.path());
    let heard = r.transcribe_expecting(&coffee, "en", Some(&tea)).unwrap();
    assert!(!tea.accepts(&heard), "said coffee, heard {heard:?}, passed for Tea.");
    let right = synth("Tea for me, please.", "en-us", dir.path());
    let heard = r.transcribe_expecting(&right, "en", Some(&tea)).unwrap();
    assert!(tea.accepts(&heard), "said it right, heard {heard:?}");
}

/// `snowlearner model bench` through the real binary: it loads the model, times
/// a spoken file and reports what it heard in every pass.
#[cfg(unix)]
#[test]
#[ignore = "needs SNOWLEARNER_TEST_MODEL and espeak-ng"]
fn model_bench_times_a_spoken_wav_through_the_real_binary() {
    let home = tempfile::tempdir().unwrap();
    let model = std::env::var("SNOWLEARNER_TEST_MODEL").expect("set SNOWLEARNER_TEST_MODEL");
    let models = home.path().join("data/models");
    std::fs::create_dir_all(&models).unwrap();
    std::os::unix::fs::symlink(&model, models.join("ggml-base.bin")).unwrap();
    let wav = home.path().join("say.wav");
    let ok = Command::new("espeak-ng")
        .args(["-v", "en-us", "-s", "140", "-w"])
        .arg(&wav)
        .arg("Good morning everyone")
        .status()
        .unwrap();
    assert!(ok.success());
    let out = Command::new(env!("CARGO_BIN_EXE_snowlearner"))
        .args(["model", "bench", "--wav"])
        .arg(&wav)
        .env("SNOWLEARNER_HOME", home.path())
        .output()
        .unwrap();
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{stderr}");
    assert!(stdout.lines().any(|l| l.starts_with("engine   ")), "the engine names its CPU features: {stdout}");
    let passes: Vec<&str> = stdout.lines().filter(|l| l.contains(" s  \"")).collect();
    assert!(passes.len() >= 2, "what lessons use is timed twice: {stdout}");
    for pass in &passes[..2] {
        assert!(pass.to_lowercase().contains("morning"), "the lesson passes hear the file: {stdout}");
    }
    let pairs: Vec<&str> = stdout.lines().filter(|l| l.contains(" + ")).collect();
    assert!(!pairs.is_empty(), "two passes at once are timed: {stdout}");
    for pair in pairs {
        assert_eq!(pair.to_lowercase().matches("morning").count(), 2, "both passes hear the file: {stdout}");
    }
}
