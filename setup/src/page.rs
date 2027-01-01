// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! What the installer shows and what its buttons do. Nothing here talks to Windows, so tests can
//! go through every page.
use crate::flow::{self, Flow, colour, ease};
use crate::font::{self, Face};
use crate::paint::{Canvas, LOGO, Rect};
use crate::work::{Before, Choices, Problem, VERSION};

pub const SIZE: f32 = 440.0;
pub const TITLE: f32 = 38.0;
const LEFT: f32 = 20.0;
const TEXT: f32 = 13.0;
/// The middle of the number: above the choices, and later alone.
const ABOVE: f32 = 112.0;
const ALONE: f32 = 176.0;
/// Where the choices start.
const LIST: f32 = 182.0;

/// How long the number flows, in seconds.
const LENGTH: f32 = 4.4;
/// When it is removed the ink is gone earlier, at this part of the way.
const GONE: f32 = 0.66;
/// The words go and come in this time.
const FADE: f32 = 0.7;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Minimise,
    Close,
    Go,
    Folder,
    Start,
    Desktop,
    Keys,
    Data,
    Open,
    Remove,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Page {
    Ready,
    Busy,
    Done,
    Failed(Problem),
}

/// What the window has to do after a click.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ask {
    Minimise,
    Close,
    Folder,
    /// Install or remove, on another thread.
    Work,
    Open,
}

#[derive(Clone, Copy)]
pub struct Ink {
    pub back: u32,
    text: u32,
    strong: u32,
    soft: u32,
    muted: u32,
    line: u32,
    pub lit: u32,
    pub hot: u32,
    off: u32,
    hover: u32,
}

const DARK: Ink = Ink {
    back: 0x151617, text: 0xeeeeee, strong: 0xffffff, soft: 0xb3b3b3, muted: 0xa3a5a7, line: 0x2a2c2e,
    lit: 0xf4f4f4, hot: 0xe8adaa, off: 0x74777a, hover: 0x2a2c2e,
};
const LIGHT: Ink = Ink {
    back: 0xf5f5f3, text: 0x1b1c1d, strong: 0x000000, soft: 0x4d5053, muted: 0x5b5e61, line: 0xdddedd,
    lit: 0x1b1c1d, hot: 0xb0413d, off: 0x85888b, hover: 0xececea,
};

impl Ink {
    /// The colours on their way to the background, for words that come and go.
    fn faded(&self, seen: f32) -> Self {
        let f = |c| colour(self.back, c, seen);
        Self {
            back: self.back, text: f(self.text), strong: f(self.strong), soft: f(self.soft), muted: f(self.muted),
            line: f(self.line), lit: f(self.lit), hot: f(self.hot), off: f(self.off), hover: f(self.hover),
        }
    }
}

pub struct Setup {
    pub page: Page,
    /// What was there when the button was pressed, while it goes.
    left: Page,
    pub removing: bool,
    pub before: Before,
    pub choices: Choices,
    pub folder: String,
    /// The Stream Deck software is on this PC.
    pub deck: bool,
    /// PerfDiag is open, and has to close first.
    pub running: bool,
    pub light: bool,
    /// Windows is set to show no animations.
    pub calm: bool,
    flow: Flow,
    /// How far the flow is, from 0 to 1, and how fast it goes. Less than 0 is backwards.
    way: f32,
    rate: f32,
    pub result: Option<Result<(), Problem>>,
    pub hits: Vec<(Act, Rect)>,
    pub hover: Option<Act>,
    pub press: Option<Act>,
    pub focus: Option<Act>,
    /// The part that does not move has to be drawn again.
    pub stale: bool,
}

fn numbers(version: &str) -> Vec<u32> {
    version.split('.').map(|v| v.parse().unwrap_or(0)).collect()
}

impl Setup {
    pub fn new(removing: bool, before: Before, folder: String, deck: bool, running: bool) -> Self {
        let fresh = before.version.is_none();
        // An update keeps the shortcuts that are there, and does not bring back a deleted one.
        let choices = Choices { start: fresh || before.start, desktop: before.desktop, keys: deck && fresh, data: false };
        let flow = Flow::new(before.version.as_deref().unwrap_or(VERSION), ABOVE);
        Self {
            page: Page::Ready,
            left: Page::Ready,
            removing,
            before,
            choices,
            folder,
            deck,
            running,
            light: false,
            calm: false,
            flow,
            way: 0.0,
            rate: 0.0,
            result: None,
            hits: vec![],
            hover: None,
            press: None,
            focus: None,
            stale: true,
        }
    }

