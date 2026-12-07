//! Shared limits and I/O for read-only receiver telemetry. A device may expose
//! several HID collections; picking the first ambiguous match can query the wrong device.
use super::super::usb_hid::{self, Collection, Handle};
use std::time::{Duration, Instant};

pub(super) type Reading = (u8, Option<bool>);

pub(super) fn single<T>(mut choices: impl Iterator<Item = T>) -> Option<T> {
    let first = choices.next()?;
    choices.next().is_none().then_some(first)
}

pub(super) fn open(instance: &str, accepts: impl Fn(&Collection) -> bool) -> Option<Handle> {
    single(usb_hid::collections(instance).into_iter().filter(accepts))?.open()
}

pub(super) fn deadline(ms: u64) -> Instant {
    Instant::now() + Duration::from_millis(ms)
}

/// Don't initiate a delayed operation if its settling time already exceeds the budget.
pub(super) fn settle(ms: u64, stop: Instant) -> Option<()> {
    let wait = Duration::from_millis(ms);
    if stop.saturating_duration_since(Instant::now()) <= wait {
        return None;
    }
    std::thread::sleep(wait);
    Some(())
}

pub(super) fn receive<T>(
    device: &mut Handle,
    stop: Instant,
    decode: impl Fn(&[u8]) -> Option<T>,
) -> Option<T> {
    while Instant::now() < stop {
        let bytes = device.read(stop)?;
        if let Some(value) = decode(&bytes) {
            return Some(value);
        }
    }
    None
}

pub(super) fn reading(level: u8, charging: Option<bool>) -> Option<Reading> {
    (level <= 100).then_some((level, charging))
}

pub(super) fn byte_sum(bytes: &[u8]) -> u8 {
    bytes.iter().copied().fold(0, u8::wrapping_add)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indistinguishable_hid_collections_have_no_safe_default() {
        assert_eq!(single([].into_iter()), None::<u16>);
        assert_eq!(single([99].into_iter()), Some(99));
        assert_eq!(single([10, 10].into_iter()), None);
        assert_eq!(settle(3000, Instant::now()), None);
    }
}
