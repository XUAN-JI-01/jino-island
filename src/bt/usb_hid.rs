//! Windows raw HID transport for the known battery-report collections. Standard
//! input devices are filtered by declared usage before opening any data handle.
use std::time::Instant;
use windows::core::{Owned, PCWSTR};
use windows::Win32::{
    Devices::HumanInterfaceDevice::*,
    Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE},
    Storage::FileSystem::{
        CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    },
    System::Threading::CreateEventW,
};
mod enumerate;
mod io;
pub(super) use enumerate::collections;

#[derive(Clone, Copy)]
enum Access {
    Vendor,
    Telemetry,
}
fn usage(page: u16, kind: u16, port: Option<u8>) -> Option<Access> {
    match (page, kind, port) {
        (0xff00..=0xffff, _, _) => Some(Access::Vendor),
        (0x1c0, 1, Some(3)) | (10, 0, Some(2)) => Some(Access::Telemetry),
        _ => None,
    }
}
struct Descriptor(PHIDP_PREPARSED_DATA);
impl Drop for Descriptor {
    fn drop(&mut self) {
        unsafe {
            let _ = HidD_FreePreparsedData(self.0);
        }
    }
}
pub(super) struct Collection {
    pub(super) usage_page: u16,
    pub(super) usage: u16,
    pub(super) interface: Option<u8>,
    pub(super) input_len: usize,
    pub(super) output_len: usize,
    pub(super) feature_len: usize,
    path: Box<[u16]>,
    description: Descriptor,
    access: Access,
}
fn file(path: &[u16], access: u32) -> Option<Owned<HANDLE>> {
    if !path.ends_with(&[0]) {
        return None;
    }
    let flags = if access == 0 {
        Default::default()
    } else {
        FILE_FLAG_OVERLAPPED
    };
    unsafe {
        CreateFileW(
            PCWSTR(path.as_ptr()),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            flags,
            HANDLE::default(),
        )
        .ok()
        .map(|h| Owned::new(h))
    }
}

impl Collection {
    fn describe(path: &[u16], interface: Option<u8>, info_channel: bool) -> Option<Self> {
        let device = file(path, 0)?;
        let mut parser = PHIDP_PREPARSED_DATA::default();
        unsafe { HidD_GetPreparsedData(*device, &mut parser) }
            .as_bool()
            .then_some(())?;
        let description = Descriptor(parser);
        let mut caps = HIDP_CAPS::default();
        (unsafe { HidP_GetCaps(description.0, &mut caps) } == HIDP_STATUS_SUCCESS).then_some(())?;
        let access = if info_channel
            && (caps.UsagePage, caps.Usage, interface) == (1, 0, Some(2))
            && caps.InputReportByteLength == 33
            && caps.OutputReportByteLength == 33
        {
            Access::Vendor
        } else {
            usage(caps.UsagePage, caps.Usage, interface)?
        };
        let (output_len, feature_len) = match access {
            Access::Vendor => (
                caps.OutputReportByteLength.into(),
                caps.FeatureReportByteLength.into(),
            ),
            Access::Telemetry => (0, 0),
        };
        Some(Self {
            path: path.into(),
            description,
            interface,
            usage: caps.Usage,
            usage_page: caps.UsagePage,
            access,
            input_len: caps.InputReportByteLength.into(),
            output_len,
            feature_len,
        })
    }

    fn contains(&self, kind: HIDP_REPORT_TYPE, id: u8, length: usize) -> bool {
        if length == 0 {
            return false;
        }
        // Most wireless status packets fit on the stack.
        let mut local = [0; 128];
        let mut extra = Vec::new();
        let bytes = if let Some(s) = local.get_mut(..length) {
            s
        } else {
            extra.resize(length, 0);
            extra.as_mut_slice()
        };
        unsafe {
            HidP_InitializeReportForID(kind, id, self.description.0, bytes) == HIDP_STATUS_SUCCESS
        }
    }
    pub(super) fn supports_feature(&self, id: u8) -> bool {
        self.contains(HidP_Feature, id, self.feature_len)
    }
    pub(super) fn supports_report(&self, id: u8, output: bool) -> bool {
        let (kind, size) = if output {
            (HidP_Output, self.output_len)
        } else {
            (HidP_Input, self.input_len)
        };
        self.contains(kind, id, size)
    }
    pub(super) fn open(&self) -> Option<Handle> {
        let rights = match self.access {
            Access::Telemetry => GENERIC_READ,
            Access::Vendor => GENERIC_READ | GENERIC_WRITE,
        };
        let device = file(&self.path, rights.0)?;
        let signal = unsafe { Owned::new(CreateEventW(None, true, false, PCWSTR::null()).ok()?) };
        Some(Handle {
            device,
            signal,
            size: [self.input_len, self.output_len, self.feature_len],
        })
    }
}

pub(super) struct Handle {
    device: Owned<HANDLE>,
    signal: Owned<HANDLE>,
    size: [usize; 3],
}
impl Handle {
    fn buffer(&self, kind: usize, prefix: &[u8]) -> Option<Vec<u8>> {
        let n = self.size[kind];
        if n == 0 || prefix.len() > n {
            return None;
        }
        let mut raw = vec![0; n];
        raw[..prefix.len()].copy_from_slice(prefix);
        Some(raw)
    }
    pub(super) fn read(&mut self, until: Instant) -> Option<Vec<u8>> {
        let mut data = self.buffer(0, &[])?;
        let count = self.exchange(io::Action::Read, &mut data, until)?;
        if !(1..=data.len()).contains(&count) {
            return None;
        }
        data.truncate(count);
        Some(data)
    }
    pub(super) fn write(&mut self, p: &[u8], until: Instant) -> bool {
        let Some(mut data) = self.buffer(1, p).filter(|_| !p.is_empty()) else {
            return false;
        };
        self.exchange(io::Action::Write, &mut data, until) == Some(data.len())
    }
    pub(super) fn set_feature(&mut self, p: &[u8], until: Instant) -> bool {
        let Some(mut data) = self.buffer(2, p).filter(|_| !p.is_empty()) else {
            return false;
        };
        self.exchange(io::Action::Set, &mut data, until).is_some()
    }
    pub(super) fn get_feature(&mut self, id: u8, until: Instant) -> Option<Vec<u8>> {
        let mut data = self.buffer(2, &[id])?;
        let count = self.exchange(io::Action::Get, &mut data, until)?;
        if !(1..=data.len()).contains(&count) || data[0] != id {
            return None;
        }
        data.truncate((count + usize::from(id == 0)).min(data.len()));
        Some(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_vendor_usages_and_the_two_readonly_telemetry_descriptors_are_admitted() {
        assert!(matches!(usage(0xff01, 1, None), Some(Access::Vendor)));
        for n in 0..=4 {
            assert_eq!(
                matches!(usage(0x1c0, 1, Some(n)), Some(Access::Telemetry)),
                n == 3
            );
            assert_eq!(
                matches!(usage(10, 0, Some(n)), Some(Access::Telemetry)),
                n == 2
            );
            assert!(usage(1, 2, Some(n)).is_none());
            assert!(usage(1, 6, Some(n)).is_none());
        }
    }
}
