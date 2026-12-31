// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! What the pictures in README.md have in common. The installer draws one of them too.
use crate::font::{Face, width};
use crate::paint::{Canvas, Rect};

pub const W: f32 = 880.0;
pub const LEFT: f32 = 36.0;
pub const RIGHT: f32 = W - LEFT;
pub const WIDE: f32 = RIGHT - LEFT;
pub const GAP: f32 = 16.0;
pub const SCALE: f32 = 2.0;

pub const PANEL: u32 = 0x151617;
pub const LINE: u32 = 0x2a2c2e;
pub const EDGE: u32 = 0x4a4d50;
pub const CALM: u32 = 0x686b6e;
pub const MUTED: u32 = 0xa3a5a7;
pub const LIT: u32 = 0xf4f4f4;

pub fn panel(w: f32, h: f32) -> Canvas {
    let mut c = Canvas::new((w * SCALE) as i32, (h * SCALE) as i32, SCALE, None);
    let all = Rect::new(0.0, 0.0, w, h);
    c.round(all, 12.0, PANEL, 255);
    c.frame(all, 12.0, 1.0, LINE);
    c
}

/// Dot lettering, then a line of dots with the stutter spike.
pub fn head(c: &mut Canvas, name: &str) {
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

pub fn say(c: &mut Canvas, size: f32, x: f32, mid: f32, s: &str, ink: u32) -> f32 {
    c.text(Face::Text, size, x, mid, s, ink)
}

/// Writes lines no wider than `max`, and returns the middle of the line after them.
pub fn wrap(c: &mut Canvas, size: f32, x: f32, mut mid: f32, max: f32, s: &str, ink: u32) -> f32 {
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

/// Where the pictures are kept.
pub fn folder() -> std::path::PathBuf {
    let own = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let folder = own.ancestors().map(|f| f.join("assets/readme")).find(|f| f.is_dir());
    folder.expect("assets/readme is in the repository")
}

/// Red, green, blue and how solid it is, for each pixel.
pub fn bytes(c: &Canvas) -> Vec<[u8; 4]> {
    // PNG keeps colours apart from how see-through they are. The canvas has them multiplied.
    c.px.iter().map(|&p| {
        let a = p >> 24;
        let part = |shift: u32| ((p >> shift & 255) * 255 + a / 2).checked_div(a).unwrap_or(0).min(255) as u8;
        [part(16), part(8), part(0), a as u8]
    }).collect()
}

pub fn save(c: &Canvas, name: &str) {
    let file = std::fs::File::create(folder().join(name).with_extension("png")).unwrap();
    let mut e = png::Encoder::new(file, c.w as u32, c.h as u32);
    e.set_color(png::ColorType::Rgba);
    e.set_compression(png::Compression::High);
    e.write_header().unwrap().write_image_data(bytes(c).as_flattened()).unwrap();
}
