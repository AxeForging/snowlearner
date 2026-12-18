//! Drives the real `snowlearner` binary with an isolated SNOWLEARNER_HOME.

use chrono::Local;
use snowlearner::app::release_notes::{LAST_SEEN_KEY, ReleaseNotes, Version};
use snowlearner::config::settings::Settings;
use snowlearner::control::ipc::{self, Command};
use snowlearner::lang::T;
use snowlearner::learn::deck::Answer;
use snowlearner::learn::picker::{Exercise, Mode};
use snowlearner::store::history::{Answered, Attempt, History};
use std::process::{Command as Proc, Output};
use std::sync::mpsc;
use std::time::Duration;

struct Home {
    dir: tempfile::TempDir,
}

impl Home {
    fn new() -> Home {
        Home { dir: tempfile::tempdir().unwrap() }
    }

    fn run(&self, args: &[&str]) -> Output {
        Proc::new(env!("CARGO_BIN_EXE_snowlearner"))
            .args(args)
            .env("SNOWLEARNER_HOME", self.dir.path())
            .output()
            .expect("running snowlearner")
    }

    fn config(&self, body: &str) {
        let dir = self.dir.path().join("config");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.toml"), body).unwrap();
    }

    fn history(&self) -> History {
        History::open(&self.dir.path().join("data/history.sqlite3")).unwrap()
    }
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

#[test]
fn help_lists_the_commands() {
    let o = Home::new().run(&["--help"]);
    assert!(o.status.success());
    for cmd in ["say", "summary", "report", "doctor", "snapshot", "model"] {
        assert!(stdout(&o).contains(cmd), "missing {cmd} in help");
    }
}

#[test]
fn decks_lists_english_by_default_and_spanish_on_request() {
    let home = Home::new();
    let en = home.run(&["decks"]);
    assert!(en.status.success(), "{}", stderr(&en));
    assert!(stdout(&en).contains("Sorry, you're on mute"));
    assert!(stdout(&en).contains("Desculpa, você está no mudo"));
    let es = home.run(&["decks", "--learning", "es"]);
    assert!(stdout(&es).contains("¿Puedes compartir tu pantalla?"));
}

#[test]
fn a_lesson_set_adds_to_the_deck_and_a_broken_one_is_logged_not_fatal() {
    let home = Home::new();
    let packs = home.dir.path().join("config/decks/packs");
    std::fs::create_dir_all(&packs).unwrap();
    let set = "[pack]\nid = 'sre-on-call'\ntitle = 'Plantão de SRE'\nlanguage = 'en'\nnative = 'pt-BR'\n\
               [[phrase]]\ntopic = 'plantão de sre'\nlevel = 'PRE-A1'\nsituation = 'O alarme toca.'\n\
               say = 'Pager'\nmeaning = 'Bipe de plantão'\n";
    std::fs::write(packs.join("sre-on-call.toml"), set).unwrap();
    std::fs::write(packs.join("broken.toml"), "not a set [[").unwrap();
    let o = home.run(&["decks"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).contains("Bipe de plantão"), "the set's lesson is in the deck");
    assert!(stdout(&o).contains("Sorry, you're on mute"), "the built-in deck is still there");
    assert!(stderr(&o).contains("broken.toml") && stderr(&o).contains("not loaded"), "{}", stderr(&o));
}

#[test]
fn unknown_deck_fails_with_a_hint() {
    let o = Home::new().run(&["decks", "--learning", "fr"]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("fr.toml"), "{}", stderr(&o));
}

#[test]
fn config_init_writes_once_and_refuses_to_clobber() {
    let home = Home::new();
    let first = home.run(&["config", "init"]);
    assert!(first.status.success(), "{}", stderr(&first));
    let again = home.run(&["config", "init"]);
    assert!(!again.status.success());
    assert!(stderr(&again).contains("--force"));
    assert!(home.run(&["config", "init", "--force"]).status.success());
}

#[test]
fn config_path_says_where_the_log_is() {
    let home = Home::new();
    let out = stdout(&home.run(&["config", "path"]));
    let log = home.dir.path().join("data").join("snowlearner.log");
    assert!(out.contains(&format!("log      {}", log.display())), "{out}");
}

#[test]
fn invalid_config_is_reported_with_the_bad_key() {
    let home = Home::new();
    home.config("commitment = 'extreme'\n");
    let o = home.run(&["decks"]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("config"), "{}", stderr(&o));
}

#[test]
fn a_config_that_keeps_recordings_is_accepted_and_nothing_is_recorded_without_a_lesson() {
    let home = Home::new();
    home.config("keep_recordings = true\n");
    let o = home.run(&["decks"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(!home.dir.path().join("data").join("recordings").exists(), "only answers are kept");
}

#[test]
fn report_on_an_empty_day_says_so() {
    let o = Home::new().run(&["report", "--date", "2026-01-01"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).contains("Nenhuma frase"));
}

#[test]
fn report_shows_practiced_phrases_with_marks() {
    let home = Home::new();
    let h = home.history();
    for (say, ok) in [("I'm hungry", true), ("Good morning", false)] {
        h.record(&Attempt {
            at: Local::now(),
            language: "en".into(),
            say: say.into(),
            meaning: "m".into(),
            heard: say.into(),
            score: if ok { 1.0 } else { 0.2 },
            success: ok,
        })
        .unwrap();
    }
    let o = home.run(&["report"]);
    let out = stdout(&o);
    assert!(out.contains("✓ I'm hungry"), "{out}");
    assert!(out.contains("✗ Good morning"), "{out}");
    assert!(out.contains("1 de 2"), "{out}");
}

/// A day of answers as the app records them: a new question missed once and
/// then said short, then a phrase (#333).
fn answered_day(home: &Home, language: &str) -> String {
    let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
    let at = |h, m, s| day.and_hms_opt(h, m, s).unwrap().and_local_timezone(Local).unwrap();
    let h = home.history();
    let attempt = |at, say: &str, ok: bool| Attempt {
        at,
        language: language.into(),
        say: say.into(),
        meaning: "m".into(),
        heard: say.into(),
        score: if ok { 1.0 } else { 0.2 },
        success: ok,
    };
    let asked = |try_number, tier, onset_ms| Answered {
        exercise: Exercise::Questions,
        ask: Some("Anything to drink?".into()),
        tier,
        try_number,
        mode: Some(Mode::Repeat),
        level: Some("PRE-A1".into()),
        onset_ms,
        dialogue: None,
        assisted: false,
    };
    h.record_answer(&attempt(at(9, 0, 0), "Water.", false), &asked(1, None, None)).unwrap();
    let turn = &Answered { dialogue: Some("tech-check 2/3".into()), ..asked(2, Some(Answer::Short), Some(1320)) };
    h.record_answer(&attempt(at(9, 0, 40), "Water.", true), turn).unwrap();
    h.record_answer(&attempt(at(9, 5, 0), "Hello.", true), &Answered::default()).unwrap();
    day.to_string()
}

#[test]
fn report_answers_lists_each_answer_with_its_box_move_and_summary() {
    let home = Home::new();
    let day = answered_day(&home, "en");
    let o = home.run(&["report", "--answers", "--date", &day]);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    let lines: Vec<&str> = out.lines().collect();
    assert!(lines[0].starts_with("Respostas de 04/12/2026 (en)"), "{out}");
    let first = lines.iter().find(|l| l.contains("09:00:00")).expect("the first try");
    for part in ["Anything to drink?", "repita", "tentativa 1", "✗", "caixa 0", "nova"] {
        assert!(first.contains(part), "{part:?} in {first:?}");
    }
    let second = lines.iter().find(|l| l.contains("09:00:40")).expect("the second try");
    for part in ["tentativa 2", "✓ curta", "caixa 0 → 1", "diálogo tech-check 2/3", "fala em 1.3 s", "+40 s"] {
        assert!(second.contains(part), "{part:?} in {second:?}");
    }
    let phrase = lines.iter().find(|l| l.contains("09:05:00")).expect("the phrase");
    assert!(phrase.contains("Hello.") && phrase.contains("+4 min") && !phrase.contains("caixa"), "{phrase:?}");
    for part in [
        "Extras: 0% das perguntas (0 de 1)",
        "Certas de primeira: 0% (0 de 1)",
        "De memória: 0% das respostas (0 de 3)",
        "Novas hoje: 1 de 5 · em aprendizado: 1 de 4",
    ] {
        assert!(out.contains(part), "{part:?} missing:\n{out}");
    }
}

#[test]
fn report_speaks_the_learners_language() {
    let home = Home::new();
    home.config("native = \"en\"\nlearning = \"pt-BR\"\n");
    let day = answered_day(&home, "pt-BR");
    let out = stdout(&home.run(&["report", "--answers", "--date", &day]));
    for part in ["Answers on 2026-12-04 (pt-BR)", "try 2", "✓ short", "box 0 → 1", "spoke at 1.3 s", "first try"] {
        assert!(out.contains(part), "{part:?} missing:\n{out}");
    }
    let summary = stdout(&home.run(&["report", "--date", &day]));
    assert!(summary.contains("Summary for 2026-12-04 (pt-BR)") && summary.contains("phrases right"), "{summary}");
    assert!(!out.contains("caixa") && !summary.contains("acertos"), "no Portuguese for an English speaker");
}

#[test]
fn report_rejects_malformed_dates() {
    let o = Home::new().run(&["report", "--date", "27/09/2026"]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("YYYY-MM-DD"));
}

#[test]
fn say_without_a_running_app_explains_how_to_start_it() {
    let home = Home::new();
    home.config(&format!("ipc_port = {}\n", free_port()));
    let o = home.run(&["say"]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("not running"), "{}", stderr(&o));
}

#[test]
fn say_and_summary_reach_a_running_instance() {
    let home = Home::new();
    let (tx, rx) = mpsc::channel();
    let addr = ipc::serve(0, move |c| tx.send(c).unwrap()).unwrap();
    home.config(&format!("ipc_port = {}\n", addr.port()));
    assert!(home.run(&["say"]).status.success());
    assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), Command::Challenge);
    assert!(home.run(&["summary"]).status.success());
    assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), Command::Summary);
}

