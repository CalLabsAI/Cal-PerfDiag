// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Draws the pictures in README.md with the app's own renderer, fonts and screens.
//! Run it after a change to the look or the version: `.\build.ps1 test --workspace readme -- --ignored`
use crate::app::{Act, App, HEIGHT, Options, Screen, WIDTH};
use crate::board::*;
use crate::font::{self, Face, width};
use crate::model::{BUILT_IN, CORAL, Cfg, Family, Font, LIGHTS, THEMES, built_in, sample};
use crate::overlay::Plan;
use crate::paint::{Canvas, Rect};
use crate::view;
use std::fmt::Write;

/// The overlay over a landscape, as in the app's preview.
fn scene(c: &mut Canvas, r: Rect, cfg: &Cfg, most: f32) {
    view::scene(c, r);
    let live = sample::live();
    let plan = Plan::new(cfg, &live).unwrap();
    let area = r.grow(-10.0);
    let em = most.min(area.h / plan.h).min(area.w / plan.w);
    let x = area.x + (area.w - plan.w * em) * cfg.x as f32 / 100.0;
    let y = area.y + (area.h - plan.h * em) * cfg.y as f32 / 100.0;
    let block = plan.draw(cfg, &live, em, SCALE);
    c.blit(&block, (x * SCALE).round() as i32, (y * SCALE).round() as i32, cfg.seen as u32 * 255 / 100);
    c.corners(r, 6.0, PANEL);
}

