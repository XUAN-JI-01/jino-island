//! Read the signed-in Dreamina Canvas CLI account on demand. Keep only the reported balance.
use crate::{app::App,paint::{Card,H},theme::{self,W}};
use eframe::egui::{self,Color32};
use std::{sync::mpsc,time::{Duration,Instant}};

#[path = "jimeng_link.rs"]
mod link;
pub(crate) mod profiles;
pub(crate) use profiles::{Login,fetch_profile};
use link::{find_cli, Progress};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

pub(crate) const BRAND:Color32=Color32::from_rgb(62,195,205);

// The three account cards share their column edges, row centers and footer baseline.
pub(crate) const LEFT:f32 = 44.0;
pub(crate) const RIGHT:f32 = crate::app::PW - LEFT;
pub(crate) const FOOTER_Y:f32 = 145.0;
pub(crate) fn details_grid(c: &Card, lines: &[(String,String)], color: Color32) {
    draw_details(c, lines, color, 230.);
}

fn draw_details(c: &Card, lines: &[(String,String)], color: Color32, left: f32) {
    let space = RIGHT - left - 9.;
    let keys = lines.iter().take(3).map(|(key,_)| c.text_w(key,10.5,W::Regular)).fold(0., f32::max);
    let values = lines.iter().take(3).map(|(_,value)| c.text_w(value,11.,W::Semibold)).fold(0., f32::max);
    let value_room = values.clamp((space-keys-8.).max(33.).min(space-36.), space-36.);
    for (i,(key,value)) in lines.iter().take(3).enumerate() {
        let y=75.+22.*i as f32;
        c.circle(left,y,2.,color);
        c.centered_text(left+8.,y,&c.fit(key,10.5,W::Regular,space-value_room-6.),10.5,W::Regular,theme::GRAY,H::Left);
        c.centered_text(RIGHT,y,&c.fit(value,11.,W::Semibold,value_room),11.,W::Semibold,theme::WHITE,H::Right);
    }
}
pub(crate) fn footer(c:&Card,id:&str,text:&str,tip:&str,tint:Color32){
    c.centered_text(LEFT,FOOTER_Y,&c.fit(text,10.5,W::Regular,167.0),10.5,W::Regular,tint,H::Left);
    c.hit(LEFT,FOOTER_Y-9.0,167.0,18.0,("quota-footer",id)).on_hover_text(tip);
}

