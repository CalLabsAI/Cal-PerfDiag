// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Text in the two Cal fonts, which `build.rs` prepares, and in one font from this PC.
use crate::fonts;
use crate::model::{Family, Font};
use crate::paint::Canvas;
use std::{cell::RefCell, rc::Rc};

static TEXT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/text.bin"));
static DOTS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/dots.bin"));

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Face {
    /// Tomorrow
    Text,
    /// Doto
    Dots,
    /// The font that `choose` loaded last.
    Own,
}
use Face::*;

struct Loaded {
    family: Family,
    bold: bool,
    data: Vec<u8>,
    /// From the middle of a capital to the baseline, for a text size of 1.
    base: f32,
}

// Only one overlay is drawn at a time, so one font is enough. Empty data means it is missing.
thread_local!(static OWN: RefCell<Option<Rc<Loaded>>> = const { RefCell::new(None) });

/// Gets a font ready to draw with. One that this PC does not have becomes the plain font.
pub fn choose(font: Font, bold: bool) -> Face {
    let family = match font {
        Font::Dots => return Dots,
        Font::Plain => return Text,
        Font::Installed(family) => family,
    };
    OWN.with_borrow_mut(|own| {
        if own.as_ref().is_none_or(|o| o.family != family || o.bold != bold) {
            let (data, base) = fonts::load(&family, bold).unwrap_or_default();
            *own = Some(Rc::new(Loaded { family, bold, data, base }));
        }
        if own.as_ref().is_some_and(|o| !o.data.is_empty()) { Own } else { Text }
    })
}

fn u16_at(data: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([data[i], data[i + 1]])
}

/// Advance width and outline position.
fn find(data: &[u8], c: char) -> Option<(f32, usize)> {
    let count = u16_at(data, 0) as usize;
    let (mut low, mut high) = (0, count);
    while low < high {
        let mid = (low + high) / 2;
        let at = 2 + mid * 8;
        match (u16_at(data, at) as u32).cmp(&(c as u32)) {
            std::cmp::Ordering::Less => low = mid + 1,
            std::cmp::Ordering::Greater => high = mid,
            std::cmp::Ordering::Equal => {
                let body = u32::from_le_bytes(data[at + 4..at + 8].try_into().unwrap()) as usize;
                return Some((u16_at(data, at + 2) as f32 / 1000.0, 2 + count * 8 + body));
            }
        }
    }
    None
}

/// A character's data, width and outline position. What a font lacks comes from the plain font.
fn glyph(own: Option<&Loaded>, c: char) -> Option<(&[u8], f32, usize)> {
    let from = |data, c| find(data, c).map(|g| (data, g.0, g.1));
    own.and_then(|o| from(&o.data, c)).or_else(|| from(TEXT, c)).or_else(|| from(TEXT, '?'))
}

fn own(face: Face) -> Option<Rc<Loaded>> {
    if face == Own { OWN.with_borrow(Clone::clone).filter(|o| !o.data.is_empty()) } else { None }
}

/// The dots of a character in Cal Dots: six in a row, from the top left.
pub fn dots(c: char) -> u64 {
    let i = match c {
        ' '..='~' => c as usize - 32,
        '°' => 95,
        _ => return 0,
    };
    u64::from_le_bytes(DOTS[i * 8..i * 8 + 8].try_into().unwrap())
}

pub fn has(c: char) -> bool {
    find(TEXT, c).is_some()
}

pub fn width(face: Face, size: f32, s: &str) -> f32 {
    match face {
        Dots => s.chars().count() as f32 * size * 0.6,
        _ => {
            let own = own(face);
            s.chars().filter_map(|c| glyph(own.as_deref(), c)).map(|g| g.1).sum::<f32>() * size
        }
    }
}

/// Text in the plain font as the path of an SVG, centred on `mid`.
#[cfg(test)]
#[allow(dead_code)]
pub fn outline(size: f32, x: f32, mid: f32, s: &str) -> String {
    let (em, base, mut pen, mut all) = (size / 1000.0, mid + size * 0.4, x, String::new());
    for (data, advance, start) in s.chars().filter_map(|c| glyph(None, c)) {
        let mut at = start + 8;
        let mut open = false;
        loop {
            let count = match data[at] {
                op @ 1..=3 => {
                    if op == 1 && open {
                        all.push('Z');
                    }
                    open = true;
                    all.push([b'M', b'L', b'Q'][op as usize - 1] as char);
                    if op == 3 { 2 } else { 1 }
                }
                _ => break,
            };
            at += 1;
            for _ in 0..count {
                let next = |i: usize| i16::from_le_bytes([data[i], data[i + 1]]) as f32 * em;
                all += &format!("{:.2} {:.2} ", pen + next(at), base - next(at + 2));
                at += 4;
            }
        }
        if open {
            all.push('Z');
        }
        pen += advance * size;
    }
    all
}

