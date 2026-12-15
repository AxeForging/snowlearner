//! The notice of a newer version (#571): what it brings, how to get it, and
//! its buttons: "Update" where the app can update itself (#576), the command
//! to copy and "not now". Pure state + drawing, with the look of the card of what
//! changed (#570), and the days on which it stays away; the app owns the
//! window, the clipboard and the history. What it draws came from the network,
//! so it is only ever text, cut to size.

use super::flashcard::{BUTTON_H, DIM, INK, button_box, centered, cut, frame};
use super::release_notes::{Kind, Version};
use super::whats_new::{GAP, NOTE_W, Page, RELEASES, Row, TEXT_W, WIDTH};
use crate::control::self_update::Failure;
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
/// of the longest notes fit with the longest instructions, and with the row
/// "Update" takes (#576).
const MAX_HEIGHT: i32 = 240;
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
    /// Downloads, checks and opens the new version (#576).
    Update,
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

/// Where the update of #576 is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// This copy cannot update itself: only the command.
    Off,
    Offered,
    /// Downloading: how much of it, when the size is known.
    Downloading(Option<u8>),
    /// The new version waits beside this one for no lesson to be running.
    Ready,
    Failed(Failure),
}

pub struct UpdateNotice {
    update: Update,
    running: Version,
    route: Route,
    stage: Stage,
    copied: Copied,
    native: Native,
    page: Page,
}

impl UpdateNotice {
    /// `offered`: this copy can update itself ([`self_update::offered`](crate::control::self_update::offered)).
    pub fn new(update: Update, running: Version, route: Route, offered: bool) -> UpdateNotice {
        let (native, page) = (Native::default(), Page::default());
        let stage = if offered { Stage::Offered } else { Stage::Off };
        UpdateNotice { update, running, route, stage, copied: Copied::NotYet, native, page }
    }

    /// The learner pressed "Update": true when that starts it, false when it
    /// is not offered, already under way, or failed.
    pub fn start(&mut self) -> bool {
        let starts = self.stage == Stage::Offered;
        if starts {
            self.stage = Stage::Downloading(None);
        }
        starts
    }

    /// Bytes downloaded so far, out of `total` when known.
    pub fn downloaded(&mut self, done: u64, total: Option<u64>) {
        if let Stage::Downloading(_) = self.stage {
            let percent = total.filter(|t| *t > 0).map(|t| (done.saturating_mul(100) / t).min(100) as u8);
            self.stage = Stage::Downloading(percent);
        }
    }

    /// The new version is ready beside this one.
    pub fn staged(&mut self) {
        self.stage = Stage::Ready;
    }

    /// The update stopped. Its text changes, so the notice has to be opened again.
    pub fn failed(&mut self, failure: Failure) {
        if failure != Failure::Cancelled {
            self.stage = Stage::Failed(failure);
        }
    }

