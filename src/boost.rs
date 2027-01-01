// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Which upscaler and which frame generation a game uses. The game is not opened for this either:
//! games and graphics drivers announce their frames to Windows, and Windows knows which programs
//! have loaded a file. Many games load several upscalers and use one, and then `busy` tells which.
//! An upscaler that is built into the game's own file cannot be seen this way.
use crate::busy::{Look, Place};
use crate::trace::{Mark, What};
use std::{
    collections::VecDeque,
    fs, mem,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
    thread::JoinHandle,
};
use windows_sys::Wdk::Storage::FileSystem::NtQueryInformationFile;

/// How each file name begins, with the upscaler or the frame generation it holds. The first match counts.
const KNOWN: [(&str, Part); 12] = [
    ("nvngx_dlssg", Part::Maker("DLSS")),
    ("nvngx_dlss", Part::Upscaler("DLSS")),
    ("libxess_fg", Part::Maker("XeSS")),
    ("libxess", Part::Upscaler("XeSS")),
    ("amd_fidelityfx_framegeneration", Part::Maker("FSR")),
    ("amd_fidelityfx_upscaler", Part::Upscaler("FSR")),
    ("amd_fidelityfx_dx12", Part::Upscaler("FSR")),
    ("amd_fidelityfx_vk", Part::Upscaler("FSR")),
    ("ffx_frameinterpolation", Part::Maker("FSR")),
    ("ffx_fsr2_api", Part::Upscaler("FSR")),
    ("ffx_fsr3upscaler", Part::Upscaler("FSR")),
    ("ffx_fsr3", Part::Upscaler("FSR")),
];
/// Where NVIDIA's driver keeps newer DLSS files, which can replace the ones that came with a game.
const NGX: &str = r"NVIDIA\NGX\models";
const NGX_KINDS: [(&str, Part); 3] =
    [("dlss", Part::Upscaler("DLSS")), ("dlssd", Part::Upscaler("DLSS")), ("dlssg", Part::Maker("DLSS"))];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Upscaler(&'static str),
    Maker(&'static str),
}

impl Part {
    /// 0 for an upscaler and 1 for frame generation, and the name.
    fn split(self) -> (usize, &'static str) {
        match self {
            Part::Upscaler(name) => (0, name),
            Part::Maker(name) => (1, name),
        }
    }
}

fn part(name: &str) -> Option<Part> {
    let name = name.to_lowercase();
    KNOWN.iter().find(|k| name.starts_with(k.0) && name.ends_with(".dll")).map(|k| k.1)
}

struct File {
    path: PathBuf,
    part: Part,
    loaded: bool,
}

impl File {
    /// AMD has one file for upscaling and for frame generation. It is listed as the upscaler.
    fn both(&self) -> bool {
        let name = self.path.file_name().map_or(String::new(), |n| n.to_string_lossy().to_lowercase());
        name.starts_with("amd_fidelityfx_dx12") || name.starts_with("amd_fidelityfx_vk")
    }
}

/// A file has to be seen at work this often before that counts.
const LEAST: u32 = 3;

/// The upscaler (0) or the frame generation (1) that is clearly at work. Each file comes with how
/// often it was seen at work.
fn leader(files: &[(&File, u32)], kind: usize) -> Option<&'static str> {
    let own = |f: &File| f.part.split().0 == kind && !f.both();
    let others: u32 = files.iter().filter(|f| own(f.0)).map(|f| f.1).sum();
    let mut names: Vec<(&str, u32)> = vec![];
    for (f, hits) in files {
        // AMD's one file can be at work for the other kind, so any file that does only this goes first.
        if !own(f) && (!f.both() || others >= LEAST) {
            continue;
        }
        let name = f.part.split().1;
        match names.iter_mut().find(|n| n.0 == name) {
            Some(n) => n.1 += hits,
            None => names.push((name, *hits)),
        }
    }
    let &(name, most) = names.iter().max_by_key(|n| n.1)?;
    let next = names.iter().filter(|n| n.0 != name).map(|n| n.1).max().unwrap_or(0);
    (most >= LEAST && most >= next * 4).then_some(name)
}

/// The folder that holds the whole game. Engines keep the program a few folders deep, and the
/// upscalers often somewhere beside it.
fn root(exe: &Path) -> Option<PathBuf> {
    const INNER: [&str; 15] = [
        "bin", "bin64", "binaries", "win64", "win32", "wingdk", "x64", "x86", "windows", "retail", "release", "shipping", "game",
        "system", "dx12",
    ];
    let folder = exe.parent()?;
    let is = |p: &Path, names: &[&str]| p.file_name().is_some_and(|n| names.iter().any(|i| n.eq_ignore_ascii_case(i)));
    // Steam's games each have one folder in "common".
    if let Some(game) = folder.ancestors().find(|a| a.parent().is_some_and(|p| is(p, &["common"]))) {
        return Some(game.into());
    }
    // A drive and its own folder are two parts. A whole drive is never searched.
    let up = |p: &'_ Path, least: usize| p.parent().filter(|p| p.components().count() >= least).map(Path::to_path_buf);
    let mut at = Some(folder.to_path_buf()).filter(|f| f.components().count() > 2)?;
    let mut unreal = false;
    while is(&at, &INNER) {
        unreal |= is(&at, &["binaries"]);
        let Some(next) = up(&at, 3) else { break };
        at = next;
    }
    // Unreal keeps its plugins one folder further up. That must not be a folder like "Program Files".
    Some(if unreal { up(&at, 4).unwrap_or(at) } else { at })
}

/// Looks through the game's folders for the files in `KNOWN`.
fn search(root: &Path) -> Vec<File> {
    let mut found = vec![];
    let mut folders = vec![(root.to_path_buf(), 0)];
    let mut looked = 0;
    while let Some((folder, depth)) = folders.pop() {
        looked += 1;
        if looked > 5000 || found.len() >= 24 {
            break;
        }
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() && depth < 10 {
                folders.push((entry.path(), depth + 1));
            } else if let Some(part) = kind.is_file().then(|| part(&entry.file_name().to_string_lossy())).flatten() {
                found.push(File { path: entry.path(), part, loaded: false });
            }
        }
    }
    found
}

