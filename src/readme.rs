// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Draws the pictures in README.md with the app's own renderer, fonts and screens.
//! Run it after a change to the look or the version: `.\build.ps1 test readme -- --ignored`
use crate::app::{Act, App, HEIGHT, Options, Screen, WIDTH};
use crate::font::{Face, width};
use crate::model::{BUILT_IN, CORAL, Cfg, Family, Font, LIGHTS, THEMES, built_in, sample};
use crate::overlay::Plan;
use crate::paint::{Canvas, LOGO, Rect};
use crate::view;

const W: f32 = 880.0;
const LEFT: f32 = 36.0;
const RIGHT: f32 = W - LEFT;
const WIDE: f32 = RIGHT - LEFT;
const GAP: f32 = 16.0;
const SCALE: f32 = 2.0;

const PANEL: u32 = 0x151617;
const LINE: u32 = 0x2a2c2e;
const EDGE: u32 = 0x4a4d50;
const CALM: u32 = 0x686b6e;
const MUTED: u32 = 0xa3a5a7;
const LIT: u32 = 0xf4f4f4;

fn panel(w: f32, h: f32) -> Canvas {
    let mut c = Canvas::new((w * SCALE) as i32, (h * SCALE) as i32, SCALE, None);
    let all = Rect::new(0.0, 0.0, w, h);
    c.round(all, 12.0, PANEL, 255);
    c.frame(all, 12.0, 1.0, LINE);
    c
}

/// Dot lettering, then a line of dots with the stutter spike.
fn head(c: &mut Canvas, name: &str) {
    const STEP: f32 = 10.0;
    let start = c.text(Face::Dots, 36.0, LEFT, 48.0, name, LIT) + 20.0;
    let count = ((RIGHT - start) / STEP) as usize;
    for i in 0..count {
        let tall = [1, 2, 5, 2, 1].get((i + 9).wrapping_sub(count)).copied().unwrap_or(1);
        for row in 0..tall {
            let (r, ink) = if tall > 1 { (2.9, LIT) } else { (1.5, EDGE) };
            c.circle(start + (i as f32 + 0.5) * STEP, 60.0 - row as f32 * 7.6, r, ink);
        }
    }
}

fn say(c: &mut Canvas, size: f32, x: f32, mid: f32, s: &str, ink: u32) -> f32 {
    c.text(Face::Text, size, x, mid, s, ink)
}

/// Writes lines no wider than `max`, and returns the middle of the line after them.
fn wrap(c: &mut Canvas, size: f32, x: f32, mut mid: f32, max: f32, s: &str, ink: u32) -> f32 {
    let mut line = String::new();
    for word in s.split(' ') {
        let longer = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        if width(Face::Text, size, &longer) > max {
            say(c, size, x, mid, &line, ink);
            mid += size * 1.45;
            line = word.into();
        } else {
            line = longer;
        }
    }
    say(c, size, x, mid, &line, ink);
    mid + size * 1.45
}

/// The overlay over a landscape, as in the app's preview.
fn scene(c: &mut Canvas, r: Rect, cfg: &Cfg, most: f32) {
    play(c, r, cfg, most);
    c.corners(r, 6.0, PANEL);
}

fn play(c: &mut Canvas, r: Rect, cfg: &Cfg, most: f32) {
    view::scene(c, r);
    let live = sample::live();
    let plan = Plan::new(cfg, &live).unwrap();
    let area = r.grow(-10.0);
    let em = most.min(area.h / plan.h).min(area.w / plan.w);
    let x = area.x + (area.w - plan.w * em) * cfg.x as f32 / 100.0;
    let y = area.y + (area.h - plan.h * em) * cfg.y as f32 / 100.0;
    let block = plan.draw(cfg, &live, em, SCALE);
    c.blit(&block, (x * SCALE).round() as i32, (y * SCALE).round() as i32, cfg.seen as u32 * 255 / 100);
}

