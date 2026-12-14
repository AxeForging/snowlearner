//! Coruja de gelo: once the snow is deep, the frost mage now and then summons
//! one ice owl. It flies across the screen dropping snowballs that pile up
//! more snow, then leaves through the far side. The warrior may shoot at it
//! once per pass (#385): a hit only startles it, a jolt, quick flaps and a
//! few feathers, and it flies on along the same course dropping the same snow.

use super::ice::ICE_PAL;
use crate::render::canvas::{Canvas, Rgba, hex};

/// How far the pile must be toward the ice line (`Scene::pile_level`) before
/// the mage can summon the owl: deep snow, but before the pile freezes over.
pub const PILE_LEVEL: f32 = 0.6;
/// Seconds between summons (± 20%, seeded by the scene).
pub const EVERY: f32 = 50.0;
/// Snowballs in the air at once, at most.
pub const MAX_SNOWBALLS: usize = 3;
/// An owl's snowball as drawn; it leaves just this on the pile (#180).
pub const SNOWBALL: &[&str] = &[".L.", "LWC", ".D."];

const SPEED: f32 = 38.0;
const THROW_EVERY: f32 = 0.9;
const WIDTH: i32 = 9;
const GRAVITY: f32 = 90.0;
/// How long a hit shows on the owl (s): the jolt up and the quick flaps.
pub const STARTLE_S: f32 = 0.6;
/// The jolt up when hit (px), easing back over `STARTLE_S`.
const JOLT: f32 = 5.0;
/// Feathers knocked loose by a hit, drifting down for `FEATHER_S` (s).
const FEATHERS: usize = 7;
const FEATHER_S: f32 = 1.4;

const PAL: &[(char, Rgba)] = &[
    ('W', hex(0xffffff)),
    ('L', hex(0xc8f4ff)),
    ('C', hex(0x8ad8f5)),
    ('D', hex(0x4ea2d8)),
    ('E', hex(0x141028)),
    ('Y', hex(0xffd64a)),
];
const WINGS_UP: &[&str] =
    &["D.......D", "CD.....DC", "LCDWWWDCL", ".LWEWEWL.", "..WWYWW..", "..LWWWL..", "...LCL...", "...D.D..."];
const WINGS_DOWN: &[&str] =
    &["...WWW...", "..WEWEW..", "..WWYWW..", "LCWWWWWCL", "CDLWWWLDC", "D..LCL..D", "...D.D..."];

pub struct Owl {
    pub x: f32,
    pub y: f32,
    pub dir: f32,
    t: f32,
    throw_in: f32,
    /// The warrior already shot at it on this pass (#385).
    pub shot_at: bool,
    /// Where it was hit and how long ago (s): drawing only, never its course.
    hit: Option<((f32, f32), f32)>,
}

impl Owl {
    /// Enters just off the left or right edge of a `w`-wide screen at height `y`.
    pub fn new(from_left: bool, w: f32, y: f32) -> Self {
        let (x, dir) = if from_left { (-(WIDTH as f32), 1.0) } else { (w, -1.0) };
        Owl { x, y, dir, t: 0.0, throw_in: THROW_EVERY * 0.5, shot_at: false, hit: None }
    }

    /// Flies on; returns where a snowball leaves its talons, only while on screen.
    pub fn step(&mut self, dt: f32, w: f32) -> Option<(f32, f32)> {
        self.t += dt;
        if let Some((_, since)) = &mut self.hit {
            *since += dt;
        }
        self.x += self.dir * SPEED * dt;
        self.throw_in -= dt;
        let on_screen = self.x >= 0.0 && self.x <= w - WIDTH as f32;
        if self.throw_in <= 0.0 && on_screen {
            self.throw_in = THROW_EVERY;
            return Some((self.x + WIDTH as f32 / 2.0, self.y + 8.0));
        }
        None
    }

    /// Where an arrow aims: the middle of its body.
    pub fn center(&self) -> (f32, f32) {
        (self.x + WIDTH as f32 / 2.0, self.y + 4.0)
    }

    /// An arrow hit it: it jolts and loses a few feathers, nothing else.
    pub fn startle(&mut self) {
        self.hit = Some((self.center(), 0.0));
    }

    /// Still showing the hit.
    pub fn startled(&self) -> bool {
        self.hit.is_some_and(|(_, since)| since < STARTLE_S)
    }

    /// Out through the far side.
    pub fn gone(&self, w: f32) -> bool {
        (self.dir > 0.0 && self.x > w) || (self.dir < 0.0 && self.x < -(WIDTH as f32))
    }

