//! Asks whether a newer version is out (#571): the one request the app makes
//! on its own. It says nothing about the learner, gives up soon and never
//! updates anything. The network stays here; which notes count and when the
//! notice shows are decided in `app::release_notes` and `app::update_notice`.

use crate::app::release_notes::{Note, ReleaseNotes, Version};
use anyhow::{Result, anyhow, bail};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Where the files of the newest release are, as the installers have it.
const NEWEST_RELEASE: &str = "https://github.com/AxeForging/snowlearner/releases/latest/download";
/// Another address for them, as in `install.sh`: mirrors and tests.
const BASE_ENV: &str = "SNOWLEARNER_DOWNLOAD_BASE";
const NOTES_FILE: &str = "release-notes.toml";

/// The archive the installer downloads here; None where no release has one.
pub(crate) const ARCHIVE: Option<&str> = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some("snowlearner-x86_64-unknown-linux-gnu.tar.gz")
} else if cfg!(all(windows, target_arch = "x86_64")) {
    Some("snowlearner-x86_64-pc-windows-msvc.zip")
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some("snowlearner-aarch64-apple-darwin.tar.gz")
} else {
    None
};

/// A build made while working on the app: it never asks.
pub const DEVELOPMENT: bool = cfg!(debug_assertions);

/// How far the check goes before it counts as no answer.
#[derive(Debug, Clone, Copy)]
struct Limits {
    connect: Duration,
    /// Each request, from the name of the server to the last byte.
    whole: Duration,
    /// Bytes of the notes file. Every version adds about 500 of them.
    notes: u64,
}

const LIMITS: Limits = Limits { connect: Duration::from_secs(5), whole: Duration::from_secs(15), notes: 4 << 20 };

/// A newer version, and what the learner gets with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub version: Version,
    /// The notes of every version after the running one, newest first; never empty.
    pub notes: Vec<Note>,
}

impl Update {
    /// What `published` has for someone on `running`; None when that is the
    /// newest one, or when the versions after it have nothing to tell.
    pub fn since(running: Version, published: &ReleaseNotes) -> Option<Update> {
        let version = published.newest()?;
        let notes = published.between(running, version);
        (!notes.is_empty()).then_some(Update { version, notes })
    }
}

/// The update there is for `running` on this system, if any. An error is no
/// answer: offline, too slow, or a release without a notes file that reads.
pub fn look(running: Version) -> Result<Option<Update>> {
    look_at(&base(), ARCHIVE, running, LIMITS)
}

/// Where the files of the newest release are: the installers' address, or the
/// one in `SNOWLEARNER_DOWNLOAD_BASE`.
pub(crate) fn base() -> String {
    std::env::var(BASE_ENV).ok().filter(|base| !base.is_empty()).unwrap_or_else(|| NEWEST_RELEASE.into())
}

fn look_at(base: &str, archive: Option<&str>, running: Version, limits: Limits) -> Result<Option<Update>> {
    let Some(archive) = archive else { return Ok(None) };
    let agent = agent(base, limits);
    let url = |file: &str| format!("{}/{file}", base.trim_end_matches('/'));
    let notes = published_notes(&agent, &url(NOTES_FILE), limits.notes)?;
    let Some(update) = Update::since(running, &notes) else { return Ok(None) };
    Ok(is_there(&agent, &url(archive))?.then_some(update))
}

/// The one way out of the app for this check: the same bytes for every learner.
/// It asks for what anyone can download, so there is nothing to sign in to.
fn agent(base: &str, limits: Limits) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(limits.connect))
        .timeout_global(Some(limits.whole))
        .https_only(base.starts_with("https://"))
        // Two questions, two connections: one kept for the second may be closed by then.
        .max_idle_connections(0)
        .user_agent("snowlearner")
        .build()
        .into()
}

fn published_notes(agent: &ureq::Agent, url: &str, most: u64) -> Result<ReleaseNotes> {
    let reply = agent.get(url).call().map_err(|e| anyhow!("{url}: {e}"))?;
    let mut text = String::new();
    // Counted here, after ureq unpacked it: its own limit is of the packed bytes.
    let read = reply.into_body().into_reader().take(most + 1).read_to_string(&mut text);
    if read.map_err(|e| anyhow!("{url}: {e}"))? as u64 > most {
        bail!("{url}: over {most} bytes");
    }
    // What is wrong with the file spans lines and quotes it: not for the log.
    ReleaseNotes::parse(&text).map_err(|_| anyhow!("{url}: not a file of release notes"))
}

