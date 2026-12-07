use super::{BrightnessDevice, RadioState, Reading, Screen};
use std::collections::{HashMap, HashSet};
use windows::{
    core::{w, BSTR, PCWSTR, VARIANT},
    Devices::{
        Bluetooth::BluetoothAdapter,
        Radios::{Radio, RadioAccessStatus, RadioKind, RadioState as WinState},
    },
    Foundation::IAsyncOperation,
    Win32::{
        Devices::Display::{
            CapabilitiesRequestAndCapabilitiesReply, DestroyPhysicalMonitors, GetCapabilitiesStringLength,
            GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR,
            GetVCPFeatureAndVCPFeatureReply, SetMonitorBrightness, SetVCPFeature, PHYSICAL_MONITOR,
        },
        Foundation::HANDLE,
        Graphics::Gdi::HMONITOR,
        System::{
            Com::{
                CoCreateInstance, CoSetProxyBlanket, CLSCTX_INPROC_SERVER, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
            },
            Ole::{
                SafeArrayGetDim, SafeArrayGetElement, SafeArrayGetElemsize, SafeArrayGetLBound,
                SafeArrayGetUBound,
            },
            Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE},
            WinRT::{
                RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED, RO_INIT_SINGLETHREADED, RO_INIT_TYPE,
            },
            Wmi::{
                IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
                WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_GENERIC_FLAG_TYPE,
            },
        },
    },
};
#[path = "software_dimming.rs"]
mod software;
#[path = "monitor_topology.rs"]
mod topology;
use topology::{active_config, physical_map, pnp_instance, wide_text, Desktop, PhysicalName, Source, Target};
use windows::Win32::UI::HiDpi::{
    SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};

/// Balance successful initializations, including S_FALSE. An existing apartment with a
/// different model can still be used by this thread.
struct Apartment(bool);
impl Apartment {
    fn new(mode: RO_INIT_TYPE) -> Self {
        Self(unsafe { RoInitialize(mode) }.is_ok())
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { RoUninitialize() }
        }
    }
}

pub(super) type Permission = windows::core::Result<IAsyncOperation<RadioAccessStatus>>;
pub(super) fn permission() -> Permission {
    // Windows requires the permission request to originate on the UI thread.
    thread_local! {static UI_APARTMENT:Apartment=Apartment::new(RO_INIT_SINGLETHREADED);}
    UI_APARTMENT.with(|_| Radio::RequestAccessAsync())
}

fn enumerate() -> (Vec<Radio>, bool) {
    let mut out = Vec::new();
    let all = Radio::GetRadiosAsync().and_then(|op| op.get());
    let complete = all.is_ok();
    if let Ok(list) = all {
        for radio in list {
            out.push(radio);
        }
    }
    if !out.iter().any(|r| r.Kind().ok() == Some(RadioKind::Bluetooth)) {
        if let Ok(radio) = BluetoothAdapter::GetDefaultAsync()
            .and_then(|op| op.get())
            .and_then(|adapter| adapter.GetRadioAsync())
            .and_then(|op| op.get())
        {
            out.push(radio);
        }
    }
    (out, complete)
}
fn kind(index: usize) -> RadioKind {
    if index == 0 {
        RadioKind::WiFi
    } else {
        RadioKind::Bluetooth
    }
}

fn summarize(states: &[WinState], complete: bool) -> RadioState {
    if states.is_empty() {
        return if complete {
            RadioState::Missing
        } else {
            RadioState::Unknown
        };
    }
    let on = states.contains(&WinState::On);
    let off = states.contains(&WinState::Off);
    match (on, off) {
        (true, true) => RadioState::Mixed,
        (true, false) => RadioState::On,
        (false, true) => RadioState::Off,
        _ if states.iter().all(|s| *s == WinState::Disabled) => RadioState::Locked,
        _ => RadioState::Unknown,
    }
}
pub(super) fn radios() -> [RadioState; 2] {
    let _apartment = Apartment::new(RO_INIT_MULTITHREADED);
    let (devices, complete) = enumerate();
    [0, 1].map(|index| {
        let states: Vec<_> = devices
            .iter()
            .filter(|r| r.Kind().ok() == Some(kind(index)))
            .map(|r| r.State().unwrap_or(WinState::Unknown))
            .collect();
        summarize(&states, complete)
    })
}
pub(super) fn set_radio(permission: Permission, index: usize, on: bool) -> Result<(), &'static str> {
    let _apartment = Apartment::new(RO_INIT_MULTITHREADED);
    let access = permission
        .and_then(|op| op.get())
        .map_err(|_| "无法请求无线电权限，请打开系统设置")?;
    if access != RadioAccessStatus::Allowed {
        return Err("Windows 未允许切换，请打开对应系统设置");
    }
    let wanted = if on { WinState::On } else { WinState::Off };
    let (devices, _) = enumerate();
    let mut found = false;
    let mut denied = false;
    for device in devices.iter().filter(|r| r.Kind().ok() == Some(kind(index))) {
        let state = device.State().unwrap_or(WinState::Unknown);
        if state == WinState::Disabled || state == WinState::Unknown {
            continue;
        }
        found = true;
        if wanted != state
            && device.SetStateAsync(wanted).and_then(|op| op.get()).ok() != Some(RadioAccessStatus::Allowed)
        {
            denied = true;
        }
    }
    if !found {
        Err("设备已移除或受硬件开关控制")
    } else if denied {
        Err("设备拒绝切换，请在 Windows 设置中检查")
    } else {
        Ok(())
    }
}

