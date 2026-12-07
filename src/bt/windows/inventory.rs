use super::super::{airpods, device_kind};
use super::{
    normalize_address, pnp_address, wait, BatteryReading, BatterySource, Endpoint, Sample, Target,
};
use std::{collections::BTreeMap, sync::atomic::AtomicBool, time::Instant};
use windows::{
    core::{w, Interface, GUID, HSTRING, PCWSTR},
    Devices::{
        Bluetooth::{
            BluetoothAddressType, BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice,
        },
        Enumeration::DeviceInformation,
    },
    Foundation::{Collections::IIterable, IPropertyValue},
    Win32::{
        Devices::{DeviceAndDriverInstallation::*, Properties::*},
        Foundation::HWND,
    },
};

pub(super) struct Node {
    mac: String,
    group: Option<String>,
    percent: Option<u8>,
    apple: Option<u16>,
}
struct Set(HDEVINFO);
impl Drop for Set {
    fn drop(&mut self) {
        unsafe {
            let _ = SetupDiDestroyDeviceInfoList(self.0);
        }
    }
}
fn value<const N: usize>(
    set: HDEVINFO,
    record: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
    expected: DEVPROPTYPE,
) -> Option<[u8; N]> {
    let mut bytes = [0u8; N];
    let mut ty = DEVPROPTYPE::default();
    let mut size = 0;
    unsafe {
        SetupDiGetDevicePropertyW(
            set,
            record,
            key,
            &mut ty,
            Some(&mut bytes),
            Some(&mut size),
            0,
        )
    }
    .ok()?;
    (ty == expected && size as usize == N).then_some(bytes)
}
fn apple_model(raw: &str) -> Option<u16> {
    let s = raw.to_ascii_uppercase();
    let hw = s.strip_prefix("BTHENUM\\{")?.split('\\').next()?;
    let (_, pid) = hw.split_once("}_VID&0001004C_PID&")?;
    (pid.len() == 4).then_some(())?;
    u16::from_str_radix(pid, 16)
        .ok()
        .filter(|v| airpods::supports_model(*v))
}

