// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! What the app shows: readings, overlay presets, play sessions and live figures.
//! The sample data at the bottom fills the overlay preview when no game is running.

pub const READINGS: usize = 21;
pub const GRAPH: u8 = 18;
/// The number of readings up to 0.2.0, which have the lowest ids.
pub const FIRST_READINGS: usize = 19;
const LOW01: u8 = 2;

/// Name in the app, label on the overlay, colour group.
pub const READING: [(&str, &str, u8); READINGS] = [
    ("FPS", "FPS", 0),
    ("1% low", "1% LOW", 0),
    ("0.1% low", "0.1% LOW", 0),
    ("Frame time", "FRAME", 0),
    ("GPU use", "GPU", 1),
    ("GPU temperature", "GPU TEMP", 1),
    ("GPU clock", "GPU CLK", 1),
    ("GPU power", "GPU PWR", 1),
    ("Video memory", "VRAM", 3),
    ("CPU use", "CPU", 2),
    ("Busiest core", "CORE", 2),
    ("CPU clock", "CPU CLK", 2),
    ("RAM", "RAM", 3),
    ("Game RAM", "GAME", 3),
    ("Disk", "DISK", 3),
    ("Stutters", "STUTTER", 0),
    ("Busiest app", "APP", 2),
    ("Clock", "TIME", 0),
    ("Frame graph", "", 0),
    ("Upscaling", "UPSCALE", 0),
    ("Frame gen", "FRAME GEN", 0),
];

/// Frames, GPU, CPU, Memory, Numbers, Warnings, Background.
pub type Colours = [u32; 7];
pub const COLOUR_NAMES: [&str; 7] = ["Frames", "GPU", "CPU", "Memory", "Numbers", "Warnings", "Background"];
pub const NUMBERS: usize = 4;
pub const WARNINGS: usize = 5;
pub const BACK: usize = 6;

const MINT: u32 = 0xa6dfc8;
const SAND: u32 = 0xe6c798;
const SKY: u32 = 0xb4c9eb;
pub const CORAL: u32 = 0xe8adaa;
const WHITE: u32 = 0xffffff;
const GREY: u32 = 0x9a9da0;

pub const THEMES: [(&str, Colours); 2] = [
    ("Default", [GREY, GREY, GREY, GREY, WHITE, WHITE, 0x0c0d0e]),
    // A colour for each group of readings.
    ("Adaptive", [WHITE, MINT, SKY, SAND, WHITE, CORAL, 0x0c0d0e]),
];
pub const LIGHTS: [u32; 7] = [MINT, SAND, SKY, CORAL, 0xcdb8ec, WHITE, GREY];
pub const DARKS: [u32; 7] = [0x0c0d0e, 0x33363a, 0x1b2740, 0x17302a, 0x2d1f33, 0x2a1d1c, WHITE];

/// A font's name, in the form Windows uses.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Family(pub [u16; 32]);

