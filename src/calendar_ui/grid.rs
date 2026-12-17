use super::*;
const DAY_STEP: f32 = 25.;
const FIRST_X: f32 = 219.;

pub(crate) fn week_count(month: NaiveDate) -> usize {
    let grid = calendar::month_grid(month);
    grid.chunks_exact(7)
        .take_while(|week| week.iter().any(|d| d.month() == month.month()))
        .count()
}
const INK: Color32 = Color32::from_rgb(160, 168, 180);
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
        let lunar = crate::lunar_calendar::for_date(active);
        let weekday = short_weekday(active);
        let label = if today == active {
            crate::tr!("今天 · {weekday}", "Today · {weekday}";)
        } else {
            format!("{weekday} · {}", active.format("%m/%d"))
        };
        c.centered_text(
            54.,
            51.,
            &active.format("%-d").to_string(),
            30.,
            W::Bold,
            theme::WHITE,
            H::Center,
        );
        c.centered_text(78., 44., &label, 11., W::Semibold, CALENDAR_ACCENT, H::Left);
        if let Some(lunar) = lunar {
            let caption = crate::tr!("农历{}", "Lunar {}";lunar.label);
            let moon = c.fit(&caption, 9., W::Regular, 76.);
            c.centered_text(78., 59., &moon, 9., W::Regular, theme::GRAY, H::Left);
            if let Some(term) = lunar.solar_term {
                let x = 84. + c.text_w(&moon, 9., W::Regular);
                c.centered_text(
                    x,
                    59.,
                    &c.fit(term, 9., W::Regular, 192. - x),
                    9.,
                    W::Regular,
                    CALENDAR_ACCENT,
                    H::Left,
                );
            }
        }
        c.centered_text(
            212.,
            49.,
            &month.format(crate::tr!("%Y年%-m月", "%b %Y")).to_string(),
            12.,
            W::Semibold,
            theme::WHITE,
            H::Left,
        );
        for (forward, x) in [(false, 340.), (true, 369.)] {
            let hit = c
                .hit(x - 11., 38., 22., 22., ("calendar-month", forward))
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if hit.hovered() {
                c.circle(x, 49., 10., paint::alpha(CALENDAR_ACCENT, 0.22));
            }
            let k = if forward { 1. } else { -1. };
            c.path(
                &[(x - k * 2., 45.), (x + k * 2., 49.), (x - k * 2., 53.)],
                1.45,
                theme::WHITE,
            );
            if hit.clicked() {
                let step = chrono::Months::new(1);
                if let Some(day) = if forward {
                    month.checked_add_months(step)
                } else {
                    month.checked_sub_months(step)
                } {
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
                FIRST_X + i as f32 * DAY_STEP,
                70.,
                day,
                9.,
                W::Regular,
                INK,
                H::Center,
            );
        }
        let weeks = week_count(month);
        let step = 120. / weeks as f32;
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
        for (i, &date) in month.iter().take(weeks * 7).enumerate() {
            let x = FIRST_X + DAY_STEP * (i % 7) as f32;
            let y = 79. + step * ((i / 7) as f32 + 0.5);
            let button = c.hit(
                x - DAY_STEP / 2.,
                y - step / 2.,
                DAY_STEP,
                step,
                ("calendar-day", date),
            );
            date_cell(c,x,y,7.6,10.2,date.day(),date==active,date==today,date.month()==self.calendar.view.month.month(),button.hovered());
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
        let bar = &bar.shifted(crate::paint::island_frame::LEAD - 34., 1.);
        bar.fill(34., 8., 92., 20., 10., Color32::from_white_alpha(16));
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
                    if active {
                        paint::alpha(CALENDAR_ACCENT, 0.24)
                    } else {
                        Color32::from_white_alpha(22)
                    },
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
        let bar = &bar.shifted(
            34. - crate::paint::island_frame::LEAD + crate::paint::island_frame::AUX - 362.,
            -1.,
        );
        if !self.calendar.agenda {
            if self.calendar_configs().is_empty() {
                if bar.card_action(
                    270.,
                    58.,
                    "calendar-connect",
                    crate::tr!("连接日历", "Connect"),
                    true,
                    false,
                ) {
                    self.settings_tab = 8;
                    self.calendar.form.show_add_dialog();
                    self.open_settings();
                }
            } else {
                self.sync_caption(&bar.shifted(-53., -21.5), theme::GRAY);
            }
            if bar.card_action(
                339.,
                46.,
                "calendar-today",
                crate::tr!("今天", "Today"),
                true,
                false,
            ) {
                self.select_calendar_day(today);
            }
            return false;
        }
        let today_button = bar
            .hit(303., 9., 30., 20., "calendar-today")
            .on_hover_text(crate::tr!("回到今天", "Go to today"));
        source_icon(bar, Source::Calendar(None), 311., 12., 14.);
        if today_button.clicked() {
            if self.calendar.agenda {
                self.show_calendar_agenda(calendar::month_start(today));
            } else {
                self.select_calendar_day(today);
            }
        }
        let add = bar.card_action_response(
            339.,
            46.,
            "calendar-add-local",
            crate::tr!("＋ 新增", "+ Add"),
            true,
            false,
        );
        if add.clicked() {
            self.open_calendar_editor(None);
            true
        } else {
            false
        }
    }
}

#[test]
fn month_rows_fit_the_displayed_month_including_year_changes() {
    for (y, m, rows) in [(2021, 2, 4), (2026, 12, 5), (2027, 1, 5), (2026, 3, 6)] {
        let first = NaiveDate::from_ymd_opt(y, m, 1).unwrap();
        assert_eq!(week_count(first), rows);
        let grid = calendar::month_grid(first);
        assert!(grid[rows * 7 - 7..rows * 7]
            .iter()
            .any(|date| date.month() == m));
        assert!(grid[rows * 7..].iter().all(|date| date.month() != m));
    }
}

pub(crate) fn date_cell(c:&Card,x:f32,y:f32,radius:f32,size:f32,day:u32,selected:bool,today:bool,in_month:bool,hovered:bool){
            if selected || hovered {
                c.circle(
                    x,
                    y,
                    radius,
                    if selected {
                        CALENDAR_ACCENT
                    } else {
                        Color32::from_gray(36)
                    },
                );
            }
            if today && !selected {
                c.ring_centered(x, y, radius, 0.8, CALENDAR_ACCENT);
            }
            let color = match (
                selected,
                in_month,
            ) {
                (true, _) => theme::WHITE,
                (false, true) => Color32::from_gray(219),
                _ => Color32::from_gray(82),
            };
            c.centered_text(
                x,
                y,
                &day.to_string(),
                size,
                W::Regular,
                color,
                H::Center,
            );
 }
