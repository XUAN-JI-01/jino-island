use super::{App, Samples};
use crate::extras::{setting_row, settings_card, settings_hint, settings_label};
use eframe::egui;

impl App {
    pub(crate) fn idle_fold_settings(&mut self, ui: &mut egui::Ui) {
        settings_label(ui, crate::tr!("闲置显示", "Idle appearance"));
        settings_card(ui, |ui| {
            let prefs = &mut self.settings.dabai.idle_fold;
            setting_row(ui, crate::tr!("闲置时折叠", "Fold when idle"),
                crate::tr!("鼠标离开后，只显示选中的常驻内容。移回胶囊或收到提醒时恢复完整排列。",
                    "Show selected items after the pointer leaves. Hover or receive a notification to restore all items."),
                &mut prefs.enabled);
            if !prefs.enabled { return; }
            ui.horizontal(|ui| {
                ui.label(crate::tr!("折叠前等待", "Fold after"));
                ui.add(egui::Slider::new(&mut prefs.delay, 5..=300).suffix(crate::tr!(" 秒", " s")));
            });
            setting_row(ui, crate::tr!("轮播其余内容", "Rotate other items"),
                crate::tr!("每次显示一项，保留固定宽度。", "Show one more available item at a time in a fixed space."),
                &mut prefs.rotate);
            if prefs.rotate {
                ui.horizontal(|ui| {
                    ui.label(crate::tr!("轮播间隔", "Rotation interval"));
                    ui.add(egui::Slider::new(&mut prefs.interval, 3..=30).suffix(crate::tr!(" 秒", " s")));
                });
            }
            ui.separator();
            egui::CollapsingHeader::new(crate::tr!("折叠时保留的内容", "Items to keep"))
                .id_salt("idle-fold-items").show(ui, |ui| {
                let mut order = self.editable_resident_order();
                let wireless_group = crate::bar_layout::ResidentItem::Builtin(crate::bar_layout::BLUETOOTH);
                let wireless_key = wireless_group.key();
                if !order.contains(&wireless_group) && self.settings.dabai.idle_fold.keep.contains(&wireless_key) {
                    order.insert(0, wireless_group.clone());
                }
                let (items, _) = Samples::read(self).items(self, ui.ctx(), &order);
                let prefs = &mut self.settings.dabai.idle_fold;
                for item in items {
                    let key = item.key.key();
                    let group_covers_device = matches!(item.key, crate::bar_layout::ResidentItem::Wireless(_))
                        && prefs.keep.contains(&wireless_key);
                    let mut selected = group_covers_device || prefs.keep.contains(&key);
                    let (name, desc) = if item.key == wireless_group {
                        (crate::tr!("所有无线设备电量", "Battery levels of all wireless devices"), "")
                    } else if group_covers_device {
                        (item.name.as_str(), crate::tr!("已包含在所有无线设备中", "Included with all wireless devices"))
                    } else { (item.name.as_str(), "") };
                    if ui.add_enabled_ui(!group_covers_device, |ui| setting_row(ui, name, desc, &mut selected)).inner {
                        if selected { prefs.keep.push(key); } else { prefs.keep.retain(|value| value != &key); }
                    }
                }
                settings_hint(ui, crate::tr!("只显示当前可用的项目。所选项目都不可用时，临时保留一个可用项目。",
                    "Unavailable items are skipped. If none of your choices is available, one live item is shown."));
            });
            if self.settings.dabai.auto_edge {
                settings_hint(ui, crate::tr!("已同时开启贴边。灵动胶囊先折叠，再按贴边等待时间收成灵动条。",
                    "Edge docking is on. The capsule folds first. Its edge timer starts after folding."));
            }
        });
    }
}
