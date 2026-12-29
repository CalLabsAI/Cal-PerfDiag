// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! The plugin's end of the connection to PerfDiag: looks at what the app shows, and passes on
//! commands. It never starts, stops or changes anything else.
use crate::shared::{self, Command, Memory, SIZE, State};
use std::ptr;
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND},
    System::{Memory::*, SystemInformation::GetTickCount64},
    UI::WindowsAndMessaging::*,
};

/// While a game is attached, the app writes twice a second. After this long it must be stuck.
const STALE: u64 = 10_000;

pub struct PerfDiag {
    window: Vec<u16>,
    section: Vec<u16>,
    message: u32,
}

impl PerfDiag {
    /// `window` is the class of the app's window. Tests use one of their own.
    pub fn new(window: &str) -> Self {
        let message = unsafe { RegisterWindowMessageW(shared::wide(shared::MESSAGE).as_ptr()) };
        Self { window: shared::wide(window), section: shared::wide(&shared::section(window)), message }
    }

    fn find(&self) -> Option<(HWND, u32)> {
        unsafe {
            let hwnd = FindWindowW(self.window.as_ptr(), ptr::null());
            let mut process = 0;
            GetWindowThreadProcessId(hwnd, &mut process);
            (!hwnd.is_null()).then_some((hwnd, process))
        }
    }

    /// What the app shows, or `None` when it is not running. The memory is let go again at once,
    /// so that it disappears together with the app.
    pub fn look(&self) -> Option<State> {
        let state = unsafe {
            let handle = OpenFileMappingW(FILE_MAP_READ, 0, self.section.as_ptr());
            if handle.is_null() {
                return None;
            }
            let view = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, SIZE);
            CloseHandle(handle);
            if view.Value.is_null() {
                return None;
            }
            let body = shared::read(&*view.Value.cast::<Memory>());
            UnmapViewOfFile(view);
            State::unpack(&body?)
        };
        let (_, process) = self.find()?;
        current(&state, process, unsafe { GetTickCount64() }).then_some(state)
    }

    /// Whether Windows took the command.
    pub fn send(&self, command: Command) -> bool {
        let Some((hwnd, process)) = self.find() else { return false };
        unsafe {
            if command == Command::Open {
                AllowSetForegroundWindow(process);
            }
            self.message != 0 && PostMessageW(hwnd, self.message, command as usize, 0) != 0
        }
    }
}

/// Whether the running app wrote this, and still keeps it up.
fn current(state: &State, process: u32, now: u64) -> bool {
    state.process == process && (state.game.is_empty() || now.saturating_sub(state.beat) < STALE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_figures_do_not_count() {
        let state = State { process: 7, beat: 50_000, game: "Sample Game".into(), ..Default::default() };
        assert!(current(&state, 7, 50_500) && current(&state, 7, 49_000));
        assert!(!current(&state, 7, 60_000), "the app is stuck");
        assert!(!current(&state, 8, 50_500), "another copy wrote it");
        let waiting = State { game: String::new(), ..state };
        assert!(current(&waiting, 7, 9_999_999), "nothing changes without a game");
    }

    #[test]
    fn an_app_that_is_not_there_is_not_found() {
        let app = PerfDiag::new("CalPerfDiagNobody");
        assert_eq!(app.look(), None);
        assert!(!Command::ALL.into_iter().any(|c| app.send(c)));
    }
}
