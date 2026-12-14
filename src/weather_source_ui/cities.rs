use super::*;
const PROVINCES:&str="北京 天津 河北 山西 内蒙古 辽宁 吉林 黑龙江 上海 江苏 浙江 安徽 福建 江西 山东 河南 湖北 湖南 广东 广西 海南 重庆 四川 贵州 云南 西藏 陕西 甘肃 青海 宁夏 新疆 香港 澳门 台湾";

impl State {
    fn city_input(
        &mut self,
        ui: &mut egui::Ui,
        input_id: egui::Id,
        popup: egui::Id,
    ) -> egui::Response {
        ui.horizontal(|ui| {
            let all = crate::tr!("不限省份", "Any province");
            let mut changed = false;
            egui::ComboBox::from_id_salt("qweather-province")
                .width(108.)
                .height(230.)
                .selected_text(if self.province.is_empty() {
                    all
                } else {
                    self.province.as_str()
                })
                .show_ui(ui, |ui| {
                    for province in std::iter::once("").chain(PROVINCES.split_whitespace()) {
                        changed |= ui
                            .selectable_value(
                                &mut self.province,
                                province.to_owned(),
                                if province.is_empty() { all } else { province },
                            )
                            .changed();
                    }
                });
            let input = ui.add_sized(
                [(ui.available_width() - 38.).max(90.), 32.],
                egui::TextEdit::singleline(&mut self.query)
                    .id(input_id)
                    .margin(egui::vec2(9., 7.))
                    .hint_text(crate::tr!(
                        "输入城市、县或区名称",
                        "Enter a city, county, or district"
                    )),
            );
            let toggle = ui
                .add_sized([30., 32.], egui::Button::new("⌄"))
                .on_hover_text(crate::tr!("展开城市候选", "Show matching cities"));
            if ui.is_enabled() {
                if std::mem::take(&mut self.focus_city) {
                    input.request_focus();
                }
                if toggle.clicked() {
                    ui.memory_mut(|m| m.toggle_popup(popup));
                } else if changed || input.changed() || input.clicked() {
                    ui.memory_mut(|m| m.open_popup(popup));
                }
            }
            input.union(toggle)
        })
        .inner
    }
    fn search_results(&mut self, ui: &mut egui::Ui, moved: bool) -> Option<Location> {
        ui.spacing_mut().item_spacing.y = 2.;
        let mut chosen = None;
        if self.query.trim().is_empty() {
            settings_hint(
                ui,
                crate::tr!(
                    "输入名称或拼音，自动匹配城市、县和区。",
                    "Enter a name or pinyin to search cities, counties, and districts."
                ),
            );
        } else if !self.ready_term() {
            settings_hint(
                ui,
                crate::tr!("继续输入至少两个字母。", "Enter at least two letters."),
            );
        } else if let Some(error) = self.search_error {
            settings_hint(ui, error.text());
            if ui.button(crate::tr!("重新搜索", "Search again")).clicked() {
                self.search();
            }
        } else if self.search.is_some() || !self.search_sent {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::tr!("正在匹配城市…", "Finding cities…"));
            });
        } else if self.results.is_empty() {
            settings_hint(ui,crate::tr!("没有匹配的城市，试试简称或选择省份；乡镇可改搜所属县区。","No matches. Try a shorter name, select a province, or search for the surrounding district."));
        } else {
            egui::ScrollArea::vertical()
                .id_salt("qweather-city-results")
                .max_height(220.)
                .show(ui, |ui| {
                    for (index, place) in self.results.iter().enumerate() {
                        let row = crate::weather_ui::city_option(
                            ui,
                            &place.position,
                            self.city_choice.as_ref() == Some(place),
                            self.config.saved.contains(place),
                        );
                        if index == self.highlighted {
                            ui.painter().rect_stroke(
                                row.rect.shrink(1.),
                                7,
                                (1., ui.visuals().selection.stroke.color),
                                egui::StrokeKind::Inside,
                            );
                            if moved {
                                row.scroll_to_me(None);
                            }
                        }
                        if row.clicked() {
                            chosen = Some(place.clone());
                        }
                    }
                });
        }
        for credit in &self.geo_credits {
            settings_hint(ui, credit);
        }
        chosen
    }
    fn choose_with_keyboard(
        &mut self,
        ui: &mut egui::Ui,
        input: egui::Id,
        popup: egui::Id,
    ) -> (bool, Option<Location>) {
        let open = ui.memory(|m| m.is_popup_open(popup));
        let composition = ui.ctx().viewport(|v| v.ime_composing)
            || ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Ime(_))));
        if composition || !ui.is_enabled() || (!open && !ui.memory(|m| m.has_focus(input))) {
            return (false, None);
        }
        let [down, up, enter] = ui.input_mut(|i| {
            [egui::Key::ArrowDown, egui::Key::ArrowUp, egui::Key::Enter]
                .map(|key| i.consume_key(egui::Modifiers::NONE, key))
        });
        if down {
            if open {
                self.highlighted = (self.highlighted + 1).min(self.results.len().saturating_sub(1));
            }
            ui.memory_mut(|m| m.open_popup(popup));
        } else if up {
            self.highlighted = self.highlighted.saturating_sub(1);
        }
        let selected = enter
            .then(|| self.results.get(self.highlighted).cloned())
            .flatten();
        if enter && selected.is_none() {
            self.search();
            ui.memory_mut(|m| m.open_popup(popup));
        }
        (down || up, selected)
    }
    fn city_picker(&mut self, ui: &mut egui::Ui) {
        let popup = egui::Id::new("qweather-city-options");
        let input = egui::Id::new("qweather-city-input");
        let (moved, key_choice) = self.choose_with_keyboard(ui, input, popup);
        let field = self.city_input(ui, input, popup);
        if !ui.is_enabled() {
            return;
        }
        let now = ui.input(|i| i.time);
        if !ui.ctx().viewport(|v| v.ime_composing) && self.search_due(now) {
            self.search();
        }
        if self.ready_term() && (!self.search_sent || self.search.is_some()) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(60));
        }
        let mouse_choice = egui::popup::popup_below_widget(
            ui,
            popup,
            &field,
            egui::popup::PopupCloseBehavior::CloseOnClickOutside,
            |ui| self.search_results(ui, moved),
        )
        .flatten();
        if let Some(choice) = mouse_choice.or(key_choice) {
            self.choose_city(choice);
            ui.memory_mut(|m| m.close_popup());
        }
    }
    fn selected_location(&self) -> Option<&Location> {
        self.city_choice.as_ref().or(self.picked.as_ref())
    }
}

