use super::{accepts, choose, discovery, manual_address, Change, Client, Reading, Settings, View, MANUAL, PAC};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    mem::size_of,
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    ptr,
    sync::{mpsc, Mutex, Once},
    time::Duration,
};
use windows::core::{s, w, Owned, PCWSTR};
use windows::Win32::{Foundation::HMODULE, System::{
    LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32},
    Registry::{RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD},
}};
use windows_sys::Win32::{Foundation::GlobalFree, Networking::WinInet::*};

const NOT_AVAILABLE: &str = "Windows 代理暂不可用";
const CHANGED: &str = "代理状态已变化，请重试";
static CHANGES: Mutex<()> = Mutex::new(());
static WATCH: Mutex<Option<(Lease, mpsc::Sender<()>)>> = Mutex::new(None);

type Query = unsafe extern "system" fn(*const std::ffi::c_void, u32, *mut std::ffi::c_void, *mut u32) -> i32;
type Set = unsafe extern "system" fn(*const std::ffi::c_void, u32, *const std::ffi::c_void, u32) -> i32;

// The idle capsule does not load WinINet and its dependencies. The worker
// releases its module reference after reading/writing settings.
struct WinInet {
    _module: Owned<HMODULE>,
    query: Query,
    set: Set,
    per_user: fn() -> bool,
}

