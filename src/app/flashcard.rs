//! The word card (#464): one word heard on the computer, its meaning when it
//! is flipped, and whether the learner knew it. A small card over the desktop,
//! opened by the learner and never by the app. Pure state + drawing, like the
//! panel; the app owns the window and keeps the answers.
//! Keys: Space flips, 1 and 2 answer, O says the word, Esc closes. Mouse: click.

use crate::config::settings::Settings;
use crate::lang::{Native, T, text};
use crate::learn::flashcards::{Flashcard, FlashcardAnswer, deal, returns_in, standings};
use crate::render::canvas::{CLEAR, Canvas, Rgba, hex};
use crate::render::font;
use crate::scene::hud::SPEAKER;
use chrono::NaiveDate;

pub const WIDTH: i32 = 192;
pub const HEIGHT: i32 = 112;
/// Room for text between the borders.
const TEXT_W: i32 = WIDTH - 16;
const BUTTON_Y: i32 = HEIGHT - 20;
pub(super) const BUTTON_H: i32 = 14;
/// Seconds a flip takes.
const FLIP_S: f32 = 0.24;

const PAPER: Rgba = hex(0x0e0c2c);
const OUTLINE: Rgba = hex(0x05040f);
const ICE: Rgba = hex(0x4ea2d8);
pub(super) const INK: Rgba = hex(0xffffff);
pub(super) const DIM: Rgba = hex(0x8f96d8);
pub(super) const ACCENT: Rgba = hex(0x9be8ff);
pub(super) const GOLD: Rgba = hex(0xffd64a);

/// What the history has for the cards: `Lesson::flashcards` reads it.
#[derive(Debug, Clone, Default)]
pub struct Hand {
    pub deck: Vec<Flashcard>,
    pub log: Vec<FlashcardAnswer>,
    /// Something was heard, whether it made a card or not.
    pub heard: bool,
}

/// What the card shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Face {
    Front(Flashcard),
    Back(Flashcard),
    /// No card to show: why, and what to do.
    Message {
        title: String,
        text: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Flip,
    Knew,
    Missed,
    Hear,
    Close,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    None,
    /// The learner said whether they knew the word: keep it.
    Answered {
        word: String,
        knew: bool,
    },
    /// Say this word with the lesson voice.
    Hear(String),
    Close,
}

pub struct FlashcardView {
    native: Native,
    /// The language being learned, as the learner names it.
    language: String,
    practice_key: String,
    ambient_key: String,
    hand: Hand,
    face: Face,
    /// The face being turned away from, and how far the flip is (0..1).
    turning: Option<(Face, f32)>,
    /// Why the word could not be said, under it.
    note: Option<&'static str>,
}

impl FlashcardView {
    pub fn new() -> FlashcardView {
        FlashcardView {
            native: Native::PtBr,
            language: String::new(),
            practice_key: String::new(),
            ambient_key: String::new(),
            hand: Hand::default(),
            face: Face::Message { title: String::new(), text: String::new() },
            turning: None,
            note: None,
        }
    }

    /// Opens on the first card for `today`: the one it was closed on, when it
    /// was left without an answer, else the next one.
    pub fn open(&mut self, hand: Hand, s: &Settings, today: NaiveDate) {
        self.native = s.native;
        self.language = text::language_name(s.native, &s.learning);
        self.practice_key = s.hotkey_challenge.clone();
        self.ambient_key = s.hotkey_ambient.clone();
        let left = self.word().map(|c| c.word.clone());
        self.hand = hand;
        let cards = standings(&self.hand.log);
        let open = |c: &&Flashcard| cards.get(&c.word).is_none_or(|card| card.is_due(today));
        let kept = self.hand.deck.iter().filter(|c| Some(&c.word) == left.as_ref()).find(open).cloned();
        self.face = kept.map_or_else(|| self.next(today), Face::Front);
        self.turning = None;
        self.note = None;
    }

    pub fn face(&self) -> &Face {
        &self.face
    }

    /// The card on the table, whichever side is up.
    fn word(&self) -> Option<&Flashcard> {
        match &self.face {
            Face::Front(card) | Face::Back(card) => Some(card),
            Face::Message { .. } => None,
        }
    }

