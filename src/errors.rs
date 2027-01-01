// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Looks for errors that a game wrote to its own log files while it was played. Only files are
//! read, in the places where games and engines usually put them, and nothing is ever changed.
//! Many games keep no log at all, so finding nothing is normal.
use crate::font;
use crate::model::LogError;
use crate::record;
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// As many as fit in the window.
const MOST: usize = 6;
/// Logs can be huge. What went wrong last is at the end.
const TAIL: u64 = 4 << 20;
const FILES: usize = 40;
/// The whole search may take this long, as the app can be waiting to close.
const PATIENCE: Duration = Duration::from_secs(2);
/// A game starts to log before its recording begins.
const BEFORE: u64 = 15 * 60;
const AFTER: u64 = 60;
const LINE: usize = 160;

/// Folders that many games share, so what is in them may belong to another one.
const SHARED: &str = " common steamapps steam steamlibrary games xboxgames desktop documents downloads users appdata local locallow \
    roaming windows programdata epic games program files program files (x86) gog galaxy my games temp tmp ";
/// Names of folders inside a game that say nothing about which game it is.
const PLAIN: &str = " bin bin32 bin64 binaries win32 win64 wingdk x64 x86 game data cache client build release retail content system ";

fn one_of(list: &str, name: &str) -> bool {
    list.contains(&format!(" {name} "))
}

/// The errors from a game that ran between these times, in seconds since 1970. The worst come first.
pub fn look(exe: &str, title: &str, from: u64, to: u64) -> Vec<LogError> {
    if exe.is_empty() {
        return vec![];
    }
    let home = |name: &str| std::env::var_os(name).map(PathBuf::from).unwrap_or_default();
    let homes = Homes { local: home("LOCALAPPDATA"), roaming: home("APPDATA"), user: home("USERPROFILE") };
    search(&places(Path::new(exe), title, &homes), from, to)
}

struct Homes {
    local: PathBuf,
    roaming: PathBuf,
    user: PathBuf,
}

/// The folders where this game may keep logs. They need not exist.
fn places(exe: &Path, title: &str, homes: &Homes) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![];
    let lower = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let stem = exe.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();

    // Games that run in Java are not where Java is. Minecraft's launchers each have a folder for them.
    if matches!(stem.to_lowercase().as_str(), "java" | "javaw") {
        let inside = |folder: PathBuf| fs::read_dir(folder).into_iter().flatten().flatten().take(200).map(|e| e.path());
        out.push(homes.roaming.join(".minecraft"));
        for instance in inside(homes.roaming.join(r"PrismLauncher\instances")) {
            out.extend([instance.join("minecraft"), instance.join(".minecraft")]);
        }
        out.extend(inside(homes.roaming.join(r"ModrinthApp\profiles")));
        out.extend(inside(homes.user.join(r"curseforge\minecraft\Instances")));
        return out;
    }

    let mut names = vec![title.to_string(), stem.clone()];
    for folder in exe.ancestors().skip(1).take(6) {
        let name = lower(folder);
        // The root of a drive has no name.
        if name.is_empty() || one_of(SHARED, &name) {
            break;
        }
        out.push(folder.to_path_buf());
        if !one_of(PLAIN, &name) {
            names.extend(folder.file_name().map(|n| n.to_string_lossy().into_owned()));
        }
        out.push(folder.join("Saved"));
    }
    // Unity notes who made the game, which is where its log is.
    if let Ok(info) = fs::read_to_string(exe.with_file_name(format!("{stem}_Data")).join("app.info")) {
        let mut lines = info.lines().map(str::trim);
        if let (Some(maker), Some(game)) = (lines.next(), lines.next())
            && is_name(maker)
            && is_name(game)
        {
            out.push(homes.user.join(r"AppData\LocalLow").join(maker).join(game));
        }
    }
    for name in names.iter().filter(|n| is_name(n)) {
        // Unreal keeps its logs under the name of the project, which is also a folder of the game.
        out.extend([homes.local.join(name), homes.local.join(name).join("Saved"), homes.roaming.join(name)]);
        out.push(homes.user.join(r"Documents\My Games").join(name));
    }
    let mut seen = vec![];
    out.retain(|p| {
        let key = p.to_string_lossy().to_lowercase();
        !seen.contains(&key) && {
            seen.push(key);
            true
        }
    });
    out
}

