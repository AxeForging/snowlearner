//! What changed in each version (#570), as `release-notes.toml` tells it: the
//! rules that say which notes are due on this start, and the text of a GitHub
//! release. Pure: the caller brings the versions, and nothing here reads a
//! clock, a window or the network.

use crate::lang::{Native, T};
use anyhow::{Context, Result, anyhow, bail};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

const BUILT_IN: &str = include_str!("../../release-notes.toml");

/// The history's `meta` key with the newest version the learner has seen.
pub const LAST_SEEN_KEY: &str = "last_seen_version";

/// A version compared as numbers: 0.1.100 is newer than 0.1.99.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "String")]
pub struct Version(u32, u32, u32);

impl Version {
    /// The version of this program.
    pub fn running() -> Version {
        env!("CARGO_PKG_VERSION").parse().expect("Cargo.toml has a plain version")
    }
}

impl FromStr for Version {
    type Err = anyhow::Error;

    /// Reads "0.1.119", or the release tag "v0.1.119".
    fn from_str(s: &str) -> Result<Version> {
        let numbers: Option<Vec<u32>> =
            s.strip_prefix('v').unwrap_or(s).split('.').map(|part| part.parse().ok()).collect();
        match numbers.as_deref() {
            Some(&[major, minor, patch]) => Ok(Version(major, minor, patch)),
            _ => Err(anyhow!("{s:?} is not a version like 0.1.119")),
        }
    }
}

impl TryFrom<String> for Version {
    type Error = anyhow::Error;

    fn try_from(s: String) -> Result<Version> {
        s.parse()
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Improvement,
    Fix,
}

impl Kind {
    pub const ALL: [Kind; 2] = [Kind::Improvement, Kind::Fix];

    /// What the notes of this kind come under.
    pub fn heading(self, native: Native) -> &'static str {
        match self {
            Kind::Improvement => T::NewsImprovements.get(native),
            Kind::Fix => T::NewsFixes.get(native),
        }
    }
}

/// One change, in both languages: a line without one of them does not read.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Line {
    #[serde(rename = "pt-BR")]
    pt_br: String,
    en: String,
}

/// A change as the card shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub version: Version,
    pub kind: Kind,
    line: Line,
}

impl Note {
    pub fn text(&self, native: Native) -> &str {
        match native {
            Native::PtBr => &self.line.pt_br,
            Native::En => &self.line.en,
        }
    }
}

/// The notes of one version. Fields this program does not know are ignored:
/// the file of a newer version is still read (#571).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Section {
    improvement: Vec<Line>,
    fix: Vec<Line>,
    /// The version has nothing to tell the learner.
    quiet: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(transparent)]
pub struct ReleaseNotes {
    versions: BTreeMap<Version, Section>,
}

impl ReleaseNotes {
    /// The notes inside this program.
    pub fn built_in() -> ReleaseNotes {
        ReleaseNotes::parse(BUILT_IN).expect("release-notes.toml must be valid")
    }

    pub fn parse(text: &str) -> Result<ReleaseNotes> {
        toml::from_str(text).context("reading the release notes")
    }

    /// Every note in the file, oldest version first.
    #[cfg(test)]
    pub fn all(&self) -> Vec<Note> {
        self.versions.keys().flat_map(|v| self.of(*v)).collect()
    }

    /// The newest version in the file.
    pub fn newest(&self) -> Option<Version> {
        self.versions.last_key_value().map(|(version, _)| *version)
    }

    /// The notes of `version`, improvements first.
    pub fn of(&self, version: Version) -> Vec<Note> {
        let Some(section) = self.versions.get(&version) else { return Vec::new() };
        let notes = |kind, lines: &[Line]| {
            lines.iter().map(|line| Note { version, kind, line: line.clone() }).collect::<Vec<_>>()
        };
        [notes(Kind::Improvement, &section.improvement), notes(Kind::Fix, &section.fix)].concat()
    }

    /// The notes of every version after `after` and up to `upto`, the newest
    /// version first: what someone who goes from one to the other gets.
    pub fn between(&self, after: Version, upto: Version) -> Vec<Note> {
        self.versions.keys().rev().filter(|v| **v > after && **v <= upto).flat_map(|v| self.of(*v)).collect()
    }

    /// The text of the GitHub release of `version`: its notes in both
    /// languages, then how to install. An error when the file says nothing
    /// about it, so a release never goes out without its notes.
    pub fn release_text(&self, version: Version) -> Result<String> {
        // Installed apps take the newest section as the newest version: a section
        // ahead of the release would announce a version that does not exist (#582).
        if let Some(newest) = self.newest().filter(|newest| *newest > version) {
            bail!(
                "release-notes.toml has a section for {newest}, newer than the version being released {version}: \
                 rename or remove it"
            );
        }
        let notes = self.of(version);
        if notes.is_empty() && !self.versions.get(&version).is_some_and(|s| s.quiet) {
            bail!("release-notes.toml says nothing about {version}: add its lines, or `quiet = true`");
        }
        let mut out = String::new();
        for native in Native::ALL.into_iter().filter(|_| !notes.is_empty()) {
            out += &format!("## {}\n\n", T::NewsHeading.get(native));
            for kind in Kind::ALL {
                let lines: String =
                    notes.iter().filter(|n| n.kind == kind).map(|n| format!("- {}\n", n.text(native))).collect();
                if !lines.is_empty() {
                    out += &format!("**{}**\n\n{lines}\n", kind.heading(native));
                }
            }
        }
        if !out.is_empty() {
            out += "---\n\n";
        }
        let install = Native::ALL.map(|native| T::ReleaseInstall.get(native));
        Ok(out + &install.join("\n\n") + "\n")
    }
}

