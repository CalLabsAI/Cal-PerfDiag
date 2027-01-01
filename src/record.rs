// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Recorded games on disk. Each file is a header and then small blocks that are only ever
//! added, so a crash or power cut loses the last few seconds and nothing else.
use crate::loading;
use crate::model::LogError;
use crate::sensors::{Reading, Usage};
use std::{
    fs, io,
    io::{Read, Write},
    mem,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
};

const MAGIC: &[u8; 4] = b"CPD1";
const FIELDS: usize = size_of::<Reading>() / 4;
type Raw = [f32; FIELDS];

/// What one program did since the look before `Look::at`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct App {
    /// Position in `Recording::names`.
    pub name: u8,
    pub cpu: f32,
    pub io: f32,
    pub ram: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// Seconds of play, like every time in a recording.
    pub at: f32,
    /// Megabytes.
    pub game_ram: f32,
    pub apps: Vec<App>,
}

#[derive(Default, Debug)]
pub struct Recording {
    pub game: String,
    /// Seconds since 1970, UTC.
    pub start: u64,
    /// Frame times in microseconds.
    pub frames: Vec<u32>,
    pub samples: Vec<(f32, Reading)>,
    pub names: Vec<String>,
    pub looks: Vec<Look>,
    /// Stretches of loading in seconds of play, in order. `None` in recordings from before 0.2.0
    /// and in those that were cut short, which do not say.
    pub loading: Option<Vec<(f32, f32)>>,
    /// The upscaler and the frame generation it mostly ran with, such as "DLSS" and "DLSS 2x".
    /// Empty when none was found, and in recordings from before 0.3.0.
    pub boost: [String; 2],
    /// The most frames that frame generation made of one at any time, which is 0 when none was seen
    /// and in recordings from before 0.5.5.
    pub burst: u8,
    /// Which frames took as long as the game always needs, whatever their own length says. Comes
    /// from the frames. Empty without frame generation.
    pub usual: Vec<bool>,
    /// The errors in the game's own logs. `None` in recordings from before 0.5.5 and in those that
    /// were cut short, where nobody looked.
    pub errors: Option<Vec<LogError>>,
}

/// Turns figures into bytes. Kept apart from the file so it can be tested alone.
pub struct Encoder {
    pub out: Vec<u8>,
    frames: Vec<u32>,
    names: Vec<String>,
}

impl Encoder {
    pub fn new(game: &str, start: u64) -> Self {
        let mut out = MAGIC.to_vec();
        out.extend(start.to_le_bytes());
        text(&mut out, game);
        Self { out, frames: vec![], names: vec![] }
    }

    pub fn frame(&mut self, micros: u32) {
        self.frames.push(micros);
        if self.frames.len() == 512 {
            self.close_frames();
        }
    }

    /// Frames are gathered into blocks, about two bytes each.
    pub fn close_frames(&mut self) {
        if self.frames.is_empty() {
            return;
        }
        self.out.push(b'F');
        number(&mut self.out, self.frames.len() as u32);
        for f in self.frames.drain(..) {
            number(&mut self.out, f);
        }
    }

    pub fn sample(&mut self, at: f32, r: &Reading) {
        self.out.push(b'S');
        self.out.extend(at.to_le_bytes());
        // SAFETY: `Reading` is `repr(C)` and holds nothing but `f32`.
        let raw: Raw = unsafe { mem::transmute(*r) };
        raw.iter().for_each(|v| self.out.extend(v.to_le_bytes()));
    }

    pub fn look(&mut self, at: f32, game_ram: f32, busy: &[Usage]) {
        let mut apps = vec![];
        for b in busy {
            let known = self.names.iter().position(|n| *n == b.name);
            let name = known.unwrap_or_else(|| {
                if self.names.len() < 255 {
                    self.names.push(b.name.clone());
                    self.out.push(b'N');
                    text(&mut self.out, &b.name);
                }
                self.names.len() - 1
            });
            apps.push((name as u8, [b.cpu, b.io, b.ram]));
        }
        self.out.push(b'L');
        [at, game_ram].iter().for_each(|v| self.out.extend(v.to_le_bytes()));
        self.out.push(apps.len() as u8);
        for (name, figures) in apps {
            self.out.push(name);
            figures.iter().for_each(|v| self.out.extend(v.to_le_bytes()));
        }
    }

