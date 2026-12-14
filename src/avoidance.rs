//! 自动避让设置与正在运行的应用选择。
use crate::{
    extras::{setting_row, settings_card, settings_label},
    model::Settings,
};
use eframe::egui::{self, Color32, Rect, Vec2};
use std::sync::mpsc::{self, Receiver};

#[derive(Clone, Debug)]
pub(crate) struct Candidate {
    pub path: String,
    pub name: String,
    pub title: String,
    pub browser: bool,
}

pub(crate) fn same_app(a: &str, b: &str) -> bool {
    fn comparable(path: &str) -> std::borrow::Cow<'_, str> {
        use std::borrow::Cow;
        let path = path.trim().trim_matches('"');
        let path = if path.contains('/') {
            Cow::Owned(path.replace('/', "\\"))
        } else {
            Cow::Borrowed(path)
        };
        if let Some(dos) = path
            .strip_prefix(r"\\?\")
            .or_else(|| path.strip_prefix(r"\??\"))
        {
            if dos
                .get(..4)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(r"unc\"))
            {
                return Cow::Owned(format!(r"\\{}", &dos[4..]));
            }
            return Cow::Owned(dos.to_owned());
        }
        path
    }
    let left = comparable(a);
    let right = comparable(b);
    left.eq_ignore_ascii_case(&right)
        || (!left.is_ascii()
            && !right.is_ascii()
            && left
                .chars()
                .flat_map(char::to_lowercase)
                .eq(right.chars().flat_map(char::to_lowercase)))
}
pub(crate) fn contains_app(apps: &[(String, String)], path: &str) -> bool {
    apps.iter().any(|(p, _)| same_app(p, path))
}

#[derive(Default)]
pub(crate) struct Picker {
    pub(crate) open: bool,
    pub(crate) entries: Vec<Candidate>,
    query: String,
    selected: Option<String>,
    rx: Option<Receiver<Result<Vec<Candidate>, String>>>,
    error: String,
    icons: crate::icons::Cache,
    /// 「全部添加」先进入确认状态，再点一次「确定添加」才真正添加。
    confirm_all: bool,
}
impl Picker {
    fn refresh(&mut self, ctx: &egui::Context) {
        if self.rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.error.clear();
        self.selected = None;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            #[cfg(windows)]
            let result = crate::system::avoidance_windows();
            #[cfg(not(windows))]
            let result = Err(crate::tr!(
                "应用选择仅支持 Windows",
                "App selection is available on Windows"
            )
            .into());
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    fn icon(cache: &mut crate::icons::Cache, ui: &egui::Ui, rect: Rect, path: &str, name: &str) {
        if let Some(texture) = cache
            .get(ui.ctx(), std::path::Path::new(path))
            .and_then(|p| p.image)
        {
            ui.painter().image(
                texture.id(),
                rect,
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            ui.painter()
                .rect_filled(rect, 7.0, ui.visuals().widgets.inactive.bg_fill);
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                name.chars().next().unwrap_or('▦'),
                crate::theme::font(17.0, crate::theme::W::Semibold),
                ui.visuals().text_color(),
            );
        }
    }
    pub(crate) fn settings(&mut self, ui: &mut egui::Ui, settings: &mut Settings) {
        settings_label(ui, crate::tr!("前台应用避让", "Foreground apps"));
        settings_card(ui, |panel| {
            setting_row(
                panel,
                crate::tr!("自动避让", "Auto-avoid apps"),
                crate::tr!(
                    "切到下列应用时收至灵动条，切走后恢复灵动胶囊。",
                    "Collapse to the strip while a matching app is active."
                ),
                &mut settings.browser_minimal,
            );
            panel.add_enabled_ui(settings.browser_minimal, |list| {
                list.separator();
                setting_row(
                    list,
                    crate::tr!("常用浏览器与 Word", "Browsers and Word"),
                    crate::tr!(
                        "检测岛下的标签页、搜索栏和工具栏等内容，在发生遮挡时收起。",
                        "Collapse over tabs, search fields and toolbars."
                    ),
                    &mut settings.avoid_browsers,
                );
                list.separator();
                crate::extras::settings_control_row(
                    list,
                    crate::tr!("自定义应用", "Custom apps"),
                    100.0,
                    |row| {
                        row.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |actions| {
                                if actions
                                    .button(crate::tr!("＋ 添加应用", "+ Add app"))
                                    .clicked()
                                {
                                    self.query.clear();
                                    self.open = true;
                                    self.refresh(actions.ctx());
                                }
                            },
                        )
                        .response
                    },
                );
                list.add_space(6.0);
                if settings.avoid_apps.is_empty() {
                    list.add_sized(
                        [list.available_width(), 44.0],
                        egui::Label::new(
                            egui::RichText::new(crate::tr!(
                                "添加需要自动避让的其他应用",
                                "Add other apps to avoid"
                            ))
                            .weak()
                            .size(11.5),
                        ),
                    );
                } else {
                    let mut remove = None;
                    list.scope(|list| {
                        list.style_mut().always_scroll_the_only_direction = true;
                        egui::ScrollArea::horizontal()
                            .id_salt("avoidance-icon-grid")
                            .max_height(52.)
                            .auto_shrink([false, true])
                            .show(list, |list| {
                                list.horizontal(|row| {
                                    row.spacing_mut().item_spacing.x = 8.;
                                    for (i, (path, name)) in settings.avoid_apps.iter().enumerate()
                                    {
                                        if self.app_tile(row, path, name) {
                                            remove = Some(i);
                                        }
                                    }
                                });
                            });
                    });
                    if let Some(i) = remove {
                        let (path, _) = settings.avoid_apps.remove(i);
                        self.icons.remove(std::path::Path::new(&path));
                    }
                }
                list.add_space(5.0);
                list.weak(crate::tr!(
                    "切到插件浮窗时，宿主窗口仍遮住岛就会继续避让。",
                    "When a floating tool is active, the island stays out of the way while its host covers it."
                ));
            });
        });
    }
    fn app_tile(&mut self, ui: &mut egui::Ui, path: &str, name: &str) -> bool {
        let (bounds, tile) = ui.allocate_exact_size(Vec2::splat(52.), egui::Sense::hover());
        if !ui.is_rect_visible(bounds) {
            return false;
        }
        ui.painter()
            .rect_filled(bounds, 9., ui.visuals().faint_bg_color);
        Self::icon(
            &mut self.icons,
            ui,
            Rect::from_center_size(bounds.center(), Vec2::splat(32.)),
            path,
            name,
        );
        tile.on_hover_text(crate::tr!("{name}\n所有窗口\n{path}","{name}\nAll windows\n{path}";));
        let at = bounds.max - egui::vec2(8., 44.);
        let hit = ui.interact(
            Rect::from_center_size(at, Vec2::splat(20.)),
            ui.id().with(("remove-foreground-app", path)),
            egui::Sense::click(),
        );
        ui.painter()
            .circle_filled(at, 7., ui.style().interact(&hit).bg_fill);
        ui.painter().text(
            at,
            egui::Align2::CENTER_CENTER,
            "×",
            crate::theme::font(9., crate::theme::W::Regular),
            ui.visuals().text_color(),
        );
        hit.on_hover_text(crate::tr!("移除 {name}","Remove {name}";))
            .clicked()
    }
    fn reason(app: &Candidate, settings: &Settings) -> Option<&'static str> {
        if settings.avoid_browsers && app.browser {
            Some(crate::tr!(
                "浏览器规则已覆盖",
                "Covered by the browser rule"
            ))
        } else if contains_app(&settings.avoid_apps, &app.path) {
            Some(crate::tr!("已添加", "Added"))
        } else {
            None
        }
    }
    pub(crate) fn dialog(&mut self, ctx: &egui::Context, settings: &mut Settings) {
        if !self.open {
            return;
        }
        let reply=self.rx.as_ref().and_then(|rx|match rx.try_recv() {
            Ok(reply)=>Some(reply),
            Err(mpsc::TryRecvError::Empty)=>None,
            Err(mpsc::TryRecvError::Disconnected)=>Some(Err(crate::tr!("无法读取应用列表，请刷新重试","Could not read the app list. Refresh to try again.").into())),
        });
        if let Some(result)=reply {
            self.rx=None;
            match result {
                Ok(apps)=>{self.entries=apps;self.error.clear();}
                Err(message)=>{self.entries.clear();self.error=message;}
            }
        }
        let mut close = false;
        let response=egui::Modal::new(egui::Id::new("avoidance-picker"))
            .frame(crate::extras::settings_modal_frame(ctx)).backdrop_color(Color32::from_black_alpha(110)).show(ctx,|ui|{
            ui.visuals_mut().override_text_color = Some(crate::settings_theme::Brush::Text.get(ctx));
            let viewport = ctx.screen_rect();
            ui.set_width((viewport.width() - 48.0).clamp(120.0, 410.0));
            close = crate::extras::settings_modal_title(ui, crate::tr!("添加应用", "Add app"));
            crate::extras::settings_hint(ui, crate::tr!("选择正在运行的应用，添加后自动记住。", "Choose a running app to remember it."));
            ui.add_space(12.0);
            ui.add(egui::TextEdit::singleline(&mut self.query).hint_text(crate::tr!("搜索应用或窗口标题", "Search apps or window titles")).desired_width(f32::INFINITY));
            ui.add_space(8.0);
            if !self.error.is_empty(){ui.colored_label(ui.visuals().error_fg_color,&self.error);}
            if self.rx.is_some(){ui.horizontal(|ui|{ui.spinner();ui.label(crate::tr!("正在读取应用…", "Loading apps…"));});}
            let query=self.query.trim().to_lowercase();
            let entries:smallvec::SmallVec<[usize;32]>=(0..self.entries.len()).filter(|&index|{
                if query.is_empty() {return true;}
                let app=&self.entries[index];
                app.name.to_lowercase().contains(&query) || app.title.to_lowercase().contains(&query)
            }).collect();
            egui::ScrollArea::vertical().id_salt("avoidance-apps").max_height((viewport.height() - 250.0).clamp(80.0, 285.0)).show(ui,|ui|{
                if entries.is_empty() && self.rx.is_none() && self.error.is_empty(){ui.label(crate::tr!("未找到匹配的窗口，可刷新或选择应用文件。", "No matching windows. Refresh or choose an app file."));}
                for &index in &entries {
                    let app=&self.entries[index];
                    let (rect,response)=ui.allocate_exact_size(egui::vec2(ui.available_width(),58.0),egui::Sense::click());
                    if !ui.is_rect_visible(rect){continue;}
                    let reason=Self::reason(app,settings);
                    if self.selected.as_ref().is_some_and(|p|same_app(p,&app.path)) {
                        ui.painter().rect_filled(rect,7.0,ui.visuals().selection.bg_fill);
                    }else if reason.is_none() && response.hovered(){ui.painter().rect_filled(rect,7.0,ui.visuals().widgets.hovered.bg_fill);}
                    Self::icon(&mut self.icons,ui,Rect::from_min_size(rect.min+egui::vec2(8.0,13.0),Vec2::splat(32.0)),&app.path,&app.name);
                    let c=crate::paint::Card::new(ui,rect.min,rect);
                    let ink=if reason.is_some(){ui.visuals().weak_text_color()}else{ui.visuals().text_color()};
                    let width=(rect.width()-56.0-if reason.is_some(){112.0}else{0.0}).max(40.0);
                    c.centered_text(50.0,19.0,&c.fit(&app.name,13.0,crate::theme::W::Regular,width),13.0,crate::theme::W::Regular,ink,crate::paint::H::Left);
                    c.centered_text(50.0,39.0,&c.fit(&app.title,11.0,crate::theme::W::Regular,width),11.0,crate::theme::W::Regular,ui.visuals().weak_text_color(),crate::paint::H::Left);
                    if let Some(reason)=reason{c.centered_text(rect.width()-8.0,29.0,reason,10.5,crate::theme::W::Regular,ui.visuals().weak_text_color(),crate::paint::H::Right);}
                    if response.clicked() && reason.is_none(){self.selected=Some(app.path.clone());}
                    response.on_hover_ui(|tip| {tip.label(&app.title);tip.label(&app.path);});
                }
            });
            ui.add_space(10.0);
            ui.horizontal(|ui|{
                if ui.add_enabled(self.rx.is_none(),egui::Button::new(crate::tr!("刷新列表", "Refresh"))).clicked(){self.refresh(ctx);}
                #[cfg(windows)]
                if ui.button(crate::tr!("选择 .exe 文件…", "Choose .exe file…")).clicked() {
                    match crate::system::pick_files_for(crate::tr!("选择要避让的应用", "Choose an app to avoid"),false) {
                        Ok(paths)=>if let Some(file)=paths.first(){
                            if let Some((path,name))=crate::system::avoidance_executable(file) {
                                let own=std::env::current_exe().ok().is_some_and(|p|same_app(&p.to_string_lossy(),&path));
                                if own {self.error=crate::tr!("请选择其他应用。", "Choose a different application.").into();}
                                else if contains_app(&settings.avoid_apps,&path){self.error=crate::tr!("这个应用已在列表中。", "This app is already in the list.").into();}
                                else {settings.avoid_apps.push((path,name));close=true;}
                            } else {self.error=crate::tr!("请选择 .exe 应用文件。", "Choose an .exe application file.").into();}
                        },
                        Err(_)=>self.error=crate::tr!("无法打开文件选择器，请重试。", "Couldn't open the file picker. Try again.").into(),
                    }
                }
            });
            ui.add_space(12.0);
            // 二次确认：一次添加很多应用，先说清楚数量。
            if self.confirm_all {
                let addable=entries.iter().filter(|&&index|Self::reason(&self.entries[index],settings).is_none()).count();
                ui.add_space(8.0);
                egui::Frame::new().fill(crate::settings_theme::color(ctx,Color32::from_rgb(51,41,26),Color32::from_rgb(255,246,230))).corner_radius(8.0).inner_margin(egui::Margin::symmetric(12,10)).show(ui,|ui|{
                    ui.set_width(ui.available_width());
                    ui.label(egui::RichText::new(crate::tr!("将把当前列表中 {addable} 个应用全部加入自动避让，确定吗？", "Add all {addable} listed apps to auto-avoid?";)).size(12.5));
                    ui.add_space(6.0);
                    ui.horizontal(|ui|{
                        if ui.add_sized([88.0,28.0],egui::Button::new(crate::tr!("确定添加", "Confirm"))).clicked(){
                            for &index in &entries {let app=&self.entries[index];
                                if Self::reason(app,settings).is_none(){settings.avoid_apps.push((app.path.clone(),app.name.clone()));}
                            }
                            self.confirm_all=false;close=true;
                        }
                        if ui.add_sized([72.0,28.0],egui::Button::new(crate::tr!("再想想", "Go back"))).clicked(){self.confirm_all=false;}
                    });
                });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                let selected=self.entries.iter().find(|a|self.selected.as_ref().is_some_and(|p|same_app(p,&a.path)) && Self::reason(a,settings).is_none());
                if ui.add_enabled(selected.is_some(),egui::Button::new(crate::tr!("添加", "Add")).min_size(egui::vec2(72.0,30.0))).clicked(){
                    let app=selected.unwrap();settings.avoid_apps.push((app.path.clone(),app.name.clone()));close=true;
                }
                let addable=entries.iter().any(|&index|Self::reason(&self.entries[index],settings).is_none());
                let can_add_all=self.rx.is_none() && self.error.is_empty() && addable;
                if !self.confirm_all {
                    if ui.add_enabled(can_add_all,egui::Button::new(crate::tr!("全部添加", "Add all")).min_size(egui::vec2(80.0,30.0)))
                        .on_hover_text(crate::tr!("添加当前列表中所有可添加的应用", "Add all available apps in this list")).clicked(){self.confirm_all=true;}
                }
                if ui.add_sized([72.0,30.0],egui::Button::new(crate::tr!("取消", "Cancel"))).clicked(){if self.confirm_all{self.confirm_all=false;}else{close=true;}}
            });
        });
        if close || response.should_close() {
            self.open = false;
            self.confirm_all = false;
            self.entries = Vec::new();
            self.icons.retain(
                &settings
                    .avoid_apps
                    .iter()
                    .map(|(p, _)| std::path::PathBuf::from(p))
                    .collect::<Vec<_>>(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_apps_match_full_path_and_ignore_case_and_slashes() {
        let apps = vec![(r"D:\Apps\Editor.exe".into(), "编辑器".into())];
        assert!(contains_app(&apps, "d:/apps/EDITOR.exe"));
        assert!(!contains_app(&apps, r"C:\Other\Editor.exe"));
    }
    #[test]
    fn picker_disables_duplicates_and_browser_rules_only_when_enabled() {
        let app = Candidate {
            path: r"D:\Quark\quark.exe".into(),
            name: "夸克".into(),
            title: "新标签页".into(),
            browser: true,
        };
        let mut settings = Settings::default();
        assert_eq!(Picker::reason(&app, &settings), Some("浏览器规则已覆盖"));
        settings.avoid_browsers = false;
        assert_eq!(Picker::reason(&app, &settings), None);
        settings
            .avoid_apps
            .push((app.path.to_uppercase(), app.name.clone()));
        assert_eq!(Picker::reason(&app, &settings), Some("已添加"));
    }
}