    /// Whether an update is under way.
    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Downloading(_) | Stage::Ready)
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
        let failure = match self.stage {
            Stage::Failed(Failure::Download) => Some(T::UpdateFailedDownload),
            Stage::Failed(Failure::Damaged) => Some(T::UpdateFailedDamaged),
            Stage::Failed(Failure::Disk) => Some(T::UpdateFailedDisk),
            Stage::Failed(Failure::Start) => Some(T::UpdateFailedStart),
            _ => None,
        };
        let how = match (self.copied, self.stage, self.route) {
            (Copied::Failed, ..) => T::UpdateNotCopied,
            (_, Stage::Downloading(_) | Stage::Ready, _) => T::UpdateWorking,
            (Copied::NotYet, Stage::Offered, _) => T::UpdateOneClick,
            (_, _, Route::PowerShell) => T::UpdatePowerShell,
            (_, _, Route::Terminal) => T::UpdateTerminal,
            (_, _, Route::ReleasePage) => T::UpdatePage,
        };
        for text in failure.into_iter().chain([how]) {
            for (i, row) in font::wrap(text.get(n), TEXT_W).into_iter().enumerate() {
                page.add(Row::Text(row, INK), if i == 0 { GAP } else { 0 });
            }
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

    /// The buttons, the main one first. While it updates, only its progress.
    fn buttons(&self) -> Vec<Button> {
        let away = if self.copied == Copied::Yes { Button::Close } else { Button::NotNow };
        match self.stage {
            Stage::Offered => vec![Button::Update, Button::Copy, away],
            Stage::Downloading(_) | Stage::Ready => vec![Button::Update],
            Stage::Off | Stage::Failed(_) => vec![Button::Copy, away],
        }
    }

    fn label(&self, button: Button) -> String {
        let n = self.native;
        let text = match (button, self.copied, self.route) {
            (Button::Update, ..) => match self.stage {
                Stage::Downloading(Some(percent)) => return T::UpdateDownloading.fill(n, &[&percent]),
                Stage::Downloading(None) => T::UpdateStarting,
                Stage::Ready => T::UpdateRestarting,
                _ => T::UpdateNow,
            },
            (Button::Copy, Copied::Yes, _) => T::UpdateCopied,
            (Button::Copy, _, Route::ReleasePage) => T::UpdateCopyAddress,
            (Button::Copy, ..) => T::UpdateCopy,
            (Button::NotNow, ..) => T::UpdateNotNow,
            (Button::Close, ..) => T::CardClose,
        };
        text.get(n).to_string()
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
        // A button that does nothing while it updates does not light up.
        let on = cursor.and_then(|at| self.button_at(at)).filter(|_| !self.busy());
        for (i, (button, area)) in self.placed().enumerate() {
            button_box(c, area, i == 0, on == Some(button));
            let label = self.label(button);
            font::draw(c, area.0 + (area.2 - font::text_width(&label)) / 2, area.1, &label, INK);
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
    use crate::control::self_update::Failure;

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

    /// The notice of #571: no "Update".
    fn opened(update: Update, route: Route, native: Native) -> UpdateNotice {
        let mut notice = UpdateNotice::new(update, v("0.2.0"), route, false);
        notice.open(native);
        notice
    }

    /// The notice of the copy the installer put in place (#576).
    fn offering(update: Update, route: Route, native: Native) -> UpdateNotice {
        let mut notice = UpdateNotice::new(update, v("0.2.0"), route, true);
        notice.open(native);
        notice
    }

    fn labels(notice: &UpdateNotice) -> Vec<String> {
        notice.placed().map(|(b, _)| notice.label(b)).collect()
    }

    /// Every state the notice of an installed copy goes through.
    fn states(route: Route, native: Native) -> Vec<UpdateNotice> {
        let update = || notes(120, 120, "Uma frase comum de novidade que ocupa mais de uma linha do cartão.");
        let mut all = vec![offering(update(), route, native)];
        let mut copied = offering(update(), route, native);
        copied.copied(true);
        all.push(copied);
        let mut busy = offering(update(), route, native);
        busy.start();
        busy.downloaded(100, Some(100));
        all.push(busy);
        let mut ready = offering(update(), route, native);
        ready.start();
        ready.staged();
        all.push(ready);
        for failure in [Failure::Download, Failure::Damaged, Failure::Disk, Failure::Start] {
            let mut failed = offering(update(), route, native);
            failed.start();
            failed.failed(failure);
            all.push(failed);
        }
        for notice in &mut all {
            notice.open(native);
        }
        all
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
    fn update_is_the_main_button_and_the_command_is_still_offered() {
        let notice = offering(notes(2, 2, "x"), Route::Terminal, Native::En);
        let found: Vec<Button> = buttons(&notice).into_iter().map(|(b, _)| b).collect();
        assert_eq!(found, [Button::Update, Button::Copy, Button::NotNow]);
        assert_eq!(labels(&notice), ["Update", "Copy the command", "Not now"]);
        let says = texts(&notice).join(" ");
        assert!(says.contains("\"Update\" downloads the new version"), "{says}");
        let pt = offering(notes(2, 2, "x"), Route::PowerShell, Native::PtBr);
        assert_eq!(labels(&pt), ["Atualizar", "Copiar o comando", "Agora não"]);
        let mut copied = offering(notes(2, 2, "x"), Route::Terminal, Native::En);
        copied.copied(true);
        copied.open(Native::En);
        assert_eq!(labels(&copied), ["Update", "Copied!", "Close"]);
        assert!(texts(&copied).join(" ").contains("paste it in a terminal"), "copied: where to paste it");
    }

    #[test]
    fn a_second_click_does_not_start_a_second_update() {
        let mut notice = offering(notes(2, 2, "x"), Route::Terminal, Native::En);
        assert!(notice.start());
        assert!(!notice.start());
        assert_eq!(notice.buttons(), [Button::Update], "nothing else while it runs");
        assert_eq!(labels(&notice), ["Downloading…"]);
        notice.downloaded(50, Some(200));
        assert_eq!(labels(&notice), ["Downloading 25%"]);
        notice.downloaded(300, Some(200));
        assert_eq!(labels(&notice), ["Downloading 100%"], "never past the whole");
        notice.downloaded(5, None);
        assert_eq!(labels(&notice), ["Downloading…"]);
        notice.staged();
        assert!(!notice.start());
        assert_eq!(labels(&notice), ["Opening again…"]);
        assert!(notice.busy());
        notice.open(Native::En);
        assert!(texts(&notice).join(" ").contains("without cutting a lesson"));
    }

    #[test]
    fn a_failed_update_says_it_did_not_happen_and_offers_the_command() {
        for native in Native::ALL {
            for (failure, text) in [
                (Failure::Download, T::UpdateFailedDownload),
                (Failure::Damaged, T::UpdateFailedDamaged),
                (Failure::Disk, T::UpdateFailedDisk),
                (Failure::Start, T::UpdateFailedStart),
            ] {
                let mut notice = offering(notes(3, 3, "x"), Route::PowerShell, native);
                notice.start();
                notice.failed(failure);
                notice.open(native);
                assert!(!notice.busy());
                assert_eq!(notice.buttons(), [Button::Copy, Button::NotNow], "{failure:?}");
                let said = texts(&notice).join(" ");
                assert!(said.contains(T::UpdatePowerShell.get(native)), "{said}");
                assert!(
                    text.get(native).contains(["did not happen", "não aconteceu"][(native == Native::PtBr) as usize])
                );
                assert!(said.contains(text.get(native)), "{said}");
                assert!(!notice.start(), "no second try from a failed notice");
            }
        }
        let mut cancelled = offering(notes(1, 1, "x"), Route::Terminal, Native::En);
        cancelled.start();
        cancelled.failed(Failure::Cancelled);
        assert!(cancelled.busy(), "closing it says nothing");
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
            let mut all = Vec::new();
            for route in ROUTES {
                for copied in [None, Some(true), Some(false)] {
                    let mut notice = opened(notes(120, 120, line), route, native);
                    if let Some(worked) = copied {
                        notice.copied(worked);
                        notice.open(native);
                    }
                    all.push((route, notice));
                }
            }
            for route in [Route::PowerShell, Route::Terminal] {
                all.extend(states(route, native).into_iter().map(|notice| (route, notice)));
            }
            for (route, notice) in all {
                assert!(font::text_width(&notice.title()) <= TEXT_W);
                assert!(notice.size().1 <= MAX_HEIGHT);
                let areas = button_areas(notice.buttons().len(), notice.size().1);
                for (button, (_, _, w, _)) in notice.buttons().into_iter().zip(&areas) {
                    assert!(font::text_width(&notice.label(button)) <= w - 8, "{:?}", notice.label(button));
                }
                let top = areas.iter().map(|a| a.1).min().unwrap();
                for ((y, row), text) in notice.page.rows.iter().zip(texts(&notice)) {
                    let max = if matches!(row, Row::Note { .. }) { NOTE_W } else { TEXT_W };
                    assert!(font::text_width(text) <= max, "{text:?}");
                    assert!(y + font::LINE_H <= top + 1, "{text:?} over the buttons");
                }
                let shown = notice.page.rows.iter().filter(|(_, r)| matches!(r, Row::Note { first: true, .. }));
                // After a failure, what to do comes first: the notes were seen already.
                let least = if matches!(notice.stage, Stage::Failed(_)) { 1 } else { 2 };
                assert!(shown.count() >= least, "{route:?} {native:?}: {:?}", texts(&notice));
            }
        }
    }
}
