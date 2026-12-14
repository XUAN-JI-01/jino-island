use std::{
    cell::RefCell,
    sync::{
        mpsc::{self, Receiver, TrySendError},
        Mutex,
    },
    time::{Duration, Instant},
};
use windows::{
    core::{Result, PWSTR},
    Networking::Connectivity::{NetworkConnectivityLevel, NetworkInformation},
    Win32::{
        Media::Audio::{
            eConsole, eRender, Endpoints::IAudioEndpointVolume, IMMDevice, IMMDeviceEnumerator,
            MMDeviceEnumerator,
        },
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
                COINIT_APARTMENTTHREADED,
            },
            RemoteDesktop::*,
            SystemInformation::GetTickCount,
        },
        UI::Input::KeyboardAndMouse::{
            GetKeyState, GetLastInputInfo, LASTINPUTINFO, VK_CAPITAL, VK_NUMLOCK,
        },
    },
};

#[derive(Default, Clone, Copy, Debug, Eq, PartialEq)]
pub enum NetworkKind {
    Wifi,
    Ethernet,
    #[default]
    Other,
}
#[derive(Default, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub network: bool,
    pub network_kind: NetworkKind,
    pub audio_endpoint: Option<String>,
    pub volume: Option<(u32, bool)>,
    pub caps: bool,
    pub num_lock: bool,
}
#[derive(Clone, PartialEq, Eq)]
pub struct Observation {
    pub fullscreen: Option<crate::display_layout::Bounds>,
    pub game: bool,
    pub input: Option<crate::input::State>,
    pub system: Snapshot,
}

