// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Searches all games on Steam, and guesses how one that was never recorded will run: from the
//! graphics card that its makers recommend, next to the one in this PC. Steam is only asked when the
//! user searches, and only gets what was typed and which game was chosen.
use crate::cards::{self, Card};
use crate::expect::Expected;
use crate::font;
use crate::json::Json;
use crate::web;

const SITE: &str = "store.steampowered.com";

/// A game on Steam.
#[derive(Clone, PartialEq, Debug)]
pub struct Title {
    pub id: usize,
    pub name: String,
}

/// How it stands with the search.
#[derive(Clone, PartialEq, Debug, Default)]
pub enum Steam {
    #[default]
    Unasked,
    Asking,
    Found(Vec<Title>),
    Failed,
}

/// What to ask Steam for.
#[derive(Clone, PartialEq, Debug)]
pub enum Ask {
    Search(String),
    Specs(Title),
}

/// What came of it.
#[derive(Clone, PartialEq, Debug)]
pub enum Answer {
    Search(Steam),
    Specs(Expected),
}

/// What this PC has.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Pc {
    /// The names of its graphics cards.
    pub cards: Vec<String>,
    pub screen: (u32, u32),
}

/// Asks Steam, which can take several seconds.
pub fn ask(what: &Ask, pc: impl FnOnce() -> Pc) -> Answer {
    let json = |path: &str| web::get(SITE, path, "Accept: application/json");
    match what {
        Ask::Search(text) => {
            let found = json(&format!("/api/storesearch/?term={}&l=english&cc=us", encode(text)));
            Answer::Search(found.and_then(|j| titles(&j)).map_or(Steam::Failed, Steam::Found))
        }
        Ask::Specs(t) => {
            let found = json(&format!("/api/appdetails?appids={}&l=english&filters=basic", t.id));
            Answer::Specs(match found.and_then(|j| specs(&j, t.id)) {
                Some(specs) => guess(&t.name, &specs, &pc()),
                None => none(&t.name, "Steam did not answer. Try again in a moment."),
            })
        }
    }
}

