use super::{
    settings_color, settings_fluent_icon, settings_groups, settings_navigation,
    settings_tab_module, App, Brush,
};
use eframe::egui::{self, Color32, Rect, Ui};
type Group = (&'static str, usize, usize, &'static str);
fn sidebar_item(ui: &mut Ui, tab: usize, name: &str, selected: bool, height: f32) -> egui::Response {
    let width = ui.available_width();
    let (id, row) = ui.allocate_space(egui::vec2(width, height));
    let clipped = ui.clip_rect().intersect(row).height() < row.height() - 1.;
    let hit = ui.interact(row, id, if clipped { egui::Sense::hover() } else { egui::Sense::click() });
    hit.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), selected, name)
    });
    let ctx = ui.ctx();
    if selected {
        let key=egui::Id::new("jino-sidebar-visibility");
        let state=(tab,ui.clip_rect().height().round() as i32);
        let was=ctx.data(|d|d.get_temp::<(usize,i32)>(key));
        if was!=Some(state) {
            if clipped {ui.scroll_to_rect_animation(row.expand(3.),None,egui::style::ScrollAnimation::none());}
            ctx.data_mut(|d|d.insert_temp(key,state));
        }
    }
    if clipped && !selected {return hit;}

    let colors = crate::settings_theme::windows_colors(ctx);
    let contrast = colors.contrast;
    let accent=crate::settings_theme::accent(ctx);
    let (ink, background)=match (contrast,selected,hit.hovered()) {
        (Some(c),true,_) => (c.on_highlight,Some(c.highlight)),
        (Some(c),false,_) => (c.text,None),
        (_,true,_) => (crate::settings_theme::selected_ink(ctx),Some(crate::settings_theme::selection(ctx))),
        (_,false,true) => (Brush::Text.get(ctx),Some(Brush::Card.get(ctx))),
        _ => (Brush::SecondaryText.get(ctx),None),
    };
    let painter=ui.painter();
    if let Some(fill)=background {painter.rect_filled(row,row.height()*0.5,fill);}
    let cy=row.center().y;
    let icon=Rect::from_center_size(egui::pos2(row.left()+21.,cy),egui::Vec2::splat(17.));
    let text=row.shrink2(egui::vec2(5.,0.));
    let glyph=settings_navigation::glyph_for_tab(tab);
    if let Some(font)=settings_navigation::symbol_font(ui,glyph,16.) {
        let g=painter.layout_no_wrap(glyph.to_string(),font,ink);
        painter.galley(icon.center()-g.mesh_bounds.center().to_vec2(),g,ink);
    } else if tab==super::SETTINGS_TAB_DOCK {
        crate::visual::glyph(ui,"panels-top-left",icon,ink);
    } else {
        egui::Image::new(settings_fluent_icon(tab)).paint_at(ui,icon);
    }
    let weight=if selected {crate::theme::W::Semibold} else {crate::theme::W::Regular};
    let g=painter.layout_no_wrap(name.to_owned(),crate::theme::font(14.,weight),ink);
    painter.with_clip_rect(text).galley(egui::pos2(row.left()+40.,cy-g.mesh_bounds.center().y),g,ink);
    settings_navigation::focus_ring(ui, &hit);
    hit
}
impl App {
    pub(super) fn settings_group_visible(&self, first: usize, last: usize) -> bool {
        (first..=last).any(|route| {
            !settings_tab_module(route)
                .is_some_and(|page| self.settings.hidden_settings_pages[page])
        })
    }
    fn native_nav(&mut self, ui: &mut Ui, group: &Group, h: f32, gap: f32) {
        let &(label, first, last, _) = group;
        if !self.settings_group_visible(first, last) {
            return;
        }
        let selected = (first..=last).contains(&self.settings_tab);
        if sidebar_item(ui, first, label, selected, h).clicked() {
            settings_navigation::dismiss_search(ui.ctx());
            if !selected {
                self.settings_tab = first;
            }
        }
        ui.add_space(gap);
    }
    pub(super) fn settings_sidebar(&mut self, ctx: &egui::Context) {
        let width = (ctx.screen_rect().width() * 0.235).clamp(158., 228.);
        let fill=Brush::Surface.get(ctx);
        egui::SidePanel::left("settings-sidebar")
            .resizable(false)
            .exact_width(width)
            .frame(
                egui::Frame::new()
                    .fill(fill)
                    .inner_margin(egui::Margin::symmetric(10, 12)),
            )
            .show(ctx, |ui| {
                crate::settings_theme::paint_sidebar(ui);
                ui.horizontal(|ui| {
                    ui.add_space(7.);
                    let (r,_)=ui.allocate_exact_size(egui::vec2(32.,24.),egui::Sense::hover());
                    let ink=Brush::Text.get(ui.ctx());
                    let fill=crate::settings_theme::windows_colors(ctx).contrast.map_or(Brush::Control.get(ctx),|c|c.surface);
                    ui.painter().rect_filled(r,11.,fill);
                    crate::visual::eyes(ui.painter(),r.center(),ink,1.5);
                    ui.label(egui::RichText::new(crate::tr!("小岛设置","Settings")).font(crate::theme::font(18.,crate::theme::W::Bold)).color(ink));
                });
                ui.add_space(9.);
                let all = settings_groups();
                let height = 36.;
                let gap = 3.;
                let above_footer =
                    (ui.available_height() - (height + gap + ui.spacing().item_spacing.y * 2.) * super::SETTINGS_BOTTOM_ROWS as f32 - 17.)
                        .max(0.);
                egui::ScrollArea::vertical()
                    .id_salt("settings-sidebar-scroll")
                    .auto_shrink([false, false])
                    .max_height(above_footer)
                    .show(ui, |ui| {
                        let heading = |ui: &mut Ui, name: &str, leading| {
                            ui.add_space(leading);
                            ui.label(
                                egui::RichText::new(name)
                                    .size(11.)
                                    .color(Brush::SecondaryText.get(ui.ctx())),
                            );
                            ui.add_space(3.);
                        };
                        // Section titles belong to the route list. Only the tools
                        // section follows the user's island page order.
                        let rows=&all[..all.len()-super::SETTINGS_BOTTOM_ROWS];
                        let tools=rows.iter().rposition(|row|!row.3.is_empty()).unwrap_or(rows.len());
                        for (i,group) in rows[..tools].iter().enumerate(){
                            if !group.3.is_empty(){heading(ui,group.3,if i==0{2.}else{8.});}
                            self.native_nav(ui,group,height,gap);
                        }
                        let features=&rows[tools..];
                        if let Some(group)=features.first(){heading(ui,group.3,8.);}
                        let mut seen = 0u32;
                        let mut feature = |app: &mut App, ui: &mut Ui, page: usize| {
                            let Some(&mapping) = crate::app::PAGE_SETTINGS_TABS.get(page) else {
                                return;
                            };
                            for group in features.iter().filter(|(_, first, last, _)| {
                                (*first..=*last).contains(&mapping)
                                    || (*first == super::SETTINGS_TAB_CLIPBOARD && page == crate::app::SHELF_PAGE)
                            }) {
                                let bit = 1u32 << group.1;
                                if seen & bit == 0 {
                                    seen |= bit;
                                    app.native_nav(ui, group, height, gap);
                                }
                            }
                        };
                        for page in self.settings.page_order {
                            feature(self, ui, page);
                        }
                    });
                ui.add_space(4.);
                ui.painter().hline(
                    ui.max_rect().x_range().shrink(4.),
                    ui.cursor().top(),
                    egui::Stroke::new(
                        1.,
                        settings_color(
                            ctx,
                            Color32::from_rgb(46, 46, 51),
                            Color32::from_rgb(218, 222, 229),
                        ),
                    ),
                );
                ui.add_space(9.);
                for row in &all[all.len()-super::SETTINGS_BOTTOM_ROWS..] {
                    self.native_nav(ui, row, height, gap);
                }
            });
    }
}
