//! The warrior trying to survive your frozen screen: builds campfires, gives
//! tips, freezes solid if you ignore him, and thaws when you speak.

use crate::render::canvas::{Canvas, Rgba, hex};
use crate::render::font;

const PAL: &[(char, Rgba)] = &[
    ('O', hex(0xf2e6c8)),
    ('M', hex(0x9aa4b8)),
    ('m', hex(0x5c6478)),
    ('F', hex(0xf4c49a)),
    ('E', hex(0x141028)),
    ('R', hex(0xc8561e)),
    ('T', hex(0x3f8a4a)),
    ('t', hex(0x2a5e33)),
    ('B', hex(0x6b3f1d)),
    ('b', hex(0xffd64a)),
    ('P', hex(0x5a4a3a)),
    ('K', hex(0x3a2718)),
    ('S', hex(0x8b5a2b)),
    ('Y', hex(0xc9a24a)),
    ('W', hex(0xe0a050)),
];

/// Same sprite, re-colored as an ice statue.
const ICE: &[(char, Rgba)] = &[
    ('O', hex(0xffffff)),
    ('M', hex(0xc8f4ff)),
    ('m', hex(0x8ad8f5)),
    ('F', hex(0xc8f4ff)),
    ('E', hex(0x2a5a9a)),
    ('R', hex(0x8ad8f5)),
    ('T', hex(0x4ea2d8)),
    ('t', hex(0x2a5a9a)),
    ('B', hex(0x4ea2d8)),
    ('b', hex(0xffffff)),
    ('P', hex(0x4ea2d8)),
    ('K', hex(0x2a5a9a)),
    ('S', hex(0x8ad8f5)),
    ('Y', hex(0xc8f4ff)),
    ('W', hex(0x8ad8f5)),
];

const UPPER: &[&str] = &[
    "..O.....O...",
    "..OMMMMMO...",
    "...MMMMMM...",
    "..mMMMMMMm..",
    "...FFFEFF...",
    "...FFFFFF...",
    "..RRFFFFRR..",
    "..RRRRRRR...",
    ".TTRRRRRTT..",
    "YTTTTTTTTTF.",
    "SSTTTTTTTt..",
    "SSBBBbBBBB..",
    "YSTTTTTTTt..",
];
/// What he carries on his back (#425), drawn behind him from 2 px past his
/// back (facing right): the bow's stave curving down his back (`W`), the
/// quiver's fletching over it (`R`), and the sword's pommel, grip, guard and
/// blade up over his shoulder (`Y`, `B`, `b`, `M`); the rest of each hides
/// behind his body.
const BACK: &[&str] = &[
    "................",
    ".RR.............",
    "..WY............",
    ".W.B............",
    ".Wbbb...........",
    "W..M............",
    "W..M............",
    "W..M............",
    "W...............",
    "W...............",
    ".W..............",
    ".W..............",
    ".W..............",
    "..W.............",
];
/// The back layer starts this far behind his sprite's left edge (px).
const BACK_LEFT: i32 = 2;
const BOW_ON_BACK: &str = "W";
const SWORD_ON_BACK: &str = "YBbM";
/// Taking the sword off his back, and putting it back (s).
pub const DRAW_S: f32 = 0.2;
/// After the bow comes off his back, how long he takes an arrow from the
/// quiver before nocking it (s): within the time the bow is already out, so
/// the arrow leaves when it always did.
const ARROW_TAKE_S: f32 = 0.08;

const LEGS_STAND: &[&str] = &["..PPP..PPP..", "..PPP..PPP..", "..KKK..KKK.."];
const LEGS_STEP: &[&str] = &["..PPP.PPP...", "...PP..PP...", "...KKK.KKK.."];
const LEGS_SIT: &[&str] = &["..PPPPPPPK.."];
/// Crouched on his skis, sliding down a pile (#117): the skis stick out past
/// his boots and the front tip turns up (drawn with the legs).
const LEGS_SKI: &[&str] = &[".PPPP..PPPP.", ".KKKK..KKKK.", "RRRRRRRRRRRR"];
/// Skis stick out this far past the sprite in front (px).
const SKI_TIP: i32 = 2;
/// The ski behind the near one, in the shade (#659).
const SKI_FAR: u32 = 0x8a3a12;
/// The ski pole in his hands (#659).
const POLE: u32 = 0xcfd6e0;

pub const WIDTH: i32 = 12;
pub const HEIGHT: i32 = 16;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    Wander,
    /// Kneeling, striking sparks. Finishes with `Event::FireLit`.
    Build,
    /// Sitting by the fire.
    Warm,
    Frozen,
    Cheer,
    /// Sword out, going after a mob.
    Fight,
    /// Fell at the bottom of a ski run: rolls over, lies there, gets up (#117).
    Tumble,
    /// Angry at the frost mage: shakes his sword at him (#495).
    Anger,
    /// Thrown by the last blow of a duel: turns over in the air, lies on his
    /// back and gets up (`duel::turns`).
    Knockback,
    /// Knocked down in the middle of a duel (#599): pushed back onto his
    /// back for a moment (`duel::KNOCKDOWN`), then up where he fell.
    Knockdown,
}

pub enum Event {
    FireLit {
        x: f32,
    },
    /// Sword swing landing around `x`.
    Strike {
        x: f32,
    },
    /// The arrow leaves the bow at `x`, `y` px above his feet (#118).
    Shoot {
        x: f32,
        y: f32,
    },
}

#[derive(Clone)]
pub struct Bubble {
    pub text: String,
    pub left: f32,
    /// Said on its own, not in reply to the learner: waits until they are
    /// away and goes as they come back (#260).
    pub ambient: bool,
}

/// How far behind him (px) a foe must be before he turns to it (#453).
const TURN_SLACK: f32 = 2.0;

#[derive(Clone)]
pub struct Warrior {
    pub x: f32,
    pub dir: f32,
    pub act: Act,
    pub t: f32,
    /// How angry he is in a duel's angry stop, 0 to 1: the size of his mark (#600).
    pub anger: f32,
    /// 1 = toasty, 0 = frozen solid.
    pub warmth: f32,
    walk_t: f32,
    target: f32,
    pub bubble: Option<Bubble>,
    /// Center x of the mob he should fight, set by the scene each frame.
    pub foe: Option<f32>,
    swing_cd: f32,
    swing_t: f32,
    /// Time left on the finishing strike's arc (#113).
    finish_t: f32,
    /// Time left with the bow out (#118); the arrow leaves at `LOOSE_AT`.
    bow_t: f32,
    /// The bow is raised at something overhead (the ice owl, #385).
    aim_up: bool,
    /// Sliding down a steep pile (set by the scene): crouched, no steps.
    pub sliding: bool,
    /// How fast the run goes (px/s, set by the scene): the pole drags while
    /// it is slow and is held back level once it is fast (#659).
    pub run_speed: f32,
    /// Time left taking the sword off his back as a fight starts, and putting
    /// it back once it is over (#425).
    draw_t: f32,
    sheathe_t: f32,
    /// Time left on a thrust of the sword (#495).
    thrust_t: f32,
    /// How far the ice of a duel has closed around him: 0 none, 1 whole. He
    /// is held, never `Act::Frozen`.
    pub shell: f32,
    /// Taking his place in a duel: his legs run.
    running: bool,
}

const BUILD_TIME: f32 = 2.5;
/// A tumble: rolling (s), then lying flat until `TUMBLE_LIE`, then up at `TUMBLE_S`.
const TUMBLE_ROLL: f32 = 0.6;
const TUMBLE_LIE: f32 = 1.3;
pub const TUMBLE_S: f32 = 1.6;
/// Rolling speed at the start of a tumble (px/s), slowing to a stop.
const TUMBLE_SPEED: f32 = 22.0;
/// How long the finishing strike's arc stays on screen (s).
pub const FINISH_SHOW: f32 = 0.45;
/// How long a sword swing shows (s): the blade sweeps from overhead through
/// `SWORD_SLASH` (for `SLASH_FOR`) to `SWORD_FORWARD`, leaving a trail (#386).
/// Only the drawing; a strike still comes every 0.6 s.
const SWING_SHOW: f32 = 0.3;
const SLASH_FOR: f32 = 0.08;
/// Where the trail starts (rad, screen y down): just behind straight up.
const TRAIL_FROM: f32 = -1.75;
/// Where the trail reaches while the blade is in `SWORD_SLASH`, and in `SWORD_FORWARD`.
const TRAIL_SLASH: f32 = -0.75;
const TRAIL_FORWARD: f32 = 0.3;
/// The trail's band around the hand (px): dithered inside, a solid edge at
/// `TRAIL_OUT`, about the blade's reach and below the warmth meter.
const TRAIL_IN: f32 = 5.0;
const TRAIL_OUT: f32 = 11.0;
/// The warrior's fire (#401): the cut's edge burns hottest, its inside
/// cools from yellow to orange to red, never ice blue.
const FIRE: [Rgba; 4] = [hex(0xfff4b0), hex(0xffc13d), hex(0xff7a2a), hex(0xd93a2a)];

