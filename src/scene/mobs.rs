//! Small frost monsters that wander in from the screen edges and go after the
//! warrior. He fights back with his sword; each bite chills him, each win warms him.
//! Slimes roll down steep snow. Past a frozen warrior they all go on their way
//! and leave by the other side of the screen (#489).

use super::rng::Rng;
use super::slide;
use super::snow::Snow;
use crate::render::canvas::{Canvas, Rgba, bayer, hex};

const PAL: &[(char, Rgba)] = &[
    ('W', hex(0xffffff)),
    ('L', hex(0xc8f4ff)),
    ('C', hex(0x8ad8f5)),
    ('D', hex(0x4ea2d8)),
    ('d', hex(0x2a5a9a)),
    ('E', hex(0x141028)),
    ('R', hex(0xff6b8a)),
];

/// Everything white: the hit flash.
const HURT_PAL: &[(char, Rgba)] = &[
    ('W', hex(0xffffff)),
    ('L', hex(0xffffff)),
    ('C', hex(0xffffff)),
    ('D', hex(0xffffff)),
    ('d', hex(0xffffff)),
    ('E', hex(0xffffff)),
    ('R', hex(0xffffff)),
];

const SLIME: &[&str] = &["..LLLL..", ".LWCCCD.", "LCECCECD", "LCCCCCCD", "DCCRRCDd", ".dddddd."];
const BAT_UP: &[&str] = &["D.......D", "DD.CCC.DD", ".DDCECDD.", "...CCC...", "....d...."];
const BAT_DOWN: &[&str] = &["...CCC...", ".DDCECDD.", "DD.CCC.DD", "D...d...D", "........."];

/// A slime on the roll, a quarter turn to the right from one to the next.
const ROLL: [&[&str]; 4] = [
    &["..LLL..", ".LWCCD.", "LCECECD", "LCCCCCD", "DCCRCCd", ".DCCCd.", "..ddd.."],
    &["..LLL..", ".LWCCD.", "LCCCECD", "LCRCCCD", "DCCCECd", ".DCCCd.", "..ddd.."],
    &["..LLL..", ".LWCCD.", "LCCRCCD", "LCCCCCD", "DCECECd", ".DCCCd.", "..ddd.."],
    &["..LLL..", ".LWCCD.", "LCECCCD", "LCCCRCD", "DCECCCd", ".DCCCd.", "..ddd.."],
];
/// Px a 7 px round body rolls in a quarter turn.
const ROLL_QUARTER: f32 = 5.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Hops along the snow. 3 hits.
    Slime,
    /// Flutters at head height, faster. 2 hits.
    Bat,
}

impl Kind {
    pub fn width(self) -> i32 {
        match self {
            Kind::Slime => 8,
            Kind::Bat => 9,
        }
    }

    pub fn speed(self) -> f32 {
        match self {
            Kind::Slime => 10.0,
            Kind::Bat => 17.0,
        }
    }

    fn hp(self) -> i32 {
        match self {
            Kind::Slime => 3,
            Kind::Bat => 2,
        }
    }
}

pub enum Event {
    /// Reached the warrior and bit him.
    Bite,
}

const BITE_EVERY: f32 = 1.3;
const DEATH: f32 = 0.45;
/// Bite distances a mob can pick (px from the warrior's center). Centered on
/// the 5 px every mob used, so waves bite as often as before, and always
/// inside the 9 px he swings from, or a mob at the screen edge bites where he
/// can't reach it and the fight never ends.
pub const REACH: (f32, f32) = (3.0, 7.0);
/// How fast crowded mobs of a kind step apart (px/s): a shuffle, not a jump.
pub const SEPARATION_SPEED: f32 = 12.0;

/// What a mob moves over: the pile, the ice line's height and the scene's
/// scale (`Run::step`).
pub struct Ground<'a> {
    pub snow: &'a Snow,
    pub ice_line: f32,
    pub view: f32,
}

