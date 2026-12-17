//! Navigation for the secondary Settings viewport. All search terms stay in memory.
use eframe::egui::{self, FontFamily, FontId, RichText};
use super::App;

/// Code points from Microsoft's Segoe Fluent Icons table. The installed icon font
/// has a separate family so private-use characters can never replace regular text.
pub(super) fn symbol_font(ui: &egui::Ui, glyph: char, size: f32) -> Option<FontId> {
    let font = FontId::new(size, FontFamily::Name("windows-ui-symbols".into()));
    ui.fonts(|fonts| fonts.families().contains(&font.family) && fonts.has_glyph(&font, glyph)).then_some(font)
}

pub(super) fn glyph_for_tab(tab: usize) -> char {
    match tab {
        super::SETTINGS_TAB_DOCK => '\u{e7f4}',
        1 => '\u{e90b}',         // MusicInfo
        2 => '\u{f272}',         // Bullseye
        3 => '\u{eb42}',         // Drop
        4 => '\u{e9d5}',         // CheckList
        super::SETTINGS_TAB_CLIPBOARD => '\u{e77f}',
        5 => '\u{e8b7}',         // FolderOpen
        6 => '\u{e91c}',         // ActionCenter
        7 => '\u{e715}',         // Mail
        8 => '\u{e787}',         // Calendar
        9 => '\u{e946}',         // Info
        10 => '\u{e71d}',        // AllApps
        11 | 15 => '\u{e9d2}',   // AreaChart
        12 => '\u{e706}',        // Brightness
        13 => '\u{e790}',        // Color
        14 => '\u{e707}',        // MapPin
        16 => '\u{e702}',        // Bluetooth
        19 => '\u{e8bd}',        // Message
        20 => '\u{e8c7}',        // PaymentCard
        super::SETTINGS_TAB_MARKET => '\u{e790}',
        super::SETTINGS_TAB_HOME => '\u{e80f}', // Home
        super::SETTINGS_TAB_PRIVACY => '\u{ea18}', // Shield
        _ => '\u{e770}',         // System
    }
}

pub(crate) fn icon_text(ui: &egui::Ui, glyph: char, fallback: &str) -> RichText {
    match symbol_font(ui, glyph, 14.0) {
        Some(font) => RichText::new(glyph.to_string()).font(font),
        None => RichText::new(fallback).size(15.0),
    }
}

#[derive(Clone, Default)]
struct Navigation {
    tab: Option<usize>,
    back: Vec<usize>,
    query: String,
    selection: usize,
}

impl Navigation {
    fn visit(&mut self, tab: usize) {
        if self.tab == Some(tab) { return; }
        if let Some(old) = self.tab.replace(tab) {
            if self.back.len() == 32 { self.back.remove(0); }
            self.back.push(old);
        }
        self.query.clear();
        self.selection = 0;
    }

    fn go_back(&mut self) -> Option<usize> {
        if !self.query.is_empty() {
            self.query.clear();
            self.selection = 0;
            return self.tab;
        }
        self.tab = self.back.pop().or(self.tab);
        self.tab
    }
}