impl Family {
    pub fn new(name: &str) -> Option<Self> {
        let mut all = [0; 32];
        let n = name.encode_utf16().count();
        // The last place stays zero, which marks the end.
        (1..32).contains(&n).then(|| {
            all.iter_mut().zip(name.encode_utf16()).for_each(|(a, c)| *a = c);
            Self(all)
        })
    }
    pub fn name(&self) -> String {
        String::from_utf16_lossy(self.0.split(|&c| c == 0).next().unwrap_or(&[]))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Font {
    /// The two fonts inside the app.
    Dots,
    Plain,
    /// A font from this PC.
    Installed(Family),
}

/// Everything that decides how one overlay looks.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cfg {
    pub order: [u8; READINGS],
    /// One bit for each reading that is switched on.
    pub on: u32,
    pub font: Font,
    pub bold: bool,
    /// Draws an edge in the background colour around the text.
    pub outline: bool,
    pub labels: bool,
    pub cols: u8,
    pub size: u8,
    pub gap: u8,
    pub pad: u8,
    pub round: u8,
    /// Percentages.
    pub back: u8,
    pub seen: u8,
    pub x: u8,
    pub y: u8,
    pub colours: Colours,
}

impl Cfg {
    pub fn shows(&self, id: u8) -> bool {
        self.on >> id & 1 == 1
    }
    pub fn live(&self) -> impl Iterator<Item = u8> + '_ {
        self.order.iter().copied().filter(|&id| self.shows(id))
    }
    pub fn label_colour(&self, id: u8) -> u32 {
        self.colours[READING[id as usize].2 as usize]
    }
    pub fn number_colour(&self, id: u8) -> u32 {
        self.colours[if id == LOW01 { WARNINGS } else { NUMBERS }]
    }
    /// Moves one reading to a new place in the list.
    pub fn reorder(&mut self, id: u8, to: usize) {
        let Some(from) = self.order.iter().position(|&o| o == id) else { return };
        let to = to.min(READINGS - 1);
        if from < to {
            self.order[from..=to].rotate_left(1);
        } else {
            self.order[to..=from].rotate_right(1);
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Preset {
    pub name: String,
    pub cfg: Cfg,
}

pub const BUILT_IN: [(&str, &str); 4] = [
    ("Advanced", "Everything this PC reports"),
    ("Standard", "FPS, GPU, CPU and RAM"),
    ("Minimal", "FPS and 1% low"),
    ("Cinema", "A faint FPS number"),
];

/// Every reading in its usual place, with the graph last.
pub fn usual_order() -> [u8; READINGS] {
    let mut order = std::array::from_fn(|i| i as u8);
    order[GRAPH as usize..].rotate_left(1);
    order
}

fn bits(ids: &[u8]) -> u32 {
    ids.iter().fold(0, |b, id| b | 1 << id)
}

pub fn built_in(i: usize) -> Cfg {
    let base = Cfg {
        order: usual_order(),
        on: bits(&[0, 1, 4, 5, 9, 12, GRAPH]),
        font: Font::Plain,
        bold: false,
        outline: false,
        labels: true,
        cols: 1,
        size: 16,
        gap: 1,
        pad: 10,
        round: 3,
        back: 60,
        seen: 100,
        x: 0,
        y: 0,
        colours: THEMES[0].1,
    };
    match i {
        0 => Cfg { on: (1 << READINGS) - 1, size: 13, pad: 8, back: 70, cols: 3, ..base },
        2 => Cfg { on: bits(&[0, 1]), back: 45, seen: 90, cols: 2, ..base },
        3 => Cfg { on: 1, size: 26, pad: 16, back: 0, seen: 18, x: 100, labels: false, ..base },
        _ => base,
    }
}

pub fn presets() -> Vec<Preset> {
    BUILT_IN.iter().enumerate().map(|(i, (name, _))| Preset { name: (*name).into(), cfg: built_in(i) }).collect()
}

/// In the order they are tried: the most specific evidence comes first.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cause {
    Background,
    VideoMemory,
    Ram,
    Storage,
    GpuHeat,
    CpuSlow,
    Cpu,
    Gpu,
    Unclear,
}

pub const CAUSES: [Cause; 9] = [
    Cause::Background,
    Cause::VideoMemory,
    Cause::Ram,
    Cause::Storage,
    Cause::GpuHeat,
    Cause::CpuSlow,
    Cause::Cpu,
    Cause::Gpu,
    Cause::Unclear,
];

impl Cause {
    pub fn name(self) -> &'static str {
        [
            "Background app", "Video memory full", "RAM full", "Slow storage", "GPU heat", "CPU slowed down", "CPU limit",
            "GPU limit", "Unclear",
        ][self as usize]
    }
}

/// An error that a game wrote to its own log.
#[derive(Clone, PartialEq, Debug)]
pub struct LogError {
    /// The name of the log, without its folder.
    pub file: String,
    pub line: String,
    /// How often it was there.
    pub times: u32,
}

pub struct Stutter {
    /// Position in the session's samples.
    pub at: usize,
    pub second: u32,
    pub cause: Cause,
    pub ms: u32,
    /// What lined up with it, and something to try.
    pub note: String,
    pub tip: String,
    /// The program that got busy, if that is the cause.
    pub app: String,
}

/// What suggestions are made from: how the game ran while nothing went wrong.
#[derive(Clone, Debug)]
pub struct Facts {
    /// Percentages. Not a number when this PC does not say. Video memory is close to its highest.
    pub gpu: f32,
    pub gpu_temp: f32,
    pub gpu_ghz: f32,
    pub cpu_ghz: f32,
    /// A percentage, as video memory is.
    pub ram: f32,
    /// The busiest core of the CPU. Few games keep more than one or two full.
    pub core: f32,
    pub vram: f32,
    /// Gigabytes.
    pub vram_size: f32,
    /// Nine of ten frames came at least this fast, in frames a second.
    pub held: u32,
    /// Nearly every frame took as long as the others, as with a limit or V-Sync.
    pub steady: bool,
    /// As in a recording: a name, such as "DLSS", or "Off". Empty when it is not known.
    pub upscaler: String,
    pub maker: String,
    /// Shown frames for each one that the game drew.
    pub times: f32,
}

/// One finished game. Every list has `SAMPLES` evenly spaced points.
pub struct Session {
    pub title: String,
    pub seconds: u32,
    /// The upscaler and the frame generation it mostly ran with, in words. Empty if none was found.
    pub boost: [String; 2],
    /// Seconds of loading that the figures and the stutters leave out.
    pub loading: u32,
    pub average: u32,
    pub low: u32,
    pub low01: u32,
    pub frame_ms: Vec<f32>,
    /// CPU, GPU, GPU temperature, VRAM, RAM.
    pub lanes: [Vec<f32>; 5],
    pub stutters: Vec<Stutter>,
    pub evidence: Vec<[String; 3]>,
    pub apps: Vec<[String; 4]>,
    pub facts: Facts,
    /// What the game's own logs say. `None` when nobody looked.
    pub errors: Option<Vec<LogError>>,
}

pub const SAMPLES: usize = 600;
pub const LANES: [(&str, &str); 5] = [("CPU", "%"), ("GPU", "%"), ("GPU temp", "°"), ("VRAM", "%"), ("RAM", "%")];

impl Session {
    pub fn worst(&self) -> usize {
        (0..self.stutters.len()).max_by_key(|&i| self.stutters[i].ms).unwrap_or(0)
    }
    pub fn count(&self, cause: Cause) -> usize {
        self.stutters.iter().filter(|s| s.cause == cause).count()
    }
    /// The causes that were found, most common first, with "unclear" last.
    pub fn found(&self) -> Vec<(Cause, usize)> {
        let mut all: Vec<_> = CAUSES.iter().map(|&c| (c, self.count(c))).filter(|c| c.1 > 0).collect();
        all.sort_by_key(|&(c, n)| (c == Cause::Unclear, std::cmp::Reverse(n)));
        all
    }
}

/// One line in the list of reports.
#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    pub game: String,
    /// The day and time it started, in words.
    pub when: String,
}

