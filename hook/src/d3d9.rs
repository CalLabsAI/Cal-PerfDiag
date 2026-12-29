// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Direct3D 9. Here every device has a table of methods of its own, so the game's device has to be
//! found first. Its address is not to be had from anywhere, but `Present` is the same function for
//! every device. So its first bytes are replaced with a jump for as long as it takes the game to
//! show one frame. That call brings the device, the bytes go back, and from then on only entries in
//! that device's table are changed.
//!
//! `BeginStateBlock` makes Direct3D write that whole table again, so it is changed again right after.
//!
//! A device cannot be reset, and in exclusive mode not even replaced, while something made on it is
//! still around. So everything made here is freed before a `Reset`, and also as soon as nothing
//! else holds on to the device.
use crate::{
    Inside, Lock, Spot,
    com::{Com, Hr, NOTHING, Ptr, check, function, method, table},
    counter, drawn, fail, fresh, loaded, shared,
};
use core::{
    ffi::c_void,
    mem, ptr,
    sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::*},
};
use windows_sys::{
    Win32::{
        Foundation::HWND,
        System::{Diagnostics::Debug::FlushInstructionCache, LibraryLoader::GetProcAddress, Memory::*, Threading::{GetCurrentProcess, IsProcessorFeaturePresent, PF_COMPARE_EXCHANGE128}},
        UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP},
    },
    core::{GUID, w},
};

const DEVICE_EX: GUID = GUID::from_u128(0xb18b10ce_2649_405a_870f_95f777d4313a);

type Present = unsafe extern "system" fn(Ptr, Ptr, Ptr, HWND, Ptr) -> i32;
/// Also the type of a swap chain's own `Present`.
type PresentEx = unsafe extern "system" fn(Ptr, Ptr, Ptr, HWND, Ptr, u32) -> i32;
type Reset = unsafe extern "system" fn(Ptr, Ptr) -> i32;
type ResetEx = unsafe extern "system" fn(Ptr, Ptr, Ptr) -> i32;
type Begin = unsafe extern "system" fn(Ptr) -> i32;
type Release = unsafe extern "system" fn(Ptr) -> u32;

/// Places in a device's table: `Release`, `Reset`, `Present`, `BeginStateBlock`, `PresentEx` and `ResetEx`.
const PLACES: [usize; COUNT] = [2, 16, 17, 60, 121, 132];
const COUNT: usize = 6;
/// The last ones are only there on devices of the newer kind.
const NEWER: usize = 4;
const RELEASE: usize = 0;
const RESET: usize = 1;
const PRESENT: usize = 2;
const BEGIN: usize = 3;
const PRESENT_EX: usize = 4;
const RESET_EX: usize = 5;

fn ours() -> [usize; COUNT] {
    [
        release as *const () as usize, reset as *const () as usize, present as *const () as usize,
        begin as *const () as usize, present_ex as *const () as usize, reset_ex as *const () as usize,
    ]
}

/// The game's device, and what its table had before.
struct Known {
    device: AtomicUsize,
    before: [AtomicUsize; COUNT],
}

/// A game normally has one device, but may make a new one before it lets go of the old one.
static KNOWN: [Known; 4] = [const { Known { device: AtomicUsize::new(0), before: [const { AtomicUsize::new(0) }; COUNT] } }; 4];
/// Windows' own functions, for the rare call by a device that is no longer known.
static GENUINE: [AtomicUsize; COUNT] = [const { AtomicUsize::new(0) }; COUNT];

fn known(device: Ptr) -> Option<&'static Known> {
    KNOWN.iter().find(|k| k.device.load(Acquire) == device as usize)
}

/// The function that was in this place of the device's table before.
unsafe fn before<T: Copy>(device: Ptr, which: usize) -> T {
    let read = |list: &[AtomicUsize; COUNT]| list.get(which).map(|a| a.load(Acquire)).filter(|a| *a != 0);
    let address = known(device).and_then(|k| read(&k.before)).or_else(|| read(&GENUINE));
    unsafe { function(address.unwrap_or(0)) }
}