/// The newest version of each file in NVIDIA's own folder.
fn newer(models: &Path) -> Vec<File> {
    let mut found = vec![];
    for (kind, part) in NGX_KINDS {
        let versions = fs::read_dir(models.join(kind).join("versions")).into_iter().flatten().flatten();
        let newest = versions.max_by_key(|v| v.file_name().to_string_lossy().parse::<u32>().unwrap_or(0));
        let files = newest.and_then(|n| fs::read_dir(n.path().join("files")).ok()).into_iter().flatten().flatten();
        found.extend(files.take(4).map(|f| File { path: f.path(), part, loaded: false }));
    }
    found
}

/// Whether a program has a file open or loaded. Windows is asked about the file, not the program.
fn uses(pid: u32, file: &Path) -> bool {
    const ATTRIBUTES: u32 = 0x80;
    const PROCESSES_USING_FILE: i32 = 47;
    let Ok(file) = fs::OpenOptions::new().access_mode(ATTRIBUTES).open(file) else { return false };
    // The number of programs, and then their ids.
    let mut list = [0usize; 128];
    // SAFETY: Windows writes at most `size` bytes into `list`.
    let result = unsafe {
        let mut status = mem::zeroed();
        let size = size_of_val(&list) as u32;
        NtQueryInformationFile(file.as_raw_handle(), &mut status, list.as_mut_ptr().cast(), size, PROCESSES_USING_FILE)
    };
    let count = (list[0] as u32 as usize).min(list.len() - 1);
    result >= 0 && list[1..=count].contains(&(pid as usize))
}

/// What came in between two looks.
#[derive(Clone, Copy, Default)]
struct Count {
    /// Frames that were handed to Windows, generated ones included.
    frames: u32,
    /// Frames the game itself says it began, and says it showed.
    starts: u32,
    shows: u32,
    /// Frames of its own that the game gave to NVIDIA's frame generation.
    fed: u32,
    /// Frames that were announced as generated, in the order of `MAKERS`.
    made: [u32; 3],
    /// The game began to announce its frames somewhere in this look, so some of them are not in `own`.
    partly: bool,
}

impl Count {
    /// The game's own frames. Hogwarts Legacy stops announcing them once XeSS was chosen, also after
    /// going back to DLSS, and then only those for NVIDIA's frame generation are left.
    fn own(&self) -> u32 {
        [self.shows, self.starts, self.fed].into_iter().find(|&n| n > 0).unwrap_or(0)
    }
}

/// The numbers that stand for generated frames in Intel's open format, which AMD uses too.
const MAKERS: [(u8, &str); 3] = [(50, "XeSS"), (101, "FSR"), (AFMF, "AFMF")];
/// AMD's driver adds these after the game is done with the frame, so they are not among its frames.
const AFMF: u8 = 100;
/// Looks that are kept: two seconds.
const KEPT: usize = 8;
/// Looks without generated frames after which they count as switched off: fifteen seconds. Games
/// stop generating frames in their menus, so a shorter time says nothing. Whether a menu is open
/// cannot be told from how the mouse moves: Hogwarts Legacy moves the hidden pointer in play too.
const PATIENCE: u32 = 60;

/// What was found, in words that fit the overlay. Empty when nothing was.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Found {
    /// Such as "DLSS".
    pub upscaler: String,
    /// Such as "DLSS 2x", or "Off" when every frame is known to be the game's own.
    pub maker: String,
    /// Shown frames for each one that the game drew, when that was measured.
    pub times: Option<f32>,
    /// How many upscalers and makers of frames the game has loaded. With more than one, a name
    /// above is the one that was seen at work, and no name means that this is not known.
    pub loaded: [usize; 2],
    /// The maker is the one from before, and adds no frames right now, as in a menu.
    pub paused: bool,
    /// Frame generation is switched on and adds no frames, also not after a while.
    pub idle: bool,
    /// What ran before it was switched off, if anything did.
    pub before: String,
}

/// The frame generation that was last seen for a full two seconds.
#[derive(Clone, Copy)]
struct Held {
    by: Option<&'static str>,
    number: u32,
    /// Looks since then that saw something else.
    other: u32,
}

impl Held {
    /// It was gone for so long that it must be switched off.
    fn over(&self) -> bool {
        self.other >= PATIENCE
    }
}

pub struct Boost {
    files: Vec<File>,
    searching: Option<JoinHandle<Vec<File>>>,
    next: usize,
    counts: VecDeque<Count>,
    /// The last frame numbers, because a frame can be announced more than once.
    last: [Option<u32>; 2],
    /// Shown frames for each one of the game, and for how many looks in a row.
    steady: (Option<u32>, usize),
    /// For how many looks NVIDIA's frame generation got frames and added none.
    idle: usize,
    held: Option<Held>,
    /// The game hides the mouse pointer while it is played, so a pointer means a menu.
    hides: bool,
    /// For how many looks the pointer has been there.
    pointer: u32,
    work: Work,
}

/// Finds out which of several loaded files are at work.
#[derive(Default)]
struct Work {
    look: Option<Look>,
    /// Positions of the loaded files, and where they are in the game's memory.
    files: Vec<usize>,
    places: Option<Vec<Place>>,
    /// How often each was at work since the last clear answer, for the upscaler and the frame generation.
    hits: [Vec<u32>; 2],
    answer: [Option<&'static str>; 2],
    /// Looks in a row that saw nothing at work.
    quiet: [u8; 2],
    /// The last look saw nothing of the answer.
    missed: [bool; 2],
    looks: u32,
    /// What the last look saw.
    #[cfg(feature = "boost-log")]
    last: Vec<u32>,
    /// Turns until the next look.
    rest: u8,
}

impl Boost {
    /// Starts looking for the files of a game, which can take a moment on a slow drive.
    pub fn new(exe: &str) -> Self {
        let exe = PathBuf::from(exe);
        let run = move || {
            let mut all = root(&exe).map_or(vec![], |r| search(&r));
            if let Some(data) = std::env::var_os("ProgramData") {
                all.extend(newer(&Path::new(&data).join(NGX)));
            }
            all
        };
        let searching = std::thread::Builder::new().stack_size(256 * 1024).spawn(run).ok();
        Self { searching, ..Self::empty() }
    }

