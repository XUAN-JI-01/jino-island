//! Read-only client for the documented Codex app-server stdio protocol.
use super::{Account, Config, Provider, Snapshot, Window};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};

mod installation;

pub(super) fn profile(path: &Path) -> Option<PathBuf> {
    if path.is_dir() {
        return Some(path.to_owned());
    }
    if path.file_name()?.eq_ignore_ascii_case("auth.json") {
        return path.parent().filter(|p| p.is_dir()).map(Path::to_owned);
    }
    None
}

impl Config {
    pub(super) fn add_codex_profile(&mut self, path: PathBuf, alias: String) -> Result<(), String> {
        let home = profile(&path).ok_or("请选择 Codex 配置目录或该目录中的 auth.json")?;
        let normalized = std::fs::canonicalize(&home).map_err(|_| "无法打开此 Codex 配置目录")?;
        let same = self.accounts.iter().any(|account| {
            account.provider == Provider::Codex
                && profile(&account.source)
                    .and_then(|p| std::fs::canonicalize(p).ok())
                    .as_ref()
                    == Some(&normalized)
        });
        if same {
            return Ok(());
        }
        let next = self
            .accounts
            .iter()
            .filter(|a| a.provider == Provider::Codex)
            .count()
            + 1;
        let alias = if alias.trim().is_empty() {
            format!("Codex · 本机 {next}")
        } else {
            alias.trim().into()
        };
        let id = format!(
            "Codex-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let pinned = self.accounts.is_empty();
        if pinned {
            self.selected = id.clone();
        }
        self.accounts.push(Account {
            id,
            provider: Provider::Codex,
            alias,
            source: normalized.join("auth.json"),
            slot: None,
            enabled: true,
            pinned,
        });
        Ok(())
    }
}

fn window(data: &Value) -> Option<Window> {
    let used = data
        .get("usedPercent")?
        .as_f64()
        .filter(|n| n.is_finite() && (0.0..=100.0).contains(n))?;
    let seconds = data
        .get("windowDurationMins")
        .and_then(Value::as_i64)
        .filter(|n| *n > 0)
        .and_then(|n| n.checked_mul(60));
    Some(Window {
        label: super::cadence(seconds),
        seconds,
        remaining: (100.0 - used) as f32,
        reset: data
            .get("resetsAt")
            .and_then(Value::as_i64)
            .filter(|n| *n > 0),
        amount: None,
    })
}

fn snapshot(response: &Value) -> Result<Snapshot, String> {
    let named = response["rateLimitsByLimitId"].as_object();
    let primary = named.and_then(|buckets| buckets.get("codex"));
    let legacy = response.get("rateLimits");
    let periods = |limits: &Value| -> Vec<Window> {
        ["primary", "secondary"]
            .into_iter()
            .filter_map(|key| window(&limits[key]))
            .collect()
    };
    let (limits, windows) = [primary, legacy]
        .into_iter()
        .flatten()
        .find_map(|bucket| {
            let windows = periods(bucket);
            (!windows.is_empty()).then_some((bucket, windows))
        })
        .ok_or("此 Codex 账号暂未返回套餐额度")?;
    let mut snapshot = Snapshot {
        windows,
        at: chrono::Utc::now().timestamp(),
        plan: limits["planType"]
            .as_str()
            .or_else(|| legacy?["planType"].as_str())
            .unwrap_or("")
            .to_owned(),
        ..Default::default()
    };
    for (id, bucket) in named.into_iter().flatten() {
        if id == "codex" || limits["limitId"].as_str() == Some(id.as_str()) {
            continue;
        }
        let name = bucket["limitName"].as_str().unwrap_or(id);
        for mut row in periods(bucket) {
            row.label = format!("{name} · {}", row.label);
            snapshot.extra.push(row);
        }
    }
    Ok(snapshot)
}

fn service_error(error: &Value) -> &'static str {
    if error["code"].as_i64() == Some(-32601) {
        return "当前 Codex 版本未提供额度查询，请更新官方客户端";
    }
    // Error text from the service may contain a URL or local paths. Never forward it to the UI.
    let reason = error["message"].as_str().unwrap_or("").to_ascii_lowercase();
    if ["429", "too many requests"]
        .iter()
        .any(|s| reason.contains(s))
    {
        "Codex 额度服务暂时限流，请稍后刷新"
    } else if [
        "api key",
        "api-key",
        "chatgpt account",
        "chatgpt authentication",
    ]
    .iter()
    .any(|s| reason.contains(s))
    {
        "此额度属于 ChatGPT 套餐，请在对应的 Codex 配置中使用 ChatGPT 账号登录"
    } else if [
        "401",
        "not logged",
        "sign in",
        "not authenticated",
        "authentication required",
        "unauthorized",
    ]
    .iter()
    .any(|s| reason.contains(s))
    {
        "当前 Codex 配置尚未登录或登录已失效，请在官方客户端登录后刷新"
    } else {
        "Codex 暂时无法查询额度，请检查网络后再刷新"
    }
}

