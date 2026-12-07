//! 媒体后台任务的进程级上限，以及有容量限制的本机资源记录。
use std::{path::{Path,PathBuf},sync::{atomic::{AtomicU8,AtomicUsize,Ordering},Mutex},time::{Duration,Instant}};

pub struct Lane {
    pub name: &'static str,
    limit: usize,
    active: AtomicUsize,
    started: AtomicUsize,
    denied: AtomicUsize,
}

impl Lane {
    pub const fn new(name: &'static str, limit: usize) -> Self {
        Self { name, limit, active: AtomicUsize::new(0), started: AtomicUsize::new(0), denied: AtomicUsize::new(0) }
    }

    pub fn acquire(&'static self) -> Option<Lease> {
        let claimed = self.active.fetch_update(Ordering::AcqRel, Ordering::Relaxed, |used| {
            if used < self.limit { Some(used + 1) } else { None }
        });
        let acquired = claimed.is_ok();
        let count = if acquired { &self.started } else { &self.denied };
        count.fetch_add(1, Ordering::Relaxed);
        acquired.then(|| Lease(self))
    }

    pub fn spawn(&'static self, run: impl FnOnce() + Send + 'static) -> Option<std::thread::JoinHandle<()>> {
        self.acquire()?.spawn(run)
    }

    pub fn active(&self) -> usize { self.active.load(Ordering::Acquire) }
}

pub struct Lease(&'static Lane);
impl Lease {
    pub fn spawn(self, run: impl FnOnce() + Send + 'static) -> Option<std::thread::JoinHandle<()>> {
        let thread = std::thread::Builder::new().name(self.0.name.to_owned());
        thread.spawn(move || { let _slot = self; run(); }).ok()
    }
}
impl Drop for Lease {
    fn drop(&mut self) { self.0.active.fetch_sub(1, Ordering::Release); }
}

pub static POLLER:Lane=Lane::new("daozai-media",1);
// 允许旧实例正在退出与新实例短暂交接；阻塞任务跨缓存重建仍受此上限约束。
pub static ARTWORK:Lane=Lane::new("daozai-artwork",2);
pub static COVER:Lane=Lane::new("daozai-cover",2);
pub static LYRICS:Lane=Lane::new("daozai-lyrics",1);
pub static CONTROL:Lane=Lane::new("daozai-control",1);
/// 音量混合器读写；驱动卡住时最多占住这一个线程。
pub static VOLUME:Lane=Lane::new("daozai-volume",1);
pub static ASYNC:Lane=Lane::new("winrt-request",4);
pub static ASYNC_ARTWORK:Lane=Lane::new("winrt-artwork",2);
static MONITOR:Lane=Lane::new("daozai-diagnostics",1);
macro_rules! diagnostic_counters {
    ($($name:ident => $label:literal),+ $(,)?) => {
        $(pub static $name: AtomicUsize = AtomicUsize::new(0);)+
        const COUNTERS: &[(&str, &AtomicUsize)] = &[$(($label, &$name)),+];
    };
}

diagnostic_counters! {
    TIMEOUTS => "timeouts",
    REJECTED_DATA => "rejected_data",
    CONTROL_DROPPED => "control_dropped",
    TEXTURES => "textures",
    TEXTURE_BYTES => "texture_bytes",
    GALLEYS => "galleys",
}
/// 兼容渲染时 wgpu 显存分配器的报告：已用字节、预留字节、分配数、内存块数。全为 0 表示没有报告。
/// 进程内存上涨而这几项不变时，说明增长不在 wgpu 自己的分配里，而在图形驱动或系统组件里。
pub static GPU_ALLOCATOR:[AtomicUsize;4]=[const{AtomicUsize::new(0)};4];
/// DXGI 按进程统计的显存与共享内存占用（字节），含驱动内部分配。
pub static GPU_SEGMENTS:[AtomicUsize;2]=[const{AtomicUsize::new(0)};2];
/// 主界面画了多少帧（每次采样后清零）：闲置时本应很低，持续接近 60 帧/秒说明有东西在空转重绘。
pub static FRAMES:AtomicUsize=AtomicUsize::new(0);

struct Pending {
    _lease: Lease,
    ready: Box<dyn Fn() -> bool + Send>,
    after: Instant,
}

pub struct PendingRequests(Mutex<Vec<Pending>>);
impl PendingRequests {
    pub const fn new() -> Self { Self(Mutex::new(Vec::new())) }

    pub fn retain(&self, lease: Lease, ready: impl Fn() -> bool + Send + 'static, after: Instant) {
        let request = Pending { _lease: lease, ready: Box::new(ready), after };
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push(request);
    }

    pub fn reap(&self, now: Instant) {
        let mut batch = {
            let mut entries = self.0.lock().unwrap_or_else(|e| e.into_inner());
            if entries.iter().all(|request| request.after > now) { return; }
            std::mem::take(&mut *entries)
        };
        // A slow or reentrant WinRT status callback must not block another slot being registered.
        batch.retain(|request| request.after > now || !(request.ready)());
        if !batch.is_empty() {
            let mut entries = self.0.lock().unwrap_or_else(|e| e.into_inner());
            if entries.is_empty() { *entries = batch; } else { entries.append(&mut batch); }
        }
    }
}
pub static PENDING:PendingRequests=PendingRequests::new();

#[derive(Clone,Copy,Debug,Default)]
pub struct Snapshot {pub private_bytes:usize,pub working_bytes:usize,pub handles:u32,pub threads:u32}
impl Snapshot {
    pub fn abnormal(&self)->bool{self.private_bytes>=512*1024*1024 || self.threads>=128 || self.handles>=4096}
    /// 远超正常范围（正常约 20–40 线程、500–600 句柄、几百 MB）：继续运行会拖慢用户电脑。
    pub fn severe(&self)->bool{self.private_bytes>=1536*1024*1024 || self.threads>=400 || self.handles>=16384}
}

/// 资源保护：连续两次采样都严重超标时「熔断」，由界面暂停音乐读取与歌词等后台任务。
/// 只能触发一次，重启Jino的小岛后恢复；单次尖峰不会触发。
pub struct Guard(AtomicU8);
impl Guard {
    pub const fn new() -> Self { Self(AtomicU8::new(0)) }
    /// 返回 true 表示这次采样刚好触发熔断。
    pub fn observe(&self, value: &Snapshot) -> bool {
        let severe = value.severe();
        let previous = self.0.fetch_update(Ordering::AcqRel, Ordering::Acquire, |state| {
            match (state, severe) {
                (0, true) => Some(1),
                (1, false) => Some(0),
                (1, true) => Some(2),
                _ => None,
            }
        });
        severe && previous == Ok(1)
    }
    pub fn tripped(&self) -> bool { self.0.load(Ordering::Acquire) == 2 }
}
pub static GUARD:Guard=Guard::new();

#[cfg(windows)]
pub fn snapshot() -> Option<Snapshot> {
    use windows::{core::Owned, Win32::System::{
        Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS},
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
        Threading::{GetCurrentProcess, GetProcessHandleCount},
    }};

    let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let mut memory = PROCESS_MEMORY_COUNTERS_EX { cb: size, ..Default::default() };
    let mut handles = 0;
    let pid = std::process::id();
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    unsafe {
        let process = GetCurrentProcess();
        if !K32GetProcessMemoryInfo(process, std::ptr::from_mut(&mut memory).cast(), size).as_bool() {
            return None;
        }
        GetProcessHandleCount(process, &mut handles).ok()?;
        // PROCESSENTRY32W already contains the thread count for each process.
        let table = Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?);
        Process32FirstW(*table, &mut entry).ok()?;
        while entry.th32ProcessID != pid {
            Process32NextW(*table, &mut entry).ok()?;
        }
    }
    Some(Snapshot { private_bytes: memory.PrivateUsage, working_bytes: memory.WorkingSetSize, handles, threads: entry.cntThreads })
}
#[cfg(not(windows))]
pub fn snapshot()->Option<Snapshot>{None}

