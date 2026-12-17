use crate::{app::{App, Cmd}, paint::{Card,H}, theme::{self,W}};
use eframe::egui::{self,Color32};
use serde::{Deserialize,Serialize};
use std::path::{Path, PathBuf};

use crate::dabai_gestures as gestures;
mod dashboard;
mod settings;
mod overview;
mod board;
mod editor;
mod tile_layout;
mod placement;
mod tile_content;

#[derive(Clone,Debug,Eq,PartialEq,Serialize,Deserialize)]
pub(crate) struct Shortcut { pub label:String, pub target:PathBuf }

pub(crate) fn defaults()->Vec<Shortcut>{
    let windows=std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(||PathBuf::from(r"C:\Windows"));
    [("计算器",r"System32\calc.exe"),("记事本",r"System32\notepad.exe"),("资源管理器","explorer.exe")]
        .into_iter().map(|(label,name)|Shortcut{label:label.into(),target:windows.join(name)}).collect()
}

#[derive(Default)]
pub(crate) struct State{
    edit:Option<editor::Draft>,
    board:board::Editor,
    page:usize,
    scroll:f32,
    pub(crate) storage:Option<(f64,u64,u64)>,
    disk_pending:Option<std::sync::mpsc::Receiver<(u64,u64)>>,
    resizing:Option<tile_layout::Resize>,
    moving:Option<placement::Move>,
    shortcuts: ShortcutEditor,
    greeting: gestures::Greeting,
    portrait: Option<gestures::Portrait>,
}

impl State {
    pub(crate) fn greeting_face(&self) -> Option<usize> {
        self.greeting.face()
    }

    pub(crate) fn leave_face(&mut self, now: f64) {
        self.moving = None;
        self.resizing = None;
        self.greeting.enter_or_leave(false, now);
        self.portrait = None;
    }

}

#[derive(Default)]
pub(crate) struct ShortcutEditor {
    icons: crate::taskbar::art::Icons,
    renaming:Option<PathBuf>,
    focus_after_reorder: Option<egui::Id>,
    draft:String,
    feedback:String,
}
impl ShortcutEditor {
    /// Draw the shortcut's name, path and editing controls. Returns true on removal.
    fn shortcut_fields(&mut self, ui: &mut egui::Ui, app: &mut Shortcut) -> bool {
        let name_id = ui.make_persistent_id("shortcut-name");
        if self.renaming.as_ref() == Some(&app.target) {
            let width = (ui.available_width() - 114.0).max(64.0);
            let input = ui.add(egui::TextEdit::singleline(&mut self.draft).id(name_id).desired_width(width).char_limit(32));
            let editing = input.has_focus() || input.lost_focus();
            let enter = editing && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let escape = editing && ui.input(|i| i.key_pressed(egui::Key::Escape));
            let valid = !self.draft.trim().is_empty();
            let save = ui.add_enabled(valid, egui::Button::new(crate::tr!("保存", "Save"))).clicked();
            let cancel = ui.button(crate::tr!("取消", "Cancel")).clicked();
            if cancel || escape {
                self.renaming = None;
            } else if valid && (save || enter) {
                app.label = self.draft.trim().to_owned();
                self.renaming = None;
            }
            return false;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.spacing_mut().button_padding.x = 4.0;
            let button = |ui: &mut egui::Ui, glyph, fallback, action: &str| {
                let label = format!("{action} · {}", app.label);
                let icon = crate::extras::settings_icon_text(ui, glyph, fallback);
                let response = ui.add(egui::Button::new(icon).min_size(egui::vec2(28.0, 28.0))).on_hover_text(&label);
                response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &label));
                response.clicked()
            };
            let remove = button(ui, '\u{e74d}', "×", crate::tr!("移除快捷方式", "Remove shortcut"));
            if button(ui, '\u{e70f}', "✎", crate::tr!("重命名", "Rename")) {
                self.renaming = Some(app.target.clone());
                self.draft = app.label.clone();
                ui.memory_mut(|m| m.request_focus(name_id));
            }
            let width = ui.available_width();
            ui.allocate_ui_with_layout(egui::vec2(width, 36.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(width);
                ui.add(egui::Label::new(&app.label).truncate()).on_hover_text(&app.label);
                let path = app.target.to_string_lossy();
                ui.add(egui::Label::new(egui::RichText::new(path.as_ref()).small().weak()).truncate()).on_hover_text(path.as_ref());
            });
            remove
        }).inner
    }
}

impl App {
    pub(crate) fn face_proximity(&mut self, near: bool) {
        let can_greet = self.t >= self.dabai.pet_gesture_until && !self.tracking_position_pointer();
        self.dabai.home.greeting.enter_or_leave(near && can_greet, self.t);
    }

