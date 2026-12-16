use super::*;

/// Final positions on the expanded header. Layout and hit testing use the same reserved lane.
struct ClockLane { left:f32, right:f32, start:f32, date:f32, clock:f32, size:f32, clock_width:f32 }
impl ClockLane {
    fn measure(card:&Card,center:f32,shift:f32,clock:&str,date:&str,has_power:bool)->Self {
        let (left,right)=(155_f32,300.-shift);
        let space=if has_power{24.}else{0.};
        let prefix=card.text_w(date,size::DATE,W::Regular)+8.;
        let clock_width=paint::clock_width(card,clock,size::CLOCK);
        let width=space+prefix+clock_width;
        let target=((right-left)/width).min(1.);
        let occupied=width*target;
        let x=(center-occupied/2.+if has_power{6.}else{0.}).min(right-occupied).max(left);
        let ctx=card.ui.ctx();
        let size=ctx.animate_value_with_time(egui::Id::new("header-clock-fit"),target,0.18);
        let start=ctx.animate_value_with_time(egui::Id::new("header-clock-x"),x,0.18);
        let date=start+space*size;
        Self{start,date,clock:date+prefix*size,size,clock_width,left,right}
    }
}

impl App {
    pub(super) fn shared_header(&mut self,base:&Card,cx:f32,p:f32,reveal:f32,env:&Env,day:Option<&ResidentDay>) {
        let center=cx-base.origin.x;
        let card=base.scaled(center,BAR_H/2.,lerp(self.resident_fit(),1.,p));
        let layout=self.resident.current();
        let lyric=self.paint_row_lyrics(&card,&layout,center,p);
        let m=anim::ease_in_out(smoothstep(0.,0.85,p));
        let clock=self.settings.clock_text(&env.clock);
        let power=self.settings.show_battery&&env.battery.is_some();
        let lane=ClockLane::measure(&card,center,self.header_music_shift(),&clock,&env.date,power);
        if p<0.02 && self.effective_minimal()&&self.notification_bell().is_none(){return;}
        let compact=1.-smoothstep(0.,0.22,p);
        let clearance=if day.is_some(){layout.date_group_clearance()}else{layout.clearance(bar::CLOCK)};
        let origin=layout.x[bar::CLOCK].map_or(lane.clock,|offset|{
            let width=if day.is_some(){layout.widths[bar::CLOCK]}else{paint::resident_clock_width(card.ui.ctx(),&clock)};
            center+offset-width*0.5
        });
        let x=lerp(origin,lane.clock,m);
        let focus_title=matches!(self.page,FOCUS_PAGE|SHELF_PAGE) && self.subpage.is_none() && self.desk.view==crate::capsule_desk::View::Original;
        let title_t=card.ui.ctx().animate_bool_with_time(egui::Id::new("focus-heading"),focus_title,0.10);
        let clock_card=card.faded(1.-m*title_t);
        if power{
            let old=center+layout.x[bar::BATTERY].unwrap_or_default();
            let dest=lane.start+8.5*lane.size;
            paint::battery(&clock_card.faded(lerp(layout.clearance(bar::BATTERY),1.,m)), lerp(old,dest,m),lerp(15.,18.6,m),
                env.battery,env.charging,lerp(1.,0.8*lane.size,m));
        }
        let resident_alpha=clearance*(1.-smoothstep(0.25,0.6,m));
        let head_alpha=smoothstep(0.35,0.75,m);
        if self.settings.show_clock&&resident_alpha>0. {
            paint::resident_clock(&card.faded(resident_alpha),x,lerp(paint::RESIDENT_CENTER_Y,17.,m),&clock);
        }
        if head_alpha>0.{paint::clock(&clock_card.faded(head_alpha),x,lerp(20.5,22.5,m),&clock,size::CLOCK*lane.size);}
        if reveal>0. {
            clock_card.faded(reveal).text(lane.date+10.*(1.-reveal),22.5,&env.date,size::DATE*lane.size,W::Regular,Color32::from_rgb(210,210,214),H::Left);
        }
        if self.open && p>0.98 && reveal>0.95 && !self.is_editing() && !self.drag_hot {
            if let Some(screen)=env.screen {self.draw_position_handle(&card,center,&lane,screen);}
        }
        self.header_wave(&card,&layout,center,m,p,reveal,lyric);
        if let Some(date)=day.filter(|_|compact*clearance>0.004) {
            date.draw_after_clock(&card.faded(compact*clearance),origin,self.settings.show_clock.then_some(clock.as_str()));
        }
        if !self.compact_notices()&&p<0.1{
            if let Some((at,offset))=self.notification_bell().zip(layout.x[bar::BELL]){
                let x=center+offset;
                paint::bell(&card.scaled(x,14.,1.2),x,14.,theme::WHITE,paint::bell_swing(self.t-at));
                card.circle(x+4.,9.5,2.,Color32::from_rgb(255,72,72));
                if self.module_on(MAIL_PAGE)&&card.hit(x-14.,3.,28.,25.,"bell-mail").clicked(){self.show_page(MAIL_PAGE);}
            }
        }
        if compact>0.004 {
            let pill=card.faded(compact);
            self.paint_resident_items(if compact>=0.8{pill}else{pill.ghost()},&layout,center);
            if let Some(x)=layout.x[bar::FOCUS].filter(|_|self.pomo.running){
                crate::focus_bar::draw(&card.faded(compact),center+x,15.,self.t,&self.pomo,self.phase_secs(self.pomo.phase),false);
            }
        }
    }

