use crate::agent_bridge::{Agent,Event,Stage};
use std::path::{Path,PathBuf};

pub(crate) fn ark_event(v:&serde_json::Value)->Option<Event>{
    let response=v.get("response")?;
    if crate::agent_visibility::internal(Agent::Doubao,response){return None;}
    let stage=match v.get("type")?.as_str()? {
        "response.created"|"response.in_progress"=>Stage::Running,
        "response.completed"=>Stage::Complete,
        "response.failed"|"response.incomplete"=>Stage::Failed,
        _=>return None,
    };
    let id=response.pointer("/conversation/id").and_then(|s|s.as_str())
        .or_else(||response.get("conversation").and_then(|s|s.as_str()))
        .or_else(||v.get("session_id").and_then(|s|s.as_str()))
        .or_else(||response.get("id").and_then(|s|s.as_str()))?;
    if id.is_empty()||id.len()>180||!id.bytes().all(|b|b.is_ascii_alphanumeric()||b"_-.".contains(&b)){return None;}
    Some(Event{agent:Agent::Doubao,session:id.into(),workspace:"火山方舟".into(),origin:Default::default(),produced_at:crate::agent_reply::timestamp(v),stage,activity:response.get("model").and_then(|s|s.as_str()).unwrap_or("").chars().filter(|c|!c.is_control()).take(80).collect(),details:String::new(),reply:if stage==Stage::Complete{crate::agent_reply::from_ark(response)}else{None}})
}

const BEGIN:&str="# BEGIN dabai-island Kimi hooks";
const END:&str="# END dabai-island Kimi hooks";
fn kimi_config(old:&str,command:&str,install:bool)->Result<String,String>{
    let mut lines=Vec::new();let mut in_block=false;
    for line in old.split_inclusive('\n'){
        match line.trim_end_matches(['\r','\n']){
            BEGIN if !in_block=>in_block=true,
            END if in_block=>in_block=false,
            BEGIN|END=>return Err("Kimi 配置中的接入标记不完整。".into()),
            _ if !in_block=>lines.push(line),
            _=>{},
        }
    }
    if in_block{return Err("Kimi 配置中的接入标记不完整。".into());}
    let mut output=lines.concat();
    if install {
        if !output.ends_with('\n')&&!output.is_empty(){output.push('\n');}
        output.push_str(BEGIN);output.push('\n');
        let cmd=serde_json::to_string(command).map_err(|e|e.to_string())?;
        for event in ["SessionStart","UserPromptSubmit","PermissionRequest","PermissionResult","Stop","StopFailure","SessionEnd"]{
            output.push_str(&format!("[[hooks]]\nevent = \"{event}\"\ncommand = {cmd}\n"));
        }
        output.push_str(END);output.push('\n');
    }
    Ok(output)
}
pub(crate) fn kimi_hook_matches(text:&str,command:&str)->Option<bool> {
    let Some((_,rest))=text.split_once(BEGIN) else{return text.contains(END).then_some(false);};
    let Some((block,_))=rest.split_once(END) else{return Some(false);};
    let expected=kimi_config("",command,true).ok()?;
    let owned=expected.strip_prefix(BEGIN)?.trim().strip_suffix(END)?.trim();
    Some(block.trim().lines().map(str::trim).eq(owned.lines().map(str::trim)))
}
pub(crate) fn kimi_roots(profile:&Path)->Vec<PathBuf>{
    let mut roots=vec![profile.join(".kimi-code"),profile.join(".kimi")];
    let known:Vec<PathBuf>=roots.iter().filter(|p|p.join("config.toml").is_file()).cloned().collect();
    if !known.is_empty(){roots=known;}else{roots.truncate(1);}
    roots
}
pub(crate) fn kimi(profile:&Path,exe:&Path,install:bool)->Result<String,String>{
    let roots=kimi_roots(profile);
    let path=exe.to_string_lossy().replace('\\',"/");
    if path.contains(['"','%','!','$','\n','\r','\u{60}']){return Err("请将程序放在常规路径后接入".into());}
    let command=format!("\"{path}\" --agent-hook kimi");
    for root in roots {
        let file=root.join("config.toml");if !install&&!file.exists(){continue;}
        let old=match std::fs::read(&file){Ok(b)=>Some(b),Err(e) if e.kind()==std::io::ErrorKind::NotFound=>None,Err(e)=>return Err(e.to_string())};
        let bytes=old.as_deref().unwrap_or_default();
        let bom=bytes.starts_with(&[0xef,0xbb,0xbf]);
        let current=std::str::from_utf8(bytes.strip_prefix(&[0xef,0xbb,0xbf]).unwrap_or(bytes)).map_err(|_|"Kimi 配置编码无法读取")?;
        let result=kimi_config(current,&command,install)?;
        if current==result{continue;}
        if std::fs::read(&file).ok()!=old{return Err("Kimi 配置刚被修改，请重试".into());}
        std::fs::create_dir_all(&root).map_err(|e|e.to_string())?;
        let mut data=Vec::new();if bom{data.extend([0xef,0xbb,0xbf]);}data.extend(result.as_bytes());
        crate::model::atomic_write(&file,&data).map_err(|e|e.to_string())?;
    }
    Ok(if install{"Kimi Code 事件已接入，重开 Kimi Code 后生效。"}else{"已移除 Kimi Code 事件接入。"}.into())
}
#[cfg(test)]
#[test]
fn capsule_desk_kimi_config_and_ark_lifecycle(){
    let old="model = \"kimi\"\n[[hooks]]\nevent = \"Stop\"\ncommand = \"other\"\n";
    let once=kimi_config(old,"island --agent-hook kimi",true).unwrap();
    assert_eq!(kimi_hook_matches(&once,"island --agent-hook kimi"),Some(true));
    assert_eq!(kimi_hook_matches(&once.replace("PermissionResult","Stop"),"island --agent-hook kimi"),Some(false));
    assert_eq!(kimi_config(&once,"island --agent-hook kimi",true).unwrap(),once);
    assert_eq!(kimi_config(&once,"island --agent-hook kimi",false).unwrap(),old);
    assert_eq!(ark_event(&serde_json::json!({"type":"response.completed","response":{"id":"resp_123","model":"doubao"}})).unwrap().stage,Stage::Complete);
    assert!(ark_event(&serde_json::json!({"type":"response.output_text.delta","response":{"id":"resp_123"}})).is_none());
}
