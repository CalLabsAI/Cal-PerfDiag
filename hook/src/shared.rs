// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! What the app and the DLL in the game say to each other, through a named piece of memory.
//! Both build this same file. Neither trusts the other's numbers.
use core::sync::atomic::{AtomicU32, AtomicU64};

const MAGIC: u32 = 0x4844_5043;
/// Goes up when anything below changes, so an older DLL that is still in a game ignores a newer app.
const LAYOUT: u32 = 1;
/// Written last by the app, once the rest is ready to be read.
pub const READY: u32 = MAGIC ^ LAYOUT << 24;

/// The picture starts here, after the header.
pub const PICTURE: usize = 4096;
/// The most pixels in a picture. An overlay is far smaller.
pub const MOST: usize = 1 << 20;
pub const SIZE: usize = PICTURE + MOST * 4;
/// The app says it is there at least twice a second. After this many milliseconds of silence it is gone.
pub const SILENCE: u64 = 2000;

#[repr(C)]
pub struct Header {
    pub ready: AtomicU32,
    // Written by the app.
    /// Whether to draw.
    pub on: AtomicU32,
    /// Goes up by two for each new picture, and is odd while one is being written.
    pub turn: AtomicU32,
    pub width: AtomicU32,
    pub height: AtomicU32,
    /// From 0 to 100 across the room there is, as in the settings.
    pub x: AtomicU32,
    pub y: AtomicU32,
    /// Space to the screen edge, in pixels.
    pub margin: AtomicU32,
    /// `GetTickCount64` of the app's last sign of life.
    pub beat: AtomicU64,
    // Written by the DLL.
    pub state: AtomicU32,
    /// 9, 10, 11 or 12 for Direct3D, or `OPENGL` or `VULKAN`.
    pub api: AtomicU32,
    /// Windows' error code when `state` is `FAILED`.
    pub code: AtomicU32,
    /// Frames that the overlay was drawn on.
    pub frames: AtomicU32,
    /// What drawing costs the game for each frame, in nanoseconds.
    pub cost: AtomicU32,
}

/// The DLL is in the game and waits for a frame.
pub const LOADED: u32 = 1;
pub const DRAWING: u32 = 2;
/// Told to stop, or the app is gone.
pub const RESTING: u32 = 3;
pub const UNSUPPORTED: u32 = 4;
/// Something went wrong, so it will not draw in this game again.
pub const FAILED: u32 = 5;

pub const OPENGL: u32 = 1;
pub const VULKAN: u32 = 2;

/// The memory's name for one game, which ends with its id in eight hexadecimal digits.
pub fn name(pid: u32) -> [u16; 40] {
    let mut name = [0; 40];
    let digits = (0..8).map(|i| b"0123456789abcdef"[(pid >> (28 - 4 * i) & 15) as usize]);
    for (to, from) in name.iter_mut().zip(b"Local\\Cal-PerfDiag-overlay-".iter().copied().chain(digits)) {
        *to = u16::from(from);
    }
    name
}

/// How many pixels a picture has, if its size makes sense.
pub fn pixels(width: u32, height: u32) -> Option<usize> {
    let all = (width as usize).checked_mul(height as usize)?;
    (all > 0 && all <= MOST && width <= 8192 && height <= 8192).then_some(all)
}

/// Where the overlay starts on one axis. `percent` goes from one end of the room to the other.
pub fn place(low: i32, high: i32, size: i32, margin: i32, percent: i32) -> i32 {
    low + margin + (high - low - 2 * margin - size).max(0) * percent / 100
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_game_has_its_own_name() {
        let text = |pid| String::from_utf16_lossy(&name(pid));
        assert_eq!(text(0x12ab).trim_end_matches('\0'), r"Local\Cal-PerfDiag-overlay-000012ab");
        assert!(text(u32::MAX).ends_with('\0'));
    }

    #[test]
    fn only_sizes_that_fit_are_accepted() {
        assert_eq!((pixels(300, 200), pixels(1024, 1024)), (Some(60_000), Some(MOST)));
        for (w, h) in [(0, 5), (5, 0), (1025, 1024), (u32::MAX, u32::MAX), (u32::MAX, 1), (1 << 16, 1 << 16)] {
            assert_eq!(pixels(w, h), None, "{w} x {h}");
        }
        assert!(size_of::<Header>() <= PICTURE);
    }
}
