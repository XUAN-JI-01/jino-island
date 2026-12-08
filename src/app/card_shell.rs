use super::*;

impl App {
    pub(super) fn card_backplate(&self, c:&Card, reveal:f32) {
        use crate::{capsule_desk::View,dabai::Tab};
        let tab = match self.desk.view {
            View::Home=>Tab::Home, View::Agent=>Tab::Agent, View::Controls=>Tab::Controls,
            View::Messages=>Tab::Messages, View::Original if self.page==SHELF_PAGE && self.shelf_tab==1=>Tab::Clipboard,
            View::Original=>Tab::Page(self.page),
        };
        let color = self.tab_color(&tab);
        let c=c.faded(reveal);
        let width=self.expanded_width();
        let c=c.shifted((PW-width)*0.5,0.);
        let height=self.expanded_height()-6.;
        let glass=self.glassy();
        // The outer material still supplies refraction. Two inset surfaces
        // distinguish navigation from content without stealing pointer events.
        c.fill(4.,2.,width-8.,height,15.,Color32::from_rgba_unmultiplied(66,57,48,if glass {24} else {131}));
        c.stroke(4.,2.,width-8.,height,15.,0.75,Color32::from_rgba_unmultiplied(213,198,174,if glass {33}else{60}));
        c.fill(10.,32.,width-20.,height-36.,12.,Color32::from_rgba_unmultiplied(15,14,14,if glass {20}else{208}));
        // The shoulder and short centre slot belong to the expanded card's seam.
        let mid = width / 2.;
        let edge = Color32::from_rgba_unmultiplied(213,198,174,if glass {42} else {60});
        c.path(&[(20.,32.),(mid-28.,32.),(mid-24.,34.5),(mid-21.,35.),(mid-16.,35.)],0.7,edge);
        c.path(&[(mid+16.,35.),(mid+21.,35.),(mid+24.,34.5),(mid+28.,32.),(width-20.,32.)],0.7,edge);
        c.fill(mid-14.,30.5,28.,5.,2.5,Color32::from_black_alpha(if glass {88} else {210}));
        c.seg((mid-7.,35.5),(mid+7.,35.5),0.65,paint::alpha(color,0.28));
    }

    pub(super) fn shows_hold_open(&self)->bool {
        self.hold_open || (self.page==SHELF_PAGE && self.task_dialog.is_none() && self.calendar.draft.is_none())
    }
    pub(crate) fn header_music_shift(&self)->f32 {
        self.media.is_music().then(||smoothstep(0.,0.65,self.hold_slot)*28.).unwrap_or_default()
    }
    pub(super) fn draw_hold_open(&mut self,c:&Card) {
        // The shelf and clipboard share the same action row. Other pinned pages keep
        // their global unpin control beside Settings.
        let positioned = if self.page == SHELF_PAGE && self.subpage != Some(SHELF_PAGE) {
            c.shifted(16., crate::desk_ui::HEADER + 1.)
        } else { c.clone() };
        let c = &positioned;
        let first=if self.media.is_music(){0.65}else{0.};
        let amount=smoothstep(first,1.,self.hold_slot);
        let Some(chrome)=c.edge_control(354.,5.,25.,26.).filter(|_|amount>0.001) else{return;};
        let chrome=chrome.faded(amount);
        let chrome=if self.shows_hold_open()&&amount>0.8{chrome}else{chrome.ghost()};
        let hint=match self.hold_open{true=>crate::tr!("取消保持展开","Unpin open"),false=>crate::tr!("保持展开","Keep open")};
        let response=chrome.hit(354.,5.,25.,26.,"hold-open").on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(hint);
        if response.clicked(){
            self.hold_open=!self.hold_open;
            (self.hover_lock,self.forced_open_until,self.leave_since)=(false,0.,None);
        }
        let active=c.ui.ctx().animate_bool_with_time(egui::Id::new("hold-open-active"),self.hold_open,0.12);
        let (over,pressed)=chrome.hover_t(&response);
        let fg=paint::mix(paint::mix(theme::GRAY,theme::WHITE,over),Color32::from_rgb(181,244,220),active);
        let bg=paint::mix(Color32::from_white_alpha((over*30.) as u8),Color32::from_rgb(35,77,65),active);
        chrome.circle(367.,18.,10.5,bg);
        paint::hold_pin(&chrome.scaled(367.,18.,1.-0.1*pressed),367.,18.,active,fg);
    }

    pub(super) fn panel_body(&mut self, root:&Card, env:&Env, commands:&mut Vec<Cmd>)->bool {
        use crate::capsule_desk::View;
        self.desk_header(root);
        if self.desk.overflow{self.desk_more(root);return false;}
        let progress = self.desk.view_entered.map_or(1., |start| ((self.t-start)/0.16).clamp(0.,1.) as f32);
        let entering = progress < 1. && crate::bar_layout::animations_enabled() && root.ui.style().animation_time > 0.;
        let body = if entering {
            let remaining = (1.-progress).powi(2);
            root.shifted(0.,4.*remaining).faded(1.-0.55*remaining)
        } else {
            self.desk.view_entered = None;
            root.clone()
        };
        let root = &body;
        match self.desk.view {
            View::Agent=>self.draw_agent(root),
            View::Messages=>self.draw_messages(root,commands),
            View::Home=>self.draw_home(root,env,commands),
            View::Controls=>self.draw_controls(root,env,commands),
            View::Original=>{
                self.settings_gear(root);
                let page=root.shifted(0.,crate::desk_ui::HEADER);
                let moving=if self.subpage==Some(self.page){
                    self.subpage_header(&page);
                    self.page_settings(&page);
                    false
                }else{self.pan_between_pages(&page,env,commands)};
                self.nav(&page);
                if self.subpage!=Some(self.page)&&self.page==MUSIC_PAGE&&page.live{self.draw_music_volume(&page,commands);}
                return moving || entering;
            }
        }
        entering
    }

