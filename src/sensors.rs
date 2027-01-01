// Copyright (c) 2026 CalLabsAI. Free to copy with this credit. No warranty.
// SPDX-License-Identifier: MIT
//! Hardware and process figures, from Windows itself and, for how busy an NVIDIA card is, from the
//! driver that is there already. No driver is installed, and no other program is opened: process
//! figures come from the system-wide list.
use crate::nvidia::{self, Driver};
use std::{mem, ptr};
use windows_sys::{
    Wdk::{Graphics::Direct3D::*, System::SystemInformation::NtQuerySystemInformation},
    Win32::{
        Foundation::*,
        Storage::FileSystem::*,
        System::{IO::DeviceIoControl, Ioctl::*, Performance::*, SystemInformation::*},
    },
    core::w,
};

#[cfg(not(target_pointer_width = "64"))]
compile_error!("The process list layout below is for 64-bit Windows.");

/// One moment. A figure this PC does not give is `NAN`.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Reading {
    /// Percentages of the whole CPU, its busiest core, and the GPU.
    pub cpu: f32,
    pub core: f32,
    pub gpu: f32,
    pub cpu_ghz: f32,
    pub gpu_ghz: f32,
    /// Celsius.
    pub gpu_temp: f32,
    /// Percentage of the GPU's power limit.
    pub gpu_power: f32,
    /// Gigabytes.
    pub vram: f32,
    pub vram_size: f32,
    /// Game data that had to live in normal RAM.
    pub spill: f32,
    pub ram: f32,
    pub ram_size: f32,
    /// Megabytes a second, and milliseconds for an average request.
    pub disk: f32,
    pub disk_wait: f32,
    /// Megabytes a second read back from disk because RAM ran out, or files being loaded.
    pub paging: f32,
}

const GB: f32 = 1_073_741_824.0;
const MB: f32 = 1_048_576.0;

struct Adapter {
    handle: u32,
    luid: LUID,
    nodes: u32,
    segments: u32,
    /// Set if NVIDIA's driver says how busy the card is. Its engines are then not asked.
    nvidia: Option<nvidia::Card>,
}

/// One engine of a graphics card, such as 3D, copy or video.
struct Engine {
    card: usize,
    id: u32,
    meter: Meter,
}

/// How long a counter may stand still before its engine counts as idle, in units of 100 ns.
const STILL: u64 = 25_000_000;

/// Turns an engine's running time into how busy it is. Under some games, such as 3DMark's graphics
/// tests, Windows adds to the counter only now and then. A counter that stands still says nothing
/// then, so the last figure is kept, and the next step is spread over the whole time it took.
#[derive(Default)]
struct Meter {
    /// Running time and the moment it last moved, both in units of 100 ns.
    ran: i64,
    at: u64,
    /// Percentage.
    busy: f32,
}

impl Meter {
    fn see(&mut self, ran: i64, at: u64) {
        let time = at.saturating_sub(self.at);
        if self.at == 0 || ran < self.ran {
            (self.ran, self.at) = (ran, at);
        } else if ran > self.ran && time > 0 {
            self.busy = ((ran - self.ran) as f32 / time as f32 * 100.0).clamp(0.0, 100.0);
            (self.ran, self.at) = (ran, at);
        } else if self.busy == 0.0 || time >= STILL {
            (self.busy, self.at) = (0.0, at);
        }
    }
}

/// Remembers the last counters, so each call gives the change since the one before.
pub struct Sensors {
    last: u64,
    cores: Vec<[i64; 2]>,
    adapters: Vec<Adapter>,
    nvidia: Option<Driver>,
    engines: Vec<Engine>,
    next: usize,
    disks: Vec<(HANDLE, [i64; 3])>,
    pages: u32,
    base_ghz: f32,
    clock: Option<(isize, isize)>,
    /// GPU temperature, power and clock change slowly, so the driver is asked once a second.
    slow: [f32; 3],
    turn: u8,
}

/// Only its own thread uses it. The handles inside are not tied to a thread.
unsafe impl Send for Sensors {}

/// Time in units of 100 ns since Windows started.
pub fn ticks() -> u64 {
    let mut t = 0;
    unsafe { windows_sys::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTimePrecise(&mut t) };
    t
}

