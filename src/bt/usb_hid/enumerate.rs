use super::{usage, Collection};
use windows::core::PCWSTR;
use windows::Win32::Devices::{
    DeviceAndDriverInstallation::*, HumanInterfaceDevice::GUID_DEVINTERFACE_HID, Properties::*,
};

pub(in crate::bt) fn collections(instance: &str) -> Vec<Collection> {
    let id = instance
        .strip_prefix("usb:")
        .unwrap_or(instance)
        .to_ascii_uppercase();
    if !id.starts_with("USB\\VID_") || id.as_bytes().contains(&0) {
        return Vec::new();
    }
    let model = id.split('\\').nth(1).unwrap_or("");
    let info_channel = super::super::usb_battery_protocols::xichen::interface_model(model);
    let search = id.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut root = 0;
    if unsafe { CM_Locate_DevNodeW(&mut root, PCWSTR(search.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) }
        != CR_SUCCESS
    {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut queue = std::collections::VecDeque::from([(root, None)]);
    while let Some((node, parent)) = queue.pop_front() {
        let mut raw = [0u16; MAX_DEVICE_ID_LEN as usize];
        if unsafe { CM_Get_Device_IDW(node, &mut raw, 0) } != CR_SUCCESS {
            continue;
        }
        let Some(end) = raw.iter().position(|&w| w == 0) else {
            continue;
        };
        let name = String::from_utf16_lossy(&raw[..end]).to_ascii_uppercase();
        let mut fields = name.split('\\');
        let (Some(bus), Some(model)) = (fields.next(), fields.next()) else {
            continue;
        };
        let local = interface_number(model);
        // A second complete USB node is a different physical device.
        if node != root && bus == "USB" && local.is_none() {
            continue;
        }
        let port = local.or(parent);
        if bus == "HID" && eligible(node, port, info_channel) {
            paths(PCWSTR(raw.as_ptr()), |path| {
                if let Some(c) = Collection::describe(path, port, info_channel) {
                    found.push(c);
                }
            });
        }
        let mut child = 0;
        if unsafe { CM_Get_Child(&mut child, node, 0) } == CR_SUCCESS {
            loop {
                queue.push_back((child, port));
                let last = child;
                if unsafe { CM_Get_Sibling(&mut child, last, 0) } != CR_SUCCESS {
                    break;
                }
            }
        }
    }
    found
}

fn interface_number(model: &str) -> Option<u8> {
    model
        .split('&')
        .filter_map(|f| f.strip_prefix("MI_"))
        .find_map(|hex| {
            (hex.len() == 2 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
                .then(|| u8::from_str_radix(hex, 16).ok())
                .flatten()
        })
}
fn eligible(node: u32, port: Option<u8>, info_channel: bool) -> bool {
    let mut words = [0u16; 512];
    let mut ty = DEVPROPTYPE::default();
    let mut size = std::mem::size_of_val(&words) as u32;
    if unsafe {
        CM_Get_DevNode_PropertyW(
            node,
            &DEVPKEY_Device_HardwareIds,
            &mut ty,
            Some(words.as_mut_ptr().cast()),
            &mut size,
            0,
        )
    } != CR_SUCCESS
        || ty != DEVPROP_TYPE_STRING_LIST
    {
        return false;
    }
    let Some(valid) = words.get(..size as usize / 2) else {
        return false;
    };
    valid.split(|&w| w == 0).filter(|s| !s.is_empty()).any(|s| {
        let id = String::from_utf16_lossy(s).to_ascii_uppercase();
        if info_channel && port == Some(2) && id == "HID_DEVICE_UP:0001_U:0000" {
            return true;
        }
        id.strip_prefix("HID_DEVICE_UP:")
            .and_then(|v| v.split_once("_U:"))
            .and_then(|(p, u)| {
                usage(
                    u16::from_str_radix(p, 16).ok()?,
                    u16::from_str_radix(u, 16).ok()?,
                    port,
                )
            })
            .is_some()
    })
}
fn paths(id: PCWSTR, mut collect: impl FnMut(&[u16])) {
    let mut text = Vec::new();
    for _ in 0..3 {
        let mut count = 0;
        if unsafe {
            CM_Get_Device_Interface_List_SizeW(
                &mut count,
                &GUID_DEVINTERFACE_HID,
                id,
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        } != CR_SUCCESS
            || count < 2
        {
            return;
        }
        text.resize(count as usize, 0);
        let status = unsafe {
            CM_Get_Device_Interface_ListW(
                &GUID_DEVINTERFACE_HID,
                id,
                &mut text,
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        };
        if status == CR_BUFFER_SMALL {
            continue;
        }
        if status == CR_SUCCESS {
            for path in text
                .split_inclusive(|&w| w == 0)
                .take_while(|s| s.len() > 1)
            {
                if path.ends_with(&[0]) {
                    collect(path);
                }
            }
        }
        return;
    }
}
