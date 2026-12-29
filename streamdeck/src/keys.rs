// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Draws what is on a key, as an SVG picture. The Stream Deck software only knows simple SVG, so
//! everything has its size and place worked out here.
use crate::deck::Action;
use crate::shared::State;
use crate::ws::base64;

/// The app's own colours in the dark theme.
const BACK: &str = "#151617";
const STRONG: &str = "#ffffff";
const MUTED: &str = "#a3a5a7";
const OFF: &str = "#74777a";
const HOT: &str = "#e8adaa";

const SIZE: f32 = 144.0;
const MIDDLE: f32 = SIZE / 2.0;
/// How wide a line of text can be.
const ROOM: f32 = 126.0;
/// The first readings are about frames, which say little while a game loads.
const FRAMES: usize = 4;

/// The lit dots of the app's icon, which is 64 wide and has its centre at 0.
const LOGO: [(f32, f32); 18] = [
    (0.0, -18.0), (-4.5, -13.5), (4.5, -13.5), (-4.5, -9.0), (4.5, -9.0), (-4.5, -4.5), (4.5, -4.5), (-9.0, 0.0), (9.0, 0.0),
    (-9.0, 4.5), (9.0, 4.5), (-22.5, 9.0), (-18.0, 9.0), (-13.5, 9.0), (9.0, 9.0), (22.5, 9.0), (13.5, 13.5), (18.0, 13.5),
];

/// Text that is safe inside SVG. Characters that XML does not allow are left out.
fn escape(text: &str) -> String {
    let mut s = String::new();
    for c in text.chars() {
        match c {
            '&' => s += "&amp;",
            '<' => s += "&lt;",
            '>' => s += "&gt;",
            '"' => s += "&quot;",
            c if c < ' ' || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => s.push(c),
        }
    }
    s
}

/// Roughly how wide text is in bold Segoe UI, for a letter size of 1. Rather too wide than too narrow.
fn width(text: &str) -> f32 {
    let one = |c: char| match c {
        ' ' | '.' | ',' | ':' | ';' | '\'' | '|' | '!' | 'i' | 'j' | 'l' | 'I' => 0.32,
        'f' | 't' | 'r' | '-' | '(' | ')' | '/' | '°' => 0.42,
        'm' | 'w' | 'M' | 'W' | '%' | '@' | '…' => 0.95,
        'A'..='Z' => 0.71,
        c if c > '\u{2e80}' => 1.05,
        _ => 0.6,
    };
    text.chars().map(one).sum()
}

/// Cuts text off where the room ends.
fn cut(text: &str, size: f32) -> String {
    if width(text) * size <= ROOM + 0.1 {
        return text.into();
    }
    let mut s = String::new();
    for c in text.chars() {
        if width(&s) + width(&format!("{c}…")) > ROOM / size {
            break;
        }
        s.push(c);
    }
    s.trim_end().to_string() + "…"
}

struct Picture(String);

impl Picture {
    fn new() -> Self {
        Self(format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="144" height="144" viewBox="0 0 144 144"><rect width="144" height="144" fill="{BACK}"/>"#
        ))
    }

    /// One line in the middle, as large as fits. `y` is the middle of its capital letters.
    fn line(&mut self, text: &str, y: f32, largest: f32, colour: &str) {
        if text.is_empty() {
            return;
        }
        let size = (ROOM / width(text).max(0.1)).clamp(18.0_f32.min(largest), largest);
        let text = escape(&cut(text, size));
        self.0 += &format!(
            r#"<text x="72" y="{:.1}" font-family="Segoe UI, Arial, sans-serif" font-size="{size:.1}" font-weight="bold" text-anchor="middle" fill="{colour}">{text}</text>"#,
            y + size * 0.35
        );
    }

    /// A name, on two lines if it is long and has a space.
    fn name(&mut self, text: &str, colour: &str) {
        let halves = text.match_indices(' ').map(|(i, _)| (&text[..i], &text[i + 1..]));
        let best = halves.min_by(|a, b| width(a.0).max(width(a.1)).total_cmp(&width(b.0).max(width(b.1))));
        match best {
            Some((a, b)) if width(text) * 30.0 > ROOM => {
                self.line(a, 60.0, 32.0, colour);
                self.line(b, 91.0, 32.0, colour);
            }
            _ => self.line(text, 82.0, 40.0, colour),
        }
    }

    fn label(&mut self, text: &str) {
        self.line(text, 28.0, 20.0, MUTED);
    }

    /// The small line at the bottom.
    fn note(&mut self, text: &str) {
        self.line(text, 122.0, 20.0, MUTED);
    }

    fn circle(&mut self, x: f32, y: f32, r: f32, colour: &str) {
        self.0 += &format!(r#"<circle cx="{x:.1}" cy="{y:.1}" r="{r:.1}" fill="{colour}"/>"#);
    }

    fn done(self) -> String {
        self.0 + "</svg>"
    }
}

