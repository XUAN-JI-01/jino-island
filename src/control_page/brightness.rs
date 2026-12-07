use super::{native, repaint_text, Card, Display, Worker, ACCENT, BRIGHTNESS_POLL, H, W};
use crate::theme;
use eframe::egui::{self, Color32};
use std::time::Instant;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Screen {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) center: (i32, i32),
    pub(super) single: bool,
}

impl Screen {
    fn center(display: &Display) -> (i32, i32) {
        let b = display.bounds;
        (b.left.midpoint(b.right), b.top.midpoint(b.bottom))
    }

    pub(super) fn from_display(display: &Display, single: bool) -> Self {
        Self {
            id: display.id.clone(),
            label: display.label.clone(),
            center: Self::center(display),
            single,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct BrightnessDevice {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) value: Option<u8>,
    pub(super) software: bool,
    pub(super) error: Option<&'static str>,
}

impl BrightnessDevice {
    /// Save the physical display preference independently of the write mechanism.
    fn selection_id(&self) -> &str {
        if self.software {
            self.id.strip_prefix("dim:").unwrap_or(&self.id)
        } else {
            &self.id
        }
    }
}

#[derive(Default)]
pub(super) struct Brightness {
    pub(super) worker: Worker<Vec<BrightnessDevice>>,
    screens: Vec<Screen>,
    rescan: bool,
    pending: Option<(Vec<String>, u8)>,
    pub(super) picker: bool,
}

impl Brightness {
    pub(super) fn refresh(&mut self, ctx: &egui::Context, displays: &[Display]) -> bool {
        let changed = self.screens.len() != displays.len()
            || self.screens.iter().zip(displays).any(|(old, d)| {
                old.id != d.id || old.label != d.label || old.center != Screen::center(d)
            });
        if changed {
            self.screens = displays
                .iter()
                .map(|d| Screen::from_display(d, displays.len() == 1))
                .collect();
            self.rescan = true;
            self.pending = None;
        }
        self.worker.collect();
        if self.rescan {
            // Keep an in-flight hardware operation single-flight, but discard its obsolete readings.
            self.worker.value.clear();
            self.worker.error = None;
            self.worker.completed = None;
            self.rescan = self.worker.task.is_some();
        }
        self.start_pending(ctx);
        if self.worker.due(BRIGHTNESS_POLL) {
            if self.screens.is_empty() {
                self.worker.completed = Some(Instant::now());
            } else {
                let screens = self.screens.clone();
                self.worker
                    .run(ctx, false, move || native::brightness(&screens, None));
            }
        }
        changed
    }

    fn start_pending(&mut self, ctx: &egui::Context) {
        if self.worker.task.is_some() {
            return;
        }
        if let Some((ids, percent)) = self.pending.take() {
            let screens = self.screens.clone();
            self.worker.run(ctx, true, move || {
                native::brightness(&screens, Some((&ids, percent)))
            });
        }
    }

    pub(super) fn queue_write(&mut self, ctx: &egui::Context, ids: Vec<String>, value: u8) {
        self.pending = Some((ids, value));
        self.start_pending(ctx);
    }

    fn devices<'a>(
        &'a self,
        target: Option<&'a str>,
    ) -> impl Iterator<Item = &'a BrightnessDevice> {
        self.worker
            .value
            .iter()
            .filter(move |d| target.is_none_or(|id| d.selection_id() == id))
    }

    pub(super) fn writable_ids(&self, target: Option<&str>) -> Vec<String> {
        self.devices(target)
            .filter(|d| d.value.is_some())
            .map(|d| d.id.clone())
            .collect()
    }

    pub(super) fn minimum(&self, target: Option<&str>) -> u8 {
        if self
            .devices(target)
            .any(|d| d.software && d.value.is_some())
        {
            10
        } else {
            0
        }
    }

    /// The thumb represents the mean. The readout shows the full interval for a mixed group.
    pub(super) fn levels(&self, target: Option<&str>) -> (Option<u8>, Option<String>) {
        let (mut min, mut max, mut sum, mut count) = (100u8, 0u8, 0u32, 0u32);
        for value in self.devices(target).filter_map(|d| d.value) {
            min = min.min(value);
            max = max.max(value);
            sum += u32::from(value);
            count += 1;
        }
        let mean = (count > 0).then(|| ((sum + count / 2) / count) as u8);
        (mean, (min < max).then(|| format!("{min}–{max}%")))
    }

    pub(super) fn busy(&self, level: Option<u8>) -> bool {
        self.pending.is_some()
            || self.worker.writing
            || (level.is_none() && self.worker.task.is_some())
    }

    pub(super) fn notice(&self, target: Option<&str>) -> Option<String> {
        if let Some(error) = self.worker.error {
            return Some(error.into());
        }
        if self.worker.task.is_some() && self.worker.value.is_empty() {
            return None;
        }
        if let Some(id) = target {
            return match self.devices(Some(id)).next() {
                Some(device) => device.error.map(str::to_owned).or_else(|| {
                    device
                        .software
                        .then(|| "软件调暗 · 可调 10–100%，调至 100% 恢复原画面".into())
                }),
                None => Some("所选屏幕已断开，可重新选择屏幕".into()),
            };
        }
        let total = self.worker.value.len();
        let available = self.devices(None).filter(|d| d.value.is_some()).count();
        let software = self
            .devices(None)
            .filter(|d| d.software && d.value.is_some())
            .count();
        if software > 0 {
            let mut methods = Vec::new();
            if available > software {
                methods.push(format!("硬件调光 {} 块", available - software));
            }
            methods.push(format!("软件调暗 {software} 块（最低 10%）"));
            if total > available {
                methods.push(format!("不可调 {} 块", total - available));
            }
            Some(methods.join(" · "))
        } else if total > 1 && available < total {
            Some(format!("{total} 块屏幕中有 {available} 块支持亮度调节"))
        } else {
            self.devices(None).find_map(|d| d.error).map(str::to_owned)
        }
    }

