use super::*;
use crate::extras::AlertSource;

const DOT: Color32 = Color32::from_rgb(255,59,48);
const STACK_STEP: f32 = 25.;

fn centered_top(x:f32, y:f32, size:Vec2)->Rect {
    Rect::from_min_size(Pos2::new(x-size.x/2., y),size)
}

fn align(center:f32, mid:f32, lower:f32, upper:f32, fallback:f32)->f32 {
    if lower <= upper { (center-mid).clamp(lower,upper) } else { fallback }
}

impl App {
    pub(super) fn hit_rect_base(&self,cx:f32,top:f32,p:f32)->Rect {
        let (w,h)=self.base_size();
        let current=Vec2::new(self.w.pos,self.h.pos);
        let size=if !self.open && self.dabai.peek.is_some() {current}
            else if !self.open && self.effective_minimal() {current.min(Vec2::new(w,h))}
            else if !self.open && self.notice.is_some() && !self.compact_notices() {Vec2::new(w+8.,h+6.)}
            else if !self.open && self.hover_since.is_some() && self.w.pos>w {
                // Keep both growing endcaps interactive until the card actually opens.
                Vec2::new(current.x, (h+4.).max(current.y))
            }
            else if self.open || p>0.04 {Vec2::new(self.expanded_width()+8.,self.expanded_height()+2.)}
            else {Vec2::new(w.min(current.x),h+4.)};
        centered_top(cx,top,size)
    }

    pub(crate) fn messenger_appear(&self)->f32 {
        if self.calendar.draft.is_none() && self.task_dialog.is_none() {
            smoothstep(0.7,1.,self.progress())
        } else { 0. }
    }

    pub(crate) fn unread_tag(&self,index:usize)->Option<usize> {
        let entry=self.pending_messengers.get(index)?;
        if entry.unidentified(){return None;}
        let keep_unknown=entry.source.adapter().keep_unidentified;
        let mut before=0; let mut total=0;
        for (i,other) in self.pending_messengers.iter().enumerate() {
            if other.source==entry.source && (other.pid!=0 || !keep_unknown) {
                total+=1;
                before+=usize::from(i<=index);
            }
        }
        (total>1).then_some(before)
    }

    pub(super) fn unread_id(&self,index:usize)->String {
        let source=self.pending_messengers[index].source;
        let ordinal=1+self.pending_messengers[..index].iter().filter(|item|item.source==source).count();
        match ordinal {
            1=>source.name().to_owned(),
            n=>format!("{}{n}",source.name()),
        }
    }

    pub(super) fn messenger_stack_appear(&self)->f32 { 1.-smoothstep(0.04,0.30,self.progress()) }
    pub(crate) fn unread_top_inset(&self)->f32 { match self.dock(){model::Dock::Top=>UNREAD_GAP,_=>0.} }
    pub(super) fn unread_count(&self)->usize { self.health_badges().len() }

    pub(super) fn unread_stack_len(&self,_horizontal:bool)->f32 {
        self.unread_count().checked_sub(1).map_or(0.,|other|40.+STACK_STEP*other as f32)
    }
    pub(crate) fn resident_limit(&self)->f32 {
        let span=match self.dock(){
            model::Dock::Left|model::Dock::Right=>crate::side_dock::SIDE_H-24.,
            // A wider backing is reserved for the animation, not an opportunity
            // for the status row to grow into that reservation on the next frame.
            _=>(self.horizontal_body_limit() - 2. * RESIDENT_MARGIN).min(MAX_RESIDENT_ROW),
        };
        (span-self.unread_stack_len(!self.side())).max(1.)
    }
    pub(super) fn unread_capsule_height(&self,h:f32)->f32 {
        match self.unread_count() { n @ 0..=2=>4.+UNREAD_SLOT*n as f32,_=>h }
    }
    pub(super) fn unread_slot(&self,h:f32)->f32 { match self.unread_count(){0..=2=>UNREAD_SLOT,_=>(h-4.)/3.} }

