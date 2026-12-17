//! On-screen text: lesson captions (legendas) with highlights and per-word
//! feedback, the end-of-day summary panel, and short toasts.

use crate::lang::{Native, T};
use crate::learn::cue::Segment;
use crate::render::canvas::{Canvas, Rgba, hex};
use crate::render::font;
use crate::speech::matcher::WordHit;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// TTS is reading the cue.
    Speaking,
    /// Mic is open.
    Listening,
    /// Recognizer is working.
    Thinking,
    Passed,
    Failed,
    /// No recognizer available: say it, then confirm with the hotkey.
    Confirm,
    /// Nothing was heard twice in a row: waiting for the learner to try again.
    Silent,
}

impl Status {
    fn label(self, native: Native) -> &'static str {
        match self {
            Status::Speaking => T::StatusSpeaking,
            Status::Listening => T::StatusListening,
            Status::Thinking => T::StatusThinking,
            Status::Passed => T::StatusPassed,
            Status::Failed => T::StatusFailed,
            Status::Confirm => T::StatusConfirm,
            Status::Silent => T::StatusSilent,
        }
        .get(native)
    }

    fn color(self) -> Rgba {
        match self {
            Status::Passed => hex(0x7dff9b),
            Status::Failed => hex(0xff8a6b),
            Status::Listening => hex(0xffd64a),
            _ => hex(0x9be8ff),
        }
    }
}

pub struct Caption {
    pub segments: Vec<Segment>,
    /// Segments that start a new line: the question and the answer never
    /// read as one sentence (#323).
    pub breaks: Vec<usize>,
    /// The question, drawn in its own colour and never underlined: underlined
    /// is what the learner says (pre-A1, #323).
    pub question: Option<String>,
    /// The segment showing each spoken part, in order (`cue::voiced`); empty
    /// when the parts are the segments themselves.
    pub voiced: Vec<Option<usize>>,
    /// The phrase being practiced (target segments equal to it get feedback colors).
    pub say: String,
    /// Segment currently being read aloud.
    pub active: Option<usize>,
    /// Other ways to say it, labeled ("curta: Mute!"), under the cue.
    pub alts: Vec<String>,
    /// Index in `alts` of the option that counted, lit like a pass.
    pub counted: Option<usize>,
    pub meaning: String,
    pub status: Status,
    pub feedback: Option<Vec<WordHit>>,
    pub heard: Option<String>,
    /// The phrase's tip, shown after a miss until the phrase is passed (#102).
    pub tip: Option<String>,
    /// The help card (#461): roughly how the phrase sounds, in the learner's
    /// spelling, and when it is said.
    pub respelling: Option<String>,
    pub situation: Option<String>,
    pub footer: String,
    /// Small right-aligned header label: "trabalho · A2 · de memória".
    pub tag: String,
    /// Live microphone state while listening.
    pub listen: Option<Meter>,
}

/// Mic level meter + thinking-time countdown shown while listening.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Meter {
    pub level: f32,
    pub speaking: bool,
    pub think_left: f32,
    pub think_total: f32,
}

/// Pips toward the next reward: one per right answer in a row, so it must
/// match the lesson's `SUN_COMBO` (checked there at compile time).
pub const PIPS: u32 = 3;

/// The reward the streak is heading for (#115).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reward {
    #[default]
    Sun,
    Comet,
}

/// Progress corner: today's count against the goal, combo, language/topic.
pub struct Stats {
    pub done: u32,
    pub goal: u32,
    pub combo: u32,
    pub label: String,
    /// Right answers still missing for the next reward (1..=`PIPS`).
    pub to_reward: u32,
    pub reward: Reward,
    /// The practice streak as read ("3 dias"); None at 0 days.
    pub streak: Option<String>,
}

pub struct SummaryLine {
    pub say: String,
    pub meaning: String,
    pub ok: bool,
}

pub struct SummaryPanel {
    pub title: String,
    pub lines: Vec<SummaryLine>,
    pub active: Option<usize>,
    pub footer: String,
}

pub struct Toast {
    pub text: String,
    pub left: f32,
}

/// What ambient listening is doing (#462).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AmbientSign {
    /// The output heard, or what is wrong.
    pub text: String,
    /// The audio leaves the machine: to whom, and how many minutes so far.
    pub leaves: Option<String>,
    pub failing: bool,
}

#[derive(Default)]
pub struct Hud {
    pub caption: Option<Caption>,
    pub summary: Option<SummaryPanel>,
    pub toast: Option<Toast>,
    pub stats: Option<Stats>,
    /// Key/mouse cheat sheet (window mode, `H`).
    pub help: Option<Vec<String>>,
    /// Ambient listening is on (#462): stays up as long as it is.
    pub ambient: Option<AmbientSign>,
    /// Compact shortcut sheet next to the orb (hover / Ctrl+Alt held).
    pub cheats: Option<Cheats>,
    /// The learner's own language, for the HUD's own words ("OUÇA", "Ouvi:").
    pub native: Native,
}

/// Shortcut sheet: a prefix ("Ctrl+Alt +") and key → action rows, drawn next to `anchor`.
#[derive(Debug, Clone, PartialEq)]
pub struct Cheats {
    pub anchor: (f32, f32),
    pub prefix: String,
    pub rows: Vec<(String, String)>,
    pub footer: String,
}

impl Cheats {
    /// Builds the sheet from hotkeys like "Ctrl+Alt+M", sharing their common prefix.
    pub fn from_hotkeys(anchor: (f32, f32), keys: &[(&str, &str)], footer: &str) -> Cheats {
        let split = |k: &str| {
            k.rsplit_once('+').map(|(p, l)| (format!("{p}+"), l.to_string())).unwrap_or((String::new(), k.to_string()))
        };
        let prefix = keys.first().map(|(k, _)| split(k).0).unwrap_or_default();
        let shared = keys.iter().all(|(k, _)| split(k).0 == prefix);
        let rows =
            keys.iter().map(|(k, what)| (if shared { split(k).1 } else { k.to_string() }, what.to_string())).collect();
        let prefix = if shared { prefix.trim_end_matches('+').to_string() + " +" } else { String::new() };
        Cheats { anchor, prefix, rows, footer: footer.to_string() }
    }
}

