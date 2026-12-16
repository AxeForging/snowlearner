//! The duel (#495): the warrior and the frost mage fight when they meet.
//! Two or three exchanges of blows drawn at random, each ending with one of
//! them knocked down for a moment (#599); one winner drawn 50/50, and a last
//! blow that throws the loser far away. Then they part, and a truce follows
//! in which their anger builds, with time and each time they meet, until it is
//! full and the next meeting is a duel again (#600). Only a show: it moves
//! no snow, puts out no campfire and stops no timer of the mage's. The rules,
//! the draws and the poses live here; the scene says when the two are free
//! and steps it.

use super::arrow::Arrow;
use super::fire::Flash;
use super::hand::Who;
use super::ice::{Cube, Kind, Particle};
use super::mage::{self, Mage};
use super::rng::Rng;
use super::warrior::{self, Warrior};
use crate::lang::{Lines, Native};
use crate::render::canvas::{Canvas, Rgba, hex};

// Distances, lengths, truce and cost below are design judgment from the
// project's game-designer, with no source behind them (#495); so are the
// exchanges, the knockdown, the parting, the 20 s cap and the longer truce
// that keeps an hour to a minute of fighting (#599); so are the anger's fill,
// its step per meeting, its floor, the meter and the mark (#600).

/// They fight, or show their anger, with their centers this close (px).
pub const REACH: f32 = 60.0;
/// Once this far apart (px), the next time they come close is a new meeting.
const APART: f32 = 80.0;
/// The wait for the first duel after the app starts (s).
const FIRST_S: (f32, f32) = (2.0 * 60.0, 4.0 * 60.0);
/// After a duel the anger starts empty and fills in this long with no
/// meeting (s); each angry meeting adds `MEETING`. Full, the next meeting
/// where both are free is a duel (#600).
const FILL_S: f32 = 25.0 * 60.0;
/// Design judgment (#609, game-designer): small enough that the time sets the
/// pace, so the meter lights its 4th segment no sooner than 70% of `FLOOR_S`
/// on the mean even on 480x270, where they meet about 80 times an hour; a
/// truce's meetings add only about 0.03. The same on every screen width.
const MEETING: f32 = 0.0015;
/// No duel sooner than this after the previous one (s), however angry they
/// are. A duel lasts up to `LONGEST_S`, so an hour holds no more than three
/// (#599): never more than a minute of fighting an hour. #600 asked for 8 min;
/// with duels of 17 s that let 4 an hour through, over the minute.
const FLOOR_S: f32 = 20.0 * 60.0;
/// Until the floor is over and the anger full, it shows at most this: the
/// meter one segment short of full, so a full meter always means the next
/// free meeting is a duel (#609: the anger now fills after the floor).
const ALMOST: f32 = 0.8;
/// No duel for this long after a lesson (s).
const LESSON_CALM_S: f32 = 60.0;
/// The warrior fights only this warm or warmer.
pub const MIN_WARMTH: f32 = 0.6;
/// Losing costs him this much warmth, as a cube does, and neither that nor
/// the cold during a duel takes him below `WARMTH_FLOOR`.
const COST: f32 = 0.1;
pub const WARMTH_FLOOR: f32 = 0.25;

/// Exchanges in a duel, and blows in each: the last blow of an exchange knocks
/// one of them down (#599). Then one more blow, the winner's, throws the loser.
const EXCHANGES: (u32, u32) = (2, 3);
const EXCHANGE_BLOWS: (u32, u32) = (2, 3);
/// Blows before the last one, at most: three exchanges of three would pass
/// `LONGEST_S`, so the longest exchanges give one up.
const MOST_BLOWS: u32 = 7;
/// No duel lasts longer (s): the longest draw ends at 19.75 s.
pub const LONGEST_S: f32 = 20.0;
/// They turn to each other and shake their weapons for this long (s)…
const OPENING_S: f32 = 1.2;
/// …then a blow starts every `BLOW_S` and lands `HIT_AT` into it.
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
/// The duel's throw: over and over (six quarter turns) and flat on his back.
/// Its `reach` is drawn for each fight from `KNOCKBACK`.
const KNOCKBACK_THROW: Throw =
    Throw { reach: KNOCKBACK.0, rise: KNOCKBACK_RISE, flight: KNOCKBACK_S, spin: 6, lie: LIE_S, down: DOWN_S };

/// A knockdown (#599): pushed this far back (px), in the air this long (s),
/// two quarter turns onto his back; flat on the snow `lie`, up at `down`.
const KNOCKDOWN_PUSH: f32 = 16.0;
const KNOCKDOWN_FLIGHT_S: f32 = 0.35;
const KNOCKDOWN_LIE_S: f32 = 1.2;
const KNOCKDOWN_DOWN_S: f32 = 1.5;
pub const KNOCKDOWN: Throw =
    Throw::falling(KNOCKDOWN_PUSH, KNOCKDOWN_FLIGHT_S, mage::GRAVITY, 2, KNOCKDOWN_LIE_S, KNOCKDOWN_DOWN_S);
/// Once he is up they take their stance again, away from the edges (s).
const REGROUP_S: f32 = 0.5;
/// After a duel the warrior walks this far (px) from the mage, who turns his back.
const PARTING: f32 = 100.0;

/// How long they stop to show their anger (s).
const ANGER_S: f32 = 1.6;
/// The meter over their heads in the angry stop: this many segments, each
/// `SEGMENT_W` x `SEGMENT_H` px, lit in `METER_LIT` as far as the anger goes.
const SEGMENTS: usize = 5;
const SEGMENT_W: i32 = 3;
const SEGMENT_H: i32 = 2;
#[cfg(test)]
const SEGMENT_PX: usize = (SEGMENT_W * SEGMENT_H) as usize;
/// Px from the top of the taller head to the bottom of the meter.
const METER_ABOVE: i32 = 4;
const METER_LIT: Rgba = hex(0xff4a3a);
const METER_DARK: Rgba = hex(0x5a5a78);
const METER_FRAME: Rgba = hex(0x1b1942);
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

/// A throw through the air (#495, #598), shared by the duel's last blow and
/// the spells that hit the frost mage: how far and how high he flies, how
/// long he is in the air, how he turns on the way, and how long he stays down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Throw {
    /// Sideways (px); 0 throws him straight up.
    pub reach: f32,
    /// Above the straight line from where he leaves to where he lands (px).
    pub rise: f32,
    /// In the air (s).
    pub flight: f32,
    /// Quarter turns backward in the air: 0 keeps him on his feet; 2 and 6
    /// land him flat on his back.
    pub spin: u8,
    /// From the landing, flat on the snow this long (s)…
    pub lie: f32,
    /// …and down this long before he is on his feet and the throw is over (s).
    pub down: f32,
}

impl Throw {
    /// A throw whose arc falls under `gravity` (px/s²): its rise follows from
    /// the time in the air, as for anything thrown up.
    pub const fn falling(reach: f32, flight: f32, gravity: f32, spin: u8, lie: f32, down: f32) -> Throw {
        Throw { reach, rise: gravity * flight * flight / 8.0, flight, spin, lie, down }
    }

    /// The same throw with no sideways reach: straight up and down.
    pub const fn straight_up(self) -> Throw {
        Throw { reach: 0.0, ..self }
    }

    /// Quarter turns backward `t` seconds into it: over in the air, flat on
    /// his back while he lies, then None once he is up.
    pub fn turns(&self, t: f32) -> Option<u8> {
        if t < self.flight {
            let spin = (f32::from(self.spin) - 0.01).max(0.0);
            Some((t / self.flight * spin) as u8 % 4)
        } else {
            (t < self.flight + self.lie).then_some(1)
        }
    }

    /// On his feet again, `t` seconds into it.
    pub fn over(&self, t: f32) -> bool {
        t >= self.flight + self.down
    }

    /// The whole of it, from the blow to on his feet (s).
    pub fn length(&self) -> f32 {
        self.flight + self.down
    }

    /// The fastest he goes sideways (px/s).
    pub fn speed(&self) -> f32 {
        self.reach / self.flight
    }
}

/// A throw from one place to another: the left edges of whoever flies, where
/// the blow reached him and where he lands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thrown {
    pub throw: Throw,
    pub from: f32,
    pub to: f32,
}

impl Thrown {
    /// His left edge `t` seconds into it.
    pub fn x(&self, t: f32) -> f32 {
        self.from + (self.to - self.from) * (t / self.throw.flight).min(1.0)
    }

    /// Where his feet are `t` seconds into it, `half` his width: None once he
    /// is on the snow. The arc goes from the snow where he left to the snow
    /// where he lands, never under the snow below him.
    pub fn feet(&self, t: f32, half: f32, surface: impl Fn(f32) -> f32) -> Option<f32> {
        if t >= self.throw.flight {
            return None;
        }
        let k = t / self.throw.flight;
        let (from, to) = (surface(self.from + half), surface(self.to + half));
        let y = from + (to - from) * k - self.throw.rise * 4.0 * k * (1.0 - k);
        Some(y.min(surface(self.x(t) + half)))
    }
}

/// Someone knocked down, or the loser thrown by the last blow: in the air,
/// then lying on the snow.
struct Fallen {
    who: Who,
    thrown: Thrown,
    t: f32,
    /// The last blow's throw, not a knockdown.
    last: bool,
}

/// What a blow does as it lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// It pushes, it does not fell.
    Hit,
    /// It ends an exchange: the one it lands on goes down for a moment.
    Knockdown,
    /// The last blow, the winner's: it throws the loser far away.
    Throw,
}

/// One blow of the fight, when it starts and what it does.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Beat {
    blow: Blow,
    /// Seconds after the opening.
    at: f32,
    outcome: Outcome,
}

