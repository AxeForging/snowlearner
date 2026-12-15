//! The card of what changed (#570): the notes due on the first run of a
//! version, improvements apart from fixes, closed with one click. Pure state +
//! drawing, like the word card whose look it shares; the app owns the window
//! and records the version seen.

use super::flashcard::{ACCENT, BUTTON_H, DIM, GOLD, INK, button_box, centered, frame};
use super::release_notes::{Kind, Note, Version};
use crate::lang::{Native, T};
use crate::render::canvas::{CLEAR, Canvas, Rgba};
use crate::render::font;

pub const WIDTH: i32 = 232;
/// The card follows its text down to here; what does not fit is counted.
pub const MAX_HEIGHT: i32 = 190;
pub(super) const TEXT_W: i32 = WIDTH - 16;
/// Where a note's text starts, after its mark.
const INDENT: i32 = 8;
/// Room for a note's text.
pub(super) const NOTE_W: i32 = TEXT_W - INDENT;
pub(super) const TOP: i32 = 25;
pub(super) const ROW_H: i32 = font::LINE_H - 1;
/// Space over the second heading and over the line of what was left out.
pub(super) const GAP: i32 = 4;
/// From the last row to the bottom of the card: the button and its margins.
const FOOT: i32 = BUTTON_H + 12;
const BUTTON_W: i32 = 84;
/// Where every version's notes are: the project's page, which fits on a row
/// and has the releases on it.
pub(super) const RELEASES: &str = "github.com/AxeForging/snowlearner";

pub struct WhatsNew {
    notes: Vec<Note>,
    running: Version,
    /// The version the learner had, when it is known.
    since: Option<Version>,
    native: Native,
    page: Page,
}

/// A row under the title of a card about versions, this one or the notice of
/// a newer one (#571).
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Row {
    Heading(Kind, String),
    /// A row of a note; the first one has the mark.
    Note {
        kind: Kind,
        text: String,
        first: bool,
    },
    Text(String, Rgba),
}

/// The rows with their `y`, and where the last one ends.
#[derive(Default)]
pub(super) struct Page {
    pub rows: Vec<(i32, Row)>,
    pub bottom: i32,
}

impl Page {
    pub fn new() -> Page {
        Page { rows: Vec::new(), bottom: TOP }
    }

    /// Adds `row`, with `gap` over it unless it is the first one.
    pub fn add(&mut self, row: Row, gap: i32) {
        let y = self.bottom + if self.rows.is_empty() { 0 } else { gap };
        self.rows.push((y, row));
        self.bottom = y + ROW_H;
    }

    /// Adds a note already cut in rows.
    pub fn add_note(&mut self, kind: Kind, rows: Vec<String>) {
        for (i, text) in rows.into_iter().enumerate() {
            self.add(Row::Note { kind, text, first: i == 0 }, 0);
        }
    }

    #[cfg(test)]
    pub fn texts(&self) -> Vec<&str> {
        fn text((_, row): &(i32, Row)) -> &str {
            match row {
                Row::Heading(_, text) | Row::Note { text, .. } | Row::Text(text, _) => text,
            }
        }
        self.rows.iter().map(text).collect()
    }

    pub fn draw(&self, c: &mut Canvas) {
        for &(y, ref row) in &self.rows {
            match row {
                Row::Heading(kind, text) => _ = font::draw(c, 8, y, text, color(*kind)),
                Row::Note { kind, text, first } => {
                    if *first {
                        c.rect(9, y + font::ASCENT + 3, 3, 3, color(*kind));
                    }
                    font::draw(c, 8 + INDENT, y, text, INK);
                }
                Row::Text(text, ink) => _ = font::draw(c, 8, y, text, *ink),
            }
        }
    }
}

impl WhatsNew {
    /// `notes` as [`due`](super::release_notes::due) gives them: newest first.
    pub fn new(notes: Vec<Note>, since: Option<Version>, running: Version) -> WhatsNew {
        WhatsNew { notes, running, since, native: Native::default(), page: Page::default() }
    }

    /// Lays the card out in the learner's language, for a window about to open.
    pub fn open(&mut self, native: Native) {
        self.native = native;
        // A note takes a row at least: more of them than rows never fit.
        let most = self.notes.len().min(((MAX_HEIGHT - FOOT - TOP) / ROW_H) as usize);
        let pages = (0..=most).rev().map(|shown| self.page_of(shown));
        self.page = pages.into_iter().find(|p| p.bottom + FOOT <= MAX_HEIGHT).unwrap_or_default();
    }

    pub fn running(&self) -> Version {
        self.running
    }

    /// Art pixels the open card takes.
    pub fn size(&self) -> (i32, i32) {
        (WIDTH, self.page.bottom + FOOT)
    }

