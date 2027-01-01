// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! The only part that talks to Windows: the main window, the overlay window and shortcuts.
//!
//! The overlay is an ordinary layered window that lets clicks through. Nothing here opens,
//! reads or hooks another program, and no input is simulated. The one exception is in `inject.rs`:
//! it can load the overlay into a game that has the whole screen to itself, if the user allows that.
use crate::app::{Act, App, HEIGHT, Key, Screen, Shortcut, WIDTH};
use crate::overlay::Plan;
use crate::paint::{Canvas, Rect};
use crate::capture::{Capture, NEWS, Orders, in_view};
use crate::inject::{Hook, Picture, shared::place};
use crate::record::{self, Entry};
use crate::remote::{self, Remote};
use crate::steam::{self, Answer, Ask, Pc};
use crate::update::{self, Update};
use crate::{advice, analyse, expect, history, model, shared, store, view};
use std::{
    cell::RefCell,
    mem, ptr,
    sync::{Arc, Mutex, PoisonError},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{LibraryLoader::GetModuleHandleW, Registry::*, SystemInformation::GetWindowsDirectoryW, Threading::*},
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook},
            Controls::WM_MOUSELEAVE,
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::*,
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, w},
};

const MAIN: PCWSTR = w!("CalPerfDiag");
const OVER: PCWSTR = w!("CalPerfDiagOverlay");
/// Space between the overlay and the screen edge.
const MARGIN: f32 = 8.0;
const MIN_HEIGHT: f32 = 300.0;
/// The mouse did something on the tray icon.
const TRAY: u32 = NEWS + 1;
/// Brings the window back. A second copy of the app sends it to the first.
const SHOW: u32 = NEWS + 2;
/// Really closes the app, whatever the setting says.
const QUIT: u32 = shared::QUIT;
const _: () = assert!(QUIT == NEWS + 3);
/// GitHub answered, or did not.
const ASKED: u32 = NEWS + 4;

struct Shell {
    app: App,
    main: HWND,
    /// Null while the overlay is off, so it costs nothing.
    over: HWND,
    grab: Option<POINT>,
    tracking: bool,
    saved: String,
    capture: Option<Capture>,
    sessions: Vec<Entry>,
    /// The game's window, or null.
    game: HWND,
    /// The overlay inside a game that has the screen to itself.
    hook: Hook,
    /// Whether the overlay's own shortcuts are claimed.
    claimed: bool,
    /// What Windows sends when the taskbar starts again and has forgotten the tray icon.
    taskbar: u32,
    /// Shows others what the app shows, and brings their commands.
    remote: Remote,
    /// What GitHub said, until the window takes it in.
    asked: Arc<Mutex<Option<Update>>>,
    /// The same for what Steam said, with the number of the question.
    steam: Arc<Mutex<Option<(u32, Answer)>>>,
}

thread_local!(static SHELL: RefCell<Option<Shell>> = const { RefCell::new(None) });

/// Runs `f` on the state. Gives `None` if Windows calls back while the state is in use,
/// so every call that can do that must happen outside `f`.
fn with<T>(f: impl FnOnce(&mut Shell) -> T) -> Option<T> {
    SHELL.with(|s| s.try_borrow_mut().ok()?.as_mut().map(f))
}

/// The most reports in the list. The start of each file is read, so this keeps opening quick.
const SESSIONS: usize = 300;

fn sessions_folder() -> std::path::PathBuf {
    store::folder().unwrap_or_default().join("sessions")
}

/// Starts this program again with admin rights. Windows asks the user first.
fn elevate() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let path: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(exe.as_os_str()).chain([0]).collect();
    let none = ptr::null();
    let result = unsafe { ShellExecuteW(ptr::null_mut(), w!("runas"), path.as_ptr(), w!("--again"), none, SW_SHOWNORMAL) };
    result as isize > 32
}

