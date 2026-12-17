//! Native desktop window, crop handoff and non-activating input routing.

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use crate::poll_clock::PollClock;
use crate::window_bounds::{preserve_overlap, WindowBounds};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
#[cfg(test)]
use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, SetWindowRgn};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState,VK_LBUTTON,VK_RBUTTON};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

#[path = "native_capture.rs"]
mod capture;
mod outline;
mod placement;
mod crop_window;
mod backplate;
mod access;
mod setup;
mod timings;
use timings::Phase;
pub use timings::WindowUpdateTimings;
mod appearance;
pub(crate) fn prepare_auxiliary_glass(hwnd:HWND) {
    let _=appearance::enable_alpha_composition(hwnd);
}
pub(crate) fn allow_auxiliary_glass()->bool{ appearance::compositor_blur_allowed() }
mod pointer;
mod messages;
pub(crate) use messages::redraw_root as wake_for_action;
mod zorder;
#[cfg(test)]use zorder::top_bar_above;
use messages::{on_page_wheel,subclass,on_foreground,apply_style};
#[cfg(test)]use messages::route_page_wheel;
use pointer::{inside_hit,file_drag_region,DragCapture,PointerWake,collapsed_pill_edge,watch_drag};
use appearance::{compositor_blur_allowed,enable_alpha_composition,glass_diagnostic};
use outline::apply_outline_with_feather;
#[cfg(test)]use outline::{glass_key,glass_region};
#[cfg(test)]mod ownership_tests;

// Stable identifier for replacing/removing this window's own subclass.
const SUBCLASS_ID: usize = 0x4E55_5341;
type LogicalBox = (f32,f32,f32,f32);
type ScreenEdges = (i32,i32,i32,i32);

/// 命中区（物理像素，窗口坐标，left/top/right/bottom）。
static HIT: OnceLock<Mutex<Vec<ScreenEdges>>> = OnceLock::new();
/// 前台窗口切到别的进程时置位，由主线程消费。
static FG_CHANGED: AtomicBool = AtomicBool::new(false);
static DISPLAY_CHANGED: AtomicBool = AtomicBool::new(false);
// 前台事件在安装钩子的 UI 线程上派发。
thread_local! {
    static FG_CONTEXT: std::cell::RefCell<Option<(HWND,eframe::egui::Context)>> = const { std::cell::RefCell::new(None) };
    static STRIP_ORDER_CHANGED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static PAGE_WHEEL_TARGET: std::cell::Cell<Option<(HWND,RECT)>> = const { std::cell::Cell::new(None) };
    static RESIZING_CROP: std::cell::Cell<Option<(HWND,bool)>> = const { std::cell::Cell::new(None) };
}

fn hit() -> &'static Mutex<Vec<(i32, i32, i32, i32)>> {
    HIT.get_or_init(|| Mutex::new(Vec::new()))
}

static CIRCLE_HITS:OnceLock<Mutex<Vec<(i32,i32,i32,i32)>>>=OnceLock::new();
fn circle_hits()->&'static Mutex<Vec<(i32,i32,i32,i32)>>{CIRCLE_HITS.get_or_init(||Mutex::new(Vec::new()))}
pub(crate) fn apply_outline(hwnd:HWND,key:&[i32],redraw:bool)->bool {
    apply_outline_with_feather(hwnd,key,redraw,false,[0,0])
}

/// Some tool windows change their z-order without ever taking the foreground.
/// Subscribe only while a strip is visible and coalesce notifications on the UI thread.
#[derive(Default)]
pub struct StripOrderWatch {
    hook: Option<HWINEVENTHOOK>,
    last_check: PollClock,
}

unsafe extern "system" fn on_strip_order(
    _: HWINEVENTHOOK, event: u32, hwnd: HWND, object: i32, child: i32, _: u32, _: u32,
) {
    if child != 0 || !matches!(event, EVENT_OBJECT_SHOW | EVENT_OBJECT_REORDER) || hwnd.is_invalid() { return; }
    let desktop = hwnd == GetDesktopWindow();
    if !(object == OBJID_WINDOW.0 || desktop && object == OBJID_CLIENT.0)
        || !desktop && GetAncestor(hwnd, GA_ROOT) != hwnd { return; }
    if !STRIP_ORDER_CHANGED.replace(true) {
        messages::redraw_root();
    }
}

impl StripOrderWatch {
    pub fn check_due(&mut self, visible: bool, foreground_changed: bool) -> bool {
        if !visible {
            self.stop();
            return false;
        }
        let entering = self.hook.is_none();
        if entering {
            self.hook = Some(unsafe { SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_REORDER, None,
                Some(on_strip_order), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) });
        }
        let changed = STRIP_ORDER_CHANGED.replace(false);
        if entering || foreground_changed || changed || self.last_check.ready(Duration::from_secs(1)) {
            self.last_check = PollClock::now();
            return true;
        }
        false
    }

    fn stop(&mut self) {
        if let Some(hook) = self.hook.take() {
            if !hook.is_invalid() { unsafe { let _ = UnhookWinEvent(hook); } }
            STRIP_ORDER_CHANGED.set(false);
        }
    }
}

impl Drop for StripOrderWatch {
    fn drop(&mut self) { self.stop(); }
}

fn surface_needs_outline_clip(backend:Option<eframe::wgpu::Backend>,vendor:&str,renderer:&str)->bool{
    use eframe::wgpu::Backend;
    let contains=|s:&str,term:&[u8]|s.as_bytes().windows(term.len()).any(|w|w.eq_ignore_ascii_case(term));
    matches!(backend,Some(Backend::Dx12|Backend::Vulkan)) || contains(renderer,b"radeon") || [vendor,renderer].iter().any(|s| {
        contains(s,b"advanced micro devices") || s.split(|c:char|!c.is_ascii_alphanumeric()).any(|v|v.eq_ignore_ascii_case("amd")||v.eq_ignore_ascii_case("ati"))
    })
}

/// The presentation backend owns the overlay only after it can deliver a valid frame.
#[derive(Default)]
enum Layering {
    #[default]
    Pending,
    Unavailable,
    Starting(Option<Instant>),
    Active(crate::layered::Layered),
}
fn outline_test()->Option<bool>{
    static OVERRIDE:OnceLock<Option<bool>>=OnceLock::new();
    *OVERRIDE.get_or_init(||{
        let text=std::env::var("DAOZAI_OUTLINE_TEST").ok()?;
        let mode=text.trim();
        if mode.eq_ignore_ascii_case("alpha"){Some(false)}
        else if mode.eq_ignore_ascii_case("opaque"){Some(true)}
        else{None}
    })
}

#[derive(Default)]
struct Front {
    ready: bool,
    used: Option<Instant>,
    pixels: Vec<u8>,
}

#[derive(Default)]
struct Crop {
    // Coordinates are relative to the uncropped canvas.
    full: Option<RECT>,
    applied: Option<RECT>,
    managed_surface: bool,
    wide_placement: Option<(f32,f32)>,
    canvas_changed: bool,
    requested: Option<(eframe::egui::Rect,bool)>,
    plan: WindowBounds,
    supported: bool,
    drag_wake: Arc<Mutex<PointerWake>>,
    // Only the OpenGL crop handoff allocates a front image.
    front: Front,
    gl: Option<Arc<eframe::glow::Context>>,
    bridge: Option<crate::layered::Layered>,
    bridge_visible: bool,
    region_work: Vec<i32>,
}

impl Crop {
    fn discard_idle_pixels(&mut self, now: Instant) {
        // Keep both buffers through a burst of resizes, including the frame still on screen.
        if self.bridge_visible || !self.front.used.is_some_and(|at| now.duration_since(at) >= Duration::from_secs(3)) {
            return;
        }
        self.front.used = None;
        self.front.pixels = Vec::new();
        if let Some(layer) = &mut self.bridge {
            layer.discard_detached_pixels();
        }
    }
}

pub struct Window {
    hwnd: HWND,
    hooks: setup::Hooks,
    expanded: bool,
    browser_state: (Option<bool>,PollClock),
    drag_capture: DragCapture,
    // Track the actual capture and composition resources of this owner separately
    // from the logical canvas; a failed crop must never invalidate user privacy.
    capture_exclusion: capture::Exclusion,
    crop: Crop,
    frost: backplate::Frost,
    layering: Layering,
    opaque_surface: bool,
    region: ScreenEdges,
    glass: Option<Vec<i32>>,
    outline: ShapeAlpha,
}

/// 按岛体轮廓补出来的 alpha：轮廓每帧随 `update` 更新，蒙版只在轮廓或画面尺寸变化时重算。
#[derive(Default)]
struct ShapeAlpha {
    /// 读回的画面确实没有透明通道，正在用轮廓补 alpha。
    active: bool,
    key: Vec<i32>,
    probe: Vec<i32>,
    polygons: Vec<Vec<(f32,f32)>>,
    mask: Option<([usize;2],Vec<u8>)>,
}

impl ShapeAlpha {
    fn set_shapes(&mut self, shapes: &[crate::app::GlassShape], ppp: f32) {
        outline::encode(shapes,ppp,&mut self.probe);
        if self.probe==self.key{return;}
        std::mem::swap(&mut self.probe,&mut self.key);
        self.polygons.resize_with(shapes.len(),Vec::new);
        for (vertices,shape) in self.polygons.iter_mut().zip(shapes){
            vertices.clear();
            vertices.extend(outline::points(shape).iter().map(|p|(p.x*ppp,p.y*ppp)));
        }
        self.mask=None;
    }

    fn coverage(&mut self, size: [usize; 2]) -> &[u8] {
        if self.mask.as_ref().is_none_or(|(previous, _)| *previous != size) {
            self.mask = Some((size, crate::layered::coverage_mask(size, &self.polygons)));
        }
        &self.mask.as_ref().expect("coverage matches the surface").1
    }
}

impl Window {
    pub fn hwnd(&self)->HWND {self.hwnd}

    pub fn capture_exclusion_supported() -> bool { capture::supported() }

    pub fn set_capture_exclusion(&mut self, desired: bool) {
        let targets = self.capture_targets();
        self.capture_exclusion.set(desired, targets);
    }

