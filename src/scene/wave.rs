//! The flame wave (#388), one form of the fire mage's spell: a flame runs
//! just above the snow from the fire mage to the frost mage, leaving a trail
//! that dies out fast, and rears up at the end to hit him mid-body. Taller by
//! tier. It melts a shallow path behind it as it runs (#561, `Trench`), which
//! the hit takes off what the fireball would have melted.

use super::pyro::Spell;
use super::snow::Snow;
use crate::render::canvas::{Canvas, bayer, hex};

/// How far over the snow it runs (px).
pub const SKIM: f32 = 2.0;
/// Share of the flight it runs along the snow before rearing up.
pub const REAR: f32 = 0.8;
/// How long its trail lasts (s).
pub const TRAIL_S: f32 = 0.3;

/// How deep its path is at the deepest (px). Never above 6, on any pile.
pub const TRENCH_DEPTH: f32 = 4.0;
/// The most of what the fireball would melt that the path may take.
pub const TRENCH_SHARE: f32 = 0.4;
/// Columns a path edge takes to reach its depth: gentler than `slide::SLOPE`
/// at 0.5 px a column, so no edge starts a slide.
pub const TRENCH_RAMP: f32 = 12.0;
/// How far behind the flame the path begins (px): the snow under it is whole.
pub const TRENCH_LAG: f32 = 6.0;

/// The path a flame melts as it runs (#561): shallow, from where it set out to
/// where it lands, and never more than `TRENCH_SHARE` of the `worth` the hit
/// would otherwise have melted. It is a function of how far the flame has run,
/// so what a column loses in a step is the profile's difference between the
/// two fronts: no frame length skips a column or loses a px of melt.
pub struct Trench {
    start: f32,
    dir: f32,
    len: f32,
    worth: f32,
    scale: f32,
    front: f32,
    taken: f32,
}

impl Trench {
    /// The path from `from` to `to` over `snow`, the hit being worth `worth` px.
    pub fn new(from: f32, to: f32, worth: f32, snow: &Snow) -> Self {
        let mut t = Trench {
            start: from,
            dir: if to >= from { 1.0 } else { -1.0 },
            len: (to - from).abs(),
            worth,
            scale: 0.0,
            front: 0.0,
            taken: 0.0,
        };
        let all: f32 =
            t.columns(0.0, t.len).into_iter().map(|(i, u)| t.depth(u, t.len).min(snow.height_at(i as f32))).sum();
        if all > 0.0 {
            t.scale = (TRENCH_SHARE * worth / all).min(1.0);
        }
        t
    }

    /// The columns whose distance along the path lies in `lo..=hi`: (column, distance).
    fn columns(&self, lo: f32, hi: f32) -> Vec<(usize, f32)> {
        let (a, b) = (self.start + self.dir * lo, self.start + self.dir * hi);
        let last = a.max(b).floor();
        if last < 0.0 {
            return Vec::new();
        }
        (a.min(b).ceil().max(0.0) as usize..=last as usize).map(|i| (i, (i as f32 - self.start) * self.dir)).collect()
    }

    /// How deep the path is `u` px from where it starts, with the flame `front` px along.
    fn depth(&self, u: f32, front: f32) -> f32 {
        TRENCH_DEPTH * (u / TRENCH_RAMP).min((front - TRENCH_LAG - u) / TRENCH_RAMP).clamp(0.0, 1.0)
    }

    /// The flame is now at `x`: melts what its front has just uncovered.
    pub fn advance(&mut self, x: f32, snow: &mut Snow) {
        let front = ((x - self.start) * self.dir).clamp(0.0, self.len);
        if front <= self.front {
            return;
        }
        let (old, lo) = (self.front, (self.front - TRENCH_LAG - TRENCH_RAMP).max(0.0));
        let wants: Vec<(usize, f32)> = self
            .columns(lo, front)
            .into_iter()
            .map(|(i, u)| (i, self.scale * (self.depth(u, front) - self.depth(u, old))))
            .filter(|w| w.1 > 0.0)
            .collect();
        self.taken += snow.carve(&wants, TRENCH_SHARE * self.worth - self.taken);
        self.front = front;
    }

    /// What the hit still has to melt (px), the path's share taken off.
    pub fn rest(&self) -> f32 {
        (self.worth - self.taken).max(0.0)
    }

    /// What the path has melted so far (px).
    pub fn taken(&self) -> f32 {
        self.taken
    }
}

/// Flame height (px) by tier.
fn tall(spell: Spell) -> f32 {
    4.0 + 2.0 * spell.radius() as f32
}

/// The flame's tongue at (`x`, `y`) (its base), leaning back against `dir` (±1).
pub fn draw(c: &mut Canvas, spell: Spell, (x, y): (f32, f32), dir: f32, time: f32) {
    let h = tall(spell);
    let (bx, by) = (x.round() as i32, y.round() as i32);
    for i in 0..h as i32 {
        let k = i as f32 / h;
        let half = ((1.0 - k) * (2.0 + spell.radius() as f32 * 0.5)).round() as i32;
        let lean = (-dir * k * 3.0 + (time * 18.0 + i as f32).sin() * k).round() as i32;
        for dx in -half..=half {
            let core = dx.abs() < half.max(1);
            if core || 0.5 > bayer(bx + dx + lean, by - i) {
                let col = if k < 0.3 && dx.abs() <= half / 2 {
                    0xfff4b0
                } else if k < 0.7 {
                    0xffc13d
                } else {
                    0xff7a2a
                };
                c.set(bx + dx + lean, by - i, hex(col));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flame_taller_by_tier_in_one_bit() {
        let mut heights = vec![];
        for spell in [Spell::Spark, Spell::Fireball, Spell::Blaze] {
            let mut c = Canvas::new(40, 30);
            draw(&mut c, spell, (20.0, 25.0), 1.0, 0.0);
            assert!(c.bytes().chunks(4).all(|p| p[3] == 0 || p[3] == 255), "1-bit alpha");
            assert_eq!(c.opaque_in(0, 26, 40, 4), 0, "{spell:?}: nothing under its base");
            heights.push((0..30).filter(|&y| c.opaque_in(0, y, 40, 1) > 0).count());
        }
        assert!(heights.windows(2).all(|w| w[0] < w[1]), "taller by tier: {heights:?}");
    }
}