/// `--view` skips the question about admin rights, to look at old reports or to test.
pub fn run() {
    let has = |name: &str| std::env::args().any(|a| a == name);
    unsafe {
        let mut old = FindWindowW(MAIN, ptr::null());
        for _ in 0..30 {
            if old.is_null() || !has("--again") {
                break;
            }
            // The copy that started this one is still closing.
            Sleep(100);
            old = FindWindowW(MAIN, ptr::null());
        }
        if !old.is_null() {
            // The first copy may be hidden, and may have more rights than this one, so it is asked
            // to show itself.
            let mut id = 0;
            GetWindowThreadProcessId(old, &mut id);
            AllowSetForegroundWindow(id);
            PostMessageW(old, SHOW, 0, 0);
            return;
        }
        if IsUserAnAdmin() == 0 && !has("--view") && !has("--again") && elevate() {
            return;
        }
        let module = GetModuleHandleW(ptr::null());
        let mut class: WNDCLASSEXW = mem::zeroed();
        class.cbSize = size_of::<WNDCLASSEXW>() as u32;
        class.hInstance = module;
        class.hIcon = LoadIconW(module, 1 as PCWSTR);
        class.lpfnWndProc = Some(main_proc);
        class.lpszClassName = MAIN;
        RegisterClassExW(&class);
        class.lpfnWndProc = Some(over_proc);
        class.lpszClassName = OVER;
        RegisterClassExW(&class);

        let opts = store::load();
        let at = opts.at;
        let height = opts.height as f32;
        let saved = store::to_text(&opts);
        let mut app = App::new(opts);
        app.system_light = system_light();
        if let Some(days) = [Some(30), Some(90), None][app.opts.keep as usize] {
            record::prune(&sessions_folder(), days);
        }
        let shell = Shell {
            app,
            main: ptr::null_mut(),
            over: ptr::null_mut(),
            grab: None,
            tracking: false,
            saved,
            capture: None,
            sessions: vec![],
            game: ptr::null_mut(),
            hook: Hook::default(),
            claimed: false,
            taskbar: RegisterWindowMessageW(w!("TaskbarCreated")),
            remote: Remote::new(shared::WINDOW),
            asked: Arc::default(),
            steam: Arc::default(),
        };
        let (taskbar, command) = (shell.taskbar, shell.remote.message);
        SHELL.with(|s| *s.borrow_mut() = Some(shell));

        let style = WS_POPUP | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX;
        let (x, y) = at.unwrap_or((0, 0));
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW, MAIN, w!("Cal - PerfDiag"), style, x, y, 100, 100,
            ptr::null_mut(), ptr::null_mut(), module, ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        with(|s| s.main = hwnd);
        // With admin rights, Windows would hold back these messages from ordinary programs.
        for msg in [TRAY, SHOW, taskbar, command] {
            ChangeWindowMessageFilterEx(hwnd, msg, MSGFLT_ALLOW, ptr::null_mut());
        }
        // The scaling is only known once the window is on its screen.
        let k = scale(hwnd);
        let known = at.map(|(x, y)| POINT { x: x + 40, y: y + 20 });
        let on_screen = known.is_some_and(|p| !MonitorFromPoint(p, MONITOR_DEFAULTTONULL).is_null());
        let area = screen(hwnd).rcWork;
        let (wide, room) = ((WIDTH * k).round() as i32, area.bottom - area.top);
        let tall = ((height * k).round() as i32).min(room);
        let (x, y) = if on_screen {
            (x, y.min(area.bottom - tall).max(area.top))
        } else {
            (area.left + (area.right - area.left - wide) / 2, area.top + (room - tall) / 2)
        };
        SetWindowPos(hwnd, ptr::null_mut(), x, y, wide, tall, SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOACTIVATE);
        dress(hwnd);
        register_keys(hwnd);
        list_sessions();
        with(|s| {
            if !s.sessions.is_empty() {
                s.app.screen = Screen::Report;
            }
        });
        ShowWindow(hwnd, SW_SHOWNORMAL);
        // Windows reports these to this thread. Nothing is loaded into other programs.
        for event in [EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND] {
            SetWinEventHook(event, event, ptr::null_mut(), Some(on_switch), 0, 0, WINEVENT_OUTOFCONTEXT);
        }
        with(|s| s.capture = Some(Capture::start(sessions_folder(), orders(&s.app), hwnd)));
        with(|s| s.remote.tell(&s.app));

        let mut msg: MSG = mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn scale(hwnd: HWND) -> f32 {
    (unsafe { GetDpiForWindow(hwnd) }).max(96) as f32 / 96.0
}

fn screen(hwnd: HWND) -> MONITORINFO {
    unsafe {
        let mut info: MONITORINFO = mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info);
        info
    }
}

/// The part of the game that is on this screen, or the whole screen if none of it is.
fn room(game: RECT, screen: RECT) -> RECT {
    let r = RECT {
        left: game.left.max(screen.left),
        top: game.top.max(screen.top),
        right: game.right.min(screen.right),
        bottom: game.bottom.min(screen.bottom),
    };
    if r.left < r.right && r.top < r.bottom { r } else { screen }
}

/// Where the overlay can go: over the picture of the game, without its title bar and borders.
fn stage(game: HWND, main: HWND) -> RECT {
    if game.is_null() {
        return screen(main).rcMonitor;
    }
    unsafe {
        let mut r: RECT = mem::zeroed();
        let mut at = POINT { x: 0, y: 0 };
        GetClientRect(game, &mut r);
        ClientToScreen(game, &mut at);
        let r = RECT { left: at.x, top: at.y, right: at.x + r.right, bottom: at.y + r.bottom };
        room(r, screen(game).rcMonitor)
    }
}

fn system_light() -> bool {
    let (mut value, mut size) = (0u32, 4u32);
    let path = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER, path, w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, ptr::null_mut(),
            (&raw mut value).cast(), &mut size,
        )
    };
    read == 0 && value == 1
}

/// Rounded corners and a border that suits the theme. Older Windows versions ignore this.
fn dress(hwnd: HWND) {
    let light = with(|s| s.app.light()).unwrap_or(false);
    let set = |what: i32, value: u32| unsafe {
        DwmSetWindowAttribute(hwnd, what as u32, (&raw const value).cast(), 4);
    };
    set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND as u32);
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(!light));
    set(DWMWA_BORDER_COLOR, if light { 0xc8c6c4 } else { 0x343230 });
}

fn register_keys(hwnd: HWND) {
    let Some((keys, shown)) = with(|s| (s.app.opts.keys, s.app.overlay_keys())) else { return };
    let taken = std::array::from_fn(|i| unsafe {
        UnregisterHotKey(hwnd, i as i32);
        // A claimed shortcut stops working in other programs, so only claim what is useful now.
        (i == 0 || shown) && RegisterHotKey(hwnd, i as i32, keys[i].mods as u32 | MOD_NOREPEAT, keys[i].key as u32) == 0
    });
    with(|s| (s.app.taken, s.claimed) = (taken, shown));
}

fn orders(app: &App) -> Orders {
    let o = &app.opts;
    let mut orders = Orders { auto: o.auto, sensitivity: o.sensitivity, record: app.wants.record, ..Default::default() };
    orders.ignored.clone_from(&o.ignored);
    orders
}

/// Reads the session list again and opens the newest one.
fn list_sessions() {
    with(|s| {
        s.sessions = record::list(&sessions_folder(), SESSIONS);
        let entry = |e: &Entry| model::Entry { game: e.game.clone(), when: e.when.clone() };
        s.app.set_entries(s.sessions.iter().map(entry).collect());
        load(s, 0);
    });
}

fn read(s: &Shell, i: usize) -> Option<record::Recording> {
    record::decode(&std::fs::read(&s.sessions.get(i)?.path).ok()?)
}

