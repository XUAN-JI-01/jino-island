use super::*;
use crate::quota::QuotaSource;

pub(super) struct Samples {
    clock: String,
    day: Option<ResidentDay>,
    live_quotas: Vec<QuotaSource>,
    devices: [Option<usize>; 2],
}

pub(super) struct PreviewItem {
    pub key: ResidentItem,
    pub name: String,
    pub left: f32,
    pub width: f32,
    pub active: bool,
    quota: Option<QuotaSource>,
    device: Option<usize>,
}

impl Samples {
    pub fn read(app: &App) -> Self {
        let now = chrono::Local::now();
        Self {
            clock: app.settings.clock_text(&now.format("%H:%M:%S").to_string()),
            day: ResidentDay::new(app.settings.resident_date, now.date_naive()),
            live_quotas: app.quota_bar_sources(),
            devices: app.wireless_slots(),
        }
    }

    pub fn items(
        &self,
        app: &App,
        ctx: &egui::Context,
        order: &[ResidentItem],
    ) -> (Vec<PreviewItem>, f32) {
        let mut items = Vec::with_capacity(order.len());
        let mut left = 16.;
        let side_rows = app.side().then(|| app.side_items());
        let performance = app.settings.performance_bar.width(
            app.settings.performance_visible_metrics(),
            &app.settings.performance_metric_order,
        );
        for key in order {
            let mut quota = None;
            let mut device = None;
            let (name, width, active) = match key {
                ResidentItem::Account(id) => {
                    let Some(i) = app.quota.config.accounts.iter().position(|a| &a.id == id) else {
                        continue;
                    };
                    let a = &app.quota.config.accounts[i];
                    let name = if a.alias.is_empty() || a.alias == a.provider.display_name() {
                        a.provider.display_name().to_owned()
                    } else {
                        format!("{} · {}", a.provider.display_name(), a.alias)
                    };
                    let source = QuotaSource::Account(i);
                    quota = Some(source);
                    (
                        name,
                        app.resident_quota_width(ctx, source),
                        self.live_quotas.contains(&source),
                    )
                }
                ResidentItem::Jimeng => {
                    let source = QuotaSource::Jimeng;
                    quota = Some(source);
                    (
                        crate::tr!("即梦积分", "Jimeng points").into(),
                        app.resident_quota_width(ctx, source),
                        self.live_quotas.contains(&source),
                    )
                }
                ResidentItem::Wireless(id) => {
                    device = app.wireless_devices.iter().position(|d| &d.id == id);
                    match device {
                        Some(i) => {
                            let d = &app.wireless_devices[i];
                            (
                                d.name.clone(),
                                app.wireless_slot_width(ctx, d),
                                self.devices.contains(&Some(i)),
                            )
                        }
                        None => (
                            format!("{} · {id}", crate::tr!("无线设备", "Wireless device")),
                            24.,
                            false,
                        ),
                    }
                }
                ResidentItem::Builtin(slot) => {
                    let (name, width, active): (&str, f32, bool) = match *slot {
                        CLOCK => (
                            match (&self.day, app.settings.show_clock) {
                                (Some(_), true) => crate::tr!("时间和日期", "Time and date"),
                                (Some(_), false) => crate::tr!("日期", "Date"),
                                _ => crate::tr!("时间", "Time"),
                            },
                            self.day.as_ref().map_or_else(
                                || paint::resident_clock_width(ctx, &self.clock),
                                |d| {
                                    d.group_width(
                                        ctx,
                                        app.settings.show_clock.then_some(&self.clock),
                                    )
                                },
                            ),
                            app.settings.show_clock || self.day.is_some(),
                        ),
                        PET => (crate::tr!("Jino", "Dabai"), 34., app.settings.pet),
                        BATTERY => (
                            crate::tr!("电脑电量", "Computer battery"),
                            20.,
                            app.settings.show_battery && app.resident_power.0.is_some(),
                        ),
                        WEATHER => (
                            crate::tr!("天气", "Weather"),
                            WEATHER_WIDTH + app.weather_pill_extra(ctx).unwrap_or(0.),
                            app.weather_pill().is_some(),
                        ),
                        MUSIC => (
                            crate::tr!("音乐和歌词", "Music and lyrics"),
                            14.,
                            app.media.is_music(),
                        ),
                        FOCUS => (
                            crate::tr!("专注", "Focus"),
                            crate::focus_bar::WIDTH,
                            app.pomo.running,
                        ),
                        BELL => (
                            crate::tr!("通知铃", "Notification bell"),
                            20.,
                            app.notification_bell().is_some(),
                        ),
                        PAYROLL => (
                            crate::tr!("实时工资", "Live pay"),
                            app.payroll_pin_width(ctx),
                            app.payroll_pinned(),
                        ),
                        AGENT_TITLE => (
                            crate::tr!("AI 会话标题", "AI session title"),
                            ctx.fonts(|f| {
                                f.layout_no_wrap(
                                    app.resident_session_title()
                                        .unwrap_or(crate::tr!("AI 会话", "AI session"))
                                        .into(),
                                    theme::font(11., W::Semibold),
                                    theme::WHITE,
                                )
                                .size()
                                .x
                                .min(112.)
                            }) + 22.,
                            app.resident_session_title().is_some(),
                        ),
                        PERFORMANCE => (
                            crate::tr!("系统性能", "System performance"),
                            if app.performance_on_bar() {
                                performance.max(20.)
                            } else {
                                20.
                            },
                            app.performance_on_bar(),
                        ),
                        BLUETOOTH => (crate::tr!("无线设备电量", "Wireless battery"), 24., false),
                        _ => continue,
                    };
                    (name.into(), width, active)
                }
                ResidentItem::Plugin(_) => continue,
            };
            let active = active
                && (app.t <= 0.
                    || if let Some(rows) = &side_rows {
                        rows.iter()
                            .any(|row| app.side_resident_key(*row) == key.as_key())
                    } else {
                        let slot = match key {
                            ResidentItem::Builtin(s) => Some(*s),
                            ResidentItem::Account(_) | ResidentItem::Jimeng => self
                                .live_quotas
                                .iter()
                                .position(|s| Some(*s) == quota)
                                .map(quota_slot),
                            ResidentItem::Wireless(_) => device
                                .and_then(|i| self.devices.iter().position(|d| *d == Some(i)))
                                .map(|i| if i == 0 { BLUETOOTH } else { SECOND_WIRELESS }),
                            ResidentItem::Plugin(_) => None,
                        };
                        slot.is_some_and(|s| {
                            app.resident.target.x.get(s).is_some_and(Option::is_some)
                        })
                    });
            items.push(PreviewItem {
                key: key.clone(),
                name,
                left,
                width,
                active,
                quota,
                device,
            });
            left += width + GROUP_GAP;
        }
        (items, left + 16. - GROUP_GAP)
    }

