// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Tests of the overlay inside a game. The large one plays through everything with `fake_game`.
use super::*;
use crate::{app::Options, model::sample};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, channel},
};

#[test]
fn anti_cheats_are_known_by_name() {
    for (name, want) in [
        ("EasyAntiCheat_EOS.exe", "Easy Anti-Cheat"),
        ("EasyAntiCheat", "Easy Anti-Cheat"),
        ("start_protected_game.exe", "Easy Anti-Cheat"),
        ("BEService", "BattlEye"),
        ("BEClient_x64.dll", "BattlEye"),
        ("DayZ_BE.exe", "BattlEye"),
        ("vgk", "Riot Vanguard"),
        ("vgc.exe", "Riot Vanguard"),
        ("FACEITService", "FACEIT"),
        ("atvi-randgrid_sr", "Ricochet"),
        ("GameGuard.des", "nProtect GameGuard"),
        ("GameMon64.des", "nProtect GameGuard"),
        ("x3_x64.xem", "XIGNCODE3"),
        ("PnkBstrA.exe", "PunkBuster"),
        ("Denuvo Anti-Cheat", "Denuvo Anti-Cheat"),
        ("EAAntiCheat.GameService.exe", "EA anticheat"),
        ("mhyprot3.sys", "HoYoverse's anti-cheat"),
        ("ACE-BASE", "Anti-Cheat Expert"),
        ("AntiCheatExpert", "Anti-Cheat Expert"),
        ("SomeNewAntiCheat.sys", "an anti-cheat"),
    ] {
        assert_eq!(guard(name), Some(want), "{name}");
    }
    for name in ["game.exe", "vgcore.dll", "surfaceitem.uasset", "GameMonitor.exe", "steam.exe", "ace.txt", "pbr.dll", "beset.exe", ""] {
        assert_eq!(guard(name), None, "{name}");
    }
}

#[test]
fn games_with_valves_anti_cheat_are_known() {
    let steam = |p: &str| valve(&Path::new(r"D:\SteamLibrary\steamapps\common").join(p));
    assert_eq!(steam(r"Counter-Strike\game\bin\win64\cs2.exe"), Some("Valve Anti-Cheat"));
    assert_eq!(steam(r"Portal 2\portal2.exe"), None);
    assert_eq!(valve(Path::new(r"D:\hl.exe")), None);
}