    pub(super) fn show_scope(&self, target: Option<&str>) -> bool {
        self.worker.value.len() > 1 || target.is_some()
    }

    pub(super) fn scope_button(&mut self, c: &Card, target: Option<&str>) {
        let device = self.devices(target).next();
        let caption = match target {
            None => "全部屏幕",
            Some(_) => device.map_or("已断开", |d| d.label.as_str()),
        };
        let response = c
            .hit(34.0, 152.0, 90.0, 36.0, "brightness-scope")
            .on_hover_text(format!("选择要调节的屏幕 · {caption}"))
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                c.live,
                format!("选择屏幕 · {caption}"),
            )
        });
        if response.hovered() || response.has_focus() {
            c.fill(34.0, 152.0, 90.0, 36.0, 5.0, Color32::from_white_alpha(17));
        }
        let text = c.fit(caption, 10.0, W::Regular, 63.0);
        repaint_text(c, 42.0, 178.5, &text, 10.0, W::Regular, ACCENT);
        let x = 47.0 + c.text_w(&text, 10.0, W::Regular);
        c.path(
            &[(x, 177.0), (x + 3.2, 180.0), (x + 6.4, 177.0)],
            1.2,
            ACCENT,
        );
        if c.live && response.clicked() {
            self.picker = true;
        }
    }

    pub(super) fn draw_picker(&mut self, c: &Card, selection: &mut Option<String>) -> bool {
        let back = c
            .hit(34.0, 34.0, 124.0, 25.0, "brightness-back")
            .on_hover_text("返回系统控制");
        back.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, c.live, "返回系统控制")
        });
        c.path(
            &[(48.0, 41.5), (43.0, 46.5), (48.0, 51.5)],
            1.7,
            theme::WHITE,
        );
        repaint_text(c, 60.0, 46.5, "屏幕亮度", 15.0, W::Semibold, theme::WHITE);
        if c.live && (back.clicked() || c.ui.input(|i| i.key_pressed(egui::Key::Escape))) {
            self.picker = false;
            return false;
        }
        let rect = c.rect(35.0, 64.0, 348.0, 172.0);
        let mut ui = egui::Ui::new(
            c.ui.ctx().clone(),
            c.ui.id().with(("brightness-devices", c.live)),
            egui::UiBuilder::new()
                .max_rect(rect)
                .layer_id(c.painter.layer_id())
                .style(c.ui.style().clone())
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        ui.set_clip_rect(rect.intersect(c.painter.clip_rect()));
        if !c.live {
            ui.disable();
        }
        ui.spacing_mut().item_spacing.y = 3.0 * c.s;
        let mut picked = false;
        let changed = egui::ScrollArea::vertical()
            .id_salt("screens")
            .auto_shrink([false, false])
            .show(&mut ui, |ui| {
                let available = self
                    .worker
                    .value
                    .iter()
                    .filter(|d| d.value.is_some())
                    .count();
                let all = format!("{available} / {} 可调", self.worker.value.len());
                if scope_row(
                    c,
                    ui,
                    "全部屏幕",
                    &all,
                    selection.is_none(),
                    "同步调节所有支持亮度控制的屏幕",
                ) {
                    picked = true;
                    if selection.take().is_some() {
                        return true;
                    }
                }
                for device in &self.worker.value {
                    let value = device.value.map_or_else(
                        || "不可调".into(),
                        |v| {
                            if device.software {
                                format!("软件调暗 {v}%")
                            } else {
                                format!("硬件 {v}%")
                            }
                        },
                    );
                    if scope_row(
                        c,
                        ui,
                        &device.label,
                        &value,
                        selection.as_deref() == Some(device.selection_id()),
                        device.error.unwrap_or(if device.software {
                            "调整画面明暗，100% 恢复原画面"
                        } else {
                            &device.label
                        }),
                    ) {
                        let changed = selection.as_deref() != Some(device.selection_id());
                        *selection = Some(device.selection_id().to_owned());
                        picked = true;
                        return changed;
                    }
                }
                false
            })
            .inner;
        if picked {
            self.picker = false;
        }
        changed
    }
}

fn scope_row(
    c: &Card,
    ui: &mut egui::Ui,
    name: &str,
    status: &str,
    selected: bool,
    hint: &str,
) -> bool {
    let (rect, r) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 31.0 * c.s),
        egui::Sense::click(),
    );
    let r = r
        .on_hover_text(hint)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    r.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::RadioButton,
            c.live,
            selected,
            format!("{name} · {status}"),
        )
    });
    let mut row = c.clone();
    row.origin = rect.min;
    row.painter = c
        .painter
        .with_clip_rect(ui.clip_rect().intersect(c.painter.clip_rect()));
    let width = rect.width() / row.s;
    let alpha = if selected {
        33
    } else if r.hovered() || r.has_focus() {
        24
    } else {
        12
    };
    row.fill(0.0, 0.0, width, 31.0, 6.0, Color32::from_white_alpha(alpha));
    if selected {
        row.path(&[(8.0, 15.0), (11.0, 18.0), (17.0, 11.5)], 1.6, ACCENT);
    }
    let label = row.fit(name, 12.0, W::Semibold, width - 111.0);
    repaint_text(&row, 25.0, 15.5, &label, 12.0, W::Semibold, theme::WHITE);
    row.centered_text(
        width - 10.0,
        15.5,
        status,
        11.0,
        W::Regular,
        theme::GRAY,
        H::Right,
    );
    c.live && r.clicked()
}
