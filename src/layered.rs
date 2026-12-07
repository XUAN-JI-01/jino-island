//! One passive layered window carries the premultiplied frame while the owner receives input.
mod dib;
mod pixels;
pub use pixels::{
    apply_mask, coverage_mask, has_real_alpha, image_hash, readback_delay, readback_region,
    AMBIENT_READBACK,
};

use dib::Dib;
#[cfg(test)]
use eframe::egui::Rect;
use eframe::egui_wgpu::capture::ReadbackRegion;
use windows::{
    core::Result,
    Win32::{
        Foundation::{COLORREF, HWND, POINT, RECT},
        Graphics::Gdi::*,
        UI::WindowsAndMessaging::*,
    },
};
const OWNER_ALPHA: u8 = 1;

unsafe fn next_visible(hwnd: HWND) -> Option<HWND> {
    let mut below = GetWindow(hwnd, GW_HWNDNEXT).ok();
    while let Some(candidate) = below {
        if IsWindowVisible(candidate).as_bool() {
            break;
        }
        below = GetWindow(candidate, GW_HWNDNEXT).ok();
    }
    below
}
fn visible(window: HWND) -> bool {
    unsafe {
        IsWindowVisible(window).as_bool()
            && GetWindowRgnBox(window, &mut RECT::default()) != NULLREGION
    }
}
fn rect(window: HWND) -> Result<RECT> {
    let mut r = RECT::default();
    unsafe {
        GetWindowRect(window, &mut r)?;
    }
    Ok(r)
}
fn style_owner(owner: HWND, first: bool) -> Result<()> {
    unsafe {
        let current = GetWindowLongPtrW(owner, GWL_EXSTYLE);
        let layered = current | WS_EX_LAYERED.0 as isize;
        if current != layered {
            SetWindowLongPtrW(owner, GWL_EXSTYLE, layered);
        }
        if first || current != layered {
            SetLayeredWindowAttributes(owner, COLORREF(0), OWNER_ALPHA, LWA_ALPHA)?;
        }
    }
    Ok(())
}
#[derive(Clone, Copy)]
struct Payload {
    width: i32,
    height: i32,
    offset: [i32; 2],
    dest: POINT,
}
impl Payload {
    fn for_rect(owner: RECT, [w, h]: [usize; 2], area: Option<ReadbackRegion>) -> Option<Self> {
        let width = i32::try_from(w).ok()?;
        let height = i32::try_from(h).ok()?;
        if width <= 0 || height <= 0 {
            return None;
        }
        let surface = [
            owner.right.checked_sub(owner.left)?.try_into().ok()?,
            owner.bottom.checked_sub(owner.top)?.try_into().ok()?,
        ];
        let dimensions = [width as u32, height as u32];
        let origin = match area {
            Some(a)
                if a.surface == surface
                    && a.size == dimensions
                    && a.origin[0].checked_add(a.size[0])? <= surface[0]
                    && a.origin[1].checked_add(a.size[1])? <= surface[1] =>
            {
                a.origin
            }
            None if surface == dimensions => [0, 0],
            _ => return None,
        };
        let offset = origin.map(|v| v as i32);
        let dest = POINT {
            x: owner.left.checked_add(offset[0])?,
            y: owner.top.checked_add(offset[1])?,
        };
        Some(Self {
            width,
            height,
            offset,
            dest,
        })
    }
}
#[derive(Clone, Copy, Eq, PartialEq)]
enum Contents {
    Original(u64),
    Masked,
}