fn system(class: i32, buffer: &mut [u64]) -> Option<usize> {
    let mut size = 0;
    let bytes = mem::size_of_val(buffer) as u32;
    let status = unsafe { NtQuerySystemInformation(class, buffer.as_mut_ptr().cast(), bytes, &mut size) };
    (status >= 0).then_some(size as usize)
}

impl Sensors {
    pub fn new() -> Self {
        let mut adapters = adapters();
        let nvidia = Driver::open();
        for a in &mut adapters {
            a.nvidia = nvidia.as_ref().and_then(|n| n.card(place(a.handle)?).filter(|c| n.busy(c).is_some()));
        }
        let engines = adapters.iter().enumerate().filter(|a| a.1.nvidia.is_none()).flat_map(|(i, a)| engines(i, a)).collect();
        let mut s = Self {
            last: 0,
            cores: vec![],
            adapters,
            nvidia,
            next: 0,
            engines,
            disks: disks(),
            pages: 0,
            base_ghz: base_ghz(),
            clock: clock(),
            slow: [f32::NAN; 3],
            turn: 0,
        };
        (0..s.engines.len()).for_each(|i| s.ask(i));
        s.read();
        s
    }

    pub fn read(&mut self) -> Reading {
        let now = ticks();
        let time = (now - mem::replace(&mut self.last, now)).max(1) as f32;
        let seconds = time / 1e7;
        let (cpu, core) = self.cpu();
        let (disk, disk_wait) = self.disk(seconds);
        let mut memory: MEMORYSTATUSEX = unsafe { mem::zeroed() };
        memory.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        unsafe { GlobalMemoryStatusEx(&mut memory) };
        let mut r = Reading {
            cpu,
            core,
            gpu: f32::NAN,
            cpu_ghz: self.cpu_ghz(),
            gpu_ghz: f32::NAN,
            gpu_temp: f32::NAN,
            gpu_power: f32::NAN,
            vram: f32::NAN,
            vram_size: f32::NAN,
            spill: f32::NAN,
            ram: (memory.ullTotalPhys - memory.ullAvailPhys) as f32 / GB,
            ram_size: memory.ullTotalPhys as f32 / GB,
            disk,
            disk_wait,
            paging: self.paging(seconds),
        };
        self.gpu(&mut r);
        r
    }

    fn cpu(&mut self) -> (f32, f32) {
        // Idle, kernel (which includes idle), user, two spares and a count, for each core.
        let mut raw = vec![0u64; 6 * 256];
        let Some(size) = system(8, &mut raw) else { return (f32::NAN, f32::NAN) };
        let now: Vec<[i64; 2]> = raw[..size / 8]
            .as_chunks::<6>()
            .0
            .iter()
            .map(|c| [(c[1] + c[2] - c[0]) as i64, (c[1] + c[2]) as i64])
            .collect();
        let old = mem::replace(&mut self.cores, now);
        let (mut busy, mut all, mut top) = (0, 0, 0f32);
        for (a, b) in old.iter().zip(&self.cores) {
            let (work, total) = (b[0] - a[0], b[1] - a[1]);
            busy += work;
            all += total;
            if total > 0 {
                top = top.max(work as f32 / total as f32);
            }
        }
        if all <= 0 {
            return (f32::NAN, f32::NAN);
        }
        ((busy as f32 / all as f32 * 100.0).clamp(0.0, 100.0), (top * 100.0).clamp(0.0, 100.0))
    }