fn banner() -> Canvas {
    let mut c = panel(W, 330.0);
    c.text(Face::Dots, 82.0, LEFT, 82.0, "Cal - PerfDiag", LIT);
    say(&mut c, 21.0, LEFT, 146.0, "A tiny Windows app, written entirely in Rust.", LIT);
    say(&mut c, 21.0, LEFT, 176.0, "Finds your game, records how it runs and explains its stutters.", MUTED);
    c.text_right(Face::Dots, 24.0, RIGHT, 146.0, env!("CARGO_PKG_VERSION"), LIT);
    timeline(&mut c, 303.0);
    c
}

/// A session as the report shows it, with one stutter chosen.
fn timeline(c: &mut Canvas, bottom: f32) {
    let step = WIDE / 80.0;
    for col in 0..80 {
        let tall = match col {
            8 | 40 => 4,
            16 | 32 | 48 => 3,
            23 => 6,
            56 => 10,
            64 | 72 => 5,
            _ => 1 + usize::from(col * 7 % 5 == 0),
        };
        for row in 0..10 {
            let ink = if tall == 10 { CORAL } else if tall > 2 { LIT } else { CALM };
            let (r, ink) = if row < tall { (3.4, ink) } else { (1.2, LINE) };
            c.circle(LEFT + (col as f32 + 0.5) * step, bottom - row as f32 * step, r, ink);
        }
    }
}

/// The top of the release notes.
fn release() -> Canvas {
    let mut c = panel(W, 330.0);
    let end = c.text(Face::Dots, 118.0, LEFT, 100.0, env!("CARGO_PKG_VERSION"), LIT);
    c.text(Face::Dots, 32.0, end + 20.0, 76.0, "Cal - PerfDiag", LIT);
    wrap(&mut c, 19.0, end + 20.0, 116.0, RIGHT - end - 20.0, "Finds your game, records how it runs and explains its stutters. Written in pure Rust.", MUTED);
    timeline(&mut c, 303.0);
    c
}

/// A cross, as on a window's close button.
fn cross(c: &mut Canvas, x: f32, y: f32, size: f32, ink: u32) {
    c.line(&[(x - size, y - size), (x + size, y + size)], 1.3, ink);
    c.line(&[(x + size, y - size), (x - size, y + size)], 1.3, ink);
}

fn logo(c: &mut Canvas, x: f32, y: f32, step: f32, ink: u32) {
    for (row, bits) in LOGO.iter().enumerate() {
        for col in (0..13).filter(|col| bits >> col & 1 == 1) {
            c.circle(x + (col as f32 - 6.0) * step, y + (row as f32 - 3.5) * step, step * 0.55, ink);
        }
    }
}