pub struct Layered {
    display: HWND,
    surface: Option<Dib>,
    origin: [i32; 2],
    fingerprint: Option<Contents>,
    clip: Option<RECT>,
}
impl Layered {
    pub fn new() -> Result<Self> {
        let display = crate::composition::window::create(
            windows::core::w!("DaozaiLayeredDisplay"),
            WS_EX_LAYERED,
        )?;
        Ok(Self {
            display,
            surface: None,
            origin: [0, 0],
            fingerprint: None,
            clip: None,
        })
    }
    pub(crate) fn display(&self) -> HWND {
        self.display
    }
    pub(crate) fn clip_to_screen(&mut self, target: Option<RECT>) {
        let local = match target {
            None => None,
            Some(mut r) => {
                let Ok(display) = rect(self.display) else {
                    return;
                };
                r.left -= display.left;
                r.right -= display.left;
                r.top -= display.top;
                r.bottom -= display.top;
                Some(r)
            }
        };
        if self.clip == local {
            return;
        }
        unsafe {
            let handle = local
                .map(|r| CreateRectRgn(r.left, r.top, r.right, r.bottom))
                .unwrap_or_default();
            if local.is_some() && handle.is_invalid() {
                return;
            }
            if SetWindowRgn(self.display, handle, true) != 0 {
                self.clip = local;
            } else if !handle.is_invalid() {
                let _ = DeleteObject(handle);
            }
        }
    }
    pub fn present(&mut self, owner: HWND, size: [usize; 2], rgba: &[u8]) -> Result<bool> {
        self.transfer(owner, size, rgba, None, None, false)
    }
    pub(crate) fn cover(&mut self, owner: HWND, size: [usize; 2], rgba: &[u8]) -> Result<bool> {
        self.transfer(owner, size, rgba, None, None, true)
    }
    pub(crate) fn present_readback(
        &mut self,
        owner: HWND,
        size: [usize; 2],
        rgba: &[u8],
        area: Option<ReadbackRegion>,
        mask: Option<&[u8]>,
    ) -> Result<bool> {
        self.transfer(owner, size, rgba, area, mask, false)
    }
    #[cfg(test)]
    pub(crate) fn test_display_bytes(&self) -> &[u8] {
        self.surface.as_ref().expect("a committed DIB").test_bytes()
    }
    fn transfer(
        &mut self,
        owner: HWND,
        size: [usize; 2],
        rgba: &[u8],
        area: Option<ReadbackRegion>,
        mask: Option<&[u8]>,
        cover: bool,
    ) -> Result<bool> {
        if pixels::bytes(size) != Some(rgba.len())
            || mask.is_some_and(|alpha| alpha.len() != rgba.len() / 4)
        {
            return Ok(false);
        }
        let Some(frame) = Payload::for_rect(rect(owner)?, size, area) else {
            return Ok(false);
        };
        let extent = [frame.width, frame.height];
        let reusable = self.surface.as_ref().is_some_and(|dib| dib.fits(extent));
        let same_place = reusable && self.origin == frame.offset;
        let contents = mask.map_or_else(
            || Contents::Original(image_hash(size, rgba)),
            |_| Contents::Masked,
        );
        if mask.is_none() && same_place && self.fingerprint == Some(contents) {
            return Ok(false);
        }
        if !reusable {
            self.surface = None;
            self.surface = Some(Dib::allocate(extent)?);
        }
        let first = self.fingerprint.is_none();
        let can_compare = mask.is_some() && same_place && self.fingerprint == Some(contents);
        let upload = self.surface.as_mut().expect("sized bitmap").upload(
            self.display,
            frame.dest,
            rgba,
            mask,
            can_compare,
        );
        match upload {
            Ok(false) => return Ok(false),
            Ok(true) => self.fingerprint = None,
            Err(error) => {
                // The DIB may already hold the new bytes. A retry must still publish them.
                self.fingerprint = None;
                return Err(error);
            }
        }
        if cover || (first && visible(owner)) {
            self.place(frame.dest)?;
        }
        style_owner(owner, first)?;
        self.fingerprint = Some(contents);
        self.origin = frame.offset;
        if !cover {
            self.sync(owner, false);
        }
        Ok(true)
    }
    fn place(&self, p: POINT) -> Result<()> {
        unsafe {
            SetWindowPos(
                self.display,
                HWND_TOPMOST,
                p.x,
                p.y,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_SHOWWINDOW,
            )
        }
    }
    pub(crate) fn keep_frame_position_after_widening(&mut self, shift: i32) {
        self.origin[0] = self.origin[0].saturating_sub(shift);
    }
    pub fn sync(&mut self, owner: HWND, raise: bool) {
        if self.fingerprint.is_none() {
            return;
        }
        let _ = style_owner(owner, false);
        let shown = unsafe { IsWindowVisible(self.display).as_bool() };
        if !visible(owner) {
            if shown {
                unsafe {
                    let _ = ShowWindow(self.display, SW_HIDE);
                }
            }
            return;
        }
        let (Ok(anchor), Ok(here)) = (rect(owner), rect(self.display)) else {
            return;
        };
        let dest = POINT {
            x: anchor.left.saturating_add(self.origin[0]),
            y: anchor.top.saturating_add(self.origin[1]),
        };
        if raise || !shown || dest.x != here.left || dest.y != here.top {
            let _ = self.place(dest);
        }
        unsafe {
            if next_visible(self.display) != Some(owner) {
                let _ = SetWindowPos(
                    owner,
                    self.display,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOMOVE,
                );
            }
        }
    }
    pub fn detach(&mut self, owner: HWND) {
        unsafe {
            let ex = GetWindowLongPtrW(owner, GWL_EXSTYLE);
            let ordinary = ex & !(WS_EX_LAYERED.0 as isize);
            if ex != ordinary {
                SetWindowLongPtrW(owner, GWL_EXSTYLE, ordinary);
            }
            let _ = ShowWindow(self.display, SW_HIDE);
        }
        self.fingerprint = None;
    }
    pub(crate) fn discard_detached_pixels(&mut self) {
        if self.fingerprint.is_none() {
            self.surface = None;
        }
    }
}
impl Drop for Layered {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.display);
        }
    }
}

