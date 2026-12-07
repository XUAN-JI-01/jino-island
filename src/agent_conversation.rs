//! Identity and navigation for a conversation. Build destinations from a known client and
//! its local session ID. A hook cannot supply a URL, executable or command line.
use crate::agent_bridge::Agent;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

mod clients;
mod titles;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Origin {
    pub cwd: String,
    pub host: String,
    pub title: String,
    title_rank: u8,
}

impl Origin {
    pub fn new(cwd: &str, host: &str) -> Self {
        Self { cwd: cwd.chars().take(4096).collect(), host: host.chars().take(96).collect(), ..Default::default() }
    }

    pub fn set_title(&mut self, text: &str, rank: u8) {
        if rank < self.title_rank || (rank == 1 && !self.title.is_empty()) { return; }
        if let Some(value) = titles::display_title(text) {
            self.title = value;
            self.title_rank = rank;
        }
    }

    pub fn set_prompt(&mut self, text: &str) {
        if let Some(value) = titles::prompt_title(text) { self.set_title(&value, 1); }
    }

    pub fn set_transcript_prompt(&mut self, line: &str) {
        if let Some(value) = titles::user_prompt_in_record(line) { self.set_title(&value, 1); }
    }

    pub fn merge(&mut self, other: &Self) {
        self.set_title(&other.title, other.title_rank);
        if !other.host.is_empty() { self.host.clone_from(&other.host); }
        if !other.cwd.is_empty() { self.cwd.clone_from(&other.cwd); }
    }
}

pub(crate) fn normalize_id(id: &mut str) {
    if id.len() == 36 && id.bytes().enumerate().all(|(i, b)| {
        if matches!(i, 8|13|18|23) { b==b'-' } else { b.is_ascii_hexdigit() }
    }) { id.make_ascii_lowercase(); }
}

/// Source metadata is in the first line, which can also contain long system instructions.
/// A truncated metadata line must not turn an unidentified worker into a main conversation.
pub(crate) fn rollout_origin(origin: &mut Origin, file: &mut std::fs::File) -> Option<bool> {
    use std::io::{BufRead, BufReader, Read};
    let mut reader = BufReader::new(file);
    let mut line = Vec::new();
    let mut read = 0;
    loop {
        line.clear();
        let Ok(n) = (&mut reader).take(if read == 0 { 4 * 1024 * 1024 } else { 64 * 1024 })
            .read_until(b'\n', &mut line) else { return None };
        if n == 0 { if read == 0 {return None;} break; }
        let first = read == 0;
        read += n;
        let Ok(record)=serde_json::from_slice::<serde_json::Value>(&line) else {
            if first { return None; }
            break;
        };
        let payload=&record["payload"];
        if record["type"]=="session_meta" {
            if crate::agent_visibility::internal(Agent::Codex, &record) { return Some(false); }
            if origin.host.is_empty(){origin.host=payload["originator"].as_str().unwrap_or("").chars().take(96).collect();}
            if origin.cwd.is_empty(){origin.cwd=payload["cwd"].as_str().unwrap_or("").chars().take(4096).collect();}
        } else if record["type"]=="event_msg" && payload["type"]=="user_message" {
            if let Some(text)=payload["message"].as_str(){origin.set_prompt(text);}
            break;
        }
        if read >= 64 * 1024 || (!origin.title.is_empty() && !origin.host.is_empty() && !origin.cwd.is_empty()){break;}
    }
    Some(true)
}

#[derive(Debug,PartialEq,Eq)]
enum Destination { Link(String), Terminal(&'static str,&'static str,String) }

#[cfg(test)]
#[test]
fn capsule_desk_conversation_routes_preserve_the_original_thread() {
    let dir=Path::new("example");
    let id="33ae9317-b6cc-4ed9-88ea-3ac10720b272";
    for (app,host,expected) in [
        (Agent::Codex,"codex_desktop",Destination::Link(format!("codex://threads/{id}"))),
        (Agent::Codex,"codex_cli_rs",Destination::Terminal("codex.exe","resume",id.into())),
        (Agent::WorkBuddy,"",Destination::Link(format!("workbuddy://chat/{id}"))),
        (Agent::Kimi,"",Destination::Terminal("kimi.exe","--session",id.into())),
    ] {
        assert_eq!(destination(app,id,&Origin::new("",host),dir,&[]).unwrap(),expected);
    }
    assert!(destination(Agent::Codex,"-wrong",&Origin::default(),dir,&[]).is_err());
    let mut uuid=id.to_uppercase();normalize_id(&mut uuid);assert_eq!(uuid,id);
    let mut opaque="WorkBuddyTicketA".to_owned();normalize_id(&mut opaque);assert_eq!(opaque,"WorkBuddyTicketA");
}

