//! Associate each desktop source with the physical targets Windows reports for it.
use super::Screen;
use std::{collections::HashMap, mem::size_of};
use windows::{
    core::{GUID, HSTRING, PCWSTR},
    Win32::{
        Devices::{
            DeviceAndDriverInstallation::{
                CM_Get_DevNode_PropertyW, CM_Locate_DevNodeW, CM_LOCATE_DEVNODE_NORMAL, CR_SUCCESS,
            },
            Display::*,
            Properties::{DEVPKEY_Device_ContainerId, DEVPROP_TYPE_GUID},
        },
        Foundation::{BOOL, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, LPARAM, POINT, RECT},
        Graphics::Gdi::{
            EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, DISPLAY_DEVICEW,
            DISPLAY_DEVICE_ACTIVE, HDC, HMONITOR, MONITORINFOEXW, MONITOR_DEFAULTTONULL,
        },
        UI::WindowsAndMessaging::EDD_GET_DEVICE_INTERFACE_NAME,
    },
};

pub(super) fn wide_text(value: &[u16]) -> String {
    let end = value.iter().position(|v| *v == 0).unwrap_or(value.len());
    String::from_utf16_lossy(&value[..end]).trim().to_owned()
}

pub(super) fn pnp_instance(path: &str) -> Option<String> {
    let (device, _) = path.strip_prefix(r"\\?\")?.split_once("#{")?;
    let mut parts = device.split('#');
    let (bus, model, instance) = (parts.next()?, parts.next()?, parts.next()?);
    (bus.eq_ignore_ascii_case("display")
        && !model.is_empty()
        && !instance.is_empty()
        && parts.next().is_none())
    .then(|| format!(r"{bus}\{model}\{instance}").to_ascii_lowercase())
}

// A monitor device path usually includes its connector. Include Windows' physical
// device container as well when the monitor/driver supplies one.
fn container(instance: &str) -> Option<GUID> {
    let id = HSTRING::from(instance);
    let (mut node, mut kind, mut guid) = (0, Default::default(), GUID::zeroed());
    let mut bytes = size_of::<GUID>() as u32;
    unsafe {
        if CM_Locate_DevNodeW(&mut node, &id, CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS
            || CM_Get_DevNode_PropertyW(
                node,
                &DEVPKEY_Device_ContainerId,
                &mut kind,
                Some((&mut guid as *mut GUID).cast()),
                &mut bytes,
                0,
            ) != CR_SUCCESS
        {
            return None;
        }
    }
    (kind == DEVPROP_TYPE_GUID && bytes as usize == size_of::<GUID>() && guid != GUID::zeroed())
        .then_some(guid)
}

#[derive(Clone, Default)]
pub(super) struct Target {
    pub(super) path: String,
    pub(super) id: String,
    pub(super) name: String,
    driver_name: String,
    pub(super) internal: bool,
}

impl Target {
    fn identify(&mut self) {
        if self.path.is_empty() {
            return;
        }
        self.id = self.path.to_ascii_lowercase();
        if let Some(guid) = pnp_instance(&self.path).and_then(|pnp| container(&pnp)) {
            self.id.push_str(&format!("|{guid:?}"));
        }
    }

    pub(super) fn label(&self) -> &str {
        if self.name.is_empty() {
            &self.driver_name
        } else {
            &self.name
        }
    }
}

pub(super) type Config = HashMap<String, Vec<Target>>;

/// Active CCD paths include each target in a clone group and its EDID name.
/// Buffer sizes can change between the two calls during a hot-plug.
pub(super) fn active_config() -> Config {
    for _ in 0..3 {
        let (mut np, mut nm) = (0, 0);
        unsafe {
            if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm) != ERROR_SUCCESS
                || np == 0
            {
                break;
            }
            let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
            let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
            let status = QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut np,
                paths.as_mut_ptr(),
                &mut nm,
                modes.as_mut_ptr(),
                None,
            );
            if status == ERROR_INSUFFICIENT_BUFFER {
                continue;
            }
            if status != ERROR_SUCCESS {
                break;
            }
            let mut groups = Config::new();
            for p in &paths[..np as usize] {
                let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
                source.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: p.sourceInfo.adapterId,
                    id: p.sourceInfo.id,
                };
                if DisplayConfigGetDeviceInfo(&mut source.header) != 0 {
                    return Config::new();
                }
                let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
                target.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                    size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                    adapterId: p.targetInfo.adapterId,
                    id: p.targetInfo.id,
                };
                let named = DisplayConfigGetDeviceInfo(&mut target.header) == 0;
                let path = if named {
                    wide_text(&target.monitorDevicePath)
                } else {
                    String::new()
                };
                let name = if named {
                    wide_text(&target.monitorFriendlyDeviceName)
                } else {
                    String::new()
                };
                // Some monitor drivers (e.g. OrayDPMS) omit the monitor interface but
                // still report the actual EDID and the adapter's distinct output connector.
                let mut id = String::new();
                if path.is_empty() && named && target.flags.Anonymous.Anonymous._bitfield & 4 != 0 {
                    let mut adapter = DISPLAYCONFIG_ADAPTER_NAME::default();
                    adapter.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                        r#type: DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME,
                        size: size_of::<DISPLAYCONFIG_ADAPTER_NAME>() as u32,
                        adapterId: p.targetInfo.adapterId,
                        id: 0,
                    };
                    if DisplayConfigGetDeviceInfo(&mut adapter.header) == 0 {
                        let adapter = wide_text(&adapter.adapterDevicePath).to_ascii_lowercase();
                        if !adapter.is_empty() {
                            id = format!(
                                "ccd:{adapter}:{}:{:04x}-{:04x}:{}",
                                p.targetInfo.id,
                                target.edidManufactureId,
                                target.edidProductCodeId,
                                name.to_ascii_lowercase()
                            );
                        }
                    }
                }
                groups
                    .entry(wide_text(&source.viewGdiDeviceName))
                    .or_default()
                    .push(Target {
                        path,
                        name,
                        id,
                        internal: matches!(
                            p.targetInfo.outputTechnology,
                            DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL
                                | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS
                                | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED
                                | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED
                        ),
                        ..Default::default()
                    });
            }
            return groups;
        }
    }
    Config::new()
}

