// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Which settings to try after a game, for what matters most to the player. Every suggestion comes
//! from something that was measured. The game's own settings are not known, so these are steps.
use crate::model::{Cause, Session};

/// What the player can want most, in the order of `Options::goal`.
pub const GOALS: [&str; 3] = ["Performance", "Quality", "Stability"];
const PERFORMANCE: u8 = 0;
const QUALITY: u8 = 1;
pub const STABILITY: u8 = 2;

/// As many as fit in the window.
const MOST: usize = 6;
/// Seconds of play that are enough to go by. Less can be a menu and little else.
const SHORTEST: u32 = 60;
/// Percentages of the GPU's time: it holds the game back above the first, and has room below the second.
pub const FULL: f32 = 87.0;
const ROOM: f32 = 80.0;
/// The busiest core above this holds the game back. Windows moves the work between cores, so that
/// even a game that waits for one core rarely shows 100%.
const CORE: f32 = 70.0;
/// Percentages of video memory in use.
pub const VRAM_FULL: f32 = 94.0;
const VRAM_ROOM: f32 = 75.0;

/// Parts of Windows that get busy by themselves and should not be closed.
const WINDOWS: [&str; 11] = [
    "System", "Registry", "svchost.exe", "dwm.exe", "MsMpEng.exe", "TiWorker.exe", "TrustedInstaller.exe", "SearchIndexer.exe",
    "SearchProtocolHost.exe", "WmiPrvSE.exe", "audiodg.exe",
];

#[derive(Clone, PartialEq, Debug)]
pub struct Advice {
    pub setting: &'static str,
    pub change: String,
    pub why: String,
}

/// What kept the game from running faster.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Limit {
    Gpu,
    /// A limit in the game or the driver, or V-Sync.
    Cap,
    Cpu,
    /// Nothing stood out, or this PC does not say how busy the GPU is.
    Unknown,
}

pub fn limit(s: &Session) -> Limit {
    let f = &s.facts;
    match () {
        _ if f.gpu >= FULL => Limit::Gpu,
        // A missing figure is not a number, and never counts as low.
        _ if f.gpu < ROOM && f.steady => Limit::Cap,
        _ if f.gpu < ROOM && f.core >= CORE => Limit::Cpu,
        _ => Limit::Unknown,
    }
}

pub fn short(s: &Session) -> bool {
    s.seconds.saturating_sub(s.loading) < SHORTEST
}

