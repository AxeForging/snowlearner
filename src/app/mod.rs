//! The desktop app: window/overlay, the control panel window, frame loop,
//! hotkeys, IPC and speech — wired to the scene and the lesson controller.

pub mod ambient;
pub mod flashcard;
pub mod lesson;
pub mod lessons_card;
pub mod menu;
pub mod my_lessons;
pub mod platform;
pub mod release_notes;
pub mod update_notice;
pub mod whats_new;

use crate::app::lesson::target_speed;
use crate::config::level::Commitment;
use crate::config::paths::Paths;
use crate::config::settings::Settings;
use crate::control::hotkeys::Hotkeys;
use crate::control::ipc::{self, Command};
use crate::control::self_update::{self, Failure, Files};
use crate::control::update_check::{self, Route, Update};
use crate::lang::{Lines, T};
use crate::learn::deck::Deck;
use crate::render::canvas::Canvas;
use crate::render::screen::Screen;
use crate::scene::Scene;
use crate::scene::hud::Cheats;
use crate::scene::sound::Sound;
use crate::speech::ambient::{Ambient, AmbientEvent, AmbientSettings};
use crate::speech::tts::Speed;
use crate::speech::voices::sample_text;
use crate::speech::worker::{Job, Speech, SpeechEvent, Utterance, VoiceSettings};
use crate::store::history::History;
use ambient::AmbientState;
use anyhow::{Context, Result};
use chrono::NaiveDate;
use flashcard::{Button, FlashcardView};
use lesson::{Input, Lesson, Options};
use lessons_card::{Click as SetsClick, LessonsCard, Offer};
use menu::{Action, Item, Menu};
use platform::{Rect, Resolved, Session};
use release_notes::{Due, LAST_SEEN_KEY, ReleaseNotes, Version};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use update_notice::{DECLINED_KEY, NOT_NOW_DAYS, NOTICED_KEY, UpdateMarks, UpdateNotice};
use whats_new::WhatsNew;
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, KeyEvent, Modifiers, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Icon, Window, WindowAttributes, WindowId, WindowLevel};

const FPS: f32 = 30.0;
/// Window mode keeps at least this many art pixels on screen.
const WINDOW_VIRTUAL: (u32, u32) = (320, 180);
/// The panel's size in screen pixels per art pixel, where the screen has room.
const MENU_SCALE: u32 = 3;
/// Screen rows the panel leaves free: its title bar and the taskbar.
const MENU_MARGIN: u32 = 80;
/// Job ids at or above this belong to the panel's mic/voice tests, not lessons.
const TEST_IDS: u64 = 1 << 40;
/// Orb window size in art pixels.
const ORB_ART: i32 = 22;
/// Weather-only monitors redraw every this many frames (snow drifts slowly;
/// half the frames is half the canvas diffing on every extra monitor).
const WEATHER_EVERY: u64 = 2;
/// How often the monitor list is re-read (one cheap query to the display).
const MONITOR_CHECK: Duration = Duration::from_secs(2);

#[derive(Debug)]
enum UserEvent {
    Ipc(Command),
    Speech(SpeechEvent),
    /// Device and voice lists for the panel, loaded off the UI thread.
    AudioLists(u64, Box<AudioLists>),
    /// How loud each output is, while a list of them is open (#517).
    #[cfg(feature = "audio")]
    OutputLevels(Vec<(String, f32)>),
    /// Ambient listening (#462), with the run it belongs to.
    Ambient(u64, AmbientEvent),
    /// A newer version is out (#571).
    Update(Update),
    /// How its update goes (#576), from its own thread.
    Updating(Updating),
}

#[derive(Debug)]
enum Updating {
    /// Bytes so far, out of the total when known.
    Downloaded(u64, Option<u64>),
    /// The new version is beside this one, checked.
    Staged,
    Failed(Failure),
}

/// What the ÁUDIO tab cycles through. Loading it can be slow (a TTS server
/// to ask, PowerShell to start, many audio devices), so it never runs on the
/// UI thread.
#[derive(Debug)]
struct AudioLists {
    mics: Vec<String>,
    speakers: Vec<String>,
    voices_native: Vec<String>,
    voices_learning: Vec<String>,
}

impl AudioLists {
    fn load(settings: &Settings) -> AudioLists {
        let voice = settings.voice();
        // The panel cycles with ←/→: keep the lists short (the CLI shows everything).
        let short = |mut v: Vec<String>| {
            v.truncate(40);
            v
        };
        #[cfg(feature = "audio")]
        let (mics, speakers) = (crate::speech::audio::input_names(), crate::speech::audio::output_names());
        #[cfg(not(feature = "audio"))]
        let (mics, speakers) = (Vec::new(), Vec::new());
        AudioLists {
            mics,
            speakers,
            voices_native: short(voice.voices(settings.native.code()).unwrap_or_default()),
            voices_learning: short(voice.voices(&settings.learning).unwrap_or_default()),
        }
    }
}

/// `update_failed`: this start comes from an update that put this version
/// back (#576); its notice says so.
pub fn run(settings: Settings, paths: Paths, level: Option<Commitment>, update_failed: bool) -> Result<()> {
    crate::speech::trace::line(format_args!("{}", crate::speech::trace::started(env!("CARGO_PKG_VERSION"))));
    // The port first: when it is taken, nothing else has been opened yet.
    let port = settings.ipc_port;
    let claimed = ipc::claim(port).map_err(|e| {
        let config = paths.config_file();
        anyhow::Error::new(e).context(T::PortBlocked.fill(settings.native, &[&port, &config.display()]))
    })?;

    let session = Session::detect();
    let xwayland = std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty());
    let resolved = platform::resolve(settings.mode, session, xwayland);
    if let Some(note) = &resolved.note {
        eprintln!("{note}");
    }

    let deck = settings.deck(&paths.decks_dir())?;
    let history = History::open(&paths.db_file())?;
    let news = whats_new(&history, &ReleaseNotes::built_in(), Version::running());
    let sets_card = lessons_offer(&history, &deck, &settings);
    let update_marks = update_marks(&history);
    let update_files = Files::here();
    let event_loop = build_event_loop(&resolved)?;
    let proxy = event_loop.create_proxy();

    let ipc_proxy = proxy.clone();
    claimed.serve(move |cmd| {
        let _ = ipc_proxy.send_event(UserEvent::Ipc(cmd));
    })?;

    let speech_proxy = proxy.clone();
    let speech = Speech::start(VoiceSettings::from(&settings, &paths), move |ev| {
        let _ = speech_proxy.send_event(UserEvent::Speech(ev));
    });
    if !speech.tts_ok {
        eprintln!("Voice engine unavailable ({}); captions will still show. Run `snowlearner doctor`.", speech.tts);
    }
    if !speech.can_listen {
        eprintln!(
            "Speech recognition off (no model). Phrases are confirmed with the hotkey. `snowlearner model download` enables it."
        );
    }

    let bindings = bindings(&settings);
    let hotkeys = if session.global_hotkeys() {
        match Hotkeys::register(&bindings) {
            Ok(h) => {
                for (_, why) in &h.taken {
                    eprintln!("Hotkey unavailable: {why}");
                }
                Some(h)
            }
            Err(e) => {
                eprintln!("Global hotkeys unavailable: {e:#}");
                None
            }
        }
    } else if crate::control::gnome::installed() {
        let keys: Vec<&str> = bindings.iter().map(|(k, _)| *k).collect();
        eprintln!("Hotkeys: GNOME shortcuts active ({}).", keys.join(", "));
        let missing = crate::control::gnome::missing(&crate::cli::commands::shortcut_list(&settings).map(|s| s.id));
        if !missing.is_empty() {
            eprintln!("  not registered yet: {} — run `snowlearner setup` to add them.", missing.join(", "));
        }
        None
    } else {
        let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "snowlearner".into());
        eprintln!("{}", platform::shortcut_help(&exe, &bindings));
        None
    };

    let commitment = level.unwrap_or(settings.commitment);
    let opts = Options {
        native: settings.native,
        threshold: settings.match_threshold,
        can_listen: speech.can_listen,
        listen_seconds: settings.listen_seconds,
        hotkey: settings.hotkey_challenge.clone(),
        hotkey_works: key_works(hotkeys.as_ref(), &settings, &settings.hotkey_challenge, "say"),
        assist_hotkey: assist_key(hotkeys.as_ref(), &settings, resolved.overlay),
        summary_hotkey: settings.hotkey_summary.clone(),
        summary_at: settings.summary_at()?,
        ask_every: commitment.pace().ask_every,
        practice: settings.practice,
        exercise: settings.exercise,
        dialogue_turns: settings.dialogue_turns,
        answer: settings.answer,
        topics: settings.topics.clone(),
        max_level: settings.max_level.clone(),
        daily_goal: settings.daily_goal,
        replay_voice: settings.replay_voice,
    };
    let languages = available_languages(&paths, &settings.learning);
    let mut menu = Menu::new(languages, deck.topic_counts(&settings.max_level));
    menu.levels = deck.topic_levels();
    menu.keys_taken = hotkeys.as_ref().map(|h| taken_keys(h, &settings)).unwrap_or_default();
    let lesson = Lesson::new(deck, opts, history);

    let mut app = App {
        proxy: proxy.clone(),
        lists_gen: 0,
        settings,
        paths,
        resolved,
        commitment,
        lesson,
        speech,
        ambient: None,
        ambient_run: 0,
        ambient_state: AmbientState::default(),
        #[cfg(feature = "audio")]
        output_levels: None,
        hotkeys,
        main: None,
        scene: None,
        screen: platform::FALLBACK_SCREEN,
        weather: Vec::new(),
        layout: platform::Overlay::single(platform::FALLBACK_SCREEN),
        beside: Vec::new(),
        strip: None,
        next_monitor_check: Instant::now(),
        away: crate::control::away::Away::start(),
        seed: 1,
        frames: 0,
        menu,
        menu_win: None,
        want_menu: false,
        card: FlashcardView::new(),
        card_win: None,
        want_card: false,
        card_job: None,
        news,
        news_win: None,
        keyboard: None,
        opens_without_keyboard: true,
        news_had_keyboard: false,
        sets_card,
        news_of: CardOf::News,
        update: None,
        update_marks,
        update_asked: None,
        update_route: Route::here(),
        update_files: update_files.clone(),
        update_cancel: None,
        update_staged: false,
        update_failed,
        previous_at: update_files
            .filter(|files| files.previous.exists())
            .map(|_| (Instant::now() + self_update::PREVIOUS_KEPT, 0)),
        clipboard: None,
        progress_at: Instant::now(),
        modifiers: Modifiers::default(),
        orb: None,
        orb_press: None,
        orb_cursor: (0.0, 0.0),
        overlay_origin: (0, 0),
        save_orb_at: None,
        orb_hover: false,
        mods_held: false,
        hand_until: None,
        hand_on: false,
        test_id: TEST_IDS,
        cursor: (0.0, 0.0),
        scene_cursor: (0.0, 0.0),
        last: Instant::now(),
        next_frame: Instant::now(),
    };
    event_loop.run_app(&mut app).context("event loop failed")?;
    Ok(())
}

/// The card of what changed, when this start has it to show (#570); when not,
/// the running version is recorded here if it is the newest one seen.
fn whats_new(history: &History, notes: &ReleaseNotes, running: Version) -> Option<WhatsNew> {
    let read = || -> Result<_> { Ok((history.meta(LAST_SEEN_KEY)?, history.has_practice()?)) };
    let (last_seen, practiced) = match read() {
        Ok((last_seen, practiced)) => (last_seen.and_then(|v| v.parse().ok()), practiced),
        Err(e) => {
            eprintln!("could not read the last version seen: {e:#}");
            return None;
        }
    };
    match release_notes::due(notes, last_seen, running, practiced) {
        Due::Show(notes) => Some(WhatsNew::new(notes, last_seen, running)),
        Due::Record => {
            record_seen(history, running);
            None
        }
        Due::Nothing => None,
    }
}

fn record_seen(history: &History, version: Version) {
    if let Err(e) = history.set_meta(LAST_SEEN_KEY, &version.to_string()) {
        eprintln!("could not keep the last version seen: {e:#}");
    }
}

/// Which card the window beside the orb holds: one at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CardOf {
    News,
    Sets,
    Update,
}

/// The card of new lessons when a set appeared or grew (#622), or the way
/// back while one is practiced alone; nothing otherwise.
fn lessons_offer(history: &History, deck: &crate::learn::deck::Deck, settings: &Settings) -> Option<LessonsCard> {
    let seen = history.meta(lessons_card::SEEN_KEY).unwrap_or_else(|e| {
        eprintln!("could not read the lesson sets seen: {e:#}");
        None
    });
    let due = lessons_card::due(&lessons_card::summaries(deck), seen.as_deref());
    if !due.is_empty() {
        return Some(LessonsCard::new(Offer::New(due)));
    }
    (!settings.practicing_set.is_empty())
        .then(|| LessonsCard::new(Offer::Back { title: settings.practicing_set.clone() }))
}

/// The days kept about the notice of a newer version (#571).
fn update_marks(history: &History) -> UpdateMarks {
    let day = |key| history.meta(key).ok().flatten().and_then(|day| day.parse().ok());
    UpdateMarks { noticed: day(NOTICED_KEY), declined: day(DECLINED_KEY) }
}

/// Whether to ask today if a newer version is out (#571): never with the
/// setting off or on a build made while `developing`; once a day, and only on a
/// day with a notice to give. `asked`: the last day this run of the app did.
/// Right `after_failure` of an update (#576), at once, whatever the marks say.
fn asks_for_update(
    s: &Settings,
    developing: bool,
    asked: Option<NaiveDate>,
    marks: &UpdateMarks,
    today: NaiveDate,
    after_failure: bool,
) -> bool {
    let due = if after_failure { asked.is_none() } else { asked != Some(today) && marks.due(today) };
    s.update_check && !developing && due
}