/// The blows of each exchange (`sizes`) laid on the clock: a knockdown is
/// followed by the time down and by `REGROUP_S`; `down` says who goes down in
/// each, `roll` draws a blow by a side. The last beat is the `winner`'s throw.
fn schedule(sizes: &[u32], down: &[Who], winner: Who, mut roll: impl FnMut(Option<Who>) -> Blow) -> Vec<Beat> {
    let mut beats = Vec::new();
    let mut at = 0.0;
    for (&n, &down) in sizes.iter().zip(down) {
        for i in 0..n {
            if i + 1 < n {
                beats.push(Beat { blow: roll(None), at, outcome: Outcome::Hit });
                at += BLOW_S;
            } else {
                beats.push(Beat { blow: roll(Some(other(down))), at, outcome: Outcome::Knockdown });
                at += HIT_AT + KNOCKDOWN.length() + REGROUP_S;
            }
        }
    }
    beats.push(Beat { blow: roll(Some(winner)), at, outcome: Outcome::Throw });
    beats
}

fn other(who: Who) -> Who {
    match who {
        Who::Mage => Who::Warrior,
        Who::Warrior => Who::Mage,
    }
}

struct Fight {
    /// Drawn before the first one lands. Each side of a blow is drawn on its
    /// own, and so is who goes down in each exchange; the last is the
    /// winner's, so nothing before it says who wins.
    beats: Vec<Beat>,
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
    thrown: Option<Fallen>,
}

enum State {
    Truce,
    /// Seconds into the angry stop, and the top left corner of the meter.
    Anger(f32, (i32, i32)),
    Fight(Fight),
}

/// The rivalry of the two: the truce, the meetings and the duel going on.
pub struct Duel {
    /// Its own dice, so a scene without a duel is the scene it always was.
    rng: Rng,
    /// Seconds left before a duel may start: the first one, then `FLOOR_S`.
    truce: f32,
    /// 0 to 1: full, and the next meeting where both are free is a duel.
    anger: f32,
    /// Who won the last duel: None before the first, or if a lesson or the
    /// magic hand cut it short. Their lines depend on it.
    last: Option<Who>,
    /// Seconds left of the calm after a lesson.
    calm: f32,
    /// They have been `APART` since they last met.
    apart: bool,
    /// There has been a duel: they are angry.
    rivals: bool,
    lines: u8,
    line_t: f32,
    /// The top row of the meter in the last angry stop.
    meter_y: i32,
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
    KNOCKBACK_THROW.turns(t)
}

impl Duel {
    pub fn new(seed: u64) -> Duel {
        let mut rng = Rng::new(seed);
        let truce = rng.range(FIRST_S.0, FIRST_S.1);
        let state = State::Truce;
        Duel {
            rng,
            truce,
            anger: 1.0,
            last: None,
            calm: 0.0,
            apart: true,
            rivals: false,
            lines: 0,
            line_t: 0.0,
            meter_y: 0,
            state,
        }
    }

    /// The truce goes by, the anger builds, and the calm after a lesson goes by.
    pub fn wait(&mut self, dt: f32, practicing: bool) {
        self.truce = (self.truce - dt).max(0.0);
        if self.rivals {
            self.anger = (self.anger + dt / FILL_S).min(1.0);
        }
        self.line_t = (self.line_t - dt).max(0.0);
        self.calm = if practicing { LESSON_CALM_S } else { (self.calm - dt).max(0.0) };
    }

    /// The next meeting is a duel, or the first of a `truce` (a staged scene):
    /// then half angry, after a duel either of them won.
    pub fn stage(&mut self, truce: bool) {
        (self.calm, self.apart) = (0.0, true);
        (self.truce, self.rivals, self.lines, self.anger, self.last) = if truce {
            let last = if self.rng.chance(0.5) { Who::Mage } else { Who::Warrior };
            (FLOOR_S, true, LINES, 0.5, Some(last))
        } else {
            (0.0, false, 0, 1.0, None)
        };
    }

    /// How angry they show: up to `ALMOST` until the next free meeting is a
    /// duel, the floor over and the anger full.
    pub fn level(&self) -> f32 {
        if self.truce <= 0.0 && self.anger >= 1.0 { self.anger } else { self.anger.min(ALMOST) }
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
        if self.truce <= 0.0 && self.anger >= 1.0 {
            // Every meeting from here on, with no extra draw.
            return (fit && self.calm <= 0.0).then(|| {
                self.state = State::Fight(Fight::new(&mut self.rng));
                self.last = None;
                Meeting::Duel
            });
        }
        (self.rivals && self.apart).then(|| {
            self.apart = false;
            self.anger = (self.anger + MEETING).min(1.0);
            self.state = State::Anger(0.0, (0, 0));
            Meeting::Anger
        })
    }