    /// The front of the next card, or why there is none.
    fn next(&self, today: NaiveDate) -> Face {
        let n = self.native;
        let cards = standings(&self.hand.log);
        if let Some(card) = deal(&self.hand.deck, &cards, today) {
            return Face::Front(card.clone());
        }
        let (title, text) = match returns_in(&self.hand.deck, &cards, today) {
            Some(days) => {
                let when = if days <= 1 { T::CardTomorrow.get(n).into() } else { T::CardInDays.fill(n, &[&days]) };
                (T::CardDone, T::CardNext.fill(n, &[&when, &self.practice_key]))
            }
            None if self.hand.heard => (T::CardNoneLeft, T::CardNoneLeftHow.fill(n, &[&self.ambient_key])),
            None => (T::CardNoWords, T::CardNoWordsHow.fill(n, &[&self.ambient_key, &self.language])),
        };
        Face::Message { title: title.get(n).into(), text }
    }

    fn turn_to(&mut self, face: Face) {
        let old = std::mem::replace(&mut self.face, face);
        self.turning = Some((old, 0.0));
        self.note = None;
    }

    /// A button pressed, or its key; one the card does not show does nothing.
    pub fn press(&mut self, button: Button, today: NaiveDate) -> Action {
        match (button, self.face.clone()) {
            (Button::Close, _) => return Action::Close,
            (Button::Hear, Face::Front(card) | Face::Back(card)) => {
                self.note = None;
                return Action::Hear(card.written());
            }
            (Button::Flip, Face::Front(card)) => self.turn_to(Face::Back(card)),
            (Button::Knew | Button::Missed, Face::Back(card)) => {
                let (word, knew) = (card.word, button == Button::Knew);
                self.hand.log.push(FlashcardAnswer { word: word.clone(), day: today, knew });
                self.turn_to(self.next(today));
                return Action::Answered { word, knew };
            }
            _ => {}
        }
        Action::None
    }

    /// The button at art coordinates; anywhere else on a front flips it. None
    /// while the card turns: a double click on one side must not press the
    /// button that comes up on the other.
    pub fn button_at(&self, x: i32, y: i32) -> Option<Button> {
        if self.turning.is_some() {
            return None;
        }
        let hit = self
            .buttons()
            .into_iter()
            .find(|(_, (bx, by, bw, bh))| (*bx..bx + bw).contains(&x) && (*by..by + bh).contains(&y));
        let inside = (0..WIDTH).contains(&x) && (0..HEIGHT).contains(&y);
        hit.map(|(b, _)| b).or((inside && matches!(self.face, Face::Front(_))).then_some(Button::Flip))
    }

    /// The buttons of this face, with their (x, y, w, h).
    fn buttons(&self) -> Vec<(Button, (i32, i32, i32, i32))> {
        let half = (WIDTH - 20) / 2;
        let wide = |w: i32| ((WIDTH - w) / 2, BUTTON_Y, w, BUTTON_H);
        let hear = (Button::Hear, (6, 6, 14 + self.button_w(Button::Hear), BUTTON_H));
        let corner = (Button::Close, (WIDTH - 20, 6, 14, BUTTON_H));
        match self.face {
            Face::Front(_) => vec![hear, corner, (Button::Flip, wide(half + 16))],
            Face::Back(_) => vec![
                hear,
                corner,
                (Button::Missed, (8, BUTTON_Y, half, BUTTON_H)),
                (Button::Knew, (12 + half, BUTTON_Y, half, BUTTON_H)),
            ],
            Face::Message { .. } => vec![(Button::Close, wide(half))],
        }
    }

    /// What a button says, and its key.
    fn label(&self, button: Button) -> (&'static str, &'static str) {
        let n = self.native;
        match button {
            Button::Flip => (T::CardFlip.get(n), T::CardFlipKey.get(n)),
            Button::Knew => (T::CardKnew.get(n), "2"),
            Button::Missed => (T::CardMissed.get(n), "1"),
            Button::Hear => (T::CardHear.get(n), "O"),
            Button::Close => (T::CardClose.get(n), "Esc"),
        }
    }

    /// A label, its key cap and the space around them.
    fn button_w(&self, button: Button) -> i32 {
        let (label, key) = self.label(button);
        font::text_width(label) + font::text_width(key) + 14
    }

    /// The word could not be said: the card names the command that says why.
    pub fn voice_failed(&mut self) {
        self.note = Some(T::CardNoVoice.get(self.native));
    }

    pub fn tick(&mut self, dt: f32) {
        self.turning = self.turning.take().map(|(face, at)| (face, at + dt / FLIP_S)).filter(|(_, at)| *at < 1.0);
    }

