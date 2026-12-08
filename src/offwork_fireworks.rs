//! Short, monitor-local shift reminders. No worker or drawing resource exists between reminders.
use crate::app::ShiftOccasion;
use std::sync::Mutex;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::IsWindow;

mod scene;
mod window;

#[derive(Clone)]
struct Request {
    options: crate::app::SceneOptions,
    owner: isize,
    scene: ShiftOccasion,
    reduced_motion: bool,
}

#[derive(Default)]
struct Schedule {
    playing: Option<ShiftOccasion>,
    next: std::collections::VecDeque<Request>,
}

impl Schedule {
    fn offer(&mut self, request: Request) -> bool {
        match self.playing {
            None => {
                self.playing = Some(request.scene);
                true
            }
            Some(active) if active != request.scene => {
                if !self.next.iter().any(|item| item.scene == request.scene) {
                    self.next.push_back(request);
                }
                false
            }
            _ => false,
        }
    }
    fn finished(&mut self, locked: bool) -> Option<Request> {
        if locked { self.next.clear(); }
        let next = self.next.pop_front();
        self.playing = next.as_ref().map(|r| r.scene);
        next
    }
}

static SCHEDULE: Mutex<Schedule> = Mutex::new(Schedule {
    playing: None,
    next: std::collections::VecDeque::new(),
});
fn schedule() -> std::sync::MutexGuard<'static, Schedule> {
    SCHEDULE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn start_for_window(owner: HWND, scene: ShiftOccasion, reduced_motion: bool, options: crate::app::SceneOptions) {
    if owner.is_invalid() || !unsafe { IsWindow(owner) }.as_bool() || crate::system::screen_locked()
    {
        return;
    }
    let request = Request {
        options,
        owner: owner.0 as isize,
        scene,
        reduced_motion,
    };
    let mut queue = schedule();
    if !queue.offer(request.clone()) {
        return;
    }
    // Keep this mutex until creation returns. A failed spawn cannot strand a queued request.
    let started = std::thread::Builder::new()
        .name("dabai-shift-scene".into())
        .spawn(move || {
            let mut current = Some(request);
            while let Some(request) = current {
                let locked = crate::system::screen_locked() || window::present(request);
                current = schedule().finished(locked);
            }
        });
    if started.is_err() {
        queue.finished(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_coalesces_and_simultaneous_distinct_reminders_remain_ordered() {
        let first = Request {
            options: Default::default(),
            owner: 1,
            scene: ShiftOccasion::Lunch,
            reduced_motion: false,
        };
        let second = Request {
            scene: ShiftOccasion::OffWork,
            ..first.clone()
        };
        let mut s = Schedule::default();
        assert!(s.offer(first.clone()));
        for _ in 0..20 {
            assert!(!s.offer(first.clone()));
            assert!(!s.offer(second.clone()));
        }
        assert_eq!(s.finished(false).unwrap().scene, second.scene);
        assert!(s.finished(false).is_none());
        assert!(s.offer(second.clone()));
        assert!(!s.offer(first.clone()));
        assert!(s.finished(true).is_none());
        assert!(s.offer(first.clone()));
    }
}
