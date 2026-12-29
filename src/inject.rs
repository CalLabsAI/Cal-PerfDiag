// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Puts the overlay inside a game that has the whole screen to itself, where Windows shows no
//! other window. A small DLL, `perfdiag_hook.dll`, is loaded into the game and draws there.
//!
//! This is the only part of the app that opens a game, and it does so only when all of this is true:
//! the game has the whole screen to itself, the user allowed it for that one game with a click, and
//! no anti-cheat was found on this PC or in the game's folder. There is no way around the last one.
//!
//! The loading is the ordinary, documented kind, and hides from nothing. If Windows refuses, that
//! is reported and nothing else is tried.
use crate::app::App;
use crate::store;
use shared::Header;
use std::{
    collections::VecDeque,
    ffi::c_void,
    fs::{self, File},
    io::{self, Read},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    ptr,
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::*}},
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Security::{Authorization::*, *},
        Storage::FileSystem::FILE_SHARE_READ,
        System::{
            Diagnostics::{Debug::WriteProcessMemory, ToolHelp::*},
            LibraryLoader::{GetModuleHandleW, GetProcAddress},
            Memory::*,
            Services::*,
            SystemInformation::GetTickCount64,
            Threading::*,
        },
        UI::{
            Shell::{CSIDL_PROGRAM_FILES, IsUserAnAdmin, SHGetFolderPathW},
            WindowsAndMessaging::GetWindowThreadProcessId,
        },
    },
    core::w,
};

#[path = "../hook/src/shared.rs"]
#[allow(dead_code)] // Some of it is only for the DLL.
pub mod shared;

/// The DLL. Empty when the app was built without `build.ps1`.
const DLL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/hook.bin"));
const FILE: &str = "perfdiag_hook.dll";

