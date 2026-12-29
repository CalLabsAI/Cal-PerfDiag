// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Draws the overlay inside a game that has the whole screen to itself.
//!
//! The app loads this into one game, after the user allowed it for that game. It is an ordinary
//! DLL with a clear name, and it hides from nothing. It shows the picture that the app puts in
//! shared memory, just before each frame is shown, and reads and changes nothing else in the game.
//!
//! When the app closes, falls silent or switches the overlay off, the game's own functions are put
//! back and everything made here is let go. The DLL itself stays loaded, doing nothing, until the
//! game ends: a game thread may still be inside one of these functions, or another overlay may
//! have kept the address of one, and unloading would then crash the game.
//!
//! A panic would end the game, so nothing here may panic: no indexing, no `unwrap`.
#![cfg(windows)]
mod com;
mod d3d9;
mod dxgi;
mod shared;

use shared::Header;
use std::{
    cell::Cell,
    ffi::c_void,
    ptr,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU32, Ordering::*, fence},
    },
};
use windows_sys::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HMODULE},
        System::{
            LibraryLoader::*, Memory::*, Performance::*, SystemInformation::GetTickCount64,
            Threading::{CreateThread, GetCurrentProcessId, Sleep},
        },
    },
    core::{PCWSTR, w},
};

/// The app wants the overlay on screen and is alive.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Drawing went wrong once, so it stays off in this game.
static BROKEN: AtomicBool = AtomicBool::new(false);
static CODE: AtomicU32 = AtomicU32::new(0);
/// What the game draws with, once a frame has been seen.
static API: AtomicU32 = AtomicU32::new(0);
/// Whether `API` is one that the overlay cannot be drawn with.
static FOREIGN: AtomicBool = AtomicBool::new(false);
static FRAMES: AtomicU32 = AtomicU32::new(0);
static COST: AtomicU32 = AtomicU32::new(0);

/// The newest picture. The game's thread only ever tries this lock and never waits for it.
static SHOWN: Mutex<Shown> = Mutex::new(Shown { spot: Spot::NONE, px: vec![] });
/// Goes up with each new picture.
static TURN: AtomicU32 = AtomicU32::new(0);

/// Size and place of a picture.
#[derive(Clone, Copy, PartialEq)]
struct Spot {
    w: u32,
    h: u32,
    x: u32,
    y: u32,
    margin: u32,
}

impl Spot {
    const NONE: Spot = Spot { w: 0, h: 0, x: 0, y: 0, margin: 0 };

    /// Its top left corner on a back buffer of this size.
    fn corner(&self, width: u32, height: u32) -> (i32, i32) {
        let at = |room: u32, size: u32, percent: u32| shared::place(0, room as i32, size as i32, self.margin as i32, percent as i32);
        (at(width, self.w, self.x), at(height, self.h, self.y))
    }
}

struct Shown {
    spot: Spot,
    /// Blue, green, red and alpha, already multiplied by alpha.
    px: Vec<u32>,
}

/// The picture, if it changed since turn `seen` and is free right now.
fn fresh(seen: &mut u32) -> Option<MutexGuard<'static, Shown>> {
    let turn = TURN.load(Acquire);
    if turn == *seen {
        return None;
    }
    let shown = SHOWN.try_lock().ok()?;
    *seen = turn;
    Some(shown)
}

thread_local!(static DEPTH: Cell<u32> = const { Cell::new(0) });

/// Marks that this thread is inside one of the replaced functions. Windows' own functions call each
/// other, and only the outermost call may draw.
struct Inside {
    outer: bool,
}

impl Inside {
    fn new() -> Self {
        let before = DEPTH.with(|d| d.replace(d.get().saturating_add(1)));
        Self { outer: before == 0 }
    }
}