    fn cpu_ghz(&self) -> f32 {
        let Some((query, counter)) = self.clock else { return f32::NAN };
        unsafe {
            let mut value: PDH_FMT_COUNTERVALUE = mem::zeroed();
            let read = PdhCollectQueryData(query) == 0
                && PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, ptr::null_mut(), &mut value) == 0;
            if read { value.Anonymous.doubleValue as f32 / 100.0 * self.base_ghz } else { f32::NAN }
        }
    }

    /// Pages read from disk each second.
    fn paging(&mut self, seconds: f32) -> f32 {
        let mut raw = [0u64; 64];
        if system(2, &mut raw).is_none() {
            return f32::NAN;
        }
        let now = raw[10] as u32;
        let old = mem::replace(&mut self.pages, now);
        now.wrapping_sub(old) as f32 * 4096.0 / MB / seconds
    }

    fn disk(&mut self, seconds: f32) -> (f32, f32) {
        let (mut bytes, mut waited, mut requests) = (0, 0, 0);
        for (handle, old) in &mut self.disks {
            let Some(now) = disk(*handle) else { continue };
            let [b, t, n] = [now[0] - old[0], now[1] - old[1], now[2] - old[2]];
            *old = now;
            bytes += b;
            // The slowest drive is the one a game would wait for.
            if n > 0 && (requests == 0 || t * requests > waited * n) {
                (waited, requests) = (t, n);
            }
        }
        let wait = if requests > 0 { waited as f32 / requests as f32 / 1e4 } else { 0.0 };
        (bytes as f32 / MB / seconds, wait)
    }

    /// Finds out how busy one engine was since it was last asked.
    fn ask(&mut self, i: usize) {
        let e = &mut self.engines[i];
        let luid = self.adapters[e.card].luid;
        let ran = statistics(luid, D3DKMT_QUERYSTATISTICS_NODE, e.id, |r| unsafe {
            r.NodeInformation.GlobalInformation.RunningTime
        });
        if let Some(ran) = ran {
            e.meter.see(ran, ticks());
        }
    }

    /// Reports the busiest graphics card, which is the one the game runs on. Each question
    /// takes the driver over half a millisecond, so the busiest engine is asked every time
    /// and the others in turn.
    fn gpu(&mut self, r: &mut Reading) {
        // The busiest card that NVIDIA's driver answers for.
        let mut best: Option<(f32, usize)> = None;
        for i in 0..self.adapters.len() {
            let (Some(driver), Some(card)) = (&self.nvidia, &self.adapters[i].nvidia) else { continue };
            match driver.busy(card) {
                Some(busy) if best.is_none_or(|b| busy > b.0) => best = Some((busy, i)),
                Some(_) => {}
                None => {
                    // The driver was updated or stopped. From here on Windows' counters have to do.
                    self.adapters[i].nvidia = None;
                    self.engines.extend(engines(i, &self.adapters[i]));
                }
            }
        }
        if let Some(top) = busiest(self.engines.iter().map(|e| &e.meter)) {
            self.ask(top);
            for _ in 0..self.engines.len().min(3) {
                self.next = (self.next + 1) % self.engines.len();
                if self.next != top {
                    self.ask(self.next);
                }
            }
        }
        if let Some(top) = busiest(self.engines.iter().map(|e| &e.meter)) {
            let Engine { card, meter, .. } = &self.engines[top];
            if best.is_none_or(|b| meter.busy > b.0) {
                best = Some((meter.busy, *card));
            }
        }
        let Some((busy, card)) = best else { return };
        r.gpu = busy;
        let a = &self.adapters[card];

        let (mut own, mut size, mut shared) = (0, 0, 0);
        for segment in 0..a.segments {
            let read = statistics(a.luid, D3DKMT_QUERYSTATISTICS_SEGMENT, segment, |r| unsafe {
                let s = r.SegmentInformation;
                (s.BytesResident, s.CommitLimit, s.Aperture != 0)
            });
            match read {
                Some((used, _, true)) => shared += used,
                Some((used, limit, false)) => (own, size) = (own + used, size + limit),
                None => {}
            }
        }
        if size > 0 {
            (r.vram, r.vram_size) = (own as f32 / GB, size as f32 / GB);
        }
        r.spill = shared as f32 / GB;

        if self.turn.is_multiple_of(4) {
            self.slow = slow(a.handle);
        }
        self.turn = self.turn.wrapping_add(1);
        [r.gpu_temp, r.gpu_power, r.gpu_ghz] = self.slow;
    }
}

fn engines(card: usize, a: &Adapter) -> impl Iterator<Item = Engine> + use<> {
    (0..a.nodes).map(move |id| Engine { card, id, meter: Meter::default() })
}

fn busiest<'a>(meters: impl Iterator<Item = &'a Meter>) -> Option<usize> {
    meters.enumerate().max_by(|a, b| a.1.busy.total_cmp(&b.1.busy)).map(|m| m.0)
}

