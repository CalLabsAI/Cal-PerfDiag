// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! A stand-in game for testing capture. It draws DirectX 11 frames at about 100 FPS and
//! stutters for 80 ms every 10 seconds. If `hog.exe` (a copy of this program) is beside it,
//! that uses the CPU for a second at every stutter, so the right answer is known.
//! At the end it prints how many frames and stutters it made. Usage: `fake_game [seconds]`
use std::{
    ffi::c_void,
    mem, ptr,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{Foundation::*, System::LibraryLoader::*, UI::WindowsAndMessaging::*},
    core::{GUID, w},
};

#[repr(C)]
struct SwapChainDesc {
    size: [u32; 2],
    refresh: [u32; 2],
    format: [u32; 3],
    samples: [u32; 2],
    usage: u32,
    buffers: u32,
    window: HWND,
    windowed: i32,
    effect: u32,
    flags: u32,
}

type Create = unsafe extern "system" fn(
    *const c_void, u32, HMODULE, u32, *const u32, u32, u32, *const SwapChainDesc, *mut *mut c_void, *mut *mut c_void,
    *mut u32, *mut *mut c_void,
) -> i32;

/// Calls a COM method by its place in the object's table.
unsafe fn method<T: Copy>(object: *mut c_void, place: usize) -> T {
    unsafe { mem::transmute_copy(&*(*object.cast::<*const *const c_void>()).add(place)) }
}

unsafe extern "system" fn on_message(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

fn spin(time: Duration) {
    let start = Instant::now();
    while start.elapsed() < time {
        std::hint::spin_loop();
    }
}

fn main() {
    if std::env::args().any(|a| a == "--hog") {
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()) / 2;
        let all: Vec<_> = (0..threads).map(|_| std::thread::spawn(|| spin(Duration::from_secs(1)))).collect();
        all.into_iter().for_each(|t| t.join().unwrap());
        return;
    }
    let seconds = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(60);
    let hog = std::env::current_exe().unwrap().with_file_name("hog.exe");
    unsafe {
        let module = GetModuleHandleW(ptr::null());
        let mut class: WNDCLASSW = mem::zeroed();
        class.lpfnWndProc = Some(on_message);
        (class.hInstance, class.lpszClassName) = (module, w!("FakeGame"));
        RegisterClassW(&class);
        let (style, none) = (WS_OVERLAPPEDWINDOW | WS_VISIBLE, ptr::null_mut());
        let window =
            CreateWindowExW(0, w!("FakeGame"), w!("Fake Game"), style, 80, 80, 1280, 760, none, none, module, ptr::null());
        SetForegroundWindow(window);

        let create = GetProcAddress(LoadLibraryW(w!("d3d11.dll")), c"D3D11CreateDeviceAndSwapChain".as_ptr().cast());
        let create: Create = mem::transmute(create.expect("DirectX 11 is missing"));
        // Two buffers, 32-bit colour, drawn to, and swapped without copying.
        let desc = SwapChainDesc {
            size: [1280, 720], refresh: [0; 2], format: [28, 0, 0], samples: [1, 0], usage: 0x20, buffers: 2, window,
            windowed: 1, effect: 4, flags: 0,
        };
        let (mut chain, mut device, mut context) = (ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
        let made = create(
            ptr::null(), 1, ptr::null_mut(), 0, ptr::null(), 0, 7, &desc, &mut chain, &mut device, ptr::null_mut(), &mut context,
        );
        assert!(made >= 0, "DirectX 11 gave {made:#x}");
        let present: unsafe extern "system" fn(*mut c_void, u32, u32) -> i32 = method(chain, 8);
        let get_buffer: unsafe extern "system" fn(*mut c_void, u32, *const GUID, *mut *mut c_void) -> i32 = method(chain, 9);
        let make_view: unsafe extern "system" fn(*mut c_void, *mut c_void, *const c_void, *mut *mut c_void) -> i32 =
            method(device, 9);
        let clear: unsafe extern "system" fn(*mut c_void, *mut c_void, *const [f32; 4]) = method(context, 50);
        let texture = GUID::from_u128(0x6f15aaf2_d208_4e89_9ab4_489535d34f9c);
        let (mut buffer, mut view) = (ptr::null_mut(), ptr::null_mut());
        assert!(get_buffer(chain, 0, &texture, &mut buffer) >= 0);
        assert!(make_view(device, buffer, ptr::null(), &mut view) >= 0);

        let start = Instant::now();
        let (mut frames, mut stutters, mut children) = (0, 0, vec![]);
        while start.elapsed() < Duration::from_secs(seconds) {
            let begin = Instant::now();
            let mut m: MSG = mem::zeroed();
            while PeekMessageW(&mut m, none, 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&m);
            }
            let t = start.elapsed().as_secs_f32();
            clear(context, view, &[0.1, 0.2 + 0.1 * t.sin(), 0.3, 1.0]);
            let mut wait = Duration::from_millis(10);
            if t as u32 / 10 > stutters {
                stutters += 1;
                children.extend(std::process::Command::new(&hog).arg("--hog").spawn());
                wait = Duration::from_millis(80);
                println!("stutter at {t:.2}");
            }
            spin(wait.saturating_sub(begin.elapsed()));
            assert!(present(chain, 0, 0) >= 0);
            frames += 1;
        }
        println!("{frames} frames and {stutters} stutters in {:.2} seconds", start.elapsed().as_secs_f32());
        for mut c in children {
            let _ = c.wait();
        }
    }
}
