use crate::{agent_bridge::{Agent,Delivery,Event,Stage},messenger::Unread};
use std::{collections::{HashMap,HashSet,VecDeque},sync::{atomic::Ordering,mpsc},time::{Duration,Instant}};

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub(crate) enum View { #[default] Agent, Messages, Home, Controls, Clipboard, Original }
#[derive(Clone,Debug)]
pub(crate) enum Target {
    Windows { app_id:String, client:Option<crate::messenger::Messenger>, unread:Option<Unread>, chat:String },
    Mail(String,u32),
}
#[derive(Clone)]
pub(crate) struct Message {
    pub id:u64, pub source:String, pub time:String, fingerprint:u64,
    pub group:String, pub target:Target, pub unread:bool, pub generic:bool, pub arrived:Instant,
    pub quiet:bool, pub mentioned:bool, pub process_start:Option<u64>, pub toast:Option<(u32,i64)>,
}
impl Message {
    pub(crate) fn notification_face(&self) -> usize {
        if matches!(self.target, Target::Mail(..)) { 57 } else { 25 }
    }
    pub(crate) fn source_key(&self)->&str {
        match &self.target {
            Target::Mail(..)=>"mail:internal",
            Target::Windows{client:Some(c),..}=>c.name(),
            Target::Windows{app_id,..} if !app_id.is_empty()=>app_id,
            _=>&self.source,
        }
    }
}
pub(crate) struct SourceBadge {
    index:usize, pub count:usize, pub latest:u64,
}
impl SourceBadge {
    pub fn message<'a>(&self,desk:&'a Desk)->Option<&'a Message>{
        desk.inbox.get(self.index).filter(|m|m.id==self.latest)
            .or_else(||desk.inbox.iter().find(|m|m.id==self.latest))
            .filter(|m|m.unread && !m.quiet)
    }
}
pub(crate) struct Session {pub event:Event, pub seen:Instant, pub first:Instant, pub at:i64}
pub(crate) struct AgentReply {
    pub id:u64,pub agent:Agent,pub session:String,pub workspace:String,pub at:i64,
    pub text:String,pub summary:String,pub asks:bool,turn:String,message_id:bool,alternate_id:String,
}
pub(crate) struct Approval {pub id:u64,pub delivery:Delivery}
#[derive(Default)]
pub(crate) struct Desk {
    pub replies:VecDeque<AgentReply>,pub reply_queue:VecDeque<u64>,pub reply_selected:Option<u64>,
    pub view:View, pub inbox:VecDeque<Message>, pub sessions:VecDeque<Session>, pub approvals:Vec<Approval>,
    pub view_entered:Option<f64>,
    pub clearing_surface:Option<(View,f32,f64)>,
    pub selected:Option<u64>, pub source:Option<String>, pub approval:Option<u64>,
    pub composer: Option<crate::island_reply::Composer>,
    pub sending: Option<mpsc::Receiver<crate::island_reply::Receipt>>,
    pub dismissed:crate::island_reply::Dismissed,
    pub connections: Option<Vec<(Agent, Connection)>>,
    pub hook_sources:Vec<Agent>, pub local_sources:Vec<Agent>, pub activity_alert:Option<Stage>,
    pub(crate) face_event:Option<crate::dabai::AgentExpression>,
    #[cfg(windows)] pub monitor:Option<crate::local_sessions::Monitor>,
    pub connection_feedback: String,
    pub failed_sources:Vec<Agent>,
    pub jump_feedback:String, pub jump_result:Option<mpsc::Receiver<String>>,
    #[cfg(test)] pub test_jump:Option<(Agent,String)>,
    pub setup:bool,pub feedback:String,pub overflow:bool,pub message_focus:Option<u64>,
    pub pending:Option<(u64,Instant)>,pub muted:HashSet<String>,
    pub receiver:Option<mpsc::Receiver<Delivery>>, pub activation:Option<mpsc::Receiver<String>>,
    pub source_mask: Option<u16>,
    cleared_toasts:VecDeque<(u32,i64)>,
    serial:u64,
}
pub(crate) fn placeholder(s:&str)->bool{
    matches!(s.trim(),"有新消息"|"收到新通知"|"收到一条新消息"|"收到一条消息"|"你收到了一条消息"|"你收到一条新消息"|"你收到了一条新消息"|"You have a new message")
}
fn group_key(source:&str,sender:&str)->String {
    let mut value=source.to_owned();value.push('\0');value.push_str(sender);
    ring::digest::digest(&ring::digest::SHA256,value.as_bytes()).as_ref().iter().map(|b|format!("{b:02x}")).collect()
}
fn is_mention(body:&str)->bool {
    let first=body.trim_start();
    ["[有人@我]","[有人@你]","[有人@我了]","[有人@我了！]","[You were mentioned]","[Mentioned you]"].iter().any(|s|first.starts_with(s))
        || first.split_once('\n').is_some_and(|(title,_)|title.ends_with("提到了你")||title.ends_with(" mentioned you"))
}
impl Desk {
    pub fn load()->Self{
        let mut desk=Self{dismissed:crate::island_reply::Dismissed::load(),..Default::default()};
        if !cfg!(test) {desk.muted=std::fs::read(crate::model::config_dir().join("muted-conversations.json")).ok()
            .and_then(|s|serde_json::from_slice(&s).ok()).unwrap_or_default();}
        desk
    }
    fn next(&mut self)->u64{self.serial+=1;self.serial}
    pub fn toggle_mute(&mut self,key:&str) {
        if !self.muted.remove(key){
            self.muted.insert(key.to_owned());
            for m in &mut self.inbox {if m.group==key && !m.mentioned{m.quiet=true;}}
        }
        if !cfg!(test) {if let Ok(data)=serde_json::to_vec(&self.muted){
            let _=crate::model::atomic_write(&crate::model::config_dir().join("muted-conversations.json"),&data);
        }}
    }
    pub fn add(&mut self,source:&str,sender:&str,body:&str,target:Target,generic:bool){
        self.add_message(source,sender,body,target,generic,false,None)
    }
    pub(crate) fn add_message(&mut self,source:&str,sender:&str,body:&str,target:Target,generic:bool,marked_me:bool,toast:Option<(u32,i64)>){
        if toast.is_some_and(|key|self.cleared_toasts.contains(&key)){return;}
        let exact=toast.and_then(|key|self.inbox.iter().position(|m|m.toast==Some(key)&&m.source==source));
        if exact.is_some_and(|i|generic && !self.inbox[i].generic){return;}
        let now=Instant::now();
        let group=if sender.is_empty(){String::new()}else{group_key(source,sender)};
        let mention=marked_me || is_mention(body)||is_mention(sender) || sender.ends_with("提到了你") || sender.ends_with(" mentioned you");
        let pid=|t:&Target|match t{Target::Windows{unread,..}=>unread.map_or(0,|u|u.pid),_=>0};
        let from_toast=|t:&Target|matches!(t,Target::Windows{app_id,..} if !app_id.is_empty());
        let compatible=|m:&Message|m.source==source && (toast.is_none()||m.toast.is_none()||m.toast==toast)
            && (pid(&m.target)==0||pid(&target)==0||pid(&m.target)==pid(&target));
        // Pair duplicate signals without keeping a copy of the notification text.
        let fingerprint={
            use std::hash::{Hash,Hasher};
            let mut digest=std::collections::hash_map::DefaultHasher::new();
            (sender,body).hash(&mut digest); digest.finish()
        };
        if exact.is_none() && !generic && self.inbox.iter().any(|m|compatible(m)&&!m.generic && m.fingerprint==fingerprint && (from_toast(&m.target)!=from_toast(&target) || pid(&target)!=0 && pid(&target)==pid(&m.target)) && m.arrived.elapsed()<Duration::from_secs(2)){
            return;
        }
        let mut candidates=self.inbox.iter().enumerate().filter(|(_,m)|compatible(m)&&m.generic!=generic && m.arrived.elapsed()<Duration::from_secs(if generic{4}else{12}));
        let candidate=candidates.next().map(|(i,_)|i);
        if exact.is_none() && generic && candidate.is_some(){return;}
        let matched=exact.or_else(||candidate.filter(|_|candidates.next().is_none()));
        let old=matched.and_then(|i|self.inbox.remove(i));
        // Keep the same badge, read state, selected detail and popup when a preview arrives late.
        let unread=old.as_ref().is_none_or(|m|m.unread);
        let already_shown=old.as_ref().is_some_and(|m|self.pending.is_none_or(|(id,_)|id!=m.id));
        let mut target=target;
        if let (Some(m),Target::Windows{unread:incoming,..})=(&old,&mut target){
            if let Target::Windows{unread:earlier,..}=&m.target{if incoming.is_none(){*incoming=*earlier;}}
        }
        let source_key=format!("{}:",group_key(source,""));
        let group=if group.is_empty(){group}else{format!("{source_key}{group}")};
        let quiet=self.muted.contains(&group) && !mention
            || generic && self.muted.iter().any(|key|key.starts_with(&source_key));
        let toast=toast.or_else(||old.as_ref().and_then(|m|m.toast));
        let id=old.map(|m|m.id).unwrap_or_else(||self.next());
        #[cfg(windows)]
        let process_start=crate::conversation::process_identity(pid(&target));
        #[cfg(not(windows))]
        let process_start=None;
        self.inbox.push_front(Message{id,source:source.into(),fingerprint,time:chrono::Local::now().format("%H:%M").to_string(),
            group,target,unread,generic,arrived:now,quiet,mentioned:mention,process_start,toast});
        self.inbox.truncate(80);
        if quiet&&self.pending.is_some_and(|(pending,_)|pending==id){self.pending=None;}
        if !quiet&&!already_shown{self.pending=Some((id,now+if generic{Duration::from_millis(900)}else{Duration::ZERO}));}
    }
    pub fn select_message(&mut self,id:u64){
        if self.inbox.iter().any(|m|m.id==id) {self.view=View::Messages;self.selected=Some(id);self.source=None;self.overflow=false;}
    }
    pub fn unread_sources(&self)->Vec<SourceBadge>{
        let mut sources:Vec<SourceBadge>=Vec::new();
        for (index,msg) in self.inbox.iter().enumerate().rev().filter(|(_,m)|m.unread && !m.quiet) {
            if let Some(s)=sources.iter_mut().find(|s|self.inbox[s.index].source_key()==msg.source_key()){
                s.count+=1;
                s.index=index;
                s.latest=msg.id;
            } else {
                sources.push(SourceBadge{index,count:1,latest:msg.id});
            }
        }
        sources
    }
    pub fn mark_read(&mut self,id:u64){
        if let Some(m)=self.inbox.iter_mut().find(|m|m.id==id){m.unread=false;}
        if self.message_focus==Some(id){self.message_focus=None;}
        if self.pending.is_some_and(|(pending,_)|pending==id){self.pending=None;}
    }
    pub fn clear_inbox(&mut self){
        self.cleared_toasts.extend(self.inbox.iter().filter_map(|m|m.toast));
        while self.cleared_toasts.len()>160{self.cleared_toasts.pop_front();}
        self.inbox.clear();
        self.selected=None;
        self.message_focus=None;
        self.pending=None;
    }
    pub fn read_all_messages(&mut self) {
        for message in &mut self.inbox { message.unread = false; }
        self.pending = None;
        self.message_focus = None;
    }
    pub(crate) fn read_agent_thread(&mut self, agent: Agent, id: &str) {
        if let Some(at) = self.replies.iter().filter(|r| r.agent == agent && r.session == id).map(|r| r.at).max() {
            self.dismissed.read_thread(agent, id, at);
        }
        self.reply_queue.retain(|queued| !self.replies.iter().any(|r| r.id == *queued && r.agent == agent && r.session == id));
    }
    pub(crate) fn answered_sessions(&self) -> impl Iterator<Item = (&Session, &AgentReply, usize)> {
        let mut answers = HashMap::new();
        for reply in &self.replies {
            let (latest, count) = answers.entry((reply.agent.key(), reply.session.as_str())).or_insert((reply, 0));
            if reply.at > latest.at { *latest = reply; }
            *count += 1;
        }
        self.sessions.iter().filter_map(move |session| {
            let (latest, count) = answers.get(&(session.event.agent.key(),session.event.session.as_str()))?;
            Some((session, *latest, *count))
        })
    }
    pub(crate) fn read_all_agents(&mut self, clear: bool) {
        // A global watermark also covers older results delivered by a rescan after this click.
        let through = self.replies.iter().map(|r| r.at).max().unwrap_or_default()
            .max(chrono::Utc::now().timestamp_millis());
        self.dismissed.read_all(through, clear);
        self.reply_queue.clear();
        if self.approvals.is_empty() { self.activity_alert = None; }
        if clear {
            self.sessions.retain(|s| self.approvals.iter().any(|a| {
                a.delivery.event.agent == s.event.agent && a.delivery.event.session == s.event.session
            }));
            self.replies.clear();
            self.reply_selected = None;
        }
    }
    fn note_activity(&mut self,stage:Stage){
        let priority=|s|match s {Stage::Approval=>4,Stage::Waiting=>3,Stage::Failed|Stage::Complete=>2,Stage::Running=>1,_=>0};
        if self.activity_alert.is_none_or(|earlier|priority(stage)>=priority(earlier)){self.activity_alert=Some(stage);}
    }
    pub(crate) fn remember_reply(&mut self,event:&mut Event,at:i64,notify:bool) -> bool {
        let Some(reply)=event.reply.take() else{return false};
        if self.dismissed.thread(event.agent,&event.session,at)||self.dismissed.message(event.agent,&event.session,&reply.turn,&reply.text,at){return false;}
        let duplicate=self.replies.iter_mut().find(|r|r.agent==event.agent && r.session==event.session && r.text==reply.text &&
            (!reply.turn.is_empty() && (r.turn==reply.turn || r.alternate_id==reply.turn) ||
             (r.turn.is_empty()||reply.turn.is_empty()) && r.at.abs_diff(at)<=15_000 ||
             r.message_id!=reply.message_id && r.alternate_id.is_empty() && r.at.abs_diff(at)<=30_000));
        if let Some(previous)=duplicate{
            if previous.turn.is_empty(){previous.turn=reply.turn;previous.message_id=reply.message_id;}
            else if previous.turn!=reply.turn && previous.message_id!=reply.message_id && previous.alternate_id.is_empty(){
                previous.alternate_id=reply.turn;
            }
            if previous.workspace.is_empty(){previous.workspace=event.workspace.clone();}
            return false;
        }
        let id=self.next();
        let item=AgentReply{id,agent:event.agent,session:event.session.clone(),workspace:event.workspace.clone(),at,
            summary:reply.preview(),asks:reply.asks_user(),text:reply.text,turn:reply.turn,message_id:reply.message_id,alternate_id:String::new()};
        let position=self.replies.partition_point(|r|r.at>at);
        self.replies.insert(position,item);
        if notify && self.dismissed.unread(event.agent,&event.session,at) {
            self.reply_queue.retain(|old|!self.replies.iter().any(|r|r.id==*old && r.agent==event.agent && r.session==event.session));
            self.reply_queue.push_back(id);
            self.note_activity(Stage::Complete);
        }
        while self.replies.len()>96 {
            let old=self.replies.pop_back().unwrap().id;
            self.reply_queue.retain(|&queued|queued!=old);
            if self.reply_selected==Some(old){self.reply_selected=None;}
        }
        true
    }
    pub(crate) fn select_reply(&mut self,id:u64){
        self.view=View::Agent;self.setup=false;self.overflow=false;
        self.reply_selected=Some(id);
        self.reply_queue.retain(|&other|other!=id);
    }
    fn enrich_session(&mut self,event:&mut Event){
        crate::agent_conversation::normalize_id(&mut event.session);
        if let Some(previous)=self.sessions.iter_mut().find(|s|s.event.agent==event.agent && s.event.session==event.session){
            previous.event.origin.merge(&event.origin);
            event.origin=previous.event.origin.clone();
            if event.workspace.is_empty(){event.workspace=previous.event.workspace.clone();}
            else if previous.event.workspace.is_empty(){previous.event.workspace=event.workspace.clone();}
        }
    }
    pub(crate) fn dismiss_thread(&mut self,agent:Agent,id:&str){
        if self.approvals.iter().any(|a|a.delivery.event.agent==agent && a.delivery.event.session==id){self.jump_feedback="请先处理这条会话的审批。".into();return;}
        self.dismissed.hide(agent,id,None);
        self.sessions.retain(|s|s.event.agent!=agent||s.event.session!=id);
        self.replies.retain(|r|r.agent!=agent||r.session!=id);
        self.reply_queue.retain(|id|self.replies.iter().any(|r|r.id==*id));
        if self.reply_selected.is_some_and(|id|!self.replies.iter().any(|r|r.id==id)){self.reply_selected=None;}
    }
    pub(crate) fn dismiss_reply(&mut self,id:u64){
        let Some(i)=self.replies.iter().position(|r|r.id==id)else{return};
        let r=self.replies.remove(i).unwrap();
        self.dismissed.hide(r.agent,&r.session,Some((&r.turn,&r.text,r.at)));
        if !r.alternate_id.is_empty(){self.dismissed.hide(r.agent,&r.session,Some((&r.alternate_id,&r.text,r.at)));}
        self.reply_queue.retain(|item|*item!=id);
        if self.reply_selected==Some(id){self.reply_selected=self.replies.iter().find(|n|n.agent==r.agent&&n.session==r.session).map(|n|n.id);}
    }
    pub(crate) fn begin_reply(&mut self,agent:Agent,id:String){
        if self.sending.is_some(){return;}
        self.composer=Some(crate::island_reply::Composer{agent,id,draft:String::new(),feedback:String::new(),focus:true});
        self.view=View::Agent;self.setup=false;
    }
    pub(crate) fn collect_sent_reply(&mut self){
        let Some(result)=self.sending.as_ref().and_then(|rx|match rx.try_recv(){
            Ok(r)=>Some(Ok(r)),Err(mpsc::TryRecvError::Disconnected)=>Some(Err(())),_=>None}) else{return};
        self.sending=None;
        let Ok((agent,id,result))=result else{if let Some(c)=&mut self.composer{c.feedback="回复进程已结束，请核对原会话。".into();}return;};
        match result{
            Ok(answer)=>{
                self.composer=None;self.jump_feedback="已提交到原会话".into();
                if let Some(row)=self.sessions.iter().find(|s|s.event.agent==agent&&s.event.session==id){
                    let mut event=row.event.clone();
                    event.reply=crate::agent_reply::ReplyText::new(&answer,None);
                    if !answer.is_empty()&&!self.replies.iter().any(|r|r.agent==agent&&r.session==id&&r.text==answer&&chrono::Utc::now().timestamp_millis().abs_diff(r.at)<90_000){
                        self.remember_reply(&mut event,chrono::Utc::now().timestamp_millis(),false);
                    }
                    self.reply_selected=self.replies.iter().find(|r|r.agent==agent&&r.session==id).map(|r|r.id);
                }
            },
            Err(error)=>if let Some(c)=&mut self.composer{c.feedback=error;},
        }
    }
    pub(crate) fn open_thread(&mut self,agent:Agent,id:&str,ctx:&eframe::egui::Context){
        let Some(row)=self.sessions.iter().find(|s|s.event.agent==agent&&s.event.session==id) else{self.jump_feedback="这条会话已经移出最近活动。".into();return;};
        let origin=row.event.origin.clone();
        self.jump_feedback.clear();
        #[cfg(test)] {let _=(origin,ctx);self.test_jump=Some((agent,id.to_owned()));}
        #[cfg(not(test))] {
            let (tx,rx)=mpsc::channel();self.jump_result=Some(rx);
            let id=id.to_owned();let ctx=ctx.clone();
            std::thread::spawn(move||{let result=crate::agent_conversation::open(agent,&id,&origin);
                let _=tx.send(result.err().unwrap_or_default());ctx.request_repaint();});
        }
    }
    pub fn receive(&mut self,mut d:Delivery,locked:bool) {
        let now=chrono::Utc::now().timestamp_millis();
        let at=d.event.produced_at.unwrap_or(now).clamp(0,now);
        self.enrich_session(&mut d.event);
        let approval=d.event.stage==Stage::Approval && d.reply.is_some();
        if !approval && self.dismissed.thread(d.event.agent,&d.event.session,at){return;}
        let new_reply=if d.event.stage==Stage::Complete {
            let latest=self.replies.iter().find(|r|r.agent==d.event.agent && r.session==d.event.session);
            let notify=!locked && now.saturating_sub(at)<120_000 && latest.is_none_or(|r|r.at<=at);
            self.remember_reply(&mut d.event,at,notify)
        } else {d.event.reply=None;false};
        let event=d.event.clone();let id=self.next();
        self.failed_sources.retain(|a|*a!=event.agent);
        if !self.hook_sources.contains(&event.agent){self.hook_sources.push(event.agent);}
        let previous=self.sessions.iter().find(|s|s.event.agent==event.agent&&s.event.session==event.session);
        if !approval && previous.is_some_and(|s|s.at>at){return;}
        let first=previous.map(|s|s.first).unwrap_or_else(Instant::now);
        self.received_face_event(&event,at,now,previous.map(|s|s.event.stage),new_reply,!locked);
        if !locked && approval {self.note_activity(Stage::Approval);}
        self.sessions.retain(|s|!(s.event.agent==event.agent&&s.event.session==event.session));
        if matches!(event.stage,Stage::Closed|Stage::Failed|Stage::Complete){
            self.approvals.retain(|r|r.delivery.event.agent!=event.agent||r.delivery.event.session!=event.session);
        }
        self.sessions.push_front(Session{event,seen:Instant::now(),first,at}); self.sessions.truncate(128);
        if d.reply.is_some()&&!locked {
            if self.view==View::Agent {self.setup=false;}
            self.approvals.push(Approval{id,delivery:d});
            if self.approval.is_none(){self.approval=Some(id);}
        }
    }
    #[cfg(windows)]
    pub fn poll_local(&mut self,ctx:&eframe::egui::Context,prefs:&crate::dabai::Preferences,quiet:bool){
        let mask=(prefs.enabled(Agent::Codex),prefs.enabled(Agent::WorkBuddy),prefs.enabled(Agent::Claude));
        if !prefs.local_activity||quiet||mask==(false,false,false){self.monitor=None;return;}
        if self.monitor.as_ref().is_none_or(|monitor|monitor.mask!=mask){
            self.monitor=Some(crate::local_sessions::Monitor::start(mask,ctx.clone()));
        }
        while let Some(batch)=self.monitor.as_ref().and_then(|m|m.events.try_recv().ok()){
            for sample in batch{
                let mut e=sample.event;
                self.enrich_session(&mut e);
                if self.dismissed.thread(e.agent,&e.session,sample.at){continue;}
                let new_reply=self.remember_reply(&mut e,sample.at,sample.notify);
                if !self.local_sources.contains(&e.agent){self.local_sources.push(e.agent);}
                let prior=self.sessions.iter().position(|s|s.event.agent==e.agent&&s.event.session==e.session);
                if self.approvals.iter().any(|a|a.delivery.event.agent==e.agent&&a.delivery.event.session==e.session){continue;}
                if prior.is_some_and(|i|self.sessions[i].at>sample.at || self.sessions[i].at==sample.at && !new_reply){continue;}
                let now=Instant::now();
                let wall=chrono::Utc::now().timestamp_millis();
                let elapsed=wall.saturating_sub(sample.at).clamp(0,86_400_000) as u64;
                let seen=now.checked_sub(Duration::from_millis(elapsed)).unwrap_or(now);
                let previous=prior.and_then(|i|self.sessions.remove(i));
                self.received_face_event(&e,sample.at,wall,previous.as_ref().map(|s|s.event.stage),new_reply,sample.notify);
                let first=previous.map_or(seen,|s|s.first.min(seen));
                self.sessions.push_front(Session{event:e,seen,first,at:sample.at});
            }
            self.sessions.make_contiguous().sort_by_key(|s|std::cmp::Reverse(s.at));
            self.sessions.truncate(128);
        }
    }
    pub fn receipt(&self,agent:Agent,state:Connection)->&'static str{
        if self.hook_sources.contains(&agent){"已收到工具事件"}
        else if self.local_sources.contains(&agent){"已读取本机会话"}
        else if state==Connection::Configured{"等待首个事件"}else{state.label()}
    }
    #[cfg(test)]
    pub fn poll(&mut self,locked:bool){self.poll_enabled(locked,&Default::default());}
    pub fn poll_enabled(&mut self,locked:bool,prefs:&crate::dabai::Preferences){
        self.approvals.retain(|a|prefs.island_approval&&prefs.enabled(a.delivery.event.agent));
        while let Some(d)=self.receiver.as_ref().and_then(|rx|rx.try_recv().ok()){if prefs.enabled(d.event.agent){let defer=locked||(!prefs.island_approval&&d.event.stage==Stage::Approval);self.receive(d,defer);}}
        if let Some(result)=self.jump_result.as_ref().and_then(|rx|rx.try_recv().ok()){self.jump_feedback=result;self.jump_result=None;}
        let now=Instant::now();
        self.approvals.retain(|a|!locked && a.delivery.expires>now && a.delivery.alive.load(Ordering::Acquire));
        if !self.approvals.iter().any(|a|Some(a.id)==self.approval){self.approval=self.approvals.first().map(|a|a.id);}
        for s in &mut self.sessions {
            if s.event.stage==Stage::Approval && !self.approvals.iter().any(|a|a.delivery.event.agent==s.event.agent&&a.delivery.event.session==s.event.session) {
                s.event.stage=Stage::Waiting;s.event.activity="请查看原会话".into();
            }
        }
        self.sessions.retain(|s|s.seen.elapsed()<Duration::from_secs(86400));
        if let Some(reply)=self.activation.as_ref().and_then(|r|r.try_recv().ok()){self.feedback=reply;self.activation=None;}
    }
    pub fn decide(&mut self,id:u64,allow:bool){
        let Some(index)=self.approvals.iter().position(|a|a.id==id)else{return};
        let a=self.approvals.remove(index);
        if a.delivery.expires<=Instant::now()||!a.delivery.alive.load(Ordering::Acquire){return;}
        if a.delivery.reply.as_ref().is_some_and(|tx|tx.try_send(if allow{1}else{2}).is_ok()){
            self.feedback=if allow{"已允许本次操作"}else{"已拒绝本次操作"}.into();
            if let Some(s)=self.sessions.iter_mut().find(|s|s.event.agent==a.delivery.event.agent && s.event.session==a.delivery.event.session) {
                s.event.stage=Stage::Running;s.event.activity=self.feedback.clone();
            }
        }
        self.approval=self.approvals.first().map(|a|a.id);
    }
    pub fn height(&self)->f32 {
        match self.view {
            View::Agent if self.setup=>312.0,
            View::Agent if self.composer.is_some()=>228.0,
            View::Agent if !self.approvals.is_empty()=>278.0,
            View::Agent if self.reply_selected.is_some()=>self.replies.iter().find(|r|Some(r.id)==self.reply_selected)
                .map_or(176.0,|r|(142.0+17.0*r.text.lines().map(|l|l.chars().count().max(1).div_ceil(28).min(16)).take(18).sum::<usize>() as f32).clamp(174.0,330.0)),
            View::Agent => {
                let count = self.answered_sessions().count();
                if count == 0 { 196.0 } else {
                    (119.0 + 59.0 * count as f32 + if self.jump_feedback.is_empty() {0.0} else {30.0}).clamp(180.0,330.0)
                }
            },
            View::Messages=>if self.selected.is_some(){155.0}else{(110.0+51.0*self.inbox.len().max(1) as f32).clamp(206.0,322.0)},
            View::Home|View::Clipboard=>206.0,View::Controls=>248.0,View::Original=>0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Connection { Missing, Available, Configured, Partial, Unreadable, Manual }

impl Connection {
    pub fn label(self)->&'static str {
        match self { Self::Missing=>"未发现配置", Self::Available=>"待连接", Self::Configured=>"已配置",
            Self::Partial=>"待修复", Self::Unreadable=>"配置无法读取", Self::Manual=>"API 接入" }
    }
    pub fn connectable(self)->bool { matches!(self,Self::Available|Self::Partial) }
    pub fn action(self)->&'static str {
        match self { Self::Missing|Self::Available=>"连接", Self::Partial=>"修复", Self::Configured=>"移除钩子",
            Self::Unreadable|Self::Manual=>"查看说明" }
    }
}