const INK: Rgba = hex(0xe6ecff);
const DIM: Rgba = hex(0x8f96d8);
const TARGET: Rgba = hex(0x9be8ff);
/// The question asked, apart from the answer the learner says (#323).
const QUESTION: Rgba = hex(0xffe9a8);
/// The other answer tiers: target-blue, but quieter than the asked one.
const ALT: Rgba = hex(0x6fb4d0);
const HIT: Rgba = hex(0x7dff9b);
const MISS: Rgba = hex(0xff6b6b);
/// What to change after a miss: the word heard instead, the phrase's tip.
const ADVICE: Rgba = hex(0xffd98a);
/// How the phrase sounds, on the help card (#461).
const RESPELLING: Rgba = hex(0xd9b3ff);
const PANEL: Rgba = hex(0x0e0c2c);
const BORDER: Rgba = hex(0x4ea2d8);

const MIC: &[&str] = &[".##.", ".##.", ".##.", "#..#", ".##.", "..#.", ".###"];
pub const SPEAKER: &[&str] = &["..#..", ".##.#", "###..", "###.#", ".##..", "..#.#"];
const EAR: &[&str] = &[".##.", "#..#", "#.##", "#..#", ".#.#", ".##.", "..#."];
const CHECK: &[&str] = &["....#", "...#.", "#.#..", ".#..."];
const CROSS: &[&str] = &["#...#", ".#.#.", "..#..", ".#.#.", "#...#"];

struct Token {
    text: String,
    color: Rgba,
    marked: bool,
    /// Starts a new line (the first word of a segment in `Caption::breaks`).
    breaks: bool,
}

impl Hud {
    pub fn step(&mut self, dt: f32) {
        if let Some(t) = &mut self.toast {
            t.left -= dt;
            if t.left <= 0.0 {
                self.toast = None;
            }
        }
    }

    pub fn toast(&mut self, text: impl Into<String>, seconds: f32) {
        self.toast = Some(Toast { text: text.into(), left: seconds });
    }

    /// `orb`: where the orb sits over this canvas (x, y, w, h), when it does: the corner's lines
    /// end before it rather than under it (#636).
    pub fn draw(&self, c: &mut Canvas, ground_y: i32, time: f32, orb: Option<(i32, i32, i32, i32)>) {
        // Under the lesson's card where they meet: meanwhile nothing is heard anyway.
        if let Some(sign) = &self.ambient {
            draw_ambient(c, sign, time, orb);
        }
        if let Some(cap) = &self.caption {
            draw_caption(c, cap, self.native, ground_y, time);
        }
        if let Some(s) = &self.summary {
            draw_summary(c, s, time);
        }
        if let Some(st) = &self.stats {
            draw_stats(c, st, orb);
        }
        if let Some(lines) = &self.help {
            draw_help(c, lines);
        }
        if let Some(ch) = &self.cheats {
            draw_cheats(c, ch);
        }
        if let Some(t) = &self.toast {
            let w = font::text_width(&t.text);
            font::draw_outlined(c, (c.w - w) / 2, 6, &t.text, hex(0xffffff), hex(0x1b1942));
        }
    }
}

/// Where a right-aligned line of the corner ends: 6 px from the edge, or before the orb when the
/// line's band (`top`..`bottom`) and span (`width` back from that edge) would meet it (#636).
fn right_edge(c: &Canvas, orb: Option<(i32, i32, i32, i32)>, top: i32, bottom: i32, width: i32) -> i32 {
    let edge = c.w - 6;
    match orb {
        Some((x, y, w, h)) if y < bottom && y + h > top && x < edge && x + w > edge - width => x - 4,
        _ => edge,
    }
}

/// Under the stats, on the right: an ear with waves coming in, the output
/// heard and, in a warmer color, that the audio leaves the machine.
fn draw_ambient(c: &mut Canvas, sign: &AmbientSign, time: f32, orb: Option<(i32, i32, i32, i32)>) {
    let outline = hex(0x1b1942);
    let y = 4 + 2 * font::LINE_H + 6;
    let ink = if sign.failing { MISS } else { TARGET };
    let widest = font::text_width(&sign.text).max(sign.leaves.as_deref().map_or(0, font::text_width)) + 16;
    let right = right_edge(c, orb, y, y + 2 * font::LINE_H, widest);
    let x = right - font::text_width(&sign.text);
    font::draw_outlined(c, x, y, &sign.text, ink, outline);
    let (ex, ey) = (x - 14, y + 1);
    c.rect(ex - 1, ey - 1, 13, 10, outline);
    c.sprite(EAR, &[('#', ink)], ex + 6, ey, false);
    let waves = if sign.failing { 0 } else { (time * 2.0) as i32 % 3 + 1 };
    for i in 0..waves.min(2) {
        c.rect(ex + 3 - i * 3, ey + 3 - i, 1, 2 + i * 2, ink);
    }
    if let Some(leaves) = &sign.leaves {
        let x = right - font::text_width(leaves);
        font::draw_outlined(c, x, y + font::LINE_H, leaves, ADVICE, outline);
    }
}

fn draw_stats(c: &mut Canvas, st: &Stats, orb: Option<(i32, i32, i32, i32)>) {
    let outline = hex(0x1b1942);
    let goal = format!("{}/{}", st.done, st.goal);
    let mut text = format!("{} · {goal}", st.label);
    if st.combo >= 2 {
        text.push_str(&format!(" · x{}", st.combo));
    }
    if let Some(days) = &st.streak {
        text.push_str(&format!(" · {days}"));
    }
    let w = font::text_width(&text);
    // The line, its goal bar and the pips under it.
    let y = 4 + font::LINE_H;
    let x = right_edge(c, orb, y, y + font::LINE_H + 5, w) - w;
    font::draw_outlined(c, x, y, &text, hex(0xe6ecff), outline);
    // Goal bar under the text.
    let bar_w = w.min(60);
    let fill = (bar_w as u32 * st.done.min(st.goal)).checked_div(st.goal).map_or(bar_w, |f| f as i32);
    let by = y + font::LINE_H;
    c.rect(x + w - bar_w - 1, by - 1, bar_w + 2, 4, outline);
    c.rect(x + w - bar_w, by, fill, 2, if st.done >= st.goal { hex(0x7dff9b) } else { hex(0xffb03a) });
    draw_pips(c, x + w - bar_w - 4, by + 1, st);
}

