use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;

const SETTLE: Duration = Duration::from_millis(160);

#[derive(Default)]
pub(crate) struct WindowBounds {
    proposal: Option<(RECT, Instant)>,
}

impl WindowBounds {
    /// Grow immediately. A reduction must survive a complete, stationary settle interval.
    pub(crate) fn target(&mut self, current: RECT, tight: RECT, full: RECT, transitioning: bool, now: Instant)
        -> (RECT, Option<Duration>) {
        let valid = preserve_overlap(tight, full) == Some(tight);
        let fits = preserve_overlap(tight, current) == Some(tight);
        if !valid || transitioning || (fits && current == tight) {
            self.proposal = None;
            let available = if valid && fits { current } else { full };
            return (available, None);
        }
        let delay = match self.proposal {
            Some((pending, started)) if pending == tight && fits => SETTLE.saturating_sub(now.saturating_duration_since(started)),
            _ => {
                self.proposal = Some((tight, now));
                SETTLE
            }
        };
        if delay.is_zero() { (tight, None) }
        else { (if fits { current } else { full }, Some(delay)) }
    }
}

pub(crate) fn preserve_overlap(first: RECT, second: RECT) -> Option<RECT> {
    let x = first.left.max(second.left)..first.right.min(second.right);
    let y = first.top.max(second.top)..first.bottom.min(second.bottom);
    if x.is_empty() || y.is_empty() { return None; }
    Some(RECT { left: x.start, right: x.end, top: y.start, bottom: y.end })
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/compat_v305/window_bounds.rs"));
