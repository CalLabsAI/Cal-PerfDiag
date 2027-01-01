// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Reads one page of a site. Only used after the user pressed something that says so.
use std::{mem, ptr};
use windows_sys::{Win32::Networking::WinHttp::*, core::w};

/// Every answer this app asks for is far smaller. More than this is not that answer.
const MOST: usize = 1 << 20;

/// Closes a WinHTTP handle when it goes out of use.
struct Handle(*mut std::ffi::c_void);

impl Handle {
    fn new(h: *mut std::ffi::c_void) -> Option<Self> {
        (!h.is_null()).then_some(Self(h))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// What the site answers, which can take several seconds. `None` if anything goes wrong.
pub fn get(site: &str, path: &str, headers: &str) -> Option<String> {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (site, path, headers) = (wide(site), wide(path), wide(headers));
    unsafe {
        // Sites want a name. They get the app's, without a version.
        let none = ptr::null();
        let session = Handle::new(WinHttpOpen(w!("Cal-PerfDiag"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, none, none, 0))?;
        WinHttpSetTimeouts(session.0, 8000, 8000, 8000, 8000);
        let site = Handle::new(WinHttpConnect(session.0, site.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let request = Handle::new(WinHttpOpenRequest(site.0, w!("GET"), path.as_ptr(), none, none, ptr::null(), WINHTTP_FLAG_SECURE))?;
        if WinHttpSendRequest(request.0, headers.as_ptr(), u32::MAX, ptr::null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(request.0, ptr::null_mut()) == 0
        {
            return None;
        }
        let (mut status, mut size) = (0u32, size_of::<u32>() as u32);
        let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        let read = WinHttpQueryHeaders(request.0, what, none, (&raw mut status).cast(), &mut size, ptr::null_mut());
        if read == 0 || status != 200 {
            return None;
        }
        let (mut all, mut part): (Vec<u8>, [u8; 8192]) = (vec![], mem::zeroed());
        loop {
            let mut got = 0;
            if WinHttpReadData(request.0, part.as_mut_ptr().cast(), part.len() as u32, &mut got) == 0 {
                return None;
            }
            if got == 0 {
                return String::from_utf8(all).ok();
            }
            all.extend(&part[..got as usize]);
            if all.len() > MOST {
                return None;
            }
        }
    }
}
