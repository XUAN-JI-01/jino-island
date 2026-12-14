use super::*;

enum Measure {
    Feels,
    Humidity,
    Wind,
}
fn statistic(c: &Card, index: usize, kind: Measure, value: Option<String>) {
    let c=c.shifted(0.,-28.);
    let x = 32. + index as f32 * 82.;
    let (cx,cy) = (x+7.,118.);
    let name = match kind {
        Measure::Feels => {
            c.stroke(cx - 2., cy - 7., 4., 10., 2., 1.2, WARN);
            c.circle(cx, cy + 3.6, 2.9, WARN);
            c.seg((cx, cy - 2.5), (cx, cy + 3.), 1.4, WARN);
            crate::tr!("体感", "Feels like")
        }
        Measure::Humidity => {
            paint::droplet(&c, cx, cy, 11., RAIN);
            crate::tr!("湿度", "Humidity")
        }
        Measure::Wind => {
            for (dy, end, side) in [(-2.5, 2., -1.), (1.5, 4., 1.)] {
                c.seg((cx - 6., cy + dy), (cx + end, cy + dy), 1.3, theme::CYAN);
                c.arc(
                    cx + end,
                    cy + dy + 2. * side,
                    2.,
                    -side * FRAC_PI_2,
                    side * PI,
                    1.3,
                    theme::CYAN,
                );
            }
            crate::tr!("风速", "Wind")
        }
    };
    c.text(x+19.,115.,name,8.5,W::Regular,theme::GRAY,H::Left);
    c.text(x+19.,128.,&c.fit(value.as_deref().unwrap_or("—"),11.,W::Semibold,59.),11.,W::Semibold,theme::WHITE,H::Left);
}

fn sun_times(c:&Card, report:&weather::Snapshot) {
    for (x,label,time) in [
        (272.,crate::tr!("日出","Sunrise"),report.sunrise.as_deref()),
        (335.,crate::tr!("日落","Sunset"),report.sunset.as_deref()),
    ] {
        c.text(x,87.,label,8.5,W::Regular,theme::GRAY,H::Left);
        c.centered_text(x,96.,time.unwrap_or("—"),11.,W::Semibold,theme::WHITE,H::Left);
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
        let x=column(i);
        let date=day.date.get(5..10).unwrap_or("").replace('-',"/");
        c.text(if date.is_empty(){x}else{x-2.},126.,day.display_label(),9.,W::Semibold,theme::WHITE,if date.is_empty(){H::Center}else{H::Right});
        c.text(x+1.,126.,&date,7.8,W::Regular,theme::GRAY,H::Left);
        let wet=day.rain>=20;
        icon(c,x-if wet {10.} else {0.},136.,13.,weather::kind(day.code,true));
        if wet {c.text(x+1.,139.,&format!("{}%",day.rain),8.,W::Regular,RAIN,H::Left);}
        let rail=x-18.;
        let left=rail+36.*norm(day.low);
        let right=rail+36.*norm(day.high);
        c.seg((rail,157.),(rail+36.,157.),1.,paint::alpha(theme::GRAY,0.25));
        c.seg((left,157.),(right,157.),2.6,RAIN);
        c.circle(right,157.,1.8,WARN);
        let range=format!("{:.0}°/{:.0}°",day.high,day.low);
        c.centered_text(x,149.,&range,10.,W::Semibold,theme::WHITE,H::Center);
    }
}
fn extremes(c:&Card, report:&weather::Snapshot) {
    let hot=Color32::from_rgb(255,151,128);
    let cool=Color32::from_rgb(116,201,253);
    c.seg((299.,39.),(299.,69.),0.8,Color32::from_white_alpha(28));
    for (x,label,value,ink) in [(228.,crate::tr!("最高温","High"),report.high,hot),(315.,crate::tr!("最低温","Low"),report.low,cool)] {
        c.text(x,44.,label,10.,W::Regular,theme::GRAY,H::Left);
        if let Some(deg)=value { paint_temp(c,x,64.,&temp_text(deg),19.,W::Semibold,ink,H::Left); }
        else { c.text(x,64.,"—",19.,W::Regular,ink,H::Left); }
        let readings=report.days.iter().take(7).map(|d|if x<299. {d.high} else {d.low});
        let low=readings.clone().fold(f32::INFINITY,f32::min);
        let high=readings.clone().fold(f32::NEG_INFINITY,f32::max);
        let mut previous=None;
        for (i,deg) in readings.enumerate() {
            let point=(x+i as f32*9.,73.-(deg-low)/(high-low).max(1.)*5.);
            if let Some(p)=previous {c.seg(p,point,1.15,paint::alpha(ink,0.75));}
            if i==0 {c.circle(point.0,point.1,1.8,ink);}
            previous=Some(point);
        }
    }
}

pub(super) fn paint_forecast(c:&Card, report:&weather::Snapshot, time:f32,
                            now:i64, has_hours:bool, show_week:bool) {
    let condition=weather::kind(report.code,report.day);
    c.glow(64.,53.,26.,paint::alpha(tint(condition),0.19));
    icon_at(c,64.,53.,40.,condition,Some(time));
    let temp=temp_text(report.temp);
    let size=if temp_ink(c,&temp,33.,W::Bold).0>104. {28.}else{33.};
    paint_temp(c,100.,61.,&temp,size,W::Bold,theme::WHITE,H::Left);
    c.text(101.,76.,&c.fit(report.description(),11.,W::Semibold,93.),11.,W::Semibold,theme::WHITE,H::Left);
    extremes(c,report);
    statistic(c,0,Measure::Feels,report.feels.map(|v|format!("{v:.0}°")));
    statistic(c,1,Measure::Humidity,report.humidity.map(|v|format!("{v}%")));
    statistic(c,2,Measure::Wind,report.wind.map(|v|format!("{v:.0} km/h")));
    sun_times(c,report);

    let hourly=has_hours && !show_week;
    let title=if hourly {crate::tr!("未来几小时","Next few hours")}else{crate::tr!("七日预报","7-day forecast")};
    c.text(32.,114.,title,10.,W::Semibold,theme::WHITE,H::Left);
    if has_hours {
        let label=if hourly {crate::tr!("七日预报 ›","7 days ›")}else{crate::tr!("逐小时 ›","Hourly ›")};
        c.text(383.,114.,label,10.,W::Regular,theme::CYAN,H::Right);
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
        let y=151.-(temp-middle)/range*12.;
        c.centered_text(x,123.,label,8.75,W::Regular,if i==0 {theme::WHITE} else {theme::GRAY},H::Center);
        icon(c,x-11.,136.,12.,symbol);
        paint_temp(c,x+1.,139.,&temp_text(temp),10.5,W::Semibold,theme::WHITE,H::Left);
        if let Some((px,py,time))=previous {
            if at-time <= 5400 {
                c.poly(&[(px,py),(x,y),(x,159.),(px,159.)],paint::alpha(RAIN,0.16));
                c.seg((px,py),(x,y),1.65,RAIN);
            }
        }
        if i==0 {
            c.seg((x,y+3.),(x,159.),0.8,theme::GRAY);
            c.circle(x,y,4.,paint::alpha(RAIN,0.28));
        }
        c.circle(x,y,if i==0 {2.4} else {1.65}, if i==0 {theme::WHITE} else {RAIN});
        previous=Some((x,y,at));
    }
}
