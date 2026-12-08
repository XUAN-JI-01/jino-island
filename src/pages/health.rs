//! Water and movement share the same two-column instrument layout and interaction targets.
use super::*;
use crate::extras::HealthReminder as Reminder;

fn future_time(env: &Env, seconds: f64) -> String {
    let day = env.hour() * 60 + env.minute() as usize + (seconds.max(0.) / 60.) as usize;
    format!("{:02}:{:02}", day / 60 % 24, day % 60)
}
fn text_run(c: &Card, x: &mut f32, text: &str, bold: bool, ink: Color32) {
    *x += c.text(
        *x,
        77.,
        text,
        size::SMALL,
        if bold { W::Bold } else { W::Regular },
        ink,
        H::Left,
    );
}
fn value(c: &Card, big: &str, small: &str) {
    let width = c.text(44., 61., big, size::HERO, W::Bold, theme::WHITE, H::Left);
    c.text(
        49. + width,
        60.,
        small,
        11.,
        W::Semibold,
        theme::GRAY,
        H::Left,
    );
}
fn meter(c: &Card, amount: f32, color: Color32) {
    let used = amount.clamp(0.,1.) * 151.;
    c.fill(44.,84.,151.,3.,1.5,crate::paint::alpha(color,0.18));
    if used > 0. { c.fill(44.,84.,used,3.,1.5,color); }
}
fn dial(c:&Card,amount:f32,track:Color32,ink:Color32) {
    crate::paint::instrument_arc(c,(292.,78.),31.,4.5,132_f32.to_radians(),276_f32.to_radians(),amount,24,track,ink);
}
fn waiting_title(c: &Card, message: &str, color: Color32) {
    c.text(44., 59., message, 24., W::Bold, color, H::Left);
}
fn toggle_message(sit: bool, on: bool) -> (&'static str, &'static str) {
    match (sit, on) {
        (true, true) => (
            crate::tr!("关闭久坐提醒", "Turn off movement reminders"),
            crate::tr!("久坐提醒已打开", "Movement reminders on"),
        ),
        (true, false) => (
            crate::tr!("打开久坐提醒", "Turn on movement reminders"),
            crate::tr!("久坐提醒已关闭", "Movement reminders off"),
        ),
        (false, true) => (
            crate::tr!("关闭喝水提醒", "Turn off water reminders"),
            crate::tr!("喝水提醒已打开", "Water reminders on"),
        ),
        (false, false) => (
            crate::tr!("打开喝水提醒", "Turn on water reminders"),
            crate::tr!("喝水提醒已关闭", "Water reminders off"),
        ),
    }
}
impl App {
    pub(crate) fn health_tabs(&mut self, c: &Card, x: f32, animation: f32) {
        let selected = mix(theme::BLUE, theme::SIT_GREEN, animation);
        let end =
            x + c.text(
                x,
                25.,
                crate::tr!("健康", "Health"),
                size::TITLE,
                W::Bold,
                theme::WHITE,
                H::Left,
            ) + 1.5;
        let origin =
            end + c.text(
                end,
                25.,
                crate::tr!("提醒", " reminders"),
                size::TITLE,
                W::Bold,
                selected,
                H::Left,
            ) + 7.;
        c.fill(origin, 11., 47., 16., 8., Color32::from_rgb(30, 30, 33));
        c.fill(
            origin + 1.5 + 22. * animation,
            12.5,
            22.,
            13.,
            6.5,
            mix(
                Color32::from_rgb(22, 62, 108),
                Color32::from_rgb(26, 84, 54),
                animation,
            ),
        );
        for (idx, tip, amount, color) in [
            (
                0,
                crate::tr!("喝水提醒", "Water reminders"),
                1. - animation,
                theme::BLUE,
            ),
            (
                1,
                crate::tr!("久坐提醒", "Movement reminders"),
                animation,
                theme::SIT_GREEN,
            ),
        ] {
            let at = origin + 1.5 + 22. * idx as f32;
            let response = c
                .hit(at, 8., 22., 22., ("health-tab", idx))
                .on_hover_text(tip);
            let ink = mix(
                mix(
                    Color32::from_gray(110),
                    Color32::from_gray(170),
                    c.hover_t(&response).0,
                ),
                mix(color, theme::WHITE, 0.25),
                amount,
            );
            if idx == 0 {
                paint::droplet(c, at + 11., 19., 8.5, ink);
            } else {
                paint::chair(c, at + 11., 19., 0.34, ink);
            }
            if response.clicked() {
                self.sit_mode = idx == 1;
            }
        }
    }
    pub(crate) fn page_water(&mut self, c: &Card, header: &Card, env: &Env) {
        let position = self.sit_view_t.pos.clamp(0., 1.);
        let accent = mix(theme::BLUE, theme::SIT_GREEN, position);
        self.health_tabs(header, 15., position);
        let sit = self.sit_mode;
        let active = if sit {
            self.settings.sit_remind
        } else {
            self.water.remind
        };
        let toggle = c
            .hit(160., 35., 38., 22., "w-remind")
            .on_hover_text(toggle_message(sit, active).0);
        let knob = lerp(self.remind_t.pos, self.sit_t.pos, position);
        let travel = knob.clamp(0., 1.);
        let center = 172. + 14. * knob;
        c.fill(
            162.,
            36.,
            34.,
            20.,
            10.,
            mix(
                mix(Color32::from_rgb(58, 58, 62), accent, travel),
                theme::WHITE,
                0.08 * c.hover_t(&toggle).0,
            ),
        );
        c.circle(center, 46., 8., theme::WHITE);
        paint::bell(
            &c.scaled(center, 46., 0.9),
            center,
            46.,
            mix(Color32::from_gray(140), accent, travel),
            0.,
        );
        if toggle.clicked() {
            let reminder = if sit {
                self.settings.sit_remind = !active;
                self.settings.save();
                Reminder::Sit
            } else {
                self.water.remind = !active;
                self.water.save();
                Reminder::Water
            };
            self.confirm_health_reminder(reminder);
            self.say(toggle_message(sit, !active).1);
        }
        let (button, face) = if self.glassy() {
            paint::glass_capsule(c, 111., 98., 66., 25., "w-set", 0.14, 0.42)
        } else {
            capsule(
                c,
                111.,
                98.,
                66.,
                25.,
                "w-set",
                theme::BTN,
                theme::BTN_HOVER,
            )
        };
        let (icon, label, font) = if crate::locale::is_english() {
            (120., 151., 10.5)
        } else {
            (126., 149., size::BODY)
        };
        paint::sliders(&face, icon, 110.5, theme::WHITE);
        face.text(
            label,
            114.,
            crate::tr!("设置", "Settings"),
            font,
            W::Regular,
            theme::WHITE,
            H::Center,
        );
        if button.clicked() {
            self.open_settings_category(1);
        }
        if sit {
            self.movement_reading(c, env);
        } else {
            self.water_reading(c, env);
        }
    }
    fn water_reading(&mut self, c: &Card, env: &Env) {
        let done = self.water.percent();
        let pending = self.health_pending[Reminder::Water as usize];
        if pending {
            waiting_title(c, crate::tr!("待喝水", "Drink water"), theme::BLUE);
        } else {
            value(
                c,
                &format!("{:.0}", self.water_ml),
                &format!("/ {} ml", self.water.goal_ml),
            );
        }
        let mut x = 44.;
        text_run(
            c,
            &mut x,
            crate::tr!("今天 · ", "Today · "),
            false,
            theme::GRAY,
        );
        text_run(c, &mut x, &format!("{done:.0}%"), true, theme::BLUE);
        let next;
        let tail = if pending {
            crate::tr!(" · 待确认", " · Pending")
        } else if done >= 100. {
            crate::tr!(" · 已达标", " · Goal met")
        } else if !self.water.remind {
            ""
        } else if self.lunch_now(env) {
            crate::tr!(" · 午休中", " · Lunch break")
        } else if self.water_hours(env.hour() as u32) {
            let time = future_time(
                env,
                self.last_reminder + f64::from(self.settings.water_minutes) * 60. - self.t,
            );
            next = crate::tr!(" · 下次 {time}"," · Next at {time}";);
            &next
        } else {
            ""
        };
        if !tail.is_empty() {
            text_run(
                c,
                &mut x,
                tail,
                false,
                if pending { theme::BLUE } else { theme::GRAY },
            );
        }
        let amount = self.water_ring.pos.clamp(0., 1.);
        meter(c, amount, theme::BLUE);
        let (drink, face) = capsule(
            c,
            43.,
            98.,
            62.,
            25.,
            "w-drink",
            theme::BLUE_DEEP,
            Color32::from_rgb(22, 92, 165),
        );
        paint::droplet(&face, 56., 110.5, 11., Color32::from_rgb(120, 200, 255));
        face.text(
            65.,
            114.,
            crate::tr!("喝一口", "Drink"),
            size::BODY,
            W::Semibold,
            Color32::from_rgb(220, 236, 255),
            H::Left,
        );
        if drink.clicked() {
            self.drink_water();
        }
        if let Some((qty, hour)) = self.last_drink {
            c.text(
                191.,
                114.,
                crate::tr!("撤销", "Undo"),
                10.5,
                W::Regular,
                theme::GRAY,
                H::Center,
            );
            if c.hit(177., 98., 28., 25., "water-undo")
                .on_hover_text(crate::tr!(
                    "撤销最近一次饮水记录",
                    "Undo the last water entry"
                ))
                .clicked()
            {
                self.last_drink = None;
                self.water.drunk_ml = self.water.drunk_ml.saturating_sub(qty);
                if let Some(v) = self.water.hours.get_mut(hour) {
                    *v = v.saturating_sub(qty);
                }
                self.water.save();
                self.say(crate::tr!("已撤销这次记录", "Entry undone"));
            }
        }
        if c.hit(214., 30., 166., 96., "w-view").clicked() {
            self.water_view = usize::from(self.water_view == 0);
        }
        let t = 1. - self.water_view_t.pos.clamp(0.,1.);
        for (center, direction, alpha) in [
            (362., -1., t),
            (370., 1., 1.-t),
        ] {
            let width = 3. + 4. * alpha;
            c.fill(
                center + direction * alpha - width / 2.,
                33.5,
                width,
                3.,
                1.5,
                mix(Color32::from_gray(80), theme::WHITE, alpha),
            );
        }
        let gauge = 1. - smoothstep(0., 0.6, t);
        if gauge > 0. {
            let face = c.faded(gauge).scaled(292., 78., 1. + 0.22 * t);
            dial(&face, amount, theme::WATER_TRACK, theme::BLUE);
            face.text(
                292.,
                86.,
                &format!("{done:.0}"),
                26.,
                W::Bold,
                theme::WHITE,
                H::Center,
            );
            paint::droplet(&face, 287., 97., 7., theme::CYAN);
            face.text(
                292.5,
                100.,
                "%",
                10.5,
                W::Semibold,
                Color32::from_gray(217),
                H::Left,
            );
        }
        let bars = smoothstep(0.25, 1., t);
        if bars > 0. {
            let face = c.faded(bars);
            face.centered_text(224., 35., crate::tr!("分时饮水量", "Water by hour"), 9., W::Semibold, theme::GRAY, H::Left);
            self.hourly_water(&face, env.hour(), t);
        }
    }
    fn movement_reading(&mut self, c: &Card, env: &Env) {
        let on = self.settings.sit_remind;
        let due = self.sit_due() - self.t;
        let goal = self.settings.sit_minutes.max(1) as f32;
        let sat = self.sat_minutes();
        let minutes = (due.max(0.) / 60.).ceil() as u32;
        let pending = on && self.health_pending[Reminder::Sit as usize];
        let counting = on && !pending && minutes > 0;
        let green = theme::SIT_GREEN;
        let ratio = if on {
            1. - (due / 60.) as f32 / goal
        } else {
            sat as f32 / goal
        }
        .clamp(0., 1.);
        if pending {
            waiting_title(c, crate::tr!("待活动", "Time to move"), green);
        } else if counting {
            value(
                c,
                &minutes.to_string(),
                crate::tr!("分钟后提醒", "min to go"),
            );
        } else {
            waiting_title(
                c,
                if on {
                    crate::tr!("等待提醒", "Waiting")
                } else {
                    crate::tr!("已关闭", "Off")
                },
                theme::GRAY,
            );
        }
        let mut x = 44.;
        if counting {
            text_run(
                c,
                &mut x,
                crate::tr!("已坐 ", "Seated "),
                false,
                theme::GRAY,
            );
            text_run(
                c,
                &mut x,
                &crate::tr!("{sat} 分钟","{sat} min";),
                true,
                green,
            );
            text_run(c, &mut x, " · ", false, theme::GRAY);
        }
        let dynamic;
        let status = if pending {
            crate::tr!("确认提醒或起身后重新计时", "Stand or confirm to reset")
        } else if !on {
            crate::tr!("打开右上方的提醒开关", "Enable the reminder above")
        } else if self.lunch_now(env) {
            crate::tr!("午休中不提醒", "Paused during lunch")
        } else if !self.remind_window(env) {
            dynamic = crate::tr!("{start:02}:00–{end:02}:00 外不提醒","Active {start:02}:00–{end:02}:00";start=self.settings.water_start,end=self.settings.water_end);
            &dynamic
        } else if !counting && self.pomo.running && self.pomo.phase == Phase::Focus {
            crate::tr!("专注结束后再提醒", "Resumes after focus")
        } else {
            dynamic = crate::tr!("{time} 提醒","Next at {time}";time=future_time(env,due));
            &dynamic
        };
        text_run(c, &mut x, status, false, theme::GRAY);

        let (stand, face) = capsule(
            c,
            43.,
            98.,
            62.,
            25.,
            "sit-stand",
            Color32::from_rgb(24, 84, 52),
            Color32::from_rgb(30, 104, 64),
        );
        paint::chair(&face, 55.5, 110.5, 0.36, Color32::from_rgb(150, 230, 180));
        face.text(
            64.,
            114.,
            crate::tr!("起身了", "Stood up"),
            if crate::locale::is_english() {
                9.
            } else {
                size::BODY
            },
            W::Semibold,
            Color32::from_rgb(220, 244, 228),
            H::Left,
        );
        if stand
            .on_hover_text(crate::tr!(
                "确认已起身，重新计时",
                "Confirm you stood up and reset the timer"
            ))
            .clicked()
        {
            self.stood_up();
        }
        let ink=if on {green} else {theme::GRAY};
        let (cx,cy,r)=(261.,79.,28.);
        let start=-std::f32::consts::FRAC_PI_2;
        let turn=std::f32::consts::TAU;
        c.ring(cx,cy,r+4.,0.75,crate::paint::alpha(ink,0.27));
        for i in 0..36 {
            let a=start+turn*i as f32/36.;
            let (sn,cs)=a.sin_cos();
            let major=i%3==0;
            let inner=if major {r-5.} else {r-2.};
            let tone=if on && (i as f32 / 36.) < ratio {ink} else {crate::paint::alpha(ink,0.48)};
            c.seg((cx+cs*inner,cy+sn*inner),(cx+cs*r,cy+sn*r),if major {1.55} else {0.9},tone);
        }
        if on {
            let a=start+turn*ratio;
            let (sn,cs)=a.sin_cos();
            c.seg((cx,cy),(cx+cs*(r-7.),cy+sn*(r-7.)),1.6,ink);
            c.circle(cx,cy,2.1,ink);
        } else {
            paint::chair(c,cx,cy,0.54,theme::GRAY);
        }
        c.centered_text(304.,62.,crate::tr!("提醒间隔","Interval"),9.,W::Regular,theme::GRAY,H::Left);
        let minutes=format!("{goal:.0}");
        c.centered_text(304.,83.,&minutes,22.,W::Semibold,theme::WHITE,H::Left);
        let end=304.+c.text_w(&minutes,22.,W::Semibold);
        c.centered_text(end+3.,87.,crate::tr!("分","min"),9.,W::Regular,theme::GRAY,H::Left);
    }
    fn hourly_water(&self, c: &Card, hour: usize, t: f32) {
        let start = hour.saturating_sub(8).min(12);
        let max = u64::from(self.water.hours.iter().copied().max().unwrap_or(0).max(500))
            .div_ceil(250)
            * 250;
        let grid = Color32::from_gray(48);
        let mid = 77.5;
        for tick in 0..28 {
            c.fill(224. + tick as f32 * 4., mid, 2., 0.8, 0., grid);
        }
        c.fill(222., 104.5, 114., 0.8, 0., grid);
        for (y, caption) in [
            (52., max.to_string()),
            (mid, (max / 2).to_string()),
            (103., String::from("0 ml")),
        ] {
            c.text(
                343.,
                y + 3.,
                &caption,
                size::TINY,
                W::Regular,
                theme::DIM,
                H::Left,
            );
        }
        for (slot, &qty) in self.water.hours[start..start + 12].iter().enumerate() {
            let at = start + slot;
            let left = 224. + 9.4 * slot as f32;
            let rise = anim::ease_out_cubic(((t - 0.3 - 0.03 * slot as f32) * 2.).clamp(0., 1.));
            let bar = |height: f32, color| {
                let h = height * rise;
                c.fill(left, 103. - h, 5.6, h, 2.8, color);
            };
            bar(1., crate::paint::alpha(theme::GRAY,0.45));
            if qty > 0 {
                bar(
                    (51. * qty as f32 / max as f32).max(1.),
                    if at == hour {
                        theme::BLUE
                    } else {
                        Color32::from_rgb(40, 120, 190)
                    },
                );
            } else if at == hour {
                c.circle(left + 2.8, 100.2, 2.8 * rise, theme::BLUE);
            }
            if at % 3 == 0 {
                c.text(
                    left + 2.8,
                    117.,
                    &format!("{at:02}"),
                    size::TINY,
                    W::Regular,
                    theme::GRAY,
                    H::Center,
                );
            }
        }
    }
}
