// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Settings as a small text file. Anything damaged falls back to its default.
use crate::advice::GOALS;
use crate::app::{NAME_MAX, Options, SENSITIVITY, Shortcut};
use crate::font;
use crate::model::*;
use std::{fmt::Write, fs, io, path::PathBuf, str::FromStr};

const FIRST: &str = "cal-perfdiag 1";

pub fn to_text(o: &Options) -> String {
    let mut s = String::from(FIRST);
    let n = u8::from;
    let _ = write!(
        s,
        "\nplain=1\nshow={}\nauto={}\ntray={}\nsensitivity={}\nkeep={}\ntheme={}\ngoal={}\ncurrent={}\nheight={}\nkeys=",
        n(o.show), n(o.auto), n(o.tray), o.sensitivity, o.keep, o.theme, o.goal, o.current, o.height
    );
    for k in &o.keys {
        let _ = write!(s, "{} {} ", k.mods, k.key);
    }
    for (key, names) in [("ignored", &o.ignored), ("allowed", &o.allowed), ("hooked", &o.hooked)] {
        names.iter().for_each(|n| s += &format!("\n{key}={n}"));
    }
    if let Some((x, y)) = o.at {
        let _ = write!(s, "\nat={x} {y}");
    }
    for Preset { name, cfg: c } in &o.presets {
        let _ = write!(
            s,
            "\npreset={} {} {} {} {} {} {} {} {} {}",
            c.on, n(c.font == Font::Plain), n(c.labels), c.cols, c.size, c.gap, c.back, c.seen, c.x, c.y
        );
        // Older versions only know the first readings, and must still be able to read this line.
        c.order.iter().filter(|v| (**v as usize) < FIRST_READINGS).for_each(|v| s += &format!(" {v}"));
        c.colours.iter().for_each(|v| s += &format!(" {v}"));
        let _ = write!(s, " {name}\nstyle={} {} {} {}", n(c.bold), n(c.outline), c.pad, c.round);
        let _ = write!(s, "\nreadings={}", c.on);
        c.order.iter().for_each(|v| s += &format!(" {v}"));
        if let Font::Installed(f) = c.font {
            let _ = write!(s, "\nfont={}", f.name());
        }
    }
    s + "\n"
}

fn list<T: FromStr>(s: &str) -> Vec<T> {
    s.split_whitespace().map_while(|v| v.parse().ok()).collect()
}

/// The order in a file, if it has every reading once.
fn order(v: &[u32]) -> Option<[u8; READINGS]> {
    let order: [u8; READINGS] = std::array::from_fn(|k| v.get(k).map_or(255, |v| (*v).min(255) as u8));
    let mut sorted = order;
    sorted.sort();
    (v.len() == READINGS && sorted.iter().enumerate().all(|(i, &o)| i == o as usize)).then_some(order)
}

fn preset(line: &str, i: usize) -> Option<Preset> {
    const NUMBERS: usize = 10 + FIRST_READINGS + 7;
    let mut parts = line.splitn(NUMBERS + 1, ' ');
    let v: Vec<u32> = parts.by_ref().take(NUMBERS).map_while(|v| v.parse().ok()).collect();
    if v.len() != NUMBERS {
        return None;
    }
    // The newer readings join at the end, but above a graph that is there.
    let mut all = v[10..10 + FIRST_READINGS].to_vec();
    let end = all.len() - usize::from(all.last() == Some(&u32::from(GRAPH)));
    all.splice(end..end, FIRST_READINGS as u32..READINGS as u32);
    // Who had every reading on also wants the newer ones. A line of its own says if not.
    let known = (1 << FIRST_READINGS) - 1;
    let on = if v[0] & known == known { (1 << READINGS) - 1 } else { v[0] & known };
    let part = |k: usize, min: u32, max: u32| v[k].clamp(min, max) as u8;
    let cfg = Cfg {
        order: order(&all).unwrap_or_else(usual_order),
        on,
        font: if v[1] == 1 { Font::Plain } else { Font::Dots },
        bold: false,
        outline: false,
        labels: v[2] == 1,
        cols: part(3, 1, 6),
        size: part(4, 10, 40),
        gap: part(5, 0, 12),
        // Older settings have no style line, and looked like this.
        pad: (part(4, 10, 40) as f32 * 0.6).round() as u8,
        round: 3,
        back: part(6, 0, 100),
        seen: part(7, 5, 100),
        x: part(8, 0, 100),
        y: part(9, 0, 100),
        colours: std::array::from_fn(|k| v[10 + FIRST_READINGS + k] & 0xffffff),
    };
    let name: String = match BUILT_IN.get(i) {
        Some((name, _)) => (*name).into(),
        None => parts.next().unwrap_or("").chars().filter(|&c| font::has(c)).take(NAME_MAX).collect(),
    };
    let name = if name.trim().is_empty() { "My preset".into() } else { name };
    Some(Preset { name, cfg })
}