fn load(s: &mut Shell, i: usize) {
    let title = s.app.entries.get(i).map(model::Entry::title).unwrap_or_default();
    let report = read(s, i).map(|rec| analyse::analyse(&rec, &title, s.app.opts.sensitivity));
    let before = s.sessions.get(i).map(|e| played(s, &e.game, i + 1)).unwrap_or_default();
    s.app.set_report(report, &before);
}

/// The newest games of a title that say something about what is usual, from this place in the list on.
fn played(s: &Shell, game: &str, from: usize) -> Vec<model::Session> {
    let same = (from..s.sessions.len()).filter(|&n| s.sessions[n].game == game);
    // With many short ones, looking stops at some point.
    let all = same.take(4 * history::GAMES).filter_map(|n| read(s, n)).map(|rec| analyse::analyse(&rec, "", s.app.opts.sensitivity));
    all.filter(|o| !advice::short(o)).take(history::GAMES).collect()
}

fn predict(s: &mut Shell, i: usize) {
    let Some(game) = s.sessions.get(i).map(|e| e.game.clone()) else { return };
    s.app.expected = Some(expect::predict(&game, &played(s, &game, i)));
}

/// Saves the chosen session as tables and shows the folder.
fn export() {
    let folder = store::folder().unwrap_or_default().join("exports");
    let done = with(|s| {
        let done = read(s, s.app.session).is_some_and(|rec| record::export(&rec, &folder).is_ok());
        s.app.exported = Some(done);
        s.app.wants.draw = true;
        done
    });
    if done == Some(true) {
        let path: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(folder.as_os_str()).chain([0]).collect();
        unsafe { ShellExecuteW(ptr::null_mut(), w!("open"), path.as_ptr(), ptr::null(), ptr::null(), SW_SHOWNORMAL) };
    }
}

/// Asks GitHub for the newest version on a thread of its own, so the window stays quick.
fn look_for_update(hwnd: HWND) {
    let Some(asked) = with(|s| s.asked.clone()) else { return };
    let window = hwnd as usize;
    std::thread::spawn(move || {
        let found = update::look();
        *asked.lock().unwrap_or_else(PoisonError::into_inner) = Some(found);
        unsafe { PostMessageW(window as HWND, ASKED, 0, 0) };
    });
}

/// Asks Steam on a thread of its own.
fn ask_steam(hwnd: HWND, number: u32, what: Ask) {
    let Some(said) = with(|s| s.steam.clone()) else { return };
    let window = hwnd as usize;
    std::thread::spawn(move || {
        let answer = steam::ask(&what, this_pc);
        let mut said = said.lock().unwrap_or_else(PoisonError::into_inner);
        // A slow answer must not take the place of a newer one.
        if said.as_ref().is_none_or(|s| s.0 < number) {
            *said = Some((number, answer));
        }
        drop(said);
        unsafe { PostMessageW(window as HWND, ASKED, 0, 0) };
    });
}

/// The graphics cards and the main screen.
fn this_pc() -> Pc {
    let mut pc = Pc::default();
    unsafe {
        let mut device: DISPLAY_DEVICEW = mem::zeroed();
        device.cb = size_of::<DISPLAY_DEVICEW>() as u32;
        // Every output of a card is listed, so a card comes up several times.
        for i in 0..64 {
            if EnumDisplayDevicesW(ptr::null(), i, &mut device, 0) == 0 {
                break;
            }
            let end = device.DeviceString.iter().position(|&c| c == 0).unwrap_or(device.DeviceString.len());
            let name = String::from_utf16_lossy(&device.DeviceString[..end]);
            if !pc.cards.contains(&name) {
                pc.cards.push(name);
            }
        }
        let mut mode: DEVMODEW = mem::zeroed();
        mode.dmSize = size_of::<DEVMODEW>() as u16;
        if EnumDisplaySettingsW(ptr::null(), ENUM_CURRENT_SETTINGS, &mut mode) != 0 {
            pc.screen = (mode.dmPelsWidth, mode.dmPelsHeight);
        }
    }
    pc
}

/// Shows the newest release in the browser. The desktop opens it, because a browser started from
/// here would have admin rights too.
fn show_release() {
    let page: Vec<u16> = update::PAGE.encode_utf16().chain([0]).collect();
    let mut file = [0u16; 300];
    unsafe {
        // The whole path, so that no other explorer.exe can be started with admin rights.
        let n = GetWindowsDirectoryW(file.as_mut_ptr(), 260) as usize;
        if n == 0 || n > 260 {
            return;
        }
        file[n..].iter_mut().zip("\\explorer.exe".encode_utf16()).for_each(|(to, c)| *to = c);
        ShellExecuteW(ptr::null_mut(), ptr::null(), file.as_ptr(), page.as_ptr(), ptr::null(), SW_SHOWNORMAL);
    }
}

/// Takes in what capture found out.
fn hear(hwnd: HWND) {
    let Some(Some(news)) = with(|s| s.capture.as_ref().and_then(Capture::news)) else { return };
    let finished = news.finished;
    let keys = with(|s| {
        s.game = news.window as HWND;
        s.app.live = news.live;
        s.app.unlocked &= s.app.overlay_on();
        // Only screens that show live figures have to be drawn again.
        s.app.wants.draw |= matches!(s.app.screen.tab(), Screen::Live | Screen::Overlay);
        s.app.wants.overlay = true;
        s.claimed != s.app.overlay_keys()
    });
    if finished {
        list_sessions();
        with(|s| {
            if matches!(s.app.screen, Screen::Live | Screen::Report | Screen::Stutters | Screen::Details | Screen::Suggestions | Screen::Changes | Screen::Errors | Screen::Sessions) {
                s.app.screen = Screen::Report;
                s.app.menu = None;
            }
        });
    }
    if keys == Some(true) {
        register_keys(hwnd);
    }
    settle();
}

