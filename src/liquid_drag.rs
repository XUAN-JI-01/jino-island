//! Screen-edge attachment in logical points. The strand lives inside the ordinary island
//! surface; only travel beyond the strand's reach moves the native window away from the edge.
use crate::model::Dock;
use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, Vec2};

pub(crate) const REACH: f32 = 72.0;
const SNAP_TIME: f32 = 0.24;

pub(crate) fn inward(dock: Dock) -> Vec2 {
    match dock {
        Dock::Top => Vec2::Y,
        Dock::Bottom => -Vec2::Y,
        Dock::Left => Vec2::X,
        Dock::Right => -Vec2::X,
    }
}

pub(crate) fn tangent(dock: Dock) -> Vec2 {
    if dock.is_side() {
        Vec2::Y
    } else {
        Vec2::X
    }
}

pub(crate) fn depth(point: Vec2, size: Vec2, dock: Dock) -> f32 {
    match dock {
        Dock::Top => point.y,
        Dock::Bottom => size.y - point.y,
        Dock::Left => point.x,
        Dock::Right => size.x - point.x,
    }
}

/// Ties stay on the current edge, including in the corner of two adjoining monitors.
pub(crate) fn nearest(point: Vec2, size: Vec2, bottom_inset: f32, current: Dock) -> Dock {
    let distance = |dock| {
        (depth(point, size, dock)
            - if dock == Dock::Bottom {
                bottom_inset
            } else {
                0.0
            })
        .max(0.0)
    };
    Dock::ALL.into_iter().fold(current, |best, dock| {
        if distance(dock) < distance(best) {
            dock
        } else {
            best
        }
    })
}

#[derive(Default)]
pub(crate) struct Pull {
    normal: f32,
    along: f32,
    shear: f32,
    broken: bool,
    settling: Option<(f32, f32, f32)>,
}

impl Pull {
    pub(crate) fn follow(&mut self, normal: f32, along: f32, shear: f32, switched: bool) {
        self.settling = None;
        self.normal = normal.max(0.0);
        self.along = along;
        self.broken |= switched || self.normal.hypot(shear * 0.75) >= REACH;
        self.shear = shear;
    }

    pub(crate) fn separated(&self) -> bool {
        self.broken
    }
    pub(crate) fn settling(&self) -> bool {
        self.settling.is_some()
    }
    pub(crate) fn rounded(&self) -> bool {
        self.normal > 3.0
    }

    pub(crate) fn local_offset(&self, dock: Dock) -> Vec2 {
        inward(dock) * self.normal.min(REACH)
    }

    pub(crate) fn host_offset(&self, dock: Dock) -> Vec2 {
        inward(dock) * (self.normal - REACH).max(0.0) + tangent(dock) * self.along
    }

    pub(crate) fn release(&mut self, animate: bool) {
        if animate && self.normal.hypot(self.along) > 0.35 {
            self.settling = Some((self.normal, self.along, 0.0));
            self.shear = 0.0;
        } else {
            *self = Self::default();
        }
    }

    pub(crate) fn advance(&mut self, dt: f32) {
        let Some((from_normal, from_along, elapsed)) = self.settling else {
            return;
        };
        let t = ((elapsed + dt) / SNAP_TIME).clamp(0.0, 1.0);
        if t >= 1.0 {
            *self = Self::default();
        } else {
            // Ease out with zero speed at contact. The native position and the drawn position
            // always use the same sample, independent of the monitor's refresh rate.
            let k = (1.0 - t).powi(3);
            self.normal = from_normal * k;
            self.along = from_along * k;
            if self.normal < 12.0 {
                self.broken = false;
            }
            self.settling = Some((from_normal, from_along, elapsed + dt));
        }
    }

    pub(crate) fn strand(&self, dock: Dock, body: Rect, gap: f32, anchored_shear: f32) -> Option<Strand> {
        let displacement = self.normal.hypot(self.shear * 0.75);
        if self.broken || displacement < 0.5 || gap < 0.6 || gap > REACH + crate::app::PILL_GAP + 1.0 {
            return None;
        }
        let face = match dock {
            Dock::Top => body.center_top(),
            Dock::Bottom => body.center_bottom(),
            Dock::Left => body.left_center(),
            Dock::Right => body.right_center(),
        };
        let axis = inward(dock);
        let along = tangent(dock);
        let length = if dock.is_side() {
            body.height()
        } else {
            body.width()
        };
        if length < 14.0 {
            return None;
        }
        let tension = (displacement / REACH).min(1.0);
        let shoulder = (length * 0.10).clamp(6.0, 19.0) * (displacement / 5.0).min(1.0);
        let waist = shoulder * (0.48 * (1.0 - tension) + 0.045);
        let root = face - axis * gap + along * anchored_shear;
        let mut rows = [(Pos2::ZERO, Pos2::ZERO); 13];
        for (i, row) in rows.iter_mut().enumerate() {
            let t = i as f32 / 12.0;
            let eased = t * t * (3.0 - 2.0 * t);
            let center = root + axis * ((gap + 1.0) * t) - along * (anchored_shear * eased);
            let edge = (2.0 * t - 1.0).abs().powi(3);
            let lip = if t < 0.5 { shoulder } else { shoulder * 0.79 };
            let radius = waist + (lip - waist) * edge;
            *row = (center - along * radius, center + along * radius);
        }
        Some(Strand { rows })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};

