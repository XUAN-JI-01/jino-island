use super::*;
use crate::extras::{
    setting_row, settings_card, settings_hint, settings_label, settings_segmented,
};
use egui::{Align2, CursorIcon, Sense};

pub(super) fn ink_text(ui: &Ui, at: egui::Pos2, s: &str, size: f32, color: Color32, w: W) {
    let g = ui
        .painter()
        .layout_job(crate::paint::island_text(s, size, color, w));
    ui.painter()
        .galley(at - g.mesh_bounds.center().to_vec2(), g, color);
}
// Only scale painted ink. Pointer, wheel and focus regions keep their full cell.
fn glyph_weight(cmd: &Action) -> f32 {
    match cmd {
        Action::Start | Action::Search | Action::Tasks | Action::Desktop => 1.,
        Action::Input | Action::Power => 0.95,
        Action::Performance => 0.76,
        Action::Music | Action::Files => 0.82,
        _ => 0.88,
    }
}

fn divider(ui:&Ui,x:f32,y:f32,ink:Color32,z:f32){
    let p=ui.painter();
    let h=0.23 * 60. * z;
    let px=1./p.pixels_per_point();
    let axis=(x/px).floor()*px+px*0.5;
    p.vline(axis-px, y-h..=y+h,(px,Color32::from_black_alpha(52)));
    p.vline(axis,y-h..=y+h,(px,crate::paint::alpha(ink,0.38)));
}
fn badge(ui:&Ui,center:egui::Pos2,n:usize,z:f32,color:Color32) -> Rect {
    let label=if n>99{"99+".to_owned()}else{n.to_string()};
    let text=ui.painter().layout_job(crate::paint::island_text(&label,10.*z,Color32::WHITE,W::Bold));
    let rect=Rect::from_center_size(center,vec2((text.mesh_bounds.width()+7.*z).max(17.*z),17.*z));
    ui.painter().rect_filled(rect,9.*z,color);
    ui.painter().galley(center-text.mesh_bounds.center().to_vec2(),text,Color32::WHITE);
    rect
}
fn hint(ui:&Ui,b:Rect,anchor:Rect,top:bool,name:&str,ink:Color32,z:f32)->Rect{
    let p=ui.painter();
    let mut job=crate::paint::island_text(name,12.*z,ink,W::Semibold);
    job.wrap=egui::text::TextWrapping::truncate_at_width((b.width()-34.*z).min(200.*z));
    let g=p.layout_job(job);
    let width=(g.mesh_bounds.width()+24.*z).min(b.width()-4.);
    let x=anchor.center().x.clamp(b.left()+width*0.5,b.right()-width*0.5);
    let sign=if top{1.}else{-1.};
    let y=if top{anchor.bottom().max(b.bottom())}else{anchor.top().min(b.top())};
    let center=pos2(x,y+sign*26.*z);
    let r=Rect::from_center_size(center,vec2(width,28.*z));
    let fill=if ink.r()>135 {Color32::from_rgba_unmultiplied(32,36,45,243)}else{Color32::from_rgba_unmultiplied(245,248,255,246)};
    for i in 1..=4{p.rect_filled(r.expand(i as f32*z).translate(vec2(0.,1.)),16.*z,Color32::from_black_alpha(11));}
    p.rect_filled(r,14.*z,fill);
    p.rect_stroke(r,14.*z,(1./p.pixels_per_point(),crate::paint::alpha(ink,0.30)),egui::StrokeKind::Inside);
    let pad=(12.*z).min(r.width()*0.49);
    let ax=anchor.center().x.clamp(r.left()+pad,r.right()-pad);
    let tip=pos2(ax,y+sign*7.*z);
    p.add(egui::Shape::convex_polygon(vec![tip,tip+vec2(6.,sign*7.)*z,tip+vec2(-6.,sign*7.)*z],fill,egui::Stroke::NONE));
    p.galley(center-g.mesh_bounds.center().to_vec2(),g,ink);
    r.expand(6.*z)
}
// Windows sometimes returns the blank-document icon for these launch stubs.
// Windows may resolve packaged application stubs to a generic document.
pub(crate) fn is_system_stub(path: &Path) -> bool {
    path.parent().and_then(Path::file_name).is_some_and(|s| s.eq_ignore_ascii_case("System32"))
        && path.file_name().is_some_and(|s| s.eq_ignore_ascii_case("calc.exe") || s.eq_ignore_ascii_case("notepad.exe"))
}

