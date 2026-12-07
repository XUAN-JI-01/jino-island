//! Contour and indexed triangle meshes for a panel attached to a monitor edge.
//! One row of vertices is shared by the strips above and below it. Gradients and optical
//! highlights interpolate over the same triangles and use a one-pixel exterior fringe.
use crate::model::Dock;
use eframe::egui::{self, Color32, Pos2, Rect, Vec2};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeMap {
    dock: Dock,
    edge: f32,
}
impl EdgeMap {
    pub const TOP: Self = Self {
        dock: Dock::Top,
        edge: 0.,
    };
    pub fn of(bounds: Rect, dock: Dock) -> (Self, Rect) {
        let size = bounds.size();
        let (edge, origin, local_size) = match dock {
            Dock::Top => return (Self::TOP, bounds),
            Dock::Left => (bounds.left(), bounds.top(), Vec2::new(size.y, size.x)),
            Dock::Right => (bounds.right(), bounds.top(), Vec2::new(size.y, size.x)),
            Dock::Bottom => (bounds.bottom(), bounds.left(), size),
        };
        (
            Self { dock, edge },
            Rect::from_min_size(Pos2::new(origin, 0.), local_size),
        )
    }
    pub fn apply(self, p: Pos2) -> Pos2 {
        match self.dock {
            Dock::Top => p,
            Dock::Left => Pos2::new(self.edge + p.y, p.x),
            Dock::Bottom => Pos2::new(p.x, self.edge - p.y),
            Dock::Right => Pos2::new(self.edge - p.y, p.x),
        }
    }
}

type Row = (f32, f32, f32);
#[derive(Clone, Copy)]
struct Panel {
    local: Rect,
    orientation: EdgeMap,
    wing: f32,
    shoulder: f32,
    corner: f32,
}
impl Panel {
    fn new(bounds: Rect, orientation: Dock, wing: f32, shoulder: f32, corner: f32) -> Self {
        let (orientation, local) = EdgeMap::of(bounds, orientation);
        Self {
            local,
            orientation,
            wing,
            shoulder,
            corner,
        }
    }
    fn rows(self) -> Vec<Row> {
        let box_ = self.local;
        if box_.height() <= 0. || box_.width() <= 0. {
            return Vec::new();
        }
        let depth = self
            .shoulder
            .min(box_.height() * 0.5)
            .max(0.5)
            .min(box_.height());
        let radius = self.corner.clamp(0., 0.5 * box_.height().min(box_.width()));
        let mut out = Vec::with_capacity(36);
        for step in 0..=14 {
            let t = step as f32 / 14.;
            let wing = self.wing * (1. - t).powf(2.4);
            out.push((
                box_.top() + depth * t,
                box_.left() - wing,
                box_.right() + wing,
            ));
        }
        let tangent = box_.bottom() - radius;
        if tangent > box_.top() + depth {
            out.push((tangent, box_.left(), box_.right()));
        }
        if radius > 0. {
            for step in 1..=20 {
                let angle = step as f32 * std::f32::consts::FRAC_PI_2 / 20.;
                let (s, c) = angle.sin_cos();
                out.push((
                    tangent + radius * s,
                    box_.left() + radius * (1. - c),
                    box_.right() - radius * (1. - c),
                ));
            }
        }
        out
    }
    fn outline(self) -> Vec<Pos2> {
        let rows = self.rows();
        (0..2 * rows.len())
            .map(|i| self.orientation.apply(contour_point(&rows, i)))
            .collect()
    }
    fn paint(self, painter: &egui::Painter, from: Color32, to: Color32, span: f32, aa: f32) {
        let key = PaintKey::encode(self, from, to, if from == to { 0. } else { span }, aa);
        let mesh = painter
            .ctx()
            .memory_mut(|mem| mem.caches.cache::<FillCache>().get(key));
        painter.add(egui::Shape::Mesh(mesh));
    }
    fn shadow(self, painter: &egui::Painter, opacity: f32) {
        if opacity <= 0.01 {
            return;
        }
        for (height, weight) in [(10., 0.035), (6.5, 0.05), (3.5, 0.07), (1.5, 0.09)] {
            let horizontal = height * 0.6;
            let larger = Self {
                local: Rect::from_min_max(
                    self.local.min - Vec2::new(horizontal, 0.),
                    self.local.max + Vec2::new(horizontal, height),
                ),
                corner: self.corner + 0.8 * height,
                ..self
            };
            let color = Color32::from_black_alpha((255. * weight * opacity) as u8);
            larger.paint(painter, color, color, 0., height * 0.9);
        }
    }
}

