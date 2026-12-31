use super::*;
use crate::extras::AlertSource;

impl App {
    pub(super) fn detail_card(&mut self, ui:&egui::Ui, painter:&egui::Painter, bounds:Rect, trigger:Option<Rect>, shadow:f32, rim:bool, commands:&mut Vec<Cmd>) -> (usize,usize) {
        let ctx=ui.ctx();
        let snapshot=||crate::skin_paint::shape_count(ctx,painter.layer_id());
        let start=snapshot();
        let Some(alert)=self.hud_notice.clone() else{return (start,start);};
        let radius=match alert.meeting {Some(_)=>14.,None=>10.};
        shape::shadow(painter,bounds,0.,0.,radius,shadow*0.5);
        let border=if rim{egui::Stroke::new(1.,self.glass_rim())}else{egui::Stroke::NONE};
        // Fill and optional inside stroke form a single protected surface.
        painter.rect(bounds,radius,self.island_overlay_fill(),border,egui::StrokeKind::Inside);
        let end=snapshot();
        let content=Card::new(ui,bounds.min,ui.max_rect().intersect(bounds));
        self.draw_notice(&content,bounds,&alert,commands);
        let pressed=ctx.input(|i|i.pointer.any_pressed().then(||i.pointer.interact_pos()).flatten());
        if pressed.is_some_and(|p|!bounds.contains(p)&&trigger.is_none_or(|toggle|!toggle.contains(p))){
            self.notice_details=false;
        }
        (start,end)
    }

    /// Turn protected paint spans into recolorable gaps in-place. Touching and overlapping
    /// spans are unioned while scanning; spans outside the current contents are clipped.
    pub(super) fn theme_ranges(mut protected:Vec<(usize,usize)>, from:usize, end:usize)->Vec<(usize,usize)> {
        protected.sort_unstable();
        let mut cursor=from;
        let mut count=0;
        for i in 0..protected.len(){
            let (lo,hi)=protected[i];
            let boundary=lo.min(end);
            if cursor<boundary{protected[count]=(cursor,boundary);count+=1;}
            cursor=cursor.max(hi).min(end);
            if cursor==end{break;}
        }
        protected.truncate(count);
        if cursor<end{protected.push((cursor,end));}
        protected
    }

