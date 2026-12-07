//! Provider-specific setup and migration of the single-account and multi-account calendar formats.
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(u8)]
pub enum Provider {
    #[default]
    Feishu,
    DingTalk,
    WeCom,
    ICloud,
    Custom,
    Exchange,
}
struct Product {
    key: &'static str,
    names: [&'static str; 2],
    endpoint: &'static str,
}
const PRODUCTS: [Product; 6] = [
    Product {
        key: "feishu",
        names: ["飞书", "Feishu"],
        endpoint: "https://caldav.feishu.cn/calendars/",
    },
    Product {
        key: "dingtalk",
        names: ["钉钉", "DingTalk"],
        endpoint: "https://calendar.dingtalk.com",
    },
    Product {
        key: "wecom",
        names: ["企业微信", "WeCom"],
        endpoint: "https://wecom.work",
    },
    Product {
        key: "icloud",
        names: ["iCloud", "iCloud"],
        endpoint: "https://caldav.icloud.com/",
    },
    Product {
        key: "custom",
        names: ["CalDAV", "CalDAV"],
        endpoint: "",
    },
    Product {
        key: "exchange",
        names: ["Exchange", "Exchange"],
        endpoint: "",
    },
];
impl Provider {
    pub const ALL: [Self; 6] = [
        Self::Feishu,
        Self::DingTalk,
        Self::WeCom,
        Self::ICloud,
        Self::Custom,
        Self::Exchange,
    ];
    fn metadata(self) -> &'static Product {
        &PRODUCTS[self as usize]
    }
    pub fn key(self) -> &'static str {
        self.metadata().key
    }
    pub fn server(self) -> &'static str {
        self.metadata().endpoint
    }
    pub fn label(self) -> &'static str {
        self.metadata().names[usize::from(crate::locale::is_english())]
    }
    pub(crate) fn chinese_label(self) -> &'static str {
        self.metadata().names[0]
    }
    pub fn parse(id: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|p| p.key() == id)
            .unwrap_or_default()
    }
    pub fn exchange(self) -> bool {
        matches!(self, Self::Exchange | Self::WeCom)
    }
    pub fn custom_server(self) -> bool {
        self.server().is_empty()
    }
    pub fn all_calendars(self) -> bool {
        matches!(self, Self::Custom | Self::ICloud)
    }
    pub fn server_hint(self) -> &'static str {
        if self.exchange() {
            "mail.example.com"
        } else {
            "https://example.com/remote.php/dav"
        }
    }
    pub fn guide(self) -> [&'static str; 3] {
        let credentials = crate::tr!(
            "生成同步凭据，将用户名和专用密码填入此页。",
            "Generate synchronization credentials and enter the username and app password here."
        );
        match self{
            Self::Feishu=>[crate::tr!("在飞书桌面端打开个人设置。","Open your profile settings in the Feishu desktop app."),crate::tr!("进入日历的 CalDAV 同步配置，选择其他设备。","In Calendar, open CalDAV synchronization and choose Other devices."),credentials],
            Self::DingTalk=>[crate::tr!("在钉钉中打开日历和日历设置。","Open your calendar settings in DingTalk."),crate::tr!("从「同步至其他日历」进入 CalDAV。","Choose CalDAV under Sync to other calendars."),credentials],
            Self::WeCom=>[crate::tr!("在企业微信手机端进入工作台的日程。","Open Schedule in the WeCom mobile Workbench."),crate::tr!("从日程设置中选择同步至其他日历，再选择 Exchange。","In Schedule settings, choose Sync to other calendars, then Exchange."),credentials],
            Self::ICloud=>[crate::tr!("登录 account.apple.com。","Sign in at account.apple.com."),crate::tr!("在「登录与安全」下生成 App 专用密码。","Generate an app-specific password under Sign-In and Security."),crate::tr!("用 Apple 账户邮箱和专用密码连接日历。","Connect with your Apple Account email and the app-specific password.")],
            Self::Custom=>[crate::tr!("填写服务商提供的 CalDAV 地址。","Enter the CalDAV URL supplied by your provider."),crate::tr!("填写同步用户名和专用密码。","Enter your synchronization username and app password."),crate::tr!("连接后会发现可读取的日历集合。","After connection, available calendar collections are discovered automatically.")],
            Self::Exchange=>[crate::tr!("向管理员确认 Exchange ActiveSync 服务器地址。","Ask your administrator for the Exchange ActiveSync address."),crate::tr!("输入指定的邮箱地址或域账号和密码。","Enter your email or domain account and password."),crate::tr!("仅支持允许密码认证的服务器；微软云邮箱需要 OAuth。","Use a server that supports password authentication. Microsoft cloud accounts require OAuth.")]
        }
    }
}
#[derive(Clone, Eq, PartialEq, Debug)]
pub struct Config {
    pub username: String,
    pub server: Option<String>,
    pub href: Option<String>,
    pub provider: Provider,
}
impl Config {
    pub fn base(&self) -> String {
        self.server
            .as_deref()
            .unwrap_or_else(|| self.provider.server())
            .to_owned()
    }
    fn from_record(row: &Value) -> Option<Self> {
        let username = row.get("username")?.as_str()?.trim();
        if username.is_empty() {
            return None;
        }
        let field = |k: &str| row.get(k).and_then(Value::as_str);
        Some(Self {
            username: username.into(),
            provider: Provider::parse(field("provider").unwrap_or("")),
            href: field("href").map(str::to_owned),
            server: field("server").map(str::to_owned),
        })
    }
    fn record(&self) -> Value {
        json!({"provider":self.provider.key(),"username":self.username,"server":self.server,"href":self.href})
    }
    pub(super) fn credential_id(&self) -> String {
        format!(
            "{}:{}",
            self.provider.key(),
            self.username.trim().to_ascii_lowercase()
        )
    }
}
pub fn normalize_server(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let target = match raw.split_once("://") {
        Some((tag, addr))
            if ["webcal", "caldav", "caldavs"]
                .iter()
                .any(|p| tag.eq_ignore_ascii_case(p)) =>
        {
            format!("https://{addr}")
        }
        Some(_) => raw.to_owned(),
        None => format!("https://{raw}"),
    };
    let url = url::Url::parse(&target).ok()?;
    if !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let loopback = match url.host()? {
        url::Host::Ipv4(ip) => ip.is_loopback(),
        url::Host::Ipv6(ip) => ip.is_loopback(),
        url::Host::Domain(d) => d.eq_ignore_ascii_case("localhost"),
    };
    (url.scheme() == "https" || (url.scheme() == "http" && loopback)).then(|| url.to_string())
}
fn path() -> PathBuf {
    crate::model::config_dir().join("calendar.json")
}
#[derive(Default)]
struct Registry {
    accounts: Vec<Config>,
    active: Provider,
}
impl Registry {
    fn decode(src: &[u8]) -> Option<Self> {
        let root: Value = serde_json::from_slice(src).ok()?;
        let id = root
            .get("active")
            .or_else(|| root.get("provider"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let accounts = match root["accounts"].as_array() {
            Some(list) => list.iter().filter_map(Config::from_record).collect(),
            None => Config::from_record(&root).into_iter().collect(),
        };
        Some(Self {
            active: Provider::parse(id),
            accounts,
        })
    }
    fn read() -> Self {
        std::fs::read(path())
            .ok()
            .and_then(|data| Self::decode(&data))
            .unwrap_or_default()
    }
    fn persist(&self) -> Result<(), String> {
        let address = path();
        let rows: Vec<_> = self.accounts.iter().map(Config::record).collect();
        let bytes = serde_json::to_vec(&json!({"accounts":rows,"active":self.active.key()}))
            .map_err(|e| e.to_string())?;
        if let Some(dir) = address.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        crate::model::atomic_write(&address, &bytes).map_err(
            |e| crate::tr!("无法保存日历设置：{e}","Could not save the calendar settings: {e}";),
        )
    }
    fn put(&mut self, cfg: &Config) {
        self.active = cfg.provider;
        if let Some(row) = self
            .accounts
            .iter_mut()
            .find(|r| r.provider == cfg.provider)
        {
            row.clone_from(cfg);
        } else {
            self.accounts.push(cfg.clone());
        }
    }
    fn current(&self) -> Option<Config> {
        self.accounts
            .iter()
            .find(|r| r.provider == self.active)
            .cloned()
    }
}
static MUTATE: Mutex<()> = Mutex::new(());
fn guard() -> MutexGuard<'static, ()> {
    MUTATE.lock().unwrap_or_else(|e| e.into_inner())
}
pub fn load_config() -> Option<Config> {
    Registry::read().current()
}
pub fn load_configs() -> Vec<Config> {
    Registry::read().accounts
}
pub(crate) fn load_profiles() -> (Provider, Vec<Config>) {
    let profiles = Registry::read();
    (profiles.active, profiles.accounts)
}
pub fn selected_provider() -> Provider {
    Registry::read().active
}
pub fn decode_config(raw: &[u8]) -> Option<Config> {
    Registry::decode(raw)?.current()
}
pub fn encode_config(cfg: &Config) -> Vec<u8> {
    serde_json::to_vec(&cfg.record()).unwrap_or_default()
}
pub fn save_config(cfg: &Config) -> Result<(), String> {
    let _guard = guard();
    let mut registry = Registry::read();
    registry.put(cfg);
    registry.persist()
}
pub fn select_provider(provider: Provider) -> Result<(), String> {
    let _guard = guard();
    let mut registry = Registry::read();
    registry.active = provider;
    registry.persist()
}
pub fn save_connection(
    cfg: &Config,
    password: &str,
    fallback: Option<&Config>,
) -> Result<(), String> {
    let _guard = guard();
    let mut registry = Registry::read();
    let previous = registry
        .accounts
        .iter()
        .find(|r| r.provider == cfg.provider)
        .or(fallback.filter(|r| r.provider == cfg.provider))
        .cloned();
    let rollback = super::secrets::load(cfg).ok();
    super::secrets::save(cfg, password)?;
    registry.put(cfg);
    if let Err(write_error) = registry.persist() {
        if let Some(original) = rollback {
            super::secrets::save(cfg, &original)
                .map_err(|restore| format!("{write_error} ({restore})"))?;
        } else {
            super::secrets::delete(cfg);
        }
        return Err(write_error);
    }
    if let Some(previous) = previous.filter(|p| p.credential_id() != cfg.credential_id()) {
        super::secrets::delete(&previous);
    }
    Ok(())
}
pub fn forget_config() -> Result<(), String> {
    let _guard = guard();
    let mut registry = Registry::read();
    let Some(active) = registry.current() else {
        return Ok(());
    };
    registry.accounts.retain(|r| r.provider != active.provider);
    registry.persist()
}
pub fn parse_paste(input: &str) -> Option<(String, String)> {
    use std::sync::OnceLock;
    static FIELDS: OnceLock<regex::Regex> = OnceLock::new();
    let expr=FIELDS.get_or_init(||regex::Regex::new(r"(?i)(?:^|[\s,，;；])(?P<key>服务器地址|服务器|地址|server|url|用户名|帐号|账号|邮箱|账户|user\s*name|account|email|login|密码|口令|pass\s*word|pwd|pass)(?:\s*[:：=＝]\s*|\s+)").unwrap());
    let mut cols = expr.captures_iter(input).peekable();
    let mut login = None;
    let mut secret = None;
    while let Some(field) = cols.next() {
        let label = field.name("key")?.as_str().to_ascii_lowercase();
        let current = field.get(0)?;
        let next = cols
            .peek()
            .and_then(|m| m.get(0))
            .map_or(input.len(), |m| m.start());
        let val = input[current.end()..next]
            .trim()
            .trim_matches([',', '，', ';', '；'])
            .trim();
        if val.is_empty() || val.chars().count() > 200 {
            continue;
        }
        if matches!(
            label.as_str(),
            "服务器地址" | "服务器" | "地址" | "server" | "url"
        ) {
            continue;
        }
        let dst = if label.starts_with("pass") || matches!(label.as_str(), "密码" | "口令" | "pwd")
        {
            &mut secret
        } else {
            &mut login
        };
        if dst.is_none() {
            *dst = Some(val.to_owned());
        }
    }
    Some((login?, secret?))
}
