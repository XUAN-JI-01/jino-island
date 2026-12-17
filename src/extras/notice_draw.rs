use super::notice_types::{bluetooth_hud_status, bluetooth_notice_content, network_hud_text};
use super::signals::{messenger_icon, notice_icon};
use super::{
    size, theme, Alert, AlertSource, App, Card, Cmd, Color32, HealthReminder, Rect, SystemHud, H, W,
};
use super::{HUD_TRACK_W, HUD_TRACK_X, HUD_W};
use crate::app::{BAR_H, FOCUS_PAGE, TODO_PAGE};

fn percentage(detail:&str)->Option<u8>{
    let (prefix,_)=detail.split_once('%')?;
    prefix.rsplit(|c:char|!c.is_ascii_digit()).next()?.parse::<u8>().ok().filter(|v|*v<=100)
}
fn fitted(
    c: &Card,
    x: f32,
    y: f32,
    width: f32,
    text: &str,
    points: f32,
    weight: W,
    color: Color32,
    align: H,
) {
    c.centered_text(
        x,
        y,
        &c.fit(text, points, weight, width),
        points,
        weight,
        color,
        align,
    );
}
fn two_lines(c: &Card, x: f32, width: f32, title: &str, message: &str) {
    fitted(
        c,
        x,
        14.,
        width,
        title,
        11.,
        W::Semibold,
        theme::WHITE,
        H::Left,
    );
    fitted(
        c,
        x,
        30.,
        width,
        message,
        10.5,
        W::Regular,
        theme::GRAY,
        H::Left,
    );
}
pub(super) fn notice_button(c: &Card, x: f32, y: f32, width: f32, label: &str, id: &str) -> bool {
    let Some(area) = c.edge_control(x, y, width, 20.) else {
        return false;
    };
    let (response, surface) = crate::paint::capsule(
        &area,
        x,
        y,
        width,
        20.,
        id,
        theme::BTN,
        theme::BTN_HOVER,
    );
    surface.centered_text(
        x + width * 0.5,
        y + 10.,
        label,
        10.5,
        W::Semibold,
        theme::WHITE,
        H::Center,
    );
    response.clicked()
}
fn meeting_action(c: &Card, x: f32, text: &str, key: &str, level: u8, hint: &str) -> bool {
    let (response, skin) = crate::paint::capsule(
        c,
        x,
        98.,
        72.,
        24.,
        key,
        Color32::from_gray(level),
        Color32::from_gray(level + 14),
    );
    skin.centered_text(
        x + 36.,
        110.,
        text,
        10.5,
        W::Semibold,
        theme::WHITE,
        H::Center,
    );
    if hint.is_empty() {
        response.clicked()
    } else {
        response.on_hover_text(hint).clicked()
    }
}
fn symbol(c: &Card, key: &str, x: f32, y: f32, size: f32, ink: Color32) {
    crate::desk_ui::icon(c, key, x - size / 2., y - size / 2., size, ink);
}

fn progress_ring(c: &Card, progress: Option<f32>, start: f32, arc: Color32) {
    let (x, y) = (HUD_W - 18., BAR_H / 2.);
    const RADIUS: f32 = 8.8;
    const STROKE: f32 = 2.6;
    c.ring(x,y,RADIUS,STROKE,Color32::from_gray(35));
    if let Some(fraction)=progress.filter(|p|*p>0.) {
        if fraction>=1. {
            c.ring(x,y,RADIUS,STROKE,arc);
        } else {
            let end=start+std::f32::consts::TAU*fraction;
            c.arc(x,y,RADIUS,start,end,STROKE,arc);
            for a in [start,end]{c.circle(x+RADIUS*a.cos(),y+RADIUS*a.sin(),STROKE/2.,arc);}
        }
    }
}
fn meter(c: &Card, icon: &str, progress: Option<f32>, start: f32, arc: Color32, glyph: Color32) {
    progress_ring(c,progress,start,arc);
    symbol(c,icon,HUD_W-18.,BAR_H/2.,10.,glyph);
}