    /// The whole card on a canvas of [`WIDTH`] × [`HEIGHT`], clear around it;
    /// `cursor` (art coordinates) lights the button under it.
    pub fn draw(&self, c: &mut Canvas, cursor: Option<(i32, i32)>) {
        c.clear(CLEAR);
        let Some((old, at)) = &self.turning else {
            self.draw_face(c, &self.face, cursor);
            return;
        };
        // Turning: the card narrows to its edge, then opens on the other side.
        let mut side = Canvas::new(WIDTH, HEIGHT);
        self.draw_face(&mut side, if *at < 0.5 { old } else { &self.face }, None);
        let w = ((WIDTH as f32 * (std::f32::consts::PI * at).cos().abs()) as i32).max(2);
        for x in 0..w {
            for y in 0..HEIGHT {
                if let Some(px) = side.get(x * WIDTH / w, y) {
                    c.set((WIDTH - w) / 2 + x, y, px);
                }
            }
        }
    }

    fn draw_face(&self, c: &mut Canvas, face: &Face, cursor: Option<(i32, i32)>) {
        let n = self.native;
        frame(c);
        match face {
            Face::Front(card) => {
                centered(c, T::CardAsk.get(n), 24, ACCENT);
                title(c, &card.written(), (36, 76), 3, INK);
                let heard = self.note.map_or_else(|| T::CardHeard.fill(n, &[&card.heard]), str::to_string);
                centered(c, &heard, 75, DIM);
            }
            Face::Back(card) => {
                title(c, &card.written(), (20, 46), 2, INK);
                c.rect(WIDTH / 2 - 24, 47, 48, 1, ICE);
                title(c, &card.meaning, (49, 76), 2, GOLD);
                if let Some(line) = self.note.map(str::to_string).or_else(|| forms_line(n, &card.forms)) {
                    centered(c, &line, 76, DIM);
                }
            }
            Face::Message { title, text } => {
                centered(c, title, 8, GOLD);
                for (i, line) in font::wrap(text, TEXT_W).iter().enumerate() {
                    font::draw(c, 8, 25 + i as i32 * (font::LINE_H - 1), line, INK);
                }
            }
        }
        if *face == self.face {
            for (button, at) in self.buttons() {
                self.draw_button(c, button, at, cursor);
            }
        }
    }

    fn draw_button(
        &self,
        c: &mut Canvas,
        button: Button,
        (x, y, w, h): (i32, i32, i32, i32),
        cursor: Option<(i32, i32)>,
    ) {
        let on = cursor.is_some_and(|(cx, cy)| (x..x + w).contains(&cx) && (y..y + h).contains(&cy));
        // The flip is the one thing to do on a front; two answers weigh the same.
        button_box(c, (x, y, w, h), button == Button::Flip, on);
        if button == Button::Close && w < 20 {
            font::draw(c, x + 5, y, "x", INK);
            return;
        }
        let (label, key) = self.label(button);
        let icon = if button == Button::Hear { 10 } else { 0 };
        let mut tx = x + (w - icon - self.button_w(button) + 10) / 2;
        if button == Button::Hear {
            c.sprite(SPEAKER, &[('#', ACCENT)], tx, y + 4, false);
            tx += icon;
        }
        font::draw(c, tx, y, label, INK);
        // A key cap, as on the shortcut sheet: "Virar" and "Espaço" are not one phrase.
        let key_x = tx + font::text_width(label) + 6;
        c.rect(key_x - 2, y + 2, font::text_width(key) + 4, BUTTON_H - 4, hex(0x2a1650));
        c.rect(key_x - 2, y + BUTTON_H - 2, font::text_width(key) + 4, 1, hex(0xb46cff));
        font::draw(c, key_x, y, key, INK);
    }
}

impl Default for FlashcardView {
    fn default() -> Self {
        FlashcardView::new()
    }
}

/// A button without its label: `main` is the one thing to do on the card, `on`
/// has the mouse over it.
pub(super) fn button_box(c: &mut Canvas, (x, y, w, h): (i32, i32, i32, i32), main: bool, on: bool) {
    let (fill, edge) = match (main, on) {
        (true, false) => (hex(0x2a5a9a), ICE),
        (true, true) => (hex(0x3a74c0), ACCENT),
        (false, false) => (hex(0x1d1a4a), hex(0x4c4f96)),
        (false, true) => (hex(0x2f2b70), ACCENT),
    };
    c.rect(x + 1, y, w - 2, h, edge);
    c.rect(x, y + 1, w, h - 2, edge);
    c.rect(x + 1, y + 1, w - 2, h - 2, fill);
}

