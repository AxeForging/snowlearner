//! The duel (#495): the warrior and the frost mage fight when they meet.
//! A few blows drawn at random, one winner drawn 50/50, and a last blow that
//! throws the loser far away. Then a truce of random length in which they are
//! angry at each other. Only a show: it moves no snow, puts out no campfire
//! and stops no timer of the mage's. The rules, the draws and the poses live
//! here; the scene says when the two are free and steps it.

use super::arrow::Arrow;
use super::fire::Flash;
use super::hand::Who;
use super::ice::{Cube, Kind, Particle};
use super::mage::{self, Mage};
use super::rng::Rng;
use super::warrior::{self, Warrior};
use crate::render::canvas::{Canvas, Rgba, hex};

// Distances, lengths, truce and cost below are design judgment from the
// project's game-designer, with no source behind them (#495).

/// They fight, or show their anger, with their centers this close (px).
pub const REACH: f32 = 60.0;
/// Once this far apart (px), the next time they come close is a new meeting.
const APART: f32 = 80.0;
/// The truce after a duel (s), and the wait for the first one.
const TRUCE_S: (f32, f32) = (6.0 * 60.0, 12.0 * 60.0);
const FIRST_S: (f32, f32) = (2.0 * 60.0, 4.0 * 60.0);
/// No duel for this long after a lesson (s).
const LESSON_CALM_S: f32 = 60.0;
/// The warrior fights only this warm or warmer.
pub const MIN_WARMTH: f32 = 0.6;
/// Losing costs him this much warmth, as a cube does, and neither that nor
/// the cold during a duel takes him below `WARMTH_FLOOR`.
const COST: f32 = 0.1;
pub const WARMTH_FLOOR: f32 = 0.25;

/// Blows in a duel, the last one included.
const BLOWS: (u32, u32) = (3, 5);
/// They turn to each other and shake their weapons for this long (s)…
const OPENING_S: f32 = 1.2;
/// …then a blow starts every `BLOW_S` and lands `HIT_AT` into it: 5 blows last 8 s.
const BLOW_S: f32 = 1.5;
const HIT_AT: f32 = 0.8;
/// How long a hit makes the mage reel (s).
const REEL_S: f32 = 0.45;
/// The mage's cube leaves his hand, and the arrow the bow, this far into the blow (s).
const CUBE_AT: f32 = 0.5;
const BOW_AT: f32 = HIT_AT - super::arrow::FLIGHT_S - (warrior::BOW_SHOW - warrior::LOOSE_AT);
const ARROW_AT: f32 = HIT_AT - super::arrow::FLIGHT_S;
/// The frost of a gust blows between these moments (s).
const GUST: (f32, f32) = (0.4, 1.1);
/// The shell of ice closes around the warrior, and lets go (s): about 1 s inside.
const SHELL: (f32, f32) = (0.45, 1.45);
const SHELL_GROWS_S: f32 = 0.2;
/// The sword comes down, or forward, this long before it lands (s).
const SWORD_LEAD: f32 = 0.08;

/// Between their centers (px): where they stand, and where the sword reaches.
const STANCE: (f32, f32) = (40.0, 50.0);
const CUT_GAP: f32 = 20.0;
const THRUST_GAP: f32 = 25.0;
/// How fast they take their places (px/s): never past what is still readable
/// (`slide::V_MAX`).
const DASH: f32 = 60.0;
/// How far a gust pushes him, and every other hit pushes back (px).
const GUST_PUSH: f32 = 10.0;
const PUSH: f32 = 4.0;
/// Room they take to the stage's edges while they open (px), so that whoever
/// loses has somewhere to fly to.
const ROOM: f32 = 100.0;

/// The last blow throws the loser this far (px), this long (s), this high (px).
const KNOCKBACK: (f32, f32) = (60.0, 120.0);
const KNOCKBACK_S: f32 = 0.7;
const KNOCKBACK_RISE: f32 = 26.0;
/// Then he lies there and gets up, as after a fall on skis; he is flat until `LIE_S`.
const DOWN_S: f32 = warrior::TUMBLE_S;
const LIE_S: f32 = 1.3;

