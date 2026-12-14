//! Sound effects (#163), synthesized in code: nothing to download or license,
//! the same sound every time. An impact is a low thump whose pitch falls (the
//! body of the hit), a short burst of crackling noise (the fire) and, for the
//! heaviest ones, a rumble. Heavier spells last longer and sit lower; the comet
//! is the heaviest. Each is brought to the lesson voice's level before it
//! plays (`loudness`). Pure: the app plays what this returns.
//!
//! The scene's own sounds (#387) are lighter: a whoosh of noise swept through
//! a band (the blade, the snow), a short plucked tone (the bowstring), a
//! small thunk. Each sits some dB under the voice (`offset_db`), so the
//! spell's hit stays the loudest thing the learner hears.

use super::loudness;
use crate::scene::pyro::Spell;
use crate::scene::rng::Rng;
use crate::scene::sound::Sound;
use std::f32::consts::TAU;

/// Sample rate of every effect (Hz).
pub const RATE: u32 = 24_000;
/// The thump's attack (s): fast enough to hit, slow enough not to click.
const ATTACK_S: f32 = 0.003;
/// Fade at the very end so the last sample is silent (s).
const FADE_S: f32 = 0.02;
/// A rock of the meteor rain under the last one, the spell's hit (dB, #559):
/// heard on its own, and the final hit stays the loudest.
const ROCK_HIT_DB: f32 = -4.0;
/// A fire person landing (dB, #560): up to six in a second, so a soft tick
/// well under the spell, the comet and the rocks.
const EMBER_LAND_DB: f32 = -10.0;

struct Recipe {
    secs: f32,
    /// The thump's pitch falls from this (Hz)…
    from_hz: f32,
    /// …to this (Hz).
    to_hz: f32,
    /// How fast the thump dies away (s).
    thump_tau: f32,
    /// Share of crackle against the thump.
    crackle: f32,
    crackle_tau: f32,
    /// Share of low rumble (0 = none).
    rumble: f32,
    /// Share of whoosh: noise through a band swept from `whoosh_hz.0` to
    /// `whoosh_hz.1` (Hz), swelling and fading over the sound (0 = none).
    whoosh: f32,
    whoosh_hz: (f32, f32),
    seed: u64,
}

/// No whoosh: the spell's sounds.
const STILL: (f32, (f32, f32)) = (0.0, (0.0, 0.0));