/// The fire colour at `inside` (0 at the hand side of a cut, 1 at its edge).
fn fire_at(inside: f32) -> Rgba {
    if inside >= 1.0 {
        FIRE[0]
    } else if inside >= 0.66 {
        FIRE[1]
    } else if inside >= 0.33 {
        FIRE[2]
    } else {
        FIRE[3]
    }
}

const SWORD_PAL: &[(char, Rgba)] =
    &[('W', hex(0xf4f7ff)), ('L', hex(0x9aa4b8)), ('G', hex(0xffd64a)), ('H', hex(0x6b3f1d)), ('Y', hex(0xc9a24a))];

/// A pose of the sword: its rows (facing right) and where his hand holds it.
struct Sword {
    rows: &'static [&'static str],
    hand: (i32, i32),
}

/// Raised between swings: a pointed blade with a light and a dark edge, the
/// crossguard, the grip in his hand and the pommel (#386).
const SWORD_UP: Sword = Sword {
    rows: &[".W..", ".WL.", ".WL.", ".WL.", ".WL.", ".WL.", ".WL.", ".WL.", "GGGG", ".HH.", ".HH.", ".YY."],
    hand: (1, 10),
};
/// Halfway down the cut, pointing up and forward.
const SWORD_SLASH: Sword = Sword {
    rows: &[
        ".........W",
        "........WL",
        ".......WL.",
        "......WL..",
        ".....WL...",
        "..G.WL....",
        "...G......",
        "..H.G.....",
        ".H........",
        "Y.........",
    ],
    hand: (1, 8),
};
/// The cut landing: the blade straight out at the foe, its tip angled.
const SWORD_FORWARD: Sword =
    Sword { rows: &["...G.........", "YHHGWWWWWWWWW", "YHHGLLLLLLLL.", "...G........."], hand: (1, 2) };

/// How long the bow is out on a right answer (s), and the time left on it
/// when the arrow leaves: a short draw, then the bow lingers after the shot.
pub const BOW_SHOW: f32 = 0.6;
pub const LOOSE_AT: f32 = 0.4;
/// The bow hand, in px above his feet: in front, or raised overhead (#385).
pub const BOW_HAND: f32 = 7.0;
const BOW_HAND_UP: f32 = 12.0;
/// The bow's size (px): half its stave, how far the string is drawn back, and
/// the nocked arrow's length (#401).
const BOW_HALF: f32 = 6.0;
const BOW_PULL: f32 = 4.0;
const ARROW_LEN: f32 = 11.0;

/// Warmth he loses a second, `freeze` 0..1 = how frozen the screen is.
fn chill(freeze: f32) -> f32 {
    0.004 + freeze * 0.03
}

impl Warrior {
    pub fn new(x: f32) -> Self {
        Warrior {
            x,
            dir: -1.0,
            act: Act::Wander,
            t: 0.0,
            anger: 0.0,
            warmth: 1.0,
            walk_t: 0.0,
            target: x,
            bubble: None,
            foe: None,
            swing_cd: 0.0,
            swing_t: 0.0,
            finish_t: 0.0,
            bow_t: 0.0,
            aim_up: false,
            sliding: false,
            run_speed: 0.0,
            draw_t: 0.0,
            sheathe_t: 0.0,
            thrust_t: 0.0,
            shell: 0.0,
            running: false,
        }
    }

    fn set(&mut self, act: Act) {
        let armed = |act: Act| matches!(act, Act::Fight | Act::Anger);
        if armed(act) && !armed(self.act) {
            // The sword comes off his back before the first swing.
            self.draw_t = DRAW_S;
            self.sheathe_t = 0.0;
            self.swing_cd = self.swing_cd.max(DRAW_S);
        } else if armed(self.act) && !armed(act) {
            self.draw_t = 0.0;
            self.sheathe_t = DRAW_S;
        }
        self.act = act;
        self.t = 0.0;
    }

    /// Where his wandering heads next (a staged scene).
    pub fn walk_to(&mut self, x: f32) {
        self.target = x;
    }

    pub fn say(&mut self, text: impl Into<String>, seconds: f32) {
        if self.act != Act::Frozen {
            self.bubble = Some(Bubble { text: text.into(), left: seconds, ambient: false });
        }
    }

    /// A line of his own, not a reply (#260): `Scene::ambient_say` decides if it shows.
    pub fn say_ambient(&mut self, text: impl Into<String>, seconds: f32) {
        self.say(text, seconds);
        if let Some(b) = &mut self.bubble {
            b.ambient = true;
        }
    }

    /// The learner is back: a line of his own goes at once (#260).
    pub fn hush_ambient(&mut self) {
        if self.bubble.as_ref().is_some_and(|b| b.ambient) {
            self.bubble = None;
        }
    }

    /// Only ages the speech bubble (while held by the magic hand).
    pub fn tick_bubble(&mut self, dt: f32) {
        if let Some(b) = &mut self.bubble {
            b.left -= dt;
            if b.left <= 0.0 {
                self.bubble = None;
            }
        }
    }

    pub fn start_building(&mut self) {
        if matches!(self.act, Act::Wander) {
            self.set(Act::Build);
        }
    }

    /// Falls at the end of a ski run, when he was only wandering (#117).
    pub fn tumble(&mut self) {
        if self.act == Act::Wander {
            self.set(Act::Tumble);
        }
    }

    /// Cheers for a phrase you just learned (#119): a hop, no warmth for free.
    pub fn cheer(&mut self) {
        if self.act != Act::Frozen {
            self.set(Act::Cheer);
        }
    }

    /// Your correct answer reached him.
    pub fn warm_burst(&mut self) {
        self.warmth = 1.0;
        self.set(Act::Cheer);
    }

    /// A right answer lets him finish the mob at `foe_x` (#113): he faces it
    /// and a wide arc of the sword shows for `FINISH_SHOW`.
    pub fn finish(&mut self, foe_x: f32) {
        self.dir = if foe_x >= self.x + WIDTH as f32 / 2.0 { 1.0 } else { -1.0 };
        self.finish_t = FINISH_SHOW;
    }

    /// Strikes a pose of a duel (#495); the scene holds him in it (`hold`).
    pub fn pose(&mut self, act: Act) {
        self.running = false;
        if self.act != act {
            self.set(act);
        }
    }

    /// A cut of the sword at the frost mage, and a thrust (#495).
    pub fn swing(&mut self) {
        self.swing_t = SWING_SHOW;
    }

    pub fn thrust(&mut self) {
        self.thrust_t = SWING_SHOW;
    }

    /// Takes his place in a duel at `x`, on his feet.
    pub fn shift(&mut self, x: f32, dt: f32) {
        self.running = x != self.x;
        self.walk_t += dt;
        self.x = x;
    }

    /// One frame held by a duel, instead of `step`: he is as cold as ever,
    /// but never below `duel::WARMTH_FLOOR` for it, so it never freezes him.
    pub fn hold(&mut self, dt: f32, freeze: f32) {
        self.t += dt;
        for t in [
            &mut self.finish_t,
            &mut self.draw_t,
            &mut self.sheathe_t,
            &mut self.bow_t,
            &mut self.swing_t,
            &mut self.thrust_t,
        ] {
            *t = (*t - dt).max(0.0);
        }
        self.tick_bubble(dt);
        let floor = self.warmth.min(super::duel::WARMTH_FLOOR);
        self.warmth = (self.warmth - chill(freeze) * dt).max(floor);
    }

    /// The duel or the anger is over: weapons away, back to wandering.
    pub fn walk_on(&mut self) {
        (self.swing_t, self.thrust_t, self.finish_t, self.bow_t) = (0.0, 0.0, 0.0, 0.0);
        (self.shell, self.running) = (0.0, false);
        self.set(Act::Wander);
    }

    /// He shoots at the mob at `mob_x` (#118, #385): he faces it and draws
    /// the bow, standing still; `Event::Shoot` follows when the arrow leaves.
    pub fn shoot(&mut self, mob_x: f32) {
        self.dir = if mob_x >= self.x + WIDTH as f32 / 2.0 { 1.0 } else { -1.0 };
        self.bow_t = BOW_SHOW;
        self.aim_up = false;
    }

    /// As `shoot`, at something flying overhead around `x` (the ice owl, #385).
    pub fn shoot_up(&mut self, x: f32) {
        self.shoot(x);
        self.aim_up = true;
    }

    /// The bow is out.
    pub fn aiming(&self) -> bool {
        self.bow_t > 0.0
    }

    /// The finishing strike's arc is on screen.
    pub fn finishing(&self) -> bool {
        self.finish_t > 0.0
    }