/// The panel's scale on a screen `screen_h` pixels tall: smaller where
/// [`MENU_SCALE`] would run past the bottom.
fn menu_scale(screen_h: u32) -> u32 {
    (screen_h.saturating_sub(MENU_MARGIN) / menu::HEIGHT as u32).clamp(1, MENU_SCALE)
}

/// The hotkeys as the settings have them, each with what it does.
fn bindings(s: &Settings) -> [(&str, Command); 8] {
    [
        (s.hotkey_challenge.as_str(), Command::Challenge),
        (s.hotkey_summary.as_str(), Command::Summary),
        (s.hotkey_menu.as_str(), Command::Menu),
        (s.hotkey_grab.as_str(), Command::Grab),
        (s.hotkey_progress.as_str(), Command::Progress),
        (s.hotkey_assist.as_str(), Command::Assist),
        (s.hotkey_ambient.as_str(), Command::Ambient),
        (s.hotkey_flashcard.as_str(), Command::Flashcard),
    ]
}

/// The combinations that could not be registered, as the settings write them.
fn taken_keys(hotkeys: &Hotkeys, s: &Settings) -> Vec<String> {
    let all = bindings(s);
    let lost = |cmd| all.iter().find(|(_, c)| *c == cmd).map(|(k, _)| k.to_string());
    hotkeys.taken.iter().filter_map(|(cmd, _)| lost(*cmd)).collect()
}

/// Whether the hotkey `combo` (GNOME shortcut `id`) reaches the app here: a
/// global hotkey that registered, or our GNOME shortcut. Neither (Wayland
/// without `setup`, a combination another program holds) means hints leave
/// it out: the practice one names only the orb.
fn key_works(hotkeys: Option<&Hotkeys>, s: &Settings, combo: &str, id: &str) -> bool {
    match hotkeys {
        Some(h) => !taken_keys(h, s).iter().any(|k| k == combo),
        None => crate::control::gnome::installed() && crate::control::gnome::missing(&[id]).is_empty(),
    }
}

/// The help key as the lesson footers name it (#461): the hotkey where it
/// reaches the app, else the window's own `A`, else none.
fn assist_key(hotkeys: Option<&Hotkeys>, s: &Settings, overlay: bool) -> Option<String> {
    if key_works(hotkeys, s, &s.hotkey_assist, "assist") {
        Some(s.hotkey_assist.clone())
    } else {
        (!overlay).then(|| "A".to_string())
    }
}

/// Built-in decks plus any custom `<decks_dir>/<lang>.toml`.
fn available_languages(paths: &Paths, current: &str) -> Vec<String> {
    let mut langs: Vec<String> = Deck::builtin_languages().iter().map(|l| l.to_string()).collect();
    if let Ok(entries) = std::fs::read_dir(paths.decks_dir()) {
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "toml")
                && let Some(stem) = p.file_stem().and_then(|s| s.to_str())
                && !langs.iter().any(|l| l == stem)
            {
                langs.push(stem.to_string());
            }
        }
    }
    if !langs.iter().any(|l| l == current) {
        langs.push(current.to_string());
    }
    langs
}

fn build_event_loop(resolved: &Resolved) -> Result<EventLoop<UserEvent>> {
    let mut builder = EventLoop::<UserEvent>::with_user_event();
    #[cfg(all(unix, not(target_os = "macos")))]
    if resolved.force_x11 {
        use winit::platform::x11::EventLoopBuilderExtX11;
        builder.with_x11();
    }
    let _ = resolved;
    builder.build().context("could not open a window (no display?)")
}

/// A window with its screen (CPU or GPU presenter) and art canvas.
struct Surface {
    window: Arc<Window>,
    screen: Screen,
    canvas: Canvas,
    scale: u32,
}

/// A card's window (#464, #570), with the mouse over it.
struct CardWindow {
    surface: Surface,
    /// In window pixels; None while the mouse is elsewhere.
    cursor: Option<(f64, f64)>,
    /// Where the button went down: a drag if it moves, a click if not.
    press: Option<(f64, f64)>,
}

impl CardWindow {
    /// The art pixel under the mouse.
    fn art_cursor(&self) -> Option<(i32, i32)> {
        let scale = self.surface.scale as f64;
        self.cursor.map(|(x, y)| ((x / scale).floor() as i32, (y / scale).floor() as i32))
    }

    /// Follows the mouse: a drag moves the card, as the orb. The art pixel of
    /// a click that just ended, if this event ends one.
    fn mouse(&mut self, event: &WindowEvent) -> Option<(i32, i32)> {
        match event {
            WindowEvent::CursorLeft { .. } => self.cursor = None,
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = Some((position.x, position.y));
                // Moving while pressed = drag the card around.
                if let Some((px, py)) = self.press
                    && (position.x - px).abs() + (position.y - py).abs() > 4.0
                {
                    self.press = None;
                    let _ = self.surface.window.drag_window();
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                self.press = self.cursor;
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                return self.press.take().and(self.art_cursor());
            }
            _ => {}
        }
        None
    }
}

/// An overlay window on a monitor beside the primary: its slice of the
/// scene (#423), copied from the strip every frame.
struct Beside {
    surface: Surface,
    slice: platform::Slice,
}

/// An overlay window on one of the other monitors: weather only, following
/// the primary scene's freeze level.
struct Weather {
    surface: Surface,
    scene: Scene,
    last: Instant,
}

/// Shows a window created hidden so it does not take the keyboard (#581), on top of the others.
/// Its "always on top" was asked while it was not on screen, and GNOME ignores that for an
/// unmapped window: it then opens behind the program in use (#648). Asked again once shown.
#[cfg(all(unix, not(target_os = "macos")))]
fn shown_unfocused_on_x11(window: &Window) {
    unfocused_on_x11(window);
    window.set_visible(true);
    window.set_window_level(WindowLevel::AlwaysOnTop);
}

/// Tells the X11 window manager that nobody asked for this window, so it does
/// not get the keyboard when it shows: `_NET_WM_USER_TIME` 0 (EWMH). Nothing
/// on Wayland, where the compositor decides.
#[cfg(all(unix, not(target_os = "macos")))]
fn unfocused_on_x11(window: &Window) {
    use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
    use x11_dl::xlib;
    let (Ok(display), Ok(handle)) = (window.display_handle(), window.window_handle()) else { return };
    let (RawDisplayHandle::Xlib(display), RawWindowHandle::Xlib(handle)) = (display.as_raw(), handle.as_raw()) else {
        return;
    };
    let (Some(display), Ok(lib)) = (display.display, xlib::Xlib::open()) else { return };
    let display = display.as_ptr().cast::<xlib::Display>();
    let never: std::os::raw::c_ulong = 0;
    // SAFETY: winit's own connection, open while `window` is, used from its
    // thread; one 32-bit item, which Xlib takes as a C long.
    unsafe {
        let name = (lib.XInternAtom)(display, c"_NET_WM_USER_TIME".as_ptr(), xlib::False);
        let value = (&raw const never).cast::<std::os::raw::c_uchar>();
        (lib.XChangeProperty)(display, handle.window, name, xlib::XA_CARDINAL, 32, xlib::PropModeReplace, value, 1);
    }
}

/// Whether the window talks to a Wayland compositor, which gives the keyboard
/// to every new window: winit's `with_active(false)` does nothing there (#649).
fn on_wayland(window: &Window) -> bool {
    use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
    window.display_handle().is_ok_and(|d| matches!(d.as_raw(), RawDisplayHandle::Wayland(_)))
}

/// A window's outer rect (title bar included) in physical screen pixels.
fn panel_rect(w: &Window) -> Option<Rect> {
    let (pos, size) = (w.outer_position().ok()?, w.outer_size());
    Some(Rect { x: pos.x, y: pos.y, w: size.width, h: size.height })
}

/// The monitors as winit reports them, for `platform::overlay_layout`.
fn monitors(el: &ActiveEventLoop) -> Vec<platform::Monitor> {
    let primary = el.primary_monitor();
    el.available_monitors()
        .map(|m| {
            let (pos, size) = (m.position(), m.size());
            platform::Monitor {
                rect: Rect { x: pos.x, y: pos.y, w: size.width, h: size.height },
                primary: primary.as_ref() == Some(&m),
            }
        })
        .collect()
}

struct App {
    proxy: EventLoopProxy<UserEvent>,
    /// Latest panel list request; older answers are dropped.
    lists_gen: u64,
    settings: Settings,
    paths: Paths,
    resolved: Resolved,
    commitment: Commitment,
    lesson: Lesson,
    speech: Speech,
    /// Listening to what the computer plays (#462); None = off, and nothing is open.
    ambient: Option<Ambient>,
    /// Which run of it is on: words still on their way from an older one are dropped.
    ambient_run: u64,
    ambient_state: AmbientState,
    /// The outputs being measured for the panel (#517); None = none is open.
    #[cfg(feature = "audio")]
    output_levels: Option<crate::speech::outputs::OutputLevels>,
    hotkeys: Option<Hotkeys>,
    main: Option<Surface>,
    scene: Option<Scene>,
    /// The monitor the main window (overlay) and the orb sit on.
    screen: Rect,
    /// Overlay mode: weather-only windows on the monitors above or below.
    weather: Vec<Weather>,
    /// Overlay mode: the windows on the monitors beside the primary, each
    /// showing its slice of the one scene (#423).
    beside: Vec<Beside>,
    /// The whole scene when it spans several monitors (#423), and the
    /// primary's slice of it; None on one monitor (drawn straight to `main`).
    strip: Option<(Canvas, platform::Slice)>,
    /// The monitors the overlay was laid out for; re-checked every few
    /// seconds so a monitor plugged in, unplugged or resized is followed.
    layout: platform::Overlay,
    next_monitor_check: Instant,
    /// How long the learner has been away from mouse and keyboard (#260).
    away: crate::control::away::Away,
    seed: u64,
    frames: u64,
    menu: Menu,
    menu_win: Option<Surface>,
    /// Open the panel on the next loop turn (needs the ActiveEventLoop).
    want_menu: bool,
    /// The word card (#464): what it shows, and its window while it is open.
    card: FlashcardView,
    card_win: Option<CardWindow>,
    /// Open the card, or close it, on the next loop turn (as `want_menu`).
    want_card: bool,
    /// The job saying the card's word, so its failure is told on the card.
    card_job: Option<u64>,
    /// What changed since the version the learner had (#570), until they close
    /// the card.
    news: Option<WhatsNew>,
    /// The card of new lessons, or the way back to the learner's topics (#622).
    sets_card: Option<LessonsCard>,
    /// Which card `news_win` holds.
    news_of: CardOf,
    /// Its window, or the one of `update`: the same place, one at a time.
    news_win: Option<CardWindow>,
    /// Which of the app's windows has the keyboard, if one does (#649).
    keyboard: Option<WindowId>,
    /// The window system can open a window without the keyboard: false on
    /// Wayland, where the cards nobody asked for wait for it (#649).
    opens_without_keyboard: bool,
    /// The card was closed to open again with new content while it had the
    /// keyboard, after the learner's own click: it may open again at once.
    news_had_keyboard: bool,
    /// The newer version that is out (#571), until the learner answers.
    update: Option<UpdateNotice>,
    update_marks: UpdateMarks,
    /// The last day this run asked whether there is one.
    update_asked: Option<NaiveDate>,
    /// How this copy is updated, found at the start: an update replaces the
    /// file this program runs from.
    update_route: Route,
    /// The files an update (#576) writes; None when the installer did not put this copy where it is.
    update_files: Option<Files>,
    /// Stops the download under way.
    update_cancel: Option<Arc<AtomicBool>>,
    /// The new version waits beside this one: the app closes for it once no lesson runs.
    update_staged: bool,
    /// This start comes from an update that put this version back.
    update_failed: bool,
    /// When to remove the program an earlier update kept, and the tries so far.
    previous_at: Option<(Instant, u32)>,
    /// What the app copied. X11 has it only while its owner does.
    clipboard: Option<arboard::Clipboard>,
    /// When the PROGRESSO numbers were last read from the history.
    progress_at: Instant,
    cursor: (f64, f64),
    /// Where the cursor last moved over the scene, in its pixels, on whichever
    /// window of the row it was (#605): the main one or one beside it.
    scene_cursor: (f32, f32),
    modifiers: Modifiers,
    /// The draggable magic orb (overlay mode; window mode draws it in-scene).
    orb: Option<Surface>,
    orb_press: Option<(f64, f64)>,
    orb_cursor: (f64, f64),
    /// Top-left of the overlay window in screen pixels (maps the orb to the scene).
    overlay_origin: (i32, i32),
    save_orb_at: Option<Instant>,
    /// Why the cheat sheet is up: hovering the orb and/or Ctrl+Alt held.
    orb_hover: bool,
    mods_held: bool,
    /// Magic hand requested by `snowlearner grab` until this moment.
    hand_until: Option<Instant>,
    hand_on: bool,
    test_id: u64,
    last: Instant,
    next_frame: Instant,
}

