// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Finds the game, measures it and records it, on its own thread. The window only gets told
//! when there is something new, and capture never waits for it.
use crate::analyse::{SHORTEST, Spotter, size};
use crate::boost::{self, Boost};
use crate::errors;
use crate::font;
use crate::loading;
use crate::pace::Pace;
use crate::model::{HISTORY, LOOKS, Live, LogError, Problem, READINGS};
use crate::name::{self, Name};
use crate::record::{self, Writer};
use crate::sensors::{Programs, Reading, Scan, Sensors, Usage};
use crate::trace::{self, Mark, Present, Refused, Trace};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread::JoinHandle,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
    UI::{Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState}, WindowsAndMessaging::*},
};

/// Posted to the main window when `Capture::news` has something.
pub const NEWS: u32 = WM_APP + 1;

/// Apps that draw steadily but are not games, without the spaces in their file names.
const NOT_GAMES: &str = " applicationframehost brave chrome claude code devenv discord dwm epicgameslauncher explorer \
    firefox mmc mpc-be64 mpc-hc64 mpv msedge msedgewebview2 notepad obs64 opera photoshop potplayermini64 powershell \
    screenclippinghost searchhost shellexperiencehost slack spotify startmenuexperiencehost steam steamwebhelper \
    systemsettings taskmgr teams vivaldi vlc windowsterminal wmplayer zen zoom \
    amazongames amazongamesui battle.net battle.netlauncher curseforge eabackgroundservice eadesktop ealauncher \
    epicwebhelper galaxyclient galaxyclienthelper heroic itch launchbox bigbox leagueclient leagueclientux \
    leagueclientuxrender minecraftlauncher modrinthapp multimc origin originwebhelperservice playnite.desktopapp \
    playnite.fullscreenapp prismlauncher riotclient riotclientservices riotclientux riotclientuxrender \
    rockstargameslauncher socialclubhelper ubisoftconnect uplaywebcore upc vortex xboxpcapp \
    crashhandler crashpad_handler crashreportclient crashreporter crashsender unitycrashhandler32 unitycrashhandler64 \
    lively lively.player.cefsharp livelywpf rainmeter wallpaper32 wallpaper64 wallpaperengine \
    bandicam bdcam camtasia captura fraps gamebar medal nvidiaapp nvidiaoverlay nvidiashare obs32 overwolf \
    overwolfbrowser radeonsoftware screentogif sharex streamlabsdesktop streamlabsobs xsplit.broadcaster xsplit.core \
    kodi microsoft.media.player mpc-be mpc-hc mpvnet plex plexhtpc potplayer potplayer64 potplayermini smplayer stremio \
    video.ui capframex cpuz_x32 cpuz_x64 frameview gpu-z hwinfo32 hwinfo64 hwmonitor msiafterburner rtss vrcompositor vrmonitor \
    chromium iexplore librewolf thorium waterfox signal streamdeck telegram whatsapp ";

/// What the user wants, sent from the window.
#[derive(Clone, Default)]
pub struct Orders {
    pub auto: bool,
    pub sensitivity: u8,
    pub ignored: Vec<String>,
    /// Start or stop recording the current game.
    pub record: Option<bool>,
    pub quit: bool,
}

pub struct News {
    pub live: Live,
    /// The game's window, to place the overlay inside it.
    pub window: isize,
    /// A recording was just completed.
    pub finished: bool,
}

#[derive(Default)]
struct Link {
    orders: Mutex<Orders>,
    wake: Condvar,
    news: Mutex<Option<News>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Capture {
    link: Arc<Link>,
    thread: Option<JoinHandle<()>>,
}

impl Capture {
    pub fn start(folder: PathBuf, orders: Orders, window: HWND) -> Self {
        let link = Arc::new(Link { orders: Mutex::new(orders), ..Default::default() });
        let (own, window) = (link.clone(), window as isize);
        let run = move || Worker::new(&own, folder, window).run();
        let thread = std::thread::Builder::new().stack_size(256 * 1024).spawn(run).ok();
        Self { link, thread }
    }

    pub fn order(&self, new: Orders) {
        let mut orders = lock(&self.link.orders);
        // A click that has not been seen yet must not get lost.
        let record = new.record.or(orders.record);
        *orders = Orders { record, ..new };
    }

