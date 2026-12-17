use super::*;
use egui::CursorIcon;

enum Action {
    Dismiss,
    Choose(Option<weather::Position>),
    Settings,
}
struct Row<'a> {
    position: Option<&'a weather::Position>,
    label: &'a str,
    detail: &'a str,
    report: Option<&'a weather::Snapshot>,
}

impl App {
    fn place_bounds(&self, c: &Card, open: f32) -> (f32, f32, f32, f32) {
        if let Some(report) = &self.weather.snapshot {
            let width = place_width(c, &report.place);
            use crate::paint::island_frame::{LEAD,AXIS,ACTION_FONT};
            location_glyph(c, LEAD+6., AXIS, theme::WHITE, Color32::TRANSPARENT);
            c.centered_text(LEAD+16., AXIS, &c.fit(&report.place,ACTION_FONT,W::Semibold,PLACE_MAX),ACTION_FONT,W::Semibold,theme::WHITE,H::Left);
            chevron_down(c, LEAD+23. + width, AXIS, open);
            return (LEAD, AXIS-10., width + 31., 20.);
        }
        let label = if self.uses_qweather() {
            self.weather_source
                .config
                .location
                .as_ref()
                .map(|l| l.position.label.as_str())
                .unwrap_or_else(|| crate::tr!("选择和风城市", "Choose a QWeather city"))
        } else if self.settings.weather_city.trim().is_empty() {
            crate::tr!("自动定位", "Auto-detect")
        } else {
            self.settings.weather_city.as_str()
        };
        let text = c.fit(label, 10.5, W::Regular, 140.);
        let width = c.text_w(&text, 10.5, W::Regular) + 24.;
        let x = (419. - width) * 0.5;
        location_glyph(c, x + 5., 146., theme::GRAY, Color32::BLACK);
        c.text(x + 12., 150., &text, 10.5, W::Regular, theme::GRAY, H::Left);
        chevron_down(c, x + width - 4., 146.5, open);
        (x - 6., 137., width + 12., 19.)
    }
    fn island_locations(&self) -> Vec<Row<'_>> {
        if self.uses_qweather() {
            return self
                .weather_source
                .config
                .saved
                .iter()
                .map(|place| {
                    let p = &place.position;
                    Row {
                        position: Some(p),
                        label: &p.label,
                        detail: &p.region,
                        report: self
                            .weather
                            .snapshot
                            .as_ref()
                            .filter(|s| s.position.as_ref() == Some(p)),
                    }
                })
                .collect();
        }
        let auto = self.weather.cached_for("", None);
        let current = Row {
            position: None,
            label: crate::tr!("自动定位", "Auto-detect"),
            detail: auto.map_or(crate::tr!("按网络出口", "By network location"), |s| {
                s.place.as_str()
            }),
            report: auto,
        };
        std::iter::once(current)
            .chain(self.settings.weather_saved.iter().map(|p| Row {
                position: Some(p),
                label: &p.label,
                detail: p.region.split(" · ").next().unwrap_or(""),
                report: self.weather.cached_for(&p.label, Some(p)),
            }))
            .collect()
    }
    fn draw_city_menu(&self, c: &Card, progress: f32) -> Option<Action> {
        let mut action = None;
        if c.live
            && self.weather.picker_open
            && c.hit(0., 0., 419., WEATHER_H, "weather-picker-backdrop")
                .clicked()
        {
            action = Some(Action::Dismiss);
        }
        let rows = self.island_locations();
        let height = 10. + 27. * (rows.len() + 1) as f32;
        let top = (WEATHER_H - height - 10.).clamp(34., 124.);
        let animated = c.faded(progress).scaled(112., top, 0.94 + 0.06 * progress);
        let canvas = if progress < 1. {
            animated.ghost()
        } else {
            animated
        };
        let bg = Color32::from_rgb(30, 30, 34);
        canvas.fill(
            90.,
            top + 2.,
            204.,
            height + 4.,
            12.,
            Color32::from_black_alpha(90),
        );
        canvas.fill(92., top, 200., height, 11., bg);
        canvas.stroke(
            92.,
            top,
            200.,
            height,
            11.,
            0.8,
            Color32::from_white_alpha(22),
        );
        let active = if self.uses_qweather() {
            self.weather_source
                .config
                .location
                .as_ref()
                .map(|v| &v.position)
        } else {
            self.settings.weather_position.as_ref()
        };
        for (index, row) in rows.iter().enumerate() {
            let y = top + 5. + 27. * index as f32;
            let button = canvas
                .hit(96., y, 192., 26., ("weather-picker-row", index))
                .on_hover_cursor(CursorIcon::PointingHand);
            let selected = row.position == active;
            let hover = canvas.hover_t(&button).0;
            if selected || hover > 0. {
                canvas.fill(
                    96.,
                    y,
                    192.,
                    26.,
                    7.,
                    Color32::from_white_alpha(if selected { 14 } else { (10. * hover) as u8 }),
                );
            }
            if let Some(report) = row.report {
                icon(
                    &canvas,
                    110.,
                    y + 13.,
                    14.,
                    weather::kind(report.code, report.day),
                );
            } else if row.position.is_none() {
                location_glyph(&canvas, 110., y + 13.5, theme::GRAY, bg);
            } else {
                canvas.circle(110., y + 13., 2., theme::DIM);
            }
            let name = canvas.fit(row.label, 11.5, W::Semibold, 82.);
            let after = 130.
                + canvas.text(
                    124.,
                    y + 17.5,
                    &name,
                    11.5,
                    W::Semibold,
                    if selected { theme::CYAN } else { theme::WHITE },
                    H::Left,
                );
            let temp = row.report.map_or(0., |s| {
                paint_temp(
                    &canvas,
                    278.,
                    y + 17.5,
                    &temp_text(s.temp),
                    11.,
                    W::Semibold,
                    theme::GRAY,
                    H::Right,
                )
            });
            let room = 270. - after - temp;
            if room > 18. {
                canvas.text(
                    after,
                    y + 17.,
                    &canvas.fit(row.detail, 9.5, W::Regular, room),
                    9.5,
                    W::Regular,
                    theme::DIM,
                    H::Left,
                );
            }
            if button.clicked() {
                action = Some(Action::Choose(row.position.cloned()));
            }
        }
        let y = top + 5. + 27. * rows.len() as f32;
        canvas.seg(
            (104., y + 0.5),
            (280., y + 0.5),
            0.7,
            Color32::from_white_alpha(18),
        );
        let manage = canvas
            .hit(96., y + 2., 192., 25., "weather-picker-manage")
            .on_hover_cursor(CursorIcon::PointingHand);
        let hover = canvas.hover_t(&manage).0;
        if hover > 0. {
            canvas.fill(
                96.,
                y + 2.,
                192.,
                25.,
                7.,
                Color32::from_white_alpha((10. * hover) as u8),
            );
        }
        let count = if self.uses_qweather() {
            self.weather_source.config.saved.len()
        } else {
            self.settings.weather_saved.len()
        };
        canvas.text(
            110.,
            y + 19.,
            "＋",
            11.,
            W::Semibold,
            theme::GRAY,
            H::Center,
        );
        canvas.text(
            124.,
            y + 19.,
            if count >= weather::MAX_CITIES {
                crate::tr!("管理城市", "Manage cities")
            } else {
                crate::tr!("添加或管理城市", "Add or manage cities")
            },
            11.,
            W::Regular,
            theme::GRAY,
            H::Left,
        );
        if manage.clicked() {
            action = Some(Action::Settings);
        }
        if c.live && self.weather.picker_open && c.ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            action = Some(Action::Dismiss);
        }
        action
    }
    pub(super) fn place_menu(&mut self, c: &Card) {
        let ctx = c.ui.ctx();
        let id = egui::Id::new(("weather-picker", c.live));
        let open = ctx.animate_bool_with_time(id, self.weather.picker_open, 0.16);
        let (x, y, w, h) = self.place_bounds(c, open);
        let trigger = c
            .hit(x, y, w, h, "weather-place")
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(crate::tr!("切换城市", "Switch city"));
        let hover = c.hover_t(&trigger).0;
        if hover > 0. {
            c.fill(
                x,
                y,
                w,
                h,
                h * 0.5,
                Color32::from_white_alpha((14. * hover) as u8),
            );
        }
        if trigger.clicked() {
            self.weather.picker_open = !self.weather.picker_open;
        }
        if open > 0. {
            if let Some(action) = self.draw_city_menu(c, open) {
                self.weather.picker_open = false;
                match action {
                    Action::Choose(place) => self.switch_weather_city(place),
                    Action::Settings => {
                        self.settings_tab = 12;
                        self.open_settings();
                    }
                    Action::Dismiss => {}
                }
            }
            if c.live && open < 1. {
                ctx.request_repaint();
            }
        }
    }
}
