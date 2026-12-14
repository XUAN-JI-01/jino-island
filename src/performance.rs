//! Performance preferences, typed readings and the one-second background sampler.
use eframe::egui;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::system_stats::volumes;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Metric {
    Cpu = 0,
    Gpu = 1,
    Ram = 2,
    Vram = 3,
    GpuTemp = 4,
    Download = 5,
    Upload = 6,
    Read = 7,
    Write = 8,
    CpuTemp = 9,
}

impl Metric {
    pub(crate) const ALL: [Self; 10] = [
        Self::Cpu,
        Self::Gpu,
        Self::Ram,
        Self::Vram,
        Self::GpuTemp,
        Self::CpuTemp,
        Self::Download,
        Self::Upload,
        Self::Read,
        Self::Write,
    ];
    pub(crate) const RATE_PAIRS: [[Self; 2]; 2] =
        [[Self::Download, Self::Upload], [Self::Read, Self::Write]];
    pub(crate) const TEMPERATURE_MASK: u16 = Self::CpuTemp.bit() | Self::GpuTemp.bit();
    pub(crate) const fn bit(self) -> u16 {
        1 << self as u8
    }
    pub(crate) fn label(self) -> &'static str {
        let names = if crate::locale::is_english() {
            ["CPU", "GPU", "RAM", "VRAM", "GPU temp", "Download", "Upload", "Disk read", "Disk write", "CPU temp"]
        } else {
            ["CPU", "GPU", "内存", "显存", "显卡温度", "下载", "上传", "磁盘读", "磁盘写", "CPU 温度"]
        };
        names[self as usize]
    }
    pub(crate) fn rate_label(self) -> Option<&'static str> {
        match self {
            Self::Download => Some("↓"),
            Self::Upload => Some("↑"),
            Self::Read => Some(crate::tr!("读", "R")),
            Self::Write => Some(crate::tr!("写", "W")),
            _ => None,
        }
    }
    pub(crate) fn ordered(preferred: &[Self]) -> impl Iterator<Item = Self> + '_ {
        let mut visited = 0u16;
        preferred
            .iter()
            .copied()
            .chain(Self::ALL)
            .filter(move |entry| {
                let fresh = visited & entry.bit() == 0;
                visited |= entry.bit();
                fresh
            })
    }
    fn width(self) -> f32 {
        match self {
            Self::Cpu | Self::Gpu | Self::Ram => 52.,
            Self::CpuTemp | Self::GpuTemp | Self::Vram => 68.,
            _ => BarStyle::RATE_WIDTH,
        }
    }
}

