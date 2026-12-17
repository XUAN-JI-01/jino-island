use super::*;

fn drive(spring: &mut Spring, goal: f32, dt: f32) {
    spring.target = goal;
    spring.step(dt);
}

impl App {
    fn settle_playback_controls(&mut self) {
        if let Some((wanted, track)) = &self.music_seek_ui {
            let caught_up = self.media.duration > 0. && (wanted - self.media.position).abs() < 1.5;
            if track != &self.media.title || self.t >= self.music_seek_quiet_until || caught_up {
                self.music_seek_ui = None;
            }
        }
        if self.music_restart_at.is_some_and(|at| self.t - at >= 1.5) {
            self.music_restart_at = None;
        }
    }

    fn tick_focus(&mut self, elapsed: f32, env: &Env, ctx: &egui::Context) {
        if !self.pomo.running { return; }
        if !self.module_on(FOCUS_PAGE) { self.pomo.running = false; return; }
        self.pomo.remaining -= elapsed;
        if self.pomo.remaining > 0. { return; }
        let (next, text) = match self.pomo.phase {
            Phase::Rest => (Phase::Focus, crate::tr!("该专注时间了", "Time to focus")),
            Phase::Focus => {
                self.react_face(76);
                self.pet.react(PetState::Happy);
                (Phase::Rest, crate::tr!("该休息了", "Time for a break"))
            }
        };
        if self.settings.dabai.scenes.focus_fullscreen && !env.screen_locked && !env.fullscreen_hidden {
            let occasion = match self.pomo.phase {
                Phase::Focus => ShiftOccasion::FocusComplete,
                Phase::Rest => ShiftOccasion::BreakComplete,
            };
            self.queue_shift_scene(ctx, occasion, false);
        }
        self.atmosphere.quick.duration=None;
        self.pomo.phase = next;
        self.pomo.running = false;
        self.pomo.reset_remaining(self.phase_secs(next));
        self.alert("专注计时", text, FOCUS_PAGE, true);
    }

    fn check_health_deadlines(&mut self, env: &Env, ctx: &egui::Context) {
        if !self.module_on(WATER_PAGE) || !self.remind_window(env) { return; }
        let next_drink = f64::from(self.settings.water_minutes) * 60.;
        if self.water.remind && !self.health_pending[HealthReminder::Water as usize]
            && self.water.percent() < 100. && self.t - self.last_reminder >= next_drink {
            self.alert("喝水时间到了", crate::tr!(
                "休息一下，喝 {} ml 水吧", "Take a break and drink {} mL of water"; self.settings.serving_ml
            ), WATER_PAGE, true);
            if !env.screen_locked && !env.fullscreen_hidden && !(self.pomo.running && self.pomo.phase == Phase::Focus) && self.settings.dabai.scenes.health_fullscreen[0] && self.health_pending[HealthReminder::Water as usize] {
                self.queue_shift_scene(ctx, ShiftOccasion::Water, false);
            }
        }
        let focus_active = self.pomo.running && self.pomo.phase == Phase::Focus;
        if self.settings.sit_remind && !focus_active && !self.health_pending[HealthReminder::Sit as usize]
            && self.t >= self.sit_due() {
            self.alert(SIT_TITLE, crate::tr!("起来走走，休息一下", "Get up and take a short walk"), WATER_PAGE, true);
            if !env.screen_locked && !env.fullscreen_hidden && self.settings.dabai.scenes.health_fullscreen[1] && self.health_pending[HealthReminder::Sit as usize] {
                self.queue_shift_scene(ctx, ShiftOccasion::Stand, false);
            }
        }
    }

    pub(super) fn tick(&mut self, env: &Env, dt: f32, elapsed: f32, ctx: &egui::Context) {
        if self.toast.as_ref().is_some_and(|(_, started)| self.t - started > 2.4) { self.toast = None; }
        self.settle_playback_controls();
        if self.today != env.today {
            self.today.clone_from(&env.today);
            self.water = model::Water::load(&self.today);
            self.water_ml = self.water.drunk_ml as f32;
            self.water_ring.snap(self.water.percent() * 0.01);
            self.last_drink = None;
        }
        self.tick_focus(elapsed, env, ctx);
        let record=self.settings.dabai.atmosphere.screen_time && self.module_on(WATER_PAGE) && !env.recording;
        self.dabai.usage.tick(record,env.screen_locked,ctx);
        let fraction = (self.pomo.remaining / self.phase_secs(self.pomo.phase)).clamp(0., 1.);
        drive(&mut self.ring_shown, fraction, dt);
        self.reset_spin.step(dt);
        self.todo_pop.step(dt);

        self.check_health_deadlines(env, ctx);
        self.poll_due_tasks(env);
        if self.module_on(CALENDAR_PAGE) { self.poll_due_meetings(chrono::Local::now().timestamp()); }
        self.water_ml = anim::approach(self.water_ml, self.water.drunk_ml as f32, 9., dt);
        for (spring, target) in [
            (&mut self.water_ring, self.water.percent() / 100.),
            (&mut self.water_view_t, self.water_view as f32),
            (&mut self.sit_view_t, u8::from(self.sit_mode) as f32),
            (&mut self.remind_t, u8::from(self.water.remind) as f32),
            (&mut self.sit_t, u8::from(self.settings.sit_remind) as f32),
            (&mut self.shelf_scroll, self.shelf_first as f32),
        ] { drive(spring, target, dt); }
        let recording = self.clipboard_active();
        if recording != self.clipboard.is_enabled() { self.clipboard.set_enabled(recording); }
        if self.confirm_clear.is_some_and(|when| self.t - when > 3.) { self.confirm_clear = None; }
    }
}
