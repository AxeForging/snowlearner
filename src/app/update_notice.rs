//! The notice of a newer version (#571): what it brings, how to get it, and
//! two buttons. Pure state + drawing, with the look of the card of what
//! changed (#570), and the days on which it stays away; the app owns the
//! window, the clipboard and the history. What it draws came from the network,
//! so it is only ever text, cut to size.

use super::flashcard::{BUTTON_H, DIM, INK, button_box, centered, cut, frame};
use super::release_notes::{Kind, Version};
use super::whats_new::{GAP, NOTE_W, Page, RELEASES, Row, TEXT_W, WIDTH};
use crate::control::update_check::{Route, Update};
use crate::lang::{Native, T};
use crate::render::canvas::{CLEAR, Canvas};
use crate::render::font;
use chrono::NaiveDate;

/// The history's `meta` keys: the last day the notice showed, and the day the
/// learner said "not now".
pub const NOTICED_KEY: &str = "update_noticed_day";
pub const DECLINED_KEY: &str = "update_declined_day";
/// Days a "not now" keeps the notice away, whatever comes out meanwhile.
pub const NOT_NOW_DAYS: i64 = 7;

/// The notice follows its text down to here, still shorter than the panel: two
/// of the longest notes fit with the longest instructions.
const MAX_HEIGHT: i32 = 220;
/// The first lines of the notes: this many of them, where they fit.
const NOTES: usize = 3;
/// Rows of one note, and how much of its text is read at all: more than they hold.
const NOTE_ROWS: usize = 3;
const NOTE_CHARS: usize = 200;

/// Buttons to a row, and the rows each one takes with the space under it.
const BUTTONS_A_ROW: usize = 2;
const BUTTON_ROW: i32 = BUTTON_H + 4;

/// What the learner did with earlier notices.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UpdateMarks {
    pub noticed: Option<NaiveDate>,
    pub declined: Option<NaiveDate>,
}

impl UpdateMarks {
    /// Whether a notice may show on `today`: one a day, none for
    /// [`NOT_NOW_DAYS`] after a "not now". With none to show, nothing is asked
    /// of the network either. A day still to come (the clock was wrong when it
    /// was kept) holds nothing back.
    pub fn due(&self, today: NaiveDate) -> bool {
        let declined = self.declined.is_some_and(|day| (0..NOT_NOW_DAYS).contains(&(today - day).num_days()));
        self.noticed != Some(today) && !declined
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Copy,
    /// Away for [`NOT_NOW_DAYS`].
    NotNow,
    /// Away for today: the learner already has the command.
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Copied {
    NotYet,
    Yes,
    Failed,
}

pub struct UpdateNotice {
    update: Update,
    running: Version,
    route: Route,
    copied: Copied,
    native: Native,
    page: Page,
}

impl UpdateNotice {
    pub fn new(update: Update, running: Version, route: Route) -> UpdateNotice {
        let (native, page) = (Native::default(), Page::default());
        UpdateNotice { update, running, route, copied: Copied::NotYet, native, page }
    }

    /// Lays the notice out in the learner's language, for a window about to open.
    pub fn open(&mut self, native: Native) {
        self.native = native;
        let pages = (0..=self.update.notes.len().min(NOTES)).rev().map(|shown| self.page_of(shown));
        let foot = self.foot();
        self.page = pages.into_iter().find(|p| p.bottom + foot <= MAX_HEIGHT).unwrap_or_default();
    }

    fn title(&self) -> String {
        T::UpdateOut.fill(self.native, &[&self.update.version])
    }

    /// The page with the first `shown` notes: how many there are of each kind,
    /// whether any of them fits, and what to do.
    fn page_of(&self, shown: usize) -> Page {
        let n = self.native;
        let mut page = Page::new();
        page.add(Row::Text(T::UpdateHave.fill(n, &[&self.running]), DIM), 0);
        for kind in Kind::ALL {
            let count = self.update.notes.iter().filter(|note| note.kind == kind).count();
            if count > 0 {
                page.add(Row::Heading(kind, format!("{}: {count}", kind.heading(n))), GAP);
            }
            for note in self.update.notes[..shown].iter().filter(|note| note.kind == kind) {
                page.add_note(kind, note_rows(note.text(n)));
            }
        }
        let how = match (self.copied, self.route) {
            (Copied::Failed, _) => T::UpdateNotCopied,
            (_, Route::PowerShell) => T::UpdatePowerShell,
            (_, Route::Terminal) => T::UpdateTerminal,
            (_, Route::ReleasePage) => T::UpdatePage,
        };
        for (i, row) in font::wrap(how.get(n), TEXT_W).into_iter().enumerate() {
            page.add(Row::Text(row, INK), if i == 0 { GAP } else { 0 });
        }
        if self.copied == Copied::Failed {
            page.add(Row::Text(RELEASES.into(), INK), 0);
        }
        page
    }

    /// From the last row to the bottom of the notice: the buttons.
    fn foot(&self) -> i32 {
        self.buttons().len().div_ceil(BUTTONS_A_ROW) as i32 * BUTTON_ROW + 8
    }

    /// The buttons, the main one first.
    fn buttons(&self) -> Vec<Button> {
        vec![Button::Copy, if self.copied == Copied::Yes { Button::Close } else { Button::NotNow }]
    }

    fn label(&self, button: Button) -> &'static str {
        let text = match (button, self.copied, self.route) {
            (Button::Copy, Copied::Yes, _) => T::UpdateCopied,
            (Button::Copy, _, Route::ReleasePage) => T::UpdateCopyAddress,
            (Button::Copy, ..) => T::UpdateCopy,
            (Button::NotNow, ..) => T::UpdateNotNow,
            (Button::Close, ..) => T::CardClose,
        };
        text.get(self.native)
    }

    /// The buttons with their places.
    fn placed(&self) -> impl Iterator<Item = (Button, Area)> {
        let buttons = self.buttons();
        let areas = button_areas(buttons.len(), self.size().1);
        buttons.into_iter().zip(areas)
    }

    /// What "copy" puts in the clipboard.
    pub fn clipboard(&self) -> &'static str {
        self.route.clipboard()
    }

