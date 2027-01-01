// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! How a game will probably run on this PC, going by its earlier recordings. A game that was never
//! recorded gets no prediction: nothing measured here would say how heavy it is.
use crate::advice::{Limit, limit, short};
use crate::history::{FIGURES, GAMES, HEAT, LOW, STUTTERS, VRAM, generation, usual};
use crate::model::Session;

/// A prediction, ready to be shown.
#[derive(Default, Clone, PartialEq, Debug)]
pub struct Expected {
    pub game: String,
    /// Frames a second: the likeliest, and the range that most games stay in. `None` without recordings
    /// to go by.
    pub fps: Option<[u32; 3]>,
    /// What it is based on, or why there is no prediction.
    pub with: String,
    /// The name, the likeliest figure, and where it has been.
    pub rows: Vec<[String; 3]>,
    /// Worked out from what the makers recommend, and not from recordings.
    pub guess: bool,
}

/// The same game never runs the same twice: in real recordings an hour of one differed by up to a
/// quarter from the next. So a range is at least this far to both sides, and one game says less.
const AROUND: f32 = 0.25;
const AROUND_ONE: f32 = 0.35;

/// `before` has the recorded games of this title, the newest first.
pub fn predict(game: &str, before: &[Session]) -> Expected {
    let before: Vec<&Session> = before.iter().filter(|s| !short(s)).take(GAMES).collect();
    let mut out = Expected { game: game.into(), ..Expected::default() };
    let Some(fps) = usual(&before, |s| s.average as f32) else {
        out.with = "Its recordings are too short. Play it for a minute, or pick it on Steam.".into();
        return out;
    };
    let around = if before.len() == 1 { AROUND_ONE } else { AROUND };
    out.fps = Some([fps.mid, fps.from.min(fps.mid * (1.0 - around)), fps.to.max(fps.mid * (1.0 + around))].map(|v| v.round() as u32));
    out.with = match before.len() {
        1 => "From one recorded game, so this is rough.".into(),
        n if fps.to >= fps.from * 2.0 => format!("From your last {n} games of it. They varied a lot, so this is rough."),
        n => format!("From your last {n} games of it."),
    };

    let plural = |n: usize| if n == 1 { "1 game".to_string() } else { format!("{n} games") };
    for f in [LOW, STUTTERS, HEAT, VRAM].map(|i| &FIGURES[i]) {
        let Some(u) = usual(&before, f.of) else { continue };
        let (from, to) = (f.show(u.from), f.show(u.to));
        out.rows.push([f.name.into(), f.show(u.mid), if from == to { String::new() } else { format!("{from} to {to}") }]);
    }
    let limits: Vec<Limit> = before.iter().map(|s| limit(s)).collect();
    let most = |l: Limit| limits.iter().filter(|o| **o == l).count() * 2 > limits.len();
    let held = [(Limit::Gpu, "The GPU"), (Limit::Cpu, "The CPU"), (Limit::Cap, "An FPS limit")].into_iter().find(|l| most(l.0));
    if let Some((_, name)) = held {
        out.rows.push(["Held back by".into(), name.into(), String::new()]);
    }
    // How many frames are generated changes the average more than anything else.
    let mut ways: Vec<String> = before.iter().map(|s| generation(s)).filter(|g| !g.is_empty()).collect();
    ways.sort();
    ways.dedup();
    if ways.len() > 1 {
        // "Off" comes last by its letters, and first by its sense.
        ways.sort_by_key(|w| w != "Off");
        for way in ways.iter().take(4) {
            let same: Vec<&Session> = before.iter().copied().filter(|s| generation(s) == *way).collect();
            let name = if way == "Off" { "FPS, no frame gen".into() } else { format!("FPS, {way} frame gen") };
            let mid = usual(&same, |s| s.average as f32).map_or(0.0, |u| u.mid);
            out.rows.push([name, format!("{mid:.0}"), plural(same.len())]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::sample;

    fn game(average: u32, maker: &str, times: f32) -> Session {
        let mut s = sample::sessions().remove(0);
        (s.average, s.facts.maker, s.facts.times) = (average, maker.into(), times);
        s
    }
    fn row<'a>(e: &'a Expected, name: &str) -> Option<&'a [String; 3]> {
        e.rows.iter().find(|r| r[0] == name)
    }

    #[test]
    fn the_middle_game_is_the_likeliest() {
        let e = predict("A", &[game(140, "", 1.0), game(219, "", 1.0), game(184, "", 1.0)]);
        assert_eq!((e.fps, e.with.as_str()), (Some([184, 138, 230]), "From your last 3 games of it."));
        assert_eq!(row(&e, "1% low").unwrap()[1..], ["97".to_string(), String::new()]);
        assert_eq!(row(&e, "Held back by").unwrap()[1], "The GPU");
        assert!(row(&e, "FPS, no frame gen").is_none());
    }

    #[test]
    fn few_games_give_a_wide_range() {
        let e = predict("A", &[game(100, "", 1.0)]);
        assert_eq!((e.fps, e.with.as_str()), (Some([100, 65, 135]), "From one recorded game, so this is rough."));
        assert_eq!(predict("A", &[game(100, "", 1.0), game(102, "", 1.0)]).fps, Some([101, 76, 126]));
        let wild = predict("A", &[game(600, "", 1.0), game(200, "", 1.0)]);
        assert_eq!(wild.fps, Some([400, 200, 600]));
        assert!(wild.with.ends_with("so this is rough.") && crate::font::width(crate::font::Face::Text, 13.0, &wild.with) <= 400.0, "{}", wild.with);
        // Old games no longer count.
        let many: Vec<Session> = (0..9).map(|i| game(if i < GAMES { 100 } else { 10 }, "", 1.0)).collect();
        assert_eq!(predict("A", &many).fps, Some([100, 75, 125]));
    }

    #[test]
    fn frame_generation_is_predicted_apart() {
        let e = predict("A", &[game(219, "DLSS 2x", 2.0), game(175, "Off", 1.0), game(185, "Off", 1.0)]);
        let all: Vec<_> = e.rows.iter().filter(|r| r[0].starts_with("FPS")).map(|r| r.join("|")).collect();
        assert_eq!(all, ["FPS, no frame gen|180|2 games", "FPS, 2x frame gen|219|1 game"]);
    }

    #[test]
    fn without_enough_play_there_is_no_prediction() {
        let mut brief = game(100, "", 1.0);
        (brief.seconds, brief.loading) = (80, 40);
        for before in [vec![], vec![brief]] {
            let e = predict("A", &before);
            assert!(e.fps.is_none() && e.rows.is_empty() && !e.with.is_empty());
        }
    }

    /// Predicts each recording in a folder from the ones before it: set `CAL_SESSIONS` to it.
    #[test]
    #[ignore]
    fn real_recordings() {
        let Some(folder) = std::env::var_os("CAL_SESSIONS") else { return };
        let read = |e: crate::record::Entry| {
            let rec = crate::record::decode(&std::fs::read(&e.path).unwrap()).unwrap();
            crate::analyse::analyse(&rec, &e.game, 1)
        };
        let mut left: Vec<Session> = crate::record::list(std::path::Path::new(&folder), 100).into_iter().map(read).collect();
        while let Some(title) = left.first().map(|s| s.title.clone()) {
            let (mut same, others): (Vec<_>, Vec<_>) = left.into_iter().partition(|o| o.title == title);
            left = others;
            let e = predict(&title, &same);
            println!("\n{title}, next time: {:?} {} {:?}", e.fps, e.with, e.rows);
            while !same.is_empty() {
                let s = same.remove(0);
                if let (false, Some([mid, from, to])) = (short(&s), predict(&title, &same).fps) {
                    let hit = if (from..=to).contains(&s.average) { "inside" } else { "OUTSIDE" };
                    println!("    {mid} ({from} to {to}) was predicted, and it ran at {}: {hit}", s.average);
                }
            }
        }
    }
}