pub(crate) fn system_stub(ui:&Ui,icon:Rect,path:&Path)->bool{
    if is_system_stub(path) {
        placeholder(ui,icon,path);
        return true;
    }
    false
}
fn placeholder(ui:&Ui,icon:Rect,path:&Path){
    let name=path.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
    let (key,tint)=match name.as_str(){
        "explorer"=>("folder-input",[242,164,46]), "calc"=>("calculator",[58,142,237]),
        "notepad"=>("notebook-pen",[61,166,224]),"mstsc"=>("panels-top-left",[132,104,235]),
        "taskmgr"=>("activity",[44,173,151]),_=>("panels-top-left",[99,128,183])};
    ui.painter().rect_filled(icon,icon.width()*0.225,Color32::from_rgb(tint[0],tint[1],tint[2]));
    visual::glyph(ui,key,icon.shrink(icon.width()*0.19),Color32::WHITE);
}
// Use the same silhouette at rest, during folding and in the settings preview.
pub(super) fn paint_capsule(ui: &Ui, b: Rect, look: Look) -> (Color32, Color32) {
    paint_surface(ui, b, look, b.height().min(b.width()) * 0.5)
}
pub(super) fn paint_surface(ui: &Ui, b: Rect, look: Look, radius: f32) -> (Color32, Color32) {
    let p = ui.painter();
    let dark = look.dark || look.festival;
    let contrast = crate::settings_theme::windows_colors(ui.ctx()).contrast;
    let ink = contrast.map_or(
        if dark {
            Color32::WHITE
        } else {
            Color32::from_rgb(19, 30, 51)
        },
        |c| c.text,
    );
    let accent = contrast.map_or(
        if look.festival {
            Color32::from_rgb(255, 217, 129)
        } else {
            crate::settings_theme::windows_colors(ui.ctx()).accent(dark)
        },
        |c| c.highlight,
    );
    if let Some(c) = contrast {
        p.rect(b, radius, c.surface, (1., ink), egui::StrokeKind::Inside);
    } else {
        look.paint(p, b, radius);
    }
    (ink, accent)
}
impl Runtime {
    pub(super) fn profile(&mut self,ui:&Ui,l:Layout)->crate::app::Contour {
        let now=ui.input(|i|i.time);
        self.wave=self.wave.filter(|w|self.drag.is_none() && w.running(now)
            && (self.offset..self.offset+l.slots).contains(&w.slot)
            && self.items.get(w.slot).is_some_and(|item|ui.id().with(("dock-app",&item.app.target))==w.id));
        let wave=self.wave.map(|w|(w.slot-self.offset,w.amplitude(now)));
        l.stretch.contour(!self.top_edge,l.liquid,wave)
    }
    pub(super) fn draw(
        &mut self,
        ui: &Ui,
        b: Rect,
        l: Layout,
        colors: (Color32, Color32),
        active: isize,
        time: &str,
        timer: bool,
        live: bool,
    ) -> Option<Action> {
        let p = ui.painter();
        let (ink, accent) = colors;
        let motion = live && crate::bar_layout::animations_enabled() && ui.style().animation_time > 0.;
        let pointer = self.local_pointer.or_else(||ui.input(|i| i.pointer.hover_pos()))
            .filter(|v| live && b.expand2(vec2(0.,10.*l.zoom)).contains(*v));
        let z=l.zoom;
        if !motion {self.wave=None;}
        let profile=self.profile(ui,l);
        if live && crate::settings_theme::windows_colors(ui.ctx()).contrast.is_none() {
            visual::bar_light_on(ui,p,b,pointer,accent,motion,profile);
        }
        let sign=if self.top_edge{-1.}else{1.};
        let y=b.center().y;
        let now=ui.input(|i|i.time);
        let mut tip:Option<(String,Rect)>=None;
        let mut spill=Rect::NOTHING;
        let wheel=ui.input(|i|i.raw_scroll_delta.y);
        let on_meter=pointer.is_some_and(|p|[6,7,12].iter().any(|&i|l.keys[i]>0. && (p.x-b.left()-l.stretch.local(l.keys[i])).abs()<0.5*Layout::key_width(i,l.native_dock)*z));
        let at = |x: f32| pos2(b.left() + l.stretch.local(x), y);
        let box_at = |x: f32, w: f32| Rect::from_min_max(
            pos2(at(x - w * 0.5).x, b.top() + 3. * z),
            pos2(at(x + w * 0.5).x, b.bottom() - 3. * z),
        );
        let mut action = None;
        self.lifts.begin();
        let mut control = |x: f32, width: f32, cmd: Action, label: &str| {
            let id = ui.id().with(("system", std::mem::discriminant(&cmd)));
            let r = box_at(x, width*z);
            let resp = ui.interact(r, id, if live { Sense::click() } else { Sense::hover() });
            let distance=pointer.map_or(2.,|pt|((pt.x-r.center().x)/(width*z)).abs());
            let weight=if resp.is_pointer_button_down_on(){-0.28}
                else if live && resp.hovered(){1.}
                else{(1.-distance*0.8).max(0.).powi(2)};
            let value=self.lifts.sample(id,weight,now,motion).clamp(-0.45,1.10);
            let c = pos2(r.center().x,y)-vec2(0.,sign*value*3.5*z);
            let strength=if matches!(cmd,Action::Power|Action::Desktop){0.06}else{0.16};
            let scale=z * glyph_weight(&cmd) * (1. + strength * value);
            let label=if l.native_dock && matches!(cmd,Action::Volume|Action::Network|Action::Performance){
                crate::tr!("控制中心","Control Center")
            }else{label};
            if l.native_dock && cmd==Action::Start {
                let d=(42.+4.*value)*z;
                let tile=Rect::from_center_size(c,Vec2::splat(d));
                p.rect_filled(tile,d*0.255,crate::paint::alpha(ink,0.14+value*0.06));
                p.rect_stroke(tile,d*0.255,(z,crate::paint::alpha(ink,0.22)),egui::StrokeKind::Inside);
                for i in -1..=1 {for j in -1..=1 {
                    let pt=c+vec2(i as f32,j as f32)*(d*0.22);
                    p.circle_filled(pt,d*0.066,ink);
                }}
            }else{system_glyph(ui,c,&cmd,&self.status,ink,accent,scale,
                live && self.meter.is_some_and(|m| m.2.elapsed().as_millis()<120));}
            if cmd==Action::Notifications && self.status.notices>0{
                badge(ui,c+vec2(8.,-10.)*z,self.status.notices,z*0.80,Color32::from_rgb(12,128,240));
            }
            if live && resp.hovered(){
                tip=Some((label.to_owned(),r));
                if (matches!(cmd,Action::Performance|Action::Music) || (l.native_dock && cmd==Action::Volume)) && wheel.abs()>0.01 {
                    let player=cmd==Action::Music && self.status.music_volume.is_some();
                    if let Some(n)=if player{self.status.music_volume}else{self.status.volume.map(|v|v.0)}{
                        let prev=self.wheel_level.filter(|(_,t)|t.elapsed().as_millis()<550).map_or(n,|p|p.0);
                        let next=(prev as i32+if wheel>0.{2}else{-2}).clamp(0,100) as u32;
                        self.wheel_level=Some((next,Instant::now()));
                        self.meter=Some((false,next,Instant::now()));
                        action=Some(if player{Action::PlayerVolume(next)}else{Action::SetVolume(next)});
                    }
                }
            }
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, live, label));
            if live && resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                action = Some(cmd);
            }
        };
        for (i,cmd,label) in dock_buttons(){
            if l.keys[i]>0. {control(l.keys[i],Layout::key_width(i,l.native_dock),cmd,label);}
        }

        drop(control);
        let n = self.items.len();
        let max_offset = n.saturating_sub(l.slots);
        self.offset = self.offset.min(max_offset);
        let mut start = l.left;
        if l.overflow {
            let wheel = ui.input(|i| i.raw_scroll_delta.y + i.raw_scroll_delta.x);
            if live && self.drag.is_none() && !on_meter && ui.rect_contains_pointer(b) && wheel.abs() > 0.1 {
                self.offset = self
                    .offset
                    .saturating_add_signed(if wheel < 0. { 1 } else { -1 })
                    .min(max_offset);
            }
            for (x, forward) in [
                (start + 10.*z, false),
                (start + 31.*z + l.pitch * l.slots as f32, true),
            ] {
                let r = box_at(x, 20.*z);
                p.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    if forward { "›" } else { "‹" },
                    egui::FontId::proportional(19.),
                    ink,
                );
                if live
                    && ui
                        .interact(r, ui.id().with(("dock-pager", forward)), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                {
                    self.offset = if forward {
                        if self.offset >= max_offset {
                            0
                        } else {
                            (self.offset + l.slots).min(max_offset)
                        }
                    } else if self.offset == 0 {
                        max_offset
                    } else {
                        self.offset.saturating_sub(l.slots)
                    };
                }
            }
            start += 21.*z;
        }
        let app_id = |item: &Item| ui.id().with(("dock-app", &item.app.target));
        if self.wave.is_some() {
            ui.ctx().request_repaint();
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
        }
        let mut app_over=false;
        let end=(self.offset+l.slots).min(self.items.len());
        let pins=self.items[self.offset..end].iter().take_while(|row|row.pin.is_some()).count();
        let (point,held,released,cancel,origin)=ui.input(|i|(
            i.pointer.latest_pos(),i.pointer.primary_down(),i.pointer.primary_released(),
            i.key_pressed(egui::Key::Escape)||i.raw.events.iter().any(|e|matches!(e,egui::Event::WindowFocused(false))),
            i.pointer.press_origin()
        ));
        let first=self.offset;
        let past=first+pins;
        let aborted=cancel || !live || self.drag.is_some_and(|d|!(first..past).contains(&d.from)
            || !(first..past).contains(&d.to) || (!held && !released));
        if aborted {self.drag=None;}
        if let (Some(drag),Some(pt))=(&mut self.drag,point){
            drag.track(pt.x-b.left(),first,past-1,l);
        }
        let dragged=self.drag.map(|d|d.from);
        self.sorting.begin();
        for k in (self.offset..end).filter(|k|Some(*k)!=dragged).chain(dragged) {
            let row=&self.items[k];
            let x = start + (k - self.offset) as f32 * l.pitch + l.pitch / 2.;
            let mut hit = box_at(x, l.pitch);
            let magnification=l.stretch.lens(k-self.offset);
            let extra=if l.native_dock {
                (l.icon()*(0.5+magnification)-l.height*0.5+6.*z).max(10.*z)
            }else{(10.+magnification*12.)*z};
            if self.top_edge{hit.max.y+=extra;}else{hit.min.y-=extra;}
            let id = app_id(row);
            let rest=hit.center().x-b.left();
            let grabbed=dragged==Some(k);
            let goal=match self.drag {
                Some(d) if grabbed=>d.x,
                Some(d)=> {
                    let dest=start+(d.destination(k)-first) as f32*l.pitch;
                    0.5*(l.stretch.local(dest)+l.stretch.local(dest+l.pitch))
                }
                None=>rest,
            };
            let visual=self.sorting.position(id,rest,goal,grabbed,now,motion);
            hit=hit.translate(vec2(visual-rest,0.));
            let resp = ui.interact(
                hit,
                id,
                if live {
                    Sense::click_and_drag()
                } else {
                    Sense::hover()
                },
            );
            let over = live && self.drag.is_none() && resp.hovered();
            app_over|=over;
            if over{
                let files=ui.input(|i| i.raw.dropped_files.iter().filter_map(|f|f.path.clone()).collect::<Vec<_>>());
                if !files.is_empty(){action=Some(Action::Drop(k,files));}
            }
            let selected = row.windows.iter().any(|w| w.handle == active);
            // The same animated lens supplies both size and displacement.
            // A separate spring is only needed for pressing and releasing.
            let pressed=resp.is_pointer_button_down_on() && !grabbed;
            let press=self.lifts.sample(id,if pressed{-0.17}else{0.},now,motion);
            let t=(magnification + if motion {press*l.gain()} else {0.}).clamp(-0.40,0.68);
            let pitch = hit.width();
            let bounce = (self.reveal - 1.).max(0.) * 1.35;
            let entry = if !live && self.reveal > 0. {
                motion::arrival(self.reveal, k-self.offset, l.slots)
            } else { 1. };
            let wave = 0.45*profile.wave(hit.center().x-b.left());
            let size=(l.icon()*(1.+t+bounce)).min(pitch-4.*z)*entry;
            let lift=(size-l.icon())*0.5+wave+if grabbed && motion {7.*z}else{0.};
            let center=pos2(hit.center().x,y-sign*lift);
            let icon=Rect::from_center_size(center,Vec2::splat(size));
            let tile=icon.expand(2.*z);
            if over && !pressed {tip=Some((row.app.label.clone(),icon));}
            if !selected && self.badges.get(k).copied().unwrap_or(0)>0 {
                let start=ui.ctx().data_mut(|d|*d.get_temp_mut_or_insert_with(id.with("attention"),||now));
                let pulse=if motion && now-start<4.{
                    ui.ctx().request_repaint_after(Duration::from_millis(32));
                    0.11*(1.-((now-start) as f32*std::f32::consts::TAU).cos())
                }else{0.};
                p.rect_filled(tile.expand(2.*z),size*0.28,crate::paint::alpha(ink,0.34+pulse));
            }else{ui.ctx().data_mut(|d|d.remove::<f64>(id.with("attention")));}
            let (icon,base)=if l.glass_tiles{
                p.rect_filled(icon,size*0.26,crate::paint::alpha(ink,0.14));
                p.rect_stroke(icon,size*0.26,(z,crate::paint::alpha(ink,0.20)),egui::StrokeKind::Inside);
                (icon.shrink(size*0.12),l.icon()*0.76)
            }else{(icon,l.icon())};
            if !system_stub(ui,icon,&row.app.target) && !self.icons.paint_dock(ui,&row.app.target,icon,base,
                t.abs()<0.001 && (pitch-l.pitch).abs()<0.001 && bounce==0. && entry==1. && wave==0.) {
                placeholder(ui,icon,&row.app.target);
            }
            if !b.contains_rect(tile.expand(2.*z)) {spill=spill.union(tile.expand(3.*z));}
            let count = self.badges.get(k).copied().unwrap_or(0);
            if count > 0 {
                let badge_box=badge(ui,pos2(icon.right()-4.*z,icon.top()+4.*z),count as usize,z,Color32::from_rgb(238,55,59));
                if !b.contains_rect(badge_box){spill=spill.union(badge_box.expand(1.));}
            }
            if !row.windows.is_empty() {
                let marker=pos2(center.x,y+sign*(if l.native_dock {26.}else{22.5})*z);
                if selected {
                    p.rect_filled(Rect::from_center_size(marker,vec2(9.,3.)*z),2.*z,accent);
                }else{
                    p.circle_filled(marker,1.75*z,crate::paint::alpha(ink,0.54));
                }
            }
            if live {
                if over {

                    if !row.windows.is_empty() && !pressed {
                        self.hover_app = Some((k, hit));
                    }
                }
                if resp.clicked() && self.drag.is_none() && !aborted {
                    // A second click in a double-click must not minimize the window
                    // that the first click just restored. Adjacent apps stay independent.
                    let repeated = self.last_click.is_some_and(|(last, at)|
                        last == id && (0.0..0.24).contains(&(now - at)));
                    if !repeated {
                        self.last_click = Some((id, now));
                        action = Some(Action::Launch(k));
                        if motion {
                            self.wave = Some(motion::Wave { slot:k, id, start:now });
                            ui.ctx().request_repaint();
                            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                        }
                    }
                }
                if resp.secondary_clicked() {
                    action = Some(Action::Menu(k));
                }
                if !aborted && resp.drag_started_by(egui::PointerButton::Primary) && row.pin.is_some() {
                    let mut d=motion::Drag::new(k,rest,origin.map_or(rest,|p|p.x-b.left()));
                    if let Some(pt)=point {d.track(pt.x-b.left(),first,past-1,l);}
                    self.drag=Some(d);
                    self.wave=None;
                    self.hover_app=None;
                }
                if grabbed {
                    let x=start+(self.drag.unwrap().to-first) as f32*l.pitch;
                    let landing=0.5*(l.stretch.local(x)+l.stretch.local(x+l.pitch));
                    p.rect_filled(Rect::from_center_size(pos2(b.left()+landing,y+sign*25.*z),
                        vec2(18.,2.)*z),z,accent);
                }
                resp.on_hover_cursor(CursorIcon::PointingHand);
            }
        }
        self.sorting.finish(ui.ctx(),self.drag.is_some());
        if live && self.drag.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            self.hover_app=None;
            tip=None;
            action=None;
            if !held {
                let d=self.drag.take().unwrap();
                if released && d.from!=d.to && point.is_some_and(|p|b.expand(24.*z).contains(p)) {
                    action=Some(Action::Move(d.from,d.to));
                }
            }
        }
        if live && self.drag.is_none() && !app_over && pointer.is_some() && ui.input(|i|i.pointer.secondary_clicked()) {action=Some(Action::Settings);}
        if l.clock {
            let clock_rect=box_at(l.clock_x,(if l.native_dock {70.}else{96.})*z);
            let center=clock_rect.center();
            let main_ink = if timer { accent } else { ink };
            let main = p.layout_job(crate::paint::island_text(time, 15.*z, main_ink, W::Semibold));
            let detail = if timer {
                crate::tr!("专注中", "Focus").to_owned()
            } else {
                if l.native_dock && self.status.date.len()==10 {
                    self.status.date.get(5..).unwrap_or_default().replace('-',"/")
                } else {self.status.date.replace('-', "/")}
            };
            let sub_ink = crate::paint::alpha(ink, 0.76);
            let mut job = crate::paint::island_text(&detail, 11.4*z, sub_ink, W::Regular);
            job.wrap = egui::text::TextWrapping::truncate_at_width((if l.native_dock{64.}else{76.})*z);
            let sub = p.layout_job(job);
            if sub.mesh_bounds.is_positive() {
                let group = crate::paint::island_frame::stacked_ink(
                    center, main.mesh_bounds.size(), sub.mesh_bounds.size(), 4.*z, egui::Align::Center,
                );
                p.galley(group[0].min - main.mesh_bounds.min.to_vec2(), main, main_ink);
                p.galley(group[1].min - sub.mesh_bounds.min.to_vec2(), sub, sub_ink);
            } else {
                p.galley(center - main.mesh_bounds.center().to_vec2(), main, main_ink);
            }
            if live
                && ui
                    .interact(clock_rect, ui.id().with("dock-clock"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
            {
                action = Some(if timer && pointer.is_some_and(|pos|pos.y>center.y){Action::Calendar}else{Action::Time});
            }
        }
        if n>0 && l.right>17.*z {divider(ui,at(l.width-l.right+if l.native_dock{2.*z}else{0.}).x,y,ink,z);}
        self.lifts.finish(ui.ctx());
        self.lift_rect=(live && spill.is_positive()).then_some(spill);
        self.name_rect=None;
        if let Some((name,rect))=tip.filter(|_|live && self.drag.is_none() && !self.preview_open){
            let since=self.tooltip.as_ref().filter(|v|v.0==name).map_or(now,|v|v.1);
            if now-since>=0.45 {
                // Keep the hint's tip outside the crest, including mid-click.
                let mut edge=b;
                if profile.active(){
                    let rise=profile.height(rect.center().x-b.left(),b.width(),b.height()*0.5).max(0.);
                    if self.top_edge {edge.max.y+=rise;}else{edge.min.y-=rise;}
                }
                self.name_rect=Some(hint(ui,edge,rect,self.top_edge,&name,ink,z));
            }else{ui.ctx().request_repaint_after(Duration::from_millis(30));}
            self.tooltip=Some((name,since));
        }else{self.tooltip=None;}
        action
    }
}