    pub fn draw(&self, c: &mut Canvas) {
        let bob = (self.t * 6.0).sin() * 1.5;
        let shock = self.hit.map_or(0.0, |(_, since)| (1.0 - since / STARTLE_S).max(0.0));
        let flaps = if shock > 0.0 { 14.0 } else { 5.0 };
        // By index, not `if … else`: that form made rustc run out of memory on Windows.
        let wings = [WINGS_UP, WINGS_DOWN][(self.t * flaps) as usize % 2];
        let y = self.y + bob - JOLT * shock;
        c.sprite(wings, PAL, self.x.round() as i32, y.round() as i32, self.dir < 0.0);
        self.draw_feathers(c);
    }

    /// Feathers fanning out from where it was hit, then drifting down and
    /// swaying; a fixed pattern, so a hit never draws on the scene's dice.
    fn draw_feathers(&self, c: &mut Canvas) {
        let Some(((x, y), since)) = self.hit.filter(|&(_, since)| since < FEATHER_S) else {
            return;
        };
        for i in 0..FEATHERS {
            let k = i as f32 / (FEATHERS - 1) as f32 - 0.5;
            let spread = 1.0 - (-since * 4.0).exp();
            let fx = x + k * 16.0 * spread + (since * 5.0 + i as f32).sin() * 1.5;
            let fy = y - 3.0 * spread + since * (10.0 + i as f32 % 3.0 * 3.0);
            let col = [PAL[0].1, PAL[1].1, PAL[2].1][i % 3];
            let (fx, fy) = (fx.round() as i32, fy.round() as i32);
            c.set(fx, fy, col);
            c.set(fx + 1, fy, col);
        }
    }
}

/// A snowball the owl drops: falls in an arc and adds snow where it lands.
pub struct Snowball {
    pub x: f32,
    pub y: f32,
    vx: f32,
    vy: f32,
}

impl Snowball {
    pub fn new((x, y): (f32, f32), dir: f32) -> Self {
        Snowball { x, y, vx: dir * SPEED * 0.6, vy: 0.0 }
    }

    pub fn step(&mut self, dt: f32) {
        self.vy += GRAVITY * dt;
        self.x += self.vx * dt;
        self.y += self.vy * dt;
    }

    pub fn draw(&self, c: &mut Canvas) {
        let (x, y) = (self.x.round() as i32, self.y.round() as i32);
        c.sprite(SNOWBALL, ICE_PAL, x - 1, y - 1, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::font;

    #[test]
    fn crosses_the_screen_dropping_snowballs_then_leaves() {
        let mut o = Owl::new(true, 200.0, 20.0);
        let dt = 1.0 / 30.0;
        let mut drops = Vec::new();
        let mut steps = 0;
        while !o.gone(200.0) {
            if let Some(p) = o.step(dt, 200.0) {
                drops.push(p);
            }
            steps += 1;
            assert!(steps < 30 * 20, "never leaves");
        }
        assert!(drops.len() >= 4, "snowballs along the way: {}", drops.len());
        assert!(drops.iter().all(|&(x, _)| (0.0..=200.0).contains(&x)), "only while on screen");
        assert!(drops.windows(2).all(|w| w[1].0 > w[0].0), "spread across, left to right");
    }

    #[test]
    fn from_the_right_it_flies_left_and_leaves_on_the_left() {
        let mut o = Owl::new(false, 200.0, 20.0);
        for _ in 0..(30 * 10) {
            o.step(1.0 / 30.0, 200.0);
        }
        assert!(o.gone(200.0));
        assert!(o.x < 0.0);
    }

    #[test]
    fn a_hit_startles_it_with_feathers_but_its_course_and_snowballs_stay_the_same() {
        let (mut calm, mut hit) = (Owl::new(true, 200.0, 20.0), Owl::new(true, 200.0, 20.0));
        let dt = 1.0 / 30.0;
        let lit = |o: &Owl| {
            let mut c = Canvas::new(200, 60);
            o.draw(&mut c);
            assert!(c.bytes().chunks(4).all(|p| p[3] == 0 || p[3] == 255), "1-bit alpha");
            c.bytes().chunks(4).filter(|p| p[3] == 255).count()
        };
        for frame in 0..(30 * 8) {
            if frame == 60 {
                hit.startle();
                assert!(hit.startled());
            }
            if frame == 66 {
                assert!(lit(&hit) > lit(&calm), "feathers around it");
            }
            assert_eq!(calm.step(dt, 200.0), hit.step(dt, 200.0), "the same snowballs, frame {frame}");
            assert_eq!((calm.x, calm.y), (hit.x, hit.y), "the same course");
        }
        assert!(!hit.startled(), "it gets over it");
    }

    #[test]
    fn a_snowball_falls() {
        let mut b = Snowball::new((50.0, 10.0), 1.0);
        for _ in 0..30 {
            b.step(1.0 / 30.0);
        }
        assert!(b.y > 40.0 && b.x > 50.0);
    }

    #[test]
    fn the_summon_line_is_pt_br_the_font_can_draw() {
        assert!(font::supports(crate::lang::T::MageOwl.get(crate::lang::Native::En)));
    }
}