const NO_BRIGHTNESS: &str = "未读取到硬件亮度，请检查显示器的 DDC/CI 设置";
const NO_INTERNAL_BRIGHTNESS: &str = "未能读取内屏亮度，请检查 Windows 显示设置";
const NO_IDENTITY: &str = "Windows 未提供可区分的显示器身份";
const MIRRORED: &str = "Windows 无法区分这些镜像屏的亮度接口";
const DISCONNECTED: &str = "所选显示器已断开或已更换";
const WRITE_REJECTED: &str = "显示器拒绝调整亮度，请检查 DDC/CI 设置";
const WMI_REJECTED: &str = "Windows 未允许调整此显示器的亮度";
const NO_READBACK: &str = "调整后未能读回显示器亮度";
const DIFFERENT: &str = "显示器返回的实际亮度与设置值不同";

fn unavailable(error: &'static str) -> Reading<Option<u8>> {
    Reading {
        value: None,
        error: Some(error),
    }
}

#[derive(Clone, Copy, Debug)]
struct Scale {
    min: u32,
    current: u32,
    max: u32,
}

impl Scale {
    fn new(min: u32, current: u32, max: u32) -> Option<Self> {
        (max > min && (min..=max).contains(&current)).then_some(Self { min, current, max })
    }

    fn percent(self, raw: u32) -> u8 {
        let range = u64::from(self.max - self.min);
        ((u64::from(raw - self.min) * 100 + range / 2) / range) as u8
    }

    fn raw(self, percent: u8) -> u32 {
        self.min + ((u64::from(self.max - self.min) * u64::from(percent.min(100)) + 50) / 100) as u32
    }
}

#[derive(Default)]
struct Physical(Vec<PHYSICAL_MONITOR>, usize);
impl Drop for Physical {
    fn drop(&mut self) {
        if !self.0.is_empty() {
            unsafe {
                let _ = DestroyPhysicalMonitors(&self.0);
            }
        }
    }
}

impl Physical {
    fn open(monitor: HMONITOR) -> Option<Self> {
        unsafe {
            let mut count = 0;
            GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &mut count).ok()?;
            if count == 0 {
                return None;
            }
            let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
            if GetPhysicalMonitorsFromHMONITOR(monitor, &mut monitors).is_err() {
                return Some(Self(Vec::new(), count as usize));
            }
            Some(Self(monitors, count as usize))
        }
    }
}

fn capabilities_model(handle: HANDLE) -> Option<String> {
    let mut len = 0;
    if unsafe { GetCapabilitiesStringLength(handle, &mut len) } == 0 || !(1..=65536).contains(&len) {
        return None;
    }
    let mut bytes = vec![0; len as usize];
    if unsafe { CapabilitiesRequestAndCapabilitiesReply(handle, &mut bytes) } == 0 {
        return None;
    }
    let caps =
        std::str::from_utf8(&bytes[..bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len())]).ok()?;
    let start = caps.to_ascii_lowercase().find("model(")? + "model(".len();
    let model = caps[start..].split_once(')')?.0.trim();
    (!model.is_empty() && !model.contains('(')).then(|| model.to_owned())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ddc {
    HighLevel,
    Vcp,
}
impl Ddc {
    fn read(self, handle: HANDLE) -> Option<Scale> {
        let (mut min, mut current, mut max) = (0, 0, 0);
        let ok = unsafe {
            match self {
                Self::HighLevel => GetMonitorBrightness(handle, &mut min, &mut current, &mut max),
                Self::Vcp => {
                    GetVCPFeatureAndVCPFeatureReply(handle, 0x10, None, &mut current, Some(&mut max))
                }
            }
        };
        if ok == 0 {
            None
        } else {
            Scale::new(min, current, max)
        }
    }

