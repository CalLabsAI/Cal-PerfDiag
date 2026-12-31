// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! The installer's window. While something moves it draws once for each picture the screen shows,
//! and only the part that changed. While nothing moves it does nothing at all.
use crate::flow::{Area, join};
use crate::page::{Act, Ask, Page, SIZE, Setup, TITLE};
use crate::paint::Canvas;
use crate::work::{self, Places, Problem};
use crate::{link, shared};
use std::{
    cell::RefCell,
    mem,
    path::Path,
    ptr,
    sync::{
        Arc, Mutex, PoisonError,
    },
    thread,
    time::Instant,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{LibraryLoader::GetModuleHandleW, Registry::*, Threading::Sleep},
        UI::{Controls::WM_MOUSELEAVE, HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, w},
};

const CLASS: PCWSTR = w!("CalPerfDiagSetup");

/// What came of the work, which another thread does.
type News = Mutex<Option<Result<(), Problem>>>;

struct Shell {
    setup: Setup,
    places: Places,
    news: Arc<News>,
    /// Everything but the number, and what is on the screen.
    base: Canvas,
    seen: Canvas,
    /// Where the number was drawn last.
    old: Area,
    last: Option<Instant>,
    tracking: bool,
}

thread_local!(static SHELL: RefCell<Option<Shell>> = const { RefCell::new(None) });

/// Gives `None` if Windows calls back while the state is in use, so calls that can do that happen
/// outside `f`.
fn with<T>(f: impl FnOnce(&mut Shell) -> T) -> Option<T> {
    SHELL.with(|s| s.try_borrow_mut().ok()?.as_mut().map(f))
}

fn system_light() -> bool {
    let (mut value, mut size) = (0u32, 4u32);
    let path = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let read = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, path, w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, ptr::null_mut(), (&raw mut value).cast(), &mut size)
    };
    read == 0 && value == 1
}

fn animations() -> bool {
    let mut on = 1i32;
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
    on != 0
}

fn scale(hwnd: HWND) -> f32 {
    (unsafe { GetDpiForWindow(hwnd) }).max(96) as f32 / 96.0
}

pub fn run(removing: bool) {
    unsafe {
        let old = FindWindowW(CLASS, ptr::null());
        if !old.is_null() {
            ShowWindow(old, SW_RESTORE);
            SetForegroundWindow(old);
            return;
        }
        let Some(places) = Places::new() else { return };
        let before = places.before();
        let removing = removing && before.version.is_some();
        let folder = places.folder.display().to_string();
        let mut setup = Setup::new(removing, before, folder, work::has_deck(), places.real() && work::running());
        setup.light = system_light();
        setup.calm = !animations();
        let none = || Canvas::new(1, 1, 1.0, None);
        let shell = Shell {
            setup, places, news: Arc::default(), base: none(), seen: none(), old: [0; 4], last: None, tracking: false,
        };
        SHELL.with(|s| *s.borrow_mut() = Some(shell));

        let module = GetModuleHandleW(ptr::null());
        let mut class: WNDCLASSEXW = mem::zeroed();
        class.cbSize = size_of::<WNDCLASSEXW>() as u32;
        class.hInstance = module;
        class.hIcon = LoadIconW(module, 1 as PCWSTR);
        class.lpfnWndProc = Some(proc);
        class.lpszClassName = CLASS;
        RegisterClassExW(&class);
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW, CLASS, w!("Cal - PerfDiag setup"), style, 0, 0, 100, 100,
            ptr::null_mut(), ptr::null_mut(), module, ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        let mut info: MONITORINFO = mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY), &mut info);
        let (area, size) = (info.rcWork, (SIZE * scale(hwnd)).round() as i32);
        let (x, y) = (area.left + (area.right - area.left - size) / 2, area.top + (area.bottom - area.top - size) / 2);
        SetWindowPos(hwnd, ptr::null_mut(), x, y, size, size, SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOACTIVATE);
        dress(hwnd);
        ShowWindow(hwnd, SW_SHOWNORMAL);
        SetForegroundWindow(hwnd);

        let mut msg: MSG = mem::zeroed();
        loop {
            while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return;
                }
                DispatchMessageW(&msg);
            }
            let moving = with(|s| s.setup.moving()).unwrap_or(false);
            let hidden = IsIconic(hwnd) != 0;
            if moving {
                frame(hwnd);
                // Waits until the screen has shown the picture, so that none is drawn for nothing.
                if hidden || DwmFlush() < 0 {
                    Sleep(8);
                }
            } else {
                with(|s| s.last = None);
                WaitMessage();
            }
        }
    }
}