/// Temperature, power and clock speed.
fn slow(handle: u32) -> [f32; 3] {
    let mut perf: D3DKMT_ADAPTER_PERFDATA = unsafe { mem::zeroed() };
    let mut node: D3DKMT_NODE_PERFDATA = unsafe { mem::zeroed() };
    let some = |v: f32| if v > 0.0 { v } else { f32::NAN };
    let mut all = [f32::NAN; 3];
    if adapter_info(handle, KMTQAITYPE_ADAPTERPERFDATA, &mut perf) {
        (all[0], all[1]) = (some(perf.Temperature as f32 / 10.0), some(perf.Power as f32 / 10.0));
    }
    if adapter_info(handle, KMTQAITYPE_NODEPERFDATA, &mut node) {
        all[2] = some(node.Frequency as f32 / 1e9);
    }
    all
}

impl Drop for Sensors {
    fn drop(&mut self) {
        unsafe {
            for a in &self.adapters {
                D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: a.handle });
            }
            for d in &self.disks {
                CloseHandle(d.0);
            }
            if let Some((query, _)) = self.clock {
                PdhCloseQuery(query);
            }
        }
    }
}

fn adapter_info<T>(handle: u32, kind: i32, data: &mut T) -> bool {
    let mut q = D3DKMT_QUERYADAPTERINFO {
        hAdapter: handle,
        Type: kind,
        pPrivateDriverData: ptr::from_mut(data).cast(),
        PrivateDriverDataSize: size_of::<T>() as u32,
    };
    unsafe { D3DKMTQueryAdapterInfo(&mut q) >= 0 }
}

/// Bus, device and function on the PCI bus.
fn place(handle: u32) -> Option<[u32; 3]> {
    let mut at: D3DKMT_ADAPTERADDRESS = unsafe { mem::zeroed() };
    adapter_info(handle, KMTQAITYPE_ADAPTERADDRESS, &mut at).then_some([at.BusNumber, at.DeviceNumber, at.FunctionNumber])
}

fn statistics<T>(luid: LUID, kind: i32, id: u32, read: impl Fn(&D3DKMT_QUERYSTATISTICS_RESULT) -> T) -> Option<T> {
    unsafe {
        let mut q: D3DKMT_QUERYSTATISTICS = mem::zeroed();
        q.Type = kind;
        q.AdapterLuid = luid;
        if kind == D3DKMT_QUERYSTATISTICS_NODE {
            q.Anonymous.QueryNode.NodeId = id;
        } else {
            q.Anonymous.QuerySegment.SegmentId = id;
        }
        (D3DKMTQueryStatistics(&raw mut q) >= 0).then(|| read(&q.QueryResult))
    }
}

/// Every real graphics card. Software ones are left out.
fn adapters() -> Vec<Adapter> {
    let mut found: [D3DKMT_ADAPTERINFO; 16] = unsafe { mem::zeroed() };
    let mut list = D3DKMT_ENUMADAPTERS2 { NumAdapters: 16, pAdapters: found.as_mut_ptr() };
    if unsafe { D3DKMTEnumAdapters2(&mut list) } < 0 {
        return vec![];
    }
    let mut real = vec![];
    for f in &found[..list.NumAdapters as usize] {
        let mut kind = 0u32;
        adapter_info(f.hAdapter, KMTQAITYPE_ADAPTERTYPE, &mut kind);
        let (render, software) = (kind & 1 != 0, kind & 4 != 0);
        let size = statistics(f.AdapterLuid, D3DKMT_QUERYSTATISTICS_ADAPTER, 0, |r| unsafe {
            (r.AdapterInformation.NodeCount, r.AdapterInformation.NbSegments)
        });
        match size {
            Some((nodes, segments)) if render && !software => real.push(Adapter {
                handle: f.hAdapter,
                luid: f.AdapterLuid,
                nodes: nodes.min(64),
                segments: segments.min(64),
                nvidia: None,
            }),
            _ => unsafe {
                D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: f.hAdapter });
            },
        }
    }
    real
}

/// Bytes moved, time spent and requests done since Windows started.
fn disk(handle: HANDLE) -> Option<[i64; 3]> {
    unsafe {
        let (mut p, mut size): (DISK_PERFORMANCE, u32) = mem::zeroed();
        let out = (&raw mut p).cast();
        let bytes = size_of::<DISK_PERFORMANCE>() as u32;
        let read = DeviceIoControl(
            handle, IOCTL_DISK_PERFORMANCE, ptr::null(), 0, out, bytes, &mut size, ptr::null_mut(),
        );
        (read != 0).then(|| {
            [p.BytesRead + p.BytesWritten, p.ReadTime + p.WriteTime, p.ReadCount as i64 + p.WriteCount as i64]
        })
    }
}