/// How it stands with the overlay inside the game.
#[derive(Clone, Default, PartialEq, Debug)]
pub enum Inside {
    /// Still looking whether it can be offered.
    #[default]
    Checking,
    /// Nothing speaks against it. It starts once the user allows it.
    Ready,
    /// This anti-cheat was found.
    Refused(&'static str),
    Loading,
    /// The overlay is on the game's frames.
    Drawing,
    Impossible(Reason),
}

#[derive(Clone, PartialEq, Debug)]
pub enum Reason {
    /// This app was built without the DLL.
    NotBuilt,
    Bits32,
    /// What the game draws with.
    Api(&'static str),
    /// Windows' error code for opening the game or loading the DLL.
    Windows(u32),
    /// The game's folder holds too much to look through for an anti-cheat.
    Large,
    /// The DLL could not be written or checked.
    File,
    /// The game answered that it did not load the DLL.
    NotLoaded,
    /// Loaded, but no frame came by.
    Silent,
    /// Drawing went wrong, with this code.
    Drawing(u32),
}

impl Reason {
    pub fn text(&self) -> String {
        match self {
            Reason::NotBuilt => "This copy of PerfDiag was built without it.".into(),
            Reason::Bits32 => "This is a 32-bit game, and only 64-bit games are supported.".into(),
            Reason::Api(name) => format!("This game draws with {name}, which is not supported."),
            Reason::Windows(5) => "Windows does not let PerfDiag open this game.".into(),
            Reason::Windows(e) => format!("Windows refused it with error {e}."),
            Reason::Large => "Its folder is too large to check for an anti-cheat.".into(),
            Reason::File => "Its file could not be saved, or was changed by something.".into(),
            Reason::NotLoaded => "The game did not load it.".into(),
            Reason::Silent => "It was loaded, but found no frames to draw on.".into(),
            Reason::Drawing(e) => format!("Drawing failed with code {e:08X}, so it was switched off."),
        }
    }
}

fn error() -> u32 {
    unsafe { GetLastError() }
}

/// A handle that is closed when it is no longer needed.
struct Owned(HANDLE);

// SAFETY: handles belong to the whole program.
unsafe impl Send for Owned {}

impl Owned {
    fn new(handle: HANDLE) -> Result<Self, u32> {
        if handle.is_null() || handle == INVALID_HANDLE_VALUE { Err(error()) } else { Ok(Self(handle)) }
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}

/// Windows' text, up to the zero that ends it.
fn text(raw: &[u16]) -> String {
    String::from_utf16_lossy(raw.split(|c| *c == 0).next().unwrap_or(&[]))
}

/// How the names of programs, services, drivers, DLLs, files and folders of anti-cheats begin.
const GUARDS: [(&str, &str); 40] = [
    ("easyanticheat", "Easy Anti-Cheat"), ("easy anti-cheat", "Easy Anti-Cheat"), ("start_protected_game", "Easy Anti-Cheat"),
    ("battleye", "BattlEye"), ("beservice", "BattlEye"), ("beclient", "BattlEye"), ("bedaisy", "BattlEye"),
    ("vgc.", "Riot Vanguard"), ("vgk.", "Riot Vanguard"), ("vgtray", "Riot Vanguard"), ("vgrl", "Riot Vanguard"),
    ("riot vanguard", "Riot Vanguard"), ("faceit", "FACEIT"), ("randgrid", "Ricochet"), ("atvi-randgrid", "Ricochet"),
    ("ricochet", "Ricochet"), ("gameguard", "nProtect GameGuard"), ("gamemon.des", "nProtect GameGuard"),
    ("gamemon64.des", "nProtect GameGuard"), ("npggsvc", "nProtect GameGuard"), ("npggnt", "nProtect GameGuard"),
    ("xigncode", "XIGNCODE3"), ("xhunter", "XIGNCODE3"), ("x3.xem", "XIGNCODE3"), ("x3_x64.xem", "XIGNCODE3"),
    ("pnkbstr", "PunkBuster"), ("punkbuster", "PunkBuster"), ("pbsvc", "PunkBuster"), ("pbcl.", "PunkBuster"),
    ("eaanticheat", "EA anticheat"), ("mhyprot", "HoYoverse's anti-cheat"), ("hoyokprotect", "HoYoverse's anti-cheat"),
    ("ace-base", "Anti-Cheat Expert"), ("ace-game", "Anti-Cheat Expert"), ("ace-core", "Anti-Cheat Expert"),
    ("sguard", "Anti-Cheat Expert"), ("equ8", "EQU8"), ("blackcipher", "Nexon Game Security"), ("esea", "ESEA"),
    ("ehsvc", "HackShield"),
];

/// Steam does not say which games use its own anti-cheat, so these are the best known.
const VALVE: [&str; 16] = [
    "cs2", "csgo", "cstrike_win64", "hl", "hl2", "hl2_win64", "tf", "tf_win64", "dota2", "deadlock", "left4dead", "left4dead2",
    "gmod", "iw4mp", "iw5mp", "t6mp",
];

/// The anti-cheat that something with this name belongs to.
fn guard(name: &str) -> Option<&'static str> {
    // A service's name has no ending, and is seen as if it had an empty one.
    let name = format!("{}.", name.to_lowercase());
    let known = GUARDS.iter().find(|(start, _)| name.starts_with(start)).map(|g| g.1);
    let any = |parts: &[&str]| parts.iter().any(|p| name.contains(p));
    match known {
        Some(_) => known,
        None if any(&["denuvo anti-cheat", "denuvoanticheat", "denuvo_anti_cheat"]) => Some("Denuvo Anti-Cheat"),
        None if any(&["anticheatexpert"]) => Some("Anti-Cheat Expert"),
        None if name.ends_with("_be.exe.") => Some("BattlEye"),
        None if any(&["anticheat", "anti-cheat", "anti_cheat", "anti cheat"]) => Some("an anti-cheat"),
        None => None,
    }
}

/// Valve's anti-cheat has no files of its own in a game, so its games are known by name.
fn valve(exe: &Path) -> Option<&'static str> {
    let stem = exe.file_stem()?.to_string_lossy().to_lowercase();
    let steam = exe.components().any(|c| c.as_os_str().eq_ignore_ascii_case("steamapps"));
    (steam && VALVE.contains(&stem.as_str())).then_some("Valve Anti-Cheat")
}

/// Folders that hold many games or other things, so the game's own folder is directly in one of them.
const SHELVES: &str = " common games epic|games gog|games ea|games origin|games xboxgames riot|games program|files program|files|(x86) \
    windowsapps desktop downloads documents local locallow roaming appdata public steamapps ";

/// The game's whole folder. The exe is often a few folders deeper, and the anti-cheat beside those.
fn root(exe: &Path) -> &Path {
    let name = |p: &Path| p.file_name().map(|n| format!(" {} ", n.to_string_lossy().to_lowercase().replace(' ', "|")));
    let is_shelf = |p: &Path| match name(p) {
        None => true, // A whole disk.
        Some(n) => SHELVES.contains(&n) || p.parent().and_then(name).is_some_and(|n| n == " users "),
    };
    let folder = exe.parent().unwrap_or(exe);
    let up = folder.ancestors().take(6).find(|p| p.parent().is_none_or(is_shelf));
    // Without a known place to stop, only the exe's own folder is sure to be the game's.
    up.filter(|p| !is_shelf(p)).unwrap_or(folder)
}

/// Looks for an anti-cheat in the game's folder, the nearest folders first. In
/// a folder with more than `most` things it gives up, which is an error and never "nothing found".
fn in_folder(top: &Path, most: usize) -> Result<Option<&'static str>, Reason> {
    const DEEPEST: u8 = 5;
    let (mut left, mut seen) = (VecDeque::from([(top.to_path_buf(), 0)]), 0);
    while let Some((folder, depth)) = left.pop_front() {
        for item in fs::read_dir(folder).into_iter().flatten().flatten() {
            let found = guard(&item.file_name().to_string_lossy());
            seen += 1;
            if found.is_some() {
                return Ok(found);
            }
            if seen > most {
                return Err(Reason::Large);
            }
            if depth < DEEPEST && item.file_type().is_ok_and(|t| t.is_dir()) {
                left.push_back((item.path(), depth + 1));
            }
        }
    }
    Ok(None)
}