    /// Tells whether the clipboard took it. A failure changes the text, so the
    /// notice has to be opened again.
    pub fn copied(&mut self, worked: bool) {
        self.copied = if worked { Copied::Yes } else { Copied::Failed };
    }

    /// Art pixels the open notice takes.
    pub fn size(&self) -> (i32, i32) {
        (WIDTH, self.page.bottom + self.foot())
    }

    /// The button at art coordinates.
    pub fn button_at(&self, (x, y): (i32, i32)) -> Option<Button> {
        let hit = |(bx, by, bw, bh): Area| (bx..bx + bw).contains(&x) && (by..by + bh).contains(&y);
        self.placed().find(|(_, area)| hit(*area)).map(|(button, _)| button)
    }

    /// The whole notice on a canvas of its [`size`](UpdateNotice::size), clear
    /// around it; `cursor` (art coordinates) lights the button under it.
    pub fn draw(&self, c: &mut Canvas, cursor: Option<(i32, i32)>) {
        c.clear(CLEAR);
        frame(c);
        centered(c, &self.title(), 8, INK);
        self.page.draw(c);
        let on = cursor.and_then(|at| self.button_at(at));
        for (button, area) in self.placed() {
            button_box(c, area, button == Button::Copy, on == Some(button));
            let label = self.label(button);
            font::draw(c, area.0 + (area.2 - font::text_width(label)) / 2, area.1, label, INK);
        }
    }
}

/// A button's x, y, width and height.
type Area = (i32, i32, i32, i32);

/// Where `n` buttons are on a notice `h` art pixels tall: in rows, filled from
/// the bottom, so that one left over is the main one, alone and wide on top.
fn button_areas(n: usize, h: i32) -> Vec<Area> {
    let mut areas = vec![(0, 0, 0, 0); n];
    for (up, row) in areas.rchunks_mut(BUTTONS_A_ROW).enumerate() {
        let count = row.len() as i32;
        let w = (TEXT_W - 4 * (count - 1)) / count;
        for (i, area) in (0..).zip(row) {
            *area = (8 + i * (w + 4), h - 2 - BUTTON_ROW * (up as i32 + 1), w, BUTTON_H);
        }
    }
    areas
}

