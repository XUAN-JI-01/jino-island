use super::*;
use crate::app::{Env, BLUETOOTH_PAGE, CALENDAR_PAGE, FOCUS_PAGE, MAIL_PAGE, MUSIC_PAGE, PAYROLL_PAGE, PERFORMANCE_PAGE, QUOTA_PAGE, SHELF_PAGE, TODO_PAGE, WATER_PAGE, WEATHER_PAGE};
use crate::dabai::Tab;

// Original page IDs are part of the on-disk settings. Desk-only views have separate IDs.
pub(super) const AGENT:usize=20;
pub(super) const MESSAGES:usize=21;
pub(super) const CONTROLS:usize=22;
pub(super) const CLIPBOARD:usize=23;
pub(super) const WIDGETS:[usize;16]=[
    WEATHER_PAGE,TODO_PAGE,FOCUS_PAGE,MUSIC_PAGE,WATER_PAGE,PERFORMANCE_PAGE,SHELF_PAGE,
    QUOTA_PAGE,PAYROLL_PAGE,CALENDAR_PAGE,BLUETOOTH_PAGE,MAIL_PAGE,AGENT,MESSAGES,CONTROLS,CLIPBOARD,
];

pub(super) fn widget_tab(id:usize)->Tab {
    match id { AGENT=>Tab::Agent, MESSAGES=>Tab::Messages, CONTROLS=>Tab::Controls, CLIPBOARD=>Tab::Clipboard, page=>Tab::Page(page) }
}
impl App {
    pub(super) fn widget_enabled(&self,id:usize)->bool {
        match widget_tab(id) {
            Tab::Agent=>self.settings.dabai.agent,
            Tab::Messages=>self.settings.notifications,
            Tab::Controls=>self.settings.dabai.controls_enabled,
            Tab::Clipboard=>self.module_on(SHELF_PAGE) && self.settings.clipboard_history,
            Tab::Page(page)=>self.module_on(page),
            Tab::Home=>false,
        }
    }

