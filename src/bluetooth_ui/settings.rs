use super::*;
use crate::extras::{setting_row, settings_control_row_right, settings_hint, settings_segmented};
impl App {
    pub(crate) fn wireless_alias_settings(&mut self,ui:&mut egui::Ui) {
        ui.collapsing(crate::tr!("设备显示名称", "Device display names"), |ui| {
            if self.wireless_devices.is_empty() {
                settings_hint(ui, crate::tr!("连接设备后可自定义名称。", "Connect a device to give it a name."));
            }
            for d in &self.wireless_devices {
                ui.push_id(("wireless-alias", &d.id), |ui| {
                    let mut alias = self.settings.dabai.wireless_aliases.get(&d.id).cloned().unwrap_or_default();
                    ui.label(&d.name);
                    if ui.add(egui::TextEdit::singleline(&mut alias).char_limit(32)
                        .hint_text(crate::tr!("使用系统名称", "Use system name"))).changed() {
                        if alias.is_empty() { self.settings.dabai.wireless_aliases.remove(&d.id); }
                        else { self.settings.dabai.wireless_aliases.insert(d.id.clone(), alias); }
                    }
                });
            }
        });
    }
    pub(crate) fn wireless_resident_settings(&mut self, ui: &mut egui::Ui) {
        let prefs = &mut self.settings;
        let styles = [
            (0, crate::tr!("环 + 数字", "Ring + number")),
            (1, crate::tr!("只显示环", "Ring only")),
        ];
        settings_control_row_right(ui, crate::tr!("常驻样式", "Display style"), |ui| {
            settings_segmented(ui, &mut prefs.bluetooth_resident_style, &styles, 76.);
        });
        let message = match prefs.bluetooth_resident_style {
            0 => crate::tr!("显示电量环和百分比", "Show the battery ring and percentage"),
            _ => crate::tr!(
                "电量偏低或充电时显示百分比",
                "Show the percentage when low or charging"
            ),
        };
        settings_hint(ui, message);
        ui.separator();
        let modes = [
            (false, crate::tr!("自动", "Auto")),
            (true, crate::tr!("自定义", "Custom")),
        ];
        settings_control_row_right(ui, crate::tr!("常驻设备", "Pinned devices"), |ui| {
            settings_segmented(ui, &mut prefs.bluetooth_resident_custom, &modes, 62.);
        });
        if !prefs.bluetooth_resident_custom {
            settings_hint(
                ui,
                crate::tr!(
                    "自动挑电量最低的设备常驻",
                    "Automatically show devices with the lowest battery"
                ),
            );
            return;
        }
        settings_hint(
            ui,
            crate::tr!(
                "优先显示所选设备中电量较低的设备",
                "Prioritize selected devices with the lowest battery"
            ),
        );
        let now = Instant::now();
        let mut any = false;
        for d in self
            .wireless_devices
            .iter()
            .filter(|d| state::eligible(d, now))
        {
            any = true;
            let label = format!("{} · {}", prefs.dabai.wireless_name(&d.id, &d.name), state::battery_label(d));
            let mut selected = prefs.bluetooth_pinned.contains(&d.id);
            if ui
                .push_id(&d.id, |ui| setting_row(ui, &label, "", &mut selected))
                .inner
            {
                prefs.bluetooth_pinned.retain(|id| id != &d.id);
                if selected {
                    prefs.bluetooth_pinned.push(d.id.clone());
                }
            }
        }
        if !any {
            settings_hint(
                ui,
                crate::tr!(
                    "连接可常驻的无线设备后，可以在这里设置。",
                    "Connect an eligible wireless device to select it here."
                ),
            );
        }
    }
    #[cfg(windows)]
    pub(crate) fn builtin_wireless_settings(&mut self, ui: &mut egui::Ui) {
        use crate::extras::{settings_card, settings_label};
        let Some(package) = self.wireless_compat_store().package() else {
            return;
        };
        settings_label(ui, "设备兼容");
        settings_card(ui, |ui| {
            let count = package.receivers().len();
            ui.collapsing(
                format!("内置接收器名单 · {count} 组硬件 ID"),
                |ui| {
                    ui.weak(format!(
                        "识别表 v{}。电量以设备实际报告为准。",
                        package.version()
                    ));
                    egui::ScrollArea::vertical()
                        .id_salt("built-in-radio-list")
                        .max_height(144.)
                        .show_rows(ui, 18., count, |ui, rows| {
                            for ((vendor, product), label) in
                                package.receivers().skip(rows.start).take(rows.len())
                            {
                                ui.horizontal(|ui| {
                                    ui.monospace(format!("{vendor:04X}:{product:04X}"));
                                    ui.label(label);
                                });
                            }
                        });
                },
            );
            let status = self.wireless_enhancement.status();
            let mut enabled = status.enabled;
            let changed=setting_row(ui,crate::tr!("增强电量读取","Enhanced battery readings"),crate::tr!("部分接收器需要额外的只读电量组件，开启后按需获取。","Some receivers use an additional read-only battery component. It is fetched when needed."),&mut enabled);
            if changed {
                let repaint = ui.ctx().clone();
                if let Err(message) =
                    self.wireless_enhancement
                        .set_enabled(enabled, true, move || repaint.request_repaint())
                {
                    ui.label(message);
                }
            }
            if status.busy {
                ui.weak("正在准备电量组件…");
            }
            if let Some(reason) = status.error {
                ui.label(reason);
                if ui.small_button("重试").clicked() {
                    let repaint = ui.ctx().clone();
                    self.wireless_enhancement
                        .retry(move || repaint.request_repaint());
                }
            }
        });
    }
}