    fn settings_gear(&mut self,c:&Card) {
        let chrome=if self.side(){c.edge_control(380.,4.,28.,28.)}else{Some(c.clone())};
        let Some(c)=chrome else{return;};
        let button=c.hit(380.,4.,28.,28.,"page-settings").on_hover_text(crate::tr!("打开{}设置窗口","Open {} settings";self.navigation_page_name(self.page)));
        let (hover,push)=c.hover_t(&button);
        let scale=1.-0.10*push;
        let ink=paint::mix(theme::GRAY,theme::WHITE,hover);
        crate::desk_ui::icon(&c.scaled(394.,18.,scale),"settings",386.5,10.5,15.,ink);
        if button.clicked(){self.open_page_settings(self.page);}
    }

    fn subpage_header(&mut self,c:&Card) {
        c.text(15.,25.,"‹",19.,W::Bold,theme::WHITE,H::Left);
        match (self.page,self.health_time) {
            (WATER_PAGE,false)=>{self.health_tabs(c,31.,self.sit_view_t.pos.clamp(0.,1.));}
            (WATER_PAGE,true)=>{c.text(31.,25.,crate::tr!("提醒时段","Reminder hours"),size::TITLE,W::Bold,theme::WHITE,H::Left);}
            _=>{c.text(37.,25.,crate::tr!("专注设置","Focus settings"),size::TITLE,W::Bold,theme::WHITE,H::Left);}
        }
        if c.hit(9.,7.,28.,23.,"subpage-back").clicked() {
            if self.page==WATER_PAGE && self.health_time {self.health_time=false;} else {self.subpage.take();self.settings_editing=false;}
        }
    }

    fn pan_between_pages(&mut self,c:&Card,env:&Env,cmds:&mut Vec<Cmd>)->bool {
        let age=self.page_e();
        if age>=PAGE_TURN_DURATION||self.page_from==self.page {
            self.page_title(self.page,c);
            self.render_page(self.page,c,c,env,cmds);
            return false;
        }
        if self.effective_skin() == crate::model::Skin::Liquid {
            // A glass card is a single live surface. Keep the header anchored
            // and draw only the incoming page, at full ink opacity, while it slides.
            let incoming = if age < 0.12 { c.ghost() } else { c.clone() };
            let body = incoming.shifted(self.page_slide_offset(age).round(), 0.);
            self.page_title(self.page, &incoming);
            self.render_page(self.page, &body, &incoming, env, cmds);
            return true;
        }
        let old_body=Self::page_slide_alpha(self.page_from_elapsed)*(1.-smoothstep(0.,0.16,age));
        if self.module_on(self.page_from)&&old_body>0. {
            let last=c.ghost();
            let typography=last.faded(Self::page_header_alpha(self.page_from_elapsed)*(1.-smoothstep(0.,0.10,age)));
            let body=last.faded(old_body).shifted(self.page_from_offset,0.);
            self.page_title(self.page_from,&typography);
            self.render_page(self.page_from,&body,&typography,env,&mut Vec::new());
        }
        let incoming=if age<0.12{c.ghost()}else{c.clone()};
        let typography=incoming.faded(Self::page_header_alpha(age));
        let body=incoming.faded(Self::page_slide_alpha(age)).shifted(self.page_slide_offset(age),0.);
        self.page_title(self.page,&typography);
        self.render_page(self.page,&body,&typography,env,cmds);
        true
    }

    pub(super) fn nav(&mut self,c:&Card) {
        if self.navigation_pages().nth(1).is_none() || self.page_shortcuts_enabled()&&self.settings.hide_page_arrows {return;}
        let y=match self.dock(){
            model::Dock::Top=>68.,
            model::Dock::Bottom=>c.to_local(c.painter.clip_rect().center_bottom()).y-(PH-68.),
            _=>68.+(self.page_height.pos-PH)/2.,
        };
        let d=NAV_ARROW_HIT_RADIUS;
        for right in [false,true] {
            let (x,sign,id)=if right{(PW-NAV_ARROW_X,1.,"nav-r")}else{(NAV_ARROW_X,-1.,"nav-l")};
            let Some(chrome)=(if self.side(){c.edge_control(x-d,y-d,d*2.,d*2.)}else{Some(c.clone())}) else{continue;};
            let action=chrome.hit(x-d,y-d,d*2.,d*2.,id);
            let (over,push)=chrome.hover_t(&action);
            let glass=self.glassy();
            let ready=self.glass_controls_ready();
            #[cfg(all(windows,feature="sdk-material"))]
            if ready||!glass {
                use crate::material::ControlRole::{NavL,NavR};
                chrome.material_circle_with_role(&action,x,y,if glass{12.}else{9.*(1.-0.08*push)},if right{NavR}else{NavL});
            }
            match glass {
                true=>paint::chevron_glass(&chrome,x,y,sign,over,self.glass_control_scale(&action,push),ready),
                false=>paint::chevron(&chrome,x,y,sign,over,push),
            }
            if action.clicked(){self.navigate_page(right);}
        }
    }
}
