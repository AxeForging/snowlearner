//! Sliding down a steep snow pile: the warrior and the frost mage stop
//! walking and slide on their boots, shouting once as the slide starts
//! (unless they are already saying something: lesson lines and tips win).
//!
//! A slide is a run with momentum (#384): it gains speed going down, keeps
//! it on the flat and climbs the next relief as far as that speed carries,
//! never above where it started. The frost mage's snowboard rides the same way.
//!
//! Fast over a crest, a rider leaves the snow (#660): he flies in one arc
//! under `JUMP_GRAVITY` and lands to carry on at the speed he had.

use super::snow::Snow;

/// Drop per column (px/px) over `REACH` columns ahead that counts as steep.
pub const SLOPE: f32 = 0.5;
/// Columns ahead the slope is measured over (so one bumpy column isn't a slide).
const REACH: f32 = 4.0;
/// Snow under the feet needed to slide at all, as a share of the ice line's
/// height: bare ground or a dusting never slides.
pub const MIN_DEPTH: f32 = 0.1;
/// Momentum gained per px of drop, and lost per px travelled (in speed²/2).
const GRAVITY: f32 = 100.0;
const FRICTION: f32 = 30.0;
/// Top speed (px/s): 2 px a frame, still readable.
pub const V_MAX: f32 = 60.0;
/// Below this the run is over and they walk on (the warrior's own walk, px/s).
const V_STOP: f32 = 7.0;
/// Speed a slide starts at, and the kick that starts a snowboard ride (px/s).
/// The pile is whole pixels: a slope of `SLOPE` drops 1 px every 2 columns,
/// and slower than this the flat column between drops stops a slide at birth.
pub const V_START: f32 = 20.0;
pub const V_BOARD: f32 = 50.0;
/// No run lasts longer than this (s): a show, not a distraction.
pub const MAX_RUN_S: f32 = 4.0;
/// A run ending at least this fast (px/s) ends fast; into the screen's edge,
/// half as fast is enough (a crash).
const FAST_END: f32 = 30.0;
/// The jump (#660), all design judgment. Speed (px/s) a rider needs at a crest
/// to leave the snow: a little under half the top speed, so a slow climb over
/// a crest stays on the snow and a fast run off a ramp flies.
pub const JUMP_SPEED: f32 = 28.0;
/// The jump's gravity (px/s²), close to the scene's other arcs but floatier:
/// off a ramp of `SLOPE` at `V_MAX` he rises 7.5 px, about half his height.
pub const JUMP_GRAVITY: f32 = 60.0;
/// The highest a jump rises above its crest (px): a steep ramp at top speed
/// would throw him off the screen's scale.
pub const MAX_JUMP: f32 = 12.0;
/// A lift under this (px) would not be seen: he stays on the snow.
const MIN_JUMP: f32 = 1.0;
/// A ramp must climb more than this (px/px) over `REACH`: one pixel up is a
/// bump in the snow (a flake that settled), not a ramp, and throws nobody.
const MIN_RAMP: f32 = 1.0 / REACH;

/// A rider's run: where it heads, its momentum and the height it started at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Run {
    pub dir: f32,
    momentum: f32,
    start: f32,
    t: f32,
    /// The last frame turned back without moving: a second turn in a row
    /// means both ways climb above the start, and the run is over (#453).
    turned: bool,
    /// How far (px of the view) he has gone on the snow since the run
    /// started, turned or landed: a ramp he never rode up throws nobody.
    travelled: f32,
    /// In the air after a crest, `None` on the snow.
    air: Option<Air>,
}

/// A rider in the air: his height above the ground line and how fast it
/// rises (px and px/s of the view), and how high above the snow that is.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Air {
    y: f32,
    climb: f32,
    above: f32,
}

/// How a run ended: `fast` when still quick, or stopped by the screen's edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct End {
    pub fast: bool,
}

impl Run {
    /// A run toward `dir` (±1) at `speed` px/s, from snow `start` px deep.
    pub fn new(dir: f32, speed: f32, start: f32) -> Self {
        Run {
            dir: dir.signum(),
            momentum: (speed * speed / 2.0).min(V_MAX * V_MAX / 2.0),
            start,
            t: 0.0,
            turned: false,
            travelled: 0.0,
            air: None,
        }
    }

