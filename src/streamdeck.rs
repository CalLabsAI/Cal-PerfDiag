// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Draws the icons of the Stream Deck plugin, checks that its files belong together, and tries the
//! real plugin against the real window procedure and a stand-in for the Stream Deck software.
#![allow(dead_code)] // The plugin uses the rest.
#[path = "../streamdeck/src/perfdiag.rs"]
pub mod perfdiag;
#[path = "../streamdeck/src/ws.rs"]
mod ws;

use crate::app::{App, Options};
use crate::json;
use crate::model::{GRAPH, READING, READINGS, sample};
use crate::paint::{Canvas, LOGO, Rect};
use crate::shared::Command;
use crate::win::testing;
use json::Json;
use std::collections::BTreeMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;
use std::process::{Child, Command as Program};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows_sys::Win32::System::WindowsProgramming::QueryProcessCycleTime;

const PLUGIN: &str = "com.callabsai.perfdiag";

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("streamdeck").join(format!("{PLUGIN}.sdPlugin"))
}

/// Seven rows of seven dots for each action.
const ICONS: [(&str, [&str; 7]); 4] = [
    ("reading", ["......#", "......#", "...#..#", "...#..#", "#..#..#", "#..#..#", "#..#..#"]),
    ("overlay", ["#######", "#.....#", "#.##..#", "#.....#", "#.....#", "#.....#", "#######"]),
    ("preset", ["#..#...", ".#..#..", "..#..#.", "...#..#", "..#..#.", ".#..#..", "#..#..."]),
    ("record", ["..###..", ".#...#.", "#..#..#", "#.###.#", "#..#..#", ".#...#.", "..###.."]),
];

/// The lit dots of the app's icon, with 0 in the middle and a distance of 1.
fn logo() -> Vec<(f32, f32)> {
    let rows = LOGO.iter().enumerate();
    rows.flat_map(|(y, r)| (0..13).filter(move |x| r >> x & 1 == 1).map(move |x| (x as f32 - 6.0, y as f32 - 3.5))).collect()
}

fn dots(rows: &[&str; 7]) -> Vec<(f32, f32)> {
    let one = |(y, row): (usize, &&str)| -> Vec<(f32, f32)> {
        row.bytes().enumerate().filter(|c| c.1 == b'#').map(|(x, _)| (x as f32 - 3.0, y as f32 - 3.0)).collect()
    };
    rows.iter().enumerate().flat_map(one).collect()
}

