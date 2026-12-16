//! The app's windows on a real GNOME, end to end (#648): the built binary runs inside a headless
//! mutter, through XWayland like a GNOME session, while a native Wayland window (zenity) is the
//! program in use. The orb and a card that opens without the keyboard (here: new lessons) must be
//! above the other windows, and none of the app's windows may take the keyboard (#581).
//! Needs mutter, Xwayland, zenity, xprop and xdotool, so it is opt-in:
//!   make test-windows   (cargo test --test windows_e2e -- --ignored)

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Kills what it holds when the test ends, pass or fail.
struct Kill(Vec<Child>);

impl Drop for Kill {
    fn drop(&mut self) {
        for c in &mut self.0 {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn wait_for<T>(what: &str, secs: u64, mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// A headless GNOME: its runtime dir, X display and X cookie.
struct Gnome {
    runtime: PathBuf,
    display: String,
    xauth: PathBuf,
}

fn gnome(dir: &Path, procs: &mut Vec<Child>) -> Gnome {
    let runtime = dir.join("run");
    std::fs::create_dir_all(&runtime).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::PermissionsExt::set_mode(&mut std::fs::metadata(&runtime).unwrap().permissions(), 0o700);
    let log = dir.join("mutter.log");
    let mutter = Command::new("dbus-run-session")
        .args([
            "--",
            "mutter",
            "--headless",
            "--wayland",
            "--wayland-display=sl-e2e-0",
            "--virtual-monitor",
            "1920x1200",
        ])
        .env("XDG_RUNTIME_DIR", &runtime)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .stdout(std::fs::File::create(&log).unwrap())
        .stderr(std::fs::File::create(dir.join("mutter.err")).unwrap())
        .spawn()
        .expect("mutter, Xwayland and dbus-run-session are needed");
    procs.push(mutter);
    let display = wait_for("mutter's X display", 30, || {
        let text = std::fs::read_to_string(&log).unwrap_or_default()
            + &std::fs::read_to_string(dir.join("mutter.err")).unwrap_or_default();
        let at = text.find("Using public X11 display ")? + "Using public X11 display ".len();
        Some(text[at..].split(',').next()?.trim().to_string())
    });
    let xauth = wait_for("mutter's X cookie", 10, || {
        std::fs::read_dir(&runtime)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(".mutter-Xwaylandauth")))
    });
    Gnome { runtime, display, xauth }
}

fn x(g: &Gnome, tool: &str, args: &[&str]) -> String {
    let o = Command::new(tool)
        .args(args)
        .env("DISPLAY", &g.display)
        .env("XAUTHORITY", &g.xauth)
        .output()
        .unwrap_or_else(|e| panic!("{tool} is needed: {e}"));
    String::from_utf8_lossy(&o.stdout).to_string()
}

/// The app window whose title is `title` (matched in Rust: xdotool's own search trips on "·" and accents).
fn window(g: &Gnome, title: &str) -> Option<String> {
    let ids = x(g, "xdotool", &["search", "--name", "Snowlearner"]);
    ids.lines().find(|id| x(g, "xdotool", &["getwindowname", id]).trim() == title).map(str::to_string)
}

fn state(g: &Gnome, id: &str) -> String {
    x(g, "xprop", &["-id", id, "_NET_WM_STATE"])
}

fn snowlearner(home: &Path, args: &[&str]) {
    let o = Command::new(env!("CARGO_BIN_EXE_snowlearner")).args(args).env("SNOWLEARNER_HOME", home).output().unwrap();
    assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
}

#[test]
#[ignore = "needs mutter, Xwayland, zenity, xprop and xdotool"]
fn the_orb_and_a_card_open_on_top_without_taking_the_keyboard_on_gnome() {
    let dir = tempfile::tempdir().unwrap();
    let mut procs = Vec::new();
    let g = gnome(dir.path(), &mut procs);
    let mut procs = Kill(procs);

    // The program in use: a native Wayland window, as a terminal is on GNOME.
    procs.0.push(
        Command::new("zenity")
            .args(["--info", "--text", "the program in use", "--width", "1800", "--height", "1100"])
            .env("XDG_RUNTIME_DIR", &g.runtime)
            .env("WAYLAND_DISPLAY", "sl-e2e-0")
            .env("GDK_BACKEND", "wayland")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("zenity is needed"),
    );
    std::thread::sleep(Duration::from_secs(2));

    // A learner with a new lesson set: the card of new lessons opens without the keyboard.
    let home = dir.path().join("home");
    snowlearner(&home, &["config", "init"]);
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let config = home.join("config/config.toml");
    let text = std::fs::read_to_string(&config).unwrap();
    let text: String = text
        .lines()
        .map(|l| match l.split(" =").next() {
            Some("ipc_port") => format!("ipc_port = {port}"),
            Some("learner_name_asked") => "learner_name_asked = true".into(),
            _ => l.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(&config, text).unwrap();
    let set = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/examples/sre-on-call.toml");
    snowlearner(&home, &["pack", "add", &set.display().to_string()]);

    procs.0.push(
        Command::new(env!("CARGO_BIN_EXE_snowlearner"))
            .args(["--mode", "overlay"])
            .env("SNOWLEARNER_HOME", &home)
            .env("XDG_RUNTIME_DIR", &g.runtime)
            .env("WAYLAND_DISPLAY", "sl-e2e-0")
            .env("DISPLAY", &g.display)
            .env("XAUTHORITY", &g.xauth)
            .env_remove("XDG_CURRENT_DESKTOP")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );

    let orb = wait_for("the orb", 30, || window(&g, "Snowlearner orb"));
    let card = wait_for("the card of new lessons", 60, || window(&g, "Snowlearner · Lições novas"));
    std::thread::sleep(Duration::from_secs(2)); // the window manager settles its states
    for (what, id) in [("orb", &orb), ("card", &card)] {
        let s = state(&g, id);
        assert!(s.contains("_NET_WM_STATE_ABOVE"), "the {what} must be on top: {s}");
    }
    let focus = x(&g, "xdotool", &["getwindowfocus"]);
    let focus = focus.trim();
    assert!(focus != orb && focus != card, "an app window took the keyboard ({focus}); the program in use keeps it");
}
