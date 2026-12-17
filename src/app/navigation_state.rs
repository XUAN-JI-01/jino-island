use super::*;

impl App {
    pub fn open_settings(&mut self){(self.settings_focus_requested, self.settings_open) = (true,true);}
    pub fn open_settings_category(&mut self,category:usize) {
        self.settings_category=category.min(3);
        self.health_time=false;
        let page=match category {
            1=>WATER_PAGE, 2=>FOCUS_PAGE, other=>{
                self.settings_tab=if other==0{0}else{6};
                self.open_settings();
                return;
            }
        };
        self.show_page(page);
        if self.module_on(page){self.subpage=Some(page);}
    }
    pub fn module_on(&self,page:usize)->bool { self.settings.visible_pages.get(page)==Some(&true) }
    pub fn mail_active(&self)->bool { self.settings.mail_enabled && self.module_on(MAIL_PAGE) }
    pub fn clipboard_active(&self)->bool {self.settings.clipboard_history}
    pub(crate) fn show_clipboard(&mut self) {
        self.cancel_edit();
        self.subpage=None;
        self.notice=None;
        self.confirm_clear=None;
        self.clip_confirm_clear=None;
        self.music_volume_open=false;
        self.desk.overflow=false;
        self.desk.view=crate::capsule_desk::View::Clipboard;
        self.open=true;
        self.forced_open_until=self.t+4.;
        self.tune_morph(true);
        self.w.target=PW;
        self.h.target=self.expanded_height();
    }
    pub fn quota_active(&self)->bool {self.quota.config.enabled && self.module_on(QUOTA_PAGE)}

    pub fn migrate_merged_switches(&mut self) {
        let mut dirty=false;
        for (page, legacy) in [(MAIL_PAGE,self.settings.mail_enabled),(QUOTA_PAGE,self.quota.config.enabled)] {
            if legacy{continue;}
            self.set_page_visible(page,false);
            if !self.module_on(page) {
                if page==MAIL_PAGE { self.settings.mail_enabled=true; }
                else { self.quota.config.enabled=true; self.quota.config.save(); }
                dirty=true;
            }
        }
        if dirty {self.settings.save();}
    }
    pub(crate) fn can_disable_page(&self,page:usize)->bool {
        !self.module_on(page) || self.settings.visible_pages.iter().filter(|&&on|on).take(2).count()>1
    }
    pub(crate) fn set_page_visible(&mut self,page:usize,visible:bool) {
        if page>=self.settings.visible_pages.len() || !visible && !self.can_disable_page(page){return;}
        self.settings.visible_pages[page]=visible;
        match visible {
            true=>self.settings.hidden_settings_pages[page]=false,
            false=>{
                self.stop_page(page);
                self.clear_module_reminders(page);
            }
        }
        if !self.module_on(self.page) && self.desk.view==crate::capsule_desk::View::Original {
            let next=self.navigation_pages().next();
            if let Some(next)=next {self.go(next,1.);}
        }
    }
    fn stop_page(&mut self,page:usize) {
        match page {
            FOCUS_PAGE=>self.pomo.running=false,
            MAIL_PAGE=>self.close_mail_module(),
            BLUETOOTH_PAGE=>{ self.wireless_offset=0; self.wireless_focus.take(); }
            CALENDAR_PAGE=>{
                let state=&mut self.calendar;
                state.testing=false;
                state.test_password.clear();
                state.form.dismiss_add_dialog();
                state.view.loading=false;
                state.feeds.iter_mut().for_each(|feed|feed.month.loading=false);
                self.pending.retain(|command|!matches!(command, Cmd::CalendarImport|Cmd::CalendarForget|Cmd::CalendarMonth(_)|Cmd::CalendarSync|Cmd::CalendarTest(..)));
            }
            _=>{}
        }
    }
    pub(crate) fn set_page_settings_hidden(&mut self,page:usize,hidden:bool) {
        if page>=self.settings.hidden_settings_pages.len(){return;}
        if hidden && self.module_on(page){self.set_page_visible(page,false);}
        self.settings.hidden_settings_pages[page]=hidden && !self.settings.visible_pages[page];
    }
    pub(super) fn navigate_page(&mut self,next:bool) {
        let target={
            let mut enabled=self.navigation_pages().peekable();
            let Some(first)=enabled.peek().copied() else{return;};
            let mut previous=None;
            let mut target=None;
            while let Some(page)=enabled.next() {
                if page==if self.desk.view==crate::capsule_desk::View::Clipboard && self.module_on(SHELF_PAGE){SHELF_PAGE}else{self.page} {
                    target=if next {Some(enabled.next().unwrap_or(first))} else {
                        Some(previous.unwrap_or_else(||enabled.last().unwrap_or(first)))
                    };
                    break;
                }
                previous=Some(page);
            }
            target
        };
        if let Some(target)=target{self.go(target,if next{1.}else{-1.});}
    }

