//! Collect the local diagnostic bundle schema using process/window metadata and whitelisted event
//! fields. Message text, document titles and command lines are outside this inventory.
use crate::messenger::windows::{company_name, registry_string};
use crate::smtc::{music_log, player_process, MediaQueryError};
use serde_json::{json, Map, Value};
use std::{
    collections::{BTreeMap, HashSet},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    time::Duration,
};
use windows::{
    core::{w, HSTRING, PCWSTR},
    Win32::{
        Foundation::{BOOL, FILETIME, HANDLE, HWND, LPARAM, RECT},
        Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW},
        System::{
            Diagnostics::ToolHelp::*, Registry::HKEY_LOCAL_MACHINE,
            SystemInformation::GetTickCount64, Threading::*,
        },
        UI::WindowsAndMessaging::*,
    },
};
use windows_sys::Win32::System::{
    EventLog::*,
    ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
};

fn wide(units: &[u16]) -> String {
    String::from_utf16_lossy(units.split(|&x| x == 0).next().unwrap_or_default())
}
fn native(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}
unsafe fn own(handle: HANDLE) -> OwnedHandle {
    OwnedHandle::from_raw_handle(handle.0)
}

fn system() -> Value {
    let get = |field| {
        registry_string(
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
            field,
        )
    };
    let build = get(w!("CurrentBuildNumber"));
    let win11 = build
        .as_deref()
        .and_then(|s| s.parse::<u32>().ok())
        .is_some_and(|v| v >= 22000);
    let product = get(w!("ProductName")).map(|name| {
        if win11 {
            name.replacen("Windows 10", "Windows 11", 1)
        } else {
            name
        }
    });
    let uptime =
        chrono::TimeDelta::milliseconds(unsafe { GetTickCount64() }.min(i64::MAX as u64) as i64);
    json!({"Name":product,"Build":build,"Version":get(w!("DisplayVersion")),"BootedAt":(chrono::Utc::now()-uptime).to_rfc3339()})
}

