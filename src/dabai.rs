use crate::{agent_bridge::{Agent, Stage}, app::App, capsule_desk::View};
use eframe::egui;
use serde::{Deserialize,Serialize};
use std::time::Duration;

mod notice_face;
mod agent_face;
mod director;
mod indicators;
pub(crate) use agent_face::AgentExpression;
pub(crate) use indicators::{IndicatorColors, IndicatorKind};

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(default)]
pub(crate) struct Preferences {
    pub taskbar:crate::taskbar::Preferences,
    pub scenes:crate::payroll::SceneSettings,
    pub payroll:crate::payroll::Preferences,
    pub home_widgets: Vec<usize>,
    /// Page and local (x, y) in logical points. Missing entries use automatic placement.
    pub home_tile_positions: std::collections::BTreeMap<usize, [u16; 3]>,
    pub home_tile_sizes: std::collections::BTreeMap<usize, [u16; 2]>,
    pub home_apps:Vec<crate::island_home::Shortcut>, pub home_enabled:bool, pub controls_enabled:bool,
    pub wireless_aliases: std::collections::BTreeMap<String, String>,
    pub brightness_target:Option<String>,
    pub check_releases:bool,
    pub message_sources:Vec<String>,pub inbox_qq:Option<bool>,pub inbox_mail:bool,
    pub workbuddy:bool,pub kimi:bool,pub doubao:bool,pub jimeng_enabled:bool,pub jimeng_hidden:bool,pub jimeng_cli:String,
    pub agent:bool, pub claude:bool, pub codex:bool, pub quota:bool, pub status_first:bool,
    pub auto_edge:bool, pub edge_delay:u32, pub dwell:f32, pub click_only:bool,
    pub atmosphere:crate::atmosphere::Preferences,
    pub idle_fold:crate::idle_resident::Preferences,
    pub keep_agent:bool, pub keep_music:bool, pub keep_timer:bool, pub privacy_lights:bool,
    pub toolbar:Vec<String>,
    pub camera_light:bool, pub mic_light:bool, pub location_light:bool, pub unread_light:bool,
    pub indicator_colors: IndicatorColors,
    pub wave_rgb:[u8;3], pub wave_flow:bool,
    pub hidden_agent_quotas:Vec<String>,
    pub jimeng_pinned:bool, pub local_activity:bool, pub show_session_title:bool,
    pub first_seen_sort:bool, pub group_sessions:u8,
    pub popup_wait:bool, pub popup_done:bool,pub reply_popup:bool, pub agent_sound:bool, pub island_approval:bool,
}
impl Default for Preferences {
    fn default()->Self {Self{taskbar:Default::default(),atmosphere:Default::default(),scenes:Default::default(),home_tile_sizes:Default::default(),home_tile_positions:Default::default(),home_widgets:vec![8,4,1,0],home_apps:crate::island_home::defaults(),home_enabled:true,controls_enabled:true,payroll:Default::default(),check_releases:false,message_sources:Vec::new(),inbox_qq:None,inbox_mail:true,workbuddy:true,kimi:true,doubao:true,jimeng_enabled:false,jimeng_hidden:false,jimeng_cli:String::new(),agent:true,claude:true,codex:true,quota:true,status_first:true,
        wireless_aliases:Default::default(),brightness_target:None,auto_edge:false,edge_delay:30,dwell:0.35,click_only:false,idle_fold:Default::default(),
        keep_agent:true,keep_music:true,keep_timer:true,privacy_lights:true,toolbar:Vec::new(),camera_light:true,mic_light:true,location_light:true,unread_light:true,indicator_colors:IndicatorColors::default(),wave_rgb:[255;3],wave_flow:false,hidden_agent_quotas:Vec::new(),
        jimeng_pinned:false,local_activity:true,show_session_title:false,first_seen_sort:false,group_sessions:0,
        popup_wait:true,popup_done:false,reply_popup:true,agent_sound:false,island_approval:true}}
}
impl Preferences {
    pub(crate) fn wireless_name<'a>(&'a self, id: &str, advertised: &'a str) -> &'a str {
        self.wireless_aliases.get(id).map(|s| s.trim()).filter(|s| !s.is_empty()).unwrap_or(advertised)
    }
    pub fn privacy_mask(&self)->u8 {
        if !self.privacy_lights{return 0;}
        u8::from(self.camera_light)*crate::privacy_activity::CAMERA |
        u8::from(self.mic_light)*crate::privacy_activity::MICROPHONE |
        u8::from(self.location_light)*crate::privacy_activity::LOCATION
    }
    pub fn enabled(&self,agent:Agent)->bool {self.agent && match agent {Agent::Claude=>self.claude,Agent::Codex=>self.codex,Agent::WorkBuddy=>self.workbuddy,Agent::Kimi=>self.kimi,Agent::Doubao=>self.doubao}}
}
#[derive(Default)]
pub(crate) struct Runtime {
    pub taskbar:crate::taskbar::Runtime,
    pub usage:crate::screen_time::Usage,
    #[cfg(windows)] pub search:crate::search::Search,
    pub idle_fold:crate::idle_resident::State,
    director: director::Director,
    pub feedback: crate::app::feedback::Feedback,
    pub home:crate::island_home::State,
    pub controls:crate::control_page::State,
    pub privacy:crate::privacy_activity::Watch,
    pub foreground:Option<Tab>, pub last_tab:Option<Tab>,
    pub jimeng:crate::jimeng::State,
    pub hover_tab:Option<(Tab,Option<String>)>,
    pub colors:crate::settings_theme::WindowsColors, pub hidden:bool, pub last_touch:Option<f64>,
    pub peek:Option<(u64,f64)>, pub drag:Option<(String,f64)>,pub reaction:Option<(usize,f64)>,pub gestures:crate::dabai_gestures::Behavior, pub pet_gesture_until:f64,
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash)]
pub(crate) enum Tab { Home, Controls, Agent, Messages, Clipboard, Page(usize) }
impl App {
    pub(crate) fn tab_key(&self,tab:&Tab)->String {
        match tab {Tab::Home=>"home".into(),Tab::Controls=>"controls".into(),Tab::Agent=>"agent".into(),Tab::Messages=>"messages".into(),Tab::Clipboard=>"clipboard".into(),
            Tab::Page(i)=>{
                format!("page:{i}")
            }}
    }
    fn saved_tab(&self, key: &str) -> Option<Tab> {
        match key {
            "home" => Some(Tab::Home),
            "controls" => Some(Tab::Controls),
            "agent" => Some(Tab::Agent),
            "messages" => Some(Tab::Messages),
            "clipboard" => Some(Tab::Clipboard),
            _ => {
                let page = key.strip_prefix("page:")?.parse::<usize>().ok()?;
                (page < crate::app::PAGE_NAMES.len()).then_some(Tab::Page(page))
            }
        }
    }