fn keywords(tab: usize) -> &'static str {
    match tab {
        0 => "通用 截图 录屏 兼容渲染 全屏 general 语言 language 开机启动 autostart 深色 浅色 颜色模式 theme 模式",
        super::SETTINGS_TAB_DOCK => "悬浮任务栏 应用程序 坞 快捷 启动 窗口 固定 图标 显示方式 多屏 系统入口 跳转列表 声音 任务视图 dock launcher taskbar",
        1 => "音乐 music 播放器 歌词 lyrics 网易云 media player",
        2 => "专注 focus 番茄 休息 pomodoro timer",
        3 => "健康 health 喝水 久坐 午休 提醒 hydration water sedentary",
        4 => "待办 tasks todo 提醒",
        5 => "中转站 shelf 文件 file",
        super::SETTINGS_TAB_CLIPBOARD => "剪贴板 剪切板 复制 粘贴 历史 clipboard paste copy history",
        6 => "消息提醒 通知 专注免打扰 下载进度 微信 企业微信 qq 钉钉 飞书 wechat dingtalk lark notification 托盘",
        7 => "邮箱 邮件 mail email outlook imap",
        8 => "日程 日历 calendar 订阅 ics",
        9 => "关于 about 版本 更新 日志 许可 诊断 update diagnostics license",
        10 => "灵动岛 页面管理 常驻 顺序 图标 排列 无线设备电量 电脑电量 岛上显示 pages pinned reorder",
        11 => "ai 额度 ai usage 积分 余额 即梦 jimeng workbuddy claude codex deepseek quota",
        12 => "天气 weather 城市 位置 温度 和风天气 天气预警 播报 forecast",
        13 => "外观 appearance 液态玻璃 磨砂 经典 glass 皮肤 表情 形状 宠物 沉浸光感 光效 低配 动效 交互粒子 环境流光 亮度 反光 hover motion particles Jino",
        14 => "位置 position 自动避让 浏览器 browser 应用 全屏 显示器 monitor avoidance 闲置时折叠 闲置时贴边 轮播 idle fold rotate edge",
        15 => "系统性能 performance cpu gpu 内存 网络 磁盘",
        16 => "无线设备 蓝牙 wireless bluetooth 耳机 电量 鼠标 键盘 接收器",
        19 => "ai agent 会话 审批 工作台 session approval claude codex workbuddy",
        20 => "实时工资 live pay salary 排班 工资 薪水 薪资 发薪",
        super::SETTINGS_TAB_MARKET => "皮肤市场 新年 羊年 春节 羊 灯笼 迎春 桌面飘雪 岛顶积雪 互动 雪量 skin market lunar snow",
        super::SETTINGS_TAB_HOME => "主页 快捷应用 快捷工具 快捷方式 计算器 记事本 资源管理器 home app shortcuts launcher",
        super::SETTINGS_TAB_PRIVACY => "隐私指示 状态点 指示灯 权限 未读 消息 摄像头 相机 麦克风 位置 定位 颜色 privacy indicators camera microphone location unread colors",
        _ => "",
    }
}

pub(crate) fn result_title(tab: usize) -> &'static str {
    match tab {
        7 => crate::tr!("邮箱账户", "Mail accounts"),
        _ => super::settings_tab_title(tab),
    }
}

const SEARCH_TABS: [usize; 24] = [0, 13, 14, super::SETTINGS_TAB_PRIVACY, 10, super::SETTINGS_TAB_HOME, super::SETTINGS_TAB_DOCK, 19, 6, 7, 1, 2, 3, 4, 5, super::SETTINGS_TAB_CLIPBOARD, 8, 11, 20, 12, 15, 16, super::SETTINGS_TAB_MARKET, 9];

pub(crate) fn matches(query: &str, visible: impl Fn(usize) -> bool) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    if query.is_empty() { return Vec::new(); }
    let mut results = Vec::new();
    for tab in SEARCH_TABS {
        if !visible(tab) { continue; }
        let title = result_title(tab).to_lowercase();
        let terms = keywords(tab);
        if query.split_whitespace().all(|word| title.contains(word) || terms.contains(word)) {
            let rank = if title == query { 0 } else if title.contains(&query) { 1 } else { 2 };
            results.push((rank, tab));
        }
    }
    results.sort_by_key(|&(rank, _)| rank);
    results.into_iter().map(|(_, tab)| tab).collect()
}

