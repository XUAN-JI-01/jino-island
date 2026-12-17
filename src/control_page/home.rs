use super::*;

impl State {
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
            let ink = if state == RadioState::On {
                if i == 0 {
                    Color32::from_rgb(49, 199, 116)
                } else {
                    Color32::from_rgb(53, 149, 250)
                }
            } else {
                Color32::from_white_alpha(56)
            };
            let r = c
                .hit(19., y - 11., 86., 22., ("overview-radio", i))
                .on_hover_text(format!("{} · {}", title, state.text()));
            c.circle(29., y, if r.hovered() { 10. } else { 9. }, ink);
            glyph(&c.scaled(29., y, 0.78), i, 29., y, theme::WHITE);
            c.centered_text(42., y, title, 10., W::Semibold, theme::WHITE, H::Left);
            let label = if self.switching_radio == Some(i) || state==RadioState::Pending {
                "…"
            } else {
                state.text()
            };
            c.centered_text(
                104.,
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
            let (x, w) = (45., 52.);
            c.fill(x, y - 2.7, w, 5.4, 2.7, Color32::from_white_alpha(47));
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
            if filled > 0. {
                c.fill(
                    x,
                    y - 2.7,
                    filled.max(3.),
                    5.4,
                    2.7,
                    if i == 0 && muted && point.is_none() {
                        theme::GRAY
                    } else {
                        ink
                    },
                );
            }
            if r.hovered() || point.is_some() {
                c.circle(x + filled, y, 3.6, theme::WHITE);
            }
            if c.live && (r.drag_stopped() || r.clicked()) && point.is_some() {
                if i == 0 {
                    cmds.push(Cmd::SetVolume(shown.into()));
                } else if shown != v || mixed.is_some() {
                    self.set_brightness(ctx, target, shown);
                }
            }
            r.on_hover_text(format!("{title}  {shown}%"));
        }
    }
}
