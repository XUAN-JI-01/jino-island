//! Resolve only windows belonging to the notifying client. Run on a worker on explicit click.
use crate::messenger::{self,Messenger,Unread};
use windows::{core::{Interface,HSTRING,VARIANT},Win32::{Foundation::{BOOL,HWND,LPARAM},System::Com::*,UI::{Accessibility::*,Shell::*,WindowsAndMessaging::*}}};

struct Search {client:Messenger, paths:Vec<String>, pid:u32, windows:Vec<HWND>}
unsafe extern "system" fn collect(hwnd:HWND,param:LPARAM)->BOOL {
    let s=&mut *(param.0 as *mut Search);
    if IsWindowVisible(hwnd).as_bool() && s.windows.len()<24 {
        let mut pid=0;GetWindowThreadProcessId(hwnd,Some(&mut pid));
        if (s.pid==0||pid==s.pid)&&messenger::windows::pid_matches(pid,&s.paths){
            s.windows.push(hwnd);
        }
    }
    BOOL(1)
}
unsafe fn show(hwnd:HWND)->bool{
    if IsIconic(hwnd).as_bool(){let _=ShowWindowAsync(hwnd,SW_RESTORE);}
    else if !IsWindowVisible(hwnd).as_bool(){let _=ShowWindowAsync(hwnd,SW_SHOW);}
    SetForegroundWindow(hwnd).as_bool()||GetForegroundWindow()==hwnd
}
unsafe fn select_chat(s:&Search,chat:&str)->bool{
    if chat.is_empty()||s.windows.is_empty(){return false;}
    if s.windows.iter().any(|w|messenger::windows::window_pid(*w)!=messenger::windows::window_pid(s.windows[0])) {return false;}
    let mut exact=Vec::new();
    for &w in &s.windows{
        let mut text=[0u16;512];let n=GetWindowTextW(w,&mut text);
        if n>0 && String::from_utf16_lossy(&text[..n as usize]).trim()==chat {exact.push(w);}
    }
    if exact.len()==1 {return show(exact[0]);}
    // List-item accessibility names are exposed by some WeChat/QQ/Feishu builds.
    // Restrict to one account and one exact, actionable conversation row.
    let Ok(uia):Result<IUIAutomation,_>=CoCreateInstance(&CUIAutomation,None,CLSCTX_INPROC_SERVER)else{return false};
    let Ok(filter)=uia.CreatePropertyCondition(UIA_ControlTypePropertyId,&VARIANT::from(UIA_ListItemControlTypeId.0))else{return false};
    let mut candidate=None;
    for &hwnd in &s.windows{
        let Ok(root)=uia.ElementFromHandle(hwnd)else{continue};
        let Ok(list)=root.FindAll(TreeScope_Descendants,&filter)else{continue};
        for i in 0..list.Length().unwrap_or(0).min(200) {
            let Ok(el)=list.GetElement(i)else{continue};
            let Ok(name)=el.CurrentName()else{continue};let label=name.to_string();
            let matches=if let Some(id)=chat.strip_prefix('\0'){
                el.CurrentAutomationId().is_ok_and(|key|key.to_string()==id)
            }else{label.lines().next().map(str::trim)==Some(chat)};
            if !matches{continue;}
            if candidate.is_some(){return false;}
            candidate=Some((hwnd,el));
        }
    }
    if let Some((hwnd,el))=candidate{
        if let Ok(sel)=el.GetCurrentPattern(UIA_SelectionItemPatternId).and_then(|p|p.cast::<IUIAutomationSelectionItemPattern>()){
            if sel.Select().is_ok(){return show(hwnd);}
        }
        if let Ok(action)=el.GetCurrentPattern(UIA_InvokePatternId).and_then(|p|p.cast::<IUIAutomationInvokePattern>()){
            if action.Invoke().is_ok(){return show(hwnd);}
        }
    }
    false
}
unsafe fn after_restore(s:&mut Search,chat:&str)->bool{
    if chat.is_empty(){return false;}
    for delay in [90,220,400]{
        std::thread::sleep(std::time::Duration::from_millis(delay));
        s.windows.clear();
        let _=EnumWindows(Some(collect),LPARAM(s as *mut Search as isize));
        if select_chat(s,chat){return true;}
    }
    false
}
pub(crate) fn process_identity(pid:u32)->Option<u64>{unsafe{
    use windows::core::Owned;
    use windows::Win32::System::Threading::{OpenProcess,PROCESS_QUERY_LIMITED_INFORMATION};
    if pid==0{return None;}
    let handle=Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,false,pid).ok()?);
    messenger::windows::process_started(*handle)
}}

