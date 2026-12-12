//! Own the window subscriptions and select the presentation path at startup.
use super::*;
use eframe::egui;
use eframe::wgpu::Backend;
use windows::Win32::Foundation::HINSTANCE;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_MBUTTON;

#[derive(Default)]
pub(super) struct Hooks {
    foreground: Option<HWINEVENTHOOK>,
    wheel: Option<HHOOK>,
}
impl Hooks {
    fn attach(hwnd: HWND, ctx: &egui::Context) -> Self {
        let hook = unsafe {
            apply_style(hwnd, false, false);
            let _ = enable_alpha_composition(hwnd);
            let _ = SetWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID, 0);
            let _ = windows::Win32::System::DataExchange::AddClipboardFormatListener(hwnd);
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(on_foreground),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        let foreground = (!hook.is_invalid()).then_some(hook);
        if foreground.is_some() {
            FG_CONTEXT.set(Some((hwnd, ctx.clone())));
        }
        Self {
            foreground,
            wheel: None,
        }
    }
    fn stop_wheel(&mut self, owner: HWND) {
        if PAGE_WHEEL_TARGET
            .get()
            .is_some_and(|(window, _)| window == owner)
        {
            PAGE_WHEEL_TARGET.set(None);
        }
        if let Some(hook) = self.wheel.take() {
            unsafe {
                let _ = UnhookWindowsHookEx(hook);
            }
        }
    }
    fn scroll(&mut self, owner: HWND, screen: Option<RECT>) {
        let Some(bounds) = screen else {
            self.stop_wheel(owner);
            return;
        };
        if self.wheel.is_none() {
            self.wheel = unsafe { GetModuleHandleW(None) }.ok().and_then(|module| {
                unsafe {
                    SetWindowsHookExW(WH_MOUSE_LL, Some(on_page_wheel), HINSTANCE(module.0), 0)
                }
                .ok()
            });
        }
        if self.wheel.is_some() {
            PAGE_WHEEL_TARGET.set(Some((owner, bounds)));
        }
    }
    fn detach(&mut self, owner: HWND) {
        self.stop_wheel(owner);
        unsafe {
            let _ = windows::Win32::System::DataExchange::RemoveClipboardFormatListener(owner);
            let _ = RemoveWindowSubclass(owner, Some(subclass), SUBCLASS_ID);
        }
        if let Some(hook) = self.foreground.take() {
            unsafe {
                let _ = UnhookWinEvent(hook);
            }
            FG_CONTEXT.with_borrow_mut(|entry| {
                if entry.as_ref().is_some_and(|(hwnd, _)| *hwnd == owner) {
                    *entry = None;
                }
            });
        }
    }
}
#[derive(Clone, Copy)]
struct Renderer {
    direct: bool,
    opaque: bool,
    gl_crop: bool,
}
impl Renderer {
    fn select(direct: bool, has_gl: bool, needs_clip: bool) -> Self {
        let opaque = needs_clip && !direct;
        Self {
            direct,
            opaque,
            gl_crop: has_gl && !direct && !opaque,
        }
    }
    fn detect(cc: &eframe::CreationContext<'_>, hwnd: HWND) -> (Self, Option<Backend>) {
        use eframe::glow::HasContext;
        let backend = cc
            .wgpu_render_state
            .as_ref()
            .map(|r| r.adapter.get_info().backend);
        let (vendor, device) = cc.gl.as_ref().map_or_else(Default::default, |gl| unsafe {
            (
                gl.get_parameter_string(eframe::glow::VENDOR),
                gl.get_parameter_string(eframe::glow::RENDERER),
            )
        });
        let requested =
            surface_needs_outline_clip(backend, &vendor, &device) || outline_test().is_some();
        let renderer = Self::select(direct_composition(hwnd), cc.gl.is_some(), requested);
        if renderer.opaque {
            glass_diagnostic(&format!(
                "透明表面兼容模式：{vendor} {device} {backend:?}，首帧将按轮廓裁剪"
            ));
        }
        (renderer, backend)
    }
    fn layering(self, backend: Option<Backend>, disabled: bool) -> Layering {
        match (self.direct || disabled, backend) {
            (true, _) => Layering::Unavailable,
            (false, Some(Backend::Dx12)) => Layering::Starting(None),
            _ => Layering::Pending,
        }
    }
}
fn direct_composition(hwnd: HWND) -> bool {
    #[cfg(feature = "sdk-material")]
    {
        eframe::egui_wgpu::winit::direct_composition_active(hwnd.0 as isize)
    }
    #[cfg(not(feature = "sdk-material"))]
    {
        let _ = hwnd;
        false
    }
}
impl Window {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Option<Self> {
        let RawWindowHandle::Win32(raw) = cc.window_handle().ok()?.as_raw() else {
            return None;
        };
        let hwnd = HWND(raw.hwnd.get() as *mut _);
        let hooks = Hooks::attach(hwnd, &cc.egui_ctx);
        let (renderer, backend) = Renderer::detect(cc, hwnd);
        let crop = Crop {
            gl: cc.gl.clone(),
            supported: renderer.gl_crop,
            ..Default::default()
        };
        watch_drag(hwnd, cc.egui_ctx.clone(), Arc::clone(&crop.drag_wake));
        let disabled = std::env::var("DAOZAI_LAYERED").is_ok_and(|s| s.trim() == "0");
        if renderer.opaque && disabled {
            glass_diagnostic("分层读取已关闭，改用窗口轮廓。");
        }
        Some(Self {
            hwnd,
            hooks,
            crop,
            layering: renderer.layering(backend, disabled),
            opaque_surface: renderer.opaque,
            region: crop_window::INVALID_REGION,
            expanded: false,
            glass: None,
            browser_state: Default::default(),
            capture_exclusion: Default::default(),
            drag_capture: Default::default(),
            frost: Default::default(),
            outline: Default::default(),
        })
    }
    pub fn page_scroll_cancelled(&self) -> bool {
        self.hooks.wheel.is_some()
            && PAGE_WHEEL_TARGET
                .get()
                .is_none_or(|(owner, _)| owner != self.hwnd)
    }
    pub fn set_page_scroll_area(&mut self, area: Option<egui::Rect>, ppp: f32) {
        let screen = area.and_then(|r| self.screen_rect(r, ppp));
        self.hooks.scroll(self.hwnd, screen);
    }
    pub fn holding_through_strip(&self) -> bool {
        if unsafe { GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) } & (WS_EX_TRANSPARENT.0 as isize)
            == 0
        {
            return false;
        }
        [VK_MBUTTON, VK_LBUTTON, VK_RBUTTON]
            .into_iter()
            .any(|key| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0)
    }
    #[cfg(feature = "sdk-material")]
    pub fn material_window(&self) -> Option<HWND> {
        direct_composition(self.hwnd).then_some(self.hwnd)
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        self.hooks.detach(self.hwnd);
    }
}

