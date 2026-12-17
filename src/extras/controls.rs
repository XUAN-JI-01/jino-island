use super::{settings_color, settings_navigation, Brush};
use eframe::egui::{
    self, pos2, vec2, Align, Color32, FontId, Rect, Response, RichText, Stroke, Ui,
};
pub(crate) const SETTINGS_LABEL_W: f32 = 80.;
pub(crate) const SETTINGS_SWITCH_W: f32 = 40.;
pub(super) const TIME_RANGE_HOURS_W: f32 = 253.;
pub(super) const TIME_RANGE_CLOCK_W: f32 = 269.;
const GAP: f32 = 16.;
pub(crate) fn setting_switch_info(ui: &Ui, r: &Response, value: bool, label: &str, enabled: bool) {
    r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, value, label));
    #[cfg(windows)]
    ui.ctx()
        .accesskit_node_builder(r.id, |node| node.set_role(egui::accesskit::Role::Switch));
}
pub(crate) fn paint_setting_switch(
    ui: &Ui,
    p: &egui::Painter,
    r: &Response,
    value: bool,
    center: egui::Pos2,
) {
    let ctx = ui.ctx();
    let prefs = crate::settings_theme::windows_colors(ctx);
    let rail = Rect::from_center_size(center, vec2(SETTINGS_SWITCH_W, 20.));
    let muted = Brush::StrongControl.get(ctx);
    if value {
        p.rect_filled(rail, 10., crate::settings_theme::accent(ctx));
    } else {
        if let Some(palette) = prefs.contrast {
            p.rect_filled(rail, 10., palette.surface);
        }
        p.rect_stroke(rail, 10., Stroke::new(1., muted), egui::StrokeKind::Inside);
    }
    let fraction = if prefs.motion {
        ctx.animate_bool_with_time(r.id, value, 0.1)
    } else {
        u8::from(value) as f32
    };
    let at = pos2(rail.left() + 10. + 20. * fraction, center.y);
    let thumb = if r.is_pointer_button_down_on() {
        vec2(17., 14.)
    } else if r.hovered() {
        vec2(14., 14.)
    } else {
        vec2(12., 12.)
    };
    p.rect_filled(
        Rect::from_center_size(at, thumb),
        7.,
        if value {
            crate::settings_theme::on_accent(ctx)
        } else {
            muted
        },
    );
}
fn switch_at(ui: &mut Ui, value: &mut bool, title: &str, label: Option<Rect>) -> bool {
    let (id, box_) = ui.allocate_space(vec2(SETTINGS_SWITCH_W, 30.));
    let mut action = ui.interact(
        label.map_or(box_, |t| t.union(box_)),
        id,
        egui::Sense::click(),
    );
    if action.clicked() {
        *value = !*value;
        action.mark_changed();
    }
    paint_setting_switch(ui, ui.painter(), &action, *value, box_.center());
    setting_switch_info(ui, &action, *value, title, ui.is_enabled());
    settings_navigation::focus_ring(ui, &action);
    action.changed()
}
pub(crate) fn setting_switch(ui: &mut Ui, value: &mut bool, title: &str) -> bool {
    switch_at(ui, value, title, None)
}
pub(crate) fn setting_row_text(ui: &mut Ui, title: &str, desc: &str, width: f32) -> Rect {
    if desc.is_empty() && !title.is_empty() {
        let ink=Brush::Text.get(ui.ctx());
        let text=ui.painter().layout_no_wrap(title.into(),crate::theme::font(14.,crate::theme::W::Semibold),ink);
        if text.size().x<=width {
            let (rect,r)=ui.allocate_exact_size(vec2(width,ui.spacing().interact_size.y.max(30.)),egui::Sense::hover());
            ui.painter().galley(pos2(rect.left(),rect.center().y-text.mesh_bounds.center().y),text,ink);
            r.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Label,ui.is_enabled(),title));
            return rect;
        }
    }
    ui.vertical(|ui| {
        ui.set_width(width.max(0.));
        ui.spacing_mut().item_spacing.y = 2.;
        for (text, size, brush) in [(title, 14., Brush::Text), (desc, 12., Brush::SecondaryText)] {
            if !text.is_empty() {
                ui.add(
                    egui::Label::new(RichText::new(text).font(crate::theme::font(size, if size>=14. {crate::theme::W::Semibold}else{crate::theme::W::Regular})).color(brush.get(ui.ctx())))
                        .wrap(),
                );
            }
        }
    })
    .response
    .rect
}
pub(crate) fn setting_row(ui: &mut Ui, title: &str, desc: &str, value: &mut bool) -> bool {
    ui.add_space(2.);
    let result = ui
        .horizontal(|ui| {
            let free = ui.available_width() - SETTINGS_SWITCH_W - GAP;
            let label = setting_row_text(ui, title, desc, free);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                switch_at(ui, value, title, Some(label))
            })
            .inner
        })
        .inner;
    ui.add_space(2.);
    result
}
pub(super) fn resident_setting_row(
    ui: &mut Ui,
    title: &str,
    description: &str,
    module_on: bool,
    value: &mut bool,
) {
    ui.add_enabled_ui(module_on, |ui| {
        setting_row(
            ui,
            title,
            if module_on {
                description
            } else {
                crate::tr!("功能页已关闭", "This feature is off")
            },
            value,
        )
    });
}
pub(super) fn disclosure_switch(
    ui: &mut Ui,
    key: &str,
    title: &str,
    desc: &str,
    value: &mut bool,
) -> bool {
    let slot = ui.make_persistent_id(("setting-disclosure", key));
    let mut open = ui.data(|s| s.get_temp::<bool>(slot)).unwrap_or(false);
    ui.horizontal(|ui| {
        setting_row_text(
            ui,
            title,
            desc,
            (ui.available_width() - SETTINGS_SWITCH_W - 33. - ui.spacing().item_spacing.x * 3.)
                .max(0.),
        );
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            setting_switch(ui, value, title);
            let (glyph, fallback, hint) = if open {
                (
                    '\u{e70d}',
                    "⌄",
                    crate::tr!("收起子设置", "Collapse options"),
                )
            } else {
                ('\u{e76c}', "›", crate::tr!("展开子设置", "Expand options"))
            };
            let symbol = settings_navigation::icon_text(ui, glyph, fallback);
            let button = ui
                .add(
                    egui::Button::new(symbol)
                        .min_size(vec2(26., 26.))
                        .frame(false),
                )
                .on_hover_text(hint);
            button.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    button.enabled(),
                    format!("{title} · {hint}"),
                )
            });
            settings_navigation::focus_ring(ui, &button);
            if button.clicked() {
                open = !open;
                ui.data_mut(|s| s.insert_temp(slot, open));
            }
        });
    });
    open
}

