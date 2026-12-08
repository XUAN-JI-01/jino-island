use super::*;
use crate::app::{Env, FOCUS_PAGE, MUSIC_PAGE, PERFORMANCE_PAGE, SHELF_PAGE, TODO_PAGE, WATER_PAGE, WEATHER_PAGE};
use crate::dabai::Tab;

pub(super) const WIDGETS:[usize;7]=[WEATHER_PAGE,TODO_PAGE,FOCUS_PAGE,MUSIC_PAGE,WATER_PAGE,PERFORMANCE_PAGE,SHELF_PAGE];
impl App {
    fn home_readout(&self,page:usize)->String {
        match page {
            WEATHER_PAGE => self.weather.snapshot.as_ref().map_or_else(||crate::tr!("等待天气更新","Awaiting weather").into(),
                |r|format!("{:.0}°  {} · {}",r.temp,r.description(),r.place)),
            TODO_PAGE => {
                let mut due=self.todos.items.iter().filter(|t|t.scheduled_on(&self.today) && !t.done_for(&self.today));
                due.next().map_or_else(||crate::tr!("今天的待办已清空","All caught up").into(),|item| {
                    let n=1+due.count(); format!("{n} · {}",item.text)
                })
            }
            FOCUS_PAGE => {
                let seconds=self.pomo.remaining.ceil().max(0.) as u32;
                let stage=if self.pomo.running {crate::tr!("计时中","Running")} else {crate::tr!("待开始","Ready")};
                format!("{:02}:{:02}  {stage}",seconds/60,seconds%60)
            }
            MUSIC_PAGE => if self.media.title.trim().is_empty(){crate::tr!("暂无歌曲","No track").into()}else{self.media.title.clone()},
            WATER_PAGE => format!("{:.0}% · {} ml", self.water.percent(),self.water.drunk_ml),
            PERFORMANCE_PAGE => self.performance.latest.cpu.map_or_else(||crate::tr!("等待读数","Awaiting sample").into(),|v|format!("CPU  {v:.0}%")),
            SHELF_PAGE => crate::tr!("{} 个文件","{} files";self.shelf.items.len()),
            _=>String::new()
        }
    }