pub(super) fn capture_members(windows: [Option<HWND>; 4]) -> capture::Targets {
    let names = [
        "Jino的小岛主窗口",
        "Jino的小岛分层显示窗口",
        crop_window::BRIDGE_LABEL,
        backplate::LABEL,
    ];
    std::array::from_fn(|i| {
        windows[i].map(|hwnd| capture::Target {
            hwnd,
            name: names[i],
        })
    })
}
impl Window {
    pub(super) fn capture_targets(&self) -> capture::Targets {
        let layer = if let Layering::Active(overlay) = &self.layering {
            Some(overlay.display())
        } else {
            None
        };
        capture_members([
            Some(self.hwnd),
            layer,
            self.crop
                .bridge
                .as_ref()
                .map(crate::layered::Layered::display),
            self.frost.hwnd(),
        ])
    }
    pub(super) fn apply_capture_to_new_window(&mut self, hwnd: HWND, name: &'static str) {
        let pending = capture::Target { hwnd, name };
        let group = self.capture_targets();
        self.capture_exclusion.add(pending, group);
    }
    #[cfg(feature = "sdk-material")]
    pub fn material_omissions(&self) -> [Option<HWND>; 4] {
        self.capture_targets()
            .map(|member| member.map(|entry| entry.hwnd))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stopping_an_old_subscription_preserves_the_new_window_target() {
        let old = HWND(22 as *mut _);
        let new = HWND(23 as *mut _);
        let expected = Some((new, RECT::default()));
        PAGE_WHEEL_TARGET.set(expected);
        let mut hooks = Hooks::default();
        hooks.stop_wheel(old);
        assert_eq!(PAGE_WHEEL_TARGET.get(), expected);
        hooks.stop_wheel(new);
        assert!(PAGE_WHEEL_TARGET.get().is_none());
    }
    #[test]
    fn compositor_paths_do_not_crop_an_opaque_or_direct_surface() {
        for gl in [true, false] {
            for clip in [true, false] {
                for direct in [true, false] {
                    let r = Renderer::select(direct, gl, clip);
                    assert_eq!(r.gl_crop, gl && !clip && !direct);
                    assert_eq!(r.opaque, clip && !direct);
                    assert!(matches!(r.layering(None, true), Layering::Unavailable));
                    assert_eq!(
                        matches!(
                            r.layering(Some(Backend::Dx12), false),
                            Layering::Starting(_)
                        ),
                        !direct
                    );
                    assert_eq!(
                        matches!(r.layering(Some(Backend::Gl), false), Layering::Pending),
                        !direct
                    );
                }
            }
        }
    }
    #[test]
    fn optional_capture_members_keep_their_roles_and_targets() {
        let handles = [
            HWND(1 as *mut _),
            HWND(2 as *mut _),
            HWND(3 as *mut _),
            HWND(4 as *mut _),
        ];
        for mask in 0..16 {
            let group = handles.map(Some);
            let expected = std::array::from_fn(|i| group[i].filter(|_| mask & (1 << i) != 0));
            let result = capture_members(expected);
            assert_eq!(
                result.map(|entry| entry.map(|target| target.hwnd)),
                expected
            );
            assert!(result
                .into_iter()
                .flatten()
                .all(|target| !target.name.is_empty()));
        }
    }
}
