use super::*;
use crate::extras::{setting_row, settings_card, settings_hint, settings_label};

// Generate the contact sheet from the same palette as the live ribbon.
// Keep a texture per skin in the settings viewport, never a captured desktop.
fn cover(ui: &mut egui::Ui, id: u8) {
    let key = egui::Id::new(("jino-skin-art", id));
    let tex = ui
        .data(|s| s.get_temp::<egui::TextureHandle>(key))
        .unwrap_or_else(|| {
            let pal = palette(id, 0.5);
            let mut pic = egui::ColorImage::new([360, 184], Color32::BLACK);
            for y in 0..184 {
                for x in 0..360 {
                    let (u, v) = (x as f32 / 360., y as f32 / 184.);
                    let k = 0.4 + (u * 4.6 + id as f32 * 1.7).cos() * 0.21;
                    let a = (v - k).abs();
                    let b = (v - 0.7 + u * 0.45).abs();
                    let ink = color(pal[1], pal[2], u * 0.72 + v * 0.5);
                    pic[(x, y)] = color(
                        pal[0],
                        ink,
                        0.08 + 0.47 * (-a * 4.).exp()
                            + 0.37 * (-b * 8.).exp()
                            + 0.22 * (-a * 54.).exp(),
                    );
                }
            }
            let handle = ui.ctx().load_texture(
                format!("jino-cover-{id}"),
                pic,
                egui::TextureOptions::LINEAR,
            );
            ui.data_mut(|d| d.insert_temp(key, handle.clone()));
            handle
        });
    let w = ui.available_width();
    let h = (w * 0.515).min(114.);
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
    let p = ui.painter();
    p.add(egui::Shape::from(
        egui::epaint::RectShape::filled(rect, 8, Color32::WHITE)
            .with_texture(tex.id(), Rect::from_min_max(pos2(0., 0.), pos2(1., 1.))),
    ));
    let b = Rect::from_center_size(rect.center(), vec2(w.min(219.) * 0.73, h * 0.31));
    p.rect_filled(
        b.expand(0.6),
        b.height() * 0.5 + 0.6,
        Color32::from_rgb(8, 12, 18),
    );
    wash(
        p,
        b.shrink(0.8),
        b.height() / 2. - 0.8,
        palette(id, 0.),
        1.4,
        true,
        None,
        None,
        false,
    );
    let z = b.height() / 16.;
    for i in [-1., 1.] {
        for dx in 0..3 {
            for dy in 0..5 {
                let point = b.center() + vec2((i * 3.8 + dx as f32 - 1.) * z, (dy as f32 - 2.) * z);
                p.rect_filled(
                    Rect::from_center_size(point, vec2(z * 0.91, z * 0.91)),
                    0.,
                    Color32::WHITE,
                );
            }
        }
    }
}
impl App {
    pub fn atmosphere_settings(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.atmosphere;
        let v = &mut self.settings.dabai.atmosphere;
        let before = v.clone();
        settings_label(ui, crate::tr!("皮肤市场", "Skin collection"));
        settings_card(ui, |ui| {
            let mut action = None;
            let cols = if ui.available_width() >= 454. { 3 } else { 1 };
            ui.columns(cols, |columns| {
                for (idx, title) in [
                    crate::tr!("潮汐蓝", "Tide"),
                    crate::tr!("暮杏", "Apricot"),
                    crate::tr!("竹影", "Bamboo"),
                ]
                .iter()
                .enumerate()
                {
                    let id = idx as u8 + 1;
                    let ui = &mut columns[idx % cols];
                    ui.push_id(id, |ui| {
                        cover(ui, id);
                        ui.spacing_mut().interact_size.y = 26.;
                        ui.spacing_mut().button_padding = vec2(10., 4.);
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(*title);
                            if let Some((_, end)) = s.trial.filter(|(n, _)| *n == id) {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} s",
                                        (end - self.t).ceil().max(0.)
                                    ))
                                    .small(),
                                );
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            let now = s.trial.is_some_and(|(n, _)| n == id);
                            if ui
                                .add_enabled(
                                    v.pack != id,
                                    egui::Button::new(if now {
                                        crate::tr!("结束", "Stop")
                                    } else {
                                        crate::tr!("试用", "Try")
                                    }),
                                )
                                .clicked()
                            {
                                action = Some((if now { 0 } else { id }, true));
                            }
                            if ui
                                .add_enabled(
                                    v.pack != id,
                                    egui::Button::new(if v.pack == id {
                                        crate::tr!("使用中", "Current")
                                    } else {
                                        crate::tr!("应用", "Apply")
                                    }),
                                )
                                .clicked()
                            {
                                action = Some((id, false));
                            }
                        });
                        ui.add_space(4.);
                    });
                }
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        v.pack != 0 || s.trial.is_some(),
                        egui::Button::new(crate::tr!("移除皮肤", "Remove skin")),
                    )
                    .clicked()
                {
                    action = Some((0, false));
                }
                settings_hint(
                    ui,
                    crate::tr!(
                        "试用 30 秒后自动还原，应用皮肤会保留当前主题材质。",
                        "Try for 30 seconds. Skins keep the current material."
                    ),
                );
            });
            if let Some((n, preview)) = action {
                s.trial = if preview && n != 0 {
                    Some((n, self.t + 30.))
                } else {
                    None
                };
                if !preview {
                    v.pack = n;
                }
                ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
            }
            if s.trial.is_some() {
                ui.ctx().request_repaint_after(Duration::from_millis(500));
            }
        });
        settings_label(ui, crate::tr!("显示与提醒", "Display and alerts"));
        settings_card(ui, |ui| {
            setting_row(
                ui,
                crate::tr!("简洁模式", "Active items only"),
                crate::tr!(
                    "只保留 Jino 和进行中的内容。也可从托盘切换。",
                    "Keep Jino and ongoing activities. Also available in the tray."
                ),
                &mut v.active,
            );
            setting_row(
                ui,
                crate::tr!("专注免打扰", "Quiet focus"),
                crate::tr!(
                    "专注期间收起普通消息，保留计时、日程、健康和低电量等重要提醒。",
                    "Keep time-sensitive alerts while focusing."
                ),
                &mut v.quiet,
            );
            setting_row(
                ui,
                crate::tr!("环境流光", "Ambient light"),
                crate::tr!(
                    "跟随处理器负载与桌面明暗变化。市场皮肤自带流光。",
                    "Respond to CPU usage and desktop brightness. Included with skins."
                ),
                &mut v.ambient,
            );
            setting_row(
                ui,
                crate::tr!("消息掠光", "Message shimmer"),
                crate::tr!(
                    "收到新消息时扫过一道柔光。",
                    "A brief sweep on incoming messages."
                ),
                &mut v.message_light,
            );
            setting_row(ui,crate::tr!("下载进度","Downloads"),crate::tr!("监测系统下载目录的临时文件，在本机读取支持的浏览器下载进度。","Watch temporary files in Downloads and read supported browser progress locally."),&mut v.downloads);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(crate::tr!("演示下载", "Preview download"))
                    .clicked()
                {
                    s.preview = Some(self.t + 7.);
                    s.preview_kind = 1;
                }
                if ui
                    .button(crate::tr!("演示消息光效", "Preview shimmer"))
                    .clicked()
                {
                    s.preview = Some(self.t + 1.6);
                    s.preview_kind = 2;
                    s.message_at = Some(self.t);
                }
            });
            setting_row(
                ui,
                crate::tr!("天气动效", "Weather motion"),
                crate::tr!(
                    "只在天气卡片可见时播放。在卡片中点「漫游」预览所有场景。",
                    "Only on the visible weather card. Choose Tour to explore."
                ),
                &mut v.forecast,
            );
        });
        settings_label(ui, crate::tr!("新年桌面", "New Year desktop"));
        settings_card(ui, |ui| {
            setting_row(
                ui,
                crate::tr!("桌面飘雪", "Desktop snowfall"),
                crate::tr!(
                    "移动鼠标拨开雪花，拖动窗口时降低刷新频率。",
                    "Stir the snow with your pointer. Slows while dragging."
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
        if before.active != v.active {
            self.dabai.idle_fold = Default::default();
        }
        if before != *v {
            self.settings.save();
        }
        if ui.ctx().input(|i| i.pointer.any_released()) {
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
        }
    }
}