    pub fn ink(&self) -> &'static Ink {
        if self.light { &LIGHT } else { &DARK }
    }

    /// Whether the next moment looks different from this one.
    pub fn moving(&self) -> bool {
        self.page == Page::Busy
    }

    fn end(&self) -> f32 {
        if self.removing { GONE } else { 1.0 }
    }

    /// Lets time pass. Returns true once, when an installation has just succeeded.
    pub fn advance(&mut self, seconds: f32) -> bool {
        if self.page != Page::Busy {
            return false;
        }
        let (aim, over) = match &self.result {
            // What was not done flows back to where it came from.
            Some(Err(_)) => (-1.5, self.way <= 0.0),
            Some(Ok(())) => (1.0, self.way >= self.end()),
            // The work is nearly always done by now. If not, the liquid slows down and waits for it.
            None => (((0.4 - self.way) / 0.15).clamp(0.0, 1.0), false),
        };
        if over || self.calm && self.result.is_some() {
            return match self.result.take() {
                Some(Err(problem)) => {
                    self.way = 0.0;
                    self.turn(Page::Failed(problem));
                    false
                }
                _ => {
                    self.way = 1.0;
                    self.flow.rest();
                    self.turn(Page::Done);
                    !self.removing
                }
            };
        }
        self.rate += (aim - self.rate) * (1.0 - (-seconds * 6.0).exp());
        let waiting = self.result.is_none() && self.way > 0.25;
        if !self.calm {
            self.way = (self.way + self.rate * seconds / LENGTH).min(self.end());
        }
        self.stale |= waiting || self.seen() > 0.0 || !self.hits.is_empty();
        false
    }

    /// How visible the words are while it flows.
    fn seen(&self) -> f32 {
        let fade = FADE / LENGTH;
        let back = matches!(self.result, Some(Err(_)));
        match () {
            _ if self.page != Page::Busy => 1.0,
            _ if self.way < fade => 1.0 - ease(self.way / fade),
            _ if back => 0.0,
            _ => ease((self.way - self.end() + fade) / fade),
        }
    }

    fn turn(&mut self, page: Page) {
        (self.page, self.stale) = (page, true);
        (self.hover, self.press, self.focus) = (None, None, None);
    }

    fn work(&mut self) -> Option<Ask> {
        self.left = self.page.clone();
        (self.way, self.rate, self.result) = (0.0, 1.0, None);
        self.flow.turn_into(if self.removing { "" } else { VERSION }, ALONE);
        self.turn(Page::Busy);
        Some(Ask::Work)
    }

    pub fn act(&mut self, act: Act) -> Option<Ask> {
        self.stale = true;
        match act {
            Act::Minimise => return Some(Ask::Minimise),
            // Half an app helps nobody, and the work only takes a moment.
            Act::Close => return (self.page != Page::Busy).then_some(Ask::Close),
            Act::Go => return self.work(),
            Act::Folder => return Some(Ask::Folder),
            Act::Start => self.choices.start ^= true,
            Act::Desktop => self.choices.desktop ^= true,
            Act::Keys => self.choices.keys ^= true,
            Act::Data => self.choices.data ^= true,
            Act::Open => return Some(Ask::Open),
            Act::Remove => {
                self.removing = true;
                self.turn(Page::Ready);
            }
        }
        None
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<Act> {
        self.hits.iter().rev().find(|h| h.1.has(x, y)).map(|h| h.0)
    }

    pub fn point(&mut self, at: Option<(f32, f32)>) {
        let hover = at.and_then(|(x, y)| self.hit(x, y));
        self.stale |= hover != self.hover;
        self.hover = hover;
    }

    pub fn down(&mut self) {
        (self.press, self.focus) = (self.hover, None);
        self.stale = true;
    }

    pub fn up(&mut self) -> Option<Ask> {
        self.stale = true;
        let press = self.press.take()?;
        if self.hover == Some(press) { self.act(press) } else { None }
    }

    /// Moves the focus, past the two buttons in the title bar, which have shortcuts of their own.
    pub fn tab(&mut self, back: bool) {
        let list: Vec<Act> = self.hits.iter().filter(|h| h.1.y >= TITLE).map(|h| h.0).collect();
        if list.is_empty() {
            return;
        }
        let n = list.len();
        let now = self.focus.and_then(|f| list.iter().position(|a| *a == f));
        let next = match now {
            None => if back { n - 1 } else { 0 },
            Some(i) => (i + if back { n - 1 } else { 1 }) % n,
        };
        (self.focus, self.stale) = (Some(list[next]), true);
    }

    /// Enter presses the button that has the focus, or else the filled one.
    pub fn enter(&mut self) -> Option<Ask> {
        let first = [Act::Go, Act::Open].into_iter().find(|a| self.hits.iter().any(|h| h.0 == *a));
        let last = (self.page == Page::Done).then_some(Act::Close);
        let act = self.focus.or(first).or(last)?;
        self.act(act)
    }

    pub fn escape(&mut self) -> Option<Ask> {
        self.act(Act::Close)
    }

    /// The two lines under the number, on the pages that have them.
    fn words(&self, page: &Page) -> (String, String) {
        let own = |a: &str, b: &str| (a.to_string(), b.to_string());
        match (page, self.removing) {
            (Page::Failed(p), true) => own("PerfDiag could not be removed", p),
            (Page::Failed(p), false) => own("PerfDiag could not be installed", p),
            (Page::Done, true) if !self.before.data => own("PerfDiag is removed", ""),
            (Page::Done, true) if self.choices.data => own("PerfDiag is removed", "Your settings and recordings are gone too."),
            (Page::Done, true) => own("PerfDiag is removed", "Your settings and recordings are still in its folder."),
            (Page::Done, _) => {
                let c = self.choices;
                let find = match () {
                    _ if c.keys => "Stream Deck asks you about the keys now.",
                    _ if c.start => "Find it in the Start menu.",
                    _ if c.desktop => "Find it on the desktop.",
                    _ => return ("PerfDiag is ready".into(), format!("It is in {}", self.folder)),
                };
                own("PerfDiag is ready", find)
            }
            _ => own("Remove PerfDiag", if self.running { "It is open and closes first." } else { "" }),
        }
    }

    fn go(&self, page: &Page) -> String {
        match (page, self.removing, &self.before.version) {
            (Page::Failed(_), ..) => "Try again".into(),
            (_, true, _) => "Remove".into(),
            (_, _, None) => "Install".into(),
            (_, _, Some(old)) if numbers(old) < numbers(VERSION) => format!("Update to {VERSION}"),
            (_, _, Some(old)) if numbers(old) == numbers(VERSION) => "Install again".into(),
            _ => format!("Go back to {VERSION}"),
        }
    }

    /// Draws the number, and returns the part of the picture that it changed.
    pub fn number(&self, c: &mut Canvas) -> flow::Area {
        self.flow.draw(c, self.way, self.ink().lit, self.ink().hot)
    }

    /// Draws everything but the number.
    pub fn draw(&mut self, c: &mut Canvas) {
        self.stale = false;
        let seen = self.seen();
        let busy = self.page == Page::Busy;
        let page = match self.page {
            Page::Busy if self.way < 0.5 => self.left.clone(),
            Page::Busy => Page::Done,
            _ => self.page.clone(),
        };
        let mut p = Pen { c, ink: *self.ink(), hover: self.hover, press: self.press, focus: self.focus, hits: vec![] };
        p.c.fill(Rect::new(0.0, 0.0, SIZE, SIZE), p.ink.back);
        p.title(!busy);
        if busy && self.result.is_none() && self.way > 0.25 {
            let ink = colour(p.ink.back, p.ink.muted, ease((self.way - 0.25) / 0.1));
            p.centre(TEXT, FOOT + BUTTON / 2.0, if self.running { "Closing PerfDiag first" } else { "Still copying" }, ink);
        }
        let fixed = p.hits.len();
        p.ink = p.ink.faded(seen);
        if seen > 0.0 {
            self.body(&mut p, &page);
        }
        if busy {
            // What is still fading cannot be clicked.
            p.hits.truncate(fixed);
        }
        self.hits = p.hits;
    }

    fn body(&self, p: &mut Pen, page: &Page) {
        let choose = *page == Page::Ready && !self.removing;
        if choose {
            let mut y = LIST;
            // An app that is installed already stays where it is.
            if self.before.version.is_none() {
                p.folder(y, &self.folder);
                y += ROW;
            }
            let c = self.choices;
            for (act, name, on) in [(Act::Start, "Start menu shortcut", c.start), (Act::Desktop, "Desktop shortcut", c.desktop), (Act::Keys, "Stream Deck keys", c.keys)] {
                if act != Act::Keys || self.deck {
                    p.switch(act, y, name, on);
                    y += ROW;
                }
            }
            p.c.rule(LEFT, y, SIZE - LEFT * 2.0, 1.0, p.ink.line);
        } else {
            let (title, line) = self.words(page);
            let top = if *page == Page::Done { ALONE } else { ABOVE } + 102.0;
            p.centre(16.0, top, &title, p.ink.text);
            let ink = if matches!(page, Page::Failed(_)) { p.ink.hot } else { p.ink.muted };
            for (i, part) in wrap(&line, SIZE - LEFT * 2.0).iter().enumerate() {
                p.centre(TEXT, top + 26.0 + i as f32 * 19.0, part, ink);
            }
            if self.removing && *page == Page::Ready && self.before.data {
                p.switch(Act::Data, 268.0, "Delete settings and recordings too", self.choices.data);
                p.c.rule(LEFT, 268.0 + ROW, SIZE - LEFT * 2.0, 1.0, p.ink.line);
            }
        }
        match page {
            Page::Done if self.removing => _ = p.fill(Act::Close, LEFT, "Close"),
            Page::Done => {
                let x = p.fill(Act::Open, LEFT, "Open PerfDiag");
                p.word(Act::Close, x + 20.0, "Close");
            }
            Page::Failed(_) => {
                let x = p.fill(Act::Go, LEFT, &self.go(page));
                p.word(Act::Close, x + 20.0, "Close");
            }
            _ => {
                let mut x = p.fill(Act::Go, LEFT, &self.go(page));
                if choose && self.before.version.is_some() {
                    x = p.word(Act::Remove, x + 20.0, "Remove");
                }
                if choose && self.running {
                    let room = SIZE - LEFT - x - 20.0;
                    let s = "PerfDiag closes first";
                    let wide = font::width(Face::Text, TEXT, s).min(room);
                    p.c.text_fit(TEXT, SIZE - LEFT - wide, FOOT + BUTTON / 2.0, room, s, p.ink.muted);
                }
            }
        }
    }
}