pub(crate) fn settings_segmented<T: Copy + PartialEq>(
    ui: &mut Ui,
    value: &mut T,
    options: &[(T, &str)],
    item_w: f32,
) -> bool {
    let original = *value;
    let track = settings_color(
        ui.ctx(),
        Color32::from_rgb(16, 19, 25),
        Color32::from_rgb(230, 233, 238),
    );
    egui::Frame::new()
        .fill(track)
        .corner_radius(16)
        .inner_margin(3)
        .show(ui, |ui| {
            ui.spacing_mut().interact_size.y = 26.;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                for &(choice, label) in options {
                    let checked = *value == choice;
                    let text = if checked {
                        crate::settings_theme::selected_ink(ui.ctx())
                    } else {
                        Brush::SecondaryText.get(ui.ctx())
                    };
                    let galley = ui.painter().layout_no_wrap(
                        label.to_owned(),
                        FontId::proportional(12.),
                        text,
                    );
                    let (rect, click) = ui.allocate_exact_size(
                        vec2(item_w.max(galley.size().x + 20.), 26.),
                        egui::Sense::click(),
                    );
                    if checked || click.hovered() {
                        let color = if checked {
                            crate::settings_theme::selection(ui.ctx())
                        } else {
                            Brush::HoveredControl.get(ui.ctx())
                        };
                        ui.painter().rect_filled(rect, rect.height() * 0.5, color);
                    }
                    let center = rect.center();
                    ui.painter().galley(
                        pos2(
                            center.x - galley.mesh_bounds.center().x,
                            center.y - galley.mesh_bounds.center().y,
                        ),
                        galley,
                        text,
                    );
                    click.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::Button,
                            ui.is_enabled(),
                            checked,
                            label,
                        )
                    });
                    settings_navigation::focus_ring(ui, &click);
                    if click.clicked() {
                        *value = choice;
                    }
                }
            });
        });
    *value != original
}
pub(crate) fn settings_control_row(
    ui: &mut Ui,
    title: &str,
    label_width: f32,
    content: impl FnOnce(&mut Ui) -> Response,
) -> Response {
    ui.horizontal(|ui| {
        let (label, _) = ui.allocate_exact_size(
            vec2(label_width.max(SETTINGS_LABEL_W), 30.),
            egui::Sense::hover(),
        );
        let layer = ui.layer_id();
        let marker = ui.ctx().graphics(|draw| {
            draw.get(layer)
                .map(|list| list.next_idx().0)
                .unwrap_or_default()
        });
        let control = content(ui);
        let center = ui
            .ctx()
            .graphics(|list| {
                list.get(layer)?
                    .all_entries()
                    .skip(marker)
                    .find_map(|item| match &item.shape {
                        egui::Shape::Text(t)
                            if t.galley.text().chars().any(char::is_alphanumeric)
                                && control.rect.contains(t.visual_bounding_rect().center()) =>
                        {
                            Some(t.visual_bounding_rect().center().y)
                        }
                        _ => None,
                    })
            })
            .unwrap_or_else(|| control.rect.center().y);
        let ink = ui.visuals().text_color();
        let text = ui.painter().layout_no_wrap(
            title.into(),
            egui::TextStyle::Body.resolve(ui.style()),
            ink,
        );
        ui.painter().galley(
            pos2(label.left(), center - text.mesh_bounds.center().y),
            text,
            ink,
        );
        control
    })
    .inner
}
pub(crate) fn settings_control_row_right(
    ui: &mut Ui,
    title: &str,
    body: impl FnOnce(&mut Ui),
) -> Response {
    settings_control_row(ui, title, SETTINGS_LABEL_W, |ui| {
        ui.horizontal(body).response
    })
}
pub(super) fn island_size_slider(ui: &mut Ui, value: &mut u32) -> Response {
    let id = ui.make_persistent_id("island-size-draft");
    let mut next = ui.data(|data| data.get_temp(id)).unwrap_or(*value);
    let slider = ui.add(
        egui::Slider::new(
            &mut next,
            crate::model::ISLAND_SIZE_MIN..=crate::model::ISLAND_SIZE_MAX,
        )
        .suffix("%")
        .step_by(f64::from(crate::model::ISLAND_SIZE_STEP)),
    );
    if ui.input(|i| i.pointer.primary_down()) {
        if slider.changed() {
            ui.data_mut(|d| d.insert_temp(id, next));
        }
    } else {
        *value = crate::model::island_size_value(next);
        ui.data_mut(|d| d.remove::<u32>(id));
    }
    slider
}
pub(crate) fn settings_hint(ui: &mut Ui, caption: &str) {
    ui.add(
        egui::Label::new(RichText::new(caption).size(11.5).color(settings_color(
            ui.ctx(),
            Color32::from_gray(170),
            Color32::from_gray(92),
        )))
        .wrap(),
    );
}
pub(crate) fn settings_card(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    let frame = egui::Frame {
        fill: Brush::Card.get(ui.ctx()),
        stroke: Stroke::new(1., Brush::CardBorder.get(ui.ctx())),
        corner_radius: crate::visual::GROUP_RADIUS.into(),
        inner_margin: egui::Margin::symmetric(16, 12),
        ..Default::default()
    };
    frame.show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 8.;
        body(ui);
    });
}
pub(crate) fn settings_advanced(ui: &mut Ui, key: &str, body: impl FnOnce(&mut Ui)) {
    let slot = egui::Id::new(("settings-advanced", key));
    let mut expanded = ui.data(|s| s.get_temp(slot)).unwrap_or(false);
    ui.add_space(2.);
    let (line, action) =
        ui.allocate_exact_size(vec2(ui.available_width(), 34.), egui::Sense::click());
    if action.hovered() {
        ui.painter().rect_filled(
            line.expand2(vec2(6., 0.)),
            7.,
            Brush::HoveredControl.get(ui.ctx()),
        );
    }
    let fg = Brush::Text.get(ui.ctx());
    let label = crate::tr!("高级", "Advanced");
    ui.painter().text(
        line.left_center(),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.),
        fg,
    );
    let x = line.right() - 10.;
    let y = line.center().y;
    let path = if expanded {
        [
            pos2(x - 4.5, y - 2.),
            pos2(x, y + 2.5),
            pos2(x + 4.5, y - 2.),
        ]
    } else {
        [
            pos2(x - 2., y - 4.5),
            pos2(x + 2.5, y),
            pos2(x - 2., y + 4.5),
        ]
    };
    ui.painter()
        .add(egui::Shape::line(path.to_vec(), Stroke::new(1.6, fg)));
    action.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), expanded, label)
    });
    settings_navigation::focus_ring(ui, &action);
    if action.clicked() {
        expanded = !expanded;
        ui.data_mut(|s| s.insert_temp(slot, expanded));
    }
    if expanded {
        ui.spacing_mut().item_spacing.y = 8.;
        body(ui);
    }
}
pub(crate) fn settings_apply_style(ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let color = |brush: Brush| brush.get(&ctx);
    let prefs = crate::settings_theme::windows_colors(&ctx);
    let accent = crate::settings_theme::accent(&ctx);
    let style = ui.style_mut();
    style.center_control_ink=true;
    style.spacing.item_spacing = vec2(8., 6.);
    style.spacing.button_padding = vec2(10., 4.);
    style.spacing.interact_size.y = 32.;
    for (role, size) in [
        (egui::TextStyle::Small, 12.),
        (egui::TextStyle::Button, 14.),
        (egui::TextStyle::Body, 14.),
    ] {
        style.text_styles.insert(role, FontId::proportional(size));
    }
    let v = &mut style.visuals;
    let ink = color(Brush::Text);
    v.override_text_color = Some(ink);
    v.extreme_bg_color = color(Brush::Control);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1., color(Brush::CardBorder));
    let idle = color(Brush::Control);
    let hover = color(Brush::HoveredControl);
    let border = Stroke::new(1., color(Brush::ControlBorder));
    for (part, fill) in [
        (&mut v.widgets.inactive, idle),
        (&mut v.widgets.hovered, hover),
        (&mut v.widgets.active, hover),
    ] {
        part.corner_radius = 8.into();
        part.weak_bg_fill = fill;
        part.bg_fill = fill;
        part.bg_stroke = border;
        part.fg_stroke.color = ink;
    }
    v.selection.bg_fill = prefs
        .contrast
        .map_or(accent.gamma_multiply(0.26), |c| c.highlight);
    v.selection.stroke.color = prefs.contrast.map_or(accent, |c| c.on_highlight);
}
pub(crate) fn settings_modal_frame(ctx: &egui::Context) -> egui::Frame {
    egui::Frame {
        inner_margin: 20.into(),
        corner_radius: 14.into(),
        fill: settings_color(ctx, Color32::from_rgb(36, 36, 40), Color32::WHITE),
        stroke: Stroke::new(
            1.,
            settings_color(
                ctx,
                Color32::from_rgb(58, 58, 64),
                Color32::from_rgb(222, 225, 231),
            ),
        ),
        shadow: egui::Shadow {
            offset: [0, 8],
            blur: 28,
            spread: 0,
            color: Color32::from_black_alpha(90),
        },
        ..Default::default()
    }
}
pub(crate) fn settings_modal_title(ui: &mut Ui, title: &str) -> bool {
    let dismiss = ui
        .horizontal(|ui| {
            ui.label(
                RichText::new(title)
                    .size(16.)
                    .strong()
                    .color(Brush::Text.get(ui.ctx())),
            );
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let hint = crate::tr!("关闭", "Close");
                let r = ui
                    .add(egui::Button::new(RichText::new("×").size(18.)).frame(false))
                    .on_hover_text(hint);
                r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, hint));
                settings_navigation::focus_ring(ui, &r);
                r.clicked()
            })
            .inner
        })
        .inner;
    ui.add_space(4.);
    ui.separator();
    ui.add_space(6.);
    dismiss
}
pub(crate) fn settings_label(ui: &mut Ui, title: &str) {
    ui.add_space(12.);
    ui.label(
        RichText::new(title)
            .font(crate::theme::font(12.5,crate::theme::W::Semibold))
            .color(Brush::SecondaryText.get(ui.ctx())),
    );
    ui.add_space(2.);
}
pub(super) fn mail_connection_choice(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    value: &mut bool,
) -> bool {
    let saved = *value;
    let options = [
        (false, crate::tr!("直连（默认）", "Direct (default)")),
        (
            true,
            crate::tr!("使用 Windows 手动代理", "Use Windows manual proxy"),
        ),
    ];
    settings_control_row(ui, crate::tr!("连接方式", "Connection"), 56., |ui| {
        egui::ComboBox::from_id_salt(id)
            .width(170.)
            .selected_text(options[usize::from(*value)].1)
            .show_ui(ui, |ui| {
                for (flag, caption) in options {
                    ui.selectable_value(value, flag, caption);
                }
            })
            .response
    });
    *value != saved
}
fn step_button(ui: &mut Ui, delta: i8, allowed: bool, name: &str) -> bool {
    let (glyph, backup) = if delta > 0 {
        ('\u{e710}', "+")
    } else {
        ('\u{e738}', "−")
    };
    let icon = settings_navigation::symbol_font(ui, glyph, 12.).map_or_else(
        || RichText::new(backup).size(15.),
        |font| RichText::new(glyph.to_string()).font(font),
    );
    let r = ui
        .add_enabled(
            allowed,
            egui::Button::new(icon)
                .corner_radius(4)
                .min_size(vec2(26., 32.)),
        )
        .on_hover_text(name);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, r.enabled(), name));
    settings_navigation::focus_ring(ui, &r);
    r.clicked()
}
pub(super) fn number_stepper<N: egui::emath::Numeric>(
    ui: &mut Ui,
    value: &mut N,
    min: N,
    max: N,
    suffix: &str,
    step: N,
    width: f32,
) -> bool {
    let before = *value;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        ui.spacing_mut().button_padding = vec2(4., 2.);
        if step_button(ui, -1, *value > min, crate::tr!("减少", "Decrease")) {
            *value = N::from_f64((value.to_f64() - step.to_f64()).max(min.to_f64()));
        }
        let editor = egui::DragValue::new(value)
            .range(min..=max)
            .suffix(suffix)
            .speed(step.to_f64())
            .fixed_decimals(if N::INTEGRAL { 0 } else { 2 });
        ui.add_sized([width, 32.], editor);
        if step_button(ui, 1, *value < max, crate::tr!("增加", "Increase")) {
            *value = N::from_f64((value.to_f64() + step.to_f64()).min(max.to_f64()));
        }
    });
    *value != before
}
pub(super) fn setting_number<N: egui::emath::Numeric>(
    ui: &mut Ui,
    title: &str,
    value: &mut N,
    min: N,
    max: N,
    suffix: &str,
    speed: f64,
) -> bool {
    let before = *value;
    settings_control_row(ui, title, SETTINGS_LABEL_W, |ui| {
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            ui.allocate_ui_with_layout(
                vec2(140., 32.),
                egui::Layout::left_to_right(Align::Center),
                |ui| number_stepper(ui, value, min, max, suffix, N::from_f64(speed), 76.),
            );
        })
        .response
    });
    *value != before
}
pub(crate) fn time_stepper(ui: &mut Ui, value: &mut u32, id: &str) -> bool {
    let before = *value;
    ui.push_id(id, |ui| {
        let dimensions = ui.spacing_mut();
        dimensions.item_spacing.x = 6.;
        dimensions.button_padding = vec2(4., 2.);
        if step_button(
            ui,
            -1,
            true,
            crate::tr!("提前 15 分钟", "15 minutes earlier"),
        ) {
            *value = (*value % 1440 + 1425) % 1440;
        }
        let editor = egui::DragValue::new(value)
            .range(0..=1439)
            .speed(1.)
            .custom_formatter(|v, _| {
                let m = v as u32;
                format!("{:02}:{:02}", m / 60, m % 60)
            })
            .custom_parser(|s| {
                let (h, m) = s.trim().split_once([':', '：'])?;
                Some(f64::from(
                    h.parse::<u32>().ok()?.min(23) * 60 + m.parse::<u32>().ok()?.min(59),
                ))
            });
        ui.add_sized([56., 32.], editor);
        if step_button(ui, 1, true, crate::tr!("推后 15 分钟", "15 minutes later")) {
            *value = (*value % 1440 + 15) % 1440;
        }
    });
    *value != before
}
pub(super) fn setting_choices(
    ui: &mut Ui,
    title: &str,
    value: &mut u32,
    steps: [u32; 3],
    unit: &str,
) {
    let labels = steps.map(|n| format!("{n} {unit}"));
    let options = [
        (steps[0], labels[0].as_str()),
        (steps[1], labels[1].as_str()),
        (steps[2], labels[2].as_str()),
    ];
    settings_control_row_right(ui, title, |ui| {
        settings_segmented(ui, value, &options, 62.);
    });
}

