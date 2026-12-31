// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! What the app and its Stream Deck plugin have to agree on. Both are built from this one file,
//! so they cannot drift apart. Raise `VERSION` after any change to the layout.
use std::sync::atomic::{AtomicU32, Ordering::*, fence};

/// The class of the app's window, which is how the plugin finds it.
pub const WINDOW: &str = "CalPerfDiag";
/// The window message that carries a `Command`, by the name both sides register.
pub const MESSAGE: &str = "CalPerfDiagRemote";
/// Closes the app, whatever its settings say, and saves a recording first. The installer sends it.
/// Windows only lets programs with the same rights as the app do so.
pub const QUIT: u32 = 0x8004;

/// The shared memory that belongs to a window class, in this Windows session only.
pub fn section(window: &str) -> String {
    format!("Local\\{window}State")
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Everything another program may ask for. There is nothing here that runs programs, changes
/// files or closes the app, because any program on this PC can send these.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Command {
    Overlay = 1,
    NextPreset,
    Record,
    Open,
}

impl Command {
    pub const ALL: [Command; 4] = [Command::Overlay, Command::NextPreset, Command::Record, Command::Open];
    pub fn from(number: usize) -> Option<Self> {
        Self::ALL.into_iter().find(|&c| c as usize == number)
    }
}

const MAGIC: u32 = u32::from_le_bytes(*b"CPDs");
const VERSION: u32 = 1;
/// Room for more readings than there are, so that a new one does not change the layout.
pub const ROOM: usize = 24;
const NAME: usize = 80;
const LABEL: usize = 16;
const VALUE: usize = 32;
/// The parts in front of the texts: beat, process, flags, seconds, number of readings.
const NUMBERS: usize = 8 + 4 * 4;
const BODY: usize = NUMBERS + 2 * NAME + ROOM * (LABEL + VALUE);
/// Magic, version and the counter come first.
const HEAD: usize = 3;
const WORDS: usize = HEAD + BODY / 4;
/// The size of the shared memory in bytes.
pub const SIZE: usize = WORDS * 4;

pub type Body = [u8; BODY];
pub type Memory = [AtomicU32; WORDS];

/// What the app shows right now.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct State {
    /// When this was written, in milliseconds since Windows started.
    pub beat: u64,
    /// The process that wrote it.
    pub process: u32,
    pub recording: bool,
    /// The overlay is switched on in the settings.
    pub overlay: bool,
    /// The overlay is on screen now.
    pub on_screen: bool,
    /// A strict anti-cheat keeps the overlay off until the user allows it in the app.
    pub blocked: bool,
    pub loading: bool,
    /// A preset is being edited, so the app will not move to the next one.
    pub editing: bool,
    /// How long the recording has run.
    pub seconds: u32,
    /// Empty when no game is attached.
    pub game: String,
    pub preset: String,
    /// The short label and the value of each reading, in the order of `model::READING`.
    pub readings: Vec<(String, String)>,
}

/// Copies as much of the text as fits. The rest stays zero.
fn put(to: &mut [u8], text: &str) {
    let end = (0..=text.len().min(to.len())).rev().find(|&i| text.is_char_boundary(i)).unwrap_or(0);
    to[..end].copy_from_slice(&text.as_bytes()[..end]);
}

fn text(from: &[u8]) -> String {
    let end = from.iter().position(|&b| b == 0).unwrap_or(from.len());
    String::from_utf8_lossy(&from[..end]).into_owned()
}

impl State {
    fn flags(&mut self) -> [&mut bool; 6] {
        [&mut self.recording, &mut self.overlay, &mut self.on_screen, &mut self.blocked, &mut self.loading, &mut self.editing]
    }

    pub fn pack(&self) -> Body {
        let mut body = [0; BODY];
        let flags = self.clone().flags().iter().enumerate().fold(0, |all, (i, on)| all | u32::from(**on) << i);
        let count = self.readings.len().min(ROOM);
        body[..8].copy_from_slice(&self.beat.to_le_bytes());
        for (i, number) in [self.process, flags, self.seconds, count as u32].into_iter().enumerate() {
            body[8 + i * 4..][..4].copy_from_slice(&number.to_le_bytes());
        }
        let (names, readings) = body[NUMBERS..].split_at_mut(2 * NAME);
        put(&mut names[..NAME], &self.game);
        put(&mut names[NAME..], &self.preset);
        for (slot, (label, value)) in readings.chunks_exact_mut(LABEL + VALUE).zip(&self.readings) {
            put(&mut slot[..LABEL], label);
            put(&mut slot[LABEL..], value);
        }
        body
    }

