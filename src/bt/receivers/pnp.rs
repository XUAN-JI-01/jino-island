use std::{ffi::c_void, sync::mpsc::SyncSender};
use windows::{
    core::{w, GUID, PCWSTR},
    Win32::Devices::{DeviceAndDriverInstallation::*, Properties::*},
};

pub(super) fn instances() -> Option<Vec<String>> {
    let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
    let mut raw = Vec::new();
    for _ in 0..3 {
        let mut length = 0;
        if unsafe { CM_Get_Device_ID_List_SizeW(&mut length, w!("USB"), flags) } != CR_SUCCESS {
            return None;
        }
        raw.resize(length as usize, 0);
        let res = unsafe { CM_Get_Device_ID_ListW(w!("USB"), &mut raw, flags) };
        if res == CR_SUCCESS {
            return Some(
                raw.split(|&w| w == 0)
                    .take_while(|s| !s.is_empty())
                    .map(String::from_utf16_lossy)
                    .collect(),
            );
        }
        if res != CR_BUFFER_SMALL {
            return None;
        }
    }
    None
}
#[derive(Default)]
pub(super) struct Description {
    pub product: String,
    pub mouse: bool,
    pub keyboard: bool,
    pub primary_keyboard: bool,
    pub audio: bool,
    pub gamepad: bool,
    pub power: Option<(Option<u8>, Option<bool>)>,
}
fn words(node: u32, key: &DEVPROPKEY, expected: DEVPROPTYPE) -> String {
    let mut data = [0u16; 512];
    let mut ty = DEVPROPTYPE::default();
    let mut size = std::mem::size_of_val(&data) as u32;
    let status = unsafe {
        CM_Get_DevNode_PropertyW(
            node,
            key,
            &mut ty,
            Some(data.as_mut_ptr().cast()),
            &mut size,
            0,
        )
    };
    if status != CR_SUCCESS || ty != expected {
        return String::new();
    }
    let values = &data[..(size as usize / 2).min(data.len())];
    String::from_utf16_lossy(values)
        .trim_end_matches('\0')
        .to_owned()
}
fn battery_byte(node: u32, pid: u32) -> Option<u8> {
    let key = DEVPROPKEY {
        fmtid: GUID::from_u128(0x49cd1f76_5626_4b17_a4e8_18b4aa1a2213),
        pid,
    };
    let (mut byte, mut size, mut ty) = (0u8, 1, DEVPROPTYPE::default());
    let status =
        unsafe { CM_Get_DevNode_PropertyW(node, &key, &mut ty, Some(&mut byte), &mut size, 0) };
    (status == CR_SUCCESS && size == 1 && ty == DEVPROP_TYPE_BYTE).then_some(byte)
}
pub(super) fn describe(id: &str, known: bool) -> Description {
    let mut out = Description::default();
    let id: Vec<_> = id.encode_utf16().chain([0]).collect();
    let mut root = 0;
    if unsafe { CM_Locate_DevNodeW(&mut root, PCWSTR(id.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) }
        != CR_SUCCESS
    {
        return out;
    }
    out.product = words(
        root,
        &DEVPKEY_Device_BusReportedDeviceDesc,
        DEVPROP_TYPE_STRING,
    );
    let read_power = known || super::receiver_product(&out.product);
    let mut nodes = vec![root];
    let mut sources = 0;
    while let Some(node) = nodes.pop() {
        let mut id = [0u16; MAX_DEVICE_ID_LEN as usize];
        if unsafe { CM_Get_Device_IDW(node, &mut id, 0) } != CR_SUCCESS {
            continue;
        }
        let id =
            String::from_utf16_lossy(&id[..id.iter().position(|&v| v == 0).unwrap_or(id.len())])
                .to_ascii_uppercase();
        if node != root
            && id.starts_with("USB\\")
            && !id.split('\\').nth(1).is_some_and(|m| m.contains("&MI_"))
        {
            continue;
        }
        let class = words(node, &DEVPKEY_Device_Class, DEVPROP_TYPE_STRING);
        match class.to_ascii_lowercase().as_str() {
            "mouse" => out.mouse = true,
            "keyboard" => {
                out.keyboard = true;
                // Composite gaming keyboards often also export a macro mouse.
                let model=id.split('\\').nth(1).unwrap_or("");
                out.primary_keyboard |= !model.contains("&MI_") || model.contains("&MI_00");
            }
            "media" | "audioendpoint" => out.audio = true,
            _ => {}
        }
        if id.starts_with("HID\\") {
            let ids = words(node, &DEVPKEY_Device_HardwareIds, DEVPROP_TYPE_STRING_LIST)
                .to_ascii_uppercase();
            out.gamepad |= ids
                .split('\0')
                .any(|s| matches!(s, "HID_DEVICE_UP:0001_U:0004" | "HID_DEVICE_UP:0001_U:0005"));
        }
        if read_power {
            let level = battery_byte(node, 10).filter(|n| *n <= 100);
            let charge = match battery_byte(node, 11) {
                Some(0) => Some(false),
                Some(1) => Some(true),
                _ => None,
            };
            if level.is_some() || charge.is_some() {
                sources += 1;
                out.power = (sources == 1).then_some((level, charge));
            }
        }
        let mut child = 0;
        if unsafe { CM_Get_Child(&mut child, node, 0) } == CR_SUCCESS {
            loop {
                nodes.push(child);
                let last = child;
                if unsafe { CM_Get_Sibling(&mut child, last, 0) } != CR_SUCCESS {
                    break;
                }
            }
        }
    }
    out
}

pub(super) fn arrival(id: &str) -> Option<u64> {
    let instance = id
        .strip_prefix("usb:")?
        .encode_utf16()
        .chain([0])
        .collect::<Vec<_>>();
    let mut node = 0;
    if unsafe {
        CM_Locate_DevNodeW(
            &mut node,
            PCWSTR(instance.as_ptr()),
            CM_LOCATE_DEVNODE_NORMAL,
        )
    } != CR_SUCCESS
    {
        return None;
    }
    let mut ty = DEVPROPTYPE::default();
    let mut bytes = [0u8; 8];
    let mut size = 8;
    let res = unsafe {
        CM_Get_DevNode_PropertyW(
            node,
            &DEVPKEY_Device_LastArrivalDate,
            &mut ty,
            Some(bytes.as_mut_ptr()),
            &mut size,
            0,
        )
    };
    let value = u64::from_le_bytes(bytes);
    (res == CR_SUCCESS && size == 8 && ty == DEVPROP_TYPE_FILETIME && value != 0).then_some(value)
}

pub(super) struct Watch {
    token: HCMNOTIFICATION,
    sender: Option<Box<SyncSender<()>>>,
}
impl Watch {
    pub(super) fn new(tx: SyncSender<()>, class:GUID) -> Option<Self> {
        let mut sender = Box::new(tx);
        let mut filter = CM_NOTIFY_FILTER {
            cbSize: std::mem::size_of::<CM_NOTIFY_FILTER>() as u32,
            FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
            ..Default::default()
        };
        filter.u.DeviceInterface = CM_NOTIFY_FILTER_0_2 {
            ClassGuid: class,
        };
        let mut token = HCMNOTIFICATION::default();
        let res = unsafe {
            CM_Register_Notification(
                &filter,
                Some((&mut *sender as *mut SyncSender<()>).cast()),
                Some(changed),
                &mut token,
            )
        };
        (res == CR_SUCCESS).then(|| Self {
            token,
            sender: Some(sender),
        })
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        if unsafe { CM_Unregister_Notification(self.token) } != CR_SUCCESS {
            // Windows can still invoke this callback. Keep its small context alive on unregister failure.
            if let Some(sender) = self.sender.take() {
                Box::leak(sender);
            }
        }
    }
}
unsafe extern "system" fn changed(
    _: HCMNOTIFICATION,
    ctx: *const c_void,
    action: CM_NOTIFY_ACTION,
    _: *const CM_NOTIFY_EVENT_DATA,
    _: u32,
) -> u32 {
    if matches!(
        action,
        CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL | CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL
    ) {
        if let Some(tx) = unsafe { ctx.cast::<SyncSender<()>>().as_ref() } {
            let _ = tx.try_send(());
        }
    }
    0
}