/// How long they stop to show their anger (s).
const ANGER_S: f32 = 1.6;
/// Lines they may say in one truce, the chance an angry meeting has one, and
/// how long it shows (s).
const LINES: u8 = 2;
const LINE_ODDS: f32 = 0.5;
pub const LINE_S: f32 = 2.5;

/// One blow. The scene's own ice, arrows and sword are not used: these touch
/// neither the snow nor the campfires nor the monsters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blow {
    /// An ice cube thrown at the warrior.
    Cube,
    /// A gust of frost from the mage's hand.
    Gust,
    /// Ice closes around the warrior and holds him for about a second.
    Shell,
    /// An arrow, from a few steps away.
    Arrow,
    /// The sword from overhead, up close.
    Cut,
    /// The sword straight ahead, up close.
    Thrust,
}

impl Blow {
    pub const ALL: [Blow; 6] = [Blow::Cube, Blow::Gust, Blow::Shell, Blow::Arrow, Blow::Cut, Blow::Thrust];

    pub fn by(self) -> Who {
        match self {
            Blow::Cube | Blow::Gust | Blow::Shell => Who::Mage,
            Blow::Arrow | Blow::Cut | Blow::Thrust => Who::Warrior,
        }
    }

    fn roll(by: Who, rng: &mut Rng) -> Blow {
        *rng.pick(match by {
            Who::Mage => &Blow::ALL[..3],
            Who::Warrior => &Blow::ALL[3..],
        })
    }
}

/// What a meeting turned into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Meeting {
    Duel,
    Anger,
}

/// The loser in the air, then lying on the snow.
struct Thrown {
    who: Who,
    /// His left edge, where the blow reached him and where he lands.
    from: f32,
    to: f32,
    t: f32,
}

struct Fight {
    /// Drawn before the first one lands. Each side of a blow is drawn on its
    /// own and the last is the winner's, so nothing before it says who wins.
    blows: Vec<Blow>,
    /// How far the loser flies (px).
    throw: f32,
    /// The side of the mage the warrior fights from (±1).
    side: f32,
    t: f32,
    cube: Option<Cube>,
    arrow: Option<Arrow>,
    flash: Option<Flash>,
    /// Ice, frost and sparks of the blows.
    bits: Vec<Particle>,
    thrown: Option<Thrown>,
}

enum State {
    Truce,
    Anger(f32),
    Fight(Fight),
}

/// The rivalry of the two: the truce, the meetings and the duel going on.
pub struct Duel {
    /// Its own dice, so a scene without a duel is the scene it always was.
    rng: Rng,
    truce: f32,
    /// Seconds left of the calm after a lesson.
    calm: f32,
    /// They have been `APART` since they last met.
    apart: bool,
    /// There has been a duel: they are angry.
    rivals: bool,
    lines: u8,
    line_t: f32,
    state: State,
}

/// `x`, the left edge of `who`, kept on the stage and off its very edges.
fn within(x: f32, (lo, hi): (f32, f32), who: Who) -> f32 {
    let margin = 4.0;
    x.clamp(lo + margin, (hi - width(who) - margin).max(lo + margin))
}

fn mage_center(m: &Mage) -> f32 {
    m.x + mage::WIDTH as f32 / 2.0
}

fn warrior_center(w: &Warrior) -> f32 {
    w.x + warrior::WIDTH as f32 / 2.0
}

/// Moves `x` toward `to` at `DASH`.
fn dash(x: f32, to: f32, dt: f32) -> f32 {
    x + (to - x).clamp(-DASH * dt, DASH * dt)
}

/// Quarter turns backward of someone thrown `t` seconds ago: over and over in
/// the air, flat on his back, then None once he is up.
pub fn turns(t: f32) -> Option<u8> {
    if t < KNOCKBACK_S {
        Some((t / KNOCKBACK_S * 5.99) as u8 % 4)
    } else {
        (t < KNOCKBACK_S + LIE_S).then_some(1)
    }
}

impl Duel {
    pub fn new(seed: u64) -> Duel {
        let mut rng = Rng::new(seed);
        let truce = rng.range(FIRST_S.0, FIRST_S.1);
        let state = State::Truce;
        Duel { rng, truce, calm: 0.0, apart: true, rivals: false, lines: 0, line_t: 0.0, state }
    }