/// Whether this can only be the name of one folder, and not a way to another place.
fn is_name(s: &str) -> bool {
    !s.trim_matches(['.', ' ']).is_empty() && !s.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
}

struct LogFile {
    path: PathBuf,
    /// Seconds since 1970.
    made: u64,
    changed: u64,
}

fn seconds(t: std::io::Result<SystemTime>) -> u64 {
    t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}

fn is_log(name: &str) -> bool {
    let (stem, ending) = name.rsplit_once('.').unwrap_or((name, ""));
    match ending {
        "log" | "dmp" | "mdmp" | "runtime-xml" => true,
        "txt" => ["log", "crash", "error", "output"].iter().any(|w| stem.contains(w)),
        _ => false,
    }
}

/// Files that changed since `from` in this folder, and in the folders for logs inside it.
fn gather(folder: &Path, depth: usize, from: u64, end: Instant, out: &mut Vec<LogFile>) {
    let Ok(all) = fs::read_dir(folder) else { return };
    for e in all.flatten().take(3000) {
        if Instant::now() > end {
            return;
        }
        // A link could lead anywhere, so this takes only what is really here.
        let Ok(kind) = e.file_type() else { continue };
        let name = e.file_name().to_string_lossy().to_lowercase();
        if kind.is_dir() {
            let logs = depth > 0 || name == "log" || name == "logs" || name.starts_with("crash");
            if logs && depth < 2 {
                gather(&e.path(), depth + 1, from, end, out);
            }
        } else if kind.is_file() && is_log(&name) {
            let Ok(about) = e.metadata() else { continue };
            let changed = seconds(about.modified());
            if changed >= from && about.len() > 0 {
                out.push(LogFile { path: e.path(), made: seconds(about.created()), changed });
            }
        }
    }
}

fn search(places: &[PathBuf], from: u64, to: u64) -> Vec<LogError> {
    let end = Instant::now() + PATIENCE;
    let mut files: Vec<LogFile> = vec![];
    for p in places {
        gather(p, 0, from, end, &mut files);
    }
    files.sort_by(|a, b| b.changed.cmp(&a.changed).then_with(|| a.path.cmp(&b.path)));
    files.dedup_by(|a, b| a.path == b.path);
    let mut found: Vec<(u8, LogError)> = vec![];
    for f in files.iter().take(FILES) {
        if Instant::now() > end {
            break;
        }
        let name = f.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let lower = name.to_lowercase();
        let new = f.made + BEFORE >= from;
        if lower.ends_with("dmp") {
            if new {
                found.push((FATAL, LogError { file: name, line: "The game crashed and saved a memory dump.".into(), times: 1 }));
            }
            continue;
        }
        let Some(text) = tail(&f.path) else { continue };
        if lower.ends_with("runtime-xml") {
            let message = text.split_once("<ErrorMessage>").and_then(|t| t.1.split_once("</ErrorMessage>"));
            if let Some(line) = message.map(|m| clean(m.0)).filter(|l| new && !l.is_empty()) {
                found.push((FATAL, LogError { file: name, line, times: 1 }));
            }
            continue;
        }
        // A file from before this game also has older errors in it, which the times tell apart.
        let text = if new { &text[..] } else { since(&text, from, to) };
        // The newest first, so that they stay when there are too many.
        for (rank, line) in errors(text, lower.contains("crash")).into_iter().rev() {
            match found.iter().position(|e| alike(&e.1.line, &line)) {
                Some(i) if found[i].1.file == name => found[i].1.times += 1,
                // Some games write everything to two logs.
                Some(_) => {}
                None if found.len() < 500 => found.push((rank, LogError { file: name.clone(), line, times: 1 })),
                None => {}
            }
        }
    }
    found.sort_by_key(|e| std::cmp::Reverse(e.0));
    found.into_iter().map(|e| e.1).take(MOST).collect()
}

/// The end of a file, from the start of a line. Games often still have it open, which is fine.
fn tail(path: &Path) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    let mut start = [0; 2];
    let wide = file.read(&mut start).ok()? == 2 && start == [0xff, 0xfe];
    // An even place, so that letters of two bytes stay whole.
    let skip = size.saturating_sub(TAIL) & !1;
    file.seek(SeekFrom::Start(skip)).ok()?;
    let mut raw = vec![];
    file.take(TAIL + 2).read_to_end(&mut raw).ok()?;
    let text = if wide {
        let letters: Vec<u16> = raw.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        String::from_utf16_lossy(&letters)
    } else {
        String::from_utf8_lossy(&raw).into_owned()
    };
    Some(if skip > 0 { text.split_once('\n').map(|t| t.1.to_string()).unwrap_or_default() } else { text })
}

