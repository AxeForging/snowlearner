//! The phoenix (#388), one form of the fire mage's spell: a bird of fire
//! that flies a high arc and dives on the frost mage. One sprite for every
//! tier (a 1-bit sprite cannot shrink); the tier shows in its tail of fire
//! and its glow. Its long tail keeps it from reading as the ice owl.

use super::pyro::Spell;
use crate::render::canvas::{Canvas, Rgba, bayer, hex};

const PAL: &[(char, Rgba)] = &[('W', hex(0xfff4b0)), ('Y', hex(0xffc13d)), ('O', hex(0xff7a2a)), ('R', hex(0xd93a2a))];
/// Wings up and down, facing right; its center is the middle of the body.
const UP: &[&str] = &["R.......R", "OY.....YO", ".OYY.YYO.", "..OYWYO..", "...YWW...", "....O...."];
const DOWN: &[&str] = &[".........", "...YWW...", "..OYWYO..", ".OYY.YYO.", "OY.....YO", "R...O...R"];
const W: i32 = 9;
const H: i32 = 6;

/// Tail length (px) by tier.
fn tail(spell: Spell) -> i32 {
    3 + 2 * spell.radius()
}

/// The bird at (`x`, `y`), flying toward `dir` (±1), its tail trailing back
/// along `back` (the way it came, a unit vector).
pub fn draw(c: &mut Canvas, spell: Spell, (x, y): (f32, f32), dir: f32, back: (f32, f32), time: f32) {
    // A faint, dark halo: the bird itself must stay readable inside it.
    c.glow(x, y, 4.0 + 2.0 * spell.radius() as f32, 0.3, hex(0xd93a2a));
    let len = tail(spell);
    for i in 1..=len {
        let off = (i + W / 2) as f32; // from just behind its body
        let (tx, ty) = (x + back.0 * off, y + back.1 * off);
        let (px, py) = (tx.round() as i32, ty.round() as i32);
        if 1.0 - i as f32 / (len as f32 + 1.0) > bayer(px, py) * 0.9 {
            c.set(px, py, hex([0xffc13d, 0xff7a2a, 0xd93a2a][(i as usize * 3 / (len as usize + 1)).min(2)]));
        }
    }
    let wings = [UP, DOWN][(time * 10.0) as usize % 2];
    c.sprite(wings, PAL, x.round() as i32 - W / 2, y.round() as i32 - H / 2, dir < 0.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(c: &Canvas) -> usize {
        assert!(c.bytes().chunks(4).all(|p| p[3] == 0 || p[3] == 255), "1-bit alpha");
        c.bytes().chunks(4).filter(|p| p[3] == 255).count()
    }

    #[test]
    fn a_bird_with_a_tail_of_fire_longer_by_tier() {
        let mut sizes = vec![];
        for spell in [Spell::Spark, Spell::Fireball, Spell::Blaze] {
            let mut c = Canvas::new(60, 40);
            draw(&mut c, spell, (40.0, 20.0), 1.0, (-1.0, 0.0), 0.0);
            assert!(c.opaque_in(36, 17, 9, 6) >= 16, "{spell:?}: the bird");
            assert!(c.opaque_in(26, 19, 10, 2) >= 3, "{spell:?}: its tail behind it");
            sizes.push(lit(&c));
        }
        assert!(sizes.windows(2).all(|w| w[0] < w[1]), "more fire by tier: {sizes:?}");
    }
}