fn disks() -> Vec<(HANDLE, [i64; 3])> {
    let open = |i: u32| unsafe {
        let name: Vec<u16> = format!("\\\\.\\PhysicalDrive{i}\0").encode_utf16().collect();
        // No access rights are asked for: this can only read statistics.
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        let handle = CreateFileW(name.as_ptr(), 0, share, ptr::null(), OPEN_EXISTING, 0, ptr::null_mut());
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let now = disk(handle);
        if now.is_none() {
            CloseHandle(handle);
        }
        now.map(|n| (handle, n))
    };
    (0..16).filter_map(open).collect()
}

fn base_ghz() -> f32 {
    use windows_sys::Win32::System::Registry::*;
    let (mut mhz, mut size) = (0u32, 4u32);
    let path = w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0");
    unsafe {
        let out = (&raw mut mhz).cast();
        RegGetValueW(HKEY_LOCAL_MACHINE, path, w!("~MHz"), RRF_RT_REG_DWORD, ptr::null_mut(), out, &mut size);
    }
    if mhz > 0 { mhz as f32 / 1000.0 } else { f32::NAN }
}

fn clock() -> Option<(isize, isize)> {
    unsafe {
        let (mut query, mut counter): (isize, isize) = mem::zeroed();
        if PdhOpenQueryW(ptr::null(), 0, &mut query) != 0 {
            return None;
        }
        let name = w!("\\Processor Information(_Total)\\% Processor Performance");
        if PdhAddEnglishCounterW(query, name, 0, &mut counter) != 0 {
            PdhCloseQuery(query);
            return None;
        }
        PdhCollectQueryData(query);
        Some((query, counter))
    }
}

/// What one program used since the last look.
#[derive(Clone, Debug, PartialEq)]
pub struct Usage {
    pub pid: u32,
    pub name: String,
    /// Percentage of the whole CPU.
    pub cpu: f32,
    /// Megabytes a second read and written.
    pub io: f32,
    /// Megabytes.
    pub ram: f32,
}

#[derive(Default)]
pub struct Programs {
    last: u64,
    old: Vec<(u32, [i64; 2])>,
    size: usize,
}

pub struct Scan {
    /// Programs that did real work, busiest first, without the game.
    pub busy: Vec<Usage>,
    /// `None` once the game has closed.
    pub game: Option<Usage>,
    /// An anti-cheat that is strict about overlays.
    pub guard: Option<&'static str>,
}

impl Programs {
    /// Calls `f` with id, name, CPU time, bytes moved, private RAM and start of every program.
    fn each(&mut self, mut f: impl FnMut(u32, &[u16], i64, i64, u64, i64)) {
        let mut raw: Vec<u64> = vec![];
        loop {
            raw.resize(self.size.max(64 * 1024) / 8, 0);
            if system(5, &mut raw).is_some() {
                break;
            }
            self.size = raw.len() * 8 * 3 / 2;
            if self.size > 64 << 20 {
                return;
            }
        }
        let base = raw.as_ptr().cast::<u8>();
        let mut at = 0;
        loop {
            // SAFETY: Windows filled the buffer, and every offset it gives stays inside it.
            unsafe {
                let p = base.add(at);
                let long = |o: usize| p.add(o).cast::<i64>().read_unaligned();
                let text = p.add(64).cast::<*const u16>().read_unaligned();
                let length = p.add(56).cast::<u16>().read_unaligned() as usize / 2;
                let name = if text.is_null() { &[] } else { std::slice::from_raw_parts(text, length) };
                f(long(80) as u32, name, long(40) + long(48), long(232) + long(240), long(8) as u64, long(32));
                let next = p.cast::<u32>().read_unaligned() as usize;
                if next == 0 {
                    break;
                }
                at += next;
            }
        }
    }

    pub fn name(&mut self, pid: u32) -> Option<String> {
        let mut found = None;
        self.each(|id, name, _, _, _, _| {
            if id == pid {
                found = Some(String::from_utf16_lossy(name));
            }
        });
        found
    }

    /// For how many seconds a program has been running.
    pub fn age(&mut self, pid: u32) -> Option<f32> {
        let mut now = windows_sys::Win32::Foundation::FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        unsafe { windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime(&mut now) };
        let now = i64::from(now.dwHighDateTime) << 32 | i64::from(now.dwLowDateTime);
        let mut found = None;
        self.each(|id, _, _, _, _, start| {
            if id == pid {
                found = Some((now - start) as f32 / 1e7);
            }
        });
        found
    }