    fn home_portrait(&mut self, c: &Card, mid: f32) -> egui::Response {
        self.home_portrait_in(c,[mid-110.,37.,220.,104.])
    }

    fn home_portrait_in(&mut self, c:&Card, [x,y,w,h]:[f32;4]) -> egui::Response {
        let rect=c.rect(x,y,w,h);
        let face_button=c.hit_drag(x,y,w,h,"home-dabai")
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        face_button.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, c.live, "与Jino互动"));
        let live = c.live && self.open;
        let held = live && face_button.is_pointer_button_down_on();
        if live {
            self.face_proximity(face_button.hovered() || held);
            if face_button.clicked() {
                self.touch_dabai(gestures::paired_tap(c.ui.ctx(), face_button.id));
            }
        }
        let animate = live && crate::bar_layout::animations_enabled() && c.ui.style().animation_time > 0.0;
        let look = if live { gestures::look_at(c, rect) } else { egui::Vec2::ZERO };
        let sustained_press = held && (!animate || c.ui.input(|i| {
            i.pointer.press_start_time().is_some_and(|at| i.time - at >= 0.14)
        }));
        let face = if sustained_press { 17 } else { self.face_index() };
        let pose = self.dabai.home.portrait.get_or_insert_with(Default::default)
            .sample(self.t, face, look, held, animate);
        let dark_ink = self.island_palette().is_some_and(|palette| palette.ink[0] < 128);
        crate::dabai_face::in_rect(c, rect, pose.from, pose.face, pose.mix, self.t, crate::dabai_face::FaceStyle::Eyes { dark: dark_ink }, pose.gaze, pose.press, self.pet.music_eyes());
        if pose.moving {
            gestures::repaint_motion(c);
        }
        face_button
    }

    pub(crate) fn draw_home(&mut self,c:&Card,env:&crate::app::Env,cmds:&mut Vec<Cmd>){
        let editing=self.editing_home();
        if self.overview_mode() {
            if editing {
                if !self.dabai.home.edit.as_ref().is_some_and(|d|d.picker){self.overview(c,env,cmds);}
                self.edit_panel(c);
            }else{self.overview(c,env,cmds);}
            return;
        }
        if !self.dabai.home.edit.as_ref().is_some_and(|d|d.picker) {self.home_dashboard(c,env,cmds);}
        if editing {self.edit_panel(c);return;}
        let width=self.expanded_width();
        self.edit_button(c,209.5+width*0.5-34.,172.);
        let mid=209.5-22.;
        let left=209.5-width/2.+17.;
        let shortcuts=c.shifted(0.,-6.);
        let c=&shortcuts;
        let count=self.settings.dabai.home_apps.len();
        if count==0{
            let add=c.hit(mid-58.,158.,116.,36.,"home-empty");
            c.centered_text(mid,176.,"＋ 添加快捷应用",13.,W::Semibold,theme::WHITE,H::Center);
            if add.clicked(){self.open_home_shortcut_settings();}
            return;
        }
        let per_page=((width-120.)/66.).floor().clamp(1.,5.) as usize;
        let pages=count.div_ceil(per_page);
        self.dabai.home.page=self.dabai.home.page.min(pages-1);
        if pages>1{
            for (x,dir,label) in [(left-8.,-1,"‹"),(mid+width*0.5-53.,1,"›")]{
                c.centered_text(x+10.,176.,label,18.,W::Semibold,theme::GRAY,H::Center);
                if c.hit(x,153.,21.,46.,("home-page",dir)).clicked(){self.dabai.home.page=(self.dabai.home.page as isize+dir).rem_euclid(pages as isize) as usize;}
            }
        }
        let apps=self.settings.dabai.home_apps.iter().skip(self.dabai.home.page*per_page).take(per_page).cloned().collect::<Vec<_>>();
        let start=mid-(apps.len() as f32-1.)*33.;
        for (i,app) in apps.iter().enumerate(){
            let x=start+66.*i as f32;
            let button=c.hit(x-29.,151.,58.,57.,("home-app",i)).on_hover_text(&app.label).on_hover_cursor(egui::CursorIcon::PointingHand);
            button.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,c.live,&app.label));
            let (hover,press)=c.hover_t(&button);
            let plate=c.scaled(x,177.,1.+hover*0.035-press*0.055);
            plate.fill(x-15.,153.,30.,30.,8.,Color32::from_white_alpha((hover*31.) as u8));
            if !self.system_file_icon(&plate,&app.target,x,168.,22.) {
                shortcut_fallback(&plate,&app.target,x,168.);
            }
            c.centered_text(x,196.,&c.fit(&app.label,11.5,W::Regular,60.),11.5,W::Regular,theme::WHITE,H::Center);
            if button.clicked(){cmds.push(Cmd::Open(app.target.clone()));}
        }
    }
    pub(crate) fn open_home_shortcut_settings(&mut self) {
        self.settings_tab = crate::extras::SETTINGS_TAB_HOME;
        self.open_settings();
    }

    pub(crate) fn home_shortcut_settings(&mut self, ui: &mut egui::Ui) {
        self.home_widgets_settings(ui);
        self.dabai.home.shortcuts.show(ui,&mut self.settings.dabai.home_apps,false);
    }

    #[cfg(test)]
    pub(crate) fn add_home_shortcuts(&mut self,paths:Vec<PathBuf>){
        self.dabai.home.shortcuts.add(&mut self.settings.dabai.home_apps,paths);
    }
}

