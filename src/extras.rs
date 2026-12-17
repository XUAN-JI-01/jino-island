//! 设置、通知队列与Jino的小岛表情。
use crate::settings_theme::color as settings_color;
use crate::settings_theme::Brush;
use crate::app::{App, Cmd, Env, NotificationSound, Phase, HUD_TRACK_W, HUD_TRACK_X, HUD_W};
use crate::paint::{Card, H};
use crate::theme::{self, size, W};
use eframe::egui::{self, Color32, Rect};
#[path = "settings_navigation.rs"]
pub(crate) mod settings_navigation;
pub(crate) use settings_navigation::focus_ring as settings_focus_ring;
pub(crate) use settings_navigation::icon_text as settings_icon_text;

mod notice_types;
pub(crate) use notice_types::{Alert, AlertSource, HealthReminder, SystemHud, WirelessEvent};
use notice_types::{bluetooth_hud_status, bluetooth_notice_content, mail_invitation, messenger_display_name, network_hud_text, reminder_module};
mod signals;
pub(crate) use signals::{device_icon_source,ALL_DEVICE_KINDS,device_icon,device_icon_tinted,messenger_icon,notice_badge};
use signals::notice_icon;
pub(crate) use crate::pet::PetState;
mod notice_queue;
mod messenger_notices;
mod notice_draw;
use notice_draw::notice_button;
mod health;
pub(crate) use health::parse_due;
#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"),"/tests/compat_v305/extras.rs"));
mod task_editor;
pub(crate) use task_editor::TaskDraft;
mod island_settings;
mod account_forms;
mod mail_settings;
mod message_settings;
mod feature_settings;
mod workspace_settings;
mod calendar_settings;
use island_settings::{setting_button,hhmm};
mod controls;
pub(crate) use controls::{paint_setting_switch,setting_row,setting_row_text,setting_switch,setting_switch_info,settings_advanced,settings_apply_style,settings_card,settings_control_row,settings_control_row_right,settings_hint,settings_label,settings_modal_frame,settings_modal_title,settings_segmented,time_stepper,SETTINGS_LABEL_W,SETTINGS_SWITCH_W};
use controls::{disclosure_switch,island_size_slider,mail_connection_choice,number_stepper,resident_setting_row,setting_choices,setting_number,TIME_RANGE_CLOCK_W,TIME_RANGE_HOURS_W};
const SETTINGS_ROW_GAP:f32=16.;
/// Microsoft Fluent System Icons, also used when a Windows symbol font is unavailable.
fn settings_fluent_icon(tab: usize) -> egui::ImageSource<'static> {
    macro_rules! fluent {
        ($name:literal) => { egui::ImageSource::Bytes {
            uri: concat!("bytes://settings-fluent/", $name, ".svg").into(),
            bytes: include_bytes!(concat!("../assets/settings-fluent/", $name, ".svg")).as_slice().into(),
        } };
    }
    match tab {
        0 => fluent!("system"),
        1 => fluent!("music"),
        2 => fluent!("focus"),
        3 => fluent!("drop"),
        4 => fluent!("tasks"),
        5 => fluent!("folder"),
        6 => fluent!("messages"),
        7 => fluent!("mail"),
        8 => fluent!("calendar"),
        9 => fluent!("about"),
        10 => fluent!("pages"),
        11 => fluent!("quota"),
        12 => fluent!("weather"),
        13 => fluent!("appearance"),
        14 => fluent!("location"),
        15 => fluent!("performance"),
        16 => fluent!("wireless"),
        17 => fluent!("pages"),
        19 => fluent!("agent"),
        20 => fluent!("payroll"),
        SETTINGS_TAB_HOME => fluent!("home"),
        SETTINGS_TAB_PRIVACY => fluent!("privacy"),
        SETTINGS_TAB_MARKET => fluent!("boutique"),
        SETTINGS_TAB_CLIPBOARD => fluent!("clipboard"),
        _ => fluent!("system"),
    }
}