    pub fn take_capture_exclusion_error(&mut self) -> Option<String> {
        self.capture_exclusion.take_error()
    }

    pub fn watch_outside_hover(&mut self, pill_hit: Option<eframe::egui::Rect>, cursor: Option<(i32,i32)>,
        face: Option<(crate::app::GazeWatch, (i32,i32))>, ppp: f32, dock: crate::model::Dock) {
        // 只唤醒悬停检查，原生点击区域仍按可见轮廓处理。
        let mut wake = self.crop.drag_wake.lock().unwrap_or_else(|e|e.into_inner());
        wake.pill_edge = pill_hit.and_then(|hit|collapsed_pill_edge(hit,ppp,dock));
        wake.outside_hover_cursor = cursor;
        wake.face = face.map(|(gaze, point)| (gaze, point, ppp));
    }

    pub fn request_crop(&mut self, bounds:Option<eframe::egui::Rect>, transitioning:bool) {
        self.crop.requested=bounds.filter(|_|self.crop.supported).map(|bounds|(bounds,transitioning));
    }

    pub fn supports_compact_bounds(&self)->bool {self.crop.supported && self.crop.full.is_some()}

    pub fn opaque_surface(&self)->bool {self.opaque_surface}

    pub fn wants_frames(&self)->bool{
        match self.layering { Layering::Unavailable=>false,_=>self.opaque_surface }
    }
    pub fn waiting_for_first_layered_frame(&self)->bool{
        matches!(self.layering,Layering::Starting(_))
    }
    pub fn layered_readback_surface(&self) -> Option<[u32; 2]> {
        if !matches!(self.layering, Layering::Active(_)) || self.outline.active || self.crop.applied.is_some() {
            return None;
        }
        self.crop.full.map(|rect| [rect.right as u32, rect.bottom as u32])
    }

    /// 交一帧读回的画面（RGBA，已预乘）。返回画面是否变化。
    /// 首帧看读回的画面有没有真正的透明像素：有就原样交给分层窗口；没有（部分 AMD 显卡的 OpenGL）
    /// 就按岛体轮廓补算边缘 alpha——普通模式也不再退回逐像素「有或没有」的轮廓裁剪。
    pub fn present_frame(&mut self,size:[usize;2],rgba:&[u8])->bool {
        self.present_readback(size, rgba, None)
    }

    pub fn present_readback(
        &mut self,
        size: [usize; 2],
        rgba: &[u8],
        area: Option<eframe::egui_wgpu::capture::ReadbackRegion>,
    ) -> bool {
        if !self.wants_frames() || size[0].checked_mul(size[1]).and_then(|n| n.checked_mul(4)) != Some(rgba.len())
            || rgba.is_empty()
        {
            return false;
        }
        if let Some(tile) = area {
            if self.layered_readback_surface() != Some(tile.surface) || tile.size.map(|v| v as usize) != size {
                return false;
            }
        }
        let first = !matches!(self.layering, Layering::Active(_));
        let use_coverage = if first {
            let native_alpha = outline_test() != Some(true) && crate::layered::has_real_alpha(size, rgba);
            if native_alpha {
                if !rgba.chunks_exact(4).any(|pixel| pixel[3] != 0) {
                    return false;
                }
            } else if self.outline.polygons.is_empty() {
                return false;
            }
            !native_alpha
        } else {
            self.outline.active
        };
        let mut incoming = None;
        if first {
            match crate::layered::Layered::new() {
                Ok(display) => incoming = Some(display),
                Err(error) => {
                    glass_diagnostic(&format!("分层显示窗口创建失败，使用轮廓区域：{error:?}"));
                    self.layering = Layering::Unavailable;
                    return false;
                }
            }
        }
        let target = incoming.as_ref().map(|display| capture::Target {
            hwnd: display.display(),
            name: "Jino的小岛分层显示窗口",
        });
        if let Some(item) = target {
            self.apply_capture_to_new_window(item.hwnd, item.name);
        }
        let layers = self.capture_targets();
        let owner = self.hwnd;
        let dst = match (&mut incoming, &mut self.layering) {
            (Some(display), _) | (None, Layering::Active(display)) => display,
            _ => return false,
        };
        let mask = use_coverage.then(|| self.outline.coverage(size));
        match self.capture_exclusion.render(layers, target, || dst.present_readback(owner, size, rgba, area, mask)) {
            Ok(true) => {
                if let Some(display) = incoming {
                    self.outline.active = use_coverage;
                    self.layering = Layering::Active(display);
                    glass_diagnostic(if use_coverage {
                        "渲染兼容：窗口使用岛体轮廓补算的透明度"
                    } else {
                        "渲染兼容：窗口使用原始逐像素透明度"
                    });
                }
                true
            }
            Ok(false) => false,
            Err(error) => {
                dst.detach(owner);
                self.layering = Layering::Unavailable;
                self.outline.mask = None;
                if !first {
                    self.region = (i32::MIN, 0, 0, 0);
                    self.glass = None;
                }
                glass_diagnostic(&format!("分层显示交付失败，切回轮廓区域：{error:?}"));
                false
            }
        }
    }

    pub fn logical_origin(&self, scale: f32) -> Option<eframe::egui::Pos2> {
        let origin = self.canvas_rect()?;
        Some(eframe::egui::pos2(origin.left as f32 / scale, origin.top as f32 / scale))
    }

    pub fn take_display_change(&self) -> bool {
        DISPLAY_CHANGED.swap(false, Ordering::Relaxed)
    }

    pub fn take_foreground_change(&mut self) -> bool {
        let invalidated = FG_CHANGED.swap(false, Ordering::Relaxed);
        if invalidated {
            self.browser_state.1 = PollClock::default();
        }
        invalidated
    }

    pub fn browser_at_top(&mut self, settings: &crate::model::Settings) -> Option<bool> {
        if !self.browser_state.1.ready(Duration::from_millis(100)) {
            return self.browser_state.0;
        }
        let mut location = self.canvas_rect().unwrap_or_default();
        if let Some((width, scale)) = self.crop.wide_placement {
            if location.right > location.left && location.bottom > location.top {
                let extra = ((width - crate::app::WIN_W) * scale / 2.).round() as i32;
                location.left = location.left.saturating_add(extra);
                location.right = location.left.saturating_add((crate::app::CANVAS_W * scale).round() as i32);
            }
        }
        let active = crate::system::browser_at_top(location, settings);
        self.browser_state = (active, PollClock::now());
        active
    }

    fn track_file_entry(
        &mut self,
        canvas: Option<RECT>,
        drop_area: Option<(i32, i32, i32, i32)>,
    ) -> bool {
        // The shell delivers the drop after a drag started outside our island. Ordinary clicks
        // must leave the compact hit mask alone. There is no reason to sample the cursor on idle frames.
        let pressed = drop_area.is_some() && canvas.is_some() && unsafe {
            [VK_LBUTTON, VK_RBUTTON].iter().any(|key| GetAsyncKeyState(key.0 as i32) < 0)
        };
        if !pressed {
            self.drag_capture = DragCapture::default();
            return false;
        }
        let cursor = canvas.and_then(|window| {
            let mut screen = POINT::default();
            unsafe { GetCursorPos(&mut screen) }.ok()?;
            Some((screen.x.saturating_sub(window.left), screen.y.saturating_sub(window.top)))
        });
        let distance = |axis| (unsafe { GetSystemMetrics(axis) } / 2).max(1);
        self.drag_capture.update(true, cursor, drop_area, (distance(SM_CXDRAG), distance(SM_CYDRAG)))
    }

    fn reconcile_crop(
        &mut self,
        canvas: Option<RECT>,
        visible: RECT,
        scale: f32,
        dragging_file: bool,
        trace: &mut WindowUpdateTimings,
    ) -> (bool, Option<Duration>) {
        let Some((desktop, full)) = canvas.zip(self.crop.full) else { return (false, None); };
        if visible.left >= visible.right || visible.top >= visible.bottom {
            return (false, None);
        }
        let current = self.crop.applied.unwrap_or(full);
        let request = if self.crop.canvas_changed { None } else { self.crop.requested };
        let (next, delay) = match request {
            Some((requested, moving)) => {
                let needed = if dragging_file {
                    full
                } else {
                    let enclosing = RECT {
                        left: (requested.left() * scale).floor() as i32,
                        top: (requested.top() * scale).floor() as i32,
                        right: (requested.right() * scale).ceil() as i32,
                        bottom: (requested.bottom() * scale).ceil() as i32,
                    };
                    preserve_overlap(enclosing, visible)
                        .and_then(|bounds| preserve_overlap(bounds, full))
                        .unwrap_or_default()
                };
                self.crop.plan.target(current, needed, full, moving || dragging_file, Instant::now())
            }
            None => {
                self.crop.plan = WindowBounds::default();
                (full, None)
            }
        };
        if current == next {
            self.crop.canvas_changed = false;
            return (false, delay);
        }
        if self.crop.supported && self.resize_crop(desktop, current, next, visible, trace) {
            self.crop.canvas_changed = false;
            return (true, Some(Duration::ZERO));
        }

        // If carrying the previous pixels to the resized window failed, abandon cropping for
        // this window and restore its full canvas immediately. A failed restoration keeps the
        // previous geometry and the plan's retry delay.
        self.crop.supported = false;
        self.crop.requested = None;
        let restored = self.crop.applied.is_some() && self.restore_full_canvas(desktop);
        (false, if restored { Some(Duration::ZERO) } else { delay })
    }

    fn waiting_for_transparent_pixels(&mut self, now: Instant) -> bool {
        let Layering::Starting(first) = &mut self.layering else { return false; };
        let start = *first.get_or_insert(now);
        if now.saturating_duration_since(start) >= Duration::from_secs(1) {
            self.layering = Layering::Pending;
            return false;
        }
        true
    }

