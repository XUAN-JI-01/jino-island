//! 面板内绘制：局部坐标画布 `Card` + 全部矢量图标。
//!
//! `Card` 把「面板局部逻辑点」映射到屏幕，并自带裁剪、整体透明度与可交互开关：
//! 切页时旧页用 `live = false` 的画布绘制，只画不响应点击，也不会和新页抢 id。

use crate::theme::{self, W};
use eframe::egui::{self, Color32, FontId, Id, Pos2, Rect, Response, Sense, Stroke, Vec2};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
mod rolling;
mod typography;
pub(crate) use typography::align_ink;
pub(crate) use rolling::progress as digit_roll_progress;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum H {
    Left,
    Center,
    Right,
}

#[derive(Clone)]
pub struct Card<'a> {
    pub ui: &'a egui::Ui,
    pub painter: egui::Painter,
    pub origin: Pos2,
    pub s: f32,
    pub live: bool,
    pub(crate) status_type: bool,
    pub(crate) expanded_glass: Option<bool>,
    pub(crate) readout: Option<Id>,
    pub(crate) face_pointer: Option<&'a crate::dabai_gestures::FramePointer>,
}

pub(crate) fn status_text(ordered: &str, size: f32, ink: Color32) -> egui::text::LayoutJob {
    island_text(ordered,size,ink,W::Semibold)
}
fn digit_family(weight:W)->&'static str {
    if matches!(weight,W::Bold) {"jino-digits-bold"} else {"jino-digits"}
}
pub(crate) fn island_text(ordered:&str,size:f32,ink:Color32,weight:W)->egui::text::LayoutJob {
    use egui::{text::LayoutJob, FontFamily, TextFormat};
    let bytes=ordered.as_bytes();
    let ascii_code=ordered.is_ascii() && bytes.iter().any(u8::is_ascii_digit) && !bytes.iter().any(u8::is_ascii_whitespace);
    let numeric=|i:usize,ch:char|{
        if ascii_code || ch.is_ascii_digit(){return true;}
        let before=i>0 && bytes[i-1].is_ascii_digit();
        let after=bytes.get(i+1).is_some_and(u8::is_ascii_digit);
        match ch{
            ':'|'.'|','|'/' => before && after,
            '%'=>before,
            '-'|'+' => after && (i==0 || !bytes[i-1].is_ascii_alphabetic()),
            _=>false,
        }
    };
    let mut job=LayoutJob::default();
    let mut chars=ordered.char_indices().peekable();
    while let Some((start,first))=chars.next() {
        let digits=numeric(start,first);
        while chars.peek().is_some_and(|(i,ch)|numeric(*i,*ch)==digits){chars.next();}
        let end=chars.peek().map_or(ordered.len(),|(end,_)|*end);
        let family=if digits {digit_family(weight)} else {match weight {
            W::Regular=>"jino-han-regular",W::Semibold=>"jino-han",W::Bold=>"jino-han-bold"
        }};
        let font=FontId::new(size, FontFamily::Name(family.into()));
        let mut style=TextFormat::simple(font,ink);
        style.valign=egui::Align::Center;
        job.append(&ordered[start..end],0.,style);
    }
    job
}