const EVENTS:[&str;7]=["SessionStart","UserPromptSubmit","PreToolUse","PostToolUse","PermissionRequest","Stop","SessionEnd"];
fn last_event(agent:Agent)->&'static str {if agent==Agent::Codex{"Interrupt"}else{"Notification"}}

fn json_hook_path(agent:Agent,profile:&std::path::Path)->std::path::PathBuf {
    use std::path::PathBuf;
    match agent {
        Agent::Claude=>std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(||profile.join(".claude")).join("settings.json"),
        Agent::Codex=>std::env::var_os("CODEX_HOME").map(PathBuf::from).unwrap_or_else(||profile.join(".codex")).join("hooks.json"),
        Agent::WorkBuddy=>profile.join(".workbuddy/settings.json"),
        Agent::Kimi|Agent::Doubao=>unreachable!(),
    }
}

fn handler_matches(h:&serde_json::Value, exe:&str, provider:&str, command:&str)->bool {
    h["type"]=="command" && (h["command"]==command ||
        (h["command"]==exe && h["args"]==serde_json::json!(["--agent-hook",provider])))
}

fn connection(agent:Agent, profile:&std::path::Path, exe:&str)->Connection {
    use Connection::*;
    if agent==Agent::Doubao{return Manual;}
    let command=format!("\"{}\" --agent-hook {}",exe.replace('\\',"/"),agent.key());
    let files=if agent==Agent::Kimi {crate::agent_sources::kimi_roots(profile).into_iter().map(|d|d.join("config.toml")).collect()}
        else{vec![json_hook_path(agent,profile)]};
    let mut matched=0;
    for file in &files {
        let meta=match std::fs::metadata(file) {
            Ok(meta)=>meta, Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{continue;}, Err(_)=>return Unreadable,
        };
        if meta.len()>2*1024*1024{return Unreadable;}
        let Ok(text)=std::fs::read_to_string(file) else{return Unreadable;};
        let text=text.trim_start_matches('\u{feff}');
        if agent==Agent::Kimi {
            match crate::agent_sources::kimi_hook_matches(text,&command) {Some(true)=>{},Some(false)=>return Partial,None=>continue}
        } else {
            let Ok(doc)=serde_json::from_str::<serde_json::Value>(text) else{return Unreadable;};
            if !doc.is_object() || doc.get("hooks").is_some_and(|v|!v.is_object()) {return Unreadable;}
            let count=EVENTS.into_iter().chain([last_event(agent)]).filter(|&event|{
                doc["hooks"][event].as_array().into_iter().flatten()
                   .filter_map(|g|g["hooks"].as_array()).flatten().any(|h|handler_matches(h,exe,agent.key(),&command))
            }).count();
            if count==0 {continue;} else if count!=EVENTS.len()+1 {return Partial;}
        }
        matched+=1;
    }
    if matched==files.len(){Configured} else if matched>0{Partial}
    else if files.iter().any(|f|f.parent().is_some_and(|d|d.is_dir())){Available}else{Missing}
}

