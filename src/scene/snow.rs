//! The snow pile along the bottom of the screen: one height per column.
//! Ice cubes and summons add to it, speaking melts it; a campfire melts a hollow
//! around itself but the water refreezes on its rims, so only speaking melts it for good.

use crate::render::canvas::{Rgba, bayer, hex};

/// Dark rim drawn past a pile's surface over the desktop, so it shows on light windows.
pub const OUTLINE: Rgba = hex(0x5c6fb0);

/// Color of a snow pixel `depth` px under the pile's surface: white on top,
/// bluer deeper down, dithered between shades.
pub fn shade(depth: i32, x: i32, y: i32) -> Rgba {
    if depth == 0 {
        return hex(0xffffff);
    }
    let body = [hex(0xeef5ff), hex(0xd4e2fb), hex(0xb3c3ec), hex(0x93a6da)];
    let s = (depth as f32 / 10.0).min(3.0);
    let i = s.floor() as usize;
    body[(i + usize::from(s - i as f32 > bayer(x, y))).min(3)]
}

#[derive(Clone)]
pub struct Snow {
    heights: Vec<f32>,
    cap: f32,
    /// How tall a column may get for now, up to `cap` (`set_limit`).
    limit: f32,
}

impl Snow {
    pub fn new(width: i32, cap: f32) -> Self {
        Snow { heights: vec![0.0; width.max(1) as usize], cap, limit: cap }
    }

    /// Keeps the existing pile, stretched to the new width.
    pub fn resize(&mut self, width: i32, cap: f32) {
        let old = std::mem::take(&mut self.heights);
        let n = width.max(1) as usize;
        self.heights = (0..n).map(|i| if old.is_empty() { 0.0 } else { old[i * old.len() / n].min(cap) }).collect();
        self.cap = cap;
        self.limit = cap;
    }

    /// New snow raises no column past `limit` (at most the cap); taller ones
    /// keep their height. What does not fit goes to the nearest column with room.
    pub fn set_limit(&mut self, limit: f32) {
        self.limit = limit.min(self.cap);
    }

    pub fn width(&self) -> usize {
        self.heights.len()
    }

    pub fn cap(&self) -> f32 {
        self.cap
    }

    pub fn height_at(&self, x: f32) -> f32 {
        let i = (x.round() as i64).clamp(0, self.heights.len() as i64 - 1) as usize;
        self.heights[i]
    }

    /// The tallest column, in pixels.
    pub fn peak(&self) -> f32 {
        self.heights.iter().copied().fold(0.0, f32::max)
    }

    /// Lays `amount` px on column `i`; what does not fit under the limit goes to
    /// the nearest column with room, so the pile fills evenly to the top
    /// (#488). Returns how much stayed: all of it until the pile is full.
    fn lay(&mut self, i: usize, amount: f32) -> f32 {
        let n = self.heights.len();
        let mut left = amount;
        for away in 0..n {
            for j in [i.checked_sub(away), Some(i + away)].into_iter().flatten().filter(|&j| j < n) {
                let h = &mut self.heights[j];
                let put = (self.limit - *h).clamp(0.0, left);
                *h += put;
                left -= put;
            }
            if left <= 0.0 {
                break;
            }
        }
        amount - left
    }

    /// Adds `amount` px of snow centered on `x`, spread over ±`spread` columns.
    pub fn add(&mut self, x: f32, amount: f32, spread: f32) {
        let spread = spread.max(1.0);
        let (lo, hi) = ((x - spread * 2.0).floor() as i64, (x + spread * 2.0).ceil() as i64);
        for i in lo.max(0)..=hi.min(self.heights.len() as i64 - 1) {
            let d = (i as f32 - x) / spread;
            self.lay(i as usize, amount * (-d * d).exp());
        }
    }

    /// Lays `pixels` of snow around `x` as a heap of `spread`: what landed
    /// there and nothing more (#180).
    pub fn deposit(&mut self, x: f32, pixels: f32, spread: f32) {
        self.add(x, pixels / (spread.max(1.0) * std::f32::consts::PI.sqrt()), spread);
    }

    /// One settled snowflake: exactly one pixel, on the column it landed on or
    /// the nearest one with room. False when it missed the pile or the whole
    /// pile is full.
    pub fn add_grain(&mut self, x: f32) -> bool {
        x >= 0.0 && (x as usize) < self.heights.len() && self.lay(x as usize, 1.0) > 0.0
    }