impl<'a> Card<'a> {
    pub fn new(ui: &'a egui::Ui, origin: Pos2, clip: Rect) -> Self {
        Self {
            ui,
            origin,
            s: 1.,
            live: true,
            status_type: false,
            expanded_glass: None,
            readout: None,
            face_pointer: None,
            painter: ui.painter().with_clip_rect(clip),
        }
    }
    pub fn pos(&self, x: f32, y: f32) -> Pos2 {
        self.origin + egui::vec2(x * self.s, y * self.s)
    }
    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.pos(x, y), egui::vec2(w * self.s, h * self.s))
    }
    pub fn to_local(&self, p: Pos2) -> Pos2 {
        ((p - self.origin) / self.s).to_pos2()
    }
    pub fn shifted(&self, dx: f32, dy: f32) -> Self {
        Self {
            origin: self.pos(dx, dy),
            ..self.clone()
        }
    }
    pub fn ghost(&self) -> Self {
        Self {
            live: false,
            ..self.clone()
        }
    }
    pub fn scaled(&self, x: f32, y: f32, factor: f32) -> Self {
        let pivot = self.pos(x, y);
        Self {
            s: self.s * factor,
            origin: pivot + (self.origin - pivot) * factor,
            ..self.clone()
        }
    }
    pub fn faded(&self, opacity: f32) -> Self {
        let mut painter = self.painter.clone();
        painter.multiply_opacity(opacity.clamp(0., 1.));
        Self {
            painter,
            ..self.clone()
        }
    }
    pub fn clipped(&self, x: f32, y: f32, w: f32, h: f32) -> Self {
        let bounds = self.rect(x, y, w, h).intersect(self.painter.clip_rect());
        Self {
            painter: self.painter.with_clip_rect(bounds),
            ..self.clone()
        }
    }
    pub(crate) fn edge_control(&self, x: f32, y: f32, w: f32, h: f32) -> Option<Self> {
        let inner = self.rect(x, y, w, h);
        let outer = self.painter.clip_rect();
        if inner.min.y < outer.min.y || inner.max.y > outer.max.y {
            return None;
        }
        let available = (inner.min.x - outer.min.x).min(outer.max.x - inner.max.x);
        if available <= 0. {
            return None;
        }
        let fade = crate::anim::smoothstep(0., 6. * self.s, available);
        let mut canvas = self.faded(fade);
        canvas.live &= fade >= 0.8;
        Some(canvas)
    }
    pub fn font(&self, size: f32, weight: W) -> FontId {
        theme::font(self.s * size, weight)
    }
    pub fn galley(
        &self,
        text: &str,
        size: f32,
        weight: W,
        ink: Color32,
    ) -> std::sync::Arc<egui::Galley> {
        let ordered = crate::rtl_text::display(text);
        if self.status_type {
            return align_ink(self.painter.layout_job(status_text(&ordered, size*self.s, ink)));
        }
        if ordered.as_bytes().iter().any(u8::is_ascii_digit) {
            return align_ink(self.painter.layout_job(island_text(&ordered,size*self.s,ink,weight)));
        }
        align_ink(self.painter.layout_no_wrap(ordered.into_owned(), self.font(size, weight), ink))
    }
    pub fn text_w(&self, text: &str, size: f32, weight: W) -> f32 {
        let run = self.galley(text, size, weight, Color32::WHITE);
        run.size().x / self.s
    }
    fn aligned(
        &self,
        x: f32,
        y: f32,
        galley: std::sync::Arc<egui::Galley>,
        offset: f32,
        ink: Color32,
        h: H,
    ) -> f32 {
        let width = galley.size().x;
        let fraction = match h {
            H::Left => 0.,
            H::Center => 0.5,
            H::Right => 1.,
        };
        let anchored = self.pos(x, y) - egui::vec2(width * fraction, offset);
        self.paint_readout(anchored, galley, ink);
        width / self.s
    }
    pub(crate) fn centered_status_line(&self,x:f32,y:f32,text:&str,size:f32,ink:Color32){
        self.centered_text(x,y,text,size,W::Semibold,ink,H::Center);
    }
    /// Position the visible text and its symbol together, including the gap.
    pub(crate) fn paired_label(&self, center:[f32;2], width:f32, symbol:f32, label:&str, size:f32, ink:Color32) -> f32 {
        let gap=4.;
        let [x,y]=center;
        let available=(width-12.-symbol-gap).max(1.);
        let size=size*(available/self.text_w(label,size,W::Semibold).max(1.)).min(1.);
        let run=self.galley(label,size,W::Semibold,ink);
        let left=x-(run.mesh_bounds.width()/self.s+symbol+gap)*0.5;
        let at=self.pos(left+symbol+gap,y)-egui::vec2(run.mesh_bounds.min.x,run.mesh_bounds.center().y);
        self.paint_readout(at,run,ink);
        left+symbol*0.5
    }
    pub fn centered_text(
        &self,
        x: f32,
        y: f32,
        text: &str,
        size: f32,
        weight: W,
        ink: Color32,
        h: H,
    ) {
        if text.is_empty() {
            return;
        }
        let run = self.galley(text, size, weight, ink);
        let offset = run.mesh_bounds.center().y;
        self.aligned(x, y, run, offset, ink, h);
    }
    pub fn text(
        &self,
        x: f32,
        baseline: f32,
        text: &str,
        size: f32,
        weight: W,
        ink: Color32,
        h: H,
    ) -> f32 {
        let run = self.galley(text, size, weight, ink);
        let offset = run
            .rows
            .first()
            .and_then(|r| r.glyphs.first())
            .map_or(self.s * size, |glyph| glyph.pos.y);
        self.aligned(x, baseline, run, offset, ink, h)
    }
    /// Single-line numeric readouts share a centerline, font size and weight.
    pub fn resident_value(&self, x: f32, center_y: f32, text: &str, color: Color32, align: H) {
        self.tabular_text(
            x,
            center_y,
            text,
            theme::size::RESIDENT_VALUE,
            W::Semibold,
            color,
            align,
        );
    }
    pub(crate) fn tabular_text(
        &self,
        x: f32,
        cy: f32,
        text: &str,
        size: f32,
        weight: W,
        color: Color32,
        align: H,
    ) {
        self.tabular_text_in(x, cy, text, size, weight, color, align, f32::INFINITY);
    }
    /// A fixed points slot keeps neighbouring controls still through 999 → 1k.
    /// Only a long compact balance needs tighter spacing between glyphs.
    pub(crate) fn resident_points_value(
        &self,
        x: f32,
        cy: f32,
        text: &str,
        color: Color32,
        width: f32,
    ) {
        self.tabular_text_in(
            x,
            cy,
            text,
            theme::size::RESIDENT_VALUE,
            W::Semibold,
            color,
            H::Right,
            width,
        );
    }
    fn tabular_text_in(
        &self,
        x: f32,
        cy: f32,
        text: &str,
        size: f32,
        weight: W,
        color: Color32,
        align: H,
        max_width: f32,
    ) {
        if text.is_empty() {
            return;
        }
        let galley = self.tabular_galley(text, size, weight, color, max_width);
        let width = galley.size().x;
        let mut origin = self.pos(x, cy);
        // Insets in a font's advance box differ across digits and DPI. Anchor
        // to the last visible glyph, keeping the tabular advances inside it.
        origin.x -= match align {
            H::Left => galley.mesh_bounds.left(),
            H::Center => width * 0.5,
            H::Right => galley.mesh_bounds.right(),
        };
        origin.y -= self
            .galley("0123456789", size, weight, color)
            .mesh_bounds
            .center()
            .y;
        self.paint_readout(origin, galley, color);
    }
    fn tabular_galley(
        &self, text: &str, size: f32, weight: W, color: Color32, max_width: f32,
    ) -> std::sync::Arc<egui::Galley> {
        let id = FontId::new(size*self.s,egui::FontFamily::Name(digit_family(weight).into()));
        self.ui.fonts(|fonts| {
            let widths = std::array::from_fn::<_, 10, _>(|n| {
                fonts.glyph_width(&id, (b'0' + n as u8) as char)
            });
            let widest = widths.into_iter().fold(0.0_f32, f32::max);
            let tracking = if max_width.is_finite() {
                let full = text
                    .chars()
                    .map(|ch| {
                        if ch.is_ascii_digit() {
                            widest
                        } else {
                            fonts.glyph_width(&id, ch)
                        }
                    })
                    .sum::<f32>();
                ((max_width * self.s - full) / text.chars().count().saturating_sub(1).max(1) as f32)
                    .min(0.)
            } else {
                0.
            };
            if tracking == 0. && widths.iter().all(|w| widest - *w < 0.01) {
                return fonts.layout_no_wrap(text.into(), id, color);
            }
            let mut job = egui::text::LayoutJob::default();
            let format = egui::TextFormat::simple(id, color);
            let mut carry = 0.0;
            for (i, ch) in text.char_indices() {
                let pad = if ch.is_ascii_digit() {
                    (widest - widths[ch as usize - '0' as usize]) * 0.5
                } else {
                    0.0
                };
                job.append(
                    &text[i..i + ch.len_utf8()],
                    carry + pad + if i > 0 { tracking } else { 0. },
                    format.clone(),
                );
                carry = pad;
            }
            fonts.layout_job(job)
        })
    }

    /// Fit the actual tabular ink into the lower chord, including frames in a digit roll.
    pub(crate) fn points_ring_label(&self, x: f32, y: f32, inner_radius: f32, text: &str, ink: Color32) {
        let center = self.pos(x, y);
        let radius = (inner_radius - 1.) * self.s;
        let mut size = 9.;
        loop {
            let run = self.tabular_galley(text, size, W::Semibold, ink, f32::INFINITY);
            let bounds = run.mesh_bounds;
            if !bounds.is_positive() { return; }
            let half_height = bounds.height() * 0.5;
            // Keep the top of the number below the icon, even with a tall font fallback.
            let offset = (2.0 * self.s).max(half_height - 2.3 * self.s);
            let bottom = offset + half_height;
            let half_width = (radius * radius - bottom * bottom).max(0.).sqrt();
            if bounds.width() <= 2. * half_width {
                let middle = center + egui::vec2(0., offset);
                let band = Rect::from_center_size(middle, egui::vec2(2. * half_width, bounds.height()));
                let card = Self {
                    painter: self.painter.with_clip_rect(self.painter.clip_rect().intersect(band)),
                    ..self.clone()
                };
                card.paint_readout(middle - bounds.center().to_vec2(), run, ink);
                return;
            }
            if size <= 2. { return; }
            let diagonal = (bounds.width() * 0.5).hypot(bottom);
            size = (size * radius / diagonal).min(size - 0.25).max(2.);
        }
    }

    /// Find the largest prefix that fits without allocating a character array or splitting UTF-8.
    fn prefix_end(text: &str, mut fits: impl FnMut(&str) -> bool) -> usize {
        let (mut low, mut high) = (0, text.len());
        while low < high {
            let mut mid = low + (high - low).div_ceil(2);
            while !text.is_char_boundary(mid) {
                mid -= 1;
            }
            if mid == low {
                mid = low + text[low..].chars().next().unwrap().len_utf8();
            }
            if fits(&text[..mid]) {
                low = mid;
            } else {
                high = mid - 1;
                while !text.is_char_boundary(high) {
                    high -= 1;
                }
            }
        }
        low
    }
    pub fn fit(&self, text: &str, size: f32, weight: W, room: f32) -> String {
        if self.text_w(text, size, weight) <= room {
            return text.to_owned();
        }
        let end = text.char_indices().next_back().map_or(0, |(i, _)| i);
        let mut shortened = String::new();
        let n = Self::prefix_end(&text[..end], |prefix| {
            shortened.clear();
            shortened.push_str(prefix);
            shortened.push('…');
            self.text_w(&shortened, size, weight) <= room
        });
        shortened.clear();
        shortened.push_str(&text[..n]);
        shortened.push('…');
        shortened
    }
    pub fn wrap(&self, text: &str, size: f32, weight: W, room: f32, limit: usize) -> Vec<String> {
        let mut consumed = 0;
        let mut rows = Vec::new();
        if limit == 0 || text.is_empty() {
            return rows;
        }
        for line in text.split_inclusive('\n') {
            let mut rest = line.strip_suffix('\n').unwrap_or(line);
            if rest.is_empty() {
                rows.push(String::new());
            }
            while !rest.is_empty() && rows.len() < limit {
                // Probe only a short prefix until the row width is reached. Rich text can be megabytes long.
                let mut probe = 32usize.min(rest.len());
                let take = loop {
                    while !rest.is_char_boundary(probe) {
                        probe += 1;
                    }
                    if self.text_w(&rest[..probe], size, weight) > room {
                        break Self::prefix_end(&rest[..probe], |s| {
                            self.text_w(s, size, weight) <= room
                        });
                    }
                    if probe == rest.len() {
                        break probe;
                    }
                    probe = probe.saturating_mul(2).min(rest.len());
                };
                let take = if take == 0 {
                    rest.chars().next().unwrap().len_utf8()
                } else {
                    take
                };
                rows.push(rest[..take].to_owned());
                consumed += take;
                rest = &rest[take..];
            }
            if rest.is_empty() && line.ends_with('\n') {
                consumed += 1;
            }
            if rows.len() >= limit {
                break;
            }
        }
        if rows.len() == limit && consumed < text.len() {
            if let Some(last) = rows.last_mut() {
                *last = self.fit(last, size, weight, room);
            }
        }
        rows
    }
    fn control_response(&self, bounds: Rect, id: Id, sense: Sense) -> Response {
        self.ui.interact(
            bounds.intersect(self.painter.clip_rect()),
            id,
            if self.live { sense } else { Sense::hover() },
        )
    }
    pub fn hit(&self, x: f32, y: f32, w: f32, h: f32, key: impl std::hash::Hash) -> Response {
        self.control_response(
            self.rect(x, y, w, h),
            Id::new(("card", self.live, key)),
            Sense::click(),
        )
    }
    /// A capsule can move or rebuild its widgets between press and release.
    pub(crate) fn capsule_activated(&self, response: &Response) -> bool {
        if !self.live { return false; }
        let primary = egui::PointerButton::Primary;
        let (pressed, released, clicked, pos) = self.ui.input(|i| (
            i.pointer.button_pressed(primary), i.pointer.button_released(primary),
            i.pointer.button_clicked(primary), i.pointer.interact_pos()
        ));
        let ctx = self.ui.ctx();
        let inside = pos.is_some_and(|p| response.interact_rect.contains(p)
            && ctx.layer_id_at(p) == Some(response.layer_id));
        let key = response.id.with("pressed-in-capsule");
        if pressed { ctx.data_mut(|d| d.insert_temp(key, inside)); }
        let same_press = released && ctx.data_mut(|d| d.remove_temp::<bool>(key)).unwrap_or(false);
        response.clicked() || same_press && inside && clicked
    }

    pub(crate) fn movable_tile(&self, rect: Rect, key: impl std::hash::Hash) -> Response {
        self.control_response(
            self.rect(rect.left(), rect.top(), rect.width(), rect.height()),
            Id::new(("card", self.live, key)),
            Sense::click_and_drag(),
        )
    }

    pub fn hit_drag(&self, x: f32, y: f32, w: f32, h: f32, key: impl std::hash::Hash) -> Response {
        self.control_response(
            self.rect(x, y, w, h),
            Id::new(("card-drag", self.live, key)),
            Sense::click_and_drag(),
        )
    }
    fn spring_value(&self,key:Id,target:f32,initial:f32,k:f32,damping:f32)->f32 {
        let ctx=self.ui.ctx();
        if !self.live || ctx.style().animation_time<=0. || !crate::bar_layout::animations_enabled(){return target}
        let now=ctx.input(|i|i.time);
        let (x,active)=ctx.data_mut(|data| {
            let (s,at)=data.get_temp_mut_or_insert_with(key,||(crate::anim::Spring::new(initial,k,damping),now-0.016));
            if now-*at>0.5 {s.snap(initial);}
            s.target=target;
            s.step((now-*at) as f32);
            *at=now;
            if s.settled(1.) {s.snap(target);}
            (s.pos,s.pos!=target||s.vel!=0.)
        });
        if active{ctx.request_repaint();}
        x
    }
    pub(crate) fn scroll_position(&self,key:impl std::hash::Hash,target:f32)->f32 {
        self.spring_value(self.ui.id().with(("jino-scroll",key)),target,target,775.,0.86)
    }
    pub(crate) fn scroll_lead(&self,key:&'static str,first:usize,row:f32)->f32{
        (first as f32-self.scroll_position(key,first as f32)).clamp(-0.32,0.32)*row
    }
    pub fn hover_t(&self, response: &Response) -> (f32, f32) {
        let blend=|id:&str,on:bool,k:f32|self.spring_value(response.id.with(id),f32::from(self.live&&on),0.,k,0.74).clamp(0.,1.04);
        (blend("hover-spring",response.hovered(),760.),blend("press-spring",response.is_pointer_button_down_on(),1650.))
    }
    #[cfg(all(windows, feature = "sdk-material"))]
    pub(crate) fn material_circle_with_role(
        &self,
        response: &Response,
        x: f32,
        y: f32,
        radius: f32,
        role: crate::material::ControlRole,
    ) {
        let center = self.pos(x, y);
        let size = Vec2::splat(2. * radius * self.s);
        self.material_control(response, Rect::from_center_size(center, size), radius, role);
    }

    #[cfg(all(windows, feature = "sdk-material"))]
    pub(crate) fn material_control(
        &self,
        response: &Response,
        rect: Rect,
        radius: f32,
        role: crate::material::ControlRole,
    ) {
        if !self.live {
            return;
        }
        let bounds = self.painter.clip_rect().intersect(rect);
        crate::material::control(response.id, bounds, self.s * radius, role);
    }
}

