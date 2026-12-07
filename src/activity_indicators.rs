use crate::{
    app::App,
    capsule_desk::SourceBadge,
    dabai::{IndicatorColors, IndicatorKind},
    message_source::Source,
    model::Dock,
    paint::Card,
    privacy_activity::{CAMERA, LOCATION, MICROPHONE},
};
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Form {
    Strip,
    Capsule,
    Card,
}

#[derive(Clone, Copy)]
pub(crate) struct Light {
    pub bounds: Rect,
    pub kind: IndicatorKind,
}

#[derive(Clone, Copy)]
pub(crate) struct Circle {
    pub bounds: Rect,
    pub index: usize,
    pub overflow: bool,
}

#[derive(Default)]
pub(crate) struct Layout {
    dots: [Option<Light>; 4],
    pub sources: Vec<Circle>,
}

pub(crate) fn contains(bounds: Rect, p: Pos2) -> bool {
    p.distance_sq(bounds.center()) <= bounds.width().min(bounds.height()).powi(2) * 0.25
}

impl Layout {
    pub fn lights(&self) -> impl Iterator<Item = &Light> {
        self.dots.iter().flatten()
    }

    /// While the card is open, crossing the transparent gutter to a signal should keep it open.
    /// Only the source disks themselves are sent to the native click hit-test.
    pub fn hover_areas(&self, body: Rect) -> [Option<Rect>; 2] {
        let bridge = |mut group: Rect| {
            let nearest = body.clamp(group.center());
            group.extend_with(nearest);
            group
        };
        [
            self.lights().map(|light| light.bounds).reduce(Rect::union).map(bridge),
            self.sources.iter().map(|source| source.bounds).reduce(Rect::union).map(bridge),
        ]
    }
}

/// Keep the whole group outside the occupied island. Clamp only along the requested edge.
fn beside(edge: Dock, occupied: Rect, screen: Rect, center: Pos2, size: Vec2, gap: f32) -> Option<Rect> {
    if size.x > screen.width() || size.y > screen.height() {
        return None;
    }
    let x = (center.x - size.x * 0.5).clamp(screen.left(), (screen.right() - size.x).max(screen.left()));
    let y = (center.y - size.y * 0.5).clamp(screen.top(), (screen.bottom() - size.y).max(screen.top()));
    let origin = match edge {
        Dock::Left => egui::pos2(occupied.left() - gap - size.x, y),
        Dock::Right => egui::pos2(occupied.right() + gap, y),
        Dock::Top => egui::pos2(x, occupied.top() - gap - size.y),
        Dock::Bottom => egui::pos2(x, occupied.bottom() + gap),
    };
    let bounds = Rect::from_min_size(origin, size);
    screen.contains_rect(bounds).then_some(bounds)
}

fn light_group(
    panel: Rect, occupied: Rect, screen: Rect, dock: Dock, form: Form, unread: bool, privacy: u8,
) -> [Option<Light>; 4] {
    let mut dots = [None; 4];
    let active = |kind: IndicatorKind| match kind {
        IndicatorKind::Unread => unread,
        IndicatorKind::Camera => privacy & CAMERA != 0,
        IndicatorKind::Microphone => privacy & MICROPHONE != 0,
        IndicatorKind::Location => privacy & LOCATION != 0,
    };
    let n = IndicatorKind::HORIZONTAL.into_iter().filter(|kind| active(*kind)).count();
    if n == 0 {
        return dots;
    }
    let (diameter, step, gap) = match form {
        Form::Strip => (5.0, 8.0, 5.0),
        Form::Capsule => (7.0, 12.0, 10.0),
        Form::Card => (7.0, 12.0, 12.0),
    };
    let side = dock.is_side() && form != Form::Card;
    let edges = if side {
        [Dock::Top, Dock::Bottom, Dock::Right, Dock::Left]
    } else if dock == Dock::Bottom {
        [Dock::Left, Dock::Right, Dock::Top, Dock::Bottom]
    } else {
        [Dock::Left, Dock::Right, Dock::Bottom, Dock::Top]
    };
    let mut center = panel.center();
    if form == Form::Card {
        center.y -= 8.0;
    }
    let vertical = side || form == Form::Card;
    let span = diameter + (n - 1) as f32 * step;
    // Only rotate the group if even moving the intact row/column cannot fit it.
    for column in [vertical, !vertical] {
        let size = if column { egui::vec2(diameter, span) } else { egui::vec2(span, diameter) };
        if let Some(group) = edges.iter().find_map(|&edge| beside(edge, occupied, screen, center, size, gap)) {
            let order = if column { IndicatorKind::VERTICAL } else { IndicatorKind::HORIZONTAL };
            let start = group.min + Vec2::splat(diameter * 0.5);
            let stride = if column { egui::vec2(0.0, step) } else { egui::vec2(step, 0.0) };
            for (i, kind) in order.into_iter().filter(|kind| active(*kind)).enumerate() {
                dots[i] = Some(Light { kind, bounds: Rect::from_center_size(start + stride * i as f32, Vec2::splat(diameter)) });
            }
            break;
        }
    }
    dots
}

