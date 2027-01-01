// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Draws every screen, and records where each control is.
use crate::advice::{self, GOALS};
use crate::app::*;
use crate::font::{self, Face};
use crate::inject::Inside;
use crate::model::*;
use crate::overlay::Plan;
use crate::paint::{Canvas, LOGO, Rect};
use crate::steam::Steam;
use crate::update::{OWN, Update};

/// The colours of the app window.
struct Inks {
    back: u32,
    text: u32,
    strong: u32,
    soft: u32,
    muted: u32,
    line: u32,
    outline: u32,
    edge: u32,
    calm: u32,
    lit: u32,
    hot: u32,
    off: u32,
    popup: u32,
    hover: u32,
    faint: u32,
}

const DARK: Inks = Inks {
    back: 0x151617, text: 0xeeeeee, strong: 0xffffff, soft: 0xb3b3b3, muted: 0xa3a5a7, line: 0x2a2c2e,
    outline: 0x3a3c3e, edge: 0x4a4d50, calm: 0x686b6e, lit: 0xf4f4f4, hot: CORAL, off: 0x74777a,
    popup: 0x1e2022, hover: 0x2a2c2e, faint: 0x6b6e71,
};
const LIGHT: Inks = Inks {
    back: 0xf5f5f3, text: 0x1b1c1d, strong: 0x000000, soft: 0x4d5053, muted: 0x5b5e61, line: 0xdddedd,
    outline: 0xbfc1c3, edge: 0x9b9ea1, calm: 0x94979a, lit: 0x1b1c1d, hot: 0xb0413d, off: 0x85888b,
    popup: 0xffffff, hover: 0xececea, faint: 0x9a9da0,
};

pub fn back(app: &App) -> u32 {
    if app.light() { LIGHT.back } else { DARK.back }
}

/// The landscape behind the overlay in previews.
pub fn scene(c: &mut Canvas, r: Rect) {
    let k = c.scale;
    c.fill(r, 0x5f7683);
    let px = |x: f32, y: f32| ((r.x + x * r.w / 400.0) * k, (r.y + y * r.h / 150.0) * k);
    let bounds = [r.x * k, r.y * k, r.right() * k, r.bottom() * k];
    let mut s = c.shape(bounds);
    let far = [(0.0, 80.0), (70.0, 48.0), (125.0, 74.0), (200.0, 36.0), (275.0, 76.0), (335.0, 54.0), (400.0, 80.0), (400.0, 150.0), (0.0, 150.0)];
    for (i, (x, y)) in far.into_iter().enumerate() {
        let (x, y) = px(x, y);
        if i == 0 { s.move_to(x, y) } else { s.line_to(x, y) }
    }
    c.finish(s, 0x50656f);
    let mut s = c.shape(bounds);
    let (x, y) = px(0.0, 104.0);
    s.move_to(x, y);
    for q in [(110.0, 84.0, 220.0, 94.0), (320.0, 84.0, 400.0, 98.0)] {
        let ((cx, cy), (x, y)) = (px(q.0, q.1), px(q.2, q.3));
        s.curve_to(cx, cy, x, y);
    }
    for (x, y) in [px(400.0, 150.0), px(0.0, 150.0)] {
        s.line_to(x, y);
    }
    c.finish(s, 0x354841);
}

const S: f32 = 13.0;
const TITLE: f32 = 38.0;
const TOP: f32 = 74.0;
const LEFT: f32 = 20.0;
const RIGHT: f32 = WIDTH - 20.0;
const WIDE: f32 = RIGHT - LEFT;
const BUTTON: f32 = 32.0;
const MENU_ROW: f32 = 44.0;

struct View<'a> {
    c: &'a mut Canvas,
    app: &'a App,
    ink: &'static Inks,
    f: Frame,
    clip: Rect,
    /// Bottom of the body, where the buttons sit.
    end: f32,
}

/// Draws the whole window and returns what is where.
pub fn draw(app: &App, c: &mut Canvas) -> Frame {
    let (w, h) = (c.w as f32 / c.scale, c.h as f32 / c.scale);
    let ink = if app.light() { &LIGHT } else { &DARK };
    let body = Rect::new(0.0, TOP, w, (h - TOP).max(0.0));
    let body_h = (HEIGHT - TOP).max(body.h);
    let f = Frame { body, body_h, ..Frame::default() };
    let mut v = View { c, app, ink, f, clip: Rect::new(0.0, 0.0, w, h), end: TOP - app.scroll + body_h - 14.0 };
    v.title();
    v.clip_to(body);
    let y = TOP - app.scroll + 16.0;
    match app.screen {
        Screen::Live => v.live(y),
        Screen::Report => v.report(y),
        Screen::Stutters => v.stutters(y),
        Screen::Details => v.details(y),
        Screen::Suggestions => v.suggestions(y),
        Screen::Changes => v.changes(y),
        Screen::Errors => v.errors(y),
        Screen::Expected => v.expected(y),
        Screen::Sessions => v.sessions(y),
        Screen::Overlay => v.overlay(y),
        Screen::Whole => v.whole(y),
        Screen::Settings => v.settings(y),
        Screen::Ignored => v.ignored(y),
        _ => v.editor(y),
    }
    v.clip_to(Rect::new(0.0, 0.0, w, h));
    if body_h > body.h + 1.0 {
        let size = body.h * body.h / body_h;
        let at = body.y + app.scroll / body_h * body.h;
        v.c.round(Rect::new(w - 5.0, at, 3.0, size), 1.5, ink.edge, 255);
    }
    if let Some(menu) = app.menu {
        v.popup(menu, h);
    }
    v.f
}

