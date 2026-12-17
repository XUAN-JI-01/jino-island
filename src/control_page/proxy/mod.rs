//! The card controls the current Windows user's manual proxy. A frontend and a
//! live local listener belonging to its core are both required to offer a switch.
use super::Reading;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

#[cfg(windows)]
mod discovery;
#[cfg(windows)]
mod system;
#[cfg(all(windows, not(test)))]
pub(super) use system::resume;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Client { Verge, FlClash, Party, V2rayN }

impl Client {
    const ALL: [Self; 4] = [Self::Verge, Self::FlClash, Self::Party, Self::V2rayN];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Verge => "Clash Verge",
            Self::FlClash => "FlClash",
            Self::Party => "Clash Party / Mihomo Party",
            Self::V2rayN => "v2rayN",
        }
    }
    fn bit(self) -> u8 { 1 << self as u8 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Endpoint {
    pub(super) address: SocketAddr,
    pid: u32,
    // An upstream default unconfirmed by a local config needs a protocol check
    // on enable. The passive/periodic read never opens a socket.
    inferred: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Switch {
    Ready { endpoint: Endpoint, on: bool },
    Locked(&'static str),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct View {
    pub(super) selected: Option<Client>,
    pub(super) switch: Option<Switch>,
    clients: u8,
}

impl View {
    pub(super) fn available(self) -> impl Iterator<Item=Client> {
        Client::ALL.into_iter().filter(move |c| self.clients & c.bit() != 0)
    }
    pub(super) fn next(self) -> Option<Client> {
        if self.clients.count_ones() < 2 || matches!(self.switch, Some(Switch::Ready { on: true, .. })) { return None; }
        let start = self.selected? as usize;
        (1..Client::ALL.len()).map(|n| Client::ALL[(start + n) % Client::ALL.len()])
            .find(|client| self.clients & client.bit() != 0)
    }

    #[cfg(test)]
    pub(super) fn preview() -> Self {
        let client = Client::Verge;
        let endpoint = Endpoint { address: (Ipv4Addr::LOCALHOST, 7897).into(), pid: 1, inferred: false };
        Self { selected: Some(client), clients: client.bit(), switch: Some(Switch::Ready { endpoint, on: false }) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Settings {
    flags: u32,
    server: String,
}

const MANUAL: u32 = 2; // WinINet PROXY_TYPE_PROXY
const PAC: u32 = 4; // WinINet PROXY_TYPE_AUTO_PROXY_URL

fn loopback(value: &str) -> Option<SocketAddr> {
    let raw = value.trim();
    let address = if let Some((host, port)) = raw.rsplit_once(':') {
        if host.eq_ignore_ascii_case("localhost") {
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port.parse().ok()?)
        } else {
            raw.parse().ok()?
        }
    } else { return None };
    (address.ip().is_loopback() && address.port() != 0).then_some(address)
}

// WinINet accepts both a single server and protocol-specific mappings. Do not
// modify mixed ownership, remote addresses, credentials or partially parsed lists.
fn manual_address(server: &str) -> Option<SocketAddr> {
    let mut found = None;
    for item in server.trim().split([';', ' ']).filter(|s| !s.is_empty()) {
        let address = match item.split_once('=') {
            Some((scheme, host)) if ["http", "https", "ftp", "socks"].iter().any(|s| scheme.eq_ignore_ascii_case(s)) => loopback(host)?,
            Some(_) => return None,
            None => loopback(item)?,
        };
        if found.is_some_and(|other| other != address) { return None }
        found = Some(address);
    }
    found
}

struct Detected {
    client: Client,
    previous: Option<Endpoint>, // verified owner of Windows' current/saved address
    configured: Option<Endpoint>, // verified owner of the configured proxy listener
}

fn choose(clients: &[Detected], preferred: Option<Client>, settings: Result<&Settings, &'static str>) -> View {
    if clients.is_empty() { return View::default() }
    let active = settings.is_ok_and(|s| s.flags & MANUAL != 0);
    let owner = clients.iter().find(|x| x.previous.is_some());
    let preferred = clients.iter().find(|x| Some(x.client) == preferred);
    let selected = (if active { owner } else { None }).or(preferred).or(owner)
        .or_else(|| clients.iter().find(|x| x.configured.is_some())).unwrap_or(&clients[0]);
    let switch = match settings {
        Err(reason) => Switch::Locked(reason),
        Ok(s) if s.flags & PAC != 0 => Switch::Locked("系统正在使用 PAC"),
        Ok(_) if active => match selected.previous {
            Some(endpoint) => Switch::Ready { endpoint, on: true },
            None => Switch::Locked("其他代理正在使用"),
        },
        Ok(s) if !s.server.trim().is_empty() && manual_address(&s.server).is_none() => Switch::Locked("已保留其他代理设置"),
        Ok(_) => match selected.configured.or(selected.previous) {
            Some(endpoint) => Switch::Ready { endpoint, on: false },
            None => Switch::Locked("客户端端口未就绪"),
        },
    };
    View { selected: Some(selected.client), switch: Some(switch), clients: clients.iter().fold(0, |mask, s| mask | s.client.bit()) }
}

#[derive(Clone, Copy)]
pub(super) struct Change {
    pub(super) client: Client,
    pub(super) endpoint: Endpoint,
    pub(super) on: bool,
}

fn accepts(view: View, change: Change) -> bool {
    view.selected == Some(change.client)
        && matches!(view.switch, Some(Switch::Ready { endpoint, on }) if
            endpoint.address == change.endpoint.address && endpoint.pid == change.endpoint.pid && on != change.on)
}

pub(super) fn inspect(preferred: Option<Client>, change: Option<Change>) -> Reading<View> {
    #[cfg(windows)]
    { system::inspect(preferred, change) }
    #[cfg(not(windows))]
    { let _ = (preferred, change); Reading::new(View::default()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint(port: u16, pid: u32) -> Endpoint {
        Endpoint { pid, address: (Ipv4Addr::LOCALHOST, port).into(), inferred: false }
    }

    #[test]
    fn proxy_mappings_must_have_one_local_owner() {
        let local = Some(endpoint(8091, 10).address);
        assert_eq!(manual_address("http=127.0.0.1:8091;https=localhost:8091"), local);
        assert_eq!(manual_address("localhost:8091"), local);
        assert_eq!(manual_address("[::1]:8091"), Some("[::1]:8091".parse().unwrap()));
        for invalid in ["", "http=localhost:8091;https=elsewhere:8091", "http://user:pw@host:80", "0.0.0.0:1",
                        "127.0.0.1:0", "socks=localhost:8090;http=localhost:8091", "other=localhost:8091"] {
            assert_eq!(manual_address(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn proxy_selects_real_owner_and_rechecks_it_on_write() {
        let a = endpoint(9911, 81);
        let b = endpoint(9902, 92);
        let apps = [Detected { client: Client::Verge, previous: None, configured: Some(a) },
                    Detected { client: Client::FlClash, previous: Some(b), configured: Some(b) }];
        let mut cfg = Settings { flags: MANUAL | 1, server: b.address.to_string() };
        let on = choose(&apps, Some(Client::Verge), Ok(&cfg));
        assert_eq!(on.selected, Some(Client::FlClash));
        assert_eq!(on.next(), None);
        assert!(accepts(on, Change { client: Client::FlClash, endpoint: b, on: false }));
        assert!(!accepts(on, Change { client: Client::FlClash, endpoint: endpoint(9902, 93), on: false }));
        assert!(!accepts(on, Change { client: Client::Verge, endpoint: a, on: false }));
        cfg.flags = 1 | 8;
        let off = choose(&apps, Some(Client::Verge), Ok(&cfg));
        assert_eq!(off.next(), Some(Client::FlClash));
        assert!(accepts(off, Change { client: Client::Verge, endpoint: a, on: true }));
        assert_eq!(choose(&apps, None, Ok(&cfg)).selected, Some(Client::FlClash));
    }

    #[test]
    fn proxy_blocks_pac_foreign_and_unknown_endpoints() {
        let apps = [Detected { client: Client::Party, previous: None, configured: None }];
        for (flags, addr) in [(1|PAC, ""), (MANUAL, "127.0.0.1:8011"), (1, "corp:3128"), (1, "")] {
            let s = Settings { flags, server: addr.into() };
            assert!(matches!(choose(&apps, None, Ok(&s)).switch, Some(Switch::Locked(_))));
        }
        assert_eq!(choose(&[], None, Err("不可用")), View::default());
    }
}