#[test]
fn snapshot_writes_a_png_of_the_requested_size() {
    let home = Home::new();
    let out = home.dir.path().join("shot.png");
    let o = home.run(&[
        "snapshot",
        out.to_str().unwrap(),
        "--seconds",
        "5",
        "--width",
        "200",
        "--height",
        "100",
        "--scale",
        "2",
        "--caption",
    ]);
    assert!(o.status.success(), "{}", stderr(&o));
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    let (w, h) =
        (u32::from_be_bytes(bytes[16..20].try_into().unwrap()), u32::from_be_bytes(bytes[20..24].try_into().unwrap()));
    assert_eq!((w, h), (400, 200));
}

#[test]
fn snapshot_stages_the_snowstorm_as_an_animation() {
    let home = Home::new();
    let out = home.dir.path().join("storm.png");
    let o = home.run(&[
        "snapshot",
        out.to_str().unwrap(),
        "--scenario",
        "snowstorm",
        "--frames",
        "3",
        "--width",
        "200",
        "--height",
        "100",
    ]);
    assert!(o.status.success(), "{}", stderr(&o));
    for f in 0..3 {
        assert!(home.dir.path().join(format!("storm-{f:03}.png")).exists(), "frame {f}");
    }
}

/// Evidence without a practice session (#429): a lesson with the ice owl
/// overhead, staged through the real binary, and the tally says he shot it (#424).
#[test]
fn snapshot_stages_the_owl_in_a_lesson_and_the_tally_shows_the_arrow() {
    let home = Home::new();
    let out = home.dir.path().join("owl.png");
    let o = home.run(&[
        "snapshot",
        out.to_str().unwrap(),
        "--scenario",
        "owl-lesson",
        "--frames",
        "60",
        "--fps",
        "10",
        "--width",
        "240",
        "--height",
        "135",
    ]);
    assert!(o.status.success(), "{}", stderr(&o));
    let stdout = String::from_utf8_lossy(&o.stdout);
    let tally = stdout.lines().find(|l| l.starts_with("tally: ")).expect("a tally line");
    assert!(!tally.contains("owl arrows 0 "), "he shot the owl: {tally}");
    assert!(tally.contains("opening arrows 0"), "no arrow of his own at a monster in a lesson: {tally}");
}

/// The README shows the question exercise and the PROGRESSO tab (#271):
/// both are staged through the real binary. The panel keeps its own size.
#[test]
fn snapshot_stages_the_question_exercise_and_the_progress_tab() {
    let home = Home::new();
    let size = |path: &std::path::Path| {
        let bytes = std::fs::read(path).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        (u32::from_be_bytes(bytes[16..20].try_into().unwrap()), u32::from_be_bytes(bytes[20..24].try_into().unwrap()))
    };
    for (scenario, want) in [("question", (400, 200)), ("progress", (464, 568))] {
        let out = home.dir.path().join(format!("{scenario}.png"));
        let o = home.run(&[
            "snapshot",
            out.to_str().unwrap(),
            "--scenario",
            scenario,
            "--width",
            "200",
            "--height",
            "100",
            "--scale",
            "2",
        ]);
        assert!(o.status.success(), "{scenario}: {}", stderr(&o));
        assert_eq!(size(&out), want, "{scenario}");
    }
}

#[test]
fn snapshot_rejects_absurd_sizes() {
    let home = Home::new();
    let out = home.dir.path().join("x.png");
    let o = home.run(&["snapshot", out.to_str().unwrap(), "--width", "10"]);
    assert!(!o.status.success());
    assert!(!out.exists());
}

/// A config from before 0.1.43 holds the old default `pixel_scale = 4`; the
/// first start after the update makes it automatic and writes that down (#204).
#[test]
fn the_first_start_after_an_update_writes_the_automatic_scale_into_an_old_config() {
    let home = Home::new();
    home.config("learning = \"es\"\ncommitment = \"committed\"\npixel_scale = 4\nmatch_threshold = 0.6\n");
    let o = home.run(&["doctor"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let path = home.dir.path().join("config/config.toml");
    let written = std::fs::read_to_string(&path).unwrap();
    for line in [
        "config_version = 1",
        "pixel_scale = 0",
        "learning = \"es\"",
        "commitment = \"committed\"",
        "match_threshold = 0.6",
    ] {
        assert!(written.contains(line), "missing {line:?}:\n{written}");
    }
    assert!(home.run(&["doctor"]).status.success());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), written, "written once");
}

#[test]
fn doctor_reports_every_subsystem() {
    let o = Home::new().run(&["doctor"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    for line in ["platform", "display", "hotkeys", "voice (TTS)", "recognition", "deck", "config", "commitment"] {
        assert!(out.contains(line), "doctor missing {line:?}:\n{out}");
    }
    // Where the away time for speech bubbles comes from, or that it is unknown (#260).
    assert!(out.contains("away "), "doctor missing the away source:\n{out}");
}

/// On Linux the lists come from the sound server when one answers, else ALSA
/// (#205); a report has to say which.
#[cfg(feature = "audio")]
#[test]
fn the_device_lists_name_the_audio_system_they_come_from() {
    let hosts = ["ALSA", "PulseAudio", "WASAPI", "CoreAudio"];
    for (action, what) in [("mics", "microphones from "), ("speakers", "speakers from ")] {
        let o = Home::new().run(&["audio", action]);
        assert!(o.status.success(), "{}", stderr(&o));
        let out = stdout(&o);
        let head = out.lines().next().unwrap_or_default();
        assert!(head.starts_with(what) && hosts.iter().any(|h| head.contains(h)), "{head:?}");
    }
}

#[test]
fn doctor_names_the_speech_server_and_whether_it_answers() {
    let home = Home::new();
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut s in server.incoming().flatten() {
            let mut buf = [0u8; 1024];
            let _ = std::io::Read::read(&mut s, &mut buf);
            let _ = std::io::Write::write_all(&mut s, b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
        }
    });
    home.config(&format!("stt_engine = 'asr'\nstt_url = 'http://127.0.0.1:{port}'\n"));
    let o = home.run(&["doctor"]);
    let out = stdout(&o);
    assert!(out.contains(&format!("asr server at http://127.0.0.1:{port}/asr (answers")), "{out}");
    assert!(!out.contains("model missing"), "a server needs no local model: {out}");

    let closed = free_port();
    home.config(&format!("stt_engine = 'openai'\nstt_url = 'http://127.0.0.1:{closed}/v1'\n"));
    let out = stdout(&home.run(&["doctor"]));
    assert!(out.contains("did not answer"), "{out}");
}

#[test]
fn doctor_checks_the_speech_key_and_never_prints_it_whole() {
    let home = Home::new();
    home.config("stt_engine = 'groq'\n");
    let out = stdout(&home.run(&["doctor"]));
    assert!(out.contains("groq server at https://api.groq.com/openai/v1/audio/transcriptions"), "{out}");
    assert!(out.contains("needs an API key"), "no key, no request: {out}");

    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for mut s in server.incoming().flatten() {
            let mut buf = [0u8; 2048];
            let n = std::io::Read::read(&mut s, &mut buf).unwrap_or(0);
            let _ = tx.send(String::from_utf8_lossy(&buf[..n]).to_string());
            let _ = std::io::Write::write_all(&mut s, b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}");
        }
    });
    let key = "gsk_0123456789abcdefWXYZ";
    home.config(&format!("stt_engine = 'openai'\nstt_url = 'http://127.0.0.1:{port}/v1'\nstt_key = '{key}'\n"));
    let o = home.run(&["doctor"]);
    let (out, err) = (stdout(&o), stderr(&o));
    assert!(out.contains("takes the key gsk_…WXYZ"), "{out}");
    assert!(!out.contains(key) && !err.contains(key), "the key is never printed whole: {out}{err}");
    let req = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert!(req.starts_with("GET /v1/models "), "{req}");
}