pub(super) struct Source {
    pub(super) monitor: HMONITOR,
    pub(super) name: String,
    pub(super) label: String,
    pub(super) bounds: RECT,
}

impl Source {
    pub(super) fn at(screen: &Screen) -> Option<Self> {
        unsafe {
            let monitor = MonitorFromPoint(
                POINT {
                    x: screen.center.0,
                    y: screen.center.1,
                },
                MONITOR_DEFAULTTONULL,
            );
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if monitor.is_invalid() || !GetMonitorInfoW(monitor, &mut info.monitorInfo).as_bool() {
                return None;
            }
            let name = wide_text(&info.szDevice);
            let label = match name.strip_prefix(r"\\.\DISPLAY") {
                Some(number) => crate::tr!("显示器 {number}", "Display {number}"; number=number),
                None => screen
                    .label
                    .split(" · ")
                    .next()
                    .unwrap_or(&screen.label)
                    .to_owned(),
            };
            Some(Self {
                monitor,
                name,
                label,
                bounds: info.monitorInfo.rcMonitor,
            })
        }
    }

    pub(super) fn targets(&self, config: &Config) -> Vec<Target> {
        let mut targets = config.get(&self.name).cloned().unwrap_or_default();
        let mut children = Vec::new();
        let source = HSTRING::from(self.name.as_str());
        for index in 0.. {
            let mut child = DISPLAY_DEVICEW {
                cb: size_of::<DISPLAY_DEVICEW>() as u32,
                ..Default::default()
            };
            if !unsafe {
                EnumDisplayDevicesW(
                    PCWSTR(source.as_ptr()),
                    index,
                    &mut child,
                    EDD_GET_DEVICE_INTERFACE_NAME,
                )
            }
            .as_bool()
            {
                break;
            }
            if child.StateFlags & DISPLAY_DEVICE_ACTIVE == 0 {
                continue;
            }
            let path = wide_text(&child.DeviceID);
            let driver_name = wide_text(&child.DeviceString);
            children.push(Target {
                path,
                driver_name,
                ..Default::default()
            });
        }
        if targets.is_empty() {
            targets = children;
        } else {
            let equal_counts = targets.len() == children.len();
            let mut remaining = Vec::new();
            for child in children {
                if let Some(target) = targets
                    .iter_mut()
                    .find(|t| !child.path.is_empty() && t.path.eq_ignore_ascii_case(&child.path))
                {
                    target.driver_name = child.driver_name;
                } else {
                    remaining.push(child);
                }
            }
            // A display driver can omit the CCD interface path while exposing it
            // through GDI. Recover only an unambiguous missing target.
            let missing: Vec<_> = targets.iter_mut().filter(|t| t.path.is_empty()).collect();
            if equal_counts && remaining.len() == 1 && missing.len() == 1 {
                let child = remaining.pop().unwrap();
                let target = missing.into_iter().next().unwrap();
                target.path = child.path;
                target.driver_name = child.driver_name;
            }
        }
        for target in &mut targets {
            target.identify();
        }
        targets.sort_by(|a, b| a.id.cmp(&b.id));
        targets
    }
}

/// Software dimming applies to a desktop rectangle. A cloned or overlapping
/// desktop cannot independently dim an individual physical member.
#[derive(Clone)]
pub(super) struct Desktop {
    pub(super) id: String,
    pub(super) bounds: RECT,
    source: String,
}

impl Desktop {
    pub(super) fn for_source(source: &Source, targets: &[Target], physical_count: usize) -> Option<Self> {
        let [target] = targets else { return None };
        if target.id.is_empty() || physical_count > 1 || !isolated(source.bounds) {
            return None;
        }
        Some(Self {
            id: format!("dim:{}", target.id),
            bounds: source.bounds,
            source: source.name.clone(),
        })
    }