    /// 区域参数均为画布内的逻辑坐标 (x, y, 宽, 高)。
    pub fn update(
        &mut self,
        region: LogicalBox,
        hit_rect: LogicalBox,
        notice_hit: Option<LogicalBox>,
        file_drop_zone: Option<LogicalBox>,
        glass: Option<&[crate::app::GlassShape]>,
        blur: bool,
        ppp: f32,
        editing: bool,
        expanded: bool,
        resident_clip: Option<&[crate::app::GlassShape]>,
        source_hits: &[eframe::egui::Rect],
    ) -> (Option<Duration>, WindowUpdateTimings) {
        let mut timings = WindowUpdateTimings::default();
        let mut mark = Instant::now();
        let mut stage_elapsed = || {
            let finish = Instant::now();
            let elapsed = finish.duration_since(mark);
            mark = finish;
            elapsed
        };
        let px = |edge: f32| (edge * ppp).round() as i32;
        let physical_box = |(left, top, width, height): (f32, f32, f32, f32)| {
            (px(left), px(top), px(left + width), px(top + height))
        };
        let canvas = self.canvas_rect();
        let zone = file_drop_zone.map(physical_box);
        let capture = self.track_file_entry(canvas, zone);
        let surface = file_drag_region(physical_box(region), zone, capture);
        timings.record(Phase::Input,stage_elapsed());

        let frame = RECT { left: surface.0, top: surface.1, right: surface.2, bottom: surface.3 };
        let (resized, wait) = self.reconcile_crop(canvas, frame, ppp, capture, &mut timings);
        timings.record(Phase::Crop,stage_elapsed());

        let [x, y] = self.paint_offset().unwrap_or_default();
        let local = |(left, top, right, bottom): (i32, i32, i32, i32)| {
            (left.saturating_sub(x), top.saturating_sub(y), right.saturating_sub(x), bottom.saturating_sub(y))
        };
        let hold_startup = self.waiting_for_transparent_pixels(Instant::now());
        let r = if hold_startup { (0, 0, 0, 0) } else { local(surface) };
        let h = physical_box(hit_rect);
        let passive=r.2>r.0 && r.3>r.1 && h.2==h.0 && notice_hit.is_none() && source_hits.is_empty() && !capture;
        {
            let mut rectangles=hit().lock().unwrap_or_else(|p|p.into_inner());
            rectangles.clear();
            rectangles.push(local(h));
            if let Some(bounds) = notice_hit { rectangles.push(local(physical_box(bounds))); }
        }
        {
            let mut circles=circle_hits().lock().unwrap_or_else(|p|p.into_inner());
            circles.clear();
            circles.extend(source_hits.iter().map(|r|local((px(r.left()),px(r.top()),px(r.right()),px(r.bottom())))));
        }
        // 收起时主窗口和毛玻璃底板都按可见轮廓向下层进程让出鼠标。
        let resident=resident_clip.filter(|_|!capture && !hold_startup && r.0<r.2 && r.1<r.3);
        let mut key=std::mem::take(&mut self.crop.region_work);
        if let Some(shapes)=resident{outline::encode(shapes,ppp,&mut key);}
        timings.record(Phase::Hit,stage_elapsed());
        self.update_frost(glass,ppp,resident.map(|_|key.as_slice()),blur && !passive);
        timings.record(Phase::Frost,stage_elapsed());
        // 记下岛体轮廓：读回画面没有透明通道时，分层窗口按它补算边缘 alpha。
        if self.opaque_surface {
            if let Some(shapes)=glass.filter(|g|!g.is_empty()) {self.outline.set_shapes(shapes,ppp);}
        }
        // 不可靠的透明合成路径按真实轮廓裁剪，避免圆角外侧和透明画布留下黑底。
        let outline_clip=self.opaque_surface && !hold_startup && !matches!(self.layering,Layering::Active(_));
        // 可靠的透明合成直接绘制软边，分层显示和不透明兜底仍使用原有的输入轮廓。
        let outline_input=resident.or_else(||glass.filter(|_|outline_clip));
        if let Some(shapes)=outline_input{
            if resident.is_none(){outline::encode(shapes,ppp,&mut key);}
            if !resized && self.glass.as_deref()!=Some(key.as_slice()) && apply_outline_with_feather(self.hwnd,&key,true,resident.is_some()&&!self.opaque_surface,[x,y]) {
                key=self.glass.replace(key).unwrap_or_default();
                self.region=r;
            }
        }else if !resized&&(self.region!=r||self.glass.is_some()){
            let bounds=RECT{left:r.0,top:r.1,right:r.2,bottom:r.3};
            if outline::Region::rect(bounds).is_some_and(|area|area.install(self.hwnd,true)){self.region=r;self.glass=None;}
        }
        self.crop.region_work=key;
        timings.record(Phase::Region,stage_elapsed());
        self.sync_input_style(editing,expanded,passive);
        timings.record(Phase::Style,stage_elapsed());
        (wait,timings)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn crop_pixels_survive_a_visible_handoff_then_expire_while_idle() {
        let now = std::time::Instant::now();
        let mut crop = super::Crop::default();
        crop.front.pixels.resize(384 * 1024, 7);
        crop.front.used = Some(now);
        crop.discard_idle_pixels(now + std::time::Duration::from_millis(2999));
        assert_eq!(crop.front.pixels.len(), 384 * 1024);
        crop.bridge_visible = true;
        crop.discard_idle_pixels(now + std::time::Duration::from_secs(30));
        assert_eq!(crop.front.pixels[0], 7);
        crop.bridge_visible = false;
        crop.discard_idle_pixels(now + std::time::Duration::from_secs(31));
        assert_eq!(crop.front.pixels.capacity(), 0);
        assert!(crop.front.used.is_none());
    }

    use super::*;

    #[test]
    fn dabai_gaze_wake_respects_per_monitor_dpi_and_negative_desktop_coordinates() {
        use eframe::egui::{pos2, vec2, Rect};
        let face = Rect::from_center_size(pos2(310., 15.), vec2(100., 46.));
        let gaze = crate::app::GazeWatch::at(face, face.center());
        let screen_sample = (-1200, -240);
        for ppp in [1., 1.5, 2.] {
            let wake = PointerWake { face: Some((gaze, screen_sample, ppp)), ..Default::default() };
            let screen = |dx| POINT { x: screen_sample.0 + dx, y: screen_sample.1 };
            assert!(!wake.face_moved(screen(0)));
            assert_eq!(wake.face_moved(screen(2)), ppp < 2.);
            assert!(wake.face_moved(screen(-12)));
            assert!(!PointerWake::default().face_moved(screen(-12)), "no live portrait");
        }
    }
    static NATIVE_STATE_LOCK:Mutex<()>=Mutex::new(());

    #[test]
    fn liquid_drag_moves_the_real_hwnd_and_preserves_cropped_canvas_coordinates() { unsafe {
        use crate::{display_layout::Bounds,model::Dock};
        use eframe::egui::{vec2,Vec2};
        let _guard=NATIVE_STATE_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        let hwnd=CreateWindowExW(WS_EX_TOOLWINDOW,windows::core::w!("STATIC"),None,
            WS_POPUP,-3000,-500,32,32,None,None,None,None).unwrap();
        let mut native=Window{hwnd,capture_exclusion:Default::default(),crop:Crop::default(),layering:Layering::Pending,
            region:(0,0,0,0),expanded:false,hooks:Default::default(),
            browser_state:(None,PollClock::default()),drag_capture:Default::default(),glass:None,frost:backplate::Frost::for_test(true),opaque_surface:false,outline:Default::default()};
        let bounds=Bounds{left:-1900,top:-215,right:20,bottom:865};
        for scale in [1.0,1.5] {for dock in Dock::ALL {
            let crop=RECT{left:13,top:7,right:224,bottom:83};
            native.crop.applied=Some(crop);
            native.crop.managed_surface=true;
            assert!(native.place_on_display(scale,bounds,0.16,dock,(0,0),Vec2::ZERO,crate::app::WIN_W));
            let before=native.canvas_rect().unwrap();
            let delta=vec2(143.5,-76.0);
            assert!(native.place_on_display(scale,bounds,0.16,dock,(0,0),delta,crate::app::WIN_W));
            let after=native.canvas_rect().unwrap();
            let mut physical=RECT::default();
            GetWindowRect(hwnd,&mut physical).unwrap();
            assert_eq!(after.left-before.left,(delta.x*scale).round() as i32);
            assert_eq!(after.top-before.top,(delta.y*scale).round() as i32);
            assert_eq!((physical.left-after.left,physical.top-after.top),(crop.left,crop.top));
            assert_eq!((physical.right-physical.left,physical.bottom-physical.top),(211,76));
            assert!(native.place_on_display(scale,bounds,0.16,dock,(0,0),Vec2::ZERO,crate::app::WIN_W));
            assert_eq!(before,native.canvas_rect().unwrap());
        }}
        drop(native);
        let _=DestroyWindow(hwnd);
    }}

    #[test]
    fn collapsed_pill_wakes_at_the_docked_edge_outside_the_native_outline() {
        use crate::model::Dock;
        use eframe::egui::{pos2,Rect};
        use windows::Win32::Graphics::Gdi::PtInRegion;
        let canvas=RECT{left:-900,top:-200,right:400,bottom:400};
        for ppp in [1.0,1.25,1.5,2.0] {
            let px=|v:f32|(v*ppp).round() as i32;
            for (dock,hit,body,edge,past_edge) in [
                (Dock::Top,Rect::from_min_max(pos2(200.0,0.0),pos2(400.0,40.0)),
                    Rect::from_min_max(pos2(200.0,6.0),pos2(400.0,36.0)),0,-1),
                (Dock::Bottom,Rect::from_min_max(pos2(200.0,160.0),pos2(400.0,200.0)),
                    Rect::from_min_max(pos2(200.0,164.0),pos2(400.0,194.0)),px(200.0)-1,px(200.0)),
            ] {
                // 裁紧后的 HWND 可以挪到胶囊边框内，唤醒坐标仍使用原画布起点。
                let wake=PointerWake{canvas:Some(canvas),pill_edge:collapsed_pill_edge(hit,ppp,dock),..Default::default()};
                let point=POINT{x:canvas.left+px(300.0),y:canvas.top+edge};
                assert!(wake.pill_edge_contains(point),"{dock:?} / {ppp}：屏幕边缘应唤醒");
                assert!(!wake.pill_edge_contains(POINT{x:canvas.left+px(199.0),..point}));
                assert!(!wake.pill_edge_contains(POINT{y:canvas.top+past_edge,..point}));
                let disabled=PointerWake{pill_edge:None,..wake};
                assert!(!disabled.pill_edge_contains(point));
                let key=glass_key(&[crate::app::GlassShape::Round(body,15.0)],ppp);
                unsafe {
                    let native_outline=glass_region(&key).unwrap();
                    let inside=PtInRegion(native_outline,px(300.0),edge).as_bool();
                    let _=DeleteObject(native_outline);
                    assert!(!inside,"唤醒区域没有扩大原生点击范围");
                }
            }
        }
    }

    #[test]
    fn page_wheel_forwards_only_until_click_or_departure(){unsafe{
        let _guard=NATIVE_STATE_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        let hwnd=CreateWindowExW(WS_EX_TOOLWINDOW,windows::core::w!("STATIC"),None,WS_POPUP,0,0,1,1,None,None,None,None).unwrap();
        let target=Some((hwnd,RECT{left:-101,top:50,right:-89,bottom:80}));
        let mut window=RECT::default();
        GetWindowRect(hwnd,&mut window).unwrap();
        let panel=(-110-window.left,40-window.top,-80-window.left,58-window.top);
        let saved=std::mem::replace(&mut *hit().lock().unwrap(),vec![panel]);
        let event=MSLLHOOKSTRUCT{pt:POINT{x:-95,y:65},mouseData:(-30i16 as u16 as u32)<<16,..Default::default()};
        for (cancel,modified) in [(WM_LBUTTONDOWN,false),(WM_MOUSEHWHEEL,false),(WM_MOUSEMOVE,false),(WM_MOUSEWHEEL,true)] {
            PAGE_WHEEL_TARGET.set(target);
            let overlap=MSLLHOOKSTRUCT{pt:POINT{x:-95,y:55},..event};
            assert!(!route_page_wheel(WM_MOUSEWHEEL,&overlap,false),"移入重叠处时滚轮由岛内原生控件接收");
            assert!(route_page_wheel(WM_MOUSEWHEEL,&event,false));
            let mut message=MSG::default();
            assert!(PeekMessageW(&mut message,hwnd,WM_MOUSEWHEEL,WM_MOUSEWHEEL,PM_REMOVE).as_bool());
            assert_eq!((message.wParam.0>>16) as i16,-30);
            let point=if cancel==WM_MOUSEMOVE {POINT{x:-88,y:65}}else{event.pt};
            assert!(!route_page_wheel(cancel,&MSLLHOOKSTRUCT{pt:point,..event},modified));
            assert!(!route_page_wheel(WM_MOUSEWHEEL,&event,false));
            assert!(!PeekMessageW(&mut message,hwnd,WM_MOUSEWHEEL,WM_MOUSEWHEEL,PM_REMOVE).as_bool());
        }
        *hit().lock().unwrap()=saved;
        DestroyWindow(hwnd).unwrap();
    }}

    #[test]
    fn opaque_surface_clips_black_background_even_without_system_blur(){
        let _guard=NATIVE_STATE_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        use windows::Win32::Graphics::Gdi::{GetWindowRgn,PtInRegion};
        for (backend,vendor,renderer) in [
            (Some(eframe::wgpu::Backend::Dx12),"",""),
            (Some(eframe::wgpu::Backend::Vulkan),"",""),
            (None,"ATI Technologies Inc.","AMD Radeon RX 6750 GRE 12GB"),
            (None,"Advanced Micro Devices, Inc.","Radeon RX 7900 XT"),
        ] {for blur_unavailable in [true,false] {for ppp in [1.0,1.25,1.5,2.0] {unsafe {
            let px=|v:f32|(v*ppp).round() as i32;
            let hwnd=CreateWindowExW(WS_EX_TOOLWINDOW,windows::core::w!("STATIC"),windows::core::w!(""),WS_POPUP,-10000,-10000,px(400.0),px(200.0),None,None,None,None).unwrap();
            let saved=hit().lock().unwrap_or_else(|e|e.into_inner()).clone();
            {
                let mut native=Window{hwnd,capture_exclusion:Default::default(),crop:Crop::default(),layering:Layering::Pending,region:(0,0,0,0),expanded:false,hooks:Default::default(),browser_state:(None,PollClock::now()),drag_capture:DragCapture::default(),glass:None,frost:backplate::Frost::for_test(blur_unavailable),opaque_surface:surface_needs_outline_clip(backend,vendor,renderer),outline:ShapeAlpha::default()};
                let shapes=[crate::app::GlassShape::Round(eframe::egui::Rect::from_min_max(eframe::egui::pos2(80.0,60.0),eframe::egui::pos2(320.0,160.0)),25.0)];
                native.update((0.0,0.0,400.0,200.0),(80.0,60.0,240.0,100.0),None,None,Some(&shapes),true,ppp,false,false,None,&[]);
                let region=CreateRectRgn(0,0,0,0);
                GetWindowRgn(hwnd,region);
                assert!(PtInRegion(region,px(200.0),px(100.0)).as_bool());
                assert!(!PtInRegion(region,px(10.0),px(10.0)).as_bool(),"兼容后端不能保留画布上的黑色背景：{backend:?} / {vendor} / {renderer}");
                assert!(!PtInRegion(region,px(81.0),px(61.0)).as_bool(),"圆角外侧必须透出桌面");
                assert!(!native.blur_active());
                assert!(native.frost.hwnd().is_none(),"轮廓兼容模式不能再启用独立模糊底板");
                native.update((0.0,0.0,0.0,0.0),(0.0,0.0,0.0,0.0),None,None,None,false,ppp,false,false,None,&[]);
                GetWindowRgn(hwnd,region);
                assert!(!PtInRegion(region,px(200.0),px(100.0)).as_bool(),"隐藏时不能留下上一帧轮廓");
                let _=DeleteObject(region);
            }
            *hit().lock().unwrap_or_else(|e|e.into_inner())=saved;
            let _=DestroyWindow(hwnd);
        }}}}
    }

    /// 部分 AMD 显卡的 OpenGL：读回的画面没有透明通道。过去这里直接退回轮廓裁剪（圆角、肩部全是锯齿），
    /// 现在要切到分层窗口，并按岛体轮廓补出带过渡的边缘 alpha。
    #[test]
    fn opaque_readback_uses_outline_alpha_instead_of_jagged_clip(){
        use crate::app::GlassShape;
        use eframe::egui::{pos2,Rect};
        use windows::Win32::Graphics::Gdi::{CreateRectRgn,DeleteObject,GetWindowRgn,PtInRegion};
        unsafe {
            let (w,h)=(400usize,200usize);
            let hwnd=CreateWindowExW(WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE,windows::core::w!("BUTTON"),windows::core::w!(""),WS_POPUP|WS_VISIBLE,-10000,-10000,w as i32,h as i32,None,None,None,None).unwrap();
            let saved=hit().lock().unwrap_or_else(|e|e.into_inner()).clone();
            {
                let mut native=Window{hwnd,capture_exclusion:Default::default(),crop:Crop::default(),layering:Layering::Pending,region:(0,0,0,0),expanded:false,hooks:Default::default(),browser_state:(None,PollClock::now()),drag_capture:DragCapture::default(),glass:None,frost:backplate::Frost::for_test(false),opaque_surface:true,outline:ShapeAlpha::default()};
                let island=crate::shape::outline(Rect::from_min_max(pos2(80.0,0.0),pos2(320.0,60.0)),12.0,10.0,20.0);
                let shapes=[GlassShape::Outline(island)];
                // 读回的画面：岛体黑色、画布也是黑色，alpha 全部 255——和 AMD OpenGL 读回的一样。
                let opaque=[0u8,0,0,255].repeat(w*h);
                assert!(!native.present_frame([w,h],&opaque),"还没收到轮廓时先保持轮廓裁剪");
                assert!(matches!(native.layering,Layering::Pending));
                native.update((0.0,0.0,w as f32,h as f32),(80.0,0.0,240.0,60.0),None,None,Some(&shapes),true,1.0,false,false,None,&[]);
                assert!(native.wants_frames());
                assert!(native.present_frame([w,h],&opaque),"读不到透明通道也要切到分层窗口");
                assert!(matches!(native.layering,Layering::Active(_)) && native.outline.active);
                let Layering::Active(display) = &native.layering else { unreachable!() };
                let frame = display.test_display_bytes();
                let alpha=|x:usize,y:usize|frame[(y*w+x)*4+3];
                assert_eq!(alpha(200,30),255,"岛体内部不透明");
                assert_eq!(alpha(10,150),0,"画布空白处透明，不能留黑底");
                let soft=(0..h).flat_map(|y|(0..w).map(move|x|(x,y))).filter(|&(x,y)|(1..255).contains(&alpha(x,y))).count();
                assert!(soft>=80,"圆角和肩部要有抗锯齿过渡像素，实际 {soft}");
                assert!(frame.chunks_exact(4).all(|p|p[0]<=p[3]&&p[1]<=p[3]&&p[2]<=p[3]),"必须是合法的预乘颜色");
                // 切到分层窗口后不再用轮廓裁剪Jino的小岛窗口本身。
                native.update((0.0,0.0,w as f32,h as f32),(80.0,0.0,240.0,60.0),None,None,Some(&shapes),true,1.0,false,false,None,&[]);
                let region=CreateRectRgn(0,0,0,0);
                if GetWindowRgn(hwnd,region).0!=0 {assert!(PtInRegion(region,10,150).as_bool(),"分层显示后窗口区域应回到矩形");}
                let _=DeleteObject(region);
                assert!(!native.present_frame([w,h],&opaque),"画面没变时不重复提交");
            }
            *hit().lock().unwrap_or_else(|e|e.into_inner())=saved;
            let _=DestroyWindow(hwnd);
        }
    }

    #[test]
    fn frame_control_dx12_startup_hands_off_only_a_valid_visible_frame() {
        use crate::app::GlassShape;
        use eframe::egui::{pos2,Rect};
        use windows::Win32::Graphics::Gdi::{GetWindowRgnBox,NULLREGION};
        unsafe {
            let hwnd=CreateWindowExW(WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE,windows::core::w!("STATIC"),windows::core::w!(""),WS_POPUP|WS_VISIBLE,-10000,-10000,32,16,None,None,None,None).unwrap();
            let saved=hit().lock().unwrap_or_else(|e|e.into_inner()).clone();
            {
                let mut native=Window{hwnd,capture_exclusion:Default::default(),crop:Crop::default(),layering:Layering::Starting(None),region:(i32::MIN,0,0,0),expanded:false,hooks:Default::default(),browser_state:(None,PollClock::now()),drag_capture:DragCapture::default(),glass:None,frost:backplate::Frost::for_test(true),opaque_surface:true,outline:ShapeAlpha::default()};
                let shapes=[GlassShape::Round(Rect::from_min_max(pos2(3.0,1.0),pos2(28.0,14.0)),4.0)];
                let update=|window:&mut Window| window.update((0.0,0.0,32.0,16.0),(3.0,1.0,25.0,13.0),None,None,Some(&shapes),true,1.0,false,false,None,&[]);
                let mut frame=[0u8;32*16*4];
                update(&mut native);
                assert_eq!(GetWindowRgnBox(hwnd,&mut RECT::default()),NULLREGION);
                assert!(!native.present_frame([32,16],&frame),"全透明时继续等待");
                frame[(4+4*32)*4..(5+4*32)*4].fill(255);
                assert!(!native.present_frame([16,32],&frame),"定位前读回的旧尺寸不得生效");
                assert!(matches!(native.layering,Layering::Starting(_)));
                update(&mut native);
                assert_eq!(GetWindowRgnBox(hwnd,&mut RECT::default()),NULLREGION);
                native.layering=Layering::Starting(Some(Instant::now()-Duration::from_secs(1)));
                update(&mut native);
                assert!(matches!(native.layering,Layering::Pending) && native.wants_frames());
                assert_ne!(GetWindowRgnBox(hwnd,&mut RECT::default()),NULLREGION,"超时后恢复轮廓显示并继续等待有效读回");
                assert!(!native.present_frame([32,16],&[0u8;32*16*4]),"迟到的空帧不覆盖兜底画面");
                native.layering=Layering::Starting(None);
                update(&mut native);
                assert!(native.present_frame([32,16],&frame));
                let Layering::Active(layered)=&native.layering else {panic!("有效首帧应接管显示")};
                assert!(!IsWindowVisible(layered.display()).as_bool(),"命中区域开放前保持不显示");
                let mut alpha=0;
                GetLayeredWindowAttributes(hwnd,None,Some(&mut alpha),None).unwrap();
                assert_eq!(alpha,1,"开放区域前主交换链已淡化");
                update(&mut native);
                let Layering::Active(layered)=&native.layering else {panic!("分层窗口应保持活动")};
                assert!(IsWindowVisible(layered.display()).as_bool());
                assert_ne!(GetWindowRgnBox(hwnd,&mut RECT::default()),NULLREGION);
                native.crop.full = Some(RECT { left: 0, top: 0, right: 32, bottom: 16 });
                let region = eframe::egui_wgpu::capture::ReadbackRegion {
                    surface: [32, 16], origin: [4, 2], size: [20, 12],
                };
                let pixels = [0, 0, 0, 255].repeat(20 * 12);
                assert!(native.present_readback([20, 12], &pixels, Some(region)));
                assert!(!native.present_readback([20, 12], &pixels, Some(region)));
                let stale = eframe::egui_wgpu::capture::ReadbackRegion { surface: [64, 16], ..region };
                assert!(!native.present_readback([20, 12], &pixels, Some(stale)));
                let Layering::Active(layered)=&native.layering else {panic!("裁切读回仍使用分层窗口")};
                let (mut owner, mut display) = (RECT::default(), RECT::default());
                GetWindowRect(hwnd, &mut owner).unwrap();
                GetWindowRect(layered.display(), &mut display).unwrap();
                assert_eq!((display.left - owner.left, display.top - owner.top), (4, 2));
                assert_eq!((display.right - display.left, display.bottom - display.top), (20, 12));
            }
            *hit().lock().unwrap_or_else(|e|e.into_inner())=saved;
            let _=DestroyWindow(hwnd);
        }
    }

    #[test]
    fn outline_clip_preserves_other_opengl_drivers_and_recognizes_amd_variants(){
        for (vendor,renderer) in [("NVIDIA Corporation","NVIDIA GeForce RTX 4060"),("Intel","Intel(R) UHD Graphics"),("Mesa","llvmpipe (LLVM 20.1.1, 256 bits)"),("Microsoft Corporation","GDI Generic")]{
            assert!(!surface_needs_outline_clip(None,vendor,renderer),"正常驱动不能被错误识别为 AMD：{vendor}");
        }
        for (vendor,renderer) in [("AMD","Radeon RX 6750 GRE"),("ati technologies inc.","Radeon"),("Mesa","AMD Radeon RX 6800 (radeonsi)"),("Mesa","Radeon RX 6750 GRE (radeonsi)")]{
            assert!(surface_needs_outline_clip(None,vendor,renderer),"需要识别 AMD 厂商与渲染器：{vendor} / {renderer}");
        }
    }

    #[test]
    fn glass_region_follows_the_island_outline_instead_of_its_bounding_box(){
        use crate::app::GlassShape;
        use eframe::egui::{pos2,Rect};
        use windows::Win32::Graphics::Gdi::PtInRegion;
        let outline=crate::shape::outline(Rect::from_min_max(pos2(100.0,0.0),pos2(300.0,60.0)),5.0,8.0,20.0);
        let shapes=[GlassShape::Outline(outline),GlassShape::Round(Rect::from_min_max(pos2(320.0,0.0),pos2(360.0,30.0)),10.0)];
        let key=glass_key(&shapes,1.5);
        assert_eq!(key,glass_key(&shapes,1.5),"同一帧轮廓的键必须稳定，避免每帧重设区域");
        assert_ne!(key,glass_key(&shapes,1.25));
        unsafe {
            let rgn=glass_region(&key).expect("轮廓应能生成区域");
            assert!(PtInRegion(rgn,300,45).as_bool(),"岛体中央在区域内");
            assert!(!PtInRegion(rgn,152,88).as_bool(),"底部圆角外侧不能出现模糊");
            assert!(PtInRegion(rgn,510,20).as_bool(),"通知详情等圆角块也在区域内");
            assert!(!PtInRegion(rgn,470,20).as_bool(),"两块之间保持透明");
            let _=DeleteObject(rgn);
        }
    }

    #[test]
    fn resident_region_preserves_antialiasing_without_capturing_transparent_space() {
        use windows::Win32::Graphics::Gdi::{GetWindowRgn,PtInRegion};
        let _guard=NATIVE_STATE_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        unsafe {
            let hwnd=CreateWindowExW(WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE,windows::core::w!("STATIC"),windows::core::w!(""),WS_POPUP,-10000,-10000,1000,200,None,None,None,None).unwrap();
            let mut native=Window{hwnd,capture_exclusion:Default::default(),crop:Crop::default(),layering:Layering::Pending,region:(0,0,0,0),expanded:false,hooks:Default::default(),browser_state:(None,PollClock::now()),drag_capture:DragCapture::default(),glass:None,frost:backplate::Frost::for_test(true),opaque_surface:false,outline:ShapeAlpha::default()};
            use eframe::egui::{pos2,vec2,Rect};
            use crate::app::GlassShape;
            for width in [180.0,500.0] {
                let bar=(64.0,7.0,width,30.0);
                let rect=Rect::from_min_size(pos2(bar.0,bar.1),vec2(bar.2,bar.3));
                for shape in [GlassShape::Round(rect,15.0),GlassShape::Notch{rect,flare:5.0,flare_h:8.0,radius:12.5}] {
                    for ppp in [1.0,1.25,1.75] {
                        let shapes=std::slice::from_ref(&shape);
                        let raw=glass_region(&glass_key(shapes,ppp)).unwrap();
                        native.update((32.0,0.0,width+64.0,48.0),bar,None,None,None,false,ppp,false,false,Some(shapes),&[]);
                        let rgn=CreateRectRgn(0,0,0,0);
                        let _=GetWindowRgn(hwnd,rgn);
                        for y in [(8.0*ppp).round() as i32,(22.0*ppp).round() as i32,(35.0*ppp).round() as i32] {
                            let center=((bar.0+width/2.0)*ppp).round() as i32;
                            let left=(0..center).find(|&x|PtInRegion(raw,x,y).as_bool()).unwrap();
                            let right=(center..1000).rev().find(|&x|PtInRegion(raw,x,y).as_bool()).unwrap();
                            assert!(PtInRegion(rgn,left-1,y).as_bool() && PtInRegion(rgn,right+1,y).as_bool(),
                                "{width} / {ppp}：窗口不能裁掉轮廓外的抗锯齿像素");
                            let outside_left=((bar.0-8.0)*ppp).round() as i32;
                            let outside_right=((bar.0+width+8.0)*ppp).round() as i32;
                            assert!(!PtInRegion(rgn,outside_left,y).as_bool() && !PtInRegion(rgn,outside_right,y).as_bool(),
                                "{width} / {ppp}：轮廓两端的留白仍应交给下层窗口");
                        }
                        let _=DeleteObject(raw);
                        let _=DeleteObject(rgn);
                    }
                }
            }
            drop(native);
            DestroyWindow(hwnd).unwrap();
        }
    }

    #[test]
    fn drag_capture_ignores_clicks_and_pointer_jitter() {
        let mut capture=DragCapture::default();let zone=Some((110,0,530,120));
        assert!(!capture.update(true,Some((300,60)),zone,(4,4)),"感应区内按下不能直接扩大窗口");
        assert!(!capture.update(true,Some((302,61)),zone,(4,4)),"点击时的小幅抖动不算拖动");
        assert!(!capture.update(false,Some((302,61)),zone,(4,4)));
    }

    #[test]
    fn drag_capture_ignores_repeated_clicks_below_the_island_without_an_observed_release() {
        // 极简模式一秒才画一帧：两次点击之间可能没有一帧看到松开。
        let mut capture=DragCapture::default();let zone=Some((110,0,530,120));
        assert!(!capture.update(true,Some((200,60)),zone,(4,4)));
        assert!(!capture.update(true,Some((380,60)),zone,(4,4)),"在岛下方连续点击不同标签不能被当成拖文件");
        assert!(!capture.update(true,Some((300,30)),zone,(4,4)),"在感应区内拖动标签或选文字也不能扩大窗口");
    }

    #[test]
    fn drag_capture_requires_movement_and_entry_and_resets_after_release() {
        let mut capture=DragCapture::default();let zone=Some((110,0,530,120));
        assert!(!capture.update(true,Some((700,400)),zone,(4,4)));
        assert!(!capture.update(true,Some((650,300)),zone,(4,4)),"远处拖动不能改变岛的区域");
        assert!(capture.update(true,Some((300,60)),zone,(4,4)),"拖到感应区后允许接收文件");
        assert!(!capture.update(true,Some((700,400)),zone,(4,4)),"离开感应区应恢复区域");
        assert!(capture.update(true,Some((300,60)),zone,(4,4)));
        assert!(!capture.update(false,Some((300,60)),zone,(4,4)));
        assert!(!capture.update(true,Some((300,60)),zone,(4,4)),"下一次点击不能沿用上次拖动状态");
        assert!(!capture.update(true,None,zone,(4,4)));
        assert!(!capture.update(true,Some((300,60)),None,(4,4)));
    }

    #[test]
    fn top_bar_mode_restores_z_order_without_raising_over_unrelated_windows(){
        let _guard=NATIVE_STATE_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        struct TestWindow(HWND);
        impl Drop for TestWindow {fn drop(&mut self){unsafe{let _=DestroyWindow(self.0);}}}
        unsafe fn above(first:HWND,second:HWND)->bool {
            let mut current=first;
            while let Ok(next)=GetWindow(current,GW_HWNDNEXT){if next==second{return true;}current=next;}
            false
        }
        unsafe {
            let bounds=crate::display_layout::Bounds{left:-10480,top:-10000,right:-8560,bottom:-8920};
            let flags=SWP_NOACTIVATE|SWP_SHOWWINDOW;
            let create=||TestWindow(CreateWindowExW(WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW|WS_EX_TOPMOST,windows::core::w!("STATIC"),windows::core::w!(""),WS_POPUP|WS_VISIBLE,-10000,-10000,416,140,None,None,None,None).unwrap());
            for layered in [false,true] {
                let island=create();let cover=create();
                let mut native=Window{hwnd:island.0,capture_exclusion:Default::default(),crop:Crop::default(),layering:Layering::Pending,region:(0,0,0,0),expanded:false,hooks:Default::default(),browser_state:(None,PollClock::now()),drag_capture:DragCapture::default(),glass:None,frost:backplate::Frost::for_test(false),opaque_surface:false,outline:ShapeAlpha::default()};
                if layered {
                    let mut display=crate::layered::Layered::new().unwrap();
                    display.present(island.0,[416,140],&vec![0;416*140*4]).unwrap();
                    native.layering=Layering::Active(display);
                }
                let display=match &native.layering {Layering::Active(layered)=>layered.display(),_=>island.0};
                let foreground=GetForegroundWindow();
                SetWindowPos(cover.0,HWND_TOPMOST,bounds.left,bounds.top,1920,32,flags).unwrap();
                assert!(top_bar_above(display,bounds,None),"复现顶栏遮挡，兼容渲染={layered}");
                native.keep_above_top_bar(bounds,None);
                assert!(!top_bar_above(display,bounds,None),"收起时也应恢复实际层级，兼容渲染={layered}");
                assert_eq!(GetForegroundWindow(),foreground,"置顶不能抢走输入焦点");
                for (x,y,w,h) in [(-10000,-10000,400,140),(-10480,-10000,1920,300),(-10480,-10000,1920,1080),(-10480,-9600,1920,32),(-12400,-10000,1920,32)] {
                    SetWindowPos(cover.0,HWND_TOPMOST,x,y,w,h,flags).unwrap();
                    assert!(!top_bar_above(display,bounds,None),"普通弹窗、全屏窗口和其他屏幕不触发顶栏适配");
                    native.keep_above_top_bar(bounds,None);
                    assert!(above(cover.0,display),"不应越过无关弹窗争抢置顶");
                }
                SetWindowPos(cover.0,HWND_TOPMOST,bounds.left,bounds.top,1920,32,flags).unwrap();
                let _=ShowWindow(cover.0,SW_HIDE);
                assert!(!top_bar_above(display,bounds,None),"隐藏的顶栏不触发抬高");

                // A small foreground tool can cover a four-point strip, without
                // matching the shape or position of a desktop taskbar.
                let strip = eframe::egui::Rect::from_min_size(eframe::egui::pos2(48., 4.), eframe::egui::vec2(44., 4.5));
                if layered {
                    use windows::Win32::Graphics::Gdi::GetWindowRgnBox;
                    let mut previous = RECT::default();
                    let before = GetWindowRgnBox(display, &mut previous);
                    native.clip_fullscreen_layers(Some(strip), 1.25);
                    let mut clip = RECT::default();
                    GetWindowRgnBox(display, &mut clip);
                    assert_eq!((clip.left, clip.top, clip.right, clip.bottom), (60,5,115,11));
                    native.clip_fullscreen_layers(None, 1.25);
                    assert_eq!(GetWindowRgnBox(display, &mut clip), before);
                }
                for (x, y, w, h) in [(-9940,-9995,120,72), (-10040,-10050,1024,768)] {
                    SetWindowPos(cover.0, HWND_TOPMOST, x, y, w, h, flags).unwrap();
                    assert!(above(cover.0, display));
                    assert!(native.keep_strip_visible(strip, 1.25));
                    assert!(above(display, cover.0));
                    assert!(!native.keep_strip_visible(strip, 1.25), "an unobstructed strip should do no z-order work");
                    assert_eq!(GetForegroundWindow(), foreground);
                }
                SetWindowPos(cover.0, HWND_TOPMOST, -10000, -9950, 350, 70, flags).unwrap();
                assert!(!native.keep_strip_visible(strip, 1.25), "the transparent window margins are not part of the strip");
                assert!(above(cover.0, display));
            }
        }
    }

    #[test]
    fn strip_order_watch_handles_reordering_without_foreground_or_input() {
        let _guard = NATIVE_STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut watch = StripOrderWatch::default();
        assert!(!watch.check_due(false, true));
        assert!(watch.check_due(true, false));
        assert!(!watch.check_due(true, false));
        unsafe {
            let desktop = GetDesktopWindow();
            on_strip_order(Default::default(), EVENT_OBJECT_SHOW, desktop, OBJID_CLIENT.0, 1, 0, 0);
            assert!(!watch.check_due(true, false), "child events should not wake the strip");
            for _ in 0..3 {
                on_strip_order(Default::default(), EVENT_OBJECT_REORDER, desktop, OBJID_CLIENT.0, 0, 0, 0);
            }
        }
        assert!(watch.check_due(true, false));
        assert!(!watch.check_due(true, false), "a burst of reorder events only needs one check");
        assert!(!watch.check_due(false, false));
        assert!(watch.hook.is_none());
        assert!(watch.check_due(true, false), "entering strip mode after hiding must check immediately");
    }

    #[test]
    fn collapsed_notice_restores_clicks_when_the_top_bar_covers_it() {
        let _guard=NATIVE_STATE_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        struct TestWindow(HWND);
        impl Drop for TestWindow {fn drop(&mut self){unsafe{let _=DestroyWindow(self.0);}}}

        unsafe {
            use eframe::egui::{Pos2,Rect};
            // 屏幕外的可见窗口也参与命中测试，不遮挡实际桌面或移动鼠标。
            let bounds=crate::display_layout::Bounds{left:-12000,top:-10000,right:-10080,bottom:-8920};
            let (left,top)=(bounds.left+900,bounds.top);
            let create=|x,w,h|TestWindow(CreateWindowExW(WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW|WS_EX_TOPMOST,
                windows::core::w!("BUTTON"),windows::core::w!(""),WS_POPUP|WS_VISIBLE,x,top,w,h,None,None,None,None).unwrap());
            let find=|x,y|WindowFromPoint(POINT{x:left+x,y:top+y});
            let flags=SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE;
            let region=(0.0,0.0,300.0,80.0);
            let empty=(0.0,0.0,0.0,0.0);
            let notice=(100.0,12.0,160.0,20.0);
            let target=Rect::from_min_max(Pos2::new(100.0,12.0),Pos2::new(260.0,32.0));
            let saved=hit().lock().unwrap_or_else(|e|e.into_inner()).clone();

            for layered in [false,true] {
                let island=create(left,450,120);
                let cover=create(bounds.left,1920,48);
                SetWindowSubclass(island.0,Some(subclass),SUBCLASS_ID,0).unwrap();
                let mut native=Window{hwnd:island.0,capture_exclusion:Default::default(),crop:Crop::default(),layering:Layering::Pending,region:(0,0,0,0),expanded:false,hooks:Default::default(),browser_state:(None,PollClock::now()),drag_capture:DragCapture::default(),glass:None,frost:backplate::Frost::for_test(false),opaque_surface:false,outline:ShapeAlpha::default()};
                if layered {
                    let mut display=crate::layered::Layered::new().unwrap();
                    assert!(display.present(island.0,[450,120],&vec![255;450*120*4]).unwrap());
                    native.layering=Layering::Active(display);
                }

                for compact in [false,true] {
                    let (main_hit,notice_hit)=if compact {(empty,Some(notice))} else {(notice,None)};
                    // 模拟面板收起时，普通通知更新主命中区，紧凑通知使用独立命中区。
                    native.update(region,main_hit,notice_hit,None,None,false,1.5,false,false,None,&[]);
                    // 窄顶栏覆盖主窗口左侧，但到不了按 150% 换算后的通知。
                    SetWindowPos(cover.0,HWND_TOPMOST,bounds.left,top,1024,48,SWP_NOACTIVATE).unwrap();
                    native.keep_above_top_bar(bounds,Some((target,1.5)));
                    let short_bar_stayed_above=top_bar_above(island.0,bounds,None);

                    SetWindowPos(cover.0,HWND_TOPMOST,bounds.left,top,1920,48,SWP_NOACTIVATE).unwrap();
                    let obscured=find(255,33);
                    let foreground=GetForegroundWindow();
                    native.keep_above_top_bar(bounds,Some((target,1.5)));
                    let clickable=find(255,33);
                    let outside=find(40,33);
                    let foreground_after=GetForegroundWindow();

                    SetWindowPos(cover.0,HWND_TOPMOST,0,0,0,0,flags).unwrap();
                    let obscured_again=find(255,33);
                    native.keep_above_top_bar(bounds,Some((target,1.5)));
                    let clickable_again=find(255,33);
                    native.update(region,empty,None,None,None,false,1.5,false,false,None,&[]);
                    let dismissed=find(255,33);
                    *hit().lock().unwrap_or_else(|e|e.into_inner())=saved.clone();

                    assert!(short_bar_stayed_above,"通知按 150% 换成物理坐标后没有被短顶栏挡住，层级应保持");
                    assert_eq!(obscured,cover.0,"顶栏在前时按钮被挡，兼容渲染={layered}，紧凑通知={compact}");
                    assert_eq!(clickable,island.0,"恢复层级后应命中负责交互的主窗口，兼容渲染={layered}，紧凑通知={compact}");
                    assert_eq!(outside,cover.0,"通知外仍应命中任务栏");
                    assert_eq!(foreground_after,foreground,"恢复通知的交互不能抢走焦点");
                    assert_eq!(obscured_again,cover.0,"任务栏重新置顶后应再次形成遮挡");
                    assert_eq!(clickable_again,island.0,"同一条通知应能恢复二次遮挡");
                    assert_eq!(dismissed,cover.0,"通知关闭后原位置应恢复点穿");
                }
            }
        }
    }

    #[test]
    fn expanding_raises_the_island_without_activating_it(){
        let _guard=NATIVE_STATE_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        struct TestWindow(HWND);
        impl Drop for TestWindow {fn drop(&mut self){unsafe{let _=DestroyWindow(self.0);}}}
        unsafe fn above(first:HWND,second:HWND)->bool {
            let mut current=first;
            while let Ok(next)=GetWindow(current,GW_HWNDNEXT){
                if next==second{return true;}
                current=next;
            }
            false
        }
        unsafe {
            // 窗口在屏幕外可见，才能验证实际桌面层级；不激活，也不遮挡用户桌面。
            let create=||TestWindow(CreateWindowExW(WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW|WS_EX_TOPMOST,windows::core::w!("STATIC"),windows::core::w!(""),WS_POPUP|WS_VISIBLE,-10000,-10000,416,140,None,None,None,None).unwrap());
            let island=create();let cover=create();
            let flags=SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE;
            apply_style(island.0,false,false);
            SetWindowPos(cover.0,HWND_TOPMOST,0,0,0,0,flags).unwrap();
            assert!(above(cover.0,island.0),"先复现其他窗口盖住岛体");
            let foreground=GetForegroundWindow();
            let saved=hit().lock().unwrap_or_else(|e|e.into_inner()).clone();
            let mut native=Window{hwnd:island.0,capture_exclusion:Default::default(),crop:Crop::default(),layering:Layering::Pending,region:(0,0,0,0),expanded:false,hooks:Default::default(),browser_state:(None,PollClock::now()),drag_capture:DragCapture::default(),glass:None,frost:backplate::Frost::for_test(false),opaque_surface:false,outline:ShapeAlpha::default()};
            let update=|native:&mut Window,expanded|native.update((0.0,0.0,416.0,140.0),(0.0,0.0,416.0,140.0),None,None,None,false,1.0,false,expanded,None,&[]);
            update(&mut native,true);
            assert!(above(island.0,cover.0),"展开时必须重新抬高实际窗口层级，不能只检查置顶标记");
            assert_eq!(GetForegroundWindow(),foreground,"悬停展开不能抢走当前应用的输入焦点");
            SetWindowPos(cover.0,HWND_TOPMOST,0,0,0,0,flags).unwrap();
            update(&mut native,true);
            assert!(above(cover.0,island.0),"展开后不能每帧与其他弹窗争抢层级");
            update(&mut native,false);
            assert!(above(cover.0,island.0),"收起时不抬高层级");
            // 模拟只剩置顶标记、实际顺序落在普通窗口后面的情况。
            SetWindowPos(island.0,HWND_NOTOPMOST,0,0,0,0,flags).unwrap();
            SetWindowPos(cover.0,HWND_NOTOPMOST,0,0,0,0,flags).unwrap();
            SetWindowLongPtrW(island.0,GWL_EXSTYLE,GetWindowLongPtrW(island.0,GWL_EXSTYLE)|WS_EX_TOPMOST.0 as isize);
            assert!(above(cover.0,island.0));
            update(&mut native,true);
            assert!(above(island.0,cover.0),"再次展开也必须恢复实际置顶顺序");
            assert_eq!(GetForegroundWindow(),foreground);
            *hit().lock().unwrap_or_else(|e|e.into_inner())=saved;
        }
    }

    #[test]
    fn file_drag_expands_region_only_when_capture_is_active(){
        let island=(230,0,410,42);let zone=(110,0,530,120);
        assert_eq!(file_drag_region(island,Some(zone),false),island,"普通悬停不扩大原生区域");
        assert_eq!(file_drag_region(island,Some(zone),true),zone,"拖入感应区应覆盖岛下方");
        assert_eq!(file_drag_region(island,None,true),island,"关闭中转站或隐藏岛时不接收外围拖放");
        let expanded=(64,0,576,220);
        assert_eq!(file_drag_region(expanded,Some(zone),true),expanded,"展开后的文件区不应被感应区裁掉");
    }

    #[test]
    fn crop_readback_failure_restores_full_canvas_and_hit_coordinates() {
        use windows::Win32::Graphics::Gdi::GetWindowRgnBox;
        let _guard=NATIVE_STATE_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        let saved=hit().lock().unwrap_or_else(|e|e.into_inner()).clone();
        unsafe {
            let full=RECT{left:0,top:0,right:600,bottom:300};
            let compact=RECT{left:135,top:9,right:225,bottom:54};
            let canvas=RECT{left:-11000,top:-10000,right:-10400,bottom:-9700};
            let hwnd=CreateWindowExW(WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE,windows::core::w!("STATIC"),None,WS_POPUP,
                canvas.left+compact.left,canvas.top+compact.top,compact.right-compact.left,compact.bottom-compact.top,
                None,None,None,None).unwrap();
            let clip=CreateRectRgn(0,0,90,45);
            assert_ne!(SetWindowRgn(hwnd,clip,false),0);
            let mut native=Window{hwnd,capture_exclusion:Default::default(),
                crop:Crop{full:Some(full),applied:Some(compact),supported:true,managed_surface:true,front:Front{ready:true,..Default::default()},..Default::default()},
                layering:Layering::Pending,region:(0,0,90,45),expanded:false,hooks:Default::default(),
                browser_state:(None,PollClock::now()),drag_capture:Default::default(),glass:None,frost:backplate::Frost::for_test(false),opaque_surface:false,outline:ShapeAlpha::default()};
            let body=eframe::egui::Rect::from_min_max(eframe::egui::pos2(48.0,12.0),eframe::egui::pos2(248.0,138.0));
            native.request_crop(Some(body),true);
            // 没有可读的 OpenGL 前缓冲，展开时仍须恢复完整画布。
            let bounds=(body.left(),body.top(),body.width(),body.height());
            let (repaint,timings)=native.update(bounds,bounds,None,None,None,false,1.5,false,true,None,&[]);
            let mut actual=RECT::default();
            GetWindowRect(hwnd,&mut actual).unwrap();
            let mut region=RECT::default();
            GetWindowRgnBox(hwnd,&mut region);
            let hit_at_panel=inside_hit(360,190);
            let offset=native.paint_offset();
            let supported=native.supports_compact_bounds();
            drop(native);
            DestroyWindow(hwnd).unwrap();
            *hit().lock().unwrap_or_else(|e|e.into_inner())=saved;

            assert_eq!(actual,canvas);
            assert_eq!(region,RECT{left:72,top:18,right:372,bottom:207});
            assert!(hit_at_panel,"面板右下角应使用完整画布的物理坐标");
            assert_eq!(offset,Some([0,0]));
            assert!(!supported);
            assert_eq!(repaint,Some(Duration::ZERO));
            assert_eq!(timings.elapsed(Phase::Bridge),Duration::ZERO);
            assert_eq!(timings.elapsed(Phase::Flush),Duration::ZERO);
        }
    }

    #[test]
    fn file_capture_below_the_island_still_returns_click_through(){
        let _guard=NATIVE_STATE_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        unsafe {
            let saved=std::mem::replace(&mut *hit().lock().unwrap_or_else(|e|e.into_inner()),vec![(230,0,410,42)]);
            let hwnd=CreateWindowExW(WS_EX_NOACTIVATE,windows::core::w!("STATIC"),windows::core::w!(""),WS_POPUP,0,0,640,270,None,None,None,None).unwrap();
            SetWindowSubclass(hwnd,Some(subclass),SUBCLASS_ID,0).unwrap();
            let region=file_drag_region((230,0,410,42),Some((110,0,530,120)),true);
            let rgn=CreateRectRgn(region.0,region.1,region.2,region.3);assert_ne!(SetWindowRgn(hwnd,rgn,false),0);
            let mut rect=RECT::default();GetWindowRect(hwnd,&mut rect).unwrap();
            let point=|x:i32,y:i32|LPARAM((((rect.top+y) as u32)<<16|((rect.left+x) as u16 as u32)) as isize);
            assert_eq!(SendMessageW(hwnd,WM_NCHITTEST,WPARAM(0),point(500,80)).0,HTTRANSPARENT as isize,"感应区中的普通点击仍须穿透");
            assert_eq!(SendMessageW(hwnd,WM_NCHITTEST,WPARAM(0),point(320,15)).0,HTCLIENT as isize,"岛体本身仍可交互");
            let _=DestroyWindow(hwnd);*hit().lock().unwrap_or_else(|e|e.into_inner())=saved;
        }
    }

    #[test]
    fn passive_strip_yields_native_hits_and_expanded_panel_takes_them_back(){
        let _guard=NATIVE_STATE_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        unsafe {
            let create=||CreateWindowExW(WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE|WS_EX_TOPMOST,windows::core::w!("BUTTON"),windows::core::w!(""),WS_POPUP|WS_VISIBLE,80,80,80,32,None,None,None,None).unwrap();
            let tab=create();
            let island=create();
            let mut native=Window{hwnd:island,capture_exclusion:Default::default(),crop:Crop::default(),layering:Layering::Pending,region:(0,0,0,0),expanded:false,hooks:Default::default(),browser_state:(None,PollClock::now()),drag_capture:DragCapture::default(),glass:None,frost:backplate::Frost::for_test(false),opaque_surface:false,outline:ShapeAlpha::default()};
            let saved=hit().lock().unwrap_or_else(|e|e.into_inner()).clone();
            let find=|x,y|std::thread::spawn(move||WindowFromPoint(POINT{x,y}).0 as usize).join().unwrap();
            let region=(0.0,0.0,80.0,32.0);
            native.update(region,(0.0,0.0,0.0,0.0),None,None,None,false,1.0,false,false,None,&[]);
            let center=find(120,84);
            let margin=find(130,96);
            native.update(region,region,None,None,None,false,1.0,false,true,None,&[]);
            let panel=find(120,84);
            drop(native);
            let _=DestroyWindow(island);
            let _=DestroyWindow(tab);
            *hit().lock().unwrap_or_else(|e|e.into_inner())=saved;
            assert_eq!((center,margin),(tab.0 as usize,tab.0 as usize),"细条中心和透明留白都应命中下层窗口");
            assert_eq!(panel,island.0 as usize,"展开后面板应恢复命中");
        }
    }

    #[test]
    fn source_disks_are_the_only_clickable_attachments_in_native_windows() {
        use crate::activity_indicators::{layout,Form};
        use eframe::egui::{pos2,vec2,Rect};
        let _guard=NATIVE_STATE_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        let saved=hit().lock().unwrap_or_else(|e|e.into_inner()).clone();
        let saved_circles=circle_hits().lock().unwrap_or_else(|e|e.into_inner()).clone();
        unsafe {
            let hwnd=CreateWindowExW(WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW,windows::core::w!("BUTTON"),
                windows::core::w!(""),WS_POPUP,-7200,-4800,960,480,None,None,None,None).unwrap();
            SetWindowSubclass(hwnd,Some(subclass),SUBCLASS_ID,0).unwrap();
            let mut native=Window{hwnd,capture_exclusion:Default::default(),crop:Crop::default(),layering:Layering::Pending,
                region:(0,0,0,0),expanded:false,hooks:Default::default(),
                browser_state:(None,PollClock::now()),drag_capture:DragCapture::default(),glass:None,frost:backplate::Frost::for_test(false),opaque_surface:false,outline:ShapeAlpha::default()};
            let screen=Rect::from_min_size(pos2(0.,0.),vec2(600.,280.));
            let mut observed=Vec::new();
            for scale in [1.,1.25,1.5,2.] {
                for (form,size) in [(Form::Strip,vec2(44.,4.5)),(Form::Capsule,vec2(160.,30.)),(Form::Card,vec2(300.,155.))] {
                    let panel=Rect::from_center_size(pos2(240.,10.+size.y*0.5),size);
                    let geometry=layout(panel,panel,screen,crate::model::Dock::Top,form,true,7,1.,2);
                    let circles=geometry.sources.iter().map(|s|s.bounds).collect::<Vec<_>>();
                    let body=if form==Form::Strip {(0.,0.,0.,0.)} else {(panel.left(),panel.top(),panel.width(),panel.height())};
                    native.update((0.,0.,screen.width(),screen.height()),body,None,None,None,false,scale,false,form==Form::Card,None,&circles);
                    let mut actual=RECT::default();
                    GetWindowRect(hwnd,&mut actual).unwrap();
                    let query=|pos:eframe::egui::Pos2|{
                        let x=actual.left+(pos.x*scale).round() as i32;
                        let y=actual.top+(pos.y*scale).round() as i32;
                        let point=LPARAM(((y as u16 as u32)<<16 | x as u16 as u32) as isize);
                        SendMessageW(hwnd,WM_NCHITTEST,WPARAM(0),point).0
                    };
                    for light in geometry.lights(){observed.push((scale,form,"dot",query(light.bounds.center()),HTTRANSPARENT));}
                    for (index,circle) in circles.into_iter().enumerate() {
                        observed.push((scale,form,"source center",query(circle.center()),HTCLIENT as i32));
                        observed.push((scale,form,"source corner",query(circle.min+vec2(1.,1.)),HTTRANSPARENT));
                        if index==0 || form==Form::Card {
                            observed.push((scale,form,"gap",query(pos2((panel.right()+circle.left())*0.5,circle.center().y)),HTTRANSPARENT));
                        }
                    }
                }
            }
            drop(native);
            DestroyWindow(hwnd).unwrap();
            *hit().lock().unwrap_or_else(|e|e.into_inner())=saved;
            *circle_hits().lock().unwrap_or_else(|e|e.into_inner())=saved_circles;
            for (scale,form,part,actual,expected) in observed {
                assert_eq!(actual,expected as isize,"{scale} {form:?} {part}");
            }
        }
    }

    #[test]
    fn right_notice_keeps_empty_space_below_the_main_bar_click_through(){
        let _guard=NATIVE_STATE_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        let saved=std::mem::replace(&mut *hit().lock().unwrap_or_else(|e|e.into_inner()),vec![(100,0,400,30),(372,0,760,96)]);
        assert!(inside_hit(600,70));assert!(inside_hit(200,15));assert!(!inside_hit(200,70));
        *hit().lock().unwrap_or_else(|e|e.into_inner())=saved;
    }

    #[test]
    fn activation_keeps_focus_messages_but_suppresses_nonclient_paint(){
        #[derive(Default)]
        struct Capture{activation:Vec<(usize,isize)>,paint:u32}
        unsafe extern "system" fn observe(hwnd:HWND,msg:u32,wp:WPARAM,lp:LPARAM,_id:usize,data:usize)->LRESULT{
            let capture=&mut *(data as *mut Capture);
            if msg==WM_NCACTIVATE{capture.activation.push((wp.0,lp.0));}
            if msg==WM_NCPAINT{capture.paint+=1;return LRESULT(0);}
            DefSubclassProc(hwnd,msg,wp,lp)
        }
        unsafe{
            let mut capture=Capture::default();
            let hwnd=CreateWindowExW(WS_EX_NOACTIVATE,windows::core::w!("STATIC"),windows::core::w!(""),WS_POPUP,0,0,100,50,None,None,None,None).unwrap();
            SetWindowSubclass(hwnd,Some(observe),SUBCLASS_ID+2,&mut capture as *mut Capture as usize).unwrap();
            SetWindowSubclass(hwnd,Some(subclass),SUBCLASS_ID,0).unwrap();
            for active in [1,0]{let result=SendMessageW(hwnd,WM_NCACTIVATE,WPARAM(active),LPARAM(0));if active==0{assert_ne!(result.0,0,"仍须允许切换到其他窗口");}}
            SendMessageW(hwnd,WM_NCPAINT,WPARAM(1),LPARAM(0));
            let _=DestroyWindow(hwnd);
            assert_eq!(capture.activation,[(1,-1),(0,-1)],"仍需通知窗口框架焦点变化，同时阻止系统重画顶边");
            assert_eq!(capture.paint,0,"透明岛体不能交给系统绘制非客户区");
        }
    }

    #[test]
    fn editing_mode_does_not_recalculate_the_native_window_frame(){
        unsafe extern "system" fn count_frame(hwnd:HWND,msg:u32,wp:WPARAM,lp:LPARAM,_id:usize,data:usize)->LRESULT {
            if msg==WM_NCCALCSIZE {*(data as *mut u32)+=1;}
            DefSubclassProc(hwnd,msg,wp,lp)
        }
        struct TestWindow(HWND);
        impl Drop for TestWindow {fn drop(&mut self){unsafe{let _=DestroyWindow(self.0);}}}
        unsafe {
            let mut count=0u32;
            // 与实际岛体一样，从已置顶窗口验证输入状态切换。
            let window=TestWindow(CreateWindowExW(WS_EX_NOACTIVATE|WS_EX_TOPMOST,windows::core::w!("STATIC"),windows::core::w!(""),WS_POPUP,0,0,100,50,None,None,None,None).unwrap());
            SetWindowSubclass(window.0,Some(count_frame),SUBCLASS_ID+1,&mut count as *mut u32 as usize).unwrap();
            apply_style(window.0,false,false);count=0;
            for editing in [true,false,true,false] {apply_style(window.0,editing,false);}
            apply_style(window.0,false,true);
            assert_eq!(count,0,"添加和退出输入时不应触发原生边框重算，避免顶端白条闪现");
            assert_ne!(GetWindowLongPtrW(window.0,GWL_EXSTYLE)&WS_EX_TOPMOST.0 as isize,0,"仍应保持岛体置顶");
        }
    }

    #[test]
    fn mouse_click_keeps_overlay_inactive_except_when_editing() {
        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) { unsafe { let _ = DestroyWindow(self.0); } }
        }
        unsafe {
            let window = TestWindow(CreateWindowExW(
                WS_EX_NOACTIVATE, windows::core::w!("STATIC"), windows::core::w!(""),
                WS_POPUP, 0, 0, 100, 50, None, None, None, None,
            ).unwrap());
            SetWindowSubclass(window.0, Some(subclass), SUBCLASS_ID, 0).unwrap();
            let click = LPARAM(((WM_LBUTTONDOWN << 16) | HTCLIENT) as isize);
            assert_eq!(SendMessageW(window.0, WM_MOUSEACTIVATE, WPARAM(0), click).0, MA_NOACTIVATE as isize);
            let style = GetWindowLongPtrW(window.0, GWL_EXSTYLE);
            SetWindowLongPtrW(window.0, GWL_EXSTYLE, style & !(WS_EX_NOACTIVATE.0 as isize));
            assert_eq!(SendMessageW(window.0, WM_MOUSEACTIVATE, WPARAM(0), click).0, MA_ACTIVATE as isize);
        }
    }
}