fn recipe(sound: Sound) -> Recipe {
    match sound {
        Sound::Impact(Spell::Spark) => Recipe {
            secs: 0.35,
            from_hz: 240.0,
            to_hz: 95.0,
            thump_tau: 0.06,
            crackle: 0.6,
            crackle_tau: 0.05,
            rumble: 0.0,
            whoosh: STILL.0,
            whoosh_hz: STILL.1,
            seed: 1,
        },
        Sound::Impact(Spell::Fireball) => Recipe {
            secs: 0.6,
            from_hz: 180.0,
            to_hz: 62.0,
            thump_tau: 0.12,
            crackle: 0.45,
            crackle_tau: 0.08,
            rumble: 0.0,
            whoosh: STILL.0,
            whoosh_hz: STILL.1,
            seed: 2,
        },
        Sound::Impact(Spell::Blaze) => Recipe {
            secs: 0.9,
            from_hz: 150.0,
            to_hz: 48.0,
            thump_tau: 0.2,
            crackle: 0.4,
            crackle_tau: 0.12,
            rumble: 0.3,
            whoosh: STILL.0,
            whoosh_hz: STILL.1,
            seed: 3,
        },
        // A rock of the meteor rain before the last one (#559): the spark's
        // short hit, gone before the next rock strikes.
        Sound::RockHit => Recipe { seed: 16, ..recipe(Sound::Impact(Spell::Spark)) },
        // A fire person landing (#560): a tiny high tick of fire, over before
        // the next one a few frames later.
        Sound::EmberLand => Recipe {
            secs: 0.09,
            from_hz: 700.0,
            to_hz: 420.0,
            thump_tau: 0.012,
            crackle: 0.6,
            crackle_tau: 0.025,
            rumble: 0.0,
            whoosh: STILL.0,
            whoosh_hz: STILL.1,
            seed: 17,
        },
        // A summon bursts rather than hits (#276): a light, high whoosh and a
        // crackle of fire, no rumble; bigger summons last a little longer.
        Sound::Summon(spell) => {
            let k = match spell {
                Spell::Spark => 0.0,
                Spell::Fireball => 1.0,
                Spell::Blaze => 2.0,
            };
            Recipe {
                secs: 0.5 + 0.1 * k,
                from_hz: 520.0 - 60.0 * k,
                to_hz: 260.0 - 30.0 * k,
                thump_tau: 0.04 + 0.01 * k,
                crackle: 0.9,
                crackle_tau: 0.12 + 0.03 * k,
                rumble: 0.0,
                whoosh: STILL.0,
                whoosh_hz: STILL.1,
                seed: 5 + k as u64,
            }
        }
        // The blade: a fast high whoosh, rising then falling, and no thump.
        Sound::Swing => Recipe {
            secs: 0.18,
            from_hz: 0.0,
            to_hz: 0.0,
            thump_tau: 0.01,
            crackle: 0.0,
            crackle_tau: 0.01,
            rumble: 0.0,
            whoosh: 1.0,
            whoosh_hz: (1800.0, 4200.0),
            seed: 11,
        },
        // The bowstring: a short pluck that barely falls, a breath of air.
        Sound::ArrowLoose => Recipe {
            secs: 0.12,
            from_hz: 360.0,
            to_hz: 300.0,
            thump_tau: 0.03,
            crackle: 0.0,
            crackle_tau: 0.01,
            rumble: 0.0,
            whoosh: 0.25,
            whoosh_hz: (2500.0, 1500.0),
            seed: 12,
        },
        // The arrow lands: a quick knock, higher and drier than any spell.
        Sound::ArrowHit => Recipe {
            secs: 0.12,
            from_hz: 420.0,
            to_hz: 170.0,
            thump_tau: 0.02,
            crackle: 0.3,
            crackle_tau: 0.02,
            rumble: 0.0,
            whoosh: 0.0,
            whoosh_hz: (0.0, 0.0),
            seed: 13,
        },
        // Snow under skis or a board: a soft hiss sliding down in pitch.
        Sound::Slide => Recipe {
            secs: 0.4,
            from_hz: 0.0,
            to_hz: 0.0,
            thump_tau: 0.01,
            crackle: 0.0,
            crackle_tau: 0.01,
            rumble: 0.0,
            whoosh: 1.0,
            whoosh_hz: (900.0, 450.0),
            seed: 14,
        },
        // The fall: a soft low thud and a crunch of snow.
        Sound::Tumble => Recipe {
            secs: 0.3,
            from_hz: 130.0,
            to_hz: 70.0,
            thump_tau: 0.05,
            crackle: 0.5,
            crackle_tau: 0.06,
            rumble: 0.0,
            whoosh: 0.4,
            whoosh_hz: (700.0, 400.0),
            seed: 15,
        },
        Sound::Comet => Recipe {
            secs: 1.8,
            from_hz: 120.0,
            to_hz: 36.0,
            thump_tau: 0.35,
            crackle: 0.35,
            crackle_tau: 0.2,
            rumble: 0.7,
            whoosh: STILL.0,
            whoosh_hz: STILL.1,
            seed: 4,
        },
    }
}

/// One-pole low-pass coefficient for `hz` at `RATE`.
fn pole(hz: f32) -> f32 {
    (-TAU * hz / RATE as f32).exp()
}

/// The raw sound, mono at `RATE`, before any level matching.
pub fn render(sound: Sound) -> Vec<f32> {
    let r = recipe(sound);
    let mut rng = Rng::new(r.seed);
    let n = (r.secs * RATE as f32) as usize;
    let (hiss_pole, rumble_pole) = (pole(1500.0), pole(90.0));
    let (mut phase, mut low, mut rumble, mut pop) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let (mut band_hi, mut band_lo) = (0.0f32, 0.0f32);
    let fade = (FADE_S * RATE as f32) as usize;
    (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            // The thump: a sine sweeping down, decaying.
            let hz = r.to_hz + (r.from_hz - r.to_hz) * (-t / (r.thump_tau * 0.7)).exp();
            phase = (phase + TAU * hz / RATE as f32) % TAU;
            let thump = phase.sin() * (-t / r.thump_tau).exp();
            // The crackle: high-passed noise plus sparse pops, dying away.
            let white = rng.range(-1.0, 1.0);
            low = hiss_pole * low + (1.0 - hiss_pole) * white;
            if rng.chance(0.004 * (-t / r.crackle_tau).exp()) {
                pop = rng.range(-1.0, 1.0);
            }
            pop *= 0.96;
            let crackle = ((white - low) * 0.6 + pop) * (-t / r.crackle_tau).exp();
            // The rumble: low-passed noise that swells and fades over the sound.
            rumble = rumble_pole * rumble + (1.0 - rumble_pole) * white;
            let swell = (1.0 - (-t / 0.03).exp()) * (-t / (r.secs / 3.0)).exp();
            // The whoosh: the noise between two low-passes an octave apart,
            // the band swept across the sound, swelling and fading.
            let mut whoosh = 0.0;
            if r.whoosh > 0.0 {
                let k = t / r.secs;
                let hz = r.whoosh_hz.0 + (r.whoosh_hz.1 - r.whoosh_hz.0) * k;
                let (top, bottom) = (pole(hz * 1.4), pole(hz * 0.7));
                band_hi = top * band_hi + (1.0 - top) * white;
                band_lo = bottom * band_lo + (1.0 - bottom) * white;
                whoosh = (band_hi - band_lo) * 4.0 * (std::f32::consts::PI * k).sin().powi(2);
            }
            let tail = if i + fade >= n { (n - i) as f32 / fade as f32 } else { 1.0 };
            let attack = 1.0 - (-t / ATTACK_S).exp();
            let thump = if r.from_hz > 0.0 { thump } else { 0.0 };
            (thump + r.crackle * crackle + r.rumble * 12.0 * rumble * swell + r.whoosh * whoosh) * tail * attack
        })
        .collect()
}