    pub(super) fn over_attached_item(&self,p:Option<Pos2>,hit:Rect,badge:Option<Rect>,notice:Option<Rect>)->bool {
        let Some(p)=p else{return false;};
        if self.indicator_hover_areas.iter().flatten().any(|a|a.contains(p)) || self.notice_details_rect(notice).is_some_and(|a|a.contains(p)){return true;}
        [badge,notice].into_iter().flatten().any(|mut target|{
            if self.open {
                target.extend_with_x(hit.x_range().clamp(target.center().x));
                if !self.side(){target.extend_with_y(hit.top());}
            }
            target.contains(p)
        })
    }
    pub(super) fn notify_header(&mut self,base:&Card,panel:Rect,pc:f32,minimal:bool,env:&Env,day:Option<&ResidentDay>,cmds:&mut Vec<Cmd>)->(Option<Rect>,bool,bool) {
        let compact=self.compact_notices();
        if self.download_banner() { return (None,false,false); }
        let banner=!self.open&&!compact&&self.notice.is_some();
        let old=self.hud_notice.as_ref();
        let restoring=!self.open&&self.notice.is_none()&&self.island_lyrics_active()&&old.is_some_and(|a|a.meeting.is_some()||a.source!=AlertSource::Internal);
        let paint_header=!minimal||pc>0.;
        if !self.open&&self.dabai.peek.is_some(){
            // The shell is still springing open. Keep the actions and their hit
            // targets on the same centered surface even when the width overshoots.
            let (w, h) = crate::desk_ui::MESSAGE_BANNER;
            let s = (panel.width() / w).min(panel.height() / h).min(1.);
            if s >= 0.48 {
                let origin = panel.center() - egui::vec2(w, h) * (s * 0.5);
                self.draw_message_peek(&Card { origin, s, ..base.clone() }, cmds);
            }
            return (Some(panel),banner,restoring);
        }
        let fading=!compact&&!self.open&&old.is_some_and(|a|a.is_hud())&&(banner||self.hud_alpha>0.003);
        let mut visible=None;
        if fading{
            let target=self.notice_size(old.unwrap()).0+self.pet_space();
            let base_width=self.resident.target.width;
            let length=target-base_width;
            let amount=if length.abs()<1.{f32::from(banner)}else{((self.w.pos-base_width)/length).clamp(0.,1.)};
            let ((from,to),header_end)=if banner{((0.45,0.85),0.40)}else{((0.20,0.60),0.25)};
            let opacity=self.hud_alpha*smoothstep(from,to,amount);
            if paint_header{self.resident_header(&base.faded(1.-smoothstep(0.05,header_end,amount)),panel,panel.center().x,pc,self.reveal,env,day);}
            if let Some(a)=self.hud_notice.clone(){
                let clip=panel.intersect(base.ui.max_rect());
                let draw=Card::new(base.ui,panel.min+egui::vec2(self.pet_space(),if self.notice_size(&a).1==BAR_H{(self.capsule_height()-BAR_H)*0.5}else{0.}),clip).faded(opacity);
                let live=banner&&opacity>=0.85;
                if live&&a.title=="系统音量"{visible=Some(clip);}
                self.draw_notice(&if live{draw}else{draw.ghost()},panel,&a,cmds);
            }
        }else if banner {
            if let Some(a)=self.notice.clone(){
                let clip=panel.intersect(base.ui.max_rect());
                visible=Some(clip);
                let card=Card::new(base.ui,panel.min+egui::vec2(self.pet_space(),if self.notice_size(&a).1==BAR_H{(self.capsule_height()-BAR_H)*0.5}else{0.}),clip);
                if a.slim_reminder() {
                    self.draw_slim_reminder(&card,&a);
                } else {
                    self.draw_notice(&card,panel,&a,cmds);
                }
            }
        }else if paint_header {
            self.resident_header(base,panel,panel.center().x,if restoring{0.}else{pc},self.reveal,env,day);
        }
        (visible,banner,restoring)
    }
    pub(super) fn badge_action(&mut self,ui:&egui::Ui,bounds:Rect)->Option<Rect> {
        let card=Card::new(ui,bounds.min,bounds.intersect(ui.max_rect()));
        if let Some(a)=self.hud_notice.as_ref() {
            let opacity=self.hud_alpha*smoothstep(0.45,0.95,self.notice_width.pos/44.);
            let live=self.notice.is_some()&&opacity>=0.85;
            let draw=card.faded(opacity);
            let draw=if live{draw}else{draw.ghost()};
            if a.source==AlertSource::Internal {crate::extras::notice_badge(&draw,18.,15.,a,self.t-a.at<0.55);}
            else{
                paint::bell(&draw.scaled(18.,15.,0.85),18.,15.,theme::WHITE,paint::bell_swing(self.t-a.at));
                draw.circle(22.,10.5,2.,Color32::from_rgb(255,72,72));
            }
            let action=draw.hit(0.,0.,36.,BAR_H,"notice-badge");
            let action=crate::quota_ui::bar_tooltip(action,format!("{}\n{}",a.display_title(),a.display_body()));
            if action.clicked(){
                if let Some(kind)=a.health(){self.confirm_health_reminder(kind);}else{self.notice_details=!self.notice_details;}
            }
            live.then_some(action.interact_rect)
        } else {
            let at=self.notification_bell()?;
            paint::bell(&card.scaled(20.,14.,1.2),20.,14.,theme::WHITE,paint::bell_swing(self.t-at));
            card.circle(24.,9.5,2.,Color32::from_rgb(255,72,72));
            if !self.module_on(MAIL_PAGE){return None;}
            let button=card.hit(6.,0.,28.,30.,"bell-mail");
            if button.clicked(){self.show_page(MAIL_PAGE);}
            Some(button.interact_rect)
        }
    }
    pub(super) fn expanded_reminders(&mut self,ui:&egui::Ui,r:Rect,outside:bool,env:&Env,cmds:&mut Vec<Cmd>) {
        let c=Card::new(ui,r.min,ui.max_rect().intersect(r));
        if outside{
            self.draw_unread_capsule(ui.ctx(),&c.scaled(0.,0.,self.messenger_appear()),r,env.cursor,cmds);
        }else{
            let k=self.messenger_stack_appear();
            self.draw_unread_stack(&c.scaled(0.,0.,k).faded(k),!self.side()||self.notice.is_some(),cmds);
        }
    }
    pub(super) fn painted_region(&self,win:Rect,panel:Rect,top:f32,cx:f32,p:f32)->Rect {
        let expanded=self.open||p>0.02;
        let (w,h)=self.base_size();
        let page_h=self.expanded_height().max(self.h.pos)*1.08;
        if self.side() {
            let (size,gap)=if expanded{(Vec2::new(PW+20.,page_h+FLARE*2.+24.),20.)}
                else{(Vec2::new(w*SWELL.1+14.,h*SWELL.0+FLARE+16.),12.)};
            let mut r=self.island_rect(win,size.x,size.y).union(panel.expand(gap));
            if self.dock()==model::Dock::Left{r.min.x=win.left();}else{r.max.x=win.right();}
            return r;
        }
        let size=if expanded{Vec2::new(PW.max(self.w.pos)+FLARE*2.+56.,page_h+16.)}
            else{Vec2::new(w*SWELL.0+24.,h*SWELL.1+12.)};
        Rect::from_min_size(egui::pos2(cx-size.x/2.,top),size)
    }
    pub(super) fn shared_bubble(&self,panel:Rect,badge:Option<Rect>,notice:Option<Rect>)->(Option<Rect>,Option<Rect>,Rect){
        let outside=badge.filter(|_|self.messenger_appear()>0.02);
        let notice=notice.map(|mut r|{r.min.x-=36.;r});
        let connected=badge.filter(|_|outside.is_none());
        let body=connected.into_iter().chain(notice).fold(panel,Rect::union);
        (outside,notice,body)
    }
    pub(super) fn redraw_schedule(&self,interactive:bool,minimal:bool,pet:bool,resident:bool)->(bool,bool,std::time::Duration){
        let position=self.position_drag.is_some()||self.drag_glide.is_some()||self.pull.settling()||!self.drag_lift.settled(1.)||!self.drag_stretch.settled(1.);
        let guiding=self.center_guide>0.002||self.center_lock_a>0.002||self.t-self.center_lock_at<CENTER_SWEEP;
        let navigating=self.page_e()<0.7||self.leave_since.is_some()||self.dots.iter().any(|s|!s.settled(16.));
        let pulse=|v:f32,margin:f32|v>margin&&v<1.-margin;
        let notice=self.toast.is_some()||pulse(self.hud_alpha,0.003)||!self.notice_width.settled(1.)
            ||self.notification_bell().is_some_and(|at|self.t-at<0.95)
            ||self.notice.as_ref().is_some_and(|a|a.source!=AlertSource::Internal&&self.t-a.at<0.95);
        let health=self.open&&self.page==WATER_PAGE&&[&self.water_ring,&self.sit_view_t,&self.sit_t].into_iter().any(|s|!s.settled(1.));
        let transition=interactive||position||guiding||navigating||notice||health||pet||resident||self.drag_hot||pulse(self.drag_a,0.001);
        let pill=!self.open&&!minimal&&self.notice.is_none();
        let music=self.media.playing && (self.open && self.page==MUSIC_PAGE
            || pill && self.media.is_music() || self.compact_notices() && self.dabai.peek.is_none());
        let timer=self.pomo.running&&(self.open&&self.page==FOCUS_PAGE||pill&&bar::animations_enabled());
        let ambient=music||timer||self.wireless_animating()||self.notice.as_ref().is_some_and(|a|a.meeting.is_some())
            ||(!self.glassy()&&self.effective_skin()==model::Skin::Fluid&&self.fluid.animating());
        let interval=if transition{self.animation_interval}else if ambient{std::time::Duration::from_secs_f64(1./30.)}else{std::time::Duration::from_secs(1)};
        (transition,ambient,interval)
    }
}
