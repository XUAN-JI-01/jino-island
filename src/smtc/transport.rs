use super::{init_winrt, Duration};
use std::{
    collections::VecDeque,
    sync::{mpsc, Arc, Mutex},
    time::Instant,
};
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Transport {
    Toggle,
    Next,
    Prev,
    Seek(f64),
    SetVolume(u32),
    SetMute(bool),
}
impl Transport {
    fn continuous(self, other: Self) -> bool {
        matches!(
            (self, other),
            (Self::Seek(_), Self::Seek(_)) | (Self::SetVolume(_), Self::SetVolume(_))
        )
    }
    fn confirmed(self) -> bool {
        matches!(self, Self::Seek(_) | Self::SetVolume(_) | Self::SetMute(_))
    }
}
struct Command {
    action: Transport,
    source: String,
    when: Instant,
    ack: Option<mpsc::SyncSender<bool>>,
}
impl Command {
    fn finish(self, ok: bool, ctx: &eframe::egui::Context) {
        if let Some(reply) = self.ack {
            let _ = reply.try_send(ok);
            ctx.request_repaint();
        }
    }
}
#[derive(Default)]
struct Queue {
    items: VecDeque<Command>,
    draining: bool,
}
type Execute = Box<dyn Fn(Transport, &str) -> bool + Send>;
struct Controls {
    queue: Mutex<Queue>,
    run: Mutex<Execute>,
    ctx: eframe::egui::Context,
}
pub struct ControlWorker(Arc<Controls>);
impl ControlWorker {
    pub fn start(ctx: eframe::egui::Context) -> Option<Self> {
        Self::start_with(ctx, |action, source| match action {
            Transport::Seek(time) => seek(time, source),
            Transport::SetVolume(level) => crate::music_volume::set_volume(source, level),
            Transport::SetMute(flag) => crate::music_volume::set_mute(source, flag),
            _ => send_transport(action, source),
        })
    }
    pub(super) fn start_with(
        ctx: eframe::egui::Context,
        run: impl Fn(Transport, &str) -> bool + Send + 'static,
    ) -> Option<Self> {
        Some(Self(Arc::new(Controls {
            queue: Mutex::new(Queue::default()),
            run: Mutex::new(Box::new(run)),
            ctx,
        })))
    }
    pub fn submit(
        &self,
        action: Transport,
        source: String,
    ) -> Result<Option<mpsc::Receiver<bool>>, ()> {
        use std::sync::atomic::Ordering;
        let (ack, receiver) = if action.confirmed() || super::public_players::netease(&source) {
            let (tx, rx) = mpsc::sync_channel(1);
            (Some(tx), Some(rx))
        } else {
            (None, None)
        };
        let mut queue = self.0.queue.lock().map_err(|_| ())?;
        if queue
            .items
            .back()
            .is_some_and(|last| last.source == source && action.continuous(last.action))
        {
            if let Some(prior) = queue.items.pop_back() {
                prior.finish(false, &self.0.ctx);
            }
        }
        if queue.items.len() >= 8 {
            crate::resources::CONTROL_DROPPED.fetch_add(1, Ordering::Relaxed);
            return Err(());
        }
        if !queue.draining {
            let lease = crate::resources::CONTROL.acquire().ok_or(())?;
            let state = self.0.clone();
            std::thread::Builder::new()
                .name("capsule-media-controls".into())
                .spawn(move || {
                    let _apt = init_winrt();
                    let mut permit = Some(lease);
                    loop {
                        let command = {
                            let mut data = state.queue.lock().unwrap_or_else(|p| p.into_inner());
                            let Some(cmd) = data.items.pop_front() else {
                                drop(permit.take());
                                data.draining = false;
                                return;
                            };
                            cmd
                        };
                        let allowed = command.when.elapsed() <= Duration::from_secs(5);
                        let ok = if allowed {
                            let executor = state.run.lock().unwrap_or_else(|e| e.into_inner());
                            executor(command.action, &command.source)
                        } else {
                            crate::resources::CONTROL_DROPPED.fetch_add(1, Ordering::Relaxed);
                            false
                        };
                        command.finish(ok, &state.ctx);
                    }
                })
                .map_err(|_| ())?;
            queue.draining = true;
        }
        queue.items.push_back(Command {
            action,
            source,
            when: Instant::now(),
            ack,
        });
        Ok(receiver)
    }
}
pub(super) fn seek_arrived(current: f64, target: f64, elapsed: f64) -> bool {
    current.is_finite()
        && target.is_finite()
        && elapsed.is_finite()
        && (target - 3.0..=target + elapsed + 3.).contains(&current)
}
pub fn control(action: Transport, source: &str) {
    match action {
        Transport::Seek(s) => {
            let _ = seek(s, source);
        }
        Transport::SetVolume(n) => {
            let _ = crate::music_volume::set_volume(source, n);
        }
        Transport::SetMute(m) => {
            let _ = crate::music_volume::set_mute(source, m);
        }
        _ => {
            let _ = send_transport(action, source);
        }
    }
}
#[cfg(not(windows))]
fn send_transport(_: Transport, _: &str) -> bool {
    false
}
#[cfg(not(windows))]
pub fn seek(_: f64, _: &str) -> bool {
    false
}
#[cfg(windows)]
fn send_transport(action: Transport, source: &str) -> bool {
    let _apt = init_winrt();
    let cloud = super::public_players::netease(source);
    if let Some(s) = super::sessions::session_by_id(source) {
        use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;
        let info = s.GetPlaybackInfo().ok();
        let buttons = info.as_ref().and_then(|i| i.Controls().ok());
        let state = info.as_ref().and_then(|i| i.PlaybackStatus().ok());
        let separate = cloud && buttons.as_ref().is_some_and(|b|
            !b.IsPlayPauseToggleEnabled().unwrap_or(false));
        if cloud && buttons.as_ref().is_none_or(|b|
            !b.IsPlayPauseToggleEnabled().unwrap_or(false)
                && !b.IsPlayEnabled().unwrap_or(false) && !b.IsPauseEnabled().unwrap_or(false)
                && !b.IsNextEnabled().unwrap_or(false) && !b.IsPreviousEnabled().unwrap_or(false))
        {
            return cloud_window_command(action, source);
        }
        let result = super::media_result(|| match action {
            Transport::Toggle if separate && state == Some(Status::Playing)
                && buttons.as_ref().is_some_and(|b| b.IsPauseEnabled().unwrap_or(false))
                => s.TryPauseAsync(),
            Transport::Toggle if separate && matches!(state, Some(Status::Paused | Status::Stopped))
                && buttons.as_ref().is_some_and(|b| b.IsPlayEnabled().unwrap_or(false))
                => s.TryPlayAsync(),
            Transport::Toggle => s.TryTogglePlayPauseAsync(),
            Transport::Next => s.TrySkipNextAsync(),
            Transport::Prev => s.TrySkipPreviousAsync(),
            _ => unreachable!(),
        });
        // A timeout can mean the command already took effect. Never double-toggle.
        if !cloud || result != Some(false) { return result == Some(true); }
    }
    cloud && cloud_window_command(action, source)
}