    /// `freeze` 0..1 = how frozen the screen is; `near_fire` = sitting range.
    pub fn step(&mut self, dt: f32, freeze: f32, near_fire: bool, min_x: f32, max_x: f32, roll: f32) -> Option<Event> {
        self.t += dt;
        self.finish_t = (self.finish_t - dt).max(0.0);
        self.draw_t = (self.draw_t - dt).max(0.0);
        self.sheathe_t = (self.sheathe_t - dt).max(0.0);
        let drawn = self.bow_t;
        self.bow_t = (self.bow_t - dt).max(0.0);
        if drawn > LOOSE_AT && self.bow_t <= LOOSE_AT {
            self.tick_bubble(dt);
            let x = self.x + WIDTH as f32 / 2.0 + self.dir * (WIDTH as f32 / 2.0 + 2.0);
            return Some(Event::Shoot { x, y: if self.aim_up { BOW_HAND_UP } else { BOW_HAND } });
        }
        if let Some(b) = &mut self.bubble {
            b.left -= dt;
            if b.left <= 0.0 {
                self.bubble = None;
            }
        }

        if self.act != Act::Frozen {
            let heat = if near_fire { 0.08 } else { 0.0 };
            self.warmth = (self.warmth - chill(freeze) * dt + heat * dt).clamp(0.0, 1.0);
            if self.warmth <= 0.0 {
                self.bubble = None;
                self.set(Act::Frozen);
                return None;
            }
        }

        self.swing_cd -= dt;
        self.swing_t = (self.swing_t - dt).max(0.0);
        if self.foe.is_some() && matches!(self.act, Act::Wander | Act::Warm) {
            self.set(Act::Fight);
        }
        match self.act {
            Act::Fight if self.bow_t > 0.0 && self.foe.is_some() => None, // stands still to shoot
            Act::Fight => {
                let Some(foe) = self.foe else {
                    self.set(Act::Wander);
                    return None;
                };
                let center = self.x + WIDTH as f32 / 2.0;
                let dx = foe - center;
                // He turns only for a foe clearly behind him: one on his
                // center never spins him (#453).
                if dx * self.dir < 0.0 && dx.abs() > TURN_SLACK {
                    self.dir = -self.dir;
                }
                if dx.abs() > 9.0 {
                    self.x = (self.x + self.dir * 12.0 * dt).clamp(min_x, max_x);
                    self.walk_t += dt;
                    None
                } else if self.swing_cd <= 0.0 {
                    self.swing_cd = 0.6;
                    self.swing_t = SWING_SHOW;
                    Some(Event::Strike { x: center + self.dir * 8.0 })
                } else {
                    None
                }
            }
            Act::Wander if self.bow_t > 0.0 => None, // stands still to shoot
            Act::Wander => {
                // He skis past a campfire: only a run that is over stops at one (#477).
                if near_fire && self.warmth < 0.95 && !self.sliding {
                    self.set(Act::Warm);
                    return None;
                }
                // A target past the edge (the window shrank) is reached at the edge (#453).
                self.target = self.target.clamp(min_x, max_x);
                if (self.target - self.x).abs() < 1.0 {
                    self.target = min_x + roll * (max_x - min_x);
                }
                let step = 7.0 * dt * (0.4 + self.warmth * 0.6);
                self.dir = if self.target > self.x { 1.0 } else { -1.0 };
                self.x = (self.x + self.dir * step).clamp(min_x, max_x);
                self.walk_t += dt;
                None
            }
            Act::Build if self.t > BUILD_TIME => {
                self.set(Act::Warm);
                Some(Event::FireLit { x: self.x + WIDTH as f32 / 2.0 + self.dir * 12.0 })
            }
            Act::Warm if !near_fire || self.warmth >= 1.0 => {
                self.set(Act::Wander);
                None
            }
            Act::Tumble => {
                let roll = (1.0 - self.t / TUMBLE_ROLL).max(0.0);
                self.x = (self.x + self.dir * TUMBLE_SPEED * roll * dt).clamp(min_x, max_x);
                if self.t > TUMBLE_S {
                    self.set(Act::Wander);
                }
                None
            }
            Act::Cheer if self.t > 1.6 => {
                self.set(Act::Wander);
                None
            }
            _ => None,
        }
    }

    /// Draws as if standing at `x` (dangling from the magic hand).
    pub fn draw_at(&self, c: &mut Canvas, x: f32, feet_y: f32, time: f32) {
        let mut shown = self.clone();
        shown.x = x;
        shown.draw(c, feet_y, time);
    }

    pub fn draw(&self, c: &mut Canvas, feet_y: f32, time: f32) {
        let flip = self.dir < 0.0;
        let frozen = self.act == Act::Frozen;
        let pal = if frozen { ICE } else { PAL };
        let cold = self.warmth < 0.3 || self.shell > 0.0;
        let shiver = if !frozen && cold && ((time * 30.0) as i32 % 2 == 0) { 1 } else { 0 };
        let hop = self.hop(time);
        let x = self.x.round() as i32 + shiver;
        let legs = self.legs();
        let body_top = self.body_top(feet_y, time);
        if self.sliding {
            self.draw_far_ski(c, x, feet_y.round() as i32 - 2, flip);
        }
        if let Some(turns) = self.tumble_turns() {
            draw_turned(c, pal, x, feet_y.round() as i32, turns, flip);
            if matches!(self.act, Act::Knockback | Act::Knockdown) {
                return; // head over heels: no weapon in his hand, no meter over it
            }
        } else {
            self.draw_back(c, pal, x, body_top, flip);
            c.sprite(UPPER, pal, x, body_top, flip);
            c.sprite(legs, pal, x, body_top + UPPER.len() as i32, flip);
        }
        if self.sliding {
            self.draw_skis(c, x, feet_y.round() as i32, flip);
        }

        // The sword is put away while the bow is out (#401); it comes off his
        // back over his shoulder and goes back the same way (#425).
        if self.sword_in_hand() {
            if self.draw_t > 0.0 || self.sheathe_t > 0.0 {
                let shoulder = if flip { x + WIDTH - 1 - BACK_LEFT } else { x + BACK_LEFT };
                c.sprite(SWORD_UP.rows, SWORD_PAL, shoulder - 1, body_top - 6, flip);
            } else {
                // In anger he shakes it over his head.
                let shake = if self.act == Act::Anger && (self.t * 8.0) as i32 % 2 == 0 { -3 } else { 0 };
                self.draw_sword(c, if flip { x + 1 } else { x + WIDTH - 2 }, body_top + 9 + shake, flip);
            }
        }
        if self.finish_t > 0.0 {
            // Finishing strike (#113): a wide arc from overhead down to the
            // front, a solid edge with a dithered trail that thins as it fades.
            let dir = if flip { -1.0 } else { 1.0 };
            let (cx, cy) = (x as f32 + WIDTH as f32 / 2.0, body_top as f32 + 8.0);
            let fade = self.finish_t / FINISH_SHOW;
            for i in 0..=48 {
                let a = -1.9 + 2.5 * i as f32 / 48.0;
                for r in [11.0, 12.0, 13.0, 14.0, 15.0, 16.0, 17.0] {
                    let (px, py) = ((cx + dir * a.cos() * r).round() as i32, (cy + a.sin() * r).round() as i32);
                    let inside = (r - 10.0) / 6.0;
                    if r >= 16.0 || crate::render::canvas::bayer(px, py) < fade * inside {
                        c.set(px, py, fire_at(inside));
                    }
                }
            }
        }
        if self.bow_t > 0.0 {
            self.draw_bow(c, x, feet_y.round() as i32 + hop, flip);
        }
        if self.act == Act::Build && (time * 8.0) as i32 % 2 == 0 {
            let sx = if flip { x - 3 } else { x + WIDTH + 2 };
            c.set(sx, feet_y as i32 - 3, hex(0xffd64a));
            c.set(sx + 1, feet_y as i32 - 5, hex(0xfff4b0));
        }
        if self.act == Act::Anger {
            // On the side he faces, where his anger is aimed (#610).
            super::duel::draw_anger(c, if flip { x - 3 } else { x + WIDTH + 2 }, body_top - 1, self.t, self.anger);
        }
        if frozen || self.shell > 0.0 {
            // Ice block around the statue; the shell of a duel closes from the snow up.
            let tall = feet_y as i32 - body_top + 3;
            let bh = if frozen { tall } else { (tall as f32 * self.shell) as i32 };
            let (bx, by, bw) = (x - 3, feet_y as i32 - bh, WIDTH + 6);
            for yy in by..by + bh {
                for xx in bx..bx + bw {
                    let border = xx == bx || xx == bx + bw - 1 || yy == by;
                    if border {
                        c.set(xx, yy, hex(0xe8fbff));
                    } else if crate::render::canvas::bayer(xx, yy) < 0.2 {
                        c.set(xx, yy, hex(0xbfeeff));
                    }
                }
            }
            for k in 0..5 {
                if by + 7 - k < by + bh {
                    c.set(bx + 2 + k, by + 7 - k, hex(0xffffff));
                }
            }
        }
        // Warmth meter above his head.
        if !frozen {
            let w = 12;
            let fill = (self.warmth * w as f32).round() as i32;
            let col = if self.warmth > 0.5 {
                hex(0xffb03a)
            } else if self.warmth > 0.25 {
                hex(0xff7a2a)
            } else {
                hex(0x8ad8f5)
            };
            c.rect(x - 1, body_top - 5, w + 2, 3, hex(0x1b1942));
            c.rect(x, body_top - 4, fill, 1, col);
        }
    }