    /// Whether this angry meeting has a line, and whose: one of the speaker's
    /// for having won or lost the last duel. It counts only once it shows (`spoke`).
    pub fn line(&mut self, native: Native) -> Option<(Who, &'static str)> {
        if self.lines == 0 || !self.rng.chance(LINE_ODDS) {
            return None;
        }
        let who = if self.rng.chance(0.5) { Who::Mage } else { Who::Warrior };
        let lines = match (who, self.last) {
            (Who::Mage, None) => Lines::MageRival,
            (Who::Mage, Some(Who::Mage)) => Lines::MageRivalWon,
            (Who::Mage, Some(Who::Warrior)) => Lines::MageRivalLost,
            (Who::Warrior, None) => Lines::WarriorRival,
            (Who::Warrior, Some(Who::Warrior)) => Lines::WarriorRivalWon,
            (Who::Warrior, Some(Who::Mage)) => Lines::WarriorRivalLost,
        };
        Some((who, *self.rng.pick(lines.get(native))))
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
        let level = self.level();
        match &mut self.state {
            State::Truce => None,
            State::Anger(t, at) => {
                *t += dt;
                let side = side_of(mage, warrior);
                (mage.dir, warrior.dir) = (side, -side);
                mage.pose(mage::Act::Anger, *t);
                warrior.pose(warrior::Act::Anger);
                (mage.anger, warrior.anger) = (level, level);
                let (mc, wc) = (mage_center(mage), warrior_center(warrior));
                let heads =
                    (surface(mc) - mage::HEIGHT as f32).min(surface(wc) - warrior::HEIGHT as f32).floor() as i32;
                *at = (((mc + wc) / 2.0).round() as i32 - meter_width() / 2, heads - METER_ABOVE - meter_height());
                self.meter_y = at.1;
                if *t >= ANGER_S {
                    self.stop(mage, warrior);
                }
                None
            }
            State::Fight(f) => {
                if f.over() {
                    // They part (FR4): he turns his back, the warrior walks off.
                    let side = side_of(mage, warrior);
                    self.stop(mage, warrior);
                    mage.dir = -side;
                    warrior.walk_to(within(warrior.x + side * PARTING, span, Who::Warrior));
                    return None;
                }
                let won = f.step(dt, mage, warrior, surface, span, &mut self.rng);
                self.last = won.or(self.last);
                won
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
            State::Anger(..) => {}
            State::Fight(_) => {
                self.truce = FLOOR_S;
                self.anger = 0.0;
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
            State::Fight(Fight { thrown: Some(l), .. }) if l.t < l.thrown.throw.flight => Some(l.who),
            _ => None,
        }
    }

    /// Where `who`'s feet are while he flies: None on the snow.
    pub fn feet(&self, who: Who, surface: impl Fn(f32) -> f32) -> Option<f32> {
        let State::Fight(Fight { thrown: Some(l), .. }) = &self.state else { return None };
        if l.who != who {
            return None;
        }
        l.thrown.feet(l.t, width(who) / 2.0, surface)
    }

    /// The top row of the meter while it shows, and while the line said in
    /// its stop is still up, so that line stays where it was (#615).
    pub fn meter_top(&self) -> Option<i32> {
        match self.state {
            State::Anger(_, (_, y)) => Some(y),
            _ if self.line_t > 0.0 => Some(self.meter_y),
            _ => None,
        }
    }

    /// What flies between them, over both; in the angry stop, the meter.
    pub fn draw(&self, c: &mut Canvas) {
        if let State::Anger(_, (x, y)) = self.state {
            draw_meter(c, x, y, segments(self.level()));
        }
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
        let side = |rng: &mut Rng| if rng.chance(0.5) { Who::Mage } else { Who::Warrior };
        let count = |rng: &mut Rng, (lo, hi): (u32, u32)| lo + (rng.f32() * (hi - lo + 1) as f32) as u32;
        let winner = side(rng);
        let mut sizes: Vec<u32> = (0..count(rng, EXCHANGES)).map(|_| count(rng, EXCHANGE_BLOWS)).collect();
        while sizes.iter().sum::<u32>() > MOST_BLOWS {
            let longest = (0..sizes.len()).max_by_key(|&k| sizes[k]).unwrap_or(0);
            sizes[longest] -= 1;
        }
        let down: Vec<Who> = sizes.iter().map(|_| side(rng)).collect();
        let beats = schedule(&sizes, &down, winner, |by| {
            let by = by.unwrap_or_else(|| side(rng));
            Blow::roll(by, rng)
        });
        let throw = rng.range(KNOCKBACK.0, KNOCKBACK.1);
        Fight { beats, throw, side: 0.0, t: 0.0, cube: None, arrow: None, flash: None, bits: Vec::new(), thrown: None }
    }

    /// From its first frame to the loser on his feet again (s).
    #[cfg(test)]
    fn length(&self) -> f32 {
        self.beats.last().map_or(0.0, |b| OPENING_S + b.at + HIT_AT + KNOCKBACK_THROW.length())
    }

    fn over(&self) -> bool {
        self.thrown.as_ref().is_some_and(|l| l.last && l.thrown.throw.over(l.t))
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
        if let Some(l) = &self.thrown {
            if l.last || !l.thrown.throw.over(l.t) {
                self.fly(dt, mage, warrior, surface, rng);
                return None;
            }
            // Up again where he fell.
            self.thrown = None;
        }
        (mage.dir, warrior.dir) = (self.side, -self.side);
        let t = self.t - OPENING_S;
        if t < 0.0 {
            self.open(dt, mage, warrior, span);
            return None;
        }
        let i = self.beats.iter().rposition(|b| b.at <= t).unwrap_or(0);
        let Beat { blow, at, outcome } = self.beats[i];
        let b = t - at;
        let ends = outcome != Outcome::Hit;
        if outcome == Outcome::Knockdown && b - dt >= HIT_AT {
            // Both on their feet: they take their stance again.
            self.open(dt, mage, warrior, span);
            return None;
        }
        self.pose(blow, b, ends, mage, warrior);
        self.close_in(blow, b, dt, mage, warrior, span);
        let passed = |at: f32| b >= at && b - dt < at;
        self.launch(blow, b, passed, mage, warrior, &surface, rng);
        if passed(HIT_AT) {
            self.hit(blow, outcome, mage, warrior, &surface, rng);
            match outcome {
                Outcome::Hit => {}
                Outcome::Knockdown => self.knock(blow.by(), KNOCKDOWN, false, mage, warrior, span),
                Outcome::Throw => {
                    let throw = Throw { reach: self.throw, ..KNOCKBACK_THROW };
                    self.knock(blow.by(), throw, true, mage, warrior, span);
                    return Some(blow.by());
                }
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

    /// How both stand `b` seconds into `blow`; one that `ends` fells.
    fn pose(&self, blow: Blow, b: f32, ends: bool, mage: &mut Mage, warrior: &mut Warrior) {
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
        warrior.shell = if blow == Blow::Shell && b < SHELL.1 && !(ends && b >= HIT_AT) { closes } else { 0.0 };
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
                for &color in &ICE[..2] {
                    let x = wc + rng.range(-10.0, 10.0);
                    self.bits.push(shard(x, surface(x) - 1.0, rng, 30.0, color));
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
        outcome: Outcome,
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
        let (last, ends) = (outcome == Outcome::Throw, outcome != Outcome::Hit);
        match blow {
            // A blow that fells pushes him by its throw.
            _ if ends => {}
            Blow::Cube => warrior.x += self.side * PUSH,
            Blow::Arrow | Blow::Cut | Blow::Thrust => mage.x -= self.side * PUSH,
            Blow::Gust | Blow::Shell => {}
        }
        let (n, speed) = match outcome {
            Outcome::Throw => (26, 90.0),
            Outcome::Knockdown => (16, 70.0),
            Outcome::Hit => (9, 50.0),
        };
        if last {
            self.flash = Some(Flash::new(at.0, at.1, 11.0));
            if blow == Blow::Cut {
                warrior.finish(mc);
            }
        }
        // A shell only cracks: its ice breaks when it lets him go.
        if ends || blow != Blow::Shell {
            self.burst(at.0, at.1, n, speed, colors, rng);
        }
    }

    fn burst(&mut self, x: f32, y: f32, n: usize, speed: f32, colors: &[Rgba; 4], rng: &mut Rng) {
        for i in 0..n {
            self.bits.push(shard(x, y, rng, speed, colors[i % 4]));
        }
    }

    /// A blow that fells: the one it lands on leaves the ground, away from
    /// `by` and never past the edges of the stage. Only the `last` one, the
    /// throw of the loser, costs the warrior warmth.
    #[allow(clippy::too_many_arguments)]
    fn knock(&mut self, by: Who, throw: Throw, last: bool, mage: &mut Mage, warrior: &mut Warrior, span: (f32, f32)) {
        let (who, from, away) = match by {
            Who::Mage => (Who::Warrior, warrior.x, self.side),
            Who::Warrior => (Who::Mage, mage.x, -self.side),
        };
        let to = within(from + away * throw.reach, span, who);
        // Already past an edge, he at least never flies toward the other.
        let to = if (to - from) * away < 0.0 { from } else { to };
        if who == Who::Warrior {
            if last {
                warrior.warmth = (warrior.warmth - COST).max(WARMTH_FLOOR.min(warrior.warmth));
            }
            warrior.shell = 0.0;
        }
        self.thrown = Some(Fallen { who, thrown: Thrown { throw, from, to }, t: 0.0, last });
    }

    /// Whoever fell flies, lies there and gets up; the other shakes his weapon.
    fn fly(&mut self, dt: f32, mage: &mut Mage, warrior: &mut Warrior, surface: impl Fn(f32) -> f32, rng: &mut Rng) {
        let Some(l) = &mut self.thrown else { return };
        let before = l.t;
        l.t += dt;
        let (t, who, flight) = (l.t, l.who, l.thrown.throw.flight);
        let x = l.thrown.x(t);
        let gloats = t > REEL_S;
        let (mage_act, warrior_act) = if l.last {
            (mage::Act::Knockback, warrior::Act::Knockback)
        } else {
            (mage::Act::Knockdown, warrior::Act::Knockdown)
        };
        let shards = if l.last { 14 } else { 6 };
        match who {
            Who::Mage => {
                mage.x = x;
                mage.pose(mage_act, t);
                warrior.pose(if gloats { warrior::Act::Anger } else { warrior::Act::Fight });
            }
            Who::Warrior => {
                warrior.x = x;
                warrior.pose(warrior_act);
                warrior.t = t;
                let act = if gloats { mage::Act::Anger } else { mage::Act::Duel };
                mage.pose(act, t);
            }
        }
        if before < flight && t >= flight {
            let x = x + width(who) / 2.0;
            let y = surface(x) - 1.0;
            for i in 0..shards {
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

/// Segments of the meter lit at `level`: any anger lights one, full lights all.
fn segments(level: f32) -> usize {
    ((level * SEGMENTS as f32 - 1e-3).ceil().max(0.0) as usize).min(SEGMENTS)
}

fn meter_width() -> i32 {
    SEGMENTS as i32 * (SEGMENT_W + 1) + 1
}

fn meter_height() -> i32 {
    SEGMENT_H + 2
}

/// The anger meter with its top left at (`x`, `y`): `lit` of `SEGMENTS`
/// segments in a dark frame, all opaque.
fn draw_meter(c: &mut Canvas, x: i32, y: i32, lit: usize) {
    c.rect(x, y, meter_width(), meter_height(), METER_FRAME);
    for k in 0..SEGMENTS {
        let color = if k < lit { METER_LIT } else { METER_DARK };
        c.rect(x + 1 + k as i32 * (SEGMENT_W + 1), y + 1, SEGMENT_W, SEGMENT_H, color);
    }
}

/// The mark of anger over a head whose top is at (`x`, `y`): a red burst that
/// throbs (`t` seconds into the anger), in three sizes as `level` goes from
/// 0 to 1 (#600).
pub fn draw_anger(c: &mut Canvas, x: i32, y: i32, t: f32, level: f32) {
    const MARK: [&[&str]; 4] = [
        &["R.R", ".R.", "R.R"],
        &["R...R", ".R.R.", ".....", ".R.R.", "R...R"],
        &["R.....R", ".R...R.", "..R.R..", ".......", "..R.R..", ".R...R.", "R.....R"],
        &[
            "R.......R",
            ".R.....R.",
            "..R...R..",
            "...R.R...",
            ".........",
            "...R.R...",
            "..R...R..",
            ".R.....R.",
            "R.......R",
        ],
    ];
    let size = ((level * 3.0) as i32).clamp(0, 2) + (t * 6.0) as i32 % 2;
    c.sprite(MARK[size as usize], &[('R', METER_LIT)], x - 1 - size, y - 1 - size, false);
}

#[cfg(test)]
mod tests {
    use super::super::{Aim, Fire, Scene, Sound, mobs, owl, slide};
    use super::*;
    use crate::config::level::Commitment;

    const DT: f32 = 1.0 / 30.0;
    /// Longer than any duel.
    const ALL_OF_IT_S: f32 = LONGEST_S + 1.0;
    /// After a duel they do not meet again for this long at least (s): "the next few seconds".
    const MEET_AGAIN_S: f32 = 6.0;
    /// Seconds of fighting an hour, at most (#599).
    const FIGHT_BUDGET_S: f32 = 60.0;
    const LEVELS: [Commitment; 4] =
        [Commitment::Chill, Commitment::Steady, Commitment::Committed, Commitment::Relentless];

    /// The two free to fight `gap` px apart around `middle`, the next duel due,
    /// with nothing else about to happen on a `w` px wide scene.
    fn face_to_face(seed: u64, w: i32, middle: f32, gap: f32) -> Scene {
        let mut s = Scene::new(w, 270, seed, Commitment::Steady.pace(), true);
        (s.next_throw, s.next_summon, s.next_icicles) = (f32::MAX, f32::MAX, f32::MAX);
        (s.next_mobs, s.next_owl, s.next_tip) = (f32::MAX, f32::MAX, f32::MAX);
        s.mage.x = middle - gap / 2.0 - width(Who::Mage) / 2.0;
        s.warrior.x = middle + gap / 2.0 - width(Who::Warrior) / 2.0;
        s.duel.stage(false);
        s
    }

    fn ready(seed: u64) -> Scene {
        face_to_face(seed, 480, 240.0, 50.0)
    }

    /// The frames of the duel that is due, from its start to its end.
    fn fight(s: &mut Scene, mut each: impl FnMut(&Scene)) {
        s.step(DT);
        assert!(s.duel.fighting(), "it starts at once");
        for _ in 0..(ALL_OF_IT_S / DT) as i32 {
            each(s);
            s.step(DT);
            if !s.duel.on() {
                return;
            }
        }
        panic!("still fighting after {ALL_OF_IT_S} s");
    }

    fn on_the_snow(s: &Scene) -> bool {
        [Who::Mage, Who::Warrior].into_iter().all(|who| s.duel.feet(who, |x| s.feet_y(x)).is_none())
    }

    #[test]
    fn each_side_wins_about_half_and_every_blow_shows_up() {
        let (mut wins, mut first_is_winner, mut longest) = (0, 0, 0.0f32);
        let mut seen = Vec::new();
        let n = 4000;
        for seed in 0..n {
            let mut duel = Duel::new(seed);
            let f = Fight::new(&mut duel.rng);
            let downs = f.beats.iter().filter(|b| b.outcome == Outcome::Knockdown).count();
            assert!((2..=3).contains(&downs), "{downs} knockdowns");
            assert!((5..=MOST_BLOWS as usize + 1).contains(&f.beats.len()), "{} blows", f.beats.len());
            let last = f.beats[f.beats.len() - 1];
            assert_eq!(last.outcome, Outcome::Throw, "only the last one throws");
            let winner = last.blow.by();
            wins += u32::from(winner == Who::Warrior);
            first_is_winner += u32::from(f.beats[0].blow.by() == winner);
            seen.extend(f.beats.iter().map(|b| b.blow).filter(|b| !seen.contains(b)).collect::<Vec<_>>());
            seen.dedup();
            longest = longest.max(f.length());
        }
        let share = |k: u32| k as f32 / n as f32;
        assert!((0.45..=0.55).contains(&share(wins)), "the warrior won {:.3}", share(wins));
        let tells = share(first_is_winner);
        assert!((0.45..=0.55).contains(&tells), "the first blow is the winner's {tells:.3} of the time");
        assert!(Blow::ALL.iter().all(|b| seen.contains(b)), "only {seen:?}");
        assert!(longest <= LONGEST_S, "a draw of {longest} s");
    }

    /// The same through the scene: every duel that starts has one winner.
    #[test]
    fn in_the_scene_every_duel_has_one_winner_and_both_sides_win() {
        let mut tally = super::super::Tally::default();
        for seed in 0..60 {
            let mut s = ready(seed);
            for _ in 0..(ALL_OF_IT_S / DT) as i32 {
                s.step(DT);
            }
            assert!(!s.duel.fighting(), "seed {seed}: over within {ALL_OF_IT_S} s");
            tally.duels += s.tally.duels;
            tally.warrior_wins += s.tally.warrior_wins;
            tally.mage_wins += s.tally.mage_wins;
        }
        assert_eq!(tally.duels, 60);
        assert_eq!(tally.warrior_wins + tally.mage_wins, 60);
        assert!(tally.warrior_wins >= 18 && tally.mage_wins >= 18, "{tally}");
    }

    /// Someone knocked down in the middle of a duel (#599).
    struct Down {
        who: Who,
        /// When it began, seconds into the duel.
        at: f32,
        /// His left edge before the blow, and where he landed.
        from: f32,
        landed: Option<f32>,
        /// The center of the other one as he went down.
        other: f32,
        /// On the snow before he was up again (s).
        lying: f32,
    }

    /// What a duel showed, frame by frame.
    struct Watched {
        downs: Vec<Down>,
        winner: Who,
        /// When the last blow landed, and when it was over (s into the duel).
        last_blow: f32,
        length: f32,
    }

    fn knocked_down(s: &Scene, who: Who) -> bool {
        match who {
            Who::Mage => s.mage.act == mage::Act::Knockdown,
            Who::Warrior => s.warrior.act == warrior::Act::Knockdown,
        }
    }

    /// Watches the duel that is due from its first frame to its last.
    fn watch(s: &mut Scene) -> Watched {
        s.step(DT);
        assert!(s.duel.fighting(), "it starts at once");
        let (mut t, mut downs, mut winner, mut last_blow) = (DT, Vec::<Down>::new(), None, 0.0);
        let x_of = |s: &Scene, who| if who == Who::Mage { s.mage.x } else { s.warrior.x };
        let center = |s: &Scene, who| x_of(s, who) + width(who) / 2.0;
        while t < 30.0 {
            let before = [x_of(s, Who::Mage), x_of(s, Who::Warrior)];
            let was = [knocked_down(s, Who::Mage), knocked_down(s, Who::Warrior)];
            let wins = (s.tally.mage_wins, s.tally.warrior_wins);
            s.step(DT);
            t += DT;
            for (k, who) in [Who::Mage, Who::Warrior].into_iter().enumerate() {
                if !knocked_down(s, who) {
                    continue;
                }
                if !was[k] {
                    let other = center(s, if who == Who::Mage { Who::Warrior } else { Who::Mage });
                    downs.push(Down { who, at: t, from: before[k], landed: None, other, lying: 0.0 });
                }
                let d = downs.iter_mut().rev().find(|d| d.who == who).unwrap();
                if s.duel.feet(who, |x| s.feet_y(x)).is_none() {
                    d.lying += DT;
                    let x = x_of(s, who);
                    let landed = *d.landed.get_or_insert(x);
                    assert_eq!(x, landed, "{who:?} gets up where he fell");
                }
            }
            if (s.tally.mage_wins, s.tally.warrior_wins) != wins {
                winner = Some(if s.tally.mage_wins > wins.0 { Who::Mage } else { Who::Warrior });
                last_blow = t;
            }
            if !s.duel.on() {
                return Watched { downs, winner: winner.expect("a winner"), last_blow, length: t };
            }
        }
        panic!("still fighting after 30 s");
    }

    /// FR1, FR3: two or three knockdowns, then the last blow; either side goes
    /// down, and who goes down says nothing of who wins.
    #[test]
    fn every_duel_has_two_or_three_knockdowns_before_the_last_blow_and_they_tell_nothing() {
        let (mut by_side, mut loser_downs, mut all_downs, mut warrior_wins) = ([0; 2], 0, 0, 0);
        let n = 200;
        for seed in 0..n {
            let w = watch(&mut ready(seed));
            assert!((2..=3).contains(&w.downs.len()), "seed {seed}: {} knockdowns", w.downs.len());
            assert!(w.downs.iter().all(|d| d.at < w.last_blow), "seed {seed}: all before the last blow");
            for d in &w.downs {
                by_side[usize::from(d.who == Who::Warrior)] += 1;
                loser_downs += u32::from(d.who != w.winner);
            }
            all_downs += w.downs.len() as u32;
            warrior_wins += u32::from(w.winner == Who::Warrior);
        }
        assert!(by_side.iter().all(|&k| k > n / 2), "both go down: {by_side:?}");
        let tells = loser_downs as f32 / all_downs as f32;
        assert!((0.43..=0.57).contains(&tells), "the loser took {tells:.3} of the knockdowns");
        let share = warrior_wins as f32 / n as f32;
        assert!((0.4..=0.6).contains(&share), "the warrior won {share:.3}");
    }

    /// FR2: about 16 px back, away from the other, down about a second and a
    /// half, and up again where he fell.
    #[test]
    fn a_knockdown_pushes_him_back_and_he_lies_a_moment_where_he_fell() {
        let mut seen = 0;
        for seed in 0..60 {
            let mut s = ready(seed);
            let (lo, hi) = s.stage_span();
            for d in watch(&mut s).downs {
                seen += 1;
                let landed = d.landed.expect("he lands");
                let near_edge = landed < lo + 8.0 || landed > hi - width(d.who) - 8.0;
                let went = (landed - d.from).abs();
                assert!(near_edge || (13.0..=19.0).contains(&went), "seed {seed}: pushed {went} px");
                let away = |x: f32| (x + width(d.who) / 2.0 - d.other).abs();
                assert!(away(landed) >= away(d.from), "seed {seed}: away from the other one");
                assert!((1.2..=1.6).contains(&d.lying), "seed {seed}: down {} s", d.lying);
            }
        }
        assert!(seen >= 120, "{seen} knockdowns");
    }

    /// Two or three exchanges, the throw and the time down all fit in 20 s.
    #[test]
    fn a_duel_never_lasts_more_than_20_s() {
        let mut longest = 0.0f32;
        for seed in 0..400 {
            longest = longest.max(watch(&mut ready(seed)).length);
        }
        assert!(longest <= LONGEST_S && LONGEST_S <= 20.0, "{longest} s");
        assert!(longest > 15.0, "the longest draws come close: {longest} s");
    }

    /// FR4: the frost mage turns his back and the warrior walks about 100 px
    /// the other way, so they do not run into each other again at once.
    #[test]
    fn after_a_duel_they_part_and_do_not_meet_again_in_the_next_seconds() {
        for (w, middle) in [(480, 240.0), (480, 60.0), (480, 420.0), (960, 480.0)] {
            for seed in 0..30 {
                let mut s = face_to_face(seed, w, middle, 50.0);
                watch(&mut s);
                let (lo, hi) = s.stage_span();
                let side = side_of(&s.mage, &s.warrior);
                assert_eq!(s.mage.dir, -side, "seed {seed} at {middle}: the mage turns his back");
                let start = s.warrior.x;
                let goal = within(start + side * PARTING, (lo, hi), Who::Warrior);
                let wanted = (goal - start) * side;
                let mut there = None;
                for i in 0..(40.0 / DT) as i32 {
                    s.step(DT);
                    let after = i as f32 * DT;
                    let gap = (warrior_center(&s.warrior) - mage_center(&s.mage)).abs();
                    if after < MEET_AGAIN_S {
                        assert!(gap > REACH, "seed {seed} at {middle}: they meet again {after:.1} s after");
                        assert!(!s.duel.on(), "seed {seed} at {middle}: no anger at once");
                    }
                    let went = (s.warrior.x - start) * side;
                    if there.is_none() {
                        assert!(went >= -0.5, "seed {seed} at {middle}: he never walks back toward the mage");
                        there = (went >= wanted - 1.5).then_some(after);
                    }
                }
                assert!(there.is_some(), "seed {seed} at {middle}: he walks the {wanted} px away");
            }
        }
    }

    #[test]
    fn the_loser_is_thrown_away_from_the_winner_and_lands_on_the_row() {
        // In the middle, at both edges, by the edge between two monitors, and
        // on a monitor that is not the primary (#604): the row bounds it.
        for (w, primary, middle) in [
            (480, 0, 240.0),
            (480, 0, 45.0),
            (480, 0, 440.0),
            (960, 0, 470.0),
            (960, 1, 490.0),
            (960, 0, 720.0),
            (960, 1, 900.0),
            (240, 0, 60.0),
        ] {
            for seed in 0..40 {
                let mut s = face_to_face(seed, w, middle, 50.0);
                if w == 960 {
                    s.set_monitors(&[(0, 480), (480, 480)], primary);
                }
                s.duel.stage(false);
                let (lo, hi) = (0.0, w as f32);
                let (mut hit_at, mut from, mut high, mut down) = (None, 0.0, 0.0f32, 0.0);
                let x_of = |s: &Scene, who| if who == Who::Mage { s.mage.x } else { s.warrior.x };
                for frame in 1..(ALL_OF_IT_S / DT) as i32 {
                    let before = (s.mage.x, s.warrior.x);
                    s.step(DT);
                    assert_eq!(s.tally.duels, 1, "it starts at once");
                    for who in [Who::Mage, Who::Warrior] {
                        let x = x_of(&s, who);
                        assert!((lo..=hi - width(who)).contains(&x), "{who:?} at {x} on a stage {lo}..{hi}");
                    }
                    if !s.duel.on() {
                        break;
                    }
                    let State::Fight(f) = &s.duel.state else { unreachable!() };
                    let Some(l) = f.thrown.as_ref().filter(|l| l.last) else { continue };
                    if hit_at.is_none() {
                        hit_at = Some((frame as f32 * DT, l.who));
                        from = if l.who == Who::Mage { before.0 } else { before.1 };
                    }
                    match s.duel.feet(l.who, |x| s.feet_y(x)) {
                        Some(y) => high = high.max(s.feet_y(x_of(&s, l.who) + width(l.who) / 2.0) - y),
                        None => down += DT,
                    }
                }
                let (hit_at, loser) = hit_at.expect("a last blow");
                assert!(hit_at <= LONGEST_S - KNOCKBACK_THROW.length(), "{hit_at} s of blows");
                assert!((DOWN_S - down).abs() < 0.15, "down for {down} s");
                assert!(high > 15.0, "through the air: {high} px up");
                let (x, side) = (x_of(&s, loser), if loser == Who::Warrior { 1.0 } else { -1.0 });
                let went = (x - from) * side;
                let room = if w == 240 { 40.0 } else { 60.0 - PUSH };
                assert!(
                    (room..=KNOCKBACK.1 + PUSH).contains(&went),
                    "seed {seed} at {middle} of {w}: thrown {went} px"
                );
            }
        }
    }

    /// FR3 and the truce: each of these alone keeps them from fighting.
    #[test]
    fn nothing_else_going_on_or_there_is_no_duel() {
        type Stage = (&'static str, fn(&mut Scene));
        let reasons: [Stage; 22] = [
            ("a lesson", |s| s.set_practicing(true)),
            ("the minute after one", |s| {
                s.set_practicing(true);
                s.step(DT);
                s.set_practicing(false);
                s.pyro = Default::default();
                s.warrior.bubble = None;
            }),
            ("paused", |s| s.set_paused(true)),
            ("a monster out", |s| s.add_mob(mobs::Kind::Slime, 5.0, 1.0)),
            ("a monster on its way", |s| s.add_mob(mobs::Kind::Bat, -30.0, 1.0)),
            ("the sun", |s| (s.sun_t, s.stun_t) = (5.0, 0.0)),
            ("the comet", |s| {
                s.comet();
                s.stun_t = 0.0;
            }),
            ("the mage stunned", |s| s.stun_t = 5.0),
            ("the mage held", |s| s.lift_mage = Some(super::super::hand::Lift::new(50.0))),
            ("the warrior held", |s| s.lift_warrior = Some(super::super::hand::Lift::new(50.0))),
            ("the mage skiing", |s| s.mage_run = Some(slide::Run::new(1.0, 40.0, 0.0))),
            ("the warrior skiing", |s| s.warrior_run = Some(slide::Run::new(-1.0, 40.0, 0.0))),
            ("the mage on his board", |s| {
                s.mage.board(1.0);
                s.mage_run = Some(slide::Run::new(1.0, slide::V_BOARD, 0.0));
            }),
            ("the mage throwing", |s| s.mage.start_throw(false)),
            ("the mage summoning", |s| s.mage.start_summon()),
            ("the mage reeling", |s| s.mage.stagger()),
            ("the warrior down", |s| s.warrior.tumble()),
            ("the warrior frozen", |s| s.warrior.act = warrior::Act::Frozen),
            ("the warrior at a campfire", |s| s.fires.push(Fire::new(s.warrior.x + 6.0))),
            ("the warrior cold", |s| s.warrior.warmth = MIN_WARMTH - 0.01),
            ("the truce", |s| s.duel.truce = 1.0),
            ("too far apart", |s| s.warrior.x += REACH),
        ];
        for seed in 0..5 {
            for (why, stage) in reasons {
                let mut s = ready(seed);
                stage(&mut s);
                for _ in 0..5 {
                    s.step(DT);
                }
                assert_eq!(s.tally.duels, 0, "{why}");
            }
            let mut s = ready(seed);
            s.step(DT);
            assert_eq!(s.tally.duels, 1, "with none of them they fight at once");
            assert!(s.duel.fighting());
        }
    }

    #[test]
    fn a_minute_after_a_lesson_they_may_fight_again_and_the_floor_is_20_minutes() {
        let mut s = ready(3);
        s.set_practicing(true);
        s.step(DT);
        s.set_practicing(false);
        let mut t = 0.0;
        while s.tally.duels == 0 && t < 120.0 {
            (s.mage.x, s.warrior.x) = (200.0, 240.0);
            s.warrior.warmth = 1.0;
            s.step(DT);
            t += DT;
        }
        assert!((LESSON_CALM_S - 0.1..LESSON_CALM_S + 0.2).contains(&t), "{t} s after the lesson");
        for seed in 0..300 {
            let mut d = Duel::new(seed);
            assert!((120.0..=240.0).contains(&d.truce), "the first one in {} s", d.truce);
            d.state = State::Fight(Fight::new(&mut d.rng));
            d.stop(&mut Mage::new(100.0), &mut Warrior::new(150.0));
            assert_eq!((d.truce, d.anger), (1200.0, 0.0), "after a duel");
        }
    }

    #[test]
    fn a_lesson_started_at_any_moment_ends_the_duel_in_that_frame() {
        for seed in 0..4 {
            for frames in (1..(ALL_OF_IT_S / DT) as i32).step_by(4) {
                let mut s = ready(seed);
                s.snow.dust(30.0);
                for _ in 0..frames {
                    s.step(DT);
                }
                let wins = (s.tally.warrior_wins, s.tally.mage_wins);
                let warmth = s.warrior.warmth;
                s.set_practicing(true);
                assert!(!s.duel.on() && on_the_snow(&s), "seed {seed}, frame {frames}");
                assert_eq!(s.mage.act, mage::Act::Watch, "he watches, as in any lesson");
                assert_eq!(s.warrior.act, warrior::Act::Wander);
                assert!(s.warrior.shell == 0.0 && !s.warrior.aiming() && s.warrior.warmth == warmth);
                let mut c = Canvas::new(480, 270);
                s.duel.draw(&mut c);
                assert_eq!(c.opaque_in(0, 0, 480, 270), 0, "nothing of it left in the air");
                // Across from him, as without a duel.
                let across = (s.mage.x + 8.0 < 240.0) == (s.pyro.x + 8.0 > 240.0);
                assert!(s.pyro.visible() && across, "mage {}, fire mage {}", s.mage.x, s.pyro.x);
                let x = s.mage.x;
                for _ in 0..30 {
                    s.step(DT);
                    assert!(!s.duel.on());
                }
                assert_eq!((s.mage.x, s.mage.act), (x, mage::Act::Watch), "he stands and watches");
                assert_eq!((s.tally.warrior_wins, s.tally.mage_wins), wins, "no winner");
            }
        }
    }

    /// The lesson itself: the same right answer melts the same share, wherever
    /// in a duel the lesson began.
    #[test]
    fn a_right_answer_in_a_lesson_that_cut_a_duel_melts_what_it_always_melts() {
        let melted = |frames: i32| {
            let mut s = ready(2);
            if frames == 0 {
                s.duel.truce = f32::MAX;
            }
            s.snow.dust(60.0);
            for _ in 0..frames {
                s.step(DT);
            }
            s.set_practicing(true);
            for _ in 0..(5.0 / DT) as i32 {
                s.step(DT); // the last flakes land
            }
            s.set_listening(true);
            let before = s.snow.total();
            s.celebrate(1.0, super::super::Spell::Fireball, 0.0);
            let mut heard = Vec::new();
            for _ in 0..(3.0 / DT) as i32 {
                s.step(DT);
                heard.extend(s.take_sounds());
            }
            assert!(heard.iter().any(|h| matches!(h, Sound::Impact(_) | Sound::Summon(_))), "it lands");
            assert_eq!(s.warrior.warmth.round(), 1.0, "and warms the warrior");
            1.0 - s.snow.total() / before
        };
        let plain = melted(0);
        assert!(plain > 0.1);
        for frames in [1, 60, 130, 190, 215, 240, 280] {
            let cut = melted(frames);
            assert!((cut - plain).abs() < 0.03, "melted {cut} after {frames} frames of a duel, {plain} without");
        }
    }

    /// The sky held and nothing else thrown: the snow after is the snow before.
    #[test]
    fn a_duel_adds_no_snow_melts_none_and_puts_out_no_fire() {
        let mut seen = Vec::new();
        for seed in 0..40 {
            let mut s = ready(seed);
            s.snow.dust(40.0);
            s.flakes.clear();
            s.pool = 0;
            let before = s.snow.total();
            s.step(DT);
            let State::Fight(f) = &s.duel.state else { panic!("it starts at once") };
            seen.extend(f.beats.iter().map(|b| b.blow));
            for _ in 0..(ALL_OF_IT_S / DT) as i32 {
                s.step(DT);
            }
            assert_eq!(s.snow.total(), before, "seed {seed}");
        }
        assert!(Blow::ALL.iter().all(|b| seen.contains(b)), "with every kind of blow");
        for seed in 0..20 {
            let mut s = ready(seed);
            s.fires.push(Fire::new(s.warrior.x + 6.0 + super::super::fire::WARM_RADIUS + 1.0));
            let life = s.fires[0].life;
            for _ in 0..(8.0 / DT) as i32 {
                s.step(DT);
            }
            assert_eq!(s.tally.duels, 1);
            assert!((life - 8.0 - s.fires[0].life).abs() < 0.1, "it only burns down");
        }
    }

    #[test]
    fn losing_chills_the_warrior_a_little_and_a_duel_never_freezes_him() {
        for seed in 0..40 {
            let mut s = ready(seed);
            let cap = s.snow.cap();
            s.snow.dust(cap); // as cold as it gets
            s.warrior.warmth = MIN_WARMTH;
            let (mut before, mut lost) = (MIN_WARMTH, 0);
            fight(&mut s, |s| {
                let (now, cost) = (s.warrior.warmth, before - s.warrior.warmth);
                assert!(now >= WARMTH_FLOOR, "seed {seed}: {now}");
                // A knockdown costs nothing; the loss costs 0.10, down to the floor.
                let paid = cost > 0.01 || now == WARMTH_FLOOR;
                assert!(
                    if s.tally.mage_wins > lost { paid } else { cost <= 0.01 },
                    "seed {seed}: only losing costs him, {cost}"
                );
                (before, lost) = (now, s.tally.mage_wins);
            });
            for _ in 0..(90.0 / DT) as i32 {
                s.step(DT);
                assert_ne!(s.warrior.act, warrior::Act::Frozen, "seed {seed}: he lights a fire after it");
            }
        }
        let mut w = Warrior::new(100.0);
        w.warmth = 0.9;
        let mut f = Fight::new(&mut Rng::new(1));
        f.side = 1.0;
        f.knock(Who::Mage, KNOCKDOWN, false, &mut Mage::new(60.0), &mut w, (0.0, 480.0));
        assert_eq!(w.warmth, 0.9, "a knockdown costs nothing");
        f.knock(Who::Mage, KNOCKBACK_THROW, true, &mut Mage::new(60.0), &mut w, (0.0, 480.0));
        assert!((w.warmth - 0.8).abs() < 1e-6, "0.10, as a cube: {}", w.warmth);
    }

    #[test]
    fn the_shell_holds_him_about_a_second_without_freezing_him() {
        for seed in 0..200 {
            let mut s = ready(seed);
            s.step(DT);
            let State::Fight(f) = &mut s.duel.state else { panic!("it starts at once") };
            f.beats = vec![
                Beat { blow: Blow::Shell, at: 0.0, outcome: Outcome::Hit },
                Beat { blow: Blow::Cut, at: BLOW_S, outcome: Outcome::Throw },
            ];
            let mut held = 0.0;
            for _ in 0..((OPENING_S + BLOW_S) / DT) as i32 {
                let x = s.warrior.x;
                s.step(DT);
                if s.warrior.shell >= 1.0 {
                    held += DT;
                    assert!(s.warrior.x == x && s.warrior.act == warrior::Act::Fight);
                }
            }
            assert!((0.9..=1.1).contains(&held), "held {held} s");
            if seed == 0 {
                break;
            }
        }
    }

    #[test]
    fn the_mages_timers_go_on_and_what_falls_due_waits_for_the_end() {
        let mut s = ready(5);
        (s.next_throw, s.next_mobs) = (3.0, 4.0);
        fight(&mut s, |s| {
            assert!(s.mobs.is_empty() && s.cubes.is_empty(), "neither his ice nor his monsters in the middle of it");
        });
        assert!(s.next_throw < -1.0, "the timer ran on: {}", s.next_throw);
        let waited = -s.next_throw;
        s.step(DT);
        assert_eq!(s.mage.act, mage::Act::Charge, "the throw that was due goes now");
        assert!(!s.mobs.is_empty(), "and so do the monsters");
        // The wait is given back, so a duel costs the pile none of his ice (#599).
        let most = Commitment::Steady.pace().throw_every * 1.2 - waited + DT;
        assert!(s.next_throw <= most, "the next one in {} s, waited {waited} s", s.next_throw);
    }

    #[test]
    fn the_arrow_at_the_owl_waits_for_the_end() {
        let mut s = ready(6);
        s.step(DT);
        s.owl = Some(owl::Owl::new(true, 480.0, 40.0));
        for _ in 0..150 {
            assert!(s.duel.fighting());
            s.step(DT);
            assert!(s.arrows.is_empty() && !s.shot.is_some_and(|(_, a)| a == Aim::Owl));
        }
        assert_eq!(s.tally.owl_arrows, 0);
    }

    #[test]
    fn the_magic_hand_ends_it_and_a_pause_only_holds_it() {
        // Mid-blow, and with the loser in the air: him, or the winner.
        for (seed, flying, who) in
            [(1, false, Who::Mage), (2, false, Who::Warrior), (3, true, Who::Mage), (3, true, Who::Warrior)]
        {
            let mut s = ready(seed);
            for _ in 0..80 {
                s.step(DT);
            }
            for _ in 0..200 {
                if !flying || s.duel.flying().is_some() && !on_the_snow(&s) {
                    break;
                }
                s.step(DT);
            }
            for _ in 0..5 {
                s.step(DT);
            }
            assert!(s.duel.fighting() && s.duel.flying().is_some() == flying);
            let x = if who == Who::Mage { s.mage.x + 8.0 } else { s.warrior.x + 6.0 };
            let y = s.feet_of(who) - 5.0;
            assert_eq!(s.grab_at(x, y), Some(who), "seed {seed}");
            assert!(!s.duel.on() && on_the_snow(&s));
            s.step(DT);
            assert_eq!(s.holding(), Some(who));
        }
        let mut s = ready(1);
        for _ in 0..100 {
            s.step(DT);
        }
        let at = |s: &Scene| match &s.duel.state {
            State::Fight(f) => f.t,
            _ => panic!("no fight"),
        };
        let held = at(&s);
        s.set_paused(true);
        for _ in 0..300 {
            s.step(DT);
        }
        assert_eq!(at(&s), held, "in the black hole nothing moves");
        s.set_paused(false);
        for _ in 0..(ALL_OF_IT_S / DT) as i32 {
            s.step(DT);
        }
        assert_eq!(s.tally.warrior_wins + s.tally.mage_wins, 1, "and it goes on afterwards");
    }

    /// A truce with the two brought together and apart `meetings` times:
    /// angry stops, and the lines said (who, text).
    fn truce(seed: u64, away: Option<f32>, meetings: usize) -> (usize, Vec<(Who, String)>) {
        let mut s = ready(seed);
        s.duel.stage(true);
        s.set_away(away);
        let (mut stops, mut said, mut was, mut talking) = (0, Vec::new(), false, false);
        for _ in 0..meetings {
            for close in [true, false] {
                (s.mage.x, s.warrior.x) = (180.0, if close { 225.0 } else { 400.0 });
                s.warrior.warmth = 1.0;
                let x = s.warrior.x;
                for _ in 0..(6.0 / DT) as i32 {
                    s.step(DT);
                    let angry = s.duel.on();
                    if angry {
                        assert!(!s.duel.fighting());
                        assert_eq!((s.mage.act, s.warrior.act), (mage::Act::Anger, warrior::Act::Anger));
                        assert_eq!((s.mage.x.round(), s.warrior.x.round()), (180.0, x), "they stop");
                        assert_eq!((s.mage.dir, s.warrior.dir), (1.0, -1.0), "face to face");
                    }
                    stops += usize::from(angry && !was);
                    was = angry;
                    let line = |b: &Option<warrior::Bubble>| b.as_ref().map(|b| b.text.clone());
                    let (m, w) = (line(&s.mage.bubble), line(&s.warrior.bubble));
                    assert!(m.is_none() || w.is_none(), "never both at once");
                    if !talking {
                        said.extend(m.clone().map(|t| (Who::Mage, t)).or(w.clone().map(|t| (Who::Warrior, t))));
                    }
                    talking = m.is_some() || w.is_some();
                }
            }
        }
        (stops, said)
    }

    #[test]
    fn in_the_truce_they_stop_in_anger_once_a_meeting_and_say_two_lines_at_most() {
        let mut who = Vec::new();
        for seed in 0..12 {
            let (stops, said) = truce(seed, Some(60.0), 10);
            assert_eq!(stops, 10, "once each time they meet");
            assert!(said.len() <= 2, "{said:?}");
            who.extend(said.iter().map(|l| l.0));
            // At the keyboard they are angry in silence, and no line is spent.
            assert_eq!(truce(seed, Some(1.0), 3), (3, vec![]));
        }
        assert!(who.contains(&Who::Mage) && who.contains(&Who::Warrior), "both talk: {who:?}");
    }

    #[test]
    fn there_is_no_anger_before_the_first_duel() {
        let mut s = ready(4);
        s.duel = Duel::new(4);
        for _ in 0..60 {
            s.step(DT);
            assert!(!s.duel.on());
        }
    }

    #[test]
    fn every_line_of_theirs_fits_one_line_in_both_languages() {
        let sets = [
            Lines::MageRival,
            Lines::WarriorRival,
            Lines::MageRivalWon,
            Lines::MageRivalLost,
            Lines::WarriorRivalWon,
            Lines::WarriorRivalLost,
        ];
        for n in Native::ALL {
            for line in sets.iter().flat_map(|l| l.get(n)) {
                assert_eq!(warrior::bubble_lines(line, 480), 1, "{line:?}");
            }
        }
    }

    /// A duel that just ended, won by `winner` (None: cut short).
    fn after_a_duel(seed: u64, winner: Option<Who>) -> Duel {
        let mut d = Duel::new(seed);
        d.state = State::Fight(Fight::new(&mut d.rng));
        d.last = winner;
        d.stop(&mut Mage::new(100.0), &mut Warrior::new(150.0));
        d
    }

    /// They walk apart and come close again, both free: what the meeting
    /// turns into. An angry stop is over at once.
    fn meet_again(d: &mut Duel) -> Option<Meeting> {
        d.meet(APART + 1.0, true, true);
        let met = d.meet(REACH - 10.0, true, true);
        if met == Some(Meeting::Anger) {
            d.stop(&mut Mage::new(100.0), &mut Warrior::new(150.0));
        }
        met
    }

    #[test]
    fn with_no_meeting_the_anger_fills_in_25_minutes() {
        let mut d = after_a_duel(1, Some(Who::Mage));
        assert_eq!(d.anger, 0.0, "a duel empties it");
        let (step, mut t) = (0.5, 0.0);
        while d.anger < 1.0 {
            d.wait(step, false);
            t += step;
            assert!(t < 2.0 * FILL_S, "it never fills");
        }
        assert!((t - 25.0 * 60.0).abs() <= step, "full after {t} s");
    }

    #[test]
    fn each_angry_meeting_adds_0_0015() {
        let mut d = after_a_duel(2, Some(Who::Warrior));
        for n in 1..=5 {
            assert_eq!(meet_again(&mut d), Some(Meeting::Anger));
            assert!((d.anger - 0.0015 * n as f32).abs() < 1e-6, "{} after {n} meetings", d.anger);
        }
    }

    #[test]
    fn no_duel_starts_sooner_than_the_floor_and_till_then_the_meter_stays_one_segment_short() {
        for seed in 0..5 {
            // They meet every 30 s: the anger is not full yet when the floor
            // ends, and till it is the meter stays one segment short (#609).
            let (mut d, mut t, mut full_at) = (after_a_duel(seed, Some(Who::Mage)), 0.0, None);
            loop {
                let met = meet_again(&mut d);
                if met == Some(Meeting::Duel) {
                    break;
                }
                assert_eq!(met, Some(Meeting::Anger), "at {t} s");
                assert!(d.level() <= ALMOST, "{} at {t} s", d.level());
                if d.anger >= ALMOST {
                    assert_eq!(segments(d.level()), SEGMENTS - 1, "at {t} s");
                }
                for _ in 0..30 {
                    d.wait(1.0, false);
                }
                t += 30.0;
                if d.anger >= 1.0 {
                    full_at.get_or_insert(t);
                }
            }
            assert!(t >= FLOOR_S, "a duel {t} s after the previous one");
            assert_eq!(
                Some(t),
                full_at.map(|f: f32| f.max(FLOOR_S)),
                "at the first meeting once full and past the floor"
            );
        }
    }

    #[test]
    fn full_anger_makes_the_next_meeting_where_both_are_free_a_duel() {
        let mut d = after_a_duel(4, None);
        for _ in 0..FILL_S as i32 {
            d.wait(1.0, false);
        }
        assert_eq!(d.level(), 1.0);
        d.meet(APART + 1.0, true, true);
        assert_eq!(d.meet(REACH - 10.0, false, true), None, "one of them busy");
        assert_eq!(d.meet(REACH - 10.0, true, false), None, "the warrior too cold");
        d.wait(0.1, true);
        assert_eq!(d.meet(REACH - 10.0, true, true), None, "right after a lesson");
        for _ in 0..LESSON_CALM_S as i32 + 1 {
            d.wait(1.0, false);
        }
        assert_eq!(d.meet(REACH - 10.0, true, true), Some(Meeting::Duel));
    }

    #[test]
    fn the_lines_remember_who_won_the_last_duel() {
        let sets = [
            (Some(Who::Mage), Lines::MageRivalWon, Lines::WarriorRivalLost),
            (Some(Who::Warrior), Lines::MageRivalLost, Lines::WarriorRivalWon),
            (None, Lines::MageRival, Lines::WarriorRival),
        ];
        for n in Native::ALL {
            for (last, mage, warrior) in sets {
                assert_eq!((mage.get(n).len(), warrior.get(n).len()), (3, 3));
                let mut heard = Vec::new();
                for seed in 0..300 {
                    let Some((who, line)) = after_a_duel(seed, last).line(n) else { continue };
                    let from = if who == Who::Mage { mage } else { warrior };
                    assert!(from.get(n).contains(&line), "{last:?}, {who:?}: {line:?}");
                    heard.push(line);
                }
                for line in mage.get(n).iter().chain(warrior.get(n)) {
                    assert!(heard.contains(line), "{line:?} is never said");
                }
            }
        }
    }

    #[test]
    fn the_winner_is_the_one_they_remember_and_a_duel_cut_short_has_none() {
        for seed in 0..6 {
            let mut s = ready(seed);
            fight(&mut s, |_| {});
            let won = if s.tally.mage_wins == 1 { Who::Mage } else { Who::Warrior };
            assert_eq!(s.duel.last, Some(won), "seed {seed}");
        }
        let mut s = ready(1);
        for _ in 0..30 {
            s.step(DT);
        }
        s.set_practicing(true);
        s.step(DT);
        assert!(!s.duel.on());
        assert_eq!(s.duel.last, None);
    }

    #[test]
    fn the_meter_has_five_segments_lit_by_the_anger() {
        let lit = [0.0, 0.08, 0.2, 0.21, 0.5, 0.8, 0.99, 1.0].map(segments);
        assert_eq!(lit, [0, 1, 1, 2, 3, 4, 5, 5]);
    }

    /// FR3: the meter shows only during the angry stop, over both heads, in
    /// one bit, with as many segments lit as the anger says.
    #[test]
    fn the_meter_shows_only_during_the_anger_stop_over_their_heads() {
        for seed in 0..6 {
            let mut s = ready(seed);
            s.duel.stage(true);
            (s.mage.x, s.warrior.x) = (180.0, 225.0);
            let (mut shown, mut frames) = (0, 0);
            for _ in 0..(3.0 / DT) as i32 {
                s.step(DT);
                let mut c = Canvas::new(480, 270);
                s.duel.draw(&mut c);
                let px: Vec<(i32, i32)> = (0..270)
                    .flat_map(|y| (0..480).map(move |x| (x, y)))
                    .filter(|&(x, y)| c.opaque_in(x, y, 1, 1) == 1)
                    .collect();
                assert!(c.bytes().chunks(4).all(|p| p[3] == 0 || p[3] == 255), "1-bit alpha");
                if !s.duel.on() {
                    assert!(px.is_empty(), "no meter outside the stop");
                    continue;
                }
                frames += 1;
                assert_eq!((s.mage.anger, s.warrior.anger), (s.duel.level(), s.duel.level()));
                let heads = (s.feet_y(s.mage.x + mage::WIDTH as f32 / 2.0) - mage::HEIGHT as f32)
                    .min(s.feet_y(s.warrior.x + warrior::WIDTH as f32 / 2.0) - warrior::HEIGHT as f32);
                assert!(px.iter().all(|&(_, y)| (y as f32) < heads), "over their heads");
                let lit = px.iter().filter(|&&(x, y)| c.get(x, y) == Some(METER_LIT)).count();
                assert_eq!(lit, segments(s.duel.level()) * SEGMENT_PX, "seed {seed}");
                shown += usize::from(!px.is_empty());
            }
            assert!(frames > 0 && shown == frames, "{shown} of {frames} frames");
        }
    }

    #[test]
    fn the_mark_of_anger_grows_with_it_in_three_sizes() {
        let width = |level: f32| {
            let mut c = Canvas::new(30, 30);
            draw_anger(&mut c, 15, 15, 0.0, level);
            (0..30).filter(|&x| (0..30).any(|y| c.opaque_in(x, y, 1, 1) == 1)).count()
        };
        let sizes = [0.1, 0.5, 0.9].map(width);
        assert!(sizes[0] < sizes[1] && sizes[1] < sizes[2], "{sizes:?}");
        assert_eq!(width(0.0), sizes[0]);
        assert_eq!(width(1.0), sizes[2]);
    }

    /// Its dice are its own: whatever they are, a scene in which no duel comes
    /// due is the same scene, pixel by pixel.
    #[test]
    fn without_a_duel_the_scene_is_what_it_always_was() {
        let shot = |dice: u64| {
            let mut s = Scene::new(240, 135, 9, Commitment::Relentless.pace(), true);
            s.duel = Duel::new(dice);
            s.duel.truce = f32::MAX;
            for _ in 0..(400.0 / DT) as i32 {
                s.step(DT);
            }
            let mut c = Canvas::new(240, 135);
            s.draw(&mut c);
            c.bytes().to_vec()
        };
        assert!(shot(1) == shot(2));
    }

    #[test]
    fn every_moment_of_a_duel_is_drawn_in_one_bit_and_the_poses_are_their_own() {
        for seed in 0..12 {
            let mut s = ready(seed);
            let mut c = Canvas::new(480, 270);
            fight(&mut s, |s| {
                s.draw(&mut c);
                assert!(c.bytes().chunks(4).all(|p| p[3] == 0 || p[3] == 255), "1-bit alpha");
            });
        }
        // Lying down he is wider than tall; standing, taller than wide.
        let size = |draw: &dyn Fn(&mut Canvas)| {
            let mut c = Canvas::new(80, 60);
            draw(&mut c);
            let on = |x: i32, y: i32| c.opaque_in(x, y, 1, 1) == 1;
            let columns = (0..80).filter(|&x| (0..60).any(|y| on(x, y))).count();
            let rows = (0..60).filter(|&y| (0..80).any(|x| on(x, y))).count();
            let lowest = (0..60).filter(|&y| (0..80).any(|x| on(x, y))).max();
            (columns, rows, lowest)
        };
        for dir in [1.0, -1.0] {
            let mage = |t: f32| {
                let mut m = Mage::new(30.0);
                m.dir = dir;
                m.pose(mage::Act::Knockback, t);
                size(&|c| m.draw(c, 50.0, 0.0))
            };
            let warrior = |t: f32| {
                let mut w = Warrior::new(30.0);
                w.dir = dir;
                w.pose(warrior::Act::Knockback);
                w.t = t;
                size(&|c| w.draw(c, 50.0, 0.0))
            };
            let knocked = |act: mage::Act, wact: warrior::Act, t: f32| {
                let mut m = Mage::new(30.0);
                m.dir = dir;
                m.pose(act, t);
                let mut w = Warrior::new(30.0);
                w.dir = dir;
                w.pose(wact);
                w.t = t;
                (size(&|c| m.draw(c, 50.0, 0.0)), size(&|c| w.draw(c, 50.0, 0.0)))
            };
            let (lying, up) = (KNOCKDOWN.flight + 0.5, KNOCKDOWN.flight + KNOCKDOWN.lie + 0.1);
            let (down, again) = (
                knocked(mage::Act::Knockdown, warrior::Act::Knockdown, lying),
                knocked(mage::Act::Knockdown, warrior::Act::Knockdown, up),
            );
            for (who, flat, stands) in
                [("mage knocked down", down.0, again.0), ("warrior knocked down", down.1, again.1)]
            {
                assert!(flat.0 > flat.1, "{who} lies flat: {flat:?}");
                assert!(stands.1 > stands.0, "{who} is up again: {stands:?}");
                assert_eq!(flat.2.map(|y| y.abs_diff(50) <= 2), Some(true), "{who} on the snow: {flat:?}");
            }
            let (lying, up) = (KNOCKBACK_S + 0.5, KNOCKBACK_S + LIE_S + 0.1);
            for (who, flat, stands) in [("mage", mage(lying), mage(up)), ("warrior", warrior(lying), warrior(up))] {
                assert!(flat.0 > flat.1, "{who} lies flat: {flat:?}");
                assert!(stands.1 > stands.0, "{who} is up again: {stands:?}");
                assert_eq!(flat.2.map(|y| y.abs_diff(50) <= 2), Some(true), "{who} on the snow: {flat:?}");
            }
        }
    }

    /// One simulated hour on a screen nobody practices at, for each hour of a run.
    struct Hour {
        duels: u32,
        /// Angry meetings in the truce (#600).
        angry: u32,
        /// Seconds of fighting.
        fight: f32,
        /// For each truce whose meter got to its last segment this hour: the
        /// seconds after the duel at which 1, 2, 3 and 4 segments were lit (#609).
        meter: Vec<[f32; SEGMENTS - 1]>,
        /// Angry stops with the meter already full before they met (#609: a
        /// full meter means the next free meeting is a duel). The meeting
        /// that fills it shows it full, and the next one is the duel.
        full_stops: u32,
    }

    /// `hours` hours on a `w`x`h` screen nobody practices at: each hour, and
    /// the pile's height (px) averaged over all of them.
    fn hours(w: i32, h: i32, c: Commitment, seed: u64, hours: usize, duels: bool) -> (Vec<Hour>, f32) {
        let mut s = Scene::new(w, h, seed, c.pace(), true);
        if !duels {
            s.duel.truce = f32::MAX;
        }
        let (mut each, mut fight, mut sum, n) = (Vec::new(), 0.0, 0.0, hours * 36_000);
        let (mut meter, mut full_stops, mut was, mut full) = (Vec::new(), 0, (false, false), false);
        // Seconds since the last duel ended, and when each segment was first lit.
        let mut truce: Option<(f32, [f32; SEGMENTS - 1])> = None;
        for i in 1..=n {
            s.step(0.1);
            let (fighting, angry) = (s.duel.fighting(), s.duel.on() && !s.duel.fighting());
            fight += if fighting { 0.1 } else { 0.0 };
            sum += f64::from(s.snow.mean());
            if was.0 && !fighting {
                truce = Some((0.0, [f32::MAX; SEGMENTS - 1]));
            } else if fighting {
                truce = None;
            }
            if let Some((t, lit)) = &mut truce {
                *t += 0.1;
                for at in lit.iter_mut().take(segments(s.duel.level())) {
                    *at = at.min(*t);
                }
                if lit[SEGMENTS - 2] < f32::MAX {
                    meter.push(*lit);
                    truce = None;
                }
            }
            if angry && !was.1 && full {
                full_stops += 1;
            }
            (was, full) = ((fighting, angry), segments(s.duel.level()) == SEGMENTS);
            if i % 36_000 == 0 {
                each.push(Hour {
                    duels: std::mem::take(&mut s.tally.duels),
                    angry: std::mem::take(&mut s.tally.angry),
                    fight: std::mem::take(&mut fight),
                    meter: std::mem::take(&mut meter),
                    full_stops: std::mem::take(&mut full_stops),
                });
            }
        }
        (each, (sum / n as f64) as f32)
    }

    /// `hours` for seeds `1..=seeds`, on every core.
    fn sweep(seeds: u64, run: impl Fn(u64) -> (Vec<Hour>, f32) + Sync) -> Vec<(Vec<Hour>, f32)> {
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()) as u64;
        std::thread::scope(|scope| {
            let run = &run;
            let jobs: Vec<_> = (0..threads)
                .map(|k| scope.spawn(move || (1..=seeds).filter(|s| s % threads == k).map(run).collect::<Vec<_>>()))
                .collect();
            jobs.into_iter().flat_map(|j| j.join().unwrap()).collect()
        })
    }

    #[test]
    fn they_fight_a_few_times_an_hour_at_every_commitment() {
        // The smaller screen has the most meetings, the bigger one the fewest.
        for ((w, h), levels) in [((480, 270), &LEVELS[..]), ((960, 540), &LEVELS[1..2])] {
            for &c in levels {
                let runs = sweep(2, |seed| hours(w, h, c, seed, 1, true));
                let counts: Vec<u32> = runs.iter().flat_map(|r| r.0.iter().map(|h| h.duels)).collect();
                let fight: Vec<f32> = runs.iter().flat_map(|r| r.0.iter().map(|h| h.fight)).collect();
                let least = if c == Commitment::Steady { 2 } else { 0 };
                assert!(counts.iter().all(|n| (least..=3).contains(n)), "{c:?} on {w}x{h}: {counts:?} an hour");
                // #600: at most 4 an hour, never more than 7.
                assert!(counts.iter().sum::<u32>() <= 4 * counts.len() as u32 && counts.iter().all(|&n| n <= 7));
                assert!(
                    fight.iter().all(|&s| s <= FIGHT_BUDGET_S),
                    "{c:?} on {w}x{h}: {fight:?} s of fighting an hour"
                );
            }
        }
    }

    /// The seconds after a duel at which 1, 2, 3 and 4 segments were lit, on
    /// the mean of every truce of `runs`, and how many truces.
    fn meter_climb(runs: &[(Vec<Hour>, f32)]) -> ([f32; SEGMENTS - 1], usize) {
        let all: Vec<_> = runs.iter().flat_map(|r| r.0.iter().flat_map(|h| h.meter.iter())).collect();
        let mut mean = [0.0; SEGMENTS - 1];
        for lit in &all {
            for (m, t) in mean.iter_mut().zip(lit.iter()) {
                *m += t / all.len() as f32;
            }
        }
        (mean, all.len())
    }

    #[test]
    fn the_meter_climbs_through_the_whole_truce() {
        // #609: 4 of 5 segments no sooner than 70% of the floor, on the mean.
        // The smaller screen has the most meetings, so the quickest climb.
        for ((w, h), levels) in [((480, 270), &LEVELS[..]), ((960, 540), &LEVELS[1..2])] {
            for &c in levels {
                let runs = sweep(3, |seed| hours(w, h, c, seed, 1, true));
                let (mean, truces) = meter_climb(&runs);
                assert!(truces > 0, "{c:?} on {w}x{h}: no truce got there");
                assert!(mean[SEGMENTS - 2] >= 0.7 * FLOOR_S, "{c:?} on {w}x{h}: 4 segments at {mean:?} s");
                let full: u32 = runs.iter().flat_map(|r| r.0.iter().map(|h| h.full_stops)).sum();
                assert_eq!(full, 0, "{c:?} on {w}x{h}: a full meter with no duel");
            }
        }
    }

    /// Duels an hour, and the mean pile with them against without (#495).
    /// `cargo test --release --lib duel_rates -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement, run by hand in release"]
    fn duel_rates() {
        let number = |key: &str, default: u64| std::env::var(key).ok().and_then(|v| v.parse().ok()).unwrap_or(default);
        let (seeds, each) = (number("DUEL_SEEDS", 200), number("DUEL_HOURS", 1) as usize);
        for (w, h) in [(480, 270), (960, 540)] {
            for c in LEVELS {
                let with = sweep(seeds, |seed| hours(w, h, c, seed, each, true));
                let without = sweep(seeds, |seed| hours(w, h, c, seed, each, false));
                let counts: Vec<u32> = with.iter().flat_map(|r| r.0.iter().map(|h| h.duels)).collect();
                let fight: Vec<f32> = with.iter().flat_map(|r| r.0.iter().map(|h| h.fight)).collect();
                let angry: Vec<u32> = with.iter().flat_map(|r| r.0.iter().map(|h| h.angry)).collect();
                let mean = |runs: &[(Vec<Hour>, f32)]| {
                    let n = runs.len() as f32;
                    let m = runs.iter().map(|r| r.1).sum::<f32>() / n;
                    let var = runs.iter().map(|r| (r.1 - m).powi(2)).sum::<f32>() / (n - 1.0);
                    (m, var.sqrt() / m, (var / n).sqrt() / m)
                };
                let (a, b) = (mean(&with), mean(&without));
                let (climb, truces) = meter_climb(&with);
                let full: u32 = with.iter().flat_map(|r| r.0.iter().map(|h| h.full_stops)).sum();
                println!(
                    "{w}x{h} {c:?}: meter 1/2/3/4 segments at {:.0}/{:.0}/{:.0}/{:.0} s = {:.0}/{:.0}/{:.0}/{:.0}% of the floor ({truces} truces); full meters with no duel {full}",
                    climb[0],
                    climb[1],
                    climb[2],
                    climb[3],
                    climb[0] / FLOOR_S * 100.0,
                    climb[1] / FLOOR_S * 100.0,
                    climb[2] / FLOOR_S * 100.0,
                    climb[3] / FLOOR_S * 100.0,
                );
                println!(
                    "{w}x{h} {c:?}: fighting s/h mean {:.1}, max {:.1}; duels/h mean {:.2}, min {}, max {}; angry meetings/h mean {:.1}, max {}; pile {:.2} px with, {:.2} without: {:+.2}% (se {:.2}%, one seed sd {:.1}%)",
                    fight.iter().sum::<f32>() / fight.len() as f32,
                    fight.iter().fold(0.0f32, |a, &b| a.max(b)),
                    counts.iter().sum::<u32>() as f32 / counts.len() as f32,
                    counts.iter().min().unwrap(),
                    counts.iter().max().unwrap(),
                    angry.iter().sum::<u32>() as f32 / angry.len() as f32,
                    angry.iter().max().unwrap(),
                    a.0,
                    b.0,
                    (a.0 / b.0 - 1.0) * 100.0,
                    a.2.hypot(b.2) * 100.0,
                    b.1 * 100.0,
                );
            }
        }
    }
}
