//! File shelf and local clipboard share only the top strip. The model is changed after the hovered row has been resolved.
use super::*;
use std::path::Path;
#[derive(Clone, Copy)]
enum ClipAction {
    Copy,
    Pin,
    Delete,
}
fn confirm_panel(
    c: &Card,
    right: f32,
    y: f32,
    id: &str,
    armed: bool,
    glass: bool,
    tip: &str,
) -> bool {
    let idle = crate::tr!("清空", "Clear");
    let ask = crate::tr!("确认", "Confirm");
    let width = [idle, ask]
        .map(|s| c.text_w(s, size::SMALL, W::Regular))
        .into_iter()
        .fold(0., f32::max)
        + 16.;
    let x = right - width;
    let (response, card) = if glass && !armed {
        paint::glass_capsule(c, x, y, width, 17., id, 0.14, 0.42)
    } else {
        let colors = if armed {
            (
                Color32::from_rgb(120, 28, 36),
                Color32::from_rgb(150, 34, 44),
            )
        } else {
            (theme::BTN, theme::BTN_HOVER)
        };
        capsule(c, x, y, width, 17., id, colors.0, colors.1)
    };
    card.text(
        x + width / 2.,
        y + 12.,
        if armed { ask } else { idle },
        size::SMALL,
        W::Regular,
        theme::WHITE,
        H::Center,
    );
    response.on_hover_text(tip).clicked()
}
fn empty_frame(c: &Card) {
    c.dashed(
        36.,
        48.,
        347.,
        96.,
        13.,
        1.,
        Color32::from_white_alpha(106),
        0.,
    );
}
fn empty_text(c: &Card, title: &str, caption: &str) {
    c.centered_text(
        165.,
        85.,
        &c.fit(title, 15., W::Semibold, 200.),
        15.,
        W::Semibold,
        theme::WHITE,
        H::Left,
    );
    c.centered_text(
        165.,
        107.,
        &c.fit(caption, 10., W::Regular, 206.),
        10.,
        W::Regular,
        theme::GRAY,
        H::Left,
    );
}
fn clear_placeholder(c: &Card) {
    c.fill(18., 10.5, 43., 17., 8.5, Color32::from_gray(28));
    c.centered_text(
        39.5,
        19.,
        crate::tr!("清空", "Clear"),
        10.,
        W::Regular,
        theme::GRAY,
        H::Center,
    );
}
fn image(c: &Card, texture: &egui::TextureHandle, center: (f32, f32), span: f32) {
    let px = texture.size_vec2();
    let bounds = Rect::from_center_size(
        c.pos(center.0, center.1),
        px * (span * c.s / px.x.max(px.y)),
    );
    crate::skin_paint::mark_colored(texture.id());
    c.painter.image(
        texture.id(),
        bounds,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
        Color32::WHITE,
    );
}
impl App {
    pub(crate) fn page_clipboard(&mut self, c: &Card, commands: &mut Vec<Cmd>) {
        c.centered_text(
            209.5,
            20.,
            crate::tr!("剪贴板", "Clipboard"),
            15.,
            W::Semibold,
            theme::WHITE,
            H::Center,
        );
        self.clipboard_panel(c, c, commands);
    }
    pub(crate) fn page_shelf(
        &mut self,
        c: &Card,
        header: &Card,
        _env: &Env,
        commands: &mut Vec<Cmd>,
    ) {
        let drag = self.drag_a;
        header.centered_text(
            209.5,
            20.,
            crate::tr!("中转站", "Shelf"),
            15.,
            W::Semibold,
            theme::WHITE,
            H::Center,
        );
        let add = if self.media.is_music() { 279. } else { 339. };
        let (pick, f) = capsule(
            header,
            add - 14.,
            8.,
            28.,
            22.,
            "shelf-add",
            Color32::from_gray(28),
            Color32::from_gray(55),
        );
        f.seg((add - 4.5, 19.), (add + 4.5, 19.), 1.55, theme::WHITE);
        f.seg((add, 14.5), (add, 23.5), 1.55, theme::WHITE);
        if pick
            .on_hover_text(crate::tr!("从电脑选择文件", "Choose files"))
            .clicked()
        {
            commands.push(Cmd::AddFiles);
        }
        let count = self.shelf.items.len();
        let face = c.faded(1. - 0.86 * drag);
        if count == 0 {
            let empty = face.faded(1. - drag);
            if drag < 1. {
                clear_placeholder(header);
                empty_frame(&empty);
                if c.hit(36., 48., 347., 96., "shelf-drop")
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    commands.push(Cmd::AddFiles);
                }
                paint::tray(
                    &empty,
                    116.,
                    95.,
                    30.,
                    0.,
                    Color32::from_gray(200),
                    Color32::from_gray(80),
                );
                empty_text(
                    &empty,
                    crate::tr!("把文件拖到这儿", "Drop files here"),
                    crate::tr!(
                        "只记位置，不复制文件 · 点一下打开",
                        "Stores file paths · Click to open"
                    ),
                );
            }
        } else {
            if count > 5 {
                c.text(209.5,158.,&crate::tr!("{first}–{last} / {count} · 滚轮查看","{first}–{last} / {count} · Scroll for more";first=self.shelf_first+1,last=(self.shelf_first+5).min(count)),10.5,W::Regular,theme::DIM,H::Center);
            }
            let armed = self.confirm_clear.is_some();
            let tip = if armed {
                crate::tr!(
                    "再点一次清空中转站（文件本身不动）",
                    "Click again to clear the shelf and keep the files"
                )
            } else {
                crate::tr!("清空中转站", "Clear the shelf")
            };
            if confirm_panel(
                &c.faded(1. - drag),
                62.,
                10.5,
                "shelf-clear",
                armed,
                self.glassy(),
                tip,
            ) {
                if armed {
                    let had_items = !self.shelf.items.is_empty();
                    self.shelf.clear();
                    if had_items && self.shelf.items.is_empty() {
                        self.feedback(crate::app::feedback::Action::Delete);
                    }
                    self.icons.clear();
                    self.shelf_born.clear();
                    self.shelf_x.clear();
                    self.shelf_first = 0;
                    self.confirm_clear = None;
                    self.say(crate::tr!(
                        "中转站已清空（文件本身没动）",
                        "Shelf cleared. Files kept."
                    ));
                } else {
                    self.confirm_clear = Some(self.t);
                }
            }
            empty_frame(&face);
            self.file_strip(&face.shifted(0., 27.), commands);
        }
        if drag > 0.002 {
            self.drag_overlay(&c.shifted(0., 18.).faded(drag));
        }
    }
    pub(crate) fn drag_overlay(&self, c: &Card) {
        let white = theme::WHITE;
        c.fill(42., 31., 335., 93., 12., Color32::from_black_alpha(110));
        if let Some(mouse) = self.cursor_local {
            c.clipped(42., 31., 335., 93.).glow(
                mouse.x.clamp(62., 357.),
                mouse.y.clamp(41., 114.),
                90.,
                Color32::from_rgba_unmultiplied(120, 170, 255, 34),
            );
        }
        c.dashed(
            42.,
            31.,
            335.,
            93.,
            12.,
            1.4,
            Color32::from_white_alpha(230),
            self.t as f32 * 14.,
        );
        paint::tray(
            c,
            209.5,
            64.,
            30.,
            1.5 * (1. + (5. * self.t).sin() as f32),
            white,
            Color32::from_gray(90),
        );
        c.text(
            209.5,
            98.,
            crate::tr!("松手放进中转站", "Release to add to the shelf"),
            12.,
            W::Semibold,
            white,
            H::Center,
        );
    }
    pub(crate) fn system_file_icon(
        &mut self,
        c: &Card,
        path: &Path,
        x: f32,
        y: f32,
        size: f32,
    ) -> bool {
        if let Some(texture) = self.icons.get(c.ui.ctx(), path).and_then(|item| item.image) {
            image(c, &texture, (x, y), size);
            true
        } else {
            false
        }
    }
    fn file_strip(&mut self, base: &Card, commands: &mut Vec<Cmd>) {
        let c = base.clipped(36., 28., 347., 100.);
        let paths = &self.shelf.items;
        self.icons.retain(paths);
        self.shelf_x.retain(|path, _| paths.contains(path));
        let first_center =
            209.5 - 68. * (self.shelf_scroll.pos + (paths.len().min(5) as f32 - 1.) / 2.);
        let mut remove = None;
        let mut missing = false;
        for (slot, path) in paths.iter().enumerate() {
            let target = first_center + 68. * slot as f32;
            let born = self.shelf_born.get(path);
            // Existing entries are updated by reference; allocate another path only on first sight.
            if !self.shelf_x.contains_key(path) {
                self.shelf_x.insert(
                    path.clone(),
                    Spring::new(
                        if born.is_some() {
                            target + 61.2
                        } else {
                            target
                        },
                        230.,
                        0.9,
                    ),
                );
            }
            let spring = self.shelf_x.get_mut(path).unwrap();
            spring.target = target;
            spring.step(self.dt);
            let x = spring.pos;
            if !(0. ..=420.).contains(&x) {
                continue;
            }
            let enter = born.map_or(1., |at| smoothstep(0., 0.35, (self.t - at) as f32));
            let opacity = enter * smoothstep(26., 60., x) * smoothstep(392., 358., x);
            if opacity <= 0.01 {
                continue;
            }
            let hit = c.hit_drag(x - 29., 30., 44., 78., ("shelf", path));
            let hints = self.shelf_menu_rect.is_none()
                && !hit.context_menu_opened()
                && !hit.secondary_clicked();
            if hints && hit.hovered() {
                hit.clone().on_hover_text(path.display().to_string());
            }
            let (hover, press) = c.hover_t(&hit);
            let tile = c.faded(opacity).scaled(x, 66., 1. - 0.04 * press);
            if hover > 0.01 {
                tile.fill(
                    x - 31.,
                    30.,
                    62.,
                    78.,
                    10.,
                    Color32::from_white_alpha((16. * hover) as u8),
                );
            }
            let y = 52. - 2. * hover + 8. * (1. - enter);
            let preview = self.icons.get(base.ui.ctx(), path);
            if let Some(texture) = preview.as_ref().and_then(|p| p.image.as_ref()) {
                image(&tile, texture, (x, y), 36.);
            } else {
                paint::file_glyph(&tile, paint::file_kind(path), x, y, 36.);
            }
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            tile.text(
                x,
                86.,
                &tile.fit(&name, size::SMALL, W::Semibold, 60.),
                size::SMALL,
                W::Semibold,
                theme::WHITE,
                H::Center,
            );
            if let Some(info) = preview {
                tile.text(
                    x,
                    99.,
                    &info.metadata,
                    size::TINY,
                    W::Regular,
                    theme::GRAY,
                    H::Center,
                );
            }
            if hit.drag_started() && path.exists() {
                commands.push(Cmd::DragFile(path.clone()));
            }
            let cross = c.hit(x + 15., 30., 17., 18., ("shelf-remove", path));
            let mark = c.faded(opacity);
            mark.circle(x + 23.5, 39., 7.5, Color32::from_rgb(55, 40, 46));
            paint::close(&mark, x + 23.5, 39., 2.4, theme::WHITE);
            let mut deleting = c.capsule_activated(&cross);
            if hints {
                cross.on_hover_text(crate::tr!(
                    "从中转站移除，保留原文件",
                    "Remove from the shelf and keep the original file"
                ));
            }
            let labels = [
                crate::tr!("打开", "Open"),
                crate::tr!("在文件夹中显示", "Show in folder"),
                crate::tr!("复制完整路径", "Copy full path"),
                crate::tr!("从中转站移除", "Remove from shelf"),
            ];
            hit.context_menu(|ui| {
                for (idx, label) in labels.into_iter().enumerate() {
                    if ui.button(label).clicked() {
                        match idx {
                            0 if path.exists() => commands.push(Cmd::Open(path.clone())),
                            1 => commands.push(Cmd::Reveal(path.clone())),
                            2 => commands.push(Cmd::Copy(path.display().to_string())),
                            3 => deleting = true,
                            _ => {}
                        }
                        ui.close_menu();
                    }
                }
                self.shelf_menu_rect =
                    Some(egui::Frame::menu(ui.style()).widget_rect(ui.min_rect()));
            });
            if deleting {
                remove = Some(path.clone());
            } else if hit.clicked() {
                if path.exists() {
                    commands.push(Cmd::Open(path.clone()));
                } else {
                    missing = true;
                }
            }
        }
        if let Some(path) = remove {
            let count = self.shelf.items.len();
            self.shelf.remove(&path);
            if self.shelf.items.len() < count {
                self.feedback(crate::app::feedback::Action::Delete);
            }
            self.icons.remove(&path);
            self.shelf_x.remove(&path);
            self.shelf_born.remove(&path);
            self.shelf_first = self
                .shelf_first
                .min(self.shelf.items.len().saturating_sub(5));
        }
        if missing {
            self.say(crate::tr!(
                "文件已移动或删除，可从中转站移除",
                "File moved or deleted. You can remove it from the shelf."
            ));
        }
    }
    fn clipboard_panel(&mut self, c: &Card, header: &Card, _commands: &mut Vec<Cmd>) {
        if !self.settings.clipboard_history {
            clear_placeholder(header);
            empty_frame(c);
            let shifted = c.shifted(0., 13.);
            let c = &shifted;
            c.text(
                209.5,
                66.,
                crate::tr!("剪贴板记录已关闭", "Clipboard history is off"),
                12.,
                W::Semibold,
                theme::WHITE,
                H::Center,
            );
            c.text(
                209.5,
                82.,
                crate::tr!(
                    "开启后，最近复制的文字会出现在这里",
                    "Turn it on to see recently copied text"
                ),
                size::TINY,
                W::Regular,
                theme::GRAY,
                H::Center,
            );
            let (button, face) = capsule(
                c,
                179.5,
                92.,
                60.,
                20.,
                "clip-enable",
                theme::BTN,
                theme::BTN_HOVER,
            );
            face.centered_text(
                209.5,
                102.,
                crate::tr!("开启", "Turn on"),
                size::SMALL,
                W::Semibold,
                theme::WHITE,
                H::Center,
            );
            if button.clicked() {
                self.settings.clipboard_history = true;
                self.clipboard.set_enabled(true);
                self.settings.save();
            }
            return;
        }
        let shared = self.clipboard.clone();
        let history = shared.lock();
        let count = history.items.len();
        let recent = history.items.iter().any(|entry| !entry.pinned);
        self.clip_first = self.clip_first.min(count.saturating_sub(CLIP_ROWS));
        if count == 0 {
            drop(history);
            clear_placeholder(header);
            empty_frame(c);
            paint::clipboard_glyph(
                c,
                112.,
                95.,
                29.,
                Color32::from_gray(200),
                Color32::from_gray(80),
            );
            empty_text(
                c,
                crate::tr!("复制的文字会出现在这里", "Copied text appears here"),
                crate::tr!(
                    "记录保存在本机，重新打开仍可查看",
                    "History is saved on this device"
                ),
            );
            return;
        }
        let mut clearing = false;
        if recent {
            let armed = self.clip_confirm_clear.is_some_and(|at| self.t - at < 3.);
            if !armed {
                self.clip_confirm_clear = None;
            }
            let hint = if armed {
                crate::tr!(
                    "再点一次清空未固定的记录",
                    "Click again to clear unpinned items"
                )
            } else {
                crate::tr!("清空未固定的记录", "Clear unpinned items")
            };
            if confirm_panel(header, 62., 10.5, "clip-clear", armed, self.glassy(), hint) {
                if armed {
                    clearing = true;
                } else {
                    self.clip_confirm_clear = Some(self.t);
                }
            }
        }
        if !recent {
            clear_placeholder(header);
        }
        let shift = c.scroll_lead("clipboard", self.clip_first, 12.);
        let last = (self.clip_first + CLIP_ROWS).min(count);
        c.centered_text(
            327.,
            20.,
            &format!("{}–{last} / {count}", self.clip_first + 1),
            10.,
            W::Semibold,
            theme::GRAY,
            H::Center,
        );
        if count > CLIP_ROWS {
            let thumb = (116. * CLIP_ROWS as f32 / count as f32).max(12.);
            let travel = (116. - thumb) * self.clip_first as f32 / (count - CLIP_ROWS) as f32;
            c.fill(379., 41., 2.5, 116., 1.25, Color32::from_white_alpha(14));
            c.fill(
                379.,
                41. + travel,
                2.5,
                thumb,
                1.25,
                Color32::from_white_alpha(70),
            );
        }
        let mut chosen = None;
        for (row, entry) in history
            .items
            .iter()
            .skip(self.clip_first)
            .take(CLIP_ROWS)
            .enumerate()
        {
            let index = self.clip_first + row;
            if let Some(action) = clip_row(c, index, 54. + 30. * row as f32 + shift, entry) {
                chosen = Some((action, entry.text.clone()));
            }
        }
        drop(history);
        if clearing {
            let mut history = shared.lock();
            let count = history.items.len();
            history.clear_recent();
            if history.items.len() < count {
                self.feedback(crate::app::feedback::Action::Delete);
            }
            drop(history);
            self.clip_first = 0;
            self.clip_confirm_clear = None;
            self.say(crate::tr!(
                "剪贴板记录已清空（固定的保留）",
                "Clipboard history cleared. Pinned items kept."
            ));
            return;
        }
        if let Some((action, text)) = chosen {
            match action {
                ClipAction::Copy => {
                    #[cfg(windows)]
                    let copied = crate::clipboard::copy_history(&text);
                    #[cfg(windows)]
                    if copied {
                        self.feedback(crate::app::feedback::Action::Copy);
                    }
                    #[cfg(windows)]
                    self.say(if copied {
                        crate::tr!("已复制", "Copied")
                    } else {
                        crate::tr!("复制失败，请重试", "Couldn't copy. Try again.")
                    });
                    #[cfg(not(windows))]
                    _commands.push(Cmd::Copy(text));
                }
                other => {
                    let mut history = shared.lock();
                    if let Some(i) = history.items.iter().position(|entry| entry.text == text) {
                        match other {
                            ClipAction::Pin => {
                                if !history.toggle_pin(i) {
                                    self.say(crate::tr!("最多固定 {max} 条","Up to {max} pinned items";max=crate::clipboard::MAX_PINNED));
                                }
                            }
                            ClipAction::Delete => {
                                history.remove(i);
                                self.feedback(crate::app::feedback::Action::Delete);
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }
}
fn clip_row(c: &Card, index: usize, y: f32, item: &crate::clipboard::Clip) -> Option<ClipAction> {
    let row = c
        .hit(
            41.,
            y - 13.,
            279.,
            26.,
            ("clip", index, item.text.len(), item.at.as_str()),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let hover = c.hover_t(&row).0;
    let text = item.text.trim_start();
    let (glyph, accent) = if text.starts_with("https://") || text.starts_with("http://") {
        ("↗", theme::CYAN)
    } else if text.contains('\n') {
        ("≡", Color32::from_rgb(176, 148, 255))
    } else if text.len() <= 32 && text.chars().all(|v| v.is_ascii_digit()) {
        ("#", Color32::from_rgb(251, 192, 101))
    } else {
        ("T", Color32::from_rgb(118, 193, 255))
    };
    let tone = if item.pinned { theme::CYAN } else { accent };
    c.fill(
        40.,
        y - 13.,
        333.,
        26.,
        9.,
        paint::alpha(tone, if item.pinned { 0.12 } else { 0.04 } + hover * 0.09),
    );
    c.fill(45., y - 9., 20., 18., 6., paint::alpha(tone, 0.17));
    c.centered_text(55., y, glyph, 11., W::Bold, tone, H::Center);
    // Only the beginning can fit inside a 210-point row. Keep a very long saved clip out of the text atlas.
    let snippet = item
        .text
        .split_whitespace()
        .flat_map(|w| std::iter::once(' ').chain(w.chars()))
        .skip(1)
        .take(256)
        .collect::<String>();
    c.text(
        73.,
        y + 3.8,
        &c.fit(&snippet, size::BODY, W::Regular, 201.),
        size::BODY,
        W::Regular,
        Color32::from_gray(235),
        H::Left,
    );
    c.text(
        312.,
        y + 3.5,
        &item.at,
        size::TINY,
        W::Regular,
        theme::DIM,
        H::Right,
    );
    if row.hovered() {
        let end = item.text.char_indices().nth(400).map(|(i, _)| i);
        let tip = &item.text[..end.unwrap_or(item.text.len())];
        row.clone().on_hover_text(crate::tr!("{tip}{tail}\n点击复制","{tip}{tail}\nClick to copy";tail=if end.is_some(){"…"}else{""}));
    }
    let pin = c
        .hit(323., y - 9., 18., 18., ("clip-pin", index))
        .on_hover_text(if item.pinned {
            crate::tr!("取消固定", "Unpin")
        } else {
            crate::tr!("固定（清空时保留）", "Pin to keep when clearing history")
        });
    paint::pin(
        c,
        332.,
        y,
        9.,
        if item.pinned || pin.hovered() {
            theme::BLUE
        } else {
            theme::GRAY
        },
    );
    let remove = c
        .hit(345., y - 9., 17., 18., ("clip-delete", index))
        .on_hover_text(crate::tr!("删除这条记录", "Delete item"));
    paint::close(c, 353.5, y, 2.4, theme::GRAY);
    if remove.clicked() {
        Some(ClipAction::Delete)
    } else if pin.clicked() {
        Some(ClipAction::Pin)
    } else if row.clicked() {
        Some(ClipAction::Copy)
    } else {
        None
    }
}
