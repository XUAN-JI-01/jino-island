use super::*;

impl State {
    pub(crate) fn radio_on(&self,slot:usize)->bool { self.radios.value[slot]==RadioState::On }
    pub(crate) fn home_levels(
        &mut self,
        c: &Card,
        env: &Env,
        cmds: &mut Vec<Cmd>,
        displays: &[Display],
        target: Option<&str>,
        slot: usize,
    ) {
        let ctx = c.ui.ctx();
        if c.live && !env.recording {
            self.refresh_home(ctx, displays);
        }
        for (i, title) in ["Wi-Fi", crate::tr!("蓝牙", "BT")].into_iter().enumerate() {
            if i != slot { continue; }
            let y = 50. + 23. * i as f32;
            let state = self.radios.value[i];
            let on=state==RadioState::On;
            let ink=if on{ACCENT}else{crate::paint::alpha(theme::WHITE,0.085)};
            let r = c
                .hit(19., y - 11., 86., 22., ("overview-radio", i))
                .on_hover_text(format!("{} · {}", title, state.text()));
            c.circle(30.,y,8.,ink);
            glyph(&c.scaled(30.,y,0.75),i,30.,y,if on{Color32::from_rgb(10,36,55)}else{theme::WHITE});
            c.centered_text(42.,y,title,10.,W::Semibold,theme::WHITE,H::Left);
            let label = if self.switching_radio == Some(i) || state==RadioState::Pending {
                "…"
            } else {
                state.text()
            };
            c.centered_text(
                100.,
                y,
                &c.fit(label, 9., W::Regular, 33.),
                9.,
                W::Regular,
                theme::GRAY,
                H::Right,
            );
            if self.switching_radio.is_none()
                && c.live
                && r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
            {
                if let Some(next) = state.target() {
                    self.radio(ctx, i, next);
                } else {
                    open_settings(
                        cmds,
                        if i == 0 {
                            "ms-settings:network-wifi"
                        } else {
                            "ms-settings:bluetooth"
                        },
                    );
                }
            }
        }
        let (light, mixed) = self.brightness.levels(target);
        let muted = env.volume.is_some_and(|(_, m)| m);
        for (i, y, level, title, ink) in [
            (
                1usize,
                95.,
                light,
                crate::tr!("亮度", "Brightness"),
                Color32::from_rgb(255, 172, 64),
            ),
            (
                0,
                114.,
                env.volume.map(|(v, _)| v.min(100) as u8),
                crate::tr!("音量", "Volume"),
                Color32::from_rgb(107, 198, 255),
            ),
        ] {
            if slot != 3-i { continue; }
            let icon = if level.is_some() {
                theme::WHITE
            } else {
                theme::GRAY
            };
            if i == 0 {
                crate::paint::speaker(&c.scaled(32., y, 0.75), 32., y, muted, icon);
                if level.is_some()
                    && c.hit(21., y - 9., 20., 18., "home-mute")
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(crate::tr!("切换静音", "Toggle mute"))
                        .clicked()
                {
                    cmds.push(Cmd::ToggleMute);
                }
            } else {
                c.circle(32., y, 3., icon);
                for k in 0..8 {
                    let (a, b) = (k as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                    c.seg(
                        (32. + 4.5 * a, y + 4.5 * b),
                        (32. + 6. * a, y + 6. * b),
                        1.1,
                        icon,
                    );
                }
            }
            let (x,w)=(43.,58.);
            let rail=c.clipped(x,y-7.,w,14.);
            rail.fill(x,y-7.,w,14.,7.,crate::paint::alpha(theme::WHITE,0.082));
            let Some(v) = level else {
                if c.hit(42., y - 9., 59., 18., ("home-unavailable", i))
                    .on_hover_text(format!("{} · 暂不可用", title))
                    .clicked()
                {
                    open_settings(
                        cmds,
                        if i == 0 {
                            "ms-settings:sound"
                        } else {
                            "ms-settings:display"
                        },
                    );
                }
                continue;
            };
            let r = c
                .hit_drag(42., y - 9., 59., 18., ("home-level", i))
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let point = r.interact_pointer_pos().filter(|_| {
                r.is_pointer_button_down_on() || r.dragged() || r.drag_stopped() || r.clicked()
            });
            let minimum = if i == 1 {
                self.brightness.minimum(target)
            } else {
                0
            };
            let shown = point.map_or(v, |p| {
                (((c.to_local(p).x - x) / w * 100.).round() as u8).clamp(minimum, 100)
            });
            let filled = w * shown as f32 / 100.;
            if filled>0.{
                let tint=if i==0 && muted && point.is_none(){theme::GRAY}else{ink};
                rail.clipped(x,y-7.,filled,14.).fill(x,y-7.,w,14.,7.,crate::paint::alpha(tint,0.81));
            }
            let readout=format!("{shown}%");
            let label=|face:&Card,color|face.centered_text(x+w*0.5,y,&readout,8.6,W::Bold,color,H::Center);
            if filled>0. {label(&rail.clipped(x,y-7.,filled,14.),Color32::from_rgb(12,26,36));}
            if filled<w {label(&rail.clipped(x+filled,y-7.,w-filled,14.),theme::WHITE);}
            if r.hovered() || point.is_some() {
                rail.stroke(x+0.5,y-6.5,w-1.,13.,6.5,0.8,crate::paint::alpha(theme::WHITE,0.39));
            }
            if c.live && (r.drag_stopped() || r.clicked()) && point.is_some() {
                if i == 0 {
                    cmds.push(Cmd::SetVolume(shown.into()));
                } else if shown != v || mixed.is_some() {
                    self.set_brightness(ctx, target, shown);
                }
            }
            crate::visual::control_light(c,c.rect(x,y-7.,w,14.),7.);
            r.on_hover_text(format!("{title}  {shown}%"));
        }
    }
}