    /// Notes where the game was loading. Versions before 0.2.0 stop reading at a block they do not
    /// know, so this comes once and last: they then show everything else, with the loading counted.
    pub fn loading(&mut self, stretches: &[(f32, f32)]) {
        self.close_frames();
        self.out.push(b'P');
        number(&mut self.out, stretches.len() as u32);
        stretches.iter().flat_map(|s| [s.0, s.1]).for_each(|v| self.out.extend(v.to_le_bytes()));
    }

    /// Notes the upscaler and the frame generation. This is newer than the loading, so it comes
    /// after it: version 0.2.0 then still shows everything else.
    pub fn boost(&mut self, upscaler: &str, maker: &str) {
        self.close_frames();
        self.out.push(b'U');
        text(&mut self.out, upscaler);
        text(&mut self.out, maker);
    }

    /// Notes the most frames that were made of one. The newest kind of block, so it is the last one.
    pub fn burst(&mut self, most: u8) {
        self.close_frames();
        self.out.extend([b'G', most]);
    }

    /// Notes what the game's logs say. This is newer than the upscaler, so it comes after it.
    pub fn errors(&mut self, all: &[LogError]) {
        self.close_frames();
        self.out.push(b'E');
        number(&mut self.out, all.len() as u32);
        for e in all {
            text(&mut self.out, &e.file);
            text(&mut self.out, &e.line);
            number(&mut self.out, e.times);
        }
    }
}

fn number(out: &mut Vec<u8>, mut v: u32) {
    while v >= 128 {
        out.push(v as u8 | 128);
        v >>= 7;
    }
    out.push(v as u8);
}

fn text(out: &mut Vec<u8>, s: &str) {
    let mut end = s.len().min(200);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    out.push(end as u8);
    out.extend(&s.as_bytes()[..end]);
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }
    fn byte(&mut self) -> Option<u8> {
        self.bytes::<1>().map(|b| b[0])
    }
    fn float(&mut self) -> Option<f32> {
        self.bytes().map(f32::from_le_bytes)
    }
    fn number(&mut self) -> Option<u32> {
        let mut v = 0u32;
        for shift in (0..35).step_by(7) {
            let b = self.byte()?;
            v |= u32::from(b & 127).checked_shl(shift)?;
            if b < 128 {
                return Some(v);
            }
        }
        None
    }
    fn text(&mut self) -> Option<String> {
        let n = self.byte()? as usize;
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(String::from_utf8_lossy(head).into_owned())
    }
    fn header(&mut self) -> Option<Recording> {
        if &self.bytes::<4>()? != MAGIC {
            return None;
        }
        let start = u64::from_le_bytes(self.bytes()?);
        Some(Recording { start, game: self.text()?, ..Default::default() })
    }
    fn block(&mut self, r: &mut Recording) -> Option<()> {
        match self.byte()? {
            b'F' => {
                for _ in 0..self.number()? {
                    r.frames.push(self.number()?);
                }
            }
            b'S' => {
                let at = self.float()?;
                let mut raw: Raw = [0.0; FIELDS];
                for v in &mut raw {
                    *v = self.float()?;
                }
                // SAFETY: as in `Encoder::sample`.
                r.samples.push((at, unsafe { mem::transmute::<Raw, Reading>(raw) }));
            }
            b'N' => r.names.push(self.text()?),
            b'L' => {
                let (at, game_ram, count) = (self.float()?, self.float()?, self.byte()?);
                let mut apps = Vec::with_capacity(count as usize);
                for _ in 0..count {
                    let app = App { name: self.byte()?, cpu: self.float()?, io: self.float()?, ram: self.float()? };
                    if (app.name as usize) < r.names.len() {
                        apps.push(app);
                    }
                }
                r.looks.push(Look { at, game_ram, apps });
            }
            b'P' => {
                let mut list: Vec<(f32, f32)> = vec![];
                for _ in 0..self.number()? {
                    let (from, to) = (self.float()?, self.float()?);
                    // Everything that reads this relies on the order, which damage can break.
                    if from >= list.last().map_or(0.0, |l| l.1) && to > from && to.is_finite() {
                        list.push((from, to));
                    }
                }
                r.loading = Some(list);
            }
            b'U' => r.boost = [self.text()?, self.text()?],
            b'G' => r.burst = self.byte()?,
            b'E' => {
                let mut list = vec![];
                for _ in 0..self.number()? {
                    let (file, line, times) = (self.text()?, self.text()?, self.number()?);
                    // The text is from a file, and only so much of it fits on the screen.
                    let clean = |s: String| s.chars().filter(|&c| crate::font::has(c)).collect::<String>();
                    if list.len() < 6 {
                        list.push(LogError { file: clean(file), line: clean(line), times });
                    }
                }
                r.errors = Some(list);
            }
            _ => return None,
        }
        Some(())
    }
}