/// How many files and folders a game may have. The largest have far fewer.
const MOST: usize = 300_000;

/// Looks through the programs that are running. Not being able to look is an error, and never "nothing found".
fn in_programs() -> Result<Option<&'static str>, u32> {
    unsafe {
        let list = Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0))?;
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..std::mem::zeroed() };
        let mut more = Process32FirstW(list.0, &mut p);
        if more == 0 {
            return Err(error());
        }
        while more != 0 {
            if let Some(found) = guard(&text(&p.szExeFile)) {
                return Ok(Some(found));
            }
            more = Process32NextW(list.0, &mut p);
        }
        Ok(None)
    }
}

/// Looks through the services and drivers that are running. Here too, not being able to look is an error.
fn in_services() -> Result<Option<&'static str>, u32> {
    unsafe {
        let manager = OpenSCManagerW(ptr::null(), ptr::null(), SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE);
        if manager.is_null() {
            return Err(error());
        }
        let kinds = SERVICE_WIN32 | SERVICE_DRIVER;
        let mut raw: Vec<u64> = vec![0; 32 * 1024];
        let found;
        let (mut need, mut count, mut next) = (0, 0, 0);
        loop {
            let size = (raw.len() * 8) as u32;
            let done = EnumServicesStatusExW(
                manager, SC_ENUM_PROCESS_INFO, kinds, SERVICE_ACTIVE, raw.as_mut_ptr().cast(), size, &mut need, &mut count,
                &mut next, ptr::null(),
            );
            let code = if done == 0 { error() } else { 0 };
            let full = code == ERROR_MORE_DATA;
            if done == 0 && !full {
                found = Err(code);
                break;
            }
            let list = std::slice::from_raw_parts(raw.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(), count as usize);
            let name = |p: *const u16| text(std::slice::from_raw_parts(p, (0..).take_while(|&i| *p.add(i) != 0).count()));
            let one = list.iter().find_map(|s| guard(&name(s.lpServiceName)).or_else(|| guard(&name(s.lpDisplayName))));
            if one.is_some() || !full {
                found = Ok(one);
                break;
            }
        }
        CloseServiceHandle(manager);
        found
    }
}