/// Does what the app asked for, then saves if something changed.
fn settle() {
    let taken = with(|s| {
        s.remote.tell(&s.app);
        if s.app.wants.orders || s.app.wants.record.is_some() {
            let orders = orders(&s.app);
            if let Some(c) = &s.capture {
                c.order(orders);
            }
        }
        if let Some(i) = s.app.wants.load.take() {
            load(s, i);
        }
        if let Some(i) = s.app.wants.expect.take() {
            predict(s, i);
        }
        (mem::take(&mut s.app.wants), s.main)
    });
    let Some((wants, main)) = taken else { return };
    if wants.export {
        export();
    }
    if wants.look {
        look_for_update(main);
    }
    if let Some((number, what)) = wants.steam {
        ask_steam(main, number, what);
    }
    if wants.page {
        show_release();
    }
    unsafe {
        if wants.keys {
            register_keys(main);
        }
        // A minimised window has nothing to draw.
        if (wants.draw || wants.export) && IsIconic(main) == 0 {
            InvalidateRect(main, ptr::null(), 0);
        }
        if wants.overlay {
            update_overlay();
        }
        if wants.minimise {
            ShowWindow(main, SW_MINIMIZE);
        }
        if wants.close {
            PostMessageW(main, WM_CLOSE, 0, 0);
        }
        // The new copy waits for this one to end, so hiding is not enough.
        if wants.elevate && elevate() {
            PostMessageW(main, QUIT, 0, 0);
        }
    }
}

/// Adds or removes the tray icon. Returns whether Windows did it.
fn tray(hwnd: HWND, add: bool) -> bool {
    unsafe {
        let mut icon: NOTIFYICONDATAW = mem::zeroed();
        icon.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        icon.hWnd = hwnd;
        icon.uID = 1;
        if !add {
            return Shell_NotifyIconW(NIM_DELETE, &icon) != 0;
        }
        icon.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        icon.uCallbackMessage = TRAY;
        let (w, h) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        // Shared, so Windows frees it.
        icon.hIcon = LoadImageW(GetModuleHandleW(ptr::null()), 1 as PCWSTR, IMAGE_ICON, w, h, LR_SHARED);
        for (to, from) in icon.szTip.iter_mut().zip("Cal - PerfDiag".encode_utf16()) {
            *to = from;
        }
        Shell_NotifyIconW(NIM_ADD, &icon) != 0
    }
}