pub struct Mob {
    pub kind: Kind,
    pub x: f32,
    /// The way it is going (±1). With the warrior frozen it keeps it (#489).
    pub dir: f32,
    pub hp: i32,
    /// Own speed factor (×0.8–1.2), so a wave doesn't move as one block.
    pub pace: f32,
    /// Own offset into the hop/hover/wing cycle.
    pub phase: f32,
    /// Bats: own flight height above the snow (px).
    pub height: f32,
    /// How close it gets to the warrior before biting (px from his center).
    pub reach: f32,
    /// The warrior already shot his opening arrow at it (#385).
    pub shot_at: bool,
    t: f32,
    hurt: f32,
    bite_cd: f32,
    dying: Option<f32>,
    /// On its way out of the screen: nobody to go after.
    leaving: bool,
    /// Slimes: rolling down steep snow, by the characters' own rules.
    run: Option<slide::Run>,
    /// Px rolled so far, to the right: how far its body has turned.
    rolled: f32,
}

impl Mob {
    pub fn new(kind: Kind, x: f32, rng: &mut Rng) -> Self {
        Mob {
            kind,
            x,
            dir: 1.0,
            hp: kind.hp(),
            pace: rng.range(0.8, 1.2),
            phase: rng.range(0.0, std::f32::consts::TAU),
            height: rng.range(14.0, 26.0),
            reach: rng.range(REACH.0, REACH.1),
            shot_at: false,
            t: 0.0,
            hurt: 0.0,
            bite_cd: BITE_EVERY * 0.5,
            dying: None,
            leaving: false,
            run: None,
            rolled: 0.0,
        }
    }

    pub fn center(&self) -> f32 {
        self.x + self.kind.width() as f32 / 2.0
    }

    /// Still fighting (not dying).
    pub fn fighting(&self) -> bool {
        self.dying.is_none()
    }

    /// Present on screen (fighting or playing its death poof).
    pub fn present(&self) -> bool {
        self.dying.is_none_or(|t| t < DEATH)
    }

    /// Rolling down steep snow.
    pub fn rolling(&self) -> bool {
        self.run.is_some()
    }

    /// Off the screen, `w` wide, by the side it was going to.
    pub fn out(&self, w: f32) -> bool {
        self.leaving && if self.dir > 0.0 { self.x > w } else { self.x + (self.kind.width() as f32) < 0.0 }
    }

    /// Which of `ROLL` shows how far its body has turned.
    fn roll_frame(&self) -> usize {
        (self.rolled / ROLL_QUARTER).floor().rem_euclid(ROLL.len() as f32) as usize
    }

    /// Takes a sword hit from the side of `from_x`. Returns true if it died.
    pub fn hit(&mut self, from_x: f32) -> bool {
        if !self.fighting() {
            return false;
        }
        self.hp -= 1;
        self.hurt = 0.25;
        self.run = None;
        self.x += if from_x < self.center() { 7.0 } else { -7.0 };
        if self.hp <= 0 {
            self.dying = Some(0.0);
            return true;
        }
        false
    }

    /// Goes after the warrior at `target` and bites when adjacent. With no
    /// one to go after (he is frozen, #489) it keeps its way out of the screen.
    pub fn step(&mut self, dt: f32, target: Option<f32>, ground: &Ground) -> Option<Event> {
        self.t += dt;
        self.hurt = (self.hurt - dt).max(0.0);
        if let Some(d) = &mut self.dying {
            *d += dt;
            return None;
        }
        self.bite_cd -= dt;
        self.leaving = target.is_none();
        let mut room = f32::INFINITY;
        if let Some(x) = target {
            let dx = x - self.center();
            if dx.abs() <= self.reach {
                self.run = None;
                if self.bite_cd > 0.0 {
                    return None;
                }
                self.bite_cd = BITE_EVERY;
                return Some(Event::Bite);
            }
            self.dir = dx.signum();
            // Just inside its reach: a fast roll never goes over him.
            room = dx.abs() - self.reach + 0.5;
        }
        if self.hurt <= 0.0 {
            let hop = self.kind.speed() * self.pace * dt;
            self.x += self.dir * self.roll(dt, ground).unwrap_or(hop).min(room);
        }
        None
    }