#[derive(Clone, Copy)]
struct Rail {
    start: Pos2,
    direction: Vec2,
}

impl Rail {
    fn capacity(self, centers: Rect, step: f32) -> usize {
        if !centers.contains(self.start) {
            return 0;
        }
        let remaining = if self.direction.x > 0.0 { centers.right() - self.start.x }
            else if self.direction.x < 0.0 { self.start.x - centers.left() }
            else if self.direction.y > 0.0 { centers.bottom() - self.start.y }
            else { self.start.y - centers.top() };
        (remaining / step).floor() as usize + 1
    }
}

fn source_group(
    panel: Rect, occupied: Rect, screen: Rect, dock: Dock, form: Form, amount: f32, n: usize,
) -> Vec<Circle> {
    if n == 0 || form == Form::Strip || amount < 0.045 {
        return Vec::new();
    }
    let (diameter, gap) = if form == Form::Card { (28.0, 6.0) } else { ((panel.width().min(panel.height()) - 4.).clamp(2., 26.), 12.) };
    let radius = diameter * 0.5;
    let centers = screen.shrink(radius);
    if centers.width() < 0.0 || centers.height() < 0.0 {
        return Vec::new();
    }
    let right = occupied.right() + gap + radius;
    let left = occupied.left() - gap - radius;
    let below = occupied.bottom() + gap + radius;
    let above = occupied.top() - gap - radius;
    let mid = centers.clamp(panel.center());
    let inset = centers.clamp(panel.min + egui::vec2(radius, radius + 4.0));
    let rightward = |x, y| Rail { start: egui::pos2(x,y), direction: Vec2::RIGHT };
    let leftward = |x, y| Rail { start: egui::pos2(x,y), direction: Vec2::LEFT };
    let downward = |x, y| Rail { start: egui::pos2(x,y), direction: Vec2::DOWN };
    let upward = |x, y| Rail { start: egui::pos2(x,y), direction: Vec2::UP };
    let (inward, outward) = if dock == Dock::Right { (left, right) } else { (right, left) };
    let (free, opposite) = if dock == Dock::Bottom { (above, below) } else { (below, above) };
    let columns = [downward(inward, inset.y), downward(outward, inset.y)];
    let rows = [rightward(inset.x, free), rightward(inset.x, opposite)];
    let (preferred, fallback) = if form == Form::Card {
        (columns, rows)
    } else if dock.is_side() {
        ([downward(mid.x, below), upward(mid.x, above)], columns)
    } else {
        ([rightward(right, mid.y), leftward(left, mid.y)], rows)
    };
    let step = diameter + 10.0;
    for [first, second] in [preferred, fallback] {
        let room = first.capacity(centers, step);
        let other = second.capacity(centers, step);
        let (rail, capacity) = if room >= n || room >= other { (first, room) } else { (second, other) };
        if capacity > 0 {
            let count = n.min(capacity);
            return (0..count).map(|index| Circle {
                index,
                bounds: Rect::from_center_size(rail.start + rail.direction * (index as f32 * step), Vec2::splat(diameter * amount.clamp(0.0, 1.0))),
                overflow: count < n && index + 1 == count,
            }).collect();
        }
    }
    Vec::new()
}

pub(crate) fn layout(
    panel: Rect, occupied: Rect, screen: Rect, dock: Dock, form: Form,
    unread: bool, privacy: u8, amount: f32, n: usize,
) -> Layout {
    if !screen.is_positive() || !panel.is_positive() {
        return Layout::default();
    }
    let screen = screen.shrink(0.5);
    let dots = light_group(panel, occupied, screen, dock, form, unread, privacy);
    // A corner can move both groups to the same side. Reserve the actual dot group before
    // placing any source circles, including the final overflow control.
    let clear = dots.iter().flatten().fold(occupied, |rect, dot| rect.union(dot.bounds));
    Layout { dots, sources: source_group(panel, clear, screen, dock, form, amount, n) }
}

