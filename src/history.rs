// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! What changed since earlier games of the same title, and what may help. What is usual comes from
//! those games alone, so it fits this PC and this player.
use crate::advice::{FULL, VRAM_FULL, busy_app, short};
use crate::model::{Cause, Session};

/// How many earlier games say what is usual. Older ones may be from other settings or drivers.
pub const GAMES: usize = 5;

/// The comparison, ready to be shown.
#[derive(Default, Clone, PartialEq, Debug)]
pub struct Past {
    pub headline: &'static str,
    /// What it is compared with, or why it is not.
    pub with: String,
    /// The name, what is usual, this time, and how that differs. The last is empty if nothing is usual.
    pub rows: Vec<[String; 4]>,
    /// What may be behind a worse game, and something to try.
    pub fix: Option<[String; 2]>,
}

/// One figure of a game, and how far it has to move to count as a change.
pub struct Figure {
    pub name: &'static str,
    unit: &'static str,
    pub of: fn(&Session) -> f32,
    /// At least this much, and at least this part of what is usual.
    least: f32,
    part: f32,
}

impl Figure {
    pub fn show(&self, v: f32) -> String {
        // Stutters are few enough for the part behind the point to matter.
        if self.name == FIGURES[STUTTERS].name && v < 10.0 { format!("{v:.1}") } else { format!("{v:.0}{}", self.unit) }
    }
}

const FPS: usize = 0;
pub const LOW: usize = 1;
pub const STUTTERS: usize = 2;
const GPU: usize = 3;
pub const HEAT: usize = 4;
pub const VRAM: usize = 5;
const RAM: usize = 6;
pub const FIGURES: [Figure; 7] = [
    Figure { name: "Average FPS", unit: "", of: |s| s.average as f32, least: 3.0, part: 0.1 },
    Figure { name: "1% low", unit: "", of: |s| s.low as f32, least: 3.0, part: 0.15 },
    Figure { name: "Stutters in 10 min", unit: "", of: |s| rate(s, s.stutters.len()), least: 2.0, part: 0.5 },
    Figure { name: "GPU use", unit: "%", of: |s| s.facts.gpu, least: 10.0, part: 0.0 },
    Figure { name: "GPU temp", unit: "°", of: |s| s.facts.gpu_temp, least: 6.0, part: 0.0 },
    Figure { name: "Video memory", unit: "%", of: |s| s.facts.vram, least: 8.0, part: 0.0 },
    Figure { name: "RAM", unit: "%", of: |s| s.facts.ram, least: 10.0, part: 0.0 },
];

const VARIES: &str = "Varies";

/// How often something happened in ten minutes of play.
fn rate(s: &Session, count: usize) -> f32 {
    count as f32 * 600.0 / s.seconds.saturating_sub(s.loading).max(1) as f32
}

/// What is usual: the middle one, and the lowest and the highest.
pub struct Usual {
    pub mid: f32,
    pub from: f32,
    pub to: f32,
}

pub fn usual(before: &[&Session], of: fn(&Session) -> f32) -> Option<Usual> {
    let mut all: Vec<f32> = before.iter().map(|s| of(s)).filter(|v| v.is_finite()).collect();
    all.sort_by(f32::total_cmp);
    let (&from, &to) = (all.first()?, all.last()?);
    let half = all.len() / 2;
    let mid = if all.len() % 2 == 0 { (all[half - 1] + all[half]) / 2.0 } else { all[half] };
    Some(Usual { mid, from, to })
}

/// The name that more than half of the earlier games had, or that it varies. Empty if none is known.
fn common(before: &[&Session], of: fn(&Session) -> String) -> String {
    let all: Vec<String> = before.iter().map(|s| of(s)).filter(|n| !n.is_empty()).collect();
    let count = |n: &String| all.iter().filter(|o| *o == n).count();
    match all.iter().max_by_key(|n| count(n)) {
        Some(n) if count(n) * 2 > all.len() => n.clone(),
        Some(_) => VARIES.into(),
        None => String::new(),
    }
}

fn upscaler(s: &Session) -> String {
    s.facts.upscaler.clone()
}

