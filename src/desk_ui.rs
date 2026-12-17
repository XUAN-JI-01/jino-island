#[path="agent_list.rs"]
mod agent_list;
use crate::{agent_bridge::{Agent,Stage},app::{App,Cmd},capsule_desk::{Connection,View,Target},paint::Card,theme};
use eframe::egui::{self,Color32,RichText,ScrollArea};
use std::time::Instant;

pub(crate) const HEADER:f32=30.0;
pub(crate) const MESSAGE_BANNER:(f32,f32)=(400.0,60.0);
const ACCENT:Color32=Color32::from_rgb(140,192,252);
const GREEN:Color32=Color32::from_rgb(112,218,170);
const AMBER:Color32=Color32::from_rgb(246,182,108);
const TABS:[&str;12]=["music-2","timer","heart-pulse","folder-input","list-checks","mail","gauge","calendar-days","cloud-sun","activity","bluetooth","coins"];

pub(crate) fn icon(c:&Card,key:&str,x:f32,y:f32,size:f32,color:Color32){
    let (name,bytes)=crate::desk_icons::svg(key);
    let r=c.rect(x,y,size,size);
    // A single alpha-bound calculation per SVG. Never substitute a blank frame
    // when a focus or scale transition crosses a raster threshold.
    let ctx=c.ui.ctx();
    let id=egui::Id::new(("aligned-svg",name));
    let cached=ctx.data(|data|data.get_temp::<(egui::TextureHandle,egui::Rect)>(id));
    let loaded=cached.or_else(||{
        let image=egui_extras::image::load_svg_bytes_with_size(bytes,Some(egui::load::SizeHint::Width(128))).ok()?;
        let [w,h]=image.size;
        let mut lo=egui::vec2(w as f32,h as f32);let mut hi=egui::Vec2::ZERO;
        for (i,_) in image.pixels.iter().enumerate().filter(|(_,p)|p.a()>=32){
            let v=egui::vec2((i%w) as f32,(i/w) as f32);
            lo=lo.min(v);hi=hi.max(v+egui::Vec2::splat(1.));
        }
        if hi.x<=lo.x || hi.y<=lo.y{return None;}
        let dims=egui::vec2(w as f32,h as f32);
        let uv=egui::Rect::from_min_max(((lo-egui::Vec2::splat(1.)).max(egui::Vec2::ZERO)/dims).to_pos2(),((hi+egui::Vec2::splat(1.)).min(dims)/dims).to_pos2());
        let tex=ctx.load_texture(format!("desk-mask/{name}"),image,egui::TextureOptions::LINEAR);
        ctx.data_mut(|d|d.insert_temp(id,(tex.clone(),uv)));
        Some((tex,uv))
    });
    if let Some((tex,uv))=loaded{
        let factor=0.86*r.width().min(r.height())/uv.width().max(uv.height());
        let image=egui::Rect::from_center_size(r.center(),uv.size()*factor);
        crate::skin_paint::mark_monochrome(tex.id());
        c.painter.image(tex.id(),image,uv,color);
    }
}
pub(crate) fn icon_button(c:&Card,key:&str,label:&str,id:impl std::hash::Hash,x:f32,active:bool)->bool{
    let b=c.hit(x,4.0,23.0,23.0,id).on_hover_text(label).on_hover_cursor(egui::CursorIcon::PointingHand);
    let motion=crate::bar_layout::animations_enabled() && c.ui.style().animation_time>0.;
    let duration=if motion {0.14} else {0.};
    let highlight=c.ui.ctx().animate_bool_with_time(b.id.with("highlight"),active||b.hovered(),duration);
    let press=c.ui.ctx().animate_bool_with_time(b.id.with("press"),b.is_pointer_button_down_on(),duration*0.5);
    let icon_card=c.scaled(x+11.5,15.5,1.-0.10*press+0.05*highlight);
    let accent=crate::settings_theme::action(c.ui.ctx());
    // Selection follows a single baseline; the glyph does not jump on activation.
    if highlight>0.001 {
        let tint=if active{accent}else{theme::WHITE};
        icon_card.circle(x+11.5,15.5,10.75,crate::paint::alpha(tint,highlight*if active{0.10}else{0.07}));
    }
    let muted=Color32::from_rgb(188,199,214);
    icon(&icon_card,key,x+4.,8.,15.,if active{accent}else{crate::paint::mix(muted,theme::WHITE,highlight)});
    c.live&&b.clicked()
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InboxAction { Read, Clear }

fn inbox_toolbar(ui: &mut egui::Ui, id: &str, can_read: bool, can_clear: bool, left: impl FnOnce(&mut egui::Ui)) -> Option<InboxAction> {
    const SIZE: f32 = 25.0;
    let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), SIZE), egui::Sense::hover());
    let mut content = row;
    content.set_right((row.right() - 2.0 * SIZE - 9.0).max(row.left()));
    let mut lead = ui.new_child(egui::UiBuilder::new().id_salt((id, "filters")).max_rect(content)
        .layout(egui::Layout::top_down(egui::Align::Min)));
    lead.spacing_mut().interact_size.y = SIZE;
    lead.set_clip_rect(content.intersect(ui.clip_rect()));
    left(&mut lead);
    let mut picked = None;
    for (key, name, action, enabled, dx) in [
        ("check-check", "全部标为已读", InboxAction::Read, can_read, SIZE + 3.0),
        ("trash-2", "清空全部提醒", InboxAction::Clear, can_clear, 0.0),
    ] {
        let right = row.right() - dx;
        let rect = egui::Rect::from_min_size(egui::pos2(right - SIZE, row.top()), egui::Vec2::splat(SIZE));
        let enabled = enabled && ui.is_enabled();
        let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
        let mut button = ui.interact(rect, ui.id().with((id, key)), sense);
        if !enabled && ui.is_enabled(){crate::visual::press_light::action(&button);}
        button.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, name));
        if enabled {
            button = button.on_hover_cursor(egui::CursorIcon::PointingHand);
            if button.hovered() || button.has_focus() {
                ui.painter().rect_filled(rect, 6.0, Color32::from_white_alpha(24));
            }
        }
        let card = Card::new(ui, rect.center(), ui.clip_rect());
        icon(&card, key, -7.5, -7.5, 15.0, if enabled { theme::WHITE } else { theme::DIM.gamma_multiply(0.64) });
        if button.on_hover_text(name).clicked() && enabled { picked = Some(action); }
    }
    picked
}

