use super::{controls::ControlFrame, pipeline::Frame, Geometry, Options};
use crate::model::Dock;
use eframe::egui::{self, Rect};
use std::sync::Arc;

pub(crate) struct Layer {
    target: (egui::Painter, egui::layers::ShapeIdx),
    pub(super) body: Rect,
    pub(super) capture: Rect,
    badge: Option<Rect>,
    pub(super) expansion: f32,
    pub(super) dock: Dock,
    radius: f32,
    notch: Option<(f32, f32)>,
    art: Option<(egui::TextureId, Arc<egui::ColorImage>)>,
}
impl Layer {
    pub(crate) fn reserve(
        painter: &egui::Painter,
        canvas: Rect,
        body: Rect,
        badge: Option<Rect>,
        radius: f32,
        expansion: f32,
        notch: Option<(f32, f32)>,
        dock: Dock,
        artwork: Option<&(Arc<egui::ColorImage>, egui::TextureHandle)>,
        fallback: egui::Shape,
    ) -> Self {
        let slot = painter.add(fallback);
        let short = 48.;
        let long = 64.;
        let reach = match dock {
            Dock::Left | Dock::Right => egui::vec2(short, long),
            _ => egui::vec2(long, short),
        };
        let art = artwork.map(|pair| (pair.1.id(), pair.0.clone()));
        Self {
            target: (painter.clone(), slot),
            capture: canvas.intersect(badge.map_or(body, |rect| body.union(rect)).expand2(reach)),
            badge,
            body,
            expansion,
            dock,
            notch,
            radius,
            art,
        }
    }
    pub(super) fn replace(&self, shape: egui::Shape) {
        self.target.0.set(self.target.1, shape);
    }
    pub(super) fn color(&self, cached: &mut Option<(egui::TextureId, [f32; 3])>) -> [f32; 4] {
        let Some((id, bitmap)) = &self.art else {
            return [0.; 4];
        };
        if !cached.is_some_and(|(known, _)| known == *id) {
            *cached = Some((*id, crate::fluid::Fluid::tint_from_image(bitmap)));
        }
        let [r, g, b] = cached.unwrap().1;
        [r, g, b, 1.]
    }
    pub(super) fn uniform(
        &self,
        geometry: Geometry,
        scale: f32,
        pointer: Option<egui::Pos2>,
        env: [f32; 4],
        motion: [f32; 4],
        tint: [f32; 4],
        controls: ControlFrame,
        options: &Options,
    ) -> Frame {
        let region = geometry.screen;
        let position = pointer.unwrap_or(egui::pos2(-1., -1.));
        let notch = self
            .notch
            .map(|(width, height)| [width * scale, height * scale, 1., 0.])
            .unwrap_or_default();
        let params = std::array::from_fn(|i| std::array::from_fn(|j| options.params[4 * i + j]));
        Frame {
            capture: [region.x, region.y, region.width, region.height].map(|x| x as f32),
            body: geometry.body,
            badge: self.badge.map_or([0.;4], |rect| [
                geometry.body[0] + (rect.left() - self.body.left()) * scale,
                geometry.body[1] + (rect.top() - self.body.top()) * scale,
                rect.width()*scale, rect.height()*scale
            ]),
            env,
            motion,
            tint,
            shape: [self.radius * scale, self.expansion, position.x, position.y],
            notch,
            count: [controls.count, 0, 0, 0],
            params,
            ctl_rect: controls.rects,
            ctl_shape: controls.shapes,
            ctl_spring: controls.springs,
            ..Frame::default()
        }
    }
}
