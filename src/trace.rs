// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Frame times from Windows' own graphics events. The game is never opened or changed for this:
//! Windows writes these events itself, and this only listens.
use std::{
    mem, ptr,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_ACCESS_DENIED, ERROR_SUCCESS},
        System::{Diagnostics::Etw::*, Performance::*},
    },
    core::{GUID, PCWSTR, w},
};

const NAME: PCWSTR = w!("Cal-PerfDiag frames");

const DXGI: GUID = GUID::from_u128(0xca11c036_0102_4a2d_a6ad_f03cfed5d3c9);
const D3D9: GUID = GUID::from_u128(0x783aca0a_790e_4d7f_8451_aa850511c6b9);
const KERNEL: GUID = GUID::from_u128(0x802ec45a_1e99_4b83_9920_87c98277ba9d);

/// Provider, keyword, and the few events that mean "a program handed over a frame".
/// Windows drops every other event before it costs anything.
const SOURCES: [(&GUID, u64, &[u16]); 3] = [
    (&DXGI, 0x2, &[42, 55]),
    (&D3D9, 0x2, &[1]),
    (&KERNEL, 0x800_0000, &[184]),
];

/// A frame that a program finished.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Present {
    pub pid: u32,
    /// Which of the program's outputs it went to. Zero for the kernel's own event, which
    /// every program causes and which is only needed for Vulkan and OpenGL games.
    pub chain: u64,
    /// Performance counter value.
    pub at: i64,
}

#[derive(Default)]
struct Inbox {
    frames: Mutex<Vec<Present>>,
    ended: AtomicBool,
}

/// Far more than arrives between two looks, so a stalled reader cannot use up memory.
const MOST: usize = 200_000;

impl Inbox {
    fn lock(&self) -> MutexGuard<'_, Vec<Present>> {
        self.frames.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Refused {
    /// Windows only gives frame events to an administrator.
    NeedsAdmin,
    Other(u32),
}

/// A running trace. Dropping it stops the trace.
pub struct Trace {
    control: CONTROLTRACE_HANDLE,
    reader: PROCESSTRACE_HANDLE,
    thread: Option<JoinHandle<()>>,
    inbox: Arc<Inbox>,
}

#[repr(C)]
struct Properties {
    head: EVENT_TRACE_PROPERTIES,
    /// Windows writes the session name here.
    name: [u16; 64],
}

fn properties() -> Properties {
    let mut p: Properties = unsafe { mem::zeroed() };
    p.head.Wnode.BufferSize = size_of::<Properties>() as u32;
    p.head.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
    p.head.Wnode.ClientContext = 1; // Times come from the performance counter.
    p.head.LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
    p.head.BufferSize = 16;
    p.head.MinimumBuffers = 32;
    p.head.MaximumBuffers = 96;
    p.head.FlushTimer = 1;
    p.head.LoggerNameOffset = mem::offset_of!(Properties, name) as u32;
    p
}

pub fn counter() -> i64 {
    let mut t = 0;
    unsafe { QueryPerformanceCounter(&mut t) };
    t
}

pub fn frequency() -> i64 {
    let mut f = 0;
    unsafe { QueryPerformanceFrequency(&mut f) };
    f.max(1)
}

/// Picks the frames out of the events. `None` for anything else.
fn decode(provider: &GUID, id: u16, pid: u32, at: i64, data: &[u8]) -> Option<Present> {
    let source = SOURCES.iter().position(|s| same(s.0, provider) && s.2.contains(&id))?;
    if source == 2 {
        return Some(Present { pid, chain: 0, at });
    }
    let chain = u64::from_le_bytes(data.get(..8)?.try_into().ok()?);
    let flags = u32::from_le_bytes(data.get(8..12)?.try_into().ok()?);
    // DXGI_PRESENT_TEST only asks whether the window can be seen. Nothing is shown.
    let test = source == 0 && flags & 1 != 0;
    (!test && chain != 0).then_some(Present { pid, chain, at })
}

fn same(a: &GUID, b: &GUID) -> bool {
    (a.data1, a.data2, a.data3, a.data4) == (b.data1, b.data2, b.data3, b.data4)
}

unsafe extern "system" fn on_event(record: *mut EVENT_RECORD) {
    // SAFETY: Windows passes a valid record, and `UserContext` is the inbox given to
    // `OpenTraceW`, which the reading thread keeps alive.
    unsafe {
        let r = &*record;
        let inbox = &*r.UserContext.cast::<Inbox>();
        let data = if r.UserData.is_null() {
            &[]
        } else {
            std::slice::from_raw_parts(r.UserData.cast::<u8>(), r.UserDataLength as usize)
        };
        let h = &r.EventHeader;
        if let Some(p) = decode(&h.ProviderId, h.EventDescriptor.Id, h.ProcessId, h.TimeStamp, data) {
            let mut frames = inbox.lock();
            if frames.len() < MOST {
                frames.push(p);
            }
        }
    }
}

impl Trace {
    pub fn start() -> Result<Self, Refused> {
        unsafe {
            let none = CONTROLTRACE_HANDLE { Value: 0 };
            // A crash can leave the old session running, because Windows owns it. Without admin rights
            // it cannot be stopped, and starting would only say that it already exists.
            if ControlTraceW(none, NAME, &mut properties().head, EVENT_TRACE_CONTROL_STOP) == ERROR_ACCESS_DENIED {
                return Err(Refused::NeedsAdmin);
            }
            let mut control = none;
            let mut p = properties();
            match StartTraceW(&mut control, NAME, &mut p.head) {
                ERROR_SUCCESS => {}
                ERROR_ACCESS_DENIED => return Err(Refused::NeedsAdmin),
                other => return Err(Refused::Other(other)),
            }
            let stop = |error| {
                ControlTraceW(control, ptr::null(), &mut properties().head, EVENT_TRACE_CONTROL_STOP);
                Err(Refused::Other(error))
            };
            for (provider, keyword, events) in SOURCES {
                let error = enable(control, provider, keyword, events);
                if error != ERROR_SUCCESS {
                    return stop(error);
                }
            }

            let inbox = Arc::new(Inbox::default());
            let mut file: EVENT_TRACE_LOGFILEW = mem::zeroed();
            file.LoggerName = NAME.cast_mut();
            file.Anonymous1.ProcessTraceMode =
                PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD | PROCESS_TRACE_MODE_RAW_TIMESTAMP;
            file.Anonymous2.EventRecordCallback = Some(on_event);
            file.Context = Arc::as_ptr(&inbox).cast_mut().cast();
            let reader = OpenTraceW(&mut file);
            if reader.Value == u64::MAX {
                return stop(windows_sys::Win32::Foundation::GetLastError());
            }
            let (kept, handle) = (inbox.clone(), reader.Value);
            let read = move || {
                // Returns once the trace is stopped.
                ProcessTrace(&PROCESSTRACE_HANDLE { Value: handle }, 1, ptr::null(), ptr::null());
                kept.ended.store(true, Ordering::Relaxed);
            };
            match std::thread::Builder::new().stack_size(128 * 1024).spawn(read) {
                Ok(thread) => Ok(Self { control, reader, thread: Some(thread), inbox }),
                Err(_) => {
                    CloseTrace(reader);
                    stop(0)
                }
            }
        }
    }

