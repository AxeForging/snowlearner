//! `snowlearner skill install` (#621): writes the `/snowlearner-lessons`
//! skill, embedded in this binary, where the learner's agent finds it. The
//! skill and the `pack` commands it calls always come from the same version.
//! Never run by `setup` or the installers: the learner asks for it.

use crate::config::settings::Settings;
use crate::lang::T;
use anyhow::{Result, bail};
use std::path::{Path, PathBuf};

/// The skill as shipped (`skills/snowlearner-lessons/SKILL.md`).
pub const SKILL: &str = include_str!("../../skills/snowlearner-lessons/SKILL.md");
pub const NAME: &str = "snowlearner-lessons";

/// The agent's skills folder: `--dir`, else `$CLAUDE_CONFIG_DIR/skills`, else
/// `~/.claude/skills`. None when there is no home folder to fall back to.
pub fn skills_dir(dir: Option<&Path>) -> Option<PathBuf> {
    if let Some(d) = dir {
        return Some(d.to_path_buf());
    }
    if let Some(c) = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|c| !c.is_empty()) {
        return Some(PathBuf::from(c).join("skills"));
    }
    directories::BaseDirs::new().map(|b| b.home_dir().join(".claude").join("skills"))
}

/// Where the skill file goes inside a skills folder.
pub fn file(skills_dir: &Path) -> PathBuf {
    skills_dir.join(NAME).join("SKILL.md")
}

/// What is at `path`: nothing, an older copy, or this version's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Missing,
    Older,
    Current,
}

pub fn state(path: &Path) -> State {
    match std::fs::read_to_string(path) {
        Err(_) => State::Missing,
        Ok(s) if s == SKILL => State::Current,
        Ok(_) => State::Older,
    }
}

pub fn install(settings: &Settings, dir: Option<&Path>) -> Result<()> {
    let n = settings.native;
    let Some(skills) = skills_dir(dir) else { bail!("{}", T::SkillNoHome.get(n)) };
    let path = file(&skills);
    let shown = path.display().to_string();
    let line = match state(&path) {
        State::Current => T::SkillCurrent,
        before => {
            std::fs::create_dir_all(path.parent().expect("the skill file has a folder"))?;
            std::fs::write(&path, SKILL)?;
            if before == State::Older { T::SkillUpdated } else { T::SkillInstalled }
        }
    };
    println!("{}", line.fill(n, &[&shown]));
    println!("{}", T::SkillNext.get(n));
    Ok(())
}

/// The `doctor` line: where the skill is, or how to get it.
pub fn doctor_line() -> String {
    let Some(path) = skills_dir(None).map(|d| file(&d)) else {
        return "!! skill         no home folder — `snowlearner skill install --dir <agent skills folder>`".into();
    };
    match state(&path) {
        State::Current => format!("ok skill         {} (/snowlearner-lessons)", path.display()),
        State::Older => {
            format!("!! skill         older copy at {} — `snowlearner skill install` updates it", path.display())
        }
        State::Missing => {
            "   skill         not installed — `snowlearner skill install`, then /snowlearner-lessons in your agent"
                .into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Cli;
    use clap::CommandFactory;

    /// Every `snowlearner …` command the skill names, as written between backticks.
    fn named_commands() -> Vec<String> {
        SKILL.split('`').skip(1).step_by(2).filter(|s| s.starts_with("snowlearner ")).map(str::to_string).collect()
    }

    /// Whether `line` (e.g. "snowlearner pack add <file> --replace") is a real
    /// command of this binary, with real flags. Placeholders (`<…>`, `[…]`) are skipped.
    fn exists(line: &str) -> std::result::Result<(), String> {
        let mut cmd = Cli::command();
        let mut words = line.split_whitespace().skip(1).peekable();
        while let Some(w) = words.peek() {
            if w.starts_with('<') || w.starts_with('[') || w.starts_with('-') {
                break;
            }
            let w = words.next().unwrap();
            cmd = cmd.find_subcommand(w).cloned().ok_or_else(|| format!("{line:?}: no subcommand {w:?}"))?;
        }
        for w in words {
            let flag = w.trim_start_matches('[').trim_end_matches(']');
            let Some(long) = flag.strip_prefix("--") else { continue };
            if !cmd.get_arguments().any(|a| a.get_long() == Some(long)) {
                return Err(format!("{line:?}: no flag --{long}"));
            }
        }
        Ok(())
    }

    #[test]
    fn every_command_the_skill_names_exists_with_its_flags() {
        let named = named_commands();
        assert!(named.len() >= 8, "the skill names its commands between backticks: {named:?}");
        let missing: Vec<String> = named.iter().filter_map(|c| exists(c).err()).collect();
        assert!(missing.is_empty(), "the skill drifted from the CLI:\n{}", missing.join("\n"));
    }

    #[test]
    fn the_drift_check_catches_a_command_or_flag_the_cli_lacks() {
        assert!(exists("snowlearner pack add <file> --replace").is_ok());
        assert!(exists("snowlearner pack export <id>").is_err(), "an unknown subcommand");
        assert!(exists("snowlearner pack add <file> --yes").is_err(), "an unknown flag");
        assert!(exists("snowlearner pack remove <id> [--draft]").is_ok(), "an optional flag in brackets");
    }

    #[test]
    fn the_skill_has_its_name_and_a_description() {
        let front = SKILL.strip_prefix("---\n").and_then(|s| s.split_once("\n---\n")).map(|(f, _)| f);
        let front = front.expect("SKILL.md starts with YAML frontmatter");
        assert!(front.lines().any(|l| l == format!("name: {NAME}")), "{front}");
        assert!(front.lines().any(|l| l.starts_with("description: ") && l.len() > 80), "{front}");
    }

    #[test]
    fn the_skills_folder_follows_the_flag_then_the_agents_config_dir() {
        let flag = Path::new("/tmp/agent-skills");
        assert_eq!(skills_dir(Some(flag)), Some(flag.to_path_buf()));
        assert_eq!(file(flag), flag.join("snowlearner-lessons").join("SKILL.md"));
    }
}
