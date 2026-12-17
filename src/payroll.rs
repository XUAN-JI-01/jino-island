//! Salary estimates and the live capsule readout.
mod estimate;
mod celebrations;
mod scene_settings;
pub(crate) use scene_settings::SceneSettings;

#[derive(Clone, Debug, PartialEq)]
pub struct SceneWages(Preferences);

impl SceneWages {
    pub(crate) fn current(&self, now: chrono::DateTime<Local>) -> Option<(String, f32)> {
        let s = self.0.calculate(now.timestamp(), now.offset().local_minus_utc()/60).ok()?;
        if !s.summary.is_empty() || s.daily <= 0. { return None; }
        let earned = s.earned_at(now.timestamp());
        Some((money(earned), (earned / s.daily).clamp(0.,1.) as f32))
    }
}
use crate::{
    app::{App, PAYROLL_PAGE},
    paint::{Card, H},
    theme::{self, W},
};
use chrono::Local;
use eframe::egui::{self, Color32};
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub(crate) const ACCENT: Color32 = Color32::from_rgb(111, 219, 162);
const TRACK_LEFT: f32 = 44.;
const TRACK_RIGHT: f32 = crate::app::PW - TRACK_LEFT;
const TRACK_CENTER: f32 = 107.;
const TRACK_HEIGHT: f32 = 4.5;
const PET_WIDTH: f32 = 38.;
const PET_HEIGHT: f32 = 20.;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Break {
    from: String,
    to: String,
    paid: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Preferences {
    pub monthly: f64,
    start: String,
    end: String,
    days: [bool; 7],
    breaks: Vec<Break>,
    custom: bool,
    from: u8,
    to: u8,
    payday: u8,
    pin: bool,
    display: u8,
    remind: bool,
    last_notice: String,
    lunch_reminder: bool,
    lunch_at: String,
    offwork_fireworks: bool,
    last_lunch: Option<chrono::NaiveDate>,
    last_fireworks: Option<chrono::NaiveDate>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            monthly: 0.0,
            start: "09:00".into(),
            end: "18:00".into(),
            days: [true, true, true, true, true, false, false],
            breaks: vec![Break {
                from: "12:00".into(),
                to: "13:30".into(),
                paid: false,
            }],
            custom: false,
            from: 16,
            to: 15,
            payday: 0,
            pin: false,
            display: 0,
            remind: true,
            last_notice: String::new(),
            lunch_reminder: false,
            lunch_at: "12:00".into(),
            offwork_fireworks: false,
            last_lunch: None,
            last_fireworks: None,
        }
    }
}
#[derive(Default)]
struct Summary {
    phase: String,
    summary: String,
    seconds: i64,
    earned: f64,
    daily: f64,
    rate: f64,
    active: bool,
    shift_start: i64,
    shift_end: i64,
    shift_origin: i64,
    breaks: Vec<ShiftBreak>,
    next_start: i64,
    next_boundary: i64,
    shifts_per_cycle: u8,
    payday: Option<Payday>,
    notice: Option<PayNotice>,
}
fn money_cells(c:&Card, key:&str, mut right:f32, cy:f32, text:&str, size:f32) {
    let digit=crate::paint::numeric_width(c.ui.ctx(),"0",size,W::Semibold);
    let reference = c.galley("0123456789", size, W::Semibold, theme::WHITE);
    let height = reference.mesh_bounds.height() / c.s + 1. / (c.s * c.ui.ctx().pixels_per_point());
    for (place,ch) in text.bytes().rev().enumerate() {
        let buf=[ch];
        let label=std::str::from_utf8(&buf).unwrap_or("");
        let step=if ch.is_ascii_digit(){digit}else{c.text_w(label,size,W::Semibold)};
        let center=right-step/2.;
        let cell = if ch.is_ascii_digit() {
            c.clipped(right-step-1., cy-height*0.5, step+2., height).rolling((key, place))
        } else { c.clone() };
        cell.tabular_text(center, cy, label, size, W::Semibold, theme::WHITE, H::Center);
        right-=step;
    }
}

