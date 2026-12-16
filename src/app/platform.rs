//! What this desktop can do, and how the app adapts: overlay vs window,
//! global hotkeys vs a desktop shortcut calling `snowlearner say`.

use crate::config::settings::WindowMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Session {
    Windows,
    MacOs,
    X11,
    Wayland,
    Unknown,
}

impl Session {
    pub fn detect() -> Session {
        if cfg!(windows) {
            return Session::Windows;
        }
        if cfg!(target_os = "macos") {
            return Session::MacOs;
        }
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        if env("WAYLAND_DISPLAY").is_some() || env("XDG_SESSION_TYPE").as_deref() == Some("wayland") {
            Session::Wayland
        } else if env("DISPLAY").is_some() {
            Session::X11
        } else {
            Session::Unknown
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Session::Windows => "Windows",
            Session::MacOs => "macOS",
            Session::X11 => "Linux (X11)",
            Session::Wayland => "Linux (Wayland)",
            Session::Unknown => "unknown",
        }
    }

    /// Wayland does not let apps grab keys globally.
    pub fn global_hotkeys(self) -> bool {
        !matches!(self, Session::Wayland | Session::Unknown)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub overlay: bool,
    /// Run through XWayland so always-on-top + click-through work on Wayland.
    pub force_x11: bool,
    pub note: Option<String>,
}

/// `xwayland`: an X server is reachable (DISPLAY is set) inside a Wayland session.
pub fn resolve(mode: WindowMode, session: Session, xwayland: bool) -> Resolved {
    let window = |note: Option<&str>| Resolved { overlay: false, force_x11: false, note: note.map(str::to_string) };
    match (mode, session) {
        (WindowMode::Window, _) => window(None),
        (WindowMode::Auto, Session::Wayland) => {
            window(Some("Wayland: running as a window. Use `--mode overlay` for the desktop overlay (via XWayland)."))
        }
        (WindowMode::Auto, Session::Unknown) => window(None),
        (WindowMode::Overlay, Session::Wayland) if xwayland => {
            Resolved { overlay: true, force_x11: true, note: Some("Wayland: overlay runs through XWayland.".into()) }
        }
        (WindowMode::Overlay, Session::Wayland) => {
            window(Some("Overlay needs XWayland (DISPLAY is not set); running as a window."))
        }
        (_, _) => Resolved { overlay: true, force_x11: false, note: None },
    }
}

/// A screen area in physical pixels (what the OS reports per monitor, so
/// monitors with different scale factors line up as they are).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

/// One monitor as the OS reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Monitor {
    pub rect: Rect,
    pub primary: bool,
}

/// Where the overlay windows go (#423): one scene across the `strip`, the
/// primary monitor and the ones beside it, left to right, each drawing its
/// own slice; weather only on the monitors above or below.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overlay {
    pub primary: Rect,
    /// Every monitor the scene spans, left to right; the primary is one of them.
    pub strip: Vec<Rect>,
    pub weather: Vec<Rect>,
}

impl Overlay {
    /// Just one monitor: the scene on it, nothing else.
    pub fn single(primary: Rect) -> Overlay {
        Overlay { primary, strip: vec![primary], weather: Vec::new() }
    }

    /// The monitors of the strip other than the primary.
    pub fn beside(&self) -> impl Iterator<Item = Rect> + '_ {
        self.strip.iter().copied().filter(move |r| *r != self.primary)
    }
}

/// The layout for `monitors` when it differs from `current`: a monitor was
/// plugged in, unplugged, or changed size or place while the app runs.
pub fn replan(current: &Overlay, monitors: &[Monitor]) -> Option<Overlay> {
    Some(overlay_layout(monitors)).filter(|new| new != current)
}

/// Used when the OS reports no monitor at all.
pub const FALLBACK_SCREEN: Rect = Rect { x: 0, y: 0, w: 1280, h: 720 };

