// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Which upscaler and which frame generation a game uses. The game is not opened for this either:
//! games and graphics drivers announce their frames to Windows, and Windows knows which programs
//! have loaded a file. An upscaler that is built into the game's own file cannot be seen this way.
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

fn part(name: &str) -> Option<Part> {
    let name = name.to_lowercase();
    KNOWN.iter().find(|k| name.starts_with(k.0) && name.ends_with(".dll")).map(|k| k.1)
}

struct File {
    path: PathBuf,
    part: Part,
    loaded: bool,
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
    /// Frames that were announced as generated, in the order of `MAKERS`.
    made: [u32; 3],
}

/// The numbers that stand for generated frames in Intel's open format, which AMD uses too.
const MAKERS: [(u8, &str); 3] = [(50, "XeSS"), (101, "FSR"), (AFMF, "AFMF")];
/// AMD's driver adds these after the game is done with the frame, so they are not among its frames.
const AFMF: u8 = 100;
/// Looks that are kept: two seconds.
const KEPT: usize = 8;

/// What was found, in words that fit the overlay. Empty when nothing was.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Found {
    /// Such as "DLSS".
    pub upscaler: String,
    /// Such as "DLSS 2x", or "Off" when every frame is known to be the game's own.
    pub maker: String,
    /// Shown frames for each one that the game drew, when that was measured.
    pub times: Option<f32>,
}

pub struct Boost {
    files: Vec<File>,
    searching: Option<JoinHandle<Vec<File>>>,
    next: usize,
    counts: VecDeque<Count>,
    /// The last frame numbers, because a frame can be announced more than once.
    last: [Option<u32>; 2],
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
        Self { files: vec![], searching, next: 0, counts: VecDeque::new(), last: [None; 2] }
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

    /// Takes in what was announced since the last look, and the number of frames that were shown.
    pub fn count(&mut self, pid: u32, frames: usize, marks: &[Mark]) {
        let mut now = Count { frames: frames as u32, ..Default::default() };
        for m in marks {
            match m.what {
                What::Start(id) if m.pid == pid => now.starts += u32::from(self.last[0].replace(id) != Some(id)),
                What::Show(id) if m.pid == pid => now.shows += u32::from(self.last[1].replace(id) != Some(id)),
                // The driver's own frames do not carry the number of the game.
                What::Made(kind) if m.pid == pid || kind == AFMF => {
                    if let Some(i) = MAKERS.iter().position(|k| k.0 == kind) {
                        now.made[i] += 1;
                    }
                }
                _ => {}
            }
        }
        self.counts.push_back(now);
        if self.counts.len() > KEPT {
            self.counts.pop_front();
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
        let (starts, shows) = (sum(|c| c.starts), sum(|c| c.shows));
        let own = if shows > 0.0 { shows } else { starts };
        (own >= 8.0).then(|| (frames / own, None))
    }

    pub fn found(&self) -> Found {
        let mut upscalers: Vec<&str> = vec![];
        let mut maker = None;
        for f in self.files.iter().filter(|f| f.loaded) {
            match f.part {
                Part::Upscaler(name) if !upscalers.contains(&name) => upscalers.push(name),
                Part::Maker(name) => maker = Some(name),
                _ => {}
            }
        }
        let mut found = Found { upscaler: upscalers.join(", "), maker: maker.unwrap_or("").into(), times: None };
        if let Some((times, by)) = self.times() {
            // Without a maker, only a clean multiple is more than an uneven moment.
            let sure = by.or(maker).is_some() || (times - times.round()).abs() < 0.2;
            if times < 1.5 {
                (found.maker, found.times) = ("Off".into(), Some(1.0));
            } else if sure {
                let name = by.or(maker).map_or(String::new(), |n| format!("{n} "));
                (found.maker, found.times) = (format!("{name}{:.0}x", times.min(9.0)), Some(times));
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boost(files: &[(&str, bool)]) -> Boost {
        let file = |&(name, loaded): &(&str, bool)| File { path: name.into(), part: part(name).unwrap(), loaded };
        Boost { files: files.iter().map(file).collect(), searching: None, next: 0, counts: VecDeque::new(), last: [None; 2] }
    }

    /// Two seconds of a game that draws 60 frames a second, of which `times` as many are shown.
    fn play(b: &mut Boost, times: usize, what: impl Fn(u32) -> Vec<What>) {
        for look in 0..8u32 {
            let marks: Vec<Mark> = (0..15).flat_map(|i| what(look * 15 + i)).map(|what| Mark { pid: 7, what }).collect();
            b.count(7, 15 * times, &marks);
        }
    }

    fn found(upscaler: &str, maker: &str, times: Option<f32>) -> Found {
        Found { upscaler: upscaler.into(), maker: maker.into(), times }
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
            assert_eq!(b.found(), found("DLSS", &format!("DLSS {times}x"), Some(times as f32)));
        }
        let mut b = boost(&both);
        play(&mut b, 1, |id| vec![What::Show(id)]);
        assert_eq!(b.found(), found("DLSS", "Off", Some(1.0)), "loaded, but switched off in the game");
        let mut b = boost(&[]);
        play(&mut b, 2, |id| vec![What::Start(id)]);
        assert_eq!(b.found(), found("", "2x", Some(2.0)), "only the start is announced, and the maker is unknown");
    }

    #[test]
    fn announced_frames_name_their_maker() {
        let mut b = boost(&[("amd_fidelityfx_dx12.dll", true)]);
        play(&mut b, 2, |_| vec![What::Made(1), What::Made(101)]);
        assert_eq!(b.found(), found("FSR", "FSR 2x", Some(2.0)));
        let mut b = boost(&[]);
        play(&mut b, 3, |_| vec![What::Made(1), What::Made(50), What::Made(50)]);
        assert_eq!(b.found(), found("", "XeSS 3x", Some(3.0)));
        // AMD's driver adds its frames later and under another program's number.
        let mut b = boost(&[]);
        for _ in 0..8 {
            b.count(7, 15, &[Mark { pid: 4, what: What::Made(100) }; 15]);
        }
        assert_eq!(b.found(), found("", "AFMF 2x", Some(2.0)));
    }

    #[test]
    fn nothing_is_claimed_without_a_sign() {
        assert_eq!(boost(&[]).found(), Found::default());
        assert_eq!(boost(&[("nvngx_dlss.dll", false), ("libxess.dll", false)]).found(), Found::default());
        // A game that announces nothing, and another program that does.
        let mut b = boost(&[("libxess.dll", true), ("nvngx_dlssg.dll", true)]);
        for _ in 0..8 {
            b.count(7, 30, &[Mark { pid: 9, what: What::Show(1) }]);
        }
        assert_eq!(b.found(), found("XeSS", "DLSS", None));
        // An uneven moment is not a multiple.
        let mut b = boost(&[]);
        for look in 0..8 {
            let marks: Vec<Mark> = (0..10).map(|i| Mark { pid: 7, what: What::Show(look * 10 + i) }).collect();
            b.count(7, 26, &marks);
        }
        assert_eq!(b.found(), Found::default());
        play(&mut b, 2, |id| vec![What::Show(id)]);
        b.pause();
        assert_eq!(b.found(), Found::default());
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