    /// The sword is out of its place on his back: in his hand, or on its way
    /// there or back.
    fn sword_in_hand(&self) -> bool {
        (matches!(self.act, Act::Fight | Act::Anger) && self.bow_t <= 0.0) || self.sheathe_t > 0.0
    }

    /// What he carries on his back, behind him: whatever is in his hand is
    /// not there (#425).
    fn draw_back(&self, c: &mut Canvas, pal: &[(char, Rgba)], x: i32, body_top: i32, flip: bool) {
        let mut gone = String::new();
        if self.bow_t > 0.0 {
            gone.push_str(BOW_ON_BACK);
        }
        if self.sword_in_hand() {
            gone.push_str(SWORD_ON_BACK);
        }
        let rows: Vec<String> =
            BACK.iter().map(|r| r.chars().map(|ch| if gone.contains(ch) { '.' } else { ch }).collect()).collect();
        let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
        c.sprite(&rows, pal, x - BACK_LEFT, body_top, flip);
    }

    /// His speech bubble, over his head when he stands at `x` with his feet
    /// at `feet_y`. Drawn by the scene after everything else (#156), so no
    /// flame, spark or flash covers what he says. Its bottom goes no lower
    /// than `ceiling` (the anger meter's top, #615).
    pub fn draw_speech(&self, c: &mut Canvas, x: f32, feet_y: f32, time: f32, ceiling: i32) {
        if let Some(b) = &self.bubble {
            draw_bubble(c, x.round() as i32 + WIDTH / 2, (self.body_top(feet_y, time) - 8).min(ceiling), &b.text);
        }
    }

    /// Up a little while he cheers (px, negative is up).
    fn hop(&self, time: f32) -> i32 {
        if self.act == Act::Cheer { -(((time * 10.0).sin().abs()) * 3.0).round() as i32 } else { 0 }
    }

    fn legs(&self) -> &'static [&'static str] {
        if matches!(self.act, Act::Build | Act::Warm) {
            LEGS_SIT
        } else if self.sliding {
            LEGS_SKI
        } else if (self.act == Act::Wander || self.running) && (self.walk_t * 5.0) as i32 % 2 == 1 {
            LEGS_STEP
        } else {
            LEGS_STAND
        }
    }

    /// Top row of his body with his feet at `feet_y`.
    fn body_top(&self, feet_y: f32, time: f32) -> i32 {
        feet_y.round() as i32 - UPPER.len() as i32 - self.legs().len() as i32 + self.hop(time)
    }
}

impl Warrior {
    /// Column of the sprite `f` px forward of its back edge, mirrored when he
    /// faces left.
    fn fwd(x: i32, f: i32, flip: bool) -> i32 {
        if flip { x + WIDTH - 1 - f } else { x + f }
    }

    /// The far ski (#659): one row above the near one, one column back, in
    /// the shade, tip turned up. Drawn behind him; only what sticks out shows.
    fn draw_far_ski(&self, c: &mut Canvas, x: i32, y: i32, flip: bool) {
        let ski = hex(SKI_FAR);
        for f in -1..WIDTH - 1 + SKI_TIP {
            c.set(Self::fwd(x, f, flip), y, ski);
        }
        c.set(Self::fwd(x, WIDTH - 1 + SKI_TIP, flip), y - 1, ski);
    }

    /// The near ski's tip and the pole, over him (#659).
    fn draw_skis(&self, c: &mut Canvas, x: i32, feet_y: i32, flip: bool) {
        let ski = hex(0xc8561e);
        let y = feet_y - 1;
        for f in WIDTH..WIDTH + SKI_TIP {
            c.set(Self::fwd(x, f, flip), y, ski);
        }
        c.set(Self::fwd(x, WIDTH + SKI_TIP, flip), y - 1, ski);
        // The pole runs from the front hand toward the back: its tip near the
        // snow while the run is slow, level once it is fast.
        let (hand_f, hand_y) = (WIDTH - 2, feet_y - 7);
        let (tip_f, tip_y) = if self.run_speed < super::slide::V_MAX / 2.0 { (-4, feet_y - 2) } else { (-6, hand_y) };
        let pole = hex(POLE);
        for f in tip_f..=hand_f {
            let t = (hand_f - f) as f32 / (hand_f - tip_f) as f32;
            c.set(Self::fwd(x, f, flip), hand_y + ((tip_y - hand_y) as f32 * t).round() as i32, pole);
        }
    }

    /// The sword in the hand at (`hand_x`, `hand_y`): raised between swings;
    /// on a swing it sweeps down to the front behind a fading trail (#386).
    fn draw_sword(&self, c: &mut Canvas, hand_x: i32, hand_y: i32, flip: bool) {
        let (pose, reach) = if self.thrust_t > 0.0 {
            (&SWORD_FORWARD, None)
        } else if self.swing_t <= 0.0 {
            (&SWORD_UP, None)
        } else if self.swing_t > SWING_SHOW - SLASH_FOR {
            (&SWORD_SLASH, Some(TRAIL_SLASH))
        } else {
            (&SWORD_FORWARD, Some(TRAIL_FORWARD))
        };
        if let Some(to) = reach {
            self.draw_trail(c, hand_x, hand_y, flip, to);
        }
        if self.thrust_t > SWING_SHOW / 2.0 {
            // The blade went straight ahead: streaks along it, over and under.
            let dir = if flip { -1 } else { 1 };
            for (dy, from, to) in [(-3, 3, 10), (3, 3, 10), (-4, 1, 6), (4, 1, 6)] {
                for u in from..to {
                    c.set(hand_x + dir * u, hand_y + dy, fire_at((u - from) as f32 / (to - from - 1) as f32));
                }
            }
        }
        let width = pose.rows.iter().map(|r| r.len()).max().unwrap_or(0) as i32;
        let left = if flip { hand_x - (width - 1 - pose.hand.0) } else { hand_x - pose.hand.0 };
        c.sprite(pose.rows, SWORD_PAL, left, hand_y - pose.hand.1, flip);
    }

    /// The cut's trail: a crescent around the hand from overhead to the blade,
    /// a solid edge with a dithered inside that thins as the swing ends.
    fn draw_trail(&self, c: &mut Canvas, hand_x: i32, hand_y: i32, flip: bool, to: f32) {
        let dir = if flip { -1.0 } else { 1.0 };
        let fade = self.swing_t / SWING_SHOW;
        let (cx, cy) = (hand_x as f32, hand_y as f32);
        for i in 0..=40 {
            let a = TRAIL_FROM + (to - TRAIL_FROM) * i as f32 / 40.0;
            let mut r = TRAIL_IN;
            while r <= TRAIL_OUT {
                let (px, py) = ((cx + dir * a.cos() * r).round() as i32, (cy + a.sin() * r).round() as i32);
                let inside = (r - TRAIL_IN) / (TRAIL_OUT - TRAIL_IN);
                if r >= TRAIL_OUT || crate::render::canvas::bayer(px, py) < fade * inside {
                    c.set(px, py, fire_at(inside));
                }
                r += 1.0;
            }
        }
    }

    /// The bow held out in front (#401): a tall stave bent toward the foe, its
    /// string drawn back and the arrow nocked, pointing at what he shoots;
    /// tilted up and forward at the owl. The string snaps straight on the loose.
    fn draw_bow(&self, c: &mut Canvas, x: i32, feet_y: i32, flip: bool) {
        let dir = if flip { -1.0 } else { 1.0 };
        let hand = (if flip { x - 2 } else { x + WIDTH + 1 }) as f32;
        let held = if self.aim_up { BOW_HAND_UP } else { BOW_HAND };
        let y = feet_y as f32 - held;
        // Along the aim (u) and across it (v, down when level).
        let (ax, ay, px, py) = if self.aim_up {
            let k = std::f32::consts::FRAC_1_SQRT_2;
            (dir * k, -k, k, dir * k)
        } else {
            (dir, 0.0, 0.0, 1.0)
        };
        let mut put = |u: f32, v: f32, color: Rgba| {
            c.set((hand + ax * u + px * v).round() as i32, (y + ay * u + py * v).round() as i32, color);
        };
        let (wood, grip, string) = (hex(0xe0a050), hex(0x6b3f1d), hex(0xdfe6f0));
        // Just off his back: the arrow is still on its way from the quiver,
        // held up behind the bow (#425).
        let taking = self.bow_t > BOW_SHOW - ARROW_TAKE_S;
        let drawn = self.bow_t > LOOSE_AT && !taking;
        let pull = if drawn { BOW_PULL } else { 0.0 };
        let mut v = -BOW_HALF;
        while v <= BOW_HALF {
            put(-0.5 - pull * (1.0 - v.abs() / BOW_HALF), v, string);
            v += 0.5;
        }
        // The stave over the string, its belly toward the foe.
        let mut v = -BOW_HALF;
        while v <= BOW_HALF {
            let bend = 3.0 * (1.0 - (v / BOW_HALF).powi(2)) - 0.5;
            put(bend, v, if v.abs() <= 1.0 { grip } else { wood });
            v += 0.5;
        }
        if taking {
            let mut v = -1.0;
            while v >= -ARROW_LEN + 3.0 {
                put(-2.5, v, if v <= -ARROW_LEN + 4.0 { FIRE[0] } else { string });
                v -= 0.5;
            }
        }
        if drawn {
            let (tail, len) = (-0.5 - pull, ARROW_LEN);
            let mut u = 0.0;
            while u <= len {
                let color = if u >= len - 1.0 {
                    FIRE[0]
                } else if u >= len - 2.0 {
                    FIRE[1]
                } else if u < 2.0 {
                    FIRE[3]
                } else {
                    string
                };
                put(tail + u, 0.0, color);
                u += 0.5;
            }
        }
    }

