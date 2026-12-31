// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! What the installer does to this PC: files, shortcuts and the entry in Windows' list of apps.
//! Only files that PerfDiag made are ever deleted.
use crate::{link, shared};
use std::{
    fs, io,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    ptr,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW},
        System::{Registry::*, SystemInformation::GetWindowsDirectoryW, Threading::*},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
static APP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/app.bin"));
static PLUGIN: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/plugin.bin"));
/// Of the app and of its two fonts.
const LICENCE: [&str; 3] =
    [include_str!("../../LICENSE"), include_str!("../../assets/Doto-OFL.txt"), include_str!("../../assets/Tomorrow-OFL.txt")];

const FOLDER: &str = "Cal-PerfDiag";
const EXE: &str = "Cal-PerfDiag.exe";
/// The installer keeps a copy of itself beside the app, which removes it again.
const OWN: &str = "Cal-PerfDiag-Setup.exe";
const KEYS: &str = "Cal-PerfDiag.streamDeckPlugin";
const TERMS: &str = "LICENSE.txt";
const LINK: &str = "Cal - PerfDiag.lnk";
/// The app keeps its settings and recordings here, beside its exe.
const DATA: &str = "Cal-PerfDiag-data";
/// The app puts this into a folder of its own, to draw inside games.
const HOOK: &str = "perfdiag_hook.dll";
const LIST: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Cal-PerfDiag";

/// The places on this PC that are changed. Tests give others.
#[derive(Clone, Debug)]
pub struct Places {
    pub folder: PathBuf,
    pub start: PathBuf,
    pub desktop: PathBuf,
    /// `HKEY_LOCAL_MACHINE`, or the user's own part in tests.
    root: usize,
    list: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Choices {
    pub start: bool,
    pub desktop: bool,
    pub keys: bool,
    /// Only for removing: settings and recordings too.
    pub data: bool,
}

/// What is there already.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Before {
    pub version: Option<String>,
    pub start: bool,
    pub desktop: bool,
    /// Settings and recordings.
    pub data: bool,
}

/// What went wrong, in words that say what to do.
pub type Problem = String;

pub fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    std::os::windows::ffi::OsStrExt::encode_wide(s.as_ref()).chain([0]).collect()
}

fn text(raw: &[u16]) -> String {
    String::from_utf16_lossy(raw.split(|&c| c == 0).next().unwrap_or(&[]))
}

/// Windows is asked for its folders, because environment variables can be changed by anyone.
fn known(which: u32) -> Option<PathBuf> {
    let mut raw = [0u16; 260];
    let found = unsafe { SHGetFolderPathW(ptr::null_mut(), which as i32, ptr::null_mut(), 0, raw.as_mut_ptr()) };
    (found >= 0 && raw[0] != 0).then(|| text(&raw).into())
}

impl Places {
    /// The usual places, or the folder it is in already.
    pub fn new() -> Option<Self> {
        if cfg!(feature = "trial") {
            let top = std::env::temp_dir().join("Cal-PerfDiag-trial");
            let (start, desktop) = (top.join("Start menu"), top.join("Desktop"));
            fs::create_dir_all(&start).and_then(|_| fs::create_dir_all(&desktop)).ok()?;
            let list = r"Software\Cal-PerfDiag-trial".into();
            return Some(Self { folder: top.join(FOLDER), start, desktop, root: HKEY_CURRENT_USER as usize, list });
        }
        let mut p = Self {
            folder: known(CSIDL_PROGRAM_FILES)?.join(FOLDER),
            start: known(CSIDL_COMMON_PROGRAMS)?,
            desktop: known(CSIDL_COMMON_DESKTOPDIRECTORY)?,
            root: HKEY_LOCAL_MACHINE as usize,
            list: LIST.into(),
        };
        if let Some(old) = p.read("InstallLocation").map(PathBuf::from).filter(|f| f.is_absolute() && f.join(EXE).is_file()) {
            p.folder = old;
        }
        Some(p)
    }

