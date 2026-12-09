//! Meteor rain (#397, #431), one form of the fire mage's spell: burning rocks
//! fall from the sky one after another onto the frost mage, slanting in from
//! the fire mage's side. The first ones strike the snow around him, closer
//! each time, and the last one strikes him at the fireball's instant. A rain,
//! not the comet (the streak reward): several small rocks in turn instead of
//! one great body; the tier shows in how many fall and how big they are.

use super::pyro::Spell;
use crate::render::canvas::{Canvas, Rgba, bayer, hex};

/// Share of the flight each rock takes to fall; the first leaves at once and
/// strikes at `1 - FALL`, the last strikes at the end.
const FALL: f32 = 0.5;
/// How far from him the first rock strikes (px); the others close in.
const SPREAD: f32 = 18.0;
/// Sideways drift for every px of drop, away from the fire mage's side.
const SLANT: f32 = 0.35;
/// The tail's colours, hot to cool.
const TAIL: [u32; 3] = [0xffc13d, 0xff7a2a, 0xd93a2a];

/// How far a rock reaches from its center (px): 3, 5 and 7 px across.
fn half(spell: Spell) -> i32 {
    spell.radius()
}

/// How far into the flight (0..1) rock `i` of `n` strikes.
pub fn strikes_at(i: usize, n: usize) -> f32 {
    if n < 2 { 1.0 } else { 1.0 - FALL * (n - 1 - i) as f32 / (n - 1) as f32 }
}

/// Where rock `i` strikes: on the snow around him (`ground` is the snow's
/// top), alternating sides, the last one on the hit `to`.
pub fn landing(spell: Spell, i: usize, to: (f32, f32), ground: impl Fn(f32) -> f32) -> (f32, f32) {
    let n = spell.embers();
    if i + 1 >= n {
        return to;
    }
    let side = if i % 2 == 0 { -1.0 } else { 1.0 };
    let reach = (SPREAD * (n - 1 - i) as f32 / (n - 1) as f32).max(5.0);
    let x = to.0 + side * reach;
    (x, ground(x) - 1.0)
}

/// Where rock `i` enters: above the top of the scene, back toward the fire
/// mage (`from`) so it slants in.
fn entry(spell: Spell, i: usize, (from, to): ((f32, f32), (f32, f32)), ground: impl Fn(f32) -> f32) -> (f32, f32) {
    let land = landing(spell, i, to, ground);
    let top = -(2 * half(spell) + 3) as f32;
    let back = if to.0 >= from.0 { -1.0 } else { 1.0 };
    (land.0 + back * SLANT * (land.1 - top), top)
}

/// Rock `i`'s place at the spell's progress `k`, or None before it enters
/// and after it struck. It gathers speed as it falls.
pub fn rock(
    spell: Spell,
    i: usize,
    path: ((f32, f32), (f32, f32)),
    k: f32,
    ground: impl Fn(f32) -> f32,
) -> Option<(f32, f32)> {
    let n = spell.embers();
    let end = strikes_at(i, n);
    let start = end - FALL;
    if k < start || k > end {
        return None;
    }
    let t = (k - start) / FALL;
    let t = t * (0.4 + 0.6 * t);
    let (a, b) = (entry(spell, i, path, &ground), landing(spell, i, path.1, &ground));
    Some((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t))
}

/// The rocks struck between progress `k0` (excluded) and `k1`, last one
/// (the hit itself) left out: where each strikes the snow.
pub fn struck(
    spell: Spell,
    path: ((f32, f32), (f32, f32)),
    k0: f32,
    k1: f32,
    ground: impl Fn(f32) -> f32,
) -> Vec<(f32, f32)> {
    let n = spell.embers();
    (0..n.saturating_sub(1))
        .filter(|&i| k0 < strikes_at(i, n) && strikes_at(i, n) <= k1)
        .map(|i| landing(spell, i, path.1, &ground))
        .collect()
}