    fn write(self, handle: HANDLE, raw: u32) -> bool {
        unsafe {
            match self {
                Self::HighLevel => SetMonitorBrightness(handle, raw) != 0,
                Self::Vcp => SetVCPFeature(handle, 0x10, raw) != 0,
            }
        }
    }
}

fn verified(value: Option<u8>, expected: u8, rejected: Option<&'static str>) -> Reading<Option<u8>> {
    let error = rejected.or(match value {
        None => Some(NO_READBACK),
        Some(actual) if actual != expected => Some(DIFFERENT),
        _ => None,
    });
    Reading { value, error }
}

fn adjust_ddc(
    set: Option<u8>,
    mut read: impl FnMut(Ddc) -> Option<Scale>,
    mut write: impl FnMut(Ddc, u32) -> Result<bool, &'static str>,
) -> Reading<Option<u8>> {
    let mut last = None;
    for api in [Ddc::HighLevel, Ddc::Vcp] {
        let Some(range) = read(api) else { continue };
        let Some(percent) = set else {
            return Reading::new(Some(range.percent(range.current)));
        };
        let target = range.raw(percent);
        if target == range.current {
            return Reading::new(Some(range.percent(range.current)));
        }
        let accepted = match write(api, target) {
            Ok(ok) => ok,
            Err(reason) => return unavailable(reason),
        };
        last = Some((api, range.percent(target), accepted));
        if accepted {
            break;
        }
    }
    let Some((api, expected, accepted)) = last else {
        return unavailable(NO_BRIGHTNESS);
    };
    let alternate = if api == Ddc::HighLevel {
        Ddc::Vcp
    } else {
        Ddc::HighLevel
    };
    let current = read(api)
        .or_else(|| read(alternate))
        .map(|r| r.percent(r.current));
    verified(current, expected, (!accepted).then_some(WRITE_REJECTED))
}
fn wbem() -> Option<IWbemServices> {
    unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let empty = BSTR::new();
        let services = locator
            .ConnectServer(&BSTR::from(r"ROOT\WMI"), &empty, &empty, &empty, 0, &empty, None)
            .ok()?;
        CoSetProxyBlanket(
            &services,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
        .ok()?;
        Some(services)
    }
}
fn query(services: &IWbemServices, wql: &str) -> Vec<IWbemClassObject> {
    let mut objects = Vec::new();
    unsafe {
        let flags = WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY;
        let Ok(rows) = services.ExecQuery(&BSTR::from("WQL"), &BSTR::from(wql), flags, None) else {
            return objects;
        };
        loop {
            let mut row = [None];
            let mut count = 0;
            let status = rows.Next(1500, &mut row, &mut count);
            if status.is_err() || count == 0 {
                break;
            }
            if let Some(o) = row[0].take() {
                objects.push(o);
            }
        }
    }
    objects
}
fn field(obj: &IWbemClassObject, name: PCWSTR) -> Option<VARIANT> {
    let mut value = VARIANT::default();
    unsafe { obj.Get(name, 0, &mut value, None, None) }.ok()?;
    Some(value)
}
fn string_field(obj: &IWbemClassObject, name: PCWSTR) -> Option<String> {
    BSTR::try_from(&field(obj, name)?).ok().map(|s| s.to_string())
}
fn same_instance(instance: &str, id: &str) -> bool {
    // WMI appends a numeric target suffix, e.g. DISPLAY\BOE...\..._0.
    let canonical = instance
        .rsplit_once('_')
        .filter(|(_, s)| !s.is_empty() && s.bytes().all(|ch| ch.is_ascii_digit()))
        .map_or(instance, |(i, _)| i);
    instance.eq_ignore_ascii_case(id) || canonical.eq_ignore_ascii_case(id)
}

struct WmiPanel {
    instance: String,
    value: u8,
    levels: Vec<u8>,
}

fn current_brightness(obj: &IWbemClassObject) -> Option<u8> {
    let value = u32::try_from(&field(obj, w!("CurrentBrightness"))?).ok()?;
    (value <= 100).then_some(value as u8)
}

fn supported_levels(obj: &IWbemClassObject) -> Option<Vec<u8>> {
    let value = field(obj, w!("Level"))?;
    unsafe {
        // WmiMonitorBrightness.Level is a one-dimensional SAFEARRAY of uint8.
        let variant = value.as_raw().Anonymous.Anonymous;
        if variant.vt != 0x2011 {
            return None;
        } // VT_ARRAY | VT_UI1
        let array: *mut windows::Win32::System::Com::SAFEARRAY = variant.Anonymous.parray.cast();
        if array.is_null() || SafeArrayGetDim(array) != 1 || SafeArrayGetElemsize(array) != 1 {
            return None;
        }
        let lo = SafeArrayGetLBound(array, 1).ok()?;
        let hi = SafeArrayGetUBound(array, 1).ok()?;
        if !(0..=255).contains(&hi.checked_sub(lo)?) {
            return None;
        }
        let mut levels = Vec::new();
        for i in lo..=hi {
            let mut byte = 0u8;
            SafeArrayGetElement(array, &i, (&mut byte as *mut u8).cast()).ok()?;
            if byte <= 100 {
                levels.push(byte);
            }
        }
        Some(levels)
    }
}