enum EditCity {
    Pick(Location),
    Remove(Location),
    Add,
    Save,
}
impl App {
    fn qweather_saved_cities(&self, ui: &mut egui::Ui) -> Option<EditCity> {
        let source = &self.weather_source;
        let cities = &source.config.saved;
        let active = source.displayed == Provider::Qweather;
        let accent = color(
            ui.ctx(),
            Color32::from_rgb(96, 164, 255),
            Color32::from_rgb(34, 108, 220),
        );
        let mut edit = None;
        ui.horizontal_wrapped(|ui| {
            ui.strong(crate::tr!("已保存城市", "Saved cities"));
            ui.weak(format!("{} / {}", cities.len(), crate::weather::MAX_CITIES));
            // At capacity keep the selected city's action above the five rows.
            if cities.len() >= crate::weather::MAX_CITIES && source.configured() {
                let selected = source.selected_location().filter(|loc| cities.contains(loc));
                let label = if active && source.tested.is_none() {
                    crate::tr!("应用城市", "Apply city")
                } else {
                    crate::tr!("保存并启用", "Save and enable")
                };
                if ui.add_enabled(selected.is_some(), egui::Button::new(label)).clicked() {
                    edit = Some(EditCity::Save);
                }
                if let Some(city) = selected {
                    ui.weak(&city.position.label);
                }
            }
        });
        for location in cities {
            let position = &location.position;
            let cached = self
                .weather
                .snapshot
                .as_ref()
                .filter(|s| active && s.position.as_ref() == Some(position));
            let (pick, remove) = crate::weather_ui::city_row(
                ui,
                source.picked.as_ref() == Some(location),
                true,
                &position.label,
                &position.region,
                cached,
                accent,
            );
            if remove {
                edit = Some(EditCity::Remove(location.clone()));
            } else if pick {
                edit = Some(EditCity::Pick(location.clone()));
            }
        }
        settings_hint(
            ui,
            match (cities.is_empty(), active) {
                (true, _) => crate::tr!(
                    "还没有保存城市，搜索后点「添加城市」，最多保存 5 个。",
                    "No saved cities. Search and click Add city. You can save up to five."
                ),
                (_, true) => crate::tr!(
                    "点击城市即可切换；只自动更新当前城市。",
                    "Click a city to switch. Only the active city updates automatically."
                ),
                (_, false) => crate::tr!(
                    "选择一个已保存城市，再点「保存并启用」。",
                    "Choose a saved city, then click Save and enable."
                ),
            },
        );
        edit
    }
    fn qweather_city_form(&mut self, ui: &mut egui::Ui) -> Option<EditCity> {
        let s = &mut self.weather_source;
        let verified = s.configured();
        let full = s.config.saved.len() >= crate::weather::MAX_CITIES;
        let active = s.displayed == Provider::Qweather && s.tested.is_none();
        settings_hint(
            ui,
            if verified {
                crate::tr!(
                    "和风暂不支持自动定位，请手动选择城市。",
                    "Choose a city manually for QWeather."
                )
            } else {
                crate::tr!(
                    "自动定位不可用：先填写 Host / Key 并通过连接测试，再选择城市。",
                    "Enter and test your host and key, then select a city manually."
                )
            },
        );
        ui.add_enabled_ui(verified, |ui| s.city_picker(ui));
        let exists = s
            .city_choice
            .as_ref()
            .is_some_and(|place| s.config.saved.contains(place));
        let add = ui
            .horizontal_wrapped(|ui| {
                let add = ui
                    .add_enabled(
                        verified && s.city_choice.is_some() && !exists && !full,
                        egui::Button::new(crate::tr!("添加城市", "Add city")),
                    )
                    .clicked();
                let message = if exists {
                    crate::tr!("这个城市已保存", "This city is already saved")
                } else if full {
                    crate::tr!(
                        "已保存 5 个城市，移除一个后可继续添加。",
                        "Five cities saved. Remove one to add another."
                    )
                } else if s.city_choice.is_none() {
                    crate::tr!(
                        "输入关键词后，从下拉列表选择具体地区。",
                        "Search and select an area from the dropdown."
                    )
                } else {
                    crate::tr!(
                        "添加后可随时在上方列表切换。",
                        "Switch to saved cities from the list above."
                    )
                };
                settings_hint(ui, message);
                add
            })
            .inner;
        let target = s.selected_location();
        if let Some(l) = target {
            settings_hint(
                ui,
                &crate::tr!("已选择：{} · {}","Selected: {} · {}";l.position.label,l.position.region),
            );
        }
        ui.add_space(7.);
        let can_save = verified && target.is_some_and(|loc| !full || s.config.saved.contains(loc));
        let save = !(full && verified) && (!s.config_open || verified)
            && ui
                .add_enabled(
                    can_save,
                    egui::Button::new(if active {
                        crate::tr!("应用城市", "Apply city")
                    } else {
                        crate::tr!("保存并启用", "Save and enable")
                    }),
                )
                .clicked();
        if save {
            Some(EditCity::Save)
        } else if add {
            Some(EditCity::Add)
        } else {
            None
        }
    }
    fn city_action(&mut self, edit: EditCity) {
        match edit {
            EditCity::Remove(place) => self.qweather_remove_city(&place),
            EditCity::Add => self.qweather_add_city(),
            EditCity::Pick(place) => {
                let s = &mut self.weather_source;
                s.query.clear();
                s.reset_search();
                s.picked = Some(place.clone());
                if s.displayed == Provider::Qweather && s.tested.is_none() {
                    self.qweather_select_location(place);
                }
            }
            EditCity::Save => {
                let s = &mut self.weather_source;
                if s.tested.is_some() || s.displayed != Provider::Qweather {
                    self.apply_weather_source();
                    return;
                }
                let Some(place) = s.selected_location().cloned() else {
                    return;
                };
                if let Err(msg) = s.remember_city(place.clone()) {
                    s.message = Some((msg, true));
                    return;
                }
                s.query.clear();
                s.reset_search();
                self.qweather_select_location(place);
            }
        }
    }
    fn account_usage(&mut self, ui: &mut egui::Ui) {
        settings_label(ui, crate::tr!("和风用量", "QWeather usage"));
        settings_card(ui, |ui| {
            let sample = &mut self.weather_source.usage_sample;
            if sample.is_none_or(|(t,_)| t.elapsed().as_secs() >= 2) {
                *sample = Some((std::time::Instant::now(), qweather::totals()));
            }
            if let Some((_,Ok((today,month)))) = *sample {
                for (title,n,cap,label) in [
                    (crate::tr!("本机今日已请求","Local today"),today,qweather::DAY_LIMIT,"1,000"),
                    (crate::tr!("本机本月已请求","Local this month"),month,qweather::LIMIT,"5,000")
                ] {
                    ui.horizontal(|ui| {
                        ui.label(title);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.strong(format!("{n} / {label}"))
                        });
                    });
                    let f = (n as f32 / cap as f32).min(1.);
                    let ink = if f >= 0.9 {Color32::from_rgb(241,151,55)} else {Color32::from_rgb(48,184,108)};
                    ui.add(egui::ProgressBar::new(f).fill(ink).desired_height(5.));
                    ui.add_space(5.);
                }
            } else {ui.label(Error::Storage.text());}
            settings_hint(ui,crate::tr!("达到任一上限即暂停和风请求。按本机日期统计，含测试、搜索和失败尝试。","Either limit pauses QWeather requests. Local dates apply. Tests, searches and failed attempts count."));
            super::guide::policy(ui);
        });
        settings_label(ui, crate::tr!("更新与数据", "Updates and data"));
        settings_card(ui, |ui| {
            if self.weather_source.hybrid_location().is_some() {
                ui.horizontal_wrapped(|ui| {
                    ui.hyperlink_to("Open-Meteo",Provider::OpenMeteo.url());
                    ui.label(crate::tr!("实况与预报约每 15 分钟更新 · CC BY 4.0","Conditions and forecasts every 15 min · CC BY 4.0"));
                });
                ui.hyperlink_to(crate::tr!("城市和预警来自和风天气","Cities and alerts by QWeather"), Provider::Qweather.url());
                if let Some(error) = &self.weather.error {settings_hint(ui, error);}
                return;
            }
            ui.hyperlink_to(
                crate::tr!("天气数据来自 QWeather", "Weather data by QWeather"),
                Provider::Qweather.url(),
            );
            let (current, daily) = self.weather_source.runtime.stamps();
            settings_hint(
                ui,
                &crate::tr!("实况更新：{} · 预报更新：{}","Current update: {} · Forecast update: {}";updated_at(current),updated_at(daily)),
            );
            settings_hint(ui,crate::tr!("实况约 60 分钟、预报约 6 小时刷新。降水概率为日夜较高值。","Current conditions refresh about hourly and the forecast about every six hours. Precipitation shows the higher chance between day and night."));
            if let Some(error) = self.weather_source.runtime.error {
                settings_hint(ui, error.text());
            }
            if let Some(weather) = &self.weather.snapshot {
                for credit in &weather.attributions {
                    ui.label(credit);
                }
            }
        });
    }
    pub(crate) fn qweather_city_settings(&mut self, ui: &mut egui::Ui) {
        settings_label(ui, crate::tr!("和风城市", "QWeather cities"));
        settings_card(ui, |ui| {
            let list_choice = self.qweather_saved_cities(ui);
            ui.add_space(7.);
            ui.separator();
            ui.add_space(6.);
            let form_action = self.qweather_city_form(ui);
            if let Some(action) = form_action.or(list_choice) {
                self.city_action(action);
            }
        });
        if self.weather_source.displayed == Provider::Qweather {
            self.account_usage(ui);
        }
    }
}
