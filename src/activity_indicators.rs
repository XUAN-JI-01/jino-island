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
    reveal:f32,
    opacity:f32,
    retiring:bool,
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

#[derive(Default)]
pub(crate) struct Intro([Option<f64>;3], [Option<(f64,f32,f32)>;3], [f32;3], [f32;3]);
impl Intro {
    fn sample(&mut self,bits:u8,now:f64)->[f32;3]{
        std::array::from_fn(|i|{
            if bits & [CAMERA,MICROPHONE,LOCATION][i]==0 {
                self.0[i]=None;
                return 0.;
            }
            let age=(now-*self.0[i].get_or_insert(now)).max(0.);
            let t=((age-1.)/0.48).clamp(0.,1.) as f32;
            1.-t*t*(3.-2.*t)
        })
    }
    pub(crate) fn update(&mut self,ui:&egui::Ui,bits:u8,now:f64,quiet:bool)->(u8,[f32;3]){
        let motion=crate::bar_layout::animations_enabled() && ui.style().animation_time>0.;
        if quiet {*self=Self::default();return (0,[0.;3]);}
        let mut mask=bits;
        let mut values=self.sample(bits,now);
        for (i,flag) in [CAMERA,MICROPHONE,LOCATION].into_iter().enumerate(){
            if let Some(start)=self.0[i] {
                let age=(now-start).max(0.);
                let base=self.2[i];self.1[i]=None;
                let fade=crate::anim::smoothstep(0.,0.26,age as f32);
                self.2[i]=if motion{base.max(fade)}else{1.};
                if !motion {values[i]=0.;}
                else if motion && (age<0.26 || (1.0..1.48).contains(&age)) {ui.ctx().request_repaint();}
                else if age<1. {ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(1.-age));}

            } else if motion && self.2[i]>0. {
                let (start,size,alpha)=*self.1[i].get_or_insert((now,self.3[i],self.2[i]));
                let elapsed=(now-start) as f32;
                values[i]=size*(1.-crate::anim::smoothstep(0.,0.25,elapsed));
                self.2[i]=alpha*(1.-crate::anim::smoothstep(0.09,0.42,elapsed));
                if self.2[i]>0.001 {mask|=flag;ui.ctx().request_repaint();}else{self.1[i]=None;self.2[i]=0.;}
            } else {self.2[i]=0.;self.1[i]=None;}
        }
        self.3=values;
        (mask,values)
    }
    pub(crate) fn apply(&self,layout:&mut Layout,now:f64){
        for light in layout.dots.iter_mut().flatten(){
            let i=match light.kind{IndicatorKind::Camera=>0,IndicatorKind::Microphone=>1,IndicatorKind::Location=>2,_=>continue};
            light.opacity=self.2[i];
            if let Some((start,_,_))=self.1[i]{
                light.retiring=true;
                let shrink=1.-0.83*crate::anim::smoothstep(0.,0.36,(now-start) as f32);
                light.bounds=Rect::from_center_size(light.bounds.center(),light.bounds.size()*shrink);
            }
        }
    }
}

