use super::Volume;
use ::windows::{
    core::PCWSTR,
    Wdk::System::SystemInformation::{NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS},
    Win32::{
        Foundation::FILETIME,
        NetworkManagement::{
            IpHelper::{FreeMibTable, GetIfTable2},
            Ndis::IfOperStatusUp,
        },
        Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives},
        System::{
            Power::{CallNtPowerInformation, ProcessorInformation, PROCESSOR_POWER_INFORMATION},
            Threading::{GetActiveProcessorCount, GetSystemTimes},
        },
    },
};
use std::collections::HashMap;
pub(super) type Interfaces = HashMap<u64, [u64; 2]>;
pub(super) fn logical_processors() -> Option<usize> {
    let n = unsafe { GetActiveProcessorCount(u16::MAX) };
    (n != 0).then_some(n as usize)
}

pub(super) fn cpu_times() -> Option<[u64; 2]> {
    let mut times = [FILETIME::default(); 3];
    let [idle, kernel, user] = &mut times;
    unsafe { GetSystemTimes(Some(idle), Some(kernel), Some(user)) }.ok()?;
    let [idle, kernel, user] =
        times.map(|t| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime));
    Some([idle, kernel.checked_add(user)?])
}
pub(super) fn cpu_load(old: [u64; 2], new: [u64; 2]) -> Option<f32> {
    let total = new[1].checked_sub(old[1])?;
    let idle = new[0].checked_sub(old[0])?;
    (total != 0).then_some(100. * total.checked_sub(idle)? as f32 / total as f32)
}

// Layout of SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION, as published with NtQuerySystemInformation.
// Only the first three kernel counters are used. The trailing fields are reserved by the SDK.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CoreCounter {
    idle: i64,
    kernel: i64,
    user: i64,
    reserved: [i64; 2],
    trailing: u32,
}
pub(super) fn core_times() -> Option<Vec<[i64; 3]>> {
    let mut cores = vec![CoreCounter::default(); logical_processors()?.clamp(1, 4096)];
    let mut size = 0;
    let status = unsafe {
        NtQuerySystemInformation(
            SYSTEM_INFORMATION_CLASS(8),
            cores.as_mut_ptr().cast(),
            (cores.len() * size_of::<CoreCounter>()) as u32,
            &mut size,
        )
    };
    if status.is_err() {
        return None;
    }
    let records = cores.get(..(size as usize / size_of::<CoreCounter>()))?;
    (!records.is_empty()).then(|| records.iter().map(|c| [c.idle, c.kernel, c.user]).collect())
}

pub(super) fn core_loads(old: &[[i64; 3]], new: &[[i64; 3]]) -> (Vec<f32>, Option<f32>) {
    let mut system = 0.0;
    let mut whole = 0.0;
    let values = old
        .iter()
        .zip(new)
        .map(|(prev, now)| {
            let delta = |i: usize| now[i].saturating_sub(prev[i]).max(0) as f64;
            let idle = delta(0);
            let kernel = delta(1);
            let time = kernel + delta(2);
            system += (kernel - idle).max(0.);
            whole += time;
            if time <= 0. {
                0.
            } else {
                (100. * (time - idle).max(0.) / time) as f32
            }
        })
        .collect();
    (values, (whole > 0.).then(|| (100. * system / whole) as f32))
}

pub(super) fn maximum_frequency() -> Option<f32> {
    let n = logical_processors()?.clamp(1, 4096);
    let mut info = vec![PROCESSOR_POWER_INFORMATION::default(); n];
    unsafe {
        CallNtPowerInformation(
            ProcessorInformation,
            None,
            0,
            Some(info.as_mut_ptr().cast()),
            (n * size_of::<PROCESSOR_POWER_INFORMATION>()) as u32,
        )
    }
    .ok()
    .ok()?;
    info.iter()
        .map(|p| p.MaxMhz)
        .filter(|&mhz| mhz > 0)
        .max()
        .map(|mhz| mhz as f32)
}

pub(super) fn interfaces() -> Option<(Interfaces, u64)> {
    let mut native = std::ptr::null_mut();
    unsafe { GetIfTable2(&mut native) }.ok().ok()?;
    if native.is_null() {
        return None;
    }
    let rows = unsafe {
        std::slice::from_raw_parts((*native).Table.as_ptr(), (*native).NumEntries as usize)
    };
    let mut speeds = 0;
    let mut routes = HashMap::new();
    for row in rows {
        // The first two SDK flags are HardwareInterface and FilterInterface.
        if row.OperStatus != IfOperStatusUp
            || row.Type == 24
            || row.InterfaceAndOperStatusFlags._bitfield & 3 != 1
        {
            continue;
        }
        if row.ReceiveLinkSpeed != u64::MAX {
            speeds = speeds.max(row.ReceiveLinkSpeed);
        }
        let luid = unsafe { row.InterfaceLuid.Value };
        routes.insert(luid, [row.InOctets, row.OutOctets]);
    }
    unsafe { FreeMibTable(native.cast()) };
    Some((routes, speeds))
}
pub(super) fn net_rates(old: &Interfaces, new: &Interfaces, seconds: f64) -> [Option<f32>; 2] {
    if !(seconds > 0.0 && seconds <= 5.0) {
        return [None; 2];
    }
    let mut totals: [Option<f64>; 2] = [None, None];
    for (key, bytes) in new {
        let Some(previous) = old.get(key) else {
            continue;
        };
        for (i, total) in totals.iter_mut().enumerate() {
            if let Some(diff) = bytes[i].checked_sub(previous[i]) {
                *total = Some(total.unwrap_or(0.0) + diff as f64);
            }
        }
    }
    totals.map(|v| v.map(|n| (n / seconds) as f32))
}
pub(super) fn volumes() -> Vec<Volume> {
    let mut disks = Vec::new();
    let available = unsafe { GetLogicalDrives() };
    for letter in b'A'..=b'Z' {
        if available & (1 << (letter - b'A')) == 0 {
            continue;
        }
        let root = [u16::from(letter), 58, 92, 0];
        let root = PCWSTR(root.as_ptr());
        if unsafe { GetDriveTypeW(root) } != 3 {
            continue;
        }
        let (mut capacity, mut free) = (0, 0);
        if unsafe { GetDiskFreeSpaceExW(root, None, Some(&mut capacity), Some(&mut free)) }.is_ok()
            && capacity > 0
        {
            disks.push(Volume {
                letter: char::from(letter),
                total: capacity,
                used: capacity.saturating_sub(free),
            });
        }
    }
    disks
}
