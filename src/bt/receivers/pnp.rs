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
    pub(super) fn new(tx: SyncSender<()>) -> Option<Self> {
        let mut sender = Box::new(tx);
        let mut filter = CM_NOTIFY_FILTER {
            cbSize: std::mem::size_of::<CM_NOTIFY_FILTER>() as u32,
            FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
            ..Default::default()
        };
        filter.u.DeviceInterface = CM_NOTIFY_FILTER_0_2 {
            ClassGuid: GUID::from_u128(0xa5dcbf10_6530_11d2_901f_00c04fb951ed),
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