    /// The truce goes by, and so does the calm after a lesson.
    pub fn wait(&mut self, dt: f32, practicing: bool) {
        self.truce = (self.truce - dt).max(0.0);
        self.line_t = (self.line_t - dt).max(0.0);
        self.calm = if practicing { LESSON_CALM_S } else { (self.calm - dt).max(0.0) };
    }

    /// The next meeting is a duel, or the first of a `truce` (a staged scene).
    pub fn stage(&mut self, truce: bool) {
        (self.calm, self.apart) = (0.0, true);
        (self.truce, self.rivals, self.lines) = if truce { (TRUCE_S.0, true, LINES) } else { (0.0, false, 0) };
    }

    /// The two belong to the duel: fighting, or stopped in anger. The scene
    /// steps neither of them meanwhile.
    pub fn on(&self) -> bool {
        !matches!(self.state, State::Truce)
    }

    pub fn fighting(&self) -> bool {
        matches!(self.state, State::Fight(_))
    }

    /// A line of theirs is on screen, or they are fighting: nobody talks over it.
    pub fn hushes(&self) -> bool {
        self.on() || self.line_t > 0.0
    }

    /// The two are `gap` px apart, center to center. `idle`: each on his own,
    /// with nothing else going on; `fit`: and the warrior warm enough to fight.
    pub fn meet(&mut self, gap: f32, idle: bool, fit: bool) -> Option<Meeting> {
        self.apart |= gap > APART;
        if self.on() || !idle || gap > REACH {
            return None;
        }
        if self.truce <= 0.0 {
            // Every meeting from here on, with no extra draw.
            return (fit && self.calm <= 0.0).then(|| {
                self.state = State::Fight(Fight::new(&mut self.rng));
                Meeting::Duel
            });
        }
        (self.rivals && self.apart).then(|| {
            self.apart = false;
            self.state = State::Anger(0.0);
            Meeting::Anger
        })
    }

    /// Whether this angry meeting has a line, and whose: one of `mage`'s or of
    /// `warrior`'s. It counts only once it shows (`spoke`).
    pub fn line(&mut self, mage: &[&'static str], warrior: &[&'static str]) -> Option<(Who, &'static str)> {
        if self.lines == 0 || !self.rng.chance(LINE_ODDS) {
            return None;
        }
        let (who, lines) = if self.rng.chance(0.5) { (Who::Mage, mage) } else { (Who::Warrior, warrior) };
        Some((who, *self.rng.pick(lines)))
    }

    /// The line is on screen.
    pub fn spoke(&mut self) {
        self.lines = self.lines.saturating_sub(1);
        self.line_t = LINE_S;
    }

    /// One frame of the fight or of the anger: poses and moves both.
    /// `surface` is the snow under a column, `span` the stage's columns.
    /// Returns the winner on the frame of the last blow.
    pub fn step(
        &mut self,
        dt: f32,
        mage: &mut Mage,
        warrior: &mut Warrior,
        surface: impl Fn(f32) -> f32,
        span: (f32, f32),
    ) -> Option<Who> {
        match &mut self.state {
            State::Truce => None,
            State::Anger(t) => {
                *t += dt;
                let side = side_of(mage, warrior);
                (mage.dir, warrior.dir) = (side, -side);
                mage.pose(mage::Act::Anger, *t);
                warrior.pose(warrior::Act::Anger);
                if *t >= ANGER_S {
                    self.stop(mage, warrior);
                }
                None
            }
            State::Fight(f) => {
                if f.over() {
                    self.stop(mage, warrior);
                    return None;
                }
                f.step(dt, mage, warrior, surface, span, &mut self.rng)
            }
        }
    }

    /// Ends what is going on, in this frame: what was in the air is gone, both
    /// are on their feet, and after a fight, won or not, comes a truce.
    /// Returns who was off the ground.
    pub fn stop(&mut self, mage: &mut Mage, warrior: &mut Warrior) -> Option<Who> {
        let flying = self.flying();
        match std::mem::replace(&mut self.state, State::Truce) {
            State::Truce => return None,
            State::Anger(_) => {}
            State::Fight(_) => {
                self.truce = self.rng.range(TRUCE_S.0, TRUCE_S.1);
                self.rivals = true;
                self.apart = false;
                self.lines = LINES;
            }
        }
        mage.walk_on();
        warrior.walk_on();
        flying
    }

