use crate::{
    app::App,
    extras::{setting_row, settings_card, settings_hint, settings_label, settings_segmented},
};
use eframe::egui;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Options {
    summon: bool,
    binding: String,
    pass: bool,
    modifier: u8,
    games: bool,
    pub mcp: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            summon: false,
            binding: "Ctrl+Shift+F11".into(),
            pass: false,
            modifier: 0,
            games: true,
            mcp: false,
        }
    }
}
#[derive(Default)]
pub(crate) struct State {
    draft: Option<String>,
    conflict: bool,
    pub summon_until: Option<f64>,
    pub clients: crate::mcp::clients::State,
    pub client: usize,
    pub copied: bool,
    pub requests: Option<std::sync::mpsc::Receiver<crate::mcp::Request>>,
    pub duration: Option<f32>,
}
fn binding(s: &str) -> Option<(u32, u32)> {
    let mut parts = s
        .split('+')
        .map(|p| p.trim().to_ascii_uppercase())
        .collect::<Vec<_>>();
    let key = parts.pop()?;
    let vk = match key.as_bytes() {
        [k @ (b'A'..=b'Z' | b'0'..=b'9')] => *k as u32,
        _ => {
            let n = key.strip_prefix('F')?.parse::<u32>().ok()?;
            if !(1..=24).contains(&n) || n == 12 {
                return None;
            }
            0x6f + n
        }
    };
    let mut flags = 0;
    for p in parts {
        let f = match p.as_str() {
            "ALT" => 1,
            "CTRL" => 2,
            "SHIFT" => 4,
            _ => return None,
        };
        if flags & f != 0 {
            return None;
        }
        flags |= f;
    }
    (flags & 3 != 0 && !(flags == 1 && vk == 0x73)).then_some((flags, vk))
}
impl App {
    pub fn quick_settings(&mut self, ui: &mut egui::Ui) {
        #[cfg(windows)]
        {
            let opts=&mut self.settings.dabai.atmosphere;
            settings_label(ui,crate::tr!("小岛搜索","Jino Search"));
            settings_card(ui,|ui|{
                setting_row(ui,"Alt + Space",crate::tr!("搜索应用、设置和文件。开启后替代 Windows 窗口菜单快捷键，也可以点击悬浮任务栏上的放大镜。","Search from the dock or replace the Windows menu shortcut."),&mut opts.search_key);
                if opts.search_key && self.dabai.search.conflict {settings_hint(ui,crate::tr!("快捷键已被占用，可从悬浮任务栏打开。","Shortcut in use. Use the dock instead."));}
                ui.separator();
                setting_row(ui,crate::tr!("Everything 文件搜索","Everything file search"),crate::tr!("优先查询已运行的 Everything。否则使用内置版，仅在本机索引桌面、文档和下载目录，首次建立索引需要一点时间。","Use running Everything or index Desktop, Documents and Downloads locally."),&mut opts.index_files);
                if ui.button(crate::tr!("打开搜索","Open search")).clicked(){self.dabai.search.request();}
            });
        }
        settings_label(ui, crate::tr!("快捷操作", "Quick access"));
        let opts = &mut self.settings.dabai.atmosphere.access;
        let s = &mut self.atmosphere.quick;
        settings_card(ui, |ui| {
            setting_row(
                ui,
                crate::tr!("快捷唤起小岛", "Summon Jino"),
                crate::tr!(
                    "按组合键展开。鼠标移入后，移出即收起。",
                    "Open with a shortcut. Leave the island to close."
                ),
                &mut opts.summon,
            );
            if opts.summon {
                ui.horizontal_wrapped(|ui| {
                    if let Some(input) = &mut s.draft {
                        let edit = ui.add(
                            egui::TextEdit::singleline(input)
                                .desired_width(137.)
                                .char_limit(32),
                        );
                        let valid = binding(input).is_some();
                        if ui.add_enabled(valid, egui::Button::new("保存")).clicked()
                            || valid
                                && edit.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                        {
                            opts.binding = input.trim().into();
                            s.draft = None;
                            s.conflict = false;
                        } else if ui.button("取消").clicked() {
                            s.draft = None;
                        }
                        if !valid {
                            ui.weak("请用 Ctrl 或 Alt 搭配字母、数字或功能键");
                        }
                    } else {
                        ui.label(egui::RichText::new(&opts.binding).strong());
                        if ui.button("修改组合键").clicked() {
                            s.draft = Some(opts.binding.clone());
                        }
                    }
                });
                if s.conflict {
                    ui.colored_label(
                        egui::Color32::from_rgb(246, 126, 80),
                        "注册失败，组合键可能已被占用",
                    );
                }
            }
            ui.separator();
            setting_row(
                ui,
                crate::tr!("按住穿透点击", "Click through"),
                crate::tr!(
                    "按住指定键，点击小岛下方的窗口。松开恢复。",
                    "Hold the key to click the window behind Jino."
                ),
                &mut opts.pass,
            );
            if opts.pass {
                settings_segmented(
                    ui,
                    &mut opts.modifier,
                    &[(0, "Ctrl"), (1, "Shift"), (2, "Alt")],
                    61.,
                );
                if opts.modifier == 2 {
                    settings_hint(ui, "选择 Alt 时，穿透优先于 Alt 拖动排序。");
                }
            }
            ui.separator();
            setting_row(
                ui,
                crate::tr!("全屏游戏防误触", "Game guard"),
                crate::tr!(
                    "系统识别到当前屏幕的全屏游戏时，收起小岛并暂停悬停展开。",
                    "Disable hover on the display running a full-screen game."
                ),
                &mut opts.games,
            );
        });
    }
    pub fn guard_games(&self) -> bool {
        self.settings.dabai.atmosphere.access.games
    }
    #[cfg(windows)]
    pub fn sync_quick_access(&mut self, w: &crate::native::Window, env: &mut crate::app::Env) {
        let o = &self.settings.dabai.atmosphere.access;
        let key = binding(&o.binding).filter(|_| o.summon);
        let pass = if o.pass && !self.tracking_position_pointer() {
            [0x11, 0x10, 0x12].get(o.modifier as usize).copied()
        } else {
            None
        };
        let (failed, fire, down) = w.sync_shortcut(key, pass);
        let (taken,search)=w.sync_search(self.settings.dabai.atmosphere.search_key);
        self.dabai.search.conflict=taken;
        if let Some(cursor)=search.filter(|_|!env.screen_locked) {
            self.dabai.search.request_at(cursor);
        }
        self.atmosphere.quick.conflict = failed;
        env.quick_open = fire && o.summon;
        env.pass_input = down;
        if down {
            env.cursor = None;
            env.resident_alt_down = false;
        }
    }
    pub(crate) fn keyboard_open(&mut self, env: &crate::app::Env, inside: bool) -> bool {
        if env.screen_locked
            || env.fullscreen_hidden
            || env.pass_input
            || !self.settings.dabai.atmosphere.access.summon
        {
            self.atmosphere.quick.summon_until = None;
            return false;
        }
        if env.quick_open {
            self.atmosphere.quick.summon_until = Some(env.t + 12.);
            self.dabai.hidden = false;
            self.hover_lock = false;
        }
        let active = self
            .atmosphere
            .quick
            .summon_until
            .is_some_and(|t| env.t < t);
        if !active || inside && self.open {
            self.atmosphere.quick.summon_until = None;
        }
        active
    }
}
#[test]
fn island_122_keys() {
    assert_eq!(binding("Ctrl+Shift+F11"), Some((6, 122)));
    assert_eq!(binding("Alt + j"), Some((1, 74)));
    for bad in [
        "Q",
        "Alt+F4",
        "Ctrl+F12",
        "Ctrl+Ctrl+M",
        "Ctrl+Space+8",
        "Shift+M",
        "Alt+F90",
    ] {
        assert!(binding(bad).is_none());
    }
}