fn dress(hwnd: HWND) {
    let light = with(|s| s.setup.light).unwrap_or(false);
    let set = |what: i32, value: u32| unsafe {
        DwmSetWindowAttribute(hwnd, what as u32, (&raw const value).cast(), 4);
    };
    set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND as u32);
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(!light));
    set(DWMWA_BORDER_COLOR, if light { 0xc8c6c4 } else { 0x343230 });
}

/// Lets the time since the last picture pass, and shows the next one.
fn frame(hwnd: HWND) {
    let installed = with(|s| {
        let now = Instant::now();
        let passed = s.last.replace(now).map_or(0.0, |l| (now - l).as_secs_f32());
        if s.setup.page == Page::Busy && s.setup.result.is_none() {
            s.setup.result = s.news.lock().unwrap_or_else(PoisonError::into_inner).take();
        }
        s.setup.advance(passed)
    });
    if installed == Some(true) {
        with(|s| {
            if s.setup.choices.keys && s.places.real() {
                work::add_keys(&s.places);
            }
        });
    }
    unsafe {
        let dc = GetDC(hwnd);
        present(hwnd, dc, false);
        ReleaseDC(hwnd, dc);
    }
}

/// Draws what changed and copies only that to the window, or everything.
fn present(hwnd: HWND, dc: HDC, all: bool) {
    let k = scale(hwnd);
    let mut r: RECT = unsafe { mem::zeroed() };
    unsafe { GetClientRect(hwnd, &mut r) };
    if r.right <= 0 || r.bottom <= 0 {
        return;
    }
    with(|s| {
        let whole = all || s.setup.stale || s.base.w != r.right || s.base.h != r.bottom || s.base.scale != k;
        if s.base.w != r.right || s.base.h != r.bottom || s.base.scale != k {
            s.base = Canvas::new(r.right, r.bottom, k, Some(0));
            s.seen = Canvas::new(r.right, r.bottom, k, Some(0));
            s.setup.stale = true;
        }
        if s.setup.stale {
            s.setup.draw(&mut s.base);
        }
        if whole {
            s.seen.px.copy_from_slice(&s.base.px);
        } else {
            let [x0, y0, x1, y1] = s.old.map(|v| v as usize);
            for y in y0..y1 {
                let row = y * s.seen.w as usize;
                s.seen.px[row + x0..row + x1].copy_from_slice(&s.base.px[row + x0..row + x1]);
            }
        }
        let new = s.setup.number(&mut s.seen);
        let part = if whole { [0, 0, s.seen.w, s.seen.h] } else { join(s.old, new) };
        s.old = new;
        let [x0, y0, x1, y1] = part;
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        // Windows gets a picture that starts at the first row that changed.
        let (wide, tall) = ((x1 - x0) as u32, (y1 - y0) as u32);
        let mut info: BITMAPINFO = unsafe { mem::zeroed() };
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = s.seen.w;
        info.bmiHeader.biHeight = -(tall as i32); // Top row first.
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let from = &s.seen.px[(y0 * s.seen.w) as usize..(y1 * s.seen.w) as usize];
        unsafe { SetDIBitsToDevice(dc, x0, y0, wide, tall, x0, 0, 0, tall, from.as_ptr().cast(), &info, DIB_RGB_COLORS) };
    });
}

fn obey(hwnd: HWND, ask: Option<Option<Ask>>) {
    match ask.flatten() {
        None => {}
        Some(Ask::Minimise) => _ = unsafe { ShowWindow(hwnd, SW_MINIMIZE) },
        Some(Ask::Close) => _ = unsafe { DestroyWindow(hwnd) },
        Some(Ask::Folder) => {
            // The state is free while the dialog is open, because this window still draws.
            if let Some(folder) = link::choose_folder(hwnd) {
                with(|s| {
                    s.places.choose(folder);
                    (s.setup.folder, s.setup.stale) = (s.places.folder.display().to_string(), true);
                });
            }
        }
        Some(Ask::Open) => {
            with(|s| if s.places.real() { work::open(&s.places) });
            unsafe { DestroyWindow(hwnd) };
        }
        Some(Ask::Work) => _ = with(start),
    }
    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
}