const LOG_LIMIT:u64=512*1024;
fn append(directory:&Path,line:&str)->std::io::Result<()> {append_rotating(directory,"resources",LOG_LIMIT,line)}

/// 追加到 `<name>.log`，超过上限时整份滚动为 `<name>.previous.log`，两份合计不超过 2 倍上限。
fn append_rotating(directory:&Path,name:&str,limit:u64,line:&str)->std::io::Result<()> {
    use std::io::{Error, ErrorKind, Write};
    static WRITERS: Mutex<()> = Mutex::new(());
    let remaining = limit.checked_sub(line.len() as u64)
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "resource record too large"))?;
    let _writer = WRITERS.lock().unwrap_or_else(|error| error.into_inner());
    std::fs::create_dir_all(directory)?;
    let path = directory.join(format!("{name}.log"));
    match std::fs::metadata(&path) {
        Ok(file) if file.len() > remaining => {
            std::fs::rename(&path, directory.join(format!("{name}.previous.log")))?;
        }
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    std::fs::OpenOptions::new().create(true).append(true).open(path)?.write_all(line.as_bytes())
}

/// 功能诊断日志（如歌词查找过程）：每份最多 256KB，写入失败不影响功能。
pub fn append_log(directory:&Path,file:&str,line:&str){
    let text=line.trim_end();
    let limit=text.char_indices().nth(2048).map_or(text.len(),|(offset,_)|offset);
    let mut entry=String::with_capacity(limit+1);
    entry.push_str(&text[..limit]);
    entry.push('\n');
    let _=append_rotating(directory,file.strip_suffix(".log").unwrap_or(file),256*1024,&entry);
}