/// Returns true while the content area is showing the search results.
pub(super) fn toolbar(app: &mut App, ui: &mut egui::Ui, opening: bool) -> bool {
    let ctx = ui.ctx().clone();
    let id = egui::Id::new("dabai-settings-navigation");
    let mut nav = if opening { Navigation::default() } else { ctx.data(|d| d.get_temp(id)).unwrap_or_default() };
    nav.visit(app.settings_tab);
    let field_id = id.with("query");
    let find = ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::F));
    let back_key = ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowLeft));
    let mut back = false;
    let mut enter = false;
    let mut query_changed = false;
    let mut delta = 0isize;
    ui.horizontal(|ui| {
        let name = crate::tr!("返回", "Back");
        let can_go_back=!nav.back.is_empty() || !nav.query.is_empty();
        let response=ui.add_enabled(can_go_back,egui::Button::new("").frame(false).min_size(egui::vec2(32.,32.))).on_hover_text(name);
        let center=response.rect.center();
        let ink=crate::settings_theme::Brush::SecondaryText.get(&ctx).gamma_multiply(if can_go_back{1.}else{0.66});
        let stem=egui::vec2(6.5,0.);
        ui.painter().line_segment([center-stem,center+stem],(1.45,ink));
        ui.painter().add(egui::Shape::line(vec![center-egui::vec2(0.,6.5),center-stem,center+egui::vec2(0.,6.5)],(1.45,ink)));
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), name));
        back = response.clicked() || back_key;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let width = (ui.available_width()-2.).min(360.0);
            let fill = ui.visuals().extreme_bg_color;
            let border = ui.visuals().widgets.inactive.bg_stroke;
            let frame = egui::Frame::new().fill(fill).stroke(border).corner_radius(9).inner_margin(egui::Margin::symmetric(12, 0));
            let area = frame.show(ui, |ui| {
                ui.allocate_ui_with_layout(egui::vec2((width - 26.0).max(64.0), 32.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (icon,_)=ui.allocate_exact_size(egui::vec2(16.,16.),egui::Sense::hover());
                let ink=crate::settings_theme::Brush::SecondaryText.get(&ctx);
                    let c=icon.center();
                    ui.painter().circle_stroke(c-egui::vec2(1.6,1.6),4.9,(1.55,ink));
                    ui.painter().line_segment([c+egui::vec2(1.9,1.9),c+egui::vec2(6.4,6.4)],(1.55,ink));
                    let placeholder = crate::tr!("查找设置", "Find a setting");
                    let input_width = (ui.available_width() - 32.0).max(24.0);
                    let edit = ui.add_sized([input_width, 28.0], egui::TextEdit::singleline(&mut nav.query)
                        .id(field_id).frame(false)
                        .margin(egui::Margin::ZERO)
                        .vertical_align(egui::Align::Center));
                    if nav.query.is_empty(){
                        let hint=ui.painter().layout_no_wrap(placeholder.to_owned(),egui::TextStyle::Body.resolve(ui.style()),ink);
                        let center=egui::pos2(edit.rect.left()+3.+hint.mesh_bounds.width()/2.,icon.center().y);
                        ui.painter_at(edit.rect).galley(center-hint.mesh_bounds.center().to_vec2(),hint,ink);
                    }
                    if find { edit.request_focus(); }
                    if edit.changed() { nav.selection = 0; query_changed = true; }
                    if edit.has_focus() || edit.lost_focus() {
                        enter = ctx.input(|i| i.key_pressed(egui::Key::Enter));
                        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                            nav.query.clear();
                            edit.surrender_focus();
                        }
                        for (key, step) in [(egui::Key::ArrowDown, 1), (egui::Key::ArrowUp, -1)] {
                            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) { delta = step; }
                        }
                    }
                    if !nav.query.is_empty() {
                        let clear = crate::tr!("清除搜索", "Clear search");
                        let button = egui::Button::new(icon_text(ui, '\u{e711}', "×")).frame(false).min_size(egui::vec2(22.0, 24.0));
                        let response = ui.add(button).on_hover_text(clear);
                        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, clear));
                        if response.clicked() { nav.query.clear(); edit.request_focus(); }
                    }
                });
            });
            if ctx.memory(|m| m.has_focus(field_id)) {
                let rect = area.response.rect;
                ui.painter().hline(rect.x_range().shrink(2.0), rect.bottom() - 1.0, egui::Stroke::new(2.0_f32, crate::settings_theme::accent(&ctx)));
            }
        });
    });
    if back {
        if let Some(tab) = nav.go_back() { app.settings_tab = tab; }
    }
    let searching = !nav.query.trim().is_empty();
    if searching {
        let found = matches(&nav.query, |tab| app.settings_group_visible(tab, tab));
        if query_changed {
            use crate::app::feedback::Action;
            app.feedback(if found.is_empty() { Action::Empty } else { Action::Found });
        }
        ui.add_space(8.0);
        ui.heading(crate::tr!("搜索结果", "Search results"));
        if found.is_empty() {
            ui.label(crate::tr!("没有找到匹配的设置", "No matching settings"));
        } else {
            nav.selection = nav.selection.saturating_add_signed(delta).min(found.len() - 1);
            let mut target = enter.then_some(found[nav.selection]);
            egui::ScrollArea::vertical().id_salt("settings-search-results").show(ui, |ui| {
                for (index, &tab) in found.iter().enumerate() {
                    let active = index == nav.selection;
                    let selected = active && ctx.memory(|m| m.has_focus(field_id));
                    let contrast = crate::settings_theme::windows_colors(&ctx).contrast;
                    let mut title = RichText::new(result_title(tab));
                    if let Some(c) = contrast.filter(|_| selected) { title = title.color(c.on_highlight); }
                    let mut button = egui::Button::new(title).selected(selected)
                        .min_size(egui::vec2(ui.available_width(), 36.0));
                    if let Some(c) = contrast.filter(|_| selected) { button = button.fill(c.highlight); }
                    let row = ui.add(button);
                    if active && delta != 0 { row.scroll_to_me(None); }
                    if row.clicked() { target = Some(tab); }
                }
            });
            if let Some(tab) = target {
                nav.visit(tab);
                nav.query.clear();
                app.settings_tab = tab;
                ctx.memory_mut(|m| m.surrender_focus(field_id));
                ctx.request_repaint();
            }
        }
    }
    ctx.data_mut(|d| d.insert_temp(id, nav));
    searching
}