fn reply(reader: &mut impl BufRead, id: u8) -> Result<Value, String> {
    const LIMIT: usize = 1024 * 1024;
    let mut remaining = LIMIT;
    let mut line = Vec::new();
    while remaining > 0 {
        line.clear();
        let n = reader
            .take((remaining + 1) as u64)
            .read_until(b'\n', &mut line)
            .map_err(|_| "读取 Codex 响应失败")?;
        if n == 0 || n > remaining {
            break;
        }
        remaining -= n;
        let event: Value = serde_json::from_slice(&line).map_err(|_| "Codex 返回了无效的响应")?;
        if event["id"].as_u64() == Some(id.into()) {
            if let Some(error) = event.get("error").filter(|e| !e.is_null()) {
                return Err(service_error(error).into());
            }
            return event
                .get("result")
                .cloned()
                .ok_or_else(|| "Codex 响应缺少结果".into());
        }
    }
    Err("Codex 额度响应超出限制或已中断".into())
}

fn rpc(mut writer: impl Write, reader: &mut impl BufRead) -> Result<Snapshot, String> {
    let mut send = |message: Value| -> Result<(), String> {
        serde_json::to_writer(&mut writer, &message).map_err(|_| "连接 Codex 失败")?;
        writer
            .write_all(b"\n")
            .and_then(|_| writer.flush())
            .map_err(|_| "连接 Codex 失败".into())
    };
    send(
        json!({"id":1,"method":"initialize","params":{"clientInfo":{"name":"dabai_island","title":"Jino的小岛","version":env!("CARGO_PKG_VERSION")}}}),
    )?;
    reply(reader, 1)?;
    send(json!({"method":"initialized"}))?;
    send(json!({"id":2,"method":"account/rateLimits/read"}))?;
    snapshot(&reply(reader, 2)?)
}

