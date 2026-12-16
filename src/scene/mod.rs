//! The whole winter world as a pure, seeded simulation: `step(dt)` advances it,
//! `draw(canvas)` renders it. No window, audio or clock inside, so it runs the
//! same in the app, in `snowlearner snapshot` and in tests.

pub mod arrow;
pub mod backdrop;
pub mod blanket;
pub mod comet;
pub mod duel;
pub mod fire;
pub mod form;
pub mod friends;
pub mod glass;
pub mod hand;
pub mod hud;
pub mod ice;
pub mod mage;
pub mod meteor;
pub mod mobs;
pub mod owl;
pub mod phoenix;
pub mod pillar;
pub mod pyro;
pub mod rng;
pub mod slide;
pub mod snow;
pub mod sound;
pub mod vortex;
pub mod warrior;
pub mod wave;

use std::cell::RefCell;

use crate::config::level::Pace;
use crate::lang::{Lines, Native, T};
use crate::render::canvas::{CLEAR, Canvas, hex};
use arrow::{Aim, Arrow};
use backdrop::{Backdrop, GROUND_BAND};
use blanket::Blanket;
use comet::Comet;
use duel::{Duel, Throw};
use fire::{Fire, Flash};
use form::Form;
use friends::Friend;
use glass::Glass;
use hud::Hud;
use ice::{Cube, Icicle, Kind, Particle};
use mage::Mage;
use mobs::Mob;
use pyro::{Pyro, Spell};
use rng::Rng;
use snow::Snow;
use sound::Sound;
use warrior::Warrior;

/// Radius of the in-scene orb (window mode), art pixels.
pub const ORB_R: f32 = 6.0;
/// How far the orb's sparks and glow reach from its center, in the orb's own pixels: half its
/// window's art (`ORB_ART` in app/mod.rs). The HUD keeps clear of that square (#636).
const ORB_REACH: f32 = 11.0;

const ICE_COLORS: [u32; 4] = [0xffffff, 0xc8f4ff, 0x8ad8f5, 0x4ea2d8];
const GRAVITY: f32 = 130.0;

/// Seconds the sun shines after a combo.
pub const SUN_SECONDS: f32 = 8.0;
/// Extra share of snow the sun melts on arrival (never everything).
pub const SUN_MELT: f32 = 0.35;
/// Every flake in the air when the sun comes out melts within this (s, #171).
pub const SUN_FLAKE_S: f32 = 1.5;
/// Share of the snow left that the sun melts per second while it shines.
pub const SUN_RATE: f32 = 0.04;

/// Everything one sun melts, as a share of the pile it found (no snowfall):
/// the comet must never beat it (#114).
pub fn sun_melt_share() -> f32 {
    1.0 - (1.0 - SUN_MELT) * (-SUN_RATE * SUN_SECONDS).exp()
}

/// The fire mage's fireball, carrying how much it will melt on impact.
struct Fireball {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    age: f32,
    flight: f32,
    power: f32,
    spell: Spell,
    /// Bursts into fire people where it lands instead of hitting (#276).
    summon: bool,
    /// The shape it takes on the way (#388), from the fire mage's hands to
    /// the frost mage: every form but the rain lands there, the same hit, at
    /// `flight`.
    form: Form,
    from: (f32, f32),
    to: (f32, f32),
    /// The rocks of a meteor rain (#559), which strike one by one from
    /// `flight` on instead of landing the one hit.
    rain: Option<meteor::Rain>,
    /// The path a flame wave melts as it runs (#561): the hit melts the rest.
    trench: Option<wave::Trench>,
}

/// What the frost mage's summon ritual is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skill {
    Friend,
    IcicleRain,
    /// One ice owl, only once the pile is deep (`owl::PILE_LEVEL`).
    Owl,
}

/// What a click in window mode touched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Poke {
    /// The magic orb (window mode): click = practice, Ctrl+click = panel.
    Orb,
    Mage,
    Warrior,
    Fire,
    Friend,
    Snow,
    Nothing,
}

struct Flake {
    x: f32,
    y: f32,
    speed: f32,
    phase: f32,
    /// In the air; the rest of the pool waits for a heavier snowfall.
    falling: bool,
}

impl Flake {
    fn new(rng: &mut Rng, w: i32, h: i32, falling: bool) -> Self {
        Flake {
            x: rng.range(0.0, w as f32),
            y: rng.range(0.0, h as f32 - 1.0),
            speed: rng.range(5.0, 16.0),
            phase: rng.range(0.0, 7.0),
            falling,
        }
    }
}

/// Screen pixels per flake in the pool (#180: 500 before).
const PIXELS_PER_FLAKE: i32 = 300;
/// Flakes a finer scene adds, as a `Pace::thrown_ratio`: Committed's.
const FINE_FLAKES: f32 = 0.7;
/// The scene height the snow's pace was tuned on: the learner's 1920x1080 at
/// `pixel_scale` 4 (#187).
const VIEW_HEIGHT: f32 = 270.0;
/// Never fewer flakes than this in the air (small windows).
const SNOWFALL_FLOOR: usize = 6;
/// Spread of the snow a weather-only screen adds per step (`Snow::add`).
const CUBE_SPREAD: f32 = 9.0;
/// Spread of the little heap a cube leaves where it shatters.
const HEAP_SPREAD: f32 = 3.0;
/// Spread of the heap an icicle or a snowball leaves.
const SMALL_HEAP_SPREAD: f32 = 2.0;

/// The fireball's hit on the snow at `x`: `melt` of all of it and a little
/// more around the hit. Returns sample columns for steam, as `Snow::melt`.
fn fireball_melt(snow: &mut Snow, x: f32, melt: f32) -> Vec<(f32, f32)> {
    let melted = snow.melt(melt);
    snow.thaw(x, HIT_RADIUS, HIT_CRATER / 0.25, 0.25);
    melted
}

/// The fireball's thaw around its hit (px) and how deep it is at the middle
/// (`fireball_melt`: 40 px/s for 0.25 s): what a hit that melts a set amount
/// takes before sharing the rest evenly.
const HIT_RADIUS: f32 = 24.0;
const HIT_CRATER: f32 = 10.0;

/// Flakes in the air out of a pool of `pool` when `share` of it falls
/// (`Pace::snowfall`): as hard as the commitment says, however buried the
/// screen already is, like real snow (#180).
fn snowfall(pool: usize, share: f32) -> usize {
    ((pool as f32 * share.clamp(0.0, 1.0)).round() as usize).max(SNOWFALL_FLOOR).min(pool)
}

/// How much finer a scene `h` rows tall is than `VIEW_HEIGHT` (#181): 2 at
/// `pixel_scale` 2 on 1080p. Never below 1, so small windows look as before.
fn view_scale(h: i32) -> f32 {
    (h as f32 / VIEW_HEIGHT).max(1.0)
}

/// `Snow::settle` passes per step on a scene `h` rows tall: 2 at 480x270.
fn settles(h: i32) -> i32 {
    let v = view_scale(h);
    (2.0 * v * v).round() as i32
}

/// Flakes for a `w`x`h` scene at `pace`: one per `PIXELS_PER_FLAKE`, plus, on
/// a finer scene, some of those it takes to lay what the thrown things no
/// longer cover (#181). As many at every commitment (#499): `flake_worth`
/// makes up the rest.
fn sky_pool(w: i32, h: i32) -> usize {
    let base = (w * h / PIXELS_PER_FLAKE).max(12) as f32;
    (base * (1.0 + FINE_FLAKES * uncovered(h))).round() as usize
}

/// Share of the thrown snow's cover lost on a scene `h` rows tall: the thrown
/// things keep their size while the screen holds more pixels.
fn uncovered(h: i32) -> f32 {
    let v = view_scale(h);
    1.0 - 1.0 / (v * v)
}

/// How much more of the snowfall has to stay for the screen to fill in the
/// same time at any `pixel_scale` (#181), given the flakes of `sky_pool`.
fn flake_worth(h: i32, pace: &Pace) -> f32 {
    (1.0 + pace.thrown_ratio * uncovered(h)) / (1.0 + FINE_FLAKES * uncovered(h))
}

/// A held spell is cast this much earlier than its flight needs (s); the
/// fireball then flies a little slower to land exactly when due (#252).
const LEAD_SLACK: f32 = 0.1;
/// The fire mage's summon (#276): the chance a cast bursts into fire people
/// instead of hitting, rolled afresh for every cast, so no sequence gives it away.
const SUMMON_ODDS: f32 = 0.25;
/// Summoned fire people on screen at once, at most: a cast that would pass it
/// throws the fireball.
const MAX_SUMMONED: usize = 12;
/// The fire mage's spell forms (#388): the chance a cast takes one of the
/// new forms (`Form::NEW`, shared equally) instead of the fireball, rolled
/// afresh for every cast. A summon always flies as a fireball.
const FORM_ODDS: f32 = 0.6;
/// How long the learner must be away from mouse and keyboard (s) before a
/// one-line ambient bubble shows (#260: 3 min at first; the learner found a
/// short line harmless after half a minute).
pub const SHORT_BUBBLE_AWAY: f32 = 30.0;
/// The same for a bubble of two lines or more (#260).
pub const LONG_BUBBLE_AWAY: f32 = 300.0;

/// What the warrior's arrows did (#429): counted as they leave and land, so a
/// staged clip can say what it shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tally {
    /// Arrows loosed at the ice owl.
    pub owl_arrows: u32,
    /// Owl arrows that reached it and startled it.
    pub owl_startled: u32,
    /// Arrows a right answer shot at a monster.
    pub answer_arrows: u32,
    /// Opening arrows of his own at a monster still coming.
    pub opening_arrows: u32,
    /// Duels of the warrior and the frost mage (#495), and who won them: one
    /// that a lesson or the magic hand ended has no winner.
    pub duels: u32,
    pub warrior_wins: u32,
    pub mage_wins: u32,
    /// Angry meetings in the truce between duels (#600).
    pub angry: u32,
    /// Riders who left the snow off a crest (#660).
    pub jumps: u32,
}

impl std::fmt::Display for Tally {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(
            f,
            "owl arrows {} (startled {}), right-answer arrows {}, opening arrows {}, duels {} (warrior {}, mage {}), angry meetings {}, jumps {}",
            self.owl_arrows,
            self.owl_startled,
            self.answer_arrows,
            self.opening_arrows,
            self.duels,
            self.warrior_wins,
            self.mage_wins,
            self.angry,
            self.jumps
        )
    }
}

pub struct Scene {
    pub w: i32,
    pub h: i32,
    /// Overlay mode: no backdrop, the desktop shows through.
    pub transparent: bool,
    pub time: f32,
    pace: Pace,
    rng: Rng,
    pub mage: Mage,
    pub warrior: Warrior,
    pub snow: Snow,
    /// Frost crystals on the glass, laid out for this screen size.
    glass: Glass,
    /// The snow blanket as last drawn; redrawn only when the snow moves.
    blanket: RefCell<Blanket>,
    /// Reused frames for the black-hole warp (world, warped): no allocation per frame.
    warp_frames: RefCell<(Canvas, Canvas)>,
    pub fires: Vec<Fire>,
    /// Flashes where fireballs landed, sized by the spell's tier (#119).
    flashes: Vec<Flash>,
    /// Phrases that became known while the app ran (#119).
    learned: u32,
    pub hud: Hud,
    /// The learner's own language: what the actors say.
    native: Native,
    /// Warrior tips (in the learner's language), provided by the app (hotkey hints, phrase tips).
    pub tips: Vec<String>,
    cubes: Vec<Cube>,
    particles: Vec<Particle>,
    friends: Vec<Friend>,
    flakes: Vec<Flake>,
    /// Flakes this scene's sky holds at its fullest (`sky_pool`, #181).
    pool: usize,
    backdrop: Option<Backdrop>,
    /// The fire mage, present only during lessons.
    pub pyro: Pyro,
    fireballs: Vec<Fireball>,
    pending_power: Vec<(f32, Spell)>,
    /// Seconds until a held spell is cast (#252): it waits for the learner's
    /// replayed answer, so the impact never covers their voice.
    held: Option<f32>,
    /// Seconds until the next fireball must land: its flight stretches to it.
    land_in: Option<f32>,
    /// The spell cast for the last right answer.
    last_spell: Option<Spell>,
    icicles: Vec<Icicle>,
    mobs: Vec<Mob>,
    /// The warrior's arrows in flight (#118, #385).
    arrows: Vec<Arrow>,
    /// The shot his bow is drawn for: around which x, and at what (#385).
    shot: Option<(f32, Aim)>,
    /// What his arrows did so far: `snapshot` prints it as evidence (#429).
    pub tally: Tally,
    next_mobs: f32,
    /// The frost mage's ice owl, one at most, and its snowballs (capped).
    owl: Option<owl::Owl>,
    snowballs: Vec<owl::Snowball>,
    next_owl: f32,
    skill: Skill,
    next_icicles: f32,
    /// Seconds of sunshine left.
    sun_t: f32,
    /// Suns so far: the weather-only screens shine with each new one (#188).
    suns: u32,
    /// On a weather-only screen, the primary's suns it has already shone with.
    suns_seen: Option<u32>,
    /// The frost mage can't throw while stunned (after the sun or the comet).
    stun_t: f32,
    /// The comet reward and its burning rocks (#114).
    comet: Option<Comet>,
    /// Fire people the fire mage summoned (#276).
    embers: Vec<comet::Ember>,
    /// The chance a cast summons: `SUMMON_ODDS`, a field so tests can pin it.
    summon_odds: f32,
    /// Its own dice, so a summon never shifts the rest of the scene's.
    summon_rng: Rng,
    /// The spell's form (#388), drawn on its own stream like the summon.
    form_odds: f32,
    form_rng: Rng,
    force_form: Option<Form>,
    /// Where the rocks of a meteor rain fall (#559), on a stream of its own.
    rain_rng: Rng,
    /// The next cast summons if nothing is in the way (`summon_next`).
    force_summon: bool,
    /// Sounds queued for the app to play (#163).
    sounds: Vec<Sound>,
    /// The mic is open: no sound is queued.
    listening: bool,
    pokes: u32,
    /// Magic hand position while hand mode is on (Ctrl+Alt / `snowlearner grab`).
    pub hand: Option<(f32, f32)>,
    grabbed: Option<(hand::Who, f32, f32)>,
    lift_mage: Option<hand::Lift>,
    lift_warrior: Option<hand::Lift>,
    /// Their run down (and up) the snow while sliding or snowboarding (#384).
    mage_run: Option<slide::Run>,
    warrior_run: Option<slide::Run>,
    /// The duel of the two, and the truce until the next one (#495).
    duel: Duel,
    paused: bool,
    /// Pause black-hole animation state.
    vortex: vortex::Phase,
    /// Where the black hole (the orb) is, in art coordinates.
    pub hole: (f32, f32),
    /// Draw the orb inside the scene (window mode; overlay has its own orb window).
    pub show_orb: bool,
    /// The orb's radius in scene pixels (the overlay's orb window may be drawn
    /// at a bigger scale than the scene).
    pub orb_r: f32,
    /// The orb's ice shell (0 none, 1 full), growing back while the glass is
    /// frosted, and the press playing on it (#410).
    orb_shell: f32,
    orb_press: Option<(vortex::OrbPress, f32)>,
    /// Draws for the orb's own sparks and shards, apart from the scene's.
    orb_rng: Rng,
    /// Over the desktop: a rect (x, y, w, h, scene pixels) left clear, where the
    /// panel window sits. The overlay stacks above every managed window on X11,
    /// so drawing there would cover the panel.
    pub keep_clear: Option<(i32, i32, i32, i32)>,
    /// Where the primary monitor's slice is when the scene spans several
    /// monitors (#423): its left column and width. Only the HUD stays there;
    /// everyone else uses the whole row (#604).
    /// None: the scene is one monitor, all of it the stage.
    stage: Option<(i32, i32)>,
    /// Every monitor's slice of the row, left to right: its left column and
    /// width (#604). Empty: the scene is one monitor.
    slices: Vec<(i32, i32)>,
    /// The HUD drawn on its own, then placed over the stage.
    hud_frame: RefCell<Canvas>,
    practicing: bool,
    throws: u32,
    next_throw: f32,
    /// How long the throw that fell due has waited for a duel to end (s): the
    /// next one comes that much sooner, so a duel costs the pile none of his
    /// ice (#599). Always 0 in a scene without a duel.
    throw_held: f32,
    /// Pixels laid on the pile by the snowfall and by what was thrown (#180).
    #[cfg(test)]
    laid: (f32, f32),
    next_summon: f32,
    next_tip: f32,
    /// Seconds since the learner last touched mouse or keyboard, anywhere;
    /// None when the desktop cannot tell (#260). Set from outside.
    away: Option<f32>,
    /// Weather-only screen (the other monitors in overlay mode): the freeze
    /// level it follows, set from outside. No actors, no lesson, no HUD.
    weather: Option<f32>,
}

impl Scene {
    pub fn new(w: i32, h: i32, seed: u64, pace: Pace, transparent: bool) -> Self {
        let mut rng = Rng::new(seed);
        let (w, h) = (w.max(80), h.max(60));
        let pool = sky_pool(w, h);
        let light = snowfall(pool, pace.snowfall);
        let flakes: Vec<Flake> = (0..pool).map(|i| Flake::new(&mut rng, w, h, i < light)).collect();
        let mut s = Scene {
            w,
            h,
            transparent,
            time: 0.0,
            pace,
            mage: Mage::new(w as f32 * 0.15),
            warrior: Warrior::new(w as f32 * 0.7),
            snow: Snow::new(w, snow_cap(h, transparent)),
            glass: Glass::new(w, h),
            blanket: RefCell::default(),
            warp_frames: RefCell::new((Canvas::new(1, 1), Canvas::new(1, 1))),
            fires: Vec::new(),
            flashes: Vec::new(),
            learned: 0,
            hud: Hud::default(),
            native: Native::default(),
            tips: Vec::new(),
            cubes: Vec::new(),
            particles: Vec::new(),
            friends: Vec::new(),
            flakes,
            pool,
            backdrop: None,
            pyro: Pyro::default(),
            fireballs: Vec::new(),
            pending_power: Vec::new(),
            held: None,
            land_in: None,
            last_spell: None,
            icicles: Vec::new(),
            mobs: Vec::new(),
            arrows: Vec::new(),
            tally: Tally::default(),
            shot: None,
            next_mobs: 40.0_f32.min(pace.mobs_every),
            owl: None,
            snowballs: Vec::with_capacity(owl::MAX_SNOWBALLS),
            next_owl: owl::EVERY * 0.5,
            skill: Skill::Friend,
            next_icicles: pace.icicles_every * 0.4,
            sun_t: 0.0,
            suns: 0,
            suns_seen: None,
            stun_t: 0.0,
            comet: None,
            embers: Vec::new(),
            summon_odds: SUMMON_ODDS,
            summon_rng: Rng::new(seed ^ 0x5u64.rotate_left(60)),
            form_odds: FORM_ODDS,
            form_rng: Rng::new(seed ^ 0x6u64.rotate_left(60)),
            force_form: None,
            rain_rng: Rng::new(seed ^ 0x8u64.rotate_left(56)),
            force_summon: false,
            sounds: Vec::new(),
            listening: false,
            pokes: 0,
            hand: None,
            grabbed: None,
            lift_mage: None,
            lift_warrior: None,
            mage_run: None,
            warrior_run: None,
            duel: Duel::new(seed ^ 0x9u64.rotate_left(56)),
            paused: false,
            vortex: vortex::Phase::Open,
            hole: (w as f32 - 14.0, 14.0),
            show_orb: false,
            orb_r: ORB_R,
            orb_shell: 0.0,
            orb_press: None,
            orb_rng: Rng::new(seed ^ 0x7u64.rotate_left(56)),
            keep_clear: None,
            stage: None,
            slices: Vec::new(),
            hud_frame: RefCell::new(Canvas::new(1, 1)),
            practicing: false,
            throws: 0,
            next_throw: 1.5,
            throw_held: 0.0,
            #[cfg(test)]
            laid: (0.0, 0.0),
            next_summon: 25.0_f32.min(pace.summon_every),
            next_tip: 12.0,
            away: None,
            weather: None,
            rng,
        };
        if !transparent {
            s.backdrop = Some(Backdrop::new(w, h));
        }
        s
    }

    /// A screen with only the weather — snowfall and the pile —
    /// following the freeze level given by `set_freeze_target` (the primary
    /// screen's). Nobody lives here: no mages, warrior, mobs, lesson or HUD.
    pub fn weather(w: i32, h: i32, seed: u64, pace: Pace, transparent: bool) -> Self {
        let mut s = Scene::new(w, h, seed, pace, transparent);
        s.weather = Some(0.0);
        s
    }

    /// The level (0 clear, 1 buried) a weather-only screen drifts toward.
    /// A full scene makes its own weather and ignores it.
    pub fn set_freeze_target(&mut self, level: f32) {
        if let Some(t) = &mut self.weather {
            *t = level.clamp(0.0, 1.0);
        }
    }

    pub fn resize(&mut self, w: i32, h: i32) {
        let (w, h) = (w.max(80), h.max(60));
        if (w, h) == (self.w, self.h) {
            return;
        }
        self.end_duel();
        self.w = w;
        self.h = h;
        self.snow.resize(w, snow_cap(h, self.transparent));
        self.glass = Glass::new(w, h);
        if !self.transparent {
            self.backdrop = Some(Backdrop::new(w, h));
        }
        self.mage.x = self.mage.x.min(w as f32 - mage::WIDTH as f32);
        self.warrior.x = self.warrior.x.min(w as f32 - warrior::WIDTH as f32);
        self.fit_pool();
    }

    /// The monitors a scene spans side by side (#423): each one's slice, its
    /// left column and width, left to right, and which one is the primary,
    /// where the HUD is drawn. Both mages walk the whole row (#604): a new
    /// layout only keeps them inside it.
    pub fn set_monitors(&mut self, slices: &[(i32, i32)], primary: usize) {
        let slices = if slices.len() > 1 { slices.to_vec() } else { Vec::new() };
        let stage = slices.get(primary).copied().filter(|&(x0, w)| x0 > 0 || w < self.w);
        if stage != self.stage {
            self.end_duel();
        }
        self.stage = stage;
        self.slices = slices;
        let room = (self.w - mage::WIDTH).max(0) as f32;
        self.mage.x = self.mage.x.clamp(0.0, room);
        self.pyro.x = self.pyro.x.clamp(0.0, room);
    }

    /// Sends the wandering warrior toward `x` (a staged scene, #423).
    pub fn walk_warrior_to(&mut self, x: f32) {
        self.warrior.walk_to(x);
    }

    /// The stage's columns, `lo..hi`: the whole scene on one monitor.
    pub fn stage_span(&self) -> (f32, f32) {
        match self.stage {
            Some((x0, w)) => (x0 as f32, (x0 + w).min(self.w) as f32),
            None => (0.0, self.w as f32),
        }
    }

    /// The whole row of monitors, `lo..hi`: where both mages walk and the
    /// duel is fought (#604).
    fn row_span(&self) -> (f32, f32) {
        (0.0, self.w as f32)
    }

    /// Each monitor's columns, `lo..hi`, left to right: the row itself on one.
    fn monitors(&self) -> Vec<(f32, f32)> {
        if self.slices.is_empty() {
            return vec![self.row_span()];
        }
        self.slices.iter().map(|&(x0, w)| (x0 as f32, (x0 + w).min(self.w) as f32)).collect()
    }

    /// Where the fire mage teleports in (#604): on the monitor holding the
    /// frost mage's center `mx`, across from him, at 18% or 72% of that
    /// monitor's width, his whole body inside it and clear of the panel's
    /// spot. Without room there, the nearest such spot on the row.
    fn pyro_spot(&self, mx: f32) -> f32 {
        let pw = mage::WIDTH as f32;
        let monitors = self.monitors();
        let own = monitors.iter().copied().find(|&(_, hi)| mx < hi).unwrap_or(self.row_span());
        let (lo, hi) = own;
        let w = hi - lo;
        let want = (lo + if mx - lo < w / 2.0 { w * 0.72 } else { w * 0.18 }).min(hi - pw - 2.0);
        let fits = |x: f32, (lo, hi): (f32, f32)| x >= lo && x + pw <= hi && !self.near_panel(x);
        let nearest =
            |ok: &dyn Fn(f32) -> bool| (0..=self.w).flat_map(|d| [want - d as f32, want + d as f32]).find(|&x| ok(x));
        nearest(&|x| fits(x, own)).or_else(|| nearest(&|x| monitors.iter().any(|&m| fits(x, m)))).unwrap_or(want)
    }

    /// Whether the fire mage at `x`, his teleport pillar included, would be
    /// drawn where the panel window sits over the desktop.
    fn near_panel(&self, x: f32) -> bool {
        let Some((kx, ky, kw, kh)) = self.keep_clear.filter(|_| self.transparent) else { return false };
        let pw = mage::WIDTH as f32;
        let feet = self.feet_y(x + pw / 2.0);
        let top = feet - mage::HEIGHT as f32 - 12.0;
        x < (kx + kw) as f32 && x + pw > kx as f32 && top < (ky + kh) as f32 && feet > ky as f32
    }

    pub fn set_pace(&mut self, pace: Pace) {
        self.pace = pace;
        self.fit_pool();
    }

    /// Sizes the sky for this scene (#181). Flakes past the pool
    /// stay in the vec, idle once they land, so none pops out mid-air.
    fn fit_pool(&mut self) {
        self.pool = sky_pool(self.w, self.h);
        while self.flakes.len() < self.pool {
            let f = Flake::new(&mut self.rng, self.w, self.h, false);
            self.flakes.push(f);
        }
    }

    pub fn ground_y(&self) -> f32 {
        if self.transparent { self.h as f32 } else { (self.h - GROUND_BAND) as f32 }
    }

    /// Surface height (y) under column `x`, snow included.
    pub fn feet_y(&self, x: f32) -> f32 {
        self.ground_y() - self.snow.height_at(x)
    }

    /// How far the ground pile is toward the ice line: 0 bare, 1 there.
    fn pile_level(&self) -> f32 {
        (self.snow.mean() / (self.h as f32 * ICE_LINE)).min(1.0)
    }

    /// How much of new snow stays on the pile: the commitment's
    /// `settle_share` (#187) on bare ground, `1 - DEEP_PILE_SLOWDOWN` of that
    /// at the ice line (#170).
    fn landing_share(&self) -> f32 {
        (1.0 - DEEP_PILE_SLOWDOWN * self.pile_level()) * self.pace.settle_share
    }

    /// 0 = clear, `LINE_LEVEL` = the pile at the ice line, 1 = the screen
    /// full of snow (#488): drives the warrior's chill and the other monitors.
    pub fn freeze_level(&self) -> f32 {
        self.pile_level() * LINE_LEVEL + self.past_line() * (1.0 - LINE_LEVEL)
    }

    /// How far the pile is from the ice line to a full screen: 0 at the line, 1 full.
    fn past_line(&self) -> f32 {
        let line = self.h as f32 * ICE_LINE;
        ((self.snow.mean() - line) / (self.snow.cap() - line).max(1.0)).clamp(0.0, 1.0)
    }

    /// A peak stands at most `PEAK_OVER` over the pile's mean, and what lands
    /// on one that tall goes to the nearest lower column: the limit rises with
    /// every flake that settles, so the pile never stands still (#499), and
    /// ends level at the cap (#488).
    fn limit_the_peaks(&mut self) {
        self.snow.set_limit(self.snow.mean() + self.h as f32 * PEAK_OVER);
    }

    /// The pile's mean height (px) at a freeze level: `freeze_level` read backwards.
    fn mean_at(&self, level: f32) -> f32 {
        let line = self.h as f32 * ICE_LINE;
        let past = ((level - LINE_LEVEL) / (1.0 - LINE_LEVEL)).max(0.0);
        line * (level / LINE_LEVEL).min(1.0) + (self.snow.cap() - line).max(0.0) * past
    }

    /// How far the ice crystals have grown on the glass: 0 up to the ice line,
    /// 1 from `GLASS_FULL_AT` of the way to a full screen on.
    fn glass_ice(&self) -> f32 {
        (self.past_line() / GLASS_FULL_AT).min(1.0)
    }

    pub fn cubes_in_flight(&self) -> usize {
        self.cubes.len()
    }

    // ---- events from the lesson controller ----

    /// A lesson is on: the frost mage stops to watch, the fire mage teleports
    /// in on the other side, the warrior cheers you on.
    pub fn set_practicing(&mut self, on: bool) {
        if on && !self.practicing {
            // First: the fire mage comes in across from the frost mage (#495).
            self.end_duel();
            self.warrior.say(T::WarriorCheer.get(self.native), 3.0);
            let mx = self.mage.x + mage::WIDTH as f32 / 2.0;
            // On the frost mage's monitor, across from him (#604).
            self.pyro.arrive(self.pyro_spot(mx), mx);
        }
        if !on {
            // A held spell goes now, so its melt lands with this lesson (#252).
            self.release_held();
            self.land_in = None;
            self.pyro.leave();
            self.pyro.focus(false);
        }
        self.practicing = on;
        self.mage.watch(on || self.paused);
    }

    /// Pause (meetings, focus time): the frost mage stops casting.
    /// Pause (meetings, focus time): everything trembles and is sucked into the
    /// orb's black hole; resuming spits it all back out, exactly as it was.
    pub fn set_paused(&mut self, on: bool) {
        if on == self.paused {
            return;
        }
        self.paused = on;
        self.mage.watch(on || self.practicing);
        self.vortex = if on { vortex::Phase::Closing(0.0) } else { vortex::Phase::Opening(0.0) };
        if on {
            self.mage.say(T::MageBlackHole.get(self.native), 1.5);
        }
    }

    /// Hand mode on/off (showing the magic hand). Turning it off drops whoever is held.
    pub fn set_hand(&mut self, on: bool) {
        if !on {
            self.release();
            self.hand = None;
        }
    }

    /// Moves the hand; a held character follows it.
    pub fn hand_move(&mut self, x: f32, y: f32) {
        self.hand = Some((x, y));
        let Some((who, ox, oy)) = self.grabbed else { return };
        let (w, ground) = (self.w as f32, self.ground_y());
        match who {
            hand::Who::Mage => {
                self.mage.x = (x - ox).clamp(0.0, w - mage::WIDTH as f32);
                if let Some(l) = &mut self.lift_mage {
                    l.y = (y + oy).min(ground);
                }
            }
            hand::Who::Warrior => {
                self.warrior.x = (x - ox).clamp(0.0, w - warrior::WIDTH as f32);
                if let Some(l) = &mut self.lift_warrior {
                    l.y = (y + oy).min(ground);
                }
            }
        }
    }

    /// Tries to pick someone up at (x, y). Frozen warriors are too heavy.
    pub fn grab_at(&mut self, x: f32, y: f32) -> Option<hand::Who> {
        self.hand = Some((x, y));
        let inside = |ox: f32, feet: f32, w: i32, h: i32| {
            x >= ox - 2.0 && x <= ox + w as f32 + 2.0 && y >= feet - h as f32 - 3.0 && y <= feet + 2.0
        };
        let (mfeet, wfeet) = (self.feet_of(hand::Who::Mage), self.feet_of(hand::Who::Warrior));
        if inside(self.mage.x, mfeet, mage::WIDTH, mage::HEIGHT) {
            self.end_duel();
            self.mage.end_throw();
            self.grabbed = Some((hand::Who::Mage, x - self.mage.x, mfeet - y));
            self.lift_mage = Some(hand::Lift::new(mfeet));
            let line = *self.rng.pick(Lines::MageHeld.get(self.native));
            self.mage.say(line, 2.2);
            return Some(hand::Who::Mage);
        }
        if inside(self.warrior.x, wfeet, warrior::WIDTH, warrior::HEIGHT) && self.warrior.act != warrior::Act::Frozen {
            self.end_duel();
            self.grabbed = Some((hand::Who::Warrior, x - self.warrior.x, wfeet - y));
            self.lift_warrior = Some(hand::Lift::new(wfeet));
            let line = *self.rng.pick(Lines::WarriorHeld.get(self.native));
            self.warrior.say(line, 2.2);
            return Some(hand::Who::Warrior);
        }
        None
    }

    /// Where `who`'s feet are: held by the hand or falling from it, thrown by
    /// a duel, in the air off a crest (#660), or on the snow.
    fn feet_of(&self, who: hand::Who) -> f32 {
        let (lift, center) = match who {
            hand::Who::Mage => (self.lift_mage, self.mage.x + mage::WIDTH as f32 / 2.0),
            hand::Who::Warrior => (self.lift_warrior, self.warrior.x + warrior::WIDTH as f32 / 2.0),
        };
        let thrown = match who {
            hand::Who::Mage => self.mage.flying_feet(|x| self.feet_y(x)),
            hand::Who::Warrior => None,
        };
        lift.map(|l| l.y)
            .or_else(|| self.duel.feet(who, |x| self.feet_y(x)))
            .or(thrown)
            .unwrap_or_else(|| self.feet_y(center) - self.air_of(who))
    }

    /// How high above the snow `who` is, in the air off a crest (#660).
    fn air_of(&self, who: hand::Who) -> f32 {
        let run = match who {
            hand::Who::Mage => self.mage_run,
            hand::Who::Warrior => self.warrior_run,
        };
        run.map_or(0.0, |r| r.air()) * view_scale(self.h)
    }

    /// Both are on their own, anywhere on the row (#604), with nothing else
    /// going on: only then do they stop for each other (#495).
    fn both_idle(&self) -> bool {
        let (lo, hi) = self.row_span();
        let weather = self.sun_t > 0.0 || self.comet.is_some() || self.stun_t > 0.0;
        let lesson = self.practicing || self.paused || self.pyro.visible() || !self.fireballs.is_empty();
        let moving = self.mage_run.is_some()
            || self.warrior_run.is_some()
            || self.lift_mage.is_some()
            || self.lift_warrior.is_some();
        !lesson
            && !weather
            && !moving
            && self.mobs.is_empty()
            && self.mage.act == mage::Act::Walk
            && self.warrior.act == warrior::Act::Wander
            && !self.warrior.aiming()
            && (lo..=hi - warrior::WIDTH as f32).contains(&self.warrior.x)
    }

    /// The duel and the truce (#495): starts what a meeting turns into, and
    /// poses the two while it lasts.
    fn step_duel(&mut self, dt: f32) {
        self.duel.wait(dt, self.practicing);
        let wc = self.warrior.x + warrior::WIDTH as f32 / 2.0;
        let gap = (self.mage.x + mage::WIDTH as f32 / 2.0 - wc).abs();
        let idle = self.both_idle();
        let by_fire = self.fires.iter().any(|f| (f.x - wc).abs() < fire::WARM_RADIUS);
        match self.duel.meet(gap, idle, self.warrior.warmth >= duel::MIN_WARMTH && !by_fire) {
            Some(duel::Meeting::Duel) => self.tally.duels += 1,
            Some(duel::Meeting::Anger) => {
                self.tally.angry += 1;
                let quiet = self.mage.bubble.is_none() && self.warrior.bubble.is_none();
                if let Some((who, line)) = self.duel.line(self.native)
                    && quiet
                    && self.may_say(line)
                {
                    self.duel.spoke();
                    self.ambient_say(who, line, duel::LINE_S);
                }
            }
            None => {}
        }
        let (span, ground, snow) = (self.row_span(), self.ground_y(), &self.snow);
        match self.duel.step(dt, &mut self.mage, &mut self.warrior, |x| ground - snow.height_at(x), span) {
            Some(hand::Who::Mage) => self.tally.mage_wins += 1,
            Some(hand::Who::Warrior) => self.tally.warrior_wins += 1,
            None => {}
        }
    }

    /// The two walk toward each other in the middle of the stage: to fight, or
    /// in the `truce` after a fight. For staged clips.
    pub fn stage_duel(&mut self, truce: bool) {
        let (lo, hi) = self.stage_span();
        let middle = (lo + hi) / 2.0;
        self.mage.x = middle - 35.0 - mage::WIDTH as f32 / 2.0;
        self.mage.dir = 1.0;
        self.warrior.x = middle + 35.0 - warrior::WIDTH as f32 / 2.0;
        self.warrior.walk_to(middle - 40.0);
        self.duel.stage(truce);
    }

    /// A lesson, the magic hand or a new screen size ends the duel in this
    /// frame, with no winner: whoever was flying is on the snow (#495).
    fn end_duel(&mut self) {
        let Some(who) = self.duel.stop(&mut self.mage, &mut self.warrior) else { return };
        self.burst_snow(
            match who {
                hand::Who::Mage => self.mage.x + mage::WIDTH as f32 / 2.0,
                hand::Who::Warrior => self.warrior.x + warrior::WIDTH as f32 / 2.0,
            },
            8,
        );
    }

    /// Lets go: whoever was held falls into the snow.
    pub fn release(&mut self) {
        if let Some((who, _, _)) = self.grabbed.take() {
            let lift = match who {
                hand::Who::Mage => &mut self.lift_mage,
                hand::Who::Warrior => &mut self.lift_warrior,
            };
            if let Some(l) = lift {
                l.held = false;
            }
        }
    }

    pub fn holding(&self) -> Option<hand::Who> {
        self.grabbed.map(|(w, _, _)| w)
    }

    /// Held characters complain now and then; released ones fall and land with a puff.
    fn step_lifts(&mut self, dt: f32) {
        let mx = self.mage.x + mage::WIDTH as f32 / 2.0;
        let wx = self.warrior.x + warrior::WIDTH as f32 / 2.0;
        let (mground, wground) = (self.feet_y(mx), self.feet_y(wx));
        let mut says = Vec::new();
        for (who, lift, ground, x) in [
            (hand::Who::Mage, &mut self.lift_mage, mground, mx),
            (hand::Who::Warrior, &mut self.lift_warrior, wground, wx),
        ] {
            let Some(l) = lift else { continue };
            if l.held {
                l.talk_in -= dt;
                if l.talk_in <= 0.0 {
                    l.talk_in = 3.0;
                    says.push((who, true, x));
                }
            } else if l.fall(dt, ground) {
                *lift = None;
                says.push((who, false, x));
            }
        }
        for (who, held, x) in says {
            let line = match (who, held) {
                (hand::Who::Mage, true) => *self.rng.pick(Lines::MageHeld.get(self.native)),
                (hand::Who::Mage, false) => *self.rng.pick(Lines::MageLanded.get(self.native)),
                (hand::Who::Warrior, true) => *self.rng.pick(Lines::WarriorHeld.get(self.native)),
                (hand::Who::Warrior, false) => *self.rng.pick(Lines::WarriorLanded.get(self.native)),
            };
            match who {
                hand::Who::Mage => self.mage.say(line, 2.2),
                hand::Who::Warrior => self.warrior.say(line, 2.2),
            }
            if !held {
                self.burst_snow(x, 12);
            }
        }
    }

    /// Fully swallowed (nothing of the world on screen).
    pub fn swallowed(&self) -> bool {
        self.vortex == vortex::Phase::Closed
    }

    /// The square the orb takes (x, y, w, h), in scene pixels: its window over the overlay, or
    /// its glow in window mode.
    pub fn orb_rect(&self) -> (i32, i32, i32, i32) {
        let half = self.orb_r * ORB_REACH / ORB_R;
        let (x, y) = ((self.hole.0 - half).round() as i32, (self.hole.1 - half).round() as i32);
        let side = (2.0 * half).round() as i32;
        (x, y, side, side)
    }

    /// On the orb: drawn in-scene (window mode) or its own window over the
    /// overlay. The snow never takes this spot (`draw`), so it stays clickable.
    pub fn orb_at(&self, x: f32, y: f32) -> bool {
        ((x - self.hole.0).powi(2) + (y - self.hole.1).powi(2)).sqrt() <= self.orb_r + 2.0
    }

    /// The orb was pressed (#410): a burst of fire, or, when its ice shell
    /// has grown, the shell cracks and flies off. Only a show: nothing melts.
    /// Says what it played, or the vortex phase that kept it from playing,
    /// for the trace (#419).
    pub fn press_orb(&mut self) -> Result<vortex::OrbPress, vortex::Phase> {
        if self.vortex != vortex::Phase::Open {
            return Err(self.vortex);
        }
        let shatter = self.orb_shell >= SHELL_BREAKS_AT;
        let press = if shatter { vortex::OrbPress::Shatter(self.orb_shell) } else { vortex::OrbPress::Flare };
        if shatter {
            self.orb_shell = 0.0;
        }
        self.orb_press = Some((press, 0.0));
        // What leaves the orb also falls into the scene below it: over the
        // desktop that is the only part of it outside the orb's window.
        let (hx, hy) = self.hole;
        let n = if shatter { 8 } else { 6 };
        for i in 0..n {
            let a = i as f32 / n as f32 * std::f32::consts::TAU + self.orb_rng.range(-0.3, 0.3);
            let sp = self.orb_rng.range(25.0, 45.0);
            let (x, y) = (hx + a.cos() * (self.orb_r + 2.0), hy + a.sin() * (self.orb_r + 2.0));
            let (vx, vy) = (a.cos() * sp, a.sin() * sp);
            let p = if shatter {
                Particle::new(Kind::Shard, x, y, vx, vy, self.orb_rng.range(0.6, 0.9), hex(ICE_COLORS[i % 3]))
            } else {
                let col = hex([0xfff4b0, 0xffc13d, 0xff7a2a][i % 3]);
                Particle::new(Kind::Ember, x, y, vx, vy, self.orb_rng.range(0.4, 0.6), col)
            };
            self.particles.push(p);
        }
        Ok(press)
    }

    /// How the orb looks now: its shell and the press playing.
    pub fn orb_look(&self) -> vortex::OrbLook {
        vortex::OrbLook { shell: self.orb_shell, press: self.orb_press }
    }

    /// The press plays out; the shell follows the glass, growing back over
    /// `SHELL_GROW_S` while it is frosted and thawing with it.
    fn step_orb(&mut self, dt: f32) {
        if let Some((p, age)) = &mut self.orb_press {
            *age += dt;
            if *age >= p.lasts() {
                self.orb_press = None;
            }
        }
        let want = ((self.glass_ice() - SHELL_FROM) / (1.0 - SHELL_FROM)).clamp(0.0, 1.0);
        self.orb_shell = if want > self.orb_shell { (self.orb_shell + dt / SHELL_GROW_S).min(want) } else { want };
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    /// The mic is open for an answer: the fire mage gets ready.
    pub fn set_listening(&mut self, on: bool) {
        self.pyro.focus(on);
        self.listening = on;
    }

    /// The sounds asked for since the last call (#163). None is queued while
    /// the mic is open, so an effect never reaches the recognizer.
    pub fn take_sounds(&mut self) -> Vec<Sound> {
        std::mem::take(&mut self.sounds)
    }

    /// What a right answer earns (the spell, the finishing strike, its
    /// arrow): heard whenever the mic is closed.
    fn sound(&mut self, s: Sound) {
        if !self.listening {
            self.sounds.push(s);
        }
    }

    /// The rest of the scene (#387): heard only while a lesson is open, so
    /// nothing sounds while the learner works.
    fn ambient_sound(&mut self, s: Sound) {
        if self.practicing {
            self.sound(s);
        }
    }

    /// The learner's voice during an answer (`level` = mic RMS): the fire mage
    /// charges only while it is heard (#112). Shown only; melt is unchanged.
    pub fn set_voice(&mut self, level: f32, speaking: bool) {
        self.pyro.voice(level, speaking);
    }

    /// The answer is being transcribed: the fire mage's flame holds and
    /// pulses (#140). Shown only.
    pub fn set_thinking(&mut self, on: bool) {
        self.pyro.think(on);
    }

    /// A correct phrase: the fire mage casts. The melt (`pace.melt_fraction`
    /// × `power`) happens when the fireball hits the frost mage. `land_in`
    /// (s) is when it must land at the earliest: the learner's answer is played
    /// back first (#252), so the fire mage holds the spell and casts it late
    /// enough to land just then. 0.0 casts at once.
    pub fn celebrate(&mut self, power: f32, spell: Spell, land_in: f32) {
        self.pyro.focus(false);
        self.listening = false;
        self.last_spell = Some(spell);
        let melt = self.pace.melt_fraction * power * spell.melt();
        if self.pyro.visible() {
            self.release_held();
            self.pending_power.push((melt, spell));
            // Cast a little early: the flight stretches to land on time.
            let lead = pyro::CAST + self.flight_from(self.pyro.x) + LEAD_SLACK;
            if land_in > lead {
                self.held = Some(land_in - lead);
                self.land_in = Some(land_in);
                self.pyro.hold(true);
            } else {
                self.land_in = None;
                self.pyro.cast();
            }
        } else {
            let (x, y) = (self.mage.x + mage::WIDTH as f32 / 2.0, self.feet_y(self.mage.x) - 12.0);
            self.impact(x, y, melt, spell);
        }
    }

    /// Casts a held spell now (#252).
    fn release_held(&mut self) {
        if self.held.take().is_some() {
            self.pyro.hold(false);
            self.pyro.cast();
        }
    }

    /// How long a fireball released at `x` flies to the frost mage (s).
    fn flight_from(&self, x: f32) -> f32 {
        let tx = self.mage.x + mage::WIDTH as f32 / 2.0;
        0.5 + (tx - x).abs() / self.w as f32 * 0.6
    }

    /// The spell the fire mage cast for the last right answer.
    pub fn last_spell(&self) -> Option<Spell> {
        self.last_spell
    }

    /// A wrong answer: the fireball fizzles and the frost mage fires back.
    pub fn miss(&mut self) {
        self.pyro.focus(false);
        self.listening = false;
        self.pyro.fizzle();
        self.mage.start_throw(false);
    }

    /// A fireball's hit with nowhere it came from: it throws him away from
    /// where he faces.
    fn impact(&mut self, x: f32, y: f32, melt: f32, spell: Spell) {
        let ahead = self.mage.x + mage::WIDTH as f32 / 2.0 + self.mage.dir;
        let blow = mage::throw_by(spell, Form::Fireball).map(|t| (t, ahead));
        self.struck((x, y), spell, blow, |snow| fireball_melt(snow, x, melt));
    }

    /// The spell's hit: its sound, `melt` on the snow, then the flash and fire.
    /// `blow` is how it throws the frost mage, and the column it came from.
    fn struck(
        &mut self,
        (x, y): (f32, f32),
        spell: Spell,
        blow: Option<(Throw, f32)>,
        melt: impl FnOnce(&mut Snow) -> Vec<(f32, f32)>,
    ) {
        self.sound(Sound::Impact(spell));
        let melted = melt(&mut self.snow);
        self.steam(melted);
        self.burst(x, y, spell, blow);
    }

    /// Steam over the columns `Snow::melt` or `Snow::strike` sampled.
    fn steam(&mut self, columns: Vec<(f32, f32)>) {
        let gy = self.ground_y();
        for (px, hgt) in columns {
            let py = gy - hgt;
            for _ in 0..2 {
                let (vx, vy, life) =
                    (self.rng.range(-8.0, 8.0), self.rng.range(-35.0, -15.0), self.rng.range(0.6, 1.4));
                self.particles.push(Particle::new(Kind::Steam, px, py, vx, vy, life, hex(0xc9d3e8)));
            }
        }
    }

    /// The spell's hit as it shows: the flash, the fire thrown out and what
    /// the frost mage and the warrior make of it. The snow is not touched.
    fn burst(&mut self, x: f32, y: f32, spell: Spell, blow: Option<(Throw, f32)>) {
        self.flashes.push(Flash::new(x, y, spell.flash_radius()));
        for i in 0..20 * spell.radius() as usize {
            let a = self.rng.range(0.0, std::f32::consts::TAU);
            let sp = self.rng.range(20.0, 90.0);
            let col = hex([0xfff4b0, 0xffc13d, 0xff7a2a, 0xd93a2a][i % 4]);
            let life = self.rng.range(0.4, 1.0);
            self.particles.push(Particle::new(Kind::Ember, x, y, a.cos() * sp, a.sin() * sp, life, col));
        }
        self.spell_landed(x, blow);
    }

    /// What the fireball would melt (px of snow) if it hit `x` now with
    /// `melt` of the pile: what a spell of several strikes has to share.
    fn fireball_worth(&self, x: f32, melt: f32) -> f32 {
        let mut after = self.snow.clone();
        fireball_melt(&mut after, x, melt);
        self.snow.total() - after.total()
    }

    /// One frame of a meteor rain (#559). The first rock strikes when and
    /// where the fireball would be due, which fixes what they all share; from
    /// then on the last one, still to come, follows the frost mage.
    fn step_rain(&mut self, i: usize) {
        let him = self.mage.x + mage::WIDTH as f32 / 2.0;
        let chest = self.feet_of(hand::Who::Mage) - 12.0;
        let fb = &mut self.fireballs[i];
        let (t, spell, power, aimed, from) = (fb.age - fb.flight, fb.spell, fb.power, fb.to.0, fb.from.0);
        let Some(mut rain) = fb.rain.take() else { return };
        rain.enter(t, him, self.pace.walk_speed, &mut self.rain_rng);
        while let Some((rock, last)) = rain.strike(t) {
            let share = match rain.share {
                Some(share) => share,
                None => self.fireball_worth(aimed, power) / rain.rocks() as f32,
            };
            rain.share = Some(share);
            if let Some(at) = rain.landing(rock, (him, chest), |x| self.feet_y(x)) {
                self.rock_struck(at, spell, share, last.then_some(from));
            }
        }
        let fb = &mut self.fireballs[i];
        if t >= 0.0 {
            fb.to = (him, chest);
        }
        fb.rain = Some(rain);
    }

    /// A rock of the meteor rain strikes: its crater and its `share` of the
    /// melt (px). The last one (`last`: the column the rain came from) is the
    /// spell's hit on the frost mage; the others are a short knock, a small
    /// flash and a little steam and fire.
    fn rock_struck(&mut self, (x, y): (f32, f32), spell: Spell, share: f32, last: Option<f32>) {
        let (radius, depth) = meteor::crater(spell);
        self.sound(if last.is_some() { Sound::Impact(spell) } else { Sound::RockHit });
        let mut melted = self.snow.strike(x, radius, depth, share);
        if let Some(from) = last {
            self.steam(melted);
            self.burst(x, y, spell, mage::throw_by(spell, Form::MeteorRain).map(|t| (t, from)));
            return;
        }
        melted.retain(|(px, _)| (px - x).abs() <= radius);
        self.steam(melted);
        self.flashes.push(Flash::new(x, y, spell.flash_radius() * 0.5));
        for j in 0..5 + 2 * spell.radius() as usize {
            let col = hex([0xfff4b0, 0xffc13d, 0xff7a2a][j % 3]);
            let (vx, vy) = (self.rng.range(-22.0, 22.0), self.rng.range(-30.0, -8.0));
            self.particles.push(Particle::new(Kind::Ember, x, y, vx, vy, self.rng.range(0.2, 0.4), col));
        }
    }

    /// Seconds until the last rock of a meteor rain strikes (#559), 0 in the
    /// frame it does, or None when none is falling: the lesson keeps its
    /// result open by it.
    pub fn rain_left(&self) -> Option<f32> {
        let left = |fb: &Fireball| Some(fb.rain.as_ref()?.left(fb.age - fb.flight));
        self.fireballs.iter().filter_map(left).reduce(f32::max)
    }

    /// One frame of a spell flying in one of the new forms (#388): where it
    /// is, and the little fire it leaves on the way (drawn only).
    fn fly_form(&mut self, i: usize) {
        let fb = &self.fireballs[i];
        let (form, spell, from, to) = (fb.form, fb.spell, fb.from, fb.to);
        let k = (fb.age / fb.flight).min(1.0);
        let (x, y) = form.at(spell, from, to, k, |x| self.feet_y(x));
        self.fireballs[i].x = x;
        self.fireballs[i].y = y;
        let col = hex(*self.rng.pick(&[0xfff4b0, 0xffc13d, 0xff7a2a]));
        match form {
            Form::FlameWave => {
                if let Some(mut trench) = self.fireballs[i].trench.take() {
                    trench.advance(x, &mut self.snow);
                    self.fireballs[i].trench = Some(trench);
                }
                let (vx, vy) = (self.rng.range(-4.0, 4.0), self.rng.range(-14.0, -4.0));
                self.particles.push(Particle::new(Kind::Ember, x, y, vx, vy, wave::TRAIL_S, col));
            }
            Form::Phoenix if self.rng.chance(0.7) => {
                let (vx, vy) = (self.rng.range(-8.0, 8.0), self.rng.range(-6.0, 8.0));
                self.particles.push(Particle::new(Kind::Ember, x, y, vx, vy, 0.35, col));
            }
            Form::FirePillar if k < pillar::CRACK && self.rng.chance(0.3) => {
                let gx = to.0 + self.rng.range(-6.0, 6.0) * k;
                let gy = self.feet_y(gx);
                self.particles.push(Particle::new(Kind::Ember, gx, gy, 0.0, self.rng.range(-12.0, -4.0), 0.3, col));
            }
            _ => {}
        }
    }

    /// After a new form's hit (#388): a pillar leaves embers rising where it
    /// stood, a phoenix scatters into sparks. Gone within a second.
    fn form_landed(&mut self, fb: &Fireball) {
        let (n, column) = match fb.form {
            Form::FirePillar => (6 * fb.spell.radius() as usize, true),
            Form::Phoenix => (8, false),
            Form::Fireball | Form::FlameWave | Form::MeteorRain => return,
        };
        let ground = self.feet_y(fb.to.0);
        for i in 0..n {
            let col = hex([0xfff4b0, 0xffc13d, 0xff7a2a][i % 3]);
            let (x, y, vx, vy) = if column {
                let y = ground - self.rng.range(0.0, 10.0 + 6.0 * fb.spell.radius() as f32);
                (fb.to.0 + self.rng.range(-3.0, 3.0), y, self.rng.range(-5.0, 5.0), self.rng.range(-30.0, -10.0))
            } else {
                let a = self.rng.range(0.0, std::f32::consts::TAU);
                (fb.x, fb.y, a.cos() * 30.0, a.sin() * 30.0)
            };
            let life = self.rng.range(0.3, 0.8);
            self.particles.push(Particle::new(Kind::Ember, x, y, vx, vy, life, col));
        }
    }

    /// A spell on its way, in its form (#388).
    fn draw_spell(&self, c: &mut Canvas, fb: &Fireball) {
        let k = (fb.age / fb.flight).min(1.0);
        let dir = if fb.to.0 >= fb.from.0 { 1.0 } else { -1.0 };
        match fb.form {
            Form::Fireball => {
                let (r, x, y) = (fb.spell.radius(), fb.x.round() as i32, fb.y.round() as i32);
                c.glow(fb.x, fb.y, 3.0 * r as f32, 0.8, hex(0xff7a2a));
                c.rect(x - r, y - r, 2 * r, 2 * r, hex(0xffc13d));
                c.rect(x - r / 2, y - r / 2, r.max(1), r.max(1), hex(0xfff4b0));
            }
            Form::FirePillar => pillar::draw(c, fb.spell, fb.to.0, self.feet_y(fb.to.0), k, self.time),
            Form::Phoenix => {
                let before = fb.form.at(fb.spell, fb.from, fb.to, (k - 0.05).max(0.0), |x| self.feet_y(x));
                let (bx, by) = (before.0 - fb.x, before.1 - fb.y);
                let len = bx.hypot(by).max(0.01);
                phoenix::draw(c, fb.spell, (fb.x, fb.y), dir, (bx / len, by / len), self.time);
            }
            Form::FlameWave => wave::draw(c, fb.spell, (fb.x, fb.y), dir, self.time),
            Form::MeteorRain => {
                if let Some(rain) = &fb.rain {
                    rain.draw(c, fb.age - fb.flight, fb.to, |x| self.feet_y(x));
                }
            }
        }
    }

    /// What every landed spell does, a hit or a summon: if it was near the
    /// frost mage, its `blow` throws him (#598) or, with none, he staggers;
    /// and the warrior warms and strikes.
    fn spell_landed(&mut self, x: f32, blow: Option<(Throw, f32)>) {
        let mx = self.mage.x + mage::WIDTH as f32 / 2.0;
        if (mx - x).abs() < 30.0 {
            match blow {
                Some((throw, from)) => self.throw_mage(throw, from),
                None => self.mage.stagger(),
            }
        }
        self.warrior.warm_burst();
        let line = if self.finishing_strike() { T::WarriorFinish } else { T::WarriorWarm };
        self.warrior.say(line.get(self.native), 3.0);
    }

    /// A spell's `throw` sends the frost mage away from `from`, the column it
    /// came from (#598): he lands on his patrol, inside the row (#604), and goes
    /// straight up when there is no room behind him. Held by the magic hand
    /// or in a duel, he only staggers, as before.
    fn throw_mage(&mut self, throw: Throw, from: f32) {
        if self.lift_mage.is_some() || self.duel.on() {
            self.mage.stagger();
            return;
        }
        let (lo, hi) = self.row_span();
        let (min, max) = (lo + 2.0, hi - mage::WIDTH as f32 - 2.0);
        let x = self.mage.x;
        let center = x + mage::WIDTH as f32 / 2.0;
        let away = if center == from { -self.mage.dir } else { (center - from).signum() };
        let to = (x + away * throw.reach).min(max).max(min);
        // Already past an edge, he never flies toward the spell.
        let to = if (to - x) * away < 0.0 { x } else { to };
        self.mage.launch(throw, to);
    }

    /// Whether this cast of `spell` summons (#276), rolled as it is released:
    /// one in four, every cast on its own. Only snow to melt and room on
    /// screen are needed; the sun, the comet or the stun change nothing, since
    /// a summon melts no more than the fireball it replaces.
    fn summon_due(&mut self, spell: Spell) -> bool {
        let forced = std::mem::take(&mut self.force_summon);
        let room = self.embers.len() + spell.embers() <= MAX_SUMMONED;
        let roll = self.summon_rng.f32() < self.summon_odds;
        self.snow.total() > 1.0 && room && (forced || roll)
    }

    /// The form of this cast (#388), rolled as it is released: every cast on
    /// its own, unless `form_next` asked for one (then `true`).
    fn form_due(&mut self) -> (Form, bool) {
        let rolled = Form::roll(&mut self.form_rng, self.form_odds);
        match self.force_form.take() {
            Some(form) => (form, true),
            None => (rolled, false),
        }
    }

    /// The next cast takes `form`, and does not summon: for the README clip.
    pub fn form_next(&mut self, form: Form) {
        self.force_form = Some(form);
    }

    /// The next cast summons, if nothing is in the way: for the README clip.
    pub fn summon_next(&mut self) {
        self.force_summon = true;
    }

    /// A summon landed at (`x`, `y`): instead of melting `melt` of the snow at
    /// once, fire people run out and spend that much of it (#276). The glass
    /// thaws as for a hit, and the frost mage and the warrior react as to one.
    fn summon_landed(&mut self, x: f32, y: f32, melt: f32, spell: Spell) {
        self.sound(Sound::Summon(spell));
        let w = self.w as f32;
        let budget = melt.clamp(0.0, 1.0) * self.snow.total();
        // Thrown across the whole screen, one per slot, so they thaw patches everywhere.
        let area = (2.0, w - 3.0);
        let (spend, life) = (comet::SUMMON_SPEND_S, comet::SUMMON_LIFE);
        let people = comet::spawn_embers(x, area, 0.0, spell.embers(), budget, spend, life, w, &mut self.rng);
        self.embers.extend(people);
        self.flashes.push(Flash::new(x, y, spell.flash_radius() * 0.5));
        for i in 0..8 * spell.radius() as usize {
            let a = self.rng.range(std::f32::consts::PI, std::f32::consts::TAU);
            let sp = self.rng.range(20.0, 60.0);
            let col = hex([0xfff4b0, 0xffc13d, 0xff7a2a][i % 3]);
            let life = self.rng.range(0.3, 0.8);
            self.particles.push(Particle::new(Kind::Ember, x, y, a.cos() * sp, a.sin() * sp, life, col));
        }
        self.spell_landed(x, None);
    }

    /// A right answer reached the warrior: he finishes the nearest mob within
    /// `FINISH_REACH`, whatever hp it had left (#113); when the nearest mob is
    /// out of reach, a bat (#118) or anything still coming (#385), he shoots
    /// it and the arrow kills it. The snow is untouched.
    fn finishing_strike(&mut self) -> bool {
        if self.lift_warrior.is_some() || self.warrior.act == warrior::Act::Frozen {
            return false;
        }
        let wc = self.warrior.x + warrior::WIDTH as f32 / 2.0;
        let nearest = self
            .mobs
            .iter()
            .filter(|m| m.fighting())
            .min_by(|a, b| (a.center() - wc).abs().total_cmp(&(b.center() - wc).abs()));
        if let Some(m) = nearest
            && (m.center() - wc).abs() > FINISH_REACH
            && (0.0..=self.w as f32).contains(&m.center())
        {
            let at = m.center();
            if self.shot.is_some_and(|(_, a)| a == Aim::Owl)
                && let Some(o) = &mut self.owl
            {
                o.shot_at = false; // the lesson's arrow took the bow: the owl can be shot again (#424)
            }
            self.warrior.shoot(at);
            self.shot = Some((at, Aim::Mob { lethal: true }));
            return true;
        }
        let Some(m) = self
            .mobs
            .iter_mut()
            .filter(|m| m.fighting() && (m.center() - wc).abs() <= FINISH_REACH)
            .min_by(|a, b| (a.center() - wc).abs().total_cmp(&(b.center() - wc).abs()))
        else {
            return false;
        };
        m.hp = 1;
        m.hit(wc);
        let mc = m.center();
        self.warrior.finish(mc);
        self.sound(Sound::Swing);
        let y = self.feet_y(mc) - 6.0;
        for i in 0..24 {
            let (vx, vy) = (self.rng.range(-35.0, 35.0), self.rng.range(-60.0, -15.0));
            let col = hex([0xffffff, 0x9be8ff, 0xfff4b0, 0xffc13d][i % 4]);
            self.particles.push(Particle::new(Kind::Ember, mc, y, vx, vy, 0.9, col));
        }
        true
    }

    /// Combo reward: the sun shines for a while, melting a big chunk (never
    /// all of it) and stunning the frost mage.
    pub fn sun(&mut self) {
        self.suns += 1;
        self.sun_t = SUN_SECONDS;
        self.stun_t = SUN_SECONDS * 2.5;
        self.snow.melt(SUN_MELT);
        if self.weather.is_none() {
            self.mage.say(T::MageSun.get(self.native), 3.0);
            self.warrior.say(T::WarriorSun.get(self.native), 3.0);
        }
    }

    /// How many suns this screen has had.
    pub fn suns(&self) -> u32 {
        self.suns
    }

    /// A weather-only screen shines with each new sun of the primary (#188),
    /// given its count every frame. The first count only sets where it
    /// starts, so a monitor plugged in later gets no sun that is already over.
    pub fn follow_suns(&mut self, primary: u32) {
        if self.suns_seen.is_some_and(|seen| primary > seen) {
            self.sun();
        }
        self.suns_seen = Some(primary);
    }

    pub fn sun_active(&self) -> bool {
        self.sun_t > 0.0
    }

    /// The bigger combo reward (#114): a comet falls on the frost mage (#135),
    /// melts its share on impact and leaves fire creatures that run around
    /// melting snow. The frost mage is stunned as long as with the sun.
    pub fn comet(&mut self) {
        let mx = self.mage.x + mage::WIDTH as f32 / 2.0;
        self.comet = Some(Comet::new(mx, self.w as f32));
        self.stun_t = SUN_SECONDS * 2.5;
        self.mage.say(T::MageComet.get(self.native), 3.0);
    }

    pub fn comet_active(&self) -> bool {
        self.comet.is_some()
    }

    /// Each fire person that touched the snow is heard (#560), whatever threw
    /// it. Like the spell's own sound, never while the mic is open.
    fn ember_sounds(&mut self, landed: usize) {
        for _ in 0..landed {
            self.sound(Sound::EmberLand);
        }
    }

    fn comet_landed(&mut self, x: f32) {
        self.sound(Sound::Comet);
        let y = self.feet_y(x) - 2.0;
        for i in 0..60 {
            let a = self.rng.range(std::f32::consts::PI, std::f32::consts::TAU);
            let sp = self.rng.range(30.0, 110.0);
            let col = hex([0xffffff, 0xfff4b0, 0xffc13d, 0xff7a2a, 0xd93a2a][i % 5]);
            let life = self.rng.range(0.5, 1.3);
            self.particles.push(Particle::new(Kind::Ember, x, y, a.cos() * sp, a.sin() * sp, life, col));
        }
        // Burning debris thrown to both sides, a little ahead of the comet (#172).
        let travel = self.comet.as_ref().map_or(0.0, Comet::travel);
        let w = self.w as f32;
        for i in 0..self.rng.range(24.0, 31.0) as usize {
            let vx = self.rng.range(-0.45, 0.45) * w + 0.15 * w * travel;
            let (vy, life) = (self.rng.range(-130.0, -60.0), self.rng.range(1.5, 2.5));
            let col = hex([0xfff4b0, 0xffc13d, 0xff7a2a][i % 3]);
            self.particles.push(Particle::new(Kind::Debris, x, y - 1.0, vx, vy, life, col));
        }
        for _ in 0..16 {
            let px = x + self.rng.range(-24.0, 24.0);
            let (vx, vy, life) = (self.rng.range(-8.0, 8.0), self.rng.range(-40.0, -15.0), self.rng.range(0.8, 1.6));
            self.particles.push(Particle::new(Kind::Steam, px, y, vx, vy, life, hex(0xc9d3e8)));
        }
        let him = self.mage.x + mage::WIDTH as f32 / 2.0;
        self.throw_mage(mage::COMET_LAUNCH, him - travel);
        self.warrior.say(T::WarriorComet.get(self.native), 3.0);
    }

    /// The learner's own language: the actors' lines and the HUD follow it.
    pub fn set_native(&mut self, native: Native) {
        self.native = native;
        self.hud.native = native;
    }

    pub fn native(&self) -> Native {
        self.native
    }

    pub fn mage_say(&mut self, text: impl Into<String>, seconds: f32) {
        self.mage.say(text, seconds);
    }

    /// A phrase just became known (#119): the fire mage flares and the warrior
    /// cheers. Only a show: nothing melts.
    pub fn learned(&mut self) {
        self.pyro.flare();
        self.warrior.cheer();
        self.learned += 1;
    }

    /// Phrases that became known while the app ran.
    pub fn learned_count(&self) -> u32 {
        self.learned
    }

    /// The nudge when the learner has been away (#117). On a deep pile
    /// (`owl::PILE_LEVEL`) the frost mage rides a snowboard down it and
    /// taunts in two bubbles, the second naming `study`, the language being
    /// learned; otherwise his usual taunt. Only a show: no snow moves.
    pub fn idle_nudge(&mut self, study: &str) {
        let n = self.native;
        if self.pile_level() < owl::PILE_LEVEL || self.mage.busy() || self.lift_mage.is_some() {
            self.ambient_say(hand::Who::Mage, T::MageIdle.get(n), 4.0);
            return;
        }
        let center = self.mage.x + mage::WIDTH as f32 / 2.0;
        let (left, right) = (self.snow.height_at(center - BOARD_LOOK), self.snow.height_at(center + BOARD_LOOK));
        let dir = match left - right {
            d if d.abs() < 1.0 => self.mage.dir,
            d => d.signum(), // toward the lower side
        };
        self.mage.board(dir);
        if self.mage.act == mage::Act::Board {
            self.mage_run = Some(slide::Run::new(dir, slide::V_BOARD, self.snow.height_at(center)));
            self.ambient_sound(Sound::Slide);
        }
        let go_study = T::MageGoStudy.fill(n, &[&study]);
        self.ambient_say(hand::Who::Mage, T::MageSnowboard.get(n), mage::BOARD_S * 0.6);
        if self.may_say(&go_study) {
            self.mage.say_next_ambient(go_study, 3.5);
        }
    }

    /// How long the learner has been away from mouse and keyboard (#260).
    /// A drop means they are back: lines the characters said on their own go
    /// at once, and a friend rising now stays silent.
    pub fn set_away(&mut self, away: Option<f32>) {
        if let (Some(before), Some(now)) = (self.away, away)
            && now < before
        {
            self.warrior.hush_ambient();
            self.mage.hush_ambient();
            for f in &mut self.friends {
                f.quiet = true;
            }
        }
        self.away = away;
    }

    /// Whether a line the characters say on their own may show now (#260):
    /// always while practicing or when the desktop can't tell; otherwise one
    /// line after `SHORT_BUBBLE_AWAY`, longer ones after `LONG_BUBBLE_AWAY`.
    fn may_say(&self, text: &str) -> bool {
        let Some(away) = self.away.filter(|_| !self.practicing) else {
            return true;
        };
        let lines = warrior::bubble_lines(text, self.w);
        away >= if lines <= 1 { SHORT_BUBBLE_AWAY } else { LONG_BUBBLE_AWAY }
    }

    /// A line `who` says on their own, not in reply to the learner: shown
    /// only when `may_say` allows (#260).
    pub fn ambient_say(&mut self, who: hand::Who, text: impl Into<String>, seconds: f32) {
        let text = text.into();
        if !self.may_say(&text) {
            return;
        }
        match who {
            hand::Who::Mage => self.mage.say_ambient(text, seconds),
            hand::Who::Warrior => self.warrior.say_ambient(text, seconds),
        }
    }

    pub fn mage_bubble(&self) -> Option<&str> {
        self.mage.bubble.as_ref().map(|b| b.text.as_str())
    }

    /// Window-mode click at art coordinates. Pure fun: nothing here melts snow
    /// for free — that stays the job of speaking.
    pub fn poke(&mut self, x: f32, y: f32) -> Poke {
        let hit = |ox: f32, oy_feet: f32, w: i32, h: i32| {
            x >= ox - 2.0 && x <= ox + w as f32 + 2.0 && y >= oy_feet - h as f32 - 2.0 && y <= oy_feet + 2.0
        };
        if self.orb_at(x, y) {
            return Poke::Orb;
        }
        let mx = self.mage.x;
        if hit(mx, self.feet_y(mx + 8.0), mage::WIDTH, mage::HEIGHT + 6) {
            self.pokes += 1;
            let lines = Lines::MagePoked.get(self.native);
            let line = lines[self.pokes as usize % lines.len()];
            self.mage.say(line, 2.0);
            self.mage.start_throw(self.pokes % 3 == 0);
            return Poke::Mage;
        }
        let wx = self.warrior.x;
        if hit(wx, self.feet_y(wx + 6.0), warrior::WIDTH, warrior::HEIGHT + 6) {
            if self.warrior.act != warrior::Act::Frozen {
                let tip = if self.tips.is_empty() {
                    T::WarriorHello.get(self.native).to_string()
                } else {
                    self.rng.pick(&self.tips).clone()
                };
                self.warrior.say(tip, 6.0);
            }
            return Poke::Warrior;
        }
        let ground = self.ground_y();
        if let Some(fire) = self.fires.iter_mut().find(|f| (f.x - x).abs() < 8.0 && (ground - y) < 40.0) {
            fire.life = (fire.life + 5.0).min(fire::LIFETIME);
            let fx = fire.x;
            for _ in 0..12 {
                let (vx, vy) = (self.rng.range(-20.0, 20.0), self.rng.range(-60.0, -20.0));
                self.particles.push(Particle::new(Kind::Ember, fx, y, vx, vy, 0.8, hex(0xffc13d)));
            }
            return Poke::Fire;
        }
        let friend_hit = self.friends.iter().position(|f| {
            let fy = self.ground_y() - self.snow.height_at(f.x + f.kind.width() as f32 / 2.0);
            x >= f.x && x <= f.x + f.kind.width() as f32 && y >= fy - f.kind.height() as f32 && y <= fy
        });
        if let Some(i) = friend_hit {
            let f = self.friends.remove(i);
            self.burst_snow(f.x + f.kind.width() as f32 / 2.0, 20);
            return Poke::Friend;
        }
        if y >= self.feet_y(x) - 1.0 {
            for _ in 0..8 {
                let (vx, vy) = (self.rng.range(-30.0, 30.0), self.rng.range(-50.0, -15.0));
                self.particles.push(Particle::new(Kind::Shard, x, y, vx, vy, 0.8, hex(0xffffff)));
            }
            return Poke::Snow;
        }
        Poke::Nothing
    }

    pub fn step(&mut self, dt: f32) {
        if let Some(target) = self.weather {
            self.step_weather(dt, target);
            return;
        }
        self.time += dt;
        self.hud.step(dt);
        self.vortex = self.vortex.step(dt);
        if self.vortex != vortex::Phase::Open {
            return; // the world is frozen inside the black hole
        }
        self.step_orb(dt);
        let (w, h) = (self.w as f32, self.h as f32);

        self.sun_t = (self.sun_t - dt).max(0.0);
        self.stun_t = (self.stun_t - dt).max(0.0);
        if self.sun_t > 0.0 {
            self.snow.melt(SUN_RATE * dt);
        }
        let mage_x = self.mage.x + mage::WIDTH as f32 / 2.0;
        if let Some(comet) = &mut self.comet {
            comet.aim(mage_x);
            let landed = comet.step(dt, &mut self.snow, w, &mut self.rng);
            let touched = comet.landings();
            if comet.done() {
                self.comet = None;
            }
            if let Some(hit) = landed {
                self.comet_landed(hit.x);
            }
            self.ember_sounds(touched);
        }
        let touched = comet::step_embers(&mut self.embers, dt, &mut self.snow, w, &mut self.rng);
        self.ember_sounds(touched);
        if !self.practicing && !self.paused && self.stun_t <= 0.0 {
            self.next_throw -= dt;
            if self.next_throw <= 0.0 && self.duel.on() {
                self.throw_held += dt;
            }
            self.next_summon -= dt;
            self.next_icicles -= dt;
            self.next_mobs -= dt;
            self.next_owl -= dt;
            if self.next_mobs <= 0.0 && !self.duel.on() {
                self.spawn_mobs();
                self.next_mobs = self.pace.mobs_every * self.rng.range(0.8, 1.2);
            }
            if self.next_owl <= 0.0 && !self.mage.busy() && self.owl_ready() {
                self.cast_skill(Skill::Owl);
                self.next_owl = owl::EVERY * self.rng.range(0.8, 1.2);
            } else if self.next_icicles <= 0.0 && !self.mage.busy() {
                self.cast_skill(Skill::IcicleRain);
                self.next_icicles = self.pace.icicles_every * self.rng.range(0.8, 1.2);
            } else if self.next_summon <= 0.0 && !self.mage.busy() {
                self.cast_skill(Skill::Friend);
                self.next_summon = self.pace.summon_every * self.rng.range(0.8, 1.2);
            } else if self.next_throw <= 0.0 && !self.mage.busy() {
                self.throws += 1;
                self.mage.start_throw(self.throws % 4 == 0);
                self.next_throw =
                    self.pace.throw_every * self.rng.range(0.8, 1.2) - std::mem::take(&mut self.throw_held);
            }
        }

        self.step_lifts(dt);
        self.step_duel(dt);

        // Mage.
        let roll = self.rng.f32();
        let mage_was_at = self.mage.x;
        let mage_event = if self.lift_mage.is_some() || self.duel.on() {
            self.mage.tick_bubble(dt);
            None
        } else {
            // His patrol is the whole row of monitors (#604).
            let (lo, hi) = self.row_span();
            self.mage.step(dt, self.pace.walk_speed, lo + 2.0, hi - mage::WIDTH as f32 - 2.0, roll)
        };
        match mage_event {
            Some(mage::Event::Release { x, y }) => {
                let feet = self.feet_of(hand::Who::Mage); // in the air too (#660)
                let (hx, hy) = (x, feet + y);
                let n = if self.mage.volley { 3 } else { 1 };
                for i in 0..n {
                    let tx = self.pick_landing(hx);
                    let ty = self.feet_y(tx);
                    let flight = 0.6 + (tx - hx).abs() / w * 0.9 + i as f32 * 0.12;
                    self.cubes.push(Cube::aimed(hx, hy - 4.0, tx, ty, flight, GRAVITY));
                }
            }
            Some(mage::Event::Summoned) if self.skill == Skill::IcicleRain => {
                let n = (w / 18.0).clamp(8.0, 40.0) as usize;
                for _ in 0..n {
                    let x = self.rng.range(2.0, w - 6.0);
                    let delay = self.rng.range(0.4, 1.8);
                    self.icicles.push(Icicle::new(x, delay));
                }
            }
            Some(mage::Event::Summoned) if self.skill == Skill::Owl && self.owl_ready() => {
                let from_left = self.rng.chance(0.5);
                let y = self.rng.range(h * OWL_FLIES.0, h * OWL_FLIES.1);
                self.owl = Some(owl::Owl::new(from_left, w, y));
            }
            // The pile rose to its flight (or melted) mid-summon: the owl stays away.
            Some(mage::Event::Summoned) if self.skill == Skill::Owl => {}
            Some(mage::Event::Summoned) => {
                let kind = if self.rng.chance(0.5) { friends::Kind::Snowman } else { friends::Kind::Penguin };
                let x = self.rng.range(w * 0.1, w * 0.9 - kind.width() as f32);
                let mut friend = Friend::new(kind, x);
                friend.quiet = !self.may_say(kind.shout());
                self.friends.push(friend);
                self.burst_snow(x + kind.width() as f32 / 2.0, 14);
            }
            None => {}
        }
        let boarding = self.mage.act == mage::Act::Board;
        let can = self.lift_mage.is_none() && self.mage.may_ride(self.mage_run.is_some());
        // A run moves him on its own: his walk this frame does not count.
        let from = if self.mage_run.is_some() { mage_was_at } else { self.mage.x };
        let ride =
            if boarding && self.mage_run.is_none() { Ride::Walk } else { self.ride(hand::Who::Mage, can, from, dt) };
        if let Ride::At(x) = ride {
            self.mage.x = x;
            self.mage.dir = self.mage_run.map_or(self.mage.dir, |r| r.dir);
            // Only when nobody talks: two bubbles at once overlap.
            if !boarding && !self.mage.sliding && self.mage.bubble.is_none() && self.warrior.bubble.is_none() {
                self.ambient_say(hand::Who::Mage, T::MageSlide.get(self.native), 2.0);
            }
        } else if boarding {
            self.mage.land();
        }
        self.mage.sliding = !boarding && matches!(ride, Ride::At(_));
        let charge = self.mage.charge_level();
        if charge > 0.0 && self.rng.chance(0.8) {
            let feet = self.feet_y(self.mage.x + mage::WIDTH as f32 / 2.0) - self.air_of(hand::Who::Mage);
            let (hx, hy) = self.mage.hand(feet);
            let (a, r) = (self.rng.range(0.0, std::f32::consts::TAU), self.rng.range(8.0, 12.0) + charge * 3.0);
            let col = if self.rng.chance(0.5) { hex(0xffffff) } else { hex(0x9be8ff) };
            let (px, py) = (hx + a.cos() * r, hy - 4.0 + a.sin() * r);
            self.particles.push(Particle::new(
                Kind::Spark,
                px,
                py,
                -a.cos() * r / 0.25,
                -a.sin() * r / 0.25,
                0.25,
                col,
            ));
        }

        // Fire mage and his fireballs.
        if let Some(t) = &mut self.land_in {
            *t -= dt;
        }
        if let Some(t) = &mut self.held {
            *t -= dt;
            if *t <= 0.0 {
                self.release_held();
            }
        }
        let pyro_feet = self.feet_y(self.pyro.x + mage::WIDTH as f32 / 2.0);
        if let Some(pyro::Event::Release { x, y }) = self.pyro.step(dt, pyro_feet) {
            let (power, spell) = if self.pending_power.is_empty() {
                (self.pace.melt_fraction, Spell::Fireball)
            } else {
                self.pending_power.remove(0)
            };
            let tx = self.mage.x + mage::WIDTH as f32 / 2.0;
            let ty = self.feet_y(tx) - 12.0;
            // A held spell lands when it was due, never faster than its own flight.
            let flight = self.flight_from(x).max(self.land_in.take().unwrap_or(0.0));
            // Its form, and fireball or summon, are decided as the spell leaves his hands (#276, #388).
            let (form, forced) = self.form_due();
            let summon = self.summon_due(spell) && !forced;
            let form = if summon { Form::Fireball } else { form };
            let g = 60.0;
            self.fireballs.push(Fireball {
                x,
                y,
                vx: (tx - x) / flight,
                vy: (ty - y - 0.5 * g * flight * flight) / flight,
                age: 0.0,
                flight,
                power,
                spell,
                summon,
                form,
                from: (x, y),
                to: (tx, ty),
                rain: (form == Form::MeteorRain).then(|| meteor::Rain::new(spell, x, tx, self.w as f32)),
                trench: (form == Form::FlameWave)
                    .then(|| wave::Trench::new(x, tx, self.fireball_worth(tx, power), &self.snow)),
            });
        }
        let mut hits = Vec::new();
        for i in 0..self.fireballs.len() {
            let fb = &mut self.fireballs[i];
            fb.age += dt;
            // A rain stays a frame after its last rock, for `rain_left` to say 0.
            let over = fb.rain.as_ref().map_or(fb.age >= fb.flight, meteor::Rain::over);
            if fb.form == Form::Fireball {
                fb.x += fb.vx * dt;
                fb.vy += 60.0 * dt;
                fb.y += fb.vy * dt;
                if self.rng.chance(0.9) {
                    let col = hex(*self.rng.pick(&[0xfff4b0, 0xffc13d, 0xff7a2a]));
                    let (vx, vy) = (self.rng.range(-10.0, 10.0), self.rng.range(-20.0, 5.0));
                    self.particles.push(Particle::new(Kind::Ember, fb.x, fb.y, vx, vy, 0.4, col));
                }
            } else if fb.rain.is_some() {
                self.step_rain(i);
            } else {
                self.fly_form(i);
            }
            if over {
                hits.push(i);
            }
        }
        for i in hits.into_iter().rev() {
            let fb = self.fireballs.remove(i);
            if fb.rain.is_some() {
                continue; // every rock already struck
            }
            if fb.summon {
                self.summon_landed(fb.x, fb.y, fb.power, fb.spell);
            } else if let Some(trench) = &fb.trench {
                // The path already melted its share (#561): the hit takes the rest.
                let (x, rest) = (fb.x, trench.rest());
                let blow = mage::throw_by(fb.spell, fb.form).map(|t| (t, fb.from.0));
                self.struck((fb.x, fb.y), fb.spell, blow, |snow| snow.strike(x, HIT_RADIUS, HIT_CRATER, rest));
                self.form_landed(&fb);
            } else {
                let (x, melt) = (fb.x, fb.power);
                let blow = mage::throw_by(fb.spell, fb.form).map(|t| (t, fb.from.0));
                self.struck((fb.x, fb.y), fb.spell, blow, |snow| fireball_melt(snow, x, melt));
                self.form_landed(&fb);
            }
        }

        // The ice owl and its snowballs (no new ones while you practice).
        if let Some(o) = &mut self.owl {
            let drop = o.step(dt, w);
            if let Some(at) = drop.filter(|_| !self.practicing && self.snowballs.len() < owl::MAX_SNOWBALLS) {
                self.snowballs.push(owl::Snowball::new(at, o.dir));
            }
            if o.gone(w) {
                self.owl = None;
            }
        }
        let mut i = 0;
        while i < self.snowballs.len() {
            let b = &mut self.snowballs[i];
            b.step(dt);
            let (x, y) = (b.x, b.y);
            if y >= self.feet_y(x) - 1.0 || !(-4.0..w + 4.0).contains(&x) {
                self.snowballs.swap_remove(i);
                self.shatter_small(x, y, ice::pixels(owl::SNOWBALL));
            } else {
                i += 1;
            }
        }

        // Icicle rain.
        let mut fallen = Vec::new();
        for (i, ic) in self.icicles.iter_mut().enumerate() {
            ic.step(dt);
            let (tx, ty) = ic.tip();
            if ty >= ground_at(&self.snow, self.transparent, self.h, tx) - 1.0 || ty > h + 10.0 {
                fallen.push(i);
            }
        }
        for i in fallen.into_iter().rev() {
            let ic = self.icicles.remove(i);
            let (x, y) = ic.tip();
            self.shatter_small(x, y, ice::pixels(ice::ICICLE));
        }

        // Cubes in flight.
        let mut landed = Vec::new();
        let ground = self.ground_y();
        for (i, cube) in self.cubes.iter_mut().enumerate() {
            cube.step(dt);
            if self.rng.chance(0.35) {
                let (vx, vy) = (self.rng.range(-6.0, 6.0), self.rng.range(4.0, 14.0));
                self.particles.push(Particle::new(Kind::Spark, cube.x, cube.y, vx, vy, 0.4, hex(0xbff3ff)));
            }
            let surface = ground - self.snow.height_at(cube.x);
            if (cube.age > 0.1 && cube.vy > 0.0 && cube.y >= surface - 1.0)
                || cube.x < -10.0
                || cube.x > w + 10.0
                || cube.y > h + 10.0
            {
                landed.push(i);
            }
        }
        for i in landed.into_iter().rev() {
            let cube = self.cubes.remove(i);
            self.shatter(cube.x, cube.y);
        }

        // Friends.
        let gy = self.ground_y();
        let mut bursts = Vec::new();
        for f in &mut self.friends {
            let feet = gy - self.snow.height_at(f.x + f.kind.width() as f32 / 2.0);
            if let Some(friends::Event::Burst { x, y }) = f.step(dt, feet) {
                bursts.push((x, y));
            }
        }
        self.friends.retain(Friend::alive);
        for (x, y) in bursts {
            self.frost_burst(x, y);
        }

        // Fires.
        for fire in &mut self.fires {
            fire.life -= dt;
            self.snow.hollow(fire.x, 14.0, 3.0 * fire.strength(), dt);
        }
        self.fires.retain(Fire::alive);
        for i in 0..self.fires.len() {
            if self.rng.chance(0.3) {
                let fx = self.fires[i].x + self.rng.range(-3.0, 3.0);
                let fy = self.feet_y(fx) - 4.0;
                let (vx, vy) = (self.rng.range(-6.0, 6.0), self.rng.range(-30.0, -15.0));
                let col = hex(*self.rng.pick(&[0xfff4b0, 0xffc13d, 0xff7a2a]));
                self.particles.push(Particle::new(Kind::Ember, fx, fy, vx, vy, 0.7, col));
            }
        }

        // Warrior.
        let freeze = self.freeze_level();
        let wx = self.warrior.x + warrior::WIDTH as f32 / 2.0;
        let near_fire = self.fires.iter().any(|f| (f.x - wx).abs() < fire::WARM_RADIUS);
        // The run first, then the campfire (#477).
        if self.warrior.warmth < 0.45
            && !near_fire
            && self.fires.len() < 2
            && self.warrior.act == warrior::Act::Wander
            && self.warrior_run.is_none()
        {
            self.warrior.start_building();
            self.ambient_say(hand::Who::Warrior, T::WarriorFire.get(self.native), 3.0);
        }
        let roll = self.rng.f32();
        let wc = self.warrior.x + warrior::WIDTH as f32 / 2.0;
        self.warrior.foe = if self.warrior.act == warrior::Act::Frozen {
            None
        } else {
            self.mobs
                .iter()
                .filter(|m| m.fighting() && (m.center() - wc).abs() < 110.0)
                .min_by(|a, b| (a.center() - wc).abs().total_cmp(&(b.center() - wc).abs()))
                .map(Mob::center)
        };
        self.open_fire();
        let warrior_was_at = self.warrior.x;
        let warrior_event = if self.lift_warrior.is_some() {
            self.warrior.tick_bubble(dt);
            None
        } else if self.duel.on() {
            self.warrior.hold(dt, freeze);
            None
        } else {
            self.warrior.step(dt, freeze, near_fire, 4.0, w - warrior::WIDTH as f32 - 4.0, roll)
        };
        match warrior_event {
            Some(warrior::Event::FireLit { x }) => self.fires.push(Fire::new(x.clamp(6.0, w - 6.0))),
            Some(warrior::Event::Strike { x }) => self.strike(x),
            Some(warrior::Event::Shoot { x, y }) => self.loose(x, y),
            None => {}
        }
        let can = self.lift_warrior.is_none() && self.warrior.act == warrior::Act::Wander;
        // A run moves him on its own: his walk this frame does not count.
        let from = if self.warrior_run.is_some() { warrior_was_at } else { self.warrior.x };
        let ride = self.ride(hand::Who::Warrior, can, from, dt);
        match ride {
            Ride::At(x) => {
                self.warrior.x = x;
                self.warrior.dir = self.warrior_run.map_or(self.warrior.dir, |r| r.dir);
                if !self.warrior.sliding && self.warrior.bubble.is_none() && self.mage.bubble.is_none() {
                    self.ambient_say(hand::Who::Warrior, T::WarriorSlide.get(self.native), 2.0);
                }
            }
            // A fast ending, or a crash into the edge, is a fall now and then.
            Ride::Ended(end) if end.fast && self.rng.chance(TUMBLE_CHANCE) => {
                self.warrior.tumble();
                self.ambient_sound(Sound::Tumble);
            }
            _ => {}
        }
        self.warrior.sliding = matches!(ride, Ride::At(_));
        self.warrior.run_speed = self.warrior_run.map_or(0.0, |r| r.speed());
        let wc = self.warrior.x + warrior::WIDTH as f32 / 2.0;
        let frozen = self.warrior.act == warrior::Act::Frozen;
        let mut bites = 0;
        let ground = mobs::Ground { snow: &self.snow, ice_line: self.h as f32 * ICE_LINE, view: view_scale(self.h) };
        for m in &mut self.mobs {
            if let Some(mobs::Event::Bite) = m.step(dt, (!frozen).then_some(wc), &ground) {
                bites += 1;
            }
        }
        mobs::separate(&mut self.mobs, dt);
        self.fly_arrows(dt);
        let w = self.w as f32;
        self.mobs.retain(|m| m.present() && !m.out(w));
        if bites > 0 {
            self.warrior.warmth = (self.warrior.warmth - 0.06 * bites as f32).max(0.01);
            if self.rng.chance(0.4) {
                self.ambient_say(hand::Who::Warrior, T::WarriorCold.get(self.native), 1.2);
            }
        }
        self.next_tip -= dt;
        if self.next_tip <= 0.0
            && !self.practicing
            && !self.duel.hushes()
            && self.warrior.bubble.is_none()
            && self.warrior.act != warrior::Act::Frozen
        {
            if let Some(tip) = (!self.tips.is_empty()).then(|| self.rng.pick(&self.tips).clone()) {
                self.ambient_say(hand::Who::Warrior, tip, 6.0);
            }
            self.next_tip = self.rng.range(35.0, 80.0);
        }

        self.limit_the_peaks();
        // A finer scene has more columns to spread a drift over: settling
        // view² times as often keeps its piles the shape they are at 480x270 (#181).
        for _ in 0..settles(self.h) {
            self.snow.settle();
        }

        self.step_particles(dt);
        for f in &mut self.flashes {
            f.step(dt);
        }
        self.flashes.retain(Flash::alive);
        self.particles.truncate(4000);

        // The sky holds its snow while you practice, like the mage his cubes,
        // and under the sun, which melts what is still in the air (#171).
        let held = self.practicing || self.paused || self.sun_t > 0.0;
        let target = if held { 0 } else { snowfall(self.pool, self.pace.snowfall) };
        if self.sun_t > 0.0 {
            self.melt_flakes_in_the_sun();
        }
        let _settled = self.fall_flakes(dt, target);
        #[cfg(test)]
        {
            self.laid.0 += _settled as f32;
        }
    }

    /// Weather-only step, as a full scene fills: the pile rises toward the
    /// height `target` stands for (`mean_at`).
    fn step_weather(&mut self, dt: f32, target: f32) {
        self.time += dt;
        // Paused on the main monitor: this screen's snow is in the black hole too.
        self.vortex = self.vortex.step(dt);
        if self.vortex != vortex::Phase::Open {
            return;
        }
        // Under the primary's sun (#188): melting, no snow falls or piles up.
        self.sun_t = (self.sun_t - dt).max(0.0);
        let sunny = self.sun_t > 0.0;
        if sunny {
            self.snow.melt(SUN_RATE * dt);
            self.melt_flakes_in_the_sun();
        }
        let k = (WEATHER_FOLLOW * dt).min(1.0);
        let w = self.w as f32;
        let pile_want = self.mean_at(target);
        let pile = self.snow.mean();
        if pile < pile_want && !sunny {
            let x = self.rng.range(0.0, w);
            self.snow.deposit(x, (pile_want - pile) * k * w, CUBE_SPREAD);
        } else if pile > 0.0 {
            self.snow.melt((1.0 - pile_want / pile) * k);
        }
        self.limit_the_peaks();
        for _ in 0..settles(self.h) / 2 {
            self.snow.settle();
        }
        let target = if sunny { 0 } else { snowfall(self.pool, self.pace.snowfall) };
        self.fall_flakes(dt, target);
        // The steam of the flakes the sun melted.
        let (ground, snow) = (self.ground_y(), &self.snow);
        for p in &mut self.particles {
            p.step(dt, |x| ground - snow.height_at(x));
        }
        self.particles.retain(Particle::alive);
    }

    /// Under the sun each flake still in the air melts into a puff of steam,
    /// each at its own moment within `SUN_FLAKE_S` of the sun coming out.
    fn melt_flakes_in_the_sun(&mut self) {
        let shone = SUN_SECONDS - self.sun_t;
        for (i, f) in self.flakes.iter_mut().enumerate() {
            if !f.falling || rng::hash01(i as i32, 171) * SUN_FLAKE_S > shone {
                continue;
            }
            let (vx, vy, life) = (self.rng.range(-4.0, 4.0), self.rng.range(-12.0, -5.0), self.rng.range(0.4, 0.8));
            self.particles.push(Particle::new(Kind::Steam, f.x, f.y, vx, vy, life, hex(0xc9d3e8)));
            f.falling = false;
            f.y = -1.0;
        }
    }

    /// Moves the snowfall with `target` flakes of the pool in the air. New
    /// ones enter at the top; surplus ones stop only once they land, so the
    /// snowfall thickens and thins without flakes popping in or out mid-air.
    /// Every flake that lands on the pile stays as one pixel of snow (one
    /// height per column, so thousands of grains cost nothing); nothing sticks
    /// to the sides of the screen (#488). Returns how many settled.
    fn fall_flakes(&mut self, dt: f32, target: usize) -> usize {
        let w = self.w as f32;
        let (transparent, time, h) = (self.transparent, self.time, self.h);
        let gust = wind(time, WIND, GUST);
        // As fast on screen at any `pixel_scale` (#181).
        let view = view_scale(h);
        let keep = self.landing_share() * flake_worth(h, &self.pace);
        // Under the sun nothing that lands stays (#171).
        let sunny = self.sun_t > 0.0;
        let snow = &mut self.snow;
        let spawn_x = |f: &Flake| (f.phase * 997.0 + time * 31.0).rem_euclid(w).clamp(1.0, (w - 2.0).max(1.0));
        let mut settled = 0;
        for (i, f) in self.flakes.iter_mut().enumerate() {
            if !f.falling {
                if i >= target {
                    continue;
                }
                f.falling = true;
                f.y = -1.0;
                f.x = spawn_x(f);
            }
            f.y += f.speed * view * dt;
            f.x += ((time * 1.3 + f.phase).sin() * 3.0 + gust) * view * dt;
            // The snowfield goes on past the screen (#183): blown off one side,
            // a flake comes back in on the other at the same height.
            if !(0.0..w).contains(&f.x) {
                f.x = f.x.rem_euclid(w);
            }
            if f.y >= ground_at(snow, transparent, h, f.x) {
                // A deep pile keeps only `keep` of the flakes (#170): the rest melt in.
                let sticks = rng::hash01((f.x * 7.0) as i32, (time * 60.0) as i32) < keep;
                let stays = lands_on_pile(f, transparent);
                settled += usize::from(stays && sticks && !sunny && snow.add_grain(f.x));
                f.y = -1.0;
                f.x = spawn_x(f);
                f.falling = i < target;
            }
        }
        settled
    }

    /// One frame of `who`, standing at `x`: a run starts where the pile ahead
    /// is steep (`slide::steep`) and carries on with its momentum
    /// (`slide::Run`, #384), kicking up a little snow while on it; fast over a
    /// crest it jumps (#660). `can` false (lifted, busy with something he does
    /// not do on the move) drops the run. Riding moves no snow.
    fn ride(&mut self, who: hand::Who, can: bool, x: f32, dt: f32) -> Ride {
        let (width, dir, margin, mut run) = match who {
            hand::Who::Mage => (mage::WIDTH, self.mage.dir, 2.0, self.mage_run.take()),
            hand::Who::Warrior => (warrior::WIDTH, self.warrior.dir, 4.0, self.warrior_run.take()),
        };
        let half = width as f32 / 2.0;
        let (feet, lo, hi) = (x + half, margin + half, self.w as f32 - half - margin);
        let starts = can
            && run.is_none()
            && (lo..=hi).contains(&(feet + dir)) // room to go: not against the edge
            && slide::steep(&self.snow, feet, dir, self.h as f32 * ICE_LINE);
        if starts {
            run = Some(slide::Run::new(dir, slide::V_START, self.snow.height_at(feet)));
            self.ambient_sound(Sound::Slide);
        }
        let flying = run.is_some_and(|r| r.airborne());
        let ride = match run.as_mut() {
            Some(r) if can => match r.step(&self.snow, feet, lo, hi, dt, view_scale(self.h)) {
                // In the air: no snow to kick up.
                Ok(to) if r.airborne() => {
                    self.tally.jumps += u32::from(!flying);
                    Ride::At(to - half)
                }
                Ok(to) => {
                    let back = -r.dir;
                    if self.rng.chance(0.5) {
                        let (vx, vy) = (back * self.rng.range(10.0, 30.0), self.rng.range(-30.0, -10.0));
                        let y = self.feet_y(feet);
                        let shard = Particle::new(Kind::Shard, feet + back * 4.0, y - 1.0, vx, vy, 0.5, hex(0xffffff));
                        self.particles.push(shard);
                    }
                    Ride::At(to - half)
                }
                Err(end) => {
                    run = None;
                    Ride::Ended(end)
                }
            },
            _ => {
                run = None;
                Ride::Walk
            }
        };
        match who {
            hand::Who::Mage => self.mage_run = run,
            hand::Who::Warrior => self.warrior_run = run,
        }
        ride
    }

    /// Somewhere across the screen, not right on top of the mage.
    fn pick_landing(&mut self, from_x: f32) -> f32 {
        let w = self.w as f32;
        for _ in 0..8 {
            let x = self.rng.range(4.0, w - 4.0);
            if (x - from_x).abs() > w * 0.15 {
                return x;
            }
        }
        (from_x + w * 0.5) % w
    }

    fn shatter(&mut self, x: f32, y: f32) {
        let x = x.clamp(0.0, self.w as f32 - 1.0);
        self.lay(x, ice::cube_pixels(), HEAP_SPREAD);
        for i in 0..11 {
            let (vx, vy, life) = (self.rng.range(-70.0, 70.0), self.rng.range(-90.0, -20.0), self.rng.range(0.6, 1.4));
            let p = Particle::new(Kind::Shard, x, y - 2.0, vx, vy, life, hex(ICE_COLORS[i % 4]));
            self.particles.push(if i < 3 { p.big() } else { p });
        }
        if let Some(fire) = self.fires.iter_mut().find(|f| (f.x - x).abs() < 8.0) {
            fire.douse();
            for _ in 0..8 {
                let (vx, vy) = (self.rng.range(-8.0, 8.0), self.rng.range(-32.0, -14.0));
                self.particles.push(Particle::new(Kind::Steam, x, y - 3.0, vx, vy, 1.0, hex(0xc9d3e8)));
            }
        }
        let wx = self.warrior.x + warrior::WIDTH as f32 / 2.0;
        if (wx - x).abs() < 7.0 && self.warrior.act != warrior::Act::Frozen {
            self.warrior.warmth = (self.warrior.warmth - 0.1).max(0.01);
            self.ambient_say(hand::Who::Warrior, T::WarriorIce.get(self.native), 1.5);
        }
    }

    pub fn mobs_out(&self) -> usize {
        self.mobs.iter().filter(|m| m.fighting()).count()
    }

    /// A wave of 1–3 frost mobs, usually from the edge farther from the
    /// warrior, sometimes split between both. Each one starts its own distance
    /// off-screen, so they arrive one by one instead of in formation.
    pub fn spawn_mobs(&mut self) {
        let w = self.w as f32;
        let wc = self.warrior.x + warrior::WIDTH as f32 / 2.0;
        let n = 1 + (self.rng.f32() * 3.0) as usize;
        let split = n > 1 && self.rng.chance(MOB_WAVE_SPLIT);
        for _ in 0..n {
            if self.mobs.len() >= 5 {
                break;
            }
            let kind = if self.rng.chance(0.6) { mobs::Kind::Slime } else { mobs::Kind::Bat };
            let mut mob = Mob::new(kind, 0.0, &mut self.rng);
            let from_left = if split { self.rng.chance(0.5) } else { wc > w / 2.0 };
            let late = self.rng.range(0.0, MOB_ARRIVAL_SPREAD_S) * kind.speed() * mob.pace;
            mob.x = if from_left { -10.0 - late } else { w + 2.0 + late };
            mob.dir = if from_left { 1.0 } else { -1.0 };
            self.mobs.push(mob);
        }
        self.ambient_say(hand::Who::Warrior, T::WarriorMobs.get(self.native), 2.5);
    }

    /// One monster at `x`, going toward `dir` (±1): for staged clips.
    pub fn add_mob(&mut self, kind: mobs::Kind, x: f32, dir: f32) {
        let mut mob = Mob::new(kind, x, &mut self.rng);
        mob.dir = dir;
        self.mobs.push(mob);
    }

    /// Where an arrow hits a mob: a bat in the air over its column, a
    /// slime just above the snow.
    fn mob_point(&self, m: &Mob) -> (f32, f32) {
        let feet = self.feet_y(m.center());
        match m.kind {
            mobs::Kind::Bat => (m.center(), feet - m.height + 2.0),
            mobs::Kind::Slime => (m.center(), feet - 3.0),
        }
    }

    /// The nearest mob still fighting to `x`, within `within` px.
    fn mob_near(&self, x: f32, within: f32) -> Option<usize> {
        self.mobs
            .iter()
            .enumerate()
            .filter(|(_, m)| m.fighting() && (m.center() - x).abs() <= within)
            .min_by(|(_, a), (_, b)| (a.center() - x).abs().total_cmp(&(b.center() - x).abs()))
            .map(|(i, _)| i)
    }

    /// He shoots on his own (#385): one opening arrow at each mob still
    /// coming, `BOW_RANGE` away, and with no mob to fight one arrow per pass
    /// at the ice owl. In a lesson only the owl (#424): an arrow at a mob is
    /// the right answer's, and while that one flies the bow waits. Never
    /// frozen, held, tumbling, sliding, in a duel or with the bow out.
    fn open_fire(&mut self) {
        let free = matches!(self.warrior.act, warrior::Act::Wander | warrior::Act::Fight)
            && self.lift_warrior.is_none()
            && self.warrior_run.is_none()
            && !self.duel.on()
            && !self.warrior.aiming();
        if !free {
            return;
        }
        if self.practicing {
            let lessons_arrow = self.arrows.iter().any(|a| a.aim_at == Aim::Mob { lethal: true });
            if !lessons_arrow {
                self.shoot_owl();
            }
            return;
        }
        let wc = self.warrior.x + warrior::WIDTH as f32 / 2.0;
        let w = self.w as f32;
        let coming = self
            .mobs
            .iter_mut()
            .filter(|m| m.fighting() && !m.shot_at && (0.0..=w).contains(&m.center()))
            .filter(|m| (BOW_RANGE.0..=BOW_RANGE.1).contains(&(m.center() - wc).abs()))
            .min_by(|a, b| (a.center() - wc).abs().total_cmp(&(b.center() - wc).abs()));
        if let Some(m) = coming {
            m.shot_at = true;
            let at = m.center();
            self.warrior.shoot(at);
            self.shot = Some((at, Aim::Mob { lethal: false }));
            return;
        }
        self.shoot_owl();
    }

    /// One arrow per pass at the ice owl on screen, when no mob is his to fight.
    fn shoot_owl(&mut self) {
        if self.warrior.foe.is_some() {
            return;
        }
        let w = self.w as f32;
        if let Some(o) = &mut self.owl
            && !o.shot_at
            && (0.0..=w).contains(&o.center().0)
        {
            o.shot_at = true;
            let at = o.center().0;
            self.warrior.shoot_up(at);
            self.shot = Some((at, Aim::Owl));
        }
    }

    /// The arrow leaves the bow at `x`, `up` px above his feet, toward the
    /// shot the bow was drawn for (a bat when nothing says, #118). Its
    /// target gone: nothing to shoot.
    fn loose(&mut self, x: f32, up: f32) {
        let (at, aim) = self.shot.take().unwrap_or((x, Aim::Mob { lethal: true }));
        let to = match aim {
            Aim::Owl => match &self.owl {
                Some(o) => o.center(),
                None => return,
            },
            Aim::Mob { .. } => match self.mob_near(at, self.w as f32) {
                Some(i) => self.mob_point(&self.mobs[i]),
                None => return,
            },
        };
        self.arrows.push(Arrow::new((x, self.feet_y(x) - up), to).shot_at(aim));
        match aim {
            Aim::Owl => self.tally.owl_arrows += 1,
            Aim::Mob { lethal: true } => self.tally.answer_arrows += 1,
            Aim::Mob { lethal: false } => self.tally.opening_arrows += 1,
        }
        self.arrow_sound(aim, Sound::ArrowLoose);
    }

    /// A right answer's arrow is heard like its spell; his own shots only
    /// in a lesson (#387): today that is the owl shot (#424).
    fn arrow_sound(&mut self, aim: Aim, s: Sound) {
        if aim == (Aim::Mob { lethal: true }) {
            self.sound(s);
        } else {
            self.ambient_sound(s);
        }
    }

    /// Arrows follow their target. One that lands on a mob costs it one hp,
    /// or kills it when shot for a right answer; on the owl it only startles it.
    fn fly_arrows(&mut self, dt: f32) {
        for k in 0..self.arrows.len() {
            let aim = self.arrows[k].aim_at;
            let follow = match aim {
                Aim::Owl => self.owl.as_ref().map(owl::Owl::center),
                Aim::Mob { .. } => {
                    self.mob_near(self.arrows[k].to.0, ARROW_FOLLOW).map(|i| self.mob_point(&self.mobs[i]))
                }
            };
            if let Some(to) = follow {
                self.arrows[k].aim(to);
            }
            if !self.arrows[k].step(dt) {
                continue;
            }
            let (x, y) = self.arrows[k].to;
            if aim == Aim::Owl {
                if let Some(o) = self.owl.as_mut().filter(|o| (o.center().0 - x).abs() <= ARROW_HIT) {
                    o.startle();
                    self.tally.owl_startled += 1;
                    self.arrow_sound(aim, Sound::ArrowHit);
                }
                continue;
            }
            let Some(i) = self.mob_near(x, ARROW_HIT) else {
                continue;
            };
            let wc = self.warrior.x + warrior::WIDTH as f32 / 2.0;
            let lethal = aim == (Aim::Mob { lethal: true });
            if lethal {
                self.mobs[i].hp = 1;
            }
            let died = self.mobs[i].hit(wc);
            self.arrow_sound(aim, Sound::ArrowHit);
            if died && !lethal {
                self.warrior.warmth = (self.warrior.warmth + KILL_WARMTH).min(1.0);
            }
            let sparks = if died { 18 } else { 6 };
            for j in 0..sparks {
                let (vx, vy) = (self.rng.range(-35.0, 35.0), self.rng.range(-50.0, 10.0));
                let col = hex([0xffffff, 0x9be8ff, 0xfff4b0, 0xffc13d][j % 4]);
                self.particles.push(Particle::new(Kind::Ember, x, y, vx, vy, 0.7, col));
            }
        }
        self.arrows.retain(|a| !a.done());
    }

    fn strike(&mut self, x: f32) {
        let Some(m) = self.mobs.iter_mut().filter(|m| m.fighting()).find(|m| (m.center() - x).abs() < 10.0) else {
            return;
        };
        let wc = self.warrior.x + warrior::WIDTH as f32 / 2.0;
        let mc = m.center();
        if m.hit(wc) {
            self.warrior.warmth = (self.warrior.warmth + KILL_WARMTH).min(1.0);
            let y = self.feet_y(mc) - 6.0;
            for i in 0..14 {
                let (vx, vy) = (self.rng.range(-25.0, 25.0), self.rng.range(-50.0, -15.0));
                let col = hex([0xfff4b0, 0xffc13d, 0xff7a2a][i % 3]);
                self.particles.push(Particle::new(Kind::Ember, mc, y, vx, vy, 0.8, col));
            }
            if self.rng.chance(0.5) {
                self.ambient_say(hand::Who::Warrior, T::WarriorHit.get(self.native), 1.0);
            }
        } else {
            let y = self.feet_y(mc) - 5.0;
            for _ in 0..4 {
                let (vx, vy) = (self.rng.range(-30.0, 30.0), self.rng.range(-40.0, -10.0));
                self.particles.push(Particle::new(Kind::Spark, mc, y, vx, vy, 0.3, hex(0xffffff)));
            }
        }
    }

    /// Starts the frost mage's summon ritual for a skill.
    pub fn cast_skill(&mut self, skill: Skill) {
        if self.mage.busy() || (skill == Skill::Owl && !self.owl_ready()) {
            return;
        }
        self.skill = skill;
        self.mage.start_summon();
        let line = match skill {
            Skill::Friend => T::MageFriends,
            Skill::IcicleRain => T::MageIcicles,
            Skill::Owl => T::MageOwl,
        }
        .get(self.native);
        self.ambient_say(hand::Who::Mage, line, 2.0);
    }

    /// The owl may come: deep snow, no peak up where it flies (#488) and none
    /// flying yet.
    fn owl_ready(&self) -> bool {
        let sky = self.snow.peak() <= self.h as f32 * (1.0 - OWL_FLIES.1 - 0.1);
        self.owl.is_none() && sky && self.pile_level() >= owl::PILE_LEVEL
    }

    pub fn icicles_falling(&self) -> usize {
        self.icicles.len()
    }

    pub fn friends_out(&self) -> usize {
        self.friends.len()
    }

    /// What landed at `x` leaves its own `pixels`, less what a deep pile melts.
    fn lay(&mut self, x: f32, pixels: f32, spread: f32) {
        let _before = self.snow.total();
        self.snow.deposit(x, pixels * self.landing_share(), spread);
        #[cfg(test)]
        {
            self.laid.1 += self.snow.total() - _before;
        }
    }

    /// An icicle or a snowball hit, leaving its own `pixels` of snow.
    fn shatter_small(&mut self, x: f32, y: f32, pixels: f32) {
        let x = x.clamp(0.0, self.w as f32 - 1.0);
        self.lay(x, pixels, SMALL_HEAP_SPREAD);
        for i in 0..5 {
            let (vx, vy, life) = (self.rng.range(-40.0, 40.0), self.rng.range(-60.0, -15.0), self.rng.range(0.4, 0.9));
            self.particles.push(Particle::new(Kind::Shard, x, y - 1.0, vx, vy, life, hex(ICE_COLORS[i % 4])));
        }
        let wx = self.warrior.x + warrior::WIDTH as f32 / 2.0;
        if (wx - x).abs() < 6.0 && self.warrior.act != warrior::Act::Frozen {
            self.warrior.warmth = (self.warrior.warmth - 0.05).max(0.01);
            self.ambient_say(hand::Who::Warrior, T::WarriorIcicle.get(self.native), 1.2);
        }
    }

    fn burst_snow(&mut self, x: f32, n: usize) {
        let y = self.feet_y(x);
        for i in 0..n {
            let (vx, vy) = (self.rng.range(-40.0, 40.0), self.rng.range(-70.0, -20.0));
            self.particles.push(Particle::new(Kind::Shard, x, y - 1.0, vx, vy, 0.8, hex(ICE_COLORS[i % 2])));
        }
    }

    /// Moves the particles. A friend's spray that came down on the pile
    /// leaves one grain, as a sky flake does (`landing_share`, nothing under
    /// the sun); one that left the screen leaves nothing (#216).
    fn step_particles(&mut self, dt: f32) {
        let ground = self.ground_y();
        let snow = &self.snow;
        for p in &mut self.particles {
            p.step(dt, |x| ground - snow.height_at(x));
        }
        let (w, keep, sunny) = (self.w as f32, self.landing_share(), self.sun_t > 0.0);
        let (snow, rng) = (&mut self.snow, &mut self.rng);
        let mut _laid = 0.0;
        for p in self.particles.iter_mut().filter(|p| p.kind == Kind::Spray) {
            if p.x < 0.0 || p.x >= w {
                p.life = 0.0;
            } else if p.rest {
                p.life = 0.0;
                if !sunny && rng.chance(keep) && snow.add_grain(p.x) {
                    _laid += 1.0;
                }
            }
        }
        #[cfg(test)]
        {
            self.laid.1 += _laid;
        }
        self.particles.retain(Particle::alive);
    }

    /// A friend sprays snow that falls back and piles one grain a flake (#216).
    fn frost_burst(&mut self, x: f32, y: f32) {
        for i in 0..30 {
            let a = self.rng.range(-3.0, -0.14); // upward fan
            let sp = self.rng.range(60.0, 140.0);
            let p = Particle::new(Kind::Spray, x, y, a.cos() * sp, a.sin() * sp, SPRAY_LIFE, hex(ICE_COLORS[i % 3]));
            self.particles.push(p);
        }
    }

    pub fn draw(&self, c: &mut Canvas) {
        if self.weather.is_some() {
            if self.vortex == vortex::Phase::Open {
                self.draw_weather(c);
            } else {
                // Sucked toward the black hole on the main monitor (`hole` may
                // be off this screen); the hole itself is drawn over there.
                let (k, swirl, _) = self.vortex.params();
                let mut frames = self.warp_frames.borrow_mut();
                let (world, warped) = &mut *frames;
                if (world.w, world.h) != (c.w, c.h) {
                    (*world, *warped) = (Canvas::new(c.w, c.h), Canvas::new(c.w, c.h));
                }
                self.draw_weather(world);
                vortex::warp(world, warped, self.hole, k, swirl);
                c.clear(CLEAR);
                c.blit(warped, 0, 0);
            }
            self.clear_kept(c);
            return;
        }
        if let Some(b) = &self.backdrop {
            b.draw_sky(c, self.time);
            for f in self.flakes.iter().filter(|f| f.falling && f.speed < 9.0) {
                c.dot(f.x, f.y, hex(0x6e74b8));
            }
            b.draw_land(c);
        } else {
            c.clear(CLEAR);
        }
        let gy = self.ground_y();
        if self.vortex == vortex::Phase::Open {
            self.draw_world(c);
        } else {
            let (k, swirl, tremble) = self.vortex.params();
            let mut frames = self.warp_frames.borrow_mut();
            let (world, warped) = &mut *frames;
            if (world.w, world.h) != (c.w, c.h) {
                (*world, *warped) = (Canvas::new(c.w, c.h), Canvas::new(c.w, c.h));
            }
            world.clear(CLEAR);
            self.draw_world(world);
            if tremble > 0 && k >= 1.0 {
                let t = (self.time * 40.0) as i32;
                c.blit(world, (t % 3 - 1) * tremble, ((t / 3) % 3 - 1) * tremble);
            } else {
                vortex::warp(world, warped, self.hole, k, swirl);
                c.blit(warped, 0, 0);
            }
            let size = 4.0 + (1.0 - k) * 12.0;
            if !(self.transparent && self.vortex == vortex::Phase::Closed) {
                vortex::draw_hole(c, self.hole, size, self.time);
            }
        }
        match self.stage {
            // Over the primary monitor's slice only (#423).
            Some((x0, w)) => {
                let mut hud = self.hud_frame.borrow_mut();
                if (hud.w, hud.h) != (w, c.h) {
                    *hud = Canvas::new(w, c.h);
                }
                hud.clear(CLEAR);
                let (ox, oy, ow, oh) = self.orb_rect();
                self.hud.draw(&mut hud, gy as i32, self.time, Some((ox - x0, oy, ow, oh)));
                c.blit(&hud, x0, 0);
            }
            None => self.hud.draw(c, gy as i32, self.time, Some(self.orb_rect())),
        }
        // The orb is on top of everything: snow, characters, bubbles, HUD.
        if self.show_orb && self.vortex == vortex::Phase::Open {
            vortex::draw_orb(c, self.hole, ORB_R, self.time, false, self.orb_look());
        } else if self.show_orb && self.vortex == vortex::Phase::Closed {
            vortex::draw_orb(c, self.hole, ORB_R, self.time, true, self.orb_look());
        } else if self.transparent && !self.show_orb {
            // Over the desktop the orb is its own window; leave its spot (glow
            // included) clear, so nothing here paints over it however deep the snow.
            clear_disc(c, self.hole, self.orb_r * 2.0);
        }
        if self.vortex == vortex::Phase::Open && (self.show_orb || self.transparent) {
            // A press reaches past the orb (#432): over the desktop outside its window.
            let r = if self.show_orb { ORB_R } else { self.orb_r };
            vortex::draw_burst(c, self.hole, r, self.orb_look());
        }
        self.clear_kept(c);
        if let Some((hx, hy)) = self.hand {
            hand::draw_hand(c, hx, hy, self.grabbed.is_some(), self.time);
        }
    }

    /// Weather only: the landscape (window mode), the glass frost, the blanket
    /// and the flakes.
    fn draw_weather(&self, c: &mut Canvas) {
        match &self.backdrop {
            Some(b) => {
                b.draw_sky(c, self.time);
                b.draw_land(c);
            }
            None => c.clear(CLEAR),
        }
        self.glass.draw(c, self.glass_ice());
        self.blanket.borrow_mut().draw(c, &self.snow, self.ground_y() as i32, self.time, self.transparent);
        for f in self.flakes.iter().filter(|f| f.falling) {
            c.dot(f.x, f.y, if f.speed > 13.0 { hex(0xffffff) } else { hex(0xc9d0f2) });
        }
        for p in &self.particles {
            p.draw(c);
        }
        if self.sun_t > 0.0 {
            draw_sun(c, self.time, (self.sun_t / 1.0).min(1.0));
        }
    }

    fn clear_kept(&self, c: &mut Canvas) {
        if let (true, Some((x, y, w, h))) = (self.transparent, self.keep_clear) {
            c.rect(x, y, w, h, CLEAR);
        }
    }

    /// Everything that lives in the world (not the landscape, not the HUD).
    fn draw_world(&self, c: &mut Canvas) {
        let gy = self.ground_y();
        // Ice crystals on the glass; the pile covers the ones it reaches.
        self.glass.draw(c, self.glass_ice());
        // The pile is scenery, so everyone and
        // everything they say stays in front of it.
        self.blanket.borrow_mut().draw(c, &self.snow, gy as i32, self.time, self.transparent);
        for fire in &self.fires {
            fire.draw(c, self.feet_y(fire.x), self.time);
        }
        for f in &self.friends {
            f.draw(c, self.feet_y(f.x + f.kind.width() as f32 / 2.0), self.time);
        }
        let dangle = |lift: &Option<hand::Lift>, t: f32| match lift {
            Some(l) if l.held => (t * 9.0).sin() * 1.2,
            _ => 0.0,
        };
        let wfeet = self.feet_of(hand::Who::Warrior);
        let wdx = dangle(&self.lift_warrior, self.time);
        self.warrior.draw_at(c, self.warrior.x + wdx, wfeet, self.time);
        if self.lift_warrior.is_some_and(|l| l.held) && self.warrior.act != warrior::Act::Frozen {
            hand::draw_shy(c, (self.warrior.x + wdx).round() as i32, wfeet.round() as i32 - warrior::HEIGHT, self.time);
        }
        for m in &self.mobs {
            m.draw(c, self.feet_y(m.center()), self.time);
        }
        for a in &self.arrows {
            a.draw(c);
        }
        let mx = self.mage.x + mage::WIDTH as f32 / 2.0;
        let mfeet = self.feet_of(hand::Who::Mage);
        let mdx = dangle(&self.lift_mage, self.time);
        self.mage.draw_at(c, self.mage.x + mdx, mfeet, self.time);
        let px = self.pyro.x + mage::WIDTH as f32 / 2.0;
        self.pyro.draw(c, self.feet_y(px), self.time);
        for fb in &self.fireballs {
            self.draw_spell(c, fb);
        }
        for cube in &self.cubes {
            cube.draw(c);
        }
        self.duel.draw(c);
        for ic in &self.icicles {
            ic.draw(c, self.time);
        }
        if let Some(o) = &self.owl {
            o.draw(c);
        }
        for b in &self.snowballs {
            b.draw(c);
        }
        for p in &self.particles {
            p.draw(c);
        }
        for f in &self.flashes {
            f.draw(c);
        }
        if let Some(comet) = &self.comet {
            comet.draw(c, self.ground_y(), &self.snow, self.time);
        }
        comet::draw_embers(&self.embers, c, self.ground_y(), &self.snow, self.time);
        if self.sun_t > 0.0 {
            draw_sun(c, self.time, (self.sun_t / 1.0).min(1.0));
        }
        let near_flakes = self.flakes.iter().filter(|f| f.falling && (f.speed >= 9.0 || self.backdrop.is_none()));
        for f in near_flakes {
            c.dot(f.x, f.y, if f.speed > 13.0 { hex(0xffffff) } else { hex(0xc9d0f2) });
        }
        self.draw_speech(c, (self.warrior.x + wdx, wfeet), (mx, mfeet));
    }

    /// Everyone's speech, last in the world (#156): nothing drawn after it,
    /// so a flame, a spark, a flash or the comet never covers a line. `warrior`
    /// is where he is drawn (x, feet), `mage` the frost mage's center and feet.
    fn draw_speech(&self, c: &mut Canvas, warrior: (f32, f32), mage: (f32, f32)) {
        for f in &self.friends {
            f.draw_speech(c, self.feet_y(f.x + f.kind.width() as f32 / 2.0), self.time);
        }
        // In the angry stop a line goes over the meter, never on it (#615).
        // lean: on a pile so high the bubble no longer fits over the meter,
        // `draw_bubble` keeps it on screen and it covers the meter -> move the
        // meter when a duel can start that close to the top.
        let ceiling = self.duel.meter_top().map_or(i32::MAX, |y| y - 1);
        self.warrior.draw_speech(c, warrior.0, warrior.1, self.time, ceiling);
        if let Some(b) = &self.mage.bubble {
            let top = (mage.1 as i32 - mage::HEIGHT - 8).min(ceiling);
            warrior::draw_bubble(c, mage.0 as i32, top, &b.text);
        }
    }
}

/// Mean wind, px/s, and how far the gusts swing around it: a gentle breeze,
/// ~2 m/s at the scene's ~10 px per metre (the warrior, 16 px, is a 1.7 m
/// adult). The same at every commitment (#499): it used to rise to a blizzard
/// of 160 px/s, and snow that flies that fast gets in the way of reading. A
/// harder commitment lays more snow, it does not move it faster.
const WIND: f32 = 20.0;
const GUST: f32 = 12.0;
/// The wind holds one side for minutes and turns over in a few seconds, so
/// no side of the screen gets more of the snow (#183).
const WIND_TURN_S: f32 = 600.0;
/// Periods of the two gusts that make the wind swing over seconds.
const GUST_PERIODS_S: (f32, f32) = (7.3, 3.1);

/// The wind at `time`, px/s (positive blows right): `mean` while it holds a
/// side, swinging by up to `gust` in gusts, through a short lull as it turns.
fn wind(time: f32, mean: f32, gust: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let side = (4.0 * (tau * time / WIND_TURN_S).sin()).tanh();
    let gusts = 0.6 * (tau * time / GUST_PERIODS_S.0).sin() + 0.4 * (tau * time / GUST_PERIODS_S.1 + 1.0).sin();
    side * (mean + gust * gusts)
}

/// Flakes drawn in front of the land (all of them over the desktop) land on
/// the pile; the far ones in window mode fall behind the hills.
fn lands_on_pile(f: &Flake, transparent: bool) -> bool {
    transparent || f.speed >= 9.0
}

/// Seconds a friend's spray may stay in the air: long enough to come down
/// from its highest point (~0.6 s up) onto the pile (#216).
const SPRAY_LIFE: f32 = 4.0;

/// Share of the gap to the target level a weather-only screen closes per second.
const WEATHER_FOLLOW: f32 = 0.5;

/// Mobs of a wave reach the screen up to this many seconds apart.
const MOB_ARRIVAL_SPREAD_S: f32 = 4.0;
/// Share of multi-mob waves whose mobs each pick a side of the screen.
const MOB_WAVE_SPLIT: f32 = 0.35;
/// How far from the warrior's center a right answer's finishing strike
/// reaches (px): the mob he is fighting, even knocked back, not one still coming.
const FINISH_REACH: f32 = 24.0;
/// An arrow keeps following a mob that moved this far from where it aimed (px).
const ARROW_FOLLOW: f32 = 24.0;
/// An arrow that lands this close to its target hits it (px).
const ARROW_HIT: f32 = 8.0;
/// How far from the warrior's center a mob still coming gets his opening
/// arrow (px, #385): past the sword's reach, close enough to aim.
const BOW_RANGE: (f32, f32) = (40.0, 110.0);
/// Warmth a kill gives the warrior, by sword or by his own arrow.
const KILL_WARMTH: f32 = 0.08;

fn ground_at(snow: &Snow, transparent: bool, h: i32, x: f32) -> f32 {
    let g = if transparent { h as f32 } else { (h - GROUND_BAND) as f32 };
    g - snow.height_at(x)
}

/// Big pixel sun at the top center; `fade` 0..1 near the end.
fn draw_sun(c: &mut Canvas, time: f32, fade: f32) {
    let (cx, cy, r) = (c.w as f32 / 2.0, (c.h as f32 * 0.16).max(14.0), (c.h as f32 * 0.07).max(7.0));
    c.glow(cx, cy, r * 3.0, 0.45 * fade, hex(0xffe08a));
    for k in 0..12 {
        let a = k as f32 / 12.0 * std::f32::consts::TAU + time * 0.4;
        for d in 0..(r * 0.8) as i32 {
            let dd = r * 1.3 + d as f32;
            if fade > crate::render::canvas::bayer((cx + a.cos() * dd) as i32, (cy + a.sin() * dd) as i32) {
                c.dot(cx + a.cos() * dd, cy + a.sin() * dd, hex(0xffc13d));
            }
        }
    }
    for y in (cy - r) as i32..=(cy + r) as i32 {
        for x in (cx - r) as i32..=(cx + r) as i32 {
            let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
            if d <= r && fade > crate::render::canvas::bayer(x, y) * 0.5 {
                c.set(x, y, if d < r * 0.6 { hex(0xfff4b0) } else { hex(0xffd64a) });
            }
        }
    }
}

/// Once the ground pile's mean height reaches this share of the screen, the
/// glass starts to grow ice crystals.
pub const ICE_LINE: f32 = 0.30;
/// The freeze level of a pile at the ice line (#488): the rest, up to 1, is
/// the pile rising from there to the top.
const LINE_LEVEL: f32 = 0.6;
/// How much of the screen's height the pile fills in the end: the rest is
/// where the characters stand, with their speech (#488).
pub const SNOW_TOP: f32 = 0.85;
/// How far over the pile's mean height a peak may stand, as a share of the
/// screen's height. Fixed at 60% of the screen until #499: a drift that tall
/// stood still for 20 minutes, losing what fell on it.
const PEAK_OVER: f32 = 0.20;
/// Between which shares of the height, from the top, the ice owl flies.
const OWL_FLIES: (f32, f32) = (0.1, 0.25);
/// Share of new snow a pile at the ice line no longer keeps (#170): snow
/// settles and compacts as it deepens, so the closer the pile is to the line,
/// the less of each cube, icicle and flake stays. Without it one right answer
/// at the line was undone in 3.3 min at Steady; with it, 9 to 10.5 min.
pub const DEEP_PILE_SLOWDOWN: f32 = 0.65;
/// How far each side of the frost mage the snowboard looks for downhill (px).
const BOARD_LOOK: f32 = 24.0;
/// Share of ski runs ending fast, or in a crash into the edge, that end with
/// the warrior tumbling (#117); a run that slows to a stop never does (#384).
const TUMBLE_CHANCE: f32 = 0.5;

/// What a rider does this frame (#384).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Ride {
    Walk,
    /// Riding a run: where they are now (left edge, px).
    At(f32),
    /// The run just ended.
    Ended(slide::End),
}

/// How far from the ice line to a full screen the glass has all its crystals.
const GLASS_FULL_AT: f32 = 0.25;
/// The orb's ice shell (#410): it starts once the glass is this far frosted
/// (share of `glass_ice`), takes `SHELL_GROW_S` to grow back in full,
/// and a press breaks it once it is at least `SHELL_BREAKS_AT` thick.
const SHELL_FROM: f32 = 0.5;
const SHELL_GROW_S: f32 = 4.0;
const SHELL_BREAKS_AT: f32 = 0.25;

fn clear_disc(c: &mut Canvas, (cx, cy): (f32, f32), r: f32) {
    for y in (cy - r).floor() as i32..=(cy + r).ceil() as i32 {
        for x in (cx - r).floor() as i32..=(cx + r).ceil() as i32 {
            if (x as f32 - cx).powi(2) + (y as f32 - cy).powi(2) <= r * r {
                c.set(x, y, CLEAR);
            }
        }
    }
}

/// The tallest a column may get: its surface at `SNOW_TOP` of the screen.
/// Peaks may rise well past the ice line; it is the mean that counts.
fn snow_cap(h: i32, transparent: bool) -> f32 {
    let band = if transparent { 0 } else { GROUND_BAND };
    (h as f32 * SNOW_TOP - band as f32).max(8.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::level::Commitment;

    fn run(s: &mut Scene, seconds: f32) {
        let dt = 1.0 / 30.0;
        for _ in 0..(seconds / dt) as i32 {
            s.step(dt);
        }
    }

    #[test]
    fn ignoring_the_mage_buries_the_screen_over_time() {
        let mut s = Scene::new(240, 135, 1, Commitment::Steady.pace(), true);
        run(&mut s, 20.0);
        let early = s.snow.fill();
        run(&mut s, 120.0);
        assert!(early > 0.0);
        assert!(s.snow.fill() > early);
        assert!(s.freeze_level() > 0.0);
    }

    #[test]
    fn higher_commitment_freezes_faster() {
        let mut chill = Scene::new(240, 135, 3, Commitment::Chill.pace(), true);
        let mut relentless = Scene::new(240, 135, 3, Commitment::Relentless.pace(), true);
        run(&mut chill, 90.0);
        run(&mut relentless, 90.0);
        assert!(
            relentless.snow.fill() > chill.snow.fill() * 2.0,
            "{} vs {}",
            relentless.snow.fill(),
            chill.snow.fill()
        );
    }

    #[test]
    fn a_correct_phrase_melts_snow() {
        let mut s = Scene::new(240, 135, 2, Commitment::Relentless.pace(), true);
        bury_to_the_line(&mut s);
        run(&mut s, 150.0);
        let snow = s.snow.fill();
        s.celebrate(1.0, Spell::Fireball, 0.0);
        let melt = Commitment::Relentless.pace().melt_fraction;
        assert!(s.snow.fill() <= snow * (1.0 - melt) + 1e-4);
        assert!(s.snow.fill() > 0.0, "one answer never clears everything");
    }

    #[test]
    fn the_fire_mages_charge_never_changes_the_melt() {
        // #112: speaking drives the glow, not the reward.
        let melted = |voice: bool| {
            let mut s = Scene::new(240, 135, 2, Commitment::Relentless.pace(), true);
            bury_to_the_line(&mut s);
            s.set_practicing(true);
            run(&mut s, 2.0);
            s.set_listening(true);
            if voice {
                s.set_voice(0.12, true);
            }
            run(&mut s, 3.0);
            assert_eq!(s.pyro.charge > 0.5, voice);
            s.set_listening(false);
            let before = s.snow.fill();
            s.celebrate(1.0, Spell::Fireball, 0.0);
            run(&mut s, 3.0);
            before - s.snow.fill()
        };
        let (charged, plain) = (melted(true), melted(false));
        assert!(plain > 0.0);
        assert!((charged - plain).abs() < 1e-6, "charged {charged} vs plain {plain}");
    }

    #[test]
    fn a_bigger_spell_melts_more_but_never_clears_the_screen() {
        let melted = |spell: Spell| {
            let mut s = Scene::new(240, 135, 2, Commitment::Relentless.pace(), true);
            run(&mut s, 150.0);
            let before = s.snow.fill();
            s.celebrate(1.5, spell, 0.0); // the most an answer earns: recall on the first try
            assert_eq!(s.last_spell(), Some(spell));
            assert!(s.snow.fill() > 0.0, "{spell:?} cleared everything");
            before - s.snow.fill()
        };
        let (spark, fireball, blaze) = (melted(Spell::Spark), melted(Spell::Fireball), melted(Spell::Blaze));
        assert!(spark > 0.0 && spark < fireball && fireball < blaze, "{spark} {fireball} {blaze}");
    }

    /// Pixels of `full` where `alone` (one bubble on a clear canvas) drew, and how many.
    fn under(full: &Canvas, alone: &Canvas) -> (Vec<u8>, usize) {
        let drawn = full.bytes().chunks(4).zip(alone.bytes().chunks(4)).filter(|(_, b)| b[3] == 255);
        let px: Vec<u8> = drawn.flat_map(|(p, _)| p.to_vec()).collect();
        let n = px.len() / 4;
        (px, n)
    }

    #[test]
    fn the_warrior_s_line_is_never_covered_by_the_fire_mage_s_flame() {
        let line = "Vai lá, você consegue!";
        let shot = |with_pyro: bool| {
            let mut s = Scene::new(240, 135, 4, Commitment::Steady.pace(), true);
            s.warrior.x = 120.0;
            s.warrior.say(line, 9.0);
            if with_pyro {
                let feet = s.feet_y(130.0);
                s.pyro.arrive(124.0, 200.0);
                for _ in 0..30 {
                    s.pyro.step(1.0 / 30.0, feet);
                }
                s.pyro.flame = 1.0;
                s.pyro.flare();
            }
            let mut c = Canvas::new(240, 135);
            s.draw(&mut c);
            (s, c)
        };
        let (s, with) = shot(true);
        let (_, without) = shot(false);
        let mut alone = Canvas::new(240, 135);
        s.warrior.draw_speech(&mut alone, s.warrior.x, s.feet_y(s.warrior.x + 6.0), s.time, i32::MAX);
        let mut flame = Canvas::new(240, 135);
        s.pyro.draw(&mut flame, s.feet_y(124.0 + mage::WIDTH as f32 / 2.0), s.time);
        let (_, crossing) = under(&flame, &alone);
        assert!(crossing > 10, "the flame does reach into the bubble: {crossing} px");
        assert_eq!(under(&with, &alone), under(&without, &alone), "the line reads the same");
    }

    #[test]
    fn a_friend_s_shout_is_never_covered_by_a_flash() {
        let shot = |flash: bool| {
            let mut s = Scene::new(240, 135, 4, Commitment::Steady.pace(), true);
            let mut f = Friend::new(friends::Kind::Snowman, 60.0);
            f.t = 1.5; // risen, waving, shouting
            s.friends.push(f);
            if flash {
                let feet = s.feet_y(65.0);
                s.flashes.push(Flash::new(65.0, feet - 22.0, 16.0));
            }
            let mut c = Canvas::new(240, 135);
            s.draw(&mut c);
            (s, c)
        };
        let (s, with) = shot(true);
        let (_, without) = shot(false);
        let mut alone = Canvas::new(240, 135);
        let f = &s.friends[0];
        f.draw_speech(&mut alone, s.feet_y(f.x + f.kind.width() as f32 / 2.0), s.time);
        let (_, n) = under(&with, &alone);
        assert!(n > 50, "the shout is drawn: {n} px");
        assert_eq!(under(&with, &alone), under(&without, &alone));
    }

    #[test]
    fn the_impact_flash_melts_nothing_and_each_tier_melts_what_it_did() {
        assert_eq!([Spell::Spark, Spell::Fireball, Spell::Blaze].map(Spell::melt), [0.6, 1.0, 1.5]);
        for spell in [Spell::Spark, Spell::Fireball, Spell::Blaze] {
            let mut s = Scene::new(240, 135, 2, Commitment::Steady.pace(), true);
            s.snow.add(120.0, 30.0, 200.0);
            let heights = |s: &Scene| (0..240).map(|x| s.snow.height_at(x as f32)).collect::<Vec<f32>>();
            let before = heights(&s);
            s.impact(120.0, 80.0, 0.2, spell);
            assert_eq!(s.flashes.len(), 1);
            assert_eq!(s.flashes[0].radius, spell.flash_radius());
            let melted = heights(&s);
            assert!(melted.iter().zip(&before).all(|(a, b)| a <= b));
            while s.flashes.iter().any(Flash::alive) {
                for f in &mut s.flashes {
                    f.step(1.0 / 30.0);
                }
            }
            assert_eq!(heights(&s), melted, "{spell:?}: the flash itself melts nothing");
        }
    }

    #[test]
    fn learning_a_phrase_flares_the_fire_mage_and_the_warrior_cheers() {
        let mut s = Scene::new(240, 135, 2, Commitment::Steady.pace(), true);
        s.set_practicing(true);
        run(&mut s, 1.0);
        let warmth = s.warrior.warmth;
        s.learned();
        assert!(s.pyro.flaring());
        assert_eq!(s.warrior.act, warrior::Act::Cheer);
        assert_eq!(s.warrior.warmth, warmth, "no warmth for free");
        assert_eq!(s.learned_count(), 1);
    }

    #[test]
    fn during_a_lesson_the_fire_mage_melts_on_impact_not_instantly() {
        let mut s = Scene::new(240, 135, 2, Commitment::Relentless.pace(), true);
        run(&mut s, 150.0);
        s.set_practicing(true);
        run(&mut s, 1.0);
        assert!(s.pyro.visible());
        let before = s.snow.fill();
        s.celebrate(1.0, Spell::Fireball, 0.0);
        assert!((s.snow.fill() - before).abs() < 1e-3, "nothing melts until the fireball lands");
        let mut staggered = false;
        for _ in 0..90 {
            s.step(1.0 / 30.0);
            staggered |= s.mage.act == mage::Act::Stagger || s.mage.thrown().is_some();
        }
        assert!(s.snow.fill() < before, "fireball landed");
        assert!(s.snow.fill() > before * 0.5, "one answer melts only a portion");
        assert!(staggered, "the frost mage takes the hit");
        s.set_practicing(false);
        run(&mut s, 1.0);
        assert!(!s.pyro.visible(), "the fire mage leaves after the lesson");
    }

    #[test]
    fn a_miss_fizzles_and_the_frost_mage_fires_back() {
        let mut s = Scene::new(240, 135, 3, Commitment::Steady.pace(), true);
        s.set_practicing(true);
        run(&mut s, 1.0);
        s.miss();
        run(&mut s, 1.2);
        assert!(s.cubes_in_flight() > 0 || s.snow.fill() > 0.0);
    }

    #[test]
    fn the_sun_melts_a_big_chunk_but_not_everything_and_stuns_the_mage() {
        let mut s = Scene::new(240, 135, 4, Commitment::Relentless.pace(), true);
        run(&mut s, 150.0);
        let before = s.snow.fill();
        s.sun();
        assert!(s.sun_active());
        assert!(s.snow.fill() < before * 0.7 && s.snow.fill() > 0.0);
        let after_sun = s.snow.fill();
        run(&mut s, 10.0);
        assert!(s.snow.fill() <= after_sun + 1e-3, "stunned mage adds no snow");
        assert!(!s.sun_active());
    }

    #[test]
    fn clicking_characters_makes_them_react_without_free_melting() {
        let mut s = Scene::new(240, 135, 5, Commitment::Steady.pace(), false);
        s.tips = vec!["Dica de teste".into()];
        run(&mut s, 3.0);
        let fill = s.snow.fill();
        let mx = s.mage.x + 8.0;
        assert_eq!(s.poke(mx, s.feet_y(mx) - 10.0), Poke::Mage);
        assert!(s.mage_bubble().is_some());
        let wx = s.warrior.x + 6.0;
        assert_eq!(s.poke(wx, s.feet_y(wx) - 8.0), Poke::Warrior);
        assert_eq!(s.warrior.bubble.as_ref().unwrap().text, "Dica de teste");
        assert_eq!(s.poke(120.0, 5.0), Poke::Nothing);
        assert!(s.snow.fill() >= fill - 1e-3);
    }

    #[test]
    fn friends_show_up_early_and_come_and_go() {
        let mut s = Scene::new(240, 135, 8, Commitment::Steady.pace(), true);
        let mut seen = false;
        for _ in 0..(40 * 30) {
            s.step(1.0 / 30.0);
            seen |= s.friends_out() > 0;
        }
        assert!(seen, "a friend should be summoned within the first ~30s");
        run(&mut s, 10.0);
        assert_eq!(s.friends_out(), 0, "summons are temporary");
    }

    #[test]
    fn icicle_rain_falls_from_the_top_and_adds_snow() {
        let mut s = Scene::new(240, 135, 9, Commitment::Steady.pace(), true);
        s.cast_skill(Skill::IcicleRain);
        assert_eq!(s.mage_bubble(), Some("Chuva de gelo!"));
        let before = s.snow.fill();
        let mut peak = 0;
        for _ in 0..(2 * 30) {
            s.step(1.0 / 30.0);
            peak = peak.max(s.icicles_falling());
        }
        assert!(peak >= 8);
        run(&mut s, 4.0);
        assert_eq!(s.icicles_falling(), 0);
        assert!(s.snow.fill() > before);
    }

    /// A scene with one slime `gap` px from the warrior's center.
    fn with_a_mob(seed: u64, gap: f32) -> Scene {
        let mut s = Scene::new(240, 135, seed, Commitment::Steady.pace(), true);
        let wc = s.warrior.x + warrior::WIDTH as f32 / 2.0;
        let mut m = Mob::new(mobs::Kind::Slime, 0.0, &mut s.rng);
        m.x = wc + gap - mobs::Kind::Slime.width() as f32 / 2.0;
        s.mobs.push(m);
        s
    }

    fn with_a_bat(seed: u64, gap: f32) -> Scene {
        let mut s = Scene::new(240, 135, seed, Commitment::Steady.pace(), true);
        let wc = s.warrior.x + warrior::WIDTH as f32 / 2.0;
        let mut m = Mob::new(mobs::Kind::Bat, 0.0, &mut s.rng);
        m.x = wc + gap - mobs::Kind::Bat.width() as f32 / 2.0;
        s.mobs.push(m);
        s
    }

    fn right_answer(s: &mut Scene) {
        let x = s.mage.x + mage::WIDTH as f32 / 2.0;
        let y = s.feet_y(s.mage.x) - 12.0;
        s.impact(x, y, s.pace.melt_fraction, Spell::Fireball);
    }

    #[test]
    fn a_right_answer_finishes_the_mob_in_reach_and_shoots_one_still_coming() {
        let mut s = with_a_mob(5, 6.0);
        assert!(s.mobs[0].hp > 1, "a slime takes more than one swing");
        right_answer(&mut s);
        assert_eq!(s.mobs_out(), 0, "finished in one strike");
        assert!(s.warrior.finishing(), "the arc shows");
        assert_eq!(s.warrior.bubble.as_ref().unwrap().text, T::WarriorFinish.get(s.native));

        // Out of reach, a slime gets the arrow too (#385), and it kills it.
        let mut far = with_a_mob(5, 60.0);
        right_answer(&mut far);
        assert!(far.warrior.aiming() && !far.warrior.finishing(), "the bow, not the sword");
        assert_eq!(far.warrior.bubble.as_ref().unwrap().text, T::WarriorFinish.get(far.native));
        run(&mut far, 1.5);
        assert_eq!(far.mobs_out(), 0, "a right answer's arrow kills whatever hp it had");

        let mut off = with_a_mob(5, 0.0);
        off.mobs[0].x = off.w as f32 + 20.0;
        right_answer(&mut off);
        assert!(!off.warrior.aiming(), "a mob still off screen is not shot");
        assert_eq!(off.warrior.bubble.as_ref().unwrap().text, T::WarriorWarm.get(off.native));
    }

    #[test]
    fn a_right_answer_shoots_one_arrow_at_a_bat_out_of_reach_and_it_falls() {
        let mut s = with_a_bat(5, -70.0);
        right_answer(&mut s);
        assert!(s.warrior.aiming(), "the bow is out");
        assert!(!s.warrior.finishing(), "no sword");
        assert!(s.warrior.dir < 0.0, "faces the bat");
        assert_eq!(s.warrior.bubble.as_ref().unwrap().text, T::WarriorFinish.get(s.native));
        let mut shot = 0;
        for _ in 0..(1.5 * 30.0) as i32 {
            let flying = s.arrows.len();
            s.step(1.0 / 30.0);
            shot += s.arrows.len().saturating_sub(flying);
            if s.mobs_out() == 0 {
                break;
            }
        }
        assert_eq!(shot, 1, "one arrow");
        assert_eq!(s.mobs_out(), 0, "the bat falls when it lands");
    }

    #[test]
    fn the_arrow_never_touches_the_snow() {
        let mut s = with_a_bat(5, -70.0);
        s.snow.add(120.0, 30.0, 200.0);
        let heights = |s: &Scene| (0..240).map(|x| s.snow.height_at(x as f32)).collect::<Vec<f32>>();
        right_answer(&mut s);
        let before = heights(&s); // after the fireball's own melt
        let dt = 1.0 / 30.0;
        for _ in 0..(1.5 * 30.0) as i32 {
            if let Some(warrior::Event::Shoot { x, y }) = s.warrior.step(dt, 0.0, false, 4.0, 220.0, 0.5) {
                s.loose(x, y);
            }
            s.fly_arrows(dt);
        }
        assert_eq!(s.mobs_out(), 0, "shot down");
        assert_eq!(heights(&s), before);
    }

    #[test]
    fn a_mob_in_reach_still_gets_the_sword_not_the_bow() {
        let mut s = with_a_mob(5, 6.0);
        right_answer(&mut s);
        assert!(s.warrior.finishing() && !s.warrior.aiming(), "a slime in reach gets the sword");
        let mut s = with_a_bat(5, 10.0);
        right_answer(&mut s);
        assert!(s.warrior.finishing() && !s.warrior.aiming(), "a bat in reach gets the sword");
        assert_eq!(s.mobs_out(), 0);
        let mut s = with_a_bat(5, 0.0);
        s.mobs[0].x = s.w as f32 + 20.0;
        right_answer(&mut s);
        assert!(!s.warrior.aiming(), "a bat still off screen is not shot");
    }

    /// Steps `s` for `seconds`: how many arrows he shot.
    fn arrows_shot(s: &mut Scene, seconds: f32) -> usize {
        let mut shot = 0;
        for _ in 0..(seconds * 30.0) as i32 {
            let flying = s.arrows.len();
            s.step(1.0 / 30.0);
            shot += s.arrows.len().saturating_sub(flying);
        }
        shot
    }

    #[test]
    fn a_mob_still_coming_gets_one_opening_arrow_for_one_hp_then_the_sword() {
        for (kind, gap) in [(mobs::Kind::Slime, -80.0), (mobs::Kind::Bat, -100.0)] {
            let mut s = if kind == mobs::Kind::Bat { with_a_bat(5, gap) } else { with_a_mob(5, gap) };
            let full = s.mobs[0].hp;
            s.step(1.0 / 30.0);
            assert!(s.warrior.aiming(), "{kind:?}: the bow comes out on its own");
            assert_eq!(s.warrior.dir, gap.signum(), "{kind:?}: facing it");
            assert_eq!(arrows_shot(&mut s, 1.0), 1, "{kind:?}: one arrow");
            assert_eq!(s.mobs[0].hp, full - 1, "{kind:?}: it costs one hp");
            assert_eq!(arrows_shot(&mut s, 6.0), 0, "{kind:?}: one opening arrow per mob");
            assert!(s.mobs_out() == 0 || s.mobs[0].hp < full - 1, "{kind:?}: then the sword");
        }
    }

    #[test]
    fn the_opening_arrow_waits_for_the_range_and_skips_what_the_sword_reaches() {
        for (gap, shoots) in [(-20.0, false), (-45.0, true), (-100.0, true), (-130.0, false)] {
            let mut s = with_a_mob(5, gap);
            s.open_fire();
            assert_eq!(s.warrior.aiming(), shoots, "a slime {gap} px away");
        }
    }

    #[test]
    fn an_opening_arrow_that_kills_warms_him_like_the_sword() {
        let mut s = with_a_bat(5, -80.0);
        s.mobs[0].hp = 1;
        s.warrior.warmth = 0.5;
        assert_eq!(arrows_shot(&mut s, 1.2), 1);
        assert_eq!(s.mobs_out(), 0, "shot down");
        assert!(s.warrior.warmth > 0.5 + KILL_WARMTH * 0.8, "warmer: {}", s.warrior.warmth);
    }

    #[test]
    fn no_shot_of_his_own_frozen_held_tumbling_or_sliding_nor_at_a_mob_in_a_lesson() {
        let still = |what: &str, set: &dyn Fn(&mut Scene)| {
            let mut s = with_a_mob(5, -80.0);
            s.owl = Some(owl::Owl::new(true, 240.0, 20.0));
            s.owl.as_mut().unwrap().x = 60.0;
            set(&mut s);
            s.open_fire();
            assert!(s.shot.is_none() && !s.mobs[0].shot_at, "{what}");
            assert!(!s.owl.as_ref().unwrap().shot_at, "{what}");
        };
        still("frozen", &|s| s.warrior.act = warrior::Act::Frozen);
        still("held by the magic hand", &|s| s.lift_warrior = Some(hand::Lift::new(60.0)));
        still("tumbling", &|s| s.warrior.tumble());
        still("sliding", &|s| s.warrior_run = Some(slide::Run::new(1.0, slide::V_START, 10.0)));
        still("bow already out", &|s| {
            s.warrior.shoot(0.0);
            s.shot = None;
            s.mobs[0].shot_at = false;
        });
        let mut s = with_a_mob(5, -80.0);
        s.open_fire();
        assert!(s.warrior.aiming() && s.mobs[0].shot_at, "free, he shoots");

        // In a lesson the arrow at a mob is the right answer's alone (#385).
        let mut s = with_a_mob(5, -80.0);
        s.practicing = true;
        s.open_fire();
        assert!(s.shot.is_none() && !s.mobs[0].shot_at, "no opening arrow in a lesson");
    }

    /// An owl flying over the middle of a 240 px scene.
    fn owl_overhead(s: &mut Scene) {
        let mut o = owl::Owl::new(true, 240.0, 20.0);
        o.x = 60.0;
        s.owl = Some(o);
    }

    #[test]
    fn in_a_lesson_he_shoots_the_owl_once_a_pass() {
        // #424: the owl comes with deep snow, mostly while the learner practises.
        let mut s = Scene::new(240, 135, 5, Commitment::Steady.pace(), true);
        s.practicing = true;
        owl_overhead(&mut s);
        let mut shot = 0;
        let mut startled = false;
        while s.owl.is_some() {
            let flying = s.arrows.len();
            s.step(1.0 / 30.0);
            shot += s.arrows.len().saturating_sub(flying);
            startled |= s.owl.as_ref().is_some_and(owl::Owl::startled);
        }
        assert_eq!(shot, 1, "one arrow a pass, in a lesson too");
        assert!(startled, "the arrow startles it");
        assert_eq!(s.tally, Tally { owl_arrows: 1, owl_startled: 1, ..Tally::default() }, "the tally says so");
    }

    #[test]
    fn the_tally_tells_a_right_answers_arrow_from_an_opening_one() {
        let mut s = with_a_mob(5, -80.0);
        assert_eq!(arrows_shot(&mut s, 1.0), 1);
        assert_eq!(s.tally.opening_arrows, 1, "his own opening arrow");
        let mut far = with_a_mob(5, 60.0);
        far.practicing = true;
        right_answer(&mut far);
        arrows_shot(&mut far, 1.0);
        assert_eq!((far.tally.answer_arrows, far.tally.opening_arrows), (1, 0), "the lesson's arrow");
    }

    #[test]
    fn a_right_answer_while_he_aims_at_the_owl_gets_its_arrow_at_once() {
        let kill_time = |owl_first: bool| {
            let mut s = with_a_mob(5, 60.0);
            s.practicing = true;
            owl_overhead(&mut s);
            if owl_first {
                s.open_fire();
                assert!(s.warrior.aiming(), "the bow is out for the owl");
                assert_eq!(s.shot.map(|(_, a)| a), Some(Aim::Owl));
            } else {
                s.owl.as_mut().unwrap().shot_at = true;
            }
            right_answer(&mut s);
            assert_eq!(s.shot.map(|(_, a)| a), Some(Aim::Mob { lethal: true }), "the lesson's arrow takes the bow");
            let mut frames = 0;
            let mut owl_free = false;
            while s.mobs_out() > 0 {
                s.step(1.0 / 30.0);
                frames += 1;
                assert!(frames < 90, "the mob falls");
                let lethal_flying = s.arrows.iter().any(|a| a.aim_at == Aim::Mob { lethal: true });
                if lethal_flying {
                    assert_ne!(s.shot.map(|(_, a)| a), Some(Aim::Owl), "no owl shot while the lesson's arrow flies");
                }
                owl_free |= s.owl.as_ref().is_some_and(|o| !o.shot_at);
            }
            (frames, owl_free)
        };
        let (with_owl, owl_free) = kill_time(true);
        let (without, _) = kill_time(false);
        assert_eq!(with_owl, without, "the owl shot never delays the right answer's arrow");
        assert!(owl_free, "the owl it gave up on can be shot again this pass");
    }

    #[test]
    fn a_fight_that_ends_with_the_owl_overhead_gets_the_owl_shot() {
        let mut s = with_a_mob(5, 20.0);
        owl_overhead(&mut s);
        s.warrior.foe = Some(s.mobs[0].center());
        s.open_fire();
        assert!(!s.warrior.aiming(), "a mob to fight comes first");
        s.mobs.clear();
        s.warrior.foe = None;
        s.open_fire();
        assert_eq!(s.shot.map(|(_, a)| a), Some(Aim::Owl), "then the owl, the same pass");
    }

    #[test]
    fn with_no_mob_to_fight_he_shoots_the_owl_once_a_pass_and_it_only_startles() {
        let mut s = Scene::new(240, 135, 5, Commitment::Steady.pace(), true);
        let mut o = owl::Owl::new(true, 240.0, 20.0);
        o.x = 60.0;
        s.owl = Some(o);
        let mut startled = false;
        let mut shot = 0;
        while s.owl.is_some() {
            let flying = s.arrows.len();
            s.step(1.0 / 30.0);
            shot += s.arrows.len().saturating_sub(flying);
            startled |= s.owl.as_ref().is_some_and(owl::Owl::startled);
        }
        assert_eq!(shot, 1, "one arrow a pass");
        assert!(startled, "the arrow startles it");

        let mut s = with_a_mob(5, 20.0);
        s.owl = Some(owl::Owl::new(true, 240.0, 20.0));
        s.owl.as_mut().unwrap().x = 60.0;
        s.warrior.foe = Some(s.mobs[0].center());
        s.open_fire();
        assert!(!s.warrior.aiming(), "a mob to fight comes first");
    }

    #[test]
    fn a_startled_owl_drops_the_same_snow() {
        let pass = |startle: bool| {
            let mut s = snowed(3, owl::PILE_LEVEL * 0.8);
            s.next_owl = 1000.0;
            let mut o = owl::Owl::new(true, 240.0, 20.0);
            o.shot_at = true; // only the startle differs between the two passes
            s.owl = Some(o);
            for frame in 0.. {
                if frame == 90 && startle {
                    s.owl.as_mut().unwrap().startle();
                }
                s.step(1.0 / 30.0);
                if s.owl.is_none() && s.snowballs.is_empty() {
                    break;
                }
            }
            (0..240).map(|x| s.snow.height_at(x as f32)).collect::<Vec<f32>>()
        };
        assert_eq!(pass(false), pass(true));
    }

    #[test]
    fn with_no_mob_out_a_right_answer_is_unchanged() {
        let mut s = Scene::new(240, 135, 5, Commitment::Steady.pace(), true);
        right_answer(&mut s);
        assert!(!s.warrior.finishing());
        assert_eq!(s.warrior.act, warrior::Act::Cheer);
        assert_eq!(s.warrior.bubble.as_ref().unwrap().text, T::WarriorWarm.get(s.native));
    }

    #[test]
    fn the_finishing_strike_never_changes_the_melt() {
        let mut plain = Scene::new(240, 135, 5, Commitment::Steady.pace(), true);
        let mut fought = with_a_mob(5, 6.0);
        for s in [&mut plain, &mut fought] {
            s.snow.add(120.0, 30.0, 200.0);
            right_answer(s);
        }
        assert_eq!(fought.mobs_out(), 0);
        let heights = |s: &Scene| (0..240).map(|x| s.snow.height_at(x as f32)).collect::<Vec<f32>>();
        assert_eq!(heights(&plain), heights(&fought));
    }

    #[test]
    fn the_warrior_fights_off_a_mob_wave() {
        let mut s = Scene::new(240, 135, 10, Commitment::Chill.pace(), true);
        s.spawn_mobs();
        assert!(s.mobs_out() >= 1);
        let mut fought = false;
        for _ in 0..(40 * 30) {
            s.step(1.0 / 30.0);
            fought |= s.warrior.act == warrior::Act::Fight;
        }
        assert!(fought);
        assert_eq!(s.mobs_out(), 0, "all mobs defeated");
        assert_ne!(s.warrior.act, warrior::Act::Frozen);
    }

    #[test]
    fn pausing_swallows_the_world_and_resuming_returns_it_unchanged() {
        let mut s = Scene::new(240, 135, 11, Commitment::Relentless.pace(), true);
        run(&mut s, 60.0);
        let snow = s.snow.fill();
        let mut before = Canvas::new(240, 135);
        s.draw(&mut before);
        s.set_paused(true);
        run(&mut s, 3.0);
        assert!(s.swallowed());
        let mut during = Canvas::new(240, 135);
        s.draw(&mut during);
        assert!(during.opaque_in(0, 0, 240, 135) < before.opaque_in(0, 0, 240, 135) / 10, "screen is clean");
        run(&mut s, 120.0);
        assert!((s.snow.fill() - snow).abs() < 1e-6, "nothing happens while paused");
        s.set_paused(false);
        run(&mut s, 0.6);
        assert!(!s.swallowed());
        run(&mut s, 1.0);
        let mut after = Canvas::new(240, 135);
        s.draw(&mut after);
        assert!(after.opaque_in(0, 0, 240, 135) > before.opaque_in(0, 0, 240, 135) / 2, "everything came back");
        run(&mut s, 30.0);
        assert!(s.snow.fill() >= snow, "the mage is back at work");
    }

    #[test]
    fn window_mode_orb_is_clickable_and_shows_the_hole_when_paused() {
        let mut s = Scene::new(240, 135, 12, Commitment::Steady.pace(), false);
        s.show_orb = true;
        s.hole = (12.0, 12.0);
        assert_eq!(s.poke(12.0, 12.0), Poke::Orb);
        s.set_paused(true);
        run(&mut s, 3.0);
        let mut c = Canvas::new(240, 135);
        s.draw(&mut c);
        assert_eq!(c.get(12, 12), Some(hex(0x05030d)), "black hole in the orb");
    }

    #[test]
    fn the_magic_hand_lifts_the_mage_who_complains_and_falls_when_released() {
        let mut s = Scene::new(240, 135, 13, Commitment::Steady.pace(), true);
        run(&mut s, 1.0);
        let (mx, feet) = (s.mage.x + 8.0, s.feet_y(s.mage.x + 8.0));
        assert_eq!(s.grab_at(mx, feet - 10.0), Some(hand::Who::Mage));
        assert!(crate::lang::Lines::MageHeld.get(Native::PtBr).contains(&s.mage_bubble().unwrap()), "pissy");
        s.hand_move(150.0, 40.0);
        let before = s.snow.fill();
        run(&mut s, 3.0);
        assert!((s.mage.x - 142.0).abs() < 2.0, "carried along");
        assert!(s.snow.fill() <= before + 1e-3 || s.cubes_in_flight() == 0, "no throwing while dangling");
        s.release();
        run(&mut s, 2.0);
        assert!(s.holding().is_none());
        let mut c = Canvas::new(240, 135);
        s.draw(&mut c);
    }

    #[test]
    fn the_warrior_is_shy_but_a_frozen_one_cannot_be_lifted() {
        let mut s = Scene::new(240, 135, 14, Commitment::Steady.pace(), true);
        let (wx, feet) = (s.warrior.x + 6.0, s.feet_y(s.warrior.x + 6.0));
        assert_eq!(s.grab_at(wx, feet - 8.0), Some(hand::Who::Warrior));
        assert!(
            crate::lang::Lines::WarriorHeld
                .get(Native::PtBr)
                .contains(&s.warrior.bubble.as_ref().unwrap().text.as_str())
        );
        s.set_hand(false);
        assert!(s.holding().is_none(), "turning the hand off drops him");
        run(&mut s, 2.0);
        s.warrior.warmth = 0.001;
        s.snow.dust(100.0);
        run(&mut s, 3.0);
        assert_eq!(s.warrior.act, warrior::Act::Frozen);
        let feet = s.feet_y(s.warrior.x + 6.0);
        assert_eq!(s.grab_at(s.warrior.x + 6.0, feet - 8.0), None);
    }

    #[test]
    fn grabbing_empty_space_does_nothing_but_shows_the_hand() {
        let mut s = Scene::new(240, 135, 15, Commitment::Steady.pace(), true);
        assert_eq!(s.grab_at(120.0, 5.0), None);
        assert!(s.hand.is_some());
    }

    #[test]
    fn mage_holds_fire_while_you_practice() {
        let mut s = Scene::new(240, 135, 4, Commitment::Relentless.pace(), true);
        s.set_practicing(true);
        run(&mut s, 30.0);
        assert_eq!(s.cubes_in_flight(), 0);
        assert_eq!(s.laid.1, 0.0, "no cubes should have landed");
    }

    #[test]
    fn the_warrior_eventually_builds_a_fire_when_cold() {
        let mut s = Scene::new(240, 135, 5, Commitment::Relentless.pace(), true);
        let mut saw_fire = false;
        for _ in 0..(200 * 30) {
            s.step(1.0 / 30.0);
            saw_fire |= !s.fires.is_empty();
        }
        assert!(saw_fire);
    }

    #[test]
    fn overlay_mode_leaves_the_desktop_visible_and_window_mode_paints_everything() {
        let mut overlay = Scene::new(200, 120, 6, Commitment::Steady.pace(), true);
        let mut window = Scene::new(200, 120, 6, Commitment::Steady.pace(), false);
        run(&mut overlay, 5.0);
        run(&mut window, 5.0);
        let (mut a, mut b) = (Canvas::new(200, 120), Canvas::new(200, 120));
        overlay.draw(&mut a);
        window.draw(&mut b);
        assert!(a.opaque_in(0, 0, 200, 120) < 200 * 120 / 4);
        assert_eq!(b.opaque_in(0, 0, 200, 120), 200 * 120);
    }

    #[test]
    fn same_seed_renders_identical_frames() {
        let mut a = Scene::new(160, 90, 9, Commitment::Steady.pace(), false);
        let mut b = Scene::new(160, 90, 9, Commitment::Steady.pace(), false);
        run(&mut a, 8.0);
        run(&mut b, 8.0);
        let (mut ca, mut cb) = (Canvas::new(160, 90), Canvas::new(160, 90));
        a.draw(&mut ca);
        b.draw(&mut cb);
        assert_eq!(ca.bytes(), cb.bytes());
    }

    #[test]
    fn resize_keeps_the_world_running() {
        let mut s = Scene::new(200, 120, 7, Commitment::Steady.pace(), false);
        run(&mut s, 30.0);
        s.resize(320, 180);
        run(&mut s, 5.0);
        let mut c = Canvas::new(320, 180);
        s.draw(&mut c);
        assert_eq!(c.opaque_in(0, 0, 320, 180), 320 * 180);
    }

    fn falling(s: &Scene) -> usize {
        s.flakes.iter().filter(|f| f.falling).count()
    }

    /// Falling count matches the curve, give or take the few surplus flakes
    /// still finishing their fall after the level dipped.
    fn on_curve(s: &Scene) -> bool {
        let target = snowfall(s.flakes.len(), s.pace.snowfall);
        falling(s).abs_diff(target) <= s.flakes.len() / 50
    }

    #[test]
    fn the_snowfall_is_the_commitment_s_share_of_the_pool() {
        assert_eq!(snowfall(1000, 0.25), 250);
        assert_eq!(snowfall(1000, 0.5), 500);
        assert_eq!(snowfall(1000, 1.0), 1000);
        assert_eq!(snowfall(1000, 7.0), 1000, "clamped");
        assert_eq!(snowfall(1000, 0.0), 6, "never fewer than a handful");
        assert_eq!(snowfall(4, 0.0), 4, "a tiny pool falls whole");
    }

    #[test]
    fn it_snows_as_hard_as_the_commitment_says_however_buried_the_screen() {
        // #180: real snow does not fall harder because the ground is white.
        let mut s = Scene::new(480, 270, 2, Commitment::Steady.pace(), true);
        run(&mut s, 30.0);
        let clear = falling(&s);
        s.snow.dust(1000.0); // a full pile
        run(&mut s, 60.0);
        assert!(s.freeze_level() > 0.55);
        assert_eq!(falling(&s), clear, "as hard on a buried screen");
        let chill = Scene::new(480, 270, 2, Commitment::Chill.pace(), true);
        let blizzard = Scene::new(480, 270, 2, Commitment::Relentless.pace(), true);
        let (light, heavy) = (falling(&chill), falling(&blizzard));
        assert!(light * 4 <= heavy, "light vs heavy: {light} vs {heavy}");
    }

    #[test]
    fn a_clear_screen_starts_with_a_light_snowfall_already_in_the_air() {
        let s = Scene::new(480, 270, 1, Commitment::Chill.pace(), true);
        assert_eq!(falling(&s), snowfall(s.flakes.len(), s.pace.snowfall));
        let high = s.flakes.iter().filter(|f| f.falling && f.y > s.h as f32 * 0.5).count();
        assert!(high > 0, "spread over the screen, not all waiting at the top");
    }

    #[test]
    fn as_the_screen_freezes_new_flakes_enter_from_the_sky() {
        let mut s = Scene::new(480, 270, 2, Commitment::Chill.pace(), true);
        let before: Vec<bool> = s.flakes.iter().map(|f| f.falling).collect();
        s.snow.dust(1000.0); // a full pile
        s.step(1.0 / 30.0);
        for (f, was) in s.flakes.iter().zip(before) {
            if f.falling && !was {
                assert!(f.y <= 1.0, "a new flake starts at the top, got y={}", f.y);
            }
        }
        run(&mut s, 120.0);
        let level = s.freeze_level();
        assert!(level > 0.55, "a full pile alone is ~0.6 of the freeze level, got {level}");
        assert!(on_curve(&s), "{} falling at level {level}", falling(&s));
    }

    /// A screen in heavy snowfall, many flakes in the air (no lesson on).
    fn snowing() -> Scene {
        let mut s = Scene::new(480, 270, 3, Commitment::Chill.pace(), true);
        s.snow.dust(4000.0);
        run(&mut s, 60.0);
        assert!(falling(&s) > 50, "{} flakes falling", falling(&s));
        s
    }

    #[test]
    fn under_the_sun_the_falling_snow_melts_and_the_pile_does_not_grow() {
        let mut s = snowing();
        s.sun();
        let mut total = s.snow.total();
        for frame in 0..(SUN_SECONDS * 30.0) as usize {
            s.step(1.0 / 30.0);
            assert!(s.snow.total() <= total + 1e-3, "the pile grew under the sun at frame {frame}");
            total = s.snow.total();
            if frame as f32 >= 2.0 * 30.0 {
                assert_eq!(falling(&s), 0, "a flake still falls {:.1} s into the sun", frame as f32 / 30.0);
            }
        }
    }

    #[test]
    fn a_flake_melted_by_the_sun_leaves_steam_where_it_was() {
        let mut s = snowing();
        s.sun();
        let mut melted = 0;
        for _ in 0..60 {
            let before: Vec<(f32, f32, bool)> = s.flakes.iter().map(|f| (f.x, f.y, f.falling)).collect();
            let ground = s.ground_y();
            s.step(1.0 / 30.0);
            for (f, &(x, y, was)) in s.flakes.iter().zip(&before) {
                // High in the air it can only have melted, not landed.
                if was && !f.falling && y < ground - s.h as f32 * 0.5 {
                    melted += 1;
                    let near = |p: &&Particle| (p.x - x).abs() < 2.0 && (p.y - y).abs() < 2.0;
                    let steam = s.particles.iter().filter(near).any(|p| p.kind == Kind::Steam);
                    assert!(steam, "no steam where the flake at ({x}, {y}) melted");
                }
            }
        }
        assert!(melted > 10, "{melted} flakes melted high in the air");
    }

    #[test]
    fn after_the_sun_the_snowfall_comes_back_on_its_curve() {
        let mut s = snowing();
        s.sun();
        run(&mut s, SUN_SECONDS + 0.5);
        assert!(!s.sun_active());
        run(&mut s, 120.0);
        assert!(on_curve(&s), "{} falling at level {}", falling(&s), s.freeze_level());
        assert!(s.flakes.iter().filter(|f| f.falling).all(|f| f.y < s.h as f32), "every flake is on screen");
    }

    #[test]
    fn melting_thins_the_snowfall_as_flakes_land_never_mid_air() {
        let mut s = Scene::new(480, 270, 3, Commitment::Chill.pace(), true);
        s.snow.dust(1000.0);
        run(&mut s, 120.0);
        let full = falling(&s);
        s.snow.melt(1.0);
        s.step(1.0 / 30.0);
        assert!(falling(&s) as f32 > full as f32 * 0.95, "no flake vanishes in the air");
        run(&mut s, 120.0);
        assert!(on_curve(&s), "{} falling at level {}", falling(&s), s.freeze_level());
    }

    fn pile(s: &Scene) -> f32 {
        s.snow.fill() * s.snow.width() as f32 * s.snow.cap()
    }

    #[test]
    fn every_flake_that_lands_stays_as_one_pixel_of_snow() {
        let mut s = Scene::new(480, 270, 5, Commitment::Chill.pace(), true);
        let all = s.flakes.len();
        let before = pile(&s);
        let mut landed = 0;
        for _ in 0..(60 * 30) {
            landed += s.fall_flakes(1.0 / 30.0, all);
            s.time += 1.0 / 30.0;
        }
        assert!(landed > 300, "enough landings to measure, got {landed}");
        let added = pile(&s) - before;
        assert!((added - landed as f32).abs() < 0.5, "{landed} grains landed, the pile grew {added}");
    }

    #[test]
    fn flakes_stay_on_screen_until_they_land() {
        let mut s = Scene::new(480, 270, 8, Commitment::Chill.pace(), true);
        let all = s.flakes.len();
        for _ in 0..(90 * 30) {
            s.fall_flakes(1.0 / 30.0, all);
            s.time += 1.0 / 30.0;
            for f in s.flakes.iter().filter(|f| f.falling) {
                assert!((0.0..s.w as f32).contains(&f.x), "flake left the screen sideways at x={}", f.x);
                assert!(f.y <= s.h as f32, "flake fell through the floor at y={}", f.y);
            }
        }
    }

    #[test]
    fn practicing_stops_new_flakes_but_those_in_the_air_still_land() {
        let mut s = Scene::new(480, 270, 6, Commitment::Relentless.pace(), true);
        let in_air = falling(&s);
        s.set_practicing(true);
        let before = pile(&s);
        run(&mut s, 60.0);
        assert_eq!(falling(&s), 0, "no new snowfall while you practice");
        let added = pile(&s) - before;
        // Only the commitment's share stays (#187), and a deepening pile melts a few in (#170).
        let settled = in_air as f32 * s.pace.settle_share;
        assert!(
            added <= in_air as f32 + 0.5 && added >= settled * 0.9,
            "the {in_air} flakes in the air settled, pile grew {added}"
        );
    }

    /// The warrior frozen on the right side of a steep peak, with no new ice or waves (#489).
    fn frozen_on_a_slope(seed: u64) -> Scene {
        let mut s = Scene::new(240, 135, seed, Commitment::Chill.pace(), true);
        s.snow = slide::peak(240, s.snow.cap(), 120.0, 0.8, 34.0);
        s.set_practicing(true);
        s.warrior.x = 140.0 - warrior::WIDTH as f32 / 2.0;
        s.warrior.act = warrior::Act::Frozen;
        s
    }

    #[test]
    fn monsters_go_past_a_frozen_warrior_and_leave_the_screen() {
        for seed in 0..12 {
            let mut s = frozen_on_a_slope(seed);
            // A monster's own pace tells it from the others; where it was 10 s ago.
            let mut was: Vec<(u32, f32)> = Vec::new();
            for i in 0..(150 * 30) {
                if i % (15 * 30) == 0 && i < 60 * 30 {
                    s.spawn_mobs();
                }
                if i % (10 * 30) == 0 {
                    for m in &s.mobs {
                        if let Some((_, x)) = was.iter().find(|(id, _)| *id == m.pace.to_bits()) {
                            assert!((m.x - x).abs() >= 2.0, "seed {seed}, {} s: {:?} stands at {x}", i / 30, m.kind);
                        }
                    }
                    was = s.mobs.iter().map(|m| (m.pace.to_bits(), m.x)).collect();
                }
                s.step(1.0 / 30.0);
                assert!(s.mobs.iter().all(Mob::fighting), "seed {seed}: they leave, nobody dies");
            }
            assert!(s.mobs.is_empty(), "seed {seed}: {} never left", s.mobs.len());
            assert_eq!(s.warrior.act, warrior::Act::Frozen);
        }
    }

    #[test]
    fn slimes_that_meet_head_on_by_a_frozen_warrior_get_past_each_other() {
        let mut s = frozen_on_a_slope(1);
        s.snow = snow::Snow::new(240, s.snow.cap());
        for x in [-10.0, 242.0] {
            s.add_mob(mobs::Kind::Slime, x, if x < 0.0 { 1.0 } else { -1.0 });
        }
        run(&mut s, 45.0);
        assert!(s.mobs.is_empty(), "stuck at {:?}", s.mobs.iter().map(|m| m.x).collect::<Vec<_>>());
    }

    #[test]
    fn monsters_still_on_screen_turn_back_to_the_warrior_once_he_thaws() {
        let mut s = frozen_on_a_slope(2);
        for (kind, x) in [(mobs::Kind::Slime, 190.0), (mobs::Kind::Bat, 60.0)] {
            s.add_mob(kind, x, if x > 140.0 { 1.0 } else { -1.0 });
        }
        run(&mut s, 1.0);
        assert!(s.mobs[0].x > 190.0 && s.mobs[1].x < 60.0, "both on their way out");
        let (slime, bat) = (s.mobs[0].x, s.mobs[1].x);
        (s.warrior.act, s.warrior.warmth) = (warrior::Act::Wander, 1.0);
        run(&mut s, 0.5);
        assert!(s.mobs[0].x < slime && s.mobs[1].x > bat, "both after him again");
    }

    #[test]
    fn a_slime_that_rolls_down_to_the_warrior_stops_bites_and_can_be_killed() {
        let (mut rolled, mut bitten) = (false, false);
        for seed in 0..6 {
            let mut s = frozen_on_a_slope(seed);
            (s.warrior.act, s.warrior.warmth) = (warrior::Act::Wander, 1.0);
            s.add_mob(mobs::Kind::Slime, 112.0, 1.0);
            let mut warmth = s.warrior.warmth;
            for _ in 0..(40 * 30) {
                s.step(1.0 / 30.0);
                let wc = s.warrior.x + warrior::WIDTH as f32 / 2.0;
                for m in s.mobs.iter().filter(|m| m.fighting()) {
                    rolled |= m.rolling();
                    assert!(!m.rolling() || (m.center() - wc).abs() > m.reach - 1.0, "seed {seed}: rolls on over him");
                }
                bitten |= s.warrior.warmth < warmth - 0.05;
                warmth = s.warrior.warmth;
            }
            assert_eq!(s.mobs_out(), 0, "seed {seed}: he wins the fight");
        }
        assert!(rolled && bitten, "rolled {rolled}, bitten {bitten}");
    }

    #[test]
    fn an_arrow_finds_a_slime_on_the_roll() {
        let mut s = frozen_on_a_slope(3);
        s.warrior.x = 180.0;
        (s.warrior.act, s.warrior.warmth) = (warrior::Act::Wander, 1.0);
        s.add_mob(mobs::Kind::Slime, 118.0, 1.0);
        run(&mut s, 0.4);
        assert!(s.mobs[0].rolling(), "on its way down");
        let (from, at) = ((180.0, 60.0), s.mob_point(&s.mobs[0]));
        s.arrows.push(Arrow::new(from, at).shot_at(Aim::Mob { lethal: true }));
        run(&mut s, 0.5);
        assert_eq!(s.mobs_out(), 0, "the arrow follows it down and kills it");
    }

    /// Waves over many seeds: where each mob starts, relative to its side.
    fn waves(n: u64) -> Vec<Vec<f32>> {
        (0..n)
            .map(|seed| {
                let mut s = Scene::new(240, 135, seed, Commitment::Chill.pace(), true);
                s.spawn_mobs();
                s.mobs.iter().map(|m| m.x).collect()
            })
            .collect()
    }

    #[test]
    fn a_wave_arrives_spread_out_not_in_a_fixed_formation() {
        let mut gaps = Vec::new();
        for wave in waves(200) {
            let mut left: Vec<f32> = wave.iter().copied().filter(|x| *x < 0.0).collect();
            left.sort_by(f32::total_cmp);
            gaps.extend(left.windows(2).map(|w| w[1] - w[0]));
        }
        assert!(gaps.len() > 20, "enough multi-mob waves: {}", gaps.len());
        let fixed = gaps.iter().filter(|g| (**g - 14.0).abs() < 0.5).count();
        assert!(fixed * 10 < gaps.len(), "still mostly 14 px apart: {fixed}/{}", gaps.len());
        let (lo, hi) = gaps.iter().fold((f32::MAX, f32::MIN), |(l, h), g| (l.min(*g), h.max(*g)));
        assert!(hi - lo > 30.0, "arrival gaps barely vary: {lo}..{hi}");
    }

    #[test]
    fn some_waves_come_from_both_sides() {
        let multi: Vec<Vec<f32>> = waves(300).into_iter().filter(|w| w.len() > 1).collect();
        let both = multi.iter().filter(|w| w.iter().any(|x| *x < 0.0) && w.iter().any(|x| *x > 240.0)).count();
        let share = both as f32 / multi.len() as f32;
        assert!((0.1..0.4).contains(&share), "{both} of {} multi-mob waves split", multi.len());
    }

    #[test]
    fn the_wind_holds_a_side_for_minutes_then_turns_and_gusts_around_its_mean() {
        let at = |t: f32| wind(t, WIND, GUST);
        let samples: Vec<f32> = (0..6000).map(|i| at(i as f32 * WIND_TURN_S / 6000.0)).collect();
        assert!(samples.iter().any(|&v| v > WIND), "gusts past the mean, blowing right");
        assert!(samples.iter().any(|&v| v < -WIND), "and blowing left");
        assert!(samples.iter().all(|v| v.abs() <= WIND + GUST + 1e-3));
        let mean = samples.iter().sum::<f32>() / samples.len() as f32;
        assert!(mean.abs() < WIND * 0.05, "no side is favored over a cycle: {mean}");
        let quarter = WIND_TURN_S / 4.0;
        assert!((0..120).all(|s| at(quarter - 60.0 + s as f32) > 0.0), "it holds its side for minutes");
        let seconds: Vec<f32> = (0..50).map(|i| at(quarter + i as f32 * 0.1)).collect();
        let (lo, hi) = seconds.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
        assert!(hi - lo >= GUST * 0.5, "gusts swing it within 5 s: {lo}..{hi}");
    }

    #[test]
    fn the_wind_keeps_the_flakes_spread_over_the_whole_width() {
        // #183: the wind carries the flakes across, yet no side of the screen is left empty.
        let mut s = Scene::new(480, 270, 7, Commitment::Relentless.pace(), true);
        s.time = WIND_TURN_S / 4.0; // blowing hard to the right
        let mut thirds = [0usize; 3];
        for _ in 0..(60 * 30) {
            s.fall_flakes(1.0 / 30.0, s.flakes.len());
            s.time += 1.0 / 30.0;
            for f in s.flakes.iter().filter(|f| f.falling) {
                thirds[((f.x / 160.0) as usize).min(2)] += 1;
            }
        }
        let (lo, hi) = (*thirds.iter().min().unwrap(), *thirds.iter().max().unwrap());
        assert!(lo * 10 >= hi * 8, "flakes per third: {thirds:?}");
    }

    /// Fills the ground pile up to the 30% line, where the crystals start to grow.
    fn bury_to_the_line(s: &mut Scene) {
        s.snow.set_limit(s.snow.cap());
        let line = s.h as f32 * ICE_LINE;
        for x in 0..s.w {
            while s.snow.height_at(x as f32) < line && s.snow.add_grain(x as f32) {}
        }
    }

    /// Buries the pile to `share` of its way from the ice line to a full screen (#488).
    fn bury_past_the_line(s: &mut Scene, share: f32) {
        s.snow.set_limit(s.snow.cap());
        let line = s.h as f32 * ICE_LINE;
        let want = line + (s.snow.cap() - line) * share;
        for x in 0..s.w {
            while s.snow.height_at(x as f32) < want - 0.5 && s.snow.add_grain(x as f32) {}
        }
    }

    #[test]
    fn past_the_line_the_pile_keeps_rising_until_it_fills_the_screen_from_the_bottom() {
        // #488: nothing sticks to the top, every column ends at 85% of the height.
        let mut s = Scene::new(240, 135, 4, Commitment::Relentless.pace(), true);
        let full = s.h as f32 * SNOW_TOP;
        let (mut level, mut t, mut line_at) = (s.freeze_level(), 0.0, None);
        while s.snow.mean() < full - 0.5 && t < 8.0 * 3600.0 {
            s.step(0.1);
            t += 0.1;
            let now = s.freeze_level();
            assert!(now >= level - 2e-3, "the level fell from {level} to {now} while the snow only builds up");
            level = now;
            if line_at.is_none() && s.pile_level() >= 1.0 {
                assert!((now - LINE_LEVEL).abs() < 0.02, "0.6 at the ice line: {now}");
                line_at = Some(t);
            }
        }
        assert!(line_at.is_some_and(|l| l < t), "the line at {line_at:?}, full at {t}");
        // No campfire of his: it keeps a hollow under itself.
        s.warrior.act = warrior::Act::Frozen;
        run(&mut s, 600.0);
        for x in 0..s.w {
            let h = s.snow.height_at(x as f32);
            assert!((full - 1.5..=full + 0.01).contains(&h), "column {x} ends at {h}, not {full}");
        }
        assert!(s.freeze_level() > 0.99, "a full screen is at 1: {}", s.freeze_level());
    }

    #[test]
    fn while_nobody_practices_the_pile_never_slows_to_a_stop_on_its_way_up() {
        // #499: a drift at 60% of the height stood still for 20 minutes, losing
        // what fell on it, and the pile crept up to the ice line. At 960x540,
        // the learner's screen.
        for c in [Commitment::Committed, Commitment::Relentless] {
            let mut s = Scene::new(960, 540, 1, c.pace(), true);
            let (mut mean, mut rises) = (0.0, Vec::new());
            while s.freeze_level() < 0.8 {
                for _ in 0..6000 {
                    s.step(0.1);
                }
                let now = s.snow.mean() / 540.0;
                rises.push(now - mean);
                mean = now;
            }
            let slowest = rises.iter().copied().fold(1.0, f32::min);
            // A deep pile keeps less of what lands (`DEEP_PILE_SLOWDOWN`): about half, never a third.
            assert!(slowest > rises[0] * 0.5, "{c:?}: share of the screen every 10 min: {rises:.3?}");
        }
    }

    #[test]
    fn what_lands_on_a_peak_as_tall_as_it_gets_goes_to_the_snow_beside_it() {
        let mut s = Scene::new(480, 270, 1, Commitment::Relentless.pace(), true);
        s.snow.dust(20.0);
        s.limit_the_peaks();
        let before = s.snow.total();
        for _ in 0..5000 {
            assert!(s.snow.add_grain(100.0), "nothing is lost below the ice line either (#499)");
        }
        assert!((s.snow.total() - before - 5000.0).abs() < 1.0);
        assert!(s.snow.peak() <= 20.0 + 270.0 * PEAK_OVER + 0.01, "and no peak passes its limit: {}", s.snow.peak());
    }

    #[test]
    fn a_harder_commitment_neither_speeds_the_flakes_up_nor_crowds_the_sky_past_committed() {
        // #499: the blizzard of the hardest level got in the way of reading.
        let moved = |c: Commitment| {
            let mut s = Scene::new(960, 540, 3, c.pace(), true);
            s.time = WIND_TURN_S / 4.0; // the wind at its hardest
            s.flakes.truncate(50);
            s.flakes.iter_mut().for_each(|f| (f.x, f.y, f.falling) = (300.0, 10.0, true));
            s.fall_flakes(0.5, 50);
            s.flakes.iter().map(|f| (f.x, f.y)).collect::<Vec<_>>()
        };
        let in_air = |c: Commitment| falling(&Scene::new(960, 540, 3, c.pace(), true));
        for c in [Commitment::Chill, Commitment::Steady, Commitment::Relentless] {
            assert_eq!(moved(c), moved(Commitment::Committed), "{c:?}");
            assert!(in_air(c) <= in_air(Commitment::Committed), "{c:?}: {} flakes", in_air(c));
        }
    }

    /// The snow of `s` alone, as drawn over the desktop.
    fn snow_drawn(s: &Scene) -> Canvas {
        let mut c = Canvas::new(s.w, s.h);
        s.blanket.borrow_mut().draw(&mut c, &s.snow, s.ground_y() as i32, 0.0, s.transparent);
        c
    }

    #[test]
    fn snow_only_lies_on_the_pile_never_up_the_sides_or_along_the_top() {
        // #488: the side walls used to freeze over with snow that fell nowhere near them.
        for weather in [false, true] {
            let pace = Commitment::Relentless.pace();
            let mut s =
                if weather { Scene::weather(240, 135, 4, pace, true) } else { Scene::new(240, 135, 4, pace, true) };
            s.set_freeze_target(0.9);
            bury_past_the_line(&mut s, 0.2);
            for _ in 0..20 {
                run(&mut s, 30.0);
                s.frost_burst(3.0, 30.0); // a friend bursting right by the edge
                let c = snow_drawn(&s);
                for x in 0..s.w {
                    let rim = (s.feet_y(x as f32).round() as i32 - 1).max(0);
                    assert_eq!(c.opaque_in(x, 0, 1, rim), 0, "snow over the pile at column {x} (weather: {weather})");
                }
            }
        }
    }

    #[test]
    fn the_glass_grows_its_crystals_slowly_past_the_line() {
        let mut s = Scene::new(480, 270, 4, Commitment::Chill.pace(), true);
        bury_to_the_line(&mut s);
        assert_eq!(s.glass_ice(), 0.0, "clear glass up to the line");
        let mut grown = 0.0;
        for share in [0.1, 0.2, GLASS_FULL_AT + 0.02] {
            bury_past_the_line(&mut s, share);
            assert!(s.glass_ice() > grown, "more ice at {share}: {} after {grown}", s.glass_ice());
            grown = s.glass_ice();
        }
        assert_eq!(grown, 1.0);
        s.snow.melt(0.1);
        assert!(s.glass_ice() > 0.0 && s.glass_ice() < 1.0, "an answer thaws part of it: {}", s.glass_ice());
    }

    #[test]
    fn on_a_full_screen_everyone_stands_inside_it() {
        for (w, h) in [(480, 270), (960, 540)] {
            for transparent in [true, false] {
                let mut s = Scene::new(w, h, 3, Commitment::Steady.pace(), transparent);
                bury_past_the_line(&mut s, 1.0);
                s.set_practicing(true);
                run(&mut s, 2.0);
                for (who, x, width, tall) in [
                    ("frost mage", s.mage.x, mage::WIDTH, mage::HEIGHT),
                    ("fire mage", s.pyro.x, mage::WIDTH, mage::HEIGHT),
                    ("warrior", s.warrior.x, warrior::WIDTH, warrior::HEIGHT),
                ] {
                    let top = s.feet_y(x + width as f32 / 2.0) - tall as f32;
                    assert!(top >= 2.0, "{w}x{h}: the {who}'s head is at row {top}");
                    assert!(x >= 0.0 && x + width as f32 <= w as f32, "{w}x{h}: the {who} is at {x}");
                }
            }
        }
    }

    #[test]
    fn a_right_answer_melts_the_same_share_of_a_full_screen() {
        let mut s = Scene::new(480, 270, 3, Commitment::Steady.pace(), true);
        bury_past_the_line(&mut s, 1.0);
        let snow = s.snow.total();
        s.impact(240.0, 30.0, s.pace.melt_fraction, Spell::Fireball);
        let left = 1.0 - s.pace.melt_fraction;
        assert!((s.snow.total() / snow - left).abs() < 0.03, "{} of the pile left", s.snow.total() / snow);
    }

    /// The cost of one step, printed, not judged: it depends on the machine (#488).
    /// `cargo test --release --lib step_costs -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement, run by hand in release"]
    fn step_costs() {
        for (name, share) in [("clear", None), ("line", Some(0.0)), ("full", Some(1.0))] {
            let mut s = Scene::new(960, 540, 3, Commitment::Steady.pace(), true);
            if let Some(share) = share {
                bury_past_the_line(&mut s, share);
            }
            run(&mut s, 2.0);
            let (mut step, mut draw) = (0.0, 0.0);
            let mut c = Canvas::new(960, 540);
            for _ in 0..600 {
                let t = std::time::Instant::now();
                s.step(1.0 / 30.0);
                step += t.elapsed().as_secs_f64();
                let t = std::time::Instant::now();
                s.draw(&mut c);
                draw += t.elapsed().as_secs_f64();
            }
            println!("{name}: step {:.3} ms, draw {:.3} ms", step / 0.6, draw / 0.6);
        }
    }

    /// Minutes from a clear screen to the ice line and to a full screen, per commitment (#488).
    #[test]
    #[ignore = "a measurement, run by hand in release"]
    fn fill_times() {
        for c in [Commitment::Chill, Commitment::Steady, Commitment::Committed, Commitment::Relentless] {
            let mut s = Scene::new(480, 270, 7, c.pace(), true);
            let (mut t, mut line) = (0.0, 0.0);
            while s.freeze_level() < 0.99 && t < 24.0 * 3600.0 {
                s.step(0.1);
                t += 0.1;
                if line == 0.0 && s.pile_level() >= 1.0 {
                    line = t / 60.0;
                }
            }
            println!("{c:?}: line {line:.0} min, full {:.0} min", t / 60.0);
        }
    }

    #[test]
    fn a_flake_blown_off_one_side_comes_back_on_the_other() {
        // #183: blown off one side, a flake comes back in on the other.
        let mut s = Scene::new(480, 270, 9, Commitment::Relentless.pace(), true);
        let all = s.flakes.len();
        let before = pile(&s);
        let mut landed = 0;
        for _ in 0..(120 * 30) {
            landed += s.fall_flakes(1.0 / 30.0, all);
            s.time += 1.0 / 30.0;
        }
        assert!((pile(&s) - before - landed as f32).abs() < 0.5, "what settled is on the pile");
        assert!(landed > 0);
    }

    #[test]
    fn peaks_may_rise_past_the_ice_line_it_is_the_mean_that_counts() {
        let mut s = Scene::new(480, 270, 3, Commitment::Chill.pace(), true);
        let line = s.h as f32 * ICE_LINE;
        for _ in 0..(line + 20.0) as i32 {
            s.snow.add_grain(240.0);
        }
        assert!(s.snow.height_at(240.0) > line + 10.0, "a peak climbs past the line: {}", s.snow.height_at(240.0));
        assert!(s.pile_level() < 1.0, "one peak is not the pile at the line");
        for x in 0..s.w {
            while s.snow.height_at(x as f32) < line {
                s.snow.add_grain(x as f32);
            }
        }
        assert!(s.pile_level() >= 1.0, "the whole pile at the line is");
    }

    #[test]
    fn an_ice_cube_leaves_its_own_pixels_at_any_pixel_scale() {
        // #180: a cube is drawn the same size at any scale, so it leaves the same snow.
        let left = |w: i32, h: i32| {
            let mut s = Scene::new(w, h, 3, Commitment::Steady.pace(), true);
            s.shatter(w as f32 / 2.0, h as f32 / 2.0);
            s.snow.total()
        };
        let (small, big) = (left(480, 270), left(960, 540));
        assert!((big - small).abs() < 0.01 && small <= ice::cube_pixels(), "480x270 {small} vs 960x540 {big}");
    }

    /// Buries the ground as deep as it goes.
    fn bury(s: &mut Scene) {
        s.snow.dust(1000.0);
    }

    #[test]
    fn the_in_scene_orb_stays_on_top_of_deep_snow_and_the_hud() {
        let mut s = Scene::new(120, 90, 16, Commitment::Steady.pace(), false);
        s.show_orb = true;
        s.hole = (10.0, 10.0);
        bury(&mut s);
        s.hud.toast("Snowlearner · Constante · ajuda/painel: H", 5.0);
        let mut c = Canvas::new(120, 90);
        s.draw(&mut c);
        let mut orb = Canvas::new(120, 90);
        vortex::draw_orb(&mut orb, s.hole, ORB_R, s.time, false, s.orb_look());
        let (mut drawn, mut covered) = (0, 0);
        for y in 0..20 {
            for x in 0..20 {
                if let Some(p) = orb.get(x, y).filter(|p| p[3] != 0) {
                    drawn += 1;
                    covered += usize::from(c.get(x, y) != Some(p));
                }
            }
        }
        assert!(drawn > 100, "orb pixels: {drawn}");
        assert_eq!(covered, 0, "{covered} of {drawn} orb pixels hidden");
        assert_eq!(s.poke(10.0, 10.0), Poke::Orb, "still clickable under the snow");
    }

    #[test]
    fn over_the_desktop_deep_snow_leaves_the_panel_window_uncovered() {
        let mut s = Scene::new(240, 135, 17, Commitment::Steady.pace(), true);
        bury(&mut s);
        s.warrior.say("Uma frase bem comprida para cobrir o painel", 9.0);
        s.keep_clear = Some((150, 60, 80, 70)); // the panel window, in scene pixels
        let mut c = Canvas::new(240, 135);
        s.draw(&mut c);
        assert_eq!(c.opaque_in(150, 60, 80, 70), 0, "snow painted over the panel window");
        assert!(c.opaque_in(0, 100, 140, 35) > 0, "the rest of the screen still has its snow");
        let mut w = Scene::weather(240, 135, 17, Commitment::Steady.pace(), true);
        w.set_freeze_target(1.0);
        w.keep_clear = Some((150, 60, 80, 70));
        for _ in 0..(60 * 30) {
            w.step(1.0 / 30.0);
        }
        let mut cw = Canvas::new(240, 135);
        w.draw(&mut cw);
        assert_eq!(cw.opaque_in(150, 60, 80, 70), 0, "the panel on another monitor stays clear too");
        s.keep_clear = Some((-20, 120, 80, 80)); // partly off screen
        s.draw(&mut c);
    }

    /// #636: 3840x2400 puts a scale-4 orb window over a scale-2 overlay, at the top-right corner.
    #[test]
    fn the_status_line_drawn_by_the_scene_stays_out_of_the_orb_window() {
        let mut s = Scene::new(1920, 1200, 17, Commitment::Steady.pace(), true);
        s.orb_r = ORB_R * 4.0 / 2.0;
        s.hole = (1886.0, 46.0); // the window at (3728, 48), 88 px, in scene pixels
        assert_eq!(s.orb_rect(), (1864, 24, 44, 44));
        s.hud.stats = Some(hud::Stats {
            done: 0,
            goal: 10,
            combo: 0,
            label: "EN · todos os temas".into(),
            to_reward: 3,
            reward: hud::Reward::Sun,
            streak: None,
        });
        let mut c = Canvas::new(1920, 1200);
        s.draw(&mut c);
        let mut bare = Canvas::new(1920, 1200);
        s.hud.stats = None;
        s.draw(&mut bare);
        let (x, y, w, h) = s.orb_rect();
        assert_eq!(c.opaque_in(x, y, w, h), bare.opaque_in(x, y, w, h), "the status line under the orb window");
        assert!(c.opaque_in(1600, 0, 264, 60) > bare.opaque_in(1600, 0, 264, 60), "it is drawn left of the orb");
    }

    #[test]
    fn over_the_desktop_deep_snow_leaves_the_orb_window_uncovered_and_clickable() {
        let mut s = Scene::new(240, 135, 17, Commitment::Steady.pace(), true);
        s.hole = (226.0, 14.0); // the orb window's default corner
        bury(&mut s);
        s.warrior.x = 220.0;
        s.warrior.say("Uma frase bem comprida para cobrir o canto da tela", 9.0);
        let mut c = Canvas::new(240, 135);
        s.draw(&mut c);
        let r = (s.orb_r * 2.0) as i32;
        let (hx, hy) = (s.hole.0 as i32, s.hole.1 as i32);
        let mut over = 0;
        for y in hy - r..=hy + r {
            for x in hx - r..=hx + r {
                if ((x - hx).pow(2) + (y - hy).pow(2)) <= r * r {
                    over += c.opaque_in(x, y, 1, 1);
                }
            }
        }
        assert_eq!(over, 0, "{over} scene pixels painted over the orb window");
        assert!(s.orb_at(226.0, 14.0), "the orb's spot answers clicks in overlay mode too");
        assert!(!s.orb_at(120.0, 60.0));
    }

    /// Steps 1 s; returns (ever sliding, slide lines said, how far it moved).
    fn ride(s: &mut Scene, mage: bool) -> (bool, usize, f32) {
        let x0 = if mage { s.mage.x } else { s.warrior.x };
        let (mut slid, mut lines) = (false, 0);
        for _ in 0..30 {
            s.step(1.0 / 30.0);
            let (sliding, bubble, line) = if mage {
                (s.mage.sliding, &mut s.mage.bubble, T::MageSlide.get(Native::PtBr))
            } else {
                (s.warrior.sliding, &mut s.warrior.bubble, T::WarriorSlide.get(Native::PtBr))
            };
            slid |= sliding;
            if bubble.as_ref().is_some_and(|b| b.text == line) {
                lines += 1;
                *bubble = None; // a second shout would show up again
            }
        }
        let x1 = if mage { s.mage.x } else { s.warrior.x };
        (slid, lines, (x1 - x0).abs())
    }

    fn on_a_peak(seed: u64, mage: bool, slope: f32) -> Scene {
        let mut s = Scene::new(240, 135, seed, Commitment::Steady.pace(), true);
        let at = if mage { s.mage.x + mage::WIDTH as f32 / 2.0 } else { s.warrior.x + warrior::WIDTH as f32 / 2.0 };
        s.snow = slide::peak(240, s.snow.cap(), at, slope, 28.0);
        // A clear sky: new flakes start at the top, too far to land on the peak during a ride.
        for f in &mut s.flakes {
            f.falling = false;
        }
        s
    }

    #[test]
    fn the_warrior_slides_down_a_steep_pile_and_shouts_once() {
        let (slid, lines, moved) = ride(&mut on_a_peak(18, false, 0.8), false);
        assert!(slid, "slides instead of walking");
        assert_eq!(lines, 1, "one shout per slide");
        assert!(moved > 12.0, "faster than his walk: {moved}");
    }

    #[test]
    fn the_warrior_walks_down_a_gentle_pile() {
        let (slid, lines, moved) = ride(&mut on_a_peak(18, false, 0.25), false);
        assert!(!slid);
        assert_eq!(lines, 0);
        assert!(moved < 8.0, "walking pace: {moved}");
    }

    /// #476: a run started just below the crest carried him back down the side
    /// he had climbed, over and over.
    #[test]
    fn the_warrior_gets_over_a_sharp_crest_to_where_he_is_heading() {
        for (from, to) in [(95.0, 150.0), (145.0, 90.0)] {
            let mut s = Scene::new(240, 135, 18, Commitment::Steady.pace(), true);
            s.set_practicing(true); // no new snowfall or ice
            for f in &mut s.flakes {
                f.falling = false;
            }
            let half = warrior::WIDTH as f32 / 2.0;
            s.snow = slide::peak(240, s.snow.cap(), 120.0, 1.0, 28.0);
            s.warrior.x = from - half;
            s.warrior.walk_to(to - half);
            let side = (from - 120.0_f32).signum();
            // 25 px at his walk of 7 px/s, and as much again to spare.
            let over = (0..(8 * 30)).any(|_| {
                s.step(1.0 / 30.0);
                (s.warrior.x + half - 120.0) * side < -5.0
            });
            assert!(over, "from {from} to {to}: still at {}", s.warrior.x + half);
        }
    }

    #[test]
    fn the_frost_mage_slides_down_a_steep_pile_and_shouts_once() {
        let (slid, lines, moved) = ride(&mut on_a_peak(19, true, 0.8), true);
        assert!(slid);
        assert_eq!(lines, 1);
        assert!(moved > 12.0, "{moved}");
    }

    #[test]
    fn the_frost_mage_walks_down_a_gentle_pile() {
        let (slid, lines, _) = ride(&mut on_a_peak(19, true, 0.25), true);
        assert!(!slid);
        assert_eq!(lines, 0);
    }

    /// #477: the frost mage, sliding down his peak, `frames` into the run.
    fn mage_mid_slide(frames: usize) -> Scene {
        let mut s = on_a_peak(19, true, 0.8);
        (s.next_throw, s.next_summon, s.next_icicles, s.next_owl) = (1e6, 1e6, 1e6, 1e6);
        for _ in 0..frames {
            s.step(1.0 / 30.0);
        }
        assert!(s.mage_run.is_some() && s.mage.sliding, "on his way down");
        s
    }

    #[test]
    fn the_frost_mage_throws_his_ice_without_stopping_his_slide() {
        let (mut s, mut plain) = (mage_mid_slide(5), mage_mid_slide(5));
        let from = s.mage.x;
        s.next_throw = 0.0; // falls due mid-run
        while s.cubes.is_empty() {
            s.step(1.0 / 30.0);
            plain.step(1.0 / 30.0);
            assert!(s.mage.busy(), "casting until the ice leaves");
            assert!(s.mage.sliding, "still on his way down");
            assert_eq!(s.mage.x, plain.mage.x, "as fast as a run without a throw");
        }
        assert!((s.mage.x - from).abs() > 10.0, "{from} to {}", s.mage.x);
        let off = s.cubes[0].x - (s.mage.x + mage::WIDTH as f32 / 2.0);
        assert!(off.abs() < mage::WIDTH as f32, "the ice leaves the hand where he is now: {off} px off");
    }

    #[test]
    fn the_frost_mage_rides_his_snowboard_down_and_still_throws_ice() {
        let mut s = mage_mid_slide(5);
        s.next_throw = 0.0;
        let mut board = 0;
        while s.cubes.is_empty() {
            s.step(1.0 / 30.0);
            assert!(s.mage.sliding && s.mage.act != mage::Act::Board, "a plain slide, not the away ride");
            board += 1;
            assert!(board < 600, "he throws while sliding");
        }
        let mut c = crate::render::canvas::Canvas::new(mage::WIDTH + 16, 60);
        s.mage.x = 8.0;
        s.mage.draw(&mut c, 50.0, 0.0);
        assert!(c.opaque_in(8, 48, mage::WIDTH, 2) >= 16, "the deck is under his boots mid-throw");
    }

    #[test]
    fn the_frost_mage_summons_without_stopping_his_slide() {
        let (mut s, mut plain) = (mage_mid_slide(5), mage_mid_slide(5));
        s.cast_skill(Skill::Friend);
        while s.friends.is_empty() {
            s.step(1.0 / 30.0);
            plain.step(1.0 / 30.0);
            assert_eq!(s.mage.x, plain.mage.x, "as fast as a run without a summon");
        }
        assert_eq!(s.mage.act, mage::Act::Walk);
    }

    #[test]
    fn a_cast_outlives_the_slide_and_never_starts_one() {
        // The run ends mid-cast: he finishes it standing.
        let mut s = mage_mid_slide(5);
        s.cast_skill(Skill::Friend);
        s.mage_run = None;
        let x = s.mage.x;
        loop {
            s.step(1.0 / 30.0);
            if !s.friends.is_empty() {
                break;
            }
            assert!(!s.mage.sliding && s.mage.x == x, "a steep pile, but he is busy");
            assert!(s.mage_run.is_none());
        }
    }

    /// A lesson stops him, whatever he is doing on the way down.
    #[test]
    fn a_lesson_starting_while_he_casts_on_the_slide_leaves_him_watching() {
        for summon in [false, true] {
            let mut s = mage_mid_slide(5);
            if summon {
                s.cast_skill(Skill::Friend)
            } else {
                s.mage.start_throw(false)
            }
            s.step(1.0 / 30.0);
            s.set_practicing(true);
            let x = s.mage.x;
            run(&mut s, 2.0);
            assert_eq!((s.mage.act, s.mage.x), (mage::Act::Watch, x), "summon: {summon}");
            assert!(s.mage_run.is_none());
        }
    }

    /// #477: the warrior, sliding down his peak, `frames` into the run.
    fn warrior_mid_slide(frames: usize) -> Scene {
        let mut s = on_a_peak(18, false, 0.8);
        s.next_mobs = 1e6;
        for _ in 0..frames {
            s.step(1.0 / 30.0);
        }
        assert!(s.warrior_run.is_some() && s.warrior.sliding, "on his way down");
        s
    }

    #[test]
    fn a_cold_warrior_lights_his_campfire_only_once_his_run_is_over() {
        let (mut s, mut warm) = (warrior_mid_slide(5), warrior_mid_slide(5));
        s.warrior.warmth = 0.4;
        loop {
            s.step(1.0 / 30.0);
            warm.step(1.0 / 30.0);
            if warm.warrior_run.is_none() {
                break;
            }
            assert!(s.warrior_run.is_some(), "cold or not, the run goes on");
            assert_eq!((s.warrior.act, s.warrior.x), (warrior::Act::Wander, warm.warrior.x));
        }
        assert!(s.fires.is_empty());
        // A fall at the end of the run comes first.
        let lit = (0..(6 * 30)).any(|_| {
            s.step(1.0 / 30.0);
            !s.fires.is_empty()
        });
        assert!(lit, "still cold: he lights it then");
    }

    #[test]
    fn the_warrior_skis_past_a_lit_campfire() {
        let mut s = warrior_mid_slide(5);
        s.warrior.warmth = 0.6;
        let feet = s.warrior.x + warrior::WIDTH as f32 / 2.0;
        let fire = feet + s.warrior.dir * 20.0;
        s.fires.push(Fire::new(fire));
        let dir = s.warrior.dir;
        while s.warrior_run.is_some() {
            assert_eq!(s.warrior.act, warrior::Act::Wander, "no stop on the way");
            s.step(1.0 / 30.0);
        }
        let past = (s.warrior.x + warrior::WIDTH as f32 / 2.0 - fire) * dir;
        assert!(past > 0.0, "{past} px past the fire");
    }

    #[test]
    fn the_snowboard_heads_downhill_on_a_deep_pile_and_never_on_a_shallow_one() {
        for (side, down) in [(1.0, -1.0), (-1.0, 1.0)] {
            let mut s = snowed(3, 0.8);
            let center = s.mage.x + mage::WIDTH as f32 / 2.0;
            s.snow.add(center + side * BOARD_LOOK, 30.0, 6.0);
            s.idle_nudge("inglês");
            assert_eq!(s.mage.act, mage::Act::Board);
            assert_eq!(s.mage.dir, down, "away from the higher side");
        }
        let mut s = snowed(3, owl::PILE_LEVEL * 0.8);
        s.idle_nudge("inglês");
        assert_ne!(s.mage.act, mage::Act::Board);
        assert_eq!(s.mage_bubble(), Some(T::MageIdle.get(Native::PtBr)));
    }

    #[test]
    fn a_tumble_changes_no_snow() {
        let mut s = on_a_peak(18, false, 0.8);
        s.set_practicing(true); // no new snowfall or ice
        for _ in 0..(6.0 * 30.0) as i32 {
            s.step(1.0 / 30.0); // the last flakes land
        }
        s.warrior.act = warrior::Act::Wander;
        s.warrior.tumble();
        let before = s.snow.total();
        for _ in 0..(warrior::TUMBLE_S * 30.0) as i32 {
            s.step(1.0 / 30.0);
            assert_eq!(s.warrior.act, warrior::Act::Tumble);
        }
        assert_eq!(s.snow.total(), before);
    }

    /// Tumbles out of 12 seeds when the warrior's run starts at `speed` with his feet at `x`, on bare ground.
    fn tumbles_from(x: f32, speed: f32) -> usize {
        (0..12)
            .filter(|seed| {
                let mut s = Scene::new(240, 135, *seed, Commitment::Steady.pace(), true);
                s.warrior.x = x - warrior::WIDTH as f32 / 2.0;
                s.warrior_run = Some(slide::Run::new(1.0, speed, 0.0));
                (0..60).any(|_| {
                    s.step(1.0 / 30.0);
                    s.warrior.act == warrior::Act::Tumble
                })
            })
            .count()
    }

    /// Steps `s` for `seconds`: every sound queued, in order.
    fn heard_for(s: &mut Scene, seconds: f32) -> Vec<Sound> {
        let mut heard = vec![];
        for _ in 0..(seconds * 30.0) as i32 {
            s.step(1.0 / 30.0);
            heard.extend(s.take_sounds());
        }
        heard
    }

    #[test]
    fn a_right_answers_strike_and_arrow_are_heard_even_outside_a_lesson() {
        let mut s = with_a_mob(5, 6.0);
        right_answer(&mut s);
        let heard = s.take_sounds();
        assert_eq!(heard.iter().filter(|&&x| x == Sound::Swing).count(), 1, "the finishing strike: {heard:?}");
        assert!(heard.contains(&Sound::Impact(Spell::Fireball)), "with the spell's hit");

        let mut s = with_a_mob(5, -60.0);
        right_answer(&mut s);
        let mut heard = s.take_sounds();
        heard.extend(heard_for(&mut s, 1.5));
        assert_eq!(s.mobs_out(), 0, "shot down");
        let count = |x: Sound| heard.iter().filter(|&&h| h == x).count();
        assert_eq!((count(Sound::ArrowLoose), count(Sound::ArrowHit)), (1, 1), "{heard:?}");
        assert_eq!(count(Sound::Swing), 0, "an arrow, not a sword");
    }

    #[test]
    fn outside_a_lesson_his_own_fight_shots_and_falls_are_silent() {
        let mut s = with_a_mob(5, -80.0);
        s.owl = Some(owl::Owl::new(true, 240.0, 20.0));
        assert_eq!(heard_for(&mut s, 8.0), vec![], "an opening arrow, the owl and plain swings, unheard");
        let mut s = on_a_peak(18, false, 0.8);
        assert_eq!(heard_for(&mut s, 4.0), vec![], "a slide, unheard");
    }

    #[test]
    fn in_a_lesson_each_slide_and_fall_is_heard_once_and_plain_swings_never() {
        // A mob he fights with plain swings (he shoots nothing of his own in a lesson, #385).
        let mut s = with_a_mob(5, 6.0);
        s.set_practicing(true);
        assert_eq!(heard_for(&mut s, 4.0), vec![], "plain swings");
        // A slide: one sound per run, not one per frame.
        let mut s = on_a_peak(18, false, 0.8);
        s.set_practicing(true);
        let (mut runs, mut slides) = (0, 0);
        for _ in 0..(4.0 * 30.0) as i32 {
            let riding = s.warrior_run.is_some();
            s.step(1.0 / 30.0);
            runs += usize::from(!riding && s.warrior_run.is_some());
            slides += s.take_sounds().iter().filter(|&&x| x == Sound::Slide).count();
        }
        assert!(runs >= 1 && slides == runs, "{slides} slide sounds for {runs} runs");
        // A fall at the end of a fast run.
        let (mut falls, mut thuds) = (0, 0);
        for seed in 0..12 {
            let mut s = Scene::new(240, 135, seed, Commitment::Steady.pace(), true);
            s.set_practicing(true);
            s.warrior.x = 220.0 - warrior::WIDTH as f32 / 2.0;
            s.warrior_run = Some(slide::Run::new(1.0, slide::V_MAX, 0.0));
            for _ in 0..60 {
                let was = s.warrior.act;
                s.step(1.0 / 30.0);
                falls += usize::from(was != warrior::Act::Tumble && s.warrior.act == warrior::Act::Tumble);
                thuds += s.take_sounds().iter().filter(|&&x| x == Sound::Tumble).count();
            }
        }
        assert!(falls >= 1 && thuds == falls, "{thuds} thuds for {falls} falls");
    }

    #[test]
    fn nothing_of_the_scene_is_heard_while_listening() {
        let mut s = with_a_mob(5, -80.0);
        s.set_practicing(true);
        s.set_listening(true);
        assert_eq!(heard_for(&mut s, 6.0), vec![]);
        let mut s = with_a_mob(5, 6.0);
        s.set_listening(true);
        right_answer(&mut s);
        assert!(!s.take_sounds().contains(&Sound::Swing));
    }

    #[test]
    fn a_crash_into_the_edge_tumbles_now_and_then_and_a_slow_stop_never() {
        let crashes = tumbles_from(220.0, slide::V_MAX);
        assert!((1..12).contains(&crashes), "now and then, not always: {crashes}/12");
        assert_eq!(tumbles_from(120.0, slide::V_START), 0, "nobody falls standing still");
    }

    #[test]
    fn a_ski_run_carries_him_past_the_foot_of_the_pile_and_faces_the_way_he_goes() {
        let mut s = on_a_peak(18, false, 0.8);
        let top = s.warrior.x + warrior::WIDTH as f32 / 2.0;
        let (mut seen, mut far) = (false, 0.0_f32);
        for _ in 0..(slide::MAX_RUN_S * 30.0) as i32 + 30 {
            s.step(1.0 / 30.0);
            if let Some(run) = s.warrior_run {
                seen = true;
                assert_eq!(s.warrior.dir, run.dir, "faces downhill, not back at his walk");
                assert!(s.warrior.sliding, "on his skis the whole run");
            }
            far = far.max((s.warrior.x + warrior::WIDTH as f32 / 2.0 - top).abs());
        }
        assert!(seen && s.warrior_run.is_none(), "a run that ends");
        // The peak is 28 px at 0.8 px/px: its foot is 35 px away.
        assert!(far > 50.0, "coasts on past the foot of the pile: {far}");
    }

    #[test]
    fn the_snowboard_rides_on_momentum_never_above_where_it_started_then_he_walks() {
        let mut s = snowed(3, 0.8);
        s.set_practicing(true); // no new snowfall under the board
        for f in &mut s.flakes {
            f.falling = false;
        }
        let center = s.mage.x + mage::WIDTH as f32 / 2.0;
        s.snow.add(center - BOARD_LOOK, 30.0, 6.0);
        s.idle_nudge("inglês");
        assert_eq!(s.mage.act, mage::Act::Board);
        let start = s.snow.height_at(center);
        let mut frames = 0;
        while s.mage.act == mage::Act::Board {
            s.step(1.0 / 30.0);
            frames += 1;
            assert!(s.snow.height_at(s.mage.x + mage::WIDTH as f32 / 2.0) <= start, "never above the start");
            assert!(frames as f32 <= (slide::MAX_RUN_S + 0.1) * 30.0, "the ride ends");
        }
        assert!(frames > 15, "a ride, not a hop: {frames} frames");
        assert!(s.mage.x + mage::WIDTH as f32 / 2.0 - center > 20.0, "away from the higher side");
        assert!(!s.mage.busy(), "back to walking (or watching the lesson)");
    }

    #[test]
    fn a_ski_run_moves_no_snow() {
        let mut s = on_a_peak(18, false, 0.8);
        s.set_practicing(true); // no new snowfall or ice
        s.warrior.act = warrior::Act::Frozen; // held still while the last flakes land
        for _ in 0..(6.0 * 30.0) as i32 {
            s.step(1.0 / 30.0);
        }
        s.warrior.act = warrior::Act::Wander;
        s.warrior.warmth = 1.0;
        let before = s.snow.total();
        let mut rode = false;
        for _ in 0..(slide::MAX_RUN_S * 30.0) as i32 {
            s.step(1.0 / 30.0);
            rode |= s.warrior.sliding;
        }
        assert!(rode);
        assert_eq!(s.snow.total(), before);
    }

    /// #660: steps going down both ways from a plateau at column 120: a steep
    /// drop, a kicker 2 px up, then a long gentle run-out to land on.
    fn on_steps(seed: u64) -> Scene {
        let mut s = Scene::new(240, 135, seed, Commitment::Steady.pace(), true);
        (s.next_throw, s.next_summon, s.next_icicles, s.next_owl) = (1e6, 1e6, 1e6, 1e6);
        for f in &mut s.flakes {
            f.falling = false;
        }
        let (mut profile, mut top) = (vec![], 60.0_f32);
        for (columns, slope) in [(15, 0.0), (20, 1.0), (4, -0.5), (60, 0.3), (40, 0.0)] {
            for _ in 0..columns {
                profile.push(top);
                top -= slope;
            }
        }
        s.snow = Snow::new(240, s.snow.cap());
        for x in 0..240 {
            let away = ((x as f32 - 120.0).abs() as usize).min(profile.len() - 1);
            for _ in 0..profile[away].round() as i32 {
                s.snow.add_grain(x as f32);
            }
        }
        s
    }

    #[test]
    fn both_riders_jump_off_a_crest_and_are_drawn_in_the_air() {
        let mut s = on_steps(18);
        let (mc, wc) = (130.0, 110.0);
        s.mage.x = mc - mage::WIDTH as f32 / 2.0;
        s.warrior.x = wc - warrior::WIDTH as f32 / 2.0;
        s.mage_run = Some(slide::Run::new(1.0, slide::V_START, s.snow.height_at(mc)));
        s.warrior_run = Some(slide::Run::new(-1.0, slide::V_START, s.snow.height_at(wc)));
        let (mut mage_up, mut warrior_up) = (0.0_f32, 0.0_f32);
        for _ in 0..(slide::MAX_RUN_S * 30.0) as i32 {
            s.step(1.0 / 30.0);
            let riders = [
                (hand::Who::Mage, s.mage_run, s.mage.x + mage::WIDTH as f32 / 2.0),
                (hand::Who::Warrior, s.warrior_run, s.warrior.x + warrior::WIDTH as f32 / 2.0),
            ];
            for (who, run, center) in riders {
                let air = run.map_or(0.0, |r| r.air());
                assert_eq!(s.feet_of(who), s.feet_y(center) - air, "{who:?} drawn at his height");
                match who {
                    hand::Who::Mage => mage_up = mage_up.max(air),
                    hand::Who::Warrior => warrior_up = warrior_up.max(air),
                }
            }
        }
        assert!(mage_up > 3.0 && warrior_up > 3.0, "both flew: mage {mage_up}, warrior {warrior_up}");
        assert_eq!(s.tally.jumps, 2, "one jump each");
        assert!(s.mage_run.is_none() && s.warrior_run.is_none(), "both runs ended");
    }

    /// #660: every change a jump brings waits for someone in the air, so a
    /// day without one is the day it was.
    #[test]
    fn without_a_crest_taken_at_speed_nobody_leaves_the_snow() {
        for seed in [3, 18, 40] {
            let mut s = snowed(seed, 0.8);
            s.next_owl = 1e6;
            for _ in 0..(60 * 30) {
                s.step(1.0 / 30.0);
                let flying = [s.mage_run, s.warrior_run].iter().flatten().any(|r| r.airborne());
                assert!(!flying, "seed {seed}: in the air at {}", s.time);
            }
            assert_eq!(s.tally.jumps, 0);
        }
    }

    #[test]
    fn a_slide_never_talks_over_what_they_are_already_saying() {
        let mut s = on_a_peak(18, false, 0.8);
        s.warrior.say("Dica importante", 9.0);
        let (slid, lines, _) = ride(&mut s, false);
        assert!(slid);
        assert_eq!(lines, 0);
        assert_eq!(s.warrior.bubble.as_ref().unwrap().text, "Dica importante");
    }

    #[test]
    fn a_slide_shout_waits_while_the_other_one_is_talking() {
        let mut s = on_a_peak(18, false, 0.8);
        s.mage.say("Vou congelar tudo!", 9.0);
        let (slid, lines, _) = ride(&mut s, false);
        assert!(slid);
        assert_eq!(lines, 0, "two bubbles at once overlap on screen");
    }

    /// A scene whose pile is `level` of the way to the ice line, owl summon due now.
    fn snowed(seed: u64, level: f32) -> Scene {
        let mut s = Scene::new(240, 135, seed, Commitment::Chill.pace(), true);
        s.snow.dust(s.h as f32 * ICE_LINE * level);
        s.next_owl = 0.0;
        s
    }

    #[test]
    fn the_ice_owl_never_comes_below_the_snow_threshold() {
        let mut s = snowed(20, owl::PILE_LEVEL * 0.5);
        s.cast_skill(Skill::Owl);
        assert_ne!(s.mage_bubble(), Some(T::MageOwl.get(Native::PtBr)), "no summon on demand either");
        for _ in 0..(20 * 30) {
            let level = s.pile_level();
            let had = s.owl.is_some();
            s.step(1.0 / 30.0);
            if s.owl.is_some() && !had {
                assert!(level >= owl::PILE_LEVEL, "owl came at pile level {level}");
            }
        }
        assert!(s.owl.is_none(), "the pile stayed below the threshold: {}", s.pile_level());
    }

    #[test]
    fn above_the_threshold_the_mage_summons_one_ice_owl_at_a_time_and_it_leaves() {
        let mut s = snowed(21, 0.8);
        let (mut seen, mut said, mut max_balls) = (false, false, 0);
        for _ in 0..(5 * 30) {
            s.step(1.0 / 30.0);
            said |= s.mage_bubble() == Some(T::MageOwl.get(Native::PtBr));
            seen |= s.owl.is_some();
            max_balls = max_balls.max(s.snowballs.len());
            if s.owl.is_some() {
                break;
            }
        }
        assert!(said && seen, "the mage summons the owl");
        assert!(!s.mage.busy());
        s.cast_skill(Skill::Owl);
        assert_eq!(s.mage.act, mage::Act::Walk, "no second owl while one flies");
        let mut left = false;
        for _ in 0..(12 * 30) {
            s.step(1.0 / 30.0);
            max_balls = max_balls.max(s.snowballs.len());
            if s.owl.is_none() {
                left = true;
                break;
            }
        }
        assert!(left, "the owl leaves the screen");
        assert!(max_balls <= owl::MAX_SNOWBALLS, "{max_balls} snowballs at once");
        assert!(s.next_owl > owl::EVERY * 0.5, "then a cooldown: {}", s.next_owl);
    }

    #[test]
    fn the_owls_snowballs_raise_the_pile() {
        let mut with = snowed(22, 0.8);
        let mut without = snowed(22, 0.8);
        for s in [&mut with, &mut without] {
            s.stun_t = 1000.0; // the mage himself throws nothing
        }
        with.owl = Some(owl::Owl::new(true, 240.0, 20.0));
        let mut dropped = false;
        for _ in 0..(10 * 30) {
            with.step(1.0 / 30.0);
            without.step(1.0 / 30.0);
            dropped |= !with.snowballs.is_empty();
        }
        assert!(dropped);
        assert!(with.owl.is_none(), "crossed and left");
        let gain = (with.snow.fill() - without.snow.fill()) * with.snow.width() as f32 * with.snow.cap();
        assert!(gain > 5.0, "snowballs added {gain} px of snow");
    }

    #[test]
    fn a_lesson_stops_the_owls_snowballs() {
        let mut s = snowed(23, 0.8);
        s.owl = Some(owl::Owl::new(true, 240.0, 20.0));
        s.set_practicing(true);
        for _ in 0..(3 * 30) {
            s.step(1.0 / 30.0);
            assert!(s.snowballs.is_empty());
        }
    }

    #[test]
    fn the_owl_still_comes_past_the_ice_line_but_not_once_the_snow_is_up_where_it_flies() {
        // #488: the pile rises past the line now, so its snowballs still add to it.
        let mut s = snowed(24, 1.0);
        s.stun_t = 1000.0;
        s.step(1.0 / 30.0);
        assert!(s.pile_level() >= 0.99, "the pile is at the ice line");
        assert!(s.owl_ready(), "open sky over it");
        s.snow.set_limit(s.snow.cap());
        for _ in 0..90 {
            s.snow.add_grain(120.0);
        }
        assert!(!s.owl_ready(), "a peak at {} of {} rows is in its way", s.snow.peak(), s.h);
        s.cast_skill(Skill::Owl);
        assert_ne!(s.mage_bubble(), Some(T::MageOwl.get(Native::PtBr)), "nor on demand");
    }

    // ---- weather-only scenes (the other monitors in overlay mode) ----

    #[test]
    fn pausing_sucks_the_snow_of_a_weather_screen_into_the_black_hole_and_back() {
        let mut s = Scene::weather(240, 135, 5, Commitment::Steady.pace(), true);
        s.set_freeze_target(0.5);
        let run = |s: &mut Scene, secs: f32| {
            for _ in 0..(secs * 30.0) as i32 {
                s.step(1.0 / 30.0);
            }
        };
        let snow = |s: &Scene| {
            let mut c = Canvas::new(240, 135);
            s.draw(&mut c);
            c.opaque_in(0, 0, 240, 135)
        };
        run(&mut s, 60.0);
        let before = snow(&s);
        assert!(before > 1000, "a pile to suck in: {before}");
        s.hole = (-200.0, 20.0); // the black hole sits on the main monitor, to the left
        s.set_paused(true);
        run(&mut s, 4.0);
        assert!(snow(&s) < before / 10, "paused: the snow is gone into the hole ({} of {before})", snow(&s));
        s.set_paused(false);
        run(&mut s, 4.0);
        assert!(snow(&s) > before / 2, "back after the pause: {} of {before}", snow(&s));
    }

    #[test]
    fn a_weather_screen_never_spawns_actors_whatever_the_freeze() {
        let mut s = Scene::weather(320, 180, 13, Commitment::Relentless.pace(), true);
        s.set_freeze_target(0.9);
        run(&mut s, 240.0);
        assert_eq!(s.mobs_out(), 0, "no mob waves");
        assert_eq!(s.friends_out(), 0, "no summoned friends");
        assert_eq!(s.icicles_falling(), 0, "no icicle rain");
        assert_eq!(s.cubes_in_flight(), 0, "no ice cubes thrown");
        assert!(s.fires.is_empty(), "no warrior lighting fires");
        assert!(!s.pyro.visible(), "no fire mage");
    }

    #[test]
    fn each_spell_and_the_comet_ask_for_one_sound_when_they_land() {
        for spell in [Spell::Spark, Spell::Fireball, Spell::Blaze] {
            let mut s = Scene::new(240, 135, 2, Commitment::Steady.pace(), true);
            s.set_practicing(true);
            run(&mut s, 1.0);
            assert!(s.take_sounds().is_empty());
            assert!(s.pyro.visible());
            s.celebrate(1.0, spell, 0.0);
            let (mut heard, mut flew) = (Vec::new(), false);
            for _ in 0..90 {
                s.step(1.0 / 30.0);
                flew |= !s.fireballs.is_empty();
                let now = s.take_sounds();
                if !now.is_empty() {
                    assert!(flew && s.fireballs.is_empty(), "{spell:?}: the sound comes with the hit, not before");
                }
                heard.extend(now);
            }
            assert_eq!(heard, vec![Sound::Impact(spell)]);
        }
        let mut s = Scene::new(240, 135, 6, Commitment::Steady.pace(), true);
        s.comet();
        let mut heard = Vec::new();
        for _ in 0..150 {
            s.step(1.0 / 30.0);
            let falling = s.comet.as_ref().is_some_and(|c| c.falling());
            let now = s.take_sounds();
            assert!(now.is_empty() || !falling, "no sound while it falls");
            heard.extend(now);
        }
        // The comet's hit, then one soft tick for each fire person it threw (#560).
        assert_eq!(heard.first(), Some(&Sound::Comet), "{heard:?}");
        let ticks = heard.iter().skip(1).filter(|x| **x == Sound::EmberLand).count();
        assert_eq!(heard.len(), 1 + ticks, "nothing else: {heard:?}");
        assert!((4..=comet::MAX_EMBERS).contains(&ticks), "{ticks} fire people");
    }

    /// A practicing scene with a deep pile and an empty sky: nothing adds
    /// snow, so every drop is a melt (#276).
    fn snowy(seed: u64) -> Scene {
        let mut s = Scene::new(240, 135, seed, Commitment::Steady.pace(), true);
        s.set_practicing(true);
        run(&mut s, 1.0);
        s.snow.add(120.0, 30.0, 240.0);
        s.flakes.iter_mut().for_each(|f| f.falling = false);
        s.take_sounds();
        s
    }

    /// Casts `spell` and steps until it lands; returns what it sounded like.
    fn cast_and_land(s: &mut Scene, spell: Spell, land_in: f32) -> (Vec<Sound>, f32) {
        s.celebrate(1.0, spell, land_in);
        let mut t = 0.0;
        loop {
            s.step(1.0 / 60.0);
            t += 1.0 / 60.0;
            let heard = s.take_sounds();
            if !heard.is_empty() {
                return (heard, t);
            }
            assert!(t < 6.0, "the spell never landed");
        }
    }

    #[test]
    fn about_one_cast_in_four_summons_each_rolled_on_its_own() {
        let mut s = snowy(5);
        let casts: Vec<bool> = (0..400).map(|_| s.summon_due(Spell::Fireball)).collect();
        let share = casts.iter().filter(|c| **c).count() as f32 / casts.len() as f32;
        assert!((0.18..0.32).contains(&share), "summoned {share} of the casts");
        // No sequence gives it away (#276 reopened): it can come early and twice in a row.
        assert!(casts[..20].contains(&true), "none in the first 20 casts");
        assert!(casts.windows(2).any(|w| w[0] && w[1]), "never two in a row: a pattern");
        let mut again = snowy(5);
        let replay: Vec<bool> = (0..400).map(|_| again.summon_due(Spell::Fireball)).collect();
        assert_eq!(replay, casts, "the same for a seed");
    }

    #[test]
    fn a_summon_needs_only_snow_and_room_on_screen() {
        let forced = || {
            let mut s = snowy(8);
            s.summon_next();
            s
        };
        let mut comet = forced();
        comet.comet();
        let mut sun = forced();
        sun.sun();
        let mut stunned = forced();
        stunned.stun_t = 3.0;
        for (name, mut s) in [("calm", forced()), ("comet", comet), ("sun", sun), ("stun", stunned)] {
            assert!(s.summon_due(Spell::Fireball), "{name}: it may summon");
        }
        let mut bare = forced();
        bare.snow.melt(1.0);
        assert!(!bare.summon_due(Spell::Fireball), "no snow: the fireball");
        let mut crowded = forced();
        crowded.embers = comet::spawn_embers(60.0, (20.0, 100.0), 0.0, 9, 10.0, 4.0, 6.0, 240.0, &mut crowded.rng);
        assert!(crowded.summon_due(Spell::Spark), "9 + 3 fit");
        crowded.summon_next();
        assert!(!crowded.summon_due(Spell::Fireball), "9 + 4 would pass {MAX_SUMMONED}: the fireball");
    }

    /// How far the snow left may stray from what the build before #560 left (#560):
    /// 1%, so a platform's sin and cos, or a later change to the random draws, do not break it.
    const MELT_TOLERANCE: f32 = 0.01;

    /// The snow left after 4 summons and 2 comets, in px.
    fn snow_left_by_the_fire_people() -> Vec<f32> {
        let mut out = Vec::new();
        for (seed, spell) in [(4, Spell::Spark), (4, Spell::Fireball), (7, Spell::Blaze), (11, Spell::Blaze)] {
            let mut s = snowy(seed);
            s.summon_next();
            cast_and_land(&mut s, spell, 0.0);
            run(&mut s, comet::SUMMON_LIFE + 2.0);
            out.push(s.snow.total());
        }
        for seed in [6, 9] {
            let mut s = Scene::new(240, 135, seed, Commitment::Steady.pace(), true);
            s.set_practicing(true);
            run(&mut s, 1.0);
            s.comet();
            run(&mut s, 20.0);
            out.push(s.snow.total());
        }
        out
    }

    #[test]
    fn hearing_the_fire_people_land_leaves_the_same_snow_as_before() {
        // Measured on the build before #560 (bit for bit, once: see the pull request).
        let before: [f32; 6] = [5781.062, 5314.422, 4731.126, 4731.861, 28.187, 24.448];
        let after = snow_left_by_the_fire_people();
        for (i, (b, a)) in before.iter().zip(&after).enumerate() {
            assert!((a - b).abs() <= MELT_TOLERANCE * b, "case {i}: {a} left, {b} before #560");
        }
    }

    /// Fire people in the air: the spell's, or the comet's when one is falling.
    fn flying_people(s: &Scene) -> usize {
        let comet = s.comet.as_ref().map_or(0, |c| c.embers.iter().filter(|e| e.flying()).count());
        comet + s.embers.iter().filter(|e| e.flying()).count()
    }

    /// Steps `secs` and returns, for every step, the fire people that touched
    /// the snow in it and the landing sounds queued in it (#560).
    fn landings_and_ticks(s: &mut Scene, secs: f32) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for _ in 0..(secs * 60.0) as usize {
            let before = flying_people(s);
            s.step(1.0 / 60.0);
            let after = flying_people(s);
            let ticks = s.take_sounds().iter().filter(|x| **x == Sound::EmberLand).count();
            out.push((before.saturating_sub(after), ticks));
        }
        out
    }

    #[test]
    fn each_summoned_fire_person_is_heard_as_it_touches_the_snow() {
        for (spell, people) in [(Spell::Spark, 3), (Spell::Fireball, 4), (Spell::Blaze, 6)] {
            let mut s = snowy(4);
            s.summon_next();
            cast_and_land(&mut s, spell, 0.0);
            assert_eq!(flying_people(&s), people, "{spell:?}: all in the air");
            let steps = landings_and_ticks(&mut s, 3.0);
            assert!(steps.iter().all(|(landed, ticks)| landed == ticks), "{spell:?}: {steps:?}");
            assert_eq!(steps.iter().map(|x| x.1).sum::<usize>(), people, "{spell:?}: one for each");
            assert_eq!(flying_people(&s), 0);
        }
    }

    #[test]
    fn each_fire_person_of_the_comet_is_heard_as_it_touches_the_snow() {
        let mut s = Scene::new(240, 135, 6, Commitment::Steady.pace(), true);
        s.comet();
        let steps = landings_and_ticks(&mut s, 5.0);
        let (heard, landed): (usize, usize) = steps.iter().fold((0, 0), |a, x| (a.0 + x.1, a.1 + x.0));
        assert!((4..=comet::MAX_EMBERS).contains(&heard), "{heard} ticks");
        assert_eq!(heard, landed);
        assert!(steps.iter().all(|(landed, ticks)| landed == ticks), "{steps:?}");
    }

    #[test]
    fn a_fire_person_landing_after_the_mic_opens_is_silent_and_one_before_it_is_kept() {
        let mut s = snowy(4);
        s.summon_next();
        cast_and_land(&mut s, Spell::Blaze, 0.0);
        while !s.sounds.contains(&Sound::EmberLand) {
            s.step(1.0 / 60.0);
        }
        s.set_listening(true);
        assert!(s.take_sounds().contains(&Sound::EmberLand), "queued before the mic opened: kept");
        assert!(s.embers.iter().any(comet::Ember::flying), "some still in the air");
        run(&mut s, 3.0);
        assert!(s.embers.iter().all(|e| !e.flying()), "they landed");
        assert!(s.take_sounds().is_empty(), "landing while listening: silent");
        let mut c = Scene::new(240, 135, 6, Commitment::Steady.pace(), true);
        c.set_listening(true);
        c.comet();
        run(&mut c, 5.0);
        assert!(c.take_sounds().is_empty());
    }

    #[test]
    fn a_summon_lands_as_fire_people_with_its_own_sound_and_the_fireballs_melt() {
        for (spell, people) in [(Spell::Spark, 3), (Spell::Fireball, 4), (Spell::Blaze, 6)] {
            let mut fire = snowy(4);
            fire.summon_odds = 0.0;
            let before = fire.snow.total();
            assert_eq!(cast_and_land(&mut fire, spell, 0.0).0, vec![Sound::Impact(spell)]);
            let fireball = before - fire.snow.total();

            let mut s = snowy(4);
            s.summon_next();
            let before = s.snow.total();
            assert_eq!(cast_and_land(&mut s, spell, 0.0).0, vec![Sound::Summon(spell)]);
            assert_eq!(s.embers.len(), people, "{spell:?}");
            assert!(s.snow.total() > before - 1e-3, "{spell:?}: nothing melts at once");
            let budget: f32 = s.embers.iter().map(comet::Ember::budget).sum();
            assert!(budget <= fireball + 1e-2, "{spell:?}: {budget} to spend, the fireball melted {fireball}");
            run(&mut s, comet::SUMMON_LIFE + 2.0);
            assert!(s.embers.is_empty(), "{spell:?}: they fade");
            let melted = before - s.snow.total();
            assert!(melted <= fireball + 1e-2, "{spell:?}: summon {melted} > fireball {fireball}");
            assert!(melted > 0.5 * budget, "{spell:?}: they really melt: {melted} of {budget}");
        }
    }

    /// A right answer cast in `form` (#388), stepped until it lands: what it
    /// sounded like, when, how much it melted, and where it flashed.
    fn land_form(seed: u64, spell: Spell, form: Form) -> (Vec<Sound>, f32, f32, (f32, f32)) {
        let mut s = snowy(seed);
        s.summon_odds = 0.0;
        s.form_odds = 0.0;
        s.form_next(form);
        let (before, flashes) = (s.snow.total(), s.flashes.len());
        let (heard, t) = cast_and_land(&mut s, spell, 0.0);
        assert_eq!(s.flashes.len(), flashes + 1, "{form:?} {spell:?}: one flash");
        let f = s.flashes.last().unwrap();
        (heard, t, before - s.snow.total(), (f.x, f.y))
    }

    #[test]
    fn every_form_lands_the_fireballs_hit_when_and_where_it_does() {
        for spell in [Spell::Spark, Spell::Fireball, Spell::Blaze] {
            let (_, t, melted, at) = land_form(4, spell, Form::Fireball);
            // The meteor rain strikes rock by rock (#559) and the flame wave melts
            // a path first (#561): their melt has its own tests.
            for form in Form::NEW.into_iter().filter(|&f| f != Form::MeteorRain) {
                let (heard, ft, fmelted, fat) = land_form(4, spell, form);
                assert_eq!(heard, vec![Sound::Impact(spell)], "{form:?} {spell:?}: the hit's sound, once");
                assert!((ft - t).abs() < 1e-4, "{form:?} {spell:?}: lands at {ft}, the fireball at {t}");
                if form != Form::FlameWave {
                    assert!(
                        (fmelted - melted).abs() < 1e-3,
                        "{form:?} {spell:?}: melts {fmelted}, the fireball {melted}"
                    );
                }
                assert!(
                    (fat.0 - at.0).abs() < 3.0 && (fat.1 - at.1).abs() < 3.0,
                    "{form:?}: flash at {fat:?} vs {at:?}"
                );
            }
        }
    }

    #[test]
    fn the_form_is_drawn_per_cast_and_a_summon_flies_as_a_fireball() {
        let mut s = snowy(5);
        let forms: Vec<Form> = (0..2000).map(|_| s.form_due().0).collect();
        let share = |f: Form| forms.iter().filter(|&&x| x == f).count() as f32 / forms.len() as f32;
        for f in Form::NEW {
            assert!((0.11..0.19).contains(&share(f)), "{f:?}: {}", share(f));
            assert!(share(Form::Fireball) > share(f), "the fireball stays the most common");
        }
        let mut again = snowy(5);
        assert_eq!((0..2000).map(|_| again.form_due().0).collect::<Vec<Form>>(), forms, "the same for a seed");

        // A summon flies as a fireball, whatever form was rolled.
        let mut s = snowy(5);
        s.form_odds = 1.0;
        s.summon_next();
        s.celebrate(1.0, Spell::Fireball, 0.0);
        while s.fireballs.is_empty() {
            s.step(1.0 / 60.0);
        }
        assert!(s.fireballs[0].summon && s.fireballs[0].form == Form::Fireball);
        // A form asked for (the README clip) is that form, never a summon.
        let mut s = snowy(5);
        s.summon_odds = 1.0;
        s.form_next(Form::Phoenix);
        s.celebrate(1.0, Spell::Fireball, 0.0);
        while s.fireballs.is_empty() {
            s.step(1.0 / 60.0);
        }
        assert!(!s.fireballs[0].summon && s.fireballs[0].form == Form::Phoenix);
    }

    #[test]
    fn every_form_is_drawn_on_screen_at_every_tier_and_its_embers_go_within_a_second() {
        for spell in [Spell::Spark, Spell::Fireball, Spell::Blaze] {
            for form in Form::NEW {
                let mut s = snowy(6);
                s.summon_odds = 0.0;
                s.form_next(form);
                s.celebrate(1.0, spell, 0.0);
                let mut most = 0;
                let mut landed = false;
                for _ in 0..(3.0 * 60.0) as i32 {
                    s.step(1.0 / 60.0);
                    if let Some(fb) = s.fireballs.first() {
                        let mut c = Canvas::new(s.w, s.h);
                        s.draw_spell(&mut c, fb);
                        assert!(c.bytes().chunks(4).all(|p| p[3] == 0 || p[3] == 255), "{form:?} {spell:?}: 1-bit");
                        most = most.max(c.bytes().chunks(4).filter(|p| p[3] == 255).count());
                    }
                    if most > 0 && s.fireballs.is_empty() {
                        landed = true;
                        break;
                    }
                }
                assert!(landed && most >= 12, "{form:?} {spell:?}: {most} px at most");
                run(&mut s, 1.05);
                let left = s.particles.iter().filter(|p| p.kind == Kind::Ember).count();
                assert_eq!(left, 0, "{form:?} {spell:?}: embers a second after the hit");
            }
        }
    }

    /// The rain by strength, as the issue fixes it (#559): rocks, seconds
    /// between two of them, and the crater's radius and depth (px).
    const RAINS: [(Spell, usize, f32, f32, f32); 3] = [
        (Spell::Spark, 3, 0.35, 16.0, 6.0),
        (Spell::Fireball, 4, 0.28, 20.0, 8.0),
        (Spell::Blaze, 6, 0.20, 24.0, 10.0),
    ];

    /// One rock of a rain striking: when, its sound, where it flashed, where
    /// the frost mage was, and every column of snow just before and after.
    struct Strike {
        t: f32,
        sound: Sound,
        x: f32,
        him: f32,
        before: Vec<f32>,
        after: Vec<f32>,
    }

    fn columns(s: &Scene) -> Vec<f32> {
        (0..s.w).map(|x| s.snow.height_at(x as f32)).collect()
    }

    fn mage_at(s: &Scene) -> f32 {
        s.mage.x + mage::WIDTH as f32 / 2.0
    }

    /// `snowy` on the learner's screen (480x270), a pile of `depth` px all over.
    fn wide(seed: u64, depth: f32) -> Scene {
        let mut s = Scene::new(480, 270, seed, Commitment::Relentless.pace(), true);
        s.set_practicing(true);
        run(&mut s, 1.0);
        s.flakes.iter_mut().for_each(|f| f.falling = false);
        s.snow = Snow::new(480, snow_cap(270, true));
        s.snow.dust(depth);
        s.take_sounds();
        s
    }

    /// Casts `spell` as `form` and steps until it is over, `each` seeing the
    /// scene before every frame: its strikes, told by their sounds.
    fn strikes(s: &mut Scene, spell: Spell, form: Form, land_in: f32, mut each: impl FnMut(&mut Scene)) -> Vec<Strike> {
        s.summon_odds = 0.0;
        s.form_next(form);
        s.celebrate(1.0, spell, land_in);
        let (mut all, mut t, mut flew) = (Vec::new(), 0.0, false);
        while !flew || !(s.fireballs.is_empty() || s.rain_left() == Some(0.0)) {
            each(s);
            let before = columns(s);
            s.step(1.0 / 60.0);
            t += 1.0 / 60.0;
            assert!(t < 8.0, "{form:?} {spell:?}: it never ended");
            flew |= !s.fireballs.is_empty();
            for sound in s.take_sounds().into_iter().filter(|x| matches!(x, Sound::Impact(_) | Sound::RockHit)) {
                let x = s.flashes.last().expect("a strike flashes").x;
                all.push(Strike { t, sound, x, him: mage_at(s), before: before.clone(), after: columns(s) });
            }
        }
        all
    }

    /// A meteor rain of `spell` from start to end.
    fn rain(s: &mut Scene, spell: Spell) -> Vec<Strike> {
        strikes(s, spell, Form::MeteorRain, 0.0, |_| {})
    }

    #[test]
    fn every_rock_is_heard_as_it_strikes_and_the_last_one_is_the_spells_hit() {
        for (spell, rocks, gap, ..) in RAINS {
            let fireball = strikes(&mut wide(4, 60.0), spell, Form::Fireball, 0.0, |_| {});
            let got = rain(&mut wide(4, 60.0), spell);
            let sounds: Vec<Sound> = got.iter().map(|r| r.sound).collect();
            let mut want = vec![Sound::RockHit; rocks - 1];
            want.push(Sound::Impact(spell));
            assert_eq!(sounds, want, "{spell:?}: one sound per rock, the last the usual impact");
            assert!((got[0].t - fireball[0].t).abs() < 1e-4, "{spell:?}: the first strikes when the fireball would");
            for (i, r) in got.iter().enumerate() {
                let due = got[0].t + gap * i as f32;
                assert!((r.t - due).abs() <= 1.0 / 60.0 + 1e-3, "{spell:?} rock {i}: at {} for {due}", r.t);
            }
        }
    }

    #[test]
    fn the_rocks_spread_over_the_screen_and_the_last_one_strikes_him_even_walking() {
        for (spell, rocks, ..) in RAINS {
            for seed in 0..40 {
                let mut s = wide(seed, 60.0);
                s.mage.x = 10.0 + seed as f32 * 11.0;
                let mut released = None;
                let got = strikes(&mut s, spell, Form::MeteorRain, 0.0, |s| {
                    if released.is_none() && !s.fireballs.is_empty() {
                        released = Some(mage_at(s));
                        s.mage.watch(false); // the lesson over, he walks on at once
                    }
                });
                let slice = 480.0 / (rocks - 1) as f32;
                let mut slices: Vec<i32> = got[..rocks - 1].iter().map(|r| (r.x / slice) as i32).collect();
                slices.sort();
                assert_eq!(slices, (0..rocks as i32 - 1).collect::<Vec<_>>(), "{spell:?} seed {seed}: one per slice");
                for r in &got[..rocks - 1] {
                    assert!((r.x - r.him).abs() >= 24.0, "{spell:?} seed {seed}: {} beside him at {}", r.x, r.him);
                }
                let last = got.last().unwrap();
                assert!((last.him - released.unwrap()).abs() > 8.0, "{spell:?} seed {seed}: he walked");
                assert!((last.x - last.him).abs() < 1.0, "{spell:?} seed {seed}: {} on him at {}", last.x, last.him);
            }
        }
    }

    #[test]
    fn the_snow_under_a_rock_goes_down_when_it_strikes_and_not_before() {
        for (spell, _, _, radius, depth) in RAINS {
            let mut s = wide(7, 60.0);
            let start = columns(&s);
            let got = rain(&mut s, spell);
            let mut was = start;
            for (i, r) in got.iter().enumerate() {
                assert_eq!(r.before, was, "{spell:?} rock {i}: no column moves before it strikes");
                let fell = |x: f32| r.before[x as usize] - r.after[x as usize];
                assert!(fell(r.x) >= depth * 0.9, "{spell:?} rock {i}: {} px under it", fell(r.x));
                // Its crater: deeper than all around it, `depth` at its middle.
                let far = if r.x > 240.0 { r.x - radius - 2.0 } else { r.x + radius + 2.0 };
                let crater = fell(r.x) - fell(far);
                assert!((crater - depth).abs() < 1.0, "{spell:?} rock {i}: a crater of {crater} px");
                was = r.after.clone();
            }
            assert_eq!(columns(&s), was, "{spell:?}: nothing after the last one");
        }
    }

    type Pile = fn(&mut Snow);

    /// The piles a spell's melt is checked on: deep, thin, part bare, only in one place.
    const PILES: [(&str, Pile); 4] = [
        ("deep", |s| s.dust(60.0)),
        ("thin", |s| s.dust(2.0)),
        ("half bare", |s| (0..240).for_each(|x| s.add(x as f32, 12.0, 1.0))),
        ("only under him", |s| s.add(80.0, 20.0, 12.0)),
    ];

    #[test]
    fn the_rain_melts_what_the_fireball_would_on_any_snow() {
        for (name, pile) in PILES {
            for (spell, ..) in RAINS {
                let melted = |form: Form| {
                    let mut s = wide(9, 0.0);
                    pile(&mut s.snow);
                    let before = s.snow.total();
                    strikes(&mut s, spell, form, 0.0, |_| {});
                    before - s.snow.total()
                };
                let (fireball, rain) = (melted(Form::Fireball), melted(Form::MeteorRain));
                assert!(fireball > 0.0);
                // 1e-4 of it: the fireball lands within a step of where it was aimed.
                assert!(rain <= fireball * (1.0 + 1e-4), "{name} {spell:?}: {rain} over the fireball's {fireball}");
                assert!(rain >= fireball * 0.99, "{name} {spell:?}: {rain} of the fireball's {fireball}");
            }
        }
    }

    #[test]
    fn no_rock_strikes_before_the_replayed_answer_ends() {
        for (spell, ..) in RAINS {
            for land_in in [1.8, 3.25] {
                let got = strikes(&mut wide(4, 60.0), spell, Form::MeteorRain, land_in, |_| {});
                assert!(got[0].t >= land_in - 1e-3, "{spell:?}: {} during the {land_in} s replay", got[0].t);
                assert!(got[0].t <= land_in + 3.0 / 60.0, "{spell:?}: {} s, late for {land_in}", got[0].t);
            }
        }
    }

    #[test]
    fn only_the_last_rock_throws_him_and_wakes_the_warrior() {
        for (spell, ..) in RAINS {
            let (mut s, mut early) = (wide(4, 60.0), 0);
            strikes(&mut s, spell, Form::MeteorRain, 0.0, |s| {
                let him = s.mage.act == mage::Act::Stagger || s.mage.thrown().is_some();
                let line = s.warrior.bubble.as_ref().is_some_and(|b| b.text == T::WarriorWarm.get(s.native));
                early += usize::from(him || line);
            });
            assert_eq!(early, 0, "{spell:?}: nobody reacts before the last rock");
            let want = if spell == Spell::Spark { mage::Act::Stagger } else { mage::Act::Knockback };
            assert_eq!(s.mage.act, want, "{spell:?}: the last one is on him");
            assert_eq!(s.warrior.bubble.as_ref().unwrap().text, T::WarriorWarm.get(s.native), "{spell:?}");
        }
    }

    #[test]
    fn a_crater_is_never_steep_enough_to_start_a_slide() {
        for (spell, ..) in RAINS {
            for seed in 0..60 {
                let mut s = wide(seed, 60.0);
                s.mage.x = 4.0 + seed as f32 * 7.5;
                for (i, r) in rain(&mut s, spell).iter().enumerate() {
                    let steepest = r.after.windows(5).map(|w| (w[0] - w[4]).abs() / 4.0).fold(0.0, f32::max);
                    assert!(steepest < slide::SLOPE, "{spell:?} seed {seed} rock {i}: {steepest} px per column");
                }
            }
        }
    }

    /// A flame wave of `spell` flying over `s`, `each` seeing the scene after
    /// every frame while it flies; the snow just before its hit is returned.
    fn flame(s: &mut Scene, spell: Spell, dt: f32, each: impl FnMut(&mut Scene)) -> Vec<f32> {
        flame_as(s, Form::FlameWave, spell, dt, each)
    }

    fn flame_as(s: &mut Scene, form: Form, spell: Spell, dt: f32, mut each: impl FnMut(&mut Scene)) -> Vec<f32> {
        s.summon_odds = 0.0;
        s.form_next(form);
        s.celebrate(1.0, spell, 0.0);
        let (mut before, mut t) = (columns(s), 0.0);
        let mut flew = false;
        while !flew || !s.fireballs.is_empty() {
            before = columns(s);
            s.step(dt);
            t += dt;
            assert!(t < 8.0, "{spell:?}: the flame never landed");
            flew |= !s.fireballs.is_empty();
            if !s.fireballs.is_empty() {
                each(s);
            }
        }
        before
    }

    #[test]
    fn the_snow_behind_the_flame_goes_down_before_the_hit_and_the_snow_ahead_does_not() {
        for (spell, ..) in RAINS {
            let mut s = wide(4, 60.0);
            let start = columns(&s);
            let mut checked = 0;
            flame(&mut s, spell, 1.0 / 60.0, |s| {
                let fb = &s.fireballs[0];
                let (from, dir, now) = (fb.from.0, (fb.to.0 - fb.from.0).signum(), columns(s));
                let u = |i: usize| (i as f32 - from) * dir;
                let front = u(fb.x as usize);
                assert!(s.take_sounds().is_empty(), "{spell:?}: the hit has not come");
                for (i, (&was, &is)) in start.iter().zip(&now).enumerate() {
                    if u(i) > front + 1.0 {
                        assert_eq!(is, was, "{spell:?}: column {i} ahead of the flame went down");
                    }
                    if u(i) > wave::TRENCH_RAMP && u(i) < front - wave::TRENCH_LAG - wave::TRENCH_RAMP - 1.0 {
                        assert!(is < was - 0.1, "{spell:?}: column {i} behind the flame is at {is}, was {was}");
                        checked += 1;
                    }
                }
            });
            assert!(checked > 100, "{spell:?}: {checked} columns behind it checked");
        }
    }

    #[test]
    fn the_path_takes_at_most_half_of_the_melt_and_is_never_deeper_than_six_px() {
        const { assert!(wave::TRENCH_DEPTH <= 6.0 && wave::TRENCH_SHARE <= 0.5) };
        for (name, pile) in PILES {
            for (spell, ..) in RAINS {
                let fireball = {
                    let mut s = wide(9, 0.0);
                    pile(&mut s.snow);
                    let before = s.snow.total();
                    strikes(&mut s, spell, Form::Fireball, 0.0, |_| {});
                    before - s.snow.total()
                };
                // The same pile with a fireball in flight: the snow settles on its own, so the
                // path is what the flame's columns lack against it, frame by frame.
                let mut c = wide(9, 0.0);
                pile(&mut c.snow);
                let mut calm = Vec::new();
                flame_as(&mut c, Form::Fireball, spell, 1.0 / 60.0, |s| calm.push((columns(s), s.snow.total())));
                let mut s = wide(9, 0.0);
                pile(&mut s.snow);
                let (mut deepest, mut took, mut frame) = (0.0f32, 0.0f32, 0);
                flame(&mut s, spell, 1.0 / 60.0, |s| {
                    let (cols, total) = &calm[frame];
                    deepest = columns(s).iter().zip(cols).map(|(n, o)| o - n).fold(deepest, f32::max);
                    took = took.max(total - s.snow.total());
                    frame += 1;
                });
                assert!(deepest <= 6.0, "{name} {spell:?}: {deepest} px deep");
                assert!(took <= fireball * 0.5, "{name} {spell:?}: the path took {took} of {fireball}");
                assert!(fireball == 0.0 || took > 0.0, "{name} {spell:?}: it opened no path");
            }
        }
    }

    #[test]
    fn the_flame_wave_melts_what_the_fireball_would_on_any_snow() {
        for (name, pile) in PILES {
            for (spell, ..) in RAINS {
                let melted = |form: Form| {
                    let mut s = wide(9, 0.0);
                    pile(&mut s.snow);
                    let before = s.snow.total();
                    strikes(&mut s, spell, form, 0.0, |_| {});
                    before - s.snow.total()
                };
                let (fireball, wave) = (melted(Form::Fireball), melted(Form::FlameWave));
                assert!(fireball > 0.0);
                assert!(wave <= fireball * (1.0 + 1e-4), "{name} {spell:?}: {wave} over the fireball's {fireball}");
                assert!(wave >= fireball * 0.99, "{name} {spell:?}: {wave} of the fireball's {fireball}");
            }
        }
        // Bare ground: nothing to melt, no path, no sound lost.
        let mut s = wide(9, 0.0);
        let got = strikes(&mut s, Spell::Blaze, Form::FlameWave, 0.0, |_| {});
        assert_eq!((got.len(), s.snow.total()), (1, 0.0), "bare ground");
    }

    #[test]
    fn the_flame_hits_once_with_one_flash_at_the_fireballs_instant() {
        for (spell, ..) in RAINS {
            let fireball = strikes(&mut wide(4, 60.0), spell, Form::Fireball, 0.0, |_| {});
            let mut s = wide(4, 60.0);
            let flashes = s.flashes.len();
            let got = strikes(&mut s, spell, Form::FlameWave, 0.0, |_| {});
            assert_eq!(got.iter().map(|g| g.sound).collect::<Vec<_>>(), vec![Sound::Impact(spell)], "{spell:?}");
            assert!((got[0].t - fireball[0].t).abs() < 1e-4, "{spell:?}: lands at {}, not {}", got[0].t, fireball[0].t);
            assert_eq!(s.flashes.len(), flashes + 1, "{spell:?}: one flash");
        }
    }

    #[test]
    fn the_path_edges_never_start_a_slide() {
        for (spell, ..) in RAINS {
            for seed in 0..20 {
                let mut s = wide(seed, 60.0);
                s.mage.x = 20.0 + seed as f32 * 20.0;
                flame(&mut s, spell, 1.0 / 60.0, |s| {
                    let c = columns(s);
                    let steepest = c.windows(5).map(|w| (w[0] - w[4]).abs() / 4.0).fold(0.0, f32::max);
                    assert!(steepest < slide::SLOPE, "{spell:?} seed {seed}: {steepest} px per column");
                });
            }
        }
    }

    #[test]
    fn slow_frames_and_a_new_screen_size_lose_no_path_and_no_melt() {
        for (spell, ..) in RAINS {
            let melted = |dt: f32, resize: bool| {
                let mut s = wide(4, 60.0);
                let (mut asked, mut start) = (false, s.snow.mean());
                let mut mid = 0.0;
                flame(&mut s, spell, dt, |s| {
                    if resize && !asked && s.fireballs[0].age > 0.3 {
                        asked = true;
                        mid = s.snow.total();
                        s.resize(300, 270);
                        start = s.snow.mean();
                    }
                });
                assert!(!resize || asked && mid > 0.0);
                start - s.snow.mean()
            };
            let smooth = melted(1.0 / 60.0, false);
            for dt in [0.1, 0.5] {
                let slow = melted(dt, false);
                assert!((slow - smooth).abs() < smooth * 0.01, "{spell:?}: {slow} px at {dt} s a frame, not {smooth}");
            }
            assert!(melted(1.0 / 60.0, true) > 0.0, "{spell:?}: resized, it still melted");
        }
    }

    #[test]
    fn several_flames_at_once_each_keep_to_their_own_share() {
        let mut s = wide(4, 60.0);
        s.summon_odds = 0.0;
        let single = {
            let mut one = wide(4, 60.0);
            let before = one.snow.total();
            flame(&mut one, Spell::Fireball, 1.0 / 60.0, |_| {});
            before - one.snow.total()
        };
        let before = s.snow.total();
        let (mut most, mut t) = (0, 0.0);
        s.form_next(Form::FlameWave);
        s.celebrate(1.0, Spell::Fireball, 0.0);
        while t < 8.0 && (t < 1.0 || !s.fireballs.is_empty()) {
            if s.force_form.is_none() && t < 1.0 {
                s.form_next(Form::FlameWave);
                s.celebrate(1.0, Spell::Fireball, 0.0);
            }
            s.step(1.0 / 60.0);
            t += 1.0 / 60.0;
            most = most.max(s.fireballs.len());
        }
        assert!(most >= 2, "never two flames in the air: {most}");
        assert!(columns(&s).iter().all(|&h| h >= 0.0));
        // Each melts what a fireball would on the pile it finds; together never more than a fireball each.
        let casts = (before - s.snow.total()) / single;
        assert!(casts > 1.5, "{casts} flames' worth melted");
    }

    /// #558's first criterion for the five powers that hit at once. The burst into
    /// fire people is not covered: they melt over time and by budget, and fall about
    /// 240 px short of the fireball at every strength, which is the fireball's extra
    /// `thaw` around its hit (`fireball_melt`), something they never did.
    #[test]
    fn a_right_answer_melts_the_same_whichever_power_comes_out() {
        let powers = [Form::Fireball, Form::FirePillar, Form::Phoenix, Form::FlameWave, Form::MeteorRain];
        for (spell, ..) in RAINS {
            let melted = |form: Form| {
                let mut s = wide(4, 60.0);
                let before = s.snow.total();
                strikes(&mut s, spell, form, 0.0, |_| {});
                before - s.snow.total()
            };
            let fireball = melted(Form::Fireball);
            for form in powers {
                let m = melted(form);
                assert!((m - fireball).abs() <= fireball * 0.01, "{form:?} {spell:?}: {m} px, the fireball {fireball}");
            }
        }
    }

    #[test]
    fn a_rain_with_the_mic_open_is_silent_and_still_melts() {
        let mut s = wide(4, 60.0);
        s.summon_odds = 0.0;
        s.form_next(Form::MeteorRain);
        let before = s.snow.total();
        s.celebrate(1.0, Spell::Blaze, 0.0);
        s.set_listening(true);
        run(&mut s, 4.0);
        assert!(s.take_sounds().is_empty(), "nothing while listening");
        assert!(s.fireballs.is_empty() && s.snow.total() < before, "but it fell");
    }

    #[test]
    fn slow_frames_and_a_new_screen_size_lose_no_rock_and_no_melt() {
        for (spell, rocks, ..) in RAINS {
            let melted = |dt: f32, resize: bool| {
                let mut s = wide(4, 60.0);
                s.summon_odds = 0.0;
                s.form_next(Form::MeteorRain);
                s.celebrate(1.0, spell, 0.0);
                let (mut heard, mut melted) = (0, 0.0);
                for _ in 0..(4.0 / dt) as i32 {
                    if resize && heard == 1 && s.w == 480 {
                        s.resize(300, 270);
                    }
                    let before = s.snow.mean();
                    s.step(dt);
                    melted += before - s.snow.mean();
                    heard += s.take_sounds().len();
                }
                assert_eq!(heard, rocks, "{spell:?} at {dt} s a frame, resized {resize}");
                assert!(s.fireballs.is_empty());
                melted
            };
            let smooth = melted(1.0 / 60.0, false);
            for dt in [0.1, 0.5] {
                let slow = melted(dt, false);
                assert!((slow - smooth).abs() < smooth * 0.01, "{spell:?}: {slow} px at {dt} s a frame, not {smooth}");
            }
            assert!(melted(1.0 / 60.0, true) > 0.0);
        }
    }

    #[test]
    fn a_rain_on_a_tiny_scene_still_ends_on_him() {
        for (spell, rocks, ..) in RAINS {
            let mut s = Scene::new(80, 60, 3, Commitment::Steady.pace(), true);
            s.set_practicing(true);
            run(&mut s, 1.0);
            s.snow.dust(10.0);
            let got = rain(&mut s, spell);
            assert_eq!(got.len(), rocks, "{spell:?}");
            assert!((got[rocks - 1].x - got[rocks - 1].him).abs() < 1.0, "{spell:?}");
        }
    }

    #[test]
    fn meteor_rain_falls_from_the_top_of_the_scene_and_bursts_on_the_snow() {
        for (spell, rocks, ..) in RAINS {
            let mut s = wide(6, 60.0);
            let (mut high, mut bursts, mut embers) = (0, 0, 0);
            strikes(&mut s, spell, Form::MeteorRain, 0.0, |s| {
                let now = s.particles.iter().filter(|p| p.kind == Kind::Ember).count();
                bursts += usize::from(now >= embers + 5);
                embers = now;
                if let Some(fb) = s.fireballs.first() {
                    let mut c = Canvas::new(s.w, s.h);
                    s.draw_spell(&mut c, fb);
                    high += usize::from(c.opaque_in(0, 0, s.w, s.h / 3) > 0);
                }
            });
            assert!(high > 5, "{spell:?}: rocks in the top third of the scene ({high} frames)");
            assert_eq!(bursts, rocks - 1, "{spell:?}: a burst where each rock but the last strikes");
        }
    }

    /// Buries `s` until the glass has all its crystals.
    fn frosted(s: &mut Scene) {
        bury_past_the_line(s, GLASS_FULL_AT + 0.1);
        assert_eq!(s.glass_ice(), 1.0);
    }

    #[test]
    fn a_press_on_a_warm_orb_is_fire_and_changes_nothing_else() {
        let (mut s, mut twin) = (snowy(3), snowy(3));
        assert_eq!(s.press_orb(), Ok(vortex::OrbPress::Flare), "it says it played fire");
        assert_eq!(s.orb_look().press, Some((vortex::OrbPress::Flare, 0.0)));
        assert!(s.particles.iter().filter(|p| p.kind == Kind::Ember).count() >= 6, "embers leave the orb");
        run(&mut s, vortex::FLARE_S + 0.05);
        run(&mut twin, vortex::FLARE_S + 0.05);
        assert_eq!(s.orb_look().press, None, "over in {} s", vortex::FLARE_S);
        assert_eq!(s.snow.total(), twin.snow.total(), "nothing melts");
        assert_eq!((s.mage.x, s.warrior.x), (twin.mage.x, twin.warrior.x), "the world goes on as without it");
    }

    #[test]
    fn while_the_glass_is_frosted_the_orb_freezes_and_a_press_shatters_it() {
        let mut s = snowy(3);
        run(&mut s, 1.0);
        assert_eq!(s.orb_look().shell, 0.0, "clear glass, no shell");
        frosted(&mut s);
        run(&mut s, SHELL_GROW_S + 0.5);
        assert!((s.orb_look().shell - 1.0).abs() < 1e-3, "frosted glass, full shell: {}", s.orb_look().shell);
        let ice = s.glass_ice();
        let played = s.press_orb();
        assert!(
            matches!(played, Ok(vortex::OrbPress::Shatter(shell)) if shell > 0.99),
            "it says it shattered: {played:?}"
        );
        assert!(matches!(s.orb_look().press, Some((vortex::OrbPress::Shatter(_), _))));
        assert_eq!(s.orb_look().shell, 0.0, "the shell is broken");
        assert!(s.particles.iter().filter(|p| p.kind == Kind::Shard).count() >= 8, "shards fall into the scene");
        assert!(s.glass_ice() >= ice - 1e-6, "the glass stays frosted: only the orb's shell broke");
        run(&mut s, 1.0);
        let regrowing = s.orb_look().shell;
        assert!(regrowing > 0.0 && regrowing < 1.0, "it grows back slowly: {regrowing}");
        run(&mut s, SHELL_GROW_S);
        assert!((s.orb_look().shell - 1.0).abs() < 1e-3, "and is whole again");
        // A thin shell does not break yet: the press is fire.
        s.orb_shell = SHELL_BREAKS_AT * 0.5;
        assert_eq!(s.press_orb(), Ok(vortex::OrbPress::Flare), "a thin shell: fire");
        assert_eq!(s.orb_look().press, Some((vortex::OrbPress::Flare, 0.0)));
    }

    #[test]
    fn a_paused_orb_plays_no_press() {
        let mut s = snowy(3);
        s.set_paused(true);
        run(&mut s, 0.5);
        assert!(matches!(s.press_orb(), Err(vortex::Phase::Closing(_))), "it says the vortex was closing");
        assert_eq!(s.orb_look().press, None);
        run(&mut s, 3.0);
        assert_eq!(s.press_orb(), Err(vortex::Phase::Closed), "and once paused, that it was closed");
    }

    #[test]
    fn a_miss_fizzles_whatever_form_was_asked_for() {
        let mut s = snowy(5);
        s.form_next(Form::FirePillar);
        let before = s.snow.total();
        s.miss();
        for _ in 0..(2.0 * 60.0) as i32 {
            s.step(1.0 / 60.0);
            assert!(s.fireballs.is_empty(), "no spell leaves his hands");
        }
        assert!(!s.take_sounds().iter().any(|x| matches!(x, Sound::Impact(_))));
        assert!(s.snow.total() >= before - 1e-3, "nothing melts");
    }

    #[test]
    fn a_streak_of_right_answers_still_summons() {
        // #276 reopened: in a streak the 3rd answer calls the sun and the 6th the
        // comet, each stunning the frost mage for 20 s. Answers 8 s apart, as the
        // lesson calls them: the surprise must still come, at random.
        let mut s = snowy(11);
        let (mut combo, mut summons) = (0, 0);
        for _ in 0..60 {
            // Snow keeps coming in a real session; the sun and the comet would empty a closed pile.
            if s.snow.total() < 2000.0 {
                s.snow.add(120.0, 20.0, 240.0);
            }
            combo += 1;
            s.celebrate(1.0, Spell::Fireball, 0.0);
            if combo % 6 == 0 {
                s.comet();
            } else if combo % 3 == 0 {
                s.sun();
            }
            let mut heard = Vec::new();
            for _ in 0..(8 * 30) {
                s.step(1.0 / 30.0);
                heard.extend(s.take_sounds());
            }
            summons += heard.iter().filter(|x| matches!(x, Sound::Summon(_))).count();
        }
        assert!((9..=21).contains(&summons), "{summons} summons in 60 right answers");
    }

    #[test]
    fn summoned_fire_people_land_all_across_the_screen() {
        // They thaw patches everywhere, not only around the frost mage (#276).
        for spell in [Spell::Spark, Spell::Fireball, Spell::Blaze] {
            let mut s = snowy(4);
            s.summon_next();
            cast_and_land(&mut s, spell, 0.0);
            let mut t = 0.0;
            while s.embers.iter().any(comet::Ember::flying) {
                s.step(1.0 / 30.0);
                t += 1.0 / 30.0;
                assert!(t < 3.0, "{spell:?}: still in the air");
            }
            let w = s.w as f32;
            for third in 0..3 {
                let (lo, hi) = (w * third as f32 / 3.0, w * (third + 1) as f32 / 3.0);
                let xs: Vec<f32> = s.embers.iter().map(|e| e.x).collect();
                assert!(xs.iter().any(|x| (lo..hi).contains(x)), "{spell:?}: none in [{lo}, {hi}): {xs:?}");
            }
        }
    }

    #[test]
    fn a_held_summon_lands_when_the_replay_ends() {
        for land_in in [1.8, 3.25] {
            let mut s = snowy(4);
            s.summon_next();
            let (heard, t) = cast_and_land(&mut s, Spell::Fireball, land_in);
            assert_eq!(heard, vec![Sound::Summon(Spell::Fireball)]);
            assert!(t >= land_in - 1e-3 && t <= land_in + 3.0 / 60.0, "{land_in} s: landed at {t} s");
        }
    }

    #[test]
    fn a_summon_is_silent_while_listening_and_still_warms_the_warrior() {
        let mut s = snowy(4);
        s.summon_next();
        s.celebrate(1.0, Spell::Fireball, 0.0);
        s.set_listening(true);
        run(&mut s, 2.0);
        assert!(s.take_sounds().is_empty(), "landed while listening: silent");
        assert!(!s.embers.is_empty(), "but it landed");
        let said = s.warrior.bubble.as_ref().map(|b| b.text.clone());
        let lines = [T::WarriorWarm, T::WarriorFinish].map(|l| Some(l.get(s.native).to_string()));
        assert!(lines.contains(&said), "the warrior reacts as to a fireball: {said:?}");
    }

    const TIP: &str = "Pronúncia: não coloque 'i' no fim: 'Facebook' não é 'feicebuki'.";

    #[test]
    fn a_one_line_ambient_bubble_waits_half_a_minute_and_a_long_one_five_minutes() {
        let mut s = Scene::new(240, 135, 5, Commitment::Steady.pace(), false);
        assert_eq!(warrior::bubble_lines("Ai! Que frio!", 240), 1);
        assert!(warrior::bubble_lines(TIP, 240) >= 2);
        let cases = [(29.0, false, false), (30.0, true, false), (299.0, true, false), (300.0, true, true)];
        for (away, short, long) in cases {
            for (text, shows) in [("Ai! Que frio!", short), (TIP, long)] {
                s.warrior.bubble = None;
                s.set_away(Some(away));
                s.ambient_say(hand::Who::Warrior, text, 3.0);
                assert_eq!(s.warrior.bubble.is_some(), shows, "away {away} s: {text:?}");
            }
        }
    }

    #[test]
    fn moving_the_mouse_hides_an_ambient_bubble_but_not_a_reply() {
        let mut s = Scene::new(240, 135, 5, Commitment::Steady.pace(), false);
        s.tips = vec!["Dica de teste".into()];
        s.set_away(Some(400.0));
        s.ambient_say(hand::Who::Warrior, TIP, 6.0);
        s.ambient_say(hand::Who::Mage, "Hehehe!", 3.0);
        assert!(s.warrior.bubble.is_some() && s.mage_bubble().is_some());
        s.set_away(Some(0.4));
        assert!(s.warrior.bubble.is_none() && s.mage_bubble().is_none(), "back at the keyboard: gone");

        let wx = s.warrior.x + 6.0;
        assert_eq!(s.poke(wx, s.feet_y(wx) - 8.0), Poke::Warrior);
        s.set_away(Some(0.1));
        assert_eq!(s.warrior.bubble.as_ref().unwrap().text, "Dica de teste", "a reply to a click stays");

        s.set_practicing(true);
        s.ambient_say(hand::Who::Mage, TIP, 3.0);
        assert!(s.mage_bubble().is_some(), "while practicing everything shows");

        let mut paused = Scene::new(240, 135, 5, Commitment::Steady.pace(), false);
        paused.set_away(Some(0.0));
        paused.set_paused(true);
        assert!(paused.mage_bubble().is_some(), "pausing is a reply too");
    }

    #[test]
    fn without_away_detection_bubbles_show_as_before() {
        let mut s = Scene::new(240, 135, 5, Commitment::Steady.pace(), false);
        s.set_away(None);
        s.ambient_say(hand::Who::Warrior, TIP, 6.0);
        assert!(s.warrior.bubble.is_some());
    }

    #[test]
    fn a_friend_stays_silent_while_you_work() {
        let mut s = Scene::new(240, 135, 5, Commitment::Steady.pace(), false);
        let shout = friends::Kind::Snowman.shout();
        s.set_away(Some(10.0));
        assert!(!s.may_say(shout), "working: a friend rising now stays quiet");
        s.set_away(Some(40.0));
        assert!(s.may_say(shout), "away half a minute: BRRR! is one line");
        s.friends.push(Friend::new(friends::Kind::Snowman, 60.0));
        s.set_away(Some(1.0));
        assert!(s.friends.iter().all(|f| f.quiet), "back: one mid-shout goes quiet");
    }

    /// Seconds from `celebrate` until the impact sound, stepping at 60 fps.
    fn landing_time(land_in: f32) -> f32 {
        let mut s = Scene::new(240, 135, 2, Commitment::Steady.pace(), true);
        s.set_practicing(true);
        run(&mut s, 1.0);
        s.take_sounds();
        s.celebrate(1.0, Spell::Fireball, land_in);
        let mut t = 0.0;
        while s.take_sounds().is_empty() {
            assert!(t < 6.0, "the spell never landed");
            s.step(1.0 / 60.0);
            t += 1.0 / 60.0;
        }
        t
    }

    #[test]
    fn the_fireball_lands_just_after_a_replayed_answer_never_during_it() {
        let today = landing_time(0.0);
        assert!((0.8..1.6).contains(&today), "cast at once: wind-up and flight, {today} s");
        assert!((landing_time(0.5) - today).abs() < 1e-3, "a replay shorter than the flight changes nothing");
        for land_in in [1.8, 2.5, 3.25] {
            let landed = landing_time(land_in);
            // 1e-3: the 1/60 s steps add up in f32.
            assert!(landed >= land_in - 1e-3, "{land_in} s: landed at {landed} s, over the replayed answer");
            assert!(landed <= land_in + 3.0 / 60.0, "{land_in} s: landed late, at {landed} s");
        }
    }

    #[test]
    fn stopping_practice_while_the_spell_waits_lands_it_with_its_melt() {
        let mut s = Scene::new(240, 135, 2, Commitment::Steady.pace(), true);
        s.set_practicing(true);
        run(&mut s, 1.0);
        s.take_sounds();
        s.celebrate(1.0, Spell::Fireball, 3.25);
        run(&mut s, 0.3);
        assert!(s.held.is_some() && s.fireballs.is_empty(), "the fire mage holds the spell");
        s.set_practicing(false);
        assert!(s.held.is_none(), "leaving casts it at once");
        run(&mut s, 1.6);
        assert_eq!(s.take_sounds(), vec![Sound::Impact(Spell::Fireball)], "it landed early");
        assert!(s.pending_power.is_empty(), "no melt carried into the next lesson");
    }

    #[test]
    fn no_sound_is_asked_for_while_the_mic_is_open() {
        let mut s = Scene::new(240, 135, 6, Commitment::Steady.pace(), true);
        s.set_listening(true);
        s.comet();
        run(&mut s, 2.0);
        assert!(s.take_sounds().is_empty(), "the comet landed while listening: silent");
        s.set_listening(false);
        // Fire people still in the air when the mic closes are heard landing (#560).
        let in_the_air = flying_people(&s);
        s.celebrate(1.0, Spell::Fireball, 0.0);
        run(&mut s, 3.0);
        let mut want = vec![Sound::Impact(Spell::Fireball)];
        want.extend(vec![Sound::EmberLand; in_the_air]);
        let mut heard = s.take_sounds();
        heard.sort_by_key(|x| *x != Sound::Impact(Spell::Fireball));
        assert_eq!(heard, want);
    }

    /// Idle on the learner's screen (480×270), at `pace`: minutes from a clear
    /// screen until the pile is at the line, then minutes for it to be there again
    /// after one right answer melts its share at the line.
    fn refill_minutes(pace: Pace, seed: u64) -> (f32, f32) {
        refill_minutes_on(480, 270, pace, seed)
    }

    /// `refill_minutes` on a `w`x`h` scene (#181).
    fn refill_minutes_on(w: i32, h: i32, pace: Pace, seed: u64) -> (f32, f32) {
        let mut s = Scene::new(w, h, seed, pace, true);
        let dt = 0.1;
        let mut t = 0.0;
        while s.pile_level() < 1.0 && t < 6.0 * 3600.0 {
            s.step(dt);
            t += dt;
        }
        let x = s.mage.x + mage::WIDTH as f32 / 2.0;
        let y = s.feet_y(x) - 12.0;
        s.impact(x, y, s.pace.melt_fraction, Spell::Fireball);
        assert!(s.pile_level() < 1.0, "one answer brings it below the line");
        let mut back = 0.0;
        while s.pile_level() < 1.0 && back < 3.0 * 3600.0 {
            s.step(dt);
            back += dt;
        }
        (t / 60.0, back / 60.0)
    }

    #[test]
    fn every_level_fills_the_screen_in_its_own_time_and_one_answer_buys_minutes() {
        // #170: Steady froze in 26 min and one answer was undone in 3.3 min.
        // #187: light ~4 h, medium ~2 h, strong ~40 min, intensive ~30 min.
        let levels = [Commitment::Chill, Commitment::Steady, Commitment::Committed, Commitment::Relentless];
        let times: Vec<(f32, f32)> = levels.iter().map(|c| refill_minutes(c.pace(), 7)).collect();
        let [chill, steady, committed, relentless] = [times[0], times[1], times[2], times[3]];
        assert!(chill.0 >= 210.0, "Chill froze in {:.1} min", chill.0);
        assert!(steady.0 >= 105.0, "Steady froze in {:.1} min", steady.0);
        assert!((35.0..=45.0).contains(&committed.0), "Committed froze in {:.1} min", committed.0);
        assert!((25.0..=35.0).contains(&relentless.0), "Relentless froze in {:.1} min", relentless.0);
        for pair in times.windows(2) {
            assert!(pair[0].0 > pair[1].0 && pair[0].1 > pair[1].1, "{times:?}");
        }
    }

    #[test]
    fn at_pixel_scale_2_the_screen_fills_in_the_same_time() {
        // #181: 960x540 froze Steady in 287 min and Committed in 105 (123 and 38 at 480x270).
        // The wind's drifts still differ a little, mostly in the refill.
        // The scene is chaotic: one seed swings ±12% on its own, so the sizes
        // are compared on the mean of three (#384).
        let near = |a: f32, b: f32, by: f32| (a / b - 1.0).abs() <= by;
        let mean = |w: i32, h: i32, pace: Pace| {
            let runs: Vec<(f32, f32)> = (7..=9).map(|seed| refill_minutes_on(w, h, pace, seed)).collect();
            (runs.iter().map(|r| r.0).sum::<f32>() / 3.0, runs.iter().map(|r| r.1).sum::<f32>() / 3.0)
        };
        for (c, window) in [(Commitment::Steady, 105.0..=180.0), (Commitment::Committed, 35.0..=45.0)] {
            let (small, fine) = (mean(480, 270, c.pace()), mean(960, 540, c.pace()));
            let close = near(fine.0, small.0, 0.15) && near(fine.1, small.1, 0.3);
            assert!(window.contains(&fine.0) && close, "{c:?}: {fine:?} at 960x540, {small:?} at 480x270");
        }
    }

    #[test]
    fn the_thrown_ratio_is_what_the_scene_measures() {
        // #181: the flakes a finer scene adds rest on this measure.
        for c in [Commitment::Chill, Commitment::Steady, Commitment::Committed, Commitment::Relentless] {
            let mut s = Scene::new(480, 270, 7, c.pace(), true);
            for _ in 0..18_000 {
                s.step(0.1);
            }
            let (sky, thrown) = s.laid;
            let ratio = thrown / sky;
            let want = c.pace().thrown_ratio;
            assert!((ratio / want - 1.0).abs() <= 0.15, "{c:?}: measured {ratio:.2}, pace says {want}");
        }
    }

    #[test]
    fn a_flake_falls_as_fast_on_screen_at_any_pixel_scale() {
        let seen = |w: i32, h: i32| {
            let mut s = Scene::new(w, h, 3, Commitment::Steady.pace(), true);
            let f = &mut s.flakes[0];
            (f.y, f.falling) = (0.0, true);
            s.fall_flakes(1.0, 1);
            s.flakes[0].y / h as f32
        };
        let (coarse, fine) = (seen(480, 270), seen(960, 540));
        assert!(coarse > 0.0 && (fine - coarse).abs() < 1e-4, "{coarse} vs {fine} of the screen in 1 s");
    }

    #[test]
    fn a_finer_scene_holds_more_flakes_to_make_up_for_the_thrown_things() {
        assert_eq!(sky_pool(480, 270), 432, "as before at 480x270");
        for c in [Commitment::Chill, Commitment::Steady, Commitment::Committed, Commitment::Relentless] {
            let pace = c.pace();
            let fine = sky_pool(960, 540) as f32 / (4.0 * 432.0) * flake_worth(540, &pace);
            assert!((fine - (1.0 + pace.thrown_ratio * 0.75)).abs() < 0.01, "{c:?}: {fine}");
        }
        let mut s = Scene::new(480, 270, 1, Commitment::Chill.pace(), true);
        s.set_pace(Commitment::Relentless.pace());
        s.resize(960, 540);
        assert_eq!(s.pool, sky_pool(960, 540));
        assert!(s.flakes.len() >= s.pool);
    }

    #[test]
    fn the_snowfall_in_view_does_not_depend_on_how_much_settles() {
        // #187: the flakes in the air are those of 0.1.38 at every level.
        let levels = [
            (Commitment::Chill, 108),
            (Commitment::Steady, 216),
            (Commitment::Committed, 432),
            (Commitment::Relentless, 432),
        ];
        for (level, flakes) in levels {
            let s = Scene::new(480, 270, 1, level.pace(), true);
            assert_eq!(falling(&s), flakes, "{level:?}");
        }
    }

    #[test]
    fn a_cube_an_icicle_or_a_snowball_leaves_no_more_snow_than_itself() {
        assert_eq!(ice::cube_pixels(), 36.0, "the cube is drawn 6x6");
        let mut s = Scene::new(480, 270, 1, Commitment::Steady.pace(), true);
        let before = s.snow.total();
        s.shatter(200.0, 260.0);
        let left = s.snow.total() - before;
        // Only the commitment's share stays (#187).
        assert!(left > 30.0 * s.pace.settle_share && left <= ice::cube_pixels(), "a cube left {left} px");
        for (what, pixels) in [("icicle", ice::pixels(ice::ICICLE)), ("snowball", ice::pixels(owl::SNOWBALL))] {
            let before = s.snow.total();
            s.shatter_small(300.0, 260.0, pixels);
            let left = s.snow.total() - before;
            assert!(left > 0.0 && left <= pixels, "an {what} of {pixels} px left {left} px");
        }
    }

    /// Runs only the particles until the spray has landed or left (#216).
    fn settle_spray(s: &mut Scene) {
        for _ in 0..600 {
            if !s.particles.iter().any(|p| p.kind == Kind::Spray) {
                return;
            }
            s.step_particles(1.0 / 60.0);
        }
        panic!("the spray never came down");
    }

    #[test]
    fn an_ice_friend_s_spray_rises_then_falls() {
        let mut s = Scene::new(480, 270, 1, Commitment::Steady.pace(), true);
        s.frost_burst(240.0, 200.0);
        let mut top = f32::MAX;
        for _ in 0..30 {
            s.step_particles(1.0 / 60.0);
            top = s.particles.iter().filter(|p| p.kind == Kind::Spray).map(|p| p.y).fold(top, f32::min);
        }
        assert!(top < 190.0, "the spray went up to {top}");
        settle_spray(&mut s);
    }

    #[test]
    fn an_ice_friend_s_spray_lands_as_one_grain_per_flake() {
        let mut s = Scene::new(480, 270, 1, Commitment::Steady.pace(), true);
        let share = s.landing_share();
        let mut grown = Vec::new();
        for _ in 0..10 {
            let before = s.snow.total();
            s.frost_burst(240.0, 200.0);
            assert_eq!(s.snow.total(), before, "nothing lands before it falls");
            settle_spray(&mut s);
            grown.push(s.snow.total() - before);
        }
        assert!(grown.iter().all(|&g| g <= 30.0), "one pixel a flake at most: {grown:?}");
        let mean = grown.iter().sum::<f32>() / grown.len() as f32;
        let want = 30.0 * share;
        assert!((mean / want - 1.0).abs() <= 0.3, "{mean:.1} px a spray, {want:.1} expected: {grown:?}");
    }

    #[test]
    fn a_spray_flake_that_leaves_the_screen_adds_nothing() {
        let mut s = Scene::new(480, 270, 1, Commitment::Steady.pace(), true);
        let before = s.snow.total();
        for vx in [-200.0, 200.0] {
            let x = if vx < 0.0 { 2.0 } else { 477.0 };
            s.particles.push(Particle::new(Kind::Spray, x, 200.0, vx, -60.0, 5.0, hex(0xffffff)));
        }
        settle_spray(&mut s);
        assert_eq!(s.snow.total(), before);
    }

    #[test]
    fn under_the_sun_the_spray_leaves_nothing() {
        let mut s = Scene::new(480, 270, 1, Commitment::Steady.pace(), true);
        s.sun_t = 5.0;
        let before = s.snow.total();
        s.frost_burst(240.0, 200.0);
        settle_spray(&mut s);
        assert_eq!(s.snow.total(), before);
    }

    #[test]
    fn at_steady_most_of_the_pile_comes_from_the_snowfall() {
        let mut s = Scene::new(480, 270, 7, Commitment::Steady.pace(), true);
        let mut t = 0.0;
        while s.pile_level() < 1.0 && t < 4.0 * 3600.0 {
            s.step(0.1);
            t += 0.1;
        }
        let (sky, thrown) = s.laid;
        assert!(sky >= thrown, "the snowfall laid {sky} px, the throws {thrown} px");
    }

    #[test]
    fn the_comet_lands_on_the_frost_mage_not_on_the_deepest_snow() {
        let mut s = Scene::new(240, 135, 6, Commitment::Steady.pace(), true);
        let mx = |s: &Scene| s.mage.x + mage::WIDTH as f32 / 2.0;
        let far = if mx(&s) < 120.0 { 220.0 } else { 20.0 };
        s.snow.add(far, 60.0, 4.0); // the deepest snow, away from him
        s.comet();
        let mut landed_at = None;
        for _ in 0..60 {
            s.step(1.0 / 30.0);
            let c = s.comet.as_ref().unwrap();
            if !c.falling() && landed_at.is_none() {
                landed_at = Some((c.target(), mx(&s), s.mage.act));
            }
        }
        let (hit, mage, act) = landed_at.expect("it landed");
        assert!((hit - mage).abs() <= 3.0, "landed at {hit}, the frost mage is at {mage}");
        assert!((hit - far).abs() > 40.0, "not on the deepest snow");
        assert_eq!(act, mage::Act::Knockback, "he is thrown");
    }

    #[test]
    fn the_comet_throws_burning_debris_to_both_sides_that_bounces_and_goes() {
        let mut s = Scene::new(480, 270, 6, Commitment::Steady.pace(), true);
        s.snow.add(240.0, 40.0, 480.0);
        s.comet();
        let debris = |s: &Scene| s.particles.iter().filter(|p| p.kind == Kind::Debris).count();
        let mut hit = None;
        for _ in 0..60 {
            s.step(1.0 / 30.0);
            if hit.is_none() && debris(&s) > 0 {
                hit = Some(s.comet.as_ref().unwrap().target());
            }
        }
        let x = hit.expect("the comet landed and threw debris");
        let (mut left, mut right, mut bounced) = (0, 0, false);
        for _ in 0..15 {
            s.step(1.0 / 30.0);
            for p in s.particles.iter().filter(|p| p.kind == Kind::Debris) {
                left += usize::from(p.x < x - 30.0);
                right += usize::from(p.x > x + 30.0);
                bounced |= p.rest || p.vy < 0.0 && p.y > s.feet_y(p.x) - 6.0;
            }
        }
        assert!(left > 0 && right > 0, "debris to both sides of {x}: {left} left, {right} right");
        assert!(bounced, "some debris bounced off the pile");
        run(&mut s, 3.0);
        assert_eq!(debris(&s), 0, "the debris is gone within a few seconds");
    }

    #[test]
    fn a_weather_screen_allocates_nothing_for_actors_effects_or_hud() {
        // Secondary monitors must stay cheap: after minutes of heavy weather the
        // only heap a weather screen holds is the flakes, pile and blanket.
        let mut s = Scene::weather(640, 360, 18, Commitment::Relentless.pace(), true);
        s.set_freeze_target(1.0);
        run(&mut s, 120.0);
        let mut c = Canvas::new(640, 360);
        s.draw(&mut c);
        let heaps = [
            ("cubes", s.cubes.capacity()),
            ("particles", s.particles.capacity()),
            ("friends", s.friends.capacity()),
            ("fires", s.fires.capacity()),
            ("fireballs", s.fireballs.capacity()),
            ("pending_power", s.pending_power.capacity()),
            ("icicles", s.icicles.capacity()),
            ("mobs", s.mobs.capacity()),
            ("tips", s.tips.capacity()),
        ];
        for (what, cap) in heaps {
            assert_eq!(cap, 0, "{what} allocated on a weather screen");
        }
        assert!(s.comet.is_none(), "no comet");
        assert!(s.backdrop.is_none(), "an overlay weather screen paints no landscape");
        let hud = &s.hud;
        assert!(hud.caption.is_none() && hud.summary.is_none() && hud.toast.is_none() && hud.stats.is_none());
        assert!(s.mage.bubble.is_none() && s.warrior.bubble.is_none(), "nobody talks");
    }

    #[test]
    fn a_weather_screen_draws_only_weather_no_characters_or_hud() {
        let mut s = Scene::weather(320, 180, 14, Commitment::Steady.pace(), true);
        s.hud.toast("Snowlearner · não deve aparecer", 5.0);
        s.mage.say("Nem eu!", 5.0);
        run(&mut s, 1.0);
        let mut c = Canvas::new(320, 180);
        s.draw(&mut c);
        let lit = c.opaque_in(0, 0, 320, 180);
        // Flakes in the air plus the odd grain that settled before melting away.
        assert!(lit <= falling(&s) + 40, "{lit} opaque pixels but only {} flakes in the air", falling(&s));
        // The same world as a full scene shows the mage, the warrior and the toast.
        let mut full = Scene::new(320, 180, 14, Commitment::Steady.pace(), true);
        full.hud.toast("Snowlearner · não deve aparecer", 5.0);
        run(&mut full, 1.0);
        let mut f = Canvas::new(320, 180);
        full.draw(&mut f);
        assert!(f.opaque_in(0, 0, 320, 180) > lit + 200, "a full scene draws much more");
    }

    #[test]
    fn a_weather_screen_follows_the_freeze_level_set_from_outside_up_and_down() {
        let mut s = Scene::weather(320, 180, 15, Commitment::Steady.pace(), true);
        assert!(s.freeze_level() < 0.01, "starts clear");
        s.set_freeze_target(0.9);
        run(&mut s, 90.0);
        let up = s.freeze_level();
        assert!((up - 0.9).abs() < 0.08, "climbed to the primary's level: {up}");
        assert_eq!(s.glass_ice(), 1.0, "and the glass has its crystals");
        s.set_freeze_target(0.1);
        run(&mut s, 20.0);
        let down = s.freeze_level();
        assert!((down - 0.1).abs() < 0.06, "melted with the primary: {down}");
        assert_eq!(s.glass_ice(), 0.0, "clear glass below the line");
    }

    #[test]
    fn a_weather_screen_s_glass_freezes_only_once_its_pile_is_at_the_line() {
        let mut s = Scene::weather(320, 180, 19, Commitment::Steady.pace(), true);
        s.set_freeze_target(0.45);
        for _ in 0..(60 * 30) {
            s.step(1.0 / 30.0);
            assert_eq!(s.glass_ice(), 0.0, "crystals before the pile reached the line");
        }
        assert!((s.pile_level() - 0.75).abs() < 0.08, "the pile alone carries the level: {}", s.pile_level());
        s.set_freeze_target(0.8);
        run(&mut s, 60.0);
        let line = s.h as f32 * ICE_LINE;
        let half = (line + s.snow.cap()) / 2.0;
        assert!((s.snow.mean() - half).abs() < 5.0, "halfway from the line to the top: {} vs {half}", s.snow.mean());
        assert_eq!(s.glass_ice(), 1.0, "and the glass froze");
        s.set_freeze_target(1.0);
        run(&mut s, 60.0);
        assert!(s.freeze_level() > 0.98, "full with the primary: {}", s.freeze_level());
    }

    #[test]
    fn a_weather_screen_snows_as_hard_as_the_commitment_says() {
        let mut s = Scene::weather(320, 180, 16, Commitment::Steady.pace(), true);
        s.set_freeze_target(0.0);
        run(&mut s, 10.0);
        assert!(on_curve(&s), "{} falling", falling(&s));
        s.set_freeze_target(1.0);
        run(&mut s, 30.0);
        assert!(on_curve(&s), "as hard when buried (#180): {} falling", falling(&s));
    }

    /// A weather-only screen, a little buried, following a primary at `level`.
    fn weather_screen(level: f32) -> Scene {
        let mut s = Scene::weather(320, 180, 16, Commitment::Steady.pace(), true);
        s.set_freeze_target(level);
        s.follow_suns(0);
        run(&mut s, 60.0);
        s
    }

    #[test]
    fn a_weather_screen_shines_with_the_primary_s_sun_and_melts_its_share() {
        let mut s = weather_screen(0.4);
        let before = s.snow.total();
        assert!(before > 0.0 && falling(&s) > 0);
        s.follow_suns(1);
        assert!(s.sun_active(), "the primary's sun shines here too (#188)");
        let left = s.snow.total() / before;
        assert!((left - (1.0 - SUN_MELT)).abs() < 0.01, "melted {:.2}, not SUN_MELT", 1.0 - left);
        let at_sun = s.snow.total();
        run(&mut s, SUN_SECONDS - 0.5);
        assert!(s.sun_active());
        assert_eq!(falling(&s), 0, "no snow falls under the sun");
        assert!(s.snow.total() <= at_sun, "nothing piles up under the sun");
        run(&mut s, 1.0);
        assert!(!s.sun_active(), "it shines for SUN_SECONDS");
        s.follow_suns(1);
        run(&mut s, 1.0);
        assert!(!s.sun_active(), "the same sun shines once");
    }

    #[test]
    fn a_weather_screen_s_flakes_melt_into_steam_under_the_sun() {
        let mut s = weather_screen(0.4);
        let in_air = falling(&s);
        s.follow_suns(1);
        run(&mut s, SUN_FLAKE_S + 0.2);
        assert_eq!(falling(&s), 0, "all {in_air} flakes melted");
        assert!(s.particles.iter().any(|p| p.kind == Kind::Steam), "steam where they melted");
    }

    #[test]
    fn after_the_sun_a_weather_screen_follows_the_primary_again() {
        let mut s = weather_screen(0.4);
        s.follow_suns(1);
        run(&mut s, SUN_SECONDS + 0.5);
        let after = s.freeze_level();
        run(&mut s, 120.0);
        assert!(s.freeze_level() > after + 0.05, "the pile climbs back toward the primary's level");
        assert!(on_curve(&s), "the snowfall is back: {} falling", falling(&s));
    }

    #[test]
    fn a_screen_plugged_in_after_a_sun_gets_no_late_sun() {
        let mut s = Scene::weather(320, 180, 16, Commitment::Steady.pace(), true);
        s.follow_suns(3);
        assert!(!s.sun_active());
        s.follow_suns(4);
        assert!(s.sun_active());
        let mut primary = Scene::new(320, 180, 16, Commitment::Steady.pace(), true);
        primary.sun();
        assert_eq!(primary.suns(), 1);
    }

    #[test]
    fn the_freeze_target_is_ignored_by_a_full_scene_and_clamped_on_a_weather_one() {
        let mut full = Scene::new(240, 135, 17, Commitment::Steady.pace(), true);
        full.set_freeze_target(1.0);
        run(&mut full, 2.0);
        assert!(full.freeze_level() < 0.2, "the primary's level comes from its own mage");
        let mut s = Scene::weather(240, 135, 17, Commitment::Steady.pace(), true);
        s.set_freeze_target(7.0);
        run(&mut s, 60.0);
        assert!(s.freeze_level() <= 1.0);
        s.set_freeze_target(-3.0);
        run(&mut s, 30.0);
        assert!(s.freeze_level() < 0.05, "a negative level means clear: {}", s.freeze_level());
    }

    /// A scene over two monitors side by side, `W` columns each (#423).
    const W: i32 = 240;

    fn two_monitors(seed: u64, stage_x0: i32) -> Scene {
        monitors(seed, 2, (stage_x0 / W) as usize)
    }

    /// A scene over `n` monitors side by side, `W` columns each, the
    /// `primary`-th of them holding the HUD.
    fn monitors(seed: u64, n: i32, primary: usize) -> Scene {
        let mut s = Scene::new(n * W, 135, seed, Commitment::Steady.pace(), true);
        let slices: Vec<(i32, i32)> = (0..n).map(|i| (i * W, W)).collect();
        s.set_monitors(&slices, primary);
        s
    }

    #[test]
    fn a_warrior_walking_past_the_first_monitor_is_drawn_on_the_second_at_its_floor() {
        use crate::app::platform::{Rect, slices};
        let mut s = two_monitors(4, 0);
        s.warrior.act = warrior::Act::Wander;
        s.warrior.x = W as f32 + 20.0;
        let mut strip = Canvas::new(2 * W, 135);
        s.draw(&mut strip);
        // The second monitor is taller: 160 rows at this scale.
        let monitors = [Rect { x: 0, y: 0, w: W as u32, h: 135 }, Rect { x: W, y: 0, w: W as u32, h: 160 }];
        let second = slices(&monitors, 1)[1];
        let (sy, dy, rows) = second.rows(135);
        let mut c = Canvas::new(second.w, second.h);
        c.copy_from(&strip, second.x0, sy, dy, rows);
        let feet = second.h - s.snow.height_at(s.warrior.x + 6.0).round() as i32;
        let body = c.opaque_in(18, feet - warrior::HEIGHT, warrior::WIDTH + 4, warrior::HEIGHT);
        assert!(body >= 40, "drawn on the second monitor, standing on its floor: {body} px");
        assert_eq!(c.opaque_in(18, 0, warrior::WIDTH + 4, dy), 0, "nothing above the scene on the taller monitor");
    }

    #[test]
    fn the_warrior_wanders_over_every_monitor_of_the_strip() {
        let mut s = two_monitors(9, 0);
        let mut seen = [false; 2];
        for _ in 0..(600.0 * 10.0) as i32 {
            s.step(0.1);
            let x = s.warrior.x + warrior::WIDTH as f32 / 2.0;
            seen[((x / W as f32) as usize).min(1)] = true;
        }
        assert_eq!(seen, [true, true], "he goes from one screen to the other");
    }

    #[test]
    fn over_a_long_run_mobs_reach_every_monitor_of_the_strip() {
        let mut s = two_monitors(5, 0);
        let mut seen = [false; 2];
        for i in 0..(900.0 * 10.0) as i32 {
            if i % 300 == 0 {
                s.spawn_mobs();
            }
            s.step(0.1);
            for m in &s.mobs {
                let x = m.center();
                if (0.0..(2 * W) as f32).contains(&x) {
                    seen[(x / W as f32) as usize] = true;
                }
            }
        }
        assert_eq!(seen, [true, true], "mobs on both monitors");
    }

    /// The frost mage on his own, with nothing to stop his walk: no lesson,
    /// no throws, no monsters, no duel.
    fn patrol(n: i32, seed: u64) -> Scene {
        let mut s = monitors(seed, n, 0);
        (s.next_throw, s.next_summon, s.next_icicles) = (f32::MAX, f32::MAX, f32::MAX);
        (s.next_mobs, s.next_owl) = (f32::MAX, f32::MAX);
        s.warrior.x = -1000.0;
        s
    }

    #[test]
    fn the_frost_mage_patrols_every_monitor_of_the_row_and_turns_only_at_its_outer_edges() {
        for n in [2, 3] {
            for seed in 0..4 {
                let mut s = patrol(n, seed);
                let (min, max) = (2.0, (n * W - mage::WIDTH) as f32 - 2.0);
                let mut seen = vec![false; n as usize];
                for _ in 0..(300.0 * 10.0) as i32 {
                    let (was, dir) = (s.mage.x, s.mage.dir);
                    // Sliding down a pile turns him on its own (#117).
                    let walking = |s: &Scene| s.mage.act == mage::Act::Walk && s.mage_run.is_none() && !s.duel.on();
                    let walked = walking(&s);
                    s.step(0.1);
                    let x = s.mage.x + mage::WIDTH as f32 / 2.0;
                    seen[((x / W as f32) as usize).min(n as usize - 1)] = true;
                    if s.mage.dir != dir && walked && walking(&s) {
                        let at = s.mage.x;
                        assert!(at == min || at == max, "{n} monitors, seed {seed}: turned at {at} (was {was})");
                    }
                }
                assert!(seen.iter().all(|&m| m), "{n} monitors, seed {seed}: stood on {seen:?}");
            }
        }
    }

    #[test]
    fn the_fire_mage_arrives_on_the_frost_mages_monitor_across_from_him_clear_of_the_panel() {
        let panel = (W + 150, 60, 80, 70); // over the middle monitor's right side
        for n in [2, 3] {
            for seed in 0..6 {
                for step in 0..(n * W / 7) {
                    let mut s = monitors(seed, n, 0);
                    s.keep_clear = Some(panel);
                    s.mage.x = (step * 7) as f32 - mage::WIDTH as f32 / 2.0;
                    s.mage.x = s.mage.x.clamp(2.0, (n * W - mage::WIDTH) as f32 - 2.0);
                    let mx = s.mage.x + mage::WIDTH as f32 / 2.0;
                    let on = (mx / W as f32) as i32;
                    s.set_practicing(true);
                    let x = s.pyro.x;
                    let (lo, hi) = ((on * W) as f32, ((on + 1) * W) as f32);
                    let at = format!("{n} monitors, seed {seed}, frost mage at {mx}: fire mage at {x}");
                    assert!(x >= lo && x + mage::WIDTH as f32 <= hi, "{at}: whole, on his monitor");
                    assert!(!s.near_panel(x), "{at}: inside the panel's spot");
                    let across = (x + mage::WIDTH as f32 / 2.0 - mx).signum();
                    let roomier = if mx - lo < (hi - lo) / 2.0 { 1.0 } else { -1.0 };
                    assert_eq!(across, roomier, "{at}: across from him, on the side with room");
                }
            }
        }
    }

    #[test]
    fn by_the_edge_between_two_monitors_the_fire_mage_stays_on_the_frost_mages_side() {
        for seed in 0..6 {
            for (mx, lo, hi) in [(W as f32 - 4.0, 0.0, W as f32), (W as f32 + 4.0, W as f32, 2.0 * W as f32)] {
                let mut s = two_monitors(seed, 0);
                s.mage.x = mx - mage::WIDTH as f32 / 2.0;
                s.set_practicing(true);
                let x = s.pyro.x;
                assert!(x >= lo && x + mage::WIDTH as f32 <= hi, "seed {seed}, frost mage at {mx}: fire mage at {x}");
                assert!((x - mx).abs() > 40.0, "seed {seed}: on the side with room, {x} for {mx}");
            }
        }
    }

    #[test]
    fn with_no_room_on_his_monitor_the_fire_mage_takes_the_nearest_spot_on_the_row() {
        let mut s = two_monitors(2, 0);
        s.keep_clear = Some((W, 0, W, 135)); // the panel covers the whole second monitor
        s.mage.x = W as f32 + 100.0;
        s.set_practicing(true);
        let x = s.pyro.x;
        assert!(x + mage::WIDTH as f32 <= W as f32, "on the first monitor, the nearest with room: {x}");
        assert!(x > W as f32 - mage::WIDTH as f32 - 3.0, "as near as it gets: {x}");
    }

    #[test]
    fn the_toast_and_the_hud_stay_on_the_primary_monitor() {
        // The primary is the right monitor.
        let mut s = two_monitors(3, W);
        s.hud.toast("hello there", 5.0);
        let mut c = Canvas::new(2 * W, 135);
        s.draw(&mut c);
        let mut bare = Canvas::new(2 * W, 135);
        s.hud.toast = None;
        s.draw(&mut bare);
        let diff = |x0: i32| {
            (0..20)
                .flat_map(|y| (x0..x0 + W).map(move |x| (x, y)))
                .filter(|&(x, y)| c.get(x, y) != bare.get(x, y))
                .count()
        };
        assert_eq!(diff(0), 0, "no toast on the other monitor");
        assert!(diff(W) > 20, "the toast centered on the primary");
    }

    #[test]
    fn a_new_layout_keeps_the_frost_mage_where_he_is_on_the_row() {
        let mut s = two_monitors(3, 0);
        s.mage.x = W as f32 + 60.0;
        s.set_monitors(&[(0, W), (W, W)], 1);
        assert_eq!(s.mage.x, W as f32 + 60.0, "not pulled onto the primary");
    }

    #[test]
    fn with_one_monitor_the_scene_is_what_it_always_was() {
        let (mut a, mut b) = (
            Scene::new(W, 135, 8, Commitment::Steady.pace(), true),
            Scene::new(W, 135, 8, Commitment::Steady.pace(), true),
        );
        b.set_monitors(&[(0, W)], 0);
        assert_eq!(b.stage, None, "the whole scene is the stage");
        let (mut ca, mut cb) = (Canvas::new(W, 135), Canvas::new(W, 135));
        for _ in 0..300 {
            a.step(1.0 / 30.0);
            b.step(1.0 / 30.0);
        }
        a.draw(&mut ca);
        b.draw(&mut cb);
        assert_eq!(ca.bytes(), cb.bytes(), "same seed, same frames");
    }

    #[test]
    fn with_one_monitor_the_fire_mage_arrives_where_he_always_did() {
        for x in [10.0, 60.0, 150.0, 200.0] {
            let mut s = Scene::new(W, 135, 1, Commitment::Steady.pace(), true);
            s.mage.x = x;
            let mx = x + mage::WIDTH as f32 / 2.0;
            let before = if mx < W as f32 / 2.0 { W as f32 * 0.72 } else { W as f32 * 0.18 };
            s.set_practicing(true);
            assert_eq!(s.pyro.x, before.min((W - mage::WIDTH) as f32 - 2.0), "frost mage at {x}");
        }
    }

    #[test]
    fn unplugging_the_second_monitor_brings_everyone_back_onto_the_first() {
        let mut s = two_monitors(6, 0);
        s.warrior.x = W as f32 + 100.0;
        s.mage.x = W as f32 + 150.0; // the frost mage stood on the unplugged one
        s.resize(W, 135);
        s.set_monitors(&[(0, W)], 0);
        assert!(s.warrior.x + warrior::WIDTH as f32 <= W as f32, "the warrior is back: {}", s.warrior.x);
        assert!(s.mage.x + mage::WIDTH as f32 <= W as f32);
        run(&mut s, 2.0);
        let mut c = Canvas::new(W, 135);
        s.draw(&mut c);
    }

    #[test]
    fn the_hand_carries_the_warrior_and_the_mage_across_the_edge_and_drops_them_on_the_next_monitor() {
        use crate::app::platform::{Rect, slices};
        let second =
            slices(&[Rect { x: 0, y: 0, w: W as u32, h: 135 }, Rect { x: W, y: 0, w: W as u32, h: 135 }], 1)[1];
        for who in [hand::Who::Warrior, hand::Who::Mage] {
            let mut s = two_monitors(7, 0);
            s.mage.x = 40.0;
            s.warrior.x = 140.0;
            let (x, width, height) = match who {
                hand::Who::Warrior => (s.warrior.x, warrior::WIDTH, warrior::HEIGHT),
                hand::Who::Mage => (s.mage.x, mage::WIDTH, mage::HEIGHT),
            };
            let feet = s.feet_y(x + width as f32 / 2.0);
            s.set_hand(true);
            assert_eq!(s.grab_at(x + width as f32 / 2.0, feet - 6.0), Some(who), "picked up on the first monitor");
            // Across the edge, a few steps at a time, as a mouse moves.
            let mut hx = x + width as f32 / 2.0;
            while hx < W as f32 + 100.0 {
                hx += 12.0;
                s.hand_move(hx, 60.0);
                s.step(1.0 / 30.0);
            }
            let held = |s: &Scene| match who {
                hand::Who::Warrior => (s.warrior.x, s.lift_warrior.map(|l| l.y)),
                hand::Who::Mage => (s.mage.x, s.lift_mage.map(|l| l.y)),
            };
            let (at, lifted) = held(&s);
            assert!(at > W as f32, "{who:?} carried onto the second monitor: {at}");
            // What the second monitor's window shows: his body there, in the air.
            s.hand = None;
            let mut strip = Canvas::new(2 * W, 135);
            s.draw(&mut strip);
            let (sy, dy, rows) = second.rows(135);
            let mut c = Canvas::new(second.w, second.h);
            c.copy_from(&strip, second.x0, sy, dy, rows);
            let top = lifted.expect("still held").round() as i32 - height;
            let body = c.opaque_in(at.round() as i32 - second.x0 - 2, top, width + 4, height);
            assert!(body >= 30, "{who:?} drawn on the second monitor while carried: {body} px");
            s.release();
            for _ in 0..150 {
                if held(&s).1.is_none() {
                    break;
                }
                s.step(1.0 / 30.0);
            }
            let (at, lifted) = held(&s);
            assert_eq!(lifted, None, "{who:?} landed");
            assert!(s.holding().is_none());
            let center = at + width as f32 / 2.0;
            assert!((W as f32..(2 * W) as f32).contains(&center), "{who:?} dropped on the second monitor: {center}");
        }
    }

    /// #598: how a spell that hits the frost mage moved him.
    #[derive(Debug)]
    struct Flew {
        /// His left edge before the hit and once he is on his feet.
        from: f32,
        to: f32,
        /// Away from the fire mage (±1).
        away: f32,
        /// Highest his feet went over the snow under him (px).
        high: f32,
        lay: bool,
        thrown: bool,
        staggered: bool,
        /// From the hit until he is on his feet (s).
        took: f32,
    }

    impl Flew {
        fn went(&self) -> f32 {
            (self.to - self.from) * self.away
        }
    }

    /// Steps `s` until a hit has landed on the frost mage and his throw is over.
    fn watch_him(s: &mut Scene, away: f32) -> Flew {
        let mut f = Flew {
            from: s.mage.x,
            to: s.mage.x,
            away,
            high: 0.0,
            lay: false,
            thrown: false,
            staggered: false,
            took: 0.0,
        };
        let mut hit = false;
        for _ in 0..8 * 60 {
            let x = s.mage.x;
            s.step(1.0 / 60.0);
            let (thrown, staggered) = (s.mage.thrown(), s.mage.act == mage::Act::Stagger);
            if !hit && (thrown.is_some() || staggered) {
                (hit, f.from) = (true, x);
            }
            if !hit {
                continue;
            }
            f.took += 1.0 / 60.0;
            (f.thrown, f.staggered) = (f.thrown || thrown.is_some(), f.staggered || staggered);
            // Above the straight line from the snow he left to the snow he lands on.
            if let Some(t) = thrown.filter(|t| s.mage.t < t.throw.flight) {
                let half = mage::WIDTH as f32 / 2.0;
                let (from, to) = (s.feet_y(t.from + half), s.feet_y(t.to + half));
                let line = from + (to - from) * s.mage.t / t.throw.flight;
                f.high = f.high.max(line - s.feet_of(hand::Who::Mage));
            }
            f.lay |= thrown.is_some_and(|t| t.throw.turns(s.mage.t) == Some(1));
            if thrown.is_none() && !staggered {
                f.to = s.mage.x;
                return f;
            }
        }
        panic!("no hit, or it never ended: {f:?}");
    }

    /// A right answer of `spell` in `form` on the frost mage at `x` (None:
    /// in the middle), in a lesson on a wide screen.
    fn spell_on_him(seed: u64, spell: Spell, form: Option<Form>, x: Option<f32>) -> Flew {
        let mut s = wide(seed, 20.0);
        s.summon_odds = 0.0;
        let pyro = s.pyro.x + mage::WIDTH as f32 / 2.0;
        s.mage.x = x.unwrap_or(232.0);
        let away = if s.mage.x + mage::WIDTH as f32 / 2.0 > pyro { 1.0 } else { -1.0 };
        match form {
            Some(form) => s.form_next(form),
            None => s.summon_next(),
        }
        s.celebrate(1.0, spell, 0.0);
        watch_him(&mut s, away)
    }

    const SPELL_FORMS: [Form; 4] = [Form::Fireball, Form::Phoenix, Form::FlameWave, Form::MeteorRain];

    #[test]
    fn a_spark_rocks_him_a_fireball_hops_him_back_and_a_blaze_throws_him() {
        for seed in 0..6 {
            for form in SPELL_FORMS {
                let spark = spell_on_him(seed, Spell::Spark, Some(form), None);
                assert!(spark.staggered && !spark.thrown, "{form:?} spark: {spark:?}");
                assert!(spark.went().abs() < 10.0 && spark.high < 1.0, "{form:?} spark as today: {spark:?}");

                let hop = spell_on_him(seed, Spell::Fireball, Some(form), None);
                assert!(hop.thrown && !hop.lay, "{form:?} fireball: {hop:?}");
                assert!((hop.went() - 18.0).abs() < 0.5, "{form:?} hops back about 18 px: {hop:?}");
                assert!((4.0..=8.0).contains(&hop.high), "{form:?} a hop: {hop:?}");

                let blaze = spell_on_him(seed, Spell::Blaze, Some(form), None);
                assert!(blaze.thrown && blaze.lay, "{form:?} blaze lies down: {blaze:?}");
                assert!((blaze.went() - 40.0).abs() < 0.5, "{form:?} thrown about 40 px: {blaze:?}");
                assert!((17.0..=23.0).contains(&blaze.high), "{form:?} about 20 px up: {blaze:?}");
                assert!(blaze.took < 2.0, "{form:?} on his feet within 2 s: {blaze:?}");
            }
        }
    }

    #[test]
    fn the_pillar_throws_him_straight_up_and_a_summon_only_rocks_him() {
        for seed in 0..6 {
            for (spell, high) in [(Spell::Fireball, 4.0..=8.0), (Spell::Blaze, 17.0..=23.0)] {
                let pillar = spell_on_him(seed, spell, Some(Form::FirePillar), None);
                assert!(pillar.thrown && pillar.went() == 0.0, "{spell:?} pillar: {pillar:?}");
                assert!(high.contains(&pillar.high), "{spell:?} pillar: {pillar:?}");
                let summon = spell_on_him(seed, spell, None, None);
                assert!(summon.staggered && !summon.thrown, "{spell:?} summon: {summon:?}");
            }
        }
    }

    #[test]
    fn the_comet_throws_him_a_little_farther_than_a_blaze_along_its_way() {
        for seed in 0..6 {
            let mut s = wide(seed, 20.0);
            s.set_practicing(false);
            run(&mut s, 2.0);
            s.comet();
            let travel = s.comet.as_ref().unwrap().travel();
            let comet = watch_him(&mut s, travel);
            assert!(comet.thrown && comet.lay, "{comet:?}");
            let room = (s.stage_span().1 - mage::WIDTH as f32 - 2.0 - comet.from) * travel.max(0.0)
                + (comet.from - 2.0) * (-travel).max(0.0);
            if room >= mage::COMET_LAUNCH.reach {
                assert!((comet.went() - mage::COMET_LAUNCH.reach).abs() < 0.5, "seed {seed}: {comet:?}");
                assert!(comet.went() > 40.0);
            }
            assert!(comet.took < 2.0, "{comet:?}");
        }
    }

    #[test]
    fn against_the_edge_he_goes_straight_up_and_always_lands_on_the_stage() {
        for seed in 0..8 {
            let s = wide(seed, 20.0);
            let pyro = s.pyro.x + mage::WIDTH as f32 / 2.0;
            let (lo, hi) = (2.0, 480.0 - mage::WIDTH as f32 - 2.0);
            // At the edge away from the fire mage, then a step in from it.
            let edge = if pyro < 240.0 { hi } else { lo };
            for x in [edge, edge + (240.0 - edge).signum() * 10.0] {
                let f = spell_on_him(seed, Spell::Blaze, Some(Form::Fireball), Some(x));
                assert!(f.thrown, "{f:?}");
                assert!((lo..=hi).contains(&f.to), "seed {seed}: lands on the stage: {f:?}");
                assert!(f.went() >= 0.0, "never toward the fire mage: {f:?}");
                assert!(f.went() <= 10.0 + 1e-3, "no room left, no farther: {f:?}");
                assert!(f.high > 15.0, "still up in the air: {f:?}");
            }
        }
    }

    #[test]
    fn a_spell_that_lands_while_he_is_thrown_melts_its_share_and_does_not_throw_him_again() {
        let mut s = wide(3, 40.0);
        s.mage.x = 200.0;
        let mx = s.mage.x + mage::WIDTH as f32 / 2.0;
        s.impact(mx, 100.0, s.pace.melt_fraction, Spell::Blaze);
        let first = s.mage.thrown().expect("thrown");
        for wait in [0.3, 1.0] {
            run(&mut s, wait - if wait > 0.5 { 0.3 } else { 0.0 });
            let before = s.snow.total();
            let mx = s.mage.x + mage::WIDTH as f32 / 2.0;
            s.impact(mx, 100.0, s.pace.melt_fraction, Spell::Blaze);
            assert!(s.snow.total() < before, "it melts what it always melts");
            assert_eq!(s.mage.thrown(), Some(first), "at {wait} s: the same throw goes on");
            assert_eq!(s.mage.act, mage::Act::Knockback);
        }
    }

    #[test]
    fn the_magic_hand_ends_a_throw_and_no_ski_run_starts_while_he_is_thrown() {
        for seed in [3, 7, 11] {
            let mut s = on_a_peak(seed, true, 1.2);
            let mx = s.mage.x + mage::WIDTH as f32 / 2.0;
            s.impact(mx, 60.0, 0.0, Spell::Blaze);
            assert!(s.mage.thrown().is_some());
            while s.mage.thrown().is_some() {
                s.step(1.0 / 60.0);
                assert!(s.mage_run.is_none() && !s.mage.sliding, "seed {seed}: no ski run while thrown");
            }
        }
        let mut s = wide(5, 20.0);
        let mx = s.mage.x + mage::WIDTH as f32 / 2.0;
        s.impact(mx, 100.0, 0.0, Spell::Blaze);
        run(&mut s, 0.3);
        let (x, feet) = (s.mage.x + 8.0, s.feet_of(hand::Who::Mage));
        assert_eq!(s.grab_at(x, feet - 10.0), Some(hand::Who::Mage), "caught in the air");
        assert_eq!(s.mage.thrown(), None, "the hand ends the throw");
        s.release();
        run(&mut s, 2.0);
        assert!(s.lift_mage.is_none());
        assert_eq!(s.mage.act, mage::Act::Watch, "back to watching the lesson");
    }

    /// Risk of #598: a later crater falls where he landed. Today he only
    /// staggered: `today` puts him back where he was and staggers him instead.
    fn ten_blazes(seed: u64, today: bool) -> f32 {
        let mut s = wide(seed, 30.0);
        s.summon_odds = 0.0;
        let before = s.snow.total();
        for _ in 0..10 {
            s.celebrate(1.0, Spell::Blaze, 0.0);
            for _ in 0..(3.5 * 60.0) as usize {
                let x = s.mage.x;
                s.step(1.0 / 60.0);
                if today && s.mage.thrown().is_some() {
                    s.mage.end_throw();
                    s.mage.x = x;
                    s.mage.stagger();
                }
            }
        }
        (before - s.snow.total()) / before
    }

    #[test]
    fn ten_blazes_in_a_row_melt_what_they_melted_before_the_throw() {
        for seed in 0..6 {
            let (now, today) = (ten_blazes(seed, false), ten_blazes(seed, true));
            assert!(today > 0.3, "seed {seed}: ten blazes melt plenty: {today}");
            assert!((now - today).abs() <= 0.03, "seed {seed}: {now} melted, {today} before");
        }
    }

    #[test]
    fn a_scene_with_no_spell_never_throws_him() {
        let mut s = Scene::new(240, 135, 9, Commitment::Relentless.pace(), true);
        for _ in 0..(400.0 * 30.0) as usize {
            s.step(1.0 / 30.0);
            assert!(s.mage.thrown().is_none(), "nothing threw him");
        }
    }

    /// The longest thing `who` may say in an angry meeting, in either language.
    fn longest_rival_line(who: hand::Who) -> &'static str {
        let sets = match who {
            hand::Who::Mage => [Lines::MageRival, Lines::MageRivalWon, Lines::MageRivalLost],
            hand::Who::Warrior => [Lines::WarriorRival, Lines::WarriorRivalWon, Lines::WarriorRivalLost],
        };
        sets.iter()
            .flat_map(|l| [Native::PtBr, Native::En].map(|n| l.get(n)))
            .flatten()
            .copied()
            .max_by_key(|l| crate::render::font::text_width(l))
            .unwrap()
    }

    /// #615: a line said in the angry stop never covers a pixel of the anger
    /// meter, whoever says it: the meter drawn with the bubbles is the meter
    /// drawn without them.
    #[test]
    fn a_line_said_in_the_angry_stop_never_covers_the_anger_meter() {
        for who in [hand::Who::Mage, hand::Who::Warrior] {
            let line = longest_rival_line(who);
            for (w, h) in [(320, 180), (480, 270)] {
                for seed in 0..6 {
                    let mut s = Scene::new(w, h, seed, Commitment::Steady.pace(), true);
                    s.snow.dust(h as f32 * ICE_LINE * 0.3);
                    s.stage_duel(true);
                    let mut frames = 0;
                    for _ in 0..(20.0 * 30.0) as i32 {
                        s.step(1.0 / 30.0);
                        if !s.duel.on() {
                            if frames > 0 {
                                break;
                            }
                            continue;
                        }
                        if frames == 0 {
                            // Only `who` speaks, so a covered meter is his doing.
                            (s.mage.bubble, s.warrior.bubble) = (None, None);
                            match who {
                                hand::Who::Mage => s.mage.say(line, duel::LINE_S),
                                hand::Who::Warrior => s.warrior.say(line, duel::LINE_S),
                            }
                        }
                        frames += 1;
                        let mut meter = Canvas::new(w, h);
                        s.duel.draw(&mut meter);
                        let mut spoken = Canvas::new(w, h);
                        s.draw(&mut spoken);
                        let bubbles = (s.mage.bubble.take(), s.warrior.bubble.take());
                        let mut silent = Canvas::new(w, h);
                        s.draw(&mut silent);
                        (s.mage.bubble, s.warrior.bubble) = bubbles;
                        let covered = (0..h)
                            .flat_map(|y| (0..w).map(move |x| (x, y)))
                            .filter(|&(x, y)| meter.opaque_in(x, y, 1, 1) == 1)
                            .filter(|&(x, y)| spoken.get(x, y) != silent.get(x, y))
                            .count();
                        assert_eq!(covered, 0, "{who:?} {w}x{h} seed {seed}, frame {frames}: \"{line}\"");
                    }
                    assert!(frames > 0, "{who:?} {w}x{h} seed {seed}: they met in anger");
                }
            }
        }
    }

    /// The lowest row the bubbles take: where `s` drawn with them differs from
    /// `s` drawn without them.
    fn bubbles_bottom(s: &mut Scene) -> Option<i32> {
        let mut spoken = Canvas::new(s.w, s.h);
        s.draw(&mut spoken);
        let bubbles = (s.mage.bubble.take(), s.warrior.bubble.take());
        let mut silent = Canvas::new(s.w, s.h);
        s.draw(&mut silent);
        (s.mage.bubble, s.warrior.bubble) = bubbles;
        (0..s.h).rev().find(|&y| (0..s.w).any(|x| spoken.get(x, y) != silent.get(x, y)))
    }

    /// #615: the line said in the angry stop outlasts it, and stays where it
    /// was when the meter goes: it does not drop onto the speaker's head.
    #[test]
    fn a_line_said_in_the_angry_stop_stays_put_when_the_stop_ends() {
        let mut checked = 0;
        for seed in 0..20 {
            let mut s = Scene::new(320, 180, seed, Commitment::Steady.pace(), true);
            s.snow.dust(180.0 * ICE_LINE * 0.3);
            s.stage_duel(true);
            let mut before = None;
            for _ in 0..(20.0 * 30.0) as i32 {
                let was_on = s.duel.on();
                s.step(1.0 / 30.0);
                let talking = s.mage.bubble.is_some() || s.warrior.bubble.is_some();
                if s.duel.on() && talking {
                    before = bubbles_bottom(&mut s);
                } else if was_on && !s.duel.on() {
                    if talking && before.is_some() {
                        assert_eq!(bubbles_bottom(&mut s), before, "seed {seed}");
                        checked += 1;
                    }
                    break;
                }
            }
        }
        assert!(checked >= 3, "only {checked} lines outlasted the stop");
    }
}
