//! In-memory sample accounts for the recording build. No server or credentials are required.
use super::App;
use crate::{calendar, mail};
fn invitation(title: &str, key: &str, offset: i64) -> mail::Meeting {
    let start = chrono::Local::now() + chrono::Duration::seconds(offset);
    mail::Meeting {
        start: start.timestamp(),
        at: start.format("%m-%d %H:%M").to_string(),
        end: None,
        uid: key.to_owned(),
        title: title.to_owned(),
        all_day: false,
    }
}
impl App {
    pub fn mail_demo(&mut self) {
        let mode = std::env::var("DAOZAI_MAIL_DEMO").unwrap_or_default();
        self.settings_tab = 7;
        let address = "inbox@example.invalid";
        if mode == "fail" {
            self.mail.form.provider = mail::Provider::Qq;
            self.mail.form.email = address.into();
            self.mail.note = format!("{address}：连接失败，请检查授权码");
            self.mail.testing = None;
            return;
        }
        let accounts = [
            (address, mail::Provider::Qq),
            ("notes@example.invalid", mail::Provider::ICloud),
        ];
        self.mail.accounts = accounts
            .into_iter()
            .map(|(email, provider)| {
                self.mail
                    .status
                    .insert(email.to_owned(), mail::Status::Ready);
                mail::Account {
                    provider,
                    email: email.into(),
                    enabled: false,
                    custom: None,
                    use_windows_proxy: false,
                }
            })
            .collect();
        let samples = [
            (
                "设备服务",
                "设备登录验证",
                "09:41",
                "本次登录的验证码是 482913。",
            ),
            (
                "账户中心",
                "新设备已登记",
                "09:38",
                "你的新设备已加入账户。",
            ),
            (
                "项目组",
                "邀请你参加方案评审",
                "09:12",
                "会议安排在十分钟后，邀请附在邮件中。",
            ),
            ("社区驿站", "包裹可领取", "08:57", "你的包裹已送到前台。"),
        ];
        self.mail.recent = samples
            .into_iter()
            .enumerate()
            .map(|(i, (from, subject, time, body))| mail::Item {
                from: from.into(),
                subject: subject.into(),
                summary: body.into(),
                time: time.into(),
                account: address.into(),
                uid: 900 - i as u32,
                received_unix: None,
                html: "".into(),
                links: vec![],
                code: (i == 0 && mode != "list").then(|| "482913".to_string()),
                meeting: (i == 2).then(|| invitation("方案评审", "preview-review", 600)),
            })
            .collect();
        self.mail.note = format!("{address}：连接成功");
        self.page = super::MAIL_PAGE;
        self.dots_target();
    }
    pub fn calendar_demo(&mut self) {
        let mode = std::env::var("DAOZAI_CAL_DEMO").unwrap_or_default();
        let provider = calendar::Provider::Feishu;
        let username = "planner@example.invalid";
        let password = "sample-only";
        self.settings_tab = 8;
        self.open_settings();
        self.settings.calendar_prompt = false;
        let state = &mut self.calendar;
        state.form.provider = provider;
        state.form.username = username.into();
        match mode.as_str() {
            "paste" => {
                let sample = format!("用户名：{username}\n密码：{password}");
                if let Some((name, secret)) = calendar::parse_paste(&sample) {
                    state.form.username = name;
                    state.form.password = secret;
                    state.note = "已识别粘贴的用户名与密码".into();
                }
            }
            "fail" => {
                state.form.password = password.into();
                state.note = calendar::human_error(provider, Some(401));
                state.note_error = true;
            }
            "connected" | "alert" => {
                state.connected = true;
                state.config = Some(calendar::Config {
                    provider,
                    username: username.into(),
                    href: Some("https://calendar.example.invalid/preview/".into()),
                    server: None,
                });
                state.last_sync = calendar::now_label();
                state.note.clear();
                state.note_error = false;
                state.events = if mode == "alert" {
                    self.settings_open = false;
                    vec![invitation("飞书日程：产品评审", "preview-alert", 600)]
                } else {
                    state.form.password = password.into();
                    vec![
                        invitation("产品评审", "preview-product", 3600),
                        invitation("设计周会", "preview-design", 21600),
                    ]
                };
            }
            _ => {}
        }
    }
}
