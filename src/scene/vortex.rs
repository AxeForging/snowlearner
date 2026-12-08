//! The pause black hole: the finished frame is warped into a point (shrunk and
//! spun around it), so every sprite, drift and particle gets sucked in — and
//! spat back out on resume — without any of them knowing about it.
//! Also draws the magic orb that lives in a screen corner.

use crate::render::canvas::{CLEAR, Canvas, bayer, hex};

/// Warps `src` into `dst`. `k` = 1 is the untouched frame, `k` → 0 pulls
/// everything into `hole`; `swirl` rotates it (radians, stronger near the hole).
pub fn warp(src: &Canvas, dst: &mut Canvas, hole: (f32, f32), k: f32, swirl: f32) {
    dst.clear(CLEAR);
    if k <= 0.001 {
        return;
    }
    let (hx, hy) = hole;
    for y in 0..dst.h {
        for x in 0..dst.w {
            let (dx, dy) = (x as f32 + 0.5 - hx, y as f32 + 0.5 - hy);
            let dist = (dx * dx + dy * dy).sqrt();
            // Pixels near the hole spin more: a spiral, not a plain zoom.
            let a = swirl * (1.0 / (1.0 + dist * 0.02));
            let (s, c) = a.sin_cos();
            let (rx, ry) = (dx * c - dy * s, dx * s + dy * c);
            let (sx, sy) = ((hx + rx / k).floor() as i32, (hy + ry / k).floor() as i32);
            if let Some(p) = src.get(sx, sy).filter(|p| p[3] != 0) {
                dst.set(x, y, p);
            }
        }
    }
}

/// A black hole with a glowing, spinning accretion ring. `size` in art pixels.
pub fn draw_hole(c: &mut Canvas, (cx, cy): (f32, f32), size: f32, time: f32) {
    let r = size / 2.0;
    let ring = [hex(0x2a1650), hex(0x6a2cb8), hex(0xb46cff), hex(0xffd6ff)];
    c.glow(cx, cy, r * 2.4, 0.5, hex(0x3b1a6e));
    for y in (cy - r * 1.6) as i32..=(cy + r * 1.6) as i32 {
        for x in (cx - r * 1.6) as i32..=(cx + r * 1.6) as i32 {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let d = (dx * dx + dy * dy).sqrt();
            if d < r * 0.55 {
                c.set(x, y, hex(0x05030d));
            } else if d < r * 1.6 {
                // Spiral arms rotating around the hole.
                let ang = dy.atan2(dx) + time * 2.5 - d * 0.35;
                let arm = (ang * 3.0).sin() * 0.5 + 0.5;
                let fade = 1.0 - (d - r * 0.55) / (r * 1.05);
                let v = arm * fade;
                if v > bayer(x, y) * 0.9 {
                    let idx = ((v * 4.0) as usize).min(3);
                    c.set(x, y, ring[idx]);
                }
            }
        }
    }
}

/// What a press on the orb plays (#410): a burst of fire, or the ice shell
/// cracking and flying off in shards (`shell` = how thick it was).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OrbPress {
    Flare,
    Shatter(f32),
}

impl OrbPress {
    /// How long it plays (s).
    pub fn lasts(self) -> f32 {
        match self {
            OrbPress::Flare => FLARE_S,
            OrbPress::Shatter(_) => SHATTER_S,
        }
    }
}

pub const FLARE_S: f32 = 0.4;
pub const SHATTER_S: f32 = 0.5;
/// Share of the shatter spent cracking before the shell flies off.
const CRACK: f32 = 0.35;
/// How far past the rim an effect may reach (px): the orb window is 22 px
/// across and the orb 6 px in radius.
pub const REACH: f32 = 4.0;

/// How the orb looks besides the time: its ice shell (0 none, 1 full) and
/// the press playing, if any, with its age (s).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct OrbLook {
    pub shell: f32,
    pub press: Option<(OrbPress, f32)>,
}