pub(super) fn preview_dock(ui:&Ui,b:Rect,mut look:Look,pref:&Preferences,state:&mut Runtime,wave:([u8;3],bool)){
            crate::visual::preview_stage(ui,b,look.festival,look.skin == crate::model::Skin::Liquid);
            let pins = pref.pins.as_deref().unwrap_or_default();
            let mut preview = Runtime {
                icons: std::mem::take(&mut state.icons),
                ..Default::default()
            };
            preview.status = state.status.clone();
            if preview.status.date.is_empty() {
                preview.status.date = chrono::Local::now().format("%Y-%m-%d").to_string();
            }
            preview.status.wave=wave;
            let logical_width=ui.input(|i|i.viewport().monitor_size.map_or(1440.,|m|m.x));
            let mut layout=Layout::with_power(pref,pins.len(),(logical_width-24.).max(208.),preview.status.battery.is_some())
                .fit(b.size()-vec2(24.,16.));
            preview.items = group(pins, vec![], &Links::new(), false, &[]);
            let bounds = Rect::from_center_size(b.center(), vec2(layout.width, layout.height));
            layout.liquid=look.skin==crate::model::Skin::Liquid && !look.festival;
            let motion=crate::bar_layout::animations_enabled() && ui.style().animation_time>0.
                && crate::settings_theme::windows_colors(ui.ctx()).contrast.is_none();
            let cursor=ui.input(|i|i.pointer.hover_pos()).filter(|p|bounds.contains(*p) && ui.clip_rect().contains(*p))
                .map(|p|p.x-bounds.left());
            layout.stretch=state.preview_hover.advance(ui.ctx(),layout,cursor,false,motion);
            look.contour=layout.stretch.contour(true,layout.liquid,None);
            let colors = paint_capsule(ui, bounds, look);
            let time = chrono::Local::now().format("%H:%M").to_string();
            preview.draw(ui, bounds, layout, colors, 0, &time, false, false);
            state.icons = preview.icons;
            state.preview_loaded = true;
}