    fn title(&self) -> String {
        match self.since {
            Some(since) if self.notes.iter().any(|n| n.version != self.running) => {
                T::NewsSince.fill(self.native, &[&since])
            }
            _ => T::NewsIn.fill(self.native, &[&self.running]),
        }
    }

    /// The page with the first `shown` notes: the newest ones whatever their
    /// kind, so a long list of improvements never hides every fix.
    fn page_of(&self, shown: usize) -> Page {
        let native = self.native;
        let mut page = Page::new();
        for kind in Kind::ALL {
            let mut notes = self.notes[..shown].iter().filter(|n| n.kind == kind).peekable();
            if notes.peek().is_some() {
                page.add(Row::Heading(kind, kind.heading(native).into()), GAP);
            }
            for note in notes {
                page.add_note(kind, font::wrap(note.text(native), NOTE_W));
            }
        }
        let left_out = self.notes.len() - shown;
        if left_out > 0 {
            page.add(Row::Text(T::NewsMore.fill(native, &[&left_out]), DIM), GAP);
            page.add(Row::Text(RELEASES.into(), DIM), 0);
        }
        page
    }

    /// Whether a click at art coordinates closes the card.
    pub fn closes_at(&self, (x, y): (i32, i32)) -> bool {
        let (bx, by, bw, bh) = button(self.size().1);
        (bx..bx + bw).contains(&x) && (by..by + bh).contains(&y)
    }

    /// The whole card on a canvas of its [`size`](WhatsNew::size), clear around
    /// it; `cursor` (art coordinates) lights the button under it.
    pub fn draw(&self, c: &mut Canvas, cursor: Option<(i32, i32)>) {
        c.clear(CLEAR);
        frame(c);
        centered(c, &self.title(), 8, INK);
        self.page.draw(c);
        let at = button(c.h);
        button_box(c, at, true, cursor.is_some_and(|p| self.closes_at(p)));
        centered(c, T::CardClose.get(self.native), at.1, INK);
    }
}

/// Where the button is on a card `h` art pixels tall.
fn button(h: i32) -> (i32, i32, i32, i32) {
    ((WIDTH - BUTTON_W) / 2, h - BUTTON_H - 6, BUTTON_W, BUTTON_H)
}