    fn empty() -> Self {
        Self {
            files: vec![],
            searching: None,
            next: 0,
            counts: VecDeque::new(),
            last: [None; 2],
            steady: (None, 0),
            idle: 0,
            held: None,
            hides: false,
            pointer: 0,
            work: Work::default(),
        }
    }

    /// Checks the next two files. Each takes Windows a few milliseconds, so never all at once.
    pub fn look(&mut self, pid: u32) {
        if let Some(done) = self.searching.take_if(|s| s.is_finished()) {
            self.files = done.join().unwrap_or_default();
        }
        for _ in 0..self.files.len().min(2) {
            self.next = (self.next + 1) % self.files.len();
            let f = &mut self.files[self.next];
            f.loaded = uses(pid, &f.path);
        }
    }

    /// The different upscalers (0) or makers of frames (1) that the game has loaded.
    fn loaded(&self, kind: usize) -> Vec<&'static str> {
        let mut names = vec![];
        for (k, name) in self.files.iter().filter(|f| f.loaded).map(|f| f.part.split()) {
            if k == kind && !names.contains(&name) {
                names.push(name);
            }
        }
        // AMD's one file could be the maker too. Alone it says nothing about that.
        if kind == 1 && !names.is_empty() && !names.contains(&"FSR") && self.files.iter().any(|f| f.loaded && f.both()) {
            names.push("FSR");
        }
        names
    }

    /// What `found` goes by right now.
    #[cfg(feature = "boost-log")]
    pub fn log(&self) -> String {
        let name = |i: usize| self.files[i].path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
        let seen: Vec<String> = self.work.files.iter().zip(&self.work.last).map(|(&i, h)| format!("{}={h}", name(i))).collect();
        let sum = |f: fn(&Count) -> u32| self.counts.iter().map(f).sum::<u32>();
        format!(
            "frames {} starts {} shows {} fed {} made {:?} number {:?} pointer {} hides {} | look {} quiet {:?} answer {:?} at work [{}] places {} | {:?}",
            sum(|c| c.frames), sum(|c| c.starts), sum(|c| c.shows), sum(|c| c.fed), self.counts.iter().map(|c| c.made.iter().sum::<u32>()).sum::<u32>(),
            self.number(), self.pointer, self.hides, self.work.looks, self.work.quiet, self.work.answer, seen.join(" "),
            self.work.places.as_ref().map_or(0, |p| p.len()), self.found()
        )
    }

    /// Finds out which files are at work, if the game has loaded more than it can use at once. To be
    /// called twice a second. A look takes one and a half, and happens on its own thread.
    pub fn watch(&mut self, pid: u32, playing: bool) {
        if let Some(look) = self.work.look.take_if(|l| l.is_done()) {
            let now = self.now_loaded();
            if let Some(seen) = look.result().filter(|_| now == self.work.files) {
                self.learn(&seen.hits);
                // When nothing turns up, the files are looked up again, in case one was missed.
                let found = !seen.places.is_empty() && self.work.quiet != [3; 2];
                self.work.places = found.then_some(seen.places);
            }
        }
        if self.work.look.is_some() {
            return;
        }
        let now = self.now_loaded();
        if now != self.work.files {
            let answer = [0, 1].map(|k| self.work.answer[k].filter(|a| self.loaded(k).contains(a)));
            self.work = Work { hits: [vec![0; now.len()], vec![0; now.len()]], files: now, answer, ..Work::default() };
        }
        self.work.rest = self.work.rest.saturating_sub(1);
        let open = |k: usize| self.loaded(k).len() > 1;
        if !playing || self.work.rest > 0 || !(open(0) || open(1)) {
            return;
        }
        let unclear = [0, 1].iter().any(|&k| open(k) && self.work.answer[k].is_none());
        // The file that was at work has gone quiet, so something may have been changed.
        let missed = [0, 1].iter().any(|&k| open(k) && self.work.answer[k].is_some() && self.work.missed[k]);
        self.work.rest = if missed || unclear && self.work.looks < 10 { 6 } else { 20 };
        self.work.looks += 1;
        let paths = self.work.files.iter().map(|&i| self.files[i].path.clone()).collect();
        self.work.look = Some(Look::start(pid, paths, self.work.places.clone()));
    }

    fn now_loaded(&self) -> Vec<usize> {
        (0..self.files.len()).filter(|&i| self.files[i].loaded).collect()
    }

    /// Takes in how often each loaded file was at work during a look.
    fn learn(&mut self, hits: &[u32]) {
        #[cfg(feature = "boost-log")]
        (self.work.last = hits.to_vec());
        for kind in [0, 1] {
            if kind == 1 && self.number() == Some(1) {
                // No frames are made right now, so the few samples there are say nothing.
                self.work.hits[1] = vec![0; hits.len()];
                self.work.missed[1] = false;
                continue;
            }
            let with = |hits: &[u32]| -> Vec<(&File, u32)> {
                self.work.files.iter().zip(hits).map(|(&i, &h)| (&self.files[i], h)).collect()
            };
            let sum: Vec<u32> = self.work.hits[kind].iter().zip(hits).map(|(a, b)| a + b).collect();
            // One look is enough when it is clear, so that a change in the game's settings shows soon.
            let clear = leader(&with(hits), kind).or_else(|| leader(&with(&sum), kind));
            let none = with(hits).iter().all(|(f, h)| *h == 0 || (f.part.split().0 != kind && !f.both()));
            let answer = clear.or(self.work.answer[kind]);
            let missed = !with(hits).iter().any(|(f, h)| *h > 0 && Some(f.part.split().1) == answer && (f.part.split().0 == kind || f.both()));
            let w = &mut self.work;
            w.missed[kind] = missed;
            w.hits[kind] = if clear.is_some() { vec![0; sum.len()] } else { sum };
            w.quiet[kind] = if none { (w.quiet[kind] + 1).min(3) } else { 0 };
            if clear.is_some() {
                w.answer[kind] = clear;
            } else if w.quiet[kind] >= 3 {
                w.answer[kind] = None;
            }
        }
    }