impl App {
    pub(crate) fn taskbar_settings(&mut self, ui: &mut Ui) {
        let look = self.auxiliary_capsule(true);
        let pref = &mut self.settings.dabai.taskbar;
        let state = &mut self.dabai.taskbar;
        settings_card(ui, |ui| {
            setting_row(ui,crate::tr!("显示悬浮任务栏","Show floating dock"),crate::tr!("可独立选择显示屏。全屏时自动隐藏。","Choose displays independently. Hidden in full screen."),&mut pref.enabled);
            let (b, _) = ui.allocate_exact_size(vec2(ui.available_width(), 100.), Sense::hover());
            preview_dock(ui,b,look,pref,state,(self.settings.dabai.wave_rgb,self.settings.dabai.wave_flow));
            setting_row(ui,crate::tr!("原生 Dock 布局","Native Dock layout"),
                crate::tr!("放大应用图标。点击网络、音量或状态圆环，在任务栏旁打开控制中心。","Larger apps. Open Control Center from network, volume or status."),&mut pref.native_dock);
            setting_row(ui,crate::tr!("玻璃图标","Glass tiles"),crate::tr!("为应用图标添加半透明方形底板。","Place app icons on translucent tiles."),&mut pref.glass_tiles);
            setting_row(ui,crate::tr!("悬停放大","Magnify icons"),crate::tr!("图标随指针放大，相邻应用向两侧让位。","Nearby apps move aside as the hovered icon grows."),&mut pref.magnify);
            if ui.button(crate::tr!("重新打开设置引导","Open setup guide")).clicked(){pref.setup=true;pref.enabled=true;pref.native_dock=true;}
            dock_slider(ui,crate::tr!("大小","Size"),&mut pref.size,80..=140,5.,100,"%");
            dock_slider(ui,crate::tr!("图标间距","Icon spacing"),&mut pref.spacing,2..=40,1.,4,"");
            settings_hint(ui,crate::tr!("仅调整任务栏大小，不影响小岛和首页。","Resize the dock independently of the island and Home."));
        });
        settings_label(ui, crate::tr!("显示方式", "Visibility"));
        settings_card(ui, |ui| {
            setting_row(
                ui,
                crate::tr!("显示运行中的应用", "Running apps"),
                crate::tr!(
                    "圆点表示运行中，亮点表示当前应用。右键空白处打开设置。",
                    "A bright dot marks the active app. Right-click the background for settings."
                ),
                &mut pref.running,
            );
            let mut mode = if pref.hidden {3u8} else if pref.fold {
                1u8
            } else if pref.smart {
                0
            } else {
                2
            };
            ui.horizontal_wrapped(|ui| {
                settings_segmented(
                    ui,
                    &mut mode,
                    &[
                        (0, crate::tr!("智能避让", "Dodge")),
                        (1, crate::tr!("自动收起", "Fold")),
                        (2, crate::tr!("始终显示", "Always")),
                        (3, crate::tr!("边缘唤出","Hide")),
                    ],
                    76.,
                );
            });
            pref.hidden=mode==3;
            pref.fold = mode == 1;
            pref.smart = mode == 0;
            settings_hint(
                ui,
                match mode {
                    3=>crate::tr!("默认隐藏，指针在边缘停留后显示。","Hidden until the pointer rests at the edge."),
                    1 => crate::tr!(
                        "移开鼠标后收为短条，悬停展开。",
                        "Folds into a small handle until hovered."
                    ),
                    2 => crate::tr!(
                        "保持在窗口上方，全屏和锁屏时隐藏。",
                        "Stays above windows except in full screen and on lock."
                    ),
                    _ => crate::tr!(
                        "窗口遮挡时隐藏。鼠标移到任务栏所在的工作区边缘，稍停即可唤出。",
                        "Move to the work area edge to reveal the dock when covered."
                    ),
                },
            );
        });
        settings_label(ui,crate::tr!("按钮与状态","Controls and status"));
        settings_card(ui,|ui|{
            setting_row(
                ui,
                crate::tr!("系统入口", "System controls"),
                crate::tr!(
                    "选择两端显示的按钮，空间不足时自动精简。",
                    "Choose the controls shown when space allows."
                ),
                &mut pref.system,
            );
            if pref.system {
                ui.separator();
                dock_choices(ui,pref,crate::tr!("应用与窗口","Apps and windows"),&[0,2,3,9,10]);
                dock_choices(ui,pref,crate::tr!("通知与工具","Alerts and tools"),&[4,5,7,8,11]);
                ui.separator();
                status_controls(ui,pref);
            }
            ui.separator();
            setting_row(ui,crate::tr!("时钟与专注","Clock and focus"),
                crate::tr!("点击时间打开日历。专注时显示倒计时。","Click the clock for the calendar. See a countdown while focusing."),&mut pref.clock);
        });
        settings_label(ui,crate::tr!("应用操作","App actions"));
        settings_card(ui,|ui|{
            setting_row(ui,crate::tr!("Windows 跳转列表","Windows Jump Lists"),crate::tr!("右键菜单中打开应用自己的文件和任务列表。","Access the app’s native destinations and tasks from its menu."),&mut pref.jump_lists);
            setting_row(ui,"Win + 1 … 9",crate::tr!("用任务栏顺序切换应用。关闭后由 Windows 处理。","Use Dock order instead of Windows taskbar order."),&mut pref.win_numbers);
        });
        settings_label(ui,crate::tr!("多屏显示","Displays"));
        settings_card(ui,|ui|screen_options(ui,pref,&self.displays));
        #[cfg(windows)]
        if pref.system && pref.buttons[3] {
            settings_label(ui,crate::tr!("文件堆栈","File stack"));
            settings_card(ui,|ui|{
                ui.horizontal_wrapped(|ui|{
                    settings_segmented(ui,&mut pref.stack_column,&[(false,crate::tr!("弧形","Arc")),(true,crate::tr!("列表","List"))],56.);
                    let mut paths=vec![];
                    if ui.button(crate::tr!("添加文件夹","Add folder")).clicked(){
                        if let Ok(Some(p))=crate::system::pick_folder_for(crate::tr!("选择文件夹","Choose folder")){paths.push(p);}
                    }
                    if ui.button(crate::tr!("添加文件","Add files")).clicked(){
                        if let Ok(mut files)=crate::system::pick_files_for(crate::tr!("选择文件","Choose files"),true){paths.append(&mut files);}
                    }
                    if !paths.is_empty(){
                        let entries=pref.stack.get_or_insert_with(flyout::defaults);
                        for path in paths{
                            if !entries.iter().any(|a|a.target==path){
                                entries.push(Shortcut{label:path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned(),target:path});
                            }
                        }
                    }
                });
                let defaults;
                let files=match &pref.stack{
                    Some(items)=>items,
                    None=>{defaults=flyout::defaults();&defaults}
                };
                let mut change:Option<(usize,isize)>=None;
                for (i,file) in files.iter().enumerate(){
                    ui.push_id(("stack-row",i),|ui|{
                        ui.allocate_ui_with_layout(vec2(ui.available_width(),32.),egui::Layout::right_to_left(egui::Align::Center),|ui|{
                            ui.spacing_mut().item_spacing.x=4.;
                            let mut action=|enabled:bool,text:&str,tip:&str|{
                                ui.add_enabled(enabled,egui::Button::new(text).min_size(vec2(30.,28.))).on_hover_text(tip).clicked()
                            };
                            if action(true,"−",crate::tr!("从堆栈移除","Remove from stack")){change=Some((i,0));}
                            if action(i+1<files.len(),"↓",crate::tr!("下移","Down")){change=Some((i,1));}
                            if action(i>0,"↑",crate::tr!("上移","Up")){change=Some((i,-1));}
                            let w=ui.available_width();
                            ui.allocate_ui_with_layout(vec2(w,28.),egui::Layout::left_to_right(egui::Align::Center),|ui|{
                                ui.set_width(w);
                                let response=ui.add(egui::Label::new(file.label.as_str()).truncate());
                                if response.hovered(){response.on_hover_text(file.target.display().to_string());}
                            });
                        });
                    });
                }
                if let Some((i,d))=change{
                    let entries=pref.stack.get_or_insert_with(flyout::defaults);
                    if d==0 {entries.remove(i);}else{entries.swap(i,i.saturating_add_signed(d));}
                }
            });
        }
        ui.push_id("dock-pins", |ui|state.editor.show(ui,pref.apps(),true));
    }
}

