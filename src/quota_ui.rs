//! 同心额度环、账号选择及账号设置。
use crate::{app::{App,Cmd},extras::{settings_control_row},paint::{Card,H},quota::{self,Accent,Account,Amount,Config,Provider,RelayIcon,Snapshot},theme::{self,W}};
#[cfg(all(windows, feature = "sdk-material"))]
use crate::material::ControlRole;
use eframe::egui::{self,Color32};
use std::collections::{HashMap,HashSet};
use crate::quota::{QuotaSource, SourceList};

mod settings_rows;
mod relay_card;
mod connect_api;
mod readings;
mod connections;
mod identity;
mod meters;
mod labels;
mod account_details;
mod workbuddy;
mod alerts;
fn from_wallet_image(s:&Snapshot)->bool {s.plan=="钱包截图"}
mod dialog;
pub(crate) use labels::side_amount;
use labels::{antigravity_status,quota_summary,reset_text,snapshot_details};
use meters::{codex_ring_colors,codex_rings,ring};
#[cfg(test)]
use meters::quota_rings;
pub(crate) use identity::{accent_colors,relay_logo_texture};
use identity::{account_logo,deepseek_badge,color_picker,logo};
#[cfg(test)]
use identity::{logo_texture,keeps_brand_color,deepseek_badge_svg};
use settings_rows::official_action;

fn claude_local_notice()->&'static str {
    crate::tr!("Claude Code 可授权状态栏输出额度。Claude 桌面版和网页版可在官方账户页面查看。", "Claude Code can report usage through its status line. Desktop and web users can view usage on their official account page.")
}

#[derive(Default)]
pub(crate) struct State {
    cache_path:Option<std::path::PathBuf>,
    pub config:Config,pub rows:HashMap<String,Result<Snapshot,String>>,pub busy:HashSet<String>,
    pub provider:Provider,pub alias:String,pub source:String,pub note:String,
    pub relay_manual:bool,
    pub relay_user_token:bool,pub relay_user_id:String,
    pub relay_script:String,pub relay_access_token:String,
    pub connect_open:bool,pub connect_target:Option<String>,
    pub jimeng_login:Option<crate::jimeng::Login>,
    pub(crate) workbuddy_connecting:Option<quota::workbuddy::Connect>,
    workbuddy_other:HashMap<String,readings::WalletRecord>,
    rules: alerts::Rules,
    active_levels: HashMap<String,u32>,
    pub deepseek_connecting:Option<quota::deepseek::Connect>,pub deepseek_key:String,
    pub api_connecting:Option<quota::api::Connect>,pub api_key:String,
    pub detail_account:Option<String>,
    pub kimi_handshake:String,
    pub stale:HashMap<String,String>,
}
pub(crate) fn bar_tooltip(response:egui::Response,text:String)->egui::Response{
    if text.trim().is_empty() || !response.enabled() || !response.hovered() {return response;}
    let ctx=&response.ctx;
    let style=ctx.style();
    let wait=ctx.input(|i|{
        if i.pointer.any_down(){return None;}
        Some(style.interaction.tooltip_delay-i.pointer.time_since_last_movement()
            .min(i.pointer.time_since_last_click()).min(i.time_since_last_scroll()))
    });
    let Some(wait)=wait else{return response;};
    if wait>0.0 {ctx.request_repaint_after_secs(wait);return response;}
    let frame=egui::Frame::popup(&style);
    let bounds=ctx.screen_rect().shrink(2.0);
    let padding=frame.total_margin().sum();
    let wrap=style.spacing.tooltip_width.min((bounds.width()-padding.x).max(1.0));
    let foreground=style.visuals.text_color();
    let text=ctx.fonts(|f|f.layout(text,egui::TextStyle::Body.resolve(&style),foreground,wrap));
    let size=text.size()+padding;
    let anchor=ctx.layer_transform_to_global(response.layer_id).map_or(response.rect,|t|t*response.rect);
    let x=anchor.left().clamp(bounds.left(),(bounds.right()-size.x).max(bounds.left()));
    let y=if anchor.bottom()+4.+size.y<=bounds.bottom(){anchor.bottom()+4.}
        else{(anchor.top()-size.y-4.).max(bounds.top())};
    // Native clipping tracks Tooltip areas. Lay out this read-only bubble before registering the
    // area so its first frame cannot cover the control beneath the cursor.
    egui::Area::new(response.id.with("bar-hint")).order(egui::Order::Tooltip).interactable(false)
        .movable(false).constrain(false).default_size(size).fixed_pos(egui::pos2(x,y)).show(ctx,|ui|{
            frame.show(ui,|ui|{
                let (rect,_)=ui.allocate_exact_size(text.size(),egui::Sense::hover());
                ui.painter().galley(rect.min,text,foreground);
            });
        });
    response
}
/// The supplied app icon has an opaque square background. Mask the original pixels once
/// on upload so its circular silhouette is identical on the resident bar and Agent page.
fn jimeng_image()->Option<egui::ColorImage>{
    let mut image=image::load_from_memory(include_bytes!("../assets/ai-icons/jimeng.png")).ok()?.to_rgba8();
    let (w,h)=image.dimensions();
    let radius=w.min(h) as f32/2.;
    for (x,y,pixel) in image.enumerate_pixels_mut(){
        let dx=x as f32+0.5-w as f32/2.;
        let dy=y as f32+0.5-h as f32/2.;
        let coverage=(radius+0.5-dx.hypot(dy)).clamp(0.,1.);
        pixel[3]=(pixel[3] as f32*coverage).round() as u8;
    }
    Some(egui::ColorImage::from_rgba_unmultiplied([w as usize,h as usize],image.as_raw()))
}
pub(crate) fn jimeng_texture(ctx:&egui::Context)->Option<egui::TextureHandle>{
    let key=egui::Id::new("jimeng-circular-logo");
    if let Some(texture)=ctx.data(|d|d.get_temp(key)){return Some(texture);}
    let texture=ctx.load_texture("jimeng-circular-logo",jimeng_image()?,egui::TextureOptions::LINEAR);
    crate::skin_paint::mark_colored(texture.id());
    ctx.data_mut(|d|d.insert_temp(key,texture.clone()));
    Some(texture)
}

