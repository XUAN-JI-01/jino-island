//! 左右停靠：岛体贴在屏幕左 / 右边缘，收起时是竖向胶囊，展开后面板从边缘滑出。
//!
//! 展开后的页面内容与顶部停靠完全相同（419 × 140 的横向面板），只是锚点换到侧边；
//! 收起态换成竖排：时间（时 / 分两行）、电池、播放状态、专注倒计时、通知铃铛。
//! AI 额度竖排：环形额度一行一个，余额类图标在上、金额在下。
//! 侧边胶囊给吉祥物保留独立位置，悬停可进入主页。

use crate::app::{App, Env, Phase, BAR_H_MIN, BAR_W_MIN, PILL_GAP, PW};
use crate::bar_layout::{self as bar, ResidentKey};
use crate::model::{Dock, IslandShape, ResidentDate};
use crate::paint::{self, Card, H};
use crate::resident_date::ResidentDay;
use crate::theme::{self, size, W};
use eframe::egui::{self,Color32, Pos2, Rect, Vec2};

/// 侧边停靠时的透明画布（窗口）大小，逻辑点。
pub const SIDE_W: f32 = 500.0;
pub const SIDE_H: f32 = 600.0;
/// 收起时竖向胶囊的厚度。
pub const SIDE_BAR_W: f32 = 36.0;
/// 岛体中心能离开屏幕竖直中线的预留：展开面板（最高约 236）与肩部、阴影留在屏幕内。
pub const SIDE_HALF_EXTENT: f32 = 150.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SideItem {
    Pet, Clock, Date(f32), Weather, Battery, Music, Focus, Bell, Wireless, SecondWireless, Jimeng, Pay, AgentTitle, Performance(f32),
    /// AI 额度：账号下标（None 为「+N」）与高度。
    Quota(usize, f32),
}

impl SideItem {
    pub(crate) fn height(self, clock_seconds: bool) -> f32 {
        match self {
            Self::Pet=>29.0,Self::Pay=>34.0,Self::AgentTitle=>32.0,
            Self::Performance(h) | Self::Date(h) => h, Self::Clock => if clock_seconds {46.0}else{32.0}, Self::Weather => 40.0, Self::Wireless|Self::SecondWireless=>37.0, Self::Battery => 20.0, Self::Music => 18.0, Self::Focus => 22.0, Self::Bell => 22.0, Self::Jimeng=>crate::quota_ui::SIDE_QUOTA_BALANCE_H, Self::Quota(_, h) => h }
    }
}

impl App {
    pub(crate) fn dock(&self) -> Dock { self.settings.dock }
    pub(crate) fn side(&self) -> bool { self.settings.dock.is_side() }

    /// 竖向胶囊里依次显示的内容。
    pub(crate) fn side_items(&self) -> smallvec::SmallVec<[SideItem; 16]> {
        let mut items = smallvec::SmallVec::new();
        if self.settings.pet && !self.settings.minimal {items.push(SideItem::Pet);}
        if self.settings.show_clock {items.push(SideItem::Clock);}
        match self.settings.resident_date {
            ResidentDate::Off=>{},
            ResidentDate::Gregorian=>items.push(SideItem::Date(20.0)),
            ResidentDate::LunarOnly | ResidentDate::Lunar=>items.push(SideItem::Date(44.0)),
        }
        if self.weather_pill().is_some() {items.push(SideItem::Weather);}
        let devices = self.wireless_slots();
        if devices[0].is_some() { items.push(SideItem::Wireless); }
        if devices[1].is_some() { items.push(SideItem::SecondWireless); }
        if self.settings.show_battery && self.resident_power.0.is_some() { items.push(SideItem::Battery); }
        if self.performance_on_bar() {items.push(SideItem::Performance(self.settings.performance_bar.side_height(self.settings.performance_visible_metrics(),&self.settings.performance_metric_order)));}
        if self.media.is_music() { items.push(SideItem::Music); }
        if self.pomo.running { items.push(SideItem::Focus); }
        if self.resident_session_title().is_some(){items.push(SideItem::AgentTitle);}
        items.extend(self.quota_bar_sources().into_iter().map(|source| match source {
            crate::quota::QuotaSource::Account(i) => SideItem::Quota(i, self.side_quota_height(i)),
            crate::quota::QuotaSource::Jimeng => SideItem::Jimeng,
        }));
        if self.payroll_pinned(){items.push(SideItem::Pay);}
        if self.notification_bell().is_some() { items.push(SideItem::Bell); }
        if self.active_only() {
            items.retain(|i| matches!(i, SideItem::Pet | SideItem::Focus | SideItem::Bell | SideItem::AgentTitle)
                || matches!(i,SideItem::Music) && self.media.playing);
        }
        if !self.settings.resident_order.is_empty() {
            items.sort_by_key(|row| self.side_resident_key(*row).rank(&self.settings.resident_order));
        }
        items
    }