/// The card itself, as big as its canvas: an ice border with its corners cut,
/// so the desktop shows round them.
pub(super) fn frame(c: &mut Canvas) {
    for (inset, color) in [(0, OUTLINE), (1, ICE), (2, PAPER)] {
        let (w, h) = (c.w - inset * 2, c.h - inset * 2);
        c.rect(inset + 2, inset, w - 4, h, color);
        c.rect(inset + 1, inset + 1, w - 2, h - 2, color);
        c.rect(inset, inset + 2, w, h - 4, color);
    }
}

pub(super) fn centered(c: &mut Canvas, text: &str, y: i32, color: Rgba) {
    let text = cut(text, c.w - 16);
    font::draw(c, (c.w - font::text_width(&text)) / 2, y, &text, color);
}

/// `text` cut with "…" to `max` pixels.
pub(super) fn cut(text: &str, max: i32) -> String {
    let mut out = text.to_string();
    while font::text_width(&out) > max {
        out = format!("{}…", out.chars().take(out.chars().count() - 2).collect::<String>());
    }
    out
}

/// `text` as big as fits on one line, up to `most` times the font, in the
/// middle of the rows `top..bottom`; wrapped at the font's size when no bigger one fits.
fn title(c: &mut Canvas, text: &str, (top, bottom): (i32, i32), most: i32, color: Rgba) {
    let w = font::text_width(text);
    let scale = (1..=most).rev().find(|s| w * s <= TEXT_W).unwrap_or(1);
    if scale == 1 {
        let lines = font::wrap(text, TEXT_W);
        let y = (top + bottom - lines.len() as i32 * font::LINE_H) / 2;
        for (i, line) in lines.iter().enumerate() {
            centered(c, line, y + i as i32 * font::LINE_H, color);
        }
        return;
    }
    let mut small = Canvas::new(w, font::LINE_H);
    font::draw(&mut small, 0, 0, text, color);
    let (x0, y0) = ((WIDTH - w * scale) / 2, (top + bottom - font::LINE_H * scale) / 2);
    for y in 0..small.h {
        for x in 0..small.w {
            if small.get(x, y).is_some_and(|px| px[3] != 0) {
                c.rect(x0 + x * scale, y0 + y * scale, scale, scale, color);
            }
        }
    }
}

