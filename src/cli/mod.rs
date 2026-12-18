//! Command-line interface. `snowlearner` with no subcommand starts the app.

pub(crate) mod commands;
mod pack;
pub mod skill;

use crate::config::level::Commitment;
use crate::config::settings::WindowMode;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "snowlearner",
    version,
    about = "A pixel-art frost mage freezes your screen until you practice speaking a language."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Cmd>,
    #[command(flatten)]
    pub run: RunArgs,
}

#[derive(clap::Args, Debug, Clone, Default)]
pub struct RunArgs {
    /// Window mode (overrides config).
    #[arg(long, value_enum, global = true)]
    pub mode: Option<WindowMode>,
    /// Commitment level / compromisso (overrides config).
    #[arg(long, value_enum, global = true)]
    pub level: Option<Commitment>,
    /// Deck/language to practice, e.g. en, es, nl or pt-BR (overrides config).
    #[arg(long, global = true)]
    pub learning: Option<String>,
    /// Your own language: pt-BR or en (overrides config; `setup` saves it).
    #[arg(long, global = true)]
    pub native: Option<String>,
    /// Set by an update that put this version back (#576): its notice says so.
    #[arg(long, hide = true)]
    pub update_failed: bool,
}

#[derive(Subcommand, Debug)]
pub enum Cmd {
    /// Start the app (default).
    Run,
    /// One-time setup, safe to repeat: config, speech model, shortcuts, app launcher.
    Setup {
        /// Language to learn: en, es, nl or pt-BR (default: keep the current one, English at first).
        #[arg(long)]
        lang: Option<String>,
        /// Skip the ~142 MB speech model (you'll confirm phrases with the hotkey).
        #[arg(long)]
        no_model: bool,
    },
    /// Ask the running app for a phrase challenge (bind this to a desktop shortcut on Wayland).
    Say,
    /// Show the end-of-day recap in the running app.
    Summary,
    /// Ask for help mid-lesson: hear the phrase, see what it means and how it sounds (Ctrl+Alt+H).
    Assist,
    /// Open the control panel in the running app.
    Menu,
    /// Register desktop shortcuts for the hotkeys (GNOME; needed on Wayland).
    Shortcuts {
        #[command(subcommand)]
        action: ShortcutAction,
    },
    /// Pause / resume the frost mage in the running app.
    Pause,
    /// Magic hand for 15 s: drag the mage or the warrior around (Ctrl+Alt+G).
    Grab,
    /// Listen to what the computer plays and keep its words, on or off (Ctrl+Alt+O).
    Ambient {
        /// List the words heard instead (works without the app running).
        #[arg(long)]
        words: bool,
    },
    /// Open or close the word card: one word you heard, flip it to see what it means (Ctrl+Alt+F).
    Flashcard,
    /// Your progress: words → expressions → phrases (opens the panel, or prints it
    /// when the app isn't running).
    Progress {
        /// Print it here instead of opening the panel.
        #[arg(long)]
        print: bool,
    },
    /// Close the running app.
    Quit,
    /// Print what you practiced on a day (works without the app running).
    Report {
        /// Day as YYYY-MM-DD (default: today).
        #[arg(long)]
        date: Option<String>,
        /// Also read it aloud.
        #[arg(long)]
        speak: bool,
        /// One line per answer (time, question, mode, try, box move, why it
        /// came, when you began to speak), then how the day went.
        #[arg(long, conflicts_with = "speak")]
        answers: bool,
    },
    /// List the phrases of a deck.
    Decks,
    /// Your own lesson sets: check, add, list, remove (made with /snowlearner-lessons in your agent).
    Pack {
        #[command(subcommand)]
        action: PackAction,
    },
    /// The /snowlearner-lessons interview for your agent (Claude Code): it makes lesson sets with you.
    Skill {
        #[command(subcommand)]
        action: SkillAction,
    },
    /// Manage the config file.
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// Manage the offline speech-recognition model.
    Model {
        #[command(subcommand)]
        action: ModelAction,
    },
    /// Print the text of this version's GitHub release (the release workflow publishes it).
    #[command(hide = true)]
    ReleaseNotes,
    /// Ends an update (#576): the app runs it from the program it replaced, to
    /// open the new version and put the previous one back if it does not start.
    #[command(hide = true)]
    FinishUpdate {
        /// The app's local port: free once the app has closed.
        #[arg(long)]
        port: u16,
    },
    /// Check what works on this machine and how to fix what doesn't.
    Doctor,
    /// Microphones and speakers: list them, test the mic.
    Audio {
        #[command(subcommand)]
        action: AudioAction,
    },
    /// Text-to-speech voices: list and try them.
    Voices {
        #[command(subcommand)]
        action: VoicesAction,
    },
    /// Render the scene to a PNG without opening a window.
    Snapshot {
        out: PathBuf,
        /// Simulated seconds before the frame is captured.
        #[arg(long, default_value_t = 60.0)]
        seconds: f32,
        #[arg(long, default_value_t = 320)]
        width: i32,
        #[arg(long, default_value_t = 180)]
        height: i32,
        /// PNG pixels per art pixel.
        #[arg(long, default_value_t = 3)]
        scale: u32,
        /// Transparent background, like the desktop overlay.
        #[arg(long)]
        overlay: bool,
        /// Show a lesson caption in the frame.
        #[arg(long)]
        caption: bool,
        #[arg(long, default_value_t = 7)]
        seed: u64,
        /// Staged moment to capture.
        #[arg(long, value_enum, default_value_t = Scenario::Idle)]
        scenario: Scenario,
        /// Write an animation: N frames as OUT-000.png, OUT-001.png… (see scripts/render-docs.sh).
        #[arg(long, default_value_t = 1)]
        frames: u32,
        /// Frames per second of the animation.
        #[arg(long, default_value_t = 15)]
        fps: u32,
    },
}

