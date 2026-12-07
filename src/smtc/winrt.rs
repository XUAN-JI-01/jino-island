use crate::resources;
use std::{
    cell::Cell,
    sync::mpsc,
    time::{Duration, Instant},
};
use windows::{
    core::{Error, RuntimeType},
    Foundation::{AsyncOperationCompletedHandler, AsyncStatus, IAsyncOperation},
    Win32::System::Com::{CoDecrementMTAUsage, CoIncrementMTAUsage, CO_MTA_USAGE_COOKIE},
};

pub(super) struct Apartment(CO_MTA_USAGE_COOKIE);
impl Drop for Apartment {
    fn drop(&mut self) {
        let _ = unsafe { CoDecrementMTAUsage(self.0) };
    }
}
pub(super) fn try_init_winrt() -> windows::core::Result<Apartment> {
    unsafe { CoIncrementMTAUsage() }.map(Apartment)
}
pub(super) fn init_winrt() -> Option<Apartment> {
    try_init_winrt().ok()
}

#[derive(Debug)]
pub(crate) struct MediaQueryError {
    stage: &'static str,
    called: Option<&'static str>,
    reason: &'static str,
    code: Option<u32>,
}
impl MediaQueryError {
    pub(crate) fn new(stage: &'static str, kind: &'static str) -> Self {
        Self {
            stage,
            called: None,
            reason: kind,
            code: None,
        }
    }
    pub(crate) fn windows(stage: &'static str, error: Error) -> Self {
        Self {
            code: Some(error.code().0 as u32),
            ..Self::new(stage, "WindowsError")
        }
    }
    pub(super) fn in_operation(mut self, name: &'static str) -> Self {
        self.called = Some(name);
        self
    }
    pub(crate) fn json(self) -> serde_json::Value {
        let place = match self.called {
            Some(api) => format!("{api}.{}", self.stage),
            None => self.stage.into(),
        };
        let mut data = serde_json::json!({"Kind":self.reason,"Stage":place});
        if let Some(code) = self.code {
            data["HRESULT"] = format!("0x{code:08X}").into();
        }
        data
    }
}
thread_local! {static RETRY:Cell<Option<Instant>>=const{Cell::new(None)};}
pub(super) fn media_result_in<T: RuntimeType + 'static>(
    lane: &'static resources::Lane,
    begin: impl FnOnce() -> windows::core::Result<IAsyncOperation<T>>,
) -> Result<T, MediaQueryError> {
    let now = Instant::now();
    if RETRY.with(|v| v.get().is_some_and(|deadline| now < deadline)) {
        return Err(MediaQueryError::new("Start", "RetryBackoff"));
    }
    resources::PENDING.reap(now);
    let reservation = lane
        .acquire()
        .ok_or_else(|| MediaQueryError::new("Start", "CapacityReached"))?;
    let op = begin().map_err(|error| {
        RETRY.with(|v| v.set(Some(now + Duration::from_secs(2))));
        MediaQueryError::windows("Start", error)
    })?;
    let limit = Instant::now() + Duration::from_millis(500);
    let terminal = || {
        op.Status()
            .is_ok_and(|status| status != AsyncStatus::Started)
    };
    if !terminal() {
        let (wake, notified) = mpsc::sync_channel(1);
        let handler = AsyncOperationCompletedHandler::<T>::new(move |_, _| {
            let _ = wake.try_send(());
            Ok(())
        });
        if op.SetCompleted(&handler).is_ok() {
            let _ = notified.recv_timeout(limit.saturating_duration_since(Instant::now()));
        } else {
            while Instant::now() < limit && !terminal() {
                std::thread::sleep(Duration::from_millis(15));
            }
        }
    }
    if terminal() {
        let answer = op
            .GetResults()
            .map_err(|e| MediaQueryError::windows("GetResults", e));
        let _ = op.Close();
        return answer;
    }
    let reason = op
        .Status()
        .err()
        .map(|e| MediaQueryError::windows("Status", e))
        .unwrap_or_else(|| MediaQueryError::new("Status", "Timeout"));
    let _ = op.Cancel();
    resources::TIMEOUTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let resume = Instant::now() + Duration::from_secs(30);
    RETRY.with(|v| v.set(Some(resume)));
    resources::PENDING.retain(
        reservation,
        move || op.Status().is_ok_and(|s| s != AsyncStatus::Started) && op.Close().is_ok(),
        resume,
    );
    Err(reason)
}
pub(super) fn media_result<T: RuntimeType + 'static>(
    begin: impl FnOnce() -> windows::core::Result<IAsyncOperation<T>>,
) -> Option<T> {
    media_result_in(&resources::ASYNC, begin).ok()
}
pub(super) fn artwork_result<T: RuntimeType + 'static>(
    begin: impl FnOnce() -> windows::core::Result<IAsyncOperation<T>>,
) -> Option<T> {
    media_result_in(&resources::ASYNC_ARTWORK, begin).ok()
}
