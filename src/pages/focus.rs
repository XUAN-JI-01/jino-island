use super::*;
fn countdown_dial(c: &Card, time: f64, progress: f32, active: f32, rest: bool, running: bool) {
    const CENTER: (f32, f32) = (79., 74.);
    const R: f32 = 32.;
    let (high, _low, track) = if rest {
        (
            theme::SOFT_GREEN,
            mix(theme::SOFT_GREEN, Color32::BLACK, 0.2),
            mix(theme::CARD, theme::SOFT_GREEN, 0.18),
        )
    } else {
        (theme::RED_TOP, theme::RED, Color32::from_rgb(58, 22, 26))
    };
    let (x, y) = CENTER;
    let coverage=progress.clamp(0.,1.);
    paint::instrument_panel(c,[39.,35.,80.,78.],high);
    paint::instrument_arc(c,(x,y),R,4.,-TAU/4.,TAU,coverage,32,track,high);
    if rest {
        let spin = if running && crate::bar_layout::animations_enabled() {
            time as f32
        } else {
            0.
        };
        crate::focus_bar::tea(&c.scaled(x, y, 2.2), x, y, coverage, spin);
    } else {
        let spin = if running {
            (time as f32 * 1.2) % TAU
        } else {
            0.
        };
        paint::stopwatch(c, x, y + 0.5, 15.5, spin * active, theme::WHITE);
    }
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
        countdown_dial(
            c,
            self.t,
            self.ring_shown.pos,
            active,
            rest,
            self.pomo.running,
        );
        c.text(
            264.,
            61.,
            &mmss(f64::from(self.pomo.remaining.ceil())),
            size::HERO + 1.,
            W::Bold,
            if rest {
                theme::SOFT_GREEN
            } else {
                theme::WHITE
            },
            H::Center,
        );
        c.text(
            264.,
            79.,
            self.pomo.phase.label(),
            size::SMALL,
            W::Regular,
            theme::GRAY,
            H::Center,
        );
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
