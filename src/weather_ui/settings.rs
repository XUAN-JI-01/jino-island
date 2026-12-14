use super::*;
use crate::extras::{settings_card, settings_hint, settings_label};
use crate::qweather::Provider;
use crate::settings_theme::color;
use egui::{RichText, Ui};

fn hero_metrics(c: &Card, report: &weather::Snapshot, width: f32) {
    c.fill(
        12.,
        108.,
        width - 24.,
        32.,
        10.,
        Color32::from_black_alpha(46),
    );
    let stats = [
        report
            .feels
            .map(|v| crate::tr!("体感 {v:.0}°","Feels like {v:.0}°";)),
        report
            .humidity
            .map(|v| crate::tr!("湿度 {v}%","Humidity {v}%";)),
        report
            .wind
            .map(|v| crate::tr!("风速 {v:.0} km/h","Wind {v:.0} km/h";)),
        report
            .sunrise
            .as_ref()
            .zip(report.sunset.as_ref())
            .map(|(a, b)| crate::tr!("日出 {a} · 日落 {b}","Sunrise {a} · Sunset {b}";)),
    ];
    let mut cursor = 24.;
    for (label_index, text) in stats.into_iter().flatten().enumerate() {
        let advance = c.text_w(&text, 11.5, W::Regular);
        if cursor + advance > width - 150. {
            break;
        }
        if label_index > 0 {
            c.fill(
                cursor - 9.,
                117.,
                1.,
                14.,
                0.5,
                Color32::from_white_alpha(50),
            );
        }
        c.text(
            cursor,
            128.5,
            &text,
            11.5,
            W::Regular,
            Color32::from_white_alpha(205),
            H::Left,
        );
        cursor += advance + 18.;
    }
}
impl App {
    fn weather_hero(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let (bounds, hit) = ui.allocate_exact_size(egui::vec2(width, 150.), egui::Sense::hover());
        let c = Card::new(ui, bounds.min, bounds);
        let ctx = ui.ctx();
        let now = ctx.input(|i| i.time);
        let phase = ambient_clock(ctx, hit.id.with("ambient"), hit.hovered(), now);
        let report = self.weather.snapshot.as_ref();
        let condition = report.map(|s| weather::kind(s.code, s.day));
        let (top, bottom) = condition.map(hero_colors).unwrap_or((
            Color32::from_rgb(86, 94, 112),
            Color32::from_rgb(52, 58, 72),
        ));
        c.vgrad(0., 0., width, 150., 14., top, bottom);
        c.glow(width - 80., 64., 62., Color32::from_white_alpha(30));
        let faint = Color32::from_white_alpha(160);
        let soft = Color32::from_white_alpha(205);
        let Some(report) = report else {
            icon_at(&c, width - 74., 68., 70., Kind::Cloud, Some(phase));
            c.text(
                22.,
                40.,
                crate::tr!("天气", "Weather"),
                15.,
                W::Semibold,
                theme::WHITE,
                H::Left,
            );
            c.text(
                22.,
                84.,
                if self.weather.loading {
                    crate::tr!("正在获取天气…", "Fetching weather…")
                } else {
                    crate::tr!("尚无天气数据", "No weather data yet")
                },
                22.,
                W::Bold,
                theme::WHITE,
                H::Left,
            );
            c.text(
                22.,
                108.,
                crate::tr!(
                    "选择定位方式并应用位置后，这里会显示当前天气。",
                    "Choose and apply a location to see current weather here."
                ),
                11.5,
                W::Regular,
                soft,
                H::Left,
            );
            return;
        };
        let kind = condition.unwrap_or(Kind::Cloud);
        c.glow(width - 74., 66., 64., paint::alpha(tint(kind), 0.30));
        icon_at(&c, width - 74., 66., 76., kind, Some(phase));
        location_glyph(&c, 26., 30., theme::WHITE, top);
        let place = c.fit(&report.place, 15., W::Semibold, (width - 200.).max(40.));
        let name_width = c.text(35., 35., &place, 15., W::Semibold, theme::WHITE, H::Left);
        if let Some(coordinates) = report.position.as_ref().filter(|p| !p.region.is_empty()) {
            let room = (width - 220. - name_width).max(40.);
            c.text(
                43. + name_width,
                35.,
                &c.fit(&coordinates.region, 11.5, W::Regular, room),
                11.5,
                W::Regular,
                faint,
                H::Left,
            );
        }
        let after = 32.
            + paint_temp(
                &c,
                22.,
                88.,
                &temp_text(report.temp),
                46.,
                W::Bold,
                theme::WHITE,
                H::Left,
            );
        c.text(
            after,
            70.,
            report.description(),
            14.,
            W::Semibold,
            theme::WHITE,
            H::Left,
        );
        if let Some((high, low)) = report.high.zip(report.low) {
            c.text(
                after,
                89.,
                &crate::tr!("最高 {high:.0}°  最低 {low:.0}°","High {high:.0}°  Low {low:.0}°";),
                11.5,
                W::Regular,
                soft,
                H::Left,
            );
        }
        hero_metrics(&c, report, width);
        let ready = self.weather_can_refresh();
        let x = width - 32.;
        let control = ui.interact(
            c.rect(x - 13., 111., 26., 26.),
            ui.id().with("weather-hero-refresh"),
            if ready {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            },
        );
        let hover = ctx.animate_bool_with_time(control.id, ready && control.hovered(), 0.12);
        c.circle(
            x,
            124.,
            13.,
            Color32::from_white_alpha((34. + 40. * hover) as u8),
        );
        let rotation = if self.weather.loading {
            ctx.request_repaint();
            now as f32 * 6.
        } else {
            0.
        };
        paint::reset(
            &c.scaled(x, 124., 0.95),
            x,
            124.,
            rotation,
            if ready || self.weather.loading {
                theme::WHITE
            } else {
                faint
            },
        );
        c.text(
            x - 20.,
            128.5,
            &crate::tr!("更新于 {}","Updated {}";weather::clock(report.at)),
            11.,
            W::Regular,
            faint,
            H::Right,
        );
        let hint = if ready {
            crate::tr!(
                "刷新天气；自动模式会重新定位",
                "Refresh weather and recheck your location in Auto mode"
            )
        } else {
            crate::tr!(
                "刚刚刷新过，请稍后再试",
                "Just refreshed. Try again shortly."
            )
        };
        if control.on_hover_text(hint).clicked() && ready {
            self.weather_refresh();
        }
    }
    fn saved_open_meteo(&mut self, ui: &mut Ui) {
        let accent = color(
            ui.ctx(),
            Color32::from_rgb(96, 164, 255),
            Color32::from_rgb(34, 108, 220),
        );
        settings_label(ui, crate::tr!("城市", "Cities"));
        settings_card(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.;
            let mut choose = None;
            let mut delete = None;
            let choices = std::iter::once(None).chain(self.settings.weather_saved.iter().map(Some));
            for place in choices {
                let name = place.map_or("", |position| position.label.as_str());
                let cache = self.weather.cached_for(name, place);
                let auto_detail;
                let (title, detail) = if let Some(position) = place {
                    (name, position.region.as_str())
                } else {
                    auto_detail=cache.map(|s|crate::tr!("按网络出口识别 · 当前为 {}","Based on your network · Currently {}";s.place))
                            .unwrap_or_else(||crate::tr!("按网络出口识别所在城市；使用代理时可能是代理所在地","Detect the city from your network. If you use a proxy, its location may appear instead.").to_owned());
                    (crate::tr!("自动定位", "Auto-detect"), auto_detail.as_str())
                };
                let (picked, removed) = city_row(
                    ui,
                    place == self.settings.weather_position.as_ref(),
                    place.is_some(),
                    title,
                    detail,
                    cache,
                    accent,
                );
                if picked {
                    choose = Some(place.cloned());
                }
                if removed {
                    delete = place.cloned();
                }
            }
            if let Some(position) = delete {
                self.remove_weather_city(&position);
            } else if let Some(position) = choose {
                self.switch_weather_city(position);
            }
            ui.add_space(4.);
            settings_hint(
                ui,
                &crate::tr!("最多保存 {} 个城市。点上方列表或岛上天气页的地点就能切换；只有当前城市会在后台定时更新。","Save up to {} cities. Switch from this list or the island weather page. Only the active city updates in the background.";weather::MAX_CITIES),
            );
        });
    }
    fn add_open_meteo(&mut self, ui: &mut Ui) {
        settings_label(ui, crate::tr!("添加城市", "Add a city"));
        settings_card(ui, |ui| {
            if self.settings.weather_saved.len() >= weather::MAX_CITIES {
                settings_hint(
                    ui,
                    &crate::tr!("已保存 {} 个城市，删除一个后再添加。","{} cities saved. Remove one to add another.";weather::MAX_CITIES),
                );
                return;
            }
            let entered = self.weather_city_picker(ui);
            let picked = self.weather.picked_city();
            let exists = picked.is_some_and(|v| self.settings.weather_saved.contains(v));
            let valid = picked.is_some() && !exists;
            let clicked = ui
                .horizontal(|ui| {
                    let accent = color(
                        ui.ctx(),
                        Color32::from_rgb(96, 164, 255),
                        Color32::from_rgb(34, 108, 220),
                    );
                    let mut button = egui::Button::new(crate::tr!("添加", "Add")).corner_radius(8);
                    if valid {
                        button = button.fill(accent);
                    }
                    let clicked = ui
                        .add_enabled_ui(valid, |ui| ui.add_sized([88., 32.], button))
                        .inner
                        .clicked();
                    if exists {
                        settings_hint(
                            ui,
                            crate::tr!("这个城市已经在列表里", "This city is already in the list"),
                        );
                    } else if picked.is_none() {
                        settings_hint(
                            ui,
                            crate::tr!(
                                "先从下拉列表确认具体地区",
                                "Choose an area from the list first"
                            ),
                        );
                    }
                    clicked
                })
                .inner;
            if valid && (entered || clicked) {
                self.add_weather_city();
            }
        });
    }
    fn weather_data_info(&self, ui: &mut Ui) {
        let source = self.weather_source.displayed;
        settings_label(ui, crate::tr!("更新与数据", "Updates and data"));
        settings_card(ui, |ui| {
            let row = |ui: &mut Ui, title: &str, right: &str| {
                ui.horizontal(|ui| {
                    ui.set_min_height(26.);
                    ui.label(title);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.weak(right)
                    });
                });
            };
            row(
                ui,
                crate::tr!("自动更新", "Auto-update"),
                crate::tr!("每 15 分钟", "Every 15 min"),
            );
            ui.separator();
            row(
                ui,
                crate::tr!("离线时", "When offline"),
                crate::tr!(
                    "保留上次天气，温度转灰提示",
                    "Keep the last reading and dim the temperature"
                ),
            );
            ui.separator();
            ui.horizontal(|ui| {
                ui.set_min_height(26.);
                ui.label(crate::tr!("数据来源", "Data source"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.hyperlink_to("CC BY 4.0", "https://creativecommons.org/licenses/by/4.0/");
                    ui.weak("·");
                    ui.hyperlink_to(source.name(), source.url());
                });
            });
        });
    }
    pub(crate) fn weather_settings(&mut self, ui: &mut Ui) {
        if !ui.is_enabled() {
            ui.memory_mut(|m| m.close_popup());
        }
        ui.add_space(4.);
        let previous = self.weather_source.selected;
        let current = self.weather_source.displayed;
        if previous == current {
            self.weather_hero(ui);
            ui.add_space(5.);
            ui.horizontal_wrapped(|ui| {
                ui.weak(crate::tr!("天气数据来自", "Weather data by"));
                let forecast = self.weather_source.forecast_provider();
                ui.hyperlink_to(forecast.name(), forecast.url());
                if self.weather_source.hybrid_location().is_some() {
                    ui.hyperlink_to(crate::tr!("城市与预警 · 和风天气","Cities & alerts · QWeather"), Provider::Qweather.url());
                }
                ui.weak(crate::tr!(
                    "· 离线时保留上次天气，温度转灰提示",
                    "· Offline: keeps the last reading and dims the temperature"
                ));
            });
            ui.add_space(8.);
        }
        self.weather_source_settings(ui);
        if self.weather_source.selected != previous && previous == current {
            ui.ctx()
                .request_discard(crate::tr!("天气来源已切换", "Weather source switched"));
        }
        ui.add_space(12.);
        if self.weather_source.selected == Provider::Qweather {
            self.qweather_city_settings(ui);
            self.warning_settings(ui);
            return;
        }
        if previous != current {
            return;
        }
        if let Some(error) = &self.weather.error {
            ui.add_space(6.);
            let fill = color(
                ui.ctx(),
                Color32::from_rgb(64, 44, 24),
                Color32::from_rgb(255, 240, 224),
            );
            let ink = color(ui.ctx(), WARN, Color32::from_rgb(155, 84, 24));
            egui::Frame::new()
                .fill(fill)
                .corner_radius(10)
                .inner_margin(egui::Margin::symmetric(14, 9))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.add(
                        egui::Label::new(RichText::new(format!("⚠  {error}")).size(12.).color(ink))
                            .wrap(),
                    );
                });
        }
        self.warning_settings(ui);
        self.saved_open_meteo(ui);
        self.add_open_meteo(ui);
        self.weather_data_info(ui);
    }
}