    /// A slime on steep snow going down rolls like the characters slide
    /// (`slide::Run`): how far this frame took it, or `None` when it hops.
    /// Where a run would turn back it ends, so a dip never holds it (#453).
    fn roll(&mut self, dt: f32, ground: &Ground) -> Option<f32> {
        let feet = self.center();
        if self.run.is_none() && self.kind == Kind::Slime && slide::steep(ground.snow, feet, self.dir, ground.ice_line)
        {
            self.run = Some(slide::Run::new(self.dir, slide::V_START, ground.snow.height_at(feet)));
        }
        let run = self.run.as_mut()?;
        match run.step(ground.snow, feet, f32::NEG_INFINITY, f32::INFINITY, dt, ground.view) {
            Ok(to) if run.dir == self.dir => {
                self.rolled += to - feet;
                Some((to - feet).abs())
            }
            _ => {
                self.run = None;
                None
            }
        }
    }

    pub fn draw(&self, c: &mut Canvas, feet_y: f32, time: f32) {
        let x = self.x.round() as i32;
        let t = self.t + self.phase;
        let (rows, y) = match self.kind {
            Kind::Slime if self.rolling() => {
                let ball = ROLL[self.roll_frame()];
                (ball, feet_y.round() as i32 - ball.len() as i32)
            }
            Kind::Slime => {
                let hop = ((t * 8.0).sin().abs() * 3.0).round() as i32;
                (SLIME, feet_y.round() as i32 - SLIME.len() as i32 - hop)
            }
            Kind::Bat => {
                let hover = ((t * 3.0).sin() * 3.0).round() as i32;
                let frame = if (t * 10.0) as i32 % 2 == 0 { BAT_UP } else { BAT_DOWN };
                (frame, (feet_y - self.height).round() as i32 + hover)
            }
        };
        if let Some(d) = self.dying {
            // Burst into ice dust.
            let k = d / DEATH;
            for (j, row) in rows.iter().enumerate() {
                for (i, ch) in row.chars().enumerate() {
                    if ch != '.' {
                        let (px, py) = (x + i as i32, y + j as i32);
                        let spread = (k * 8.0) as i32;
                        let (ox, oy) = ((i as i32 - 4) * spread / 4, (j as i32 - 3) * spread / 4 - spread);
                        if k < bayer(px, py) + 0.3 {
                            c.set(px + ox, py + oy, hex(0xc8f4ff));
                        }
                    }
                }
            }
            return;
        }
        if self.hurt > 0.0 && (time * 30.0) as i32 % 2 == 0 {
            c.sprite(rows, HURT_PAL, x, y, false);
        } else {
            c.sprite(rows, PAL, x, y, false);
        }
    }
}

