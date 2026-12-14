//! How long the person has been away from mouse and keyboard, system-wide
//! (#260): the characters' ambient speech bubbles wait for it. Polled on its
//! own thread, so a slow desktop service never stalls a frame.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// How often the away time is read.
const POLL: Duration = Duration::from_secs(2);
/// Stored while the desktop cannot tell.
const UNKNOWN: u64 = u64::MAX;

/// Where the away time comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Windows,
    /// GNOME's idle monitor (X11 and Wayland sessions alike).
    Gnome,
    X11,
    MacOs,
    Unknown,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Windows => "Windows",
            Source::Gnome => "GNOME (Mutter)",
            Source::X11 => "X11",
            Source::MacOs => "macOS",
            Source::Unknown => "unknown",
        }
    }
}

/// The away time, kept fresh by a background thread.
pub struct Away {
    ms: Arc<AtomicU64>,
}

impl Away {
    /// Starts reading the away time every `POLL`.
    pub fn start() -> Away {
        let ms = Arc::new(AtomicU64::new(UNKNOWN));
        let shared = ms.clone();
        let spawned = std::thread::Builder::new().name("away".into()).spawn(move || {
            let source = detect();
            loop {
                shared.store(read(source).unwrap_or(UNKNOWN), Ordering::Relaxed);
                std::thread::sleep(POLL);
            }
        });
        if spawned.is_err() {
            ms.store(UNKNOWN, Ordering::Relaxed);
        }
        Away { ms }
    }

    /// Seconds since the last mouse or keyboard input; None when the desktop cannot tell.
    pub fn seconds(&self) -> Option<f32> {
        let ms = self.ms.load(Ordering::Relaxed);
        (ms != UNKNOWN).then(|| ms as f32 / 1000.0)
    }
}

/// The first source that answers on this desktop.
pub fn detect() -> Source {
    imp::SOURCES.iter().copied().find(|s| read(*s).is_some()).unwrap_or(Source::Unknown)
}

/// Milliseconds since the last input, from `source`.
fn read(source: Source) -> Option<u64> {
    match source {
        Source::Unknown => None,
        s => imp::read(s),
    }
}

/// GNOME's reply to `GetIdletime` as `gdbus` prints it, `(uint64 123456,)`,
/// in milliseconds. Only GNOME desktops ask.
#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
fn parse_gdbus(reply: &str) -> Option<u64> {
    let inner = reply.trim().strip_prefix('(')?.strip_suffix(",)")?;
    inner.strip_prefix("uint64 ")?.trim().parse().ok()
}

#[cfg(windows)]
mod imp {
    use super::Source;
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

    pub const SOURCES: &[Source] = &[Source::Windows];

    pub fn read(_: Source) -> Option<u64> {
        let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if unsafe { GetLastInputInfo(&mut info) } == 0 {
            return None;
        }
        // Both are milliseconds since boot and wrap together after 49 days.
        Some(unsafe { GetTickCount() }.wrapping_sub(info.dwTime) as u64)
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::Source;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state_id: i32, event_type: u32) -> f64;
    }
    const COMBINED_SESSION: i32 = 0;
    const ANY_INPUT: u32 = u32::MAX;

    pub const SOURCES: &[Source] = &[Source::MacOs];

    pub fn read(_: Source) -> Option<u64> {
        let s = unsafe { CGEventSourceSecondsSinceLastEventType(COMBINED_SESSION, ANY_INPUT) };
        (s.is_finite() && s >= 0.0).then(|| (s * 1000.0) as u64)
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use super::Source;
    use std::process::Command;
    use std::sync::OnceLock;
    use x11_dl::{xlib, xss};

    pub const SOURCES: &[Source] = &[Source::Gnome, Source::X11];

    pub fn read(source: Source) -> Option<u64> {
        match source {
            Source::Gnome => gnome(),
            Source::X11 => x11(),
            _ => None,
        }
    }

    /// GNOME's idle monitor over D-Bus: works in Wayland sessions, where X11 can't see input.
    fn gnome() -> Option<u64> {
        let out = Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--timeout",
                "1",
                "--dest",
                "org.gnome.Mutter.IdleMonitor",
                "--object-path",
                "/org/gnome/Mutter/IdleMonitor/Core",
                "--method",
                "org.gnome.Mutter.IdleMonitor.GetIdletime",
            ])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        super::parse_gdbus(&String::from_utf8_lossy(&out.stdout))
    }

    struct X {
        lib: xlib::Xlib,
        xss: xss::Xss,
        display: *mut xlib::Display,
    }
    // Only the away thread touches this display.
    unsafe impl Send for X {}
    unsafe impl Sync for X {}

    /// The XScreenSaver extension: X11 sessions only (XWayland sees just its own windows).
    fn x11() -> Option<u64> {
        static X11: OnceLock<Option<X>> = OnceLock::new();
        let x = X11
            .get_or_init(|| {
                if std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_none() {
                    return None;
                }
                let lib = xlib::Xlib::open().ok()?;
                let xss = xss::Xss::open().ok()?;
                let display = unsafe { (lib.XOpenDisplay)(std::ptr::null()) };
                (!display.is_null()).then_some(X { lib, xss, display })
            })
            .as_ref()?;
        let mut info: xss::XScreenSaverInfo = unsafe { std::mem::zeroed() };
        let root = unsafe { (x.lib.XDefaultRootWindow)(x.display) };
        let ok = unsafe { (x.xss.XScreenSaverQueryInfo)(x.display, root, &mut info) };
        (ok != 0).then_some(info.idle as u64)
    }
}

#[cfg(not(any(windows, unix)))]
mod imp {
    use super::Source;

    pub const SOURCES: &[Source] = &[];

    pub fn read(_: Source) -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mutters_idle_time_and_rejects_anything_else() {
        // As printed on the learner's GNOME Wayland session, 2026-11-30.
        assert_eq!(parse_gdbus("(uint64 21,)\n"), Some(21));
        assert_eq!(parse_gdbus("(uint64 123456,)"), Some(123_456));
        assert_eq!(parse_gdbus("(uint64 0,)"), Some(0));
        for garbage in ["", "(uint64 -5,)", "(uint32 12,)", "Error: GDBus.Error:org.freedesktop.DBus", "(uint64 12)"] {
            assert_eq!(parse_gdbus(garbage), None, "{garbage:?}");
        }
    }

    #[test]
    fn answers_without_panicking_on_any_desktop() {
        let source = detect();
        assert!(!source.name().is_empty());
        let away = Away::start();
        assert!(away.seconds().is_none_or(|s| s >= 0.0));
    }
}