    pub(crate) fn toolbar(&self, all: bool) -> Vec<Tab> {
        use crate::app::{MAIL_PAGE, SHELF_PAGE};
        let order = &self.settings.page_order;
        let mut tabs = Vec::with_capacity(order.len() + 5);
        for (tab, enabled) in [(Tab::Home, self.settings.dabai.home_enabled),
            (Tab::Agent, self.settings.dabai.agent), (Tab::Messages, self.settings.notifications),
            (Tab::Controls, self.settings.dabai.controls_enabled)] {
            if all || enabled { tabs.push(tab); }
        }
        let mut add_page = |page| {
            if page == MAIL_PAGE || tabs.contains(&Tab::Page(page)) { return; }
            tabs.push(Tab::Page(page));
            if page == SHELF_PAGE && (all || self.settings.clipboard_history) {
                tabs.push(Tab::Clipboard);
            }
        };
        if all {
            order.iter().copied().for_each(&mut add_page);
        } else {
            self.navigation_pages().for_each(add_page);
        }
        if (all || self.clipboard_active()) && !tabs.contains(&Tab::Clipboard) {tabs.push(Tab::Clipboard);}
        // Move saved entries into their slots. Hidden or unknown keys leave the
        // remaining defaults in order, without allocating a string for each comparison.
        let mut next = 0;
        for tab in self.settings.dabai.toolbar.iter().filter_map(|key| self.saved_tab(key)) {
            if let Some(offset) = tabs[next..].iter().position(|&item| item == tab) {
                tabs[next..=next + offset].rotate_right(1);
                next += 1;
            }
        }
        tabs
    }
    pub(crate) fn tab_name(&self,tab:&Tab)->&str {match tab{
        Tab::Home=>crate::tr!("主页","Home"),Tab::Controls=>crate::tr!("系统控制","System Controls"),
        Tab::Agent=>"AI Agent",Tab::Messages=>crate::tr!("消息","Messages"),Tab::Clipboard=>crate::tr!("剪贴板","Clipboard"),
        Tab::Page(i)=>self.navigation_page_name(*i)
    }}
    pub(crate) fn choose_tab(&mut self,tab:&Tab) {
        if self.desk.view == View::Home && !matches!(tab, Tab::Home) {
            self.dabai.home.leave_face(self.t);
        }
        let previous_view = self.desk.view;
        self.dabai.last_tab=Some(tab.clone());self.desk.reply_selected=None;
        self.desk.overflow=false;self.desk.setup=false;self.desk.selected=None;self.desk.message_focus=None;self.desk.feedback.clear();
        self.dabai.peek=None;
        match tab {Tab::Home=>self.desk.view=View::Home, Tab::Controls=>self.desk.view=View::Controls,Tab::Agent=>self.desk.view=View::Agent,Tab::Messages=>self.desk.view=View::Messages,Tab::Clipboard=>self.show_clipboard(),
            Tab::Page(i)=>self.show_page(*i)}
        if self.open && self.desk.view != previous_view { self.desk.view_entered = Some(self.t); }
    }
    pub(crate) fn foreground_tab(executable:&str,title:&str)->Option<Tab> {
        let exe=executable.to_ascii_lowercase();
        let title=title.to_lowercase();
        if crate::messenger::Messenger::ALL.iter().any(|app|app.adapter().process_names.iter().any(|p|p.eq_ignore_ascii_case(&exe))) {return Some(Tab::Messages);}
        match exe.as_str() {
            "outlook.exe"|"olk.exe"|"thunderbird.exe"|"hxoutlook.exe"|"foxmail.exe"|"mailmaster.exe" => Some(Tab::Messages),
            "spotify.exe"|"cloudmusic.exe"|"qqmusic.exe"|"kuwo.exe"|"kugou.exe"|"applemusic.exe"|"music.ui.exe"|"foobar2000.exe"|"vlc.exe" => Some(Tab::Page(0)),
            "claude.exe"|"codex.exe"|"chatgpt.exe"|"workbuddy.exe"|"codebuddy.exe"|"kimi.exe"|"doubao.exe" => Some(Tab::Agent),
            "explorer.exe" if !title.is_empty() && title!="program manager" => Some(Tab::Page(3)),
            "taskmgr.exe"|"resmon.exe" => Some(Tab::Page(9)),
            "hxcalendarappimm.exe"|"calendar.exe" => Some(Tab::Page(7)),
            "ms-clock.exe"|"time.exe" => Some(Tab::Page(1)),
            "windowsterminal.exe"|"powershell.exe"|"pwsh.exe"|"cmd.exe"|"conhost.exe"|"wezterm-gui.exe"|"code.exe"|"cursor.exe" if ["codex","claude","kimi","workbuddy","codebuddy"].iter().any(|s|title.contains(s)) => Some(Tab::Agent),
            "chrome.exe"|"msedge.exe"|"firefox.exe"|"brave.exe"|"arc.exe" => {
                if ["即梦","dreamina"].iter().any(|s|title.contains(s)){Some(Tab::Page(6))}
                else if ["gmail","outlook","邮箱","飞书","wechat","微信"].iter().any(|s|title.contains(s)){Some(Tab::Messages)}
                else if ["spotify","网易云音乐","qq音乐","youtube music","apple music"].iter().any(|s|title.contains(s)){Some(Tab::Page(0))}
                else if ["claude","codex","chatgpt","kimi","豆包"].iter().any(|s|title.contains(s)){Some(Tab::Agent)}else{None}
            }
            _=>None,
        }
    }
    #[cfg(windows)]
    pub fn refresh_front_app(&mut self){
        if let Some((file,title))=crate::system::foreground_app_identity(){
            self.dabai.foreground=Self::foreground_tab(&file,&title);
        }
    }
    pub(crate) fn resident_session_title(&self)->Option<&str>{
        if !self.settings.dabai.show_session_title{return None;}
        self.desk.sessions.iter().find(|s|self.settings.dabai.enabled(s.event.agent)&&
            (matches!(s.event.stage,Stage::Running|Stage::Approval|Stage::Waiting)||s.event.stage==Stage::Complete&&s.seen.elapsed()<Duration::from_secs(3)))
            .map(|s|s.event.agent.name())
    }
    pub(crate) fn resident_target(&self,pos:egui::Pos2,panel:egui::Rect)->Option<(Tab,Option<String>)>{
        use crate::{bar_layout as bar,side_dock::SideItem};
        let quota=|id:String|(Tab::Page(6),Some(id));
        let account=|i:usize|self.quota.config.accounts.get(i).map(|a|quota(a.id.clone()));
        let plain=|tab|Some((tab,None));
        let target=if self.side(){
            let items=self.side_resident_rows(None);let total:f32=items.iter().map(|(_,extent)|extent).sum();
            let scale=(self.resident_limit()/(total+14.0)).min(1.0);
            let mut y=(pos.y-panel.center().y)/scale+total/2.0;
            if y<0.0{return None;}
            let (item,_)=items.into_iter().find(|(_,extent)|{if y<*extent{true}else{y-=extent;false}})?;
            match item{SideItem::Pet if self.settings.dabai.home_enabled=>plain(Tab::Home),SideItem::Clock|SideItem::Focus=>plain(Tab::Page(1)),SideItem::Date(_)=>plain(Tab::Page(7)),
                SideItem::Weather=>plain(Tab::Page(8)),SideItem::Wireless|SideItem::SecondWireless=>plain(Tab::Page(10)),SideItem::Music=>plain(Tab::Page(0)),
                SideItem::Performance(_)|SideItem::Battery=>plain(Tab::Page(9)),SideItem::Bell=>plain(Tab::Messages),
                SideItem::Pay=>plain(Tab::Page(crate::app::PAYROLL_PAGE)),SideItem::Quota(i,_)=>account(i),SideItem::Jimeng=>Some(quota("@jimeng".into())),SideItem::AgentTitle=>plain(Tab::Agent),#[allow(unreachable_patterns)] _=>None}
        }else{
            let layout=self.resident.current();
            let slot=self.horizontal_resident_slot_at(&layout,pos,panel)?;
            match slot{bar::CLOCK|bar::FOCUS=>plain(Tab::Page(1)),bar::MUSIC=>plain(Tab::Page(0)),bar::WEATHER=>plain(Tab::Page(8)),
                bar::PAYROLL=>plain(Tab::Page(crate::app::PAYROLL_PAGE)),bar::PET if self.settings.dabai.home_enabled=>plain(Tab::Home),bar::AGENT_TITLE=>plain(Tab::Agent),bar::BATTERY|bar::PERFORMANCE=>plain(Tab::Page(9)),bar::BLUETOOTH|bar::SECOND_WIRELESS=>plain(Tab::Page(10)),bar::BELL=>plain(Tab::Messages),
                _ => {
                    let position = layout.quota_slots().position(|item| item == slot)?;
                    match *self.quota_bar_sources().get(position)? {
                        crate::quota::QuotaSource::Jimeng => Some(quota("@jimeng".into())),
                        crate::quota::QuotaSource::Account(index) => account(index),
                    }
                }
            }
        };
        target.filter(|(tab,_)|match tab{Tab::Agent=>self.settings.dabai.agent,Tab::Page(i)=>self.module_on(*i),_=>true})
    }
    pub(crate) fn open_context_page(&mut self){
        if let Some(id)=self.desk.message_focus.take(){self.dabai.peek=None;self.desk.select_message(id);return;}
        if let Some((target,source))=self.dabai.hover_tab.take(){
            if let Some(id)=source {
                self.dabai.jimeng.selected=id=="@jimeng";
                if !self.dabai.jimeng.selected {self.quota.config.selected=id;}
            }
            let hold=self.forced_open_until;self.choose_tab(&target);self.forced_open_until=hold;return;
        }
        #[cfg(all(windows,not(test)))] self.refresh_front_app();
        let available=|tab:&Tab| match tab {Tab::Home=>self.settings.dabai.home_enabled,Tab::Controls=>self.settings.dabai.controls_enabled,Tab::Agent=>self.settings.dabai.agent,Tab::Page(i)=>self.module_on(*i),Tab::Clipboard=>self.settings.clipboard_history,Tab::Messages=>true};
        let active_agent=self.desk.sessions.iter().any(|s|self.settings.dabai.enabled(s.event.agent)&&matches!(s.event.stage,Stage::Running|Stage::Waiting|Stage::Approval));
        let choice=self.dabai.foreground.as_ref().filter(|t|available(t)).cloned()
            .or_else(||self.dabai.last_tab.as_ref().filter(|t|available(t)).cloned())
            .unwrap_or_else(||if self.media.playing&&self.module_on(0){Tab::Page(0)}else if self.pomo.running&&self.module_on(1){Tab::Page(1)}else if active_agent{Tab::Agent}else{Tab::Messages});
        let hold=self.forced_open_until;
        self.choose_tab(&choice);
        self.forced_open_until=hold;
    }
    pub(crate) fn idle_edge(&mut self,ctx:&egui::Context,inside:bool,t:f64,drag:bool) {
        let p=&self.settings.dabai;
        let active=self.desk.sessions.iter().any(|s|p.enabled(s.event.agent)&&matches!(s.event.stage,Stage::Running|Stage::Approval|Stage::Waiting));
        let hold=self.open||self.settings_open||drag||self.dragging_position()||self.dabai.peek.is_some()||self.notice.is_some()
            ||(p.idle_fold.enabled && self.dabai.idle_fold.began.is_none())
            ||(p.keep_agent&&active)||(p.keep_timer&&self.pomo.running)||(p.keep_music&&self.media.playing);
        if !p.auto_edge||hold {self.dabai.hidden=false;self.dabai.last_touch=Some(t);return;}
        if inside && !self.dabai.hidden { self.dabai.last_touch = Some(t); return; }
        let mut last=*self.dabai.last_touch.get_or_insert(t);
        if p.idle_fold.enabled {
            if let Some(folded_at)=self.dabai.idle_fold.began {last=last.max(folded_at);}
        }
        let delay=f64::from(p.edge_delay.clamp(5,600));
        let remaining=last+delay-t;
        if remaining<=0.0 {self.dabai.hidden=true;}else{ctx.request_repaint_after(Duration::from_secs_f64(remaining));}
    }
    /// A short, visible event may temporarily take over a face. Passive
    /// activities resume as soon as the banner or direct interaction finishes.
    pub(crate) fn activity_face(&self) -> Option<usize> {
        let prefs=&self.settings.dabai;
        if let Some((id,_))=self.dabai.peek {
            return Some(self.desk.inbox.iter().find(|m| m.id==id).map_or(25, |m|m.notification_face()));
        }
        // Use the alert on screen, including its exit transition. Queued alerts
        // and history entries must not change the face ahead of their banner.
        if let Some(face) = self.notice.as_ref().or(self.hud_notice.as_ref())
            .and_then(|notice| notice.dabai_expression(self.volume_ui)) {
            return Some(face);
        }
        if self.desk.approvals.iter().any(|a|prefs.enabled(a.delivery.event.agent)){return Some(5);}
        if self.drag_hot{return Some(27);}
        if let Some(face) = self.dabai.gestures.reaction_face(self.t) {return Some(face);}
        if let Some((face,until))=self.dabai.reaction{if self.t<until{return Some(face);}}
        if let Some(face) = self.dabai.feedback.face(self.t) {return Some(face);}
        if let Some(face) = self.desk.agent_expression(prefs) {return Some(face);}
        if self.pomo.running && self.pomo.phase == crate::app::Phase::Focus {
            return Some(if self.pomo.remaining <= 60.0 {28} else {self.dabai.director.face(self.t,director::Context::Focus).unwrap_or(12)});
        }
        if self.pet.worried {return Some(8);}
        // Media classification (including browser video exclusions) already
        // happens in pet_state during this frame. All portraits share it.
        if self.pet.state == crate::pet::PetState::Music {return Some(13);}
        None
    }

    pub(crate) fn schedule_expression(&mut self, env: &crate::app::Env) {
        use director::Context;
        let mode = if env.screen_locked || env.fullscreen_hidden || self.dabai.hidden ||
            !self.settings.pet && !(self.open && self.desk.view == View::Home) { None }
            else if self.pomo.running && self.pomo.phase == crate::app::Phase::Focus { Some(Context::Focus) }
            else if self.pet.state == crate::pet::PetState::Music { None } // Music has its own eye cues.
            else if env.cursor.is_some() && self.open { Some(Context::Near) }
            else { Some(Context::Quiet) };
        self.dabai.director.tick(self.t,mode);
    }

    pub(crate) fn face_index(&self)->usize{
        use crate::pet::PetState::*;
        if let Some(face) = self.activity_face() {return face;}
        if matches!(self.pet.state, Awake | Curious | Dozing | Sleeping) {
            if let Some(face) = self.dabai.gestures.idle_face(self.t) {
                if face==crate::dabai_face::BORED && matches!(self.pet.state,Awake|Curious) {
                    return self.dabai.director.ambient(self.t).unwrap_or(face);
                }
                return face;
            }
        }
        if matches!(self.pet.state, Awake | Curious | Happy | Satisfied) {
            if let Some(greeting) = self.dabai.home.greeting_face() {
                return greeting;
            }
        }
        // A laptop might stay on mains at its charging limit for hours.
        // The plug-in event has its own HUD; the ambient bolt can yield to a greeting or rest.
        if self.resident_power.0.is_some_and(|level| level < 100) && self.resident_power.1
            && self.pet.state == Awake {return 29;}
        if matches!(self.pet.state, Awake | Curious | Happy | Satisfied) {
            if let Some(event) = self.pet.expressions.current() { return event.face(); }
            if let Some(face) = self.dabai.director.ambient(self.t) { return face; }
        }
        match self.pet.state {Awake=>0,Curious=>3,Waking=>1,Happy=>2,Satisfied=>20,Music=>13,Worried=>8,Focused=>12,Dozing|Sleeping=>14}
    }
    pub(crate) fn react_face(&mut self,face:usize){self.dabai.reaction=Some((face,self.t+4.0));}
    pub(crate) fn touch_dabai(&mut self,double:bool){
        use crate::pet::PetState;
        let displayed=self.face_index();
        self.dabai.director.reward(self.t,displayed);
        let sleeping=matches!(self.pet.state,PetState::Sleeping|PetState::Dozing);
        if sleeping { self.pet.waking_until=self.t+2.2; }
        let surface=if self.open && self.desk.view==View::Home {crate::dabai_gestures::Surface::Home} else {crate::dabai_gestures::Surface::Resident};
        self.dabai.gestures.tap(self.t,surface,double,sleeping);
        self.pet.react(if sleeping{PetState::Waking}else if double{PetState::Satisfied}else{PetState::Happy});
    }
}