impl Desk {
    pub fn detect_connections(&mut self) {
        let profile=std::env::var_os("USERPROFILE").map(std::path::PathBuf::from);
        let exe=std::env::current_exe().ok();
        self.connections=Some(Agent::ALL.into_iter().map(|agent|{
            let state=profile.as_deref().zip(exe.as_deref().and_then(|p|p.to_str()))
                .map_or(Connection::Unreadable,|(p,e)|connection(agent,p,e));
            (agent,state)
        }).collect());
    }
    pub fn connect_agent(&mut self, agent:Agent, install:bool) {
        if !install{self.hook_sources.retain(|a|*a!=agent);}
        self.failed_sources.retain(|a|*a!=agent);
        self.connection_feedback=configure(agent,install).unwrap_or_else(|e|{self.failed_sources.push(agent);format!("{}：{e}",agent.name())});
        self.detect_connections();
    }
    pub fn connect_detected(&mut self, prefs:&crate::dabai::Preferences) {
        self.detect_connections();
        let mut configured=Vec::new();let mut failed=Vec::new();self.failed_sources.clear();
        for &(agent,state) in self.connections.as_deref().unwrap_or_default() {
            if state.connectable() && prefs.enabled(agent) {
                match configure(agent,true) { Ok(_)=>configured.push(agent.name()), Err(e)=>{self.failed_sources.push(agent);failed.push(format!("{}：{e}",agent.name()))} }
            }
        }
        let mut parts=Vec::new();
        if !configured.is_empty(){parts.push(format!("已配置 {}。",configured.join("、")));}
        if configured.contains(&Agent::Codex.name()){parts.push("在 Codex「设置 → Hooks」或 /hooks 确认，然后新开会话。".into());}
        else if !configured.is_empty(){parts.push("新开会话后即可在岛上查看。".into());}
        parts.extend(failed);
        self.connection_feedback=if parts.is_empty(){"检测完成，当前没有需要连接的工具。".into()}else{parts.join(" ")};
        self.detect_connections();
    }
}

