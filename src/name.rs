// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Works out what the running game is called. The launcher that installed it knows best, so its
//! files are read first. After that come the exe's own details, its window title and its folder.
//! The game itself is never opened: Windows says where its file is, and only files are read.
use crate::capture::stem;
use crate::font;
use std::{fs, mem, path::Path, ptr};
use windows_sys::{
    Wdk::System::SystemInformation::NtQuerySystemInformation,
    Win32::{Foundation::UNICODE_STRING, Storage::FileSystem::*, System::Registry::*, UI::Shell::SHLoadIndirectString},
    core::w,
};

/// Where a name came from. The ones down to `Ea` are launchers, which are believed outright.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub enum Source {
    Steam,
    Epic,
    Gog,
    /// Also other packages from the Microsoft Store.
    Xbox,
    Ea,
    /// The list of installed apps, which Ubisoft, Battle.net, Riot and most installers write to.
    Apps,
    Details,
    Title,
    Folder,
    File,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Name {
    pub name: String,
    pub source: Source,
    /// Where the exe is. Empty when Windows did not say.
    pub path: String,
}

impl Name {
    /// Whether a new window title cannot change the name.
    pub fn sure(&self) -> bool {
        self.source <= Source::Ea
    }

    /// The file and where the name came from, such as "cs2.exe, from Steam".
    pub fn origin(&self, exe: &str) -> String {
        let from = match self.source {
            Source::Steam => "Steam",
            Source::Epic => "Epic Games",
            Source::Gog => "GOG",
            Source::Xbox => "Microsoft Store",
            Source::Ea => "EA",
            Source::Apps => "installed apps",
            Source::Details => "its file details",
            Source::Title => "its window title",
            Source::Folder => "its folder",
            Source::File => return exe.into(),
        };
        format!("{exe}, from {from}")
    }
}

/// The name of the game that runs as `pid`. Reads files, so ask once per game.
pub fn resolve(pid: u32, title: &str, exe: &str) -> Name {
    by_path(&image(pid).unwrap_or_default(), title, exe)
}

fn by_path(path: &str, title: &str, exe: &str) -> Name {
    let known = if in_windows(path) || is_host(exe) { None } else { library(path, title, &epic_folder()) };
    decide(path, title, exe, known, installed)
}

/// Whether the file is part of Windows, so it is not a game.
pub fn in_windows(path: &str) -> bool {
    std::env::var("SystemRoot").is_ok_and(|w| inside(&w, path).is_some())
}

/// The same for a running program.
pub fn runs_from_windows(pid: u32) -> bool {
    image(pid).is_some_and(|path| in_windows(&path))
}

// ---- Where the exe is ----

/// The path of a running program, asked for by its number so that the program is not opened.
fn image(pid: u32) -> Option<String> {
    #[repr(C)]
    struct Question {
        pid: usize,
        name: UNICODE_STRING,
    }
    let mut raw = vec![0u16; 0x7fff];
    let name = UNICODE_STRING { Length: 0, MaximumLength: raw.len() as u16 * 2, Buffer: raw.as_mut_ptr() };
    let mut ask = Question { pid: pid as usize, name };
    // SAFETY: class 88 takes this structure, and Windows writes no more than `MaximumLength`.
    let status = unsafe {
        NtQuerySystemInformation(88, (&raw mut ask).cast(), mem::size_of::<Question>() as u32, ptr::null_mut())
    };
    let length = ask.name.Length as usize / 2;
    if status < 0 || length == 0 {
        return None;
    }
    Some(on_drive(&String::from_utf16_lossy(raw.get(..length)?), &drives()))
}

/// Every drive letter with the device behind it.
fn drives() -> Vec<(String, String)> {
    let mut raw = [0u16; 512];
    let mut out = vec![];
    for letter in 'A'..='Z' {
        let drive = format!("{letter}:");
        if unsafe { QueryDosDeviceW(wide(&drive).as_ptr(), raw.as_mut_ptr(), raw.len() as u32) } > 0 {
            out.push((drive, until_zero(&raw)));
        }
    }
    out
}

/// Turns `\Device\HarddiskVolume3\Games\a.exe` into `C:\Games\a.exe`. Xbox games can live on a
/// volume without a letter, which still opens by its full name.
fn on_drive(path: &str, drives: &[(String, String)]) -> String {
    let found = drives.iter().find_map(|(drive, device)| {
        let length = inside(device, path)?;
        Some(format!("{drive}{}", path.chars().skip(length).collect::<String>()))
    });
    found.unwrap_or_else(|| match path.strip_prefix(r"\Device\Mup\") {
        Some(share) => format!(r"\\{share}"),
        None => format!(r"\\?\GLOBALROOT{path}"),
    })
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn until_zero(raw: &[u16]) -> String {
    String::from_utf16_lossy(raw.split(|&c| c == 0).next().unwrap_or_default())
}

// ---- Paths ----

/// How many characters the folder has, if the file is somewhere inside it. The longest fits best.
fn inside(folder: &str, file: &str) -> Option<usize> {
    let slash = |c: char| if c == '/' { '\\' } else { c };
    let same = |a: char, b: char| slash(a) == slash(b) || a.to_lowercase().eq(b.to_lowercase());
    let folder = plain_path(folder);
    let mut rest = file.chars();
    let mut count = 0;
    for a in folder.chars() {
        rest.next().filter(|&b| same(a, b))?;
        count += 1;
    }
    (count > 0 && rest.next().map(slash) == Some('\\')).then_some(count)
}

/// A folder as the registry has it, without quotes and the last slash.
fn plain_path(s: &str) -> &str {
    s.trim().trim_matches('"').trim_end_matches(['\\', '/'])
}

fn last_part(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or_default()
}

/// Folders that hold many games, so what they say is not about one of them.
fn is_shelf(folder: &str) -> bool {
    const SHELVES: [&str; 17] = [
        "common", "steamapps", "program files", "program files (x86)", "programs", "windowsapps", "modifiablewindowsapps",
        "steamlibrary", "library", "apps", "desktop", "downloads", "documents", "local", "locallow", "roaming", "users",
    ];
    let name = last_part(folder).to_lowercase();
    let above = folder.strip_suffix(last_part(folder)).map(|p| last_part(plain_path(p)).to_lowercase());
    name.is_empty()
        || name.ends_with(':')
        || name.ends_with("games")
        || SHELVES.contains(&name.as_str())
        || above.is_some_and(|a| a == "users")
        || in_windows(&format!("{folder}\\x"))
}

/// The folders around the exe, nearest first, up to the one that holds many games.
fn around(path: &str) -> Vec<&str> {
    fn up<'a>(p: &&'a str) -> Option<&'a str> {
        p.rsplit_once('\\').map(|p| p.0)
    }
    // A volume without a letter has nothing above it.
    let good = |p: &&str| !is_shelf(p) && !p.ends_with(r"GLOBALROOT\Device");
    std::iter::successors(up(&path), up).take_while(good).take(9).collect()
}

/// The name of the folder the game was installed to.
fn folder_name(path: &str) -> Option<&str> {
    const INNER: [&str; 25] = [
        "binaries", "bin", "bin32", "bin64", "binary", "win32", "win64", "wingdk", "windows", "x64", "x86", "win_x64", "win-x64",
        "win", "game", "client", "live", "retail", "_retail_", "release", "build", "content", "system", "app", "engine",
    ];
    let folders = around(path);
    let good = |p: &&&str| {
        let name = last_part(p).to_lowercase();
        name.chars().any(char::is_alphabetic) && !INNER.contains(&name.as_str()) && !name.starts_with("harddiskvolume")
    };
    // Below a drive or "Program Files" the outer folder is often a company or a collection.
    let above = folders.last()?.rsplit_once('\\').map_or("", |p| last_part(p.0)).to_lowercase();
    let loose = above.ends_with(':') || above.starts_with("program files");
    let best = if loose { folders.iter().find(good) } else { folders.iter().rfind(good) };
    best.map(|p| last_part(p))
}