pub fn from_text(text: &str) -> Options {
    let mut o = Options::default();
    let mut lines = text.lines();
    if lines.next() != Some(FIRST) {
        return o;
    }
    // The number of presets so far, and the one that style lines belong to.
    let (mut n, mut last) = (0, None);
    let mut plain = false;
    for (key, value) in lines.filter_map(|l| l.split_once('=')) {
        let number = value.trim().parse::<usize>().ok();
        let choice = |count: usize, old: u8| number.filter(|v| *v < count).map_or(old, |v| v as u8);
        match key {
            "plain" => plain = true,
            "show" => o.show = choice(2, o.show as u8) == 1,
            "auto" => o.auto = choice(2, o.auto as u8) == 1,
            "tray" => o.tray = choice(2, o.tray as u8) == 1,
            "sensitivity" => o.sensitivity = choice(SENSITIVITY.len(), o.sensitivity),
            "keep" => o.keep = choice(3, o.keep),
            "theme" => o.theme = choice(3, o.theme),
            "goal" => o.goal = choice(GOALS.len(), o.goal),
            "current" => o.current = number.unwrap_or(1),
            "height" => o.height = number.unwrap_or(660).clamp(300, 4000) as u16,
            "ignored" if o.ignored.len() < 200 && !value.is_empty() => o.ignored.push(value.into()),
            "allowed" if o.allowed.len() < 200 && !value.is_empty() => o.allowed.push(value.into()),
            "hooked" if o.hooked.len() < 200 && !value.is_empty() => o.hooked.push(value.into()),
            "at" => {
                if let [x, y] = list(value)[..] {
                    o.at = Some((x, y));
                }
            }
            "keys" => {
                for (k, &[mods, key]) in o.keys.iter_mut().zip(list::<u8>(value).as_chunks::<2>().0) {
                    let read = Shortcut { mods: mods & 7, key };
                    if read.valid() {
                        *k = read;
                    }
                }
            }
            "preset" => {
                last = preset(value, n).map(|p| {
                    if n < BUILT_IN.len() {
                        o.presets[n] = p;
                        n
                    } else {
                        o.presets.push(p);
                        o.presets.len() - 1
                    }
                });
                n += 1;
            }
            "style" => {
                if let (Some(i), &[bold, outline, pad, round]) = (last, &list::<u8>(value)[..]) {
                    let c = &mut o.presets[i].cfg;
                    (c.bold, c.outline, c.pad, c.round) = (bold == 1, outline == 1, pad.min(24), round.min(20));
                }
            }
            "readings" => {
                if let (Some(i), Some((&on, list))) = (last, list::<u32>(value).split_first()) {
                    if let Some(order) = order(list) {
                        (o.presets[i].cfg.on, o.presets[i].cfg.order) = (on & ((1 << READINGS) - 1), order);
                    }
                }
            }
            "font" => {
                if let (Some(i), Some(f)) = (last, Family::new(value)) {
                    o.presets[i].cfg.font = Font::Installed(f);
                }
            }
            _ => {}
        }
    }
    if !plain {
        // Up to 0.1.1 these started with dot lettering, so they move to the new default once.
        // Advanced never did, so there it was a choice.
        for p in o.presets[1..BUILT_IN.len()].iter_mut().filter(|p| p.cfg.font == Font::Dots) {
            p.cfg.font = Font::Plain;
        }
    }
    if o.current >= o.presets.len() {
        o.current = 1;
    }
    o
}

pub fn folder() -> io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    Ok(exe.with_file_name("Cal-PerfDiag-data"))
}

pub fn load() -> Options {
    let text = folder().and_then(|f| fs::read_to_string(f.join("settings.txt")));
    from_text(&text.unwrap_or_default())
}

