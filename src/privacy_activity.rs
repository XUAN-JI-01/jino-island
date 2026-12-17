//! Aggregate the three Windows privacy indicators. No device is opened and no application
//! names or access history leave this worker.
use std::sync::{Arc,atomic::{AtomicBool,AtomicU8,Ordering}};

pub(crate) const CAMERA:u8=1;
pub(crate) const MICROPHONE:u8=2;
pub(crate) const LOCATION:u8=4;
pub(crate) const MUTE_KNOWN:u8=8;
pub(crate) const MUTED:u8=16;

#[derive(Default)]
pub(crate) struct Watch {
    pub bits:Arc<AtomicU8>,
    pub(crate) intro: crate::activity_indicators::Intro,
    stop:Option<Arc<AtomicBool>>,
    mask:u8,
}
impl Watch {
    pub fn enabled(&mut self,mask:u8,ctx:&eframe::egui::Context) {
        if mask!=self.mask || mask==0 {
            if let Some(stop)=self.stop.take(){stop.store(true,Ordering::Release);}
            self.bits.store(0,Ordering::Release);
            self.mask=mask;
            if mask==0{return;}
        }
        #[cfg(all(windows,not(test)))]
        if self.stop.is_none() {
            let stop=Arc::new(AtomicBool::new(false));
            self.bits=Arc::new(AtomicU8::new(0));
            let args=(stop.clone(),self.bits.clone(),ctx.clone(),mask);
            if std::thread::Builder::new().name("privacy-indicators".into()).spawn(move||native::run(args)).is_ok() {
                self.stop=Some(stop);
            }
        }
        let _=ctx;
    }
}
impl Drop for Watch {
    fn drop(&mut self){if let Some(stop)=&self.stop{stop.store(true,Ordering::Release);}}
}