pub fn sections(rect: Rect, flare: f32, flare_h: f32, radius: f32) -> Vec<Row> {
    Panel::new(rect, Dock::Top, flare, flare_h, radius).rows()
}
pub fn outline_docked(rect: Rect, dock: Dock, flare: f32, flare_h: f32, radius: f32) -> Vec<Pos2> {
    Panel::new(rect, dock, flare, flare_h, radius).outline()
}
pub fn outline(rect: Rect, flare: f32, flare_h: f32, radius: f32) -> Vec<Pos2> {
    outline_docked(rect, Dock::Top, flare, flare_h, radius)
}
#[allow(clippy::too_many_arguments)]
pub fn fill_gradient_docked(
    painter: &egui::Painter,
    rect: Rect,
    dock: Dock,
    flare: f32,
    flare_h: f32,
    radius: f32,
    top: Color32,
    bottom: Color32,
    span: f32,
    feather: f32,
) {
    Panel::new(rect, dock, flare, flare_h, radius).paint(painter, top, bottom, span, feather);
}
#[allow(clippy::too_many_arguments)]
pub fn fill_gradient(
    painter: &egui::Painter,
    rect: Rect,
    flare: f32,
    flare_h: f32,
    radius: f32,
    top: Color32,
    bottom: Color32,
    span: f32,
    feather: f32,
) {
    fill_gradient_docked(
        painter,
        rect,
        Dock::Top,
        flare,
        flare_h,
        radius,
        top,
        bottom,
        span,
        feather,
    );
}
#[allow(clippy::too_many_arguments)]
pub fn fill_docked(
    painter: &egui::Painter,
    rect: Rect,
    dock: Dock,
    flare: f32,
    flare_h: f32,
    radius: f32,
    color: Color32,
    feather: f32,
) {
    Panel::new(rect, dock, flare, flare_h, radius).paint(painter, color, color, 0., feather);
}
pub fn fill(
    painter: &egui::Painter,
    rect: Rect,
    flare: f32,
    flare_h: f32,
    radius: f32,
    color: Color32,
    feather: f32,
) {
    fill_docked(
        painter,
        rect,
        Dock::Top,
        flare,
        flare_h,
        radius,
        color,
        feather,
    );
}
pub fn shadow_docked(
    painter: &egui::Painter,
    rect: Rect,
    dock: Dock,
    flare: f32,
    flare_h: f32,
    radius: f32,
    strength: f32,
) {
    Panel::new(rect, dock, flare, flare_h, radius).shadow(painter, strength);
}
pub fn shadow(
    painter: &egui::Painter,
    rect: Rect,
    flare: f32,
    flare_h: f32,
    radius: f32,
    strength: f32,
) {
    shadow_docked(painter, rect, Dock::Top, flare, flare_h, radius, strength);
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct PaintKey {
    params: [u32; 10],
    side: u8,
    from: Color32,
    to: Color32,
}
impl PaintKey {
    fn encode(p: Panel, from: Color32, to: Color32, span: f32, aa: f32) -> Self {
        let r = p.local;
        let side = match p.orientation.dock {
            Dock::Top => 0,
            Dock::Left => 1,
            Dock::Right => 2,
            Dock::Bottom => 3,
        };
        Self {
            params: [
                r.min.x,
                r.min.y,
                r.max.x,
                r.max.y,
                p.wing,
                p.shoulder,
                p.corner,
                span,
                aa,
                p.orientation.edge,
            ]
            .map(f32::to_bits),
            side,
            from,
            to,
        }
    }
}
type FillCache = egui::cache::FrameCache<Arc<egui::Mesh>, Build>;
#[derive(Default)]
struct Build;
impl egui::cache::ComputerMut<PaintKey, Arc<egui::Mesh>> for Build {
    fn compute(&mut self, key: PaintKey) -> Arc<egui::Mesh> {
        let [x, y, r, b, wing, shoulder, corner, span, aa, edge] = key.params.map(f32::from_bits);
        let rect = Rect::from_min_max(Pos2::new(x, y), Pos2::new(r, b));
        let map = EdgeMap {
            dock: [Dock::Top, Dock::Left, Dock::Right, Dock::Bottom][key.side as usize],
            edge,
        };
        let mesh = build_rows(
            &sections(rect, wing, shoulder, corner),
            1,
            aa,
            map,
            &|_, v| {
                if span <= 0. {
                    return key.from;
                }
                let t = ((v - y) / span).clamp(0., 1.);
                let a = key.from.to_array();
                let b = key.to.to_array();
                let [r, g, b, a] = std::array::from_fn(|i| {
                    (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8
                });
                Color32::from_rgba_premultiplied(r, g, b, a)
            },
        );
        Arc::new(mesh)
    }
}
fn contour_point(rows: &[Row], i: usize) -> Pos2 {
    if i < rows.len() {
        let (y, _, right) = rows[i];
        Pos2::new(right, y)
    } else {
        let (y, left, _) = rows[2 * rows.len() - 1 - i];
        Pos2::new(left, y)
    }
}

fn miter(before: Option<Vec2>, after: Option<Vec2>) -> Vec2 {
    let perpendicular = |v: Vec2| Vec2::new(v.y, -v.x).normalized();
    let left = before.filter(|v| v.length_sq() > 1e-12).map(perpendicular);
    let right = after.filter(|v| v.length_sq() > 1e-12).map(perpendicular);
    match (left, right) {
        (Some(a), Some(b)) => {
            let sum = a + b;
            let den = sum.dot(b);
            if den > 0.00001 {
                sum / den
            } else {
                b
            }
        }
        (Some(a), None) | (None, Some(a)) => a,
        _ => Vec2::ZERO,
    }
}
#[cfg(test)]
fn edge_normal(points: &[Pos2], i: usize) -> Vec2 {
    let here = points[i];
    miter(
        i.checked_sub(1).map(|j| here - points[j]),
        points.get(i + 1).map(|&p| p - here),
    )
}

fn build_rows(
    rows: &[Row],
    cells: usize,
    aa: f32,
    map: EdgeMap,
    shade: &dyn Fn(f32, f32) -> Color32,
) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    if rows.len() < 2 {
        return mesh;
    }
    let stride = cells + 1;
    let perimeter = 2 * rows.len();
    mesh.vertices.reserve(rows.len() * stride + perimeter);
    mesh.indices
        .reserve(6 * ((rows.len() - 1) * cells + perimeter - 1));
    // Store each colored vertex once. The perimeter reuses these vertices for the interior of
    // the fringe, so the shading routine is not called again along the outline.
    for (row, &(y, left, right)) in rows.iter().enumerate() {
        for column in 0..=cells {
            let x = if column == cells {
                right
            } else {
                left + (right - left) * (column as f32 / cells as f32)
            };
            mesh.colored_vertex(map.apply(Pos2::new(x, y)), shade(x, y));
            if row != 0 && column != 0 {
                let br = (row * stride + column) as u32;
                let tr = br - stride as u32;
                mesh.add_triangle(tr - 1, tr, br);
                mesh.add_triangle(tr - 1, br, br - 1);
            }
        }
    }
    if aa <= 0. {
        return mesh;
    }
    let inside = |i: usize| {
        if i < rows.len() {
            i * stride + cells
        } else {
            (perimeter - 1 - i) * stride
        }
    };
    let outline_start = mesh.vertices.len() as u32;
    for i in 0..perimeter {
        let center = contour_point(rows, i);
        let before = i.checked_sub(1).map(|j| center - contour_point(rows, j));
        let after = (i + 1 < perimeter).then(|| contour_point(rows, i + 1) - center);
        mesh.colored_vertex(
            map.apply(center + aa * miter(before, after)),
            Color32::TRANSPARENT,
        );
        if i != 0 {
            let a = inside(i - 1) as u32;
            let b = inside(i) as u32;
            let out = outline_start + i as u32;
            mesh.add_triangle(a, b, out);
            mesh.add_triangle(a, out, out - 1);
        }
    }
    mesh
}

pub(crate) fn shade_mesh(
    rect: Rect,
    rows: Vec<Row>,
    feather: f32,
    shade: &dyn Fn(f32, f32) -> Color32,
) -> egui::Mesh {
    let mut dense = Vec::with_capacity(rows.len() + (rect.height().max(0.) / 6.).ceil() as usize);
    if let Some(&begin) = rows.first() {
        dense.push(begin);
    }
    for pair in rows.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let splits = ((b.0 - a.0) / 6.).ceil().max(1.) as usize;
        for i in 1..splits {
            let t = i as f32 / splits as f32;
            dense.push((
                a.0 + (b.0 - a.0) * t,
                a.1 + (b.1 - a.1) * t,
                a.2 + (b.2 - a.2) * t,
            ));
        }
        dense.push(b);
    }
    let cells = ((rect.width() / 9.).ceil() as usize).clamp(10, 64);
    build_rows(&dense, cells, feather, EdgeMap::TOP, shade)
}
#[cfg(test)]
fn fill_mesh(
    rect: Rect,
    flare: f32,
    flare_h: f32,
    radius: f32,
    color: Color32,
    feather: f32,
) -> egui::Mesh {
    build_rows(
        &sections(rect, flare, flare_h, radius),
        1,
        feather,
        EdgeMap::TOP,
        &|_, _| color,
    )
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/compat_v305/shape.rs"));