impl Entry {
    pub fn title(&self) -> String {
        format!("{}, {}", self.game, self.when)
    }
}

/// Looks in a row that must see steady drawing before a game counts as found. Together they
/// take two seconds.
pub const LOOKS: u8 = 4;
/// Points in the live graph: one for each tenth of a second, for 30 seconds.
pub const HISTORY: usize = 300;

pub fn clock(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Why there are no frame times.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Problem {
    NeedsAdmin,
    /// Windows' own error number.
    Failed(u32),
}

/// What is happening now.
#[derive(Default)]
pub struct Live {
    /// Empty when no game is running.
    pub game: String,
    /// The game's file name, which settings use to recognise it.
    pub exe: String,
    /// The whole path of that file, or empty when Windows did not say.
    pub path: String,
    /// The file and where the name came from, such as "cs2.exe, from Steam".
    pub origin: String,
    /// The game being attached to, before its figures are ready, and how many of the `LOOKS` are done.
    pub attaching: String,
    pub looks: u8,
    /// An app that draws like a game, but that the user marked as not a game.
    pub skipped: String,
    /// Whether the game, or the one being attached to, is the window being used.
    pub front: bool,
    /// The game's window can be seen: it is not minimised, hidden or on another desktop.
    pub visible: bool,
    /// The game is loading, so slow frames are not counted as stutters.
    pub loading: bool,
    /// A running anti-cheat that is strict about overlays.
    pub guard: Option<&'static str>,
    /// The game has the whole screen to itself, so Windows shows no other window over it.
    pub exclusive: bool,
    pub problem: Option<Problem>,
    pub recording: bool,
    pub seconds: u32,
    pub values: [String; READINGS],
    /// Recent frame times from 0 to 1, for the overlay graph.
    pub graph: Vec<f32>,
    /// The slowest frame in each tenth of a second, in milliseconds. Up to `HISTORY` of them.
    pub history: Vec<f32>,
    pub rows: [[String; 3]; 7],
}

pub mod sample {
    use super::*;

    #[cfg(test)]
    pub fn sessions() -> Vec<Session> {
        ["Sample Game, today 8:14 pm", "Sample Game, yesterday 9:02 pm", "Second Game, 24 Dec 7:30 pm"]
            .iter()
            .enumerate()
            .map(|(i, title)| session(i, title))
            .collect()
    }

    /// A long list: many reports of one game, and a few of others.
    #[cfg(test)]
    pub fn entries() -> Vec<Entry> {
        let games = ["Sample Game", "Second Game", "Sample Game", "A Game With A Rather Long Name", "Sample Game", "Third Game"];
        let entry = |i: usize| Entry { game: games[i.min(40) % 6].into(), when: format!("{} Dec {}:14 pm", 28 - i / 2, i % 11 + 1) };
        (0..40).map(entry).collect()
    }

    #[cfg(test)]
    fn session(n: usize, title: &str) -> Session {
        use Cause::*;
        const EVENTS: [(usize, Cause, u32); 14] = [
            (38, Background, 44), (82, Background, 52), (121, Cpu, 36), (158, Background, 61), (199, VideoMemory, 47),
            (236, Background, 39), (267, Background, 69), (305, VideoMemory, 58), (342, Unclear, 33),
            (384, VideoMemory, 64), (421, Background, 49), (463, Cpu, 41), (508, VideoMemory, 55), (556, Background, 46),
        ];
        let mut seed = 7 + n as u64;
        let mut random = || {
            seed = seed * 16807 % 2147483647;
            seed as f32 / 2147483647.0
        };
        let mut frame_ms = Vec::with_capacity(SAMPLES);
        let mut lanes: [Vec<f32>; 5] = std::array::from_fn(|_| Vec::with_capacity(SAMPLES));
        for i in 0..SAMPLES {
            let t = i as f32;
            frame_ms.push(6.6 + random() * 3.2 + if random() > 0.98 { 5.0 } else { 0.0 });
            lanes[0].push(52.0 + 9.0 * (t / 31.0).sin() + random() * 7.0);
            lanes[1].push(88.0 + random() * 8.0);
            lanes[4].push(56.0 + t / 60.0 + random());
            lanes[3].push(80.0 + 6.0 * (t / 47.0).sin() + random() * 2.0);
            lanes[2].push(71.0 - 22.0 * (-t / 45.0).exp() + random());
        }
        let stutters: Vec<_> =
            EVENTS.iter().step_by(n + 1).map(|&(at, cause, ms)| {
                let (note, tip) = match cause {
                    Background => ("SearchIndexer.exe jumped to about 30% CPU.", "Try pausing Windows search indexing."),
                    VideoMemory => ("Video memory reached 98%.", "Try lowering texture quality one step."),
                    Cpu => ("CPU reached 99% while the GPU waited.", "Try lowering crowd or view distance settings."),
                    _ => ("Nothing measured changed.", "Record again to see if it repeats."),
                };
                let second = (at as f32 / (SAMPLES - 1) as f32 * [2520.0, 1980.0, 3300.0][n]).round() as u32;
                Stutter { at, second, cause, ms, note: note.into(), tip: tip.into(), app: if cause == Background { "SearchIndexer.exe".into() } else { String::new() } }
            }).collect();
        for s in &stutters {
            frame_ms[s.at] = s.ms as f32;
            for i in s.at - 4..=s.at + 4 {
                let near = 1.0 - i.abs_diff(s.at) as f32 / 6.0;
                match s.cause {
                    Background => lanes[0][i] = 62.0 + 30.0 * near,
                    Cpu => {
                        lanes[0][i] = 72.0 + 27.0 * near;
                        lanes[1][i] = 88.0 - 34.0 * near;
                    }
                    VideoMemory => lanes[3][i] = 88.0 + 10.5 * near,
                    _ => {}
                }
            }
        }
        let text = |s: &str| s.to_string();
        Session {
            title: title.into(),
            seconds: [2520, 1980, 3300][n],
            boost: [["DLSS upscaling", "DLSS 2x frame gen"], ["", ""], ["FSR upscaling", ""]][n].map(text),
            loading: [72, 0, 0][n],
            average: [144, 138, 117][n],
            low: [97, 101, 84][n],
            low01: [41, 52, 47][n],
            frame_ms,
            lanes,
            stutters,
            evidence: vec![
                ["Background app", "CPU use 1% to 30%", "Strong"].map(text),
                ["Video memory full", "Passed 97%", "Strong"].map(text),
                ["CPU limit", "99%, GPU waiting", "Likely"].map(text),
            ],
            apps: vec![
                ["SearchIndexer.exe", "1%", "34%", "310 MB"].map(text),
                ["Browser", "3%", "9%", "2.4 GB"].map(text),
            ],
            facts: Facts {
                gpu: [96.0, 71.0, 62.0][n],
                gpu_temp: [71.0, 64.0, 66.0][n],
                gpu_ghz: 2.7,
                cpu_ghz: 4.6,
                ram: [60.0, 57.0, 52.0][n],
                core: [71.0, 92.0, 48.0][n],
                vram: [95.0, 82.0, 64.0][n],
                vram_size: 12.0,
                held: [112, 121, 116][n],
                steady: n == 2,
                upscaler: ["DLSS", "", "FSR"][n].into(),
                maker: ["DLSS 2x", "", "Off"][n].into(),
                times: [2.0, 1.0, 1.0][n],
            },
            errors: [
                Some(vec![
                    LogError { file: "SampleGame.log".into(), line: "LogStreaming: Error: Couldn't find file for package /Game/Maps/Harbour requested by async loading code.".into(), times: 12 },
                    LogError { file: "SampleGame.log".into(), line: "LogAudio: Error: No sound device".into(), times: 1 },
                ]),
                Some(vec![]),
                None,
            ][n].clone(),
        }
    }

    pub fn live() -> Live {
        let text = |s: &str| s.to_string();
        let wave = |i: usize| 7.4 + (i as f32 / 23.0).sin() * 0.5 + (i * 37 % 11) as f32 * 0.14;
        let mut history: Vec<f32> = (0..HISTORY).map(wave).collect();
        [38, 77, 142, 166, 181, 247, 262].iter().for_each(|&i| history[i] = 11.5);
        history[207] = 36.0;
        Live {
            game: "Sample Game".into(),
            exe: "sample.exe".into(),
            path: r"C:\Games\Sample\sample.exe".into(),
            origin: "sample.exe, from Steam".into(),
            attaching: String::new(),
            looks: 0,
            skipped: String::new(),
            front: true,
            visible: true,
            loading: false,
            guard: None,
            exclusive: false,
            problem: None,
            recording: true,
            seconds: 768,
            values: [
                "144", "97", "41", "6.9 ms", "94%", "68°", "2.61 GHz", "86%", "9.8 GB", "58%", "81%", "5.2 GHz",
                "17.9 GB", "8.3 GB", "12 MB/s", "3", "Browser", "8:32 pm", "", "DLSS", "DLSS 2x",
            ]
            .map(text),
            graph: vec![
                0.24, 0.27, 0.3, 0.24, 0.18, 0.24, 0.3, 0.27, 0.24, 0.32, 0.38, 0.95, 0.24, 0.26, 0.29, 0.24, 0.18,
                0.24, 0.3, 0.27, 0.24, 0.29, 0.35, 0.29, 0.24,
            ],
            history,
            rows: [
                ["GPU", "94%", "68°"],
                ["CPU", "58%", "5.2 GHz"],
                ["Video memory", "9.8 GB", "of 12 GB"],
                ["RAM", "17.9 GB", "of 32 GB"],
                ["Stutters", "3", "last at 11:20"],
                ["Upscaling", "DLSS", "loaded by the game"],
                ["Frame gen", "DLSS 2x", "from 72 FPS"],
            ]
            .map(|r| r.map(text)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_presets_match_the_design() {
        let shown = |i| built_in(i).live().count();
        assert_eq!([shown(0), shown(1), shown(2), shown(3)], [21, 7, 2, 1]);
        assert_eq!((built_in(3).seen, built_in(3).labels, built_in(3).x), (18, false, 100));
        assert!((0..4).all(|i| built_in(i).font == Font::Plain));
    }

    #[test]
    fn reordering_keeps_every_reading() {
        let mut c = built_in(1);
        c.reorder(0, 2);
        assert_eq!(c.order[..3], [1, 2, 0]);
        c.reorder(18, 0);
        assert_eq!(c.order[..4], [18, 1, 2, 0]);
        c.reorder(18, 99);
        assert_eq!(c.order[READINGS - 1], 18);
        let mut all = c.order;
        all.sort();
        assert!(all.iter().enumerate().all(|(i, &o)| i == o as usize));
    }

    #[test]
    fn sample_report_matches_the_mockup() {
        let s = &sample::sessions()[0];
        let found = [(Cause::Background, 7), (Cause::VideoMemory, 4), (Cause::Cpu, 2), (Cause::Unclear, 1)];
        assert_eq!(s.found(), found);
        let worst = &s.stutters[s.worst()];
        assert_eq!((worst.ms, clock(worst.second).as_str()), (69, "18:43"));
    }
}