/// The best things to try first.
pub fn suggest(s: &Session, goal: u8) -> Vec<Advice> {
    let mut list: Vec<Advice> = vec![];
    if short(s) {
        return list;
    }
    // One setting is only ever moved one way, and the first reason counts.
    let mut add = |setting: &'static str, change: &str, why: String| {
        if list.len() < MOST && list.iter().all(|a| a.setting != setting) {
            list.push(Advice { setting, change: change.into(), why });
        }
    };
    let f = &s.facts;
    let limit = limit(s);
    // Without a known upscaler the game may have none, and then the resolution does the same.
    let pixels = if f.upscaler.is_empty() { "Resolution, upscaling" } else { "Upscaling" };
    let step_of = |step: &str| match f.upscaler.as_str() {
        "" => step.to_string(),
        name => format!("{name}, {}", step.to_lowercase()),
    };
    let (lower, higher) = ("One step lower", "One step higher");
    // Frames that the game draws itself. The rest are generated.
    let own = s.average as f32 / f.times.max(1.0);
    let busy = format!("The GPU was only {:.0}% busy", f.gpu);

    if f.vram >= VRAM_FULL {
        add("Textures", lower, format!("Video memory was {:.0}% full, of {:.0} GB.", f.vram, f.vram_size));
    }
    match goal {
        PERFORMANCE => match limit {
            Limit::Gpu => {
                add(pixels, &step_of(lower), format!("The GPU was {:.0}% busy. Fewer pixels help it most.", f.gpu));
                add("Ray tracing", "Off, or one step lower", "It costs the GPU more than most settings.".into());
                add("Shadows", lower, "They cost the GPU a lot and are hard to notice.".into());
            }
            Limit::Cap => add("FPS limit, V-Sync", "Higher, or off", format!("FPS stayed near {}. {busy}.", s.average)),
            Limit::Cpu => {
                add("View distance", lower, format!("{busy}, and one CPU core {:.0}%.", f.core));
                add("Crowds", lower, "More characters mean more work for the CPU.".into());
            }
            Limit::Unknown => {}
        },
        QUALITY => {
            if f.vram < VRAM_ROOM {
                add("Textures", higher, format!("Video memory was only {:.0}% full.", f.vram));
            }
            match limit {
                Limit::Cap => {
                    add(pixels, &step_of(higher), format!("{busy}, so there is room."));
                    add("Shadows", higher, "There is room for this too. Try one at a time.".into());
                }
                // More pixels are work for the GPU alone. Most other settings also cost the CPU.
                Limit::Cpu => add(pixels, &step_of(higher), format!("{busy}, so sharper costs little FPS.")),
                Limit::Gpu if own >= 90.0 => {
                    add(pixels, &step_of(higher), format!("It costs FPS, but the game draws {own:.0} by itself."));
                }
                _ => {}
            }
        }
        _ => {
            let all = s.stutters.len();
            // Less work than usual, for a part that gets too hot.
            let calm = s.average * 4 / 5;
            // One stutter can be chance.
            for (cause, n) in s.found().into_iter().filter(|c| c.1 > 1 && c.1 * 10 >= all) {
                let of = format!("{n} of {all} stutters");
                match cause {
                    Cause::VideoMemory => add("Textures", lower, format!("Video memory was full in {of}.")),
                    Cause::Background => {
                        let (setting, change, app) = busy_app(s);
                        let who = app.map_or(String::new(), |a| format!(", mostly {a}"));
                        add(setting, change, format!("An app got busy in {of}{who}."));
                    }
                    Cause::Ram => add("Other apps", "Close some before you play", format!("RAM was full in {of}.")),
                    Cause::Storage => add("Game's drive", "A faster one", format!("The disk was slow in {of}.")),
                    Cause::GpuHeat => add("FPS limit", &about(calm), format!("The GPU got too hot in {of}.")),
                    Cause::CpuSlow => add("FPS limit", &about(calm), format!("The CPU slowed down in {of}.")),
                    Cause::Cpu => {
                        add("View distance", lower, format!("The CPU was full in {of}."));
                        add("Crowds", lower, "More characters mean more work for the CPU.".into());
                    }
                    Cause::Gpu => add(pixels, &step_of(lower), format!("The GPU was full in {of}.")),
                    Cause::Unclear => {}
                }
            }
            // Far below the average are menus and films, which say nothing about play. Generated frames
            // are left out because games apply their limit before or after those.
            let near = f.held * 10 < s.average * 9 && f.held * 10 >= s.average * 6;
            if !f.steady && near && (30..=300).contains(&f.held) && f.times <= 1.0 {
                add("FPS limit", &about(f.held), format!("9 of 10 frames were faster than that, {} FPS on average.", s.average));
            }
        }
    }
    // Frames in between look smoother, but the controls only follow the game's own.
    if f.times > 1.0 && own < 45.0 && goal != QUALITY {
        add("Frame generation", "Off, or other settings lower", format!("The game draws only {own:.0} FPS by itself."));
    } else if f.maker == "Off" && (60.0..120.0).contains(&own) && goal == PERFORMANCE && limit != Limit::Cap {
        add("Frame generation", "On, if the game has it", format!("The game draws {own:.0} FPS by itself, which is enough."));
    }
    list
}