struct ShiftBreak { from:i64, to:i64, paid:bool }
struct Payday {
    countdown: String,
}
struct PayNotice {
    id: String,
}
/// Integrate each paid interval once. The horizontal parts show unpaid time and
/// the muted continuation is the rest of the configured shift.
fn earnings_profile(c: &Card, shift: &Summary, now: i64) {
    if shift.daily <= 0. || shift.shift_end <= shift.shift_start || shift.phase=="day-off" { return; }
    let (left,right,top,bottom)=(229.,TRACK_RIGHT,54.,77.);
    let span=(shift.shift_end-shift.shift_start) as f64;
    let cursor=now.clamp(shift.shift_start,shift.shift_end);
    let mut points=vec![shift.shift_start,cursor,shift.shift_end];
    for pause in shift.breaks.iter().filter(|p| !p.paid) {
        for at in [pause.from,pause.to] {
            points.push((shift.shift_origin+at).clamp(shift.shift_start,shift.shift_end));
        }
    }
    points.sort_unstable();
    points.dedup();
    let x=|at| left+(right-left)*((at-shift.shift_start) as f64/span) as f32;
    let y=|cash:f64| bottom-(bottom-top)*(cash/shift.daily).clamp(0.,1.) as f32;
    let mut cash=0.;
    let mut marker=(left,bottom);
    for edge in points.windows(2) {
        let (start,end)=(edge[0],edge[1]);
        let elapsed=start-shift.shift_origin;
        let unpaid=shift.breaks.iter().any(|p| !p.paid && p.from<=elapsed && elapsed<p.to);
        let next=if unpaid {cash} else {cash+shift.rate*(end-start) as f64};
        let (a,b)=((x(start),y(cash)),(x(end),y(next)));
        let past=end<=cursor;
        if past {
            c.poly(&[a,b,(b.0,bottom),(a.0,bottom)],crate::paint::alpha(ACCENT,0.13));
            marker=b;
        }
        c.seg(a,b,if past {1.75}else{1.},crate::paint::alpha(ACCENT,if past {1.}else{0.39}));
        cash=next;
    }
    c.seg((left,bottom+2.),(right,bottom+2.),0.65,crate::paint::alpha(theme::GRAY,0.35));
    c.circle(marker.0,marker.1,4.,crate::paint::alpha(ACCENT,0.20));
    c.circle(marker.0,marker.1,2.,ACCENT);
}
fn money(amount: f64) -> String {
    let formatted = format!("{amount:.2}");
    let (whole, cents) = formatted.split_once('.').unwrap_or((&formatted, "00"));
    let mut out = String::with_capacity(formatted.len() + whole.len() / 3);
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 { out.push(','); }
        out.push(digit);
    }
    format!("{out}.{cents}")
}
impl Summary {
    fn earned_at(&self, now: i64) -> f64 {
        let grows = matches!(self.phase.as_str(), "working" | "paid-break");
        let elapsed = if grows {
            (now.min(self.next_boundary) - self.seconds).max(0)
        } else {
            0
        };
        (self.earned + self.rate * elapsed as f64).clamp(0.0, self.daily.max(0.0))
    }
    fn state_name(&self) -> &str {
        match self.phase.as_str() {
            "working" => "上班中",
            "paid-break" => "带薪休息",
            "unpaid-break" => "休息中",
            "before" => "尚未上班",
            "day-off" => "休息日",
            "done" => "已下班",
            _ => "未设置",
        }
    }
    fn pin_text(&self,display:u8,now:i64)->String {
        if display==3 {return self.payday.as_ref().map(|d|d.countdown.clone()).unwrap_or_else(||"发薪日待设".into());}
        if !self.summary.is_empty(){return "待设置".into();}
        if display==1 || display==2 && now.div_euclid(8)%2==1 {self.countdown(now)}
        else {money(self.earned_at(now))}
    }
    fn pin_width(&self,ctx:&egui::Context,display:u8,now:i64)->f32 {
        let measure=|text:&str|crate::paint::resident_width(ctx,text);
        let cash=||measure(&money(self.daily.max(0.0)));
        let countdown=||measure("00:00:00").max(measure(&self.countdown(self.seconds)));
        if self.summary.is_empty() {
            match display {
                1 => return countdown(),
                2 => return cash().max(countdown()),
                0 => return cash(),
                _ => {}
            }
        }
        measure(&self.pin_text(display,now))
    }
    fn countdown(&self, now: i64) -> String {
        let seconds = (if self.active {
            self.shift_end
        } else {
            self.next_start
        } - now)
            .max(0);
        if seconds >= 86400 {
            format!(
                "{}天 {:02}:{:02}",
                seconds / 86400,
                (seconds / 3600) % 24,
                (seconds / 60) % 60
            )
        } else {
            format!(
                "{:02}:{:02}:{:02}",
                seconds / 3600,
                (seconds / 60) % 60,
                seconds % 60
            )
        }
    }
}
#[derive(Default)]
pub(crate) struct Cache {
    scenes: celebrations::Schedule,
    preview_styles: [u8; 4],
    prefs: Option<Preferences>,
    value: Summary,
    offset: i32,
    checked: i64,
    valid_until: i64,
    roll:AmountRoll,
    portrait: PayPortrait,
}

#[derive(Default)]
struct PayPortrait {
    motion: crate::dabai_gestures::Portrait,
}

impl PayPortrait {
    // The panel's outer gutters leave room for the body even at 0 and 100%.
    fn center_x(progress: f32) -> f32 {
        TRACK_LEFT + progress.clamp(0., 1.) * (TRACK_RIGHT - TRACK_LEFT)
    }

    fn draw(&mut self, c: &Card, shift: &Summary, time: f64, light_background: bool, progress: f32,
        activity: Option<usize>, gestures: &mut crate::dabai_gestures::Behavior) {
        let resting = matches!(shift.phase.as_str(), "paid-break" | "unpaid-break" | "day-off");
        let base = match shift.phase.as_str() {
            "done" => 22,
            _ if resting => 14,
            _ => 0,
        };
        let animate = c.live && crate::bar_layout::animations_enabled() && c.ui.style().animation_time > 0.;
        let x = Self::center_x(progress);
        let (from, face, mix, gaze, press) = if c.live {
            let button = c.hit(x - 23., TRACK_CENTER - 12., 46., 24., "payroll-dabai")
            .on_hover_cursor(egui::CursorIcon::PointingHand);
            button.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true,
                format!("工资进度，Jino{}，与Jino互动", shift.state_name())));
            if button.clicked() {
                let double = crate::dabai_gestures::paired_tap(c.ui.ctx(), button.id);
                gestures.tap(time, crate::dabai_gestures::Surface::Payroll, double, false);
                c.ui.ctx().request_repaint();
            }
            let held = button.is_pointer_button_down_on();
            let squeezing = held && (!animate || c.ui.input(|i| {
                i.pointer.press_start_time().is_some_and(|at| i.time - at >= 0.14)
            }));
            let expression = if squeezing { 17 } else {
                activity.or_else(|| gestures.reaction_face(time))
                    .or_else(|| if base == 0 { gestures.idle_face(time) } else { None }).unwrap_or(base)
            };
            let gaze = crate::dabai_gestures::look_at(c, button.rect);
            let pose = self.motion.sample(time, expression, gaze, held, animate);
            if pose.moving { crate::dabai_gestures::repaint_motion(c); }
            (pose.from, pose.face, pose.mix, pose.gaze, pose.press)
        } else {
            (base, base, 1., egui::Vec2::ZERO, 0.)
        };

        let width = PET_WIDTH + press * 3.;
        let height = PET_HEIGHT - press * 3.;
        let left = x - width / 2.;
        let top = TRACK_CENTER - height / 2.;
        let (rim, pearl, sole) = match (resting, light_background) {
            (false, false) => (Color32::from_rgb(146, 204, 168), Color32::from_rgb(232, 251, 238), Color32::from_rgb(119, 173, 149)),
            (false, true)  => (Color32::from_rgb(76, 123, 104), Color32::from_rgb(215, 240, 223), Color32::from_rgb(91, 139, 115)),
            (true, false)  => (Color32::from_rgb(213, 172, 125), Color32::from_rgb(255, 239, 216), Color32::from_rgb(191, 152, 112)),
            (true, true)   => (Color32::from_rgb(145, 109, 80), Color32::from_rgb(251, 236, 214), Color32::from_rgb(154, 116, 82)),
        };
        let ctx = c.ui.ctx();
        let layer = c.painter.layer_id();
        let first = crate::skin_paint::shape_count(ctx, layer);
        c.fill(left, top, width, height, height / 2., rim);
        c.fill(left + 0.85, top + 0.8, width - 1.7, height - 2.4, (height - 2.4) / 2., pearl);
        // Paint the tucked paws inside the silhouette. They do not move the
        // visual midpoint down when the body is squeezed over the rail.
        let step = if animate && shift.phase == "working" { (time as f32 * 2.4).sin() * 0.65 } else { 0. };
        for (side, lift) in [(-1., step.max(0.)), (1., (-step).max(0.))] {
            let paw = x + side * width * 0.21;
            c.fill(paw - 2.2, top + height - 3.4 - lift * 0.45, 4.4, 1.55, 0.8,
                sole.lerp_to_gamma(pearl, 0.35));
        }
        c.path(&[(left + 5.5, top + 5.0), (left + 7.5, top + 3.3), (left + 10.2, top + 2.7)],
            1.0, Color32::from_white_alpha(205));
        crate::skin_paint::tone_since(ctx, layer, first, |color, _| color);
        let face_rect = c.rect(x - 17., TRACK_CENTER - 8., 34., 16.);
        crate::dabai_face::on_progress(c, face_rect, from, face, mix, time, gaze);
    }
}

