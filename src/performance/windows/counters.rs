//! Read only the built-in PerfLib objects used by the current view. The service returns one
//! compact packet, including counters for processes that cannot be opened individually.
use ::windows::core::{w, PCWSTR};
use ::windows::Win32::System::Performance::*;
use ::windows::Win32::{
    Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS},
    System::Registry::{RegCloseKey, RegQueryValueExW, HKEY_PERFORMANCE_DATA},
};

pub(super) struct Query<const N: usize> {
    handle: isize,
    counters: [isize; N],
}
impl<const N: usize> Query<N> {
    pub fn open(names: [PCWSTR; N]) -> Option<Self> {
        let mut handle = 0;
        if unsafe { PdhOpenQueryW(None, 0, &mut handle) } != 0 {
            return None;
        }
        let mut query = Self {
            handle,
            counters: [0; N],
        };
        for (out, path) in query.counters.iter_mut().zip(names) {
            unsafe {
                PdhAddEnglishCounterW(handle, path, 0, out);
            }
        }
        query.counters.iter().any(|&c| c != 0).then_some(query)
    }
    fn collect(&self) -> bool {
        unsafe { PdhCollectQueryData(self.handle) == 0 }
    }
}
impl<const N: usize> Drop for Query<N> {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.handle);
        }
    }
}