/// Writes a new file and then swaps it in, so a crash cannot leave half a file.
pub fn save(text: &str) -> io::Result<()> {
    let folder = folder()?;
    fs::create_dir_all(&folder)?;
    fs::write(folder.join("settings.new"), text)?;
    fs::rename(folder.join("settings.new"), folder.join("settings.txt"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_round_trip() {
        let mut o = Options { show: false, tray: false, theme: 2, goal: 1, at: Some((-1200, 40)), height: 900, current: 4, ..Default::default() };
        o.keys[1] = Shortcut { mods: 3, key: 0x71 };
        (o.ignored, o.allowed) = (vec!["my = app.exe".into(), "b.exe".into()], vec!["game.exe".into()]);
        o.hooked = vec!["old game.exe".into(), "other=1.exe".into()];
        o.presets[0].cfg.reorder(18, 0);
        o.presets[0].cfg.reorder(20, 1);
        o.presets[0].cfg.on = (1 << FIRST_READINGS) - 1;
        o.presets[1].cfg.on |= 1 << 20;
        let font = Font::Installed(Family::new("Segoe UI Black").unwrap());
        o.presets[2].cfg.font = Font::Dots;
        let cfg = Cfg { on: 0, x: 37, colours: [0x123456; 7], font, bold: true, outline: true, pad: 0, round: 20, ..built_in(3) };
        o.presets.push(Preset { name: "Racing = 2 | é".into(), cfg });
        assert_eq!(from_text(&to_text(&o)), o);
    }

    #[test]
    fn settings_from_older_versions_look_the_same() {
        let new = to_text(&Options::default());
        let old: String = new.lines().filter(|l| !l.starts_with("style=") && !l.starts_with("readings=")).map(|l| format!("{l}\n")).collect();
        assert!(old.len() < new.len());
        assert_eq!(from_text(&old), Options::default());
        let old = new.replace("\ntray=1", "").replace("\ngoal=2", "");
        assert!(old.len() < new.len());
        assert_eq!(from_text(&old), Options::default());
        // As 0.2.0 wrote it, with the graph on top and most readings off.
        let order = "18 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17";
        let line = format!("cal-perfdiag 1\npreset=5 1 1 1 16 1 60 100 0 0 {order} 1 2 3 4 5 6 7 Advanced");
        let c = from_text(&line).presets[0].cfg;
        assert_eq!((c.on, c.order[0], &c.order[19..], c.colours), (5, 18, &[19, 20][..], [1, 2, 3, 4, 5, 6, 7]));
    }

    #[test]
    fn older_settings_move_to_the_plain_font_once() {
        let mut o = Options::default();
        o.presets.iter_mut().for_each(|p| p.cfg.font = Font::Dots);
        o.presets[2].cfg.font = Font::Installed(Family::new("Arial").unwrap());
        o.presets.push(Preset { name: "Mine".into(), cfg: Cfg { font: Font::Dots, ..built_in(1) } });
        let new = to_text(&o);
        assert_eq!(from_text(&new), o, "dots chosen since then are kept");
        let moved = from_text(&new.replace("\nplain=1", ""));
        let fonts: Vec<Font> = moved.presets.iter().map(|p| p.cfg.font).collect();
        assert_eq!(fonts, [Font::Dots, Font::Plain, o.presets[2].cfg.font, Font::Plain, Font::Dots]);
    }

    #[test]
    fn damaged_settings_never_break_the_app() {
        let good = to_text(&Options::default());
        for text in ["", "nonsense", "cal-perfdiag 9\nshow=1", "cal-perfdiag 1\ncurrent=99\nkeys=9 9 9\nat=1\npreset=1 2 3"] {
            assert_eq!(from_text(text), Options::default(), "{text}");
        }
        for cut in 0..good.len() {
            let o = from_text(&good[..cut]);
            assert!(o.current < o.presets.len());
        }
        let wild = good.replace("\npreset=", "\npreset=4294967295 9 9 99 99 99 999 0 999 999 7 7 7 ").replace("\nreadings=", "\nreadings=4294967295 7 7 ");
        for p in from_text(&wild).presets {
            let mut all = p.cfg.order;
            all.sort();
            assert!(all.iter().enumerate().all(|(i, &o)| i == o as usize) && p.cfg.on < 1 << READINGS);
            assert!(p.cfg.cols <= 6 && p.cfg.size <= 40 && p.cfg.x <= 100);
        }
    }
}
