use super::state::{charge, connected, low, percent};
use super::*;
use std::f32::consts::{FRAC_PI_2, TAU};
/// A fixed gap separates the bolt from the charging light at capsule scale.
pub(crate) fn charging_mouse_ring(c:&Card,x:f32,y:f32,radius:f32,width:f32,symbol:f32,time:f64){
    let middle=radius-width*0.5;
    let angle=-0.91_f32;
    let gap=0.46;
    let start=angle+gap;
    let length=TAU-gap*2.;
    let green=Color32::from_rgb(37,199,91);
    c.arc(x,y,middle,start,start+length,width,green);
    let animate=c.live && crate::bar_layout::animations_enabled() && c.ui.style().animation_time>0.;
    let phase=if animate {(time/2.1).rem_euclid(1.) as f32}else{0.5};
    let end=start+length*phase;
    for (span,tint) in [(0.85,Color32::from_rgb(70,221,106)),(0.49,Color32::from_rgb(111,240,146)),(0.19,Color32::from_rgb(194,255,207))]{
        let tail=end-span;
        if end>start {c.arc(x,y,middle,tail.max(start),end,width,tint);}
        if tail<start {c.arc(x,y,middle,tail+length,start+length,width,tint);}
    }
    crate::extras::device_icon_tinted(c,DeviceKind::Mouse,x-symbol/2.,y-symbol/2.,symbol,theme::WHITE);
    lightning(c,x+middle*angle.cos(),y+middle*angle.sin(),radius*0.76,theme::WHITE);
    if animate {c.ui.ctx().request_repaint_after(std::time::Duration::from_millis(70));}
}
#[derive(Copy, Clone)]
pub(super) struct Meter<'a> {
    pub d: &'a Device,
    pub fx: Option<&'a WirelessFx>,
    pub time: f64,
    pub enter: f32,
    pub live: bool,
    pub linked: bool,
}
impl<'a> Meter<'a> {
    pub(super) fn new(app: &'a App, d: &'a Device, index: Option<usize>) -> Self {
        Self {
            d,
            fx: app.wireless_fx.get(&d.id),
            time: app.t,
            enter: index.map_or(1., |i| app.arrival(i)),
            live: index.is_some(),
            linked: app.established(d),
        }
    }
    fn on(&self) -> bool {
        charge(self.d, self.fx) == Some(true)
    }
    fn transition(&self) -> f32 {
        let Some((_, at)) = self.fx.filter(|_| self.live).and_then(|f| f.morph) else {
            return 1.;
        };
        anim::ease_out_cubic(((self.time - at) as f32 / 0.8).clamp(0., 1.))
    }
    fn level(&self) -> f32 {
        let next = f32::from(self.d.battery.unwrap_or(0));
        let old = self
            .fx
            .filter(|_| self.live)
            .and_then(|f| f.morph)
            .map_or(next, |(n, _)| f32::from(n));
        old + (next - old) * self.transition()
    }
    fn bolt_scale(&self) -> f32 {
        let fx = self.fx.filter(|_| self.live);
        if !self.on() {
            return fx
                .and_then(|v| v.unplug)
                .map_or(0., |at| (1. - (self.time - at) as f32 / 0.35).clamp(0., 1.));
        }
        if let Some(age) = fx
            .and_then(|f| f.plug)
            .map(|at| (self.time - at) as f32)
            .filter(|&dt| (0.0..0.55).contains(&dt))
        {
            return if age < 0.33 {
                1.35 * age / 0.33
            } else {
                1. + 0.35 * (0.55 - age) / 0.22
            };
        }
        if !self.live || self.d.battery == Some(100) {
            return 1.;
        }
        let beat = ((self.time / 1.8).fract() as f32 - 0.91).abs() / 0.09;
        1. + 0.22 * (1. - beat).max(0.)
    }
    pub(super) fn ring(
        &self,
        c: &Card,
        x: f32,
        y: f32,
        radius: f32,
        width: f32,
        symbol: f32,
        hover: bool,
    ) {
        if self.d.icon_kind()==DeviceKind::Mouse && self.on() {
            charging_mouse_ring(c,x,y,radius,width,symbol,self.time);
            return;
        }
        let middle = radius - width * 0.5;
        let mut track = if hover {
            paint::mix(theme::TRACK, theme::WHITE, 0.18)
        } else {
            theme::TRACK
        };
        let mut ink = color(self.d, self.fx);
        if self.live && low(self.d, self.fx) && ink == theme::RED {
            track = paint::mix(track, theme::RED, 0.22)
        }
        if self.d.battery.is_none() && !self.linked {
            let step = TAU / 24.;
            for n in 0..24 {
                let a = step * n as f32;
                c.arc(x, y, middle, a, a + step * 0.42, width * 0.8, track)
            }
        } else {
            c.ring_centered(x, y, middle, width, track);
            if self.d.battery.is_none() {
                c.ring_centered(x, y, middle, width / 2., theme::LINK);
            }
        }
        if !self.d.stale_at(Instant::now()) {
            if let Some(from) = self.fx.filter(|_| self.live).and_then(|f| f.start_color) {
                ink = paint::mix(from, ink, self.transition());
            }
        }
        if self.live && low(self.d, self.fx) {
            let period = if ink == theme::RED { 1.3 } else { 2.6 };
            let breath = (1. - ((self.time / period) as f32 * TAU).cos()) / 2.;
            ink = paint::mix(ink, track, 0.6 * breath);
        }
        let progress=(self.level()*0.01).clamp(0.,1.)*anim::ease_out_cubic(self.enter);
        let start=-FRAC_PI_2;
        let angle=progress*TAU;
        if radius>=23. && self.d.battery.is_some() {
            crate::paint::instrument_arc(c,(x,y),middle,width,-FRAC_PI_2,TAU,progress,24,track,ink);
        } else if progress>0.001 {
            c.arc(x,y,middle,-FRAC_PI_2,-FRAC_PI_2+progress*TAU,width,ink);
        }
        if self.live {
            if let Some(fx) = self.fx {
                for at in [fx.plug, fx.full].into_iter().flatten() {
                    for delay in [0., 0.9] {
                        let age = ((self.time - at) as f32 - delay) / 0.9;
                        if (0.0..1.0).contains(&age) {
                            c.ring_centered(
                                x,
                                y,
                                radius * (0.95 + age * 0.5),
                                (width / 2.).max(1.),
                                paint::alpha(ink, (1. - age) * 0.85),
                            );
                        }
                    }
                }
                if let Some(k) = fx
                    .full
                    .map(|at| (self.time - at) as f32 / 1.1)
                    .filter(|k| (0.0..1.0).contains(k))
                {
                    let a = start + TAU * anim::ease_in_out(k);
                    c.arc(
                        x,
                        y,
                        middle,
                        a,
                        a + TAU * 0.14,
                        width,
                        paint::alpha(paint::mix(ink, theme::WHITE, 0.65), 1. - k),
                    )
                }
            }
            if self.on() && self.enter >= 1.0 && (0.12..TAU - 0.006).contains(&angle) {
                let phase = (self.time / 1.8).fract() as f32;
                let sweep = (angle / 2.).min(TAU * 0.1);
                let edge = start + (angle - sweep) * anim::ease_in_out(phase);
                let glow = paint::mix(ink, theme::WHITE, 0.65);
                let opacity =
                    anim::smoothstep(0., 0.15, phase) * (1. - anim::smoothstep(0.85, 1., phase));
                c.arc(
                    x,
                    y,
                    middle,
                    edge,
                    edge + sweep,
                    width,
                    paint::alpha(glow, opacity),
                );
                if phase > 0.8 {
                    let k = (phase - 0.8) * 5.;
                    let end = start + angle;
                    c.circle(
                        x + middle * end.cos(),
                        y + middle * end.sin(),
                        width * (0.3 + 0.55 * k),
                        paint::alpha(glow, (std::f32::consts::PI * k).sin()),
                    );
                }
            }
        }
        let dx = self
            .fx
            .filter(|_| self.live)
            .and_then(|f| f.nudge)
            .map_or(0., |at| {
                let age = (self.time - at) as f32;
                if (0.0..1.2).contains(&age) {
                    (age * TAU / 0.6).sin() * (1. - age / 1.2) * 2.5
                } else {
                    0.
                }
            });
        let chip =
            self.d.kind == DeviceKind::Receiver24G && self.d.battery.is_none() && radius >= 15.;
        let tint = if self.d.connected && (!self.d.stale_at(Instant::now()) || self.linked) {
            theme::WHITE
        } else {
            theme::DIM
        };
        crate::extras::device_icon_tinted(
            c,
            self.d.icon_kind(),
            x + dx - symbol / 2.,
            y - symbol / 2. - if chip { radius * 0.08 } else { 0. },
            symbol,
            tint,
        );
        if chip {
            let k = if radius > 35. { 1.4 } else { 1. };
            let ry = y + radius * 1.08 - 7. * k;
            c.fill(
                x - 14. * k - 2.,
                ry - 7. * k - 2.,
                28. * k + 4.,
                14. * k + 4.,
                7. * k + 2.,
                Color32::BLACK,
            );
            c.fill(
                x - 14. * k,
                ry - 7. * k,
                28. * k,
                14. * k,
                7. * k,
                theme::LINK,
            );
            c.centered_text(x, ry, if crate::bt::nearlink(&self.d.name){crate::tr!("星闪","NL")}else{"2.4G"}, 9. * k, W::Bold, theme::WHITE, H::Center);
        }
    }
    pub(super) fn value(&self, c: &Card, x: f32, y: f32, size: f32, alignment: H) {
        if self.d.icon_kind()==DeviceKind::Mouse && self.on() {
            c.centered_text(x,y,crate::tr!("充电中","Charging"),size,W::Semibold,theme::GREEN,alignment);
            return;
        }
        if self.linked && self.d.battery.is_none() {
            let label = if self.on() {
                crate::tr!("充电中", "Charging")
            } else {
                connected()
            };
            c.centered_text(
                x,
                y,
                label,
                size * 0.87,
                W::Semibold,
                theme::LINK_SOFT,
                alignment,
            );
            return;
        }
        let ink = color(self.d, self.fx);
        let displayed = self.level()
            * if self.d.kind == DeviceKind::Receiver24G {
                1.
            } else {
                anim::ease_out_cubic(self.enter)
            };
        let text = self.d.battery.map_or_else(
            || "···".to_owned(),
            |_| percent(displayed.round() as u8, self.d.reading.as_ref()),
        );
        let weight = if self.d.battery.is_some() && !self.d.stale_at(Instant::now()) {
            W::Bold
        } else {
            W::Semibold
        };
        let bolt_scale = self.bolt_scale();
        let extra = if bolt_scale > 0. {
            size * 0.62 + 2.
        } else {
            0.
        };
        let width = c.text_w(&text, size, weight) + extra;
        let start = match alignment {
            H::Left => x,
            H::Right => x - width,
            H::Center => x - width * 0.5,
        };
        if extra > 0. {
            lightning(c, start + size * 0.31, y, size * 0.84 * bolt_scale, ink)
        }
        c.centered_text(start + extra, y, &text, size, weight, ink, H::Left);
    }
}
pub(super) fn lightning(c: &Card, x: f32, y: f32, size: f32, tint: Color32) {
    let at = |(u, v): (f32, f32)| (x + u * size, y + v * size);
    for triangle in [
        [(0.1, -0.47), (-0.31, 0.07), (0.05, 0.07)],
        [(-0.11, 0.49), (0.3, -0.07), (-0.04, -0.07)],
    ] {
        c.poly(&triangle.map(at), tint);
    }
}
