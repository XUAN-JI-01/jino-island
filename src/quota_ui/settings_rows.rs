use super::*;
use crate::settings_theme::Brush;

#[derive(Clone)]
struct SourceDrag(usize);

#[derive(Clone, Copy)]
enum RowAction {
    Official(&'static str),
    Authorize,
}

struct RowText<'a> {
    name: &'a str,
    alias: &'a str,
    summary: String,
    status_ink: Color32,
    error_hint: Option<&'a str>,
    pinned: bool,
    action: Option<RowAction>,
}

pub(super) fn official_action() -> &'static str {
    crate::tr!("前往官方查看", "View on official site")
}

impl App {
    pub(super) fn add_official_quota_source(&mut self) {
        let provider = self.quota.provider;
        let alias = self.quota.alias.trim();
        let name = if alias.is_empty() {
            provider.display_name()
        } else {
            alias
        };
        if let Some(existing) = self.quota.config.accounts.iter().find(|a| {
            a.provider == provider && a.official_usage_page().is_some() && a.alias == name
        }) {
            self.quota.detail_account = Some(existing.id.clone());
            return;
        }
        let id = format!(
            "official:{}:{}",
            provider.name(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let account = Account {
            id: id.clone(),
            provider,
            alias: if alias.is_empty() {
                provider.display_name()
            } else {
                alias
            }
            .to_owned(),
            source: Default::default(),
            slot: None,
            enabled: true,
            pinned: false,
        };
        self.quota.config.accounts.push(account);
        if self.quota.config.selected.is_empty() {
            self.quota.config.selected = id.clone();
        }
        self.quota.detail_account = Some(id);
    }

    pub(super) fn quota_source_rows(
        &mut self,
        ui: &mut egui::Ui,
    ) -> (Option<String>, Option<String>, bool) {
        let include_default=!self.settings.dabai.jimeng_hidden;
        let sources = self.quota.config.sources(SourceList::All, include_default);
        let count = sources.len();
        let mut remove = None;
        let mut connect = None;
        let mut switch_wallet = None;
        let mut reorder = None;
        let mut official = None;
        let mut changed = false;
        if let Some(drag) = egui::DragAndDrop::payload::<SourceDrag>(ui.ctx()) {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                egui::DragAndDrop::clear_payload(ui.ctx());
            } else if drag.0 < count {
                crate::dabai_settings::scroll_dragged_rows(
                    ui,
                    ui.input(|i| i.pointer.interact_pos()),
                );
            }
        }
        for (position, source) in sources.into_iter().enumerate() {
            let key = match source {
                QuotaSource::Jimeng => "@jimeng".to_owned(),
                QuotaSource::Account(i) => self.quota.config.accounts[i].id.clone(),
            };
            let open_id = egui::Id::new(("quota-account-open", &key));
            let jump = self.quota.detail_account.as_deref() == Some(key.as_str());
            let mut open = jump || ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
            let was_open = open;
            let frame = egui::Frame::new()
                .fill(Brush::Card.get(ui.ctx()))
                .stroke(egui::Stroke::new(1.0, Brush::CardBorder.get(ui.ctx())))
                .corner_radius(4)
                .inner_margin(egui::Margin::symmetric(16, 10));
            let row = frame
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.push_id(&key, |ui| {
                        ui.horizontal(|ui| {
                            let row_text = self.quota_row_text(ui, source);
                            let hint = crate::tr!(
                                "拖动排序，或按 Alt+↑ / Alt+↓",
                                "Drag to reorder, or press Alt+↑ / Alt+↓"
                            );
                            let grip = crate::dabai_settings::reorder_grip_with_id(
                                ui,
                                egui::Id::new(("quota-source-grip", &key)),
                                hint,
                            );
                            grip.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Other,
                                    true,
                                    format!("{} · {hint}", row_text.name),
                                )
                            });
                            grip.dnd_set_drag_payload(SourceDrag(position));
                            if let Some(to) = crate::dabai_settings::reorder_keyboard_destination(
                                ui, &grip, position, count, None,
                            ) {
                                reorder = Some((position, to));
                            }
                            let (icon_rect, _) = ui
                                .allocate_exact_size(egui::vec2(26.0, 28.0), egui::Sense::hover());
                            self.quota_settings_mark(ui, source, icon_rect);
                            let action = row_text.action;
                            if draw_row_text(ui, row_text, &mut open) {
                                match action {
                                    Some(RowAction::Official(url)) => official = Some(url),
                                    Some(RowAction::Authorize) => connect = Some(key.clone()),
                                    None => {}
                                }
                            }
                        });
                        if open {
                            ui.separator();
                            match source {
                                QuotaSource::Jimeng => self.jimeng_details(ui),
                                QuotaSource::Account(index) => {
                                    let mut account = self.quota.config.accounts[index].clone();
                                    let old_color =
                                        self.quota.config.colors.get(&account.id).copied();
                                    let old_icon = self.quota.config.relay_icon(&account);
                                    self.quota_account_details(
                                        ui,
                                        &mut account,
                                        &mut remove,
                                        &mut connect,
                                        &mut switch_wallet,
                                    );
                                    changed |= old_color
                                        != self.quota.config.colors.get(&account.id).copied()
                                        || old_icon != self.quota.config.relay_icon(&account);
                                    if account != self.quota.config.accounts[index] {
                                        self.quota.config.accounts[index] = account;
                                        changed = true;
                                    }
                                }
                            }
                        }
                    });
                })
                .response;
            ui.data_mut(|d| d.insert_temp(open_id, open));
            if jump {
                row.scroll_to_me(Some(egui::Align::Min));
                self.quota.detail_account = None;
            }
            if let Some(drag) = row.dnd_hover_payload::<SourceDrag>() {
                if drag.0 != position {
                    let y = if drag.0 < position {
                        row.rect.bottom()
                    } else {
                        row.rect.top()
                    };
                    ui.painter().hline(
                        row.rect.x_range(),
                        y,
                        egui::Stroke::new(2.0, crate::settings_theme::accent(ui.ctx())),
                    );
                }
            }
            if let Some(drag) = row.dnd_release_payload::<SourceDrag>() {
                reorder = Some((drag.0, position));
            }
            ui.add_space(6.0);
        }
        if let Some((from, to)) = reorder {
            let real=|i:usize|if !include_default && i>=self.quota.config.jimeng_position.unwrap_or(0){i+1}else{i};
            if self.quota.config.reorder_sources(real(from), real(to)) {
                changed = true;
                ui.ctx().request_repaint();
            }
        }
        if let Some(url) = official {
            self.pending.push(Cmd::OpenUrl(url.into()));
        }
        if let Some((id, display)) = switch_wallet {
            self.set_workbuddy_source(Some(&id), display, "");
        }
        (remove, connect, changed)
    }

    fn quota_row_text(&self, ui: &egui::Ui, source: QuotaSource) -> RowText<'_> {
        let weak = ui.visuals().weak_text_color();
        let normal = ui.visuals().text_color();
        let paused = crate::tr!("已暂停", "Paused");
        let waiting = crate::tr!("等待更新", "Waiting to update");
        let QuotaSource::Account(i) = source else {
            let state = &self.dabai.jimeng;
            let (summary, ink) = if !self.settings.dabai.jimeng_enabled {
                (paused.to_owned(), weak)
            } else if let Some(balance) = state.balance {
                (
                    crate::tr!("积分 {}", "Credits {}"; crate::jimeng::amount(balance)),
                    normal,
                )
            } else {
                (waiting.to_owned(), weak)
            };
            return RowText {
                name: crate::tr!("即梦", "Jimeng"),
                alias: "",
                summary,
                status_ink: ink,
                error_hint: None,
                pinned: self.settings.dabai.jimeng_pinned,
                action: None,
            };
        };
        let account = &self.quota.config.accounts[i];
        let result = self.quota.rows.get(&account.id);
        let official_url = account.official_usage_page();
        let login = if account.provider == Provider::WorkBuddy && account.enabled {
            self.quota.workbuddy_login_action(account)
        } else {
            None
        };
        let error = self.quota.stale.get(&account.id)
            .or_else(|| result.and_then(|r| r.as_ref().err()));
        let warning = crate::settings_theme::color(
            ui.ctx(),
            Color32::from_rgb(231, 175, 108),
            Color32::from_rgb(145, 82, 17),
        );
        let (summary, ink) = if official_url.is_some() {
            (
                official_action().to_owned(),
                crate::settings_theme::accent(ui.ctx()),
            )
        } else if account.provider == Provider::ZCode {
            (
                crate::tr!("需要重新连接", "Reconnect required").into(),
                warning,
            )
        } else if !account.enabled {
            (paused.to_owned(), weak)
        } else if let Some(action) = login {
            (action.into(), warning)
        } else if let Some(snapshot) = result.and_then(|r| r.as_ref().ok())
            .filter(|s| quota::workbuddy::uses_display(account) && from_wallet_image(s)) {
            (format!("{} · {}", crate::tr!("截图读数", "From image"), quota_summary(snapshot)), weak)
        } else if error.is_some() {
            let label = match result {
                Some(Ok(last)) => format!("{} · {}", crate::tr!("上次", "Last"), quota_summary(last)),
                _ if quota::workbuddy::uses_display(account) => crate::tr!("打开积分钱包", "Open the wallet").to_owned(),
                _ if account.provider == Provider::WorkBuddy => crate::tr!("已授权 · 待刷新", "Authorized · Retry").to_owned(),
                _ => crate::tr!("查询失败", "Check failed").to_owned(),
            };
            (label, warning)
        } else if let Some(Ok(snapshot)) = result {
            (quota_summary(snapshot), normal)
        } else if self.quota.busy.contains(&account.id) {
            (crate::tr!("正在查询…", "Checking…").into(), weak)
        } else {
            (waiting.to_owned(), weak)
        };
        RowText {
            name: if account.provider.relay() {
                crate::tr!("中转站", "API relay")
            } else {
                account.provider.display_name()
            },
            alias: &account.alias,
            summary,
            status_ink: ink,
            error_hint: error.map(String::as_str),
            pinned: account.pinned,
            action: official_url.map(RowAction::Official).or(login.map(|_| RowAction::Authorize)),
        }
    }

    fn quota_settings_mark(&self, ui: &egui::Ui, source: QuotaSource, rect: egui::Rect) {
        let QuotaSource::Account(index) = source else {
            if let Some(texture) = jimeng_texture(ui.ctx()) {
                ui.painter().image(
                    texture.id(),
                    egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(24.0)),
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            return;
        };
        let card = Card::new(ui, rect.min, ui.clip_rect());
        let account = &self.quota.config.accounts[index];
        let relay = self.quota.config.relay_icon(account);
        if relay != RelayIcon::Key {
            account_logo(&card, account.provider, relay, 13.0, 14.0, 24.0);
        } else if account.provider == Provider::DeepSeek {
            let skin = if ui.visuals().dark_mode {
                crate::model::Skin::Classic
            } else {
                crate::model::Skin::GlassLight
            };
            deepseek_badge(&card, skin, 13.0, 14.0, 24.0);
        } else if matches!(account.provider, Provider::ZCode | Provider::Kiro) {
            logo(&card, account.provider, 13.0, 14.0, 24.0);
        } else {
            card.circle(
                13.0,
                14.0,
                12.0,
                crate::paint::mix(
                    accent_colors(&self.quota.config, account)[0],
                    Color32::BLACK,
                    0.75,
                ),
            );
            logo(&card, account.provider, 13.0, 14.0, 19.0);
        }
    }
}

