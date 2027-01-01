// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Which of the files that a game has loaded are at work. Games often load the files of every
//! upscaler and then use one. Windows can note a thousand times a second what each processor core
//! runs, and a file that is only loaded never turns up there. The game is not opened for this.
use std::{
    collections::HashSet,
    mem,
    path::{Path, PathBuf},
    ptr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, INVALID_HANDLE_VALUE, LUID},
        Security::{
            AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, SE_SYSTEM_PROFILE_NAME,
            TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES,
        },
        System::{
            Diagnostics::{Etw::*, ToolHelp::*},
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
    },
    core::{GUID, PCWSTR, w},
};

const NAME: PCWSTR = w!("Cal-PerfDiag samples");
/// How long one look takes. A file at work turns up several times in it, also at a low frame rate.
const LOOK: Duration = Duration::from_millis(1500);

/// Windows' own event about a file in a program, and its event with a sample.
const IMAGE: GUID = GUID::from_u128(0x2cb15d1d_5fc1_11d2_abe1_00a0c911f518);
const PERF: GUID = GUID::from_u128(0xce1dbfb4_137e_4da6_87b0_3f59aa102cbc);

/// Where a file is in the game's memory.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    /// Position in the list of files that was asked about.
    pub file: usize,
    start: u64,
    size: u64,
}

/// What came out of one look.
#[derive(Clone, PartialEq, Debug)]
pub struct Seen {
    /// Stays true until the game loads or frees one of the files.
    pub places: Vec<Place>,
    /// How often each file was at work.
    pub hits: Vec<u32>,
}

#[derive(Clone, PartialEq, Debug)]
enum Event {
    Image { pid: u32, start: u64, size: u64, name: String },
    Sample { thread: u32, at: u64 },
}

/// Reads the two kinds of events. The layouts are in Windows' documentation, as `Image_Load` and `SampledProfile`.
fn decode(provider: &GUID, opcode: u8, data: &[u8]) -> Option<Event> {
    let small = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let large = |at: usize| Some(u64::from_le_bytes(data.get(at..at + 8)?.try_into().ok()?));
    let is = |g: &GUID| (g.data1, g.data2, g.data3, g.data4) == (provider.data1, provider.data2, provider.data3, provider.data4);
    match opcode {
        46 if is(&PERF) => Some(Event::Sample { at: large(0)?, thread: small(8)? }),
        // Loaded just now, or already there when this began.
        10 | 3 if is(&IMAGE) => {
            let wide = data.get(56..)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0);
            Some(Event::Image { start: large(0)?, size: large(8)?, pid: small(16)?, name: String::from_utf16_lossy(&wide.collect::<Vec<_>>()) })
        }
        _ => None,
    }
}

/// Windows names drives in its own way here, such as `\Device\HarddiskVolume3`, so only the rest is compared.
fn same_file(path: &Path, name: &str) -> bool {
    let path = path.to_string_lossy().to_lowercase();
    let rest = path.split_once(':').map_or(path.as_str(), |p| p.1);
    rest.len() > 1 && name.to_lowercase().ends_with(rest)
}

fn count(files: usize, places: &[Place], samples: &[u64]) -> Vec<u32> {
    let mut hits = vec![0; files];
    for at in samples {
        if let Some(p) = places.iter().find(|p| (p.start..p.start + p.size).contains(at)) {
            hits[p.file] += 1;
        }
    }
    hits
}

/// The threads of a program. Windows lists them without the program being opened.
fn threads(pid: u32) -> HashSet<u32> {
    let mut all = HashSet::new();
    // SAFETY: `t` has the size that it says, and the list is closed once.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if list == INVALID_HANDLE_VALUE {
            return all;
        }
        let mut t = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..mem::zeroed() };
        let mut more = Thread32First(list, &mut t);
        while more != 0 {
            if t.th32OwnerProcessID == pid {
                all.insert(t.th32ThreadID);
            }
            more = Thread32Next(list, &mut t);
        }
        CloseHandle(list);
    }
    all
}

