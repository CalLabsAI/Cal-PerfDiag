// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Direct3D 11. All swap chains share one table of methods, so an entry changed there is changed
//! for the game's too. Another overlay that also changed it keeps working, before or after this one.
//!
//! Nothing that belongs to the back buffer is kept between frames. That is why `ResizeBuffers`
//! does not have to be replaced as well: when the game calls it, there is nothing in the way.
//! What is kept does keep the game's device alive, and with it the hold on the window. So it is
//! freed as soon as the swap chain goes, before the game makes a new one.
use crate::{
    Inside, Spot,
    com::{Com, Hr, Ptr, check, function, method, table},
    counter, drawn, fail, foreign, fresh, loaded, shared,
};
use std::{
    ffi::c_void,
    mem, ptr,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering::*},
    },
};
use windows_sys::{
    Win32::{
        Foundation::HWND,
        System::{LibraryLoader::GetProcAddress, Memory::*},
        UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP},
    },
    core::{GUID, w},
};

const TEXTURE: GUID = GUID::from_u128(0x6f15aaf2_d208_4e89_9ab4_489535d34f9c);
const DEVICE11: GUID = GUID::from_u128(0xdb6f6ddb_ac77_4e88_8253_819df9bbf140);
const DEVICE12: GUID = GUID::from_u128(0x189819f1_1db6_4b57_be54_1821339b85f7);
const OUTPUT6: GUID = GUID::from_u128(0x068346e8_aaec_4b84_add7_137f513f77a1);

const CORNER: &[u8] = include_bytes!("corner.bin");
/// The pixel shaders, in the order of `Kind`.
const PAINTS: [&[u8]; 4] =
    [include_bytes!("plain.bin"), include_bytes!("linear_.bin"), include_bytes!("bright.bin"), include_bytes!("hdr10.bin")];

type Present = unsafe extern "system" fn(Ptr, u32, u32) -> i32;
type LetGo = unsafe extern "system" fn(Ptr) -> u32;
type Present1 = unsafe extern "system" fn(Ptr, u32, u32, *const c_void) -> i32;

/// One entry in the table of methods, and what was there before.
struct Entry {
    place: usize,
    before: AtomicUsize,
    /// Something else replaced the entry after this did. It still calls this, so the entry is left
    /// alone, and calls are passed on.
    buried: AtomicBool,
}

impl Entry {
    const fn new(place: usize) -> Self {
        Self { place, before: AtomicUsize::new(0), buried: AtomicBool::new(false) }
    }

    fn set(&self, table: usize, ours: usize) -> Hr<()> {
        let at = (table + self.place * size_of::<usize>()) as *mut usize;
        // SAFETY: the table is part of dxgi.dll, which this never unloads.
        let now = unsafe { (*at.cast::<AtomicUsize>()).load(Acquire) };
        if now == ours || self.buried.load(Relaxed) && now != self.before.load(Relaxed) {
            return Ok(());
        }
        self.before.store(now, Release);
        self.buried.store(false, Relaxed);
        write(at, ours)
    }

    fn undo(&self, table: usize, ours: usize) {
        let at = (table + self.place * size_of::<usize>()) as *mut usize;
        let before = self.before.load(Acquire);
        if before == 0 {
            return;
        }
        if unsafe { (*at.cast::<AtomicUsize>()).load(Acquire) } == ours {
            let _ = write(at, before);
        } else if unsafe { (*at.cast::<AtomicUsize>()).load(Acquire) } != before {
            self.buried.store(true, Relaxed);
        }
    }
}

/// Changes one address in a table that is normally read-only.
fn write(at: *mut usize, value: usize) -> Hr<()> {
    unsafe {
        let mut old = 0;
        if VirtualProtect(at.cast(), size_of::<usize>(), PAGE_READWRITE, &mut old) == 0 {
            return Err(0x8007_0005_u32 as i32);
        }
        (*at.cast::<AtomicUsize>()).store(value, Release);
        VirtualProtect(at.cast(), size_of::<usize>(), old, &mut old);
        Ok(())
    }
}

