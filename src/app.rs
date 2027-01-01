// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! State and behaviour. Nothing here knows about Windows or pixels.
use crate::advice::STABILITY;
use crate::expect::Expected;
use crate::history::{self, Past};
use crate::model::{Live, *};
use crate::inject::Inside;
use crate::paint::Rect;
use crate::steam::{Answer, Ask, Steam, Title};
use crate::update::Update;
use crate::{font, fonts, store};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Screen {
    Live,
    /// The result of a game, and a menu of everything there is to know about it.
    Report,
    /// Every stutter, with what was behind it.
    Stutters,
    Details,
    /// Settings to try.
    Suggestions,
    /// What changed since earlier games of the same title.
    Changes,
    /// Errors from the game's own logs.
    Errors,
    /// How a game will probably run, with a search for it.
    Expected,
    /// The list of past reports.
    Sessions,
    Overlay,
    /// What can be done when the game has the whole screen to itself.
    Whole,
    Readings,
    Text,
    Colours,
    Layout,
    Settings,
    Ignored,
}
use Screen::*;

impl Screen {
    pub fn editing(self) -> bool {
        matches!(self, Readings | Text | Colours | Layout)
    }
    /// The tab this screen belongs to.
    pub fn tab(self) -> Screen {
        match self {
            Stutters | Details | Suggestions | Changes | Errors | Expected | Sessions => Report,
            Ignored => Settings,
            Whole => Overlay,
            s if s.editing() => Overlay,
            s => s,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Menu {
    Place,
    Sensitivity,
    Keep,
    Theme,
    /// The colour mixer for one colour row.
    Colour(u8),
}

pub const SENSITIVITY: [&str; 3] = ["Low", "Normal", "High"];
pub const KEEP: [&str; 3] = ["30 days", "90 days", "Always"];
pub const THEME: [&str; 3] = ["Dark", "Light", "Match Windows"];
pub const PLACES: [&str; 9] = [
    "Top left", "Top centre", "Top right", "Middle left", "Centre", "Middle right", "Bottom left", "Bottom centre",
    "Bottom right",
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Slide {
    Columns,
    Size,
    Gap,
    Pad,
    Round,
    Back,
    Seen,
    Hue,
    Strength,
    Light,
}

impl Slide {
    pub fn range(self) -> (u16, u16) {
        match self {
            Slide::Columns => (1, 6),
            Slide::Size => (10, 40),
            Slide::Gap => (0, 12),
            Slide::Pad => (0, 24),
            Slide::Round => (0, 20),
            Slide::Seen => (5, 100),
            Slide::Hue => (0, 359),
            _ => (0, 100),
        }
    }
}

/// Everything that can be clicked, dragged or focused.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    /// Swallows clicks, such as the empty parts of an open menu.
    Nothing,
    Minimise,
    Close,
    Go(Screen),
    Record,
    Open(Menu),
    Pick(Menu, u8),
    Mark(u16),
    /// Shows or hides the reports of one game, by its place in `App::groups`.
    Group(u16),
    /// Shows the older reports of the open game too.
    More,
    /// Opens a report, by its place in the list.
    Session(u16),
    Export,
    /// Chooses what matters most, by its place in `advice::GOALS`.
    Goal(u8),
    /// The field to search for a game in.
    Search,
    /// Asks how a game will run, by its place in `App::groups`.
    Expect(u16),
    /// Search all games on Steam.
    Online,
    /// Guess how one of the games that Steam found will run.
    Guess(u16),
    /// Starts again with admin rights.
    Allow,
    NotGame,
    Unignore(u16),
    Why(Cause),
    Show,
    /// Allows the overlay inside this game, or stops it.
    Hook,
    Auto,
    Tray,
    Preset(u16),
    Edit,
    New,
    Save,
    Cancel,
    ResetOrDelete,
    Name,
    Move,
    Grip(u8),
    Flip(u8),
    Style(u8),
    Swatch(u8, u8),
    /// By its place in the list, where the app's own two come first.
    Font(u16),
    Bold,
    Outline,
    Labels,
    Set(Slide),
    Shortcut(u8),
    /// Asks GitHub for a newer version, or shows the one that was found.
    Update,
    Scroll,
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub act: Act,
    pub r: Rect,
    /// The part of the window where this can be clicked.
    pub clip: Rect,
    /// Whether Tab stops here.
    pub stop: bool,
}

/// What the last drawing left on screen.
#[derive(Default)]
pub struct Frame {
    pub hits: Vec<Hit>,
    pub list: Rect,
    pub list_h: f32,
    pub body: Rect,
    pub body_h: f32,
    /// Where the overlay can move in the preview, and its size there.
    pub area: Rect,
    pub block: Rect,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shortcut {
    /// 1 Alt, 2 Ctrl, 4 Shift, as Windows counts them.
    pub mods: u8,
    pub key: u8,
}

impl Shortcut {
    pub fn valid(self) -> bool {
        match self.key {
            b'A'..=b'Z' | b'0'..=b'9' => self.mods & 3 != 0,
            0x70..=0x7a => true,
            _ => false,
        }
    }
    pub fn name(self) -> String {
        let mut s = String::new();
        for (bit, name) in [(2, "Ctrl + "), (1, "Alt + "), (4, "Shift + ")] {
            if self.mods & bit != 0 {
                s += name;
            }
        }
        match self.key {
            0x70.. => s + &format!("F{}", self.key - 0x6f),
            k => s + (k as char).encode_utf8(&mut [0; 4]),
        }
    }
}

pub const SHORTCUTS: [&str; 3] = ["Show or hide overlay", "Next preset", "Move overlay while in game"];

/// Everything that is saved.
#[derive(Clone, PartialEq, Debug)]
pub struct Options {
    pub show: bool,
    pub auto: bool,
    /// Closing the window leaves the app running behind a tray icon.
    pub tray: bool,
    pub sensitivity: u8,
    pub keep: u8,
    pub theme: u8,
    /// What suggestions are made for, by its place in `advice::GOALS`.
    pub goal: u8,
    pub keys: [Shortcut; 3],
    pub presets: Vec<Preset>,
    pub current: usize,
    /// Window position in pixels and height in window units.
    pub at: Option<(i32, i32)>,
    pub height: u16,
    /// File names of apps that are not games.
    pub ignored: Vec<String>,
    /// Games where the overlay may show although a strict anti-cheat is running.
    pub allowed: Vec<String>,
    /// Games that the overlay may be loaded into, by their whole path: many games share a file name.
    pub hooked: Vec<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            show: true,
            auto: true,
            tray: true,
            sensitivity: 1,
            keep: 1,
            theme: 0,
            goal: STABILITY,
            keys: (*b"OPM").map(|key| Shortcut { mods: 6, key }),
            presets: presets(),
            current: 1,
            at: None,
            height: HEIGHT as u16,
            ignored: vec![],
            allowed: vec![],
            hooked: vec![],
        }
    }
}

pub const WIDTH: f32 = 440.0;
pub const HEIGHT: f32 = 660.0;
pub const LIST_ROW: f32 = 30.0;
pub const PRESET_ROW: f32 = 34.0;
pub const NAME_MAX: usize = 20;
pub const SEARCH_MAX: usize = 40;
/// Reports shown for a game until the rest are asked for.
const FEW: usize = 5;

/// Things only the window can do.
#[derive(Default, Debug, PartialEq)]
pub struct Wants {
    pub draw: bool,
    pub overlay: bool,
    pub minimise: bool,
    pub close: bool,
    pub keys: bool,
    /// A session to read and analyse, by its place in the list.
    pub load: Option<usize>,
    /// A game to predict, by the place of its newest session.
    pub expect: Option<usize>,
    /// Something to ask Steam, with the number that its answer has to bring back.
    pub steam: Option<(u32, Ask)>,
    pub export: bool,
    pub elevate: bool,
    /// Ask GitHub for the newest version.
    pub look: bool,
    /// Show the newest release in the browser.
    pub page: bool,
    /// Capture has to hear about a changed setting.
    pub orders: bool,
    pub record: Option<bool>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key {
    Tab,
    BackTab,
    Enter,
    Space,
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Delete,
    Backspace,
}

pub struct App {
    pub screen: Screen,
    pub opts: Options,
    /// The recorded sessions, newest first.
    pub entries: Vec<Entry>,
    pub session: usize,
    /// The game whose reports are shown in the list, by its place in `groups`.
    pub open: Option<usize>,
    /// Whether all of that game's reports are shown, and not only the newest.
    pub all: bool,
    /// The chosen session. Only this one is kept in memory.
    pub report: Option<Session>,
    /// Names of the fonts on this PC, while the preset editor is open.
    pub fonts: Vec<String>,
    pub live: Live,
    pub demo: Live,
    /// Whether the last export worked.
    pub exported: Option<bool>,
    /// The open report against earlier ones of the same game.
    pub past: Past,
    pub picked: usize,
    pub why: Option<Cause>,
    pub menu: Option<Menu>,
    pub hover: Option<Act>,
    pub focus: Option<Act>,
    /// Focus outlines only show once the keyboard is used.
    pub outline: bool,
    pub press: Option<Act>,
    pub scroll: f32,
    pub list_scroll: f32,
    pub frame: Frame,
    pub listening: Option<u8>,
    pub taken: [bool; 3],
    pub system_light: bool,
    pub cannot_save: bool,
    /// Hue, strength and brightness while the colour mixer is open.
    pub mix: [u16; 3],
    pub caret: usize,
    /// What is typed into the search for a game.
    pub search: String,
    pub expected: Option<Expected>,
    pub steam: Steam,
    /// Counts what was asked. Answers to anything older are of no use any more.
    asked: u32,
    /// Unlocked for dragging over a game.
    pub unlocked: bool,
    /// How it stands with the overlay inside the game.
    pub inside: Inside,
    pub update: Update,
    pub wants: Wants,
    before: Option<(Vec<Preset>, usize)>,
    grab: (f32, f32),
}

impl App {
    pub fn new(opts: Options) -> Self {
        Self {
            screen: Live,
            picked: 0,
            entries: vec![],
            opts,
            session: 0,
            open: None,
            all: false,
            report: None,
            past: Past::default(),
            fonts: vec![],
            live: Default::default(),
            demo: sample::live(),
            exported: None,
            why: None,
            menu: None,
            hover: None,
            focus: None,
            outline: false,
            press: None,
            scroll: 0.0,
            list_scroll: 0.0,
            frame: Frame::default(),
            listening: None,
            taken: [false; 3],
            system_light: false,
            cannot_save: false,
            mix: [0; 3],
            caret: 0,
            search: String::new(),
            expected: None,
            steam: Steam::default(),
            asked: 0,
            unlocked: false,
            inside: Inside::default(),
            update: Update::default(),
            wants: Wants::default(),
            before: None,
            grab: (0.0, 0.0),
        }
    }

    /// The app as it looks after a few games.
    #[cfg(test)]
    pub fn sample(opts: Options) -> Self {
        let mut app = Self::new(opts);
        let mut sessions = sample::sessions();
        let entry = |s: &Session| s.title.split_once(", ").map(|(game, when)| Entry { game: game.into(), when: when.into() });
        app.set_entries(sessions.iter().filter_map(entry).collect());
        app.set_report(Some(sessions.remove(0)), &sessions[..1]);
        app.live = sample::live();
        app.screen = Report;
        app
    }

    /// `before` has earlier games of the same title, the newest first.
    pub fn set_report(&mut self, report: Option<Session>, before: &[Session]) {
        self.past = report.as_ref().map(|r| history::compare(r, before)).unwrap_or_default();
        self.picked = report.as_ref().map_or(0, Session::worst);
        self.report = report;
        self.why = None;
        self.exported = None;
        self.wants.draw = true;
    }

    /// Takes in a new list of reports, and chooses the newest.
    pub fn set_entries(&mut self, entries: Vec<Entry>) {
        self.entries = entries;
        (self.session, self.open, self.all) = (0, None, false);
        self.expected = None;
    }

    /// Each game with the places of its reports. The game played last comes first.
    pub fn groups(&self) -> Vec<(&str, Vec<usize>)> {
        let mut all: Vec<(&str, Vec<usize>)> = vec![];
        for (i, e) in self.entries.iter().enumerate() {
            match all.iter_mut().find(|g| g.0 == e.game) {
                Some(g) => g.1.push(i),
                None => all.push((&e.game, vec![i])),
            }
        }
        all
    }

    /// The games that have every typed word in their name, by their place in `groups`.
    pub fn matches(&self) -> Vec<usize> {
        let words: Vec<String> = self.search.split_whitespace().map(str::to_lowercase).collect();
        let fits = |game: &str| words.iter().all(|w| game.to_lowercase().contains(w));
        self.groups().iter().enumerate().filter(|(_, g)| fits(g.0)).map(|(i, _)| i).collect()
    }

    /// The games that Steam found. Recorded ones stay in, because their recordings can be too short.
    pub fn online(&self) -> &[Title] {
        if let Steam::Found(all) = &self.steam { all } else { &[] }
    }

    /// An answer that is still on its way is not wanted any more.
    fn forget(&mut self) {
        self.asked += 1;
        self.wants.steam = None;
        if self.steam == Steam::Asking {
            self.steam = Steam::Unasked;
        }
    }

    fn ask(&mut self, what: Ask) {
        self.forget();
        self.wants.steam = Some((self.asked, what));
    }

    /// Takes in what Steam said, if it is still the question.
    pub fn steam_said(&mut self, number: u32, answer: Answer) {
        if number != self.asked {
            return;
        }
        match answer {
            Answer::Search(found) => self.steam = found,
            Answer::Specs(e) => self.expected = Some(e),
        }
        self.wants.draw = true;
    }

    /// How many of a game's reports to list while it is open.
    pub fn listed(&self, count: usize) -> usize {
        // A line that says "Show 1 more" would take as much room as the report itself.
        if self.all || count <= FEW + 1 { count } else { FEW }
    }

    /// Figures for the overlay preview.
    pub fn preview(&self) -> &Live {
        if self.live.game.is_empty() { &self.demo } else { &self.live }
    }

    /// The strict anti-cheat that keeps the overlay off in this game, until the user allows it.
    pub fn blocked(&self) -> Option<&'static str> {
        self.live.guard.filter(|_| !self.live.game.is_empty() && !self.opts.allowed.contains(&self.live.exe))
    }

    /// The place in the ignored list of the app that is in use but skipped.
    pub fn skipped(&self) -> Option<u16> {
        let at = self.opts.ignored.iter().position(|i| i.eq_ignore_ascii_case(&self.live.skipped));
        at.filter(|_| self.live.game.is_empty()).map(|i| i as u16)
    }

    /// Whether the overlay is on, but its window cannot be seen because the game has the screen to itself.
    pub fn alone(&self) -> bool {
        self.opts.show && self.live.exclusive && !self.live.game.is_empty() && self.blocked().is_none()
    }

    /// Whether the overlay is on but cannot be seen at all, not even inside the game.
    #[cfg(test)]
    pub fn covered(&self) -> bool {
        self.alone() && self.inside != Inside::Drawing
    }

    /// Whether the user allowed loading the overlay into this game.
    pub fn hooked(&self) -> bool {
        !self.live.path.is_empty() && self.opts.hooked.iter().any(|p| p.to_lowercase() == self.live.path.to_lowercase())
    }

    /// Whether the overlay belongs on screen right now. The game does not have to be in use, only
    /// in view.
    pub fn overlay_on(&self) -> bool {
        self.opts.show && !self.live.game.is_empty() && self.live.visible && self.blocked().is_none()
    }

    /// Whether the overlay's own shortcuts are useful. While another program is in use they are left
    /// to that program, even if the overlay can still be seen.
    pub fn overlay_keys(&self) -> bool {
        self.overlay_on() && self.live.front
    }

    /// The shortcut that shows or hides the overlay. It never switches off an overlay that is not
    /// on screen, because that would look like nothing happened. It also never allows the overlay
    /// next to a strict anti-cheat, which takes a click in the app.
    pub fn show_key(&mut self) {
        if !self.opts.show || self.overlay_on() {
            self.act(Act::Show);
        }
    }

    pub fn preset(&self) -> &Preset {
        &self.opts.presets[self.opts.current]
    }
    pub fn cfg(&self) -> &Cfg {
        &self.preset().cfg
    }
    fn cfg_mut(&mut self) -> &mut Cfg {
        self.wants.overlay = true;
        &mut self.opts.presets[self.opts.current].cfg
    }
    pub fn own_preset(&self) -> bool {
        self.opts.current >= BUILT_IN.len()
    }
    pub fn light(&self) -> bool {
        self.opts.theme == 1 || self.opts.theme == 2 && self.system_light
    }

    /// The settings to save. Unsaved preset edits are left out.
    pub fn saved_text(&self) -> String {
        match &self.before {
            None => store::to_text(&self.opts),
            Some((presets, current)) => {
                store::to_text(&Options { presets: presets.clone(), current: *current, ..self.opts.clone() })
            }
        }
    }

    pub fn slide(&self, s: Slide) -> u16 {
        let c = self.cfg();
        match s {
            Slide::Columns => c.cols as u16,
            Slide::Size => c.size as u16,
            Slide::Gap => c.gap as u16,
            Slide::Pad => c.pad as u16,
            Slide::Round => c.round as u16,
            Slide::Back => c.back as u16,
            Slide::Seen => c.seen as u16,
            Slide::Hue => self.mix[0],
            Slide::Strength => self.mix[1],
            Slide::Light => self.mix[2],
        }
    }

    pub fn set_slide(&mut self, s: Slide, value: i32) {
        let (min, max) = s.range();
        let v = value.clamp(min as i32, max as i32) as u16;
        match s {
            Slide::Columns => self.cfg_mut().cols = v as u8,
            Slide::Size => self.cfg_mut().size = v as u8,
            Slide::Gap => self.cfg_mut().gap = v as u8,
            Slide::Pad => self.cfg_mut().pad = v as u8,
            Slide::Round => self.cfg_mut().round = v as u8,
            Slide::Back => self.cfg_mut().back = v as u8,
            Slide::Seen => self.cfg_mut().seen = v as u8,
            Slide::Hue | Slide::Strength | Slide::Light => {
                self.mix[s as usize - Slide::Hue as usize] = v;
                if let Some(Menu::Colour(row)) = self.menu {
                    let rgb = from_mix(self.mix);
                    self.cfg_mut().colours[row as usize] = rgb;
                }
            }
        }
    }

    /// The set place the overlay is in, if it is in one.
    pub fn place(&self) -> Option<u8> {
        let c = self.cfg();
        (c.x % 50 == 0 && c.y % 50 == 0).then_some(c.y / 50 * 3 + c.x / 50)
    }

    fn go(&mut self, to: Screen) {
        self.screen = to;
        self.menu = None;
        self.listening = None;
        self.scroll = 0.0;
        self.list_scroll = 0.0;
        if to == Report {
            self.why = None;
        }
        if to == Expected {
            // Typing can start at once.
            self.forget();
            (self.expected, self.focus) = (None, Some(Act::Search));
            self.act(Act::Search);
        }
        if to == Overlay {
            // Keep the chosen preset in view when the list is long.
            self.list_scroll = ((self.opts.current as f32 - 4.0) * PRESET_ROW).max(0.0);
        }
        if to == Sessions {
            // Opens at the chosen report. A game with only one has nothing to open.
            let groups = self.groups();
            let place = |g: &(&str, Vec<usize>)| g.1.iter().position(|&i| i == self.session);
            if let Some((g, at)) = groups.iter().enumerate().find_map(|(i, g)| Some((i, place(g)?))) {
                let count = groups[g].1.len();
                let row = g + if count > 1 { at + 1 } else { 0 };
                (self.open, self.all) = ((count > 1).then_some(g), false);
                self.all = at >= self.listed(count);
                self.list_scroll = ((row as f32 - 6.0) * PRESET_ROW).max(0.0);
            }
        }
        if !to.editing() {
            self.fonts = vec![];
        } else if to == Text {
            if self.fonts.is_empty() {
                self.fonts = fonts::installed();
            }
            self.list_scroll = ((self.font().unwrap_or(0) as f32 - 2.0) * LIST_ROW).max(0.0);
        }
    }

    /// The chosen font's place in the list. `None` when this PC does not have it.
    pub fn font(&self) -> Option<usize> {
        match self.cfg().font {
            Font::Dots => Some(0),
            Font::Plain => Some(1),
            Font::Installed(f) => self.fonts.iter().position(|n| *n == f.name()).map(|i| i + 2),
        }
    }

    fn start_editing(&mut self) {
        self.before = Some((self.opts.presets.clone(), self.opts.current));
    }

    /// Lets the overlay be dragged over a game, or locks it again.
    pub fn toggle_lock(&mut self) {
        self.unlocked = self.overlay_on() && !self.unlocked;
        self.wants.overlay = true;
    }

    /// Moves the overlay. Both numbers go from 0 to 1.
    pub fn move_to(&mut self, x: f32, y: f32) {
        let c = self.cfg_mut();
        (c.x, c.y) = (snap(x), snap(y));
        self.wants.draw = true;
    }

    pub fn next_preset(&mut self) {
        if self.before.is_some() {
            return; // Switching now would edit the wrong preset.
        }
        self.opts.current = (self.opts.current + 1) % self.opts.presets.len();
        self.wants.overlay = true;
        self.wants.draw = true;
    }

    pub fn act(&mut self, act: Act) {
        self.wants.draw = true;
        match act {
            Act::Nothing | Act::Move | Act::Grip(_) | Act::Set(_) | Act::Scroll => {}
            Act::Minimise => self.wants.minimise = true,
            Act::Close => self.wants.close = true,
            Act::Go(to) => {
                // Leaving the editor by a tab keeps the work. Only Cancel throws it away.
                if self.screen.editing() && !to.editing() {
                    self.act(Act::Save);
                }
                self.go(to);
            }
            Act::Record => {
                self.live.recording = !self.live.recording;
                self.wants.record = Some(self.live.recording);
            }
            Act::Export => self.wants.export = true,
            Act::Goal(i) => self.opts.goal = i,
            Act::Allow => self.wants.elevate = true,
            Act::NotGame => {
                if !self.live.exe.is_empty() && !self.opts.ignored.contains(&self.live.exe) {
                    self.opts.ignored.push(self.live.exe.clone());
                }
                self.wants.orders = true;
            }
            Act::Unignore(i) => {
                if (i as usize) < self.opts.ignored.len() {
                    self.opts.ignored.remove(i as usize);
                }
                self.wants.orders = true;
            }
            Act::Open(menu) => {
                if let Menu::Colour(row) = menu {
                    self.mix = to_mix(self.cfg().colours[row as usize]);
                }
                self.menu = Some(menu);
            }
            Act::Pick(menu, i) => {
                match menu {
                    Menu::Place => {
                        let c = self.cfg_mut();
                        (c.x, c.y) = (i % 3 * 50, i / 3 * 50);
                    }
                    Menu::Sensitivity => {
                        // Old sessions are looked at again with the new setting.
                        self.opts.sensitivity = i;
                        self.wants.load = self.report.is_some().then_some(self.session);
                        self.wants.orders = true;
                    }
                    Menu::Keep => self.opts.keep = i,
                    Menu::Theme => self.opts.theme = i,
                    Menu::Colour(_) => {}
                }
                self.menu = None;
                self.focus = Some(Act::Open(menu));
            }
            Act::Mark(i) => {
                self.picked = i as usize;
                self.why = None;
                if self.screen == Report {
                    self.go(Stutters);
                }
            }
            Act::Group(i) => {
                let i = i as usize;
                // Only one game is open at a time. Closing one above must not move this one away.
                if let Some(open) = self.open.filter(|&o| o < i) {
                    let count = self.groups().get(open).map_or(0, |g| g.1.len());
                    let rows = self.listed(count) + usize::from(self.listed(count) < count);
                    self.list_scroll = (self.list_scroll - rows as f32 * PRESET_ROW).max(0.0);
                }
                self.open = (self.open != Some(i)).then_some(i);
                self.all = false;
            }
            Act::More => {
                self.all = true;
                self.focus = None;
            }
            Act::Session(i) => {
                self.session = i as usize;
                self.wants.load = Some(self.session);
                self.go(Report);
                self.focus = Some(Act::Go(Sessions));
            }
            Act::Why(cause) => {
                self.why = (self.why != Some(cause)).then_some(cause);
                if let (Some(_), Some(s)) = (self.why, &self.report) {
                    self.picked = s.stutters.iter().position(|s| s.cause == cause).unwrap_or(self.picked);
                }
            }
            Act::Show if self.opts.show && self.blocked().is_some() => {
                self.opts.allowed.push(self.live.exe.clone());
                self.wants.overlay = true;
                self.wants.keys = true;
            }
            Act::Show => {
                self.opts.show = !self.opts.show;
                self.unlocked &= self.opts.show;
                self.wants.overlay = true;
                self.wants.keys = true;
            }
            Act::Hook if self.hooked() => {
                self.opts.hooked.retain(|p| p.to_lowercase() != self.live.path.to_lowercase());
                self.wants.overlay = true;
            }
            // Only a check that found nothing makes this possible.
            Act::Hook if self.inside == Inside::Ready && !self.live.path.is_empty() => {
                self.opts.hooked.push(self.live.path.clone());
                self.wants.overlay = true;
            }
            Act::Hook => {}
            Act::Auto => {
                self.opts.auto = !self.opts.auto;
                self.wants.orders = true;
            }
            Act::Tray => self.opts.tray = !self.opts.tray,
            Act::Preset(i) => {
                self.opts.current = i as usize;
                self.wants.overlay = true;
            }
            Act::Edit => {
                self.start_editing();
                self.go(Text);
            }
            Act::New => {
                self.start_editing();
                let name = self.free_name();
                let cfg = *self.cfg();
                self.opts.presets.push(Preset { name, cfg });
                self.opts.current = self.opts.presets.len() - 1;
                self.go(Text);
            }
            Act::Save => {
                if self.preset().name.trim().is_empty() {
                    let name = self.free_name();
                    self.opts.presets[self.opts.current].name = name;
                }
                self.before = None;
                self.go(Overlay);
            }
            Act::Cancel => {
                if let Some((presets, current)) = self.before.take() {
                    (self.opts.presets, self.opts.current) = (presets, current);
                }
                self.wants.overlay = true;
                self.go(Overlay);
            }
            Act::ResetOrDelete => {
                if self.own_preset() {
                    self.opts.presets.remove(self.opts.current);
                    self.opts.current = 1;
                    self.before = None;
                    self.wants.overlay = true;
                    self.go(Overlay);
                } else {
                    *self.cfg_mut() = built_in(self.opts.current);
                }
            }
            Act::Search => self.caret = self.search.chars().count(),
            Act::Expect(g) => {
                let newest = self.groups().get(g as usize).map(|g| (g.0.to_string(), g.1[0]));
                if let Some((game, i)) = newest {
                    self.forget();
                    (self.search, self.wants.expect) = (game, Some(i));
                    self.focus = Some(Act::Search);
                    self.act(Act::Search);
                }
            }
            Act::Online => {
                let text = self.search.trim().to_string();
                if !text.is_empty() && self.steam != Steam::Asking {
                    self.ask(Ask::Search(text));
                    self.steam = Steam::Asking;
                    self.focus = Some(Act::Search);
                }
            }
            Act::Guess(n) => {
                let Steam::Found(all) = &self.steam else { return };
                let Some(title) = all.get(n as usize).cloned() else { return };
                self.search = title.name.chars().take(SEARCH_MAX).collect();
                let with = "Asking Steam what it needs.".into();
                self.expected = Some(Expected { game: title.name.clone(), with, ..Expected::default() });
                self.ask(Ask::Specs(title));
                self.focus = Some(Act::Search);
                self.act(Act::Search);
            }
            Act::Name => self.caret = self.preset().name.chars().count(),
            Act::Flip(id) => self.cfg_mut().on ^= 1 << id,
            Act::Style(i) => self.cfg_mut().colours = THEMES[i as usize].1,
            Act::Swatch(row, i) => {
                let set = if row as usize == BACK { DARKS } else { LIGHTS };
                self.cfg_mut().colours[row as usize] = set[i as usize];
            }
            Act::Font(i) => {
                let font = match i {
                    0 => Some(Font::Dots),
                    1 => Some(Font::Plain),
                    _ => self.fonts.get(i as usize - 2).and_then(|n| Family::new(n)).map(Font::Installed),
                };
                if let Some(font) = font {
                    self.cfg_mut().font = font;
                }
            }
            Act::Bold => {
                let c = self.cfg_mut();
                c.bold = !c.bold;
            }
            Act::Outline => {
                let c = self.cfg_mut();
                c.outline = !c.outline;
            }
            Act::Labels => {
                let c = self.cfg_mut();
                c.labels = !c.labels;
            }
            Act::Shortcut(i) => self.listening = Some(i),
            Act::Update => match self.update {
                Update::Asking => {}
                Update::Newer(_) => self.wants.page = true,
                _ => {
                    self.update = Update::Asking;
                    self.wants.look = true;
                }
            },
        }
    }

    fn free_name(&self) -> String {
        (1..)
            .map(|n| if n == 1 { "My preset".to_string() } else { format!("My preset {n}") })
            .find(|name| self.opts.presets.iter().all(|p| p.name != *name))
            .unwrap()
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<Act> {
        self.frame.hits.iter().rev().find(|h| h.r.has(x, y) && h.clip.has(x, y)).map(|h| h.act)
    }

    fn rect(&self, act: Act) -> Option<Rect> {
        self.frame.hits.iter().rev().find(|h| h.act == act).map(|h| h.r)
    }

    pub fn pointer_down(&mut self, x: f32, y: f32) {
        self.wants.draw = true;
        let hit = self.hit(x, y);
        self.outline = false;
        self.listening = None;
        let toggled = hit.is_some_and(|a| self.menu.is_some_and(|m| a == Act::Open(m)));
        let inside = matches!(hit, Some(Act::Nothing | Act::Pick(..)))
            || matches!(hit, Some(Act::Set(Slide::Hue | Slide::Strength | Slide::Light)));
        if self.menu.is_some() && !inside {
            self.menu = None;
        }
        self.focus = hit.filter(|a| !matches!(a, Act::Nothing | Act::Scroll));
        self.press = if toggled { None } else { hit };
        match hit {
            Some(Act::Move) => self.grab = (x - self.frame.block.x, y - self.frame.block.y),
            Some(Act::Scroll) => self.grab = (0.0, y - self.rect(Act::Scroll).unwrap_or_default().y),
            Some(Act::Set(_)) => self.pointer_move(x, y),
            _ => {}
        }
    }

    pub fn pointer_move(&mut self, x: f32, y: f32) {
        match self.press {
            Some(Act::Set(s)) => {
                let r = self.rect(Act::Set(s)).unwrap_or_default();
                let (min, max) = s.range();
                let t = ((x - r.x - 11.0) / (r.w - 22.0).max(1.0)).clamp(0.0, 1.0);
                self.set_slide(s, min as i32 + (t * (max - min) as f32).round() as i32);
            }
            Some(Act::Move) => {
                let (area, block, grab) = (self.frame.area, self.frame.block, self.grab);
                let to = |v: f32, room: f32| snap(if room > 0.5 { v / room } else { 0.0 });
                let (nx, ny) = (to(x - grab.0 - area.x, area.w - block.w), to(y - grab.1 - area.y, area.h - block.h));
                let c = self.cfg_mut();
                (c.x, c.y) = (nx, ny);
            }
            Some(Act::Grip(id)) => {
                let list = self.frame.list;
                if y < list.y + 12.0 {
                    self.scroll_list(-8.0);
                } else if y > list.bottom() - 12.0 {
                    self.scroll_list(8.0);
                }
                let row = ((y - list.y + self.list_scroll) / LIST_ROW).max(0.0) as usize;
                self.cfg_mut().reorder(id, row);
            }
            Some(Act::Scroll) => {
                let (list, h) = (self.frame.list, self.frame.list_h);
                self.list_scroll = (y - self.grab.1 - list.y) / list.h * h;
                self.scroll_list(0.0);
            }
            _ => {
                let hover = self.hit(x, y);
                self.wants.draw |= hover != self.hover;
                self.hover = hover;
                return;
            }
        }
        self.wants.draw = true;
    }

    pub fn pointer_up(&mut self, x: f32, y: f32) {
        let Some(press) = self.press.take() else { return };
        self.wants.draw = true;
        if self.hit(x, y) == Some(press) {
            self.act(press);
        }
    }

    pub fn pointer_left(&mut self) {
        self.wants.draw |= self.hover.take().is_some();
    }

    fn scroll_list(&mut self, by: f32) {
        self.list_scroll = (self.list_scroll + by).clamp(0.0, (self.frame.list_h - self.frame.list.h).max(0.0));
    }

    pub fn wheel(&mut self, x: f32, y: f32, by: f32) {
        if self.menu.is_some() {
            return;
        }
        if self.frame.list.has(x, y) && self.frame.list_h > self.frame.list.h {
            self.scroll_list(by);
        } else {
            self.scroll = (self.scroll + by).clamp(0.0, (self.frame.body_h - self.frame.body.h).max(0.0));
        }
        self.wants.draw = true;
    }

    /// Focuses something and scrolls it into view.
    fn focus_on(&mut self, act: Act) {
        self.focus = Some(act);
        let Some(hit) = self.frame.hits.iter().rev().find(|h| h.act == act).copied() else { return };
        let into = |r: Rect, view: Rect| (r.bottom() - view.bottom()).max(0.0) + (r.y - view.y).min(0.0);
        if matches!(
            act,
            Act::Grip(_) | Act::Flip(_) | Act::Preset(_) | Act::Unignore(_) | Act::Font(_) | Act::Group(_) | Act::More | Act::Session(_) | Act::Expect(_) | Act::Guess(_) | Act::Online
        ) {
            self.scroll_list(into(hit.r, self.frame.list));
        } else if hit.clip == self.frame.body {
            let room = (self.frame.body_h - self.frame.body.h).max(0.0);
            self.scroll = (self.scroll + into(hit.r.grow(4.0), self.frame.body)).clamp(0.0, room);
        }
        if matches!(act, Act::Name | Act::Search) {
            self.act(act);
        }
    }

    fn step_focus(&mut self, back: bool) {
        let picks = self.menu.is_some();
        let own = |a: Act| matches!(a, Act::Pick(..) | Act::Set(Slide::Hue | Slide::Strength | Slide::Light));
        let mut stops: Vec<Act> =
            self.frame.hits.iter().filter(|h| h.stop && (!picks || own(h.act))).map(|h| h.act).collect();
        if back {
            stops.reverse();
        }
        let now = self.focus.and_then(|f| stops.iter().position(|&a| a == f));
        if let Some(&act) = now.map_or(stops.first(), |i| stops.get((i + 1) % stops.len())) {
            self.focus_on(act);
        }
    }

    pub fn key(&mut self, key: Key) {
        self.wants.draw = true;
        self.outline = true;
        if self.edit(key) {
            return;
        }
        if (key, self.focus) == (Key::Enter, Some(Act::Search)) {
            // The first time it searches, and then it opens the first of what was found.
            let first = self.matches().first().map(|&g| Act::Expect(g as u16));
            let first = first.or_else(|| self.online().first().map(|_| Act::Guess(0)));
            match (&self.steam, first) {
                _ if self.expected.is_some() => {}
                (Steam::Found(_), Some(act)) => self.act(act),
                _ => self.act(Act::Online),
            }
            return;
        }
        let step = match key {
            Key::Right | Key::Down => 1,
            Key::Left | Key::Up => -1,
            _ => 0,
        };
        match (key, self.focus) {
            (Key::Escape, _) => match self.menu.take() {
                Some(menu) => self.focus = Some(Act::Open(menu)),
                None if self.screen.editing() => self.act(Act::Cancel),
                None if self.screen == Expected && self.expected.is_some() => self.go(Expected),
                None if self.screen == Expected => self.go(Sessions),
                None if matches!(self.screen, Stutters | Details | Suggestions | Changes | Errors | Sessions) => self.go(Report),
                None if self.screen == Ignored => self.go(Settings),
                None => self.focus = None,
            },
            (Key::Tab, _) => self.step_focus(false),
            (Key::BackTab, _) => self.step_focus(true),
            (Key::Enter | Key::Space, Some(act)) => {
                self.act(act);
                if let (Some(menu), Act::Open(_)) = (self.menu, act) {
                    self.focus = Some(first_choice(self, menu));
                }
            }
            (_, Some(Act::Set(s))) if key == Key::Home || key == Key::End => {
                let (min, max) = s.range();
                self.set_slide(s, if key == Key::Home { min } else { max } as i32);
            }
            (_, Some(Act::Set(s))) if step != 0 => {
                // Up raises a slider, although it moves back through a list.
                let step = if matches!(key, Key::Up | Key::Down) { -step } else { step };
                self.set_slide(s, self.slide(s) as i32 + step);
            }
            (_, Some(Act::Move)) if step != 0 => {
                let sideways = matches!(key, Key::Left | Key::Right);
                let c = self.cfg_mut();
                let v = if sideways { &mut c.x } else { &mut c.y };
                *v = (*v as i32 + step * 5).clamp(0, 100) as u8;
            }
            (Key::Up | Key::Down, Some(Act::Grip(id))) => {
                let at = self.cfg().order.iter().position(|&o| o == id).unwrap_or(0) as i32;
                self.cfg_mut().reorder(id, (at + step).max(0) as usize);
                self.scroll_list(step as f32 * LIST_ROW);
            }
            (_, Some(Act::Mark(_))) if step != 0 => {
                let last = self.report.as_ref().map_or(0, |s| s.stutters.len().saturating_sub(1)) as i32;
                let to = (self.picked as i32 + step).clamp(0, last) as u16;
                self.act(Act::Mark(to));
                self.focus = Some(Act::Mark(to));
            }
            (_, Some(Act::Preset(_))) if step != 0 => {
                let last = self.opts.presets.len() as i32 - 1;
                let to = (self.opts.current as i32 + step).clamp(0, last) as u16;
                self.act(Act::Preset(to));
                self.focus_on(Act::Preset(to));
            }
            (_, Some(Act::Font(_))) if step != 0 => {
                let to = self.font().map_or(0, |i| i as i32 + step).clamp(0, self.fonts.len() as i32 + 1);
                self.pick_font(to as u16);
            }
            (_, Some(Act::Pick(Menu::Place, i))) if step != 0 => {
                let by = if matches!(key, Key::Up | Key::Down) { 3 } else { 1 };
                let to = i as i32 + step * by;
                if (0..9).contains(&to) {
                    self.focus = Some(Act::Pick(Menu::Place, to as u8));
                }
            }
            _ if step != 0 && self.menu.is_some() => self.step_focus(step < 0),
            _ => {}
        }
    }

    /// Chooses a font with the keyboard, and keeps it in view.
    fn pick_font(&mut self, i: u16) {
        self.act(Act::Font(i));
        self.focus_on(Act::Font(i));
    }

    /// Returns whether the name field used the key.
    /// The text being typed into, and how long it may get.
    fn field(&mut self) -> Option<(&mut String, usize)> {
        match self.focus {
            Some(Act::Name) if self.own_preset() => Some((&mut self.opts.presets[self.opts.current].name, NAME_MAX)),
            Some(Act::Search) => Some((&mut self.search, SEARCH_MAX)),
            _ => None,
        }
    }

    /// Other games may fit now, so an older answer goes away.
    fn searched(&mut self) {
        if self.focus == Some(Act::Search) {
            self.forget();
            (self.expected, self.steam, self.list_scroll) = (None, Steam::Unasked, 0.0);
        }
    }

    /// Returns whether the key was for the text field.
    fn edit(&mut self, key: Key) -> bool {
        let mut at = self.caret;
        let Some((name, _)) = self.field() else { return false };
        let len = name.chars().count();
        let byte = |i: usize| name.char_indices().nth(i).map_or(name.len(), |c| c.0);
        match key {
            Key::Left => at = at.saturating_sub(1),
            Key::Right => at = (at + 1).min(len),
            Key::Home => at = 0,
            Key::End => at = len,
            Key::Backspace if at > 0 => {
                let i = byte(at - 1);
                name.remove(i);
                at -= 1;
            }
            Key::Delete if at < len => {
                let i = byte(at);
                name.remove(i);
            }
            Key::Backspace | Key::Delete | Key::Space => {}
            _ => return false,
        }
        self.caret = at;
        if matches!(key, Key::Backspace | Key::Delete) {
            self.searched();
        }
        true
    }

    pub fn type_char(&mut self, c: char) {
        if let Some(Act::Font(_)) = self.focus {
            // Jumps to the first font that starts with this letter.
            let starts = |n: &String| n.to_lowercase().starts_with(c.to_ascii_lowercase());
            if let Some(i) = self.fonts.iter().position(starts) {
                self.pick_font(i as u16 + 2);
            }
            return;
        }
        if c.is_control() || !font::has(c) {
            return;
        }
        let caret = self.caret;
        let Some((name, most)) = self.field() else { return };
        if name.chars().count() < most {
            let at = name.char_indices().nth(caret).map_or(name.len(), |c| c.0);
            name.insert(at, c);
            self.caret += 1;
            self.searched();
            self.wants.draw = true;
        }
    }

    /// Offers a key press to the shortcut being changed. Returns whether it was used.
    pub fn listen(&mut self, pressed: Shortcut) -> bool {
        let Some(i) = self.listening else { return false };
        self.wants.draw = true;
        if pressed.key == 0x1b {
            self.listening = None;
        } else if pressed.valid() && !(0..3).any(|k| k != i as usize && self.opts.keys[k] == pressed) {
            self.opts.keys[i as usize] = pressed;
            self.listening = None;
            self.wants.keys = true;
        }
        true
    }
}

/// Turns a 0 to 1 position into a percentage that sticks to the edges and the centre.
pub fn snap(v: f32) -> u8 {
    let v = (v.clamp(0.0, 1.0) * 100.0).round() as u8;
    [0u8, 50, 100].into_iter().find(|t| v.abs_diff(*t) < 5).unwrap_or(v)
}

fn to_mix(rgb: u32) -> [u16; 3] {
    let [_, r, g, b] = rgb.to_be_bytes().map(f32::from);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let hue = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    let strength = if max == 0.0 { 0.0 } else { d / max * 100.0 };
    [(hue * 60.0).round() as u16 % 360, strength.round() as u16, (max / 2.55).round() as u16]
}

fn from_mix([hue, strength, light]: [u16; 3]) -> u32 {
    let (h, s, v) = (hue as f32 / 60.0, strength as f32 / 100.0, light as f32 / 100.0);
    let channel = |n: f32| {
        let k = (n + h) % 6.0;
        ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0).round() as u32
    };
    channel(5.0) << 16 | channel(3.0) << 8 | channel(1.0)
}

/// Where the keyboard lands when a menu opens.
fn first_choice(app: &App, menu: Menu) -> Act {
    let now = match menu {
        Menu::Place => app.place().unwrap_or(0),
        Menu::Sensitivity => app.opts.sensitivity,
        Menu::Keep => app.opts.keep,
        Menu::Theme => app.opts.theme,
        Menu::Colour(_) => return Act::Set(Slide::Hue),
    };
    Act::Pick(menu, now)
}