    pub fn news(&self) -> Option<News> {
        lock(&self.link.news).take()
    }
}

/// Finishes the recording before the app closes.
impl Drop for Capture {
    fn drop(&mut self) {
        lock(&self.link.orders).quit = true;
        self.link.wake.notify_all();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The window being used.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Front {
    pid: u32,
    window: isize,
    /// Large enough to be a game.
    big: bool,
}

/// Whether the mouse pointer is on screen.
fn pointer() -> bool {
    unsafe {
        let mut info = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..std::mem::zeroed() };
        GetCursorInfo(&mut info) != 0 && info.flags & CURSOR_SHOWING != 0
    }
}

fn front() -> Front {
    unsafe {
        let window = GetForegroundWindow();
        let (mut pid, mut r): (u32, RECT) = std::mem::zeroed();
        GetWindowThreadProcessId(window, &mut pid);
        // Store games live inside a window that belongs to Windows.
        let inner = FindWindowExW(window, std::ptr::null_mut(), windows_sys::core::w!("Windows.UI.Core.CoreWindow"), std::ptr::null());
        if !inner.is_null() {
            GetWindowThreadProcessId(inner, &mut pid);
        }
        GetClientRect(window, &mut r);
        Front { pid, window: window as isize, big: r.right >= 640 && r.bottom >= 360 }
    }
}

/// Whether a window is on screen: not minimised, hidden or on another desktop. Windows "cloaks"
/// the windows of other desktops, and still calls them visible.
pub fn in_view(window: HWND) -> bool {
    let mut cloaked = 0u32;
    unsafe {
        DwmGetWindowAttribute(window, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4);
        IsWindowVisible(window) != 0 && IsIconic(window) == 0 && cloaked == 0
    }
}

/// Whether the program in front has the screen to itself. Despite its name, the answer also
/// covers OpenGL games.
fn exclusive() -> bool {
    let mut state = 0;
    unsafe { SHQueryUserNotificationState(&mut state) == 0 && state == QUNS_RUNNING_D3D_FULL_SCREEN }
}

fn title(window: isize) -> String {
    let mut raw = [0u16; 256];
    let n = unsafe { GetWindowTextW(window as HWND, raw.as_mut_ptr(), raw.len() as i32) };
    String::from_utf16_lossy(&raw[..n.max(0) as usize])
}

pub fn stem(exe: &str) -> &str {
    if exe.to_lowercase().ends_with(".exe") { &exe[..exe.len() - 4] } else { exe }
}

fn is_ignored(exe: &str, ignored: &[String]) -> bool {
    ignored.iter().any(|i| i.eq_ignore_ascii_case(exe))
}

fn is_game(exe: &str, ignored: &[String]) -> bool {
    let name = stem(exe).to_lowercase().replace(' ', "");
    !name.is_empty() && !NOT_GAMES.contains(&format!(" {name} ")) && !is_ignored(exe, ignored)
}

/// Whether the program in front is a game too. A browser that plays a video also draws steadily,
/// and must not end the game. The answer is kept in `passed`, because finding a name takes time.
fn another_game(passed: &mut (u32, usize), pid: u32, orders: &Orders) -> bool {
    let now = (pid, orders.ignored.len());
    if *passed == now {
        return false;
    }
    let game = pid != std::process::id() && Programs::default().name(pid).is_some_and(|exe| is_game(&exe, &orders.ignored));
    let game = game && !name::runs_from_windows(pid);
    if !game {
        *passed = now;
    }
    game
}

/// Which of a program's outputs to time. Stays with `now` while it is still in use, and only
/// falls back to the kernel's own event (0) for programs that never use another.
fn pick_chain(frames: &[Present], pid: u32, now: Option<u64>) -> Option<u64> {
    let mut counts: Vec<(u64, usize)> = vec![];
    for f in frames.iter().filter(|f| f.pid == pid) {
        match counts.iter_mut().find(|c| c.0 == f.chain) {
            Some(c) => c.1 += 1,
            None => counts.push((f.chain, 1)),
        }
    }
    if now.is_some_and(|n| n != 0 && counts.iter().any(|c| c.0 == n)) {
        return now;
    }
    let best = counts.iter().filter(|c| c.0 != 0).max_by_key(|c| c.1);
    best.map(|c| c.0).or(now).or(counts.first().map(|c| c.0))
}

/// Notices when the window being used has drawn steadily for a while.
#[derive(Default)]
struct Finder {
    pid: u32,
    good: u8,
}

impl Finder {
    /// Called about twice a second with the frames since the last call.
    fn look(&mut self, frames: &[Present], front: Front, seconds: f32) -> bool {
        let chain = pick_chain(frames, front.pid, None);
        let n = frames.iter().filter(|f| f.pid == front.pid && Some(f.chain) == chain).count();
        let steady = front.pid != 0 && front.big && n as f32 >= 20.0 * seconds;
        self.good = if !steady { 0 } else if front.pid == self.pid { (self.good + 1).min(LOOKS) } else { 1 };
        self.pid = front.pid;
        self.good >= LOOKS
    }
}

/// Counts of frames by length, in tenths of a millisecond. Gives the lows at any moment
/// without keeping every frame.
struct Lengths {
    counts: Vec<u32>,
    total: u32,
}

impl Lengths {
    fn add(&mut self, ms: f32) {
        let last = self.counts.len() - 1;
        self.counts[((ms * 10.0) as usize).min(last)] += 1;
        self.total += 1;
    }

    /// Average frame rate over the slowest part of the frames.
    fn low(&self, part: f32) -> f32 {
        let want = ((self.total as f32 * part) as u32).max(1);
        let (mut left, mut sum) = (want, 0.0);
        for (i, &n) in self.counts.iter().enumerate().rev() {
            let n = n.min(left);
            sum += n as f32 * (i as f32 + 0.5) / 10.0;
            left -= n;
            if left == 0 {
                break;
            }
        }
        want as f32 * 1000.0 / sum.max(0.1)
    }
}

/// Pauses longer than this are a long load or a frozen window, not a frame.
const BREAK: f64 = 5.0;
/// Tenths of a second in the overlay's graph.
const POINTS: usize = 40;

/// A game that runs for less than this many seconds when it is found was just launched.
const LAUNCHED: f32 = 90.0;

/// Everything measured about the current game. Knows nothing about Windows.
struct Play {
    chain: Option<u64>,
    /// Counter value of the last frame. `None` after a pause.
    last: Option<i64>,
    /// Evens out the bursts that frame generation makes.
    pace: Pace,
    /// Counter steps in a second.
    freq: f64,
    /// Seconds of play so far.
    clock: f64,
    /// Seconds measured so far, which includes the time that other windows were in use.
    seen: f64,
    /// Whether the game was in use at the last look.
    used: bool,
    recent: VecDeque<(f64, f32)>,
    lengths: Lengths,
    spotter: Spotter,
    stutters: u32,
    slow_end: f64,
    /// Slowest frame in each tenth of a second, for the graphs.
    tenths: VecDeque<f32>,
    /// Frames that may still turn out to be loading: when each ended, its milliseconds, and whether
    /// the game always takes as long. They count towards the lows and the stutters once that is known.
    held: VecDeque<(f64, f32, bool)>,
    log: loading::Log,
    loading: bool,
    /// Where the start-up of a launched game ended. Nothing before it counts.
    start: f32,
    /// The game was found a moment ago, and may still be starting up.
    starting: bool,
}

/// Adds a frame to a row of time slots that each hold their slowest frame.
fn slot(list: &mut VecDeque<f32>, most: usize, before: f64, now: f64, width: f64, ms: f32) {
    let steps = (now / width) as u64 - (before / width) as u64;
    for _ in 0..steps.min(most as u64) {
        list.push_back(ms);
        if list.len() > most {
            list.pop_front();
        }
    }
    match list.back_mut() {
        Some(v) => *v = v.max(ms),
        None => list.push_back(ms),
    }
}

impl Play {
    fn new(freq: i64, sensitivity: u8) -> Self {
        Self {
            chain: None,
            last: None,
            pace: Pace::default(),
            freq: freq as f64,
            clock: 0.0,
            seen: 0.0,
            used: true,
            recent: VecDeque::new(),
            lengths: Lengths { counts: vec![0; 2000], total: 0 },
            spotter: Spotter::new(sensitivity),
            stutters: 0,
            slow_end: f64::MIN,
            tenths: VecDeque::new(),
            held: VecDeque::new(),
            log: loading::Log::default(),
            loading: false,
            start: 0.0,
            starting: true,
        }
    }