    fn flying(&self) -> Option<Who> {
        match &self.state {
            State::Fight(Fight { thrown: Some(l), .. }) if l.t < KNOCKBACK_S => Some(l.who),
            _ => None,
        }
    }

    /// Where `who`'s feet are while he flies: None on the snow.
    pub fn feet(&self, who: Who, surface: impl Fn(f32) -> f32) -> Option<f32> {
        let State::Fight(Fight { thrown: Some(l), .. }) = &self.state else { return None };
        if l.who != who || l.t >= KNOCKBACK_S {
            return None;
        }
        let half = width(who) / 2.0;
        let k = l.t / KNOCKBACK_S;
        let (from, to) = (surface(l.from + half), surface(l.to + half));
        let y = from + (to - from) * k - KNOCKBACK_RISE * 4.0 * k * (1.0 - k);
        Some(y.min(surface(l.from + (l.to - l.from) * k + half)))
    }

    /// What flies between them, over both.
    pub fn draw(&self, c: &mut Canvas) {
        let State::Fight(f) = &self.state else { return };
        if let Some(cube) = &f.cube {
            cube.draw(c);
        }
        if let Some(arrow) = &f.arrow {
            arrow.draw(c);
        }
        if let Some(flash) = &f.flash {
            flash.draw(c);
        }
        for b in &f.bits {
            b.draw(c);
        }
    }
}

fn width(who: Who) -> f32 {
    match who {
        Who::Mage => mage::WIDTH as f32,
        Who::Warrior => warrior::WIDTH as f32,
    }
}

/// The side of the mage the warrior is on (±1).
fn side_of(mage: &Mage, warrior: &Warrior) -> f32 {
    if warrior_center(warrior) >= mage_center(mage) { 1.0 } else { -1.0 }
}

const ICE: [Rgba; 4] = [hex(0xffffff), hex(0xc8f4ff), hex(0x8ad8f5), hex(0x4ea2d8)];
const FIRE: [Rgba; 4] = [hex(0xffffff), hex(0xfff4b0), hex(0xffc13d), hex(0xff7a2a)];

impl Fight {
    fn new(rng: &mut Rng) -> Fight {
        let winner = if rng.chance(0.5) { Who::Mage } else { Who::Warrior };
        let n = BLOWS.0 + (rng.f32() * (BLOWS.1 - BLOWS.0 + 1) as f32) as u32;
        let mut blows: Vec<Blow> = (1..n)
            .map(|_| {
                let by = if rng.chance(0.5) { Who::Mage } else { Who::Warrior };
                Blow::roll(by, rng)
            })
            .collect();
        blows.push(Blow::roll(winner, rng));
        let throw = rng.range(KNOCKBACK.0, KNOCKBACK.1);
        Fight {
            blows,
            throw,
            side: 0.0,
            t: 0.0,
            cube: None,
            arrow: None,
            flash: None,
            bits: Vec::new(),
            thrown: None,
        }
    }

    fn over(&self) -> bool {
        self.thrown.as_ref().is_some_and(|l| l.t >= KNOCKBACK_S + DOWN_S)
    }