fn record(value:Snapshot)->String {
    use std::fmt::Write;
    static LAST:Mutex<Option<Instant>>=Mutex::new(None);
    let read=|v:&AtomicUsize|v.load(Ordering::Relaxed);
    let wall=std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_secs();
    let build=option_env!("DAOZAI_BUILD_LABEL").unwrap_or(env!("CARGO_PKG_VERSION"));
    let mut line=String::with_capacity(560);
    let _=write!(line,"time={wall} build={build} pid={} private={} working={} handles={} threads={} abnormal={}",std::process::id(),value.private_bytes,value.working_bytes,value.handles,value.threads,value.abnormal());
    for &(key, counter) in COUNTERS {
        let _=write!(line," {key}={}",read(counter));
    }
    let at=Instant::now();
    let elapsed=LAST.lock().unwrap_or_else(|e|e.into_inner()).replace(at).map(|t|at.saturating_duration_since(t).as_secs_f64());
    let frames=FRAMES.swap(0,Ordering::Relaxed);
    line.push_str(" fps=");
    match elapsed {
        Some(s) if s>0.5 => {let _=write!(line,"{:.1}",frames as f64/s);}
        _ => line.push('-'),
    }
    let (failures,submit)=eframe::egui_wgpu::winit::take_surface_failures();
    if submit!=0 || failures.iter().any(|n|*n!=0) {
        let skipped=failures.iter().copied().fold(0usize,usize::saturating_add);
        let _=write!(line," wgpu_skipped={skipped}");
        for (name,count) in ["timeout","outdated","lost","oom","other"].into_iter().zip(failures){let _=write!(line," wgpu_surface_{name}={count}");}
        let _=write!(line," wgpu_skip_submit={submit}");
    }
    #[cfg(windows)]
    {
        let (created,reused)=wgpu::hal::dx12::upload_buffer_stats();
        if created+reused>0 {
            let _=write!(line," dx12_upload_created={created} dx12_upload_reused={reused}");
        }
    }
    for lane in [&POLLER,&ARTWORK,&COVER,&LYRICS,&CONTROL,&VOLUME,&ASYNC,&ASYNC_ARTWORK,&MONITOR] {
        let _=write!(line," {}={}/{}/{}/{}",lane.name,lane.active(),lane.limit,read(&lane.started),read(&lane.denied));
    }
    let [allocated,reserved,allocations,blocks]=GPU_ALLOCATOR.each_ref().map(|value|value.load(Ordering::Relaxed));
    if reserved>0 {
        let _=write!(line," gpu_allocated={allocated} gpu_reserved={reserved} gpu_allocations={allocations} gpu_blocks={blocks}");
    }
    let [local,shared]=GPU_SEGMENTS.each_ref().map(|value|value.load(Ordering::Relaxed));
    if local+shared>0 {let _=write!(line," gpu_local={local} gpu_shared={shared}");}
    line.push('\n');line
}

