//! Stdio adapter for local tools. The UI thread owns all mutations.
use crate::{
    app::{App, Env, Phase, CALENDAR_PAGE, FOCUS_PAGE, TODO_PAGE},
    extras::{setting_row, settings_card, settings_hint, settings_label},
};
use chrono::{Local, NaiveDate, NaiveDateTime};
use eframe::egui;
use serde_json::{json, Value};
use std::{sync::mpsc::SyncSender, time::Instant};

pub(crate) mod clients;
pub(crate) struct Request {
    pub params: Value,
    pub tx: SyncSender<Vec<u8>>,
    pub deadline: Instant,
}
fn reply(text: &str, error: bool) -> Value {
    json!({"content":[{"type":"text","text":text}],"isError":error})
}
fn tool_list() -> Value {
    let title = json!({"type":"string","minLength":1,"maxLength":120});
    let mut list = vec![];
    for (name, description, props, required) in [
        (
            "add_todo",
            "在 Jino 添加一条待办",
            json!({"title":title}),
            vec!["title"],
        ),
        (
            "set_reminder",
            "在 Jino 添加定时待办。使用本地时间 YYYY-MM-DD HH:MM",
            json!({"title":title,"at":{"type":"string","description":"本地时间 YYYY-MM-DD HH:MM"}}),
            vec!["title", "at"],
        ),
        (
            "get_agenda",
            "查询小岛已载入的某天日程，仅返回标题与时间。默认今天",
            json!({"date":{"type":"string","description":"YYYY-MM-DD"}}),
            vec![],
        ),
        (
            "focus_timer",
            "开始、暂停、继续专注或查看计时。仅开始时可指定分钟数",
            json!({"action":{"enum":["start","pause","resume","status"],"type":"string"},"minutes":{"type":"integer","minimum":1,"maximum":180}}),
            vec!["action"],
        ),
    ] {
        list.push(json!({"name":name,"description":description,"inputSchema":{"type":"object","properties":props,"required":required,"additionalProperties":false},"annotations":{"readOnlyHint":name=="get_agenda","destructiveHint":false,"openWorldHint":false}}));
    }
    json!({"tools":list})
}
fn dispatch(msg: &Value, ready: &mut bool, call: impl FnOnce(&Value) -> Value) -> Option<Value> {
    let id = msg.get("id")?;
    let err = |code, message: &str| json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}});
    if msg["jsonrpc"] != "2.0" || !(id.is_string() || id.is_number()) {
        return Some(err(-32600, "Invalid Request"));
    }
    let p = &msg["params"];
    let result = match msg["method"].as_str().unwrap_or_default() {
        "initialize" => {
            let version = match p["protocolVersion"].as_str() {
                Some(v @ ("2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25")) => v,
                _ => "2025-11-25",
            };
            *ready = true;
            json!({"protocolVersion":version,"capabilities":{"tools":{"listChanged":false}},"serverInfo":{"name":"jino-island","version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        _ if !*ready => return Some(err(-32002, "Initialize first")),
        "tools/list" => tool_list(),
        "tools/call" => call(p),
        _ => return Some(err(-32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}
#[cfg(windows)]
pub fn stdio() -> std::io::Result<()> {
    use std::io::{self, BufRead, Read, Write};
    let mut input = io::stdin().lock();
    let mut out = io::stdout().lock();
    let mut ready = false;
    let mut line = Vec::new();
    let tag = clients::tag();
    loop {
        line.clear();
        let len = input.by_ref().take(65537).read_until(b'\n', &mut line)?;
        if len == 0 || len > 65536 {
            break;
        }
        let response = match serde_json::from_slice::<Value>(&line) {
            Ok(v) => {
                if ready && v["method"] == "tools/list" && v.get("id").is_some() {
                    if let Some(i) = tag {
                        let _ = crate::agent_bridge::tool(
                            &json!({"_jino_peer":i,"pid":std::process::id()}),
                        );
                    }
                }
                dispatch(&v, &mut ready, |p| {
                    clients::forward(tag, p).unwrap_or_else(|| {
                        reply(
                            "请先运行同一安装目录的小岛并启用本机工具，超时时请先核对执行结果。",
                            true,
                        )
                    })
                })
            }
            Err(_) => Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}),
            ),
        };
        if let Some(v) = response {
            writeln!(out, "{v}")?;
            out.flush()?;
        }
    }
    Ok(())
}
fn config(client: usize, exe: &str) -> String {
    if client == 0 {
        format!(
            "[mcp_servers.jino]\ncommand = {}\nargs = [\"--mcp\"]",
            json!(exe)
        )
    } else {
        serde_json::to_string_pretty(
            &json!({"mcpServers":{"jino":{"command":exe,"args":["--mcp"]}}}),
        )
        .unwrap()
    }
}
pub(crate) fn status(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let ink = match text {
        "连接成功" => {
            if ui.visuals().dark_mode {
                egui::Color32::from_rgb(71, 214, 144)
            } else {
                egui::Color32::from_rgb(0, 119, 63)
            }
        }
        "连接失败" => {
            if ui.visuals().dark_mode {
                egui::Color32::from_rgb(255, 111, 112)
            } else {
                egui::Color32::from_rgb(188, 35, 38)
            }
        }
        _ => ui.visuals().weak_text_color(),
    };
    ui.colored_label(ink, text)
}
impl App {
    pub fn mcp_settings(&mut self, ui: &mut egui::Ui) {
        settings_label(ui, crate::tr!("本机工具 · MCP", "Local tools · MCP"));
        let enabled = &mut self.settings.dabai.atmosphere.access.mcp;
        let s = &mut self.atmosphere.quick;
        settings_card(ui, |ui| {
            setting_row(
                ui,
                "允许本机 AI 调用",
                "可添加待办和提醒、查询日程标题与时间、控制专注。关闭总开关会暂停所有调用。",
                enabled,
            );
            clients::setup_guide(ui);
            s.clients.show(ui, enabled);
            settings_hint(ui,"打开对应开关会写入客户端配置，关闭会移除该项。保持小岛运行，在客户端刷新 MCP 或重启客户端。");
            ui.collapsing("手动接入与其他客户端",|ui|{
 ui.horizontal_wrapped(|ui|{
 for (i,name) in ["Codex","WorkBuddy","Qoder","通用 JSON","TRAE","豆包模型","Qwen Code"].iter().enumerate(){
 if ui.selectable_value(&mut s.client,i,*name).changed(){s.copied=false}
 }
 });
 let Ok(path)=std::env::current_exe()else{return};
 let code=config(s.client,&path.to_string_lossy());
 settings_hint(ui,["将配置合并到 Codex 的 config.toml。","在 WorkBuddy 连接器中添加本地 MCP 服务。粘贴到聊天框不会注册工具。","在 Qoder 的连接器中添加自定义 MCP。","合并到客户端的 mcpServers，使用标准输入输出。","在 TRAE 的 MCP 设置中添加本地服务，使用 JSON 配置。","豆包应用插件仅支持远程服务。可在 Cherry Studio 配置支持工具调用的豆包模型，再导入本地 MCP。","合并到 ~/.qwen/settings.json 的 mcpServers。"][s.client]);
 ui.add(egui::Label::new(egui::RichText::new(&code).size(12.5)).wrap().selectable(true));
 if ui.button(if s.copied{"已复制 · 再次复制"}else{"复制配置"}).clicked(){ui.ctx().copy_text(code);s.copied=true;}
 settings_hint(ui,"手动接入后也需要开启总开关。可在客户端试试「查看当前专注状态」。");
 });
        });
    }
    pub(crate) fn poll_mcp(&mut self, env: &Env) {
        for _ in 0..4 {
            let Some(request) = self
                .atmosphere
                .quick
                .requests
                .as_ref()
                .and_then(|rx| rx.try_recv().ok())
            else {
                break;
            };
            if request.deadline < Instant::now() {
                continue;
            }
            let answer = if self.atmosphere.quick.clients.receipt(&request.params) {
                reply("ok", false)
            } else {
                match self.run_tool(&request.params, env) {
                    Ok(t) => reply(&t, false),
                    Err(t) => reply(t, true),
                }
            };
            let _ = request.tx.try_send(answer.to_string().into_bytes());
        }
    }
    fn run_tool(&mut self, p: &Value, env: &Env) -> Result<String, &'static str> {
        if !self.settings.dabai.atmosphere.access.mcp || env.screen_locked {
            return Err("请在小岛设置中启用本机工具，并保持桌面解锁");
        }
        let tool = p["name"].as_str().ok_or("缺少工具名")?;
        let empty = json!({});
        let a = p.get("arguments").unwrap_or(&empty);
        let args = a.as_object().ok_or("参数格式错误")?;
        let spec = tool_list();
        let def = spec["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["name"] == tool)
            .ok_or("未知工具")?;
        if args
            .keys()
            .any(|k| def["inputSchema"]["properties"].get(k).is_none())
        {
            return Err("不支持的参数");
        }
        match tool {
            "add_todo" | "set_reminder" => {
                if !self.module_on(TODO_PAGE) {
                    return Err("待办功能未开启");
                }
                let title = a["title"]
                    .as_str()
                    .map(str::trim)
                    .filter(|v| {
                        !v.is_empty()
                            && v.chars().count() <= 120
                            && !v.chars().any(char::is_control)
                    })
                    .ok_or("请输入 1 至 120 字的单行标题")?;
                let mut item = crate::model::TodoItem::new(title);
                if tool == "set_reminder" {
                    if !self.settings.notifications {
                        return Err("提醒总开关已关闭");
                    }
                    let raw = a["at"].as_str().ok_or("需要提醒时间")?;
                    let at = NaiveDateTime::parse_from_str(raw, "%Y-%m-%d %H:%M")
                        .ok()
                        .and_then(|d| d.and_local_timezone(Local).single())
                        .filter(|d| *d > Local::now())
                        .ok_or("请输入未来的本地时间 YYYY-MM-DD HH:MM")?;
                    item.due = Some(at.format("%Y-%m-%d %H:%M").to_string());
                }
                let dir = crate::model::config_dir();
                self.todos.items.push(item);
                if std::fs::create_dir_all(&dir)
                    .and_then(|_| {
                        crate::model::atomic_write(
                            &dir.join("todo.txt"),
                            self.todos.serialize().as_bytes(),
                        )
                    })
                    .is_err()
                {
                    self.todos.items.pop();
                    return Err("待办未保存");
                }
                Ok(format!("已保存 · {title}"))
            }
            "get_agenda" => {
                if !self.module_on(CALENDAR_PAGE) {
                    return Err("日历未启用");
                }
                let date = match a.get("date") {
                    Some(v) => v.as_str().ok_or("日期类型错误")?,
                    None => &env.today,
                };
                let day = NaiveDate::parse_from_str(date, "%Y-%m-%d")
                    .map_err(|_| "请输入日期 YYYY-MM-DD")?;
                let midnight = |d: NaiveDate| {
                    d.and_hms_opt(0, 0, 0)
                        .and_then(|n| n.and_local_timezone(Local).earliest())
                        .map(|v| v.timestamp())
                        .ok_or("日期无效")
                };
                let start = midnight(day)?;
                let end = midnight(day.succ_opt().ok_or("日期超出范围")?)?;
                let mut events = self
                    .calendar
                    .local
                    .iter()
                    .map(|e| &e.event)
                    .chain(&self.calendar.events)
                    .chain(&self.calendar.view.events)
                    .filter(|m| m.start < end && m.end.unwrap_or(m.start.saturating_add(1)) > start)
                    .collect::<Vec<_>>();
                events.sort_by_key(|m| (m.start, &m.uid));
                events.dedup_by_key(|m| (m.start, &m.uid));
                let rows=events.iter().take(40).map(|e|json!({"title":e.title.chars().filter(|c|!c.is_control()).take(96).collect::<String>(),"start":chrono::DateTime::from_timestamp(e.start,0).map(|v|v.with_timezone(&Local).to_rfc3339()),"allDay":e.all_day})).collect::<Vec<_>>();
                Ok(json!({"date":date,"scope":"仅小岛已载入的日程","events":rows,"total":events.len()}).to_string())
            }
            "focus_timer" => {
                if !self.module_on(FOCUS_PAGE) {
                    return Err("专注未开启");
                }
                let action = a["action"].as_str().ok_or("缺少计时操作")?;
                if action != "start" && a.get("minutes").is_some() {
                    return Err("仅开始时可指定时长");
                }
                match action {
                    "start" => {
                        if self.pomo.running {
                            return Err("已有计时在运行");
                        }
                        let minutes = match a.get("minutes") {
                            None => self.settings.focus_minutes as u64,
                            Some(m) => m
                                .as_u64()
                                .filter(|n| (1..=180).contains(n))
                                .ok_or("请输入 1 至 180 分钟")?,
                        };
                        self.pomo.phase = Phase::Focus;
                        self.atmosphere.quick.duration = Some(minutes as f32 * 60.);
                        self.pomo.reset_remaining(minutes as f32 * 60.);
                        self.pomo.running = true;
                    }
                    "pause" => self.pomo.running = false,
                    "resume" if self.pomo.remaining > 0. => self.pomo.running = true,
                    "status" => (),
                    _ => return Err("无效的计时操作"),
                }
                Ok(json!({"running":self.pomo.running,"remainingSeconds":self.pomo.remaining.ceil() as u32,"focus":self.pomo.phase==Phase::Focus}).to_string())
            }
            _ => Err("不支持此操作"),
        }
    }
}
#[test]
fn island_122_mcp() {
    let _g = crate::ui_tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut ready = false;
    assert!(dispatch(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),&mut ready,|_|unreachable!()).is_some());
    assert!(ready);
    let list = dispatch(
        &json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        &mut ready,
        |_| unreachable!(),
    )
    .unwrap();
    assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 4);
    let root = std::env::temp_dir().join(format!("jino-qa-mcp-{}", std::process::id()));
    let old = std::env::var_os("DAOZAI_DATA_DIR");
    std::env::set_var("DAOZAI_DATA_DIR", &root);
    let mut a = App::new(
        &egui::Context::default(),
        crate::app::Options {
            fetch_lyrics: false,
            pet_idle: 1e9,
        },
    );
    let mut e = Env {
        today: "2026-12-14".into(),
        ..Default::default()
    };
    a.settings.visible_pages.fill(true);
    a.settings.notifications = true;
    let t = json!({"name":"add_todo","arguments":{"title":"QA"}});
    assert!(a.run_tool(&t, &e).is_err());
    a.settings.dabai.atmosphere.access.mcp = true;
    e.screen_locked = true;
    assert!(a.run_tool(&t, &e).is_err());
    e.screen_locked = false;
    assert!(a.run_tool(&t, &e).is_ok());
    assert!(a
        .run_tool(
            &json!({"name":"set_reminder","arguments":{"title":"QA","at":"2099-10-09 12:30"}}),
            &e
        )
        .is_ok());
    assert!(a.run_tool(&json!({"name":"get_agenda"}), &e).is_ok());
    for action in ["start", "pause", "resume", "status"] {
        assert!(a
            .run_tool(
                &json!({"name":"focus_timer","arguments":{"action":action}}),
                &e
            )
            .is_ok());
    }
    assert!(a
        .run_tool(
            &json!({"name":"focus_timer","arguments":{"action":"start","minutes":999}}),
            &e
        )
        .is_err());
    assert!(a.run_tool(&json!({"name":"send_email"}), &e).is_err());
    if let Some(old) = old {
        std::env::set_var("DAOZAI_DATA_DIR", old);
    } else {
        std::env::remove_var("DAOZAI_DATA_DIR");
    }
}
