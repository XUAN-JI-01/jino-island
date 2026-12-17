use super::*;

fn conditions(c:&Card, report:&weather::Snapshot) {
    let metrics = [
        (crate::tr!("体感","Feels like"),report.feels.map(temp_text)),
        (crate::tr!("湿度","Humidity"),report.humidity.map(|v|format!("{v}%"))),
        (crate::tr!("风速","Wind"),report.wind.map(|v|format!("{v:.0} km/h"))),
        (crate::tr!("日出","Sunrise"),report.sunrise.clone()),
        (crate::tr!("日落","Sunset"),report.sunset.clone()),
    ];
    for (i,(label,value)) in metrics.into_iter().enumerate() {
        let x=65.5+i as f32*72.;
        c.centered_text(x,79.,label,9.,W::Regular,theme::GRAY,H::Center);
        c.centered_text(x,92.,value.as_deref().unwrap_or("—"),11.5,W::Semibold,theme::WHITE,H::Center);
    }
}
const DAYS: usize = weather::FORECAST_DAYS;
fn column(index: usize) -> f32 {
    24. + (index as f32 + 0.5) * 371. / DAYS as f32
}
fn week(c: &Card, days: &[weather::Day]) {
    let shown = &days[..days.len().min(DAYS)];
    if shown.is_empty() {
        c.centered_text(209.5,143.,crate::tr!("预报未取得","Forecast unavailable"),11.,W::Regular,theme::GRAY,H::Center);
        return;
    }
    let low=shown.iter().map(|d|d.low).fold(f32::INFINITY,f32::min);
    let high=shown.iter().map(|d|d.high).fold(f32::NEG_INFINITY,f32::max);
    let norm=|v:f32| ((v-low)/(high-low).max(1.)).clamp(0.,1.);

    for (i,day) in shown.iter().enumerate() {
        let x=24.+(i as f32+0.5)*371./shown.len() as f32;
        let label = day.display_label();
        if let Ok(date) = chrono::NaiveDate::parse_from_str(&day.date, "%Y-%m-%d") {
            let stamp = date.format("%m/%d").to_string();
            let width = c.text_w(&stamp, 8., W::Regular);
            let short = if label == "Tomorrow" { "Tmr" } else { label };
            let short = c.fit(short, 9., W::Semibold, 46. - width);
            let left = x - (c.text_w(&short, 9., W::Semibold) + 3. + width) * 0.5;
            c.centered_text(left, 122., &short, 9., W::Semibold, theme::WHITE, H::Left);
            c.centered_text(2.*x-left, 122., &stamp, 8., W::Regular, theme::GRAY, H::Right);
        } else {
            c.centered_text(x, 122., label, 9., W::Semibold, theme::WHITE, H::Center);
        }
        let wet=day.rain>=20;
        icon(c,x-if wet {10.} else {0.},134.,13.,weather::kind(day.code,true));
        if wet {c.centered_text(x+1.,134.,&format!("{}%",day.rain),8.,W::Regular,RAIN,H::Left);}
        let rail=x-18.;
        let left=rail+36.*norm(day.low);
        let right=rail+36.*norm(day.high);
        c.seg((rail,156.),(rail+36.,156.),1.,paint::alpha(theme::GRAY,0.25));
        c.seg((left,156.),(right,156.),2.6,RAIN);
        c.circle(right,156.,1.8,WARN);
        let range=format!("{:.0}°/{:.0}°",day.high,day.low);
        c.centered_text(x,146.,&range,10.,W::Semibold,theme::WHITE,H::Center);
    }
}
fn extremes(c:&Card, report:&weather::Snapshot) {
    let hot=Color32::from_rgb(255,151,128);
    let cool=Color32::from_rgb(116,201,253);
    for (x,label,value,ink) in [(275.,crate::tr!("最高温","High"),report.high,hot),(351.,crate::tr!("最低温","Low"),report.low,cool)] {
        c.centered_text(x,39.,label,9.5,W::Regular,theme::GRAY,H::Center);
        if let Some(deg)=value { paint_temp(c,x,63.,&temp_text(deg),20.,W::Semibold,ink,H::Center); }
        else { c.centered_text(x,55.,"—",19.,W::Regular,ink,H::Center); }
    }
}

pub(super) fn paint_forecast(c:&Card, report:&weather::Snapshot, time:f32,
                            now:i64, has_hours:bool, show_week:bool) {
    let condition=weather::kind(report.code,report.day);
    icon_at(c,58.,50.,36.,condition,Some(time));
    let temp=temp_text(report.temp);
    let size=if temp_ink(c,&temp,31.,W::Bold).0>78. {25.}else{31.};
    let width=paint_temp(c,85.,61.,&temp,size,W::Bold,theme::WHITE,H::Left);
    let x=95.+width;
    c.centered_text(x,51.,&c.fit(report.description(),12.,W::Semibold,235.-x),12.,W::Semibold,theme::WHITE,H::Left);
    extremes(c,report);
    conditions(c,report);
    c.seg((32.,101.),(387.,101.),0.7,Color32::from_white_alpha(32));
    let hourly=has_hours && !show_week;
    let title=if hourly {crate::tr!("未来几小时","Next few hours")}else{crate::tr!("七日预报","7-day forecast")};
    c.text(32.,113.,title,10.,W::Semibold,theme::WHITE,H::Left);
    if has_hours {
        let label=if hourly {crate::tr!("七日预报 ›","7 days ›")}else{crate::tr!("逐小时 ›","Hourly ›")};
        c.text(383.,113.,label,10.,W::Regular,theme::CYAN,H::Right);
    }
    if !hourly {week(c,&report.days);return;}
    let slots: Vec<_> = std::iter::once((crate::tr!("现在","Now"),report.temp,condition,now))
        .chain(report.hours.iter().filter(|h| h.at>now)
            .map(|h|(h.clock.as_str(),h.temp,weather::kind(h.code,h.day),h.at))).take(7).collect();
    let lo=slots.iter().map(|s|s.1).fold(f32::INFINITY,f32::min);
    let hi=slots.iter().map(|s|s.1).fold(f32::NEG_INFINITY,f32::max);
    let range=(hi-lo).max(3.);
    let middle=(hi+lo)*0.5;
    let mut previous=None;
    for (i,(label,temp,symbol,at)) in slots.into_iter().enumerate() {
        let x=column(i);
        let y=150.-(temp-middle)/range*8.;
        c.centered_text(x,122.,label,8.75,W::Regular,if i==0 {theme::WHITE} else {theme::GRAY},H::Center);
        icon(c,x-11.,135.,12.,symbol);
        paint_temp(c,x+1.,138.,&temp_text(temp),10.5,W::Semibold,theme::WHITE,H::Left);
        if let Some((px,py,time))=previous {
            if at-time <= 5400 {
                c.poly(&[(px,py),(x,y),(x,156.),(px,156.)],paint::alpha(RAIN,0.16));
                c.seg((px,py),(x,y),1.65,RAIN);
            }
        }
        if i==0 {
            c.seg((x,y+3.),(x,156.),0.8,theme::GRAY);
            c.circle(x,y,4.,paint::alpha(RAIN,0.28));
        }
        c.circle(x,y,if i==0 {2.4} else {1.65}, if i==0 {theme::WHITE} else {RAIN});
        previous=Some((x,y,at));
    }
}
