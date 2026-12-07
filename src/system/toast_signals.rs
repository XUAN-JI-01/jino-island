use super::notification_wake::{NotificationEvent, NotificationLog};
use std::time::{Duration, Instant};
use windows::core::{Error, Result};
use windows::Win32::{
    Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::WaitForMultipleObjects,
};

pub(super) const NOTIFICATION_POLL_FALLBACK: Duration = Duration::from_secs(5);
pub(super) const NOTIFICATION_ACCOUNT_SAMPLE: Duration = Duration::from_secs(1);
pub(super) const NOTIFICATION_MIN_GAP: Duration = Duration::from_millis(750);
const COALESCE: Duration = Duration::from_millis(200);
const RECONCILE: Duration = Duration::from_secs(20);

pub(super) fn wait_for_notification_refresh(
    stop: &NotificationEvent,
    change: &NotificationEvent,
    native: bool,
    log: &mut Option<NotificationLog>,
    retry: bool,
    sample_enabled: bool,
    mut sample: impl FnMut(),
) -> Result<bool> {
    let start = Instant::now();
    let backup = start + NOTIFICATION_POLL_FALLBACK;
    let mut refresh = if retry || (!native && log.is_none()) {
        backup
    } else {
        start + RECONCILE
    };
    let mut account = start + NOTIFICATION_ACCOUNT_SAMPLE;
    loop {
        if stop.is_signaled() {
            return Ok(false);
        }
        let now = Instant::now();
        if now >= refresh {
            return Ok(true);
        }
        if sample_enabled && now >= account {
            sample();
            account = Instant::now() + NOTIFICATION_ACCOUNT_SAMPLE;
        }
        let next = if sample_enabled {
            account.min(refresh)
        } else {
            refresh
        };
        let ms = next
            .saturating_duration_since(Instant::now())
            .as_millis()
            .clamp(1, u128::from(u32::MAX - 1)) as u32;
        let signals = [
            stop.handle(),
            change.handle(),
            log.as_ref()
                .map(|l| l.event())
                .unwrap_or_else(|| stop.handle()),
        ];
        let count = 2 + usize::from(log.is_some());
        let wait = unsafe { WaitForMultipleObjects(&signals[..count], false, ms) };
        if wait == WAIT_TIMEOUT {
            continue;
        }
        let event = wait.0.wrapping_sub(WAIT_OBJECT_0.0);
        match event {
            0 => return Ok(false),
            1 => {}
            2 if log.is_some() => match log.as_ref().unwrap().drain() {
                Ok(true) => {}
                Ok(false) => continue,
                Err(_) => {
                    log.take();
                    refresh = refresh.min(backup);
                    continue;
                }
            },
            _ => return Err(Error::from_win32()),
        }
        refresh = refresh.min((Instant::now() + COALESCE).max(start + NOTIFICATION_MIN_GAP));
    }
}