    pub(super) fn bar_parts(&self, win:Rect, panel:Rect)->(Vec2,Option<Rect>,Option<Rect>) {
        let badge=self.messenger_badge_rect(win,panel);
        let notice=self.notice_rect(panel);
        let mut body=notice.map_or(panel,|extra|extra.union(panel));
        if let Some(extra)=badge.filter(|_|self.messenger_appear()<=0.02) {body=body.union(extra);}
        let bounds=self.screen.map_or(win,|monitor|win.intersect(monitor));
        let delta=if self.side() {
            let pad=FLARE+4.;
            Vec2::Y*align(win.center().y,body.center().y,bounds.top()+pad-body.top(),bounds.bottom()-pad-body.bottom(),bounds.center().y-body.center().y)
        } else if bounds.is_positive() {
            // Even without an attached notification the saved docking position can
            // put an endcap over the monitor edge. Move both paint and hit geometry.
            let inset = ((bounds.width() - body.width()) * 0.5).clamp(0., 1.);
            Vec2::X * align(win.center().x, body.center().x, bounds.left() + inset - body.left(),
                bounds.right() - inset - body.right(), bounds.center().x - body.center().x)
        } else {Vec2::ZERO};
        // Pick the free flank after clamping the animated body to the monitor.
        // Keep the card centred until the badge itself would cross the work area.
        if badge.is_some() && self.messenger_appear()>0.02 && !self.side() && bounds.is_positive() {
            let card=panel.translate(delta);
            let extra=self.messenger_badge_rect(win,card);
            let all=extra.map_or(card,|r|card.union(r));
            let shift=if all.width()<=bounds.width() {
                Vec2::X * 0f32.max(bounds.left()-all.left()).min(bounds.right()-all.right())
            } else {Vec2::ZERO};
            return (delta+shift,extra.map(|r|r.translate(shift)),notice.map(|r|r.translate(delta+shift)));
        }
        (delta,badge.map(|r|r.translate(delta)),notice.map(|r|r.translate(delta)))
    }

    pub(super) fn messenger_badge_rect(&self,win:Rect,panel:Rect)->Option<Rect> {
        if self.health_badges().is_empty() || (!self.open && self.browser_minimal_active) {return None;}
        let bounds=self.screen.map_or(win,|m|m.intersect(win));
        let open_scale=self.messenger_appear();
        if open_scale>0.02 {
            let card=panel;
            let inset=self.unread_top_inset();
            let size=Vec2::new(UNREAD_W,self.unread_capsule_height(card.height()-inset));
            let east_room=bounds.right()-card.right();
            let west=self.dock()==model::Dock::Right || (!self.side() && east_room<UNREAD_GAP+size.x && card.left()-bounds.left()>east_room);
            let x=if west {card.left()-UNREAD_GAP-size.x/2.} else {card.right()+UNREAD_GAP+size.x/2.};
            return Some(Rect::from_center_size(Pos2::new(x,card.top()+inset+size.y/2.),size*open_scale));
        }
        let scale=self.messenger_stack_appear();
        if self.effective_minimal() || scale<0.02 || self.open && (self.calendar.draft.is_some() || self.task_dialog.is_some()) {return None;}
        let column=self.side() && self.notice.is_none();
        let span=self.unread_stack_len(!column);
        let size=if column {Vec2::new(32.,span)} else {Vec2::new(span,BAR_H)}*scale;
        if column {return Some(centered_top(panel.center().x,panel.bottom(),size));}
        let preferred=panel.right()+self.notice_width.pos;
        let x=if self.side() && preferred+size.x>bounds.right() {panel.left()-size.x} else {preferred};
        let y=if !self.open || self.notice.is_some() && !self.compact_notices() {panel.center().y-BAR_H/2.} else {panel.top()};
        Some(Rect::from_min_size(Pos2::new(x,y),size))
    }