/// What changed in this version.
fn news() -> Canvas {
    const DESK: u32 = 0x23282b;
    const BAR: u32 = 0x1b1d1f;
    let mut c = panel(W, 404.0);
    head(&mut c, concat!("New in ", env!("CARGO_PKG_VERSION")));
    let w = (WIDE - GAP) / 2.0;
    let left = Rect::new(LEFT, 94.0, w, 190.0);
    let right = Rect::new(LEFT + w + GAP, 94.0, w, 190.0);
    c.fill(left, DESK);
    c.fill(right, DESK);

    // A game in a window, with the overlay inside it.
    let game = Rect::new(left.x + 50.0, left.y + 16.0, w - 100.0, 158.0);
    c.fill(game, BAR);
    say(&mut c, 12.0, game.x + 10.0, game.y + 11.0, "Your game", MUTED);
    cross(&mut c, game.right() - 13.0, game.y + 11.0, 3.5, MUTED);
    let cfg = Cfg { x: 0, y: 0, ..built_in(1) };
    play(&mut c, Rect::new(game.x, game.y + 22.0, game.w, game.h - 22.0), &cfg, 12.0);
    c.frame(game, 0.0, 1.0, EDGE);

    // The app's window has closed to the icon by the clock.
    let bar = Rect::new(right.x, right.bottom() - 34.0, w, 34.0);
    let (icon, close) = ((right.x + 282.0, bar.mid()), (right.x + 206.0, right.y + 30.0));
    let window = Rect::new(right.x + 20.0, right.y + 18.0, 200.0, 118.0);
    c.frame(window, 6.0, 1.0, CALM);
    c.rule(window.x, window.y + 24.0, window.w, 1.0, EDGE);
    logo(&mut c, window.x + 18.0, close.1, 1.3, MUTED);
    say(&mut c, 12.0, window.x + 34.0, close.1, "Cal - PerfDiag", MUTED);
    c.fill(bar, BAR);
    for i in 1..11 {
        let t = i as f32 / 12.0;
        let across = |a: f32, b: f32| a + (b - a) * t;
        c.circle(across(close.0, icon.0), across(close.1, icon.1), 1.6, CALM);
    }
    cross(&mut c, close.0, close.1, 5.0, LIT);
    c.round(Rect::new(icon.0 - 14.0, icon.1 - 13.0, 28.0, 26.0), 4.0, 0x34383b, 255);
    logo(&mut c, icon.0, icon.1, 1.5, LIT);
    say(&mut c, 13.0, right.right() - 52.0, icon.1, "20:45", MUTED);
    let menu = Rect::new(icon.0 + 14.0, bar.y - 74.0, 84.0, 64.0);
    c.round(menu, 5.0, 0x2f3336, 255);
    c.frame(menu, 5.0, 1.0, EDGE);
    say(&mut c, 14.0, menu.x + 14.0, menu.y + 18.0, "Open", LIT);
    say(&mut c, 14.0, menu.x + 14.0, menu.y + 46.0, "Quit", LIT);

    let cards = [
        (left, "Made for windowed games", "The overlay now sits inside the game's window, and follows when you move it."),
        (right, "Close it, and it keeps going", "It waits by the clock, ready for your next game. One switch in Settings turns this off."),
    ];
    for (r, title, text) in cards {
        c.corners(r, 6.0, PANEL);
        say(&mut c, 21.0, r.x, r.bottom() + 28.0, title, LIT);
        wrap(&mut c, 16.0, r.x, r.bottom() + 58.0, w - 10.0, text, MUTED);
    }
    c
}

fn button(name: &str, main: bool) -> Canvas {
    let (w, h) = (280.0, 68.0);
    let mut c = if main { Canvas::new((w * SCALE) as i32, (h * SCALE) as i32, SCALE, None) } else { panel(w, h) };
    if main {
        let all = Rect::new(0.0, 0.0, w, h);
        c.round(all, 12.0, LIT, 255);
        c.frame(all, 12.0, 1.0, 0xbfc1c3);
    }
    let x = (w - width(Face::Dots, 28.0, name)) / 2.0;
    c.text(Face::Dots, 28.0, x, h / 2.0, name, if main { PANEL } else { LIT });
    c
}

fn rust() -> Canvas {
    let mut c = panel(W, 212.0);
    head(&mut c, "Pure Rust");
    let facts = [
        ("100%", "of the app is Rust, even the renderer"),
        ("1", "library in the exe, windows-sys"),
        ("738 KB","for one portable exe"),
        ("<7 MB", "of RAM while it records"),
        ("0.2%", "of the CPU while it records"),
    ];
    for (i, (big, small)) in facts.into_iter().enumerate() {
        let x = LEFT + i as f32 * WIDE / 5.0;
        c.text(Face::Dots, 36.0, x, 114.0, big, LIT);
        wrap(&mut c, 16.0, x, 150.0, WIDE / 5.0 - 14.0, small, MUTED);
    }
    c
}

fn does() -> Canvas {
    let mut c = panel(W, 348.0);
    head(&mut c, "What it does");
    let cards = [
        ("Finds the game", "In about two seconds, in a window, borderless or fullscreen."),
        ("Measures it", "FPS, 1% and 0.1% lows, CPU, RAM, disk, and GPU use, heat, clock, power and memory."),
        ("Explains each stutter", "A background app, full memory, slow storage, heat, or a CPU or GPU limit. It says so when the cause is unclear."),
        ("Stays out of the way", "No installer, driver or account. Nothing is injected into the game. Close it, and it waits by the clock."),
    ];
    for (i, (title, text)) in cards.into_iter().enumerate() {
        let (x, y) = (LEFT + (i % 2) as f32 * (WIDE + 32.0) / 2.0, 108.0 + (i / 2) as f32 * 112.0);
        c.circle(x + 5.0, y, 5.0, LIT);
        say(&mut c, 22.0, x + 24.0, y, title, LIT);
        wrap(&mut c, 17.0, x + 24.0, y + 32.0, (WIDE - 32.0) / 2.0 - 24.0, text, MUTED);
    }
    c
}