pub fn mix(first: Color32, last: Color32, t: f32) -> Color32 {
    let a = first.to_array();
    let b = last.to_array();
    let blend = t.clamp(0., 1.);
    let [r, g, b, alpha] = std::array::from_fn(|i| {
        let base = f32::from(a[i]);
        (base + (f32::from(b[i]) - base) * blend).round() as u8
    });
    Color32::from_rgba_premultiplied(r, g, b, alpha)
}
pub fn alpha(color: Color32, coverage: f32) -> Color32 {
    color.gamma_multiply(coverage.clamp(0., 1.))
}

#[cfg(test)]
mod gradient_tests {
    use super::*;
    #[test]
    fn regression_play_icon_has_no_internal_seam() {
        for ppp in [1.0, 1.25, 1.5, 2.0] {
            for scale in [0.9, 1.0, 1.4] {
                for offset in [0.0, 0.25, 0.5, 0.75] {
                    for (size, color) in [11.0, 15.0].into_iter().flat_map(|size| {
                        [
                            Color32::WHITE,
                            Color32::from_gray(22),
                            Color32::from_white_alpha(128),
                        ]
                        .map(|color| (size, color))
                    }) {
                        let ctx = egui::Context::default();
                        ctx.set_zoom_factor(ppp);
                        let center = Pos2::new(30.0 + offset, 26.0 + offset);
                        let raw = egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(64.0))),
                            ..Default::default()
                        };
                        let output = ctx.run(raw, |ctx| {
                            egui::CentralPanel::default().frame(egui::Frame::NONE).show(
                                ctx,
                                |ui| {
                                    let card = Card::new(ui, Pos2::ZERO, ui.max_rect())
                                        .scaled(center.x, center.y, scale);
                                    play_pause(&card, center.x, center.y, size, 0.0, color);
                                },
                            );
                        });
                        let mut raster = crate::preview_raster::Raster::new(
                            (64.0 * ppp) as usize,
                            (64.0 * ppp) as usize,
                        );
                        raster.update_textures(&output.textures_delta);
                        raster.draw(&ctx.tessellate(output.shapes, ppp), ppp);
                        let y = (center.y * ppp).floor() as usize;
                        for dx in [-0.5, 0.0, 0.5, 1.0, 1.5] {
                            let x = ((center.x + dx * scale) * ppp).floor() as usize;
                            let expected = color.a() as f32 / 255.0;
                            assert!((raster.buf[y*raster.w+x][3]-expected).abs()<0.02,"播放三角形内部应连续：ppp={ppp}, scale={scale}, offset={offset}, dx={dx}, alpha={}",raster.buf[y*raster.w+x][3]);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn long_email_links_do_not_create_hundreds_of_layouts() {
        let ctx = egui::Context::default();
        let text = format!("https://example.com/{}", "newsletter-link-".repeat(40));
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(500.0))),
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let c = Card::new(ui, Pos2::ZERO, ui.max_rect());
                let before = ctx.fonts(|f| f.num_galleys_in_cache());
                let fitted = c.fit(&text, 10.5, W::Regular, 180.0);
                assert!(fitted.ends_with('…'));
                assert!(c.text_w(&fitted, 10.5, W::Regular) <= 180.0);
                let layouts = ctx.fonts(|f| f.num_galleys_in_cache()) - before;
                assert!(
                    layouts <= 20,
                    "长邮件链接只需少量排版，不应逐字重排：{layouts}"
                );
                println!("长链接排版次数：{layouts}");
            });
        });
    }
    #[test]
    fn text_fitting_preserves_short_text_and_unicode_results() {
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(500.0))),
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let c = Card::new(ui, Pos2::ZERO, ui.max_rect());
                for text in [
                    "",
                    "a",
                    "收到新的邮件与验证码",
                    "会议提醒 🌴 完整标题",
                    "https://example.com/short",
                ] {
                    for width in [0.0, 10.0, 40.0, 80.0, 300.0] {
                        let expected = if c.text_w(text, 10.5, W::Regular) <= width {
                            text.into()
                        } else {
                            let chars: Vec<_> = text.chars().collect();
                            (1..chars.len())
                                .rev()
                                .map(|n| chars[..n].iter().collect::<String>() + "…")
                                .find(|s| c.text_w(s, 10.5, W::Regular) <= width)
                                .unwrap_or_else(|| "…".into())
                        };
                        assert_eq!(
                            c.fit(text, 10.5, W::Regular, width),
                            expected,
                            "宽度 {width} 的文字裁剪应保持原来的显示结果"
                        );
                    }
                }
            });
        });
    }
    #[test]
    fn cover_gradient_keeps_all_four_corners_clear() {
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(100.0))),
            ..Default::default()
        };
        let output = ctx.run(raw, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::new())
                .show(ctx, |ui| {
                    let c = Card::new(ui, Pos2::ZERO, ui.max_rect());
                    c.vgrad(20.0, 20.0, 62.0, 62.0, 13.0, Color32::RED, Color32::BLUE);
                });
        });
        let meshes: Vec<_> = output
            .shapes
            .into_iter()
            .filter_map(|s| {
                if let egui::Shape::Mesh(m) = s.shape {
                    Some(m)
                } else {
                    None
                }
            })
            .collect();
        let covers = |point: Pos2| {
            meshes.iter().any(|m| {
                m.indices.chunks_exact(3).any(|tri| {
                    let [a, b, c] = [
                        m.vertices[tri[0] as usize].pos,
                        m.vertices[tri[1] as usize].pos,
                        m.vertices[tri[2] as usize].pos,
                    ];
                    let cross = |a: Pos2, b: Pos2| {
                        (b.x - a.x) * (point.y - a.y) - (b.y - a.y) * (point.x - a.x)
                    };
                    let signs = [cross(a, b), cross(b, c), cross(c, a)];
                    signs.iter().all(|s| *s >= 0.0) || signs.iter().all(|s| *s <= 0.0)
                })
            })
        };
        assert!(covers(Pos2::new(51.0, 51.0)), "封面中心需要被绘制");
        for (x, y) in [(20.5, 20.5), (81.5, 20.5), (20.5, 81.5), (81.5, 81.5)] {
            assert!(!covers(Pos2::new(x, y)), "渐变不能覆盖圆角之外的区域");
        }
    }
}