    fn paint_row_lyrics(&mut self,card:&Card,layout:&Layout,center:f32,p:f32)->f32 {
        if !self.island_lyrics_active()||self.dabai.peek.is_some()||self.notice.is_some()&&!self.compact_notices(){return 0.;}
        let opacity=1.-smoothstep(0.,0.32,p);
        let Some((a,b))=layout.music_span().filter(|_|opacity>0.003) else{return opacity;};
        let (left,width)=(center+a,b-a);
        let lyric=card.clipped(left,0.,width,BAR_H).faded(opacity);
        let y=BAR_H/2.;
        let leading=lyric_leading(layout);
        if leading>0. {
            let face_rect=crate::dabai_face::capsule_rect(&lyric,left+23.5);
            self.pet.draw_listening(&lyric,face_rect,self.t);
        }
        let end=center+b;
        // Reflect the current track inside its own slot. Never paint across
        // the eyes or adjacent residents when the user changes the order.
        if width>leading+LYRIC_TRAILING+48. && !self.new_year(){
            let start=left+leading;
            let room=width-leading;
            lyric.fill(start,3.5,room,BAR_H-7.,(BAR_H-7.)*0.5,paint::alpha(crate::visual::SIGNAL,0.095));
        }
        if width>leading+LYRIC_TRAILING{
            self.resident_lyric_line(lyric.ui.ctx()).paint(&lyric,left+leading+4.,end-LYRIC_TRAILING-4.,BAR_H,
                bar::animations_enabled()&&lyric.ui.style().animation_time>0.);
        }
        paint::playback_bars(&lyric,end-12.5,y,self.t,self.media.playing,if self.new_year(){theme::WHITE}else{crate::visual::SIGNAL});
        if !self.open && opacity>0.85 {
            let hit=lyric.hit(left,0.,width,BAR_H,"resident-music-open")
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(crate::tr!("打开音乐卡片","Open music card"));
            if lyric.capsule_activated(&hit){self.show_page(MUSIC_PAGE);}
        }
        opacity
    }

    fn header_wave(&mut self,c:&Card,row:&Layout,center:f32,m:f32,p:f32,reveal:f32,lyrics:f32) {
        if !self.media.is_music() || p<=0.1&&row.x[bar::MUSIC].is_none(){return;}
        let from=center+row.x[bar::MUSIC].unwrap_or_default()+row.widths[bar::MUSIC]/2.-7.;
        let x=lerp(from,367.-self.header_music_shift(),m);
        let y=lerp(15.,18.,m);
        if lyrics<0.997 {paint::playback_bars(&c.faded(1.-lyrics),x,y,self.t,self.media.playing,if self.new_year(){theme::WHITE}else{crate::visual::SIGNAL});}
        if self.open&&reveal>0.6 || !self.open && p<0.05 && lyrics<0.003 {
            let action=c.hit(x-13.,y-14.,26.,28.,if self.open {"header-music"} else {"resident-music-open"})
                .on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(crate::tr!("返回音乐播放页","Back to Music"));
            if c.capsule_activated(&action){self.show_page(MUSIC_PAGE);}
        }
    }

    fn draw_position_handle(&mut self,c:&Card,center:f32,lane:&ClockLane,screen:Rect) {
        let a=(lane.date-12.).max(lane.left).max(140.);
        let b=(lane.clock+lane.clock_width*lane.size+12.).min(lane.right).min(303.);
        if b<=a{return;}
        let response=c.hit_drag(a,4.,b-a,26.,"island-position").on_hover_text(crate::tr!("按住拖动位置","Drag to move"));
        let (_,press)=c.hover_t(&response);
        let now=self.t;
        let age=if response.hovered(){(now-*self.grip_hover_since.get_or_insert(now)) as f32}else{self.grip_hover_since.take();0.};
        if response.hovered()&&age<1.2 || response.is_pointer_button_down_on(){c.ui.ctx().request_repaint();}
        let ease=|key:&str,start:f32,end:f32|c.ui.ctx().animate_value_with_time(response.id.with(key),smoothstep(start,end,age),0.12).max(press);
        let mark=ease("grip",0.30,0.65).max(0.40);
        let fill=ease("grip-fill",0.50,1.);
        if fill>0.003 {c.fill(a-6.,5.,b-a+12.,26.,13.,Color32::from_white_alpha((fill*7.+press*12.) as u8));}
        let width=lerp(14.,22.,press)*lerp(0.5,1.,mark);
        c.fill(center-width/2.,7.5,width,2.6,2.6,Color32::from_white_alpha(((mark+press)*60.) as u8));
        let held=response.is_pointer_button_down_on()&&c.ui.input(|i|i.pointer.primary_down()&&i.pointer.press_start_time().is_some_and(|t|i.time-t>=LIFT_HOLD));
        if held||response.drag_started_by(egui::PointerButton::Primary) {
            if let Some(first)=c.ui.input(|i|i.pointer.press_origin()){self.start_position_drag(first,screen);}
        }
    }

    fn paint_resident_items(&mut self,c:Card,row:&Layout,center:f32) {
        self.draw_quota_bar(&c,center,row);
        if let Some((x,title))=row.x[bar::AGENT_TITLE].zip(self.resident_session_title()){
            let width=row.widths[bar::AGENT_TITLE];
            let left=center+x-width/2.;
            crate::desk_ui::icon(&c,"bot",left,8.,14.,self.tab_color(&crate::dabai::Tab::Agent));
            let label=c.fit(title,11.,W::Semibold,width-18.);
            c.text(left+18.,19.,&label,11.,W::Semibold,theme::WHITE,H::Left);
        }
        if let Some(x)=row.x[bar::PAYROLL]{self.payroll_bar(&c,center+x,row.widths[bar::PAYROLL]);}
        if let Some(x)=row.x[bar::PERFORMANCE]{self.performance_bar(&c,center+x);}
        self.draw_wireless_bar(&c,center,row);
        if let Some(x)=row.x[bar::WEATHER]{self.draw_pill_weather(&c,center+x,row);}
    }
}
