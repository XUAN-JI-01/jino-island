use super::{Client, Detected, Endpoint};
use crate::smtc::{music_log::file_version, player_process::image_path};
use serde::Deserialize;
use std::{
    fs::File,
    io::{BufRead, BufReader, Read},
    mem::{offset_of, size_of},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::{Path, PathBuf},
};
use windows::Win32::{
    Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER},
    NetworkManagement::IpHelper::{GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID,
        MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER},
    Networking::WinSock::{AF_INET, AF_INET6},
    System::{
        Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS},
        RemoteDesktop::ProcessIdToSessionId,
    },
};

fn frontend(name: &str) -> Option<Client> {
    match name {
        "clash-verge.exe" | "clash verge.exe" => Some(Client::Verge),
        "flclash.exe" => Some(Client::FlClash),
        "mihomo party.exe" | "mihomo-party.exe" | "clash party.exe" | "clash-party.exe" => Some(Client::Party),
        "v2rayn.exe" | "v2rayn.desktop.exe" => Some(Client::V2rayN),
        _ => None,
    }
}

fn is_core(client: Client, name: &str) -> bool {
    match client {
        Client::Verge => matches!(name, "clash.exe" | "clash-meta.exe" | "clash-premium.exe" | "mihomo.exe"
            | "verge-mihomo.exe" | "verge-mihomo-alpha.exe")
            || name.strip_prefix("verge-mihomo-").is_some_and(|suffix| suffix.strip_suffix(".exe").is_some_and(|s|
                !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'))),
        Client::FlClash => name == "flclashcore.exe",
        Client::Party => matches!(name, "mihomo.exe" | "mihomo-alpha.exe" | "mihomo-smart.exe"
            | "mihomo-smart-alpha.exe" | "mihomo-party-core.exe"),
        Client::V2rayN => matches!(name, "xray.exe" | "v2ray.exe" | "sing-box.exe" | "mihomo.exe"),
    }
}

struct Process { pid: u32, parent: u32, name: String, path: PathBuf }
pub(super) struct App { client: Client, roots: Vec<Process>, cores: Vec<u32> }

fn session(pid: u32) -> Option<u32> {
    let mut result = 0;
    unsafe { ProcessIdToSessionId(pid, &mut result) }.ok().map(|_| result)
}

fn under_installation(path: &Path, root: &Path) -> bool {
    let Some(dir) = root.parent() else { return false };
    // The volume root is never a meaningful installation boundary.
    dir.parent().is_some() && path.starts_with(dir)
}

pub(super) fn applications() -> Vec<App> {
    let Some(ours) = session(std::process::id()) else { return vec![] };
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else { return vec![] };
    let mut frontends = Vec::new();
    let mut cores = Vec::new();
    let mut row = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut more = unsafe { Process32FirstW(snapshot, &mut row) }.is_ok();
    while more {
        let end = row.szExeFile.iter().position(|c| *c == 0).unwrap_or(row.szExeFile.len());
        let name = String::from_utf16_lossy(&row.szExeFile[..end]).to_ascii_lowercase();
        let client = frontend(&name);
        if client.is_some() || Client::ALL.into_iter().any(|c| is_core(c, &name)) {
            if let Some(path) = image_path(row.th32ProcessID) {
                let path = PathBuf::from(path);
                let matches = path.file_name().and_then(|s| s.to_str()).is_some_and(|s| s.eq_ignore_ascii_case(&name));
                let process = Process { pid: row.th32ProcessID, parent: row.th32ParentProcessID, name, path };
                if matches {
                    if let Some(client) = client {
                        if session(process.pid) == Some(ours) { frontends.push((client, process)); }
                    } else if session(process.pid).is_some_and(|sid| sid == ours || sid == 0) {
                        cores.push(process);
                    }
                }
            }
        }
        more = unsafe { Process32NextW(snapshot, &mut row) }.is_ok();
    }
    let _ = unsafe { CloseHandle(snapshot) };
    let mut apps = Vec::new();
    for client in Client::ALL {
        let mut roots = Vec::new();
        let mut i = 0;
        while i < frontends.len() {
            if frontends[i].0 == client { roots.push(frontends.swap_remove(i).1) } else { i += 1 }
        }
        if roots.is_empty() { continue; }
        let pids = cores.iter().filter(|core| is_core(client, &core.name)
            && roots.iter().any(|gui| core.parent == gui.pid || under_installation(&core.path, &gui.path)))
            .map(|p| p.pid).collect();
        apps.push(App { client, roots, cores: pids });
    }
    apps
}

#[derive(Clone, Copy)]
struct Listener { address: SocketAddr, pid: u32 }

fn listeners(v6: bool) -> Option<Vec<Listener>> {
    let family = if v6 { AF_INET6 } else { AF_INET };
    let mut needed = 0;
    let mut buffer: Vec<u32> = Vec::new();
    for _ in 0..3 {
        let memory = (!buffer.is_empty()).then(|| buffer.as_mut_ptr().cast());
        let status = unsafe { GetExtendedTcpTable(memory, &mut needed, false, family.0.into(), TCP_TABLE_OWNER_PID_LISTENER, 0) };
        if status == ERROR_INSUFFICIENT_BUFFER.0 && (4..=4*1024*1024).contains(&needed) {
            buffer.resize((needed as usize).div_ceil(4), 0);
            continue;
        }
        if status != 0 || buffer.is_empty() { return None }
        let (offset, stride) = if v6 { (offset_of!(MIB_TCP6TABLE_OWNER_PID, table), size_of::<MIB_TCP6ROW_OWNER_PID>()) }
            else { (offset_of!(MIB_TCPTABLE_OWNER_PID, table), size_of::<MIB_TCPROW_OWNER_PID>()) };
        let count = buffer[0] as usize;
        let limit = (needed as usize).min(buffer.len()*4);
        if limit < offset || count > (limit-offset)/stride { return None }
        let mut result = Vec::new();
        for i in 0..count {
            // Bounds above cover every full row even if the OS resized its table.
            let src = unsafe { buffer.as_ptr().cast::<u8>().add(offset + stride*i) };
            let (ip, port, pid) = if v6 {
                let row = unsafe { src.cast::<MIB_TCP6ROW_OWNER_PID>().read_unaligned() };
                (IpAddr::from(Ipv6Addr::from(row.ucLocalAddr)), row.dwLocalPort, row.dwOwningPid)
            } else {
                let row = unsafe { src.cast::<MIB_TCPROW_OWNER_PID>().read_unaligned() };
                (IpAddr::from(Ipv4Addr::from(row.dwLocalAddr.to_ne_bytes())), row.dwLocalPort, row.dwOwningPid)
            };
            if ip.is_loopback() || ip.is_unspecified() {
                result.push(Listener { address: SocketAddr::new(ip, u16::from_be(port as u16)), pid });
            }
        }
        return Some(result);
    }
    None
}

// Bindings to the same endpoint can coexist. A wildcard and an explicit binding
// of different owners are ambiguous, so never ascribe that address to a client.
fn owner(table: &[Listener], address: SocketAddr) -> Option<u32> {
    let mut pid = None;
    for listener in table.iter().filter(|l| l.address.port() == address.port()
        && l.address.is_ipv4() == address.is_ipv4() && (l.address.ip() == address.ip() || l.address.ip().is_unspecified())) {
        if pid.is_some_and(|seen| seen != listener.pid) { return None; }
        pid = Some(listener.pid);
    }
    pid
}

pub(super) fn in_use(address: SocketAddr) -> Option<bool> {
    // During cleanup ambiguity must preserve the user's current route.
    Some(listeners(address.is_ipv6())?.iter().any(|l| l.address.port() == address.port()
        && (l.address.ip() == address.ip() || l.address.ip().is_unspecified())))
}

fn numeric_field(reader: impl BufRead, key: &str) -> Option<u16> {
    for line in reader.lines().map_while(Result::ok) {
        let (name, value) = match line.split_once(':') { Some(pair) => pair, None => continue };
        if name.trim_end() != key { continue }
        let scalar = value.split('#').next()?.trim().trim_matches(['\'', '"']);
        return scalar.parse::<u16>().ok().filter(|n| *n != 0);
    }
    None
}

#[derive(Deserialize)]
struct V2Settings {
    #[serde(rename = "Inbound", alias = "inbound")]
    inbound: Vec<V2Inbound>,
}
#[derive(Deserialize)]
struct V2Inbound {
    #[serde(rename = "Protocol", alias = "protocol")]
    protocol: String,
    #[serde(rename = "LocalPort", alias = "localPort")]
    port: u16,
}

fn configured_port(app: &App) -> Option<(u16, bool)> {
    let gui = &app.roots[0].path;
    let exe_dir = gui.parent()?;
    let roaming = std::env::var_os("APPDATA").map(PathBuf::from);
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let mut bases = Vec::new();
    let (files, default): (&[(&str, &str)], _) = match app.client {
        Client::Verge => {
            bases.push(exe_dir.join(".config"));
            if let Some(dir) = &roaming {
                for name in ["io.github.clash-verge-rev.clash-verge-rev", "io.github.zzzgydi.clash-verge"] { bases.push(dir.join(name)); }
            }
            (&[("verge.yaml", "verge_mixed_port"), ("config.yaml", "mixed-port")], 7897)
        }
        Client::FlClash => {
            if let Some(dir) = &roaming { bases.push(dir.join("com.follow").join("clash")); }
            (&[("config.yaml", "mixed-port")], 7890)
        }
        Client::Party => {
            if exe_dir.join("PORTABLE").is_file() {
                bases.push(exe_dir.join("data"));
            } else if let Some(dir) = &roaming {
                for name in ["mihomo-party", "clash-party", "Clash Party", "Mihomo Party"] { bases.push(dir.join(name)); }
            }
            (&[("mihomo.yaml", "mixed-port")], 7890)
        }
        Client::V2rayN => {
            // Version 7 uses a mixed listener. Older versions separated SOCKS
            // and HTTP; only reuse their already configured Windows endpoint.
            let major = file_version(gui.to_str()?).split(|c: char| !c.is_ascii_digit())
                .find(|part| !part.is_empty())?.parse::<u16>().ok()?;
            if major < 7 { return None; }
            bases.push(exe_dir.into());
            if let Some(dir) = local { bases.push(dir.join("v2rayN")); }
            for base in bases {
                let Ok(file) = File::open(base.join("guiConfigs").join("guiNConfig.json")) else { continue };
                if let Ok(cfg) = serde_json::from_reader::<_, V2Settings>(BufReader::new(file.take(1024 * 1024))) {
                    if let Some(inbound) = cfg.inbound.iter().find(|i| i.protocol.eq_ignore_ascii_case("socks") && i.port != 0) {
                        return Some((inbound.port, false));
                    }
                }
            }
            return Some((10808, true));
        }
    };
    for base in bases {
        for (file, key) in files {
            if let Ok(file) = File::open(base.join(file)) {
                if let Some(port) = numeric_field(BufReader::new(file.take(128 * 1024)), key) {
                    return Some((port, false));
                }
            }
        }
    }
    Some((default, true))
}

pub(super) fn discover(apps: &[App], saved: Option<SocketAddr>) -> Vec<Detected> {
    let mut table = listeners(false).unwrap_or_default();
    table.extend(listeners(true).unwrap_or_default());
    let belongs = |app: &App, address: SocketAddr, inferred| {
        let pid = owner(&table, address)?;
        let found = |a: &App| a.cores.contains(&pid) || a.roots.iter().any(|r| r.pid == pid && a.client == Client::FlClash);
        (found(app) && apps.iter().filter(|a| found(a)).count() == 1).then_some(Endpoint { address, pid, inferred })
    };
    apps.iter().map(|app| {
        let previous = saved.and_then(|a| belongs(app, a, false));
        let configured = configured_port(app).and_then(|(port, inferred)| {
            [IpAddr::V4(Ipv4Addr::LOCALHOST), IpAddr::V6(Ipv6Addr::LOCALHOST)].into_iter()
                .find_map(|ip| belongs(app, SocketAddr::new(ip, port), inferred))
        });
        Detected { client: app.client, previous, configured }
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_process_catalog_accepts_frontends_and_only_their_cores() {
        for (name, client, core) in [("flclash.exe", Client::FlClash, "flclashcore.exe"),
            ("clash-verge.exe", Client::Verge, "verge-mihomo.exe"), ("mihomo party.exe", Client::Party, "mihomo.exe"),
            ("clash party.exe", Client::Party, "mihomo-smart.exe"), ("v2rayn.exe", Client::V2rayN, "xray.exe")] {
            assert_eq!(frontend(name), Some(client));
            assert!(is_core(client, core));
            assert!(!is_core(client, "some-proxy.exe"));
        }
        assert_eq!(frontend("mihomo.exe"), None);
        assert!(!is_core(Client::Verge, "flclashcore.exe"));
        assert!(!under_installation(Path::new(r"C:\Other\core.exe"), Path::new(r"C:\Apps\FlClash\FlClash.exe")));
    }

    #[test]
    fn proxy_listener_authority_handles_ipv6_wildcards_and_ambiguous_families() {
        let addr: SocketAddr = "[::1]:9911".parse().unwrap();
        let mut table = vec![Listener { address: "[::]:9911".parse().unwrap(), pid: 8 },
            Listener { address: "0.0.0.0:9911".parse().unwrap(), pid: 9 }];
        assert_eq!(owner(&table, addr), Some(8));
        table.push(Listener { address: addr, pid: 42 });
        assert_eq!(owner(&table, addr), None);
        assert_eq!(owner(&table, "127.0.0.1:9911".parse().unwrap()), Some(9));
    }

    #[test]
    fn proxy_port_only_uses_documents_root_mixed_inlet() {
        let raw = b"proxies:\n  mixed-port: 9901\nexternal-controller: 127.0.0.1:8899\nmixed-port: '9890' # app\n";
        assert_eq!(numeric_field(&raw[..], "mixed-port"), Some(9890));
        assert_eq!(numeric_field(&b"mixed-port: 65536\n"[..], "mixed-port"), None);
        assert_eq!(numeric_field(&b"port: 0\n"[..], "port"), None);
    }
}