    /// Whether this changes the PC. A trial leaves the app that is there alone.
    pub fn real(&self) -> bool {
        self.root == HKEY_LOCAL_MACHINE as usize
    }

    /// Always a folder of its own, so that nothing else can be in it.
    pub fn choose(&mut self, folder: PathBuf) {
        let own = folder.file_name().is_some_and(|n| n.eq_ignore_ascii_case(FOLDER));
        self.folder = if own { folder } else { folder.join(FOLDER) };
    }

    pub fn app(&self) -> PathBuf {
        self.folder.join(EXE)
    }

    pub fn before(&self) -> Before {
        Before {
            version: self.read("DisplayVersion").filter(|_| self.app().is_file()),
            start: self.start.join(LINK).is_file(),
            desktop: self.desktop.join(LINK).is_file(),
            data: self.folder.join(DATA).is_dir(),
        }
    }

    fn read(&self, name: &str) -> Option<String> {
        let (key, name) = (wide(&self.list), wide(name));
        let mut raw = [0u16; 600];
        let mut size = size_of_val(&raw) as u32;
        let result = unsafe {
            RegGetValueW(self.root as HKEY, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, ptr::null_mut(), raw.as_mut_ptr().cast(), &mut size)
        };
        (result == ERROR_SUCCESS).then(|| text(&raw)).filter(|t| !t.is_empty())
    }

    /// Puts PerfDiag in the list of installed apps, where Windows offers to remove it.
    fn register(&self, bytes: u64) -> io::Result<()> {
        let own = self.folder.join(OWN);
        let words = [
            ("DisplayName", "Cal - PerfDiag".to_string()),
            ("DisplayVersion", VERSION.to_string()),
            ("Publisher", "CalLabsAI".to_string()),
            ("URLInfoAbout", "https://github.com/CalLabsAI/Cal-PerfDiag".to_string()),
            ("InstallLocation", self.folder.display().to_string()),
            ("DisplayIcon", self.app().display().to_string()),
            ("UninstallString", format!("\"{}\" --remove", own.display())),
        ];
        let numbers = [("EstimatedSize", (bytes / 1024) as u32), ("NoModify", 1), ("NoRepair", 1)];
        let check = |e: u32| if e == ERROR_SUCCESS { Ok(()) } else { Err(io::Error::from_raw_os_error(e as i32)) };
        unsafe {
            let mut key = ptr::null_mut();
            let path = wide(&self.list);
            let none = ptr::null_mut();
            check(RegCreateKeyExW(self.root as HKEY, path.as_ptr(), 0, none, 0, KEY_WRITE, ptr::null(), &mut key, ptr::null_mut()))?;
            let write = || {
                for (name, value) in &words {
                    let (name, value) = (wide(name), wide(value));
                    check(RegSetValueExW(key, name.as_ptr(), 0, REG_SZ, value.as_ptr().cast(), value.len() as u32 * 2))?;
                }
                for (name, value) in &numbers {
                    check(RegSetValueExW(key, wide(name).as_ptr(), 0, REG_DWORD, (&raw const *value).cast(), 4))?;
                }
                Ok(())
            };
            let done = write();
            RegCloseKey(key);
            done
        }
    }
}

/// Writes beside the old file first, so that a full disk or a power cut never leaves half an app.
fn put(folder: &Path, name: &str, data: &[u8]) -> io::Result<()> {
    // Also lets the installed copy of the installer repair the app while it runs itself.
    if fs::read(folder.join(name)).is_ok_and(|old| old == data) {
        return Ok(());
    }
    let (new, to) = (folder.join(format!("{name}.new")), folder.join(name));
    let done = fs::write(&new, data).and_then(|()| fs::rename(&new, &to));
    if done.is_err() {
        let _ = fs::remove_file(&new);
    }
    done
}