#[derive(Default)]
struct AmountRoll { previous:String, current:String, changed:f64, last_draw:Option<f64> }

impl AmountRoll {
    fn update(&mut self,amount:String,time:f64,motion:bool)->f32 {
        let returning=self.last_draw.is_none_or(|last|time-last>1.8||time<last);
        self.last_draw=Some(time);
        if amount!=self.current {
            self.previous=std::mem::replace(&mut self.current,amount);
            self.changed=time;
        }
        if returning || !motion {self.previous.clear();}
        if self.previous.is_empty(){return 1.0;}
        let progress=crate::paint::digit_roll_progress(time-self.changed);
        if progress>=1.0{self.previous.clear();}
        progress
    }
    fn draw(&self,c:&Card,progress:f32,maximum:&str,right_limit:f32) {
        let cy=67.0;
        let advance=|ch:char,size:f32|if ch.is_ascii_digit(){crate::paint::numeric_width(c.ui.ctx(),"0",size,W::Semibold).ceil()+1.}
            else {c.text_w(&ch.to_string(),size,W::Semibold)+1.};
        let width=|text:&str,size:f32|text.chars().map(|ch|advance(ch,size)).sum::<f32>();
        let size=[27.,25.,22.,20.,18.,16.,14.].into_iter().find(|&s|width(maximum,s)<=right_limit-62.).unwrap_or(13.);
        let right=61.+width(maximum,size);
        c.centered_text(44.,cy,"¥",17.,W::Semibold,ACCENT,H::Left);
        let mut x=right-width(&self.current,size);
        let mut fractional=false;
        for (i,ch) in self.current.char_indices(){
            let digit=ch.is_ascii_digit();
            let step=advance(ch,size);
            let ink=if fractional{ACCENT}else{theme::WHITE};
            if ch=='.'{fractional=true;}
            let old=self.previous.as_bytes().len().checked_sub(self.current.len()-i).and_then(|index|self.previous.as_bytes().get(index)).map(|b|*b as char);
            let center=x+step/2.0;
            if !digit {c.tabular_text(center,cy,&ch.to_string(),size,W::Semibold,ink,H::Center);x+=step;continue;}
            if let Some(old)=old.filter(|old|*old!=ch && old.is_ascii_digit() && digit && progress<1.0) {
                let clipped=c.clipped(x-0.5,cy-size*0.54,step+1.0,size*1.08);
                clipped.faded(1.0-progress).tabular_text(center,cy-size*progress,&old.to_string(),size,W::Semibold,ink,H::Center);
                clipped.faded(progress).tabular_text(center,cy+size*(1.0-progress),&ch.to_string(),size,W::Semibold,ink,H::Center);
            } else {c.tabular_text(center,cy,&ch.to_string(),size,W::Semibold,ink,H::Center);}
            x+=step;
        }
        if progress<1.0 {c.ui.ctx().request_repaint_after(Duration::from_millis(16));}
    }
}
impl Cache {
    fn refresh(&mut self, p: &Preferences, now: i64, offset: i32) {
        if self.prefs.as_ref() == Some(p)
            && self.offset == offset
            && now >= self.checked
            && now < self.valid_until
        {
            return;
        }
        self.value = p.calculate(now, offset).unwrap_or_else(|_| Summary {
            summary: "无法计算，请检查工作时间。".into(),
            ..Default::default()
        });
        self.prefs = Some(p.clone());
        self.offset = offset;
        self.checked = now;
        // The readouts interpolate until a shift, break, or calendar boundary is reached.
        self.valid_until = if self.value.next_boundary > now {
            self.value.next_boundary.min(now + 3600)
        } else {
            now + 3600
        };
    }
}
impl App {
    pub(crate) fn payroll_pinned(&self) -> bool {
        self.module_on(PAYROLL_PAGE)
            && self.settings.dabai.payroll.pin
            && !self.settings.minimal
            && self.notification_bell().is_none()
            && (self.settings.dabai.payroll.monthly > 0.0
                || self.settings.dabai.payroll.display == 3
                    && self.settings.dabai.payroll.payday > 0)
    }
    pub(crate) fn tick_payroll(&mut self, ctx: &egui::Context) {
        let p = &self.settings.dabai.payroll;
        let visible = self.module_on(PAYROLL_PAGE)
            && self.open
            && ((self.page() == PAYROLL_PAGE && self.desk.view == crate::capsule_desk::View::Original)
                || (self.desk.view == crate::capsule_desk::View::Home && self.settings.dabai.home_widgets.contains(&PAYROLL_PAGE)));
        let pinned = self.payroll_pinned() && !self.open;
        if !self.module_on(PAYROLL_PAGE) || !(visible || pinned || p.remind && p.monthly > 0.0) {
            return;
        }
        let local = Local::now();
        let now = local.timestamp();
        self.payroll
            .refresh(p, now, local.offset().local_minus_utc() / 60);
        let delay = if (visible || pinned) && self.payroll.value.summary.is_empty() {
            1
        } else {
            (self.payroll.valid_until - now).max(1) as u64
        };
        ctx.request_repaint_after(Duration::from_secs(delay));
        if let Some(note) = self.payroll.value.notice.take() {
            if p.remind && p.last_notice != note.id {
                self.settings.dabai.payroll.last_notice = note.id;
                self.settings.save();
                if self.settings.notifications {
                    self.alert("下班啦", "今天的班次已结束", PAYROLL_PAGE, false);
                }
            }
        }
    }
    pub(crate) fn payroll_home_readout(&self) -> (String,String) {
        let state = &self.payroll.value;
        if !state.summary.is_empty() || state.phase.is_empty() {
            return (crate::tr!("待设置","Set up payroll").into(),String::new());
        }
        (format!("¥{:.2}",state.earned_at(Local::now().timestamp())),state.state_name().to_owned())
    }

