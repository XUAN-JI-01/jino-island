use super::widgets::{step, step_hint};
use super::*;

fn free_tier(ui: &mut egui::Ui) {
    egui::CollapsingHeader::new(crate::tr!("免费额度详情","Free tier details")).id_salt("qweather-free-details").show(ui,|ui|{
        ui.label(crate::tr!("每自然月前 50,000 次免费","First 50,000 requests per calendar month are free"));
        settings_hint(ui,crate::tr!("同一和风开发者账号合计，GeoAPI 与天气预报共享，并非每个 Key 各享一份。超额继续按量计费，不会自动停止。","GeoAPI and Weather Forecast share the developer account's free tier across all keys. Excess requests are billed as you go."));
        settings_hint(ui,crate::tr!("Jino的小岛限制本机每自然月最多 5,000 次请求，包含搜索、测试、刷新和失败尝试；不能限制同账号其他设备、应用或项目的用量。","Jino的小岛 limits this device to 5,000 requests per calendar month, including searches, tests, refreshes, and failed attempts. Usage elsewhere is unaffected."));
        ui.hyperlink_to(crate::tr!("官方计费说明","Official pricing"),"https://dev.qweather.com/docs/finance/pricing/");
    });
}

impl State {
    fn render_message(&self, ui: &mut egui::Ui) {
        if self.test_error.is_some() {
            return;
        }
        if let Some((text, error)) = self.message {
            let ink = if error {
                color(
                    ui.ctx(),
                    Color32::from_rgb(255, 137, 137),
                    Color32::from_rgb(183, 48, 48),
                )
            } else {
                ui.visuals().weak_text_color()
            };
            ui.add(egui::Label::new(RichText::new(text).size(11.5).color(ink)).wrap());
        }
    }
    fn provider_cards(&mut self, ui: &mut egui::Ui) {
        let width = ((ui.available_width() - ui.spacing().item_spacing.x) * 0.5).max(1.);
        ui.horizontal(|ui| {
            for option in [Provider::OpenMeteo, Provider::Qweather] {
                if provider_option(ui, option, option == self.selected, width).clicked() {
                    self.set_provider_draft(option);
                }
            }
        });
        let suffix = if self.displayed != self.selected {
            crate::tr!(" · 所选来源尚未应用", " · selection not applied")
        } else {
            ""
        };
        ui.add_space(5.);
        settings_hint(
            ui,
            &crate::tr!("当前生效：{}{}","Active source: {}{}";self.displayed.name(),suffix),
        );
    }
    fn header(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.strong(crate::tr!("和风配置", "QWeather setup"));
            let action = if self.config_open {
                crate::tr!("收起", "Collapse")
            } else {
                crate::tr!("展开", "Expand")
            };
            if ui.small_button(action).clicked() {
                self.config_open = !self.config_open;
            }
            ui.hyperlink_to(
                crate::tr!("配置网站 ↗", "Console ↗"),
                "https://console.qweather.com/",
            );
            if ui.link(crate::tr!("配置教程 ↗", "Setup guide ↗")).clicked() {
                self.tutorial_open = true;
            }
            // In an unverified expanded draft the city controls may be below the fold.
            // Keep its disabled submission action in the toolbar beside the setup guide.
            if self.config_open && !self.configured() {
                ui.add_enabled(
                    false,
                    egui::Button::new(crate::tr!("保存并启用", "Save and enable")),
                );
            }
        });
    }
    fn credentials(&mut self, ui: &mut egui::Ui) -> bool {
        let known = self.client.as_ref().is_some_and(|c| c.host == self.host);
        let key_hint = if known {
            crate::tr!(
                "已安全保存；填写新 Key 可更换",
                "Saved securely. Enter a new key to replace it."
            )
        } else {
            crate::tr!(
                "粘贴专门为Jino的小岛创建的 API Key",
                "Paste the API key created for Jino的小岛"
            )
        };
        let mut changed = false;
        for (label, id, value, hint, secret) in [
            (
                "API Host",
                "qweather-host",
                &mut self.host,
                crate::tr!("专属域名.qweatherapi.com", "your-host.qweatherapi.com"),
                false,
            ),
            ("API Key", "qweather-key", &mut self.key, key_hint, true),
        ] {
            ui.label(RichText::new(label).size(12.));
            changed |= ui
                .add(
                    egui::TextEdit::singleline(value)
                        .password(secret)
                        .id_salt(id)
                        .desired_width(f32::INFINITY)
                        .hint_text(hint),
                )
                .changed();
        }
        if changed {
            self.invalidate();
        }
        ui.add_space(5.);
        let clear = ui
            .horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        self.testing.is_none(),
                        egui::Button::new(crate::tr!("测试连接", "Test connection")),
                    )
                    .clicked()
                {
                    self.test_connection();
                }
                if self.testing.is_some() {
                    ui.spinner();
                    ui.label(crate::tr!("测试中…", "Testing…"));
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(100));
                }
                ui.add_enabled(
                    known || !self.key.is_empty(),
                    egui::Button::new(crate::tr!("清除本机 Key", "Clear local key")),
                )
                .clicked()
            })
            .inner;
        self.connection_status(ui);
        settings_hint(
            ui,
            crate::tr!(
                "Key 安全保存在 Windows 凭据管理器。",
                "Your key is stored securely in Windows Credential Manager."
            ),
        );
        clear
    }
    fn configuration(&mut self, ui: &mut egui::Ui) -> bool {
        self.header(ui);
        if !self.config_open {
            self.connection_status(ui);
            return false;
        }
        step(
            ui,
            1,
            crate::tr!("创建项目和 API Key", "Create a project and API key"),
        );
        step_hint(ui,1,crate::tr!("在和风控制台创建项目和凭据：点上方「配置网站 ↗」打开控制台，照「配置教程 ↗」的 10 步图文操作。只需 GeoAPI 和天气预报两类权限。","Open the QWeather Console and follow the ten steps in the setup guide. Grant GeoAPI and Weather Forecast permissions."));
        step(
            ui,
            2,
            crate::tr!(
                "填写并测试连接",
                "Enter credentials and test the connection"
            ),
        );
        let clear = self.credentials(ui);
        step(
            ui,
            3,
            crate::tr!("选择城市并启用", "Choose a city and enable"),
        );
        step_hint(ui,3,crate::tr!("在下方「和风城市」搜索并添加城市，然后点「保存并启用」。和风暂不支持自动定位。","Find and add a city under QWeather cities, then click Save and enable. Choose your location manually."));
        free_tier(ui);
        clear
    }
}
impl App {
    fn forget_weather_credential(&mut self) {
        if self.weather_source.displayed == Provider::Qweather {
            self.weather_source.selected = Provider::OpenMeteo;
            self.apply_weather_source();
            self.weather_source.selected = Provider::Qweather;
            if self.weather_source.displayed == Provider::Qweather {
                return;
            }
        }
        let state = &mut self.weather_source;
        state.message = Some(match state.remove_key() {
            Ok(()) => (
                crate::tr!(
                    "本机 Key 已清除。填写并测试新凭据后可重新启用。",
                    "Local key cleared. Enter and test new credentials to re-enable."
                ),
                false,
            ),
            Err(error) => (error.text(), true),
        });
    }
    pub(crate) fn weather_source_settings(&mut self, ui: &mut egui::Ui) {
        settings_label(ui, crate::tr!("天气来源", "Weather source"));
        settings_card(ui, |ui| {
            self.weather_source.provider_cards(ui);
            match self.weather_source.selected {
                Provider::Qweather => {
                    if self.weather_source.configuration(ui) {
                        self.forget_weather_credential();
                    }
                    self.weather_source.render_message(ui);
                }
                Provider::OpenMeteo => {
                    settings_hint(ui,crate::tr!("无需 Key。点击应用后使用 Open-Meteo 自己的城市与定位设置。","No API key needed. Apply to use the city and location settings for Open-Meteo."));
                    if self.weather_source.displayed != Provider::OpenMeteo
                        && ui
                            .button(crate::tr!("应用 Open-Meteo", "Apply Open-Meteo"))
                            .clicked()
                    {
                        self.apply_weather_source();
                    }
                }
            }
        });
    }
}