    /// Takes in what was announced since the last look, the number of frames that were shown, and
    /// whether the mouse pointer is on screen.
    pub fn count(&mut self, pid: u32, frames: usize, marks: &[Mark], pointer: bool) {
        let mut now = Count { frames: frames as u32, ..Default::default() };
        for m in marks {
            match m.what {
                What::Start(id) if m.pid == pid => now.starts += u32::from(self.last[0].replace(id) != Some(id)),
                What::Show(id) if m.pid == pid => now.shows += u32::from(self.last[1].replace(id) != Some(id)),
                What::Feed if m.pid == pid => now.fed += 1,
                // The driver's own frames do not carry the number of the game.
                What::Made(kind) if m.pid == pid || kind == AFMF => {
                    if let Some(i) = MAKERS.iter().position(|k| k.0 == kind) {
                        now.made[i] += 1;
                    }
                }
                _ => {}
            }
        }
        now.partly = now.own() > 0 && self.counts.back().is_some_and(|c| c.own() == 0);
        self.counts.push_back(now);
        if self.counts.len() > KEPT {
            self.counts.pop_front();
        }
        self.hold(pointer);
    }

    /// Frames that the game may hand over in one burst.
    pub fn burst(&self) -> usize {
        self.number().unwrap_or(1).max(self.held.filter(|h| !h.over()).map_or(1, |h| h.number)) as usize
    }

    /// The number that was last seen for a full two seconds, and 1 without any.
    pub fn steady(&self) -> u8 {
        self.held.map_or(1, |h| h.number as u8)
    }

    /// Remembers the frame generation, so that a menu does not look like a change in the settings.
    fn hold(&mut self, pointer: bool) {
        let now = self.number();
        let (own, fed) = self.counts.iter().fold((0, 0), |sum, c| (sum.0 + c.own(), sum.1 + c.fed));
        self.idle = if now == Some(1) && fed * 5 > own * 4 { self.idle + 1 } else { 0 };
        self.steady = (now, if now == self.steady.0 { self.steady.1 + 1 } else { 1 });
        if !pointer && self.pointer >= KEPT as u32 {
            // A menu was closed, and the settings may be different now.
            self.work.rest = self.work.rest.min(4);
        }
        self.pointer = if pointer { self.pointer + 1 } else { 0 };
        if let Some(number) = self.sure().filter(|&n| n > 1) {
            self.hides |= !pointer;
            let before = self.held.filter(|h| h.number == number);
            if before.is_some() || self.steady.1 >= KEPT {
                if before.is_some_and(|h| h.other >= KEPT as u32) {
                    // Frames are generated again after a menu, and the settings may be different now.
                    self.work.rest = self.work.rest.min(4);
                }
                let by = self.times().and_then(|t| t.1).or(self.one(1)).or(before.and_then(|h| h.by));
                self.held = Some(Held { by, number, other: 0 });
                return;
            }
        }
        let measured = self.counts.len() >= KEPT / 2;
        if let Some(h) = self.held.as_mut().filter(|_| measured && !(pointer && self.hides)) {
            h.other = (h.other + 1).min(PATIENCE);
        }
    }

    /// Forgets the counts, after a time in which the game was not measured.
    pub fn pause(&mut self) {
        self.counts.clear();
    }

    /// Shown frames for each one that the game drew, and who made the others if that was announced.
    fn times(&self) -> Option<(f32, Option<&'static str>)> {
        let sum = |f: fn(&Count) -> u32| self.counts.iter().map(f).sum::<u32>() as f32;
        let frames = sum(|c| c.frames);
        if self.counts.len() < KEPT / 2 || frames < 20.0 {
            return None;
        }
        let made: [f32; 3] = std::array::from_fn(|i| self.counts.iter().map(|c| c.made[i]).sum::<u32>() as f32);
        if let Some(i) = (0..3).find(|&i| made[i] > frames * 0.2) {
            let times = if MAKERS[i].0 == AFMF { (frames + made[i]) / frames } else { frames / (frames - made[i]).max(1.0) };
            return Some((times, Some(MAKERS[i].1)));
        }
        // Looks from before the first announcement, or after the last one, would make the number too high.
        let told = self.counts.iter().filter(|c| c.own() > 0 && !c.partly);
        let (frames, own) = told.fold((0, 0), |sum, c| (sum.0 + c.frames, sum.1 + c.own()));
        (own >= 8).then(|| (frames as f32 / own as f32, None))
    }

