//! Display a language notice only when an explicit switch coincides with a change of input state.
use std::time::{Duration, Instant};
type Context = (usize, usize);
const INTENT_LIFETIME: Duration = Duration::from_millis(500);
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub context: Context,
    pub layout: usize,
    pub profile: Option<(u128, u128)>,
    pub native: Option<bool>,
}
impl State {
    fn label(&self) -> &'static str {
        if self.native == Some(false) {
            return "英语";
        }
        match self.layout & 1023 {
            4 => "中文",
            9 => "英语",
            17 => "日语",
            18 => "韩语",
            _ => "已切换",
        }
    }
    #[cfg(windows)]
    pub fn read() -> Option<Self> {
        platform::snapshot(true)
    }
    #[cfg(windows)]
    pub(crate) fn identity() -> Option<Self> {
        platform::snapshot(false)
    }
    #[cfg(not(windows))]
    pub fn read() -> Option<Self> {
        None
    }
}
pub struct Monitor {
    current: Option<State>,
}
fn differ<T: PartialEq>(first: Option<T>, second: Option<T>) -> bool {
    matches!((first,second),(Some(a),Some(b)) if a!=b)
}
impl Monitor {
    pub fn new(initial: Option<State>) -> Self {
        Self { current: initial }
    }
    pub fn observe(&mut self, sample: Option<State>, manual: bool) -> Option<&'static str> {
        let mut fresh = sample.filter(|s| s.layout != 0)?;
        let mut changed = false;
        if let Some(previous) = self.current.filter(|s| s.context == fresh.context) {
            let layout_changed = previous.layout != fresh.layout;
            let profile_changed = differ(previous.profile, fresh.profile);
            changed = layout_changed || profile_changed || differ(previous.native, fresh.native);
            if !layout_changed {
                fresh.profile = fresh.profile.or(previous.profile);
                if !profile_changed {
                    fresh.native = fresh.native.or(previous.native);
                }
            }
        }
        self.current = Some(fresh);
        (changed && manual).then(|| fresh.label())
    }
}

// Store only a modifier mask and one short-lived switch intention. Ordinary key codes are
// classified as cancellation and discarded before requesting a window or control identity.
enum Stroke {
    Modifier(u16),
    Space,
    Cancel,
}
const SHIFT: u16 = 3;
const WIN: u16 = 192;
impl Stroke {
    fn classify(code: u32) -> Self {
        match code {
            0x10 | 0xa0 => Self::Modifier(1),
            0xa1 => Self::Modifier(2),
            0x11 | 0xa2 => Self::Modifier(4),
            0xa3 => Self::Modifier(8),
            0x12 | 0xa4 => Self::Modifier(16),
            0xa5 => Self::Modifier(32),
            0x5b => Self::Modifier(64),
            0x5c => Self::Modifier(128),
            0x20 => Self::Space,
            _ => Self::Cancel,
        }
    }
}
#[derive(Default)]
struct SwitchKeys {
    held: u16,
    gesture: Option<Context>,
    armed: Option<(Context, Instant)>,
}
impl SwitchKeys {
    fn clear(&mut self) {
        self.gesture = None;
        self.armed = None;
    }
    fn event(&mut self, stroke: Stroke, down: bool, context: Option<Context>, now: Instant) {
        match stroke {
            Stroke::Cancel => {
                if down {
                    self.clear();
                }
            }
            Stroke::Space => {
                if down {
                    let can_switch = self.held & WIN != 0
                        && self.held & !WIN == 0
                        && self.gesture.is_some()
                        && self.gesture == context;
                    self.clear();
                    if can_switch {
                        self.armed = context.map(|id| (id, now));
                    }
                }
            }
            Stroke::Modifier(bit) => {
                let prior = self.held;
                if down {
                    if self.held == 0 {
                        self.gesture = context;
                        self.armed = None;
                    }
                    self.held |= bit;
                } else {
                    self.held &= !bit;
                }
                if context.is_none() || self.gesture != context {
                    self.clear();
                    return;
                }
                let relevant = if down { self.held } else { prior };
                if relevant & SHIFT != 0 && relevant & WIN == 0 {
                    self.armed = context.map(|id| (id, now));
                }
                if self.held == 0 {
                    self.gesture = None;
                }
            }
        }
    }
    fn allows(&mut self, context: Context, at: Instant) -> bool {
        if let Some((id, since)) = self.armed {
            if id == context && at.saturating_duration_since(since) <= INTENT_LIFETIME {
                return true;
            }
            self.armed = None;
        }
        false
    }
    #[cfg(test)]
    fn key(&mut self, code: u32, down: bool, id: Context, time: Instant) {
        self.event(Stroke::classify(code), down, Some(id), time);
    }
}
#[cfg(windows)]
mod platform;
#[cfg(windows)]
pub(crate) mod actions;
#[cfg(windows)]
pub use platform::Shortcuts;
#[cfg(windows)]
pub(crate) use platform::{monitoring, switch_recent, dock_count, dock_key};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn releasing_one_shift_keeps_the_other_side_held() {
        let mut intent = SwitchKeys::default();
        let now = Instant::now();
        for (vk, down) in [(0xa0, true), (0xa1, true), (0xa0, false)] {
            intent.key(vk, down, (1, 2), now);
        }
        assert_ne!(intent.held & SHIFT, 0);
        assert!(intent.allows((1, 2), now));
        intent.key(0x41, true, (1, 2), now);
        assert!(!intent.allows((1, 2), now));
    }
    #[test]
    fn another_programs_layout_is_a_new_baseline() {
        let state = State {
            context: (1, 2),
            layout: 1033,
            ..State::default()
        };
        let mut watch = Monitor::new(Some(state));
        assert_eq!(
            watch.observe(
                Some(State {
                    context: (3, 4),
                    layout: 2052,
                    ..state
                }),
                true
            ),
            None
        );
    }
}