fn screens() -> Canvas {
    let shown: [fn(&mut App); 4] = [
        |a| a.act(Act::Go(Screen::Live)),
        |_| {},
        |a| a.act(Act::Go(Screen::Overlay)),
        |a| a.act(Act::New),
    ];
    let w = (WIDE - GAP) / 2.0;
    let k = w / WIDTH;
    let h = HEIGHT * k;
    let mut c = panel(W, 94.0 + h * 2.0 + GAP + 56.0);
    head(&mut c, "Screens");
    for (i, set) in shown.into_iter().enumerate() {
        let mut app = App::sample(Options::default());
        let scale = SCALE * k;
        let mut one = Canvas::new((w * SCALE) as i32, (h * SCALE) as i32, scale, Some(view::back(&app)));
        app.frame = view::draw(&app, &mut one);
        set(&mut app);
        one.px.fill(0xff00_0000 | view::back(&app));
        view::draw(&app, &mut one);
        let (x, y) = (LEFT + (i % 2) as f32 * (w + GAP), 94.0 + (i / 2) as f32 * (h + GAP));
        c.blit(&one, (x * SCALE) as i32, (y * SCALE) as i32, 255);
        let r = Rect::new(x, y, w, h);
        c.corners(r, 8.0, PANEL);
        c.frame(r, 8.0, 1.0, 0x3a3c3e);
    }
    say(&mut c, 15.0, LEFT, 94.0 + h * 2.0 + GAP + 28.0, "Drawn by the app itself, with sample data.", MUTED);
    c
}

fn overlay() -> Canvas {
    let mut c = panel(W, 566.0);
    head(&mut c, "Overlay");
    let w = (WIDE - GAP) / 2.0;
    for (i, (name, about)) in BUILT_IN.into_iter().enumerate() {
        let r = Rect::new(LEFT + (i % 2) as f32 * (w + GAP), 94.0 + (i / 2) as f32 * 232.0, w, 178.0);
        let most = [13.0, 18.0, 22.0, 44.0][i];
        scene(&mut c, r, &built_in(i), most);
        let end = say(&mut c, 20.0, r.x, r.bottom() + 24.0, name, LIT);
        say(&mut c, 16.0, end + 14.0, r.bottom() + 25.0, about, MUTED);
    }
    c
}

fn yours() -> Canvas {
    let mut c = panel(W, 392.0);
    head(&mut c, "Make it yours");
    let own = Cfg {
        font: Family::new("Consolas").map_or(Font::Plain, Font::Installed),
        bold: true,
        outline: true,
        back: 0,
        colours: [LIGHTS[4], LIGHTS[0], LIGHTS[2], LIGHTS[1], 0xffffff, CORAL, 0x0c0d0e],
        ..built_in(1)
    };
    let looks = [
        (THEMES[0].0, "Grey and white", Cfg { colours: THEMES[0].1, ..built_in(1) }),
        (THEMES[1].0, "A colour for each group", Cfg { colours: THEMES[1].1, ..built_in(1) }),
        ("Your own", "Any font, any colour", own),
    ];
    let w = ((WIDE - GAP * 2.0) / 3.0).floor();
    for (i, (name, about, cfg)) in looks.into_iter().enumerate() {
        let r = Rect::new(LEFT + i as f32 * (w + GAP), 94.0, w, 176.0);
        scene(&mut c, r, &cfg, 17.0);
        say(&mut c, 20.0, r.x, r.bottom() + 24.0, name, LIT);
        say(&mut c, 16.0, r.x, r.bottom() + 48.0, about, MUTED);
    }
    say(&mut c, 17.0, LEFT, 358.0, "Size, spacing, corners, columns, position and order too.", MUTED);
    for (i, ink) in LIGHTS.into_iter().rev().enumerate() {
        c.circle(RIGHT - 9.0 - i as f32 * 30.0, 358.0, 8.0, ink);
    }
    c
}