pub(super) fn fetch(account: &Account) -> Result<Snapshot, (String, u64)> {
    let home = profile(&account.source)
        .ok_or_else(|| ("请选取该账号的 Codex 配置目录或其中的 auth.json".into(), 0))?;
    let binary = installation::executable().ok_or_else(|| {
        (
            "未找到 Codex，请安装官方 Windows 应用或 Codex CLI 后刷新".into(),
            0,
        )
    })?;
    let mut command = Command::new(binary);
    command
        .arg("app-server")
        .env("CODEX_HOME", &home)
        .current_dir(&home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0);
    }
    let mut child = command
        .spawn()
        .map_err(|_| ("无法启动官方 Codex CLI".into(), 30))?;
    let input = child.stdin.take().expect("piped stdin");
    let output = child.stdout.take().expect("piped stdout");
    let (send, receive) = mpsc::sync_channel(1);
    let reader = std::thread::Builder::new()
        .name("codex-usage".into())
        .spawn(move || {
            let _ = send.send(rpc(input, &mut BufReader::new(output)));
        });
    let result = match reader {
        Ok(_) => receive
            .recv_timeout(Duration::from_secs(12))
            .unwrap_or_else(|_| Err("Codex 额度查询未完成，请稍后刷新".into())),
        Err(_) => Err("无法启动 Codex 额度读取任务".into()),
    };
    // A short-lived stdio server is ours; leave existing Codex processes alone.
    let _ = child.kill();
    let _ = child.wait();
    result.map_err(|message| (message, 30))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sends_only_initialization_and_the_usage_request() {
        let transcript = concat!(
            "{\"id\":1,\"result\":{}}\n",
            "{\"method\":\"account/updated\",\"params\":{}}\n",
            "{\"id\":2,\"result\":{\"rateLimits\":{\"primary\":null},\"rateLimitsByLimitId\":{\"codex\":{\"planType\":\"plus\",\"secondary\":{\"usedPercent\":38,\"windowDurationMins\":10080,\"resetsAt\":1970000000}}}}}\n",
        );
        let mut writes = Vec::new();
        let data = rpc(&mut writes, &mut std::io::Cursor::new(transcript)).unwrap();
        assert_eq!(
            (
                data.plan.as_str(),
                data.windows[0].remaining,
                data.windows[0].seconds
            ),
            ("plus", 62.0, Some(604800))
        );
        let messages: Vec<Value> = String::from_utf8(writes)
            .unwrap()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert_eq!(
            messages
                .iter()
                .filter_map(|v| v["method"].as_str())
                .collect::<Vec<_>>(),
            ["initialize", "initialized", "account/rateLimits/read"]
        );
        assert!(messages[2].get("params").is_none());
        assert!(snapshot(&json!({"rateLimits":{"primary":{"usedPercent":175}}})).is_err());
    }

    #[test]
    fn codex_bucket_falls_back_to_the_default_view_and_preserves_secondary_limits() {
        let data = snapshot(&json!({
            "rateLimits":{"limitId":"codex","planType":"plus","primary":{"usedPercent":12,"windowDurationMins":10080}},
            "rateLimitsByLimitId":{"codex":{"primary":null},"other":{"limitName":"Reviews","secondary":{"usedPercent":100,"windowDurationMins":1440}}}
        })).unwrap();
        assert_eq!(data.plan, "plus");
        assert_eq!(data.windows.len(), 1);
        assert_eq!(
            (data.windows[0].remaining, data.windows[0].seconds),
            (88.0, Some(604800))
        );
        assert_eq!(data.extra.len(), 1);
        assert_eq!(
            (data.extra[0].label.as_str(), data.extra[0].remaining),
            ("Reviews · 今日", 0.0)
        );
        assert!(
            snapshot(&json!({"rateLimitsByLimitId":{"other":{"primary":{"usedPercent":20}}}}))
                .is_err()
        );
    }

    #[test]
    fn quota_service_distinguishes_a_network_or_version_error_from_a_required_login() {
        for (code, msg, label) in [
            (-32600, "ChatGPT authentication required", "ChatGPT"),
            (-32603, "HTTP 401 unauthorized", "登录"),
            (-32603, "HTTP 429 too many requests", "限流"),
            (-32601, "Method not found", "更新"),
            (-32603, "error sending request for url SECRET", "网络"),
        ] {
            let text = service_error(&json!({"code":code,"message":msg}));
            assert!(text.contains(label));
            assert!(!text.contains("SECRET"));
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "Requires a signed-in Store installation; run manually using a PATH without Codex"]
    fn signed_in_windows_package_refreshes_a_pre_31_row_without_cli_on_path() {
        let mut env_path =
            std::env::split_paths(&std::env::var_os("PATH").unwrap()).collect::<Vec<_>>();
        assert!(env_path
            .drain(..)
            .all(|dir| !dir.join("codex.exe").is_file()));
        let home = PathBuf::from(std::env::var_os("USERPROFILE").unwrap()).join(".codex");
        let row = Account {
            id: "old-id".into(),
            alias: "Codex · 本机 1".into(),
            provider: Provider::Codex,
            source: home.join("auth.json"),
            slot: None,
            enabled: true,
            pinned: true,
        };
        let data =
            fetch(&row).expect("the installed, signed-in official client should return a quota");
        assert!(data.at > 0 && !data.windows.is_empty());
        assert!(data
            .windows
            .iter()
            .all(|w| (0.0..=100.0).contains(&w.remaining)));
    }
}