/// A note as the notice shows it: a few rows of what the font can draw, with
/// "…" where there was more.
fn note_rows(text: &str) -> Vec<String> {
    let chars = text.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| draws(*c));
    let mut rows = font::wrap(&chars.take(NOTE_CHARS).collect::<String>(), NOTE_W);
    if rows.len() > NOTE_ROWS {
        rows.truncate(NOTE_ROWS);
        if let Some(last) = rows.last_mut() {
            last.push('…');
        }
    }
    rows.iter().map(|row| cut(row, NOTE_W)).collect()
}

fn draws(c: char) -> bool {
    font::supports(c.encode_utf8(&mut [0; 4]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::release_notes::ReleaseNotes;

    const ROUTES: [Route; 3] = [Route::PowerShell, Route::Terminal, Route::ReleasePage];

    fn v(s: &str) -> Version {
        s.parse().unwrap()
    }

    fn day(n: i64) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 14).unwrap() + chrono::Duration::days(n)
    }

    fn update(file: &str) -> Update {
        Update::since(v("0.2.0"), &ReleaseNotes::parse(file).unwrap()).unwrap()
    }

    /// `improvements` and `fixes` in one version, with `text` in every line.
    fn notes(improvements: usize, fixes: usize, text: &str) -> Update {
        let quoted = |text: String| serde_json::to_string(&text).unwrap();
        let lines = |kind: &str, n: usize| {
            let line = |i| {
                let en = format!("{kind}{i} {text}");
                format!("{{ pt-BR = {}, en = {} }}", quoted(format!("m{en}")), quoted(en))
            };
            (0..n).map(line).collect::<Vec<_>>().join(", ")
        };
        update(&format!("[\"0.2.1\"]\nimprovement = [{}]\nfix = [{}]", lines("i", improvements), lines("f", fixes)))
    }

    fn opened(update: Update, route: Route, native: Native) -> UpdateNotice {
        let mut notice = UpdateNotice::new(update, v("0.2.0"), route);
        notice.open(native);
        notice
    }

    fn texts(notice: &UpdateNotice) -> Vec<&str> {
        notice.page.texts()
    }

    fn drawn(notice: &UpdateNotice, cursor: Option<(i32, i32)>) -> Canvas {
        let (w, h) = notice.size();
        let mut c = Canvas::new(w, h);
        notice.draw(&mut c, cursor);
        c
    }

    /// Every button of the notice, with a point inside it.
    fn buttons(notice: &UpdateNotice) -> Vec<(Button, (i32, i32))> {
        let (w, h) = notice.size();
        let mut found: Vec<(Button, (i32, i32))> = Vec::new();
        for at in (0..h).flat_map(|y| (0..w).map(move |x| (x, y))) {
            if let Some(button) = notice.button_at(at)
                && !found.iter().any(|(b, _)| *b == button)
            {
                found.push((button, at));
            }
        }
        found
    }

    // ------------------------------------------------------------ when

    #[test]
    fn there_is_one_notice_a_day() {
        let marks = UpdateMarks { noticed: Some(day(0)), declined: None };
        assert!(!marks.due(day(0)));
        assert!(marks.due(day(1)));
        assert!(UpdateMarks::default().due(day(0)), "the first one ever");
    }

    #[test]
    fn not_now_keeps_the_notice_away_for_7_days() {
        let marks = UpdateMarks { noticed: Some(day(0)), declined: Some(day(0)) };
        for n in 0..7 {
            assert!(!marks.due(day(n)), "day {n}");
        }
        assert!(marks.due(day(7)));
    }

    #[test]
    fn a_day_still_to_come_does_not_silence_the_notice() {
        let marks = UpdateMarks { noticed: Some(day(400)), declined: Some(day(400)) };
        assert!(marks.due(day(0)), "kept while the clock was wrong");
    }

    // ------------------------------------------------------------ what it says

    #[test]
    fn it_has_the_version_the_counts_and_the_first_notes() {
        let pt = opened(notes(5, 1, "texto"), Route::Terminal, Native::PtBr);
        assert_eq!(pt.title(), "Saiu a versão 0.2.1");
        assert_eq!(
            texts(&pt)[..6],
            ["Você tem a 0.2.0.", "Melhorias: 5", "mi0 texto", "mi1 texto", "mi2 texto", "Correções: 1"],
            "a kind whose notes were left out is still counted"
        );
        let en = opened(notes(0, 2, "text"), Route::Terminal, Native::En);
        assert_eq!(en.title(), "Version 0.2.1 is out");
        assert_eq!(texts(&en)[..4], ["You have 0.2.0.", "Fixes: 2", "f0 text", "f1 text"]);
    }

    #[test]
    fn the_notes_of_skipped_versions_count_and_the_newest_come_first() {
        let line = |v: &str, kind: &str| format!("[\"{v}\"]\n{kind} = [{{ pt-BR = \"p{v}\", en = \"e{v}\" }}]\n");
        let file = [
            line("0.2.0", "fix"),
            line("0.2.1", "improvement"),
            line("0.2.2", "fix"),
            line("0.2.3", "fix"),
            line("0.2.4", "improvement"),
        ];
        let notice = opened(update(&file.concat()), Route::Terminal, Native::En);
        assert_eq!(texts(&notice)[1..6], ["Improvements: 2", "e0.2.4", "Fixes: 2", "e0.2.3", "e0.2.2"]);
    }

    #[test]
    fn each_system_is_told_where_to_paste_it_and_to_open_the_app_again() {
        let says = |route, native| texts(&opened(notes(1, 0, "x"), route, native)).join(" ");
        let windows = says(Route::PowerShell, Native::En);
        assert!(windows.contains("open PowerShell") && windows.contains("open Snowlearner again"), "{windows}");
        let windows = says(Route::PowerShell, Native::PtBr);
        assert!(windows.contains("abra o PowerShell") && windows.contains("abra o Snowlearner de novo"), "{windows}");
        let unix = says(Route::Terminal, Native::En);
        assert!(unix.contains("a terminal") && unix.contains("close this Snowlearner and open it again"), "{unix}");
        let unix = says(Route::Terminal, Native::PtBr);
        assert!(unix.contains("um terminal") && unix.contains("feche este Snowlearner e abra de novo"), "{unix}");
        let built = says(Route::ReleasePage, Native::En);
        assert!(built.contains("in the browser") && !built.contains("command"), "{built}");
    }

    #[test]
    fn text_that_would_not_fit_or_draw_is_cut_not_shown_as_it_came() {
        let hostile = [
            "李 a\u{1b}[31m\tb\u{202e} 🎉 c".to_string(),
            "palavra ".repeat(2000),
            "x".repeat(200_000),
            "李李李".to_string(),
            String::new(),
        ];
        for text in &hostile {
            for native in Native::ALL {
                let notice = opened(notes(40, 40, text), Route::PowerShell, native);
                assert!(notice.size().1 <= MAX_HEIGHT, "{:?}", notice.size());
                let mut rows_of_note = 0;
                for (_, row) in &notice.page.rows {
                    if let Row::Note { text, first, .. } = row {
                        rows_of_note = if *first { 1 } else { rows_of_note + 1 };
                        assert!(rows_of_note <= NOTE_ROWS);
                        assert!(font::supports(text) && font::text_width(text) <= NOTE_W, "{text:?}");
                    }
                }
                drawn(&notice, None);
            }
        }
        let control = opened(notes(1, 0, &hostile[0]), Route::Terminal, Native::En);
        assert_eq!(texts(&control)[2], "i0 a[31m b c");
        let long = opened(notes(1, 0, &hostile[1]), Route::Terminal, Native::En);
        assert!(texts(&long)[4].ends_with('…'), "it says there was more: {:?}", texts(&long));
    }

    // ------------------------------------------------------------ the buttons

    #[test]
    fn it_offers_the_copy_and_not_now() {
        let mut notice = opened(notes(2, 2, "x"), Route::Terminal, Native::PtBr);
        let found: Vec<Button> = buttons(&notice).into_iter().map(|(b, _)| b).collect();
        assert_eq!(found, [Button::Copy, Button::NotNow]);
        let labels = |n: &UpdateNotice| n.placed().map(|(b, _)| n.label(b)).collect::<Vec<_>>();
        assert_eq!(labels(&notice), ["Copiar o comando", "Agora não"]);
        notice.copied(true);
        let found: Vec<Button> = buttons(&notice).into_iter().map(|(b, _)| b).collect();
        assert_eq!(found, [Button::Copy, Button::Close], "copied: closing it is not a \"not now\"");
        assert_eq!(labels(&notice), ["Copiado!", "Fechar"]);
        let page = opened(notes(1, 0, "x"), Route::ReleasePage, Native::PtBr);
        assert_eq!(labels(&page)[0], "Copiar endereço");
        assert!(page.clipboard().starts_with("https://"));
    }

    #[test]
    fn a_copy_that_failed_says_where_the_command_is() {
        for native in Native::ALL {
            let mut notice = opened(notes(3, 3, "x"), Route::PowerShell, native);
            notice.copied(false);
            notice.open(native);
            let said = texts(&notice).join(" ");
            assert!(said.ends_with(&format!("{} {RELEASES}", T::UpdateNotCopied.get(native))), "{said}");
            assert_eq!(notice.buttons(), [Button::Copy, Button::NotNow], "nothing was copied: both are still there");
        }
    }

    #[test]
    fn the_mouse_lights_the_button_under_it_and_no_other_place_is_one() {
        let notice = opened(notes(2, 1, "x"), Route::Terminal, Native::PtBr);
        let dark = drawn(&notice, None);
        assert_eq!(buttons(&notice).len(), 2);
        for (button, at) in buttons(&notice) {
            assert!(drawn(&notice, Some(at)).bytes() != dark.bytes(), "{button:?}");
        }
        let (w, h) = notice.size();
        for stray in [(w / 2, 40), (1, h - 12), (w / 2, h - 12), (-1, -1), (w, h)] {
            assert_eq!(notice.button_at(stray), None, "{stray:?}");
            assert_eq!(drawn(&notice, Some(stray)).bytes(), dark.bytes());
        }
    }

    /// #576 adds one: the two of now keep their row, and it gets its own.
    #[test]
    fn one_more_button_has_room() {
        let two = button_areas(2, 100 + BUTTON_ROW);
        let three = button_areas(3, 100 + BUTTON_ROW);
        assert!(three[0].1 < three[1].1 && three[1].1 == three[2].1, "{three:?}");
        assert_eq!(two, three[1..], "where they were");
        assert!(three[0].2 > two[0].2);
    }

    #[test]
    fn every_text_stays_inside_the_notice_in_both_languages() {
        let line = "Uma frase comum de novidade que ocupa mais de uma linha do cartão.";
        for native in Native::ALL {
            for route in ROUTES {
                for copied in [None, Some(true), Some(false)] {
                    let mut notice = opened(notes(120, 120, line), route, native);
                    if let Some(worked) = copied {
                        notice.copied(worked);
                        notice.open(native);
                    }
                    assert!(font::text_width(&notice.title()) <= TEXT_W);
                    assert!(notice.size().1 <= MAX_HEIGHT);
                    let first = button_areas(2, notice.size().1);
                    for (button, (_, _, w, _)) in notice.buttons().into_iter().zip(&first) {
                        assert!(font::text_width(notice.label(button)) <= w - 8, "{:?}", notice.label(button));
                    }
                    for ((y, row), text) in notice.page.rows.iter().zip(texts(&notice)) {
                        let max = if matches!(row, Row::Note { .. }) { NOTE_W } else { TEXT_W };
                        assert!(font::text_width(text) <= max, "{text:?}");
                        assert!(y + font::LINE_H <= first[0].1 + 1, "{text:?} over the buttons");
                    }
                    let shown = notice.page.rows.iter().filter(|(_, r)| matches!(r, Row::Note { first: true, .. }));
                    assert!(shown.count() >= 2, "{route:?} {native:?}: {:?}", texts(&notice));
                }
            }
        }
    }
}
