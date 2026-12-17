use super::*;
use crate::extras::{setting_row, settings_card, settings_hint, settings_label};

impl App {
    pub fn atmosphere_settings(&mut self, ui: &mut egui::Ui) {
        let strip=self.settings.minimal;
        let v=&mut self.settings.dabai.atmosphere;
        settings_label(ui,crate::tr!("光感与动效","Light and motion"));
        settings_card(ui,|ui|{
            setting_row(ui,crate::tr!("沉浸光感","Immersive light"),crate::tr!("移入卡片和按钮时点亮相邻边缘。关闭可减少绘制开销。","Light nearby edges on hover. Turn off to reduce rendering work."),&mut v.immersive_light);
            ui.separator();
            setting_row(ui,crate::tr!("交互粒子","Interaction particles"),crate::tr!("调节音量、亮度或清空提醒时显示粒子。","Show particles on level changes and when clearing alerts."),&mut v.edge_particles);
            ui.separator();
            if strip{
                setting_row(ui,crate::tr!("灵动条流光","Strip glow"),crate::tr!("收至灵动条时显示彩色流光。","Show a colour flow on the collapsed strip."),&mut v.strip_light);
                ui.separator();
            }
            setting_row(
                ui,
                crate::tr!("环境流光", "Ambient light"),
                crate::tr!(
                    "跟随处理器负载与桌面明暗变化。",
                    "Respond to CPU usage and desktop brightness."
                ),
                &mut v.ambient,
            );
            ui.separator();
            setting_row(
                ui,
                crate::tr!("提醒光影", "Notification flow"),
                crate::tr!(
                    "消息与系统提醒沿岛边流动，颜色随应用和事件变化。",
                    "Flowing light follows the app or event colors."
                ),
                &mut v.message_light,
            );
            ui.separator();
            setting_row(
                ui,
                crate::tr!("天气动效", "Weather motion"),
                crate::tr!(
                    "跟随昼夜与实况变化，仅在展开天气卡片时播放。",
                    "Follows the time of day and forecast while the weather card is visible."
                ),
                &mut v.forecast,
            );
        });

    }
    pub fn market_settings(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.atmosphere;
        let v = &mut self.settings.dabai.atmosphere;
        let before = v.clone();
        let trial = s.trial.filter(|(id, end)| *id == NEW_YEAR && *end > self.t);
        let was_trial = s.trial;
        let applied = v.pack == NEW_YEAR;
        settings_card(ui, |ui| {
            festival::preview(ui);
            ui.add_space(9.);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(crate::tr!("瑞羊迎春", "Lantern Lamb"))
                        .strong()
                        .size(18.),
                );
                if applied {
                    ui.colored_label(
                        if ui.visuals().dark_mode {
                            Color32::from_rgb(112, 222, 170)
                        } else {
                            Color32::from_rgb(10, 120, 70)
                        },
                        crate::tr!("使用中", "Active"),
                    );
                } else if let Some((_, end)) = trial {
                    ui.label(
                        crate::tr!("试用剩余 {} 秒","{} s remaining";(end-self.t).ceil() as i32),
                    );
                }
            });
            settings_hint(ui,crate::tr!("小羊抱灯，祥云镶金。试用 30 秒后恢复原样，原主题设置会保留。","Try the lantern and gold cloud design for 30 seconds. Your base theme is kept."));
            ui.add_space(7.);
            ui.horizontal_wrapped(|ui| {
                if applied {
                    if ui
                        .add_sized(
                            [112., 32.],
                            egui::Button::new(crate::tr!("恢复原主题", "Remove skin")),
                        )
                        .clicked()
                    {
                        v.pack = 0;
                        s.trial = None;
                    }
                } else {
                    if ui
                        .add_sized(
                            [106., 32.],
                            egui::Button::new(if trial.is_some() {
                                crate::tr!("结束试用", "Stop trial")
                            } else {
                                crate::tr!("试用 30 秒", "Try for 30 s")
                            }),
                        )
                        .clicked()
                    {
                        s.trial = if trial.is_some() {
                            None
                        } else {
                            Some((NEW_YEAR, self.t + 30.))
                        };
                    }
                    let use_button = egui::Button::new(
                        egui::RichText::new(crate::tr!("应用皮肤", "Apply skin"))
                            .color(Color32::WHITE),
                    )
                    .fill(Color32::from_rgb(186, 34, 39));
                    if ui.add_sized([106., 32.], use_button).clicked() {
                        s.trial = None;
                        v.pack = NEW_YEAR;
                    }
                }
            });
        });
        if s.trial.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(350));
        }
        let active = v.pack == NEW_YEAR
            || s.trial
                .is_some_and(|(id, end)| id == NEW_YEAR && end > self.t);
        if !active {
            s.winter.until = 0.;
        }
        settings_label(ui, crate::tr!("新年皮肤设置", "New Year options"));
        if !active {
            settings_hint(
                ui,
                crate::tr!(
                    "试用或应用皮肤后，可以开启桌面飘雪和迎新互动。",
                    "Try or apply the skin to enable snow and interactions."
                ),
            );
        }
        ui.add_enabled_ui(active, |ui| {
            settings_card(ui, |ui| {
                setting_row(
                    ui,
                    crate::tr!("桌面飘雪", "Desktop snowfall"),
                    crate::tr!(
                        "飘雪和迎新互动只出现在桌面，不遮挡应用窗口。",
                        "Snow and celebrations stay on the desktop, behind apps."
                    ),
                    &mut v.winter,
                );
                setting_row(
                    ui,
                    crate::tr!("岛顶积雪", "Snow cap"),
                    crate::tr!(
                        "飘雪时在岛顶缓缓堆积，移入鼠标扫开积雪。",
                        "Hover over the island to brush away snow."
                    ),
                    &mut v.snow,
                );
                ui.horizontal_wrapped(|ui| {
                    ui.label(crate::tr!("雪量", "Density"));
                    for (i, t) in [
                        crate::tr!("轻", "Light"),
                        crate::tr!("中", "Medium"),
                        crate::tr!("浓", "Heavy"),
                    ]
                    .iter()
                    .enumerate()
                    {
                        ui.selectable_value(&mut v.depth, (i + 1) as u8, *t);
                    }
                    if ui
                        .button(if s.winter.until > self.t {
                            crate::tr!("结束互动", "Stop")
                        } else {
                            crate::tr!("迎新互动 · 30 秒", "Celebrate · 30 s")
                        })
                        .clicked()
                    {
                        s.winter.until = if s.winter.until > self.t {
                            0.
                        } else {
                            self.t + 30.
                        };
                    }
                });
            });
        });
        if before != *v {
            self.settings.save();
        }
        if before != self.settings.dabai.atmosphere
            || was_trial != s.trial
            || ui.ctx().input(|i| i.pointer.any_released())
        {
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
        }
    }
}