impl Canvas {
    /// Draws text centred on `mid` as CSS does, and returns where it ends.
    pub fn text(&mut self, face: Face, size: f32, x: f32, mid: f32, s: &str, rgb: u32) -> f32 {
        let k = self.scale;
        if face == Dots {
            let step = size * 0.1;
            // Small dots grow until they nearly touch, or the text would look faint.
            let dot = step * (0.45 + 0.13 * (2.6 - step * k).clamp(0.0, 1.0));
            let top = mid - size * 0.4; // Row 0 sits above the capitals.
            for (i, c) in s.chars().enumerate() {
                let (bits, left) = (dots(c), x + i as f32 * size * 0.6 + step / 2.0);
                for b in (0..60).filter(|b| bits >> b & 1 == 1) {
                    self.circle(left + (b % 6) as f32 * step, top + (b / 6) as f32 * step, dot, rgb);
                }
            }
            return x + width(Dots, size, s);
        }
        let em = size * k / 1000.0;
        let own = own(face);
        let base = (mid * k + size * k * own.as_ref().map_or(0.4, |o| o.base)).round();
        let mut pen = x;
        for c in s.chars() {
            let Some((data, advance, mut at)) = glyph(own.as_deref(), c) else { continue };
            let left = pen * k;
            let mut next = || {
                at += 2;
                i16::from_le_bytes([data[at - 2], data[at - 1]]) as f32 * em
            };
            let b = [left + next(), base - next(), left + next(), base - next()];
            if b[2] > b[0] {
                let mut shape = self.shape([b[0], b[3], b[2], b[1]]);
                loop {
                    let op = data[at];
                    at += 1;
                    let mut next = || {
                        at += 2;
                        i16::from_le_bytes([data[at - 2], data[at - 1]]) as f32 * em
                    };
                    match op {
                        1 => shape.move_to(left + next(), base - next()),
                        2 => shape.line_to(left + next(), base - next()),
                        3 => shape.curve_to(left + next(), base - next(), left + next(), base - next()),
                        _ => break,
                    }
                }
                self.finish(shape, rgb);
            }
            pen += advance * size;
        }
        pen
    }

    pub fn text_right(&mut self, face: Face, size: f32, right: f32, mid: f32, s: &str, rgb: u32) {
        self.text(face, size, right - width(face, size, s), mid, s, rgb);
    }

    /// Text that ends in an ellipsis when it is wider than `max`.
    pub fn text_fit(&mut self, size: f32, x: f32, mid: f32, max: f32, s: &str, rgb: u32) {
        if width(Text, size, s) <= max {
            self.text(Text, size, x, mid, s, rgb);
            return;
        }
        let mut cut: String = s.into();
        while !cut.is_empty() && width(Text, size, &cut) + width(Text, size, "…") > max {
            cut.pop();
        }
        self.text(Text, size, x, mid, &(cut + "…"), rgb);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_fonts_have_the_characters_we_use() {
        for c in (' '..='~').chain("°é…".chars()) {
            assert!(has(c), "{c}");
        }
        for c in ('!'..='~').chain(['°']) {
            assert!(dots(c) != 0, "{c}");
        }
        assert_eq!(dots('1').count_ones(), 13);
        assert!(!has('漢'));
        assert!(width(Text, 13.0, "漢") > 0.0);
    }

    #[test]
    fn a_font_from_this_pc_is_used_and_a_missing_one_is_replaced() {
        let family = |name| Font::Installed(Family::new(name).unwrap());
        assert_eq!(choose(family("No Such Font"), false), Text);
        assert_eq!(choose(family("Arial"), false), Own);
        let thin = width(Own, 10.0, "bold");
        assert!((width(Own, 10.0, "1") - 5.56).abs() < 0.02, "Arial's digits are 0.556 wide");
        assert_eq!(choose(family("Arial"), true), Own);
        assert!(width(Own, 10.0, "bold") > thin);
        assert_eq!(width(Own, 10.0, "ł"), width(Text, 10.0, "ł"), "a letter that is not kept");
        let mut c = Canvas::new(60, 20, 1.0, None);
        c.text(Own, 13.0, 0.0, 10.0, "FPS 144", 0xffffff);
        assert!(c.px.iter().filter(|p| **p >> 24 > 128).count() > 60);
    }

    #[test]
    fn long_text_is_cut_to_fit() {
        let mut c = Canvas::new(100, 20, 1.0, Some(0));
        c.text_fit(13.0, 0.0, 10.0, 60.0, "A very long preset name", 0xffffff);
        assert!((0..20).all(|y| (62..100).all(|x| c.px[y * 100 + x] == 0xff00_0000)));
        assert!(c.px.iter().any(|p| *p != 0xff00_0000));
    }
}