impl ShortcutEditor {
    pub(crate) fn show(&mut self,ui:&mut egui::Ui, apps:&mut Vec<Shortcut>,dock:bool){
        use crate::extras::{settings_card, settings_hint, settings_label};
        let refocus = self.focus_after_reorder.take();
        if let Some(id) = refocus {
            // egui also uses arrow presses for directional focus navigation at the end of a frame.
            ui.memory_mut(|m| {
                if m.focused().is_some_and(|current| m.had_focus_last_frame(current)) { m.request_focus(id); }
            });
        }
        settings_label(ui, if dock {crate::tr!("固定应用","Pinned apps")} else {crate::tr!("快捷应用", "Quick apps")});
        settings_card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                #[cfg(windows)]
                if dock && ui.button(crate::tr!("导入系统固定应用","Import Windows pins")).on_hover_text(crate::tr!("仅追加可读取的快捷方式，部分商店应用可能不可用。","Adds readable shortcuts only. Some Store apps may be unavailable.")).clicked() {
                    let mut paths:Vec<_>=std::env::var_os("APPDATA").map(PathBuf::from)
                        .and_then(|root| std::fs::read_dir(root.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar")).ok())
                        .into_iter().flatten().flatten().map(|e|e.path())
                        .filter(|p|p.extension().is_some_and(|ext|ext.eq_ignore_ascii_case("lnk"))).collect();
                    paths.sort();
                    let mut all=paths.clone();all.extend(apps.iter().filter(|a|a.target.extension().is_some_and(|e|e.eq_ignore_ascii_case("lnk"))).map(|a|a.target.clone()));
                    let links=crate::system::task_windows::links(&all);
                    let key=|p:&PathBuf|links.get(p).unwrap_or(p).to_string_lossy().to_lowercase();
                    let mut seen:std::collections::HashSet<_>=apps.iter().map(|a|key(&a.target)).collect();
                    paths.retain(|p|seen.insert(key(p)));
                    let n=apps.len();
                    self.add(apps,paths);
                    let added=apps.len()-n;
                    self.feedback=crate::tr!("已导入 {added} 项，仅追加未固定的 Windows 快捷方式。","Imported {added} new Windows shortcuts.";);
                }
                if ui.button(crate::tr!("＋ 添加应用", "+ Add apps")).clicked() {
                    #[cfg(windows)]
                    match crate::system::pick_files_for(crate::tr!("选择应用或快捷方式", "Choose apps or shortcuts"), true) {
                        Ok(paths) => self.add(apps,paths),
                        Err(_) => self.feedback = crate::tr!("无法打开文件选择器。", "The file picker could not be opened.").into(),
                    }
                }
            });
            if dock {
                settings_hint(ui, crate::tr!("仅用于任务栏。拖动手柄排序，也可右键固定运行中的应用，连续右键两次取消固定。", "Dock only. Drag to reorder, right-click an app to pin, or right-click twice to unpin."));
            } else if apps.is_empty() {
                settings_hint(ui, crate::tr!("添加应用后，即可从主页打开。", "Add an app to launch it from Home."));
            } else {
                settings_hint(ui, crate::tr!("拖动左侧手柄调整顺序，主页将从左到右按此顺序显示。", "Drag the handles on the left to change the order of apps on Home."));
            }
            if !self.feedback.is_empty() {
                ui.label(&self.feedback);
            }
            self.icons.retain(&apps.iter().map(|a|a.target.clone()).collect::<Vec<_>>());
            let (pointer, down, released, escape) = ui.input(|i| (
                i.pointer.interact_pos(), i.pointer.primary_down(), i.pointer.primary_released(), i.key_pressed(egui::Key::Escape),
            ));
            let pointer = pointer.filter(|p| ui.clip_rect().contains(*p));
            let mut dragged = None;
            let mut destination = None;
            let mut reorder = None;
            let mut remove = None;
            let count = apps.len();
            for (index, app) in apps.iter_mut().enumerate() {
                let divider = ui.separator().rect;
                let row = ui.push_id(egui::Id::new(&app.target), |ui| {
                    let size = egui::vec2(ui.available_width(), 40.0);
                    ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let hint = crate::tr!("拖动排序，或按 Alt+↑ / Alt+↓", "Drag to reorder, or press Alt+↑ / Alt+↓");
                        let grip = crate::dabai_settings::reorder_grip(ui, hint);
                        grip.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, ui.is_enabled(),
                            format!("{} · {hint}", app.label)));
                        if let Some(to) = crate::dabai_settings::reorder_keyboard_destination(ui, &grip, index, count, refocus) {
                            reorder = Some((index, to));
                            self.focus_after_reorder = Some(grip.id);
                            ui.ctx().request_repaint();
                        }
                        let primary = egui::PointerButton::Primary;
                        if !escape && (grip.dragged_by(primary) || grip.drag_stopped_by(primary)) {
                            dragged = Some(index);
                        }
                        {
                            let (r,_) = ui.allocate_exact_size(egui::Vec2::splat(26.),egui::Sense::hover());
                            if !self.icons.paint(ui,&app.target,r,26.,true) {
                                crate::visual::glyph(ui,"panels-top-left",r.shrink(3.),ui.visuals().text_color());
                            }
                        }
                        if self.shortcut_fields(ui, app) { remove = Some(index); }
                    });
                }).response.rect;
                let half_gap = (row.top() - divider.center().y).max(0.0);
                if pointer.is_some_and(|p| row.expand2(egui::vec2(0.0, half_gap)).contains(p)) {
                    destination = Some((index, row));
                }
            }
            if dragged.is_some() && down {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                crate::dabai_settings::scroll_dragged_rows(ui, pointer);
            }
            if let (Some(from), Some((to, row))) = (dragged, destination) {
                if from != to {
                    let y = if from < to { row.bottom() } else { row.top() };
                    ui.painter().hline(row.x_range(), y, egui::Stroke::new(2.0, crate::settings_theme::accent(ui.ctx())));
                    if released { reorder = Some((from, to)); }
                }
            }
            if let Some(index) = remove {
                apps.remove(index);
            } else if let Some((from, to)) = reorder.filter(|(from, to)| from != to) {
                let app = apps.remove(from);
                apps.insert(to, app);
            }
        });
    }

    pub(crate) fn add(&mut self, apps:&mut Vec<Shortcut>, paths: Vec<PathBuf>) {
        self.feedback.clear();
        let mut invalid = false;
        let mut duplicate = false;
        for path in paths {
            let supported = path.extension().and_then(|ext|ext.to_str()).is_some_and(|ext|
                ["exe", "lnk", "appref-ms"].iter().any(|kind| ext.eq_ignore_ascii_case(kind)));
            if !path.is_absolute() || !supported {
                invalid = true;
                continue;
            }
            if apps.iter().any(|a|crate::avoidance::same_app(&a.target.to_string_lossy(), &path.to_string_lossy())) {
                duplicate = true;
                continue;
            }
            let label = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            apps.push(Shortcut{ label, target:path });
        }
        if invalid {
            self.feedback = crate::tr!("支持 .exe、.lnk 和 .appref-ms 文件。", "Supported files: .exe, .lnk and .appref-ms.").into();
        } else if duplicate {
            self.feedback = crate::tr!("列表中已有的应用已跳过。", "Apps already in the list were skipped.").into();
        }
    }
}

/// Give a new or unavailable shortcut a recognizable shell glyph while Explorer loads its icon.
fn shortcut_fallback(c:&Card,path:&Path,x:f32,y:f32){
    let name=path.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    let (glyph,alternate)=match name.as_str(){
        "calc.exe"=>('\u{e8ef}',"gauge"),
        "notepad.exe"=>('\u{e70f}',"notebook-pen"),
        "explorer.exe"=>('\u{e8b7}',"folder-input"),
        _=>('\u{e8a5}',"panels-top-left"),
    };
    let font=egui::FontId::new(19.0*c.s,egui::FontFamily::Name("windows-ui-symbols".into()));
    if c.ui.fonts(|fonts|fonts.families().contains(&font.family)&&fonts.has_glyph(&font,glyph)) {
        c.painter.text(c.pos(x,y),egui::Align2::CENTER_CENTER,glyph,font,theme::WHITE);
    }else{
        crate::desk_ui::icon(c,alternate,x-9.,y-9.,18.,theme::WHITE);
    }
}
