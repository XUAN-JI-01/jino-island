//! The HUD always samples aggregate hardware counters. Process counters, icons and storage
//! enumeration belong to the expanded dashboard and are released once its short grace period ends.
use super::{Process, Reading, Volume, LIST_LEN};
use ::windows::Win32::System::{
    ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION},
    SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

mod counters;
mod cpu_temperature;
mod gpu;
pub(super) mod system_stats;
#[cfg(test)]
use ::windows::Win32::Foundation::LUID;
use counters::{program_label, Processes, RawTask, SystemCounters};
use gpu::Graphics;
#[cfg(test)]
use gpu::{engine_counter_luids, luid_key, pick_gpu, GpuCandidate};
use system_stats::*;

#[derive(Default)]
pub(super) struct Sampler {
    previous_cpu: Option<[u64; 2]>,
    previous_cores: Option<Vec<[i64; 3]>>,
    previous_network: Option<(Instant, Interfaces)>,
    system: Option<SystemCounters>,
    system_retry: Option<Instant>,
    maximum_mhz: Option<f32>,
    gpu: Option<Graphics>,
    gpu_retry: Option<Instant>,
    detail: Option<Detail>,
}
impl Sampler {
    pub fn read(&mut self, now: Instant, expanded: bool, want_temperature: bool) -> Reading {
        let mut out = Reading::default();
        if let Some(counter) = cpu_times() {
            out.cpu = self
                .previous_cpu
                .replace(counter)
                .and_then(|prior| cpu_load(prior, counter));
        } else {
            self.previous_cpu = None;
        }
        if let Some(cores) = core_times() {
            if let Some(prior) = self
                .previous_cores
                .as_ref()
                .filter(|prior| prior.len() == cores.len())
            {
                (out.cores, out.cpu_kernel) = core_loads(prior, &cores);
            }
            self.previous_cores = Some(cores);
        } else {
            self.previous_cores = None;
        }
        if want_temperature {
            out.cpu_temp = cpu_temperature::read();
        }
        let mut memory = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if unsafe { GlobalMemoryStatusEx(&mut memory) }.is_ok() {
            out.memory = Some((
                memory.ullTotalPhys.saturating_sub(memory.ullAvailPhys),
                memory.ullTotalPhys,
            ));
        }
        if let Some((current, link)) = interfaces() {
            if let Some((before, old)) = &self.previous_network {
                out.network = net_rates(
                    old,
                    &current,
                    now.saturating_duration_since(*before).as_secs_f64(),
                );
            }
            let totals = current.values().fold([0u64; 2], |acc, v| {
                [acc[0].saturating_add(v[0]), acc[1].saturating_add(v[1])]
            });
            out.net_total = Some(totals);
            out.link_speed = (link != 0).then_some(link);
            self.previous_network = Some((now, current));
        } else {
            self.previous_network = None;
        }
        if self.system.is_none() && self.system_retry.is_none_or(|at| now >= at) {
            self.system = SystemCounters::system();
            self.system_retry = Some(now + Duration::from_secs(30));
            self.maximum_mhz = maximum_frequency();
        }
        if let Some(counters) = &mut self.system {
            let [read, write, idle, performance, free] = counters.values();
            out.disk = [read.map(|n| n as f32), write.map(|n| n as f32)];
            out.disk_active = idle.map(|n| (100. - n).clamp(0., 100.) as f32);
            out.cpu_mhz = self
                .maximum_mhz
                .zip(performance)
                .and_then(|(max, p)| (p > 0.).then_some(max * (p as f32 / 100.)));
            out.memory_free = free.map(|bytes| bytes as u64);
        }
        if self.gpu.is_none() && self.gpu_retry.is_none_or(|at| at <= now) {
            self.gpu = Graphics::open();
            self.gpu_retry = Some(now + Duration::from_secs(30));
        }
        if self
            .gpu
            .as_mut()
            .is_some_and(|gpu| !gpu.sample(now, want_temperature, &mut out))
        {
            self.gpu = None;
            self.gpu_retry = Some(now + Duration::from_secs(1));
        }
        if expanded {
            self.detail
                .get_or_insert_with(Detail::default)
                .sample(now, &mut out);
        } else {
            self.pause_detail(now);
        }
        out
    }
    fn pause_detail(&mut self, now: Instant) {
        if let Some(detail) = &mut self.detail {
            detail.previous = None;
            if detail
                .used
                .is_none_or(|at| now.saturating_duration_since(at) >= Duration::from_secs(15))
            {
                self.detail = None;
            }
        }
    }
}

