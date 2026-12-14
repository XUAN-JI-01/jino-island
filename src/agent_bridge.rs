//! Local, one-shot hook connections. Approval belongs to the originating pipe.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{io::{self, Read, Write}, sync::mpsc, time::{Duration, Instant}};

pub(crate) const LIMIT: usize = 64 * 1024;
pub(crate) const WAIT: Duration = Duration::from_secs(55);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum Agent { Claude, Codex, WorkBuddy, Kimi, Doubao }
impl Agent {
    pub(crate) const ALL:[Self;5]=[Self::Claude,Self::Codex,Self::WorkBuddy,Self::Kimi,Self::Doubao];
    pub(crate) fn key(self)->&'static str {match self {Self::Claude=>"claude",Self::Codex=>"codex",Self::WorkBuddy=>"workbuddy",Self::Kimi=>"kimi",Self::Doubao=>"doubao"}}
    pub(crate) fn name(self) -> &'static str { match self { Self::Claude => "Claude Code", Self::Codex => "Codex",Self::WorkBuddy=>"WorkBuddy",Self::Kimi=>"Kimi Code",Self::Doubao=>"豆包 · 方舟" } }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum Stage { Ready, Running, Waiting, Complete, Closed, Failed, Approval }
impl Stage {
    pub(crate) fn label(self) -> &'static str {
        match self { Self::Ready=>"就绪", Self::Running=>"运行中", Self::Waiting=>"等你回复", Self::Complete=>"已完成", Self::Closed=>"已结束", Self::Failed=>"已中断", Self::Approval=>"等你审批" }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Event {
    pub agent: Agent, pub session: String, pub workspace: String, pub stage: Stage,
    #[serde(default, skip_serializing_if="Option::is_none")] pub produced_at:Option<i64>,
    pub activity: String, pub details: String,
    #[serde(default)] pub origin: crate::agent_conversation::Origin,
    #[serde(default,skip_serializing_if="Option::is_none")] pub reply:Option<crate::agent_reply::ReplyText>,
}
fn plain(text:&str, max:usize)->String {
    text.chars().filter(|ch|!ch.is_control() && !matches!(ch,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')).take(max).collect()
}
pub(crate) fn parse(agent:Agent, v:&Value)->Option<Event>{
    let get=|key:&str|v.get(key).and_then(Value::as_str).unwrap_or("");
    if crate::agent_visibility::internal(agent,v) {return None;}
    if agent==Agent::Doubao{return crate::agent_sources::ark_event(v);}
    let session=crate::agent_visibility::conversation_id(agent,v)?;
    if session.is_empty() || session.len()>180 || plain(session,180)!=session {return None;}
    let tool=get("tool_name");
    let name=get("hook_event_name");
    let stage=match name {
        "SessionStart"=>Stage::Ready, "UserPromptSubmit"=>Stage::Running,
        "PreToolUse" if matches!(tool,"AskUserQuestion"|"request_user_input"|"RequestUserInput")||tool.ends_with("__request_user_input")=>Stage::Waiting,
        "PermissionResult"=>Stage::Running,
        "PermissionRequest" if matches!(agent,Agent::Kimi|Agent::WorkBuddy)=>Stage::Waiting,
        "PermissionRequest"=>Stage::Approval,
        "Notification" if matches!(get("notification_type"),"permission_prompt"|"elicitation_dialog")=>Stage::Waiting,
        "Stop"|"AfterAgent"=>Stage::Complete, "StopFailure"|"Interrupt"=>Stage::Failed, "SessionEnd"=>Stage::Closed, _=>return None,
    };
    let details=if stage==Stage::Approval {
        let args=v.get("tool_input")?;
        if !args.is_object() || args.as_object()?.is_empty() || tool.is_empty() {return None;}
        // Include the complete original arguments. Oversized requests stay in the original client.
        let text=serde_json::to_string_pretty(args).ok()?;
        if text.len()>40*1024 || text.chars().any(|c|matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')) {return None;}
        text
    } else { String::new() };
    let activity=match name {
        "UserPromptSubmit"=>plain(get("prompt"),150), "Stop"=>String::new(),
        "Notification"=>plain(get("message"),150), _=>plain(tool,100),
    };
    let workspace=plain(get("cwd").trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(""),100);
    let mut origin=crate::agent_conversation::Origin::new(get("cwd"),get("originator"));
    if origin.host.is_empty(){origin.host=plain(get("entrypoint"),64);}
    origin.set_title(get("session_title"),2);
    if name=="UserPromptSubmit"{origin.set_prompt(get("prompt"));}
    Some(Event{agent,session:session.into(),workspace,stage,activity,details,origin,
        produced_at:crate::agent_reply::timestamp(v),reply:crate::agent_reply::from_hook(v)})
}
pub(crate) struct Delivery {
    pub event: Event, pub reply: Option<mpsc::SyncSender<u8>>, pub expires: Instant,
    pub alive: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

#[cfg(windows)]
mod pipe {
    use super::*;
    use std::{fs::{File,OpenOptions}, os::windows::{fs::OpenOptionsExt, io::{AsRawHandle,FromRawHandle}}, sync::{Arc,atomic::{AtomicBool,Ordering}}};
    use windows::{core::{HSTRING,PWSTR}, Win32::{Foundation::{CloseHandle,HANDLE,ERROR_PIPE_CONNECTED}, Security::{GetTokenInformation,TokenUser,TOKEN_QUERY,TOKEN_USER,EqualSid}, Storage::FileSystem::PIPE_ACCESS_DUPLEX, System::{Pipes::*, Threading::*}}};
    fn address()->String {
        let exe=std::env::current_exe().unwrap_or_default();
        let key=format!("{}|{}",exe.display(),crate::model::config_dir().display()).to_lowercase();
        let hash=ring::digest::digest(&ring::digest::SHA256,key.as_bytes());
        format!(r"\\.\pipe\LingdongCapsule-{}",hash.as_ref()[..12].iter().map(|b|format!("{b:02x}")).collect::<String>())
    }
    unsafe fn user(process:HANDLE)->Option<Vec<usize>> {
        let mut token=HANDLE::default();
        OpenProcessToken(process,TOKEN_QUERY,&mut token).ok()?;
        let mut n=0;
        let _=GetTokenInformation(token,TokenUser,None,0,&mut n);
        let mut buf=vec![0usize;(n as usize).div_ceil(std::mem::size_of::<usize>())];
        let ok=n>0 && GetTokenInformation(token,TokenUser,Some(buf.as_mut_ptr().cast()),n,&mut n).is_ok();
        let _=CloseHandle(token);
        ok.then_some(buf)
    }
    fn same_program(file:&File, server:bool)->bool {unsafe{
        let pipe=HANDLE(file.as_raw_handle()); let mut pid=0;
        let result=if server {GetNamedPipeServerProcessId(pipe,&mut pid)}else{GetNamedPipeClientProcessId(pipe,&mut pid)};
        if result.is_err(){return false;}
        let Ok(handle)=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,false,pid)else{return false};
        let mut name=vec![0u16;32768];let mut n=name.len() as u32;
        let path_ok=QueryFullProcessImageNameW(handle,PROCESS_NAME_WIN32,PWSTR(name.as_mut_ptr()),&mut n).is_ok()
            && std::env::current_exe().is_ok_and(|exe|exe==std::path::PathBuf::from(String::from_utf16_lossy(&name[..n as usize])));
        let same=path_ok && user(handle).zip(user(GetCurrentProcess())).is_some_and(|(a,b)|{
            EqualSid((*(a.as_ptr() as *const TOKEN_USER)).User.Sid,(*(b.as_ptr() as *const TOKEN_USER)).User.Sid).is_ok()
        });
        let _=CloseHandle(handle);same
    }}
    fn serve(mut file:File, queue:mpsc::Sender<Delivery>, mcp:mpsc::SyncSender<crate::mcp::Request>, ctx:eframe::egui::Context)->Option<()>{
        if !same_program(&file,false){return None;}
        let mut len=[0;4];file.read_exact(&mut len).ok()?;
        let len=u32::from_le_bytes(len) as usize;if len>LIMIT{return None;}
        let mut bytes=vec![0;len];file.read_exact(&mut bytes).ok()?;
        if let Some(call)=bytes.strip_prefix(b"MCP1"){
            let request=serde_json::from_slice(call).ok()?;
            let (tx,rx)=mpsc::sync_channel(1);
            mcp.try_send(crate::mcp::Request{params:request,tx,deadline:Instant::now()+Duration::from_secs(3)}).ok()?;
            ctx.request_repaint();
            let mut answer=rx.recv_timeout(Duration::from_secs(4)).ok()?;
            answer.push(b'\n');
            if answer.len()>LIMIT{return None;}
            file.write_all(&answer).ok()?;
            return Some(());
        }
        let event:Event=serde_json::from_slice(&bytes).ok()?;
        let waiting=event.stage==Stage::Approval;
        let (tx,rx)=mpsc::sync_channel(1);
        let alive=Arc::new(AtomicBool::new(true));
        let expires=Instant::now()+WAIT;
        queue.send(Delivery{event,reply:waiting.then_some(tx),expires,alive:alive.clone()}).ok()?;
        ctx.request_repaint();
        let mut answer=0;
        while waiting && Instant::now()<expires {
            match rx.recv_timeout(Duration::from_millis(350)){
                Ok(choice)=>{answer=choice;break;}
                Err(mpsc::RecvTimeoutError::Disconnected)=>break,
                Err(mpsc::RecvTimeoutError::Timeout)=>if unsafe{PeekNamedPipe(HANDLE(file.as_raw_handle()),None,0,None,None,None)}.is_err(){break;}
            }
        }
        alive.store(false,Ordering::Release);
        let _=file.write_all(&[answer]);
        if waiting {ctx.request_repaint();}
        Some(())
    }
    pub(super) fn listen(ctx:eframe::egui::Context, mcp:mpsc::SyncSender<crate::mcp::Request>)->mpsc::Receiver<Delivery>{
        let (tx,rx)=mpsc::channel();let name=HSTRING::from(address());
        std::thread::spawn(move||loop{
            let handle=unsafe{CreateNamedPipeW(&name,PIPE_ACCESS_DUPLEX,PIPE_TYPE_BYTE|PIPE_READMODE_BYTE|PIPE_WAIT|PIPE_REJECT_REMOTE_CLIENTS,48,8192,8192,0,None)};
            if handle.is_invalid(){if io::Error::last_os_error().raw_os_error()==Some(231){std::thread::sleep(Duration::from_millis(70));continue;}break;}
            let file=unsafe{File::from_raw_handle(handle.0)};
            if unsafe{ConnectNamedPipe(handle,None)}.is_err_and(|err|err.code()!=ERROR_PIPE_CONNECTED.to_hresult()){continue;}
            let queue=tx.clone();let ctx=ctx.clone();let mcp=mcp.clone();std::thread::spawn(move||serve(file,queue,mcp,ctx));
        });
        rx
    }
    fn connect_pipe()->Option<File>{
        let name=address();
        let connect=||OpenOptions::new().read(true).write(true).custom_flags(0x0011_0000).open(&name);
        let file=match connect(){Ok(f)=>f,Err(e) if e.raw_os_error()==Some(231)=>{
            if !unsafe{WaitNamedPipeW(&HSTRING::from(name.as_str()),400)}.as_bool(){return None;}connect().ok()?
        },_=>return None};
        if !same_program(&file,true){return None;}
        Some(file)
    }
    pub(super) fn tool(params:&Value)->Option<Value>{
        use std::io::BufRead;
        let mut bytes=b"MCP1".to_vec();serde_json::to_writer(&mut bytes,params).ok()?;
        if bytes.len()>LIMIT{return None;}
        let mut file=connect_pipe()?;
        file.write_all(&(bytes.len() as u32).to_le_bytes()).ok()?;
        file.write_all(&bytes).ok()?;
        let mut body=Vec::new();
        io::BufReader::new(file.take(LIMIT as u64)).read_until(b'\n',&mut body).ok()?;
        serde_json::from_slice(&body).ok()
    }
    pub(super) fn call(event:&Event)->Option<u8>{
        let mut file=connect_pipe()?;
        let bytes=serde_json::to_vec(event).ok()?;if bytes.len()>LIMIT{return None;}
        file.write_all(&(bytes.len() as u32).to_le_bytes()).ok()?; file.write_all(&bytes).ok()?;
        let mut answer=[0];file.read_exact(&mut answer).ok()?;Some(answer[0])
    }
}
#[cfg(windows)]
pub(crate) fn listen(ctx:eframe::egui::Context, mcp:mpsc::SyncSender<crate::mcp::Request>)->mpsc::Receiver<Delivery>{pipe::listen(ctx,mcp)}
#[cfg(windows)]
pub(crate) fn tool(params:&Value)->Option<Value>{pipe::tool(params)}
#[cfg(windows)]
pub fn run_hook(source:&str) {
    let Some(agent)=Agent::ALL.into_iter().find(|a|a.key()==source)else{return;};
    let mut raw=Vec::new();let max=2*1024*1024;
    if io::stdin().take(max+1).read_to_end(&mut raw).is_err()||raw.len() as u64>max{return;}
    let Ok(record)=serde_json::from_slice::<Value>(&raw) else {return;};
    let Some(mut event)=parse(agent,&record) else {return;};
    if matches!(agent,Agent::Codex|Agent::Claude|Agent::WorkBuddy) {
        let (variable,folder)=match agent {
            Agent::Codex=>("CODEX_HOME",".codex"),Agent::Claude=>("CLAUDE_CONFIG_DIR",".claude"),
            _=>("WORKBUDDY_CONFIG_DIR",".workbuddy"),
        };
        let root=std::env::var_os(variable).filter(|s|!s.is_empty()).map(std::path::PathBuf::from)
            .or_else(||std::env::var_os("USERPROFILE").map(|p|std::path::PathBuf::from(p).join(folder)));
        if root.as_ref().is_some_and(|root|!crate::local_sessions::hook_visible(agent,&event.session,&record,root,&mut event.produced_at)) {return;}
    }
    let decision=pipe::call(&event);
    if event.stage!=Stage::Approval{return;}
    let behavior=match decision {Some(1)=>json!({"behavior":"allow"}),Some(2)=>json!({"behavior":"deny","message":"用户在Jino的小岛拒绝了此请求。"}),_=>return};
    let output=json!({"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":behavior}});
    let _=serde_json::to_writer(io::stdout().lock(),&output);
}

#[cfg(all(test,windows))]
mod tests {
    use super::*;
    #[test]
    fn capsule_desk_child_hook(){
        if let Ok(provider)=std::env::var("CAPSULE_TEST_HOOK_PROVIDER"){run_hook(&provider);}
    }
    #[test]
    fn capsule_desk_named_pipe_keeps_each_real_hook_reply_on_its_connection(){
        use std::process::{Command,Stdio};
        let _lock=crate::ui_tests::ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        let profile=std::env::temp_dir().join(format!("capsule-pipe-test-{}",std::process::id()));
        std::env::set_var("DAOZAI_DATA_DIR",&profile);
        let events=listen(eframe::egui::Context::default(),mpsc::sync_channel(1).0);
        let start=|provider:&str,id:&str|{
            let mut child=Command::new(std::env::current_exe().unwrap()).args(["--exact","agent_bridge::tests::capsule_desk_child_hook","--nocapture"])
                .env("CODEX_HOME",profile.join("codex")).env("CLAUDE_CONFIG_DIR",profile.join("claude"))
                .env("CAPSULE_TEST_HOOK_PROVIDER",provider).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
            let mut input=child.stdin.take().unwrap();
            let value=json!({"session_id":id,"hook_event_name":"PermissionRequest","cwd":"C:/Test","tool_name":"Bash","tool_input":{"command":format!("echo {id}")}});
            serde_json::to_writer(&mut input,&value).unwrap();drop(input);child
        };
        let a=start("claude","request-a");let b=start("codex","request-b");
        for _ in 0..2{let d=events.recv_timeout(Duration::from_secs(8)).unwrap();let allow=d.event.session=="request-a";
            assert!(d.event.details.contains(if allow{"echo request-a"}else{"echo request-b"}));d.reply.unwrap().send(if allow{1}else{2}).unwrap();}
        for (child,answer) in [(a,"allow"),(b,"deny")]{let out=child.wait_with_output().unwrap();
            assert!(out.status.success());assert!(String::from_utf8(out.stdout).unwrap().contains(&format!("\"behavior\":\"{answer}\"")));}
    }
}