#[test]
fn model_download_rejects_unknown_sizes_without_touching_the_network() {
    let o = Home::new().run(&["model", "download", "--name", "gigantic"]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("unknown model"));
}

#[cfg(feature = "stt")]
#[test]
fn model_bench_without_a_model_says_how_to_get_one() {
    let o = Home::new().run(&["model", "bench"]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("snowlearner model download"), "{}", stderr(&o));
}

#[cfg(feature = "stt")]
#[test]
fn model_bench_reports_a_wav_it_cannot_read() {
    let o = Home::new().run(&["model", "bench", "--wav", "/nope/answer.wav"]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("reading /nope/answer.wav"), "{}", stderr(&o));
}

#[cfg(not(feature = "stt"))]
#[test]
fn model_bench_in_a_build_without_recognition_says_so() {
    let o = Home::new().run(&["model", "bench"]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("no speech recognition"), "{}", stderr(&o));
}

#[test]
fn progress_without_the_app_prints_a_path_that_starts_with_words() {
    let home = Home::new();
    home.config(&format!("ipc_port = {}\n", free_port()));
    let o = home.run(&["progress"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("Progresso em inglês: 0 de "), "{out}");
    assert!(out.contains("Etapa atual: palavras"), "{out}");
    assert!(out.contains("Aprendendo agora:"), "{out}");
}

/// Topic names under "Por tema:" in `progress --print`.
fn progress_topics(home: &Home) -> Vec<String> {
    let o = home.run(&["progress", "--print"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    let (_, by_topic) = out.split_once("Por tema:\n").expect("a per-topic section");
    by_topic.lines().filter_map(|l| l.split("  ").map(str::trim).find(|w| !w.is_empty())).map(String::from).collect()
}

#[test]
fn progress_covers_only_the_ticked_topics_and_an_old_single_topic_config_still_works() {
    let home = Home::new();
    let port = free_port();
    home.config(&format!("ipc_port = {port}\ntopic = 'restaurante'\nmax_level = 'B1'\n"));
    assert_eq!(progress_topics(&home), ["restaurante"], "the old `topic` key still loads");
    home.config(&format!("ipc_port = {port}\ntopics = ['viagem', 'Restaurante']\nmax_level = 'B1'\n"));
    let mut both = progress_topics(&home);
    both.sort();
    assert_eq!(both, ["restaurante", "viagem"], "several topics at once");
    home.config(&format!("ipc_port = {port}\ntopics = []\nmax_level = 'B1'\n"));
    assert!(progress_topics(&home).len() > 5, "nothing ticked = every topic");
}

#[test]
fn progress_counts_a_word_as_known_after_two_successes() {
    let home = Home::new();
    home.config(&format!("ipc_port = {}\n", free_port()));
    let h = home.history();
    for ok in [true, true, false] {
        let say = if ok { "Water." } else { "Hello." };
        h.record(&Attempt {
            at: Local::now(),
            language: "en".into(),
            say: say.into(),
            meaning: "m".into(),
            heard: say.into(),
            score: if ok { 1.0 } else { 0.1 },
            success: ok,
        })
        .unwrap();
    }
    let out = stdout(&home.run(&["progress", "--print"]));
    assert!(out.contains("Progresso em inglês: 1 de "), "{out}");
    assert!(out.contains(", 1 aprendendo"), "the missed word is still being learned: {out}");
    assert!(!out.contains("Aprendendo agora:\n  Water."), "known words leave the learning list: {out}");
}

/// `exercise = "questions"` is a valid config (#220), and a history written
/// before the question columns existed still opens and still counts.
#[test]
fn the_question_exercise_is_accepted_and_a_history_from_before_still_counts() {
    let home = Home::new();
    home.config(&format!("exercise = \"questions\"\nipc_port = {}\n", free_port()));
    std::fs::create_dir_all(home.dir.path().join("data")).unwrap();
    {
        let c = rusqlite::Connection::open(home.dir.path().join("data/history.sqlite3")).unwrap();
        c.execute_batch(
            "CREATE TABLE attempts (id INTEGER PRIMARY KEY, at TEXT NOT NULL, day TEXT NOT NULL,
                 language TEXT NOT NULL, say TEXT NOT NULL, meaning TEXT NOT NULL, heard TEXT NOT NULL,
                 score REAL NOT NULL, success INTEGER NOT NULL);",
        )
        .unwrap();
        let now = Local::now();
        for _ in 0..2 {
            c.execute(
                "INSERT INTO attempts (at, day, language, say, meaning, heard, score, success)
                 VALUES (?1, ?2, 'en', 'Water.', 'Água.', 'water', 1.0, 1)",
                rusqlite::params![now.to_rfc3339(), now.date_naive().to_string()],
            )
            .unwrap();
        }
    }
    let o = home.run(&["doctor"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&home.run(&["progress", "--print"]));
    assert!(out.contains("Progresso em inglês: 1 de "), "the old answers still count: {out}");
    let h = home.history();
    assert!(h.question_log("en").unwrap().is_empty(), "and stay phrase answers");
}

/// #228: the question exercise's conquests show in `progress --print`, read
/// from the boxes a real history rebuilds.
#[test]
fn progress_prints_the_conquered_questions_of_a_seeded_history() {
    let home = Home::new();
    home.config("exercise = \"questions\"\nanswer = \"complete\"\n");
    let h = home.history();
    let how = Answered {
        exercise: Exercise::Questions,
        ask: Some("Anything to drink?".into()),
        tier: Some(Answer::Complete),
        try_number: 1,
        mode: Some(Mode::Recall),
        ..Answered::default()
    };
    // Boxes 1 and 2 the first day, then 1, 3 and 7 days apart: conquered.
    for days_ago in [11, 11, 10, 7, 0] {
        let at = Local::now() - chrono::Duration::days(days_ago);
        let a = Attempt {
            at,
            language: "en".into(),
            say: "Water.".into(),
            meaning: "Água.".into(),
            heard: "water".into(),
            score: 1.0,
            success: true,
        };
        h.record_answer(&a, &how).unwrap();
    }
    let out = stdout(&home.run(&["progress", "--print"]));
    assert!(out.contains("Perguntas por tema:"), "{out}");
    let line = out.lines().find(|l| l.contains("restaurante") && l.contains("conquistadas")).unwrap_or_default();
    assert!(line.contains(" 1 conquistadas · 0 em revisão · de "), "the restaurant line: {line:?}\n{out}");
    home.config("exercise = \"phrases\"\n");
    let phrases = stdout(&home.run(&["progress", "--print"]));
    assert!(!phrases.contains("Perguntas por tema:"), "only in the question exercise: {phrases}");
}

/// #693: the dialogue exercise is read from the config file and asks
/// questions, so `progress` reports them as in the question exercise; its
/// clip stages through the real binary.
#[test]
fn the_dialogue_exercise_loads_from_the_config_and_reports_its_questions() {
    let home = Home::new();
    home.config("exercise = \"dialogues\"\ndialogue_turns = 0\n");
    let out = stdout(&home.run(&["progress", "--print"]));
    assert!(out.contains("Perguntas por tema:"), "{out}");
    home.config("exercise = \"dialogues\"\ndialogue_turns = 9\n");
    let o = home.run(&["progress", "--print"]);
    assert!(!o.status.success() && stderr(&o).contains("dialogue_turns"), "{}", stderr(&o));
    home.config("exercise = \"dialogues\"\n");
    let png = home.dir.path().join("dialogue.png");
    let args = ["snapshot", png.to_str().unwrap(), "--scenario", "dialogue", "--frames", "3"];
    let o = home.run(&[&args[..], &["--width", "200", "--height", "100", "--seconds", "0"]].concat());
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(home.dir.path().join("dialogue-002.png").exists());
}

/// #331: answers recorded before a question was reworded still count:
/// a question conquered under its old wording shows as conquered.
#[test]
fn progress_counts_answers_given_under_a_former_wording_of_the_question() {
    let home = Home::new();
    home.config("exercise = \"questions\"\nanswer = \"complete\"\n");
    let h = home.history();
    let how = Answered {
        exercise: Exercise::Questions,
        ask: Some("Is your English basic, intermediate or advanced?".into()),
        tier: Some(Answer::Complete),
        try_number: 1,
        mode: Some(Mode::Recall),
        ..Answered::default()
    };
    for days_ago in [11, 11, 10, 7, 0] {
        let a = Attempt {
            at: Local::now() - chrono::Duration::days(days_ago),
            language: "en".into(),
            say: "Intermediate.".into(),
            meaning: "Intermediário.".into(),
            heard: "intermediate".into(),
            score: 1.0,
            success: true,
        };
        h.record_answer(&a, &how).unwrap();
    }
    let out = stdout(&home.run(&["progress", "--print"]));
    let line = out.lines().find(|l| l.contains("entrevista") && l.contains("conquistadas")).unwrap_or_default();
    assert!(line.contains(" 1 conquistadas · "), "the interview line: {line:?}\n{out}");
}

/// #340: the questions that need the learner's name count only once there is
/// one: without it they are never asked, so they are not owed either.
#[test]
fn progress_counts_the_questions_that_need_a_name_only_once_the_learner_gives_one() {
    let total = |config: &str| -> usize {
        let home = Home::new();
        home.config(&format!("exercise = \"questions\"\nmax_level = \"PRE-A1\"\n{config}"));
        let out = stdout(&home.run(&["progress", "--print"]));
        let line = out.lines().find(|l| l.contains("entrevista") && l.contains("conquistadas")).unwrap_or_default();
        let of = line.rsplit_once(" de ").map(|(_, n)| n.trim()).unwrap_or_default();
        of.parse().unwrap_or_else(|_| panic!("no total in {line:?}\n{out}"))
    };
    let without = total("");
    let with = total("learner_name = \"Diego\"\nlearner_name_asked = true\n");
    assert_eq!(with, without + 3, "the greeting by name, the self-introduction and the phone screening (#455)");
}

/// #229: the practice streak shows in `progress --print`, counted from a
/// real history: yesterday and today make two days; a miss is no practice.
#[test]
fn progress_prints_the_practice_streak_of_a_seeded_history() {
    let home = Home::new();
    home.config("");
    let h = home.history();
    let answer = |days_ago: i64, success: bool| Attempt {
        at: Local::now() - chrono::Duration::days(days_ago),
        language: "en".into(),
        say: "Water.".into(),
        meaning: "Água.".into(),
        heard: "water".into(),
        score: if success { 1.0 } else { 0.1 },
        success,
    };
    h.record(&answer(1, true)).unwrap();
    let out = stdout(&home.run(&["progress", "--print"]));
    assert!(out.contains("Sequência: 1 dia · pratique hoje"), "alive until midnight: {out}");
    h.record(&answer(0, false)).unwrap();
    assert!(stdout(&home.run(&["progress", "--print"])).contains("pratique hoje"), "a miss is not practice");
    h.record(&answer(0, true)).unwrap();
    let out = stdout(&home.run(&["progress", "--print"]));
    assert!(out.contains("Sequência: 2 dias\n"), "{out}");
}

#[test]
fn assist_asks_the_running_instance_for_help() {
    let home = Home::new();
    let (tx, rx) = mpsc::channel();
    let addr = ipc::serve(0, move |c| tx.send(c).unwrap()).unwrap();
    home.config(&format!("ipc_port = {}\n", addr.port()));
    assert!(home.run(&["assist"]).status.success());
    assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), Command::Assist);
}

#[test]
fn ambient_switches_listening_in_the_running_instance() {
    let home = Home::new();
    let (tx, rx) = mpsc::channel();
    let addr = ipc::serve(0, move |c| tx.send(c).unwrap()).unwrap();
    home.config(&format!("ipc_port = {}\n", addr.port()));
    assert!(home.run(&["ambient"]).status.success());
    assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), Command::Ambient);
}