    /// While tumbling, how many quarter turns the whole body is drawn at:
    /// rolling over and over, then flat on his back; None once he is up.
    fn tumble_turns(&self) -> Option<u8> {
        match self.act {
            Act::Tumble if self.t < TUMBLE_ROLL => Some(1 + (self.t / TUMBLE_ROLL * 6.0) as u8 % 4),
            Act::Tumble if self.t < TUMBLE_LIE => Some(1),
            // Backward: `draw_turned` turns him forward.
            Act::Knockback => super::duel::turns(self.t).map(|n| (4 - n) % 4),
            Act::Knockdown => super::duel::KNOCKDOWN.turns(self.t).map(|n| (4 - n) % 4),
            _ => None,
        }
    }
}

/// The standing warrior turned `turns` quarter turns forward, resting on the
/// ground at `feet_y`, centered where he stands at `x`.
fn draw_turned(c: &mut Canvas, pal: &[(char, Rgba)], x: i32, feet_y: i32, turns: u8, flip: bool) {
    let rows: Vec<&str> = UPPER.iter().chain(LEGS_STAND).copied().collect();
    let (h, w) = (rows.len() as i32, WIDTH);
    let (tw, th) = if turns % 2 == 1 { (h, w) } else { (w, h) };
    let (left, top) = (x + w / 2 - tw / 2, feet_y - th);
    for (r, line) in rows.iter().enumerate() {
        for (col, ch) in line.chars().enumerate() {
            let Some(&(_, color)) = pal.iter().find(|(k, _)| *k == ch) else { continue };
            let (r, col) = (r as i32, if flip { w - 1 - col as i32 } else { col as i32 });
            let (tx, ty) = match turns % 4 {
                0 => (col, r),
                1 => (h - 1 - r, col),
                2 => (w - 1 - col, h - 1 - r),
                _ => (r, w - 1 - col),
            };
            let tx = if flip { tw - 1 - tx } else { tx };
            c.set(left + tx, top + ty, color);
        }
    }
}

/// How wide a bubble's text may run on a canvas `canvas_w` px wide.
fn bubble_width(canvas_w: i32) -> i32 {
    120.min(canvas_w - 12)
}

/// How many lines `text` takes in a bubble on a canvas `canvas_w` px wide (#260).
pub fn bubble_lines(text: &str, canvas_w: i32) -> usize {
    font::wrap(text, bubble_width(canvas_w)).len()
}

