use super::*;

// Arc length, including the straights, drives the timer at a uniform speed.
// Split the top at the centre so the moving end starts at twelve o'clock.
fn countdown_track(c: &Card, fraction: f32, accent: Color32) {
    let (cx, cy, r, arm, weight) = (209.5, 84., 32., 116., 6.5);
    let half = TAU * 0.5 * r;
    let length = 4. * arm + 2. * half;
    let point = |d: f32| {
        if d <= arm {
            return (cx + d, cy - r);
        }
        if d <= arm + half {
            let a = (d - arm) / r;
            return (cx + arm + r * a.sin(), cy - r * a.cos());
        }
        if d <= 3. * arm + half {
            return (cx + 2. * arm + half - d, cy + r);
        }
        if d <= 3. * arm + 2. * half {
            let a = (d - 3. * arm - half) / r;
            return (cx - arm - r * a.sin(), cy + r * a.cos());
        }
        (cx + d - length, cy - r)
    };
    let mut coords = Vec::with_capacity(72);
    let mut draw = |to: f32, color: Color32| {
        coords.clear();
        coords.push(point(0.));
        for start in [arm, 3. * arm + half] {
            for j in 0..=32 {
                let d = start + half * j as f32 / 32.;
                if d >= to {
                    break;
                }
                coords.push(point(d));
            }
        }
        let end = point(to);
        coords.push(end);
        c.path(&coords, weight, color);
        c.circle(cx, cy - r, weight * 0.5, color);
        c.circle(end.0, end.1, weight * 0.5, color);
    };
    draw(length, Color32::from_gray(78));
    if fraction > 0. {
        draw(length * fraction.min(1.), accent);
    }
}
impl App {
    pub(crate) fn toggle_focus_timer(&mut self) {
        if self.pomo.remaining <= 0. {
            self.pomo.reset_remaining(self.phase_secs(self.pomo.phase));
        }
        self.pomo.running = !self.pomo.running;
    }

    pub(crate) fn page_focus(&mut self, c: &Card, header: &Card, _env: &Env) {
        let rest = self.pomo.phase != Phase::Focus;
        let red = Color32::from_rgb(237, 70, 52);
        let green = Color32::from_rgb(71, 192, 103);
        let ink = if rest { green } else { red };
        let total = self.phase_secs(self.pomo.phase);
        let elapsed = (1. - self.pomo.remaining / total.max(1.)).clamp(0., 1.);
        let active =
            c.ui.ctx()
                .animate_bool_with_time(egui::Id::new("pomo-run"), self.pomo.running, 0.22);
        header.centered_text(
            209.5,
            22.,
            if rest {
                crate::tr!("休息时间", "Break time")
            } else {
                crate::tr!("专注时间", "Focus time")
            },
            16.,
            W::Semibold,
            theme::WHITE,
            H::Center,
        );
        for (x, id, text) in [
            (20., "f-reset", crate::tr!("重置", "Reset")),
            (
                if self.media.is_music() {
                    293. - self.header_music_shift()
                } else if self.shows_hold_open() {
                    294.
                } else {
                    345.
                },
                "focus-settings",
                crate::tr!("设置", "Settings"),
            ),
        ] {
            let (button, f) = capsule(
                header,
                x,
                12.,
                54.,
                20.,
                id,
                Color32::from_gray(31),
                Color32::from_gray(55),
            );
            f.centered_text(
                x + 27.,
                22.,
                text,
                10.5,
                W::Semibold,
                theme::WHITE,
                H::Center,
            );
            if button.clicked() {
                if id == "f-reset" {
                    self.pomo.running = false;
                    self.pomo.reset_remaining(total);
                } else {
                    self.open_settings_category(2);
                }
            }
        }
        countdown_track(c, elapsed, ink);
        c.centered_text(
            209.5,
            84.,
            &mmss(f64::from(self.pomo.remaining.ceil())),
            30.,
            W::Bold,
            theme::WHITE,
            H::Center,
        );
        let used = ((total - self.pomo.remaining).max(0.) / 60.).floor() as u32;
        let minutes = (total / 60.).round() as u32;
        c.hit(62., 51., 295., 66., "focus-progress")
            .on_hover_text(crate::tr!("已用 {} / {} 分钟","{} / {} min elapsed";used,minutes));
        for (kind, x, key, title, tint) in [
            (
                Phase::Focus,
                20.,
                "f-focus",
                crate::tr!("专注", "Focus"),
                Color32::from_rgb(101, 58, 58),
            ),
            (
                Phase::Rest,
                335.,
                "f-rest",
                crate::tr!("休息", "Break"),
                Color32::from_rgb(58, 91, 53),
            ),
        ] {
            let selected = kind == self.pomo.phase;
            let base = if selected {
                tint
            } else {
                mix(tint, Color32::BLACK, 0.18)
            };
            let gpu = c.live && self.glass_controls_ready();
            let glass = self.glassy().then_some((gpu, 0.38, 0.24));
            let (action, f) = paint::material_capsule(
                c,
                x,
                133.,
                64.,
                25.,
                key,
                base,
                mix(base, theme::WHITE, 0.13),
                glass,
                #[cfg(all(windows, feature = "sdk-material"))]
                if kind == Phase::Focus {
                    ControlRole::Focus
                } else {
                    ControlRole::Rest
                },
            );
            if self.glassy() {
                let first = paint::chrome_mark(c);
                f.fill(
                    x,
                    133.,
                    64.,
                    25.,
                    12.5,
                    paint::alpha(tint, if selected { 0.85 } else { 0.59 }),
                );
                paint::chrome_since(c, first);
            }
            f.centered_text(
                x + 32.,
                145.5,
                title,
                13.,
                W::Semibold,
                theme::WHITE,
                H::Center,
            );
            if action.clicked() && !selected {
                self.pomo.phase = kind;
                self.pomo.running = false;
                self.pomo.reset_remaining(self.phase_secs(kind));
            }
        }
        let (play, f) = capsule(
            c,
            196.,
            132.,
            27.,
            27.,
            "f-start",
            ink,
            mix(ink, theme::WHITE, 0.15),
        );
        paint::play_pause(&f, 209.5, 145.5, 11., active, theme::WHITE);
        let tip = if self.pomo.running {
            crate::tr!("暂停计时", "Pause timer")
        } else {
            crate::tr!("开始计时", "Start timer")
        };
        if play.on_hover_text(tip).clicked() {
            self.toggle_focus_timer();
        }
    }
}
