//! Physical monitor coordinates. Zoom and drawing sizes enter in logical points.
use crate::model::Dock;
#[cfg(windows)]
mod monitors;
#[cfg(windows)]
pub use monitors::connected;
#[cfg(not(windows))]
pub fn connected() -> Vec<Display> {
    Vec::new()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
impl Bounds {
    fn valid(self) -> bool {
        self.left < self.right && self.top < self.bottom
    }
    fn contains(self, (x, y): (i32, i32)) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }
    fn axis(self, vertical: bool) -> (f64, f64) {
        let (a, b) = if vertical {
            (self.top, self.bottom)
        } else {
            (self.left, self.right)
        };
        (f64::from(a), f64::from(b))
    }
}

#[derive(Debug, Clone)]
pub struct Display {
    pub id: String,
    pub label: String,
    pub bounds: Bounds,
    pub work: Bounds,
    pub auto_bottom: usize,
    pub primary: bool,
    pub dpi: u32,
}

pub fn selected<'a>(displays: &'a [Display], id: &str) -> Option<&'a Display> {
    let mut primary = None;
    for display in displays {
        if !id.is_empty() && id == display.id {
            return Some(display);
        }
        if display.primary && primary.is_none() {
            primary = Some(display);
        }
    }
    primary.or_else(|| displays.first())
}
pub fn placement_bounds(display: &Display, avoid_top_bar: bool) -> Bounds {
    let mut area = display.bounds;
    if avoid_top_bar {
        let reserved = i64::from(display.work.top) - i64::from(area.top);
        let height = i64::from(area.bottom) - i64::from(area.top);
        if reserved > 0 && 3 * reserved <= height {
            area.top = display.work.top;
        }
    }
    area
}
impl Display {
    pub fn scale(&self, zoom: f32) -> f32 {
        (self.dpi as f32 / 96.) * zoom
    }
    fn resting_bottom_edge(&self) -> i32 {
        let screen = self.bounds;
        if self.auto_bottom != 0 {
            let hot_zone = (self.scale(1.) * 3.).ceil() as i32;
            return screen.bottom.saturating_sub(hot_zone);
        }
        if self.work.bottom > screen.top && self.work.bottom <= screen.bottom {
            self.work.bottom
        } else {
            screen.bottom
        }
    }
    pub fn bottom_edge(&self) -> i32 {
        let rest = self.resting_bottom_edge();
        #[cfg(windows)]
        if self.auto_bottom != 0 {
            if let Some(top) = monitors::revealed_taskbar(self, rest) {
                return top;
            }
        }
        rest
    }
    fn bottom_bar_overlaps(&self, bar: Bounds) -> bool {
        let bottom = self.resting_bottom_edge();
        self.auto_bottom != 0
            && bar.left < self.bounds.right
            && self.bounds.left < bar.right
            && (self.bounds.top..bottom).contains(&bar.top)
            && bottom <= bar.bottom
    }
    pub fn dock_bounds(&self, dock: Dock, avoid_top_bar: bool) -> Bounds {
        let mut canvas = placement_bounds(self, avoid_top_bar);
        if dock == Dock::Bottom {
            canvas.bottom = self.bottom_edge();
            let pane = self.work;
            if canvas.left <= pane.left && pane.left < pane.right && pane.right <= canvas.right {
                canvas.left = pane.left;
                canvas.right = pane.right;
            }
        }
        canvas
    }
}

pub(crate) fn shared_edge(target: Bounds, from: Bounds, (x, y): (i32, i32)) -> Option<(i32, Dock)> {
    let vertical = (target.top..target.bottom).contains(&y) && (from.top..from.bottom).contains(&y);
    let horizontal =
        (target.left..target.right).contains(&x) && (from.left..from.right).contains(&x);
    match () {
        _ if vertical && from.right == target.left => {
            Some((x.saturating_sub(target.left), Dock::Left))
        }
        _ if vertical && from.left == target.right => {
            Some((target.right.saturating_sub(x), Dock::Right))
        }
        _ if horizontal && from.bottom == target.top => {
            Some((y.saturating_sub(target.top), Dock::Top))
        }
        _ if horizontal && from.top == target.bottom => {
            Some((target.bottom.saturating_sub(y), Dock::Bottom))
        }
        _ => None,
    }
}
pub(crate) fn drag_target<'a>(
    all: &'a [Display],
    previous: &'a Display,
    cursor: (i32, i32),
    zoom: f32,
) -> &'a Display {
    let Some(target) = all.iter().find(|d| d.bounds.contains(cursor)) else {
        return previous;
    };
    if target.id == previous.id {
        return previous;
    }
    match shared_edge(target.bounds, previous.bounds, cursor) {
        Some((distance, _)) if !((distance as f32) >= 16. * target.scale(zoom)) => previous,
        _ => target,
    }
}

