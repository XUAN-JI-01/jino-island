//! A report stays borrowed until the kernel has completed or acknowledged cancellation.
use super::Handle;
use std::time::Instant;
use windows::core::HRESULT;
use windows::Win32::{
    Foundation::{ERROR_IO_PENDING, HANDLE},
    Storage::FileSystem::{ReadFile, WriteFile},
    System::{
        Threading::ResetEvent,
        IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED},
    },
};

pub(super) enum Action {
    Read,
    Write,
    Set,
    Get,
}
struct Pending<'a> {
    file: HANDLE,
    request: &'a OVERLAPPED,
    active: bool,
}
impl Drop for Pending<'_> {
    fn drop(&mut self) {
        if self.active {
            unsafe {
                let _ = CancelIoEx(self.file, Some(self.request));
                let mut ignored = 0;
                let _ = GetOverlappedResult(self.file, self.request, &mut ignored, true);
            }
        }
    }
}

impl Handle {
    pub(super) fn exchange(
        &mut self,
        action: Action,
        data: &mut [u8],
        until: Instant,
    ) -> Option<usize> {
        let remaining = until.checked_duration_since(Instant::now())?;
        if remaining.is_zero() {
            return None;
        }
        let device = *self.device;
        unsafe { ResetEvent(*self.signal) }.ok()?;
        let mut op = OVERLAPPED {
            hEvent: *self.signal,
            ..Default::default()
        };
        let ptr = data.as_mut_ptr().cast();
        let len = u32::try_from(data.len()).ok()?;
        let submitted = unsafe {
            match action {
                Action::Read => ReadFile(device, Some(data), None, Some(&mut op)),
                Action::Write => WriteFile(device, Some(data), None, Some(&mut op)),
                // hidclass.h HID_SET_FEATURE and HID_GET_FEATURE buffered request layouts.
                Action::Set => DeviceIoControl(
                    device,
                    0xb0191,
                    Some(ptr),
                    len,
                    None,
                    0,
                    None,
                    Some(&mut op),
                ),
                Action::Get => DeviceIoControl(
                    device,
                    0xb0192,
                    Some(ptr),
                    len,
                    Some(ptr),
                    len,
                    None,
                    Some(&mut op),
                ),
            }
        };
        if let Err(e) = submitted {
            if e.code() != HRESULT::from_win32(ERROR_IO_PENDING.0) {
                return None;
            }
        }
        let mut operation = Pending {
            file: device,
            request: &op,
            active: true,
        };
        let ms = until
            .saturating_duration_since(Instant::now())
            .as_millis()
            .min(u128::from(u32::MAX - 1)) as u32;
        let mut done = 0;
        unsafe { GetOverlappedResultEx(device, &op, &mut done, ms, false) }.ok()?;
        operation.active = false;
        (Instant::now() <= until).then_some(done as usize)
    }
}
