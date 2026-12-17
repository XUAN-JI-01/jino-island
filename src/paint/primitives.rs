use super::{alpha, mix, Card};
use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
type Point = (f32, f32);

impl Card<'_> {
    // A common 20-step scale for capacity and small countable progress.
    pub(crate) fn measure_bar(&self, x:f32, y:f32, width:f32, height:f32, n:usize, value:f32, ink:Color32) {
        let n = n.clamp(1,20);
        let gap = if n > 10 { 1.7 } else { 3. };
        let step = (width + gap) / n as f32;
        let fill = value.clamp(0.,1.) * n as f32;
        for i in 0..n {
            let left = x + step*i as f32;
            let span = step - gap;
            let accent = mix(ink, Color32::WHITE, 0.22*i as f32/n as f32);
            let length = span*(fill-i as f32).clamp(0.,1.);
            let r = (height*0.5).min(span*0.5);
            self.fill(left,y,span,height,r,alpha(ink,0.20));
            if length > 0. { self.fill(left,y,length,height,r.min(length*0.5),accent); }
        }
    }
    pub(crate) fn section_heading(&self,x:f32,y:f32,key:&str,title:&str,accent:Color32) {
        use crate::{paint::H,theme::{self,W}};
        crate::desk_ui::icon(self,key,x,y-7.,14.,accent);
        self.centered_text(x+19.,y,&self.fit(title,12.5,W::Semibold,88.),12.5,W::Semibold,theme::WHITE,H::Left);
    }

    // Centre the empty state in the usable area, below the page toolbar.
    pub(crate) fn empty_state(&self, y:f32, key:&str, ink:Color32, title:&str, detail:&str) {
        use crate::{paint::H,theme::{self,W}};
        let mid=crate::app::PW*0.5;
        let cy=y-29.;
        self.circle(mid,cy,17.,crate::paint::alpha(ink,0.11));
        crate::desk_ui::icon(self,key,mid-11.,cy-11.,22.,ink);
        self.centered_text(mid,y,&self.fit(title,13.5,W::Semibold,336.),13.5,W::Semibold,theme::WHITE,H::Center);
        if !detail.is_empty() {
            self.centered_text(mid,y+19.,&self.fit(detail,10.5,W::Regular,336.),10.5,W::Regular,theme::GRAY,H::Center);
        }
    }
    fn pen(&self, w: f32, color: Color32) -> Stroke {
        Stroke::new(self.s * w, color)
    }
    pub fn fill(&self, x: f32, y: f32, w: f32, h: f32, r: f32, color: Color32) {
        let mut fill = color;
        let mut radius = r;
        let mut outline = None;
        if let Some(glass) = self.expanded_glass {
            if color == crate::theme::CARD {
                fill = Color32::from_rgba_unmultiplied(23,27,34,if glass {48} else {241});
                radius = r.max(12.).min(w.min(h)*0.5);
                outline = Some(Color32::from_rgba_unmultiplied(181,206,235,if glass {23} else {24}));
            } else if color == crate::theme::BTN || color == crate::theme::BTN_HOVER {
                let hovered = color == crate::theme::BTN_HOVER;
                fill = if hovered {Color32::from_rgba_unmultiplied(60,69,84,if glass {105}else{235})}
                    else {Color32::from_rgba_unmultiplied(38,45,56,if glass {88}else{230})};
                radius = r.max(6.).min(w.min(h)*0.5);
            }
        }
        self.painter.add(Shape::rect_filled(self.rect(x,y,w,h),radius*self.s,fill));
        if let Some(ink)=outline {self.stroke(x,y,w,h,radius,0.65,ink);}
    }
    pub fn stroke(&self, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, color: Color32) {
        let outline = Shape::rect_stroke(
            self.rect(x, y, w, h),
            r * self.s,
            self.pen(width, color),
            StrokeKind::Middle,
        );
        self.painter.add(outline);
    }
    pub fn circle(&self, x: f32, y: f32, r: f32, color: Color32) {
        self.painter
            .add(Shape::circle_filled(self.pos(x, y), r * self.s, color));
    }
    pub fn ring(&self, x: f32, y: f32, r: f32, width: f32, color: Color32) {
        self.painter.add(Shape::circle_stroke(
            self.pos(x, y),
            r * self.s,
            self.pen(width, color),
        ));
    }
    pub fn seg(&self, start: Point, end: Point, width: f32, color: Color32) {
        let points = [start, end].map(|(x, y)| self.pos(x, y));
        self.painter
            .add(Shape::line_segment(points, self.pen(width, color)));
    }
    fn points(&self, coords: &[Point]) -> Vec<Pos2> {
        coords.iter().map(|&(x, y)| self.pos(x, y)).collect()
    }
    pub fn path(&self, coords: &[Point], width: f32, color: Color32) {
        if coords.len() >= 2 {
            self.painter
                .add(Shape::line(self.points(coords), self.pen(width, color)));
        }
    }
    pub fn poly(&self, coords: &[Point], color: Color32) {
        if coords.len() >= 3 {
            self.painter.add(Shape::convex_polygon(
                self.points(coords),
                color,
                Stroke::NONE,
            ));
        }
    }
    fn polar(&self, center: Point, r: f32, angle: f32) -> Pos2 {
        let (sn, cs) = angle.sin_cos();
        self.pos(center.0 + r * cs, center.1 + r * sn)
    }
    pub fn ring_centered(&self, x: f32, y: f32, r: f32, width: f32, color: Color32) {
        self.track(x, y, r, width, color);
    }
    pub fn track(&self, x: f32, y: f32, r: f32, width: f32, color: Color32) {
        let points = (0..96)
            .map(|i| self.polar((x, y), r, TAU * (i as f32 / 96.)))
            .collect();
        self.painter
            .add(Shape::closed_line(points, self.pen(width, color)));
    }
    pub fn arc(&self, x: f32, y: f32, r: f32, start: f32, end: f32, width: f32, color: Color32) {
        let sweep = end - start;
        let n = (96. * (sweep.abs() / TAU)).ceil().max(2.) as usize;
        let points = (0..=n)
            .map(|i| self.polar((x, y), r, start + sweep * i as f32 / n as f32))
            .collect();
        self.painter
            .add(Shape::line(points, self.pen(width, color)));
    }
    pub fn glow(&self, x: f32, y: f32, r: f32, color: Color32) {
        const SEGMENTS: u32 = 48;
        let mut mesh = egui::Mesh::default();
        mesh.vertices.reserve_exact(1 + 2 * (SEGMENTS as usize + 1));
        mesh.indices.reserve_exact((9 * SEGMENTS) as usize);
        let center = self.pos(x, y);
        mesh.colored_vertex(center, color);
        let mid = color.gamma_multiply(0.45);
        for i in 0..=SEGMENTS {
            let unit = Vec2::angled(TAU * (i as f32 / SEGMENTS as f32));
            mesh.colored_vertex(center + unit * r * 0.45 * self.s, mid);
            mesh.colored_vertex(center + unit * r * self.s, Color32::TRANSPARENT);
            if i != 0 {
                let a = 2 * i - 1;
                mesh.indices
                    .extend_from_slice(&[0, a, a + 2, a, a + 1, a + 3, a, a + 3, a + 2]);
            }
        }
        self.painter.add(Shape::mesh(mesh));
    }
    fn gradient(&self, bounds: Rect, r: f32, vertical: bool, stops: [Color32; 2]) {
        if !bounds.is_positive() {
            return;
        }
        let ctx = self.ui.ctx();
        let quad = egui::epaint::ClippedShape {
            shape: Shape::rect_filled(bounds, r * self.s, Color32::WHITE),
            clip_rect: self.painter.clip_rect(),
        };
        let (axis, start, extent) = if vertical {
            (1, bounds.top(), bounds.height())
        } else {
            (0, bounds.left(), bounds.width())
        };
        for item in ctx.tessellate(vec![quad], ctx.pixels_per_point()) {
            let egui::epaint::Primitive::Mesh(mut mesh) = item.primitive else {
                continue;
            };
            mesh.texture_id = egui::TextureId::default();
            for vertex in &mut mesh.vertices {
                let at = if axis == 1 {
                    vertex.pos.y
                } else {
                    vertex.pos.x
                };
                let coverage = f32::from(vertex.color.a()) / 255.;
                vertex.color = alpha(mix(stops[0], stops[1], (at - start) / extent), coverage);
            }
            self.painter.add(Shape::mesh(mesh));
        }
    }
    pub fn vgrad(&self, x: f32, y: f32, w: f32, h: f32, r: f32, top: Color32, bottom: Color32) {
        self.gradient(self.rect(x, y, w, h), r, true, [top, bottom]);
    }
    pub fn hgrad(&self, x: f32, y: f32, w: f32, h: f32, r: f32, left: Color32, right: Color32) {
        self.gradient(self.rect(x, y, w, h), r, false, [left, right]);
    }
    pub fn dashed(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        width: f32,
        color: Color32,
        phase: f32,
    ) {
        let corners = [
            ((x + w - r, y + r), -FRAC_PI_2),
            ((x + w - r, y + h - r), 0.),
            ((x + r, y + h - r), FRAC_PI_2),
            ((x + r, y + r), PI),
        ];
        let mut path = [Pos2::ZERO; 37];
        let mut i = 0;
        for (center, start) in corners {
            for step in 0..=8 {
                path[i] = self.polar(center, r, start + FRAC_PI_2 * (step as f32 / 8.));
                i += 1;
            }
        }
        path[36] = path[0];
        let dash = 4. * self.s;
        let space = 3.5 * self.s;
        self.painter.extend(Shape::dashed_line_with_offset(
            &path,
            self.pen(width, color),
            &[dash],
            &[space],
            (phase * self.s).rem_euclid(dash + space),
        ));
    }
}
