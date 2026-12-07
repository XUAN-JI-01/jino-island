//! Manual relay connections and developer-plan keys share a small form. The
//! selected method decides which proof may leave the form on explicit submit.
use super::{egui, quota, settings_control_row, App, Cmd, Provider, State};
use egui::{Button, TextEdit, Ui};
use quota::api::Connect;
#[derive(Clone, Copy, PartialEq, Eq)]
enum Method {
    Subscription,
    Endpoint,
    Discover,
    UserBalance,
    Custom,
}
impl Method {
    fn selected(s: &State) -> Self {
        match s.provider {
            Provider::RelayCustom => Self::Custom,
            Provider::NewApi if s.relay_user_token => Self::UserBalance,
            p if !p.relay() => Self::Subscription,
            _ if s.relay_manual => Self::Endpoint,
            _ => Self::Discover,
        }
    }
    fn ready(self, s: &State) -> bool {
        let key = !s.api_key.trim().is_empty();
        if self != Self::Subscription && s.source.trim().is_empty() {
            return false;
        }
        match self {
            Self::Custom => !s.relay_script.trim().is_empty(),
            Self::UserBalance => key && !s.relay_user_id.trim().is_empty(),
            _ => key,
        }
    }
    fn begin(self, s: &mut State) -> Connect {
        let endpoint = s.source.trim().to_owned();
        let name = s.alias.clone();
        let key = std::mem::take(&mut s.api_key);
        match self {
            Self::Custom => Connect::start_custom(
                endpoint,
                name,
                quota::relay::script::Credential {
                    script: s.relay_script.clone(),
                    api_key: key,
                    access_token: std::mem::take(&mut s.relay_access_token),
                    user_id: s.relay_user_id.clone(),
                },
            ),
            Self::UserBalance => {
                Connect::start_new_api_user(endpoint, name, key, s.relay_user_id.clone())
            }
            Self::Discover => Connect::start_auto(endpoint, name, key),
            Self::Endpoint | Self::Subscription => Connect::start(s.provider, endpoint, name, key),
        }
    }
}
fn field(ui: &mut Ui, text: &mut String, hint: &str, private: bool) -> egui::Response {
    ui.add_sized(
        [ui.available_width(), 27.],
        TextEdit::singleline(text).hint_text(hint).password(private),
    )
}
fn relay_input(ui: &mut Ui, s: &mut State, method: Method) {
    if s.connect_target.is_some() {
        ui.label(crate::tr!("使用已保存的 {} 接口","Use the saved {} connection";s.provider.display_name()));
    } else if method == Method::Discover {
        ui.label(crate::tr!(
            "自动识别站点类型",
            "Detect site type automatically"
        ));
    }
    let prompt = match method {
        Method::Custom => crate::tr!(
            "支持粘贴 CC Switch 的 request / extractor 查询脚本。",
            "You can paste a CC Switch request / extractor script."
        ),
        Method::UserBalance => crate::tr!(
            "填写 New API 站点个人设置中的 Access Token 和用户 ID，查询账户余额。",
            "Enter the access token and user ID from your New API profile to check the balance."
        ),
        _ => crate::tr!(
            "填写站点网站地址和 API Key，读取站点提供的额度。",
            "Enter the site address and API key to read quota."
        ),
    };
    ui.label(prompt);
    let hint = if method == Method::Custom {
        crate::tr!(
            "HTTPS 站点或本机 HTTP 地址（可含子目录）",
            "HTTPS site or local HTTP address (subpaths allowed)"
        )
    } else {
        crate::tr!(
            "https://你的站点地址（可含子目录）",
            "https://your-site (subpaths allowed)"
        )
    };
    field(ui, &mut s.source, hint, false);
    if method == Method::UserBalance {
        settings_control_row(ui, crate::tr!("用户 ID", "User ID"), 64., |ui| {
            field(
                ui,
                &mut s.relay_user_id,
                crate::tr!(
                    "站点个人资料中的数字 ID",
                    "Numeric ID from your site profile"
                ),
                false,
            )
        });
    }
}
fn plan_input(ui: &mut Ui, s: &mut State) -> Option<&'static str> {
    if s.provider == Provider::OpenCodeGo {
        ui.label(crate::tr!(
            "查询 OpenCode Go 套餐使用率，不查询 Zen 按量余额。",
            "Shows OpenCode Go plan usage. Zen pay-as-you-go balance is excluded."
        ));
        return None;
    }
    if s.source != "cn" && s.source != "global" {
        s.source = String::from("cn");
    }
    let glm = s.provider == Provider::Glm;
    let show = ui
        .horizontal_wrapped(|ui| {
            ui.label(crate::tr!("账号地区", "Account region"));
            for (tag, name) in [
                ("cn", crate::tr!("中国区", "China")),
                ("global", crate::tr!("国际区", "Global")),
            ] {
                if ui.selectable_label(s.source == tag, name).clicked() {
                    s.source = tag.into();
                }
            }
            glm && ui
                .small_button(crate::tr!("获取密钥", "Get key"))
                .on_hover_text(crate::tr!(
                    "打开所选地区的 Coding Plan 控制台",
                    "Open the Coding Plan console for this region"
                ))
                .clicked()
        })
        .inner;
    ui.label(if glm {
        crate::tr!(
            "请填写 Coding Plan 套餐 Key。ZCode 体验额度可在官方客户端查看。",
            "Enter a Coding Plan key. ZCode trial quota is shown in the official client."
        )
    } else {
        crate::tr!(
            "读取 MiniMax Coding Plan；按量 API 余额暂不包含。",
            "Shows MiniMax Coding Plan usage. Metered API balance is excluded."
        )
    });
    if show {
        Some(if s.source == "global" {
            "https://z.ai/manage-apikey/apikey-list"
        } else {
            "https://bigmodel.cn/coding-plan/personal/overview"
        })
    } else {
        None
    }
}
impl App {
    pub(super) fn account_api_form(&mut self, ui: &mut Ui) {
        let s = &mut self.quota;
        let method = Method::selected(s);
        let policy = if method == Method::Custom {
            crate::tr!(
                "查询脚本和凭据由 Windows 加密保存在本机。",
                "Windows encrypts and stores the query script and credentials on this device."
            )
        } else {
            crate::tr!(
                "仅查询额度；凭据保存在 Windows 凭据管理器，不写入配置或缓存。",
                "Reads quota only. Credentials are stored in Windows Credential Manager."
            )
        };
        ui.label(policy);
        let mut url = None;
        ui.add_enabled_ui(s.api_connecting.is_none(), |ui| {
            if method == Method::Subscription {
                url = plan_input(ui, s);
            } else {
                relay_input(ui, s, method);
            }
            let hint = match method {
                Method::Custom => crate::tr!(
                    "API Key（脚本需要时填写）",
                    "API key (if required by the script)"
                ),
                Method::UserBalance => crate::tr!(
                    "粘贴用户 Access Token（非 API Key）",
                    "Paste the user access token"
                ),
                _ => crate::tr!("粘贴 API Key", "Paste API key"),
            };
            field(ui, &mut s.api_key, hint, true);
            if method == Method::Custom {
                ui.collapsing(
                    crate::tr!("其他脚本变量（可选）", "Other script variables (optional)"),
                    |ui| {
                        field(ui, &mut s.relay_access_token, "Access Token", true);
                        field(
                            ui,
                            &mut s.relay_user_id,
                            crate::tr!("用户 ID", "User ID"),
                            false,
                        );
                    },
                );
                ui.label(crate::tr!("查询脚本", "Query script"));
                ui.add_sized(
                    [ui.available_width(), 180.],
                    TextEdit::multiline(&mut s.relay_script)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(f32::INFINITY),
                );
            }
            if ui
                .add_enabled(
                    method.ready(s),
                    Button::new(crate::tr!("验证并连接", "Verify and connect")),
                )
                .clicked()
            {
                s.note.clear();
                s.api_connecting = Some(method.begin(s));
            }
        });
        if let Some(url) = url {
            self.pending.push(Cmd::OpenUrl(url.into()));
        }
        if s.api_connecting.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::tr!("正在验证额度…", "Verifying quota…"));
                if ui.button(crate::tr!("取消", "Cancel")).clicked() {
                    s.api_connecting.take();
                    s.note =
                        crate::tr!("已取消，未保存密钥", "Canceled. The key was discarded.").into();
                }
            });
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disjoint_inputs_for_account_tokens_custom_and_plan_keys() {
        let mut s = State {
            provider: Provider::Glm,
            ..Default::default()
        };
        assert!(!Method::selected(&s).ready(&s));
        s.api_key = "authorized-test-value".into();
        assert!(Method::selected(&s).ready(&s));
        s.provider = Provider::NewApi;
        assert!(!Method::selected(&s).ready(&s));
        s.source = "https://example.test".into();
        assert!(Method::selected(&s).ready(&s));
        s.relay_user_token = true;
        assert!(!Method::selected(&s).ready(&s));
        s.relay_user_id = "42".into();
        assert!(Method::selected(&s).ready(&s));
        s.provider = Provider::RelayCustom;
        s.api_key.clear();
        assert!(!Method::selected(&s).ready(&s));
        s.relay_script = "fixture".into();
        assert!(Method::selected(&s).ready(&s));
    }
}