/// Looks through what is loaded in the game. Also says whether PerfDiag's own DLL is there already.
fn in_modules(pid: u32) -> Result<bool, Inside> {
    unsafe {
        let mut list = Err(ERROR_BAD_LENGTH);
        for _ in 0..10 {
            list = Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, pid));
            // It says this when the list changed meanwhile.
            if !matches!(list, Err(ERROR_BAD_LENGTH)) {
                break;
            }
        }
        let list = list.map_err(|e| Inside::Impossible(Reason::Windows(e)))?;
        let mut m = MODULEENTRY32W { dwSize: size_of::<MODULEENTRY32W>() as u32, ..std::mem::zeroed() };
        let (mut more, mut own) = (Module32FirstW(list.0, &mut m), false);
        if more == 0 {
            return Err(Inside::Impossible(Reason::Windows(error())));
        }
        while more != 0 {
            let name = text(&m.szModule);
            if let Some(found) = guard(&name) {
                return Err(Inside::Refused(found));
            }
            own |= name.eq_ignore_ascii_case(FILE);
            more = Module32NextW(list.0, &mut m);
        }
        Ok(own)
    }
}

/// Opens the game, and makes sure that it still is the game and not another program with its old id.
fn open(pid: u32, exe: &str, rights: PROCESS_ACCESS_RIGHTS) -> Result<(Owned, PathBuf), Reason> {
    unsafe {
        let game = Owned::new(OpenProcess(rights | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid)).map_err(Reason::Windows)?;
        let (mut raw, mut length) = ([0u16; 1024], 1024);
        if QueryFullProcessImageNameW(game.0, 0, raw.as_mut_ptr(), &mut length) == 0 {
            return Err(Reason::Windows(error()));
        }
        let path = PathBuf::from(text(&raw));
        if !path.file_name().is_some_and(|n| n.eq_ignore_ascii_case(exe)) {
            return Err(Reason::Windows(ERROR_INVALID_PARAMETER));
        }
        Ok((game, path))
    }
}

/// Whether the overlay can be offered in this game. Only reads names, and changes nothing.
fn check(pid: u32, exe: &str) -> Result<(), Inside> {
    if DLL.is_empty() {
        return Err(Inside::Impossible(Reason::NotBuilt));
    }
    let (game, path) = open(pid, exe, 0).map_err(Inside::Impossible)?;
    let unknown = |code| Inside::Impossible(Reason::Windows(code));
    let running = in_programs().map_err(unknown)?.or(in_services().map_err(unknown)?);
    let known = running.or_else(|| valve(&path)).map_or_else(|| in_folder(root(&path), MOST), |name| Ok(Some(name)));
    if let Some(name) = known.map_err(Inside::Impossible)? {
        return Err(Inside::Refused(name));
    }
    let (mut kind, mut own) = (0, 0);
    // Zero means that the game is of the same kind as Windows itself.
    if unsafe { IsWow64Process2(game.0, &mut kind, &mut own) } == 0 || kind != 0 {
        return Err(Inside::Impossible(Reason::Bits32));
    }
    Ok(())
}

/// Where the DLL goes. With admin rights that has to be a folder that only admins can change, or
/// any program could put something else there to be loaded into games. Program Files is one, and
/// Windows is asked where it is, because an environment variable could be changed too.
fn home() -> Option<PathBuf> {
    unsafe {
        if IsUserAnAdmin() == 0 {
            return store::folder().ok().map(|f| f.join("overlay"));
        }
        let mut raw = [0u16; 260];
        let found = SHGetFolderPathW(ptr::null_mut(), CSIDL_PROGRAM_FILES as i32, ptr::null_mut(), 0, raw.as_mut_ptr());
        (found >= 0).then(|| PathBuf::from(text(&raw)).join("Cal-PerfDiag"))
    }
}