fn light_group(
    panel: Rect, occupied: Rect, screen: Rect, dock: Dock, form: Form, unread: bool, privacy: u8, intro:[f32;3],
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
    let max_size=match form {
        Form::Strip=>22.,
        Form::Capsule=>panel.width().min(panel.height()).clamp(18.,52.),
        Form::Card=>crate::app::BAR_H,
    };
    let factor=|k|match k{
        IndicatorKind::Unread=>0.,
        IndicatorKind::Camera=>intro[0],
        IndicatorKind::Microphone=>intro[1],
        IndicatorKind::Location=>intro[2],
    };
    // Allocate each permission independently. If space is tight fall back to
    // the original dots before sacrificing a signal or covering another badge.
    for scale in [1.,0.62,0.] {
        let size_of=|kind|diameter+(max_size-diameter)*factor(kind)*scale;
        let sizes=IndicatorKind::HORIZONTAL.into_iter().filter(|k|active(*k)).map(size_of);
        let span=sizes.clone().sum::<f32>()+(n-1) as f32*(step-diameter);
        let thick=sizes.fold(diameter,f32::max);
        for column in [vertical,!vertical] {
            let size=if column{egui::vec2(thick,span)}else{egui::vec2(span,thick)};
            let Some(group)=edges.iter().find_map(|&edge|beside(edge,occupied,screen,center,size,gap)) else{continue};
            let order=if column{IndicatorKind::VERTICAL}else{IndicatorKind::HORIZONTAL};
            let mut offset=0.;
            for (i,kind) in order.into_iter().filter(|k|active(*k)).enumerate(){
                let d=size_of(kind);
                let mid=offset+d*0.5;
                let at=if column {egui::pos2(group.center().x,group.top()+mid)}else{egui::pos2(group.left()+mid,group.center().y)};
                dots[i]=Some(Light{kind,opacity:1.,retiring:false,bounds:Rect::from_center_size(at,Vec2::splat(d)),reveal:if scale>0.{factor(kind)}else{0.}});
                offset+=d+step-diameter;
            }
            return dots;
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

#[cfg(test)]
pub(crate) fn layout(panel:Rect,occupied:Rect,screen:Rect,dock:Dock,form:Form,unread:bool,privacy:u8,amount:f32,n:usize)->Layout {
    arrange(panel,occupied,screen,dock,form,unread,privacy,amount,n,[0.;3])
}

pub(crate) fn arrange(
    panel: Rect, occupied: Rect, screen: Rect, dock: Dock, form: Form,
    unread: bool, privacy: u8, amount: f32, n: usize, intro:[f32;3],
) -> Layout {
    if !screen.is_positive() || !panel.is_positive() {
        return Layout::default();
    }
    let screen = screen.shrink(0.5);
    let dots = light_group(panel, occupied, screen, dock, form, unread, privacy,intro);
    // A corner can move both groups to the same side. Reserve the actual dot group before
    // placing any source circles, including the final overflow control.
    let clear = dots.iter().flatten().fold(occupied, |rect, dot| rect.union(dot.bounds));
    Layout { dots, sources: source_group(panel, clear, screen, dock, form, amount, n) }
}

fn symbol(p:&egui::Painter, light:Light){
    use egui::{vec2,Shape};
    let c=light.bounds.center();
    let s=light.bounds.width()/32.;
    let v=|x,y|c+vec2(x,y)*s;
    let alpha=light.opacity*((light.reveal-0.2)/0.72).clamp(0.,1.);
    let ink=crate::paint::alpha(Color32::WHITE,alpha);
    match light.kind {
        IndicatorKind::Location=>{
            let tip=v(8.,-8.);
            let base=v(-1.,1.);
            for end in [v(-9.,-1.),v(1.,9.)]{
                p.add(Shape::convex_polygon(vec![tip,end,base],ink,Stroke::NONE));
            }
        }
        IndicatorKind::Camera=>{
            p.rect_filled(Rect::from_center_size(v(-2.,0.),vec2(12.,12.)*s),s*3.,ink);
            p.add(Shape::convex_polygon(vec![v(5.5,-2.),v(9.,-5.),v(9.,5.),v(5.5,2.)],ink,Stroke::NONE));
        }
        IndicatorKind::Microphone=>{
            p.rect_filled(Rect::from_center_size(v(0.,-3.),vec2(6.6,11.)*s),4.*s,ink);
            let arc=(0..=24).map(|i|{let a=i as f32*std::f32::consts::PI/24.;v(-6.*a.cos(),-1.+6.*a.sin())}).collect();
            p.add(Shape::line(arc,Stroke::new(1.9*s,ink)));
            p.line_segment([v(0.,5.),v(0.,9.)],Stroke::new(2.*s,ink));
        }
        IndicatorKind::Unread=>{}
    }
}
#[test]
fn permission_intro_does_not_replay_or_shrink_other_lights(){
    let mut i=Intro::default();
    assert_eq!(i.sample(LOCATION,0.),[0.,0.,1.]);
    assert_eq!(i.sample(LOCATION,0.99),[0.,0.,1.]);
    let v=i.sample(LOCATION|MICROPHONE,1.24);
    assert!((v[2]-0.5).abs()<0.001 && v[1]==1.);
    assert_eq!(i.sample(LOCATION,2.),[0.;3]);
    assert_eq!(i.sample(0,3.),[0.;3]);
    assert_eq!(i.sample(LOCATION,3.1),[0.,0.,1.]);
    let screen=Rect::from_min_size(Pos2::ZERO,egui::vec2(600.,180.));
    for dock in [Dock::Top,Dock::Left,Dock::Bottom,Dock::Right]{
        for x in [60.,300.,540.] {
            let panel=Rect::from_center_size(egui::pos2(x,26.),egui::vec2(110.,36.));
            let view=arrange(panel,panel,screen,dock,Form::Capsule,true,7,1.,3,[1.,0.45,1.]);
            assert_eq!(view.lights().count(),4);
            for (i,l) in view.lights().enumerate(){
                if x==300. && l.kind==IndicatorKind::Location {assert_eq!(l.bounds.width(),36.);}
                assert!(screen.contains_rect(l.bounds) && !panel.intersects(l.bounds));
                assert!(view.lights().skip(i+1).all(|r|!r.bounds.intersects(l.bounds)));
                assert!(view.sources.iter().all(|r|!r.bounds.intersects(l.bounds)));
            }
        }
    }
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
        let fade=light.opacity;
        let r=(light.bounds.width()*0.5-0.35).max(0.);
        if fade<1. && !light.retiring {
            for i in 1..=4 {painter.circle_filled(light.bounds.center(),r+(1.-fade)*i as f32*1.4,crate::paint::alpha(fill,0.12*fade*(1.-fade)));}
        }
        painter.circle(light.bounds.center(),r,crate::paint::alpha(fill,fade),Stroke::new(0.7,crate::paint::alpha(rim,fade)));
        if light.reveal>0.2 {symbol(painter,*light);}
        if light.retiring || fade<0.03 {continue;}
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

#[cfg(all(test,windows,feature="sdk-material"))]
#[test]
fn privacy_intro_frames() {
    let ctx=egui::Context::default();
    let mut raster=crate::preview_raster::Raster::new(304,104);
    let screen=Rect::from_min_size(Pos2::ZERO,egui::vec2(152.,52.));
    let panel=Rect::from_min_size(egui::pos2(130.,11.),egui::vec2(214.,30.));
    for (i,t) in [1.,0.5,0.].into_iter().enumerate() {
        let geo=arrange(panel,panel,screen,Dock::Top,Form::Capsule,false,LOCATION|MICROPHONE|CAMERA,1.,0,[t;3]);
        assert_eq!(geo.lights().count(),3);
        let mut raw=egui::RawInput{screen_rect:Some(screen),..Default::default()};
        raw.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point=Some(2.);
        let out=ctx.run(raw,|ctx|{
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx,|ui|{
                ui.painter().rect_filled(panel,15.,Color32::BLACK);
                paint_lights(ui,ui.painter(),&geo,Default::default(),None,None);
            });
        });
        if let Some(dir)=std::env::var_os("CAPSULE_DESK_SHOTS") {
            raster.update_textures(&out.textures_delta);
            raster.buf.fill([0.20,0.24,0.32,1.]);
            raster.draw(&ctx.tessellate(out.shapes,out.pixels_per_point),out.pixels_per_point);
            if i==0 {
                for light in geo.lights() {
                    let area=light.bounds.shrink(3.);
                    let white=raster.buf.iter().enumerate().filter(|(i,px)|{
                        area.contains(egui::pos2((*i%raster.w) as f32/2.,(*i/raster.w) as f32/2.)) &&
                            px[0]>0.98 && px[1]>0.98 && px[2]>0.98
                    }).count();
                    assert!(white>12,"every privacy symbol needs a white core");
                }
            }
            let mut rgba=Vec::new();
            raster.to_rgba8(&mut rgba);
            image::save_buffer(std::path::Path::new(&dir).join(format!("privacy-{i}.png")),&rgba,raster.w as u32,raster.h as u32,image::ColorType::Rgba8).unwrap();
            raster.free_textures(&out.textures_delta);
        }
    }
}

#[test]
fn privacy_fades_holds_then_retires_even_after_a_quick_restart(){
    let mut intro=Intro::default();
    let ctx=egui::Context::default();
    let _=ctx.run(Default::default(),|ctx|{
        egui::CentralPanel::default().show(ctx,|ui|{
            for (t,flag) in [(0.,true),(0.13,true),(0.6,true),(1.6,true),(1.7,false),(1.9,false),(1.91,true),(1.93,true),(2.4,false),(3.,false)]{
                let prev=intro.2[0];
                let (mask,values)=intro.update(ui,if flag{CAMERA}else{0},t,false);
                if t==0.13 {assert!((0.3..0.7).contains(&intro.2[0]));}
                if t==0.6 {assert_eq!((values[0],intro.2[0]),(1.,1.));}
                if t==1.6 {assert_eq!(values[0],0.);}
                if t==1.9 {assert!(mask!=0 && intro.2[0]<prev);}
                if t==1.93 {assert!(intro.2[0]>=prev);}
                if t==3. {assert_eq!((mask,intro.2[0]),(0,0.));}
            }
        });
    });
}