    fn step(
        &mut self,
        dt: f32,
        mage: &mut Mage,
        warrior: &mut Warrior,
        surface: impl Fn(f32) -> f32,
        span: (f32, f32),
        rng: &mut Rng,
    ) -> Option<Who> {
        self.t += dt;
        for b in &mut self.bits {
            b.step(dt, &surface);
        }
        self.bits.retain(Particle::alive);
        if let Some(f) = &mut self.flash {
            f.step(dt);
        }
        if let Some(c) = &mut self.cube {
            c.step(dt);
        }
        if let Some(a) = &mut self.arrow {
            a.step(dt);
        }
        if self.side == 0.0 {
            self.side = side_of(mage, warrior);
            warrior.pose(warrior::Act::Fight);
        }
        if self.thrown.is_some() {
            self.fly(dt, mage, warrior, surface, rng);
            return None;
        }
        (mage.dir, warrior.dir) = (self.side, -self.side);
        let t = self.t - OPENING_S;
        if t < 0.0 {
            self.open(dt, mage, warrior, span);
            return None;
        }
        let last = self.blows.len() - 1;
        let i = ((t / BLOW_S) as usize).min(last);
        let b = t - i as f32 * BLOW_S;
        let blow = self.blows[i];
        self.pose(blow, b, i == last, mage, warrior);
        self.close_in(blow, b, dt, mage, warrior, span);
        let passed = |at: f32| b >= at && b - dt < at;
        self.launch(blow, b, passed, mage, warrior, &surface, rng);
        if passed(HIT_AT) {
            self.hit(blow, i == last, mage, warrior, &surface, rng);
            if i == last {
                self.knock(blow.by(), mage, warrior, span);
                return Some(blow.by());
            }
        }
        None
    }

    /// They turn to each other, weapons shaking, and take their stance away
    /// from the edges.
    fn open(&self, dt: f32, mage: &mut Mage, warrior: &mut Warrior, (lo, hi): (f32, f32)) {
        mage.pose(mage::Act::Anger, self.t);
        warrior.pose(warrior::Act::Anger);
        let (mc, wc) = (mage_center(mage), warrior_center(warrior));
        let gap = ((wc - mc) * self.side).clamp(STANCE.0, STANCE.1);
        let edge = gap / 2.0 + ROOM;
        let middle = if hi - lo > 2.0 * edge { ((mc + wc) / 2.0).clamp(lo + edge, hi - edge) } else { (lo + hi) / 2.0 };
        let half = self.side * gap / 2.0;
        let to = within(middle - half - width(Who::Mage) / 2.0, (lo, hi), Who::Mage);
        mage.shift(dash(mage.x, to, dt), dt);
        let to = within(middle + half - width(Who::Warrior) / 2.0, (lo, hi), Who::Warrior);
        warrior.shift(dash(warrior.x, to, dt), dt);
    }

    /// The warrior steps in for the sword and back out for everything else.
    fn close_in(&self, blow: Blow, b: f32, dt: f32, mage: &Mage, warrior: &mut Warrior, span: (f32, f32)) {
        let gap = (warrior_center(warrior) - mage_center(mage)) * self.side;
        let stance = gap.clamp(STANCE.0, STANCE.1);
        let want = match blow {
            Blow::Cut if b < HIT_AT => CUT_GAP,
            Blow::Thrust if b < HIT_AT - SWORD_LEAD => THRUST_GAP,
            Blow::Thrust if b < HIT_AT => CUT_GAP,
            Blow::Gust | Blow::Cube | Blow::Arrow if b < HIT_AT => stance,
            // The frost pushes him back.
            Blow::Gust if b < GUST.1 => {
                let push = self.side * GUST_PUSH / (GUST.1 - HIT_AT) * dt;
                warrior.x = within(warrior.x + push, span, Who::Warrior);
                return;
            }
            // Before the ice closes around him.
            Blow::Shell if b < SHELL.0 - SHELL_GROWS_S => stance,
            _ => return,
        };
        let to = mage_center(mage) + self.side * want - width(Who::Warrior) / 2.0;
        warrior.shift(dash(warrior.x, within(to, span, Who::Warrior), dt), dt);
    }