    fn payroll_pin_readout(&self) -> (&'static str, String) {
        let display = self.settings.dabai.payroll.display;
        let text = self.payroll.value.pin_text(display, Local::now().timestamp());
        let key = if display == 3 { "resident-payday" }
            else if text.as_bytes().first().is_some_and(u8::is_ascii_digit) && !text.contains(':') { "resident-earnings" }
            else { "resident-shift-countdown" };
        (key, text)
    }
    pub(crate) fn payroll_pin_width(&self, ctx: &egui::Context) -> f32 {
        self.payroll.value.pin_width(ctx,self.settings.dabai.payroll.display,Local::now().timestamp())
    }
    pub(crate) fn payroll_bar(&mut self, c: &Card, x: f32, width: f32) {
        let left = x - width / 2.0;
        let (key, text) = self.payroll_pin_readout();
        if key=="resident-earnings" {
            money_cells(c,key,left+width,crate::paint::RESIDENT_CENTER_Y,&text,crate::theme::size::RESIDENT_VALUE);
        } else { c.rolling(key).resident_value(
            left + width,
            crate::paint::RESIDENT_CENTER_Y,
            &text,
            theme::WHITE,
            H::Right,
        ); }
        if c.hit(left, 1.0, width, 28.0, "payroll-pin")
            .on_hover_text("实时工资")
            .clicked()
        {
            self.show_page(PAYROLL_PAGE);
        }
    }
    pub(crate) fn payroll_side(&mut self, c: &Card, x: f32, y: f32) {
        let (key, text) = self.payroll_pin_readout();
        let amount=key=="resident-earnings";
        let sample=if amount {money(self.payroll.value.daily)}else{text.clone()};
        let size=(10.*32./crate::paint::numeric_width(c.ui.ctx(),&sample,10.,W::Semibold).max(1.)).min(10.);
        if amount { money_cells(c,key,x+crate::paint::numeric_width(c.ui.ctx(),&sample,size,W::Semibold)*0.5,y,&text,size); }
        else {c.rolling(key).centered_text(
            x,
            y,
            &text,
            size,
            W::Semibold,
            theme::WHITE,
            H::Center,
        ); }
        if c.hit(x - 17.0, y - 17.0, 34.0, 34.0, "side-payroll")
            .on_hover_text(&text)
            .clicked()
        {
            self.show_page(PAYROLL_PAGE);
        }
    }
    pub(crate) fn payroll_page(&mut self, c: &Card) {
        let s = &self.payroll.value;
        if !s.summary.is_empty() || s.phase.is_empty() {
            let detail = if s.summary.is_empty() {"填写月薪与作息后开始计算。"} else {&s.summary};
            c.empty_state(77., "coins", ACCENT, "按工作时间估算今日收入", detail);
            let (button, b) = crate::paint::capsule(
                c,
                162.5,
                111.,
                94.,
                26.,
                "payroll-config",
                theme::BTN,
                theme::BTN_HOVER,
            );
            b.centered_text(
                209.5,
                124.,
                "设置工资",
                11.0,
                W::Semibold,
                ACCENT,
                H::Center,
            );
            if button.clicked() {
                self.open_feature_settings(PAYROLL_PAGE);
            }
            return;
        }
        let now = Local::now().timestamp();
        let rolling=self.payroll.roll.update(money(s.earned_at(now)),self.t,crate::bar_layout::animations_enabled());
        c.centered_text(TRACK_LEFT,43.,"今日已赚",10.5,W::Regular,theme::GRAY,H::Left);
        let hourly=if s.active {format!("¥{}",money(s.rate*3600.))}else{"—".into()};
        self.payroll.roll.draw(c,rolling,&money(s.daily),219.);
        earnings_profile(c,s,now);
        let dark_ink = self.island_palette().is_some_and(|palette| palette.ink[0] < 128);
        let state_ink = match s.phase.as_str() {
            "working" | "done" => ACCENT,
            "paid-break" | "unpaid-break" | "day-off" => Color32::from_rgb(242, 183, 112),
            _ => theme::GRAY,
        };
        c.circle(TRACK_RIGHT-c.text_w(s.state_name(),10.5,W::Semibold)-7.,44.,2.6,state_ink);
        c.centered_text(TRACK_RIGHT,43.5,s.state_name(),10.5,W::Semibold,state_ink,H::Right);
        let span=(s.shift_end-s.shift_start).max(1) as f32;
        let progress=if s.phase=="day-off"{0.0}else{((now-s.shift_start) as f32/span).clamp(0.,1.)};
        let (left, right, y, thickness) = (TRACK_LEFT, TRACK_RIGHT, TRACK_CENTER - TRACK_HEIGHT / 2., TRACK_HEIGHT);
        let rail = right - left;
        if s.shift_end>s.shift_start && s.phase!="day-off" {
            for (x,at,align) in [(left,s.shift_start,H::Left),(right,s.shift_end,H::Right)] {
                if let Some(dt)=chrono::DateTime::from_timestamp(at,0) {
                    c.tabular_text(x,89.,&dt.with_timezone(&Local).format("%H:%M").to_string(),9.5,W::Regular,theme::GRAY,align);
                }
            }
            c.centered_text((left+right)*0.5,89.,&format!("{}  {:.0}%",crate::tr!("班次","Shift"),progress*100.),10.,W::Semibold,ACCENT,H::Center);
        }
        c.fill(left,y,rail,thickness,thickness/2.,theme::TRACK);
        if progress>0. { c.fill(left,y,rail*progress,thickness,thickness/2.,ACCENT); }
        for pause in &s.breaks{
            let start=((s.shift_origin+pause.from-s.shift_start) as f32/span).clamp(0.,1.);
            let end=((s.shift_origin+pause.to-s.shift_start) as f32/span).clamp(0.,1.);
            let x=left+start*rail;
            let width=(end-start)*rail;
            if width<=0.{continue;}
            let tint=if pause.paid{Color32::from_rgb(102,155,140)}else{Color32::from_rgb(164,119,75)};
            c.fill(x,y,width,thickness,1.,tint);
            let clipped=c.clipped(x,y,width,thickness);
            let mut mark=x-2.;while mark<x+width {clipped.seg((mark,y+thickness),(mark+3.,y),1.,Color32::from_white_alpha(85));mark+=6.;}
        }
        let activity = self.activity_face();
        self.payroll.portrait.draw(c, s, self.t, dark_ink, progress, activity, &mut self.dabai.gestures);
        let (pay_label,pay_value)=s.payday.as_ref().map(|d|("发薪日",d.countdown.clone())).unwrap_or_else(||("周期工作日",format!("{} 天",s.shifts_per_cycle)));
        for (i,(label,value)) in [(if s.active {"距离下班"} else {"距离上班"},s.countdown(now)),("时薪",hourly),(pay_label,pay_value)].into_iter().enumerate(){
            let x=TRACK_LEFT+i as f32*113.;
            if i>0 { c.seg((x-10.,128.),(x-10.,153.),0.7,Color32::from_white_alpha(45)); }
            c.centered_text(x,131.,label,10.,W::Regular,theme::GRAY,H::Left);
            c.centered_text(x,150.,&c.fit(&value,13.,W::Semibold,101.),13.,W::Semibold,theme::WHITE,H::Left);
        }
    }
    pub(crate) fn payroll_settings(&mut self, ui: &mut egui::Ui) {
        use crate::extras::{settings_card, settings_label};
        let p = &mut self.settings.dabai.payroll;
        let before = p.clone();
        let scenes_before = self.settings.dabai.scenes.clone();
        settings_label(ui, "薪资与排班");
        settings_card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("月薪");
                ui.add(
                    egui::DragValue::new(&mut p.monthly)
                        .range(0.0..=10_000_000.0)
                        .fixed_decimals(2)
                        .speed(50.0)
                        .prefix("¥ "),
                );
            });
            ui.horizontal(|ui| {
                ui.label("工作时间");
                clock(ui, &mut p.start);
                ui.label("至");
                clock(ui, &mut p.end);
            });
            ui.horizontal_wrapped(|ui| {
                for (i, name) in ["一", "二", "三", "四", "五", "六", "日"]
                    .iter()
                    .enumerate()
                {
                    if ui.selectable_label(p.days[i], *name).clicked() {
                        p.days[i] = !p.days[i];
                    }
                }
            });
            let mut remove = None;
            for (i, b) in p.breaks.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    ui.horizontal(|ui| {
                        clock(ui, &mut b.from);
                        ui.label("至");
                        clock(ui, &mut b.to);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button(crate::tr!("移除","Remove")).clicked() { remove = Some(i); }
                        });
                    });
                    crate::extras::setting_row(ui, crate::tr!("此休息时段计薪", "Paid break"), "", &mut b.paid);
                });
            }
            if let Some(i) = remove {
                p.breaks.remove(i);
            }
            if p.breaks.len() < 4 && ui.small_button("＋ 休息时段").clicked() {
                p.breaks.push(Break {
                    from: "12:00".into(),
                    to: "13:00".into(),
                    paid: false,
                });
            }
            crate::extras::setting_row(ui, "自定义计薪周期", "", &mut p.custom);
            if p.custom {
                ui.horizontal(|ui| {
                    ui.label("每月");
                    ui.add(egui::DragValue::new(&mut p.from).range(1..=31));
                    ui.label("日至");
                    ui.add(egui::DragValue::new(&mut p.to).range(1..=31));
                    ui.label("日");
                });
            }
            ui.horizontal(|ui| {
                ui.label("发薪日");
                ui.add(egui::DragValue::new(&mut p.payday).range(0..=31));
                ui.weak("0 为关闭");
            });
        });
        settings_label(ui, "显示与提醒");
        settings_card(ui, |ui| {
            crate::extras::setting_row(ui, crate::tr!("在灵动胶囊常驻","Pin on the capsule"), "", &mut p.pin);
            if p.pin {
                crate::extras::settings_segmented(ui, &mut p.display, &[
                    (0, "已赚金额"), (1, "上下班倒计时"), (2, "轮换"), (3, "发薪日"),
                ], 58.0);
            }
            crate::extras::setting_row(ui, "下班时提醒一次", "", &mut p.remind);
        });
        use crate::app::ShiftOccasion;
        let mut preview = None;
        settings_label(ui, crate::tr!("全屏提醒", "Full-screen reminders"));
        settings_card(ui, |ui| {
            if preview_switch(ui, crate::tr!("午餐提醒", "Lunch reminder"),
                crate::tr!("在所选工作日，Jino会端着饭碗来叫你吃饭。", "On workdays, Dabai stops by with a bowl for lunch."),
                crate::tr!("预览午餐", "Preview lunch"), &mut p.lunch_reminder) {
                preview = Some(ShiftOccasion::Lunch);
            }
            self.settings.dabai.scenes.selector(ui, ShiftOccasion::Lunch);
            ui.horizontal(|ui| {
                ui.label(crate::tr!("午餐时间", "Lunchtime"));
                clock(ui, &mut p.lunch_at);
                if estimate::clock_seconds(&p.lunch_at).is_none() {
                    ui.weak(crate::tr!("请输入 24 小时制时间，例如 12:00", "Use a 24-hour time, e.g. 12:00"));
                }
            });
            ui.separator();
            if preview_switch(ui, crate::tr!("下班烟花", "Off-work fireworks"),
                crate::tr!("按排班的下班时间庆祝。点Jino的手，和它击个掌。", "Celebrate at the end of your shift. Tap Dabai for a high five."),
                crate::tr!("预览烟花", "Preview fireworks"), &mut p.offwork_fireworks) {
                preview = Some(ShiftOccasion::OffWork);
            }
            self.settings.dabai.scenes.selector(ui, ShiftOccasion::OffWork);
            crate::extras::setting_row(ui, crate::tr!("烟花联动已挣工资","Link fireworks to earned pay"), "", &mut self.settings.dabai.scenes.show_wages);
        });
        if p.monthly > 0.0 {
            let local = Local::now();
            self.payroll
                .refresh(p, local.timestamp(), local.offset().local_minus_utc() / 60);
            if !self.payroll.value.summary.is_empty() {
                ui.label(&self.payroll.value.summary);
            }
        }
        if before != *p || scenes_before != self.settings.dabai.scenes {
            self.settings.save();
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
        }
        if let Some(occasion) = preview {
            self.queue_shift_scene(ui.ctx(), occasion, true);
        }
    }
}

