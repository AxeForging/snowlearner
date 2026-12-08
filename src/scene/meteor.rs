//! Meteor rain (#397), one form of the fire mage's spell: a rapid volley of
//! small burning rocks from his staff that fans out and closes on the frost
//! mage, every rock landing on the same point at the fireball's instant.
//! Nothing starts or flies above the frost mage's head, so it never falls from
//! the sky like the comet (the streak reward): the tier shows in how many
//! rocks fly, their size and their tails.

use super::pyro::Spell;
use crate::render::canvas::{Canvas, Rgba, bayer, hex};

/// Share of the flight over which the rocks leave, one after another.
const VOLLEY: f32 = 0.4;
/// How far the paths bulge from the straight line (px), the first rock below
/// it, the last above.
const FAN: f32 = 8.0;
/// The tail's colours, hot to cool.
const TAIL: [u32; 3] = [0xffc13d, 0xff7a2a, 0xd93a2a];

/// Where the rocks leave from: on the staff at his hands, never above the
/// frost mage's head line `head_y`.
pub fn start(from: (f32, f32), head_y: f32) -> (f32, f32) {
    (from.0, from.1.max(head_y + 2.0))
}

/// How far a rock reaches above its center (px): a 2×2 spark, then round
/// rocks 3 and 5 px across.
fn half(spell: Spell) -> i32 {
    spell.radius() - 1
}

/// How far into the flight (0..1) rock `i` of `n` leaves.
fn leaves_at(i: usize, n: usize) -> f32 {
    if n < 2 { 0.0 } else { VOLLEY * i as f32 / (n - 1) as f32 }
}

/// Rock `i`'s place at the spell's progress `k`, or None before it leaves.
/// Every rock reaches `to` at `k = 1`; none flies above `head_y` or under the
/// snow (`ground`).
pub fn rock(
    spell: Spell,
    i: usize,
    (from, to): ((f32, f32), (f32, f32)),
    head_y: f32,
    k: f32,
    ground: impl Fn(f32) -> f32,
) -> Option<(f32, f32)> {
    let n = spell.embers();
    let s = leaves_at(i, n);
    if k < s {
        return None;
    }
    let ki = ((k - s) / (1.0 - s)).clamp(0.0, 1.0);
    let at = start(from, head_y);
    let bulge = if n < 2 { 0.0 } else { -FAN + 2.0 * FAN * i as f32 / (n - 1) as f32 };
    let x = at.0 + (to.0 - at.0) * ki;
    let y = at.1 + (to.1 - at.1) * ki - bulge * 4.0 * ki * (1.0 - ki);
    Some((x, y.min(ground(x) - 2.0).max(head_y + 1.0 + half(spell) as f32)))
}