pub const ISLAND_HALF_EXTENT: f32 = 240.;
/// Keep the settled allocation while the user changes resident contents. Only grow in
/// coarse steps so an account value or a lyric cannot move the native window.
pub fn horizontal_canvas_width(requested: f32, allocated: f32, available: f32) -> f32 {
    let requested = requested.max(allocated).max(crate::app::WIN_W);
    ((requested / 64.).ceil() * 64.).min(available.floor().max(crate::app::WIN_W))
}

pub fn horizontal_half_extent(width: f32) -> f32 {
    if width > crate::app::WIN_W {
        width * 0.5
    } else {
        ISLAND_HALF_EXTENT
    }
}
fn positive(n: f32) -> bool {
    n > 0. && n.is_finite()
}
fn relative(offset: f32) -> f64 {
    if offset.is_finite() {
        f64::from(offset.clamp(-1., 1.))
    } else {
        0.
    }
}
#[derive(Clone, Copy)]
struct Axis {
    center: f64,
    travel: f64,
}
impl Axis {
    fn new((lo, hi): (f64, f64), radius: f64) -> Self {
        Self {
            center: (lo + hi) * 0.5,
            travel: ((hi - lo) * 0.5 - radius).max(0.),
        }
    }
    fn center_at(self, displacement: f32) -> f64 {
        self.center + self.travel * relative(displacement)
    }
}
pub fn island_origin(m: Bounds, island_width: f32, scale: f32) -> Option<(i32, i32)> {
    if !m.valid() || !positive(island_width) || !positive(scale) {
        return None;
    }
    let axis = Axis::new(m.axis(false), 0.);
    let pixels = (f64::from(island_width) * f64::from(scale)).round();
    Some(((axis.center - pixels * 0.5).round() as i32, m.top))
}
pub fn island_travel(m: Bounds, scale: f32) -> f64 {
    if !positive(scale) {
        return 0.;
    }
    Axis::new(
        m.axis(false),
        f64::from(ISLAND_HALF_EXTENT) * f64::from(scale),
    )
    .travel
}
pub fn island_origin_offset(
    m: Bounds,
    island_width: f32,
    scale: f32,
    offset: f32,
) -> Option<(i32, i32)> {
    let (x, y) = island_origin(m, island_width, scale)?;
    let movement = (relative(offset) * island_travel(m, scale)).round();
    Some(((f64::from(x) + movement) as i32, y))
}
pub fn horizontal_origin(m: Bounds, dock: Dock, scale: f32, offset: f32) -> Option<(i32, i32)> {
    horizontal_origin_for_width(m, dock, scale, offset, crate::app::WIN_W)
}
pub fn horizontal_origin_for_width(
    m: Bounds,
    dock: Dock,
    scale: f32,
    offset: f32,
    width: f32,
) -> Option<(i32, i32)> {
    if !m.valid() || !positive(scale) {
        return None;
    }
    let x = if width > crate::app::WIN_W {
        if !positive(width) {
            return None;
        }
        let radius = f64::from(width) * f64::from(scale) * 0.5;
        (Axis::new(m.axis(false), radius).center_at(offset) - radius).round() as i32
    } else {
        island_origin_offset(m, crate::app::WIN_W, scale, offset)?.0
    };
    let y = if dock == Dock::Bottom {
        m.bottom
            .saturating_sub((crate::app::WIN_H * scale).round() as i32)
    } else {
        m.top
    };
    Some((x, y))
}
pub fn side_origin(
    m: Bounds,
    dock: Dock,
    canvas: (f32, f32),
    half_extent: f32,
    scale: f32,
    offset: f32,
) -> Option<(i32, i32)> {
    if !m.valid()
        || !positive(scale)
        || !positive(canvas.0)
        || !positive(canvas.1)
        || !positive(half_extent)
    {
        return None;
    }
    let center = Axis::new(m.axis(true), f64::from(half_extent * scale)).center_at(offset);
    let y = (center - f64::from(canvas.1 * scale) * 0.5).round() as i32;
    let x = if dock == Dock::Right {
        (f64::from(m.right) - f64::from(canvas.0 * scale)).round() as i32
    } else {
        m.left
    };
    Some((x, y))
}
pub fn shift_slack(m: Bounds, scale: f32, half_extent: f32, offset: f32, dock: Dock) -> (i32, i32) {
    if !m.valid() || !positive(scale) || !positive(half_extent) {
        return (0, 0);
    }
    let axis = Axis::new(
        m.axis(dock.is_side()),
        f64::from(half_extent) * f64::from(scale),
    );
    let p = relative(offset);
    (
        (axis.travel * (1. + p)).floor() as i32,
        (axis.travel * (1. - p)).floor() as i32,
    )
}
pub fn hide_for_fullscreen(
    enabled: bool,
    fullscreen: Option<Bounds>,
    island: Option<Bounds>,
) -> bool {
    enabled && fullscreen.is_some_and(|screen| Some(screen) == island)
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/compat_v305/display_layout.rs"
));
