//! The frost mage: patrols the bottom of the screen, throws ice, summons friends.

use super::duel::{Throw, Thrown};
use super::form::Form;
use super::ice::{CUBE_FRAMES, ICE_PAL};
use super::pyro::Spell;
use crate::render::canvas::{Canvas, Rgba, hex};

const PAL: &[(char, Rgba)] = &[
    ('H', hex(0x2a2f8a)),
    ('h', hex(0x4a56d8)),
    ('S', hex(0xffd64a)),
    ('F', hex(0xf4c49a)),
    ('E', hex(0x141028)),
    ('B', hex(0xeef2f8)),
    ('b', hex(0xb4c0d4)),
    ('R', hex(0x3640a8)),
    ('r', hex(0x232a78)),
    ('T', hex(0xffd64a)),
    ('K', hex(0x3a2718)),
];

pub(crate) const BODY: &[&str] = &[
    "...Hh",
    "....HH",
    "....HHh",
    ".....HHh",
    ".....HHhh",
    "....HHHShh",
    "....HHHHhhh",
    "..HHHHHHHHHHHH",
    "......FFFFEF",
    "......FFFFFFF",
    ".....BBFFBBB",
    ".....BBBBBBBb",
    "....RRBBBBBbRR",
    "...RRRRBBBbRRRr",
    "...RRRRRBBRRRRr",
    "...RRRRRRBRRRRr",
    "...RRRRRTRRRRrr",
    "..RRRRRRTRRRRRrr",
    "..RRRRRRTRRRRRrr",
    "..RRRRRRTRRRRRrr",
    ".TTTTTTTTTTTTTTT",
];
pub(crate) const FEET: [&str; 3] = ["....KK.....KK", ".....KK..KK..", "...KK......KK"];
/// Boots together, riding the snow down a pile.
const FEET_SLIDE: &str = "..KKKKKKKKKKKK";

pub const WIDTH: i32 = 16;
pub const HEIGHT: i32 = 22;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    Walk,
    Charge,
    Throw,
    Recover,
    Summon,
    /// Pauses and watches while you speak.
    Watch,
    /// Hit by your correct answer.
    Stagger,
    /// Riding a snowboard down a deep pile, taunting the learner who left (#117).
    Board,
    /// In a duel with the warrior (#495): standing up to him between blows.
    Duel,
    /// Angry at the warrior: shakes his staff at him.
    Anger,
    /// Thrown by the last blow of a duel (`duel::turns`), or by a spell
    /// (`Mage::launch`, #598): flies, maybe turns over and lies on his back,
    /// and gets up.
    Knockback,
    /// Knocked down in the middle of a duel (#599): pushed back onto his
    /// back for a moment (`duel::KNOCKDOWN`), then up where he fell.
    Knockdown,
}

pub enum Event {
    /// Cube leaves the hand at this point.
    Release { x: f32, y: f32 },
    /// Summon ritual finished; spawn a friend.
    Summoned,
}

#[derive(Clone)]
pub struct Mage {
    pub x: f32,
    pub dir: f32,
    pub act: Act,
    pub t: f32,
    /// How angry he is in a duel's angry stop, 0 to 1: the size of his mark (#600).
    pub anger: f32,
    walk_t: f32,
    blink: f32,
    next_blink: f32,
    pub volley: bool,
    /// A lesson (or pause) is on: return to watching after any action.
    watching: bool,
    pub bubble: Option<super::warrior::Bubble>,
    /// Sliding down a steep pile (set by the scene): no steps, no bob.
    pub sliding: bool,
    /// Taking his place in a duel: his feet walk (#495).
    moving: bool,
    /// What he says once the current bubble ends (the taunt's second bubble).
    next_line: Option<super::warrior::Bubble>,
    /// Thrown by a spell (#598), `t` seconds ago; a duel's throw is the duel's.
    thrown: Option<Thrown>,
}

pub const CHARGE: f32 = 0.7;
pub const THROW: f32 = 0.16;
pub const RECOVER: f32 = 0.3;
const SUMMON: f32 = 1.4;
const STAGGER: f32 = 1.0;
/// About how long a snowboard ride lasts (s), to time its taunt. The ride
/// itself runs on momentum and ends when it runs out (`slide::Run`, #384).
pub const BOARD_S: f32 = 3.5;
/// The board is this much longer than his boots on each side (px).
const BOARD_OVERHANG: i32 = 3;

// How a spell throws him (#598): design judgment from the project's
// game-designer, with no source behind it. Its size alone sets the throw
// (the speed of the spell depends on where the fire mage stands, which the
// learner does not see); a spark and a summon only rock him (`stagger`).

