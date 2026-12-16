//! Native conversation rows and shared quota badges for the Agent tab.
use crate::{agent_bridge::Agent, capsule_desk::{AgentReply,Session}, paint::Card, quota::{Provider,RelayIcon}, quota_ui, theme::{self,W}};
use eframe::egui::{self,Color32,Pos2,Rect,Sense};

fn agent_provider(agent:Agent)->Provider{
    match agent{Agent::Codex=>Provider::Codex,Agent::Claude=>Provider::Claude,Agent::WorkBuddy=>Provider::WorkBuddy,
        Agent::Kimi=>Provider::Kimi,Agent::Doubao=>Provider::Doubao}
}

fn brand(ui:&egui::Ui,area:Rect,provider:Option<(Provider,RelayIcon)>){
    let pixels=(area.width()*ui.ctx().pixels_per_point()).round().clamp(1.,256.) as u32;
    let texture=match provider {
        Some((p,icon))=>quota_ui::relay_logo_texture(ui.ctx(),p,icon,pixels),
        None=>quota_ui::jimeng_texture(ui.ctx()),
    };
    if let Some(texture)=texture{
        ui.painter().image(texture.id(),area,Rect::from_min_max(Pos2::ZERO,egui::pos2(1.,1.)),Color32::WHITE);
    }
}

pub(crate) fn source_badge(ui:&egui::Ui,center:Pos2,agent:Agent,size:f32){
    let color=match agent{Agent::Claude=>Color32::from_rgb(229,159,126),Agent::Codex=>Color32::from_rgb(127,176,242),
        Agent::WorkBuddy=>Color32::from_rgb(76,194,160),Agent::Kimi=>Color32::from_rgb(148,170,231),Agent::Doubao=>Color32::from_rgb(159,161,229)};
    let painter=ui.painter();
    painter.circle_filled(center,size/2.,color.gamma_multiply(0.14));
    let mark=size*0.70;
    brand(ui,Rect::from_center_size(center,egui::Vec2::splat(mark)),Some((agent_provider(agent),RelayIcon::Key)));
}

pub(crate) fn balance(ui:&mut egui::Ui,logo:Option<(Provider,RelayIcon)>,label:&str,amount:&str,ring:Option<(f32,Color32)>,hint:&str) -> egui::Response {
    let scope=ui.horizontal(|ui|{
        ui.spacing_mut().item_spacing.x=4.;
        let (area,_)=ui.allocate_exact_size(egui::vec2(19.,20.),Sense::hover());
        let center=area.center();
        if let Some((remaining,tint))=ring{
            let c=Card::new(ui,center,ui.clip_rect());
            c.ring_centered(0.,0.,8.0,1.7,Color32::from_white_alpha(42));
            if remaining>0. {c.arc(0.,0.,8.,-std::f32::consts::FRAC_PI_2,-std::f32::consts::FRAC_PI_2+std::f32::consts::TAU*(remaining/100.).clamp(0.,1.),1.7,tint);}
        }
        let size=if ring.is_some(){11.}else{16.};
        brand(ui,Rect::from_center_size(center,egui::Vec2::splat(size)),logo);
        ui.label(egui::RichText::new(label).size(11.).color(theme::GRAY));
        ui.label(egui::RichText::new(amount).size(11.).strong().color(theme::WHITE));
    });
    scope.response.on_hover_text(hint)
}

fn label(ui:&egui::Ui,bounds:Rect,value:&str,size:f32,weight:W,color:Color32){
    if bounds.width()<2. {return;}
    let mut job=egui::text::LayoutJob::simple_singleline(value.to_owned(),theme::font(size,weight),color);
    job.wrap.max_width=bounds.width();job.wrap.max_rows=1;job.wrap.break_anywhere=true;
    let galley=ui.fonts(|f|f.layout_job(job));
    let at=egui::pos2(bounds.left(),bounds.center().y-galley.size().y/2.);
    ui.painter().galley(at,galley,color);
}

pub(crate) fn time(at:i64)->String{
    let minutes=(chrono::Utc::now().timestamp_millis().saturating_sub(at)/60_000).max(0);
    match minutes {0=>"刚刚".into(),1..=59=>format!("{minutes} 分"),_=>chrono::DateTime::from_timestamp_millis(at)
        .map(|t|t.with_timezone(&chrono::Local).format("%H:%M").to_string()).unwrap_or_default()}
}

