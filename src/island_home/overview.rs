use super::*;
use crate::{
    app::{Env, BLUETOOTH_PAGE, CALENDAR_PAGE, PERFORMANCE_PAGE},
    dabai::Tab,
    desk_ui::icon,
};
use chrono::{Datelike, NaiveDate};
const AQUA: Color32 = Color32::from_rgb(76, 214, 206);
const CORAL: Color32 = Color32::from_rgb(255, 116, 112);
const GOLD: Color32 = Color32::from_rgb(255, 210, 88);
const LEAF: Color32 = Color32::from_rgb(119, 220, 115);
fn label(c: &Card, x: f32, y: f32, text: &str, size: f32, ink: Color32) {
    c.centered_text(x, y, text, size, W::Semibold, ink, H::Left);
}
fn gauge(c: &Card, x: f32, y: f32, r: f32, t: f32, ink: Color32) {
    c.capacity_ring(x,y,r,3.,t,ink);
}
fn calendar(c: &Card, d: NaiveDate) {
    let first = d.with_day(1).unwrap();
    let next = first
        .checked_add_months(chrono::Months::new(1))
        .unwrap_or(first);
    let month_days = (next - first).num_days() as u32;
    let year_days = if NaiveDate::from_ymd_opt(d.year(), 2, 29).is_some() {
        366
    } else {
        365
    };
    let left = year_days - d.ordinal();
    label(c, 233., 57., &format!("{:02}", d.day()), 27., CORAL);
    label(c, 268., 51., &format!("{}月", d.month()), 10., theme::WHITE);
    label(
        c,
        268.,
        65.,
        ["周一", "周二", "周三", "周四", "周五", "周六", "周日"]
            [d.weekday().num_days_from_monday() as usize],
        9.,
        theme::GRAY,
    );
    gauge(
        c,
        244.,
        91.,
        8.,
        d.ordinal() as f32 / year_days as f32,
        AQUA,
    );
    label(c, 258., 85., "今年还剩", 8., theme::GRAY);
    label(c, 258., 98., &format!("{left} 天"), 10., AQUA);
    for (k, name) in ["一", "二", "三", "四", "五", "六", "日"]
        .iter()
        .enumerate()
    {
        c.centered_text(
            302. + 14.5 * k as f32,
            45.,
            name,
            7.5,
            W::Regular,
            theme::GRAY,
            H::Center,
        );
    }
    let offset = first.weekday().num_days_from_monday();
    let rows = (month_days + offset).div_ceil(7);
    let step = 53. / (rows - 1) as f32;
    for day in 1..=month_days {
        let i = day + offset - 1;
        let (x, y) = (
            302. + 14.5 * (i % 7) as f32,
            56. + (step * 0.86) * (i / 7) as f32,
        );
        if day == d.day() {
            c.circle(x, y, 5.6, CORAL);
        }
        c.centered_text(
            x,
            y,
            &day.to_string(),
            7.9,
            if day == d.day() { W::Bold } else { W::Regular },
            if day == d.day() {
                theme::WHITE
            } else if day < d.day() {
                theme::GRAY
            } else {
                theme::WHITE
            },
            H::Center,
        );
    }
}
impl State {
    fn disk_usage(&mut self, t: f64, c: &Card, live: bool) -> Option<(u64, u64)> {
        if let Some(rx) = self.disk_pending.as_ref() {
            match rx.try_recv() {
                Ok((total, used)) => {
                    self.storage = Some((t, total, used));
                    self.disk_pending = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.disk_pending = None;
                    self.storage = Some((t, 0, 0));
                }
                _ => (),
            }
        }
        #[cfg(windows)]
        if live
            && c.live
            && !cfg!(test)
            && self.disk_pending.is_none()
            && self.storage.is_none_or(|(at, _, _)| t - at > 30.)
        {
            let (tx, rx) = std::sync::mpsc::channel();
            let ctx = c.ui.ctx().clone();
            self.disk_pending = Some(rx);
            let _ = std::thread::Builder::new()
                .name("home-storage".into())
                .spawn(move || {
                    let usage = crate::performance::volumes().iter().fold(
                        (0u64, 0u64),
                        |(total, used), v| {
                            (total.saturating_add(v.total), used.saturating_add(v.used))
                        },
                    );
                    let _ = tx.send(usage);
                    ctx.request_repaint();
                });
        }
        self.storage
            .filter(|(_, total, _)| *total > 0)
            .map(|(_, total, used)| (total, used))
    }
}