    /// The upscaler (0) or the maker (1) in use. When several are loaded, it is the one that was
    /// seen at work, because only one can be in use.
    fn one(&self, kind: usize) -> Option<&'static str> {
        let all = self.loaded(kind);
        if all.len() > 1 { self.work.answer[kind] } else { all.first().copied() }
    }

    /// Shown frames for each one of the game as a whole number, which is 1 without frame generation.
    fn number(&self) -> Option<u32> {
        let (times, by) = self.times()?;
        // Without a maker, only a clean multiple is more than an uneven moment.
        let sure = by.is_some() || !self.loaded(1).is_empty() || (times - times.round()).abs() < 0.2;
        if times < 1.5 { Some(1) } else { sure.then_some(times.round().min(9.0) as u32) }
    }

    /// The number, once it can be shown. The frames for NVIDIA's frame generation start slowly, so
    /// without the other announcements it has to stay the same for two seconds.
    fn sure(&self) -> Option<u32> {
        let own = self.counts.iter().any(|c| c.shows + c.starts + c.made.iter().sum::<u32>() > 0);
        self.number().filter(|_| own || self.steady.1 >= KEPT)
    }

    pub fn found(&self) -> Found {
        let (upscaler, maker) = (self.one(0), self.one(1));
        // AMD's one file can be at work for upscaling alone, so more frames have to be measured too.
        let apart = |name: &&'static str| self.files.iter().any(|f| f.loaded && f.part == Part::Maker(name));
        let mut found = Found {
            upscaler: upscaler.unwrap_or("").into(),
            maker: maker.filter(apart).unwrap_or("").into(),
            times: None,
            loaded: [self.loaded(0).len(), self.loaded(1).len()],
            paused: false,
            // Generating frames takes a game two or three seconds to start.
            idle: self.idle >= KEPT * 2,
            before: String::new(),
        };
        let named = |by: Option<&str>, number: u32| by.map_or(String::new(), |n| format!("{n} ")) + &format!("{number}x");
        let number = self.sure();
        match (self.held, number) {
            // Only NVIDIA's announces what it gets.
            _ if found.idle => (found.maker, found.times) = (named(Some("DLSS"), 1), Some(1.0)),
            (Some(h), _) if number != Some(h.number) && !h.over() => (found.maker, found.paused) = (named(h.by, h.number), number == Some(1)),
            (held, Some(1)) => {
                (found.maker, found.times) = ("Off".into(), Some(1.0));
                found.before = held.map_or(String::new(), |h| named(h.by, h.number));
            }
            (_, Some(n)) => {
                let (times, by) = self.times().unwrap_or((n as f32, None));
                (found.maker, found.times) = (named(by.or(maker), n), Some(times));
            }
            _ => {}
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boost(files: &[(&str, bool)]) -> Boost {
        let file = |&(name, loaded): &(&str, bool)| File { path: name.into(), part: part(name).unwrap(), loaded };
        let files = files.iter().map(file).collect();
        Boost { files, ..Boost::empty() }
    }

    /// What was found, without how many files there were.
    fn said(b: &Boost) -> Found {
        Found { loaded: [0; 2], before: String::new(), ..b.found() }
    }

    /// As if one look had seen the loaded files at work this often.
    fn see(b: &mut Boost, hits: &[u32]) {
        b.work.files = b.now_loaded();
        b.work.hits.iter_mut().for_each(|h| h.resize(hits.len(), 0));
        b.learn(hits);
    }

    /// Two seconds of a game that draws 60 frames a second, of which `times` as many are shown.
    fn play(b: &mut Boost, times: usize, what: impl Fn(u32) -> Vec<What>) {
        play_for(b, 2, times, false, what);
    }

    fn play_for(b: &mut Boost, seconds: u32, times: usize, pointer: bool, what: impl Fn(u32) -> Vec<What>) {
        for look in 0..seconds * 4 {
            let marks: Vec<Mark> = (0..15).flat_map(|i| what(look * 15 + i)).map(|what| Mark { pid: 7, what }).collect();
            b.count(7, 15 * times, &marks, pointer);
        }
    }

    fn found(upscaler: &str, maker: &str, times: Option<f32>) -> Found {
        Found { upscaler: upscaler.into(), maker: maker.into(), times, ..Found::default() }
    }

    #[test]
    fn frame_generation_stays_known_while_a_menu_is_open() {
        let paused = Found { paused: true, ..found("DLSS", "DLSS 4x", None) };
        let start = || {
            let mut b = boost(&[("nvngx_dlss.dll", true), ("nvngx_dlssg.dll", true)]);
            play_for(&mut b, 5, 4, false, OWN);
            b
        };
        let mut b = start();
        // The numbers in between, while the last two seconds are half game and half menu, are never shown.
        for _ in 0..8 {
            b.count(7, 15, &(0..15).map(|i| Mark { pid: 7, what: What::Show(i) }).collect::<Vec<_>>(), true);
            assert_eq!(b.found().maker, "DLSS 4x");
        }
        play_for(&mut b, 300, 1, true, OWN);
        assert_eq!(said(&b), paused, "however long the menu is open");
        play_for(&mut b, 2, 4, false, OWN);
        assert_eq!(said(&b), found("DLSS", "DLSS 4x", Some(4.0)));
        // Switched off in that menu, or a menu without a pointer, as with a controller.
        play_for(&mut b, 60, 1, true, OWN);
        play_for(&mut b, 13, 1, false, OWN);
        assert_eq!(said(&b), paused);
        play_for(&mut b, 4, 1, false, OWN);
        assert_eq!(said(&b), found("DLSS", "Off", Some(1.0)));
        assert_eq!((b.found().before.as_str(), b.burst(), b.steady()), ("DLSS 4x", 1, 4));
        // It was only a long menu after all. Nothing in between is shown as a lower number for long.
        play_for(&mut b, 3, 4, false, OWN);
        assert_eq!((said(&b), b.found().before), (found("DLSS", "DLSS 4x", Some(4.0)), String::new()));
        // A lower number that stays is the new one.
        let mut b = start();
        play_for(&mut b, 5, 2, false, OWN);
        assert_eq!(said(&b), found("DLSS", "DLSS 2x", Some(2.0)));
        // A game that always shows a pointer cannot use it to say that a menu is open.
        let mut b = boost(&[("nvngx_dlssg.dll", true)]);
        play_for(&mut b, 5, 2, true, OWN);
        play_for(&mut b, 18, 1, true, OWN);
        assert_eq!(said(&b), found("", "Off", Some(1.0)));
        // The game is out of view, and then no longer says which frames are its own.
        let mut b = start();
        b.pause();
        assert_eq!(said(&b), found("DLSS", "DLSS 4x", None));
        play_for(&mut b, 18, 4, false, |_| vec![]);
        assert_eq!(said(&b), found("DLSS", "DLSS", None));
    }

    /// From a log of Hogwarts Legacy, in which XeSS was chosen for a while and then DLSS 3x.
    #[test]
    fn frame_generation_that_adds_no_frames_is_told_apart() {
        let all = |i| vec![What::Start(i), What::Show(i), What::Feed];
        let mut b = boost(&[("nvngx_dlss.dll", true), ("nvngx_dlssg.dll", true)]);
        play_for(&mut b, 5, 4, false, all);
        assert_eq!(said(&b), found("DLSS", "DLSS 4x", Some(4.0)));
        // The announcements stop, and nothing may be made of the few that are left.
        for _ in 0..40 {
            b.count(7, 60, &[], false);
            assert!(matches!(b.number(), None | Some(4)), "{:?}", b.number());
        }
        play_for(&mut b, 3, 1, false, |_| vec![What::Feed]);
        assert!(!b.found().idle, "it takes a moment to start");
        play_for(&mut b, 3, 1, false, |_| vec![What::Feed]);
        assert_eq!(said(&b), Found { idle: true, ..found("DLSS", "DLSS 1x", Some(1.0)) });
        // It works again, and the number is known without the other announcements. The first ones are few.
        for fed in [2, 4, 15, 30].into_iter().chain([20; 14]) {
            b.count(7, 60, &vec![Mark { pid: 7, what: What::Feed }; fed], false);
            let maker = b.found().maker;
            assert!(["DLSS", "DLSS 1x", "DLSS 3x", "DLSS 4x"].contains(&maker.as_str()), "{maker}");
        }
        assert_eq!(said(&b), found("DLSS", "DLSS 3x", Some(3.0)));
        // A game without frame generation never gives it a frame.
        play_for(&mut b, 30, 1, false, OWN);
        assert_eq!(said(&b), found("DLSS", "Off", Some(1.0)));
    }

    /// From a log of Hogwarts Legacy, which draws its first picture a thousand times a second.
    #[test]
    fn the_start_of_a_game_is_no_frame_generation() {
        let mut b = boost(&[("nvngx_dlss.dll", true), ("nvngx_dlssg.dll", true)]);
        (0..20).for_each(|_| b.count(7, 250, &[], false));
        for look in 0..20 {
            let (frames, own) = if look == 0 { (260, 10) } else { (15, 15) };
            let marks: Vec<Mark> = (0..own).map(|i| Mark { pid: 7, what: What::Show(look * 15 + i) }).collect();
            b.count(7, frames, &marks, false);
            assert!(["DLSS", "Off"].contains(&b.found().maker.as_str()), "{}", b.found().maker);
        }
        assert_eq!(said(&b), found("DLSS", "Off", Some(1.0)));
    }

    /// From a log of Hogwarts Legacy: every file turns up now and then, also when it does nothing.
    #[test]
    fn a_stray_sample_names_no_maker_while_no_frames_are_made() {
        let mut b = boost(&ALL);
        play(&mut b, 1, OWN);
        (0..4).for_each(|_| see(&mut b, &[0, 4, 0, 0, 1]));
        play(&mut b, 2, OWN);
        assert_eq!(said(&b), found("DLSS", "2x", Some(2.0)));
        see(&mut b, &[0, 4, 0, 8, 1]);
        assert_eq!(said(&b), found("DLSS", "DLSS 2x", Some(2.0)));
    }

    #[test]
    fn a_change_is_looked_for_as_soon_as_the_answer_goes_quiet() {
        let mut b = boost(&ALL);
        see(&mut b, &[0, 9, 0, 9, 0]);
        assert_eq!(b.work.missed, [false; 2]);
        see(&mut b, &[2, 0, 0, 9, 0]);
        assert_eq!((b.work.missed, b.work.answer[0]), ([true, false], Some("DLSS")), "two samples are not enough");
        see(&mut b, &[2, 0, 0, 9, 0]);
        assert_eq!((b.work.missed[0], b.work.answer[0]), (false, Some("FSR")));
    }

    #[test]
    fn a_closed_menu_is_followed_by_a_new_look() {
        let mut b = boost(&ALL);
        b.work.rest = 20;
        play_for(&mut b, 1, 1, true, OWN);
        play_for(&mut b, 1, 1, false, OWN);
        assert_eq!(b.work.rest, 20, "a pointer that only flashes up is no menu");
        play_for(&mut b, 3, 1, true, OWN);
        assert_eq!(b.work.rest, 20);
        play_for(&mut b, 1, 1, false, OWN);
        assert_eq!(b.work.rest, 4);
    }

    #[test]
    fn files_are_known_by_name() {
        assert_eq!(part("nvngx_dlss.dll"), Some(Part::Upscaler("DLSS")));
        assert_eq!(part("nvngx_dlssd.dll"), Some(Part::Upscaler("DLSS")));
        assert_eq!(part("NVNGX_DLSSG.dll"), Some(Part::Maker("DLSS")));
        assert_eq!(part("libxess_dx11.dll"), Some(Part::Upscaler("XeSS")));
        assert_eq!(part("libxess_fg.dll"), Some(Part::Maker("XeSS")));
        assert_eq!(part("ffx_fsr2_api_dx12_x64.dll"), Some(Part::Upscaler("FSR")));
        assert_eq!(part("amd_fidelityfx_framegeneration_dx12.dll"), Some(Part::Maker("FSR")));
        assert_eq!(part("nvngx_dlss.txt"), None);
        assert_eq!(part("sl.dlss.dll"), None, "this one is loaded even when DLSS is not used");
    }

    #[test]
    fn frame_generation_is_measured_from_the_games_own_frames() {
        let both = [("nvngx_dlss.dll", true), ("nvngx_dlssg.dll", true)];
        for times in 2..=6 {
            let mut b = boost(&both);
            play(&mut b, times, |id| vec![What::Start(id), What::Show(id), What::Show(id)]);
            assert_eq!(said(&b), found("DLSS", &format!("DLSS {times}x"), Some(times as f32)));
        }
        let mut b = boost(&both);
        play(&mut b, 1, |id| vec![What::Show(id)]);
        assert_eq!(said(&b), found("DLSS", "Off", Some(1.0)), "loaded, but switched off in the game");
        let mut b = boost(&[]);
        play(&mut b, 2, |id| vec![What::Start(id)]);
        assert_eq!(said(&b), found("", "2x", Some(2.0)), "only the start is announced, and the maker is unknown");
    }

    #[test]
    fn announced_frames_name_their_maker() {
        let mut b = boost(&[("amd_fidelityfx_dx12.dll", true)]);
        play(&mut b, 2, |_| vec![What::Made(1), What::Made(101)]);
        assert_eq!(said(&b), found("FSR", "FSR 2x", Some(2.0)));
        let mut b = boost(&[]);
        play(&mut b, 3, |_| vec![What::Made(1), What::Made(50), What::Made(50)]);
        assert_eq!(said(&b), found("", "XeSS 3x", Some(3.0)));
        // AMD's driver adds its frames later and under another program's number.
        let mut b = boost(&[]);
        for _ in 0..8 {
            b.count(7, 15, &[Mark { pid: 4, what: What::Made(100) }; 15], false);
        }
        assert_eq!(said(&b), found("", "AFMF 2x", Some(2.0)));
    }

    /// What Hogwarts Legacy loads at the start, whatever is chosen in its settings.
    const ALL: [(&str, bool); 6] = [
        ("amd_fidelityfx_dx12.dll", true), ("nvngx_dlss.dll", true), ("libxess.dll", true),
        ("nvngx_dlssg.dll", true), ("libxess_fg.dll", true), ("nvngx_dlssd.dll", false),
    ];
    const OWN: fn(u32) -> Vec<What> = |id| vec![What::Show(id)];

    #[test]
    fn several_loaded_upscalers_are_never_listed() {
        let mut b = boost(&ALL);
        assert_eq!(b.found(), Found { loaded: [3, 3], ..Found::default() });
        play(&mut b, 3, OWN);
        assert_eq!(said(&b), found("", "3x", Some(3.0)), "the number is measured, and the maker is not known");
    }

    #[test]
    fn the_file_at_work_is_the_one_in_use() {
        let mut b = boost(&ALL);
        play(&mut b, 4, OWN);
        see(&mut b, &[0, 40, 0, 25, 0]);
        assert_eq!(said(&b), found("DLSS", "DLSS 4x", Some(4.0)));
        see(&mut b, &[0, 0, 30, 0, 20]);
        assert_eq!(said(&b), found("XeSS", "XeSS 4x", Some(4.0)), "changed in the game's settings");
        // AMD's one file does both, and each of the two can be mixed with another maker's.
        see(&mut b, &[30, 0, 0, 0, 0]);
        assert_eq!(said(&b), found("FSR", "FSR 4x", Some(4.0)));
        see(&mut b, &[30, 20, 0, 0, 0]);
        assert_eq!(said(&b), found("DLSS", "FSR 4x", Some(4.0)));
        see(&mut b, &[30, 0, 0, 12, 0]);
        assert_eq!(said(&b), found("FSR", "DLSS 4x", Some(4.0)));
        // What a generated frame says about itself counts more.
        play_for(&mut b, 4, 2, false, |_| vec![What::Made(1), What::Made(50)]);
        assert_eq!(said(&b), found("FSR", "XeSS 2x", Some(2.0)));
    }

    #[test]
    fn frame_generation_is_not_claimed_from_upscaling_alone() {
        let mut b = boost(&ALL);
        see(&mut b, &[30, 0, 0, 0, 0]);
        assert_eq!(said(&b), found("FSR", "", None));
        play(&mut b, 1, OWN);
        assert_eq!(said(&b), found("FSR", "Off", Some(1.0)));
    }

    #[test]
    fn a_few_samples_add_up_and_a_mix_says_nothing() {
        let mut b = boost(&ALL);
        see(&mut b, &[0, 2, 0, 0, 0]);
        assert_eq!(said(&b).upscaler, "");
        see(&mut b, &[0, 2, 0, 0, 0]);
        assert_eq!(said(&b).upscaler, "DLSS");
        see(&mut b, &[0, 20, 15, 0, 0]);
        assert_eq!(said(&b).upscaler, "DLSS", "unclear, so it stays");
        for _ in 0..3 {
            assert_eq!(said(&b).upscaler, "DLSS");
            see(&mut b, &[0; 5]);
        }
        assert_eq!(said(&b).upscaler, "", "nothing is at work any more");
    }

    #[test]
    fn nothing_is_claimed_without_a_sign() {
        assert_eq!(boost(&[]).found(), Found::default());
        assert_eq!(boost(&[("nvngx_dlss.dll", false), ("libxess.dll", false)]).found(), Found::default());
        assert_eq!(boost(&[("nvngx_dlss.dll", true), ("libxess.dll", false)]).found().loaded, [1, 0]);
        // A game that announces nothing, and another program that does.
        let mut b = boost(&[("libxess.dll", true), ("nvngx_dlssg.dll", true)]);
        for _ in 0..8 {
            b.count(7, 30, &[Mark { pid: 9, what: What::Show(1) }], false);
        }
        assert_eq!(said(&b), found("XeSS", "DLSS", None));
        // An uneven moment is not a multiple.
        let mut b = boost(&[]);
        for look in 0..8 {
            let marks: Vec<Mark> = (0..10).map(|i| Mark { pid: 7, what: What::Show(look * 10 + i) }).collect();
            b.count(7, 26, &marks, false);
        }
        assert_eq!(said(&b), Found::default());
        play(&mut b, 2, |id| vec![What::Show(id)]);
        b.pause();
        assert_eq!(said(&b), Found::default());
    }

    #[test]
    fn the_whole_game_is_searched_and_nothing_beside_it() {
        let root = |p: &str| super::root(Path::new(p)).unwrap().to_string_lossy().into_owned();
        assert_eq!(root(r"F:\Steam\steamapps\common\Ready Or Not\ReadyOrNot\Binaries\Win64\a.exe"), r"F:\Steam\steamapps\common\Ready Or Not");
        assert_eq!(root(r"C:\Program Files\Epic Games\X\Proj\Binaries\Win64\a.exe"), r"C:\Program Files\Epic Games\X");
        assert_eq!(root(r"C:\Program Files\Epic Games\X\a.exe"), r"C:\Program Files\Epic Games\X");
        assert_eq!(root(r"D:\Old\bin\x64\a.exe"), r"D:\Old");
        assert_eq!(root(r"D:\Proj\Binaries\Win64\a.exe"), r"D:\Proj");
        assert_eq!(root(r"D:\bin\a.exe"), r"D:\bin");
        assert!(["", "a.exe", r"D:\a.exe"].iter().all(|p| super::root(Path::new(p)).is_none()), "a whole drive is never searched");
    }

    /// Loads a file and lets it go again, which Windows must notice both times.
    #[test]
    fn windows_knows_which_program_loaded_a_file() {
        use windows_sys::Win32::{Foundation::FreeLibrary, System::LibraryLoader::LoadLibraryW};
        let folder = std::env::temp_dir().join(format!("cal-perfdiag-boost-{}", std::process::id()));
        let deep = folder.join("Plugins").join("Nvidia");
        fs::create_dir_all(&deep).unwrap();
        let file = deep.join("nvngx_dlss.dll");
        fs::copy(r"C:\Windows\System32\version.dll", &file).unwrap();
        let me = std::process::id();
        let mut b = boost(&[]);
        b.files = search(&folder);
        assert_eq!(b.files.len(), 1);
        b.look(me);
        assert_eq!(b.found().upscaler, "", "it is there, but not loaded");
        let wide: Vec<u16> = file.to_str().unwrap().encode_utf16().chain([0]).collect();
        let loaded = unsafe { LoadLibraryW(wide.as_ptr()) };
        assert!(!loaded.is_null());
        b.look(me);
        assert_eq!(b.found().upscaler, "DLSS");
        b.look(4);
        assert_eq!(b.found().upscaler, "", "another program did not load it");
        unsafe { FreeLibrary(loaded) };
        b.look(me);
        assert_eq!(b.found().upscaler, "");
        fs::remove_dir_all(&folder).unwrap();
    }

    /// Loads the files of three upscalers, lets one work as little as a real one does, and then another.
    /// Windows only takes samples for an admin: `.\build.ps1 test file_is_at_work '--' --ignored --nocapture`
    #[test]
    #[ignore]
    fn windows_sees_which_file_is_at_work() {
        use std::{
            sync::atomic::{AtomicUsize, Ordering},
            time::{Duration, Instant},
        };
        use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        static ACTIVE: AtomicUsize = AtomicUsize::new(0);
        let folder = std::env::temp_dir().join(format!("cal-perfdiag-work-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let names = ["nvngx_dlss.dll", "libxess.dll", "amd_fidelityfx_dx12.dll"];
        let length: Vec<unsafe extern "C" fn(*const u8) -> usize> = names
            .iter()
            .map(|name| unsafe {
                let file = folder.join(name);
                fs::copy(r"C:\Windows\System32\ucrtbase.dll", &file).unwrap();
                let wide: Vec<u16> = file.to_str().unwrap().encode_utf16().chain([0]).collect();
                mem::transmute(GetProcAddress(LoadLibraryW(wide.as_ptr()), c"strlen".as_ptr().cast()).expect("it has this"))
            })
            .collect();
        // A tenth of a millisecond of work in each of 60 frames a second.
        std::thread::spawn(move || {
            let text = [vec![b'a'; 4096], vec![0]].concat();
            loop {
                let (began, work) = (Instant::now(), length[ACTIVE.load(Ordering::Relaxed)]);
                while began.elapsed() < Duration::from_micros(100) {
                    (0..20).for_each(|_| assert_eq!(unsafe { work(std::hint::black_box(text.as_ptr())) }, 4096));
                }
                std::thread::sleep(Duration::from_millis(16));
            }
        });
        let (me, mut b) = (std::process::id(), boost(&[]));
        b.files = search(&folder);
        (0..3).for_each(|_| b.look(me));
        assert_eq!(b.found().loaded, [3, 0], "Windows says that all three are loaded");
        for (i, want) in [(0, "DLSS"), (1, "XeSS"), (2, "FSR")] {
            ACTIVE.store(i, Ordering::Relaxed);
            let began = Instant::now();
            while b.found().upscaler != want && began.elapsed() < Duration::from_secs(30) {
                b.look(me);
                b.watch(me, true);
                std::thread::sleep(Duration::from_millis(100));
            }
            println!("{want} after {:?}, places {:?}", began.elapsed(), b.work.places);
            assert_eq!(b.found().upscaler, want);
        }
    }

    /// What is found for the games on this PC, and how long it takes.
    #[test]
    #[ignore]
    fn installed_games() {
        for exe in std::env::var("CAL_GAMES").unwrap_or_default().split('|').filter(|e| !e.is_empty()) {
            let start = std::time::Instant::now();
            let root = root(Path::new(exe)).unwrap();
            let files = search(&root);
            println!("{} in {:?}", root.display(), start.elapsed());
            files.iter().for_each(|f| println!("  {:?} {}", f.part, f.path.display()));
        }
        let files = newer(&Path::new(&std::env::var("ProgramData").unwrap()).join(NGX));
        files.iter().for_each(|f| println!("  {:?} {}", f.part, f.path.display()));
    }
}