impl WinInet {
    fn open() -> Result<Self, &'static str> {
        unsafe {
            let module = Owned::new(LoadLibraryExW(w!("wininet.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|_| NOT_AVAILABLE)?);
            let query = std::mem::transmute::<_, Query>(GetProcAddress(*module, s!("InternetQueryOptionW")).ok_or(NOT_AVAILABLE)?);
            let set = std::mem::transmute::<_, Set>(GetProcAddress(*module, s!("InternetSetOptionW")).ok_or(NOT_AVAILABLE)?);
            Ok(Self { _module: module, query, set, per_user })
        }
    }
}

fn dword(root: HKEY, path: PCWSTR, name: PCWSTR) -> Option<u32> {
    let mut value = 0u32;
    let mut bytes = 4u32;
    let result = unsafe {
        RegGetValueW(root, path, name, RRF_RT_REG_DWORD, None, Some((&mut value as *mut u32).cast()), Some(&mut bytes))
    };
    (result.is_ok() && bytes == 4).then_some(value)
}

fn per_user() -> bool {
    let internet = w!(r"Software\Policies\Microsoft\Windows\CurrentVersion\Internet Settings");
    let controls = w!(r"Software\Policies\Microsoft\Internet Explorer\Control Panel");
    dword(HKEY_LOCAL_MACHINE, internet, w!("ProxySettingsPerUser")) != Some(0)
        && [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().all(|root| {
            dword(root, controls, w!("Proxy")) != Some(1) && dword(root, controls, w!("AutoConfig")) != Some(1)
        })
}

fn list(options: &mut [INTERNET_PER_CONN_OPTIONW]) -> INTERNET_PER_CONN_OPTION_LISTW {
    INTERNET_PER_CONN_OPTION_LISTW {
        dwSize: size_of::<INTERNET_PER_CONN_OPTION_LISTW>() as u32,
        pszConnection: ptr::null_mut(), // The LAN/default connection of this Windows user.
        dwOptionCount: options.len() as u32,
        dwOptionError: 0,
        pOptions: options.as_mut_ptr(),
    }
}

fn read(api: &WinInet) -> Result<Settings, &'static str> {
    if !(api.per_user)() { return Err("代理由组织策略管理"); }
    let mut options = [
        INTERNET_PER_CONN_OPTIONW { dwOption: INTERNET_PER_CONN_FLAGS_UI, ..Default::default() },
        INTERNET_PER_CONN_OPTIONW { dwOption: INTERNET_PER_CONN_PROXY_SERVER, ..Default::default() },
    ];
    let mut info = list(&mut options);
    let mut size = info.dwSize;
    let ok = unsafe { (api.query)(ptr::null(), INTERNET_OPTION_PER_CONNECTION_OPTION,
        (&mut info as *mut INTERNET_PER_CONN_OPTION_LISTW).cast(), &mut size) };
    // WinINet documents GlobalFree for all returned string options.
    let server = unsafe {
        let allocated = options[1].Value.pszValue;
        if allocated.is_null() { Ok(String::new()) } else {
            let text = PCWSTR(allocated).to_string().map_err(|_| NOT_AVAILABLE);
            GlobalFree(allocated.cast());
            text
        }
    }?;
    if ok == 0 || server.len() > 4096 { return Err(NOT_AVAILABLE); }
    Ok(Settings { flags: unsafe { options[0].Value.dwValue }, server })
}

fn write_if(api: &WinInet, expected: &Settings, next: &Settings) -> Result<(), &'static str> {
    if read(api)? != *expected { return Err(CHANGED); }
    let mut server: Vec<u16> = next.server.encode_utf16().chain(Some(0)).collect();
    let mut options = [
        INTERNET_PER_CONN_OPTIONW { dwOption: INTERNET_PER_CONN_FLAGS,
            Value: INTERNET_PER_CONN_OPTIONW_0 { dwValue: next.flags } },
        INTERNET_PER_CONN_OPTIONW { dwOption: INTERNET_PER_CONN_PROXY_SERVER,
            Value: INTERNET_PER_CONN_OPTIONW_0 { pszValue: server.as_mut_ptr() } },
    ];
    // Keep bypass lists, autodetect and PAC configuration intact. Omit the
    // address entirely when the operation only changes the on/off flag.
    let n = if expected.server == next.server { 1 } else { 2 };
    let info = list(&mut options[..n]);
    let ok = unsafe { (api.set)(ptr::null(), INTERNET_OPTION_PER_CONNECTION_OPTION,
        (&info as *const INTERNET_PER_CONN_OPTION_LISTW).cast(), info.dwSize) };
    if ok == 0 { return Err("Windows 未允许更改代理"); }
    unsafe {
        (api.set)(ptr::null(), INTERNET_OPTION_SETTINGS_CHANGED, ptr::null(), 0);
        (api.set)(ptr::null(), INTERNET_OPTION_REFRESH, ptr::null(), 0);
    }
    if read(api)? != *next { return Err("客户端或系统已更改代理状态"); }
    Ok(())
}

fn mixed_inlet(address: SocketAddr) -> bool {
    if !address.ip().is_loopback() { return false; }
    let timeout = Duration::from_millis(450);
    let Ok(mut stream) = TcpStream::connect_timeout(&address, timeout) else { return false };
    let mut reply = [0; 2];
    // Verify a possible *default* mixed inlet only after its process is
    // identified and the user clicks. A SOCKS greeting has no destination.
    stream.set_read_timeout(Some(timeout)).is_ok() && stream.set_write_timeout(Some(timeout)).is_ok()
        && stream.write_all(&[5, 2, 0, 2]).is_ok() && stream.read_exact(&mut reply).is_ok()
        && matches!(reply, [5, 0] | [5, 2])
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
struct Lease {
    address: SocketAddr,
    pid: u32,
    started: u64,
    server: String,
    previous: String,
}

fn lease_path() -> PathBuf { crate::model::config_dir().join("system-proxy-session.json") }

impl Lease {
    fn read() -> Option<Self> {
        let file = fs::File::open(lease_path()).ok()?;
        let lease: Self = serde_json::from_reader(file.take(16 * 1024)).ok()?;
        (lease.pid != 0 && lease.started != 0 && manual_address(&lease.server) == Some(lease.address)
            && (lease.previous.trim().is_empty() || manual_address(&lease.previous).is_some())).then_some(lease)
    }
    fn save(&self) -> Result<(), &'static str> {
        let bytes = serde_json::to_vec(self).map_err(|_| "无法保存代理恢复记录")?;
        crate::model::atomic_write(&lease_path(), &bytes).map_err(|_| "无法保存代理恢复记录")
    }
    fn owns(&self, current: &Settings) -> bool {
        current.flags & (MANUAL | PAC) == MANUAL && current.server == self.server
    }
}

fn restored(current: &Settings, lease: Option<&Lease>) -> Settings {
    let server = lease.filter(|l| l.owns(current)).map_or(&current.server, |l| &l.previous).clone();
    Settings { flags: (current.flags & !MANUAL) | PROXY_TYPE_DIRECT, server }
}

fn stale(lease: &Lease) -> bool {
    let _lock = CHANGES.lock().unwrap_or_else(|poison| poison.into_inner());
    if Lease::read().as_ref() != Some(lease) { return true; }
    let Ok(api) = WinInet::open() else { return false; };
    let Ok(current) = read(&api) else { return false; };
    if lease.owns(&current) {
        match discovery::in_use(lease.address) {
            None => return false,
            Some(true) => {} // A replacement already has the port. Retire our lease.
            Some(false) => if write_if(&api, &current, &restored(&current, Some(lease))).is_err() { return false; },
        }
    }
    let _ = fs::remove_file(lease_path());
    true
}

// At most one small sleeper, only while this application has enabled a
// proxy. The startup path does no process/network enumeration on fresh installs.
fn watch(lease: Lease) -> Result<(), &'static str> {
    let mut watch = WATCH.lock().unwrap_or_else(|poison| poison.into_inner());
    if watch.as_ref().is_some_and(|w| w.0 == lease) { return Ok(()); }
    let (tx, rx) = mpsc::channel();
    let watched = lease.clone();
    std::thread::Builder::new().name("proxy-lifetime".into()).stack_size(128 * 1024).spawn(move || {
        loop {
            if crate::conversation::process_identity(watched.pid) != Some(watched.started) && stale(&watched) { break; }
            if rx.recv_timeout(Duration::from_secs(12)) != Err(mpsc::RecvTimeoutError::Timeout) { break; }
        }
    }).map_err(|_| "暂时无法跟踪代理客户端")?;
    *watch = Some((lease, tx));
    Ok(())
}