/// Speech bubble with a tail pointing down at (anchor_x, bottom_y).
pub fn draw_bubble(c: &mut Canvas, anchor_x: i32, bottom_y: i32, text: &str) {
    let lines = font::wrap(text, bubble_width(c.w));
    let tw = lines.iter().map(|l| font::text_width(l)).max().unwrap_or(0);
    let (pw, ph) = (tw + 8, lines.len() as i32 * (font::LINE_H - 2) + 6);
    let px = (anchor_x - pw / 2).clamp(2, (c.w - pw - 2).max(2));
    let py = (bottom_y - ph - 3).max(2);
    let (ink, paper) = (hex(0x1b1942), hex(0xf4f7ff));
    c.rect(px + 1, py, pw - 2, ph, paper);
    c.rect(px, py + 1, pw, ph - 2, paper);
    c.rect(px + 1, py - 1, pw - 2, 1, ink);
    c.rect(px + 1, py + ph, pw - 2, 1, ink);
    c.rect(px - 1, py + 1, 1, ph - 2, ink);
    c.rect(px + pw, py + 1, 1, ph - 2, ink);
    c.set(px, py, ink);
    c.set(px + pw - 1, py, ink);
    c.set(px, py + ph - 1, ink);
    c.set(px + pw - 1, py + ph - 1, ink);
    let tail_x = anchor_x.clamp(px + 3, px + pw - 4);
    c.rect(tail_x, py + ph, 3, 1, paper);
    c.rect(tail_x + 1, py + ph + 1, 1, 1, paper);
    c.set(tail_x - 1, py + ph, ink);
    c.set(tail_x + 3, py + ph, ink);
    c.set(tail_x, py + ph + 1, ink);
    c.set(tail_x + 2, py + ph + 1, ink);
    c.set(tail_x + 1, py + ph + 2, ink);
    for (i, l) in lines.iter().enumerate() {
        font::draw(c, px + 4, py + 1 + i as i32 * (font::LINE_H - 2) - 1, l, ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::slide;

    fn run(w: &mut Warrior, seconds: f32, freeze: f32, near_fire: bool) -> Vec<Event> {
        let mut out = Vec::new();
        let dt = 1.0 / 30.0;
        for i in 0..(seconds / dt) as i32 {
            if let Some(e) = w.step(dt, freeze, near_fire, 0.0, 300.0, (i % 7) as f32 / 7.0) {
                out.push(e);
            }
        }
        out
    }

    #[test]
    fn the_mark_of_anger_is_on_the_side_he_faces() {
        // The two drawings differ only in the mark (same stop, same time), so the
        // pixels that differ are the mark's.
        let marks = |dir: f32| {
            let shot = |anger: f32| {
                let mut w = Warrior::new(40.0);
                (w.dir, w.act, w.anger) = (dir, Act::Anger, anger);
                let mut c = Canvas::new(80, 60);
                w.draw(&mut c, 50.0, 0.0);
                c
            };
            let (low, high) = (shot(0.0), shot(1.0));
            let xs: Vec<i32> = (0..80)
                .flat_map(|x| (0..60).map(move |y| (x, y)))
                .filter(|&(x, y)| low.get(x, y) != high.get(x, y))
                .map(|(x, _)| x)
                .collect();
            assert!(!xs.is_empty(), "no mark drawn facing {dir}");
            xs.iter().sum::<i32>() as f32 / xs.len() as f32
        };
        let middle = 40.0 + WIDTH as f32 / 2.0;
        assert!(marks(-1.0) < middle, "facing left, the mark is behind his head");
        assert!(marks(1.0) > middle, "facing right, the mark is behind his head");
    }

    #[test]
    fn a_frozen_screen_freezes_him_but_a_clear_one_does_not() {
        let mut cold = Warrior::new(100.0);
        run(&mut cold, 60.0, 1.0, false);
        assert_eq!(cold.act, Act::Frozen);

        let mut fine = Warrior::new(100.0);
        run(&mut fine, 60.0, 0.0, false);
        assert_ne!(fine.act, Act::Frozen);
    }

    #[test]
    fn the_fire_keeps_him_alive() {
        let mut w = Warrior::new(100.0);
        run(&mut w, 120.0, 1.0, true);
        assert_ne!(w.act, Act::Frozen);
    }

    #[test]
    fn building_lights_a_fire_next_to_him() {
        let mut w = Warrior::new(100.0);
        w.start_building();
        let events = run(&mut w, 3.0, 0.0, false);
        let lit: Vec<f32> = events
            .iter()
            .filter_map(|e| match e {
                Event::FireLit { x } => Some(*x),
                Event::Strike { .. } | Event::Shoot { .. } => None,
            })
            .collect();
        assert_eq!(lit.len(), 1);
        assert!((lit[0] - 106.0).abs() <= 13.0);
    }

    #[test]
    fn only_a_correct_answer_unfreezes_him() {
        let mut w = Warrior::new(100.0);
        run(&mut w, 60.0, 1.0, false);
        assert_eq!(w.act, Act::Frozen);
        run(&mut w, 30.0, 0.0, true); // even a fire can't thaw a statue
        assert_eq!(w.act, Act::Frozen);
        w.warm_burst();
        assert_eq!(w.act, Act::Cheer);
        assert_eq!(w.warmth, 1.0);
    }

    /// Rows of a bubble's paper, tail included, drawn for `text` on a `w`-wide canvas.
    fn paper_rows(text: &str, w: i32) -> i32 {
        let mut c = Canvas::new(w, 135);
        draw_bubble(&mut c, w / 2, 120, text);
        (0..c.h).filter(|&y| (0..c.w).any(|x| c.get(x, y) == Some(hex(0xf4f7ff)))).count() as i32
    }

    #[test]
    fn the_rule_counts_the_lines_the_bubble_draws() {
        let tip = "Pronúncia: não coloque 'i' no fim: 'Facebook' não é 'feicebuki'.";
        for (text, w) in [("BRRR!", 240), ("Ai! Que frio!", 240), (tip, 240), (tip, 480), (tip, 100)] {
            // Paper: the lines, 6 px of padding and the 2-row tail (see `draw_bubble`).
            let drawn = (paper_rows(text, w) - 8) / (font::LINE_H - 2);
            assert_eq!(bubble_lines(text, w) as i32, drawn, "{text:?} at {w} px");
        }
        assert_eq!(bubble_lines("BRRR!", 240), 1);
        assert!(bubble_lines(tip, 240) >= 2, "a tip wraps");
    }

    #[test]
    fn draws_his_sword_goes_to_the_foe_and_strikes_repeatedly() {
        let mut w = Warrior::new(100.0);
        w.foe = Some(160.0);
        let strikes = run(&mut w, 8.0, 0.0, false).iter().filter(|e| matches!(e, Event::Strike { .. })).count();
        assert!(w.x > 130.0, "walked to the mob");
        assert!(strikes >= 5, "strikes {strikes}");
        w.foe = None;
        run(&mut w, 0.2, 0.0, false);
        assert_eq!(w.act, Act::Wander, "sheathes the sword when the fight is over");
    }

    #[test]
    fn the_finishing_arc_faces_the_foe_is_one_bit_and_fades_out() {
        let mut w = Warrior::new(100.0);
        w.dir = -1.0;
        w.finish(130.0);
        assert_eq!(w.dir, 1.0, "turns to the mob");
        let draw = |w: &Warrior| {
            let mut c = Canvas::new(160, 60);
            w.draw(&mut c, 50.0, 0.0);
            c.bytes().to_vec()
        };
        let with_arc = draw(&w);
        assert!(with_arc.chunks(4).all(|p| p[3] == 0 || p[3] == 255), "1-bit alpha");
        fn ahead(px: &[u8]) -> usize {
            (0..60 * 160).filter(|i| (117..126).contains(&(i % 160)) && px[i * 4 + 3] == 255).count()
        }
        assert!(ahead(&with_arc) >= 10, "the arc is drawn in front of him");
        run(&mut w, FINISH_SHOW + 0.05, 0.0, false);
        assert!(!w.finishing());
        assert_eq!(ahead(&draw(&w)), 0, "gone once it fades");
    }

    /// Pixels the sword adds to a warrior standing at x = 20 facing `dir`, swinging with `swing_t` left.
    fn sword_pixels(dir: f32, swing_t: f32) -> Vec<(i32, i32)> {
        let draw = |act: Act| {
            let mut w = Warrior::new(20.0);
            w.dir = dir;
            w.act = act;
            w.swing_t = swing_t;
            let mut c = Canvas::new(60, 50);
            w.draw(&mut c, 40.0, 0.0);
            assert!(c.bytes().chunks(4).all(|p| p[3] == 0 || p[3] == 255), "1-bit alpha");
            c
        };
        // What the sword in hand adds; its place on his back emptying is not it.
        let (armed, bare) = (draw(Act::Fight), draw(Act::Wander));
        let lit = |x: i32, y: i32| armed.opaque_in(x, y, 1, 1) == 1;
        cells().filter(|&(x, y)| lit(x, y) && armed.get(x, y) != bare.get(x, y)).collect()
    }

    /// Every (x, y) of the 60 x 50 canvas the sword tests draw on.
    fn cells() -> impl Iterator<Item = (i32, i32)> {
        (0..50).flat_map(|y| (0..60).map(move |x| (x, y)))
    }

    #[test]
    fn the_raised_sword_is_a_sword_taller_than_his_head() {
        // Was a 6 px rod with two dots of guard (9 px); now blade, guard, grip and pommel (#386).
        let sword = sword_pixels(1.0, 0.0);
        assert!(sword.len() >= 20, "a sword, not a rod: {} px", sword.len());
        let top = sword.iter().map(|p| p.1).min().unwrap();
        let bottom = sword.iter().map(|p| p.1).max().unwrap();
        assert!(bottom - top >= 11, "tall: {} rows", bottom - top + 1);
        let widest = (top..=bottom).map(|y| sword.iter().filter(|p| p.1 == y).count()).max().unwrap();
        assert!(widest >= 4, "a crossguard wider than the blade");
        assert_eq!(sword.iter().filter(|p| p.1 == top).count(), 1, "a pointed tip");
    }

    #[test]
    fn a_swing_sweeps_down_to_the_foe_behind_a_trail_that_fades() {
        let mut w = Warrior::new(20.0);
        w.foe = Some(31.0);
        let mut frames = Vec::new();
        for _ in 0..30 {
            let struck = matches!(w.step(1.0 / 30.0, 0.0, false, 0.0, 200.0, 0.5), Some(Event::Strike { .. }));
            if struck || !frames.is_empty() {
                frames.push(w.swing_t);
            }
        }
        let poses: Vec<Vec<(i32, i32)>> = frames.iter().map(|&t| sword_pixels(1.0, t)).collect();
        let mut distinct: Vec<&Vec<(i32, i32)>> = Vec::new();
        for p in &poses {
            if distinct.last() != Some(&p) {
                distinct.push(p);
            }
        }
        assert!(distinct.len() >= 3, "slash, cut and back up: {} poses", distinct.len());
        assert!(frames.iter().filter(|&&t| t > 0.0).count() >= 8, "seen for about 0.3 s");

        let trail = |dir: f32, t: f32| {
            let mut w = Warrior::new(20.0);
            w.dir = dir;
            w.act = Act::Fight;
            w.swing_t = t;
            let mut c = Canvas::new(60, 50);
            w.draw(&mut c, 40.0, 0.0);
            let ahead = |x: i32| if dir > 0.0 { x > 26 } else { x < 26 };
            let lit: Vec<(i32, i32)> =
                cells().filter(|&(x, y)| c.get(x, y).is_some_and(|p| FIRE.contains(&p))).collect();
            let front = lit.iter().filter(|p| ahead(p.0)).count();
            (front, lit.len() - front)
        };
        for dir in [1.0, -1.0] {
            let (ahead, behind) = trail(dir, SWING_SHOW - 0.1);
            assert!(ahead >= 20 && ahead > behind * 3, "the trail is on the foe's side ({dir}): {ahead} vs {behind}");
            assert!(trail(dir, 0.02).0 < ahead, "it thins as the swing ends");
            assert_eq!(trail(dir, 0.0), (0, 0), "gone between swings");
        }
        // The warmth meter (3 rows ending 3 above his head) stays clear of the trail.
        let mut w = Warrior::new(20.0);
        w.act = Act::Fight;
        w.swing_t = SWING_SHOW;
        let mut c = Canvas::new(60, 50);
        w.draw(&mut c, 40.0, 0.0);
        let meter_bottom = 40 - (UPPER.len() + LEGS_STAND.len()) as i32 - 3;
        assert!(
            !cells().any(|(x, y)| y <= meter_bottom && c.get(x, y).is_some_and(|p| FIRE.contains(&p))),
            "nothing over the meter"
        );
    }

    #[test]
    fn frozen_warriors_do_not_talk() {
        let mut w = Warrior::new(100.0);
        run(&mut w, 60.0, 1.0, false);
        w.say("oi", 3.0);
        assert!(w.bubble.is_none());
    }

    #[test]
    fn sliding_is_its_own_pose_without_a_walk_cycle() {
        let draw = |w: &Warrior| {
            let mut c = Canvas::new(40, 40);
            w.draw(&mut c, 30.0, 0.0);
            c.bytes().to_vec()
        };
        let mut w = Warrior::new(10.0);
        let walking: Vec<Vec<u8>> = [0.1, 0.3]
            .iter()
            .map(|t| {
                w.walk_t = *t;
                draw(&w)
            })
            .collect();
        assert_ne!(walking[0], walking[1], "walking moves the legs");
        w.sliding = true;
        let sliding: Vec<Vec<u8>> = [0.1, 0.3]
            .iter()
            .map(|t| {
                w.walk_t = *t;
                draw(&w)
            })
            .collect();
        assert_eq!(sliding[0], sliding[1], "no steps while sliding");
        assert!(!walking.contains(&sliding[0]), "a pose of its own");
    }

    #[test]
    fn a_tumble_rolls_lies_down_and_gets_up_in_one_bit() {
        let mut w = Warrior::new(50.0);
        w.tumble();
        assert_eq!(w.act, Act::Tumble);
        let mut poses = Vec::new();
        for _ in 0..(TUMBLE_S * 30.0) as i32 + 2 {
            let mut c = Canvas::new(80, 40);
            w.draw(&mut c, 34.0, 0.0);
            assert!(c.bytes().chunks(4).all(|p| p[3] == 0 || p[3] == 255), "1-bit alpha");
            let px = c.bytes().to_vec();
            if !poses.contains(&px) {
                poses.push(px);
            }
            w.step(1.0 / 30.0, 0.0, false, 0.0, 200.0, 0.5);
        }
        assert!(poses.len() >= 4, "rolls through several poses: {}", poses.len());
        assert_eq!(w.act, Act::Wander, "back on his feet");
        w.set(Act::Fight);
        w.tumble();
        assert_eq!(w.act, Act::Fight, "only a wandering warrior falls");
    }

    #[test]
    fn on_skis_the_tip_runs_past_his_boots() {
        let mut w = Warrior::new(20.0);
        w.dir = 1.0;
        w.sliding = true;
        let mut c = Canvas::new(60, 40);
        w.draw(&mut c, 30.0, 0.0);
        assert!(c.bytes().chunks(4).all(|p| p[3] == 0 || p[3] == 255), "1-bit alpha");
        assert!(c.opaque_in(20 + WIDTH, 28, SKI_TIP + 1, 2) >= 2, "the ski sticks out in front");
    }

    /// A sliding warrior at x = 20, feet at 30, on a 60 x 40 canvas.
    fn skiing(speed: f32, dir: f32) -> Canvas {
        let mut w = Warrior::new(20.0);
        w.dir = dir;
        w.sliding = true;
        w.run_speed = speed;
        let mut c = Canvas::new(60, 40);
        w.draw(&mut c, 30.0, 0.0);
        c
    }

    fn at(c: &Canvas, x: i32, y: i32) -> [u8; 4] {
        let i = (y as usize * 60 + x as usize) * 4;
        c.bytes()[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn two_skis_show_two_rows_each_with_its_tip_turned_up() {
        let c = skiing(10.0, 1.0);
        let (near, far) = ([0xc8, 0x56, 0x1e, 255], [0x8a, 0x3a, 0x12, 255]);
        // Near ski: row 29 past his boots, tip up one row; far ski a row higher, a column back.
        assert_eq!(at(&c, 20 + WIDTH, 29), near);
        assert_eq!(at(&c, 20 + WIDTH + SKI_TIP, 28), near, "near tip up");
        assert_eq!(at(&c, 20 + WIDTH, 28), far, "far ski one row higher");
        assert_eq!(at(&c, 20 + WIDTH + SKI_TIP - 1, 27), far, "far tip up");
        assert_eq!(at(&c, 19, 28), far, "far ski one column further back");
    }

    #[test]
    fn a_slow_pole_drags_near_the_snow_and_a_fast_one_is_held_back_level() {
        let pole = [0xcf, 0xd6, 0xe0, 255];
        let lowest = |c: &Canvas| (0..40).filter(|&y| (0..60).any(|x| at(c, x, y) == pole)).max();
        let highest = |c: &Canvas| (0..40).filter(|&y| (0..60).any(|x| at(c, x, y) == pole)).min();
        let slow = skiing(slide::V_MAX / 2.0 - 1.0, 1.0);
        assert!(lowest(&slow).unwrap() >= 30 - 2 - 1, "tip within 2 rows of the snow (row 30)");
        let fast = skiing(slide::V_MAX / 2.0, 1.0);
        assert_eq!(lowest(&fast), highest(&fast), "level: one row");
        assert_eq!(at(&slow, 20 + WIDTH - 2, 23), pole, "from his hand");
        assert_eq!(at(&fast, 20 + WIDTH - 2, 23), pole, "from his hand");
        assert!((0..20).any(|x| at(&slow, x, 28) == pole), "slow: it trails behind him");
    }

    #[test]
    fn facing_left_the_skis_and_the_pole_mirror_facing_right() {
        for speed in [10.0, slide::V_MAX] {
            let (r, l) = (skiing(speed, 1.0), skiing(speed, -1.0));
            let pole = [0xcf, 0xd6, 0xe0, 255];
            for y in 0..40 {
                for x in 10..40 {
                    let m = at(&r, x, y);
                    // the sprite is 12 wide: x -> 2 * 20 + WIDTH - 1 - x
                    let mirrored = at(&l, 2 * 20 + WIDTH - 1 - x, y);
                    if [m, mirrored].contains(&pole)
                        || m[3] == 255 && (m[..3] == [0xc8, 0x56, 0x1e] || m[..3] == [0x8a, 0x3a, 0x12])
                    {
                        assert_eq!(m, mirrored, "({x},{y}) at speed {speed}");
                    }
                }
            }
            assert!(l.bytes().chunks(4).all(|p| p[3] == 0 || p[3] == 255), "1-bit alpha");
        }
    }

    #[test]
    fn the_bow_comes_out_looses_one_arrow_and_is_drawn_in_one_bit() {
        let mut w = Warrior::new(50.0);
        w.shoot(10.0);
        assert!(w.aiming() && w.dir < 0.0, "faces the bat");
        let mut c = Canvas::new(80, 40);
        w.draw(&mut c, 34.0, 0.0);
        assert!(c.bytes().chunks(4).all(|p| p[3] == 0 || p[3] == 255), "1-bit alpha");
        assert!(c.opaque_in(44, 20, 6, 14) >= 9, "the bow in front of him");
        let shots: Vec<(f32, f32)> = (0..30)
            .filter_map(|_| match w.step(1.0 / 30.0, 0.0, false, 0.0, 200.0, 0.5) {
                Some(Event::Shoot { x, y }) => Some((x, y)),
                _ => None,
            })
            .collect();
        assert_eq!(shots.len(), 1, "one arrow");
        assert!(shots[0].0 < 50.0, "from the bow, in front: {:?}", shots[0]);
        assert!(!w.aiming(), "the bow goes away");
    }

    #[test]
    fn at_the_owl_the_bow_is_raised_and_he_stands_still_to_shoot_even_mid_fight() {
        let shot = |up: bool| {
            let mut w = Warrior::new(50.0);
            w.foe = Some(120.0);
            if up {
                w.shoot_up(120.0)
            } else {
                w.shoot(120.0)
            };
            let mut c = Canvas::new(80, 40);
            w.draw(&mut c, 34.0, 0.0);
            assert!(c.bytes().chunks(4).all(|p| p[3] == 0 || p[3] == 255), "1-bit alpha");
            let high = c.opaque_in(56, 12, 8, 8);
            let mut y = None;
            for _ in 0..30 {
                if let Some(Event::Shoot { y: at, .. }) = w.step(1.0 / 30.0, 0.0, false, 0.0, 200.0, 0.5) {
                    y = Some(at);
                    assert_eq!(w.x, 50.0, "stood still until the arrow left");
                }
            }
            (high, y.expect("one arrow"))
        };
        let ((level, low), (raised, high)) = (shot(false), shot(true));
        assert!(high > low, "the arrow leaves from higher up: {low} then {high}");
        assert!(raised > level, "the bow is drawn higher: {level} then {raised}");
    }

    #[test]
    fn the_cut_and_the_finishing_arc_burn_in_fire_colours_never_ice_blue() {
        let ice = hex(0x9be8ff);
        for (swing, finish) in [(SWING_SHOW, 0.0), (SWING_SHOW - 0.1, 0.0), (0.0, FINISH_SHOW), (0.0, 0.1)] {
            let mut w = Warrior::new(20.0);
            w.act = Act::Fight;
            w.swing_t = swing;
            w.finish_t = finish;
            let mut c = Canvas::new(60, 50);
            w.draw(&mut c, 40.0, 0.0);
            assert!(!cells().any(|(x, y)| c.get(x, y) == Some(ice)), "no ice blue ({swing}, {finish})");
            let fire = cells().filter(|&(x, y)| c.get(x, y).is_some_and(|p| FIRE.contains(&p))).count();
            assert!(fire >= 15, "it burns ({swing}, {finish}): {fire} px");
            let hottest = cells().filter(|&(x, y)| c.get(x, y) == Some(FIRE[0])).count();
            assert!(hottest >= 8, "a hot edge ({swing}, {finish}): {hottest} px");
        }
    }

    #[test]
    fn with_the_bow_out_the_sword_is_put_away_and_the_arrow_points_at_the_foe() {
        let blade = SWORD_PAL[0].1;
        let draw = |w: &Warrior| {
            let mut c = Canvas::new(80, 40);
            w.draw(&mut c, 34.0, 0.0);
            c
        };
        let in_front = |c: &Canvas, color: Rgba, ahead: bool| {
            (0..40)
                .flat_map(|y| (0..80).map(move |x| (x, y)))
                .filter(|&(x, y)| c.get(x, y) == Some(color) && (x < 50) == ahead)
                .count()
        };
        let mut w = Warrior::new(50.0);
        w.foe = Some(10.0);
        w.act = Act::Fight;
        w.dir = -1.0;
        assert!(in_front(&draw(&w), blade, true) + in_front(&draw(&w), blade, false) > 0, "the sword, while fighting");
        w.shoot(10.0);
        assert!(w.aiming() && w.act == Act::Fight);
        // The bow off his back and an arrow from the quiver, then nocked (#425).
        w.step(ARROW_TAKE_S + 0.01, 0.0, false, 0.0, 200.0, 0.5);
        let c = draw(&w);
        assert_eq!(in_front(&c, blade, true) + in_front(&c, blade, false), 0, "no sword while the bow is out");
        assert!(
            in_front(&c, FIRE[0], true) >= 1 && in_front(&c, FIRE[0], false) == 0,
            "the arrow's tip toward the foe"
        );
        assert!(c.opaque_in(36, 18, 14, 16) >= 20, "a tall bow in his front hand: {}", c.opaque_in(36, 18, 14, 16));
        while w.bow_t > LOOSE_AT {
            w.step(1.0 / 30.0, 0.0, false, 0.0, 200.0, 0.5);
        }
        assert_eq!(in_front(&draw(&w), FIRE[0], true), 0, "the arrow has left the bow");
        while w.aiming() {
            w.step(1.0 / 30.0, 0.0, false, 0.0, 200.0, 0.5);
        }
        assert!(
            in_front(&draw(&w), blade, true) + in_front(&draw(&w), blade, false) > 0,
            "the sword is back once the bow goes"
        );
        // Out of a fight, too: shooting at the owl while wandering shows no sword.
        let mut w = Warrior::new(50.0);
        w.act = Act::Wander;
        w.shoot_up(120.0);
        let c = draw(&w);
        assert_eq!(in_front(&c, blade, true) + in_front(&c, blade, false), 0, "no sword while wandering with the bow");
    }

    /// The weapons' own colours: the bow's wood, the sword's guard and blade
    /// on his back, and the sword's blade in hand.
    const WOOD: Rgba = hex(0xe0a050);
    const GUARD: Rgba = hex(0xffd64a);
    const STEEL: Rgba = hex(0x9aa4b8);

    /// Pixels of `color` behind the warrior (his back), and in front of him.
    fn sides(w: &Warrior, color: Rgba) -> (usize, usize) {
        let mut c = Canvas::new(60, 50);
        w.draw(&mut c, 40.0, 0.0);
        assert!(c.bytes().chunks(4).all(|p| p[3] == 0 || p[3] == 255), "1-bit alpha");
        let center = w.x.round() as i32 + WIDTH / 2;
        let behind = |x: i32| if w.dir > 0.0 { x < center } else { x >= center };
        let (mut back, mut front) = (0, 0);
        for (x, y) in cells() {
            if c.get(x, y) == Some(color) {
                if behind(x) {
                    back += 1;
                } else {
                    front += 1;
                }
            }
        }
        (back, front)
    }

    #[test]
    fn wandering_he_carries_bow_quiver_and_sword_on_his_back() {
        for dir in [1.0, -1.0] {
            let mut w = Warrior::new(20.0);
            w.dir = dir;
            let (bow, _) = sides(&w, WOOD);
            assert!(bow >= 6, "the bow's stave down his back ({dir}): {bow} px");
            let (guard, guard_front) = sides(&w, GUARD);
            assert!(guard >= 2 && guard_front <= 1, "the sword's guard over his back shoulder ({dir})");
            assert!(sides(&w, STEEL).0 >= 3, "and its blade ({dir})");
            // Out past his back, where his body does not cover them.
            let mut c = Canvas::new(60, 50);
            w.draw(&mut c, 40.0, 0.0);
            let past = if dir > 0.0 { c.opaque_in(18, 24, 2, 14) } else { c.opaque_in(20 + WIDTH, 24, 2, 14) };
            assert!(past >= 5, "seen past his back ({dir}): {past} px");
        }
    }

    #[test]
    fn shooting_the_bow_leaves_his_back_and_the_sword_stays_on_it() {
        let mut w = Warrior::new(20.0);
        w.dir = 1.0;
        let on_back = sides(&w, WOOD).0;
        w.shoot(50.0);
        let mut c = Canvas::new(60, 50);
        w.draw(&mut c, 40.0, 0.0);
        assert!(sides(&w, WOOD).0 < on_back / 2, "the bow is off his back");
        assert!(sides(&w, WOOD).1 >= 6, "and in his hand, in front");
        assert!(sides(&w, GUARD).0 >= 2, "the sword stays on his back");
        w.step(ARROW_TAKE_S + 0.01, 0.0, false, 0.0, 200.0, 0.5);
        assert!(sides(&w, FIRE[0]).1 >= 1, "an arrow nocked, its tip toward the target");
        while w.aiming() {
            w.step(1.0 / 30.0, 0.0, false, 0.0, 200.0, 0.5);
        }
        assert_eq!(sides(&w, WOOD), (on_back, 0), "the bow back on his back after the shot");
    }

    #[test]
    fn fighting_the_sword_comes_off_his_back_and_goes_back_after() {
        let mut w = Warrior::new(20.0);
        w.dir = 1.0;
        let guard_on_back = sides(&w, GUARD).0;
        let bow_on_back = sides(&w, WOOD).0;
        w.foe = Some(60.0);
        for _ in 0..60 {
            w.step(1.0 / 60.0, 0.0, false, 0.0, 200.0, 0.5);
        }
        assert_eq!(w.act, Act::Fight);
        // His belt buckle shares the guard's gold: one pixel stays.
        assert!(sides(&w, GUARD).0 <= 1, "the sword is off his back");
        assert!(sides(&w, SWORD_PAL[0].1).1 >= 6, "its blade in his hand, in front");
        assert!(guard_on_back >= 3, "on his back before: {guard_on_back}");
        assert_eq!(sides(&w, WOOD).0, bow_on_back, "the bow stays on his back");
        // Drawn before he can swing: a foe right there waits for it.
        let mut w = Warrior::new(20.0);
        w.foe = Some(31.0);
        let mut strikes_at = None;
        for i in 1..=30 {
            if matches!(w.step(1.0 / 60.0, 0.0, false, 0.0, 200.0, 0.5), Some(Event::Strike { .. })) {
                strikes_at.get_or_insert(i as f32 / 60.0);
            }
        }
        assert!(strikes_at.is_some_and(|t| t >= DRAW_S - 0.02), "the first swing after the draw: {strikes_at:?}");
        w.foe = None;
        w.step(1.0 / 60.0, 0.0, false, 0.0, 200.0, 0.5);
        assert_eq!(w.act, Act::Wander);
        assert!(sides(&w, SWORD_PAL[0].1).0 >= 4, "being put back over his shoulder");
        w.step(DRAW_S, 0.0, false, 0.0, 200.0, 0.5);
        assert_eq!(sides(&w, GUARD).0, guard_on_back, "back on his back once the fight is over");
    }

    #[test]
    fn a_right_answers_arrow_leaves_when_it_always_did() {
        // Before #425 the arrow left BOW_SHOW - LOOSE_AT after the shot was asked.
        let mut w = Warrior::new(20.0);
        w.shoot(80.0);
        let mut left_at = None;
        for i in 1..=60 {
            if matches!(w.step(1.0 / 60.0, 0.0, false, 0.0, 200.0, 0.5), Some(Event::Shoot { .. })) {
                left_at = Some(i as f32 / 60.0);
            }
        }
        let left_at = left_at.expect("the arrow leaves");
        assert!(left_at <= BOW_SHOW - LOOSE_AT + 0.2, "at most 0.2 s later: {left_at} s");
        assert!((left_at - (BOW_SHOW - LOOSE_AT)).abs() <= 1.0 / 60.0 + 1e-4, "in fact, no later: {left_at} s");
    }

    /// Turns of `w` over `frames` steps of `dt` that came without a pixel walked.
    fn turns_in_place(w: &mut Warrior, frames: usize, dt: f32, lo: f32, hi: f32) -> usize {
        let (mut turns, mut dir, mut x) = (0, w.dir, w.x);
        for _ in 0..frames {
            w.step(dt, 0.0, false, lo, hi, 0.5);
            if w.dir != dir && (w.x - x).abs() < 1.0 {
                turns += 1;
            }
            if w.dir != dir {
                x = w.x;
            }
            dir = w.dir;
        }
        turns
    }

    /// #453: a long frame (a lag spike, waking from pause) used to carry him
    /// past his target, then back past it, turning every frame in place.
    #[test]
    fn a_long_frame_never_sets_the_wander_turning_in_place() {
        let mut w = Warrior::new(100.0);
        w.walk_to(103.0);
        assert!(turns_in_place(&mut w, 20, 1.0, 0.0, 300.0) <= 1);
    }

    /// #453: a target outside the walkable range (the window shrank) was
    /// never reached, so he walked in place against the edge forever.
    #[test]
    fn a_target_past_the_edge_is_reached_at_the_edge() {
        let mut w = Warrior::new(100.0);
        w.walk_to(500.0);
        for _ in 0..(60 * 30) {
            w.step(1.0 / 30.0, 0.0, false, 0.0, 120.0, 0.25);
        }
        assert!(w.x < 120.0, "he picked a new place to walk to instead of pressing on the edge");
    }

    /// #453: a foe right on his center (a bat over him, two mobs taking turns
    /// as the nearest) used to turn him every frame.
    #[test]
    fn a_foe_on_his_center_does_not_spin_him() {
        let mut w = Warrior::new(100.0);
        let center = 100.0 + WIDTH as f32 / 2.0;
        let mut turns = 0;
        let mut dir = w.dir;
        for i in 0..60 {
            w.foe = Some(center + if i % 2 == 0 { 0.4 } else { -0.4 });
            w.step(1.0 / 30.0, 0.0, false, 0.0, 300.0, 0.5);
            turns += usize::from(w.dir != dir);
            dir = w.dir;
        }
        assert!(turns <= 1, "{turns} turns with the foe on his center");
    }
}