pub(super) fn small_meter(c:&Card,item:&Alert,fresh:bool){
    let top=-std::f32::consts::FRAC_PI_2;
    let level=percentage(&item.body);
    match item.hud(){
        Some(SystemHud::Peripheral)=>{
            if item.title.starts_with("打印") || item.title=="正在打印" {
                let (key,ratio,ink)=match item.title.as_str() {
                    "正在打印"=>("printer",level.map(|v|v as f32/100.),theme::BLUE),
                    "打印完成"=>("printer",Some(1.),theme::GREEN),
                    _=>("circle-x",None,Color32::from_rgb(255,84,84)),
                };
                meter(c,key,ratio,top,ink,ink);
            }else{super::signals::notice_icon(c,HUD_W-18.,BAR_H/2.,item);}
        }
        Some(SystemHud::Volume)=>{
            let fraction=level.map(|v|v as f32/100.);
            meter(c,if level==Some(0){"volume-x"}else{"volume-2"},fraction,top,theme::WHITE,theme::WHITE);
            if let Some(value)=fraction {
                crate::visual::emission::volume_badge(c,c.pos(HUD_W-18.,BAR_H/2.),value,fresh);
            }
        }
        Some(SystemHud::PowerConnected)=>battery_meter(c,"zap",level,theme::GREEN),
        Some(SystemHud::FullPower)=>battery_meter(c,"circle-check",Some(100),theme::GREEN),
        _=>battery_meter(c,"battery-low",level,theme::GREEN),
    }
}

fn battery_meter(c:&Card, icon:&str, percent:Option<u8>, color:Color32){
    meter(c,icon,percent.map(|p|f32::from(p.min(100))/100.),-std::f32::consts::FRAC_PI_2,color,theme::WHITE);
}

fn caption(c: &Card, text: &str, ink: Color32, trailing: f32) {
    let width=HUD_W - trailing;
    fitted(c,width/2.,BAR_H/2.,width-6.,text,12.,W::Semibold,ink,H::Center);
}