    /// Takes in new frames and passes each length in microseconds on to `each`. While another window
    /// is in use the frames are only shown, not counted: many games slow down on purpose then.
    fn frames(&mut self, all: &[Present], pid: u32, used: bool, mut each: impl FnMut(u32)) {
        // The frames around a switch are from both sides of it, so they are not counted either.
        let count = used && self.used;
        if used != self.used {
            self.rest(self.used);
            (self.used, self.last, self.loading) = (used, None, false);
        }
        let chain = pick_chain(all, pid, self.chain);
        if chain != self.chain {
            self.rest(count);
            (self.chain, self.last) = (chain, None);
        }
        let mut even = vec![];
        for f in all.iter().filter(|f| f.pid == pid && Some(f.chain) == chain) {
            let Some(last) = self.last else {
                self.last = Some(f.at);
                continue;
            };
            let time = (f.at - last) as f64 / self.freq;
            if time <= 0.0 {
                continue;
            }
            self.last = Some(f.at);
            if time > BREAK {
                self.rest(count);
                if count {
                    self.log.pause();
                }
                continue;
            }
            if count {
                each((time * 1e6).round() as u32);
            }
            self.pace.add(time, |t, usual| even.push((t, usual)));
            even.drain(..).for_each(|e| self.take(e, count));
        }
        if used && !count {
            self.last = None; // So that the first counted frame starts after the switch.
        }
        while self.recent.front().is_some_and(|r| r.0 < self.seen - 1.0) {
            self.recent.pop_front();
        }
    }

    /// Takes in the last burst as it is, because something cut it short.
    fn rest(&mut self, count: bool) {
        let mut even = vec![];
        self.pace.end(|t, usual| even.push((t, usual)));
        even.drain(..).for_each(|e| self.take(e, count));
    }

    fn take(&mut self, (time, usual): (f64, bool), count: bool) {
        if count {
            self.count(time, usual);
        }
        self.show(time);
    }

    /// Adds a frame to the figures and graphs of this moment.
    fn show(&mut self, time: f64) {
        let (before, ms) = (self.seen, time as f32 * 1000.0);
        self.seen += time;
        self.recent.push_back((self.seen, ms));
        slot(&mut self.tenths, HISTORY, before, self.seen, 0.1, ms);
    }

    /// Adds a frame to the figures of the whole game.
    fn count(&mut self, time: f64, usual: bool) {
        self.clock += time;
        self.log.frame(time);
        self.held.push_back((self.clock, time as f32 * 1000.0, usual));
    }

    /// Takes in what the sensors say, and counts the frames that are certainly not loading.
    fn judge(&mut self, now: i64, r: &Reading, scan: Option<&Scan>) {
        let at = (self.clock + self.waiting(now)) as f32;
        let (game, busy) = scan.map_or((None, &[][..]), |s| (s.game.as_ref(), &s.busy[..]));
        self.log.sign(loading::Sign::live(at, r, game, busy));
        let found = self.log.recent(at);
        self.loading = loading::touches(&found.list, at - 0.01, at);
        if found.start > self.start {
            // What was counted so far turns out to be the start-up.
            self.start = found.start;
            self.lengths = Lengths { counts: vec![0; 2000], total: 0 };
            self.spotter.forget();
            (self.stutters, self.slow_end) = (0, f64::MIN);
        }
        // Until a game has shown how it plays, its start-up can look like slow play.
        self.starting &= !self.log.settled();
        if self.starting {
            return;
        }
        let sure = (self.clock - loading::HOLD).min(found.open.map_or(f64::MAX, f64::from));
        while let Some(&(end, ms, usual)) = self.held.front().filter(|h| h.0 <= sure) {
            self.held.pop_front();
            let from = end - f64::from(ms) / 1000.0;
            if loading::touches(&found.list, from as f32, end as f32) {
                continue;
            }
            self.lengths.add(ms);
            if self.spotter.slow(ms) && !usual {
                self.stutters += u32::from(from - self.slow_end > 0.25);
                self.slow_end = end;
            }
        }
    }

    /// The 1% and 0.1% low. Shows the frames so far while none are certain yet.
    fn lows(&self) -> [f32; 2] {
        let low = |l: &Lengths| [l.low(0.01), l.low(0.001)];
        if self.lengths.total > 0 {
            return low(&self.lengths);
        }
        let mut early = Lengths { counts: vec![0; 2000], total: 0 };
        self.held.iter().for_each(|h| early.add(h.1));
        low(&early)
    }

    /// Seconds since the last frame.
    fn waiting(&self, now: i64) -> f64 {
        self.last.map_or(0.0, |l| ((now - l) as f64 / self.freq).clamp(0.0, BREAK))
    }