impl View<'_> {
    fn clip_to(&mut self, r: Rect) {
        self.clip = r;
        self.c.clip(Some(r));
    }

    /// Records a control and draws its focus outline. Returns whether the pointer is on it.
    fn hit(&mut self, act: Act, r: Rect) -> bool {
        self.put(act, r, true)
    }

    fn put(&mut self, act: Act, r: Rect, stop: bool) -> bool {
        self.f.hits.push(Hit { act, r, clip: self.clip, stop });
        if self.app.outline && self.app.focus == Some(act) {
            self.c.frame(r.grow(2.0), 4.0, 2.0, self.ink.text);
        }
        self.app.hover == Some(act) && self.app.press.is_none_or(|p| p == act)
    }

    fn say(&mut self, x: f32, mid: f32, s: &str, ink: u32) -> f32 {
        self.c.text(Face::Text, S, x, mid, s, ink)
    }
    fn say_right(&mut self, right: f32, mid: f32, s: &str, ink: u32) {
        self.c.text_right(Face::Text, S, right, mid, s, ink);
    }
    fn big(&mut self, size: f32, x: f32, mid: f32, s: &str) {
        self.c.text(Face::Dots, size, x, mid, s, self.ink.text);
    }
    fn rule(&mut self, y: f32) {
        self.c.rule(LEFT, y, WIDE, 1.0, self.ink.line);
    }

    /// A word that can be clicked. Returns where it ends.
    fn word(&mut self, act: Act, x: f32, mid: f32, s: &str, ink: u32) -> f32 {
        let w = font::width(Face::Text, S, s);
        let hot = self.hit(act, Rect::new(x - 4.0, mid - 15.0, w + 8.0, 30.0));
        self.say(x, mid, s, if hot { self.ink.strong } else { ink });
        x + w
    }

    fn button(&mut self, act: Act, s: &str) -> f32 {
        self.button_at(LEFT, 15.0, act, s)
    }

    /// Returns where the button ends.
    fn button_at(&mut self, x: f32, pad: f32, act: Act, s: &str) -> f32 {
        let r = Rect::new(x, self.end - BUTTON, font::width(Face::Text, S, s) + 2.0 * pad, BUTTON);
        let hot = self.hit(act, r);
        self.c.frame(r, 4.0, 1.0, if hot { self.ink.calm } else { self.ink.outline });
        self.say(x + pad, r.mid(), s, if hot { self.ink.strong } else { self.ink.text });
        r.right()
    }

    /// The button that starts or stops a recording. It is filled, so that it stands out from the rest.
    fn record(&mut self) {
        let (ink, on) = (self.ink, self.app.live.recording);
        let s = if on { "Stop recording" } else { "Start recording" };
        let r = Rect::new(LEFT, self.end - BUTTON, font::width(Face::Text, S, s) + 48.0, BUTTON);
        let hot = self.hit(Act::Record, r);
        self.c.round(r, 4.0, if on { ink.hot } else { ink.lit }, if hot { 220 } else { 255 });
        let x = r.x + 15.0;
        if on {
            self.c.round(Rect::new(x, r.mid() - 4.5, 9.0, 9.0), 1.5, ink.back, 255);
        } else {
            self.c.circle(x + 4.5, r.mid(), 4.5, ink.back);
        }
        self.say(x + 18.0, r.mid(), s, ink.back);
    }

    /// A dotted arrow that points right, or down when what it belongs to is open.
    fn arrow(&mut self, x: f32, mid: f32, open: bool, ink: u32) {
        for i in 0..5 {
            let (along, across) = ((i as f32 - 2.0) * 2.6, (1.0 - (i as f32 - 2.0).abs()) * 2.6);
            let (dx, dy) = if open { (along, across) } else { (across, along) };
            self.c.circle(x + dx, mid + dy, 1.3, ink);
        }
    }

    /// A large dot when chosen, and a small one when not.
    fn mark(&mut self, x: f32, y: f32, on: bool) {
        self.c.circle(x, y, if on { 5.0 } else { 2.0 }, if on { self.ink.lit } else { self.ink.off });
    }

    /// The switch itself. `right` is its right edge.
    fn switch(&mut self, right: f32, mid: f32, on: bool) {
        let (a, b) = (right - 23.0, right - 7.0);
        let (big, small) = if on { (b, a) } else { (a, b) };
        self.c.circle(small, mid, 2.0, self.ink.off);
        self.c.circle(big, mid, 5.0, if on { self.ink.lit } else { self.ink.muted });
    }

    fn title(&mut self) {
        let ink = self.ink;
        for (y, row) in LOGO.iter().enumerate() {
            for x in (0..13).filter(|x| row >> x & 1 == 1) {
                let at = |v: f32| v * 5.0 * 20.0 / 64.0;
                self.c.circle(24.0 + at(x as f32 - 6.0), TITLE / 2.0 + at(y as f32 - 3.5), 0.85, ink.lit);
            }
        }
        self.say(42.0, TITLE / 2.0, "Cal - PerfDiag", ink.text);
        let w = self.clip.w;
        for (act, x) in [(Act::Minimise, w - 84.0), (Act::Close, w - 42.0)] {
            let r = Rect::new(x, 0.0, 42.0, TITLE);
            let hot = self.put(act, r, false);
            if hot {
                self.c.fill(r, ink.hover);
            }
            let (cx, cy, k) = (x + 21.0, TITLE / 2.0, if hot { ink.strong } else { ink.soft });
            if act == Act::Close {
                self.c.line(&[(cx - 4.5, cy - 4.5), (cx + 4.5, cy + 4.5)], 1.0, k);
                self.c.line(&[(cx + 4.5, cy - 4.5), (cx - 4.5, cy + 4.5)], 1.0, k);
            } else {
                self.c.rule(cx - 5.0, cy, 10.0, 1.0, k);
            }
        }
        let tabs = [("Live", Screen::Live), ("Report", Screen::Report), ("Overlay", Screen::Overlay), ("Settings", Screen::Settings)];
        self.c.rule(0.0, TOP - 1.0, w, 1.0, ink.line);
        self.tabs(TITLE, 36.0, LEFT, &tabs, self.app.screen.tab());
    }

    fn tabs(&mut self, y: f32, h: f32, mut x: f32, tabs: &[(&str, Screen)], now: Screen) {
        for (name, to) in tabs {
            let w = font::width(Face::Text, S, name);
            let hot = self.hit(Act::Go(*to), Rect::new(x - 4.0, y + 3.0, w + 8.0, h - 6.0));
            let on = now == *to;
            let ink = if hot { self.ink.strong } else if on { self.ink.text } else { self.ink.muted };
            self.say(x, y + h / 2.0, name, ink);
            if on {
                self.c.rule(x, y + h - 2.0, w, 2.0, self.ink.text);
            }
            x += w + 22.0;
        }
    }

    /// A menu's closed state: a line of text with a dotted arrow.
    fn menu(&mut self, menu: Menu, r: Rect, now: &str) {
        let open = self.app.menu == Some(menu);
        let hot = self.hit(Act::Open(menu), r);
        self.c.text_fit(S, r.x, r.mid(), r.w - 30.0, now, if hot { self.ink.strong } else { self.ink.text });
        for (x, y) in [(3.0, 3.0), (6.0, 6.0), (9.0, 9.0), (12.0, 6.0), (15.0, 3.0)] {
            let y = if open { 12.0 - y } else { y };
            self.c.circle(r.right() - 18.0 + x, r.mid() - 6.0 + y, 1.5, self.ink.text);
        }
        self.c.rule(r.x, r.bottom() - 1.0, r.w, 1.0, if open { self.ink.text } else { self.ink.edge });
    }

    /// A line of dots with a spike for a handle.
    fn slider(&mut self, slide: Slide, r: Rect) {
        self.hit(Act::Set(slide), r);
        let (min, max) = slide.range();
        let now = (self.app.slide(slide) - min) as f32 / (max - min) as f32;
        let (at, step) = ((now * 30.0).round() as i32, (r.w - 22.0) / 30.0);
        let k = (step / 8.0).min(1.0);
        for i in 0..=30 {
            let tall = 3 - (i - at).abs().min(2);
            for y in 0..tall {
                let lit = i <= at || tall > 1;
                let (size, ink) = if lit { (2.7, self.ink.lit) } else { (1.5, self.ink.edge) };
                self.c.circle(r.x + 11.0 + i as f32 * step, r.y + 24.0 - (y * 8) as f32, size * k, ink);
            }
        }
    }

    fn slide_row(&mut self, x: f32, right: f32, y: f32, name: &str, slide: Slide, unit: &str) {
        let mid = y + 18.0;
        self.say(x, mid, name, self.ink.muted);
        self.slider(slide, Rect::new(x + 98.0, y + 3.0, right - x - 98.0 - 52.0, 30.0));
        let value = format!("{}{unit}", self.app.slide(slide));
        self.say_right(right, mid, &value, self.ink.text);
    }

    fn live(&mut self, y: f32) {
        let (ink, live) = (self.ink, &self.app.live);
        if live.game.is_empty() {
            if !live.attaching.is_empty() {
                self.c.text_fit(S, LEFT, y + 9.5, WIDE, &format!("Attaching to {}", live.attaching), ink.text);
                let done = 40 * live.looks as usize / LOOKS as usize;
                for i in 0..40 {
                    let (size, shade) = if i < done { (3.2, ink.lit) } else { (1.5, ink.edge) };
                    self.c.circle(LEFT + 4.0 + i as f32 * (WIDE - 8.0) / 39.0, y + 38.0, size, shade);
                }
                let note = if live.front { "Checking that it draws steadily. This takes two seconds." } else { "Paused. Go back to the game to finish." };
                self.say(LEFT, y + 66.0, note, ink.muted);
                return;
            }
            if let (None, Some(i)) = (live.problem, self.app.skipped()) {
                self.c.text_fit(S, LEFT, y + 9.5, WIDE, &format!("Skipping {}", live.skipped), ink.text);
                self.say(LEFT, y + 34.0, "It was marked as not a game, so it is not measured.", ink.muted);
                self.button(Act::Unignore(i), "This is a game");
                return;
            }
            let (title, note) = match live.problem {
                None => ("Waiting for a game", "Start one and it will show up here.".into()),
                Some(Problem::NeedsAdmin) => {
                    self.button(Act::Allow, "Restart as admin");
                    ("Admin rights needed", "Windows only shares frame times with an admin.".into())
                }
                Some(Problem::Failed(e)) => ("Frame timing did not start", format!("Windows gave error {e}. Try restarting the PC."))
            };
            self.say(LEFT, y + 9.5, title, ink.text);
            self.say(LEFT, y + 34.0, &note, ink.muted);
            if live.problem.is_none() && !self.app.entries.is_empty() {
                self.button(Act::Go(Screen::Expected), "Expected performance");
            }
            return;
        }
        self.c.text_fit(S, LEFT, y + 9.5, 230.0, &live.game, ink.text);
        if live.recording {
            let state = format!("Recording, {}", clock(live.seconds));
            self.say_right(RIGHT, y + 9.5, &state, ink.text);
            self.c.circle(RIGHT - font::width(Face::Text, S, &state) - 12.0, y + 9.5, 4.0, ink.hot);
        } else {
            self.say_right(RIGHT, y + 9.5, "Not recording", ink.muted);
        }
        if self.app.alone() {
            let note = match self.app.inside {
                Inside::Ready if !self.app.hooked() => "Overlay hidden by this game. See what can be done",
                Inside::Ready | Inside::Loading => "Loading the overlay into this game",
                Inside::Drawing => "The overlay is drawn inside this game",
                _ => "Overlay hidden. Set the game to borderless",
            };
            let x = self.word(Act::Go(Screen::Whole), LEFT, y + 32.0, note, ink.muted);
            self.arrow(x + 12.0, y + 32.0, false, ink.muted);
        } else if live.loading {
            self.say(LEFT, y + 32.0, "Loading, so stutters are not counted.", ink.muted);
        } else {
            self.c.text_fit(S, LEFT, y + 32.0, WIDE, &live.origin, ink.muted);
        }
        let fps = &live.values[0];
        self.big(104.0, LEFT, y + 88.0, fps);
        self.say(LEFT + 12.0 + font::width(Face::Dots, 104.0, fps), y + 116.0, "FPS", ink.muted);
        self.graph(Rect::new(LEFT, y + 156.0, WIDE - 52.0, 76.0));
        self.c.text(Face::Text, 12.0, LEFT, y + 250.0, "Frame time, last 30 seconds", ink.muted);
        for (i, [name, value, note]) in live.rows.iter().enumerate() {
            let y = y + 268.0 + i as f32 * 33.0;
            self.rule(y);
            self.say(LEFT, y + 16.5, name, ink.muted);
            self.say(LEFT + 130.0, y + 16.5, value, ink.text);
            self.say_right(RIGHT, y + 16.5, note, ink.muted);
        }
        let last = "Not a game";
        let x = RIGHT - font::width(Face::Text, S, last);
        self.record();
        self.word(Act::NotGame, x, self.end - BUTTON / 2.0, last, ink.muted);
    }

    /// Lines across a graph of frame times, with a scale in milliseconds beside them. `more` says
    /// that some frames took longer than the top.
    fn scale(&mut self, r: Rect, top: f32, more: bool) {
        for part in [0.0, 0.5, 1.0] {
            let y = r.bottom() - part * r.h;
            let plus = if more && part == 1.0 { "+" } else { "" };
            self.c.rule(r.x, y, r.w, 1.0, self.ink.line);
            self.c.text_right(Face::Text, 12.0, RIGHT, y, &format!("{}{plus} ms", top * part), self.ink.muted);
        }
    }

    /// The live frame times as a line. New ones come in on the right.
    fn graph(&mut self, r: Rect) {
        let (ink, list) = (self.ink, &self.app.live.history);
        let top = graph_top(list);
        self.scale(r, top, false);
        let step = r.w / (HISTORY - 1) as f32;
        let first = r.right() - list.len().saturating_sub(1) as f32 * step;
        let points: Vec<_> =
            list.iter().enumerate().map(|(i, ms)| (first + i as f32 * step, r.bottom() - ms / top * r.h)).collect();
        if points.len() > 1 {
            self.c.line(&points, 1.4, ink.lit);
        }
    }

    /// The frame times of a whole report as a line, with a spike that can be clicked for each stutter.
    fn timeline(&mut self, r: Rect, s: &Session) {
        let (ink, picked) = (self.ink, self.app.picked);
        let (top, more) = report_top(&s.frame_ms);
        self.scale(r, top, more);
        let place = |i: usize| r.x + i as f32 / (SAMPLES - 1) as f32 * r.w;
        let points: Vec<_> =
            s.frame_ms.iter().enumerate().map(|(i, ms)| (place(i), r.bottom() - (ms / top).min(1.0) * r.h)).collect();
        self.c.line(&points, 1.2, ink.calm);
        let fits = |c: Cause| self.app.why.is_none_or(|w| w == c);
        let spike = |at: usize| &points[at.saturating_sub(1)..(at + 2).min(points.len())];
        for e in s.stutters.iter().filter(|e| fits(e.cause)) {
            self.c.line(spike(e.at), 1.4, ink.text);
        }
        if let Some(e) = s.stutters.get(picked) {
            self.c.line(spike(e.at), 1.8, ink.hot);
        }
        // Many stutters can be close together, so each stretch stands for the chosen or the worst one.
        for x in 0..60 {
            let here = s.stutters.iter().enumerate().filter(|(_, e)| e.at / 10 == x);
            if let Some((i, e)) = here.max_by_key(|&(i, e)| (i == picked, fits(e.cause), e.ms)) {
                let spot = Rect::new((place(e.at) - 9.0).max(0.0), r.y, 18.0, r.h);
                // On the report it only opens the page, as the line below the graph does too.
                self.put(Act::Mark(i as u16), spot, i == picked && self.app.screen != Screen::Report);
            }
        }
        let y = r.bottom() + 19.0;
        let hint = if s.loading > 0 { format!("Frame time, without {} of loading", clock(s.loading)) } else { "Frame time".into() };
        self.c.text(Face::Text, 12.0, r.x, y, "0:00", ink.muted);
        self.c.text(Face::Text, 12.0, r.x + (r.w - font::width(Face::Text, 12.0, &hint)) / 2.0, y, &hint, ink.muted);
        self.c.text_right(Face::Text, 12.0, r.right(), y, &clock(s.seconds), ink.muted);
    }

    fn report(&mut self, y: f32) {
        let ink = self.ink;
        let Some(s) = &self.app.report else {
            self.say(LEFT, y + 9.5, "No sessions yet", ink.text);
            self.say(LEFT, y + 34.0, "Play a game with this open to get a report.", ink.muted);
            return;
        };
        let r = Rect::new(LEFT, y, WIDE, 30.0);
        let hot = self.hit(Act::Go(Screen::Sessions), r);
        let all = "All reports";
        let wide = font::width(Face::Text, S, all) + 20.0;
        self.c.text_fit(S, LEFT, r.mid(), WIDE - wide - 14.0, &s.title, if hot { ink.strong } else { ink.text });
        self.say(RIGHT - wide, r.mid(), all, if hot { ink.strong } else { ink.muted });
        self.arrow(RIGHT - 5.0, r.mid(), false, ink.text);
        self.c.rule(LEFT, y + 29.0, WIDE, 1.0, ink.edge);

        self.big(72.0, LEFT, y + 81.0, &s.average.to_string());
        self.say(LEFT, y + 129.5, "Average FPS", ink.muted);
        self.boost(y + 55.0, LEFT + font::width(Face::Dots, 72.0, &s.average.to_string()) + 14.0, &s.boost);
        let mut right = RIGHT;
        for (n, name) in [(s.stutters.len() as u32, "Stutters"), (s.low01, "0.1% low"), (s.low, "1% low")] {
            let x = right - font::width(Face::Text, S, name);
            self.big(26.0, x, y + 105.0, &n.to_string());
            self.say(x, y + 129.5, name, ink.muted);
            right = x - 28.0;
        }

        self.timeline(Rect::new(LEFT, y + 164.0, WIDE - 60.0, 70.0), s);

        // Each line gives its answer at once, and opens the page with the rest.
        let found = s.found();
        let stutters = found.first().map_or("None".into(), |(cause, n)| format!("{}, {n} of {}", cause.name(), s.stutters.len()));
        let some = |n: usize, what: &str| if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") };
        let suggestions = match advice::suggest(s, self.app.opts.goal).len() {
            0 => "Nothing to change".into(),
            n => format!("{} to try", some(n, "setting")),
        };
        let errors = match &s.errors {
            None => "Not searched".into(),
            Some(e) if e.is_empty() => "None found".into(),
            Some(e) => format!("{} in its logs", some(e.len(), "error")),
        };
        let menu = [
            ("Stutters", stutters, Screen::Stutters),
            ("Suggestions", suggestions, Screen::Suggestions),
            ("Changes", self.app.past.headline.into(), Screen::Changes),
            ("Errors", errors, Screen::Errors),
            ("Details", "CPU, GPU and memory".into(), Screen::Details),
        ];
        let mut row = y + 276.0;
        for (name, answer, to) in menu {
            let r = Rect::new(LEFT, row, WIDE, MENU_ROW);
            self.rule(row);
            let hot = self.hit(Act::Go(to), r);
            self.say(LEFT, r.mid(), name, if hot { ink.strong } else { ink.text });
            self.say_right(RIGHT - 18.0, r.mid(), &answer, if hot { ink.strong } else { ink.muted });
            self.arrow(RIGHT - 5.0, r.mid(), false, if hot { ink.strong } else { ink.soft });
            row += MENU_ROW;
        }
        self.rule(row);
        let text = match self.app.exported {
            None => "Export this report",
            Some(true) => "Exported",
            Some(false) => "Could not export here",
        };
        self.button(Act::Export, text);
    }

    /// Where the game stuttered, and what was likely behind each time.
    fn stutters(&mut self, y: f32) {
        let ink = self.ink;
        let x = self.back(y);
        let x = self.say(x + 12.0, y + 15.0, "Stutters", ink.text);
        let Some(s) = &self.app.report else { return };
        self.c.text_fit(S, x + 16.0, y + 15.0, RIGHT - x - 16.0, &s.title, ink.muted);
        self.timeline(Rect::new(LEFT, y + 50.0, WIDE - 60.0, 110.0), s);
        let y = y + 206.0;
        let Some(e) = s.stutters.get(self.app.picked) else {
            self.rule(y);
            self.say(LEFT, y + 24.0, "No stutters in this session.", ink.text);
            return;
        };
        self.say(LEFT, y + 10.0, &format!("{} ms frame", e.ms), ink.hot);
        self.say_right(RIGHT, y + 10.0, &format!("at {}", clock(e.second)), ink.muted);
        self.c.text_fit(S, LEFT, y + 33.0, WIDE, &e.note, ink.text);
        self.c.text_fit(S, LEFT, y + 52.0, WIDE, &e.tip, ink.muted);

        self.say(LEFT, y + 92.0, "Likely causes", ink.muted);
        let mut row = y + 110.0;
        for (cause, count) in s.found().into_iter().take(5) {
            let r = Rect::new(LEFT, row, WIDE, 34.0);
            let hot = self.hit(Act::Why(cause), r);
            let on = self.app.why.is_none_or(|w| w == cause);
            let shade = if hot { ink.strong } else if on { ink.text } else { ink.muted };
            self.rule(row);
            self.say(LEFT, r.mid(), cause.name(), shade);
            self.say_right(RIGHT, r.mid(), &count.to_string(), shade);
            row += 34.0;
        }
        self.rule(row);
        self.say(LEFT, self.end - 8.0, "Click a line in the graph, or a cause, to see what happened.", ink.muted);
    }

    /// The way back to the report. Returns where the word ends.
    fn back(&mut self, y: f32) -> f32 {
        let w = font::width(Face::Text, S, "Back");
        // The Report tab above does the same, so only that one takes part in the Tab order.
        let hot = self.put(Act::Go(Screen::Report), Rect::new(LEFT - 4.0, y, w + 8.0, 30.0), false);
        self.say(LEFT, y + 15.0, "Back", if hot { self.ink.strong } else { self.ink.muted })
    }

    /// The upscaler and the frame generation beside the average, which ends at `from`. They share a
    /// line when there is room for both.
    fn boost(&mut self, mid: f32, from: f32, boost: &[String; 2]) {
        let words: Vec<&str> = boost.iter().map(String::as_str).filter(|w| !w.is_empty()).collect();
        let (line, room) = (words.join(", "), RIGHT - from);
        let lines = if font::width(Face::Text, S, &line) <= room { vec![line.as_str()] } else { words };
        let first = mid - (lines.len() - 1) as f32 * 9.0;
        for (i, s) in lines.into_iter().enumerate() {
            let x = (RIGHT - font::width(Face::Text, S, s)).max(from);
            self.c.text_fit(S, x, first + i as f32 * 18.0, room, s, self.ink.muted);
        }
    }

    /// Past reports, gathered by game and folded away, so that a long list stays short.
    fn sessions(&mut self, y: f32) {
        let (ink, app) = (self.ink, self.app);
        let groups = app.groups();
        let mid = y + 15.0;
        let x = self.back(y);
        let x = self.say(x + 12.0, mid, "All reports", ink.text);
        let some = |n: usize, one: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") };
        let total = format!("{}, {}", some(app.entries.len(), "report"), some(groups.len(), "game"));
        self.say(x + 12.0, mid, &total, ink.muted);
        if !groups.is_empty() {
            let link = "Expected FPS";
            self.word(Act::Go(Screen::Expected), RIGHT - font::width(Face::Text, S, link), mid, link, ink.text);
        }

        let open = app.open.and_then(|g| groups.get(g)).map_or(0, |g| g.1.len());
        let rows = groups.len() + app.listed(open) + usize::from(app.listed(open) < open);
        let full = rows as f32 * PRESET_ROW;
        let list = Rect::new(LEFT, y + 40.0, WIDE, full.min(self.end - y - 40.0));
        let first = self.begin_list(list, full);
        let (mut at, right) = (first, RIGHT - 12.0);
        let mut row = || {
            at += PRESET_ROW;
            Rect::new(LEFT, at - PRESET_ROW, WIDE - 12.0, PRESET_ROW)
        };
        for (g, (game, own)) in groups.iter().enumerate() {
            let r = row();
            self.rule(r.y);
            let (alone, open) = (own.len() == 1, app.open == Some(g));
            let hot = self.hit(if alone { Act::Session(own[0] as u16) } else { Act::Group(g as u16) }, r);
            if alone {
                self.mark(LEFT + 7.0, r.mid(), own[0] == app.session);
            } else {
                self.arrow(LEFT + 7.0, r.mid(), open, ink.text);
            }
            self.c.text_fit(S, LEFT + 24.0, r.mid(), 160.0, game, if hot { ink.strong } else { ink.text });
            if !open {
                self.say(LEFT + 194.0, r.mid(), &app.entries[own[0]].when, ink.muted);
            }
            if !alone {
                self.say_right(right, r.mid(), &some(own.len(), "report"), ink.muted);
            }
            if !open {
                continue;
            }
            for &i in &own[..app.listed(own.len())] {
                let r = row();
                let hot = self.hit(Act::Session(i as u16), r);
                self.mark(LEFT + 31.0, r.mid(), i == app.session);
                let shade = if hot || i == app.session { ink.strong } else { ink.soft };
                self.say(LEFT + 48.0, r.mid(), &app.entries[i].when, shade);
            }
            let more = own.len() - app.listed(own.len());
            if more > 0 {
                let r = row();
                let hot = self.hit(Act::More, r);
                self.say(LEFT + 48.0, r.mid(), &format!("Show {more} older"), if hot { ink.strong } else { ink.muted });
            }
        }
        self.end_list(first);
    }

    fn details(&mut self, y: f32) {
        let ink = self.ink;
        let x = self.back(y);
        self.say(x + 12.0, y + 15.0, "Details", ink.text);
        let Some(s) = &self.app.report else { return };
        let (at, second) = s.stutters.get(self.app.picked).map_or((0, 0), |e| (e.at, e.second));
        self.say_right(RIGHT, y + 15.0, &format!("Values at {}", clock(second)), ink.muted);
        let (left, wide) = (LEFT + 80.0, WIDE - 130.0);
        for (i, ((name, unit), lane)) in LANES.iter().zip(&s.lanes).enumerate() {
            let top = y + 46.5 + i as f32 * 39.0;
            self.say(LEFT, top + 13.0, name, ink.muted);
            self.c.rule(left, top + 25.0, wide, 1.0, ink.line);
            let place = |i: usize| left + i as f32 / (SAMPLES - 1) as f32 * wide;
            let points: Vec<_> =
                lane.iter().enumerate().filter(|v| !v.1.is_nan()).map(|(i, v)| (place(i), top + 25.0 - v.clamp(0.0, 100.0) / 4.0)).collect();
            if points.len() > 1 {
                self.c.line(&points, 1.1, ink.soft);
            }
            self.c.line(&[(place(at), top), (place(at), top + 26.0)], 1.0, ink.hot);
            let value = if lane[at].is_nan() { "n/a".into() } else { format!("{:.0}{unit}", lane[at]) };
            self.say_right(RIGHT, top + 13.0, &value, ink.text);
        }
        let head = ["Cause", "Evidence", "Match"];
        let y = self.table(y + 251.0, &[0.0, 0.4, 0.8], &head, s.evidence.iter().take(4).map(|r| &r[..]));
        let head = ["Unusual app", "Usual", "Peak", "RAM"];
        self.table(y + 14.0, &[0.0, 0.4, 0.6, 0.8], &head, s.apps.iter().take(2).map(|r| &r[..]));
    }

    /// Settings to try, for what matters most to the player.
    fn suggestions(&mut self, y: f32) {
        let (ink, goal) = (self.ink, self.app.opts.goal);
        let x = self.back(y);
        let x = self.say(x + 12.0, y + 15.0, "Suggestions", ink.text);
        let Some(s) = &self.app.report else { return };
        self.c.text_fit(S, x + 16.0, y + 15.0, RIGHT - x - 16.0, &s.title, ink.muted);

        self.say(LEFT, y + 52.0, "What matters most to you?", ink.muted);
        let mut x = LEFT;
        for (i, name) in GOALS.iter().enumerate() {
            let (act, on) = (Act::Goal(i as u8), goal == i as u8);
            let r = Rect::new(x, y + 66.0, font::width(Face::Text, S, name) + 30.0, 30.0);
            let hot = self.hit(act, r);
            self.mark(x + 7.0, r.mid(), on);
            self.say(x + 20.0, r.mid(), name, if hot { ink.strong } else if on { ink.text } else { ink.muted });
            x = r.right() + 14.0;
        }

        let mut row = y + 112.0;
        let list = advice::suggest(s, goal);
        if list.is_empty() {
            let [what, why] = advice::nothing(s, goal);
            self.rule(row);
            self.say(LEFT, row + 24.0, what, ink.text);
            self.say(LEFT, row + 46.0, why, ink.muted);
            return;
        }
        for a in &list {
            self.rule(row);
            self.say(LEFT, row + 20.0, a.setting, ink.text);
            self.say_right(RIGHT, row + 20.0, &a.change, ink.text);
            self.c.text_fit(S, LEFT, row + 41.0, WIDE, &a.why, ink.muted);
            row += 60.0;
        }
        self.rule(row);
        self.say(LEFT, self.end - 8.0, "Not every game has all of these. Change one at a time.", ink.muted);
    }

    /// What changed since earlier games of the same title.
    fn changes(&mut self, y: f32) {
        let ink = self.ink;
        let x = self.back(y);
        let x = self.say(x + 12.0, y + 15.0, "Changes", ink.text);
        let Some(s) = &self.app.report else { return };
        self.c.text_fit(S, x + 16.0, y + 15.0, RIGHT - x - 16.0, &s.title, ink.muted);

        let past = &self.app.past;
        self.say(LEFT, y + 52.0, past.headline, ink.text);
        self.say(LEFT, y + 74.0, &past.with, ink.muted);
        if past.rows.is_empty() {
            return;
        }
        let cols = [0.0, 0.39, 0.57, 0.75].map(|at| LEFT + at * WIDE);
        let mut row = y + 92.0;
        for (x, s) in cols.iter().zip(["", "Usual", "This time", "Change"]) {
            self.c.text(Face::Text, 12.0, *x, row + 15.5, s, ink.muted);
        }
        row += 32.0;
        for r in &past.rows {
            self.rule(row);
            // What stayed the same steps back.
            let shade = if matches!(r[3].as_str(), "Similar" | "") { ink.muted } else { ink.text };
            for (i, (x, s)) in cols.iter().zip(r).enumerate() {
                let end = cols.get(i + 1).copied().unwrap_or(RIGHT + 8.0);
                self.c.text_fit(S, *x, row + 17.0, end - x - 8.0, s, shade);
            }
            row += 34.0;
        }
        self.rule(row);
        if let Some([why, tip]) = &past.fix {
            self.say(LEFT, row + 26.0, "It may be this", ink.muted);
            self.c.text_fit(S, LEFT, row + 50.0, WIDE, why, ink.text);
            self.c.text_fit(S, LEFT, row + 72.0, WIDE, tip, ink.muted);
        }
    }

    /// What the game wrote to its own logs while it was played.
    fn errors(&mut self, y: f32) {
        let ink = self.ink;
        let x = self.back(y);
        let x = self.say(x + 12.0, y + 15.0, "Errors", ink.text);
        let Some(s) = &self.app.report else { return };
        self.c.text_fit(S, x + 16.0, y + 15.0, RIGHT - x - 16.0, &s.title, ink.muted);
        let none = match &s.errors {
            None => Some(["The logs were not searched", "This was recorded by an older version, or cut short."]),
            Some(e) if e.is_empty() => Some(["No error found", "The game's logs show none, or it keeps no logs."]),
            _ => None,
        };
        if let Some([what, why]) = none {
            self.say(LEFT, y + 52.0, what, ink.text);
            self.say(LEFT, y + 74.0, why, ink.muted);
            return;
        }
        let mut row = y + 40.0;
        for e in s.errors.iter().flatten() {
            self.rule(row);
            // Most lines fit in two, and the start says the most.
            let mut first = String::new();
            let mut rest = e.line.split_inclusive(' ').peekable();
            while let Some(word) = rest.next_if(|w| first.is_empty() || font::width(Face::Text, S, &format!("{first}{w}")) <= WIDE) {
                first += word;
            }
            let rest: String = rest.collect();
            self.c.text_fit(S, LEFT, row + 19.0, WIDE, first.trim_end(), ink.text);
            if !rest.is_empty() {
                row += 18.0;
                self.c.text_fit(S, LEFT, row + 19.0, WIDE, &rest, ink.text);
            }
            let times = if e.times > 1 { format!("{} times", e.times) } else { String::new() };
            self.c.text_fit(S, LEFT, row + 39.0, WIDE - 90.0, &e.file, ink.muted);
            self.say_right(RIGHT, row + 39.0, &times, ink.muted);
            row += 56.0;
        }
        self.rule(row);
        self.say(LEFT, self.end - 8.0, "From the game's own logs. Many errors there do no harm.", ink.muted);
    }

    /// A search through the recorded games, and how the chosen one will probably run.
    fn expected(&mut self, y: f32) {
        let (ink, app) = (self.ink, self.app);
        let back = if app.expected.is_some() { Screen::Expected } else { Screen::Sessions };
        let x = self.word(Act::Go(back), LEFT, y + 15.0, "Back", ink.muted);
        self.say(x + 12.0, y + 15.0, "Expected performance", ink.text);
        let r = Rect::new(LEFT, y + 42.0, WIDE, 30.0);
        self.field(Act::Search, r, &app.search);
        if app.search.is_empty() {
            self.say(LEFT + 6.0, r.mid(), "Search for a game", ink.muted);
        }
        let y = y + 84.0;
        let Some(e) = &app.expected else {
            let (groups, found, online) = (app.groups(), app.matches(), app.online());
            // The last line says how it stands with Steam, and searches there.
            let nothing = found.is_empty() && online.is_empty();
            let (last, press) = match &app.steam {
                _ if app.search.trim().is_empty() => ("Type a name to search all games on Steam", false),
                Steam::Unasked => ("Search all games on Steam", true),
                Steam::Asking => ("Searching Steam", false),
                Steam::Failed => ("Steam did not answer. Try again", true),
                Steam::Found(_) if nothing => ("Steam has no game with that name", false),
                Steam::Found(_) => ("", false),
            };
            let rows = found.len() + online.len() + usize::from(!last.is_empty());
            let full = rows as f32 * PRESET_ROW;
            let first = self.begin_list(Rect::new(LEFT, y, WIDE, full.min(self.end - y)), full);
            for (n, &g) in found.iter().enumerate() {
                let r = Rect::new(LEFT, first + n as f32 * PRESET_ROW, WIDE - 12.0, PRESET_ROW);
                if n > 0 {
                    self.rule(r.y);
                }
                let hot = self.hit(Act::Expect(g as u16), r);
                let (game, own) = &groups[g];
                self.c.text_fit(S, LEFT, r.mid(), 250.0, game, if hot { ink.strong } else { ink.text });
                let count = if own.len() == 1 { "1 report".into() } else { format!("{} reports", own.len()) };
                self.say_right(RIGHT - 12.0, r.mid(), &count, ink.muted);
            }
            let row = |n: usize| Rect::new(LEFT, first + n as f32 * PRESET_ROW, WIDE - 12.0, PRESET_ROW);
            for (n, title) in online.iter().enumerate() {
                let r = row(found.len() + n);
                if r.y > first {
                    self.rule(r.y);
                }
                let hot = self.hit(Act::Guess(n as u16), r);
                self.c.text_fit(S, LEFT, r.mid(), 290.0, &title.name, if hot { ink.strong } else { ink.text });
                self.say_right(RIGHT - 12.0, r.mid(), "On Steam", ink.muted);
            }
            if !last.is_empty() {
                let r = row(rows - 1);
                if rows > 1 {
                    self.rule(r.y);
                }
                let hot = press && self.hit(Act::Online, r);
                self.say(LEFT, r.mid(), last, if hot { ink.strong } else if press { ink.text } else { ink.muted });
                if press {
                    self.say_right(RIGHT - 12.0, r.mid(), "Enter", ink.muted);
                }
            }
            self.end_list(first);
            return;
        };

        let Some([fps, from, to]) = e.fps else {
            self.say(LEFT, y + 14.0, if e.with.starts_with("Asking") { "One moment" } else { "No prediction" }, ink.text);
            self.say(LEFT, y + 36.0, &e.with, ink.muted);
            return;
        };
        self.big(72.0, LEFT, y + 40.0, &fps.to_string());
        self.say(LEFT, y + 88.0, if e.guess { "Guessed FPS" } else { "Expected FPS" }, ink.muted);
        self.say_right(RIGHT, y + 62.0, &format!("{from} to {to}"), ink.text);
        self.say_right(RIGHT, y + 88.0, if e.guess { "Rough range" } else { "Likely range" }, ink.muted);
        let mut row = y + 112.0;
        for [name, mid, range] in &e.rows {
            self.rule(row);
            self.say(LEFT, row + 17.0, name, ink.muted);
            self.say(LEFT + 0.45 * WIDE, row + 17.0, mid, ink.text);
            self.say_right(RIGHT, row + 17.0, range, ink.muted);
            row += 34.0;
        }
        self.rule(row);
        self.say(LEFT, row + 24.0, &e.with, ink.muted);
    }

    fn table<'s>(&mut self, mut y: f32, cols: &[f32], head: &[&str], rows: impl Iterator<Item = &'s [String]>) -> f32 {
        for (at, s) in cols.iter().zip(head) {
            self.c.text(Face::Text, 12.0, LEFT + at * WIDE, y + 15.5, s, self.ink.muted);
        }
        y += 32.0;
        for row in rows {
            self.rule(y);
            for (i, (at, s)) in cols.iter().zip(row).enumerate() {
                let end = cols.get(i + 1).unwrap_or(&1.0);
                self.c.text_fit(S, LEFT + at * WIDE, y + 17.0, (end - at) * WIDE - 8.0, s, self.ink.text);
            }
            y += 34.0;
        }
        y
    }

    /// The overlay over a drawn game scene, where it can be dragged.
    fn preview(&mut self, y: f32) {
        let r = Rect::new(LEFT, y, WIDE, 150.0);
        let k = self.c.scale;
        scene(self.c, r);

        let area = r.grow(-8.0);
        self.f.area = area;
        let cfg = self.app.cfg();
        if let Some(plan) = Plan::new(cfg, self.app.preview()) {
            let want = (cfg.size as f32 * 0.85).min(24.0);
            // Leave room on every side, so the overlay can always be dragged both ways.
            let em = want.min(area.h * 0.78 / plan.h).min(area.w * 0.85 / plan.w);
            let block = plan.draw(cfg, self.app.preview(), em, k);
            let (w, h) = (plan.w * em, plan.h * em);
            let x = area.x + (area.w - w) * cfg.x as f32 / 100.0;
            let y = area.y + (area.h - h) * cfg.y as f32 / 100.0;
            let moving = self.app.press == Some(Act::Move);
            if moving && cfg.x == 50 {
                self.c.rule(LEFT + WIDE / 2.0, r.y, 1.0, r.h, 0xb9c4ca);
            }
            if moving && cfg.y == 50 {
                self.c.rule(LEFT, r.mid(), WIDE, 1.0, 0xb9c4ca);
            }
            self.c.blit(&block, (x * k).round() as i32, (y * k).round() as i32, cfg.seen as u32 * 255 / 100);
            self.f.block = Rect::new(x, y, w, h);
            if self.hit(Act::Move, self.f.block) || moving {
                self.c.frame(self.f.block.grow(1.0), 4.0, 1.0, 0xf4f4f4);
            }
        }
        self.c.corners(r, 4.0, self.ink.back);
    }

    /// Starts a scrolling list. Returns where its first row goes.
    fn begin_list(&mut self, r: Rect, height: f32) -> f32 {
        self.f.list = r;
        self.f.list_h = height;
        self.clip_to(r.meet(&self.f.body));
        r.y - self.app.list_scroll.clamp(0.0, (height - r.h).max(0.0))
    }

    fn end_list(&mut self, first: f32) {
        let (r, h) = (self.f.list, self.f.list_h);
        if h > r.h + 0.5 {
            let bar = Rect::new(r.right() - 8.0, r.y + (r.y - first) / h * r.h, 8.0, r.h * r.h / h);
            let hot = self.put(Act::Scroll, bar, false) || self.app.press == Some(Act::Scroll);
            let shade = if hot { self.ink.calm } else { self.ink.edge };
            self.c.round(Rect::new(r.right() - 4.0, bar.y, 3.0, bar.h), 1.5, shade, 255);
        }
        self.clip_to(self.f.body);
    }

    fn overlay(&mut self, y: f32) {
        let ink = self.ink;
        let blocked = self.app.blocked().filter(|_| self.app.opts.show);
        if self.app.alone() {
            let name = match self.app.inside {
                Inside::Drawing => "On, and drawn inside this game",
                Inside::Ready | Inside::Loading if self.app.hooked() => "On, and loading into this game",
                Inside::Ready => "On, but this game hides it. See what can be done",
                _ => "On, but this game needs borderless mode",
            };
            let x = self.word(Act::Go(Screen::Whole), LEFT, y + 15.0, name, ink.text);
            self.arrow(x + 12.0, y + 15.0, false, ink.text);
            self.toggle(Act::Show, Rect::new(RIGHT - 34.0, y, 34.0, 30.0), "", true);
        } else {
            let name = match blocked {
                Some(guard) => &format!("Off, as {guard} may object. Show anyway?"),
                None => "Show overlay in games",
            };
            self.toggle(Act::Show, Rect::new(LEFT, y, WIDE, 30.0), name, self.app.opts.show && blocked.is_none());
        }
        self.preview(y + 40.0);

        let presets = &self.app.opts.presets;
        let extra = self.f.body_h - (HEIGHT - TOP);
        let full = presets.len() as f32 * PRESET_ROW;
        let list = Rect::new(LEFT, y + 202.0, WIDE, full.min(5.0 * PRESET_ROW + extra));
        let first = self.begin_list(list, full);
        for (i, p) in presets.iter().enumerate() {
            let r = Rect::new(LEFT, first + i as f32 * PRESET_ROW, WIDE, PRESET_ROW);
            let on = i == self.app.opts.current;
            self.rule(r.y);
            let hot = self.put(Act::Preset(i as u16), r, on);
            self.mark(LEFT + 7.0, r.mid(), on);
            let shade = if hot { ink.strong } else { ink.text };
            let own = i >= BUILT_IN.len();
            self.c.text_fit(S, LEFT + 24.0, r.mid(), if own { 180.0 } else { 100.0 }, &p.name, shade);
            let x = if own { LEFT + 216.0 } else { LEFT + 130.0 };
            self.say(x, r.mid(), BUILT_IN.get(i).map_or("Your own", |b| b.1), ink.muted);
        }
        self.end_list(first);

        let y = list.bottom();
        self.rule(y);
        self.say(LEFT, y + 26.0, "Position", ink.muted);
        let place = self.app.place().map_or("Custom spot", |p| PLACES[p as usize]);
        self.menu(Menu::Place, Rect::new(LEFT + 98.0, y + 11.0, WIDE - 98.0, 30.0), place);
        self.slide_row(LEFT, RIGHT, y + 44.0, "Size", Slide::Size, " px");
        self.slide_row(LEFT, RIGHT, y + 80.0, "Visibility", Slide::Seen, "%");
        let x = self.button(Act::Edit, "Edit font, colours and layout");
        self.word(Act::New, x + 20.0, self.end - BUTTON / 2.0, "New preset", ink.muted);
    }

    /// What can be done when the game has the whole screen to itself.
    fn whole(&mut self, y: f32) {
        let ink = self.ink;
        let part = |v: &mut Self, y: &mut f32, head: &str, lines: &[(&str, u32)]| {
            v.say(LEFT, *y, head, ink.text);
            for (line, shade) in lines {
                debug_assert!(font::width(Face::Text, S, line) <= WIDE, "too long: {line}");
                *y += 20.0;
                v.say(LEFT, *y, line, *shade);
            }
            *y += 40.0;
        };
        let mut at = y + 9.5;
        if !self.app.alone() {
            part(self, &mut at, "Nothing to do", &[("No game is hiding the overlay right now.", ink.muted)]);
            return;
        }
        part(self, &mut at, "Exclusive fullscreen", &[
            ("This game has the whole screen to itself, so Windows shows no", ink.muted),
            ("other window over it, and that includes the overlay.", ink.muted),
        ]);
        part(self, &mut at, "Best: set the game to borderless", &[
            ("It is in the video settings of most games, often called borderless", ink.muted),
            ("window or fullscreen window. It leaves the game alone.", ink.muted),
        ]);
        let hooked = self.app.hooked();
        let title = if hooked { "Drawn inside the game" } else { "Or: load the overlay into the game" };
        match &self.app.inside {
            Inside::Refused(guard) => part(self, &mut at, "Not possible: loading it into the game", &[
                (&format!("Found: {guard}."), ink.text),
                ("An anti-cheat can ban players for anything loaded into a game,", ink.muted),
                ("so PerfDiag never does that next to one.", ink.muted),
            ]),
            Inside::Impossible(why) => {
                part(self, &mut at, "Not possible: loading it into the game", &[(&why.text(), ink.muted)]);
            }
            Inside::Checking => part(self, &mut at, title, &[("Checking this game for an anti-cheat.", ink.muted)]),
            Inside::Drawing => part(self, &mut at, title, &[("It works in this game.", ink.muted)]),
            Inside::Loading => part(self, &mut at, title, &[("It shows once you are back in the game.", ink.muted)]),
            Inside::Ready => part(self, &mut at, title, &[
                ("PerfDiag then loads a small DLL into this game, which draws the", ink.muted),
                ("overlay on its frames. It stays loaded until the game closes.", ink.muted),
                ("No anti-cheat was found, but that is no promise.", ink.muted),
            ]),
        }
        if hooked || self.app.inside == Inside::Ready {
            part(self, &mut at, "Online games may ban you for it", &[
                ("Many of them do not allow anything to be loaded into the game.", ink.muted),
                ("Only use this in games that you play alone.", ink.hot),
            ]);
        }
        if hooked {
            self.button(Act::Hook, "Stop using it in this game");
        } else if self.app.inside == Inside::Ready {
            self.button(Act::Hook, "Load it into this game");
        }
    }

    fn toggle(&mut self, act: Act, r: Rect, name: &str, on: bool) {
        let hot = self.hit(act, r);
        self.say(r.x, r.mid(), name, if hot { self.ink.strong } else { self.ink.text });
        self.switch(r.right(), r.mid(), on);
    }

    /// A line of text to type into.
    fn field(&mut self, act: Act, r: Rect, text: &str) {
        let (ink, typing) = (self.ink, self.app.focus == Some(act));
        self.put(act, r, true);
        self.say(r.x, r.mid(), text, ink.text);
        self.c.rule(r.x, r.bottom() - 1.0, r.w, 1.0, if typing { ink.text } else { ink.edge });
        if typing {
            let before: String = text.chars().take(self.app.caret).collect();
            let at = r.x + font::width(Face::Text, S, &before);
            self.c.fill(Rect::new(at, r.mid() - 9.0, 1.0, 18.0), ink.text);
        }
    }

    fn editor(&mut self, y: f32) {
        let ink = self.ink;
        let mid = y + 15.0;
        let x = self.say(LEFT, mid, "Preset", ink.muted) + 12.0;
        let name = &self.app.preset().name;
        if self.app.own_preset() {
            let r = Rect::new(x, y, RIGHT - x, 30.0);
            self.field(Act::Name, r, name);
        } else {
            self.say(x, mid, name, ink.text);
        }
        self.preview(y + 40.0);
        let y = y + 202.0;
        self.c.rule(LEFT, y + 29.0, WIDE, 1.0, ink.line);
        let tabs =
            [("Text", Screen::Text), ("Colours", Screen::Colours), ("Layout", Screen::Layout), ("Readings", Screen::Readings)];
        self.tabs(y, 30.0, LEFT, &tabs, self.app.screen);
        let y = y + 34.0;
        match self.app.screen {
            Screen::Text => self.lettering(y),
            Screen::Colours => self.colours(y),
            Screen::Layout => self.layout(y),
            _ => self.readings(y),
        }
        let x = self.button(Act::Save, "Save");
        let mid = self.end - BUTTON / 2.0;
        self.word(Act::Cancel, x + 20.0, mid, "Cancel", ink.muted);
        let last = if self.app.own_preset() { "Delete" } else { "Reset" };
        self.word(Act::ResetOrDelete, RIGHT - font::width(Face::Text, S, last), mid, last, ink.muted);
    }

    fn readings(&mut self, y: f32) {
        let ink = self.ink;
        let cfg = *self.app.cfg();
        let r = Rect::new(LEFT, y, WIDE, self.end - BUTTON - 12.0 - y);
        let first = self.begin_list(r, READINGS as f32 * LIST_ROW);
        for (i, id) in cfg.order.into_iter().enumerate() {
            let row = Rect::new(LEFT, first + i as f32 * LIST_ROW, WIDE - 12.0, LIST_ROW);
            if self.app.press == Some(Act::Grip(id)) {
                self.c.fill(row, ink.hover);
            }
            let hot = self.hit(Act::Grip(id), Rect::new(row.x, row.y, 26.0, row.h));
            let shade = if hot { ink.text } else { ink.calm };
            for (x, y) in [(2.5, -5.0), (7.5, -5.0), (2.5, 0.0), (7.5, 0.0), (2.5, 5.0), (7.5, 5.0)] {
                self.c.circle(row.x + x, row.mid() + y, 1.4, shade);
            }
            let on = cfg.shows(id);
            let hot = self.hit(Act::Flip(id), Rect::new(row.x + 28.0, row.y, row.w - 28.0, row.h));
            let shade = if hot { ink.strong } else if on { ink.text } else { ink.muted };
            self.say(row.x + 28.0, row.mid(), READING[id as usize].0, shade);
            self.switch(row.right(), row.mid(), on);
        }
        self.end_list(first);
    }

    fn colours(&mut self, y: f32) {
        let ink = self.ink;
        let now = self.app.cfg().colours;
        self.say(LEFT, y + 17.0, "Theme", ink.muted);
        let mut x = LEFT + 98.0;
        for (i, (name, set)) in THEMES.iter().enumerate() {
            let shade = if *set == now { ink.strong } else { ink.muted };
            x = self.word(Act::Style(i as u8), x, y + 17.0, name, shade) + 20.0;
        }
        for (row, name) in COLOUR_NAMES.iter().enumerate() {
            let mid = y + 34.0 + row as f32 * 32.0 + 16.0;
            self.say(LEFT, mid, name, ink.muted);
            let set = if row == BACK { DARKS } else { LIGHTS };
            let mut known = false;
            for (i, rgb) in set.into_iter().enumerate() {
                let x = LEFT + 106.0 + i as f32 * 32.0;
                let on = rgb == now[row];
                known |= on;
                let hot = self.hit(Act::Swatch(row as u8, i as u8), Rect::new(x - 16.0, mid - 15.0, 32.0, 30.0));
                self.c.circle(x, mid, if on || hot { 7.0 } else { 6.0 }, rgb);
                if row == BACK || self.app.light() {
                    self.c.ring(x, mid, if on || hot { 7.0 } else { 6.0 }, 1.0, ink.calm);
                }
                if on {
                    self.c.ring(x, mid, 11.0, 1.5, ink.lit);
                }
            }
            let x = LEFT + 106.0 + 7.0 * 32.0;
            self.hit(Act::Open(Menu::Colour(row as u8)), Rect::new(x - 16.0, mid - 15.0, 32.0, 30.0));
            if known {
                self.c.rule(x - 3.0, mid - 0.5, 6.0, 1.0, ink.text);
                self.c.fill(Rect::new(x - 0.5, mid - 3.0, 1.0, 6.0), ink.text);
            } else {
                self.c.circle(x, mid, 7.0, now[row]);
                self.c.ring(x, mid, 11.0, 1.5, ink.lit);
            }
            self.c.ring(x, mid, 7.0, 1.0, ink.calm);
        }
    }

    fn lettering(&mut self, y: f32) {
        let ink = self.ink;
        let cfg = *self.app.cfg();
        self.slide_row(LEFT, RIGHT, y, "Size", Slide::Size, " px");
        for (i, (act, name, on)) in
            [(Act::Bold, "Bold", cfg.bold), (Act::Outline, "Outline", cfg.outline), (Act::Labels, "Labels", cfg.labels)]
                .into_iter()
                .enumerate()
        {
            self.toggle(act, Rect::new(LEFT + i as f32 * 146.0, y + 39.0, 108.0, 30.0), name, on);
        }
        self.rule(y + 75.0);
        let r = Rect::new(LEFT, y + 76.0, WIDE, self.end - BUTTON - 12.0 - y - 76.0);
        let names = ["Cal Dots", "Cal Plain"].into_iter().chain(self.app.fonts.iter().map(String::as_str));
        let first = self.begin_list(r, (self.app.fonts.len() + 2) as f32 * LIST_ROW);
        let now = self.app.font();
        for (i, name) in names.enumerate() {
            let row = Rect::new(LEFT, first + i as f32 * LIST_ROW, WIDE - 12.0, LIST_ROW);
            let on = now == Some(i);
            // Tab stops at the chosen one, and the arrow keys choose another.
            let stop = i == now.unwrap_or(0);
            if !stop && (row.bottom() < r.y || row.y > r.bottom()) {
                continue;
            }
            let hot = self.put(Act::Font(i as u16), row, stop);
            self.mark(LEFT + 7.0, row.mid(), on);
            let shade = if hot || on { ink.strong } else { ink.soft };
            self.c.text_fit(S, LEFT + 24.0, row.mid(), row.w - 30.0, name, shade);
        }
        self.end_list(first);
    }

    fn layout(&mut self, y: f32) {
        let rows = [
            ("Columns", Slide::Columns, ""),
            ("Spacing", Slide::Gap, " px"),
            ("Padding", Slide::Pad, " px"),
            ("Corners", Slide::Round, " px"),
            ("Background", Slide::Back, "%"),
            ("Visibility", Slide::Seen, "%"),
        ];
        for (i, (name, slide, unit)) in rows.into_iter().enumerate() {
            self.slide_row(LEFT, RIGHT, y + i as f32 * 36.0, name, slide, unit);
        }
    }

    fn settings(&mut self, y: f32) {
        let ink = self.ink;
        let o = &self.app.opts;
        self.toggle(Act::Auto, Rect::new(LEFT, y, WIDE, 44.0), "Record games by default", o.auto);
        let y = y + 44.0;
        self.rule(y);
        self.toggle(Act::Tray, Rect::new(LEFT, y, WIDE, 44.0), "Keep running when closed", o.tray);
        let mut y = y + 44.0;
        let menus = [
            ("Stutter sensitivity", Menu::Sensitivity, SENSITIVITY[o.sensitivity as usize]),
            ("Keep sessions", Menu::Keep, KEEP[o.keep as usize]),
            ("Theme", Menu::Theme, THEME[o.theme as usize]),
        ];
        for (name, menu, now) in menus {
            self.rule(y);
            self.say(LEFT, y + 22.0, name, ink.text);
            self.menu(menu, Rect::new(RIGHT - 160.0, y + 7.0, 160.0, 30.0), now);
            y += 44.0;
        }
        for (i, name) in SHORTCUTS.iter().enumerate() {
            self.rule(y);
            self.say(LEFT, y + 22.0, name, ink.text);
            let listening = self.app.listening == Some(i as u8);
            let taken = self.app.taken[i];
            let text = match () {
                _ if listening => "Press the new keys".into(),
                _ if taken => format!("{}, in use", o.keys[i].name()),
                _ => o.keys[i].name(),
            };
            let shade = if listening { ink.strong } else if taken { ink.hot } else { ink.muted };
            self.word(Act::Shortcut(i as u8), RIGHT - font::width(Face::Text, S, &text), y + 22.0, &text, shade);
            y += 44.0;
        }
        self.rule(y);
        self.say(LEFT, y + 22.0, "Ignored apps", ink.text);
        let text = match o.ignored.len() {
            0 => "None".into(),
            1 => "1 app".into(),
            n => format!("{n} apps"),
        };
        self.word(Act::Go(Screen::Ignored), RIGHT - font::width(Face::Text, S, &text), y + 22.0, &text, ink.muted);
        y += 44.0;
        // Not built yet, so it stays faint.
        self.rule(y);
        self.say(LEFT, y + 22.0, "Settings per game", ink.faint);
        self.say_right(RIGHT, y + 22.0, "Not ready yet", ink.faint);
        if self.app.cannot_save {
            self.say(LEFT, self.end - BUTTON - 18.0, "This folder is read-only, so settings are not saved", ink.hot);
        }
        let (press, note) = match &self.app.update {
            Update::Unasked => ("Check for updates".into(), format!("Version {OWN}")),
            Update::Asking => ("Checking".into(), format!("Version {OWN}")),
            Update::Newest => ("Check for updates".into(), format!("{OWN} is the newest version")),
            Update::Newer(new) => (format!("Get {new}"), format!("You have {OWN}")),
            Update::Failed => ("Try again".into(), "GitHub did not answer".into()),
        };
        self.button(Act::Update, &press);
        self.say_right(RIGHT, self.end - BUTTON / 2.0, &note, ink.muted);
    }

    fn ignored(&mut self, y: f32) {
        let ink = self.ink;
        // The Settings tab above is also a way back, so only this one takes part in the Tab order.
        let x = self.say(LEFT, y + 15.0, "Ignored apps", ink.text);
        let names = &self.app.opts.ignored;
        if names.is_empty() {
            self.say(LEFT, y + 46.0, "Nothing here. Press \"Not a game\" on the Live tab", ink.muted);
            self.say(LEFT, y + 65.0, "when an ordinary app shows up as a game.", ink.muted);
            return;
        }
        self.say(x + 12.0, y + 15.0, "Click one to treat it as a game again", ink.muted);
        let full = names.len() as f32 * PRESET_ROW;
        let list = Rect::new(LEFT, y + 40.0, WIDE, full.min(self.end - y - 40.0));
        let first = self.begin_list(list, full);
        for (i, name) in names.iter().enumerate() {
            let r = Rect::new(LEFT, first + i as f32 * PRESET_ROW, WIDE - 12.0, PRESET_ROW);
            self.rule(r.y);
            let hot = self.hit(Act::Unignore(i as u16), r);
            self.c.text_fit(S, LEFT, r.mid(), 300.0, name, if hot { ink.strong } else { ink.text });
            self.say_right(r.right(), r.mid(), "Remove", if hot { ink.strong } else { ink.muted });
        }
        self.end_list(first);
    }

    fn popup(&mut self, menu: Menu, bottom: f32) {
        let ink = self.ink;
        let Some(from) = self.f.hits.iter().find(|h| h.act == Act::Open(menu)).map(|h| h.r) else { return };
        let items: Vec<&str> = match menu {
            Menu::Sensitivity => SENSITIVITY.to_vec(),
            Menu::Keep => KEEP.to_vec(),
            Menu::Theme => THEME.to_vec(),
            Menu::Place | Menu::Colour(_) => vec![],
        };
        let (x, w, h) = match menu {
            Menu::Place => (from.x, from.w, 118.0),
            Menu::Colour(_) => (LEFT, WIDE, 132.0),
            _ => (from.x, from.w, items.len() as f32 * BUTTON + 12.0),
        };
        // Opens upwards when there is no room below.
        let below = from.bottom() + 6.0;
        let y = if below + h > bottom - 6.0 { (from.y - 6.0 - h).max(6.0) } else { below };
        let r = Rect::new(x, y, w, h);
        self.c.shadow(r);
        self.c.round(r, 3.0, ink.popup, 255);
        self.put(Act::Nothing, r, false);
        match menu {
            Menu::Place => {
                let inner = r.grow(-8.0);
                self.c.frame(inner, 3.0, 1.0, ink.edge);
                let now = self.app.place();
                for i in 0..9u8 {
                    let (w, h) = (inner.w / 3.0, inner.h / 3.0);
                    let cell = Rect::new(inner.x + (i % 3) as f32 * w, inner.y + (i / 3) as f32 * h, w, h);
                    if self.hit(Act::Pick(menu, i), cell) {
                        self.c.round(cell.grow(-2.0), 3.0, ink.hover, 255);
                    }
                    self.mark(cell.x + w / 2.0, cell.mid(), now == Some(i));
                }
            }
            Menu::Colour(row) => {
                let rgb = self.app.cfg().colours[row as usize];
                self.c.circle(r.x + 17.0, r.y + 18.0, 6.0, rgb);
                self.c.ring(r.x + 17.0, r.y + 18.0, 6.0, 1.0, ink.calm);
                self.say(r.x + 32.0, r.y + 18.0, COLOUR_NAMES[row as usize], ink.text);
                self.say_right(r.right() - 12.0, r.y + 18.0, &format!("#{rgb:06X}"), ink.muted);
                let rows = [("Hue", Slide::Hue, "°"), ("Strength", Slide::Strength, "%"), ("Brightness", Slide::Light, "%")];
                for (i, (name, slide, unit)) in rows.into_iter().enumerate() {
                    self.slide_row(r.x + 12.0, r.right() - 12.0, r.y + 30.0 + i as f32 * 30.0, name, slide, unit);
                }
            }
            _ => {
                let now = match menu {
                    Menu::Sensitivity => self.app.opts.sensitivity as usize,
                    Menu::Keep => self.app.opts.keep as usize,
                    _ => self.app.opts.theme as usize,
                };
                for (i, name) in items.into_iter().enumerate() {
                    let row = Rect::new(r.x, r.y + 6.0 + i as f32 * BUTTON, r.w, BUTTON);
                    if self.hit(Act::Pick(menu, i as u8), row) {
                        self.c.fill(row, ink.hover);
                    }
                    self.mark(row.x + 18.0, row.mid(), i == now);
                    let shade = if i == now { ink.strong } else { ink.soft };
                    self.c.text_fit(S, row.x + 34.0, row.mid(), row.w - 44.0, name, shade);
                }
            }
        }
    }
}