fn write(at: *mut usize, value: usize) {
    unsafe {
        let mut old = 0;
        if VirtualProtect(at.cast(), size_of::<usize>(), PAGE_READWRITE, &mut old) != 0 {
            (*at.cast::<AtomicUsize>()).store(value, Release);
            VirtualProtect(at.cast(), size_of::<usize>(), old, &mut old);
        }
    }
}

/// Changes the table of the game's device. Runs on the thread that shows its frames.
unsafe fn adopt(device: Ptr) {
    unsafe {
        let count = if Com::query(device, &DEVICE_EX).is_ok() { PLACES.len() } else { NEWER };
        let Some(k) = known(device).or_else(|| KNOWN.iter().find(|k| k.device.load(Relaxed) == 0)) else { return };
        for ((&place, ours), before) in PLACES.iter().zip(ours()).zip(&k.before).take(count) {
            let at = table(device).add(place);
            let (now, old) = (*at, before.load(Acquire));
            // Another overlay that came after this one still calls it, so it must not be called back.
            if now == ours || old != 0 && now != old {
                continue;
            }
            before.store(now, Release);
            k.device.store(device as usize, Release);
            write(at, ours);
        }
    }
}

/// Puts back the table of a device that is still there.
unsafe fn abandon(device: Ptr) {
    let Some(k) = known(device) else { return };
    let mut buried = false;
    for ((&place, ours), before) in PLACES.iter().zip(ours()).zip(&k.before) {
        let old = before.load(Acquire);
        if old == 0 {
            continue;
        }
        unsafe {
            let at = table(device).add(place);
            if *at == ours {
                write(at, old);
            } else if *at != old {
                // Another overlay came after this one and still calls it.
                buried = true;
            }
        }
    }
    if !buried {
        k.before.iter().for_each(|b| b.store(0, Relaxed));
        k.device.store(0, Release);
    }
}

/// The first bytes of a function, while they are replaced with a jump.
struct Trap {
    /// Zero while the bytes are Windows' own.
    at: AtomicUsize,
    bytes: Lock<u128>,
}

impl Trap {
    const NONE: Trap = Trap { at: AtomicUsize::new(0), bytes: Lock::new(0) };

    fn set(&'static self, at: usize, to: usize) -> Hr<()> {
        let mut bytes = self.bytes.lock();
        if self.at.load(Acquire) != 0 {
            return Ok(());
        }
        // SAFETY: Windows' functions start on 16 bytes, which `swap` checks.
        let old = unsafe { ptr::read_volatile(at as *const u128) };
        // jmp [rip + 0], followed by the address. The last two bytes stay as they are.
        let jump = 0x25ff | (to as u128) << 48 | old >> 112 << 112;
        *bytes = old;
        self.at.store(at, Release);
        let done = swap(at, old, jump);
        if done.is_err() {
            self.at.store(0, Release);
        }
        done
    }

    fn clear(&'static self, to: usize) {
        if self.at.load(Acquire) == 0 {
            return;
        }
        let bytes = self.bytes.lock();
        let at = self.at.swap(0, AcqRel);
        if at != 0 {
            let _ = swap(at, 0x25ff | (to as u128) << 48 | *bytes >> 112 << 112, *bytes);
        }
    }
}

/// Changes 16 bytes of code in one step, if they still are what they should be. In one step, so
/// that a thread that gets there meanwhile runs either the old code or the new.
fn swap(at: usize, from: u128, to: u128) -> Hr<()> {
    const REFUSED: i32 = 0x8007_0005_u32 as i32;
    if at % 16 != 0 || unsafe { IsProcessorFeaturePresent(PF_COMPARE_EXCHANGE128) } == 0 {
        return Err(REFUSED);
    }
    unsafe {
        let mut old = 0;
        if VirtualProtect(at as *const c_void, 16, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return Err(REFUSED);
        }
        let was = exchange(at as *mut u128, from, to);
        VirtualProtect(at as *const c_void, 16, old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), at as *const c_void, 16);
        if was == from { Ok(()) } else { Err(REFUSED) }
    }
}