    /// Moves every frame since the last call into `into`, oldest first.
    /// Returns `false` if something else stopped the trace.
    pub fn take(&self, into: &mut Vec<Present>) -> bool {
        into.clear();
        unsafe { ControlTraceW(self.control, ptr::null(), &mut properties().head, EVENT_TRACE_CONTROL_FLUSH) };
        mem::swap(&mut *self.inbox.lock(), into);
        !self.inbox.ended.load(Ordering::Relaxed)
    }
}

impl Drop for Trace {
    fn drop(&mut self) {
        unsafe {
            ControlTraceW(self.control, ptr::null(), &mut properties().head, EVENT_TRACE_CONTROL_STOP);
            CloseTrace(self.reader);
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

unsafe fn enable(control: CONTROLTRACE_HANDLE, provider: &GUID, keyword: u64, events: &[u16]) -> u32 {
    #[repr(C)]
    struct Filter {
        only: u8,
        spare: u8,
        count: u16,
        ids: [u16; 4],
    }
    let mut filter = Filter { only: 1, spare: 0, count: events.len() as u16, ids: [0; 4] };
    filter.ids[..events.len()].copy_from_slice(events);
    let mut about = EVENT_FILTER_DESCRIPTOR {
        Ptr: (&raw const filter) as u64,
        Size: 4 + 2 * events.len() as u32,
        Type: EVENT_FILTER_TYPE_EVENT_ID,
    };
    unsafe {
        let mut p: ENABLE_TRACE_PARAMETERS = mem::zeroed();
        p.Version = 2;
        p.EnableFilterDesc = &mut about;
        p.FilterDescCount = 1;
        // Level 5 is "everything". The filter above decides what is kept.
        EnableTraceEx2(control, provider, EVENT_CONTROL_CODE_ENABLE_PROVIDER, 5, keyword, 0, 0, &p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(chain: u64, flags: u32) -> Vec<u8> {
        [&chain.to_le_bytes()[..], &flags.to_le_bytes(), &[0; 12]].concat()
    }

    #[test]
    fn only_real_frames_are_kept() {
        let frame = |chain| Some(Present { pid: 7, chain, at: 99 });
        assert_eq!(decode(&DXGI, 42, 7, 99, &data(5, 0)), frame(5));
        assert_eq!(decode(&DXGI, 55, 7, 99, &data(5, 0x200)), frame(5));
        assert_eq!(decode(&DXGI, 42, 7, 99, &data(5, 1)), None, "a test present shows nothing");
        assert_eq!(decode(&D3D9, 1, 7, 99, &data(6, 1)), frame(6));
        assert_eq!(decode(&KERNEL, 184, 7, 99, &[]), frame(0));
        assert_eq!(decode(&KERNEL, 42, 7, 99, &data(5, 0)), None);
        assert_eq!(decode(&DXGI, 43, 7, 99, &data(5, 0)), None);
        assert_eq!(decode(&DXGI, 42, 7, 99, &[1, 2, 3]), None, "a short event is ignored");
    }

    /// Without admin rights Windows must say so, and nothing may be left running.
    #[test]
    fn starting_works_or_says_why() {
        match Trace::start() {
            Ok(t) => assert!(t.take(&mut vec![])),
            Err(why) => assert_eq!(why, Refused::NeedsAdmin),
        }
    }
}