/// How far under the lesson voice a sound plays (dB, #387): the spell's
/// hits at its level, the scene's own sounds lower, the frequent ones lowest.
pub fn offset_db(sound: Sound) -> f32 {
    match sound {
        Sound::Impact(_) | Sound::Comet | Sound::Summon(_) => 0.0,
        Sound::RockHit => ROCK_HIT_DB,
        Sound::EmberLand => EMBER_LAND_DB,
        Sound::Swing => -6.0,
        Sound::ArrowHit => -8.0,
        Sound::ArrowLoose => -10.0,
        Sound::Slide | Sound::Tumble => -12.0,
    }
}

/// The sound at `reference` LUFS (the lesson voice's level) plus its
/// `offset_db`, never clipping.
pub fn at_level(sound: Sound, reference: f32) -> Vec<f32> {
    loudness::match_level(&render(sound), RATE, reference + offset_db(sound))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Sound; 4] =
        [Sound::Impact(Spell::Spark), Sound::Impact(Spell::Fireball), Sound::Impact(Spell::Blaze), Sound::Comet];
    /// The fire mage's summon (#276), by tier.
    const SUMMONS: [Sound; 3] =
        [Sound::Summon(Spell::Spark), Sound::Summon(Spell::Fireball), Sound::Summon(Spell::Blaze)];

    /// The scene's own sounds (#387).
    const SCENE: [Sound; 5] = [Sound::Swing, Sound::ArrowLoose, Sound::ArrowHit, Sound::Slide, Sound::Tumble];

    /// Every sound there is.
    fn every() -> impl Iterator<Item = Sound> {
        ALL.into_iter().chain(SUMMONS).chain(SCENE).chain([Sound::RockHit, Sound::EmberLand])
    }

    /// Share of the energy under ~150 Hz.
    fn low_share(v: &[f32]) -> f32 {
        let p = pole(150.0);
        let mut lp = 0.0f32;
        let (mut low, mut all) = (0.0f32, 0.0f32);
        for &s in v {
            lp = p * lp + (1.0 - p) * s;
            low += lp * lp;
            all += s * s;
        }
        low / all
    }

    #[test]
    fn heavier_hits_last_longer_and_sit_lower() {
        let lens: Vec<usize> = ALL.iter().map(|&s| render(s).len()).collect();
        assert!(lens.windows(2).all(|w| w[0] < w[1]), "lengths {lens:?}");
        let lows: Vec<f32> = ALL.iter().map(|&s| low_share(&render(s))).collect();
        assert!(lows.windows(2).all(|w| w[0] < w[1]), "low-end shares {lows:?}");
    }

    #[test]
    fn every_sound_plays_at_the_voice_level_without_clipping() {
        // SAPI's level and the learner's Kokoro voice, measured for #162.
        for reference in [loudness::SYSTEM_VOICE, -25.0] {
            for s in every() {
                let v = at_level(s, reference);
                let l = loudness::level(&v, RATE).unwrap();
                let want = reference + offset_db(s);
                assert!((l - want).abs() <= 1.0, "{s:?} at {l} LUFS for {want}");
                let peak = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
                assert!(peak <= loudness::CEILING + 1e-6, "{s:?} peaks at {peak}");
            }
        }
    }

    #[test]
    fn a_sound_starts_and_ends_without_a_click() {
        for s in every() {
            let v = render(s);
            assert!(v[0].abs() < 0.05 && v[v.len() - 1].abs() < 1e-3, "{s:?}: {} … {}", v[0], v[v.len() - 1]);
        }
    }

    #[test]
    fn a_summon_sounds_lighter_than_the_hit_it_replaces() {
        // Every sound plays at the voice's level, so lighter means less low end.
        for spell in [Spell::Spark, Spell::Fireball, Spell::Blaze] {
            let (summon, hit) = (render(Sound::Summon(spell)), render(Sound::Impact(spell)));
            assert!(low_share(&summon) < low_share(&hit), "{spell:?}: {} vs {}", low_share(&summon), low_share(&hit));
        }
        let lens: Vec<usize> = SUMMONS.iter().map(|&s| render(s).len()).collect();
        assert!(lens.windows(2).all(|w| w[0] < w[1]), "a bigger summon lasts longer: {lens:?}");
    }

    #[test]
    fn a_landing_fire_person_is_a_soft_tick_10_db_under_the_voice_and_never_clips() {
        for reference in [loudness::SYSTEM_VOICE, -25.0] {
            let v = at_level(Sound::EmberLand, reference);
            let gap = reference - loudness::level(&v, RATE).unwrap();
            assert!((gap - 10.0).abs() <= 1.0, "{gap} dB under the voice at {reference}");
            let peak = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(peak <= loudness::CEILING + 1e-6, "peaks at {peak}");
        }
        // Six land within a second: each tick is over well before the next frames.
        assert!(render(Sound::EmberLand).len() <= RATE as usize / 8, "short");
        assert!(offset_db(Sound::EmberLand) < offset_db(Sound::ArrowLoose) + 1e-3, "under the scene's own sounds");
    }

    #[test]
    fn a_rock_of_the_rain_is_a_short_knock_4_db_under_the_last_one() {
        let rock = at_level(Sound::RockHit, -25.0);
        for spell in [Spell::Spark, Spell::Fireball, Spell::Blaze] {
            let last = at_level(Sound::Impact(spell), -25.0);
            let gap = loudness::level(&last, RATE).unwrap() - loudness::level(&rock, RATE).unwrap();
            assert!((gap - 4.0).abs() <= 0.5, "{spell:?}: {gap} dB under the last rock");
        }
        // Six of them fall 0.2 s apart: the knock is over before the next one.
        let energy = |v: &[f32]| v.iter().map(|x| x * x).sum::<f32>();
        let next = (0.2 * RATE as f32) as usize;
        assert!(energy(&rock[next..]) < 0.01 * energy(&rock), "still sounding when the next rock strikes");
    }

    #[test]
    fn the_same_sound_is_the_same_every_time() {
        assert_eq!(render(Sound::Comet), render(Sound::Comet));
        assert_ne!(render(Sound::Comet), render(Sound::Impact(Spell::Blaze)));
    }

    #[test]
    fn the_scene_sounds_play_under_the_spell_and_are_short() {
        for s in SCENE {
            assert!(offset_db(s) <= -6.0, "{s:?} under the voice and the hit");
            assert!(render(s).len() as f32 <= 0.4 * RATE as f32, "{s:?} short");
            let (hit, it) = (at_level(Sound::Impact(Spell::Spark), -20.0), at_level(s, -20.0));
            let (l_hit, l_it) = (loudness::level(&hit, RATE).unwrap(), loudness::level(&it, RATE).unwrap());
            assert!(l_it < l_hit - 5.0, "{s:?}: {l_it} vs the lightest hit {l_hit}");
        }
        // The swing repeats in a lesson's fights: the shortest of them, and no low end.
        assert!(render(Sound::Swing).len() < render(Sound::Slide).len());
        assert!(low_share(&render(Sound::Swing)) < 0.01, "{}", low_share(&render(Sound::Swing)));
    }

    #[test]
    fn every_sound_is_its_own_and_the_same_every_time() {
        let all: Vec<Sound> = every().collect();
        for (i, &a) in all.iter().enumerate() {
            assert_eq!(render(a), render(a), "{a:?} renders the same");
            for &b in &all[i + 1..] {
                assert_ne!(render(a), render(b), "{a:?} vs {b:?}");
            }
            assert!(all.iter().filter(|&&b| b.name() == a.name()).count() == 1, "{a:?} has its own name");
        }
    }
}
