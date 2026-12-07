// V3.0.5 compatibility tests with current sampler fixtures. See LICENSE.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_wake_events_keep_stop_and_coalesce_wakes() {
        let stop = NotificationEvent::new(true).unwrap();
        assert!(!stop.is_signaled());
        stop.signal();
        assert!(stop.is_signaled());
        assert!(stop.is_signaled());

        let wake = NotificationEvent::new(false).unwrap();
        wake.signal();
        wake.signal();
        assert!(wake.is_signaled());
        assert!(!wake.is_signaled());
    }
}
