// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Shortcuts and the dialog that asks for a folder. Windows only has them as COM objects, and windows-sys has no COM interfaces, so the
//! few functions that are needed are described here.
use crate::work::wide;
use std::{
    ffi::c_void,
    io,
    path::{Path, PathBuf},
    ptr,
};
use windows_sys::{
    Win32::{
        Foundation::HWND,
        System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize},
    },
    core::GUID,
};

const SHELL_LINK: GUID = GUID::from_u128(0x00021401_0000_0000_c000_000000000046);
const I_SHELL_LINK: GUID = GUID::from_u128(0x000214f9_0000_0000_c000_000000000046);
const I_PERSIST_FILE: GUID = GUID::from_u128(0x0000010b_0000_0000_c000_000000000046);

type Object = *mut *const [*const c_void; 21];
type Text = unsafe extern "system" fn(Object, *const u16) -> i32;

/// Places in the tables of functions, counted from the start of `IUnknown`.
const RELEASE: usize = 2;
const SET_ABOUT: usize = 7;
const SET_FOLDER: usize = 9;
const SET_PATH: usize = 20;
const SAVE: usize = 6;

struct Com(Object);

impl Com {
    /// # Safety
    /// `place` must be a function of this object that has the type `F`.
    unsafe fn call<F: Copy>(&self, place: usize) -> F {
        unsafe { std::mem::transmute_copy(&(**self.0)[place]) }
    }
    fn set(&self, place: usize, text: impl AsRef<std::ffi::OsStr>) -> io::Result<()> {
        // SAFETY: only used for the three functions of `IShellLinkW` above, which take one text.
        check(unsafe { self.call::<Text>(place)(self.0, wide(text).as_ptr()) })
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: every COM object has this function at this place.
        unsafe { self.call::<unsafe extern "system" fn(Object) -> u32>(RELEASE)(self.0) };
    }
}

fn check(result: i32) -> io::Result<()> {
    // The lower half of an HRESULT is the ordinary error number.
    if result >= 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(result & 0xffff)) }
}

pub fn create(link: &Path, app: &Path, about: &str) -> io::Result<()> {
    unsafe {
        let ready = CoInitializeEx(ptr::null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        let done = write(link, app, about);
        if ready {
            CoUninitialize();
        }
        done
    }
}

unsafe fn write(link: &Path, app: &Path, about: &str) -> io::Result<()> {
    unsafe {
        let mut at: Object = ptr::null_mut();
        check(CoCreateInstance(&SHELL_LINK, ptr::null_mut(), CLSCTX_INPROC_SERVER, &I_SHELL_LINK, (&raw mut at).cast()))?;
        let shell = Com(at);
        shell.set(SET_PATH, app)?;
        shell.set(SET_ABOUT, about)?;
        shell.set(SET_FOLDER, app.parent().unwrap_or(app))?;
        let mut at: Object = ptr::null_mut();
        type Query = unsafe extern "system" fn(Object, *const GUID, *mut Object) -> i32;
        check(shell.call::<Query>(0)(shell.0, &I_PERSIST_FILE, &mut at))?;
        let file = Com(at);
        type Save = unsafe extern "system" fn(Object, *const u16, i32) -> i32;
        check(file.call::<Save>(SAVE)(file.0, wide(link).as_ptr(), 1))
    }
}

const OPEN_DIALOG: GUID = GUID::from_u128(0xdc1c5a9c_e88a_4dde_a5a1_60f82a20aef7);
const I_FILE_DIALOG: GUID = GUID::from_u128(0x42f85136_db7e_439c_85f1_e4075d135fc8);
const SHOW: usize = 3;
const SET_OPTIONS: usize = 9;
const GET_RESULT: usize = 20;
const GET_NAME: usize = 5;
/// Folders only, and only ones with a path.
const FOLDERS: u32 = 0x20 | 0x40;
const PATH: u32 = 0x8005_8000;

/// Windows' own dialog for a folder. `None` if it was closed without one.
pub fn choose_folder(owner: HWND) -> Option<PathBuf> {
    unsafe {
        let ready = CoInitializeEx(ptr::null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        let folder = ask(owner);
        if ready {
            CoUninitialize();
        }
        folder
    }
}

unsafe fn ask(owner: HWND) -> Option<PathBuf> {
    unsafe {
        let mut at: Object = ptr::null_mut();
        check(CoCreateInstance(&OPEN_DIALOG, ptr::null_mut(), CLSCTX_INPROC_SERVER, &I_FILE_DIALOG, (&raw mut at).cast())).ok()?;
        let dialog = Com(at);
        check(dialog.call::<unsafe extern "system" fn(Object, u32) -> i32>(SET_OPTIONS)(dialog.0, FOLDERS)).ok()?;
        check(dialog.call::<unsafe extern "system" fn(Object, HWND) -> i32>(SHOW)(dialog.0, owner)).ok()?;
        let mut at: Object = ptr::null_mut();
        check(dialog.call::<unsafe extern "system" fn(Object, *mut Object) -> i32>(GET_RESULT)(dialog.0, &mut at)).ok()?;
        let item = Com(at);
        let mut name: *mut u16 = ptr::null_mut();
        check(item.call::<unsafe extern "system" fn(Object, u32, *mut *mut u16) -> i32>(GET_NAME)(item.0, PATH, &mut name)).ok()?;
        let long = (0..).take_while(|&i| *name.add(i) != 0).count();
        let path = String::from_utf16(std::slice::from_raw_parts(name, long)).ok().map(PathBuf::from);
        CoTaskMemFree(name.cast());
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_reads_the_shortcut_back() {
        let link = std::env::temp_dir().join(format!("cal-perfdiag-link-{}.lnk", std::process::id()));
        create(&link, Path::new(r"C:\Windows\explorer.exe"), "Sample text").unwrap();
        let script = format!("$l=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$l.TargetPath;$l.WorkingDirectory;$l.Description", link.display());
        let out = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &script]).output().unwrap();
        let out = String::from_utf8_lossy(&out.stdout).to_lowercase();
        std::fs::remove_file(&link).unwrap();
        assert_eq!(out.lines().collect::<Vec<_>>(), [r"c:\windows\explorer.exe", r"c:\windows", "sample text"]);
        assert!(create(Path::new(r"C:\no such folder\a.lnk"), Path::new("a"), "").is_err());
    }
}
