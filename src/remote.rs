// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Lets other programs on this PC, such as the Stream Deck plugin, see what the app shows and
//! press a few of its buttons. No network is used: the figures are in shared memory that others
//! can only read, and the buttons arrive as a window message.
use crate::app::{Act, App};
use crate::model::READING;
use crate::shared::{self, Command, Memory, SIZE, State};
use std::ptr;
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::*, *},
    System::{Memory::*, SystemInformation::GetTickCount64},
    UI::{Shell::IsUserAnAdmin, WindowsAndMessaging::RegisterWindowMessageW},
};

/// Does what another program asked for, the same way as the shortcuts and buttons do it.
/// Returns whether the window should open, which only the window can do.
pub fn obey(app: &mut App, number: usize) -> bool {
    match Command::from(number) {
        Some(Command::Overlay) => app.show_key(),
        Some(Command::NextPreset) => app.next_preset(),
        // The button is only there while a game is attached.
        Some(Command::Record) if !app.live.game.is_empty() => app.act(Act::Record),
        Some(Command::Open) => return true,
        Some(Command::Record) | None => {}
    }
    false
}

fn state(app: &App) -> State {
    let live = &app.live;
    State {
        beat: unsafe { GetTickCount64() },
        process: std::process::id(),
        recording: live.recording,
        overlay: app.opts.show,
        on_screen: app.overlay_on(),
        blocked: app.blocked().is_some(),
        loading: live.loading,
        editing: app.screen.editing(),
        seconds: live.seconds,
        game: live.game.clone(),
        preset: app.preset().name.clone(),
        readings: READING.iter().zip(&live.values).map(|(r, value)| (r.1.into(), value.clone())).collect(),
    }
}

/// The app's end of the connection.
pub struct Remote {
    /// The window message that brings a command, or 0 if Windows did not give one.
    pub message: u32,
    name: Vec<u16>,
    section: Option<Section>,
    /// What was written last.
    last: State,
}

impl Remote {
    /// `window` is the class of the window that gets the commands.
    pub fn new(window: &str) -> Self {
        let message = unsafe { RegisterWindowMessageW(shared::wide(shared::MESSAGE).as_ptr()) };
        Self { message, name: shared::wide(&shared::section(window)), section: None, last: State::default() }
    }

    /// Shows others what the app shows now. Costs next to nothing if that did not change.
    pub fn tell(&mut self, app: &App) {
        let now = state(app);
        // While a game is attached, the time shows that the figures are still being kept up.
        let fresh = !now.game.is_empty() && now.beat - self.last.beat >= 400;
        if !fresh && (State { beat: self.last.beat, ..now.clone() }) == self.last {
            return;
        }
        // Another copy that is still closing may have the name, so a failure is tried again.
        self.section = self.section.take().or_else(|| Section::new(&self.name, &access()));
        if let Some(s) = &self.section {
            shared::write(s.memory(), &now.pack());
            self.last = now;
        }
    }

    /// Takes the figures away, because the app is closing.
    pub fn close(&mut self) {
        self.section = None;
    }
}

struct Section {
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}

/// Full access for Windows, administrators and whoever made it. The person at the PC may read.
const ACCESS: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;OW)(A;;GR;;;IU)";
/// With admin rights, programs without them may read but not write, even if the same person runs them.
const LABEL: &str = "S:(ML;;NW;;;HI)";

fn access() -> String {
    format!("{ACCESS}{}", if unsafe { IsUserAnAdmin() } != 0 { LABEL } else { "" })
}

impl Section {
    /// `None` if the name is taken, because then someone else decides what is in it.
    fn new(name: &[u16], access: &str) -> Option<Self> {
        let access = shared::wide(access);
        unsafe {
            let mut rules = ptr::null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(access.as_ptr(), SDDL_REVISION_1, &mut rules, ptr::null_mut()) == 0 {
                return None;
            }
            let attributes =
                SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: rules, bInheritHandle: 0 };
            let handle = CreateFileMappingW(INVALID_HANDLE_VALUE, &attributes, PAGE_READWRITE, 0, SIZE as u32, name.as_ptr());
            let taken = GetLastError() == ERROR_ALREADY_EXISTS;
            LocalFree(rules);
            if handle.is_null() {
                return None;
            }
            let view = if taken { MEMORY_MAPPED_VIEW_ADDRESS { Value: ptr::null_mut() } } else { MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0, SIZE) };
            if view.Value.is_null() {
                CloseHandle(handle);
                return None;
            }
            Some(Self { handle, view })
        }
    }

    fn memory(&self) -> &Memory {
        // The view is `SIZE` bytes, starts at a page, and lives as long as `self`.
        unsafe { &*self.view.Value.cast() }
    }
}