/// Only how many frames it makes. Who made them was not always known.
pub fn generation(s: &Session) -> String {
    match s.facts.maker.as_str() {
        "" | "Off" => s.facts.maker.clone(),
        _ if s.facts.times > 1.0 => format!("{}x", s.facts.times),
        _ => "On".into(),
    }
}

/// `before` has earlier games of the same title, the newest first.
pub fn compare<'a>(now: &Session, before: impl IntoIterator<Item = &'a Session>) -> Past {
    let note = |headline, with: &str| Past { headline, with: with.into(), ..Past::default() };
    if short(now) {
        return note("Too short to compare", "Play for at least a minute to see what changed.");
    }
    let before: Vec<&Session> = before.into_iter().filter(|s| !short(s)).take(GAMES).collect();
    if before.is_empty() {
        return note("Nothing to compare with yet", "Play this game again to see what changed.");
    }
    let mut rows = vec![];
    // Below, as or above what is usual: -1, 0 or 1.
    let mut moved = [0i8; FIGURES.len()];
    let mut mids = [f32::NAN; FIGURES.len()];
    for (i, f) in FIGURES.iter().enumerate() {
        let (value, Some(u)) = ((f.of)(now), usual(&before, f.of)) else { continue };
        if !value.is_finite() {
            continue;
        }
        let by = value - u.mid;
        let mut changed = (value < u.from || value > u.to) && by.abs() >= f.least.max(f.part * u.mid);
        if i == STUTTERS {
            // One or two stutters more in a short game are chance.
            changed &= by.abs() >= rate(now, 3);
        }
        mids[i] = u.mid;
        moved[i] = if changed { by.signum() as i8 } else { 0 };
        let lower = by < 0.0;
        let change = match changed {
            false => "Similar".to_string(),
            true if f.part > 0.0 && u.mid >= 1.0 && value >= u.mid * 3.0 => format!("{:.0}x as high", value / u.mid),
            true if f.part > 0.0 && u.mid >= 1.0 => {
                format!("{:.0}% {}", by.abs() / u.mid * 100.0, if lower { "lower" } else { "higher" })
            }
            true => if lower { "Lower" } else { "Higher" }.into(),
        };
        rows.push([f.name.into(), f.show(u.mid), f.show(value), change]);
    }
    let named = [("Upscaling", upscaler as fn(&Session) -> String), ("Frame gen", generation)].map(|(name, of)| {
        let (usual, this) = (common(&before, of), of(now));
        // What was not known on one side cannot be compared.
        if usual.is_empty() || this.is_empty() {
            return None;
        }
        // With no usual setting, no setting is different.
        let differs = usual != this && usual != VARIES;
        let change = if differs { "Different" } else if usual == VARIES { "" } else { "Similar" };
        rows.push([name.into(), usual.clone(), this.clone(), change.into()]);
        differs.then_some((usual, this))
    });

    let worse = moved[FPS] < 0 || moved[LOW] < 0 || moved[STUTTERS] > 0;
    let better = moved[FPS] > 0 || moved[LOW] > 0 || moved[STUTTERS] < 0;
    let headline = match (worse, better) {
        (true, _) if moved[FPS] > 0 && moved[LOW] < 0 => "Faster than usual, but less smooth",
        (true, _) if moved[FPS] > 0 => "Faster than usual, but it stuttered more",
        (true, _) => "It ran worse than usual",
        (_, true) => "It ran better than usual",
        _ => "It ran as usual",
    };
    let with = match before.len() {
        1 => "Compared with the game before it.".into(),
        n => format!("Compared with the {n} games before it."),
    };
    let fix = worse.then(|| fix(now, &before, &moved, &mids, &named));
    Past { headline, with, rows, fix }
}