#[derive(clap::ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scenario {
    /// The mage at work, nothing staged.
    Idle,
    /// A lesson: listening with the live meter, then a correct answer's fireball.
    Lesson,
    /// Icicle rain, a summoned friend and the warrior fighting frost mobs.
    Fight,
    /// Pausing: everything is sucked into the orb's black hole.
    Blackhole,
    /// Deep snow: the frost mage summons the ice owl and it drops snowballs.
    Snowstorm,
    /// Deep snow during a lesson: the ice owl flies over and the warrior shoots it (#424, #429).
    OwlLesson,
    /// Deep snow and a streak of 6: the comet falls and leaves burning rocks.
    Comet,
    /// A right answer the fire mage turns into a summon: fire people run out and melt the snow.
    Summon,
    /// The question exercise: an interview question, the answer, its box move.
    Question,
    /// The dialogue exercise: one press, three interview questions in a row,
    /// each answered right, then how many went right (#693).
    Dialogue,
    /// Four right answers in the spell's other forms: fire pillar, phoenix, flame wave, meteor rain.
    Forms,
    /// Meteor rain alone, a blaze then a fireball: rocks falling from the sky onto the frost mage (#431).
    MeteorRain,
    /// Two clicks on the orb, moved off the corner so its whole burst shows (#432).
    OrbPress,
    /// Two monitors side by side as one scene, the left one the primary: the
    /// warrior walks over to the right one and monsters come over both (#423).
    TwoMonitors,
    /// Deep snow and the frost mage's snowboard ride (#454).
    Board,
    /// Snow in steps going down: the warrior skis fast, jumps off each kicker and lands (#476, #660).
    Crest,
    /// Two snow peaks: the frost mage throws ice on his way down one, and the
    /// warrior, cold, skis down the other before he lights his campfire (#477).
    Ski,
    /// The warrior and the frost mage meet and fight, until one is thrown far
    /// away; then they walk on (#495). `--seed` picks the blows and the winner.
    Duel,
    /// The truce after a duel: they come close again and show their anger (#495).
    Truce,
    /// The warrior frozen on the side of a snow peak: monsters go past him and slimes roll down (#489).
    FrozenWarrior,
    /// Hours without practicing: the screen nearly full of snow, then
    /// one right answer (#488).
    Buried,
    /// Asking for help from memory: "Help" opens the help card, the phrase is said, the answer passes (#461).
    Assist,
    /// Ambient listening on: the sign that names the output, then one that says the audio leaves (#462).
    Ambient,
    /// The word card beside the orb: the word, its flip to the meaning, the two answers (#464).
    Flashcard,
    /// The control panel on its PROGRESSO tab, at the panel's own size (one frame).
    Progress,
    /// A lesson set the learner made: the card of new lessons, "Practice now",
    /// and a lesson whose caption names the set (#622).
    NewLessons,
    /// The control panel's "Minhas lições" open, three sets of the learner's (#623; one frame).
    MyLessons,
}