#[test]
fn settings_control_ink_alignment() {
    for dark in [false,true] {
        let ctx=egui::Context::default();
        crate::theme::load_fonts(&ctx);
        ctx.set_visuals(if dark {egui::Visuals::dark()}else{egui::Visuals::light()});
        for ppp in [1.,1.25,1.5,2.] {
            for w in [540.,960.] {
                let mut raw=egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,vec2(w,116.))),..Default::default()};
                raw.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point=Some(ppp);
                let mut rects=Vec::new();
                let out=ctx.run(raw,|ctx|{
                    egui::CentralPanel::default().show(ctx,|ui|{
                        settings_apply_style(ui);
                        rects.clear();
                        ui.horizontal(|ui|{
                            for (s,w) in [("添加应用",96.),("›",32.),("＋",32.)] {
                                rects.push(ui.add_sized([w,32.],egui::Button::new(s)).rect);
                            }
                            let mut n=10i32;
                            rects.push(ui.add(egui::DragValue::new(&mut n).suffix(" 分钟")).rect);
                            rects.push(egui::ComboBox::from_id_salt("alignment").selected_text("显示器 1").show_ui(ui,|_|{}).response.rect);
                        });
                    });
                });
                assert!((out.pixels_per_point-ppp).abs()<0.01);
                let mut seen=0;
                for s in out.shapes {
                    if let egui::Shape::Text(t)=s.shape {
                        let mid=t.pos+t.galley.mesh_bounds.center().to_vec2();
                        let r=rects.iter().find(|r|r.contains(mid)).unwrap();
                        let err=(mid.y-r.center().y).abs()*ppp;
                        assert!(err<=1.01,"{} off by {err} px at {ppp}x {w}",t.galley.text());
                        seen+=1;
                    }
                }
                assert_eq!(seen,rects.len());
            }
        }
    }
}
