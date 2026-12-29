// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! A stand-in game for testing capture. It draws DirectX 11 frames at about 100 FPS and
//! stutters for 80 ms every 10 seconds. If `hog.exe` (a copy of this program) is beside it,
//! that uses the CPU for a second at every stutter, so the right answer is known.
//! At the end it prints how many frames and stutters it made. Usage: `fake_game [seconds] [options]`
//!
//! - `--api d3d9`, `--api d3d11` or `--api d3d12`: what to draw with. The last one only shows empty frames.
//! - `--exclusive`: takes the whole screen for itself, as games with that setting do. The screen
//!   changes to 1280 x 720 while it runs.
//! - `--ex`, `--pure`: the other kinds of Direct3D 9 device. `--chain`: shows its frames through the swap chain.
//! - `--old`: Direct3D 11 with one back buffer that gets copied. `--samples`: four samples for each dot.
//!   `--srgb`: a back buffer that converts colours. `--light`: one that holds light, as fractions.
//!   `--present1`: the newer call.
//! - `--check`: takes orders from standard input, for the test of the overlay inside games.
//!   `at x y` prints the colour there in the last frame, `size w h` resizes, `again` makes the device again,
//!   `frames` prints the count, and `quit` ends. Prints `changed` if something altered its settings.
use std::{
    ffi::c_void,
    io::BufRead,
    mem, ptr,
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{Foundation::*, System::LibraryLoader::*, UI::WindowsAndMessaging::*},
    core::{GUID, w},
};

type Ptr = *mut c_void;

/// Calls a COM method by its place in the object's table.
unsafe fn method<T: Copy>(object: Ptr, place: usize) -> T {
    unsafe { mem::transmute_copy(&*(*object.cast::<*const *const c_void>()).add(place)) }
}

unsafe fn release(object: Ptr) -> u32 {
    if object.is_null() { 0 } else { unsafe { method::<unsafe extern "system" fn(Ptr) -> u32>(object, 2)(object) } }
}

fn good(what: &str, hr: i32) {
    assert!(hr >= 0, "{what} gave {hr:#x}");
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

fn has(name: &str) -> bool {
    std::env::args().any(|a| a == name)
}

/// The swap chain only has to be able to change the screen's size when it takes the whole screen.
fn mode_switch() -> u32 {
    if has("--exclusive") { 2 } else { 0 }
}

trait Game {
    /// Reads one dot of the last frame as red, green and blue. Called before the next is drawn.
    unsafe fn at(&mut self, x: u32, y: u32) -> [u8; 3];
    unsafe fn draw(&mut self, colour: [f32; 4]);
    unsafe fn show(&mut self);
    /// Whether the settings are still the game's own.
    unsafe fn same(&mut self) -> bool;
    unsafe fn resize(&mut self, w: u32, h: u32);
    /// Lets go of everything and returns how much still counts on the device.
    unsafe fn end(&mut self) -> u32;
}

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
    *const c_void, u32, HMODULE, u32, *const u32, u32, u32, *const SwapChainDesc, *mut Ptr, *mut Ptr, *mut u32, *mut Ptr,
) -> i32;

struct Eleven {
    chain: Ptr,
    device: Ptr,
    context: Ptr,
    view: Ptr,
    /// Settings that are unlike the overlay's.
    blend: Ptr,
    raster: Ptr,
    present1: bool,
}

const TEXTURE: GUID = GUID::from_u128(0x6f15aaf2_d208_4e89_9ab4_489535d34f9c);
const PORT: [f32; 6] = [5.0, 6.0, 700.0, 300.0, 0.25, 0.75];