/// Whether the file is published, without downloading it.
fn is_there(agent: &ureq::Agent, url: &str) -> Result<bool> {
    match agent.head(url).call() {
        Ok(_) => Ok(true),
        Err(ureq::Error::StatusCode(404)) => Ok(false),
        Err(e) => Err(anyhow!("{url}: {e}")),
    }
}

/// How this copy of the app is updated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// The installer again, pasted in an open PowerShell window (#521).
    PowerShell,
    /// The installer again, pasted in a terminal.
    Terminal,
    /// By hand: the installer did not put this copy where it is.
    ReleasePage,
}

impl Route {
    /// The way for the running program.
    pub fn here() -> Route {
        let installer = if cfg!(windows) { Route::PowerShell } else { Route::Terminal };
        let installed = std::env::current_exe().is_ok_and(|exe| install_dir().is_some_and(|dir| is_in(&exe, &dir)));
        if installed { installer } else { Route::ReleasePage }
    }

    /// What goes to the clipboard: fixed here, never taken from the network.
    /// The commands are the README's.
    pub fn clipboard(self) -> &'static str {
        match self {
            Route::PowerShell => "irm https://raw.githubusercontent.com/AxeForging/snowlearner/main/install.ps1 | iex",
            Route::Terminal => {
                "curl -fsSL https://raw.githubusercontent.com/AxeForging/snowlearner/main/install.sh | sh"
            }
            Route::ReleasePage => "https://github.com/AxeForging/snowlearner/releases/latest",
        }
    }
}

/// Where the installer of this system puts the program.
pub(crate) fn install_dir() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        return var("LOCALAPPDATA").map(|dir| dir.join("Programs").join("snowlearner"));
    }
    var("SNOWLEARNER_BIN_DIR").or_else(|| var("HOME").map(|home| home.join(".local/bin")))
}