mod chrome;
pub use chrome::{capsule, chevron, close};
pub(crate) use chrome::{
    chevron_glass, chrome_mark, chrome_since, glass_capsule, glass_chip, glass_disc, glass_groove,
    material_capsule,
};
pub(crate) const RESIDENT_CENTER_Y: f32 = crate::app::BAR_H / 2.0;
pub(crate) const RESIDENT_RING_SIZE: f32 = 24.0;

/// Reserve the widest decimal digit in the active font. Different fallbacks and
/// Windows scale factors can otherwise resize the capsule as a readout updates.
pub(crate) fn numeric_width(ctx: &egui::Context, text: &str, size: f32, weight: W) -> f32 {
    let id = FontId::new(size,egui::FontFamily::Name(digit_family(weight).into()));
    ctx.fonts(|fonts| {
        let digit = ('0'..='9')
            .map(|ch| fonts.glyph_width(&id, ch))
            .fold(0.0_f32, f32::max);
        text.chars()
            .map(|ch| {
                if ch.is_ascii_digit() {
                    digit
                } else {
                    fonts.glyph_width(&id, ch)
                }
            })
            .sum::<f32>()
    })
}
pub(crate) fn resident_width(ctx: &egui::Context, text: &str) -> f32 {
    numeric_width(ctx, text, theme::size::RESIDENT_VALUE, W::Semibold).ceil()
}
pub(crate) const RESIDENT_RING_STROKE: f32 = 2.0;