#[test]
fn the_folder_of_a_game_is_found_from_its_exe() {
    for (exe, want) in [
        (r"D:\Steam\steamapps\common\My Game\Binaries\Win64\g.exe", r"D:\Steam\steamapps\common\My Game"),
        (r"C:\Program Files\Epic Games\Thing\g.exe", r"C:\Program Files\Epic Games\Thing"),
        (r"C:\Program Files (x86)\Thing\bin\g.exe", r"C:\Program Files (x86)\Thing"),
        (r"D:\Thing\bin\g.exe", r"D:\Thing"),
        (r"C:\Users\me\Thing\bin\g.exe", r"C:\Users\me\Thing"),
        (r"C:\Users\me\Desktop\g.exe", r"C:\Users\me\Desktop"),
        (r"D:\g.exe", r"D:\"),
        (r"D:\a\b\c\d\e\f\g\h\g.exe", r"D:\a\b\c\d\e\f\g\h"),
    ] {
        assert_eq!(root(Path::new(exe)), Path::new(want), "{exe}");
    }
}

fn scratch(name: &str) -> PathBuf {
    let f = std::env::temp_dir().join(format!("cal-perfdiag-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&f);
    fs::create_dir_all(&f).unwrap();
    f
}

#[test]
fn an_anti_cheat_beside_the_exes_folder_is_found() {
    let top = scratch("guard");
    fs::create_dir_all(top.join("Binaries/Win64")).unwrap();
    assert_eq!(in_folder(&top, MOST), Ok(None));
    assert_eq!(in_folder(&top, 1), Err(Reason::Large), "giving up is not the same as finding nothing");
    fs::create_dir_all(top.join("Engine/Extras/EasyAntiCheat")).unwrap();
    assert_eq!(in_folder(&top, MOST), Ok(Some("Easy Anti-Cheat")));
    fs::remove_dir_all(&top).unwrap();
}

#[test]
fn a_changed_dll_is_replaced_and_cannot_change_while_it_is_loaded() {
    if DLL.is_empty() {
        return;
    }
    let home = scratch("unpack");
    fs::create_dir_all(home.join("0.0.1")).unwrap();
    fs::write(home.join("0.0.1").join(FILE), "old").unwrap();
    let (path, held) = unpack(&home).unwrap();
    assert_eq!(fs::read(&path).unwrap(), DLL);
    assert!(fs::write(&path, "planted").is_err() && fs::remove_file(&path).is_err(), "nobody can put something else there");
    assert_eq!(fs::read_dir(&home).unwrap().count(), 1, "older versions are cleaned up");
    drop(held);
    fs::write(&path, "planted").unwrap();
    let (path, _held) = unpack(&home).unwrap();
    assert_eq!(fs::read(&path).unwrap(), DLL);
    drop(_held);
    fs::remove_dir_all(&home).unwrap();
}

#[test]
fn the_whole_picture_fades() {
    assert_eq!(faded(0xff80_4020, 255), 0xff80_4020);
    assert_eq!(faded(0xffff_ffff, 128), 0x8080_8080);
    assert_eq!(faded(0xffff_ffff, 0), 0);
}

#[test]
fn nothing_is_opened_or_loaded_without_a_click() {
    let mut app = App::new(Options::default());
    app.live = sample::live();
    let mut hook = Hook::default();
    let picture = || Some(Picture { px: &[0; 4], w: 2, h: 2, alpha: 255, x: 0, y: 0, margin: 0 });
    assert!(!hook.update(&mut app, ptr::null_mut(), picture()));
    app.live.exclusive = true;
    app.inside = Inside::Ready;
    assert!(!hook.update(&mut app, ptr::null_mut(), picture()));
    assert!(hook.section.is_none() && !hook.asked && app.inside == Inside::Ready);
    // Allowed, but an anti-cheat turns up.
    app.act(crate::app::Act::Hook);
    assert!(app.hooked());
    (app.live.guard, app.opts.allowed) = (Some("FACEIT"), vec![app.live.exe.clone()]);
    assert!(!hook.update(&mut app, ptr::null_mut(), picture()));
    assert!(hook.section.is_none() && !hook.asked && app.inside == Inside::Refused("FACEIT"));
}

#[test]
fn another_program_with_the_games_id_is_left_alone() {
    let own = std::process::id();
    assert_eq!(check(own, "game.exe").is_ok(), false);
    assert!(open(own, "game.exe", 0).is_err());
    let exe = std::env::current_exe().unwrap();
    assert!(open(own, &exe.file_name().unwrap().to_string_lossy().to_uppercase(), 0).is_ok());
}

/// The stand-in game, told what to do through its input.
struct Fake {
    child: Child,
    said: Receiver<String>,
    changed: u32,
}

const WAIT: Duration = Duration::from_secs(5);

impl Fake {
    fn start(options: &[&str]) -> Self {
        let here = std::env::current_exe().unwrap();
        let find = |p: &Path| Some(p.join("examples").join("fake_game.exe")).filter(|p| p.exists());
        let exe = here.ancestors().find_map(find).expect("build fake_game first");
        let changed = |p: &Path| fs::metadata(p).unwrap().modified().unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/fake_game.rs");
        assert!(changed(&exe) > changed(&source), "fake_game is older than its source, so build it again");
        let mut child = Command::new(exe)
            .args(["60", "--check"])
            .args(options)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let (send, said) = channel();
        std::thread::spawn(move || out.lines().map_while(Result::ok).try_for_each(|l| send.send(l)));
        let mut fake = Self { child, said, changed: 0 };
        assert_eq!(fake.hear(), "ready");
        fake
    }

    fn hear(&mut self) -> String {
        loop {
            let line = self.said.recv_timeout(WAIT).expect("the game still answers");
            if line != "changed" {
                return line;
            }
            self.changed += 1;
        }
    }

    fn ask(&mut self, order: &str) -> String {
        writeln!(self.child.stdin.as_mut().unwrap(), "{order}").unwrap();
        self.hear()
    }

    /// Red, green and blue of one dot in the last frame.
    fn at(&mut self, x: i32, y: i32) -> [i32; 3] {
        let line = self.ask(&format!("at {x} {y}"));
        let all: Vec<i32> = line.trim_matches(['[', ']']).split(", ").map(|v| v.parse().unwrap()).collect();
        all.try_into().unwrap()
    }

    /// Whether the picture of `test_picture` has its corner here.
    fn shows(&mut self, x: i32, y: i32, w: i32, h: i32) -> Result<(), String> {
        let plain = self.at(5, 500);
        let half = plain.map(|v| 128 + v * 127 / 255);
        let (l, t, r, b) = (x, y, x + w - 1, y + h - 1);
        for (x, y, want, what) in [
            (l, t, [255, 0, 0], "first dot"),
            (l + w / 2 - 1, t + h / 2 - 1, [255, 0, 0], "end of the red"),
            (l + w / 2, t, [0, 255, 0], "start of the green"),
            (r, t + h / 2 - 1, [0, 255, 0], "end of the green"),
            (l, t + h / 2, half, "half see-through white"),
            (l + w / 2 - 1, b, half, "end of that"),
            (r, b, plain, "see-through part"),
            (l - 1, t, plain, "left of it"),
            (l, t - 1, plain, "above it"),
            (r + 1, t, plain, "right of it"),
            (l, b + 1, plain, "below it"),
        ] {
            let got = self.at(x, y);
            if got.iter().zip(want).any(|(a, b)| (a - b).abs() > 2) {
                return Err(format!("{what} at {x}, {y} is {got:?} and not {want:?}"));
            }
        }
        Ok(())
    }

    /// Waits until the picture is there.
    fn sees(&mut self, s: &Section, p: &Picture, x: i32, y: i32) {
        let start = Instant::now();
        loop {
            s.put(Some(p));
            let now = self.shows(x, y, p.w, p.h);
            if now.is_ok() {
                return;
            }
            let head = s.head();
            let told = (head.state.load(Relaxed), head.api.load(Relaxed), head.code.load(Relaxed), head.frames.load(Relaxed));
            assert!(start.elapsed() < WAIT, "{now:?}, state, api, code, frames: {told:x?}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Waits until there is nothing at this dot. Gives how long that took.
    fn clears(&mut self, x: i32, y: i32) -> Duration {
        let start = Instant::now();
        while self.at(x, y) != self.at(5, 500) {
            assert!(start.elapsed() < WAIT, "it is still drawn");
            std::thread::sleep(Duration::from_millis(20));
        }
        start.elapsed()
    }
}

/// Only stops the game that the test started itself.
impl Drop for Fake {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

/// Red, green, half see-through white and nothing, in the four quarters.
fn test_picture(w: i32, h: i32) -> Vec<u32> {
    let quarter = |x, y| match (x < w / 2, y < h / 2) {
        (true, true) => 0xffff_0000,
        (false, true) => 0xff00_ff00,
        (true, false) => 0x8080_8080,
        _ => 0,
    };
    (0..w * h).map(|i| quarter(i % w, i / w)).collect()
}

/// Plays through everything in a windowed stand-in game, with the real DLL and the real loading.
fn play(options: &[&str]) {
    let home = scratch(&format!("play{}", options.join("")));
    let mut game = Fake::start(options);
    let pid = game.child.id();
    let (big, small) = (test_picture(200, 100), test_picture(64, 32));
    let top_right = Picture { px: &big, w: 200, h: 100, alpha: 255, x: 100, y: 0, margin: 8 };
    let bottom_left = Picture { px: &small, w: 64, h: 32, alpha: 255, x: 0, y: 100, margin: 8 };

    assert!(game.shows(1280 - 208, 8, 200, 100).is_err(), "nothing is there before");
    let section = Section::new(pid).unwrap();
    section.put(Some(&top_right));
    assert_eq!(enter(pid, "fake_game.exe", &home, &AtomicBool::new(true)), Ok(()));
    let start = Instant::now();
    game.sees(&section, &top_right, 1280 - 208, 8);
    let first = start.elapsed();
    game.sees(&section, &bottom_left, 8, 720 - 40);
    assert_eq!(in_modules(pid), Ok(true), "it does not hide");

    assert_eq!(game.ask("size 1000 600"), "resized");
    game.sees(&section, &top_right, 1000 - 208, 8);
    assert_eq!(game.ask("size 1280 720"), "resized");
    game.sees(&section, &top_right, 1280 - 208, 8);

    let left = game.ask("again");
    if options.contains(&"d3d9") {
        assert_eq!(left, "0", "the device really goes when the game lets go of it");
    }
    game.sees(&section, &top_right, 1280 - 208, 8);

    let head = section.head();
    let before: u32 = game.ask("frames").parse().unwrap();
    let drawn = head.frames.load(Relaxed);
    for _ in 0..10 {
        section.put(Some(&top_right));
        std::thread::sleep(Duration::from_millis(100));
    }
    let after: u32 = game.ask("frames").parse().unwrap();
    assert!(after - before > 40, "the game went from {before} to {after} frames in a second");
    let drawn = head.frames.load(Relaxed) - drawn;
    assert!(drawn.abs_diff(after - before) < 15, "{drawn} of {} frames", after - before);
    assert_eq!(head.state.load(Relaxed), shared::DRAWING);

    section.put(None);
    let off = game.clears(1280 - 200, 16);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(head.state.load(Relaxed), shared::RESTING);
    game.sees(&section, &top_right, 1280 - 208, 8);

    // From here on nobody says that the app is still there.
    let silent = game.clears(1280 - 200, 16);
    assert!((1500..3500).contains(&silent.as_millis()), "{silent:?}");
    let cost = head.cost.load(Relaxed);
    std::thread::sleep(Duration::from_millis(700));
    drop(section);
    // As after a restart of the app: new memory, and the DLL is in the game already.
    let section = Section::new(pid).unwrap();
    assert_eq!(enter(pid, "fake_game.exe", &home, &AtomicBool::new(true)), Ok(()));
    game.sees(&section, &top_right, 1280 - 208, 8);

    writeln!(game.child.stdin.as_mut().unwrap(), "quit").unwrap();
    let count = game.hear();
    let left = game.hear();
    let end = game.child.wait().unwrap();
    assert_eq!(end.code(), Some(0), "the game ends normally");
    assert_eq!(game.changed, 0, "the game's own settings are left as they were");
    if options.contains(&"d3d9") {
        assert_eq!(left, "0 left");
    }
    println!("{options:?}: first frame after {first:?}, off after {off:?}, silent after {silent:?}, {cost} ns a frame. {count}");
    let _ = fs::remove_dir_all(&home);
}

/// The app's own way, from the first look at the game to the overlay on its frames and off again.
#[test]
#[ignore]
fn a_click_brings_it_inside_a_game() {
    use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;
    let mut game = Fake::start(&["--api", "d3d11"]);
    let window = unsafe { FindWindowW(w!("FakeGame"), ptr::null()) };
    let mut app = App::new(Options::default());
    app.live = sample::live();
    (app.live.exe, app.live.exclusive) = ("fake_game.exe".into(), true);
    let (mut hook, px) = (Hook::default(), test_picture(200, 100));
    let picture = || Picture { px: &px, w: 200, h: 100, alpha: 255, x: 50, y: 0, margin: 8 };
    let mut until = |app: &mut App, want: Inside| {
        let start = Instant::now();
        while app.inside != want {
            assert!(start.elapsed() < WAIT * 2, "still {:?}", app.inside);
            hook.update(app, window, Some(picture()));
            std::thread::sleep(Duration::from_millis(100));
        }
        (hook.update(app, window, Some(picture())), hook.asked)
    };
    assert_eq!(until(&mut app, Inside::Ready), (false, false), "nothing happens before the click");
    assert!(app.covered() && in_modules(game.child.id()) == Ok(false));
    let taken_back = enter(game.child.id(), "fake_game.exe", &scratch("taken"), &AtomicBool::new(false));
    assert_eq!((taken_back, in_modules(game.child.id())), (Err(Inside::Ready), Ok(false)));

    app.act(crate::app::Act::Hook);
    assert_eq!(until(&mut app, Inside::Drawing), (true, true), "the window is not needed any more");
    assert!(!app.covered());
    assert_eq!(game.shows(540, 8, 200, 100), Ok(()));

    app.act(crate::app::Act::Hook);
    assert_eq!(until(&mut app, Inside::Ready), (false, true));
    game.clears(550, 16);
    app.act(crate::app::Act::Hook);
    until(&mut app, Inside::Drawing);

    // No longer exclusive, so the window takes over again.
    app.live.exclusive = false;
    assert!(!hook.update(&mut app, window, Some(picture())));
    game.clears(550, 16);
    hook.stop();
    writeln!(game.child.stdin.as_mut().unwrap(), "quit").unwrap();
    assert_eq!(game.child.wait().unwrap().code(), Some(0));
}

#[test]
#[ignore]
fn direct3d_12_is_left_alone_inside_a_game() {
    let home = scratch("twelve");
    let mut game = Fake::start(&["--api", "d3d12"]);
    let pid = game.child.id();
    let section = Section::new(pid).unwrap();
    let px = test_picture(64, 32);
    let picture = Picture { px: &px, w: 64, h: 32, alpha: 255, x: 0, y: 0, margin: 8 };
    section.put(Some(&picture));
    assert_eq!(enter(pid, "fake_game.exe", &home, &AtomicBool::new(true)), Ok(()));
    let head = section.head();
    let start = Instant::now();
    while head.state.load(Relaxed) != shared::UNSUPPORTED {
        assert!(start.elapsed() < WAIT, "state {} api {} frames {} code {:x}", head.state.load(Relaxed), head.api.load(Relaxed), head.frames.load(Relaxed), head.code.load(Relaxed));
        section.put(Some(&picture));
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!((head.api.load(Relaxed), head.frames.load(Relaxed)), (12, 0));
    assert!(game.ask("frames").parse::<u32>().unwrap() > 100);
    writeln!(game.child.stdin.as_mut().unwrap(), "quit").unwrap();
    assert_eq!(game.child.wait().unwrap().code(), Some(0));
    let _ = fs::remove_dir_all(&home);
}

/// Opens windows for about a minute. First `.\build.ps1 build --example fake_game`, and then
/// `.\build.ps1 test inside_a_game -- --ignored --nocapture --test-threads 1`
#[test]
#[ignore]
fn it_is_drawn_inside_a_game_with_direct3d_11() {
    play(&["--api", "d3d11"]);
}
#[test]
#[ignore]
fn it_is_drawn_inside_a_game_with_direct3d_9() {
    play(&["--api", "d3d9"]);
}
#[test]
#[ignore]
fn it_is_drawn_inside_a_game_with_every_other_setup() {
    for options in [
        &["--api", "d3d11", "--present1"][..],
        &["--api", "d3d11", "--old"],
        &["--api", "d3d11", "--samples"],
        &["--api", "d3d11", "--srgb"],
        &["--api", "d3d11", "--light"],
        &["--api", "d3d9", "--ex"],
        &["--api", "d3d9", "--pure"],
        &["--api", "d3d9", "--chain"],
    ] {
        play(options);
    }
}
