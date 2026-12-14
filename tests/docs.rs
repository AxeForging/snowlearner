//! The README stays a short front door, and the docs it points to stay whole (#442).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// The README's size limits: past these it is a manual again.
const MAX_LINES: usize = 150;
const MAX_WORDS: usize = 1200;
/// What a visitor sees before scrolling.
const FIRST_SCREEN: usize = 30;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(rel: &str) -> String {
    fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// The user docs: the README and the pages next to the specs, not the specs.
fn docs() -> Vec<String> {
    let mut pages = vec!["README.md".to_string()];
    let mut more: Vec<String> = fs::read_dir(root().join("docs"))
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".md"))
        .map(|n| format!("docs/{n}"))
        .collect();
    more.sort();
    pages.extend(more);
    pages
}

/// Every `](target)` of a markdown page, code blocks left out.
fn links(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut fenced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let mut rest = line;
        while let Some(at) = rest.find("](") {
            let tail = &rest[at + 2..];
            let Some(end) = tail.find(')') else { break };
            out.push(tail[..end].to_string());
            rest = &tail[end..];
        }
    }
    out
}

/// GitHub's anchor for a heading: lower case, punctuation dropped, spaces to dashes.
fn anchor(heading: &str) -> String {
    heading
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-' || *c == '_')
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

fn anchors(text: &str) -> HashSet<String> {
    let mut fenced = false;
    let mut out = HashSet::new();
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        } else if !fenced && line.starts_with('#') {
            out.insert(anchor(line.trim_start_matches('#')));
        }
    }
    out
}

#[test]
fn the_readme_stays_short() {
    let readme = read("README.md");
    let (lines, words) = (readme.lines().count(), readme.split_whitespace().count());
    assert!(lines <= MAX_LINES, "README has {lines} lines (max {MAX_LINES}): move the detail to docs/");
    assert!(words <= MAX_WORDS, "README has {words} words (max {MAX_WORDS}): move the detail to docs/");
}

#[test]
fn the_readme_opens_with_what_it_is_how_it_looks_and_how_to_install() {
    let readme = read("README.md");
    let tagline = readme.lines().nth(2).unwrap_or_default();
    assert!(tagline.chars().count() < 120, "a short description under 120 characters: {tagline:?}");
    assert!(tagline.contains("English"), "the tagline says what it is for: {tagline:?}");
    let head: String = readme.lines().take(FIRST_SCREEN).collect::<Vec<_>>().join("\n");
    for must in ["docs/img/overlay.webp", "install.sh", "install.ps1", "docs/features.md", "docs/configuration.md"] {
        assert!(head.contains(must), "the first {FIRST_SCREEN} lines show {must}");
    }
}

#[test]
fn every_clip_is_shown_in_the_readme_or_the_features_page() {
    let shown = read("README.md") + &read("docs/features.md");
    let missing: Vec<String> = fs::read_dir(root().join("docs/img"))
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !shown.contains(&format!("img/{n}")))
        .collect();
    assert!(missing.is_empty(), "clips nobody shows: {missing:?}");
}

#[test]
fn every_relative_link_in_the_docs_resolves() {
    let mut broken = Vec::new();
    for page in docs() {
        let text = read(&page);
        let dir = Path::new(&page).parent().unwrap_or(Path::new(""));
        for link in links(&text) {
            if link.contains("://") || link.starts_with("mailto:") {
                continue;
            }
            let (file, frag) = link.split_once('#').unwrap_or((&link, ""));
            let target = if file.is_empty() { PathBuf::from(&page) } else { dir.join(file) };
            let path = root().join(&target);
            if !path.exists() {
                broken.push(format!("{page}: {link} (no {})", target.display()));
                continue;
            }
            if !frag.is_empty() && path.is_file() && !anchors(&fs::read_to_string(&path).unwrap()).contains(frag) {
                broken.push(format!("{page}: {link} (no heading #{frag})"));
            }
        }
    }
    assert!(broken.is_empty(), "broken links: {broken:#?}");
}

#[test]
fn anchors_follow_github() {
    assert_eq!(anchor(" Audio & voices"), "audio--voices");
    assert_eq!(anchor(" Questions (`exercise = \"questions\"`)"), "questions-exercise--questions");
    assert_eq!(anchor(" Use"), "use");
}