    /// Adds a thin even layer.
    pub fn dust(&mut self, amount: f32) {
        for h in &mut self.heights {
            *h = (*h + amount).min(self.cap);
        }
    }

    /// Removes `fraction` of all snow. Returns sample columns (x, height before)
    /// where it melted, for steam effects.
    pub fn melt(&mut self, fraction: f32) -> Vec<(f32, f32)> {
        let f = fraction.clamp(0.0, 1.0);
        let mut puffs = Vec::new();
        for (i, h) in self.heights.iter_mut().enumerate() {
            if *h > 1.0 && i % 6 == 0 {
                puffs.push((i as f32, *h));
            }
            *h *= 1.0 - f;
        }
        puffs
    }

    /// Local thaw (a fireball landing): up to `rate` px/s at the center, fading to `radius`.
    pub fn thaw(&mut self, x: f32, radius: f32, rate: f32, dt: f32) {
        let (lo, hi) = ((x - radius).floor() as i64, (x + radius).ceil() as i64);
        for i in lo.max(0)..=hi.min(self.heights.len() as i64 - 1) {
            let k = 1.0 - ((i as f32 - x).abs() / radius).min(1.0);
            let h = &mut self.heights[i as usize];
            *h = (*h - rate * k * dt).max(0.0);
        }
    }

    /// A burning rock (the comet's, #114): melts up to `rate` px/s at `x`,
    /// fading to `radius`, never more than `budget` px of snow in all. Bare
    /// ground melts nothing. Returns what it melted.
    pub fn burn(&mut self, x: f32, radius: f32, rate: f32, dt: f32, budget: f32) -> f32 {
        let (lo, hi) = ((x - radius).floor() as i64, (x + radius).ceil() as i64);
        let cols = lo.max(0)..=hi.min(self.heights.len() as i64 - 1);
        let want = |h: f32, i: i64| (rate * (1.0 - ((i as f32 - x).abs() / radius).min(1.0)) * dt).min(h);
        let wanted: f32 = cols.clone().map(|i| want(self.heights[i as usize], i)).sum();
        if wanted <= 0.0 || budget <= 0.0 {
            return 0.0;
        }
        let scale = (budget / wanted).min(1.0);
        for i in cols {
            let h = &mut self.heights[i as usize];
            *h -= want(*h, i) * scale;
        }
        wanted * scale
    }

    /// One of several strikes sharing a melt (a rock of the meteor rain,
    /// #559): takes `amount` px of snow, or all there is. A crater around `x`
    /// first, `depth` px at its middle fading to `radius`; the rest evenly.
    /// Returns sample columns for steam, as `melt`.
    pub fn strike(&mut self, x: f32, radius: f32, depth: f32, amount: f32) -> Vec<(f32, f32)> {
        let rest = amount - self.burn(x, radius, depth, 1.0, amount);
        let total = self.total();
        self.melt(if total > 0.0 { rest / total } else { 0.0 })
    }

    /// Takes `wants` (column, px) off the pile: each at most what its column
    /// holds, all together at most `budget` px, cut back alike when they
    /// would pass it (the flame wave's path, #561). Returns what it took.
    pub fn carve(&mut self, wants: &[(usize, f32)], budget: f32) -> f32 {
        let takes: Vec<(usize, f32)> =
            wants.iter().map(|&(i, px)| (i, self.heights.get(i).map_or(0.0, |h| px.min(*h).max(0.0)))).collect();
        let wanted: f32 = takes.iter().map(|t| t.1).sum();
        if wanted <= 0.0 || budget <= 0.0 {
            return 0.0;
        }
        let scale = (budget / wanted).min(1.0);
        for (i, take) in takes {
            self.heights[i] -= take * scale;
        }
        wanted * scale
    }

    /// All the snow on screen, in px (the sum of every column's height).
    pub fn total(&self) -> f32 {
        self.heights.iter().sum()
    }

