//! The snow blanket: the ground pile, the only snow on the screen (#488),
//! shaded by its depth under the surface. Only the columns whose snow moved
//! are worked out again.

use super::rng::hash01;
use super::snow::{OUTLINE, Snow, shade};
use crate::render::canvas::{CLEAR, Canvas, Rgba, hex};

/// The pile over a screen `w` wide whose ground line is `ground_y`: each
/// column's height, rounded to whole pixels (a flake is one pixel; less than
/// that never shows).
#[derive(PartialEq)]
struct Field {
    w: i32,
    /// Below the ground line (window mode) is the landscape, never snow.
    rows: i32,
    ground_y: i32,
    heights: Vec<i32>,
}

impl Field {
    fn new(w: i32, h: i32, snow: &Snow, ground_y: i32) -> Field {
        let heights = (0..w).map(|x| snow.height_at(x as f32).round() as i32).collect();
        Field { w, rows: h.min(ground_y), ground_y, heights }
    }

    /// First row of column `x` with snow on it.
    fn top(&self, x: i32) -> i32 {
        self.ground_y - self.heights[x as usize]
    }

    fn is_snow(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.w && y < self.rows && y >= self.top(x)
    }
}

/// The blanket as last worked out. A pixel depends only on the snow of its
/// own column (and its neighbors', for the rim), so when a flake lands only
/// those few are worked out again; the rest is copied.
#[derive(Default)]
pub struct Blanket {
    drawn: Option<(Field, bool)>,
    /// Snow or rim color of each pixel above the ground line, CLEAR elsewhere.
    layer: Vec<Rgba>,
    /// Surface pixels that twinkle now and then.
    glint: Vec<bool>,
}

impl Blanket {
    /// Draws the pile: white at the surface, bluer inside, twinkling here and
    /// there; `outline` (over the desktop) adds the dark rim along it.
    pub fn draw(&mut self, c: &mut Canvas, snow: &Snow, ground_y: i32, time: f32, outline: bool) {
        let field = Field::new(c.w, c.h, snow, ground_y);
        let (w, rows) = (field.w, field.rows);
        let kept = match &self.drawn {
            Some((old, o)) if *o == outline && (old.w, old.rows, old.ground_y) == (w, rows, ground_y) => Some(old),
            _ => {
                self.layer = vec![CLEAR; (w * rows).max(0) as usize];
                self.glint = vec![false; self.layer.len()];
                None
            }
        };
        for x in 0..w {
            // A neighbor's rim depends on this column too.
            let near = (x - 1).max(0) as usize..(x + 2).min(w) as usize;
            if kept.is_some_and(|old| old.heights[near.clone()] == field.heights[near]) {
                continue;
            }
            for y in 0..rows {
                let i = (y * w + x) as usize;
                let depth = y - field.top(x);
                let rim = || {
                    outline
                        && depth == -1
                        && [(1, 0), (-1, 0), (0, 1)].iter().any(|&(dx, dy)| field.is_snow(x + dx, y + dy))
                };
                self.layer[i] = if depth >= 0 {
                    shade(depth, x, y)
                } else if rim() {
                    OUTLINE
                } else {
                    CLEAR
                };
                self.glint[i] = depth == 1 && hash01(x, y) > 0.985;
            }
        }
        // One row of rim over the tallest column; above it the screen is clear.
        let band = (0..w).map(|x| field.top(x)).min().unwrap_or(rows) - 1;
        for y in band.max(0)..rows {
            for x in 0..w {
                let i = (y * w + x) as usize;
                if self.layer[i] != CLEAR {
                    let shines = self.glint[i] && (time * 2.0 + hash01(x, y) * 40.0).sin() > 0.6;
                    c.set(x, y, if shines { hex(0xffffff) } else { self.layer[i] });
                }
            }
        }
        self.drawn = Some((field, outline));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pile `g` px high on the first `run` columns of a 120-px-wide screen.
    fn pile(run: usize, g: usize) -> Snow {
        let mut snow = Snow::new(120, 60.0);
        for x in 0..run {
            for _ in 0..g {
                snow.add_grain(x as f32);
            }
        }
        snow
    }

    fn drawn(snow: &Snow, ground_y: i32, outline: bool) -> Canvas {
        let mut c = Canvas::new(120, 80);
        Blanket::default().draw(&mut c, snow, ground_y, 0.0, outline);
        c
    }

    #[test]
    fn a_kept_blanket_still_shows_the_flake_that_just_landed_and_the_snow_that_melted() {
        let mut snow = pile(40, 8);
        let mut kept = Blanket::default();
        kept.draw(&mut Canvas::new(120, 80), &snow, 80, 0.0, true);
        snow.add_grain(90.0);
        kept.draw(&mut Canvas::new(120, 80), &snow, 80, 0.0, true);
        snow.melt(0.5);
        snow.add_grain(119.0);
        let mut again = Canvas::new(120, 80);
        kept.draw(&mut again, &snow, 80, 0.0, true);
        assert_eq!(again.opaque_in(119, 79, 1, 1), 1);
        assert!(
            again.bytes() == drawn(&snow, 80, true).bytes(),
            "the kept blanket matches one worked out from scratch"
        );
    }

    #[test]
    fn snow_is_drawn_only_where_the_pile_is() {
        // #488: nothing up the sides of the screen, whatever the pile's height there.
        let c = drawn(&pile(40, 30), 80, true);
        assert_eq!(c.opaque_in(0, 50, 40, 30), 40 * 30, "the pile, down to the ground");
        assert_eq!(c.opaque_in(0, 0, 120, 49), 0, "nothing above it, the left edge included");
        assert_eq!(c.opaque_in(41, 0, 79, 79), 0, "nothing where none landed, the right edge included");
    }

    #[test]
    fn white_at_the_surface_bluer_inside_and_a_rim_only_over_the_desktop() {
        let snow = pile(60, 30);
        let (plain, lined) = (drawn(&snow, 80, false), drawn(&snow, 80, true));
        assert_eq!(plain.get(30, 50), Some(hex(0xffffff)), "the surface");
        assert_ne!(plain.get(30, 79), Some(hex(0xffffff)), "deep inside");
        assert_eq!(plain.opaque_in(30, 49, 1, 1), 0);
        assert_eq!(lined.get(30, 49), Some(OUTLINE), "rim just over the surface");
    }

    #[test]
    fn window_mode_leaves_the_landscape_below_the_ground_line_alone() {
        let c = drawn(&pile(40, 5), 70, true);
        assert_eq!(c.opaque_in(0, 70, 120, 10), 0, "nothing drawn on the land band");
        assert!(c.opaque_in(0, 60, 40, 10) > 0, "the pile above it is");
    }
}