    pub fn unpack(body: &Body) -> Self {
        let number = |at: usize| u32::from_le_bytes(std::array::from_fn(|i| body[at + i]));
        let (names, readings) = body[NUMBERS..].split_at(2 * NAME);
        let mut state = Self {
            beat: u64::from(number(4)) << 32 | u64::from(number(0)),
            process: number(8),
            seconds: number(16),
            game: text(&names[..NAME]),
            preset: text(&names[NAME..]),
            readings: readings
                .chunks_exact(LABEL + VALUE)
                .take(number(20) as usize)
                .map(|slot| (text(&slot[..LABEL]), text(&slot[LABEL..])))
                .collect(),
            ..Default::default()
        };
        let flags = number(12);
        state.flags().into_iter().enumerate().for_each(|(i, on)| *on = flags >> i & 1 == 1);
        state
    }
}

/// Writes a new body. The counter is odd while the body is only half written.
pub fn write(memory: &Memory, body: &Body) {
    let count = memory[2].load(Relaxed) | 1;
    memory[2].store(count, Relaxed);
    fence(Release);
    memory[0].store(MAGIC, Relaxed);
    memory[1].store(VERSION, Relaxed);
    for (word, bytes) in memory[HEAD..].iter().zip(body.chunks_exact(4)) {
        word.store(u32::from_le_bytes(std::array::from_fn(|i| bytes[i])), Relaxed);
    }
    memory[2].store(count.wrapping_add(1), Release);
}

/// Reads the body, or gives `None` if it has another layout or keeps changing.
pub fn read(memory: &Memory) -> Option<Body> {
    for _ in 0..50 {
        let count = memory[2].load(Acquire);
        if count % 2 == 0 {
            // Nothing was ever written, or by a version that this one does not know.
            if (memory[0].load(Relaxed), memory[1].load(Relaxed)) != (MAGIC, VERSION) {
                return None;
            }
            let mut body = [0; BODY];
            for (bytes, word) in body.chunks_exact_mut(4).zip(&memory[HEAD..]) {
                bytes.copy_from_slice(&word.load(Relaxed).to_le_bytes());
            }
            fence(Acquire);
            if memory[2].load(Relaxed) == count {
                return Some(body);
            }
        }
        std::thread::yield_now();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory() -> Memory {
        std::array::from_fn(|_| AtomicU32::new(0))
    }

    fn state() -> State {
        State {
            beat: u64::from(u32::MAX) + 7,
            process: 1234,
            recording: true,
            on_screen: true,
            editing: true,
            seconds: 768,
            game: "Sample Game".into(),
            preset: "My préset".into(),
            readings: (0..19).map(|i| (format!("R{i}"), format!("{i}°"))).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn a_state_survives_the_trip() {
        let memory = memory();
        assert_eq!(read(&memory), None, "nothing written yet");
        write(&memory, &state().pack());
        assert_eq!(read(&memory).map(|b| State::unpack(&b)), Some(state()));
        assert_eq!(memory[2].load(Relaxed) % 2, 0);
    }

    #[test]
    fn every_flag_has_its_own_place() {
        for i in 0..6 {
            let mut one = State::default();
            *one.flags()[i] = true;
            assert_eq!(State::unpack(&one.pack()), one);
        }
    }

    #[test]
    fn long_texts_and_lists_are_cut_without_breaking_a_letter() {
        let long = State { game: "é".repeat(200), readings: vec![("€".repeat(9), "x".repeat(99)); 40], ..state() };
        let back = State::unpack(&long.pack());
        assert_eq!((back.game, back.readings.len()), ("é".repeat(NAME / 2), ROOM));
        assert_eq!(back.readings[ROOM - 1], ("€".repeat(LABEL / 3), "x".repeat(VALUE)));
    }

    #[test]
    fn bad_memory_is_turned_down() {
        // Any bytes at all can be unpacked without a panic.
        assert_eq!(State::unpack(&[255; BODY]).readings.len(), ROOM);
        let memory = memory();
        write(&memory, &state().pack());
        memory[1].store(VERSION + 1, Relaxed);
        assert_eq!(read(&memory), None, "another version");
        memory[1].store(VERSION, Relaxed);
        memory[2].store(3, Relaxed);
        assert_eq!(read(&memory), None, "half written");
        write(&memory, &state().pack());
        assert!(read(&memory).is_some(), "the next writer repairs it");
    }

    #[test]
    fn a_reader_never_sees_a_mixture() {
        let memory = memory();
        write(&memory, &[0; BODY]);
        std::thread::scope(|s| {
            let writer = s.spawn(|| (0..20_000u32).for_each(|i| write(&memory, &[i as u8; BODY])));
            let mut seen = 0;
            while !writer.is_finished() || seen == 0 {
                if let Some(body) = read(&memory) {
                    assert!(body.iter().all(|&b| b == body[0]));
                    seen += 1;
                }
            }
        });
    }

    #[test]
    fn only_the_known_commands_exist() {
        assert_eq!([0, 1, 2, 3, 4, 5].map(Command::from), {
            let [a, b, c, d] = Command::ALL.map(Some);
            [None, a, b, c, d, None]
        });
    }
}