fn wmi_panels(services: &IWbemServices, writing: bool) -> Vec<WmiPanel> {
    let sql = if writing {
        "SELECT InstanceName, CurrentBrightness, Level FROM WmiMonitorBrightness WHERE Active=TRUE"
    } else {
        "SELECT InstanceName, CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE"
    };
    query(services, sql)
        .iter()
        .filter_map(|o| {
            Some(WmiPanel {
                instance: string_field(o, w!("InstanceName"))?,
                value: current_brightness(o)?,
                levels: if writing {
                    supported_levels(o).unwrap_or_default()
                } else {
                    Vec::new()
                },
            })
        })
        .collect()
}

fn instance_path(class: &str, instance: &str) -> String {
    let key = instance.replace('\\', r"\\").replace('"', "\\\"");
    format!(r#"{class}.InstanceName="{key}""#)
}

fn get_object(s: &IWbemServices, path: &str) -> Option<IWbemClassObject> {
    let mut obj = None;
    unsafe {
        s.GetObject(
            &BSTR::from(path),
            WBEM_GENERIC_FLAG_TYPE(0),
            None,
            Some(&mut obj),
            None,
        )
    }
    .ok()?;
    obj
}

fn active_instance(s: &IWbemServices, class: &str, instance: &str) -> Option<IWbemClassObject> {
    let obj = get_object(s, &instance_path(class, instance))?;
    (bool::try_from(&field(&obj, w!("Active"))?).ok()?
        && string_field(&obj, w!("InstanceName"))?.eq_ignore_ascii_case(instance))
    .then_some(obj)
}

fn wmi_set(s: &IWbemServices, instance: &str, value: u8) -> Option<()> {
    const METHODS: &str = "WmiMonitorBrightnessMethods";
    active_instance(s, METHODS, instance)?;
    let class = get_object(s, METHODS)?;
    unsafe {
        let mut signature = None;
        class
            .GetMethod(w!("WmiSetBrightness"), 0, &mut signature, std::ptr::null_mut())
            .ok()?;
        let args = signature?.SpawnInstance(0).ok()?;
        args.Put(w!("Brightness"), 0, &VARIANT::from(value), 0).ok()?;
        args.Put(w!("Timeout"), 0, &VARIANT::from(0i32), 0).ok()?;
        let mut output = None;
        s.ExecMethod(
            &BSTR::from(instance_path(METHODS, instance).as_str()),
            &BSTR::from("WmiSetBrightness"),
            WBEM_GENERIC_FLAG_TYPE(0),
            None,
            &args,
            Some(&mut output),
            None,
        )
        .ok()?;
        (u32::try_from(&field(&output?, w!("ReturnValue"))?).ok()? == 0).then_some(())
    }
}

fn wmi_match(target: &Target, panels: &[WmiPanel], single: bool) -> Option<usize> {
    if let Some(pnp) = pnp_instance(&target.path) {
        let mut matching = panels
            .iter()
            .enumerate()
            .filter(|(_, p)| same_instance(&p.instance, &pnp));
        let (index, _) = matching.next()?;
        return matching.next().is_none().then_some(index);
    }
    // A lone WMI panel could otherwise belong to a laptop with an external display.
    (single && target.internal && panels.len() == 1).then_some(0)
}

fn nearest_level(levels: &[u8], requested: u8) -> u8 {
    let wanted = requested.min(100);
    levels
        .iter()
        .copied()
        .min_by_key(|v| v.abs_diff(wanted))
        .unwrap_or(wanted)
}

struct Group {
    source: Source,
    targets: Vec<Target>,
    physical: Physical,
}

impl Group {
    // Check live PnP/container identities again immediately before the actual write.
    // The DXVA2 handle stays open across this check, the write and its readback.
    fn still_connected(&self) -> bool {
        let now = self.source.targets(&active_config());
        !now.is_empty()
            && now.len() == self.targets.len()
            && now
                .iter()
                .zip(&self.targets)
                .all(|(a, b)| a.id == b.id && a.internal == b.internal)
    }
}

#[derive(Clone, Copy)]
enum Route {
    Wmi(usize),
    Ddc(usize),
    Unavailable(&'static str),
}

struct Panel {
    id: String,
    label: String,
    group: usize,
    route: Route,
}

fn panel_label(source: &str, name: &str, ordinal: usize, count: usize) -> String {
    let mut label = source.to_owned();
    if !name.is_empty() {
        label.push_str(&format!(" · {name}"));
    }
    if count > 1 {
        label.push_str(&format!(" ({})", ordinal + 1));
    }
    label
}

fn plan_group(index: usize, group: &Group, single: bool, wmi: &[WmiPanel]) -> Vec<Panel> {
    let targets = &group.targets;
    let handles = &group.physical.0;
    let wm: Vec<_> = targets
        .iter()
        .map(|t| wmi_match(t, wmi, single && targets.len() == 1))
        .collect();
    let mut names: Vec<_> = handles
        .iter()
        .map(|p| PhysicalName {
            description: wide_text(&{ p.szPhysicalMonitorDescription }),
            model: String::new(),
        })
        .collect();
    let mut map = physical_map(targets, &names);
    if handles.len() > 1 && wm.iter().zip(&map).any(|(w, h)| w.is_none() && h.is_none()) {
        // Ask only unpaired handles for their MCCS model. A common driver returns the
        // same localized "Generic PnP Monitor" description for every physical screen.
        for (h, name) in names.iter_mut().enumerate() {
            if !map.contains(&Some(h)) {
                name.model = capabilities_model(handles[h].hPhysicalMonitor).unwrap_or_default();
            }
        }
        map = physical_map(targets, &names);
    }
    let mut plans = Vec::new();
    let count = targets.len().max(handles.len()).max(1);
    let loose: Vec<_> = (0..handles.len()).filter(|h| !map.contains(&Some(*h))).collect();
    // When every target has a known path and each remaining handle a distinct name,
    // their combined path set and handle name can identify a mirror even when CCD
    // and DXVA2 use different model names. A change to any member invalidates the key.
    let named_group = !loose.is_empty()
        && targets.len() == handles.len()
        && targets.iter().all(|t| !t.id.is_empty())
        && targets.iter().map(|t| &t.id).collect::<HashSet<_>>().len() == targets.len()
        && wm.iter().zip(&map).all(|(w, h)| w.is_none() || h.is_some())
        && loose.iter().all(|&h| {
            let name = names[h].label();
            !name.is_empty()
                && names
                    .iter()
                    .filter(|p| p.label().eq_ignore_ascii_case(name))
                    .count()
                    == 1
        });
    for (t, target) in targets.iter().enumerate() {
        let id = if !target.id.is_empty() {
            target.id.clone()
        } else if let Some(w) = wm[t] {
            format!("wmi:{}", wmi[w].instance.to_ascii_lowercase())
        } else {
            format!("unidentified:{}:{t}", group.source.name)
        };
        let mut name = target.label();
        let route = if let Some(w) = wm[t] {
            Route::Wmi(w)
        } else if target.id.is_empty() {
            Route::Unavailable(NO_IDENTITY)
        } else if let Some(h) = map[t] {
            if name.is_empty() {
                name = names[h].label();
            }
            Route::Ddc(h)
        } else if named_group {
            continue;
        } else {
            Route::Unavailable(if handles.is_empty() {
                if target.internal {
                    NO_INTERNAL_BRIGHTNESS
                } else {
                    NO_BRIGHTNESS
                }
            } else {
                MIRRORED
            })
        };
        plans.push(Panel {
            id,
            label: panel_label(&group.source.label, name, t, count),
            group: index,
            route,
        });
    }
    if named_group {
        let paths = targets
            .iter()
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let mut ordered = loose;
        ordered.sort_by_cached_key(|h| names[*h].label().to_ascii_lowercase());
        let empty_slots = map
            .iter()
            .enumerate()
            .filter_map(|(t, h)| h.is_none().then_some(t));
        for (slot, h) in empty_slots.zip(ordered) {
            let name = names[h].label();
            let id = format!("ddc:{paths}\n{}", name.to_ascii_lowercase());
            plans.push(Panel {
                id,
                label: panel_label(&group.source.label, name, slot, count),
                group: index,
                route: Route::Ddc(h),
            });
        }
    } else {
        // Some spanning/virtual drivers return handles without corresponding PnP
        // targets. Expose those physical endpoints without guessing a writable ID.
        for slot in targets.len()..count {
            let name = loose.get(slot - targets.len()).map_or("", |&h| names[h].label());
            plans.push(Panel {
                id: format!("unidentified:{}:{slot}", group.source.name),
                label: panel_label(&group.source.label, name, slot, count),
                group: index,
                route: Route::Unavailable(NO_IDENTITY),
            });
        }
    }
    plans
}

fn prevent_duplicate_writes(plans: &mut [Panel]) {
    let mut counts = HashMap::new();
    for panel in plans.iter() {
        *counts.entry(panel.id.clone()).or_insert(0usize) += 1;
    }
    for (i, panel) in plans.iter_mut().enumerate() {
        if counts[&panel.id] > 1 {
            panel.id = format!("unidentified:{}:{i}", panel.id);
            panel.route = Route::Unavailable(NO_IDENTITY);
        }
    }
}

fn apply_panel(
    panel: &Panel,
    groups: &[Group],
    services: Option<&IWbemServices>,
    wmi: &[WmiPanel],
    set: Option<u8>,
) -> Reading<Option<u8>> {
    match panel.route {
        Route::Unavailable(reason) => unavailable(reason),
        Route::Ddc(h) => {
            let group = &groups[panel.group];
            let handle = group.physical.0[h].hPhysicalMonitor;
            let mut result = adjust_ddc(
                set,
                |api| api.read(handle),
                |api, raw| {
                    if !group.still_connected() {
                        return Err(DISCONNECTED);
                    }
                    Ok(api.write(handle, raw))
                },
            );
            if set.is_some()
                && result.value.is_none()
                && result.error != Some(DISCONNECTED)
                && !group.still_connected()
            {
                return unavailable(DISCONNECTED);
            }
            if result.error == Some(NO_BRIGHTNESS)
                && group.targets.iter().any(|t| t.internal && t.id == panel.id)
            {
                result.error = Some(NO_INTERNAL_BRIGHTNESS);
            }
            result
        }
        Route::Wmi(w) => {
            let monitor = &wmi[w];
            let Some(requested) = set else {
                return Reading::new(Some(monitor.value));
            };
            let expected = nearest_level(&monitor.levels, requested);
            if !groups[panel.group].still_connected() {
                return unavailable(DISCONNECTED);
            }
            if expected == monitor.value {
                return Reading::new(Some(monitor.value));
            }
            let Some(s) = services else {
                return unavailable(WMI_REJECTED);
            };
            let ok = wmi_set(s, &monitor.instance, expected).is_some();
            let current = active_instance(s, "WmiMonitorBrightness", &monitor.instance)
                .and_then(|o| current_brightness(&o));
            if current.is_none() && !groups[panel.group].still_connected() {
                return unavailable(DISCONNECTED);
            }
            verified(current, expected, (!ok).then_some(WMI_REJECTED))
        }
    }
}

fn write_report(devices: &[BrightnessDevice], ids: &[String]) -> Option<&'static str> {
    if ids.is_empty() {
        return Some("没有选中可调亮度的显示器");
    }
    let errors: Vec<_> = ids
        .iter()
        .map(|id| {
            devices.iter().find(|device| device.id == *id).map_or_else(
                || {
                    let alternate = id
                        .strip_prefix("dim:")
                        .map_or_else(|| format!("dim:{id}"), str::to_owned);
                    if devices.iter().any(|d| d.id == alternate) {
                        Some("此屏幕的调光方式已变化，请重新选择")
                    } else {
                        Some(DISCONNECTED)
                    }
                },
                |device| device.error,
            )
        })
        .collect();
    if errors.iter().all(|e| *e == errors[0]) {
        errors[0]
    } else if errors.iter().all(Option::is_some) {
        Some("所选显示器均未能完成调整，请查看各屏幕状态")
    } else {
        Some("部分显示器未能完成调整，请查看各屏幕状态")
    }
}

pub(super) fn brightness(screens: &[Screen], set: Option<(&[String], u8)>) -> Reading<Vec<BrightnessDevice>> {
    struct DpiContext(DPI_AWARENESS_CONTEXT);
    impl Drop for DpiContext {
        fn drop(&mut self) {
            if !self.0 .0.is_null() {
                unsafe {
                    let _ = SetThreadDpiAwarenessContext(self.0);
                }
            }
        }
    }
    let _dpi =
        DpiContext(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) });
    // The UI's screen snapshot might predate a monitor move, replacement or unplug.
    let fresh;
    let screens = if set.is_some() {
        let connected = crate::display_layout::connected();
        fresh = connected
            .iter()
            .map(|d| Screen::from_display(d, connected.len() == 1))
            .collect::<Vec<_>>();
        fresh.as_slice()
    } else {
        screens
    };
    if screens.is_empty() {
        let error = set.map_or(Some("未检测到已连接的显示器"), |(ids, _)| {
            write_report(&[], ids)
        });
        return Reading {
            value: Vec::new(),
            error,
        };
    }
    let _apartment = Apartment::new(RO_INIT_MULTITHREADED);
    let services = wbem();
    let wmi = services
        .as_ref()
        .map(|s| wmi_panels(s, set.is_some()))
        .unwrap_or_default();
    let config = active_config();
    let mut groups = Vec::new();
    let mut plans = Vec::new();
    let mut seen = HashSet::new();
    for screen in screens {
        let Some(source) = Source::at(screen) else {
            plans.push(Panel {
                id: screen.id.clone(),
                label: screen.label.clone(),
                group: usize::MAX,
                route: Route::Unavailable(DISCONNECTED),
            });
            continue;
        };
        if !seen.insert(source.name.clone()) {
            continue;
        }
        let targets = source.targets(&config);
        let physical = Physical::open(source.monitor).unwrap_or_default();
        let group = Group {
            source,
            targets,
            physical,
        };
        plans.extend(plan_group(
            groups.len(),
            &group,
            screen.single && screens.len() == 1,
            &wmi,
        ));
        groups.push(group);
    }
    prevent_duplicate_writes(&mut plans);
    let mut devices = Vec::with_capacity(plans.len());
    for panel in plans {
        let wanted = |id: &str| set.filter(|(ids, _)| ids.iter().any(|s| s == id)).map(|(_, v)| v);
        let desktop = match panel.route {
            Route::Unavailable(reason) if !matches!(reason, NO_BRIGHTNESS | NO_INTERNAL_BRIGHTNESS) => None,
            _ => groups
                .get(panel.group)
                .and_then(|g| Desktop::for_source(&g.source, &g.targets, g.physical.1)),
        };
        // Keep an active software layer addressable until the user restores it to
        // 100%. A hardware write is never substituted for an explicit software request.
        let requested_software = desktop
            .as_ref()
            .filter(|d| wanted(&d.id).is_some() || software::active(&d.id));
        let (id, read, software) = if let Some(d) = requested_software {
            (d.id.clone(), software::brightness(d, wanted(&d.id)), true)
        } else {
            let hardware = apply_panel(&panel, &groups, services.as_ref(), &wmi, wanted(&panel.id));
            if let Some(d) = desktop.as_ref().filter(|_| {
                hardware.value.is_none()
                    && matches!(hardware.error, Some(NO_BRIGHTNESS | NO_INTERNAL_BRIGHTNESS))
            }) {
                (d.id.clone(), software::brightness(d, None), true)
            } else {
                (panel.id, hardware, false)
            }
        };
        devices.push(BrightnessDevice {
            id,
            label: panel.label,
            value: read.value,
            error: read.error,
            software,
        });
    }
    let error = set.and_then(|(ids, _)| write_report(&devices, ids));
    Reading {
        value: devices,
        error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn v3_controls_brightness_and_radio_ranges() {
        let scale = Scale::new(10, 35, 110).unwrap();
        assert_eq!(scale.percent(scale.current), 25);
        assert_eq!(scale.raw(25), 35);
        assert!(Scale::new(45, 45, 45).is_none());
        assert!(Scale::new(10, 1, 110).is_none());
        assert_eq!(Scale::new(0, 0, u32::MAX).unwrap().raw(100), u32::MAX);
        let id = pnp_instance(r"\\?\DISPLAY#BOE0ABC#4&16a&0&UID678#{123456}").unwrap();
        assert!(same_instance(r"DISPLAY\BOE0ABC\4&16a&0&UID678_0", &id));
        assert!(!same_instance(r"DISPLAY\BOE0ABC\4&16a&0&UID679_0", &id));
        assert_eq!(summarize(&[], false), RadioState::Unknown);
        assert_eq!(summarize(&[], true), RadioState::Missing);
        assert_eq!(summarize(&[WinState::Disabled], true), RadioState::Locked);
        assert_eq!(
            summarize(&[WinState::On, WinState::Off], true).target(),
            Some(true)
        );
    }

    #[test]
    fn vcp_fallback_uses_its_own_range_and_reports_the_hardware_readback() {
        let mut calls = Vec::new();
        let vcp = std::cell::Cell::new(50);
        let read = adjust_ddc(
            Some(75),
            |api| match api {
                Ddc::HighLevel => Scale::new(10, 35, 110),
                Ddc::Vcp => Scale::new(0, vcp.get(), 200),
            },
            |api, raw| {
                calls.push((api, raw));
                if api == Ddc::Vcp {
                    vcp.set(140);
                }
                Ok(api == Ddc::Vcp)
            },
        );
        assert_eq!(calls, [(Ddc::HighLevel, 85), (Ddc::Vcp, 150)]);
        assert_eq!(read.value, Some(70));
        assert_eq!(read.error, Some(DIFFERENT));
    }

    #[test]
    fn ddc_read_only_and_hotplug_guard_never_issue_an_extra_write() {
        let mut reads = Vec::new();
        let poll = adjust_ddc(
            None,
            |api| {
                reads.push(api);
                Scale::new(0, 43, 100)
            },
            |_, _| panic!("poll attempted a write"),
        );
        assert_eq!(poll.value, Some(43));
        assert_eq!(reads, [Ddc::HighLevel]);

        let mut writes = Vec::new();
        let stale = adjust_ddc(
            Some(20),
            |_| Scale::new(0, 40, 100),
            |api, _| {
                writes.push(api);
                Err(DISCONNECTED)
            },
        );
        assert_eq!(writes, [Ddc::HighLevel]);
        assert_eq!((stale.value, stale.error), (None, Some(DISCONNECTED)));
    }

    #[test]
    fn refused_and_unconfirmed_writes_have_distinct_truthful_results() {
        let denied = adjust_ddc(Some(90), |_| Scale::new(0, 15, 100), |_, _| Ok(false));
        assert_eq!((denied.value, denied.error), (Some(15), Some(WRITE_REJECTED)));
        let first = std::cell::Cell::new(true);
        let gone = adjust_ddc(
            Some(90),
            |_| first.replace(false).then(|| Scale::new(0, 15, 100)).flatten(),
            |_, _| Ok(true),
        );
        assert_eq!((gone.value, gone.error), (None, Some(NO_READBACK)));
        let unsupported = adjust_ddc(None, |_| None, |_, _| panic!("unsupported monitor write"));
        assert_eq!(
            (unsupported.value, unsupported.error),
            (None, Some(NO_BRIGHTNESS))
        );
    }

    #[test]
    fn wmi_uses_the_requested_panel_instance_and_its_supported_levels() {
        let mut target = Target::default();
        target.path = r"\\?\DISPLAY#BOE1234#5&A&0&UID9#{guid}".into();
        let panels = [
            WmiPanel {
                instance: r"DISPLAY\BOE1234\5&A&0&UID8_0".into(),
                value: 40,
                levels: vec![],
            },
            WmiPanel {
                instance: r"DISPLAY\BOE1234\5&A&0&UID9_0".into(),
                value: 70,
                levels: vec![],
            },
        ];
        assert_eq!(wmi_match(&target, &panels, false), Some(1));
        assert_eq!(wmi_match(&target, &panels[..1], true), None);
        target.path.clear();
        assert_eq!(wmi_match(&target, &panels[..1], true), None);
        target.internal = true;
        assert_eq!(wmi_match(&target, &panels[..1], true), Some(0));
        assert_eq!(wmi_match(&target, &panels, true), None);
        assert_eq!(nearest_level(&[0, 20, 40, 60, 80, 100], 57), 60);
        assert_eq!(
            instance_path("Panel", r"DISPLAY\A\B_0"),
            r#"Panel.InstanceName="DISPLAY\\A\\B_0""#
        );
    }

    #[test]
    fn selected_device_reports_distinguish_partial_failure_and_replacement() {
        let devices = [
            BrightnessDevice {
                id: "a".into(),
                label: "A".into(),
                software: false,
                value: Some(45),
                error: None,
            },
            BrightnessDevice {
                id: "new".into(),
                label: "B".into(),
                software: false,
                value: Some(40),
                error: None,
            },
            BrightnessDevice {
                id: "c".into(),
                label: "C".into(),
                software: false,
                value: Some(20),
                error: Some(WRITE_REJECTED),
            },
        ];
        assert_eq!(write_report(&devices, &["old".into()]), Some(DISCONNECTED));
        assert_eq!(write_report(&devices, &["a".into()]), None);
        assert_eq!(write_report(&devices, &["c".into()]), Some(WRITE_REJECTED));
        assert!(write_report(&devices, &["a".into(), "c".into()])
            .unwrap()
            .contains("部分"));
        assert!(write_report(&devices, &[]).is_some());
    }

    #[test]
    fn duplicate_device_paths_cannot_receive_a_broadcast_or_single_write() {
        let panel = |id: &str| Panel {
            id: id.into(),
            label: String::new(),
            group: 0,
            route: Route::Ddc(0),
        };
        let mut plans = [panel("repeat"), panel("other"), panel("repeat")];
        prevent_duplicate_writes(&mut plans);
        assert!(matches!(plans[0].route, Route::Unavailable(NO_IDENTITY)));
        assert!(matches!(plans[1].route, Route::Ddc(0)));
        assert!(matches!(plans[2].route, Route::Unavailable(NO_IDENTITY)));
        assert_ne!(plans[0].id, plans[2].id);
    }
}