const SUN_MARK: &[&str] = &["Y.Y.Y", ".YYY.", "YYWYY", ".YYY.", "Y.Y.Y"];
const COMET_MARK: &[&str] = &["R....", ".O...", "..OY.", "..YWY", "...Y."];
const MARK_PAL: &[(char, Rgba)] =
    &[('Y', hex(0xffd64a)), ('W', hex(0xffffff)), ('O', hex(0xff7a2a)), ('R', hex(0xd93a2a))];

/// Pips toward the next reward, right-aligned at `right` and centered on `cy`:
/// filled ones for the answers already in a row, then the reward's mark (#115).
fn draw_pips(c: &mut Canvas, right: i32, cy: i32, st: &Stats) {
    let outline = hex(0x1b1942);
    let (mark, lit) = match st.reward {
        Reward::Sun => (SUN_MARK, hex(0xffd64a)),
        Reward::Comet => (COMET_MARK, hex(0xff7a2a)),
    };
    let mx = right - 7;
    c.rect(mx, cy - 3, 7, 7, outline);
    c.sprite(mark, MARK_PAL, mx + 1, cy - 2, false);
    let filled = PIPS.saturating_sub(st.to_reward.min(PIPS));
    for i in 0..PIPS {
        let px = mx - 3 - (PIPS - i) as i32 * 6;
        c.rect(px, cy - 2, 5, 5, outline);
        c.rect(px + 1, cy - 1, 3, 3, if i < filled { lit } else { hex(0x3a3f7a) });
    }
}

fn draw_cheats(c: &mut Canvas, ch: &Cheats) {
    let lh = font::LINE_H - 2;
    let key_w = ch.rows.iter().map(|(k, _)| font::text_width(k)).max().unwrap_or(0);
    let mut lines = ch.rows.len() as i32;
    let mut w = ch.rows.iter().map(|(_, a)| key_w + 10 + font::text_width(a)).max().unwrap_or(0);
    if !ch.prefix.is_empty() {
        lines += 1;
        w = w.max(font::text_width(&ch.prefix));
    }
    let footer = font::wrap(&ch.footer, 140);
    lines += footer.len() as i32;
    w = w.max(footer.iter().map(|l| font::text_width(l)).max().unwrap_or(0)) + 12;
    let h = lines * lh + 8;
    // Open toward the middle of the screen from the orb.
    let (ax, ay) = (ch.anchor.0 as i32, ch.anchor.1 as i32);
    let x = if ax > c.w / 2 { ax - w - 10 } else { ax + 10 };
    let y = if ay > c.h / 2 { ay - h } else { ay - 4 };
    let (x, y) = (x.clamp(2, (c.w - w - 2).max(2)), y.clamp(2, (c.h - h - 2).max(2)));
    panel(c, x, y, w, h);
    let mut yy = y + 3;
    if !ch.prefix.is_empty() {
        font::draw(c, x + 6, yy - 2, &ch.prefix, hex(0xffd64a));
        yy += lh;
    }
    for (k, action) in &ch.rows {
        // Pixel key cap.
        let kw = font::text_width(k) + 4;
        c.rect(x + 6, yy, kw, lh - 1, hex(0x2a1650));
        c.rect(x + 6, yy + lh - 2, kw, 1, hex(0xb46cff));
        font::draw(c, x + 8, yy - 3, k, hex(0xffffff));
        font::draw(c, x + 12 + key_w, yy - 3, action, INK);
        yy += lh;
    }
    for l in footer {
        font::draw(c, x + 6, yy - 3, &l, DIM);
        yy += lh;
    }
}

fn draw_help(c: &mut Canvas, lines: &[String]) {
    let lh = font::LINE_H - 1;
    let w = lines.iter().map(|l| font::text_width(l)).max().unwrap_or(0) + 12;
    let h = lines.len() as i32 * lh + 8;
    let (x, y) = (6, (c.h - h) / 2);
    panel(c, x, y, w.min(c.w - 12), h);
    for (i, l) in lines.iter().enumerate() {
        let col = if i == 0 { hex(0xffd64a) } else { INK };
        font::draw(c, x + 6, y + 3 + i as i32 * lh, l, col);
    }
}

fn panel(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32) {
    c.rect(x + 1, y, w - 2, h, PANEL);
    c.rect(x, y + 1, w, h - 2, PANEL);
    c.rect(x + 1, y, w - 2, 1, BORDER);
    c.rect(x + 1, y + h - 1, w - 2, 1, BORDER);
    c.rect(x, y + 1, 1, h - 2, BORDER);
    c.rect(x + w - 1, y + 1, 1, h - 2, BORDER);
    c.rect(x + 2, y + 1, w - 4, 1, hex(0x1d2a5a));
}

fn tokens(cap: &Caption) -> Vec<Token> {
    let mut out = Vec::new();
    for (i, seg) in cap.segments.iter().enumerate() {
        let active = cap.active == Some(i);
        let feedback = match (&cap.feedback, seg) {
            (Some(f), Segment::Target(t)) if t == &cap.say => Some(f),
            _ => None,
        };
        let question = matches!((seg, &cap.question), (Segment::Target(t), Some(q)) if t == q && *t != cap.say);
        for (j, word) in seg.text().split_whitespace().enumerate() {
            let color = match (seg, feedback) {
                (_, Some(f)) => {
                    if f.get(j).is_some_and(|h| h.hit) {
                        HIT
                    } else {
                        MISS
                    }
                }
                (Segment::Target(_), None) if question => QUESTION,
                (Segment::Target(_), None) => TARGET,
                (Segment::Native(_), None) if cap.active.is_some() && !active => DIM,
                (Segment::Native(_), None) => INK,
            };
            let breaks = j == 0 && cap.breaks.contains(&i);
            out.push(Token { text: word.to_string(), color, marked: active && seg.is_target(), breaks });
        }
    }
    out
}

