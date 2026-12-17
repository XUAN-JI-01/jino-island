//! Locate the account's shell notification-area button only when explicitly opening a reminder.
use super::*;
use windows::{
    core::Interface,
    Win32::{
        Foundation::RECT,
        Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        },
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_MULTITHREADED,
        },
        UI::{
            Accessibility::*,
            HiDpi::{
                SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT,
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            },
            Shell::{SHAppBarMessage, ABM_GETSTATE, APPBARDATA},
        },
    },
};

#[derive(PartialEq, Eq)]
struct Account {
    pid: u32,
    hosts: Vec<(u32, HWND)>,
    icon: Option<(HWND, u32)>,
}
impl Account {
    fn identify(key: Unread, paths: &[String]) -> Option<Self> {
        unsafe {
            if key.source != Messenger::Wechat || key.pid == 0 || !pid_matches(key.pid, paths) {
                return None;
            }
            let mut hosts = tray_hosts(paths);
            hosts.sort_unstable_by_key(|&(pid, h)| (pid, h.0 as usize));
            let owners: Vec<_> = hosts.iter().map(|(p, _)| *p).collect();
            let pid = if owners.contains(&key.pid) {
                key.pid
            } else {
                account_tray_pid(key.pid, &owners, &parent_processes())?
            };
            let icons = host_icons(&hosts, pid);
            let icon = match icons.as_slice() {
                [] => None,
                [item] => Some(*item),
                _ => return None,
            };
            Some(Self { pid, hosts, icon })
        }
    }
    fn others(&self) -> Vec<Option<RECT>> {
        unsafe {
            let mut pids: Vec<_> = self
                .hosts
                .iter()
                .map(|(p, _)| *p)
                .filter(|p| *p != self.pid)
                .collect();
            pids.dedup();
            pids.into_iter()
                .map(|pid| match host_icons(&self.hosts, pid).as_slice() {
                    [(h, id)] => tray_rect(*h, *id),
                    _ => None,
                })
                .collect()
        }
    }
}
pub(super) fn wechat_tray_name(value: &str) -> bool {
    let headline = value
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    ["微信", "wechat", "weixin"].iter().any(|brand| {
        headline.strip_prefix(brand).is_some_and(|tail| {
            tail.is_empty()
                || tail.starts_with(|ch: char| {
                    ch.is_whitespace()
                        || matches!(ch, ':' | '：' | '(' | '（' | '-' | '·' | '[' | '，')
                })
        })
    })
}
pub(super) fn rect_center_inside(icon: RECT, box_: RECT) -> bool {
    let cx = i64::from(icon.left) + i64::from(icon.right);
    let cy = i64::from(icon.top) + i64::from(icon.bottom);
    i64::from(box_.left) * 2 <= cx
        && cx < i64::from(box_.right) * 2
        && i64::from(box_.top) * 2 <= cy
        && cy < i64::from(box_.bottom) * 2
}
pub(super) fn button_sized(icon: RECT, button: RECT) -> bool {
    let span = |a: i32, b: i32| i64::from(b) - i64::from(a);
    rect_center_inside(icon, button)
        && span(button.left, button.right) <= 3 * span(icon.left, icon.right).max(16)
        && span(button.top, button.bottom) <= 3 * span(icon.top, icon.bottom).max(16)
}
pub(super) fn remaining_tray_button(buttons: &[RECT], others: &[Option<RECT>]) -> Option<usize> {
    if buttons.len() != others.len().checked_add(1)? {
        return None;
    }
    let mut taken = vec![false; buttons.len()];
    for rect in others {
        let rect = (*rect)?;
        let mut hits = buttons
            .iter()
            .enumerate()
            .filter(|(_, b)| rect_center_inside(rect, **b));
        let (index, _) = hits.next()?;
        if hits.next().is_some() || std::mem::replace(&mut taken[index], true) {
            return None;
        }
    }
    taken.iter().position(|used| !*used)
}
pub(super) fn window_rect(h: HWND) -> RECT {
    let mut rect = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut rect);
    }
    rect
}
pub(super) fn taskbar_autohide() -> bool {
    unsafe {
        let mut data = APPBARDATA::default();
        data.cbSize = std::mem::size_of_val(&data) as u32;
        SHAppBarMessage(ABM_GETSTATE, &mut data) & 1 != 0
    }
}
pub(super) fn taskbar_fully_shown(h: HWND) -> bool {
    unsafe {
        let mut info = MONITORINFO::default();
        info.cbSize = std::mem::size_of_val(&info) as u32;
        if !GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() {
            return false;
        }
        let rect = window_rect(h);
        let monitor = info.rcMonitor;
        rect.left < rect.right
            && rect.top < rect.bottom
            && rect.left >= monitor.left
            && rect.right <= monitor.right
            && rect.top >= monitor.top
            && rect.bottom <= monitor.bottom
    }
}
unsafe fn usable(element: &IUIAutomationElement) -> Option<RECT> {
    let rect = element.CurrentBoundingRectangle().ok()?;
    if !(1..=200).contains(&(i64::from(rect.right) - i64::from(rect.left)))
        || !(1..=200).contains(&(i64::from(rect.bottom) - i64::from(rect.top)))
    {
        return None;
    }
    if !element.CurrentIsEnabled().ok()?.as_bool() || element.CurrentIsOffscreen().ok()?.as_bool() {
        return None;
    }
    if element
        .CurrentNativeWindowHandle()
        .is_ok_and(|h| !h.0.is_null() && !IsWindowVisible(h).as_bool())
    {
        return None;
    }
    element
        .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
        .ok()?;
    Some(rect)
}
unsafe fn click(element: &IUIAutomationElement) -> bool {
    usable(element).is_some()
        && element
            .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            .and_then(|p| p.Invoke())
            .is_ok()
}
unsafe fn elements(ui: &IUIAutomation, root: HWND) -> Option<IUIAutomationElementArray> {
    ui.ElementFromHandle(root)
        .ok()?
        .FindAll(TreeScope_Descendants, &ui.CreateTrueCondition().ok()?)
        .ok()
}
fn overflow_label(name: &str) -> bool {
    ["显示隐藏的图标", "顯示隱藏的圖示", "show hidden icons"]
        .iter()
        .any(|value| name.trim().eq_ignore_ascii_case(value))
}
pub(super) unsafe fn tray_overflow_button(
    ui: &IUIAutomation,
    taskbar: HWND,
) -> Option<IUIAutomationElement> {
    let legacy = FindWindowExW(taskbar, None, w!("TrayNotifyWnd"), PCWSTR::null())
        .ok()
        .and_then(|area| FindWindowExW(area, None, w!("Button"), PCWSTR::null()).ok());
    if let Some(button) = legacy
        .and_then(|h| ui.ElementFromHandle(h).ok())
        .filter(|item| usable(item).is_some())
    {
        return Some(button);
    }
    let all = elements(ui, taskbar)?;
    let mut candidate = None;
    for index in 0..all.Length().ok()?.min(512) {
        let Ok(item) = all.GetElement(index) else {
            continue;
        };
        if item.CurrentControlType().ok() != Some(UIA_ButtonControlTypeId)
            || !item
                .CurrentName()
                .is_ok_and(|s| overflow_label(&s.to_string()))
            || usable(&item).is_none()
        {
            continue;
        }
        if let Some(old) = &candidate {
            if !ui.CompareElements(old, &item).ok()?.as_bool() {
                return None;
            }
        }
        candidate = Some(item);
    }
    candidate
}
// Re-resolve on activation. Neither HWNDs nor automation interfaces cross threads.
// Only actual notification buttons qualify. In particular never invoke the shell chevron.
fn with_dock_buttons<R: Default>(f:impl FnOnce(Vec<(String,IUIAutomationElement)>)->R) -> R {
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {return R::default()}
        let result=(|| {
            let bar = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).ok()?;
            let pid = window_pid(bar);
            if pid == 0 || window_pid(GetShellWindow()) != pid { return None; }
            let ui: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
            if let Ok(bounds) = ui.cast::<IUIAutomation2>() {
                let _ = bounds.SetConnectionTimeout(650);
                let _ = bounds.SetTransactionTimeout(650);
            }
            let mut entries=Vec::new();
            let legacy=FindWindowExW(bar,None,w!("TrayNotifyWnd"),PCWSTR::null()).ok();
            for (root,legacy_area) in [
                (FindWindowW(w!("TopLevelWindowForOverflowXamlIsland"),PCWSTR::null()).ok(),false),
                (FindWindowW(w!("NotifyIconOverflowWindow"),PCWSTR::null()).ok(),true),
                (legacy,true),(Some(bar),false)] {
                let Some(root)=root.filter(|h|window_pid(*h)==pid) else {continue};
                let Some(items)=elements(&ui,root) else {continue};
                for i in 0..items.Length().unwrap_or(0).min(512) {
                    let Ok(item)=items.GetElement(i) else {continue};
                    let standard=item.CurrentClassName().is_ok_and(|c| c.to_string()=="SystemTray.NormalButton");
                    if !standard && !(legacy_area && item.CurrentControlType()==Ok(UIA_ButtonControlTypeId)
                        && ui.ControlViewWalker().and_then(|w|w.GetParentElement(&item)).and_then(|p|p.CurrentClassName()).is_ok_and(|c|c.to_string()=="ToolbarWindow32")) {continue}
                    let Ok(text)=item.CurrentName() else {continue};
                    let name=text.to_string();
                    if name.trim().is_empty() || overflow_label(&name) || !item.CurrentIsEnabled().is_ok_and(|v|v.as_bool()){continue}
                    if entries.iter().any(|(_,el)|ui.CompareElements(&item,el).is_ok_and(|v|v.as_bool())){continue}
                    if item.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).is_ok() {
                        entries.push((name,item));
                    }
                }
            }
            Some(f(entries))
        })();
        CoUninitialize();
        result.unwrap_or_default()
    }
}
pub(crate) fn dock_buttons()->Vec<String>{
    with_dock_buttons(|items| items.into_iter().map(|(n,_)|n).collect())
}
pub(crate) fn invoke_dock_button(name:&str)->bool{
    with_dock_buttons(|items| unsafe {
        let mut found=items.iter().filter(|(n,_)| n==name);
        let Some((_,button))=found.next() else {return false};
        found.next().is_none() && button.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            .and_then(|p|p.Invoke()).is_ok()
    })
}
unsafe fn overflow(explorer: u32) -> Option<HWND> {
    [
        w!("TopLevelWindowForOverflowXamlIsland"),
        w!("NotifyIconOverflowWindow"),
    ]
    .into_iter()
    .filter_map(|class| FindWindowW(class, PCWSTR::null()).ok())
    .find(|h| IsWindowVisible(*h).as_bool() && window_pid(*h) == explorer)
}
unsafe fn named_buttons(
    ui: &IUIAutomation,
    taskbar: HWND,
    owner: u32,
) -> Vec<(RECT, IUIAutomationElement)> {
    let mut choices: Vec<(RECT, IUIAutomationElement)> = Vec::new();
    let legacy = FindWindowExW(taskbar, None, w!("TrayNotifyWnd"), PCWSTR::null()).ok();
    for (root, trust_area) in [
        (Some(taskbar), false),
        (legacy, true),
        (overflow(owner), true),
    ] {
        let Some(all) = root.and_then(|h| elements(ui, h)) else {
            continue;
        };
        for i in 0..all.Length().unwrap_or(0).min(512) {
            let Ok(item) = all.GetElement(i) else {
                continue;
            };
            if !trust_area
                && !item
                    .CurrentClassName()
                    .is_ok_and(|text| text.to_string() == "SystemTray.NormalButton")
            {
                continue;
            }
            if !item
                .CurrentName()
                .is_ok_and(|text| wechat_tray_name(&text.to_string()))
            {
                continue;
            }
            let Some(rect) = usable(&item) else { continue };
            if !choices.iter().any(|(_, seen)| {
                ui.CompareElements(seen, &item)
                    .is_ok_and(|answer| answer.as_bool())
            }) {
                choices.push((rect, item));
            }
        }
    }
    choices
}
unsafe fn chosen(account: &Account, buttons: &[(RECT, IUIAutomationElement)]) -> Option<usize> {
    let rects = buttons.iter().map(|item| item.0).collect::<Vec<_>>();
    if let Some(icon) = account.icon.and_then(|(h, i)| tray_rect(h, i)) {
        let mut hits = rects
            .iter()
            .enumerate()
            .filter(|(_, rect)| button_sized(icon, **rect));
        if let Some((index, _)) = hits.next() {
            return hits.next().is_none().then_some(index);
        }
    }
    remaining_tray_button(&rects, &account.others())
}
fn failure(code: &str, action: &str) -> String {
    format!("未能唤起微信（{code}）。{action}")
}
pub fn wechat_in_tray(key: Unread) -> Result<(), String> {
    if key.source != Messenger::Wechat {
        return Err(failure("T1", "请打开对应客户端。"));
    }
    let paths = client_paths(Messenger::Wechat);
    let account = Account::identify(key, &paths)
        .ok_or_else(|| failure("T1", "请从该账号的托盘图标打开。"))?;
    if unsafe {
        visible_main_window_of(account.pid, Messenger::Wechat, &paths).is_some()
            || account_main_window(key.pid, Messenger::Wechat, &paths).is_some()
    } {
        return Err(failure("T0", "请从任务栏切换到微信。"));
    }
    Ok(())
}
pub fn open_wechat_from_tray(key: Unread) -> Result<(), String> {
    if key.source != Messenger::Wechat {
        return Err(failure("T1", "请打开对应客户端。"));
    }
    open(key, &client_paths(Messenger::Wechat), false)
}
pub(super) fn open(key: Unread, paths: &[String], after_shortcut: bool) -> Result<(), String> {
    unsafe {
        let account = Account::identify(key, paths)
            .ok_or_else(|| failure("T1", "无法确认这条提醒所属的微信账号。"))?;
        let confirm = || {
            wait_for_wechat_foreground(
                Unread {
                    pid: account.pid,
                    ..key
                },
                paths,
                Duration::from_secs(2),
            )
            .then_some(())
            .ok_or_else(|| failure("T5", "请从该账号的托盘图标打开。"))
        };
        let already_visible = || {
            let h = visible_wechat_window(key, paths, true)?;
            if IsIconic(h).as_bool() {
                let _ = ShowWindowAsync(h, SW_RESTORE);
            }
            let _ = SetForegroundWindow(h);
            Some(confirm())
        };
        if let Some(status) = already_visible() {
            return status;
        }
        struct Apartment(bool);
        impl Drop for Apartment {
            fn drop(&mut self) {
                if self.0 {
                    unsafe {
                        CoUninitialize();
                    }
                }
            }
        }
        let _apartment = Apartment(CoInitializeEx(None, COINIT_MULTITHREADED).is_ok());
        struct Dpi(DPI_AWARENESS_CONTEXT);
        impl Drop for Dpi {
            fn drop(&mut self) {
                if !self.0 .0.is_null() {
                    unsafe {
                        let _ = SetThreadDpiAwarenessContext(self.0);
                    }
                }
            }
        }
        let _dpi = Dpi(SetThreadDpiAwarenessContext(
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        ));
        let ui: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
            .map_err(|_| failure("T2", "系统辅助功能服务暂时不可用。"))?;
        if let Ok(bounds) = ui.cast::<IUIAutomation2>() {
            let _ = bounds.SetConnectionTimeout(2000);
            let _ = bounds.SetTransactionTimeout(2000);
        }
        let taskbar = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null())
            .map_err(|_| failure("T2", "系统任务栏暂时不可用。"))?;
        let explorer = window_pid(taskbar);
        if explorer == 0 || window_pid(GetShellWindow()) != explorer {
            return Err(failure("T2", "无法确认系统通知区域。"));
        }
        if taskbar_autohide() && !taskbar_fully_shown(taskbar) {
            if !SetForegroundWindow(taskbar).as_bool() {
                if let Ok(root) = ui.ElementFromHandle(taskbar) {
                    let _ = root.SetFocus();
                }
            }
            let until = Instant::now() + Duration::from_millis(1100);
            while !taskbar_fully_shown(taskbar) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(55));
            }
        }
        let mut opened: Option<IUIAutomationElement> = None;
        let result = (|| {
            let until = Instant::now() + Duration::from_millis(1600);
            loop {
                if after_shortcut {
                    if let Some(status) = already_visible() {
                        return status;
                    }
                }
                let buttons = named_buttons(&ui, taskbar, explorer);
                let current = Account::identify(key, paths)
                    .ok_or_else(|| failure("T1", "账号已变化，请重试。"))?;
                if current.pid != account.pid || current.hosts != account.hosts {
                    return Err(failure("T1", "通知区域的账号已变化。"));
                }
                if let Some(i) = chosen(&current, &buttons) {
                    let (prior, button) = &buttons[i];
                    let again = Account::identify(key, paths)
                        .ok_or_else(|| failure("T1", "账号已变化，请重试。"))?;
                    if again != current
                        || button.CurrentBoundingRectangle().ok() != Some(*prior)
                        || chosen(&again, &buttons) != Some(i)
                    {
                        return Err(failure("T5", "通知区域已变化，请重试。"));
                    }
                    if click(button) {
                        return confirm();
                    }
                    return Err(failure("T5", "无法按下已识别的托盘按钮。"));
                }
                if opened.is_none() && overflow(explorer).is_none() {
                    let button = tray_overflow_button(&ui, taskbar)
                        .ok_or_else(|| failure("T3", "找不到系统隐藏图标按钮。"))?;
                    if !click(&button) {
                        return Err(failure("T3", "无法打开系统隐藏图标。"));
                    }
                    opened = Some(button);
                }
                if Instant::now() >= until {
                    return Err(failure("T4", "找不到该账号唯一的托盘图标。"));
                }
                std::thread::sleep(Duration::from_millis(80));
            }
        })();
        if result.is_err() && overflow(explorer).is_some() {
            if let Some(button) = opened {
                let _ = click(&button);
            }
        }
        result
    }
}