    fn fill(&self, live: &mut Live, now: i64) {
        let sum: f32 = self.recent.iter().map(|r| r.1).sum();
        let stalled = self.recent.is_empty() || self.waiting(now) > 1.5;
        let frame = if stalled { 0.0 } else { sum / self.recent.len() as f32 };
        let fps = if frame > 0.0 { 1000.0 / frame } else { 0.0 };
        live.values[0] = format!("{fps:.0}");
        [live.values[1], live.values[2]] = self.lows().map(|v| format!("{v:.0}"));
        live.loading = self.loading;
        live.values[3] = format!("{frame:.1} ms");
        live.values[15] = self.stutters.to_string();
        let top = self.spotter.normal().unwrap_or(if frame > 0.0 { frame } else { 16.7 }) * 4.0;
        let recent = self.tenths.iter().skip(self.tenths.len().saturating_sub(POINTS));
        live.graph = recent.map(|v| (v / top).min(1.0)).collect();
        live.history = self.tenths.iter().copied().collect();
        let note = if self.stutters > 0 { format!("last at {}", crate::model::clock(self.slow_end as u32)) } else { String::new() };
        live.rows[4] = ["Stutters".into(), self.stutters.to_string(), note];
    }
}

/// Turns the latest figures into text. A figure the PC does not give stays empty.
fn describe(live: &mut Live, r: &Reading, game: Option<&Usage>, busiest: Option<&Usage>, time: String) {
    let show = |v: f32, places: usize, unit: &str| {
        if v.is_nan() { String::new() } else { format!("{v:.places$}{unit}") }
    };
    let v = &mut live.values;
    v[4] = show(r.gpu, 0, "%");
    v[5] = show(r.gpu_temp, 0, "°");
    v[6] = show(r.gpu_ghz, 2, " GHz");
    v[7] = show(r.gpu_power, 0, "%");
    v[8] = show(r.vram, 1, " GB");
    v[9] = show(r.cpu, 0, "%");
    v[10] = show(r.core, 0, "%");
    v[11] = show(r.cpu_ghz, 1, " GHz");
    v[12] = show(r.ram, 1, " GB");
    v[13] = game.map_or(String::new(), |g| size(g.ram));
    v[14] = show(r.disk, 0, " MB/s");
    v[16] = busiest.map_or("None".into(), |b| stem(&b.name).chars().filter(|&c| font::has(c)).take(16).collect());
    v[17] = time;
    let or = |s: &String| if s.is_empty() { "n/a".into() } else { s.clone() };
    let of = |v: f32| if v.is_nan() { String::new() } else { format!("of {v:.0} GB") };
    live.rows[0] = ["GPU".into(), or(&v[4]), v[5].clone()];
    live.rows[1] = ["CPU".into(), or(&v[9]), v[11].clone()];
    live.rows[2] = ["Video memory".into(), or(&v[8]), of(r.vram_size)];
    live.rows[3] = ["RAM".into(), or(&v[12]), of(r.ram_size)];
}

/// Shows which upscaler and frame generation were found, and from how many frames the others were made.
fn describe_boost(live: &mut Live, b: &boost::Found) {
    let or = |s: &String, loaded: usize| match (s.is_empty(), loaded) {
        (false, _) => s.clone(),
        (true, 0..=1) => "None found".into(),
        _ => "Not sure".to_string(),
    };
    let note = |s: &String, loaded: usize| match (s.is_empty(), loaded) {
        (false, 0..=1) => "loaded by the game".into(),
        (false, _) => "in use".into(),
        (true, 0..=1) => String::new(),
        _ => format!("{loaded} loaded by the game"),
    };
    let fps = live.values[0].parse::<f32>().unwrap_or(0.0);
    let from = match b.times {
        _ if b.paused => "paused by the game".into(),
        _ if b.idle => "adds no frames".into(),
        Some(t) if t > 1.0 && fps > 0.0 => format!("from {:.0} FPS", fps / t),
        Some(_) if !b.before.is_empty() => format!("{} before", b.before),
        Some(_) => String::new(),
        None => note(&b.maker, b.loaded[1]),
    };
    live.rows[5] = ["Upscaling".into(), or(&b.upscaler, b.loaded[0]), note(&b.upscaler, b.loaded[0])];
    live.rows[6] = ["Frame gen".into(), or(&b.maker, b.loaded[1]), from];
    (live.values[19], live.values[20]) = (b.upscaler.clone(), b.maker.clone());
}

/// A recording in progress, with its own clock because it can start in the middle of a game.
struct Tape {
    writer: Writer,
    /// Seconds since 1970.
    began: u64,
    /// Where it started on the clock of `Play`.
    start: f64,
    clock: f64,
    flushed: f64,
    /// Every mix of upscaling and frame generation so far, and how often it was seen.
    boosts: Vec<(boost::Found, u32)>,
    /// The most frames that were made of one.
    burst: u8,
}

impl Tape {
    fn boost(&mut self, now: boost::Found, burst: u8) {
        self.burst = self.burst.max(burst);
        if now.paused {
            return; // A menu is not what the game ran with.
        }
        // The exact number of frames always differs a little.
        let now = boost::Found { times: None, loaded: [0; 2], before: String::new(), ..now };
        match self.boosts.iter_mut().find(|b| b.0 == now) {
            Some(b) => b.1 += 1,
            None => self.boosts.push((now, 1)),
        }
    }
}

struct Game {
    pid: u32,
    window: isize,
    exe: String,
    name: Name,
    play: Play,
    boost: Boost,
    sensors: Sensors,
    programs: Programs,
    reading: Reading,
    scan: Option<Scan>,
    visible: bool,
    /// As it was while the game was last in front, because switching away ends it.
    exclusive: bool,
    tape: Option<Tape>,
    turn: u32,
}

impl Game {
    /// Ends the recording, if there is one, and notes in it where the game was loading. By now
    /// all of it can be judged with hindsight. Returns whether there is something to show.
    fn close(&mut self) -> bool {
        let Some(t) = self.tape.take() else { return false };
        let loading = self.play.log.all(t.start as f32, (t.start + t.clock) as f32);
        let began = t.began;
        finish(t, &loading, || errors::look(&self.name.path, &self.name.name, began, record::now()))
    }
}

/// The app being watched before it counts as found.
struct Found {
    pid: u32,
    window: isize,
    exe: String,
    /// The window title that the name was made with.
    title: String,
    name: Name,
}

struct Worker<'a> {
    link: &'a Link,
    folder: PathBuf,
    window: isize,
    freq: i64,
    finder: Finder,
    found: Option<Found>,
    /// What the window last heard about `found`: the looks done, and whether it was in front.
    told: Option<(u8, bool)>,
    game: Option<Game>,
    finished: bool,
    /// The app in front that is not a game, and how many apps were ignored at the time.
    passed: (u32, usize),
    skipped: String,
}

impl<'a> Worker<'a> {
    fn new(link: &'a Link, folder: PathBuf, window: isize) -> Self {
        Self { link, folder, window, freq: trace::frequency(), finder: Finder::default(), found: None, told: None, game: None, finished: false, passed: (0, 0), skipped: String::new() }
    }

    /// Waits, and returns the orders, or `None` when the app is closing.
    fn wait(&self, time: Duration) -> Option<Orders> {
        let orders = lock(&self.link.orders);
        let mut orders =
            self.link.wake.wait_timeout_while(orders, time, |o| !o.quit).unwrap_or_else(|e| e.into_inner()).0;
        (!orders.quit).then(|| {
            let now = orders.clone();
            orders.record = None;
            now
        })
    }

    fn tell(&mut self, mut live: Live) {
        if live.game.is_empty() {
            live.skipped = self.skipped.clone();
        }
        let window = self.game.as_ref().map_or(0, |g| g.window);
        let mut news = lock(&self.link.news);
        // The window may not have read the last one yet.
        let finished = std::mem::take(&mut self.finished) || news.as_ref().is_some_and(|n| n.finished);
        *news = Some(News { live, window, finished });
        drop(news);
        unsafe { PostMessageW(self.window as HWND, NEWS, 0, 0) };
    }

    fn run(mut self) {
        let mut trace = Trace::start();
        let (mut frames, mut marks): (Vec<Present>, Vec<Mark>) = (vec![], vec![]);
        let mut looked = trace::counter();
        loop {
            let running = match &trace {
                Ok(t) => t,
                Err(why) => {
                    let problem = match *why {
                        Refused::NeedsAdmin => Problem::NeedsAdmin,
                        Refused::Other(e) => Problem::Failed(e),
                    };
                    self.end();
                    self.tell(Live { problem: Some(problem), ..Default::default() });
                    while self.wait(Duration::from_secs(3600)).is_some() {}
                    return;
                }
            };
            let time = if self.game.is_some() { 250 } else { 500 };
            let Some(orders) = self.wait(Duration::from_millis(time)) else { break };
            let alive = running.take(&mut frames, &mut marks);
            let now = trace::counter();
            if self.game.is_some() {
                self.step(&frames, &marks, now, &orders);
            } else {
                let seconds = (now - looked) as f32 / self.freq as f32;
                self.search(&frames, seconds, &orders);
            }
            looked = now;
            if !alive {
                // Another program stopped the trace, so start it again.
                drop(trace);
                trace = Trace::start();
            }
        }
        self.end();
    }

    /// Tells the window how far attaching has come, if that changed. `None` gives up.
    fn attaching(&mut self, now: Option<(u8, bool)>) {
        if self.told == now {
            return;
        }
        self.told = now;
        let mut live = Live::default();
        match (now, &self.found) {
            (Some((looks, front)), Some(f)) => (live.attaching, live.looks, live.front) = (f.name.name.clone(), looks, front),
            _ => self.found = None,
        }
        self.tell(live);
    }