/// Greedy layout of colored words into lines of at most `max_w` px; a token
/// that `breaks` always starts a line.
fn layout(tokens: &[Token], max_w: i32) -> Vec<Vec<usize>> {
    let space = font::ADVANCE;
    let mut lines: Vec<Vec<usize>> = vec![vec![]];
    let mut w = 0;
    for (i, t) in tokens.iter().enumerate() {
        let tw = font::text_width(&t.text);
        let line = lines.last_mut().unwrap();
        if !line.is_empty() && (t.breaks || w + space + tw > max_w) {
            lines.push(vec![i]);
            w = tw;
        } else {
            w += if line.is_empty() { tw } else { space + tw };
            line.push(i);
        }
    }
    lines.retain(|l| !l.is_empty());
    lines
}

fn draw_caption(c: &mut Canvas, cap: &Caption, native: Native, ground_y: i32, time: f32) {
    let pw = (c.w - 16).min(300);
    let inner = pw - 12;
    let toks = tokens(cap);
    let lines = layout(&toks, inner);
    let lh = font::LINE_H - 1;
    let mut rows = 1 + lines.len() as i32 + i32::from(cap.listen.is_some());
    let alt_color = |i: usize| if cap.counted == Some(i) { Status::Passed.color() } else { ALT };
    let alt_lines: Vec<(String, Rgba)> = cap
        .alts
        .iter()
        .enumerate()
        .flat_map(|(i, a)| font::wrap(a, inner).into_iter().map(move |l| (l, alt_color(i))))
        .collect();
    rows += alt_lines.len() as i32;
    let meaning_lines = if cap.meaning.is_empty() { vec![] } else { font::wrap(&format!("= {}", cap.meaning), inner) };
    rows += meaning_lines.len() as i32;
    // The help card (#461): how it sounds, then when it is said.
    let wrapped = |text: String, color: Rgba| font::wrap(&text, inner).into_iter().map(move |l| (l, color));
    let mut assist_lines: Vec<(String, Rgba)> =
        cap.respelling.iter().flat_map(|r| wrapped(T::Respelling.fill(native, &[r]), RESPELLING)).collect();
    let when_lines: Vec<(String, Rgba)> = cap.situation.iter().flat_map(|s| wrapped(s.clone(), INK)).collect();
    rows += assist_lines.len() as i32;
    let heard_lines = cap.heard.as_ref().map(|h| font::wrap(&T::Heard.fill(native, &[h]), inner)).unwrap_or_default();
    rows += heard_lines.len() as i32;
    // The word heard in place of the lesson's (#102), then the phrase's tip.
    let instead = cap.feedback.iter().flatten().filter_map(|w| {
        let word = w.word.trim_matches(|ch: char| !ch.is_alphanumeric());
        w.stand_in.as_ref().map(|s| T::HeardInstead.fill(native, &[s, &word]))
    });
    let tip = cap.tip.iter().map(|t| T::TipPrefix.fill(native, &[t]));
    let mut advice_lines: Vec<String> = instead.flat_map(|l| font::wrap(&l, inner)).collect();
    rows += advice_lines.len() as i32;
    let tip_lines: Vec<String> = tip.flat_map(|l| font::wrap(&l, inner)).collect();
    // A long footer wraps instead of running off the panel (#98).
    let footer_lines = font::wrap(&cap.footer, inner);
    rows += footer_lines.len() as i32;
    // A card too tall for a small window gives up the situation, which the
    // lesson already told, then the tip; never how it sounds (#666) or the footer.
    if (rows + tip_lines.len() as i32) * lh + 8 <= c.h {
        rows += tip_lines.len() as i32;
        advice_lines.extend(tip_lines);
    }
    if (rows + when_lines.len() as i32) * lh + 8 <= c.h {
        rows += when_lines.len() as i32;
        assist_lines.extend(when_lines);
    }
    let ph = rows * lh + 8;
    let px = (c.w - pw) / 2;
    // Below the progress corner, above the characters and their bubbles. A
    // tall caption (several answer tiers) gives up room over the bubbles, never
    // the corner, unless it would not fit on screen at all.
    let below_corner = 2 * font::LINE_H + 8;
    let py = (c.h / 8).max(below_corner).min(ground_y - ph - 50).max(below_corner.min(c.h - ph)).max(4);
    panel(c, px, py, pw, ph);

    // Header: icon + status.
    let mut y = py + 3;
    let icon_c = cap.status.color();
    match cap.status {
        Status::Speaking => c.sprite(SPEAKER, &[('#', icon_c)], px + 6, y + 4, false),
        Status::Listening | Status::Confirm | Status::Silent => c.sprite(MIC, &[('#', icon_c)], px + 6, y + 3, false),
        Status::Passed => c.sprite(CHECK, &[('#', icon_c)], px + 6, y + 5, false),
        Status::Failed => c.sprite(CROSS, &[('#', icon_c)], px + 6, y + 4, false),
        Status::Thinking => {}
    }
    let mut label = cap.status.label(native).to_string();
    if matches!(cap.status, Status::Listening | Status::Thinking) {
        label.push_str(&".".repeat(1 + (time * 3.0) as usize % 3));
    }
    font::draw(c, px + 14, y, &label, icon_c);
    if !cap.tag.is_empty() {
        let tw = font::text_width(&cap.tag);
        if 14 + font::text_width(&label) + 12 + tw < pw {
            font::draw(c, px + pw - tw - 6, y, &cap.tag, hex(0x6e74b8));
        }
    }
    y += lh;
    if let Some(m) = &cap.listen {
        draw_meter(c, px + 6, y + 3, pw - 12, m, native, time);
        y += lh;
    }

    for line in &lines {
        let mut x = px + 6;
        for &i in line {
            let t = &toks[i];
            let tw = font::text_width(&t.text);
            if t.marked {
                c.rect(x - 1, y + 2, tw + 2, font::LINE_H - 3, hex(0x2a5a9a));
            }
            font::draw(c, x, y, &t.text, if t.marked { hex(0xffffff) } else { t.color });
            if t.color == TARGET || t.color == HIT || t.color == MISS {
                c.rect(x, y + font::ASCENT + 9, tw, 1, t.color);
            }
            x += tw + font::ADVANCE;
        }
        y += lh;
    }
    for (l, color) in &alt_lines {
        font::draw(c, px + 6, y, l, *color);
        y += lh;
    }
    for l in &meaning_lines {
        font::draw(c, px + 6, y, l, DIM);
        y += lh;
    }
    for (l, color) in &assist_lines {
        font::draw(c, px + 6, y, l, *color);
        y += lh;
    }
    for l in &heard_lines {
        font::draw(c, px + 6, y, l, hex(0xc9d3e8));
        y += lh;
    }
    for l in &advice_lines {
        font::draw(c, px + 6, y, l, ADVICE);
        y += lh;
    }
    for l in &footer_lines {
        font::draw(c, px + 6, y, l, hex(0x6e74b8));
        y += lh;
    }
}