// Only main windows may be shown when the user clicks an application-only notification.
// A toast renderer, tray host, popup or utility window is never itself a candidate.
unsafe extern "system" fn collect_main(hwnd:HWND,param:LPARAM)->BOOL {
    let s=&mut *(param.0 as *mut Search);
    let pid=messenger::windows::window_pid(hwnd);
    if (s.pid==0||pid==s.pid) && GetWindow(hwnd,GW_OWNER).is_err()
        && messenger::windows::client_main_frame(s.client,&messenger::windows::class_name(hwnd),GetWindowLongW(hwnd,GWL_STYLE) as u32,GetWindowLongW(hwnd,GWL_EXSTYLE) as u32)
        && messenger::windows::pid_matches(pid,&s.paths){s.windows.push(hwnd);}
    BOOL(1)
}

fn valid_app_id(id:&str)->bool{
    !id.trim().is_empty() && id.len()<512 && !id.chars().any(|c|c.is_control()||matches!(c,'/'|'\\'|':'|'"'|'?'|'*'|'<'|'>'|'|'))
}
unsafe fn activate_id(id:&str)->bool{
    if !valid_app_id(id){return false;}
    if let Ok(manager)=CoCreateInstance::<_,IApplicationActivationManager>(&ApplicationActivationManager,None,CLSCTX_INPROC_SERVER){
        if manager.ActivateApplication(&HSTRING::from(id),None,AO_NONE).is_ok(){return true;}
    }
    // AppsFolder also resolves Win32 start-menu registrations that the packaged-app
    // activation manager does not activate. Pass a shell item, never a command line.
    let item=HSTRING::from(format!(r"shell:AppsFolder\{id}"));
    let mut pidl=std::ptr::null_mut();
    if SHParseDisplayName(&item,None,&mut pidl,0,None).is_err()||pidl.is_null(){return false;}
    let mut args=SHELLEXECUTEINFOW{cbSize:std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask:SEE_MASK_IDLIST|SEE_MASK_FLAG_NO_UI,lpIDList:pidl.cast(),nShow:SW_SHOWNORMAL.0,..Default::default()};
    let result=ShellExecuteExW(&mut args).is_ok();
    CoTaskMemFree(Some(pidl.cast()));result
}