    pub(super) fn home_dashboard(&mut self,c:&Card,env:&Env) {
        let width = self.expanded_width();
        let layout = self.home_tile_layout(width);
        let left = (419. - width) * 0.5 + 20.;
        let (face_w, face_h) = (layout.clock.x, layout.clock.y);
        let page_count = layout.pages;
        let current = self.dabai.home.resizing.and_then(|(id, _)| {
            layout.tiles.iter().find(|tile| tile.id == id).map(|tile| tile.page)
        }).unwrap_or(self.dabai.home.widgets_page).min(page_count - 1);
        self.dabai.home.widgets_page = current;
        c.section([left,37.,face_w,face_h],self.tab_color(&Tab::Home),true);
        let eye_height = face_h - 35.;
        let scale = (eye_height / 104.).min(face_w / 220.).min(0.60);
        let portrait = c.clipped(left, 37., face_w, eye_height)
            .shifted(left + face_w / 2. - 209.5, 37. + eye_height / 2. - 89.)
            .scaled(209.5, 89., scale);
        self.home_portrait(&portrait, 209.5);
        let clock = env.clock.get(..5).unwrap_or(&env.clock);
        c.centered_text(left+face_w/2.,37.+face_h-25.,clock,18.,W::Semibold,theme::WHITE,H::Center);
        c.centered_text(left+face_w/2.,37.+face_h-10.,&env.date,9.,W::Regular,theme::GRAY,H::Center);
        self.resize_home_tile(c, tile_layout::CLOCK, left, 37., layout.clock);

        for entry in layout.tiles.iter().filter(|tile| tile.page == current) {
            let page = entry.id;
            let (x,y,w,h) = (left+entry.x,37.+entry.y,entry.size.x,entry.size.y);
            let tab=Tab::Page(page);
            let title=self.tab_name(&tab);
            let value=self.home_readout(page);
            let hit=c.hit(x,y,w,h,("home-widget",page)).on_hover_cursor(egui::CursorIcon::PointingHand);
            hit.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,c.live,title));
            let (over,push)=c.hover_t(&hit);
            let tile=c.scaled(x+w*0.5,y+h*0.5,1.-push*0.025);
            tile.section([x,y,w,h],self.tab_color(&tab),over>0.4);
            if over>0.001 {tile.fill(x,y,w,h,10.,crate::paint::alpha(self.tab_color(&tab),over*0.085));}
            let top=y+(h-32.)*0.5;
            crate::desk_ui::icon(&tile,self.tab_icon(&tab),x+10.,top+1.,13.,self.tab_color(&tab));
            tile.text(x+29.,top+12.,title,10.,W::Regular,theme::GRAY,H::Left);
            let fitted=tile.fit(&value,12.,W::Semibold,w-18.);
            tile.text(x+9.,top+29.,&fitted,12.,W::Semibold,theme::WHITE,H::Left);
            if h >= 43. {
                let fraction = match page {
                    WATER_PAGE => Some(self.water.percent() as f32 / 100.),
                    MUSIC_PAGE if self.media.has_timeline() && self.media.duration > 0. => Some((self.media.position / self.media.duration) as f32),
                    TODO_PAGE => { let (done,total) = self.todos.progress(&env.today); (total > 0).then(|| done as f32 / total as f32) }
                    PERFORMANCE_PAGE => self.performance.latest.cpu.map(|cpu| cpu as f32 / 100.),
                    _ => None,
                };
                if let Some(fraction) = fraction {
                    let width = w - 27.;
                    tile.fill(x+9., y+h-5., width, 2., 1., theme::TRACK);
                    if fraction > 0. { tile.fill(x+9., y+h-5., width*fraction.min(1.), 2., 1., self.tab_color(&tab)); }
                }
            }
            if fitted!=value {hit.clone().on_hover_text(&value);}
            self.resize_home_tile(c, page, x, y, entry.size);
            if hit.clicked(){self.choose_tab(&tab);}
        }
        if layout.tiles.is_empty() {
            let r=c.hit(left+face_w+7.,40.,width-face_w-47.,87.,"home-add-widget");
            c.centered_text(left+face_w+7.+(width-face_w-47.)/2.,83.,crate::tr!("选择首页板块","Choose Home widgets"),12.,W::Semibold,theme::GRAY,H::Center);
            if r.clicked(){self.open_home_shortcut_settings();}
        }
        if page_count>1 {
            let pager=c.hit(335.,132.,63.,16.,"home-widget-next");
            c.text(390.,144.,&format!("{} / {}  ›",current+1,page_count),10.,W::Regular,theme::GRAY,H::Right);
            if pager.clicked(){self.dabai.home.widgets_page=(current+1)%page_count;}
        }
    }

    pub(super) fn home_widgets_settings(&mut self,ui:&mut egui::Ui) {
        ui.collapsing(crate::tr!("首页板块与排序","Home widgets and order"),|ui|{
            let mut options=self.settings.dabai.home_widgets.clone();
            options.retain(|p|WIDGETS.contains(p)); options.dedup();
            for id in WIDGETS {if !options.contains(&id){options.push(id);}}
            ui.weak(crate::tr!("在首页拖动卡片右下角调整宽高。","Drag the bottom-right corner of a Home tile to resize it."));
            let mut changed=false;
            if ui.add_enabled(!self.settings.dabai.home_tile_sizes.is_empty(), egui::Button::new(crate::tr!("恢复默认尺寸","Reset tile sizes"))).clicked() {
                self.settings.dabai.home_tile_sizes.clear();
                changed=true;
            }
            for id in options {
                let title=self.tab_name(&Tab::Page(id)).to_owned();
                let selected=&mut self.settings.dabai.home_widgets;
                let at=selected.iter().position(|p|*p==id);
                ui.push_id(("home-widget-option",id),|ui|ui.horizontal(|ui|{
                    let mut on=at.is_some();
                    if ui.checkbox(&mut on,title).changed(){
                        selected.retain(|p|*p!=id);
                        if on {selected.push(id);}
                        changed=true;
                    } else if let Some(i)=at {
                        if ui.add_enabled(i>0,egui::Button::new("↑")).on_hover_text(crate::tr!("上移","Move up")).clicked(){selected.swap(i,i-1);changed=true;}
                        if ui.add_enabled(i+1<selected.len(),egui::Button::new("↓")).on_hover_text(crate::tr!("下移","Move down")).clicked(){selected.swap(i,i+1);changed=true;}
                    }
                }));
            }
            if changed {self.dabai.home.widgets_page=0;self.settings.save();ui.ctx().request_repaint_of(egui::ViewportId::ROOT);}
        });
    }
}
