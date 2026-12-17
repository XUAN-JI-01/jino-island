use super::*;
use std::time::Duration;

impl App {
    pub(super) fn advance_frame(&mut self, env: &Env, win: Rect, ctx: &egui::Context) -> (f32, f32) {
        let elapsed = self.last_t.replace(env.t).map_or(0., |last| (env.t - last).max(0.) as f32);
        self.t = env.t;
        self.dt = elapsed.min(0.1);
        self.screen = env.screen;
        self.fullscreen_hidden = env.fullscreen_hidden;
        self.current_hour = env.hour();
        self.system_idle = env.idle_seconds;
        if !self.side() { self.horizontal_width = win.width(); }
        self.about.tick(ctx, self.settings.dabai.check_releases);
        #[cfg(all(windows, feature = "sdk-material"))]
        {
            self.material_appearance = env.material_active.then_some(env.material_appearance).unwrap_or_default();
        }
        self.quota_tick();
        self.weather_tick();
        self.warning_tick(env);
        self.refresh_tint(env,ctx);
        self.advance_atmosphere(ctx, env);
        self.advance_avoidance(env, ctx);
        if !self.started {
            (self.last_input, self.last_reminder, self.sit_start) = (env.t, env.t, env.t);
            self.started = true;
            self.page_t0 = env.t - 10.;
            self.page_height.snap(self.expanded_height());
            if self.page == CALENDAR_PAGE { self.request_calendar_month(false); }
        }
        (self.dt, elapsed)
    }

    fn refresh_tint(&mut self, env: &Env, ctx: &egui::Context) {
        let skin = self.effective_skin();
        if skin.is_glass() {
            let tint = if skin == model::Skin::GlassLight { glass::light_tint } else { glass::glass_tint };
            let value = tint(env.backdrop, env.glass_blur);
            let light=skin==model::Skin::GlassLight;
            self.frost_light=ctx.animate_bool_with_time(egui::Id::new("frosted-theme"),light,if bar::animations_enabled(){0.32}else{0.});
            self.glass_tint = match self.glass_tint {
                old if old > 0. => anim::approach(old, value, 3., self.dt),
                _ => value,
            };
        }
        if skin != model::Skin::Liquid { return; }
        #[cfg(all(windows, feature = "sdk-material"))]
        if self.material_appearance.ready { self.liquid_light = self.material_appearance.light; }
        if let Some(bg) = env.backdrop { self.liquid_light = glass::light_surface(bg, self.liquid_light); }
    }

    fn advance_avoidance(&mut self, env: &Env, ctx: &egui::Context) {
        let active_before = self.browser_minimal_active;
        if self.settings.browser_minimal {
            match env.browser_at_top {
                None => self.avoidance_foreground_changed = true,
                Some(at_top) => self.browser_at_top = at_top,
            }
            ctx.request_repaint_after(Duration::from_millis(400));
        } else {
            self.browser_at_top = false;
            self.avoidance_foreground_changed = false;
        }
        self.browser_minimal_active = self.settings.browser_minimal && self.browser_at_top
            && self.dabai.peek.is_none() && self.notice.is_none();
        let entering = self.browser_minimal_active && (!active_before || self.avoidance_foreground_changed);
        if let Some(at_top) = env.browser_at_top {
            self.avoidance_foreground_changed = false;
            if at_top && entering && !self.hold_open && self.position_drag.is_none() {
                self.open = false;
                self.forced_open_until = 0.;
                (self.strip_wake, self.hover_since, self.hover_open_area) = (None, None, None);
            }
        }
    }

    pub(super) fn animate_notice(&mut self) {
        let compact = self.compact_notices();
        let subtitle = self.notice.as_ref().map(|a| &a.title);
        self.notice_details &= (compact || self.notice.as_ref().is_some_and(|a|a.slim_reminder())) && subtitle.is_some() && subtitle == self.hud_notice.as_ref().map(|a| &a.title);
        let (target, response) = match &self.notice {
            Some(current) => {
                match &mut self.hud_notice {
                    Some(previous) => previous.clone_from(current),
                    None => self.hud_notice = Some(current.clone()),
                }
                (1., 16.)
            }
            None => (0., 8.),
        };
        self.hud_alpha = anim::approach(self.hud_alpha, target, response, self.dt);
        if self.notice.is_none() && self.hud_alpha < 0.003 { self.hud_notice = None; }
        if compact {
            let badge = self.notice.as_ref().map_or_else(|| self.notification_bell().is_some(), |item| item.messenger().is_none());
            self.notice_width.target = if badge { 44. } else { 0. };
            self.notice_width.step(self.dt);
        } else {
            self.notice_width.snap(0.);
        }
    }