/// 12-segment mic meter; then either "falando" or the thinking countdown bar.
fn draw_meter(c: &mut Canvas, x: i32, y: i32, w: i32, m: &Meter, native: Native, time: f32) {
    const SEGS: i32 = 12;
    // Speech RMS lives around 0.02–0.3: a square-root curve makes quiet voices visible.
    let lit = ((m.level.sqrt() * 2.2).clamp(0.0, 1.0) * SEGS as f32).round() as i32;
    for i in 0..SEGS {
        let col = if i >= lit {
            hex(0x1d2a5a)
        } else if i < 7 {
            hex(0x7dff9b)
        } else if i < 10 {
            hex(0xffd64a)
        } else {
            hex(0xff6b6b)
        };
        c.rect(x + i * 4, y + 1, 3, 5, col);
    }
    let tx = x + SEGS * 4 + 6;
    if m.speaking {
        let dots = ".".repeat(1 + (time * 3.0) as usize % 3);
        font::draw(c, tx, y - 3, &format!("{}{dots}", T::Speaking.get(native)), hex(0x7dff9b));
    } else {
        let bar_w = (w - (tx - x) - 30).max(10);
        let fill = if m.think_total > 0.0 { (bar_w as f32 * m.think_left / m.think_total).round() as i32 } else { 0 };
        c.rect(tx, y + 2, bar_w, 3, hex(0x1d2a5a));
        c.rect(tx, y + 2, fill, 3, hex(0x9be8ff));
        font::draw(c, tx + bar_w + 4, y - 3, &format!("{}s", m.think_left.ceil() as i32), hex(0x9be8ff));
    }
}