impl Query<5> {
    pub fn system() -> Option<Self> {
        Self::open([
            w!(r"\PhysicalDisk(_Total)\Disk Read Bytes/sec"),
            w!(r"\PhysicalDisk(_Total)\Disk Write Bytes/sec"),
            w!(r"\PhysicalDisk(_Total)\% Idle Time"),
            w!(r"\Processor Information(_Total)\% Processor Performance"),
            w!(r"\Memory\Free & Zero Page List Bytes"),
        ])
    }
    pub fn values(&self) -> [Option<f64>; 5] {
        if !self.collect() {
            return [None; 5];
        }
        self.counters.map(|counter| {
            let mut v = PDH_FMT_COUNTERVALUE::default();
            if counter == 0
                || unsafe { PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, None, &mut v) }
                    != 0
                || v.CStatus > 1
            {
                return None;
            }
            let n = unsafe { v.Anonymous.doubleValue };
            (n.is_finite() && n >= 0.).then_some(n)
        })
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct RawTask {
    pub pid: u32,
    pub born: u64,
    pub cpu: u64,
    pub memory: u64,
    pub io: u64,
}
struct Table {
    bytes: Vec<u8>,
}
// PerfLib's predefined handle owns process-wide caches. Serialize compact reads and release
// so closing a detailed view can discard the process provider while totals continue sampling.
static PERF_DATA_ACCESS: std::sync::Mutex<()> = std::sync::Mutex::new(());
impl Table {
    fn new() -> Self {
        Self { bytes: Vec::new() }
    }
    fn query(&mut self, object: PCWSTR, initial: usize) -> Option<&[u8]> {
        let _access = PERF_DATA_ACCESS.lock().unwrap_or_else(|e| e.into_inner());
        if self.bytes.is_empty() {
            self.bytes.resize(initial, 0);
        }
        loop {
            let mut length = self.bytes.len() as u32;
            let result = unsafe {
                RegQueryValueExW(
                    HKEY_PERFORMANCE_DATA,
                    object,
                    None,
                    None,
                    Some(self.bytes.as_mut_ptr()),
                    Some(&mut length),
                )
            };
            if result == ERROR_SUCCESS {
                return self.bytes.get(..length as usize);
            }
            if result != ERROR_MORE_DATA || self.bytes.len() >= 32 * 1024 * 1024 {
                return None;
            }
            // For this predefined key ERROR_MORE_DATA does not report the required allocation.
            self.bytes.resize(self.bytes.len() * 2, 0);
        }
    }
}
impl Drop for Table {
    fn drop(&mut self) {
        let _access = PERF_DATA_ACCESS.lock().unwrap_or_else(|e| e.into_inner());
        let _ = unsafe { RegCloseKey(HKEY_PERFORMANCE_DATA) };
    }
}
pub(super) struct Processes(Table);

// These built-in title indexes come from Windows' English PerfLib name table ("Counter 009").
// The object supplies the field sizes and offsets for each installed version.
const PROCESS_OBJECT: u32 = 230;
const FIELDS: [u32; 5] = [784, 684, 6, 1478, 1424];

fn record<T: Copy>(bytes: &[u8], offset: usize) -> Option<T> {
    let part = bytes.get(offset..offset.checked_add(size_of::<T>())?)?;
    // Windows writes headers at DWORD boundaries. A slice (and some counters) need not be naturally aligned.
    Some(unsafe { part.as_ptr().cast::<T>().read_unaligned() })
}

fn blocks(
    bytes: &[u8],
    mut visit: impl FnMut(PERF_OBJECT_TYPE, &[u8]) -> Option<()>,
) -> Option<i64> {
    let header: PERF_DATA_BLOCK = record(bytes, 0)?;
    if header.Signature != [80, 69, 82, 70] || header.LittleEndian != 1 {
        return None;
    }
    let raw = bytes.get(..header.TotalByteLength as usize)?;
    let mut offset = header.HeaderLength as usize;
    for _ in 0..header.NumObjectTypes {
        let object: PERF_OBJECT_TYPE = record(raw, offset)?;
        let size = object.TotalByteLength as usize;
        if size < size_of::<PERF_OBJECT_TYPE>() {
            return None;
        }
        let end = offset.checked_add(size)?;
        visit(object, raw.get(offset..end)?)?;
        offset = end;
    }
    Some(header.PerfTime100nSec)
}
type Field = (usize, u32);
fn fields(object: &PERF_OBJECT_TYPE, data: &[u8], mut visit: impl FnMut(u32, Field)) -> Option<()> {
    let schema = data.get(..object.DefinitionLength as usize)?;
    let mut offset = object.HeaderLength as usize;
    for _ in 0..object.NumCounters {
        let field: PERF_COUNTER_DEFINITION = record(schema, offset)?;
        if field.ByteLength < size_of::<PERF_COUNTER_DEFINITION>() as u32 {
            return None;
        }
        visit(
            field.CounterNameTitleIndex,
            (field.CounterOffset as usize, field.CounterSize),
        );
        offset = offset.checked_add(field.ByteLength as usize)?;
    }
    Some(())
}
fn column(data: &[u8], f: Option<Field>) -> Option<u64> {
    match f? {
        (offset, 4) => record::<u32>(data, offset).map(u64::from),
        (offset, 8) => record::<u64>(data, offset),
        _ => None,
    }
}
fn rows(
    object: &PERF_OBJECT_TYPE,
    data: &[u8],
    mut visit: impl FnMut(Option<&[u8]>, &[u8]) -> bool,
) -> Option<()> {
    let mut pos = object.DefinitionLength as usize;
    let indexed = object.NumInstances >= 0;
    let count = if indexed {
        object.NumInstances as usize
    } else {
        1
    };
    if indexed && count > data.len() / size_of::<PERF_INSTANCE_DEFINITION>() {
        return None;
    }
    for _ in 0..count {
        let name = if indexed {
            let row: PERF_INSTANCE_DEFINITION = record(data, pos)?;
            if (row.ByteLength as usize) < size_of::<PERF_INSTANCE_DEFINITION>() {
                return None;
            }
            let end = pos.checked_add(row.ByteLength as usize)?;
            let instance = data.get(pos..end)?;
            let start = row.NameOffset as usize;
            pos = end;
            Some(instance.get(start..start.checked_add(row.NameLength as usize)?)?)
        } else {
            None
        };
        let len = record::<u32>(data, pos)? as usize;
        if len < 4 {
            return None;
        }
        let end = pos.checked_add(len)?;
        let values = data.get(pos..end)?;
        pos = end;
        if !visit(name, values) {
            break;
        }
    }
    Some(())
}
fn utf16(bytes: &[u8]) -> impl Iterator<Item = u16> + '_ {
    bytes
        .chunks_exact(2)
        .map(|p| u16::from_le_bytes([p[0], p[1]]))
        .take_while(|&c| c != 0)
}
impl Processes {
    pub fn open() -> Option<Self> {
        Some(Self(Table::new()))
    }
    pub fn read(&mut self) -> Option<Vec<(String, RawTask)>> {
        let raw = self.0.query(w!("230"), 128 * 1024)?;
        let mut tasks = Vec::new();
        blocks(raw, |obj, slice| {
            if obj.ObjectNameTitleIndex != PROCESS_OBJECT {
                return Some(());
            }
            let mut cols = [None; 5];
            fields(&obj, slice, |id, f| {
                if let Some(i) = FIELDS.iter().position(|&k| k == id) {
                    cols[i] = Some(f);
                }
            })?;
            cols[0]?;
            rows(&obj, slice, |name, values| {
                let [pid, born, cpu, memory, io] =
                    cols.map(|f| column(values, f).unwrap_or_default());
                let Some(name) = name.filter(|_| pid != 0 && pid <= u64::from(u32::MAX)) else {
                    return true;
                };
                let label = std::char::decode_utf16(utf16(name))
                    .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                    .collect::<String>();
                if !label.is_empty() {
                    tasks.push((
                        label,
                        RawTask {
                            pid: pid as u32,
                            born,
                            cpu,
                            memory,
                            io,
                        },
                    ));
                }
                true
            })
        })?;
        Some(tasks)
    }
}
#[derive(Default, Clone, Copy)]
struct RawSystem {
    clock: i64,
    disk: [Option<u64>; 2],
    idle: [Option<u64>; 2],
    performance: [Option<u64>; 2],
    free: Option<u64>,
}
impl RawSystem {
    fn read(bytes: &[u8]) -> Option<Self> {
        let mut counters = Self::default();
        counters.clock = blocks(bytes, |obj, data| {
            let group = obj.ObjectNameTitleIndex;
            if !matches!(group, 4 | 234 | 2610) {
                return Some(());
            }
            let mut cols = [None; 7];
            let mut base = None;
            fields(&obj, data, |counter, field| {
                if let Some(slot) = base.take() {
                    cols[slot] = Some(field);
                    return;
                }
                // Precision timers and average bulk counters have a companion base immediately
                // after their definition. Both numbers must come from the same object instance.
                let slot = match (group, counter) {
                    (234, 220) => 0,
                    (234, 222) => 1,
                    (234, 1482) => {
                        base = Some(3);
                        2
                    }
                    (2610, 2660) => {
                        base = Some(5);
                        4
                    }
                    (4, 1676) => 6,
                    _ => return,
                };
                cols[slot] = Some(field);
            })?;
            rows(&obj, data, |name, value| {
                if name.is_some_and(|s| !utf16(s).eq("_Total".encode_utf16())) {
                    return true;
                }
                match group {
                    234 => {
                        counters.disk = [column(value, cols[0]), column(value, cols[1])];
                        counters.idle = [column(value, cols[2]), column(value, cols[3])];
                    }
                    2610 => counters.performance = [column(value, cols[4]), column(value, cols[5])],
                    _ => counters.free = column(value, cols[6]),
                }
                false
            })
        })?;
        Some(counters)
    }
    fn complete(&self) -> bool {
        self.disk
            .iter()
            .chain(&self.idle)
            .chain(&self.performance)
            .all(Option::is_some)
            && self.free.is_some()
    }
    fn values(self, prev: Option<Self>) -> [Option<f64>; 5] {
        let delta = |a: Option<u64>, b: Option<u64>| Some(a?.checked_sub(b?)? as f64);
        let ratio = |a: [Option<u64>; 2], b: [Option<u64>; 2]| {
            let d = delta(a[1], b[1])?;
            (d > 0.).then(|| delta(a[0], b[0]).map(|n| n / d)).flatten()
        };
        let mut v = [None; 5];
        v[4] = self.free.map(|n| n as f64);
        if let Some(old) = prev {
            let elapsed = self.clock.saturating_sub(old.clock) as f64 / 10_000_000.;
            if elapsed > 0. && elapsed <= 5. {
                v[0] = delta(self.disk[0], old.disk[0]).map(|n| n / elapsed);
                v[1] = delta(self.disk[1], old.disk[1]).map(|n| n / elapsed);
                v[2] = ratio(self.idle, old.idle).map(|n| 100. * n);
                v[3] = ratio(self.performance, old.performance);
            }
        }
        v
    }
}
pub(super) struct SystemCounters {
    table: Table,
    previous: Option<RawSystem>,
    fallback: Option<Query<5>>,
    tried_fallback: bool,
}
impl SystemCounters {
    pub fn system() -> Option<Self> {
        Some(Self {
            table: Table::new(),
            previous: None,
            fallback: None,
            tried_fallback: false,
        })
    }
    pub fn values(&mut self) -> [Option<f64>; 5] {
        let sample = self
            .table
            .query(w!("4 234 2610"), 32 * 1024)
            .and_then(RawSystem::read);
        let needs_fallback = sample.is_none_or(|s| !s.complete());
        let mut rates = sample.map_or([None; 5], |s| s.values(self.previous));
        self.previous = sample;
        if needs_fallback {
            if !self.tried_fallback {
                self.tried_fallback = true;
                self.fallback = Query::<5>::system();
            }
            if let Some(q) = &self.fallback {
                for (item, alternative) in rates.iter_mut().zip(q.values()) {
                    if item.is_none() {
                        *item = alternative;
                    }
                }
            }
        } else {
            self.fallback = None;
            self.tried_fallback = false;
        }
        rates
    }
}

pub(super) fn program_label(instance: &str) -> &str {
    let bare = instance
        .rsplit_once('#')
        .filter(|(_, suffix)| !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()))
        .map_or(instance, |(base, _)| base);
    if let Some(end) = bare.len().checked_sub(4) {
        if bare
            .get(end..)
            .is_some_and(|s| s.eq_ignore_ascii_case(".exe"))
        {
            return &bare[..end];
        }
    }
    bare
}