/// Saves the DLL, and checks what is on disk. While the returned file is open, nobody can change it.
fn unpack(home: &Path) -> io::Result<(PathBuf, File)> {
    // A folder for each build, because the DLL of another build may still be in use by a game.
    let sum = DLL.iter().fold(0xcbf2_9ce4_8422_2325u64, |s, b| (s ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3));
    let own = format!("{}-{:08x}", env!("CARGO_PKG_VERSION"), sum as u32);
    let (folder, path) = (home.join(&own), home.join(&own).join(FILE));
    if !fs::read(&path).is_ok_and(|old| old == DLL) {
        fs::create_dir_all(&folder)?;
        fs::write(&path, DLL)?;
    }
    // Left by older versions. One that is still in use stays.
    for old in fs::read_dir(home)?.flatten().filter(|f| *f.file_name() != *own) {
        let _ = fs::remove_file(old.path().join(FILE));
        let _ = fs::remove_dir(old.path());
    }
    let mut file = fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(&path)?;
    let mut now = vec![];
    file.read_to_end(&mut now)?;
    if now != DLL {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok((path, file))
}

/// Asks the game to load the DLL, by starting `LoadLibraryW` as a thread in it.
fn load(game: &Owned, path: &Path) -> Result<(), Reason> {
    let path = wide(path.as_os_str());
    let size = path.len() * 2;
    unsafe {
        let load = GetProcAddress(GetModuleHandleW(w!("kernel32.dll")), c"LoadLibraryW".as_ptr().cast());
        let Some(load) = load else { return Err(Reason::Windows(error())) };
        let at = VirtualAllocEx(game.0, ptr::null(), size, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        if at.is_null() {
            return Err(Reason::Windows(error()));
        }
        let run = || {
            if WriteProcessMemory(game.0, at, path.as_ptr().cast(), size, ptr::null_mut()) == 0 {
                return Err(Reason::Windows(error()));
            }
            // Windows' own DLLs are at the same address in every 64-bit program.
            let start = std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(*mut c_void) -> u32>(load);
            let thread = Owned::new(CreateRemoteThread(game.0, ptr::null(), 0, Some(start), at, 0, ptr::null_mut()));
            let thread = thread.map_err(Reason::Windows)?;
            if WaitForSingleObject(thread.0, 10_000) != WAIT_OBJECT_0 {
                return Ok(false);
            }
            let mut loaded = 0;
            GetExitCodeThread(thread.0, &mut loaded);
            if loaded == 0 { Err(Reason::NotLoaded) } else { Ok(true) }
        };
        let result = run();
        // While the thread still runs, it may still read the path, so then these few bytes stay.
        if !matches!(result, Ok(false)) {
            VirtualFreeEx(game.0, at, 0, MEM_RELEASE);
        }
        result.and_then(|done| if done { Ok(()) } else { Err(Reason::NotLoaded) })
    }
}

/// Everything from the last check to the loaded DLL. `wanted` turns false when the user takes the
/// permission back meanwhile.
fn enter(pid: u32, exe: &str, home: &Path, wanted: &AtomicBool) -> Result<(), Inside> {
    // Again, because an anti-cheat may have started since the first time.
    check(pid, exe)?;
    if in_modules(pid)? {
        return Ok(()); // From an earlier run of the app. It finds this one by itself.
    }
    let rights = PROCESS_CREATE_THREAD | PROCESS_QUERY_INFORMATION | PROCESS_VM_OPERATION | PROCESS_VM_READ | PROCESS_VM_WRITE;
    let (path, _file) = unpack(home).map_err(|_| Inside::Impossible(Reason::File))?;
    let (game, _) = open(pid, exe, rights).map_err(Inside::Impossible)?;
    if !wanted.load(SeqCst) {
        return Err(Inside::Ready);
    }
    load(&game, &path).map_err(Inside::Impossible)
}

/// The overlay as it should be on the screen.
pub struct Picture<'a> {
    pub px: &'a [u32],
    pub w: i32,
    pub h: i32,
    /// From 0 to 255, for the whole picture.
    pub alpha: u8,
    /// Its place from 0 to 100, and the space to the edge in pixels.
    pub x: i32,
    pub y: i32,
    pub margin: i32,
}

/// The memory that the DLL reads the picture from.
struct Section {
    _handle: Owned,
    base: *mut c_void,
}

impl Section {
    /// Makes the memory for one game. Only admins and the user who runs the game can open it.
    fn new(pid: u32) -> Result<Section, u32> {
        unsafe {
            let game = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid))?;
            let user = user(&game)?;
            // Full rights for admins and Windows, and reading and writing for the user. The last part
            // lets the game in although it has fewer rights than this app.
            let rules = format!("D:P(A;;GA;;;BA)(A;;GA;;;SY)(A;;0x7;;;{user})S:(ML;;NW;;;ME)\0");
            let rules: Vec<u16> = rules.encode_utf16().collect();
            let mut who = ptr::null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(rules.as_ptr(), 1, &mut who, ptr::null_mut()) == 0 {
                return Err(error());
            }
            let who_ = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: who, bInheritHandle: 0 };
            let name = shared::name(pid);
            let made = CreateFileMappingW(INVALID_HANDLE_VALUE, &who_, PAGE_READWRITE, 0, shared::SIZE as u32, name.as_ptr());
            let e = error();
            LocalFree(who);
            let handle = Owned::new(made).map_err(|_| e)?;
            if e == ERROR_ALREADY_EXISTS {
                // Not made here. After a restart of the app the DLL lets go of the old one in a moment.
                return Err(e);
            }
            let base = MapViewOfFile(handle.0, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, shared::SIZE).Value;
            if base.is_null() {
                return Err(error());
            }
            Ok(Section { _handle: handle, base })
        }
    }

    fn head(&self) -> &Header {
        // SAFETY: the view is large enough, and every field is an atomic.
        unsafe { &*self.base.cast::<Header>() }
    }

    /// Says that the app is there, and shows a new picture or none.
    fn put(&self, picture: Option<&Picture>) {
        let head = self.head();
        head.beat.store(unsafe { GetTickCount64() }, Relaxed);
        let size = picture.and_then(|p| shared::pixels(p.w.max(0) as u32, p.h.max(0) as u32).filter(|n| *n == p.px.len()));
        if let (Some(p), Some(_)) = (picture, size) {
            let turn = head.turn.load(Relaxed);
            head.turn.store(turn.wrapping_add(1) | 1, SeqCst);
            let to = unsafe { self.base.byte_add(shared::PICTURE).cast::<u32>() };
            for (i, px) in p.px.iter().enumerate() {
                // SAFETY: `pixels` made sure that this many fit.
                unsafe { to.add(i).write_volatile(faded(*px, p.alpha)) };
            }
            for (to, v) in [(&head.width, p.w), (&head.height, p.h), (&head.x, p.x), (&head.y, p.y), (&head.margin, p.margin)] {
                to.store(v.max(0) as u32, Relaxed);
            }
            head.turn.store((turn.wrapping_add(1) | 1).wrapping_add(1), SeqCst);
        }
        head.on.store(u32::from(size.is_some()), Relaxed);
        head.ready.store(shared::READY, Release);
    }
}