fn draw_summary(c: &mut Canvas, s: &SummaryPanel, time: f32) {
    let pw = (c.w - 16).min(320);
    let inner = pw - 22;
    let lh = font::LINE_H - 1;
    let mut rows: Vec<(Vec<String>, Rgba, Option<bool>, bool)> = Vec::new();
    for (i, l) in s.lines.iter().enumerate() {
        let active = s.active == Some(i);
        let text = format!("{} = {}", l.say, l.meaning);
        let color = if active {
            hex(0xffffff)
        } else if l.ok {
            INK
        } else {
            DIM
        };
        rows.push((font::wrap(&text, inner), color, Some(l.ok), active));
    }
    let max_rows = ((c.h - 40) / lh).max(3) as usize;
    let mut body_lines: usize = rows.iter().map(|r| r.0.len()).sum();
    while body_lines > max_rows && !rows.is_empty() {
        body_lines -= rows.remove(0).0.len(); // keep the most recent phrases
    }
    let ph = (body_lines as i32 + 3) * lh + 8;
    let (px, py) = ((c.w - pw) / 2, ((c.h - ph) / 2).max(4));
    panel(c, px, py, pw, ph);
    let mut y = py + 3;
    let title_w = font::text_width(&s.title);
    font::draw(c, px + (pw - title_w) / 2, y, &s.title, hex(0xffd64a));
    y += lh + 2;
    for (lines, color, ok, active) in rows {
        if active {
            let pulse = if (time * 4.0).sin() > 0.0 { hex(0x2a5a9a) } else { hex(0x1d2a5a) };
            c.rect(px + 3, y + 1, pw - 6, lines.len() as i32 * lh, pulse);
        }
        match ok {
            Some(true) => c.sprite(CHECK, &[('#', HIT)], px + 6, y + 5, false),
            Some(false) => c.sprite(CROSS, &[('#', MISS)], px + 6, y + 4, false),
            None => {}
        }
        for l in lines {
            font::draw(c, px + 16, y, &l, color);
            y += lh;
        }
    }
    font::draw(c, px + 6, py + ph - lh - 3, &s.footer, hex(0x9be8ff));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caption(feedback: Option<Vec<WordHit>>) -> Caption {
        Caption {
            segments: vec![
                Segment::Native("Para dizer que estou com fome, devo dizer:".into()),
                Segment::Target("I'm hungry".into()),
            ],
            breaks: Vec::new(),
            question: None,
            voiced: Vec::new(),
            say: "I'm hungry".into(),
            active: None,
            alts: Vec::new(),
            counted: None,
            meaning: "Estou com fome".into(),
            status: Status::Listening,
            feedback,
            heard: None,
            tip: None,
            respelling: None,
            situation: None,
            footer: String::new(),
            tag: "social · A1 · repita".into(),
            listen: None,
        }
    }

    #[test]
    fn target_words_are_highlighted_and_native_words_are_not() {
        let t = tokens(&caption(None));
        let hungry = t.iter().find(|t| t.text == "hungry").unwrap();
        let fome = t.iter().find(|t| t.text == "fome,").unwrap();
        assert_eq!(hungry.color, TARGET);
        assert_eq!(fome.color, INK);
    }

    #[test]
    fn feedback_colors_each_target_word_by_hit_or_miss() {
        let fb = vec![
            WordHit { word: "I'm".into(), hit: true, stand_in: None },
            WordHit { word: "hungry".into(), hit: false, stand_in: None },
        ];
        let t = tokens(&caption(Some(fb)));
        assert_eq!(t.iter().find(|t| t.text == "I'm").unwrap().color, HIT);
        assert_eq!(t.iter().find(|t| t.text == "hungry").unwrap().color, MISS);
    }

    #[test]
    fn segment_being_read_is_marked_and_others_dimmed() {
        let mut cap = caption(None);
        cap.active = Some(1);
        let t = tokens(&cap);
        assert!(t.iter().filter(|t| t.marked).all(|t| t.text == "I'm" || t.text == "hungry"));
        assert_eq!(t.iter().find(|t| t.text == "Para").unwrap().color, DIM);
    }

    #[test]
    fn layout_wraps_but_never_drops_words() {
        let t = tokens(&caption(None));
        let lines = layout(&t, 80);
        assert!(lines.len() > 2);
        assert_eq!(lines.iter().map(Vec::len).sum::<usize>(), t.len());
    }

    #[test]
    fn a_break_starts_a_new_line_even_when_the_words_fit() {
        let segments = vec![Segment::Target("So,".into()), Segment::Target("Sorry?".into())];
        let cap = Caption { segments, breaks: vec![1], ..caption(None) };
        assert_eq!(layout(&tokens(&cap), 280), vec![vec![0], vec![1]]);
        assert_eq!(layout(&tokens(&Caption { breaks: Vec::new(), ..cap }), 280), vec![vec![0, 1]]);
    }

    #[test]
    fn the_question_has_its_own_colour_and_the_answer_keeps_the_target_one() {
        let segments = vec![Segment::Target("Can you hear me?".into()), Segment::Target("I'm hungry".into())];
        let cap = Caption { segments, question: Some("Can you hear me?".into()), ..caption(None) };
        let t = tokens(&cap);
        assert!(t[..4].iter().all(|t| t.color == QUESTION), "{:?}", t.iter().map(|t| t.color).collect::<Vec<_>>());
        assert!(t[4..].iter().all(|t| t.color == TARGET));
    }

    #[test]
    fn cheat_sheet_shares_the_common_prefix() {
        let ch = Cheats::from_hotkeys((10.0, 10.0), &[("Ctrl+Alt+M", "praticar"), ("Ctrl+Alt+K", "painel")], "");
        assert_eq!(ch.prefix, "Ctrl+Alt +");
        assert_eq!(ch.rows, vec![("M".to_string(), "praticar".to_string()), ("K".to_string(), "painel".to_string())]);
        let mixed = Cheats::from_hotkeys((0.0, 0.0), &[("Ctrl+M", "a"), ("Alt+K", "b")], "");
        assert!(mixed.prefix.is_empty());
        assert_eq!(mixed.rows[1].0, "Alt+K");
    }

    #[test]
    fn cheat_sheet_opens_toward_the_screen_middle_and_stays_on_screen() {
        for anchor in [(310.0, 10.0), (10.0, 170.0)] {
            let hud = Hud {
                cheats: Some(Cheats::from_hotkeys(anchor, &[("Ctrl+Alt+M", "praticar")], "clique direito: pausar")),
                ..Default::default()
            };
            let mut c = Canvas::new(320, 180);
            hud.draw(&mut c, 180, 0.0, None);
            let total = c.opaque_in(0, 0, 320, 180);
            assert!(total > 0);
            let far = if anchor.0 > 160.0 { c.opaque_in(0, 0, 80, 180) } else { c.opaque_in(240, 0, 80, 180) };
            assert_eq!(far, 0, "opens from the orb's side, never across the whole screen");
        }
    }

    #[test]
    fn stats_corner_shows_goal_progress_combo_and_streak() {
        let stats =
            Stats { done: 3, goal: 10, combo: 0, label: "EN".into(), to_reward: 3, reward: Reward::Sun, streak: None };
        let mut hud = Hud { stats: Some(stats), ..Default::default() };
        let mut plain = Canvas::new(200, 60);
        hud.draw(&mut plain, 60, 0.0, None);
        hud.stats.as_mut().unwrap().combo = 4;
        let mut combo = Canvas::new(200, 60);
        hud.draw(&mut combo, 60, 0.0, None);
        assert!(plain.opaque_in(100, 0, 100, 40) > 0);
        assert!(combo.opaque_in(0, 0, 200, 60) > plain.opaque_in(0, 0, 200, 60), "combo adds 'x4'");
        hud.stats.as_mut().unwrap().streak = Some("3 dias".into());
        let mut streak = Canvas::new(200, 60);
        hud.draw(&mut streak, 60, 0.0, None);
        assert!(streak.opaque_in(0, 0, 200, 60) > combo.opaque_in(0, 0, 200, 60), "the streak adds '3 dias'");
    }

    /// #636: at its default corner the orb covered the end of the line ("EN · todos os temas · (").
    #[test]
    fn the_status_line_ends_before_the_orb_and_keeps_its_place_when_the_orb_is_away() {
        let stats = Stats {
            done: 0,
            goal: 10,
            combo: 3,
            label: "EN · todos os temas".into(),
            to_reward: 3,
            reward: Reward::Sun,
            streak: Some("3 dias".into()),
        };
        let hud = Hud { stats: Some(stats), ..Default::default() };
        let corner = |orb| {
            let mut c = Canvas::new(1920, 120);
            hud.draw(&mut c, 120, 0.0, orb);
            c
        };
        // The orb window in scene pixels: 3840x2400 (orb scale 4 over a scale-2 overlay) puts it
        // at (1864, 24) 44x44; a 1920x1200 screen at scale 1 puts a 44 px orb at (1852, 48).
        for (x, y, w, h) in [(1864, 24, 44, 44), (1852, 48, 44, 44), (1800, 0, 44, 44)] {
            let c = corner(Some((x, y, w, h)));
            assert_eq!(c.opaque_in(x, y, w, h), 0, "nothing of the line under the orb at ({x}, {y})");
            let all = corner(None);
            assert_eq!(
                c.opaque_in(0, 0, 1920, 120),
                all.opaque_in(0, 0, 1920, 120),
                "the whole line is still drawn beside the orb at ({x}, {y})"
            );
        }
        // An orb dragged away from the corner leaves the line where it always was.
        let away = corner(Some((900, 600, 44, 44)));
        let usual = corner(None);
        assert!((0..120).all(|y| (0..1920).all(|x| away.get(x, y) == usual.get(x, y))));
    }

    #[test]
    fn the_pips_fill_toward_the_reward_and_its_mark_shows() {
        let corner = |to_reward: u32, reward: Reward| {
            let stats = Stats { done: 3, goal: 10, combo: 0, label: "EN".into(), to_reward, reward, streak: None };
            let hud = Hud { stats: Some(stats), ..Default::default() };
            let mut c = Canvas::new(200, 60);
            hud.draw(&mut c, 60, 0.0, None);
            c
        };
        let count = |c: &Canvas, rgb: Rgba| {
            (0..60).flat_map(|y| (0..200).map(move |x| (x, y))).filter(|&(x, y)| c.get(x, y) == Some(rgb)).count()
        };
        let (yellow, orange) = (hex(0xffd64a), hex(0xff7a2a));
        let none = corner(3, Reward::Sun);
        let two = corner(1, Reward::Sun);
        assert_eq!(count(&two, yellow) - count(&none, yellow), 2 * 9, "two pips lit");
        let comet = corner(1, Reward::Comet);
        assert!(count(&comet, orange) >= 2 * 9 + 2, "lit in the comet's color, with its mark");
        assert!(count(&none, orange) == 0, "the sun's mark has no comet in it");
        for c in [&none, &two, &comet] {
            assert!(c.bytes().chunks(4).all(|p| p[3] == 0 || p[3] == 255), "1-bit alpha");
        }
    }

    #[test]
    fn other_answer_tiers_are_listed_under_the_cue_on_a_narrow_screen() {
        let alt_px = |alts: Vec<String>| {
            let hud = Hud { caption: Some(Caption { alts, ..caption(None) }), ..Default::default() };
            let mut c = Canvas::new(320, 180);
            hud.draw(&mut c, 170, 0.0, None);
            (0..180).flat_map(|y| (0..320).map(move |x| (x, y))).filter(|&(x, y)| c.get(x, y) == Some(ALT)).count()
        };
        assert_eq!(alt_px(Vec::new()), 0, "a single tier shows no extra lines");
        let alts = vec!["curta: Hungry!".to_string(), "polida: I'm actually quite hungry, could we eat?".to_string()];
        assert!(alts.iter().all(|a| font::supports(a)));
        assert!(alt_px(alts) > 0);
    }

    #[test]
    fn a_long_footer_wraps_inside_the_caption_instead_of_running_off_it() {
        // Seen cut at "para t" on a learner's Linux screen (#98).
        let footer = "Ctrl+Alt+Shift+M ou clique no orbe para tentar de novo · fecha em 25 s".to_string();
        assert!(font::text_width(&footer) > 300 - 12, "needs two lines in the widest caption");
        let cap = Caption { footer, status: Status::Silent, tag: String::new(), ..caption(None) };
        let hud = Hud { caption: Some(cap), ..Default::default() };
        let mut c = Canvas::new(320, 180);
        hud.draw(&mut c, 170, 0.0, None);
        let ink = Some(hex(0x6e74b8));
        let mut xs = Vec::new();
        for y in 0..180 {
            for x in 0..320 {
                if c.get(x, y) == ink {
                    xs.push(x);
                }
            }
        }
        assert!(!xs.is_empty(), "the footer is drawn");
        let (px, pw) = (10, 300);
        assert!(xs.iter().all(|&x| x < px + pw - 6), "the footer stays inside the panel");
    }

    #[test]
    fn the_word_heard_instead_and_the_tip_wrap_inside_the_caption() {
        // #102: a refused near miss says what was heard, then how to say it.
        let fb = vec![WordHit { word: "Eight,".into(), hit: false, stand_in: Some("eighty (80)".into()) }];
        let tip = "'Eight' acaba no 't', sem 'i' depois, senão vira 'eighty' (80). Pausa antes do 'please'.";
        for native in Native::ALL {
            let cap = Caption {
                status: Status::Failed,
                heard: Some("80 please.".into()),
                tip: Some(tip.into()),
                ..caption(Some(fb.clone()))
            };
            let said = T::HeardInstead.fill(native, &[&"eighty (80)", &"Eight"]);
            assert!(said.contains("\"eighty (80)\"") && said.contains("\"Eight\""), "{said}");
            assert!(font::text_width(&T::TipPrefix.fill(native, &[&tip])) > 300 - 12, "the tip needs two lines");
            let hud = Hud { caption: Some(cap), ..Default::default() };
            let mut c = Canvas::new(320, 240);
            hud.draw(&mut c, 230, 0.0, None);
            let mut xs = Vec::new();
            for y in 0..240 {
                for x in 0..320 {
                    if c.get(x, y) == Some(ADVICE) {
                        xs.push(x);
                    }
                }
            }
            assert!(!xs.is_empty(), "the advice is drawn");
            assert!(xs.iter().all(|&x| x < 10 + 300 - 6), "the advice stays inside the panel");
        }
    }

    #[test]
    fn a_tall_caption_never_covers_the_progress_corner() {
        let alts = vec!["curta: You're muted".to_string(), "polida: Sorry, I think you might be on mute".to_string()];
        let cap =
            Caption { alts, heard: Some("sorry you're on mute".into()), footer: "Ctrl+Alt+M".into(), ..caption(None) };
        let draw = |caption: Option<Caption>| {
            let label = "EN · trabalho".into();
            let stats =
                Some(Stats { done: 4, goal: 10, combo: 2, label, to_reward: 1, reward: Reward::Sun, streak: None });
            let hud = Hud { caption, stats, ..Default::default() };
            let mut c = Canvas::new(320, 180);
            hud.draw(&mut c, 170, 0.0, None);
            c
        };
        let (alone, both) = (draw(None), draw(Some(cap)));
        let corner = 2 * font::LINE_H + 6;
        for y in 0..corner {
            for x in 0..320 {
                assert_eq!(alone.get(x, y), both.get(x, y), "caption drawn over the progress corner at {x},{y}");
            }
        }
    }

    #[test]
    fn the_option_that_counted_is_drawn_in_the_pass_color() {
        let green = |counted: Option<usize>| {
            let alts = vec!["curta: Hungry!".to_string(), "polida: I'm actually quite hungry".to_string()];
            let cap = Caption { alts, counted, status: Status::Passed, ..caption(None) };
            let hud = Hud { caption: Some(cap), ..Default::default() };
            let mut c = Canvas::new(320, 180);
            hud.draw(&mut c, 170, 0.0, None);
            let pass = Status::Passed.color();
            (0..180).flat_map(|y| (0..320).map(move |x| (x, y))).filter(|&(x, y)| c.get(x, y) == Some(pass)).count()
        };
        assert!(green(Some(1)) > green(None) + 50, "the polished line lights up");
    }

    #[test]
    fn caption_and_summary_draw_within_a_small_canvas() {
        let mut hud = Hud { caption: Some(caption(None)), ..Default::default() };
        hud.summary = Some(SummaryPanel {
            title: "RESUMO DE HOJE".into(),
            lines: (0..40)
                .map(|i| SummaryLine { say: format!("phrase {i}"), meaning: "x".into(), ok: i % 2 == 0 })
                .collect(),
            active: Some(39),
            footer: "40 frases".into(),
        });
        let mut c = Canvas::new(200, 120);
        hud.draw(&mut c, 120, 0.0, None);
        assert!(c.opaque_in(0, 0, 200, 120) > 500);
    }

    /// Height of the caption panel drawn on a 320-wide screen `screen` tall;
    /// fails when the panel runs off it.
    fn panel_height(cap: &Caption, screen: i32) -> i32 {
        let mut c = Canvas::new(320, screen);
        draw_caption(&mut c, cap, Native::PtBr, screen - 20, 0.0);
        let rows: Vec<i32> = (0..c.h).filter(|&y| c.get(10, y) == Some(BORDER)).collect();
        let (top, bottom) = (rows[0] - 1, rows[rows.len() - 1] + 1);
        assert_eq!(c.get(20, bottom), Some(BORDER), "the panel runs off the screen: {:?}", cap.say);
        bottom - top + 1
    }

    /// The help card of `p`, as tall as it gets: a question, the mic open.
    fn help_card(p: &crate::learn::deck::Phrase) -> Caption {
        let mut cap = caption(None);
        cap.segments = p.ask.iter().chain([&p.say]).map(|t| Segment::Target(t.clone())).collect();
        cap.breaks = vec![1];
        cap.say = p.say.clone();
        cap.meaning = p.meaning.clone();
        cap.respelling = p.respelling.clone();
        cap.situation = p.situation.clone();
        cap.tip = p.tip.clone();
        let assist = T::FooterAssist.fill(Native::PtBr, &[&"Ctrl+Alt+H"]);
        cap.footer = format!("{} · {assist}", T::FooterDone.fill(Native::PtBr, &[&"Ctrl+Alt+M"]));
        cap.listen = Some(Meter { level: 0.1, speaking: false, think_left: 6.0, think_total: 6.0 });
        cap
    }

    /// A pronunciation as long as one gets: each word a fifth longer.
    fn long_respelling(say: &str) -> String {
        let longer = |w: &str| format!("{w}{}", w.chars().take(w.chars().count() / 5).collect::<String>());
        say.split_whitespace().map(longer).collect::<Vec<_>>().join(" ").to_lowercase()
    }

    #[test]
    fn the_help_card_fits_the_smallest_window_and_shows_everything_on_a_screen() {
        use crate::learn::deck::Deck;
        let (mut entries, mut without_situation, mut without_tip) = (0, 0, 0);
        for (lang, native) in [("en", Native::PtBr), ("es", Native::PtBr), ("nl", Native::PtBr), ("pt-BR", Native::En)]
        {
            for mut p in Deck::builtin_for(lang, native).unwrap().with_learner_name("Alexandre").phrases {
                // Every phrase carries one (#665); one still to write is as long as they get.
                p.respelling = p.respelling.or_else(|| Some(long_respelling(&p.say)));
                let mut cap = help_card(&p);
                let (small, full) = (panel_height(&cap, 180), panel_height(&cap, 900));
                assert!(full <= 270, "a 1080p overlay shows it all: {full} {:?}", p.say);
                entries += 1;
                without_situation += usize::from(small < full);
                cap.situation = None;
                without_tip += usize::from(panel_height(&cap, 180) < panel_height(&cap, 900));
            }
        }
        println!(
            "at 320x180, of {entries} help cards {without_situation} leave the situation out, {without_tip} the tip"
        );
        // How it sounds takes a line or two on every card (#666): the situation,
        // which the lesson already told, gives way on a few more, the tip on almost none.
        assert!(without_situation * 25 < entries, "{without_situation} of {entries} lose the situation at 320x180");
        assert!(without_tip * 200 < entries, "{without_tip} of {entries} lose the tip at 320x180");
    }

    /// The longest built-in phrase's pronunciation (#666): whole, wrapped,
    /// inside the card, in the smallest window too.
    #[test]
    fn the_help_card_shows_the_longest_pronunciation_whole() {
        use crate::learn::deck::Deck;
        let deck = Deck::builtin("en").unwrap();
        let mut p = deck.phrases.iter().max_by_key(|p| p.say.split_whitespace().count()).unwrap().clone();
        assert!(p.say.split_whitespace().count() >= 13, "{:?}", p.say);
        p.respelling = Some(long_respelling(&p.say));
        p.situation = None; // the one line a small window gives up
        let mut without = help_card(&p);
        without.respelling = None;
        let line = font::LINE_H - 1;
        let text = T::Respelling.fill(Native::PtBr, &[p.respelling.as_ref().unwrap()]);
        let lines = font::wrap(&text, 300 - 12);
        assert!(lines.len() > 1, "it wraps: {text}");
        assert_eq!(lines.join(" "), text, "nothing is cut");
        for screen in [180, 900] {
            let grown = panel_height(&help_card(&p), screen) - panel_height(&without, screen);
            assert_eq!(grown, lines.len() as i32 * line, "{screen}: every line is in the card");
        }
    }

    #[test]
    fn a_caption_without_a_help_card_has_no_empty_line() {
        let plain = panel_height(&caption(None), 900);
        let mut cap = caption(None);
        cap.respelling = Some("ai em hângri".into());
        let line = font::LINE_H - 1;
        assert_eq!(panel_height(&cap, 900), plain + line);
        cap.situation = Some("Na hora do almoço.".into());
        assert_eq!(panel_height(&cap, 900), plain + 2 * line);
    }
}