static TABLE: AtomicUsize = AtomicUsize::new(0);
static ARMED: AtomicBool = AtomicBool::new(false);
static RELEASE: Entry = Entry::new(2);
static PRESENT: Entry = Entry::new(8);
static PRESENT1: Entry = Entry::new(22);
static HELD: Mutex<Option<Held>> = Mutex::new(None);
/// Whether `HELD` has something, readable without the lock.
static HOLDS: AtomicBool = AtomicBool::new(false);
/// The swap chain that `HELD` was made for.
static CHAIN: AtomicUsize = AtomicUsize::new(0);

fn entries() -> [(&'static Entry, usize); 3] {
    [
        (&RELEASE, release as *const () as usize),
        (&PRESENT, present as *const () as usize),
        (&PRESENT1, present1 as *const () as usize),
    ]
}

/// Replaces the functions that show a frame, if the game uses Direct3D 11.
pub fn arm() -> Hr<()> {
    if ARMED.load(Relaxed) || loaded(w!("d3d11.dll")).is_null() || loaded(w!("dxgi.dll")).is_null() {
        return Ok(());
    }
    if TABLE.load(Relaxed) == 0 {
        TABLE.store(find()?, Relaxed);
    }
    ARMED.store(true, Relaxed);
    entries().iter().try_for_each(|(e, ours)| e.set(TABLE.load(Relaxed), *ours))
}

/// Puts the functions back, once the game's thread has freed what `HELD` had.
pub fn rest() {
    if ARMED.load(Relaxed) && !HOLDS.load(Acquire) {
        entries().iter().for_each(|(e, ours)| e.undo(TABLE.load(Relaxed), *ours));
        ARMED.store(false, Relaxed);
    }
}

#[repr(C)]
#[derive(Default)]
struct Sample {
    count: u32,
    quality: u32,
}

#[repr(C)]
struct ChainDesc {
    size: [u32; 2],
    refresh: [u32; 2],
    format: [u32; 3],
    sample: Sample,
    usage: u32,
    buffers: u32,
    window: HWND,
    windowed: i32,
    effect: u32,
    flags: u32,
}

type Create = unsafe extern "system" fn(
    *const c_void, u32, *const c_void, u32, *const u32, u32, u32, *const ChainDesc, *mut Ptr, *mut Ptr, *mut u32, *mut Ptr,
) -> i32;

/// Makes a small swap chain in a hidden window, reads where the table is, and throws it away.
/// Windows' software renderer does it, so the graphics card is not bothered.
fn find() -> Hr<usize> {
    unsafe {
        let create = GetProcAddress(loaded(w!("d3d11.dll")), c"D3D11CreateDeviceAndSwapChain".as_ptr().cast());
        let Some(create) = create else { return Err(crate::com::NOTHING) };
        let create: Create = mem::transmute(create);
        let none = ptr::null_mut();
        let window = CreateWindowExW(0, w!("STATIC"), w!("Cal - PerfDiag"), WS_POPUP, 0, 0, 8, 8, none, none, none, ptr::null());
        let desc = ChainDesc {
            size: [8, 8], refresh: [0; 2], format: [28, 0, 0], sample: Sample { count: 1, quality: 0 }, usage: 0x20,
            buffers: 1, window, windowed: 1, effect: 0, flags: 0,
        };
        let mut found = Err(crate::com::NOTHING);
        for driver in [5, 1] {
            let (mut chain, mut device, mut context) = (Com::NONE, Com::NONE, Com::NONE);
            let made = create(
                ptr::null(), driver, ptr::null(), 0, ptr::null(), 0, 7, &desc, &mut chain.0, &mut device.0, ptr::null_mut(),
                &mut context.0,
            );
            found = check(made).map(|()| if chain.0.is_null() { 0 } else { table(chain.0) as usize });
            if found.is_ok_and(|t| t != 0) {
                break;
            }
        }
        DestroyWindow(window);
        found.and_then(|t| if t == 0 { Err(crate::com::NOTHING) } else { Ok(t) })
    }
}

unsafe extern "system" fn present(chain: Ptr, sync: u32, flags: u32) -> i32 {
    let inside = Inside::new();
    if inside.outer {
        frame(chain, flags);
    }
    unsafe { function::<Present>(PRESENT.before.load(Acquire))(chain, sync, flags) }
}

unsafe extern "system" fn present1(chain: Ptr, sync: u32, flags: u32, how: *const c_void) -> i32 {
    let inside = Inside::new();
    if inside.outer {
        frame(chain, flags);
    }
    unsafe { function::<Present1>(PRESENT1.before.load(Acquire))(chain, sync, flags, how) }
}

unsafe extern "system" fn release(chain: Ptr) -> u32 {
    let left = unsafe { function::<LetGo>(RELEASE.before.load(Acquire))(chain) };
    if left == 0 && CHAIN.load(Acquire) == chain as usize {
        // Another thread only has this for as long as it takes to draw.
        if let Ok(mut held) = HELD.lock() {
            CHAIN.store(0, Release);
            *held = None;
            HOLDS.store(false, Release);
        }
    }
    left
}

/// Runs before each frame is shown.
fn frame(chain: Ptr, flags: u32) {
    // Only a question about whether showing would work.
    const TEST: u32 = 1;
    if flags & TEST != 0 {
        return;
    }
    let Ok(mut held) = HELD.try_lock() else { return };
    if !crate::active() {
        if held.is_some() {
            *held = None;
            HOLDS.store(false, Release);
        }
        return;
    }
    let start = counter();
    let result = unsafe { draw(&mut held, chain) };
    HOLDS.store(held.is_some(), Release);
    match result {
        Ok(true) => drawn(11, start),
        Ok(false) => {}
        Err(code) => {
            *held = None;
            HOLDS.store(false, Release);
            fail(code);
        }
    }
}

/// How the back buffer keeps colours. The numbers are places in `PAINTS`.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Plain = 0,
    Linear = 1,
    Bright = 2,
    Hdr10 = 3,
}