fn gone(done: io::Result<()>) -> io::Result<()> {
    done.or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
}

fn say(what: &str) -> impl Fn(io::Error) -> Problem {
    move |e| match e.raw_os_error().map(|c| c as u32) {
        Some(ERROR_SHARING_VIOLATION | ERROR_ACCESS_DENIED | ERROR_USER_MAPPED_FILE) => {
            format!("{what} is in use or locked. Close PerfDiag and try again.")
        }
        Some(ERROR_DISK_FULL | ERROR_HANDLE_DISK_FULL) => "The drive is full. Make some room and try again.".into(),
        Some(code) => format!("{what} failed with Windows error {code}."),
        None => format!("{what} failed."),
    }
}

pub fn install(p: &Places, c: Choices, old: &[PathBuf]) -> Result<(), Problem> {
    if APP.is_empty() && !cfg!(test) {
        return Err("This installer was built without the app in it.".into());
    }
    let own = std::env::current_exe().and_then(fs::read).map_err(say("Reading the installer"))?;
    fs::create_dir_all(&p.folder).map_err(say("The folder"))?;
    put(&p.folder, EXE, APP).map_err(say("PerfDiag"))?;
    put(&p.folder, OWN, &own).map_err(say("The installer"))?;
    put(&p.folder, TERMS, LICENCE.join("\n\n").as_bytes()).map_err(say("The licence"))?;
    if c.keys && !PLUGIN.is_empty() {
        put(&p.folder, KEYS, PLUGIN).map_err(say("The Stream Deck plugin"))?;
    }
    for (wanted, folder) in [(c.start, &p.start), (c.desktop, &p.desktop)] {
        let link = folder.join(LINK);
        if wanted {
            link::create(&link, &p.app(), "Finds out why games stutter").map_err(say("The shortcut"))?;
        } else {
            gone(fs::remove_file(link)).map_err(say("The shortcut"))?;
        }
    }
    p.register((APP.len() + own.len() + PLUGIN.len()) as u64).map_err(say("The list of apps"))?;
    // Nice to have, so it never makes the installing fail.
    if !p.folder.join(DATA).exists()
        && let Some(from) = old.iter().map(|f| f.join(DATA)).find(|d| d.is_dir())
    {
        let _ = carry(&from, &p.folder.join(DATA));
    }
    Ok(())
}

/// Copies the settings and recordings of a copy that was used without installing. The old ones stay.
fn carry(from: &Path, to: &Path) -> io::Result<()> {
    let plain = |f: &Path| {
        const LINKED: u32 = 0x400;
        fs::symlink_metadata(f).is_ok_and(|m| m.is_file() && m.file_attributes() & LINKED == 0)
    };
    fs::create_dir_all(to.join("sessions"))?;
    let settings = from.join("settings.txt");
    if plain(&settings) {
        fs::copy(settings, to.join("settings.txt"))?;
    }
    for f in fs::read_dir(from.join("sessions")).into_iter().flatten().flatten().map(|f| f.path()) {
        if f.extension().is_some_and(|e| e == "cpd") && plain(&f) {
            fs::copy(&f, to.join("sessions").join(f.file_name().unwrap_or_default()))?;
        }
    }
    Ok(())
}

pub fn remove(p: &Places, c: Choices) -> Result<(), Problem> {
    gone(fs::remove_file(p.app())).map_err(say("PerfDiag"))?;
    for link in [p.start.join(LINK), p.desktop.join(LINK)] {
        gone(fs::remove_file(link)).map_err(say("The shortcut"))?;
    }
    for name in [KEYS, TERMS] {
        gone(fs::remove_file(p.folder.join(name))).map_err(say("A file"))?;
    }
    for f in fs::read_dir(&p.folder).into_iter().flatten().flatten().map(|f| f.path()) {
        // A game that still has it loaded keeps it. Then the folder stays too.
        if fs::remove_file(f.join(HOOK)).is_ok() {
            let _ = fs::remove_dir(f);
        }
    }
    if c.data {
        gone(fs::remove_dir_all(p.folder.join(DATA))).map_err(say("The recordings"))?;
    }
    unsafe { RegDeleteTreeW(p.root as HKEY, wide(&p.list).as_ptr()) };
    leave(&p.folder.join(OWN));
    let _ = fs::remove_dir(&p.folder); // Only works when it is empty.
    Ok(())
}