impl App {
    fn overlay_attributes(rect: Rect) -> WindowAttributes {
        let (pos, size) = (PhysicalPosition::new(rect.x, rect.y), PhysicalSize::new(rect.w, rect.h));
        #[allow(unused_mut)]
        let mut attrs = Window::default_attributes()
            .with_title("Snowlearner")
            .with_transparent(true)
            .with_decorations(false)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_position(pos)
            .with_inner_size(size);
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowAttributesExtWindows;
            attrs = attrs.with_skip_taskbar(true);
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use winit::platform::x11::WindowAttributesExtX11;
            // Unmanaged window: stays above, no taskbar entry, no focus stealing.
            attrs = attrs.with_override_redirect(true);
        }
        attrs
    }

    /// The frost mage as the window icon (title bar, taskbar, Alt+Tab).
    fn icon() -> Option<Icon> {
        let art = crate::scene::mage::portrait();
        Icon::from_rgba(art.bytes().to_vec(), art.w as u32, art.h as u32).ok()
    }

    fn window_attributes(&self) -> WindowAttributes {
        Window::default_attributes()
            .with_title("Snowlearner")
            .with_window_icon(Self::icon())
            .with_inner_size(PhysicalSize::new(1280, 720))
            .with_min_inner_size(PhysicalSize::new(WINDOW_VIRTUAL.0, WINDOW_VIRTUAL.1))
    }

    fn fit(&mut self, width: u32, height: u32) {
        let Some(main) = &mut self.main else { return };
        main.scale = if self.resolved.overlay {
            self.settings.scale_for(height)
        } else {
            (width / WINDOW_VIRTUAL.0).min(height / WINDOW_VIRTUAL.1).max(1)
        };
        let (vw, vh) = (width.div_ceil(main.scale) as i32, height.div_ceil(main.scale) as i32);
        main.canvas = Canvas::new(vw, vh);
        // Over several monitors side by side, one scene across them all (#423).
        let scale = main.scale;
        self.strip = None;
        // Every monitor's columns, left to right, and which one holds the HUD.
        let (mut monitors, mut primary) = (vec![(0, vw)], 0);
        if self.resolved.overlay && !self.beside.is_empty() {
            let mut cut = platform::slices(&self.layout.strip, scale);
            if let Some(p) = cut.iter_mut().find(|c| c.rect == self.layout.primary) {
                // The main window's real size, whatever the layout said.
                p.w = vw;
                p.h = vh;
            }
            let mut x0 = 0;
            for c in &mut cut {
                c.x0 = x0;
                x0 += c.w;
            }
            for b in &mut self.beside {
                if let Some(c) = cut.iter().find(|c| c.rect == b.slice.rect) {
                    b.slice = *c;
                    b.surface.scale = scale;
                    if (b.surface.canvas.w, b.surface.canvas.h) != (c.w, c.h) {
                        b.surface.canvas = Canvas::new(c.w, c.h);
                    }
                }
            }
            if let Some(i) = cut.iter().position(|c| c.rect == self.layout.primary) {
                let p = cut[i];
                self.strip = Some((Canvas::new(x0, vh), p));
                self.overlay_origin = platform::scene_origin(&p, scale);
                monitors = cut.iter().map(|c| (c.x0, c.w)).collect();
                primary = i;
            }
        }
        let w = self.strip.as_ref().map_or(vw, |(c, _)| c.w);
        if let Some(scene) = &mut self.scene {
            scene.resize(w, vh);
            scene.set_monitors(&monitors, primary);
        }
    }

    /// Screen pixels inside the main window to scene pixels: past the slices
    /// left of the primary when the scene spans several monitors (#423).
    fn to_scene_xy(&self, (x, y): (f64, f64)) -> (f32, f32) {
        let scale = self.main.as_ref().map(|m| m.scale).unwrap_or(1);
        match &self.strip {
            Some((strip, p)) => p.cursor_to_scene((x, y), scale, strip.h),
            None => ((x / scale as f64) as f32, (y / scale as f64) as f32),
        }
    }

    /// The cursor moved over the scene, on the main window or one beside it.
    fn scene_cursor_moved(&mut self, (x, y): (f32, f32)) {
        self.scene_cursor = (x, y);
        self.orb_hover = self.scene.as_ref().is_some_and(|sc| sc.orb_at(x, y));
        if self.hand_on
            && let Some(scene) = &mut self.scene
        {
            scene.hand_move(x, y);
        }
    }

    /// A button pressed on the scene, where the cursor last moved.
    fn scene_press(&mut self, button: MouseButton) {
        let (x, y) = self.scene_cursor;
        // The orb wins over the hand and the snow: always reachable.
        let on_orb = self.scene.as_ref().is_some_and(|s| s.orb_at(x, y));
        match (button, on_orb) {
            (MouseButton::Left, true) => self.orb_click(),
            (MouseButton::Right, true) => self.toggle_pause(),
            (MouseButton::Left, false) if self.hand_on => {
                if let Some(scene) = &mut self.scene {
                    scene.grab_at(x, y);
                }
            }
            (MouseButton::Left, false) => {
                if let Some(scene) = &mut self.scene {
                    scene.poke(x, y);
                }
            }
            _ => {}
        }
    }

    /// One click-through window per monitor beside the primary (#423),
    /// showing its slice of the scene. Skipped where the desktop can't show
    /// through: an opaque window would black out a screen.
    fn open_beside(&mut self, el: &ActiveEventLoop) {
        self.beside.clear();
        let rects: Vec<Rect> = self.layout.beside().collect();
        for rect in rects {
            let Ok(window) = el.create_window(Self::overlay_attributes(rect)).map(Arc::new) else {
                eprintln!("could not open the scene on the monitor at {},{}", rect.x, rect.y);
                continue;
            };
            // Click-through, unless the magic hand is already on (#605).
            let _ = window.set_cursor_hittest(self.hand_on);
            window.set_cursor_visible(!self.hand_on);
            let screen = match Screen::new(window.clone(), true) {
                Ok(s) if s.transparent() => s,
                Ok(_) => {
                    eprintln!("No transparent windows: the scene stays on the primary monitor.");
                    self.beside.clear();
                    return;
                }
                Err(e) => {
                    eprintln!("could not draw the scene on another monitor: {e:#}");
                    continue;
                }
            };
            let slice = platform::Slice { rect, x0: 0, w: 1, h: 1 };
            self.beside
                .push(Beside { surface: Surface { window, screen, canvas: Canvas::new(1, 1), scale: 1 }, slice });
        }
    }

    fn input(&mut self, input: Input) {
        let Some(scene) = &mut self.scene else { return };
        for job in self.lesson.handle(input, scene) {
            self.speech.send(job);
        }
        if let Some(note) = self.lesson.take_trace_note() {
            crate::speech::trace::line(format_args!("{note}"));
        }
    }

    fn command(&mut self, cmd: Command, el: &ActiveEventLoop) {
        match cmd {
            Command::Challenge => self.input(Input::Primary),
            Command::Summary => self.input(Input::Summary),
            Command::Dismiss => self.input(Input::Dismiss),
            Command::Assist => self.input(Input::Assist),
            Command::Menu => self.want_menu = true,
            Command::Progress => {
                self.menu.show(menu::Tab::Progress);
                self.menu.progress = None; // fresh numbers
                self.want_menu = true;
            }
            Command::Pause => self.toggle_pause(),
            Command::Ambient => self.toggle_ambient(),
            Command::Flashcard => self.want_card = true,
            Command::Reload => {
                self.reload_deck();
                self.refresh_sets();
            }
            Command::Grab => {
                self.hand_until = match self.hand_until {
                    Some(_) => None,
                    None => Some(Instant::now() + Duration::from_secs(15)),
                };
            }
            Command::Quit => el.exit(),
        }
    }

    /// The deck read again, with the learner's lesson sets (#620): `pack add`
    /// and `pack remove` ask for it, so a set shows without a restart.
    fn reload_deck(&mut self) {
        let n = self.settings.native;
        let Some(scene) = &mut self.scene else { return };
        match self.settings.deck(&self.paths.decks_dir()) {
            Ok(deck) => {
                self.menu.topics = deck.topic_counts(&self.settings.max_level);
                self.menu.levels = deck.topic_levels();
                let known = deck.topics();
                self.settings.topics.retain(|t| known.contains(t));
                if let Ok(history) = History::open(&self.paths.db_file()) {
                    self.sets_card = lessons_offer(&history, &deck, &self.settings);
                    if self.news_of == CardOf::Sets {
                        // Opens again with what changed (`reopen_news`, spelled out: `scene` is borrowed).
                        let had = self.news_win.as_ref().is_some_and(|w| Some(w.surface.window.id()) == self.keyboard);
                        (self.news_win, self.news_had_keyboard) = (None, had);
                    }
                }
                self.lesson.reload_deck(deck, scene);
                // The topics may have changed with it (a set turned off or deleted): the lesson
                // follows the settings, or it keeps picking from what is gone.
                let topics = self.settings.topics.clone();
                self.lesson.set_options(|o| o.topics = topics, scene);
                scene.hud.toast(T::LessonsReloaded.get(n), 3.0);
            }
            Err(e) => scene.hud.toast(T::DeckUnavailable.fill(n, &[&format!("{e:#}")]), 5.0),
        }
    }

    fn ctrl(&self) -> bool {
        self.modifiers.state().control_key() || self.modifiers.state().super_key()
    }

    /// A small window over the desktop that takes the mouse: the orb, the word card.
    fn floating_attributes(title: &str, pos: PhysicalPosition<i32>, size: PhysicalSize<u32>) -> WindowAttributes {
        #[allow(unused_mut)]
        let mut attrs = Window::default_attributes()
            .with_title(title)
            .with_transparent(true)
            .with_decorations(false)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_position(pos)
            .with_inner_size(size);
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowAttributesExtWindows;
            attrs = attrs.with_skip_taskbar(true);
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use winit::platform::x11::{WindowAttributesExtX11, WindowType};
            attrs = attrs.with_x11_window_type(vec![WindowType::Utility]);
        }
        attrs
    }

    fn open_orb(&mut self, el: &ActiveEventLoop) {
        let m = self.screen;
        let scale = self.settings.scale_for(m.h).max(2);
        let side = ORB_ART as u32 * scale;
        let pos = if self.settings.orb_x >= 0 && self.settings.orb_y >= 0 {
            PhysicalPosition::new(self.settings.orb_x, self.settings.orb_y)
        } else {
            PhysicalPosition::new(m.x + m.w as i32 - side as i32 - 24, m.y + 48)
        };
        // Starting the app must not take the keyboard from the program in use (#581), as the card
        // of what changed does (#570): X11 has no `with_active`, there the window is marked first.
        let x11 = cfg!(all(unix, not(target_os = "macos")));
        let attrs = Self::floating_attributes("Snowlearner orb", pos, PhysicalSize::new(side, side))
            .with_active(false)
            .with_visible(!x11);
        let Ok(window) = el.create_window(attrs).map(Arc::new) else {
            eprintln!("could not create the orb; use the panel hotkey instead");
            return;
        };
        #[cfg(all(unix, not(target_os = "macos")))]
        shown_unfocused_on_x11(&window);
        match Screen::new(window.clone(), true) {
            Ok(screen) => {
                self.orb = Some(Surface { window, screen, canvas: Canvas::new(ORB_ART, ORB_ART), scale });
                self.sync_hole(pos.x, pos.y);
            }
            Err(e) => eprintln!("could not draw the orb: {e:#}"),
        }
    }

    /// One click-through weather window per extra monitor. Skipped where the
    /// desktop can't show through: an opaque window would black out a screen.
    fn open_weather(&mut self, el: &ActiveEventLoop, rects: &[Rect], seed: u64) {
        for (i, &rect) in rects.iter().enumerate() {
            let scale = self.settings.scale_for(rect.h);
            let Ok(window) = el.create_window(Self::overlay_attributes(rect)).map(Arc::new) else {
                eprintln!("could not open the snow on the monitor at {},{}", rect.x, rect.y);
                continue;
            };
            let _ = window.set_cursor_hittest(false);
            let screen = match Screen::new(window.clone(), true) {
                Ok(s) if s.transparent() => s,
                Ok(_) => {
                    eprintln!("No transparent windows: the other monitors stay without snow.");
                    return;
                }
                Err(e) => {
                    eprintln!("could not draw the snow on another monitor: {e:#}");
                    continue;
                }
            };
            let size = window.inner_size();
            let (w, h) = (size.width.div_ceil(scale) as i32, size.height.div_ceil(scale) as i32);
            let scene = Scene::weather(w, h, seed.wrapping_add(i as u64 + 1), self.commitment.pace(), true);
            let surface = Surface { window, screen, canvas: Canvas::new(w, h), scale };
            self.weather.push(Weather { surface, scene, last: Instant::now() });
        }
    }

    /// The panel or a card on screen, while the overlay could cover it. Only
    /// one of them is open at a time.
    fn panel_rect(&self) -> Option<Rect> {
        let card = self.card_win.as_ref().or(self.news_win.as_ref()).map(|w| &w.surface);
        let open = self.menu_win.as_ref().or(card);
        open.filter(|_| self.resolved.overlay).and_then(|m| panel_rect(&m.window))
    }

    /// Follows a monitor change: the main overlay moves/resizes onto the
    /// primary monitor (a `Resized` event refits the scene) and the weather
    /// windows are rebuilt for the other monitors.
    fn relayout(&mut self, el: &ActiveEventLoop, new: platform::Overlay) {
        let p = new.primary;
        if let Some(m) = &self.main {
            m.window.set_outer_position(PhysicalPosition::new(p.x, p.y));
            let _ = m.window.request_inner_size(PhysicalSize::new(p.w, p.h));
        }
        self.screen = p;
        self.overlay_origin = (p.x, p.y);
        self.weather.clear();
        self.open_weather(el, &new.weather, self.seed);
        self.layout = new;
        self.open_beside(el);
        // Refit now; a `Resized` event refits again once the window has moved.
        self.fit(p.w, p.h);
        if let Some(pos) = self.orb.as_ref().and_then(|o| o.window.outer_position().ok()) {
            self.sync_hole(pos.x, pos.y);
        }
    }

    /// Steps and draws the weather window `i` at the primary's freeze level.
    fn draw_weather(&mut self, i: usize) {
        let level = self.scene.as_ref().map(Scene::freeze_level).unwrap_or(0.0);
        let paused = self.scene.as_ref().is_some_and(Scene::paused);
        let suns = self.scene.as_ref().map_or(0, Scene::suns);
        // The black hole in screen pixels: this screen's snow is pulled toward it.
        let main_scale = self.main.as_ref().map_or(1.0, |m| m.scale as f32);
        let (hx, hy) = self.scene.as_ref().map_or((0.0, 0.0), |s| s.hole);
        let hole = (hx * main_scale + self.overlay_origin.0 as f32, hy * main_scale + self.overlay_origin.1 as f32);
        let panel = self.panel_rect();
        let Some(wx) = self.weather.get_mut(i) else { return };
        let now = Instant::now();
        let dt = (now - wx.last).as_secs_f32().min(0.2);
        wx.last = now;
        wx.scene.set_freeze_target(level);
        wx.scene.follow_suns(suns);
        let at = wx.surface.window.outer_position().map(|p| (p.x, p.y)).unwrap_or_default();
        let s = wx.surface.scale as f32;
        wx.scene.hole = ((hole.0 - at.0 as f32) / s, (hole.1 - at.1 as f32) / s);
        wx.scene.set_paused(paused);
        wx.scene.keep_clear = panel.map(|win| platform::to_scene(win, at, wx.surface.scale));
        wx.scene.step(dt);
        wx.scene.draw(&mut wx.surface.canvas);
        wx.surface.screen.present(&wx.surface.canvas, wx.surface.scale);
    }

    /// Points the black hole at the orb's center (screen → scene coordinates).
    fn sync_hole(&mut self, orb_x: i32, orb_y: i32) {
        let (Some(orb), Some(main), Some(scene)) = (&self.orb, &self.main, &mut self.scene) else { return };
        let half = (ORB_ART as u32 * orb.scale / 2) as i32;
        let (sx, sy) = (orb_x + half - self.overlay_origin.0, orb_y + half - self.overlay_origin.1);
        scene.hole = (sx as f32 / main.scale as f32, sy as f32 / main.scale as f32);
        scene.orb_r = crate::scene::ORB_R * orb.scale as f32 / main.scale as f32;
    }

    fn draw_orb(&mut self) {
        let (time, paused, look) =
            self.scene.as_ref().map(|s| (s.time, s.paused(), s.orb_look())).unwrap_or((0.0, false, Default::default()));
        if let Some(o) = &mut self.orb {
            o.canvas.clear(crate::render::canvas::CLEAR);
            let c = ORB_ART as f32 / 2.0;
            crate::scene::vortex::draw_orb(&mut o.canvas, (c, c), 6.0, time, paused, look);
            o.screen.present(&o.canvas, o.scale);
        }
    }

    /// Orb clicks (overlay orb window or the in-scene orb): click = practice,
    /// Ctrl+click = panel, Shift+click = word card.
    fn orb_click(&mut self) {
        use crate::speech::trace;
        if self.ctrl() {
            trace::line(format_args!("{}", trace::orb_pressed(None)));
            self.want_menu = true;
        } else if self.modifiers.state().shift_key() {
            trace::line(format_args!("orb pressed: word card"));
            self.want_card = true;
        } else {
            if let Some(scene) = &mut self.scene {
                let played = scene.press_orb(); // only a show on the orb (#410)
                trace::line(format_args!("{}", trace::orb_pressed(Some(played))));
            }
            self.input(Input::Primary);
        }
    }

    fn toggle_pause(&mut self) {
        self.menu.paused = !self.menu.paused;
        if let Some(scene) = &mut self.scene {
            for job in self.lesson.set_paused(self.menu.paused, scene) {
                self.speech.send(job);
            }
            scene.set_paused(self.menu.paused);
            let msg = if self.menu.paused { T::PauseOn } else { T::PauseOff };
            scene.hud.toast(msg.get(self.settings.native), 3.0);
        }
    }

    /// Ambient listening on or off (#462), from the hotkey, the command or the panel.
    fn toggle_ambient(&mut self) {
        if self.ambient.take().is_some() {
            self.ambient_run += 1;
            self.menu.ambient = false;
            if let Some(scene) = &mut self.scene {
                scene.hud.ambient = None;
                scene.hud.toast(T::AmbientStopped.get(self.settings.native), 3.0);
            }
        } else {
            self.start_ambient();
        }
    }

    /// Starts listening with the settings as they are now, ending an earlier run.
    fn start_ambient(&mut self) {
        self.ambient = None;
        self.ambient_run += 1;
        let cfg = AmbientSettings::from(&self.settings, &self.paths);
        let server = cfg.remote.as_ref().map(|r| menu::engine_label(r.engine, self.settings.native).to_string());
        self.ambient_state.start(server);
        let (run, proxy) = (self.ambient_run, self.proxy.clone());
        let held = self.speech.busy() || !self.lesson.is_idle();
        self.ambient = Some(Ambient::start(cfg, held, move |ev| {
            let _ = proxy.send_event(UserEvent::Ambient(run, ev));
        }));
        self.menu.ambient = true;
        self.show_ambient();
    }

    fn ambient_event(&mut self, ev: AmbientEvent) {
        if let Some(text) = self.ambient_state.event(ev) {
            self.lesson.hear(&text);
        }
        self.show_ambient();
    }

    /// Measures the outputs exactly while a list of them is on screen (#517).
    #[cfg(feature = "audio")]
    fn watch_outputs(&mut self) {
        let wanted = self.menu_win.is_some() && self.menu.picks_output();
        if self.output_levels.as_ref().is_some_and(|l| !wanted || l.names() != self.menu.speakers) {
            self.output_levels = None;
        }
        if wanted && self.output_levels.is_none() {
            self.menu.output_levels.clear();
            let proxy = self.proxy.clone();
            self.output_levels = Some(crate::speech::outputs::OutputLevels::start(&self.menu.speakers, move |now| {
                let _ = proxy.send_event(UserEvent::OutputLevels(now));
            }));
        }
    }

    fn show_ambient(&mut self) {
        if let Some(scene) = &mut self.scene {
            scene.hud.ambient = Some(self.ambient_state.sign(self.settings.native));
        }
    }

    /// A setting changed in the panel (or by a key): persist and apply live.
    fn apply(&mut self, item: Item) {
        if let Err(e) = self.settings.save(&self.paths.config_file()) {
            eprintln!("could not save settings: {e:#}");
        }
        if matches!(item, Item::Language | Item::Native) {
            self.refresh_audio_lists(); // the voices follow the languages
        }
        if let Some(combo) = menu::combo(&self.settings, item) {
            self.rebind_hotkeys(&combo);
        }
        let n = self.settings.native;
        let Some(scene) = &mut self.scene else { return };
        match item {
            Item::Language | Item::Native => {
                // Your own language changes every text, the cue voice and the deck's meanings.
                scene.set_native(n);
                self.lesson.set_options(|o| o.native = n, scene);
                match self.settings.deck(&self.paths.decks_dir()) {
                    Ok(deck) => {
                        self.menu.topics = deck.topic_counts(&self.settings.max_level);
                        self.menu.levels = deck.topic_levels();
                        self.settings.topics.clear();
                        self.lesson.set_options(|o| o.topics.clear(), scene);
                        self.lesson.set_deck(deck, scene);
                        if item == Item::Native {
                            let learning = crate::lang::text::language_name(n, &self.settings.learning);
                            scene.hud.toast(T::NativeToast.fill(n, &[&learning]), 3.0);
                        }
                    }
                    Err(e) => scene.hud.toast(T::DeckUnavailable.fill(n, &[&format!("{e:#}")]), 5.0),
                }
                self.speech.send(Job::Configure(Box::new(VoiceSettings::from(&self.settings, &self.paths))));
            }
            // The interview now calls you by it, or leaves out what needs it (#340).
            Item::Name => match self.settings.deck(&self.paths.decks_dir()) {
                Ok(deck) => {
                    self.menu.topics = deck.topic_counts(&self.settings.max_level);
                    self.menu.levels = deck.topic_levels();
                    self.lesson.set_deck(deck, scene);
                    // A skip (Esc on the first start) says nothing; the panel already closed the field.
                    if !self.settings.learner_name.is_empty() {
                        scene.hud.toast(T::NameSaved.get(n), 3.0);
                    }
                }
                Err(e) => scene.hud.toast(T::DeckUnavailable.fill(n, &[&format!("{e:#}")]), 5.0),
            },
            Item::Commitment => {
                self.commitment = self.settings.commitment;
                let pace = self.commitment.pace();
                scene.set_pace(pace);
                self.lesson.set_options(|o| o.ask_every = pace.ask_every, scene);
                scene.hud.toast(T::CommitmentToast.fill(n, &[&self.commitment.label(n)]), 2.5);
            }
            Item::Topic => {
                let topics = self.settings.topics.clone();
                self.lesson.set_options(|o| o.topics = topics, scene);
            }
            Item::Level => {
                let lvl = self.settings.max_level.clone();
                self.lesson.set_options(|o| o.max_level = lvl, scene);
            }
            Item::Practice => {
                let p = self.settings.practice;
                self.lesson.set_options(|o| o.practice = p, scene);
            }
            Item::Exercise => {
                let e = self.settings.exercise;
                self.lesson.set_options(|o| o.exercise = e, scene);
            }
            Item::DialogueTurns => {
                let t = self.settings.dialogue_turns;
                self.lesson.set_options(|o| o.dialogue_turns = t, scene);
            }
            Item::Answer => {
                let a = self.settings.answer;
                self.lesson.set_options(|o| o.answer = a, scene);
            }
            Item::Goal => {
                let g = self.settings.daily_goal;
                self.lesson.set_options(|o| o.daily_goal = g, scene);
            }
            Item::Mode => scene.hud.toast(T::ModeRestart.get(n), 3.0),
            // Kept for the next right answer: the lesson asks, the worker holds the audio (#273).
            Item::ReplayVoice => {
                let on = self.settings.replay_voice;
                self.lesson.set_options(|o| o.replay_voice = on, scene);
                self.speech.send(Job::Configure(Box::new(VoiceSettings::from(&self.settings, &self.paths))));
            }
            Item::Mic
            | Item::Speaker
            | Item::Engine
            | Item::Endpoint
            | Item::VoiceNative
            | Item::VoiceLearning
            | Item::SttEngine
            | Item::SttEndpoint
            | Item::SttKey => {
                self.speech.send(Job::Configure(Box::new(VoiceSettings::from(&self.settings, &self.paths))));
                // A key, or Groq picked with one, is checked at once: before a lesson depends on it.
                let groq = self.settings.stt_engine == crate::speech::remote::SttEngine::Groq;
                let keyed = !self.settings.stt_key.trim().is_empty();
                if keyed && (item == Item::SttKey || (item == Item::SttEngine && groq)) {
                    self.test_id += 1;
                    self.menu.test_result = T::KeyChecking.get(n).into();
                    self.speech.send(Job::CheckKey { id: self.test_id });
                }
                if matches!(item, Item::Engine | Item::Endpoint) {
                    let desc = self.settings.voice().describe();
                    scene.hud.toast(T::VoiceToast.fill(n, &[&desc]), 3.0);
                    self.refresh_audio_lists();
                }
            }
            _ => {}
        }
        if matches!(item, Item::Language | Item::Native | Item::Level) {
            self.fit_topic();
        }
        // What is heard, by whom and in which language: listening starts over with it.
        let ambient = [Item::AmbientDevice, Item::AmbientEngine, Item::Language, Item::Native];
        if self.ambient.is_some() && ambient.contains(&item) {
            self.start_ambient();
        }
    }

    /// A hotkey was changed to `combo` in the panel: the new set is registered
    /// at once (no restart), a combination another program has is said and
    /// marked, and every hint that names a hotkey shows the new keys — the
    /// warrior's tips, the lesson footers, the shortcut sheet.
    fn rebind_hotkeys(&mut self, combo: &str) {
        let n = self.settings.native;
        let mut note = T::KeySetToast.fill(n, &[&combo]);
        if let Some(hotkeys) = &mut self.hotkeys {
            hotkeys.rebind(&bindings(&self.settings));
            for (_, why) in &hotkeys.taken {
                eprintln!("Hotkey unavailable: {why}");
            }
            self.menu.keys_taken = taken_keys(hotkeys, &self.settings);
            if self.menu.keys_taken.iter().any(|k| k == combo) {
                note = T::KeyTakenToast.fill(n, &[&combo]);
            }
        } else {
            // No global hotkeys here (Wayland): the desktop's own shortcuts call us.
            let exe = std::env::current_exe().ok().and_then(|p| p.canonicalize().ok());
            let list = crate::cli::commands::shortcut_list(&self.settings);
            let updated = crate::control::gnome::installed()
                && exe.is_some_and(|e| crate::control::gnome::install(&e.display().to_string(), &list).is_ok());
            if !updated {
                note = T::KeyDesktopToast.get(n).into();
            }
        }
        let (practice, recap) = (self.settings.hotkey_challenge.clone(), self.settings.hotkey_summary.clone());
        let works = key_works(self.hotkeys.as_ref(), &self.settings, &practice, "say");
        let assist = assist_key(self.hotkeys.as_ref(), &self.settings, self.resolved.overlay);
        let Some(scene) = &mut self.scene else { return };
        let keys = |o: &mut lesson::Options| {
            (o.hotkey, o.hotkey_works, o.summary_hotkey, o.assist_hotkey) = (practice, works, recap, assist);
        };
        self.lesson.set_options(keys, scene);
        scene.hud.cheats = None; // rebuilt with the new keys when next shown
        scene.hud.toast(note, 4.0);
    }

    /// Keeps topics and level compatible: the panel lists only topics with
    /// something at this level (and how much), and ticked topics left with
    /// nothing are unticked (saved, and said) instead of every lesson failing
    /// to find a phrase. Topics the deck doesn't have are dropped quietly.
    fn fit_topic(&mut self) {
        self.menu.topics = self.lesson.topics();
        self.menu.levels = self.lesson.topic_levels();
        let Some(scene) = &mut self.scene else { return };
        let dropped = self.lesson.drop_empty_topics(scene);
        let kept = &self.lesson.options().topics;
        if *kept != self.settings.topics {
            self.settings.topics = kept.clone();
            if let Err(e) = self.settings.save(&self.paths.config_file()) {
                eprintln!("could not save settings: {e:#}");
            }
        }
        if !dropped.is_empty() {
            scene.hud.toast(crate::app::lesson::topic_dropped(self.settings.native, &dropped), 6.0);
        }
    }

    fn menu_action(&mut self, action: Action, el: &ActiveEventLoop) {
        match action {
            Action::None => {}
            Action::Changed(item) => {
                self.apply(item);
                if item == Item::MyLessons {
                    self.reload_deck();
                    self.refresh_sets();
                }
                self.refresh_level_offer();
            }
            Action::LevelStay => {
                self.lesson.decline_level_up();
                let days = crate::app::lesson::LEVEL_UP_PAUSE_DAYS;
                if let Some(scene) = &mut self.scene {
                    scene.hud.toast(T::LevelUpLater.fill(self.settings.native, &[&days]), 4.0);
                }
            }
            Action::PracticeNow => {
                self.menu_win = None;
                self.input(Input::Primary);
            }
            Action::Flashcard => self.want_card = true,
            Action::Summary => {
                self.menu_win = None;
                self.input(Input::Summary);
            }
            Action::TogglePause => self.toggle_pause(),
            Action::ToggleAmbient => self.toggle_ambient(),
            Action::TestMic => {
                self.test_id += 1;
                self.menu.meter = Some(0.0);
                self.menu.test_result = T::TestListening.get(self.settings.native).into();
                self.speech.send(Job::MicTest { id: self.test_id, lang: self.settings.learning.clone() });
            }
            Action::TestVoices => {
                self.test_id += 1;
                self.menu.test_result = T::TestPlaying.get(self.settings.native).into();
                let native = self.settings.native.code();
                let parts = vec![
                    Utterance { text: sample_text(native).into(), lang: native.into(), speed: Speed::Normal },
                    Utterance {
                        text: sample_text(&self.settings.learning).into(),
                        lang: self.settings.learning.clone(),
                        speed: target_speed(&self.settings.max_level),
                    },
                ];
                self.speech.send(Job::Speak { id: self.test_id, parts });
            }
            Action::CopyLessonsStart => {
                use crate::cli::skill;
                let installed =
                    skill::skills_dir(None).is_some_and(|d| skill::state(&skill::file(&d)) != skill::State::Missing);
                let (text, note) = if installed {
                    ("/snowlearner-lessons", T::MyLessonsPasteInAgent)
                } else {
                    ("snowlearner skill install", T::MyLessonsInstallFirst)
                };
                self.menu.sets_note = match self.copy(text) {
                    Ok(()) => note.get(self.settings.native).into(),
                    Err(e) => T::MyLessonsFailed.fill(self.settings.native, &[&e]),
                };
            }
            Action::ShareSet(id) => {
                let n = self.settings.native;
                let packs = self.paths.decks_dir().join(crate::learn::pack::DIR);
                self.menu.sets_note = match crate::learn::pack::file_of(&packs, &id) {
                    Some(file) => match self.copy(&file.display().to_string()) {
                        Ok(()) => T::MyLessonsShared.get(n).into(),
                        Err(e) => T::MyLessonsFailed.fill(n, &[&e]),
                    },
                    None => T::PackNotFound.fill(n, &[&id]),
                };
            }
            Action::DeleteSet(id) => {
                let n = self.settings.native;
                let packs = self.paths.decks_dir().join(crate::learn::pack::DIR);
                let title = self.menu.sets.iter().find(|r| r.id == id).map_or(id.clone(), |r| r.title.clone());
                let removed = crate::learn::pack::file_of(&packs, &id)
                    .ok_or_else(|| T::PackNotFound.fill(n, &[&id]))
                    .and_then(|f| std::fs::remove_file(f).map_err(|e| e.to_string()));
                self.menu.sets_note = match removed {
                    Ok(()) => {
                        self.settings.forget_set(&id, &title);
                        if let Err(e) = self.settings.save(&self.paths.config_file()) {
                            eprintln!("could not save settings: {e:#}");
                        }
                        self.reload_deck();
                        T::MyLessonsDeleted.fill(n, &[&title])
                    }
                    Err(e) => T::MyLessonsFailed.fill(n, &[&e]),
                };
                self.refresh_sets();
            }
            Action::Quit => el.exit(),
            Action::Close => self.menu_win = None,
        }
    }

    /// Text on the clipboard, kept by this app until something else is copied.
    fn copy(&mut self, text: &str) -> Result<(), String> {
        let owner = self.clipboard.take().map_or_else(arboard::Clipboard::new, Ok);
        let owner = owner.and_then(|mut o| o.set_text(text).map(|()| o)).map_err(|e| e.to_string())?;
        self.clipboard = Some(owner);
        Ok(())
    }

    /// "Minhas lições" from the deck the lessons use, or will once this one ends.
    fn refresh_sets(&mut self) {
        self.menu.sets = self.lesson.my_sets();
        self.menu.sets_changed();
    }

    /// Reloads the ÁUDIO tab lists (voices depend on the engine and language)
    /// in the background; the panel shows what it had until they arrive.
    fn refresh_audio_lists(&mut self) {
        self.lists_gen += 1;
        let (id, settings, proxy) = (self.lists_gen, self.settings.clone(), self.proxy.clone());
        let spawned = std::thread::Builder::new().name("audio-lists".into()).spawn(move || {
            let started = Instant::now();
            let lists = AudioLists::load(&settings);
            crate::speech::trace::line(format_args!("panel lists in {:.1} s", started.elapsed().as_secs_f32()));
            let _ = proxy.send_event(UserEvent::AudioLists(id, Box::new(lists)));
        });
        if let Err(e) = spawned {
            eprintln!("could not load the panel lists: {e}");
        }
    }

    /// Ctrl+V in the panel's open field: the clipboard's text goes in as if typed.
    fn paste_into_panel(&mut self) {
        match arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
            Ok(text) => self.menu.paste(&text, &mut self.settings),
            Err(e) => self.menu.test_result = T::PasteFailed.fill(self.settings.native, &[&e]),
        }
    }

    /// Results of the panel's mic/voice tests (not lesson events).
    fn test_event(&mut self, ev: SpeechEvent) {
        if self.card_job == Some(ev.id()) {
            if matches!(ev, SpeechEvent::Failed { .. }) {
                self.card.voice_failed();
            }
            return;
        }
        if ev.id() != self.test_id {
            return;
        }
        let n = self.settings.native;
        let failed = T::TestError.fill(n, &[&""]);
        match ev {
            SpeechEvent::Level { level, .. } => self.menu.meter = Some(level),
            SpeechEvent::Thinking { .. } => self.menu.test_result = T::TestThinking.get(n).into(),
            SpeechEvent::Heard { text, .. } => {
                self.menu.meter = None;
                self.menu.test_result = T::TestHeard.fill(n, &[&text]);
            }
            SpeechEvent::NoSpeech { .. } => {
                self.menu.meter = None;
                self.menu.test_result = T::TestNothing.get(n).into();
            }
            SpeechEvent::Failed { error, .. } => {
                self.menu.meter = None;
                self.menu.test_result = T::TestError.fill(n, &[&error]);
            }
            SpeechEvent::Refused { refusal, .. } => {
                self.menu.meter = None;
                self.menu.test_result = crate::lang::text::refusal(n, refusal).into();
            }
            SpeechEvent::KeyWorks { .. } => self.menu.test_result = T::KeyWorks.get(n).into(),
            // The worker reports Spoken even after a part failed: keep the error.
            SpeechEvent::Spoken { .. } if !self.menu.test_result.starts_with(&failed) => {
                self.menu.test_result = T::TestVoicesDone.get(n).into()
            }
            SpeechEvent::Spoken { .. } => {}
            SpeechEvent::Part { .. } => {}
        }
    }

    /// Magic hand: on while Ctrl+Alt is held, for 15 s after `grab`, or while
    /// someone is being carried. The overlay only takes clicks while it's on.
    fn update_hand(&mut self) {
        if self.hand_until.is_some_and(|t| Instant::now() >= t) {
            self.hand_until = None;
        }
        let holding = self.scene.as_ref().is_some_and(|s| s.holding().is_some());
        let want = self.mods_held || self.hand_until.is_some() || holding;
        if want == self.hand_on {
            return;
        }
        self.hand_on = want;
        if let Some(main) = &self.main {
            if self.resolved.overlay {
                let _ = main.window.set_cursor_hittest(want);
            }
            main.window.set_cursor_visible(!want);
        }
        // The monitors beside the main one take the mouse only with the hand
        // on, and the same switch gives it back on all of them (#605).
        for b in &self.beside {
            let _ = b.surface.window.set_cursor_hittest(want);
            b.surface.window.set_cursor_visible(!want);
        }
        let (x, y) = self.scene_cursor;
        if let Some(scene) = &mut self.scene {
            scene.set_hand(want);
            if want {
                scene.hand_move(x, y);
            }
        }
    }

    /// Shows or hides the shortcut sheet next to the orb.
    fn update_cheats(&mut self) {
        let want = self.orb_hover || self.mods_held;
        let Some(scene) = &mut self.scene else { return };
        if !want {
            scene.hud.cheats = None;
            return;
        }
        if scene.hud.cheats.is_some() {
            return;
        }
        let n = self.settings.native;
        let keys = [
            (self.settings.hotkey_challenge.as_str(), T::CheatPractice.get(n)),
            (self.settings.hotkey_assist.as_str(), T::CheatAssist.get(n)),
            (self.settings.hotkey_menu.as_str(), T::CheatPanel.get(n)),
            (self.settings.hotkey_summary.as_str(), T::CheatRecap.get(n)),
            (self.settings.hotkey_grab.as_str(), T::CheatHand.get(n)),
            (self.settings.hotkey_progress.as_str(), T::CheatProgress.get(n)),
            (self.settings.hotkey_ambient.as_str(), T::CheatAmbient.get(n)),
            (self.settings.hotkey_flashcard.as_str(), T::CheatFlashcard.get(n)),
        ];
        // The HUD is drawn over the stage only (#423): the orb from its left.
        let anchor = (scene.hole.0 - scene.stage_span().0, scene.hole.1);
        scene.hud.cheats = Some(Cheats::from_hotkeys(anchor, &keys, T::CheatFooter.get(n)));
    }

    /// Whether the panel offers moving up a level (#224), as the lesson says.
    fn refresh_level_offer(&mut self) {
        let offer = self.lesson.level_offer().map(str::to_string);
        if offer.is_some() && self.menu.level_offer.is_none() {
            self.menu.level_yes = true;
        }
        self.menu.level_offer = offer;
    }

    fn open_menu(&mut self, el: &ActiveEventLoop) {
        if let Some(m) = &self.menu_win {
            m.window.focus_window();
            return;
        }
        self.card_win = None;
        self.refresh_audio_lists();
        self.menu.close_list(); // a fresh panel opens on its rows
        self.refresh_sets();
        self.refresh_level_offer();
        let scale = menu_scale(self.screen.h);
        let size = PhysicalSize::new(menu::WIDTH as u32 * scale, menu::HEIGHT as u32 * scale);
        let attrs = Window::default_attributes()
            .with_title(T::PanelWindow.get(self.settings.native))
            .with_window_icon(Self::icon())
            .with_inner_size(size)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop);
        let window = match el.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("could not open the panel: {e}");
                return;
            }
        };
        match Screen::new(window.clone(), false) {
            Ok(screen) => {
                self.menu_win = Some(Surface { window, screen, canvas: Canvas::new(menu::WIDTH, menu::HEIGHT), scale })
            }
            Err(e) => eprintln!("could not draw the panel: {e:#}"),
        }
    }

    /// Opens the word card beside the orb, or closes it (#464). Never over a
    /// lesson: that one comes first.
    fn toggle_card(&mut self, el: &ActiveEventLoop) {
        if self.card_win.take().is_some() {
            return;
        }
        if !self.lesson.is_idle() {
            if let Some(scene) = &mut self.scene {
                scene.hud.toast(T::CardAfterLesson.get(self.settings.native), 4.0);
            }
            return;
        }
        self.menu_win = None;
        self.card.open(self.lesson.flashcards(), &self.settings, chrono::Local::now().date_naive());
        let title = T::CardWindow.get(self.settings.native);
        self.card_win = self.open_card(el, title, (flashcard::WIDTH, flashcard::HEIGHT), true);
        if let Some(w) = &self.card_win {
            w.surface.window.focus_window(); // opened by a key: the next one goes to it
        }
    }

    /// A card's window beside the orb, for `w` × `h` art pixels. `active` asks
    /// for the keyboard; without it, what the learner types goes on where it was.
    fn open_card(&self, el: &ActiveEventLoop, title: &str, (w, h): (i32, i32), active: bool) -> Option<CardWindow> {
        let (orb, screen) = self.orb_on_screen();
        let scale = menu_scale(screen.h).max(self.settings.scale_for(screen.h));
        let size = PhysicalSize::new(w as u32 * scale, h as u32 * scale);
        let (x, y) = platform::beside_orb(orb, (size.width, size.height), screen);
        // X11 has no `with_active`: there the window is marked before it shows.
        let x11 = cfg!(all(unix, not(target_os = "macos")));
        let attrs = Self::floating_attributes(title, PhysicalPosition::new(x, y), size)
            .with_window_icon(Self::icon())
            .with_active(active)
            .with_visible(active || !x11);
        let window = match el.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("could not open the card: {e}");
                return None;
            }
        };
        #[cfg(all(unix, not(target_os = "macos")))]
        if !active {
            shown_unfocused_on_x11(&window);
        }
        match Screen::new(window.clone(), true) {
            Ok(screen) => {
                let surface = Surface { window, screen, canvas: Canvas::new(w, h), scale };
                Some(CardWindow { surface, cursor: None, press: None })
            }
            Err(e) => {
                eprintln!("could not draw the card: {e:#}");
                None
            }
        }
    }

    /// Opens the card of what changed (#570), or the notice of a newer version
    /// (#571) when there is no such card, if nothing else is in its place; and
    /// takes it away for a lesson, the panel or the word card: it comes back
    /// after them, until it is closed.
    fn update_news(&mut self, el: &ActiveEventLoop) {
        if !self.lesson.is_idle() || self.menu_win.is_some() || self.card_win.is_some() {
            (self.news_win, self.news_had_keyboard) = (None, false);
            return;
        }
        if self.news_win.is_some() || self.scene.is_none() {
            return;
        }
        let here = self.news_had_keyboard || self.keyboard_in_app();
        if !platform::opens_unasked(self.opens_without_keyboard, here) {
            return;
        }
        self.news_had_keyboard = false;
        let n = self.settings.native;
        let (of, title, size) = if let Some(news) = &mut self.news {
            news.open(n);
            (CardOf::News, T::NewsWindow, news.size())
        } else if let Some(card) = &mut self.sets_card {
            card.open(n);
            (CardOf::Sets, T::NewLessonsWindow, card.size())
        } else if let Some(update) = &mut self.update {
            update.open(n);
            (CardOf::Update, T::UpdateWindow, update.size())
        } else {
            return;
        };
        self.news_win = self.open_card(el, title.get(n), size, false);
        self.news_of = of;
        if self.news_win.is_none() {
            (self.news, self.sets_card, self.update) = (None, None, None); // no window here: the next start tries again
        } else if of == CardOf::Sets {
            self.sets_noticed();
        } else if of == CardOf::Update {
            self.update_noticed();
        }
    }

    /// Closes the card to open it again with new content. When it had the
    /// keyboard, the learner was in it: it opens again at once, even on Wayland.
    fn reopen_news(&mut self) {
        let had = self.news_win.as_ref().is_some_and(|w| Some(w.surface.window.id()) == self.keyboard);
        (self.news_win, self.news_had_keyboard) = (None, had);
    }

    /// Whether the keyboard is in one of the app's open windows (#649).
    fn keyboard_in_app(&self) -> bool {
        let Some(id) = self.keyboard else { return false };
        let cards = [&self.card_win, &self.news_win].into_iter().flatten().map(|w| &w.surface);
        let beside = self.beside.iter().map(|b| &b.surface);
        let weather = self.weather.iter().map(|w| &w.surface);
        [self.main.as_ref(), self.menu_win.as_ref(), self.orb.as_ref()]
            .into_iter()
            .flatten()
            .chain(cards)
            .chain(beside)
            .chain(weather)
            .any(|s| s.window.id() == id)
    }

    /// Asks whether a newer version is out (#571), on its own thread: the
    /// answer comes as an event, and none comes when there is nothing to say.
    fn look_for_update(&mut self) {
        let today = chrono::Local::now().date_naive();
        let marks = &self.update_marks;
        let developing = update_check::DEVELOPMENT;
        let asks = asks_for_update(&self.settings, developing, self.update_asked, marks, today, self.update_failed);
        if !asks || self.update.is_some() {
            return;
        }
        self.update_asked = Some(today);
        let proxy = self.proxy.clone();
        let spawned = std::thread::Builder::new().name("update-check".into()).spawn(move || {
            let said = match update_check::look(Version::running()) {
                Ok(Some(update)) => {
                    let said = format!("{} is out", update.version);
                    let _ = proxy.send_event(UserEvent::Update(update));
                    said
                }
                Ok(None) => "nothing newer for this system".into(),
                Err(e) => format!("no answer ({e})"),
            };
            crate::speech::trace::line(format_args!("update check: {said}"));
        });
        if let Err(e) = spawned {
            eprintln!("could not look for a newer version: {e}");
        }
    }

    fn keep_day(&self, key: &str, day: NaiveDate) {
        // The lesson keeps the open history; this one is only for the mark.
        let kept = History::open(&self.paths.db_file()).and_then(|history| history.set_meta(key, &day.to_string()));
        if let Err(e) = kept {
            eprintln!("could not keep {key}: {e:#}");
        }
    }

    /// Closes the notice of a newer version for today: it may have been open
    /// since an earlier day. An update under way stops, and leaves nothing.
    fn close_update(&mut self) {
        if let Some(cancel) = self.update_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        if std::mem::take(&mut self.update_staged)
            && let Some(files) = &self.update_files
        {
            let _ = std::fs::remove_file(&files.new);
        }
        (self.update, self.news_win) = (None, None);
        self.update_noticed();
    }

    /// Whether this copy can update itself (#576).
    fn can_update(&self) -> bool {
        let archive = update_check::ARCHIVE.is_some();
        self_update::offered(self.update_files.is_some(), update_check::DEVELOPMENT, archive)
    }

    /// Downloads and checks the new version on its own thread (#576).
    fn start_update(&mut self) {
        let (Some(files), Some(notice)) = (self.update_files.clone(), &mut self.update) else { return };
        if !notice.start() {
            return; // already under way, or not offered
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.update_cancel = Some(cancel.clone());
        let proxy = self.proxy.clone();
        let tell = proxy.clone();
        let spawned = std::thread::Builder::new().name("self-update".into()).spawn(move || {
            let mut shown = None;
            let staged = self_update::stage(&files, &cancel, |done, total| {
                // One event per percent, or per MiB when the size is not known.
                let step = total.map_or(done >> 20, |total| done * 100 / total.max(1));
                if shown != Some(step) {
                    shown = Some(step);
                    let _ = tell.send_event(UserEvent::Updating(Updating::Downloaded(done, total)));
                }
            });
            crate::speech::trace::line(format_args!(
                "update: {}",
                staged.map_or_else(|f| format!("{f:?}"), |()| "staged".into())
            ));
            let _ = proxy.send_event(UserEvent::Updating(staged.map_or_else(Updating::Failed, |()| Updating::Staged)));
        });
        if spawned.is_err() {
            notice.failed(Failure::Download);
        }
        self.reopen_news(); // opens again with the progress alone, and what happens next
    }

    fn updating(&mut self, step: Updating) {
        let Some(notice) = &mut self.update else { return };
        match step {
            Updating::Downloaded(done, total) => notice.downloaded(done, total),
            Updating::Staged => {
                notice.staged();
                self.update_staged = true;
                self.update_cancel = None;
            }
            Updating::Failed(failure) => {
                notice.failed(failure);
                self.update_cancel = None;
                self.reopen_news(); // opens again with its text
            }
        }
        self.redraw_notice();
    }

    fn redraw_notice(&self) {
        if let Some(w) = &self.news_win {
            w.surface.window.request_redraw();
        }
    }

    /// Puts the new version in place and closes, for the helper to open it
    /// (#576): only once no lesson runs and neither the panel nor the word card is open.
    fn hand_over(&mut self, el: &ActiveEventLoop) {
        let free = self.lesson.is_idle() && self.menu_win.is_none() && self.card_win.is_none();
        if !self.update_staged || !free {
            return;
        }
        self.update_staged = false;
        let Some(files) = &self.update_files else { return };
        let mode = self_update::mode_arg(self.settings.mode);
        match self_update::hand_over(files, self.settings.ipc_port, &mode) {
            Ok(()) => {
                crate::speech::trace::line(format_args!("update: closing for the new version"));
                el.exit();
            }
            Err(failure) => {
                if let Some(notice) = &mut self.update {
                    notice.failed(failure);
                }
                self.reopen_news();
            }
        }
    }

    /// Removes the program an earlier update kept, once the new one has run
    /// longer than the helper could still need it (#576).
    fn remove_previous(&mut self) {
        let Some((at, tries)) = self.previous_at else { return };
        if Instant::now() < at {
            return;
        }
        let Some(files) = &self.update_files else { return };
        self.previous_at = match self_update::remove_previous(files) {
            Ok(()) => None,
            Err(_) if tries < 12 => Some((Instant::now() + Duration::from_secs(10), tries + 1)),
            Err(e) => {
                eprintln!("could not remove {}: {e}", files.previous.display());
                None
            }
        };
    }

    fn update_noticed(&mut self) {
        let today = chrono::Local::now().date_naive();
        if self.update_marks.noticed != Some(today) {
            self.update_marks.noticed = Some(today);
            self.keep_day(NOTICED_KEY, today);
        }
    }

    fn update_press(&mut self, button: update_notice::Button) {
        let Some(update) = &mut self.update else { return };
        match button {
            update_notice::Button::Update => self.start_update(),
            update_notice::Button::Copy => {
                let text = update.clipboard();
                let owner = self.clipboard.take().map_or_else(arboard::Clipboard::new, Ok);
                let copied = owner.and_then(|mut owner| owner.set_text(text).map(|()| owner));
                update.copied(copied.is_ok());
                match copied {
                    Ok(owner) => self.clipboard = Some(owner),
                    Err(e) => eprintln!("could not copy how to update: {e}"),
                }
                // Opens again with its new text: where to paste it, or where the command is.
                self.reopen_news();
            }
            update_notice::Button::NotNow => {
                let today = chrono::Local::now().date_naive();
                self.update_marks.declined = Some(today);
                self.keep_day(DECLINED_KEY, today);
                self.close_update();
                if let Some(scene) = &mut self.scene {
                    scene.hud.toast(T::LevelUpLater.fill(self.settings.native, &[&NOT_NOW_DAYS]), 4.0);
                }
            }
            update_notice::Button::Close => self.close_update(),
        }
    }

    fn update_event(&mut self, event: WindowEvent) {
        let (Some(w), Some(update)) = (&mut self.news_win, &self.update) else { return };
        if let Some(button) = w.mouse(&event).and_then(|at| update.button_at(at)) {
            self.update_press(button);
            return;
        }
        match event {
            WindowEvent::CloseRequested => self.close_update(),
            WindowEvent::RedrawRequested => {
                let cursor = w.art_cursor();
                update.draw(&mut w.surface.canvas, cursor);
                w.surface.screen.present(&w.surface.canvas, w.surface.scale);
            }
            // Only once a click gave it the keyboard.
            WindowEvent::KeyboardInput {
                event: KeyEvent { logical_key: Key::Named(NamedKey::Escape), state: ElementState::Pressed, .. },
                is_synthetic: false,
                ..
            } => self.close_update(),
            _ => {}
        }
    }

    /// The learner closed the card: it does not come back for these versions.
    fn close_news(&mut self) {
        self.news_win = None;
        let Some(news) = self.news.take() else { return };
        // The lesson keeps the open history; this one is only for the mark.
        match History::open(&self.paths.db_file()) {
            Ok(history) => record_seen(&history, news.running()),
            Err(e) => eprintln!("could not keep the last version seen: {e:#}"),
        }
    }

    fn news_event(&mut self, event: WindowEvent) {
        let (Some(w), Some(news)) = (&mut self.news_win, &self.news) else { return };
        if w.mouse(&event).is_some_and(|at| news.closes_at(at)) {
            self.close_news();
            return;
        }
        match event {
            WindowEvent::CloseRequested => self.close_news(),
            WindowEvent::RedrawRequested => {
                let cursor = w.art_cursor();
                news.draw(&mut w.surface.canvas, cursor);
                w.surface.screen.present(&w.surface.canvas, w.surface.scale);
            }
            // Only once a click gave it the keyboard.
            WindowEvent::KeyboardInput {
                event: KeyEvent { logical_key: Key::Named(NamedKey::Escape), state: ElementState::Pressed, .. },
                is_synthetic: false,
                ..
            } => self.close_news(),
            _ => {}
        }
    }

    /// The card of new lessons was shown: it is not news again at this size.
    fn sets_noticed(&mut self) {
        if !matches!(self.sets_card.as_ref().map(LessonsCard::offer), Some(Offer::New(_))) {
            return;
        }
        let mark = lessons_card::seen_mark(&lessons_card::summaries(self.lesson.deck()));
        match History::open(&self.paths.db_file()) {
            Ok(history) => {
                if let Err(e) = history.set_meta(lessons_card::SEEN_KEY, &mark) {
                    eprintln!("could not keep the lesson sets seen: {e:#}");
                }
            }
            Err(e) => eprintln!("could not keep the lesson sets seen: {e:#}"),
        }
    }

    fn sets_event(&mut self, event: WindowEvent) {
        let (Some(w), Some(card)) = (&mut self.news_win, &mut self.sets_card) else { return };
        if let Some(click) = w.mouse(&event).and_then(|at| card.click_at(at)) {
            self.sets_click(click);
            return;
        }
        if let WindowEvent::KeyboardInput {
            event: KeyEvent { logical_key: Key::Named(key), state: ElementState::Pressed, .. },
            is_synthetic: false,
            ..
        } = &event
        {
            match key {
                NamedKey::Enter => {
                    let click = card.enter();
                    self.sets_click(click);
                    return;
                }
                NamedKey::ArrowLeft | NamedKey::ArrowRight | NamedKey::Tab => {
                    card.step(*key != NamedKey::ArrowLeft);
                    w.surface.window.request_redraw();
                    return;
                }
                _ => {}
            }
        }
        match event {
            WindowEvent::CloseRequested => self.sets_click(SetsClick::Close),
            WindowEvent::RedrawRequested => {
                let cursor = w.art_cursor();
                card.draw(&mut w.surface.canvas, cursor);
                w.surface.screen.present(&w.surface.canvas, w.surface.scale);
            }
            WindowEvent::KeyboardInput {
                event: KeyEvent { logical_key: Key::Named(NamedKey::Escape), state: ElementState::Pressed, .. },
                is_synthetic: false,
                ..
            } => self.sets_click(SetsClick::Close),
            _ => {}
        }
    }

    /// "Practice now" ticks the new sets alone and starts a lesson from them;
    /// "My topics" gives the learner's topics back (#622).
    fn sets_click(&mut self, click: SetsClick) {
        self.news_win = None;
        let n = self.settings.native;
        let Some(card) = self.sets_card.take() else { return };
        match (click, card.offer()) {
            (SetsClick::Practice, Offer::New(sets)) => {
                let topics = lessons_card::topics_of(sets);
                if self.lesson.deck().selection(&topics, &self.settings.max_level).is_empty() {
                    if let Some(scene) = &mut self.scene {
                        scene.hud.toast(T::SetNothingAtLevel.fill(n, &[&self.settings.max_level]), 5.0);
                    }
                    return;
                }
                let title = sets.first().map(|s| s.title.clone()).unwrap_or_default();
                self.settings.practice_set(&title, topics);
                self.sets_card = Some(LessonsCard::new(Offer::Back { title }));
                self.apply(Item::Topic);
                self.input(Input::Primary);
            }
            (SetsClick::Back, Offer::Back { .. }) => {
                self.settings.back_to_my_topics();
                self.apply(Item::Topic);
                if let Some(scene) = &mut self.scene {
                    scene.hud.toast(T::BackToMyTopicsToast.get(n), 3.0);
                }
            }
            _ => {} // closed: back next start while practicing alone, never again for these new lessons
        }
    }

    /// Where the orb is and the monitor it is on, in screen pixels: its own
    /// window, or its corner of the main one in window mode. Where the desktop
    /// does not say (Wayland), the corner of the screen.
    fn orb_on_screen(&self) -> (Rect, Rect) {
        let side = |scale: u32| ORB_ART as u32 * scale;
        let found = match (&self.orb, &self.main) {
            (Some(o), _) => o.window.outer_position().ok().map(|p| (&o.window, (p.x, p.y), side(o.scale))),
            (None, Some(m)) => m.window.inner_position().ok().map(|p| (&m.window, (p.x, p.y), side(m.scale))),
            (None, None) => None,
        };
        let Some((window, (x, y), side)) = found else {
            return (Rect { x: self.screen.x, y: self.screen.y, w: 0, h: 0 }, self.screen);
        };
        let screen = window.current_monitor().map_or(self.screen, |m| {
            let (pos, size) = (m.position(), m.size());
            Rect { x: pos.x, y: pos.y, w: size.width, h: size.height }
        });
        (Rect { x, y, w: side, h: side }, screen)
    }

    /// A button of the card, pressed or by its key.
    fn card_press(&mut self, button: Button) {
        match self.card.press(button, chrono::Local::now().date_naive()) {
            flashcard::Action::None => {}
            flashcard::Action::Answered { word, knew } => self.lesson.record_flashcard(&word, knew),
            // One at a time: an impatient second click does not queue the word again.
            flashcard::Action::Hear(_) if self.speech.busy() => {}
            flashcard::Action::Hear(text) => {
                self.test_id += 1;
                self.card_job = Some(self.test_id);
                let speed = target_speed(&self.settings.max_level);
                let parts = vec![Utterance { text, lang: self.settings.learning.clone(), speed }];
                self.speech.send(Job::Speak { id: self.test_id, parts });
            }
            flashcard::Action::Close => self.card_win = None,
        }
    }

    fn card_event(&mut self, event: WindowEvent) {
        let Some(w) = &mut self.card_win else { return };
        if let Some((x, y)) = w.mouse(&event) {
            if let Some(button) = self.card.button_at(x, y) {
                self.card_press(button);
            }
            return;
        }
        match event {
            WindowEvent::CloseRequested => self.card_win = None,
            WindowEvent::RedrawRequested => {
                let cursor = w.art_cursor();
                self.card.draw(&mut w.surface.canvas, cursor);
                w.surface.screen.present(&w.surface.canvas, w.surface.scale);
            }
            WindowEvent::KeyboardInput {
                event: KeyEvent { logical_key, state: ElementState::Pressed, repeat: false, .. },
                is_synthetic: false,
                ..
            } => {
                if let Some(button) = card_key(&logical_key) {
                    self.card_press(button);
                }
            }
            _ => {}
        }
    }

    /// A sound the scene asked for (#163): at the lesson voice's level, on its
    /// own stream so it overlaps the replay instead of waiting behind it.
    fn play_sound(&self, sound: Sound) {
        #[cfg(feature = "audio")]
        {
            use crate::speech::{audio, effects};
            let samples = effects::at_level(sound, self.speech.level.get());
            audio::play_detached(samples, effects::RATE, self.settings.speaker.clone(), sound.name());
        }
        #[cfg(not(feature = "audio"))]
        let _ = sound;
    }

    fn frame(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(0.1);
        self.last = now;
        let sounds = match &mut self.scene {
            Some(scene) => {
                scene.set_away(self.away.seconds());
                scene.step(dt);
                scene.take_sounds()
            }
            None => Vec::new(),
        };
        if self.settings.sound_effects {
            for sound in sounds {
                self.play_sound(sound);
            }
        }
        self.input(Input::Tick { dt, now: chrono::Local::now() });
        self.card.tick(dt);
        // The lesson and the app's own voice are not what the learner listens to.
        if let Some(ambient) = &self.ambient {
            ambient.hold(self.speech.busy() || !self.lesson.is_idle());
        }
        // The overlay stacks above the panel on X11: leave its spot clear.
        let panel = self.panel_rect();
        if let (Some(scene), Some(main)) = (&mut self.scene, &self.main) {
            scene.keep_clear = panel.map(|win| platform::to_scene(win, self.overlay_origin, main.scale));
        }
        let (Some(scene), Some(main)) = (&self.scene, &mut self.main) else { return };
        match &mut self.strip {
            None => scene.draw(&mut main.canvas),
            Some((strip, p)) => {
                // One scene, each monitor its slice, its floor at its bottom (#423).
                scene.draw(strip);
                let (sy, dy, rows) = p.rows(strip.h);
                main.canvas.copy_from(strip, p.x0, sy, dy, rows);
                for b in &mut self.beside {
                    let (sy, dy, rows) = b.slice.rows(strip.h);
                    b.surface.canvas.clear(crate::render::canvas::CLEAR);
                    b.surface.canvas.copy_from(strip, b.slice.x0, sy, dy, rows);
                    b.surface.screen.present(&b.surface.canvas, b.surface.scale);
                }
            }
        }
        main.screen.present(&main.canvas, main.scale);
    }

    fn draw_menu(&mut self) {
        let time = self.scene.as_ref().map(|s| s.time).unwrap_or(0.0);
        // Progress reads the history: refresh on open and every few seconds, not every frame.
        if self.menu_win.is_some()
            && self.menu.tab == menu::Tab::Progress
            && (self.menu.progress.is_none() || self.progress_at.elapsed() > Duration::from_secs(3))
        {
            self.menu.progress = Some(self.lesson.progress());
            self.progress_at = Instant::now();
        }
        self.menu.status = T::Today
            .fill(self.settings.native, &[&self.lesson.done_today(), &self.settings.daily_goal, &self.lesson.combo()]);
        if let Some(m) = &mut self.menu_win {
            self.menu.draw(&mut m.canvas, &self.settings, time);
            m.screen.present(&m.canvas, m.scale);
        }
    }

    fn main_key(&mut self, key: Key) {
        match key {
            Key::Named(NamedKey::Space | NamedKey::Enter) => self.input(Input::Primary),
            Key::Named(NamedKey::Escape) => self.input(Input::Dismiss),
            Key::Named(NamedKey::Tab) => self.want_menu = true,
            Key::Character(c) => match c.to_lowercase().as_str() {
                "s" => self.input(Input::Summary),
                "a" => self.input(Input::Assist),
                "m" => self.want_menu = true,
                "p" => self.toggle_pause(),
                "f" => self.want_card = true,
                "h" => {
                    if let Some(scene) = &mut self.scene {
                        scene.hud.help = match scene.hud.help {
                            Some(_) => None,
                            None => Some(Lines::Help.get(self.settings.native).iter().map(|s| s.to_string()).collect()),
                        };
                    }
                }
                "l" => {
                    let mut s = self.settings.clone();
                    self.menu.sel = menu::GAME.iter().position(|i| *i == Item::Language).unwrap_or(0);
                    if let Action::Changed(item) = self.menu.key(menu::Key::Right, &mut s) {
                        self.settings = s;
                        self.apply(item);
                    }
                }
                d @ ("1" | "2" | "3" | "4") => {
                    self.settings.commitment = match d {
                        "1" => Commitment::Chill,
                        "2" => Commitment::Steady,
                        "3" => Commitment::Committed,
                        _ => Commitment::Relentless,
                    };
                    self.apply(Item::Commitment);
                }
                _ => {}
            },
            _ => {}
        }
    }
}

