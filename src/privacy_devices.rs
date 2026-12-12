use std::sync::{atomic::{AtomicBool, Ordering}, Arc, OnceLock};
use windows::core::{implement, s, w, Interface, HRESULT};
use windows::Win32::Media::{Audio::*, MediaFoundation::*};
use windows::Win32::System::{Com::*, LibraryLoader::*};

/// Use only the mixer state of endpoints with an active session. Never open
/// an audio stream. An unknown mute state must not be treated as unmuted.
pub(super) fn microphone_activity() -> u8 {
    use super::{MICROPHONE, MUTED, MUTE_KNOWN};
    unsafe {
        let Ok(enumerator) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER) else { return 0 };
        let Ok(endpoints) = enumerator.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) else { return 0 };
        let mut active = false;
        let mut all_muted = true;
        for i in 0..endpoints.GetCount().unwrap_or(0) {
            let Ok(device) = endpoints.Item(i) else { continue };
            let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { continue };
            let Ok(sessions) = manager.GetSessionEnumerator() else { continue };
            if !(0..sessions.GetCount().unwrap_or(0)).any(|j|
                sessions.GetSession(j).and_then(|s| s.GetState()).is_ok_and(|s| s == AudioSessionStateActive)) { continue; }
            active = true;
            match device.Activate::<Endpoints::IAudioEndpointVolume>(CLSCTX_ALL, None)
                .and_then(|endpoint| endpoint.GetMute()) {
                Ok(value) if !value.as_bool() => return MICROPHONE | MUTE_KNOWN,
                Err(_) => all_muted = false,
                _ => {}
            }
        }
        if !active { 0 } else if all_muted { MICROPHONE | MUTE_KNOWN | MUTED } else { MICROPHONE }
    }
}

#[implement(IMFSensorActivitiesReportCallback)]
struct CameraObserver(Arc<AtomicBool>);
impl IMFSensorActivitiesReportCallback_Impl for CameraObserver_Impl {
    fn OnActivitiesReport(&self, report: Option<&IMFSensorActivitiesReport>) -> windows::core::Result<()> {
        let Some(report) = report else { return Ok(()) };
        let streaming = unsafe {
            (0..report.GetCount()?).any(|i| {
                let Ok(device) = report.GetActivityReport(i) else { return false };
                (0..device.GetProcessCount().unwrap_or(0)).any(|j|
                    device.GetProcessActivity(j).and_then(|p| p.GetStreamingState()).is_ok_and(|on| on.as_bool()))
            })
        };
        self.0.store(streaming, Ordering::Release);
        Ok(())
    }
}

pub(super) struct Camera {
    monitor: IMFSensorActivityMonitor,
    active: Arc<AtomicBool>,
    _foundation: Foundation,
}
struct Foundation(unsafe extern "system" fn() -> HRESULT);
impl Foundation {
    fn start() -> Option<Self> {
        type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
        type Shutdown = unsafe extern "system" fn() -> HRESULT;
        static API: OnceLock<Option<(Startup, Shutdown)>> = OnceLock::new();
        let (start, stop) = (*API.get_or_init(|| unsafe {
            let dll = LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            Some((std::mem::transmute::<_, Startup>(GetProcAddress(dll,s!("MFStartup"))?),
                  std::mem::transmute::<_, Shutdown>(GetProcAddress(dll,s!("MFShutdown"))?)))
        }))?;
        unsafe { start(MF_VERSION, MFSTARTUP_LITE) }.ok().ok()?;
        Some(Self(stop))
    }
}
impl Drop for Foundation {
    fn drop(&mut self) { let _ = unsafe { (self.0)() }; }
}
impl Camera {
    pub(super) fn start() -> Option<Self> {
        // Windows N can omit this component. Resolve the system DLL once for the process.
        type Create = unsafe extern "system" fn(*mut std::ffi::c_void, *mut *mut std::ffi::c_void) -> HRESULT;
        static FACTORY: OnceLock<Option<Create>> = OnceLock::new();
        let factory = (*FACTORY.get_or_init(|| unsafe {
            let dll = LoadLibraryExW(w!("mfsensorgroup.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let address = GetProcAddress(dll, s!("MFCreateSensorActivityMonitor"))?;
            Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Create>(address))
        }))?;
        let foundation = Foundation::start()?;
        let active = Arc::new(AtomicBool::new(false));
        let callback: IMFSensorActivitiesReportCallback = CameraObserver(active.clone()).into();
        let monitor = unsafe {
            let mut raw = std::ptr::null_mut();
            factory(callback.as_raw(), &mut raw).ok().ok()?;
            if raw.is_null() { return None; }
            IMFSensorActivityMonitor::from_raw(raw)
        };
        unsafe { monitor.Start() }.ok()?;
        Some(Self { monitor, active, _foundation: foundation })
    }
    pub(super) fn streaming(&self) -> bool { self.active.load(Ordering::Acquire) }
}
impl Drop for Camera {
    fn drop(&mut self) { let _ = unsafe { self.monitor.Stop() }; }
}

#[cfg(test)]
#[test]
#[ignore="requires Windows Media Foundation camera activity reporting"]
fn passive_camera_observer_subscribes_and_stops() {
    unsafe { CoInitializeEx(None,COINIT_MULTITHREADED) }.ok().unwrap();
    let observer=Camera::start().expect("Windows camera activity reporting is unavailable");
    let _=observer.streaming();
    let _=microphone_activity();
    drop(observer);
    unsafe { CoUninitialize(); }
}