#[test]
fn flashcard_reaches_the_running_instance() {
    let home = Home::new();
    let (tx, rx) = mpsc::channel();
    let addr = ipc::serve(0, move |c| tx.send(c).unwrap()).unwrap();
    home.config(&format!("ipc_port = {}\n", addr.port()));
    assert!(home.run(&["flashcard"]).status.success());
    assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), Command::Flashcard);
}

#[test]
fn ambient_words_lists_what_was_heard_without_what_the_lessons_taught() {
    let home = Home::new();
    let out = stdout(&home.run(&["ambient", "--words"]));
    assert!(out.contains("Nenhuma palavra ouvida") && out.contains("Ctrl+Alt+O"), "how to start: {out}");
    let h = home.history();
    let now = chrono::Local::now();
    for word in ["bridge", "thanks", "bridge", "wool"] {
        h.hear("en", &[word.to_string()], now).unwrap();
    }
    for _ in 0..2 {
        h.record(&Attempt {
            at: now,
            language: "en".into(),
            say: "Thanks.".into(),
            meaning: "Obrigado.".into(),
            heard: "thanks".into(),
            score: 1.0,
            success: true,
        })
        .unwrap();
    }
    let out = stdout(&home.run(&["ambient", "--words"]));
    let (often, once) = out.split_once("uma vez só").expect("two groups");
    assert!(often.contains("2  bridge") && once.contains("1  wool"), "{out}");
    assert!(!out.contains("thanks") && out.contains("1 que você já sabe"), "known from the lessons: {out}");
}

#[test]
fn an_expression_heard_is_listed_with_its_own_meaning() {
    let home = Home::new();
    let now = chrono::Local::now();
    for said in ["give", "up", "give up", "gave", "up", "give up", "take care of"] {
        home.history().hear("en", &[said.to_string()], now).unwrap();
    }
    let out = stdout(&home.run(&["ambient", "--words"]));
    let line = |word: &str| out.lines().find(|l| l.contains(word)).unwrap_or_default();
    assert!(line(" give up ").contains("2  give up") && line(" give up ").contains("desistir"), "{out}");
    assert!(line("take care of").contains("cuidar de"), "{out}");
    assert!(line(" gave ").contains("1  gave"), "its words count too: {out}");
}

/// A translation server for one request: `delay`, then `meanings` in order.
fn translation_server(meanings: &'static str, delay: Duration) -> (String, mpsc::Receiver<String>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else { return };
        let mut got = String::new();
        while !got.contains("\"target\"") {
            let mut buf = [0; 4096];
            match stream.read(&mut buf) {
                Ok(n) if n > 0 => got.push_str(&String::from_utf8_lossy(&buf[..n])),
                _ => break,
            }
        }
        let _ = tx.send(got);
        std::thread::sleep(delay);
        let body = format!("{{\"translatedText\":{meanings}}}");
        let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    });
    (url, rx)
}

#[test]
fn heard_words_come_with_their_meaning_or_say_they_have_none() {
    let home = Home::new();
    let now = chrono::Local::now();
    for word in ["bridge", "gardens", "water", "right", "zarch", "astad"] {
        home.history().hear("en", &[word.to_string()], now).unwrap();
    }
    let line = |out: &str, word: &str| out.lines().find(|l| l.contains(word)).unwrap_or_default().to_string();
    let out = stdout(&home.run(&["ambient", "--words"]));
    assert!(line(&out, "bridge").contains("ponte"), "{out}");
    assert!(line(&out, "gardens").contains("jardim (garden)"), "a plural by its base: {out}");
    assert!(line(&out, "water").contains("Água"), "the deck's own: {out}");
    assert!(line(&out, "right").contains("certo"), "the common meaning, not the lesson's: {out}");
    assert!(line(&out, "zarch").contains("sem significado"), "{out}");
    assert!(out.contains("WikDict") && out.contains("CC BY-SA"), "the sources are credited: {out}");

    let (url, rx) = translation_server(r#"["palavra nova","zarch"]"#, Duration::ZERO);
    home.config(&format!("translate_url = \"{url}\"\n"));
    let out = stdout(&home.run(&["ambient", "--words"]));
    let sent = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(sent.contains("astad") && sent.contains("zarch"), "{sent}");
    assert!(!sent.contains("bridge") && !sent.contains("garden"), "only what has no meaning: {sent}");
    assert!(line(&out, "astad").contains("palavra nova"), "{out}");
    assert!(line(&out, "zarch").contains("sem significado"), "handed back as it was: {out}");

    // Nobody listens there any more: the list comes all the same.
    let o = home.run(&["ambient", "--words"]);
    let out = stdout(&o);
    assert!(o.status.success() && line(&out, "bridge").contains("ponte"), "{out}");
    assert!(line(&out, "astad").contains("sem significado") && out.contains("servidor de tradução"), "{out}");
}

#[test]
fn progress_opens_the_panel_of_a_running_instance() {
    let home = Home::new();
    let (tx, rx) = mpsc::channel();
    let addr = ipc::serve(0, move |c| tx.send(c).unwrap()).unwrap();
    home.config(&format!("ipc_port = {}\n", addr.port()));
    let o = home.run(&["progress"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), Command::Progress);
    assert!(stdout(&o).is_empty(), "the panel shows it, not the terminal");
}

#[test]
fn starting_again_opens_the_running_apps_panel_instead_of_failing() {
    let home = Home::new();
    let (tx, rx) = mpsc::channel();
    let addr = ipc::serve(0, move |c| tx.send(c).unwrap()).unwrap();
    home.config(&format!("ipc_port = {}\n", addr.port()));
    let o = home.run(&[]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), Command::Menu);
    let native = Settings::default().native;
    assert!(stdout(&o).contains(T::AlreadyRunning.get(native)), "{}", stdout(&o));
}