fn region(c:&Card,id:impl std::hash::Hash,top:f32,bottom:f32)->egui::Ui{
    let rect=c.rect(28.0,top,363.0,(bottom-top).max(1.0));
    let mut ui=egui::Ui::new(c.ui.ctx().clone(),egui::Id::new(id),egui::UiBuilder::new().max_rect(rect).layer_id(c.painter.layer_id()).style(c.ui.style().clone()));
    ui.set_clip_rect(rect.intersect(c.painter.clip_rect()));ui.set_opacity(c.painter.opacity());
    if !c.live {ui.disable();}
    ui.spacing_mut().item_spacing=egui::vec2(6.0,4.0);
    ui
}
fn small(text:impl Into<String>,color:Color32)->RichText{RichText::new(text.into()).size(11.0).color(color)}
fn heading(text:impl Into<String>)->RichText{RichText::new(text.into()).size(13.5).strong().color(theme::WHITE)}
fn chip(ui:&mut egui::Ui,text:&str,selected:bool)->egui::Response{
    desk_action(ui,text,if selected{theme::WHITE}else{theme::GRAY},if selected{29}else{14},21.)
}
fn connect_button(ui:&mut egui::Ui,label:&str)->egui::Response {
    desk_action(ui,label,ACCENT,20,26.)
}
fn desk_action(ui:&mut egui::Ui,label:&str,ink:Color32,alpha:u8,height:f32)->egui::Response{
    let g=ui.painter().layout_no_wrap(label.into(),theme::font(11.,theme::W::Semibold),ink);
    let (rect,r)=ui.allocate_exact_size(egui::vec2(g.size().x+16.,height),egui::Sense::click());
    let intensity=ui.ctx().animate_bool_with_time(r.id.with("action"),r.hovered(),0.11);
    ui.painter().rect_filled(rect,height*0.5,crate::paint::alpha(if ink==theme::WHITE{crate::settings_theme::action(ui.ctx())}else{ink},alpha as f32/200.+0.12*intensity));
    ui.painter().galley(rect.center()-g.mesh_bounds.center().to_vec2(),g,ink);
    r.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,ui.is_enabled(),label));
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}
fn wrap(ui:&mut egui::Ui,text:&str,size:f32,col:Color32){
    ui.add(egui::Label::new(RichText::new(text).size(size).color(col)).wrap());
}
fn request_text(details:&str)->String{
    if let Ok(serde_json::Value::Object(args))=serde_json::from_str(details){
        if args.len()==1{
            if let Some(command)=args.get("command").and_then(|v|v.as_str()){
                if !command.is_empty()&&command.chars().all(|ch|!ch.is_control()||matches!(ch,'\n'|'\t')){
                    return command.to_owned();
                }
            }
        }
    }
    details.to_owned()
}
fn message_tint(source:&str)->Color32{
    let s=source.to_lowercase();
    let rgb=if s.contains("企业微信")||s.contains("wecom"){[76,153,248]}
        else if s.contains("微信")||s.contains("wechat"){[49,199,115]}
        else if s.contains("飞书")||s.contains("lark")||s.contains("feishu"){[85,140,255]}
        else if s.contains("钉钉")||s.contains("ding"){[72,158,255]}
        else if s.contains("qq"){[64,185,239]}else if s.contains("gmail"){[235,105,83]}
        else if s.contains("邮箱")||s.contains("邮件")||s.contains("mail")||s.contains("outlook"){[91,165,243]}
        else{[163,173,202]};
    Color32::from_rgb(rgb[0],rgb[1],rgb[2])
}
fn page_icon(app:&App,page:usize)->&'static str{
    if let Some(key)=TABS.get(page){return key;}
    let name=app.navigation_page_name(page);
    if name.contains("便签")||name.contains("备忘"){"notebook-pen"}
    else if name.contains("时钟"){"clock-3"}else if name.contains("日子"){"calendar-heart"}
    else if name.contains("工资")||name.contains("金价"){"coins"}else if name.contains("Codex"){"terminal"}else{"blocks"}
}
impl App {
    pub(crate) fn open_agent_guide(&mut self){
        if let Some(p)=std::env::current_exe().ok().and_then(|e|e.parent().map(|dir|dir.join("会话与消息.md"))).filter(|p|p.is_file()){
            self.pending.push(Cmd::Open(p));
        }else{self.pending.push(Cmd::OpenUrl("https://github.com/XUAN-JI-01/jino-island/blob/main/integrations/doubao/README.md".into()));}
    }
    pub(crate) fn tool_connection_action(&mut self,agent:Agent,state:Connection) {
        if matches!(state,Connection::Manual|Connection::Unreadable){self.open_agent_guide();}
        else {self.desk.connect_agent(agent,state!=Connection::Configured);}
    }
    pub(crate) fn show_latest_message(&mut self,source:crate::messenger::Messenger){
        self.dabai.peek=None;
        if let Some(id)=self.desk.inbox.iter().find(|m|m.source==source.name()).map(|m|m.id){self.desk.select_message(id);}
        else{self.desk.view=View::Messages;self.desk.selected=None;}
        self.desk.message_focus=None;self.reveal_unread();
    }
    #[cfg(windows)]
    pub fn start_agent_listener(&mut self,ctx:&egui::Context){let (tx,rx)=std::sync::mpsc::sync_channel(8);
        self.atmosphere.quick.requests=Some(rx);
        self.desk.receiver=Some(crate::agent_bridge::listen(ctx.clone(),tx));}

