//! Sources surfaced in the message tab. Additional Windows apps can still arrive through
//! the user's general notification subscription.
use crate::{messenger::Messenger,model::Settings};
use eframe::egui::{self,Color32};

#[derive(Clone,Copy,PartialEq,Eq,Debug)]
pub(crate) enum Source { Client(Messenger), Mail, Windows(usize) }

struct WindowsApp { key:&'static str,name:&'static str,identities:&'static [&'static str],svg:&'static [u8],color:[u8;3] }
const APPS:[WindowsApp;5]=[
    WindowsApp{key:"teams",name:"Teams",identities:&["Microsoft Teams","MSTeams_8wekyb3d8bbwe!MSTeams","com.squirrel.Teams.Teams"],svg:include_bytes!("../assets/message-icons/microsoftteams.svg"),color:[147,150,246]},
    WindowsApp{key:"slack",name:"Slack",identities:&["com.squirrel.slack.slack","91750D7E.Slack_8she8kybcnzg4!Slack"],svg:include_bytes!("../assets/message-icons/slack.svg"),color:[112,213,191]},
    WindowsApp{key:"telegram",name:"Telegram",identities:&["Telegram Desktop","Telegram.TelegramDesktop","TelegramMessengerLLP.TelegramDesktop_t4vj0pshhgkwm!Telegram"],svg:include_bytes!("../assets/message-icons/telegram.svg"),color:[71,186,244]},
    WindowsApp{key:"whatsapp",name:"WhatsApp",identities:&["5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App","WhatsApp Desktop"],svg:include_bytes!("../assets/message-icons/whatsapp.svg"),color:[90,216,139]},
    WindowsApp{key:"discord",name:"Discord",identities:&["com.squirrel.Discord.Discord"],svg:include_bytes!("../assets/message-icons/discord.svg"),color:[144,153,255]},
];
impl Source {
    pub(crate) fn all()->impl Iterator<Item=Self>{
        use Messenger::*;
        [Self::Client(Wechat),Self::Client(Qq),Self::Mail,Self::Client(Feishu),Self::Client(WeCom),Self::Client(DingTalk)].into_iter()
            .chain((0..APPS.len()).map(Self::Windows))
    }
    pub(crate) fn identify(app:&str,id:&str)->Option<Self>{
        if let Some(c)=Messenger::from_notification_id(id).or_else(||Messenger::ALL.into_iter().find(|c|c.adapter().display_names.iter().any(|s|s.eq_ignore_ascii_case(app.trim())))){
            return Some(Self::Client(c));
        }
        if matches!(app,"邮件"|"邮箱"){return Some(Self::Mail);}
        APPS.iter().position(|a|[app,id].iter().any(|v|a.name.eq_ignore_ascii_case(v.trim())||a.identities.iter().any(|alias|alias.eq_ignore_ascii_case(v.trim())))).map(Self::Windows)
    }
    pub(crate) fn sweep(self) -> Option<[Color32;3]> {
        use Messenger::*;
        let rgb=Color32::from_rgb;
        let (base, middle, edge)=match self {
            Self::Client(Wechat) => (rgb(0,76,40),rgb(7,193,96),rgb(101,255,174)),
            Self::Client(DingTalk) => (rgb(7,48,137),rgb(0,137,255),rgb(75,214,255)),
            Self::Client(Qq) => (rgb(14,66,156),rgb(18,183,245),rgb(255,196,59)),
            Self::Client(WeCom) => (rgb(9,51,133),rgb(55,128,255),rgb(80,231,190)),
            Self::Client(Feishu) => (rgb(34,52,177),rgb(63,106,255),rgb(0,225,199)),
            Self::Windows(i) => match APPS.get(i)?.key {
                "teams"=>(rgb(39,27,114),rgb(105,103,220),rgb(185,177,255)),
                "slack"=>(rgb(79,19,69),rgb(224,30,90),rgb(255,193,54)),
                "telegram"=>(rgb(3,72,138),rgb(38,166,232),rgb(129,232,255)),
                "whatsapp"=>(rgb(7,86,75),rgb(20,174,135),rgb(67,240,122)),
                "discord"=>(rgb(46,36,127),rgb(88,101,242),rgb(163,146,255)),
                _=>return None
            },
            Self::Mail => return None,
        };
        Some([base,middle,edge])
    }
    pub(crate) fn name(self)->&'static str{
        match self{Self::Client(c)=>c.name(),Self::Mail=>"邮件",Self::Windows(i)=>APPS[i].name}
    }
    pub(crate) fn label(self)->&'static str{if self==Self::Mail{"邮箱"}else{self.name()}}
    pub(crate) fn enabled(self,s:&Settings)->bool{
        if !s.notifications{return false;}
        match self{Self::Client(c)=>c.enabled(s),Self::Mail=>s.dabai.inbox_mail,
            Self::Windows(i)=>s.dabai.message_sources.iter().any(|k|k==APPS[i].key)}
    }
    pub(crate) fn set(self,s:&mut Settings,on:bool){
        match self{Self::Client(Messenger::Qq)=>s.dabai.inbox_qq=Some(on),Self::Mail=>s.dabai.inbox_mail=on,
            Self::Windows(i)=>{let key=APPS[i].key;s.dabai.message_sources.retain(|k|k!=key);if on{s.dabai.message_sources.push(key.to_owned());}},
            _=>{}}
    }
    pub(crate) fn bit(self)->u16{match self{Self::Client(c)=>1<<(c as u8),Self::Windows(i)=>1<<(5+i),Self::Mail=>1<<15}}
    pub(crate) fn draw(self,c:&crate::paint::Card,x:f32,y:f32,size:f32){
        match self {
            Self::Client(client)=>crate::extras::messenger_icon(&c.scaled(x,y,size/20.),x,y,client),
            Self::Mail=>crate::desk_ui::icon(c,"mail",x-size/2.,y-size/2.,size,Color32::from_rgb(109,183,249)),
            Self::Windows(i)=>{
                let app=&APPS[i];let area=c.rect(x-size/2.,y-size/2.,size,size);
                let img=egui::Image::from_bytes(format!("bytes://inbox/{}.svg",app.key),app.svg).fit_to_exact_size(area.size());
                if let Ok(egui::load::TexturePoll::Ready{texture})=img.load_for_size(c.ui.ctx(),area.size()){
                    crate::skin_paint::mark_colored(texture.id);
                    c.painter.image(texture.id,area,egui::Rect::from_min_max(egui::Pos2::ZERO,egui::pos2(1.,1.)),Color32::from_rgb(app.color[0],app.color[1],app.color[2]));
                }
            }
        }
    }
}

