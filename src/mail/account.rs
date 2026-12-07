use serde_json::{json, Value};
use std::path::PathBuf;

pub const MICROSOFT_UNSUPPORTED: &str =
    "Outlook、Hotmail、Live 和 Microsoft 365 云邮箱要求 OAuth；当前版本暂不支持此授权方式。";
#[derive(Default, Copy, Clone, Eq, PartialEq, Debug)]
#[repr(u8)]
pub enum Provider {
    #[default]
    Qq,
    Mail163,
    Mail126,
    Exmail,
    ICloud,
    Gmail,
    Microsoft,
    Custom,
}
struct Preset {
    id: &'static str,
    server: &'static str,
    labels: [&'static str; 2],
    site: &'static str,
}
const PRESETS: [Preset; 8] = [
    Preset {
        id: "qq",
        server: "imap.qq.com",
        labels: ["QQ 邮箱", "QQ Mail"],
        site: "https://mail.qq.com/",
    },
    Preset {
        id: "163",
        server: "imap.163.com",
        labels: ["163 邮箱", "163 Mail"],
        site: "https://mail.163.com/",
    },
    Preset {
        id: "126",
        server: "imap.126.com",
        labels: ["126 邮箱", "126 Mail"],
        site: "https://mail.126.com/",
    },
    Preset {
        id: "exmail",
        server: "imap.exmail.qq.com",
        labels: ["腾讯企业邮", "Tencent Exmail"],
        site: "https://exmail.qq.com/",
    },
    Preset {
        id: "icloud",
        server: "imap.mail.me.com",
        labels: ["iCloud 邮箱", "iCloud Mail"],
        site: "https://account.apple.com/",
    },
    Preset {
        id: "gmail",
        server: "imap.gmail.com",
        labels: ["Gmail", "Gmail"],
        site: "https://myaccount.google.com/apppasswords",
    },
    Preset {
        id: "microsoft",
        server: "outlook.office365.com",
        labels: [
            "Outlook / Hotmail（暂不支持）",
            "Outlook / Hotmail (Unsupported)",
        ],
        site: "https://outlook.live.com/mail/",
    },
    Preset {
        id: "custom",
        server: "",
        labels: ["自定义 IMAP", "Custom IMAP"],
        site: "",
    },
];
impl Provider {
    pub const ALL: [Self; 8] = [
        Self::Qq,
        Self::Mail163,
        Self::Mail126,
        Self::Exmail,
        Self::ICloud,
        Self::Gmail,
        Self::Microsoft,
        Self::Custom,
    ];
    fn preset(self) -> &'static Preset {
        &PRESETS[self as usize]
    }
    pub fn key(self) -> &'static str {
        self.preset().id
    }
    pub fn host(self) -> &'static str {
        self.preset().server
    }
    pub fn label(self) -> &'static str {
        self.preset().labels[usize::from(crate::locale::is_english())]
    }
    pub fn port(self) -> u16 {
        993
    }
    pub fn parse(id: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|preset| preset.key() == id)
            .unwrap_or_default()
    }
    pub fn needs_id(self) -> bool {
        matches!(self, Self::Mail126 | Self::Mail163)
    }
    pub fn hint(self) -> &'static str {
        match self{
            Self::Microsoft if !crate::locale::is_english()=>MICROSOFT_UNSUPPORTED,
            Self::Microsoft=>"This provider requires OAuth for cloud mailboxes. OAuth sign-in is currently unavailable.",
            Self::Qq=>crate::tr!("在 QQ 邮箱网页版的设置中开启 IMAP 服务。完成身份验证后，复制邮箱生成的授权码，与完整邮箱地址一起填写。","Open QQ Mail settings on the web and enable IMAP. Verify your identity and enter your full address and the generated app password."),
            Self::Mail163|Self::Mail126=>crate::tr!("在网易邮箱网页版打开「设置」，进入 POP3/SMTP/IMAP 服务。启用 IMAP 后按网页提示生成客户端授权码。","In NetEase Mail settings, open POP3/SMTP/IMAP services. Enable IMAP and generate a client authorization code."),
            Self::Exmail=>crate::tr!("在企业邮箱设置中确认组织允许 IMAP，按管理员指定的方式获取客户端专用密码。填写完整企业邮箱地址。","Check with your administrator that your mailbox allows IMAP. Use your full company address and the client password issued for that account."),
            Self::ICloud=>crate::tr!("在 Apple 账户的「登录与安全」中生成 App 专用密码，再填写 iCloud 邮箱地址。生成专用密码需要开启双重认证。","With two-factor authentication enabled, generate an app-specific password in Apple Account under Sign-In and Security, then enter your iCloud address."),
            Self::Gmail=>crate::tr!("在 Google 账号中开启两步验证，打开下方链接创建应用专用密码。输入完整 Gmail 地址和生成的 16 位密码；组织策略可能限制此选项。","Enable 2-Step Verification in your Google Account, then create an app password using the link below. Enter the full Gmail address and the generated 16-character password. Your organization's policy may restrict app passwords."),
            Self::Custom=>crate::tr!("填写邮箱服务商提供的 IMAP over TLS 主机、端口和用户名；默认端口为 993。留空用户名时将使用邮箱地址。","Use the IMAP-over-TLS hostname, port, and username from your provider. Port 993 is the default. Leave the username blank to sign in with your email address."),
        }
    }
    pub fn setup_link(self) -> (&'static str, &'static str) {
        let caption = match self {
            Self::Custom => "",
            Self::Gmail => crate::tr!("打开应用专用密码", "Open App Passwords"),
            Self::ICloud => crate::tr!("打开 Apple 账户", "Open Apple Account"),
            _ => crate::tr!("打开邮箱网页版", "Open webmail"),
        };
        (caption, self.preset().site)
    }
}
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct CustomImap {
    pub host: String,
    pub port: u16,
    pub username: String,
}
impl Default for CustomImap {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: 993,
            username: String::new(),
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Account {
    pub email: String,
    pub provider: Provider,
    pub custom: Option<CustomImap>,
    pub use_windows_proxy: bool,
    pub enabled: bool,
}
pub fn key(account: &Account) -> String {
    account.email.trim().to_ascii_lowercase()
}
fn dns_name(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host.split('.').all(|part| {
            (1..=63).contains(&part.len())
                && part
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && part
                    .as_bytes()
                    .last()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}
impl Account {
    pub(super) fn uses_windows_proxy(&self) -> bool {
        self.use_windows_proxy && self.provider == Provider::Gmail
    }
    pub(crate) fn requires_microsoft_oauth(&self) -> bool {
        let is_ms = |text: &str, choices: &[&str]| {
            choices
                .iter()
                .any(|name| text.trim().eq_ignore_ascii_case(name))
        };
        self.provider == Provider::Microsoft
            || self.email.rsplit_once('@').is_some_and(|(_, domain)| {
                is_ms(
                    domain,
                    &["outlook.com", "hotmail.com", "live.com", "msn.com"],
                )
            })
            || (self.provider == Provider::Custom
                && self.custom.as_ref().is_some_and(|c| {
                    is_ms(
                        &c.host,
                        &[
                            "outlook.office365.com",
                            "imap-mail.outlook.com",
                            "outlook.live.com",
                            "imap.outlook.com",
                        ],
                    )
                }))
    }
    pub fn endpoint(&self) -> Result<(String, u16, String), String> {
        if self.requires_microsoft_oauth() {
            return Err(Provider::Microsoft.hint().into());
        }
        if self.provider != Provider::Custom {
            return Ok((
                self.provider.host().to_owned(),
                self.provider.port(),
                self.email.clone(),
            ));
        }
        let custom = self.custom.as_ref().ok_or_else(|| {
            crate::tr!("请填写 IMAP 服务器。", "Enter the IMAP server.").to_owned()
        })?;
        let host = custom.host.trim().to_ascii_lowercase();
        if !dns_name(&host) {
            return Err(crate::tr!(
                "请输入 IMAP 主机名或 IPv4 地址。",
                "Enter an IMAP hostname or IPv4 address."
            )
            .into());
        }
        if matches!(custom.port, 0 | 143) {
            return Err(crate::tr!(
                "请填写 IMAP over TLS 端口，通常为 993。",
                "Enter an IMAP-over-TLS port, usually 993."
            )
            .into());
        }
        let login = match custom.username.trim() {
            "" => self.email.trim(),
            username => username,
        };
        if login.is_empty() || login.len() > 256 || login.chars().any(char::is_control) {
            return Err(crate::tr!("IMAP 用户名无效。", "Invalid IMAP username.").into());
        }
        Ok((host, custom.port, login.to_owned()))
    }
    pub fn credential_key(&self) -> String {
        if self.provider != Provider::Custom {
            return key(self);
        }
        let identity = match self.endpoint() {
            Ok((host, port, login)) => [key(self), host, port.to_string(), login].join("\0"),
            Err(_) => String::from("invalid-custom-endpoint"),
        };
        let hash = ring::digest::digest(&ring::digest::SHA256, identity.as_bytes());
        use std::fmt::Write;
        let mut label = String::with_capacity(71);
        label.push_str("custom-");
        for b in hash.as_ref() {
            write!(label, "{b:02x}").expect("String formatting");
        }
        label
    }
}
fn path() -> PathBuf {
    crate::model::config_dir().join("mail-accounts.json")
}
pub fn load_accounts() -> Vec<Account> {
    std::fs::read(path())
        .map(|bytes| decode_accounts(&bytes))
        .unwrap_or_default()
}
pub fn decode_accounts(raw: &[u8]) -> Vec<Account> {
    let Ok(Value::Array(records)) = serde_json::from_slice(raw) else {
        return Vec::new();
    };
    records
        .into_iter()
        .filter_map(|row| {
            let email = row["email"].as_str()?.trim();
            if email.is_empty() {
                return None;
            }
            let provider = Provider::parse(row["provider"].as_str().unwrap_or(""));
            let decode = |custom: &Value| {
                Some(CustomImap {
                    host: custom["host"].as_str()?.into(),
                    port: custom["port"].as_u64()?.try_into().ok()?,
                    username: custom["username"].as_str().unwrap_or("").into(),
                })
            };
            Some(Account {
                email: email.to_owned(),
                provider,
                custom: decode(&row["custom"]),
                enabled: row["enabled"].as_bool().unwrap_or(true),
                use_windows_proxy: provider == Provider::Gmail
                    && row["use_windows_proxy"].as_bool() == Some(true),
            })
        })
        .collect()
}
pub fn encode_accounts(accounts: &[Account]) -> Vec<u8> {
    let entries: Vec<_> = accounts
        .iter()
        .map(|item| {
            let mut row = json!({
                "provider": item.provider.key(),
                "email": item.email,
                "custom": item.custom,
                "enabled": item.enabled
            });
            if item.uses_windows_proxy() {
                row["use_windows_proxy"] = Value::Bool(true);
            }
            row
        })
        .collect();
    serde_json::to_vec(&entries).unwrap_or_default()
}
pub fn save_accounts(accounts: &[Account]) {
    let dest = path();
    let encoded = encode_accounts(accounts);
    if !encoded.is_empty() {
        if let Some(parent) = dest.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = crate::model::atomic_write(&dest, &encoded);
    }
}