    /// A campfire's hollow: melts up to `rate` px/s at `x`, fading to `radius`,
    /// and the water refreezes on the rims just outside it — the pile keeps
    /// its snow (rims at the cap pass it further out).
    pub fn hollow(&mut self, x: f32, radius: f32, rate: f32, dt: f32) {
        let n = self.heights.len() as i64;
        let (lo, hi) = ((x - radius).floor() as i64, (x + radius).ceil() as i64);
        let mut melted = 0.0;
        for i in lo.max(0)..=hi.min(n - 1) {
            let k = 1.0 - ((i as f32 - x).abs() / radius).min(1.0);
            let h = &mut self.heights[i as usize];
            let m = (rate * k * dt).min(*h);
            *h -= m;
            melted += m;
        }
        for (step, mut i) in [(-1, lo - 1), (1, hi + 1)] {
            let mut water = melted / 2.0;
            while water > 0.0 && (0..n).contains(&i) {
                let h = &mut self.heights[i as usize];
                let put = (self.cap - *h).max(0.0).min(water);
                *h += put;
                water -= put;
                i += step;
            }
        }
    }

    /// Lets steep steps slide so piles look like snow, not spikes.
    pub fn settle(&mut self) {
        for i in 1..self.heights.len() {
            let (a, b) = (self.heights[i - 1], self.heights[i]);
            let diff = a - b;
            if diff.abs() > 1.0 {
                let moved = diff * 0.35;
                self.heights[i - 1] -= moved;
                self.heights[i] += moved;
            }
        }
    }

    /// Mean height of the pile, in pixels.
    pub fn mean(&self) -> f32 {
        self.heights.iter().sum::<f32>() / self.heights.len() as f32
    }