pub(crate) fn message_source(m:&crate::capsule_desk::Message)->Option<Source>{
    match &m.target{crate::capsule_desk::Target::Mail(..)=>Some(Source::Mail),
        crate::capsule_desk::Target::Windows{client:Some(c),..}=>Some(Source::Client(*c)),
        crate::capsule_desk::Target::Windows{app_id,..}=>Source::identify(&m.source,app_id)}
}

pub(crate) fn glyph(ui:&mut egui::Ui,source:Option<Source>,name:&str,size:f32){
    let (r,resp)=ui.allocate_exact_size(egui::Vec2::splat(size+2.),egui::Sense::hover());
    let c=crate::paint::Card::new(ui,r.center(),ui.clip_rect());
    if let Some(source)=source{source.draw(&c,0.,0.,size);}
    else{crate::desk_ui::icon(&c,"messages-square",-size/2.,-size/2.,size,crate::theme::GRAY);}
    resp.on_hover_text(name);
}

pub(crate) fn text_filter(ui: &mut egui::Ui, name: &str, selected: bool) -> bool {
    use crate::theme::{self, W};
    let font = theme::font(10.5, W::Semibold);
    let width = ui.fonts(|f| f.layout_no_wrap(name.to_owned(), font.clone(), theme::WHITE).size().x);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width + 12.0, 25.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, ui.is_enabled(), selected, name));
    if selected || response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 7.0, Color32::from_white_alpha(if selected { 29 } else { 15 }));
    }
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, name, font, if selected { theme::WHITE } else { theme::GRAY });
    response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

pub(crate) fn filter_button(ui:&mut egui::Ui,source:Source,unread:usize,selected:bool)->bool{
    use crate::theme::{self,W};
    let name=source.label();
    let count=if unread==0{String::new()}else if unread>99{"99+".into()}else{unread.to_string()};
    let width=|s:&str|ui.fonts(|f|f.layout_no_wrap(s.into(),theme::font(10.5,W::Semibold),theme::WHITE).size().x);
    let name_width=if selected{width(name)+4.}else{0.};
    let count_width=if unread>0{width(&count)+3.}else{0.};
    let (r,response)=ui.allocate_exact_size(egui::vec2(27.+name_width+count_width,25.),egui::Sense::click());
    response.widget_info(||egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel,true,selected,format!("{name}，{unread} 条未读")));
    if selected||response.hovered()||response.has_focus(){ui.painter().rect_filled(r,7.,Color32::from_white_alpha(if selected{29}else{15}));}
    let c=crate::paint::Card::new(ui,egui::pos2(r.left()+13.,r.center().y),ui.clip_rect());
    source.draw(&c,0.,0.,16.);
    let mut x=r.left()+24.;
    if selected{ui.painter().text(egui::pos2(x,r.center().y),egui::Align2::LEFT_CENTER,name,theme::font(10.5,W::Semibold),theme::WHITE);x+=name_width;}
    if unread>0{ui.painter().text(egui::pos2(x,r.center().y),egui::Align2::LEFT_CENTER,count,theme::font(10.5,W::Semibold),theme::GRAY);}
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("{name} · {unread} 条未读")).clicked()
}