    fn search(&mut self, frames: &[Present], seconds: f32, orders: &Orders) {
        let front = front();
        if front.pid == std::process::id() {
            // Looking at this app only pauses it, unless the game was closed meanwhile.
            let open = self.found.as_ref().is_some_and(|f| unsafe { IsWindow(f.window as HWND) } != 0);
            return self.attaching(open.then_some((self.finder.good, false)));
        }
        let ready = self.finder.look(frames, front, seconds);
        // Finding the name takes time, so an app that was passed over is not looked up again.
        let now = (front.pid, orders.ignored.len());
        if self.finder.good == 0 || self.passed == now {
            return self.attaching(None);
        }
        if self.found.as_ref().is_none_or(|f| f.pid != front.pid) {
            let Some(exe) = Programs::default().name(front.pid) else { return self.attaching(None) };
            if !is_game(&exe, &orders.ignored) {
                self.passed = now;
                self.attaching(None);
                if is_ignored(&exe, &orders.ignored) && self.skipped != exe {
                    self.skipped = exe;
                    self.tell(Live::default());
                }
                return;
            }
            let title = title(front.window);
            let name = name::resolve(front.pid, &title, &exe);
            if name::in_windows(&name.path) {
                self.passed = now;
                return self.attaching(None);
            }
            self.passed = (0, 0);
            self.skipped.clear();
            self.told = None;
            self.found = Some(Found { pid: front.pid, window: front.window, title, name, exe });
        }
        self.attaching(Some((self.finder.good, true)));
        if !ready {
            return;
        }
        let Some(Found { exe, title: before, mut name, .. }) = self.found.take() else { return };
        // Many games open with a different title. A launcher's name does not depend on it.
        let title = if name.sure() { before.clone() } else { title(front.window) };
        if title != before {
            name = name::resolve(front.pid, &title, &exe);
        }
        self.told = None;
        let mut sensors = Sensors::new();
        let mut programs = Programs::default();
        let mut play = Play::new(self.freq, orders.sensitivity);
        play.log.launched = programs.age(front.pid).is_some_and(|a| a < LAUNCHED);
        let mut game = Game {
            pid: front.pid,
            window: front.window,
            boost: Boost::new(&name.path),
            name,
            exe,
            play,
            reading: sensors.read(),
            sensors,
            programs,
            scan: None,
            visible: true,
            exclusive: false,
            tape: None,
            turn: 0,
        };
        if orders.auto {
            game.tape = tape(&self.folder, &game.name.name);
        }
        self.finder = Finder::default();
        self.game = Some(game);
    }

    fn step(&mut self, frames: &[Present], marks: &[Mark], now: i64, orders: &Orders) {
        let Some(g) = &mut self.game else { return };
        let front = front();
        let active = front.pid == g.pid;
        g.turn += 1;
        if active {
            g.window = front.window;
        }
        g.visible = in_view(g.window as HWND);
        if active || g.visible {
            let Game { play, tape, boost, .. } = g;
            play.pace.set(boost.burst());
            play.frames(frames, g.pid, active, |micros| {
                if let Some(t) = tape {
                    t.clock += f64::from(micros) / 1e6;
                    t.writer.encoder.frame(micros);
                }
            });
            let shown = frames.iter().filter(|f| f.pid == g.pid && Some(f.chain) == g.play.chain).count();
            g.boost.count(g.pid, shown, marks, pointer());
            g.reading = g.sensors.read();
        } else {
            g.boost.pause();
            g.play.last = None; // Nothing is measured while the game is out of view.
        }
        let at = |t: &Tape| (t.clock + g.play.waiting(now)) as f32;
        if let Some(t) = g.tape.as_mut().filter(|_| active) {
            t.writer.encoder.sample(at(t), &g.reading);
        }
        // Twice a second, because what a program did after the last look is lost when it closes.
        if g.turn % 2 == 1 {
            let scan = g.programs.scan(g.pid);
            let closed = scan.game.is_none();
            if let (Some(t), Some(game), true) = (&mut g.tape, &scan.game, active) {
                t.writer.encoder.look(at(t), game.ram, &scan.busy);
            }
            g.scan = Some(scan);
            g.boost.look(g.pid);
            g.boost.watch(g.pid, active && !g.play.loading);
            #[cfg(feature = "boost-log")]
            {
                use std::io::Write;
                let file = self.folder.parent().unwrap_or(&self.folder).join("boost-log.txt");
                if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(file) {
                    let mut chains = std::collections::BTreeMap::new();
                    frames.iter().filter(|f| f.pid == g.pid).for_each(|f| *chains.entry(f.chain).or_insert(0) += 1);
                    let time = record::time_of_day(&record::local(record::now()));
                    let _ = writeln!(
                        f, "{time} {} {} front {active} loading {} chain {:?} of {chains:?} | {} | said {:?}",
                        record::now(), g.pid, g.play.loading, g.play.chain, g.boost.log(), crate::trace::said::take()
                    );
                }
            }
            if let Some(t) = g.tape.as_mut().filter(|_| active && !g.play.loading) {
                t.boost(g.boost.found(), g.boost.steady());
            }
            // A different game may have been started while this one is still open.
            let other = !active && self.finder.look(frames, front, 0.25) && another_game(&mut self.passed, front.pid, orders);
            let ignored = !is_game(&g.exe, &orders.ignored);
            if closed || other || ignored {
                if ignored {
                    self.skipped = g.exe.clone();
                }
                self.end();
                self.tell(Live::default());
                return;
            }
        }
        if active {
            g.play.judge(now, &g.reading, g.scan.as_ref());
        }
        match orders.record {
            Some(true) if g.tape.is_none() => {
                g.tape = tape(&self.folder, &g.name.name).map(|t| Tape { start: g.play.clock, ..t });
            }
            Some(false) => self.finished |= g.close(),
            _ => {}
        }
        let mut broken = false;
        if let Some(t) = g.tape.as_mut().filter(|t| t.clock - t.flushed >= 10.0) {
            t.flushed = t.clock;
            broken = t.writer.flush().is_err();
        }
        if broken {
            self.finished |= g.close(); // The disk is full. Keep what was saved.
        }
        if g.turn.is_multiple_of(2) {
            if active {
                g.exclusive = exclusive();
            }
            let live = self.live(active, now);
            self.tell(live);
        }
    }