pub(crate) fn configure(agent:Agent,install:bool)->Result<String,String>{
    let exe=std::env::current_exe().map_err(|e|e.to_string())?;
    let profile=std::env::var_os("USERPROFILE").ok_or("找不到用户配置目录")?;
    if agent==Agent::Kimi{return crate::agent_sources::kimi(std::path::Path::new(&profile),&exe,install);}
    if agent==Agent::Doubao{return Ok("在方舟 Responses 调用方转发生命周期事件，接入示例见「会话与消息.md」。".into());}
    let path=json_hook_path(agent,std::path::Path::new(&profile));
    let exe=exe.to_str().ok_or("程序路径无法编码")?;
    configure_json(&path,agent,exe,install)?;
    if agent==Agent::WorkBuddy {
        let legacy=std::path::Path::new(&profile).join(".codebuddy/settings.json");
        // This path was used by V1.2. Only edit it if this installation registered a handler.
        let command=format!("\"{}\" --agent-hook workbuddy",exe.replace('\\',"/"));
        let owned=std::fs::read_to_string(&legacy).ok()
            .and_then(|s|serde_json::from_str::<serde_json::Value>(s.trim_start_matches('\u{feff}')).ok())
            .is_some_and(|j|EVENTS.into_iter().chain([last_event(agent)]).any(|ev|j["hooks"][ev].as_array().into_iter().flatten()
                .filter_map(|g|g["hooks"].as_array()).flatten().any(|h|handler_matches(h,exe,agent.key(),&command))));
        if owned {configure_json(&legacy,agent,exe,false)?;}
    }
    Ok(if !install {format!("已断开 {}。",agent.name())} else {match agent {
        Agent::Codex=>"Codex 钩子已写入。需要岛上审批时，在 Codex「设置 → Hooks」或 /hooks 确认。".into(),
        Agent::Claude=>"Claude Code 已配置。新开会话，在工具提示时确认 Hook。".into(),
        _=>format!("{} 已配置。新开会话后即可查看状态。",agent.name()),
    }})
}
fn configure_json(path:&std::path::Path,agent:Agent,exe:&str,install:bool)->Result<(),String>{
    if !install && !path.exists() {return Ok(());}
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e|e.to_string())?;
    let old=match std::fs::read(&path){Ok(b)=>Some(b),Err(e)if e.kind()==std::io::ErrorKind::NotFound=>None,Err(e)=>return Err(e.to_string())};
    let mut doc:serde_json::Value=match &old{Some(b)=>serde_json::from_slice(b.strip_prefix(&[0xef,0xbb,0xbf]).unwrap_or(b)).map_err(|_|"原有配置无法解析，已保留原文件")?,None=>serde_json::json!({})};
    let obj=doc.as_object_mut().ok_or("原有配置格式不兼容")?;
    let hooks=obj.entry("hooks").or_insert_with(||serde_json::json!({})).as_object_mut().ok_or("原有 hooks 格式不兼容")?;
    let provider=agent.key();
    // Codex accepts a command string on Windows. Avoid shell expansion in unusual install paths.
    if exe.contains(['%','!','"','\n','\r','$','`']) {return Err("请将程序移至路径只含常规字符的目录再接入".into());}
    let command=format!("\"{}\" --agent-hook {provider}",exe.replace('\\',"/"));
    for event in EVENTS.into_iter().chain([last_event(agent)]){
        if !install&&!hooks.contains_key(event){continue;}
        let groups=hooks.entry(event).or_insert_with(||serde_json::json!([])).as_array_mut().ok_or("原有事件配置格式不兼容")?;
        groups.retain_mut(|group|{
            let Some(handlers)=group.get_mut("hooks").and_then(|v|v.as_array_mut()) else{return true;};
            let before=handlers.len();
            handlers.retain(|h|!handler_matches(h,exe,provider,&command));
            before==0 || !handlers.is_empty()
        });
        if install{
            let timeout=if event=="PermissionRequest"{65}else{3};
            let h=if agent==Agent::Claude{serde_json::json!({"type":"command","command":exe,"args":["--agent-hook",provider],"timeout":timeout})}
                else{serde_json::json!({"type":"command","command":command,"commandWindows":command,"timeout":timeout})};
            let mut group=serde_json::json!({"hooks":[h]});
            if matches!(event,"PreToolUse"|"PostToolUse") {group["matcher"]=serde_json::json!("^(AskUserQuestion|request_user_input|RequestUserInput|mcp__[^ ]*__request_user_input)$");}
            groups.push(group);
        }
    }
    if std::fs::read(&path).ok()!=old{return Err("配置刚被其他程序修改，请重试".into());}
    let mut data=serde_json::to_vec_pretty(&doc).map_err(|e|e.to_string())?;data.push(b'\n');
    if old.as_deref().is_some_and(|bytes|bytes.starts_with(&[0xef,0xbb,0xbf])){data.splice(..0,[0xef,0xbb,0xbf]);}
    if old.as_deref()!=Some(data.as_slice()){crate::model::atomic_write(&path,&data).map_err(|e|e.to_string())?;}
    Ok(())
}
