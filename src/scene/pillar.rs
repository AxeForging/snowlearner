//! The fire pillar (#388), one form of the fire mage's spell: a crack glows
//! on the snow under the frost mage while the spell is on its way, then, in
//! the last moment of the flight, a column of fire rises out of it and lands
//! the hit. Taller and wider by tier; drawn only, it touches no snow.

use super::pyro::Spell;
use crate::render::canvas::{Canvas, bayer, hex};

/// Share of the flight spent on the crack; the column rises over the rest.
pub const CRACK: f32 = 0.55;

/// Column width and height (px) by tier.
fn size(spell: Spell) -> (i32, f32) {
    match spell {
        Spell::Spark => (3, 16.0),
        Spell::Fireball => (5, 24.0),
        Spell::Blaze => (7, 30.0),
    }
}

/// The pillar at `k` of the flight (0..1), under (`x`, `ground`).
pub fn draw(c: &mut Canvas, spell: Spell, x: f32, ground: f32, k: f32, time: f32) {
    let (w, tall) = size(spell);
    let (cx, gy) = (x.round() as i32, ground.round() as i32);
    // The crack: a glowing line on the snow, spreading out from under him.
    let half = ((k / CRACK).min(1.0) * (w as f32 * 2.0 + 4.0)) as i32;
    for dx in -half..=half {
        let fade = 1.0 - dx.abs() as f32 / (half as f32 + 1.0);
        if fade > bayer(cx + dx, gy) * 0.8 {
            c.set(cx + dx, gy, hex(if dx.abs() <= w / 2 { 0xffc13d } else { 0xff7a2a }));
        }
    }
    if k < CRACK {
        return;
    }
    // The column: solid in the middle, dithered at its edges and its top, flickering.
    let up = ((k - CRACK) / (1.0 - CRACK)).min(1.0) * tall;
    let top = gy - up.round() as i32;
    for y in top..gy {
        let from_top = (y - top) as f32 / up.max(1.0);
        for dx in -(w / 2) - 1..=w / 2 + 1 {
            let edge = dx.abs() > w / 2;
            let flick = ((time * 20.0 + y as f32 * 0.7).sin() * 0.5 + 0.5) * 0.3;
            let solid = if edge { 0.35 - flick } else { 0.6 + from_top };
            if solid > bayer(cx + dx, y) {
                let col = if dx.abs() <= w / 4 {
                    0xfff4b0
                } else if edge {
                    0xd93a2a
                } else {
                    0xff7a2a
                };
                c.set(cx + dx, y, hex(col));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(c: &Canvas) -> usize {
        assert!(c.bytes().chunks(4).all(|p| p[3] == 0 || p[3] == 255), "1-bit alpha");
        c.bytes().chunks(4).filter(|p| p[3] == 255).count()
    }

    #[test]
    fn a_crack_first_then_a_column_taller_and_wider_by_tier() {
        let mut heights = vec![];
        for spell in [Spell::Spark, Spell::Fireball, Spell::Blaze] {
            let mut crack = Canvas::new(80, 60);
            draw(&mut crack, spell, 40.0, 50.0, CRACK * 0.8, 0.0);
            assert!(lit(&crack) > 0 && crack.opaque_in(0, 0, 80, 50) == 0, "{spell:?}: only the crack, on the snow");
            let mut full = Canvas::new(80, 60);
            draw(&mut full, spell, 40.0, 50.0, 1.0, 0.0);
            let rows = (0..50).filter(|&y| full.opaque_in(0, y, 80, 1) > 0).count();
            assert!(lit(&full) > lit(&crack), "{spell:?}: the column");
            heights.push(rows);
        }
        assert!(heights.windows(2).all(|w| w[0] < w[1]), "taller by tier: {heights:?}");
    }
}