// Ask Explorer itself for its list. Never parse private destination databases
// or guess the first matching icon when two task buttons share a name.
pub(crate) fn show_task_menu(label:&str,target:&std::path::Path)->bool{
    let norm=|s:&str| s.trim().to_lowercase();
    let names=[norm(label),norm(&target.file_stem().unwrap_or_default().to_string_lossy())];
    unsafe{
        if CoInitializeEx(None,COINIT_MULTITHREADED).is_err(){return false;}
        let ok=(||->Option<()> {
            let bar=FindWindowW(w!("Shell_TrayWnd"),PCWSTR::null()).ok()?;
            let pid=window_pid(bar);
            if pid==0 || pid!=window_pid(GetShellWindow()){return None;}
            let ui:IUIAutomation=CoCreateInstance(&CUIAutomation8,None,CLSCTX_INPROC_SERVER).ok()?;
            if let Ok(v)=ui.cast::<IUIAutomation2>(){let _=v.SetConnectionTimeout(650);let _=v.SetTransactionTimeout(650);}
            let rows=elements(&ui,bar)?;
            let mut candidate=None;
            for i in 0..rows.Length().ok()?.min(768) {
                let Ok(el)=rows.GetElement(i) else{continue};
                let class=el.CurrentClassName().map(|s|s.to_string()).unwrap_or_default();
                if !class.contains("TaskListButton") && class!="Taskbar.TaskListLabeledButtonAutomatedPeer" && class!="TaskListButton" {continue;}
                let Ok(text)=el.CurrentName() else {continue};
                let text=norm(&text.to_string());
                if !names.iter().any(|n|!n.is_empty() && text.strip_prefix(n).is_some_and(|rest|rest.is_empty()||rest.starts_with([',','，','\n',':','：']) || rest.starts_with(" - ") || rest.trim_start().starts_with(|c:char|c.is_ascii_digit()))){continue;}
                if candidate.is_some(){return None;}
                candidate=Some(el);
            }
            candidate?.cast::<IUIAutomationElement3>().ok()?.ShowContextMenu().ok()
        })();
        CoUninitialize();
        ok.is_some()
    }
}