/// "Você ouviu: went, gone", with as many forms as fit; None without any.
fn forms_line(n: Native, forms: &[String]) -> Option<String> {
    let line = |k: usize| T::CardForms.fill(n, &[&forms[..k].join(", ")]);
    (1..=forms.len()).rev().map(line).find(|l| font::text_width(l) <= TEXT_W).or((!forms.is_empty()).then(|| line(1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(n: i64) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 14).unwrap() + chrono::Duration::days(n)
    }

    fn card(word: &str, meaning: &str, forms: &[&str]) -> Flashcard {
        Flashcard {
            word: word.into(),
            meaning: meaning.into(),
            heard: 3,
            forms: forms.iter().map(|f| f.to_string()).collect(),
            ..Default::default()
        }
    }

    fn hand() -> Hand {
        Hand {
            deck: vec![card("bridge", "ponte", &[]), card("go", "ir", &["went"]), card("give up", "desistir", &[])],
            log: Vec::new(),
            heard: true,
        }
    }

    fn opened(hand: Hand) -> FlashcardView {
        let mut v = FlashcardView::new();
        v.open(hand, &Settings::default(), day(0));
        v
    }

    fn front(v: &FlashcardView) -> &str {
        match v.face() {
            Face::Front(c) => &c.word,
            other => panic!("not a front: {other:?}"),
        }
    }

    /// Flips the card and answers it; returns its word.
    fn answer(v: &mut FlashcardView, knew: bool) -> String {
        let word = front(v).to_string();
        v.press(Button::Flip, day(0));
        let button = if knew { Button::Knew } else { Button::Missed };
        assert_eq!(v.press(button, day(0)), Action::Answered { word: word.clone(), knew });
        word
    }

    /// The middle of a button on the face shown.
    fn middle(v: &FlashcardView, button: Button) -> (i32, i32) {
        let (_, (x, y, w, h)) = v.buttons().into_iter().find(|(b, _)| *b == button).expect("shown");
        (x + w / 2, y + h / 2)
    }

    #[test]
    fn it_opens_on_a_word_and_the_flip_shows_its_meaning() {
        let mut v = opened(hand());
        assert_eq!(front(&v), "bridge");
        assert_eq!(v.press(Button::Flip, day(0)), Action::None);
        assert_eq!(*v.face(), Face::Back(card("bridge", "ponte", &[])));
    }

    #[test]
    fn a_known_word_is_not_shown_again_and_a_missed_one_is() {
        let mut v = opened(hand());
        assert_eq!(answer(&mut v, false), "bridge");
        let rest: Vec<String> = (0..3).map(|_| answer(&mut v, true)).collect();
        assert_eq!(rest, ["go", "give up", "bridge"]);
        let Face::Message { title, .. } = v.face() else { panic!("{:?}", v.face()) };
        assert_eq!(title, T::CardDone.get(Native::PtBr));
    }

    #[test]
    fn an_answer_is_taken_only_once_the_meaning_is_seen() {
        let mut v = opened(hand());
        assert_eq!(v.press(Button::Knew, day(0)), Action::None);
        assert_eq!(v.press(Button::Missed, day(0)), Action::None);
        assert_eq!(front(&v), "bridge");
        v.press(Button::Flip, day(0));
        v.press(Button::Knew, day(0));
        assert_eq!(v.press(Button::Knew, day(0)), Action::None, "a second press never answers the next card");
        assert_eq!(front(&v), "go");
    }

    #[test]
    fn closing_without_an_answer_opens_on_the_same_word() {
        let mut v = opened(hand());
        answer(&mut v, true);
        v.press(Button::Flip, day(0));
        assert_eq!(v.press(Button::Close, day(0)), Action::Close);
        let mut again = hand();
        again.log = v.hand.log.clone();
        again.deck.insert(0, card("water", "água", &[])); // heard meanwhile, more often
        v.open(again, &Settings::default(), day(0));
        assert_eq!(front(&v), "go", "front up, and not an eleventh new word");
        let mut taught = hand();
        taught.deck.retain(|c| c.word != "go");
        v.open(taught, &Settings::default(), day(0));
        assert_eq!(front(&v), "bridge", "gone once a lesson taught it");
    }

    #[test]
    fn with_no_word_heard_it_says_how_to_start() {
        let v = opened(Hand::default());
        let Face::Message { title, text } = v.face() else { panic!("{:?}", v.face()) };
        assert_eq!(title, "Nenhuma palavra ouvida ainda");
        assert!(text.contains("Ctrl+Alt+O") && text.contains("inglês") && text.contains("ÁUDIO"), "{text}");
    }

    #[test]
    fn words_that_make_no_card_are_not_called_none_heard() {
        let v = opened(Hand { heard: true, ..Default::default() });
        let Face::Message { title, .. } = v.face() else { panic!("{:?}", v.face()) };
        assert_eq!(title, "Nenhuma carta por enquanto");
    }

    #[test]
    fn the_end_of_the_day_says_when_cards_return_and_points_to_speaking() {
        let text = |log: &[(&str, i64, bool)]| {
            let mut h = hand();
            h.deck.truncate(1);
            h.log = log
                .iter()
                .map(|(w, d, knew)| FlashcardAnswer { word: w.to_string(), day: day(*d), knew: *knew })
                .collect();
            match opened(h).face() {
                Face::Message { text, .. } => text.clone(),
                other => panic!("{other:?}"),
            }
        };
        let soon = text(&[("bridge", 0, true)]);
        assert!(soon.contains("amanhã") && soon.contains("Ctrl+Alt+M") && soon.contains("orbe"), "{soon}");
        assert!(text(&[("bridge", -1, true), ("bridge", 0, true)]).contains("em 3 dias"));
    }

    #[test]
    fn the_mouse_flips_answers_hears_and_closes() {
        let mut v = opened(hand());
        let at = |v: &FlashcardView, b| {
            let (x, y) = middle(v, b);
            v.button_at(x, y)
        };
        for b in [Button::Hear, Button::Close, Button::Flip] {
            assert_eq!(at(&v, b), Some(b));
        }
        assert_eq!(v.button_at(WIDTH / 2, 50), Some(Button::Flip), "the card itself flips too");
        v.press(Button::Flip, day(0));
        assert_eq!(v.button_at(100, BUTTON_Y + 3), None, "a double click on the flip answers nothing");
        v.tick(FLIP_S);
        for b in [Button::Hear, Button::Close, Button::Missed, Button::Knew] {
            assert_eq!(at(&v, b), Some(b));
        }
        assert_eq!(v.button_at(WIDTH / 2, 50), None, "a stray click answers nothing");
        assert_eq!(v.button_at(-1, 5), None);
    }

    #[test]
    fn hearing_says_the_word_and_a_failure_is_shown_until_the_next_try() {
        let mut h = hand();
        h.deck.insert(0, card("i'm", "eu sou, eu estou", &[]));
        let mut v = opened(h);
        assert_eq!(v.press(Button::Hear, day(0)), Action::Hear("I'm".into()));
        v.voice_failed();
        assert!(v.note.is_some_and(|t| t.contains("snowlearner doctor") && font::text_width(t) <= TEXT_W));
        v.press(Button::Hear, day(0));
        assert_eq!(v.note, None);
    }

    #[test]
    fn a_flip_turns_the_card_and_ends_on_its_other_side() {
        let mut v = opened(hand());
        let drawn = |v: &FlashcardView| {
            let mut c = Canvas::new(WIDTH, HEIGHT);
            v.draw(&mut c, None);
            c
        };
        let before = drawn(&v).bytes().to_vec();
        v.press(Button::Flip, day(0));
        v.tick(FLIP_S / 2.0);
        let edge = drawn(&v);
        assert!(edge.opaque_in(0, 0, WIDTH, HEIGHT) < (WIDTH * HEIGHT / 10) as usize, "seen from its side");
        v.tick(FLIP_S);
        let after = drawn(&v);
        assert!(v.turning.is_none() && after.bytes() != before);
        assert!(after.opaque_in(0, 0, WIDTH, HEIGHT) > (WIDTH * HEIGHT * 9 / 10) as usize);
    }

    /// Nothing is cut or drawn over: labels in their buttons, messages above
    /// the button, in both languages and with long hotkeys.
    #[test]
    fn every_text_fits_the_card_in_both_languages() {
        for (native, learning) in [(Native::PtBr, "en"), (Native::En, "pt-BR")] {
            let s = Settings {
                native,
                learning: learning.into(),
                hotkey_challenge: "Ctrl+Alt+Shift+M".into(),
                hotkey_ambient: "Ctrl+Alt+Shift+O".into(),
                ..Default::default()
            };
            let done = Hand {
                deck: vec![card("bridge", "ponte", &[])],
                log: vec![FlashcardAnswer { word: "bridge".into(), day: day(0), knew: true }],
                heard: true,
            };
            for h in [Hand::default(), Hand { heard: true, ..Default::default() }, done] {
                let mut v = FlashcardView::new();
                v.open(h, &s, day(0));
                let Face::Message { title, text } = v.face() else { panic!("{:?}", v.face()) };
                assert!(font::text_width(title) <= TEXT_W, "{title}");
                let bottom = 25 + font::wrap(text, TEXT_W).len() as i32 * (font::LINE_H - 1);
                assert!(bottom <= BUTTON_Y, "{text:?} ends at {bottom}");
            }
            let mut v = FlashcardView::new();
            v.open(hand(), &s, day(0));
            for _ in 0..2 {
                for (b, (x, _, w, _)) in v.buttons().into_iter().filter(|(b, _)| *b != Button::Close) {
                    let icon = if b == Button::Hear { 10 } else { 0 };
                    assert!(v.button_w(b) + icon - 6 <= w, "{b:?} {:?}", v.label(b));
                    assert!(x >= 6 && x + w <= WIDTH - 6);
                }
                v.press(Button::Flip, day(0));
            }
        }
    }

    #[test]
    fn every_meaning_of_the_word_lists_fits_its_two_lines() {
        for list in [
            include_str!("../../decks/glossary/en.pt-BR.curated.tsv"),
            include_str!("../../decks/glossary/en.pt-BR.tsv"),
        ] {
            for row in list.lines().filter(|l| !l.starts_with('#')) {
                let mut fields = row.split('\t');
                let word = fields.next().unwrap_or_default();
                for text in fields.chain((word.split(' ').count() <= 3).then_some(word)) {
                    let lines = font::wrap(text, TEXT_W);
                    assert!(lines.len() <= 2 && lines.iter().all(|l| font::text_width(l) <= TEXT_W), "{row:?}");
                    assert!(font::supports(text), "{row:?}");
                }
            }
        }
    }
}