// ---- Times ----

#[derive(Clone, Copy, PartialEq, Debug)]
enum Stamp {
    /// Seconds since 1970, as if the clock on the wall were UTC.
    Wall(u64),
    Utc(u64),
    /// Only the time of day, in seconds.
    Day(u64),
}

/// Days since 1970 of a date.
fn days(y: u64, m: u64, d: u64) -> Option<u64> {
    if !(1970..2200).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Years that start in March have the leap day last.
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    Some(y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + d - 1 - 719_468)
}

/// Reads a number of this many digits, and returns the rest.
fn digits(s: &[u8], n: usize) -> Option<(u64, &[u8])> {
    let head = s.get(..n)?;
    if !head.iter().all(u8::is_ascii_digit) || s.get(n).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    Some((head.iter().fold(0, |v, d| v * 10 + u64::from(d - b'0')), &s[n..]))
}

/// A time such as 18:09:11 or 18.09.11, in seconds.
fn clock(s: &[u8]) -> Option<(u64, &[u8])> {
    let (h, s) = digits(s, 2)?;
    let (m, s) = digits(s.strip_prefix(b":").or(s.strip_prefix(b"."))?, 2)?;
    let (sec, s) = digits(s.strip_prefix(b":").or(s.strip_prefix(b"."))?, 2)?;
    (h < 24 && m < 60 && sec < 61).then_some((h * 3600 + m * 60 + sec, s))
}

/// The time at the start of a line, in the ways that are common in logs.
fn stamp(line: &str) -> Option<Stamp> {
    const MONTHS: &[u8] = b"janfebmaraprmayjunjulaugsepoctnovdec";
    let s = line.as_bytes();
    let s = &s[..s.len().min(48)];
    let mut before = 0u8;
    for i in 0..s.len() {
        let here = &s[i..];
        let fresh = !before.is_ascii_digit();
        before = s[i];
        if !fresh || !s[i].is_ascii_digit() {
            continue;
        }
        // 2026-12-31 18:09:11, 2026-12-31T18:09:11Z, and Unreal's 2026.12.31-18.09.11, which is UTC.
        let long = || {
            let (y, t) = digits(here, 4)?;
            let mark = *t.first().filter(|c| b"-./".contains(c))?;
            let (m, t) = digits(&t[1..], 2)?;
            let (d, t) = digits(t.strip_prefix(&[mark])?, 2)?;
            let gap = *t.first().filter(|c| b" T-_".contains(c))?;
            let (time, rest) = clock(&t[1..])?;
            let at = days(y, m, d)? * 86400 + time;
            let part = rest.iter().position(|c| !c.is_ascii_digit() && *c != b'.').map_or(0, |p| rest[p]);
            Some(if (mark == b'.' && gap == b'-') || part == b'Z' { Stamp::Utc(at) } else { Stamp::Wall(at) })
        };
        // 29Dec2026 12:56:20
        let named = || {
            let (d, t) = digits(here, 2)?;
            let month = t.get(..3)?.to_ascii_lowercase();
            let m = MONTHS.chunks(3).position(|n| n == month)? as u64 + 1;
            let (y, t) = digits(&t[3..], 4)?;
            Some(Stamp::Wall(days(y, m, d)? * 86400 + clock(t.strip_prefix(b" ")?)?.0))
        };
        if let Some(found) = long().or_else(named).or_else(|| clock(here).filter(|_| here[2] == b':').map(|c| Stamp::Day(c.0))) {
            return Some(found);
        }
    }
    None
}

/// What the clock on the wall showed at this time, written as if it were UTC.
fn wall(unix: u64) -> u64 {
    let t = record::local(unix);
    let day = days(t.wYear.into(), t.wMonth.into(), t.wDay.into()).unwrap_or(0);
    day * 86400 + u64::from(t.wHour) * 3600 + u64::from(t.wMinute) * 60 + u64::from(t.wSecond)
}