/// Text that is safe inside an address.
fn encode(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn titles(json: &str) -> Option<Vec<Title>> {
    let json = Json::parse(json)?;
    let Json::List(items) = json.get("items") else { return None };
    let title = |i: &Json| {
        if *i.get("platforms").get("windows") == Json::Bool(false) {
            return None;
        }
        // Names are made by others, and only what the font has can be shown.
        let name: String = i.get("name").text()?.chars().filter(|&c| font::has(c)).take(80).collect();
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        Some(Title { id: i.get("id").whole()?, name }).filter(|t| !t.name.is_empty())
    };
    Some(items.iter().filter_map(title).take(20).collect())
}

/// What the makers say a game needs.
#[derive(Clone, PartialEq, Debug, Default)]
struct Specs {
    minimum: String,
    recommended: String,
}

fn specs(json: &str, id: usize) -> Option<Specs> {
    let json = Json::parse(json)?;
    let app = json.get(&id.to_string());
    if !app.get("success").is_true() {
        return None;
    }
    let all = app.get("data").get("pc_requirements");
    let text = |name: &str| all.get(name).text().map(plain).unwrap_or_default();
    Some(Specs { minimum: text("minimum"), recommended: text("recommended") })
}

/// The text of a piece of a web page, with each item on its own line.
fn plain(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some((before, tag)) = rest.split_once('<') {
        out += before;
        let Some((name, after)) = tag.split_once('>') else { return out };
        let name = name.trim_start_matches('/').to_lowercase();
        if matches!(name.split([' ', '/']).next(), Some("br" | "li" | "ul" | "p")) {
            out.push('\n');
        }
        rest = after;
    }
    out += rest;
    out.replace("&nbsp;", " ").replace("&reg;", "").replace("&trade;", "").replace("&amp;", "&")
}

/// The graphics cards that a game asks for.
fn wanted(text: &str) -> Vec<Card> {
    let about = |l: &&str| {
        let l = l.trim_start().to_lowercase();
        l.starts_with("graphics") || l.starts_with("video")
    };
    text.lines().filter(about).flat_map(cards::find).collect()
}

/// The picture height and frame rate that the makers had in mind, if they say so, as in "1080p/60 fps".
fn target(text: &str) -> (Option<u32>, Option<u32>) {
    let text = text.to_lowercase();
    let before = |mark: &str, fits: fn(u32) -> bool| {
        text.match_indices(mark).find_map(|(i, _)| {
            let head = text[..i].trim_end();
            let digits = head.bytes().rev().take_while(u8::is_ascii_digit).count();
            head[head.len() - digits..].parse().ok().filter(|&n| fits(n))
        })
    };
    let height = before("p", |h| [720, 900, 1080, 1440, 2160].contains(&h));
    (height.or_else(|| before("k", |k| k == 4).map(|_| 2160)), before("fps", |f| (24..=240).contains(&f)))
}

/// What makers mean when they do not say it.
const USUAL: (u32, u32) = (1080, 60);
/// The least that a game needs is for low settings.
const LEAST: (u32, u32) = (1080, 30);
/// A screen with four times the pixels does not take four times as long, because a part of the work
/// for each frame stays the same.
const PIXELS: f32 = 0.55;
/// How far off such a guess easily is.
const AROUND: [f32; 2] = [0.6, 1.6];
/// Above this the processor or the game itself is the limit, and not the graphics card.
const FAST: f32 = 240.0;

fn none(game: &str, why: &str) -> Expected {
    Expected { game: game.into(), with: why.into(), ..Expected::default() }
}

fn guess(game: &str, specs: &Specs, pc: &Pc) -> Expected {
    let Some(own) = pc.cards.iter().flat_map(|c| cards::find(c)).max_by(|a, b| a.speed.total_cmp(&b.speed)) else {
        return none(game, "PerfDiag does not know how fast your graphics card is.");
    };
    let (best, least) = (wanted(&specs.recommended), wanted(&specs.minimum));
    let (cards, text, usual, low) =
        if best.is_empty() { (least, &specs.minimum, LEAST, true) } else { (best, &specs.recommended, USUAL, false) };
    let Some(first) = cards.first() else {
        return none(game, "Steam does not say which graphics card it needs.");
    };
    // Makers name cards of AMD, Intel and NVIDIA that are not equally fast, so this takes the middle.
    let asked = (cards.iter().map(|c| c.speed.ln()).sum::<f32>() / cards.len() as f32).exp();
    let said = target(text);
    let (height, rate) = (said.0.unwrap_or(usual.0), said.1.unwrap_or(usual.1));
    let screen = if pc.screen.0 > 0 && pc.screen.1 > 0 { pc.screen } else { (1920, 1080) };
    let pixels = screen.0 as f32 * screen.1 as f32 / (height as f32 * height as f32 * 16.0 / 9.0);
    let raw = rate as f32 * own.speed / asked / pixels.powf(PIXELS);
    let fps = raw.min(FAST);

    let row = |name: &str, what: String| [name.to_string(), what, String::new()];
    let assumed = if said.0.is_none() || said.1.is_none() { " (assumed)" } else { "" };
    Expected {
        game: game.into(),
        fps: Some([fps, fps * AROUND[0], (raw * AROUND[1]).min(FAST)].map(|v| v.round().max(1.0) as u32)),
        with: if raw > FAST {
            "A rough guess. The CPU or the game itself may limit it.".into()
        } else {
            "A rough guess. Record the game to get real figures.".into()
        },
        rows: vec![
            row(if low { "Steam's minimum" } else { "Steam recommends" }, first.name.clone()),
            row("Which is for", format!("{height}p at {rate} FPS{assumed}")),
            row("Your card", own.name),
            row("Your screen", format!("{} x {}", screen.0, screen.1)),
            row("Settings", if low { "Low" } else { "High" }.into()),
            row("Upscaling, frame gen", "Off".into()),
        ],
        guess: true,
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn pc(card: &str, screen: (u32, u32)) -> Pc {
        Pc { cards: vec!["AMD Radeon(TM) Graphics".into(), card.into()], screen }
    }

    const HD: (u32, u32) = (1920, 1080);

    fn asks(graphics: &str, notes: &str) -> Specs {
        Specs { minimum: String::new(), recommended: format!("Memory: 16 GB RAM\nGraphics: {graphics}\nAdditional Notes: {notes}") }
    }

    /// A guess to look at in pictures.
    pub fn sample() -> Expected {
        guess("Hogwarts Legacy", &asks("NVIDIA GeForce 1080 Ti or AMD Radeon RX 5700 XT", ""), &pc("NVIDIA GeForce RTX 5070", (2560, 1440)))
    }

    #[test]
    fn the_answers_of_steam_are_understood() {
        let found = titles(
            r#"{"total":3,"items":[{"type":"app","name":"Portal  2","id":620,"platforms":{"windows":true}},
            {"name":"Only For Mac","id":5,"platforms":{"windows":false}},{"name":"ELDEN RING™","id":1245620},{"id":7},{"name":"漢","id":8}]}"#,
        );
        let found = found.unwrap();
        assert_eq!(found[0], Title { id: 620, name: "Portal 2".into() });
        assert!(found.len() == 2 && found[1].name.starts_with("ELDEN RING"), "{found:?}");
        assert_eq!(titles(r#"{"total":0,"items":[]}"#), Some(vec![]));
        for wrong in ["", "null", "<html>", r#"{"items":5}"#] {
            assert_eq!(titles(wrong), None, "{wrong}");
        }

        let json = r#"{"990080":{"success":true,"data":{"name":"x","pc_requirements":{"minimum":"<strong>Minimum:<\/strong><br><ul class=\"bb_ul\"><li><strong>Graphics:<\/strong> GTX 960 4GB<br><\/li><\/ul>",
            "recommended":"<ul><li><strong>Processor:<\/strong> Intel Core i7-8700<br><\/li><li><strong>Graphics:<\/strong> NVIDIA&reg; GeForce 1080 Ti<br \/><\/li><li><strong>Additional Notes:<\/strong> SSD, 1080p\/60 fps<\/li><\/ul>"}}}}"#;
        let s = specs(json, 990080).unwrap();
        assert_eq!(wanted(&s.recommended).iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["GTX 1080 Ti"]);
        assert_eq!((wanted(&s.minimum)[0].name.as_str(), target(&s.recommended)), ("GTX 960", (Some(1080), Some(60))));
        assert_eq!(specs(json, 1), None);
        assert_eq!(specs(r#"{"1":{"success":false}}"#, 1), None);
        assert_eq!(specs(r#"{"1":{"success":true,"data":{"pc_requirements":[]}}}"#, 1), Some(Specs::default()), "a game without any");
    }

    #[test]
    fn what_makers_aim_for_is_read() {
        for (text, out) in [
            ("SSD, 1080p/60 fps, High Quality", (Some(1080), Some(60))),
            ("1440p @ 60FPS", (Some(1440), Some(60))),
            ("4K 120 fps", (Some(2160), Some(120))),
            ("Up to 30 fps", (None, Some(30))),
            ("3.2 GHz, 16 GB, 1000 fps, 5p", (None, None)),
            ("é60 fps", (None, Some(60))),
            ("", (None, None)),
        ] {
            assert_eq!(target(text), out, "{text}");
        }
    }

    #[test]
    fn a_guess_follows_the_card_and_the_screen() {
        let fps = |s: &Specs, pc: &Pc| guess("A", s, pc).fps.unwrap();
        let s = asks("GTX 1080 Ti", "");
        assert_eq!(fps(&s, &pc("GeForce GTX 1080 Ti", HD)), [60, 36, 96], "the card that it asks for");
        let better = fps(&s, &pc("GeForce RTX 5070", HD))[0];
        let larger = fps(&s, &pc("GeForce RTX 5070", (2560, 1440)))[0];
        let largest = fps(&s, &pc("GeForce RTX 5070", (3840, 2160)))[0];
        assert!(better > 100 && better > larger && larger > largest && largest > better / 4, "{better} {larger} {largest}");
        assert!(fps(&asks("GTX 1080 Ti", "1440p/60 fps"), &pc("GeForce RTX 5070", HD))[0] > better);
        // An old game does not run at a thousand frames a second.
        let old = guess("A", &asks("GTX 660", ""), &pc("GeForce RTX 5090", HD));
        assert_eq!(old.fps, Some([240, 144, 240]));
        assert!(old.with.contains("CPU") && old.guess);
    }

    #[test]
    fn without_enough_to_go_by_there_is_no_guess() {
        let own = pc("GeForce RTX 5070", HD);
        assert_eq!(guess("A", &asks("DirectX 11 with 1 GB", ""), &own).fps, None);
        assert_eq!(guess("A", &Specs::default(), &own).fps, None);
        assert_eq!(guess("A", &asks("GTX 1060", ""), &pc("Some New Card 77", HD)).fps, None);
        let low = Specs { minimum: "Graphics: GTX 1080 Ti".into(), recommended: String::new() };
        let low = guess("A", &low, &pc("GTX 1080 Ti", (0, 0)));
        assert_eq!((low.fps.unwrap()[0], low.rows[4][1].as_str()), (30, "Low"));
    }

    #[test]
    fn what_is_typed_cannot_change_the_address() {
        assert_eq!(encode("a b&cc=é/#?"), "a%20b%26cc%3D%C3%A9%2F%23%3F");
    }

    /// Asks the real Steam about the games in `CAL_GAMES`, for the card in `CAL_CARD` at 1440p.
    #[test]
    #[ignore]
    fn steam_answers() {
        let card = std::env::var("CAL_CARD").unwrap_or("GeForce RTX 5070".into());
        for game in std::env::var("CAL_GAMES").unwrap_or("hogwarts legacy".into()).split(',') {
            let Answer::Search(Steam::Found(all)) = ask(&Ask::Search(game.into()), Pc::default) else { panic!("no answer to {game}") };
            let Some(t) = all.first() else {
                println!("{game}: not found");
                continue;
            };
            let Answer::Specs(e) = ask(&Ask::Specs(t.clone()), || pc(&card, (2560, 1440))) else { panic!() };
            println!("{} ({} found): {:?} {} | {}", t.name, all.len(), e.fps, e.with, e.rows.iter().map(|r| r[1].as_str()).collect::<Vec<_>>().join(", "));
        }
    }
}