fn settings_page_icon(page: usize) -> egui::ImageSource<'static> {
    settings_fluent_icon(crate::app::PAGE_SETTINGS_TABS[page])
}

/// 设置分页对应的功能模块（页面序号）；通用、外观、位置、消息提醒、关于、页面管理不属于任何模块。
pub(crate) fn settings_tab_module(tab:usize)->Option<usize>{
    use crate::app::*;
    match tab {1=>Some(MUSIC_PAGE),2=>Some(FOCUS_PAGE),3=>Some(WATER_PAGE),4=>Some(TODO_PAGE),5=>Some(SHELF_PAGE),7=>Some(MAIL_PAGE),8=>Some(CALENDAR_PAGE),11=>Some(QUOTA_PAGE),12=>Some(WEATHER_PAGE),15=>Some(PERFORMANCE_PAGE),20=>Some(PAYROLL_PAGE),SETTINGS_TAB_WIRELESS=>Some(BLUETOOTH_PAGE),_=>None}
}

/// 设置页分页序号。岛上入口和测试按序号跳转。
pub(crate) const SETTINGS_TAB_APPEARANCE: usize = 13;
pub(crate) const SETTINGS_TAB_POSITION: usize = 14;
pub(crate) const SETTINGS_TAB_PAGES: usize = 10;
pub(crate) const SETTINGS_TAB_WIRELESS: usize = 16;
pub(crate) const SETTINGS_TAB_HOME: usize = 21;
pub(crate) const SETTINGS_TAB_PRIVACY: usize = 22;
pub(crate) const SETTINGS_TAB_MARKET: usize = 23;
pub(crate) const SETTINGS_TAB_CLIPBOARD: usize = 24;
pub(crate) const SETTINGS_TAB_DOCK: usize = 25;
/// Each sidebar entry owns an inclusive range of stable route IDs.
fn settings_groups()->[(&'static str,usize,usize,&'static str);23] {
    [
        (crate::tr!("通用", "General"),0,0,crate::tr!("外观与行为", "Appearance & behavior")),
        (crate::tr!("外观", "Appearance"),SETTINGS_TAB_APPEARANCE,SETTINGS_TAB_APPEARANCE,""),
        (crate::tr!("位置", "Position"),SETTINGS_TAB_POSITION,SETTINGS_TAB_POSITION,""),
        (crate::tr!("隐私指示", "Privacy indicators"),SETTINGS_TAB_PRIVACY,SETTINGS_TAB_PRIVACY,""),
        (crate::tr!("灵动岛", "Island"),SETTINGS_TAB_PAGES,SETTINGS_TAB_PAGES,crate::tr!("桌面布局","Desktop layout")),
        (crate::tr!("主页", "Home"),SETTINGS_TAB_HOME,SETTINGS_TAB_HOME,""),
        (crate::tr!("任务栏","Taskbar"),SETTINGS_TAB_DOCK,SETTINGS_TAB_DOCK,""),
        ("AI Agent",19,19,crate::tr!("工作台","Workspace")),
        (crate::tr!("消息提醒", "Notifications"),6,7,""),
        (crate::tr!("音乐", "Music"),1,1,crate::tr!("工具", "Tools")),
        (crate::tr!("专注", "Focus"),2,2,""),
        (crate::tr!("健康", "Health"),3,3,""),
        (crate::tr!("待办", "Tasks"),4,4,""),
        (crate::tr!("中转站", "File shelf"),5,5,""),
        (crate::tr!("剪贴板", "Clipboard"),SETTINGS_TAB_CLIPBOARD,SETTINGS_TAB_CLIPBOARD,""),
        
        (crate::tr!("日程", "Calendar"),8,8,""),
        (crate::tr!("AI 额度", "AI Usage"),11,11,""),
        (crate::tr!("实时工资","Live Pay"),20,20,""),
        (crate::tr!("天气", "Weather"),12,12,""),
        (crate::tr!("系统性能", "Performance"),15,15,""),
        (crate::tr!("无线设备", "Wireless Devices"),SETTINGS_TAB_WIRELESS,SETTINGS_TAB_WIRELESS,""),
        (crate::tr!("皮肤市场", "Skin market"),SETTINGS_TAB_MARKET,SETTINGS_TAB_MARKET,""),
        (crate::tr!("关于", "About"),9,9,""),
    ]
}
const SETTINGS_BOTTOM_ROWS: usize = 2;
/// Look up the sidebar title for a direct or nested settings route.
fn settings_tab_title(tab:usize)->&'static str{
    settings_groups().iter().find(|(_,start,end,_)|(*start..=*end).contains(&tab)).map_or(crate::tr!("通用", "General"),|g|g.0)
}
#[cfg(test)]
pub(crate) fn settings_tab_group_for_tests(tab:usize)->&'static str{settings_tab_title(tab)}