/// The part of a log that was written between these times. Nothing when it does not say, because
/// an error from another day would be worse than none.
fn since(text: &str, from: u64, to: u64) -> &str {
    let (from, to) = (from.saturating_sub(BEFORE), to + AFTER);
    let (wall_from, wall_to) = (wall(from), wall(to));
    let mut start = None;
    let mut at = 0;
    let mut last = 0;
    for line in text.split_inclusive('\n') {
        let inside = match stamp(line) {
            None => None,
            Some(Stamp::Utc(t)) => Some((from..=to).contains(&t)),
            Some(Stamp::Wall(t)) => Some((wall_from..=wall_to).contains(&t)),
            Some(Stamp::Day(t)) => {
                // Back in time means another day, or another run of the game.
                let back = t + 60 < last;
                last = t;
                let passed = (t + 86400 - wall_from % 86400) % 86400;
                let fits = passed <= wall_to - wall_from;
                if back && fits {
                    start = None;
                }
                Some(fits)
            }
        };
        match inside {
            Some(true) => start = start.or(Some(at)),
            Some(false) => start = None,
            None => {}
        }
        at += line.len();
    }
    start.map_or("", |s| &text[s..])
}

// ---- Lines ----

const FATAL: u8 = 2;
const ERROR: u8 = 1;

/// How bad a line is, or 0 when it is no error.
fn rank(line: &str) -> u8 {
    const WORST: [&str; 16] = [
        "fatal error", "unhandled exception", "unhandledexception", "out of memory", "outofmemory", "out of video memory", "device removed",
        "device_removed", "device lost", "device_lost", "device hung", "device_hung", "assertion failed", "access violation",
        "exception_access_violation", "gpu crash",
    ];
    /// These have the word in them without being one.
    const CALM: [&str; 16] = [
        " 0 error", "no error", "error: 0", "errors: 0", "error=0", "errors=0", "without error", "error 0 ", "error code 0", "error code: 0",
        "error(0)", "noerror", "error_success", "error reporting", "crash report", "error handler",
    ];
    let s = line.trim().to_lowercase();
    // The steps that led to an error, which was named before them.
    if s.starts_with("at ") || s.starts_with("...") || CALM.iter().any(|c| s.contains(c)) {
        return 0;
    }
    let level = |names: &[&str]| names.iter().any(|n| s.contains(n));
    if level(&["/info]", "[info]", "/debug]", "[debug]", "[trace]", "/trace]", " info ", " debug ", "verbose:"]) {
        return 0;
    }
    if level(&WORST) || level(&["/fatal]", "[fatal]", " fatal ", "fatal:", "critical:"]) {
        return FATAL;
    }
    if level(&["/warn]", "[warn", "warning", " warn "]) {
        return 0;
    }
    // A whole word, or the end of one, as in "NullReferenceException".
    let ends = |word: &str| {
        s.match_indices(word).any(|(i, _)| {
            let after = &s[i + word.len()..];
            let after = after.strip_prefix('s').unwrap_or(after);
            let before = s[..i].chars().next_back();
            !after.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '.' | '/' | '\\' | '-'))
                && (word == "exception" || !before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '/' | '\\' | '-')) || before == Some('/'))
        })
    };
    // "TypeError:" is one, and "terror" is none.
    if ends("error") || ends("exception") || line.contains("Error:") { ERROR } else { 0 }
}

/// Every error in order. In a file about a crash, the line that describes it counts too.
fn errors(text: &str, crash: bool) -> Vec<(u8, String)> {
    let found = text.lines().filter_map(|line| {
        let about = crash && line.starts_with("Description:");
        let rank = if about { FATAL } else { rank(line) };
        let line = clean(line);
        (rank > 0 && line.chars().filter(|c| c.is_alphabetic()).count() >= 5).then_some((rank, line))
    });
    found.collect()
}

/// A line without its time, its source in brackets and its colours, and not too long.
fn clean(line: &str) -> String {
    let mut plain = String::new();
    let mut letters = line.chars().peekable();
    while let Some(c) = letters.next() {
        match c {
            '\u{1b}' => while letters.next().is_some_and(|c| !c.is_ascii_alphabetic()) {},
            // Games made with Quake's and GTA's tools write colours as ^1.
            '^' if letters.peek().is_some_and(char::is_ascii_digit) => _ = letters.next(),
            '\t' | '\n' | '\r' => plain.push(' '),
            c if font::has(c) => plain.push(c),
            _ => {}
        }
    }
    let mut s = plain.trim();
    loop {
        let word = s.split(' ').next().unwrap_or_default();
        let next = if let Some((_, rest)) = s.strip_prefix('[').and_then(|r| r.split_once(']')) {
            rest
        } else if !word.is_empty() && (word.len() > 1 && word.ends_with('/') || !word.contains(|c: char| c.is_alphabetic())) {
            &s[word.len()..]
        } else {
            break;
        };
        s = next.trim_start_matches([':', ' ', '-', '|']);
    }
    let words: Vec<&str> = s.split_whitespace().collect();
    words.join(" ").chars().take(LINE).collect()
}