    pub(super) fn performance_sampling(&mut self, ctx: &egui::Context, env: &Env, resident: bool) {
        let page = self.open && self.desk.view == crate::capsule_desk::View::Original && self.page == PERFORMANCE_PAGE;
        let home = self.open && self.desk.view == crate::capsule_desk::View::Home && (self.overview_mode() || self.settings.dabai.home_widgets.contains(&PERFORMANCE_PAGE));
        let pill = !self.open && resident && self.notice.is_none();
        let available = !env.screen_locked && !env.fullscreen_hidden;
        let details = available && page && self.performance_view() != crate::performance::View::Overview;
        // Keep the isolated review fixtures deterministic across frames.
        #[cfg(test)]
        if env.recording {return;}
        self.performance.tick(self.module_on(PERFORMANCE_PAGE), available && (page || home || pill), details, self.settings.performance_temperature, ctx);
        if self.page != PERFORMANCE_PAGE { self.performance.view = None; }
    }

    pub(super) fn resident_hit_region(&self, win: Rect, offset: egui::Vec2) -> Rect {
        if self.side() {
            self.side_hit_rect(win, self.progress(), self.page_height.pos).translate(offset)
        } else {
            let pill_gap = if self.settings.island_shape == model::IslandShape::Pill && !self.dabai.hidden { PILL_GAP } else { 0. };
            let area = self.hit_rect(win.center().x + offset.x, win.top() + pill_gap, self.progress());
            if self.dock() == model::Dock::Bottom {
                let axis = win.top() + win.bottom();
                Rect::from_min_max(egui::pos2(area.left(), axis - area.bottom()), egui::pos2(area.right(), axis - area.top()))
            } else { area }
        }
    }

