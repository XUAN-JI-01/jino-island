//! Native frosted backplate, clipped to the capsule and positioned beneath its input window.
pub(crate) mod window;
use crate::app::BlurPiece;
use windows::core::{Interface, Result};
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::System::DispatcherQueueController;
use windows::Win32::Foundation::{BOOL, HWND, RECT};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, DeleteObject, SetWindowRgn, HRGN, RGN_OR,
};
use windows::Win32::System::WinRT::{
    Composition::ICompositorDesktopInterop, CreateDispatcherQueueController,
    DispatcherQueueOptions, RoInitialize, RoUninitialize, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT,
    RO_INIT_SINGLETHREADED,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::{
    CompositionBrush, CompositionRoundedRectangleGeometry, Compositor, ContainerVisual,
    Desktop::DesktopWindowTarget, SpriteVisual, VisualCollection,
};

const CLIP_GRID: i32 = 8;
type Clip = (i32, i32, i32, i32);

fn create_backdrop_window() -> Result<HWND> {
    window::create(
        windows::core::w!("DaozaiGlassBackdrop"),
        WINDOW_EX_STYLE(0x0020_0000),
    )
}
fn enable_host_backdrop(hwnd: HWND) -> Result<()> {
    let enable = BOOL(1);
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_HOSTBACKDROPBRUSH,
            (&raw const enable).cast(),
            std::mem::size_of_val(&enable) as u32,
        )
    }
}
fn grid(pieces: &[BlurPiece], out: &mut Vec<Clip>) {
    out.clear();
    for p in pieces {
        let [left, top, right, bottom] = [p.x, p.y, p.x + p.w, p.y + p.h];
        if !(p.w > 0. && p.h > 0.) || ![left, top, right, bottom].into_iter().all(f32::is_finite) {
            continue;
        }
        let floor = |v: f32| ((v / CLIP_GRID as f32).floor() * CLIP_GRID as f32) as i32;
        let ceil = |v: f32| ((v / CLIP_GRID as f32).ceil() * CLIP_GRID as f32) as i32;
        out.push((floor(left), floor(top), ceil(right), ceil(bottom)));
    }
    out.sort_unstable();
    out.dedup();
}
struct Region(HRGN);
impl Drop for Region {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.0);
        }
    }
}
fn set_grid(hwnd: HWND, rects: &[Clip]) -> bool {
    unsafe {
        let region = Region(CreateRectRgn(0, 0, 0, 0));
        if region.0.is_invalid() {
            return false;
        }
        for &(a, b, c, d) in rects {
            let part = Region(CreateRectRgn(a, b, c, d));
            if part.0.is_invalid() || CombineRgn(region.0, region.0, part.0, RGN_OR).0 == 0 {
                return false;
            }
        }
        if SetWindowRgn(hwnd, region.0, false) == 0 {
            return false;
        }
        std::mem::forget(region); // Ownership transfers to USER32 only on success.
        true
    }
}
fn sync_grid(
    hwnd: HWND,
    pieces: &[BlurPiece],
    cached: &mut Option<Vec<Clip>>,
    scratch: &mut Vec<Clip>,
) -> bool {
    grid(pieces, scratch);
    if cached.as_deref() == Some(scratch.as_slice()) {
        return false;
    }
    if !set_grid(hwnd, scratch) {
        return false;
    }
    std::mem::swap(cached.get_or_insert_with(Vec::new), scratch);
    true
}
#[cfg(test)]
fn clip_to_pieces(hwnd: HWND, pieces: &[BlurPiece], applied: &mut Option<Vec<Clip>>) -> bool {
    sync_grid(hwnd, pieces, applied, &mut Vec::new())
}