/// Reads as much as is whole. `None` if this is not a recording at all.
pub fn decode(bytes: &[u8]) -> Option<Recording> {
    let mut r = Reader(bytes);
    let mut rec = r.header()?;
    while r.block(&mut rec).is_some() {}
    let most = crate::pace::number(&rec.boost[1]).max(rec.burst.min(9).into());
    rec.usual = crate::pace::even(&mut rec.frames, most);
    Some(rec)
}

/// A recording being written.
pub struct Writer {
    pub encoder: Encoder,
    file: fs::File,
    path: PathBuf,
}

const ENDING: &str = "cpd";

impl Writer {
    pub fn new(folder: &Path, game: &str, start: u64) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let path = folder.join(format!("{start:010}.{ENDING}"));
        let file = fs::OpenOptions::new().write(true).create_new(true).open(&path)?;
        Ok(Self { encoder: Encoder::new(game, start), file, path })
    }

    pub fn flush(&mut self) -> io::Result<()> {
        self.encoder.close_frames();
        let result = self.file.write_all(&self.encoder.out);
        self.encoder.out.clear();
        result
    }

    /// Removes the file again, for a game too short to say anything about.
    pub fn discard(self) {
        drop(self.file);
        let _ = fs::remove_file(self.path);
    }
}

/// One line in the session list.
#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub game: String,
    /// The day and time it started, in words.
    pub when: String,
}

fn start_of(path: &Path) -> Option<u64> {
    if path.extension()? != ENDING {
        return None;
    }
    path.file_stem()?.to_str()?.parse().ok()
}

/// The newest recordings first. Only the start of each file is read.
pub fn list(folder: &Path, most: usize) -> Vec<Entry> {
    let Ok(files) = fs::read_dir(folder) else { return vec![] };
    let mut found: Vec<(u64, PathBuf)> =
        files.flatten().filter_map(|f| start_of(&f.path()).map(|s| (s, f.path()))).collect();
    found.sort_by(|a, b| b.cmp(a));
    let now = now();
    let entry = |(start, path): (u64, PathBuf)| {
        let mut head = vec![];
        fs::File::open(&path).ok()?.take(256).read_to_end(&mut head).ok()?;
        let game = Reader(&head).header()?.game;
        Some(Entry { game, when: when(start, now), path })
    };
    found.into_iter().filter_map(entry).take(most).collect()
}

/// Deletes recordings that are older than the user wants to keep.
pub fn prune(folder: &Path, days: u64) {
    let oldest = now().saturating_sub(days * 86400);
    for f in fs::read_dir(folder).into_iter().flatten().flatten() {
        if start_of(&f.path()).is_some_and(|s| s < oldest) {
            let _ = fs::remove_file(f.path());
        }
    }
}

