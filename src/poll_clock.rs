use std::time::{Duration, Instant};

/// An absent sample is immediately due, including just after Windows boots.
#[derive(Default, Debug, Copy, Clone)]
pub struct PollClock(Option<Instant>);

impl PollClock {
    pub fn now() -> Self {
        Self(Some(Instant::now()))
    }

    pub fn ready(&self, interval: Duration) -> bool {
        self.ready_at(Instant::now(), interval)
    }

    fn ready_at(&self, observed: Instant, interval: Duration) -> bool {
        match self.0 {
            None => true,
            Some(_) if interval.is_zero() => true,
            Some(sample) => sample.checked_add(interval).is_some_and(|deadline| observed >= deadline),
        }
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/compat_v305/poll_clock.rs"));