/// Splits "6.9 ms" into a number and its unit. Other text stays in one piece.
fn unit(value: &str) -> (&str, &str) {
    match value.rsplit_once(' ') {
        Some((number, unit)) if number.starts_with(|c: char| c.is_ascii_digit()) => (number, unit),
        _ => (value, ""),
    }
}

/// The picture for a key. `reading` only matters for a live reading.
pub fn draw(action: Action, reading: usize, state: Option<&State>) -> String {
    let mut p = Picture::new();
    let label = match action {
        Action::Overlay => "OVERLAY",
        Action::Preset => "PRESET",
        Action::Record => "RECORD",
        Action::Reading | Action::Open => "",
    };
    let Some(state) = state else {
        if action == Action::Open {
            LOGO.iter().for_each(|(x, y)| p.circle(MIDDLE + x * 2.0, 60.0 + y * 2.0, 4.3, OFF));
        } else {
            p.label(label);
            p.line("PerfDiag", 78.0, 24.0, OFF);
        }
        p.line("not running", if action == Action::Open { 122.0 } else { 104.0 }, 20.0, OFF);
        return p.done();
    };
    let playing = !state.game.is_empty();
    match action {
        Action::Reading => {
            let (label, value) = state.readings.get(reading).map_or(("", ""), |r| (&r.0, &r.1));
            let (number, unit) = unit(value);
            let loading = state.loading && reading < FRAMES;
            p.label(label);
            if value.is_empty() {
                p.line("–", 76.0, 60.0, OFF);
            } else {
                p.line(number, 76.0, 60.0, if loading { OFF } else { STRONG });
            }
            p.note(if loading { "loading" } else { unit });
        }
        Action::Overlay => {
            let (word, colour, note) = match () {
                _ if state.blocked && state.overlay => ("OFF", OFF, "anti-cheat"),
                _ if state.on_screen => ("ON", STRONG, ""),
                _ if state.overlay => ("ON", OFF, if playing { "waiting" } else { "no game" }),
                _ => ("OFF", OFF, ""),
            };
            p.label(label);
            p.line(word, 76.0, 52.0, colour);
            p.note(note);
        }
        Action::Preset => {
            p.label(label);
            p.name(&state.preset, STRONG);
            if state.editing {
                p.note("editing");
            }
        }
        Action::Record if state.recording => {
            p.0 += &format!(r#"<rect x="58" y="24" width="28" height="28" rx="4" fill="{HOT}"/>"#);
            p.line(&format!("{}:{:02}", state.seconds / 60, state.seconds % 60), 86.0, 46.0, STRONG);
            p.note("recording");
        }
        Action::Record => {
            p.label(label);
            p.circle(MIDDLE, 76.0, 22.0, if playing { HOT } else { OFF });
            p.note(if playing { "" } else { "no game" });
        }
        Action::Open => {
            LOGO.iter().for_each(|(x, y)| p.circle(MIDDLE + x * 2.0, 60.0 + y * 2.0, 4.3, "#f4f4f4"));
            p.note("PerfDiag");
        }
    }
    p.done()
}

/// The picture in the form that `setImage` takes.
pub fn image(svg: &str) -> String {
    format!("data:image/svg+xml;base64,{}", base64(svg.as_bytes()))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn state() -> State {
        let values = ["144", "97", "41", "6.9 ms", "94%", "68°", "2.61 GHz", "86%", "9.8 GB", "", "81%", "5.2 GHz", "17.9 GB", "8.3 GB", "12 MB/s", "3", "SearchIndexer & <Co>", "8:32 pm"];
        State {
            game: "Sample Game".into(),
            preset: "Standard".into(),
            overlay: true,
            on_screen: true,
            readings: values.iter().enumerate().map(|(i, v)| (format!("LABEL {i}"), v.to_string())).collect(),
            ..Default::default()
        }
    }

    /// The texts in a picture, with their sizes.
    fn texts(svg: &str) -> Vec<(String, f32)> {
        let parts = svg.split("<text ").skip(1);
        parts.map(|t| {
            let size = t.split_once("font-size=\"").unwrap().1.split_once('"').unwrap().0;
            let text = t.split_once('>').unwrap().1.split_once("</text>").unwrap().0;
            (text.into(), size.parse().unwrap())
        }).collect()
    }

    fn words(action: Action, reading: usize, state: Option<&State>) -> Vec<String> {
        texts(&draw(action, reading, state)).into_iter().map(|t| t.0).filter(|t| !t.is_empty()).collect()
    }

    #[test]
    fn a_reading_shows_its_label_value_and_unit() {
        let s = state();
        assert_eq!(words(Action::Reading, 0, Some(&s)), ["LABEL 0", "144"]);
        assert_eq!(words(Action::Reading, 3, Some(&s)), ["LABEL 3", "6.9", "ms"]);
        assert_eq!(words(Action::Reading, 9, Some(&s)), ["LABEL 9", "–"], "not measured on this PC");
        assert_eq!(words(Action::Reading, 17, Some(&s)), ["LABEL 17", "8:32", "pm"]);
        assert_eq!(words(Action::Reading, 99, Some(&s)), ["–"]);
        let loading = State { loading: true, ..s };
        assert_eq!(words(Action::Reading, 3, Some(&loading)), ["LABEL 3", "6.9", "loading"]);
        assert_eq!(words(Action::Reading, 5, Some(&loading)), ["LABEL 5", "68°"]);
    }

    #[test]
    fn keys_show_the_state_of_the_app() {
        let s = state();
        assert_eq!(words(Action::Overlay, 0, Some(&s)), ["OVERLAY", "ON"]);
        let hidden = State { on_screen: false, ..s.clone() };
        assert_eq!(words(Action::Overlay, 0, Some(&hidden)), ["OVERLAY", "ON", "waiting"]);
        assert_eq!(words(Action::Overlay, 0, Some(&State { blocked: true, ..hidden.clone() })), ["OVERLAY", "OFF", "anti-cheat"]);
        assert_eq!(words(Action::Overlay, 0, Some(&State { overlay: false, ..hidden })), ["OVERLAY", "OFF"]);
        assert_eq!(words(Action::Preset, 0, Some(&s)), ["PRESET", "Standard"]);
        assert_eq!(words(Action::Record, 0, Some(&s)), ["RECORD"]);
        let on = State { recording: true, seconds: 768, ..s };
        assert_eq!(words(Action::Record, 0, Some(&on)), ["12:48", "recording"]);
        assert_eq!(words(Action::Record, 0, Some(&State::default())), ["RECORD", "no game"]);
    }

    #[test]
    fn every_key_says_when_the_app_is_not_running() {
        for action in Action::ALL {
            assert_eq!(words(action, 0, None).last().map(String::as_str), Some("not running"));
        }
    }

    #[test]
    fn text_fits_and_cannot_break_the_picture() {
        let mut s = state();
        s.preset = "WWWWWWWWWW WWWWWWWWW\"".into();
        s.readings[16].1 = "A<b>&\u{1}Program With No End.exe".into();
        s.seconds = 60_000;
        s.recording = true;
        for action in Action::ALL {
            for reading in 0..18 {
                let svg = draw(action, reading, Some(&s));
                assert!(svg.chars().all(|c| c >= ' ') && svg.matches('<').count() == svg.matches('>').count());
                for (text, size) in texts(&svg) {
                    let plain = text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&");
                    assert!(width(&plain) * size <= ROOM + 0.5, "{plain} at {size}");
                }
            }
        }
        assert_eq!(cut("Short", 20.0), "Short");
    }
}