const RGBA16F: u32 = 10;
const RGB10: u32 = 24;
const RGBA8: u32 = 28;
const BGRA8: u32 = 87;

/// What to draw as, and the format to look at the buffer with. `wide` says that the screen is in HDR mode.
fn kind(format: u32, wide: bool) -> (Kind, u32) {
    match format {
        // The same bytes without the conversion, so that the overlay blends the way Windows does it.
        29 => (Kind::Plain, RGBA8),
        91 => (Kind::Plain, BGRA8),
        RGBA16F => (if wide { Kind::Bright } else { Kind::Linear }, format),
        RGB10 if wide => (Kind::Hdr10, format),
        _ => (Kind::Plain, format),
    }
}

#[repr(C)]
#[derive(Default)]
struct TextureDesc {
    width: u32,
    height: u32,
    levels: u32,
    slices: u32,
    format: u32,
    sample: Sample,
    usage: u32,
    bind: u32,
    access: u32,
    other: u32,
}

/// Everything made on the game's device.
struct Held {
    device: Com,
    context: Com,
    /// Whether the device has hull and domain shaders, and more places to write to.
    modern: bool,
    corner: Com,
    paints: [Com; 4],
    blend: Com,
    raster: Com,
    depth: Com,
    texture: Com,
    view: Com,
    spot: Spot,
    /// The newest picture that was taken over.
    seen: u32,
    /// The back buffer's size and format when `wide` was looked up.
    asked: [u32; 3],
    wide: bool,
}

type MakeShader = unsafe extern "system" fn(Ptr, *const u8, usize, Ptr, *mut Ptr) -> i32;
type MakeState = unsafe extern "system" fn(Ptr, *const c_void, *mut Ptr) -> i32;
type MakeTexture = unsafe extern "system" fn(Ptr, *const TextureDesc, *const c_void, *mut Ptr) -> i32;
type MakeView = unsafe extern "system" fn(Ptr, Ptr, *const c_void, *mut Ptr) -> i32;