mod sidebar;
impl App {

    /// Both entry points change the same module flag and run its existing start/stop handlers.
    pub(crate) fn module_setting_switch(&mut self, ui: &mut egui::Ui, page: usize, title: &str) {
        let mut on = self.module_on(page);
        let toggle = ui.add_enabled_ui(self.can_disable_page(page), |ui| setting_switch(ui, &mut on, title));
        toggle.response.on_disabled_hover_text(crate::tr!("至少保留一个页面", "Keep at least one page"));
        if toggle.inner { self.set_page_visible(page, on); }
    }

    fn settings_feature_header(&mut self, ui: &mut egui::Ui, page: usize, description: &str) -> bool {
        let name = self.navigation_page_name(page).to_owned();
        let on = self.module_on(page);
        let mut open = false;
        settings_card(ui, |ui| {
            ui.horizontal(|ui| {
                settings_navigation::feature_icon(ui, page, settings_page_icon(page));
                let text_width = (ui.available_width() - SETTINGS_SWITCH_W - SETTINGS_ROW_GAP).max(0.0);
                ui.vertical(|ui| {
                    ui.set_width(text_width);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let label = crate::tr!("打开{}灵动卡片", "Open {} on the island"; name);
                    let response = ui.scope(|ui| {
                        ui.spacing_mut().button_padding = egui::vec2(0.0, 1.0);
                        ui.spacing_mut().interact_size.y = 24.0;
                        let arrow = settings_navigation::icon_text(ui, '\u{e76c}', "›").size(11.0);
                        ui.add_enabled(on, egui::Button::new(egui::RichText::new(&name).size(15.0).strong())
                            .shortcut_text(arrow).frame(false).truncate())
                    }).inner;
                    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, on, &label));
                    settings_navigation::focus_ring(ui, &response);
                    open = response.on_hover_text(label).clicked();
                    ui.add(egui::Label::new(egui::RichText::new(description).size(12.0).color(Brush::SecondaryText.get(ui.ctx()))).wrap());
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.module_setting_switch(ui, page, &crate::tr!("启用{}", "Enable {}"; name));
                });
            });
        });
        if open {
            self.settings_open=false;
            if page==crate::app::CALENDAR_PAGE {self.open_calendar(None);}
            else {self.show_page(page);}
        }
        self.module_on(page)
    }

    fn settings_sidebar_preference(&mut self, ui: &mut egui::Ui, page: usize) {
        let mut shown = !self.settings.hidden_settings_pages[page];
        let title = crate::tr!("在设置侧栏显示入口", "Show in the settings sidebar");
        let name = self.navigation_page_name(page);
        let description = crate::tr!("隐藏入口会同时停用「{}」，可从「灵动岛」找回。", "Hiding this entry also turns off {}. You can restore it from Pages."; name);
        settings_card(ui, |ui| {
            let row = ui.add_enabled_ui(self.can_disable_page(page), |ui| setting_row(ui, title, &description, &mut shown));
            row.response.on_disabled_hover_text(crate::tr!("至少保留一个页面", "Keep at least one page"));
            if row.inner { self.set_page_settings_hidden(page, !shown); }
        });
    }
}
mod host;
pub(crate) const KEYBOARD_HUD_WIDTH:f32=HUD_W;
