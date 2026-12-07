//! Replies sent from the island use the original provider's session and login.
use crate::agent_bridge::Agent;
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
};

pub(crate) fn supported(agent: Agent) -> bool {
    matches!(agent, Agent::Codex | Agent::Claude)
}
pub(crate) fn uuid(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
fn program(agent: Agent) -> Result<PathBuf, String> {
    let name = match agent {
        Agent::Codex => "codex.exe",
        Agent::Claude => "claude.exe",
        _ => return Err("这个来源需要在原窗口回复。".into()),
    };
    let mut paths = std::env::var_os("PATH")
        .map(|paths| {
            std::env::split_paths(&paths)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(name))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    #[cfg(windows)]
    if agent == Agent::Codex {
        for pid in crate::smtc::player_process::pids_named("Codex.exe") {
            if let Some(path) = crate::smtc::player_process::image_path(pid) {
                let path = PathBuf::from(path);
                if let Some(dir) = path.parent() {
                    paths.push(dir.join("resources").join(name));
                }
            }
        }
    }
    if let Some(home) = std::env::var_os("USERPROFILE") {
        paths.push(Path::new(&home).join(".local/bin").join(name));
    }
    paths
        .into_iter()
        .find(|p| p.is_absolute() && p.is_file())
        .ok_or_else(|| format!("未找到 {} 命令行程序。草稿已保留。", agent.name()))
}
fn arguments(agent: Agent, id: &str) -> Result<Vec<&str>, String> {
    if !uuid(id) {
        return Err("缺少可验证的原会话 ID，请在原窗口回复。".into());
    }
    match agent {
        Agent::Codex => Ok(vec![
            "exec",
            "resume",
            "--skip-git-repo-check",
            "--json",
            id,
            "-",
        ]),
        Agent::Claude => Ok(vec!["--print", "--resume", id, "--output-format", "json"]),
        _ => Err("这个来源需要在原窗口回复。".into()),
    }
}
fn send(agent: Agent, id: &str, cwd: &str, prompt: &str) -> Result<String, String> {
    let args = arguments(agent, id)?;
    let mut cmd = Command::new(program(agent)?);
    cmd.args(args);
    if Path::new(cwd).is_absolute() && Path::new(cwd).is_dir() {
        cmd.current_dir(cwd);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| format!("无法启动 {}。草稿已保留。", agent.name()))?;
    if !child
        .stdin
        .take()
        .is_some_and(|mut s| s.write_all(prompt.as_bytes()).is_ok())
    {
        let _ = child.kill();
        let _ = child.wait();
        return Err("未能提交草稿，请检查原会话。".into());
    }
    let stdout = child.stdout.take().ok_or("没有收到工具输出。")?;
    let response = read_response(agent, id, stdout);
    let status = child.wait().map_err(|_| "无法确认工具是否已经退出。")?;
    if status.success() {
        response
    } else {
        Err("工具没有确认本次回复。请核对原会话后再重试，草稿已保留。".into())
    }
}
fn read_response(agent: Agent, id: &str, stdout: impl Read) -> Result<String, String> {
    let mut reader = std::io::BufReader::new(stdout);
    let mut complete = false;
    use std::io::BufRead;
    let mut answer = String::new();
    loop {
        let mut line = Vec::new();
        if reader
            .by_ref()
            .take(1024 * 1024)
            .read_until(b'\n', &mut line)
            .map_err(|_| "读取工具回复失败。")?
            == 0
        {
            break;
        }
        let Ok(event) = serde_json::from_slice::<serde_json::Value>(&line) else {
            continue;
        };
        if event["type"] == "thread.started"
            && event["thread_id"]
                .as_str()
                .is_some_and(|other| !other.eq_ignore_ascii_case(id))
            || event["type"] == "result"
                && event["session_id"]
                    .as_str()
                    .is_some_and(|other| !other.eq_ignore_ascii_case(id))
        {
            return Err("工具返回了不同的会话 ID，请在原窗口核对本次回复。".into());
        }
        if event["type"] == "turn.failed" || event["type"] == "result" && event["is_error"] == true
        {
            return Err("工具未完成本次回复。草稿已保留。".into());
        }
        complete |= event["type"] == "turn.completed" || event["type"] == "result";
        let text = match agent {
            Agent::Codex
                if event["type"] == "item.completed"
                    && event["item"]["type"] == "agent_message" =>
            {
                event["item"]["text"].as_str()
            }
            Agent::Claude if event["type"] == "result" && event["is_error"] != true => {
                event["result"].as_str()
            }
            _ => None,
        };
        if let Some(s) = text {
            answer = s.chars().take(24000).collect();
        }
    }
    if complete || !answer.is_empty() {
        Ok(answer)
    } else {
        Err("尚未收到原会话的确认，请先核对原窗口。草稿已保留。".into())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capsule_desk_replies_address_the_exact_provider_thread() {
        let id = "00112233-4455-4677-8899-aabbccddeeff";
        assert_eq!(
            arguments(Agent::Codex, id).unwrap(),
            ["exec", "resume", "--skip-git-repo-check", "--json", id, "-"]
        );
        assert_eq!(
            arguments(Agent::Claude, id).unwrap(),
            ["--print", "--resume", id, "--output-format", "json"]
        );
        assert!(arguments(Agent::Codex, "--last").is_err());
        assert!(arguments(Agent::WorkBuddy, id).is_err());
        let stream = format!(
            "{}\n{}\n{}",
            serde_json::json!({"type":"thread.started","thread_id":id}),
            serde_json::json!({"type":"item.completed","item":{"type":"agent_message","text":"原对话回复"}}),
            serde_json::json!({"type":"turn.completed"})
        );
        assert_eq!(
            read_response(Agent::Codex, id, stream.as_bytes()).unwrap(),
            "原对话回复"
        );
        let response =
            serde_json::json!({"type":"result","session_id":id,"result":"已收到","is_error":false})
                .to_string();
        assert_eq!(
            read_response(Agent::Claude, id, response.as_bytes()).unwrap(),
            "已收到"
        );
        assert!(read_response(
            Agent::Claude,
            id,
            br#"{"type":"result","is_error":true}"#.as_slice()
        )
        .is_err());
        assert!(read_response(
            Agent::Codex,
            id,
            br#"{"type":"thread.started","thread_id":"other"}"#.as_slice()
        )
        .is_err());
        assert!(read_response(Agent::Codex, id, b"".as_slice()).is_err());
    }
}
pub(crate) struct Composer {
    pub agent: Agent,
    pub id: String,
    pub draft: String,
    pub feedback: String,
    pub focus: bool,
}
pub(crate) type Receipt = (Agent, String, Result<String, String>);
pub(crate) fn dispatch(
    agent: Agent,
    id: String,
    cwd: String,
    draft: String,
    ctx: eframe::egui::Context,
) -> mpsc::Receiver<Receipt> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = send(agent, &id, &cwd, &draft);
        let _ = tx.send((agent, id, result));
        ctx.request_repaint();
    });
    rx
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Dismissed {
    threads: BTreeMap<String, i64>,
    messages: BTreeMap<String, i64>,
    read_threads: BTreeMap<String, i64>,
    read_through: i64,
    cleared_through: i64,
}
fn fingerprint(agent: Agent, id: &str, turn: &str, text: &str) -> String {
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    for part in [agent.key(), id, turn, text] {
        hash.update(&(part.len() as u64).to_le_bytes());
        hash.update(part.as_bytes());
    }
    hash.finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
impl Dismissed {
    pub fn load() -> Self {
        if cfg!(test) {
            return Self::default();
        }
        std::fs::read(crate::model::config_dir().join("dismissed-agent-items.json"))
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default()
    }
    pub fn thread(&self, agent: Agent, id: &str, at: i64) -> bool {
        at <= self.cleared_through || self.threads
            .get(&fingerprint(agent, id, "", ""))
            .is_some_and(|&cutoff| at <= cutoff)
    }
    pub fn message(&self, agent: Agent, id: &str, turn: &str, text: &str, at: i64) -> bool {
        let identity = if turn.is_empty() {
            at.to_string()
        } else {
            turn.to_owned()
        };
        self.messages
            .contains_key(&fingerprint(agent, id, &identity, text))
    }
    pub fn hide(&mut self, agent: Agent, id: &str, message: Option<(&str, &str, i64)>) {
        let at = chrono::Utc::now().timestamp_millis();
        let (table, key) = match message {
            Some((turn, text, time)) => {
                let identity = if turn.is_empty() {
                    time.to_string()
                } else {
                    turn.to_owned()
                };
                (&mut self.messages, fingerprint(agent, id, &identity, text))
            }
            None => (&mut self.threads, fingerprint(agent, id, "", "")),
        };
        table.insert(key, at);
        if table.len() > 2048 {
            if let Some(old) = table
                .iter()
                .min_by_key(|(_, v)| **v)
                .map(|(k, _)| k.clone())
            {
                table.remove(&old);
            }
        }
        self.save();
    }
    pub fn unread(&self, agent: Agent, id: &str, at: i64) -> bool {
        at > self.read_through && (self.read_threads.is_empty() || self.read_threads.get(&fingerprint(agent, id, "", "")).is_none_or(|time| at > *time))
    }
    pub fn read_thread(&mut self, agent: Agent, id: &str, at: i64) {
        if !self.unread(agent, id, at) { return; }
        self.read_threads.insert(fingerprint(agent, id, "", ""), at);
        if self.read_threads.len() > 2048 {
            if let Some(key) = self.read_threads.iter().min_by_key(|(_, time)| **time).map(|(key, _)| key.clone()) {
                self.read_threads.remove(&key);
            }
        }
        self.save();
    }
    pub fn read_all(&mut self, at: i64, clear: bool) {
        self.read_through = self.read_through.max(at);
        self.read_threads.retain(|_, time| *time > self.read_through);
        if clear { self.cleared_through = self.cleared_through.max(at); }
        self.save();
    }
    fn save(&self) {
        if !cfg!(test) {
            if let Ok(bytes) = serde_json::to_vec(&self) {
                let _ = crate::model::atomic_write(
                    &crate::model::config_dir().join("dismissed-agent-items.json"),
                    &bytes,
                );
            }
        }
    }
}