pub(in crate::control_page) fn resume() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if let Some(lease) = Lease::read() { let _ = watch(lease); }
    });
}

fn stop_watch() {
    *WATCH.lock().unwrap_or_else(|poison| poison.into_inner()) = None;
}

fn change(api: &WinInet, expected: &Settings, request: Change) -> Result<(), &'static str> {
    if !request.on {
        let lease = Lease::read();
        write_if(api, expected, &restored(expected, lease.as_ref()))?;
        stop_watch();
        let _ = fs::remove_file(lease_path());
        return Ok(());
    }
    if request.endpoint.inferred && !mixed_inlet(request.endpoint.address) {
        return Err("未确认客户端混合端口，请先在客户端开启一次系统代理");
    }
    let started = crate::conversation::process_identity(request.endpoint.pid).ok_or(CHANGED)?;
    let server = if manual_address(&expected.server) == Some(request.endpoint.address) {
        expected.server.clone()
    } else { request.endpoint.address.to_string() };
    let next = Settings { flags: expected.flags | MANUAL, server: server.clone() };
    let lease = Lease { address: request.endpoint.address, pid: request.endpoint.pid, started, server, previous: expected.server.clone() };
    lease.save()?;
    // Start cleanup before changing the route: failure to start a watcher
    // must never strand the system on a dead local proxy.
    let result = watch(lease.clone()).and_then(|_| write_if(api, expected, &next));
    if result.is_err() && read(api).is_ok_and(|actual| !lease.owns(&actual)) {
        stop_watch();
        let _ = fs::remove_file(lease_path());
    }
    result
}