mod files;
mod primitives;
mod symbols;
pub use files::{file_glyph, file_kind, FileKind};
pub use symbols::{
    battery, bell, chair, check, checklist, coffee, droplet, gear, note, pencil, play_pause,
    wave, wave_ink, plus, reset, skip, sliders, speaker, stopwatch, target, tray,
};
pub(crate) use symbols::{bell_swing, page_shortcut_icon};

mod clock;
pub use clock::{clock, clock_width};
pub(crate) use clock::{resident_clock, resident_clock_width};
pub fn hold_pin(c: &Card, x: f32, y: f32, pressed: f32, ink: Color32) {
    let angle = 0.55 * (1. - pressed);
    let (sn, cs) = angle.sin_cos();
    let place = |(a, b): (f32, f32)| (x + a * cs - b * sn, y + a * sn + b * cs);
    let outline = [
        (-2.7, -5.8),
        (2.7, -5.8),
        (2., -4.5),
        (2., -0.8),
        (3.9, 1.5),
        (-3.9, 1.5),
        (-2., -0.8),
        (-2., -4.5),
    ]
    .map(place);
    if pressed > 0. {
        let filled = c.faded(pressed);
        for face in [[0, 1, 2, 7], [7, 2, 3, 6], [6, 3, 4, 5]] {
            filled.poly(&face.map(|index| outline[index]), ink);
        }
    }
    let mut previous = outline[7];
    for next in outline {
        c.seg(previous, next, 1.2, ink);
        previous = next;
    }
    c.seg(place((0., 1.5)), place((0., 6.)), 1.2, ink);
}
pub fn pin(c: &Card, x: f32, y: f32, size: f32, ink: Color32) {
    let k = size / 10.;
    let local = c.shifted(x, y).scaled(0., 0., k);
    local.fill(-2.4, -5., 4.8, 4.2, 1., ink);
    local.poly(&[(-4.2, -1.2), (4.2, -1.2), (2.6, 1.), (-2.6, 1.)], ink);
    c.seg((x, y + k), (x, y + 5.2 * k), 1.1, ink);
}
pub fn clipboard_glyph(c: &Card, x: f32, y: f32, size: f32, ink: Color32, shade: Color32) {
    let k = size / 22.;
    let local = c.shifted(x, y).scaled(0., 0., k);
    local.fill(-9., -9., 18., 22., 3., shade);
    c.stroke(x - 9. * k, y - 9. * k, 18. * k, 22. * k, 3. * k, 1.3, ink);
    local.fill(-4.5, -11.5, 9., 5., 1.6, ink);
    for (row, width) in [11., 8., 10.].into_iter().enumerate() {
        local.fill(-5.5, 4.5 * row as f32 - 1.5, width, 1.4, 0.7, ink);
    }
}
mod trail;
pub use trail::chase;