fn connection_group(provider:Provider)->Provider{
    if provider==Provider::ZCode{Provider::Glm}else if provider.relay(){Provider::NewApi}else{provider}
}
fn connection_name(provider:Provider)->&'static str{
    match connection_group(provider){Provider::Glm=>"GLM / ZCode",Provider::NewApi=>crate::tr!("中转站", "API relay"),other=>other.display_name()}
}
/// The animated panel origin can approach a half-pixel from either side.
pub(crate) fn resident_logo_rect(center:egui::Pos2, size:f32, pixels_per_point:f32)->egui::Rect {
    let pixels=(size*pixels_per_point).round().max(1.0);
    let corner=|coordinate:f32| {
        let physical=(f64::from(coordinate)*f64::from(pixels_per_point)*64.0).round()/64.0;
        ((physical-f64::from(pixels)*0.5).round()/f64::from(pixels_per_point)) as f32
    };
    egui::Rect::from_min_size(egui::pos2(corner(center.x),corner(center.y)),egui::Vec2::splat(pixels/pixels_per_point))
}

impl App {
    fn points_badge(&self, account:&Account)->bool {
        matches!(account.provider,Provider::Jimeng|Provider::WorkBuddy) || self.quota.rows.get(&account.id).and_then(|r|r.as_ref().ok()).and_then(alerts::reading).is_some_and(|(unit,_)|unit==alerts::Unit::Points)
    }
    fn quota_ring_colors(&self,a:&Account,snapshot:Option<&Snapshot>)->[Color32;2] {
        let mut colors = accent_colors(&self.quota.config, a);
        if a.provider == Provider::Codex {
            colors = codex_ring_colors(colors[0]);
        }
        if let Some(s) = snapshot {
            for (color, window) in colors.iter_mut().zip(s.rings()) {
                let (unit, value) = window.amount.as_ref().map_or(
                    (alerts::Unit::Percent, f64::from(window.remaining)),
                    |amount| (alerts::Unit::Points, amount.remaining),
                );
                *color = self.quota.rules.color(unit, value, *color);
            }
        }
        colors
    }
    pub(crate) fn observe_jimeng_points(&mut self,value:f64) {
        if let Some(message)=self.quota.rules.observe(&mut self.quota.active_levels,"jimeng","即梦",alerts::Unit::Points,value) {self.notify_below(message);}
    }
    pub(crate) fn draw_points_badge(&self,c:&Card,x:f32,y:f32,account:Option<&Account>,value:Option<f64>) {
        let brand=account.map_or_else(||self.quota.rules.jimeng_color(),|a|accent_colors(&self.quota.config,a)[0]);
        let ink=value.map_or(brand,|v|self.quota.rules.color(alerts::Unit::Points,v,brand));
        let stroke = crate::paint::RESIDENT_RING_STROKE;
        c.ring_centered(x,y,(crate::paint::RESIDENT_RING_SIZE-stroke)*0.5,stroke,ink);
        let id=if let Some(a)=account {
            account_logo(c,a.provider,self.quota.config.relay_icon(a),x,y-6.1,7.);
            a.id.as_str()
        } else {
            if let Some(texture)=jimeng_texture(c.ui.ctx()){
                c.painter.image(texture.id(),resident_logo_rect(c.pos(x,y-6.1),7.*c.s,c.ui.ctx().pixels_per_point()),egui::Rect::from_min_max(egui::Pos2::ZERO,egui::pos2(1.,1.)),Color32::WHITE);
            }
            "jimeng"
        };
        let text = match value {
            Some(v) if v.is_finite() && v >= 1e15 => format!("{v:.0e}"),
            Some(v) => resident_points(v),
            None => "—".into(),
        };
        let inner_radius = crate::paint::RESIDENT_RING_SIZE * 0.5 - stroke;
        c.rolling(("jino-points", id)).points_ring_label(x, y, inner_radius, &text, theme::WHITE);
    }
    fn quota_badge_skin(&self)->crate::model::Skin {
        use crate::model::Skin;
        if !self.glassy() { return self.effective_skin(); }
        if self.island_palette().is_some_and(|palette|palette.glass_chrome) {Skin::GlassLight}else{Skin::GlassDark}
    }
    pub fn quota_config(&self)->&Config{&self.quota.config}
    pub fn quota_pending(&mut self,accounts:&[Account]){self.quota.busy.extend(accounts.iter().filter(|a|a.can_refresh()).map(|a|a.id.clone()));}
    pub fn quota_event(&mut self,event:quota::Event){let id=event.id.clone();
        let value=event.result.as_ref().ok().filter(|s| !from_wallet_image(s)).and_then(alerts::reading);
        self.quota.receive(event);
        if let Some((unit,n))=value {
            if let Some(row)=self.quota.config.accounts.iter().find(|r|r.enabled && r.id==id) {
                if !self.quota.stale.contains_key(&id) {
                    let label=row.provider.display_name();
                    if let Some(message)=self.quota.rules.observe(&mut self.quota.active_levels,&id,label,unit,n) {self.notify_below(message);}
                }
            }
        }}
    pub fn quota_set_source(&mut self,path:std::path::PathBuf){self.quota.source=path.to_string_lossy().into_owned();}
    pub(crate) fn jimeng_on_bar(&self)->bool{
        self.settings.dabai.jimeng_pinned && self.settings.dabai.jimeng_enabled && self.settings.visible_pages[6] &&
            !self.settings.minimal && self.notification_bell().is_none()
    }
    pub(crate) fn quota_bar_sources(&self) -> Vec<QuotaSource> {
        let jimeng = self.jimeng_on_bar();
        if !self.account_pins_visible() {
            return jimeng.then_some(QuotaSource::Jimeng).into_iter().collect();
        }
        self.quota.config.sources(SourceList::Pinned, jimeng)
    }
    fn account_pins_visible(&self) -> bool {
        self.quota.config.enabled && self.quota.config.compact && self.settings.visible_pages[6] && !self.settings.minimal && self.notification_bell().is_none()
    }
    pub(crate) fn bar_quota_count(&self) -> usize {
        let accounts = if self.account_pins_visible() { self.quota.config.accounts.iter().filter(|a| a.enabled && a.pinned).count() } else { 0 };
        accounts + usize::from(self.jimeng_on_bar())
    }
    #[cfg(test)]
    pub(crate) fn quota_bar_indices(&self) -> Vec<usize> {
        self.quota_bar_sources().into_iter().filter_map(|source| match source {
            QuotaSource::Account(i) => Some(i), QuotaSource::Jimeng => None,
        }).collect()
    }
    /// Both layout and paint use the visible ring/logo edge. A points label is
    /// right-aligned within its own allocation so a shortened value only changes
    /// whitespace inside the group, never between it and its neighbor.
    pub(crate) fn fit_resident_quotas(&self,ctx:&egui::Context,layout:&mut crate::bar_layout::Layout){
        for (position, source) in self.quota_bar_sources().into_iter().enumerate() {
            layout.set_quota_width(position, self.resident_quota_width(ctx, source));
        }
    }
    pub(crate) fn resident_quota_width(&self, ctx: &egui::Context, source: QuotaSource) -> f32 {
        let value = || crate::paint::resident_width(ctx, "00.0k");
        let QuotaSource::Account(i) = source else { return crate::paint::RESIDENT_RING_SIZE };
        let account = &self.quota.config.accounts[i];
        if self.points_badge(account) {return crate::paint::RESIDENT_RING_SIZE;}
        let ring = crate::paint::RESIDENT_RING_SIZE;
        if account.official_usage_page().is_some() { return ring; }
        let icon = if account.provider == Provider::DeepSeek { 17. } else if account.provider.balance() { 16. } else { ring };
        let tail = self.quota.tail_text(&account.id).map(|text| crate::paint::resident_width(ctx, &text))
            .or_else(|| (account.provider.balance() && self.quota.balance_loading(account)).then(value));
        icon + tail.map_or(0., |width| width + 3.)
    }
    pub(crate) fn draw_quota_bar(&mut self,c:&Card,cx:f32,layout:&crate::bar_layout::Layout){
        let mut chosen = None;
        for (position, source) in self.quota_bar_sources().into_iter().enumerate() {
            let slot=crate::bar_layout::quota_slot(position);
            let Some(center)=layout.x.get(slot).copied().flatten() else{continue;};
            let alpha=layout.pet_clearance(slot);
            let faded=c.faded(alpha);let faded=if alpha<0.8{faded.ghost()}else{faded};let c=&faded;
            if let Some(id) = self.draw_resident_quota_item(c, source, cx + center, layout.widths[slot]) {
                chosen = Some(id);
            }
        }
        if let Some(id)=chosen{
            self.dabai.jimeng.selected=false;
            self.quota.config.selected=id;self.quota.config.save();self.show_page(6);
        }
    }
    pub(crate) fn draw_resident_quota_item(&mut self, c: &Card, source: QuotaSource, center: f32, width: f32) -> Option<String> {
        let mut chosen = None;
        let left = center - width / 2.;
        let right=left+width;
        let QuotaSource::Account(i) = source else {
            self.draw_points_badge(c,center,15.,None,self.dabai.jimeng.balance);
            let tip=self.dabai.jimeng.balance.map(crate::jimeng::amount).unwrap_or_else(||"待更新".into());
            if bar_tooltip(c.hit(left,1.0,width,28.0,"jimeng-pin"),format!("即梦积分 · {tip}")).clicked(){
                self.dabai.jimeng.selected=true;self.show_page(6);
            }
            return chosen;
        };
        let a = &self.quota.config.accounts[i];
        if a.official_usage_page().is_some() {
            account_logo(c, a.provider, self.quota.config.relay_icon(a), left + width/2.0, 15.0, 18.0);
            if bar_tooltip(c.hit(left-2.0,1.0,width+4.0,28.0,("quota-pin",&a.id)), format!("{} · {}", a.provider.display_name(), official_action())).clicked() {
                chosen = Some(a.id.clone());
            }
            return chosen;
        }
        let snapshot=self.quota.rows.get(&a.id).and_then(|r|r.as_ref().ok());
        if self.points_badge(a) {
            self.draw_points_badge(c,center,15.,Some(a),snapshot.and_then(alerts::reading).map(|v|v.1));
            if bar_tooltip(c.hit(left-2.,1.,width+4.,28.,("quota-pin",&a.id)),self.quota_ring_summary(a,snapshot)).clicked(){chosen=Some(a.id.clone());}
            return chosen;
        }
        if a.provider.balance(){
            let icon_x=left+if a.provider==Provider::DeepSeek{8.5}else{8.};
            if a.provider!=Provider::DeepSeek{account_logo(c,a.provider,self.quota.config.relay_icon(a),icon_x,15.0,16.0);}else{deepseek_badge(c,self.quota_badge_skin(),icon_x,15.0,17.0);}
            let loading=self.quota.balance_loading(a);let stale=self.quota.stale.contains_key(&a.id);
            if stale||(!loading&&snapshot.is_none()){
                c.circle(icon_x+9.0,24.0,3.8,Color32::BLACK);
                c.circle(icon_x+9.0,24.0,2.5,Color32::from_rgb(240,165,84));
            }
            if let Some(text)=self.quota.resident_balance(&a.id){
                    let wallet=snapshot.and_then(|s|s.wallet.as_ref());
                    let color=if stale{theme::GRAY}else if wallet.is_some_and(|w|!w.available||w.primary().total<=0.0){Color32::from_rgb(255,166,77)}else{theme::WHITE};
                    c.rolling(("resident-quota-balance", &a.id)).resident_value(right,crate::paint::RESIDENT_CENTER_Y,&text,color,H::Right);
                }else if loading{
                    let active=(self.t*3.0) as usize%3;
                    for dot in 0..3{c.circle(icon_x+20.0+dot as f32*5.0,15.0,1.65,theme::GRAY.gamma_multiply(if dot==active{1.0}else{0.35}));}
                    c.ui.ctx().request_repaint_after(std::time::Duration::from_millis(160));
                }
            if c.hit(left-2.,1.0,width+4.,28.0,("quota-pin",&a.id)).clicked(){chosen=Some(a.id.clone());}return chosen;
        }
        // 有具体点数的额度（如 Kiro）在环右侧跟一段剩余点数，与余额类的排布一致。
        let size=crate::paint::RESIDENT_RING_SIZE;
        let x=left+size/2.;
        ring(c,a,snapshot,x,15.0,size,self.quota_ring_colors(a,snapshot));
        if let Some(text)=self.quota.tail_text(&a.id){let stale=self.quota.stale.contains_key(&a.id);
            c.rolling(("resident-quota-remaining", &a.id)).resident_value(right,crate::paint::RESIDENT_CENTER_Y,&text,if stale{theme::GRAY}else{theme::WHITE},H::Right);}
        let mut same=self.quota.config.accounts.iter().filter(|other|other.provider==a.provider && other.enabled);
        if same.clone().count()>1{let n=same.position(|other|other.id==a.id).unwrap_or(0)+1;c.circle(x+10.0,24.0,4.5,Color32::from_gray(225));c.text(x+10.0,26.8,&n.to_string(),6.5,W::Bold,Color32::BLACK,H::Center);}
        let summary=self.quota_ring_summary(a,snapshot);
        if bar_tooltip(c.hit(left-2.,1.0,width+4.,28.0,("quota-pin",&a.id)),format!("{} · {}\n{}",a.provider.display_name(),a.alias,summary)).clicked(){chosen=Some(a.id.clone());}
        chosen
    }
    pub(crate) fn quota_page_tint(&self)->Color32{
        if self.dabai.jimeng.selected{return crate::jimeng::BRAND;}
        self.quota.config.selected_index().and_then(|i|self.quota.config.accounts.get(i))
            .map_or(crate::jimeng::BRAND,|a|accent_colors(&self.quota.config,a)[0])
    }
    pub(crate) fn page_quota(&mut self,c:&Card,header:&Card){
        let page_link = (!self.dabai.jimeng.selected).then(|| self.quota.config.selected_index())
            .flatten().and_then(|i| self.quota.config.accounts[i].official_usage_page());
        if page_link.is_none() {
            if header.card_action(crate::paint::island_frame::AUX-23.,46.,"quota-refresh",if self.quota.busy.is_empty(){crate::tr!("刷新","Refresh")}else{crate::tr!("更新中","Updating")},true,false){
                if (self.dabai.jimeng.selected || self.quota.config.selected_index().is_none()) && self.settings.dabai.jimeng_enabled{self.refresh_jimeng(c.ui.ctx());}else{self.pending.push(Cmd::QuotaRefresh);}
            }

        }
        let sources = self.quota.config.sources(SourceList::Enabled, !self.settings.dabai.jimeng_hidden);
        if sources.is_empty(){
            c.centered_text(209.5,78.,"还没有启用的额度账号",13.,W::Semibold,theme::GRAY,H::Center);
            c.centered_text(209.5,113.,"添加账号",12.,W::Semibold,crate::jimeng::BRAND,H::Center);
            if c.hit(155.,96.,109.,34.,"add-quota").clicked(){self.open_feature_settings(6);}
            return;
        }
        let selected = if self.dabai.jimeng.selected { QuotaSource::Jimeng } else {
            self.quota.config.selected_index().map_or(QuotaSource::Jimeng, QuotaSource::Account)
        };
        let pos = sources.iter().position(|&source| source == selected).unwrap_or(0);
        let capacity=4;
        let start=pos/capacity*capacity;
        let columns=(sources.len()-start).min(capacity);
        let pitch=(336. / columns as f32).min(106.);
        let start_x=209.5-pitch*columns as f32/2.;
        let mut picked=None;
        if sources.len()>capacity {
            for (x,step) in [(30.,-1isize),(389.,1)] {
                let pages=sources.len().div_ceil(capacity);
                let hit=c.hit(x-10.,29.,20.,23.,("quota-account-next",step));
                if hit.clicked(){picked=Some(((start/capacity) as isize+step).rem_euclid(pages as isize) as usize*capacity);}
                let d=step as f32;
                c.path(&[(x-1.75*d,37.),(x+1.75*d,40.5),(x-1.75*d,44.)],1.4,theme::GRAY);
            }
        }
        for (column,source) in sources.iter().skip(start).take(capacity).enumerate(){
            let (name,hit,tip,colors)=match *source{
                QuotaSource::Account(index)=>{
                    let a=&self.quota.config.accounts[index];
                    (a.alias.as_str(),format!("quota-account-{}",a.id),format!("{} · {}",a.provider.display_name(),a.alias),accent_colors(&self.quota.config,a))
                },
                QuotaSource::Jimeng=>("即梦","quota-jimeng".into(),"即梦画布积分".into(),[crate::jimeng::BRAND,crate::jimeng::BRAND]),
            };
            let x=start_x+column as f32*pitch+2.;let on=start+column==pos;let color=colors[0];
            let(r,b)=crate::paint::capsule(c,x,30.0,pitch-4.,21.0,&hit,if on { crate::paint::alpha(color,0.13) } else { Color32::TRANSPARENT },Color32::from_white_alpha(22));
            let text=b.fit(name,10.5,W::Regular,pitch-12.);
            b.centered_text(x+(pitch-4.)/2.,40.5,&text,10.5,W::Regular,if on{colors[1]}else{theme::GRAY},H::Center);
            if r.on_hover_text(tip).clicked(){picked=Some(start+column);}
        }
        if let Some(index)=picked{
            self.dabai.jimeng.selected=matches!(sources[index],QuotaSource::Jimeng);
            if let QuotaSource::Account(i)=sources[index]{
                self.quota.config.selected=self.quota.config.accounts[i].id.clone();self.quota.config.save();
            }
        }
        let selected=match sources[pos]{QuotaSource::Account(i)=>i,QuotaSource::Jimeng=>{self.jimeng_page(c);return;}};
        let a=&self.quota.config.accounts[selected];
        if let Some(url) = a.official_usage_page() {
            let tint = accent_colors(&self.quota.config, a)[0];
            account_logo(c, a.provider, self.quota.config.relay_icon(a), 200.0, 72.0, 24.0);
            c.centered_text(200.0, 99.0, a.provider.display_name(), 14.0, W::Semibold, theme::WHITE, H::Center);
            let (action, button) = crate::paint::capsule(c, 133.0, 112.0, 134.0, 28.0, ("quota-official", &a.id), theme::BTN, theme::BTN_HOVER);
            button.centered_text(200.0, 126.0, official_action(), 12.0, W::Semibold, tint, H::Center);
            if action.clicked() { self.pending.push(Cmd::OpenUrl(url.into())); }
            return;
        }
        let result=self.quota.rows.get(&a.id);let snapshot=result.and_then(|r|r.as_ref().ok());
        let colors=self.quota_ring_colors(a,snapshot);
        if let Some(s)=snapshot.filter(|s|s.at>0){
            if let Some(at)=chrono::DateTime::from_timestamp(s.at,0){
                let at=at.with_timezone(&chrono::Local);let time=at.format(if at.date_naive()==chrono::Local::now().date_naive(){"%H:%M"}else{"%m/%d %H:%M"}).to_string();
                let busy=self.quota.busy.contains(&a.id);let stale=self.quota.stale.get(&a.id);
                let status=if quota::workbuddy::uses_display(a) && from_wallet_image(s){crate::tr!("截图读数 · {time}", "From image · {time}";)}
                    else if quota::workbuddy::uses_display(a){crate::tr!("上次读取 · {time}", "Last read · {time}";)}
                    else if busy{format!("{} · {time}",if a.provider==Provider::Claude{crate::tr!("读取中…", "Reading…")}else{crate::tr!("正在更新…", "Updating…")})}
                    else if stale.is_some(){crate::tr!("上次记录 · {time}", "Last record · {time}";)}
                    else if a.provider==Provider::Claude{crate::tr!("本地记录 · {time}", "Local record · {time}";)}
                    else if let Some(wallet)=&s.wallet{let b=wallet.primary();if wallet.balances.len()>1{let other=wallet.balances.iter().find(|other|other.currency!=b.currency).unwrap();crate::tr!("另有 {} {} · {time}", "Plus {} {} · {time}";other.currency,other.full(other.total))}else{crate::tr!("{} · {time} 更新", "{} · updated {time}";b.currency)}}
                    else{crate::tr!("{time} 更新", "Updated {time}";)};
                let tooltip=match stale{
                    Some(reason) if !busy=>crate::tr!("上次记录 · {time}\n{reason}", "Last record · {time}\n{reason}";),
                    Some(reason)=>format!("{status}\n{reason}"),None=>status.clone(),
                };
                let ink=if stale.is_some()&&!busy{Color32::from_rgb(255,166,77)}else{theme::GRAY};
                if matches!(a.provider, Provider::Codex | Provider::WorkBuddy | Provider::Jimeng) {
                    crate::jimeng::footer(c,&a.id,&status,&tooltip,ink);
                }else{
                    let width=if a.provider.balance(){315.0}else{200.0};
                    c.centered_text(44.0,154.0,&c.fit(&status,10.0,W::Regular,width),10.0,W::Regular,ink,H::Left);
                    c.hit(44.0,148.0,width,12.0,("quota-update-time",&a.id)).on_hover_text(tooltip);
                }
            }
        }
        if a.provider == Provider::Jimeng {
            let n=snapshot.and_then(|s|s.credits.as_ref()).map(|v|v.remaining);
            let balance=n.map(crate::jimeng::amount).unwrap_or_else(||"—".into());
            let error=self.quota.stale.get(&a.id).or_else(||result.and_then(|r|r.as_ref().err()));
            let status=if self.quota.busy.contains(&a.id){"正在查询"}else if error.is_some(){"需处理"}else if n.is_some(){"已连接"}else{"等待读取"};
            crate::jimeng::summary(c,"可用积分",&balance,error.map_or("",String::as_str),&[("即梦账号".into(),a.alias.clone()),("连接状态".into(),status.into())],colors[0]);
            c.centered_text(340.,145.,"账号设置",10.5,W::Regular,theme::GRAY,H::Center);
            if c.hit(305.,134.,70.,22.,("jimeng-profile",&a.id)).clicked(){
                self.quota.detail_account=Some(a.id.clone());self.open_feature_settings(6);
            }
            return;
        }
        if a.provider == Provider::WorkBuddy {
            self.workbuddy_credit_card(c, header, selected);
            return;
        }
        if a.provider==Provider::Codex{
            let windows=snapshot.map(Snapshot::rings).unwrap_or_default();
            let inks=colors;
            let plan=snapshot.map(|s|s.plan.as_str()).filter(|s|!s.is_empty()).unwrap_or("—");
            let mut details=vec![(crate::tr!("套餐","Plan").into(),plan.to_string())];
            let now=chrono::Local::now();
            for (i,w) in windows.iter().enumerate(){
                meters::period_gauge(c, w, inks[i], i, windows.len());
                if let Some(at)=w.reset.and_then(|v|chrono::DateTime::from_timestamp(v,0)).map(|v|v.with_timezone(&chrono::Local)){
                    let time=if at<=now{crate::tr!("待刷新","Pending").into()}else if at.date_naive()==now.date_naive(){at.format("%H:%M").to_string()}else{at.format("%m/%d %H:%M").to_string()};
                    details.push((crate::tr!("{}重置","{} reset";w.display_label()),time));
                }
            }
            c.seg((219.,66.),(219.,124.),0.7,Color32::from_white_alpha(47));
            if windows.is_empty(){
                let text=result.and_then(|r|r.as_ref().err()).map(String::as_str).unwrap_or(crate::tr!("等待更新","Awaiting data"));
                c.centered_text(44.0,97.0,&c.fit(text,10.0,W::Regular,162.0),10.0,W::Regular,theme::GRAY,H::Left);
            }
            crate::jimeng::details_grid(c,&details,colors[0]);
            let tip=self.quota_ring_summary(a,snapshot);
            bar_tooltip(c.hit(43.0,65.0,169.0,69.0,("codex-rings",&a.id)),tip);
            return;
        }
        if a.provider==Provider::DeepSeek{
            let wallet=snapshot.and_then(|s|s.wallet.as_ref());
            let balance=wallet.map(|w|w.primary());
            let amount=balance.map(|b|b.full(b.total)).unwrap_or_else(||"—".into());
            let rows=balance.map(|b|vec![("充值".into(),b.full(b.topped_up)),("赠送".into(),b.full(b.granted)),("币种".into(),b.currency.clone())]).unwrap_or_default();
            let status=self.quota.stale.get(&a.id).map(String::as_str).or_else(||result.and_then(|r|r.as_ref().err().map(String::as_str))).unwrap_or("DeepSeek");
            crate::jimeng::summary(c,if wallet.is_some_and(|w|!w.available){"余额不可用"}else{"可用余额"},&amount,status,&rows,colors[1]);
            return;
        }
        if a.provider.relay() {
            if relay_card::draw(c, a, self.quota.config.relay_icon(a), result) {
                self.quota.detail_account=Some(a.id.clone());
                self.settings_tab=11;
                self.open_settings();
            }
            return;
        }
        if a.provider.api_key() || a.provider == Provider::Antigravity {
            let antigravity=a.provider==Provider::Antigravity;
            let label=match snapshot.map(|s|s.plan.as_str()).filter(|s|!s.is_empty()){Some(plan)=>format!("{} · {plan}",a.provider.display_name()),None=>a.provider.display_name().into()};
            c.text(44.0,64.0,&c.fit(&label,12.0,W::Semibold,145.0),12.0,W::Semibold,theme::WHITE,H::Left);
            if let Some(snapshot)=snapshot{
                let main=if antigravity{snapshot.antigravity_windows()}else{
                    let mut main=snapshot.windows.iter().collect::<Vec<_>>();
                    main.sort_by(|a,b|a.remaining.total_cmp(&b.remaining));main
                };
                let meter;
                let ring_snapshot=if antigravity{snapshot}else{
                    meter=Snapshot{windows:main.iter().take(2).map(|w|(**w).clone()).collect(),..Default::default()};
                    &meter
                };
                ring(c,a,Some(ring_snapshot),318.0,95.0,64.0,colors);
                let displayed=ring_snapshot.rings();
                let mut rows=if antigravity{main.iter().take(3).copied().collect()}
                    else{snapshot.windows.iter().chain(snapshot.extra.iter()).take(3).collect::<Vec<_>>()};
                if antigravity&&rows.is_empty(){
                    let status=antigravity_status(snapshot);
                    for (i,line) in c.wrap(status,12.0,W::Regular,197.0,2).iter().enumerate(){
                        c.text(44.0,105.0+i as f32*17.0,line,12.0,W::Regular,theme::GRAY,H::Left);
                    }
                }
                if let Some(limit)=main.first(){
                    if rows.len()==3&&!rows.contains(limit){rows[2]=limit;}
                    let exhausted=limit.remaining<=0.0;
                    let label=if exhausted{crate::tr!("{}已用尽", "{} exhausted";quota::display_label(&limit.label))}else{crate::tr!("{}剩余", "{} remaining";quota::display_label(&limit.label))};
                    c.text(318.0,138.0,&c.fit(&label,9.0,W::Regular,96.0),9.0,W::Regular,if exhausted{Color32::from_rgb(255,166,77)}else{theme::GRAY},H::Center);
                }
                let now=chrono::Local::now();
                for (i,w) in rows.iter().enumerate(){
                    let y=83.0+i as f32*23.0;let color=if w.remaining<=0.0{Color32::from_rgb(255,166,77)}else{displayed.iter().position(|v|**v==**w).map(|slot|colors[slot]).unwrap_or(theme::GRAY)};
                    c.circle(46.0,y-4.0,2.5,color);
                    c.text(55.0,y,&c.fit(&w.display_label(),11.0,W::Semibold,114.0),11.0,W::Semibold,theme::WHITE,H::Left);
                    let value=if antigravity{w.value_text()}else{format!("{:.0}%",w.remaining)};
                    c.text(246.0,y,&value,17.0,W::Semibold,if w.remaining<=0.0{color}else{theme::WHITE},H::Right);
                    c.text(55.0,y+12.0,&c.fit(&reset_text(w.reset,&now),9.0,W::Regular,187.0),9.0,W::Regular,theme::GRAY,H::Left);
                }
                let details=c.hit(202.0,51.0,48.0,20.0,("api-quota-details",&a.id)).on_hover_text(snapshot_details(snapshot)).clicked();
                c.text(246.0,64.0,crate::tr!("明细 ›", "Details ›"),10.0,W::Regular,theme::GRAY,H::Right);
                if details{self.quota.detail_account=Some(a.id.clone());self.settings_tab=11;self.open_settings();}
            }else{
                logo(c,a.provider,103.0,105.0,40.0);
                let text=if antigravity&&self.quota.busy.contains(&a.id){crate::tr!("正在更新额度…", "Updating quota…")}
                    else{result.and_then(|r|r.as_ref().err()).map(String::as_str).unwrap_or(crate::tr!("等待更新额度", "Waiting for quota"))};
                for(i,line)in c.wrap(text,11.0,W::Regular,197.0,3).iter().enumerate(){c.text(44.0,96.0+i as f32*17.0,line,11.0,W::Regular,theme::GRAY,H::Left);}
                if antigravity{
                    let details=c.hit(202.0,51.0,48.0,20.0,("antigravity-details",&a.id)).on_hover_text(crate::tr!("打开 Antigravity 额度设置", "Open Antigravity quota settings")).clicked();
                    c.text(246.0,64.0,crate::tr!("设置 ›", "Settings ›"),10.0,W::Regular,theme::GRAY,H::Right);
                    if details{self.quota.detail_account=Some(a.id.clone());self.settings_tab=11;self.open_settings();}
                }
            }
            return;
        }
        ring(c,a,snapshot,318.0,105.0,72.0,colors);
        let raw_plan=snapshot.map(|s|s.plan.as_str()).unwrap_or_default();let plan=match raw_plan{"pro"|"prolite"|"pro_lite"=>"Pro","plus"=>"Plus","free"=>"Free","team"|"business"=>"Business","enterprise"=>"Enterprise",other=>other};let label=if a.provider==Provider::Claude{crate::tr!("Claude · 本地记录", "Claude · Local record").into()}else if plan.is_empty(){a.provider.display_name().to_owned()}else{format!("{} · {}",a.provider.display_name(),plan)};
        c.text(44.0,64.0,&c.fit(&label,12.0,W::Semibold,145.0),12.0,W::Semibold,theme::WHITE,H::Left);
        if let Some(s)=snapshot{
            let windows=s.rings();let now=chrono::Local::now();
            if windows.len()==1{
                let w=windows[0];c.text(44.0,103.0,&crate::tr!("{}剩余", "{} remaining";w.display_label()),12.0,W::Semibold,theme::WHITE,H::Left);
                if let Some(amount)=&w.amount{let text=crate::tr!("{} 点", "{} credits";amount.full());let available=246.0-44.0-c.text_w(&crate::tr!("{}剩余", "{} remaining";w.display_label()),12.0,W::Semibold)-8.0;let size=12.5*(available/c.text_w(&text,12.5,W::Semibold).max(available));c.text(246.0,103.0,&text,size,W::Semibold,theme::WHITE,H::Right);}
                let reset=reset_text(w.reset,&now);c.text(44.0,124.0,&c.fit(&reset,11.0,W::Regular,197.0),11.0,W::Regular,theme::GRAY,H::Left);
            }else{
                c.text(246.0,64.0,crate::tr!("剩余", "Remaining"),10.5,W::Regular,theme::GRAY,H::Right);
                for (i,w)in windows.iter().enumerate(){
                    let y=86.0+i as f32*35.0;c.circle(46.0,y-4.0,2.5,colors[i]);
                    c.text(55.0,y,&w.display_label(),11.5,W::Semibold,theme::WHITE,H::Left);
                    let reset=reset_text(w.reset,&now);
                    c.text(55.0,y+17.0,&c.fit(&reset,11.0,W::Regular,185.0),11.0,W::Regular,theme::GRAY,H::Left);
                    c.centered_text(246.0,y+4.0,&w.value_text(),if w.amount.is_some(){13.0}else{22.0},W::Semibold,theme::WHITE,H::Right);
                }
            }
        }else{let message=if self.quota.busy.contains(&a.id){crate::tr!("正在更新额度…", "Updating quota…")}else{result.and_then(|r|r.as_ref().err()).map(String::as_str).unwrap_or(crate::tr!("等待更新额度", "Waiting for quota"))};for(i,line)in c.wrap(message,11.0,W::Regular,197.0,2).iter().enumerate(){c.text(44.0,103.0+i as f32*17.0,line,11.0,W::Regular,theme::GRAY,H::Left);}}
    }
    fn quota_open_connection(&mut self,id:Option<String>){
        if let Some(row) = id.as_ref().and_then(|key| self.quota.config.accounts.iter().find(|a| a.id == *key))
            .filter(|a| quota::workbuddy::uses_display(a)) {
            self.quota.detail_account = Some(row.id.clone());
            self.open_feature_settings(6);
            return;
        }
        if let Some(url) = id.as_deref().and_then(|id| self.quota.config.accounts.iter().find(|a| a.id == id)).and_then(|a| a.official_usage_page()) {
            self.pending.push(Cmd::OpenUrl(url.into()));
            return;
        }
        if self.quota.request_pending() { self.quota.connect_open=true; return; }
        self.quota.note.clear();self.quota.api_key.clear();self.quota.deepseek_key.clear();self.quota.source.clear();self.quota.alias.clear();
        self.quota.relay_manual=id.is_some();
        self.quota.relay_user_token=false;self.quota.relay_user_id.clear();
        self.quota.relay_script.clear();self.quota.relay_access_token.clear();
        if let Some(a)=id.as_ref().and_then(|id|self.quota.config.accounts.iter().find(|a|&a.id==id)){
            self.quota.provider=a.provider;self.quota.alias=a.alias.clone();
            if a.provider==Provider::ZCode{self.quota.provider=Provider::Glm;}else{self.quota.source=a.source.to_string_lossy().into();}
            if let Some(user_id)=quota::api::new_api_user_id(a){self.quota.relay_user_token=true;self.quota.relay_user_id=user_id;}
            if let Some(c)=quota::api::custom_credentials(a){self.quota.relay_script=c.script;self.quota.api_key=c.api_key;self.quota.relay_access_token=c.access_token;self.quota.relay_user_id=c.user_id;}
        }
        if self.quota.provider==Provider::RelayCustom&&self.quota.relay_script.is_empty(){self.quota.relay_script=quota::relay::script::DEFAULT_SCRIPT.into();}
        self.quota.connect_target=id;self.quota.connect_open=true;
    }
    pub(crate) fn quota_settings(&mut self,ui:&mut egui::Ui){
        if self.quota.rules.settings(ui).is_err() {self.quota.note="无法保存额度提醒设置".into();}
        let account_count=self.quota.config.accounts.len();
        let old_selection=self.quota.config.selected.clone();
        // 「开启 AI 额度」并入页面管理的模块开关；「收起时显示常驻账号」在页面管理的岛上显示里。
        ui.horizontal_wrapped(|ui|{
            if ui.button(crate::tr!("＋ 添加账号", "＋ Add account")).clicked(){self.quota_open_connection(None);}
            if ui.button(crate::tr!("识别本机账号", "Find local accounts")).clicked(){self.quota.note=self.quota.config.discover().message();}
            if ui.add_enabled(self.quota.busy.is_empty(),egui::Button::new(crate::tr!("刷新额度", "Refresh quota"))).clicked(){
                if self.settings.dabai.jimeng_enabled{self.refresh_jimeng(ui.ctx());}
                self.pending.push(Cmd::QuotaRefresh);
            }
        });ui.add_space(8.0);
        let (remove, connect, edited) = self.quota_source_rows(ui);
        if let Some(id)=remove{self.quota_remove_account(&id);}
        if let Some(id)=connect{self.quota_open_connection(Some(id));}
        if !self.quota.connect_open&&!self.quota.note.is_empty(){ui.add_space(8.0);ui.label(egui::RichText::new(&self.quota.note).size(12.0).color(ui.visuals().weak_text_color()));}
        self.quota_connect_window(ui.ctx());
        if edited || account_count!=self.quota.config.accounts.len() || old_selection!=self.quota.config.selected {
            self.quota.config.save();
            self.pending.push(Cmd::QuotaConnected);
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
        }
    }
    fn quota_file_form(&mut self,ui:&mut egui::Ui){
        let state=&mut self.quota;
        let is_file=state.provider==Provider::Claude;
        let (label,hint,picker)=if is_file{
            (crate::tr!("本地用量 JSON 文件","Local usage JSON"),crate::tr!("选择 Claude 本地用量记录","Choose a local Claude usage file"),Cmd::QuotaChooseFile)
        }else{
            (crate::tr!("Codex 配置目录","Codex profile folder"),crate::tr!("选择此账号的 Codex 配置目录","Choose this account's Codex profile folder"),Cmd::QuotaChooseProfile)
        };
        ui.label(label);
        ui.horizontal(|ui|{
            let height=30.;
            ui.spacing_mut().interact_size.y=height;
            let width=(ui.available_width()-62.-ui.spacing().item_spacing.x).max(42.);
            let field=ui.add(egui::TextEdit::singleline(&mut state.source)
                .desired_width((width-8.).max(30.)).min_size(egui::vec2(width,height))
                .vertical_align(egui::Align::Center));
            let browse=crate::visual::action_button(ui,62.,crate::tr!("选择…","Browse…"),None);
            if state.source.is_empty() && !field.has_focus() {
                let color=ui.visuals().weak_text_color();
                let area=field.rect.shrink2(egui::vec2(5.,0.));
                let painter=ui.painter().with_clip_rect(area);
                let text=painter.layout_no_wrap(hint.into(),egui::TextStyle::Body.resolve(ui.style()),color);
                painter.galley(egui::pos2(area.left(),browse.rect.center().y-text.mesh_bounds.center().y),text,color);
            }
            if browse.clicked(){self.pending.push(picker);}
        });
        let action=if state.connect_target.is_some(){crate::tr!("重新连接","Reconnect")}else{crate::tr!("添加账号","Add account")};
        if !ui.add_enabled(!state.source.trim().is_empty(),egui::Button::new(action)).clicked(){return;}
        let path=state.source.trim().into();
        let mut candidate=state.config.clone();
        let repair=state.connect_target.as_deref();
        let change=match repair{
            Some(id)=>candidate.reconnect_local_source(id,state.provider,&state.alias,path),
            None=>candidate.add(state.provider,state.alias.clone(),path)
        };
        if let Err(reason)=change.and_then(|()|candidate.save_checked()){state.note=reason;return;}
        state.config=candidate;
        if let Some(id)=repair{
            state.rows.remove(id);state.stale.remove(id);state.busy.remove(id);
            state.save_snapshots();
        }
        state.alias.clear();state.source.clear();state.note=crate::tr!("来源已连接","Source connected").into();
        self.pending.push(Cmd::QuotaConnected);
    }
    #[cfg(feature="record")]
    pub fn quota_demo(&mut self,mode:&str){
        use serde_json::json;
        self.quota=State::default();let reset=chrono::Utc::now().timestamp()+8200;
        for(i,(provider,alias))in [(Provider::Codex,"个人"),(Provider::Codex,"工作"),(Provider::Claude,"Claude")].into_iter().enumerate(){let id=format!("demo-{i}");self.quota.config.accounts.push(Account{id:id.clone(),provider,alias:alias.into(),source:format!("demo-{i}.json").into(),slot:None,enabled:true,pinned:mode=="multi" || i==0});let payload=if provider==Provider::Codex{json!({"plan_type":if i==0{"pro"}else{"plus"},"rate_limit":{"primary_window":if mode=="single" && i==0{serde_json::Value::Null}else{json!({"used_percent":28+i*15,"limit_window_seconds":18000,"reset_at":reset})},"secondary_window":{"used_percent":56,"limit_window_seconds":604800,"reset_at":reset+200000}}})}else{json!({"five_hour":{"utilization":45,"resets_at":"2030-01-01T12:00:00Z"},"seven_day":{"utilization":27}})};self.quota.rows.insert(id,quota::parse(provider,&payload));}
        self.quota.config.selected="demo-0".into();self.show_page(6);if self.settings_open{self.settings_tab=11;}
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/compat_v305/quota_ui.rs"));

// ---------------------------------------------------------------- 左右停靠：竖向额度
// An official link or a usage ring takes a single slot. Live balances also need space for their value.
pub(crate) const SIDE_QUOTA_RING_H:f32=30.0;

pub(crate) fn resident_points(value:f64)->String{
    if !value.is_finite() || value<0.0{return "—".into();}
    let mut n=value.abs();
    for unit in ["","k","M","B","T"] {
        if n<999.95 || unit=="T"{
            let rounded=format!("{n:.1}");
            return format!("{}{unit}",rounded.strip_suffix(".0").unwrap_or(&rounded));
        }
        n/=1000.0;
    }
    unreachable!()
}

pub(crate) const SIDE_QUOTA_BALANCE_H:f32=38.0;
impl App {
    pub(crate) fn side_quota_height(&self, index: usize) -> f32 {
        let provider = self.quota.config.accounts[index].provider;
        if provider.official_usage_page().is_some() { SIDE_QUOTA_RING_H }
        else if provider.balance() { SIDE_QUOTA_BALANCE_H } else { SIDE_QUOTA_RING_H }
    }

    #[cfg(test)]
    pub(crate) fn quota_side_items(&self) -> Vec<(usize,f32)> {
        self.quota_bar_indices().into_iter().map(|i| (i, self.side_quota_height(i))).collect()
    }

    pub(crate) fn draw_quota_side(&mut self,c:&Card,cx:f32,mid:f32,height:f32,i:usize){
        let Some(a)=self.quota.config.accounts.get(i).cloned() else{return};
        if a.official_usage_page().is_some() {
            account_logo(c, a.provider, self.quota.config.relay_icon(&a), cx, mid, 18.0);
            let action = c.hit(cx - 17.0, mid - height/2.0, 34.0, height, ("quota-side", &a.id));
            if bar_tooltip(action, format!("{} · {}", a.provider.display_name(), official_action())).clicked() {
                self.dabai.jimeng.selected = false;
                self.quota.config.selected = a.id;
                self.quota.config.save();
                self.show_page(6);
            }
            return;
        }
        let snapshot=self.quota.rows.get(&a.id).and_then(|r|r.as_ref().ok()).cloned();
        let summary;
        if self.points_badge(&a) {
            self.draw_points_badge(c,cx,mid,Some(&a),snapshot.as_ref().and_then(alerts::reading).map(|v|v.1));
            summary=self.quota_ring_summary(&a,snapshot.as_ref());
        } else if a.provider.balance(){
            let icon_y=mid-7.0;
            if a.provider!=Provider::DeepSeek{account_logo(c,a.provider,self.quota.config.relay_icon(&a),cx,icon_y,16.0);}else{deepseek_badge(c,self.quota_badge_skin(),cx,icon_y,17.0);}
            let loading=self.quota.balance_loading(&a);let stale=self.quota.stale.contains_key(&a.id);
            if stale||(!loading&&snapshot.is_none()){
                c.circle(cx+8.0,icon_y+8.0,3.6,Color32::BLACK);
                c.circle(cx+8.0,icon_y+8.0,2.4,Color32::from_rgb(240,165,84));
            }
            if let Some(text)=self.quota.balance_text(&a.id){
                let wallet=snapshot.as_ref().and_then(|s|s.wallet.as_ref());
                let color=if stale{theme::GRAY}else if wallet.is_some_and(|w|!w.available||w.primary().total<=0.0){Color32::from_rgb(255,166,77)}else{theme::WHITE};
                // 竖向胶囊只有 34 点宽：用更短的写法（最多约 4 位有效字符），放不下再缩小字号。
                let short=snapshot.as_ref().and_then(|s|s.wallet.as_ref().map(|w|side_amount(w.primary().total,w.primary().symbol()))
                    .or_else(||s.credits.as_ref().map(|c|resident_points(c.remaining))).or_else(||s.relay.as_ref().map(|q|q.compact().split(" · ").next().unwrap_or(crate::tr!("未知", "Unknown")).to_owned()))).unwrap_or_else(||text.clone());
                let size=[9.5,8.5,7.5].into_iter().find(|&size|c.text_w(&short,size,W::Bold)<=34.0).unwrap_or(7.5);
                let shown=c.fit(&short,size,W::Bold,34.0);
                let reading = c.rolling(("side-quota-balance", &a.id));
                if snapshot.as_ref().is_some_and(|s|s.credits.is_some()){reading.resident_value(cx,mid+10.0,&short,color,H::Center);}
                else{reading.text(cx,mid+15.0,&shown,size,W::Bold,color,H::Center);}
                summary=format!("{} {text}",if a.provider.relay(){crate::tr!("额度", "Quota")}else{crate::tr!("余额", "Balance")});
            }else if loading{
                let active=(self.t*3.0) as usize%3;
                for dot in 0..3{c.circle(cx-5.0+dot as f32*5.0,mid+11.0,1.5,theme::GRAY.gamma_multiply(if dot==active{1.0}else{0.35}));}
                c.ui.ctx().request_repaint_after(std::time::Duration::from_millis(160));
                summary=crate::tr!("正在更新", "Updating").into();
            }else{summary=crate::tr!("余额暂不可用", "Balance unavailable").into();}
        }else{
            let size=crate::paint::RESIDENT_RING_SIZE;
            ring(c,&a,snapshot.as_ref(),cx,mid,size,self.quota_ring_colors(&a,snapshot.as_ref()));
            let mut same=self.quota.config.accounts.iter().filter(|other|other.provider==a.provider && other.enabled);
            if same.clone().count()>1{let n=same.position(|other|other.id==a.id).unwrap_or(0)+1;c.circle(cx+10.0,mid+9.0,4.5,Color32::from_gray(225));c.text(cx+10.0,mid+11.8,&n.to_string(),6.5,W::Bold,Color32::BLACK,H::Center);}
            summary=self.quota_ring_summary(&a,snapshot.as_ref());
        }
        let hit=c.hit(cx-17.0,mid-height/2.0,34.0,height,("quota-side",&a.id));
        if bar_tooltip(hit,format!("{} · {}\n{}",a.provider.display_name(),a.alias,summary)).clicked(){
            self.dabai.jimeng.selected=false;
            self.quota.config.selected=a.id.clone();self.quota.config.save();self.show_page(6);
        }
    }
}