pub(crate) struct CustomColumn(pub Metric, pub Option<Metric>);
impl CustomColumn {
    pub(crate) fn width(&self) -> f32 {
        self.0.width().max(self.1.map_or(0.0, Metric::width))
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarStyle {
    #[default]
    Gauges,
    Pulse,
    Network,
    Dashboard,
    Custom,
    Cores,
}

struct BarDefinition {
    key: &'static str,
    label: &'static str,
    summary: &'static str,
    width: f32,
    height: f32,
}
impl BarStyle {
    pub(crate) const ALL: [Self; 6] = [
        Self::Custom,
        Self::Gauges,
        Self::Cores,
        Self::Pulse,
        Self::Network,
        Self::Dashboard,
    ];
    pub(crate) const RATE_WIDTH: f32 = 66.;
    fn definition(self) -> BarDefinition {
        let (key, label, summary, width, height) = match self {
            Self::Custom => (
                "custom",
                crate::tr!("自由搭配", "Custom"),
                crate::tr!("自选指标和顺序", "Choose and order metrics"),
                0.,
                0.,
            ),
            Self::Dashboard => (
                "dashboard",
                crate::tr!("综合监测", "Dashboard"),
                crate::tr!("负载、网速与磁盘", "CPU, network, and disk"),
                308.,
                158.,
            ),
            Self::Cores => (
                "cores",
                crate::tr!("核心点阵", "CPU cores"),
                crate::tr!("每个逻辑处理器一列灯", "A bar per logical CPU"),
                104.,
                46.,
            ),
            Self::Gauges => (
                "gauges",
                crate::tr!("三联环", "Usage rings"),
                crate::tr!("CPU、显卡、内存", "CPU, GPU, and RAM"),
                146.,
                90.,
            ),
            Self::Network => (
                "network",
                crate::tr!("上下行", "Network rates"),
                crate::tr!("下载与上传速度", "Download and upload"),
                88.,
                34.,
            ),
            Self::Pulse => (
                "pulse",
                crate::tr!("CPU 脉冲", "CPU history"),
                crate::tr!("占用率与负载曲线", "Usage and load history"),
                78.,
                46.,
            ),
        };
        BarDefinition {
            key,
            label,
            summary,
            width,
            height,
        }
    }
    pub(crate) fn key(self) -> &'static str {
        self.definition().key
    }
    pub(crate) fn label(self) -> &'static str {
        self.definition().label
    }
    pub(crate) fn summary(self) -> &'static str {
        self.definition().summary
    }
    pub(crate) fn parse(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|s| s.key() == key)
            .unwrap_or_default()
    }
    fn columns(
        mask: u16,
        order: &[Metric],
        dense: bool,
    ) -> impl Iterator<Item = CustomColumn> + '_ {
        let mut metrics = Metric::ordered(order)
            .filter(move |m| mask & m.bit() != 0)
            .peekable();
        std::iter::from_fn(move || {
            let head = metrics.next()?;
            let compatible = |next: &Metric| {
                dense
                    || Metric::RATE_PAIRS
                        .iter()
                        .any(|p| p.contains(&head) && p.contains(next))
            };
            Some(CustomColumn(head, metrics.next_if(compatible)))
        })
    }
    pub(crate) fn custom_side_rows(
        mask: u16,
        order: &[Metric],
    ) -> impl Iterator<Item = CustomColumn> + '_ {
        Self::columns(mask, order, false)
    }
    pub(crate) fn custom_columns(
        mask: u16,
        order: &[Metric],
    ) -> impl Iterator<Item = CustomColumn> + '_ {
        Self::columns(mask, order, (mask & 0x3ff).count_ones() > 3)
    }
    pub(crate) fn width(self, mask: u16, order: &[Metric]) -> f32 {
        if self == Self::Custom {
            Self::custom_columns(mask, order).map(|c| c.width()).sum()
        } else {
            self.definition().width
        }
    }
    pub(crate) fn side_height(self, mask: u16, order: &[Metric]) -> f32 {
        if self == Self::Custom {
            23. * Self::custom_side_rows(mask, order).count() as f32
        } else {
            self.definition().height
        }
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    #[default]
    Overview,
    Cpu,
    Gpu,
    Memory,
    Disk,
    Network,
}
impl View {
    pub(crate) const ALL: [Self; 6] = [
        Self::Overview,
        Self::Cpu,
        Self::Gpu,
        Self::Memory,
        Self::Disk,
        Self::Network,
    ];
    pub(crate) const DETAILS: [Self; 5] = [
        Self::Cpu,
        Self::Gpu,
        Self::Memory,
        Self::Disk,
        Self::Network,
    ];
    pub(crate) fn key(self) -> &'static str {
        ["overview", "cpu", "gpu", "memory", "disk", "network"][self as usize]
    }
    pub(crate) fn label(self) -> &'static str {
        [
            crate::tr!("总览", "Overview"),
            "CPU",
            crate::tr!("显卡", "GPU"),
            crate::tr!("内存", "RAM"),
            crate::tr!("磁盘", "Disk"),
            crate::tr!("网络", "Network"),
        ][self as usize]
    }
    pub(crate) fn parse(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|v| v.key() == key)
            .unwrap_or_default()
    }
}