fn bluetooth_hud(c: &Card, notice: &Alert, time:f64, app:&App) {
    use crate::bt::DeviceKind::*;
    let (name,raw,battery)=bluetooth_notice_content(&notice.body);
    let event=notice.bluetooth.map(|(_,event)|event);
    let disconnected=event.map_or(raw=="已断开",|e|e.disconnected());
    let status=event.map_or_else(||bluetooth_hud_status(raw),|e|e.status());
    let separator=if crate::locale::is_english() {" · "} else {""};
    let suffix=format!("{separator}{status}");
    let device=notice.wireless_device(&app.wireless_devices);
    let live=device.filter(|d|!disconnected && d.peer_online!=Some(false) && !d.stale_at(std::time::Instant::now()));
    let level=if !disconnected && device.is_some(){live.and_then(|d|d.battery)}else{battery.or(notice.last_wireless_battery)};
    let kind=live.map_or_else(|| notice.bluetooth.map_or(Other,|v| v.0), |d| d.icon_kind());
    let charging=kind==Mouse && !disconnected &&
        (event==Some(crate::extras::WirelessEvent::Charging) || live.is_some_and(|d|crate::bluetooth_ui::charge(d,None)==Some(true)));
    let power_slot=!charging && matches!(event,Some(crate::extras::WirelessEvent::ReceiverInserted|crate::extras::WirelessEvent::Connected)) && notice.wireless_id.is_some();
    let show_value=power_slot && level.is_some();
    let reading=level.filter(|_| show_value).map(|n|format!("{n}%")).unwrap_or_default();
    const LABEL: f32 = 11.;
    let trailing=36.+if show_value{c.text_w(&reading,10.,W::Semibold)+4.}else{0.};
    let label_width=(HUD_W-trailing-6.).max(0.);
    let available=(label_width-c.text_w(&suffix,LABEL,W::Semibold)).max(0.);
    let display=if disconnected {
        name.strip_suffix("（有线）").unwrap_or(name)
    }else if matches!(event, Some(crate::extras::WirelessEvent::ReceiverInserted | crate::extras::WirelessEvent::Connected))
        && notice.wireless_id.as_deref().is_some_and(|id|id.starts_with("usb:")) {
        device.map_or(name,|d|app.settings.dabai.wireless_name(&d.id,d.compact_name()))
    }else{name};
    let short=if event==Some(crate::extras::WirelessEvent::ReceiverInserted)
        && c.text_w(display,LABEL,W::Semibold)>available
        && !notice.wireless_id.as_ref().is_some_and(|id|app.settings.dabai.wireless_aliases.contains_key(id)) {
        display.strip_suffix("接收器").map(str::trim_end).filter(|s|!s.is_empty()).unwrap_or(display)
    }else{display};
    let name=c.fit(short,LABEL,W::Semibold,available);
    let label=format!("{name}{suffix}");
    let text_color=if disconnected {Color32::from_gray(178)}else{theme::WHITE};
    c.centered_status_line((HUD_W-trailing)/2.,BAR_H/2.,&label,LABEL,text_color);
    let battery=level;
    if charging {
        crate::bluetooth_ui::charging_mouse_ring(c,HUD_W-18.,BAR_H/2.,10.1,2.6,11.,time);
    } else {
        if show_value {c.centered_text(HUD_W-32.,BAR_H/2.,&reading,10.,W::Semibold,theme::WHITE,H::Right);}
        let ink=battery.map_or(theme::GRAY,crate::bluetooth_ui::level_color);
        progress_ring(c,battery.map(|p|f32::from(p.min(100))/100.),-std::f32::consts::FRAC_PI_2,ink);
        super::signals::device_icon_tinted(c,kind,HUD_W-23.5,BAR_H/2.-5.5,11.,theme::WHITE);
    }
    let hint=match (disconnected, battery) {
        (true,Some(p))=>format!("{} · {} {p}%",notice.display_body(),crate::tr!("上次电量","Last battery level")),
        _ if power_slot && level.is_none()=>format!("{} · {}",notice.display_body(),crate::tr!("电量未知","Battery unknown")),
        _=>notice.display_body().into_owned(),
    };
    c.hit(HUD_W-32.,0.,32.,BAR_H,"wireless-power").on_hover_text(hint);
}
impl App {
    pub(crate) fn draw_notice(
        &mut self,
        card: &Card,
        panel: Rect,
        notice: &Alert,
        commands: &mut Vec<Cmd>,
    ) {
        let view = card.clipped(0., 0., panel.width(), panel.height());
        if let AlertSource::MailCode(account, uid) = &notice.source {
            self.draw_code(&view, account, *uid, commands);
            return;
        }
        if let Some(client) = notice.messenger() {
            messenger_icon(&view, 22., 22., client);
            view.circle(31., 14., 2.6, Color32::from_rgb(255, 72, 72));
            two_lines(
                &view,
                44.,
                154.,
                notice.display_title(),
                &notice.display_body(),
            );
            if notice_button(
                &view,
                206.,
                12.,
                52.,
                crate::tr!("查看", "View"),
                "messenger-view",
            ) {
                commands.push(Cmd::ViewMessenger(
                    notice.unread.unwrap_or_else(|| self.latest_unread(client)),
                ));
            }
            if notice_button(
                &view,
                265.,
                12.,
                52.,
                crate::tr!("关闭", "Dismiss"),
                "messenger-dismiss",
            ) {
                if let Some(unread) = notice.unread.filter(|_| client.adapter().dismiss_unread) {
                    self.discard_unread(unread);
                }
                self.dismiss_banner();
            }
        } else if notice.source != AlertSource::Internal {
            two_lines(&view, 16., 198., &notice.title, &notice.body);
            crate::paint::bell(
                &view,
                310.,
                22.,
                theme::GRAY,
                crate::paint::bell_swing(self.t - notice.at),
            );
            view.circle(314., 17.5, 2., Color32::from_rgb(255, 72, 72));
            if notice_button(
                &view,
                226.,
                12.,
                60.,
                crate::tr!("关闭", "Dismiss"),
                "external-dismiss",
            ) {
                self.dismiss_banner();
            }
        } else if let Some((event, _)) = &notice.meeting {
            self.meeting_banner(&view, notice, event);
        } else if let Some(hud) = notice.hud() {
            // The card may already include extra height for Jino's face.
            // Use the panel's center in card coordinates exactly once.
            self.system_banner(&view,notice,hud,(panel.center().y-view.origin.y)/view.s);
        } else {
            self.reminder_banner(&view, notice);
        }
    }
    fn dismiss_banner(&mut self) {
        self.notice = None;
        self.notification_bell_until = 0.;
    }
    fn draw_code(&mut self, c: &Card, account: &str, uid: u32, commands: &mut Vec<Cmd>) {
        let Some(message) =
            self.mail
                .alert_code_item(account, uid, self.t, self.settings.mail_code_hide_seconds)
        else {
            return;
        };
        let value = message.code.as_deref().unwrap_or("");
        crate::paint::bell(c, 22., 30., theme::GRAY, 0.);
        fitted(
            c,
            135.,
            16.,
            126.,
            &message.from,
            11.,
            W::Regular,
            theme::GRAY,
            H::Center,
        );
        let font = (27. * 126. / c.text_w(value, 27., W::Bold).max(1.)).min(27.);
        c.centered_text(135., 39., value, font, W::Bold, theme::GREEN, H::Center);
        if notice_button(
            c,
            204.,
            20.,
            52.,
            crate::tr!("复制", "Copy"),
            &format!("mail-code-copy:{account}:{uid}"),
        ) {
            let copied = value.to_owned();
            self.notice = None;
            self.code_copied(&copied);
            commands.push(Cmd::Copy(copied));
        }
    }
    fn meeting_banner(&mut self, c: &Card, notice: &Alert, event: &crate::mail::Meeting) {
        let now = chrono::Local::now();
        let Some(start) = chrono::DateTime::from_timestamp(event.start, 0)
            .map(|u| u.with_timezone(&chrono::Local))
        else {
            return;
        };
        let seconds = event.start.saturating_sub(now.timestamp());
        let eta = if seconds > 0 {
            crate::tr!("{} 分钟后","In {} min";seconds.saturating_add(59)/60)
        } else {
            crate::tr!("正在开始", "Starting").to_owned()
        };
        let badge_width = c.text_w(&eta, 10.5, W::Semibold) + 16.;
        notice_icon(&c.scaled(34., 46., 36. / 28.), 34., 46., notice);
        c.centered_text(
            64.,
            33.,
            &start.format("%H:%M").to_string(),
            30.,
            W::Semibold,
            theme::WHITE,
            H::Left,
        );
        c.fill(
            344. - badge_width,
            23.,
            badge_width,
            20.,
            10.,
            Color32::from_gray(28),
        );
        c.centered_text(
            344. - badge_width / 2.,
            33.,
            &eta,
            10.5,
            W::Semibold,
            theme::WHITE,
            H::Center,
        );
        let max_scroll = (c.text_w(&event.title, size::TITLE, W::Semibold) - 280.).max(0.);
        let offset = ((self.t - notice.at - 1.2) as f32 * 24.).clamp(0., max_scroll);
        c.clipped(64., 52., 280., 24.).centered_text(
            64. - offset,
            64.,
            &event.title,
            size::TITLE,
            W::Semibold,
            theme::WHITE,
            H::Left,
        );
        c.seg((16., 84.), (344., 84.), 0.6, Color32::from_gray(36));
        let prefix = if now.date_naive() == start.date_naive() {
            crate::tr!("今天 · ", "Today · ")
        } else {
            ""
        };
        c.centered_text(
            16.,
            110.,
            &format!(
                "{prefix}{}",
                start.format(crate::tr!("%-m月%-d日", "%b %-d"))
            ),
            11.,
            W::Regular,
            Color32::from_gray(174),
            H::Left,
        );
        if meeting_action(
            c,
            188.,
            crate::tr!("关闭", "Dismiss"),
            "meeting-dismiss",
            32,
            crate::tr!(
                "关闭本次提醒，日程仍保留",
                "Dismiss this alert and keep the event"
            ),
        ) {
            self.notice = None;
        } else if meeting_action(
            c,
            272.,
            crate::tr!("查看", "View"),
            "meeting-action",
            42,
            "",
        ) {
            self.notice = None;
            self.open_calendar(Some(event.clone()));
        }
    }
    fn system_banner(&mut self, c: &Card, item: &Alert, hud: SystemHud, center: f32) {
        let mut track = c.shifted(0., center - BAR_H / 2.);
        track.status_type=true;
        let c=&track;
        let (x,y)=(HUD_W-18.,BAR_H/2.);
        let red=Color32::from_rgb(255,84,84);
        match hud {
            SystemHud::Volume => self.draw_volume_hud(c,self.t-item.at<0.55),
            SystemHud::Bluetooth => bluetooth_hud(c,item,self.t,self),
            SystemHud::InputLanguage | SystemHud::CapsLock | SystemHud::NumLock => {
                caption(c,if hud==SystemHud::InputLanguage {crate::tr!("输入语言","Language")} else {item.display_title()},theme::WHITE,34.);
                super::signals::key_state(c,x,y,hud,item);
            }
            SystemHud::Network => {
                let (name,raw)=item.body.split_once(" · ").unwrap_or(("网络",&item.body));
                let on=raw.ends_with("已连接");
                let label=format!("{} {}",network_hud_text(name), network_hud_text(raw).trim_start_matches("网络"));
                caption(c,&label,if on{theme::GREEN}else{theme::WHITE},36.);
                super::signals::network_state(c,x,y,item);
            }
            SystemHud::Music => {
                if self.media.title.trim().is_empty() {
                    caption(c,&item.body,theme::WHITE,37.);
                } else {
                    self.resident_lyric_line(c.ui.ctx()).paint(c,1.,HUD_W-37.,BAR_H,
                        crate::bar_layout::animations_enabled() && c.ui.style().animation_time>0.);
                }
                self.resident_wave(c,x,y);
                let action=c.hit(0.,0.,HUD_W,BAR_H,"music-banner-open")
                    .on_hover_cursor(eframe::egui::CursorIcon::PointingHand)
                    .on_hover_text(crate::tr!("打开音乐卡片","Open music card"));
                if c.capsule_activated(&action) {
                    self.dismiss_banner();
                    self.show_page(crate::app::MUSIC_PAGE);
                }
            }
            SystemHud::Peripheral => {
                let (key,ink)=match item.title.as_str(){
                    "蓝牙已开启"=>("radio-bluetooth",theme::GREEN),"蓝牙已关闭"=>("bluetooth-off",red),
                    "USB 已接入"=>("usb",theme::GREEN),"USB 已弹出"=>("triangle",theme::GRAY),
                    "正在打印"=>("printer",theme::BLUE), "打印已取消"=>("circle-x",red),_=>("circle-check",theme::GREEN),
                };
                caption(c,item.display_title(),if matches!(item.title.as_str(),"USB 已接入"|"打印完成"|"蓝牙已开启"){ink}else{theme::WHITE},36.);
                let top=-std::f32::consts::FRAC_PI_2;
                match item.title.as_str() {
                    "正在打印" => {
                        let measured=percentage(&item.body);
                        let moving=measured.is_none() && crate::bar_layout::animations_enabled() && c.ui.style().animation_time>0.;
                        let start=if moving {top+(self.t as f32%1.8)*std::f32::consts::TAU/1.8}else{top};
                        if moving {c.ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));}
                        meter(c,"printer",Some(measured.map_or(0.27,|p|f32::from(p)/100.)),start,ink,ink);
                    }
                    "打印完成"=>meter(c,"printer",Some(1.),top,ink,ink),
                    "打印已取消"=>meter(c,"circle-x",None,top,ink,ink),
                    "USB 已弹出"=>{
                        symbol(c,"triangle",x,y-1.5,12.,ink);
                        c.fill(x-5.5,y+5.8,11.,1.4,0.7,ink);
                    }
                    _=>symbol(c,key,x,y,17.,ink),
                }
            }
            SystemHud::FullPower | SystemHud::PowerConnected | SystemHud::OnBattery => {
                let level=percentage(&item.body);
                let (label,key)=match hud {
                    SystemHud::OnBattery=>(crate::tr!("电池供电","On battery"),"battery-low"),
                    SystemHud::FullPower=>(crate::tr!("充电完成","Fully charged"),"circle-check"),
                    _ if level.is_some()=>(crate::tr!("正在充电","Charging"),"zap"),
                    _=>(item.display_title(),"plug-zap"),
                };
                caption(c,label,theme::WHITE,36.);
                battery_meter(c,key,level,theme::GREEN);
                c.hit(x-14.,0.,28.,BAR_H,"battery-banner").on_hover_text(item.display_body());
            }
        }
    }

    fn reminder_chip(c:&Card,label:&str,width:f32)->f32 {
        const HEIGHT:f32=16.;
        let inset=(BAR_H-HEIGHT)*0.5;
        let left=HUD_W-inset-width;
        c.fill(left,inset,width,HEIGHT,HEIGHT*0.5,Color32::from_gray(35));
        c.centered_text(left+width*0.5,BAR_H*0.5,label,10.,W::Semibold,theme::WHITE,H::Center);
        inset+width+5.
    }

    pub(crate) fn draw_slim_reminder(&mut self,c:&Card,item:&Alert){
        let styled=Card{status_type:true,..c.clone()};
        let c=&styled;
        let (x,y)=(HUD_W-23.,BAR_H/2.);
        let mut trailing=40.;
        let label=if let Some((event,_))=&item.meeting {
            let clock=chrono::DateTime::from_timestamp(event.start,0)
                .map(|t|t.with_timezone(&chrono::Local).format("%H:%M").to_string()).unwrap_or_default();
            trailing=Self::reminder_chip(c,&clock,40.);
            &event.title
        }else if let Some(kind)=item.health(){
            let (key,text,ink)=match kind {
                HealthReminder::Water=>("glass-water",crate::tr!("喝点水吧","Drink some water"),theme::CYAN),
                HealthReminder::Sit=>("armchair",crate::tr!("起身走走吧","Time to stretch"),theme::GREEN),
            };
            symbol(c,key,x,y,18.,ink);
            if c.hit(x-16.,0.,32.,BAR_H,"health-log").on_hover_text(kind.label()).clicked(){
                self.dismiss_banner();
                match kind {HealthReminder::Water=>self.drink_water(),HealthReminder::Sit=>self.stood_up()}
            }
            text
        }else if item.title=="天气预警"{
            let name=item.body.lines().next().unwrap_or("天气预警");
            let color=crate::weather_ui::hazards::color(name);
            c.fill(HUD_W-32.,6.,24.,18.,8.,color);
            c.centered_text(HUD_W-20.,15.,"!",14.,W::Bold,Color32::BLACK,H::Center);
            name
        }else if item.title=="电量偏低"{
            battery_meter(c,"battery-low",percentage(&item.body),Color32::from_rgb(255,84,84));
            item.display_title()
        }else{
            trailing=Self::reminder_chip(c,crate::tr!("查看","View"),36.);
            &item.body
        };
        let width=HUD_W-trailing-6.;
        let overflow=(c.text_w(label,12.,W::Semibold)-width).max(0.);
        if (item.meeting.is_some()||item.title=="天气预警") && overflow>0. {
            let offset=((self.t-item.at-1.2).max(0.) as f32*24.).min(overflow);
            c.clipped(3.,0.,width,BAR_H).centered_text(3.-offset,y,label,12.,W::Semibold,theme::WHITE,H::Left);
        }else{caption(c,label,theme::WHITE,trailing);}
        let width=if item.health().is_some(){HUD_W-40.}else{HUD_W};
        let action=c.hit(0.,0.,width,BAR_H,"slim-reminder").on_hover_text(item.display_body());
        if c.capsule_activated(&action) {
            if let Some(kind)=item.health(){ self.confirm_health_reminder(kind); }
            else if item.title=="电量偏低"{self.dismiss_banner();}
            else if item.meeting.is_some(){self.notice_details=!self.notice_details;}
            else{self.open_reminder_page(item);}
        }
    }
    fn reminder_banner(&mut self, c: &Card, item: &Alert) {
        let kind = item.health();
        notice_icon(c, 22., 22., item);
        two_lines(
            c,
            43.,
            if kind.is_some() { 125. } else { 195. },
            item.display_title(),
            &item.display_body(),
        );
        if let Some(kind) = kind {
            let (read, key, cta) = match kind {
                HealthReminder::Water => (
                    "water-confirm-read",
                    "water-confirm",
                    crate::tr!("喝一口", "Log Drink"),
                ),
                HealthReminder::Sit => (
                    "sit-confirm-read",
                    "sit-confirm",
                    crate::tr!("起身了", "Stood Up"),
                ),
            };
            let marked = notice_button(c, 181., 12., 62., crate::tr!("知道了", "Got it"), read);
            if notice_button(c, 250., 12., 68., cta, key) {
                self.notice = None;
                match kind {
                    HealthReminder::Water => self.drink_water(),
                    HealthReminder::Sit => self.stood_up(),
                };
            }
            if c.hit(0., 0., 175., 44., "health-notice-confirm").clicked() || marked {
                self.confirm_health_reminder(kind);
            }
            return;
        }
        let focus = item.page == FOCUS_PAGE;
        let low = item.title == "电量偏低";
        let cta = if focus {
            crate::tr!("开始", "Start")
        } else if low {
            crate::tr!("知道了", "Got it")
        } else {
            crate::tr!("查看", "View")
        };
        if !notice_button(c, 257., 12., 60., cta, "notice-action") {
            return;
        }
        self.notice = None;
        if low {
            return;
        }
        if focus {
            self.pomo.running = true;
            return;
        }
        self.open_reminder_page(item);
    }
    fn open_reminder_page(&mut self,item:&Alert){
        self.dismiss_banner();
        if item.title=="天气预警" {self.show_page(crate::app::WEATHER_PAGE);return;}
        if item.page >= 6 {
            self.settings_tab = 6;
            self.open_settings();
            return;
        }
        self.show_page(item.page);
        if item.page == TODO_PAGE {
            let order = self.todos.display_order(&self.today);
            if let Some(position) = order.iter().position(|&i| {
                let task = &self.todos.items[i];
                task.text == item.body && !task.done_for(&self.today)
            }) {
                self.todo_first = position.min(order.len().saturating_sub(3));
            }
        }
    }
    pub(crate) fn draw_volume_hud(&mut self, c: &Card, fresh:bool) {
        let (volume, muted) = self.volume_ui.unwrap_or_default();
        let volume = volume.min(100);
        let speaker = c.hit(HUD_W - 42., 1., 40., BAR_H - 2., "volume-mute").on_hover_text(crate::tr!("切换静音","Toggle mute"));
        if speaker.clicked() && c.live {
            self.volume_ui = Some((volume, !muted));
            self.volume_quiet_until = self.t + 0.9;
            self.pending.push(Cmd::ToggleMute);
        }
        let slider = c.hit_drag(HUD_TRACK_X, 1., HUD_TRACK_W, BAR_H-2., "volume-track");
        let requested = if slider.clicked() || slider.dragged() {
            slider
                .interact_pointer_pos()
                .map(|p| (c.to_local(p).x - HUD_TRACK_X) * 100. / HUD_TRACK_W)
        } else if slider.hovered() && c.live {
            let dy = c.ui.input(|i| i.raw_scroll_delta.y);
            (dy.abs() > 0.5).then_some(volume as f32 + dy / 30.)
        } else {
            None
        };
        if let Some(new) = requested.map(|v| v.clamp(0., 100.).round() as u32) {
            if self.volume_ui.map(|v| v.0) != Some(new) || muted {
                self.volume_ui = Some((new, false));
                self.volume_quiet_until = self.t + 0.9;
                self.pending.push(Cmd::SetVolume(new));
            }
        }
        let (level, mute) = self.volume_ui.unwrap_or((volume, muted));
        let down = slider.dragged()
            || slider.is_pointer_button_down_on()
            || speaker.is_pointer_button_down_on();
        let height = if down { 7. } else { 5. };
        let top = BAR_H/2. - height / 2.;
        let target = if mute { 0. } else { level as f32 / 100. };
        self.volume_a =
            crate::anim::approach(self.volume_a, target, if down { 34. } else { 13. }, self.dt);
        c.fill(
            HUD_TRACK_X,
            top,
            HUD_TRACK_W,
            height,
            height / 2.,
            Color32::from_white_alpha(if down { 46 } else { 34 }),
        );
        if self.volume_a > 0. {
            let filled = (HUD_TRACK_W * self.volume_a).max(height);
            let color = if mute {
                Color32::from_gray(150)
            } else {
                theme::WHITE
            };
            c.fill(HUD_TRACK_X, top, filled, height, height / 2., color);
            c.fill(
                HUD_TRACK_X,
                top + 0.8,
                (filled - 1.2).max(0.),
                height * 0.4,
                height * 0.2,
                Color32::from_white_alpha(64),
            );
            if down {
                c.circle(
                    HUD_TRACK_X + filled - height / 2.,
                    BAR_H/2.,
                    height * 0.95,
                    color,
                );
            }
        }
        crate::visual::emission::narrow(c,slider.id,c.rect(HUD_TRACK_X,BAR_H/2.-10.,HUD_TRACK_W,20.),
            false,level as f32/100.,self.volume_a,fresh && !mute);
        let caption = if mute {
            "0%".into()
        } else {
            format!("{level}%")
        };
        c.centered_text(
            HUD_W - 26.,
            BAR_H/2.,
            &caption,
            10.5,
            if down { W::Semibold } else { W::Regular },
            if mute { theme::GRAY } else { theme::WHITE },
            H::Center,
        );
    }
}
