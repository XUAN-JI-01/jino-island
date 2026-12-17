//! Project identity, release checks and local support tools.
use crate::{
    app::{App, Cmd},
    extras::{setting_row, settings_card, settings_hint},
    updates,
};
use eframe::egui::{self, RichText};
pub(crate) struct About {
    updates: updates::State,
    diagnostic: String,
}

impl Default for About {
    fn default() -> Self {
        Self {
            updates: updates::State::load(crate::model::config_dir().join("update-check.json")),
            diagnostic: String::new(),
        }
    }
}

impl About {
    pub(crate) fn take_feedback(&mut self) -> Option<crate::app::feedback::Action> {
        self.updates.feedback.take()
    }
    pub(crate) fn tick(&mut self, ctx: &egui::Context, automatic: bool) {
        self.updates.poll_with_auto(ctx, automatic);
        self.updates.dialog_ui(ctx);
    }
}

fn log_entries(ui: &mut egui::Ui, block: &str) {
    let mut lines = block.lines();
    if let Some(version) = lines.next() {
        ui.strong(version);
    }
    for item in lines.filter_map(|line| line.strip_prefix("- ")) {
        ui.horizontal_top(|ui| {
            ui.weak("•");
            ui.add(egui::Label::new(item).wrap());
        });
    }
}

const LOG:&str=include_str!("../CHANGELOG.md");
fn current_block(block:&str)->bool{
    block.split_whitespace().next().is_some_and(|v|v.trim_start_matches(['V','v'])==env!("CARGO_PKG_VERSION"))
}
#[test]
fn current_release_has_notes(){
    let mut matches=LOG.split("\n## ").skip(1).filter(|s|current_block(s));
    assert!(matches.next().is_some_and(|v|v.lines().any(|s|s.starts_with("- "))));
    assert!(matches.next().is_none());
}
impl App {
    pub(crate) fn about_settings(&mut self, ui: &mut egui::Ui) {
        let repo = updates::REPOSITORY;
        settings_card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    egui::Image::from_bytes(
                        "bytes://dabai/about-mark.png",
                        include_bytes!("../assets/jino-mark.png").as_slice(),
                    )
                    .fit_to_exact_size(egui::vec2(44., 44.)),
                );
                ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Jino的小岛").size(19.).strong());
                        ui.label(crate::DISPLAY_VERSION);
                    });
                    ui.label(crate::tr!(
                        "作者与维护者  XUAN-JI",
                        "Author and maintainer  XUAN-JI"
                    ));
                });
            });
            settings_hint(ui,crate::tr!("在 Windows 桌面边缘查看 AI 会话、消息和额度，控制音乐，记录待办。","AI sessions, notifications, balances, music and tasks at the edge of your Windows desktop."));
        });
        settings_card(ui, |ui| {
            setting_row(
                ui,
                crate::tr!("自动检查更新", "Automatic update checks"),
                crate::tr!(
                    "每 3 小时检查 GitHub 正式版。发现新版后可在这里下载安装，保留本机设置和记录。",
                    "Check GitHub every three hours. Install updates here and keep your local settings and history."
                ),
                &mut self.settings.dabai.check_releases,
            );
            ui.separator();
            self.about.updates.ui(ui);
            if ui.link(crate::tr!("GitHub 发布页", "GitHub Releases")).clicked() {
                self.pending.push(Cmd::OpenUrl(format!("{repo}/releases")));
            }
        });
        settings_card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .link(crate::tr!("GitHub 项目主页", "GitHub project"))
                    .clicked()
                {
                    self.pending.push(Cmd::OpenUrl(repo.into()));
                }
                if ui.link(crate::tr!("反馈问题", "Report an issue")).clicked() {
                    self.pending.push(Cmd::OpenUrl(format!("{repo}/issues")));
                }
            });
            ui.separator();
            ui.strong(crate::tr!("问题排查", "Troubleshooting"));
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(crate::tr!("打开本地数据目录", "Open Data Folder"))
                    .clicked()
                {
                    self.pending.push(Cmd::Open(crate::model::config_dir()));
                }
                if ui
                    .button(crate::tr!("导出诊断包…", "Export diagnostics…"))
                    .clicked()
                {
                    self.about.diagnostic = match crate::diagnostics_tool::launch() {
                        Ok(()) => crate::tr!(
                            "诊断包将保存到本机。",
                            "The diagnostics archive will be saved locally."
                        )
                        .into(),
                        Err(_) => crate::tr!(
                            "无法启动诊断程序，请查看本地数据目录。",
                            "Could not start diagnostics. Open the local data folder."
                        )
                        .into(),
                    };
                }
            });
            if !self.about.diagnostic.is_empty() {
                settings_hint(ui, &self.about.diagnostic);
            }
        });
        settings_card(ui, |ui| {
            ui.strong(crate::tr!("更新日志", "Changelog (Chinese)"));
            let blocks=LOG.split("\n## ").skip(1);
            if let Some(current)=blocks.clone().find(|s|current_block(s)){
                ui.weak(crate::tr!("当前版本","Current version"));
                log_entries(ui,current);
            }
            let versions=blocks.filter(|s|!current_block(s));
            if let Some(preview)=LOG.split("\n## ").next().and_then(|v|v.split_once("\n### ")).map(|p|p.1) {
                ui.separator();
                log_entries(ui,preview);
            }
            egui::CollapsingHeader::new(crate::tr!("历史版本", "Earlier versions")).show(
                ui,
                |ui| {
                    for block in versions {
                        log_entries(ui, block);
                        ui.add_space(6.);
                    }
                },
            );
        });
        settings_card(ui, |ui| {
            ui.label("© 2026 XUAN-JI");
            egui::CollapsingHeader::new("Everything · voidtools").show(ui,|ui|{
                ui.label(include_str!("../assets/everything/everything-license.txt"));
            });
            ui.label(crate::tr!("内置字体 · 思源黑体 CN 与 HarmonyOS Sans SC","Includes Source Han Sans CN and HarmonyOS Sans SC"));
            ui.label("HarmonyOS Sans Fonts © 2021 Huawei Device Co., Ltd.");
            ui.label("Noto · The Noto Project Authors, Google & Adobe · SIL OFL 1.1");
            egui::CollapsingHeader::new(crate::tr!("第三方许可", "Third-party licenses"))
            .show(ui, |ui| {
                if ui
                    .link(crate::tr!(
                        "查看第三方许可与版权声明",
                        "View third-party licenses and copyright notices"
                    ))
                    .clicked()
                {
                    if let Some(path) = std::env::current_exe()
                        .ok()
                        .and_then(|exe| exe.parent().map(|dir| dir.join("THIRD_PARTY_NOTICES.txt")))
                        .filter(|p| p.is_file())
                    {
                        self.pending.push(Cmd::Open(path));
                    } else {
                        self.pending.push(Cmd::OpenUrl(format!(
                            "{repo}/blob/main/THIRD_PARTY_NOTICES.txt"
                        )));
                    }
                }
                ui.strong(crate::tr!("项目许可证 · MIT", "Project license · MIT"));
                ui.add(egui::Label::new(include_str!("../LICENSE")).wrap().selectable(true));
            });
        });
    }
}