fn dock_slider<T:egui::emath::Numeric + PartialEq>(
    ui:&mut Ui,title:&str,value:&mut T,range:std::ops::RangeInclusive<T>,step:f64,default:T,suffix:&str
){
    crate::extras::settings_control_row(ui,title,56.,|ui|{
        ui.horizontal_wrapped(|ui|{
            let gap=ui.spacing().item_spacing.x;
            // add_sized centers the child before the widget enforces its own
            // minimum. Give the editor, reset button and rail the same slot.
            let height=ui.spacing().interact_size.y.max(ui.text_style_height(&egui::TextStyle::Body));
            let reset=egui::vec2(82.,height);
            let number=egui::vec2(60.,height);
            ui.spacing_mut().slider_width=(ui.available_width()-reset.x-number.x-2.*gap-2.).clamp(44.,180.);
            ui.add(egui::Slider::new(value,range.clone()).show_value(false).step_by(step));
            ui.add_sized(number,egui::DragValue::new(value).range(range).speed(step).suffix(suffix));
            if ui.add_enabled(*value!=default,egui::Button::new(crate::tr!("恢复默认","Reset")).min_size(reset)).clicked(){
                *value=default;
            }
        }).response
    });
}

#[test]
fn dock_slider_shares_axis_with_value_and_reset() {
    for dark in [false, true] {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        ctx.set_visuals(if dark { egui::Visuals::dark() } else { egui::Visuals::light() });
        for scale in [1., 1.25, 1.5, 2.] {
            for width in [360., 612.] {
                for (label, mut n, default, unit) in [("大小", 100, 100, "%"), ("图标间距", 4, 6, "")] {
                    let mut raw = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 100.))),
                        ..Default::default()
                    };
                    raw.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(scale);
                    let out = ctx.run(raw, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            crate::extras::settings_apply_style(ui);
                            dock_slider(ui, label, &mut n, 2..=140, 1., default, unit);
                        });
                    });
                    let axis = out.shapes.iter().find_map(|s| match &s.shape {
                        egui::Shape::Circle(c) => Some(c.center.y),
                        _ => None,
                    }).expect("slider handle");
                    let mut count = 0;
                    for item in &out.shapes {
                        if let egui::Shape::Text(text) = &item.shape {
                            let y = text.pos.y + text.galley.mesh_bounds.center().y;
                            let err = (axis - y).abs() * scale;
                            assert!(err <= 1.01, "{} error {err} px at {scale}x {width}", text.galley.text());
                            count += 1;
                        }
                    }
                    assert_eq!(count, 3);
                }
            }
        }
    }
}