/// Hides the window behind a tray icon. Capture, the overlay and the shortcuts carry on.
fn hide(hwnd: HWND) {
    unsafe {
        if !tray(hwnd, true) {
            // Without an icon there would be no sign of the app, so leave it on the taskbar.
            ShowWindow(hwnd, SW_MINIMIZE);
            return;
        }
        ShowWindow(hwnd, SW_HIDE);
        with(|s| {
            s.tracking = false;
            s.app.pointer_left();
        });
        // Nothing is drawn while hidden, so give the memory back.
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

fn unhide(hwnd: HWND) {
    unsafe {
        ShowWindow(hwnd, if IsIconic(hwnd) != 0 { SW_RESTORE } else { SW_SHOW });
        SetForegroundWindow(hwnd);
    }
    tray(hwnd, false);
}

/// Opens the window for another program. Windows may not let it take the keyboard from a game,
/// so then it is at least put in front of the other windows.
fn come_up(hwnd: HWND) {
    unhide(hwnd);
    unsafe {
        if GetForegroundWindow() != hwnd {
            for place in [HWND_TOPMOST, HWND_NOTOPMOST] {
                SetWindowPos(hwnd, place, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }
}

fn tray_menu(hwnd: HWND) {
    const OPEN: usize = 1;
    const CLOSE: usize = 2;
    unsafe {
        let menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, OPEN, w!("Open"));
        AppendMenuW(menu, MF_STRING, CLOSE, w!("Quit"));
        SetMenuDefaultItem(menu, OPEN as u32, 0);
        let mut p: POINT = mem::zeroed();
        GetCursorPos(&mut p);
        // Without this, the menu would stay open after a click elsewhere.
        SetForegroundWindow(hwnd);
        let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, 0, hwnd, ptr::null());
        DestroyMenu(menu);
        match picked as usize {
            OPEN => unhide(hwnd),
            CLOSE => _ = PostMessageW(hwnd, QUIT, 0, 0),
            _ => {}
        }
    }
}

fn save() {
    with(|s| {
        let text = s.app.saved_text();
        if text != s.saved {
            s.app.cannot_save = store::save(&text).is_err();
            s.saved = text;
        }
    });
}

fn bitmap(w: i32, h: i32) -> BITMAPINFO {
    let mut info: BITMAPINFO = unsafe { mem::zeroed() };
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = w;
    info.bmiHeader.biHeight = -h; // Top row first.
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info
}

/// Draws into a buffer that only lives for this call. Windows keeps the result.
fn paint(hwnd: HWND) {
    unsafe {
        let mut ps: PAINTSTRUCT = mem::zeroed();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut r: RECT = mem::zeroed();
        GetClientRect(hwnd, &mut r);
        let k = scale(hwnd);
        with(|s| {
            let mut c = Canvas::new(r.right, r.bottom, k, Some(view::back(&s.app)));
            s.app.frame = view::draw(&s.app, &mut c);
            let (w, h) = (c.w as u32, c.h as u32);
            let info = bitmap(c.w, c.h);
            SetDIBitsToDevice(dc, 0, 0, w, h, 0, 0, 0, h, c.px.as_ptr().cast(), &info, DIB_RGB_COLORS);
        });
        EndPaint(hwnd, &ps);
    }
}

/// Another window came to the front, or one was minimised or brought back. The overlay follows at
/// once, because the next news from capture can be half a second away.
unsafe extern "system" fn on_switch(_: HWINEVENTHOOK, _: u32, window: HWND, _: i32, _: i32, _: u32, _: u32) {
    let moved = with(|s| {
        let known = !s.game.is_null() && !s.app.live.game.is_empty();
        // The overlay itself never matters, and moving it must not bring this back here.
        if !known || window == s.over {
            return false;
        }
        s.app.live.visible = in_view(s.game);
        true
    });
    if moved == Some(true) {
        update_overlay();
    }
}

/// Whether the game is the window in use. Store games have a window that belongs to Windows, so
/// comparing programs is not enough.
fn in_use(game: HWND) -> bool {
    let owner = |window: HWND| {
        let mut id = 0;
        unsafe { GetWindowThreadProcessId(window, &mut id) };
        id
    };
    let front = unsafe { GetForegroundWindow() };
    !front.is_null() && (front == game || owner(front) == owner(game))
}

/// Puts the overlay over everything while the game is in use. Otherwise it goes just above the game,
/// so a window that covers the game covers the overlay too.
fn stack(over: HWND, game: HWND, top: bool) {
    let on_top = |window: HWND| unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST != 0;
    let put = |after: HWND| unsafe {
        SetWindowPos(over, after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    };
    // Windows keeps the windows that are always on top apart from the ordinary ones.
    let band = on_top(game);
    if top {
        if band || !on_top(over) {
            put(HWND_TOPMOST);
        }
        return;
    }
    let above = || unsafe { GetWindow(game, GW_HWNDPREV) };
    if above() == over && on_top(over) == band {
        return;
    }
    let first = above().is_null() || on_top(above()) != band;
    if first || on_top(over) != band {
        put(if band { HWND_TOPMOST } else { HWND_NOTOPMOST });
    }
    let next = above();
    if next != over && !next.is_null() && on_top(next) == band {
        put(next);
    }
}

/// Creates, redraws, moves or removes the overlay window to match the settings.
fn update_overlay() {
    let Some((main, over, game)) = with(|s| (s.main, s.over, s.game)) else { return };
    // The overlay is as large as the game's screen asks for.
    let home = if game.is_null() { main } else { game };
    let k = scale(home);
    let drawn = with(|s| {
        let cfg = s.app.cfg();
        if !s.app.overlay_on() {
            return None;
        }
        let plan = Plan::new(cfg, &s.app.live)?;
        let mut c = plan.draw(cfg, &s.app.live, cfg.size as f32, k);
        let mut alpha = cfg.seen as u32 * 255 / 100;
        if s.app.unlocked {
            let all = Rect::new(0.0, 0.0, c.w as f32 / k, c.h as f32 / k);
            c.frame(all, 3.0, 1.0, 0xffffff);
            alpha = 255;
        }
        Some((c, alpha as u8, cfg.x as i32, cfg.y as i32, s.app.unlocked))
    });
    let drawn = drawn.flatten();
    let inside = with(|s| {
        let margin = (MARGIN * k) as i32;
        let picture = drawn.as_ref().map(|d| Picture { px: &d.0.px, w: d.0.w, h: d.0.h, alpha: d.1, x: d.2, y: d.3, margin });
        s.hook.update(&mut s.app, s.game, picture)
    });
    unsafe {
        let Some((c, alpha, x, y, unlocked)) = drawn.filter(|_| inside != Some(true)) else {
            if !over.is_null() {
                with(|s| s.over = ptr::null_mut());
                DestroyWindow(over);
            }
            return;
        };
        let mut look = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        if !unlocked {
            look |= WS_EX_TRANSPARENT; // Clicks go to the game.
        }
        let hwnd = if over.is_null() {
            let new = CreateWindowExW(
                look | WS_EX_TOPMOST, OVER, w!("Cal - PerfDiag overlay"), WS_POPUP, 0, 0, 1, 1,
                ptr::null_mut(), ptr::null_mut(), GetModuleHandleW(ptr::null()), ptr::null(),
            );
            with(|s| s.over = new);
            new
        } else {
            let old = GetWindowLongPtrW(over, GWL_EXSTYLE) as u32;
            // Only `stack` decides about being on top.
            if old & !WS_EX_TOPMOST != look {
                SetWindowLongPtrW(over, GWL_EXSTYLE, (look | old & WS_EX_TOPMOST) as isize);
            }
            over
        };
        let r = stage(game, main);
        let m = (MARGIN * k) as i32;
        let to = POINT { x: place(r.left, r.right, c.w, m, x), y: place(r.top, r.bottom, c.h, m, y) };

        let dc = CreateCompatibleDC(ptr::null_mut());
        let mut bits = ptr::null_mut();
        let picture = CreateDIBSection(dc, &bitmap(c.w, c.h), DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
        if !picture.is_null() {
            ptr::copy_nonoverlapping(c.px.as_ptr(), bits.cast(), c.px.len());
            let old = SelectObject(dc, picture);
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let size = SIZE { cx: c.w, cy: c.h };
            let from = POINT { x: 0, y: 0 };
            UpdateLayeredWindow(hwnd, ptr::null_mut(), &to, &size, dc, &from, 0, &blend, ULW_ALPHA);
            SelectObject(dc, old);
            DeleteObject(picture);
        }
        DeleteDC(dc);
        stack(hwnd, game, unlocked || game.is_null() || in_use(game));
        if IsWindowVisible(hwnd) == 0 {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

fn point(l: LPARAM) -> POINT {
    POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 }
}

fn held(key: VIRTUAL_KEY) -> bool {
    (unsafe { GetKeyState(key as i32) }) < 0
}

fn key_of(vk: u16) -> Option<Key> {
    Some(match vk {
        VK_TAB if held(VK_SHIFT) => Key::BackTab,
        VK_TAB => Key::Tab,
        VK_RETURN => Key::Enter,
        VK_SPACE => Key::Space,
        VK_ESCAPE => Key::Escape,
        VK_LEFT => Key::Left,
        VK_RIGHT => Key::Right,
        VK_UP => Key::Up,
        VK_DOWN => Key::Down,
        VK_HOME => Key::Home,
        VK_END => Key::End,
        VK_DELETE => Key::Delete,
        VK_BACK => Key::Backspace,
        _ => return None,
    })
}

unsafe extern "system" fn main_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let k = scale(hwnd);
        let at = point(lp);
        let (x, y) = (at.x as f32 / k, at.y as f32 / k);
        match msg {
            // The whole window is ours to draw, including the title bar.
            WM_NCCALCSIZE if wp != 0 => return 0,
            WM_NCHITTEST => {
                let mut p = at;
                let mut r: RECT = mem::zeroed();
                ScreenToClient(hwnd, &mut p);
                GetClientRect(hwnd, &mut r);
                let (x, y) = (p.x as f32 / k, p.y as f32 / k);
                let on_control = with(|s| s.app.hit(x, y).is_some()).unwrap_or(false);
                return match () {
                    _ if y >= r.bottom as f32 / k - 5.0 => HTBOTTOM,
                    _ if y < 38.0 && !on_control => HTCAPTION,
                    _ => HTCLIENT,
                } as LRESULT;
            }
            WM_GETMINMAXINFO => {
                let info = &mut *(lp as *mut MINMAXINFO);
                let wide = (WIDTH * k).round() as i32;
                info.ptMinTrackSize = POINT { x: wide, y: (MIN_HEIGHT * k) as i32 };
                info.ptMaxTrackSize = POINT { x: wide, y: 32000 };
                return 0;
            }
            WM_DPICHANGED => {
                let r = &*(lp as *const RECT);
                let new = (wp & 0xffff) as f32 / 96.0;
                let tall = with(|s| s.app.opts.height as f32).unwrap_or(HEIGHT);
                let (w, h) = ((WIDTH * new).round() as i32, (tall * new).round() as i32);
                SetWindowPos(hwnd, ptr::null_mut(), r.left, r.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                InvalidateRect(hwnd, ptr::null(), 0);
                update_overlay();
                return 0;
            }
            WM_SIZE if wp == SIZE_MINIMIZED as usize => {
                // Nothing is drawn while minimised, so give the memory back.
                SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
                return 0;
            }
            WM_SIZE => {
                InvalidateRect(hwnd, ptr::null(), 0);
                return 0;
            }
            WM_EXITSIZEMOVE => {
                let mut r: RECT = mem::zeroed();
                GetWindowRect(hwnd, &mut r);
                with(|s| {
                    s.app.opts.at = Some((r.left, r.top));
                    s.app.opts.height = ((r.bottom - r.top) as f32 / k).round() as u16;
                    s.app.wheel(0.0, 0.0, 0.0);
                });
                save();
                update_overlay();
                return 0;
            }
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                paint(hwnd);
                return 0;
            }
            WM_MOUSEMOVE => {
                let track = with(|s| {
                    s.app.pointer_move(x, y);
                    !mem::replace(&mut s.tracking, true)
                });
                if track == Some(true) {
                    let size = size_of::<TRACKMOUSEEVENT>() as u32;
                    let mut t = TRACKMOUSEEVENT { cbSize: size, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    TrackMouseEvent(&mut t);
                }
                settle();
                return 0;
            }
            WM_MOUSELEAVE => {
                with(|s| {
                    s.tracking = false;
                    s.app.pointer_left();
                });
                settle();
                return 0;
            }
            WM_LBUTTONDOWN => {
                SetCapture(hwnd);
                with(|s| s.app.pointer_down(x, y));
                settle();
                return 0;
            }
            WM_LBUTTONUP => {
                let theme = with(|s| s.app.light());
                with(|s| s.app.pointer_up(x, y));
                ReleaseCapture();
                if with(|s| s.app.light()) != theme {
                    dress(hwnd);
                }
                save();
                settle();
                return 0;
            }
            WM_CAPTURECHANGED => {
                with(|s| {
                    s.app.press = None;
                    s.app.wants.draw = true;
                });
                settle();
                return 0;
            }
            WM_MOUSEWHEEL => {
                let mut p = at;
                ScreenToClient(hwnd, &mut p);
                let by = -((wp >> 16) as i16 as f32) / 120.0 * 60.0;
                with(|s| s.app.wheel(p.x as f32 / k, p.y as f32 / k, by));
                settle();
                return 0;
            }
            WM_SETCURSOR if lp & 0xffff == HTCLIENT as isize => {
                let hover = with(|s| s.app.press.or(s.app.hover)).flatten();
                let shape = match hover {
                    None | Some(Act::Nothing | Act::Scroll) => IDC_ARROW,
                    Some(Act::Move) => IDC_SIZEALL,
                    Some(Act::Grip(_)) => IDC_SIZENS,
                    Some(Act::Name | Act::Search) => IDC_IBEAM,
                    _ => IDC_HAND,
                };
                SetCursor(LoadCursorW(ptr::null_mut(), shape));
                return 1;
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let vk = wp as u16;
                let mods = u8::from(held(VK_MENU)) | u8::from(held(VK_CONTROL)) << 1 | u8::from(held(VK_SHIFT)) << 2;
                let used = with(|s| s.app.listen(Shortcut { mods, key: vk as u8 })) == Some(true);
                if !used && msg == WM_SYSKEYDOWN {
                    return DefWindowProcW(hwnd, msg, wp, lp);
                }
                if let (false, Some(key)) = (used, key_of(vk)) {
                    let theme = with(|s| s.app.light());
                    with(|s| s.app.key(key));
                    if with(|s| s.app.light()) != theme {
                        dress(hwnd);
                    }
                }
                save();
                settle();
                return 0;
            }
            WM_CHAR => {
                if let Some(c) = char::from_u32(wp as u32) {
                    with(|s| s.app.type_char(c));
                    settle();
                }
                return 0;
            }
            NEWS => {
                hear(hwnd);
                return 0;
            }
            WM_HOTKEY => {
                with(|s| {
                    let pressed = s.app.opts.keys.get(wp).copied();
                    if pressed.is_some_and(|p| s.app.listen(p)) {
                        return;
                    }
                    match wp {
                        0 => s.app.show_key(),
                        1 => s.app.next_preset(),
                        _ => s.app.toggle_lock(),
                    }
                });
                save();
                settle();
                return 0;
            }
            WM_SETTINGCHANGE => {
                let light = system_light();
                with(|s| {
                    s.app.system_light = light;
                    s.app.wants.draw = true;
                });
                dress(hwnd);
                settle();
                return 0;
            }
            WM_DISPLAYCHANGE => {
                update_overlay();
                return 0;
            }
            // Asked to close while already hidden, for example by Task Manager, it really closes.
            WM_CLOSE if IsWindowVisible(hwnd) != 0 && with(|s| s.app.opts.tray) == Some(true) => {
                hide(hwnd);
                return 0;
            }
            ASKED => {
                with(|s| {
                    let found = s.asked.lock().unwrap_or_else(PoisonError::into_inner).take();
                    if let Some(found) = found {
                        s.app.update = found;
                        s.app.wants.draw = true;
                    }
                    let said = s.steam.lock().unwrap_or_else(PoisonError::into_inner).take();
                    if let Some((number, answer)) = said {
                        s.app.steam_said(number, answer);
                    }
                });
                settle();
                return 0;
            }
            SHOW => {
                unhide(hwnd);
                return 0;
            }
            QUIT => {
                DestroyWindow(hwnd);
                return 0;
            }
            TRAY => {
                match lp as u32 {
                    WM_LBUTTONUP => unhide(hwnd),
                    WM_RBUTTONUP => tray_menu(hwnd),
                    _ => {}
                }
                return 0;
            }
            _ if with(|s| s.taskbar) == Some(msg) => {
                if IsWindowVisible(hwnd) == 0 {
                    tray(hwnd, true);
                }
                return 0;
            }
            // Any program can send this, so it is only taken for what is in `Command`.
            _ if with(|s| s.remote.message) == Some(msg) => {
                if with(|s| remote::obey(&mut s.app, wp)) == Some(true) {
                    come_up(hwnd);
                }
                save();
                settle();
                return 0;
            }
            WM_DESTROY => {
                tray(hwnd, false);
                with(|s| s.remote.close());
                save();
                // Closing capture waits for the recording to be saved.
                drop(with(|s| s.capture.take()));
                with(|s| s.hook.stop());
                let over = with(|s| mem::replace(&mut s.over, ptr::null_mut()));
                if let Some(over) = over.filter(|o| !o.is_null()) {
                    DestroyWindow(over);
                }
                PostQuitMessage(0);
                return 0;
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

/// Only gets mouse messages while the overlay is unlocked.
unsafe extern "system" fn over_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
            WM_LBUTTONDOWN => {
                SetCapture(hwnd);
                with(|s| s.grab = Some(point(lp)));
                return 0;
            }
            WM_MOUSEMOVE => {
                let Some(Some((grab, game, main))) = with(|s| s.grab.map(|g| (g, s.game, s.main))) else { return 0 };
                let (mut cursor, mut own): (POINT, RECT) = mem::zeroed();
                GetCursorPos(&mut cursor);
                GetWindowRect(hwnd, &mut own);
                let r = stage(game, main);
                let m = (MARGIN * scale(if game.is_null() { main } else { game })) as i32;
                let part = |v: i32, low: i32, high: i32, size: i32| {
                    (v - low - m) as f32 / (high - low - 2 * m - size).max(1) as f32
                };
                let x = part(cursor.x - grab.x, r.left, r.right, own.right - own.left);
                let y = part(cursor.y - grab.y, r.top, r.bottom, own.bottom - own.top);
                with(|s| s.app.move_to(x, y));
                settle();
                return 0;
            }
            WM_LBUTTONUP | WM_CAPTURECHANGED => {
                if with(|s| s.grab.take()).flatten().is_some() {
                    ReleaseCapture();
                    save();
                }
                return 0;
            }
            WM_SETCURSOR => {
                SetCursor(LoadCursorW(ptr::null_mut(), IDC_SIZEALL));
                return 1;
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

/// Runs the real window procedure on a window that is never shown, for tests of what other
/// programs send. It has a class of its own, so it is not mistaken for a running copy of the app.
#[cfg(test)]
pub mod testing {
    use super::*;

    thread_local!(static COMMANDS: RefCell<Vec<usize>> = const { RefCell::new(vec![]) });

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if with(|s| s.remote.message) == Some(msg) {
            COMMANDS.with(|c| c.borrow_mut().push(wp));
            if wp == shared::Command::Open as usize {
                return 0; // It would come up in front of whoever is at the PC.
            }
        }
        unsafe { main_proc(hwnd, msg, wp, lp) }
    }

    pub fn open(class: &str, app: App) -> HWND {
        let name = shared::wide(class);
        unsafe {
            let mut c: WNDCLASSEXW = mem::zeroed();
            c.cbSize = size_of::<WNDCLASSEXW>() as u32;
            c.hInstance = GetModuleHandleW(ptr::null());
            c.lpfnWndProc = Some(proc);
            c.lpszClassName = name.as_ptr();
            RegisterClassExW(&c);
            let hwnd = CreateWindowExW(
                0, name.as_ptr(), ptr::null(), WS_POPUP, 0, 0, 1, 1,
                ptr::null_mut(), ptr::null_mut(), c.hInstance, ptr::null(),
            );
            assert!(!hwnd.is_null());
            let shell = Shell {
                saved: app.saved_text(), app, main: hwnd, over: ptr::null_mut(), grab: None, tracking: false, capture: None,
                sessions: vec![], game: ptr::null_mut(), hook: Hook::default(), claimed: false,
                taskbar: 0, remote: Remote::new(class),
                asked: Arc::default(),
                steam: Arc::default(),
            };
            SHELL.with(|s| *s.borrow_mut() = Some(shell));
            settle();
            hwnd
        }
    }

    /// Changes the state, as news or a click would.
    pub fn change<T>(f: impl FnOnce(&mut App) -> T) -> T {
        let done = with(|s| f(&mut s.app)).unwrap();
        settle();
        done
    }

    /// Handles the messages that are waiting. Returns the commands that came in since the last time.
    pub fn pump() -> Vec<usize> {
        unsafe {
            let mut msg: MSG = mem::zeroed();
            while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
        }
        COMMANDS.with(|c| mem::take(&mut *c.borrow_mut()))
    }

    pub fn close(hwnd: HWND) {
        unsafe { DestroyWindow(hwnd) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shows what the guesses go by on this PC.
    #[test]
    #[ignore]
    fn this_pc_is_known() {
        let pc = this_pc();
        println!("{pc:?}");
        assert!(!pc.cards.is_empty() && pc.screen.0 > 0);
    }

    #[test]
    fn the_plugin_looks_for_the_right_window() {
        let own = unsafe { std::slice::from_raw_parts(MAIN, shared::WINDOW.len() + 1) };
        assert_eq!(own, shared::wide(shared::WINDOW));
    }

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    fn sides(r: RECT) -> [i32; 4] {
        [r.left, r.top, r.right, r.bottom]
    }

    #[test]
    fn the_overlay_stays_in_the_part_of_the_game_that_is_on_screen() {
        let screen = rect(0, 0, 1920, 1080);
        let room = |game| sides(room(game, screen));
        assert_eq!(room(rect(88, 111, 1352, 831)), [88, 111, 1352, 831], "a windowed game");
        assert_eq!(room(screen), [0, 0, 1920, 1080], "a borderless game");
        assert_eq!(room(rect(-300, 700, 980, 1420)), [0, 700, 980, 1080], "partly off screen");
        assert_eq!(room(rect(0, 0, 0, 0)), [0, 0, 1920, 1080], "a window that has just gone");
        assert_eq!(room(rect(2000, 0, 3000, 900)), [0, 0, 1920, 1080], "not on this screen");
    }

    /// An empty window far off screen, so nobody sees the tests.
    fn window(top: bool) -> HWND {
        let look = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | if top { WS_EX_TOPMOST } else { 0 };
        let none = ptr::null_mut();
        let new = unsafe { CreateWindowExW(look, w!("Static"), w!(""), WS_POPUP, -9000, -9000, 50, 50, none, none, none, ptr::null()) };
        assert!(!new.is_null());
        new
    }

    /// Of these windows, the first in Windows' own order from top to bottom.
    fn order(of: &[HWND]) -> Vec<usize> {
        let (mut found, mut at) = (vec![], unsafe { GetTopWindow(ptr::null_mut()) });
        while !at.is_null() {
            found.extend(of.iter().position(|w| *w == at));
            at = unsafe { GetWindow(at, GW_HWNDNEXT) };
        }
        found
    }

    #[test]
    fn a_window_that_covers_the_game_covers_the_overlay_too() {
        let (game, other, over) = (window(false), window(false), window(true));
        let all = [over, other, game];
        // A program in the background may not use HWND_TOP, so this goes by way of the topmost ones.
        let raise = |w: HWND| unsafe {
            for to in [HWND_TOPMOST, HWND_NOTOPMOST] {
                SetWindowPos(w, to, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        };
        raise(game);
        raise(other);
        stack(over, game, true);
        assert_eq!(order(&all), [0, 1, 2], "over everything while playing");
        for _ in 0..3 {
            stack(over, game, false);
            assert_eq!(order(&all), [1, 0, 2], "between the game and the window over it");
        }
        raise(game);
        stack(over, game, false);
        assert_eq!(order(&all), [0, 2, 1], "the game is over the other window again");
        stack(over, game, true);
        raise(other);
        assert_eq!(order(&all), [0, 1, 2]);
        unsafe { SetWindowPos(game, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        stack(over, game, false);
        assert_eq!(order(&all), [0, 2, 1], "a game that is always on top keeps its overlay");
        all.into_iter().for_each(|w| _ = unsafe { DestroyWindow(w) });
    }

    #[test]
    fn a_minimised_or_closed_game_is_out_of_view() {
        let game = window(false);
        assert!(!in_view(game), "hidden");
        unsafe { ShowWindow(game, SW_SHOWNOACTIVATE) };
        assert!(in_view(game));
        unsafe { ShowWindow(game, SW_SHOWMINNOACTIVE) };
        assert!(!in_view(game), "minimised");
        unsafe { ShowWindow(game, SW_SHOWNOACTIVATE) };
        assert!(in_view(game), "and brought back");
        unsafe { DestroyWindow(game) };
        assert!(!in_view(game) && !in_view(ptr::null_mut()));
    }

    #[test]
    fn the_overlay_is_placed_across_the_room_it_has() {
        let at = |percent| place(100, 1100, 200, 8, percent);
        assert_eq!([0, 50, 100].map(at), [108, 500, 892]);
        assert_eq!(place(100, 250, 200, 8, 100), 108, "too wide, so it starts at the left");
    }
}