/// The top of the live graph in milliseconds: 20, or as many doublings as the slowest frame needs.
fn graph_top(list: &[f32]) -> f32 {
    let most = list.iter().fold(0f32, |a, &b| a.max(b)).min(1e4);
    let mut top = 20.0;
    while top < most {
        top *= 2.0;
    }
    top
}

/// The top of a report's graph, and whether frames go past it. One long freeze would press every
/// other stutter flat, so the top is at most about 16 usual frames.
fn report_top(list: &[f32]) -> (f32, bool) {
    let mut sorted = list.to_vec();
    sorted.sort_by(f32::total_cmp);
    let usual = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
    let (all, most) = (graph_top(list), graph_top(&[usual * 16.0]));
    (all.min(most), all > most)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inject::Reason;
    use crate::steam::{Answer, Ask, Title};

    fn show(app: &mut App, height: f32) -> Canvas {
        let scale = 1.25;
        let mut c = Canvas::new((WIDTH * scale) as i32, (height * scale) as i32, scale, Some(back(app)));
        app.frame = draw(app, &mut c);
        c
    }

    fn start() -> App {
        let mut app = App::sample(Options::default());
        show(&mut app, HEIGHT);
        app
    }

    fn spot(app: &App, act: Act) -> (f32, f32) {
        let h = app.frame.hits.iter().rev().find(|h| h.act == act).unwrap_or_else(|| panic!("{act:?} is not on screen"));
        (h.r.x + h.r.w / 2.0, h.r.mid())
    }

    fn click(app: &mut App, act: Act) {
        let (x, y) = spot(app, act);
        assert_eq!(app.hit(x, y), Some(act), "something covers {act:?}");
        app.pointer_down(x, y);
        app.pointer_up(x, y);
        show(app, HEIGHT);
    }

    fn drag(app: &mut App, act: Act, dx: f32, dy: f32) {
        let (x, y) = spot(app, act);
        app.pointer_down(x, y);
        app.pointer_move(x + dx, y + dy);
        show(app, HEIGHT);
        app.pointer_up(x + dx, y + dy);
        show(app, HEIGHT);
    }

    #[test]
    fn every_screen_draws_at_every_size() {
        use Screen::*;
        for screen in [Live, Report, Stutters, Details, Suggestions, Changes, Errors, Expected, Sessions, Overlay, Whole, Readings, Text, Colours, Layout, Settings, Ignored] {
            for (theme, height) in [(0, HEIGHT), (1, 300.0), (0, 1400.0)] {
                let mut app = App::sample(Options { theme, ..Options::default() });
                app.act(Act::Go(screen));
                let c = show(&mut app, height);
                let plain = 0xff00_0000 | back(&app);
                assert!(c.px.iter().filter(|p| **p != plain).count() > 500, "{screen:?}");
                for h in &app.frame.hits {
                    assert!(h.r.x >= 0.0 && h.r.right() <= WIDTH, "{:?} leaves the window", h.act);
                }
                if height == HEIGHT {
                    assert_eq!(app.frame.body_h, app.frame.body.h, "{screen:?} should not scroll");
                }
            }
        }
    }

    #[test]
    fn a_new_user_sees_sensible_screens() {
        use Screen::*;
        for screen in [Live, Report, Stutters, Details, Suggestions, Changes, Errors, Expected, Sessions, Overlay, Settings, Ignored] {
            let mut app = App::new(Options::default());
            app.act(Act::Go(screen));
            show(&mut app, HEIGHT);
            app.live.problem = Some(Problem::NeedsAdmin);
            show(&mut app, HEIGHT);
            assert_eq!(app.frame.hits.iter().any(|h| h.act == Act::Allow), screen == Live);
        }
    }

    #[test]
    fn hundreds_of_stutters_and_missing_readings_still_draw() {
        let mut app = start();
        let mut s = sample::sessions().remove(0);
        s.lanes[2] = vec![f32::NAN; SAMPLES];
        s.stutters = (0..700)
            .map(|i| {
                let (cause, note) = (CAUSES[i % 9], "A very long explanation that does not fit in the window at all".repeat(2));
                Stutter { at: i * 599 / 699, second: i as u32, cause, ms: 40 + i as u32 % 50, note, tip: String::new(), app: String::new() }
            })
            .collect();
        app.set_report(Some(s), &[]);
        show(&mut app, HEIGHT);
        assert_eq!(app.frame.body_h, app.frame.body.h);
        click(&mut app, Act::Go(Screen::Stutters));
        click(&mut app, Act::Why(Cause::Ram));
        app.focus = Some(Act::Mark(app.picked as u16));
        for _ in 0..699 {
            app.key(Key::Right);
        }
        show(&mut app, HEIGHT);
        assert_eq!((app.picked, app.focus), (699, Some(Act::Mark(699))));
        click(&mut app, Act::Go(Screen::Report));
        click(&mut app, Act::Go(Screen::Details));
    }

    #[test]
    fn a_skipped_game_is_explained_and_can_be_brought_back() {
        let mut app = start();
        click(&mut app, Act::Go(Screen::Live));
        click(&mut app, Act::NotGame);
        assert_eq!(app.opts.ignored, ["sample.exe"]);
        app.live = Live { skipped: "Sample.exe".into(), ..Default::default() };
        show(&mut app, HEIGHT);
        app.wants.orders = false;
        click(&mut app, Act::Unignore(0));
        assert!(app.opts.ignored.is_empty() && app.wants.orders && app.skipped().is_none());
        assert!(app.frame.hits.iter().all(|h| !matches!(h.act, Act::Unignore(_))));
    }

    #[test]
    fn a_game_that_covers_the_overlay_is_explained() {
        let mut app = start();
        let differs = |app: &mut App, screen| {
            app.act(Act::Go(screen));
            app.live.exclusive = false;
            let before = show(app, HEIGHT).px;
            app.live.exclusive = true;
            before != show(app, HEIGHT).px
        };
        assert!(differs(&mut app, Screen::Live) && differs(&mut app, Screen::Overlay));
        assert!(app.covered());
        app.inside = Inside::Drawing;
        assert!(!app.covered() && app.alone(), "it is on the game's own frames then");
        app.inside = Inside::Checking;
        app.opts.show = false;
        assert!(!app.covered() && !differs(&mut app, Screen::Live), "an overlay that is off is not missed");
        (app.opts.show, app.live.guard) = (true, Some("Riot Vanguard"));
        assert!(!app.covered(), "the anti-cheat is the reason then");
    }

    #[test]
    fn loading_the_overlay_into_a_game_takes_a_click_for_each_game() {
        let mut app = start();
        app.live.exclusive = true;
        let offered = |app: &App| app.frame.hits.iter().any(|h| h.act == Act::Hook);
        click(&mut app, Act::Go(Screen::Live));
        click(&mut app, Act::Go(Screen::Whole));
        assert!(!offered(&app), "not before the check is done");
        for inside in [Inside::Refused("BattlEye"), Inside::Impossible(Reason::Bits32)] {
            app.inside = inside;
            show(&mut app, HEIGHT);
            assert!(!offered(&app));
            app.act(Act::Hook);
            assert!(app.opts.hooked.is_empty(), "there is no way around it");
        }
        app.inside = Inside::Ready;
        show(&mut app, HEIGHT);
        click(&mut app, Act::Hook);
        assert!(app.hooked() && app.opts.hooked == [r"C:\Games\Sample\sample.exe"]);
        app.live.path = r"D:\Online\sample.exe".into();
        assert!(!app.hooked(), "allowing one game must not allow another with the same file name");
        app.live.path.clear();
        app.act(Act::Hook);
        assert!(!app.hooked() && app.opts.hooked.len() == 1, "nor one that Windows gives no path for");
        app.live.path = r"c:\games\sample\SAMPLE.exe".into();
        click(&mut app, Act::Hook);
        assert!(app.opts.hooked.is_empty(), "it can be taken back");
    }

    #[test]
    fn every_state_of_the_overlay_inside_a_game_fits() {
        let reasons = [
            Reason::NotBuilt, Reason::Bits32, Reason::Api("Direct3D 12"), Reason::Windows(5), Reason::Windows(1450), Reason::File,
            Reason::NotLoaded, Reason::Silent, Reason::Large, Reason::Drawing(0x887a_0005),
        ];
        for r in &reasons {
            assert!(font::width(Face::Text, S, &r.text()) <= WIDE, "{r:?}");
        }
        let states = [Inside::Checking, Inside::Ready, Inside::Refused("HoYoverse's anti-cheat"), Inside::Loading, Inside::Drawing];
        for inside in states.into_iter().chain(reasons.map(Inside::Impossible)) {
            for hooked in [false, true] {
                let mut app = start();
                (app.live.exclusive, app.inside) = (true, inside.clone());
                app.opts.hooked = if hooked { vec![app.live.path.clone()] } else { vec![] };
                for screen in [Screen::Live, Screen::Overlay, Screen::Whole] {
                    app.act(Act::Go(screen));
                    show(&mut app, HEIGHT);
                    assert!(app.frame.hits.iter().all(|h| h.r.right() <= WIDTH), "{inside:?} on {screen:?}");
                }
            }
        }
    }

    #[test]
    fn loading_is_mentioned_unless_the_overlay_needs_the_line() {
        let mut app = start();
        app.act(Act::Go(Screen::Live));
        let mut draw = |loading, exclusive| {
            (app.live.loading, app.live.exclusive) = (loading, exclusive);
            show(&mut app, HEIGHT).px
        };
        assert!(draw(true, false) != draw(false, false));
        assert!(draw(true, true) == draw(false, true), "a hidden overlay is the more important note");
        app.act(Act::Go(Screen::Report));
        let with = show(&mut app, HEIGHT).px;
        app.report.as_mut().unwrap().loading = 0;
        assert!(with != show(&mut app, HEIGHT).px);
    }

    #[test]
    fn the_shortcut_only_hides_an_overlay_that_is_on_screen() {
        let mut app = start();
        (app.opts.show, app.live.visible, app.live.guard) = (true, false, None);
        app.show_key();
        assert!(app.opts.show, "nothing was on screen, so nothing may be switched off");
        app.live.visible = true;
        assert!(app.overlay_on());
        app.show_key();
        assert!(!app.opts.show);
        app.show_key();
        assert!(app.overlay_on());
        app.live.guard = Some("Riot Vanguard");
        app.show_key();
        assert!(app.opts.show && app.opts.allowed.is_empty(), "allowing it takes a click in the app");
    }

    #[test]
    fn a_strict_anti_cheat_keeps_the_overlay_off_until_allowed() {
        let mut app = start();
        assert!(app.overlay_on());
        app.live.guard = Some("Riot Vanguard");
        assert!(!app.overlay_on());
        click(&mut app, Act::Go(Screen::Overlay));
        click(&mut app, Act::Show);
        assert!(app.overlay_on() && app.opts.allowed == ["sample.exe"]);
        app.live.exe = "other.exe".into();
        assert!(!app.overlay_on(), "allowing one game must not allow the next");
    }

    #[test]
    fn the_overlay_stays_while_the_game_can_be_seen() {
        let mut app = start();
        assert!(app.overlay_on() && app.overlay_keys());
        app.live.front = false;
        assert!(app.overlay_on(), "clicking another window must not hide it");
        assert!(!app.overlay_keys(), "the other program gets its shortcuts back");
        app.live.visible = false;
        assert!(!app.overlay_on(), "a minimised game has no overlay");
    }

    #[test]
    fn apps_can_be_ignored_and_brought_back() {
        let mut app = start();
        click(&mut app, Act::Go(Screen::Live));
        click(&mut app, Act::NotGame);
        click(&mut app, Act::NotGame);
        assert_eq!((app.opts.ignored.as_slice(), app.wants.orders), (&["sample.exe".to_string()][..], true));
        click(&mut app, Act::Go(Screen::Settings));
        click(&mut app, Act::Go(Screen::Ignored));
        click(&mut app, Act::Unignore(0));
        assert!(app.opts.ignored.is_empty());
        app.key(Key::Escape);
        assert_eq!(app.screen, Screen::Settings);
    }

    #[test]
    fn a_short_window_scrolls() {
        let mut app = start();
        show(&mut app, 400.0);
        assert!(app.frame.hits.iter().all(|h| h.act != Act::Go(Screen::Details) || h.r.y > 400.0));
        app.wheel(200.0, 200.0, 9999.0);
        show(&mut app, 400.0);
        let (x, y) = spot(&app, Act::Go(Screen::Details));
        assert_eq!(app.hit(x, y), Some(Act::Go(Screen::Details)));
        app.wheel(200.0, 200.0, -9999.0);
        assert_eq!(app.scroll, 0.0);
    }

    /// What stands beside the average stays clear of it, also with the longest names.
    #[test]
    fn the_average_has_its_place_to_itself() {
        for (average, scale) in [(288, 1.0), (97, 1.25), (1234, 1.5)] {
            let report = |boost: [&str; 2]| {
                let mut app = start();
                let mut s = sample::sessions().remove(0);
                (s.average, s.boost) = (average, boost.map(String::from));
                app.set_report(Some(s), &[]);
                let mut c = Canvas::new((WIDTH * scale) as i32, (HEIGHT * scale) as i32, scale, Some(back(&app)));
                draw(&app, &mut c);
                c
            };
            let alone = report(["", ""]);
            let number = LEFT + font::width(Face::Dots, 72.0, &average.to_string());
            for boost in [
                ["DLSS upscaling", "DLSS 4x frame gen"],
                ["FSR, DLSS, XeSS upscaling", "XeSS 3x frame gen"],
                ["WWWWWWWWWWWWWWWWWWWW upscaling", "WWWWWWWWWWWWWWWWWWWW frame gen"],
            ] {
                let with = report(boost);
                let changed = (0..with.px.len()).filter(|&i| with.px[i] != alone.px[i]).map(|i| i as i32 % with.w);
                let first = changed.min().expect("it is shown") as f32 / scale;
                assert!(first >= number, "{boost:?} starts at {first}, but {average} ends at {number}");
            }
        }
    }

    #[test]
    fn suggestions_follow_what_matters_most() {
        let mut app = start();
        click(&mut app, Act::Go(Screen::Suggestions));
        let pictures = [0, 1, 2].map(|i| {
            click(&mut app, Act::Goal(i));
            assert_eq!(app.opts.goal, i);
            show(&mut app, HEIGHT).px
        });
        assert!(pictures[0] != pictures[1] && pictures[1] != pictures[2]);
        app.key(Key::Escape);
        assert_eq!((app.screen, app.opts.goal), (Screen::Report, 2));
    }

    #[test]
    fn changes_are_against_the_games_before() {
        let mut app = start();
        click(&mut app, Act::Go(Screen::Changes));
        let compared = show(&mut app, HEIGHT).px;
        app.set_report(Some(sample::sessions().remove(0)), &[]);
        assert!(app.past.rows.is_empty() && show(&mut app, HEIGHT).px != compared);
        app.key(Key::Escape);
        assert_eq!(app.screen, Screen::Report);
        app.set_report(None, &[]);
        assert_eq!(app.past, Default::default());
        // The longest list and a reason still fit without scrolling.
        let mut s = sample::sessions().remove(0);
        (s.average, s.facts.upscaler) = (80, "XeSS".into());
        app.set_report(Some(s), &sample::sessions()[..1]);
        app.act(Act::Go(Screen::Changes));
        show(&mut app, HEIGHT);
        assert!(app.past.rows.len() == 9 && app.past.fix.is_some());
        assert!(124.0 + 9.0 * 34.0 + 80.0 + TOP <= HEIGHT, "the tip is cut off");
    }

    #[test]
    fn errors_are_shown_or_said_to_be_missing() {
        let mut app = start();
        click(&mut app, Act::Go(Screen::Errors));
        let mut pictures = vec![show(&mut app, HEIGHT).px];
        for errors in [Some(vec![]), None] {
            app.report.as_mut().unwrap().errors = errors;
            pictures.push(show(&mut app, HEIGHT).px);
        }
        assert!(pictures[0] != pictures[1] && pictures[1] != pictures[2] && pictures[0] != pictures[2]);
        app.key(Key::Escape);
        assert_eq!(app.screen, Screen::Report);
        // The longest list ends above the note at the bottom.
        assert!(TOP + 16.0 + 40.0 + 6.0 * 74.0 < HEIGHT - 14.0 - 24.0);
    }

    #[test]
    fn the_lines_of_a_report_have_room() {
        // The longest answers there are.
        let mut app = start();
        for what in ["Faster than usual, but it stuttered more", "Faster than usual, but less smooth", "Nothing to compare with yet"] {
            app.past.headline = what;
            show(&mut app, HEIGHT);
            let left = LEFT + font::width(Face::Text, S, "Changes") + 10.0;
            assert!(RIGHT - 18.0 - font::width(Face::Text, S, what) > left, "{what}");
        }
        for exported in [None, Some(true), Some(false)] {
            app.exported = exported;
            show(&mut app, HEIGHT);
            let r = |act| app.frame.hits.iter().find(|h| h.act == act).unwrap().r;
            assert!(r(Act::Export).y > r(Act::Go(Screen::Details)).bottom());
        }
    }

    #[test]
    fn a_game_can_be_searched_and_predicted() {
        let mut app = start();
        app.set_entries(sample::entries());
        click(&mut app, Act::Go(Screen::Sessions));
        click(&mut app, Act::Go(Screen::Expected));
        assert_eq!(app.matches().len(), app.groups().len(), "every game is listed at first");
        "LONG  name".chars().for_each(|c| app.type_char(c));
        assert_eq!(app.search, "LONG  name");
        let [g] = app.matches()[..] else { panic!("{:?}", app.matches()) };
        assert_eq!(app.groups()[g].0, "A Game With A Rather Long Name");
        let newest = app.groups()[g].1[0];
        // Enter asks Steam first, and then opens the first of all that was found.
        app.key(Key::Enter);
        assert_eq!((app.wants.expect, &app.steam), (None, &Steam::Asking));
        let (number, _) = app.wants.steam.take().unwrap();
        app.steam_said(number, Answer::Search(Steam::Found(vec![])));
        app.key(Key::Enter);
        assert_eq!((app.wants.expect, app.search.as_str()), (Some(newest), "A Game With A Rather Long Name"));
        // The window answers with a prediction. Typing on goes back to the list.
        app.expected = Some(crate::expect::predict("A", &sample::sessions()));
        let answer = show(&mut app, HEIGHT).px;
        app.key(Key::Backspace);
        assert!(app.expected.is_none() && show(&mut app, HEIGHT).px != answer);
        app.expected = Some(crate::expect::predict("A", &[]));
        app.key(Key::Escape);
        assert_eq!((app.screen, &app.expected), (Screen::Expected, &None));
        for c in "zzz".chars() {
            app.type_char(c);
        }
        app.wants.expect = None;
        assert!(app.matches().is_empty());
        app.key(Key::Enter);
        assert_eq!(app.wants.expect, None);
        (0..99).for_each(|_| app.type_char('a'));
        assert_eq!(app.search.chars().count(), SEARCH_MAX);
        app.key(Key::Escape);
        assert_eq!(app.screen, Screen::Sessions);
        // A click on a game does the same as Enter.
        app.search.clear();
        show(&mut app, HEIGHT);
        click(&mut app, Act::Go(Screen::Expected));
        click(&mut app, Act::Expect(1));
        assert_eq!(app.wants.expect, Some(app.groups()[1].1[0]));
    }

    #[test]
    fn every_game_on_steam_can_be_searched() {
        let title = |id, name: &str| Title { id, name: name.into() };
        let mut app = start();
        app.set_entries(sample::entries());
        click(&mut app, Act::Go(Screen::Sessions));
        click(&mut app, Act::Go(Screen::Expected));
        app.key(Key::Enter);
        assert_eq!(app.wants.steam, None, "nothing was typed");
        "sample".chars().for_each(|c| app.type_char(c));
        assert_eq!(app.wants.steam, None, "typing alone sends nothing");
        show(&mut app, HEIGHT);
        click(&mut app, Act::Online);
        let (old, what) = app.wants.steam.take().unwrap();
        assert_eq!(what, Ask::Search("sample".into()));
        show(&mut app, HEIGHT);
        // An answer to an older question does nothing.
        app.type_char('x');
        let found = Answer::Search(Steam::Found(vec![title(1, "SAMPLE GAME"), title(2, "Sample Two")]));
        app.steam_said(old, found.clone());
        assert_eq!(app.steam, Steam::Unasked);
        app.key(Key::Backspace);
        app.key(Key::Enter);
        let (number, _) = app.wants.steam.take().unwrap();
        app.steam_said(number, found);
        assert_eq!(app.online().len(), 2);
        show(&mut app, HEIGHT);
        click(&mut app, Act::Guess(1));
        let (number, what) = app.wants.steam.take().unwrap();
        assert_eq!(what, Ask::Specs(title(2, "Sample Two")));
        let waiting = show(&mut app, HEIGHT).px;
        app.steam_said(number, Answer::Specs(crate::steam::tests::sample()));
        app.key(Key::Enter);
        assert!(app.expected.as_ref().unwrap().guess && show(&mut app, HEIGHT).px != waiting);
        // Back goes to what was found, and not to the reports.
        app.key(Key::Escape);
        assert!(app.expected.is_none() && app.screen == Screen::Expected && app.online().len() == 2);
        app.steam_said(number, Answer::Specs(Default::default()));
        assert!(app.expected.is_none());
        app.steam = Steam::Failed;
        show(&mut app, HEIGHT);
        click(&mut app, Act::Online);
        assert_eq!(app.steam, Steam::Asking);
    }

    #[test]
    fn report_controls_work() {
        let mut app = start();
        // A click on a spike opens the page that explains it, and Back shows the whole report again.
        click(&mut app, Act::Mark(3));
        assert_eq!((app.screen, app.picked), (Screen::Stutters, 3));
        app.key(Key::Escape);
        assert_eq!(app.screen, Screen::Report);
        show(&mut app, HEIGHT);
        for to in [Screen::Suggestions, Screen::Changes, Screen::Errors, Screen::Details, Screen::Stutters] {
            click(&mut app, Act::Go(to));
            assert_eq!(app.screen, to);
            click(&mut app, Act::Go(Screen::Report));
        }
        click(&mut app, Act::Go(Screen::Stutters));
        click(&mut app, Act::Why(Cause::VideoMemory));
        assert_eq!((app.why, app.picked), (Some(Cause::VideoMemory), 4));
        click(&mut app, Act::Mark(2));
        assert_eq!((app.why, app.picked), (None, 2));
        click(&mut app, Act::Why(Cause::VideoMemory));
        click(&mut app, Act::Go(Screen::Report));
        assert_eq!(app.why, None);
        click(&mut app, Act::Go(Screen::Sessions));
        click(&mut app, Act::Session(2));
        assert_eq!((app.session, app.screen, app.wants.load), (2, Screen::Report, Some(2)));
        app.set_report(sample::sessions().pop(), &[]);
        show(&mut app, HEIGHT);
        assert!(app.picked < app.report.as_ref().unwrap().stutters.len());
        click(&mut app, Act::Go(Screen::Details));
        app.key(Key::Escape);
        assert_eq!(app.screen, Screen::Report);
    }

    #[test]
    fn a_menu_closes_on_a_second_click_and_on_a_click_elsewhere() {
        let mut app = start();
        click(&mut app, Act::Go(Screen::Settings));
        click(&mut app, Act::Open(Menu::Theme));
        assert!(app.menu.is_some());
        click(&mut app, Act::Open(Menu::Theme));
        assert!(app.menu.is_none());
        click(&mut app, Act::Open(Menu::Theme));
        app.pointer_down(5.0, 640.0);
        app.pointer_up(5.0, 640.0);
        assert!(app.menu.is_none());
    }

    #[test]
    fn a_long_list_of_reports_is_folded_by_game() {
        let mut app = start();
        app.set_entries(sample::entries());
        click(&mut app, Act::Go(Screen::Sessions));
        let rows = |app: &App| {
            let own = |a: Act| matches!(a, Act::Session(_) | Act::Group(_) | Act::More);
            app.frame.hits.iter().filter(|h| own(h.act)).map(|h| h.act).collect::<Vec<_>>()
        };
        let named: Vec<_> = app.groups().iter().map(|g| (g.0, g.1.len())).collect();
        assert_eq!(named, [("Sample Game", 20), ("Second Game", 7), ("A Game With A Rather Long Name", 7), ("Third Game", 6)]);
        let sessions = |ids: &[u16]| ids.iter().map(|&i| Act::Session(i)).collect::<Vec<_>>();
        let rest = [Act::Group(1), Act::Group(2), Act::Group(3)];
        assert_eq!(rows(&app), [&[Act::Group(0)][..], &sessions(&[0, 2, 4, 6, 8]), &[Act::More], &rest].concat());
        click(&mut app, Act::More);
        assert_eq!(rows(&app).len(), 24);
        app.wheel(200.0, 400.0, 9999.0);
        show(&mut app, HEIGHT);
        click(&mut app, Act::Group(3));
        assert_eq!((app.open, app.list_scroll, rows(&app).len()), (Some(3), 0.0, 10), "six are not worth folding");
        click(&mut app, Act::Group(3));
        assert_eq!((app.open, rows(&app).len()), (None, 4));
        // An older report is still in view when the list is opened again.
        app.session = 38;
        app.act(Act::Go(Screen::Sessions));
        show(&mut app, HEIGHT);
        assert!(app.all);
        let chosen = app.frame.hits.iter().find(|h| h.act == Act::Session(38)).unwrap();
        assert!(chosen.r.y >= app.frame.list.y && chosen.r.bottom() <= app.frame.list.bottom());
        app.key(Key::Escape);
        assert_eq!(app.screen, Screen::Report);
    }

    #[test]
    fn a_game_with_one_report_opens_at_once() {
        let mut app = start();
        click(&mut app, Act::Go(Screen::Sessions));
        assert_eq!(app.groups().len(), 2);
        click(&mut app, Act::Session(2));
        app.act(Act::Go(Screen::Sessions));
        assert_eq!((app.open, app.session), (None, 2));
    }

    #[test]
    fn attaching_is_shown_until_the_game_is_ready() {
        let mut app = start();
        app.act(Act::Go(Screen::Live));
        app.live = Live::default();
        let waiting = show(&mut app, HEIGHT).px;
        let mut seen = vec![waiting];
        for (looks, front) in [(1, true), (2, true), (2, false), (LOOKS, true)] {
            app.live = Live { attaching: "Sample Game".into(), looks, front, ..Default::default() };
            seen.push(show(&mut app, HEIGHT).px);
            assert!(!app.overlay_on() && app.frame.hits.iter().all(|h| h.act != Act::Record));
        }
        assert!((1..seen.len()).all(|i| !seen[..i].contains(&seen[i])));
    }

    #[test]
    fn the_live_graph_has_room_for_every_frame() {
        assert_eq!([&[][..], &[7.0], &[20.0, 3.0], &[20.1], &[36.0], &[5000.0]].map(graph_top), [20.0, 20.0, 20.0, 40.0, 40.0, 5120.0]);
        assert_eq!(graph_top(&[f32::INFINITY]), 10240.0);
        let mut long = vec![7.0; 100];
        assert_eq!(report_top(&long), (20.0, false));
        long[40] = 90.0;
        assert_eq!(report_top(&long), (160.0, false));
        long[60] = 2500.0;
        assert_eq!(report_top(&long), (160.0, true), "a freeze does not hide the other stutters");
        assert_eq!(report_top(&[]), (20.0, false));
        let mut app = start();
        app.act(Act::Go(Screen::Live));
        for history in [vec![], vec![7.0], vec![7.0; 2], vec![5000.0; HISTORY]] {
            app.live.history = history;
            show(&mut app, HEIGHT);
        }
    }

    #[test]
    fn the_overlay_can_be_dragged_and_snaps() {
        let mut app = start();
        click(&mut app, Act::Go(Screen::Overlay));
        drag(&mut app, Act::Move, 2000.0, 2000.0);
        assert_eq!((app.cfg().x, app.cfg().y, app.place()), (100, 100, Some(8)));
        let room = app.frame.area.w - app.frame.block.w;
        drag(&mut app, Act::Move, -room * 0.48, 0.0);
        assert_eq!(app.cfg().x, 50);
        drag(&mut app, Act::Move, -room * 0.2, 0.0);
        assert_eq!((app.cfg().x, app.place()), (30, None));
        click(&mut app, Act::Open(Menu::Place));
        click(&mut app, Act::Pick(Menu::Place, 2));
        assert_eq!((app.cfg().x, app.cfg().y), (100, 0));
        drag(&mut app, Act::Set(Slide::Seen), -2000.0, 0.0);
        assert_eq!(app.cfg().seen, 5);
    }

    #[test]
    fn presets_can_be_made_changed_and_removed() {
        let mut app = start();
        click(&mut app, Act::Go(Screen::Overlay));
        let before = app.opts.clone();
        click(&mut app, Act::New);
        click(&mut app, Act::Name);
        for _ in 0..NAME_MAX {
            app.key(Key::Backspace);
        }
        "Racing 漢 with a very long name".chars().for_each(|c| app.type_char(c));
        assert_eq!(app.preset().name, "Racing  with a very ");
        click(&mut app, Act::Go(Screen::Readings));
        drag(&mut app, Act::Grip(0), 0.0, 65.0);
        assert_eq!(app.cfg().order[..3], [1, 2, 0]);
        click(&mut app, Act::Flip(4));
        assert!(!app.cfg().shows(4));
        assert!(!app.saved_text().contains("Racing"), "unsaved edits must not be written");
        click(&mut app, Act::Go(Screen::Colours));
        click(&mut app, Act::Style(1));
        click(&mut app, Act::Swatch(6, 2));
        assert_eq!(app.cfg().colours, [0xffffff, 0xa6dfc8, 0xb4c9eb, 0xe6c798, 0xffffff, CORAL, 0x1b2740]);
        click(&mut app, Act::Open(Menu::Colour(1)));
        drag(&mut app, Act::Set(Slide::Light), -2000.0, 0.0);
        assert_eq!((app.cfg().colours[1], app.menu), (0, Some(Menu::Colour(1))));
        click(&mut app, Act::Go(Screen::Text));
        click(&mut app, Act::Font(1));
        click(&mut app, Act::Labels);
        click(&mut app, Act::Bold);
        click(&mut app, Act::Outline);
        click(&mut app, Act::Go(Screen::Layout));
        drag(&mut app, Act::Set(Slide::Columns), 2000.0, 0.0);
        assert!(app.cfg().bold && app.cfg().outline);
        assert_eq!((app.cfg().font, app.cfg().labels, app.cfg().cols), (Font::Plain, false, 6));
        click(&mut app, Act::Save);
        assert!(app.saved_text().contains("Racing"));
        click(&mut app, Act::Edit);
        click(&mut app, Act::ResetOrDelete);
        assert_eq!(app.opts, before);
    }

    #[test]
    fn cancel_and_reset_put_things_back() {
        let mut app = start();
        click(&mut app, Act::Go(Screen::Overlay));
        let before = app.opts.clone();
        click(&mut app, Act::Edit);
        click(&mut app, Act::Go(Screen::Readings));
        click(&mut app, Act::Flip(0));
        click(&mut app, Act::Cancel);
        assert_eq!(app.opts, before);
        click(&mut app, Act::Edit);
        click(&mut app, Act::Go(Screen::Readings));
        click(&mut app, Act::Flip(0));
        click(&mut app, Act::ResetOrDelete);
        assert_eq!(app.opts, before);
        click(&mut app, Act::Save);
        click(&mut app, Act::New);
        app.opts.presets[4].name = "  ".into();
        click(&mut app, Act::Save);
        assert_eq!(app.preset().name, "My preset");
        click(&mut app, Act::New);
        assert_eq!(app.preset().name, "My preset 2");
    }

    #[test]
    fn any_font_on_this_pc_can_be_chosen() {
        let mut app = start();
        click(&mut app, Act::Go(Screen::Overlay));
        assert!(app.fonts.is_empty());
        click(&mut app, Act::Edit);
        assert!(app.screen == Screen::Text && app.fonts.len() > 5);
        app.focus = Some(Act::Font(0));
        app.type_char('A');
        show(&mut app, HEIGHT);
        let chosen = app.font().unwrap();
        assert!(app.fonts[chosen - 2].to_lowercase().starts_with('a'));
        assert_eq!(app.cfg().font, Font::Installed(Family::new(&app.fonts[chosen - 2]).unwrap()));
        app.key(Key::Down);
        show(&mut app, HEIGHT);
        assert_eq!((app.font(), app.focus), (Some(chosen + 1), Some(Act::Font(chosen as u16 + 1))));
        spot(&app, Act::Font(chosen as u16 + 1));
        app.opts.presets[1].cfg.font = Font::Installed(Family::new("No Such Font").unwrap());
        show(&mut app, HEIGHT);
        assert_eq!(app.font(), None);
        click(&mut app, Act::Save);
        assert!(app.fonts.is_empty(), "the list is only kept while it is needed");
    }

    #[test]
    fn switching_every_reading_off_is_safe() {
        let mut app = start();
        click(&mut app, Act::Go(Screen::Overlay));
        click(&mut app, Act::Edit);
        app.opts.presets[1].cfg.on = 0;
        show(&mut app, HEIGHT);
        assert!(app.frame.hits.iter().all(|h| h.act != Act::Move));
    }

    #[test]
    fn everything_is_reachable_by_keyboard() {
        for screen in [Screen::Live, Screen::Report, Screen::Stutters, Screen::Details, Screen::Suggestions, Screen::Changes, Screen::Errors, Screen::Expected, Screen::Sessions, Screen::Overlay, Screen::Readings, Screen::Text, Screen::Colours, Screen::Layout, Screen::Settings] {
            let mut app = start();
            app.act(Act::Go(screen));
            show(&mut app, HEIGHT);
            let stops = app.frame.hits.iter().filter(|h| h.stop).count();
            let mut seen: Vec<Act> = vec![];
            for _ in 0..stops {
                app.key(Key::Tab);
                show(&mut app, HEIGHT);
                let focus = app.focus.unwrap();
                assert!(!seen.contains(&focus), "{focus:?} twice on {screen:?}");
                let (x, y) = spot(&app, focus);
                assert_eq!(app.hit(x, y), Some(focus), "{focus:?} is hidden on {screen:?}");
                seen.push(focus);
            }
        }
    }

    #[test]
    fn staying_open_when_closed_can_be_switched_off_and_on() {
        let mut app = start();
        click(&mut app, Act::Go(Screen::Settings));
        assert!(app.opts.tray);
        click(&mut app, Act::Tray);
        assert!(!app.opts.tray && app.saved_text().contains("\ntray=0\n"));
        click(&mut app, Act::Tray);
        assert!(app.opts.tray && app.saved_text().contains("\ntray=1\n"));
    }

    #[test]
    fn the_newest_version_is_looked_for_once_and_then_shown() {
        let mut app = start();
        app.act(Act::Go(Screen::Settings));
        show(&mut app, HEIGHT);
        assert!(!app.wants.look, "nothing is asked before the button is pressed");
        click(&mut app, Act::Update);
        assert!(app.wants.look && app.update == Update::Asking);
        app.wants = Default::default();
        click(&mut app, Act::Update);
        assert!(!app.wants.look, "one question at a time");
        app.update = Update::Newer("9.0.0".into());
        click(&mut app, Act::Update);
        assert!(app.wants.page && !app.wants.look);
        for state in [Update::Newest, Update::Failed] {
            (app.update, app.wants) = (state, Default::default());
            click(&mut app, Act::Update);
            assert!(app.wants.look && !app.wants.page);
        }
    }

    #[test]
    fn recording_by_default_can_be_switched_off_and_on() {
        let mut app = start();
        click(&mut app, Act::Go(Screen::Settings));
        assert!(app.opts.auto);
        click(&mut app, Act::Auto);
        assert!(!app.opts.auto && app.wants.orders && app.saved_text().contains("\nauto=0\n"));
        click(&mut app, Act::Auto);
        assert!(app.opts.auto && app.saved_text().contains("\nauto=1\n"));
    }

    #[test]
    fn keys_drive_menus_sliders_and_shortcuts() {
        let mut app = start();
        click(&mut app, Act::Go(Screen::Settings));
        app.focus = Some(Act::Open(Menu::Theme));
        app.key(Key::Enter);
        show(&mut app, HEIGHT);
        assert_eq!(app.focus, Some(Act::Pick(Menu::Theme, 0)));
        app.key(Key::Down);
        app.key(Key::Enter);
        assert_eq!((app.opts.theme, app.focus), (1, Some(Act::Open(Menu::Theme))));
        show(&mut app, HEIGHT);
        click(&mut app, Act::Shortcut(1));
        assert!(app.listen(Shortcut { mods: 0, key: b'A' }));
        assert!(app.listen(Shortcut { mods: 6, key: b'O' }), "a key used twice is ignored");
        assert_eq!(app.listening, Some(1));
        assert!(app.listen(Shortcut { mods: 2, key: 0x71 }));
        assert_eq!((app.opts.keys[1].name().as_str(), app.wants.keys), ("Ctrl + F2", true));
        app.act(Act::Go(Screen::Overlay));
        show(&mut app, HEIGHT);
        app.focus = Some(Act::Set(Slide::Size));
        app.key(Key::Right);
        app.key(Key::Up);
        assert_eq!(app.cfg().size, 18);
        app.key(Key::Home);
        assert_eq!(app.cfg().size, 10);
    }

    /// Times one full redraw: `.\build.ps1 test --release speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn speed() {
        use Screen::*;
        for screen in [Report, Overlay, Details, Settings] {
            let mut app = App::sample(Options::default());
            app.act(Act::Go(screen));
            let start = std::time::Instant::now();
            for _ in 0..200 {
                show(&mut app, HEIGHT);
            }
            println!("{screen:?}: {:.2} ms", start.elapsed().as_secs_f64() * 5.0);
        }
    }

    /// Saves pictures of every screen: `.\build.ps1 test shots -- --ignored`
    #[test]
    #[ignore]
    fn shots() {
        use Screen::*;
        let scale = 1.5;
        type Set = Box<dyn Fn(&mut App)>;
        let views: Vec<(&str, Set)> = vec![
            ("live", Box::new(|a| a.act(Act::Go(Live)))),
            ("live-stopped", Box::new(|a| {
                a.live.recording = false;
                a.act(Act::Go(Live));
            })),
            ("live-attaching", Box::new(|a| {
                a.live = crate::model::Live { attaching: "Sample Game".into(), looks: 2, front: true, ..Default::default() };
                a.act(Act::Go(Live));
            })),
            ("live-light", Box::new(|a| {
                a.opts.theme = 1;
                a.act(Act::Go(Live));
            })),
            ("reports", Box::new(|a| {
                a.set_entries(sample::entries());
                a.act(Act::Go(Sessions));
            })),
            ("live-exclusive", Box::new(|a| {
                (a.live.exclusive, a.inside) = (true, Inside::Ready);
                a.act(Act::Go(Live));
            })),
            ("live-loading", Box::new(|a| {
                a.live.loading = true;
                a.act(Act::Go(Live));
            })),
            ("live-skipped", Box::new(|a| {
                a.opts.ignored = vec!["javaw.exe".into()];
                a.live = crate::model::Live { skipped: "javaw.exe".into(), ..Default::default() };
                a.act(Act::Go(Live));
            })),
            ("overlay-exclusive", Box::new(|a| {
                (a.live.exclusive, a.inside) = (true, Inside::Ready);
                a.act(Act::Go(Overlay));
            })),
            ("live-inside", Box::new(|a| {
                (a.live.exclusive, a.inside) = (true, Inside::Drawing);
                a.act(Act::Go(Live));
            })),
            ("overlay-inside", Box::new(|a| {
                (a.live.exclusive, a.inside) = (true, Inside::Drawing);
                a.act(Act::Go(Overlay));
            })),
            ("whole-ready", Box::new(|a| {
                (a.live.exclusive, a.inside) = (true, Inside::Ready);
                a.act(Act::Go(Whole));
            })),
            ("whole-refused", Box::new(|a| {
                (a.live.exclusive, a.inside) = (true, Inside::Refused("Easy Anti-Cheat"));
                a.act(Act::Go(Whole));
            })),
            ("whole-inside", Box::new(|a| {
                (a.live.exclusive, a.inside) = (true, Inside::Drawing);
                a.opts.hooked = vec![a.live.path.clone()];
                a.act(Act::Go(Whole));
            })),
            ("whole-impossible", Box::new(|a| {
                (a.live.exclusive, a.inside) = (true, Inside::Impossible(Reason::Api("Direct3D 12")));
                a.act(Act::Go(Whole));
            })),
            ("report", Box::new(|_| {})),
            ("report-long", Box::new(|a| {
                let mut s = sample::sessions().remove(0);
                (s.average, s.boost) = (1288, ["DLSS upscaling", "XeSS 4x frame gen"].map(String::from));
                a.set_report(Some(s), &[]);
            })),
            ("stutters", Box::new(|a| a.act(Act::Go(Stutters)))),
            ("stutters-none", Box::new(|a| {
                let mut s = sample::sessions().remove(0);
                s.stutters.clear();
                a.set_report(Some(s), &[]);
                a.act(Act::Go(Stutters));
            })),
            ("details", Box::new(|a| a.act(Act::Go(Details)))),
            ("changes", Box::new(|a| a.act(Act::Go(Changes)))),
            ("changes-worse", Box::new(|a| {
                let mut s = sample::sessions().remove(0);
                (s.average, s.low, s.facts.maker, s.facts.times) = (84, 58, "Off".into(), 1.0);
                a.set_report(Some(s), &sample::sessions()[..1]);
                a.act(Act::Go(Changes));
            })),
            ("changes-first", Box::new(|a| {
                a.set_report(Some(sample::sessions().remove(0)), &[]);
                a.act(Act::Go(Changes));
            })),
            ("errors", Box::new(|a| a.act(Act::Go(Errors)))),
            ("errors-none", Box::new(|a| {
                a.report.as_mut().unwrap().errors = Some(vec![]);
                a.act(Act::Go(Errors));
            })),
            ("expected", Box::new(|a| {
                a.act(Act::Go(Expected));
                let more = || {
                    let mut s = sample::sessions();
                    (s[1].facts.maker, s[2].facts.maker) = ("Off".into(), "FSR 3x".into());
                    (s[1].average, s[2].average, s[2].facts.times) = (101, 176, 3.0);
                    s
                };
                a.act(Act::Expect(0));
                a.expected = Some(crate::expect::predict("Sample Game", &more()));
            })),
            ("expected-search", Box::new(|a| {
                a.set_entries(sample::entries());
                a.act(Act::Go(Expected));
                "game s".chars().for_each(|c| a.type_char(c));
            })),
            ("expected-none", Box::new(|a| {
                a.act(Act::Go(Expected));
                "portal".chars().for_each(|c| a.type_char(c));
            })),
            ("expected-steam", Box::new(|a| {
                a.set_entries(sample::entries());
                a.act(Act::Go(Expected));
                "game".chars().for_each(|c| a.type_char(c));
                let names = ["Game Dev Tycoon", "A Game of Thrones: The Board Game Digital Edition", "Game Corp DX"];
                a.steam = Steam::Found(names.iter().enumerate().map(|(id, n)| Title { id, name: n.to_string() }).collect());
            })),
            ("expected-guess", Box::new(|a| {
                a.act(Act::Go(Expected));
                "Hogwarts Legacy".chars().for_each(|c| a.type_char(c));
                a.expected = Some(crate::steam::tests::sample());
            })),
            ("live-waiting", Box::new(|a| {
                a.live = Default::default();
                a.act(Act::Go(Live));
            })),
            ("suggestions", Box::new(|a| a.act(Act::Go(Suggestions)))),
            ("suggestions-faster", Box::new(|a| {
                a.act(Act::Go(Suggestions));
                a.act(Act::Goal(0));
            })),
            ("suggestions-none", Box::new(|a| {
                a.act(Act::Go(Suggestions));
                a.act(Act::Goal(1));
                a.report.as_mut().unwrap().facts.vram = 85.0;
            })),
            ("overlay", Box::new(|a| a.act(Act::Go(Overlay)))),
            ("overlay-advanced", Box::new(|a| {
                a.act(Act::Go(Overlay));
                a.act(Act::Preset(0));
                a.act(Act::Open(Menu::Place));
            })),
            ("readings", Box::new(|a| {
                a.act(Act::New);
                a.opts.presets[4].cfg.colours = THEMES[1].1;
                (a.opts.presets[4].cfg.x, a.opts.presets[4].cfg.y, a.opts.presets[4].cfg.cols) = (100, 100, 2);
            })),
            ("text", Box::new(|a| {
                a.act(Act::New);
                a.focus = Some(Act::Font(0));
                a.type_char('C');
                a.act(Act::Outline);
                a.focus = None;
            })),
            ("colours", Box::new(|a| {
                a.act(Act::New);
                a.act(Act::Go(Colours));
                a.act(Act::Open(Menu::Colour(1)));
            })),
            ("layout", Box::new(|a| {
                a.act(Act::New);
                a.act(Act::Go(Layout));
            })),
            ("settings-newer", Box::new(|a| {
                a.update = Update::Newer("9.9.9".into());
                a.act(Act::Go(Settings));
            })),
            ("settings-newest", Box::new(|a| {
                (a.update, a.cannot_save) = (Update::Newest, true);
                a.act(Act::Go(Settings));
            })),
            ("settings", Box::new(|a| {
                a.act(Act::Go(Settings));
                a.act(Act::Open(Menu::Theme));
                a.taken[1] = true;
            })),
            ("light", Box::new(|a| {
                a.opts.theme = 1;
                a.outline = true;
                a.focus = Some(Act::Go(Changes));
            })),
        ];
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("shots");
        std::fs::create_dir_all(&folder).unwrap();
        let (w, h) = ((WIDTH * scale) as i32, (HEIGHT * scale) as i32);
        let mut sheet = Canvas::new(w * 5 + 96, h * 5 + 96, 1.0, Some(0x3a4a55));
        for (i, (name, set)) in views.into_iter().enumerate() {
            let mut app = start();
            set(&mut app);
            let mut c = Canvas::new(w, h, scale, Some(back(&app)));
            draw(&app, &mut c);
            save(&c, &folder.join(format!("{name}.png")));
            let i = i as i32;
            sheet.blit(&c, 16 + i % 5 * (w + 16), 16 + i / 5 * (h + 16), 255);
        }
        save(&sheet, &folder.join("all.png"));
    }

    fn save(c: &Canvas, to: &std::path::Path) {
        let mut e = png::Encoder::new(std::fs::File::create(to).unwrap(), c.w as u32, c.h as u32);
        e.set_color(png::ColorType::Rgb);
        let rgb: Vec<u8> = c.px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
        e.write_header().unwrap().write_image_data(&rgb).unwrap();
    }
}