/// What to do with the notes on this start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Due {
    /// Show these, and record the running version once the card is closed.
    Show(Vec<Note>),
    /// Nothing to show: record the running version now.
    Record,
    /// Nothing to show, and nothing to record.
    Nothing,
}

/// Which notes are due when `running` opens and `last_seen` was the newest
/// version seen so far. `practiced`: the history has practice in it, which
/// tells a learner from before this was recorded from a first installation.
pub fn due(notes: &ReleaseNotes, last_seen: Option<Version>, running: Version, practiced: bool) -> Due {
    let news = match last_seen {
        Some(last) if running <= last => return Due::Nothing,
        Some(last) => notes.between(last, running),
        None if practiced => notes.of(running),
        None => Vec::new(),
    };
    if news.is_empty() { Due::Record } else { Due::Show(news) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::font;

    fn v(s: &str) -> Version {
        s.parse().unwrap()
    }

    fn notes() -> ReleaseNotes {
        ReleaseNotes::parse(
            r#"
            ["0.1.99"]
            fix = [{ pt-BR = "c99", en = "f99" }]
            ["0.1.100"]
            improvement = [{ pt-BR = "m100a", en = "i100a" }, { pt-BR = "m100b", en = "i100b" }]
            fix = [{ pt-BR = "c100", en = "f100" }]
            ["0.1.101"]
            quiet = true
            ["0.1.102"]
            improvement = [{ pt-BR = "m102", en = "i102" }]
            "#,
        )
        .unwrap()
    }

    /// The fixture as the release of `version` sees it: no section newer than it.
    fn notes_as_of(version: Version) -> ReleaseNotes {
        let mut notes = notes();
        notes.versions.retain(|v, _| *v <= version);
        notes
    }

    fn texts(notes: &[Note]) -> Vec<&str> {
        notes.iter().map(|n| n.text(Native::En)).collect()
    }

    fn shown(due: &Due) -> Vec<&str> {
        match due {
            Due::Show(notes) => texts(notes),
            other => panic!("nothing shown: {other:?}"),
        }
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(v("0.1.100") > v("0.1.99"));
        assert!(v("0.2.0") > v("0.1.200"));
        assert!(v("1.0.0") > v("0.99.99"));
        assert_eq!(v("v0.1.119"), v("0.1.119"), "a release tag is its version");
        assert_eq!(v("v0.1.119").to_string(), "0.1.119");
        for bad in ["", "0.1", "0.1.2.3", "0.1.x", "0.1.-1", "banana"] {
            assert!(bad.parse::<Version>().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn an_update_shows_every_skipped_version_newest_first() {
        let due = due(&notes(), Some(v("0.1.98")), v("0.1.102"), true);
        assert_eq!(shown(&due), ["i102", "i100a", "i100b", "f100", "f99"]);
    }

    #[test]
    fn the_version_already_seen_and_the_ones_after_the_running_one_stay_out() {
        assert_eq!(shown(&due(&notes(), Some(v("0.1.99")), v("0.1.101"), true)), ["i100a", "i100b", "f100"]);
    }

    #[test]
    fn the_same_version_again_shows_nothing() {
        assert_eq!(due(&notes(), Some(v("0.1.102")), v("0.1.102"), true), Due::Nothing);
    }

    #[test]
    fn a_first_installation_shows_nothing_and_is_recorded() {
        assert_eq!(due(&notes(), None, v("0.1.102"), false), Due::Record);
    }

    #[test]
    fn a_learner_from_before_this_feature_gets_the_running_version_only() {
        assert_eq!(shown(&due(&notes(), None, v("0.1.102"), true)), ["i102"]);
        assert_eq!(due(&notes(), None, v("0.1.101"), true), Due::Record, "a quiet version has nothing to show");
    }

    #[test]
    fn an_older_version_shows_nothing_and_keeps_the_newest_recorded() {
        assert_eq!(due(&notes(), Some(v("0.1.102")), v("0.1.100"), true), Due::Nothing);
    }

    #[test]
    fn an_update_with_nothing_to_tell_is_recorded_at_once() {
        assert_eq!(due(&notes(), Some(v("0.1.100")), v("0.1.101"), true), Due::Record);
        assert_eq!(due(&notes(), Some(v("0.1.102")), v("0.1.103"), true), Due::Record, "a version without a section");
    }

    #[test]
    fn a_line_in_one_language_only_does_not_read() {
        assert!(ReleaseNotes::parse("[\"0.1.1\"]\nfix = [{ pt-BR = \"só em português\" }]").is_err());
        assert!(ReleaseNotes::parse("[\"0.1.1\"]\nfix = [{ en = \"only in English\" }]").is_err());
        assert!(ReleaseNotes::parse("[\"next\"]\nquiet = true").is_err(), "a section is a version");
    }

    #[test]
    fn a_newer_file_with_fields_this_version_does_not_know_still_reads() {
        let newer = ReleaseNotes::parse(
            "[\"9.0.0\"]\nsecurity = [1]\nfix = [{ pt-BR = \"c\", en = \"f\", es = \"a\" }]\nmacos = true",
        );
        assert_eq!(texts(&newer.unwrap().of(v("9.0.0"))), ["f"]);
    }

    #[test]
    fn the_release_text_has_the_notes_in_both_languages_and_how_to_install() {
        let text = notes_as_of(v("0.1.100")).release_text(v("0.1.100")).unwrap();
        let expected = "## Novidades\n\n**Melhorias**\n\n- m100a\n- m100b\n\n**Correções**\n\n- c100\n\n\
                        ## What's new\n\n**Improvements**\n\n- i100a\n- i100b\n\n**Fixes**\n\n- f100\n\n---\n\n";
        assert!(text.starts_with(expected), "{text}");
        let install = &text[expected.len()..];
        assert!(install.starts_with("Instale com um comando: veja o README."), "{install}");
        assert!(install.contains("Install with one command"), "{install}");
        assert!(!text.contains("102") && !text.contains("99"), "only its own version: {text}");
    }

    #[test]
    fn a_quiet_release_has_only_the_install_text_and_one_without_notes_is_refused() {
        let quiet = notes_as_of(v("0.1.101")).release_text(v("0.1.101")).unwrap();
        assert!(quiet.starts_with("Instale com um comando") && !quiet.contains('#'), "{quiet}");
        let missing = notes().release_text(v("0.1.103")).unwrap_err().to_string();
        assert!(missing.contains("0.1.103") && missing.contains("release-notes.toml"), "{missing}");
    }

    #[test]
    fn a_release_refuses_a_file_with_a_section_newer_than_its_version() {
        let too_new = ReleaseNotes::parse("[\"0.1.120\"]\nquiet = true\n[\"0.1.121\"]\nquiet = true").unwrap();
        let refused = too_new.release_text(v("0.1.120")).unwrap_err().to_string();
        assert!(refused.contains("0.1.121") && refused.contains("0.1.120"), "{refused}");
    }

    #[test]
    fn a_release_whose_version_is_the_newest_section_is_accepted() {
        let file = ReleaseNotes::parse("[\"0.1.119\"]\nquiet = true\n[\"0.1.120\"]\nquiet = true").unwrap();
        assert!(file.release_text(v("0.1.120")).is_ok());
    }

    // ------------------------------------------------------------ the real file

    #[test]
    fn the_version_in_cargo_toml_has_notes_or_says_it_has_nothing_to_tell() {
        let (version, notes) = (Version::running(), ReleaseNotes::built_in());
        let section = notes.versions.get(&version);
        assert!(
            section.is_some_and(|s| s.quiet || !notes.of(version).is_empty()),
            "release-notes.toml says nothing about {version}: add its lines, or `quiet = true`"
        );
    }

    #[test]
    fn every_section_tells_something_or_is_quiet_never_both() {
        let notes = ReleaseNotes::built_in();
        for (version, section) in &notes.versions {
            assert_ne!(section.quiet, !notes.of(*version).is_empty(), "{version}");
        }
    }

    /// A name this program does not know is ignored when the file is read, so
    /// a typo would hide its lines.
    #[test]
    fn every_name_in_the_file_is_one_the_program_reads() {
        let file: toml::Table = BUILT_IN.parse().unwrap();
        for (version, section) in &file {
            for (key, value) in section.as_table().unwrap() {
                assert!(["improvement", "fix", "quiet"].contains(&key.as_str()), "{version}: {key}");
                for line in value.as_array().into_iter().flatten() {
                    let names: Vec<&str> = line.as_table().unwrap().keys().map(String::as_str).collect();
                    assert!(names.len() == 2, "{version}: a line is its two languages, not {names:?}");
                }
            }
        }
    }

    #[test]
    fn every_line_is_written_and_can_be_drawn_in_both_languages() {
        let notes = ReleaseNotes::built_in();
        for note in notes.all() {
            for n in Native::ALL {
                let text = note.text(n);
                assert!(!text.trim().is_empty() && text.trim() == text, "{} {n:?}: {text:?}", note.version);
                assert!(font::supports(text), "{} {n:?}: {text:?}", note.version);
            }
            assert_ne!(note.text(Native::PtBr), note.text(Native::En), "{}: not translated", note.version);
        }
    }
}