impl Drop for Inside {
    fn drop(&mut self) {
        DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

fn counter() -> i64 {
    let mut now = 0;
    unsafe { QueryPerformanceCounter(&mut now) };
    now
}

/// Keeps count of a drawn frame, and of what it cost.
fn drawn(api: u32, start: i64) {
    let mut freq = 0;
    unsafe { QueryPerformanceFrequency(&mut freq) };
    let took = (counter() - start).clamp(0, 1 << 32) * 1_000_000_000 / freq.max(1);
    let old = COST.load(Relaxed) as i64;
    let mean = if old == 0 { took } else { old + (took - old) / 32 };
    COST.store(mean.clamp(1, u32::MAX as i64) as u32, Relaxed);
    API.store(api, Relaxed);
    FOREIGN.store(false, Relaxed);
    FRAMES.fetch_add(1, Release);
}

/// The game showed a frame with something the overlay cannot be drawn with.
fn foreign(api: u32) {
    if FRAMES.load(Relaxed) == 0 {
        API.store(api, Relaxed);
        FOREIGN.store(true, Relaxed);
    }
}

/// Switches drawing off for good.
fn fail(code: i32) {
    CODE.store(code as u32, Relaxed);
    BROKEN.store(true, Release);
}

fn active() -> bool {
    ACTIVE.load(Acquire) && !BROKEN.load(Acquire)
}

/// The shared memory while it is open.
struct Link {
    handle: HANDLE,
    base: *mut c_void,
}

impl Link {
    fn open() -> Option<Link> {
        unsafe {
            let name = shared::name(GetCurrentProcessId());
            let handle = OpenFileMappingW(FILE_MAP_READ | FILE_MAP_WRITE, 0, name.as_ptr());
            if handle.is_null() {
                return None;
            }
            // Fails when the memory is smaller than it should be, so everything below stays inside it.
            let base = MapViewOfFile(handle, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, shared::SIZE).Value;
            if base.is_null() {
                CloseHandle(handle);
                return None;
            }
            Some(Link { handle, base })
        }
    }

    fn head(&self) -> &Header {
        // SAFETY: the view is large enough and every field is an atomic, so any contents are valid.
        unsafe { &*self.base.cast::<Header>() }
    }

    /// Whether the app is still there.
    fn alive(&self) -> bool {
        let now = unsafe { GetTickCount64() };
        let head = self.head();
        head.ready.load(Acquire) == shared::READY && now.saturating_sub(head.beat.load(Relaxed)) < shared::SILENCE
    }

    /// Copies a new picture out. The size is read once and checked, because the app's side could change it.
    fn take(&self, last: &mut u32) {
        let head = self.head();
        let turn = head.turn.load(Acquire);
        if turn == *last || turn & 1 == 1 {
            return;
        }
        let read = |v: &AtomicU32| v.load(Relaxed);
        let spot = Spot {
            w: read(&head.width),
            h: read(&head.height),
            x: read(&head.x).min(100),
            y: read(&head.y).min(100),
            margin: read(&head.margin).min(200),
        };
        let Some(all) = shared::pixels(spot.w, spot.h) else { return };
        let mut px = vec![0u32; all];
        // SAFETY: `pixels` made sure that this many fit behind the header.
        unsafe { ptr::copy_nonoverlapping(self.base.byte_add(shared::PICTURE).cast::<u32>(), px.as_mut_ptr(), all) };
        fence(Acquire);
        if head.turn.load(Relaxed) != turn {
            return; // Written to meanwhile, so the next look takes it.
        }
        *last = turn;
        if let Ok(mut shown) = SHOWN.lock() {
            *shown = Shown { spot, px };
            TURN.fetch_add(1, Release);
        }
    }

    fn report(&self, state: u32) {
        let head = self.head();
        head.api.store(API.load(Relaxed), Relaxed);
        head.code.store(CODE.load(Relaxed), Relaxed);
        head.cost.store(COST.load(Relaxed), Relaxed);
        head.frames.store(FRAMES.load(Acquire), Relaxed);
        head.state.store(state, Release);
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        unsafe {
            UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.base });
            CloseHandle(self.handle);
        }
    }
}

fn loaded(name: PCWSTR) -> HMODULE {
    unsafe { GetModuleHandleW(name) }
}

/// Looks for another way that the game may be drawing, when no frame has come by.
fn guess() -> u32 {
    if FOREIGN.load(Relaxed) {
        return API.load(Relaxed);
    }
    let others = [(w!("vulkan-1.dll"), shared::VULKAN), (w!("opengl32.dll"), shared::OPENGL), (w!("d3d12.dll"), 12), (w!("d3d10core.dll"), 10)];
    others.iter().find(|o| !loaded(o.0).is_null()).map_or(0, |o| o.1)
}

/// Puts the game's own functions back, as soon as the game's thread has let go of what was made.
fn rest() {
    ACTIVE.store(false, Release);
    dxgi::rest();
    d3d9::rest();
}

/// Milliseconds between two looks at the shared memory while drawing.
const LOOK: u32 = 50;
/// Looks without a frame before something else is tried: a second.
const QUIET: u32 = 20;

/// Works with the app until it falls silent.
fn serve(link: &Link) {
    let (mut last, mut seen, mut still) = (0, FRAMES.load(Relaxed), 0);
    while link.alive() {
        let on = link.head().on.load(Relaxed) == 1;
        link.take(&mut last);
        if !on || BROKEN.load(Acquire) {
            rest();
            still = 0;
            link.report(if BROKEN.load(Acquire) { shared::FAILED } else { shared::RESTING });
        } else {
            let frames = FRAMES.load(Relaxed);
            still = if frames == seen { still + 1 } else { 0 };
            seen = frames;
            if TURN.load(Relaxed) > 0 {
                ACTIVE.store(true, Release);
                if let Err(code) = dxgi::arm() {
                    fail(code);
                }
                // Only when no frame comes by, so that a Direct3D 11 game never gets this. A game that
                // made its Direct3D 9 device again has to be found again.
                if still < 2 {
                    d3d9::disarm();
                } else if let Err(code) = d3d9::arm(still > QUIET)
                    && frames == 0
                {
                    fail(code);
                }
            }
            link.report(if frames > 0 && still < QUIET {
                shared::DRAWING
            } else if still > 2 * QUIET && frames == 0 && guess() != 0 {
                API.store(guess(), Relaxed);
                shared::UNSUPPORTED
            } else {
                shared::LOADED
            });
        }
        unsafe { Sleep(LOOK) };
    }
}

unsafe extern "system" fn work(_: *mut c_void) -> u32 {
    loop {
        if let Some(link) = Link::open() {
            serve(&link);
        }
        // Without the app this only looks for it now and then.
        rest();
        unsafe { Sleep(500) };
    }
}

/// Windows calls this when the DLL is loaded. Little is allowed in here, so a thread does the work.
#[unsafe(no_mangle)]
unsafe extern "system" fn DllMain(module: HMODULE, reason: u32, _: *mut c_void) -> i32 {
    if reason == 1 {
        unsafe {
            DisableThreadLibraryCalls(module);
            let thread = CreateThread(ptr::null(), 256 * 1024, Some(work), ptr::null(), 0, ptr::null_mut());
            if thread.is_null() {
                return 0;
            }
            CloseHandle(thread);
        }
    }
    1
}