/// One overlay window per monitor. The scene's stage (mage, orb, HUD) goes on
/// the monitor the OS calls primary (the first one if none is); the monitors
/// beside it, sharing some of its rows, join it in the strip, ordered left to
/// right; the ones above or below get weather. Zero-sized monitors and mirrors
/// (same area as one already taken) get no window of their own.
pub fn overlay_layout(monitors: &[Monitor]) -> Overlay {
    let usable: Vec<&Monitor> = monitors.iter().filter(|m| m.rect.w > 0 && m.rect.h > 0).collect();
    let Some(main) = usable.iter().find(|m| m.primary).or(usable.first()) else {
        return Overlay::single(FALLBACK_SCREEN);
    };
    let p = main.rect;
    let rows = |r: Rect| r.y < p.y + p.h as i32 && p.y < r.y + r.h as i32;
    let cols = |a: Rect, b: Rect| a.x < b.x + b.w as i32 && b.x < a.x + a.w as i32;
    let (mut strip, mut weather) = (vec![p], Vec::new());
    for m in &usable {
        let r = m.rect;
        if strip.contains(&r) || weather.contains(&r) {
            continue;
        }
        if rows(r) && !strip.iter().any(|&s| cols(s, r)) {
            strip.push(r);
        } else {
            weather.push(r);
        }
    }
    strip.sort_by_key(|r| r.x);
    Overlay { primary: p, strip, weather }
}

/// One monitor's part of the scene (#423), in art pixels at the strip's one
/// scale: it shows the scene's columns `x0..x0 + w`, `h` rows tall.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slice {
    pub rect: Rect,
    pub x0: i32,
    pub w: i32,
    pub h: i32,
}

impl Slice {
    /// How the scene (`scene_h` rows tall) sits on this monitor: its floor on
    /// the monitor's bottom. The scene's rows from `src_y`, at the slice's
    /// row `dst_y`, `rows` of them: a shorter monitor loses the top of the
    /// sky, a taller one has clear rows above it.
    pub fn rows(&self, scene_h: i32) -> (i32, i32, i32) {
        ((scene_h - self.h).max(0), (self.h - scene_h).max(0), self.h.min(scene_h))
    }

    /// A cursor in this slice's window (physical pixels from its top-left) in
    /// the scene's pixels (#605): past the columns left of it, and its rows
    /// lined up with the scene's as `rows` draws them, floor on floor.
    pub fn cursor_to_scene(&self, (x, y): (f64, f64), scale: u32, scene_h: i32) -> (f32, f32) {
        let s = scale.max(1) as f64;
        ((x / s) as f32 + self.x0 as f32, (y / s) as f32 + (scene_h - self.h) as f32)
    }
}

/// The strip cut into slices side by side, in order, with no gap between
/// monitors (a gap is walked across, not drawn).
pub fn slices(strip: &[Rect], scale: u32) -> Vec<Slice> {
    let s = scale.max(1);
    let mut x0 = 0;
    strip
        .iter()
        .map(|&rect| {
            let (w, h) = (rect.w.div_ceil(s) as i32, rect.h.div_ceil(s) as i32);
            let slice = Slice { rect, x0, w, h };
            x0 += w;
            slice
        })
        .collect()
}

/// Where the scene's (0, 0) falls on the screen (physical pixels): the
/// primary's top-left, moved left by the slices before it.
pub fn scene_origin(primary: &Slice, scale: u32) -> (i32, i32) {
    (primary.rect.x - primary.x0 * scale.max(1) as i32, primary.rect.y)
}

/// Screen pixels between the orb and the card, and from the card to the screen's edge.
const CARD_GAP: i32 = 8;

