//! Meteor rain (#397, #431, #559), one form of the fire mage's spell: burning
//! rocks fall from the sky one after another, slanting in from the fire mage's
//! side. Each one strikes its own slice of the screen, from his side to the
//! other, and digs a crater there; the last one strikes the frost mage. The
//! first lands when the fireball would have, the others `gap` apart, so each
//! strike is heard on its own. A rain, not the comet (the streak reward):
//! several small rocks in turn instead of one great body; the tier shows in
//! how many fall and how big they are.
//!
//! Times here are seconds since the first rock strikes, negative before it.

use super::pyro::Spell;
use super::rng::Rng;
use crate::render::canvas::{Canvas, Rgba, bayer, hex};

/// Seconds a rock takes to fall: the fireball's shortest flight, so the first
/// one never enters before the spell leaves his hands.
const FALL_S: f32 = 0.5;
/// Every rock but the last strikes at least this far from the frost mage
/// (px): the widest crater's radius, so only the last one digs under him.
const CLEAR: f32 = 24.0;
/// No rock strikes closer than this to the screen's edge (px).
const EDGE: f32 = 3.0;
/// Sideways drift for every px of drop, away from the fire mage's side.
const SLANT: f32 = 0.35;
/// The tail's colours, hot to cool.
const TAIL: [u32; 3] = [0xffc13d, 0xff7a2a, 0xd93a2a];

/// Seconds between two rocks.
fn gap(spell: Spell) -> f32 {
    match spell {
        Spell::Spark => 0.35,
        Spell::Fireball => 0.28,
        Spell::Blaze => 0.20,
    }
}

/// The crater a rock digs: its radius and its depth at the middle (px). The
/// sides stay gentler than `slide::SLOPE`, so nobody slides into one.
pub fn crater(spell: Spell) -> (f32, f32) {
    match spell {
        Spell::Spark => (16.0, 6.0),
        Spell::Fireball => (20.0, 8.0),
        Spell::Blaze => (24.0, 10.0),
    }
}

/// How far a rock reaches from its center (px): 3, 5 and 7 px across.
fn half(spell: Spell) -> i32 {
    spell.radius()
}

/// One rain on its way: which rocks entered, where they strike, how many did.
pub struct Rain {
    spell: Spell,
    /// Away from the fire mage: 1 = he is on the left.
    dir: f32,
    /// How wide the scene is (px).
    width: f32,
    /// Where each rock but the last strikes, picked as it enters.
    spots: Vec<f32>,
    struck: usize,
    /// What each rock melts (px of snow), fixed as the first one strikes.
    pub share: Option<f32>,
}

impl Rain {
    /// `spell` thrown from `from` at the frost mage at `to`, on a scene
    /// `width` px wide.
    pub fn new(spell: Spell, from: f32, to: f32, width: f32) -> Self {
        let dir = if to >= from { 1.0 } else { -1.0 };
        Rain { spell, dir, width, spots: Vec::new(), struck: 0, share: None }
    }

    pub fn rocks(&self) -> usize {
        self.spell.embers()
    }

    fn strikes_at(&self, i: usize) -> f32 {
        gap(self.spell) * i as f32
    }

    /// Picks where the rocks entering by `t` strike, with the frost mage at
    /// `him` walking at `walk` px/s: as late as it can, so he has little time
    /// to walk under one.
    pub fn enter(&mut self, t: f32, him: f32, walk: f32, rng: &mut Rng) {
        while self.spots.len() + 1 < self.rocks() && t >= self.strikes_at(self.spots.len()) - FALL_S {
            let x = self.spot(him, CLEAR + walk * FALL_S, rng);
            self.spots.push(x);
        }
    }

    /// A random column of the next rock's slice of the screen, at least
    /// `clear` px from `him` and a crater's radius from the rock before (two
    /// closer ones would add up to a slope steep enough to slide down). On a
    /// scene too narrow for both, the column farthest from him.
    fn spot(&self, him: f32, clear: f32, rng: &mut Rng) -> f32 {
        let width = self.width;
        let (i, n) = (self.spots.len(), self.rocks() - 1);
        let k = if self.dir > 0.0 { i } else { n - 1 - i };
        let edge = |k: usize| (width * k as f32 / n as f32).ceil() as i32;
        let slice = || (edge(k)..edge(k + 1)).map(|x| x as f32).filter(|x| (EDGE..=width - 1.0 - EDGE).contains(x));
        let apart = |x: f32| self.spots.last().is_none_or(|&s| (x - s).abs() >= crater(self.spell).0);
        let free: Vec<f32> = slice().filter(|&x| (x - him).abs() >= clear && apart(x)).collect();
        if !free.is_empty() {
            return *rng.pick(&free);
        }
        slice().max_by(|a, b| (a - him).abs().total_cmp(&(b - him).abs())).unwrap_or(width / 2.0)
    }