pub(crate) fn paint_lights(
    ui: &egui::Ui, painter: &egui::Painter, geometry: &Layout,
    colors: IndicatorColors, cursor: Option<Pos2>, contrast: Option<Color32>,
) {
    let mut hovered = None;
    for light in geometry.lights() {
        let fill = colors.color(light.kind);
        // Distinguish even a very dark custom dot from the background.
        let rim = contrast.unwrap_or_else(|| if (u16::from(fill.r()) + u16::from(fill.g()) + u16::from(fill.b())) < 240 {
            Color32::from_white_alpha(176)
        } else {
            Color32::from_black_alpha(138)
        });
        painter.circle(light.bounds.center(), light.bounds.width() * 0.5 - 0.35, fill, Stroke::new(0.7, rim));
        let id = ui.id().with(("activity-light", light.kind));
        let response = ui.interact(light.bounds, id, egui::Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, light.kind.active_label()));
        if cursor.is_some_and(|pos| contains(light.bounds, pos)) {
            hovered = Some((id, light));
        }
    }
    // The dots deliberately let clicks reach the desktop, so egui may not receive a
    // pointer event there. Use the same sampled desktop pointer that wakes the island.
    let key = ui.id().with("activity-light-hover");
    if let Some((id, light)) = hovered {
        let now = ui.input(|i| i.time);
        let since = ui.ctx().data_mut(|data| {
            let hover = data.get_temp_mut_or_insert_with(key, || (id, now));
            if hover.0 != id { *hover = (id, now); }
            hover.1
        });
        let remaining = f64::from(ui.style().interaction.tooltip_delay) - (now - since);
        if remaining > 0.0 {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(remaining));
        } else {
            egui::show_tooltip_for(ui.ctx(), ui.layer_id(), id, &light.bounds, |ui| ui.label(light.kind.active_label()));
        }
    } else {
        ui.ctx().data_mut(|data| data.remove::<(egui::Id, f64)>(key));
    }
}