fn color(kind: Kind) -> Rgba {
    match kind {
        Kind::Improvement => ACCENT,
        Kind::Fix => GOLD,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::release_notes::ReleaseNotes;

    fn v(s: &str) -> Version {
        s.parse().unwrap()
    }

    /// The card of `versions` versions, each with `each` improvements and as many fixes.
    fn many(versions: u32, each: usize, native: Native) -> WhatsNew {
        let line = |kind: &str, i: u32, k: usize| {
            format!("{{ pt-BR = \"{kind} {i}.{k} contado em português\", en = \"{kind} {i}.{k} told in English\" }}")
        };
        let lines = |kind: &str, i| (0..each).map(|k| line(kind, i, k)).collect::<Vec<_>>().join(", ");
        let file: String = (1..=versions)
            .map(|i| format!("[\"0.2.{i}\"]\nimprovement = [{}]\nfix = [{}]\n", lines("better", i), lines("fixed", i)))
            .collect();
        let (since, running) = (v("0.2.0"), v(&format!("0.2.{versions}")));
        let notes = ReleaseNotes::parse(&file).unwrap().between(since, running);
        opened(WhatsNew::new(notes, Some(since), running), native)
    }

    fn opened(mut card: WhatsNew, native: Native) -> WhatsNew {
        card.open(native);
        card
    }

    fn texts(card: &WhatsNew) -> Vec<&str> {
        card.page.texts()
    }

    fn drawn(card: &WhatsNew, cursor: Option<(i32, i32)>) -> Canvas {
        let (w, h) = card.size();
        let mut c = Canvas::new(w, h);
        card.draw(&mut c, cursor);
        c
    }

    #[test]
    fn improvements_come_apart_from_fixes_and_the_newest_version_first() {
        assert_eq!(
            texts(&many(2, 1, Native::En)),
            [
                "Improvements",
                "better 2.0 told in English",
                "better 1.0 told in English",
                "Fixes",
                "fixed 2.0 told in English",
                "fixed 1.0 told in English",
            ]
        );
        assert_eq!(texts(&many(1, 1, Native::PtBr))[..2], ["Melhorias", "better 1.0 contado em português"]);
    }

    #[test]
    fn a_kind_with_no_notes_has_no_heading() {
        let notes = ReleaseNotes::parse("[\"0.2.1\"]\nfix = [{ pt-BR = \"c\", en = \"f\" }]").unwrap();
        let card = opened(WhatsNew::new(notes.of(v("0.2.1")), None, v("0.2.1")), Native::En);
        assert_eq!(texts(&card), ["Fixes", "f"]);
    }

    #[test]
    fn what_does_not_fit_is_counted_and_the_card_says_where_to_read_it() {
        for native in Native::ALL {
            let card = many(30, 2, native);
            let shown = card.page.rows.iter().filter(|(_, r)| matches!(r, Row::Note { first: true, .. })).count();
            assert!(shown >= 4, "{shown}");
            let [.., count, place] = texts(&card)[..] else { panic!("{:?}", card.page.rows) };
            assert!(count.contains(&(120 - shown).to_string()) && count.contains("Releases"), "{count}");
            assert_eq!(place, "github.com/AxeForging/snowlearner");
            let text = texts(&card).join("|");
            assert!(text.contains("better 30.0") && text.contains("fixed 30.0"), "both kinds of the newest: {text}");
            assert!(!text.contains(" 1.0"), "the oldest are the ones left out: {text}");
            assert!(card.size().1 <= MAX_HEIGHT);
        }
        assert!(!many(1, 1, Native::En).page.rows.iter().any(|(_, r)| matches!(r, Row::Text(..))), "everything fits");
    }

    #[test]
    fn notes_that_fill_the_card_exactly_need_no_count_of_what_was_left_out() {
        let fits = |c: &WhatsNew| !texts(c).join("|").contains("GitHub");
        let full = (1..40).map(|n| many(1, n, Native::PtBr)).take_while(fits).last();
        let full = full.unwrap();
        assert!(full.size().1 + 2 * ROW_H > MAX_HEIGHT, "{:?}: room left for another of each", full.size());
        assert_eq!(full.page.rows.iter().filter(|(_, r)| matches!(r, Row::Note { .. })).count(), full.notes.len());
    }

    #[test]
    fn a_short_list_makes_a_small_card() {
        let (one, full) = (many(1, 1, Native::PtBr).size(), many(30, 2, Native::PtBr).size());
        assert!(one.1 < full.1 * 2 / 3, "{one:?} {full:?}");
    }

    #[test]
    fn the_title_names_the_version_or_how_far_back_it_goes() {
        let one = opened(WhatsNew::new(many(1, 1, Native::PtBr).notes, None, v("0.2.1")), Native::PtBr);
        assert_eq!(one.title(), "Novidades da versão 0.2.1");
        assert_eq!(many(1, 1, Native::En).title(), "What's new in 0.2.1", "only one version in it");
        assert_eq!(many(3, 1, Native::PtBr).title(), "Novidades desde a versão 0.2.0");
        assert_eq!(many(3, 1, Native::En).title(), "What's new since 0.2.0");
    }

    #[test]
    fn only_the_button_closes_the_card_and_the_mouse_lights_it() {
        let card = many(2, 1, Native::PtBr);
        let (w, h) = card.size();
        let button = (w / 2, h - 12);
        assert!(card.closes_at(button));
        for stray in [(w / 2, 40), (4, h - 12), (w / 2, h + 5), (-1, -1)] {
            assert!(!card.closes_at(stray), "{stray:?}");
        }
        let (dark, lit) = (drawn(&card, None), drawn(&card, Some(button)));
        assert!(dark.bytes() != lit.bytes());
        assert_eq!(drawn(&card, Some((w / 2, 40))).bytes(), dark.bytes());
    }

    #[test]
    fn every_text_stays_inside_the_card_in_both_languages() {
        for (versions, each) in [(30, 2), (1, 1), (999, 1)] {
            for card in Native::ALL.map(|n| many(versions, each, n)) {
                assert!(font::text_width(&card.title()) <= TEXT_W, "{}", card.title());
                assert!(font::text_width(T::CardClose.get(card.native)) <= BUTTON_W - 8);
                for ((y, row), text) in card.page.rows.iter().zip(texts(&card)) {
                    let max = if matches!(row, Row::Note { .. }) { NOTE_W } else { TEXT_W };
                    assert!(font::text_width(text) <= max, "{text:?}");
                    assert!(*y >= TOP && y + ROW_H <= card.size().1 - FOOT, "{text:?} at {y}");
                }
            }
        }
    }

    /// A line is one change in a few words: longer ones push the others out.
    #[test]
    fn every_line_of_the_notes_file_is_short() {
        for note in ReleaseNotes::built_in().all() {
            for native in Native::ALL {
                let rows = font::wrap(note.text(native), NOTE_W);
                assert!(rows.len() <= 3, "{} takes {} rows: {rows:?}", note.version, rows.len());
                assert!(rows.iter().all(|r| font::text_width(r) <= NOTE_W), "a word too long: {rows:?}");
            }
        }
    }
}
