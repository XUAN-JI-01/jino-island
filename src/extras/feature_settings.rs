use super::{
    disclosure_switch, egui, number_stepper, resident_setting_row, setting_number, setting_row,
    settings_card, settings_control_row, settings_hint, settings_label, time_stepper, App,
    HealthReminder, TIME_RANGE_CLOCK_W, TIME_RANGE_HOURS_W,
};
use crate::app::{
    BLUETOOTH_PAGE, FOCUS_PAGE, MUSIC_PAGE, PERFORMANCE_PAGE, QUOTA_PAGE, SHELF_PAGE, TODO_PAGE,
    WATER_PAGE, WEATHER_PAGE,
};
use egui::{Align, Layout, Response, Ui};

impl App {
    pub(super) fn wireless_preferences(&mut self, ui: &mut Ui) {
        let on = self.settings_feature_header(
            ui,
            BLUETOOTH_PAGE,
            crate::tr!(
                "查看蓝牙、有线设备和接收器状态",
                "Bluetooth, USB devices and receiver status"
            ),
        );
        ui.add_enabled_ui(on, |ui| {
            settings_label(ui,crate::tr!("已连接设备","Connected devices"));
            settings_card(ui,|ui| self.connected_device_settings(ui));
            #[cfg(windows)]
            self.builtin_wireless_settings(ui);
            settings_label(ui, crate::tr!("岛上常驻", "Always on the Island"));
            settings_card(ui, |ui| {
                self.resident_link(ui,self.settings.show_bluetooth);
                if self.settings.show_bluetooth {
                    ui.separator();
                    self.wireless_resident_settings(ui);
                }
            });
            settings_label(ui, crate::tr!("电量提醒", "Battery Alerts"));
            settings_card(ui, |ui| {
                setting_row(
                    ui,
                    crate::tr!("岛上提示", "Island Alerts"),
                    crate::tr!(
                        "接上电源、充满或电量偏低时提醒",
                        "Show alerts when plugged in, fully charged, or low"
                    ),
                    &mut self.settings.bluetooth_battery_notifications,
                );
            });
        });
    }
    pub(crate) fn resident_link(&mut self,ui:&mut Ui,shown:bool){
        ui.horizontal_wrapped(|ui|{
            settings_hint(ui,if shown{crate::tr!("已在岛上显示","Visible on the island")}else{crate::tr!("未在岛上显示","Hidden on the island")});
            if ui.link(crate::tr!("管理岛上显示","Manage island items")).clicked(){
                self.settings_tab=super::SETTINGS_TAB_PAGES;
            }
        });
    }
    pub(super) fn page_preferences(&mut self, ui: &mut Ui) {
        settings_hint(
            ui,
            crate::tr!(
                "选择需要的页面和状态组件。",
                "Choose which pages and status items to show."
            ),
        );
        settings_card(ui, |ui| self.resident_order_settings(ui));
        ui.add_space(8.);
        settings_label(ui, crate::tr!("功能页面", "Feature Pages"));
        settings_card(ui, |ui| {
            self.toolbar_settings(ui);
            if self.settings.visible_pages.iter().filter(|p| **p).count() == 1 {
                settings_hint(
                    ui,
                    crate::tr!("至少保留一个页面。", "Keep at least one page."),
                );
            }
        });
        settings_label(ui, crate::tr!("岛上显示", "Island Display"));
        let weather_on = self.module_on(WEATHER_PAGE);
        let bt_on = self.module_on(BLUETOOTH_PAGE);
        let perf_on = self.module_on(PERFORMANCE_PAGE);
        let quota_on = self.module_on(QUOTA_PAGE);
        settings_card(ui, |ui| {
            let s = &mut self.settings;
            for (i, (value, title, hint)) in [
                (
                    &mut s.show_clock,
                    crate::tr!("时间", "Time"),
                    crate::tr!(
                        "收起时显示系统时间",
                        "Show the system time when collapsed"
                    ),
                ),
                (
                    &mut s.show_battery,
                    crate::tr!("电脑电量", "Computer Battery"),
                    crate::tr!(
                        "显示电脑自带电池的电量，无电池时自动隐藏",
                        "Show this computer’s battery level. Hidden if it has no battery."
                    ),
                ),
            ]
            .into_iter()
            .enumerate()
            {
                if i != 0 {
                    ui.separator();
                }
                setting_row(ui, title, hint, value);
            }
            ui.separator();
            resident_setting_row(
                ui,
                crate::tr!("天气", "Weather"),
                crate::tr!(
                    "天气图标和温度，点击打开天气页",
                    "Show a weather icon and temperature. Click to open Weather."
                ),
                weather_on,
                &mut s.show_weather,
            );
            ui.separator();
            resident_setting_row(
                ui,
                crate::tr!("无线设备电量", "Wireless Battery Levels"),
                wireless_summary(),
                bt_on,
                &mut s.show_bluetooth,
            );
            ui.separator();
            ui.add_enabled_ui(perf_on, |ui| {
                setting_row(
                    ui,
                    crate::tr!("系统性能", "Performance"),
                    crate::tr!(
                        "点击常驻指标打开性能页",
                        "Click a metric to open Performance"
                    ),
                    &mut s.show_performance,
                )
            });
            ui.separator();
            let pinned = self.quota.config.compact;
            resident_setting_row(
                ui,
                crate::tr!("AI 额度", "AI Usage"),
                crate::tr!(
                    "按照账户顺序显示已固定的额度",
                    "Show pinned usage in account order."
                ),
                quota_on,
                &mut self.quota.config.compact,
            );
            if self.quota.config.compact != pinned {
                self.quota.config.save();
            }
        });
    }
    pub(super) fn music_preferences(&mut self, ui: &mut Ui) {
        let active = self.settings_feature_header(
            ui,
            MUSIC_PAGE,
            crate::tr!("播放控制与同步歌词", "Playback controls and synced lyrics"),
        );
        ui.add_enabled_ui(active,|ui|{
            settings_label(ui,crate::tr!("歌词","Lyrics"));settings_card(ui,|ui|{
                let s=&mut self.settings;
            setting_row(ui,crate::tr!("灵动胶囊歌词","Capsule lyrics"),crate::tr!("在固定宽度内显示歌词，长句循环滚动。无同步歌词时显示歌名。点击律动条打开音乐卡片。","Show lyrics in a fixed space. Long lines scroll. Show the track title when synced lyrics are unavailable. Click the playback bars to open the music card."),&mut s.island_lyrics);ui.separator();
                setting_row(ui,crate::tr!("灵动卡片歌词","Card lyrics"),crate::tr!("在播放器右侧同步滚动","Scroll synced lyrics beside playback controls"),&mut s.lyrics_enabled);self.show_lyrics=s.lyrics_enabled;
                ui.separator();let mut seconds=f64::from(s.lyric_delay_ms)/ -1000.;
                if setting_number(ui,crate::tr!("时间偏移","Timing Offset"),&mut seconds,-5.,5.,crate::tr!(" 秒"," sec"),0.1){s.lyric_delay_ms=(seconds* -1000.).round()as i32;}
                settings_hint(ui,crate::tr!("歌词和歌声对不上时调整：正数提前，负数延后；默认提前 0.35 秒。","Use positive values to show lyrics sooner and negative values to delay them. Default: 0.35 seconds sooner."));
                ui.separator();
            ui.horizontal_wrapped(|ui|{
                ui.label(crate::tr!("律动条颜色","Visualizer"));
                ui.selectable_value(&mut s.dabai.wave_flow,false,crate::tr!("单色","Solid"));
                ui.selectable_value(&mut s.dabai.wave_flow,true,crate::tr!("流光","Flow"));
                if !s.dabai.wave_flow {ui.color_edit_button_srgb(&mut s.dabai.wave_rgb);}
                if ui.button(crate::tr!("恢复白色","Reset to white")).clicked(){s.dabai.wave_rgb=[255;3];s.dabai.wave_flow=false;}
            });
            });
        });
    }
    pub(super) fn focus_preferences(&mut self, ui: &mut Ui) {
        let enabled = self.settings_feature_header(
            ui,
            FOCUS_PAGE,
            crate::tr!("番茄钟与休息计时", "Pomodoro and break timers"),
        );
        ui.add_enabled_ui(enabled, |ui| {
            settings_card(ui, |ui| {
                for (index, (title, minutes, max)) in [
                    (
                        crate::tr!("专注", "Focus"),
                        &mut self.settings.focus_minutes,
                        180,
                    ),
                    (
                        crate::tr!("休息", "Break"),
                        &mut self.settings.rest_minutes,
                        60,
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    if index != 0 {
                        ui.separator();
                    }
                    setting_number(ui, title, minutes, 1, max, crate::tr!(" 分钟", " min"), 1.);
                }
                settings_hint(
                    ui,
                    crate::tr!(
                        "调整后从下一阶段开始生效。",
                        "Changes apply to the next phase."
                    ),
                );
            })
        });
        use crate::app::ShiftOccasion;
        let mut preview = None;
        let before = self.settings.dabai.scenes.focus_fullscreen;
        ui.add_enabled_ui(enabled, |ui| settings_card(ui, |ui| {
            setting_row(ui, crate::tr!("计时结束时全屏提醒","Full-screen timer reminders"),
                crate::tr!("专注完成后提示休息，休息结束后提示返回。","Shown when a focus or break interval finishes."),
                &mut self.settings.dabai.scenes.focus_fullscreen);
            ui.horizontal_wrapped(|ui| {
                if ui.button(crate::tr!("预览专注完成","Preview focus completion")).clicked() { preview = Some(ShiftOccasion::FocusComplete); }
                if ui.button(crate::tr!("预览休息结束","Preview break completion")).clicked() { preview = Some(ShiftOccasion::BreakComplete); }
            });
        }));
        if before != self.settings.dabai.scenes.focus_fullscreen { self.settings.save(); }
        if let Some(kind) = preview { self.queue_shift_scene(ui.ctx(), kind, true); }
    }
    pub(super) fn health_preferences(&mut self, ui: &mut Ui) {
        let enabled = self.settings_feature_header(
            ui,
            WATER_PAGE,
            crate::tr!("喝水与久坐提醒", "Hydration and stand-up alerts"),
        );
        ui.add_enabled_ui(enabled,|ui|settings_card(ui,|ui|{
            crate::extras::setting_row(ui,crate::tr!("屏幕使用时间","Screen time"),crate::tr!("仅在本机保留近七天的前台应用名和使用时长。锁屏或闲置五分钟后暂停。","Keep app names and active time locally for seven days. Pauses on lock or after five idle minutes."),&mut self.settings.dabai.atmosphere.screen_time);
            self.dabai.usage.options(ui);
            ui.separator();
            let old=self.water.remind;
            let expanded=disclosure_switch(ui,"water",crate::tr!("喝水提醒","Hydration Alerts"),crate::tr!("确认或喝水后重新计时；达标后停止提醒","Dismiss or log a drink to reset the timer. Alerts stop once you reach your goal."),&mut self.water.remind);
            if old!=self.water.remind{self.water.save();self.confirm_health_reminder(HealthReminder::Water);}
            if expanded{ui.add_enabled_ui(self.water.remind,|ui|{
                setting_number(ui,crate::tr!("提醒间隔","Interval"),&mut self.settings.water_minutes,5,180,crate::tr!(" 分钟"," min"),1.);
                setting_number(ui,crate::tr!("每次记录","Serving Size"),&mut self.settings.serving_ml,50,1000," ml",25.);
                if setting_number(ui,crate::tr!("每日目标","Daily Goal"),&mut self.water.goal_ml,500,6000," ml",50.){self.water.save();}
            });}
            ui.separator();let old=self.settings.sit_remind;
            let expanded=disclosure_switch(ui,"sit",crate::tr!("久坐提醒","Stand-up Alerts"),crate::tr!("确认提醒或点「起身了」后重新计时","Dismiss the alert or select Stood Up to reset the timer"),&mut self.settings.sit_remind);
            if old!=self.settings.sit_remind{self.confirm_health_reminder(HealthReminder::Sit);}
            if expanded{ui.add_enabled_ui(self.settings.sit_remind,|ui|setting_number(ui,crate::tr!("久坐时长","Sitting Limit"),&mut self.settings.sit_minutes,15,180,crate::tr!(" 分钟"," min"),1.));}
            ui.separator();
            ui.add_enabled_ui(self.water.remind||self.settings.sit_remind,|ui|{
                let s=&mut self.settings;
                pair(ui,crate::tr!("提醒时段","Alert Hours"),TIME_RANGE_HOURS_W,|ui|{
                    number_stepper(ui,&mut s.water_start,0,23,crate::tr!(" 时",":00"),1,48.);ui.label(crate::tr!("至","to"));number_stepper(ui,&mut s.water_end,0,24,crate::tr!(" 时",":00"),1,48.);
                });
                setting_row(ui,crate::tr!("午休不提醒","Pause at Lunch"),crate::tr!("午休时间内喝水和久坐都不弹提醒","Pause hydration and stand-up alerts during lunch"),&mut s.lunch_rest);
                if s.lunch_rest{pair(ui,crate::tr!("午休时间","Lunch Break"),TIME_RANGE_CLOCK_W,|ui|{
                    time_stepper(ui,&mut s.lunch_start,"lunch-start");ui.label(crate::tr!("至","to"));time_stepper(ui,&mut s.lunch_end,"lunch-end");
                });}
                settings_hint(ui,crate::tr!("提醒时段和午休对喝水、久坐都生效；专注计时进行中不打扰，结束后再提醒。","Alert hours and lunch breaks apply to both hydration and stand-up alerts. Alerts pause during focus sessions."));
            });
        }));
        use crate::app::ShiftOccasion;
        let mut preview = None;
        let scenes = &mut self.settings.dabai.scenes;
        let before = scenes.clone();
        ui.add_enabled_ui(enabled, |ui| settings_card(ui, |ui| {
            for (index, kind, label) in [(0, ShiftOccasion::Water, crate::tr!("喝水全屏提醒","Full-screen hydration reminder")),
                                         (1, ShiftOccasion::Stand, crate::tr!("久坐全屏提醒","Full-screen stand-up reminder"))] {
                ui.push_id(("health-scene", index), |ui| {
                    setting_row(ui, label, "", &mut scenes.health_fullscreen[index]);
                    ui.horizontal_wrapped(|ui| {
                        scenes.selector(ui, kind);
                        if ui.button(crate::tr!("预览", "Preview")).clicked() { preview = Some(kind); }
                    });
                });
            }
        }));
        if before != *scenes { self.settings.save(); }
        if let Some(kind) = preview { self.queue_shift_scene(ui.ctx(),kind,true); }
    }
    pub(super) fn task_preferences(&mut self, ui: &mut Ui) {
        let _on = self.settings_feature_header(
            ui,
            TODO_PAGE,
            crate::tr!("任务清单与到期提醒", "Task lists and due alerts"),
        );
    }
    pub(super) fn shelf_preferences(&mut self, ui: &mut Ui) {
        let shelf=self.settings_feature_header(ui,SHELF_PAGE,crate::tr!("拖放文件，只记录位置","Drop files here to keep their paths"));
        ui.add_enabled_ui(shelf,|ui|settings_card(ui,|ui|{
            settings_hint(ui,&crate::tr!("当前 {} 项 · 移除条目不会删除原文件","Items: {} · Removing an item keeps the original file";self.shelf.items.len()));
        }));
    }
    pub(super) fn clipboard_preferences(&mut self, ui: &mut Ui) {
        settings_card(ui,|ui|{
            let old=self.settings.clipboard_history;
            setting_row(ui,crate::tr!("记录剪贴板","Clipboard History"),crate::tr!("在剪贴板卡片里查看最近复制的文字，点一下再次复制","View and re-copy recent text in the Clipboard card"),&mut self.settings.clipboard_history);
            if old!=self.settings.clipboard_history {self.clipboard.set_enabled(self.clipboard_active());}
            settings_hint(ui,&crate::tr!("本机保存最近 {} 条，跳过标记为敏感的内容。","Keep the last {} entries on this PC. Items marked as sensitive are skipped.";crate::clipboard::MAX_RECENT));
            if ui.button(crate::tr!("打开剪贴板","Open Clipboard")).clicked(){self.settings_open=false;self.choose_tab(&crate::dabai::Tab::Clipboard);}
        });
    }
}
fn wireless_summary() -> &'static str {
    crate::tr!("收起时显示耳机、鼠标等设备的电量，最多两台。台式机也可用","When collapsed, show battery levels for up to two devices, such as headphones or a mouse. Works on desktops.")
}
fn pair(ui: &mut Ui, label: &str, width: f32, body: impl FnOnce(&mut Ui)) -> Response {
    settings_control_row(ui, label, 80., |ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(width, 30.),
                Layout::left_to_right(Align::Center),
                body,
            );
        })
        .response
    })
}