impl Held {
    unsafe fn new(device: Com) -> Hr<Held> {
        unsafe {
            let d = device.0;
            let mut context = Com::NONE;
            method::<unsafe extern "system" fn(Ptr, *mut Ptr)>(d, 40)(d, &mut context.0);
            if context.0.is_null() {
                return Err(crate::com::NOTHING);
            }
            let level = method::<unsafe extern "system" fn(Ptr) -> u32>(d, 37)(d);
            let shader = |place: usize, code: &[u8]| {
                Com::new(|out| method::<MakeShader>(d, place)(d, code.as_ptr(), code.len(), ptr::null_mut(), out))
            };
            let state = |place: usize, desc: &[u32]| Com::new(|out| method::<MakeState>(d, place)(d, desc.as_ptr().cast(), out));
            // On, as it is, over what is there: one, one minus alpha, add. The same for alpha, and all channels.
            let mut blend = [0; 66];
            blend[2..10].copy_from_slice(&[1, 2, 6, 1, 2, 6, 1, 15]);
            // Filled, both sides, cut off at the screen's depth.
            let raster = [3, 1, 0, 0, 0, 0, 1, 0, 0, 0];
            // Depth and stencil off. The rest only has to be valid.
            let depth = [0, 0, 8, 0, 0, 1, 1, 1, 8, 1, 1, 1, 8];
            Ok(Held {
                modern: level >= 0xb000,
                corner: shader(12, CORNER)?,
                paints: [shader(15, PAINTS[0])?, shader(15, PAINTS[1])?, shader(15, PAINTS[2])?, shader(15, PAINTS[3])?],
                blend: state(20, &blend)?,
                depth: state(21, &depth)?,
                raster: state(22, &raster)?,
                texture: Com::NONE,
                view: Com::NONE,
                spot: Spot::NONE,
                seen: 0,
                asked: [0; 3],
                wide: false,
                context,
                device,
            })
        }
    }

    /// Takes over a new picture, if there is one and nobody is busy with it.
    unsafe fn update(&mut self) -> Hr<()> {
        let mut seen = self.seen;
        let Some(shown) = fresh(&mut seen) else { return Ok(()) };
        let (new, d, c) = (shown.spot, self.device.0, self.context.0);
        if shared::pixels(new.w, new.h) != Some(shown.px.len()) {
            return Ok(());
        }
        unsafe {
            if (new.w, new.h) != (self.spot.w, self.spot.h) {
                let desc = TextureDesc {
                    width: new.w, height: new.h, levels: 1, slices: 1, format: BGRA8, sample: Sample { count: 1, quality: 0 },
                    bind: 8, ..Default::default()
                };
                self.spot = Spot::NONE;
                self.view = Com::NONE;
                self.texture = Com::new(|out| method::<MakeTexture>(d, 5)(d, &desc, ptr::null(), out))?;
                self.view = Com::new(|out| method::<MakeView>(d, 7)(d, self.texture.0, ptr::null(), out))?;
            }
            type Update = unsafe extern "system" fn(Ptr, Ptr, u32, *const c_void, *const u32, u32, u32);
            method::<Update>(c, 48)(c, self.texture.0, 0, ptr::null(), shown.px.as_ptr(), new.w * 4, 0);
        }
        (self.spot, self.seen) = (new, seen);
        Ok(())
    }
}

/// Whether the screen that the game is on is in HDR mode.
unsafe fn wide(chain: Ptr) -> bool {
    unsafe {
        let output = Com::new(|out| method::<unsafe extern "system" fn(Ptr, *mut Ptr) -> i32>(chain, 15)(chain, out));
        let Ok(output) = output.and_then(|o| Com::query(o.0, &OUTPUT6)) else { return false };
        let mut desc = [0u32; 40];
        let told = method::<unsafe extern "system" fn(Ptr, *mut u32) -> i32>(output.0, 27)(output.0, desc.as_mut_ptr());
        // Name, place, whether it is in use, rotation, handle and bits come first.
        const COLOURS: usize = 25;
        const HDR10: u32 = 12;
        told >= 0 && desc[COLOURS] == HDR10
    }
}