    /// 0 = bare, 1 = every column at the cap.
    pub fn fill(&self) -> f32 {
        self.heights.iter().sum::<f32>() / (self.heights.len() as f32 * self.cap)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_burn_stays_within_its_budget_and_bare_ground_melts_nothing() {
        let mut s = Snow::new(100, 40.0);
        s.add(50.0, 20.0, 100.0);
        let before = s.total();
        let mut spent = 0.0;
        for _ in 0..300 {
            spent += s.burn(50.0, 6.0, 30.0, 1.0 / 30.0, 25.0 - spent);
        }
        assert!((spent - 25.0).abs() < 1e-3, "spent {spent}");
        assert!((before - s.total() - spent).abs() < 1e-2);
        let mut bare = Snow::new(100, 40.0);
        assert_eq!(bare.burn(50.0, 6.0, 30.0, 1.0, 10.0), 0.0);
    }

    use super::*;

    #[test]
    fn a_strike_digs_its_crater_first_and_melts_the_rest_evenly() {
        let flat = || {
            let mut s = Snow::new(100, 40.0);
            s.dust(20.0);
            s
        };
        let mut s = flat();
        s.strike(50.0, 10.0, 8.0, 300.0);
        assert!((2000.0 - s.total() - 300.0).abs() < 0.01, "exactly its amount: {}", 2000.0 - s.total());
        assert!((s.height_at(10.0) - s.height_at(90.0)).abs() < 1e-4, "the rest evenly");
        assert!((s.height_at(10.0) - s.height_at(50.0) - 8.0).abs() < 1.0, "a crater in the middle");
        // Less than the crater holds: only the crater, and shallower.
        let mut s = flat();
        s.strike(50.0, 10.0, 8.0, 40.0);
        assert!((2000.0 - s.total() - 40.0).abs() < 0.01);
        assert_eq!(s.height_at(10.0), 20.0);
        // Bare ground under it: all of it evenly elsewhere.
        let mut s = Snow::new(100, 40.0);
        (0..40).for_each(|x| (0..10).for_each(|_| assert!(s.add_grain(x as f32))));
        s.strike(80.0, 10.0, 8.0, 100.0);
        assert!((s.height_at(5.0) - 7.5).abs() < 1e-3, "{}", s.height_at(5.0));
        // More than there is: bare ground, never below it.
        s.strike(5.0, 10.0, 8.0, 5000.0);
        assert!((0..100).all(|x| s.height_at(x as f32) >= 0.0) && s.total() < 1e-3);
        s.strike(5.0, 10.0, 8.0, 10.0);
        assert!(s.total() < 1e-3, "nothing left to melt");
    }

    #[test]
    fn a_grain_adds_exactly_one_pixel_to_its_column_up_to_the_cap() {
        let mut s = Snow::new(10, 3.0);
        assert!(s.add_grain(4.7));
        assert_eq!(s.height_at(4.0), 1.0);
        assert_eq!(s.fill(), 1.0 / 30.0, "only that column");
        s.add_grain(4.2);
        s.add_grain(4.9);
        assert_eq!(s.height_at(4.0), 3.0, "up to the cap");
        assert!(!s.add_grain(-3.0) && !s.add_grain(10.0), "off the pile");
    }

    #[test]
    fn add_piles_snow_around_the_impact_point() {
        let mut s = Snow::new(100, 40.0);
        s.add(50.0, 6.0, 4.0);
        assert!(s.height_at(50.0) > 5.0);
        assert!(s.height_at(50.0) > s.height_at(56.0));
        assert_eq!(s.height_at(10.0), 0.0);
    }

    #[test]
    fn snow_never_exceeds_the_cap() {
        let mut s = Snow::new(20, 10.0);
        for _ in 0..100 {
            s.add(10.0, 8.0, 3.0);
        }
        assert!((s.height_at(10.0) - 10.0).abs() < 1e-4);
        assert!(s.fill() <= 1.0);
    }

    #[test]
    fn melt_removes_the_requested_fraction_and_reports_puffs() {
        let mut s = Snow::new(60, 40.0);
        s.dust(20.0);
        let before = s.fill();
        let puffs = s.melt(0.5);
        assert!((s.fill() - before * 0.5).abs() < 1e-4);
        assert!(!puffs.is_empty());
        s.melt(5.0); // clamps to 100%
        assert_eq!(s.fill(), 0.0);
    }

    #[test]
    fn thaw_is_local_and_never_negative() {
        let mut s = Snow::new(100, 40.0);
        s.dust(5.0);
        s.thaw(50.0, 10.0, 100.0, 1.0);
        assert_eq!(s.height_at(50.0), 0.0);
        assert_eq!(s.height_at(80.0), 5.0);
    }

    #[test]
    fn settle_smooths_spikes_without_losing_snow() {
        let mut s = Snow::new(10, 40.0);
        s.add(5.0, 30.0, 1.0);
        let total_before: f32 = (0..10).map(|i| s.height_at(i as f32)).sum();
        let peak_before = s.height_at(5.0);
        for _ in 0..20 {
            s.settle();
        }
        let total_after: f32 = (0..10).map(|i| s.height_at(i as f32)).sum();
        assert!(s.height_at(5.0) < peak_before);
        assert!((total_before - total_after).abs() < 1e-3);
    }

    #[test]
    fn resize_keeps_the_pile_shape() {
        let mut s = Snow::new(100, 40.0);
        s.add(75.0, 10.0, 3.0);
        s.resize(200, 40.0);
        assert!(s.height_at(150.0) > 5.0);
        assert_eq!(s.height_at(20.0), 0.0);
    }

    #[test]
    fn a_campfire_melts_a_hollow_and_the_water_freezes_on_its_rims() {
        let mut s = Snow::new(100, 30.0);
        for x in 0..100 {
            for _ in 0..10 {
                s.add_grain(x as f32);
            }
        }
        let before = s.fill();
        for _ in 0..30 {
            s.hollow(50.0, 10.0, 3.0, 0.1);
        }
        assert!(s.height_at(50.0) < 9.0, "a hollow under the fire: {}", s.height_at(50.0));
        assert!(s.height_at(39.0) > 10.0 && s.height_at(61.0) > 10.0, "raised rims on both sides");
        assert!((s.fill() - before).abs() < 1e-5, "the pile keeps its snow");
    }

    #[test]
    fn snow_landing_on_a_full_column_goes_to_the_nearest_one_with_room() {
        let mut s = Snow::new(10, 3.0);
        for _ in 0..5 {
            assert!(s.add_grain(4.0));
        }
        assert_eq!((s.height_at(4.0), s.height_at(3.0) + s.height_at(5.0)), (3.0, 2.0), "beside it");
        s.add(4.0, 6.0, 1.0);
        assert!((0..10).all(|x| s.height_at(x as f32) <= 3.0), "never over the cap");
        let mut grains = 0;
        while s.add_grain(9.0) {
            grains += 1;
            assert!(grains < 100, "a full pile takes no more");
        }
        assert!((s.fill() - 1.0).abs() < 1e-4, "every column got full: {}", s.fill());
    }
}