const FIRE: [u32; 4] = [0xfff4b0, 0xffc13d, 0xff7a2a, 0xd93a2a];
const ICE: [u32; 3] = [0xf4f7ff, 0xbfe8ff, 0x9be8ff];

/// The corner orb: a pulsing crystal ball with orbiting sparkles, its ice
/// shell and any press playing on it. `paused` shows the black hole
/// sleeping inside it.
pub fn draw_orb(c: &mut Canvas, (cx, cy): (f32, f32), r: f32, time: f32, paused: bool, look: OrbLook) {
    if paused {
        draw_hole(c, (cx, cy), r * 1.2, time);
        return;
    }
    draw_crystal(c, (cx, cy), r, time);
    let press = look.press.map(|(p, age)| (p, (age / p.lasts()).clamp(0.0, 1.0)));
    match press {
        Some((OrbPress::Flare, k)) => draw_flare(c, (cx, cy), r, k),
        Some((OrbPress::Shatter(shell), k)) if k < CRACK => {
            draw_shell(c, (cx, cy), r, shell);
            draw_cracks(c, (cx, cy), r, k / CRACK);
        }
        Some((OrbPress::Shatter(_), k)) => draw_shards(c, (cx, cy), r, (k - CRACK) / (1.0 - CRACK)),
        None => {}
    }
    if !matches!(press, Some((OrbPress::Shatter(_), _))) {
        draw_shell(c, (cx, cy), r, look.shell);
    }
}

/// The crystal itself.
fn draw_crystal(c: &mut Canvas, (cx, cy): (f32, f32), r: f32, time: f32) {
    let pulse = 0.5 + 0.5 * (time * 2.2).sin();
    c.glow(cx, cy, r * 1.9, 0.35 + pulse * 0.2, hex(0x6a2cb8));
    let body = [hex(0x2a1650), hex(0x5a2fa0), hex(0x8f5cf0), hex(0xc9a6ff)];
    for y in (cy - r) as i32..=(cy + r) as i32 {
        for x in (cx - r) as i32..=(cx + r) as i32 {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let d = (dx * dx + dy * dy).sqrt() / r;
            if d > 1.0 {
                continue;
            }
            // Light from the top-left, a swirl of mist inside.
            let light = (1.0 - d) * 0.6 + (-(dx + dy) / (r * 2.0)) * 0.5;
            let mist = ((dx * 0.5 + time * 1.5).sin() + (dy * 0.6 - time).cos()) * 0.12;
            let v = (light + mist + 0.25).clamp(0.0, 0.999);
            c.set(x, y, body[(v * 4.0) as usize]);
        }
    }
    // Rim and highlight.
    for k in 0..48 {
        let a = k as f32 / 48.0 * std::f32::consts::TAU;
        c.dot(cx + a.cos() * r, cy + a.sin() * r, hex(0x1b0f3a));
    }
    c.dot(cx - r * 0.4, cy - r * 0.45, hex(0xffffff));
    c.dot(cx - r * 0.3, cy - r * 0.55, hex(0xffffff));
    // Two sparkles orbiting.
    for i in 0..2 {
        let a = time * 1.8 + i as f32 * std::f32::consts::PI;
        c.dot(cx + a.cos() * r * 1.35, cy + a.sin() * r * 0.5, hex(0xffe6ff));
    }
}

/// Ice over the crystal (#410): dithered facets that thicken with `shell`,
/// and a white rim that closes around it.
fn draw_shell(c: &mut Canvas, (cx, cy): (f32, f32), r: f32, shell: f32) {
    if shell <= 0.0 {
        return;
    }
    for y in (cy - r - 1.0) as i32..=(cy + r + 1.0) as i32 {
        for x in (cx - r - 1.0) as i32..=(cx + r + 1.0) as i32 {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let d = (dx * dx + dy * dy).sqrt();
            if d > r + 1.0 {
                continue;
            }
            if d > r - 0.5 {
                // The rim freezes over from the top, all around once full.
                let around = (dx.atan2(-dy).abs() / std::f32::consts::PI).min(1.0);
                if around <= shell {
                    c.set(x, y, hex(ICE[0]));
                }
            } else if bayer(x, y) < shell * 0.7 {
                // Facets: bands of two blues across the crystal.
                let facet = ((dx * 0.8 + dy * 1.3) / 3.0).floor() as i32;
                c.set(x, y, hex(ICE[1 + facet.rem_euclid(2) as usize]));
            }
        }
    }
}