pub(super) fn dismiss_search(ctx: &egui::Context) {
    let id = egui::Id::new("dabai-settings-navigation");
    ctx.data_mut(|d| {
        if let Some(mut nav) = d.get_temp::<Navigation>(id) {
            nav.query.clear();
            nav.selection = 0;
            d.insert_temp(id, nav);
        }
    });
}

pub(crate) fn focus_ring(ui: &egui::Ui, response: &egui::Response) {
    if response.has_focus() {
        use crate::settings_theme::Brush;
        let inner = egui::Stroke::new(1.0_f32, Brush::FocusInner.get(ui.ctx()));
        let outer = egui::Stroke::new(2.0_f32, Brush::FocusOuter.get(ui.ctx()));
        ui.painter().rect_stroke(response.rect.expand(1.0), 4.0, inner, egui::StrokeKind::Inside);
        ui.painter().rect_stroke(response.rect.expand(3.0), 6.0, outer, egui::StrokeKind::Inside);
    }
}

pub(super) fn feature_icon(ui: &mut egui::Ui, page: usize, fallback: egui::ImageSource<'static>) {
    let tab = crate::app::PAGE_SETTINGS_TABS[page];
    let glyph = glyph_for_tab(tab);
    let font = symbol_font(ui, glyph, 20.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(28.0, 32.0), egui::Sense::hover());
    if page == crate::app::FOCUS_PAGE {
        egui::Image::new(egui::include_image!("../assets/settings-fluent/focus-target.svg"))
            .tint(ui.visuals().text_color()).paint_at(ui, egui::Rect::from_center_size(rect.center(), egui::vec2(22.0,22.0)));
        return;
    }
    match font {
        Some(font) => { ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, glyph, font, ui.visuals().text_color()); }
        None => egui::Image::new(fallback).paint_at(ui,egui::Rect::from_center_size(rect.center(),egui::vec2(22.0,22.0))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fluent_settings_search_routes_and_history() {
        assert_eq!(matches("即梦", |_| true), [11]);
        assert_eq!(matches("DINGTALK", |_| true), [6]);
        assert_eq!(matches("  自动避让 ", |_| true), [14]);
        assert_eq!(matches("麦克风", |_| true), [super::super::SETTINGS_TAB_PRIVACY]);
        assert_eq!(matches("privacy camera", |_| true), [super::super::SETTINGS_TAB_PRIVACY]);
        assert!(matches("喝水", |tab| tab != 3).is_empty());
        assert_eq!(matches("喝水", |_| true), [3]);
        assert_eq!(matches("番茄", |_| true), [2]);
        assert_eq!(matches("快捷应用", |_| true), [super::super::SETTINGS_TAB_HOME]);
        assert!(matches("   ", |_| true).is_empty());
        let mut nav = Navigation::default();
        for tab in [0, 6, 6, 11] { nav.visit(tab); }
        nav.query = "glass".into();
        assert_eq!(nav.go_back(), Some(11));
        assert_eq!(nav.go_back(), Some(6));
        assert_eq!(nav.go_back(), Some(0));
    }
}