#[cfg(windows)]
fn cloud_window_command(action: Transport, source: &str) -> bool {
    use windows::{
        Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager,
        Win32::{Foundation::{LPARAM, WPARAM}, UI::WindowsAndMessaging::*},
    };
    let code = match action {
        Transport::Toggle => 14, // APPCOMMAND_MEDIA_PLAY_PAUSE
        Transport::Next => 11,   // APPCOMMAND_MEDIA_NEXTTRACK
        Transport::Prev => 12,   // APPCOMMAND_MEDIA_PREVIOUSTRACK
        _ => return false,
    };
    let Some(hwnd) = super::public_players::player_window(source) else { return false };
    let verified = || unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        super::player_process::image_is(pid, "cloudmusic.exe")
    };
    if !verified() { return false; }
    if let Some(sent) = super::netease::invoke_transport(hwnd, action) {
        return sent;
    }
    // DefWindowProc can forward an unhandled command to the shell. Do not
    // risk controlling another player when the session list is ambiguous.
    let Some(list) = super::media_result(Manager::RequestAsync)
        .and_then(|api| api.GetSessions().ok()) else { return false };
    let Ok(count) = list.Size() else { return false };
    let only = (count == 1).then(|| list.GetAt(0).and_then(|s| s.SourceAppUserModelId())
        .ok().map(|id| id.to_string())).flatten();
    if !unambiguous_window_target(count, only.as_deref()) || !verified() { return false; }
    unsafe {
        SendMessageTimeoutW(hwnd, WM_APPCOMMAND, WPARAM(hwnd.0 as usize),
            LPARAM(code << 16), SMTO_ABORTIFHUNG | SMTO_BLOCK, 350, None).0 != 0
    }
}
#[cfg(any(test, windows))]
fn unambiguous_window_target(count: u32, only: Option<&str>) -> bool {
    count == 0 || (count == 1 && only.is_some_and(super::public_players::netease))
}