fn draw_row_text(ui: &mut egui::Ui, row: RowText<'_>, open: &mut bool) -> bool {
    let mut visit = false;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let details = if *open {
            crate::tr!("收起", "Collapse")
        } else {
            crate::tr!("详情", "Details")
        };
        let font = egui::TextStyle::Button.resolve(ui.style());
        let collapse_width = ui
            .painter()
            .layout_no_wrap(
                crate::tr!("收起", "Collapse").into(),
                font,
                ui.visuals().text_color(),
            )
            .size()
            .x;
        let button_width = (collapse_width + 2.0 * ui.spacing().button_padding.x).max(52.0);
        if ui
            .add_sized([button_width, 28.0], egui::Button::new(details))
            .clicked()
        {
            *open = !*open;
        }
        let room = ui.available_width();
        let wide = room >= 195.0;
        if wide {
            let (cell, response) =
                ui.allocate_exact_size(egui::vec2(38.0, 28.0), egui::Sense::hover());
            if row.pinned {
                let label = crate::tr!("常驻", "Pinned");
                ui.painter().text(
                    cell.right_center(),
                    egui::Align2::RIGHT_CENTER,
                    label,
                    egui::FontId::proportional(11.5),
                    ui.visuals().weak_text_color(),
                );
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label)
                });
            }
        }
        let available = (ui.available_width() - 8.0).max(0.0);
        let measured = ui
            .painter()
            .layout_no_wrap(
                row.summary.clone(),
                egui::FontId::proportional(12.0),
                row.status_ink,
            )
            .size()
            .x
            .ceil();
        let summary_width = measured
            .max(available * 0.45)
            .min((available - 54.0).clamp(0.0, 160.0));
        ui.allocate_ui_with_layout(egui::vec2(summary_width, 28.0), *ui.layout(), |ui| {
            let label = egui::Label::new(
                egui::RichText::new(&row.summary)
                    .size(12.0)
                    .color(row.status_ink),
            )
            .truncate();
            if row.action.is_some() {
                let action = ui
                    .add(label.sense(egui::Sense::click()))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(&row.summary);
                action.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Link,
                        true,
                        format!("{} · {}", row.name, row.summary),
                    )
                });
                visit = action.clicked();
            } else {
                ui.add(label).on_hover_text(row.error_hint.unwrap_or(&row.summary));
            }
        });
        let title =
            if row.alias.trim().is_empty() || row.alias.trim().eq_ignore_ascii_case(row.name) {
                row.name.to_owned()
            } else {
                format!("{} · {}", row.name, row.alias)
            };
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 28.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.add(egui::Label::new(egui::RichText::new(&title).strong()).truncate())
                    .on_hover_text(title);
            },
        );
    });
    visit
}