    /// The next rock to strike by `t`, once each: its number, and whether it is the last.
    pub fn strike(&mut self, t: f32) -> Option<(usize, bool)> {
        if self.over() || t < self.strikes_at(self.struck) {
            return None;
        }
        self.struck += 1;
        Some((self.struck - 1, self.over()))
    }

    /// Every rock struck.
    pub fn over(&self) -> bool {
        self.struck >= self.rocks()
    }

    /// Seconds from `t` until the last rock strikes.
    pub fn left(&self, t: f32) -> f32 {
        (self.strikes_at(self.rocks() - 1) - t).max(0.0)
    }

    /// Where rock `i` strikes: on the snow (`ground` is its top), the last one
    /// on `him`. None before its place is picked.
    pub fn landing(&self, i: usize, him: (f32, f32), ground: impl Fn(f32) -> f32) -> Option<(f32, f32)> {
        if i + 1 >= self.rocks() {
            return Some(him);
        }
        self.spots.get(i).map(|&x| (x, ground(x) - 1.0))
    }

    /// Rock `i` at `t` and the unit vector back up its path, or None before it
    /// enters and after it struck. It comes from above the top of the scene,
    /// on the fire mage's side but never from beyond the edge, where it would
    /// fall unseen, and gathers speed as it falls.
    fn rock(&self, i: usize, t: f32, him: (f32, f32), ground: impl Fn(f32) -> f32) -> Option<((f32, f32), (f32, f32))> {
        let k = (t - self.strikes_at(i)) / FALL_S + 1.0;
        if !(0.0..1.0).contains(&k) {
            return None;
        }
        let k = k * (0.4 + 0.6 * k);
        let land = self.landing(i, him, ground)?;
        let drop = land.1 + (2 * half(self.spell) + 3) as f32;
        let enters = (land.0 - self.dir * SLANT * drop).clamp(0.0, self.width);
        let (bx, by) = (enters - land.0, -drop);
        let d = bx.hypot(by).max(0.01);
        Some(((land.0 + bx * (1.0 - k), land.1 + by * (1.0 - k)), (bx / d, by / d)))
    }

