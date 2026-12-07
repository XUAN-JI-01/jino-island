//! DXGI identifies adapters. WDDM supplies per-engine time, resident bytes and, when exposed
//! by the display driver, temperature in tenths of a degree. No D3D device is created here.
use super::Reading;
use ::windows::{
    core::{w, PWSTR},
    Wdk::Graphics::Direct3D::*,
    Win32::{Foundation::LUID, Graphics::Dxgi::*, System::Performance::*},
};
use std::{collections::HashSet, time::Instant};

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(super) struct GpuCandidate {
    pub dedicated: u64,
    pub counters: bool,
    pub active: bool,
    pub outputs: bool,
}
impl GpuCandidate {
    fn rank(self) -> (u64, bool, bool, bool) {
        (self.dedicated, self.counters, self.active, self.outputs)
    }
}
pub(super) fn pick_gpu(options: &[GpuCandidate]) -> Option<usize> {
    let mut choice = None;
    for (i, candidate) in options.iter().enumerate() {
        if choice.is_none_or(|selected: usize| candidate.rank() > options[selected].rank()) {
            choice = Some(i);
        }
    }
    choice
}
pub(super) fn luid_key(id: LUID) -> String {
    format!("luid_0x{:08x}_0x{:08x}", id.HighPart as u32, id.LowPart)
}
pub(super) fn engine_counter_luids() -> Option<HashSet<String>> {
    let mut chars = 0;
    let wildcard = w!(r"\GPU Engine(*)\Running Time");
    let status = unsafe { PdhExpandWildCardPathW(None, wildcard, PWSTR::null(), &mut chars, 0) };
    if status != PDH_MORE_DATA && status != 0 {
        return None;
    }
    if !(1..=8_000_000).contains(&chars) {
        return None;
    }
    let mut strings = vec![0u16; chars as usize + 1];
    chars = strings.len() as u32;
    if unsafe { PdhExpandWildCardPathW(None, wildcard, PWSTR(strings.as_mut_ptr()), &mut chars, 0) }
        != 0
    {
        return None;
    }
    let ids: HashSet<_> = strings
        .split(|&v| v == 0)
        .filter_map(|entry| {
            let ascii = String::from_utf16_lossy(entry).to_ascii_lowercase();
            const ID_WIDTH: usize = "luid_0x00000000_0x00000000".len();
            let i = ascii.find("luid_0x")?;
            let key = ascii.get(i..i + ID_WIDTH)?;
            let (hi, lo) = key.strip_prefix("luid_0x")?.split_once("_0x")?;
            if hi.len() != 8
                || lo.len() != 8
                || !hi.bytes().chain(lo.bytes()).all(|b| b.is_ascii_hexdigit())
            {
                return None;
            }
            Some(key.to_owned())
        })
        .collect();
    (!ids.is_empty()).then_some(ids)
}

#[derive(Clone, Copy)]
enum Statistic {
    Device,
    Engine(u32),
    Memory(u32),
}
impl Statistic {
    fn query(self, adapter: LUID) -> Option<D3DKMT_QUERYSTATISTICS_RESULT> {
        let mut stats = D3DKMT_QUERYSTATISTICS {
            AdapterLuid: adapter,
            ..Default::default()
        };
        stats.Type = match self {
            Self::Device => D3DKMT_QUERYSTATISTICS_ADAPTER,
            Self::Engine(node) => {
                stats.Anonymous.QueryNode.NodeId = node;
                D3DKMT_QUERYSTATISTICS_NODE
            }
            Self::Memory(index) => {
                stats.Anonymous.QuerySegment.SegmentId = index;
                D3DKMT_QUERYSTATISTICS_SEGMENT
            }
        };
        unsafe { D3DKMTQueryStatistics(&raw mut stats) }.ok().ok()?;
        Some(stats.QueryResult)
    }
}
fn engine_ticks(luid: LUID, index: u32) -> Option<i64> {
    Some(unsafe {
        Statistic::Engine(index)
            .query(luid)?
            .NodeInformation
            .GlobalInformation
            .RunningTime
    })
}
fn has_activity(luid: LUID) -> bool {
    let Some(raw) = Statistic::Device.query(luid) else {
        return false;
    };
    (0..unsafe { raw.AdapterInformation.NodeCount }.min(256))
        .any(|i| engine_ticks(luid, i).is_some_and(|t| t > 0))
}
fn wide(buffer: &[u16]) -> String {
    String::from_utf16_lossy(buffer.split(|&u| u == 0).next().unwrap_or_default())
}