    pub fn scan(&mut self, game: u32) -> Scan {
        let now = ticks();
        let time = (now - mem::replace(&mut self.last, now)).max(1) as f32;
        let all = time * std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
        let own = std::process::id();
        let old = mem::take(&mut self.old);
        let mut new = Vec::with_capacity(old.len() + 16);
        let mut out = Scan { busy: vec![], game: None, guard: None };
        self.each(|pid, name, cpu, io, ram, _| {
            new.push((pid, [cpu, io]));
            if out.guard.is_none() {
                out.guard = GUARDS.iter().find(|(file, _)| same(name, file)).map(|g| g.1);
            }
            let before = old.iter().find(|o| o.0 == pid).map(|o| o.1);
            // A program that just started has used all of its time since the last look.
            let [c, i] = before.unwrap_or(if old.is_empty() { [cpu, io] } else { [0, 0] });
            let use_now = ((cpu - c).max(0) as f32 / all * 100.0).min(100.0);
            let moved = (io - i).max(0) as f32 / MB / (time / 1e7);
            if pid == game || (pid > 4 && pid != own && (use_now >= 0.4 || moved >= 4.0)) {
                let name = String::from_utf16_lossy(name);
                let usage = Usage { pid, name, cpu: use_now, io: moved, ram: ram as f32 / MB };
                if pid == game { out.game = Some(usage) } else { out.busy.push(usage) }
            }
        });
        self.old = new;
        out.busy.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
        out.busy.truncate(12);
        out
    }
}

const GUARDS: [(&str, &str); 3] =
    [("vgc.exe", "Riot Vanguard"), ("vgtray.exe", "Riot Vanguard"), ("faceitclient.exe", "FACEIT")];

