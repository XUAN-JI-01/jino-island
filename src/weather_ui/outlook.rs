//! A single compact forecast layout shared by the island and the home widget.
use super::*;
fn degrees(t:f32)->String {format!("{}°",t.round() as i32)}
fn pair(hi: Option<f32>, lo: Option<f32>) -> String {
    match (hi, lo) {
        (Some(h), Some(l)) => format!("{}/{}",degrees(h),degrees(l)),
        _ => "—".into(),
    }
}
pub(crate) fn outlook(c: &Card, s: &weather::Snapshot, air: Option<u16>, time: f32, city: bool) {
    if city {
        c.centered_text(
            12.,
            12.,
            &c.fit(&s.place, 12., W::Semibold, 130.),
            12.,
            W::Semibold,
            theme::WHITE,
            H::Left,
        );
    }
    let temp = degrees(s.temp);
    c.centered_text(
        10.,
        if city { 38. } else { 30. },
        &temp,
        if city { 32. } else { 40. },
        W::Semibold,
        theme::WHITE,
        H::Left,
    );
    let weather = weather::kind(s.code, s.day);
    icon_at(c, 242., 14., 32., weather, Some(time));
    let desc = if let Some(a) = air {
        let name = match a {
            0..=50 => "优",
            51..=100 => "良",
            101..=150 => "轻度污染",
            151..=200 => "中度污染",
            201..=300 => "重度污染",
            _ => "严重污染",
        };
        if crate::locale::is_english() {
            format!("{}  AQI {a}", s.description())
        } else {
            format!("{}  空气{name}", s.description())
        }
    } else {
        s.description().to_owned()
    };
    c.centered_text(
        255.,
        34.,
        &c.fit(&desc, 11., W::Semibold, 149.),
        11.,
        W::Semibold,
        theme::WHITE,
        H::Right,
    );
    c.centered_text(
        255.,
        49.,
        &pair(s.high, s.low),
        10.5,
        W::Semibold,
        theme::WHITE,
        H::Right,
    );
    let days = s.days.iter().skip(1).take(5);
    let n = days.len().max(1);
    for (i, d) in days.enumerate() {
        let x = 6. + (i as f32 + 0.5) * 255. / n as f32;
        let day = if i == 0 {
            crate::tr!("明天", "Tomorrow")
        } else {
            d.display_label()
        };
        c.centered_text(x, 66., day, 9., W::Semibold, theme::GRAY, H::Center);
        icon(c, x, 82., 26., weather::kind(d.code, true));
        let v = pair(Some(d.high), Some(d.low));
        let font=(9.5*(255./n as f32-3.)/c.text_w(&v,9.5,W::Semibold).max(1.)).min(9.5);
        c.centered_text(x,101.,&v,font,W::Semibold,theme::WHITE,H::Center);
    }
    if s.days.len() < 2 {
        c.centered_text(
            132.,
            82.,
            crate::tr!("预报暂不可用", "Forecast unavailable"),
            11.,
            W::Regular,
            theme::GRAY,
            H::Center,
        );
    }
}
impl App {
    pub(crate) fn weather_air(&mut self, c: &Card, env: &Env) -> Option<u16> {
        if self.weather_source.forecast_provider() == crate::qweather::Provider::Qweather {
            return None;
        }
        let p = self.weather.snapshot.as_ref()?.position.as_ref()?;
        let coord = (p.lat as f64, p.lon as f64);
        let air = &mut self.weather_source.air;
        let now = chrono::Utc::now().timestamp();
        if let Some(rx) = &air.pending {
            match rx.try_recv() {
                Ok((loc, value)) => {
                    air.pending = None;
                    if let Some((aqi, at)) = value {
                        air.last = Some((loc, aqi, at))
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => air.pending = None,
                _ => {}
            }
        }
        if c.live
            && self.open
            && !env.screen_locked
            && !env.recording
            && !env.fullscreen_hidden
            && !cfg!(test)
            && air.pending.is_none()
            && (air.at != Some(coord) || now >= air.next)
            && coord.0.abs() <= 90.
            && coord.1.abs() <= 180.
        {
            air.at = Some(coord);
            air.next = now + 3600;
            let (tx, rx) = std::sync::mpsc::channel();
            let ctx = c.ui.ctx().clone();
            if std::thread::Builder::new()
                .name("jino-weather-air".into())
                .spawn(move || {
                    let v = crate::weather::air_quality(coord);
                    let _ = tx.send((coord, v));
                    ctx.request_repaint();
                })
                .is_ok()
            {
                air.pending = Some(rx);
            }
        }
        air.last
            .filter(|(loc, _, at)| *loc == coord && (now - *at).abs() < 7200)
            .map(|(_, n, _)| n)
    }
}
type Loc = (f64, f64);
#[derive(Default)]
pub(crate) struct Air {
    at: Option<Loc>,
    next: i64,
    last: Option<(Loc, u16, i64)>,
    pending: Option<std::sync::mpsc::Receiver<(Loc, Option<(u16, i64)>)>>,
}