/// The likeliest reason first. These things changed at the same time, which is no proof.
fn fix(now: &Session, before: &[&Session], moved: &[i8; 7], mids: &[f32; 7], named: &[Option<(String, String)>; 2]) -> [String; 2] {
    let f = &now.facts;
    let say = |why: String, tip: &str| [why, tip.to_string()];
    let mid = |of: fn(&Session) -> f32| usual(before, of).map_or(f32::NAN, |u| u.mid);
    let busy: fn(&Session) -> f32 = |s| rate(s, s.count(Cause::Background));
    let (cpu, gpu) = (mid(|s| s.facts.cpu_ghz), mid(|s| s.facts.gpu_ghz));

    if let Some((usual, this)) = &named[1] {
        return say(format!("Frame generation: {this}, usually {usual}."), "Set it back to see if that is why.");
    }
    if let Some((usual, this)) = &named[0] {
        return say(format!("Upscaling: {this}, usually {usual}."), "Set it back to see if that is why.");
    }
    if moved[VRAM] > 0 && f.vram >= VRAM_FULL {
        return say(format!("Video memory was {:.0}% full, usually {:.0}%.", f.vram, mids[VRAM]), "Try textures one step lower.");
    }
    // A missing figure is not a number, and never counts as lower.
    if moved[HEAT] > 0 && f.gpu_ghz < gpu * 0.96 {
        return say(format!("The GPU was {:.0}° hotter and ran slower.", f.gpu_temp - mids[HEAT]), "Check its fans, and clean out the dust.");
    }
    // These make single frames slow, which hardly moves the average.
    if moved[STUTTERS] > 0 && now.count(Cause::Background) > 2 && busy(now) > 1.5 * mid(busy) {
        let (_, tip, app) = busy_app(now);
        let who = app.map_or(String::new(), |a| format!(", mostly {a}"));
        return say(format!("Apps got busy more often{who}."), &format!("{tip}."));
    }
    if moved[RAM] > 0 && f.ram >= 90.0 {
        return say(format!("RAM was {:.0}% full, usually {:.0}%.", f.ram, mids[RAM]), "Close other apps before you play.");
    }
    if moved[FPS] < 0 {
        if f.cpu_ghz < cpu * 0.85 {
            return say(format!("The CPU ran at {:.1} GHz, usually {cpu:.1}.", f.cpu_ghz), "Check the power mode in Windows, and its cooling.");
        }
        if f.steady && f.gpu < FULL && !before.iter().any(|s| s.facts.steady) {
            return say(format!("FPS stayed near {}, as with a limit.", now.average), "Check the FPS limit and V-Sync.");
        }
        if moved[GPU] > 0 {
            return say("The GPU had more to do than usual.".into(), "If a setting went up, try it one step lower.");
        }
        if moved[GPU] < 0 {
            return say("The GPU had to wait more than usual.".into(), "Try view distance or crowds one step lower.");
        }
        if f.gpu >= FULL {
            return say("The GPU was as full as usual, for fewer frames.".into(), "A higher setting or a heavier place can do this.");
        }
    }
    say("Nothing measured explains it.".into(), "Another place in the game can do this. Play again to see.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Stutter, sample};

    /// The game that is usual here: 144 FPS, 97 for the 1% low, and no stutters.
    fn game() -> Session {
        let mut s = sample::sessions().remove(0);
        s.stutters.clear();
        s
    }
    fn with(change: impl Fn(&mut Session)) -> Session {
        let mut s = game();
        change(&mut s);
        s
    }
    fn stutters(s: &mut Session, n: usize, cause: Cause, app: &str) {
        let one = || Stutter { at: 0, second: 0, cause, ms: 50, note: String::new(), tip: String::new(), app: app.into() };
        s.stutters.extend((0..n).map(|_| one()));
    }
    fn row(p: &Past, name: &str) -> [String; 4] {
        p.rows.iter().find(|r| r[0] == name).unwrap_or_else(|| panic!("no {name}")).clone()
    }
    fn why(now: &Session) -> String {
        compare(now, &[game(), game(), game()]).fix.map_or(String::new(), |f| f[0].clone())
    }

    #[test]
    fn the_same_game_again_is_as_usual() {
        let p = compare(&game(), &[game(), game()]);
        assert_eq!((p.headline, p.with.as_str(), &p.fix), ("It ran as usual", "Compared with the 2 games before it.", &None));
        assert!(p.rows.len() == 9 && p.rows.iter().all(|r| r[3] == "Similar"), "{:?}", p.rows);
    }

    #[test]
    fn a_first_or_short_game_is_not_compared() {
        let brief = with(|s| (s.seconds, s.loading) = (100, 50));
        assert_eq!(compare(&game(), &[]).headline, "Nothing to compare with yet");
        assert_eq!(compare(&brief, &[game()]).headline, "Too short to compare");
        assert_eq!(compare(&game(), &[brief]).headline, "Nothing to compare with yet");
    }

    #[test]
    fn what_is_usual_comes_from_this_players_games() {
        let slow = with(|s| s.average = 100);
        let p = compare(&slow, &[game(), game()]);
        assert_eq!(row(&p, "Average FPS"), ["Average FPS", "144", "100", "31% lower"]);
        assert_eq!(p.headline, "It ran worse than usual");
        // It differs as much from the middle one, but has been like this before.
        let p = compare(&slow, &[game(), with(|s| s.average = 98), game()]);
        assert_eq!((row(&p, "Average FPS")[3].as_str(), p.headline), ("Similar", "It ran as usual"));
        // Only the newest games count.
        let many: Vec<Session> = (0..9).map(|n| if n < GAMES { game() } else { with(|s| s.average = 50) }).collect();
        assert_eq!(row(&compare(&slow, &many), "Average FPS")[3], "31% lower");
    }

    #[test]
    fn better_and_mixed_games_are_told_apart() {
        let p = compare(&with(|s| s.average = 200), &[game()]);
        assert_eq!((p.headline, p.with.as_str(), &p.fix), ("It ran better than usual", "Compared with the game before it.", &None));
        let p = compare(&with(|s| (s.average, s.low) = (200, 50)), &[game()]);
        assert!(p.headline == "Faster than usual, but less smooth" && p.fix.is_some());
        assert_eq!(row(&compare(&with(|s| s.average = 1600), &[game()]), "Average FPS")[3], "11x as high");
    }

    #[test]
    fn more_frames_can_come_with_more_stutters() {
        let mut now = with(|s| (s.average, s.low) = (200, 130));
        stutters(&mut now, 60, Cause::Unclear, "");
        assert_eq!(compare(&now, &[game()]).headline, "Faster than usual, but it stuttered more");
    }

    #[test]
    fn a_few_stutters_are_chance() {
        let brief = |n| {
            with(|s| {
                (s.seconds, s.loading) = (120, 0);
                stutters(s, n, Cause::Unclear, "");
            })
        };
        assert_eq!(compare(&brief(2), &[game()]).headline, "It ran as usual");
        assert_eq!(compare(&brief(6), &[game()]).headline, "It ran worse than usual");
    }

    #[test]
    fn a_reason_is_something_that_changed() {
        let slow = |change: fn(&mut Session)| {
            with(|s| {
                s.average = 90;
                s.facts.vram = 80.0;
                change(s);
            })
        };
        let reason = |change: fn(&mut Session)| {
            let usual = || slow(|s| s.average = 144);
            compare(&slow(change), &[usual(), usual()]).fix.unwrap()[0].clone()
        };
        assert_eq!(reason(|s| (s.facts.maker, s.facts.times) = ("Off".into(), 1.0)), "Frame generation: Off, usually 2x.");
        assert_eq!(reason(|s| s.facts.upscaler = "XeSS".into()), "Upscaling: XeSS, usually DLSS.");
        assert_eq!(reason(|s| s.facts.vram = 98.0), "Video memory was 98% full, usually 80%.");
        assert_eq!(reason(|s| (s.facts.gpu_temp, s.facts.gpu_ghz) = (86.0, 2.2)), "The GPU was 15° hotter and ran slower.");
        assert_eq!(reason(|s| stutters(s, 20, Cause::Background, "brave.exe")), "Apps got busy more often, mostly brave.exe.");
        assert_eq!(reason(|s| s.facts.ram = 95.0), "RAM was 95% full, usually 60%.");
        assert_eq!(reason(|s| s.facts.cpu_ghz = 2.1), "The CPU ran at 2.1 GHz, usually 4.6.");
        assert_eq!(reason(|s| (s.facts.gpu, s.facts.steady) = (60.0, true)), "FPS stayed near 90, as with a limit.");
        assert_eq!(reason(|s| s.facts.gpu = 60.0), "The GPU had to wait more than usual.");
        assert_eq!(reason(|_| {}), "The GPU was as full as usual, for fewer frames.");
        // Too few stutters to matter.
        assert_eq!(reason(|s| stutters(s, 5, Cause::Background, "brave.exe")), "The GPU was as full as usual, for fewer frames.");
        // Hotter alone is not a reason while the clock is the same.
        assert_eq!(reason(|s| s.facts.gpu_temp = 84.0), "The GPU was as full as usual, for fewer frames.");
        assert_eq!(why(&with(|s| stutters(s, 60, Cause::Unclear, ""))), "Nothing measured explains it.");
    }

    #[test]
    fn a_setting_that_varies_is_no_reason() {
        let times = |times: f32| {
            with(|s| (s.facts.maker, s.facts.times) = (if times > 1.0 { format!("DLSS {times}x") } else { "Off".into() }, times))
        };
        let mut now = times(4.0);
        now.average = 90;
        let p = compare(&now, &[times(2.0), times(1.0), times(3.0)]);
        assert_eq!(row(&p, "Frame gen"), ["Frame gen", "Varies", "4x", ""]);
        assert!(!p.fix.unwrap()[0].contains("Frame generation"));
        let p = compare(&now, &[times(2.0), times(1.0), times(2.0)]);
        assert_eq!(p.fix.unwrap()[0], "Frame generation: 4x, usually 2x.");
    }

    #[test]
    fn what_was_not_measured_is_left_out() {
        let blank = || {
            with(|s| {
                let f = &mut s.facts;
                (f.gpu, f.gpu_temp, f.vram, f.ram, f.gpu_ghz, f.cpu_ghz) = (f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN);
                (f.upscaler, f.maker, f.times) = (String::new(), String::new(), 1.0);
                s.average = 60;
            })
        };
        for (now, before) in [(blank(), game()), (game(), blank()), (blank(), blank())] {
            let p = compare(&now, &[before]);
            assert_eq!(p.rows.len(), 3, "{:?}", p.rows);
        }
        assert_eq!(why(&blank()), "Nothing measured explains it.");
    }

    #[test]
    fn every_line_fits_the_window() {
        use crate::font::{Face, width};
        let long = with(|s| {
            s.average = 90;
            stutters(s, 900, Cause::Background, "SearchProtocolHost.exe");
        });
        let p = compare(&long, &[game()]);
        for line in p.fix.as_ref().unwrap() {
            assert!(width(Face::Text, 13.0, line) <= 400.0, "{line}");
        }
        for r in &p.rows {
            assert!(width(Face::Text, 13.0, &r[3]) <= 92.0, "{}", r[3]);
            assert!(width(Face::Text, 13.0, &r[0]) <= 148.0, "{}", r[0]);
        }
    }

    /// Each recording in a folder against the ones before it: set `CAL_SESSIONS` to it.
    #[test]
    #[ignore]
    fn real_recordings() {
        let Some(folder) = std::env::var_os("CAL_SESSIONS") else { return };
        let read = |e: crate::record::Entry| {
            let rec = crate::record::decode(&std::fs::read(&e.path).unwrap()).unwrap();
            (e.when, crate::analyse::analyse(&rec, &e.game, 1))
        };
        let all: Vec<_> = crate::record::list(std::path::Path::new(&folder), 100).into_iter().map(read).collect();
        for (i, (when, s)) in all.iter().enumerate() {
            let p = compare(s, all[i + 1..].iter().map(|e| &e.1).filter(|e| e.title == s.title));
            println!("\n{}, {when}: {} {} {:?}", s.title, p.headline, p.with, p.fix);
            p.rows.iter().for_each(|r| println!("    {:20} {:>8} {:>8}  {}", r[0], r[1], r[2], r[3]));
        }
    }
}