/// An icon of dots with this distance between them. White on nothing for lists, on the app's dark
/// background for keys.
fn svg(size: f32, step: f32, dots: &[(f32, f32)], key: bool) -> String {
    let mut s = String::from("<!-- Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty. -->\n<!-- SPDX-License-Identifier: MIT -->\n");
    s += &format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 {size} {size}">"#);
    if key {
        s += &format!(r##"<rect width="{size}" height="{size}" fill="#151617"/>"##);
    }
    s += &format!(r##"<g fill="{}">"##, if key { "#f4f4f4" } else { "#ffffff" });
    for (x, y) in dots {
        s += &format!(r#"<circle cx="{:.2}" cy="{:.2}" r="{:.2}"/>"#, size / 2.0 + x * step, size / 2.0 + y * step, step * 0.45);
    }
    s + "</g></svg>\n"
}

/// The app's icon, as `build.rs` draws it for the exe.
fn picture(size: i32) -> Vec<u8> {
    let mut c = Canvas::new(size, size, size as f32 / 64.0, None);
    c.round(Rect::new(0.0, 0.0, 64.0, 64.0), 12.0, 0x181818, 255);
    for y in 0..13 {
        for x in 0..13 {
            let corner = (x == 0 || x == 12) && (y == 0 || y == 12);
            if !corner && !(2..10).contains(&y) {
                c.circle(32.0 + (x as f32 - 6.0) * 4.5, 32.0 + (y as f32 - 6.0) * 4.5, 0.783, 0x282828);
            }
        }
    }
    logo().into_iter().for_each(|(x, y)| c.circle(32.0 + x * 4.5, 32.0 + y * 4.5, 2.147, 0xf4f4f4));
    // PNG keeps colours apart from how see-through they are. The canvas has them multiplied.
    let part = |p: u32, shift: u32| ((p >> shift & 255) * 255).checked_div(p >> 24).unwrap_or(0).min(255) as u8;
    c.px.iter().flat_map(|&p| [part(p, 16), part(p, 8), part(p, 0), (p >> 24) as u8]).collect()
}

/// The names and contents of all drawn icons that are text.
fn drawings() -> Vec<(String, String)> {
    let logo = logo();
    let mut all = vec![
        ("category".into(), svg(28.0, 2.1, &logo, false)),
        ("open".into(), svg(20.0, 1.5, &logo, false)),
        ("open-key".into(), svg(144.0, 9.0, &logo, true)),
    ];
    for (name, rows) in ICONS {
        all.push((name.into(), svg(20.0, 2.7, &dots(&rows), false)));
        all.push((format!("{name}-key"), svg(144.0, 11.0, &dots(&rows), true)));
    }
    all
}

const SIZES: [(&str, i32); 2] = [("plugin.png", 256), ("plugin@2x.png", 512)];

#[test]
#[ignore = "draws the icons of the plugin again"]
fn deck_icons() {
    let folder = folder().join("images");
    std::fs::create_dir_all(&folder).unwrap();
    for (name, text) in drawings() {
        std::fs::write(folder.join(name + ".svg"), text).unwrap();
    }
    for (name, size) in SIZES {
        let mut e = png::Encoder::new(std::fs::File::create(folder.join(name)).unwrap(), size as u32, size as u32);
        e.set_color(png::ColorType::Rgba);
        e.set_compression(png::Compression::High);
        e.write_header().unwrap().write_image_data(&picture(size)).unwrap();
    }
}

#[test]
fn the_icons_are_the_ones_this_file_draws() {
    let folder = folder().join("images");
    for (name, text) in drawings() {
        let saved = std::fs::read_to_string(folder.join(format!("{name}.svg"))).unwrap();
        assert_eq!(saved.replace("\r\n", "\n"), text, "{name}");
    }
    for (name, size) in SIZES {
        let file = std::io::BufReader::new(std::fs::File::open(folder.join(name)).unwrap());
        let mut reader = png::Decoder::new(file).read_info().unwrap();
        let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut bytes).unwrap();
        assert_eq!((info.width, info.height, info.color_type), (size as u32, size as u32, png::ColorType::Rgba));
        assert!(bytes == picture(size), "{name}");
    }
}

#[test]
fn the_manifest_names_files_that_exist_and_this_version() {
    let folder = folder();
    let manifest = Json::parse(&std::fs::read_to_string(folder.join("manifest.json")).unwrap()).unwrap();
    let text = |j: &Json, name: &str| j.get(name).text().unwrap_or_else(|| panic!("no {name}")).to_string();
    assert_eq!((text(&manifest, "UUID"), text(&manifest, "Version")), (PLUGIN.into(), format!("{}.0", env!("CARGO_PKG_VERSION"))));
    assert_eq!(text(&manifest, "CodePath"), "perfdiag-streamdeck.exe");
    let there = |name: String| assert!(folder.join(&name).is_file(), "{name}");
    there(text(&manifest, "Icon") + ".png");
    there(text(&manifest, "Icon") + "@2x.png");
    there(text(&manifest, "CategoryIcon") + ".svg");
    let Json::List(actions) = manifest.get("Actions") else { panic!() };
    let mut names = vec![];
    for a in actions {
        names.push(text(a, "UUID").strip_prefix(PLUGIN).unwrap().to_string());
        there(text(a, "Icon") + ".svg");
        if let Some(page) = a.get("PropertyInspectorPath").text() {
            there(page.into());
        }
        let Json::List(states) = a.get("States") else { panic!() };
        states.iter().for_each(|s| there(text(s, "Image") + ".svg"));
    }
    assert_eq!(names, [".reading", ".overlay", ".preset", ".record", ".open"]);
}

#[test]
fn the_panel_lists_the_same_readings_as_the_app() {
    let page = std::fs::read_to_string(folder().join("inspector/reading.html")).unwrap();
    let listed: Vec<_> = page.lines().filter(|l| l.contains("<option")).map(|l| l.trim().to_string()).collect();
    let own = (0..READINGS).filter(|&i| i != GRAPH as usize);
    let own: Vec<_> = own.map(|i| format!("<option value=\"{i}\">{}</option>", READING[i].0)).collect();
    assert_eq!(listed, own);
    assert!(!page.contains("http"), "nothing may be loaded from elsewhere");
    // The plugin says "loading" on these, because they are about frames.
    assert_eq!([0, 1, 2, 3].map(|i: usize| READING[i].0), ["FPS", "1% low", "0.1% low", "Frame time"]);
}

/// Builds the plugin, and gives the path of its exe.
fn exe() -> PathBuf {
    let release = !cfg!(debug_assertions);
    let own = std::env::current_exe().unwrap();
    let profile = if release { "release" } else { "debug" };
    let target = own.ancestors().find(|a| a.file_name().is_some_and(|n| n == profile)).unwrap().to_path_buf();
    let mut build = Program::new(env!("CARGO"));
    build.args(["build", "--quiet", "--package", "perfdiag-streamdeck", "--target-dir"]).arg(target.parent().unwrap());
    if release {
        build.arg("--release");
    }
    assert!(build.current_dir(env!("CARGO_MANIFEST_DIR")).status().unwrap().success());
    target.join("perfdiag-streamdeck.exe")
}

/// The plugin while it runs. It must not stay behind when a test fails.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Running {
    /// The processor cycles used so far. Processor time is too coarse to see anything.
    fn busy(&self) -> u64 {
        let mut cycles = 0;
        assert_ne!(unsafe { QueryProcessCycleTime(self.0.as_raw_handle(), &mut cycles) }, 0);
        cycles
    }
}

/// What the Stream Deck software does, as far as the plugin can tell.
struct Deck {
    stream: TcpStream,
    bytes: Vec<u8>,
    /// The last picture of each key.
    keys: BTreeMap<String, String>,
}

#[derive(PartialEq, Debug)]
enum Heard {
    Picture(String),
    Alert(String),
    Pong(Vec<u8>),
    Other(String),
}

fn unbase64(text: &str) -> Vec<u8> {
    let six = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let text = text.trim_end_matches('=').as_bytes();
    text.chunks(4).flat_map(|p| {
        let all = p.iter().fold(0u32, |all, &c| all << 6 | u32::from(six(c))) << (6 * (4 - p.len()));
        all.to_be_bytes()[1..p.len()].to_vec()
    }).collect()
}

impl Deck {
    fn accept(listener: &TcpListener) -> Self {
        listener.set_nonblocking(true).unwrap();
        let end = Instant::now() + Duration::from_secs(10);
        let mut stream = loop {
            match listener.accept() {
                Ok((s, _)) => break s,
                Err(e) if e.kind() == ErrorKind::WouldBlock && Instant::now() < end => std::thread::sleep(Duration::from_millis(5)),
                Err(e) => panic!("the plugin did not connect: {e}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut request = vec![];
        while !request.ends_with(b"\r\n\r\n") {
            let mut one = [0];
            stream.read_exact(&mut one).unwrap();
            request.push(one[0]);
        }
        let request = String::from_utf8(request).unwrap();
        assert!(request.starts_with("GET / HTTP/1.1\r\n") && request.contains("Upgrade: websocket\r\n") && request.contains("Sec-WebSocket-Version: 13\r\n"));
        let key = request.split_once("Sec-WebSocket-Key: ").unwrap().1.split_once("\r\n").unwrap().0;
        assert_eq!(unbase64(key).len(), 16);
        let answer = format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n", ws::accept(key));
        stream.write_all(answer.as_bytes()).unwrap();
        Self { stream, bytes: vec![], keys: BTreeMap::new() }
    }

    fn frame(&mut self, first: u8, data: &[u8]) {
        let mut f = vec![first];
        match data.len() {
            n @ 0..126 => f.push(n as u8),
            n @ 126..65536 => f.extend([&[126], &(n as u16).to_be_bytes()[..]].concat()),
            n => f.extend([&[127], &(n as u64).to_be_bytes()[..]].concat()),
        }
        f.extend(data);
        self.stream.write_all(&f).unwrap();
    }

    fn event(&mut self, event: &str, action: &str, key: &str, payload: &str) {
        let text = format!(r#"{{"action":"{PLUGIN}.{action}","context":"{key}","device":"d","event":"{event}","payload":{payload}}}"#);
        self.frame(0x81, text.as_bytes());
    }

    /// The next thing the plugin says, or `None` after this time.
    fn hear(&mut self, time: Duration) -> Option<Heard> {
        let end = Instant::now() + time;
        loop {
            if let Some((op, data)) = self.unwrap_frame() {
                if op == 10 {
                    return Some(Heard::Pong(data));
                }
                assert_eq!(op, 1);
                let text = String::from_utf8(data).unwrap();
                let m = Json::parse(&text).unwrap();
                let key = || m.get("context").text().unwrap().to_string();
                return Some(match m.get("event").text().unwrap() {
                    "setImage" => {
                        let image = m.get("payload").get("image").text().unwrap().strip_prefix("data:image/svg+xml;base64,").unwrap().to_string();
                        self.keys.insert(key(), String::from_utf8(unbase64(&image)).unwrap());
                        Heard::Picture(key())
                    }
                    "showAlert" => Heard::Alert(key()),
                    _ => Heard::Other(text),
                });
            }
            let left = end.saturating_duration_since(Instant::now());
            if left < Duration::from_millis(1) {
                return None;
            }
            self.stream.set_read_timeout(Some(left)).unwrap();
            let mut piece = [0; 4096];
            match self.stream.read(&mut piece) {
                Ok(0) => panic!("the plugin left"),
                Ok(n) => self.bytes.extend(&piece[..n]),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return None,
                Err(e) => panic!("{e}"),
            }
        }
    }

    /// Takes one frame out, and checks that it is whole and masked.
    fn unwrap_frame(&mut self) -> Option<(u8, Vec<u8>)> {
        let b = &self.bytes;
        let (&first, &second) = (b.first()?, b.get(1)?);
        assert!(first & 0xf0 == 0x80 && second & 0x80 != 0);
        let (size, at) = match second & 127 {
            126 => (u16::from_be_bytes([*b.get(2)?, *b.get(3)?]) as usize, 4),
            127 => panic!("the plugin has nothing this large to say"),
            n => (n as usize, 2),
        };
        let mask = b.get(at..at + 4)?.to_vec();
        let data = b.get(at + 4..at + 4 + size)?.iter().zip(mask.iter().cycle()).map(|(d, m)| d ^ m).collect();
        self.bytes.drain(..at + 4 + size);
        Some((first & 15, data))
    }

    /// Waits until the picture of a key has all these words in it.
    fn until(&mut self, key: &str, words: &[&str]) {
        let end = Instant::now() + Duration::from_secs(5);
        while !self.keys.get(key).is_some_and(|p| words.iter().all(|w| p.contains(&format!(">{w}<")))) {
            assert!(Instant::now() < end, "{key} never showed {words:?}, but {:?}", self.keys.get(key));
            self.hear(Duration::from_millis(100));
        }
    }

    /// Waits for an alert on this key. Pictures may come first.
    fn alert(&mut self, key: &str) {
        let end = Instant::now() + Duration::from_secs(5);
        while self.hear(Duration::from_millis(100)) != Some(Heard::Alert(key.into())) {
            assert!(Instant::now() < end, "no alert on {key}");
        }
    }
}

/// Runs a job on the thread that has the window, and gives its result.
struct Window(mpsc::Sender<Box<dyn FnOnce() + Send>>);

impl Window {
    fn run<T: Send + 'static>(&self, job: impl FnOnce() -> T + Send + 'static) -> T {
        let (tell, told) = mpsc::channel();
        self.0.send(Box::new(move || _ = tell.send(job()))).unwrap();
        told.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    fn change(&self, f: impl FnOnce(&mut App) + Send + 'static) {
        self.run(|| testing::change(f));
    }

    /// Waits for a command to arrive as a window message.
    fn command(&self) -> usize {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            match self.run(testing::pump)[..] {
                [one] => return one,
                [] => assert!(Instant::now() < end, "no command arrived"),
                _ => panic!("more than one command"),
            }
        }
    }
}

#[test]
fn the_real_plugin_shows_and_controls_the_app() {
    let class = format!("CalPerfDiagTest{}", std::process::id());
    let mut app = App::new(Options { show: false, ..Options::default() });
    app.live = sample::live();
    // The overlay would really come up over whatever is on screen.
    app.live.visible = false;
    // The shortcuts must not get in the way of a running copy.
    app.opts.keys.iter_mut().for_each(|k| (k.mods, k.key) = (7, 0x7a));
    let window = testing::open(&class, app) as usize;
    let (send, jobs) = mpsc::channel::<Box<dyn FnOnce() + Send>>();
    let deck = std::thread::spawn({
        let class = class.clone();
        move || play(&class, window, &Window(send))
    });
    while let Ok(job) = jobs.recv() {
        job();
    }
    deck.join().unwrap();
}

/// Everything that happens on the side of the Stream Deck software.
fn play(class: &str, window: usize, app: &Window) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let args = ["-port", &port, "-pluginUUID", "THE-UUID", "-registerEvent", "registerPlugin", "-info", r#"{"application":{}}"#, "-window", class];
    let mut plugin = Running(Program::new(exe()).args(args).spawn().unwrap());
    let mut deck = Deck::accept(&listener);
    let second = Duration::from_secs(1);
    assert_eq!(deck.hear(second * 5), Some(Heard::Other(r#"{"event":"registerPlugin","uuid":"THE-UUID"}"#.into())));

    // A large message that means nothing, and one in two parts with a ping in between.
    let large = format!(r#"{{"event":"didReceiveGlobalSettings","payload":"{}"}}"#, "x".repeat(200_000));
    deck.frame(0x81, large.as_bytes());
    let appear = format!(r#"{{"action":"{PLUGIN}.reading","context":"gpu","device":"d","event":"willAppear","payload":{{"settings":{{"reading":4}}}}}}"#);
    let (a, b) = appear.as_bytes().split_at(40);
    deck.frame(0x01, a);
    deck.frame(0x89, b"still there?");
    deck.frame(0x80, b);
    assert_eq!(deck.hear(second * 5), Some(Heard::Pong(b"still there?".into())));
    deck.until("gpu", &["GPU", "94%"]);

    for action in ["overlay", "preset", "record", "open"] {
        deck.event("willAppear", action, action, r#"{"settings":{},"isInMultiAction":false}"#);
    }
    deck.until("overlay", &["OVERLAY", "OFF"]);
    deck.until("preset", &["Standard"]);
    deck.until("record", &["12:48", "recording"]);
    deck.until("open", &["PerfDiag"]);
    assert_eq!(deck.hear(second * 6 / 5), None, "nothing changed, so nothing is sent");

    // A new figure reaches only the key that shows it.
    app.change(|a| a.live.values[4] = "95%".into());
    assert_eq!(deck.hear(second), Some(Heard::Picture("gpu".into())));
    deck.until("gpu", &["95%"]);

    // Figures that change all the time do not flood the keys.
    let (start, mut pictures, mut i) = (Instant::now(), 0, 0);
    while start.elapsed() < second * 2 {
        i += 1;
        app.change(move |a| a.live.values[4] = format!("{i}%"));
        pictures += usize::from(deck.hear(Duration::from_millis(20)).is_some());
    }
    assert!((3..=5).contains(&pictures), "{pictures} pictures in two seconds");
    deck.event("didReceiveSettings", "reading", "gpu", r#"{"settings":{"reading":"3"}}"#);
    deck.until("gpu", &["FRAME", "6.9", "ms"]);

    // Presses arrive as the right window message, and the app does what they say.
    let press = |deck: &mut Deck, key: &str| deck.event("keyDown", key, key, r#"{"settings":{}}"#);
    press(&mut deck, "record");
    assert_eq!(app.command(), Command::Record as usize);
    assert!(!app.run(|| testing::change(|a| a.live.recording)));
    deck.until("record", &["RECORD"]);
    press(&mut deck, "preset");
    assert_eq!(app.command(), Command::NextPreset as usize);
    deck.until("preset", &["Minimal"]);
    press(&mut deck, "overlay");
    assert_eq!(app.command(), Command::Overlay as usize);
    deck.until("overlay", &["ON", "waiting"]);
    press(&mut deck, "overlay");
    deck.alert("overlay");
    press(&mut deck, "open");
    assert_eq!(app.command(), Command::Open as usize);

    // Without a game there is nothing to record.
    app.change(|a| a.live = Default::default());
    deck.until("record", &["no game"]);
    press(&mut deck, "record");
    deck.alert("record");
    assert_eq!(app.run(testing::pump), [0; 0]);

    // The app closes.
    app.run(move || testing::close(window as _));
    for key in ["gpu", "overlay", "preset", "record", "open"] {
        deck.until(key, &["not running"]);
    }
    press(&mut deck, "open");
    deck.alert("open");

    // With no key visible the plugin only waits.
    for (action, key) in [("reading", "gpu"), ("overlay", "overlay"), ("preset", "preset"), ("record", "record"), ("open", "open")] {
        deck.event("willDisappear", action, key, "{}");
    }
    assert_eq!(deck.hear(second / 2), None);
    let before = plugin.busy();
    assert_eq!(deck.hear(second * 2), None);
    let idle = plugin.busy() - before;
    println!("processor cycles of the plugin: {before} in the whole test, {idle} in two idle seconds");
    assert!(before > 0 && idle < 1_000_000, "{idle} cycles while idle");

    deck.frame(0x88, &[]);
    assert!(plugin.0.wait().unwrap().success());
}

/// Shows what the running app says about the game, for ten seconds, without changing anything.
#[test]
#[ignore]
fn what_the_app_shows_now() {
    for _ in 0..10 {
        match perfdiag::PerfDiag::new(crate::shared::WINDOW).look() {
            Some(s) => {
                let of = |i: usize| s.readings.get(i).map_or("", |r| r.1.as_str());
                println!("{}: {} FPS, upscaling {:?}, frame gen {:?}, loading {}", s.game, of(0), of(19), of(20), s.loading);
            }
            None => println!("the app is not running"),
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}