    pub(crate) fn side_resident_key(&self, row: SideItem) -> ResidentKey<'_> {
        let slot = match row {
            SideItem::Pet => bar::PET, SideItem::Clock | SideItem::Date(_) => bar::CLOCK,
            SideItem::Weather => bar::WEATHER, SideItem::Battery => bar::BATTERY,
            SideItem::Music => bar::MUSIC, SideItem::Focus => bar::FOCUS, SideItem::Bell => bar::BELL,
            SideItem::Performance(_) => bar::PERFORMANCE, SideItem::Pay => bar::PAYROLL,
            SideItem::AgentTitle => bar::AGENT_TITLE,
            SideItem::Quota(index, _) => return ResidentKey::Account(&self.quota.config.accounts[index].id),
            SideItem::Jimeng => return ResidentKey::Jimeng,
            SideItem::Wireless | SideItem::SecondWireless => {
                let index = usize::from(row == SideItem::SecondWireless);
                if let Some(i) = self.wireless_slots()[index] { return ResidentKey::Wireless(&self.wireless_devices[i].id); }
                bar::BLUETOOTH
            }
        };
        ResidentKey::Builtin(slot)
    }

    pub(crate) fn side_resident_slot_at(&self, pos: Pos2, panel: Rect) -> Option<usize> {
        if !panel.contains(pos) { return None; }
        let items = self.side_resident_rows(None);
        let height: f32 = items.iter().map(|(_, extent)| extent).sum();
        let fit = (self.resident_limit() / (height + 14.)).min(1.);
        let mut y = (pos.y - panel.center().y) / fit + height * 0.5;
        if y < 0. { return None; }
        for (row, extent) in items {
            y -= extent;
            if y < 0. {
                return match row {
                    SideItem::Wireless => Some(bar::BLUETOOTH), SideItem::SecondWireless => Some(bar::SECOND_WIRELESS),
                    _ => self.slot_for_resident_item(self.side_resident_key(row)),
                };
            }
        }
        None
    }

    /// 收起时竖向胶囊的长度。
    pub(crate) fn side_bar_len(&self) -> f32 {
        14.0 + self.side_resident_rows(None).iter().map(|(_, extent)| extent).sum::<f32>()
    }

    /// 收起态尺寸（屏幕宽 × 高）。极简模式是贴边的一小段竖线。
    pub(crate) fn side_base_size(&self, minimal: bool) -> (f32, f32) {
        if minimal { (BAR_H_MIN, BAR_W_MIN) } else { (SIDE_BAR_W, self.side_bar_len().min(self.resident_limit())) }
    }

    fn side_gap(&self) -> f32 {
        if self.settings.island_shape == IslandShape::Pill && !self.dabai.hidden { PILL_GAP } else { 0.0 }
    }

    /// Window-relative bounds shared by rendering and input on all four edges.
    pub(crate) fn island_rect(&self, win: Rect, width: f32, height: f32) -> Rect {
        let gap = self.side_gap();
        let mut center = win.center();
        match self.dock() {
            Dock::Left => center.x = win.left() + gap + width * 0.5,
            Dock::Right => center.x = win.right() - gap - width * 0.5,
            Dock::Top => center.y = win.top() + gap + height * 0.5,
            Dock::Bottom => center.y = win.bottom() - gap - height * 0.5,
        }
        Rect::from_center_size(center, Vec2::new(width, height))
    }

    pub(crate) fn content_origin(&self, win: Rect) -> Pos2 {
        let animated_height = match self.dock() {
            Dock::Bottom => self.h.pos,
            _ => self.page_height.pos,
        };
        self.island_rect(win, PW, animated_height).min
    }

    pub(crate) fn side_hit_rect(&self, win: Rect, progress: f32, page_height: f32) -> Rect {
        let preview = self.dabai.peek.is_some() && !self.open;
        let expanded = !preview && (self.open || progress > 0.04);
        let mut area = if expanded {
            self.island_rect(win, PW, page_height).expand2(Vec2::new(4., 2.))
        } else {
            let capsule = self.island_rect(win, self.w.pos, self.h.pos);
            if preview { capsule } else { capsule.expand2(Vec2::new(4., 6.)) }
        };
        match self.dock() {
            Dock::Left => area.min.x = win.left(),
            Dock::Right => area.max.x = win.right(),
            _ => {}
        }
        area
    }

    /// Seven points outside the capsule, expressed along the edge and inward from it.
    pub fn backdrop_points(&self, horizontal_width: f32) -> [(f32, f32); 7] {
        let edge = self.dock();
        let (span, depth) = if edge.is_side() { (SIDE_H, SIDE_W) } else { (horizontal_width, crate::app::WIN_H) };
        let (near, far) = if edge.is_side() { (170., 60.) } else { (270., 130.) };
        let inside = depth - 6.;
        let sites = if self.effective_skin() == crate::model::Skin::Liquid {
            let (width, height) = if edge.is_side() { (self.h.pos, self.w.pos) } else { (self.w.pos, self.h.pos) };
            let side = width * 0.5 + 24.;
            let gap = self.side_gap();
            let at = |fraction| gap + height * fraction;
            [(-side, at(0.16)), (side, at(0.16)), (-side, at(0.52)), (side, at(0.52)),
             (-side, at(0.86)), (side, at(0.86)), (0., at(1.) + 24.)]
        } else {
            [(-near, 6.), (-near, 26.), (near, 6.), (near, 26.), (-far, inside), (0., inside), (far, inside)]
        };
        sites
            .map(|(offset, inset)| {
                let along = span * 0.5 + offset;
                match edge {
                    Dock::Top => (along, inset),
                    Dock::Bottom => (along, depth - inset),
                    Dock::Left => (inset, along),
                    Dock::Right => (depth - inset, along),
                }
            })
    }

    /// 竖向胶囊的内容。`c` 的原点是胶囊左上角。
    pub(crate) fn side_bar(&mut self, c: &Card, width: f32, height: f32, env: &Env, resident_day: Option<&ResidentDay>) {
        let rows = self.side_resident_rows(Some(c.ui.ctx()));
        let content_height: f32 = rows.iter().map(|(_, extent)| extent).sum();
        let cx = width * 0.5;
        let scale = (self.resident_limit() / (content_height + 14.0)).min(1.0);
        let fitted = c.scaled(cx, height * 0.5, scale);
        let c = &fitted;
        let mut bottom = (height - content_height) * 0.5;
        for (item, h) in rows {
            bottom += h;
            let mid = bottom - h * 0.5;
            match item {
                SideItem::Pet if !self.open && self.hud_notice.is_some() => {},
                SideItem::Pet => {
                    let face=c.shifted(0.,mid-15.).scaled(cx,15.,0.72);
                    if !self.open {
                        let hit=face.hit(cx-20.,1.,40.,28.,"dabai-side-pet").on_hover_cursor(egui::CursorIcon::PointingHand);
                        self.face_proximity(env.cursor.is_some_and(|p|face.rect(cx-22.,0.,44.,30.).contains(p)));
                        if hit.clicked() && c.ui.input(|i|i.key_pressed(egui::Key::Space)||i.key_pressed(egui::Key::Enter)){self.touch_dabai(false);}
                    }
                    let palette=self.island_palette();
                    self.pet.dabai_face = self.face_index();
                    self.pet.draw(&face,cx,self.t,palette);
                }
                SideItem::Clock => {
                    let text=self.settings.clock_text(&env.clock);
                    let [hour, minute, second] = side_clock(&text);
                    let top=mid-if self.settings.clock_seconds {8.0}else{1.0};
                    c.rolling("side-clock-hour").text(cx, top, hour, 13.5, W::Bold, theme::WHITE, H::Center);
                    c.rolling("side-clock-minute").text(cx, top + 14.0, minute, 13.5, W::Bold, theme::WHITE, H::Center);
                    if self.settings.clock_seconds {c.rolling("side-clock-second").text(cx,top+28.0,second,12.0,W::Bold,theme::GRAY,H::Center);}
                }
                SideItem::Date(_) => if let Some(day)=resident_day {day.draw_side(c,cx,mid);},
                SideItem::Weather => self.draw_side_weather(c,cx,mid),
                SideItem::Wireless=>self.draw_wireless_side(c,cx,mid,0),
                SideItem::SecondWireless=>self.draw_wireless_side(c,cx,mid,1),
                SideItem::Battery => paint::battery(c, cx, mid, env.battery, env.charging, 0.72),
                SideItem::Music => paint::playback_bars(c, cx, mid, self.t, self.media.playing, theme::WHITE),
                SideItem::Focus => {
                    let active = self.pomo.phase == Phase::Focus;
                    let ink = if active { theme::RED_TOP } else { theme::GREEN };
                    let minutes = (self.pomo.remaining.max(0.0) / 60.0).ceil() as u32;
                    c.circle(cx, mid - 5.0, 3.0, ink);
                    c.rolling(("side-focus-minutes", active)).text(cx, mid + 9.0, &format!("{minutes}′"), size::TINY, W::Semibold, theme::WHITE, H::Center);
                }
                SideItem::Performance(h) => self.side_performance(c,cx,mid,h),
                SideItem::Pay => self.payroll_side(c,cx,mid),
                SideItem::AgentTitle => if let Some(title)=self.resident_session_title(){
                    let tint=self.tab_color(&crate::dabai::Tab::Agent);
                    crate::desk_ui::icon(c,"bot",cx-6.5,mid-13.0,13.0,tint);
                    c.text(cx,mid+12.0,&c.fit(title,9.5,W::Semibold,width-4.0),9.5,W::Semibold,theme::WHITE,H::Center);
                },
                SideItem::Jimeng=>{
                    self.draw_points_badge(c,cx,mid,None,self.dabai.jimeng.balance);
                    if c.hit(0.0,mid-h/2.0,width,h,"side-jimeng").clicked(){self.dabai.jimeng.selected=true;self.show_page(6);}
                },
                SideItem::Quota(index, h) => self.draw_quota_side(c, cx, mid, h, index),
                SideItem::Bell => {
                    if let Some(at)=self.notification_bell(){
                        paint::bell(&c.scaled(cx, mid, 1.1), cx, mid, theme::WHITE, paint::bell_swing(self.t - at));
                        c.circle(cx + 4.0, mid - 4.5, 2.0, Color32::from_rgb(255, 72, 72));
                    }
                }
            }
        }
    }
}

/// 竖排时间：「09:41」→ 「09」「41」；12 小时制去掉上午 / 下午等文字。
pub(crate) fn side_clock(text: &str) -> [&str;3] {
    let Some(time)=text.split(|c:char| !c.is_ascii_digit() && c!=':').find(|t|t.contains(':')) else { return ["--";3] };
    let mut digits=time.split(':');
    std::array::from_fn(|_|digits.next().filter(|s|!s.is_empty()).unwrap_or("--"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clock_splits_into_two_lines() {
        assert_eq!(side_clock("09:41"), ["09","41","--"]);
        assert_eq!(side_clock("下午 9:05"), ["9","05","--"]);
        assert_eq!(side_clock("9:05:17 PM"), ["9","05","17"]);
        assert_eq!(side_clock("--:--"), ["--";3]);
    }
}