impl Eleven {
    unsafe fn new(window: HWND) -> Self {
        unsafe {
            let create = GetProcAddress(LoadLibraryW(w!("d3d11.dll")), c"D3D11CreateDeviceAndSwapChain".as_ptr().cast());
            let create: Create = mem::transmute(create.expect("DirectX 11 is missing"));
            // Two buffers, 32-bit colour, drawn to, and swapped without copying.
            let old = has("--old") || has("--samples") || has("--srgb");
            let format = if has("--srgb") { 29 } else if has("--light") { 10 } else { 28 };
            let (buffers, effect) = if old { (1, 1) } else if has("--check") { (2, 3) } else { (2, 4) };
            let samples = if has("--samples") { [4, 0] } else { [1, 0] };
            let desc = SwapChainDesc {
                size: [1280, 720], refresh: [0; 2], format: [format, 0, 0], samples, usage: 0x20, buffers, window, windowed: 1, effect, flags: mode_switch(),
            };
            let mut g = Eleven {
                chain: ptr::null_mut(), device: ptr::null_mut(), context: ptr::null_mut(), view: ptr::null_mut(),
                blend: ptr::null_mut(), raster: ptr::null_mut(), present1: has("--present1"),
            };
            good("DirectX 11", create(
                ptr::null(), 1, ptr::null_mut(), 0, ptr::null(), 0, 7, &desc, &mut g.chain, &mut g.device, ptr::null_mut(),
                &mut g.context,
            ));
            if has("--exclusive") {
                let take: unsafe extern "system" fn(Ptr, i32, Ptr) -> i32 = method(g.chain, 10);
                good("the whole screen", take(g.chain, 1, ptr::null_mut()));
                g.resize(0, 0);
            }
            type Make = unsafe extern "system" fn(Ptr, *const u32, *mut Ptr) -> i32;
            let mut blend = [0u32; 66];
            blend[2..10].copy_from_slice(&[1, 5, 6, 1, 1, 1, 1, 7]);
            good("blending", method::<Make>(g.device, 20)(g.device, blend.as_ptr(), &mut g.blend));
            let raster = [2, 2, 1, 0, 0, 0, 1, 1, 0, 0];
            good("filling", method::<Make>(g.device, 22)(g.device, raster.as_ptr(), &mut g.raster));
            g.view();
            g
        }
    }

    unsafe fn buffer(&self) -> Ptr {
        unsafe {
            let get: unsafe extern "system" fn(Ptr, u32, *const GUID, *mut Ptr) -> i32 = method(self.chain, 9);
            let mut buffer = ptr::null_mut();
            good("the back buffer", get(self.chain, 0, &TEXTURE, &mut buffer));
            buffer
        }
    }

    unsafe fn view(&mut self) {
        unsafe {
            let make: unsafe extern "system" fn(Ptr, Ptr, *const c_void, *mut Ptr) -> i32 = method(self.device, 9);
            let buffer = self.buffer();
            release(mem::replace(&mut self.view, ptr::null_mut()));
            good("the view", make(self.device, buffer, ptr::null(), &mut self.view));
            release(buffer);
        }
    }
}