/// The whole volley at `k`: each rock that has left, with its tail trailing
/// back along its path.
pub fn draw(
    c: &mut Canvas,
    spell: Spell,
    path: ((f32, f32), (f32, f32)),
    head_y: f32,
    k: f32,
    ground: impl Fn(f32) -> f32,
) {
    let ceiling = head_y.floor() as i32;
    let put = |c: &mut Canvas, x: i32, y: i32, color: Rgba| {
        if y > ceiling {
            c.set(x, y, color);
        }
    };
    let len = 1 + 2 * spell.radius();
    let (hot, warm) = (hex(0xfff4b0), hex(TAIL[0]));
    for i in 0..spell.embers() {
        let Some((x, y)) = rock(spell, i, path, head_y, k, &ground) else { continue };
        let before = rock(spell, i, path, head_y, (k - 0.05).max(0.0), &ground).unwrap_or(start(path.0, head_y));
        let (bx, by) = (before.0 - x, before.1 - y);
        let d = bx.hypot(by).max(0.01);
        let (bx, by) = (bx / d, by / d);
        // A solid tail near the rock, dithered as it cools.
        for t in 1..=len {
            let off = (t + half(spell)) as f32;
            let (px, py) = ((x + bx * off).round() as i32, (y + by * off).round() as i32);
            let color = hex(TAIL[(t as usize * 3 / (len as usize + 1)).min(2)]);
            if t <= len / 2 + 1 || 1.0 - t as f32 / (len as f32 + 1.0) > bayer(px, py) * 0.9 {
                put(c, px, py, color);
            }
            // As wide as the rock where it leaves it: a meteor, not a dart.
            if t <= len / 2 && half(spell) > 0 {
                put(c, (px as f32 - by).round() as i32, (py as f32 + bx).round() as i32, color);
                put(c, (px as f32 + by).round() as i32, (py as f32 - bx).round() as i32, color);
            }
        }
        let (rx, ry) = (x.round() as i32, y.round() as i32);
        let h = half(spell);
        if h == 0 {
            for (dx, dy) in [(1, 0), (0, 1), (1, 1)] {
                put(c, rx + dx, ry + dy, warm);
            }
        } else {
            for dy in -h..=h {
                for dx in -h..=h {
                    // A round rock: its body warm, its corners cooler.
                    let d = dx.abs() + dy.abs();
                    if d <= h {
                        put(c, rx + dx, ry + dy, warm);
                    } else if d <= h + 1 {
                        put(c, rx + dx, ry + dy, hex(TAIL[1]));
                    }
                }
            }
        }
        put(c, rx, ry, hot);
        if h == 2 {
            put(c, rx + 1, ry, hot);
            put(c, rx, ry + 1, hot);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIERS: [Spell; 3] = [Spell::Spark, Spell::Fireball, Spell::Blaze];
    // The fire mage's staff top is above the frost mage's head, as on level ground.
    const PATH: ((f32, f32), (f32, f32)) = ((20.0, 52.0), (150.0, 68.0));
    const HEAD: f32 = 58.0;

    fn ground(_: f32) -> f32 {
        80.0
    }

    fn lit(c: &Canvas) -> usize {
        assert!(c.bytes().chunks(4).all(|p| p[3] == 0 || p[3] == 255), "1-bit alpha");
        c.bytes().chunks(4).filter(|p| p[3] == 255).count()
    }

    #[test]
    fn every_rock_leaves_in_turn_and_lands_on_the_hit_together() {
        for spell in TIERS {
            let n = spell.embers();
            for i in 0..n {
                assert_eq!(
                    rock(spell, i, PATH, HEAD, 1.0, ground),
                    Some(PATH.1),
                    "{spell:?} rock {i} lands on the hit"
                );
            }
            let flying = |k: f32| (0..n).filter(|&i| rock(spell, i, PATH, HEAD, k, ground).is_some()).count();
            assert_eq!(flying(0.0), 1, "{spell:?}: one rock first");
            assert!(flying(0.2) > 1 && flying(0.2) < n, "{spell:?}: then the others, in turn");
            assert_eq!(flying(VOLLEY), n, "{spell:?}: all away within the volley");
        }
    }

    #[test]
    fn nothing_flies_above_his_head_or_under_the_snow() {
        for spell in TIERS {
            for step in 0..=20 {
                let k = step as f32 / 20.0;
                for i in 0..spell.embers() {
                    if let Some((_, y)) = rock(spell, i, PATH, HEAD, k, ground) {
                        assert!(y > HEAD && y <= ground(0.0) - 2.0, "{spell:?} rock {i} at {k}: {y}");
                    }
                }
                let mut c = Canvas::new(180, 100);
                draw(&mut c, spell, PATH, HEAD, k, ground);
                lit(&c);
                assert_eq!(
                    c.opaque_in(0, 0, 180, HEAD as i32 + 1),
                    0,
                    "{spell:?} at {k}: nothing at or over his head line"
                );
            }
        }
    }

    #[test]
    fn a_fan_of_separate_rocks_bigger_by_tier() {
        let mut sizes = vec![];
        for spell in TIERS {
            let mut c = Canvas::new(180, 100);
            draw(&mut c, spell, PATH, HEAD, 0.5, ground);
            sizes.push(lit(&c));
            let ys: Vec<f32> =
                (0..spell.embers()).filter_map(|i| rock(spell, i, PATH, HEAD, 0.5, ground)).map(|p| p.1).collect();
            let spread = ys.iter().cloned().fold(f32::MIN, f32::max) - ys.iter().cloned().fold(f32::MAX, f32::min);
            assert!(spread >= 2.0, "{spell:?}: the rocks fan out ({spread} px)");
        }
        assert!(sizes.windows(2).all(|w| w[0] < w[1]), "more fire by tier: {sizes:?}");
    }
}