/// `editing`: the panel's address field is open, so typed text goes to it.
fn menu_key(key: &Key, editing: bool, ctrl: bool) -> Option<menu::Key> {
    if editing {
        match key {
            Key::Named(NamedKey::Backspace) => return Some(menu::Key::Backspace),
            Key::Named(NamedKey::Space) => return Some(menu::Key::Char(' ')),
            Key::Character(text) if !ctrl => return text.chars().next().map(menu::Key::Char),
            _ => {}
        }
    }
    Some(match key {
        Key::Named(NamedKey::ArrowUp) => menu::Key::Up,
        Key::Named(NamedKey::ArrowDown) => menu::Key::Down,
        Key::Named(NamedKey::ArrowLeft) => menu::Key::Left,
        Key::Named(NamedKey::ArrowRight) => menu::Key::Right,
        Key::Named(NamedKey::Enter | NamedKey::Space) => menu::Key::Enter,
        Key::Named(NamedKey::Escape) => menu::Key::Esc,
        Key::Named(NamedKey::Tab) => menu::Key::Tab,
        _ => return None,
    })
}

/// The word card's keys; `F` closes it where `F` opened it (window mode).
fn card_key(key: &Key) -> Option<Button> {
    Some(match key {
        Key::Named(NamedKey::Space | NamedKey::Enter) => Button::Flip,
        Key::Named(NamedKey::Escape) => Button::Close,
        Key::Character(c) => match c.to_lowercase().as_str() {
            "1" => Button::Missed,
            "2" => Button::Knew,
            "o" => Button::Hear,
            "f" => Button::Close,
            _ => return None,
        },
        _ => return None,
    })
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.main.is_some() {
            return;
        }
        let layout = platform::overlay_layout(&monitors(el));
        self.screen = layout.primary;
        self.layout = layout.clone();
        let attrs =
            if self.resolved.overlay { Self::overlay_attributes(layout.primary) } else { self.window_attributes() };
        let window = match el.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("could not create window: {e}");
                el.exit();
                return;
            }
        };
        if self.resolved.overlay && window.set_cursor_hittest(false).is_err() {
            eprintln!("This desktop cannot make the overlay click-through.");
        }
        let screen = match Screen::new(window.clone(), self.resolved.overlay) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("could not draw the window: {e:#}");
                el.exit();
                return;
            }
        };
        let transparent = screen.transparent();
        if self.resolved.overlay && !transparent {
            eprintln!("This compositor has no transparent windows; drawing the full winter scene instead.");
        }
        let size = window.inner_size();
        self.opens_without_keyboard = !on_wayland(&window);
        self.main = Some(Surface { window, screen, canvas: Canvas::new(1, 1), scale: 1 });
        self.fit(size.width, size.height);
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(1);
        self.seed = seed;
        let (w, h) = self.main.as_ref().map(|m| (m.canvas.w, m.canvas.h)).unwrap_or((320, 180));
        let mut scene = Scene::new(w, h, seed, self.commitment.pace(), transparent);
        scene.set_native(self.settings.native);
        self.lesson.attach(&mut scene);
        if self.resolved.overlay {
            self.overlay_origin =
                self.main.as_ref().and_then(|m| m.window.outer_position().ok()).map(|p| (p.x, p.y)).unwrap_or((0, 0));
        } else {
            scene.show_orb = true;
            scene.hole = (10.0, 10.0);
        }
        let hint = if self.resolved.overlay { self.settings.hotkey_menu.clone() } else { "H".into() };
        let n = self.settings.native;
        scene.hud.toast(T::Welcome.fill(n, &[&self.commitment.label(n), &hint]), 5.0);
        // A hotkey another program holds does nothing: say so instead of the welcome.
        if let Some(taken) = self.menu.keys_taken.first() {
            scene.hud.toast(T::KeyTakenToast.fill(n, &[taken]), 8.0);
        }
        // A new learner is asked their first name, once (#340).
        if self.menu.ask_for_name(&self.settings) {
            self.want_menu = true;
        }
        self.scene = Some(scene);
        self.fit_topic();
        if self.resolved.overlay {
            self.open_beside(el);
            let size = self.main.as_ref().map(|m| m.window.inner_size());
            if let Some(size) = size {
                self.fit(size.width, size.height);
            }
            self.open_orb(el);
            self.open_weather(el, &layout.weather, seed);
        }
        self.last = Instant::now();
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if let WindowEvent::ModifiersChanged(m) = &event {
            self.modifiers = *m;
        }
        match event {
            WindowEvent::Focused(true) => self.keyboard = Some(id),
            WindowEvent::Focused(false) if self.keyboard == Some(id) => self.keyboard = None,
            _ => {}
        }
        // Shown again or refocused: what the window system kept may be stale.
        if matches!(
            event,
            WindowEvent::Focused(_) | WindowEvent::Occluded(false) | WindowEvent::ScaleFactorChanged { .. }
        ) {
            let card = self.card_win.as_mut().map(|w| &mut w.surface);
            let news = self.news_win.as_mut().map(|w| &mut w.surface);
            let (main, menu, orb) = (self.main.as_mut(), self.menu_win.as_mut(), self.orb.as_mut());
            for s in [main, menu, orb, card, news].into_iter().flatten() {
                if s.window.id() == id {
                    s.screen.invalidate();
                }
            }
            for wx in &mut self.weather {
                if wx.surface.window.id() == id {
                    wx.surface.screen.invalidate();
                }
            }
        }
        if let Some(b) = self.beside.iter_mut().find(|b| b.surface.window.id() == id) {
            match event {
                WindowEvent::RedrawRequested => b.surface.screen.present(&b.surface.canvas, b.surface.scale),
                WindowEvent::Resized(size) => b.surface.screen.resize(size.width, size.height),
                WindowEvent::Focused(_) | WindowEvent::Occluded(false) | WindowEvent::ScaleFactorChanged { .. } => {
                    b.surface.screen.invalidate()
                }
                // Mouse events reach it only while the magic hand is on (#605).
                WindowEvent::CursorMoved { position, .. } => {
                    let scene_h = self.strip.as_ref().map_or(b.slice.h, |(strip, _)| strip.h);
                    let at = b.slice.cursor_to_scene((position.x, position.y), b.surface.scale, scene_h);
                    self.scene_cursor_moved(at);
                }
                WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } => self.scene_press(button),
                WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                    if let Some(scene) = &mut self.scene {
                        scene.release();
                    }
                }
                WindowEvent::ModifiersChanged(m) => {
                    let st = m.state();
                    self.mods_held = st.control_key() && st.alt_key();
                }
                _ => {}
            }
            return;
        }
        if let Some(i) = self.weather.iter().position(|wx| wx.surface.window.id() == id) {
            match event {
                WindowEvent::RedrawRequested => self.draw_weather(i),
                WindowEvent::Resized(size) => {
                    let wx = &mut self.weather[i];
                    let s = wx.surface.scale;
                    let (w, h) = (size.width.div_ceil(s) as i32, size.height.div_ceil(s) as i32);
                    wx.surface.screen.resize(size.width, size.height);
                    wx.surface.canvas = Canvas::new(w, h);
                    wx.scene.resize(w, h);
                }
                _ => {}
            }
            return;
        }
        let is_orb = self.orb.as_ref().is_some_and(|o| o.window.id() == id);
        if is_orb {
            match event {
                WindowEvent::RedrawRequested => self.draw_orb(),
                WindowEvent::CursorEntered { .. } => self.orb_hover = true,
                WindowEvent::CursorLeft { .. } => self.orb_hover = false,
                WindowEvent::CursorMoved { position, .. } => {
                    self.orb_cursor = (position.x, position.y);
                    if let Some((px, py)) = self.orb_press {
                        // Moving while pressed = drag the orb around.
                        if (position.x - px).abs() + (position.y - py).abs() > 4.0 {
                            self.orb_press = None;
                            if let Some(o) = &self.orb {
                                let _ = o.window.drag_window();
                            }
                        }
                    }
                }
                WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => match state {
                    ElementState::Pressed if self.ctrl() => self.want_menu = true,
                    ElementState::Pressed => self.orb_press = Some(self.orb_cursor),
                    ElementState::Released => {
                        if self.orb_press.take().is_some() {
                            self.orb_click();
                        }
                    }
                },
                WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. } => {
                    self.toggle_pause()
                }
                WindowEvent::Moved(pos) => {
                    self.sync_hole(pos.x, pos.y);
                    self.settings.orb_x = pos.x;
                    self.settings.orb_y = pos.y;
                    self.save_orb_at = Some(Instant::now() + Duration::from_secs(1));
                }
                _ => {}
            }
            return;
        }
        if self.card_win.as_ref().is_some_and(|w| w.surface.window.id() == id) {
            self.card_event(event);
            return;
        }
        if self.news_win.as_ref().is_some_and(|w| w.surface.window.id() == id) {
            match self.news_of {
                CardOf::News => self.news_event(event),
                CardOf::Sets => self.sets_event(event),
                CardOf::Update => self.update_event(event),
            }
            return;
        }
        let is_menu = self.menu_win.as_ref().is_some_and(|m| m.window.id() == id);
        if is_menu {
            match event {
                WindowEvent::CloseRequested => self.menu_win = None,
                WindowEvent::RedrawRequested => self.draw_menu(),
                WindowEvent::CursorMoved { position, .. } => self.cursor = (position.x, position.y),
                WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                    let scale = self.menu_win.as_ref().map_or(MENU_SCALE, |m| m.scale) as f64;
                    let (x, y) = ((self.cursor.0 / scale) as i32, (self.cursor.1 / scale) as i32);
                    let action = self.menu.click(x, y, &mut self.settings);
                    self.menu_action(action, el);
                }
                WindowEvent::KeyboardInput {
                    event: KeyEvent { logical_key, state: ElementState::Pressed, .. },
                    ..
                } => {
                    let (editing, ctrl) = (self.menu.editing().is_some(), self.modifiers.state().control_key());
                    if editing && ctrl && matches!(&logical_key, Key::Character(c) if c.eq_ignore_ascii_case("v")) {
                        self.paste_into_panel();
                    } else if let Some(k) = menu_key(&logical_key, editing, ctrl) {
                        let action = self.menu.key(k, &mut self.settings);
                        self.menu_action(action, el);
                    }
                }
                _ => {}
            }
            return;
        }
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(size) => {
                if let Some(main) = &mut self.main {
                    main.screen.resize(size.width, size.height);
                }
                self.fit(size.width, size.height);
            }
            WindowEvent::RedrawRequested => self.frame(),
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x, position.y);
                let at = self.to_scene_xy(self.cursor);
                self.scene_cursor_moved(at);
            }
            WindowEvent::ModifiersChanged(m) => {
                let st = m.state();
                self.mods_held = st.control_key() && st.alt_key();
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                if let Some(scene) = &mut self.scene {
                    scene.release();
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } => self.scene_press(button),
            WindowEvent::KeyboardInput {
                event: KeyEvent { logical_key, state: ElementState::Pressed, repeat: false, .. },
                // Still held from the window that closed over this one: not pressed here.
                is_synthetic: false,
                ..
            } => self.main_key(logical_key),
            _ => {}
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Ipc(cmd) => self.command(cmd, el),
            UserEvent::Speech(ev) if ev.id() >= TEST_IDS => self.test_event(ev),
            UserEvent::Speech(ev) => self.input(Input::Speech(ev)),
            UserEvent::AudioLists(id, lists) if id == self.lists_gen => {
                let AudioLists { mics, speakers, voices_native, voices_learning } = *lists;
                (self.menu.mics, self.menu.speakers) = (mics, speakers);
                (self.menu.voices_native, self.menu.voices_learning) = (voices_native, voices_learning);
                if let Some(m) = &mut self.menu_win {
                    m.screen.invalidate();
                    m.window.request_redraw();
                }
            }
            UserEvent::AudioLists(..) => {}
            #[cfg(feature = "audio")]
            UserEvent::OutputLevels(now) => self.menu.hear_outputs(now),
            UserEvent::Ambient(run, ev) if run == self.ambient_run && self.ambient.is_some() => self.ambient_event(ev),
            UserEvent::Ambient(..) => {}
            UserEvent::Update(update) => {
                let mut notice = UpdateNotice::new(update, Version::running(), self.update_route, self.can_update());
                if std::mem::take(&mut self.update_failed) {
                    notice.failed(Failure::Start);
                }
                self.update = Some(notice);
            }
            UserEvent::Updating(step) => self.updating(step),
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let pressed = self.hotkeys.as_ref().map(Hotkeys::poll).unwrap_or_default();
        for cmd in pressed {
            self.command(cmd, el);
        }
        if std::mem::take(&mut self.want_menu) {
            self.open_menu(el);
        }
        if std::mem::take(&mut self.want_card) {
            self.toggle_card(el);
        }
        // A lesson comes first: the card goes, and keeps its word for later.
        if !self.lesson.is_idle() {
            self.card_win = None;
        }
        self.hand_over(el);
        self.update_news(el);
        self.look_for_update();
        self.remove_previous();
        if self.resolved.overlay
            && let Some(held) = crate::control::modkeys::ctrl_alt_held()
        {
            self.mods_held = held;
        }
        self.update_cheats();
        self.update_hand();
        #[cfg(feature = "audio")]
        self.watch_outputs();
        if self.save_orb_at.is_some_and(|t| Instant::now() >= t) {
            self.save_orb_at = None;
            if let Err(e) = self.settings.save(&self.paths.config_file()) {
                eprintln!("could not save the orb position: {e:#}");
            }
        }
        let now = Instant::now();
        if self.resolved.overlay && now >= self.next_monitor_check {
            self.next_monitor_check = now + MONITOR_CHECK;
            if let Some(new) = platform::replan(&self.layout, &monitors(el)) {
                self.relayout(el, new);
            }
        }
        if now >= self.next_frame {
            self.next_frame = now + Duration::from_secs_f32(1.0 / FPS);
            if let Some(m) = &self.main {
                m.window.request_redraw();
            }
            if let Some(m) = &self.menu_win {
                m.window.request_redraw();
            }
            for w in [&self.card_win, &self.news_win].into_iter().flatten() {
                w.surface.window.request_redraw();
            }
            if let Some(o) = &self.orb {
                o.window.request_redraw();
            }
            self.frames += 1;
            if self.frames % WEATHER_EVERY == 0 {
                for wx in &self.weather {
                    wx.surface.window.request_redraw();
                }
            }
        }
        el.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::history::Attempt;

    fn v(s: &str) -> Version {
        s.parse().unwrap()
    }

    fn notes() -> ReleaseNotes {
        ReleaseNotes::parse(
            "[\"0.2.1\"]\nfix = [{ pt-BR = \"c1\", en = \"f1\" }]\n\
             [\"0.2.2\"]\nfix = [{ pt-BR = \"c2\", en = \"f2\" }]\n\
             [\"0.2.3\"]\nquiet = true",
        )
        .unwrap()
    }

    fn practice(h: &History) {
        let (language, say) = ("en".to_string(), "Hello.".to_string());
        let (meaning, heard, at) = ("Olá.".to_string(), say.clone(), chrono::Local::now());
        h.record(&Attempt { at, language, say, meaning, heard, score: 1.0, success: true }).unwrap();
    }

    /// One start of the app on `version`, with the history file of `dir`;
    /// `close`: the learner closes the card if it is there. Says if it was.
    fn start(dir: &std::path::Path, version: &str, close: bool) -> bool {
        let history = History::open(&dir.join("h.sqlite3")).unwrap();
        let card = whats_new(&history, &notes(), v(version));
        if let Some(card) = card.as_ref().filter(|_| close) {
            record_seen(&history, card.running());
        }
        card.is_some()
    }

    #[test]
    fn the_card_comes_back_until_it_is_closed_and_then_never_again() {
        let dir = tempfile::tempdir().unwrap();
        practice(&History::open(&dir.path().join("h.sqlite3")).unwrap());
        assert!(start(dir.path(), "0.2.1", false));
        assert!(start(dir.path(), "0.2.1", true), "not closed: still there on the next start");
        assert!(!start(dir.path(), "0.2.1", false));
        assert!(start(dir.path(), "0.2.2", true), "a newer version has its own");
        assert!(!start(dir.path(), "0.2.1", false), "back to the older one");
        assert!(!start(dir.path(), "0.2.2", false), "which did not forget the newest seen");
    }

    #[test]
    fn a_first_installation_gets_no_card_now_and_the_next_versions_later() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!start(dir.path(), "0.2.1", false));
        practice(&History::open(&dir.path().join("h.sqlite3")).unwrap());
        assert!(!start(dir.path(), "0.2.1", false), "practice after the first start changes nothing");
        assert!(start(dir.path(), "0.2.3", false), "the notes of 0.2.2, skipped, on a version with none");
    }

    fn day(n: i64) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 14).unwrap() + chrono::Duration::days(n)
    }

    #[test]
    fn the_days_of_the_update_notice_survive_a_restart_and_decide_when_to_ask() {
        let dir = tempfile::tempdir().unwrap();
        let history = || History::open(&dir.path().join("h.sqlite3")).unwrap();
        // Whether a start of the app on that day asks.
        let asks = |n| asks_for_update(&Settings::default(), false, None, &update_marks(&history()), day(n), false);
        assert!(asks(0), "nothing kept yet");
        history().set_meta(NOTICED_KEY, &day(0).to_string()).unwrap();
        assert!(!asks(0) && asks(1), "noticed today: no second request either");
        history().set_meta(DECLINED_KEY, &day(1).to_string()).unwrap();
        assert!((1..8).all(|n| !asks(n)) && asks(8), "not now, on day 1");
        history().set_meta(NOTICED_KEY, "banana").unwrap();
        history().set_meta(DECLINED_KEY, "").unwrap();
        assert_eq!(update_marks(&history()), UpdateMarks::default(), "what is not a day counts as none");
    }

    #[test]
    fn an_app_left_open_asks_once_a_day() {
        let (s, marks) = (Settings::default(), UpdateMarks::default());
        assert!(!asks_for_update(&s, false, Some(day(0)), &marks, day(0), false));
        assert!(asks_for_update(&s, false, Some(day(0)), &marks, day(1), false));
    }

    #[test]
    fn the_version_an_update_put_back_asks_at_once_and_only_once() {
        let s = Settings::default();
        let away = UpdateMarks { noticed: Some(day(0)), declined: Some(day(0)) };
        assert!(asks_for_update(&s, false, None, &away, day(0), true), "noticed and declined today");
        assert!(!asks_for_update(&s, false, Some(day(0)), &away, day(0), true));
        assert!(!asks_for_update(&s, true, None, &away, day(0), true));
    }

    #[test]
    fn with_the_check_off_or_on_a_development_build_nothing_is_asked() {
        let (on, marks) = (Settings::default(), UpdateMarks::default());
        let off = Settings { update_check: false, ..Settings::default() };
        assert!(asks_for_update(&on, false, None, &marks, day(0), false));
        assert!(!asks_for_update(&off, false, None, &marks, day(0), false));
        assert!(!asks_for_update(&on, true, None, &marks, day(0), false));
    }

    #[test]
    fn a_mark_that_is_not_a_version_counts_as_none() {
        let dir = tempfile::tempdir().unwrap();
        let history = History::open(&dir.path().join("h.sqlite3")).unwrap();
        history.set_meta(LAST_SEEN_KEY, "banana").unwrap();
        practice(&history);
        assert!(start(dir.path(), "0.2.2", false));
    }
}