    /// How both stand `b` seconds into `blow`.
    fn pose(&self, blow: Blow, b: f32, last: bool, mage: &mut Mage, warrior: &mut Warrior) {
        use mage::Act;
        let (act, t) = match blow {
            Blow::Cube if b < CUBE_AT - mage::THROW => (Act::Charge, b * mage::CHARGE / (CUBE_AT - mage::THROW)),
            Blow::Cube if b < CUBE_AT => (Act::Throw, b - CUBE_AT + mage::THROW),
            Blow::Cube if b < CUBE_AT + mage::RECOVER => (Act::Recover, b - CUBE_AT),
            Blow::Gust if b < GUST.0 => (Act::Summon, b),
            // His hand out in front while the frost blows.
            Blow::Gust if b < GUST.1 => (Act::Recover, 0.0),
            Blow::Gust if b < GUST.1 + mage::RECOVER => (Act::Recover, b - GUST.1),
            Blow::Shell if b < SHELL.1 => (Act::Summon, b),
            _ if blow.by() == Who::Warrior && (HIT_AT..HIT_AT + REEL_S).contains(&b) => (Act::Stagger, b - HIT_AT),
            _ => (Act::Duel, b),
        };
        mage.pose(act, t);
        warrior.pose(warrior::Act::Fight);
        let closes = ((b - SHELL.0 + SHELL_GROWS_S) / SHELL_GROWS_S).clamp(0.0, 1.0);
        warrior.shell = if blow == Blow::Shell && b < SHELL.1 && !(last && b >= HIT_AT) { closes } else { 0.0 };
    }

    /// What leaves a hand: the cube, the frost, the arrow, the blade.
    #[allow(clippy::too_many_arguments)]
    fn launch(
        &mut self,
        blow: Blow,
        b: f32,
        passed: impl Fn(f32) -> bool,
        mage: &mut Mage,
        warrior: &mut Warrior,
        surface: impl Fn(f32) -> f32,
        rng: &mut Rng,
    ) {
        let (mc, wc) = (mage_center(mage), warrior_center(warrior));
        let (mfeet, wfeet) = (surface(mc), surface(wc));
        match blow {
            Blow::Cube if passed(CUBE_AT) => {
                let (x, y) = mage.hand(mfeet);
                self.cube = Some(Cube::aimed(x, y - 4.0, wc, wfeet - 9.0, HIT_AT - CUBE_AT, 130.0));
            }
            Blow::Gust if (GUST.0..GUST.1).contains(&b) => {
                let (x, y) = mage.hand(mfeet);
                for i in 0..8 {
                    let (far, life) = (rng.range(0.8, 1.5), rng.range(0.25, 0.4));
                    let (vx, vy) = ((wc - x) * far / life, (wfeet - 8.0 - y) / life + rng.range(-34.0, 34.0));
                    let at = y + rng.range(-2.0, 2.0);
                    let frost = Particle::new(Kind::Spark, x, at, vx, vy, life, ICE[i % 4]);
                    self.bits.push(if i < 4 { frost.big() } else { frost });
                }
            }
            // The ice comes up out of the snow around him.
            Blow::Shell if b < SHELL.0 && b >= SHELL.0 - SHELL_GROWS_S => {
                for i in 0..2 {
                    let x = wc + rng.range(-10.0, 10.0);
                    self.bits.push(shard(x, surface(x) - 1.0, rng, 30.0, ICE[i]));
                }
            }
            // It breaks and lets him go.
            Blow::Shell if passed(SHELL.1) => self.burst(wc, wfeet - 8.0, 10, 45.0, &ICE, rng),
            Blow::Arrow if passed(BOW_AT) => warrior.shoot(mc),
            Blow::Arrow if passed(ARROW_AT) => {
                let x = wc - self.side * (width(Who::Warrior) / 2.0 + 2.0);
                self.arrow = Some(Arrow::new((x, wfeet - warrior::BOW_HAND), (mc, mfeet - 11.0)));
            }
            Blow::Cut if passed(HIT_AT - SWORD_LEAD) => warrior.swing(),
            Blow::Thrust if passed(HIT_AT - SWORD_LEAD) => warrior.thrust(),
            _ => {}
        }
    }

    /// The blow lands.
    fn hit(
        &mut self,
        blow: Blow,
        last: bool,
        mage: &mut Mage,
        warrior: &mut Warrior,
        surface: impl Fn(f32) -> f32,
        rng: &mut Rng,
    ) {
        (self.cube, self.arrow) = (None, None);
        let (mc, wc) = (mage_center(mage), warrior_center(warrior));
        let (at, colors) = match blow.by() {
            Who::Mage => ((wc, surface(wc) - 9.0), &ICE),
            Who::Warrior => ((mc + self.side * 5.0, surface(mc) - 11.0), &FIRE),
        };
        match blow {
            Blow::Cube => warrior.x += self.side * PUSH,
            Blow::Arrow | Blow::Cut | Blow::Thrust => mage.x -= self.side * PUSH,
            Blow::Gust | Blow::Shell => {}
        }
        let (n, speed) = if last { (26, 90.0) } else { (9, 50.0) };
        if last {
            self.flash = Some(Flash::new(at.0, at.1, 11.0));
            if blow == Blow::Cut {
                warrior.finish(mc);
            }
        }
        // A shell only cracks: its ice breaks when it lets him go.
        if last || blow != Blow::Shell {
            self.burst(at.0, at.1, n, speed, colors, rng);
        }
    }