// ---- Files ----

/// A text file, whatever its encoding. Anything far too big to be one of ours is left alone.
fn read(file: impl AsRef<Path>) -> Option<String> {
    let file = file.as_ref();
    if fs::metadata(file).ok().filter(|m| m.is_file())?.len() > 4 << 20 {
        return None;
    }
    let raw = fs::read(file).ok()?;
    let units = |f: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = raw[2..].chunks_exact(2).map(|b| f([b[0], b[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    Some(match raw.as_slice() {
        [0xff, 0xfe, ..] => units(u16::from_le_bytes),
        [0xfe, 0xff, ..] => units(u16::from_be_bytes),
        _ => String::from_utf8_lossy(&raw).trim_start_matches('\u{feff}').into(),
    })
}

/// The files in a folder whose names start and end like this.
fn files(folder: &str, start: &str, end: &str) -> Vec<String> {
    let Ok(list) = fs::read_dir(folder) else { return vec![] };
    let names = list.flatten().filter_map(|f| f.file_name().into_string().ok());
    let fits = |n: &String| {
        let n = n.to_lowercase();
        n.starts_with(start) && n.ends_with(end)
    };
    names.filter(fits).map(|n| format!("{folder}\\{n}")).collect()
}

/// The outermost names and text values of a Steam file or a JSON file. Both are written with
/// quotes and brackets, so one reader does for both. A damaged file gives what could be read.
fn pairs(text: &str) -> Vec<(String, String)> {
    let (mut out, mut key, mut depth) = (vec![], None, 0i64);
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '{' | '[' => (depth, key) = (depth + 1, None),
            '}' | ']' => (depth, key) = (depth - 1, None),
            ',' => key = None,
            '"' => {
                let value = quoted(&mut chars);
                if depth == 1 {
                    match key.take() {
                        Some(k) => out.push((k, value)),
                        None => key = Some(value),
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// The rest of a quoted text, after its first quote.
fn quoted(chars: &mut std::str::Chars) -> String {
    let mut out: Vec<u16> = vec![];
    while let Some(c) = chars.next() {
        let c = match c {
            '"' => break,
            '\\' => match chars.next() {
                Some('n' | 'r' | 't') => ' ',
                Some('u') => {
                    let hex: String = chars.by_ref().take(4).collect();
                    out.push(u16::from_str_radix(&hex, 16).unwrap_or(0xfffd));
                    continue;
                }
                Some(c) => c,
                None => break,
            },
            c => c,
        };
        out.extend_from_slice(c.encode_utf16(&mut [0; 2]));
    }
    String::from_utf16_lossy(&out)
}

fn value<'a>(pairs: &'a [(String, String)], key: &str) -> &'a str {
    pairs.iter().find(|p| p.0.eq_ignore_ascii_case(key)).map_or("", |p| &p.1)
}

/// The text inside `<name ...>text<`, from the English one if the file has several languages.
fn tag(xml: &str, name: &str) -> Option<String> {
    let one = |part: &str| {
        let (head, rest) = part.split_once('>')?;
        let whole = head.is_empty() || head.starts_with(char::is_whitespace);
        whole.then(|| (head.contains("en_US"), plain_xml(rest.split('<').next().unwrap_or_default())))
    };
    let all: Vec<_> = xml.split(&format!("<{name}")).skip(1).filter_map(one).filter(|t| !t.1.is_empty()).collect();
    all.iter().find(|t| t.0).or(all.first()).map(|t| t.1.clone())
}

fn attribute(xml: &str, name: &str) -> Option<String> {
    let (_, rest) = xml.split_once(&format!("{name}=\""))?;
    Some(plain_xml(rest.split('"').next()?))
}

fn plain_xml(s: &str) -> String {
    let marks = [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'"), ("&#39;", "'"), ("&#174;", "®"), ("&#8482;", "™"), ("&amp;", "&")];
    marks.iter().fold(s.trim().to_string(), |s, (from, to)| s.replace(from, to))
}

// ---- Launchers ----

/// The name a launcher gives the game, if one installed it.
fn library(path: &str, title: &str, epic_folder: &str) -> Option<(String, Source)> {
    let near = || {
        // The nearest folder with something to say belongs to this game.
        around(path).into_iter().find_map(|f| {
            let gog = gog(f).map(|n| (n, Source::Gog));
            gog.or_else(|| xbox(f).map(|n| (n, Source::Xbox))).or_else(|| ea(f).map(|n| (n, Source::Ea)))
        })
    };
    let gog_list = || {
        let values = [w!("gameName"), w!("path"), w!("exe")];
        let games = entries(HKEY_LOCAL_MACHINE, w!("SOFTWARE\\WOW6432Node\\GOG.com\\Games"), values);
        listed(path, &games).map(|n| (n, Source::Gog))
    };
    let found = steam(path, title).map(|n| (n, Source::Steam));
    let found = found.or_else(|| epic(path, epic_folder).map(|n| (n, Source::Epic))).or_else(near).or_else(gog_list);
    let (name, source) = found?;
    // Fan-made games run on this, and it says nothing about them.
    Some((clean(&name).filter(|n| !n.starts_with("Source SDK Base"))?, source))
}

/// Steam keeps a note about each game beside the folder that holds them all.
fn steam(path: &str, title: &str) -> Option<String> {
    let parts: Vec<&str> = path.split('\\').collect();
    let at = parts.windows(2).rposition(|w| w[0].eq_ignore_ascii_case("steamapps") && w[1].eq_ignore_ascii_case("common"))?;
    let folder = parts.get(at + 2).filter(|_| parts.len() > at + 3)?.to_lowercase();
    let mut names: Vec<String> = vec![];
    for file in files(&parts[..=at].join("\\"), "appmanifest_", ".acf") {
        let all = pairs(&read(file).unwrap_or_default());
        if value(&all, "installdir").to_lowercase() == folder && !value(&all, "name").is_empty() {
            names.push(value(&all, "name").into());
        }
    }
    // A demo or a test version can share the folder of the full game, which has the shorter name.
    names.into_iter().min_by_key(|n| (key(n) != key(title), n.len()))
}

fn epic_folder() -> String {
    std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into()) + r"\Epic\EpicGamesLauncher\Data\Manifests"
}

fn epic(path: &str, folder: &str) -> Option<String> {
    let one = |file: String| {
        let all = pairs(&read(file)?);
        let length = inside(value(&all, "InstallLocation"), path).filter(|_| !value(&all, "DisplayName").is_empty())?;
        // Add-ons share the folder, but cannot be started.
        Some((length, !value(&all, "LaunchExecutable").is_empty(), value(&all, "DisplayName").to_string()))
    };
    files(folder, "", ".item").into_iter().filter_map(one).max_by_key(|f| (f.0, f.1)).map(|f| f.2)
}

fn gog(folder: &str) -> Option<String> {
    let mut all: Vec<_> = files(folder, "goggame-", ".info").into_iter().filter_map(read).map(|t| pairs(&t)).collect();
    all.retain(|p| !value(p, "name").is_empty());
    // Add-ons name the game they belong to.
    let game = all.iter().find(|p| value(p, "gameId") == value(p, "rootGameId")).or(all.first())?;
    Some(value(game, "name").into())
}

fn xbox(folder: &str) -> Option<String> {
    let config = read(format!("{folder}\\MicrosoftGame.config")).and_then(|t| Some((attribute(&t, "DefaultDisplayName")?, t)));
    let manifest = || read(format!("{folder}\\AppxManifest.xml")).and_then(|t| Some((tag(&t, "DisplayName")?, t)));
    let named = |(name, text): (String, String)| match name.strip_prefix("ms-resource:") {
        Some(link) => resource(folder, &text, link),
        None => Some(name).filter(|n| !n.is_empty()),
    };
    config.and_then(named).or_else(|| manifest().and_then(named))
}

/// Looks up a name that a Store package keeps in its file of translations.
fn resource(folder: &str, manifest: &str, link: &str) -> Option<String> {
    let package = attribute(manifest.split_once("<Identity")?.1, "Name")?;
    let link = link.trim_start_matches('/');
    let ask = |link: String| {
        let ask = wide(&format!("@{{{folder}\\resources.pri?ms-resource://{link}}}"));
        let mut raw = [0u16; 256];
        let done = unsafe { SHLoadIndirectString(ask.as_ptr(), raw.as_mut_ptr(), raw.len() as u32, ptr::null()) } >= 0;
        Some(until_zero(&raw)).filter(|n| done && !n.is_empty() && !n.starts_with('@') && !n.starts_with("ms-resource"))
    };
    ask(format!("{package}/Resources/{link}")).or_else(|| ask(format!("{package}/{link}"))).or_else(|| ask(link.into()))
}

fn ea(folder: &str) -> Option<String> {
    let text = read(format!("{folder}\\__Installer\\installerdata.xml"))?;
    // Older games have a block for each language instead.
    let english = text.split_once("<localeInfo locale=\"en_US\"").map_or(text.as_str(), |t| t.1);
    tag(&text, "gameTitle").or_else(|| tag(english, "title"))
}

// ---- Installed apps ----

/// An entry in the registry that says where something was installed.
struct Entry {
    name: String,
    folder: String,
    /// Often the exe itself.
    icon: String,
}

fn installed() -> Vec<Entry> {
    let values = [w!("DisplayName"), w!("InstallLocation"), w!("DisplayIcon")];
    let normal = w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall");
    let old = w!("SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall");
    let places = [(HKEY_LOCAL_MACHINE, normal), (HKEY_LOCAL_MACHINE, old), (HKEY_CURRENT_USER, normal)];
    places.into_iter().flat_map(|(root, key)| entries(root, key, values)).collect()
}

fn entries(root: HKEY, path: *const u16, values: [*const u16; 3]) -> Vec<Entry> {
    let mut out = vec![];
    unsafe {
        let mut parent = ptr::null_mut();
        if RegOpenKeyExW(root, path, 0, KEY_READ, &mut parent) != 0 {
            return out;
        }
        let mut sub = [0u16; 256];
        for i in 0.. {
            let mut size = sub.len() as u32;
            let none = ptr::null_mut();
            if RegEnumKeyExW(parent, i, sub.as_mut_ptr(), &mut size, ptr::null(), none, ptr::null_mut(), ptr::null_mut()) != 0 {
                break;
            }
            let text = |name| {
                let mut raw = [0u16; 512];
                let mut bytes = mem::size_of_val(&raw) as u32;
                let kinds = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ;
                let done = RegGetValueW(parent, sub.as_ptr(), name, kinds, ptr::null_mut(), raw.as_mut_ptr().cast(), &mut bytes);
                if done == 0 { until_zero(&raw) } else { String::new() }
            };
            let [name, folder, icon] = values.map(text);
            if !name.is_empty() {
                out.push(Entry { name, folder, icon });
            }
        }
        RegCloseKey(parent);
    }
    out
}

/// The entry that fits the exe best, and of equal ones the first.
fn listed(path: &str, all: &[Entry]) -> Option<String> {
    let (own, _) = path.rsplit_once('\\')?;
    let fit = |e: &Entry| {
        // An icon can have its place in the file behind it: "game.exe,0".
        let icon = e.icon.rsplit_once(',').filter(|i| i.1.trim().parse::<i32>().is_ok()).map_or(e.icon.as_str(), |i| i.0);
        if plain_path(icon).to_lowercase() == path.to_lowercase() {
            return Some(own.chars().count());
        }
        inside(&e.folder, path).filter(|_| !is_shelf(plain_path(&e.folder)))
    };
    let mut best: Option<(usize, &Entry)> = None;
    for e in all {
        if let Some(n) = fit(e).filter(|&n| best.is_none_or(|b| n > b.0)) {
            best = Some((n, e));
        }
    }
    best.map(|b| b.1.name.clone())
}

/// What the exe says about itself: the product's name and its own description.
fn details(path: &str) -> [String; 2] {
    let file = wide(path);
    unsafe {
        let mut skip = 0;
        let size = GetFileVersionInfoSizeExW(FILE_VER_GET_NEUTRAL, file.as_ptr(), &mut skip);
        let mut data = vec![0u16; size as usize / 2 + 1];
        if size == 0 || size > 1 << 20 || GetFileVersionInfoExW(FILE_VER_GET_NEUTRAL, file.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return Default::default();
        }
        // Gives a place in `data` and a length, so that nothing outside it is ever read.
        let ask = |what: &str| {
            let (mut at, mut length) = (ptr::null_mut(), 0);
            let done = VerQueryValueW(data.as_ptr().cast(), wide(what).as_ptr(), &mut at, &mut length) != 0;
            let start = (at as usize).checked_sub(data.as_ptr() as usize).filter(|_| done)? / 2;
            Some((start, length as usize))
        };
        // Pairs of a language and an alphabet, with their length in bytes.
        let raw = ask("\\VarFileInfo\\Translation").and_then(|(at, n)| data.get(at..at + n / 2)).unwrap_or_default();
        let mut languages: Vec<[u16; 2]> = raw.chunks_exact(2).map(|l| [l[0], l[1]]).collect();
        languages.extend([[0x409, 0x4b0], [0x409, 0x4e4], [0, 0x4b0]]);
        let english = |l: &&[u16; 2]| l[0] & 0x3ff == 9;
        ["ProductName", "FileDescription"].map(|what| {
            let one = |[language, page]: &[u16; 2]| {
                let (at, n) = ask(&format!("\\StringFileInfo\\{language:04x}{page:04x}\\{what}"))?;
                Some(until_zero(data.get(at..(at + n).min(data.len()))?)).filter(|s| !s.trim().is_empty())
            };
            languages.iter().filter(english).chain(&languages).find_map(one).unwrap_or_default()
        })
    }
}

// ---- Choosing ----

/// Programs that run games made for something else, so only the window says which one.
fn is_host(exe: &str) -> bool {
    const HOSTS: &str = " java javaw love python pythonw scummvm dosbox dosbox-x dolphin pcsx2 pcsx2-qt pcsx2-qtx64 rpcs3 retroarch \
        yuzu suyu eden ryujinx cemu ppssppwindows ppssppwindows64 duckstation-qt-x64-releaseltcg xemu xenia xenia_canary citra citra-qt \
        azahar mgba snes9x snes9x-x64 project64 shadps4 vita3k mame ares bsnes mesen melonds desmume flycast redream epsxe \
        hd-player flashplayer ruffle ";
    HOSTS.contains(&format!(" {} ", stem(exe).to_lowercase()))
}

struct Candidate {
    text: String,
    source: Source,
    score: i32,
}

fn decide(path: &str, title: &str, exe: &str, known: Option<(String, Source)>, installed: impl FnOnce() -> Vec<Entry>) -> Name {
    let done = |name: &str, source| Name { name: name.into(), source, path: path.into() };
    if let Some((name, source)) = known.as_ref().filter(|k| !is_terse(&k.0)) {
        return done(name, *source);
    }
    let mut all: Vec<Candidate> = vec![];
    let mut add = |text: Option<String>, source, score| {
        if let Some(text) = text.filter(|t| !is_boilerplate(t)) {
            all.push(Candidate { text, source, score });
        }
    };
    let host = is_host(exe);
    add(from_title(title, exe, host), Source::Title, if host { 200 } else { 48 });
    if !path.is_empty() && !host && !in_windows(path) {
        add(listed(path, &installed()).and_then(|n| tidy(&n)), Source::Apps, 70);
        let [product, description] = details(path);
        add(tidy(&product), Source::Details, 50);
        // Most have the same text twice, which is not a second opinion.
        if key(&product) != key(&description) {
            add(tidy(&description), Source::Details, 44);
        }
        add(folder_name(path).and_then(|f| tidy(&spaced(f))), Source::Folder, 36);
    }
    add(tidy(&spaced(stem(exe))), Source::File, 10);
    // A launcher can shorten a name too. Only a longer version of the same name may replace it.
    if let Some((name, source)) = known {
        all.retain(|c| short_for(&name, &c.text));
        all.push(Candidate { text: name, source, score: 100 });
    }
    match choose(&all) {
        Some(c) => done(&c.text, c.source),
        // Nothing says anything, so the plain file name has to do.
        None => done(&clean(stem(exe)).unwrap_or_else(|| "Game".into()), Source::File),
    }
}

/// Weighs the names against each other. Names that agree help each other, and a name loses to
/// one that it is short for.
fn choose(all: &[Candidate]) -> Option<&Candidate> {
    let worth = |i: usize| {
        let c = &all[i];
        let said = |o: &Candidate| {
            if key(&o.text) == key(&c.text) {
                if o.source == Source::File { 8 } else { 20 }
            } else if short_for(&o.text, &c.text) {
                40
            } else if short_for(&c.text, &o.text) {
                -60
            } else {
                0
            }
        };
        let others: i32 = all.iter().enumerate().filter(|o| o.0 != i).map(|o| said(o.1)).sum();
        c.score + others - if is_crude(&c.text) { 25 } else { 0 }
    };
    // Of equal ones the first wins.
    (0..all.len()).rev().max_by_key(|&i| worth(i)).map(|i| &all[i])
}

/// Short enough to be an abbreviation.
fn is_terse(s: &str) -> bool {
    s.chars().count() <= 6 && !s.contains(' ')
}

/// Looks like something for the computer and not for people.
fn is_crude(s: &str) -> bool {
    !s.contains(' ') && (s.contains('_') || s.chars().count() <= 4 || !s.chars().any(char::is_uppercase))
}

/// Names of engines and tools, and words that say nothing.
fn is_boilerplate(s: &str) -> bool {
    const WHOLE: &str = " ue4game ue5game ue4 ue5 unity unityplayer godotengine godot gamemaker gamemakerstudio electron nw nwjs chromium \
        shipping win64 win32 client gameclient launcher gamelauncher setup installer uninstall game games gameexe thegame application app \
        main program executable default loading pleasewait splash splashscreen untitled window mainwindow renderer engine bin binaries \
        start startgame play player directx opengl vulkan sdlapp sdlwindow glfwwindow rgssplayer rpgmaker rpgmakermv rpgmakermz \
        adobeair adobeflashplayer renpy love löve monogame xna python java javaw openjdk graphicswindow project myproject \
        newunityproject productname demo console debug release ";
    const START: [&str; 9] = [
        "bootstrappackagedgame", "unrealengine", "microsoftwindows", "windowsoperatingsystem", "javatm", "javaplatform", "openjdkplatform",
        "sourcesdkbase", "todofiledescription",
    ];
    let bare = s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    bare.is_empty() || WHOLE.contains(&format!(" {bare} ")) || START.iter().any(|t| bare.starts_with(t)) || s.starts_with("TODO:")
}

/// More letters than this do not fit anywhere in the app.
const LONGEST: usize = 60;

/// Takes trademark signs out and swaps characters the font lacks. `None` if it cannot be drawn.
fn clean(s: &str) -> Option<String> {
    let mut whole = s.to_string();
    for mark in ["(TM)", "(tm)", "(R)", "(r)", "™", "®", "©", "℠"] {
        whole = whole.replace(mark, "");
    }
    let plain = |c: char| match c {
        _ if c.is_whitespace() || c.is_control() => ' ',
        _ if font::has(c) => c,
        '\u{2018}' | '\u{2019}' | '\u{02bc}' => '\'',
        '\u{201c}' | '\u{201d}' => '"',
        '\u{2010}'..='\u{2015}' => '-',
        '：' => ':',
        '！' => '!',
        c => c,
    };
    let all: String = whole.chars().map(plain).collect();
    let drawn: String = all.chars().filter(|&c| font::has(c)).collect();
    let letters = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).count();
    let (total, kept) = (letters(&all), letters(&drawn));
    // Some stores write the name twice, in two alphabets. The part that can be drawn is then enough.
    if kept == 0 || (kept < total && (kept < 4 || kept * 2 < total)) {
        return None;
    }
    let mut out = drawn.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some((end, _)) = out.char_indices().nth(LONGEST) {
        out.truncate(end);
        out.truncate(out.rfind(' ').unwrap_or(end));
    }
    let out = trim(&out);
    (!out.is_empty()).then(|| out.into())
}

/// Takes separators off both ends.
fn trim(s: &str) -> &str {
    s.trim_matches([' ', '-', '|', ':', ',', '~', '*', '_'])
}

/// Whether a piece of text is about graphics or the build, and not a name.
fn is_technical(s: &str) -> bool {
    const WORDS: &str = " fps vps bit 64bit 32bit x64 x86 win64 win32 dx9 dx10 dx11 dx12 directx direct3d d3d9 d3d11 d3d12 vulkan opengl \
        hle lle jit64 jit pcd3d sm5 sm6 development debug shipping nvidia amd radeon geforce intel build version speed ";
    let lower = s.trim().to_lowercase();
    is_version(&lower) || lower.split(|c: char| !c.is_alphanumeric()).any(|w| !w.is_empty() && WORDS.contains(&format!(" {w} ")))
}

/// A version number, such as "1.2.3" or "v2". A plain number is part of many names.
fn is_version(word: &str) -> bool {
    let bare = word.strip_prefix(['v', 'V']).unwrap_or(word);
    let digits = bare.chars().filter(char::is_ascii_digit).count();
    let shape = |c: char| c.is_ascii_digit() || c == '.' || c.is_ascii_lowercase();
    bare.starts_with(|c: char| c.is_ascii_digit())
        && (bare.len() < word.len() || bare.contains('.'))
        && bare.chars().all(shape)
        && bare.len() <= digits * 2
}

/// Takes off the end if it is this, in capitals or not.
fn cut<'a>(s: &'a str, end: &str) -> Option<&'a str> {
    let at = s.len().checked_sub(end.len()).filter(|&at| at > 1 && at < s.len() && s.is_char_boundary(at))?;
    s[at..].eq_ignore_ascii_case(end).then(|| &s[..at])
}

/// Takes builds, versions and other trailing junk off a name.
fn tidy(s: &str) -> Option<String> {
    const ENDS: [&str; 23] = [
        "-shipping", "x64vk", "x86_64", "win64", "win32", "wingdk", "x64", "x86", "64-bit", "32-bit", "64bit", "32bit", "dx9", "dx10",
        "dx11", "dx12", "d3d11", "d3d12", "vulkan", "opengl", " version", " ver.", ".exe",
    ];
    let whole = clean(s)?;
    // Roblox is listed as "Roblox Player for" and the user's name.
    let user = std::env::var("USERNAME").map(|u| format!(" for {u}")).unwrap_or_default();
    let shorter = |s: &str| -> Option<usize> {
        if let Some(short) = ENDS.iter().copied().chain([user.as_str()]).find_map(|e| cut(s, e)) {
            return Some(short.len());
        }
        let open = if s.ends_with(')') { s.rfind('(') } else if s.ends_with(']') { s.rfind('[') } else { None };
        if let Some(at) = open.filter(|&at| at > 0 && is_technical(&s[at + 1..s.len() - 1])) {
            return Some(at);
        }
        if let Some(at) = s.rfind([' ', '-', '_']).filter(|&at| at > 0 && is_version(&s[at + 1..])) {
            return Some(at);
        }
        s.rsplit_once(" - ").filter(|p| is_boilerplate(p.1) || is_technical(p.1)).map(|p| p.0.len())
    };
    let mut left = trim(&whole);
    while let Some(at) = shorter(left) {
        left = trim(&left[..at]);
    }
    (left.chars().count() > 1).then(|| left.into())
}

/// The game in a window title, without frame rates, versions and what the player is doing.
fn from_title(title: &str, exe: &str, host: bool) -> Option<String> {
    let steady = without_rate(title);
    let own = key(stem(exe));
    // An emulator puts its own name and settings beside the game.
    let is_own = |s: &str| {
        let key = key(s);
        host && !key.is_empty() && (key.starts_with(&own) || own.starts_with(&key))
    };
    let head = steady.split_once(" - ").filter(|p| is_own(p.0));
    let parts = head.map_or(steady.as_str(), |p| p.1).split('|').map(str::trim);
    let names = parts.filter_map(|p| Some((p, tidy(p)?))).filter(|(p, t)| {
        !is_boilerplate(t) && !(host && (is_own(p) || (is_technical(p) && t == p)))
    });
    let (part, _) = if host { names.max_by_key(|n| n.1.len()) } else { names.into_iter().next() }?;
    // "Minecraft 1.21.4 - Singleplayer": after a version comes only what is going on.
    let part = part.split_once(" - ").filter(|p| p.0.rsplit(' ').next().is_some_and(is_version)).map_or(part, |p| p.0);
    let name = tidy(part)?;
    // Emulators end with the number of the disc: "[BLUS30443]".
    match name.rfind(['(', '[']).filter(|&at| host && at > 1 && name.ends_with([')', ']'])) {
        Some(at) => tidy(&name[..at]),
        None => Some(name),
    }
}

/// Takes "144 FPS" or "FPS: 144" out of a title.
fn without_rate(title: &str) -> String {
    let words: Vec<&str> = title.split_whitespace().collect();
    let bare = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    let is_number = |w: &str| {
        let w = bare(w);
        w.contains(|c: char| c.is_ascii_digit()) && w.chars().all(|c| c.is_ascii_digit() || ".,".contains(c))
    };
    let mut gone = vec![false; words.len()];
    for (i, word) in words.iter().enumerate() {
        let word = bare(word);
        if word == "fps" {
            let before = i.checked_sub(1).filter(|&b| is_number(words[b]));
            // "FPS Chess" is a game, so there has to be a number.
            if let Some(n) = before.or(Some(i + 1).filter(|&a| words.get(a).is_some_and(|w| is_number(w)))) {
                (gone[i], gone[n]) = (true, true);
            }
        } else if word.strip_prefix("fps").or(word.strip_suffix("fps")).is_some_and(is_number) {
            gone[i] = true;
        }
    }
    let left: Vec<&str> = words.iter().zip(&gone).filter(|w| !w.1).map(|w| *w.0).collect();
    left.join(" ").trim_end_matches([' ', '(', '[', '-', '|']).into()
}

// ---- Abbreviations ----

/// Cuts a name where a new word starts: "AWayOut" has three words, and "RDR2" has two.
fn split(s: &str) -> Vec<&str> {
    let mut out = vec![];
    for part in s.split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '\u{2019}') {
        let chars: Vec<(usize, char)> = part.char_indices().collect();
        let mut start = 0;
        for i in 1..chars.len() {
            let (a, b) = (chars[i - 1].1, chars[i].1);
            let word = b.is_uppercase() && chars.get(i + 1).is_some_and(|c| c.1.is_lowercase());
            // "A" and "I" are words, but the first letter of "XDefiant" is not.
            let ended = "AI".contains(a) || (i > 1 && chars[i - 2].1.is_uppercase());
            let new = match (a.is_numeric(), b.is_numeric()) {
                (false, true) => true,
                (true, true) => false,
                (true, false) => word,
                (false, false) => b.is_uppercase() && (a.is_lowercase() || (word && ended)),
            };
            if new {
                out.push(&part[start..chars[i].0]);
                start = chars[i].0;
            }
        }
        out.push(&part[start..]);
    }
    out.retain(|w| !w.is_empty());
    out
}

/// Puts spaces into a file or folder name that has none.
fn spaced(s: &str) -> String {
    let s = tidy(s).unwrap_or_else(|| s.into());
    if s.contains(' ') {
        return s.replace('_', " ");
    }
    let (mut out, mut end, mut before) = (String::new(), 0, "");
    let words = split(&s);
    for &word in &words {
        let at = word.as_ptr() as usize - s.as_ptr() as usize;
        let gap = &s[end..at];
        // "cs2" and "F1" are written like that, and "iRacing" is one word as well.
        let number = word.starts_with(char::is_numeric) && words.len() == 2 && before.chars().count() < 4;
        let joined = before.is_empty() || number || (before.chars().count() == 1 && before.chars().all(char::is_lowercase));
        out += match gap {
            "" if joined => "",
            "" | "_" | "." => " ",
            other => other,
        };
        out += word;
        (end, before) = (at + word.len(), word);
    }
    out + &s[end..]
}

/// The words of a name in small letters.
fn words(s: &str) -> Vec<String> {
    let bare = |w: &str| w.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    split(s).into_iter().map(bare).filter(|w| !w.is_empty()).collect()
}

/// The same for every way to write one name, such as "DiabloIV" and "Diablo 4".
fn key(s: &str) -> String {
    words(&clean(s).unwrap_or_default()).into_iter().map(|w| number(&w).map_or(w, |n| n.to_string())).collect()
}

/// The value of a number in digits, or in roman numerals up to 39.
fn number(word: &str) -> Option<u32> {
    word.parse().ok().or_else(|| (1..40).find(|&n| roman(n) == word))
}

fn roman(n: u32) -> String {
    const ONES: [&str; 10] = ["", "i", "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix"];
    "x".repeat(n as usize / 10) + ONES[n as usize % 10]
}

/// Whether the first is an abbreviation of the second, as RDR2 is of "Red Dead Redemption 2".
fn short_for(short: &str, long: &str) -> bool {
    let small = short.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let mut words = words(long);
    words.truncate(16);
    let length: usize = words.iter().map(String::len).sum();
    (2..=12).contains(&small.len()) && !short.contains(' ') && small.len() < length && fits(&small, &words, 0)
}

/// Whether the letters can be used up by the first letters, whole words and numbers of a name.
fn fits(short: &str, words: &[String], used: usize) -> bool {
    const QUIET: [&str; 12] = ["the", "of", "and", "a", "an", "in", "to", "for", "part", "episode", "chapter", "edition"];
    if short.is_empty() {
        return used > 1; // A subtitle may be left out.
    }
    let Some((word, rest)) = words.split_first() else { return false };
    if QUIET.contains(&word.as_str()) && fits(short, rest, used) {
        return true;
    }
    let next = |part: &str| short.strip_prefix(part).is_some_and(|s| fits(s, rest, used + 1));
    if let Some(n) = number(word)
        && (next(&n.to_string()) || next(&roman(n)))
    {
        return true;
    }
    let first = word.chars().next().map_or(0, char::len_utf8);
    // One long word before a number is often cut to two letters, like bf4.
    let two: String = short.chars().take(2).collect();
    let pair = rest.first().is_some_and(|w| number(w).is_some())
        && two.starts_with(&word[..first])
        && two.chars().nth(1).is_some_and(|c| word[first..].contains(c));
    next(&word[..first]) || next(word) || (pair && next(&two))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder in temp that is removed again.
    struct Temp(String);

    impl Temp {
        fn new(name: &str) -> Self {
            let f = std::env::temp_dir().join(format!("cal-perfdiag-test-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&f);
            fs::create_dir_all(&f).unwrap();
            Self(f.to_str().unwrap().into())
        }

        /// Writes a file and gives its path.
        fn put(&self, file: &str, text: impl AsRef<[u8]>) -> String {
            let path = format!("{}\\{file}", self.0);
            fs::create_dir_all(Path::new(&path).parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            path
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn from_files(path: &str) -> Option<(String, Source)> {
        library(path, "", "")
    }

    fn entry(name: &str, folder: &str, icon: &str) -> Entry {
        Entry { name: name.into(), folder: folder.into(), icon: icon.into() }
    }

    #[test]
    fn the_path_of_a_program_is_found_without_opening_it() {
        let own = std::env::current_exe().unwrap();
        assert_eq!(image(std::process::id()).unwrap().to_lowercase(), own.to_str().unwrap().to_lowercase());
        assert_eq!(image(u32::MAX), None);
        let drives = [("C:".into(), r"\Device\HarddiskVolume3".into()), ("D:".into(), r"\Device\HarddiskVolume33".into())];
        assert_eq!(on_drive(r"\Device\HarddiskVolume33\Games\é.exe", &drives), r"D:\Games\é.exe");
        assert_eq!(on_drive(r"\Device\HarddiskVolume4\a.exe", &drives), r"\\?\GLOBALROOT\Device\HarddiskVolume4\a.exe");
        assert_eq!(on_drive(r"\Device\Mup\server\share\a.exe", &drives), r"\\server\share\a.exe");
    }

    #[test]
    fn a_folder_only_holds_what_is_inside_it() {
        assert_eq!(inside(r"c:/games/É\", r"C:\Games\é\bin\a.exe"), Some(10));
        assert_eq!(inside("\"C:\\Games\\A\"", r"C:\Games\A\a.exe"), Some(10));
        for folder in ["", "\\", r"C:\Games\A", r"C:\Games\AB\a.exe", r"D:\Games\AB"] {
            assert_eq!(inside(folder, r"C:\Games\AB\a.exe"), None, "{folder}");
        }
    }

    #[test]
    fn steam_names_the_game_by_its_folder() {
        let t = Temp::new("steam");
        let acf = |folder: &str, name: &str| {
            format!("\"AppState\"\n{{\n\t\"appid\"\t\t\"1\"\n\t\"UserConfig\"\n\t{{\n\t\t\"name\"\t\t\"no\"\n\t}}\n\t\"name\"\t\t\"{name}\"\n\t\"installdir\"\t\t\"{folder}\"\n}}\n")
        };
        t.put("steamapps\\appmanifest_1.acf", acf("cs2 beta", "Wrong"));
        t.put("steamapps\\appmanifest_2.acf", acf("CS2", "Counter-Strike 2 Demo"));
        t.put("steamapps\\appmanifest_3.acf", acf("CS2", "Counter-Strike\\u2122 2"));
        t.put("steamapps\\appmanifest_4.acf", b"\"AppState\" { \"name\" \"\xff\xfe\\");
        t.put("steamapps\\appmanifest_5.acf", acf("Mod", "Source SDK Base 2013 Multiplayer"));
        fs::create_dir_all(format!("{}\\steamapps\\appmanifest_6.acf", t.0)).unwrap();
        let exe = |f: &str| format!("{}\\SteamApps\\Common\\{f}", t.0);
        assert_eq!(from_files(&exe("cs2\\game\\bin\\win64\\cs2.exe")), Some(("Counter-Strike 2".into(), Source::Steam)));
        assert_eq!(steam(&exe("cs2\\cs2.exe"), "Counter-Strike 2 Demo").unwrap(), "Counter-Strike 2 Demo");
        for other in ["cs3\\a.exe", "cs2", "mod\\hl2.exe"] {
            assert_eq!(from_files(&exe(other)), None, "{other}");
        }
    }

    #[test]
    fn epic_names_the_game_and_not_its_add_ons() {
        let t = Temp::new("epic");
        let item = |name: &str, at: &str, start: &str| {
            format!(r#"{{"FormatVersion": 0, "DisplayName": "{name}", "InstallLocation": "{at}", "LaunchExecutable": "{start}", "Tags": ["a", {{"DisplayName": "no"}}]}}"#)
        };
        t.put("1.item", item("Grand Theft Auto V Bonus", "D:\\\\Epic/GTAV", ""));
        t.put("2.item", item("Grand Theft Auto V", "D:\\\\Epic/GTAV", "PlayGTAV.exe"));
        t.put("3.item", item("Epic", "D:\\\\Epic", "a.exe"));
        t.put("4.item", "{\"DisplayName\": \"cut off");
        t.put("5.item", "");
        assert_eq!(epic(r"d:\epic\gtav\GTA5.exe", &t.0).unwrap(), "Grand Theft Auto V");
        assert_eq!(epic(r"D:\Epic\GTAV2\a.exe", &t.0).unwrap(), "Epic");
        assert_eq!(epic(r"D:\Other\a.exe", &t.0), None);
        assert_eq!(epic(r"D:\Other\a.exe", "no such folder"), None);
    }

    #[test]
    fn gog_files_sit_in_the_game_folder() {
        let t = Temp::new("gog");
        t.put("GOG Games\\W3\\goggame-2.info", r#"{"gameId": "2", "rootGameId": "1", "name": "Blood and Wine"}"#);
        t.put("GOG Games\\W3\\goggame-1.info", r#"{"gameId": "1", "playTasks": [{"name": "no"}], "rootGameId": "1", "name": "The Witcher 3: Wild Hunt"}"#);
        t.put("GOG Games\\goggame-9.info", r#"{"gameId": "9", "rootGameId": "9", "name": "Not this one"}"#);
        assert_eq!(from_files(&format!("{}\\GOG Games\\W3\\bin\\x64\\witcher3.exe", t.0)), Some(("The Witcher 3: Wild Hunt".into(), Source::Gog)));
        assert_eq!(from_files(&format!("{}\\GOG Games\\Other\\a.exe", t.0)), None, "a folder of many games says nothing");
    }

    #[test]
    fn xbox_and_ea_files_are_read() {
        let t = Temp::new("xbox");
        t.put("XboxGames\\A\\Content\\MicrosoftGame.config", r#"<Game><ShellVisuals DefaultDisplayName="Sea of Thieves&#8482; &amp; More" /></Game>"#);
        t.put("XboxGames\\B\\Content\\MicrosoftGame.config", r#"<Game><ShellVisuals DefaultDisplayName="ms-resource:Name" /></Game>"#);
        t.put("XboxGames\\B\\Content\\AppxManifest.xml", "<Package><Identity Name=\"B\"/><Properties><DisplayName>Forza Horizon 5</DisplayName>");
        t.put("XboxGames\\C\\Content\\AppxManifest.xml", "<Package><Properties><DisplayName>ms-resource:Name</DisplayName>");
        let named = |path: &str| from_files(&format!("{}\\{path}", t.0));
        assert_eq!(named("XboxGames\\A\\Content\\bin\\a.exe"), Some(("Sea of Thieves & More".into(), Source::Xbox)));
        assert_eq!(named("XboxGames\\B\\Content\\b.exe"), Some(("Forza Horizon 5".into(), Source::Xbox)));
        assert_eq!(named("XboxGames\\C\\Content\\c.exe"), None);

        let new = "<DiPManifest><gameTitles><gameTitle locale=\"de_DE\">Ein Ausweg</gameTitle><gameTitle locale=\"en_US\">A Way Out</gameTitle></gameTitles>";
        let old = "<game><localeInfo locale=\"de_DE\"><title>Nein</title></localeInfo><localeInfo locale=\"en_US\"><title>Battlefield 3™</title>";
        let wide: Vec<u8> = [0xff, 0xfe].into_iter().chain(old.encode_utf16().flat_map(u16::to_le_bytes)).chain([7]).collect();
        t.put("EA Games\\New\\__Installer\\installerdata.xml", new);
        t.put("EA Games\\Old\\__Installer\\installerdata.xml", wide);
        t.put("EA Games\\Bad\\__Installer\\installerdata.xml", "<gameTitle");
        assert_eq!(named("EA Games\\New\\Haze1\\Binaries\\Win64\\a.exe"), Some(("A Way Out".into(), Source::Ea)));
        assert_eq!(named("EA Games\\Old\\bf3.exe"), Some(("Battlefield 3".into(), Source::Ea)));
        assert_eq!(named("EA Games\\Bad\\a.exe"), None);
    }

    #[test]
    fn the_list_of_installed_apps_is_matched_by_folder() {
        let all = [
            entry("Riot Games", "C:/Riot Games/", ""),
            entry("VALORANT", "C:/Riot Games/VALORANT/live/", ""),
            entry("Driver", r"C:\Windows\System32\", ""),
            entry("Everything", "C:\\", ""),
            entry("Small Game", "", "\"D:\\Small\\small.exe\",0"),
            entry("Small Game again", r"D:\Small", ""),
        ];
        assert_eq!(listed(r"C:\Riot Games\VALORANT\live\ShooterGame\VALORANT.exe", &all).unwrap(), "VALORANT");
        assert_eq!(listed(r"D:\Small\Small.exe", &all).unwrap(), "Small Game");
        for other in [r"C:\Riot Games\Other\a.exe", r"C:\Windows\System32\a.exe", "a.exe", ""] {
            assert_eq!(listed(other, &all), None, "{other}");
        }
    }

    #[test]
    fn damaged_files_never_panic() {
        let good = "\"a\" { \"name\" \"x\\u00e9\\\\\" \"é\" [\"漢\"], } <gameTitle locale=\"en_US\">é</gameTitle> DefaultDisplayName=\"é\"";
        for end in (0..=good.len()).filter(|&e| good.is_char_boundary(e)) {
            for text in [&good[..end], &good[end..]] {
                pairs(text);
                tag(text, "gameTitle");
                attribute(text, "DefaultDisplayName");
                (tidy(text), spaced(text), from_title(text, text, true), short_for(text, text));
            }
        }
        let t = Temp::new("damaged");
        let path = t.put("a.exe", b"MZ\x90\x00 this is not a program");
        assert_eq!(details(&path), [String::new(), String::new()]);
        assert_eq!(details(""), [String::new(), String::new()]);
    }

    #[test]
    fn an_exe_says_what_it_is() {
        let windows = std::env::var("SystemRoot").unwrap();
        assert!(details(&format!("{windows}\\System32\\notepad.exe"))[0].contains("Windows"));
        assert!(in_windows(&format!("{windows}\\System32\\notepad.exe")) && !in_windows(r"D:\Windows Games\a.exe") && !in_windows(""));
    }

    #[test]
    fn junk_is_taken_off() {
        for (raw, name) in [
            ("ELDEN RING™", "ELDEN RING"),
            ("Battlefield™ 2042", "Battlefield 2042"),
            ("ReadyOrNot-Win64-Shipping", "ReadyOrNot"),
            ("DOOMEternalx64vk", "DOOMEternal"),
            ("ffxiv_dx11", "ffxiv"),
            ("Satisfactory  (64-bit Development PCD3D_SM5) ", "Satisfactory"),
            ("Baldur's Gate 3 (64-bit, DX12) - v4.1.1.2", "Baldur's Gate 3"),
            ("Small Game version 1.2.3", "Small Game"),
            ("Cyberpunk 2077", "Cyberpunk 2077"),
            ("Grand Theft Auto V", "Grand Theft Auto V"),
            ("NieR:Automata", "NieR:Automata"),
            ("Oxygen Not Included (Early Access)", "Oxygen Not Included (Early Access)"),
            ("game.exe", "game"),
            ("鬼谷八荒 Tale of Immortal", "Tale of Immortal"),
        ] {
            assert_eq!(tidy(raw).as_deref(), Some(name), "{raw}");
        }
        assert_eq!((tidy("原神"), tidy(""), tidy(" - "), clean("★")), (None, None, None, None));
        let long = clean(&"Long ".repeat(40)).unwrap();
        assert!(long.len() <= LONGEST && long.ends_with("Long"), "{long}");
        assert!(clean(&"é".repeat(99)).unwrap().chars().count() <= LONGEST);
    }

    #[test]
    fn titles_give_the_game() {
        for (title, exe, name) in [
            ("My Game | 144 FPS", "mygame.exe", Some("My Game")),
            ("My Game - FPS: 143.9", "mygame.exe", Some("My Game")),
            ("60fps | My Game", "mygame.exe", Some("My Game")),
            ("FPS Chess", "fpschess.exe", Some("FPS Chess")),
            ("Unreal Engine", "a.exe", None),
            ("原神", "GenshinImpact.exe", None),
            ("Minecraft* 1.21.4 - Multiplayer (3rd-party Server)", "javaw.exe", Some("Minecraft")),
            ("Dolphin 5.0 | JIT64 DC | Direct3D 11 | HLE | Super Mario Sunshine (GMSE01)", "Dolphin.exe", Some("Super Mario Sunshine")),
            ("FPS: 60.01 | Vulkan | 0.0.31 | Demon's Souls [BLUS30443]", "rpcs3.exe", Some("Demon's Souls")),
            ("Ryujinx 1.1.1 - Mario Kart 8 Deluxe v3.0.1 (0100152000022000) (64-bit)", "Ryujinx.exe", Some("Mario Kart 8 Deluxe")),
        ] {
            assert_eq!(from_title(title, exe, is_host(exe)).as_deref(), name, "{title}");
        }
    }

    #[test]
    fn abbreviations_are_recognised() {
        for (short, long) in [
            ("RDR2", "Red Dead Redemption 2"),
            ("cs2", "Counter-Strike 2"),
            ("cod", "Call of Duty: Modern Warfare III"),
            ("tlou-i", "The Last of Us Part I"),
            ("GTA5", "Grand Theft Auto V"),
            ("GTAV", "Grand Theft Auto V"),
            ("bg3", "Baldur's Gate 3"),
            ("bf4", "Battlefield 4"),
            ("ffxiv", "FINAL FANTASY XIV"),
            ("ff7remake", "FINAL FANTASY VII REMAKE"),
            ("SC2", "StarCraft II"),
            ("mhw", "Monster Hunter: World"),
        ] {
            assert!(short_for(short, long), "{short}");
            assert!(!short_for(long, short), "{long}");
        }
        for (short, long) in [
            ("RDR2", "Red Dead Redemption"),
            ("cs2", "Counter-Strike: Source"),
            ("DOOM", "DOOM Eternal"),
            ("Portal", "Portal"),
            ("GTA5", "Grand Theft Auto IV"),
            ("a", "A Way Out"),
            ("", ""),
        ] {
            assert!(!short_for(short, long), "{short} {long}");
        }
    }

    #[test]
    fn file_names_get_their_spaces_back() {
        for (raw, name) in [
            ("AWayOut", "A Way Out"),
            ("GenshinImpact", "Genshin Impact"),
            ("DOOMEternal", "DOOM Eternal"),
            ("Left4Dead2", "Left 4 Dead 2"),
            ("Cyberpunk2077", "Cyberpunk 2077"),
            ("3DMark", "3DMark"),
            ("iRacing", "iRacing"),
            ("XDefiant", "XDefiant"),
            ("cs2", "cs2"),
            ("RDR2", "RDR2"),
            ("tlou-i", "tlou-i"),
            ("my_small.game", "my small game"),
            ("Ready Or Not", "Ready Or Not"),
            ("eldenring", "eldenring"),
        ] {
            assert_eq!(spaced(raw), name);
        }
    }

    #[test]
    fn the_install_folder_is_told_from_the_ones_around_it() {
        for (path, name) in [
            (r"E:\Steam\steamapps\common\Delta Force\Game\DeltaForce\Binaries\Win64\a.exe", Some("Delta Force")),
            (r"C:\Program Files\Company\Good Game\bin\x64\a.exe", Some("Good Game")),
            (r"D:\Games\RDR2\RDR2.exe", Some("RDR2")),
            (r"D:\Backup\Old Things\Good Game\bin\a.exe", Some("Good Game")),
            (r"C:\Users\me\Downloads\Thing\a.exe", Some("Thing")),
            (r"C:\Users\me\a.exe", None),
            (r"D:\a.exe", None),
            (r"\\?\GLOBALROOT\Device\HarddiskVolume12\a.exe", None),
            ("a.exe", None),
            ("", None),
        ] {
            assert_eq!(folder_name(path), name, "{path}");
        }
    }

    #[test]
    fn the_best_name_is_chosen() {
        // The path is made up, so the exe has no details here.
        let pick = |path: &str, title: &str, all: Vec<Entry>| {
            let n = decide(path, title, last_part(path), None, || all);
            (n.name, n.source)
        };
        let is = |name: &str, source| (name.to_string(), source);
        assert_eq!(pick(r"D:\Games\Red Dead Redemption 2\RDR2.exe", "RDR2", vec![]), is("Red Dead Redemption 2", Source::Folder));
        assert_eq!(pick(r"D:\Games\cod\cod.exe", "Call of Duty®", vec![]), is("Call of Duty", Source::Title));
        assert_eq!(pick(r"D:\X\LoL\LeagueClient.exe", "LoL", vec![entry("League of Legends", r"D:\X\LoL", "")]), is("League of Legends", Source::Apps));
        assert_eq!(pick(r"D:\Games\AWayOut\Haze1\Binaries\Win64\AWayOut.exe", "A Way Out  ", vec![]), is("A Way Out", Source::Title));
        assert_eq!(pick(r"D:\Games\AWayOut\AWayOut.exe", "UE4Game", vec![]), is("A Way Out", Source::Folder));
        assert_eq!(pick(r"D:\Games\GenshinImpact.exe", "原神", vec![]), is("Genshin Impact", Source::File));
        assert_eq!(pick(r"C:\X\jre\bin\javaw.exe", "Minecraft 1.21.4", vec![entry("Java 8", r"C:\X", "")]), is("Minecraft", Source::Title));
        assert_eq!(pick(r"D:\Game.exe", "", vec![]), is("Game", Source::File));
        assert_eq!(pick("", "", vec![]), is("Game", Source::File));
        assert_eq!(pick("漢.exe", "漢", vec![]), is("Game", Source::File));
    }

    #[test]
    fn a_launcher_is_believed_unless_it_shortens_the_name() {
        let pick = |known: &str, title| decide(r"D:\Games\X\a.exe", title, "a.exe", Some((known.into(), Source::Epic)), Vec::new);
        assert_eq!(pick("Launcher Name", "Something Else").name, "Launcher Name");
        assert_eq!(pick("ICO", "Something Else").name, "ICO");
        assert_eq!(pick("MHW", "Monster Hunter: World").name, "Monster Hunter: World");
        let n = pick("Launcher Name", "");
        assert!(n.sure() && n.origin("a.exe") == "a.exe, from Epic Games");
        assert_eq!(Name { source: Source::File, ..n }.origin("a.exe"), "a.exe");
    }

    /// Prints the name of every game on this PC, and of the programs that are running with a window:
    /// `.\build.ps1 test --release names -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn names() {
        use windows_sys::Win32::{Foundation::{HWND, LPARAM}, UI::WindowsAndMessaging::*};
        fn biggest(folder: &Path, deep: u32, best: &mut (u64, String)) {
            for f in fs::read_dir(folder).into_iter().flatten().flatten() {
                let (path, name) = (f.path(), f.file_name().to_string_lossy().to_lowercase());
                let tool = ["installer", "redist", "setup", "crash", "dotnet"].iter().any(|t| name.contains(t));
                if path.is_dir() && deep > 0 && !tool {
                    biggest(&path, deep - 1, best);
                } else if name.ends_with(".exe") && !tool && f.metadata().is_ok_and(|m| m.len() > best.0) {
                    *best = (f.metadata().unwrap().len(), path.to_string_lossy().into());
                }
            }
        }
        let show = |path: &str, title: &str| {
            let exe = last_part(path);
            let time = |_| {
                let start = std::time::Instant::now();
                let n = by_path(path, title, exe);
                (start.elapsed(), n)
            };
            let [(first, n), (again, _)] = [0, 1].map(time);
            println!("{:<28} {:<34} {:?}, {first:.1?} then {again:.1?}  {path}", stem(exe), n.name, n.source);
        };
        let steam = r"C:\Program Files (x86)\Steam";
        let list = read(format!("{steam}\\steamapps\\libraryfolders.vdf")).unwrap_or_default();
        let mut shelves: Vec<String> = list.split("\"path\"").skip(1).filter_map(|p| Some(format!("{}\\steamapps\\common", p.split('"').nth(1)?.replace("\\\\", "\\")))).collect();
        shelves.extend([r"C:\XboxGames", r"C:\Program Files\EA Games", r"C:\Program Files\Epic Games", r"C:\GOG Games", r"C:\Riot Games"].map(String::from));
        println!("-- games");
        for f in shelves.iter().flat_map(|s| fs::read_dir(s).into_iter().flatten().flatten()) {
            let mut best = (0, String::new());
            biggest(&f.path(), 7, &mut best);
            if best.0 > 0 {
                show(&best.1, "");
            }
        }
        unsafe extern "system" fn window(w: HWND, _: LPARAM) -> i32 {
            let (mut pid, mut raw) = (0, [0u16; 256]);
            unsafe {
                GetWindowThreadProcessId(w, &mut pid);
                if IsWindowVisible(w) != 0 && GetWindowTextW(w, raw.as_mut_ptr(), 256) > 0 {
                    let start = std::time::Instant::now();
                    let exe = image(pid).map(|p| last_part(&p).to_string()).unwrap_or_default();
                    let n = resolve(pid, &until_zero(&raw), &exe);
                    println!("{exe:<28} {:<34} {:?}, {:.1?}", n.name, n.source, start.elapsed());
                }
            }
            1
        }
        println!("-- programs with a window");
        unsafe { EnumWindows(Some(window), 0) };
    }

    /// Prints the names of a few Store apps, which keep them in a file of translations.
    #[test]
    #[ignore]
    fn names_from_the_store() {
        for f in fs::read_dir(r"C:\Program Files\WindowsApps").into_iter().flatten().flatten().take(60) {
            let start = std::time::Instant::now();
            println!("{:<34} {:.1?}  {}", xbox(&f.path().to_string_lossy()).unwrap_or_default(), start.elapsed(), f.path().display());
        }
        let calculator = r"C:\Program Files\WindowsApps\Microsoft.WindowsCalculator_11.2607.0.0_x64__8wekyb3d8bbwe";
        println!("{:?}", xbox(calculator));
    }
}