#[cfg(test)]
mod hidden_tests {
    use super::*;
    #[test]
    fn inactive_window_never_acquires_a_dib_and_detaching_releases_dc_bitmap() {
        let mut layer = Layered::new().unwrap();
        assert!(!unsafe { IsWindowVisible(layer.display).as_bool() });
        assert!(layer.surface.is_none());
        layer.surface = Some(Dib::allocate([460, 300]).unwrap());
        layer.discard_detached_pixels();
        assert!(layer.surface.is_none());
        assert!(!unsafe { IsWindowVisible(layer.display).as_bool() });
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readback_region_covers_scaled_pixels_and_reuses_the_grid() {
        let bounds = |x| {
            Rect::from_min_max(
                eframe::egui::pos2(x, -5.0),
                eframe::egui::pos2(920.0, 218.0),
            )
        };
        let region = readback_region([1900, 628], bounds(240.0), 1.25).unwrap();
        assert_eq!(region.origin, [256, 0]);
        assert_eq!(region.size, [896, 384]);
        let next = readback_region([1900, 628], bounds(247.0), 1.25).unwrap();
        assert_eq!(next.origin, region.origin);
        assert_eq!(next.size, region.size);
        assert!(readback_region([300, 150], bounds(-3.0), 1.25).is_none());
    }

    #[test]
    fn ambient_animation_readback_is_paced_but_input_stays_full_rate() {
        use std::time::{Duration, Instant};
        let now = Instant::now();
        let media = Duration::from_millis(33);
        assert_eq!(
            readback_delay(None, now, false, media),
            None,
            "第一次读回不等待"
        );
        assert_eq!(
            readback_delay(Some(now), now + Duration::from_millis(10), false, media),
            Some(Duration::from_millis(23)),
            "动画期间未到间隔时延后"
        );
        assert_eq!(
            readback_delay(Some(now), now + AMBIENT_READBACK, false, media),
            None,
            "到间隔立即读回"
        );
        assert_eq!(
            readback_delay(
                Some(now),
                now + Duration::from_millis(1),
                true,
                Duration::from_millis(100)
            ),
            None,
            "有输入时保持满帧"
        );
        assert_eq!(
            readback_delay(
                Some(now),
                now + Duration::from_millis(1),
                false,
                Duration::from_millis(16)
            ),
            Some(Duration::from_millis(32)),
            "界面要 60 帧时读回仍不超过约 30 次/秒"
        );
        // 每 16.7ms 来一帧（截图事件会不断触发新帧），持续 1 秒：读回次数跟着界面自己的节奏走。
        let count = |pace: Duration| {
            let (mut last, mut count) = (None, 0);
            for frame in 0..60u64 {
                let t = now + Duration::from_micros(frame * 16_667);
                if readback_delay(last, t, false, pace).is_none() {
                    last = Some(t);
                    count += 1;
                }
            }
            count
        };
        assert!(
            (28..=31).contains(&count(media)),
            "歌词等媒体动画约 30 次/秒，实际 {}",
            count(media)
        );
        assert!(
            (9..=11).contains(&count(Duration::from_millis(100))),
            "宠物睡眠只需约 10 次/秒，实际 {}",
            count(Duration::from_millis(100))
        );
        assert!(
            (19..=21).contains(&count(Duration::from_millis(50))),
            "宠物表情约 20 次/秒，实际 {}",
            count(Duration::from_millis(50))
        );
    }

    /// 兼容渲染每次读回都会发截图命令、收到截图事件：这两步本身不能再触发重绘（vendor/egui 的修改），
    /// 否则 egui「每个立即请求画两帧」的规则会把只需 10～20 帧的宠物动画带到 60 帧。
    #[test]
    fn screenshot_plumbing_does_not_request_extra_frames() {
        use eframe::egui;
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()))
        });
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        assert!(
            !ctx.has_requested_repaint(),
            "截图命令拍的是本帧，不应再请求重绘"
        );
        let image = std::sync::Arc::new(egui::ColorImage::new([1, 1], egui::Color32::BLACK));
        let shot = egui::RawInput {
            events: vec![egui::Event::Screenshot {
                viewport_id: egui::ViewportId::ROOT,
                user_data: Default::default(),
                image,
            }],
            ..Default::default()
        };
        let _ = ctx.run(shot, |_| {});
        assert!(
            !ctx.has_requested_repaint(),
            "截图事件不是用户输入，不应再多画两帧"
        );
        let click = egui::RawInput {
            events: vec![egui::Event::PointerMoved(egui::pos2(1.0, 1.0))],
            ..Default::default()
        };
        let _ = ctx.run(click, |_| {});
        assert!(ctx.has_requested_repaint(), "真正的输入照常立即重绘");
    }

    #[test]
    fn opaque_readback_is_not_trusted_for_layering() {
        let opaque = [0u8, 0, 0, 255].repeat(16);
        assert!(
            !has_real_alpha([4, 4], &opaque),
            "读不到 alpha 时不能切到分层窗口"
        );
        let mut clear = opaque.clone();
        clear[3] = 0;
        assert!(has_real_alpha([4, 4], &clear));
        assert!(!has_real_alpha([4, 4], &clear[..32]), "尺寸不符视为无效");
    }

    #[test]
    fn coverage_mask_gives_fractional_edges() {
        // x 1.5..3.5、y 0..2 的矩形：左右边缘各盖住半个像素，中间整格。
        let rect = vec![(1.5, 0.0), (3.5, 0.0), (3.5, 2.0), (1.5, 2.0)];
        let mask = coverage_mask([5, 2], &[rect]);
        assert_eq!(&mask[..5], &[0, 128, 255, 128, 0]);
        assert_eq!(&mask[..5], &mask[5..]);
        // 上下边缘落在像素中间时同样只盖一半。
        let half = coverage_mask(
            [1, 2],
            &[vec![(0.0, 0.5), (1.0, 0.5), (1.0, 2.0), (0.0, 2.0)]],
        );
        assert_eq!(half, vec![128, 255]);
    }

    #[test]
    fn coverage_mask_smooths_curves_and_unions_shapes() {
        // 圆：内部全满、外部全空，边缘一圈是过渡值（这正是轮廓裁剪做不到的）。
        let circle: Vec<(f32, f32)> = (0..64)
            .map(|i| {
                let a = i as f32 / 64.0 * std::f32::consts::TAU;
                (10.0 + 7.0 * a.cos(), 10.0 + 7.0 * a.sin())
            })
            .collect();
        let mask = coverage_mask([20, 20], &[circle]);
        assert_eq!(mask[10 * 20 + 10], 255);
        assert_eq!(mask[0], 0);
        let soft = mask.iter().filter(|&&a| a > 0 && a < 255).count();
        assert!(soft >= 30, "圆周应有一圈抗锯齿过渡像素，实际 {soft}");
        // 两块方向相反、互相重叠的轮廓取并集，重叠处不能被抵消成空洞。
        let a = vec![(0.0, 0.0), (6.0, 0.0), (6.0, 4.0), (0.0, 4.0)];
        let b = vec![(4.0, 0.0), (4.0, 4.0), (10.0, 4.0), (10.0, 0.0)];
        let both = coverage_mask([10, 4], &[a, b]);
        assert!(both.iter().all(|&v| v == 255), "并集应整块覆盖：{both:?}");
        // 轮廓超出画布时安全截断。
        let out = coverage_mask(
            [4, 4],
            &[vec![(-5.0, -5.0), (9.0, -5.0), (9.0, 9.0), (-5.0, 9.0)]],
        );
        assert!(out.iter().all(|&v| v == 255));
        assert!(coverage_mask([4, 4], &[]).iter().all(|&v| v == 0));
    }

    #[test]
    fn mask_keeps_premultiplied_colors_valid() {
        let rgba = [200u8, 100, 50, 255, 255, 255, 255, 255, 30, 30, 30, 255];
        let mut out = Vec::new();
        apply_mask(&rgba, &[255, 128, 0], &mut out);
        assert_eq!(out, vec![200, 100, 50, 255, 128, 128, 128, 128, 0, 0, 0, 0]);
    }

    #[test]
    fn hash_changes_with_content_and_size() {
        let a = [1u8, 2, 3, 4].repeat(6);
        let mut b = a.clone();
        b[23] = 5;
        assert_ne!(image_hash([3, 2], &a), image_hash([3, 2], &b));
        assert_ne!(image_hash([3, 2], &a), image_hash([2, 3], &a));
        assert_eq!(image_hash([3, 2], &a), image_hash([3, 2], &a));
    }

    /// 兼容渲染每帧都会走这里：连续提交几千帧不同画面，进程内存和 GDI 对象都不能随帧数增长。
    #[test]
    fn presenting_many_frames_does_not_leak() {
        unsafe {
            use windows::Win32::System::Threading::{
                GetCurrentProcess, GetGuiResources, GR_GDIOBJECTS, GR_USEROBJECTS,
            };
            let (w, h) = (960usize, 285usize);
            let owner = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                windows::core::w!("BUTTON"),
                windows::core::w!(""),
                WS_POPUP | WS_VISIBLE,
                -10000,
                -10000,
                w as i32,
                h as i32,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let mut layered = Layered::new().unwrap();
            let mut frame = vec![0u8; w * h * 4];
            let mut present = |n: u32, layered: &mut Layered| {
                for i in 0..n {
                    frame[(i as usize * 4) % (w * h * 4)] = (i % 251) as u8;
                    frame[3] = (i % 200) as u8;
                    assert!(
                        layered.present(owner, [w, h], &frame).unwrap(),
                        "每帧画面不同，必须真正提交"
                    );
                }
            };
            // Windows can allocate its compositor resources after the first few
            // hundred submissions. Compare successive steady-state intervals.
            present(3300, &mut layered);
            let gdi = |kind| GetGuiResources(GetCurrentProcess(), kind);
            let (mem0, gdi0, user0) = (
                crate::resources::snapshot().unwrap().private_bytes,
                gdi(GR_GDIOBJECTS),
                gdi(GR_USEROBJECTS),
            );
            for batch in 1..=3 {
                present(3000, &mut layered);
                let (mem1, gdi1, user1) = (
                    crate::resources::snapshot().unwrap().private_bytes,
                    gdi(GR_GDIOBJECTS),
                    gdi(GR_USEROBJECTS),
                );
                eprintln!("第 {batch} 组 3000 帧：私有内存 {:+.1} MB，GDI {gdi0}→{gdi1}，USER {user0}→{user1}", (mem1 as f64 - mem0 as f64) / 1048576.0);
                assert!(
                    mem1 < mem0 + 8 * 1024 * 1024,
                    "连续提交后私有内存增长超过 8MB"
                );
                assert!(
                    gdi1 <= gdi0 + 2 && user1 <= user0 + 2,
                    "GDI/USER 对象随帧数增长"
                );
            }
            drop(layered);
            let _ = DestroyWindow(owner);
        }
    }

    #[test]
    fn display_window_follows_owner_and_owner_stays_clickable() {
        unsafe {
            // 用 BUTTON：STATIC 自己就返回 HTTRANSPARENT，测不出命中。
            let owner = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                windows::core::w!("BUTTON"),
                windows::core::w!(""),
                WS_POPUP | WS_VISIBLE,
                -10000,
                -10000,
                4,
                2,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let mut layered = Layered::new().unwrap();
            let mut px = vec![0u8; 32];
            px[4..8].copy_from_slice(&[64, 64, 64, 128]);
            px[8..12].copy_from_slice(&[255, 255, 255, 255]);
            assert!(layered.present(owner, [4, 2], &px).unwrap());
            let mut alpha = 0u8;
            GetLayeredWindowAttributes(owner, None, Some(&mut alpha), None).unwrap();
            assert_eq!(
                alpha, OWNER_ALPHA,
                "Jino的小岛窗口几乎不可见，但不能是 0（否则点不到）"
            );
            assert!(IsWindowVisible(layered.display()).as_bool());
            assert_eq!(
                next_visible(layered.display()),
                Some(owner),
                "Jino的小岛窗口紧贴在显示窗口下面"
            );
            assert!(
                !layered.present(owner, [4, 2], &px).unwrap(),
                "同一画面不重复提交"
            );
            assert!(
                !layered.present(owner, [8, 1], &[0u8; 32]).unwrap(),
                "尺寸与窗口不符时跳过"
            );
            SetWindowPos(
                owner,
                None,
                -9000,
                -9000,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
            .unwrap();
            layered.sync(owner, false);
            let mut d = RECT::default();
            GetWindowRect(layered.display(), &mut d).unwrap();
            assert_eq!((d.left, d.top), (-9000, -9000), "窗口移动后显示窗口跟随");
            SetWindowPos(
                owner,
                None,
                -9002,
                -9000,
                8,
                2,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
            .unwrap();
            layered.keep_frame_position_after_widening(-2);
            layered.sync(owner, false);
            GetWindowRect(layered.display(), &mut d).unwrap();
            assert_eq!(d.left, -9000, "加宽画布时旧画面留在原位");
            assert!(layered.present(owner, [8, 2], &[0; 64]).unwrap());
            GetWindowRect(layered.display(), &mut d).unwrap();
            assert_eq!(d.left, -9002, "新一帧改用新的画布坐标");
            SetWindowPos(
                owner,
                None,
                -9000,
                -9000,
                4,
                2,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
            .unwrap();
            // 全屏隐藏保留主窗口的事件循环，仅清空它的窗口区域。
            assert_ne!(SetWindowRgn(owner, CreateRectRgn(0, 0, 0, 0), true), 0);
            assert!(IsWindowVisible(owner).as_bool());
            layered.sync(owner, false);
            assert!(
                !IsWindowVisible(layered.display()).as_bool(),
                "进入全屏后显示层仍然可见"
            );
            px[4] = 32;
            assert!(layered.present(owner, [4, 2], &px).unwrap());
            assert!(
                !IsWindowVisible(layered.display()).as_bool(),
                "迟到的读回帧重新显示了Jino的小岛"
            );
            assert_ne!(SetWindowRgn(owner, CreateRectRgn(0, 0, 4, 1), true), 0);
            layered.sync(owner, false);
            assert!(
                IsWindowVisible(layered.display()).as_bool(),
                "恢复为细线时也应立即显示"
            );
            let _ = ShowWindow(owner, SW_HIDE);
            layered.sync(owner, false);
            assert!(
                !IsWindowVisible(layered.display()).as_bool(),
                "Jino的小岛窗口隐藏时显示窗口一起隐藏"
            );
            layered.detach(owner);
            assert!(GetWindowLongPtrW(owner, GWL_EXSTYLE) & WS_EX_LAYERED.0 as isize == 0);
            let _ = DestroyWindow(owner);
        }
    }
}