/// Separate ticks keep a progress gauge legible at the resident card's scale.
pub(crate) fn instrument_arc(c:&Card,center:(f32,f32),radius:f32,width:f32,
    start:f32,sweep:f32,progress:f32,steps:u32,track:Color32,ink:Color32) {
    let (x,y)=center;
    let pitch=sweep/(steps as f32);
    for i in 0..steps {
        let angle=start+i as f32*pitch;
        let span=pitch*0.76;
        c.arc(x,y,radius,angle,angle+span,width,track);
        let filled=(progress.clamp(0.,1.)*steps as f32-i as f32).clamp(0.,1.);
        if filled>0. { c.arc(x,y,radius,angle,angle+filled*span,width,ink); }
    }
}

#[test]
fn island_122_body_and_numeric_punctuation(){
    for (text,pieces) in [
        ("作曲 : 刘葛吾",vec!["作曲 : 刘葛吾"]),
        ("조건 (LOVE OPTIONS)",vec!["조건 (LOVE OPTIONS)"]),
        ("开始 09:41 · 已用 26.5%",vec!["开始 ","09:41"," · 已用 ","26.5%"]),
        ("歌手：林 / 2026",vec!["歌手：林 / ","2026"]),
        ("XS98T",vec!["XS98T"])
    ]{
        let job=status_text(text,12.,Color32::WHITE);
        assert_eq!(job.sections.iter().map(|s|&text[s.byte_range.clone()]).collect::<Vec<_>>(),pieces);
    }
}

pub(crate) mod island_frame;

impl Card<'_> {
    /// Common low-contrast panel for interactive data and control groups.
    pub(crate) fn instrument(&self,x:f32,y:f32,w:f32,h:f32,accent:Color32,selected:bool,hover:bool){
        let r=12_f32.min(h/2.);
        let ink=if selected||hover{accent}else{theme::WHITE};
        self.fill(x,y,w,h,r,alpha(ink,if selected {0.17}else if hover{0.11}else{0.055}));
        self.stroke(x,y,w,h,r,0.8,alpha(ink,if hover{0.28}else if selected{0.33}else{0.105}));
        crate::visual::control_light(self,self.rect(x,y,w,h),r);
    }
}
