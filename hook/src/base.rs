// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! What Rust's standard library would bring, in the few lines that are needed here. Without it the
//! DLL is a sixth of the size, and there is far less of it in the game.
use core::{
    alloc::{GlobalAlloc, Layout},
    cell::UnsafeCell,
    ops::{Deref, DerefMut},
    sync::atomic::{AtomicBool, AtomicU32, Ordering::*},
};
use windows_sys::Win32::System::{Memory::*, Threading::*};

/// The game's own heap.
struct Heap;

#[cfg_attr(not(test), global_allocator)]
#[cfg_attr(test, allow(dead_code))]
static HEAP: Heap = Heap;

// SAFETY: Windows' heap gives blocks on 16 bytes, and nothing here asks for more.
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.align() > 16 { core::ptr::null_mut() } else { unsafe { HeapAlloc(GetProcessHeap(), 0, layout.size()).cast() } }
    }
    unsafe fn dealloc(&self, at: *mut u8, _: Layout) {
        unsafe { HeapFree(GetProcessHeap(), 0, at.cast()) };
    }
}

/// Never reached, but Rust wants to know what to do.
#[cfg(not(test))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    unsafe { TerminateProcess(GetCurrentProcess(), 1) };
    loop {}
}

/// Rust's own parts were built to clean up after a panic, and look for this.
#[cfg(all(not(test), debug_assertions))]
#[unsafe(no_mangle)]
extern "C" fn rust_eh_personality() {}

/// Something that one thread at a time may use.
pub struct Lock<T> {
    taken: AtomicBool,
    inner: UnsafeCell<T>,
}

// SAFETY: only the holder of `Held` gets to `inner`.
unsafe impl<T: Send> Sync for Lock<T> {}

impl<T> Lock<T> {
    pub const fn new(inner: T) -> Self {
        Self { taken: AtomicBool::new(false), inner: UnsafeCell::new(inner) }
    }

    /// Never waits.
    pub fn try_lock(&'static self) -> Option<Held<T>> {
        self.taken.compare_exchange(false, true, Acquire, Relaxed).is_ok().then_some(Held(self))
    }

    /// Waits. Everything here holds a lock for well under a millisecond.
    pub fn lock(&'static self) -> Held<T> {
        let mut tries = 0u32;
        loop {
            if let Some(held) = self.try_lock() {
                return held;
            }
            tries = tries.saturating_add(1);
            // Sleeping for no time only lets threads run that are as important as this one.
            unsafe { Sleep(u32::from(tries > 20)) };
        }
    }
}

pub struct Held<T: 'static>(&'static Lock<T>);

impl<T> Deref for Held<T> {
    type Target = T;
    fn deref(&self) -> &T {
        unsafe { &*self.0.inner.get() }
    }
}

impl<T> DerefMut for Held<T> {
    fn deref_mut(&mut self) -> &mut T {
        unsafe { &mut *self.0.inner.get() }
    }
}

impl<T> Drop for Held<T> {
    fn drop(&mut self) {
        self.0.taken.store(false, Release);
    }
}

/// Where each thread keeps how deep it is inside the replaced functions.
static DEPTH: AtomicU32 = AtomicU32::new(TLS_OUT_OF_INDEXES);

/// Has to work before anything is replaced.
pub fn prepare() -> bool {
    DEPTH.store(unsafe { TlsAlloc() }, Release);
    DEPTH.load(Relaxed) != TLS_OUT_OF_INDEXES
}

/// Marks that this thread is inside one of the replaced functions. Windows' own functions call each
/// other, and only the outermost call may draw.
pub struct Inside {
    pub outer: bool,
}

impl Inside {
    pub fn new() -> Self {
        Self { outer: Self::step(1) == 0 }
    }

    /// Changes how deep this thread is, and gives how deep it was. Like all of Windows' functions, this
    /// changes the error code that `GetLastError` gives, which the game may be about to read.
    fn step(by: isize) -> isize {
        unsafe {
            let (index, error) = (DEPTH.load(Acquire), windows_sys::Win32::Foundation::GetLastError());
            let before = TlsGetValue(index) as isize;
            TlsSetValue(index, (before + by) as *const _);
            windows_sys::Win32::Foundation::SetLastError(error);
            before
        }
    }
}

impl Drop for Inside {
    fn drop(&mut self) {
        Self::step(-1);
    }
}