/// Writes every frame and every reading as two tables that a spreadsheet can open.
pub fn export(rec: &Recording, folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let clean: String = rec.game.chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    let name = |part: &str| folder.join(format!("{clean}-{}-{part}.csv", rec.start));
    let mut out = io::BufWriter::new(fs::File::create(name("frames"))?);
    // 1 while the game was loading, which the report leaves out.
    writeln!(out, "seconds,frame_ms,loading")?;
    let loading = loading::of(rec);
    let mut at = 0u64;
    for &f in &rec.frames {
        let from = at as f64 / 1e6;
        at += u64::from(f);
        let end = at as f64 / 1e6;
        let loads = u8::from(loading::touches(&loading, from as f32, end as f32));
        writeln!(out, "{end:.4},{:.3},{loads}", f as f32 / 1e3)?;
    }
    out.flush()?;
    let mut out = io::BufWriter::new(fs::File::create(name("readings"))?);
    let head = "seconds,cpu_percent,busiest_core_percent,gpu_percent,cpu_ghz,gpu_ghz,gpu_celsius,gpu_power_percent,\
                video_memory_gb,video_memory_size_gb,video_memory_in_ram_gb,ram_gb,ram_size_gb,disk_mb_s,disk_wait_ms,\
                paging_mb_s";
    writeln!(out, "{head}")?;
    for (at, r) in &rec.samples {
        write!(out, "{at:.3}")?;
        // SAFETY: as in `Encoder::sample`.
        for v in unsafe { mem::transmute::<Reading, Raw>(*r) } {
            // An empty cell means the PC does not report this.
            if v.is_nan() { write!(out, ",")? } else { write!(out, ",{v:.3}")? }
        }
        writeln!(out)?;
    }
    out.flush()
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub fn local(unix: u64) -> SYSTEMTIME {
    let t = (unix + 11_644_473_600) * 10_000_000;
    let file = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
    unsafe {
        let (mut utc, mut here): (SYSTEMTIME, SYSTEMTIME) = mem::zeroed();
        FileTimeToSystemTime(&file, &mut utc);
        SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut here);
        here
    }
}

pub fn time_of_day(t: &SYSTEMTIME) -> String {
    let half = if t.wHour < 12 { "am" } else { "pm" };
    format!("{}:{:02} {half}", (t.wHour + 11) % 12 + 1, t.wMinute)
}