#[derive(Default)]
pub(crate) struct State {
    pub selected: bool,
    busy: Option<mpsc::Receiver<Progress>>,
    cancel: Option<Arc<AtomicBool>>,
    notice: String,
    url: Option<String>,
    code: Option<String>,
    pub balance: Option<f64>, pub checked: String, pub error: String, pub last: Option<Instant>,
}
impl Drop for State {
    fn drop(&mut self) {
        if let Some(cancel) = &self.cancel { cancel.store(true, Ordering::Release); }
    }
}
fn credits(v:&serde_json::Value)->Option<f64>{
    for parent in [Some(v),v.get("data"),v.get("account"),v.pointer("/data/account"),v.pointer("/data/membership"),v.get("membership")] .into_iter().flatten() {
        for key in ["availableCredits","available_credits"] {
            if let Some(value)=parent.get(key){
                if let Some(n)=value.as_f64().or_else(||value.as_str()?.trim().parse::<f64>().ok()).filter(|n|n.is_finite()&&(0.0..=1e15).contains(n)){return Some(n);}
            }
        }
    }
    for key in ["/data/credits/available", "/data/account/credits/available", "/credits/available"] {
        if let Some(v) = v.pointer(key) {
            if let Some(n) = v.as_f64().or_else(|| v.as_str()?.trim().parse::<f64>().ok()).filter(|n| n.is_finite() && (0.0..=1e15).contains(n)) { return Some(n); }
        }
    }
    None
}
pub(crate) fn amount(n:f64)->String{
    let rounded=format!("{n:.2}");let trimmed=rounded.trim_end_matches('0').trim_end_matches('.');
    let (whole,fraction)=trimmed.split_once('.').unwrap_or((trimmed,""));let mut out=String::new();
    for (i,c) in whole.chars().enumerate(){if i!=0&&(whole.len()-i)%3==0{out.push(',');}out.push(c);}
    if !fraction.is_empty(){out.push('.');out.push_str(fraction);}out
}
pub(crate) fn summary(c:&Card,label:&str,value:&str,status:&str,lines:&[(String,String)],color:Color32){
    let ideal = c.text_w(value,27.,W::Semibold).max(c.text_w(label,10.5,W::Regular));
    let available = if lines.is_empty() {RIGHT-LEFT} else {ideal.clamp(128.,183.)};
    let mut size=27.;
    while size>16. && c.text_w(value,size,W::Semibold)>available {size-=1.;}
    if !lines.is_empty() {
        let split=LEFT+available+12.;
        c.seg((split,70.),(split,124.),0.75,Color32::from_white_alpha(55));
        draw_details(c,lines,color,split+13.);
    }
    c.centered_text(LEFT,75.,&c.fit(label,10.5,W::Regular,available),10.5,W::Regular,theme::GRAY,H::Left);
    c.centered_text(LEFT,101.,&c.fit(value,size,W::Semibold,available),size,W::Semibold,color,H::Left);
    if !status.is_empty() {
        c.centered_text(LEFT,125.,&c.fit(status,10.,W::Regular,available),10.,W::Regular,theme::GRAY,H::Left);
        c.hit(LEFT,117.,available,16.,"quota-credit-status").on_hover_text(status);
    }
}
impl App {
    pub(crate) fn refresh_jimeng(&mut self, ctx: &egui::Context) { self.start_jimeng(ctx, false); }
    fn start_jimeng(&mut self, ctx: &egui::Context, login: bool) {
        let state = &mut self.dabai.jimeng;
        if state.busy.is_some() { return; }
        let custom = self.settings.dabai.jimeng_cli.clone();
        state.last = Some(Instant::now());
        state.error.clear();
        state.notice = if login { "正在准备连接…" } else { "正在读取积分…" }.into();
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        state.cancel = Some(cancel.clone());
        state.busy = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let post = |event| { let _ = tx.send(event); ctx.request_repaint(); };
            let result = if login {
                link::connect(&custom, &cancel, post)
            } else {
                find_cli(&custom).ok_or_else(|| "尚未连接即梦，请点「登录即梦」。".to_owned())
                    .and_then(|p| link::read_account(&p, &cancel))
            };
            post(Progress::Done(result));
        });
    }
    pub(crate) fn poll_jimeng(&mut self) {
        let mut fresh = None;
        let state = &mut self.dabai.jimeng;
        while let Some(rx) = &state.busy {
            let event = match rx.try_recv() {
                Ok(event) => event,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(_) => Progress::Done(Err("即梦工具已退出，请重试。".into())),
            };
            match event {
                Progress::Preparing(text) => state.notice = text.into(),
                Progress::Authorize { url, user_code } => {
                    if state.cancel.as_ref().is_some_and(|v| v.load(Ordering::Acquire)) { continue; }
                    self.pending.push(crate::app::Cmd::OpenUrl(url.clone()));
                    state.url = Some(url); state.code = user_code;
                    state.notice = "请在即梦网页确认授权，完成后积分会自动显示。".into();
                }
                Progress::Done(result) => {
                    state.busy = None; state.cancel = None; state.url = None; state.code = None; state.notice.clear();
                    state.last = Some(Instant::now());
                    match result {
                        Ok(n) => { fresh = Some(n); state.balance = Some(n); state.error.clear(); state.checked = chrono::Local::now().format("%H:%M").to_string(); }
                        Err(e) => state.error = e,
                    }
                }
            }
        }
        if let Some(n)=fresh {self.observe_jimeng_points(n);}
    }
    fn connect_jimeng(&mut self, ctx: &egui::Context) {
        self.settings.dabai.jimeng_enabled = true;
        self.settings.save();
        self.start_jimeng(ctx, true);
    }
    pub(crate) fn jimeng_page(&mut self,c:&Card){
        let state=&self.dabai.jimeng;
        let value=state.balance.map(amount).unwrap_or_else(||"—".into());
        let status=if state.busy.is_some(){"正在查询".into()}else if !state.error.is_empty()&&state.balance.is_some(){format!("上次记录 · {}",state.checked)}else if state.balance.is_some(){format!("{} 更新",state.checked)}else{"即梦画布 CLI".into()};
        let label=if state.busy.is_some(){"查询中"}else if !self.settings.dabai.jimeng_enabled && state.balance.is_some(){"已暂停"}else if !state.error.is_empty(){"需处理"}else if state.balance.is_some(){"已连接"}else{"待连接"};
        let note=if state.busy.is_some(){&state.notice}else{&state.error};
        summary(c,"可用积分",&value,note,&[("账户来源".into(),"即梦画布".into()),("连接状态".into(),label.into())],BRAND);
        footer(c,"jimeng",&status,&status,theme::GRAY);
        let needs_login=state.balance.is_none() || !state.error.is_empty() || !self.settings.dabai.jimeng_enabled;
        let action=if state.busy.is_some(){"连接中…"}else if needs_login{"登录即梦"}else{"刷新积分"};
        let primary=c.hit(231.0,FOOTER_Y-10.0,70.0,20.0,"jimeng-connect").on_hover_cursor(egui::CursorIcon::PointingHand);
        let settings=c.hit(307.0,FOOTER_Y-10.0,66.0,20.0,"jimeng-settings").on_hover_cursor(egui::CursorIcon::PointingHand);
        c.centered_text(241.0,FOOTER_Y,action,10.5,W::Semibold,if primary.hovered(){BRAND}else{theme::WHITE},H::Left);
        c.centered_text(RIGHT,FOOTER_Y,"接入设置",10.5,W::Regular,if settings.hovered(){theme::WHITE}else{theme::GRAY},H::Right);
        if primary.on_hover_text(&state.error).clicked(){
            if needs_login {self.connect_jimeng(c.ui.ctx());} else {self.refresh_jimeng(c.ui.ctx());}
        }
        if settings.clicked(){self.quota.detail_account=Some("@jimeng".into());self.open_feature_settings(6);}
        if self.settings.dabai.jimeng_enabled && self.dabai.jimeng.last.is_none_or(|t|t.elapsed()>=Duration::from_secs(300)){self.refresh_jimeng(c.ui.ctx());}
    }
    pub(crate) fn jimeng_details(&mut self, ui: &mut egui::Ui) {
        if profiles::clear_button(ui,"@jimeng"){
            self.settings.dabai.jimeng_enabled=false;
            self.settings.dabai.jimeng_pinned=false;
            self.settings.dabai.jimeng_hidden=true;
            self.dabai.jimeng=Default::default();
            self.settings.save();
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
            return;
        }
        let enabled = self.settings.dabai.jimeng_enabled;
        crate::extras::setting_row(ui,"显示即梦积分","用即梦官方工具读取当前账户余额。首次连接会在浏览器中请求授权。",&mut self.settings.dabai.jimeng_enabled);
        ui.add_enabled_ui(self.settings.dabai.jimeng_enabled,|ui|{
            crate::extras::setting_row(ui,crate::tr!("在灵动胶囊常驻","Pin on the capsule"),crate::tr!("显示即梦积分，悬停可查看完整余额。","Show Jimeng points. Hover to see the full balance."),&mut self.settings.dabai.jimeng_pinned);
        });
        if enabled && !self.settings.dabai.jimeng_enabled {
            if let Some(cancel) = &self.dabai.jimeng.cancel { cancel.store(true, Ordering::Release); }
        }
        if self.dabai.jimeng.busy.is_some() {
            ui.label(&self.dabai.jimeng.notice);
            if let Some(code) = &self.dabai.jimeng.code { ui.label(format!("网页验证码  {code}")); }
            ui.horizontal_wrapped(|ui| {
                if let Some(url) = &self.dabai.jimeng.url {
                    if ui.button("重新打开授权页").clicked() { self.pending.push(crate::app::Cmd::OpenUrl(url.clone())); }
                }
                if ui.button("取消").clicked() {
                    if let Some(cancel) = &self.dabai.jimeng.cancel { cancel.store(true, Ordering::Release); }
                }
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                let label = if self.dabai.jimeng.balance.is_some() || !self.settings.dabai.jimeng_cli.is_empty() {"登录即梦"} else {"连接即梦"};
                if ui.button(label).on_hover_text("如缺少客户端，将下载并校验即梦官方 Windows 工具").clicked() { self.connect_jimeng(ui.ctx()); }
                if self.settings.dabai.jimeng_enabled && ui.button("刷新积分").clicked() { self.refresh_jimeng(ui.ctx()); }
            });
            if !self.dabai.jimeng.error.is_empty() { ui.label(&self.dabai.jimeng.error); }
        }
        if let Some(n)=self.dabai.jimeng.balance { ui.label(format!("可用积分 {} · {} 更新",amount(n),self.dabai.jimeng.checked)); }
        ui.collapsing("官方工具位置", |ui| {
            ui.label("首次连接约需下载 37 MB。已有官方工具时可直接选择。");
            if !self.settings.dabai.jimeng_cli.is_empty() { ui.label(&self.settings.dabai.jimeng_cli); }
            ui.add_enabled_ui(self.dabai.jimeng.busy.is_none(), |ui| {
                if ui.button("选择已安装的 CLI").clicked() {
                    #[cfg(windows)]
                    if let Ok(paths)=crate::system::pick_files_for("选择即梦官方 CLI",false) { if let Some(path)=paths.first() {
                        self.settings.dabai.jimeng_cli=path.to_string_lossy().into_owned(); self.dabai.jimeng.balance=None;
                        self.connect_jimeng(ui.ctx());
                    }}
                }
                if !self.settings.dabai.jimeng_cli.is_empty() && ui.button("使用官方工具").clicked() {
                    self.settings.dabai.jimeng_cli.clear(); self.dabai.jimeng.balance=None; self.connect_jimeng(ui.ctx());
                }
            });
        });
    }
}
#[cfg(test)]
#[test]
fn capsule_desk_jimeng_balance_formats_and_preserves_unknown(){
    assert_eq!(credits(&serde_json::json!({"data":{"account":{"availableCredits":0}}})),Some(0.));
    assert_eq!(credits(&serde_json::json!({"available_credits":"2927.5"})),Some(2927.5));
    assert_eq!(credits(&serde_json::json!({"creditsAmount":90})),None);
    assert_eq!(credits(&serde_json::json!({"data":{"credits":{"available":"0"}}})),Some(0.));
    assert_eq!(amount(194.00000003),"194");assert_eq!(amount(2927.5),"2,927.5");
}
#[cfg(test)]
#[test]
#[ignore="supply a synthetic Dreamina CLI fixture"]
fn jimeng_fixture_executable_roundtrip(){
    let path=std::env::var_os("DABAI_JIMENG_FIXTURE").map(std::path::PathBuf::from).expect("fixture path");
    let path=find_cli(&path.to_string_lossy()).unwrap();
    for (reply,expected) in [(r#"{"data":{"account":{"availableCredits":2927.5}}}"#,Some(2927.5)),(r#"{"available_credits":0}"#,Some(0.)),(r#"{"usedCredits":123}"#,None)]{
        std::env::set_var("DABAI_FIXTURE_REPLY",reply);
        assert_eq!(link::read_account(&path, &AtomicBool::new(false)).ok(),expected);
    }
    std::env::remove_var("DABAI_FIXTURE_REPLY");
}

#[cfg(test)]
#[test]
#[ignore="supply a synthetic login/wait/account executable"]
fn jimeng_device_fixture_roundtrip(){
    let path=std::env::var("DABAI_JIMENG_DEVICE_FIXTURE").unwrap();
    let mut challenged=false;
    let result=link::connect(&path,&AtomicBool::new(false),|event| {
        if let Progress::Authorize{url,user_code}=event{
            assert!(url.starts_with("https://jimeng.jianying.com/"));
            assert!(user_code.is_none());
            challenged=true;
        }
    });
    assert!(challenged);
    assert_eq!(result,Ok(2927.5));
}
