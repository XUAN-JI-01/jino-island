//! Each switch owns just one exact local stdio entry; never replace a foreign server.
use super::*;
use serde::Deserialize;
use serde_json::value::RawValue;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
pub(super) const NAMES: [&str; 4] = ["WorkBuddy", "Codex", "Qoder", "Qwen Code"];
const IDS: [&str; 4] = ["workbuddy", "codex", "qoder", "qwen"];
const BAD: &str = "无法安全解析配置，请在客户端检查原文件。";
const CONFLICT: &str = "已有其他 jino 配置，请先在客户端确认。";
const CHANGED: &str = "配置刚刚发生变化，请刷新后再试。";
const MISSING: &str = "未找到客户端目录，请先启动客户端完成初始化。";
type Res<T> = Result<T, &'static str>;
fn target(i: usize) -> Res<PathBuf> {
    let root = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .ok_or(MISSING)?;
    let dir = |key: &str, default: &str| {
        std::env::var_os(key)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| root.join(default))
    };
    let path = match i {
        0 => dir("WORKBUDDY_CONFIG_DIR", ".workbuddy").join("mcp.json"),
        1 => dir("CODEX_HOME", ".codex").join("config.toml"),
        2 => {
            let cn = root.join(".qoder-cn/mcp.json");
            let global = root.join(".qoder");
            // Legacy builds only when their dedicated file actually exists.
            if cn.is_file() && global.is_dir() {
                return Err("检测到多个 Qoder 目录，请使用手动配置。");
            }
            if cn.is_file() {
                cn
            } else if global.join("mcp.json").is_file() && !global.join("settings.json").is_file() {
                global.join("mcp.json")
            } else {
                global.join("settings.json")
            }
        }
        3 => root.join(".qwen/settings.json"),
        _ => return Err(MISSING),
    };
    if !path.parent().is_some_and(Path::is_dir) {
        return Err(MISSING);
    }
    Ok(path)
}
fn read(path: &Path) -> Res<Option<String>> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() && !m.is_symlink() && m.len() <= 4 * 1024 * 1024 => {
            fs::read_to_string(path).map(Some).map_err(|_| BAD)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => Err(BAD),
    }
}
fn entry(i: usize, exe: &str) -> Value {
    let mut v = json!({"command":exe,"args":["--mcp",IDS[i]]});
    if i != 3 {
        v["type"] = json!("stdio");
    }
    v
}
fn block(exe: &str) -> String {
    format!(
        "[mcp_servers.jino]\ncommand = {}\nargs = [\"--mcp\", \"codex\"]\n",
        json!(exe)
    )
}
fn codex(old: &str, exe: &str, on: bool) -> Res<(bool, String)> {
    let doc = toml_edit::Document::parse(old).map_err(|_| BAD)?;
    let current = doc.get("mcp_servers").and_then(|m| m.get("jino"));
    let expected = block(exe);
    let next = if current.is_some() {
        let pos = old.rfind(&expected).ok_or(CONFLICT)?;
        let item = current.unwrap();
        if item.as_table().is_none_or(|t| t.len() != 2)
            || !item.span().is_some_and(|s| s.start == pos)
        {
            return Err(CONFLICT);
        }
        if on {
            old.into()
        } else {
            format!("{}{}", &old[..pos], &old[pos + expected.len()..])
        }
    } else if on {
        format!("{old}\n{expected}")
    } else {
        old.into()
    };
    let parsed = toml_edit::Document::parse(next.as_str()).map_err(|_| BAD)?;
    if parsed
        .get("mcp_servers")
        .and_then(|m| m.get("jino"))
        .is_some()
        != on
    {
        return Err(CONFLICT);
    }
    Ok((current.is_some(), next))
}
// Splice a validated object without reserializing unrelated settings, numbers or secrets.
#[derive(Deserialize)]
struct Root<'a> {
    #[serde(borrow, rename = "mcpServers")]
    servers: Option<&'a RawValue>,
}
#[derive(Deserialize)]
struct Servers<'a> {
    #[serde(borrow)]
    jino: Option<&'a RawValue>,
}
fn merge(old: &str, i: usize, exe: &str, on: bool) -> Res<(bool, String)> {
    let (bom, body) = old
        .strip_prefix('\u{feff}')
        .map_or(("", old), |s| ("\u{feff}", s));
    let (had, next) = if i == 1 {
        codex(body, exe, on)?
    } else {
        let doc: Root = serde_json::from_str(body).map_err(|_| BAD)?;
        let parsed: Value = serde_json::from_str(body).map_err(|_| BAD)?;
        if !parsed.is_object() || parsed.get("mcpServers").is_some_and(|x| !x.is_object()) {
            return Err(BAD);
        }
        let object = doc.servers.map_or(body.trim(), RawValue::get);
        let expected = entry(i, exe);
        let current = if doc.servers.is_some() {
            serde_json::from_str::<Servers>(object)
                .map_err(|_| BAD)?
                .jino
        } else {
            None
        };
        if parsed["mcpServers"].get("jino").is_some() && parsed["mcpServers"]["jino"] != expected {
            return Err(CONFLICT);
        }
        let start = object.as_ptr() as usize - body.as_ptr() as usize;
        let mut next = body.to_owned();
        if let Some(raw) = current {
            if !on {
                let p = raw.get().as_ptr() as usize - body.as_ptr() as usize;
                let mut a = body[..p]
                    .trim_end()
                    .strip_suffix(':')
                    .ok_or(BAD)?
                    .trim_end()
                    .strip_suffix("\"jino\"")
                    .ok_or(CONFLICT)?
                    .len();
                let mut b = p + raw.get().len();
                if let Some(prefix) = body[..a].trim_end().strip_suffix(',') {
                    a = prefix.len()
                } else if let Some(suffix) = body[b..].trim_start().strip_prefix(',') {
                    b = body.len() - suffix.len()
                }
                next.replace_range(a..b, "");
            }
        } else if on {
            let pair = if doc.servers.is_some() {
                format!("\"jino\":{expected}")
            } else {
                format!("\"mcpServers\":{}", json!({"jino":expected}))
            };
            let comma = if object[1..].trim_start().starts_with('}') {
                ""
            } else {
                ","
            };
            next.insert_str(start + 1, &format!("\n  {pair}{comma}\n"));
        }
        let after: Value = serde_json::from_str(&next).map_err(|_| BAD)?;
        if (after["mcpServers"]["jino"] == expected) != on {
            return Err(CONFLICT);
        }
        (current.is_some(), next)
    };
    Ok((had, format!("{bom}{next}")))
}
fn edit_file(path: &Path, i: usize, exe: &str, want: Option<bool>) -> Res<bool> {
    let old = read(path)?;
    let default = if i == 1 { "" } else { "{}" };
    let (active, next) = merge(
        old.as_deref().unwrap_or(default),
        i,
        exe,
        want.unwrap_or(true),
    )?;
    let Some(on) = want else { return Ok(active) };
    if active == on {
        return Ok(active);
    }
    if read(path)? != old {
        return Err(CHANGED);
    }
    crate::model::atomic_write(path, next.as_bytes())
        .map_err(|_| "配置写入失败，请检查文件权限。")?;
    if read(path)?.as_deref() != Some(&next) {
        return Err(CHANGED);
    }
    Ok(on)
}
fn configured(i: usize, want: Option<bool>) -> Res<bool> {
    let exe = std::env::current_exe().map_err(|_| BAD)?;
    edit_file(&target(i)?, i, exe.to_str().ok_or(BAD)?, want)
}
pub(super) fn tag() -> Option<usize> {
    let tag = std::env::args_os().nth(2)?;
    IDS.iter().position(|id| tag == *id)
}
#[cfg(windows)]
pub(super) fn forward(i: Option<usize>, p: &Value) -> Option<Value> {
    if i.is_some_and(|i| configured(i, None) != Ok(true)) {
        return Some(reply("此客户端已断开，请检查小岛中的接入开关。", true));
    }
    crate::agent_bridge::tool(p)
}
#[derive(Default)]
pub(crate) struct State {
    checked: Option<Instant>,
    show_check: Option<usize>,
    rows: [Option<Res<bool>>; 4],
    notice: Option<(usize, &'static str)>,
    // A receipt only comes from a managed stdio worker when the client requests tools.
    peers: [Vec<u32>; 4],
}
fn alive(pid: u32) -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::{
            Foundation::CloseHandle,
            System::Threading::{
                GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            },
        };
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut code = 0;
        let running = GetExitCodeProcess(h, &mut code).is_ok() && code == 259;
        let _ = CloseHandle(h);
        running
    }
    #[cfg(not(windows))]
    {
        pid != 0
    }
}
impl State {
    pub(super) fn receipt(&mut self, p: &Value) -> bool {
        let Some(i) = p["_jino_peer"]
            .as_u64()
            .and_then(|i| self.peers.get_mut(i as usize))
        else {
            return false;
        };
        let pid = p["pid"].as_u64().unwrap_or(0) as u32;
        if pid != 0 && !i.contains(&pid) {
            i.retain(|x| alive(*x));
            if i.len() < 32 {
                i.push(pid)
            }
        }
        true
    }
    pub(super) fn show(&mut self, ui: &mut egui::Ui, enabled: &mut bool) {
        if self
            .checked
            .is_none_or(|t| t.elapsed() > Duration::from_secs(3))
        {
            self.checked = Some(Instant::now());
            for i in 0..4 {
                self.rows[i] = Some(configured(i, None));
                self.peers[i].retain(|p| alive(*p));
            }
        }
        ui.ctx().request_repaint_after(Duration::from_secs(3));
        for (i, name) in NAMES.iter().enumerate() {
            let row = self.rows[i].unwrap_or(Err(MISSING));
            let mut on = row == Ok(true);
            let failed =
                self.notice.is_some_and(|(j, _)| i == j) || matches!(row,Err(e) if e!=MISSING);
            let label = if failed {
                "连接失败"
            } else if row == Err(MISSING) {
                "未检测到"
            } else if !on {
                "未连接"
            } else if !*enabled {
                "已暂停"
            } else if !self.peers[i].is_empty() {
                "连接成功"
            } else {
                "等待连接"
            };
            ui.push_id(("mcp", i), |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(30.);
                    ui.label(*name);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let changed = ui
                            .add_enabled_ui(row.is_ok() && (*enabled || on), |ui| {
                                crate::extras::setting_switch(ui, &mut on, name)
                            })
                            .inner;
                        if changed {
                            self.notice = None;
                            match configured(i, Some(on)) {
                                Ok(v) => {
                                    self.rows[i] = Some(Ok(v));
                                    if !v {
                                        self.peers[i].clear();
                                    }
                                }
                                Err(e) => self.notice = Some((i, e)),
                            }
                            ui.ctx().request_repaint();
                        }
                        if ui
                            .add_sized([72., 25.], egui::Button::new("检测"))
                            .clicked()
                        {
                            self.checked = None;
                            self.show_check = if self.show_check == Some(i) {
                                None
                            } else {
                                Some(i)
                            };
                            self.notice = None;
                            ui.ctx().request_repaint();
                        }
                        super::status(ui, label).on_hover_text(
                            target(i)
                                .map(|p| p.display().to_string())
                                .unwrap_or_else(String::from),
                        );
                    });
                });
                if self.show_check == Some(i) {
                    let desc = match label {
                        "连接成功" => "已收到客户端的工具列表请求。",
                        "等待连接" => {
                            "已写入配置，等待客户端请求工具列表。请刷新 MCP 或重启客户端。"
                        }
                        "未连接" => "未配置。打开右侧开关即可接入。",
                        "已暂停" => "已保留配置，当前总开关已关闭。",
                        "未检测到" => MISSING,
                        _ => "检查配置时出错，原文件已保留。",
                    };
                    settings_hint(ui, desc);
                }
                if let Some(e) = self
                    .notice
                    .filter(|(j, _)| *j == i)
                    .map(|(_, e)| e)
                    .or(row.err().filter(|e| *e != MISSING))
                {
                    settings_hint(ui, e);
                }
            });
        }
    }
}
#[test]
fn managed_mcp_124() {
    let root = std::env::temp_dir().join(format!("jino-config-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let exe = r"D:\用户 程序\Jino的小岛.exe";
    for i in 0..4 {
        let p = root.join(i.to_string());
        let original = if i == 1 {
            "# keep\n[mcp_servers.other]\ncommand='keep'\n"
        } else {
            r#"{"hooks":{"key":true},"mcpServers":{"other":{"n":123456789123456789123}}}"#
        };
        fs::write(&p, original).unwrap();
        assert_eq!(edit_file(&p, i, exe, Some(true)), Ok(true));
        assert_eq!(edit_file(&p, i, exe, None), Ok(true));
        assert_eq!(edit_file(&p, i, exe, Some(false)), Ok(false));
        let result = fs::read_to_string(&p).unwrap();
        assert!(result.contains("keep") || result.contains("123456789123456789123"));
        assert_eq!(edit_file(&p, i, exe, None), Ok(false));
    }
    for s in [
        "[]",
        "{",
        "{\"mcpServers\":null}",
        r#"{"mcpServers":{"jino":{"command":"other"}}}"#,
        r#"{"mcpServers":{},"mcpServers":{}}"#,
    ] {
        assert!(merge(s, 0, exe, true).is_err());
    }
    assert!(merge("[mcp_servers.jino]\ncommand='a'", 1, exe, true).is_err());
    for s in ["{}", "\u{feff}{\"test\":1}", "{\"mcpServers\":{}}"] {
        let next = merge(s, 0, exe, true).unwrap().1;
        assert!(merge(&next, 0, exe, false).unwrap().0)
    }
}

pub(super) fn setup_guide(ui: &mut egui::Ui) {
    let id = ui.make_persistent_id("jino-mcp-setup");
    let mut selected = ui
        .data(|d| d.get_temp::<usize>(id))
        .unwrap_or_default()
        .min(3);
    egui::CollapsingHeader::new(egui::RichText::new("连接教程").strong()).id_salt("jino-mcp-help").show(ui, |ui| {
   ui.horizontal_wrapped(|ui|{
      for (i,name) in NAMES.iter().enumerate(){ui.selectable_value(&mut selected,i,*name);}
   });
   ui.data_mut(|d|d.insert_temp(id,selected));
   let how=[
      "在 WorkBuddy 桌面端打开「连接器」，查看本地 MCP 服务 jino 是否启用。尝试刷新服务。若没有刷新入口，从托盘退出 WorkBuddy 后再打开，新建会话。",
      "在 Codex 设置中查看 MCP 服务器，确认 jino 已启用。重启客户端并新建会话。使用命令行时也可用 /mcp 查看工具列表。",
      "在 Qoder 的「连接器」或 MCP 设置中找到 jino，检查服务开关。重新加载或重启 Qoder，再新建会话。",
      "退出旧的 Qwen Code 会话，在新终端重新启动。输入 /mcp 查看服务和工具，按客户端提示确认信任。",
   ][selected];
   let hint=if selected==0{"打开上方总开关，再开启 WorkBuddy。小岛会写入本机配置，无需将 JSON 发到聊天框。"}else{"开启上方总开关和所选客户端。保持小岛运行，确保桌面已解锁。"};
   for (n,title,text) in [("01","在小岛中授权",hint),("02","让客户端加载工具",how),("03","在新会话中验证","发送「请用 jino 查询当前专注状态，不要启动计时」。能返回小岛当前的计时状态，就说明可以调用。")]{
      ui.add_space(4.);
      ui.horizontal_wrapped(|ui|{
        ui.colored_label(ui.visuals().hyperlink_color,n);ui.strong(title);
      });
      ui.add(egui::Label::new(text).wrap());
   }
   if ui.button("复制验证语句").clicked(){ui.ctx().copy_text("请用 jino 查询当前专注状态，不要启动计时。".into());}
   ui.add_space(5.);
   ui.strong("一直显示「等待连接」？");
   ui.add(egui::Label::new("「检测」只核对配置。客户端请求工具列表后，小岛才显示绿色「连接成功」。先检查客户端是否允许本地工具，再确认使用的是同一 Windows 用户和同一安装目录。会话提醒与工具调用分别连接。").wrap());
   if let Ok(p)=target(selected){
     ui.add(egui::Label::new(egui::RichText::new(format!("配置位置  {}",p.display())).weak()).wrap().selectable(true));
   }
   settings_hint(ui,"连接失败时，先查看「检测」下方的原因。使用自定义配置目录的客户端可展开「手动接入」，保留其他服务，避免重复添加 jino。只授权信任的客户端。");
 });
}