/// Removes the installer's own copy. A program that runs cannot be deleted, but it can be moved
/// away, and Windows then deletes it when it starts the next time.
fn leave(own: &Path) {
    if fs::remove_file(own).is_ok() || !own.exists() {
        return;
    }
    let mut raw = [0u16; 300];
    if unsafe { GetWindowsDirectoryW(raw.as_mut_ptr(), 260) } == 0 {
        return;
    }
    let name = format!("Cal-PerfDiag-{}.old", std::process::id());
    let later = |at: &Path| unsafe { MoveFileExW(wide(at).as_ptr(), ptr::null(), MOVEFILE_DELAY_UNTIL_REBOOT) };
    let temp = if cfg!(feature = "trial") { std::env::temp_dir() } else { PathBuf::from(text(&raw)).join("Temp") };
    let to = temp.join(&name);
    if fs::rename(own, &to).is_ok() {
        later(&to);
        return;
    }
    // It is on another drive. A new name keeps Windows from deleting a later installation, and the
    // folder only goes if it is empty by then.
    let near = own.with_file_name(name);
    if fs::rename(own, &near).is_ok() {
        later(&near);
        later(near.parent().unwrap_or(&near));
    }
}

/// The window of a PerfDiag that is running, or null.
fn window(class: &str) -> HWND {
    unsafe { FindWindowW(wide(class).as_ptr(), ptr::null()) }
}

pub fn running() -> bool {
    !window(shared::WINDOW).is_null()
}

/// Asks PerfDiag to close, which also saves a recording, and waits until it has. Returns its folder.
pub fn close(class: &str) -> Result<Option<PathBuf>, Problem> {
    let window = window(class);
    if window.is_null() {
        return Ok(None);
    }
    unsafe {
        let mut id = 0;
        GetWindowThreadProcessId(window, &mut id);
        let app = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if app.is_null() {
            return Err("PerfDiag did not close. Quit it from the icon by the clock and try again.".into());
        }
        let (mut raw, mut size) = ([0u16; 1000], 1000);
        QueryFullProcessImageNameW(app, 0, raw.as_mut_ptr(), &mut size);
        PostMessageW(window, shared::QUIT, 0, 0);
        let closed = WaitForSingleObject(app, 10_000) == WAIT_OBJECT_0;
        CloseHandle(app);
        if !closed {
            return Err("PerfDiag did not close. Quit it from the icon by the clock and try again.".into());
        }
        Ok(PathBuf::from(text(&raw)).parent().map(Path::to_path_buf))
    }
}

/// Whether the Stream Deck software is there, by the files that it opens.
pub fn has_deck() -> bool {
    !PLUGIN.is_empty()
        && unsafe {
            let mut key = ptr::null_mut();
            let found = RegOpenKeyExW(HKEY_CLASSES_ROOT, w!(".streamDeckPlugin"), 0, KEY_READ, &mut key) == ERROR_SUCCESS;
            if found {
                RegCloseKey(key);
            }
            found
        }
}

/// Opens the plugin as the desktop would, so that the Stream Deck software gets no admin rights.
pub fn add_keys(p: &Places) {
    let mut raw = [0u16; 300];
    let n = unsafe { GetWindowsDirectoryW(raw.as_mut_ptr(), 260) } as usize;
    if n == 0 || n > 260 {
        return;
    }
    let explorer = wide(PathBuf::from(text(&raw)).join("explorer.exe"));
    let file = wide(format!("\"{}\"", p.folder.join(KEYS).display()));
    unsafe { ShellExecuteW(ptr::null_mut(), ptr::null(), explorer.as_ptr(), file.as_ptr(), ptr::null(), SW_SHOWNORMAL) };
}