impl Drop for Section {
    fn drop(&mut self) {
        unsafe {
            UnmapViewOfFile(self.view);
            CloseHandle(self.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Options, Screen};
    use crate::model::{Live, sample};
    use crate::streamdeck::perfdiag::PerfDiag;

    fn playing() -> App {
        let mut app = App::new(Options::default());
        app.live = sample::live();
        app
    }

    #[test]
    fn a_command_does_what_the_shortcut_or_button_does() {
        let mut app = playing();
        assert!(!obey(&mut app, Command::Overlay as usize) && !app.opts.show && app.wants.overlay && app.wants.keys);
        obey(&mut app, Command::Overlay as usize);
        assert!(app.opts.show);
        let before = app.opts.current;
        obey(&mut app, Command::NextPreset as usize);
        assert_eq!(app.opts.current, before + 1);
        obey(&mut app, Command::Record as usize);
        assert_eq!((app.live.recording, app.wants.record), (false, Some(false)));
        assert!(obey(&mut app, Command::Open as usize));
    }

    #[test]
    fn a_command_never_allows_the_overlay_beside_a_strict_anti_cheat() {
        let mut app = playing();
        app.live.guard = Some("Sample Guard");
        for _ in 0..4 {
            obey(&mut app, Command::Overlay as usize);
            assert!(app.opts.allowed.is_empty() && !app.overlay_on());
        }
    }

    #[test]
    fn nothing_is_recorded_without_a_game_and_other_numbers_do_nothing() {
        let mut app = App::new(Options::default());
        obey(&mut app, Command::Record as usize);
        assert!(!app.live.recording && app.wants.record.is_none());
        let mut app = playing();
        let saved = app.saved_text();
        for number in [0, 5, 99, usize::MAX] {
            assert!(!obey(&mut app, number));
        }
        assert_eq!((app.saved_text(), app.wants), (saved, Default::default()));
        // An edited preset is not left behind.
        let mut app = playing();
        app.act(Act::Edit);
        let before = app.opts.current;
        obey(&mut app, Command::NextPreset as usize);
        assert_eq!((app.opts.current, app.screen.editing()), (before, true));
    }

    #[test]
    fn the_figures_say_what_the_app_shows() {
        let mut app = playing();
        let s = state(&app);
        assert_eq!((s.game.as_str(), s.preset.as_str(), s.seconds), ("Sample Game", "Standard", 768));
        assert!(s.recording && s.overlay && s.on_screen && !s.blocked && !s.loading && !s.editing);
        assert_eq!(s.readings[1], ("1% LOW".to_string(), "97".to_string()));
        assert!(READING.len() <= shared::ROOM);
        // All of it fits, whatever this PC reports.
        assert_eq!(State::unpack(&s.pack()), s);
        app.live = Live { guard: Some("Sample Guard"), loading: true, ..sample::live() };
        app.screen = Screen::Colours;
        let s = state(&app);
        assert!(s.blocked && !s.on_screen && s.loading && s.editing);
    }

    #[test]
    fn a_name_has_one_owner_and_goes_away_with_it() {
        let name = shared::wide(&format!("Local\\CalPerfDiagTestName{}", std::process::id()));
        let first = Section::new(&name, &access());
        assert!(first.is_some());
        assert!(Section::new(&name, &access()).is_none(), "taken");
        drop(first);
        // A program may give its own level as the label, which is what the app does with admin rights.
        assert!(Section::new(&name, &format!("{ACCESS}{}", LABEL.replace("HI", "ME"))).is_some());
    }

    #[test]
    fn the_rules_for_admin_rights_are_well_formed() {
        let text = shared::wide(&format!("{ACCESS}{LABEL}"));
        unsafe {
            let mut rules = ptr::null_mut();
            assert_ne!(ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(), SDDL_REVISION_1, &mut rules, ptr::null_mut()), 0);
            LocalFree(rules);
        }
    }

    #[test]
    fn figures_without_a_window_are_not_believed() {
        let class = format!("CalPerfDiagTestAlone{}", std::process::id());
        let mut remote = Remote::new(&class);
        remote.tell(&playing());
        assert!(remote.section.is_some());
        assert_eq!(PerfDiag::new(&class).look(), None);
    }

    /// Prints what one update costs.
    #[test]
    #[ignore]
    fn cost() {
        let mut remote = Remote::new("CalPerfDiagTestCost");
        let mut app = playing();
        remote.tell(&app);
        let time = |what: &str, f: &mut dyn FnMut(usize)| {
            let start = std::time::Instant::now();
            (0..10_000).for_each(&mut *f);
            println!("{what}: {:?}", start.elapsed() / 10_000);
        };
        time("nothing changed", &mut |_| remote.tell(&app));
        time("a new figure", &mut |i| {
            app.live.values[0] = i.to_string();
            remote.tell(&app);
        });
    }
}