/// 持有期间每 30 秒采样；销毁后唤醒退出，不让界面等待后台线程。
pub struct Monitor { _stop:std::sync::mpsc::Sender<()> }
impl Monitor {
    pub fn start(directory:PathBuf)->Option<Self>{
        let (cancel,signal)=std::sync::mpsc::channel();
        MONITOR.spawn(move|| {
            let anomaly=directory.join("last-resource-anomaly.log");
            let guard_log=directory.join("resource-guard.log");
            while let Err(std::sync::mpsc::TryRecvError::Empty)=signal.try_recv() {
                let delay=snapshot().map_or(Duration::from_secs(30),|sample|{
                    let abnormal=sample.abnormal();
                    let activate=GUARD.observe(&sample);
                    let entry=record(sample);
                    let _=append(&directory,&entry);
                    if abnormal {let _=std::fs::write(&anomaly,&entry);}
                    if activate {let _=std::fs::write(&guard_log,format!("已自动暂停音乐信息、封面与歌词读取\n{entry}"));}
                    Duration::from_secs(if abnormal {5} else {30})
                });
                if !matches!(signal.recv_timeout(delay),Err(std::sync::mpsc::RecvTimeoutError::Timeout)){return;}
            }
        })?;
        Some(Self{_stop:cancel})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reaping_a_delayed_request_allows_another_to_be_registered() {
        static LANE: Lane = Lane::new("resource-reentrant-test", 2);
        let requests = std::sync::Arc::new(PendingRequests::new());
        let weak = std::sync::Arc::downgrade(&requests);
        let now = Instant::now();
        requests.retain(LANE.acquire().unwrap(), move || {
            let queue = weak.upgrade().unwrap();
            assert!(queue.0.try_lock().is_ok(), "request callback retained the queue lock");
            queue.retain(LANE.acquire().unwrap(), || true, now + Duration::from_secs(1));
            true
        }, now);
        requests.reap(now);
        assert_eq!(LANE.active(), 1);
        requests.reap(now + Duration::from_secs(1));
        assert_eq!(LANE.active(), 0);
    }
    #[test]
    fn blocked_jobs_have_a_process_wide_bound_and_release_their_slots(){
        static LANE:Lane=Lane::new("resource-test",2);
        let (tx,rx)=std::sync::mpsc::channel::<()>();let (tx2,rx2)=std::sync::mpsc::channel::<()>();
        let a=LANE.spawn(move||{let _=rx.recv();}).unwrap();let b=LANE.spawn(move||{let _=rx2.recv();}).unwrap();
        for _ in 0..10_000 {assert!(LANE.spawn(||panic!("不得启动额外任务")).is_none());}
        assert_eq!(LANE.active(),2);drop((tx,tx2));a.join().unwrap();b.join().unwrap();
        assert_eq!(LANE.active(),0);LANE.spawn(||{}).unwrap().join().unwrap();
    }
    #[test]
    fn cancellation_does_not_release_a_still_running_request(){
        static LANE:Lane=Lane::new("async-test",1);
        let pending=PendingRequests::new();let completed=std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag=completed.clone();let now=Instant::now();
        pending.retain(LANE.acquire().unwrap(),move||flag.load(Ordering::Relaxed),now+Duration::from_secs(30));
        for second in 0..120 {pending.reap(now+Duration::from_secs(second));assert!(LANE.acquire().is_none());}
        completed.store(true,Ordering::Relaxed);pending.reap(now+Duration::from_secs(120));assert!(LANE.acquire().is_some());
    }
    #[test]
    fn diagnostic_history_rotates_and_rejects_oversized_records(){
        let root=std::env::temp_dir().join(format!("daozai-resource-log-{}",std::process::id()));
        let line="x".repeat(LOG_LIMIT as usize/3);
        for _ in 0..12{append(&root,&line).unwrap();}
        assert!(append(&root,&"x".repeat(LOG_LIMIT as usize+1)).is_err());
        for name in ["resources.log","resources.previous.log"] {let path=root.join(name);assert!(std::fs::metadata(&path).unwrap().len()<=LOG_LIMIT);std::fs::remove_file(path).unwrap();}
        std::fs::remove_dir(root).unwrap();
        let line=record(Snapshot::default());assert!(line.len()<4096);assert!(line.contains("daozai-cover="));
    }
    #[test]
    fn guard_trips_once_after_two_consecutive_severe_samples(){
        let guard=Guard::new();
        let normal=Snapshot{private_bytes:300*1024*1024,threads:30,handles:600,..Default::default()};
        let leaking=Snapshot{threads:9078,handles:58916,..normal};
        assert!(!guard.observe(&leaking),"单次尖峰不熔断");
        assert!(!guard.observe(&normal));assert!(!guard.observe(&leaking));
        assert!(guard.observe(&leaking),"连续两次严重超标才熔断");assert!(guard.tripped());
        assert!(!guard.observe(&leaking),"只通知一次");
        for value in [Snapshot{private_bytes:2*1024*1024*1024,..normal},Snapshot{handles:20000,..normal},Snapshot{threads:500,..normal}] {assert!(value.severe());}
        assert!(!normal.severe() && !Snapshot{private_bytes:900*1024*1024,threads:120,handles:4000,..normal}.severe(),"偏高但未失控时不打断用户");
    }
    #[test]
    fn feature_logs_rotate_and_cap_each_line(){
        let root=std::env::temp_dir().join(format!("daozai-feature-log-{}",std::process::id()));
        for _ in 0..400 {append_log(&root,"lyrics.log",&"字".repeat(5000));}
        for name in ["lyrics.log","lyrics.previous.log"] {
            let path=root.join(name);let text=std::fs::read_to_string(&path).unwrap();
            assert!(text.len()<=256*1024);assert!(text.lines().all(|line|line.chars().count()==2048));
            std::fs::remove_file(path).unwrap();
        }
        std::fs::remove_dir(root).unwrap();
    }
    #[cfg(windows)]
    #[test]
    fn sampling_does_not_leak_snapshot_handles(){
        // 句柄数是整个测试进程的，并行的其他测试也会开关线程和连接；取三轮中增长最小的一轮判断。
        // 真正的泄漏每次采样至少多一个句柄，100 次采样会多出上百个，三轮都会超标。
        let growth=(0..3).map(|_|{
            let before=snapshot().unwrap();for _ in 0..100{let sample=snapshot().unwrap();assert!(sample.threads>0 && sample.private_bytes>0);}
            snapshot().unwrap().handles.saturating_sub(before.handles)
        }).min().unwrap();
        assert!(growth<=8,"采样 100 次后句柄增长 {growth} 个");
    }
}