type Icon = Arc<eframe::egui::ColorImage>;
#[derive(Default)]
struct Detail {
    processes: Option<Processes>,
    used: Option<Instant>,
    previous: Option<(Instant, HashMap<u32, (u64, u64, u64)>)>,
    disks: Option<(Instant, Vec<Volume>)>,
    icons: HashMap<String, Option<Icon>>,
}
impl Detail {
    fn sample(&mut self, now: Instant, out: &mut Reading) {
        self.used = Some(now);
        let mut memory = PERFORMANCE_INFORMATION {
            cb: size_of::<PERFORMANCE_INFORMATION>() as u32,
            ..Default::default()
        };
        if unsafe { GetPerformanceInfo(&mut memory, memory.cb) }.is_ok() {
            out.memory_cache = Some(memory.SystemCache.saturating_mul(memory.PageSize) as u64);
            out.memory_kernel = Some(memory.KernelNonpaged.saturating_mul(memory.PageSize) as u64);
        }
        if self
            .disks
            .as_ref()
            .is_none_or(|(at, _)| now.saturating_duration_since(*at) >= Duration::from_secs(15))
        {
            self.disks = Some((now, volumes()));
        }
        if let Some((_, list)) = &self.disks {
            out.volumes.clone_from(list);
        }
        if self.processes.is_none() {
            self.processes = Processes::open();
        }
        if let Some(tasks) = self.processes.as_mut().and_then(Processes::read) {
            self.ranking(now, tasks, out);
        }
    }

    fn ranking(&mut self, now: Instant, tasks: Vec<(String, RawTask)>, out: &mut Reading) {
        let deltas = self.previous.as_ref().and_then(|(old, data)| {
            let s = now.saturating_duration_since(*old).as_secs_f64();
            (s > 0.0 && s <= 5.0).then_some((s, data))
        });
        let logical = logical_processors().unwrap_or(1).max(1) as f64;
        let mut next = HashMap::with_capacity(tasks.len());
        let mut groups = HashMap::<String, (Process, u64)>::new();
        for (instance, task) in tasks {
            let label = program_label(&instance);
            if label.is_empty() {
                continue;
            }
            next.insert(task.pid, (task.born, task.cpu, task.io));
            let (group, largest) = groups.entry(label.to_lowercase()).or_insert_with(|| {
                (
                    Process {
                        name: label.to_owned(),
                        ..Default::default()
                    },
                    0,
                )
            });
            if *largest < task.memory || group.pid == 0 {
                group.pid = task.pid as usize;
                *largest = task.memory;
            }
            group.memory = group.memory.saturating_add(task.memory);
            if let Some((seconds, prior)) = deltas {
                if let Some(&(_, cpu, io)) = prior
                    .get(&task.pid)
                    .filter(|(born, _, _)| *born != 0 && *born == task.born)
                {
                    group.cpu += (task.cpu.saturating_sub(cpu) as f64
                        / (seconds * 100_000.0 * logical))
                        .clamp(0., 100.) as f32;
                    group.io += (task.io.saturating_sub(io) as f64 / seconds) as f32;
                }
            }
        }
        let warm = deltas.is_some();
        self.previous = Some((now, next));
        let mut programs: Vec<_> = groups.into_values().map(|(p, _)| p).collect();
        programs.sort_unstable_by(|x, y| y.memory.cmp(&x.memory).then(x.name.cmp(&y.name)));
        out.by_memory = programs
            .iter()
            .filter(|p| p.memory > 0)
            .take(LIST_LEN)
            .cloned()
            .collect();
        if warm {
            programs.sort_unstable_by(|a, b| b.io.total_cmp(&a.io).then(a.name.cmp(&b.name)));
            out.by_io = programs
                .iter()
                .take_while(|p| p.io > 0.)
                .take(5)
                .cloned()
                .collect();
            programs.sort_unstable_by(|a, b| b.cpu.total_cmp(&a.cpu).then(a.name.cmp(&b.name)));
            out.by_cpu = programs
                .into_iter()
                .take_while(|p| p.cpu > 0.)
                .take(LIST_LEN)
                .collect();
        }
        if self.icons.len() >= 64 {
            self.icons.retain(|name, _| {
                out.by_memory
                    .iter()
                    .chain(&out.by_cpu)
                    .chain(&out.by_io)
                    .any(|p| &p.name == name)
            });
        }
        for p in out
            .by_memory
            .iter_mut()
            .chain(&mut out.by_cpu)
            .chain(&mut out.by_io)
        {
            p.icon = self
                .icons
                .entry(p.name.clone())
                .or_insert_with(|| {
                    if p.pid <= 4 {
                        return None;
                    }
                    let path = crate::smtc::player_process::image_path(u32::try_from(p.pid).ok()?)?;
                    crate::icons::shell_icon(std::path::Path::new(&path)).map(Arc::new)
                })
                .clone();
        }
    }
}
#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/compat_v305/performance/windows.rs"));
