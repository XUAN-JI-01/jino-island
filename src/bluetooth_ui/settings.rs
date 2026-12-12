use super::*;
use crate::extras::{setting_row, settings_control_row_right, settings_hint, settings_segmented};
impl App {
    pub(crate) fn connected_device_settings(&mut self,ui:&mut egui::Ui) {
        let slots=self.wireless_slots();
        let mut toggle=None;
        let mut count=0;
        for (index,d) in self.wireless_devices.iter().enumerate().filter(|(_,d)|d.connected) {
            if count>0 {ui.separator();}
            count+=1;
            ui.push_id(("device-settings",&d.id),|ui| {
                let width=(ui.available_width()-84.).max(60.);
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(egui::vec2(width,0.),egui::Layout::top_down(egui::Align::Min),|ui|{
                        ui.set_min_width(width);
                        let mut alias=self.settings.dabai.wireless_aliases.get(&d.id).cloned().unwrap_or_default();
                        let edit=egui::TextEdit::singleline(&mut alias).id_salt("name").char_limit(32)
                            .hint_text(&d.name).desired_width(width.min(275.));
                        if ui.add(edit).on_hover_text(crate::tr!("编辑设备名，清空可恢复系统名称","Edit name or clear to restore the system name")).changed(){
                            if alias.trim().is_empty(){self.settings.dabai.wireless_aliases.remove(&d.id);}
                            else{self.settings.dabai.wireless_aliases.insert(d.id.clone(),alias);}
                        }
                        let mut detail=d.connection_label().to_owned();
                        if d.peer_online==Some(false) {detail.push_str(crate::tr!(" · 外设离线"," · Peripheral offline"));}
                        if !d.stale_at(Instant::now()){
                            if state::charge(d,self.wireless_fx.get(&d.id))==Some(true) {
                                detail.push_str(crate::tr!(" · 充电中"," · Charging"));
                            }else if d.battery.is_some(){detail.push_str(" · ");detail.push_str(&state::battery_label(d));}
                        }
                        ui.small(detail);
                    });
                    ui.label(crate::tr!("常驻","Pin"));
                    let mut on=self.settings.show_bluetooth && if self.settings.bluetooth_resident_custom{
                        self.settings.bluetooth_pinned.contains(&d.id)
                    }else{slots.contains(&Some(index))};
                    if crate::extras::setting_switch(ui,&mut on,crate::tr!("在岛上常驻","Pin to island")) {toggle=Some(index);}
                });
            });
        }
        if let Some(i)=toggle {
            if !self.settings.bluetooth_resident_custom {
                self.settings.bluetooth_pinned=slots.into_iter().flatten().map(|n|self.wireless_devices[n].id.clone()).collect();
                self.settings.bluetooth_resident_custom=true;
            }
            self.wireless_pin(i);
        }
        if count==0 {settings_hint(ui,crate::tr!("暂无已连接设备","No devices connected"));}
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
                "低电量时显示百分比，鼠标充电时显示闪电",
                "Show low battery percentage and a bolt for a charging mouse"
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
                "最多同时显示两台，优先显示所选设备中电量较低的设备",
                "Show up to two selected devices, lowest battery first"
            ),
        );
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
                        "基础表 v{}，名单随软件更新。电量以设备上报为准。",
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
                                    ui.add(egui::Label::new(label).truncate()).on_hover_text(label);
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