/// Windows only takes samples for a program that asks for this right. Admins have it, but switched off.
fn allow() {
    unsafe {
        let mut token: HANDLE = ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &mut token) == 0 {
            return;
        }
        let mut id = LUID { LowPart: 0, HighPart: 0 };
        if LookupPrivilegeValueW(ptr::null(), SE_SYSTEM_PROFILE_NAME, &mut id) != 0 {
            let one = LUID_AND_ATTRIBUTES { Luid: id, Attributes: SE_PRIVILEGE_ENABLED };
            let new = TOKEN_PRIVILEGES { PrivilegeCount: 1, Privileges: [one] };
            AdjustTokenPrivileges(token, 0, &new, 0, ptr::null_mut(), ptr::null_mut());
        }
        CloseHandle(token);
    }
}

struct Inbox {
    pid: u32,
    threads: HashSet<u32>,
    files: Vec<PathBuf>,
    places: Mutex<Vec<Place>>,
    samples: Mutex<Vec<u64>>,
}

impl Inbox {
    fn take(&self, event: Event) {
        match event {
            Event::Sample { thread, at } if self.threads.contains(&thread) => {
                self.samples.lock().unwrap_or_else(|e| e.into_inner()).push(at);
            }
            Event::Image { pid, start, size, name } if pid == self.pid => {
                if let Some(file) = self.files.iter().position(|f| same_file(f, &name)) {
                    self.places.lock().unwrap_or_else(|e| e.into_inner()).push(Place { file, start, size });
                }
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn on_event(record: *mut EVENT_RECORD) {
    // SAFETY: Windows passes a valid record, and `UserContext` is the inbox given to `OpenTraceW`,
    // which outlives the reading thread.
    unsafe {
        let r = &*record;
        if r.UserData.is_null() {
            return;
        }
        let data = std::slice::from_raw_parts(r.UserData.cast::<u8>(), r.UserDataLength as usize);
        if let Some(e) = decode(&r.EventHeader.ProviderId, r.EventHeader.EventDescriptor.Opcode, data) {
            (*r.UserContext.cast::<Inbox>()).take(e);
        }
    }
}

#[repr(C)]
struct Properties {
    head: EVENT_TRACE_PROPERTIES,
    /// Windows writes the session name here.
    name: [u16; 64],
}

fn properties(flags: u32) -> Properties {
    let mut p: Properties = unsafe { mem::zeroed() };
    p.head.Wnode.BufferSize = size_of::<Properties>() as u32;
    p.head.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
    p.head.Wnode.ClientContext = 1;
    p.head.LogFileMode = EVENT_TRACE_REAL_TIME_MODE | EVENT_TRACE_SYSTEM_LOGGER_MODE;
    p.head.EnableFlags = flags;
    p.head.BufferSize = 64;
    p.head.MinimumBuffers = 32;
    p.head.MaximumBuffers = 256;
    p.head.FlushTimer = 1;
    p.head.LoggerNameOffset = mem::offset_of!(Properties, name) as u32;
    p
}

/// Takes samples until the time is up or `stop` is set. `known` saves asking Windows where the files are.
fn run(pid: u32, files: Vec<PathBuf>, known: Option<Vec<Place>>, stop: &AtomicBool) -> Option<Seen> {
    allow();
    let count_files = files.len();
    let inbox = Inbox { pid, threads: threads(pid), files, places: Mutex::default(), samples: Mutex::default() };
    let flags = EVENT_TRACE_FLAG_PROFILE | if known.is_none() { EVENT_TRACE_FLAG_IMAGE_LOAD } else { 0 };
    let none = CONTROLTRACE_HANDLE { Value: 0 };
    // SAFETY: the session is stopped and its reader has ended before `inbox` goes away.
    unsafe {
        // A crash can leave the old session running, because Windows owns it.
        ControlTraceW(none, NAME, &mut properties(0).head, EVENT_TRACE_CONTROL_STOP);
        let mut control = none;
        if StartTraceW(&mut control, NAME, &mut properties(flags).head) != ERROR_SUCCESS {
            return None;
        }
        let end = || ControlTraceW(control, ptr::null(), &mut properties(0).head, EVENT_TRACE_CONTROL_STOP);
        let mut file: EVENT_TRACE_LOGFILEW = mem::zeroed();
        file.LoggerName = NAME.cast_mut();
        file.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
        file.Anonymous2.EventRecordCallback = Some(on_event);
        file.Context = (&raw const inbox).cast_mut().cast();
        let reader = OpenTraceW(&mut file);
        if reader.Value == u64::MAX {
            end();
            return None;
        }
        let value = reader.Value;
        let read = move || {
            ProcessTrace(&PROCESSTRACE_HANDLE { Value: value }, 1, ptr::null(), ptr::null());
        };
        let thread = std::thread::Builder::new().stack_size(128 * 1024).spawn(read);
        let began = Instant::now();
        while thread.is_ok() && began.elapsed() < LOOK && !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(50));
        }
        // What is still in Windows' buffers is read before the reader ends.
        end();
        let fine = thread.map(|t| t.join().is_ok()).unwrap_or(false);
        CloseTrace(reader);
        if !fine {
            return None;
        }
    }
    let places = known.unwrap_or_else(|| inbox.places.into_inner().unwrap_or_else(|e| e.into_inner()));
    let samples = inbox.samples.into_inner().unwrap_or_else(|e| e.into_inner());
    Some(Seen { hits: count(count_files, &places, &samples), places })
}

/// A look that is going on. Dropping it ends it early, so that nothing stays behind in Windows.
pub struct Look {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Option<Seen>>>,
}

impl Look {
    pub fn start(pid: u32, files: Vec<PathBuf>, known: Option<Vec<Place>>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let told = stop.clone();
        let thread = std::thread::Builder::new().stack_size(256 * 1024).spawn(move || run(pid, files, known, &told)).ok();
        Self { stop, thread }
    }

    pub fn is_done(&self) -> bool {
        self.thread.as_ref().is_none_or(|t| t.is_finished())
    }

    /// `None` if Windows refused.
    pub fn result(mut self) -> Option<Seen> {
        self.thread.take()?.join().ok()?
    }
}

impl Drop for Look {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_about_files_and_samples_are_read() {
        let mut image = [&0x7ff8_0000_0000u64.to_le_bytes()[..], &0x5000u64.to_le_bytes(), &7u32.to_le_bytes(), &[0; 36]].concat();
        let name = r"\Device\HarddiskVolume3\Game\libxess.dll";
        image.extend(name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        let found = Some(Event::Image { pid: 7, start: 0x7ff8_0000_0000, size: 0x5000, name: name.into() });
        assert_eq!((decode(&IMAGE, 3, &image), decode(&IMAGE, 10, &image)), (found.clone(), found));
        assert_eq!(decode(&IMAGE, 2, &image), None, "it was freed");
        assert_eq!(decode(&IMAGE, 3, &image[..30]), None, "a short event is ignored");
        let sample = [&0x7ff8_0000_1234u64.to_le_bytes()[..], &42u32.to_le_bytes(), &1u32.to_le_bytes()].concat();
        assert_eq!(decode(&PERF, 46, &sample), Some(Event::Sample { thread: 42, at: 0x7ff8_0000_1234 }));
        assert_eq!((decode(&PERF, 47, &sample), decode(&IMAGE, 46, &sample), decode(&PERF, 46, &sample[..9])), (None, None, None));
    }

    #[test]
    fn a_file_is_known_by_everything_after_the_drive() {
        let name = r"\Device\HarddiskVolume3\Games\A\libxess.dll";
        assert!(same_file(Path::new(r"C:\games\a\libxess.dll"), name));
        assert!(!same_file(Path::new(r"C:\Games\B\libxess.dll"), name));
        assert!(!same_file(Path::new(r"C:\"), name) && !same_file(Path::new(""), name));
    }

    #[test]
    fn samples_are_counted_for_the_file_they_are_in() {
        let places = [Place { file: 1, start: 100, size: 50 }, Place { file: 0, start: 300, size: 10 }];
        assert_eq!(count(3, &places, &[99, 100, 149, 150, 305, 999]), [1, 2, 0]);
    }

    #[test]
    fn only_the_game_is_listened_to() {
        let inbox = Inbox { pid: 7, threads: [42].into(), files: vec![r"C:\a.dll".into()], places: Mutex::default(), samples: Mutex::default() };
        for (pid, thread) in [(7, 42), (8, 43)] {
            inbox.take(Event::Image { pid, start: 100, size: 50, name: r"\Device\X\a.dll".into() });
            inbox.take(Event::Sample { thread, at: 120 });
        }
        assert_eq!(*inbox.places.lock().unwrap(), [Place { file: 0, start: 100, size: 50 }]);
        assert_eq!(*inbox.samples.lock().unwrap(), [120]);
    }

    #[test]
    fn the_threads_of_a_program_are_listed() {
        let mine = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
        assert!(threads(std::process::id()).contains(&mine));
        assert!(!threads(4).contains(&mine));
    }
}