    fn live(&self, front: bool, now: i64) -> Live {
        let Some(g) = &self.game else { return Live::default() };
        let mut live = Live {
            game: g.name.name.clone(),
            origin: g.name.origin(&g.exe),
            exe: g.exe.clone(),
            path: g.name.path.clone(),
            front,
            visible: g.visible,
            guard: g.scan.as_ref().and_then(|s| s.guard),
            exclusive: g.exclusive,
            recording: g.tape.is_some(),
            seconds: g.tape.as_ref().map_or(0, |t| t.clock as u32),
            ..Default::default()
        };
        debug_assert_eq!(live.values.len(), READINGS);
        let scan = g.scan.as_ref();
        let time = record::time_of_day(&record::local(record::now()));
        describe(&mut live, &g.reading, scan.and_then(|s| s.game.as_ref()), scan.and_then(|s| s.busy.first()), time);
        g.play.fill(&mut live, now);
        describe_boost(&mut live, &g.boost.found());
        live
    }

    fn end(&mut self) {
        if let Some(mut g) = self.game.take() {
            self.finished |= g.close();
        }
    }
}

fn tape(folder: &Path, name: &str) -> Option<Tape> {
    let mut start = record::now();
    // Two recordings can begin in the same second.
    let writer = (0..5).find_map(|_| {
        let w = Writer::new(folder, name, start).ok();
        start += 1;
        w
    })?;
    Some(Tape { writer, began: record::now(), start: 0.0, clock: 0.0, flushed: 0.0, boosts: vec![], burst: 0 })
}

/// A recording longer than this is always kept, in case it was taken for loading by mistake.
const KEEP: f32 = 120.0;

/// Returns whether there is a recording worth showing. A game that was closed while it was still
/// loading is as little worth a report as one that ran for a few seconds.
fn finish(mut t: Tape, loading: &[(f32, f32)], look: impl FnOnce() -> Vec<LogError>) -> bool {
    let all = t.clock as f32;
    if all < KEEP && all - loading::length(loading) < SHORTEST {
        t.writer.discard();
        return false;
    }
    t.writer.encoder.loading(loading);
    if let Some((most, _)) = t.boosts.iter().max_by_key(|b| b.1) {
        t.writer.encoder.boost(&most.upscaler, &most.maker);
    }
    // Everything else is safe on disk before this, as it reads files of others.
    let _ = t.writer.flush();
    t.writer.encoder.errors(&look());
    if t.burst > 1 {
        t.writer.encoder.burst(t.burst);
    }
    // When this fails the earlier parts are still on disk.
    let _ = t.writer.flush();
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(pid: u32, chain: u64, from: i64, step: i64, count: i64) -> Vec<Present> {
        (0..count).map(|i| Present { pid, chain, at: from + i * step }).collect()
    }

    #[test]
    fn a_game_is_found_after_four_steady_looks() {
        let front = Front { pid: 7, window: 1, big: true };
        let mut f = Finder::default();
        let good = [run(7, 5, 0, 1, 60), run(9, 1, 0, 1, 500)].concat();
        assert_eq!([0; 4].map(|_| f.look(&good, front, 0.5)), [false, false, false, true]);
        assert!(!f.look(&run(7, 5, 0, 1, 5), front, 1.0), "an app that rarely draws is not a game");
        assert_eq!([0; 5].map(|_| f.look(&good, Front { big: false, ..front }, 0.5)), [false; 5]);
        (1..LOOKS).for_each(|_| assert!(!f.look(&good, front, 0.5)));
        assert!(!f.look(&run(9, 1, 0, 1, 60), Front { pid: 9, ..front }, 1.0), "switching windows starts again");
        assert!(!Finder::default().look(&good, Front::default(), 1.0));
    }

    #[test]
    fn known_apps_and_ignored_apps_are_not_games() {
        let ignored = ["My App.exe".to_string()];
        for name in ["chrome.exe", "Discord.exe", "EXPLORER.EXE", "my app.exe", "", ".exe", "EADesktop.exe", "Riot Client.exe", "wallpaper64.exe"] {
            assert!(!is_game(name, &ignored), "{name}");
        }
        for name in ["eldenring.exe", "cod.exe", "Game", "chromehounds.exe", "client.exe", "Launcher.exe"] {
            assert!(is_game(name, &ignored), "{name}");
        }
    }

    #[test]
    fn the_right_output_is_timed() {
        let mixed = [run(7, 0, 0, 1, 90), run(7, 5, 0, 1, 60), run(7, 6, 0, 1, 10), run(8, 9, 0, 1, 99)].concat();
        assert_eq!(pick_chain(&mixed, 7, None), Some(5));
        assert_eq!(pick_chain(&mixed, 7, Some(6)), Some(6), "stays with the output in use");
        assert_eq!(pick_chain(&mixed, 7, Some(0)), Some(5), "a better source replaces the kernel's");
        assert_eq!(pick_chain(&run(7, 0, 0, 1, 9), 7, None), Some(0), "Vulkan and OpenGL");
        assert_eq!(pick_chain(&run(7, 0, 0, 1, 9), 7, Some(5)), Some(5), "both kinds never mix");
        assert_eq!(pick_chain(&[], 7, None), None);
    }

    /// The counter runs at 10 MHz here, so 69,444 steps is a frame at 144 FPS.
    const FREQ: i64 = 10_000_000;

    #[test]
    fn frames_are_timed_and_pauses_left_out() {
        let mut p = Play::new(FREQ, 1);
        let mut got = vec![];
        let second = |from: i64| run(7, 5, from, 69_444, 144);
        for s in 0..10 {
            p.frames(&second(s * 144 * 69_444), 7, true, |m| got.push(m));
        }
        assert_eq!((got.len(), got[0]), (1439, 6944));
        p.last = None;
        p.frames(&second(FREQ * 600), 7, true, |m| got.push(m));
        assert!(got.iter().all(|&m| m < 7000), "time in another window is not a slow frame");
        p.frames(&second(FREQ * 700), 7, true, |m| got.push(m));
        assert!(got.iter().all(|&m| m < 7000), "nor is a long load");
        let end = p.last.unwrap();
        p.frames(&[Present { pid: 7, chain: 5, at: end + FREQ / 10 }], 7, true, |m| got.push(m));
        assert_eq!(got.last(), Some(&100_000));

        let mut live = Live::default();
        p.fill(&mut live, end + FREQ / 10);
        let fps: f32 = live.values[0].parse().unwrap();
        assert!((125.0..=140.0).contains(&fps), "{fps}");
        assert_eq!((live.history.last(), live.graph.len()), (Some(&100.0), POINTS));
        assert!((110..=HISTORY).contains(&live.history.len()), "{}", live.history.len());
        p.fill(&mut live, end + FREQ * 4);
        assert_eq!(live.values[0], "0", "a frozen game shows no frames");
    }

    #[test]
    fn time_in_other_windows_is_shown_but_never_counted() {
        let mut p = Play::new(FREQ, 1);
        let (mut got, mut at) = (0, 0);
        let mut go = |p: &mut Play, step: i64, used: bool| {
            // A quarter of a second.
            let count = FREQ / 4 / step;
            p.frames(&run(7, 5, at, step, count), 7, used, |_| got += 1);
            at += count * step;
            got
        };
        let fps = |p: &Play| {
            let mut live = Live::default();
            p.fill(&mut live, p.last.unwrap_or_default());
            live.values[0].parse::<f32>().unwrap()
        };
        (0..20).for_each(|_| _ = go(&mut p, 69_444, true));
        let (before, clock) = (go(&mut p, 69_444, true), p.clock);
        // Many games drop to a low rate when another window is in use.
        (0..20).for_each(|_| _ = go(&mut p, 500_000, false));
        assert!((19.0..=21.0).contains(&fps(&p)), "the overlay still shows the rate: {}", fps(&p));
        // The first look after coming back still holds slow frames from before.
        assert_eq!(go(&mut p, 500_000, true), before);
        assert_eq!((p.held.len(), p.clock), (before, clock));
        assert!(go(&mut p, 69_444, true) > before, "and then it counts again");
        assert!(p.held.iter().all(|h| h.1 < 7.0), "none of the slow ones can become a stutter");
    }

    #[test]
    fn a_slow_frame_counts_once_it_is_certainly_play() {
        let (mut p, mut live, mut at) = (Play::new(FREQ, 1), Live::default(), 0);
        let mut quarter = |p: &mut Play, first: i64| {
            p.frames(&run(7, 5, at + first, 69_444, 36), 7, true, |_| ());
            at = p.last.unwrap() + 69_444 - first.min(0);
            p.judge(p.last.unwrap(), &record::tests::reading(), None);
        };
        (0..40).for_each(|_| quarter(&mut p, 0));
        for i in 1..=12 {
            quarter(&mut p, if i == 1 { FREQ / 10 } else { 0 });
            assert_eq!(p.stutters, u32::from(i > 8), "{i} quarters of a second after it");
        }
        p.fill(&mut live, p.last.unwrap());
        assert_eq!((&live.rows[4][1..], live.loading), (&["1".to_string(), "last at 0:10".to_string()][..], false));
    }

    #[test]
    fn bursts_of_generated_frames_are_no_stutters() {
        let burst = |p: &mut Play, from: i64| {
            // 4x at 240 FPS: three frames a millisecond apart, and the next after the rest.
            let frames = (0..60).map(|i| Present { pid: 7, chain: 5, at: from + i / 4 * 166_667 + i % 4 * 10_000 });
            p.frames(&frames.collect::<Vec<_>>(), 7, true, |_| ());
            p.judge(p.last.unwrap(), &record::tests::reading(), None);
        };
        let play = |most: usize| {
            let mut p = Play::new(FREQ, 1);
            p.pace.set(most);
            (0..80).for_each(|i| burst(&mut p, i * 15 * 166_667));
            (p.stutters > 0, p.lows()[0])
        };
        let (stutters, low) = play(4);
        let (seeming, lower) = play(1);
        assert!(seeming && !stutters && low > lower * 2.0, "{low} {lower}");
    }

    #[test]
    fn a_launch_takes_its_stutters_back() {
        let mut p = Play::new(FREQ, 1);
        p.log.launched = true;
        let mut at = 0;
        let mut quarter = |p: &mut Play, step: i64, gpu: f32, disk: f32| {
            p.frames(&run(7, 5, at, step, FREQ / 4 / step), 7, true, |_| ());
            at += FREQ / 4 / step * step;
            let r = Reading { gpu, disk, cpu: if disk > 50.0 { 80.0 } else { 20.0 }, ..record::tests::reading() };
            p.judge(at, &r, None);
        };
        for i in 0..40 {
            quarter(&mut p, if i == 30 { FREQ / 8 } else { 69_444 }, 95.0, 1.0);
        }
        assert_eq!(p.stutters, 1, "a logo screen that stuttered");
        (0..24).for_each(|_| quarter(&mut p, FREQ / 8, 3.0, 400.0));
        (0..24).for_each(|_| quarter(&mut p, 69_444, 95.0, 1.0));
        assert_eq!(p.stutters, 0, "it loaded, so that was the start-up");
        assert!(p.lows()[0] > 100.0, "{:?}", p.lows());
        quarter(&mut p, FREQ / 8, 95.0, 1.0);
        (0..16).for_each(|_| quarter(&mut p, 69_444, 95.0, 1.0));
        assert_eq!(p.stutters, 1, "and play counts as always");
    }

    /// Plays the made-up games of `loading` as the capture thread would see them.
    #[test]
    fn live_play_agrees_with_the_report_and_takes_nothing_back() {
        for g in [30.0, 60.0, 144.0].into_iter().flat_map(loading::tests::games) {
            let made = g.make();
            let mut frames = vec![Present { pid: 7, chain: 5, at: 0 }];
            for &f in &made.rec.frames {
                frames.push(Present { pid: 7, chain: 5, at: frames.last().unwrap().at + i64::from(f) * 10 });
            }
            let (mut p, mut live, mut shown, mut said) = (Play::new(FREQ, 1), Live::default(), 0, 0);
            let mut scan = Scan { busy: vec![], game: None, guard: None };
            let mut looks = made.rec.looks.iter();
            for (i, ((at, r), own)) in made.rec.samples.iter().zip(&made.own).enumerate() {
                let now = (f64::from(*at) * FREQ as f64) as i64;
                let n = frames.partition_point(|f| f.at <= now);
                p.frames(&frames.drain(..n).collect::<Vec<_>>(), 7, true, |_| ());
                // Programs are only looked at every second time.
                if i % 2 == 1 {
                    let busy = looks.next().unwrap().apps.iter().map(|a| Usage { cpu: a.cpu, io: a.io, ..own.clone() });
                    scan = Scan { busy: busy.collect(), game: Some(own.clone()), guard: None };
                }
                p.judge(now, r, Some(&scan));
                p.fill(&mut live, now);
                assert!(p.stutters >= shown);
                shown = p.stutters;
                said += u32::from(live.loading);
            }
            let list = p.log.all(0.0, g.seconds);
            assert_eq!(g.hidden(&list), 0, "{} at {}: {list:?}", g.name, g.fps);
            assert_eq!(!list.is_empty(), g.loads(), "{} at {}", g.name, g.fps);
            // There is no usual play to compare a start-up with until it is over. Its stutters still wait.
            assert!(said > 0 || !g.loads() || g.name.contains("start-up"), "{} at {}", g.name, g.fps);
            assert!(said == 0 || g.loads(), "{} at {}", g.name, g.fps);
            let report = crate::analyse::analyse(&record::Recording { loading: Some(list), ..made.rec }, "", 1);
            assert_eq!(shown as usize, report.stutters.len(), "{} at {}", g.name, g.fps);
            let [low, _] = p.lows();
            // `Lengths` counts no frame as longer than 200 ms, so only shorter stutters give the same low.
            let short = report.stutters.iter().all(|s| s.ms < 200);
            assert!(!short || (low - report.low as f32).abs() <= 2.0, "{} at {}: {low} {}", g.name, g.fps, report.low);
        }
    }

    #[test]
    fn live_lows_match_the_report() {
        let mut l = Lengths { counts: vec![0; 2000], total: 0 };
        (0..990).for_each(|_| l.add(10.0));
        (0..10).for_each(|_| l.add(50.0));
        assert_eq!([l.low(0.01).round(), l.low(0.001).round()], [20.0, 20.0]);
        l.add(9999.0);
        assert!(l.low(0.001) > 0.0);
    }

    #[test]
    fn missing_readings_stay_empty() {
        let mut r = record::tests::reading();
        (r.gpu_temp, r.vram, r.vram_size) = (f32::NAN, f32::NAN, f32::NAN);
        let mut live = Live::default();
        describe(&mut live, &r, None, None, "8:14 pm".into());
        assert_eq!([&live.values[4], &live.values[5], &live.values[8], &live.values[13]], ["95%", "", "", ""]);
        assert_eq!(live.rows[2], ["Video memory", "n/a", ""]);
    }

    #[test]
    fn upscaling_and_frame_generation_are_shown_and_recorded() {
        let found = |up: &str, maker: &str, times| boost::Found { upscaler: up.into(), maker: maker.into(), times, loaded: [1; 2], ..Default::default() };
        let mut live = Live::default();
        live.values[0] = "144".into();
        describe_boost(&mut live, &found("DLSS", "DLSS 2x", Some(2.0)));
        assert_eq!(live.rows[5], ["Upscaling", "DLSS", "loaded by the game"]);
        assert_eq!(live.rows[6], ["Frame gen", "DLSS 2x", "from 72 FPS"]);
        assert_eq!(live.values[19..], ["DLSS", "DLSS 2x"]);
        describe_boost(&mut live, &found("", "Off", Some(1.0)));
        assert_eq!((&live.rows[5][1..], &live.rows[6][1..]), (&["None found".into(), String::new()][..], &["Off".into(), String::new()][..]));
        describe_boost(&mut live, &boost::Found { before: "DLSS 4x".into(), ..found("", "Off", Some(1.0)) });
        assert_eq!(live.rows[6][1..], ["Off", "DLSS 4x before"]);
        describe_boost(&mut live, &boost::Found { idle: true, ..found("", "DLSS 1x", Some(1.0)) });
        assert_eq!(live.rows[6][1..], ["DLSS 1x", "adds no frames"]);
        describe_boost(&mut live, &boost::Found { paused: true, ..found("DLSS", "DLSS 2x", None) });
        assert_eq!((&live.rows[6][1..], &live.values[20]), (&["DLSS 2x", "paused by the game"].map(String::from)[..], &"DLSS 2x".to_string()));
        describe_boost(&mut live, &found("", "DLSS", None));
        assert_eq!(live.rows[6][1..], ["DLSS", "loaded by the game"]);
        let several = |up: &str, maker: &str, times| boost::Found { loaded: [3, 2], ..found(up, maker, times) };
        describe_boost(&mut live, &several("DLSS", "XeSS 2x", Some(2.0)));
        assert_eq!((&live.rows[5][1..], &live.rows[6][1..]), (&["DLSS", "in use"].map(String::from)[..], &["XeSS 2x", "from 72 FPS"].map(String::from)[..]));
        describe_boost(&mut live, &several("", "", None));
        assert_eq!(live.rows[5][1..], ["Not sure", "3 loaded by the game"]);
        assert_eq!(live.rows[6][1..], ["Not sure", "2 loaded by the game"]);
        assert_eq!(live.values[19..], ["", ""], "the overlay only shows what is known");

        let f = std::env::temp_dir().join(format!("cal-perfdiag-test-{}-boost", std::process::id()));
        let _ = std::fs::remove_dir_all(&f);
        let mut t = Tape { clock: 300.0, ..tape(&f, "A").unwrap() };
        for (maker, times) in [("Off", 1.0), ("DLSS 2x", 2.0), ("DLSS 2x", 2.1)] {
            t.boost(found("DLSS", maker, Some(times)), times.round() as u8);
        }
        (0..9).for_each(|_| t.boost(boost::Found { paused: true, ..found("DLSS", "FSR 3x", None) }, 2));
        let error = LogError { file: "a.log".into(), line: "Error: a".into(), times: 1 };
        assert!(finish(t, &[], || vec![error.clone()]));
        let rec = record::decode(&std::fs::read(&record::list(&f, 1)[0].path).unwrap()).unwrap();
        assert_eq!(rec.errors, Some(vec![error]));
        assert_eq!(rec.boost, ["DLSS", "DLSS 2x"], "what it ran with most of the time");
        assert_eq!(rec.burst, 2);
        std::fs::remove_dir_all(&f).unwrap();
    }

    #[test]
    fn short_recordings_are_thrown_away() {
        let f = std::env::temp_dir().join(format!("cal-perfdiag-test-{}-tape", std::process::id()));
        let _ = std::fs::remove_dir_all(&f);
        assert!(!finish(tape(&f, "A").unwrap(), &[], || panic!("nobody will read it")));
        let load = Tape { clock: 60.0, ..tape(&f, "A").unwrap() };
        assert!(!finish(load, &[(0.0, 45.0)], Vec::new), "closed while it was still loading");
        let long = Tape { clock: 300.0, ..tape(&f, "A").unwrap() };
        assert!(finish(long, &[(0.0, 290.0)], Vec::new), "minutes of play are never thrown away");
        std::fs::remove_dir_all(&f).unwrap();
        assert_eq!(record::list(&f, 9).len(), 0);
        let mut long = [tape(&f, "B").unwrap(), tape(&f, "C").unwrap()];
        long.iter_mut().for_each(|t| t.clock = 60.0);
        assert!(long.into_iter().all(|t| finish(t, &[(5.0, 15.0)], Vec::new)));
        assert_eq!(record::list(&f, 9).len(), 2, "two in the same second are both kept");
        std::fs::remove_dir_all(&f).unwrap();
    }

    /// Without admin rights the app must hear why, and closing must not hang.
    #[test]
    fn the_thread_reports_and_stops() {
        let c = Capture::start(std::env::temp_dir(), Orders::default(), std::ptr::null_mut());
        std::thread::sleep(Duration::from_millis(300));
        if let Some(news) = c.news() {
            assert_eq!(news.live.problem, Some(Problem::NeedsAdmin));
        }
    }
}
