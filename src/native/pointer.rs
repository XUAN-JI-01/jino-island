//! Desktop and canvas coordinates meet only at these boundaries. Polling requests one frame per gesture; a sleeping window owns no worker reference.
use super::*;
type Bounds = (i32, i32, i32, i32);
#[inline]
pub(super) fn contains((l, t, r, b): Bounds, (x, y): (i32, i32)) -> bool {
    x >= l && x < r && y >= t && y < b
}
fn in_rect(r: RECT, p: POINT) -> bool {
    contains((r.left, r.top, r.right, r.bottom), (p.x, p.y))
}
fn delta(p: POINT, reference: (i32, i32)) -> (i32, i32) {
    (
        p.x.saturating_sub(reference.0),
        p.y.saturating_sub(reference.1),
    )
}
pub(super) fn inside_hit(x: i32, y: i32) -> bool {
    let point = (x, y);
    if hit()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .any(|&r| contains(r, point))
    {
        return true;
    }
    circle_hits()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .any(|&r| {
            if !contains(r, point) {
                return false;
            }
            let (l, t, right, bottom) = (
                i128::from(r.0),
                i128::from(r.1),
                i128::from(r.2),
                i128::from(r.3),
            );
            let dx = 2 * i128::from(x) + 1 - l - right;
            let dy = 2 * i128::from(y) + 1 - t - bottom;
            let diameter = (right - l).min(bottom - t);
            dx * dx + dy * dy <= diameter * diameter
        })
}
pub(super) fn file_drag_region(r: Bounds, zone: Option<Bounds>, capture: bool) -> Bounds {
    if !capture {
        return r;
    }
    zone.map_or(r, |(l, t, right, bottom)| {
        (l.min(r.0), t.min(r.1), right.max(r.2), bottom.max(r.3))
    })
}
#[derive(Default)]
pub(super) struct DragCapture {
    origin: Option<(i32, i32)>,
    moved: bool,
}
impl DragCapture {
    pub(super) fn update(
        &mut self,
        down: bool,
        p: Option<(i32, i32)>,
        area: Option<Bounds>,
        threshold: (i32, i32),
    ) -> bool {
        let Some((point, zone)) = p.zip(area).filter(|_| down) else {
            self.origin = None;
            self.moved = false;
            return false;
        };
        let anchor = *self.origin.get_or_insert(point);
        let displacement = [point.0.abs_diff(anchor.0), point.1.abs_diff(anchor.1)];
        self.moved |= displacement[0] > threshold.0.max(0) as u32
            || displacement[1] > threshold.1.max(0) as u32;
        self.moved && contains(zone, point) && !contains(zone, anchor)
    }
}
#[derive(Default, Clone, Copy)]
pub(super) struct PointerWake {
    pub(super) canvas: Option<RECT>,
    pub(super) pill_edge: Option<RECT>,
    pub(super) outside_hover_cursor: Option<(i32, i32)>,
    pub(super) face: Option<(crate::app::GazeWatch, (i32, i32), f32)>,
}
impl PointerWake {
    fn gaze(self, p: POINT) -> Option<(crate::app::GazeWatch, eframe::egui::Vec2)> {
        let (gaze, old, scale) = self.face?;
        if scale <= 0. || !scale.is_finite() {
            return None;
        }
        let dx = (i64::from(p.x) - i64::from(old.0)) as f32;
        let dy = (i64::from(p.y) - i64::from(old.1)) as f32;
        Some((gaze, eframe::egui::vec2(dx, dy) / scale))
    }
    pub(super) fn samples_gestures(self, p: POINT) -> bool {
        self.gaze(p)
            .is_some_and(|(face, step)| face.senses_near(step))
    }
    pub(super) fn face_moved(self, p: POINT) -> bool {
        self.gaze(p).is_some_and(|(face, step)| face.moved_by(step))
    }
    pub(super) fn pill_edge_contains(self, p: POINT) -> bool {
        self.canvas
            .zip(self.pill_edge)
            .is_some_and(|(canvas, edge)| {
                let (x, y) = delta(p, (canvas.left, canvas.top));
                in_rect(edge, POINT { x, y })
            })
    }
}
pub(super) fn collapsed_pill_edge(
    hit: eframe::egui::Rect,
    scale: f32,
    dock: crate::model::Dock,
) -> Option<RECT> {
    if dock.is_side() || !hit.is_finite() || !hit.is_positive() || !scale.is_finite() || scale <= 0.
    {
        return None;
    }
    let depth = hit.height().min(crate::app::PILL_GAP);
    let top = if dock == crate::model::Dock::Bottom {
        hit.bottom() - depth
    } else {
        hit.top()
    };
    let px = |x: f32| (x * scale).round() as i32;
    Some(RECT {
        left: px(hit.left()),
        right: px(hit.right()),
        top: px(top),
        bottom: px(top + depth),
    })
}
#[derive(Default)]
struct Tracking {
    pressed: bool,
    last_pointer: Option<POINT>,
    strip_point: Option<(i32, i32)>,
    at_edge: bool,
}
impl Tracking {
    fn changed(&mut self, down: bool, p: POINT, wake: PointerWake) -> (bool, bool) {
        let moved = self.last_pointer.replace(p).is_some_and(|old| old != p);
        let edge = !down && wake.pill_edge_contains(p);
        let released = std::mem::replace(&mut self.pressed, down) && !down;
        let entering = edge && !self.at_edge;
        self.at_edge = edge;
        let look = moved && wake.face_moved(p);
        let departed = wake
            .outside_hover_cursor
            .is_some_and(|old| old != (p.x, p.y));
        (
            released || entering || look || departed,
            !down && moved && wake.samples_gestures(p),
        )
    }
}
pub(super) fn watch_drag(hwnd: HWND, ctx: eframe::egui::Context, shared: Arc<Mutex<PointerWake>>) {
    let handle = hwnd.0 as usize;
    let watch = Arc::downgrade(&shared);
    let _ = std::thread::Builder::new()
        .name("dabai-native-pointer".into())
        .spawn(move || {
            let hwnd = HWND(handle as *mut _);
            let mut state = Tracking::default();
            let mut fast = Instant::now();
            let mut delay = Duration::from_millis(80);
            loop {
                std::thread::sleep(delay);
                let Some(view) = watch.upgrade() else {
                    break;
                };
                let wake = *view.lock().unwrap_or_else(|p| p.into_inner());
                drop(view);
                let now = Instant::now();
                unsafe {
                    if !IsWindow(hwnd).as_bool() {
                        break;
                    }
                    let down = GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0
                        || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0;
                    let passive =
                        GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TRANSPARENT.0 as isize != 0;
                    let interested = down
                        || state.pressed
                        || passive
                        || wake.pill_edge.is_some()
                        || wake.outside_hover_cursor.is_some()
                        || wake.face.is_some();
                    if !interested {
                        state = Tracking::default();
                        delay = Duration::from_millis(160);
                        continue;
                    }
                    let mut pointer = POINT::default();
                    if GetCursorPos(&mut pointer).is_err() {
                        state = Tracking::default();
                        delay = Duration::from_millis(240);
                        continue;
                    }
                    let (mut paint, quick) = state.changed(down, pointer, wake);
                    if quick {
                        fast = now + Duration::from_millis(320);
                    }
                    delay = Duration::from_millis(if now < fast { 24 } else { 80 });
                    if down || passive {
                        let mut frame = RECT::default();
                        if GetWindowRect(hwnd, &mut frame).is_ok() {
                            if down {
                                paint |= in_rect(wake.canvas.unwrap_or(frame), pointer);
                                state.strip_point = None;
                            } else if in_rect(frame, pointer) {
                                let relative = delta(pointer, (frame.left, frame.top));
                                if state.strip_point.replace(relative) != Some(relative) {
                                    let mut box_ = RECT::default();
                                    windows::Win32::Graphics::Gdi::GetWindowRgnBox(hwnd, &mut box_);
                                    paint |= contains(
                                        (box_.left, box_.top, box_.right, box_.bottom),
                                        relative,
                                    );
                                }
                            } else {
                                state.strip_point = None;
                            }
                        }
                    } else {
                        state.strip_point = None;
                    }
                    if paint {
                        ctx.request_repaint_of(eframe::egui::ViewportId::ROOT);
                    }
                }
            }
        });
}