impl App {
    pub(crate) fn overview_mode(&self) -> bool {
        // Old layouts stay visible until the first explicit save. Editing always
        // uses the same board as Settings, and Cancel leaves old data intact.
        self.editing_home() || self.settings.dabai.atmosphere.overview
            .unwrap_or(self.settings.dabai.home_widgets == [8, 4, 1, 0])
    }
    pub(super) fn overview(&mut self, c: &Card, env: &Env, cmds: &mut Vec<Cmd>) {
        let edit = self.editing_home();
        self.overview_board(c, env, cmds, edit);
        if c.live && !edit {
            self.overview_apps(c, cmds);
            self.edit_button(c, 378., 185.);
        }
    }
    pub(super) fn paint_overview_part(
        &mut self,
        c: &Card,
        env: &Env,
        cmds: &mut Vec<Cmd>,
        i: usize,
        b: egui::Rect,
    ) -> Option<Tab> {
        let perf = self.module_on(PERFORMANCE_PAGE);
        let page = match i {
            5 | 6 | 8 => Some(PERFORMANCE_PAGE),
            7 => Some(CALENDAR_PAGE),
            9 => Some(BLUETOOTH_PAGE),
            10 => Some(crate::app::WEATHER_PAGE),
            11..=16 => Some(board::EXTRAS[i - 11]),
            17..=19 => Some(crate::app::QUOTA_PAGE),
            20..=23 => Some(PERFORMANCE_PAGE),
            24 => Some(BLUETOOTH_PAGE),
            25 => Some(crate::app::WATER_PAGE),
            _ => None,
        };
        let mut next = None;
        if let Some(page) = page.filter(|p| self.module_on(*p) && c.live) {
            let hit = c
                .hit(
                    b.left(),
                    b.top(),
                    b.width(),
                    b.height(),
                    ("overview-tile", i - 3),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if hit.clicked() {
                if i==25 {self.dabai.usage.open=true;}
                next = Some(Tab::Page(page));
            }
            if hit.hovered() {
                c.fill(
                    b.left(),
                    b.top(),
                    b.width(),
                    b.height(),
                    9.,
                    crate::paint::alpha(self.tab_color(&Tab::Page(page)), 0.10),
                );
            }
        }
        if i >= 10 && page.is_some_and(|p| !self.module_on(p)) {
            c.centered_text(
                b.center().x,
                b.center().y,
                crate::tr!("功能未启用", "Disabled"),
                10.,
                W::Regular,
                theme::GRAY,
                H::Center,
            );
            return None;
        }
        match i {
            0..=3 => {
                if self.settings.dabai.controls_enabled {
                    self.dabai.controls.home_levels(
                        c,
                        env,
                        cmds,
                        &self.displays,
                        self.settings.dabai.brightness_target.as_deref(),
                        i,
                    );
                } else {
                    c.centered_text(
                        b.center().x,
                        b.center().y,
                        crate::tr!("控制已关闭", "Controls off"),
                        10.,
                        W::Regular,
                        theme::GRAY,
                        H::Center,
                    );
                }
            }
            4 => {
                let time=env.clock.get(..5).unwrap_or(&env.clock);
                let size=(20.*58./c.text_w(time,20.,W::Bold).max(1.)).min(20.);
                c.centered_text(142.5,53.,time,size,W::Bold,theme::WHITE,H::Center);
                // Fit the same 15x10 grid as a resident face, with a full pixel
                // gutter at 100% DPI, instead of scaling a wide portrait twice.
                self.home_portrait_in(c,[174.,38.,45.,30.]);
            }
            5 => {
                let m = &self.performance;
                let cpu = m.latest.cpu.filter(|_| perf);
                let no_data = if perf {crate::tr!("采样中","Loading")} else {crate::tr!("已关闭","Off")};
                let blue = Color32::from_rgb(112, 180, 255);
                icon(c,"cpu",118.,81.,12.,blue);
                label(c,134.,87.,"CPU",10.,theme::GRAY);
                if let Some(mhz)=m.latest.cpu_mhz.filter(|v| *v>0. && perf){
                    c.centered_text(212.,87.,&format!("{:.1} GHz",mhz/1000.),9.,W::Regular,theme::GRAY,H::Right);
                }
                label(c,118.,110.,&cpu.map_or_else(||no_data.into(),|v|format!("{v:.0}%")),
                    if cpu.is_some(){16.}else{11.},theme::WHITE);
                let mut last=None;
                for (k,(_,sample)) in m.history.iter().rev().take(15).enumerate(){
                    let Some(v)=sample.cpu.filter(|_|perf) else {last=None;continue;};
                    let x=211.-k as f32*3.2;
                    let y=119.-(v/100.).clamp(0.,1.)*20.;
                    let color=if v>80.{CORAL}else{blue};
                    if let Some(prev)=last {c.seg(prev,(x,y),1.65,color);}
                    else if k==0 {c.circle(x,y,2.2,color);}
                    last=Some((x,y));
                }
            }
            6 => {
                let m = &self.performance;
                let (title, value, color) = if let Some(n) = env.battery {
                    (
                        if env.charging {
                            "正在充电"
                        } else {
                            "电池电量"
                        },
                        Some(n as f32),
                        if n < 20 && !env.charging { CORAL } else { LEAF },
                    )
                } else {
                    ("内存占用", m.latest.ram().filter(|_| perf), AQUA)
                };
                label(c, 28., 144., title, 10., theme::WHITE);
                c.centered_text(
                    208.,
                    144.,
                    &value.map_or_else(|| if perf {crate::tr!("采样中","Loading")}else{crate::tr!("已关闭","Off")}.to_owned(), |n| format!("{n:.0}%")),
                    11.,
                    W::Bold,
                    color,
                    H::Right,
                );
                c.fill(28., 155., 180., 5., 2.5, crate::paint::alpha(color, 0.18));
                if let Some(n) = value.filter(|n| *n > 0.) {
                    c.fill(28., 155., (n * 1.8).clamp(2., 180.), 5., 2.5, color);
                }
            }
            7 => {
                if let Ok(date) = NaiveDate::parse_from_str(&env.today, "%Y-%m-%d") {
                    calendar(c, date);
                }
            }
            8 => {
                let usage = self.dabai.home.disk_usage(
                    self.t,
                    c,
                    perf && !env.recording && !env.screen_locked && !env.fullscreen_hidden,
                );
                let ratio = usage.map(|(total, used)| used as f32 / total as f32);
                gauge(c, 249., 142.5, 15., ratio.unwrap_or_default(), GOLD);
                c.centered_text(
                    249.,
                    142.5,
                    &ratio.map_or_else(|| crate::tr!("磁盘","Disk").into(), |v| format!("{:.0}%", v * 100.)),
                    9.,
                    W::Semibold,
                    GOLD,
                    H::Center,
                );
                label(c, 272., 133., "可用空间", 9., theme::GRAY);
                let bytes = usage.map(|(t, u)| t.saturating_sub(u) as f64 / 1073741824.);
                let free = bytes.map_or_else(
                    || if perf {crate::tr!("待获取","Pending")}else{crate::tr!("已关闭","Off")}.to_owned(),
                    |n| {
                        if n >= 1024. {
                            format!("{:.1} TB", n / 1024.)
                        } else {
                            format!("{n:.0} GB")
                        }
                    },
                );
                label(
                    c,
                    272.,
                    150.,
                    &c.fit(&free, 12., W::Bold, 62.),
                    12.,
                    theme::WHITE,
                );
            }
            9 => {
                if let Some(d) = self
                    .wireless_devices
                    .iter()
                    .find(|d| d.connected && self.module_on(BLUETOOTH_PAGE))
                {
                    crate::extras::device_icon(c, d.icon_kind(), 363.5, 124., 20.);
                    let name = self.settings.dabai.wireless_name(&d.id, &d.name);
                    c.centered_text(
                        373.5,
                        155.,
                        &c.fit(name, 9., W::Semibold, 49.),
                        9.,
                        W::Semibold,
                        theme::WHITE,
                        H::Center,
                    );
                } else {
                    icon(c, "bluetooth", 365., 125., 17., theme::GRAY);
                    c.centered_text(373.5, 155., "设备", 9.5, W::Regular, theme::GRAY, H::Center);
                }
            }

            10 => {
                let data = self.weather_air(c, env);
                if let Some(s) = &self.weather.snapshot {
                    crate::weather_ui::outlook::outlook(
                        &c.shifted(b.left(), b.top()),
                        s,
                        data,
                        0.,
                        true,
                    );
                } else {
                    icon(
                        c,
                        "cloud-sun",
                        b.center().x - 11.,
                        b.center().y - 22.,
                        22.,
                        AQUA,
                    );
                    c.centered_text(
                        b.center().x,
                        b.center().y + 15.,
                        crate::tr!("天气 · 等待更新", "Weather pending"),
                        12.,
                        W::Semibold,
                        theme::WHITE,
                        H::Center,
                    );
                }
            }
            15|17..=19 => {
                let mut readings=Vec::new();
                for a in self.quota.config.accounts.iter().filter(|a|a.enabled) {
                    let provider=a.provider.display_name();
                    if i!=15 && !matches!((i,a.provider),(17,crate::quota::Provider::Codex)|(18,crate::quota::Provider::WorkBuddy)){continue;}
                    let snap=self.quota.rows.get(&a.id).and_then(|r|r.as_ref().ok());
                    let amount=snap.and_then(|s|s.credits.as_ref().map(|v|v.full())
                        .or_else(||s.wallet.as_ref().map(|w|{let v=w.primary();v.full(v.total)}))
                        .or_else(||s.windows.first().map(|w|w.value_text()))).unwrap_or_else(||"—".into());
                    let title=if a.alias.trim().is_empty(){provider}else{a.alias.as_str()};
                    let hint=if self.quota.stale.contains_key(&a.id) || snap.is_some_and(|s|s.plan=="钱包截图") {theme::GRAY}else{theme::WHITE};
                    readings.push((title,amount,hint));
                }
                if matches!(i,15|19) && self.settings.dabai.jimeng_enabled {
                    readings.push((crate::tr!("即梦","Dreamina"),self.dabai.jimeng.balance.map(crate::jimeng::amount).unwrap_or_else(||"—".into()),theme::WHITE));
                }
                if readings.is_empty(){
                    icon(c,"gauge",b.left()+9.,b.center().y-7.,14.,AQUA);
                    label(c,b.left()+28.,b.center().y,crate::tr!("等待接入","Not linked"),10.,theme::GRAY);
                }else{
                    let n=readings.len().min(if i==15{3}else{2});
                    let w=(b.width()-8.)/n as f32;
                    for (j,(name,amount,hint)) in readings.iter().take(n).enumerate(){
                        let x=b.left()+4.+w*(j as f32+0.5);
                        c.centered_text(x,b.center().y-10.,&c.fit(name,9.,W::Regular,w-4.),9.,W::Regular,[AQUA,GOLD,theme::CYAN][j],H::Center);
                        let size=(15.*(w-4.)/c.text_w(amount,15.,W::Bold).max(1.)).clamp(9.,15.);
                        c.centered_text(x,b.center().y+8.,&c.fit(amount,size,W::Bold,w-4.),size,W::Bold,*hint,H::Center);
                    }
                }
            }
            20|21=>{
                let gpu=i==20;
                let latest=&self.performance.latest;
                let percent=if gpu{latest.gpu}else{latest.ram()};
                let hue=if gpu{GOLD}else{AQUA};
                let x=b.left()+8.;
                label(c,x,b.top()+12.,if gpu{"GPU"}else{crate::tr!("内存","RAM")},10.,theme::GRAY);
                label(c,x,b.top()+32.,&percent.map_or("—".into(),|v|format!("{v:.0}%")),15.,theme::WHITE);
                let mut last=None;
                for (j,(_,r)) in self.performance.history.iter().rev().take(14).enumerate(){
                    let Some(v)=(if gpu{r.gpu}else{r.ram()})else{last=None;continue};
                    let point=(b.right()-9.-j as f32*3.2,b.bottom()-9.-v.clamp(0.,100.)*0.26);
                    if let Some(other)=last{c.seg(other,point,1.7,hue);}else{c.circle(point.0,point.1,2.,hue);}
                    last=Some(point);
                }
            }
            22|23=>{
                let reading=&self.performance.latest;
                let (symbols,data)=if i==22{(["↓","↑"],reading.network)}else{([crate::tr!("读","R"),crate::tr!("写","W")],reading.disk)};
                for j in 0..2{
                    let y=b.top()+14.+j as f32*20.;
                    label(c,b.left()+10.,y,symbols[j],12.,if j==0{AQUA}else{GOLD});
                    c.centered_text(b.right()-10.,y,&crate::performance_ui::speed(data[j]),11.5,W::Semibold,theme::WHITE,H::Right);
                }
            }
            24=>{
                let mut devices=self.wireless_devices.iter().filter(|d|d.connected && !d.stale_at(std::time::Instant::now()) && d.battery.is_some()).collect::<Vec<_>>();
                devices.sort_by_key(|d|d.battery);
                if devices.is_empty(){label(c,b.left()+12.,b.center().y,crate::tr!("暂无电量读数","No battery data"),11.,theme::GRAY);}
                for (j,d) in devices.into_iter().take(3).enumerate(){
                    let x=b.left()+25.+50.*j as f32;
                    let v=d.battery.unwrap_or_default();
                    let ink=if v<=20{CORAL}else{LEAF};
                    gauge(c,x,b.top()+17.,12.,v as f32/100.,ink);
                    crate::extras::device_icon(c,d.icon_kind(),x-6.,b.top()+11.,12.);
                    c.centered_text(x,b.top()+38.,&format!("{v}%"),10.,W::Semibold,ink,H::Center);
                }
            }
            25=>{
                label(c,b.left()+8.,b.top()+12.,crate::tr!("屏幕时间","Screen time"),10.,AQUA);
                let value=if self.settings.dabai.atmosphere.screen_time{self.dabai.usage.today()}else{crate::tr!("未开启","Off").to_owned()};
                label(c,b.left()+8.,b.top()+31.,&value,13.,theme::WHITE);
            }
            _ => {
                let id = board::EXTRAS[i - 11];
                let tab = dashboard::widget_tab(id);
                let mut placement = tile_content::Placement::new(id, b);
                placement.buttons = 0;
                self.home_readout(id, env).draw(
                    &c.ghost(),
                    &placement,
                    self.tab_name(&tab),
                    self.tab_icon(&tab),
                    self.tab_color(&tab),
                );
            }
        }
        next
    }
    fn overview_apps(&mut self, c: &Card, cmds: &mut Vec<Cmd>) {
        let n = self.settings.dabai.home_apps.len();
        if n == 0 {
            label(c, 32., 185., "＋ 添加快捷应用", 11., theme::GRAY);
            if c.hit(20., 173., 130., 24., "home-empty").clicked() {
                self.open_home_shortcut_settings();
            }
            return;
        }
        let pages = n.div_ceil(4);
        self.dabai.home.page = self.dabai.home.page.min(pages - 1);
        if pages > 1 {
            for (x, dir, label) in [(23., -1, "‹"), (337., 1, "›")] {
                c.centered_text(x, 185., label, 15., W::Semibold, theme::GRAY, H::Center);
                if c.hit(x - 8., 173., 16., 24., ("home-page", dir)).clicked() {
                    self.dabai.home.page =
                        (self.dabai.home.page as isize + dir).rem_euclid(pages as isize) as usize;
                }
            }
        }
        let width = 296. / n.min(4) as f32;
        for i in 0..n.min(4) {
            let Some(app) = self
                .settings
                .dabai
                .home_apps
                .get(4 * self.dabai.home.page + i)
                .cloned()
            else {
                break;
            };
            let x = 32. + i as f32 * width;
            let r = c
                .hit(x, 173., width, 24., ("home-app", i))
                .on_hover_text(&app.label)
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let hover=c.hover_t(&r).0;
            if hover>0. {c.fill(x+2.,173.,width-4.,24.,12.,crate::paint::alpha(AQUA,0.14*hover));}
            let title = c.fit(&app.label, 10., W::Regular, width - 26.);
            let cx = x + (width - c.text_w(&title, 10., W::Regular) - 21.) * 0.5 + 8.;
            if !self.system_file_icon(c, &app.target, cx, 185., 16.) {
                shortcut_fallback(&c.scaled(cx, 185., 0.8), &app.target, cx, 185.);
            }
            c.centered_text(
                cx + 13.,
                185.,
                &title,
                10.,
                W::Regular,
                if r.hovered() { AQUA } else { theme::WHITE },
                H::Left,
            );
            if r.clicked() {
                cmds.push(Cmd::Open(app.target));
            }
        }
    }
}
