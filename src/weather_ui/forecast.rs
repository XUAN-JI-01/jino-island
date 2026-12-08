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

fn sun_tile(c:&Card, report:&weather::Snapshot, hover:f32, press:f32) {
    let c=c.shifted(0.,-28.).scaled(333.,119.,1.-0.04*press);
    let ink=paint::mix(theme::GRAY,SUN,hover);
    let rise=crate::tr!("日出 {}","Sunrise {}";report.sunrise.as_deref().unwrap_or("--:--"));
    let set=crate::tr!("日落 {}","Sunset {}";report.sunset.as_deref().unwrap_or("--:--"));
    c.text(295.,115.,&rise,9.,W::Regular,ink,H::Left);
    c.text(295.,128.,&set,9.,W::Regular,ink,H::Left);
    c.path(&[(373.,115.),(377.,119.),(373.,123.)],1.3,ink);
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
    c.fill(column(0)-24.,115.,48.,47.,7.,Color32::from_white_alpha(12));
    for (i,day) in shown.iter().enumerate() {
        let x=column(i);
        let date=day.date.get(5..10).unwrap_or("--/--").replace('-',"/");
        c.text(x-2.,125.,day.display_label(),9.,W::Semibold,theme::WHITE,H::Right);
        c.text(x+1.,125.,&date,7.8,W::Regular,theme::GRAY,H::Left);
        let wet=day.rain>=20;
        icon(c,x-if wet {10.} else {0.},139.,15.,weather::kind(day.code,true));
        if wet {c.text(x+1.,142.,&format!("{}%",day.rain),8.,W::Regular,RAIN,H::Left);}
        let range=format!("{:.0}°/{:.0}°",day.high,day.low);
        c.centered_text(x,155.,&range,10.,W::Semibold,theme::WHITE,H::Center);
    }
}
fn extremes(c:&Card, report:&weather::Snapshot) {
    let hot=Color32::from_rgb(255,151,128);
    let cool=Color32::from_rgb(116,201,253);
    c.fill(211.,31.,176.,46.,11.,Color32::from_rgba_unmultiplied(20,42,74,85));
    c.stroke(211.,31.,176.,46.,11.,0.8,Color32::from_white_alpha(25));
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

pub(super) fn paint_forecast(c:&Card, report:&weather::Snapshot, time:f32, hover:f32, press:f32,
                            now:i64, has_hours:bool, show_week:bool) {
    let condition=weather::kind(report.code,report.day);
    c.section([29.,30.,176.,47.],tint(condition),true);
    c.section([29.,80.,358.,21.],theme::CYAN,false);
    c.section([24.,106.,371.,58.],theme::CYAN,false);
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
    sun_tile(c,report,hover,press);

    let hourly=has_hours && !show_week;
    let title=if hourly {crate::tr!("未来几小时","Next few hours")}else{crate::tr!("七日预报","7-day forecast")};
    c.text(32.,114.,title,10.,W::Semibold,theme::WHITE,H::Left);
    if has_hours {
        let label=if hourly {crate::tr!("七日预报 ›","7 days ›")}else{crate::tr!("逐小时 ›","Hourly ›")};
        c.text(383.,114.,label,10.,W::Regular,theme::CYAN,H::Right);
    }
    if !hourly {week(c,&report.days);return;}
    let now_col=std::iter::once((crate::tr!("现在","Now"), report.temp, condition));
    let cols=report.hours.iter().filter(|h|h.at>now).map(|h|(h.clock.as_str(),h.temp,weather::kind(h.code,h.day)));
    for (i,(label,temp,symbol)) in now_col.chain(cols).take(7).enumerate() {
        let x=column(i);
        if i==0 {
            c.fill(x-23.,117.,46.,45.,8.,Color32::from_rgba_unmultiplied(49,141,220,42));
            c.stroke(x-23.,117.,46.,45.,8.,0.9,Color32::from_rgb(64,133,189));
        }
        c.text(x,128.,label,9.,W::Regular,if i==0{theme::WHITE}else{theme::GRAY},H::Center);
        icon(c,x,140.,17.,symbol);
        paint_temp(c,x,158.,&temp_text(temp),11.,W::Semibold,theme::WHITE,H::Center);
    }
}