/// Whether `exe` is the file the installer writes in `dir`. A link there to a
/// build elsewhere is not: the installer would put the release over the link.
pub(crate) fn is_in(exe: &Path, dir: &Path) -> bool {
    let Ok(dir) = dir.canonicalize() else { return false };
    let file = dir.join(format!("snowlearner{}", std::env::consts::EXE_SUFFIX));
    exe.canonicalize().is_ok_and(|exe| exe == file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    const TGZ: &str = "snowlearner-x86_64-unknown-linux-gnu.tar.gz";
    const QUICK: Limits = Limits { connect: Duration::from_secs(2), whole: Duration::from_secs(2), notes: 64 << 10 };
    const NOTES: &str = r#"
        ["0.1.120"]
        quiet = true
        ["0.1.119"]
        improvement = [{ pt-BR = "m119", en = "i119" }]
        ["0.1.118"]
        fix = [{ pt-BR = "c118", en = "f118" }]
    "#;

    fn v(s: &str) -> Version {
        s.parse().unwrap()
    }

    /// A release served from this machine.
    struct Release {
        base: String,
        /// The head of every request, in order.
        asked: Arc<Mutex<Vec<String>>>,
    }

    impl Release {
        /// `files`: what each path answers, body included; any other is a 404.
        fn serve(files: Vec<(&'static str, String)>, delay: Duration) -> Release {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let asked = Arc::new(Mutex::new(Vec::new()));
            let log = asked.clone();
            std::thread::spawn(move || {
                for mut stream in listener.incoming().flatten() {
                    let lines = BufReader::new(&stream).lines().map_while(Result::ok);
                    let head: Vec<String> = lines.take_while(|l| !l.is_empty()).collect();
                    let path = head.first().and_then(|l| l.split(' ').nth(1)).unwrap_or("/")[1..].to_string();
                    log.lock().unwrap().push(head.join("\n"));
                    std::thread::sleep(delay);
                    let missing = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let reply = files.iter().find(|(name, _)| *name == path).map_or(missing, |(_, reply)| reply);
                    let _ = stream.write_all(reply.as_bytes());
                    if !reply.contains("close") {
                        std::thread::sleep(Duration::from_millis(300)); // open, and about to close
                    }
                }
            });
            Release { base, asked }
        }

        fn with(notes: &str) -> Release {
            Release::serve(vec![(NOTES_FILE, ok(notes)), (TGZ, ok(""))], Duration::ZERO)
        }

        fn look(&self, running: &str) -> Result<Option<Update>> {
            look_at(&self.base, Some(TGZ), v(running), QUICK)
        }

        fn asked(&self) -> Vec<String> {
            self.asked.lock().unwrap().clone()
        }
    }

    fn ok(body: &str) -> String {
        format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
    }

    #[test]
    fn a_newer_version_comes_with_the_notes_since_the_running_one() {
        let update = Release::with(NOTES).look("0.1.117").unwrap().expect("an update");
        assert_eq!(update.version, v("0.1.120"));
        let versions: Vec<String> = update.notes.iter().map(|n| n.version.to_string()).collect();
        assert_eq!(versions, ["0.1.119", "0.1.118"], "a newest version with nothing to tell still has the others'");
    }

    #[test]
    fn the_newest_version_and_a_newer_one_get_nothing_and_do_not_ask_for_the_archive() {
        for running in ["0.1.120", "0.1.121", "0.2.0"] {
            let release = Release::with(NOTES);
            assert_eq!(release.look(running).unwrap(), None, "{running}");
            assert_eq!(release.asked().len(), 1, "{running}");
        }
    }

    #[test]
    fn versions_with_nothing_to_tell_are_no_update() {
        assert_eq!(Release::with(NOTES).look("0.1.119").unwrap(), None);
        assert_eq!(Release::with("").look("0.1.119").unwrap(), None, "a file with no version");
    }

    /// Seen on Windows: the connection kept for the second question was already
    /// closed on the other side, and the whole check counted as no answer.
    #[test]
    fn a_server_that_closes_between_the_two_questions_is_asked_again() {
        let keeps = ok(NOTES).replace("Connection: close\r\n", "");
        let release = Release::serve(vec![(NOTES_FILE, keeps), (TGZ, ok(""))], Duration::ZERO);
        assert!(release.look("0.1.117").unwrap().is_some());
    }

    #[test]
    fn a_release_still_without_this_systems_archive_is_no_update_yet() {
        let release = Release::serve(vec![(NOTES_FILE, ok(NOTES))], Duration::ZERO);
        assert_eq!(release.look("0.1.117").unwrap(), None);
        let asked = release.asked();
        assert!(asked[1].starts_with(&format!("HEAD /{TGZ} ")), "only whether it is there: {asked:?}");
    }

    #[test]
    fn a_system_with_no_archive_in_any_release_does_not_ask() {
        let release = Release::with(NOTES);
        assert_eq!(look_at(&release.base, None, v("0.1.117"), QUICK).unwrap(), None);
        assert!(release.asked().is_empty());
    }

    #[test]
    fn a_release_without_the_notes_file_is_no_answer() {
        let release = Release::serve(vec![(TGZ, ok(""))], Duration::ZERO);
        let error = release.look("0.1.117").unwrap_err().to_string();
        assert!(error.contains("404"), "{error}");
        assert_eq!(release.asked().len(), 1, "and it ends there");
    }

    #[test]
    fn a_server_in_trouble_or_a_file_that_does_not_read_is_no_answer_told_in_one_line() {
        let trouble = "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let cut = "HTTP/1.1 200 OK\r\nContent-Length: 9000\r\nConnection: close\r\n\r\n[\"0.1.1";
        let no_text = ok("<html>\n<body>Entre na rede do hotel</body>\n</html>");
        let one_language = ok("[\"0.1.120\"]\nfix = [{ en = \"f\" }]");
        for reply in [trouble.to_string(), cut.to_string(), no_text, one_language] {
            let release = Release::serve(vec![(NOTES_FILE, reply.clone()), (TGZ, ok(""))], Duration::ZERO);
            let error = format!("{:#}", release.look("0.1.117").expect_err(&reply));
            assert!(error.contains(NOTES_FILE) && !error.contains('\n'), "{error:?}");
        }
        let failing = vec![(NOTES_FILE, ok(NOTES)), (TGZ, trouble.to_string())];
        assert!(Release::serve(failing, Duration::ZERO).look("0.1.117").is_err(), "the archive's answer counts too");
    }

    #[test]
    fn a_notes_file_over_the_limit_is_no_answer() {
        let padded = |len: usize| format!("{NOTES}#{}", "x".repeat(len - NOTES.len() - 1));
        let limit = QUICK.notes as usize;
        assert!(Release::with(&padded(limit)).look("0.1.117").unwrap().is_some(), "at the limit it reads");
        assert!(Release::with(&padded(limit + 1)).look("0.1.117").is_err());
        assert_eq!(LIMITS.notes, 4 * 1024 * 1024);
    }

    #[test]
    fn a_server_that_is_down_or_slow_gives_up_in_time() {
        let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        assert!(look_at(&format!("http://{closed}"), Some(TGZ), v("0.1.117"), QUICK).is_err());

        let slow = Release::serve(vec![(NOTES_FILE, ok(NOTES))], Duration::from_secs(20));
        let limits = Limits { whole: Duration::from_millis(500), ..QUICK };
        let started = Instant::now();
        assert!(look_at(&slow.base, Some(TGZ), v("0.1.117"), limits).is_err());

        // The head comes at once, the rest never does.
        let stalled = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", stalled.local_addr().unwrap());
        let open = std::thread::spawn(move || {
            let (mut stream, _) = stalled.accept().unwrap();
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9000\r\n\r\n[").unwrap();
            stream
        });
        assert!(look_at(&base, Some(TGZ), v("0.1.117"), limits).is_err());
        drop(open.join());
        assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
        assert!(LIMITS.connect <= Duration::from_secs(5) && LIMITS.whole <= Duration::from_secs(15));
    }

    /// Every learner sends these same bytes: nothing in them tells one from
    /// another, nor says which version or language they have.
    #[test]
    fn the_requests_are_anonymous() {
        let release = Release::with(NOTES);
        release.look("0.1.117").unwrap().unwrap();
        let host = release.base.trim_start_matches("http://");
        let expected = [("GET", NOTES_FILE), ("HEAD", TGZ)].map(|(method, file)| {
            let mut lines = vec![format!("{method} /{file} http/1.1").to_lowercase(), format!("host: {host}")];
            lines.extend(["user-agent: snowlearner", "accept: */*", "accept-encoding: gzip"].map(String::from));
            lines.sort();
            lines
        });
        let asked = release.asked().into_iter().map(|head| {
            let mut lines: Vec<String> = head.lines().map(str::to_lowercase).collect();
            lines.sort();
            lines
        });
        assert_eq!(asked.collect::<Vec<_>>(), expected);
    }

    #[test]
    fn a_secure_address_is_never_left_for_one_that_is_not() {
        let plain = Release::with(NOTES);
        let error = agent("https://github.com", QUICK).get(format!("{}/x", plain.base)).call().unwrap_err();
        assert!(matches!(error, ureq::Error::RequireHttpsOnly(_)), "{error:?}");
        assert!(plain.asked().is_empty());
        assert!(NEWEST_RELEASE.starts_with("https://"));
    }

    #[test]
    fn the_files_are_the_ones_the_installers_and_the_release_have() {
        let sh = include_str!("../../install.sh");
        let ps1 = include_str!("../../install.ps1");
        let release = include_str!("../../.github/workflows/release.yml");
        assert!(sh.contains(BASE_ENV) && sh.contains("https://github.com/$REPO/releases/latest/download"));
        assert!(ps1.contains("https://github.com/$repo/releases/latest/download"));
        assert!(NEWEST_RELEASE.contains("/AxeForging/snowlearner/"));
        assert!(release.contains(NOTES_FILE));
        for target in ["x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc", "aarch64-apple-darwin"] {
            assert!(release.contains(target), "{target}");
            assert!(include_str!("update_check.rs").contains(&format!("snowlearner-{target}.")), "{target}");
        }
    }

    #[test]
    fn the_clipboard_gets_the_commands_the_readme_shows() {
        let readme = include_str!("../../README.md");
        for (route, start) in [(Route::PowerShell, "irm "), (Route::Terminal, "curl ")] {
            let command = route.clipboard();
            assert!(command.starts_with(start) && readme.lines().any(|line| line == command), "{command:?}");
        }
        assert_eq!(Route::ReleasePage.clipboard(), "https://github.com/AxeForging/snowlearner/releases/latest");
    }

    #[test]
    fn only_the_copy_the_installer_wrote_gets_its_command() {
        let root = tempfile::tempdir().unwrap();
        let [bin, build] = ["bin", "build"].map(|d| root.path().join(d));
        let name = format!("snowlearner{}", std::env::consts::EXE_SUFFIX);
        for dir in [&bin, &build] {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join(&name), "").unwrap();
        }
        assert!(is_in(&bin.join(&name), &bin));
        assert!(!is_in(&build.join(&name), &bin), "built from source");
        std::fs::write(bin.join("other"), "").unwrap();
        assert!(!is_in(&bin.join("other"), &bin), "renamed");
        assert!(!is_in(&bin.join(&name), &root.path().join("nowhere")));
        #[cfg(unix)]
        {
            let home = root.path().join("home");
            std::os::unix::fs::symlink(&bin, &home).unwrap();
            assert!(is_in(&bin.join(&name), &home), "the same folder by another name");
        }
        assert_eq!(Route::here(), Route::ReleasePage, "a test binary");
    }
}