    fn burst(&mut self, x: f32, y: f32, n: usize, speed: f32, colors: &[Rgba; 4], rng: &mut Rng) {
        for i in 0..n {
            self.bits.push(shard(x, y, rng, speed, colors[i % 4]));
        }
    }

    /// The last blow: the loser leaves the ground, away from the winner and
    /// never past the edges of the stage.
    fn knock(&mut self, winner: Who, mage: &mut Mage, warrior: &mut Warrior, span: (f32, f32)) {
        let (who, from, away) = match winner {
            Who::Mage => (Who::Warrior, warrior.x, self.side),
            Who::Warrior => (Who::Mage, mage.x, -self.side),
        };
        let to = within(from + away * self.throw, span, who);
        // Already past an edge, he at least never flies toward the winner.
        let to = if (to - from) * away < 0.0 { from } else { to };
        if who == Who::Warrior {
            warrior.warmth = (warrior.warmth - COST).max(WARMTH_FLOOR.min(warrior.warmth));
            warrior.shell = 0.0;
        }
        self.thrown = Some(Thrown { who, from, to, t: 0.0 });
    }

    /// The loser flies, lies there and gets up; the winner shakes his weapon.
    fn fly(
        &mut self,
        dt: f32,
        mage: &mut Mage,
        warrior: &mut Warrior,
        surface: impl Fn(f32) -> f32,
        rng: &mut Rng,
    ) {
        let Some(l) = &mut self.thrown else { return };
        let before = l.t;
        l.t += dt;
        let (t, who) = (l.t, l.who);
        let x = l.from + (l.to - l.from) * (t / KNOCKBACK_S).min(1.0);
        let gloats = t > REEL_S;
        match who {
            Who::Mage => {
                mage.x = x;
                mage.pose(mage::Act::Knockback, t);
                warrior.pose(if gloats { warrior::Act::Anger } else { warrior::Act::Fight });
            }
            Who::Warrior => {
                warrior.x = x;
                warrior.pose(warrior::Act::Knockback);
                warrior.t = t;
                let act = if gloats { mage::Act::Anger } else { mage::Act::Duel };
                mage.pose(act, t);
            }
        }
        if before < KNOCKBACK_S && t >= KNOCKBACK_S {
            let x = x + width(who) / 2.0;
            let y = surface(x) - 1.0;
            for i in 0..14 {
                self.bits.push(shard(x + rng.range(-8.0, 8.0), y, rng, 45.0, ICE[i % 2]));
            }
        }
    }
}

/// A bit thrown up at up to `speed` px/s. It lies on the snow for a moment
/// and is gone: drawn, never laid.
fn shard(x: f32, y: f32, rng: &mut Rng, speed: f32, color: Rgba) -> Particle {
    let (vx, vy) = (rng.range(-speed, speed), rng.range(-1.3 * speed, -0.2 * speed));
    Particle::new(Kind::Shard, x, y, vx, vy, rng.range(0.4, 0.9), color)
}

/// The mark of anger over a head whose top is at (`x`, `y`): a red burst that
/// throbs (`t` seconds into the anger).
pub fn draw_anger(c: &mut Canvas, x: i32, y: i32, t: f32) {
    const MARK: [&[&str]; 2] = [&["R.R", ".R.", "R.R"], &["R...R", ".R.R.", ".....", ".R.R.", "R...R"]];
    let big = (t * 6.0) as i32 % 2;
    c.sprite(MARK[big as usize], &[('R', hex(0xff4a3a))], x - 1 - big, y - 1 - big, false);
}