impl Drop for Section {
    fn drop(&mut self) {
        // Tells the DLL to stop right away, instead of after the silence.
        self.head().on.store(0, Relaxed);
        unsafe { UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.base }) };
    }
}

/// The user who runs the game, as Windows writes it in rules.
unsafe fn user(game: &Owned) -> Result<String, u32> {
    unsafe {
        let mut token = ptr::null_mut();
        if OpenProcessToken(game.0, TOKEN_QUERY, &mut token) == 0 {
            return Err(error());
        }
        let token = Owned::new(token)?;
        let (mut raw, mut size) = ([0u64; 32], 0);
        if GetTokenInformation(token.0, TokenUser, raw.as_mut_ptr().cast(), size_of_val(&raw) as u32, &mut size) == 0 {
            return Err(error());
        }
        let mut name = ptr::null_mut();
        if ConvertSidToStringSidW((*raw.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut name) == 0 {
            return Err(error());
        }
        let user = text(std::slice::from_raw_parts(name, (0..).take_while(|&i| *name.add(i) != 0).count()));
        LocalFree(name.cast());
        Ok(user)
    }
}

/// One dot of the picture with the alpha of the whole picture worked in.
fn faded(px: u32, alpha: u8) -> u32 {
    let part = |shift: u32| ((px >> shift & 255) * u32::from(alpha) + 127) / 255 << shift;
    part(0) | part(8) | part(16) | part(24)
}

/// Time for the first frame to come by after loading. A game can take a while to start its menus.
const PATIENCE: Duration = Duration::from_secs(8);

/// The overlay inside the current game.
#[derive(Default)]
pub struct Hook {
    /// The game's id. Zero when there is none.
    pid: u32,
    section: Option<Section>,
    /// What the thread that checks or loads found out.
    news: Arc<Mutex<Option<Inside>>>,
    /// Whether the overlay is still wanted in this game, for the thread that loads it.
    wanted: Arc<AtomicBool>,
    /// Whether loading was started, and whether the DLL is in.
    asked: bool,
    loaded: bool,
    /// Since when the DLL should be drawing.
    waiting: Option<Instant>,
}

impl Hook {
    /// Brings everything in line with the app, twice a second. `picture` is what the overlay window
    /// would show now. Returns whether the DLL shows it, so that the window is not needed.
    pub fn update(&mut self, app: &mut App, window: HWND, picture: Option<Picture>) -> bool {
        if !app.alone() {
            self.wanted.store(false, SeqCst);
            if app.live.game.is_empty() {
                self.stop();
                app.inside = Inside::Checking;
            } else if let Some(s) = &self.section {
                s.put(None);
            }
            return false;
        }
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(window, &mut pid) };
        if pid != self.pid {
            self.stop();
            self.pid = pid;
            app.inside = Inside::Checking;
            let exe = app.live.exe.clone();
            // Looking through a large game takes a moment.
            self.think(move || check(pid, &exe).err().unwrap_or(Inside::Ready));
        }
        if let Some(news) = self.news.lock().ok().and_then(|mut n| n.take()) {
            if news == Inside::Loading {
                self.loaded = true;
            } else if news == Inside::Ready {
                // Nothing was loaded, so it can start from the beginning.
                (self.asked, self.section) = (false, None);
            }
            app.inside = news;
        }
        // One that starts later, next to a game that was fine before.
        if let Some(name) = app.live.guard {
            app.inside = Inside::Refused(name);
        }
        let refused = matches!(app.inside, Inside::Checking | Inside::Refused(_));
        self.wanted.store(!refused && app.hooked(), SeqCst);
        if refused || !app.hooked() {
            if let Some(s) = &self.section {
                s.put(None);
            }
            if matches!(app.inside, Inside::Loading | Inside::Drawing) {
                app.inside = Inside::Ready;
            }
            return false;
        }
        if !self.asked && app.inside == Inside::Ready {
            self.begin(app, pid);
        }
        let Some(section) = &self.section else { return false };
        section.put(picture.as_ref());
        if !self.loaded {
            return false;
        }
        let shown = section.head().state.load(Acquire) == shared::DRAWING;
        self.waiting = if picture.is_some() { self.waiting.or(Some(Instant::now())) } else { None };
        app.inside = self.status();
        shown
    }

    fn begin(&mut self, app: &mut App, pid: u32) {
        match Section::new(pid) {
            Ok(s) => self.section = Some(s),
            Err(ERROR_ALREADY_EXISTS) => return,
            Err(e) => {
                app.inside = Inside::Impossible(Reason::Windows(e));
                return;
            }
        }
        self.asked = true;
        app.inside = Inside::Loading;
        let exe = app.live.exe.clone();
        let wanted = self.wanted.clone();
        self.think(move || {
            let Some(home) = home() else { return Inside::Impossible(Reason::File) };
            enter(pid, &exe, &home, &wanted).err().unwrap_or(Inside::Loading)
        });
    }

    /// What the DLL says about itself.
    fn status(&self) -> Inside {
        let Some(head) = self.section.as_ref().map(Section::head) else { return Inside::Ready };
        let api = match head.api.load(Relaxed) {
            shared::OPENGL => "OpenGL",
            shared::VULKAN => "Vulkan",
            10 => "Direct3D 10",
            _ => "Direct3D 12",
        };
        let late = self.waiting.is_some_and(|t| t.elapsed() > PATIENCE);
        match head.state.load(Acquire) {
            shared::UNSUPPORTED => Inside::Impossible(Reason::Api(api)),
            shared::FAILED => Inside::Impossible(Reason::Drawing(head.code.load(Relaxed))),
            // It worked, so it will again after a loading screen or when the player comes back.
            _ if head.frames.load(Relaxed) > 0 => Inside::Drawing,
            _ if late => Inside::Impossible(Reason::Silent),
            _ => Inside::Loading,
        }
    }

    /// Runs something slow beside the window. Its answer is picked up by `update`.
    fn think(&self, work: impl FnOnce() -> Inside + Send + 'static) {
        let news = self.news.clone();
        std::thread::spawn(move || {
            let found = work();
            if let Ok(mut n) = news.lock() {
                *n = Some(found);
            }
        });
    }

    /// Lets go of the game. The DLL notices, and goes quiet.
    pub fn stop(&mut self) {
        self.wanted.store(false, SeqCst);
        // A new `news`, so that a thread that is still busy with the old game is not heard.
        *self = Hook::default();
    }
}

#[cfg(test)]
#[path = "inject_test.rs"]
mod tests;
