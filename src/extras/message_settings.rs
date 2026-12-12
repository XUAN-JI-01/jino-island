use super::account_forms::{mail_tabs, modal, status};
use super::{
    disclosure_switch, egui, setting_row, settings_card, settings_control_row,
    settings_control_row_right, settings_hint, settings_label, settings_segmented, App, Cmd,
    SETTINGS_LABEL_W,
};
use crate::app::Messenger;
use crate::message_source::Source;
use crate::model::{WechatWakeMethod, WechatWakeShortcut};
use egui::{Align, Layout, RichText, Ui};
fn indent(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.add_space(22.);
        ui.vertical(body);
    });
}
impl App {
    pub(super) fn messaging_preferences(&mut self, ui: &mut Ui) {
        mail_tabs(ui, &mut self.settings_tab);
        settings_label(ui, crate::tr!("提醒", "Alerts"));
        settings_card(ui, |ui| {
            let s = &mut self.settings;
            setting_row(
                ui,
                crate::tr!("提醒总开关", "Enable Alerts"),
                crate::tr!(
                    "关闭后饮水、专注、待办及聊天软件提醒都不显示",
                    "Show alerts for hydration, focus, tasks, and chat apps"
                ),
                &mut s.notifications,
            );
            ui.separator();
            ui.add_enabled_ui(s.notifications, |ui| {
                let choices = [
                    (0, crate::tr!("仅岛上", "Island Only")),
                    (1, crate::tr!("加系统通知", "Add Windows")),
                    (2, crate::tr!("系统通知 + 声音", "Windows + Sound")),
                ];
                let mut selection = if s.system_notify {
                    1 + usize::from(s.sound)
                } else {
                    0
                };
                settings_control_row_right(ui, crate::tr!("提醒方式", "Delivery"), |ui| {
                    settings_segmented(ui, &mut selection, &choices, 96.);
                });
                let hint = match selection {
                    2 => crate::tr!(
                        "同时发送 Windows 系统通知并播放提示音",
                        "Also send Windows notifications and play a sound"
                    ),
                    1 => crate::tr!(
                        "同时在 Windows 通知中心留下记录，不响铃",
                        "Also send silent alerts to Windows Notification Center"
                    ),
                    _ => crate::tr!(
                        "只在岛上提醒，不发送 Windows 系统通知",
                        "Show alerts on the island only"
                    ),
                };
                settings_hint(ui, hint);
                s.system_notify = selection != 0;
                s.sound = selection == 2;
            });
        });
        settings_label(ui, crate::tr!("系统提示", "System Alerts"));
        settings_card(ui, |ui| {
            let s = &mut self.settings;
            setting_row(
                ui,
                crate::tr!("系统状态", "System Status"),
                crate::tr!(
                    "音量、充电、网络和键盘状态",
                    "Volume, charging, network, and keyboard status"
                ),
                &mut s.system_hud,
            );
            ui.add_enabled_ui(s.system_hud, |ui| {
                indent(ui, |ui| {
                    setting_row(
                        ui,
                        crate::tr!("输入法切换提示", "Input Language Alerts"),
                        crate::tr!(
                            "切换中英文或输入语言时，在岛上显示短提示",
                            "Show a brief alert on the island when switching input languages"
                        ),
                        &mut s.input_language_hud,
                    );
                    setting_row(
                        ui,
                        crate::tr!("操作表情", "Action expressions"),
                        crate::tr!("Jino 响应桌面的复制、粘贴、删除等操作，不读取剪贴板内容",
                            "React to copy, paste and delete without reading clipboard contents"),
                        &mut s.action_faces,
                    );
                })
            });
            ui.separator();
            setting_row(
                ui,
                crate::tr!("蓝牙设备连接", "Bluetooth Connections"),
                crate::tr!(
                    "连接与断开时提醒",
                    "Show alerts when devices connect or disconnect"
                ),
                &mut s.bluetooth_notifications,
            );
        });
        settings_label(ui, crate::tr!("聊天软件", "Chat Apps"));
        let enabled = self.settings.notifications;
        if !enabled {
            settings_hint(
                ui,
                crate::tr!(
                    "提醒总开关已关闭，打开后下面的提醒才会生效",
                    "Turn on alerts to receive notifications from the apps below."
                ),
            );
        }
        let key = egui::Id::new("settings-notify-connect");
        settings_card(ui, |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                self.messaging_clients(ui);
                if self.windows_notice_permissions(ui) {
                    ui.data_mut(|d| d.insert_temp(key, true));
                }
            });
        });
        if !ui.data(|d| d.get_temp::<bool>(key).unwrap_or(false)) {
            return;
        }
        let mut done = false;
        let closed = modal(
            key.with("modal"),
            ui.ctx(),
            360.,
            crate::tr!("连接 QQ 与其他应用", "Connect QQ and Other Apps"),
            |ui| {
                for (name,hint,cmd) in [
                (crate::tr!("只连接 QQ","Connect Only QQ"),crate::tr!("QQ 需开启系统通知；新通知在岛上显示约 4.5 秒，正文保持隐藏。","Enable Windows notifications in QQ. The island shows a private alert for about 4.5 seconds."),Cmd::RequestQqNotifications),
                (crate::tr!("连接所有应用通知","Connect All App Notifications"),crate::tr!("只接收 Windows 通知中心可见的内容；应用会在收到通知后出现在列表里。","Only receives notifications shown in Windows Notification Center. Apps appear in the list after sending a notification."),Cmd::RequestNotifications)
            ]{
                if ui.add_sized([ui.available_width(),30.],egui::Button::new(name)).clicked(){self.pending.push(cmd);done=true;}
                settings_hint(ui,hint);ui.add_space(6.);
            }
                done |= ui.button(crate::tr!("取消", "Cancel")).clicked();
            },
        );
        if done || closed {
            ui.data_mut(|d| d.remove::<bool>(key));
        }
    }
    fn messaging_clients(&mut self, ui: &mut Ui) {
        let shown = disclosure_switch(
            ui,
            "wechat",
            crate::tr!("微信", "WeChat"),
            crate::tr!(
                "有新消息时显示微信图标，可点击打开微信。",
                "Show the WeChat icon for new messages. Click to open WeChat."
            ),
            &mut self.settings.wechat_notifications,
        );
        if shown {
            self.wechat_preferences(ui);
            let message = self.messenger_status(Messenger::Wechat);
            if !message.is_empty() {
                settings_hint(ui, message);
            }
        }
        ui.separator();
        let qq = Source::Client(Messenger::Qq);
        let mut enabled = qq.enabled(&self.settings);
        if setting_row(ui, "QQ", "", &mut enabled) {
            qq.set(&mut self.settings, enabled);
        }
        for (name, value) in [
            (
                crate::tr!("企业微信", "WeCom"),
                &mut self.settings.wecom_notifications,
            ),
            (
                crate::tr!("飞书", "Feishu"),
                &mut self.settings.feishu_notifications,
            ),
            (
                crate::tr!("钉钉", "DingTalk"),
                &mut self.settings.dingtalk_notifications,
            ),
        ] {
            setting_row(ui, name, "", value);
        }
        settings_hint(ui,crate::tr!("企业微信、飞书、钉钉需在客户端开启任务栏闪动；点击提醒打开对应窗口。","Enable taskbar flashing in WeCom, Feishu, or DingTalk. Click an alert to open its window."));
        for source in Source::all().filter(|s| matches!(s, Source::Mail | Source::Windows(_))) {
            let mut active = if source == Source::Mail {
                self.settings.dabai.inbox_mail
            } else {
                source.enabled(&self.settings)
            };
            if setting_row(ui, source.label(), "", &mut active) {
                source.set(&mut self.settings, active);
            }
        }
        for client in Messenger::OFFICE {
            let label = self.messenger_status(client);
            if client.enabled(&self.settings) && !label.is_empty() {
                settings_hint(ui, label);
            }
        }
        ui.separator();
    }
    fn wechat_preferences(&mut self, ui: &mut Ui) {
        let prefs = &mut self.settings;
        indent(ui, |ui| {
            setting_row(
                ui,
                crate::tr!("托盘一键唤起", "Open from the Tray"),
                crate::tr!(
                    "微信缩在托盘时，点提醒直接唤起微信",
                    "Click an alert to open WeChat when it is in the system tray"
                ),
                &mut prefs.wechat_tray_open,
            );
            if !prefs.wechat_tray_open {
                return;
            }
            settings_control_row_right(ui, crate::tr!("托盘唤起方式", "Open WeChat"), |ui| {
                let choices = [
                    (
                        WechatWakeMethod::Tray,
                        crate::tr!("系统托盘", "System Tray"),
                    ),
                    (
                        WechatWakeMethod::Shortcut,
                        crate::tr!("快捷键优先", "Shortcut First"),
                    ),
                ];
                settings_segmented(ui, &mut prefs.wechat_wake_method, &choices, 72.);
            });
            if prefs.wechat_wake_method == WechatWakeMethod::Tray {
                settings_hint(ui,crate::tr!("适合微信缩进托盘或同时使用多个账号。Windows 可能会展开隐藏图标。","Use when WeChat is in the tray or multiple accounts are open. Windows may expand hidden tray icons."));
                return;
            }
            settings_hint(ui,crate::tr!("适合微信单开且缩进托盘。点击提醒时模拟一次按键，未能唤起时改用系统托盘。","Use with one WeChat account in the tray. Clicking an alert tries the shortcut first, then the system tray."));
            let shortcut = &mut prefs.wechat_wake_shortcut;
            settings_control_row(
                ui,
                crate::tr!("组合键", "Shortcut"),
                SETTINGS_LABEL_W,
                |ui| {
                    ui.add(
                        egui::TextEdit::singleline(shortcut)
                            .desired_width(160.)
                            .char_limit(48)
                            .hint_text(crate::tr!("例如 Ctrl+Alt+W", "e.g. Ctrl+Alt+W")),
                    )
                },
            );
            settings_hint(ui,crate::tr!("填入微信「设置 → 快捷键」里的「显示/隐藏窗口」组合键。微信改键后，请在这里同步更新。","Enter the Show/Hide Window shortcut from WeChat Settings → Shortcuts. Update it here if it changes in WeChat."));
            if !shortcut.trim().is_empty() && WechatWakeShortcut::parse(shortcut).is_none() {
                status(ui,crate::tr!("当前使用系统托盘。组合键需用 Ctrl、Alt 或 Shift 搭配字母、数字或 F1–F12。","Using the system tray. Use Ctrl, Alt, or Shift with a letter, number, or F1–F12."),true);
            }
        });
    }
    fn windows_notice_permissions(&mut self, ui: &mut Ui) -> bool {
        let mut request = false;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                ui.label(crate::tr!(
                    "Windows 通知权限",
                    "Windows Notification Access"
                ));
                settings_hint(ui, &self.listener_status);
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let name = match (self.settings.read_notifications, self.settings.qq_only) {
                    (false, _) => crate::tr!("连接…", "Connect…"),
                    (_, true) => crate::tr!("断开 QQ 通知", "Disconnect QQ"),
                    _ => crate::tr!("断开系统通知", "Disconnect Windows Notifications"),
                };
                if ui.button(name).clicked() {
                    if self.settings.read_notifications {
                        self.pending.push(Cmd::DisconnectNotifications);
                    } else {
                        request = true;
                    }
                }
            });
        });
        let apps = &mut self.notification_apps;
        let total = apps.items.len();
        if total == 0 {
            return request;
        }
        let on_count = apps.items.iter().filter(|item| item.2).count();
        let title = crate::tr!("按应用接收（已开 {on_count} / 共 {total}）","Apps ({on_count} of {total} enabled)";);
        let mut dirty = false;
        indent(ui, |ui| {
            egui::CollapsingHeader::new(RichText::new(title).size(12.5))
                .id_salt("settings-notification-apps")
                .default_open(false)
                .show(ui, |ui| {
                    for (id, name, enabled) in &mut apps.items {
                        dirty |= ui
                            .push_id(&*id, |ui| setting_row(ui, name, "", enabled))
                            .inner;
                    }
                    settings_hint(
                        ui,
                        crate::tr!(
                            "收到通知后，该应用会出现在这里。",
                            "Apps appear here after sending a notification."
                        ),
                    );
                });
        });
        if dirty {
            apps.save();
        }
        request
    }
}