    pub(super) fn draw_unread_capsule(&mut self,ctx:&egui::Context,c:&Card,rect:Rect,cursor:Option<Pos2>,_cmds:&mut Vec<Cmd>){
        let health=self.health_badges();
        let h=rect.height()/c.s;
        let cell=self.unread_slot(h);
        let limit=health.len().saturating_sub(3) as f32*cell;
        let scroll=if cursor.is_some_and(|p|rect.contains(p)) && limit>0. {ctx.input(|i|i.raw_scroll_delta.y)*0.5} else {0.};
        self.messenger_scroll=(self.messenger_scroll-scroll).clamp(0.,limit);
        let y_scroll=c.scroll_position("unread-health",self.messenger_scroll).clamp(0.,limit);
        let card=c.faded(self.messenger_appear());
        let inner=card.clipped(0.,2.,UNREAD_W,h-4.);
        let x=UNREAD_W*0.5-1.;
        for (i,&kind) in health.iter().enumerate() {
            let y=2.+(i as f32+0.5)*cell-y_scroll;
            if !(-cell..=h+cell).contains(&y){continue;}
            let area=Rect::from_min_size(egui::pos2(0.,y-cell/2.),egui::vec2(UNREAD_W,cell));
            if health_button(&inner,kind,x,y,true,area){self.confirm_health_reminder(kind);}
        }
        if limit>0. {
            for (show,y) in [(self.messenger_scroll>0.5,4.),(self.messenger_scroll<limit-0.5,h-6.)] {
                if show {card.fill(x-6.,y,12.,2.,1.,paint::alpha(theme::WHITE,0.35));}
            }
        }
    }

    pub(super) fn draw_unread_stack(&mut self,c:&Card,horizontal:bool,_cmds:&mut Vec<Cmd>){
        let health=self.health_badges();
        let end=self.unread_stack_len(horizontal);
        for (index,&kind) in health.iter().enumerate() {
            let delta=index as f32*STACK_STEP;
            let (x,y)=if horizontal {(16.+delta,15.5)}else{(15.,18.+delta)};
            let middle=if horizontal{x}else{y};
            let a=if index==0{0.}else{middle-STACK_STEP/2.};
            let b=if index+1==health.len(){end}else{middle+STACK_STEP/2.};
            let area=if horizontal {Rect::from_min_max(egui::pos2(a,0.),egui::pos2(b,BAR_H))}
                else {Rect::from_min_max(egui::pos2(0.,a),egui::pos2(32.,b))};
            if health_button(c,kind,x,y,false,area){self.confirm_health_reminder(kind);}
        }
    }

    pub(crate) fn reveal_unread(&mut self) {
        self.notice.take();
        self.tune_morph(true);
        self.forced_open_until=self.t+4.;
        self.open=true;
        (self.w.target,self.h.target)=(PW,self.expanded_height());
    }

    pub(super) fn notice_size(&self, item:&Alert)->(f32,f32) {
        if item.slim_reminder() { return (HUD_W, BAR_H); }
        self.notice_detail_size(item)
    }

    fn notice_detail_size(&self, item:&Alert)->(f32,f32) {
        match &item.source {
            _ if item.keyboard_hud()=>(crate::extras::KEYBOARD_HUD_WIDTH,BAR_H),
            AlertSource::MailCode(..)=>(270.,60.),
            _ if item.meeting.is_some()=>(360.,136.),
            _ if item.is_hud()=>(HUD_W,BAR_H),
            _=>(334.,44.),
        }
    }

    pub(super) fn notice_rect(&self,panel:Rect)->Option<Rect> {
        let w=self.notice_width.pos-8.;
        if !self.compact_notices() || w<=0.5 {return None;}
        Some(Rect::from_min_size(panel.right_top()+Vec2::X*8.,egui::vec2(w,BAR_H)))
    }

    pub(super) fn notice_details_rect(&self,badge:Option<Rect>)->Option<Rect> {
        if !self.notice_details || self.notice.is_none(){return None;}
        let badge=badge?;
        let (w,h)=self.notice_detail_size(self.hud_notice.as_ref()?);
        let left=self.screen.map_or(badge.left(),|m|(m.right()-w-8.).min(badge.left()).max(m.left()+8.));
        let y=match self.dock(){model::Dock::Bottom=>badge.top()-6.-h,_=>badge.bottom()+6.};
        Some(Rect::from_min_size(egui::pos2(left,y),egui::vec2(w,h)))
    }
}

fn health_button(c:&Card,kind:HealthReminder,x:f32,y:f32,full:bool,region:Rect)->bool {
    let (k,dx,dy)=if full{(0.8,9.,-8.)}else{(0.7,7.5,-6.5)};
    kind.icon(c,x,y,k);
    c.circle(x+dx,y+dy,2.6,DOT);
    let action=c.hit(region.left(),region.top(),region.width(),region.height(),kind.id().to_owned());
    crate::quota_ui::bar_tooltip(action,crate::tr!("{} · 点击确认并重新计时", "{} · Click to acknowledge and reset";kind.label())).clicked()
}