pub(crate) enum Action { Open, History(u64), Reply, Delete }

/// Track horizontal intent without capturing vertical scrolling in the history.
fn swipe(ui:&mut egui::Ui, area:Rect, id:egui::Id)->(Rect,bool,bool) {
    let state=id.with("swipe");
    let (mut revealed,mut drag,mut tracking,mut wheel)=ui.data(|d|d.get_temp::<(bool,f32,bool,f32)>(state)).unwrap_or_default();
    let (press,pos,down,start,released,scroll,escape)=ui.input(|i|(i.pointer.press_origin(),i.pointer.interact_pos(),i.pointer.primary_down(),
        i.pointer.primary_pressed(),i.pointer.primary_released(),i.raw_scroll_delta,i.key_pressed(egui::Key::Escape)));
    let hovered=pos.is_some_and(|p|area.contains(p));
    if start {tracking=hovered;drag=0.0;wheel=0.0;if !hovered{revealed=false;}}
    if tracking && down {
        if let (Some(from),Some(to))=(press,pos){
            let delta=to-from;
            if delta.y.abs()>12.0 && delta.y.abs()>delta.x.abs(){tracking=false;drag=0.0;}
            else if delta.x.abs()>6.0{drag=delta.x;}
        }
    }
    let swiped=tracking && released && drag.abs()>16.0;
    if released{if swiped{revealed=drag<0.0;}tracking=false;drag=0.0;}
    if hovered && scroll.x.abs()>scroll.y.abs() && scroll.x!=0.0 {
        wheel+=scroll.x;
        if wheel.abs()>18.0 {revealed=wheel<0.0;wheel=0.0;}
    }
    if escape || !hovered && !tracking {wheel=0.0;if escape{revealed=false;}}
    let resting=ui.ctx().animate_bool_with_time(id.with("swipe-slide"),revealed,0.14)*55.0;
    let offset=(resting-drag).clamp(0.0,55.0);
    ui.data_mut(|d|d.insert_temp(state,(revealed,drag,tracking,wheel)));
    let mut deleted=false;
    if offset>1.0 {
        let button=Rect::from_min_max(egui::pos2(area.right()-offset,area.top()+2.0),area.right_bottom()-egui::vec2(0.0,2.0));
        ui.painter().rect_filled(button,6.0,Color32::from_rgb(153,49,57));
        if offset>32.0 {ui.painter().text(button.center(),egui::Align2::CENTER_CENTER,"删除",theme::font(12.,W::Semibold),Color32::WHITE);}
        if revealed && !swiped{
            let hit=ui.interact(button,id.with("delete"),Sense::click());
            hit.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,"删除"));
            deleted=hit.clicked();
        }
    }
    (Rect::from_min_max(area.left_top(),area.right_bottom()-egui::vec2(offset,0.0)),deleted,swiped)
}

pub(crate) fn reply_item(ui:&mut egui::Ui,r:&AgentReply)->bool{
    let id=ui.id().with(("agent-message",r.id));
    let width=ui.available_width().max(32.0);
    let text=ui.painter().layout(r.text.clone(),theme::font(13.0,W::Regular),theme::WHITE,(width-12.0).max(18.0));
    let (area,_)=ui.allocate_exact_size(egui::vec2(width,text.size().y+25.0),Sense::hover());
    let (visible,mut delete,_)=swipe(ui,area,id);
    let painter=ui.painter().with_clip_rect(visible.intersect(ui.clip_rect()));
    let x=area.left()+4.0-(area.width()-visible.width());
    painter.text(egui::pos2(x,area.top()+1.),egui::Align2::LEFT_TOP,time(r.at),theme::font(10.,W::Regular),theme::GRAY);
    painter.galley(egui::pos2(x,area.top()+18.0),text,theme::WHITE);
    let hit=ui.interact(visible,id,Sense::click());
    hit.context_menu(|ui|{
        if ui.button("复制回复").clicked(){ui.ctx().copy_text(r.text.clone());ui.close_menu();}
        if ui.button("删除这条回复").clicked(){delete=true;ui.close_menu();}
    });
    delete
}

