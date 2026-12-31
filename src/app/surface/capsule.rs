// The island and sibling windows share the same plate. Desktop samples and
// pointer coordinates stay local to each viewport.
use super::*;
use egui::{pos2, vec2};

#[derive(Clone, Copy)]
pub(crate) struct Capsule {
    pub(crate) skin: model::Skin,
    pub(crate) dark: bool,
    pub(crate) festival: bool,
    pub(crate) gpu_ready: bool,
    pub(crate) expansion: f32,
    pub(crate) dock: Dock,
    glass_tint: f32,
    frost_light: f32,
    artwork: [f32; 3],
}
impl Capsule {
    pub(crate) fn new(skin: model::Skin, dark: bool) -> Self {
        Self {
            skin,
            dark,
            festival: false,
            gpu_ready: false,
            expansion: 0.,
            dock: Dock::Top,
            glass_tint: 0.,
            frost_light: 0.,
            artwork: crate::fluid::NEUTRAL,
        }
    }

    #[cfg(all(windows, feature = "sdk-material"))]
    pub(crate) fn spec(skin: model::Skin) -> Option<crate::material::Builtin> {
        (skin == model::Skin::Liquid).then(crate::material::Builtin::liquid)
    }

    pub(crate) fn with_expansion(mut self, value: f32) -> Self {
        self.expansion = value.clamp(0., 1.);
        self
    }

    // Use the same readable frost when the desktop sample is missing or
    // when the preview is composited against a synthetic backdrop.
    pub(crate) fn preview(mut self) -> Self {
        if self.skin.is_glass() {
            self.glass_tint = (if self.dark { 215. } else { 225. }) / 255.;
            self.frost_light = if self.dark { 0. } else { 1. };
        }
        self
    }

    pub(crate) fn fill(self) -> Color32 {
        let alpha = (self.glass_tint.clamp(0.0, 1.0) * 255.0).round() as u8;
        match self.skin {
            model::Skin::GlassDark | model::Skin::GlassLight => {
                let (r, g, b) = glass::GROUND_DARK;
                let [r, g, b] = std::array::from_fn(|i| {
                    lerp(
                        [r, g, b][i] as f32,
                        glass::LIGHT_GROUND[i] * 255.,
                        self.frost_light,
                    )
                    .round() as u8
                });
                Color32::from_rgba_unmultiplied(r, g, b, alpha)
            }
            model::Skin::Cream => {
                let [r, g, b] = crate::skin_paint::CREAM.paper;
                Color32::from_rgb(r, g, b)
            }
            model::Skin::Classic if !self.dark => Color32::from_rgb(246, 246, 248),
            model::Skin::Liquid => {
                let [r, g, b, a] = glass::recovery_plate(!self.dark);
                Color32::from_rgba_unmultiplied(r, g, b, a)
            }
            model::Skin::Classic => Color32::BLACK,
            model::Skin::Fluid => {
                crate::fluid::Fluid::still(self.artwork).compose(0.5, 0.5, 1.0, 1.0, 0.0)
            }
        }
    }

    /// 毛玻璃边缘高光：浅色玻璃更亮，像苹果的玻璃边缘。
    pub(crate) fn rim(self) -> Color32 {
        if self.skin == model::Skin::Liquid {
            return if !self.dark {
                Color32::from_black_alpha(70)
            } else {
                Color32::from_white_alpha(108)
            };
        }
        if self.skin == model::Skin::GlassDark {
            return Color32::from_rgba_unmultiplied(232, 238, 244, 61);
        }
        let strength = if self.skin == model::Skin::GlassLight {
            0.55
        } else {
            glass::rim_alpha() * 0.7
        };
        Color32::from_white_alpha((255.0 * strength).round() as u8)
    }