/// Where a small window of `size` opens beside the `orb` (#464): centered
/// under it, or over it when the `screen` ends first, and always on screen.
pub fn beside_orb(orb: Rect, size: (u32, u32), screen: Rect) -> (i32, i32) {
    let (w, h) = (size.0 as i32, size.1 as i32);
    let (right, bottom) = (screen.x + screen.w as i32 - CARD_GAP, screen.y + screen.h as i32 - CARD_GAP);
    let under = orb.y + orb.h as i32 + CARD_GAP;
    let y = if under + h <= bottom { under } else { orb.y - CARD_GAP - h };
    let x = orb.x + orb.w as i32 / 2 - w / 2;
    let on_screen = |at: i32, first: i32, last: i32| at.min(last).max(first);
    (on_screen(x, screen.x + CARD_GAP, right - w), on_screen(y, screen.y + CARD_GAP, bottom - h))
}

/// How to get hotkeys on desktops where the app cannot grab them itself.
pub fn shortcut_help(exe: &str, bindings: &[(&str, crate::control::ipc::Command)]) -> String {
    let mut out = String::from(
        "Wayland apps can't register global hotkeys. Bind desktop shortcuts instead\n\
         (GNOME: Settings → Keyboard → Custom Shortcuts; KDE: Shortcuts → Custom Shortcuts):\n",
    );
    for (key, cmd) in bindings {
        let sub = match cmd {
            crate::control::ipc::Command::Challenge => "say",
            other => other.as_str(),
        };
        out.push_str(&format!("    {key:<12} → \"{exe} {sub}\"\n"));
    }
    if crate::control::gnome::available() {
        out.push_str("  …or just run: snowlearner shortcuts install\n");
    }
    out.trim_end().to_string()
}

/// A window's screen rect (physical pixels) in the overlay's scene pixels:
/// relative to the overlay's `origin`, divided by its `scale`, rounded outward
/// so nothing is left half covered.
pub fn to_scene(win: Rect, origin: (i32, i32), scale: u32) -> (i32, i32, i32, i32) {
    let s = scale.max(1) as i32;
    let (x, y) = (win.x - origin.0, win.y - origin.1);
    let (x0, y0) = (x.div_euclid(s), y.div_euclid(s));
    let (x1, y1) = ((x + win.w as i32 + s - 1).div_euclid(s), (y + win.h as i32 + s - 1).div_euclid(s));
    (x0, y0, x1 - x0, y1 - y0)
}

