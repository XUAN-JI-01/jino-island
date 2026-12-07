//! Apply the user's capture preference to the capsule's own window group.
use windows::Win32::Foundation::HWND;
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows::Win32::UI::WindowsAndMessaging as wm;

fn supported_version(major: u32, build: u32) -> bool {
    (major, build) >= (10, 19041)
}
pub(super) fn supported() -> bool {
    static ELIGIBLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ELIGIBLE.get_or_init(|| {
        #[link(name = "ntdll")]
        extern "system" {
            fn RtlGetVersion(version: *mut OSVERSIONINFOW) -> i32;
        }
        let mut os = OSVERSIONINFOW::default();
        os.dwOSVersionInfoSize = std::mem::size_of_val(&os) as u32;
        unsafe {
            RtlGetVersion(&mut os) >= 0 && supported_version(os.dwMajorVersion, os.dwBuildNumber)
        }
    })
}

#[derive(Copy, Clone)]
pub(super) struct Target {
    pub hwnd: HWND,
    pub name: &'static str,
}
pub(super) type Targets = [Option<Target>; 4];

fn set_affinity(window: Target, hidden: bool) -> Result<(), String> {
    let affinity = match hidden {
        true => wm::WDA_EXCLUDEFROMCAPTURE,
        false => wm::WDA_NONE,
    };
    unsafe { wm::SetWindowDisplayAffinity(window.hwnd, affinity) }.map_err(|err| {
        let verb = if hidden { "启用" } else { "取消" };
        format!("{}无法{verb}截图排除（{}）", window.name, err.code())
    })?;
    if !hidden {
        let mut value = wm::WDA_NONE.0;
        if unsafe { wm::GetWindowDisplayAffinity(window.hwnd, &mut value) }.is_ok()
            && value != affinity.0
        {
            return Err(format!("{}仍被系统标记为不参与录制", window.name));
        }
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Exclusion {
    active: bool,
    clear_pending: bool,
    error: Option<String>,
}
impl Exclusion {
    /// Windows may refuse a change while recreating a layered HWND. Clear every
    /// member and retry a transient failure for that member once.
    fn restore(
        &mut self,
        windows: impl IntoIterator<Item = Target>,
        cause: Option<String>,
        mut apply: impl FnMut(Target, bool) -> Result<(), String>,
    ) {
        self.active = false;
        let failures = windows
            .into_iter()
            .filter_map(|w| apply(w, false).or_else(|_| apply(w, false)).err());
        let problem = failures.fold(None, |first, next| first.or(Some(next)));
        self.clear_pending = problem.is_some();
        self.error = match (cause, problem) {
            (message, None) => message,
            (None, Some(e)) => Some(format!("{e}。请从托盘退出并重新启动Jino的小岛。")),
            (Some(primary), Some(e)) => {
                Some(format!("{primary}。{e}。请从托盘退出并重新启动Jino的小岛。"))
            }
        };
    }
    pub(super) fn set(&mut self, desired: bool, targets: Targets) {
        self.set_with(desired, targets, supported, set_affinity);
    }
    fn set_with(
        &mut self,
        desired: bool,
        targets: Targets,
        available: impl FnOnce() -> bool,
        mut apply: impl FnMut(Target, bool) -> Result<(), String>,
    ) {
        if desired {
            if self.active {
                return;
            }
            if !available() {
                self.error =
                    Some("隐藏截图和录屏中的Jino的小岛需要 Windows 10 2004 或更新版本".into());
                return;
            }
            let mut members = targets.into_iter().flatten();
            match members.try_for_each(|target| apply(target, true)) {
                Err(error) => self.restore(targets.into_iter().flatten(), Some(error), apply),
                Ok(()) => {
                    self.active = true;
                    self.clear_pending = false;
                    self.error = None;
                }
            }
        } else if self.active || self.clear_pending {
            self.restore(targets.into_iter().flatten(), None, apply);
        }
    }
    pub(super) fn add(&mut self, target: Target, existing: Targets) {
        self.add_with(target, existing, set_affinity);
    }
    fn add_with(
        &mut self,
        target: Target,
        existing: Targets,
        mut apply: impl FnMut(Target, bool) -> Result<(), String>,
    ) {
        if !self.active {
            return;
        }
        if let Err(reason) = apply(target, true) {
            self.restore(
                existing.into_iter().flatten().chain(Some(target)),
                Some(reason),
                apply,
            );
        }
    }
    pub(super) fn render<T>(
        &mut self,
        targets: Targets,
        new_target: Option<Target>,
        render: impl FnMut() -> windows::core::Result<T>,
    ) -> windows::core::Result<T> {
        self.render_with(targets, new_target, render, set_affinity)
    }
    fn render_with<T>(
        &mut self,
        targets: Targets,
        new_target: Option<Target>,
        mut render: impl FnMut() -> windows::core::Result<T>,
        apply: impl FnMut(Target, bool) -> Result<(), String>,
    ) -> windows::core::Result<T> {
        match render() {
            Err(error) if self.active => {
                self.restore(
                    targets.into_iter().flatten().chain(new_target),
                    Some(format!(
                        "截图排除期间Jino的小岛窗口更新失败（{}）",
                        error.code()
                    )),
                    apply,
                );
                render()
            }
            outcome => outcome,
        }
    }
    pub(super) fn take_error(&mut self) -> Option<String> {
        self.error.take()
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn target(id: usize) -> Target {
        Target {
            hwnd: HWND(id as *mut _),
            name: "测试窗口",
        }
    }

    #[test]
    fn capture_exclusion_requires_windows_10_build_19041_or_newer() {
        assert!(!supported_version(6, 99999));
        assert!(!supported_version(10, 19040));
        assert!(supported_version(10, 19041));
        assert!(supported_version(10, 26100));
        assert!(supported_version(11, 1));
    }

    #[test]
    fn capture_exclusion_only_changes_windows_when_requested() {
        let mut state = Exclusion::default();
        let targets = [Some(target(1)), Some(target(2)), None, None];
        let mut changes = Vec::new();
        let mut apply = |window: Target, enabled| {
            changes.push((window.hwnd.0 as usize, enabled));
            Ok(())
        };
        state.set_with(
            false,
            targets,
            || panic!("默认关闭时无需检查系统"),
            &mut apply,
        );
        state.add_with(target(3), targets, &mut apply);
        state.set_with(true, targets, || true, &mut apply);
        state.set_with(
            true,
            targets,
            || panic!("状态未变时无需检查系统"),
            &mut apply,
        );
        state.add_with(target(3), targets, &mut apply);
        state.set_with(
            false,
            [targets[0], targets[1], Some(target(3)), None],
            || true,
            &mut apply,
        );
        state.set_with(
            false,
            targets,
            || panic!("状态未变时无需检查系统"),
            &mut apply,
        );
        assert_eq!(
            changes,
            [
                (1, true),
                (2, true),
                (3, true),
                (1, false),
                (2, false),
                (3, false)
            ]
        );
        assert!(state.take_error().is_none());
    }

    #[test]
    fn capture_exclusion_never_calls_legacy_windows_affinity() {
        let mut state = Exclusion::default();
        let targets = [Some(target(1)), None, None, None];
        let apply = |_: Target, _| panic!("旧版系统不能应用捕获属性");
        state.set_with(true, targets, || false, apply);
        assert!(state
            .take_error()
            .is_some_and(|error| error.contains("Windows 10 2004")));
        state.add_with(target(2), targets, apply);
        state.set_with(false, targets, || false, apply);
        assert!(state.take_error().is_none());
    }

    #[test]
    fn capture_exclusion_rolls_back_all_windows_if_an_existing_layer_refuses() {
        let mut state = Exclusion::default();
        let targets = [Some(target(1)), Some(target(2)), Some(target(3)), None];
        let mut changes = Vec::new();
        let mut apply = |window: Target, enabled| {
            let id = window.hwnd.0 as usize;
            changes.push((id, enabled));
            if id == 2 && enabled {
                Err("分层窗口失败".into())
            } else {
                Ok(())
            }
        };
        state.set_with(true, targets, || true, &mut apply);
        state.add_with(target(4), targets, &mut apply);
        assert_eq!(
            changes,
            [(1, true), (2, true), (1, false), (2, false), (3, false)]
        );
        assert_eq!(state.take_error().as_deref(), Some("分层窗口失败"));
        assert!(state.take_error().is_none());
        let mut retried = Vec::new();
        state.set_with(
            true,
            targets,
            || true,
            |window, enabled| {
                assert!(enabled);
                retried.push(window.hwnd.0 as usize);
                Ok(())
            },
        );
        assert_eq!(retried, [1, 2, 3]);
    }

    #[test]
    fn capture_exclusion_reports_a_late_layer_failure_and_releases_previous_windows() {
        let mut state = Exclusion::default();
        let targets = [Some(target(1)), Some(target(2)), None, None];
        let mut changes = Vec::new();
        let mut apply = |window: Target, enabled| {
            let id = window.hwnd.0 as usize;
            changes.push((id, enabled));
            match (id, enabled) {
                (3, true) => Err("新底板失败".into()),
                (2, false) => Err("旧分层窗口恢复失败".into()),
                _ => Ok(()),
            }
        };
        state.set_with(true, targets, || true, &mut apply);
        state.add_with(target(3), targets, &mut apply);
        state.add_with(target(4), targets, &mut apply);
        assert_eq!(
            changes,
            [
                (1, true),
                (2, true),
                (3, true),
                (1, false),
                (2, false),
                (2, false),
                (3, false)
            ]
        );
        let error = state.take_error().unwrap();
        assert!(error.contains("新底板失败"));
        assert!(error.contains("旧分层窗口恢复失败"));
    }

    #[test]
    fn capture_exclusion_retries_only_the_window_that_failed_to_clear() {
        let mut state = Exclusion::default();
        let targets = [
            Some(target(1)),
            Some(target(2)),
            Some(target(3)),
            Some(target(4)),
        ];
        state.set_with(true, targets, || true, |_, _| Ok(()));
        let mut changes = Vec::new();
        state.set_with(
            false,
            targets,
            || true,
            |window, enabled| {
                assert!(!enabled);
                let id = window.hwnd.0 as usize;
                let failed_once = id == 2 && !changes.contains(&id);
                changes.push(id);
                if failed_once {
                    Err("暂时无法清除".into())
                } else {
                    Ok(())
                }
            },
        );
        assert_eq!(changes, [1, 2, 2, 3, 4]);
        assert!(!state.clear_pending);
        assert!(state.take_error().is_none());
    }

    #[test]
    fn repeated_off_can_finish_clear_after_a_persistent_error() {
        let mut state = Exclusion::default();
        let targets = [Some(target(1)), Some(target(2)), None, None];
        state.set_with(true, targets, || true, |_, _| Ok(()));
        state.set_with(
            false,
            targets,
            || true,
            |window, _| {
                if window.hwnd == target(2).hwnd {
                    Err("清除失败".into())
                } else {
                    Ok(())
                }
            },
        );
        assert!(state.clear_pending);
        assert!(state
            .take_error()
            .is_some_and(|error| error.contains("托盘")));
        let mut cleared = Vec::new();
        state.set_with(
            false,
            targets,
            || true,
            |window, enabled| {
                assert!(!enabled);
                cleared.push(window.hwnd.0 as usize);
                Ok(())
            },
        );
        assert_eq!(cleared, [1, 2]);
        assert!(!state.clear_pending);
        assert!(state.take_error().is_none());
    }

    #[test]
    fn capture_exclusion_retries_a_render_failure_once_after_clearing_new_and_existing_windows() {
        use windows::Win32::Foundation::E_FAIL;
        let mut state = Exclusion::default();
        let targets = [Some(target(1)), None, None, None];
        let changes = std::cell::RefCell::new(Vec::new());
        state.set_with(true, targets, || true, |_, _| Ok(()));
        state.add_with(target(2), targets, |_, _| Ok(()));
        let result = state.render_with(
            targets,
            Some(target(2)),
            || {
                let mut changes = changes.borrow_mut();
                changes.push(0);
                if changes.len() == 1 {
                    Err(E_FAIL.into())
                } else {
                    Ok(())
                }
            },
            |window, enabled| {
                assert!(!enabled);
                changes.borrow_mut().push(window.hwnd.0 as usize);
                Ok(())
            },
        );
        assert!(result.is_ok());
        assert_eq!(changes.into_inner(), [0, 1, 2, 0]);
        assert!(state
            .take_error()
            .is_some_and(|error| error.contains("窗口更新失败")));
        let mut attempts = 0;
        assert!(state
            .render_with(
                targets,
                None,
                || {
                    attempts += 1;
                    Err::<(), _>(E_FAIL.into())
                },
                |_, _| panic!("排除已清除")
            )
            .is_err());
        assert_eq!(attempts, 1);
    }
}