const ROW: f32 = 44.0;
const BUTTON: f32 = 32.0;
const FOOT: f32 = SIZE - LEFT - BUTTON;

fn wrap(line: &str, wide: f32) -> Vec<String> {
    let mut list = vec![String::new()];
    for word in line.split(' ') {
        let last = list.last_mut().unwrap();
        let longer = if last.is_empty() { word.to_string() } else { format!("{last} {word}") };
        if last.is_empty() || font::width(Face::Text, TEXT, &longer) <= wide {
            *last = longer;
        } else {
            list.push(word.into());
        }
    }
    list
}

struct Pen<'a> {
    c: &'a mut Canvas,
    ink: Ink,
    hover: Option<Act>,
    press: Option<Act>,
    focus: Option<Act>,
    hits: Vec<(Act, Rect)>,
}

impl Pen<'_> {
    /// Makes a part that can be clicked, and says whether the mouse is on it.
    fn hit(&mut self, act: Act, r: Rect) -> bool {
        // The last page has `Close` twice. The focus belongs to the lower one.
        if self.focus == Some(act) && r.y >= TITLE {
            self.c.frame(r.grow(3.0), 5.0, 1.5, self.ink.hot);
        }
        self.hits.push((act, r));
        self.hover == Some(act) && self.press.is_none_or(|p| p == act)
    }

    fn centre(&mut self, size: f32, mid: f32, s: &str, ink: u32) {
        let wide = font::width(Face::Text, size, s).min(SIZE - LEFT * 2.0);
        self.c.text_fit(size, (SIZE - wide) / 2.0, mid, SIZE - LEFT * 2.0, s, ink);
    }

    fn title(&mut self, can_close: bool) {
        let ink = self.ink;
        for (y, row) in LOGO.iter().enumerate() {
            for x in (0..13).filter(|x| row >> x & 1 == 1) {
                let at = |v: f32| v * 5.0 * 20.0 / 64.0;
                self.c.circle(24.0 + at(x as f32 - 6.0), TITLE / 2.0 + at(y as f32 - 3.5), 0.85, ink.lit);
            }
        }
        self.c.text(Face::Text, TEXT, 42.0, TITLE / 2.0, "Cal - PerfDiag setup", ink.text);
        for (act, x) in [(Act::Minimise, SIZE - 84.0), (Act::Close, SIZE - 42.0)] {
            if act == Act::Close && !can_close {
                continue;
            }
            let r = Rect::new(x, 0.0, 42.0, TITLE);
            let hot = self.hit(act, r);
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
    }

    fn fill(&mut self, act: Act, x: f32, s: &str) -> f32 {
        let r = Rect::new(x, FOOT, font::width(Face::Text, TEXT, s) + 36.0, BUTTON);
        let hot = self.hit(act, r);
        self.c.round(r, 4.0, self.ink.lit, if hot { 220 } else { 255 });
        self.c.text(Face::Text, TEXT, x + 18.0, r.mid(), s, self.ink.back);
        r.right()
    }

    fn word(&mut self, act: Act, x: f32, s: &str) -> f32 {
        let w = font::width(Face::Text, TEXT, s);
        let mid = FOOT + BUTTON / 2.0;
        let hot = self.hit(act, Rect::new(x - 6.0, mid - 14.0, w + 12.0, 28.0));
        self.c.text(Face::Text, TEXT, x, mid, s, if hot { self.ink.strong } else { self.ink.muted });
        x + w
    }

    fn row(&mut self, act: Act, y: f32, name: &str) -> (f32, bool) {
        self.c.rule(LEFT, y, SIZE - LEFT * 2.0, 1.0, self.ink.line);
        let r = Rect::new(LEFT - 8.0, y + 5.0, SIZE - LEFT * 2.0 + 16.0, ROW - 9.0);
        let hot = self.hit(act, r);
        if hot {
            self.c.round(r, 4.0, self.ink.hover, 255);
        }
        self.c.text(Face::Text, TEXT, LEFT, y + ROW / 2.0, name, self.ink.text);
        (y + ROW / 2.0, hot)
    }

    fn folder(&mut self, y: f32, folder: &str) {
        let (mid, hot) = self.row(Act::Folder, y, "Folder");
        let wide = font::width(Face::Text, TEXT, folder).min(310.0);
        self.c.text_fit(TEXT, SIZE - LEFT - wide, mid, 310.0, folder, if hot { self.ink.strong } else { self.ink.muted });
    }

    fn switch(&mut self, act: Act, y: f32, name: &str, on: bool) {
        let (mid, _) = self.row(act, y, name);
        let (a, b) = (SIZE - LEFT - 21.0, SIZE - LEFT - 5.0);
        let (big, small) = if on { (b, a) } else { (a, b) };
        self.c.circle(small, mid, 2.0, self.ink.off);
        self.c.circle(big, mid, 5.0, if on { self.ink.lit } else { self.ink.muted });
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn setup(version: Option<&str>, removing: bool) -> Setup {
        let there = version.is_some();
        let before = Before { version: version.map(Into::into), start: there, desktop: false, data: there };
        Setup::new(removing, before, r"C:\Program Files\Cal-PerfDiag".into(), true, false)
    }

    fn picture(s: &mut Setup, k: f32) -> Canvas {
        let mut c = Canvas::new((SIZE * k) as i32, (SIZE * k) as i32, k, Some(0));
        s.draw(&mut c);
        s.number(&mut c);
        c
    }

    fn click(s: &mut Setup, act: Act) -> Option<Ask> {
        picture(s, 1.0);
        let r = s.hits.iter().find(|h| h.0 == act).unwrap_or_else(|| panic!("{act:?} is not on {:?}", s.page)).1;
        s.point(Some((r.x + r.w / 2.0, r.mid())));
        s.down();
        s.up()
    }

    /// Lets time pass until nothing moves. Returns the seconds, and how often it said that it is done.
    fn wait(s: &mut Setup) -> (f32, usize) {
        let mut done = 0;
        for i in 0..240 * 12 {
            if !s.moving() {
                return (i as f32 / 240.0, done);
            }
            done += usize::from(s.advance(1.0 / 240.0));
        }
        panic!("it never comes to rest");
    }

    #[test]
    fn the_choices_are_there_before_installing() {
        let mut s = setup(None, false);
        assert!(s.choices == Choices { start: true, desktop: false, keys: true, data: false });
        click(&mut s, Act::Desktop);
        click(&mut s, Act::Start);
        click(&mut s, Act::Keys);
        assert!(s.choices == Choices { start: false, desktop: true, keys: false, data: false });
        assert_eq!(click(&mut s, Act::Folder), Some(Ask::Folder));
        assert_eq!(click(&mut s, Act::Go), Some(Ask::Work));
        // An installed app stays where it is, and keeps the shortcuts that it has.
        let mut s = setup(Some("0.2.0"), false);
        picture(&mut s, 1.0);
        assert!(s.hits.iter().all(|h| h.0 != Act::Folder) && s.choices.start && !s.choices.desktop);
        click(&mut s, Act::Desktop);
        assert!(s.choices.desktop);
        // Without the Stream Deck software there is nothing to choose.
        s.deck = false;
        picture(&mut s, 1.0);
        assert!(s.hits.iter().all(|h| h.0 != Act::Keys));
    }

    #[test]
    fn installing_flows_once_and_ends_ready() {
        let mut s = setup(Some("0.2.0"), false);
        assert_eq!(click(&mut s, Act::Go), Some(Ask::Work));
        s.result = Some(Ok(()));
        assert_eq!(s.escape(), None, "it cannot be closed halfway");
        let (time, done) = wait(&mut s);
        assert!((time - LENGTH).abs() < 0.05 && done == 1, "{time}");
        assert_eq!(click(&mut s, Act::Open), Some(Ask::Open));
    }

    #[test]
    fn slow_work_is_waited_for_without_a_jump() {
        let mut s = setup(None, false);
        s.act(Act::Go);
        let (mut old, mut most) = (s.way, 0.0f32);
        for i in 0..240 * 8 {
            if i == 240 * 6 {
                assert!(s.way > 0.3 && s.way < 0.42, "it waits where it is most liquid: {}", s.way);
                s.result = Some(Ok(()));
            }
            s.advance(1.0 / 240.0);
            most = most.max(s.way - old);
            assert!(s.way >= old);
            old = s.way;
        }
        assert!(most * 240.0 * LENGTH < 1.02, "it never hurries to catch up");
        wait(&mut s);
        assert_eq!(s.page, Page::Done);
    }

    #[test]
    fn a_problem_flows_back_and_can_be_tried_again() {
        for after in [5, 700] {
            let mut s = setup(None, false);
            s.act(Act::Go);
            (0..after).for_each(|_| _ = s.advance(1.0 / 240.0));
            s.result = Some(Err("The drive is full. Make some room and try again.".into()));
            assert_eq!(wait(&mut s).1, 0);
            assert!(matches!(s.page, Page::Failed(_)) && s.way == 0.0);
            assert_eq!(click(&mut s, Act::Go), Some(Ask::Work));
            s.result = Some(Ok(()));
            assert_eq!(wait(&mut s).1, 1);
        }
    }

    #[test]
    fn it_knows_what_is_installed() {
        for (version, button) in [(None, "Install"), (Some("0.2.0"), "Update to 0.5.5"), (Some(VERSION), "Install again"), (Some("0.10.0"), "Go back to 0.5.5")] {
            let mut s = setup(version, false);
            assert_eq!(s.go(&Page::Ready), button);
            picture(&mut s, 1.0);
            assert_eq!(s.hits.iter().any(|h| h.0 == Act::Remove), version.is_some());
        }
    }

    #[test]
    fn removing_lets_the_number_flow_away() {
        let mut s = setup(Some(VERSION), false);
        click(&mut s, Act::Remove);
        click(&mut s, Act::Data);
        assert!(s.choices.data);
        assert_eq!(click(&mut s, Act::Go), Some(Ask::Work));
        s.result = Some(Ok(()));
        assert_eq!(wait(&mut s).1, 0);
        let mut c = Canvas::new(440, 440, 1.0, Some(0));
        assert_eq!(s.number(&mut c), [0; 4], "no number is left");
        assert_eq!(click(&mut s, Act::Close), Some(Ask::Close));
    }

    #[test]
    fn without_animations_nothing_moves() {
        let mut s = setup(None, false);
        s.calm = true;
        s.act(Act::Go);
        s.advance(0.5);
        assert_eq!(s.way, 0.0);
        s.result = Some(Ok(()));
        assert!(s.advance(0.01) && !s.moving() && s.page == Page::Done);
    }

    #[test]
    fn every_page_works_with_the_keyboard_and_fits() {
        for (version, removing) in [(None, false), (Some("0.2.0"), false), (Some("0.10.0"), false), (Some(VERSION), true)] {
            for page in [Page::Ready, Page::Done, Page::Failed("The drive is full.".into())] {
                let mut s = setup(version, removing);
                (s.page, s.running) = (page, true);
                picture(&mut s, 1.0);
                for (act, r) in &s.hits {
                    assert!(r.x >= 0.0 && r.right() <= SIZE && r.bottom() <= SIZE, "{act:?}");
                    assert!(s.hits.iter().all(|o| o.1 == *r || o.1.meet(r).w * o.1.meet(r).h == 0.0), "{act:?} is covered");
                }
                let mut seen = vec![];
                loop {
                    s.tab(false);
                    picture(&mut s, 1.5);
                    if seen.contains(&s.focus) {
                        break;
                    }
                    seen.push(s.focus);
                }
                assert!(!seen.is_empty() && seen[0] == s.focus);
                s.tab(true);
                assert_eq!(s.focus, *seen.last().unwrap());
            }
        }
    }

    fn save(name: &str, c: &Canvas) {
        let folder = std::path::PathBuf::from(std::env::var_os("CAL_SHOTS").expect("CAL_SHOTS says where to"));
        let file = std::fs::File::create(folder.join(name)).unwrap();
        let mut e = png::Encoder::new(file, c.w as u32, c.h as u32);
        e.set_color(png::ColorType::Rgb);
        let rgb: Vec<u8> = c.px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
        e.write_header().unwrap().write_image_data(&rgb).unwrap();
    }

    /// Saves every page next to each other: `CAL_SHOTS` is the folder to put it in.
    #[test]
    #[ignore]
    fn sheet() {
        let mut list: Vec<Setup> = vec![];
        let mut add = |version, removing, page: Page, light, change: fn(&mut Setup)| {
            let mut s = setup(version, removing);
            s.light = light;
            if page == Page::Done {
                s.act(Act::Go);
                s.way = 1.0;
            }
            s.page = page;
            change(&mut s);
            list.push(s);
        };
        add(None, false, Page::Ready, false, |_| {});
        add(None, false, Page::Ready, false, |s| (s.hover, s.focus, s.choices.desktop) = (Some(Act::Folder), Some(Act::Desktop), true));
        add(None, false, Page::Done, false, |s| s.choices.keys = false);
        add(None, false, Page::Failed("PerfDiag did not close. Quit it from the icon by the clock and try again.".into()), false, |_| {});
        add(Some("0.2.0"), false, Page::Ready, true, |s| s.running = true);
        add(Some(VERSION), false, Page::Ready, true, |_| {});
        add(Some(VERSION), true, Page::Ready, true, |s| s.running = true);
        add(Some(VERSION), true, Page::Done, true, |_| {});
        let mut all = Canvas::new(450 * 4, 450 * 2, 1.0, Some(0x808080));
        for (i, s) in list.iter_mut().enumerate() {
            let one = picture(s, 1.0);
            all.blit(&one, i as i32 % 4 * 450, i as i32 / 4 * 450, 255);
        }
        save("sheet.png", &all);
    }

    /// Saves moments of an update and of a removal, to look at the movement without playing it.
    #[test]
    #[ignore]
    fn film() {
        for (name, version, removing) in [("film-install.png", Some("0.2.0"), false), ("film-remove.png", Some(VERSION), true)] {
            let mut s = setup(version, removing);
            s.act(Act::Go);
            s.result = Some(Ok(()));
            let mut strip = Canvas::new(330 * 6, 330 * 4, 1.0, Some(0));
            for i in 0..24 {
                strip.blit(&picture(&mut s, 0.745), i % 6 * 330, i / 6 * 330, 255);
                (0..if removing { 32 } else { 46 }).for_each(|_| _ = s.advance(1.0 / 240.0));
            }
            save(name, &strip);
        }
    }

    /// The README's picture of the installer at work, which plays by itself, and a still one for
    /// people who asked for less motion.
    #[test]
    #[ignore = "writes a picture for README.md"]
    fn readme() {
        use crate::board::*;
        const K: f32 = 1.5;
        const RATE: usize = 60;
        let mut c = Canvas::new((W * K) as i32, (570.0 * K) as i32, K, None);
        let all = Rect::new(0.0, 0.0, W, 570.0);
        c.round(all, 12.0, PANEL, 255);
        c.frame(all, 12.0, 1.0, crate::board::LINE);
        head(&mut c, "Installer");
        let at = Rect::new(crate::board::LEFT, 94.0, SIZE, SIZE);
        let cards = [
            ("You choose first", "The folder, the Start menu, the desktop and the Stream Deck keys."),
            ("It updates in place", "It closes PerfDiag for you, and your settings and recordings stay."),
            ("It leaves cleanly", "Remove it in Windows' settings. Your recordings stay unless you say otherwise."),
        ];
        for (i, (title, text)) in cards.into_iter().enumerate() {
            let (x, y) = (at.right() + 36.0, 124.0 + i as f32 * 134.0);
            c.circle(x + 5.0, y, 5.0, LIT);
            say(&mut c, 22.0, x + 24.0, y, title, LIT);
            wrap(&mut c, 17.0, x + 24.0, y + 32.0, RIGHT - x - 24.0, text, MUTED);
        }
        let mut s = setup(None, false);
        s.choices.keys = false;
        let mut show = |s: &mut Setup| {
            c.blit(&picture(s, K), (at.x * K) as i32, (at.y * K) as i32, 255);
            c.corners(at, 8.0, PANEL);
            c.frame(at, 8.0, 1.0, 0x3a3c3e);
            bytes(&c)
        };
        // Each picture, and how many 60ths of a second it stays.
        let mut film = vec![(show(&mut s), 60)];
        s.hover = Some(Act::Desktop);
        film.push((show(&mut s), 24));
        s.choices.desktop = true;
        film.push((show(&mut s), 42));
        s.hover = Some(Act::Go);
        film.push((show(&mut s), 24));
        let still = film[2].0.clone();
        s.act(Act::Go);
        s.result = Some(Ok(()));
        while s.moving() {
            s.advance(1.0 / RATE as f32);
            film.push((show(&mut s), 1));
        }
        film.last_mut().unwrap().1 = 150;
        let size = (c.w as usize, c.h as usize);
        animate("installer", size, &film);
        animate("installer-still", size, &[(still, 1)]);
    }

    /// Saves pictures that play by themselves, with at most 256 colours. Only what changes is kept.
    fn animate(name: &str, (w, h): (usize, usize), film: &[(Vec<[u8; 4]>, u16)]) {
        use std::collections::HashMap;
        let mut count: HashMap<[u8; 4], usize> = HashMap::new();
        film.iter().flat_map(|f| &f.0).for_each(|p| *count.entry(*p).or_default() += 1);
        // Close colours become the one of them that is there most.
        let near = |p: [u8; 4], step: u8| p.map(|v| v / step);
        let (step, best) = (1..).find_map(|step| {
            let mut best: HashMap<[u8; 4], ([u8; 4], usize)> = HashMap::new();
            for (p, n) in &count {
                let b = best.entry(near(*p, step)).or_insert((*p, 0));
                if (*n, *p) > (b.1, b.0) {
                    *b = (*p, *n);
                }
            }
            (best.len() <= 256).then_some((step, best))
        }).unwrap();
        // See-through colours come first, so that the list of them is short.
        let mut list: Vec<_> = best.iter().map(|(k, v)| (v.0[3], *k, v.0)).collect();
        list.sort();
        let index: HashMap<_, _> = list.iter().enumerate().map(|(i, l)| (l.1, i as u8)).collect();
        let own: HashMap<_, _> = count.keys().map(|p| (*p, index[&near(*p, step)])).collect();
        let file = std::fs::File::create(crate::board::folder().join(name).with_extension("png")).unwrap();
        let mut e = png::Encoder::new(file, w as u32, h as u32);
        e.set_color(png::ColorType::Indexed);
        e.set_palette(list.iter().flat_map(|l| [l.2[0], l.2[1], l.2[2]]).collect::<Vec<u8>>());
        e.set_trns(list.iter().map(|l| l.0).take_while(|a| *a < 255).collect::<Vec<u8>>());
        e.set_compression(png::Compression::High);
        e.set_filter(png::Filter::NoFilter);
        if film.len() > 1 {
            e.set_animated(film.len() as u32, 0).unwrap();
            e.set_blend_op(png::BlendOp::Source).unwrap();
        }
        let mut e = e.write_header().unwrap();
        let mut old: Vec<u8> = vec![];
        for (picture, long) in film {
            let new: Vec<u8> = picture.iter().map(|p| own[p]).collect();
            let mut b = [0, 0, w, h];
            if !old.is_empty() {
                b = [w, h, 0, 0];
                for (i, _) in new.iter().zip(&old).enumerate().filter(|(_, (a, b))| a != b) {
                    let (x, y) = (i % w, i / w);
                    b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
                }
                if b[2] == 0 {
                    b = [0, 0, 1, 1];
                }
                e.set_frame_position(0, 0).unwrap();
                e.set_frame_dimension((b[2] - b[0]) as u32, (b[3] - b[1]) as u32).unwrap();
                e.set_frame_position(b[0] as u32, b[1] as u32).unwrap();
            }
            if film.len() > 1 {
                e.set_frame_delay(*long, 60).unwrap();
            }
            let part: Vec<u8> = (b[1]..b[3]).flat_map(|y| new[y * w + b[0]..y * w + b[2]].iter().copied()).collect();
            e.write_image_data(&part).unwrap();
            old = new;
        }
        e.finish().unwrap();
        println!("{name}: {} pictures, {} colours, steps of {step}", film.len(), list.len());
    }
}