/// Round dots as one path. Every dot is a line without a length and with round ends.
fn beads(at: impl IntoIterator<Item = (f32, f32)>, size: f32, ink: &str, more: &str) -> String {
    let d: String = at.into_iter().map(|(x, y)| format!("M{x:.1} {y:.1}h0")).collect();
    format!(r#"<path {more} d="{d}" stroke="{ink}" stroke-width="{size}" stroke-linecap="round"/>"#)
}

/// Dot lettering, with a light that travels through it from left to right.
fn lettering(size: f32, x: f32, mid: f32, s: &str) -> String {
    let step = size * 0.1;
    let mut all = String::new();
    for column in 0..s.len() * 6 {
        let bits = font::dots(s.as_bytes()[column / 6] as char);
        let rows = (0..10).filter(|row| bits >> (row * 6 + column % 6) & 1 == 1);
        let dots: Vec<_> = rows.map(|row| (x + (column as f32 + 0.5) * step, mid + (row as f32 - 4.0) * step)).collect();
        if !dots.is_empty() {
            let late = format!(r#"class="b" style="animation-delay:{:.2}s""#, column as f32 * 0.025 - 10.0);
            all += &beads(dots, step * 0.94, "#f4f4f4", &late);
        }
    }
    all
}

fn words(size: f32, x: f32, mid: f32, s: &str, ink: &str) -> String {
    format!(r#"<path d="{}" fill="{ink}"/>"#, font::outline(size, x, mid, s))
}

/// The top of the README. The line of frame times is drawn while you look, with a dot at its tip,
/// and one stutter lights up. It stays whole for people who asked for less motion.
fn banner() -> String {
    const LONG: f32 = 9.0;
    /// The part of that time in which the line is drawn.
    const DRAWN: f32 = 0.66;
    let points = session(LEFT + WIDE, 322.0, 118.0);
    let path = |p: &[(f32, f32)]| p.iter().enumerate().map(|(i, (x, y))| format!("{}{x:.1} {y:.1}", if i == 0 { 'M' } else { 'L' })).collect::<String>();
    let mut far = vec![0.0f32];
    for p in points.windows(2) {
        far.push(far.last().unwrap() + (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1));
    }
    let all = far.last().unwrap();
    let line = path(&points);
    let mut body = lettering(82.0, LEFT, 82.0, "Cal - PerfDiag");
    body += &words(21.0, LEFT, 146.0, "Finds out why your games stutter.", "#f4f4f4");
    body += &words(21.0, LEFT, 176.0, "A tiny Windows app, written entirely in Rust.", "#a3a5a7");
    let own = env!("CARGO_PKG_VERSION");
    body += &words(21.0, RIGHT - width(Face::Text, 21.0, own), 146.0, own, "#a3a5a7");
    for part in [0.0, 0.5, 1.0] {
        write!(body, r##"<path d="M{LEFT} {:.1}h{WIDE}" stroke="#2a2c2e"/>"##, 322.0 - part * 118.0).unwrap();
    }
    write!(body, r##"<g class="g"><path class="l" pathLength="1" d="{line}" stroke="#686b6e" stroke-width="1.6" stroke-linejoin="round"/>"##).unwrap();
    let mut css = String::new();
    for (n, (i, tall)) in SPIKES.into_iter().enumerate() {
        // It lights up at the moment when the tip has passed it.
        let at = far[i + 1] / all * DRAWN * 100.0;
        let (ink, more) = if tall == 1.0 { ("#e8adaa", " h") } else { ("#f4f4f4", "") };
        write!(body, r#"<path class="s s{n}{more}" d="{}" stroke="{ink}" stroke-width="2.2" stroke-linejoin="round"/>"#, path(&points[i - 1..i + 2])).unwrap();
        write!(css, ".s{n}{{animation-name:s{n}}}@keyframes s{n}{{0%,{at:.2}%{{opacity:0}}{:.2}%,100%{{opacity:1}}}}", at + 0.6).unwrap();
    }
    let end = DRAWN * 100.0;
    write!(body, r##"</g><circle class="t" r="4.5" fill="#f4f4f4" opacity="0"/>"##).unwrap();
    let label = format!("Cal - PerfDiag {own}. Finds out why your games stutter. A tiny Windows app, written entirely in Rust.");
    format!(
        r##"<!-- Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty. SPDX-License-Identifier: MIT -->
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} 350" fill="none" role="img" aria-label="{label}"><style>.b{{animation:b 5s linear infinite}}@keyframes b{{0%,16%,100%{{stroke:#f4f4f4}}8%{{stroke:#8d9093}}}}.l,.s,.t,.g{{animation:{LONG}s linear infinite}}.l{{stroke-dasharray:1;animation-name:l}}@keyframes l{{0%{{stroke-dashoffset:1}}{end}%,100%{{stroke-dashoffset:0}}}}.g{{animation-name:g}}@keyframes g{{0%,95%{{opacity:1}}100%{{opacity:0}}}}.t{{offset-path:path('{line}');offset-rotate:0deg;animation-name:t}}@keyframes t{{0%{{offset-distance:0%;opacity:1}}{end}%{{offset-distance:100%;opacity:1}}{:.2}%,100%{{offset-distance:100%;opacity:0}}}}{css}@media(prefers-reduced-motion:reduce){{*{{animation:none!important}}}}</style><rect x=".5" y=".5" width="{}" height="349" rx="12" fill="#151617" stroke="#2a2c2e"/>{body}</svg>
"##, end + 3.0, W - 1.0)
}

/// Where the stutters of the sample session are, of 320 frames, and how high they reach.
const SPIKES: [(usize, f32); 9] =
    [(32, 0.4), (64, 0.3), (92, 0.6), (128, 0.32), (160, 0.42), (192, 0.3), (224, 1.0), (256, 0.5), (288, 0.48)];

fn session(right: f32, bottom: f32, high: f32) -> Vec<(f32, f32)> {
    let tall = |i: usize| SPIKES.iter().find(|s| s.0 == i).map_or(0.09 + (i * 37 % 11) as f32 * 0.006, |s| s.1);
    (0..320).map(|i| (LEFT + i as f32 / 319.0 * (right - LEFT), bottom - tall(i) * high)).collect()
}

/// A session as the report shows it, with one stutter chosen.
fn timeline(c: &mut Canvas, bottom: f32) {
    const HIGH: f32 = 100.0;
    for part in [0.0, 0.5, 1.0] {
        c.rule(LEFT, bottom - part * HIGH, WIDE, 1.0, LINE);
    }
    let points = session(RIGHT, bottom, HIGH);
    c.line(&points, 1.6, CALM);
    for (i, tall) in SPIKES {
        c.line(&points[i - 1..i + 2], 2.2, if tall == 1.0 { CORAL } else { LIT });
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

/// Part of a real screen of the app, starting at `top` in window units and as wide as the window.
fn part(c: &mut Canvas, to: Rect, top: f32, set: impl Fn(&mut App)) {
    let mut app = App::sample(Options::default());
    set(&mut app);
    let k = to.w / WIDTH;
    let size = |v: f32| (v * k * SCALE).round() as i32;
    let mut one = Canvas::new(size(WIDTH), size(HEIGHT), SCALE * k, Some(view::back(&app)));
    view::draw(&app, &mut one);
    c.clip(Some(to));
    c.blit(&one, (to.x * SCALE).round() as i32, (to.y * SCALE).round() as i32 - size(top), 255);
    c.clip(None);
}

/// Three keys of a Stream Deck with the sample game's figures, as the plugin draws them.
fn keys(c: &mut Canvas, r: Rect) {
    c.round(r, 6.0, 0x1d1f20, 255);
    let live = sample::live();
    let size = 108.0;
    let gap = (r.w - size * 3.0) / 4.0;
    for (i, (label, value)) in [("FPS", &live.values[0]), ("GPU", &live.values[4]), ("GPU TEMP", &live.values[5])].into_iter().enumerate() {
        let key = Rect::new(r.x + gap + i as f32 * (size + gap), r.y + (r.h - size) / 2.0, size, size);
        c.round(key, 12.0, PANEL, 255);
        c.frame(key, 12.0, 1.0, EDGE);
        let mut middle = |em: f32, y: f32, s: &str, ink: u32| {
            let x = key.x + (key.w - width(Face::Text, em, s)) / 2.0;
            say(c, em, x, key.y + y, s, ink);
        };
        middle(14.0, 24.0, label, MUTED);
        middle(40.0, 62.0, value, LIT);
    }
}

/// What changed in this version, shown with the app's own screens.
fn news() -> Canvas {
    const TALL: f32 = 204.0;
    const ROW: f32 = 326.0;
    let mut c = panel(W, 94.0 + ROW * 2.0 - 4.0);
    head(&mut c, concat!("New in ", env!("CARGO_PKG_VERSION")));
    let w = (WIDE - GAP) / 2.0;
    let place = |i: usize| Rect::new(LEFT + (i % 2) as f32 * (w + GAP), 94.0 + (i / 2) as f32 * ROW, w, TALL);

    part(&mut c, place(0), 367.0, |a| a.act(Act::Go(Screen::Report)));
    part(&mut c, place(1), 128.0, |a| a.act(Act::Go(Screen::Suggestions)));
    part(&mut c, place(2), 122.0, |a| a.act(Act::Go(Screen::Changes)));
    part(&mut c, place(3), 122.0, |a| {
        a.act(Act::Go(Screen::Expected));
        a.act(Act::Expect(0));
        a.expected = Some(crate::expect::predict("Sample Game", &sample::sessions()));
    });

    let cards = [
        ("Simpler reports", "Each line gives its answer at once and opens a page with the rest."),
        ("Settings to try", "Choose performance, quality or stability, and get a few settings to try, each with what was measured."),
        ("What changed", "Every report is set next to your last five games of the same title."),
        ("Expected FPS", "See how a game will probably run on this PC, also before you have played it."),
    ];
    for (i, (title, text)) in cards.into_iter().enumerate() {
        let r = place(i);
        c.corners(r, 6.0, PANEL);
        c.frame(r, 6.0, 1.0, EDGE);
        say(&mut c, 21.0, r.x, r.bottom() + 28.0, title, LIT);
        wrap(&mut c, 16.0, r.x, r.bottom() + 58.0, w - 10.0, text, MUTED);
    }
    c
}

/// What the Stream Deck plugin puts on the keys.
fn deck() -> Canvas {
    let mut c = panel(W, 312.0);
    head(&mut c, "Stream Deck");
    let r = Rect::new(LEFT, 94.0, 396.0, 182.0);
    keys(&mut c, r);
    c.corners(r, 6.0, PANEL);
    c.frame(r, 6.0, 1.0, EDGE);
    let kinds = [
        ("Live reading", "any figure"),
        ("Overlay", "show or hide it"),
        ("Next preset", "change its look"),
        ("Record", "start or stop"),
        ("Open PerfDiag", "bring it back"),
    ];
    for (i, (name, does)) in kinds.into_iter().enumerate() {
        let mid = 111.0 + i as f32 * 37.0;
        c.circle(r.right() + 33.0, mid, 4.0, LIT);
        say(&mut c, 19.0, r.right() + 50.0, mid, name, LIT);
        say(&mut c, 17.0, r.right() + 206.0, mid, does, MUTED);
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
        ("1 MB", "for the whole app, in one exe"),
        ("0", "drivers, services and accounts"),
    ];
    for (i, (big, small)) in facts.into_iter().enumerate() {
        let x = LEFT + i as f32 * WIDE / 4.0;
        c.text(Face::Dots, 36.0, x, 114.0, big, LIT);
        wrap(&mut c, 16.0, x, 150.0, WIDE / 4.0 - 24.0, small, MUTED);
    }
    c
}

fn does() -> Canvas {
    let mut c = panel(W, 348.0);
    head(&mut c, "What it does");
    let cards = [
        ("Finds the game", "In about two seconds, in a window, borderless or fullscreen."),
        ("Measures it", "FPS and lows, CPU, RAM, disk, GPU use, heat, clock, power and memory, upscaling and frame gen."),
        ("Explains each stutter", "A background app, full memory, slow storage, heat, or a CPU or GPU limit. It says so when the cause is unclear."),
        ("Stays out of the way", "No driver, service or account. Nothing is loaded into a game unless you allow it for that game."),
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
        ("Open it", "Start Cal - PerfDiag and allow admin rights, which reading frame times needs."),
        ("Play", "Leave it running. The overlay shows over windowed and borderless games, even while you use another window."),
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

#[test]
#[ignore = "writes the pictures for README.md"]
fn readme() {
    std::fs::write(folder().join("banner.svg"), banner()).unwrap();
    save(&release(), "release");
    save(&news(), "news");
    save(&button("Download", true), "download");
    save(&button("Portable", false), "portable");
    save(&button("Build", false), "build");
    save(&deck(), "deck");
    save(&rust(), "rust");
    save(&does(), "does");
    save(&screens(), "screens");
    save(&overlay(), "overlay");
    save(&yours(), "yours");
    save(&usage(), "use");
    save(&licence(), "licence");
}