pub fn open(p: &Places) {
    let (app, folder) = (wide(p.app()), wide(&p.folder));
    unsafe { ShellExecuteW(ptr::null_mut(), w!("open"), app.as_ptr(), ptr::null(), folder.as_ptr(), SW_SHOWNORMAL) };
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Places in the temporary folder and in the user's own part of the registry.
    pub fn places(name: &str) -> (PathBuf, Places) {
        let top = std::env::temp_dir().join(format!("cal-perfdiag-setup-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(top.join("start")).unwrap();
        fs::create_dir_all(top.join("desktop")).unwrap();
        let list = format!(r"Software\Cal-PerfDiag-test-{}-{name}", std::process::id());
        let p = Places {
            folder: top.join("Programs").join(FOLDER),
            start: top.join("start"),
            desktop: top.join("desktop"),
            root: HKEY_CURRENT_USER as usize,
            list,
        };
        (top, p)
    }

    const ALL: Choices = Choices { start: true, desktop: false, keys: true, data: false };

    #[test]
    fn it_installs_updates_and_removes() {
        let (top, p) = places("whole");
        assert_eq!(p.before(), Before::default());
        install(&p, ALL, &[]).unwrap();
        assert!(p.app().is_file() && p.folder.join(OWN).is_file() && p.folder.join(TERMS).is_file());
        assert_eq!(p.before(), Before { version: Some(VERSION.into()), start: true, ..Default::default() });
        assert_eq!(p.read("InstallLocation").unwrap(), p.folder.display().to_string());
        assert_eq!(p.read("UninstallString").unwrap(), format!("\"{}\" --remove", p.folder.join(OWN).display()));
        assert!(!fs::read_dir(&p.folder).unwrap().flatten().any(|f| f.path().extension().is_some_and(|e| e == "new")));

        // What the app itself and the user put there.
        fs::create_dir_all(p.folder.join(DATA).join("sessions")).unwrap();
        fs::write(p.folder.join(DATA).join("settings.txt"), "mine").unwrap();
        fs::create_dir_all(p.folder.join("0.3.0-abc")).unwrap();
        fs::write(p.folder.join("0.3.0-abc").join(HOOK), "dll").unwrap();
        fs::write(p.folder.join("notes.txt"), "not ours").unwrap();
        install(&p, Choices { start: false, desktop: true, ..ALL }, &[]).unwrap();
        assert_eq!(p.before(), Before { version: Some(VERSION.into()), start: false, desktop: true, data: true });
        assert_eq!(fs::read(p.folder.join(DATA).join("settings.txt")).unwrap(), b"mine", "an update keeps the settings");

        remove(&p, ALL).unwrap();
        assert_eq!(p.before(), Before { data: true, ..Default::default() });
        let left: Vec<_> = fs::read_dir(&p.folder).unwrap().flatten().map(|f| f.file_name()).collect();
        assert_eq!(left, [DATA, "notes.txt"], "only the recordings and what is not ours");
        remove(&p, Choices { data: true, ..ALL }).unwrap();
        assert!(!p.folder.join(DATA).exists() && p.folder.join("notes.txt").exists());
        fs::remove_file(p.folder.join("notes.txt")).unwrap();
        remove(&p, ALL).unwrap();
        assert!(!p.folder.exists(), "an empty folder goes too");
        fs::remove_dir_all(top).unwrap();
    }

    #[test]
    fn settings_and_recordings_come_along_once() {
        let (top, p) = places("carry");
        let old = top.join("Downloads");
        fs::create_dir_all(old.join(DATA).join("sessions")).unwrap();
        fs::write(old.join(DATA).join("settings.txt"), "old").unwrap();
        fs::write(old.join(DATA).join("sessions").join("1.cpd"), "game").unwrap();
        fs::write(old.join(DATA).join("sessions").join("other.exe"), "no").unwrap();
        install(&p, ALL, &[top.join("nothing"), old.clone()]).unwrap();
        let data = p.folder.join(DATA);
        assert_eq!(fs::read(data.join("settings.txt")).unwrap(), b"old");
        assert!(data.join("sessions").join("1.cpd").is_file() && !data.join("sessions").join("other.exe").exists());
        assert!(old.join(DATA).join("settings.txt").is_file(), "the old ones stay");
        fs::write(data.join("settings.txt"), "new").unwrap();
        install(&p, ALL, &[old]).unwrap();
        assert_eq!(fs::read(data.join("settings.txt")).unwrap(), b"new", "never over newer ones");
        remove(&p, Choices { data: true, ..ALL }).unwrap();
        fs::remove_dir_all(top).unwrap();
    }

    #[test]
    fn an_app_in_use_is_explained_and_left_whole() {
        use std::os::windows::fs::OpenOptionsExt;
        let (top, p) = places("busy");
        install(&p, ALL, &[]).unwrap();
        let held = fs::OpenOptions::new().read(true).share_mode(0).open(p.app()).unwrap();
        let problem = install(&p, ALL, &[]).unwrap_err();
        assert!(problem.contains("Close PerfDiag"), "{problem}");
        assert!(!p.folder.join(format!("{EXE}.new")).exists());
        assert!(remove(&p, ALL).is_err() && p.before().start, "nothing is half removed");
        drop(held);
        remove(&p, ALL).unwrap();
        fs::remove_dir_all(top).unwrap();
    }

    /// Not a test: a program with a window that closes when it is asked to, as PerfDiag does.
    #[test]
    #[ignore]
    fn stand_in() {
        let Ok(name) = std::env::var("CAL_STAND_IN") else { return };
        unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            unsafe {
                match m {
                    shared::QUIT => _ = DestroyWindow(h),
                    WM_DESTROY => PostQuitMessage(0),
                    _ => return DefWindowProcW(h, m, w, l),
                }
            }
            0
        }
        unsafe {
            let name = wide(name);
            let class = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: name.as_ptr(), ..std::mem::zeroed() };
            RegisterClassW(&class);
            let none = ptr::null_mut();
            CreateWindowExW(0, name.as_ptr(), ptr::null(), 0, 0, 0, 0, 0, none, none, none, ptr::null());
            let mut msg = std::mem::zeroed();
            while GetMessageW(&mut msg, none, 0, 0) > 0 {
                DispatchMessageW(&msg);
            }
        }
    }

    #[test]
    fn a_running_app_is_closed_first() {
        let class = format!("CalPerfDiagStandIn{}", std::process::id());
        assert_eq!(close(&class), Ok(None));
        let exe = std::env::current_exe().unwrap();
        let mut app = std::process::Command::new(&exe)
            .args(["work::tests::stand_in", "--exact", "--ignored"])
            .env("CAL_STAND_IN", &class)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        for _ in 0..200 {
            if !window(&class).is_null() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(close(&class), Ok(exe.parent().map(Path::to_path_buf)));
        assert!(app.wait().unwrap().success());
    }

    #[test]
    fn the_folder_is_always_its_own() {
        let (top, mut p) = places("folder");
        p.choose(r"D:\Games".into());
        assert_eq!(p.folder, Path::new(r"D:\Games\Cal-PerfDiag"));
        p.choose(r"D:\Games\cal-perfdiag".into());
        assert_eq!(p.folder, Path::new(r"D:\Games\cal-perfdiag"));
        p.choose(r"D:\".into());
        assert_eq!(p.folder, Path::new(r"D:\Cal-PerfDiag"));
        fs::remove_dir_all(top).unwrap();
    }
}
