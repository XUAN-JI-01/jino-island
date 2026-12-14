//! Player-scoped output volume via Windows Core Audio. A slow driver never stalls the media poller.
use std::{
    sync::{mpsc, Mutex},
    time::{Duration, Instant},
};
type Volume = (u32, bool);
type Job = Box<dyn FnOnce() + Send>;
static QUEUE: Mutex<Option<mpsc::SyncSender<Job>>> = Mutex::new(None);

fn submit(mut job: Job) -> bool {
    let mut queue = QUEUE.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(tx) = queue.as_ref() {
        match tx.try_send(job) {
            Ok(()) => return true,
            Err(mpsc::TrySendError::Full(_)) => return false,
            Err(mpsc::TrySendError::Disconnected(rejected)) => job = rejected,
        }
    }
    let (tx, rx) = mpsc::sync_channel::<Job>(2);
    if tx.try_send(job).is_err() {
        return false;
    }
    if crate::resources::VOLUME
        .spawn(move || {
            loop {
                match rx.recv_timeout(Duration::from_secs(15)) {
                    Ok(job) => job(),
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        let mut queue = QUEUE.lock().unwrap_or_else(|p| p.into_inner());
                        // A sender may have raced the timeout. Acknowledge the last job before retiring.
                        match rx.try_recv() {
                            Ok(job) => {
                                drop(queue);
                                job();
                            }
                            Err(_) => {
                                *queue = None;
                                return;
                            }
                        }
                    }
                }
            }
        })
        .is_none()
    {
        return false;
    }
    *queue = Some(tx);
    true
}

fn run(operation: impl FnOnce(Instant) -> bool + Send + 'static) -> bool {
    let expires = Instant::now() + Duration::from_secs(2);
    let (reply, result) = mpsc::sync_channel(1);
    if !submit(Box::new(move || {
        let value = Instant::now() < expires && operation(expires);
        let _ = reply.send(value);
    })) {
        return false;
    }
    result
        .recv_timeout(expires.saturating_duration_since(Instant::now()))
        .unwrap_or(false)
}

#[derive(Default)]
pub(crate) struct Reader {
    source: String,
    next: Option<Instant>,
    pending: Option<mpsc::Receiver<(Option<Volume>, Option<Instant>)>>,
    sound: Option<Instant>,
    value: Option<Volume>,
}

impl Reader {
    #[cfg(windows)]
    pub(crate) fn recent_sound(&self, now: Instant) -> bool {
        self.sound.is_some_and(|at| now.saturating_duration_since(at) < Duration::from_millis(2300))
    }

    pub fn poll(&mut self, source: &str, check_sound: bool) -> Option<Volume> {
        if self.source != source {
            *self = Self {
                source: source.to_owned(),
                ..Default::default()
            };
        }
        if source.is_empty() {
            return None;
        }
        if let Some(pending) = &self.pending {
            match pending.try_recv() {
                Ok((value, sound)) => {
                    self.value = value;
                    if sound.is_some() { self.sound = sound; }
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.pending = None,
                Err(mpsc::TryRecvError::Empty) => return self.value,
            }
        }
        let now = Instant::now();
        if self.next.is_none_or(|next| now >= next) {
            let target = source.to_owned();
            let (result, inbox) = mpsc::sync_channel(1);
            if submit(Box::new(move || {
                #[cfg(windows)]
                let sample = mixer::sample(&target, check_sound);
                #[cfg(not(windows))]
                let sample = (read(&target), None);
                let _ = result.send(sample);
            })) {
                self.pending = Some(inbox);
            }
            self.next = Some(now + Duration::from_millis(500));
        }
        self.value
    }
}

fn executable(source: &str) -> Option<String> {
    let name = source.to_ascii_lowercase();
    let known = match name.as_str() {
        "tencent.qqmusic" | "qqmusic" => "qqmusic.exe",
        "cloudmusic" | "netease cloud music" | "网易云音乐" => "cloudmusic.exe",
        "spotify" => "spotify.exe",
        "kugou" => "kugou.exe",
        "汽水音乐" => "sodamusic.exe",
        _ if name.ends_with(".exe") && name.len() > 4 && !name.contains(['/', '\\']) => {
            return Some(name)
        }
        _ => return None,
    };
    Some(known.into())
}

#[cfg(windows)]
mod mixer {
    use super::*;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::{
        core::{Interface, PWSTR},
        Win32::{
            Foundation::HANDLE,
            Media::Audio::{
                eRender, AudioSessionStateExpired, IAudioSessionControl2, IAudioSessionManager2,
                IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
            },
            Storage::Packaging::Appx::GetApplicationUserModelId,
            System::{
                Com::{
                    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL,
                    COINIT_MULTITHREADED,
                },
                Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
            },
        },
    };

