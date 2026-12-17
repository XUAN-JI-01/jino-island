//! Anchored surfaces owned by the display that received the click.
use super::*;
use crate::display_layout::Bounds;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState,VK_ESCAPE,VK_LBUTTON,VK_RBUTTON};

#[derive(Default)]
pub(super) struct Flyout {
    pub(super) open:bool,
    pub(super) notices:bool,
    page:usize,
    since:Option<Instant>,
    icons:art::Icons,
    surface:tray::Surface,
    placement:Option<(i32,i32,i32,i32,bool)>,
    handle:isize,
}
pub(super) enum Pick{ File(PathBuf,bool), Message(u64), Settings, Read, Windows }
pub(super) fn defaults()->Vec<Shortcut>{
    let Some(dir)=std::env::var_os("USERPROFILE").map(PathBuf::from) else{return vec![]};
    [("Downloads",crate::tr!("下载","Downloads")),("Documents",crate::tr!("文档","Documents")),
     ("Pictures",crate::tr!("图片","Pictures")),("Desktop",crate::tr!("桌面","Desktop"))]
        .into_iter().map(|(s,label)|Shortcut{target:dir.join(s),label:label.into()}).collect()
}
impl Flyout {
    pub(super) fn toggle(&mut self,notices:bool){
        let open=!self.open || self.notices!=notices;
        *self=Self{open,notices,since:Some(Instant::now()),..Default::default()};
    }
    pub(super) fn show(&mut self,suffix:&str,ctx:&egui::Context,anchor:i32,dock:[i32;4],bottom:bool,scale:f32,
        work:Bounds,exclude:bool,look:Look,gpu:Gpu<'_>,prefs:&Preferences,desk:&crate::capsule_desk::Desk,allow:bool)->Option<Pick>{
        let fallback=prefs.stack.is_none().then(defaults).unwrap_or_default();
        let files=prefs.stack.as_deref().unwrap_or(&fallback);
        let notes:Vec<_>=desk.inbox.iter().filter(|m|allow && !m.quiet).collect();
        let n=if self.notices{notes.len()}else{files.len()};
        let gap=(12.*scale) as i32;
        let w=((if self.notices{352.}else{298.}*scale).round() as i32).min(work.right-work.left-2*gap).max(1);
        let room=if bottom{dock[1]-work.top}else{work.bottom-dock[1]-dock[3]};
        let limit=(((room-2*gap) as f32/scale-94.)/48.).floor().clamp(1.,7.) as usize;
        let rows=n.min(limit).max(1);
        let h=(((94.+48.*rows as f32)*scale).round() as i32).min(room-gap).max(1);
        let x=(anchor-w/2).clamp(work.left+gap,(work.right-gap-w).max(work.left+gap));
        let y=if bottom{dock[1]-gap-h}else{dock[1]+dock[3]+gap};
        let hit=native::cursor().is_some_and(|(a,b)|(x..x+w).contains(&a)&&(y..y+h).contains(&b));
        let outside=!hit && unsafe{GetAsyncKeyState(VK_LBUTTON.0 as i32)<0 || GetAsyncKeyState(VK_RBUTTON.0 as i32)<0};
        let age=self.since.map_or(1.,|v|v.elapsed().as_secs_f32());
        if h<100 || unsafe{GetAsyncKeyState(VK_ESCAPE.0 as i32)<0} || (age>0.16 && outside) {
            self.open=false;ctx.request_repaint();return None;
        }
        ctx.request_repaint_after(Duration::from_millis(40));
        let title=format!("Jino · Shelf{suffix}");
        let builder=egui::ViewportBuilder::default().with_title(&title).with_taskbar(false)
            .with_decorations(false).with_resizable(false).with_transparent(true).with_active(false)
            .with_visible(false).with_inner_size([w as f32/scale,h as f32/scale]).with_position([x as f32/scale,y as f32/scale]);
        let id=egui::ViewportId::from_hash_of(&title);
        let mut pick=None;
        ctx.show_viewport_immediate(id,builder,|child,_|{
            if child.viewport_id()!=id{return;}
            let key=(x,y,w,h,exclude);
            if self.placement!=Some(key){
                let Some(hwnd)=native::place(&title,x,y,w,h,exclude,true,Some((native::Popup::Tray,(44.*scale) as i32))) else{return;};
                self.placement=Some(key);self.handle=hwnd;
                child.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            }
            if child.input(|i|i.viewport().close_requested()){self.open=false;}
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(child,|ui|{
                let b=ui.max_rect();
                let look=self.surface.sync(ui,b,gpu,self.handle,[0,0,w,h],22.*scale,look,exclude);
                let (ink,accent)=view::paint_surface(ui,b,look,22.);
                let center=b.center().x;
                let label=if self.notices{crate::tr!("通知中心","Notifications")}else{crate::tr!("文件堆栈","File stack")};
                view::ink_text(ui,pos2(center,23.),label,14.,ink,W::Bold);
                let pages=n.div_ceil(limit).max(1);
                self.page=self.page.min(pages-1);
                if pages>1 {
                    for (cx,next) in [(24.,false),(b.right()-24.,true)]{
                        let r=Rect::from_center_size(pos2(cx,23.),Vec2::splat(30.));
                        view::ink_text(ui,r.center(),if next{"›"}else{"‹"},20.,ink,W::Semibold);
                        if ui.interact(r,ui.id().with(("turn",next)),egui::Sense::click()).clicked(){
                            self.page=(self.page+if next{1}else{pages-1})%pages;
                        }
                    }
                    let d=ui.input(|i|i.raw_scroll_delta.y); if d.abs()>0.1 {
                        self.page=self.page.saturating_add_signed(if d<0.{1}else{-1}).min(pages-1);
                    }
                }
                if n==0 {view::ink_text(ui,pos2(center,68.),if self.notices{crate::tr!("暂无通知","No notifications")}else{crate::tr!("还没有文件","No files")},12.,ink,W::Regular);}
                for j in 0..rows {
                    let index=self.page*limit+j;
                    if index>=n{break;}
                    let t=if bottom{rows-1-j}else{j};
                    let u=t as f32/(rows-1).max(1) as f32;
                    let arc=if prefs.stack_column || self.notices{0.}else{26.*u*u};
                    let f=if crate::bar_layout::animations_enabled() && ui.style().animation_time>0.{((age-t as f32*0.024)/0.21).clamp(0.,1.)}else{1.};
                    let fade=1.-(1.-f).powi(3);
                    if f<1.{child.request_repaint();ctx.request_repaint();}
                    let cy=67.+j as f32*48.;
                    let start=if bottom{b.bottom()-32.}else{32.};
                    let at=pos2(center+arc-if prefs.stack_column || self.notices{0.}else{13.},egui::lerp(start..=cy,fade));
                    let width=b.width()-if self.notices || prefs.stack_column{24.}else{54.};
                    let rect=Rect::from_center_size(at,vec2(width,42.));
                    let resp=ui.interact(rect,ui.id().with(("entry",index)),if f>=1.{egui::Sense::click()}else{egui::Sense::hover()});
                    let hot=resp.hovered();
                    ui.painter().rect_filled(rect,16.,crate::paint::alpha(ink,fade*if hot{0.17}else{0.065}));
                    let text=|s:&str,dx:f32,right:f32,bold:bool|{
                        let mut job=crate::paint::island_text(s,13.,crate::paint::alpha(ink,fade),if bold{W::Semibold}else{W::Regular});
                        job.wrap=egui::text::TextWrapping::truncate_at_width((width-dx-right).max(1.));
                        let g=ui.painter().layout_job(job);
                        ui.painter().galley(pos2(rect.left()+dx,at.y)-vec2(g.mesh_bounds.min.x,g.mesh_bounds.center().y),g,ink);
                    };
                    if self.notices{
                        let msg=notes[index];
                        if msg.unread{ui.painter().circle_filled(pos2(rect.left()+14.,at.y),3.,accent);}
                        text(&msg.source,26.,68.,msg.unread);
                        view::ink_text(ui,pos2(rect.right()-35.,at.y),&msg.time,11.,crate::paint::alpha(ink,fade*0.72),W::Regular);
                        if resp.clicked(){pick=Some(Pick::Message(msg.id));}
                    }else{
                        let file=&files[index];
                        let icon=Rect::from_center_size(pos2(rect.left()+24.,at.y),Vec2::splat(29.*fade.max(0.05)));
                        if !self.icons.paint(ui,&file.target,icon,29.,f>=1.){visual::glyph(ui,"folder-input",icon,accent);}
                        text(&file.label,50.,12.,false);
                        if resp.clicked() || resp.middle_clicked(){pick=Some(Pick::File(file.target.clone(),resp.middle_clicked()));}
                    }
                }
                let n=if self.notices{2}else{1};
                for j in 0..n{
                    let w=(b.width()-30.)/n as f32;
                    let r=Rect::from_center_size(pos2(15.+(j as f32+0.5)*w,b.bottom()-25.),vec2(w-6.,30.));
                    let resp=ui.interact(r,ui.id().with(("footer",j)),egui::Sense::click());
                    ui.painter().rect_filled(r,15.,crate::paint::alpha(accent,if resp.hovered(){0.24}else{0.12}));
                    let title=if !self.notices{crate::tr!("管理文件与文件夹","Manage stack")}else if j==0{crate::tr!("全部已读","Mark all read")}else{crate::tr!("系统通知","Windows")};
                    view::ink_text(ui,r.center(),title,12.,ink,W::Semibold);
                    if resp.clicked(){pick=Some(if !self.notices{Pick::Settings}else if j==0{Pick::Read}else{Pick::Windows});}
                }
            });
        });
        if pick.is_some() || !self.open{self.open=false;self.placement=None;self.surface=Default::default();ctx.request_repaint();}
        pick
    }
}