fn usage() -> Canvas {
    let mut c = panel(W, 452.0);
    head(&mut c, "Use it");
    let steps = [
        ("Open it", "Run Cal-PerfDiag.exe and allow admin rights, which reading frame times needs."),
        ("Play", "Leave it running. The overlay shows over windowed and borderless games."),
        ("Read the report", "Close the game to see where it stuttered, and why."),
    ];
    let w = WIDE / 3.0;
    for (i, (title, text)) in steps.into_iter().enumerate() {
        let x = LEFT + i as f32 * w;
        c.text(Face::Dots, 46.0, x, 118.0, &(i + 1).to_string(), LIT);
        say(&mut c, 21.0, x + 42.0, 118.0, title, LIT);
        wrap(&mut c, 16.0, x, 156.0, w - 26.0, text, MUTED);
    }
    c.rule(LEFT, 250.0, WIDE, 1.0, LINE);
    let keys = [("O", "Show or hide the overlay"), ("P", "Next preset"), ("M", "Unlock the overlay to drag it, or lock it")];
    for (i, (key, does)) in keys.into_iter().enumerate() {
        let (mut x, mid) = (LEFT, 282.0 + i as f32 * 42.0);
        for cap in ["Ctrl", "Shift", key] {
            let r = Rect::new(x, mid - 15.0, width(Face::Text, 16.0, cap) + 22.0, 30.0);
            c.frame(r, 5.0, 1.0, EDGE);
            say(&mut c, 16.0, x + 11.0, mid, cap, LIT);
            x = r.right() + 8.0;
        }
        say(&mut c, 17.0, LEFT + 190.0, mid, does, MUTED);
    }
    say(&mut c, 15.0, LEFT, 418.0, "The overlay is a normal window, but no overlay can promise that every anti-cheat accepts it.", MUTED);
    c
}

fn licence() -> Canvas {
    let mut c = panel(W, 218.0);
    head(&mut c, "Licence");
    let cards = [
        ("Copy it, keep the credit", "Use it, change it and share it. Your copy must keep the credit to CalLabsAI and the MIT licence."),
        ("Use it at your own risk", "It comes with no warranty. The author is not responsible if something breaks on your system."),
    ];
    for (i, (title, text)) in cards.into_iter().enumerate() {
        let x = LEFT + i as f32 * (WIDE + 32.0) / 2.0;
        c.circle(x + 5.0, 108.0, 5.0, LIT);
        say(&mut c, 22.0, x + 24.0, 108.0, title, LIT);
        wrap(&mut c, 17.0, x + 24.0, 140.0, (WIDE - 32.0) / 2.0 - 24.0, text, MUTED);
    }
    c
}

fn save(c: &Canvas, name: &str) {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/readme");
    std::fs::create_dir_all(&folder).unwrap();
    let file = std::fs::File::create(folder.join(name).with_extension("png")).unwrap();
    let mut e = png::Encoder::new(file, c.w as u32, c.h as u32);
    e.set_color(png::ColorType::Rgba);
    e.set_compression(png::Compression::High);
    // PNG keeps colours apart from how see-through they are. The canvas has them multiplied.
    let bytes: Vec<u8> = c.px.iter().flat_map(|&p| {
        let a = p >> 24;
        let part = |shift: u32| ((p >> shift & 255) * 255 + a / 2).checked_div(a).unwrap_or(0).min(255) as u8;
        [part(16), part(8), part(0), a as u8]
    }).collect();
    e.write_header().unwrap().write_image_data(&bytes).unwrap();
}

#[test]
#[ignore = "writes the pictures for README.md"]
fn readme() {
    save(&banner(), "banner");
    save(&release(), "release");
    save(&news(), "news");
    save(&button("Download", true), "download");
    save(&button("Build", false), "build");
    save(&button("Design", false), "design");
    save(&rust(), "rust");
    save(&does(), "does");
    save(&screens(), "screens");
    save(&overlay(), "overlay");
    save(&yours(), "yours");
    save(&usage(), "use");
    save(&licence(), "licence");
}