#[derive(Subcommand, Debug)]
pub enum PackAction {
    /// Say what is wrong with a lesson set, lesson by lesson (nothing is installed).
    Check {
        file: PathBuf,
        /// Machine-readable findings, for agents.
        #[arg(long)]
        json: bool,
    },
    /// Check a lesson set and add it; the running app shows it at once.
    Add {
        /// The set's file, or an https link to it.
        file: PathBuf,
        /// Swap an installed set of the same id for this one (your progress is kept).
        #[arg(long)]
        replace: bool,
    },
    /// Your lesson sets, and unfinished interviews.
    List,
    /// Delete a lesson set (your progress is kept), or an unfinished interview.
    Remove {
        id: String,
        /// Delete the unfinished interview with this id instead.
        #[arg(long)]
        draft: bool,
    },
    /// What an agent needs to write lessons for you (language, level, caps, topics in use).
    Context {
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum SkillAction {
    /// Write the skill where your agent finds it ($CLAUDE_CONFIG_DIR/skills, else ~/.claude/skills).
    Install {
        /// Your agent's skills folder, when it keeps them elsewhere.
        #[arg(long)]
        dir: Option<PathBuf>,
    },
}

#[derive(Subcommand, Debug)]
pub enum ConfigAction {
    /// Write a default config file.
    Init {
        #[arg(long)]
        force: bool,
    },
    /// Print where config, decks, history and models live.
    Path,
}

#[derive(Subcommand, Debug)]
pub enum AudioAction {
    /// List microphones (use a name as `mic` in the config or pick it in the panel).
    Mics,
    /// List speakers (used by the http/command voice engines).
    Speakers,
    /// Record from the configured mic with a live meter, then show what was heard.
    TestMic,
}

#[derive(Subcommand, Debug)]
pub enum VoicesAction {
    /// List voices of the configured engine for a language.
    List {
        /// Language code (default: the one you're learning).
        #[arg(long)]
        lang: Option<String>,
    },
    /// Speak a sample sentence.
    Test {
        #[arg(long)]
        lang: Option<String>,
        /// Voice name (default: the configured one for that language).
        #[arg(long)]
        voice: Option<String>,
        /// Custom text.
        #[arg(long)]
        text: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
pub enum ShortcutAction {
    /// Add the snowlearner shortcuts to GNOME (keeps your other shortcuts).
    Install,
    /// Remove the snowlearner shortcuts.
    Remove,
}

#[derive(Subcommand, Debug)]
pub enum ModelAction {
    /// Download a whisper model (tiny ~75MB, base ~142MB, small ~466MB).
    Download {
        /// Defaults to the `model` setting.
        #[arg(long)]
        name: Option<String>,
    },
    /// Print the model path and whether it exists.
    Path,
    /// Time speech recognition on this machine (no microphone needed).
    Bench {
        /// A WAV file to transcribe instead of the built-in clip.
        #[arg(long)]
        wav: Option<PathBuf>,
    },
}

pub fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    commands::dispatch(cli)
}