impl App {
    pub(crate) fn paint_source_circles(&mut self, ui: &egui::Ui, circles: &[Circle], sources: &[SourceBadge], light: bool) {
        for circle in circles {
            let r = circle.bounds;
            let source = &sources[circle.index];
            let Some(message) = source.message(&self.desk) else { continue; };
            let mid = r.center();
            let radius = r.width() * 0.5;
            let remaining = sources.len() - circle.index;
            let label = if circle.overflow {
                crate::tr!("另有 {} 个未读来源", "{} more unread sources"; remaining)
            } else {
                crate::tr!("{} · {} 条未读", "{} · {} unread"; message.source, source.count)
            };
            let button = ui.interact(r, ui.id().with(("source-circle", message.source_key())), egui::Sense::click());
            button.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
            let hovering = button.hover_pos().is_some_and(|p| contains(r, p));
            let fill = if light { Color32::from_rgba_unmultiplied(247,248,250,244) } else { Color32::from_rgba_unmultiplied(25,28,32,243) };
            // A single antialiased silhouette avoids a bright one-pixel ring around the icon.
            ui.painter().circle_filled(mid, radius, fill);
            if hovering { ui.painter().circle_filled(mid, (radius-1.).max(0.), if light { Color32::from_black_alpha(10) } else {Color32::from_white_alpha(12)}); }
            let card = Card::new(ui, mid, r).scaled(0.0, 0.0, r.width()/30.0);
            let ink = if light { Color32::from_gray(43) } else { Color32::from_gray(237) };
            if circle.overflow {
                card.centered_text(0.0,0.0,&format!("+{remaining}"),11.0,crate::theme::W::Bold,ink,crate::paint::H::Center);
            } else if let Some(icon) = crate::message_source::message_source(message).or_else(|| {
                (message.source.contains("邮件") || message.source.as_bytes().windows(7).any(|w|w.eq_ignore_ascii_case(b"outlook"))).then_some(Source::Mail)
            }) {
                icon.draw(&card, 0.0, 0.0, 18.0);
            } else {
                let initial = message.source.trim().chars().next().unwrap_or('•').to_string();
                card.centered_text(0.0,0.0,&initial,12.5,crate::theme::W::Bold,ink,crate::paint::H::Center);
            }
            if button.clicked() && button.interact_pointer_pos().is_none_or(|p| contains(r,p)) {
                self.dabai.peek = None;
                self.desk.message_focus = None;
                if circle.overflow {
                    self.desk.view = crate::capsule_desk::View::Messages;
                    self.desk.selected = None;
                    self.desk.source = None;
                    self.desk.overflow = false;
                } else {
                    self.desk.select_message(source.latest);
                    self.desk.mark_read(source.latest);
                }
                self.reveal_unread();
            }
            button.on_hover_text(label);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchored_groups_stay_separate_at_monitor_edges_and_fractional_dpi() {
        for pixel_scale in [1.0, 1.25, 1.5, 2.0] {
            let origin=egui::pos2(7.0/pixel_scale,13.0/pixel_scale);
            let screen=Rect::from_min_size(origin,egui::vec2(1070.0,780.0)/pixel_scale);
            for dock in [Dock::Top,Dock::Bottom,Dock::Left,Dock::Right] {
                for form in [Form::Strip,Form::Capsule,Form::Card] {
                    let size=match (form,dock.is_side()) {
                        (Form::Strip,false)=>egui::vec2(44.0,4.5), (Form::Strip,true)=>egui::vec2(4.5,44.0),
                        (Form::Capsule,false)=>egui::vec2(399.0,30.0), (Form::Capsule,true)=>egui::vec2(36.0,260.0),
                        (Form::Card,_)=>egui::vec2(419.0,186.0),
                    };
                    for position in [0.0,0.5,1.0] {
                        let travel=screen.size()-size;
                        let inset=match dock {
                            Dock::Top=>egui::vec2(travel.x*position,3.0),
                            Dock::Bottom=>egui::vec2(travel.x*position,travel.y-3.0),
                            Dock::Left=>egui::vec2(3.0,travel.y*position),
                            Dock::Right=>egui::vec2(travel.x-3.0,travel.y*position),
                        };
                        let panel=Rect::from_min_size(screen.min+inset,size);
                        let result=layout(panel,panel,screen,dock,form,true,CAMERA|MICROPHONE|LOCATION,1.0,20);
                        assert_eq!(result.lights().count(),4);
                        let mut rects=vec![panel];
                        for bounds in result.lights().map(|l|l.bounds).chain(result.sources.iter().map(|s|s.bounds)){
                            assert!(screen.contains_rect(bounds),"{dock:?} {form:?} {position} {pixel_scale}: {bounds:?}");
                            assert!(rects.iter().all(|&other|!other.intersects(bounds)));
                            rects.push(bounds);
                        }
                        if form==Form::Strip {
                            assert!(result.sources.is_empty());
                        } else {
                            let last=result.sources.last().expect("one full-size source must fit here");
                            assert_eq!(last.overflow,result.sources.len()<20);
                            assert!(result.sources.iter().take(last.index).all(|s|!s.overflow));
                            assert!(contains(last.bounds,last.bounds.center()));
                            assert!(!contains(last.bounds,last.bounds.min));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn overlay_obstacles_and_tiny_screens_never_receive_offscreen_badges() {
        let screen=Rect::from_min_size(Pos2::ZERO,egui::vec2(360.0,270.0));
        let panel=Rect::from_min_size(egui::pos2(0.0,5.0),egui::vec2(327.0,145.0));
        let occupied=panel.union(Rect::from_min_size(egui::pos2(330.0,7.0),egui::vec2(28.0,33.0)));
        let result=layout(panel,occupied,screen,Dock::Top,Form::Card,true,7,1.0,28);
        assert_eq!(result.lights().count(),4);
        assert!(result.sources.last().unwrap().overflow);
        for source in &result.sources {
            assert!(screen.contains_rect(source.bounds));
            assert!(!occupied.intersects(source.bounds));
            assert!(result.lights().all(|light|!light.bounds.intersects(source.bounds)));
        }
        let tiny=Rect::from_min_size(Pos2::ZERO,egui::vec2(4.0,4.0));
        let constrained=layout(tiny,tiny,tiny,Dock::Right,Form::Card,true,7,1.0,8);
        assert_eq!(constrained.lights().count(),0);
        assert!(constrained.sources.is_empty());
    }
}
