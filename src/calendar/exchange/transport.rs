use super::{decode, encode, invalid, node, Config, Failure, Node, AIR, FOLDER, PROVISION};
use std::io::Read;
pub(super) fn endpoint(cfg: &Config) -> Result<url::Url, Failure> {
    let mut target = url::Url::parse(&cfg.base()).map_err(|_| invalid())?;
    let local = match target.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    };
    if !matches!(target.scheme(), "https") && !(target.scheme() == "http" && local)
        || target.host().is_none()
        || target.password().is_some()
        || !target.username().is_empty()
    {
        return Err(Failure::text("日历服务器地址不安全"));
    }
    if !target
        .path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case("Microsoft-Server-ActiveSync"))
    {
        target.set_path("/Microsoft-Server-ActiveSync");
    }
    target.set_fragment(None);
    target.set_query(None);
    Ok(target)
}
pub(super) fn command(
    agent: &ureq::Agent,
    cfg: &Config,
    password: &str,
    name: &str,
    body: &Node,
    policy: Option<&str>,
) -> Result<Node, Failure> {
    // Restrict outbound commands to this calendar reader's three protocol operations.
    if !matches!(name, "FolderSync" | "Sync" | "Provision") {
        return Err(invalid());
    }
    let mut url = endpoint(cfg)?;
    url.query_pairs_mut()
        .append_pair("Cmd", name)
        .append_pair("User", &cfg.username)
        .append_pair("DeviceId", "DaozaiCalendar01")
        .append_pair("DeviceType", "Daozai");
    let auth = super::super::basic_auth(&cfg.username, password);
    let mut request = agent
        .post(url.as_str())
        .set("MS-ASProtocolVersion", "14.0")
        .set("Content-Type", "application/vnd.ms-sync.wbxml")
        .set("Authorization", &auth);
    if let Some(token) = policy {
        request = request.set("X-MS-PolicyKey", token);
    }
    let response = request.send_bytes(&encode(body)).map_err(|e| match e {
        ureq::Error::Status(status, _) => Failure::status(cfg.provider, status),
        other => Failure::transport(&other),
    })?;
    if response.status() != 200 {
        return Err(Failure::status(cfg.provider, response.status()));
    }
    const BUDGET: u64 = 16 * 1024 * 1024;
    let mut data = Vec::new();
    response
        .into_reader()
        .take(BUDGET + 1)
        .read_to_end(&mut data)
        .map_err(|e| Failure::transport(&e))?;
    if data.len() as u64 > BUDGET {
        return Err(Failure::text(format!(
            "{}单次返回的日程过多，无法完整同步",
            cfg.provider.label()
        )));
    }
    decode(&data)
}
fn needs_policy(code: &str) -> bool {
    matches!(code, "142" | "143" | "144")
}
fn policy_error(provider: &str) -> Failure {
    Failure::text(format!(
        "{provider}要求设备满足安全策略，Jino的小岛不执行设备管控。请联系管理员确认日历访问权限"
    ))
}
pub(super) fn check_status(n: &Node, page: u8, tag: u8, label: &str) -> Result<(), Failure> {
    let value = n.required(page, tag)?;
    if value == "1" {
        Ok(())
    } else if needs_policy(value) {
        Err(policy_error(label))
    } else {
        Err(Failure::text(format!(
            "{label}同步失败（Exchange {value}），请检查日历授权后重试"
        )))
    }
}
#[derive(Default)]
enum Policy {
    #[default]
    Unknown,
    Pending,
    Granted(String),
}
pub(super) struct Session<'a> {
    agent: ureq::Agent,
    config: &'a Config,
    secret: &'a str,
    policy: Policy,
}
impl<'a> Session<'a> {
    pub(super) fn new(config: &'a Config, secret: &'a str) -> Result<Self, Failure> {
        Ok(Self {
            agent: super::super::agent()?,
            config,
            secret,
            policy: Policy::Unknown,
        })
    }
    fn request(&self, name: &str, data: &Node, key: Option<&str>) -> Result<Node, Failure> {
        command(&self.agent, self.config, self.secret, name, data, key)
    }
    pub(super) fn query(&mut self, name: &str, data: &Node) -> Result<Node, Failure> {
        let key = match &self.policy {
            Policy::Granted(s) => Some(s.as_str()),
            _ => None,
        };
        let result = self.request(name, data, key);
        if !matches!(self.policy, Policy::Unknown) {
            return result;
        }
        let required = match &result {
            Err(e) => e.status == Some(449),
            Ok(n) => match n.page {
                AIR => needs_policy(n.text(AIR, 14)),
                FOLDER => needs_policy(n.text(FOLDER, 12)),
                _ => false,
            },
        };
        if !required {
            return result;
        }
        self.policy = Policy::Pending;
        let token = self.provision(None)?;
        let final_token = self.provision(Some(&token))?;
        self.policy = Policy::Granted(final_token.clone());
        self.request(name, data, Some(&final_token))
    }
    fn provision(&self, key: Option<&str>) -> Result<String, Failure> {
        let mut fields = vec![node(PROVISION, 8, "MS-EAS-Provisioning-WBXML", vec![])];
        if let Some(key) = key {
            fields.push(node(PROVISION, 9, key, vec![]));
            fields.push(node(PROVISION, 11, "2", vec![]));
        }
        let pack = |tag, children| node(PROVISION, tag, "", children);
        let document = pack(5, vec![pack(6, vec![pack(7, fields)])]);
        let reply = self.request("Provision", &document, key)?;
        let rejected = || policy_error(self.config.provider.label());
        if (reply.page, reply.tag) != (PROVISION, 5)
            || reply.child(PROVISION, 12).is_some()
            || reply.text(PROVISION, 11) != "1"
        {
            return Err(rejected());
        }
        let policy = reply
            .child(PROVISION, 6)
            .and_then(|p| p.child(PROVISION, 7))
            .ok_or_else(rejected)?;
        if policy.text(PROVISION, 11) != "1" {
            return Err(rejected());
        }
        let value = policy.required(PROVISION, 9).map_err(|_| rejected())?;
        if value.len() > 256 || value.bytes().any(|b| !b.is_ascii_graphic()) {
            return Err(invalid());
        }
        Ok(value.into())
    }
}