/// Draws the overlay on the next frame. Gives false when this is not a frame to draw on.
unsafe fn draw(held: &mut Option<Held>, chain: Ptr) -> Hr<bool> {
    unsafe {
        let get: unsafe extern "system" fn(Ptr, *const GUID, *mut Ptr) -> i32 = method(chain, 7);
        let Ok(device) = Com::new(|out| get(chain, &DEVICE11, out)) else {
            foreign(if Com::new(|out| get(chain, &DEVICE12, out)).is_ok() { 12 } else { 10 });
            return Ok(false);
        };
        let get: unsafe extern "system" fn(Ptr, u32, *const GUID, *mut Ptr) -> i32 = method(chain, 9);
        let buffer = Com::new(|out| get(chain, 0, &TEXTURE, out))?;
        let mut desc = TextureDesc::default();
        method::<unsafe extern "system" fn(Ptr, *mut TextureDesc)>(buffer.0, 10)(buffer.0, &mut desc);
        // Too small to be the game's picture.
        if desc.width < 320 || desc.height < 200 {
            return Ok(false);
        }
        if held.as_ref().is_none_or(|h| h.device.0 != device.0) {
            *held = None;
            *held = Some(Held::new(device)?);
        }
        CHAIN.store(chain as usize, Release);
        let Some(h) = held else { return Ok(false) };
        let asked = [desc.width, desc.height, desc.format];
        if h.asked != asked {
            // Asking takes a moment, so only after a change.
            h.wide = matches!(desc.format, RGBA16F | RGB10) && wide(chain);
            h.asked = asked;
        }

        let (d, c) = (h.device.0, h.context.0);
        let (mut paint, format) = kind(desc.format, h.wide);
        let make: MakeView = method(d, 9);
        let target = |format: u32| {
            let view = [format, if desc.sample.count > 1 { 6 } else { 4 }, 0, 0, 0];
            Com::new(|out| make(d, buffer.0, view.as_ptr().cast(), out))
        };
        let target = match target(format) {
            Err(_) if format != desc.format => {
                paint = Kind::Linear;
                target(desc.format)
            }
            made => made,
        }?;

        let old = State::save(c, h.modern);
        method::<unsafe extern "system" fn(Ptr, Ptr, i32)>(c, 30)(c, ptr::null_mut(), 0);
        let updated = h.update();
        if updated.is_ok() && h.spot.w > 0 {
            let (x, y) = h.spot.corner(desc.width, desc.height);
            let port = [x as f32, y as f32, h.spot.w as f32, h.spot.h as f32, 0.0, 1.0];
            let none = ptr::null_mut();
            method::<SetPort>(c, 44)(c, 1, port.as_ptr());
            method::<Set>(c, 43)(c, h.raster.0);
            method::<Set>(c, 17)(c, none);
            method::<SetNumber>(c, 24)(c, 5);
            method::<SetShader>(c, 11)(c, h.corner.0, ptr::null(), 0);
            method::<SetShader>(c, 23)(c, none, ptr::null(), 0);
            if h.modern {
                method::<SetShader>(c, 60)(c, none, ptr::null(), 0);
                method::<SetShader>(c, 64)(c, none, ptr::null(), 0);
            }
            let shader = h.paints.get(paint as usize).map_or(none, |p| p.0);
            method::<SetShader>(c, 9)(c, shader, ptr::null(), 0);
            method::<SetTargets>(c, 33)(c, 1, &target.0, none);
            method::<SetViews>(c, 8)(c, 0, 1, &h.view.0);
            method::<SetBlend>(c, 35)(c, h.blend.0, ptr::null(), u32::MAX);
            method::<SetDepth>(c, 36)(c, h.depth.0, 0);
            method::<unsafe extern "system" fn(Ptr, u32, u32)>(c, 13)(c, 4, 0);
        }
        old.restore(c, h.modern);
        updated.map(|()| h.spot.w > 0)
    }
}

type Set = unsafe extern "system" fn(Ptr, Ptr);
type SetNumber = unsafe extern "system" fn(Ptr, u32);
type SetPort = unsafe extern "system" fn(Ptr, u32, *const f32);
type SetShader = unsafe extern "system" fn(Ptr, Ptr, *const Ptr, u32);
type SetTargets = unsafe extern "system" fn(Ptr, u32, *const Ptr, Ptr);
type SetViews = unsafe extern "system" fn(Ptr, u32, u32, *const Ptr);
type SetBlend = unsafe extern "system" fn(Ptr, Ptr, *const f32, u32);
type SetDepth = unsafe extern "system" fn(Ptr, Ptr, u32);
type Get = unsafe extern "system" fn(Ptr, *mut Ptr);
type GetShader = unsafe extern "system" fn(Ptr, *mut Ptr, *mut Ptr, *mut u32);

/// The most parts a shader can be put together from.
const PARTS: usize = 256;
const TARGETS: usize = 8;

/// A shader as the game set it, with the parts it was put together from.
struct Shader {
    get: usize,
    set: usize,
    shader: Com,
    parts: [Com; PARTS],
    count: u32,
}