fn destination(agent:Agent,id:&str,origin:&Origin,home:&Path,claude_roots:&[PathBuf])->Result<Destination,String>{
    if !clients::is_session_id(id) || id.starts_with('-') {return Err("这条会话没有可供客户端打开的标识。".into());}
    let host=origin.host.to_ascii_lowercase();
    let shell=|exe,flag|Ok(Destination::Terminal(exe,flag,id.into()));
    let uri=|s|Ok(Destination::Link(s));
    let editor_link=|extension:&str,suffix:String| {
        let mut eligible=clients::EDITORS.iter().filter(|(_,_,folder)|clients::extension_installed_with(&home.join(folder).join("extensions"),extension));
        let first=eligible.next();
        let editor=if eligible.next().is_none(){first} else {
            // An explicit host wins. With several installations a generic "vscode" origin is ambiguous.
            clients::EDITORS.iter().find(|(app,_,folder)|host.ends_with(&format!(":{app}"))&&clients::extension_installed_with(&home.join(folder).join("extensions"),extension))
        };
        let (_,scheme,_)=editor.ok_or_else(||"无法唯一确定原编辑器。你仍可在岛内查看这条会话的回复。".to_owned())?;
        uri(format!("{scheme}://{extension}/{suffix}"))
    };
    match agent {
        Agent::WorkBuddy=>uri(format!("workbuddy://chat/{id}")),
        Agent::Codex if host.starts_with("codex_vscode")=>editor_link("openai.chatgpt",format!("local/{id}")),
        Agent::Codex if matches!(host.as_str(),"codex_cli_rs"|"codex_exec"|"cli"|"codex-tui")=>shell("codex.exe","resume"),
        Agent::Codex=>uri(format!("codex://threads/{id}")),
        Agent::Kimi=>shell("kimi.exe","--session"),
        Agent::Doubao=>Err("这条方舟 API 回复没有桌面对话窗口，可在「回复」里阅读。".into()),
        Agent::Claude=>{
            let entry=if host.is_empty(){
                let config=std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(||home.join(".claude"));
                clients::claude_entrypoint(&config,id).unwrap_or_default()
            }else{host.clone()};
            if entry.starts_with("claude-vscode"){return editor_link("anthropic.claude-code",format!("open?session={id}"));}
            if let Some(local)=claude_roots.iter().find_map(|root|clients::desktop_session_id(root,id)){
                return uri(format!("claude://code/continue?session={local}"));
            }
            if entry.contains("desktop"){return Err("Claude Desktop 暂未提供这条会话的本地窗口标识。".into());}
            shell("claude.exe","--resume")
        }
    }
}

#[cfg(windows)]
fn dispatch(agent:Agent,target:Destination,cwd:&str)->Result<(),String>{
    use std::{ffi::OsStr,os::windows::process::CommandExt,process::Command};
    use windows::{core::{w,PCWSTR},Win32::UI::{Shell::{ShellExecuteExW,SHELLEXECUTEINFOW,SEE_MASK_FLAG_NO_UI},WindowsAndMessaging::SW_SHOWNORMAL}};
    match target {
        Destination::Link(uri)=>{
            // WorkBuddy also receives the same chat link in its single-instance argument handler.
            if agent==Agent::WorkBuddy{
                let exe=crate::smtc::player_process::pids_named("WorkBuddy.exe").into_iter()
                    .filter_map(crate::smtc::player_process::image_path).map(PathBuf::from)
                    .find(|p|p.is_absolute()&&p.file_name().and_then(OsStr::to_str).is_some_and(|n|n.eq_ignore_ascii_case("WorkBuddy.exe")));
                if exe.is_some_and(|path|Command::new(path).arg(&uri).spawn().is_ok()){return Ok(());}
            }
            let wide:Vec<u16>=uri.encode_utf16().chain([0]).collect();
            let mut info=SHELLEXECUTEINFOW{cbSize:std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,fMask:SEE_MASK_FLAG_NO_UI,
                lpVerb:w!("open"),lpFile:PCWSTR(wide.as_ptr()),nShow:SW_SHOWNORMAL.0,..Default::default()};
            unsafe{ShellExecuteExW(&mut info)}.map_err(|_|format!("Windows 无法打开 {} 的会话链接，请检查客户端是否已安装。",agent.name()))
        }
        Destination::Terminal(name,option,id)=>{
            let path=std::env::var_os("PATH").into_iter().flat_map(|s|std::env::split_paths(&s).collect::<Vec<_>>())
                .filter(|p|p.is_absolute()).map(|p|p.join(name)).find(|p|p.is_file())
                .ok_or_else(||format!("找不到 {} 的命令行程序，仍可在「回复」里阅读。",agent.name()))?;
            let mut cmd=Command::new(path);
            if Path::new(cwd).is_absolute() && Path::new(cwd).is_dir(){cmd.current_dir(cwd);}
            cmd.args([option,id.as_str()]).creation_flags(0x0000_0010).spawn()
                .map(|_|()).map_err(|_|format!("未能恢复 {} 的这条终端会话。",agent.name()))
        }
    }
}

pub(crate) fn open(agent:Agent,id:&str,origin:&Origin)->Result<(),String>{
    #[cfg(windows)] {
        let home=std::env::var_os("USERPROFILE").map(PathBuf::from).ok_or("找不到本机用户目录。")?;
        let roots=if agent==Agent::Claude{clients::claude_desktop_roots()}else{Vec::new()};
        dispatch(agent,destination(agent,id,origin,&home,&roots)?,&origin.cwd)
    }
    #[cfg(not(windows))] {let _=(agent,id,origin);Err("此平台暂不支持打开会话窗口。".into())}
}