struct Apartment(bool);
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { RoUninitialize() }
        }
    }
}
struct Tile {
    visual: SpriteVisual,
    round: CompositionRoundedRectangleGeometry,
}
impl Tile {
    fn attach(
        compositor: &Compositor,
        brush: &CompositionBrush,
        group: &VisualCollection,
    ) -> Result<Self> {
        let round = compositor.CreateRoundedRectangleGeometry()?;
        let clip = compositor.CreateGeometricClipWithGeometry(&round)?;
        let visual = compositor.CreateSpriteVisual()?;
        visual.SetBrush(brush)?;
        visual.SetClip(&clip)?;
        group.InsertAtTop(&visual)?;
        Ok(Self { visual, round })
    }
    fn arrange(&self, p: &BlurPiece) -> Result<()> {
        let dimensions = Vector2 { X: p.w, Y: p.h };
        self.round.SetCornerRadius(Vector2 {
            X: p.radius,
            Y: p.radius,
        })?;
        self.round.SetSize(dimensions)?;
        self.visual.SetOffset(Vector3 {
            X: p.x,
            Y: p.y,
            Z: 0.,
        })?;
        self.visual.SetSize(dimensions)?;
        self.visual.SetIsVisible(true)
    }
}
pub struct Backdrop {
    hwnd: HWND,
    placement: Option<RECT>,
    visible: bool,
    tiles: Vec<Tile>,
    shown: Vec<BlurPiece>,
    grid: Option<Vec<Clip>>,
    scratch: Vec<Clip>,
    outline: Option<Vec<i32>>,
    retry_clip: bool,
    brush: CompositionBrush,
    group: VisualCollection,
    root: ContainerVisual,
    _target: DesktopWindowTarget,
    compositor: Compositor,
    _queue: Option<DispatcherQueueController>,
    _apartment: Apartment,
}
impl Backdrop {
    pub(crate) fn hwnd(&self) -> HWND {
        self.hwnd
    }
    pub fn new() -> Result<Self> {
        let hwnd = create_backdrop_window()?;
        let assembled = Self::attach(hwnd);
        if assembled.is_err() {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
        assembled
    }
    fn attach(hwnd: HWND) -> Result<Self> {
        enable_host_backdrop(hwnd)?;
        let apartment = Apartment(unsafe { RoInitialize(RO_INIT_SINGLETHREADED) }.is_ok());
        let opts = DispatcherQueueOptions {
            dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        };
        let queue = unsafe { CreateDispatcherQueueController(opts) }.ok();
        let compositor = Compositor::new()?;
        let root = compositor.CreateContainerVisual()?;
        root.SetIsVisible(false)?;
        let native: ICompositorDesktopInterop = compositor.cast()?;
        let target = unsafe { native.CreateDesktopWindowTarget(hwnd, true) }?;
        let group = root.Children()?;
        let brush = compositor.CreateHostBackdropBrush()?.cast()?;
        target.SetRoot(&root)?;
        Ok(Self {
            hwnd,
            placement: None,
            visible: false,
            tiles: Vec::new(),
            shown: Vec::new(),
            grid: None,
            scratch: Vec::new(),
            outline: None,
            retry_clip: true,
            brush,
            group,
            root,
            _target: target,
            compositor,
            _queue: queue,
            _apartment: apartment,
        })
    }
    fn follow(&mut self, owner: HWND) {
        let mut rect = RECT::default();
        unsafe {
            if GetWindowRect(owner, &mut rect).is_err() {
                return;
            }
            if self.placement == Some(rect) && GetWindow(owner, GW_HWNDNEXT).ok() == Some(self.hwnd)
            {
                return;
            }
            if SetWindowPos(
                self.hwnd,
                owner,
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
            .is_ok()
            {
                self.placement = Some(rect);
            }
        }
    }
    fn arrange(&mut self, pieces: &[BlurPiece]) -> Result<()> {
        for (idx, piece) in pieces.iter().enumerate() {
            if idx == self.tiles.len() {
                self.tiles
                    .push(Tile::attach(&self.compositor, &self.brush, &self.group)?);
            }
            if self.shown.get(idx) != Some(piece) {
                self.tiles[idx].arrange(piece)?;
            }
        }
        for tile in self
            .tiles
            .iter()
            .skip(pieces.len())
            .take(self.shown.len().saturating_sub(pieces.len()))
        {
            tile.visual.SetIsVisible(false)?;
        }
        // Rare tall shoulder shapes can create dozens of COM visuals. A small
        // reserve covers ordinary morphs without holding the largest pool forever.
        let keep = pieces.len().saturating_add(6);
        if self.tiles.len() > 2 * keep {
            while self.tiles.len() > keep {
                self.group.Remove(&self.tiles.last().unwrap().visual)?;
                self.tiles.pop();
            }
        }
        self.shown.clear();
        self.shown.extend_from_slice(pieces);
        Ok(())
    }
    pub fn show(
        &mut self,
        island: HWND,
        pieces: &[BlurPiece],
        resident_key: Option<&[i32]>,
    ) -> Result<()> {
        let changed = pieces != self.shown.as_slice();
        if changed {
            self.arrange(pieces)?;
        }
        match resident_key {
            Some(key) if self.outline.as_deref() != Some(key) => {
                if crate::native::apply_outline(self.hwnd, key, false) {
                    let last = self.outline.get_or_insert_with(Vec::new);
                    last.clear();
                    last.extend_from_slice(key);
                    self.grid = None;
                    self.retry_clip = false;
                }
            }
            None if changed || self.outline.is_some() || self.retry_clip => {
                if sync_grid(self.hwnd, pieces, &mut self.grid, &mut self.scratch) {
                    self.outline = None;
                    self.retry_clip = false;
                } else {
                    self.retry_clip = self.grid.as_deref() != Some(self.scratch.as_slice());
                }
            }
            _ => {}
        }
        if !self.visible {
            self.root.SetIsVisible(true)?;
            self.visible = true;
        }
        self.follow(island);
        Ok(())
    }
    pub fn hide(&mut self) {
        if self.visible {
            let _ = self.root.SetIsVisible(false);
            self.visible = false;
        }
        if self.placement.take().is_some() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }
}
impl Drop for Backdrop {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, GetWindowRgn, PtInRegion};

    #[test]
    fn regression_rejected_host_backdrop_is_not_reported_as_working_blur() {
        assert!(
            enable_host_backdrop(HWND::default()).is_err(),
            "DWM 拒绝宿主背景画刷时必须启用透明回退，不能把纯色底板当成模糊成功"
        );
    }

    #[test]
    fn backdrop_initialization_respects_system_support_and_starts_hidden() {
        let hwnd = create_backdrop_window().unwrap();
        let supported = enable_host_backdrop(hwnd).is_ok();
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        match Backdrop::new() {
            Ok(backdrop) => {
                assert!(supported);
                assert!(
                    !unsafe { IsWindowVisible(backdrop.hwnd) }.as_bool(),
                    "模糊块准备好之前不能显示矩形底板"
                );
            }
            Err(error) => assert!(!supported, "支持宿主背景画刷时不应初始化失败：{error}"),
        }
    }

    #[test]
    fn backdrop_only_covers_the_blur_pieces_so_other_apps_stay_clickable() {
        let hwnd = create_backdrop_window().unwrap();
        unsafe {
            let _ = SetWindowPos(hwnd, None, 0, 0, 960, 270, SWP_NOACTIVATE | SWP_NOZORDER);
            let mut applied = None;
            assert!(clip_to_pieces(
                hwnd,
                &[BlurPiece {
                    x: 230.0,
                    y: 0.0,
                    w: 180.0,
                    h: 34.0,
                    radius: 12.0
                }],
                &mut applied
            ));
            let region = CreateRectRgn(0, 0, 0, 0);
            assert_ne!(GetWindowRgn(hwnd, region).0, 0, "底板必须带窗口区域");
            assert!(
                PtInRegion(region, 320, 17).as_bool(),
                "岛体下方仍要显示模糊"
            );
            assert!(
                !PtInRegion(region, 800, 150).as_bool(),
                "画布右侧空白处必须让给下层程序"
            );
            assert!(
                !PtInRegion(region, 320, 200).as_bool(),
                "岛下方空白处必须让给下层程序"
            );
            assert!(clip_to_pieces(hwnd, &[], &mut applied));
            GetWindowRgn(hwnd, region);
            assert!(
                !PtInRegion(region, 320, 17).as_bool(),
                "没有模糊块时不能占任何区域"
            );
            let _ = DeleteObject(region);
            let _ = DestroyWindow(hwnd);
        }
    }

    #[test]
    fn animation_frames_do_not_reset_the_backdrop_region_every_frame() {
        // 展开 / 歌词宽度变化时轮廓每帧只差零点几到一两个像素：大多数帧不应重设窗口区域。
        let hwnd = create_backdrop_window().unwrap();
        let mut applied = None;
        let mut resets = 0;
        for i in 0..60 {
            let w = 180.0 + i as f32 * 0.5;
            if clip_to_pieces(
                hwnd,
                &[BlurPiece {
                    x: 320.0 - w / 2.0,
                    y: 0.0,
                    w,
                    h: 34.0,
                    radius: 12.0,
                }],
                &mut applied,
            ) {
                resets += 1;
            }
        }
        assert!(resets <= 10, "60 帧细微变化重设了 {resets} 次窗口区域");
        let rects = applied.unwrap();
        assert!(
            rects
                .iter()
                .all(|r| r.0 % CLIP_GRID == 0 && r.2 % CLIP_GRID == 0),
            "区域应按网格取整"
        );
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}