#[target_feature(enable = "cmpxchg16b")]
unsafe fn exchange(at: *mut u128, from: u128, to: u128) -> u128 {
    unsafe { core::arch::x86_64::cmpxchg16b(at, from, to, SeqCst, SeqCst) }
}

static TRAPS: [Trap; 2] = [Trap::NONE; 2];
/// The table that all swap chains share, unlike devices.
static CHAIN: AtomicUsize = AtomicUsize::new(0);
static CHAIN_PRESENT: AtomicUsize = AtomicUsize::new(0);
static TRIED: AtomicBool = AtomicBool::new(false);

fn catchers() -> [(&'static Trap, usize, usize); 2] {
    let genuine = |i: usize| GENUINE.get(i).map_or(0, |g| g.load(Relaxed));
    let [a, b] = &TRAPS;
    [(a, genuine(PRESENT), catch as *const () as usize), (b, genuine(PRESENT_EX), catch_ex as *const () as usize)]
}

/// Makes sure that the game's device is found. `lost` says that no frame came by for a while, and
/// `never` that none ever did.
pub fn arm(lost: bool, never: bool) -> Hr<()> {
    if loaded(w!("d3d9.dll")).is_null() || !lost && KNOWN.iter().any(|k| k.device.load(Relaxed) != 0) {
        return Ok(());
    }
    let genuine = |i: usize| GENUINE.get(i).map_or(0, |g| g.load(Relaxed));
    if genuine(PRESENT) == 0 {
        find(false)?;
    }
    for (trap, at, to) in catchers() {
        if at != 0 {
            trap.set(at, to)?;
        }
    }
    // Some games show frames through the swap chain. Finding its table takes a real device, which
    // could get in the way of a game that has the whole screen. So this is the last thing to try, and
    // is never done during a loading screen of a game where the overlay worked.
    if never && !TRIED.swap(true, Relaxed) {
        let _ = find(true);
    }
    let chain = CHAIN.load(Relaxed);
    if chain != 0 {
        let at = (chain + 3 * size_of::<usize>()) as *mut usize;
        let ours = chain_present as *const () as usize;
        if unsafe { *at } != ours && CHAIN_PRESENT.load(Relaxed) == 0 {
            CHAIN_PRESENT.store(unsafe { *at }, Release);
            write(at, ours);
        }
    }
    Ok(())
}

/// Puts back the code of `Present`.
pub fn disarm() {
    catchers().iter().for_each(|(trap, _, to)| trap.clear(*to));
}

/// Puts back what can be put back from here. The device's own table waits for its next frame.
pub fn rest() {
    disarm();
    let (chain, before) = (CHAIN.load(Relaxed), CHAIN_PRESENT.load(Acquire));
    if chain != 0 && before != 0 && !HOLDS.load(Acquire) {
        let at = (chain + 3 * size_of::<usize>()) as *mut usize;
        if unsafe { *at } == chain_present as *const () as usize {
            write(at, before);
            CHAIN_PRESENT.store(0, Release);
        }
    }
}

#[repr(C)]
struct Params {
    size: [u32; 2],
    format: u32,
    buffers: u32,
    samples: [u32; 2],
    effect: u32,
    window: HWND,
    windowed: i32,
    rest: [u32; 5],
}

/// Makes a small device in a hidden window, and reads where Windows' functions are. The kind that
/// draws nothing is enough for the device's own functions, but it has no swap chain.
fn find(chain: bool) -> Hr<()> {
    unsafe {
        let start = GetProcAddress(loaded(w!("d3d9.dll")), c"Direct3DCreate9Ex".as_ptr().cast());
        let Some(start) = start else { return Err(NOTHING) };
        let start: unsafe extern "system" fn(u32, *mut Ptr) -> i32 = mem::transmute(start);
        let main = Com::new(|out| start(32, out))?;
        let none = ptr::null_mut();
        let window = CreateWindowExW(0, w!("STATIC"), w!("Cal - PerfDiag"), WS_POPUP, 0, 0, 8, 8, none, none, none, ptr::null());
        let mut params =
            Params { size: [8, 8], format: 0, buffers: 1, samples: [0; 2], effect: 1, window, windowed: 1, rest: [0; 5] };
        type Make = unsafe extern "system" fn(Ptr, u32, u32, HWND, u32, *mut Params, *const c_void, *mut Ptr) -> i32;
        const REAL: u32 = 1;
        const DRAWS_NOTHING: u32 = 4;
        // Work on the CPU, from several threads, and leave the game's floating point settings and window alone.
        const HOW: u32 = 0x20 | 0x4 | 0x2 | 0x800;
        let kind = if chain { REAL } else { DRAWS_NOTHING };
        let device = Com::new(|out| method::<Make>(main.0, 20)(main.0, 0, kind, window, HOW, &mut params, ptr::null(), out));
        let result = device.and_then(|device| {
            for (to, place) in GENUINE.iter().zip(PLACES) {
                to.store(*table(device.0).add(place), Release);
            }
            if chain {
                type GetChain = unsafe extern "system" fn(Ptr, u32, *mut Ptr) -> i32;
                let chain = Com::new(|out| method::<GetChain>(device.0, 14)(device.0, 0, out))?;
                CHAIN.store(table(chain.0) as usize, Release);
            }
            Ok(())
        });
        DestroyWindow(window);
        result
    }
}

/// Takes the first call after `arm`. If this thread is already inside, the device was known after all.
unsafe fn caught(device: Ptr) {
    disarm();
    if Inside::new().outer && crate::active() {
        unsafe { adopt(device) };
    }
}

unsafe extern "system" fn catch(device: Ptr, a: Ptr, b: Ptr, window: HWND, c: Ptr) -> i32 {
    unsafe {
        caught(device);
        let inside = Inside::new();
        if inside.outer {
            frame(device, device, 18);
        }
        before::<Present>(device, PRESENT)(device, a, b, window, c)
    }
}

unsafe extern "system" fn catch_ex(device: Ptr, a: Ptr, b: Ptr, window: HWND, c: Ptr, flags: u32) -> i32 {
    unsafe {
        caught(device);
        let inside = Inside::new();
        if inside.outer {
            frame(device, device, 18);
        }
        before::<PresentEx>(device, PRESENT_EX)(device, a, b, window, c, flags)
    }
}

unsafe extern "system" fn present(device: Ptr, a: Ptr, b: Ptr, window: HWND, c: Ptr) -> i32 {
    let inside = Inside::new();
    unsafe {
        // Looked up first, because resting puts the table back.
        let go: Present = before(device, PRESENT);
        if inside.outer {
            frame(device, device, 18);
        }
        go(device, a, b, window, c)
    }
}

unsafe extern "system" fn present_ex(device: Ptr, a: Ptr, b: Ptr, window: HWND, c: Ptr, flags: u32) -> i32 {
    let inside = Inside::new();
    unsafe {
        let go: PresentEx = before(device, PRESENT_EX);
        if inside.outer {
            frame(device, device, 18);
        }
        go(device, a, b, window, c, flags)
    }
}

unsafe extern "system" fn chain_present(chain: Ptr, a: Ptr, b: Ptr, window: HWND, c: Ptr, flags: u32) -> i32 {
    let inside = Inside::new();
    unsafe {
        let go: PresentEx = function(CHAIN_PRESENT.load(Acquire));
        if inside.outer {
            let get: unsafe extern "system" fn(Ptr, *mut Ptr) -> i32 = method(chain, 8);
            if let Ok(device) = Com::new(|out| get(chain, out)) {
                if known(device.0).is_none() && crate::active() {
                    adopt(device.0);
                }
                frame(device.0, chain, 5);
            }
        }
        go(chain, a, b, window, c, flags)
    }
}

unsafe extern "system" fn begin(device: Ptr) -> i32 {
    unsafe {
        let result = before::<Begin>(device, BEGIN)(device);
        if known(device).is_some() {
            adopt(device);
        }
        result
    }
}

unsafe extern "system" fn reset(device: Ptr, params: Ptr) -> i32 {
    let _inside = Inside::new();
    unsafe {
        let go: Reset = before(device, RESET);
        let_go(device);
        go(device, params)
    }
}

unsafe extern "system" fn reset_ex(device: Ptr, params: Ptr, mode: Ptr) -> i32 {
    let _inside = Inside::new();
    unsafe {
        let go: ResetEx = before(device, RESET_EX);
        let_go(device);
        go(device, params, mode)
    }
}

/// The device lives as long as something counts on it, and what was made here counts too.
unsafe extern "system" fn release(device: Ptr) -> u32 {
    let inside = Inside::new();
    unsafe {
        let go: Release = before(device, RELEASE);
        let left = go(device);
        let last = inside.outer && HOLDER.load(Acquire) == device as usize && left == COUNTS.load(Acquire);
        if left > 0 && !last {
            return left;
        }
        // Forgotten first, because its table is gone once it is.
        if let Some(k) = known(device) {
            k.before.iter().for_each(|b| b.store(0, Relaxed));
            k.device.store(0, Release);
        }
        if last {
            let_go(device);
        }
        0
    }
}

static HELD: Lock<Option<Held>> = Lock::new(None);
static HOLDS: AtomicBool = AtomicBool::new(false);
/// The device that `HELD` belongs to, and how much of its count comes from there.
static HOLDER: AtomicUsize = AtomicUsize::new(0);
static COUNTS: AtomicU32 = AtomicU32::new(0);

/// Frees everything that was made on this device.
fn let_go(device: Ptr) {
    if HOLDER.load(Acquire) == device as usize {
        // Another thread only has this for as long as it takes to draw.
        let mut held = HELD.lock();
        HOLDER.store(0, Release);
        COUNTS.store(0, Release);
        *held = None;
        HOLDS.store(false, Release);
    }
}

/// Runs before each frame is shown. `from` gives the back buffer, by the method at `place`.
unsafe fn frame(device: Ptr, from: Ptr, place: usize) {
    if !crate::active() {
        let_go(device);
        unsafe { abandon(device) };
        return;
    }
    let holder = HOLDER.load(Acquire);
    if holder != 0 && holder != device as usize {
        let_go(holder as Ptr);
    }
    let start = counter();
    let result = match HELD.try_lock() {
        Some(mut held) => unsafe {
            let result = draw(&mut held, device, from, place);
            HOLDS.store(held.is_some(), Release);
            result
        },
        None => return,
    };
    match result {
        Ok(true) => drawn(9, start),
        Ok(false) => {}
        Err(code) => {
            let_go(device);
            fail(code);
        }
    }
}

/// Everything made on the game's device.
struct Held {
    /// Keeps the settings that `draw` changes.
    block: Com,
    texture: Com,
    spot: Spot,
    seen: u32,
}

type SetTwo = unsafe extern "system" fn(Ptr, u32, u32) -> i32;
type SetThree = unsafe extern "system" fn(Ptr, u32, u32, u32) -> i32;
type SetArea = unsafe extern "system" fn(Ptr, *const [u32; 6]) -> i32;
type SetOne = unsafe extern "system" fn(Ptr, Ptr) -> i32;
type GetOne = unsafe extern "system" fn(Ptr, *mut Ptr) -> i32;
type SetAt = unsafe extern "system" fn(Ptr, u32, Ptr) -> i32;
type GetAt = unsafe extern "system" fn(Ptr, u32, *mut Ptr) -> i32;
type Plain = unsafe extern "system" fn(Ptr) -> i32;

/// Sets everything that decides how the picture is drawn, apart from objects.
unsafe fn settings(d: Ptr, width: u32, height: u32) -> Hr<()> {
    // By Direct3D's own numbers. Off: depth, alpha test, fog, highlights, stencil, lighting, vertex
    // blending, clip planes, scissors, sRGB and its own alpha blending. On: blending with one and one
    // minus alpha. Solid, both sides, all channels and samples.
    const STATES: [(u32, u32); 27] = [
        (7, 0), (8, 3), (9, 2), (14, 0), (15, 0), (16, 1), (19, 2), (20, 6), (22, 1), (27, 1), (28, 0), (29, 0), (52, 0),
        (128, 0), (136, 1), (137, 0), (151, 0), (152, 0), (161, 1), (162, u32::MAX), (167, 0), (168, 15), (171, 1), (174, 0),
        (176, 0), (194, 0), (206, 0),
    ];
    // The colour and alpha of the texture as they are, and nothing after that.
    const STAGES: [(u32, u32, u32); 8] =
        [(0, 1, 2), (0, 2, 2), (0, 4, 2), (0, 5, 2), (0, 11, 0), (0, 24, 0), (1, 1, 1), (1, 4, 1)];
    // No repeating, the nearest dot, no smaller copies, no sRGB.
    const SAMPLING: [(u32, u32); 8] = [(1, 3), (2, 3), (5, 1), (6, 1), (7, 0), (8, 0), (9, 0), (11, 0)];
    unsafe {
        let (state, stage, sampler): (SetTwo, SetThree, SetThree) = (method(d, 57), method(d, 67), method(d, 69));
        STATES.iter().try_for_each(|s| check(state(d, s.0, s.1)))?;
        STAGES.iter().try_for_each(|s| check(stage(d, s.0, s.1, s.2)))?;
        SAMPLING.iter().try_for_each(|s| check(sampler(d, 0, s.0, s.1)))?;
        let port = [0, 0, width, height, 0, 1f32.to_bits()];
        check(method::<SetArea>(d, 47)(d, &port))?;
        check(method::<SetArea>(d, 75)(d, &[0, 0, width, height, 0, 0]))
    }
}

impl Held {
    unsafe fn new(d: Ptr) -> Hr<Held> {
        unsafe {
            // Everything set between these two is noted down in the block, and not done.
            check(method::<Plain>(d, 60)(d))?;
            let set = settings(d, 1, 1);
            let block = Com::new(|out| method::<GetOne>(d, 61)(d, out));
            set?;
            Ok(Held { block: block?, texture: Com::NONE, spot: Spot::NONE, seen: 0 })
        }
    }

    /// Takes over a new picture, if there is one and nobody is busy with it.
    unsafe fn update(&mut self, d: Ptr) -> Hr<()> {
        let mut seen = self.seen;
        let Some(shown) = fresh(&mut seen) else { return Ok(()) };
        let new = shown.spot;
        if shared::pixels(new.w, new.h) != Some(shown.px.len()) {
            return Ok(());
        }
        unsafe {
            if (new.w, new.h) != (self.spot.w, self.spot.h) {
                type Make = unsafe extern "system" fn(Ptr, u32, u32, u32, u32, u32, u32, *mut Ptr, Ptr) -> i32;
                const CHANGES: u32 = 0x200;
                const BGRA8: u32 = 21;
                self.spot = Spot::NONE;
                self.texture = Com::NONE;
                self.texture =
                    Com::new(|out| method::<Make>(d, 23)(d, new.w, new.h, 1, CHANGES, BGRA8, 0, out, ptr::null_mut()))?;
            }
            #[repr(C)]
            struct Locked {
                pitch: i32,
                bits: *mut u8,
            }
            type Lock = unsafe extern "system" fn(Ptr, u32, *mut Locked, Ptr, u32) -> i32;
            const FORGET_THE_OLD: u32 = 0x2000;
            let (t, mut to) = (self.texture.0, Locked { pitch: 0, bits: ptr::null_mut() });
            check(method::<Lock>(t, 19)(t, 0, &mut to, ptr::null_mut(), FORGET_THE_OLD))?;
            let row = new.w as usize;
            if !to.bits.is_null() && to.pitch as usize >= row * 4 {
                for (y, line) in shown.px.chunks_exact(row).enumerate() {
                    ptr::copy_nonoverlapping(line.as_ptr().cast(), to.bits.add(y * to.pitch as usize), row * 4);
                }
            }
            check(method::<unsafe extern "system" fn(Ptr, u32) -> i32>(t, 20)(t, 0))?;
        }
        (self.spot, self.seen) = (new, seen);
        Ok(())
    }
}

/// How much counts on the device.
unsafe fn count(device: Ptr) -> u32 {
    unsafe {
        method::<Release>(device, 1)(device);
        before::<Release>(device, RELEASE)(device)
    }
}

/// Draws the overlay on the next frame. Gives false when this is not a frame to draw on.
unsafe fn draw(held: &mut Option<Held>, d: Ptr, from: Ptr, place: usize) -> Hr<bool> {
    unsafe {
        // While the player is in another window the device is lost, and nothing can be drawn.
        if method::<Plain>(d, 3)(d) != 0 {
            return Ok(false);
        }
        let buffer = if from == d {
            type GetBuffer = unsafe extern "system" fn(Ptr, u32, u32, u32, *mut Ptr) -> i32;
            Com::new(|out| method::<GetBuffer>(d, place)(d, 0, 0, 0, out))?
        } else {
            type GetBuffer = unsafe extern "system" fn(Ptr, u32, u32, *mut Ptr) -> i32;
            Com::new(|out| method::<GetBuffer>(from, place)(from, 0, 0, out))?
        };
        // Format, type, usage, pool, two about samples, width and height.
        let mut desc = [0u32; 8];
        check(method::<unsafe extern "system" fn(Ptr, *mut [u32; 8]) -> i32>(buffer.0, 12)(buffer.0, &mut desc))?;
        let [.., width, height] = desc;
        if width < 320 || height < 200 {
            return Ok(false);
        }

        let start = count(d);
        if held.is_none() {
            *held = Some(Held::new(d)?);
            HOLDER.store(d as usize, Release);
        }
        let Some(h) = held else { return Ok(false) };
        h.update(d)?;
        COUNTS.fetch_add(count(d).wrapping_sub(start), AcqRel);
        if h.spot.w == 0 {
            return Ok(false);
        }

        // Pictures and shaders are kept one by one. In the block, they would stay in use after the
        // game had let go of them.
        let old = Objects::save(d);
        check(method::<Plain>(h.block.0, 4)(h.block.0))?;
        let result = paint(h, d, &buffer, width, height);
        old.restore(d);
        check(method::<Plain>(h.block.0, 5)(h.block.0))?;
        result.map(|()| true)
    }
}

unsafe fn paint(h: &Held, d: Ptr, buffer: &Com, width: u32, height: u32) -> Hr<()> {
    unsafe {
        let none = ptr::null_mut();
        check(method::<SetAt>(d, 37)(d, 0, buffer.0))?;
        for i in 1..4 {
            method::<SetAt>(d, 37)(d, i, none);
        }
        method::<SetOne>(d, 39)(d, none);
        settings(d, width, height)?;
        const POINTS_ON_SCREEN: u32 = 0x4 | 0x100;
        check(method::<SetOne>(d, 92)(d, none))?;
        check(method::<SetOne>(d, 107)(d, none))?;
        check(method::<unsafe extern "system" fn(Ptr, u32) -> i32>(d, 89)(d, POINTS_ON_SCREEN))?;
        check(method::<SetAt>(d, 65)(d, 0, h.texture.0))?;
        method::<SetTwo>(d, 102)(d, 0, 1);

        // Direct3D 9 counts from the middle of the first dot.
        let (x, y) = h.spot.corner(width, height);
        let (l, t) = (x as f32 - 0.5, y as f32 - 0.5);
        let (r, b) = (l + h.spot.w as f32, t + h.spot.h as f32);
        let corners: [[f32; 6]; 4] = [
            [l, t, 0.0, 1.0, 0.0, 0.0], [r, t, 0.0, 1.0, 1.0, 0.0], [l, b, 0.0, 1.0, 0.0, 1.0], [r, b, 0.0, 1.0, 1.0, 1.0],
        ];
        check(method::<Plain>(d, 41)(d))?;
        type DrawNow = unsafe extern "system" fn(Ptr, u32, u32, *const c_void, u32) -> i32;
        let result = check(method::<DrawNow>(d, 83)(d, 5, 2, corners.as_ptr().cast(), 24));
        check(method::<Plain>(d, 42)(d))?;
        result
    }
}

/// The game's objects that `paint` replaces.
struct Objects {
    targets: [Com; 4],
    depth: Com,
    texture: Com,
    vertex: Com,
    pixel: Com,
    layout: Com,
    simple: u32,
    /// The vertices, where they start and how far apart they are.
    points: Com,
    start: u32,
    step: u32,
    repeat: u32,
}

impl Objects {
    unsafe fn save(d: Ptr) -> Self {
        unsafe {
            let mut o = Objects {
                targets: [const { Com::NONE }; 4],
                depth: Com::NONE,
                texture: Com::NONE,
                vertex: Com::NONE,
                pixel: Com::NONE,
                layout: Com::NONE,
                simple: 0,
                points: Com::NONE,
                start: 0,
                step: 0,
                repeat: 1,
            };
            // These fail when there is none, which leaves them empty.
            for (i, t) in o.targets.iter_mut().enumerate() {
                method::<GetAt>(d, 38)(d, i as u32, &mut t.0);
            }
            method::<GetOne>(d, 40)(d, &mut o.depth.0);
            method::<GetAt>(d, 64)(d, 0, &mut o.texture.0);
            method::<GetOne>(d, 93)(d, &mut o.vertex.0);
            method::<GetOne>(d, 108)(d, &mut o.pixel.0);
            method::<GetOne>(d, 88)(d, &mut o.layout.0);
            method::<unsafe extern "system" fn(Ptr, *mut u32) -> i32>(d, 90)(d, &mut o.simple);
            type GetPoints = unsafe extern "system" fn(Ptr, u32, *mut Ptr, *mut u32, *mut u32) -> i32;
            method::<GetPoints>(d, 101)(d, 0, &mut o.points.0, &mut o.start, &mut o.step);
            method::<unsafe extern "system" fn(Ptr, u32, *mut u32) -> i32>(d, 103)(d, 0, &mut o.repeat);
            o
        }
    }

    unsafe fn restore(&self, d: Ptr) {
        unsafe {
            for (i, t) in self.targets.iter().enumerate() {
                // There is always a first target.
                if i > 0 || !t.0.is_null() {
                    method::<SetAt>(d, 37)(d, i as u32, t.0);
                }
            }
            method::<SetOne>(d, 39)(d, self.depth.0);
            method::<SetAt>(d, 65)(d, 0, self.texture.0);
            if self.simple != 0 {
                method::<unsafe extern "system" fn(Ptr, u32) -> i32>(d, 89)(d, self.simple);
            } else if !self.layout.0.is_null() {
                method::<SetOne>(d, 87)(d, self.layout.0);
            }
            method::<SetOne>(d, 92)(d, self.vertex.0);
            method::<SetOne>(d, 107)(d, self.pixel.0);
            type SetPoints = unsafe extern "system" fn(Ptr, u32, Ptr, u32, u32) -> i32;
            method::<SetPoints>(d, 100)(d, 0, self.points.0, self.start, self.step);
            method::<SetTwo>(d, 102)(d, 0, self.repeat);
        }
    }
}