struct Adapter(u32);
impl Adapter {
    fn open(luid: LUID) -> Option<Self> {
        let mut open = D3DKMT_OPENADAPTERFROMLUID {
            AdapterLuid: luid,
            ..Default::default()
        };
        unsafe { D3DKMTOpenAdapterFromLuid(&mut open) }.ok().ok()?;
        Some(Self(open.hAdapter))
    }
    fn read<T>(&self, kind: KMTQUERYADAPTERINFOTYPE, data: &mut T) -> Option<()> {
        let mut request = D3DKMT_QUERYADAPTERINFO {
            hAdapter: self.0,
            Type: kind,
            pPrivateDriverData: (data as *mut T).cast(),
            PrivateDriverDataSize: size_of::<T>() as u32,
        };
        unsafe { D3DKMTQueryAdapterInfo(&mut request) }.ok().ok()
    }
    fn name_for(&self, engine: u32) -> Option<&'static str> {
        let mut meta = D3DKMT_NODEMETADATA {
            NodeOrdinalAndAdapterIndex: engine,
            ..Default::default()
        };
        self.read(KMTQAITYPE_NODEMETADATA, &mut meta)?;
        let friendly = meta.NodeData.FriendlyName;
        match meta.NodeData.EngineType {
            DXGK_ENGINE_TYPE_3D => Some("3D"),
            DXGK_ENGINE_TYPE_COPY => Some("复制"),
            DXGK_ENGINE_TYPE_VIDEO_DECODE => Some("视频解码"),
            DXGK_ENGINE_TYPE_VIDEO_ENCODE => Some("视频编码"),
            DXGK_ENGINE_TYPE_VIDEO_PROCESSING => Some("视频处理"),
            DXGK_ENGINE_TYPE_OTHER
                if wide(&friendly).to_ascii_lowercase().starts_with("compute") =>
            {
                Some("计算")
            }
            _ => None,
        }
    }
    fn temperature(&self) -> Option<f32> {
        let mut sensors = D3DKMT_ADAPTER_PERFDATA::default();
        self.read(KMTQAITYPE_ADAPTERPERFDATA, &mut sensors)?;
        let tenths = sensors.Temperature;
        (1..1300).contains(&tenths).then_some(tenths as f32 * 0.1)
    }
}
impl Drop for Adapter {
    fn drop(&mut self) {
        let _ = unsafe { D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: self.0 }) };
    }
}

pub(super) struct Graphics {
    id: LUID,
    name: String,
    kernel: Option<Adapter>,
    segments: u32,
    capacity: [u64; 2],
    engines: Vec<(Option<&'static str>, i64)>,
    last: Option<Instant>,
}
impl Graphics {
    pub fn open() -> Option<Self> {
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
        let mut devices = Vec::new();
        for id in 0..64 {
            let Ok(adapter) = (unsafe { factory.EnumAdapters1(id) }) else {
                break;
            };
            let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
                continue;
            };
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0 {
                devices.push((desc, unsafe { adapter.EnumOutputs(0) }.is_ok()));
            }
        }
        let max = devices.iter().map(|(d, _)| d.DedicatedVideoMemory).max()?;
        // Wildcard lists can contain a counter for every GPU-using process. Only request one
        // when DXGI actually lists equally sized candidate adapters.
        let tied = devices
            .iter()
            .filter(|(d, _)| d.DedicatedVideoMemory == max)
            .take(2)
            .count()
            > 1;
        let counters = if tied { engine_counter_luids() } else { None };
        let scores: Vec<_> = devices
            .iter()
            .map(|(d, output)| GpuCandidate {
                dedicated: d.DedicatedVideoMemory as u64,
                counters: counters
                    .as_ref()
                    .is_none_or(|set| set.contains(&luid_key(d.AdapterLuid))),
                active: tied && has_activity(d.AdapterLuid),
                outputs: *output,
            })
            .collect();
        let selected = pick_gpu(&scores)?;
        let desc = devices[selected].0;
        let id = desc.AdapterLuid;
        let info = unsafe { Statistic::Device.query(id)?.AdapterInformation };
        let name = wide(&desc.Description);
        let kernel = Adapter::open(id);
        let engines = (0..info.NodeCount.min(256))
            .map(|i| (kernel.as_ref().and_then(|k| k.name_for(i)), 0))
            .collect();
        let message = format!(
            "{} 显卡 {}，适配器 {}，引擎 {}，内存段 {}",
            chrono::Local::now().format("%m-%d %H:%M:%S"),
            name,
            luid_key(id),
            info.NodeCount,
            info.NbSegments
        );
        crate::resources::append_log(
            &crate::model::config_dir().join("diagnostics"),
            "performance-gpu",
            &message,
        );
        Some(Self {
            id,
            name,
            kernel,
            segments: info.NbSegments.min(512),
            capacity: [
                desc.DedicatedVideoMemory as u64,
                desc.SharedSystemMemory as u64,
            ],
            engines,
            last: None,
        })
    }

    pub fn sample(&mut self, now: Instant, want_temperature: bool, out: &mut Reading) -> bool {
        let seconds = self
            .last
            .replace(now)
            .map(|old| now.saturating_duration_since(old).as_secs_f64())
            .filter(|&s| s > 0. && s <= 5.);
        for (index, (kind, previous)) in self.engines.iter_mut().enumerate() {
            let Some(ticks) = engine_ticks(self.id, index as u32) else {
                return false;
            };
            let diff = ticks
                .checked_sub(std::mem::replace(previous, ticks))
                .filter(|&v| v >= 0);
            if let Some((delta, period)) = diff.zip(seconds) {
                let busy = (delta as f64 / (100_000. * period)).clamp(0., 100.) as f32;
                out.gpu = Some(out.gpu.unwrap_or(0.).max(busy));
                if let Some(label) = *kind {
                    if let Some((_, entry)) = out.gpu_engines.iter_mut().find(|(k, _)| *k == label)
                    {
                        *entry = entry.max(busy);
                    } else {
                        out.gpu_engines.push((label, busy));
                    }
                }
            }
        }
        out.gpu_name.clone_from(&self.name);
        if want_temperature {
            out.gpu_temp = self.kernel.as_ref().and_then(Adapter::temperature);
        }
        let mut used = [0u64; 2];
        for i in 0..self.segments {
            let Some(stats) = Statistic::Memory(i).query(self.id) else {
                return true;
            };
            let segment = unsafe { stats.SegmentInformation };
            let slot = usize::from(segment.Aperture != 0);
            used[slot] = used[slot].saturating_add(segment.BytesResident);
        }
        let [local, shared] = std::array::from_fn(|i| {
            let total = self.capacity[i];
            (total != 0).then_some((used[i], total))
        });
        out.video_memory = local;
        out.shared_memory = shared;
        true
    }
}