pub(super) fn inspect(preferred: Option<Client>, request: Option<Change>) -> Reading<View> {
    let _lock = CHANGES.lock().unwrap_or_else(|poison| poison.into_inner());
    let apps = discovery::applications();
    if apps.is_empty() { return Reading::new(View::default()); }
    let api = WinInet::open();
    let snapshot = api.as_ref().map_err(|e| *e).and_then(read);
    let clients = discovery::discover(&apps, snapshot.as_ref().ok().and_then(|v| manual_address(&v.server)));
    let before = choose(&clients, preferred, snapshot.as_ref().map_err(|e| *e));
    let Some(request) = request else { return Reading::new(before) };
    let result = match (&api, snapshot) {
        (Ok(api), Ok(current)) if accepts(before, request) => change(api, &current, request),
        _ => Err(CHANGED),
    };
    let latest = api.as_ref().map_err(|e| *e).and_then(read);
    let clients = discovery::discover(&apps, latest.as_ref().ok().and_then(|v| manual_address(&v.server)));
    let value = choose(&clients, Some(request.client), latest.as_ref().map_err(|e| *e));
    Reading { value, error: result.err() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use windows::Win32::System::Memory::{GlobalAlloc, GPTR};

    // Exercise the real WinINet list/union layout, comparison and readback
    // without touching the developer's actual connection.
    thread_local! {
        static FIXTURE: RefCell<(Settings, Vec<u32>)> = const { RefCell::new((
            Settings { flags: 9, server: String::new() }, Vec::new())) };
    }
    unsafe extern "system" fn query_fixture(_: *const std::ffi::c_void, _: u32, data: *mut std::ffi::c_void, _: *mut u32) -> i32 {
        let info = &*data.cast::<INTERNET_PER_CONN_OPTION_LISTW>();
        let opts = std::slice::from_raw_parts_mut(info.pOptions, info.dwOptionCount as usize);
        FIXTURE.with_borrow(|(current, _)| {
            for opt in opts {
                if opt.dwOption == INTERNET_PER_CONN_FLAGS_UI { opt.Value.dwValue = current.flags; }
                if opt.dwOption == INTERNET_PER_CONN_PROXY_SERVER {
                    let wide: Vec<_> = current.server.encode_utf16().chain(Some(0)).collect();
                    let allocated = GlobalAlloc(GPTR, wide.len()*2).unwrap().0.cast::<u16>();
                    ptr::copy_nonoverlapping(wide.as_ptr(), allocated, wide.len());
                    opt.Value.pszValue = allocated;
                }
            }
        });
        1
    }
    unsafe extern "system" fn set_fixture(_: *const std::ffi::c_void, option: u32, data: *const std::ffi::c_void, _: u32) -> i32 {
        FIXTURE.with_borrow_mut(|(current, writes)| {
            writes.push(option);
            if option == INTERNET_OPTION_PER_CONNECTION_OPTION {
                let info = &*data.cast::<INTERNET_PER_CONN_OPTION_LISTW>();
                for o in std::slice::from_raw_parts(info.pOptions, info.dwOptionCount as usize) {
                    writes.push(o.dwOption);
                    match o.dwOption {
                        INTERNET_PER_CONN_FLAGS => current.flags = o.Value.dwValue,
                        INTERNET_PER_CONN_PROXY_SERVER => current.server = PCWSTR(o.Value.pszValue).to_string().unwrap(),
                        _ => unreachable!(),
                    }
                }
            }
        });
        1
    }

    #[test]
    fn native_proxy_switch_roundtrip_preserves_connections_and_refuses_racing_changes() {
        let mut api = WinInet::open().unwrap();
        api.query = query_fixture;
        api.set = set_fixture;
        api.per_user = || true;
        let off = Settings { flags: PROXY_TYPE_DIRECT | PROXY_TYPE_AUTO_DETECT, server: "".into() };
        FIXTURE.set((off.clone(), vec![]));
        let on = Settings { flags: off.flags | MANUAL, server: "127.0.0.1:8877".into() };
        assert_eq!(read(&api).unwrap(), off);
        write_if(&api, &off, &on).unwrap();
        assert_eq!(read(&api).unwrap(), on);
        FIXTURE.with_borrow(|(_, calls)| assert_eq!(calls, &[INTERNET_OPTION_PER_CONNECTION_OPTION, INTERNET_PER_CONN_FLAGS,
            INTERNET_PER_CONN_PROXY_SERVER, INTERNET_OPTION_SETTINGS_CHANGED, INTERNET_OPTION_REFRESH]));
        FIXTURE.with_borrow_mut(|(_, writes)| writes.clear());
        let off_cached = restored(&on, None);
        write_if(&api, &on, &off_cached).unwrap();
        assert_eq!(read(&api).unwrap(), off_cached);
        FIXTURE.with_borrow(|(_, calls)| assert!(!calls.contains(&INTERNET_PER_CONN_PROXY_SERVER)));
        FIXTURE.with_borrow_mut(|(v, writes)| { v.flags |= PAC; writes.clear(); });
        assert_eq!(write_if(&api, &off_cached, &on), Err(CHANGED));
        FIXTURE.with_borrow(|(_, calls)| assert!(calls.is_empty()));
        api.per_user = || false;
        assert!(read(&api).is_err());
    }

    #[test]
    fn proxy_disable_restores_only_our_exact_server_and_preserves_other_flags() {
        let active = Settings { flags: PROXY_TYPE_DIRECT | MANUAL | PROXY_TYPE_AUTO_DETECT, server: "127.0.0.1:8088".into() };
        let lease = Lease { address: "127.0.0.1:8088".parse().unwrap(), pid: 123, started: 1,
            server: active.server.clone(), previous: "http=localhost:8123;https=localhost:8123".into() };
        let old = restored(&active, Some(&lease));
        assert_eq!(old.server, lease.previous);
        assert_eq!(old.flags, PROXY_TYPE_DIRECT | PROXY_TYPE_AUTO_DETECT);
        let changed = Settings { server: "127.0.0.1:9090".into(), ..active.clone() };
        assert!(!lease.owns(&changed));
        assert_eq!(restored(&changed, Some(&lease)).server, changed.server);
        assert!(!lease.owns(&Settings { flags: MANUAL | PAC, ..active }));
    }

    #[test]
    fn inferred_proxy_probe_contains_no_destination_and_accepts_only_socks() {
        use std::net::TcpListener;
        for (reply, valid) in [([5, 0], true), ([5, 2], true), ([5, 255], false), (*b"HT", false)] {
            let server = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
            let address = server.local_addr().unwrap();
            let worker = std::thread::spawn(move || {
                let (mut sock, _) = server.accept().unwrap();
                let mut greeting = [0; 4];
                sock.read_exact(&mut greeting).unwrap();
                assert_eq!(greeting, [5, 2, 0, 2]);
                sock.write_all(&reply).unwrap();
                assert_eq!(sock.read(&mut [0]).unwrap(), 0);
            });
            assert_eq!(mixed_inlet(address), valid);
            worker.join().unwrap();
        }
        assert!(!mixed_inlet("192.0.2.10:9090".parse().unwrap()));
    }
}
