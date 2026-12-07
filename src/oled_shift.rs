//! A small periodic displacement parallel to the dock edge, in physical pixels.
use crate::model::Dock;
use std::{cmp::Ordering, time::Duration};

pub const STEP: Duration = Duration::from_secs(45);
pub const MAX_SHIFT: i32 = 3;
pub const CYCLE: u32 = 4 * MAX_SHIFT as u32;

pub fn offset(elapsed: Duration) -> i32 {
    let beat = elapsed.as_secs() / STEP.as_secs();
    let phase = ((beat + MAX_SHIFT as u64) % u64::from(CYCLE)) as i32;
    MAX_SHIFT - (2 * MAX_SHIFT - phase).abs()
}

pub fn shift(enabled: bool, dock: Dock, elapsed: Duration) -> (i32, i32) {
    match (enabled, dock.is_side()) {
        (false, _) => (0, 0),
        (true, true) => (0, offset(elapsed)),
        (true, false) => (offset(elapsed), 0),
    }
}

pub fn toward(current: (i32, i32), target: (i32, i32)) -> (i32, i32) {
    let next = |now: i32, end: i32| match now.cmp(&end) {
        Ordering::Less => now + 1,
        Ordering::Greater => now - 1,
        Ordering::Equal => now,
    };
    (next(current.0, target.0), next(current.1, target.1))
}

pub fn should_move(expanded: bool, dragging: bool, editing: bool) -> bool {
    !(expanded || dragging || editing)
}

pub fn until_next_step(elapsed: Duration) -> Duration {
    let phase_ms = elapsed.as_millis() % STEP.as_millis();
    (STEP - Duration::from_millis(phase_ms as u64)).max(Duration::from_millis(150))
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/compat_v305/oled_shift.rs"));