/// Whether a window nobody asked for (the card of what changed, the notice of a
/// newer version, the card of new lessons) may open now (#649). Where the window
/// system can open it without the keyboard, it always may. On Wayland it cannot:
/// the compositor hands the keyboard to every new window, so the window waits
/// until the keyboard is already in one of the app's own windows, and never
/// takes it from the program the learner is typing in.
pub fn opens_unasked(opens_without_keyboard: bool, keyboard_in_app: bool) -> bool {
    opens_without_keyboard || keyboard_in_app
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_wayland_a_card_nobody_asked_for_waits_for_the_keyboard_to_be_in_the_app() {
        assert!(!opens_unasked(false, false), "another program has the keyboard: wait");
        assert!(opens_unasked(false, true), "the keyboard is already in the app: open");
    }

    #[test]
    fn where_a_window_opens_without_the_keyboard_a_card_never_waits() {
        assert!(opens_unasked(true, false), "X11, Windows, macOS: open beside the program in use");
        assert!(opens_unasked(true, true));
    }

    #[test]
    fn the_card_opens_beside_the_orb_wherever_it_sits_and_never_off_the_screen() {
        let screen = Rect { x: 1920, y: 0, w: 1920, h: 1080 };
        let size = (552, 336);
        let orb = |x, y| Rect { x, y, w: 44, h: 44 };
        let corner = beside_orb(orb(3772, 48), size, screen);
        assert_eq!(corner, (3840 - 8 - 552, 100), "under the default corner, against the edge");
        assert_eq!(beside_orb(orb(2800, 900), size, screen), (2800 + 22 - 276, 900 - 8 - 336), "over a low orb");
        for (x, y) in [(1900, -30), (1920, 1040), (3830, 1070), (2500, 400)] {
            let (cx, cy) = beside_orb(orb(x, y), size, screen);
            assert!(cx >= 1920 && cx + 552 <= 3840 && cy >= 0 && cy + 336 <= 1080, "{x},{y} → {cx},{cy}");
        }
        let small = Rect { x: 0, y: 0, w: 300, h: 200 };
        assert_eq!(beside_orb(orb(0, 0), size, small), (8, 8), "a screen too small still shows its corner");
    }

    #[test]
    fn auto_mode_is_an_overlay_where_supported() {
        for s in [Session::Windows, Session::MacOs, Session::X11] {
            assert!(resolve(WindowMode::Auto, s, false).overlay, "{s:?}");
        }
    }

    #[test]
    fn auto_mode_on_wayland_is_a_window_with_an_explanation() {
        let r = resolve(WindowMode::Auto, Session::Wayland, true);
        assert!(!r.overlay);
        assert!(r.note.unwrap().contains("--mode overlay"));
    }

    #[test]
    fn forced_overlay_on_wayland_goes_through_xwayland_or_degrades() {
        let r = resolve(WindowMode::Overlay, Session::Wayland, true);
        assert!(r.overlay && r.force_x11);
        let r = resolve(WindowMode::Overlay, Session::Wayland, false);
        assert!(!r.overlay && !r.force_x11);
        assert!(r.note.is_some());
    }

    #[test]
    fn window_mode_is_always_honored() {
        for s in [Session::Windows, Session::MacOs, Session::X11, Session::Wayland] {
            assert!(!resolve(WindowMode::Window, s, true).overlay);
        }
    }

    #[test]
    fn shortcut_help_lists_one_command_per_binding() {
        use crate::control::ipc::Command;
        let help =
            shortcut_help("/bin/snowlearner", &[("Ctrl+Alt+M", Command::Challenge), ("Ctrl+Alt+K", Command::Menu)]);
        assert!(help.contains("Ctrl+Alt+M") && help.contains("\"/bin/snowlearner say\""));
        assert!(help.contains("\"/bin/snowlearner menu\""));
    }

    fn mon(x: i32, y: i32, w: u32, h: u32, primary: bool) -> Monitor {
        Monitor { rect: Rect { x, y, w, h }, primary }
    }

    #[test]
    fn no_monitor_reported_still_opens_one_full_scene_window() {
        let o = overlay_layout(&[]);
        assert_eq!(o, Overlay::single(FALLBACK_SCREEN));
    }

    #[test]
    fn one_monitor_gets_the_full_scene_and_no_weather_windows() {
        let o = overlay_layout(&[mon(0, 0, 1920, 1080, true)]);
        assert_eq!(o, Overlay::single(Rect { x: 0, y: 0, w: 1920, h: 1080 }));
    }

    #[test]
    fn two_monitors_side_by_side_share_one_strip_left_to_right() {
        let o = overlay_layout(&[mon(1920, 0, 2560, 1440, false), mon(0, 0, 1920, 1080, true)]);
        assert_eq!(o.primary, Rect { x: 0, y: 0, w: 1920, h: 1080 });
        assert_eq!(o.strip, vec![o.primary, Rect { x: 1920, y: 0, w: 2560, h: 1440 }]);
        assert!(o.weather.is_empty());
        assert_eq!(o.beside().collect::<Vec<_>>(), vec![Rect { x: 1920, y: 0, w: 2560, h: 1440 }]);
    }

    #[test]
    fn three_monitors_side_by_side_make_one_strip_with_the_primary_in_the_middle() {
        let ms = [mon(1920, 0, 1920, 1080, true), mon(3840, 0, 1920, 1080, false), mon(0, 120, 1920, 1080, false)];
        let o = overlay_layout(&ms);
        assert_eq!(o.strip, vec![ms[2].rect, ms[0].rect, ms[1].rect], "left to right");
        assert!(o.weather.is_empty());
    }

    #[test]
    fn five_monitors_the_row_of_the_primary_is_the_strip_the_row_below_gets_weather() {
        let ms = [
            mon(0, 0, 1920, 1080, false),
            mon(1920, 0, 1920, 1080, false),
            mon(3840, 0, 1920, 1080, true),
            mon(0, 1080, 1920, 1080, false),
            mon(1920, 1080, 1920, 1080, false),
        ];
        let o = overlay_layout(&ms);
        assert_eq!(o.primary, ms[2].rect);
        assert_eq!(o.strip, vec![ms[0].rect, ms[1].rect, ms[2].rect]);
        assert_eq!(o.weather, vec![ms[3].rect, ms[4].rect], "stacked below: weather, in OS order");
    }

    #[test]
    fn the_primary_is_found_even_when_it_is_not_first_in_the_list() {
        let o = overlay_layout(&[mon(1920, 0, 1920, 1080, false), mon(0, 0, 1920, 1080, true)]);
        assert_eq!(o.primary.x, 0);
        assert_eq!(o.strip[1].x, 1920);
    }

    #[test]
    fn monitors_left_of_or_above_the_primary_keep_their_negative_positions() {
        let o = overlay_layout(&[
            mon(0, 0, 1920, 1080, true),
            mon(-2560, -360, 2560, 1440, false),
            mon(0, -1080, 1920, 1080, false),
        ]);
        assert_eq!(o.strip, vec![Rect { x: -2560, y: -360, w: 2560, h: 1440 }, o.primary], "beside it, on its left");
        assert_eq!(o.weather, vec![Rect { x: 0, y: -1080, w: 1920, h: 1080 }], "above it");
    }

    #[test]
    fn mixed_scale_monitors_are_placed_in_physical_pixels_untouched() {
        // A 4K laptop panel at 2x next to a 1080p monitor at 1x: rects pass
        // through as the OS reports them, no rescaling.
        let o = overlay_layout(&[mon(0, 0, 3840, 2160, true), mon(3840, 540, 1920, 1080, false)]);
        assert_eq!(o.primary, Rect { x: 0, y: 0, w: 3840, h: 2160 });
        assert_eq!(o.strip[1], Rect { x: 3840, y: 540, w: 1920, h: 1080 });
    }

    #[test]
    fn with_no_primary_reported_the_first_monitor_runs_the_scene() {
        let o = overlay_layout(&[mon(1920, 0, 1920, 1080, false), mon(0, 0, 1920, 1080, false)]);
        assert_eq!(o.primary.x, 1920);
        assert_eq!(o.strip.len(), 2);
    }

    #[test]
    fn mirrored_and_zero_sized_monitors_get_no_extra_window() {
        let o = overlay_layout(&[
            mon(0, 0, 0, 0, true),
            mon(0, 0, 1920, 1080, false),
            mon(0, 0, 1920, 1080, false),
            mon(1920, 0, 1920, 1080, false),
            mon(1920, 0, 1920, 1080, false),
        ]);
        assert_eq!(o.primary, Rect { x: 0, y: 0, w: 1920, h: 1080 }, "a zero-sized primary is skipped");
        assert_eq!(o.strip, vec![o.primary, Rect { x: 1920, y: 0, w: 1920, h: 1080 }], "each mirror once");
        assert!(o.weather.is_empty());
    }

    #[test]
    fn hotkeys_are_only_promised_where_they_work() {
        assert!(Session::X11.global_hotkeys());
        assert!(!Session::Wayland.global_hotkeys());
    }

    #[test]
    fn a_window_maps_into_scene_pixels_rounded_outward() {
        let panel = Rect { x: 1002, y: 401, w: 600, h: 301 };
        assert_eq!(to_scene(panel, (0, 0), 4), (250, 100, 151, 76));
        assert_eq!(to_scene(panel, (1000, 400), 1), (2, 1, 600, 301), "relative to the overlay's monitor");
        let left = Rect { x: -10, y: 0, w: 20, h: 8 };
        assert_eq!(to_scene(left, (0, 0), 4), (-3, 0, 6, 2), "partly left of the overlay");
        assert_eq!(to_scene(left, (0, 0), 0), (-10, 0, 20, 8), "a zero scale is treated as 1");
    }

    #[test]
    fn plugging_a_monitor_in_while_running_gives_it_snow_and_moves_nothing_else() {
        let laptop = mon(0, 0, 1920, 1200, true);
        let now = overlay_layout(&[laptop]);
        assert_eq!(replan(&now, &[laptop]), None, "nothing changed, nothing to redo");
        let new = replan(&now, &[laptop, mon(1920, 0, 2560, 1440, false)]).expect("a new monitor");
        assert_eq!(new.primary, now.primary);
        assert_eq!(new.strip, vec![now.primary, Rect { x: 1920, y: 0, w: 2560, h: 1440 }]);
    }

    #[test]
    fn a_monitor_that_changes_size_or_place_gets_the_overlay_refitted() {
        let now = overlay_layout(&[mon(0, 0, 1920, 1200, true)]);
        let docked = replan(&now, &[mon(2560, 0, 2000, 1250, true), mon(0, 0, 2560, 1440, false)]).unwrap();
        assert_eq!(docked.primary, Rect { x: 2560, y: 0, w: 2000, h: 1250 }, "the scene follows its monitor");
        let unplugged = replan(&docked, &[mon(0, 0, 2000, 1250, true)]).unwrap();
        assert_eq!(unplugged.strip, vec![unplugged.primary], "the unplugged monitor leaves the strip");
    }

    #[test]
    fn the_strip_is_cut_into_slices_side_by_side_at_one_scale() {
        let strip = [Rect { x: -2560, y: -360, w: 2560, h: 1440 }, Rect { x: 0, y: 0, w: 1920, h: 1080 }];
        let s = slices(&strip, 4);
        assert_eq!((s[0].x0, s[0].w, s[0].h), (0, 640, 360));
        assert_eq!((s[1].x0, s[1].w, s[1].h), (640, 480, 270), "right after the first, no gap");
        assert_eq!(scene_origin(&s[1], 4), (-2560, 0), "the scene starts where the left monitor's slice is drawn from");
    }

    #[test]
    fn every_slice_keeps_the_scene_s_floor_on_its_own_bottom() {
        let slice = |h: i32| Slice { rect: FALLBACK_SCREEN, x0: 0, w: 100, h };
        assert_eq!(slice(270).rows(270), (0, 0, 270), "as tall: as is");
        assert_eq!(slice(360).rows(270), (0, 90, 270), "taller: clear rows above, floor at its bottom");
        assert_eq!(slice(200).rows(270), (70, 0, 200), "shorter: the top of the sky is cut, not the floor");
    }

    #[test]
    fn a_cursor_on_a_monitor_beside_the_main_one_maps_to_that_monitor_s_scene_columns() {
        let strip = [
            Rect { x: -2560, y: -360, w: 2560, h: 1440 },
            Rect { x: 0, y: 0, w: 1920, h: 1080 },
            Rect { x: 1920, y: 0, w: 1280, h: 720 },
        ];
        let s = slices(&strip, 4);
        // The scene is as tall as the main monitor: 270 rows.
        assert_eq!(s[1].cursor_to_scene((400.0, 200.0), 4, 270), (740.0, 50.0), "the main one, past the left slice");
        assert_eq!(
            s[0].cursor_to_scene((400.0, 200.0), 4, 270),
            (100.0, -40.0),
            "taller: its top rows are above the scene"
        );
        assert_eq!(
            s[2].cursor_to_scene((400.0, 200.0), 4, 270),
            (1220.0, 140.0),
            "shorter: its top is the scene's row 90"
        );
        let (x, y) = s[2].cursor_to_scene((0.0, 719.0), 4, 270);
        assert_eq!(
            (x as i32, y as i32),
            (s[2].x0, 269),
            "its bottom-left corner is the scene's floor at its first column"
        );
        assert_eq!(s[1].cursor_to_scene((3.0, 3.0), 0, 270), (643.0, 3.0), "a zero scale is treated as 1");
    }
}