/// What to do about the program that got busy most often, and what it is.
pub fn busy_app(s: &Session) -> (&'static str, &'static str, Option<&str>) {
    match busiest(s) {
        // This is how Windows makes room when RAM gets full. It cannot be closed.
        Some("Memory Compression") => ("Other apps", "Close some before you play", Some("Windows freeing RAM")),
        Some(app) if WINDOWS.iter().any(|w| app.eq_ignore_ascii_case(w)) => ("Windows", "Let it finish before you play", Some(app)),
        app => ("Other apps", "Close them while you play", app),
    }
}

fn busiest(s: &Session) -> Option<&str> {
    let named = || s.stutters.iter().map(|e| e.app.as_str()).filter(|a| !a.is_empty());
    let times = |app: &str| named().filter(|a| *a == app).count();
    named().max_by_key(|a| times(a))
}

/// A limit that is easy to set.
fn about(fps: u32) -> String {
    format!("About {}", if fps >= 30 { fps / 5 * 5 } else { fps })
}

/// What to say when there is nothing to suggest.
pub fn nothing(s: &Session, goal: u8) -> [&'static str; 2] {
    match (goal, limit(s)) {
        _ if short(s) => ["Too short to tell", "Play for at least a minute to get suggestions."],
        (STABILITY, _) => ["Nothing to change", "No cause came up often enough to act on."],
        _ if s.facts.gpu.is_nan() => ["Not enough was measured", "This PC did not say how busy the GPU was."],
        (QUALITY, Limit::Gpu) => ["No room for more quality", "The GPU was full, so anything higher costs FPS."],
        _ => ["Nothing to change", "Nothing clearly held the game back."],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Facts, Stutter, sample};

    fn game(facts: Facts, average: u32, causes: &[(Cause, usize)]) -> Session {
        let mut s = sample::sessions().remove(0);
        let one = |cause| Stutter { at: 0, second: 0, cause, ms: 50, note: String::new(), tip: String::new(), app: String::new() };
        s.stutters = causes.iter().flat_map(|&(c, n)| (0..n).map(move |_| one(c))).collect();
        (s.facts, s.average) = (facts, average);
        s
    }

    fn facts() -> Facts {
        Facts { gpu: 97.0, gpu_temp: 70.0, gpu_ghz: 2.7, cpu_ghz: 4.6, ram: 60.0, core: 90.0, vram: 85.0, vram_size: 12.0, held: 95, steady: false, upscaler: String::new(), maker: String::new(), times: 1.0 }
    }

    fn settings(s: &Session, goal: u8) -> Vec<(&'static str, String)> {
        suggest(s, goal).into_iter().map(|a| (a.setting, a.change)).collect()
    }
    fn has(s: &Session, goal: u8, setting: &str, change: &str) -> bool {
        settings(s, goal).iter().any(|a| a.0 == setting && a.1 == change)
    }

    #[test]
    fn what_holds_a_game_back_is_told_apart() {
        let of = |gpu, steady| limit(&game(Facts { gpu, steady, ..facts() }, 60, &[]));
        assert_eq!([of(97.0, false), of(97.0, true), of(60.0, true), of(60.0, false)], [Limit::Gpu, Limit::Gpu, Limit::Cap, Limit::Cpu]);
        assert_eq!(limit(&game(Facts { gpu: 20.0, core: 30.0, ..facts() }, 60, &[])), Limit::Unknown, "nothing was busy");
        assert_eq!([of(83.0, false), of(f32::NAN, false), of(f32::NAN, true)], [Limit::Unknown; 3]);
    }

    #[test]
    fn performance_helps_what_is_full() {
        let s = game(facts(), 70, &[]);
        assert!(has(&s, PERFORMANCE, "Resolution, upscaling", "One step lower") && has(&s, PERFORMANCE, "Shadows", "One step lower"));
        let s = game(Facts { upscaler: "DLSS".into(), ..facts() }, 70, &[]);
        assert!(has(&s, PERFORMANCE, "Upscaling", "DLSS, one step lower"));
        let cpu = game(Facts { gpu: 60.0, ..facts() }, 70, &[]);
        let list = settings(&cpu, PERFORMANCE);
        assert!(has(&cpu, PERFORMANCE, "View distance", "One step lower"));
        assert!(!list.iter().any(|a| a.0.contains("pscaling") || a.0 == "Shadows"), "these do not help a CPU: {list:?}");
        let cap = game(Facts { gpu: 60.0, steady: true, maker: "Off".into(), ..facts() }, 60, &[]);
        assert_eq!(settings(&cap, PERFORMANCE), [("FPS limit, V-Sync", "Higher, or off".to_string())]);
    }

    #[test]
    fn quality_only_goes_up_where_there_is_room() {
        let cap = game(Facts { gpu: 50.0, vram: 60.0, steady: true, ..facts() }, 60, &[]);
        for setting in ["Textures", "Resolution, upscaling", "Shadows"] {
            assert!(has(&cap, QUALITY, setting, "One step higher"), "{setting}");
        }
        assert_eq!(settings(&game(facts(), 60, &[]), QUALITY), []);
        assert!(has(&game(facts(), 120, &[]), QUALITY, "Resolution, upscaling", "One step higher"));
        // Three of four frames are generated, so there is less room than it seems.
        assert_eq!(settings(&game(Facts { times: 4.0, ..facts() }, 200, &[]), QUALITY), []);
        // Full video memory goes first, also for quality.
        let full = game(Facts { vram: 97.0, gpu: 50.0, steady: true, ..facts() }, 60, &[]);
        assert_eq!(settings(&full, QUALITY)[0], ("Textures", "One step lower".into()));
    }

    #[test]
    fn stability_follows_the_stutters() {
        use Cause::*;
        let s = game(facts(), 120, &[(Cpu, 3), (Background, 8), (Storage, 1), (Unclear, 5)]);
        let list: Vec<_> = settings(&s, STABILITY).into_iter().map(|a| a.0).collect();
        assert_eq!(list, ["Other apps", "View distance", "Crowds", "FPS limit"], "the most frequent first, and not the one that happened once");
        assert!(has(&s, STABILITY, "FPS limit", "About 95"));
        // Limits that come from menus, from generated frames, or that change nothing.
        for (held, average, times) in [(60, 175, 1.0), (1260, 1622, 1.0), (95, 120, 2.0)] {
            assert_eq!(settings(&game(Facts { held, times, ..facts() }, average, &[]), STABILITY), []);
        }
        let hot = game(facts(), 100, &[(GpuHeat, 4)]);
        assert!(has(&hot, STABILITY, "FPS limit", "About 80"));
        assert_eq!(settings(&game(Facts { steady: true, ..facts() }, 97, &[(Unclear, 5)]), STABILITY), []);
        assert_eq!(settings(&game(Facts { held: 92, ..facts() }, 97, &[]), STABILITY), [], "it was even enough");
    }

    #[test]
    fn the_app_that_got_busy_most_is_named() {
        let mut s = game(facts(), 97, &[(Cause::Background, 5)]);
        assert!(suggest(&s, STABILITY)[0].why == "An app got busy in 5 of 5 stutters.");
        for (e, app) in s.stutters.iter_mut().zip(["a.exe", "b.exe", "b.exe", "c.exe", "b.exe"]) {
            e.app = app.into();
        }
        assert_eq!(suggest(&s, STABILITY)[0].why, "An app got busy in 5 of 5 stutters, mostly b.exe.");
        for (app, setting, change) in [
            ("msmpeng.exe", "Windows", "Let it finish before you play"),
            ("Memory Compression", "Other apps", "Close some before you play"),
        ] {
            s.stutters.iter_mut().for_each(|e| e.app = app.into());
            assert!(has(&s, STABILITY, setting, change), "{app} is a part of Windows");
        }
    }

    #[test]
    fn a_short_game_gets_no_suggestions() {
        let mut s = game(facts(), 70, &[(Cause::Cpu, 9)]);
        (s.seconds, s.loading) = (90, 40);
        assert!((0..3).all(|g| suggest(&s, g).is_empty() && nothing(&s, g)[0] == "Too short to tell"));
        s.loading = 20;
        assert!((0..3).all(|g| nothing(&s, g)[0] != "Too short to tell") && !suggest(&s, STABILITY).is_empty());
    }

    #[test]
    fn frame_generation_needs_enough_frames_to_start_from() {
        let with = |maker: &str, times, average| game(Facts { maker: maker.into(), times, held: 200, ..facts() }, average, &[]);
        assert!(settings(&with("Off", 1.0, 175), PERFORMANCE).iter().all(|a| a.0 != "Frame generation"), "fast enough as it is");
        let slow = "Off, or other settings lower";
        assert!(has(&with("DLSS 4x", 4.0, 120), STABILITY, "Frame generation", slow));
        assert!(!has(&with("DLSS 2x", 2.0, 120), STABILITY, "Frame generation", slow));
        assert!(has(&with("Off", 1.0, 70), PERFORMANCE, "Frame generation", "On, if the game has it"));
        assert!(settings(&with("Off", 1.0, 40), PERFORMANCE).iter().all(|a| a.0 != "Frame generation"));
        assert!(settings(&with("", 1.0, 70), PERFORMANCE).iter().all(|a| a.0 != "Frame generation"), "it is not known to be off");
    }

    #[test]
    fn every_game_gets_few_and_short_suggestions() {
        use crate::font::{Face, width};
        let all = crate::model::CAUSES.map(|c| (c, 20));
        for gpu in [f32::NAN, 0.0, 50.0, 90.0, 100.0] {
            for vram in [f32::NAN, 50.0, 85.0, 100.0] {
                for (steady, times, average) in [(false, 1.0, 1288), (true, 4.0, 100), (false, 6.0, 999), (false, 1.0, 0)] {
                    for maker in ["", "Off", "DLSS 4x"] {
                        let f = Facts { gpu, gpu_temp: 70.0, gpu_ghz: 2.7, cpu_ghz: 4.6, ram: 60.0, core: 90.0, vram, vram_size: 24.0, held: average / 2, steady, upscaler: "DLSS".into(), maker: maker.into(), times };
                        for s in [game(f.clone(), average, &all), game(f, average, &[])] {
                            for goal in 0..3 {
                                let list = suggest(&s, goal);
                                assert!(list.len() <= MOST);
                                for a in &list {
                                    assert!(!a.why.contains("NaN") && !a.change.contains("NaN"), "{a:?}");
                                    assert!(width(Face::Text, 13.0, &a.why) <= 400.0, "{}", a.why);
                                    assert!(width(Face::Text, 13.0, &a.change) <= 260.0, "{}", a.change);
                                    assert!(list.iter().filter(|b| b.setting == a.setting).count() == 1);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /// What is suggested for the recordings in a folder: set `CAL_SESSIONS` to it.
    #[test]
    #[ignore]
    fn real_recordings() {
        let Some(folder) = std::env::var_os("CAL_SESSIONS") else { return };
        for e in crate::record::list(std::path::Path::new(&folder), 100) {
            let rec = crate::record::decode(&std::fs::read(&e.path).unwrap()).unwrap();
            let s = crate::analyse::analyse(&rec, &e.game, 1);
            println!("\n{} {} s, {} FPS, low {}, {} stutters, {:?}, {:?}", e.game, s.seconds, s.average, s.low, s.stutters.len(), limit(&s), s.facts);
            for goal in 0..3 {
                println!("  {}", GOALS[goal as usize]);
                suggest(&s, goal).iter().for_each(|a| println!("    {} | {} | {}", a.setting, a.change, a.why));
            }
        }
    }
}