fn same(name: &[u16], other: &str) -> bool {
    name.len() == other.len() && name.iter().zip(other.bytes()).all(|(&a, b)| a < 128 && (a as u8).eq_ignore_ascii_case(&b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn readings_are_sane() {
        let mut s = Sensors::new();
        std::thread::sleep(Duration::from_millis(200));
        let r = s.read();
        assert!((0.0..=100.0).contains(&r.cpu) && r.core >= r.cpu - 0.1, "{r:?}");
        assert!(r.ram > 0.1 && r.ram < r.ram_size, "{r:?}");
        assert!(r.disk >= 0.0 && r.paging >= 0.0, "{r:?}");
    }

    /// What the meter shows at each look, for an engine whose counter Windows brings up to date
    /// every `step` ms, and which works all the time until `end` ms.
    fn shown(step: u64, end: u64, looks: impl Iterator<Item = u64>) -> Vec<f32> {
        let mut m = Meter::default();
        looks
            .map(|ms| {
                m.see((ms.min(end) / step * step * 10_000) as i64, 1 + ms * 10_000);
                m.busy
            })
            .collect()
    }

    #[test]
    fn a_counter_that_moves_now_and_then_still_reads_as_busy() {
        for step in [1, 100, 500, 1000, 2000] {
            let seen = shown(step, u64::MAX, (0..80).map(|i| i * 250));
            let late = &seen[17..];
            assert!(late.iter().all(|&b| b > 70.0), "{step} ms: {seen:?}");
        }
    }

    #[test]
    fn an_engine_that_stops_reads_as_idle_soon() {
        let seen = shown(1, 5000, (0..40).map(|i| i * 250));
        assert!(seen[20] > 99.0 && seen[31] == 0.0, "{seen:?}");
        let mut m = Meter::default();
        // After a long rest, new work is not spread over the rest.
        [(0, 1), (0, 90_000_000), (0, 100_000_000), (2_500_000, 102_500_000)].iter().for_each(|&(r, a)| m.see(r, a));
        assert_eq!(m.busy, 100.0);
        m.see(0, 105_000_000);
        m.see(1_250_000, 107_500_000);
        assert_eq!(m.busy, 50.0, "a driver that restarts counts from zero again");
    }

    /// The same order of questions as in 3DMark's recordings: 25 engines, one of them flat out.
    #[test]
    fn the_busiest_engine_keeps_its_place_while_its_counter_rests() {
        let mut m: Vec<Meter> = (0..25).map(|_| Meter::default()).collect();
        let mut next = 0;
        for look in 0..200u64 {
            let at = look * 250;
            let ask = |m: &mut Vec<Meter>, i: usize| {
                m[i].see(if i == 0 { (at / 1000 * 1000 * 10_000) as i64 } else { 0 }, 1 + at * 10_000);
            };
            let top = busiest(m.iter());
            ask(&mut m, top.unwrap());
            for _ in 0..3 {
                next = (next + 1) % 25;
                ask(&mut m, next);
            }
            if look > 20 {
                assert_eq!(busiest(m.iter()), Some(0), "look {look}");
                assert!(m[0].busy > 70.0, "look {look}: {}", m[0].busy);
            }
        }
    }

    #[test]
    fn a_busy_program_is_found_by_name() {
        let mut p = Programs::default();
        let own = std::process::id();
        assert!(p.scan(own).game.is_some());
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(150) {
            std::hint::black_box(0);
        }
        let game = p.scan(own).game.unwrap();
        let threads = std::thread::available_parallelism().unwrap().get() as f32;
        assert!(game.cpu > 50.0 / threads, "{game:?}");
        assert_eq!(p.name(own), Some(game.name));
        let age = p.age(own).unwrap();
        assert!((0.1..600.0).contains(&age), "{age}");
        assert_eq!(p.age(3), None);
        assert!(p.scan(u32::MAX).game.is_none());
        assert_eq!(p.name(u32::MAX), None);
    }

    /// Prints how long each part of a reading takes. Run it like `probe` below.
    #[test]
    #[ignore]
    fn cost() {
        let mut s = Sensors::new();
        let mut part = |name: &str, f: &dyn Fn(&mut Sensors)| {
            let mut times: Vec<f32> = vec![];
            for _ in 0..15 {
                std::thread::sleep(Duration::from_millis(60));
                let start = Instant::now();
                f(&mut s);
                times.push(start.elapsed().as_secs_f32() * 1000.0);
            }
            times.sort_by(f32::total_cmp);
            println!("part {name}: median {:.2} ms, worst {:.2} ms", times[7], times[14]);
        };
        let ask = |s: &Sensors, kind: i32, count: fn(&Adapter) -> u32| {
            for a in &s.adapters {
                (0..count(a)).for_each(|i| _ = statistics(a.luid, kind, i, |_| ()));
            }
        };
        part("cpu", &|s| _ = s.cpu());
        part("cpu clock", &|s| _ = s.cpu_ghz());
        part("paging", &|s| _ = s.paging(1.0));
        part("disk", &|s| _ = s.disk(1.0));
        part("gpu heat, power, clock", &|s| s.adapters.iter().for_each(|a| _ = slow(a.handle)));
        part("every gpu engine", &|s| ask(s, D3DKMT_QUERYSTATISTICS_NODE, |a| a.nodes));
        part("whole reading", &|s| _ = s.read());
        part("gpu memory", &|s| ask(s, D3DKMT_QUERYSTATISTICS_SEGMENT, |a| a.segments));
    }

    /// Prints what this PC reports:`.\build.ps1 test --release probe -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn probe() {
        let start = Instant::now();
        let mut s = Sensors::new();
        println!("opened in {:?}: {} graphics cards, {} drives", start.elapsed(), s.adapters.len(), s.disks.len());
        for a in &s.adapters {
            println!("card with {} engines and {} memory areas", a.nodes, a.segments);
            let busy = a.nvidia.as_ref().and_then(|c| s.nvidia.as_ref()?.busy(c));
            println!("  at {:?} on the PCI bus, busy as NVIDIA tells it: {busy:?}", place(a.handle));
        }
        for _ in 0..3 {
            std::thread::sleep(Duration::from_millis(500));
            let start = Instant::now();
            let r = s.read();
            println!("{r:?} in {:?}", start.elapsed());
        }
        let mut p = Programs::default();
        p.scan(0);
        std::thread::sleep(Duration::from_secs(1));
        let start = Instant::now();
        let scan = p.scan(0);
        println!("{} programs in {:?}, guard {:?}", p.old.len(), start.elapsed(), scan.guard);
        scan.busy.iter().take(5).for_each(|b| println!("{b:?}"));
    }
}