fn active(start:Option<u64>,stop:Option<u64>,boot:u64,now:u64)->bool {
    // A few desktop clients leave their previous stop timestamp in place until closing.
    start.is_some_and(|t|t!=0 && t>=boot.saturating_sub(20_000_000) && t<=now &&
        stop.map_or_else(||now-t<50_000_000,|end|end<t))
}
#[cfg(windows)]
mod native {
    use super::*;
    use std::time::{Duration,Instant,SystemTime,UNIX_EPOCH};
    use windows::{core::{w,HSTRING,PCWSTR,PWSTR},Win32::{
        Foundation::{CloseHandle,ERROR_SUCCESS,HANDLE,WAIT_OBJECT_0},
        System::{Registry::*,SystemInformation::GetTickCount64,Threading::{CreateEventW,WaitForSingleObject}},
    }};
    struct Key(HKEY);
    impl Drop for Key {fn drop(&mut self){unsafe{let _=RegCloseKey(self.0);}}}
    struct Event(HANDLE);
    impl Drop for Event {fn drop(&mut self){unsafe{let _=CloseHandle(self.0);}}}
    fn key(root:HKEY,name:PCWSTR)->Option<Key>{unsafe{
        let mut child=HKEY::default();
        (RegOpenKeyExW(root,name,0,KEY_READ,&mut child)==ERROR_SUCCESS).then(||Key(child))
    }}
    fn qword(key:HKEY,name:PCWSTR)->Option<u64>{unsafe{
        let mut data=0u64;let mut bytes=8;
        (RegGetValueW(key,PCWSTR::null(),name,RRF_RT_REG_QWORD,None,Some((&mut data as *mut u64).cast()),Some(&mut bytes))==ERROR_SUCCESS && bytes==8).then_some(data)
    }}
    fn in_use(k:&Key,depth:u8,boot:u64,now:u64,location:bool)->bool {
        let start=qword(k.0,w!("LastUsedTimeStart"));
        let end=qword(k.0,w!("LastUsedTimeStop"));
        if active(start,end,boot,now) || location && start.is_some_and(|s|s>=boot && s<=now) &&
            end.is_some_and(|e|e>0 && e<=now && now-e<50_000_000){return true;}
        if depth==0{return false;}
        // Package IDs and the individual entries underneath NonPackaged are at most two deep.
        let mut name=[0u16;256];
        for index in 0.. {
            let mut len=name.len() as u32;
            if unsafe{RegEnumKeyExW(k.0,index,PWSTR(name.as_mut_ptr()),&mut len,None,PWSTR::null(),None,None)}!=ERROR_SUCCESS{break;}
            name[len as usize]=0;
            if key(k.0,PCWSTR(name.as_ptr())).is_some_and(|child|in_use(&child,depth-1,boot,now,location)){return true;}
        }
        false
    }
    fn snapshot(root:&Key,mask:u8)->u8{
        let now=116444736000000000u64 + SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos() as u64/100;
        let boot=now.saturating_sub(unsafe{GetTickCount64()}.saturating_mul(10_000));
        [(w!("webcam"),CAMERA),(w!("microphone"),MICROPHONE),(w!("location"),LOCATION)].into_iter()
            .filter(|(name,flag)|mask&flag!=0 && key(root.0,*name).is_some_and(|k|in_use(&k,4,boot,now,*flag==LOCATION)))
            .fold(0,|bits,(_,flag)|bits|flag)
    }
    pub(super) fn run((stop,bits,ctx,mask):(Arc<AtomicBool>,Arc<AtomicU8>,eframe::egui::Context,u8)){
        use windows::Win32::System::Com::{CoInitializeEx,CoUninitialize,COINIT_MULTITHREADED};
        let com=unsafe{CoInitializeEx(None,COINIT_MULTITHREADED)}.is_ok();
        let sensor=(com && mask&CAMERA!=0).then(super::devices::Camera::start).flatten();
        let path=HSTRING::from(r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore");
        let event=unsafe{CreateEventW(None,false,false,None)}.ok().map(Event);
        let mut root=None;
        let machine=key(HKEY_LOCAL_MACHINE,PCWSTR(path.as_ptr()));
        let mut due=Instant::now();
        let mut armed=false;
        while !stop.load(Ordering::Acquire) {
            if Instant::now()>=due {
                if root.is_none(){root=key(HKEY_CURRENT_USER,PCWSTR(path.as_ptr()));}
                if !armed {
                    if let (Some(k),Some(ev))=(&root,&event){
                        armed=unsafe{RegNotifyChangeKeyValue(k.0,true,REG_NOTIFY_CHANGE_NAME|REG_NOTIFY_CHANGE_LAST_SET,ev.0,true)}==ERROR_SUCCESS;
                    }
                }
                let mut next=root.as_ref().map_or(0,|k|snapshot(k,mask)) | machine.as_ref().map_or(0,|k|snapshot(k,mask));
                if sensor.as_ref().is_some_and(|s|s.streaming()){next|=CAMERA;}
                if com && mask&MICROPHONE!=0 {next|=super::devices::microphone_activity();}
                if bits.swap(next,Ordering::AcqRel)!=next{ctx.request_repaint();}
                if !armed{root=None;}
                due=Instant::now()+Duration::from_secs(2);
            }
            if let Some(ev)=event.as_ref().filter(|_|armed) {
                if unsafe{WaitForSingleObject(ev.0,1000)}==WAIT_OBJECT_0{
                    armed=false;due=Instant::now();
                }
            }else{std::thread::sleep(Duration::from_secs(1));}
        }
        drop(sensor); if com {unsafe{CoUninitialize();}}
    }
}
#[cfg(windows)]
#[path="privacy_devices.rs"]
mod devices;
#[cfg(test)]
#[test]
fn capsule_desk_privacy_uses_current_access_only(){
    let boot=100_000_000;let now=200_000_000;
    assert!(active(Some(150_000_000),Some(0),boot,now));
    assert!(active(Some(now-1),None,boot,now));
    assert!(active(Some(now-10),Some(now-100),boot,now));
    for (start,stop) in [(None,None),(Some(0),Some(0)),(Some(2),Some(0)),(Some(now+1),Some(0)),(Some(boot+1),None),(Some(150_000_000),Some(now))]{
        assert!(!active(start,stop,boot,now));
    }
}