    /// The rain at `t`: every rock falling, its tail trailing back up its path.
    pub fn draw(&self, c: &mut Canvas, t: f32, him: (f32, f32), ground: impl Fn(f32) -> f32) {
        let h = half(self.spell);
        let len = 3 + 2 * h;
        let (hot, warm, cool) = (hex(0xfff4b0), hex(TAIL[0]), hex(TAIL[1]));
        for i in self.struck..self.rocks() {
            let Some(((x, y), (bx, by))) = self.rock(i, t, him, &ground) else { continue };
            // A solid tail near the rock, as wide as it, dithered as it cools.
            for t in 1..=len {
                let off = (t + h) as f32;
                let (px, py) = ((x + bx * off).round() as i32, (y + by * off).round() as i32);
                let color = hex(TAIL[(t as usize * 3 / (len as usize + 1)).min(2)]);
                if t <= len / 2 + 1 || 1.0 - t as f32 / (len as f32 + 1.0) > bayer(px, py) * 0.9 {
                    c.set(px, py, color);
                }
                if t <= len / 2 {
                    for w in 1..h.max(1) + 1 {
                        let w = w as f32 * 0.7;
                        c.set((px as f32 - by * w).round() as i32, (py as f32 + bx * w).round() as i32, color);
                        c.set((px as f32 + by * w).round() as i32, (py as f32 - bx * w).round() as i32, color);
                    }
                }
            }
            // A round rock: its body warm, its rim cooler, a white-hot core.
            let (rx, ry) = (x.round() as i32, y.round() as i32);
            for dy in -h..=h {
                for dx in -h..=h {
                    let d = dx.abs() + dy.abs();
                    let color: Rgba = if d < h || h == 1 { warm } else { cool };
                    c.set(rx + dx, ry + dy, color);
                }
            }
            c.set(rx, ry, hot);
            if h >= 2 {
                c.set(rx + 1, ry, hot);
                c.set(rx, ry + 1, hot);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIERS: [Spell; 3] = [Spell::Spark, Spell::Fireball, Spell::Blaze];
    /// The frost mage's chest, the fire mage on the left.
    const HIM: (f32, f32) = (150.0, 68.0);
    const SNOW: f32 = 80.0;

    fn ground(_: f32) -> f32 {
        SNOW
    }

    /// A rain with every rock's place picked.
    fn rain(spell: Spell, seed: u64) -> Rain {
        let mut r = Rain::new(spell, 20.0, HIM.0, 320.0);
        r.enter(5.0, HIM.0, 0.0, &mut Rng::new(seed));
        r
    }

    fn lit(c: &Canvas) -> usize {
        assert!(c.bytes().chunks(4).all(|p| p[3] == 0 || p[3] == 255), "1-bit alpha");
        c.bytes().chunks(4).filter(|p| p[3] == 255).count()
    }

    #[test]
    fn rocks_strike_in_turn_once_each_and_the_last_one_on_him() {
        for spell in TIERS {
            let mut r = rain(spell, 3);
            let n = r.rocks();
            assert_eq!(r.strike(-0.01), None, "{spell:?}: none before the fireball would");
            for i in 0..n {
                let at = gap(spell) * i as f32;
                assert_eq!(r.strike(at - 0.01), None, "{spell:?} rock {i}: not early");
                assert!((r.left(at) - gap(spell) * (n - 1 - i) as f32).abs() < 1e-5);
                assert_eq!(r.strike(at), Some((i, i == n - 1)), "{spell:?} rock {i}");
                assert_eq!(r.strike(at), None, "{spell:?} rock {i}: once");
            }
            assert!(r.over());
            assert_eq!(r.landing(n - 1, HIM, ground), Some(HIM));
            assert_eq!(r.landing(0, HIM, ground).unwrap().1, SNOW - 1.0, "{spell:?}: on the snow");
        }
    }

    #[test]
    fn places_are_seeded_and_picked_as_each_rock_enters() {
        let spots = |seed| rain(Spell::Blaze, seed).spots;
        assert_eq!(spots(4), spots(4), "the same for a seed");
        assert_ne!(spots(4), spots(5), "random");
        let mut r = Rain::new(Spell::Blaze, 20.0, HIM.0, 320.0);
        let mut rng = Rng::new(4);
        r.enter(-FALL_S - 0.01, HIM.0, 0.0, &mut rng);
        assert!(r.spots.is_empty(), "no rock yet");
        r.enter(-FALL_S + 0.01, HIM.0, 0.0, &mut rng);
        assert_eq!(r.spots.len(), 1, "the first one only");
    }

    #[test]
    fn they_sweep_from_the_fire_mages_side_to_the_other() {
        for (from, rises) in [(20.0, true), (300.0, false)] {
            let mut r = Rain::new(Spell::Blaze, from, HIM.0, 480.0);
            r.enter(5.0, HIM.0, 0.0, &mut Rng::new(2));
            assert!(r.spots.windows(2).all(|w| (w[1] > w[0]) == rises), "from {from}: {:?}", r.spots);
        }
    }

    #[test]
    fn they_fall_from_the_sky_slanting_away_from_the_fire_mage() {
        for spell in TIERS {
            let r = rain(spell, 3);
            for i in 0..r.rocks() {
                let enters = r.strikes_at(i) - FALL_S;
                assert!(r.rock(i, enters - 0.01, HIM, ground).is_none(), "{spell:?} rock {i}: not yet");
                let ((x0, y0), _) = r.rock(i, enters + 1e-3, HIM, ground).expect("enters");
                assert!(y0 < 0.0, "{spell:?} rock {i} enters above the scene: {y0}");
                let ((x1, y1), _) = r.rock(i, enters + FALL_S * 0.5, HIM, ground).expect("falls");
                assert!(y1 > y0 && x1 > x0, "{spell:?} rock {i}: down and away from him");
                let ((x2, y2), _) = r.rock(i, enters + FALL_S - 1e-3, HIM, ground).expect("about to strike");
                let (lx, ly) = r.landing(i, HIM, ground).unwrap();
                assert!((x2 - lx).hypot(y2 - ly) < 2.0, "{spell:?} rock {i}: ends where it strikes");
                assert!(r.rock(i, enters + FALL_S + 1e-3, HIM, ground).is_none(), "{spell:?} rock {i}: gone");
            }
        }
    }

    #[test]
    fn each_head_is_at_least_3x3_with_a_tail_behind_it() {
        for spell in TIERS {
            let r = rain(spell, 3);
            let t = -FALL_S * 0.4;
            let ((x, y), (bx, by)) = r.rock(0, t, HIM, ground).expect("falling");
            let mut c = Canvas::new(320, 100);
            r.draw(&mut c, t, HIM, ground);
            lit(&c);
            let (rx, ry) = (x.round() as i32, y.round() as i32);
            assert_eq!(c.opaque_in(rx - 1, ry - 1, 3, 3), 9, "{spell:?}: a solid 3x3 head");
            // Behind it, up the way it came.
            let off = (half(spell) + 3) as f32;
            let (tx, ty) = ((x + bx * off).round() as i32, (y + by * off).round() as i32);
            assert!(ty < ry - half(spell), "{spell:?}: the tail is above the head");
            assert!(c.opaque_in(tx - 1, ty - 1, 3, 3) >= 3, "{spell:?}: a tail behind the head");
        }
    }

    #[test]
    fn more_and_bigger_rocks_by_tier() {
        let mut sizes = vec![];
        for spell in TIERS {
            let r = rain(spell, 3);
            let mut c = Canvas::new(320, 100);
            for step in 0..=60 {
                r.draw(&mut c, -FALL_S + step as f32 / 40.0, HIM, ground);
            }
            sizes.push(lit(&c));
        }
        assert!(sizes.windows(2).all(|w| w[0] < w[1]), "more fire by tier: {sizes:?}");
    }
}