fn when(start: u64, now: u64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let t = local(start);
    let day = |t: &SYSTEMTIME| (t.wYear, t.wMonth, t.wDay);
    let name = match day(&t) {
        d if d == day(&local(now)) => "today".into(),
        d if d == day(&local(now.saturating_sub(86400))) => "yesterday".into(),
        (_, month, day) => format!("{day} {}", MONTHS[(month as usize).clamp(1, 12) - 1]),
    };
    format!("{name} {}", time_of_day(&t))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn reading() -> Reading {
        Reading {
            cpu: 50.0, core: 70.0, gpu: 95.0, cpu_ghz: 5.0, gpu_ghz: 2.6, gpu_temp: 68.0, gpu_power: 80.0, vram: 8.0,
            vram_size: 12.0, spill: 0.2, ram: 18.0, ram_size: 32.0, disk: 5.0, disk_wait: 0.3, paging: 0.0,
        }
    }

    fn folder(name: &str) -> PathBuf {
        let f = std::env::temp_dir().join(format!("cal-perfdiag-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&f);
        f
    }

    fn full() -> Encoder {
        let mut e = Encoder::new("Sample Gamé", 1_766_800_000);
        for i in 0..1000 {
            e.frame(6900 + i);
        }
        e.frame(u32::MAX);
        e.sample(1.5, &reading());
        let busy = |name: &str| Usage { pid: 1, name: name.into(), cpu: 30.0, io: 2.0, ram: 310.0 };
        e.look(2.0, 8300.0, &[busy("a.exe"), busy("b.exe")]);
        e.look(3.0, 8301.0, &[busy("b.exe")]);
        e.close_frames();
        e
    }

    #[test]
    fn loading_is_noted_after_everything_else() {
        let mut e = full();
        let before = e.out.len();
        e.frame(7000);
        e.loading(&[(0.0, 12.5), (60.0, 63.25)]);
        let r = decode(&e.out).unwrap();
        assert_eq!((r.frames.len(), r.loading), (1002, Some(vec![(0.0, 12.5), (60.0, 63.25)])));
        // What 0.1.x reads: it stops at the first block it does not know, which is the last one here.
        let known = e.out.len() - 2 - 4 * 4;
        assert_eq!((e.out[known], known > before), (b'P', true));
        let old = decode(&e.out[..known]).unwrap();
        assert_eq!((old.frames.len(), old.looks.len(), old.loading), (1002, 2, None));
        let mut none = full();
        none.loading(&[]);
        assert_eq!(decode(&none.out).unwrap().loading, Some(vec![]), "no loading is not the same as not knowing");
        let mut odd = full();
        odd.loading(&[(5.0, 4.0), (f32::NAN, 9.0), (6.0, f32::INFINITY), (7.0, 8.0), (7.5, 9.0), (-1.0, 20.0)]);
        assert_eq!(decode(&odd.out).unwrap().loading, Some(vec![(7.0, 8.0)]));
    }

    #[test]
    fn upscaling_and_frame_generation_are_noted_last() {
        let mut e = full();
        e.loading(&[(1.0, 2.0)]);
        let known = e.out.len();
        e.boost("DLSS", "DLSS 2x");
        let r = decode(&e.out).unwrap();
        assert_eq!((r.boost, r.loading), (["DLSS".to_string(), "DLSS 2x".to_string()], Some(vec![(1.0, 2.0)])));
        // What 0.2.0 reads: everything in front of the block it does not know.
        assert_eq!(e.out[known], b'U');
        assert_eq!(decode(&e.out[..known]).unwrap().boost, [String::new(), String::new()]);
    }

    #[test]
    fn errors_are_noted_last() {
        let mut e = full();
        e.boost("DLSS", "Off");
        let known = e.out.len();
        let all = [LogError { file: "a.log".into(), line: "Error: é".into(), times: 300 }];
        e.errors(&all);
        assert_eq!(decode(&e.out).unwrap().errors.as_deref(), Some(&all[..]));
        // What 0.3.0 reads: everything in front of the block it does not know.
        assert_eq!(e.out[known], b'E');
        let old = decode(&e.out[..known]).unwrap();
        assert_eq!((old.boost[0].as_str(), old.errors), ("DLSS", None));
        let mut none = full();
        none.errors(&[]);
        assert_eq!(decode(&none.out).unwrap().errors, Some(vec![]), "finding none is not the same as not looking");
    }

    #[test]
    fn bursts_are_evened_out_when_a_recording_is_read() {
        let make = |boost: &str, most: u8| {
            let mut e = Encoder::new("A", 1);
            (0..400).for_each(|i| e.frame(if i % 4 == 0 { 15_000 } else { 1000 }));
            e.boost("DLSS", boost);
            e.errors(&[]);
            e.burst(most);
            decode(&e.out).unwrap()
        };
        let whole = make("Off", 0);
        assert_eq!((whole.frames[40], whole.usual.len()), (15_000, 0));
        // It mostly ran without, or is from 0.3.0, which only noted the name.
        for r in [make("Off", 4), make("DLSS 4x", 0)] {
            assert!(r.frames[40..].iter().all(|f| (4000..7000).contains(f)) && r.usual.len() == 400);
            assert_eq!(r.frames.iter().sum::<u32>(), whole.frames.iter().sum());
        }
    }

    #[test]
    fn a_recording_survives_a_round_trip() {
        let r = decode(&full().out).unwrap();
        assert_eq!((r.game.as_str(), r.start, r.frames.len()), ("Sample Gamé", 1_766_800_000, 1001));
        assert_eq!((r.frames[0], r.frames[999], r.frames[1000]), (6900, 7899, u32::MAX));
        assert_eq!(r.samples, [(1.5, reading())]);
        assert_eq!(r.names, ["a.exe", "b.exe"]);
        assert_eq!((r.looks[1].apps[0].name, r.looks[1].game_ram), (1, 8301.0));
    }

    #[test]
    fn a_cut_or_damaged_file_never_breaks_the_app() {
        let mut good = full();
        good.loading(&[(0.5, 2.0), (3.0, 4.0)]);
        good.boost("DLSS", "FSR 2x");
        good.errors(&[LogError { file: "a.log".into(), line: "Error: a".into(), times: 2 }]);
        good.burst(4);
        let good = good.out;
        for cut in 0..good.len() {
            let _ = decode(&good[..cut]);
        }
        let mut seed = 1u32;
        for turn in 0..3000 {
            let mut bad = good.clone();
            for _ in 0..4 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let at = seed as usize % bad.len();
                bad[at] = (seed >> 24) as u8;
            }
            if let Some(r) = decode(&bad) {
                assert!(r.looks.iter().flat_map(|l| &l.apps).all(|a| (a.name as usize) < r.names.len()));
                assert!(r.loading.iter().flatten().all(|l| l.0 < l.1) && r.loading.iter().all(|l| l.is_sorted()));
                if turn % 100 == 0 {
                    loading::of(&Recording { loading: None, ..r });
                }
            }
        }
    }

    #[test]
    fn files_are_listed_newest_first_and_pruned() {
        let f = folder("list");
        for (age, game) in [(100 * 86400, "Old"), (3600, "New"), (2 * 86400, "Middle")] {
            Writer::new(&f, game, now() - age).unwrap().flush().unwrap();
        }
        fs::write(f.join("notes.txt"), "mine").unwrap();
        let names = |most| list(&f, most).iter().map(|e| e.game.clone()).collect::<Vec<_>>();
        assert_eq!(names(9), ["New", "Middle", "Old"]);
        assert_eq!(names(1), ["New"]);
        prune(&f, 90);
        assert_eq!(names(9), ["New", "Middle"]);
        assert!(f.join("notes.txt").exists(), "only recordings may be deleted");
        Writer::new(&f, "Short", now()).unwrap().discard();
        assert_eq!(names(9).len(), 2);
        let rec = decode(&full().out).unwrap();
        export(&rec, &f.join("exports")).unwrap();
        let table = fs::read_to_string(f.join("exports/Sample-Gamé-1766800000-readings.csv")).unwrap();
        let cells: Vec<usize> = table.lines().map(|l| l.split(',').count()).collect();
        assert_eq!(cells, [FIELDS + 1; 2]);
        export(&Recording { loading: Some(vec![(1.0, 2.0)]), ..rec }, &f.join("exports")).unwrap();
        let table = fs::read_to_string(f.join("exports/Sample-Gamé-1766800000-frames.csv")).unwrap();
        let loads: Vec<_> = table.lines().map(|l| l.rsplit_once(',').unwrap().1).collect();
        assert_eq!((loads[0], loads[1], loads[1000]), ("loading", "0", "0"));
        assert!((130..150).contains(&loads.iter().filter(|l| **l == "1").count()));
        fs::remove_dir_all(&f).unwrap();
    }

    #[test]
    fn dates_read_naturally() {
        let now = 1_766_800_000;
        assert!(when(now, now).starts_with("today "));
        assert!(when(now - 86400, now).starts_with("yesterday "));
        assert!(when(now - 10 * 86400, now).contains(" Dec "));
        let at = |h, m| time_of_day(&SYSTEMTIME { wHour: h, wMinute: m, ..unsafe { mem::zeroed() } });
        assert_eq!([at(0, 5), at(12, 0), at(20, 14)], ["12:05 am", "12:00 pm", "8:14 pm"]);
    }
}
