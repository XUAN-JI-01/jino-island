use super::*;
const DAY_STEP:f32=20.;
const INK:Color32=Color32::from_rgb(160,168,180);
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
        c.centered_text(36.,44.,&active.format("%-d").to_string(),24.,W::Bold,theme::WHITE,H::Left);
        let weekday=if today==active{crate::tr!("今天","Today")}else{short_weekday(active)};
        let lunar=crate::lunar_calendar::for_date(active);
        let moon=lunar.as_ref().map(|v|v.label.to_string()).unwrap_or_default();
        c.centered_text(71.,38.,&format!("{weekday} · {}",active.format("%m/%d")),10.,W::Semibold,CALENDAR_ACCENT,H::Left);
        let subtitle=if let Some(term)=lunar.as_ref().and_then(|m|m.solar_term.as_ref()){format!("{moon} · {term}")}else{moon};
        c.centered_text(71.,50.,&c.fit(&subtitle,9.,W::Regular,93.),9.,W::Regular,theme::GRAY,H::Left);
        c.centered_text(245.,44.,&month.format(crate::tr!("%Y年%-m月","%b %Y")).to_string(),11.,W::Semibold,theme::WHITE,H::Left);
        for (forward,x) in [(false,343.),(true,368.)] {
            let hit=c.hit(x-10.,34.,20.,20.,("calendar-month",forward)).on_hover_cursor(egui::CursorIcon::PointingHand);
            if hit.hovered(){c.circle(x,44.,9.,crate::paint::alpha(CALENDAR_ACCENT,0.22));}
            let k=if forward{1.}else{-1.};
            c.path(&[(x-k*1.8,40.),(x+k*1.8,44.),(x-k*1.8,48.)],1.45,theme::WHITE);
            if hit.clicked(){
                let step=chrono::Months::new(1);
                if let Some(day)=if forward{month.checked_add_months(step)}else{month.checked_sub_months(step)}{self.select_calendar_day(day);}
            }
        }
        let letters = if crate::locale::is_english() {
            ["M", "T", "W", "T", "F", "S", "S"]
        } else {
            ["一", "二", "三", "四", "五", "六", "日"]
        };
        for (i, day) in letters.iter().enumerate() {
            c.centered_text(
                251. + i as f32 * DAY_STEP,
                66.,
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
            let x = 251. + DAY_STEP * (i % 7) as f32;
            let y = 84. + 19. * (i / 7) as f32;
            let left = x-10.;
            let button = c.hit(left, y - 7., x + 10. - left, 16., ("calendar-day", date));
            if date == active || button.hovered() {
                c.circle(
                    x,
                    y - 0.6,
                    7.6,
                    if date == active {
                        CALENDAR_ACCENT
                    } else {
                        Color32::from_gray(36)
                    },
                );
            }
            if date == today && date != active {
                c.ring(x, y - 0.6, 7.6, 0.8, CALENDAR_ACCENT);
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
        let bar=&bar.shifted(crate::paint::island_frame::LEAD-34.,1.);
        bar.fill(34.,8.,92.,20.,10.,Color32::from_white_alpha(16));
        for (list, label, x) in [
            (true, crate::tr!("列表", "List"), 80.),
            (false, crate::tr!("日历", "Calendar"), 36.),
        ] {
            let active = self.calendar.agenda == list;
            let button = bar.hit(x, 9., 44., 18., ("calendar-view", list));
            if button.hovered() || active {
                bar.fill(
                    x,
                    9.,
                    44.,
                    18.,
                    9.,
                    if active { paint::alpha(CALENDAR_ACCENT,0.24) } else { Color32::from_white_alpha(22) },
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
        let bar=&bar.shifted(34.-crate::paint::island_frame::LEAD+crate::paint::island_frame::AUX-362.,-1.);
        let today_button = bar.hit(303., 9., 30., 20., "calendar-today")
            .on_hover_text(crate::tr!("回到今天","Go to today"));
        source_icon(bar, Source::Calendar(None), 311., 12., 14.);
        if today_button.clicked() {
            if self.calendar.agenda {
                self.show_calendar_agenda(calendar::month_start(today));
            } else {
                self.select_calendar_day(today);
            }
        }
        let add = bar.card_action_response(339.,46.,"calendar-add-local",crate::tr!("＋ 新增", "+ Add"),true,false);
        if add.clicked() {
            self.open_calendar_editor(None);
            true
        } else {
            false
        }
    }
}