fn start(s: &mut Shell) {
    s.news = Arc::default();
    let (news, places, choices, removing) = (s.news.clone(), s.places.clone(), s.setup.choices, s.setup.removing);
    thread::spawn(move || {
        let work = || {
            let mut old = vec![];
            if places.real() {
                old.extend(work::close(shared::WINDOW)?);
            }
            old.extend(std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)));
            if removing {
                return work::remove(&places, choices);
            }
            work::install(&places, choices, &old)
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or(Err("The installer ran into a fault of its own.".into()));
        *news.lock().unwrap_or_else(PoisonError::into_inner) = Some(result);
    });
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let k = scale(hwnd);
        let at = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
        match msg {
            WM_NCCALCSIZE if wp != 0 => return 0,
            WM_NCHITTEST => {
                let mut p = at;
                ScreenToClient(hwnd, &mut p);
                let (x, y) = (p.x as f32 / k, p.y as f32 / k);
                let on_control = with(|s| s.setup.hit(x, y).is_some()).unwrap_or(false);
                return if y < TITLE && !on_control { HTCAPTION } else { HTCLIENT } as LRESULT;
            }
            WM_DPICHANGED => {
                let r = &*(lp as *const RECT);
                let size = (SIZE * (wp & 0xffff) as f32 / 96.0).round() as i32;
                SetWindowPos(hwnd, ptr::null_mut(), r.left, r.top, size, size, SWP_NOZORDER | SWP_NOACTIVATE);
                InvalidateRect(hwnd, ptr::null(), 0);
                return 0;
            }
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = mem::zeroed();
                let dc = BeginPaint(hwnd, &mut ps);
                present(hwnd, dc, true);
                EndPaint(hwnd, &ps);
                return 0;
            }
            // Windows runs a loop of its own while the window is dragged. A timer keeps it moving.
            WM_ENTERSIZEMOVE => _ = SetTimer(hwnd, 1, 10, None),
            WM_EXITSIZEMOVE => _ = KillTimer(hwnd, 1),
            WM_TIMER => {
                if with(|s| s.setup.moving()) == Some(true) {
                    frame(hwnd);
                }
                return 0;
            }
            WM_MOUSEMOVE => {
                let (x, y) = (at.x as f32 / k, at.y as f32 / k);
                let track = with(|s| {
                    s.setup.point(Some((x, y)));
                    !mem::replace(&mut s.tracking, true)
                });
                if track == Some(true) {
                    let size = size_of::<TRACKMOUSEEVENT>() as u32;
                    let mut t = TRACKMOUSEEVENT { cbSize: size, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    TrackMouseEvent(&mut t);
                }
                refresh(hwnd);
                return 0;
            }
            WM_MOUSELEAVE => {
                with(|s| {
                    s.tracking = false;
                    s.setup.point(None);
                });
                refresh(hwnd);
                return 0;
            }
            WM_LBUTTONDOWN => {
                SetCapture(hwnd);
                // A finger comes down without a move before it.
                with(|s| {
                    s.setup.point(Some((at.x as f32 / k, at.y as f32 / k)));
                    s.setup.down();
                });
                refresh(hwnd);
                return 0;
            }
            WM_LBUTTONUP => {
                let ask = with(|s| {
                    s.setup.point(Some((at.x as f32 / k, at.y as f32 / k)));
                    s.setup.up()
                });
                ReleaseCapture();
                obey(hwnd, ask);
                return 0;
            }
            WM_CAPTURECHANGED => {
                with(|s| (s.setup.press, s.setup.stale) = (None, true));
                refresh(hwnd);
                return 0;
            }
            WM_SETCURSOR if lp & 0xffff == HTCLIENT as isize => {
                let hand = with(|s| matches!(s.setup.hover, Some(a) if !matches!(a, Act::Minimise))).unwrap_or(false);
                SetCursor(LoadCursorW(ptr::null_mut(), if hand { IDC_HAND } else { IDC_ARROW }));
                return 1;
            }
            WM_KEYDOWN => {
                let back = GetKeyState(VK_SHIFT as i32) < 0;
                let first = lp & 0x4000_0000 == 0; // Not one that repeats while it is held.
                let ask = with(|s| match wp as u16 {
                    VK_TAB => {
                        s.setup.tab(back);
                        None
                    }
                    VK_RETURN if first => s.setup.enter(),
                    VK_SPACE if first => s.setup.focus.and_then(|f| s.setup.act(f)),
                    VK_ESCAPE if first => s.setup.escape(),
                    _ => None,
                });
                obey(hwnd, ask);
                return 0;
            }
            WM_SETTINGCHANGE => {
                let light = system_light();
                with(|s| (s.setup.light, s.setup.stale) = (light, true));
                dress(hwnd);
                refresh(hwnd);
                return 0;
            }
            WM_CLOSE => {
                let ask = with(|s| s.setup.act(Act::Close));
                obey(hwnd, ask);
                return 0;
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                return 0;
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

fn refresh(hwnd: HWND) {
    // While something moves, the next picture brings the change along.
    if with(|s| s.setup.stale && !s.setup.moving()) == Some(true) {
        unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
    }
}