/// The pull on him in the air (px/s²): a little lighter than the duel's
/// (≈ 424), so the slower arcs stay readable.
pub const GRAVITY: f32 = 340.0;
/// A fireball: a hop back, about 18 px and 6 px up, landing on his feet.
pub const HOP: Throw = Throw::falling(18.0, 0.38, GRAVITY, 0, 0.0, 0.2);
/// A blaze: about 40 px and 20 px up, over onto his back; he lies there, then
/// gets up. Under 2 s in all.
pub const LAUNCH: Throw = Throw::falling(40.0, 0.69, GRAVITY, 2, 0.8, 1.1);
/// The comet: a little farther and higher than a blaze.
pub const COMET_LAUNCH: Throw = Throw::falling(44.0, 0.75, GRAVITY, 2, 0.9, 1.2);

/// How a right answer's spell of `spell` size, in `form`, throws him: None
/// only rocks him. The fire pillar rises under him, so it throws him straight up.
pub fn throw_by(spell: Spell, form: Form) -> Option<Throw> {
    let throw = match spell {
        Spell::Spark => return None,
        Spell::Fireball => HOP,
        Spell::Blaze => LAUNCH,
    };
    Some(if form == Form::FirePillar { throw.straight_up() } else { throw })
}

fn lerp2(a: (f32, f32), b: (f32, f32), t: f32) -> (f32, f32) {
    let t = t.clamp(0.0, 1.0);
    let t = t * t * (3.0 - 2.0 * t);
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

impl Mage {
    pub fn new(x: f32) -> Self {
        Mage {
            x,
            dir: 1.0,
            act: Act::Walk,
            t: 0.0,
            anger: 0.0,
            walk_t: 0.0,
            blink: 0.0,
            next_blink: 2.0,
            volley: false,
            watching: false,
            bubble: None,
            sliding: false,
            moving: false,
            next_line: None,
            thrown: None,
        }
    }

    fn set(&mut self, act: Act) {
        self.act = act;
        self.t = 0.0;
    }

    pub fn busy(&self) -> bool {
        !matches!(self.act, Act::Walk | Act::Watch)
    }

    pub fn start_throw(&mut self, volley: bool) {
        if !self.busy() {
            self.volley = volley;
            self.set(Act::Charge);
        }
    }

    pub fn start_summon(&mut self) {
        if !self.busy() {
            self.set(Act::Summon);
        }
    }

    /// May the snow carry him now? A cast goes on with a run already `riding`
    /// (#477) but never starts one, and a lesson stops him even mid-cast.
    pub fn may_ride(&self, riding: bool) -> bool {
        match self.act {
            Act::Walk | Act::Board => true,
            Act::Charge | Act::Throw | Act::Recover | Act::Summon => riding && !self.watching,
            Act::Watch | Act::Stagger | Act::Duel | Act::Anger | Act::Knockback | Act::Knockdown => false,
        }
    }

    fn rest(&self) -> Act {
        if self.watching { Act::Watch } else { Act::Walk }
    }

    pub fn watch(&mut self, on: bool) {
        self.watching = on;
        match (on, self.act) {
            (true, Act::Walk) => self.set(Act::Watch),
            (false, Act::Watch) => self.set(Act::Walk),
            _ => {}
        }
    }

    pub fn say(&mut self, text: impl Into<String>, seconds: f32) {
        self.bubble = Some(super::warrior::Bubble { text: text.into(), left: seconds, ambient: false });
        self.next_line = None;
    }

    /// A line of his own, not a reply (#260): `Scene::ambient_say` decides if it shows.
    pub fn say_ambient(&mut self, text: impl Into<String>, seconds: f32) {
        self.say(text, seconds);
        if let Some(b) = &mut self.bubble {
            b.ambient = true;
        }
    }

    /// `say_next` for a line of his own (#260).
    pub fn say_next_ambient(&mut self, text: impl Into<String>, seconds: f32) {
        self.say_next(text, seconds);
        if let Some(b) = &mut self.next_line {
            b.ambient = true;
        }
    }

    /// The learner is back: lines of his own go at once (#260).
    pub fn hush_ambient(&mut self) {
        if self.bubble.as_ref().is_some_and(|b| b.ambient) {
            self.bubble = None;
        }
        if self.next_line.as_ref().is_some_and(|b| b.ambient) {
            self.next_line = None;
        }
    }

    /// Says `text` for `seconds` right after the current bubble ends.
    pub fn say_next(&mut self, text: impl Into<String>, seconds: f32) {
        self.next_line = Some(super::warrior::Bubble { text: text.into(), left: seconds, ambient: false });
    }

    /// Only ages the speech bubble (while held by the magic hand).
    pub fn tick_bubble(&mut self, dt: f32) {
        if let Some(b) = &mut self.bubble {
            b.left -= dt;
            if b.left <= 0.0 {
                self.bubble = self.next_line.take();
            }
        }
    }

    /// Steps on a snowboard facing `dir` (±1), when not busy (#117). The scene
    /// rides him (`slide::Run`) until `land`.
    pub fn board(&mut self, dir: f32) {
        if !self.busy() {
            self.dir = if dir < 0.0 { -1.0 } else { 1.0 };
            self.set(Act::Board);
        }
    }

    /// Off the snowboard: the ride is over (#384), back to what he was doing.
    pub fn land(&mut self) {
        if self.act == Act::Board {
            self.set(self.rest());
        }
    }

    /// Rocked by a hit; one that lands while he is thrown leaves him be.
    pub fn stagger(&mut self) {
        if self.thrown.is_none() {
            self.set(Act::Stagger);
        }
    }

    /// Thrown by a spell (#598) to `to`, his left edge where he lands: he
    /// flies backward, facing where the blow came from. A hit while he is
    /// already thrown does not throw him again.
    pub fn launch(&mut self, throw: Throw, to: f32) {
        if self.thrown.is_some() {
            return;
        }
        if to != self.x {
            self.dir = if to > self.x { -1.0 } else { 1.0 };
        }
        self.thrown = Some(Thrown { throw, from: self.x, to });
        self.moving = false;
        self.set(Act::Knockback);
    }

    /// The spell's throw he is in, in the air, lying down or getting up.
    pub fn thrown(&self) -> Option<Thrown> {
        self.thrown
    }

    /// The throw is cut short (the magic hand took him): back on his feet.
    pub fn end_throw(&mut self) {
        if self.thrown.take().is_some() {
            self.set(self.rest());
        }
    }

    /// Where his feet are while a spell's throw has him in the air: None on
    /// the snow. `surface` is the snow under a column.
    pub fn flying_feet(&self, surface: impl Fn(f32) -> f32) -> Option<f32> {
        self.thrown?.feet(self.t, WIDTH as f32 / 2.0, surface)
    }

    /// Strikes a pose of a duel, `t` seconds into it (#495). The scene does
    /// not step him meanwhile.
    pub fn pose(&mut self, act: Act, t: f32) {
        (self.act, self.t, self.moving) = (act, t, false);
    }

    /// Takes his place in a duel at `x`, on his feet.
    pub fn shift(&mut self, x: f32, dt: f32) {
        self.moving = x != self.x;
        self.walk_t += dt;
        self.x = x;
    }

    /// The duel or the anger is over: back to his patrol, or to watching.
    pub fn walk_on(&mut self) {
        self.moving = false;
        self.set(self.rest());
    }

    /// Advances animation and walking. `min_x..max_x` is the patrol range.
    pub fn step(&mut self, dt: f32, speed: f32, min_x: f32, max_x: f32, blink_roll: f32) -> Option<Event> {
        self.t += dt;
        self.tick_bubble(dt);
        self.next_blink -= dt;
        self.blink -= dt;
        if self.next_blink < 0.0 {
            self.blink = 0.12;
            self.next_blink = 1.5 + blink_roll * 3.0;
        }
        match self.act {
            // A stage too narrow to patrol: he stands, facing one way (#453).
            Act::Walk if max_x - min_x < 1.0 => {
                self.x = (min_x + max_x) / 2.0;
                None
            }
            Act::Walk => {
                self.walk_t += dt;
                self.x += self.dir * speed * dt;
                if self.x < min_x {
                    self.x = min_x;
                    self.dir = 1.0;
                } else if self.x > max_x {
                    self.x = max_x;
                    self.dir = -1.0;
                }
                None
            }
            Act::Charge if self.t > CHARGE => {
                self.set(Act::Throw);
                None
            }
            Act::Throw if self.t > THROW => {
                let (x, y) = self.hand(0.0);
                self.set(Act::Recover);
                Some(Event::Release { x, y })
            }
            Act::Recover if self.t > RECOVER => {
                self.set(self.rest());
                None
            }
            Act::Summon if self.t > SUMMON => {
                self.set(self.rest());
                Some(Event::Summoned)
            }
            Act::Knockback => {
                let thrown = self.thrown?;
                self.x = thrown.x(self.t).min(max_x).max(min_x);
                if thrown.throw.over(self.t) {
                    self.thrown = None;
                    self.set(self.rest());
                }
                None
            }
            Act::Stagger => {
                // Knocked back, away from where he faces.
                self.x = (self.x - self.dir * 18.0 * dt * (1.0 - self.t / STAGGER).max(0.0)).clamp(min_x, max_x);
                if self.t > STAGGER {
                    self.set(self.rest());
                }
                None
            }
            _ => None,
        }
    }

    /// 0..1 progress of the current charge (drives glow and cube size).
    pub fn charge_level(&self) -> f32 {
        match self.act {
            Act::Charge => (self.t / CHARGE).min(1.0),
            Act::Throw => 1.0,
            Act::Summon => (self.t / SUMMON).min(1.0),
            _ => 0.0,
        }
    }

    /// Hand position (local sprite coords, facing right) relative to the sprite origin.
    fn hand_local(&self) -> (f32, f32) {
        let idle = (13.0, 17.0);
        let back = (8.0, 8.0);
        let fwd = (17.0, 11.0);
        match self.act {
            Act::Charge => lerp2(idle, back, self.t / 0.25),
            Act::Throw => lerp2(back, fwd, self.t / THROW),
            Act::Recover => lerp2(fwd, idle, self.t / RECOVER),
            Act::Summon => (13.0, 9.0),
            Act::Stagger => (14.0, 12.0),
            Act::Anger => (15.0, 10.0 + self.shake()),
            _ => idle,
        }
    }

    /// The staff, and his fist, up and down while he is angry (px).
    fn shake(&self) -> f32 {
        if (self.t * 8.0) as i32 % 2 == 0 { 0.0 } else { 2.0 }
    }

    /// On his snowboard: the ride after the away nudge, and every slide down a steep pile (#658).
    fn on_board(&self) -> bool {
        self.sliding || self.act == Act::Board
    }

    fn origin(&self, feet_y: f32) -> (f32, f32) {
        let bob = match self.act {
            _ if self.on_board() => -2.0, // standing on the board
            Act::Walk if (self.walk_t * 6.0).sin() < 0.0 => 1.0,
            _ => 0.0,
        };
        (self.x.round(), (feet_y - HEIGHT as f32 + bob).round())
    }

    fn world(&self, ox: f32, lx: f32) -> f32 {
        if self.dir >= 0.0 { ox + lx } else { ox + (WIDTH - 1) as f32 - lx }
    }

    /// Hand position in world space; `feet_y` 0 gives a position relative to feet.
    pub fn hand(&self, feet_y: f32) -> (f32, f32) {
        let (ox, oy) = self.origin(feet_y);
        let (lx, ly) = self.hand_local();
        (self.world(ox, lx), oy + ly)
    }

    /// Draws as if standing at `x` (dangling from the magic hand).
    pub fn draw_at(&self, c: &mut Canvas, x: f32, feet_y: f32, time: f32) {
        let mut shown = self.clone();
        shown.x = x;
        shown.draw(c, feet_y, time);
    }

    pub fn draw(&self, c: &mut Canvas, feet_y: f32, time: f32) {
        let turns = match (self.thrown, self.act) {
            (Some(thrown), _) => thrown.throw.turns(self.t),
            (None, Act::Knockdown) => super::duel::KNOCKDOWN.turns(self.t),
            (None, _) => super::duel::turns(self.t),
        };
        if let Some(turns) = turns.filter(|_| matches!(self.act, Act::Knockback | Act::Knockdown)) {
            self.draw_turned(c, feet_y, turns);
            return;
        }
        let (ox, oy) = self.origin(feet_y);
        let flip = self.dir < 0.0;
        let charge = self.charge_level();
        let glow_c = hex(0x3d7fd0);

        // Staff (behind the body), raised during a summon.
        let staff_lx = 1.0;
        let lift = match self.act {
            Act::Summon => -4.0 * (self.t / 0.3).min(1.0),
            Act::Anger => self.shake() - 5.0,
            _ => 0.0,
        };
        let sx = self.world(ox, staff_lx);
        let crystal_y = oy - 5.0 + lift;
        c.glow(sx, crystal_y, 4.0 + charge * 6.0, 0.35 + (time * 4.0).sin() * 0.1 + charge * 0.5, glow_c);
        for y in (oy - 2.0 + lift) as i32..(feet_y as i32) {
            c.set(sx as i32, y, if y % 5 == 0 { hex(0xa8703c) } else { hex(0x7a4a24) });
        }
        c.sprite(&[".L.", "LWC", "CCD", "CCD", ".D."], ICE_PAL, sx as i32 - 1, crystal_y as i32 - 3, false);

        let (hx, hy) = self.hand(feet_y);
        if matches!(self.act, Act::Charge | Act::Throw) {
            c.glow(hx, hy - 4.0, 3.0 + charge * 5.0, 0.25 + charge * 0.5, glow_c);
        }

        // Body + walking feet.
        let stagger_x = if self.act == Act::Stagger { ((time * 40.0).sin() * 1.5).round() } else { 0.0 };
        let bx = (ox + stagger_x) as i32;
        c.sprite(BODY, PAL, bx, oy as i32, flip);
        let feet = if self.on_board() {
            FEET_SLIDE
        } else if self.act == Act::Walk || self.moving {
            FEET[1 + ((self.walk_t * 6.0) as usize % 2)]
        } else {
            FEET[0]
        };
        c.sprite(&[feet], PAL, bx, oy as i32 + 21, flip);
        if self.on_board() {
            draw_board(c, bx, oy as i32 + 22, flip);
        }
        if self.blink > 0.0 || self.act == Act::Stagger {
            let ex = self.world(ox, 10.0) + stagger_x;
            c.set(ex as i32, oy as i32 + 8, if self.act == Act::Stagger { hex(0x141028) } else { hex(0xf4c49a) });
        }
        // Back hand holding the staff.
        c.rect(sx as i32, oy as i32 + 12, 1, 2, hex(0xf4c49a));

        // Throwing arm: a 2px sleeve from shoulder to hand.
        let shoulder = (self.world(ox, 11.0) + stagger_x, oy + 13.0);
        let n = ((hx - shoulder.0).hypot(hy - shoulder.1)).round().max(1.0) as i32;
        for i in 0..=n {
            let t = i as f32 / n as f32;
            let (x, y) = (shoulder.0 + (hx - shoulder.0) * t, shoulder.1 + (hy - shoulder.1) * t);
            c.dot(x, y, hex(0x4a56d8));
            c.dot(x, y + 1.0, hex(0x2f39a0));
        }
        c.dot(hx, hy, hex(0xffd64a));
        c.rect(hx.round() as i32, hy.round() as i32 - 1, 2, 2, hex(0xf4c49a));

        if self.act == Act::Anger {
            super::duel::draw_anger(c, self.world(ox, 15.0) as i32, oy as i32 + 2, self.t, self.anger);
        }

        // Ice cube forming in the hand.
        if matches!(self.act, Act::Charge | Act::Throw) {
            let size = if self.act == Act::Throw { 6 } else { 1 + (charge.min(0.8) / 0.8 * 5.0) as i32 };
            let (bx, by) = ((hx + 1.0 - size as f32 / 2.0).round() as i32, (hy - 2.0).round() as i32 - size);
            if size >= 6 {
                c.sprite(CUBE_FRAMES[if (time * 10.0) as i32 % 2 == 0 { 0 } else { 2 }], ICE_PAL, bx, by, false);
            } else {
                c.rect(bx, by, size, size, hex(0x8ad8f5));
                c.set(bx, by, hex(0xffffff));
                if size >= 3 {
                    c.rect(bx, by + size - 1, size, 1, hex(0x4ea2d8));
                }
            }
        }
    }
}

impl Mage {
    /// Himself, staff and all, turned `turns` quarter turns backward (#495):
    /// 1 is flat on his back, his head away from where he faces. He rests on
    /// the snow at `feet_y`.
    fn draw_turned(&self, c: &mut Canvas, feet_y: f32, turns: u8) {
        const SIDE: i32 = 36;
        let mut art = Canvas::new(SIDE, SIDE);
        let mut m = self.clone();
        (m.act, m.dir, m.x) = (Act::Duel, 1.0, ((SIDE - WIDTH) / 2) as f32);
        m.draw(&mut art, SIDE as f32, 0.0);
        let dir = if self.dir < 0.0 { -1 } else { 1 };
        let (cx, feet) = (self.x.round() as i32 + WIDTH / 2, feet_y.round() as i32);
        let (half, tall) = (WIDTH / 2, HEIGHT);
        for y in 0..SIDE {
            for x in 0..SIDE {
                let Some(color) = art.get(x, y).filter(|p| p[3] != 0) else { continue };
                // Ahead of his middle, and above the soles of his boots.
                let (ahead, up) = (x - SIDE / 2, SIDE - 1 - y);
                let (ahead, up) = match turns % 4 {
                    0 => (ahead, up),
                    1 => (half - 1 - up, ahead + half),
                    2 => (-1 - ahead, tall - 1 - up),
                    _ => (up - half, half - 1 - ahead),
                };
                let px = if dir > 0 { cx + ahead } else { cx - 1 - ahead };
                c.set(px, feet - 1 - up, color);
            }
        }
    }
}

/// The snowboard under his boots (#454), facing right: a light ice top
/// (it reads on the night sky) over a blue body with navy ends (it reads on
/// the snow), its nose curling up two rows and its tail one, a binding under
/// each boot and a gold mark between them. As long as he is tall
/// (`HEIGHT`): an older rider takes a board his own height, a learner one
/// up to the chin, and shorter ones are for young riders doing tricks. It is
/// centered on him; its two rows sit under the boots at `top`.
const BOARD: &[&str] =
    &[".....................L", "L...................LL", "DLLLLLBBLLAALLBBLLLLD.", ".EDDDDDDDDDDDDDDDDDDE."];
const BOARD_PAL: &[(char, Rgba)] =
    &[('E', hex(0x1c2a5c)), ('D', hex(0x4ea2d8)), ('L', hex(0x8ad8f5)), ('B', hex(0x2a2a3a)), ('A', hex(0xffd64a))];

fn draw_board(c: &mut Canvas, x: i32, top: i32, flip: bool) {
    c.sprite(BOARD, BOARD_PAL, x - BOARD_OVERHANG, top - 2, flip);
}

const PORTRAIT: i32 = 32;

/// The mage standing still with his staff, whole, on a clear square: the app icon.
pub fn portrait() -> Canvas {
    let mut c = Canvas::new(PORTRAIT, PORTRAIT);
    let mut m = Mage::new(((PORTRAIT - WIDTH) / 2) as f32);
    m.act = Act::Watch;
    m.draw(&mut c, PORTRAIT as f32, 0.0);
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_portrait_shows_the_whole_mage_inside_its_square() {
        let p = portrait();
        assert!(p.opaque_in(0, 0, p.w, p.h) > 150, "the mage is drawn");
        let edges = p.opaque_in(0, 0, 1, p.h) + p.opaque_in(p.w - 1, 0, 1, p.h) + p.opaque_in(0, 0, p.w, 1);
        assert_eq!(edges, 0, "nothing is cut off at the left, right or top");
    }

    fn run(m: &mut Mage, seconds: f32) -> Vec<Event> {
        let mut out = Vec::new();
        let dt = 1.0 / 60.0;
        for _ in 0..(seconds / dt) as i32 {
            if let Some(e) = m.step(dt, 10.0, 0.0, 200.0, 0.5) {
                out.push(e);
            }
        }
        out
    }

    #[test]
    fn walks_and_turns_around_at_the_patrol_edges() {
        let mut m = Mage::new(195.0);
        run(&mut m, 2.0);
        assert_eq!(m.dir, -1.0);
        assert!(m.x < 200.0);
    }

    #[test]
    fn throw_releases_exactly_one_cube_then_walks_again() {
        let mut m = Mage::new(50.0);
        m.start_throw(false);
        let events = run(&mut m, 2.0);
        assert_eq!(events.iter().filter(|e| matches!(e, Event::Release { .. })).count(), 1);
        assert_eq!(m.act, Act::Walk);
    }

    #[test]
    fn cannot_start_a_throw_mid_summon() {
        let mut m = Mage::new(50.0);
        m.start_summon();
        m.start_throw(false);
        assert_eq!(m.act, Act::Summon);
        let events = run(&mut m, 2.0);
        assert!(matches!(events.as_slice(), [Event::Summoned]));
    }

    #[test]
    fn watching_stops_walking() {
        let mut m = Mage::new(50.0);
        m.watch(true);
        run(&mut m, 1.0);
        assert_eq!(m.x, 50.0);
        m.watch(false);
        run(&mut m, 1.0);
        assert!(m.x > 50.0);
    }

    #[test]
    fn after_a_counterattack_during_a_lesson_he_goes_back_to_watching() {
        let mut m = Mage::new(50.0);
        m.watch(true);
        m.start_throw(false);
        run(&mut m, 2.0);
        assert_eq!(m.act, Act::Watch);
        let x = m.x;
        run(&mut m, 1.0);
        assert_eq!(m.x, x, "stands still");
    }

    #[test]
    fn hand_is_mirrored_when_facing_left() {
        let mut m = Mage::new(100.0);
        let (right, _) = m.hand(100.0);
        m.dir = -1.0;
        let (left, _) = m.hand(100.0);
        assert!(right > 100.0 + WIDTH as f32 / 2.0);
        assert!(left < 100.0 + WIDTH as f32 / 2.0);
    }

    #[test]
    fn sliding_is_its_own_pose_without_a_walk_cycle() {
        let draw = |m: &Mage| {
            let mut c = Canvas::new(40, 40);
            m.draw(&mut c, 32.0, 0.0);
            c.bytes().to_vec()
        };
        let mut m = Mage::new(10.0);
        let walking: Vec<Vec<u8>> = [0.1, 0.3]
            .iter()
            .map(|t| {
                m.walk_t = *t;
                draw(&m)
            })
            .collect();
        assert_ne!(walking[0], walking[1], "walking moves the feet");
        m.sliding = true;
        let sliding: Vec<Vec<u8>> = [0.1, 0.3]
            .iter()
            .map(|t| {
                m.walk_t = *t;
                draw(&m)
            })
            .collect();
        assert_eq!(sliding[0], sliding[1], "no steps while sliding");
        assert!(!walking.contains(&sliding[0]), "a pose of its own");
    }

    #[test]
    fn on_the_snowboard_until_he_lands_and_he_says_both_lines() {
        let mut m = Mage::new(100.0);
        m.board(-1.0);
        assert_eq!(m.dir, -1.0);
        m.say("one", 1.0);
        m.say_next("two", 1.0);
        let mut heard = vec![];
        for _ in 0..(BOARD_S * 30.0) as i32 + 2 {
            m.step(1.0 / 30.0, 10.0, 0.0, 200.0, 0.5);
            if let Some(b) = &m.bubble
                && heard.last() != Some(&b.text)
            {
                heard.push(b.text.clone());
            }
        }
        assert_eq!(m.act, Act::Board, "the scene's run decides when it ends");
        assert_eq!(m.x, 100.0, "the scene moves him, not his walk");
        assert_eq!(heard, ["one", "two"]);
        m.land();
        assert_eq!(m.act, Act::Walk);
        m.board(1.0);
        m.start_throw(false);
        assert_eq!(m.act, Act::Board, "busy riding: no throw");
    }

    #[test]
    fn the_snowboard_is_drawn_in_one_bit_under_his_boots() {
        let draw = |m: &Mage| {
            let mut c = Canvas::new(40, 40);
            m.draw(&mut c, 32.0, 0.0);
            c
        };
        let mut m = Mage::new(10.0);
        m.board(1.0);
        let c = draw(&m);
        assert!(c.bytes().chunks(4).all(|p| p[3] == 0 || p[3] == 255), "1-bit alpha");
        assert!(c.opaque_in(8, 30, 24, 2) >= 16, "a deck under the boots, wider than him");
        assert_eq!(c.opaque_in(0, 32, 40, 8), 0, "on the snow, not in it");
    }

    #[test]
    fn he_stands_on_the_snowboard_on_every_frame_of_a_slide() {
        let draw = |m: &Mage, t: f32| {
            let mut c = Canvas::new(40, 40);
            m.draw(&mut c, 32.0, t);
            c
        };
        let mut m = Mage::new(10.0);
        m.sliding = true;
        for act in [Act::Walk, Act::Charge, Act::Throw] {
            m.act = act;
            for t in [0.0, 0.1, 0.2, 0.3] {
                let c = draw(&m, t);
                assert!(c.opaque_in(8, 30, 24, 2) >= 16, "{act:?} at {t}: a deck under the boots");
                assert_eq!(c.opaque_in(0, 32, 40, 8), 0, "on the snow, not in it");
            }
        }
        m.act = Act::Walk;
        let on_board = draw(&m, 0.0).opaque_in(8, 30, 24, 3);
        m.sliding = false;
        assert!(draw(&m, 0.0).opaque_in(8, 30, 24, 3) + 8 <= on_board, "walking: no board");
    }

    /// #598: the throw of each spell size, and of each form.
    #[test]
    fn a_bigger_spell_throws_him_farther_and_higher() {
        assert_eq!(throw_by(Spell::Spark, Form::Fireball), None, "a spark only rocks him");
        let hop = throw_by(Spell::Fireball, Form::Fireball).expect("a fireball throws");
        let launch = throw_by(Spell::Blaze, Form::Phoenix).expect("a blaze throws");
        assert_eq!((hop.reach, launch.reach), (18.0, 40.0));
        assert!((hop.rise - 6.0).abs() < 1.0, "a hop: {} px up", hop.rise);
        assert!((launch.rise - 20.0).abs() < 1.5, "a blaze: {} px up", launch.rise);
        assert!(COMET_LAUNCH.reach > launch.reach && COMET_LAUNCH.reach <= launch.reach + 8.0, "a little farther");
        assert_eq!((hop.lie, hop.spin), (0.0, 0), "a hop lands him on his feet");
        assert!(launch.lie > 0.5 && launch.down > launch.lie, "a blaze lays him down, then he gets up");
        let pillar = throw_by(Spell::Blaze, Form::FirePillar).unwrap();
        assert_eq!((pillar.reach, pillar.rise), (0.0, launch.rise), "the pillar throws him straight up");
        for form in [Form::Fireball, Form::Phoenix, Form::FlameWave, Form::MeteorRain] {
            assert_eq!(throw_by(Spell::Blaze, form), Some(LAUNCH), "{form:?}");
        }
    }

    /// FR2 and the lesson's pace: each arc falls under `GRAVITY`, close to the
    /// duel's, never faster sideways than `slide::V_MAX`, and is over within
    /// 2 s, well before the next answer can be heard (`RESULT_SECONDS`, 3.5 s).
    #[test]
    fn every_throw_falls_under_gravity_readable_and_short() {
        let duel = 8.0 * 26.0 / (0.7 * 0.7);
        assert!((0.75..=1.0).contains(&(GRAVITY / duel)), "{GRAVITY} vs the duel's {duel}");
        for throw in [HOP, LAUNCH, COMET_LAUNCH] {
            let g = 8.0 * throw.rise / (throw.flight * throw.flight);
            assert!((g - GRAVITY).abs() < 1e-2, "{throw:?}: {g}");
            assert!(throw.speed() <= super::super::slide::V_MAX, "{throw:?}: {} px/s", throw.speed());
            assert!(throw.length() < 2.0, "{throw:?}: {} s", throw.length());
        }
    }

    fn launched(throw: Throw, to: f32) -> (Mage, Vec<(f32, Option<u8>)>) {
        let mut m = Mage::new(100.0);
        m.watch(true);
        m.launch(throw, to);
        let mut path = vec![];
        while m.thrown().is_some() {
            path.push((m.x, m.thrown().unwrap().throw.turns(m.t)));
            m.step(1.0 / 60.0, 10.0, 0.0, 200.0, 0.5);
            assert!(path.len() < 300, "the throw ends");
        }
        (m, path)
    }

    #[test]
    fn a_launch_flies_him_backward_lays_him_down_and_he_gets_up_where_he_landed() {
        let (m, path) = launched(LAUNCH, 140.0);
        assert_eq!(m.dir, -1.0, "he faces where the blow came from");
        assert_eq!(m.x, 140.0);
        assert_eq!(m.act, Act::Watch, "back to watching the lesson");
        let lying = path.iter().filter(|(_, turns)| *turns == Some(1)).count() as f32 / 60.0;
        assert!(lying >= LAUNCH.lie, "lies down {lying} s");
        assert!(path.windows(2).all(|w| w[1].0 >= w[0].0), "never back toward the spell");
        let (_, hop) = launched(HOP, 82.0);
        assert!(hop.iter().all(|(_, turns)| *turns != Some(1)), "a hop never lays him down");
    }

    #[test]
    fn a_second_hit_neither_throws_him_again_nor_rocks_him() {
        let mut m = Mage::new(100.0);
        m.launch(LAUNCH, 60.0);
        m.step(0.3, 10.0, 0.0, 200.0, 0.5);
        let (x, t) = (m.x, m.t);
        m.launch(LAUNCH, 140.0);
        m.stagger();
        assert_eq!((m.act, m.t, m.x), (Act::Knockback, t, x));
        assert_eq!(m.thrown().unwrap().to, 60.0, "the first throw goes on");
        m.end_throw();
        assert_eq!((m.act, m.thrown()), (Act::Walk, None), "the magic hand ends it");
    }

    /// #453: a stage narrower than the patrol (min_x > max_x) used to bounce
    /// him between the two edges, facing left and right every frame.
    #[test]
    fn a_stage_too_narrow_to_patrol_keeps_him_facing_one_way() {
        let mut m = Mage::new(100.0);
        let mut flips = 0;
        let mut dir = m.dir;
        for _ in 0..60 {
            m.step(1.0 / 30.0, 12.0, 104.0, 96.0, 0.5);
            flips += usize::from(m.dir != dir);
            dir = m.dir;
        }
        assert!(flips <= 1, "{flips} turns in two seconds on a stage he cannot walk");
    }

    /// #454: the board is a sprite as wide as `BOARD`, centered under him,
    /// its nose up on the side he faces.
    #[test]
    fn the_snowboard_noses_up_toward_where_he_rides() {
        let nose_side = |dir: f32| {
            let mut m = Mage::new(10.0);
            m.board(dir);
            let mut c = Canvas::new(40, 40);
            m.draw(&mut c, 32.0, 0.0);
            // The row two above the deck: only the nose's tip is there.
            let row = 30 - 2;
            (0..40).find(|&x| c.opaque_in(x, row, 1, 1) > 0 && (x <= 9 || x >= 26))
        };
        let (right, left) =
            (nose_side(1.0).expect("a nose facing right"), nose_side(-1.0).expect("a nose facing left"));
        assert!(right >= 26 && left <= 9, "nose at {right} facing right, {left} facing left");
        assert!(BOARD.iter().all(|r| r.len() == BOARD[0].len()));
        assert_eq!(BOARD[0].len() as i32, WIDTH + 2 * BOARD_OVERHANG, "centered on him");
        assert_eq!(BOARD[0].len() as i32, HEIGHT, "an older rider's board: as long as he is tall");
    }
}
