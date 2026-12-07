use super::*;
use std::sync::{Arc,OnceLock};

impl App {
    fn present_toast(&mut self,message:String,below:bool) {
        self.toast_below=below;
        self.toast=Some((message,self.t));
    }
    pub fn say(&mut self,message:impl Into<String>){self.present_toast(message.into(),false);}
    pub(crate) fn notify_below(&mut self, message: String) { self.present_toast(message, true); }
    pub fn messenger_unavailable(&mut self,message:impl Into<String>){self.present_toast(message.into(),true);}
    pub(crate) fn code_copied(&mut self,_sensitive:&str){self.present_toast(crate::tr!("验证码已复制","Code copied").into(),true);}

    pub(crate) fn mail_code_hidden(&self,item:&mail::Item)->bool {
        let delay=self.settings.mail_code_hide_seconds;
        self.mail.privacy.hidden(item,self.t,delay)
    }
    pub(crate) fn reveal_mail_code(&mut self,item:&mail::Item){let now=self.t;self.mail.privacy.reveal(item,now);}

    pub(super) fn update_mail_code_alerts(&mut self,env:&Env) {
        use crate::extras::AlertSource::MailCode;
        let unseen=std::mem::take(&mut self.mail.code_alerts);
        let quiet=env.fullscreen_hidden||env.screen_locked;
        let may_show=!quiet && self.settings.notifications && self.settings.mail_code && self.settings.mail_code_popup
            && self.mail_active() && self.browser_minimal_active && !self.open && !self.hold_open && self.position_drag.is_none();
        let now=self.t;let delay=self.settings.mail_code_hide_seconds;
        let mail=&self.mail;
        let valid=|a:&Alert| {
            let MailCode(account,uid)=&a.source else{return true;};
            may_show && now-a.at<a.duration && mail.alert_code_item(account,*uid,now,delay).is_some()
        };
        self.alerts.retain(valid);
        for slot in [&mut self.notice,&mut self.hud_notice] {
            if slot.as_ref().is_some_and(|value|!valid(value)){slot.take();}
        }
        if quiet{return;}
        for (account,uid,body) in unseen {
            if may_show && self.mail.alert_code_item(&account,uid,now,delay).is_some(){self.mail_code_alert(account,uid,body);}
            else{self.new_mail_alert(body);}
        }
    }

    pub(crate) fn mail_body_lines(&mut self,item:&mail::Item)->Arc<Vec<crate::mail_format::Line>> {
        let hit=self.mail_lines_cache.iter().position(|row|row.2==item.uid && Arc::ptr_eq(&row.0,&item.summary) && Arc::ptr_eq(&row.1,&item.html));
        if let Some(i)=hit {
            // Keep the most recently viewed body across a third insertion.
            let recent=self.mail_lines_cache.remove(i);
            let view=Arc::clone(&recent.3);
            self.mail_lines_cache.push(recent);
            return view;
        }
        let body=Arc::new(crate::mail_format::item_lines(item));
        if self.mail_lines_cache.len()>=2 {self.mail_lines_cache.remove(0);}
        self.mail_lines_cache.push((Arc::clone(&item.summary),Arc::clone(&item.html),item.uid,Arc::clone(&body)));
        body
    }
    pub(crate) fn display_mail(&self,item:&mail::Item)->mail::Item {
        let mut result=item.clone();
        if !self.mail_code_hidden(item){return result;}
        let Some(code)=result.code.take() else{return result;};
        for text in [&mut result.subject,&mut result.from] {*text=crate::mail_privacy::mask(text,&code);}
        if let Some(meeting)=result.meeting.as_mut(){meeting.title=crate::mail_privacy::mask(&meeting.title,&code);}
        static HIDDEN_HTML:OnceLock<Arc<str>>=OnceLock::new();
        result.links.clear();
        result.html=Arc::clone(HIDDEN_HTML.get_or_init(||Arc::from("")));
        result.summary=self.mail.privacy.masked_body(item);
        result
    }
    pub(super) fn toast_layer(&mut self,c:&Card,base_y:f32)->Option<Rect>{
        let (original,at)=self.toast.as_ref()?;
        let age=(self.t-at) as f32;
        if age>2.4{self.toast.take();return None;}
        let card=c.faded(smoothstep(0.,0.16,age)*(1.-smoothstep(2.1,2.4,age)));
        let text=card.fit(original,size::BODY,W::Regular,310.);
        let width=26.+card.text_w(&text,size::BODY,W::Regular);
        let x=(PW-width)*0.5;
        let y=base_y+lerp(6.,0.,anim::ease_out_cubic(age/0.3));
        card.fill(x,y,width,22.,11.,Color32::from_rgb(44,44,48));
        card.text(PW*0.5,y+15.,&text,size::BODY,W::Regular,theme::WHITE,H::Center);
        Some(card.rect(x,y,width,22.))
    }
}