struct AudioThread {
    device: Option<IMMDeviceEnumerator>,
    initialized: bool,
}
impl Drop for AudioThread {
    fn drop(&mut self) {
        self.device.take();
        if self.initialized {
            unsafe { CoUninitialize() };
        }
    }
}
thread_local! {static ENDPOINTS:RefCell<AudioThread>=RefCell::new(AudioThread{device:None,initialized:unsafe{CoInitializeEx(None,COINIT_APARTMENTTHREADED).is_ok()}});}
fn speaker() -> Result<IMMDevice> {
    ENDPOINTS.with(|ctx| unsafe {
        let mut state = ctx.borrow_mut();
        if state.device.is_none() {
            state.device = Some(CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?);
        }
        let speaker = state
            .device
            .as_ref()
            .unwrap()
            .GetDefaultAudioEndpoint(eRender, eConsole);
        if speaker.is_err() {
            state.device.take();
        }
        speaker
    })
}
fn volume_control(device: &IMMDevice) -> Result<IAudioEndpointVolume> {
    unsafe { device.Activate(CLSCTX_ALL, None) }
}
pub fn set_volume(percent: u32) {
    if let Ok(ctrl) = speaker().and_then(|d| volume_control(&d)) {
        unsafe {
            let _ =
                ctrl.SetMasterVolumeLevelScalar(percent.min(100) as f32 * 0.01, std::ptr::null());
            let _ = ctrl.SetMute(false, std::ptr::null());
        }
    }
}
pub fn toggle_mute() -> Option<bool> {
    let ctrl = volume_control(&speaker().ok()?).ok()?;
    unsafe {
        let next = !ctrl.GetMute().ok()?.as_bool();
        ctrl.SetMute(next, std::ptr::null()).ok().map(|_| next)
    }
}
fn endpoint_name(device: &IMMDevice) -> Option<String> {
    unsafe {
        let name = device.GetId().ok()?;
        let id = name.to_string().ok();
        CoTaskMemFree(Some(name.0.cast()));
        id
    }
}
impl Snapshot {
    pub fn read() -> Self {
        let mut s = Self::default();
        if let Ok(device) = speaker() {
            s.audio_endpoint = endpoint_name(&device);
            s.volume = volume_control(&device).ok().and_then(|ctrl| unsafe {
                let gain = ctrl.GetMasterVolumeLevelScalar().ok()?;
                Some((
                    (gain.clamp(0., 1.) * 100.).round() as u32,
                    ctrl.GetMute().ok()?.as_bool(),
                ))
            });
        }
        if let Ok(profile) = NetworkInformation::GetInternetConnectionProfile() {
            s.network = profile.GetNetworkConnectivityLevel().ok()
                == Some(NetworkConnectivityLevel::InternetAccess);
            s.network_kind = if profile.IsWlanConnectionProfile().unwrap_or_default() {
                NetworkKind::Wifi
            } else if profile
                .NetworkAdapter()
                .and_then(|a| a.IanaInterfaceType())
                .ok()
                == Some(6)
            {
                NetworkKind::Ethernet
            } else {
                NetworkKind::Other
            };
        }
        unsafe {
            s.caps = GetKeyState(i32::from(VK_CAPITAL.0)) & 1 != 0;
            s.num_lock = GetKeyState(i32::from(VK_NUMLOCK.0)) & 1 != 0;
        }
        s
    }
    pub fn changes(&self, before: &Self) -> Vec<(String, String)> {
        let mut changes = vec![];
        if self.audio_endpoint == before.audio_endpoint && self.volume != before.volume {
            if let Some((gain, muted)) = self.volume {
                changes.push((
                    "系统音量".into(),
                    if muted {
                        "已静音".into()
                    } else {
                        format!("音量 {gain}%")
                    },
                ));
            }
        }
        for (label, old, new) in [
            ("大写锁定", before.caps, self.caps),
            ("小键盘锁定", before.num_lock, self.num_lock),
        ] {
            if old != new {
                changes.push((label.into(), if new { "已开启" } else { "已关闭" }.into()));
            }
        }
        if self.network != before.network
            || self.network && self.network_kind != before.network_kind
        {
            let (kind, state) = if self.network {
                (self.network_kind, "网络已连接")
            } else {
                (before.network_kind, "网络已断开")
            };
            let prefix = match kind {
                NetworkKind::Wifi => "Wi-Fi · ",
                NetworkKind::Ethernet => "以太网 · ",
                NetworkKind::Other => "",
            };
            changes.push(("网络连接".into(), format!("{prefix}{state}")));
        }
        changes
    }
}
pub fn screen_locked() -> bool {
    static LAST: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut sample = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, locked)) = *sample {
        if at.elapsed() < Duration::from_secs(2) {
            return locked;
        }
    }
    let locked = unsafe {
        let mut raw = PWSTR::null();
        let mut bytes = 0;
        let ok = WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut raw,
            &mut bytes,
        )
        .is_ok();
        let enough = bytes as usize >= std::mem::size_of::<WTSINFOEXW>();
        let value = ok && !raw.is_null() && enough && {
            let info = &*raw.0.cast::<WTSINFOEXW>();
            info.Level == 1
                && info.Data.WTSInfoExLevel1.SessionFlags == WTS_SESSIONSTATE_LOCK as i32
        };
        if !raw.is_null() {
            WTSFreeMemory(raw.0.cast());
        }
        value
    };
    *sample = Some((Instant::now(), locked));
    locked
}
pub fn idle_seconds() -> f64 {
    let mut last = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    unsafe {
        if GetLastInputInfo(&mut last).as_bool() {
            Duration::from_millis(u64::from(GetTickCount().wrapping_sub(last.dwTime))).as_secs_f64()
        } else {
            0.
        }
    }
}
pub fn observe(
    ctx: eframe::egui::Context,
    initial: Snapshot,
    keyboard: Option<crate::input::State>,
) -> Receiver<Observation> {
    let (updates, receiver) = mpsc::sync_channel(1);
    let _ = std::thread::Builder::new()
        .name("island-device-state".into())
        .spawn(move || {
            let mut state = Observation {
                system: initial,
                input: keyboard,
                fullscreen: None,
                game: false,
            };
            let mut published = None;
            let mut next_devices = Instant::now();
            let mut next_input = next_devices;
            loop {
                let now = Instant::now();
                if now >= next_devices {
                    state.system = Snapshot::read();
                    state.fullscreen = super::fullscreen();
                    use windows::Win32::UI::Shell::{SHQueryUserNotificationState,QUNS_RUNNING_D3D_FULL_SCREEN};
                    state.game = state.fullscreen.is_some() && unsafe { SHQueryUserNotificationState() }.is_ok_and(|s|s==QUNS_RUNNING_D3D_FULL_SCREEN);
                    next_devices = now + Duration::from_millis(500);
                }
                if crate::input::monitoring() {
                    let key = |input: crate::input::State| (input.context, input.layout);
                    if now >= next_input
                        || crate::input::switch_recent()
                        || crate::input::State::identity().map(key) != state.input.map(key)
                    {
                        state.input = crate::input::State::read();
                        next_input = now + Duration::from_secs(1);
                    }
                } else {
                    state.input = None;
                }
                if published.as_ref() != Some(&state) {
                    match updates.try_send(state.clone()) {
                        Ok(()) => {
                            published = Some(state.clone());
                            ctx.request_repaint();
                        }
                        Err(TrySendError::Disconnected(_)) => break,
                        Err(TrySendError::Full(_)) => {}
                    }
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
    receiver
}