    pub(crate) fn paint(self, p: &egui::Painter, area: Rect, radius: f32) {
        if !area.is_positive() {
            return;
        }
        let cap = radius.min(area.size().min_elem() * 0.5);
        // A successful shader replaces the whole plate, including the rim.
        if self.festival {
            crate::atmosphere::silk(p, area, cap, self.gpu_ready);
            return;
        }
        if self.gpu_ready {
            return;
        }
        let skin = self.skin;
        if skin == model::Skin::Fluid {
            paint_fluid(
                p,
                area,
                0.,
                0.,
                cap,
                1. / p.pixels_per_point(),
                true,
                self.dock,
                &crate::fluid::Fluid::still(self.artwork),
                self.expansion,
            );
            return;
        }
        let glass = skin == model::Skin::Liquid || skin.is_glass();
        let fill = self.fill();
        let b = area;
        if !glass && b.width() >= b.height() && radius >= b.height() * 0.5 {
            // Follow the actual fractional radius, including during spring motion.
            // A one-device-pixel feather shares both tangent endpoints with the fill.
            let r = b.height() * 0.5;
            let aa = (0.55 / p.pixels_per_point()).min(r);
            let steps = (5.2 * (r * p.pixels_per_point()).sqrt())
                .ceil()
                .clamp(30., 92.) as u32;
            let mut mesh = egui::Mesh::default();
            mesh.vertices.reserve(4 * (steps + 1) as usize + 1);
            mesh.indices.reserve(18 * (steps + 1) as usize);
            mesh.colored_vertex(b.center(), fill);
            for (cx, sign) in [(b.right() - r, 1.), (b.left() + r, -1.)] {
                let center = pos2(cx, b.center().y);
                for i in 0..=steps {
                    let a = std::f32::consts::PI * (i as f32 / steps as f32 - 0.5);
                    let n = vec2(a.cos(), a.sin()) * sign;
                    mesh.colored_vertex(center + n * (r - aa), fill);
                    mesh.colored_vertex(center + n * (r + aa), Color32::TRANSPARENT);
                }
            }
            let edges = 4 * (steps + 1);
            for i in (1..edges).step_by(2) {
                let j = 1 + (i + 1) % edges;
                mesh.add_triangle(0, i, j);
                mesh.add_triangle(i, i + 1, j);
                mesh.add_triangle(j, i + 1, j + 1);
            }
            p.add(mesh);
        } else {
            p.rect_filled(b, cap, fill);
        }
        if !glass || area.height() < 10. {
            return;
        }
        if skin == model::Skin::GlassDark {
            let rows = rounded_rows(area, 0., 0., cap);
            let mut mesh = egui::Mesh::default();
            mesh.vertices.reserve(rows.len() * 2);
            mesh.indices.reserve(rows.len().saturating_sub(1) * 6);
            for (i, (y, x0, x1)) in rows.into_iter().enumerate() {
                let alpha = (13. * (1. - (y - area.top()) / area.height())).round() as u8;
                for (x, a) in [(x0, alpha), (x1, alpha / 2)] {
                    mesh.colored_vertex(egui::pos2(x, y), Color32::from_white_alpha(a));
                }
                if i != 0 {
                    let v = i as u32 * 2;
                    mesh.indices
                        .extend_from_slice(&[v - 2, v - 1, v, v, v - 1, v + 1]);
                }
            }
            p.add(egui::Shape::mesh(mesh));
        }
        p.rect_stroke(
            area,
            cap,
            egui::Stroke::new(1., self.rim()),
            egui::StrokeKind::Inside,
        );
    }
}

pub(super) fn paint_fluid(
    p: &egui::Painter,
    area: Rect,
    flare: f32,
    height: f32,
    radius: f32,
    feather: f32,
    pill: bool,
    dock: Dock,
    fluid: &crate::fluid::Fluid,
    k: f32,
) {
    let (map, frame) = shape::EdgeMap::of(area, if pill { Dock::Top } else { dock });
    let rows = if pill {
        rounded_rows(frame, flare, height, radius)
    } else {
        shape::sections(frame, flare, height, radius)
    };
    let mut mesh = shape::shade_mesh(frame, rows, feather, &|x, y| {
        let pt = map.apply(egui::pos2(x, y)) - area.min;
        fluid.compose(pt.x, pt.y, area.width(), area.height(), k)
    });
    if !pill && dock != Dock::Top {
        for vertex in &mut mesh.vertices {
            vertex.pos = map.apply(vertex.pos);
        }
    }
    p.add(egui::Shape::mesh(mesh));
}

impl App {
    pub(crate) fn capsule_material(&self) -> Capsule {
        let skin = self.effective_skin();
        let dark = match skin {
            model::Skin::Liquid => !self.glass_surface_is_light(),
            model::Skin::Cream | model::Skin::GlassLight => false,
            model::Skin::GlassDark | model::Skin::Fluid => true,
            model::Skin::Classic => self.settings.settings_theme.dark(self.dabai.colors.dark),
        };
        Capsule {
            glass_tint: self.glass_tint,
            frost_light: self.frost_light,
            artwork: self.fluid.current_tint(),
            ..Capsule::new(skin, dark)
        }
    }

    pub(crate) fn auxiliary_capsule(&self, preview: bool) -> Capsule {
        let mut plate = self.capsule_material();
        plate.festival = self.new_year();
        if preview || plate.glass_tint == 0. {
            plate = plate.preview();
        }
        plate
    }
}
