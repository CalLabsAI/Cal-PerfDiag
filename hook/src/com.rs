// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! The little of COM that is needed: calling methods by their place, and letting go of objects.
use core::{ffi::c_void, mem, ptr};
use windows_sys::core::GUID;

pub type Ptr = *mut c_void;

/// An error code from Windows.
pub type Hr<T> = Result<T, i32>;

pub const fn check(hr: i32) -> Hr<()> {
    if hr < 0 { Err(hr) } else { Ok(()) }
}

/// Stands for "a call worked but gave nothing", which should never happen.
pub const NOTHING: i32 = 0x8000_4003_u32 as i32;

/// The table of methods that an object points to.
pub unsafe fn table(object: Ptr) -> *mut usize {
    unsafe { *object.cast::<*mut usize>() }
}

/// A COM method by its place in the object's table. `T` has to be the right function type.
pub unsafe fn method<T: Copy>(object: Ptr, place: usize) -> T {
    const { assert!(size_of::<T>() == size_of::<usize>()) };
    unsafe { mem::transmute_copy(&*table(object).add(place)) }
}

/// A plain address as a function. `T` has to be the right function type.
pub unsafe fn function<T: Copy>(address: usize) -> T {
    const { assert!(size_of::<T>() == size_of::<usize>()) };
    unsafe { mem::transmute_copy(&address) }
}

/// A reference to an object that this code owns. May be null.
pub struct Com(pub Ptr);

// SAFETY: they only sit behind a lock, and are only used by the thread that shows frames.
unsafe impl Send for Com {}

impl Com {
    pub const NONE: Com = Com(ptr::null_mut());

    /// Runs a call that gives an object through its last argument.
    pub fn new(f: impl FnOnce(*mut Ptr) -> i32) -> Hr<Com> {
        let mut out = ptr::null_mut();
        check(f(&mut out))?;
        if out.is_null() { Err(NOTHING) } else { Ok(Com(out)) }
    }

    /// The same object seen as something else.
    pub unsafe fn query(object: Ptr, id: &GUID) -> Hr<Com> {
        let f: unsafe extern "system" fn(Ptr, *const GUID, *mut Ptr) -> i32 = unsafe { method(object, 0) };
        Com::new(|out| unsafe { f(object, id, out) })
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let release: unsafe extern "system" fn(Ptr) -> u32 = method(self.0, 2);
                release(self.0);
            }
        }
    }
}