    #[test]
    fn liquid_drag_strand_uses_a_narrow_waist_and_breaks_once_on_all_edges() {
        let body = Rect::from_min_size(pos2(100., 100.), vec2(90., 68.));
        for dock in Dock::ALL {
            let mut pull = Pull::default();
            assert!(pull.strand(dock, body, crate::app::PILL_GAP, 0.).is_none());
            pull.follow(38., 0., -11., false);
            let neck = pull.strand(dock, body, 44., -11.).unwrap();
            assert!(
                neck.rows[6].0.distance(neck.rows[6].1)
                    < neck.rows[0].0.distance(neck.rows[0].1) * 0.45
            );
            assert_eq!(pull.host_offset(dock), Vec2::ZERO);
            assert_eq!(neck.outline(Pos2::ZERO).len(), 26);
            pull.follow(95., 5., 0., false);
            assert!(pull.strand(dock, body, 68., 0.).is_none());
            assert_eq!(
                pull.host_offset(dock) + pull.local_offset(dock),
                inward(dock) * 95. + tangent(dock) * 5.
            );
            pull.follow(4., 0., 0., false);
            assert!(pull.strand(dock, body, 10., 0.).is_none());
            pull.release(true);
            pull.advance(0.04);
            assert!(pull.strand(dock, body, 8.3, 0.).is_some());
            pull.advance(0.16);
            assert!(pull.strand(dock, body, 6.1, 0.).is_none());
            pull.advance(0.05);
            assert!(!pull.settling());
            assert_eq!(pull.local_offset(dock), Vec2::ZERO);
        }
    }

    #[test]
    fn liquid_drag_release_uses_nearest_work_edge_and_respects_reduced_motion() {
        let size = vec2(1000., 800.);
        assert_eq!(
            nearest(vec2(455., 477.), size, 48., Dock::Top),
            Dock::Bottom
        );
        assert_eq!(nearest(vec2(275., 385.), size, 48., Dock::Top), Dock::Left);
        assert_eq!(nearest(vec2(825., 355.), size, 48., Dock::Top), Dock::Right);
        assert_eq!(nearest(vec2(50., 50.), size, 48., Dock::Left), Dock::Left);
        let mut pull = Pull::default();
        pull.follow(540., 82., 15., false);
        pull.release(false);
        assert!(!pull.settling());
        assert_eq!(
            pull.host_offset(Dock::Top) + pull.local_offset(Dock::Top),
            Vec2::ZERO
        );
    }
}

pub(crate) struct Strand {
    rows: [(Pos2, Pos2); 13],
}

impl Strand {
    pub(crate) fn outline(&self, origin: Pos2) -> Vec<Pos2> {
        self.rows
            .iter()
            .map(|r| r.0 - origin.to_vec2())
            .chain(self.rows.iter().rev().map(|r| r.1 - origin.to_vec2()))
            .collect()
    }

    pub(crate) fn bounds(&self) -> Rect {
        self.rows.iter().fold(Rect::NOTHING, |r, &(a, b)| {
            r.union(Rect::from_two_pos(a, b))
        })
    }

    pub(crate) fn paint(&self, painter: &Painter, fill: Color32, rim: Color32) {
        let mut mesh = Mesh::default();
        for (i, &(a, b)) in self.rows.iter().enumerate() {
            mesh.colored_vertex(a, fill);
            mesh.colored_vertex(b, fill);
            if i > 0 {
                let j = 2 * i as u32;
                mesh.add_triangle(j - 2, j - 1, j);
                mesh.add_triangle(j, j - 1, j + 1);
            }
        }
        painter.add(Shape::mesh(mesh));
        let stroke = Stroke::new(0.8, rim);
        painter.add(Shape::line(self.rows.iter().map(|r| r.0).collect(), stroke));
        painter.add(Shape::line(self.rows.iter().map(|r| r.1).collect(), stroke));
    }
}