    struct AudioApartment {
        devices: Option<IMMDeviceEnumerator>,
        initialized: bool,
    }
    impl AudioApartment {
        fn new() -> Self {
            unsafe {
                let initialized = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
                Self {
                    initialized,
                    devices: CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok(),
                }
            }
        }
    }
    impl Drop for AudioApartment {
        fn drop(&mut self) {
            self.devices.take();
            if self.initialized {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }
    thread_local! { static AUDIO: AudioApartment = AudioApartment::new(); }

    fn matches(pid: u32, image: Option<&str>, identity: &str) -> bool {
        if pid == 0 {
            return false;
        }
        if let Some(name) = image {
            if name == "kwmusic.exe" && crate::smtc::player_process::image_is(pid, "KwService.exe")
            {
                return crate::smtc::player_process::child_of(pid, "KwMusic.exe");
            }
            return crate::smtc::player_process::image_is(pid, name);
        }
        if !identity.contains('!') {
            return false;
        }
        unsafe {
            let Ok(raw) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                return false;
            };
            let handle = OwnedHandle::from_raw_handle(raw.0);
            let mut name = [0u16; 512];
            let mut count = name.len() as u32;
            if GetApplicationUserModelId(
                HANDLE(handle.as_raw_handle()),
                &mut count,
                PWSTR(name.as_mut_ptr()),
            )
            .is_err()
            {
                return false;
            }
            name.get(..(count as usize).saturating_sub(1))
                .is_some_and(|text| String::from_utf16_lossy(text).eq_ignore_ascii_case(identity))
        }
    }

    fn visit(source: &str, mut action: impl FnMut(&ISimpleAudioVolume, &windows::Win32::Media::Audio::IAudioSessionControl)) {
        let image = executable(source);
        if image.is_none() && !source.contains('!') {
            return;
        }
        AUDIO.with(|audio| unsafe {
            let Some(devices) = audio.devices.as_ref() else {
                return;
            };
            let Ok(outputs) = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
                return;
            };
            for output in 0..outputs.GetCount().unwrap_or(0) {
                let Ok(sessions) = outputs
                    .Item(output)
                    .and_then(|dev| dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None))
                    .and_then(|manager| manager.GetSessionEnumerator())
                else {
                    continue;
                };
                for index in 0..sessions.GetCount().unwrap_or(0) {
                    let Ok(session) = sessions.GetSession(index) else {
                        continue;
                    };
                    if session.GetState().ok() == Some(AudioSessionStateExpired) {
                        continue;
                    }
                    let pid = session
                        .cast::<IAudioSessionControl2>()
                        .and_then(|control| control.GetProcessId());
                    if pid.is_ok_and(|pid| matches(pid, image.as_deref(), source)) {
                        if let Ok(volume) = session.cast::<ISimpleAudioVolume>() {
                            action(&volume, &session);
                        }
                    }
                }
            }
        });
    }

    pub fn read(source: &str) -> Option<Volume> {
        sample(source, false).0
    }