    pub(super) fn prepare_idle_fold(&mut self, ctx: &egui::Context, win: Rect, env: &Env) {
        let prefs = &self.settings.dabai.idle_fold;
        if self.active_only() || !prefs.enabled {
            self.dabai.idle_fold = Default::default();
            return;
        }
        let hovered = !self.dabai.hidden && env.cursor.is_some_and(|cursor| {
            let win = win.translate(self.pull.local_offset(self.dock()));
            let panel = self.island_rect(win, self.w.pos, self.h.pos);
            let (offset, badge, notice) = self.bar_parts(win, panel);
            let hit = self.resident_hit_region(win, offset);
            hit.contains(cursor) || self.over_attached_item(Some(cursor), hit, badge, notice)
        });
        let busy = hovered || self.open || self.settings_open || env.screen_locked || env.fullscreen_hidden
            || self.dabai.peek.is_some() || self.desk.pending.is_some() || self.t < self.notification_bell_until
            || self.notice.is_some() || self.hud_notice.is_some()
            || self.tracking_position_pointer() || self.drag_hot
            || ctx.input(|i| !i.raw.hovered_files.is_empty());
        if let Some(delay) = self.dabai.idle_fold.observe(prefs, self.t, busy) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(delay));
        }
    }

    pub(super) fn plan_resident_row(&mut self, ctx: &egui::Context, env: &Env) -> Option<ResidentDay> {
        self.resident_power = (env.battery, env.charging);
        let bell = !self.compact_notices() && self.notification_bell().is_some();
        let simple = self.active_only();
        let mut row = Layout::new(!simple && self.settings.show_battery && env.battery.is_some(),
            if simple {0} else {self.bar_quota_count()}, !bell && self.media.is_music() && (!simple || self.media.playing),
            self.pomo.running, bell, self.pet_enabled(), !simple && self.weather_pill().is_some());
        let metrics = !simple && self.performance_on_bar();
        self.performance_sampling(ctx, env, metrics);
        self.tick_shift_scenes(ctx, env.screen_locked);
        self.tick_payroll(ctx);
        let day = if simple {
            row.hide_clock();
            None
        } else {
        if self.payroll_pinned() { row.append_slot(bar::PAYROLL, self.payroll_pin_width(ctx)); }
        if metrics {
            row.add_performance(self.settings.performance_bar.width(self.settings.performance_visible_metrics(), &self.settings.performance_metric_order));
        }
        self.fit_resident_quotas(ctx, &mut row);
        let day = self.fit_calendar_info(&mut row, ctx, env);
        if let Some(extra) = self.weather_pill_extra(ctx) { row.widen(bar::WEATHER, extra); }
        let allowance = self.resident_limit() - 12.;
        let (devices, wireless) = self.wireless_slot_geometry(ctx);
        if wireless > 0. && row.width + wireless <= allowance {
            for (slot, entry) in [bar::BLUETOOTH, bar::SECOND_WIRELESS].into_iter().zip(devices) {
                if let Some((_, width)) = entry { row.append_slot(slot, width); }
            }
        }
        day
        };
        let allowance = self.resident_limit() - 12.;
        if let Some(title) = self.resident_session_title().filter(|_| !self.settings.minimal && self.notice.is_none()) {
            let width = ctx.fonts(|f| f.layout_no_wrap(title.into(), theme::font(11., W::Semibold), theme::WHITE).size().x.min(112.) + 22.);
            if row.width + width <= allowance { row.append_slot(bar::AGENT_TITLE, width); }
        }
        if self.opts.fetch_lyrics { self.poll_lyrics(); }
        if self.island_lyrics_active() && row.x[bar::MUSIC].is_some() {
            if self.effective_minimal() && !self.open && self.dabai.peek.is_none() { row.only_music(); }
            let reserved = lyric_leading(&row) + LYRIC_TRAILING;
            let rest = row.width - row.widths[bar::MUSIC];
            let limit=if self.effective_minimal() && !self.open {
                self.resident_limit().min(210.)
            }else{self.resident_limit()};
            let text = (limit - rest - reserved).clamp(54., crate::resident_lyric::TEXT_WIDTH);
            row.widen(bar::MUSIC, reserved + text - row.widths[bar::MUSIC]);
        }
        self.order_resident_layout(&mut row);
        if simple && row.x.iter().flatten().count() <= 1 { row.width = row.widths.iter().zip(row.x.iter()).find_map(|(w,x)|x.map(|_| w+32.)).unwrap_or(BAR_W_MIN).max(56.); }
        self.fold_horizontal(ctx, &mut row);
        if !self.open && !self.compact_notices() && self.pet_enabled() {
            if let Some(alert) = &self.notice { row.x[bar::PET] = Some(self.notice_pet_center() - 0.5 * (self.notice_size(alert).0 + self.pet_space())); }
        }
        // The rotating lane already accounts for its widest occupant. Centering again
        // on the currently painted glyphs would shift fixed items on every turn.
        let center_visible_bounds = (self.open || self.notice.is_none()) && !self.folding_residents();
        self.resident.step(row, self.dt, bar::animations_enabled() && ctx.style().animation_time > 0., center_visible_bounds);
        day
    }

    fn fit_calendar_info(&self, row: &mut Layout, ctx: &egui::Context, env: &Env) -> Option<ResidentDay> {
        let format = self.settings.resident_date;
        let day = (format != model::ResidentDate::Off).then(|| chrono::NaiveDate::parse_from_str(&env.today, "%Y-%m-%d").ok())
            .flatten().and_then(|date| ResidentDay::new(format, date));
        let clock = self.settings.show_clock.then(|| self.settings.clock_text(&env.clock));
        match &day {
            Some(value) => row.set_clock_width(value.group_width(ctx, clock.as_deref())),
            None => {
                let text = clock.unwrap_or_else(|| self.settings.clock_text(&env.clock));
                row.set_clock_width(paint::resident_clock_width(ctx, &text));
                if !self.settings.show_clock { row.hide_clock(); }
            }
        }
        day
    }

    pub(super) fn accept_shelf_drag(&mut self, ctx: &egui::Context) -> bool {
        let enabled = self.module_on(SHELF_PAGE);
        let (hovered, files) = ctx.input(|input| {
            (enabled && !input.raw.hovered_files.is_empty(), enabled.then(||
                input.raw.dropped_files.iter().filter_map(|file| file.path.clone()).collect::<Vec<_>>()).unwrap_or_default())
        });
        if !files.is_empty() {
            self.on_drop(files);
            self.show_page(SHELF_PAGE);
        } else if self.drag_hot != hovered {
            self.drag_hot = hovered;
            self.drag_departing = !hovered;
            if hovered && self.page != SHELF_PAGE {
                self.drag_saved = Some(self.page);
                self.go(SHELF_PAGE, if self.page < SHELF_PAGE { 1. } else { -1. });
            }
        }
        hovered
    }
}