impl Shader {
    unsafe fn save(c: Ptr, get: usize, set: usize) -> Self {
        let mut s = Shader { get, set, shader: Com::NONE, parts: [const { Com::NONE }; PARTS], count: PARTS as u32 };
        unsafe { method::<GetShader>(c, s.get)(c, &mut s.shader.0, s.parts.as_mut_ptr().cast(), &mut s.count) };
        s
    }
    unsafe fn restore(&self, c: Ptr) {
        let parts = if self.count == 0 { ptr::null() } else { self.parts.as_ptr().cast() };
        unsafe { method::<SetShader>(c, self.set)(c, self.shader.0, parts, self.count) };
    }
}

/// What the game had set, for everything that `draw` changes.
struct State {
    layout: Com,
    shape: u32,
    vertex: Shader,
    pixel: Shader,
    geometry: Shader,
    hull: Option<Shader>,
    domain: Option<Shader>,
    view: Com,
    raster: Com,
    ports: [f32; 16 * 6],
    port_count: u32,
    targets: [Com; TARGETS],
    depth_view: Com,
    /// Places that shaders write to directly, after the targets.
    writes: [Com; TARGETS],
    blend: Com,
    factor: [f32; 4],
    mask: u32,
    depth: Com,
    stencil: u32,
    only_if: Com,
    if_not: i32,
}

type GetWrites = unsafe extern "system" fn(Ptr, u32, *mut Ptr, *mut Ptr, u32, u32, *mut Ptr);
type SetWrites = unsafe extern "system" fn(Ptr, u32, *const Ptr, Ptr, u32, u32, *const Ptr, *const u32);

/// How many targets are in use, counting from the first.
fn used(list: &[Com; TARGETS]) -> u32 {
    list.iter().rposition(|c| !c.0.is_null()).map_or(0, |i| i as u32 + 1)
}

impl State {
    unsafe fn save(c: Ptr, modern: bool) -> Self {
        unsafe {
            let mut s = State {
                layout: Com::NONE,
                shape: 0,
                vertex: Shader::save(c, 76, 11),
                pixel: Shader::save(c, 74, 9),
                geometry: Shader::save(c, 82, 23),
                hull: modern.then(|| Shader::save(c, 98, 60)),
                domain: modern.then(|| Shader::save(c, 102, 64)),
                view: Com::NONE,
                raster: Com::NONE,
                ports: [0.0; 16 * 6],
                port_count: 16,
                targets: [const { Com::NONE }; TARGETS],
                depth_view: Com::NONE,
                writes: [const { Com::NONE }; TARGETS],
                blend: Com::NONE,
                factor: [0.0; 4],
                mask: 0,
                depth: Com::NONE,
                stencil: 0,
                only_if: Com::NONE,
                if_not: 0,
            };
            method::<Get>(c, 78)(c, &mut s.layout.0);
            method::<unsafe extern "system" fn(Ptr, *mut u32)>(c, 83)(c, &mut s.shape);
            method::<unsafe extern "system" fn(Ptr, u32, u32, *mut Ptr)>(c, 73)(c, 0, 1, &mut s.view.0);
            method::<Get>(c, 94)(c, &mut s.raster.0);
            method::<unsafe extern "system" fn(Ptr, *mut u32, *mut f32)>(c, 95)(c, &mut s.port_count, s.ports.as_mut_ptr());
            method::<unsafe extern "system" fn(Ptr, u32, *mut Ptr, *mut Ptr)>(c, 89)(
                c, TARGETS as u32, s.targets.as_mut_ptr().cast(), &mut s.depth_view.0,
            );
            let first = used(&s.targets);
            if modern && first < TARGETS as u32 {
                method::<GetWrites>(c, 90)(
                    c, 0, ptr::null_mut(), ptr::null_mut(), first, TARGETS as u32 - first, s.writes.as_mut_ptr().cast(),
                );
            }
            method::<unsafe extern "system" fn(Ptr, *mut Ptr, *mut f32, *mut u32)>(c, 91)(
                c, &mut s.blend.0, s.factor.as_mut_ptr(), &mut s.mask,
            );
            method::<unsafe extern "system" fn(Ptr, *mut Ptr, *mut u32)>(c, 92)(c, &mut s.depth.0, &mut s.stencil);
            method::<unsafe extern "system" fn(Ptr, *mut Ptr, *mut i32)>(c, 86)(c, &mut s.only_if.0, &mut s.if_not);
            s
        }
    }