pub(crate) const LIST_LEN: usize = 10;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Volume {
    pub letter: char,
    pub total: u64,
    pub used: u64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Process {
    pub pid: usize,
    pub name: String,
    pub cpu: f32,
    pub memory: u64,
    pub io: f32,
    pub icon: Option<std::sync::Arc<egui::ColorImage>>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Reading {
    pub cpu: Option<f32>,
    pub cpu_kernel: Option<f32>,
    pub cpu_temp: Option<f32>,
    pub cpu_mhz: Option<f32>,
    pub cores: Vec<f32>,
    pub gpu: Option<f32>,
    pub gpu_name: String,
    pub gpu_temp: Option<f32>,
    pub gpu_engines: Vec<(&'static str, f32)>,
    pub video_memory: Option<(u64, u64)>,
    pub shared_memory: Option<(u64, u64)>,
    pub memory: Option<(u64, u64)>,
    pub memory_cache: Option<u64>,
    pub memory_kernel: Option<u64>,
    pub memory_free: Option<u64>,
    pub network: [Option<f32>; 2],
    pub link_speed: Option<u64>,
    pub net_total: Option<[u64; 2]>,
    pub disk: [Option<f32>; 2],
    pub disk_active: Option<f32>,
    pub volumes: Vec<Volume>,
    pub by_cpu: Vec<Process>,
    pub by_io: Vec<Process>,
    pub by_memory: Vec<Process>,
}
impl Reading {
    pub fn ram(&self) -> Option<f32> {
        let (used, total) = self.memory?;
        (total != 0).then(|| 100. * used as f32 / total as f32)
    }
    pub fn keep_lists(&mut self, old: Self) {
        let missing = self.by_memory.is_empty();
        if missing {
            self.by_memory = old.by_memory;
            self.memory_cache = self.memory_cache.or(old.memory_cache);
            self.memory_kernel = self.memory_kernel.or(old.memory_kernel);
            if self.volumes.is_empty() {
                self.volumes = old.volumes;
            }
        }
        if missing || (self.by_cpu.is_empty() && self.by_io.is_empty()) {
            self.by_cpu = old.by_cpu;
            self.by_io = old.by_io;
        }
    }
    #[cfg(windows)]
    fn clear_temperatures(&mut self) {
        self.cpu_temp = None;
        self.gpu_temp = None;
    }
    #[cfg(windows)]
    fn chart_sample(&self) -> Self {
        Self {
            cores: self.cores.clone(),
            memory: self.memory,
            gpu: self.gpu,
            cpu: self.cpu,
            disk: self.disk,
            network: self.network,
            cpu_temp: self.cpu_temp,
            gpu_temp: self.gpu_temp,
            ..Self::default()
        }
    }
}

// Visible history is consumed by the plots. The worker holds one full detail sample, even if the
// window has not polled for a minute; older pending entries contain just the scalars and core graph.
#[cfg(windows)]
#[derive(Default)]
struct Mailbox {
    latest: Option<(Instant, Reading)>,
    pending: VecDeque<(Instant, Reading)>,
}
#[cfg(windows)]
impl Mailbox {
    fn publish(&mut self, time: Instant, data: Reading) {
        if let Some((at, old)) = self.latest.replace((time, data)) {
            if self.pending.len() >= 59 {
                self.pending.pop_front();
            }
            self.pending.push_back((at, old.chart_sample()));
        }
    }
}

#[derive(Default)]
pub(crate) struct Monitor {
    pub latest: Reading,
    pub history: VecDeque<(Instant, Reading)>,
    pub view: Option<View>,
    pub last_detail: View,
    pub list_first: usize,
    pub list_view: View,
    #[cfg(windows)]
    worker: Option<Worker>,
    #[cfg(windows)]
    temperature_since: Option<Instant>,
}

#[cfg(windows)]
#[derive(Default)]
struct Shared {
    mode: std::sync::atomic::AtomicU8,
    data: std::sync::Mutex<Mailbox>,
}
#[cfg(windows)]
struct Worker {
    shared: std::sync::Arc<Shared>,
    stop: std::sync::mpsc::Sender<()>,
}
#[cfg(windows)]
impl Worker {
    const PAINT: u8 = 1;
    const DETAILS: u8 = 2;
    const TEMPERATURE: u8 = 4;
    fn mode(visible: bool, detail: bool, temp: bool) -> u8 {
        visible as u8 | (detail as u8) << 1 | (temp as u8) << 2
    }
    fn start(ctx: egui::Context, mode: u8) -> Option<Self> {
        use std::sync::{atomic::Ordering, mpsc, Arc};
        let (stop, inbox) = mpsc::channel();
        let shared = Arc::new(Shared::default());
        shared.mode.store(mode, Ordering::Relaxed);
        let sampler_state = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("Performance sampler".into())
            .spawn(move || {
                let mut sampler = windows::Sampler::default();
                loop {
                    let flags = sampler_state.mode.load(Ordering::Relaxed);
                    let stamp = Instant::now();
                    let snapshot = sampler.read(
                        stamp,
                        flags & Self::DETAILS != 0,
                        flags & Self::TEMPERATURE != 0,
                    );
                    sampler_state
                        .data
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .publish(stamp, snapshot);
                    if sampler_state.mode.load(Ordering::Relaxed) & Self::PAINT != 0 {
                        ctx.request_repaint();
                    }
                    let delay = Duration::from_secs(1).saturating_sub(stamp.elapsed());
                    if inbox.recv_timeout(delay) != Err(mpsc::RecvTimeoutError::Timeout) {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self { shared, stop })
    }
}
#[cfg(windows)]
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}

impl Monitor {
    pub fn tick(
        &mut self,
        enabled: bool,
        visible: bool,
        detail: bool,
        temperature: bool,
        ctx: &egui::Context,
    ) {
        #[cfg(windows)]
        {
            if !enabled {
                if self.worker.take().is_some() {
                    self.history = VecDeque::new();
                    self.latest = Reading::default();
                }
                self.temperature_since = None;
                return;
            }
            if temperature {
                self.temperature_since.get_or_insert_with(Instant::now);
            } else if self.temperature_since.take().is_some() {
                self.latest.clear_temperatures();
                for (_, item) in &mut self.history {
                    item.clear_temperatures();
                }
            }
            let mode = Worker::mode(visible, detail, temperature);
            if self.worker.is_none() {
                self.worker = Worker::start(ctx.clone(), mode);
            }
            let Some(worker) = self.worker.as_ref() else {
                return;
            };
            worker
                .shared
                .mode
                .store(mode, std::sync::atomic::Ordering::Relaxed);
            let mut mailbox = worker.shared.data.lock().unwrap_or_else(|e| e.into_inner());
            let Some((at, mut fresh)) = mailbox.latest.take() else {
                return;
            };
            let accept = |at: Instant, item: &mut Reading| {
                if self.temperature_since.is_none_or(|since| at < since) {
                    item.clear_temperatures();
                }
            };
            for (at, mut item) in mailbox.pending.drain(..) {
                accept(at, &mut item);
                self.history.push_back((at, item));
            }
            drop(mailbox);
            accept(at, &mut fresh);
            self.history.push_back((at, fresh.chart_sample()));
            fresh.keep_lists(std::mem::take(&mut self.latest));
            self.latest = fresh;
            let now = Instant::now();
            while self.history.front().is_some_and(|(at, _)| {
                self.history.len() > 60
                    || now.saturating_duration_since(*at) >= Duration::from_secs(60)
            }) {
                self.history.pop_front();
            }
        }
        #[cfg(not(windows))]
        let _ = (enabled, visible, detail, temperature, ctx);
    }
}
#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/compat_v305/performance.rs"));