    pub(crate) fn go(&mut self, page:usize, dir:f32) {
        if !self.module_on(page){return;}
        // Only crossfade when two real pages share an already open surface.
        // A newly revealed card must never display the last hidden page behind it.
        let visible_page=self.open && self.desk.view==crate::capsule_desk::View::Original;
        self.desk.view=crate::capsule_desk::View::Original;
        self.clip_confirm_clear=None;
        self.desk.message_focus.take();
        self.desk.overflow=false;
        if !visible_page {
            self.page_from=page;
            self.page_t0=self.t-f64::from(PAGE_TURN_DURATION);
        }
        if page==self.page{return;}
        if self.drag_departing {self.drag_saved.take();self.drag_departing=false;}
        self.music_volume_open=false;
        self.subpage.take();
        let e=self.page_e();
        let offset=self.page_slide_offset(e);
        let old=std::mem::replace(&mut self.page,page);
        if visible_page {
            self.page_from=old;
            (self.page_from_elapsed,self.page_from_offset,self.page_t0,self.page_dir)=(e,offset,self.t,dir);
        }
        self.cancel_edit();
        if page==CALENDAR_PAGE{self.request_calendar_month(false);}
        self.dots_target();
    }
    pub(super) fn page_e(&self)->f32 {(self.t-self.page_t0) as f32}
    pub(super) fn page_slide_offset(&self,e:f32)->f32 {
        if !bar::animations_enabled() { return 0.; }
        let u=(e/PAGE_TURN_DURATION).clamp(0.,1.);
        let amount=PAGE_SLIDE*(-6.2*u).exp()*((5.9*u).cos()+1.05*(5.9*u).sin())*(1.-smoothstep(0.78,1.,u));
        amount*self.page_dir
    }
    pub(super) fn page_slide_alpha(e:f32)->f32 {smoothstep(0.03,0.28,e)}
    pub(super) fn page_header_alpha(e:f32)->f32 {smoothstep(0.10,0.23,e)}
    pub(super) fn dots_target(&mut self) {
        for dot in &mut self.dots {dot.target=4.;}
        if let Some(selected)=self.dots.get_mut(self.page){selected.target=16.;}
    }
    pub(crate) fn cancel_edit(&mut self) {
        (self.settings_editing,self.todo_input_focused,self.todo_choosing,self.adding)=(false,false,false,false);
        self.calendar.draft.take();
        self.task_dialog.take();
        self.editing.take();
        self.buf.clear();
    }
    pub fn media_poll_interval(&self)->std::time::Duration {
        match (self.open,self.page,self.island_lyrics_active()) {
            (true,MUSIC_PAGE,_)=>crate::smtc::POLL_FAST,
            (false,_,true)=>crate::smtc::POLL_LYRICS,
            _=>crate::smtc::POLL_BACKGROUND,
        }
    }
    pub fn set_pet(&mut self,enabled:bool) {
        if enabled{self.settings.minimal=false;}
        self.settings.pet=enabled;
        self.settings.save();
    }
    pub fn set_minimal(&mut self,enabled:bool){
        if enabled{self.settings.pet=false;}
        self.settings.minimal=enabled;
        self.settings.save();
    }
    pub(crate) fn notification_bell(&self)->Option<f64>{
        let mail=self.mail.bell_at.filter(|time|self.module_on(MAIL_PAGE) && self.t<*time+6.);
        match (mail,self.t<self.notification_bell_until) {
            (some,false)=>some,
            (None,true)=>Some(self.notification_bell_at),
            (Some(time),true)=>Some(time.max(self.notification_bell_at)),
        }
    }
}