    unsafe fn restore(&self, c: Ptr, modern: bool) {
        unsafe {
            method::<Set>(c, 17)(c, self.layout.0);
            method::<SetNumber>(c, 24)(c, self.shape);
            let shaders = [Some(&self.vertex), Some(&self.pixel), Some(&self.geometry), self.hull.as_ref(), self.domain.as_ref()];
            shaders.iter().flatten().for_each(|s| s.restore(c));
            method::<Set>(c, 43)(c, self.raster.0);
            method::<SetPort>(c, 44)(c, self.port_count, self.ports.as_ptr());
            // The targets go first, or the game's view of the back buffer could not be set again.
            let (first, targets) = (used(&self.targets), self.targets.as_ptr().cast());
            if modern && used(&self.writes) > 0 {
                let (writes, keep) = (self.writes.as_ptr().cast(), [u32::MAX; TARGETS]);
                method::<SetWrites>(c, 34)(
                    c, first, targets, self.depth_view.0, first, TARGETS as u32 - first, writes, keep.as_ptr(),
                );
            } else {
                method::<SetTargets>(c, 33)(c, TARGETS as u32, targets, self.depth_view.0);
            }
            method::<SetViews>(c, 8)(c, 0, 1, &self.view.0);
            method::<SetBlend>(c, 35)(c, self.blend.0, self.factor.as_ptr(), self.mask);
            method::<SetDepth>(c, 36)(c, self.depth.0, self.stencil);
            method::<unsafe extern "system" fn(Ptr, Ptr, i32)>(c, 30)(c, self.only_if.0, self.if_not);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;

    #[test]
    fn back_buffers_are_drawn_on_in_their_own_way() {
        for (format, wide, want) in [
            (RGBA8, false, (Kind::Plain, RGBA8)),
            (29, false, (Kind::Plain, RGBA8)),
            (91, true, (Kind::Plain, BGRA8)),
            (RGB10, false, (Kind::Plain, RGB10)),
            (RGB10, true, (Kind::Hdr10, RGB10)),
            (RGBA16F, false, (Kind::Linear, RGBA16F)),
            (RGBA16F, true, (Kind::Bright, RGBA16F)),
        ] {
            assert!(kind(format, wide) == want, "{format} {wide}");
        }
    }

    type Compile = unsafe extern "system" fn(
        *const u8, usize, *const u8, *const c_void, *const c_void, *const u8, *const u8, u32, u32, *mut Ptr, *mut Ptr,
    ) -> i32;

    fn bytes(blob: &Com) -> Vec<u8> {
        unsafe {
            let at = method::<unsafe extern "system" fn(Ptr) -> *const u8>(blob.0, 3)(blob.0);
            std::slice::from_raw_parts(at, method::<unsafe extern "system" fn(Ptr) -> usize>(blob.0, 4)(blob.0)).to_vec()
        }
    }

    /// Compiles the shaders again. They are kept as files because the compiler is not on every PC.
    #[test]
    #[ignore]
    fn shaders() {
        let source = include_bytes!("picture.hlsl");
        for name in ["corner", "plain", "linear_", "bright", "hdr10"] {
            unsafe {
                let dll = LoadLibraryW(w!("d3dcompiler_47.dll"));
                let compile: Compile = mem::transmute(GetProcAddress(dll, c"D3DCompile".as_ptr().cast()).unwrap());
                let strip: unsafe extern "system" fn(*const u8, usize, u32, *mut Ptr) -> i32 =
                    mem::transmute(GetProcAddress(dll, c"D3DStripShader".as_ptr().cast()).unwrap());
                let (entry, model) = (format!("{name}\0"), if name == "corner" { "vs_4_0\0" } else { "ps_4_0\0" });
                let (mut code, mut wrong) = (Com::NONE, Com::NONE);
                let made = compile(
                    source.as_ptr(), source.len(), ptr::null(), ptr::null(), ptr::null(), entry.as_ptr(), model.as_ptr(), 1 << 15,
                    0, &mut code.0, &mut wrong.0,
                );
                assert!(made >= 0, "{}", String::from_utf8_lossy(&bytes(&wrong)));
                let full = bytes(&code);
                let small = Com::new(|out| strip(full.as_ptr(), full.len(), 1 | 2 | 4 | 8, out)).unwrap();
                std::fs::write(format!("{}/src/{name}.bin", env!("CARGO_MANIFEST_DIR")), bytes(&small)).unwrap();
            }
        }
    }
}