    pub(crate) fn tick_desk(&mut self,ctx:&egui::Context,env:&crate::app::Env){
        let quiet=env.screen_locked||env.fullscreen_hidden;
        use crate::message_source::{message_source, Source};
        let mask = Source::all().filter(|s| s.enabled(&self.settings)).fold(0u16, |bits, s| {
            bits | if s == Source::Mail { 1 << 15 } else { s.bit() }
        });
        if self.desk.source_mask != Some(mask) {
            self.desk.source_mask = Some(mask);
            for m in &mut self.desk.inbox {
                if message_source(m).is_some_and(|s| !s.enabled(&self.settings)) {
                    m.unread = false;
                    if self.desk.selected == Some(m.id) { self.desk.selected = None; }
                    if self.desk.message_focus == Some(m.id) { self.desk.message_focus = None; }
                    if self.desk.pending.is_some_and(|(id,_)| id == m.id) { self.desk.pending = None; }
                    if self.dabai.peek.is_some_and(|(id,_)| id == m.id) { self.dabai.peek = None; }
                }
            }
            if self.desk.source.as_ref().and_then(|s| Source::identify(s, "")).is_some_and(|s| !s.enabled(&self.settings)) {
                self.desk.source = None;
            }
        }
        self.desk.collect_sent_reply();
        self.poll_jimeng();
        self.dabai.privacy.enabled(if env.screen_locked{0}else{self.settings.dabai.privacy_mask()},ctx);
        #[cfg(all(windows,not(test)))]
        self.desk.poll_local(ctx,&self.settings.dabai,env.screen_locked);
        if !quiet && self.jimeng_on_bar() && self.dabai.jimeng.last.is_none_or(|at|at.elapsed()>=std::time::Duration::from_secs(300)){self.refresh_jimeng(ctx);}
        let previous_approval=self.desk.approval;
        self.desk.poll_enabled(quiet,&self.settings.dabai);
        if quiet {
            self.desk.face_event = None;
        } else if let Some(delay)=self.desk.face_deadline(&self.settings.dabai) {
            ctx.request_repaint_after(delay);
        }
        if !self.settings.dabai.agent && self.desk.view==View::Agent{self.desk.view=View::Messages;self.desk.selected=None;}
        if let Some((_,until))=self.dabai.peek {
            if env.t>=until||quiet||self.focus_quiet()||!self.settings.notifications{self.dabai.peek=None;self.desk.message_focus=None;}
            else{ctx.request_repaint_after(std::time::Duration::from_secs_f64(until-env.t));}
        }

        let alert=self.desk.activity_alert.take();
        let prefs=&self.settings.dabai;
        let focus_quiet=self.focus_quiet();
        let agent_popup=alert==Some(Stage::Approval)&&prefs.popup_wait;
        if quiet||focus_quiet||!self.settings.notifications||!prefs.agent||!(prefs.reply_popup||prefs.popup_done){
            self.desk.reply_queue.clear();
        }
        let can_show_reply=!self.settings_open && !self.is_editing() && self.desk.approvals.is_empty()
            && self.desk.pending.is_none() && self.desk.message_focus.is_none()
            && (!self.open || self.desk.reply_selected.is_none() || self.desk.view!=View::Agent);
        if !quiet && self.settings.notifications && prefs.agent && prefs.agent_sound && (alert==Some(Stage::Approval)||!focus_quiet&&alert==Some(Stage::Complete)){
            #[cfg(all(windows,not(test)))] crate::tray::play_health_sound();
        }
        if can_show_reply && !self.desk.reply_queue.is_empty(){
            let id=self.desk.reply_queue.pop_front().unwrap();
            if self.desk.replies.iter().any(|r|r.id==id&&prefs.enabled(r.agent)){
                self.dabai.hidden=false;self.dabai.peek=None;self.desk.select_reply(id);self.reveal_unread();
                self.forced_open_until=self.t+6.0;
            }
        }else if !quiet && self.settings.notifications && prefs.agent && !self.open && self.desk.pending.is_none() && self.desk.message_focus.is_none()
            && (agent_popup || (prefs.popup_wait && previous_approval.is_none() && self.desk.approval.is_some())){
            self.desk.view=View::Agent;self.desk.reply_selected=None;self.desk.setup=false;self.desk.overflow=false;self.reveal_unread();
        }
        if quiet||focus_quiet||!self.settings.notifications {
            self.desk.pending=None;self.desk.message_focus=None;return;
        }
        if let Some((id,when))=self.desk.pending {
            if when<=Instant::now() {
                self.desk.pending=None;
                self.desk.message_focus=Some(id);
                self.desk.feedback.clear();
                if self.open {
                    if !self.is_editing() && self.desk.approvals.is_empty(){self.desk.select_message(id);self.desk.message_focus=None;}
                    else{self.desk.message_focus=Some(id);}
                }else{
                    self.dabai.hidden=false;
                    self.atmosphere.message_at=Some(env.t);
                    self.atmosphere.brand=self.desk.inbox.iter().find(|m|m.id==id)
                        .and_then(message_source).and_then(Source::sweep);
                    let duration=crate::atmosphere::message_duration(self.settings.dabai.atmosphere.message_light);
                    self.dabai.peek=Some((id,env.t+duration));
                    self.dabai.reaction=Some((25,env.t+7.0));
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64(duration));
                }
            }else{ctx.request_repaint_after(when.saturating_duration_since(Instant::now()));}
        }
    }
    pub(crate) fn draw_message_peek(&mut self,c:&Card,cmds:&mut Vec<Cmd>){
        use crate::{paint::H,theme::W};
        let Some(msg)=self.dabai.peek.and_then(|(id,_)|self.desk.inbox.iter().find(|m|m.id==id)).cloned() else{return;};
        let (width,height)=MESSAGE_BANNER;
        let mid=height/2.0;
        let with_pet=self.settings.pet && !self.side();
        let icon_x=if with_pet{76.0}else{26.0};
        if with_pet {
            let palette=self.island_palette();
            self.pet.dabai_face=msg.notification_face();
            self.pet.draw(&c.shifted(0.0,mid-15.0),35.0,self.t,palette);
        }
        match &msg.target {
            Target::Windows{client:Some(client),..}=>crate::extras::messenger_icon(&c.scaled(icon_x,mid,1.22),icon_x,mid,*client),
            Target::Mail(..)=>icon(c,"mail",icon_x-9.0,mid-9.0,18.0,ACCENT),
            _=>icon(c,"messages-square",icon_x-9.0,mid-9.0,18.0,message_tint(&msg.source)),
        }
        if msg.unread {c.circle(icon_x+10.0,mid-10.0,2.7,theme::RED_TOP);}
        let text_x=icon_x+21.0;
        let actions_x=width-152.0;
        let text_w=actions_x-text_x-10.0;
        let title=msg.source.clone();
        let text=crate::tr!("收到一条新消息","New message");
        c.centered_text(text_x,mid-8.5,&c.fit(&title,12.5,W::Semibold,text_w),12.5,W::Semibold,theme::WHITE,H::Left);
        let secondary=if self.settings.dabai.atmosphere.message_light {Color32::from_gray(222)}else{theme::GRAY};
        c.centered_text(text_x,mid+9.0,&c.fit(&text,11.5,W::Regular,text_w),11.5,W::Regular,secondary,H::Left);
        let body=c.hit(6.0,3.0,actions_x-10.0,height-6.0,("peek-read",msg.id)).on_hover_text("查看这条提醒").on_hover_cursor(egui::CursorIcon::PointingHand);
        let button=|x:f32,label:&str,id:&str|{
            let primary=id=="peek-open";
            let normal=if primary{theme::WHITE}else{theme::BTN};
            let lit=if primary{Color32::from_gray(220)}else{theme::BTN_HOVER};
            let (r,card)=crate::paint::capsule(c,x,mid-12.0,42.0,24.0,(id,msg.id),normal,lit);
            r.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,label));
            card.centered_text(x+21.0,mid,label,11.5,W::Semibold,if primary{Color32::BLACK}else{theme::WHITE},H::Center);
            r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
        };
        let open=button(actions_x,"查看","peek-open");
        let read=button(actions_x+48.0,"已读","peek-mark-read");
        let close=button(actions_x+96.0,"关闭","peek-close");
        if open || read || close || body.clicked(){
            self.dabai.peek=None;self.desk.message_focus=None;self.hover_lock=true;
            if read{self.desk.mark_read(msg.id);}
            else if open{self.activate_message(msg,cmds,c.ui.ctx());}
            else if body.clicked(){self.desk.select_message(msg.id);self.desk.mark_read(msg.id);self.reveal_unread();}
        }
    }
    pub(crate) fn tab_color(&self,tab:&crate::dabai::Tab)->Color32{
        use crate::dabai::Tab;
        match tab {
            Tab::Home=>theme::CYAN,Tab::Controls=>ACCENT,Tab::Agent=>ACCENT,Tab::Messages=>GREEN,Tab::Clipboard=>Color32::from_rgb(225,172,121),
            Tab::Page(0)=>Color32::from_rgb(242,137,174),Tab::Page(1)=>theme::RED_TOP,
            Tab::Page(2)=>if self.sit_mode{theme::SIT_GREEN}else{theme::BLUE},
            Tab::Page(3)=>Color32::from_rgb(241,202,118),Tab::Page(4)=>theme::GREEN,
            Tab::Page(6)=>self.quota_page_tint(),Tab::Page(7)=>crate::calendar_ui::CALENDAR_ACCENT,
            Tab::Page(11)=>crate::payroll::ACCENT,Tab::Page(8|10)=>theme::CYAN,Tab::Page(9)=>crate::performance_ui::CPU_COLOR,_=>theme::WHITE,
        }
    }
    pub(crate) fn tab_icon(&self,tab:&crate::dabai::Tab)->&'static str{use crate::dabai::Tab::*;match tab{Home=>"house",Controls=>"settings-2",Agent=>"bot",Messages=>"messages-square",Clipboard=>"clipboard-list",Page(i)=>page_icon(self,*i)}}
    pub(crate) fn desk_header(&mut self,c:&Card){
        use crate::dabai::Tab;
        let tabs=self.toolbar(false);
        let extra=(self.expanded_width()-crate::app::PW)*0.5;
        let left=18.-extra;
        let settings_x=380.+extra;
        let end=if self.shows_hold_open() && self.desk.view==View::Original && self.page!=crate::app::SHELF_PAGE {349.} else {settings_x-15.};
        let room=end-left;
        let capacity=(room/24.).floor().max(1.) as usize;
        let slots=if !self.settings.show_page_shortcuts {0} else if tabs.len()>capacity {capacity-1} else {tabs.len()};
        let visible=slots+usize::from(tabs.len()>slots);
        let pitch=(room/visible.max(1) as f32).min(32.);
        let left=left+(room-pitch*visible as f32)*0.5+(pitch-23.)*0.5;
        // One tracking marker for the selected module, shared across the whole toolbar.
        let mut current=None;
        let mut requested=None;
        for (i,tab) in tabs.iter().take(slots).enumerate(){
            let x=left+i as f32*pitch;
            let active=match tab{Tab::Home=>self.desk.view==View::Home, Tab::Controls=>self.desk.view==View::Controls,Tab::Agent=>self.desk.view==View::Agent,Tab::Messages=>self.desk.view==View::Messages || self.desk.view==View::Original && self.page()==5,
                Tab::Clipboard=>self.desk.view==View::Clipboard,
                Tab::Page(p)=>self.desk.view==View::Original&&self.page()==*p};
            if active{current=Some((x+11.5,crate::settings_theme::action(c.ui.ctx())));}
            if matches!(tab,Tab::Home) && active && !self.editing_home() {
                if icon_button(c,"house",crate::tr!("自定义首页","Customize Home"),"home-layout",x,true){self.start_layout();}
            } else if icon_button(c,self.tab_icon(tab),self.tab_name(tab),("desk-tab",tab),x,active){requested=Some(tab);}
            if matches!(tab,Tab::Messages)&&self.settings.dabai.unread_light&&self.desk.inbox.iter().any(|m|m.unread){
                c.circle(x+19.0,8.0,2.2,self.settings.dabai.indicator_colors.color(crate::dabai::IndicatorKind::Unread));
            }
            if matches!(tab,Tab::Agent)&&!self.desk.approvals.is_empty(){c.circle(x+19.0,8.0,2.2,AMBER);}
        }
        if let Some(tab)=requested {self.choose_tab(tab);}
        if let Some((cx,tint))=current {
            let center=c.ui.ctx().animate_value_with_time(egui::Id::new("desk-active-position"),cx,if crate::bar_layout::animations_enabled(){0.16}else{0.});
            if (center-cx).abs()<0.8 || (center>=left && center<end) {
                c.seg((center-3.75,28.25),(center+3.75,28.25),2.5,tint);
            }
        }
        if tabs.len()>slots&&icon_button(c,"ellipsis","更多功能","desk-more",left+slots as f32*pitch,self.desk.overflow){self.desk.overflow=!self.desk.overflow;}
        if self.desk.view!=View::Original && icon_button(c,"settings","设置","desk-settings",settings_x,false){
            match self.desk.view {
                View::Home=>self.open_home_shortcut_settings(),
                View::Clipboard=>{self.settings_tab=crate::extras::SETTINGS_TAB_CLIPBOARD;self.open_settings();},
                View::Controls=>self.pending.push(Cmd::Open("ms-settings:".into())),
                _=>{self.settings_tab=if self.desk.view==View::Messages{6}else{19};self.open_settings();}
            }
        }
        c.seg((settings_x-15.,7.),(settings_x-15.,22.),0.7,Color32::from_white_alpha(29));

    }
    pub(crate) fn desk_more(&mut self,c:&Card){
        let mut ui=region(c,"desk-all",36.,182.);
        let tabs=self.toolbar(false);
        let gap=4.;
        let cols=if crate::locale::is_english(){3}else{4};
        let width=(ui.available_width()-gap*(cols-1) as f32)/cols as f32;
        ui.spacing_mut().item_spacing=egui::vec2(gap,gap);
        ScrollArea::vertical().id_salt("desk-feature-grid").show(&mut ui,|ui|{
            for row in tabs.chunks(cols){
                ui.horizontal(|ui|{
                    for tab in row {
                        let name=self.tab_name(tab);
                        let (r,hit)=ui.allocate_exact_size(egui::vec2(width,25.),egui::Sense::click());
                        let hit=hit.on_hover_cursor(egui::CursorIcon::PointingHand);
                        ui.painter().rect_filled(r,8.,Color32::from_white_alpha(if hit.hovered(){40}else{18}));
                        let cell=Card::new(ui,r.min,r);
                        let x=cell.paired_label([width/2.,12.5],width,16.,name,11.,theme::WHITE);
                        icon(&cell,self.tab_icon(tab),x-8.,4.5,16.,self.tab_color(tab));
                        if c.live && hit.clicked(){self.choose_tab(tab);}
                    }
                });
            }
        });
    }
    fn agent_balances(&mut self,ui:&mut egui::Ui){
        let show_jimeng=self.settings.dabai.jimeng_enabled && !self.settings.dabai.hidden_agent_quotas.iter().any(|id|id=="@jimeng");
        let show_balances=self.settings.dabai.quota && (show_jimeng||self.quota.config.accounts.iter().any(|a|a.enabled&&!self.settings.dabai.hidden_agent_quotas.contains(&a.id)));
        if show_balances {
            if show_jimeng && self.dabai.jimeng.last.is_none_or(|t|t.elapsed()>=std::time::Duration::from_secs(300)){
                self.refresh_jimeng(ui.ctx());
            }
            ui.horizontal(|ui|{
                ui.label(small("剩余",theme::GRAY));
                egui::ScrollArea::horizontal().id_salt("agent-account-strip").max_height(24.0).show(ui,|ui|{
                    ui.horizontal(|ui|{
                        for source in self.quota.config.sources(crate::quota::SourceList::Enabled, show_jimeng) {
                            let crate::quota::QuotaSource::Account(index) = source else {
                                let amount=self.dabai.jimeng.balance.map(crate::jimeng::amount).unwrap_or_else(||"—".into());
                                let hint=if !self.dabai.jimeng.error.is_empty(){"即梦 · 刷新未成功"}else if self.dabai.jimeng.balance.is_some(){"即梦 · 可用积分"}else{"即梦 · 暂未取得积分"};
                                agent_list::balance(ui,None,"即梦",&amount,None,hint);
                                continue;
                            };
                            let account = &self.quota.config.accounts[index];
                            if self.settings.dabai.hidden_agent_quotas.contains(&account.id) { continue; }
                            let caption = if account.alias.trim().is_empty() { account.provider.name() } else { &account.alias };
                            if let Some(url) = account.official_usage_page() {
                                let action = crate::tr!("前往官方查看", "View on official site");
                                let response = agent_list::balance(ui, Some((account.provider,self.quota.config.relay_icon(account))), caption, action, None, action);
                                if response.interact(egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    self.pending.push(Cmd::OpenUrl(url.into()));
                                }
                                continue;
                            }
                            let snapshot=self.quota.rows.get(&account.id).and_then(|row|row.as_ref().ok());
                            let rings=snapshot.map(|s|s.rings()).unwrap_or_default();
                            let amount=snapshot.and_then(|s|s.credits.as_ref()).map(|cr|crate::jimeng::amount(cr.remaining))
                                .or_else(||self.quota.balance_text(&account.id)).or_else(||{
                                (!rings.is_empty()).then(||rings.iter().take(2).map(|w|w.value_text()).collect::<Vec<_>>().join(" / "))
                            }).unwrap_or_else(||"—".into());
                            let color=crate::quota_ui::accent_colors(&self.quota.config,account)[0];
                            let ring=rings.first().filter(|_|matches!(account.provider,crate::quota::Provider::Codex|crate::quota::Provider::Claude)).map(|w|(w.remaining,color));
                            let mut hints=vec![if account.alias.is_empty(){account.provider.name().to_owned()}else{account.alias.clone()}];
                            hints.extend(rings.iter().map(|w|w.summary()));
                            if snapshot.is_none(){hints.push("暂未取得余额".into());}
                            if self.quota.stale.contains_key(&account.id){hints.push("上次可用读数".into());}
                            agent_list::balance(ui,Some((account.provider,self.quota.config.relay_icon(account))),caption,&amount,ring,&hints.join("\n"));
                        }
                    });
                });
            });
        }
    }
    pub(crate) fn draw_agent(&mut self,c:&Card){
        let height=self.expanded_height();
        if self.desk.connections.is_none(){self.desk.detect_connections();}
        let connections=self.desk.connections.clone().unwrap_or_default();
        if self.desk.setup{
            let mut ui=region(c,"desk-setup",38.0,height-10.0);
            ui.horizontal(|ui|{
                ui.label(heading("工具连接"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    if chip(ui,"返回会话",false).clicked(){self.desk.setup=false;}
                    if chip(ui,"重新检测",false).clicked(){self.desk.detect_connections();self.desk.connection_feedback.clear();}
                });
            });
            ui.add_space(4.0);
            ScrollArea::vertical().id_salt("agent-connections").show(&mut ui,|ui|{
                if connections.iter().any(|(agent,state)|state.connectable()&&self.settings.dabai.enabled(*agent)){
                    if connect_button(ui,"连接已检测工具").clicked(){self.desk.connect_detected(&self.settings.dabai);}
                    ui.add_space(2.0);
                }
                for &(agent,state) in &connections {
                    let enabled=self.settings.dabai.enabled(agent);
                    let label=if enabled{self.desk.receipt(agent,state)}else{"已关闭"};
                    let tint=if !enabled{theme::GRAY}else if self.desk.local_sources.contains(&agent)||self.desk.hook_sources.contains(&agent){GREEN}
                        else if matches!(state,Connection::Partial|Connection::Unreadable){AMBER}else{theme::GRAY};
                    ui.push_id(agent.key(),|ui|ui.horizontal(|ui|{
                        ui.set_min_height(26.0);
                        ui.label(heading(agent.name()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                            if chip(ui,state.action(),state.connectable()).clicked(){self.tool_connection_action(agent,state);}
                            ui.label(small(label,tint));
                        });
                    }));
                    ui.separator();
                }
                let hint=if !self.desk.connection_feedback.is_empty(){&self.desk.connection_feedback}
                    else if self.settings.dabai.local_activity{"Codex、Claude Code 和 WorkBuddy 的本机回复会自动出现。在岛上审批 Codex 请求需在 Codex 中确认 Hooks。"}
                    else{"连接后，新开一个工具会话即可在岛上看到状态。"};
                wrap(ui,hint,11.0,theme::GRAY);
            });
            return;
        }
        let mut ui=region(c,"desk-agent",41.0,height-11.0);
        if self.desk.approvals.is_empty(){
            if let Some(composer)=self.desk.composer.as_mut() {
                let agent=composer.agent;
                let thread=composer.id.clone();
                let target=self.desk.sessions.iter().find(|r|r.event.agent==agent && r.event.session==thread);
                let direct=crate::island_reply::supported(agent)&&crate::island_reply::uuid(&thread);
                let busy=self.desk.sending.is_some();
                let running=target.is_some_and(|r|matches!(r.event.stage,Stage::Running|Stage::Approval));
                let cwd=target.map(|r|r.event.origin.cwd.clone()).unwrap_or_default();
                let mut back=false;
                let mut handoff=false;
                ui.horizontal(|ui|{
                    back=ui.add_enabled(!busy,egui::Button::new("‹ 返回")).clicked();
                    let (badge,_)=ui.allocate_exact_size(egui::Vec2::splat(21.),egui::Sense::hover());
                    agent_list::source_badge(ui,badge.center(),agent,21.);
                    ui.label(heading(format!("回复 {}",agent.name())));
                });
                if self.settings.notification_preview {
                    if let Some(target)=target{if !target.event.origin.title.is_empty(){ui.label(small(&target.event.origin.title,theme::GRAY));}}
                }
                let editor=egui::TextEdit::multiline(&mut composer.draft).id_salt(("compose",agent.key(),&thread))
                    .desired_width(f32::INFINITY).desired_rows(3).char_limit(8000).hint_text("输入回复…");
                let field=ui.add_enabled(!busy,editor);
                if composer.focus {field.request_focus();composer.focus=false;}
                let ready=!busy&&!composer.draft.trim().is_empty();
                let mut send=false;
                ui.horizontal(|ui|{
                    if direct{
                        send=ui.add_enabled(ready && !running,egui::Button::new(if busy{"等待回复…"}else{"发送"})).clicked();
                    }
                    handoff=ui.add_enabled(ready,egui::Button::new("复制并打开原对话")).clicked();
                });
                if !composer.feedback.is_empty(){wrap(&mut ui,&composer.feedback,11.,AMBER);}
                else if running {ui.label(small("当前任务运行中，完成后可发送。",theme::GRAY));}
                let draft=composer.draft.clone();
                if send {self.desk.sending=Some(crate::island_reply::dispatch(agent,thread.clone(),cwd,draft.clone(),ui.ctx().clone()));}
                if handoff {ui.ctx().copy_text(draft);composer.feedback="草稿已复制。".into();self.desk.open_thread(agent,&thread,ui.ctx());}
                if back {self.desk.composer=None;}
                return;
            }
            if let Some(r)=self.desk.replies.iter().find(|r|Some(r.id)==self.desk.reply_selected && self.settings.dabai.enabled(r.agent)){
                let agent=r.agent;
                let session=r.session.clone();
                let selected=r.id;
                let mut back=false;let mut jump=false;let mut compose=false;let mut remove=None;
                self.agent_balances(&mut ui);
                ui.horizontal(|ui|{
                    back=chip(ui,"‹ 会话",false).clicked();
                    let (icon,_)=ui.allocate_exact_size(egui::Vec2::splat(21.),egui::Sense::hover());
                    agent_list::source_badge(ui,icon.center(),agent,21.);
                    ui.label(heading(agent.name()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                        compose=chip(ui,"回复",true).clicked();
                        jump=chip(ui,"原对话",false).clicked();
                    });
                });
                if !self.desk.jump_feedback.is_empty(){wrap(&mut ui,&self.desk.jump_feedback,11.,AMBER);}
                ui.separator();
                let mut replies:Vec<_>=self.desk.replies.iter()
                    .filter(|r|r.agent==agent && r.session==session).collect();
                replies.sort_by_key(|r|(r.id!=selected,std::cmp::Reverse(r.at)));
                ScrollArea::vertical().id_salt(("agent-history",agent.key(),&session,selected)).show(&mut ui,|ui|{
                    for reply in replies {
                        if agent_list::reply_item(ui,reply){remove=Some(reply.id);}
                    }
                });
                if back{self.desk.reply_selected=None;}
                if let Some(id)=remove{self.desk.dismiss_reply(id);}
                if jump{self.desk.open_thread(agent,&session,ui.ctx());}
                if compose{self.desk.begin_reply(agent,session);}
                return;
            }
        }
        let count=self.desk.answered_sessions().filter(|(s,_,_)|self.settings.dabai.enabled(s.event.agent)).count();
        let header=c.shifted(0.,HEADER);
        header.card_heading("AI 会话");
        if count>0{header.centered_text(28.,19.,&format!("{count} 个对话"),10.5,theme::W::Regular,theme::GRAY,crate::paint::H::Left);}
        if header.card_action(crate::paint::island_frame::END-65.,65.,"agent-connect","接入工具",true,false){self.desk.setup=true;self.desk.detect_connections();}
        ui.add_space(26.);
        let can_read = self.desk.replies.iter().any(|r| self.desk.dismissed.unread(r.agent, &r.session, r.at));
        let can_clear = !self.desk.replies.is_empty();
        let action = inbox_toolbar(&mut ui, "agent-actions", can_read, can_clear, |left| self.agent_balances(left));
        let clear=action==Some(InboxAction::Clear);
        if action==Some(InboxAction::Read) || (clear && count==0) {self.desk.read_all_agents(clear);}
        let dissolving=crate::visual::emission::clearing(&ui,!self.desk.replies.is_empty() || !self.desk.approvals.is_empty());
        ui.add_space(3.0);
        if !self.desk.approvals.is_empty(){
            let mut choice=None;let mut selected=self.desk.approval;
            let a=self.desk.approvals.iter().find(|a|Some(a.id)==selected).unwrap_or(&self.desk.approvals[0]);
            let id=a.id;let ev=&a.delivery.event;
            ui.horizontal(|ui|{ui.label(heading(format!("{} · {}",ev.agent.name(),ev.activity)));ui.label(small("请求本次授权",AMBER));});
            ui.label(small(format!("{} · {}",ev.workspace,ev.session),theme::GRAY));
            egui::Frame::new().inner_margin(7).show(&mut ui,|ui|{
                ui.set_width((ui.available_width()-1.0).max(20.0));
                ScrollArea::vertical().id_salt(("approval-details",id)).max_height(71.0).show(ui,|ui|{
                    ui.add(egui::Label::new(RichText::new(request_text(&ev.details)).monospace().size(12.0).color(theme::WHITE)).wrap());
                });
            });
            ui.horizontal(|ui|{
                if self.desk.approvals.len()>1&&chip(ui,&format!("切换请求 · {}",self.desk.approvals.len()),false).clicked(){
                    let index=self.desk.approvals.iter().position(|a|a.id==id).unwrap_or(0);selected=Some(self.desk.approvals[(index+1)%self.desk.approvals.len()].id);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{ui.push_id(id,|ui|{
                    if ui.add(egui::Button::new(small("允许本次",Color32::from_rgb(14,45,34))).fill(GREEN).corner_radius(7.0)).clicked(){choice=Some(true);}
                    if chip(ui,"拒绝",false).clicked(){choice=Some(false);}
                });});
            });
            self.desk.approval=selected;
            if let Some(allow)=choice{self.desk.decide(id,allow);}
            ui.separator();
        }
        if self.settings.dabai.doubao {
            let desktop=self.desk.inbox.iter().find(|m|m.unread && !m.quiet && matches!(m.source.trim().to_ascii_lowercase().as_str(),"doubao"|"豆包"|"豆包电脑版")).map(|m|m.id);
            if let Some(id)=desktop{if chip(&mut ui,"豆包 · 查看桌面通知",false).clicked(){self.desk.select_message(id);self.desk.mark_read(id);}}
        }
        if count==0 {
            if dissolving || !self.desk.approvals.is_empty() {return;}
            let detected:Vec<_>=connections.iter().filter(|(a,s)|s.connectable()&&self.settings.dabai.enabled(*a)).map(|(a,_)|a.name()).collect();
            let configured=connections.iter().any(|(a,s)|*s==Connection::Configured&&self.settings.dabai.enabled(*a));
            ui.add_space((c.pos(0.,102.).y-ui.next_widget_position().y).max(3.));
            ui.vertical_centered(|ui|{
            ui.spacing_mut().item_spacing.y=6.;
            if !detected.is_empty(){
                ui.label(heading("连接你的 AI 工具"));
                wrap(ui,&format!("已检测到 {}",detected.join("、")),11.5,theme::GRAY);
                ui.add_space(3.0);
                if connect_button(ui,"连接已检测工具").clicked(){self.desk.connect_detected(&self.settings.dabai);}
            }else if configured{
                ui.label(heading("等待最终答复"));
                if self.desk.connection_feedback.is_empty(){
                    wrap(ui,"已连接工具的主对话完成后，最终答复会显示在这里。",11.5,theme::GRAY);
                }
            }else{
                ui.label(heading("连接你的 AI 工具"));
                wrap(ui,"选择常用的工具，在岛上接收主对话的最终答复。",11.5,theme::GRAY);
                if connect_button(ui,"选择工具").clicked(){self.desk.setup=true;}
            }
            if !self.desk.connection_feedback.is_empty(){wrap(ui,&self.desk.connection_feedback,11.0,ACCENT);}
            });
        }else{
            if !self.desk.jump_feedback.is_empty(){wrap(&mut ui,&self.desk.jump_feedback,11.,AMBER);}
            let mut selected_reply=None;
            let mut jump=None;
            let mut compose=None;
            let mut delete=None;
            let marker=crate::skin_paint::shape_count(ui.ctx(),ui.layer_id());
            let list=ScrollArea::vertical().id_salt("desk-sessions").show(&mut ui,|ui|{
                let mut rows:Vec<_>=self.desk.answered_sessions().filter(|(s,_,_)|self.settings.dabai.enabled(s.event.agent)).collect();
                if self.settings.dabai.first_seen_sort {
                    rows.sort_by_key(|(s,_,_)|s.first);
                } else {
                    rows.sort_by_key(|(row, latest, _)| {
                        let read = self.settings.dabai.status_first && !self.desk.dismissed.unread(row.event.agent, &row.event.session, latest.at);
                        (read,std::cmp::Reverse(latest.at))
                    });
                }
                let group=self.settings.dabai.group_sessions;
                let group_name=|row:&crate::capsule_desk::Session| match group {
                    1=>row.event.agent.name().to_owned(),
                    2 if row.event.workspace.is_empty()=>"其他项目".into(),
                    2=>row.event.workspace.clone(),
                    _=>String::new(),
                };
                if group!=0{rows.sort_by_key(|(row,_,_)|group_name(row));}
                let mut last=None;
                for (row,latest,count) in rows{
                    if group!=0 {
                        let name=group_name(row);
                        if last.as_ref()!=Some(&name){ui.add_space(3.0);ui.label(small(&name,ACCENT));last=Some(name);}
                    }
                    let e=&row.event;
                    let unread=self.desk.dismissed.unread(e.agent,&e.session,latest.at);
                    match agent_list::row(ui,row,latest,count,unread){
                        Some(agent_list::Action::Open)=>jump=Some((e.agent,e.session.clone())),
                        Some(agent_list::Action::History(id))=>selected_reply=Some(id),
                        Some(agent_list::Action::Reply)=>compose=Some((e.agent,e.session.clone())),
                        Some(agent_list::Action::Delete)=>delete=Some((e.agent,e.session.clone())),
                        None=>{}
                    }
                }
            });
            if clear {
                if self.desk.approvals.is_empty() && crate::visual::emission::start_clear(&ui,marker,list.inner_rect){
                    self.desk.clearing_surface=Some((View::Agent,height,self.t+crate::visual::emission::CLEAR_TIME));
                }
                self.desk.read_all_agents(true);
                return;
            }
            if let Some((agent,id))=delete{self.desk.dismiss_thread(agent,&id);}
            if let Some((agent,id))=compose{self.desk.begin_reply(agent,id);}
            if let Some(id)=selected_reply{
                if let Some(reply)=self.desk.replies.iter().find(|r|r.id==id) {
                    let (agent,session)=(reply.agent,reply.session.clone());
                    self.desk.read_agent_thread(agent,&session);
                }
                self.desk.jump_feedback.clear();self.desk.select_reply(id);
            }
            if let Some((agent,id))=jump{self.desk.read_agent_thread(agent,&id);self.desk.open_thread(agent,&id,ui.ctx());}
        }
    }
    pub(crate) fn draw_messages(&mut self,c:&Card,cmds:&mut Vec<Cmd>){
        let h=self.expanded_height();
        // Keep filter chips and actions clear of the centred card title, even
        // when every source is enabled and the strip scrolls horizontally.
        let top=if self.desk.selected.is_none(){HEADER+37.}else{37.};
        let mut ui=region(c,"desk-inbox",top,h-11.0);
        if self.desk.selected.is_none(){c.shifted(0.,HEADER).card_heading("消息");}
        if let Some(msg)=self.desk.inbox.iter().find(|m|Some(m.id)==self.desk.selected).cloned(){
            let mut open=false;
            ui.horizontal(|ui|{
                if chip(ui,"‹ 消息",false).clicked(){self.desk.selected=None;self.desk.message_focus=None;if let Some(m)=self.desk.inbox.iter_mut().find(|m|m.id==msg.id){m.unread=false;}}
                crate::message_source::glyph(ui,crate::message_source::message_source(&msg),&msg.source,18.);
                ui.label(small(&msg.source,ACCENT));ui.label(small(&msg.time,theme::DIM));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    let (_,bytes)=crate::desk_icons::svg("arrow-up-right");
                    let size=egui::vec2(15.0,15.0);
                    let arrow=egui::Image::from_bytes("bytes://desk/open-conversation.svg",bytes).fit_to_exact_size(size);
                    let button=ui.add(egui::Button::new("").frame(false).min_size(egui::vec2(25.0,22.0))).on_hover_text("打开原会话");
                    button.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,ui.is_enabled(),"打开原会话"));
                    if let Ok(egui::load::TexturePoll::Ready{texture})=arrow.load_for_size(ui.ctx(),size){
                        crate::skin_paint::mark_monochrome(texture.id);
                        ui.painter().image(texture.id,egui::Rect::from_center_size(button.rect.center(),size),egui::Rect::from_min_max(egui::Pos2::ZERO,egui::pos2(1.0,1.0)),theme::GRAY);
                    }
                    open=button.clicked();
                });
            });
            ui.add_space(3.0);
            ui.add(egui::Label::new(heading("收到一条新消息")).truncate());
            ui.horizontal(|ui|{
                if ui.link("到来源应用查看").clicked(){open=true;}
                if !msg.group.is_empty(){
                    let quiet=self.desk.muted.contains(&msg.group);
                    if chip(ui,if quiet{"已免打扰"}else{"免打扰"},quiet).on_hover_text("此会话只在通知标记为 @我 时提醒").clicked(){
                        self.desk.toggle_mute(&msg.group);
                    }
                }
            });
            ui.horizontal(|ui|{
                if !self.desk.feedback.is_empty(){ui.add(egui::Label::new(small(&self.desk.feedback,theme::GRAY)).truncate());}
            });
            if open {self.activate_message(msg,cmds,c.ui.ctx());}
            return;
        }
        use crate::message_source::{Source,filter_button,message_source};
        let enabled:Vec<_>=Source::all().filter(|s|s.enabled(&self.settings)).collect();
        if self.desk.source.as_deref().and_then(|name|Source::identify(name,name)).is_some_and(|s|!enabled.contains(&s)){
            self.desk.source=None;
        }
        let mut others:Vec<_>=self.desk.inbox.iter().filter(|m|message_source(m).is_none()).map(|m|m.source.as_str()).collect();
        others.sort_unstable();others.dedup();
        let can_read = self.desk.inbox.iter().any(|m| m.unread);
        let can_clear = !self.desk.inbox.is_empty();
        let action = inbox_toolbar(&mut ui, "message-actions", can_read, can_clear, |left| {
            ScrollArea::horizontal().id_salt("desk-sources").auto_shrink([false, true]).show(left, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    if crate::message_source::text_filter(ui, "全部", self.desk.source.is_none()) {
                        self.desk.source = None;
                    }
                    for source in &enabled {
                        let unread = self.desk.inbox.iter().filter(|m| m.unread && message_source(m)==Some(*source)).count();
                        if filter_button(ui, *source, unread, self.desk.source.as_deref()==Some(source.name())) {
                            self.desk.source = Some(source.name().into());
                        }
                    }
                    for name in others {
                        if crate::message_source::text_filter(ui, name, self.desk.source.as_deref()==Some(name)) {
                            self.desk.source = Some(name.into());
                        }
                    }
                });
            });
        });
        let clear=action==Some(InboxAction::Clear);
        if action==Some(InboxAction::Read){self.desk.read_all_messages();}
        if action.is_some(){self.dabai.peek=None;}
        ui.add_space(4.0);
        let dissolving=crate::visual::emission::clearing(&ui,!self.desk.inbox.is_empty());
        let filter=self.desk.source.clone();
        let matches=|m:&crate::capsule_desk::Message|message_source(m).is_none_or(|s|enabled.contains(&s))&&filter.as_deref().is_none_or(|name|m.source==name);
        let has_rows=self.desk.inbox.iter().any(matches);
        if filter.as_deref()==Some("邮件") && chip(&mut ui,"打开收件箱",false).clicked(){self.show_page(5);}
        if !has_rows{
            if clear {self.desk.clear_inbox();}
            if dissolving{return;}
            let title = if let Some(name)=&filter {format!("{name}暂无新消息")} else {"尚无新消息".into()};
            let y=(h+HEADER+66.0)*0.5;
            c.empty_state(y,"messages-square",GREEN,&title,"");
            let (action,button)=crate::paint::capsule(c,162.5,y+17.,94.,26.,"message-preferences",theme::BTN,theme::BTN_HOVER);
            button.centered_text(209.5,y+30.,"通知设置",11.5,theme::W::Semibold,GREEN,crate::paint::H::Center);
            if action.clicked(){self.settings_tab=6;self.open_settings();}
            return;
        }
        let mut clicked=None;
        let mut launch=None;
        let marker=crate::skin_paint::shape_count(ui.ctx(),ui.layer_id());
        let list=ScrollArea::vertical().id_salt("desk-inbox-list").show(&mut ui,|ui|{
            for m in self.desk.inbox.iter().filter(|m|matches(m)){
                let card=egui::Frame::new().inner_margin(egui::Margin::symmetric(4,5)).show(ui,|ui|{
                    ui.set_min_width((ui.available_width()-2.0).max(10.0));
                    ui.horizontal(|ui|{
                        crate::message_source::glyph(ui,message_source(m),&m.source,23.);
                        let width = (ui.available_width()-96.).clamp(30.,175.);
                        ui.allocate_ui_with_layout(egui::vec2(width,29.), egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 0.;
                            ui.add(egui::Label::new(heading(&m.source)).truncate());
                            ui.label(small(if m.unread { "未读" } else { "已读" }, if m.unread { ACCENT } else { theme::DIM }));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                            if chip(ui,"详情",false).on_hover_text("查看这条提醒").clicked(){clicked=Some(m.id);}
                            ui.label(small(&m.time,theme::DIM));
                        });});
                });
                ui.painter().hline(card.response.rect.x_range(), card.response.rect.bottom(), egui::Stroke::new(0.5, theme::DIM.gamma_multiply(0.35)));
                let mut body=card.response.rect;body.set_right(body.right()-42.0);
                if ui.interact(body,ui.id().with(("message",m.id)),egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked(){launch=Some(m.clone());}
            }
        });
        if clear {
            if crate::visual::emission::start_clear(&ui,marker,list.inner_rect){
                self.desk.clearing_surface=Some((View::Messages,h,self.t+crate::visual::emission::CLEAR_TIME));
            }
            self.desk.clear_inbox();
            return;
        }
        if let Some(id)=clicked{self.desk.select_message(id);if let Some(m)=self.desk.inbox.iter_mut().find(|m|m.id==id){m.unread=false;}}
        if let Some(m)=launch{self.desk.select_message(m.id);self.activate_message(m,cmds,c.ui.ctx());}
    }
    fn activate_message(&mut self,m:crate::capsule_desk::Message,_cmds:&mut Vec<Cmd>,ctx:&egui::Context){
        if let Some(row)=self.desk.inbox.iter_mut().find(|r|r.id==m.id){row.unread=false;}self.desk.message_focus=None;
        match m.target{
            Target::Mail(account,uid)=>{
                if let Some(item)=self.mail.recent.iter().find(|i|i.uid==uid&&i.account==account).cloned(){self.show_page(5);self.mail_open(&item);}
                else{self.desk.feedback="该邮件已从收件箱移除".into();}
            }
            #[cfg(windows)]
            Target::Windows{app_id,client,unread,chat}=>{
                if self.desk.activation.is_some(){return;}
                self.desk.feedback="正在定位…".into();let (tx,rx)=std::sync::mpsc::channel();self.desk.activation=Some(rx);
                let ctx=ctx.clone();std::thread::spawn(move||{let _=tx.send(crate::conversation::open(&app_id,client,unread,m.process_start,&chat));ctx.request_repaint();});
            }
            #[cfg(not(windows))] _=>{}
        }
    }
}
