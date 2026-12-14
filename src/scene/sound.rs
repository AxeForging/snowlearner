//! Sounds the scene asks for (#163). The scene stays silent and pure: it only
//! queues what happened, and the app plays it (`speech::effects`).
//!
//! Since #387 the warrior and the sliders are heard too, under two rules:
//! what a right answer earns (the finishing strike, its arrow) plays like the
//! spell's hit; the rest of the scene plays only while a lesson is open, so
//! nothing sounds while the learner works.

use super::pyro::Spell;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    /// The fire mage's spell hit the frost mage, by tier.
    Impact(Spell),
    /// A rock of the meteor rain struck the snow before the last one, which is
    /// the `Impact` (#559): a short knock under it.
    RockHit,
    /// A fire person touched the snow (#560), thrown by the spell or the
    /// comet: a soft tick, one for each.
    EmberLand,
    /// The comet landed (6 in a row): the heaviest hit.
    Comet,
    /// The fire mage's spell burst into fire people instead of hitting (#276), by tier.
    Summon(Spell),
    /// The warrior's finishing strike (#113): a quick whoosh of the blade.
    Swing,
    /// An arrow leaves his bow: the string's twang.
    ArrowLoose,
    /// An arrow lands on a mob or the owl: a short thunk.
    ArrowHit,
    /// A slide or a snowboard run starts: a hiss of snow.
    Slide,
    /// The warrior falls at the end of a fast run: a soft thud in the snow.
    Tumble,
}

impl Sound {
    /// For the log.
    pub fn name(self) -> &'static str {
        match self {
            Sound::Impact(Spell::Spark) => "spark impact",
            Sound::Impact(Spell::Fireball) => "fireball impact",
            Sound::Impact(Spell::Blaze) => "blaze impact",
            Sound::RockHit => "meteor rock hit",
            Sound::EmberLand => "fire person landed",
            Sound::Comet => "comet impact",
            Sound::Summon(Spell::Spark) => "spark summon",
            Sound::Summon(Spell::Fireball) => "fireball summon",
            Sound::Summon(Spell::Blaze) => "blaze summon",
            Sound::Swing => "sword swing",
            Sound::ArrowLoose => "arrow loosed",
            Sound::ArrowHit => "arrow hit",
            Sound::Slide => "slide",
            Sound::Tumble => "tumble",
        }
    }
}
