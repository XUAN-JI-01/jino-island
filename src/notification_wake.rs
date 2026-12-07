//! Waitable signals used by the notification listener. The event log is a change notification only.
use std::num::NonZeroIsize;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::core::{w, Error, Result};
use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_TIMEOUT, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, SetEvent, WaitForSingleObject};
use windows_sys::Win32::System::EventLog::{
    EvtClose, EvtNext, EvtSubscribe, EvtSubscribeToFutureEvents, EVT_HANDLE,
};

pub(crate) struct NotificationEvent(OwnedHandle);
impl NotificationEvent {
    pub(crate) fn new(manual_reset: bool) -> Result<Self> {
        let event = unsafe { CreateEventW(None, manual_reset, false, None)? };
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(event.0) }))
    }

    pub(crate) fn handle(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }

    pub(crate) fn signal(&self) {
        let _ = unsafe { SetEvent(self.handle()) };
    }

    pub(crate) fn is_signaled(&self) -> bool {
        unsafe { WaitForSingleObject(self.handle(), 0) == WAIT_OBJECT_0 }
    }
}

struct Subscription(NonZeroIsize);
impl Drop for Subscription {
    fn drop(&mut self) {
        unsafe {
            EvtClose(self.0.get());
        }
    }
}

// The API returns event handles, including when the consumer never renders an event.
// Own every returned slot immediately so even an early error closes what the service supplied.
#[derive(Default)]
struct Batch([EVT_HANDLE; 32]);
impl Drop for Batch {
    fn drop(&mut self) {
        for &record in self.0.iter().take_while(|&&value| value != 0) {
            unsafe {
                EvtClose(record);
            }
        }
    }
}

impl Subscription {
    fn discard_ready(&self) -> Result<usize> {
        let mut batch = Batch::default();
        let mut received = 0;
        let ok = unsafe {
            EvtNext(
                self.0.get(),
                batch.0.len() as u32,
                batch.0.as_mut_ptr(),
                0,
                0,
                &mut received,
            )
        };
        if ok != 0 {
            return Ok(received as usize);
        }
        let cause = Error::from_win32();
        if cause.code() == ERROR_NO_MORE_ITEMS.to_hresult()
            || cause.code() == ERROR_TIMEOUT.to_hresult()
        {
            Ok(0)
        } else {
            Err(cause)
        }
    }
}

pub(super) struct NotificationLog {
    subscription: Subscription, // Drop the subscription before closing its waitable signal.
    ready: NotificationEvent,
}
impl NotificationLog {
    pub(super) fn subscribe() -> Result<Self> {
        let ready = NotificationEvent::new(true)?;
        let handle = unsafe {
            EvtSubscribe(0,ready.handle().0,
                w!("Microsoft-Windows-PushNotification-Platform/Operational").as_ptr(),
                w!("*[System[(EventID=3052 or EventID=3054 or EventID=3055 or EventID=3056 or EventID=3153)]]").as_ptr(),
                0,std::ptr::null(),None,EvtSubscribeToFutureEvents)
        };
        let log = Self {
            subscription: Subscription(NonZeroIsize::new(handle).ok_or_else(Error::from_win32)?),
            ready,
        };
        log.drain()?;
        Ok(log)
    }
    pub(super) fn event(&self) -> HANDLE {
        self.ready.handle()
    }

    pub(super) fn drain(&self) -> Result<bool> {
        // Reset first: an arrival between the last EvtNext and the consumer's wait remains signaled.
        unsafe {
            ResetEvent(self.event())?;
        }
        let mut total = 0;
        loop {
            let available = self.subscription.discard_ready()?;
            if available == 0 {
                return Ok(total != 0);
            }
            total += available;
            if total >= 64 {
                self.ready.signal();
                return Ok(true);
            }
        }
    }
}
#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/compat_v305/notification_wake.rs"));
