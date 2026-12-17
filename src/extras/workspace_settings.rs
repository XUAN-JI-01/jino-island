use super::account_forms::status;
use super::{
    egui, island_size_slider, setting_row, settings_advanced, settings_card, settings_control_row,
    settings_control_row_right, settings_hint, settings_label, settings_segmented, App, Cmd,
};
use crate::model::{Dock, IslandShape, ResidentDate, Skin, ISLAND_OFFSET_MAX};
use crate::settings_theme::SettingsTheme;
use egui::{Button, Ui, Vec2};
fn choice<T: Copy + PartialEq>(
    ui: &mut Ui,
    label: &str,
    value: &mut T,
    items: &[(T, &str)],
    width: f32,
) -> bool {
    let mut changed = false;
    settings_control_row_right(ui, label, |ui| {
        changed = settings_segmented(ui, value, items, width)
    });
    changed
}
impl App {
    pub(super) fn general_preferences(&mut self, ui: &mut Ui, autostart: bool) {
        use crate::locale::Language;
        settings_card(ui, |ui| {
            if choice(
                ui,
                crate::tr!("界面语言", "Language"),
                &mut self.settings.language,
                &[
                    (Language::Chinese, "简体中文"),
                    (Language::English, "English"),
                ],
                74.,
            ) {
                crate::locale::set(self.settings.language);
                ui.ctx().request_repaint();
                ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
            }
        });
        self.quick_settings(ui);
        settings_label(ui, crate::tr!("颜色模式", "Color Mode"));
        settings_card(ui, |ui| {
            let options = [
                (SettingsTheme::System, crate::tr!("跟随系统", "System")),
                (SettingsTheme::Light, crate::tr!("浅色", "Light")),
                (SettingsTheme::Dark, crate::tr!("深色", "Dark")),
            ];
            if choice(
                ui,
                crate::tr!("主题", "Theme"),
                &mut self.settings.settings_theme,
                &options,
                52.,
            ) {
                ui.ctx().request_repaint();
            }
            settings_hint(ui,crate::tr!("设置窗口和经典岛体共用颜色模式，强调色跟随 Windows。","Settings and the Classic island share a color mode and use the Windows accent."));
        });
        settings_label(ui, crate::tr!("时间日期格式", "Date & Time"));
        settings_card(ui, |ui| {
            let prefs = &mut self.settings;
            choice(
                ui,
                crate::tr!("时间制式", "Time Format"),
                &mut prefs.clock_12h,
                &[
                    (false, crate::tr!("24 小时", "24-hour")),
                    (true, crate::tr!("12 小时", "12-hour")),
                ],
                72.,
            );
            choice(
                ui,
                crate::tr!("时段文字", "Time of Day"),
                &mut prefs.clock_period,
                &[
                    (0, crate::tr!("不显示", "Hidden")),
                    (1, crate::tr!("上午 / 下午", "AM / PM")),
                    (2, crate::tr!("详细时段", "Detailed")),
                ],
                72.,
            );
            if prefs.clock_period == 2 {
                settings_hint(ui,crate::tr!("详细时段：凌晨、上午、中午、下午、傍晚、晚上","Detailed labels include early morning, morning, noon, afternoon, evening, and night."));
            }
            ui.separator();
            setting_row(
                ui,
                crate::tr!("显示秒数", "Show Seconds"),
                crate::tr!("时间显示为 14:32:08", "Show time as 14:32:08"),
                &mut prefs.clock_seconds,
            );
            ui.separator();
            let dates = [
                (ResidentDate::Off, crate::tr!("关闭", "Off")),
                (ResidentDate::LunarOnly, crate::tr!("仅农历", "Lunar Only")),
                (
                    ResidentDate::Gregorian,
                    crate::tr!("仅公历", "Gregorian Only"),
                ),
                (ResidentDate::Lunar, crate::tr!("公历＋农历", "Both")),
            ];
            let date_title = crate::tr!("日期常驻", "Show Date");
            let changed = if ui.available_width() < 360. {
                ui.label(date_title);
                settings_segmented(ui, &mut prefs.resident_date, &dates, 52.)
            } else {
                choice(ui, date_title, &mut prefs.resident_date, &dates, 52.)
            };
            if changed {
                ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
            }
        });
        settings_label(ui, crate::tr!("启动", "Startup"));
        settings_card(ui, |ui| {
            let mut enabled = autostart;
            if setting_row(
                ui,
                crate::tr!("开机启动", "Start with Windows"),
                "",
                &mut enabled,
            ) {
                self.pending.push(Cmd::ToggleAutostart);
            }
            ui.separator();
            setting_row(ui,crate::tr!("全屏时隐藏","Hide in Full Screen"),crate::tr!("全屏时隐藏灵动胶囊和灵动卡片。灵动条保持可见，健康提醒静默。","Hide the capsule and cards in full screen. A collapsed strip stays visible and health alerts stay quiet."),&mut self.settings.hide_fullscreen);
            ui.separator();
            #[cfg(windows)]
            let supported = crate::native::Window::capture_exclusion_supported();
            #[cfg(not(windows))]
            let supported = false;
            let mut privacy = self.settings.exclude_from_capture;
            let toggled=ui.add_enabled_ui(supported,|ui|setting_row(ui,crate::tr!("在截图和录屏中隐藏","Hide in screenshots and recordings"),crate::tr!("开启后，Windows 截图和录屏会隐藏灵动条、灵动胶囊与灵动卡片。","When enabled, Windows excludes the strip, capsule and cards from screenshots and recordings."),&mut privacy)).inner;
            if toggled {
                self.capture_exclusion_request = Some(privacy);
                self.capture_exclusion_error = None;
            }
            if let Some(problem) = &self.capture_exclusion_error {
                status(ui, problem, true);
            } else if !supported {
                settings_hint(ui,crate::tr!("当前系统不支持在截图和录屏中隐藏Jino的小岛。","This version of Windows cannot hide Jino的小岛 from screen capture."));
            }
        });
        ui.add_space(8.);
        settings_card(ui, |ui| {
            settings_advanced(ui, "settings-general-advanced", |ui| {
                if setting_row(ui,crate::tr!("兼容渲染（Direct3D 12）","Compatibility Rendering (Direct3D 12)"),crate::tr!("出现黑框、闪烁或打开设置后崩溃时开启；切换后重启Jino的小岛生效","Enable if you see black borders, flicker, or crashes when opening settings. Restart Jino的小岛 to apply."),&mut self.settings.render_compat){self.settings.render_compat_reason.clear();crate::renderer::clear_vulkan_preference();}
                if !self.settings.render_compat_reason.is_empty() {
                    settings_hint(ui, &self.settings.render_compat_reason);
                }
            });
            if self.settings.render_compat != self.render_compat_at_startup {
                ui.horizontal_wrapped(|ui| {
                    settings_hint(
                        ui,
                        crate::tr!(
                            "兼容渲染重启Jino的小岛后生效",
                            "Restart Jino的小岛 to apply compatibility rendering."
                        ),
                    );
                    if ui.button(crate::tr!("立即重启", "Restart Now")).clicked() {
                        self.pending.push(Cmd::RestartApp);
                    }
                });
            }
        });
    }
    pub(super) fn appearance_preferences(&mut self, ui: &mut Ui) {
        settings_label(ui, crate::tr!("岛体外观", "Island Appearance"));
        settings_card(ui, |ui| {
            let prefs = &mut self.settings;
            let skins = Skin::ALL.map(|s| (s, s.label()));
            if choice(
                ui,
                crate::tr!("主题", "Theme"),
                &mut prefs.skin,
                &skins,
                78.,
            ) {
                prefs.glass_blur = prefs.skin == Skin::GlassDark;
                prefs.dabai.atmosphere.pack = 0;
                self.atmosphere.trial = None;
                ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
            }
            settings_hint(
                ui,
                &format!("{} · {}", prefs.skin.label(), prefs.skin.description()),
            );
            #[cfg(all(windows, feature = "sdk-material"))]
            if prefs.skin == Skin::Liquid && self.material_unavailable {
                settings_hint(ui,crate::tr!("当前图形环境无法启用桌面折射，正在使用基础透明效果。","Desktop refraction is unavailable on this graphics setup. Basic transparency is active."));
            }
            ui.separator();
            let shapes = IslandShape::ALL.map(|s| (s, s.label()));
            choice(
                ui,
                crate::tr!("形状", "Shape"),
                &mut prefs.island_shape,
                &shapes,
                64.,
            );
            settings_hint(ui, prefs.island_shape.description());
            ui.separator();
            settings_control_row(ui, crate::tr!("大小", "Size"), 56., |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().slider_width = (ui.available_width() - 150.).clamp(64., 180.);
                    island_size_slider(ui, &mut prefs.island_size);
                    if ui
                        .add_enabled(
                            prefs.island_size != 100,
                            Button::new(crate::tr!("恢复默认", "Reset")),
                        )
                        .clicked()
                    {
                        prefs.island_size = 100;
                    }
                })
                .response
            });
            settings_hint(
                ui,
                crate::tr!(
                    "只影响岛体，放大后文字和图标依旧清晰。",
                    "Resize the island while keeping its text and icons sharp."
                ),
            );
        });
        settings_label(ui, crate::tr!("岛体显示", "Island Display"));
        settings_card(ui, |ui| {
            let mut simple = self.active_only();
            if setting_row(ui,crate::tr!("简洁模式","Active items only"),
                crate::tr!("只保留正在进行的活动，关闭后恢复原来的排列。","Show ongoing activity and restore your layout when disabled."),&mut simple) {
                self.toggle_active_only();
            }
            ui.separator();
            let mut strip = self.settings.minimal;
            if setting_row(
                ui,
                crate::tr!("收至灵动条", "Collapse to strip"),
                crate::tr!(
                    "闲置时从灵动胶囊收至最小形态。",
                    "Use the narrow strip when collapsed."
                ),
                &mut strip,
            ) {
                self.set_minimal(strip);
            }
            ui.separator();
            setting_row(ui,crate::tr!("灵动条流光","Strip glow"),crate::tr!("默认沿用小岛材质。开启后，收起时显示彩色流光。","Use a colourful glow instead of the island finish when collapsed."),&mut self.settings.dabai.atmosphere.strip_light);
            ui.separator();
            setting_row(ui,crate::tr!("交互粒子","Interaction particles"),crate::tr!("调节音量、亮度或清空消息提醒时显示粒子。","Show particles when adjusting volume or brightness or clearing notifications."),&mut self.settings.dabai.atmosphere.edge_particles);
            ui.separator();
            let mut pet = self.settings.pet;
            if setting_row(
                ui,
                crate::tr!("显示Jino", "Show Dabai"),
                crate::tr!(
                    "收起时显示Jino的表情，随音乐、会话和提醒变化",
                    "Show expressions for music, agent activity, and alerts when collapsed"
                ),
                &mut pet,
            ) {
                self.set_pet(pet);
            }
            settings_advanced(ui, "settings-appearance-advanced", |ui| {
                setting_row(ui,crate::tr!("OLED 像素偏移","OLED Pixel Shift"),crate::tr!("防止 OLED 屏幕烧屏：收起静止时让岛体缓慢移动几个像素，不改动你保存的位置","Move the collapsed island a few pixels to reduce OLED burn-in. Your saved position is preserved."),&mut self.settings.oled_shift);
            });
        });
        self.atmosphere_settings(ui);
        self.expression_gallery(ui);
    }
    pub(super) fn position_preferences(&mut self, ui: &mut Ui) {
        self.edge_settings(ui);
        self.avoidance.settings(ui, &mut self.settings);
        settings_card(ui, |ui| {
            let selected = &mut self.settings.display_id;
            let primary = crate::tr!("跟随主屏", "Primary Display");
            let display = self.displays.iter().find(|d| d.id == *selected);
            let label = if selected.is_empty() {
                primary
            } else {
                display.map_or(
                    crate::tr!("所选屏幕未连接", "Display disconnected"),
                    |d| d.label.as_str(),
                )
            };
            settings_control_row(ui, crate::tr!("显示屏", "Display"), 56., |ui| {
                egui::ComboBox::from_id_salt("island-display")
                    .width(ui.available_width().min(300.))
                    .selected_text(label)
                    .truncate()
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(selected.is_empty(), primary).clicked() {
                            selected.clear();
                        }
                        for monitor in &self.displays {
                            if ui
                                .selectable_label(*selected == monitor.id, &monitor.label)
                                .clicked()
                            {
                                selected.clone_from(&monitor.id);
                            }
                        }
                    })
                    .response
            });
            if !selected.is_empty() && self.displays.iter().all(|d| d.id != *selected) {
                settings_hint(
                    ui,
                    crate::tr!(
                        "暂时显示在主屏，重新连接所选屏幕后自动恢复。",
                        "Using the primary display until the selected display reconnects."
                    ),
                );
            }
            ui.separator();
            crate::taskbar::screen_options(ui,&mut self.settings.dabai.taskbar,&self.displays);
            ui.separator();
            let docks = Dock::ALL.map(|d| (d, d.label()));
            if choice(
                ui,
                crate::tr!("停靠", "Dock"),
                &mut self.settings.dock,
                &docks,
                64.,
            ) {
                self.settings.island_offset = 0;
            }
            let vertical = self.settings.dock.is_side();
            if vertical {
                settings_hint(ui,crate::tr!("左右停靠时竖向排列；Jino和岛上歌词在顶部或底部停靠时显示。","Side docking uses a vertical layout. Dock at the top or bottom for Jino and lyrics."));
            }
            offset_editor(ui, &mut self.settings.island_offset, vertical);
            ui.separator();
            setting_row(
                ui,
                crate::tr!("顶栏适配", "Top Bar"),
                crate::tr!(
                    "顶部有菜单栏或任务栏时使用",
                    "Use when a menu bar or taskbar is docked at the top"
                ),
                &mut self.settings.avoid_top_bar,
            );
            if !self.settings.avoid_top_bar {
                return;
            }
            choice(
                ui,
                crate::tr!("显示方式", "Placement"),
                &mut self.settings.top_bar_on_top,
                &[
                    (false, crate::tr!("避开顶栏", "Below Top Bar")),
                    (true, crate::tr!("Jino的小岛置顶", "Above Top Bar")),
                ],
                90.,
            );
            if self.settings.top_bar_on_top {
                settings_hint(
                    ui,
                    crate::tr!(
                        "岛体显示在顶栏上方。",
                        "The island appears above the top bar."
                    ),
                );
                return;
            }
            let reserved = crate::display_layout::selected(
                &self.displays,
                &self.settings.display_id,
            )
            .map_or(0, |d| {
                (crate::display_layout::placement_bounds(d, true).top - d.bounds.top).max(0)
            });
            if reserved > 0 {
                settings_hint(
                    ui,
                    &crate::tr!("已检测到顶栏，岛体下移 {reserved} 像素。","Top bar detected. The island moved down {reserved} pixels.";),
                );
            } else {
                settings_hint(ui,crate::tr!("未检测到顶栏；没有向系统登记的顶栏可尝试“Jino的小岛置顶”。","No top bar detected. Choose Above Top Bar for bars Windows does not detect."));
            }
        });
    }
}
fn offset_editor(ui: &mut Ui, offset: &mut i32, vertical: bool) {
    let (minus, plus, back, next) = if vertical {
        (
            "↑",
            "↓",
            crate::tr!("向上微调", "Move Up"),
            crate::tr!("向下微调", "Move Down"),
        )
    } else {
        (
            "←",
            "→",
            crate::tr!("向左微调", "Move Left"),
            crate::tr!("向右微调", "Move Right"),
        )
    };
    settings_control_row(
        ui,
        if vertical {
            crate::tr!("上下位置", "Vertical")
        } else {
            crate::tr!("水平位置", "Horizontal")
        },
        56.,
        |ui| {
            ui.horizontal_wrapped(|ui| {
                let button = |ui: &mut Ui, enabled, text, tip: &str| {
                    ui.add_enabled(enabled, Button::new(text).min_size(Vec2::new(26., 22.)))
                        .on_hover_text(tip)
                        .clicked()
                };
                if button(ui, *offset > -ISLAND_OFFSET_MAX, minus, back) {
                    *offset = (*offset - 5).max(-ISLAND_OFFSET_MAX);
                }
                ui.spacing_mut().slider_width =
                    (ui.available_size_before_wrap().x - 134.).clamp(64., 150.);
                ui.add(
                    egui::Slider::new(&mut *offset, -ISLAND_OFFSET_MAX..=ISLAND_OFFSET_MAX)
                        .show_value(false),
                );
                if button(ui, *offset < ISLAND_OFFSET_MAX, plus, next) {
                    *offset = (*offset + 5).min(ISLAND_OFFSET_MAX);
                }
                if ui
                    .add_enabled(*offset != 0, Button::new(crate::tr!("恢复居中", "Center")))
                    .clicked()
                {
                    *offset = 0;
                }
            })
            .response
        },
    );
    let text = if *offset == 0 {
        crate::tr!("居中", "Centered").into()
    } else {
        let direction = match (vertical, *offset > 0) {
            (true, true) => crate::tr!("偏下", "Down"),
            (true, false) => crate::tr!("偏上", "Up"),
            (false, true) => crate::tr!("偏右", "Right"),
            _ => crate::tr!("偏左", "Left"),
        };
        format!("{direction} {}%", offset.abs())
    };
    settings_hint(
        ui,
        &crate::tr!("当前：{text}。也可以展开后按住卡片标题直接拖动。","Position: {text}. Drag the card title in the expanded view to move the island.";),
    );
}
