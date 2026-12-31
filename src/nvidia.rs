// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! How busy an NVIDIA card is, as its own driver tells it. The driver brings `nvml.dll` along, so
//! nothing is installed. Windows' own counters stand still for seconds in some games.
use std::{ffi::c_void, ptr};
use windows_sys::{
    Win32::{Foundation::*, System::LibraryLoader::*},
    core::{PCSTR, s, w},
};

type Device = *mut c_void;
type Plain = unsafe extern "C" fn() -> i32;
type Find = unsafe extern "C" fn(PCSTR, *mut Device) -> i32;
/// Percentages of the time that the card and its memory were in use.
type Use = unsafe extern "C" fn(Device, *mut [u32; 2]) -> i32;

pub struct Driver {
    library: HMODULE,
    find: Find,
    usage: Use,
    stop: Plain,
}

impl Driver {
    /// `None` on a PC without an NVIDIA driver.
    pub fn open() -> Option<Self> {
        unsafe {
            // Only from Windows' own folder, so that no other file with this name is run.
            let library = LoadLibraryExW(w!("nvml.dll"), ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if library.is_null() {
                return None;
            }
            let get = |name: PCSTR| GetProcAddress(library, name);
            let all = (
                get(s!("nvmlInit_v2")),
                get(s!("nvmlDeviceGetHandleByPciBusId_v2")),
                get(s!("nvmlDeviceGetUtilizationRates")),
                get(s!("nvmlShutdown")),
            );
            if let (Some(start), Some(find), Some(usage), Some(stop)) = all {
                // SAFETY: these are the signatures in NVIDIA's `nvml.h`.
                let start: Plain = std::mem::transmute(start);
                if start() == 0 {
                    let find: Find = std::mem::transmute(find);
                    let usage: Use = std::mem::transmute(usage);
                    let stop: Plain = std::mem::transmute(stop);
                    return Some(Self { library, find, usage, stop });
                }
            }
            FreeLibrary(library);
            None
        }
    }

    /// The card at this place on the PCI bus, if it is one of NVIDIA's.
    pub fn card(&self, [bus, device, function]: [u32; 3]) -> Option<Card> {
        let name = format!("00000000:{bus:02X}:{device:02X}.{function:X}\0");
        let mut card = ptr::null_mut();
        let found = unsafe { (self.find)(name.as_ptr(), &mut card) } == 0 && !card.is_null();
        found.then_some(Card(card))
    }

    /// Percentage of the time in which the card was working.
    pub fn busy(&self, card: &Card) -> Option<f32> {
        let mut usage = [0; 2];
        let read = unsafe { (self.usage)(card.0, &mut usage) } == 0;
        read.then(|| usage[0].min(100) as f32)
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        unsafe {
            (self.stop)();
            FreeLibrary(self.library);
        }
    }
}

/// A card that `Driver` knows. It is only of use while that driver is open.
pub struct Card(Device);
