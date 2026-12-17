use super::*;

impl App {
    pub(super) fn handle_page_input(&mut self, ctx:&egui::Context, env:&Env, inside:bool, hovered:bool, content:Pos2) {
        let (escape, back, forward, dy) = ctx.input(|i| (i.key_pressed(egui::Key::Escape),
            i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowRight), i.raw_scroll_delta.y));
        if escape && self.open && self.page == WEATHER_PAGE
            && self.desk.view == crate::capsule_desk::View::Original && !self.desk.overflow
            && self.subpage.is_none() && !self.is_editing()
            && (self.weather.picker_open || self.weather_source.forecast_detail)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            if self.weather.picker_open {
                self.weather.picker_open = false;
            } else {
                self.leave_forecast();
            }
            self.wheel_delta = 0.;
            return;
        }
        if escape && self.editing_home() { self.layout_escape();return; }
        if self.music_volume_open && ctx.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape)) {
            self.music_volume_open = false;
        } else if escape && self.is_editing() {
            let picker_was_open = self.calendar.draft.as_mut().and_then(|draft|draft.picker.take()).is_some();
            if !picker_was_open { self.cancel_edit(); }
        }
        let clips=self.desk.view==crate::capsule_desk::View::Clipboard;
        let eligible = (clips || self.desk.view == crate::capsule_desk::View::Original) && !self.desk.overflow
            && (self.todo_choosing || !self.is_editing()) && self.open && hovered && self.reveal > 0.95;
        if !eligible { self.wheel_delta = 0.; return; }
        if escape && ctx.input(|i| i.key_pressed(egui::Key::Escape)) { self.hover_lock = true; }
        if (back || forward) && !self.todo_choosing {
            self.wheel_delta = 0.;
            self.navigate_page(forward);
            return;
        }
        let Some(cursor) = env.cursor.filter(|_|dy != 0.).map(|p| p - content.to_vec2()) else { return; };
        let mail = !clips && self.page == MAIL_PAGE && match self.mail.open_uid {
            Some(_) => inside,
            None => !self.mail.accounts.is_empty() && self.mail_list_bounds().contains(cursor),
        };
        let volume = !clips && self.page == MUSIC_PAGE && (hit(cursor, 354.,127.,380.,155.)
            || self.music_volume_open && self.music_volume_bounds().contains(cursor));
        if mail || volume { self.wheel_delta = 0.; return; }
        let continuous = self.t - self.wheel_at <= 0.18 && self.wheel_delta * dy >= 0.;
        self.wheel_delta = if continuous { self.wheel_delta + dy } else { dy };
        self.wheel_at = self.t;
        if self.wheel_delta.abs() < 8. { return; }
        let next = std::mem::take(&mut self.wheel_delta) < 0.;
        if !self.advance_scroll(cursor, env, next) && !self.todo_choosing && self.t - self.wheel_page_at >= 0.08 {
            self.wheel_page_at = self.t;
            self.navigate_page(next);
        }
        ctx.input_mut(|input| { input.raw_scroll_delta = Vec2::ZERO; input.smooth_scroll_delta = Vec2::ZERO; });
    }

    fn advance_scroll(&mut self, p:Pos2, env:&Env, next:bool) -> bool {
        if self.desk.view==crate::capsule_desk::View::Clipboard {
            let last=self.clipboard.lock().items.len().saturating_sub(crate::pages::CLIP_ROWS);
            if last==0 || !hit(p,35.,27.,384.,164.) {return false;}
            self.clip_first=if next{self.clip_first.saturating_add(1).min(last)}else{self.clip_first.saturating_sub(1)};
            return true;
        }
        if self.page == MUSIC_PAGE && self.show_lyrics && self.lyric_fallback().is_some()
            && hit(p, 222., 30., 379., 84.)
        {
            if let Some(lyrics) = self.ly.lyrics.as_ref().filter(|l| l.synced && !l.lines.is_empty()) {
                let line = self.ly.browsing_line.filter(|(_, until)| *until > self.t)
                    .map(|(i, _)| i).unwrap_or_else(|| lyrics.index_at(self.lyric_position()).unwrap_or(0));
                let target = if next { (line + 1).min(lyrics.lines.len() - 1) } else { line.saturating_sub(1) };
                self.ly.browsing_line = Some((target, self.t + 6.));
                return true;
            }
        }
        let limit = match self.page {
            CALENDAR_PAGE => self.calendar_scroll(p, env),
            TODO_PAGE if hit(p,196.,31.,377.,124.) => Some((&mut self.todo_first, self.todos.items.len().saturating_sub(3))),
            SHELF_PAGE if hit(p,36.,28.,383.,153.) => Some((&mut self.shelf_first, self.shelf.items.len().saturating_sub(5))),
            PERFORMANCE_PAGE if crate::performance_ui::list_area().contains(p) => {
                let last = self.performance_list_max();
                Some((&mut self.performance.list_first, last))
            }
            _ => None,
        };
        if let Some((first,max)) = limit.filter(|(_,max)| *max > 0) {
            *first = if next { first.saturating_add(1).min(max) } else { first.saturating_sub(1) };
            true
        } else { false }
    }

    pub(super) fn update_shelf_departure(&mut self, stay:bool, dt:f32) {
        if stay || !self.drag_departing {
            self.drag_a = anim::approach(self.drag_a, f32::from(self.drag_hot),16.,dt);
        }
        let ready = (stay && self.drag_a <= 0.004)
            || (!self.open && self.w.settled(PW) && self.h.settled(self.expanded_height()));
        if self.drag_departing && ready {
            self.drag_a = 0.;
            self.drag_departing = false;
            if let Some(saved) = self.drag_saved.take() {
                self.go(saved, if saved < SHELF_PAGE { -1. } else { 1. });
                (self.page_from, self.page_t0) = (self.page, self.t - 1.);
            }
        }
    }

    pub(super) fn maintain_page_scroll_band(&mut self, from:Rect, to:Rect, cursor:Option<Pos2>) {
        let prev = self.page_scroll_area.take().map_or(from, |r| r.union(from));
        let Some(pos) = cursor.filter(|p|prev.contains(*p)) else { return; };
        let lower = to.bottom() - PAGE_EDGE_OVERLAP;
        let upper = to.top() + PAGE_EDGE_OVERLAP;
        let mut band=prev;
        if prev.bottom() > to.bottom() && pos.y >= lower { band.min.y=lower; }
        else if prev.top() < to.top() && pos.y <= upper { band.max.y=upper; }
        else { return; }
        self.page_scroll_area=Some(band);
    }
}

fn hit(p:Pos2,x0:f32,y0:f32,x1:f32,y1:f32)->bool {
    Rect::from_min_max(Pos2::new(x0,y0),Pos2::new(x1,y1)).contains(p)
}
