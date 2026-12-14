//! The shape a right answer's spell takes on its way to the frost mage
//! (#388). Every form flies the fireball's own flight, from the fire mage's
//! hands to the same point on the frost mage, and lands the same hit there
//! (melt, flash, sound): only the path and the look change. The meteor rain
//! shares that melt among its rocks, the first one at the fireball's
//! instant and the last one the hit on him (#559); the flame wave melts a share of it as a path while it
//! runs (#561). The form is drawn at
//! random for every cast, on its own seeded stream, and the fireball stays the
//! most common.

use super::pyro::Spell;
use super::rng::Rng;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// The fire mage's classic: a ball of fire on an arc.
    Fireball,
    /// A crack glows on the snow under the frost mage, then a column of
    /// fire rises from it (`pillar`).
    FirePillar,
    /// A bird of fire flies a high arc and dives on him (`phoenix`).
    Phoenix,
    /// A flame runs along the snow to him and rears up to hit (`wave`).
    FlameWave,
    /// Small meteors falling from the sky one after another, all over the
    /// screen and the last one on him (`meteor`, #397, #431, #559).
    MeteorRain,
}

impl Form {
    /// The forms besides the fireball, each as likely as the others.
    pub const NEW: [Form; 4] = [Form::FirePillar, Form::Phoenix, Form::FlameWave, Form::MeteorRain];

    /// One draw: a new form with probability `odds` (shared equally among
    /// them), else the fireball. Draws twice from `rng` whatever comes out,
    /// so the stream never depends on the result.
    pub fn roll(rng: &mut Rng, odds: f32) -> Form {
        let (new, which) = (rng.f32() < odds, rng.f32());
        if !new {
            return Form::Fireball;
        }
        Form::NEW[((which * Form::NEW.len() as f32) as usize).min(Form::NEW.len() - 1)]
    }

    /// Where the spell is at `k` (0 = leaving his hands, 1 = landing) on its
    /// way from `from` to `to`; `ground(x)` is the snow's surface at `x`.
    /// The fireball flies on its own (the scene's ballistic arc) and the rain
    /// as its rocks, so they are not asked; every form ends exactly on `to`.
    pub fn at(self, spell: Spell, from: (f32, f32), to: (f32, f32), k: f32, ground: impl Fn(f32) -> f32) -> (f32, f32) {
        let k = k.clamp(0.0, 1.0);
        let x = from.0 + (to.0 - from.0) * k;
        match self {
            Form::Fireball | Form::FirePillar | Form::MeteorRain => (x, from.1 + (to.1 - from.1) * k),
            Form::Phoenix => {
                let rise = PHOENIX_RISE + 4.0 * spell.radius() as f32;
                (x, from.1 + (to.1 - from.1) * k * k - rise * 4.0 * k * (1.0 - k))
            }
            Form::FlameWave => {
                let skim = ground(x) - super::wave::SKIM;
                if k < super::wave::REAR {
                    (x, skim)
                } else {
                    let r = (k - super::wave::REAR) / (1.0 - super::wave::REAR);
                    (x, skim + (to.1 - skim) * r * r)
                }
            }
        }
    }
}

/// How high the phoenix climbs over a straight line (px), before the tier's share.
const PHOENIX_RISE: f32 = 30.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_draw_is_seeded_and_the_fireball_most_common() {
        let draw = |seed: u64| {
            let mut rng = Rng::new(seed);
            (0..3000).map(|_| Form::roll(&mut rng, 0.6)).collect::<Vec<Form>>()
        };
        assert_eq!(draw(4), draw(4), "the same seed, the same forms");
        assert_ne!(draw(4), draw(5));
        let forms = draw(4);
        let share = |f: Form| forms.iter().filter(|&&x| x == f).count() as f32 / forms.len() as f32;
        assert!((share(Form::Fireball) - 0.4).abs() < 0.03, "fireball {}", share(Form::Fireball));
        for f in Form::NEW {
            assert!((share(f) - 0.15).abs() < 0.03, "{f:?} {}", share(f));
            assert!(share(Form::Fireball) > share(f), "the fireball stays the most common");
        }
        let mut rng = Rng::new(4);
        assert!((0..200).all(|_| Form::roll(&mut rng, 0.0) == Form::Fireball), "odds 0: only the fireball");
    }

    #[test]
    fn every_form_ends_on_the_target_and_never_runs_under_the_snow() {
        let ground = |x: f32| 100.0 - x * 0.1;
        let (from, to) = ((20.0, 80.0), (180.0, 70.0));
        for spell in [Spell::Spark, Spell::Fireball, Spell::Blaze] {
            for f in Form::NEW {
                assert_eq!(f.at(spell, from, to, 1.0, ground), to, "{f:?} {spell:?}");
                for i in 0..=20 {
                    let (x, y) = f.at(spell, from, to, i as f32 / 20.0, ground);
                    assert!(y <= ground(x) + 0.01, "{f:?} at {i}/20 under the snow: {y} vs {}", ground(x));
                }
            }
            let peak =
                (0..=20).map(|i| Form::Phoenix.at(spell, from, to, i as f32 / 20.0, ground).1).fold(f32::MAX, f32::min);
            assert!(peak < to.1 - PHOENIX_RISE * 0.5, "the phoenix flies high: {peak}");
        }
    }
}