    /// How high above the snow he is (px of the view): 0 on the snow.
    pub fn air(&self) -> f32 {
        self.air.map_or(0.0, |a| a.above)
    }

    pub fn airborne(&self) -> bool {
        self.air.is_some()
    }

    pub fn speed(&self) -> f32 {
        (2.0 * self.momentum).max(0.0).sqrt()
    }

    /// One frame for feet at `x`, kept within `lo..=hi`: where the feet go
    /// next, or how the run ended. Going down adds momentum, every px costs
    /// some; a step that would rise above the start turns them back (they
    /// coast back down), so they never end up higher than they began.
    /// Fast over a crest, they jump (`take_off`); in the air nothing slows
    /// them, and the run's clock runs on but ends it only on the snow.
    /// `view` is how many scene pixels make one pixel of the 270-row view
    /// the numbers here are tuned on: a run looks the same at any
    /// `pixel_scale` (#181), as fast on screen and as far up the next pile.
    pub fn step(&mut self, snow: &Snow, x: f32, lo: f32, hi: f32, dt: f32, view: f32) -> Result<f32, End> {
        self.t += dt;
        let speed = self.speed();
        if self.air.is_none() && (self.t > MAX_RUN_S || speed < V_STOP) {
            return Err(End { fast: speed >= FAST_END });
        }
        let to = x + self.dir * speed * view * dt;
        if to < lo || to > hi {
            return Err(End { fast: speed >= FAST_END / 2.0 }); // into the screen's edge: a crash
        }
        if let Some(a) = self.air {
            // One parabola: exact for any `dt`, so the arc never drifts.
            let y = a.y + a.climb * dt - JUMP_GRAVITY * dt * dt / 2.0;
            let above = y - snow.height_at(to) / view;
            // Feet on the snow again: he lands at the speed he had.
            self.air = (above > 0.0).then_some(Air { y, climb: a.climb - JUMP_GRAVITY * dt, above });
            return Ok(to);
        }
        let (here, there) = (snow.height_at(x), snow.height_at(to));
        if there > self.start {
            if self.turned {
                // Caught in a dip: never turn in place, frame after frame (#453).
                return Err(End { fast: false });
            }
            self.turned = true;
            self.dir = -self.dir;
            self.travelled = 0.0;
            return Ok(x);
        }
        self.turned = false;
        let (drop, went) = ((here - there) / view, (to - x).abs() / view);
        self.momentum = (self.momentum + GRAVITY * drop - FRICTION * went).min(V_MAX * V_MAX / 2.0);
        self.travelled += went;
        self.air = self.take_off(snow, x, to, speed, view);
        if self.air.is_some() {
            self.travelled = 0.0;
        }
        Ok(to)
    }

    /// The jump off a crest this frame went over, if any: the highest column
    /// between `x` and `to` with no higher snow `REACH` px ahead, reached up a
    /// ramp he rode. He leaves it at `speed` times the ramp's slope, measured
    /// over `REACH` px behind it (never over one bumpy column) and steeper
    /// than `MIN_RAMP`.
    fn take_off(&self, snow: &Snow, x: f32, to: f32, speed: f32, view: f32) -> Option<Air> {
        let reach = REACH * view;
        if speed < JUMP_SPEED || self.travelled < REACH {
            return None;
        }
        let went = (to - x).abs();
        let top = (1..=went.ceil() as i32)
            .map(|i| x + self.dir * (i as f32).min(went))
            .reduce(|best, c| if snow.height_at(c) > snow.height_at(best) { c } else { best })?;
        let peak = snow.height_at(top);
        let crest = (1..=reach.round() as i32).all(|i| snow.height_at(top + self.dir * i as f32) <= peak);
        let ramp = (peak - snow.height_at(top - self.dir * reach)) / reach;
        let climb = (speed * ramp).min((2.0 * JUMP_GRAVITY * MAX_JUMP).sqrt());
        (crest && ramp > MIN_RAMP && climb * climb / (2.0 * JUMP_GRAVITY) >= MIN_JUMP).then(|| Air {
            y: peak / view,
            climb,
            above: (peak - snow.height_at(to)) / view,
        })
    }
}