    pub(super) fn still_current(&self) -> bool {
        let screen = Screen {
            id: String::new(),
            label: String::new(),
            center: (
                self.bounds.left.midpoint(self.bounds.right),
                self.bounds.top.midpoint(self.bounds.bottom),
            ),
            single: false,
        };
        let Some(source) = Source::at(&screen) else {
            return false;
        };
        if source.name != self.source || source.bounds != self.bounds {
            return false;
        }
        let targets = source.targets(&active_config());
        let mut count = 0;
        // A driver can give us a physical count while declining to expose handles.
        let _ = unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(source.monitor, &mut count) };
        Self::for_source(&source, &targets, count as usize).is_some_and(|s| s.id == self.id)
    }
}

fn isolated(bounds: RECT) -> bool {
    if bounds.left >= bounds.right || bounds.top >= bounds.bottom {
        return false;
    }
    unsafe extern "system" fn count(_: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        *(data.0 as *mut usize) += 1;
        BOOL(1)
    }
    let mut found = 0usize;
    unsafe {
        EnumDisplayMonitors(
            None,
            Some(&bounds),
            Some(count),
            LPARAM(&mut found as *mut usize as isize),
        )
    }
    .as_bool()
        && found == 1
}

#[derive(Clone, Default)]
pub(super) struct PhysicalName {
    pub(super) description: String,
    pub(super) model: String,
}

impl PhysicalName {
    pub(super) fn label(&self) -> &str {
        if self.model.is_empty() {
            &self.description
        } else {
            &self.model
        }
    }
}

fn same_model(left: &str, right: &str) -> bool {
    if left.is_empty() || right.is_empty() {
        return false;
    }
    if left.eq_ignore_ascii_case(right) {
        return true;
    }
    // A DDC capabilities string often omits the vendor, e.g. "U2723QE"
    // while the EDID supplies "DELL U2723QE". Require the complete model token.
    let (short, long) = if left.len() <= right.len() {
        (left, right)
    } else {
        (right, left)
    };
    short.len() >= 4
        && short.bytes().any(|b| b.is_ascii_digit())
        && long
            .split_whitespace()
            .next_back()
            .is_some_and(|s| s.eq_ignore_ascii_case(short))
}

/// DXVA2 does not return device paths and does not specify CCD/GDI enumeration order.
/// Pair distinguishable names in both directions, then resolve the last 1:1 pair.
pub(super) fn physical_map(targets: &[Target], physical: &[PhysicalName]) -> Vec<Option<usize>> {
    let candidates: Vec<Vec<usize>> = physical
        .iter()
        .map(|p| {
            for name in [&p.model, &p.description] {
                let found: Vec<_> = targets
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| same_model(name, &t.name) || same_model(name, &t.driver_name))
                    .map(|(i, _)| i)
                    .collect();
                if !found.is_empty() {
                    return found;
                }
            }
            Vec::new()
        })
        .collect();
    let mut result = vec![None; targets.len()];
    let mut used = vec![false; physical.len()];
    for (h, options) in candidates.iter().enumerate() {
        if let [t] = options.as_slice() {
            if candidates.iter().filter(|list| list.as_slice() == [*t]).count() == 1 {
                result[*t] = Some(h);
                used[h] = true;
            }
        }
    }
    if targets.len() == physical.len() && result.iter().filter(|slot| slot.is_none()).count() == 1 {
        let t = result.iter().position(Option::is_none).unwrap();
        result[t] = used.iter().position(|used| !used);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(name: &str) -> Target {
        Target {
            name: name.into(),
            driver_name: "Generic PnP Monitor".into(),
            ..Default::default()
        }
    }
    fn physical(description: &str, model: &str) -> PhysicalName {
        PhysicalName {
            description: description.into(),
            model: model.into(),
        }
    }

    #[test]
    fn mirror_handles_can_reorder_and_keep_separate_physical_targets() {
        let targets = [
            target("DELL U2723QE"),
            target("LG HDR 4K"),
            target("Built-in panel"),
        ];
        let handles = [
            physical("Generic PnP Monitor", "LG HDR 4K"),
            physical("Generic PnP Monitor", ""),
            physical("Generic PnP Monitor", "U2723QE"),
        ];
        assert_eq!(physical_map(&targets, &handles), [Some(2), Some(0), Some(1)]);
        assert_eq!(
            physical_map(
                &targets,
                &[handles[2].clone(), handles[0].clone(), handles[1].clone()]
            ),
            [Some(0), Some(1), Some(2)]
        );
    }

    #[test]
    fn identical_mirror_handles_are_never_paired_by_array_index() {
        let targets = [target("DELL U2723QE"), target("DELL U2723QE")];
        let handles = [
            physical("Generic PnP Monitor", "U2723QE"),
            physical("Generic PnP Monitor", "U2723QE"),
        ];
        assert_eq!(physical_map(&targets, &handles), [None, None]);
        assert_eq!(physical_map(&targets, &handles[..1]), [None, None]);
        assert_eq!(physical_map(&targets[..1], &handles[..1]), [Some(0)]);
    }
}