fn dock_buttons()->[(usize,Action,&'static str);14]{
    [
        (0,Action::Start,crate::tr!("开始","Start")),
        (2,Action::Search,crate::tr!("聚焦搜索","Search")),
        (3,Action::Files,crate::tr!("文件堆栈","Files")),
        (4,Action::Tray,crate::tr!("托盘","Tray")),
        (5,Action::Input,crate::tr!("输入法","Input")),
        (6,Action::Performance,crate::tr!("状态圆环","Status")),
        (7,Action::Music,crate::tr!("正在播放","Now playing")),
        (8,Action::Notifications,crate::tr!("通知","Notifications")),
        (9,Action::Tasks,crate::tr!("任务视图","Tasks")),
        (10,Action::Desktop,crate::tr!("显示桌面","Desktop")),
        (11,Action::Microphone,crate::tr!("麦克风静音","Mute mic")),
        (12,Action::Volume,crate::tr!("扬声器静音","Mute speakers")),
        (13,Action::Power,crate::tr!("电源和电池","Battery")),
        (14,Action::Network,crate::tr!("网络","Network")),
    ]
}
fn choice_columns(width:f32,minimum:f32)->usize{
    match ((width+6.)/(minimum+6.)).floor().clamp(1.,5.) as usize {
        4=>3, // Five options should wrap into 3+2, never 4+1.
        n=>n,
    }
}

#[test]
fn dock_choice_columns_fit_settings_widths(){
    for (width,minimum,expected) in [(583.,106.,5),(510.,106.,3),(352.,106.,3),(352.,117.,2),(210.,106.,1)]{
        assert_eq!(choice_columns(width,minimum),expected);
    }
}

fn dock_choices(ui:&mut Ui,pref:&mut Preferences,title:&str,indices:&[usize]){
    settings_hint(ui,title);
    let mut all=dock_buttons();
    if pref.native_dock {
        for (i,_,label) in &mut all {if *i==12{*label=crate::tr!("音量","Volume");}}
    }
    let minimum=indices.iter().filter_map(|&i|all.iter().find(|b|b.0==i))
        .map(|b|ui.painter().layout_no_wrap(b.2.into(),egui::FontId::proportional(12.),ui.visuals().text_color()).size().x+38.)
        .fold(106_f32,f32::max);
    let columns=choice_columns(ui.available_width(),minimum).min(indices.len());
    let gap=6.;
    let width=((ui.available_width()+gap)/columns as f32-gap).floor();
    for row in indices.chunks(columns){
        ui.horizontal(|ui|{
            ui.spacing_mut().item_spacing.x=gap;
            for &i in row{
                let label=all.iter().find(|b|b.0==i).expect("dock button").2;
                let (r,response)=ui.allocate_exact_size(vec2(width,32.),Sense::click());
                if response.clicked(){pref.buttons[i]=!pref.buttons[i];}
                let on=pref.buttons[i];
                response.widget_info(||egui::WidgetInfo::selected(egui::WidgetType::Checkbox,ui.is_enabled(),on,label));
                let a=crate::settings_theme::accent(ui.ctx());
                let ink=ui.visuals().text_color();
                let base=if on{a}else{ink};
                let strength=(if on{0.14}else{0.045})+if response.hovered(){0.07}else{0.};
                ui.painter().rect_filled(r,9.,crate::paint::alpha(base,strength));
                let c=pos2(r.left()+16.,r.center().y);
                let cell=Rect::from_center_size(c,vec2(14.,14.));
                if on {
                    ui.painter().rect_filled(cell,5.,a);
                    ui.painter().add(egui::Shape::line(vec![c+vec2(-3.5,0.),c+vec2(-1.,2.5),c+vec2(3.5,-2.5)],
                        (1.55,crate::settings_theme::on_accent(ui.ctx()))));
                }else{
                    ui.painter().rect_stroke(cell,5.,(1.,crate::paint::alpha(ink,0.55)),egui::StrokeKind::Inside);
                }
                let g=ui.painter().layout_no_wrap(label.into(),egui::FontId::proportional(12.),ink);
                let at=pos2(r.left()+30.-g.mesh_bounds.left(),r.center().y-g.mesh_bounds.center().y);
                ui.painter().with_clip_rect(r.shrink(3.)).galley(at,g,ink);
                crate::extras::settings_focus_ring(ui,&response);
                response.on_hover_cursor(CursorIcon::PointingHand);
            }
        });
    }
}

fn status_controls(ui:&mut Ui,pref:&mut Preferences){
    // Existing custom combinations are kept until the user picks a preset.
    let icons=pref.buttons[12..15].iter().any(|b|*b);
    let mut mode=match (pref.buttons[6],icons){(true,false)=>0,(false,true)=>1,(false,false)=>2,_=>3};
    settings_hint(ui,crate::tr!("系统状态","System status"));
    if settings_segmented(ui,&mut mode,&[
        (0,crate::tr!("圆环","Ring")),(1,crate::tr!("独立图标","Icons")),(2,crate::tr!("隐藏","Hide"))],84.) {
        pref.buttons[6]=mode==0;
        pref.buttons[12..15].fill(mode==1);
    }
    if mode==1 || mode==3{
        dock_choices(ui,pref,crate::tr!("显示的图标","Visible icons"),&[12,13,14]);
    }
}

pub(crate) fn screen_options(ui:&mut Ui,pref:&mut Preferences,displays:&[crate::display_layout::Display]){
    let mut names=vec![("edge",crate::tr!("边缘停留切换","Follow edge")),("island",crate::tr!("跟随灵动岛","Follow island")),("",crate::tr!("主屏","Primary")),("all",crate::tr!("所有屏幕","All displays"))];
    names.extend(displays.iter().map(|d|(d.id.as_str(),d.label.as_str())));
    crate::extras::settings_control_row(ui,crate::tr!("任务栏显示屏","Dock display"),56.,|ui|{
        egui::ComboBox::from_id_salt("dock-display").width(ui.available_width().min(260.)).truncate()
        .selected_text(names.iter().find(|n|n.0==pref.display).map_or(crate::tr!("已断开 · 暂用主屏","Disconnected · primary"),|n|n.1))
        .show_ui(ui,|ui|{for (id,name) in names {if ui.selectable_label(pref.display==id,name).clicked(){pref.display=id.into();}}}).response
    });
    if pref.display=="edge" {
        crate::extras::settings_control_row(ui,crate::tr!("跨屏停留时间","Edge dwell"),56.,|ui| ui.add(egui::Slider::new(&mut pref.dwell,80..=1500).suffix(" ms")));
    }
    settings_hint(ui,crate::tr!("运行中的应用显示在哪些屏幕上","Where to show running apps"));
    settings_segmented(ui,&mut pref.scope,&[
        (0,crate::tr!("所有屏幕","All displays")),
        (1,crate::tr!("主屏与所在屏","Primary + current")),
        (2,crate::tr!("仅所在屏","Current only"))],98.);
}

fn system_glyph(
    ui: &Ui,
    c: egui::Pos2,
    cmd: &Action,
    status: &Status,
    ink: Color32,
    _accent: Color32,
    k:f32,
    recent_adjustment:bool,
) {
    let p = ui.painter();
    let at = |x, y| c + vec2(x, y)*k;
    let line = |a, b| p.line_segment([a, b], (1.65*k, ink));
    let stroke = egui::StrokeKind::Inside;
    match cmd {
        Action::Files=>{
            let outline=|points:&[(f32,f32)],color|{
                p.add(egui::Shape::line(points.iter().map(|&(x,y)|at(x,y)).collect(),(1.6*k,color)));
            };
            outline(&[(-5.,-9.),(10.,-9.),(11.,-8.),(11.,6.)],crate::paint::alpha(ink,0.48));
            outline(&[(-10.,-6.),(-4.,-6.),(-1.,-3.),(7.,-3.),(8.,-2.),(8.,8.),(7.,9.),(-10.,9.),(-11.,8.),(-11.,-5.),(-10.,-6.)],ink);
        }
        Action::Performance=>{
            let progress=status.level.map(|s|s.1 as f32/100.).or_else(||status.battery.map(|v|v as f32/100.)).unwrap_or(1.).clamp(0.,1.);
            let arc=|end:f32,color|{
                let pts=(0..=56).map(|i|{let a=(122.+296.*i as f32/56.*end).to_radians();at(a.cos()*13.2,a.sin()*13.2)}).collect();
                p.add(egui::Shape::line(pts,(1.85*k,color)));
            };
            arc(1.,crate::paint::alpha(ink,0.23));
            let v=if crate::bar_layout::animations_enabled(){ui.ctx().animate_value_with_time(ui.id().with("ring-value"),progress,0.18)}else{progress};
            if v>0. {arc(v,if v<=0.2 && !status.charging && status.battery.is_some() && status.level.is_none(){Color32::from_rgb(255,87,82)}else{ink});}
            if let Some((light,_))=status.level {
                crate::visual::emission::ring(ui,c,k,light,progress,v,recent_adjustment);
                visual::glyph(ui,if light{"sun"}else{"volume-2"},Rect::from_center_size(c,Vec2::splat(15.*k)),ink);
            }else{
                for rad in [4.,7.5,11.]{
                    let a=(0..=20).map(|i|{let t=(i as f32-10.)*0.075;at(rad*t.sin(),5.-rad*t.cos())}).collect();
                    p.add(egui::Shape::line(a,(1.6*k,ink)));
                }
                p.circle_filled(at(0.,4.7),1.25*k,ink);
                if status.network==Some(false){line(at(-6.,-6.),at(6.,6.));}
            }
            if status.charging {
                p.add(egui::Shape::line(vec![at(1.5,9.),at(-2.,13.),at(2.,13.),at(-1.,17.)],(1.55*k,ink)));
            }else if status.battery.is_none(){
                visual::glyph(ui,"volume-2",Rect::from_center_size(at(0.,13.),Vec2::splat(8.*k)),ink);
            }
        }
        Action::Music=>{
            let t=ui.input(|i|i.time);
            let motion=status.playing && crate::bar_layout::animations_enabled() && ui.style().animation_time>0.;
            if motion {ui.ctx().request_repaint_after(Duration::from_millis(33));}
            for (i,w) in [0.58,0.86,1.,0.80,0.52].into_iter().enumerate(){
                let x=(i as f32-2.)*4.86;
                let h=if motion{2.+w*(5.6+3.*(t as f32*(4.+i as f32*0.49)+i as f32*1.8).sin())}else{2.+w*4.};
                let ([r,g,b],flow)=status.wave;
                let col=if flow{crate::paint::wave_ink(i as f32,t,motion)}
                    else if [r,g,b]==[255;3]{ink}
                    else{Color32::from_rgb(r,g,b)};
                p.line_segment([at(x,-h),at(x,h)],(2.25*k,col));
            }
        }
        Action::Start => {
            for dy in [-6.,6.] {for dx in [-6.,6.]{
                p.rect_filled(Rect::from_center_size(at(dx,dy),Vec2::splat(10.7*k)),0.9*k,
                    if dx+dy<0.{Color32::from_rgb(75,193,255)}else if dx+dy>0.{Color32::from_rgb(10,121,224)}else{Color32::from_rgb(20,155,243)});
            }}
        }
        Action::Search => {
            p.circle_stroke(at(-2.,-2.),7.6*k,(1.85*k,ink));
            line(at(3.4,3.4),at(9.6,9.6));
        }
        Action::Tasks => {
            p.rect_stroke(Rect::from_center_size(at(-2.,-2.),vec2(15.,12.)*k),3.,(1.6*k,ink),stroke);
            p.add(egui::Shape::line(vec![at(-4.,7.),at(8.,7.),at(8.,-3.)],(1.6*k,ink)));
        }
        Action::Network | Action::Notifications => {
            let key=if *cmd==Action::Network {"wifi"}else{"bell"};
            visual::glyph(ui,key,Rect::from_center_size(c,Vec2::splat(20.*k)),ink);
            if *cmd==Action::Network && status.network==Some(false){line(at(-8.,-8.),at(8.,8.));}
        }
        Action::Input => {
            if let Some(text)=match status.language{Some(4)=>Some("中"),Some(9)=>Some("EN"),Some(17)=>Some("日"),Some(18)=>Some("KO"),_=>None} {
                ink_text(ui,c,text,16.*k,ink,W::Semibold);
            }else{visual::glyph(ui,"keyboard",Rect::from_center_size(c,Vec2::splat(20.*k)),ink);}
        }
        Action::Desktop => {p.line_segment([at(0.,-13.8),at(0.,13.8)],(1.,crate::paint::alpha(ink,0.6)));}
        Action::Tray => {
            p.add(egui::Shape::line(
                vec![at(-6., 3.), at(0., -3.), at(6., 3.)],
                (1.9*k, ink),
            ));
        }
        Action::Microphone => {
            let col = match status.mic {
                Some(true) => Color32::from_rgb(255, 105, 121),
                None => crate::paint::alpha(ink, 0.6),
                _ => ink,
            };
            p.rect_filled(Rect::from_center_size(at(0., -3.), vec2(6.6, 11.)*k), 4., col);
            let mut v = vec![at(-6., -2.)];
            for i in 0..=16 {
                let a = i as f32 * std::f32::consts::PI / 16.;
                v.push(at(-6. * a.cos(), -1. + 6. * a.sin()));
            }
            v.push(at(6., -2.));
            p.add(egui::Shape::line(v, (1.6*k, col)));
            p.line_segment([at(0., 5.), at(0., 8.5)], (1.6*k, col));
            if status.mic == Some(true) {
                p.line_segment([at(-8., -8.), at(8., 8.)], (2., col));
            }
        }
        Action::Power => {
            let n = status.battery.unwrap_or(0).min(100);
            let col = if status.charging {
                Color32::from_rgb(62, 207, 123)
            } else if n <= 20 {
                Color32::from_rgb(255, 172, 67)
            } else {
                ink
            };
            let r = Rect::from_center_size(at(-17., 0.), vec2(19., 11.)*k);
            p.rect_stroke(r, 3., (1.2, crate::paint::alpha(ink, 0.8)), stroke);
            p.rect_filled(Rect::from_center_size(at(-5.7, 0.), vec2(1.8, 5.)*k), 1., ink);
            let mut fill = r.shrink(2.);
            fill.max.x = fill.min.x + fill.width() * n as f32 / 100.;
            if n > 0 {
                p.rect_filled(fill, 1., col);
            }
            if status.charging {
                visual::glyph(
                    ui,
                    "zap",
                    Rect::from_center_size(r.center(), Vec2::splat(12.)*k),
                    Color32::from_rgb(11, 53, 38),
                );
            }
            ink_text(ui, at(14., 0.), &format!("{n}%"), 11.*k, ink, W::Semibold);
        }
        Action::Volume => {
            p.add(egui::Shape::convex_polygon(
                vec![
                    at(-9., -3.),
                    at(-6., -3.),
                    at(-1., -7.),
                    at(-1., 7.),
                    at(-6., 3.),
                    at(-9., 3.),
                ],
                ink,
                egui::Stroke::NONE,
            ));
            if status.volume.is_some_and(|v| !v.1) {
                for radius in [5., 8.] {
                    let pts = (0..=10)
                        .map(|i| {
                            let a = (i as f32 - 5.) * 0.18;
                            at(radius * a.cos(), radius * a.sin())
                        })
                        .collect();
                    p.add(egui::Shape::line(pts, (1.5*k, ink)));
                }
            } else {
                line(at(3., -3.), at(9., 3.));
                line(at(3., 3.), at(9., -3.));
            }
        }
        _ => {}
    }
}

#[test]
fn dock_status_weights_and_shortcut_fallbacks() {
    assert!(is_system_stub(Path::new("Windows/System32/CALC.exe")));
    assert!(is_system_stub(Path::new("Windows/system32/notepad.exe")));
    assert!(!is_system_stub(Path::new("Apps/notepad.exe")));
    assert!(!is_system_stub(Path::new("Windows/System32/mstsc.exe")));
    for cmd in [Action::Performance, Action::Music, Action::Notifications, Action::Network] {
        assert!(glyph_weight(&cmd) < glyph_weight(&Action::Start));
    }
}