/// The rain at `k`: every rock falling, its tail trailing back up its path.
pub fn draw(c: &mut Canvas, spell: Spell, path: ((f32, f32), (f32, f32)), k: f32, ground: impl Fn(f32) -> f32) {
    let h = half(spell);
    let len = 3 + 2 * h;
    let (hot, warm, cool) = (hex(0xfff4b0), hex(TAIL[0]), hex(TAIL[1]));
    for i in 0..spell.embers() {
        let Some((x, y)) = rock(spell, i, path, k, &ground) else { continue };
        let (a, b) = (entry(spell, i, path, &ground), landing(spell, i, path.1, &ground));
        let (bx, by) = (a.0 - b.0, a.1 - b.1);
        let d = bx.hypot(by).max(0.01);
        let (bx, by) = (bx / d, by / d);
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

#[cfg(test)]
mod tests {
    use super::*;

    const TIERS: [Spell; 3] = [Spell::Spark, Spell::Fireball, Spell::Blaze];
    // The fire mage on the left, the hit on the frost mage's chest.
    const PATH: ((f32, f32), (f32, f32)) = ((20.0, 52.0), (150.0, 68.0));
    const SNOW: f32 = 80.0;

    fn ground(_: f32) -> f32 {
        SNOW
    }

    fn lit(c: &Canvas) -> usize {
        assert!(c.bytes().chunks(4).all(|p| p[3] == 0 || p[3] == 255), "1-bit alpha");
        c.bytes().chunks(4).filter(|p| p[3] == 255).count()
    }

    #[test]
    fn rocks_strike_in_turn_and_the_last_one_on_him_at_the_hit() {
        for spell in TIERS {
            let n = spell.embers();
            let times: Vec<f32> = (0..n).map(|i| strikes_at(i, n)).collect();
            assert!(times.windows(2).all(|w| w[0] < w[1]), "{spell:?}: one after another {times:?}");
            assert_eq!(rock(spell, n - 1, PATH, 1.0, ground), Some(PATH.1), "{spell:?}: the last one on the hit");
            for i in 0..n - 1 {
                let (x, y) = landing(spell, i, PATH.1, ground);
                assert_eq!(y, SNOW - 1.0, "{spell:?} rock {i} strikes the snow");
                assert!((x - PATH.1.0).abs() <= SPREAD, "{spell:?} rock {i} strikes near him: {x}");
                assert_eq!(rock(spell, i, PATH, strikes_at(i, n) + 0.01, ground), None, "{spell:?} rock {i} gone");
            }
            let all = struck(spell, PATH, -1.0, 1.0, ground);
            assert_eq!(all.len(), n - 1, "{spell:?}: every rock but the hit leaves a burst on the snow");
            let halves = [struck(spell, PATH, -1.0, 0.75, ground), struck(spell, PATH, 0.75, 1.0, ground)];
            assert_eq!(halves[0].len() + halves[1].len(), n - 1, "{spell:?}: each burst once");
        }
    }

    #[test]
    fn they_fall_from_the_sky_slanting_away_from_the_fire_mage() {
        for spell in TIERS {
            for i in 0..spell.embers() {
                let first = strikes_at(i, spell.embers()) - FALL;
                let (x0, y0) = rock(spell, i, PATH, first, ground).expect("enters");
                assert!(y0 < 0.0, "{spell:?} rock {i} enters above the scene: {y0}");
                let (x1, y1) = rock(spell, i, PATH, first + FALL * 0.5, ground).expect("falls");
                assert!(y1 > y0 && x1 > x0, "{spell:?} rock {i}: down and on toward him");
            }
        }
    }

    /// The topmost and bottommost lit rows of the canvas.
    fn rows(c: &Canvas) -> Option<(i32, i32)> {
        let lit_row = |y: i32| c.opaque_in(0, y, c.w, 1) > 0;
        let top = (0..c.h).find(|&y| lit_row(y))?;
        let bottom = (0..c.h).rev().find(|&y| lit_row(y))?;
        Some((top, bottom))
    }

    #[test]
    fn the_rain_shows_in_the_top_third_and_moves_down_frame_after_frame() {
        for spell in TIERS {
            let mut c = Canvas::new(180, 100);
            draw(&mut c, spell, PATH, 0.1, ground);
            let (top, _) = rows(&c).expect("the first rock shows");
            assert!(top < 100 / 3, "{spell:?}: in the top third ({top})");
            // One rock alone, its fall in frames: always lower than before.
            let mut last = i32::MIN;
            for step in 0..10 {
                let k = 0.04 + step as f32 * 0.045;
                let mut c = Canvas::new(180, 100);
                let Some((x, y)) = rock(spell, 0, PATH, k, ground) else { continue };
                if y < 1.0 {
                    continue; // still above the scene
                }
                draw(&mut c, spell, PATH, k, ground);
                assert!(c.opaque_in(x as i32 - 1, y as i32 - 1, 3, 3) > 0, "{spell:?}: drawn at its place");
                let y = y.round() as i32;
                assert!(y > last, "{spell:?} at {k}: down from {last} to {y}");
                last = y;
            }
        }
    }

    #[test]
    fn each_head_is_at_least_3x3_with_a_tail_behind_it() {
        for spell in TIERS {
            let k = strikes_at(0, spell.embers()) - FALL * 0.4;
            let (x, y) = rock(spell, 0, PATH, k, ground).expect("falling");
            let mut c = Canvas::new(180, 100);
            draw(&mut c, spell, PATH, k, ground);
            lit(&c);
            let (rx, ry) = (x.round() as i32, y.round() as i32);
            assert_eq!(c.opaque_in(rx - 1, ry - 1, 3, 3), 9, "{spell:?}: a solid 3x3 head");
            // Behind it, up the way it came: from where it entered.
            let (a, b) = (entry(spell, 0, PATH, ground), landing(spell, 0, PATH.1, ground));
            let d = (a.0 - b.0).hypot(a.1 - b.1);
            let off = (half(spell) + 3) as f32;
            let (tx, ty) = ((x + (a.0 - b.0) / d * off).round() as i32, (y + (a.1 - b.1) / d * off).round() as i32);
            assert!(ty < ry - half(spell), "{spell:?}: the tail is above the head");
            assert!(c.opaque_in(tx - 1, ty - 1, 3, 3) >= 3, "{spell:?}: a tail behind the head");
        }
    }

    #[test]
    fn more_and_bigger_rocks_by_tier() {
        let mut sizes = vec![];
        for spell in TIERS {
            let mut c = Canvas::new(180, 100);
            for step in 0..=20 {
                draw(&mut c, spell, PATH, step as f32 / 20.0, ground);
            }
            sizes.push(lit(&c));
        }
        assert!(sizes.windows(2).all(|w| w[0] < w[1]), "more fire by tier: {sizes:?}");
    }
}