/// Whether two lines tell the same error: only numbers in them differ.
fn alike(a: &str, b: &str) -> bool {
    a.chars().filter(|c| !c.is_ascii_digit()).eq(b.chars().filter(|c| !c.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder that is removed again.
    struct Temp(PathBuf);
    impl Temp {
        fn new(name: &str) -> Self {
            let at = std::env::temp_dir().join(format!("cal-perfdiag-test-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&at);
            fs::create_dir_all(&at).unwrap();
            Self(at)
        }
        fn file(&self, name: &str, text: impl AsRef<[u8]>) -> PathBuf {
            let at = self.0.join(name);
            fs::create_dir_all(at.parent().unwrap()).unwrap();
            fs::write(&at, text).unwrap();
            at
        }
        fn homes(&self) -> Homes {
            Homes { local: self.0.join(r"u\AppData\Local"), roaming: self.0.join(r"u\AppData\Roaming"), user: self.0.join("u") }
        }
        /// What is found for a game that ran for the last ten minutes.
        fn look(&self, exe: &str, title: &str) -> Vec<String> {
            let now = record::now();
            let all = search(&places(&self.0.join(exe), title, &self.homes()), now - 600, now);
            all.into_iter().map(|e| format!("{}|{}|{}", e.file, e.line, e.times)).collect()
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn errors_are_told_from_other_lines() {
        for line in [
            "[     61844] [b3889_GTAProce]             MainThrd/ ^1SCRIPT ERROR: @a/client/main.lua:2: Unable to load UI.",
            "[29Dec2026 12:56:31.080] [Render thread/ERROR] [net.a.B/]: Class processor failed",
            "[2026.12.31-18.09.11:123][  0]LogStreaming: Error: Couldn't find file for package",
            "NullReferenceException: Object reference not set to an instance of an object",
            "2026-12-31 18:09:11 ERROR could not open the save",
            "10 errors while loading the map",
            "TypeError: a is not a function",
        ] {
            assert_eq!(rank(line), ERROR, "{line}");
        }
        for line in ["LogD3D12RHI: Error: GPU Crash dump triggered", "Fatal error!", "DXGI_ERROR_DEVICE_REMOVED", "java.lang.OutOfMemoryError: Java heap space"] {
            assert_eq!(rank(line), FATAL, "{line}");
        }
        for line in [
            "Loaded 31 files with 0 errors",
            "[29Dec2026 12:56:24.476] [main/WARN] [mixin/]: Error loading class: net/a/B (java.lang.ClassNotFoundException: net.a.B)",
            "[main/INFO] error handling is ready",
            "	at java.lang.Exception.run(Exception.java:12)",
            "Loading textures/terror.png and ui/error.png",
            "LogInit: Display: Terrors of the deep",
            "Crash reporting is on",
            "",
        ] {
            assert_eq!(rank(line), 0, "{line}");
        }
    }

    #[test]
    fn lines_lose_their_time_source_and_colours() {
        for (line, out) in [
            ("[     61844] [b3889_GTAProce]             MainThrd/ ^1SCRIPT ERROR: @a/b.lua:2: No UI^7", "SCRIPT ERROR: @a/b.lua:2: No UI"),
            ("[29Dec2026 12:56:31.080] [Render thread/ERROR] [net.a.B/]: It  failed", "It failed"),
            ("[2026.12.31-18.09.11:123][  0]LogStreaming: Error: No file", "LogStreaming: Error: No file"),
            ("2026-12-31 18:09:11,123 - ERROR could not save", "ERROR could not save"),
            ("\u{1b}[31mError\u{1b}[0m: red", "Error: red"),
        ] {
            assert_eq!(clean(line), out);
        }
        assert_eq!(clean(&"word ".repeat(99)).chars().count(), LINE);
    }

    #[test]
    fn times_are_read_in_every_common_way() {
        let day = 20_818 * 86400; // 31 December 2026
        assert_eq!(days(2026, 12, 31), Some(20_818));
        assert_eq!((days(1970, 1, 1), days(2028, 2, 29), days(2026, 13, 1)), (Some(0), Some(21_243), None));
        let at = 18 * 3600 + 9 * 60 + 11;
        assert_eq!(stamp("[2026.12.31-18.09.11:123][  0]Log"), Some(Stamp::Utc(day + at)));
        assert_eq!(stamp("2026-12-31T18:09:11.123Z a"), Some(Stamp::Utc(day + at)));
        assert_eq!(stamp("2026-12-31 18:09:11.123 a"), Some(Stamp::Wall(day + at)));
        assert_eq!(stamp("[31Dec2026 18:09:11.080] [main/INFO]"), Some(Stamp::Wall(day + at)));
        assert_eq!(stamp("[18:09:11] [main/INFO]: a"), Some(Stamp::Day(at)));
        for none in ["", "[     61844] [b3889]", "version 1.2.3", "99:99:99", "10.20.30.40"] {
            assert_eq!(stamp(none), None, "{none}");
        }
    }

    #[test]
    fn older_parts_of_a_log_are_left_out() {
        // 1 January 2027, 03:00 to 04:00 UTC.
        let from = days(2027, 1, 1).unwrap() * 86400 + 3 * 3600;
        let to = from + 3600;
        let old = "[2026.12.31-03.30.00:000]LogA: Error: old\n  more about it\n";
        let new = "[2027.01.01-03.30.00:000]LogA: Error: new\n  more about it\n";
        assert_eq!(since(&format!("{old}{new}"), from, to), new);
        assert_eq!(since(old, from, to), "");
        assert_eq!(since("Error: when was this?\n", from, to), "", "it does not say");
        let local = |unix: u64| {
            let t = record::local(unix);
            format!("[{:02}:{:02}:{:02}] Error: a\n", t.wHour, t.wMinute, t.wSecond)
        };
        let (a, b, c) = (local(from + 1800), local(from + 60), local(from + 120));
        assert_eq!(since(&format!("{a}{b}{c}"), from, to), format!("{b}{c}"), "the first is from another run");
        assert_eq!(since(&local(from + 9 * 3600), from, to), "");
    }

    #[test]
    fn logs_are_found_where_engines_put_them() {
        let t = Temp::new("places");
        let bad = "Error: it broke";
        // Unreal: the project has another name than the game.
        t.file(r"Games\Big Game\Phoenix\Binaries\Win64\BigGame.exe", "");
        t.file(r"u\AppData\Local\Phoenix\Saved\Logs\Phoenix.log", bad);
        t.file(r"u\AppData\Local\Other\Saved\Logs\Other.log", "Error: of another game");
        t.file(r"Games\Another\logs\a.log", "Error: of another game");
        assert_eq!(t.look(r"Games\Big Game\Phoenix\Binaries\Win64\BigGame.exe", "Big Game"), ["Phoenix.log|Error: it broke|1"]);
        // Unity: the folder is in a file.
        t.file(r"Games\Small\small.exe", "");
        t.file(r"Games\Small\small_Data\app.info", "Maker\nSmall Game");
        t.file(r"u\AppData\LocalLow\Maker\Small Game\Player.log", bad);
        assert_eq!(t.look(r"Games\Small\small.exe", "Small"), ["Player.log|Error: it broke|1"]);
        // FiveM: some folders above the exe.
        t.file(r"u\AppData\Local\FiveM\FiveM.app\logs\Cfx_1.log", bad);
        let exe = r"u\AppData\Local\FiveM\FiveM.app\data\cache\subprocess\FiveM_GTAProcess.exe";
        assert_eq!(t.look(exe, "FiveM"), ["Cfx_1.log|Error: it broke|1"]);
        // Minecraft: nowhere near Java.
        t.file(r"u\AppData\Roaming\PrismLauncher\instances\Pack\minecraft\logs\latest.log", bad);
        t.file(r"u\AppData\Roaming\.minecraft\crash-reports\crash-1-client.txt", "---- Minecraft Crash Report ----\nDescription: Rendering overlay\n");
        let found = t.look(r"Java\bin\javaw.exe", "Minecraft 26.3");
        assert_eq!(found, ["crash-1-client.txt|Description: Rendering overlay|1", "latest.log|Error: it broke|1"]);
        assert_eq!(t.look(r"Games\None\none.exe", "None"), [""; 0]);
        assert!(look("", "", 0, 1).is_empty());
    }

    #[test]
    fn a_path_in_a_file_leads_nowhere_else() {
        let t = Temp::new("escape");
        t.file(r"Games\Bad\bad_Data\app.info", "..\\..\\..\nsecret");
        t.file(r"secret\a.log", "Error: private");
        assert!(t.look(r"Games\Bad\bad.exe", r"..\secret").is_empty());
        assert!(!is_name("..") && !is_name(r"a\b") && !is_name("C:") && is_name("Big Game 2"));
    }

    #[test]
    fn the_worst_come_first_and_repeats_are_counted() {
        let t = Temp::new("rank");
        let mut text = String::new();
        for i in 0..30 {
            text += &format!("[{i}] Error: no sound {i}\n");
        }
        for name in ["one", "two", "three", "four", "five", "six", "seven"] {
            text += &format!("Error: {name} is gone\n");
        }
        text += "Fatal error: out of memory\nAll is well\n";
        t.file(r"g\logs\a.log", &text);
        t.file(r"g\a.png", "Error: no log");
        let found = t.look(r"g\g.exe", "g");
        assert_eq!(found.len(), MOST);
        assert_eq!(found[..2], ["a.log|Fatal error: out of memory|1", "a.log|Error: seven is gone|1"]);
        let all = errors(&text, false);
        assert!(all.iter().filter(|e| alike(&e.1, "Error: no sound 7")).count() == 30);
        t.file(r"g\logs\a.log", text.lines().take(30).collect::<Vec<_>>().join("\n"));
        assert_eq!(t.look(r"g\g.exe", "g"), ["a.log|Error: no sound 29|30"]);
    }

    #[test]
    fn an_error_in_two_logs_counts_once() {
        let t = Temp::new("twice");
        t.file(r"g\logs\debug.log", "Error: a\nError: a\n");
        t.file(r"g\logs\latest.log", "Error: a\nError: a\n");
        let found = t.look(r"g\g.exe", "g");
        assert!(found.len() == 1 && found[0].ends_with("|2"), "{found:?}");
    }

    #[test]
    fn other_files_and_other_times_do_not_count() {
        let t = Temp::new("times");
        let old = t.file(r"g\logs\old.log", "Error: from yesterday");
        let day = SystemTime::now() - Duration::from_secs(86400);
        fs::File::options().write(true).open(old).unwrap().set_modified(day).unwrap();
        let wide: Vec<u8> = "\u{feff}Error: in wide letters\r\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
        t.file(r"g\logs\wide.log", wide);
        t.file(r"g\logs\empty.log", "");
        t.file(r"g\crashes\UE4\CrashContext.runtime-xml", "<a><ErrorMessage>Access violation at 0x0</ErrorMessage></a>");
        t.file(r"g\crashes\UE4\UE4.dmp", "MDMP");
        let mut found = t.look(r"g\g.exe", "g");
        found.sort();
        assert_eq!(found, [
            "CrashContext.runtime-xml|Access violation at 0x0|1",
            "UE4.dmp|The game crashed and saved a memory dump.|1",
            "wide.log|Error: in wide letters|1",
        ]);
    }

    #[test]
    fn a_huge_log_is_read_from_its_end_and_quickly() {
        let t = Temp::new("huge");
        let mut text = "Error: at the start\n".to_string();
        text += &"[1] all is well in this line of the log\n".repeat(300_000);
        text += "Error: at the end\n";
        t.file(r"g\logs\a.log", &text);
        let start = Instant::now();
        assert_eq!(t.look(r"g\g.exe", "g"), ["a.log|Error: at the end|1"]);
        assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
    }

    /// What is found for a real game: set `CAL_EXE` to its exe, `CAL_TITLE` to its name, and
    /// `CAL_FROM` and `CAL_TO` to the seconds since 1970 when it ran.
    #[test]
    #[ignore]
    fn real_logs() {
        let get = |n: &str| std::env::var(n).ok();
        let (Some(exe), Some(from), Some(to)) = (get("CAL_EXE"), get("CAL_FROM"), get("CAL_TO")) else { return };
        let start = Instant::now();
        let found = look(&exe, &get("CAL_TITLE").unwrap_or_default(), from.parse().unwrap(), to.parse().unwrap());
        println!("{exe}: {} in {:?}", found.len(), start.elapsed());
        found.iter().for_each(|e| println!("    {} ({}x) {}", e.file, e.times, e.line));
    }
}
