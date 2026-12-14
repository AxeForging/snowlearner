//! The flame wave (#388), one form of the fire mage's spell: a flame runs
//! just above the snow from the fire mage to the frost mage, leaving a trail
//! that dies out fast, and rears up at the end to hit him mid-body. Taller by
//! tier; drawn only, the snow it skims is not melted (the hit melts it all).

use super::pyro::Spell;
use crate::render::canvas::{Canvas, bayer, hex};

/// How far over the snow it runs (px).
pub const SKIM: f32 = 2.0;
/// Share of the flight it runs along the snow before rearing up.
pub const REAR: f32 = 0.8;
/// How long its trail lasts (s).
pub const TRAIL_S: f32 = 0.3;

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