    pub fn draw(&self, app: &mut App, c: &Card, item: &PreviewItem) {
        let y = paint::RESIDENT_CENTER_Y;
        let x = item.left + item.width / 2.;
        if let Some(source) = item.quota {
            app.draw_resident_quota_item(c, source, x, item.width);
            return;
        }
        if let Some(i) = item.device {
            app.draw_resident_device(c, x, item.width, i);
            return;
        }
        if matches!(
            item.key,
            ResidentItem::Wireless(_) | ResidentItem::Builtin(BLUETOOTH)
        ) {
            c.ring_centered(
                x,
                y,
                (paint::RESIDENT_RING_SIZE - paint::RESIDENT_RING_STROKE) / 2.,
                paint::RESIDENT_RING_STROKE,
                theme::GRAY,
            );
            paint::page_shortcut_icon(c, crate::app::BLUETOOTH_PAGE, x, y, theme::WHITE);
            return;
        }
        let ResidentItem::Builtin(slot) = item.key else {
            return;
        };
        match slot {
            CLOCK => {
                if let Some(day) = &self.day {
                    day.draw_group(c, x, app.settings.show_clock.then_some(&self.clock));
                } else {
                    paint::resident_clock(c, item.left, y, &self.clock);
                }
            }
            BATTERY => paint::battery(c, x, y, app.resident_power.0, app.resident_power.1, 1.),
            PET => app.pet.draw(c, x, app.t, app.skin_palette()),
            FOCUS => crate::focus_bar::draw(
                c,
                x,
                y,
                app.t,
                &app.pomo,
                app.phase_secs(app.pomo.phase),
                false,
            ),
            MUSIC => paint::playback_bars(c, x, y, app.t, app.media.playing, theme::WHITE),
            WEATHER => {
                if let Some(w) = app.weather_pill() {
                    let layout = app.resident.current();
                    app.paint_pill_weather(c, x, &layout, w);
                } else {
                    crate::weather_ui::icon(c, x, y, 16., crate::weather::Kind::Partly);
                }
            }
            PERFORMANCE => {
                if app.performance_on_bar() {
                    app.paint_performance_bar(c, x);
                } else {
                    paint::page_shortcut_icon(c, crate::app::PERFORMANCE_PAGE, x, y, theme::WHITE);
                }
            }
            BELL => paint::bell(c, x, y, theme::WHITE, 0.),
            PAYROLL => app.payroll_bar(c, x, item.width),
            AGENT_TITLE => {
                crate::desk_ui::icon(
                    c,
                    "bot",
                    item.left,
                    8.,
                    14.,
                    app.tab_color(&crate::dabai::Tab::Agent),
                );
                let title = app
                    .resident_session_title()
                    .unwrap_or(crate::tr!("AI 会话", "AI session"));
                c.text(
                    item.left + 18.,
                    19.,
                    &c.fit(title, 11., W::Semibold, item.width - 18.),
                    11.,
                    W::Semibold,
                    theme::WHITE,
                    H::Left,
                );
            }
            _ => {}
        }
    }
}