fn preview_switch(ui: &mut egui::Ui, title: &str, hint: &str, button: &str, enabled: &mut bool) -> bool {
    let mut preview = false;
    ui.push_id(button, |ui| {
        let button_width = ui.fonts(|fonts| fonts.layout_no_wrap(button.to_owned(),
            egui::TextStyle::Button.resolve(ui.style()), egui::Color32::WHITE).size().x)
            + 2.0 * ui.spacing().button_padding.x + 4.0;
        let controls = button_width + crate::extras::SETTINGS_SWITCH_W + ui.spacing().item_spacing.x;
        let label_width = ui.available_width() - controls - ui.spacing().item_spacing.x * 2.;
        let stacked = label_width < 100.;
        if stacked { crate::extras::setting_row_text(ui, title, hint, ui.available_width()); }
        ui.horizontal(|ui| {
            if !stacked { crate::extras::setting_row_text(ui, title, hint, label_width); }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                crate::extras::setting_switch(ui, enabled, title);
                preview = ui.button(button).clicked();
            });
        });
    });
    preview
}
#[cfg(test)]
mod tests {
    use super::*;
    fn time(s: &str) -> i64 { chrono::DateTime::parse_from_rfc3339(s).unwrap().timestamp() }
    #[test]
    fn capsule_desk_payroll_dabai_tracks_press_and_greets_on_click() {
        let ctx = egui::Context::default();
        theme::load_fonts(&ctx);
        let mut pet = PayPortrait::default();
        let mut gestures=crate::dabai_gestures::Behavior::default();
        let reaction=std::cell::Cell::new(None);
        let working = Summary { phase: "working".into(), ..Default::default() };
        // Probe each side outside the timed marquee and the first blink.
        let mut time = 2.85;
        let mut frame = |pet: &mut PayPortrait, state: &Summary, progress: f32, pos: Option<egui::Pos2>, press: Option<bool>| {
            time += 1. / 60.;
            let mut events = pos.map_or_else(|| vec![egui::Event::PointerGone], |p| vec![egui::Event::PointerMoved(p)]);
            if let (Some(pos), Some(pressed)) = (pos, press) {
                events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary,
                    pressed, modifiers: egui::Modifiers::NONE });
            }
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(419.,160.));
            let mut target = egui::Rect::NOTHING;
            let frame = ctx.run(egui::RawInput { screen_rect: Some(rect), events,
                time: Some(time), focused: true, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    pet.draw(&Card::new(ui, egui::Pos2::ZERO, rect), state, time, false, progress, None, &mut gestures);
                    reaction.set(gestures.reaction_face(time));
                    // end_pass swaps this_pass and prev_pass. Inspect the hit
                    // rectangle now, in the same pass as the new progress.
                    target = ctx.read_response(egui::Id::new(("card", true, "payroll-dabai"))).unwrap().interact_rect;
                });
            });
            let eyes = frame.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Mesh(m) if m.texture_id == egui::TextureId::default() && !m.vertices.is_empty()
                    => Some(m.calc_bounds()),
                _ => None,
            }).fold(egui::Rect::NOTHING, |a,b|a.union(b));
            let body = frame.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if (37.0..43.0).contains(&r.rect.width()) && r.rect.height() > 14.
                    => Some(r.rect),
                _ => None,
            }).expect("complete Dabai capsule body");
            // Tracking re-lights cells inside the grid. Compare the centre of
            // the lit area, not the outermost LED, which can stay anchored.
            let (sum,n)=frame.shapes.iter().filter_map(|s|match &s.shape {
                egui::Shape::Mesh(m) if m.texture_id==egui::TextureId::default()=>Some(m.vertices.iter()),
                _=>None,
            }).flatten().fold((0.,0usize),|(sum,n),v|(sum+v.pos.x,n+1));
            (eyes, body, target, sum/n.max(1) as f32)
        };
        let still = frame(&mut pet,&working,0.5,None,None);
        // Two eyes cover columns 3–10, less a column during a glance.
        assert!(still.0.width() >= 6.9*34./15. && still.0.height()>3. && still.1.contains_rect(still.0),
            "neutral LED bounds {:?}",still.0);
        let left=Some(still.1.center()-egui::vec2(20.,0.));
        let cursor=Some(still.1.center()+egui::vec2(20.,0.));
        let mut looking_left=still;
        for _ in 0..28 { looking_left=frame(&mut pet,&working,0.5,left,None); }
        let mut looking = still;
        for _ in 0..28 { looking = frame(&mut pet,&working,0.5,cursor,None); }
        frame(&mut pet,&working,0.5,cursor,Some(true));
        let mut down = looking;
        for _ in 0..28 { down = frame(&mut pet,&working,0.5,cursor,None); }
        if crate::bar_layout::animations_enabled() && ctx.style().animation_time > 0. {
            assert!(looking.3 > looking_left.3 + 0.35, "the gaze follows the real pointer: {} vs {}",looking.3,looking_left.3);
            assert!(down.1.width() > looking.1.width() + 1. && down.1.height() < looking.1.height() - 1.,
                "holding squeezes the whole soft body");
            assert!(down.1.center().distance(looking.1.center()) < 0.5, "the body squeezes about the track center");
        }
        frame(&mut pet,&working,0.5,cursor,Some(false));
        // A separate, deliberate short click, then a second click before the
        // double-click timeout. Both are delivered through the real response.
        for _ in 0..36 { frame(&mut pet,&working,0.5,cursor,None); }
        frame(&mut pet,&working,0.5,cursor,Some(true));
        frame(&mut pet,&working,0.5,cursor,Some(false));
        // If the earlier hold was short enough to count as a click, this
        // triggers the second greeting in the current rotation.
        assert!(matches!(reaction.get(),Some(3|37)), "greeting: {:?}",reaction.get());
        frame(&mut pet,&working,0.5,cursor,Some(true));
        frame(&mut pet,&working,0.5,cursor,Some(false));
        assert_eq!(reaction.get(),Some(20));
        for _ in 0..185 { frame(&mut pet,&working,0.5,None,None); }
        assert!(reaction.get().is_none());
        for phase in ["working", "unpaid-break", "done"] {
            let shift = Summary { phase: phase.into(), ..Default::default() };
            for progress in [0.0, 0.25, 0.50, 0.75, 1.0] {
                let center = egui::pos2(TRACK_LEFT + progress * (TRACK_RIGHT - TRACK_LEFT), TRACK_CENTER);
                let (_, idle, target, _) = frame(&mut pet, &shift, progress, None, None);
                assert!(idle.center().distance(center) < 0.5, "{phase} at {progress}: {idle:?}");
                assert!(idle.left() > 0. && idle.right() < crate::app::PW);
                assert!(target.center().distance(center) < 0.5, "hit box {target:?}, center {center:?}");
                frame(&mut pet, &shift, progress, Some(center), Some(true));
                for _ in 0..18 {
                    let (_, pressed, target, _) = frame(&mut pet, &shift, progress, Some(center), None);
                    assert!(pressed.center().distance(center) < 0.5,
                        "squeezing {phase} at {progress} shifted the body off the rail");
                    assert!(target.center().distance(center) < 0.5);
                    assert!(pressed.left() > 0. && pressed.right() < crate::app::PW);
                }
                frame(&mut pet, &shift, progress, Some(center), Some(false));
            }
        }
    }
    #[test]
    fn capsule_desk_rotating_payroll_keeps_every_slot_fixed() {
        use crate::bar_layout::{Layout,PAYROLL,BLUETOOTH,CLOCK,DEFAULT_ORDER,GROUP_GAP};
        let start=time("2026-11-23T13:41:00Z");
        let settings=Preferences{monthly:7300.,..Default::default()};
        let ctx=egui::Context::default();
        theme::load_fonts(&ctx);
        let _=ctx.run(Default::default(),|ctx|{
            let mut origin=None;
            let mut saw=[false;2];
            for at in start..start+35 {
                let state=settings.calculate(at,0).unwrap();
                let label=state.pin_text(2,at);
                saw[usize::from(label.contains(':'))]=true;
                if !label.contains(':') { assert!(label.chars().all(|ch| ch.is_ascii_digit() || ch == '.' || ch == ',')); }
                let mut layout=Layout::new(false,3,false,false,false,true,false);
                layout.balance_tail(1,crate::paint::resident_width(ctx,"3.3k"));
                layout.balance_tail(2,crate::paint::resident_width(ctx,"1.1k"));
                layout.append_slot(PAYROLL,state.pin_width(ctx,2,at));
                assert_eq!(state.pin_width(ctx,0,at),crate::paint::resident_width(ctx,&money(state.daily)));
                layout.append_slot(BLUETOOTH,51.0);
                let mut order=DEFAULT_ORDER.to_vec();order.retain(|s|*s!=CLOCK);order.push(CLOCK);
                layout.reorder(&order);
                assert!(crate::paint::resident_width(ctx,&label)<=layout.widths[PAYROLL]+0.01);
                let mut bounds:Vec<_>=layout.x.iter().zip(&layout.widths).filter_map(|(x,w)|x.map(|x|(x-w/2.,x+w/2.))).collect();
                bounds.sort_by(|a,b|a.0.total_cmp(&b.0));
                assert!(bounds.windows(2).all(|r|(r[1].0-r[0].1-GROUP_GAP).abs()<0.05));
                assert_eq!(origin.get_or_insert((layout.width,layout.x.clone())),&(layout.width,layout.x));
            }
            assert_eq!(saw,[true,true]);
        });
    }
    #[test]
    fn capsule_desk_payroll_roll_starts_on_changes_and_snaps_after_reentry(){
        let mut reel=AmountRoll::default();
        assert_eq!(reel.update("99.99".into(),0.,true),1.);
        assert_eq!(reel.update("100.00".into(),1.,true),0.);
        assert!(reel.update("100.00".into(),1.12,true)>0.5);
        assert_eq!(reel.update("100.00".into(),1.3,true),1.);
        assert_eq!(reel.update("101.00".into(),8.,true),1.);
        assert_eq!(reel.update("101.01".into(),8.1,false),1.);
    }
    #[test]
    fn payroll_cash_anchors_survive_digit_and_thousands_carries() {
        let ctx=egui::Context::default();
        theme::load_fonts(&ctx);
        let centers=|text:&str| {
            let out=ctx.run(Default::default(),|ctx|egui::CentralPanel::default().show(ctx,|ui|{
                let c=Card::new(ui,egui::Pos2::ZERO,ui.clip_rect());
                money_cells(&c,text,170.,32.,text,14.);
            }).inner);
            out.shapes.iter().filter_map(|s|match &s.shape {
                egui::Shape::Text(t) if t.galley.text()=="." => Some(t.visual_bounding_rect().center().x),
                _=>None
            }).next().unwrap()
        };
        let decimal=centers("9.99");
        for value in ["10.00","999.99","1,000.00","12,345.67"] {assert!((centers(value)-decimal).abs()<0.01);}
    }

    #[test]
    fn salary_digits_and_punctuation_share_a_baseline_in_each_cell() {
        for scale in [1., 1.25, 1.5, 2.] {
            let ctx = egui::Context::default();
            theme::load_fonts(&ctx);
            ctx.set_pixels_per_point(scale);
            for value in ["105.35", "105.36", "999.99", "1,000.00"] {
                let out = ctx.run(Default::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let card = Card::new(ui, egui::Pos2::ZERO, ui.clip_rect());
                        money_cells(&card, value, 180., 32., value, 14.);
                    });
                });
                let labels: Vec<_> = out.shapes.iter().filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) => Some(t),
                    _ => None,
                }).collect();
                let baseline = |t: &egui::epaint::TextShape| t.pos.y + t.galley.rows[0].glyphs[0].pos.y;
                let digit = labels.iter().find(|t| t.galley.text().as_bytes()[0].is_ascii_digit()).unwrap();
                for t in &labels {
                    assert!((baseline(t)-baseline(digit)).abs()<0.12, "{value} @ {scale}x");
                }
                let point = labels.iter().find(|t| t.galley.text()==".").unwrap();
                assert!(point.visual_bounding_rect().center().y > digit.visual_bounding_rect().center().y + 2.);
            }
        }
    }

    #[test]
    fn salary_cent_carry_keeps_the_decimal_and_the_other_digits_still() {
        use egui::{Pos2, Rect, Vec2};
        let ctx = egui::Context::default();
        theme::load_fonts(&ctx);
        let mut raster = crate::preview_raster::Raster::new(720, 160);
        let mut last_anchors = Vec::new();
        for (frame,(time,amount)) in [(0., "105.35"),(1., "105.35"),(1.01, "105.36"),(1.08, "105.36"),(1.5, "105.36")].into_iter().enumerate() {
            let raw = egui::RawInput {
                time: Some(time), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(180.,40.))),
                viewports: std::iter::once((egui::ViewportId::ROOT,egui::ViewportInfo { native_pixels_per_point:Some(4.), ..Default::default() })).collect(),
                ..Default::default()
            };
            let out = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    let c = Card::new(ui, Pos2::ZERO, ui.clip_rect());
                    money_cells(&c, "earnings", 120., 20., amount, 14.);
                });
            });
            let anchors: Vec<_> = out.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(t) => {
                    let glyph = t.galley.text();
                    let rect = t.visual_bounding_rect();
                    // The hundredths cell is the rightmost one and is the only moving cell.
                    (rect.center().x < 111.).then(|| (glyph.to_owned(), rect))
                }
                _ => None,
            }).collect();
            if frame == 2 || frame == 3 {
                let rolling_cells: Vec<_> = out.shapes.iter().filter(|shape| matches!(&shape.shape,
                    egui::Shape::Text(t) if t.visual_bounding_rect().center().x >= 111.)).collect();
                assert_eq!(rolling_cells.len(), 2);
                assert!(rolling_cells.iter().all(|shape| shape.clip_rect.height() < 13.));
            }
            if frame == 0 { last_anchors = anchors.clone(); }
            assert_eq!(anchors,last_anchors);
            assert!(anchors.iter().any(|(s,_)|s=="."));
            if let Some(dir) = std::env::var_os("JINO_SALARY_PREVIEW_DIR") {
                raster.update_textures(&out.textures_delta);
                raster.buf.fill([0.084,0.091,0.11,1.]);
                raster.draw(&ctx.tessellate(out.shapes,out.pixels_per_point),out.pixels_per_point);
                let mut rgba = Vec::new();
                raster.to_rgba8(&mut rgba);
                image::save_buffer(std::path::Path::new(&dir).join(format!("salary-{frame}.png")), &rgba, 720,160,image::ColorType::Rgba8).unwrap();
                raster.free_textures(&out.textures_delta);
            }
        }
    }

    #[test]
    fn payroll_working_breaks_and_clock_boundaries() {
        let mut p=Preferences{monthly:21000.,..Default::default()};
        let now=time("2026-11-23T10:00:00Z");
        let start=p.calculate(now,0).unwrap();
        assert_eq!((start.phase.as_str(),start.shifts_per_cycle),("working",21));
        assert!((start.daily-1000.).abs()<0.001);
        assert!((start.earned_at(now+3600)-start.earned-start.rate*3600.).abs()<0.01);
        let lunch=time("2026-11-23T12:45:00Z");
        let pause=p.calculate(lunch,0).unwrap();
        assert_eq!(pause.phase,"unpaid-break");
        assert_eq!(pause.earned_at(lunch+600),pause.earned);
        p.breaks[0].paid=true;
        let paid=p.calculate(lunch,0).unwrap();
        assert_eq!(paid.phase,"paid-break");
        assert!(paid.earned_at(lunch+600)>paid.earned);
        let done=p.calculate(time("2026-11-23T18:00:30Z"),0).unwrap();
        assert_eq!(done.earned_at(done.seconds),done.daily);
        p.last_notice=done.notice.unwrap().id;
        assert!(p.calculate(time("2026-11-23T18:01:00Z"),0).unwrap().notice.is_none());
        let off=p.calculate(time("2026-11-22T10:00:00Z"),0).unwrap();
        assert_eq!((off.phase.as_str(),off.earned),("day-off",0.));
        assert_eq!(money(2335.5),"2,335.50");assert_eq!(money(0.),"0.00");
    }
    #[test]
    fn payroll_overnight_short_month_payday_and_invalid_settings() {
        let mut p=Preferences{monthly:15500.,start:"22:00".into(),end:"06:00".into(),breaks:vec![],
            custom:true,from:16,to:15,payday:31,..Default::default()};
        let now=time("2027-02-26T18:00:00Z"); // Local Saturday 02:00 in Friday's night shift.
        let night=p.calculate(now,480).unwrap();
        assert_eq!(night.phase,"working");assert!(night.shifts_per_cycle>0);
        assert!((night.earned-night.daily/2.).abs()<0.01);
        assert_eq!(night.payday.unwrap().countdown,"还有 1 天");
        let short=p.calculate(time("2027-02-28T08:00:00Z"),480).unwrap();
        assert_eq!(short.payday.unwrap().countdown,"今天发薪");
        p.end=p.start.clone();
        assert_eq!(p.calculate(now,480).unwrap().phase,"invalid");
        assert_eq!(Preferences::default().calculate(now,0).unwrap().phase,"setup");
    }
}
fn clock(ui: &mut egui::Ui, s: &mut String) {
    ui.add(
        egui::TextEdit::singleline(s)
            .hint_text("HH:MM")
            .char_limit(5)
            .desired_width(47.0),
    );
}