#[test]
fn netease_never_forwards_to_a_competing_player() {
    assert!(unambiguous_window_target(0, None));
    assert!(unambiguous_window_target(1, Some("CloudMusic.exe")));
    assert!(!unambiguous_window_target(1, None));
    assert!(!unambiguous_window_target(1, Some("msedge.exe")));
    assert!(!unambiguous_window_target(2, Some("CloudMusic.exe")));
}

#[cfg(windows)]
pub fn seek(seconds: f64, source: &str) -> bool {
    use super::{apple_music, media_result, player_seek, sessions};
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;
    static SINGLE: Mutex<()> = Mutex::new(());
    if !seconds.is_finite() || seconds < 0. {
        return false;
    }
    let Ok(_one) = SINGLE.lock() else {
        return false;
    };
    let _apt = init_winrt();
    let Some(session) = sessions::session_by_id(source) else {
        return false;
    };
    let Some(initial) = sessions::timeline(&session, false, 1.) else {
        return false;
    };
    let target = seconds.min(initial.duration);
    let enabled = session
        .GetPlaybackInfo()
        .ok()
        .and_then(|i| i.Controls().ok()?.IsPlaybackPositionEnabled().ok())
        .unwrap_or(false);
    let Some(tick) = initial.start.checked_add((target * 1.0e7).round() as i64) else {
        return false;
    };
    let apple = apple_music::is_source(source);
    let qq = super::is_qqmusic(source);
    let status = || sessions::current_status(&session);
    let paused = status().is_some_and(|s| s != Status::Playing);
    let arrived = |start: Instant| {
        sessions::timeline(&session, false, 1.).is_some_and(|t| {
            (t.duration - initial.duration).abs() < 1.5
                && seek_arrived(t.position, target, start.elapsed().as_secs_f64())
        })
    };
    let official =
        || enabled && media_result(|| session.TryChangePlaybackPositionAsync(tick)) == Some(true);
    if !apple && !qq {
        return official();
    }
    if apple {
        if status().is_none() {
            return false;
        }
        let result = (|| {
            if paused
                && (media_result(|| session.TryPlayAsync()) != Some(true)
                    || !wait_for(2000, || status() == Some(Status::Playing)))
            {
                return false;
            }
            for limit in [500, 2000] {
                let start = Instant::now();
                if !player_seek::seek(source, target, initial.duration) {
                    return false;
                }
                if wait_for(limit, || arrived(start)) {
                    return true;
                }
            }
            false
        })();
        if !paused {
            return result;
        }
        let mut restored = media_result(|| session.TryPauseAsync()) == Some(true);
        let mut stable = None;
        let mut observed = false;
        let mut repeated = false;
        let settled = wait_for(3000, || match status() {
            Some(Status::Paused) => {
                observed = true;
                stable.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(500)
            }
            next => {
                stable = None;
                if observed && !repeated && next == Some(Status::Playing) {
                    restored &= media_result(|| session.TryPauseAsync()) == Some(true);
                    repeated = true;
                }
                false
            }
        });
        return result && restored && settled;
    }
    for (index, max_ms) in [600, 3000, 2000].into_iter().enumerate() {
        let issued = match index {
            0 => official(),
            1 => qq_seek_command(target),
            _ => player_seek::seek(source, target, initial.duration),
        };
        if !issued {
            continue;
        }
        let mut tried_pause = false;
        let start = Instant::now();
        if wait_for(max_ms, || {
            if !arrived(start) {
                return false;
            }
            if paused && status() == Some(Status::Playing) {
                if !tried_pause {
                    tried_pause = true;
                    let _ = media_result(|| session.TryPauseAsync());
                }
                return false;
            }
            true
        }) {
            return true;
        }
    }
    false
}
#[cfg(windows)]
fn wait_for(millis: u64, mut predicate: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(millis);
    loop {
        if predicate() {
            return true;
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return false;
        }
        std::thread::sleep(left.min(Duration::from_millis(100)));
    }
}
#[cfg(windows)]
fn qq_seek_command(position: f64) -> bool {
    use super::player_process;
    use std::process::{Command, Stdio};
    let Some(executable) = player_process::pids_named("QQMusic.exe")
        .into_iter()
        .find_map(player_process::image_path)
    else {
        return false;
    };
    let path = std::path::Path::new(&executable);
    if !path
        .file_name()
        .is_some_and(|s| s.eq_ignore_ascii_case("QQMusic.exe"))
    {
        return false;
    }
    let mut launch = Command::new(path);
    if let Some(parent) = path.parent() {
        launch.current_dir(parent);
    }
    launch
        .args(["/seekto", &(position.round() as u64).to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_ok()
}