impl Game for Eleven {
    unsafe fn at(&mut self, x: u32, y: u32) -> [u8; 3] {
        unsafe {
            let buffer = self.buffer();
            let mut desc = [0u32; 11];
            method::<unsafe extern "system" fn(Ptr, *mut u32)>(buffer, 10)(buffer, desc.as_mut_ptr());
            type Make = unsafe extern "system" fn(Ptr, *const u32, *const c_void, *mut Ptr) -> i32;
            let texture = |desc: &[u32; 11]| {
                let mut t = ptr::null_mut();
                good("a copy", method::<Make>(self.device, 5)(self.device, desc.as_ptr(), ptr::null(), &mut t));
                t
            };
            type Copy2 = unsafe extern "system" fn(Ptr, Ptr, Ptr);
            type Resolve = unsafe extern "system" fn(Ptr, Ptr, u32, Ptr, u32, u32);
            let (c, format) = (self.context, desc[4]);
            let several = desc[5] > 1;
            (desc[5], desc[6], desc[7], desc[8], desc[9], desc[10]) = (1, 0, 0, 0, 0, 0);
            let single = texture(&desc);
            (desc[7], desc[9]) = (3, 0x20000);
            let copy = texture(&desc);
            if several {
                method::<Resolve>(c, 57)(c, single, 0, buffer, 0, format);
            } else {
                method::<Copy2>(c, 47)(c, single, buffer);
            }
            method::<Copy2>(c, 47)(c, copy, single);
            let mut to: (*mut u8, u32, u32) = (ptr::null_mut(), 0, 0);
            type Map = unsafe extern "system" fn(Ptr, Ptr, u32, u32, u32, *mut (*mut u8, u32, u32)) -> i32;
            good("reading", method::<Map>(c, 14)(c, copy, 0, 1, 0, &mut to));
            let rgb = if format == 10 {
                let p = to.0.add((y * to.1 + x * 8) as usize).cast::<u16>();
                [fraction(*p), fraction(*p.add(1)), fraction(*p.add(2))]
            } else {
                let p = to.0.add((y * to.1 + x * 4) as usize);
                [*p, *p.add(1), *p.add(2)]
            };
            method::<unsafe extern "system" fn(Ptr, Ptr, u32)>(c, 15)(c, copy, 0);
            [buffer, single, copy].iter().for_each(|t| _ = release(*t));
            rgb
        }
    }

    unsafe fn draw(&mut self, colour: [f32; 4]) {
        unsafe {
            let c = self.context;
            method::<unsafe extern "system" fn(Ptr, Ptr, *const [f32; 4])>(c, 50)(c, self.view, &colour);
            method::<unsafe extern "system" fn(Ptr, u32, *const Ptr, Ptr)>(c, 33)(c, 1, &self.view, ptr::null_mut());
            method::<unsafe extern "system" fn(Ptr, Ptr, *const f32, u32)>(c, 35)(c, self.blend, [0.1, 0.2, 0.3, 0.4].as_ptr(), 0xff);
            method::<unsafe extern "system" fn(Ptr, Ptr)>(c, 43)(c, self.raster);
            method::<unsafe extern "system" fn(Ptr, u32, *const f32)>(c, 44)(c, 1, PORT.as_ptr());
            method::<unsafe extern "system" fn(Ptr, u32)>(c, 24)(c, 2);
        }
    }

    unsafe fn show(&mut self) {
        unsafe {
            let hr = if self.present1 {
                let none = [0usize; 4];
                method::<unsafe extern "system" fn(Ptr, u32, u32, *const usize) -> i32>(self.chain, 22)(self.chain, 0, 0, none.as_ptr())
            } else {
                method::<unsafe extern "system" fn(Ptr, u32, u32) -> i32>(self.chain, 8)(self.chain, 0, 0)
            };
            good("showing a frame", hr);
        }
    }