/// A press on a warm orb: the crystal flashes, a ring of fire opens from the
/// rim and six embers fly out, all within `REACH` of it; `k` 0..1.
fn draw_flare(c: &mut Canvas, (cx, cy): (f32, f32), r: f32, k: f32) {
    let flash = 1.0 - k / 0.4;
    if flash > 0.0 {
        for y in (cy - r) as i32..=(cy + r) as i32 {
            for x in (cx - r) as i32..=(cx + r) as i32 {
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                if (dx * dx + dy * dy).sqrt() <= r && bayer(x, y) < flash * 0.6 {
                    c.set(x, y, hex(FIRE[0]));
                }
            }
        }
    }
    let ring = r + 1.0 + k * (REACH - 1.0);
    let color = hex(FIRE[((k * 4.0) as usize).min(3)]);
    for i in 0..64 {
        let a = i as f32 / 64.0 * std::f32::consts::TAU;
        let (x, y) = (cx + a.cos() * ring, cy + a.sin() * ring);
        if bayer(x as i32, y as i32) < 1.0 - k * 0.8 {
            c.dot(x, y, color);
        }
    }
    for i in 0..6 {
        let a = i as f32 / 6.0 * std::f32::consts::TAU + 0.3;
        let d = r + 1.0 + k * REACH;
        c.dot(cx + a.cos() * d, cy + a.sin() * d - k * 2.0, hex(FIRE[i % 3]));
    }
}

/// The shell cracking: white lines run from the center to the rim; `k` 0..1.
fn draw_cracks(c: &mut Canvas, (cx, cy): (f32, f32), r: f32, k: f32) {
    // From a point off center, where the press landed, out to the rim.
    let (ox, oy) = (cx - r * 0.2, cy - r * 0.15);
    for (i, a) in [-2.2_f32, -0.6, 0.9, 2.5].into_iter().enumerate() {
        let len = (r * (1.0 + 0.1 * i as f32)) * k;
        let mut t = 1.5;
        while t <= len {
            // A kink halfway, so it reads as a crack, not a spoke.
            let bend = if t > r * 0.5 { (t - r * 0.5) * 0.4 } else { 0.0 };
            let (x, y) = (ox + a.cos() * t - a.sin() * bend, oy + a.sin() * t + a.cos() * bend);
            c.dot(x, y, hex(0xffffff));
            t += 0.7;
        }
    }
}

/// The shell gone in shards: they fly out from the crystal and fall, within
/// `REACH` of the rim; `k` 0..1.
fn draw_shards(c: &mut Canvas, (cx, cy): (f32, f32), r: f32, k: f32) {
    for i in 0..8 {
        let a = i as f32 / 8.0 * std::f32::consts::TAU + 0.2;
        let d = r * 0.7 + k * (r * 0.3 + REACH - 3.0);
        let fall = k * k * 2.0;
        let (x, y) = ((cx + a.cos() * d).round() as i32, (cy + a.sin() * d + fall).round() as i32);
        let col = hex(ICE[i % 3]);
        c.set(x, y, col);
        if i % 2 == 0 {
            c.set(x + 1, y, col);
        } else {
            c.set(x, y + 1, col);
        }
    }
}

/// Pause animation timeline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    Open,
    /// Trembling, then sucked in. `t` seconds in.
    Closing(f32),
    Closed,
    /// Spat back out.
    Opening(f32),
}

