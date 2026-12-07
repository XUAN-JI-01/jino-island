//! Account configuration, read-only inbox watches, and the data shared with the mail reader.
mod account;
#[cfg(windows)]
#[path = "mail_fetch.rs"]
pub(crate) mod fetch;
mod invitation;
#[cfg(windows)]
#[path = "mail_proxy.rs"]
mod mail_proxy;
mod message;
#[cfg(windows)]
pub(crate) mod net;
pub mod secrets;
#[cfg(windows)]
mod service;

pub use account::{
    decode_accounts, encode_accounts, key, load_accounts, save_accounts, Account, CustomImap,
    Provider, MICROSOFT_UNSUPPORTED,
};
pub use invitation::{meeting_of, meetings_of, Meeting};
pub use message::{
    body_of, code_of, links_of, parse_message, summary_of, web_url, Item, Link, Parsed,
};
#[cfg(windows)]
pub use service::Service;

// Stable Credential Manager namespace: existing saved passwords remain accessible across upgrades.
pub const SERVICE: &str = "JinoIsland.Mail";
#[derive(Clone, Eq, PartialEq, Debug)]
pub enum Event {
    Mail {
        new: bool,
        item: Item,
    },
    Test {
        ok: bool,
        note: String,
        account: String,
    },
    Managed(crate::mail_manage::Completed),
    Status {
        status: Status,
        account: String,
    },
}
#[derive(Clone, Eq, PartialEq, Debug)]
pub enum Status {
    Connecting,
    Ready,
    Idle,
    Failed(String),
    Auth(String),
}
impl Status {
    pub fn ok(&self) -> bool {
        matches!(self, Self::Ready)
    }
    pub fn label(&self) -> String {
        match self {
            Self::Ready => crate::tr!("已连接", "Connected").to_owned(),
            Self::Idle => crate::tr!("未连接", "Disconnected").to_owned(),
            Self::Connecting => crate::tr!("连接中…", "Connecting…").to_owned(),
            Self::Auth(reason) => {
                crate::tr!("需要授权码：{reason}","App password required: {reason}";)
            }
            Self::Failed(reason) => crate::tr!("连接失败：{reason}","Connection failed: {reason}";),
        }
    }
}
#[cfg(not(windows))]
pub struct Service;
#[cfg(not(windows))]
impl Service {
    pub fn start() -> Self {
        Self
    }
    pub fn sync(&self, _: &[Account], _: u32) {}
    pub fn try_recv(&self) -> Option<Event> {
        None
    }
    pub fn test(&self, _: Account, _: String) {}
    pub fn manage(&self, _: crate::mail_manage::Request) {}
}
#[cfg(test)]
mod custom_endpoint_tests;
#[cfg(all(test, windows))]
#[path = "mail_proxy_routing_tests.rs"]
mod proxy_routing_tests;
#[cfg(test)]
mod tests;