/// The separation rule of boids (Reynolds, 1987), along x: fighting mobs of
/// the same kind that overlap step apart, each by up to half the overlap and
/// at most `SEPARATION_SPEED`, so a wave spreads out instead of stacking on
/// the warrior. Kinds don't crowd each other: a bat flies over a slime. Nor do
/// a rolling one, or two on their way out by opposite sides: they would hold
/// each other there (#489).
pub fn separate(mobs: &mut [Mob], dt: f32) {
    let max_step = SEPARATION_SPEED * dt;
    for i in 0..mobs.len() {
        for j in i + 1..mobs.len() {
            let (a, b) = (&mobs[i], &mobs[j]);
            if a.kind != b.kind || !a.fighting() || !b.fighting() {
                continue;
            }
            if a.rolling() || b.rolling() || (a.leaving && b.leaving && a.dir != b.dir) {
                continue;
            }
            let room = a.kind.width() as f32;
            let gap = b.center() - a.center();
            if gap.abs() >= room {
                continue;
            }
            // Equal spots: the earlier one gives way to the left.
            let dir = if gap >= 0.0 { 1.0 } else { -1.0 };
            let step = ((room - gap.abs()) / 2.0).min(max_step);
            mobs[i].x -= dir * step;
            mobs[j].x += dir * step;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::rng::Rng;
    use crate::scene::slide::peak;

    const DT: f32 = 1.0 / 30.0;

    fn ground(snow: &Snow) -> Ground<'_> {
        Ground { snow, ice_line: 40.0, view: 1.0 }
    }

    fn heading(kind: Kind, center: f32, dir: f32, seed: u64) -> Mob {
        let mut m = Mob::new(kind, center - kind.width() as f32 / 2.0, &mut Rng::new(seed));
        m.dir = dir;
        m
    }

    #[test]
    fn a_slime_rolls_down_steep_snow_faster_than_it_hops_and_a_bat_flies_as_ever() {
        let snow = peak(240, 60.0, 100.0, 0.8, 30.0);
        for dir in [1.0, -1.0] {
            let mut slime = heading(Kind::Slime, 100.0, dir, 1);
            let mut bat = heading(Kind::Bat, 100.0, dir, 2);
            let height = bat.height;
            let (mut rolled, mut frames) = (0, std::collections::BTreeSet::new());
            for _ in 0..30 {
                slime.step(DT, None, &ground(&snow));
                bat.step(DT, None, &ground(&snow));
                rolled += slime.rolling() as i32;
                frames.insert(slime.roll_frame());
                assert!(!bat.rolling());
            }
            let went = (slime.center() - 100.0) * dir;
            assert!(rolled >= 25, "rolled {rolled} of 30 frames");
            assert!(went > Kind::Slime.speed() * 1.2 * 1.5, "{went} px in a second");
            assert_eq!(frames.len(), ROLL.len(), "its body turns all the way round");
            assert!(((bat.center() - 100.0) * dir - Kind::Bat.speed() * bat.pace).abs() < 0.1);
            assert_eq!(bat.height, height);
        }
    }

    #[test]
    fn a_slime_climbing_or_on_the_flat_hops_at_its_own_pace() {
        let uphill = peak(240, 60.0, 100.0, 0.8, 30.0);
        let flat = Snow::new(240, 60.0);
        for (snow, what) in [(&uphill, "climbing"), (&flat, "flat")] {
            let mut m = heading(Kind::Slime, 75.0, 1.0, 3);
            for _ in 0..30 {
                m.step(DT, None, &ground(snow));
                assert!(!m.rolling(), "{what}");
            }
            assert!((m.center() - 75.0 - Kind::Slime.speed() * m.pace).abs() < 0.1, "{what}");
        }
    }

    /// The case fixed for the characters in #453.
    #[test]
    fn a_slime_rolls_into_a_dip_and_hops_out_of_it_without_ever_turning_back() {
        for (slope, far) in [(0.6, 30.0), (0.8, 40.0), (1.0, 60.0), (2.0, 60.0)] {
            // A valley between two peaks at `far` px each side of 120.
            let mut snow = Snow::new(240, 80.0);
            for i in 0..240 {
                let h = 10.0 + ((i as f32 - 120.0).abs().min(far) * slope).min(60.0);
                for _ in 0..h as i32 {
                    snow.add_grain(i as f32);
                }
            }
            let mut m = heading(Kind::Slime, 120.0 - far + 1.0, 1.0, 4);
            let mut rolled = false;
            for _ in 0..(40 * 30) {
                let was = m.x;
                m.step(DT, None, &ground(&snow));
                rolled |= m.rolling();
                assert!(m.x > was, "slope {slope}: stands or turns back at {was}");
            }
            assert!(rolled && m.center() > 240.0, "slope {slope}: ends at {}", m.center());
        }
    }

    #[test]
    fn a_rolling_slime_stops_at_the_warrior_at_any_scale_and_bites() {
        for view in [1.0, 2.0, 4.0] {
            let snow = peak(240, 60.0, 100.0, 0.8, 50.0);
            let mut m = heading(Kind::Slime, 100.0, 1.0, 5);
            let (mut rolled, mut bites) = (false, 0);
            for _ in 0..(8 * 30) {
                bites += m.step(DT, Some(140.0), &Ground { view, ..ground(&snow) }).is_some() as i32;
                rolled |= m.rolling();
                assert!(m.center() < 140.0, "view {view}: rolled over him");
            }
            assert!(rolled && !m.rolling() && bites > 0, "view {view}: {bites} bites");
        }
    }

    #[test]
    fn a_hit_stops_a_rolling_slime_and_costs_it_one_hp_like_any_other() {
        let snow = peak(240, 60.0, 100.0, 0.8, 30.0);
        let mut m = heading(Kind::Slime, 100.0, 1.0, 6);
        for _ in 0..10 {
            m.step(DT, None, &ground(&snow));
        }
        assert!(m.rolling());
        let (hp, x) = (m.hp, m.x);
        assert!(!m.hit(200.0));
        assert!(!m.rolling() && m.hp == hp - 1 && m.x < x, "knocked back");
    }

    #[test]
    fn walks_to_the_warrior_and_bites_on_a_cooldown() {
        let flat = Snow::new(240, 60.0);
        let mut m = Mob::new(Kind::Slime, 0.0, &mut Rng::new(1));
        let mut bites = 0;
        for _ in 0..(20 * 30) {
            if let Some(Event::Bite) = m.step(DT, Some(100.0), &ground(&flat)) {
                bites += 1;
            }
        }
        assert!((m.center() - 100.0).abs() <= m.reach + 1.0, "stopped within its own reach");
        assert!((5..=12).contains(&bites), "bites {bites}");
    }

    #[test]
    fn dies_after_enough_hits_and_disappears() {
        let flat = Snow::new(240, 60.0);
        let mut m = Mob::new(Kind::Bat, 50.0, &mut Rng::new(2));
        assert!(!m.hit(40.0));
        assert!(m.x > 50.0, "knocked back away from the sword");
        assert!(m.hit(40.0));
        assert!(!m.fighting());
        assert!(!m.hit(40.0), "can't kill twice");
        for _ in 0..30 {
            m.step(DT, Some(0.0), &ground(&flat));
        }
        assert!(!m.present());
    }

    #[test]
    fn each_mob_has_its_own_pace_rhythm_height_and_reach() {
        let mut rng = Rng::new(3);
        let bats: Vec<Mob> = (0..40).map(|_| Mob::new(Kind::Bat, 0.0, &mut rng)).collect();
        for b in &bats {
            assert!((0.8..=1.2).contains(&b.pace), "pace {}", b.pace);
            assert!((14.0..=26.0).contains(&b.height), "height {}", b.height);
            assert!((REACH.0..=REACH.1).contains(&b.reach), "reach {}", b.reach);
        }
        let spread = |f: fn(&Mob) -> f32| {
            let (lo, hi) = bats.iter().map(f).fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v), h.max(v)));
            hi - lo
        };
        assert!(spread(|m| m.pace) > 0.3, "not one shared speed");
        assert!(spread(|m| m.height) > 8.0, "not one flight height");
        assert!(spread(|m| m.phase) > 4.0, "wings and hover out of step");
    }

    #[test]
    fn mobs_of_a_kind_make_room_for_each_other_but_a_bat_may_pass_over_a_slime() {
        let mut rng = Rng::new(4);
        let mut mobs = vec![
            Mob::new(Kind::Slime, 50.0, &mut rng),
            Mob::new(Kind::Slime, 50.0, &mut rng),
            Mob::new(Kind::Slime, 51.0, &mut rng),
            Mob::new(Kind::Bat, 50.0, &mut rng),
        ];
        for _ in 0..60 {
            separate(&mut mobs, 1.0 / 30.0);
        }
        let mut slimes: Vec<f32> = mobs[..3].iter().map(Mob::center).collect();
        slimes.sort_by(f32::total_cmp);
        for w in slimes.windows(2) {
            assert!(w[1] - w[0] >= Kind::Slime.width() as f32, "slimes still overlap: {slimes:?}");
        }
        assert_eq!(mobs[3].x, 50.0, "a bat flies over the slimes, no need to move");
    }

    #[test]
    fn making_room_is_gradual_not_a_jump() {
        let mut rng = Rng::new(5);
        let mut mobs = vec![Mob::new(Kind::Slime, 50.0, &mut rng), Mob::new(Kind::Slime, 50.0, &mut rng)];
        separate(&mut mobs, 1.0 / 30.0);
        let moved = (mobs[0].x - 50.0).abs().max((mobs[1].x - 50.0).abs());
        assert!(moved > 0.0 && moved <= SEPARATION_SPEED / 30.0 + 1e-4, "moved {moved}");
    }
}
