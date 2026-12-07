use super::*;
const DATE_X: f32 = 34.;
const DAY_STEP: f32 = 20.;
const INK: Color32 = Color32::from_rgb(142, 142, 150);
fn lunar_line(c: &Card, day: NaiveDate) {
    let Some(moon) = crate::lunar_calendar::for_date(day) else {
        return;
    };
    let name = crate::tr!("农历{label}","Lunar {label}";label=moon.label);
    c.centered_text(
        DATE_X,
        55.5,
        &name,
        8.5,
        W::Regular,
        Color32::from_gray(172),
        H::Left,
    );
    if let Some(term) = moon.solar_term {
        let x = DATE_X + 5. + c.text_w(&name, 8.5, W::Regular);
        let size = 7.6 * ((140. - x).max(8.) / c.text_w(term, 7.6, W::Semibold)).min(1.);
        let width = c.text_w(term, size, W::Semibold) + 10.;
        c.fill(x, 50., width, 11., 5.5, Color32::from_rgb(27, 45, 63));
        c.centered_text(
            x + width * 0.5,
            55.5,
            term,
            size,
            W::Semibold,
            theme::WHITE,
            H::Center,
        );
    }
}
#[derive(Default, Clone, Copy)]
struct Dots {
    colors: [Option<Color32>; 3],
}
impl Dots {
    fn add(&mut self, color: Color32) {
        if self.colors.contains(&Some(color)) {
            return;
        }
        if let Some(slot) = self.colors.iter_mut().find(|v| v.is_none()) {
            *slot = Some(color);
        }
    }
    fn draw(&self, c: &Card, x: f32, y: f32) {
        let dots = self.colors.iter().flatten();
        let count = dots.clone().count();
        for (i, color) in dots.enumerate() {
            c.circle(
                x + 2.8 * (i as f32 + 0.5 - count as f32 * 0.5),
                y + 8.6,
                0.9,
                *color,
            );
        }
    }
}
impl App {
    pub(super) fn month_grid_panel(&mut self, c: &Card, today: NaiveDate) {
        let active = self.calendar.view.day;
        let month = self.calendar.view.month;
        c.seg(
            (178., 40.),
            (178., 202.),
            0.7,
            Color32::from_white_alpha(36),
        );
        let label = active
            .format(crate::tr!("%-m月%-d日", "%b %-d"))
            .to_string();
        let width = c.text(
            DATE_X,
            45.5,
            &label,
            13.,
            W::Semibold,
            theme::WHITE,
            H::Left,
        );
        let weekday = if crate::locale::is_english() {
            short_weekday(active)
        } else {
            [
                "星期一",
                "星期二",
                "星期三",
                "星期四",
                "星期五",
                "星期六",
                "星期日",
            ][active.weekday().num_days_from_monday() as usize]
        };
        c.text(
            DATE_X + width + 6.,
            45.5,
            weekday,
            8.,
            W::Regular,
            CALENDAR_ACCENT,
            H::Left,
        );
        lunar_line(c, active);
        c.centered_text(
            87.,
            69.5,
            &month.format(crate::tr!("%Y年%-m月", "%b %Y")).to_string(),
            9.5,
            W::Regular,
            theme::GRAY,
            H::Center,
        );
        for (forward, x, arrow) in [(false, 45., "‹"), (true, 129., "›")] {
            c.centered_text(x, 69.5, arrow, 14., W::Regular, INK, H::Center);
            if c.hit(x - 7., 61.5, 14., 16., ("calendar-month", forward))
                .clicked()
            {
                let step = chrono::Months::new(1);
                let target = if forward {
                    month.checked_add_months(step)
                } else {
                    month.checked_sub_months(step)
                };
                if let Some(day) = target {
                    self.select_calendar_day(day);
                }
            }
        }
        let letters = if crate::locale::is_english() {
            ["M", "T", "W", "T", "F", "S", "S"]
        } else {
            ["一", "二", "三", "四", "五", "六", "日"]
        };
        for (i, day) in letters.iter().enumerate() {
            c.centered_text(
                42. + i as f32 * DAY_STEP,
                83.5,
                day,
                9.,
                W::Regular,
                INK,
                H::Center,
            );
        }
        let month = calendar::month_grid(self.calendar.view.month);
        let mut markers = [Dots::default(); 42];
        for (event, source) in self.calendar_sources(self.calendar.view.month) {
            if let Some((first, last)) = event_days(event) {
                let a = first.signed_duration_since(month[0]).num_days().max(0);
                let b = last.signed_duration_since(month[0]).num_days().min(41);
                for i in a..=b {
                    markers[i as usize].add(source.color());
                }
            }
        }
        let mut clicked = None;
        for (i, &date) in month.iter().enumerate() {
            let x = 42. + DAY_STEP * (i % 7) as f32;
            let y = 97.5 + 16. * (i / 7) as f32;
            // The floating previous-page control ends at x=34 on the left.
            let left = if i % 7 == 0 { x - 7. } else { x - 10. };
            let button = c.hit(left, y - 7., x + 10. - left, 16., ("calendar-day", date));
            if date == active || button.hovered() {
                c.circle(
                    x,
                    y - 0.6,
                    6.3,
                    if date == active {
                        CALENDAR_ACCENT
                    } else {
                        Color32::from_gray(36)
                    },
                );
            }
            if date == today && date != active {
                c.ring(x, y - 0.6, 6.3, 0.8, CALENDAR_ACCENT);
            }
            let color = match (
                date == active,
                date.month() == self.calendar.view.month.month(),
            ) {
                (true, _) => theme::WHITE,
                (false, true) => Color32::from_gray(219),
                _ => Color32::from_gray(82),
            };
            c.centered_text(
                x,
                y,
                &date.day().to_string(),
                10.2,
                W::Regular,
                color,
                H::Center,
            );
            markers[i].draw(c, x, y);
            if button
                .on_hover_text(
                    date.format(crate::tr!("%Y年%m月%d日", "%b %-d, %Y"))
                        .to_string(),
                )
                .clicked()
            {
                clicked = Some(date);
            }
        }
        if let Some(day) = clicked {
            self.select_calendar_day(day);
        }
    }
    pub(super) fn calendar_header(&mut self, bar: &Card, today: NaiveDate) -> bool {
        bar.fill(34., 9., 92., 18., 9., theme::CARD);
        for (list, label, x) in [
            (true, crate::tr!("列表", "List"), 80.),
            (false, crate::tr!("日历", "Calendar"), 36.),
        ] {
            let active = self.calendar.agenda == list;
            let button = bar.hit(x, 9., 44., 18., ("calendar-view", list));
            if button.hovered() || active {
                bar.fill(
                    x,
                    11.,
                    44.,
                    14.,
                    7.,
                    if active { theme::BTN_HOVER } else { theme::BTN },
                );
            }
            bar.centered_text(
                x + 22.,
                18.,
                label,
                9.5,
                W::Semibold,
                if active { theme::WHITE } else { theme::GRAY },
                H::Center,
            );
            if button.clicked() && !active {
                if list {
                    self.show_calendar_agenda(calendar::month_start(today));
                } else {
                    self.calendar.agenda = false;
                    self.select_calendar_month(calendar::month_start(self.calendar.view.day));
                }
            }
        }
        bar.fill(280., 9., 54., 18., 8., Color32::from_rgb(30, 30, 33));
        source_icon(bar, Source::Calendar(None), 286., 13., 10.);
        bar.centered_text(
            312.,
            18.,
            crate::tr!("日程", "Events"),
            if crate::locale::is_english() { 9. } else { 10. },
            W::Semibold,
            theme::WHITE,
            H::Center,
        );
        if bar
            .hit(280., 9., 54., 18., "calendar-today")
            .on_hover_text(crate::tr!("回到今天", "Go to today"))
            .clicked()
        {
            if self.calendar.agenda {
                self.show_calendar_agenda(calendar::month_start(today));
            } else {
                self.select_calendar_day(today);
            }
        }
        let (add, surface) = paint::material_capsule(
            bar,
            339.,
            9.,
            46.,
            18.,
            "calendar-add-local",
            theme::BTN,
            theme::BTN_HOVER,
            self.glassy()
                .then_some((self.glass_controls_ready(), 0.16, 0.42)),
            #[cfg(all(windows, feature = "sdk-material"))]
            ControlRole::CalAdd,
        );
        surface.centered_text(
            362.,
            18.,
            crate::tr!("＋ 新增", "+ Add"),
            9.,
            W::Regular,
            theme::WHITE,
            H::Center,
        );
        if add.clicked() {
            self.open_calendar_editor(None);
            true
        } else {
            false
        }
    }
}