#[test]
fn starting_on_a_port_another_program_holds_names_the_port_and_where_to_change_it() {
    let home = Home::new();
    // Holds the port and never answers, like a program that is not snowlearner.
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = held.local_addr().unwrap().port();
    home.config(&format!("ipc_port = {port}\n"));
    let o = home.run(&[]);
    assert!(!o.status.success());
    let err = stderr(&o);
    assert!(err.contains(&port.to_string()) && err.contains("ipc_port"), "{err}");
    assert!(err.contains("config.toml"), "says which file to edit: {err}");
    assert!(!err.contains("already running"), "nothing else was running: {err}");
}

impl Home {
    /// `setup` without touching the real desktop: no GNOME, launcher in the temp home.
    fn setup(&self, args: &[&str]) -> Output {
        Proc::new(env!("CARGO_BIN_EXE_snowlearner"))
            .arg("setup")
            .args(args)
            .env("SNOWLEARNER_HOME", self.dir.path())
            .env("XDG_DATA_HOME", self.dir.path().join("xdg"))
            .env_remove("XDG_CURRENT_DESKTOP")
            .output()
            .expect("running snowlearner setup")
    }
}

#[test]
fn setup_writes_the_config_with_the_chosen_language_and_a_launcher() {
    let home = Home::new();
    let o = home.setup(&["--lang", "es", "--no-model"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let config = std::fs::read_to_string(home.dir.path().join("config/config.toml")).unwrap();
    assert!(config.contains("learning = \"es\""), "{config}");
    let out = stdout(&o);
    assert!(out.contains("Pronto!"), "{out}");
    assert!(out.contains("reconhecimento  pulado"), "{out}");
    if cfg!(all(unix, not(target_os = "macos"))) {
        let entry = std::fs::read_to_string(home.dir.path().join("xdg/applications/snowlearner.desktop")).unwrap();
        assert!(entry.contains(env!("CARGO_BIN_EXE_snowlearner").rsplit('/').next().unwrap()), "{entry}");
    }
    let progress = stdout(&home.run(&["progress", "--print"]));
    assert!(progress.contains("espanhol"), "setup's language is used afterwards: {progress}");
}

#[test]
fn setup_shows_the_mage_in_the_app_menu_and_rewrites_it_every_time() {
    if !cfg!(all(unix, not(target_os = "macos"))) {
        return;
    }
    use snowlearner::render::{icon, png_out};
    let home = Home::new();
    for _ in 0..2 {
        let o = home.setup(&["--no-model"]);
        assert!(o.status.success(), "{}", stderr(&o));
        assert!(!stdout(&o).contains("! ícone"), "{}", stdout(&o));
    }
    let entry = std::fs::read_to_string(home.dir.path().join("xdg/applications/snowlearner.desktop")).unwrap();
    let path = entry.lines().find_map(|l| l.strip_prefix("Icon=")).expect("an Icon= line");
    let png = std::fs::read(path).unwrap_or_else(|e| panic!("Icon={path} must exist: {e}"));
    let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
    let mut px = vec![0u8; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut px).unwrap();
    px.truncate(info.buffer_size());
    let art = snowlearner::scene::mage::portrait();
    assert_eq!((info.width, info.height), (art.w as u32 * icon::PNG_SCALE, art.h as u32 * icon::PNG_SCALE));
    assert_eq!(px, png_out::upscale(&art, icon::PNG_SCALE), "the menu icon is the mage");
}

#[test]
fn setup_again_keeps_the_existing_config() {
    let home = Home::new();
    home.config("learning = \"es\"\ndaily_goal = 7\n");
    let o = home.setup(&["--no-model"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).contains("(mantida)"));
    let config = std::fs::read_to_string(home.dir.path().join("config/config.toml")).unwrap();
    assert_eq!(config, "learning = \"es\"\ndaily_goal = 7\n", "user edits untouched");
}

#[test]
fn setup_rejects_an_unknown_language_before_changing_anything() {
    let home = Home::new();
    let o = home.setup(&["--lang", "klingon", "--no-model"]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("klingon"), "{}", stderr(&o));
    assert!(!home.dir.path().join("config/config.toml").exists());
}

/// #587: Brazilian speakers can learn Dutch from their first words.
#[test]
fn a_brazilian_speaker_can_learn_dutch() {
    let home = Home::new();
    let o = home.setup(&["--lang", "nl", "--no-model"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let config = std::fs::read_to_string(home.dir.path().join("config/config.toml")).unwrap();
    assert!(config.contains("learning = \"nl\""), "{config}");
    let progress = stdout(&home.run(&["progress", "--print"]));
    assert!(progress.contains("holandês"), "{progress}");
    let decks = stdout(&home.run(&["decks"]));
    assert!(decks.lines().any(|l| l.contains("Hallo.") && l.contains("Olá.")), "{decks}");
}

/// #588: English speakers learn Dutch too, every meaning in English.
#[test]
fn an_english_speaker_can_learn_dutch() {
    let home = Home::new();
    let o = home.setup(&["--native", "en", "--lang", "nl", "--no-model"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let config = std::fs::read_to_string(home.dir.path().join("config/config.toml")).unwrap();
    assert!(config.contains("learning = \"nl\""), "{config}");
    let decks = stdout(&home.run(&["decks"]));
    assert!(decks.contains("[en → nl]"), "{decks}");
    assert!(decks.lines().any(|l| l.contains("Hallo.") && l.contains("Hello.")), "{decks}");
    assert!(!decks.contains("Olá."), "no Portuguese meanings: {decks}");
}

#[test]
fn an_english_speaker_gets_spanish_meanings_in_english() {
    let o = Home::new().run(&["decks", "--native", "en", "--learning", "es"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("[en → es]"), "{out}");
    assert!(out.lines().any(|l| l.contains("Hola.") && l.contains("Hello.")), "{out}");
    assert!(!out.contains("Olá."), "no Portuguese meanings: {out}");
}

#[test]
fn an_english_speaker_can_learn_brazilian_portuguese() {
    let home = Home::new();
    let o = home.setup(&["--native", "en", "--lang", "pt-BR", "--no-model"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let config = std::fs::read_to_string(home.dir.path().join("config/config.toml")).unwrap();
    assert!(config.contains("native = \"en\"") && config.contains("learning = \"pt-BR\""), "{config}");
    let progress = stdout(&home.run(&["progress", "--print"]));
    assert!(progress.contains("Progress in Portuguese"), "{progress}");
    assert!(progress.contains("Current stage: words"), "{progress}");
    let decks = stdout(&home.run(&["decks"]));
    assert!(decks.lines().any(|l| l.contains("Oi.") && l.contains("Hi.")), "{decks}");
}

#[test]
fn your_own_language_is_checked_before_anything_runs() {
    let home = Home::new();
    let o = home.run(&["decks", "--native", "fr"]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("--native"), "{}", stderr(&o));
    let o = home.run(&["decks", "--native", "en"]);
    assert!(!o.status.success(), "English is the default deck: an English speaker can't learn it");
    assert!(stderr(&o).contains("own language"), "{}", stderr(&o));
    let o = home.setup(&["--lang", "pt-BR", "--no-model"]);
    assert!(!o.status.success(), "pt-BR speakers don't learn pt-BR");
    assert!(!home.dir.path().join("config/config.toml").exists());
}

/// Starts the app where no window can open: it reads its history, then ends.
#[cfg(all(unix, not(target_os = "macos")))]
fn start_without_a_display(home: &Home) {
    home.config(&format!("ipc_port = {}\n", free_port()));
    let o = Proc::new(env!("CARGO_BIN_EXE_snowlearner"))
        .arg("run")
        .env("SNOWLEARNER_HOME", home.dir.path())
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("WAYLAND_SOCKET")
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert!(stderr(&o).contains("could not open a window"), "{}", stderr(&o));
}

#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn a_first_installation_keeps_its_version_and_an_older_one_never_replaces_a_newer() {
    let home = Home::new();
    start_without_a_display(&home);
    let seen = || home.history().meta(LAST_SEEN_KEY).unwrap();
    assert_eq!(seen().as_deref(), Some(env!("CARGO_PKG_VERSION")), "nothing to show: recorded on the first start");
    start_without_a_display(&home);
    assert_eq!(seen().as_deref(), Some(env!("CARGO_PKG_VERSION")));
    home.history().set_meta(LAST_SEEN_KEY, "999.0.0").unwrap();
    start_without_a_display(&home);
    assert_eq!(seen().as_deref(), Some("999.0.0"), "the running version is the older one");
}

/// Between releases the file already has the next version's section, and the
/// command refuses it (#582); on the release branch it prints the text.
#[test]
fn release_notes_prints_the_text_of_this_versions_release() {
    let o = Home::new().run(&["release-notes"]);
    match ReleaseNotes::built_in().release_text(Version::running()) {
        Ok(text) => {
            assert!(o.status.success(), "{}", stderr(&o));
            assert_eq!(stdout(&o), text);
            assert!(stdout(&o).contains("Instale com um comando: veja o README."), "{}", stdout(&o));
        }
        Err(e) => {
            assert!(!o.status.success(), "{}", stdout(&o));
            assert!(stderr(&o).contains(&e.to_string()), "{}", stderr(&o));
            assert!(stdout(&o).is_empty(), "nothing for the release when it is refused: {}", stdout(&o));
        }
    }
}

/// The helper of an update (#576) only runs as the program an update kept.
#[test]
fn finishing_an_update_with_none_under_way_changes_nothing() {
    let home = Home::new();
    let bin = home.dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let o = Proc::new(env!("CARGO_BIN_EXE_snowlearner"))
        .args(["finish-update", "--port", &free_port().to_string()])
        .env("SNOWLEARNER_HOME", home.dir.path().join("home"))
        .env("SNOWLEARNER_BIN_DIR", &bin)
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert!(stderr(&o).contains("no update to finish"), "{}", stderr(&o));
    assert_eq!(std::fs::read_dir(&bin).unwrap().count(), 0);
    let help = stdout(&home.run(&["--help"]));
    assert!(!help.contains("finish-update") && !help.contains("update-failed"), "hidden: {help}");
}

/// An update whose new version closes at once: the helper, run from the
/// previous program as the app does, puts that one back and opens it again
/// telling it the update failed (#576).
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn a_new_version_that_does_not_start_is_replaced_by_the_previous_one() {
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new();
    let bin = home.dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let said = home.dir.path().join("said");
    let new = format!("#!/bin/sh\necho \"new $*\" >> '{}'\nexit 1\n", said.display());
    std::fs::write(bin.join("snowlearner"), new).unwrap();
    std::fs::set_permissions(bin.join("snowlearner"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::copy(env!("CARGO_BIN_EXE_snowlearner"), bin.join("snowlearner.previous")).unwrap();
    let o = Proc::new(bin.join("snowlearner.previous"))
        .args(["finish-update", "--port", &free_port().to_string(), "--mode", "window"])
        .env("SNOWLEARNER_HOME", home.dir.path().join("home"))
        .env("SNOWLEARNER_BIN_DIR", &bin)
        // The previous version opens again: with no display it cannot show a window.
        .env("DISPLAY", "")
        .env("WAYLAND_DISPLAY", "")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(std::fs::read_to_string(&said).unwrap(), "new --mode window\n");
    let back = std::fs::read(bin.join("snowlearner")).unwrap();
    assert!(back == std::fs::read(env!("CARGO_BIN_EXE_snowlearner")).unwrap(), "the previous program is back");
    let mut left: Vec<String> =
        std::fs::read_dir(&bin).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    left.sort();
    assert_eq!(left, ["snowlearner"]);
}

// ---------------------------------------------------------------- lesson sets (#620)

/// A home whose config points `ipc_port` at a closed port: a `pack` command
/// never reaches an app the developer has running.
fn pack_home(extra: &str) -> Home {
    let home = Home::new();
    home.config(&format!("ipc_port = {}\n{extra}", free_port()));
    home
}

fn set_src(id: &str, says: &[(&str, &str)]) -> String {
    let mut src = format!("[pack]\nid = '{id}'\ntitle = 'Plantão de SRE'\nlanguage = 'en'\nnative = 'pt-BR'\n");
    for (level, say) in says {
        src.push_str(&format!(
            "\n[[phrase]]\ntopic = 'plantão de sre'\nlevel = '{level}'\nsituation = 'O alarme toca.'\nsay = \"{say}\"\nmeaning = 'significado'\n"
        ));
    }
    src
}

fn write(home: &Home, name: &str, src: &str) -> String {
    let path = home.dir.path().join(name);
    std::fs::write(&path, src).unwrap();
    path.display().to_string()
}

fn installed(home: &Home, id: &str) -> std::path::PathBuf {
    home.dir.path().join(format!("config/decks/packs/{id}.toml"))
}

#[test]
fn pack_check_refuses_a_bad_set_and_lists_every_finding_as_json() {
    let home = pack_home("");
    let long = ["word"; 8].join(" ");
    let file = write(
        &home,
        "set.toml",
        &set_src("sre-on-call", &[("PRE-A1", "Pager"), ("A1", &long), ("A2", "Is breakfast included?")]),
    );
    let o = home.run(&["pack", "check", &file, "--json"]);
    assert!(!o.status.success(), "a refusal exits non-zero");
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert_eq!(v["ok"], false);
    let codes: Vec<&str> = v["findings"].as_array().unwrap().iter().map(|f| f["code"].as_str().unwrap()).collect();
    assert_eq!(codes, ["over_cap"], "a refused set stops at its refusals");
    let f = &v["findings"][0];
    assert_eq!((f["phrase"].as_u64(), f["field"].as_str(), f["refuses"].as_bool()), (Some(2), Some("say"), Some(true)));
    assert!(f["message"].as_str().unwrap().contains("no A1 cabem 7"), "{f}");
}

#[test]
fn pack_check_refuses_a_set_that_excuses_a_long_lesson() {
    let home = pack_home("");
    let long = ["word"; 9].join(" ");
    let src = set_src("sre-on-call", &[("PRE-A1", "Pager"), ("A1", &long)])
        .replace("say = \"word", "oversize = 'it must be long'\nsay = \"word");
    let file = write(&home, "set.toml", &src);
    let o = home.run(&["pack", "check", &file, "--json"]);
    assert!(!o.status.success(), "`oversize` is for the app's own lessons");
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).unwrap();
    let f = v["findings"].as_array().unwrap().iter().find(|f| f["code"] == "oversize").expect("an oversize finding");
    assert_eq!(f["phrase"].as_u64(), Some(2));
    assert!(f["message"].as_str().unwrap().contains("Encurte a lição"), "{f}");
}

#[test]
fn pack_check_passes_with_warnings_only_and_says_so_in_plain_words() {
    let home = pack_home("");
    let file =
        write(&home, "set.toml", &set_src("sre-on-call", &[("PRE-A1", "Pager"), ("A2", "Is breakfast included?")]));
    let o = home.run(&["pack", "check", &file]);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("Lição 2 (Is breakfast included?): as lições do app já ensinam isso"), "{out}");
    assert!(out.contains("Tudo certo: 1 lições prontas."), "{out}");
    let json = home.run(&["pack", "check", &file, "--json"]);
    let v: serde_json::Value = serde_json::from_str(&stdout(&json)).unwrap();
    assert_eq!((v["ok"].as_bool(), v["lessons"].as_u64()), (Some(true), Some(1)));
    assert_eq!(v["findings"][0]["code"], "duplicate_of_deck");
    assert_eq!(v["findings"][0]["drops_lesson"], true);
    assert!(!installed(&home, "sre-on-call").exists(), "check never installs");
}

#[test]
fn pack_add_installs_a_set_that_list_and_decks_then_show() {
    let home = pack_home("");
    let file = write(&home, "set.toml", &set_src("sre-on-call", &[("PRE-A1", "Pager"), ("A1", "The pager went off")]));
    let o = home.run(&["pack", "add", &file]);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("Adicionado: Plantão de SRE (português → inglês), 2 lições."), "{out}");
    let dest = installed(&home, "sre-on-call");
    assert!(
        out.contains(&format!("snowlearner pack add {}", dest.display())),
        "the share line names the installed file: {out}"
    );
    assert!(out.contains("O app não está aberto"), "no app running is not an error: {out}");
    assert!(dest.exists());
    let list = stdout(&home.run(&["pack", "list"]));
    assert!(list.contains("Plantão de SRE [sre-on-call]") && list.contains("2 lições (PRE-A1 1 · A1 1)"), "{list}");
    assert!(stdout(&home.run(&["decks"])).contains("The pager went off"));
}

#[test]
fn a_set_whose_topic_the_app_took_later_still_loads_and_list_says_where_it_went() {
    // Installed before a release brought a built-in topic of the same name: it must not vanish.
    let home = pack_home("");
    let src = set_src("sre-on-call", &[("PRE-A1", "Pager"), ("A1", "The pager went off")])
        .replace("plantão de sre", "trabalho");
    let dest = installed(&home, "sre-on-call");
    std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
    std::fs::write(&dest, &src).unwrap();
    assert!(
        !home.run(&["pack", "check", &dest.display().to_string()]).status.success(),
        "new sets still pick their own topic"
    );
    let list = stdout(&home.run(&["pack", "list"]));
    assert!(list.contains("Plantão de SRE [sre-on-call]") && list.contains("2 lições"), "{list}");
    assert!(list.contains("\"trabalho\" agora é um tema do app") && list.contains("\"plantão de sre\""), "{list}");
    assert!(stdout(&home.run(&["decks"])).contains("The pager went off"));
}

#[test]
fn a_set_turned_off_leaves_the_lessons_and_list_says_so_and_on_brings_it_back() {
    let home = pack_home("disabled_sets = [\"sre-on-call\"]\n");
    let file = write(&home, "set.toml", &set_src("sre-on-call", &[("PRE-A1", "Pager"), ("A1", "The pager went off")]));
    assert!(home.run(&["pack", "add", &file]).status.success());
    assert!(!stdout(&home.run(&["decks"])).contains("The pager went off"), "off: out of the lessons");
    let list = stdout(&home.run(&["pack", "list"]));
    assert!(list.contains("2 lições (PRE-A1 1 · A1 1)") && list.contains("desligado"), "still listed, marked: {list}");
    home.config(&format!("ipc_port = {}\n", free_port()));
    assert!(stdout(&home.run(&["decks"])).contains("The pager went off"), "on again");
    assert!(!stdout(&home.run(&["pack", "list"])).contains("desligado"));
}

#[test]
fn pack_add_refuses_a_bad_set_and_writes_nothing() {
    let home = pack_home("");
    let src = set_src("sre-on-call", &[("PRE-A1", "Pager")]).replace("plantão de sre", "trabalho");
    let o = home.run(&["pack", "add", &write(&home, "set.toml", &src)]);
    assert!(!o.status.success());
    assert!(stdout(&o).contains("o tema \"trabalho\" já existe no app"), "{}", stdout(&o));
    assert!(stderr(&o).contains("O conjunto não foi adicionado"), "{}", stderr(&o));
    assert!(!installed(&home, "sre-on-call").exists());
}

#[test]
fn adding_the_same_set_again_needs_replace_and_keeps_the_old_one_until_then() {
    let home = pack_home("");
    home.run(&["pack", "add", &write(&home, "v1.toml", &set_src("sre-on-call", &[("PRE-A1", "Pager")]))]);
    let v2 = write(&home, "v2.toml", &set_src("sre-on-call", &[("PRE-A1", "Pager"), ("PRE-A1", "Outage")]));
    let o = home.run(&["pack", "add", &v2]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("--replace"), "{}", stderr(&o));
    assert!(!std::fs::read_to_string(installed(&home, "sre-on-call")).unwrap().contains("Outage"), "unchanged");
    let o = home.run(&["pack", "add", &v2, "--replace"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).contains("2 lições"), "its own old lessons are no repeats: {}", stdout(&o));
    assert!(std::fs::read_to_string(installed(&home, "sre-on-call")).unwrap().contains("Outage"));
}

#[test]
fn removing_a_set_keeps_the_learners_history_for_when_it_comes_back() {
    let home = pack_home("");
    let file = write(&home, "set.toml", &set_src("sre-on-call", &[("PRE-A1", "Pager")]));
    home.run(&["pack", "add", &file]);
    home.history()
        .record(&Attempt {
            at: Local::now(),
            language: "en".into(),
            say: "Pager".into(),
            meaning: "m".into(),
            heard: "pager".into(),
            score: 1.0,
            success: true,
        })
        .unwrap();
    let o = home.run(&["pack", "remove", "sre-on-call"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).contains("Removido: Plantão de SRE. Seu progresso fica guardado."), "{}", stdout(&o));
    assert!(!installed(&home, "sre-on-call").exists());
    assert!(home.history().stats("en", Local::now().date_naive()).unwrap().contains_key("Pager"));
    assert!(home.run(&["pack", "add", &file]).status.success(), "it can come back");
    let gone = home.run(&["pack", "remove", "sre-on-call-2"]);
    assert!(!gone.status.success() && stderr(&gone).contains("snowlearner pack list"), "{}", stderr(&gone));
}

#[test]
fn an_unfinished_interview_is_listed_with_its_stage_and_can_be_deleted() {
    let home = pack_home("");
    let drafts = home.dir.path().join("config/decks/drafts");
    std::fs::create_dir_all(&drafts).unwrap();
    std::fs::write(drafts.join("climbing.interview.toml"), "stage = 'proposal'\ntheme = 'escalada'\n").unwrap();
    std::fs::write(drafts.join("climbing.toml"), "[pack]\n").unwrap();
    std::fs::write(drafts.join("broken.interview.toml"), "[[[").unwrap();
    let list = stdout(&home.run(&["pack", "list"]));
    assert!(list.contains("climbing: escalada (parou em: proposal)"), "{list}");
    assert!(list.contains("broken: rascunho ilegível"), "a broken draft is listed, never fatal: {list}");
    let o = home.run(&["pack", "remove", "climbing", "--draft"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(!drafts.join("climbing.toml").exists() && !drafts.join("climbing.interview.toml").exists());
    assert!(!home.run(&["pack", "remove", "climbing", "--draft"]).status.success(), "nothing left to delete");
}

#[test]
fn pack_context_makes_the_drafts_folder_an_agent_writes_into() {
    // Found live (#621): the skill's first draft save failed on a fresh install.
    let home = pack_home("");
    let o = home.run(&["pack", "context", "--json"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).unwrap();
    let drafts = std::path::PathBuf::from(v["drafts_dir"].as_str().unwrap());
    assert!(drafts.is_dir(), "{} must exist before the agent saves a draft", drafts.display());
}

#[test]
fn pack_context_gives_an_agent_what_it_needs_and_no_lesson_text() {
    let home = pack_home("max_level = 'A2'\n");
    home.run(&["pack", "add", &write(&home, "set.toml", &set_src("sre-on-call", &[("PRE-A1", "Zebracorn pager")]))]);
    let o = home.run(&["pack", "context", "--json"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        (v["learning"].as_str(), v["native"].as_str(), v["max_level"].as_str()),
        (Some("en"), Some("pt-BR"), Some("A2"))
    );
    assert_eq!(v["caps"]["hard"]["A1"]["say"], 7);
    assert_eq!(v["caps"]["question"]["PRE-A1"]["ask"], 5);
    let in_use: Vec<&str> = v["topics_in_use"].as_array().unwrap().iter().map(|t| t.as_str().unwrap()).collect();
    assert!(in_use.contains(&"trabalho") && in_use.contains(&"work") && in_use.contains(&"plantão de sre"));
    assert_eq!(v["sets"][0]["id"], "sre-on-call");
    assert_eq!(v["sets"][0]["lessons"], 1);
    assert!(
        v["packs_dir"].as_str().unwrap().ends_with("packs") && v["drafts_dir"].as_str().unwrap().ends_with("drafts")
    );
    assert!(!out.contains("Zebracorn"), "no lesson text reaches the agent");
    assert!(!out.contains("Sorry, you're on mute"), "nor the deck's");
}

#[test]
fn pack_messages_follow_the_learners_own_language() {
    let home = pack_home("native = 'en'\nlearning = 'pt-BR'\n");
    let src = "[pack]\nid = 'surf'\ntitle = 'Surf trip'\nlanguage = 'pt-BR'\nnative = 'en'\n\n[[phrase]]\ntopic = 'surf'\n\
               situation = 'At the beach.'\nsay = 'Prancha'\nmeaning = 'Board'\n";
    let o = home.run(&["pack", "check", &write(&home, "surf.toml", src)]);
    assert!(!o.status.success());
    assert!(stdout(&o).contains("Lesson 1 (Prancha): no level. Every lesson needs one."), "{}", stdout(&o));
    assert!(stderr(&o).contains("As it is, the set won't load"), "{}", stderr(&o));
}

#[test]
fn pack_add_and_remove_tell_a_running_app_to_reload() {
    let home = Home::new();
    let (tx, rx) = mpsc::channel();
    let addr = ipc::serve(0, move |c| tx.send(c).unwrap()).unwrap();
    home.config(&format!("ipc_port = {}\n", addr.port()));
    let o = home.run(&["pack", "add", &write(&home, "set.toml", &set_src("sre-on-call", &[("PRE-A1", "Pager")]))]);
    assert!(stdout(&o).contains("O app já mostra as lições."), "{}", stdout(&o));
    assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), Command::Reload);
    home.run(&["pack", "remove", "sre-on-call"]);
    assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), Command::Reload);
}

// pack from a link (#624)

/// A local server for `pack add <link>`: `/set.toml` holds `set`, `/big` holds
/// more than a set may take, `/hop/N` redirects N times before reaching the set.
/// It counts what it was asked, to show a refused link is never fetched.
struct SetServer {
    base: String,
    asked: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl SetServer {
    fn start(set: String) -> SetServer {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = asked.clone();
        std::thread::spawn(move || {
            for mut s in listener.incoming().flatten() {
                counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let mut buf = [0u8; 2048];
                let n = std::io::Read::read(&mut s, &mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).into_owned();
                let path = head.split_whitespace().nth(1).unwrap_or("/").to_string();
                let reply = if path == "/set.toml" {
                    ok(set.as_bytes())
                } else if path == "/big" {
                    ok(&vec![b'#'; 600 * 1024])
                } else if let Some(left) = path.strip_prefix("/hop/").and_then(|n| n.parse::<u32>().ok()) {
                    let next = if left <= 1 { "/set.toml".to_string() } else { format!("/hop/{}", left - 1) };
                    format!("HTTP/1.1 302 Found\r\nLocation: {next}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .into_bytes()
                } else {
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
                };
                let _ = std::io::Write::write_all(&mut s, &reply);
            }
        });
        fn ok(body: &[u8]) -> Vec<u8> {
            let mut r =
                format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).into_bytes();
            r.extend_from_slice(body);
            r
        }
        SetServer { base, asked }
    }

    fn asked(&self) -> usize {
        self.asked.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// `pack add` with the debug-only switch that lets a test serve a set locally.
fn add_local(home: &Home, link: &str) -> Output {
    Proc::new(env!("CARGO_BIN_EXE_snowlearner"))
        .args(["pack", "add", link])
        .env("SNOWLEARNER_HOME", home.dir.path())
        .env("SNOWLEARNER_TEST_LOCAL_LINKS", "1")
        .output()
        .expect("running snowlearner")
}

fn link_set() -> String {
    set_src("sre-on-call", &[("PRE-A1", "Pager"), ("A1", "The pager is ringing")])
}

#[test]
fn pack_add_installs_a_set_from_a_link_and_says_what_it_holds_first() {
    let home = pack_home("");
    let server = SetServer::start(link_set());
    let o = add_local(&home, &format!("{}/set.toml", server.base));
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    let found = out.find("No link: Plantão de SRE (português → inglês), 2 lições.").expect(&out);
    assert!(found < out.find("Adicionado:").expect(&out), "what the link holds comes before installing: {out}");
    assert_eq!(std::fs::read_to_string(installed(&home, "sre-on-call")).unwrap(), link_set(), "stored as fetched");

    let again = add_local(&home, &format!("{}/set.toml", server.base));
    assert!(!again.status.success(), "the --replace rule is the same as for a file");
    assert!(stderr(&again).contains("--replace"), "{}", stderr(&again));
}

#[test]
fn pack_add_refuses_a_link_that_is_not_https_without_asking_it() {
    let home = pack_home("");
    let server = SetServer::start(link_set());
    let o = home.run(&["pack", "add", &format!("{}/set.toml", server.base)]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("Só links https são aceitos"), "{}", stderr(&o));
    assert_eq!(server.asked(), 0, "nothing was downloaded");
    assert!(!installed(&home, "sre-on-call").exists());
}

#[test]
fn pack_add_refuses_a_link_to_this_machine_without_asking_it() {
    let home = pack_home("");
    let server = SetServer::start(link_set());
    let port = server.base.rsplit(':').next().unwrap().to_string();
    for link in [
        format!("https://127.0.0.1:{port}/set.toml"),
        format!("https://localhost:{port}/set.toml"),
        format!("https://[::1]:{port}/x"),
    ] {
        let o = home.run(&["pack", "add", &link]);
        assert!(!o.status.success(), "{link}");
        assert!(stderr(&o).contains("aponta para este computador ou a rede local"), "{link}: {}", stderr(&o));
    }
    assert_eq!(server.asked(), 0, "a private host is never contacted");
}

#[test]
fn pack_add_refuses_a_link_bigger_than_a_set_can_be() {
    let home = pack_home("");
    let server = SetServer::start(link_set());
    let o = add_local(&home, &format!("{}/big", server.base));
    assert!(!o.status.success());
    assert!(stderr(&o).contains("O arquivo do link passa de 512 KB"), "{}", stderr(&o));
    assert!(
        !home.dir.path().join("config/decks/packs").exists()
            || std::fs::read_dir(home.dir.path().join("config/decks/packs")).unwrap().next().is_none()
    );
}

#[test]
fn pack_add_follows_three_redirects_and_refuses_a_fourth() {
    let home = pack_home("");
    let server = SetServer::start(link_set());
    let o = add_local(&home, &format!("{}/hop/3", server.base));
    assert!(o.status.success(), "three hops reach the set: {}", stderr(&o));

    let home = pack_home("");
    let o = add_local(&home, &format!("{}/hop/4", server.base));
    assert!(!o.status.success());
    assert!(stderr(&o).contains("O link redireciona vezes demais (mais de 3)"), "{}", stderr(&o));
    assert!(!installed(&home, "sre-on-call").exists());
}

/// `skill install` with a fake home and agent config dir, so nothing reaches the real ones.
fn skill_install(
    home: &Home,
    fake_home: &std::path::Path,
    claude_dir: Option<&std::path::Path>,
    args: &[&str],
) -> Output {
    let mut cmd = Proc::new(env!("CARGO_BIN_EXE_snowlearner"));
    cmd.args(["skill", "install"]).args(args).env("SNOWLEARNER_HOME", home.dir.path()).env("HOME", fake_home);
    match claude_dir {
        Some(d) => cmd.env("CLAUDE_CONFIG_DIR", d),
        None => cmd.env_remove("CLAUDE_CONFIG_DIR"),
    };
    cmd.output().expect("running snowlearner")
}

const SKILL: &str = include_str!("../skills/snowlearner-lessons/SKILL.md");

#[test]
fn skill_install_writes_the_embedded_skill_into_the_dir_asked() {
    let (home, fake) = (Home::new(), tempfile::tempdir().unwrap());
    let dir = fake.path().join("my-agent-skills");
    let o = skill_install(&home, fake.path(), None, &["--dir", dir.to_str().unwrap()]);
    assert!(o.status.success(), "{}", stderr(&o));
    let file = dir.join("snowlearner-lessons/SKILL.md");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), SKILL, "the file is the skill this binary embeds");
    assert!(stdout(&o).contains("/snowlearner-lessons"), "it says what to type next: {}", stdout(&o));
    assert!(!fake.path().join(".claude").exists(), "--dir writes nowhere else");
}

#[test]
fn skill_install_follows_the_agents_config_dir_then_falls_back_to_home() {
    let (home, fake) = (Home::new(), tempfile::tempdir().unwrap());
    let claude = fake.path().join(".claude-personal");
    assert!(skill_install(&home, fake.path(), Some(&claude), &[]).status.success());
    assert!(claude.join("skills/snowlearner-lessons/SKILL.md").exists(), "CLAUDE_CONFIG_DIR wins");
    assert!(!fake.path().join(".claude").exists());
    assert!(skill_install(&home, fake.path(), None, &[]).status.success());
    assert!(fake.path().join(".claude/skills/snowlearner-lessons/SKILL.md").exists(), "else ~/.claude/skills");
}

#[test]
fn skill_install_replaces_an_older_copy_and_says_when_nothing_changed() {
    let (home, fake) = (Home::new(), tempfile::tempdir().unwrap());
    let dir = fake.path().join("skills");
    let file = dir.join("snowlearner-lessons/SKILL.md");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "an old skill").unwrap();
    let o = skill_install(&home, fake.path(), None, &["--dir", dir.to_str().unwrap()]);
    assert!(stdout(&o).contains("Atualizei"), "{}", stdout(&o));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), SKILL);
    let again = skill_install(&home, fake.path(), None, &["--dir", dir.to_str().unwrap()]);
    assert!(stdout(&again).contains("atualizada"), "{}", stdout(&again));
}

#[test]
fn skill_install_speaks_the_learners_language() {
    let (home, fake) = (Home::new(), tempfile::tempdir().unwrap());
    home.config("native = \"en\"\nlearning = \"es\"\n");
    let o = skill_install(&home, fake.path(), None, &["--dir", fake.path().to_str().unwrap()]);
    assert!(stdout(&o).contains("Done: the lessons interview is at"), "{}", stdout(&o));
}

#[test]
fn doctor_says_whether_the_lessons_skill_is_installed() {
    let (home, fake) = (Home::new(), tempfile::tempdir().unwrap());
    let doctor = || {
        Proc::new(env!("CARGO_BIN_EXE_snowlearner"))
            .arg("doctor")
            .env("SNOWLEARNER_HOME", home.dir.path())
            .env("HOME", fake.path())
            .env_remove("CLAUDE_CONFIG_DIR")
            .output()
            .unwrap()
    };
    assert!(stdout(&doctor()).contains("skill         not installed"), "{}", stdout(&doctor()));
    skill_install(&home, fake.path(), None, &[]);
    assert!(stdout(&doctor()).contains("ok skill"), "{}", stdout(&doctor()));
}