fn launch_installed(client:Messenger,paths:&[String])->bool{
    use std::path::{Path,PathBuf};
    use windows::{core::PCWSTR,Win32::System::Registry::{HKEY_CURRENT_USER,HKEY_LOCAL_MACHINE}};
    let adapter=client.adapter();
    let mut candidates:Vec<PathBuf>=paths.iter().map(PathBuf::from).filter(|p|p.is_absolute()).collect();
    for name in adapter.process_names {
        let key=HSTRING::from(format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{name}"));
        for root in [HKEY_CURRENT_USER,HKEY_LOCAL_MACHINE]{
            if let Some(path)=messenger::windows::registry_string(root,PCWSTR(key.as_ptr()),PCWSTR::null()){
                candidates.push(PathBuf::from(path.trim().trim_matches('"')));
            }
        }
    }
    let folders:&[&str]=match client{
        Messenger::Wechat=>&[r"Tencent\Weixin\Weixin.exe",r"Tencent\WeChat\WeChat.exe"],
        Messenger::Qq=>&[r"Tencent\QQNT\QQ.exe",r"Tencent\QQ\Bin\QQ.exe"],
        Messenger::WeCom=>&[r"WXWork\WXWork.exe",r"Tencent\WXWork\WXWork.exe"],
        Messenger::Feishu=>&[r"Feishu\Feishu.exe",r"Lark\Lark.exe"],
        Messenger::DingTalk=>&[r"DingDing\DingTalk.exe",r"DingTalk\DingTalk.exe"],
    };
    for var in ["ProgramFiles","ProgramFiles(x86)","LOCALAPPDATA"]{
        if let Some(root)=std::env::var_os(var){candidates.extend(folders.iter().map(|p|Path::new(&root).join(p)));}
    }
    let mut visited=std::collections::HashSet::new();
    candidates.into_iter().any(|p|{
        if !p.is_absolute() || !p.is_file(){return false;}
        let Ok(path)=p.canonicalize()else{return false;};
        if !visited.insert(path.clone()) || !path.file_name().is_some_and(|file|adapter.process_names.iter().any(|name|file.eq_ignore_ascii_case(name))){return false;}
        let Some(_lock)=messenger::trust::lock_signed_executable(&path,|signer|{
            let signer=signer.to_lowercase();adapter.publishers.iter().any(|name|signer.contains(name))
        })else{return false;};
        std::process::Command::new(&path).current_dir(path.parent().unwrap()).spawn().is_ok()
    })
}
fn same_instance(pid:u32,original:Option<u64>,current:Option<u64>)->bool{
    pid!=0 && original.is_some() && current==original
}
pub(crate) fn open(app_id:&str,client:Option<Messenger>,target:Option<Unread>,original:Option<u64>,chat:&str)->String {unsafe{
    if CoInitializeEx(None,COINIT_MULTITHREADED).is_err(){return "Windows 暂时无法打开来源应用".into();}
    struct Apartment;impl Drop for Apartment{fn drop(&mut self){unsafe{CoUninitialize();}}}
    let _apartment=Apartment;
    if let Some(client)=client{
        let pid=target.map_or(0,|u|u.pid);
        let verified=same_instance(pid,original,process_identity(pid));
        let mut s=Search{client,paths:messenger::windows::client_paths(client),pid:if verified{pid}else{0},windows:Vec::new()};
        if verified {
            let _=EnumWindows(Some(collect),LPARAM(&mut s as *mut Search as isize));
            if select_chat(&s,chat){return "已定位到原会话".into();}
        }
        if let Some(u)=target.filter(|_|verified){
            if messenger::windows::open_unread_with_paths(u,&s.paths).is_ok(){
                if after_restore(&mut s,chat){return "已定位到原会话".into();}
                return format!("已打开{}，请在应用内选择会话",s.client.name());
            }
        }
        s.windows.clear();
        let _=EnumWindows(Some(collect_main),LPARAM(&mut s as *mut Search as isize));
        if let [hwnd]=s.windows.as_slice(){
            let hwnd=*hwnd;
            let accounts=client.adapter().native.accounts.and_then(|list|list(&s.paths));
            let unique=pid==0 && accounts.as_ref().is_some_and(|items|items.len()==1 && items[0].unread.pid==messenger::windows::window_pid(hwnd));
            s.pid=messenger::windows::window_pid(hwnd);
            if show(hwnd) {
                if (verified||unique) && after_restore(&mut s,chat){return "已定位到原会话".into();}
                return format!("已打开{}，请在应用内选择会话",client.name());
            }
        }
        if activate_id(app_id)||launch_installed(client,&s.paths){
            if verified && after_restore(&mut s,chat){return "已定位到原会话".into();}
            return format!("已请求打开{}，请在客户端选择会话",client.name());
        }
        return format!("未能唤起{}，请确认客户端已安装并可从开始菜单打开",client.name());
    }
    if activate_id(app_id){return "已请求打开来源应用".into();}
    "Windows 未找到这条通知对应的应用入口".into()
}}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capsule_desk_activation_handles_tray_only_and_stale_identity(){unsafe{
        use windows::{core::w,Win32::{Foundation::HINSTANCE,System::LibraryLoader::GetModuleHandleW}};
        assert!(!same_instance(45,Some(1),Some(2)));assert!(!same_instance(0,None,None));
        assert!(same_instance(45,Some(8),Some(8)));
        assert!(valid_app_id("Tencent.Weixin"));assert!(valid_app_id("Bundle_a90!App"));
        assert!(!valid_app_id(r"C:\temp\other.exe"));assert!(!valid_app_id("shell:AppsFolder"));
        let instance=HINSTANCE(GetModuleHandleW(None).unwrap().0);
        let class=w!("QtDabaiTrayFixtureQWindowIcon");
        unsafe extern "system" fn fixture_proc(h:HWND,msg:u32,w:windows::Win32::Foundation::WPARAM,l:LPARAM)->windows::Win32::Foundation::LRESULT{DefWindowProcW(h,msg,w,l)}
        let wc=WNDCLASSW{hInstance:instance,lpszClassName:class,lpfnWndProc:Some(fixture_proc),..Default::default()};
        assert_ne!(RegisterClassW(&wc),0);
        let hwnd=CreateWindowExW(WINDOW_EX_STYLE(0),class,w!("Fixture"),WS_OVERLAPPEDWINDOW,0,0,400,350,None,None,instance,None).unwrap();
        let path=std::env::current_exe().unwrap().canonicalize().unwrap();
        let mut s=Search{client:Messenger::Wechat,paths:vec![messenger::windows::normalized(&path.to_string_lossy())],pid:std::process::id(),windows:Vec::new()};
        let _=collect(hwnd,LPARAM(&mut s as *mut Search as isize));assert!(s.windows.is_empty());
        let _=collect_main(hwnd,LPARAM(&mut s as *mut Search as isize));assert_eq!(s.windows,[hwnd]);
        let _=DestroyWindow(hwnd);let _=UnregisterClassW(class,instance);
    }}
}
