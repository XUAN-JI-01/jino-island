//! Read the account represented by the specifically selected, verified Google CLI.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
#[cfg(windows)]
mod cli;
#[cfg(any(windows, test))]
mod parse;

pub(crate) const CLI_UNTRUSTED: &str = "无法验证 Antigravity CLI 的 Google 签名，请从官网重新安装";
pub(crate) const INSTALL_URL: &str = "https://antigravity.google/docs/getting-started?tab=cli";
pub(crate) const LOGIN_REQUIRED: &str = "请在 Antigravity CLI 中登录";
pub(crate) const SLASH_DISABLED: &str = "请在 Antigravity CLI 启用斜杠命令后刷新";
pub(crate) const CLI_OLD: &str = "请更新 Antigravity CLI 后再连接";
pub(crate) const CLI_MISSING: &str = "请先安装 Antigravity CLI";

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Details {
    pub mode: Option<Mode>,
    pub unavailable: Vec<UnavailableWindow>,
    #[serde(default)]
    pub credits_at: Option<i64>,
    pub credits: Option<f64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnavailableWindow {
    pub reset: Option<i64>,
    pub disabled: bool,
    pub label: String,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    ApiKey,
    Cloud,
    Enterprise,
    Workspace,
    WorkspaceDenied,
}
impl Mode {
    fn guide(self) -> (&'static str, &'static str) {
        const WORKSPACE: &str = "https://antigravity.google/docs/workspace";
        match self {
            Self::ApiKey => (
                crate::tr!("API Key 模式", "API key"),
                "https://aistudio.google.com/usage",
            ),
            Self::Cloud => (
                crate::tr!("Google Cloud 按量计费", "Google Cloud billing"),
                "https://console.cloud.google.com/billing",
            ),
            Self::Enterprise => (
                crate::tr!("企业共享额度", "Shared enterprise quota"),
                "https://console.cloud.google.com/gemini-enterprise",
            ),
            Self::Workspace => (
                crate::tr!("Workspace 暂无可读取额度", "Workspace usage is unavailable"),
                WORKSPACE,
            ),
            Self::WorkspaceDenied => (
                crate::tr!(
                    "组织未开放访问",
                    "Access is restricted by your organization"
                ),
                WORKSPACE,
            ),
        }
    }
    pub(crate) fn label(self) -> &'static str {
        self.guide().0
    }
    pub(crate) fn url(self) -> Option<&'static str> {
        Some(self.guide().1)
    }
}
#[cfg(any(windows, test))]
enum Failure {
    UnsupportedMode(Mode),
    Login,
    Temporary(String),
    Message(String),
}

#[cfg(windows)]
pub(super) fn discover() -> Option<PathBuf> {
    cli::discover()
}
#[cfg(not(windows))]
pub(super) fn discover() -> Option<PathBuf> {
    None
}
#[cfg(windows)]
fn lock_official_cli(path: &Path) -> Option<std::fs::File> {
    crate::messenger::trust::lock_signed_executable(path, |name| {
        name.eq_ignore_ascii_case("Google LLC")
    })
}
#[cfg(any(windows, test))]
fn collect(
    mut report: impl FnMut(bool) -> Result<serde_json::Value, Failure>,
) -> Result<super::Snapshot, (String, u64)> {
    let first = report(false);
    let mut snapshot = super::Snapshot {
        plan: "当前 CLI 账号".to_owned(),
        at: chrono::Utc::now().timestamp(),
        ..Default::default()
    };
    let mode = match first {
        Ok(data) => {
            let parsed = parse::usage(&data).map_err(|s| (s, 60))?;
            let credits = match report(true) {
                Ok(credit_report) => parse::credits(&credit_report),
                Err(Failure::Message(_) | Failure::Temporary(_)) => None,
                Err(Failure::Login | Failure::UnsupportedMode(_)) => {
                    return Err(("CLI 登录状态已变化，请确认当前账号后刷新".to_string(), 0))
                }
            };
            snapshot.windows = parsed.windows;
            snapshot.antigravity = Some(Details {
                mode: None,
                unavailable: parsed.unavailable,
                credits,
                credits_at: credits.map(|_| chrono::Utc::now().timestamp()),
            });
            return Ok(snapshot);
        }
        Err(Failure::Login) => return Err((LOGIN_REQUIRED.to_owned(), 120)),
        Err(Failure::Message(reason)) => return Err((reason, 0)),
        Err(Failure::Temporary(reason)) => return Err((reason, 60)),
        Err(Failure::UnsupportedMode(mode)) => mode,
    };
    snapshot.antigravity = Some(Details {
        mode: Some(mode),
        ..Details::default()
    });
    Ok(snapshot)
}
#[cfg(windows)]
pub(super) fn fetch(source: &Path) -> Result<super::Snapshot, (String, u64)> {
    let selected = discover().ok_or_else(|| (CLI_MISSING.to_owned(), 0))?;
    if selected != source {
        return Err(("Antigravity CLI 位置已变化，请重新连接".to_owned(), 0));
    }
    let installed = std::fs::canonicalize(selected).map_err(|_| (CLI_MISSING.to_owned(), 0))?;
    let locked = lock_official_cli(&installed).ok_or_else(|| (CLI_UNTRUSTED.to_owned(), 0))?;
    collect(|credits| cli::report(&installed, &locked, credits))
}
#[cfg(not(windows))]
pub(super) fn fetch(_: &Path) -> Result<super::Snapshot, (String, u64)> {
    Err((CLI_MISSING.to_owned(), 0))
}

#[cfg(test)]
#[test]
fn account_managed_elsewhere_does_not_request_a_credit_report() {
    let snap = collect(|credits| {
        assert!(!credits);
        Err(Failure::UnsupportedMode(Mode::Cloud))
    })
    .unwrap();
    assert_eq!(snap.antigravity.unwrap().mode, Some(Mode::Cloud));
    assert!(snap.windows.is_empty());
}