    unsafe fn same(&mut self) -> bool {
        unsafe {
            let c = self.context;
            let (mut blend, mut raster, mut shader) = (ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
            let (mut factor, mut mask, mut shape, mut count, mut ports) = ([0f32; 4], 0u32, 0u32, 16u32, [0f32; 96]);
            method::<unsafe extern "system" fn(Ptr, *mut Ptr, *mut f32, *mut u32)>(c, 91)(c, &mut blend, factor.as_mut_ptr(), &mut mask);
            method::<unsafe extern "system" fn(Ptr, *mut Ptr)>(c, 94)(c, &mut raster);
            method::<unsafe extern "system" fn(Ptr, *mut Ptr, *mut Ptr, *mut u32)>(c, 74)(c, &mut shader, ptr::null_mut(), ptr::null_mut());
            method::<unsafe extern "system" fn(Ptr, *mut u32)>(c, 83)(c, &mut shape);
            method::<unsafe extern "system" fn(Ptr, *mut u32, *mut f32)>(c, 95)(c, &mut count, ports.as_mut_ptr());
            [blend, raster, shader].iter().for_each(|o| _ = release(*o));
            (blend, raster, mask, shape, count) == (self.blend, self.raster, 0xff, 2, 1)
                && shader.is_null() && factor == [0.1, 0.2, 0.3, 0.4] && ports[..6] == PORT
        }
    }

    unsafe fn resize(&mut self, w: u32, h: u32) {
        unsafe {
            release(mem::replace(&mut self.view, ptr::null_mut()));
            let c = self.context;
            method::<unsafe extern "system" fn(Ptr, u32, *const Ptr, Ptr)>(c, 33)(c, 0, ptr::null(), ptr::null_mut());
            type Resize = unsafe extern "system" fn(Ptr, u32, u32, u32, u32, u32) -> i32;
            good("a new size", method::<Resize>(self.chain, 13)(self.chain, 0, w, h, 0, mode_switch()));
            self.view();
        }
    }

    unsafe fn end(&mut self) -> u32 {
        unsafe {
            if has("--exclusive") {
                method::<unsafe extern "system" fn(Ptr, i32, Ptr) -> i32>(self.chain, 10)(self.chain, 0, ptr::null_mut());
            }
            // Windows only frees the window for a next swap chain once nothing is left to do.
            method::<unsafe extern "system" fn(Ptr)>(self.context, 110)(self.context);
            [self.view, self.blend, self.raster, self.chain].iter().for_each(|o| _ = release(*o));
            method::<unsafe extern "system" fn(Ptr)>(self.context, 111)(self.context);
            release(self.context);
            release(self.device)
        }
    }
}

/// A 16-bit fraction from 0 to 1, as a byte.
fn fraction(v: u16) -> u8 {
    let (power, part) = (i32::from(v >> 10 & 31), f32::from(v & 1023) / 1024.0);
    let value = if power == 0 { part * 2f32.powi(-14) } else { (1.0 + part) * 2f32.powi(power - 15) };
    (value * 255.0).round() as u8
}

/// Shows frames without drawing anything on them.
struct Twelve {
    chain: Ptr,
}

impl Twelve {
    unsafe fn new(window: HWND) -> Self {
        unsafe {
            let find = |dll, name: &std::ffi::CStr| GetProcAddress(LoadLibraryW(dll), name.as_ptr().cast()).expect("DirectX 12 is missing");
            type Device = unsafe extern "system" fn(Ptr, u32, *const GUID, *mut Ptr) -> i32;
            type Factory = unsafe extern "system" fn(*const GUID, *mut Ptr) -> i32;
            let device: Device = mem::transmute(find(w!("d3d12.dll"), c"D3D12CreateDevice"));
            let factory: Factory = mem::transmute(find(w!("dxgi.dll"), c"CreateDXGIFactory1"));
            let (mut d, mut f, mut queue, mut chain) = (ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
            good("DirectX 12", device(ptr::null_mut(), 0xb000, &GUID::from_u128(0x189819f1_1db6_4b57_be54_1821339b85f7), &mut d));
            good("DXGI", factory(&GUID::from_u128(0x7b7166ec_21c7_44ae_b21a_c9ae321ae369), &mut f));
            type Queue = unsafe extern "system" fn(Ptr, *const [u32; 4], *const GUID, *mut Ptr) -> i32;
            let id = GUID::from_u128(0x0ec870a6_5d7e_4c22_8cfc_5baae07616ed);
            good("a queue", method::<Queue>(d, 8)(d, &[0; 4], &id, &mut queue));
            let desc = SwapChainDesc {
                size: [1280, 720], refresh: [0; 2], format: [28, 0, 0], samples: [1, 0], usage: 0x20, buffers: 2, window,
                windowed: 1, effect: 4, flags: 0,
            };
            type Chain = unsafe extern "system" fn(Ptr, Ptr, *const SwapChainDesc, *mut Ptr) -> i32;
            good("a swap chain", method::<Chain>(f, 10)(f, queue, &desc, &mut chain));
            Self { chain }
        }
    }
}

impl Game for Twelve {
    unsafe fn at(&mut self, _: u32, _: u32) -> [u8; 3] {
        [0; 3]
    }
    unsafe fn draw(&mut self, _: [f32; 4]) {}
    unsafe fn show(&mut self) {
        good("showing a frame", unsafe { method::<unsafe extern "system" fn(Ptr, u32, u32) -> i32>(self.chain, 8)(self.chain, 0, 0) });
    }
    unsafe fn same(&mut self) -> bool {
        true
    }
    unsafe fn resize(&mut self, _: u32, _: u32) {}
    unsafe fn end(&mut self) -> u32 {
        0
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Params {
    size: [u32; 2],
    format: u32,
    buffers: u32,
    samples: [u32; 2],
    effect: u32,
    window: HWND,
    windowed: i32,
    depth: [u32; 2],
    flags: u32,
    refresh: u32,
    interval: u32,
}

struct Nine {
    main: Ptr,
    device: Ptr,
    params: Params,
    /// A texture and vertices, to see that the overlay leaves them in place.
    texture: Ptr,
    points: Ptr,
    ex: bool,
    chain: bool,
}

/// A few settings that are unlike the overlay's.
const STATES: [(u32, u32); 5] = [(27, 0), (19, 5), (22, 3), (168, 7), (137, 1)];

impl Nine {
    unsafe fn new(window: HWND) -> Self {
        unsafe {
            let ex = has("--ex");
            let dll = LoadLibraryW(w!("d3d9.dll"));
            let mut main = ptr::null_mut();
            if ex {
                let make = GetProcAddress(dll, c"Direct3DCreate9Ex".as_ptr().cast()).expect("DirectX 9 is missing");
                let make: unsafe extern "system" fn(u32, *mut Ptr) -> i32 = mem::transmute(make);
                good("DirectX 9", make(32, &mut main));
            } else {
                let make = GetProcAddress(dll, c"Direct3DCreate9".as_ptr().cast()).expect("DirectX 9 is missing");
                let make: unsafe extern "system" fn(u32) -> Ptr = mem::transmute(make);
                main = make(32);
            }
            let whole = has("--exclusive");
            let samples = if has("--samples") { [4, 0] } else { [0, 0] };
            // Copying keeps the last frame in the back buffer, where `--check` can read it.
            let effect = if has("--check") && !has("--samples") { 3 } else { 1 };
            let params = Params {
                size: [1280, 720], format: 22, buffers: 1, samples, effect, window, windowed: i32::from(!whole), depth: [1, 75],
                flags: 0, refresh: 0, interval: 0x8000_0000,
            };
            let mut g = Nine { main, device: ptr::null_mut(), params, texture: ptr::null_mut(), points: ptr::null_mut(), ex, chain: has("--chain") };
            g.make();
            g
        }
    }

    unsafe fn make(&mut self) {
        unsafe {
            let how = if has("--pure") { 0x50 } else { 0x40 };
            let (window, mut params) = (self.params.window, self.params);
            let hr = if self.ex {
                type Make = unsafe extern "system" fn(Ptr, u32, u32, HWND, u32, *mut Params, *const u32, *mut Ptr) -> i32;
                let mode = [24, params.size[0], params.size[1], 0, 22, 1];
                let mode = if params.windowed == 0 { mode.as_ptr() } else { ptr::null() };
                method::<Make>(self.main, 20)(self.main, 0, 1, window, how, &mut params, mode, &mut self.device)
            } else {
                type Make = unsafe extern "system" fn(Ptr, u32, u32, HWND, u32, *mut Params, *mut Ptr) -> i32;
                method::<Make>(self.main, 16)(self.main, 0, 1, window, how, &mut params, &mut self.device)
            };
            good("a DirectX 9 device", hr);
            self.things();
        }
    }

    unsafe fn things(&mut self) {
        unsafe {
            let d = self.device;
            type Texture = unsafe extern "system" fn(Ptr, u32, u32, u32, u32, u32, u32, *mut Ptr, Ptr) -> i32;
            good("a texture", method::<Texture>(d, 23)(d, 16, 16, 1, 0x200, 21, 0, &mut self.texture, ptr::null_mut()));
            type Points = unsafe extern "system" fn(Ptr, u32, u32, u32, u32, *mut Ptr, Ptr) -> i32;
            good("vertices", method::<Points>(d, 26)(d, 600, 0x208, 0x42, 0, &mut self.points, ptr::null_mut()));
        }
    }

    unsafe fn drop_things(&mut self) {
        unsafe {
            let d = self.device;
            method::<unsafe extern "system" fn(Ptr, u32, Ptr) -> i32>(d, 65)(d, 0, ptr::null_mut());
            method::<unsafe extern "system" fn(Ptr, u32, Ptr, u32, u32) -> i32>(d, 100)(d, 0, ptr::null_mut(), 0, 0);
            release(mem::replace(&mut self.texture, ptr::null_mut()));
            release(mem::replace(&mut self.points, ptr::null_mut()));
        }
    }
}

impl Game for Nine {
    unsafe fn at(&mut self, x: u32, y: u32) -> [u8; 3] {
        unsafe {
            let d = self.device;
            let (mut back, mut single, mut copy) = (ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
            type Get = unsafe extern "system" fn(Ptr, u32, u32, u32, *mut Ptr) -> i32;
            good("the back buffer", method::<Get>(d, 18)(d, 0, 0, 0, &mut back));
            let [w, h] = self.params.size;
            type Target = unsafe extern "system" fn(Ptr, u32, u32, u32, u32, u32, i32, *mut Ptr, Ptr) -> i32;
            good("a copy", method::<Target>(d, 28)(d, w, h, 22, 0, 0, 0, &mut single, ptr::null_mut()));
            type Stretch = unsafe extern "system" fn(Ptr, Ptr, Ptr, Ptr, Ptr, u32) -> i32;
            good("copying", method::<Stretch>(d, 34)(d, back, ptr::null_mut(), single, ptr::null_mut(), 0));
            type Plain = unsafe extern "system" fn(Ptr, u32, u32, u32, u32, *mut Ptr, Ptr) -> i32;
            good("a copy", method::<Plain>(d, 36)(d, w, h, 22, 2, &mut copy, ptr::null_mut()));
            good("reading", method::<unsafe extern "system" fn(Ptr, Ptr, Ptr) -> i32>(d, 32)(d, single, copy));
            let mut to: (i32, *mut u8) = (0, ptr::null_mut());
            type Lock = unsafe extern "system" fn(Ptr, *mut (i32, *mut u8), Ptr, u32) -> i32;
            good("reading", method::<Lock>(copy, 13)(copy, &mut to, ptr::null_mut(), 0x10));
            let p = to.1.add(y as usize * to.0 as usize + x as usize * 4);
            let rgb = [*p.add(2), *p.add(1), *p];
            method::<unsafe extern "system" fn(Ptr) -> i32>(copy, 14)(copy);
            [back, single, copy].iter().for_each(|o| _ = release(*o));
            rgb
        }
    }

    unsafe fn draw(&mut self, colour: [f32; 4]) {
        unsafe {
            let d = self.device;
            let [r, g, b, _] = colour.map(|v| (v * 255.0).round() as u32);
            type Clear = unsafe extern "system" fn(Ptr, u32, Ptr, u32, u32, f32, u32) -> i32;
            method::<Clear>(d, 43)(d, 0, ptr::null_mut(), 1, r << 16 | g << 8 | b, 1.0, 0);
            for (state, value) in STATES {
                method::<unsafe extern "system" fn(Ptr, u32, u32) -> i32>(d, 57)(d, state, value);
            }
            method::<unsafe extern "system" fn(Ptr, u32, Ptr) -> i32>(d, 65)(d, 0, self.texture);
            method::<unsafe extern "system" fn(Ptr, u32, Ptr, u32, u32) -> i32>(d, 100)(d, 0, self.points, 40, 20);
            method::<unsafe extern "system" fn(Ptr, u32) -> i32>(d, 89)(d, 0x42);
        }
    }

    unsafe fn show(&mut self) {
        unsafe {
            let (d, none, any) = (self.device, ptr::null_mut(), ptr::null_mut());
            type Show = unsafe extern "system" fn(Ptr, Ptr, Ptr, HWND, Ptr) -> i32;
            type ShowEx = unsafe extern "system" fn(Ptr, Ptr, Ptr, HWND, Ptr, u32) -> i32;
            let hr = if self.chain {
                let mut chain = ptr::null_mut();
                good("the swap chain", method::<unsafe extern "system" fn(Ptr, u32, *mut Ptr) -> i32>(d, 14)(d, 0, &mut chain));
                let hr = method::<ShowEx>(chain, 3)(chain, none, none, any, none, 0);
                release(chain);
                hr
            } else if self.ex {
                method::<ShowEx>(d, 121)(d, none, none, any, none, 0)
            } else {
                method::<Show>(d, 17)(d, none, none, any, none)
            };
            // In exclusive mode the device is lost while another window is in front.
            const LOST: i32 = 0x8876_0868_u32 as i32;
            if hr == LOST {
                std::thread::sleep(Duration::from_millis(50));
                let [w, h] = self.params.size;
                if method::<unsafe extern "system" fn(Ptr) -> i32>(d, 3)(d) == 0x8876_0869_u32 as i32 {
                    self.resize(w, h);
                }
                return;
            }
            good("showing a frame", hr);
        }
    }

    unsafe fn same(&mut self) -> bool {
        unsafe {
            let d = self.device;
            let (mut texture, mut points, mut start, mut step, mut kind) = (ptr::null_mut(), ptr::null_mut(), 0u32, 0u32, 0u32);
            method::<unsafe extern "system" fn(Ptr, u32, *mut Ptr) -> i32>(d, 64)(d, 0, &mut texture);
            method::<unsafe extern "system" fn(Ptr, u32, *mut Ptr, *mut u32, *mut u32) -> i32>(d, 101)(d, 0, &mut points, &mut start, &mut step);
            method::<unsafe extern "system" fn(Ptr, *mut u32) -> i32>(d, 90)(d, &mut kind);
            [texture, points].iter().for_each(|o| _ = release(*o));
            // A pure device does not tell its settings.
            let states = has("--pure") || STATES.iter().all(|&(state, want)| {
                let mut value = 0;
                method::<unsafe extern "system" fn(Ptr, u32, *mut u32) -> i32>(d, 58)(d, state, &mut value);
                value == want
            });
            states && (texture, points, start, step, kind) == (self.texture, self.points, 40, 20, 0x42)
        }
    }

    unsafe fn resize(&mut self, w: u32, h: u32) {
        unsafe {
            self.drop_things();
            self.params.size = [w, h];
            let (d, mut params) = (self.device, self.params);
            let hr = if self.ex {
                method::<unsafe extern "system" fn(Ptr, *mut Params, Ptr) -> i32>(d, 132)(d, &mut params, ptr::null_mut())
            } else {
                method::<unsafe extern "system" fn(Ptr, *mut Params) -> i32>(d, 16)(d, &mut params)
            };
            good("a new size", hr);
            self.things();
        }
    }

    unsafe fn end(&mut self) -> u32 {
        unsafe {
            self.drop_things();
            release(self.device)
        }
    }
}

/// Does what came in on standard input. Returns whether to stop.
unsafe fn obey(orders: &Receiver<String>, game: &mut Box<dyn Game>, window: HWND, frames: u32) -> bool {
    while let Ok(line) = orders.try_recv() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let number = |i: usize| words.get(i).and_then(|v| v.parse().ok()).unwrap_or(0);
        unsafe {
            match words.first().copied().unwrap_or("quit") {
                "at" => println!("{:?}", game.at(number(1), number(2))),
                "size" => {
                    game.resize(number(1), number(2));
                    println!("resized");
                }
                "again" => {
                    println!("{}", game.end());
                    *game = start(window);
                }
                "frames" => println!("{frames}"),
                _ => return true,
            }
        }
    }
    false
}

unsafe fn start(window: HWND) -> Box<dyn Game> {
    let args: Vec<String> = std::env::args().collect();
    let api = args.windows(2).find(|a| a[0] == "--api").map(|a| a[1].as_str());
    unsafe {
        match api {
            Some("d3d9") => Box::new(Nine::new(window)),
            Some("d3d12") => Box::new(Twelve::new(window)),
            _ => Box::new(Eleven::new(window)),
        }
    }
}

fn main() {
    if has("--hog") {
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()) / 2;
        let all: Vec<_> = (0..threads).map(|_| std::thread::spawn(|| spin(Duration::from_secs(1)))).collect();
        all.into_iter().for_each(|t| t.join().unwrap());
        return;
    }
    let seconds = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(60);
    let hog = std::env::current_exe().unwrap().with_file_name("hog.exe");
    let check = has("--check");
    let (send, orders) = channel();
    if check {
        std::thread::spawn(move || std::io::stdin().lock().lines().map_while(Result::ok).try_for_each(|l| send.send(l)));
    }
    unsafe {
        let module = GetModuleHandleW(ptr::null());
        let mut class: WNDCLASSW = mem::zeroed();
        class.lpfnWndProc = Some(on_message);
        (class.hInstance, class.lpszClassName) = (module, w!("FakeGame"));
        RegisterClassW(&class);
        let (style, none) = (WS_OVERLAPPEDWINDOW | WS_VISIBLE, ptr::null_mut());
        // The test does not need the keyboard, so it leaves the user's window in front.
        let look = if check { WS_EX_NOACTIVATE } else { 0 };
        let window =
            CreateWindowExW(look, w!("FakeGame"), w!("Fake Game"), style, 80, 80, 1280, 760, none, none, module, ptr::null());
        if !check {
            SetForegroundWindow(window);
        }
        let mut game = start(window);
        if check {
            println!("ready");
        }

        let start = Instant::now();
        let (mut frames, mut stutters, mut children) = (0, 0, vec![]);
        while start.elapsed() < Duration::from_secs(seconds) {
            let begin = Instant::now();
            let mut m: MSG = mem::zeroed();
            while PeekMessageW(&mut m, none, 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&m);
            }
            if check && obey(&orders, &mut game, window, frames) {
                break;
            }
            let t = start.elapsed().as_secs_f32();
            game.draw(if check { [0.2, 0.4, 0.6, 1.0] } else { [0.1, 0.2 + 0.1 * t.sin(), 0.3, 1.0] });
            let mut wait = Duration::from_millis(10);
            if !check && t as u32 / 10 > stutters {
                stutters += 1;
                children.extend(std::process::Command::new(&hog).arg("--hog").spawn());
                wait = Duration::from_millis(80);
                println!("stutter at {t:.2}");
            }
            spin(wait.saturating_sub(begin.elapsed()));
            game.show();
            if check && !game.same() {
                println!("changed");
            }
            frames += 1;
        }
        println!("{frames} frames and {stutters} stutters in {:.2} seconds", start.elapsed().as_secs_f32());
        for mut c in children {
            let _ = c.wait();
        }
        let left = game.end();
        if check {
            println!("{left} left");
        }
    }
}