    // The per-player endpoint exposes a level, never audio samples. Reuse the
    // existing mixer walk and worker so slow audio drivers cannot stall the UI.
    pub(super) fn sample(source: &str, check_sound: bool) -> (Option<Volume>, Option<Instant>) {
        use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
        let mut combined: Option<Volume> = None;
        let mut sound = None;
        visit(source, |session, control| unsafe {
            if check_sound {
                let active = match control.cast::<IAudioMeterInformation>()
                    .and_then(|meter| meter.GetPeakValue()) {
                    Ok(v) => v.is_finite() && v > 0.0001,
                    Err(_) => executable(source).as_deref() == Some("cloudmusic.exe")
                        && control.GetState().ok() == Some(windows::Win32::Media::Audio::AudioSessionStateActive),
                };
                if active { sound = Some(Instant::now()); }
            }
            if let (Ok(volume), Ok(muted)) = (session.GetMasterVolume(), session.GetMute()) {
                let level = (volume.clamp(0.0, 1.0) * 100.0).round() as u32;
                let (previous, all_muted) = combined.unwrap_or((0, true));
                combined = Some((previous.max(level), all_muted && muted.as_bool()));
            }
        });
        (combined, sound)
    }
    pub fn set_volume(source: &str, percent: u32) -> bool {
        set(source, Some(percent.min(100)), false)
    }
    pub fn set_mute(source: &str, mute: bool) -> bool {
        set(source, None, mute)
    }
    fn set(source: &str, percent: Option<u32>, mute: bool) -> bool {
        let source = source.to_owned();
        run(move |deadline| {
            let (mut found, mut success) = (false, true);
            visit(&source, |session, _| unsafe {
                found = true;
                if Instant::now() >= deadline {
                    success = false;
                    return;
                }
                if let Some(level) = percent {
                    if session
                        .SetMasterVolume(level as f32 / 100.0, std::ptr::null())
                        .is_err()
                    {
                        success = false;
                        return;
                    }
                }
                success &=
                    Instant::now() < deadline && session.SetMute(mute, std::ptr::null()).is_ok();
            });
            found && success
        })
    }
}
#[cfg(windows)]
pub use mixer::{read, set_mute, set_volume};
#[cfg(not(windows))]
pub fn read(_: &str) -> Option<Volume> {
    None
}
#[cfg(not(windows))]
pub fn set_mute(_: &str, _: bool) -> bool {
    false
}
#[cfg(not(windows))]
pub fn set_volume(_: &str, _: u32) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn player_names_require_an_exact_executable_or_packaged_identity() {
        for (source, exe) in [
            ("QQMusic.exe", "qqmusic.exe"),
            ("Tencent.QQMusic", "qqmusic.exe"),
            ("kugou", "kugou.exe"),
            ("汽水音乐", "sodamusic.exe"),
        ] {
            assert_eq!(executable(source).as_deref(), Some(exe));
        }
        for source in [
            "",
            "music",
            "QQMusic.exe.bak",
            r"C:\QQMusic.exe",
            "SpotifyAB.SpotifyMusic_123!Spotify",
        ] {
            assert_eq!(executable(source), None);
        }
    }
    #[test]
    fn stuck_audio_driver_does_not_block_song_sampling() {
        let (release, wait) = mpsc::channel::<()>();
        let (entered, started) = mpsc::channel();
        assert!(submit(Box::new(move || {
            let _ = entered.send(());
            let _ = wait.recv_timeout(Duration::from_secs(10));
        })));
        started.recv_timeout(Duration::from_secs(2)).unwrap();
        let mut reader = Reader::default();
        let start = Instant::now();
        for i in 0..20 {
            assert_eq!(reader.poll(&format!("daozai-stuck-{i}.exe"), true), None);
        }
        assert!(
            start.elapsed() < Duration::from_millis(200),
            "音量线程卡住时，采样线程不能跟着等待"
        );
        drop(release);
    }

    #[test]
    fn expired_write_is_discarded_when_the_worker_resumes() {
        let (release, wait) = mpsc::channel::<()>();
        assert!(submit(Box::new(move || {
            let _ = wait.recv_timeout(Duration::from_secs(10));
        })));
        let (ran, observed) = mpsc::channel();
        assert!(!run(move |_| {
            let _ = ran.send(());
            true
        }));
        drop(release);
        assert_eq!(
            observed.recv_timeout(Duration::from_secs(3)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
    }

    #[test]
    fn unknown_player_cannot_change_system_volume() {
        assert_eq!(read("daozai-missing-player.exe"), None);
        assert!(!set_volume("daozai-missing-player.exe", 100));
        assert!(!set_mute("", true));
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "需要本机音频输出设备；创建无声会话验证 Windows 混音器读写"]
    fn live_windows_sessions_change_together_without_changing_master_volume() {
        use windows::Win32::{
            Media::Audio::{
                eConsole, eRender, IAudioClient, IMMDeviceEnumerator, ISimpleAudioVolume,
                MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED,
            },
            System::Com::{
                CoCreateGuid, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL,
                COINIT_MULTITHREADED,
            },
        };
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .unwrap();
            let create = || {
                let client: IAudioClient = device.Activate(CLSCTX_ALL, None).unwrap();
                let format = client.GetMixFormat().unwrap();
                let guid = CoCreateGuid().unwrap();
                let result = client.Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    0,
                    1_000_000,
                    0,
                    format,
                    Some(&guid),
                );
                CoTaskMemFree(Some(format as _));
                result.unwrap();
                let volume: ISimpleAudioVolume = client.GetService().unwrap();
                (client, volume)
            };
            let (_first, a) = create();
            let (_second, b) = create();
            let source = std::env::current_exe()
                .unwrap()
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .to_owned();
            a.SetMasterVolume(0.31, std::ptr::null()).unwrap();
            b.SetMasterVolume(0.52, std::ptr::null()).unwrap();
            let before = crate::system::Snapshot::read().volume;
            assert_eq!(read(&source), Some((52, false)));
            assert!(set_volume(&source, 27));
            assert_eq!(read(&source), Some((27, false)));
            assert!((a.GetMasterVolume().unwrap() - 0.27).abs() < 0.001);
            assert!((b.GetMasterVolume().unwrap() - 0.27).abs() < 0.001);
            assert!(set_mute(&source, true));
            assert!(a.GetMute().unwrap().as_bool() && b.GetMute().unwrap().as_bool());
            assert!(set_volume(&source, 19));
            assert_eq!(read(&source), Some((19, false)));
            assert!(!set_volume("daozai-missing-player.exe", 100));
            assert_eq!(read(&source), Some((19, false)));
            assert!(set_volume(&source, 999));
            assert_eq!(read(&source), Some((100, false)));
            assert_eq!(
                crate::system::Snapshot::read().volume,
                before,
                "应用音量不能改变系统主音量或静音"
            );
            println!("双会话音量、静音、解除静音、边界和系统音量隔离验证通过");
        }
    }
}