pub const TREMBLE: f32 = 0.5;
pub const CLOSE: f32 = 1.7;
pub const OPEN: f32 = 1.2;

impl Phase {
    pub fn step(self, dt: f32) -> Phase {
        match self {
            Phase::Closing(t) if t + dt >= CLOSE => Phase::Closed,
            Phase::Closing(t) => Phase::Closing(t + dt),
            Phase::Opening(t) if t + dt >= OPEN => Phase::Open,
            Phase::Opening(t) => Phase::Opening(t + dt),
            p => p,
        }
    }

    /// (k, swirl, tremble px) for the current moment.
    pub fn params(self) -> (f32, f32, i32) {
        let ease = |x: f32| x * x * (3.0 - 2.0 * x);
        match self {
            Phase::Open => (1.0, 0.0, 0),
            Phase::Closing(t) if t < TREMBLE => (1.0, 0.0, 1 + (t / TREMBLE * 2.0) as i32),
            Phase::Closing(t) => {
                let p = ease(((t - TREMBLE) / (CLOSE - TREMBLE)).clamp(0.0, 1.0));
                (1.0 - p, p * 9.0, 1)
            }
            Phase::Closed => (0.0, 9.0, 0),
            Phase::Opening(t) => {
                let p = ease((t / OPEN).clamp(0.0, 1.0));
                (p, (1.0 - p) * 9.0, 0)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> Canvas {
        let mut c = Canvas::new(60, 40);
        c.rect(0, 30, 60, 10, hex(0xffffff)); // snow along the bottom
        c.rect(5, 5, 4, 4, hex(0xff0000)); // a sprite in a corner
        c
    }

    #[test]
    fn untouched_warp_is_the_identity() {
        let src = frame();
        let mut dst = Canvas::new(60, 40);
        warp(&src, &mut dst, (30.0, 20.0), 1.0, 0.0);
        assert_eq!(src.bytes(), dst.bytes());
    }

    #[test]
    fn closing_pulls_everything_toward_the_hole() {
        let src = frame();
        let mut dst = Canvas::new(60, 40);
        warp(&src, &mut dst, (50.0, 10.0), 0.2, 3.0);
        let total = dst.opaque_in(0, 0, 60, 40);
        let near = dst.opaque_in(38, 0, 22, 22);
        assert!(total > 0 && total < src.opaque_in(0, 0, 60, 40));
        assert_eq!(total, near, "everything is squeezed around the hole");
        warp(&src, &mut dst, (50.0, 10.0), 0.0, 9.0);
        assert_eq!(dst.opaque_in(0, 0, 60, 40), 0, "fully swallowed");
    }

    #[test]
    fn timeline_trembles_closes_and_reopens() {
        let mut p = Phase::Closing(0.0);
        assert!(p.params().2 >= 1, "trembles first");
        for _ in 0..60 {
            p = p.step(1.0 / 30.0);
        }
        assert_eq!(p, Phase::Closed);
        assert_eq!(p.params().0, 0.0);
        p = Phase::Opening(0.0);
        for _ in 0..40 {
            p = p.step(1.0 / 30.0);
        }
        assert_eq!(p, Phase::Open);
        assert_eq!(p.params(), (1.0, 0.0, 0));
    }

    #[test]
    fn hole_and_orb_draw_something_centered() {
        let mut c = Canvas::new(40, 40);
        draw_hole(&mut c, (20.0, 20.0), 12.0, 0.3);
        assert_eq!(c.get(20, 20), Some(hex(0x05030d)), "black core");
        let mut o = Canvas::new(40, 40);
        draw_orb(&mut o, (20.0, 20.0), 8.0, 0.3, false, OrbLook::default());
        assert!(o.opaque_in(12, 12, 16, 16) > 150);
    }

    /// The orb as drawn in its 22 px window (center 11, radius 6).
    fn orb(look: OrbLook) -> Canvas {
        let mut c = Canvas::new(40, 40);
        draw_orb(&mut c, (20.0, 20.0), 6.0, 0.3, false, look);
        assert!(c.bytes().chunks(4).all(|p| p[3] == 0 || p[3] == 255), "1-bit alpha");
        c
    }

    /// Pixels that differ from the plain orb, and how far the farthest is from its center.
    fn changed(c: &Canvas) -> (usize, f32) {
        let base = orb(OrbLook::default());
        let mut n = 0;
        let mut far: f32 = 0.0;
        for y in 0..40 {
            for x in 0..40 {
                if c.get(x, y) != base.get(x, y) {
                    n += 1;
                    far = far.max(((x as f32 + 0.5 - 20.0).powi(2) + (y as f32 + 0.5 - 20.0).powi(2)).sqrt());
                }
            }
        }
        (n, far)
    }

    fn pressed(p: OrbPress, age: f32) -> OrbLook {
        OrbLook { shell: 0.0, press: Some((p, age)) }
    }

    #[test]
    fn a_press_bursts_into_fire_around_the_orb_within_its_window() {
        let fire = |c: &Canvas| {
            (0..40)
                .flat_map(|y| (0..40).map(move |x| (x, y)))
                .filter(|&(x, y)| {
                    let d = ((x as f32 + 0.5 - 20.0).powi(2) + (y as f32 + 0.5 - 20.0).powi(2)).sqrt();
                    d > 6.5 && c.get(x, y).is_some_and(|p| FIRE.iter().any(|&f| hex(f) == p))
                })
                .count()
        };
        for age in [0.0, 0.1, 0.2, 0.3] {
            let c = orb(pressed(OrbPress::Flare, age));
            assert!(fire(&c) >= 6, "fire outside the crystal at {age}: {}", fire(&c));
            assert!(changed(&c).1 <= 11.0, "within the 22 px window at {age}: {}", changed(&c).1);
        }
    }

    #[test]
    fn the_ice_shell_thickens_with_the_frost() {
        let ice = |shell: f32| changed(&orb(OrbLook { shell, press: None })).0;
        assert_eq!(ice(0.0), 0, "no shell, the plain orb");
        assert!(ice(0.3) > 0 && ice(0.3) < ice(0.7) && ice(0.7) < ice(1.0), "{} {} {}", ice(0.3), ice(0.7), ice(1.0));
        assert!(changed(&orb(OrbLook { shell: 1.0, press: None })).1 <= 8.0, "the shell hugs the crystal");
    }

    #[test]
    fn a_frozen_orb_cracks_then_flies_off_in_shards() {
        let shell = |look: OrbLook| {
            let c = orb(look);
            (0..40)
                .flat_map(|y| (0..40).map(move |x| (x, y)))
                .filter(|&(x, y)| c.get(x, y) == Some(hex(ICE[1])) || c.get(x, y) == Some(hex(ICE[2])))
                .count()
        };
        let frozen = OrbLook { shell: 1.0, press: None };
        let cracking = pressed(OrbPress::Shatter(1.0), SHATTER_S * CRACK * 0.8);
        assert!(shell(cracking) > 0, "the shell is still on while it cracks");
        let white = |c: &Canvas| {
            (0..40)
                .flat_map(|y| (0..40).map(move |x| (x, y)))
                .filter(|&(x, y)| c.get(x, y) == Some(hex(0xffffff)))
                .count()
        };
        assert!(white(&orb(cracking)) > white(&orb(frozen)), "white cracks run across it");
        let flying = pressed(OrbPress::Shatter(1.0), SHATTER_S * 0.7);
        assert!(shell(flying) < shell(frozen) / 4, "the shell is gone: {} vs {}", shell(flying), shell(frozen));
        for age in [0.2, 0.3, 0.4, 0.49] {
            let (n, far) = changed(&orb(pressed(OrbPress::Shatter(1.0), age)));
            assert!(n >= 8 && far <= 11.0, "shards at {age}: {n} px, {far} out");
        }
    }
}
