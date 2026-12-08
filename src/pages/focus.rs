use super::*;
fn countdown_dial(c: &Card, remaining: f32, total: f32, ink: Color32) {
    let (x,y,r) = (88.,79.,36.);
    let start = TAU * 0.365;
    let sweep = TAU * 0.77;
    let elapsed = (1. - remaining / total.max(1.)).clamp(0.,1.);
    c.arc(x,y,r,start,start+sweep,4.,mix(theme::TRACK,ink,0.20));
    if elapsed > 0. {
        c.arc(x,y,r,start,start+sweep*elapsed,6.5,paint::alpha(ink,0.13));
        c.arc(x,y,r,start,start+sweep*elapsed,3.8,ink);
    }
    c.centered_text(x,y-1.,&mmss(f64::from(remaining.ceil())),20.,W::Bold,theme::WHITE,H::Center);
    c.centered_text(x,y+17.,crate::tr!("剩余","Left"),9.,W::Regular,theme::GRAY,H::Center);
}
impl App {
    pub(crate) fn page_focus(&mut self, c: &Card, header: &Card, _env: &Env) {
        let settings = header
            .hit(90., 8., 42., 21., "focus-settings")
            .on_hover_text(crate::tr!("专注设置", "Focus settings"));
        header.text(
            111.,
            23.,
            crate::tr!("设置", "Settings"),
            10.5,
            W::Regular,
            theme::GRAY,
            H::Center,
        );
        if settings.clicked() {
            self.open_settings_category(2);
        }
        let rest = self.pomo.phase != Phase::Focus;
        let active =
            c.ui.ctx()
                .animate_bool_with_time(egui::Id::new("pomo-run"), self.pomo.running, 0.3);
        let ink = if rest { theme::SOFT_GREEN } else { theme::RED_TOP };
        let total = self.phase_secs(self.pomo.phase);
        c.section([31.,31.,114.,96.], ink, true);
        c.section([151.,31.,231.,57.], ink, false);
        c.section([142.,90.,245.,34.], ink, false);
        countdown_dial(c,self.pomo.remaining,total,ink);
        let status = if self.pomo.running { crate::tr!("计时中","Running") }
            else if self.pomo.remaining < total { crate::tr!("已暂停","Paused") }
            else { crate::tr!("待开始","Ready") };
        let elapsed = (total - self.pomo.remaining).max(0.);
        c.text(162.,48.,self.pomo.phase.label(),13.,W::Semibold,theme::WHITE,H::Left);
        c.text(162.,66.,&crate::tr!("已用 {} / {} 分钟","{} / {} min elapsed";(elapsed/60.).floor() as u32,(total/60.).round() as u32),10.,W::Regular,theme::GRAY,H::Left);
        let status_width = c.text_w(status,9.,W::Semibold)+13.;
        c.fill(308.-status_width,37.,status_width,14.,7.,paint::alpha(ink,0.15));
        c.centered_text(308.-status_width/2.,44.,status,9.,W::Semibold,ink,H::Center);
        c.fill(162.,75.,204.,3.,1.5,theme::TRACK);
        let fraction = (elapsed/total.max(1.)).clamp(0.,1.);
        if fraction>0. { c.fill(162.,75.,204.*fraction,3.,1.5,ink); }
        let reset = c.hit(317., 38., 24., 24., "f-reset");
        let (hover, press) = c.hover_t(&reset);
        let dial = c.scaled(329., 50., 1. - 0.1 * press);
        dial.circle(
            329.,
            50.,
            11.,
            mix(
                Color32::from_rgb(28, 28, 30),
                Color32::from_rgb(50, 50, 54),
                hover,
            ),
        );
        paint::reset(
            &dial,
            329.,
            50.,
            -self.reset_spin.pos,
            Color32::from_gray(230),
        );
        if reset.clicked() {
            self.pomo.running = false;
            self.pomo.reset_remaining(self.phase_secs(self.pomo.phase));
            self.reset_spin.target += TAU;
        }
        for (kind, x, key, title, ink) in [
            (
                Phase::Focus,
                148.,
                "f-focus",
                crate::tr!("专注", "Focus"),
                theme::RED_TOP,
            ),
            (
                Phase::Rest,
                292.,
                "f-rest",
                crate::tr!("休息", "Break"),
                theme::SOFT_GREEN,
            ),
        ] {
            let selected = kind == self.pomo.phase;
            let tinted = |base, t| if selected { mix(base, ink, t) } else { base };
            let gpu = c.live && self.glass_controls_ready();
            let frosted = self.glassy();
            let glass = frosted.then_some(if selected {
                (gpu, 0.55, 0.20)
            } else {
                (gpu, 0.10, 0.45)
            });
            let (action, f) = paint::material_capsule(
                c,
                x,
                94.,
                88.,
                25.,
                key,
                tinted(theme::BTN, 0.22),
                tinted(theme::BTN_HOVER, 0.25),
                glass,
                #[cfg(all(windows, feature = "sdk-material"))]
                if kind == Phase::Focus {
                    ControlRole::Focus
                } else {
                    ControlRole::Rest
                },
            );
            if gpu && selected {
                let first = paint::chrome_mark(c);
                f.fill(x, 94., 88., 25., 12.5, paint::alpha(ink, 0.28));
                paint::chrome_since(c, first);
            }
            f.text(
                x + 44.,
                110.,
                title,
                size::BODY,
                W::Semibold,
                if selected {
                    mix(ink, theme::WHITE, 0.5)
                } else {
                    theme::WHITE
                },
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
            246.,
            94.,
            36.,
            25.,
            "f-start",
            theme::RED,
            Color32::from_rgb(255, 82, 98),
        );
        paint::play_pause(&f, 264., 106.5, 11., active, theme::WHITE);
        let tip = if self.pomo.running {
            crate::tr!("暂停计时", "Pause timer")
        } else {
            crate::tr!("开始计时", "Start timer")
        };
        if play.on_hover_text(tip).clicked() {
            if self.pomo.remaining <= 0. {
                self.pomo.reset_remaining(self.phase_secs(self.pomo.phase));
            }
            self.pomo.running = !self.pomo.running;
        }
    }
}