    pub(super) fn home_dashboard(&mut self,c:&Card,env:&Env,cmds:&mut Vec<Cmd>) {
        let editing=self.editing_home();
        let view = self.expanded_width();
        let (layout,width) = self.home_canvas(view);
        let left = (419. - view) * 0.5 + 20.;
        let limit=(width-view).max(0.);
        let state=&mut self.dabai.home;
        let area=c.rect(left,34.,view-40.,102.);
        if c.live && limit>0. {
            let (pointer,delta,dt)=c.ui.input(|i|(i.pointer.hover_pos(),i.smooth_scroll_delta,i.stable_dt));
            if let Some(p)=pointer {
                if state.moving.is_some() {
                    let x=c.to_local(p).x-left;
                    let step=dt.min(0.04)*260.;
                    if x<18. {state.scroll-=step;} else if x>view-58. {state.scroll+=step;}
                } else if area.contains(p) {
                    state.scroll-=(delta.x+delta.y)/c.s;
                }
            }
            for (x,d,label) in [(left-17.,-1.,"‹"),(left+view-39.,1.,"›")]{
                if (d<0. && state.scroll>0.) || (d>0. && state.scroll<limit) {
                    c.centered_text(x+8.,85.,label,15.,W::Semibold,theme::GRAY,H::Center);
                    if c.hit(x,54.,16.,64.,("home-pan",d as i32)).clicked(){state.scroll+=d*(view-92.).max(50.);}
                }
            }
        }
        state.scroll=state.scroll.clamp(0.,limit);
        let board=c.clipped(left-0.5,34.,view-39.,102.).shifted(-state.scroll,0.);
        let c=&board;
        let (face_w, face_h) = (layout.clock.x, layout.clock.y);
        let current=0;
        // Keep the active gesture alive across the viewport edge. Fully hidden
        // tiles must not register clipped, inverted hit boxes.
        let active_move=state.moving.as_ref().map(|m|m.id);
        let active_resize=state.resizing.as_ref().map(|r|r.id);
        let visible=|id,x,y,w,h| active_move==Some(id) || active_resize==Some(id)
            || c.painter.clip_rect().intersect(c.rect(x,y,w,h)).is_positive();
        let at=layout.clock_at+egui::vec2(left,37.);
        if layout.clock_page.is_none_or(|page| page==current)
            && visible(tile_layout::CLOCK,at.x,at.y,face_w,face_h) {
            let clock_bounds=egui::Rect::from_min_size(at,layout.clock);
            let clock_hit=c.movable_tile(clock_bounds,("home-widget",tile_layout::CLOCK))
                .on_hover_cursor(egui::CursorIcon::Grab);
            tile_content::boundary(c,clock_bounds,self.tab_color(&Tab::Home),0.);
            let eye_height = face_h - 35.;
            let scale = (eye_height / 104.).min(face_w / 220.).min(0.60);
            let portrait = c.clipped(at.x, at.y, face_w, eye_height)
                .shifted(at.x + face_w / 2. - 209.5, at.y + eye_height / 2. - 89.)
                .scaled(209.5, 89., scale);
            let mut portrait=portrait;
            if editing {portrait.live=false;self.editor_tile(c,tile_layout::CLOCK,clock_bounds,self.tab_color(&Tab::Home));}
            let eyes=self.home_portrait(&portrait, 209.5);
            let clock = env.clock.get(..5).unwrap_or(&env.clock);
            c.centered_text(at.x+face_w/2.,at.y+face_h-25.,clock,18.,W::Semibold,theme::WHITE,H::Center);
            c.centered_text(at.x+face_w/2.,at.y+face_h-10.,&env.date,9.,W::Regular,theme::GRAY,H::Center);
            let drag=if eyes.drag_started() || eyes.dragged() || eyes.drag_stopped() {&eyes} else {&clock_hit};
            self.move_home_tile(c,tile_layout::CLOCK,drag,&layout,left,current,width);
            self.resize_home_tile(c, tile_layout::CLOCK, left, 37., &layout, current);
        }

        for entry in layout.tiles.iter().filter(|tile| tile.page == current) {
            let page = entry.id;
            let (x,y,w,h) = (left+entry.x,37.+entry.y,entry.size.x,entry.size.y);
            if !visible(page,x,y,w,h) {continue;}
            let tab=widget_tab(page);
            let title=self.tab_name(&tab);
            let bounds=egui::Rect::from_min_size(egui::pos2(x,y),entry.size);
            let hit=c.movable_tile(bounds,("home-widget",page)).on_hover_cursor(egui::CursorIcon::Grab);
            hit.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,c.live,title));
            let (over,push)=c.hover_t(&hit);
            let tile=c.scaled(x+w*0.5,y+h*0.5,1.-push*0.018).clipped(x,y,w,h);
            let tint=self.tab_color(&tab);
            tile_content::boundary(&tile,bounds,tint,over);
            let placement=tile_content::Placement::new(page,bounds);
            let content=self.home_readout(page,env);
            let clipped=content.draw(&tile,&placement,title,self.tab_icon(&tab),tint);
            if clipped { hit.clone().on_hover_text(content.description()); }
            if editing {self.editor_tile(c,page,bounds,tint);}else {self.home_tile_controls(&tile,page,placement.actions.x,placement.actions.y,placement.buttons,env,cmds);}
            self.move_home_tile(c,page,&hit,&layout,left,current,width);
            self.resize_home_tile(c, page, left, 37., &layout, current);
            if !editing && hit.clicked(){self.choose_tab(&tab);}
        }
        self.draw_home_alignment(c, left, 37., &layout, current);
        if layout.tiles.is_empty() {
            let board = width - 40.;
            let clock_right = layout.clock_at.x + face_w;
            let (start, end) = if layout.clock_at.x > board - clock_right {
                (0., layout.clock_at.x - 6.)
            } else {
                (clock_right + 6., board)
            };
            if end - start >= 42. {
                let r = c.hit(left + start, 40., end - start, 87., "home-add-widget");
                let label = c.fit(crate::tr!("选择首页板块","Choose Home widgets"), 12., W::Semibold, end - start);
                c.centered_text(left + (start + end) / 2., 83., &label, 12., W::Semibold, theme::GRAY, H::Center);
                if r.clicked() { if let Some(d)=&mut self.dabai.home.edit {d.picker=true;}else{self.start_layout();} }
            }
        }
        self.move_guides(c,left,37.,&layout);
    }

    fn home_tile_controls(&mut self, c:&Card, page:usize, x:f32, y:f32, count:usize, env:&Env, cmds:&mut Vec<Cmd>) {
        use crate::{paint, smtc::Transport};
        let next_task = (page == TODO_PAGE).then(|| self.todos.items.iter().position(|t| t.scheduled_on(&env.today) && !t.done_for(&env.today))).flatten();
        let media = self.media.published;
        for i in 0..count {
            let prev = page == MUSIC_PAGE && count == 3 && i == 0;
            let next = page == MUSIC_PAGE && count > 1 && i == count-1;
            let running = if page == MUSIC_PAGE {self.media.playing} else {self.pomo.running};
            let (label, enabled) = match page {
                MUSIC_PAGE if prev => (crate::tr!("上一曲","Previous track"),media.is_none_or(|p| p.previous || p.window_controls)),
                MUSIC_PAGE if next => (crate::tr!("下一曲","Next track"),media.is_none_or(|p| p.next || p.window_controls)),
                MUSIC_PAGE => (if running {crate::tr!("暂停播放","Pause music")} else {crate::tr!("播放音乐","Play music")},media.is_none_or(|p| p.toggle || p.window_controls)),
                FOCUS_PAGE => (if running {crate::tr!("暂停计时","Pause timer")} else {crate::tr!("开始或继续计时","Start or resume timer")},true),
                WEATHER_PAGE => (crate::tr!("刷新天气","Refresh weather"),self.weather_can_refresh()),
                TODO_PAGE => (crate::tr!("完成下一项待办","Complete next task"),next_task.is_some()),
                WATER_PAGE => (crate::tr!("喝一口","Log a drink"),true),
                SHELF_PAGE => (crate::tr!("添加文件","Add files"),true),
                PERFORMANCE_PAGE => (crate::tr!("打开任务管理器","Open Task Manager"),true),
                CONTROLS => (crate::tr!("切换静音","Toggle mute"),env.volume.is_some()),
                _ => continue,
            };
            let enabled = enabled && (page != MUSIC_PAGE || !self.media.title.is_empty());
            let left = x + i as f32 * 20.;
            let hit = c.hit(left, y, 20., 19., ("home-action", page, i)).on_hover_text(label);
            hit.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,c.live && enabled,label));
            let over = enabled && hit.hovered();
            let cx=left+10.;
            let cy=y+9.5;
            if over { c.fill(left+1.,y,18.,19.,5.,Color32::from_white_alpha(24)); }
            let ink=if enabled {theme::WHITE} else {theme::GRAY.gamma_multiply(0.55)};
            match page {
                MUSIC_PAGE if prev || next => paint::skip(&c.scaled(cx,cy,0.62),cx,cy,if prev {-1.} else {1.},ink),
                MUSIC_PAGE | FOCUS_PAGE => paint::play_pause(c,cx,cy,8.,f32::from(running),ink),
                WEATHER_PAGE => paint::reset(&c.scaled(cx,cy,0.75),cx,cy,0.,ink),
                TODO_PAGE => paint::check(c,cx,cy,8.,1.,1.5,ink),
                PERFORMANCE_PAGE => crate::desk_ui::icon(c,"arrow-up-right",cx-6.,cy-6.,12.,ink),
                CONTROLS => crate::paint::speaker(&c.scaled(cx,cy,0.72),cx,cy,env.volume.is_some_and(|(_,muted)| muted),ink),
                _ => { c.seg((cx-4.,cy),(cx+4.,cy),1.5,ink); c.seg((cx,cy-4.),(cx,cy+4.),1.5,ink); }
            }
            if enabled && hit.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                match page {
                    MUSIC_PAGE => {
                        if prev || next { self.music_restart_at = Some(self.t); self.music_seek_ui = None; }
                        cmds.push(Cmd::Media(if prev {Transport::Prev} else if next {Transport::Next} else {Transport::Toggle}));
                    }
                    CONTROLS => cmds.push(Cmd::ToggleMute),
                    FOCUS_PAGE => self.toggle_focus_timer(),
                    TODO_PAGE => { if let Some(index)=next_task {self.toggle_task(index,&env.today);} }
                    WATER_PAGE => self.drink_water(),
                    WEATHER_PAGE => self.weather_refresh(),
                    SHELF_PAGE => cmds.push(Cmd::AddFiles),
                    PERFORMANCE_PAGE => {
                        if let Some(system) = std::env::var_os("SystemRoot") {cmds.push(Cmd::Open(PathBuf::from(system).join("System32").join("Taskmgr.exe")));}
                    }
                    _ => {}
                }
            }
        }
    }

    pub(super) fn home_widgets_settings(&mut self,ui:&mut egui::Ui) {
        let mut overview=self.overview_mode();
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::tr!("首页布局","Home layout"));
            ui.selectable_value(&mut overview,true,crate::tr!("信息概览","Overview"));
            ui.selectable_value(&mut overview,false,crate::tr!("自由排列","Custom"));
        });
        if overview!=self.overview_mode() {self.switch_home_layout(overview);ui.ctx().request_repaint_of(egui::ViewportId::ROOT);}
        ui.collapsing(crate::tr!("首页板块与排序","Home widgets and order"),|ui|{
            let mut options=self.settings.dabai.home_widgets.clone();
            options.retain(|p|WIDGETS.contains(p)); options.dedup();
            for id in WIDGETS {if !options.contains(&id){options.push(id);}}
            ui.weak(crate::tr!("拖动板块移动位置，拖右下角调整宽高。边缘和中心自动吸附，滚轮横向浏览。","Drag a tile to move it, or its bottom-right corner to resize. Snap to edges or centers. Scroll to pan."));
            let mut changed=false;
            if ui.add_enabled(!self.settings.dabai.home_tile_sizes.is_empty(), egui::Button::new(crate::tr!("恢复默认尺寸","Reset tile sizes"))).clicked() {
                self.settings.dabai.home_tile_sizes.clear();
                changed=true;
            }
            if ui.add_enabled(!self.settings.dabai.home_tile_positions.is_empty(), egui::Button::new(crate::tr!("恢复自动排列","Reset positions"))).clicked() {
                self.settings.dabai.home_tile_positions.clear();
                changed=true;
            }
            for id in options {
                let title=self.tab_name(&widget_tab(id)).to_owned();
                let selected=&mut self.settings.dabai.home_widgets;
                let at=selected.iter().position(|p|*p==id);
                ui.push_id(("home-widget-option",id),|ui|ui.horizontal(|ui|{
                    let mut on=at.is_some();
                    if ui.checkbox(&mut on,title).changed(){
                        selected.retain(|p|*p!=id);
                        if on {selected.push(id);}
                        changed=true;
                    } else if let Some(i)=at {
                        let up = ui.add_enabled(i > 0, egui::Button::new("↑"))
                            .on_hover_text(crate::tr!("上移","Move up")).clicked();
                        let down = ui.add_enabled(i + 1 < selected.len(), egui::Button::new("↓"))
                            .on_hover_text(crate::tr!("下移","Move down")).clicked();
                        if up || down {
                            let next = if up { i - 1 } else { i + 1 };
                            let other = selected[next];
                            let positions = &mut self.settings.dabai.home_tile_positions;
                            let previous = positions.remove(&id);
                            if let Some(pos) = positions.remove(&other) { positions.insert(id, pos); }
                            if let Some(pos) = previous { positions.insert(other, pos); }
                            selected.swap(i, next);
                            changed = true;
                        }
                    }
                }));
            }
            if changed {self.settings.dabai.atmosphere.overview=Some(false); self.dabai.home.scroll=0.;self.settings.save();ui.ctx().request_repaint_of(egui::ViewportId::ROOT);}
        });
    }
}