/// Is the pile steep going down from `x` in direction `dir` (±1)?
/// `ice_line` is the ice line's height in pixels. Not while the crest is
/// still ahead: a run from just below it would turn back at its first step
/// and carry them down the side they climbed (#476).
pub fn steep(snow: &Snow, x: f32, dir: f32, ice_line: f32) -> bool {
    let here = snow.height_at(x);
    let ahead = |columns: f32| snow.height_at(x + dir.signum() * columns);
    here >= MIN_DEPTH * ice_line
        && (here - ahead(REACH)) / REACH >= SLOPE
        && (1..REACH as i32).all(|i| ahead(i as f32) <= here)
}

/// Test pile: a peak `height` px tall at column `at` of a `width`-column
/// pile, sides dropping `slope` px per column (whole grains).
#[cfg(test)]
pub(crate) fn peak(width: i32, cap: f32, at: f32, slope: f32, height: f32) -> Snow {
    let mut s = Snow::new(width, cap);
    for i in 0..width {
        let h = (height - (i as f32 - at).abs() * slope).max(0.0).round() as i32;
        for _ in 0..h {
            s.add_grain(i as f32);
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::font;

    #[test]
    fn downhill_on_a_steep_pile_is_steep_uphill_is_not() {
        let s = peak(100, 40.0, 50.0, 0.8, 30.0);
        assert!(steep(&s, 45.0, -1.0, 40.0), "going down the left side");
        assert!(steep(&s, 55.0, 1.0, 40.0), "going down the right side");
        assert!(!steep(&s, 45.0, 1.0, 40.0), "climbing never slides");
    }

    #[test]
    fn a_gentle_pile_or_bare_ground_is_not_steep() {
        assert!(!steep(&peak(100, 40.0, 50.0, 0.25, 30.0), 45.0, -1.0, 40.0), "gentle slope");
        assert!(!steep(&peak(100, 40.0, 50.0, 0.8, 3.0), 50.0, 1.0, 40.0), "too little snow under the feet");
        assert!(!steep(&Snow::new(100, 40.0), 50.0, 1.0, 40.0));
    }

    /// #476: 4 columns ahead a sharp crest is already behind him and the drop
    /// is enough, but the next column is still higher.
    #[test]
    fn a_slide_starts_at_the_crest_never_just_below_it() {
        let s = peak(100, 40.0, 50.0, 1.0, 30.0);
        for (below, dir) in [(49.0, 1.0), (51.0, -1.0)] {
            assert!(!steep(&s, below, dir, 40.0), "from {below}, the crest is still ahead");
        }
        for (x, dir) in [(50.0, 1.0), (50.0, -1.0), (51.0, 1.0), (49.0, -1.0)] {
            assert!(steep(&s, x, dir, 40.0), "from {x}, downhill all the way");
        }
        // A single grain higher within the stretch the slope is measured over.
        for ahead in 1..=REACH as i32 {
            let bump = pile(100, 40.0, |i| match i as i32 - 50 {
                0 => 20.0,
                d if d == ahead => 21.0,
                _ => 10.0,
            });
            assert!(!steep(&bump, 50.0, 1.0, 40.0), "a higher column {ahead} ahead");
        }
    }

    /// A `width`-column pile `height(column)` px deep (whole grains).
    fn pile(width: i32, cap: f32, height: impl Fn(f32) -> f32) -> Snow {
        let mut s = Snow::new(width, cap);
        for i in 0..width {
            for _ in 0..height(i as f32).max(0.0).round() as i32 {
                s.add_grain(i as f32);
            }
        }
        s
    }

    /// Every frame of `run` from feet at `x` until it ends: (x, snow height, speed), and how it ended.
    fn ride_out(snow: &Snow, mut run: Run, mut x: f32, width: f32) -> (Vec<(f32, f32, f32)>, End) {
        let mut path = vec![];
        loop {
            match run.step(snow, x, 0.0, width - 1.0, 1.0 / 30.0, 1.0) {
                Ok(to) => {
                    x = to;
                    path.push((x, snow.height_at(x), run.speed()));
                }
                Err(end) => return (path, end),
            }
        }
    }

    #[test]
    fn a_longer_slope_ends_faster_than_a_shorter_one() {
        let at_bottom = |height: f32| {
            let s = peak(200, 60.0, 100.0, 0.8, height);
            let (path, _) = ride_out(&s, Run::new(1.0, V_START, s.height_at(100.0)), 100.0, 200.0);
            path.iter().find(|p| p.1 == 0.0).map(|p| p.2).expect("reaches the bottom")
        };
        let (short, long) = (at_bottom(12.0), at_bottom(28.0));
        assert!(long > short + 5.0, "speed builds with the drop: {short} then {long}");
        assert!(short > V_START, "a slide speeds up: {short}");
    }

    #[test]
    fn the_run_climbs_the_next_relief_higher_after_a_faster_descent() {
        // A peak at column 40, the flat, then a hill rising from column 85.
        let climb = |height: f32| {
            let s = pile(240, 80.0, |i| (height - (i - 40.0).abs() * 0.8).max((i - 85.0) * 0.5));
            let (path, end) = ride_out(&s, Run::new(1.0, V_START, s.height_at(40.0)), 40.0, 240.0);
            assert!(!end.fast, "it slows to a stop on the hill");
            path.iter().filter(|p| p.0 > 85.0).map(|p| p.1).fold(0.0, f32::max)
        };
        let (low, high) = (climb(20.0), climb(28.0));
        assert!(low > 0.0, "it carries up the other side: {low}");
        assert!(high > low + 2.0, "higher after a longer descent: {low} then {high}");
    }

    #[test]
    fn a_run_never_ends_up_higher_than_it_started_and_coasts_back() {
        // A snowboard kick on a flat pile 10 px deep, toward a ramp rising from column 110.
        let s = pile(240, 80.0, |i| 10.0 + ((i - 110.0) * 0.5).max(0.0));
        let start = s.height_at(100.0);
        let (path, _) = ride_out(&s, Run::new(1.0, V_BOARD, start), 100.0, 240.0);
        assert!(path.iter().all(|p| p.1 <= start), "never above {start}");
        let far = path.iter().map(|p| p.0).fold(0.0, f32::max);
        assert!(path.last().unwrap().0 < far - 10.0, "turned back down the way it came");
    }

    #[test]
    fn speed_and_time_stay_capped_on_a_long_slope() {
        let s = peak(400, 200.0, 0.0, 0.5, 150.0);
        let (path, end) = ride_out(&s, Run::new(1.0, V_START, s.height_at(2.0)), 2.0, 400.0);
        assert!(path.iter().all(|p| p.2 <= V_MAX + 1e-3), "top speed");
        assert!(path.iter().any(|p| p.2 > V_MAX - 1.0), "reaches it");
        assert!(path.len() as f32 <= MAX_RUN_S * 30.0 + 1.0, "{} frames", path.len());
        assert!(end.fast, "cut off while still fast");
    }

    #[test]
    fn a_slow_stop_ends_slow_and_a_crash_into_the_edge_ends_fast() {
        let flat = Snow::new(100, 40.0);
        let (path, end) = ride_out(&flat, Run::new(1.0, V_START, 0.0), 50.0, 100.0);
        assert!(!end.fast && path.len() < 30, "coasts to a stop on the flat in under 1 s: {}", path.len());
        let (_, end) = ride_out(&flat, Run::new(1.0, V_MAX, 0.0), 95.0, 100.0);
        assert!(end.fast, "a crash");
    }

    #[test]
    fn slide_lines_are_short_and_the_font_can_draw_them() {
        use crate::lang::{Native, T};
        for line in Native::ALL.into_iter().flat_map(|n| [T::WarriorSlide.get(n), T::MageSlide.get(n)]) {
            assert!(font::supports(line), "{line}");
            assert!(line.len() <= 24, "{line}");
        }
        // The snowboard taunt (#117), with every language it can name.
        for n in Native::ALL {
            let study = ["en", "es", "pt", "fr", "it", "de"].map(|l| crate::lang::text::language_name(n, l));
            let lines = study.iter().map(|l| T::MageGoStudy.fill(n, &[l])).chain([T::MageSnowboard.get(n).into()]);
            for line in lines {
                assert!(font::supports(&line), "{line}");
                assert!(line.len() <= 24, "{line}");
            }
        }
    }

    /// #660: a run at `speed` whose feet are one column before the crest of a
    /// ramp rising `slope` px per column to 40 px deep at column 100; past it,
    /// a flat 30 px deep to land on. Every frame until the run ends: (x,
    /// height of the feet above the ground line, in the air), and the end.
    fn off_a_crest(speed: f32, slope: f32, mut run: Run) -> (Vec<(f32, f32, bool)>, End) {
        let s = pile(400, 80.0, |i| if i <= 100.0 { 40.0 - (100.0 - i) * slope } else { 30.0 });
        run.momentum = speed * speed / 2.0;
        run.start = 40.0;
        let (mut x, mut path) = (99.0, vec![]);
        loop {
            match run.step(&s, x, 0.0, 399.0, 1.0 / 30.0, 1.0) {
                Ok(to) => {
                    x = to;
                    path.push((x, s.height_at(x) + run.air(), run.airborne()));
                }
                Err(end) => return (path, end),
            }
        }
    }

    /// A run that rode up the ramp before reaching it.
    fn riding(dir: f32) -> Run {
        Run { travelled: REACH, ..Run::new(dir, V_MAX, 40.0) }
    }

    /// How high above the crest the jump went (px), 0 when it never left the snow.
    fn jump(speed: f32, slope: f32) -> f32 {
        let (path, _) = off_a_crest(speed, slope, riding(1.0));
        path.iter().filter(|p| p.2).map(|p| p.1 - 40.0).fold(0.0, f32::max)
    }

    #[test]
    fn at_top_speed_off_a_steep_ramp_he_jumps_about_half_his_height() {
        let high = jump(V_MAX, SLOPE);
        assert!((6.0..=12.0).contains(&high), "{high} px");
        assert!(high * 2.0 <= crate::scene::warrior::HEIGHT as f32 * 1.5, "about half the warrior: {high}");
    }

    #[test]
    fn slower_jumps_lower_and_below_the_take_off_speed_not_at_all() {
        let (fast, half) = (jump(V_MAX, SLOPE), jump(V_MAX / 2.0, SLOPE));
        assert!(half > 0.0 && half < fast, "half speed {half}, top speed {fast}");
        assert_eq!(jump(JUMP_SPEED - 1.0, SLOPE), 0.0, "too slow to leave the snow");
        assert_eq!(jump(V_MAX, MIN_RAMP), 0.0, "one pixel up is a bump, not a ramp");
    }

    #[test]
    fn a_steeper_ramp_never_throws_him_above_the_highest_jump() {
        let high = jump(V_MAX, 1.0);
        assert!(high > jump(V_MAX, SLOPE) && high <= MAX_JUMP, "{high} px");
    }

    #[test]
    fn over_a_flat_crest_nobody_leaves_the_snow() {
        assert_eq!(jump(V_MAX, 0.0), 0.0, "flat up to the edge");
        let flat = pile(200, 40.0, |_| 10.0);
        let (mut run, mut x, mut frames) = (Run { travelled: REACH, ..Run::new(1.0, V_MAX, 10.0) }, 20.0, 0);
        while let Ok(to) = run.step(&flat, x, 0.0, 199.0, 1.0 / 30.0, 1.0) {
            assert!(!run.airborne(), "in the air at {to}");
            (x, frames) = (to, frames + 1);
        }
        assert!(frames > 10, "a run on the flat: {frames} frames");
    }

    #[test]
    fn a_ramp_he_never_rode_up_throws_nobody() {
        // A snowboard kick right below the crest: no run up the ramp yet.
        let (path, _) = off_a_crest(V_MAX, SLOPE, Run::new(1.0, V_MAX, 40.0));
        assert!(path.iter().all(|p| !p.2), "{path:?}");
    }

    #[test]
    fn in_the_air_his_height_follows_one_parabola_under_the_jump_gravity() {
        let (path, _) = off_a_crest(V_MAX, SLOPE, riding(1.0));
        let flight: Vec<f32> = path.iter().take_while(|p| p.2).map(|p| p.1).collect();
        assert!(flight.len() >= 10, "{} frames in the air", flight.len());
        let dt = 1.0 / 30.0;
        for w in flight.windows(3) {
            let curve = w[0] - 2.0 * w[1] + w[2];
            assert!((curve + JUMP_GRAVITY * dt * dt).abs() < 1e-3, "{curve} in {flight:?}");
        }
        assert!(path.iter().all(|p| p.1 >= 30.0), "never below the snow");
    }

    /// #384 and #453 still end the run on the snow, and a landing below the
    /// start is no turn back: the rule holds on the ground only.
    #[test]
    fn he_lands_below_where_he_started_and_the_run_goes_on_and_ends() {
        let (path, end) = off_a_crest(V_MAX, SLOPE, riding(1.0));
        let landed = path.iter().position(|p| !p.2).expect("lands");
        assert!(landed > 0, "took off first");
        let after = &path[landed..];
        assert!(after.len() > 10 && after.iter().all(|p| !p.2), "rides on, on the snow");
        assert!(after.windows(2).all(|w| w[1].0 > w[0].0), "the same way, never turned back");
        assert!(after.iter().all(|p| p.1 == 30.0), "on the snow below the start of 40");
        assert!(!end.fast, "coasts to a stop on the flat");
        // Facing the other way, off the same ramp mirrored: the same jump.
        let s = pile(400, 80.0, |i| if i >= 300.0 { 40.0 - (i - 300.0) * SLOPE } else { 30.0 });
        let (mut run, mut x, mut high) = (riding(-1.0), 301.0, 0.0_f32);
        while let Ok(to) = run.step(&s, x, 0.0, 399.0, 1.0 / 30.0, 1.0) {
            x = to;
            high = high.max(run.air() + s.height_at(x) - 40.0);
        }
        assert!((high - jump(V_MAX, SLOPE)).abs() < 0.5, "{high}");
    }

    #[test]
    fn the_time_in_the_air_counts_and_ends_the_run_once_he_lands() {
        let late = Run { t: MAX_RUN_S - 0.1, ..riding(1.0) };
        let (path, end) = off_a_crest(V_MAX, SLOPE, late);
        let flight = path.iter().filter(|p| p.2).count();
        assert!(flight > 3, "the jump still happens");
        assert_eq!(path.len(), flight + 1, "ends at the first frame on the snow, never in the air");
        assert!(end.fast);
    }

    #[test]
    fn a_jump_into_the_screen_s_edge_ends_as_a_crash() {
        let s = pile(130, 80.0, |i| if i <= 100.0 { 40.0 - (100.0 - i) * SLOPE } else { 30.0 });
        let (mut run, mut x) = (riding(1.0), 99.0);
        let end = loop {
            match run.step(&s, x, 0.0, 129.0, 1.0 / 30.0, 1.0) {
                Ok(to) => x = to,
                Err(end) => break end,
            }
        };
        assert!(end.fast && x <= 129.0, "a crash at {x}");
    }

    /// #453: in a dip, the next column is higher than the start whichever
    /// way the rider faces; the run used to turn back every frame in place
    /// for up to `MAX_RUN_S`. Turned back with nowhere to go, it ends.
    #[test]
    fn a_run_caught_in_a_dip_ends_instead_of_turning_in_place() {
        let s = pile(100, 40.0, |i| if (i - 50.0).abs() < 0.5 { 10.0 } else { 12.0 });
        let x = 50.0;
        let (path, _) = ride_out(&s, Run::new(1.0, V_START, s.height_at(x)), x, 100.0);
        let stuck = path.iter().filter(|(px, _, _)| *px == x).count();
        assert!(stuck <= 1, "{stuck} frames turning in place: {path:?}");
    }
}