pub(crate) fn row(ui:&mut egui::Ui,session:&Session,latest:&AgentReply,count:usize,unread:bool)->Option<Action>{
    let e=&session.event;
    let clock=time(latest.at);
    let source=e.agent.name();
    let unnamed=format!("{source} 对话");
    let title=[e.origin.title.as_str(),e.workspace.as_str()].into_iter()
        .map(str::trim).find(|value|!value.is_empty()).unwrap_or(&unnamed);
    let snippet=latest.summary.as_str();
    let (area,_)=ui.allocate_exact_size(egui::vec2(ui.available_width(),50.),Sense::hover());
    let main_id=ui.id().with((e.agent.key(),e.session.as_str(),"open"));
    let (area,deleted,swiped)=swipe(ui,area,main_id);
    if deleted{return Some(Action::Delete);}
    let right=area.right()-3.0;
    let reply_box=Rect::from_min_max(egui::pos2(right-37.,area.center().y+1.),egui::pos2(right,area.bottom()));
    let history=Rect::from_min_max(egui::pos2(reply_box.left()-63.,area.center().y+1.),reply_box.left_bottom());
    let main=ui.interact(area,main_id,Sense::click());
    let mut menu=None;
    main.context_menu(|ui|{
        if ui.button("回复会话").clicked(){menu=Some(Action::Reply);ui.close_menu();}
        if ui.button("删除会话").clicked(){menu=Some(Action::Delete);ui.close_menu();}
    });
    if menu.is_some(){return menu;}
    let reply=ui.interact(reply_box,main_id.with("reply"),Sense::click()).on_hover_text("在岛上回复这条会话");
    reply.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,"回复"));
    ui.painter().text(reply_box.center(),egui::Align2::CENTER_CENTER,"回复",theme::font(11.,W::Semibold),super::ACCENT);
    if reply.clicked()&&!swiped{return Some(Action::Reply);}
    main.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,format!("在 {source} 打开{title}")));
    let history_btn=ui.interact(history,main_id.with("replies"),Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("在岛内查看最终答复");
    history_btn.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,true,format!("{count} 条回复")));
    if main.hovered()&&!history_btn.hovered() || main.has_focus(){ui.painter().rect_filled(area,7.,Color32::from_white_alpha(13));}
    source_badge(ui,egui::pos2(area.left()+15.,area.center().y),e.agent,27.);
    if unread { ui.painter().circle_filled(egui::pos2(area.left()+25.,area.center().y-9.),2.8,super::ACCENT); }
    let x=area.left()+36.;
    let t=area.top();
    let bounds=|left,right,top,bottom|Rect::from_min_max(egui::pos2(left,t+top),egui::pos2(right,t+bottom));
    let right=area.right()-4.;
    let status_text=format!("已回复 · {clock}");
    let status_width=ui.fonts(|f|f.layout_no_wrap(status_text.clone(),theme::font(10.,W::Regular),theme::GRAY).size().x);
    let sx=right-status_width;
    label(ui,bounds(x,sx-15.,3.,25.),title,12.5,W::Semibold,theme::WHITE);
    ui.painter().circle_filled(egui::pos2(sx-6.,t+14.),2.4,theme::GRAY);
    label(ui,bounds(sx,right+1.,4.,24.),&status_text,10.,W::Regular,theme::GRAY);
    let source_width=ui.fonts(|f|f.layout_no_wrap(source.to_owned(),theme::font(11.,W::Semibold),theme::WHITE).size().x);
    label(ui,bounds(x,x+source_width+1.,23.,45.),source,11.,W::Semibold,theme::WHITE);
    let end=history.left()-5.;
    label(ui,bounds(x+source_width+5.,end,23.,45.),snippet,11.,W::Regular,theme::GRAY);
    ui.painter().hline(x..=right,area.bottom()-0.5,egui::Stroke::new(0.55,Color32::from_white_alpha(23)));
    let rect=history.shrink2(egui::vec2(1.,3.));
    if history_btn.hovered()||history_btn.has_focus(){ui.painter().rect_filled(rect,5.,Color32::from_white_alpha(23));}
    ui.painter().text(rect.center(),egui::Align2::CENTER_CENTER,format!("{count} 条回复"),theme::font(10.5,W::Regular),super::ACCENT);
    if history_btn.clicked()&&!swiped{return Some(Action::History(latest.id));}
    if !swiped && main.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("在 {source} 打开这条会话")).clicked(){Some(Action::Open)}else{None}
}