pub(super) fn refresh(current: &mut Vec<Node>) -> bool {
    let key = DEVPROPKEY {
        fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
        pid: 2,
    };
    let mut found = Vec::new();
    let mut success = false;
    // Ask only Bluetooth enumerators for their battery/container properties.
    // This avoids traversing unrelated disks, displays and USB interfaces.
    for bus in [w!("BTHENUM"), w!("BTHLE"), w!("BTHLEDEVICE")] {
        let Ok(s) = (unsafe {
            SetupDiGetClassDevsW(None, bus, HWND::default(), DIGCF_PRESENT | DIGCF_ALLCLASSES)
        }) else {
            continue;
        };
        let set = Set(s);
        success = true;
        for index in 0.. {
            let mut info = SP_DEVINFO_DATA {
                cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            if unsafe { SetupDiEnumDeviceInfo(set.0, index, &mut info) }.is_err() {
                break;
            }
            let mut text = [0; 512];
            let mut written = 0;
            if unsafe {
                SetupDiGetDeviceInstanceIdW(set.0, &info, Some(&mut text), Some(&mut written))
            }
            .is_err()
            {
                continue;
            }
            let Some(chars) = text.get(..(written as usize).saturating_sub(1)) else {
                continue;
            };
            let id = String::from_utf16_lossy(chars);
            let Some(mac) = pnp_address(&id) else {
                continue;
            };
            let root = id
                .split('\\')
                .nth(1)
                .is_some_and(|hw| hw.to_ascii_uppercase().starts_with("DEV_"));
            let group = root
                .then(|| value::<16>(set.0, &info, &DEVPKEY_Device_ContainerId, DEVPROP_TYPE_GUID))
                .flatten()
                .filter(|raw| raw.iter().any(|&b| b != 0))
                .map(|raw| raw.iter().map(|n| format!("{n:02X}")).collect());
            let percent = value::<1>(set.0, &info, &key, DEVPROP_TYPE_BYTE)
                .map(|r| r[0])
                .filter(|v| *v <= 100);
            found.push(Node {
                mac,
                group,
                percent,
                apple: apple_model(&id),
            });
        }
    }
    if success {
        *current = found;
    }
    success
}

const VENDOR: &str = "System.DeviceInterface.Bluetooth.VendorId";
const PRODUCT: &str = "System.DeviceInterface.Bluetooth.ProductId";
fn property(info: &DeviceInformation, key: &str) -> Option<u16> {
    info.Properties()
        .ok()?
        .Lookup(&HSTRING::from(key))
        .ok()?
        .cast::<IPropertyValue>()
        .ok()?
        .GetUInt16()
        .ok()
}
fn model(info: &DeviceInformation, nodes: &[Node], mac: Option<&str>) -> Option<u16> {
    match (property(info, VENDOR), property(info, PRODUCT)) {
        (Some(airpods::APPLE_COMPANY_ID), Some(p)) if p != 0 => {
            return airpods::supports_model(p).then_some(p)
        }
        (Some(v), _) if v != 0 && v != airpods::APPLE_COMPANY_ID => return None,
        _ => {}
    }
    let mac = mac?;
    let mut options = nodes
        .iter()
        .filter(|n| n.mac == mac)
        .filter_map(|n| n.apple);
    let first = options.next()?;
    options.all(|v| v == first).then_some(first)
}

fn native_fields(
    id: &HSTRING,
    ble: bool,
    stop: &AtomicBool,
) -> Option<(Option<u64>, Option<u32>, Option<BluetoothAddressType>)> {
    if ble {
        let d = wait(BluetoothLEDevice::FromIdAsync(id), stop)?;
        let result = (
            d.BluetoothAddress().ok(),
            d.Appearance()
                .ok()
                .and_then(|v| v.RawValue().ok())
                .map(u32::from),
            d.BluetoothAddressType().ok(),
        );
        let _ = d.Close();
        Some(result)
    } else {
        let d = wait(BluetoothDevice::FromIdAsync(id), stop)?;
        let result = (
            d.BluetoothAddress().ok(),
            d.ClassOfDevice().ok().and_then(|v| v.RawValue().ok()),
            Some(BluetoothAddressType::Public),
        );
        let _ = d.Close();
        Some(result)
    }
}
pub(super) fn connected(
    old: &[Target],
    nodes: &[Node],
    enhanced: bool,
    stop: &AtomicBool,
) -> Option<Vec<Endpoint>> {
    let status = BluetoothConnectionStatus::Connected;
    let classic = BluetoothDevice::GetDeviceSelectorFromConnectionStatus(status).ok()?;
    let low_energy = BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(status).ok()?;
    let extra = enhanced
        .then(|| IIterable::<HSTRING>::try_from(vec![VENDOR.into(), PRODUCT.into()]).ok())
        .flatten();
    let mut list = Vec::new();
    for (ble, selector) in [(false, classic), (true, low_energy)] {
        let set = extra
            .as_ref()
            .and_then(|props| {
                wait(
                    DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(
                        &selector, props,
                    ),
                    stop,
                )
            })
            .or_else(|| wait(DeviceInformation::FindAllAsyncAqsFilter(&selector), stop))?;
        for info in set {
            let Ok(identifier) = info.Id() else { continue };
            let id = identifier.to_string();
            let previous = old
                .iter()
                .find(|t| t.endpoint.id == id)
                .map(|t| &t.endpoint);
            let Some(name) = info
                .Name()
                .ok()
                .map(|v| v.to_string())
                .filter(|n| !n.trim().is_empty())
                .or_else(|| previous.map(|e| e.name.clone()))
            else {
                continue;
            };
            let paired = enhanced && info.Pairing().and_then(|p| p.IsPaired()).unwrap_or(false);
            let valid = previous.filter(|e| {
                e.address.is_some() && (!ble || !paired || e.paired_address_type.is_some())
            });
            let (mac, kind, address_type) = if let Some(ep) = valid {
                (
                    ep.address.clone(),
                    ep.kind,
                    if ble {
                        ep.paired_address_type
                    } else {
                        Some(BluetoothAddressType::Public)
                    },
                )
            } else {
                let (a, code, style) = native_fields(&identifier, ble, stop).unwrap_or_default();
                let mac = a
                    .and_then(|v| normalize_address(&format!("{v:012X}")))
                    .or_else(|| id.rsplit('-').next().and_then(normalize_address));
                (mac, device_kind(&name, !ble, code), style)
            };
            let group = mac.as_deref().and_then(|a| {
                nodes
                    .iter()
                    .filter(|n| n.mac == a)
                    .find_map(|n| n.group.clone())
            });
            let apple = paired
                .then(|| model(&info, nodes, mac.as_deref()))
                .flatten();
            list.push(Endpoint {
                id,
                name,
                kind,
                ble,
                address: mac,
                container: group,
                airpods_model: apple,
                paired_address_type: address_type.filter(|_| paired),
            });
        }
    }
    Some(list)
}

pub(super) fn windows_levels(targets: &[Target], nodes: &[Node], now: Instant) -> Vec<Sample> {
    let mut levels = BTreeMap::new();
    for t in targets {
        let Some(address) = t.endpoint.address.as_deref() else {
            continue;
        };
        for percent in nodes
            .iter()
            .filter(|n| n.mac == address)
            .filter_map(|n| n.percent)
        {
            levels
                .entry((t.key.as_str(), t.session))
                .and_modify(|p: &mut u8| *p = (*p).min(percent))
                .or_insert(percent);
        }
    }
    levels
        .into_iter()
        .map(|((key, session), p)| Sample {
            key: key.into(),
            session,
            reading: BatteryReading::new(p, BatterySource::Windows, now, None),
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registered_apple_vendor_and_complete_pid_are_required() {
        let id = r"BTHENUM\{00000000}_VID&0001004C_PID&201F\X";
        assert_eq!(apple_model(id), Some(0x201f));
        assert!(apple_model(&id.replace("004C", "0042")).is_none());
        assert!(apple_model(&id.replace("201F", "201F0")).is_none());
    }
}