fn adapters() -> Vec<Value> {
    let mut result = Vec::new();
    for ordinal in 0..64 {
        let mut raw = DISPLAY_DEVICEW {
            cb: size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        if !unsafe { EnumDisplayDevicesW(None, ordinal, &mut raw, 0) }.as_bool() {
            break;
        }
        let key = wide(&raw.DeviceKey)
            .strip_prefix(r"\Registry\Machine\")
            .map(HSTRING::from);
        let field =
            |name| registry_string(HKEY_LOCAL_MACHINE, PCWSTR(key.as_ref()?.as_ptr()), name);
        let row = json!({"Name":wide(&raw.DeviceString),"Driver":field(w!("DriverVersion")),"DriverDate":field(w!("DriverDate"))});
        if !result.contains(&row) {
            result.push(row);
        }
    }
    result
}
fn screens() -> Vec<Value> {
    crate::display_layout::connected()
        .into_iter()
        .map(|item| {
            let r = item.bounds;
            json!({"Device":item.label,"Primary":item.primary,"X":r.left,"Y":r.top,
            "Width":r.right.saturating_sub(r.left),"Height":r.bottom.saturating_sub(r.top)})
        })
        .collect()
}
fn media() -> Result<Vec<Value>, MediaQueryError> {
    use std::sync::mpsc::{sync_channel, RecvTimeoutError};
    let (output, input) = sync_channel(1);
    std::thread::Builder::new()
        .name("Media diagnostic".into())
        .spawn(move || {
            let _ = output.send(crate::smtc::diagnostic_sessions());
        })
        .map_err(|_| MediaQueryError::new("DiagnosticWorker.Start", "ThreadStartFailed"))?;
    match input.recv_timeout(Duration::from_secs(5)) {
        Ok(answer) => answer,
        Err(cause) => Err(MediaQueryError::new(
            "DiagnosticWorker.Wait",
            if cause == RecvTimeoutError::Timeout {
                "Timeout"
            } else {
                "Disconnected"
            },
        )),
    }
}
pub(super) fn record_media_query(
    output: &mut Map<String, Value>,
    result: Result<Vec<Value>, MediaQueryError>,
) {
    match result {
        Ok(rows) => {
            output.insert("MediaSessions".into(), Value::Array(rows));
        }
        Err(cause) => {
            output.insert("MediaQueryError".into(), cause.json());
            output.insert("MediaQuery".into(), "无法读取系统媒体会话".into());
        }
    }
}

#[derive(Default)]
struct Inventory {
    application: Vec<Value>,
    messengers: Vec<Value>,
    pids: HashSet<u32>,
    players: BTreeMap<String, (u32, Option<String>)>,
}
fn application_exe() -> Option<String> {
    std::env::current_exe()
        .ok()?
        .file_name()?
        .to_str()
        .map(str::to_ascii_lowercase)
}
fn unix_time(ticks: u64) -> Option<String> {
    let (s, frac) = (ticks / 10_000_000, ticks % 10_000_000);
    chrono::DateTime::from_timestamp(
        i64::try_from(s).ok()?.checked_sub(11_644_473_600)?,
        (frac * 100) as u32,
    )
    .map(|t| t.to_rfc3339())
}

fn application_usage(pid: u32, threads: u32, path: &str) -> Value {
    let mut row = json!({"Id":pid,"Threads":threads,"Version":music_log::file_version(path)});
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return row;
    };
    let access = unsafe { own(handle) };
    let mut timing = [FILETIME::default(); 4];
    let [created, end, kernel, user] = &mut timing;
    if unsafe { GetProcessTimes(native(&access), created, end, kernel, user) }.is_ok() {
        row["StartedAt"] = json!(unix_time(
            (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime)
        ));
    }
    let mut handles = 0;
    if unsafe { GetProcessHandleCount(native(&access), &mut handles) }.is_ok() {
        row["Handles"] = handles.into();
    }
    for (name, which) in [
        ("UserObjects", GR_USEROBJECTS),
        ("GdiObjects", GR_GDIOBJECTS),
    ] {
        row[name] = unsafe { GetGuiResources(native(&access), which) }.into();
    }
    let mut ram = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    if unsafe { K32GetProcessMemoryInfo(access.as_raw_handle(), (&raw mut ram).cast(), ram.cb) }
        != 0
    {
        row["PrivateBytes"] = ram.PrivateUsage.into();
        row["WorkingBytes"] = ram.WorkingSetSize.into();
    }
    row
}
impl Inventory {
    fn read() -> Option<Self> {
        let snapshot = unsafe { own(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?) };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut result = Self::default();
        let executable = application_exe();
        let mut more = unsafe { Process32FirstW(native(&snapshot), &mut entry) };
        while more.is_ok() {
            let exe = wide(&entry.szExeFile).to_ascii_lowercase();
            let pid = entry.th32ProcessID;
            let name = exe.strip_suffix(".exe").unwrap_or(&exe);
            let path = || {
                player_process::image_path(pid).filter(|path| {
                    std::path::Path::new(path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.eq_ignore_ascii_case(&exe))
                })
            };
            if executable.as_deref() == Some(exe.as_str()) || name == "daozai" {
                if let Some(path) = path() {
                    result
                        .application
                        .push(application_usage(pid, entry.cntThreads, &path));
                }
            } else if matches!(
                name,
                "weixin" | "wechat" | "wxwork" | "feishu" | "dingtalk" | "qq"
            ) {
                if let Some(path) = path() {
                    result.pids.insert(pid);
                    result.messengers.push(
                        json!({"Name":name,"Id":pid,"Parent":entry.th32ParentProcessID,
                        "Version":music_log::file_version(&path),"Company":company_name(&path)}),
                    );
                }
            } else if matches!(
                name,
                "cloudmusic"
                    | "qqmusic"
                    | "kugou"
                    | "sodamusic"
                    | "kwmusic"
                    | "bodian_pc"
                    | "spotify"
                    | "applemusic"
            ) {
                let (count, version) = result.players.entry(name.into()).or_default();
                *count += 1;
                if version.is_none() {
                    *version = path().map(|p| music_log::file_version(&p));
                }
            }
            more = unsafe { Process32NextW(native(&snapshot), &mut entry) };
        }
        Some(result)
    }
    fn append(self, destination: &mut Map<String, Value>) {
        let Self {
            application,
            messengers,
            pids,
            players,
        } = self;
        let mut scan = ClientWindows {
            pids,
            description: Vec::new(),
        };
        if !scan.pids.is_empty() {
            let _ = unsafe { EnumWindows(Some(client_window), LPARAM((&raw mut scan) as isize)) };
        }
        destination.insert("MessengerWindows".into(), json!(scan.description));
        destination.insert("Processes".into(), Value::Array(application));
        destination.insert("MessengerProcesses".into(), Value::Array(messengers));
        destination.insert(
            "MusicPlayers".into(),
            Value::Array(
                players
                    .into_iter()
                    .map(
                        |(name, (n, version))| json!({"Name":name,"Processes":n,"Version":version}),
                    )
                    .collect(),
            ),
        );
    }
}
struct ClientWindows {
    pids: HashSet<u32>,
    description: Vec<String>,
}
unsafe extern "system" fn client_window(hwnd: HWND, state: LPARAM) -> BOOL {
    let data = &mut *(state.0 as *mut ClientWindows);
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if data.pids.contains(&pid) {
        let mut name = [0u16; 128];
        let count = GetClassNameW(hwnd, &mut name).max(0) as usize;
        let mut r = RECT::default();
        let _ = GetWindowRect(hwnd, &mut r);
        data.description.push(format!("pid={pid} window={:#x} class={} visible={} minimized={} owned={} style={:#010x} exstyle={:#010x} size={}x{}",
            hwnd.0 as usize,wide(&name[..count]),u8::from(IsWindowVisible(hwnd).as_bool()),u8::from(IsIconic(hwnd).as_bool()),
            u8::from(GetWindow(hwnd,GW_OWNER).is_ok()),GetWindowLongW(hwnd,GWL_STYLE)as u32,GetWindowLongW(hwnd,GWL_EXSTYLE)as u32,r.right-r.left,r.bottom-r.top));
    }
    BOOL(i32::from(data.description.len() < 400))
}

struct Event(std::num::NonZeroIsize);
impl Event {
    fn take(raw: EVT_HANDLE) -> Option<Self> {
        Some(Self(std::num::NonZeroIsize::new(raw)?))
    }
    fn raw(&self) -> EVT_HANDLE {
        self.0.get()
    }
}
impl Drop for Event {
    fn drop(&mut self) {
        unsafe {
            EvtClose(self.raw());
        }
    }
}

const FIELDS: [(&str, PCWSTR); 9] = [
    ("EventId", w!("Event/System/EventID")),
    ("At", w!("Event/System/TimeCreated/@SystemTime")),
    ("Provider", w!("Event/System/Provider/@Name")),
    ("AppVersion", w!("Event/EventData/Data[@Name='AppVersion']")),
    ("ModuleName", w!("Event/EventData/Data[@Name='ModuleName']")),
    (
        "ModuleVersion",
        w!("Event/EventData/Data[@Name='ModuleVersion']"),
    ),
    (
        "ExceptionCode",
        w!("Event/EventData/Data[@Name='ExceptionCode']"),
    ),
    (
        "FaultingOffset",
        w!("Event/EventData/Data[@Name='FaultingOffset']"),
    ),
    ("EventName", w!("Event/EventData/Data[@Name='EventName']")),
];
fn event_row(context: &Event, record: &Event, scratch: &mut Vec<EVT_VARIANT>) -> Option<Value> {
    let mut bytes = 0;
    let mut count = 0;
    for attempt in 0..2 {
        let supplied = (scratch.len() * size_of::<EVT_VARIANT>()) as u32;
        let dst = if supplied == 0 {
            std::ptr::null_mut()
        } else {
            scratch.as_mut_ptr().cast()
        };
        if unsafe {
            EvtRender(
                context.raw(),
                record.raw(),
                EvtRenderEventValues,
                supplied,
                dst,
                &mut bytes,
                &mut count,
            )
        } != 0
        {
            let mut map = Map::new();
            for ((name, _), raw) in FIELDS.iter().zip(scratch.get(..count as usize)?) {
                let cell = unsafe {
                    use windows_sys::Win32::System::EventLog::{
                        EvtVarTypeFileTime as FILE_TIME,
                        EvtVarTypeString as WIDE_TEXT,
                        EvtVarTypeUInt16 as UNSIGNED_SHORT,
                    };
                    match raw.Type as i32 {
                        UNSIGNED_SHORT => Value::from(raw.Anonymous.UInt16Val),
                        FILE_TIME => json!(unix_time(raw.Anonymous.FileTimeVal)),
                        WIDE_TEXT if !raw.Anonymous.StringVal.is_null() => {
                            json!(PCWSTR(raw.Anonymous.StringVal).to_string().ok())
                        }
                        _ => continue,
                    }
                };
                map.insert((*name).into(), cell);
            }
            return Some(map.into());
        }
        if attempt == 1 || !(1..=65_536).contains(&bytes) || bytes <= supplied {
            break;
        }
        scratch.resize_with(
            (bytes as usize).div_ceil(size_of::<EVT_VARIANT>()),
            Default::default,
        );
    }
    None
}
fn event_rows(channel: PCWSTR, query: PCWSTR, max: usize) -> Option<Vec<Value>> {
    let keys = FIELDS.map(|(_, path)| path.as_ptr());
    let set = Event::take(unsafe {
        EvtQuery(
            0,
            channel.as_ptr(),
            query.as_ptr(),
            EvtQueryChannelPath | EvtQueryReverseDirection,
        )
    })?;
    let projection = Event::take(unsafe {
        EvtCreateRenderContext(keys.len() as u32, keys.as_ptr(), EvtRenderContextValues)
    })?;
    let mut output = Vec::new();
    let mut projected = Vec::new();
    for _ in 0..max {
        let mut one = 0;
        let mut count = 0;
        if unsafe { EvtNext(set.raw(), 1, &mut one, 100, 0, &mut count) } == 0 || count == 0 {
            break;
        }
        if let Some(record) = Event::take(one) {
            if let Some(row) = event_row(&projection, &record, &mut projected) {
                output.push(row);
            }
        }
    }
    Some(output)
}
fn recent(output: &mut Map<String, Value>) {
    let mut names = vec!["daozai.exe".to_owned()];
    if let Some(name) = application_exe().filter(|n| {
        n.ends_with(".exe")
            && n.len() <= 128
            && n.chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ' '))
            && n != "daozai.exe"
    }) {
        names.push(name);
    }
    let filter = names
        .into_iter()
        .map(|n| format!("Data[@Name='AppName']='{n}' or Data[@Name='P1']='{n}'"))
        .collect::<Vec<_>>()
        .join(" or ");
    let path=HSTRING::from(format!("*[System[(EventID=1000 or EventID=1001 or EventID=1002) and TimeCreated[timediff(@SystemTime) <= 604800000]] and EventData[{filter}]]"));
    let faults = event_rows(w!("Application"), PCWSTR(path.as_ptr()), 30);
    let resets = event_rows(
        w!("System"),
        w!("*[System[EventID=4101 and TimeCreated[timediff(@SystemTime) <= 604800000]]]"),
        20,
    );
    if resets.is_none() || faults.is_none() {
        output.insert("EventQuery".into(), "无法读取部分 Windows 事件记录".into());
    }
    output.insert(
        "DisplayResets".into(),
        Value::Array(resets.unwrap_or_default()),
    );
    output.insert(
        "ApplicationFaults".into(),
        Value::Array(faults.unwrap_or_default()),
    );
}
pub(super) fn collect() -> Map<String, Value> {
    let mut out = Map::from_iter([
        ("System".into(), system()),
        ("Screens".into(), Value::Array(screens())),
        ("Graphics".into(), Value::Array(adapters())),
    ]);
    if let Some(inventory) = Inventory::read() {
        inventory.append(&mut out);
    } else {
        out.insert("ProcessQuery".into(), "无法读取进程列表".into());
    }
    record_media_query(&mut out, media());
    recent(&mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn diagnostic_media_query_distinguishes_no_sessions_from_timeout() {
        let mut rows = Map::new();
        record_media_query(&mut rows, Ok(Vec::new()));
        assert_eq!(
            rows,
            Map::from_iter([("MediaSessions".into(), Value::Array(Vec::new()))])
        );
        let mut rows = Map::new();
        record_media_query(
            &mut rows,
            Err(MediaQueryError::new("DiagnosticWorker.Wait", "Timeout")),
        );
        assert_eq!(
            rows["MediaQueryError"],
            json!({"Stage":"DiagnosticWorker.Wait","Kind":"Timeout"})
        );
        assert!(!rows.contains_key("MediaSessions"));
    }
    #[test]
    fn filetime_boundary_uses_windows_epoch_and_subsecond_precision() {
        assert_eq!(
            unix_time(116_444_736_000_000_001).as_deref(),
            Some("1970-01-01T00:00:00.000000100+00:00")
        );
    }
}
